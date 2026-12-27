//! Apps ready before they are asked for.
//!
//! - File memory: once an app is up, the pages of its files it really touched
//!   are written down (/proc/<pid>/pagemap says which). The next start reads
//!   them in one go instead of one fault after another. Windows (Prefetch) and
//!   Android (IORap) have the same idea.
//! - Early touch: the reading starts when the finger comes DOWN on the icon,
//!   not when it lifts: a tap lasts around a tenth of a second and the storage
//!   works through it. A tap that turns into a swipe calls it off.
//! - Rehearsal: at rest on the home, the apps that usually follow the last one
//!   at this hour are read too, at the lowest priority and only with memory free.
//! - Self-tuning: how many apps are worth rehearsing is not guessed. The tablet
//!   tries each choice for whole days and keeps the one whose apps open faster.
//!
//! Nothing here starts an app or keeps memory: what is read lies in the file
//! cache, which the kernel drops first when something else needs the room.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

/// Pages of one file, first and how many
type Runs = Vec<(u32, u32)>;

#[derive(Default, Debug, PartialEq, Clone)]
pub struct Trace {
    pub files: Vec<(String, Runs)>,
}

const PAGE: u64 = 4096;
/// At most this much of one app, in pages: 160 MB
const MOST: u32 = 40_960;
/// Holes up to this many pages are read along: one request is cheaper than two
const HOLE: u32 = 16;

/// Page numbers in any order into runs, small holes closed
fn runs(mut pages: Vec<u32>) -> Runs {
    pages.sort_unstable();
    pages.dedup();
    let mut v: Runs = Vec::new();
    for p in pages {
        match v.last_mut() {
            Some((s, n)) if p <= *s + *n + HOLE => *n = p - *s + 1,
            _ => v.push((p, 1)),
        }
    }
    v
}

impl Trace {
    pub fn pages(&self) -> u32 {
        self.files.iter().flat_map(|f| f.1.iter()).map(|r| r.1).sum()
    }

    fn write(&self) -> String {
        let mut o = String::from("warm 1\n");
        for (f, r) in &self.files {
            let r: Vec<String> = r.iter().map(|(s, n)| format!("{s}+{n}")).collect();
            o.push_str(&format!("{} {f}\n", r.join(",")));
        }
        o
    }

    fn read(t: &str) -> Option<Trace> {
        let mut l = t.lines();
        if l.next() != Some("warm 1") {
            return None;
        }
        let files = l
            .filter_map(|l| {
                let (r, f) = l.split_once(' ')?;
                let r: Option<Runs> = r.split(',').map(|x| x.split_once('+').and_then(|(s, n)| Some((s.parse().ok()?, n.parse().ok()?)))).collect();
                f.starts_with('/').then_some((f.to_string(), r?))
            })
            .collect();
        Some(Trace { files })
    }
}

/// A line of /proc/<pid>/maps: start, end, offset and path of a real file
fn map_line(l: &str) -> Option<(u64, u64, u64, &str)> {
    let path = l.find('/').map(|i| &l[i..])?;
    // memory with a name, a deleted file, a device: nothing to read ahead
    if path.ends_with(" (deleted)") || ["/dev/", "/proc/", "/run/", "/tmp/", "/memfd:", "/sys/"].iter().any(|p| path.starts_with(p)) || path.contains('\n') {
        return None;
    }
    let mut p = l.split_whitespace();
    let (a, b) = p.next()?.split_once('-')?;
    let off = u64::from_str_radix(p.nth(1)?, 16).ok()?;
    Some((u64::from_str_radix(a, 16).ok()?, u64::from_str_radix(b, 16).ok()?, off, path))
}

/// The processes of a group: the app is its own (see spawn_app)
#[cfg(target_os = "linux")]
pub fn group(pgid: u32) -> Vec<u32> {
    let Ok(d) = std::fs::read_dir("/proc") else { return vec![pgid] };
    d.flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
        .filter(|p| {
            // "pid (name) state ppid pgrp": the name may hold anything
            std::fs::read_to_string(format!("/proc/{p}/stat")).ok().and_then(|s| s.rsplit_once(") ").and_then(|(_, r)| r.split(' ').nth(2)?.parse::<u32>().ok())) == Some(pgid)
        })
        .collect()
}

