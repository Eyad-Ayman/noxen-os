//! NOXEN OS - a Linux system for the Samsung Galaxy Tab A 10.1 (2016), SM-T585
//! Notifications of Android apps, among all the others.
//!
//! An app sees only its own folder. It leaves each notification there as a
//! small file (NotificationManager.java: put under another name, then
//! renamed), and one thread of the shell that sleeps until the kernel says
//! so takes it. `<number>.note` holds five lines: 1 for work in progress, the
//! title, the text (line breaks as \n), and nothing more; `<number>.gone`
//! takes it back, `all.gone` all of them.

use std::collections::HashMap;
use std::io::Read;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::controller::{notif_off, post, push_notifs, shared, ui_handle};

/// The kernel's watch, and whose folder each number is
static WATCH: Mutex<Option<(i32, HashMap<i32, String>)>> = Mutex::new(None);

thread_local! {
    /// (app, its number): ours
    static SHOWN: std::cell::RefCell<HashMap<(String, i32), i32>> = std::cell::RefCell::default();
    /// the last ones of each app: a flood is cut off
    static LATELY: std::cell::RefCell<HashMap<String, Vec<Instant>>> = std::cell::RefCell::default();
}

#[derive(Debug, PartialEq, Clone)]
struct Note {
    ongoing: bool,
    title: String,
    text: String,
}

fn read(s: &str) -> Option<Note> {
    let mut l = s.lines();
    let ongoing = l.next()? == "1";
    let clean = |t: &str, n: usize| t.replace("\\n", "\n").chars().filter(|c| *c == '\n' || !c.is_control()).take(n).collect::<String>().trim().to_string();
    let title = clean(l.next()?, 120);
    let text = clean(l.next().unwrap_or(""), 1000);
    (!title.is_empty() || !text.is_empty()).then_some(Note { ongoing, title, text })
}

fn folder(pkg: &str) -> PathBuf {
    crate::art::data(pkg).join(".noxen-notes")
}

/// An Android app starts: its folder is there and looked at
pub fn watch(pkg: &str) {
    let dir = folder(pkg);
    // the app can write here: never through a link it made
    if std::fs::symlink_metadata(&dir).is_ok_and(|m| !m.is_dir()) || std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let mut w = WATCH.lock().unwrap_or_else(|e| e.into_inner());
    if w.is_none() {
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
        if fd < 0 {
            return;
        }
        *w = Some((fd, HashMap::new()));
        std::thread::spawn(move || listen(fd));
    }
    let Some((fd, map)) = w.as_mut() else { return };
    let Ok(c) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else { return };
    let n = unsafe { libc::inotify_add_watch(*fd, c.as_ptr(), libc::IN_MOVED_TO | libc::IN_ONLYDIR | libc::IN_DONT_FOLLOW) };
    if n >= 0 {
        map.insert(n, pkg.to_string());
    }
}

fn listen(fd: i32) {
    let mut f = unsafe { std::fs::File::from_raw_fd(fd) };
    let mut buf = [0u8; 4096];
    loop {
        let n = match f.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return,
        };
        for (wd, name) in events(&buf[..n]) {
            let pkg = WATCH.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|(_, m)| m.get(&wd).cloned());
            if let Some(pkg) = pkg {
                take(&pkg, &name);
            }
        }
    }
}

/// struct inotify_event: watch, mask, cookie, length, the name
fn events(mut b: &[u8]) -> Vec<(i32, String)> {
    let mut out = Vec::new();
    while b.len() >= 16 {
        let at = |i: usize| [b[i], b[i + 1], b[i + 2], b[i + 3]];
        let (wd, len) = (i32::from_ne_bytes(at(0)), u32::from_ne_bytes(at(12)) as usize);
        let Some(name) = b.get(16..16 + len) else { break };
        let end = name.iter().position(|c| *c == 0).unwrap_or(len);
        if let Ok(s) = std::str::from_utf8(&name[..end]) {
            out.push((wd, s.to_string()));
        }
        b = &b[16 + len..];
    }
    out
}

fn text_of(p: &Path) -> Option<String> {
    // a plain file only: no link, no pipe to wait at
    let f = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC).open(p).ok()?;
    if !f.metadata().ok()?.is_file() || f.as_raw_fd() < 0 {
        return None;
    }
    let mut v = Vec::new();
    f.take(8192).read_to_end(&mut v).ok()?;
    Some(String::from_utf8_lossy(&v).into_owned())
}