/// Which pages of which files the app's processes hold now
#[cfg(target_os = "linux")]
pub fn look(pgid: u32) -> Trace {
    use std::os::unix::fs::FileExt;
    let mut seen: HashMap<String, Vec<u32>> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for pid in group(pgid) {
        let (Ok(maps), Ok(pm)) = (std::fs::read_to_string(format!("/proc/{pid}/maps")), std::fs::File::open(format!("/proc/{pid}/pagemap"))) else { continue };
        for l in maps.lines() {
            let Some((a, b, off, path)) = map_line(l) else { continue };
            let mut buf = vec![0u8; ((b - a) / PAGE * 8) as usize];
            if pm.read_exact_at(&mut buf, a / PAGE * 8).is_err() {
                continue;
            }
            let v = seen.entry(path.to_string()).or_insert_with(|| {
                order.push(path.to_string());
                Vec::new()
            });
            // bit 63: in memory
            v.extend(buf.chunks_exact(8).enumerate().filter(|(_, e)| e[7] & 0x80 != 0).map(|(i, _)| (off / PAGE) as u32 + i as u32));
        }
    }
    let mut left = MOST;
    let mut t = Trace::default();
    for f in order {
        let r = runs(seen.remove(&f).unwrap_or_default());
        let n: u32 = r.iter().map(|x| x.1).sum();
        // a sandbox may call another file by this name: only what is here
        if n == 0 || n > left || !std::path::Path::new(&f).is_file() {
            continue;
        }
        left -= n;
        t.files.push((f, r));
    }
    t
}

#[cfg(not(target_os = "linux"))]
pub fn group(pgid: u32) -> Vec<u32> {
    vec![pgid]
}

#[cfg(not(target_os = "linux"))]
pub fn look(_: u32) -> Trace {
    Trace::default()
}

/// Every reading asks whether it is still wanted
static WANTED: AtomicU32 = AtomicU32::new(0);

#[cfg(all(feature = "native", target_os = "linux"))]
fn fetch(t: &Trace, still: impl Fn() -> bool) -> bool {
    use std::os::fd::AsRawFd;
    for (f, r) in &t.files {
        if !still() {
            return false;
        }
        let Ok(f) = std::fs::File::open(f) else { continue };
        for (s, n) in r {
            // half a megabyte at a time: called off between two
            let (mut at, end) = (*s, s + n);
            while at < end {
                if !still() {
                    return false;
                }
                let n = (end - at).min(128);
                unsafe { libc::posix_fadvise(f.as_raw_fd(), (at as u64 * PAGE) as _, (n as u64 * PAGE) as _, libc::POSIX_FADV_WILLNEED) };
                at += n;
            }
        }
    }
    true
}

#[cfg(not(all(feature = "native", target_os = "linux")))]
fn fetch(_: &Trace, _: impl Fn() -> bool) -> bool {
    true
}

fn dir() -> std::path::PathBuf {
    crate::store::Store::data_dir().join("warm")
}

fn file_of(app: &str) -> std::path::PathBuf {
    dir().join(app.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect::<String>())
}

/// MB a program could still have
fn free_mb() -> u32 {
    std::fs::read_to_string("/proc/meminfo").ok().and_then(|m| m.lines().find(|l| l.starts_with("MemAvailable:"))?.split_whitespace().nth(1)?.parse::<u32>().ok()).unwrap_or(0) / 1024
}

// ---------- What follows what ----------

/// Openings counted: (app before, app) and (quarter of the day, app)
#[derive(Default, Debug, PartialEq, Clone)]
pub struct Habit {
    after: HashMap<(String, String), u32>,
    hour: HashMap<(u32, String), u32>,
}

impl Habit {
    pub fn learn(&mut self, before: &str, app: &str, hour: u32) {
        if !before.is_empty() && before != app {
            *self.after.entry((before.into(), app.into())).or_insert(0) += 1;
        }
        *self.hour.entry((hour / 6, app.into())).or_insert(0) += 1;
        // old habits fade: everything halves, once counted often
        if self.hour.values().sum::<u32>() > 600 {
            self.after.values_mut().for_each(|n| *n /= 2);
            self.hour.values_mut().for_each(|n| *n /= 2);
            self.after.retain(|_, n| *n > 0);
            self.hour.retain(|_, n| *n > 0);
        }
    }