fn take(pkg: &str, name: &str) {
    let p = folder(pkg).join(name);
    let (id, what) = match name.rsplit_once('.') {
        Some(("all", "gone")) => (None, None),
        Some((n, "gone")) => match n.parse::<i32>() {
            Ok(n) => (Some(n), None),
            Err(_) => return,
        },
        Some((n, "note")) => match (n.parse::<i32>(), text_of(&p).as_deref().and_then(read)) {
            (Ok(n), Some(t)) => (Some(n), Some(t)),
            _ => {
                let _ = std::fs::remove_file(&p);
                return;
            }
        },
        _ => return,
    };
    let _ = std::fs::remove_file(&p);
    let pkg = pkg.to_string();
    let _ = slint::invoke_from_event_loop(move || show(&pkg, id, what));
}

fn show(pkg: &str, id: Option<i32>, what: Option<Note>) {
    let (Some(ui), Some(st)) = (ui_handle(), shared()) else { return };
    let Ok(mut s) = st.try_borrow_mut() else { return };
    let Some(n) = what else {
        // taken back
        let gone: Vec<i32> = SHOWN.with(|m| {
            let mut m = m.borrow_mut();
            let keys: Vec<_> = m.keys().filter(|(p, i)| p == pkg && id.is_none_or(|x| x == *i)).cloned().collect();
            keys.iter().filter_map(|k| m.remove(k)).collect()
        });
        if !gone.is_empty() {
            s.notifs.retain(|n| !gone.contains(&n.id));
            push_notifs(&ui, &s);
        }
        return;
    };
    if notif_off(&s, pkg) || !crate::art::installed(pkg) || flood(pkg, Instant::now()) {
        return;
    }
    let key = (pkg.to_string(), id.unwrap_or(0));
    let title = if n.title.is_empty() { crate::art::list().into_iter().find(|a| a.package == pkg).map(|a| a.name).unwrap_or_else(|| pkg.into()) } else { n.title.clone() };
    let old = SHOWN.with(|m| m.borrow().get(&key).copied());
    let there = old.and_then(|o| s.notifs.iter().find(|x| x.id == o)).cloned();
    if there.as_ref().is_some_and(|x| x.app == title.as_str() && x.text == n.text.as_str()) {
        return;
    }
    if let Some(o) = old {
        s.notifs.retain(|x| x.id != o);
    }
    // music, a download, or a new word on the same card: without a sound
    let new = if n.ongoing || there.is_some() {
        let i = s.notify(pkg, &title, &n.text).id;
        push_notifs(&ui, &s);
        i
    } else {
        post(&ui, &mut s, pkg, &title, &n.text, crate::feedback::Sound::Notification)
    };
    SHOWN.with(|m| m.borrow_mut().insert(key, new));
}

/// More than fifteen in ten seconds
fn flood(pkg: &str, now: Instant) -> bool {
    LATELY.with(|l| {
        let mut l = l.borrow_mut();
        let v = l.entry(pkg.to_string()).or_default();
        v.retain(|t| now.duration_since(*t) < Duration::from_secs(10));
        if v.len() >= 15 {
            return true;
        }
        v.push(now);
        false
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_read() {
        assert_eq!(read("0\nMona\nhi\\nthere\n"), Some(Note { ongoing: false, title: "Mona".into(), text: "hi\nthere".into() }));
        assert_eq!(read("1\nPlaying"), Some(Note { ongoing: true, title: "Playing".into(), text: String::new() }));
        assert_eq!(read("0\n\n\n"), None);
        assert_eq!(read(""), None);
        assert_eq!(read(&format!("0\n{}\n\u{1b}[2Jx", "a".repeat(500))).map(|n| (n.title.len(), n.text)), Some((120, "[2Jx".into())));
    }

    #[test]
    fn the_kernels_events() {
        let mut b = Vec::new();
        for (wd, name) in [(3i32, "7.note"), (4, "all.gone")] {
            b.extend(wd.to_ne_bytes());
            b.extend([0u8; 8]);
            b.extend(16u32.to_ne_bytes());
            let mut n = name.as_bytes().to_vec();
            n.resize(16, 0);
            b.extend(n);
        }
        assert_eq!(events(&b), vec![(3, "7.note".into()), (4, "all.gone".into())]);
        // cut short: what is whole
        assert_eq!(events(&b[..40]).len(), 1);
    }

    #[test]
    fn a_link_is_not_followed() {
        let d = std::env::temp_dir().join(format!("noxen-anotes-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        std::fs::write(d.join("a"), "0\nx").unwrap();
        let _ = std::os::unix::fs::symlink(d.join("a"), d.join("b"));
        assert!(text_of(&d.join("a")).is_some());
        assert!(text_of(&d.join("b")).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_flood_is_cut() {
        let t = Instant::now();
        assert_eq!((0..30).filter(|_| !flood("a.flood", t)).count(), 15);
        assert!(!flood("a.flood", t + Duration::from_secs(11)));
    }
}