    /// The likeliest next ones; an app opened once is no habit
    pub fn next(&self, before: &str, hour: u32, n: usize) -> Vec<String> {
        let mut w: HashMap<&str, u32> = HashMap::new();
        for ((a, b), c) in &self.after {
            if a == before {
                *w.entry(b).or_insert(0) += c * 3;
            }
        }
        for ((h, a), c) in &self.hour {
            if *h == hour / 6 && a != before {
                *w.entry(a).or_insert(0) += c;
            }
        }
        let mut v: Vec<(&str, u32)> = w.into_iter().filter(|x| x.1 >= 2).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        v.into_iter().take(n).map(|x| x.0.to_string()).collect()
    }

    fn write(&self) -> String {
        let mut v: Vec<String> = self.after.iter().map(|((a, b), n)| format!("a\t{n}\t{a}\t{b}")).chain(self.hour.iter().map(|((h, a), n)| format!("h\t{n}\t{h}\t{a}"))).collect();
        v.sort();
        v.join("\n")
    }

    fn read(t: &str) -> Habit {
        let mut h = Habit::default();
        for l in t.lines() {
            let p: Vec<&str> = l.split('\t').collect();
            let [k, n, a, b] = p[..] else { continue };
            let Ok(n) = n.parse() else { continue };
            match (k, a.parse()) {
                ("a", _) => drop(h.after.insert((a.into(), b.into()), n)),
                ("h", Ok(q)) => drop(h.hour.insert((q, b.into()), n)),
                _ => {}
            }
        }
        h
    }
}

// ---------- Trying and keeping what is faster ----------

/// How many apps are rehearsed: the choices, the first is the usual one
pub const ARMS: [usize; 3] = [2, 0, 4];

/// Openings in ms for every choice, the newest 40
#[derive(Default, Debug, PartialEq, Clone)]
pub struct Tune {
    pub ms: [Vec<u32>; ARMS.len()],
}

fn middle(v: &[u32]) -> Option<u32> {
    let mut v = v.to_vec();
    v.sort_unstable();
    v.get(v.len() / 2).copied()
}

impl Tune {
    pub fn add(&mut self, arm: usize, ms: u32) {
        let Some(v) = self.ms.get_mut(arm) else { return };
        v.push(ms);
        if v.len() > 40 {
            v.remove(0);
        }
    }

    /// The choice for a day (counted from any start). Until each has 12
    /// openings they take turns by day; then the best one, unless it is less
    /// than a twentieth better than the usual. Every eighth day another is
    /// looked at again: apps and habits change
    pub fn arm(&self, day: u64) -> usize {
        let turn = (day % ARMS.len() as u64) as usize;
        if self.ms[turn].len() < 12 {
            return turn;
        }
        if day % 8 == 0 {
            return (day / 8 % ARMS.len() as u64) as usize;
        }
        self.best().unwrap_or(0)
    }

    /// None: not known yet
    pub fn best(&self) -> Option<usize> {
        let m: Option<Vec<u32>> = self.ms.iter().map(|v| if v.len() < 12 { None } else { middle(v) }).collect();
        let m = m?;
        let i = (0..m.len()).min_by_key(|i| m[*i])?;
        Some(if m[i] * 20 <= m[0] * 19 { i } else { 0 })
    }

    fn write(&self) -> String {
        self.ms.iter().map(|v| v.iter().map(u32::to_string).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join("\n")
    }

    fn read(t: &str) -> Tune {
        let mut o = Tune::default();
        for (v, l) in o.ms.iter_mut().zip(t.lines()) {
            *v = l.split(',').filter_map(|x| x.parse().ok()).collect();
        }
        o
    }
}

// ---------- Joined to the shell ----------

#[derive(Default)]
struct Now {
    ready: bool,
    habit: Habit,
    tune: Tune,
    last: String,
    /// read not long ago: not again
    done: HashMap<String, std::time::Instant>,
}

static NOW: Mutex<Option<Now>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Now) -> R) -> R {
    let mut n = NOW.lock().unwrap_or_else(|e| e.into_inner());
    let n = n.get_or_insert_with(Now::default);
    if !n.ready {
        n.ready = true;
        n.habit = Habit::read(&std::fs::read_to_string(dir().join("_habit")).unwrap_or_default());
        n.tune = Tune::read(&std::fs::read_to_string(dir().join("_tune")).unwrap_or_default());
    }
    f(n)
}

fn save(name: &str, t: String) {
    let _ = std::fs::create_dir_all(dir());
    let (p, tmp) = (dir().join(name), dir().join(format!("{name}.tmp")));
    if std::fs::write(&tmp, t).is_ok() {
        let _ = std::fs::rename(&tmp, &p);
    }
}

fn today() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400)
}

/// Off with NOXEN_WARM=0, for comparing
fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| !std::env::var("NOXEN_WARM").is_ok_and(|v| v == "0"))
}

/// A finger came down on an app's icon. `""`: it is swiping, or gone
pub fn touch(app: &str) {
    let turn = WANTED.fetch_add(1, Ordering::Relaxed) + 1;
    if app.is_empty() || !on() {
        return;
    }
    let app = app.to_string();
    std::thread::spawn(move || {
        // not for what is there already, nor with memory short
        if with(|n| n.done.get(&app).is_some_and(|t| t.elapsed().as_secs() < 20)) || free_mb() < 150 {
            return;
        }
        let Some(t) = std::fs::read_to_string(file_of(&app)).ok().and_then(|t| Trace::read(&t)) else { return };
        if fetch(&t, || WANTED.load(Ordering::Relaxed) == turn) {
            with(|n| n.done.insert(app, std::time::Instant::now()));
        }
    });
}

/// An app is starting: what the finger began goes on, or begins here
pub fn starting(app: &str) {
    touch(app);
}

/// Any app of the shell or outside was opened
pub fn opened(app: &str, hour: u32) {
    let app = app.to_string();
    crate::bg(move || {
        let t = with(|n| {
            let last = std::mem::replace(&mut n.last, app.clone());
            n.habit.learn(&last, &app, hour);
            n.habit.write()
        });
        // the storage is not worn for one more count: every eighth time
        static N: AtomicU32 = AtomicU32::new(0);
        if N.fetch_add(1, Ordering::Relaxed) % 8 == 7 {
            save("_habit", t);
        }
    });
}

/// Its window is up, `ms` after the start. Written down once it has settled
pub fn up(app: &str, pgid: u32, ms: u32) {
    eprintln!("warm: {app} up in {ms} ms");
    if !on() {
        return;
    }
    let app = app.to_string();
    std::thread::spawn(move || {
        let t = with(|n| {
            let a = n.tune.arm(today());
            n.tune.add(a, ms);
            n.tune.write()
        });
        save("_tune", t);
        std::thread::sleep(std::time::Duration::from_secs(4));
        let new = look(pgid);
        if new.files.is_empty() {
            return;
        }
        let old = std::fs::read_to_string(file_of(&app)).ok().and_then(|t| Trace::read(&t));
        // the same within a tenth: not written again
        let (a, b) = (old.as_ref().map_or(0, Trace::pages), new.pages());
        if a.abs_diff(b) * 10 > b || old.is_some_and(|o| o.files.iter().any(|f| !std::path::Path::new(&f.0).is_file())) {
            eprintln!("warm: {app}: {} MB in {} files", b as u64 * PAGE >> 20, new.files.len());
            let f = file_of(&app);
            save(&f.file_name().unwrap_or_default().to_string_lossy(), new.write());
        }
    });
}

/// At rest on the home: the ones that usually come next
pub fn rehearse(hour: u32) {
    if !on() {
        return;
    }
    std::thread::spawn(move || {
        // the storage serves this last (ioprio class idle, this thread only)
        #[cfg(all(feature = "native", target_os = "linux"))]
        unsafe {
            libc::syscall(libc::SYS_ioprio_set, 1, 0, 3 << 13);
        }
        let turn = WANTED.load(Ordering::Relaxed);
        let list = with(|n| {
            let many = ARMS[n.tune.arm(today())];
            let last = n.last.clone();
            let mut v = n.habit.next(&last, hour, many);
            v.retain(|a| !n.done.get(a).is_some_and(|t| t.elapsed().as_secs() < 600));
            v
        });
        for app in list {
            let Some(t) = std::fs::read_to_string(file_of(&app)).ok().and_then(|t| Trace::read(&t)) else { continue };
            // it must fit three times: nothing in use is pushed out for a guess
            if (t.pages() as u64 * PAGE >> 20) as u32 * 3 > free_mb() {
                continue;
            }
            if !fetch(&t, || WANTED.load(Ordering::Relaxed) == turn) {
                return;
            }
            eprintln!("warm: rehearsed {app}");
            with(|n| n.done.insert(app, std::time::Instant::now()));
        }
    });
}

/// The apps that usually come next, the likeliest first
pub fn likely(hour: u32, n: usize) -> Vec<String> {
    with(|w| w.habit.next(&w.last, hour, n))
}

/// For the settings: what is known, in words
pub fn words() -> String {
    let (n, best) = with(|n| (n.tune.ms.iter().map(Vec::len).sum::<usize>(), n.tune.best()));
    match best {
        Some(b) => format!("{} apps ready ahead", ARMS[b]),
        None => format!("Learning: {n} openings seen"),
    }
}

/// Forget it all
pub fn forget() {
    *NOW.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let _ = std::fs::remove_dir_all(dir());
}

/// The graphics programs made on earlier days are read before the first screen
/// asks for them: each is a small file, found one by one in the middle of a
/// frame otherwise. Nothing is kept here, they lie in the file cache
#[cfg(feature = "native")]
pub fn graphics() {
    crate::bg(|| {
        let Some(home) = std::env::var_os("HOME") else { return };
        let mut left = vec![(std::path::PathBuf::from(home).join(".cache/mesa_shader_cache"), 0)];
        let mut room = 32u64 << 20;
        while let Some((d, deep)) = left.pop() {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let Ok(m) = e.metadata() else { continue };
                if m.is_dir() && deep < 2 {
                    left.push((e.path(), deep + 1));
                } else if m.is_file() && m.len() <= room {
                    room -= m.len();
                    let _ = std::fs::read(e.path());
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_become_runs() {
        assert_eq!(runs(vec![5, 3, 4, 4, 100, 110, 200]), vec![(3, 3), (100, 11), (200, 1)]);
        assert!(runs(vec![]).is_empty());
        let t = Trace { files: vec![("/usr/lib/a b.so".into(), vec![(0, 4), (90, 2)])] };
        assert_eq!(Trace::read(&t.write()), Some(t.clone()));
        assert_eq!(t.pages(), 6);
        assert_eq!(Trace::read("something else"), None);
    }

    #[test]
    fn only_real_files() {
        assert_eq!(map_line("7f00-9f00 r-xp 00002000 08:01 12   /usr/lib/x.so"), Some((0x7f00, 0x9f00, 0x2000, "/usr/lib/x.so")));
        assert!(map_line("7f00-9f00 rw-p 00000000 00:00 0   [heap]").is_none());
        assert!(map_line("7f00-9f00 rw-s 00000000 00:01 7   /memfd:wl (deleted)").is_none());
        assert!(map_line("7f00-9f00 rw-s 00000000 00:01 7   /dev/dri/renderD128").is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_running_program_is_seen() {
        use std::os::unix::process::CommandExt;
        let mut c = std::process::Command::new("sleep").arg("5").process_group(0).spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let t = look(c.id());
        let _ = c.kill();
        let _ = c.wait();
        assert!(t.files.iter().any(|f| f.0.contains("/ld-") || f.0.contains("libc")), "{t:?}");
        assert!(t.pages() > 10);
        assert!(fetch(&t, || true));
    }

    #[test]
    fn habits() {
        let mut h = Habit::default();
        h.learn("", "mail", 8);
        assert!(h.next("", 8, 2).is_empty(), "once is no habit");
        for _ in 0..3 {
            h.learn("mail", "web", 9);
            h.learn("web", "tube", 21);
        }
        assert_eq!(h.next("mail", 9, 1), vec!["web"]);
        assert_eq!(h.next("web", 20, 1), vec!["tube"]);
        assert!(!h.next("web", 9, 4).contains(&"web".to_string()));
        assert_eq!(Habit::read(&h.write()), h);
        for _ in 0..2000 {
            h.learn("a", "b", 1);
        }
        assert!(h.hour.values().sum::<u32>() <= 601);
    }

    #[test]
    fn it_keeps_what_is_faster() {
        let mut t = Tune::default();
        assert_eq!([t.arm(0), t.arm(1), t.arm(2)], [0, 1, 2]);
        for _ in 0..12 {
            t.add(0, 1000);
            t.add(1, 1300);
            t.add(2, 700);
        }
        assert_eq!(t.best(), Some(2));
        assert_eq!(t.arm(9), 2);
        // hardly better: the usual one stays
        let mut s = Tune::default();
        for _ in 0..12 {
            s.add(0, 1000);
            s.add(1, 990);
            s.add(2, 980);
        }
        assert_eq!(s.best(), Some(0));
        assert_eq!(Tune::read(&t.write()), t);
    }
}
