//! The second list of ideas (docs/IDEAS-300.md): how fast apps open, what
//! the battery does, prayer times, routines, copies of the same file and
//! other small tools. All of it is shown by rows in Settings, NOXEN Tools.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use chrono::{Datelike, Local, Timelike};
use slint::ComponentHandle;

use crate::controller::{self, shared, ui_handle, State};
use crate::{AppWindow, Audio, Shell, Sys};

type Prefs = BTreeMap<String, String>;

// ---------- How long apps take to open ----------

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Opened {
    pub times: u32,
    pub total: u32,
    pub worst: u32,
}

impl Opened {
    fn add(&mut self, ms: u32) {
        self.times += 1;
        self.total = self.total.saturating_add(ms);
        self.worst = self.worst.max(ms);
    }

    pub fn mean(&self) -> u32 {
        self.total / self.times.max(1)
    }
}

thread_local! {
    static OPENS: RefCell<HashMap<String, Opened>> = RefCell::new(HashMap::new());
}

/// An app is asked for. What is counted: until the interface is free again,
/// so a touch would be answered. An outside app draws its window later
pub fn opening(id: &str) {
    crate::warm::opened(id, chrono::Timelike::hour(&Local::now()));
    crate::blackbox::app(id);
    let (id, from) = (id.to_string(), Instant::now());
    slint::Timer::single_shot(Duration::ZERO, move || {
        let ms = from.elapsed().as_millis().min(60_000) as u32;
        OPENS.with(|o| o.borrow_mut().entry(id.clone()).or_default().add(ms));
        crate::flow::event(&format!("Opened: {id}"));
        let last = shared().and_then(|st| st.try_borrow().ok().map(|s| s.store.data.prefs.get("app_last").cloned().unwrap_or_default()));
        let today = Local::now().format("%F").to_string();
        // once a day for each app: every write wears the storage
        if let Some(last) = last.filter(|l| !l.split(';').any(|x| x == format!("{id} {today}"))) {
            controller::remember("app_last", note_open(&last, &id, &today));
        }
    });
}

/// The slowest first
pub fn opens() -> Vec<(String, Opened)> {
    let mut v: Vec<(String, Opened)> = OPENS.with(|o| o.borrow().iter().map(|(k, v)| (k.clone(), *v)).collect());
    v.sort_by_key(|(_, o)| std::cmp::Reverse(o.mean()));
    v
}

/// How often it was opened since the interface started: memory short, the
/// apps you use are the last to be closed
pub fn times(id: &str) -> u32 {
    OPENS.with(|o| o.borrow().get(id).map(|o| o.times).unwrap_or(0))
}

// ---------- Battery ----------

#[derive(Clone, Copy, PartialEq, Debug)]
struct Look {
    /// minutes
    at: i64,
    pct: i32,
    charging: bool,
}

thread_local! {
    static LOOKS: RefCell<VecDeque<Look>> = const { RefCell::new(VecDeque::new()) };
    static SLOW_SAID: Cell<bool> = const { Cell::new(false) };
    static FULL_SAID: Cell<bool> = const { Cell::new(false) };
    static PRAYER_SAID: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Percent an hour since the charger was last connected or disconnected.
/// None before 20 minutes: a whole percent is too coarse for less
fn rate(looks: &VecDeque<Look>) -> Option<f32> {
    let last = looks.back()?;
    let first = looks.iter().rev().take_while(|l| l.charging == last.charging).last()?;
    let min = last.at - first.at;
    (min >= 20).then(|| (last.pct - first.pct) as f32 * 60.0 / min as f32)
}

/// Minutes until empty, or full
fn left(pct: i32, charging: bool, rate: f32) -> Option<i64> {
    let (room, speed) = if charging { (100 - pct, rate) } else { (pct, -rate) };
    (speed >= 0.5).then(|| (room as f32 * 60.0 / speed) as i64)
}

pub fn span(min: i64) -> String {
    if min >= 60 { format!("{} h {} min", min / 60, min % 60) } else { format!("{min} min") }
}

/// Minutes until empty, or full; None before it is known
pub fn minutes_left() -> Option<i64> {
    LOOKS.with(|l| {
        let l = l.borrow();
        let b = l.back()?;
        left(b.pct, b.charging, rate(&l)?)
    })
}

/// (percent an hour, time left), in words
pub fn battery_words() -> (String, String) {
    LOOKS.with(|l| {
        let l = l.borrow();
        let wait = || "Known after 20 minutes".to_string();
        match (rate(&l), l.back()) {
            (Some(r), Some(b)) => (format!("{r:+.1}% an hour"), left(b.pct, b.charging, r).map(span).unwrap_or_else(|| "Hardly changes".into())),
            _ => (wait(), wait()),
        }
    })
}

/// Percent used on a day, from the kept "2026-12-22 34;2026-12-21 80"
fn add_used(kept: &str, day: &str, used: i32) -> String {
    let mut v: Vec<(String, i32)> = kept.split(';').filter_map(|p| p.split_once(' ')).filter_map(|(d, n)| Some((d.to_string(), n.parse().ok()?))).collect();
    match v.iter_mut().find(|(d, _)| d == day) {
        Some((_, n)) => *n += used,
        None => v.insert(0, (day.to_string(), used)),
    }
    v.truncate(7);
    v.iter().map(|(d, n)| format!("{d} {n}")).collect::<Vec<_>>().join(";")
}

pub fn used_days(p: &Prefs) -> Vec<(String, String)> {
    p.get("bat_days").map(|t| t.split(';').filter_map(|x| x.split_once(' ')).map(|(d, n)| (d.to_string(), format!("{n}%"))).collect()).unwrap_or_default()
}

fn battery_tick(ui: &AppWindow, p: &Prefs) {
    let sys = ui.global::<Sys>();
    if !sys.get_has_battery() || sys.get_battery() < 0 {
        return;
    }
    let now = Look { at: Local::now().timestamp() / 60, pct: sys.get_battery(), charging: sys.get_charging() };
    let before = LOOKS.with(|l| l.borrow().back().copied());
    if before.map(|b| b.at) == Some(now.at) {
        return;
    }
    LOOKS.with(|l| {
        let mut l = l.borrow_mut();
        // the clock was changed: the old ones say nothing
        if before.is_some_and(|b| b.at > now.at) {
            l.clear();
        }
        l.push_back(now);
        while l.len() > 360 || l.front().is_some_and(|f| now.at - f.at > 360) {
            l.pop_front();
        }
    });
    if let Some(b) = before.filter(|b| !b.charging && !now.charging && b.pct > now.pct) {
        let day = Local::now().format("%F").to_string();
        controller::remember("bat_days", add_used(p.get("bat_days").map(String::as_str).unwrap_or(""), &day, b.pct - now.pct));
    }
    if !now.charging {
        SLOW_SAID.with(|s| s.set(false));
        FULL_SAID.with(|s| s.set(false));
        return;
    }
    let on = |k: &str| p.get(k).map(|v| v == "1").unwrap_or(false);
    if on("nx_bat80") && now.pct >= 80 && !FULL_SAID.with(|s| s.replace(true)) {
        tell("settings", "Battery at 80%", "Unplug the charger now and the battery ages more slowly");
    }
    // near full every charger is slow
    let slow = now.pct < 80 && LOOKS.with(|l| rate(&l.borrow())).is_some_and(|r| r < 8.0);
    if on("nx_slowcharge") && slow && !SLOW_SAID.with(|s| s.replace(true)) {
        tell("settings", "Charging slowly", "Another cable or a stronger charger would be faster");
    }
}

/// A notification of the system, after the caller
fn tell(app: &'static str, title: &str, text: &str) {
    let (title, text) = (crate::i18n::tr(title), crate::i18n::tr(text));
    slint::Timer::single_shot(Duration::ZERO, move || {
        let (Some(ui), Some(st)) = (ui_handle(), shared()) else { return };
        let Ok(mut s) = st.try_borrow_mut() else { return };
        controller::post(&ui, &mut s, app, &title, &text, crate::feedback::Sound::Notification);
    });
}

// ---------- Prayer times ----------

pub const PRAYERS: [&str; 6] = ["Fajr", "Sunrise", "Dhuhr", "Asr", "Maghrib", "Isha"];

/// Minutes after midnight, as the Egyptian authority counts them: the sun
/// 19.5 degrees under the horizon for Fajr, 17.5 for Isha; Asr when a shadow
/// is as long as the thing plus its shadow at noon. Off by a minute or two
pub fn prayers(lat: f64, lon: f64, day: u32, utc_min: i32) -> Option<[i32; 6]> {
    let g = (360.0 / 365.25 * (day as f64 - 81.0)).to_radians();
    let eot = 9.87 * (2.0 * g).sin() - 7.53 * g.cos() - 1.5 * g.sin();
    let decl = (23.45 * (360.0 / 365.0 * (day as f64 + 284.0)).to_radians().sin()).to_radians();
    let la = lat.to_radians();
    let noon = 720.0 - 4.0 * lon - eot + utc_min as f64;
    // minutes from noon until the sun is this high
    let to = |alt: f64| -> Option<f64> {
        let c = (alt.to_radians().sin() - la.sin() * decl.sin()) / (la.cos() * decl.cos());
        (-1.0..=1.0).contains(&c).then(|| 4.0 * c.acos().to_degrees())
    };
    let asr = (1.0 / (1.0 + (la - decl).abs().tan())).atan().to_degrees();
    let (fajr, sun, late, isha) = (to(-19.5)?, to(-0.833)?, to(asr)?, to(-17.5)?);
    Some([noon - fajr, noon - sun, noon + 1.0, noon + late, noon + sun, noon + isha].map(|m| (m.round() as i32).rem_euclid(1440)))
}

/// Today where the Weather app is set
pub fn prayers_today() -> Option<[i32; 6]> {
    let (la, lo) = crate::ctl_weather::current_latlon()?;
    let now = Local::now();
    prayers(la, lo, now.ordinal(), now.offset().local_minus_utc() / 60)
}

pub fn hm(min: i32) -> String {
    format!("{:02}:{:02}", min / 60, min % 60)
}

/// The one that began in the last two minutes (the clock looks every 30 s)
fn due(t: &[i32; 6], now: i32) -> Option<usize> {
    (0..6).filter(|i| *i != 1).find(|i| (now - t[*i]).rem_euclid(1440) < 2)
}

fn prayer_tick(p: &Prefs) {
    if p.get("nx_prayer").map(|v| v != "1").unwrap_or(true) {
        return;
    }
    let Some(t) = prayers_today() else { return };
    let now = Local::now();
    let Some(i) = due(&t, now.hour() as i32 * 60 + now.minute() as i32) else { return };
    let mark = format!("{} {i}", now.format("%F"));
    if PRAYER_SAID.with(|s| s.replace(mark.clone())) != mark {
        tell("clock", PRAYERS[i], "It is time to pray");
    }
}

// ---------- Notifications ----------

static NIGHT_QUIET: AtomicBool = AtomicBool::new(false);

/// How loud an alert is now: half of it from 22:00 to 7:00, with the switch
pub fn loudness() -> f32 {
    let h = Local::now().hour();
    if NIGHT_QUIET.load(Ordering::Relaxed) && !(7..22).contains(&h) { 0.5 } else { 1.0 }
}

/// Muted for a while from the app's page
pub fn muted(p: &Prefs, app: &str) -> bool {
    p.get(&format!("mute_{app}")).and_then(|v| v.parse::<i64>().ok()).is_some_and(|t| t > Local::now().timestamp())
}

/// A code to type somewhere: 4 to 8 digits in a text that speaks of a code
pub fn code_in(text: &str) -> Option<String> {
    let low = text.to_lowercase();
    if !["code", "otp", "verif", "كود", "رمز", "تحقق"].iter().any(|w| low.contains(w)) {
        return None;
    }
    let mut runs = text.split(|c: char| !c.is_ascii_digit()).filter(|r| (4..=8).contains(&r.len()));
    let one = runs.next()?;
    // two numbers: which is the code can't be known
    if runs.any(|r| r != one) { None } else { Some(one.to_string()) }
}

/// Every notification that was not turned off
pub fn posted(s: &State, app: &str, text: &str) {
    NOTES.with(|n| *n.borrow_mut().entry(app.to_string()).or_insert(0) += 1);
    if s.store.data.prefs.get("nx_copycode").map(|v| v == "1").unwrap_or(false) && !crate::guard::is_locked(app) {
        if let Some(c) = code_in(text) {
            controller::clip_copied(&c);
            slint::Timer::single_shot(Duration::ZERO, || {
                if let Some(ui) = ui_handle() {
                    controller::toast(&ui, "The code is in the keyboard's clipboard");
                }
            });
        }
    }
}

thread_local! {
    static NOTES: RefCell<HashMap<String, u32>> = RefCell::new(HashMap::new());
}

/// Who notifies most, since the interface started
pub fn loudest() -> Vec<(String, u32)> {
    let mut v: Vec<(String, u32)> = NOTES.with(|n| n.borrow().iter().map(|(k, v)| (k.clone(), *v)).collect());
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v
}

// ---------- A routine: several steps, one gesture ----------

pub const STEPS: usize = 5;

/// One step every second and a half: an app needs a moment to be there
pub fn routine() {
    let Some(st) = shared() else { return };
    let steps: Vec<String> = {
        let Ok(s) = st.try_borrow() else { return };
        (0..STEPS).filter_map(|i| s.store.data.prefs.get(&format!("rt_{i}")).cloned()).filter(|v| v != "Off" && v != "Run my routine").collect()
    };
    if steps.is_empty() {
        if let Some(ui) = ui_handle() {
            controller::toast(&ui, "The routine is empty: choose its steps in Settings, NOXEN Tools");
        }
    }
    for (i, step) in steps.into_iter().enumerate() {
        slint::Timer::single_shot(Duration::from_millis(1500 * i as u64), move || crate::nx::run_label(&step));
    }
}

// ---------- Music sleep timer ----------

thread_local! {
    static SLEEP: RefCell<Option<(Instant, slint::Timer)>> = const { RefCell::new(None) };
}

/// 0: no timer
pub fn stop_music_in(min: u64) {
    let new = (min > 0).then(|| {
        let t = slint::Timer::default();
        t.start(slint::TimerMode::SingleShot, Duration::from_secs(min * 60), || {
            SLEEP.with(|s| s.take());
            if let Some(ui) = ui_handle() {
                if ui.global::<Audio>().get_playing() {
                    ui.global::<Audio>().invoke_toggle();
                }
            }
        });
        (Instant::now() + Duration::from_secs(min * 60), t)
    });
    SLEEP.with(|s| *s.borrow_mut() = new);
}

pub fn music_left() -> Option<u64> {
    SLEEP.with(|s| s.borrow().as_ref().map(|(e, _)| e.saturating_duration_since(Instant::now()).as_secs().div_ceil(60)))
}

// ---------- Files ----------

thread_local! {
    static FOUND: RefCell<Option<(String, Vec<(String, String)>)>> = const { RefCell::new(None) };
}

/// What the last search found: (kind of search, (name, where and how big))
pub fn found() -> Option<(String, Vec<(String, String)>)> {
    FOUND.with(|f| f.borrow().clone())
}

pub fn set_found(kind: &str, v: Vec<(String, String)>) {
    FOUND.with(|f| *f.borrow_mut() = Some((kind.into(), v)));
}

pub fn same(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    let (Ok(mut a), Ok(mut b)) = (std::fs::File::open(a), std::fs::File::open(b)) else { return false };
    let (mut x, mut y) = (vec![0u8; 65536], vec![0u8; 65536]);
    loop {
        let Ok(n) = a.read(&mut x) else { return false };
        if n == 0 {
            return matches!(b.read(&mut y), Ok(0));
        }
        if b.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] {
            return false;
        }
    }
}

/// Files whose bytes are the same, each group with its size. Read whole and
/// compared, never guessed. Small ones don't matter and are left out
pub fn copies(list: &[(PathBuf, u64)]) -> Vec<(u64, Vec<PathBuf>)> {
    let mut by: BTreeMap<u64, Vec<&PathBuf>> = BTreeMap::new();
    for (p, n) in list.iter().filter(|(_, n)| *n >= 100_000) {
        by.entry(*n).or_default().push(p);
    }
    let mut out = Vec::new();
    for (n, files) in by.into_iter().rev().filter(|(_, f)| f.len() > 1) {
        let mut groups: Vec<Vec<PathBuf>> = Vec::new();
        for f in files {
            match groups.iter_mut().find(|g| same(&g[0], f)) {
                Some(g) => g.push(f.clone()),
                None => groups.push(vec![f.clone()]),
            }
        }
        out.extend(groups.into_iter().filter(|g| g.len() > 1).map(|g| (n, g)));
    }
    out
}

fn place(p: &Path) -> String {
    let d = p.parent().unwrap_or(Path::new("/"));
    d.strip_prefix(crate::files::home()).map(|d| d.display().to_string()).unwrap_or_else(|_| d.display().to_string())
}

fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// Off the interface's thread
pub fn find_copies() -> Vec<(String, String)> {
    let list: Vec<(PathBuf, u64)> = crate::media::scan(&crate::files::home()).into_iter().map(|e| (e.path, e.size)).collect();
    copies(&list)
        .into_iter()
        .take(60)
        .map(|(n, g)| (name(&g[0]), format!("{} x {}: {}", g.len(), crate::files::human_size(n), g.iter().map(|p| format!("{} ({})", name(p), place(p))).collect::<Vec<_>>().join(", "))))
        .collect()
}

pub fn find_big() -> Vec<(String, String)> {
    let mut v = crate::media::scan(&crate::files::home());
    v.sort_by_key(|e| std::cmp::Reverse(e.size));
    v.into_iter().take(40).map(|e| (e.name.clone(), format!("{}, {}", crate::files::human_size(e.size), place(&e.path)))).collect()
}

// ---------- Passwords and the network ----------

/// 16 characters without the ones that look alike
pub fn password() -> Option<String> {
    const SET: &[u8] = b"abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789-_!?";
    use std::io::Read;
    let mut f = std::fs::File::open("/dev/urandom").ok()?;
    let mut out = String::new();
    let mut b = [0u8; 1];
    while out.len() < 16 {
        f.read_exact(&mut b).ok()?;
        // the rest of the division would make some letters more likely
        let limit = 256 - 256 % SET.len();
        if (b[0] as usize) < limit {
            out.push(SET[b[0] as usize % SET.len()] as char);
        }
    }
    Some(out)
}

/// 10 MB from Cloudflare's test server, only when asked for
#[cfg(feature = "native")]
pub fn net_speed() -> Result<String, String> {
    use std::io::Read;
    let from = Instant::now();
    let r = ureq::get("https://speed.cloudflare.com/__down?bytes=10000000").timeout(Duration::from_secs(30)).call().map_err(|_| "No answer from the network".to_string())?;
    let ping = from.elapsed().as_millis();
    let (mut body, mut buf, mut n) = (r.into_reader(), vec![0u8; 65536], 0usize);
    let from = Instant::now();
    // slow networks: what came in 15 seconds is enough to know
    while from.elapsed() < Duration::from_secs(15) {
        match body.read(&mut buf) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(_) if n > 0 => break,
            Err(e) => return Err(e.to_string()),
        }
    }
    let s = from.elapsed().as_secs_f64().max(0.001);
    Ok(format!("{:.1} Mbit/s, first answer after {ping} ms", n as f64 * 8.0 / 1e6 / s))
}

// ---------- Sound and video ----------

static MOST: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);

/// The media volume never goes over this (Settings, NOXEN Tools)
pub fn loudest_allowed() -> f32 {
    MOST.load(Ordering::Relaxed) as f32 / 100.0
}

/// Second where this video was left, 0 from the beginning. "secs<tab>path"
pub fn video_at(p: &Prefs, path: &Path) -> u64 {
    let path = path.to_string_lossy();
    p.get("vid_at").and_then(|t| t.lines().filter_map(|l| l.split_once('\t')).find(|(_, x)| *x == path)?.0.parse().ok()).unwrap_or(0)
}

/// The list with this video in front. Seen to the end or barely begun: it
/// starts over. The last 30
pub fn keep_video(kept: &str, path: &Path, at: u64, all: u64) -> String {
    let path = path.to_string_lossy();
    let mut v: Vec<String> = kept.lines().filter(|l| l.split_once('\t').is_some_and(|(_, x)| x != path)).map(String::from).collect();
    if at >= 20 && at + 20 < all && !path.contains('\n') {
        v.insert(0, format!("{at}\t{path}"));
    }
    v.truncate(30);
    v.join("\n")
}

// ---------- More about files ----------

/// The folders of the home, the biggest first
pub fn folder_sizes() -> Vec<(String, String)> {
    let mut v: Vec<(u64, String)> = crate::files::list(&crate::files::home(), false).into_iter().filter(|e| e.kind == crate::files::Kind::Dir).map(|e| (crate::files::dir_size(&e.path), e.name)).collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|(n, d)| (d, crate::files::human_size(n))).collect()
}

/// The folder a file of Downloads belongs in (None: it stays)
fn shelf(k: crate::files::Kind) -> Option<&'static str> {
    use crate::files::Kind;
    match k {
        Kind::Image => Some("Pictures"),
        Kind::Video => Some("Videos"),
        Kind::Audio => Some("Music"),
        Kind::Pdf | Kind::Doc => Some("Documents"),
        _ => None,
    }
}

/// Downloads into Pictures, Videos, Music and Documents. A name that is
/// taken gets a number, nothing is replaced
pub fn sort_downloads() -> Vec<(String, String)> {
    let home = crate::files::home();
    let mut out = Vec::new();
    for e in crate::files::list(&home.join("Downloads"), false) {
        let Some(d) = shelf(e.kind) else { continue };
        let to = home.join(d);
        if std::fs::create_dir_all(&to).is_err() {
            continue;
        }
        out.push(match crate::files::transfer(&e.path, &to, true) {
            Ok(_) => (e.name, d.to_string()),
            Err(why) => (e.name, why),
        });
    }
    out
}

/// Text inside text files, Office files and PDFs
pub fn search_inside(words: &str) -> Vec<(String, String)> {
    use crate::files::Kind;
    let q = words.trim().to_lowercase();
    let from = Instant::now();
    let mut out = Vec::new();
    for e in crate::media::scan(&crate::files::home()) {
        // 2 GB of memory: huge files are left out, and it ends
        if e.size > 20_000_000 || out.len() >= 40 || from.elapsed() > Duration::from_secs(60) {
            continue;
        }
        let text = match e.kind {
            Kind::Text => std::fs::read(&e.path).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default(),
            Kind::Doc => crate::media::office_text(&e.path).unwrap_or_default(),
            Kind::Pdf => std::process::Command::new("pdftotext").arg(&e.path).arg("-").output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default(),
            _ => continue,
        };
        if let Some(l) = text.lines().find(|l| l.to_lowercase().contains(&q)) {
            out.push((e.name.clone(), format!("{}: {}", place(&e.path), l.trim().chars().take(120).collect::<String>())));
        }
    }
    out
}

/// 64 bits of how light goes from left to right: alike pictures differ in few
fn look_of(img: &image::DynamicImage) -> u64 {
    let g = img.resize_exact(9, 8, image::imageops::FilterType::Triangle).to_luma8();
    (0..64).fold(0, |h, i| {
        let (x, y) = (i % 8, i / 8);
        h << 1 | (g.get_pixel(x, y)[0] > g.get_pixel(x + 1, y)[0]) as u64
    })
}

/// Pictures that look the same: another size, another quality, a burst. The
/// newest 400, read one at a time
pub fn find_alike() -> Vec<(String, String)> {
    let mut groups: Vec<(u64, Vec<PathBuf>)> = Vec::new();
    let from = Instant::now();
    for e in crate::media::scan(&crate::files::home()).into_iter().filter(|e| e.kind == crate::files::Kind::Image).take(400) {
        if from.elapsed() > Duration::from_secs(180) {
            break;
        }
        let Ok(img) = image::open(&e.path) else { continue };
        let h = look_of(&img);
        // a plain picture (a scan, a drawing) looks like any other
        if h.count_ones() < 6 || h.count_zeros() < 6 {
            continue;
        }
        match groups.iter_mut().find(|(g, _)| (*g ^ h).count_ones() <= 4) {
            Some((_, v)) => v.push(e.path),
            None => groups.push((h, vec![e.path])),
        }
    }
    groups.into_iter().filter(|(_, v)| v.len() > 1).map(|(_, v)| (name(&v[0]), v[1..].iter().map(|p| format!("{} ({})", name(p), place(p))).collect::<Vec<_>>().join(", "))).collect()
}

// ---------- The code of the screen lock ----------

thread_local! {
    static WRONG: Cell<u32> = const { Cell::new(0) };
    static UNTIL: Cell<Option<Instant>> = const { Cell::new(None) };
    static MIX: Cell<bool> = const { Cell::new(false) };
    static WAIT: slint::Timer = slint::Timer::default();
}

/// Seconds to wait after this many wrong codes in a row: 30 after five,
/// then double, five minutes at most. Never locked out for good
fn wait_after(wrong: u32) -> u64 {
    if wrong < 5 || wrong % 5 != 0 { 0 } else { (30u64 << (wrong / 5 - 1).min(4)).min(300) }
}

pub fn must_wait() -> bool {
    UNTIL.with(|u| u.get()).is_some_and(|t| t > Instant::now())
}

pub fn right_code() {
    WRONG.with(|w| w.set(0));
}

pub fn wrong_code() {
    let n = WRONG.with(|w| {
        w.set(w.get() + 1);
        w.get()
    });
    // the last ten, for "Wrong codes" in Security
    let when = Local::now().format("%d %b, %H:%M").to_string();
    let kept = shared().and_then(|st| st.try_borrow().ok().and_then(|s| s.store.data.prefs.get("wrong_codes").cloned())).unwrap_or_default();
    controller::remember("wrong_codes", std::iter::once(when.as_str()).chain(kept.split(';').filter(|x| !x.is_empty())).take(10).collect::<Vec<_>>().join(";"));
    crate::plus::wrong_code(n);
    let s = wait_after(n);
    if s == 0 {
        return;
    }
    UNTIL.with(|u| u.set(Some(Instant::now() + Duration::from_secs(s))));
    show_wait();
    WAIT.with(|t| t.start(slint::TimerMode::Repeated, Duration::from_millis(500), show_wait));
}

fn show_wait() {
    let left = UNTIL.with(|u| u.get()).map(|t| t.saturating_duration_since(Instant::now()).as_millis().div_ceil(1000) as i32).unwrap_or(0);
    if left == 0 {
        WAIT.with(|t| t.stop());
    }
    if let Some(ui) = ui_handle() {
        ui.global::<Sys>().set_pin_wait(left);
    }
}

pub fn wrong_codes(p: &Prefs) -> Vec<String> {
    p.get("wrong_codes").map(|t| t.split(';').filter(|x| !x.is_empty()).map(String::from).collect()).unwrap_or_default()
}

/// The digits in another place, so fingerprints on the glass say nothing.
/// Back and OK stay where they are
pub fn mix_keys(ui: &AppWindow) {
    let mut d: Vec<u8> = (b'0'..=b'9').collect();
    d.rotate_left(1);
    if MIX.with(|m| m.get()) {
        use std::io::Read;
        let mut r = [0u8; 10];
        if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut r)).is_ok() {
            for i in (1..10).rev() {
                d.swap(i, r[i] as usize % (i + 1));
            }
        }
    }
    let mut v: Vec<slint::SharedString> = d.iter().map(|c| slint::SharedString::from((*c as char).to_string())).collect();
    v.insert(9, "<".into());
    v.push("OK".into());
    ui.global::<Sys>().set_pin_keys(slint::ModelRc::new(slint::VecModel::from(v)));
}

// ---------- The home ----------

/// Apps not opened for a month, the longest ago first. Counted from the day
/// this version came: `since` is that day
pub fn unused(last: &str, since: &str, today: chrono::NaiveDate, apps: &[(String, String)]) -> Vec<(String, i64)> {
    let day = |t: &str| chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d").ok();
    let seen: HashMap<&str, &str> = last.split(';').filter_map(|x| x.split_once(' ')).collect();
    let mut v: Vec<(String, i64)> = apps
        .iter()
        .filter_map(|(id, name)| {
            let d = day(seen.get(id.as_str()).copied().unwrap_or(since))?;
            Some((name.clone(), (today - d).num_days()))
        })
        .filter(|(_, n)| *n >= 30)
        .collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v
}

fn note_open(last: &str, id: &str, today: &str) -> String {
    std::iter::once(format!("{id} {today}")).chain(last.split(';').filter(|x| x.split_once(' ').is_some_and(|(a, _)| a != id)).map(String::from)).collect::<Vec<_>>().join(";")
}

/// What a kept home holds: order, Dock, folders
type Home = (Vec<String>, Vec<String>, Vec<crate::store::Folder>);

pub fn home_keep(s: &mut State) -> bool {
    let d = &s.store.data;
    let Ok(t) = serde_json::to_string(&(&d.app_order, &d.dock, &d.folders)) else { return false };
    s.store.data.prefs.insert("home_kept".into(), t);
    // where the icons were put, too
    let pins = s.store.data.prefs.get("nx_iconspots").cloned().unwrap_or_default();
    s.store.data.prefs.insert("home_kept_icons".into(), pins);
    s.store.save();
    true
}

pub fn home_back(ui: &AppWindow, s: &mut State) -> bool {
    let Some((order, dock, folders)) = s.store.data.prefs.get("home_kept").and_then(|t| serde_json::from_str::<Home>(t).ok()) else { return false };
    s.store.data.app_order = order;
    s.store.data.dock = dock;
    s.store.data.folders = folders;
    let pins = s.store.data.prefs.get("home_kept_icons").cloned().unwrap_or_default();
    crate::widgets::pins_back(&mut s.store.data.prefs, &pins);
    s.store.save();
    controller::relist(ui, s);
    true
}

/// Degrees around the colour wheel; greys (barely any colour) go last
fn hue(r: u8, g: u8, b: u8) -> i32 {
    let (r, g, b) = (r as i32, g as i32, b as i32);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    if d < 24 {
        return 1000 - max;
    }
    let h = if max == r { 60 * (g - b) / d } else if max == g { 120 + 60 * (b - r) / d } else { 240 + 60 * (r - g) / d };
    h.rem_euclid(360)
}

pub fn home_sort(ui: &AppWindow, s: &mut State, by_colour: bool) {
    let mut v: Vec<(String, String)> = controller::grid_apps(s).into_iter().map(|(id, n, _, _)| (id, crate::i18n::tr(&n).to_lowercase())).collect();
    v.sort_by(|a, b| a.1.cmp(&b.1));
    if by_colour {
        v.sort_by_key(|(id, _)| {
            let c = crate::style::app_tone(id).0.to_argb_u8();
            hue(c.red, c.green, c.blue)
        });
    }
    s.store.data.app_order = v.into_iter().map(|(id, _)| id).collect();
    crate::widgets::tidy(&mut s.store.data.prefs);
    s.store.save();
    controller::relist(ui, s);
}

// ---------- Rules in a file ----------

const RULES_HEAD: &str = "NOXEN rules 1";

fn rules_file() -> PathBuf {
    crate::files::home().join("Documents/NOXEN Rules.txt")
}

fn rule_key(k: &str) -> bool {
    let n = |t: &str| t.len() == 1 && t.chars().all(|c| c.is_ascii_digit());
    k.strip_prefix("rt_").is_some_and(n) || k.strip_prefix("fl_").and_then(|t| t.split_once('_')).is_some_and(|(a, b)| n(a) && matches!(b, "when" | "if" | "do"))
}

pub fn rules_out(p: &Prefs) -> std::io::Result<()> {
    let body: String = p.iter().filter(|(k, v)| rule_key(k) && *v != "Off").map(|(k, v)| format!("{k}={v}\n")).collect();
    std::fs::create_dir_all(crate::files::home().join("Documents"))?;
    std::fs::write(rules_file(), format!("{RULES_HEAD}\n{body}"))
}

/// Only rules and routine steps, and only what can be chosen here: a file
/// from someone else can't set anything else
fn read_rules(t: &str, ok: impl Fn(&str, &str) -> bool) -> Option<Vec<(String, String)>> {
    let mut l = t.lines();
    (l.next()?.trim() == RULES_HEAD).then_some(())?;
    Some(l.filter_map(|l| l.split_once('=')).filter(|(k, v)| rule_key(k) && ok(k, v)).map(|(k, v)| (k.to_string(), v.to_string())).collect())
}

pub fn rules_in(s: &mut State) -> Option<usize> {
    let v = read_rules(&std::fs::read_to_string(rules_file()).ok()?, |k, v| {
        if k.starts_with("rt_") { crate::nx::choices() } else { crate::flow::rule_choices(k) }.iter().any(|x| x == v)
    })?;
    s.store.data.prefs.retain(|k, _| !rule_key(k));
    let n = v.len();
    s.store.data.prefs.extend(v);
    s.store.save();
    Some(n)
}

// ---------- Hooks ----------

pub fn apply(p: &Prefs) {
    let o = |k: &str| p.get(k).map(String::as_str).unwrap_or("");
    MIX.with(|m| m.set(o("nx_mixpin") == "1"));
    MOST.store(o("nx_maxvol").trim_end_matches('%').parse().unwrap_or(100), Ordering::Relaxed);
    crate::player::set_tone(match o("nx_tone") { "More bass" => 1, "Clearer voices" => 2, "More treble" => 3, _ => 0 });
    crate::lists::load(p);
    NIGHT_QUIET.store(p.get("nx_nightquiet").map(|v| v == "1").unwrap_or(false), Ordering::Relaxed);
}

/// Every 30 s, with the other checks of the clock
pub fn tick(ui: &AppWindow) {
    let p = {
        let Some(st) = shared() else { return };
        let Ok(s) = st.try_borrow() else { return };
        if !s.live {
            return;
        }
        let keys = ["bat_days", "nx_bat80", "nx_slowcharge", "nx_prayer", "app_since"];
        keys.iter().filter_map(|k| Some((k.to_string(), s.store.data.prefs.get(*k)?.clone()))).collect::<Prefs>()
    };
    battery_tick(ui, &p);
    prayer_tick(&p);
    if !p.contains_key("app_since") {
        controller::remember("app_since", Local::now().format("%F").to_string());
    }
}

/// Turn the screen off now: the lock comes with it
pub fn lock_now(ui: &AppWindow) {
    ui.global::<Shell>().set_controls_open(false);
    controller::on_key(crate::keys::Key::Power);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn looks(v: &[(i64, i32, bool)]) -> VecDeque<Look> {
        v.iter().map(|(at, pct, charging)| Look { at: *at, pct: *pct, charging: *charging }).collect()
    }

    #[test]
    fn battery_rate() {
        assert_eq!(rate(&looks(&[(0, 90, false), (10, 88, false)])), None);
        assert_eq!(rate(&looks(&[(0, 90, false), (60, 80, false)])), Some(-10.0));
        // only since the charger came
        assert_eq!(rate(&looks(&[(0, 90, false), (60, 40, false), (61, 40, true), (91, 50, true)])), Some(20.0));
        assert_eq!(left(80, false, -10.0), Some(480));
        assert_eq!(left(50, true, 25.0), Some(120));
        assert_eq!(left(50, false, 0.0), None);
        assert_eq!(span(125), "2 h 5 min");
    }

    #[test]
    fn days_add_up() {
        let a = add_used("", "2026-12-21", 5);
        assert_eq!(a, "2026-12-21 5");
        assert_eq!(add_used(&a, "2026-12-21", 2), "2026-12-21 7");
        assert_eq!(add_used(&a, "2026-12-22", 3), "2026-12-22 3;2026-12-21 5");
    }

    #[test]
    fn prayers_in_order() {
        // Cairo, 21 June and 21 December
        for (day, tz) in [(172, 180), (355, 120)] {
            let t = prayers(30.04, 31.24, day, tz).unwrap();
            assert!(t.windows(2).all(|w| w[0] < w[1]), "{t:?}");
        }
        let t = prayers(30.04, 31.24, 355, 120).unwrap();
        // about 11:54 and 17:00
        assert!((t[2] - (11 * 60 + 54)).abs() <= 4, "noon {}", hm(t[2]));
        assert!((t[4] - 17 * 60).abs() <= 5, "sunset {}", hm(t[4]));
        assert_eq!(due(&t, t[3] + 1), Some(3));
        assert_eq!(due(&t, t[1]), None);
        // no night in the far north in June
        assert_eq!(prayers(70.0, 25.0, 172, 180), None);
    }

    #[test]
    fn codes() {
        assert_eq!(code_in("Your code is 482913"), Some("482913".into()));
        assert_eq!(code_in("كود التحقق 5521"), Some("5521".into()));
        for no in ["Lunch at 1230", "code 12", "code 1234 or 5678"] {
            assert_eq!(code_in(no), None, "{no}");
        }
    }

    #[test]
    fn same_bytes_only() {
        let d = std::env::temp_dir().join(format!("noxen-copies-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (a, b, c) = (vec![1u8; 200_000], vec![1u8; 200_000], { let mut v = vec![1u8; 200_000]; v[199_999] = 2; v });
        let list: Vec<(PathBuf, u64)> = [("a", a), ("b", b), ("c", c)].iter().map(|(n, v)| { std::fs::write(d.join(n), v).unwrap(); (d.join(n), 200_000) }).collect();
        assert_eq!(copies(&list), vec![(200_000, vec![d.join("a"), d.join("b")])]);
        for (p, _) in &list {
            let _ = std::fs::remove_file(p);
        }
        let _ = std::fs::remove_dir(&d);
    }

    #[test]
    fn videos_go_on() {
        let (a, b) = (Path::new("/v/a.mp4"), Path::new("/v/b.mp4"));
        let k = keep_video("", a, 300, 1000);
        let k = keep_video(&k, b, 40, 1000);
        let p = |k: &str| [("vid_at".to_string(), k.to_string())].into_iter().collect::<Prefs>();
        assert_eq!((video_at(&p(&k), a), video_at(&p(&k), b)), (300, 40));
        // seen to the end
        assert_eq!(video_at(&p(&keep_video(&k, a, 990, 1000)), a), 0);
    }

    #[test]
    fn alike_pictures() {
        let pic = |w: u32, h: u32, f: u32| image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(w, h, |x, y| {
            let v = (((x * 8 / w) * 37 + (y * 8 / h) * 71 * f) % 256) as u8;
            image::Rgb([v, v, v])
        }));
        let (a, small, other) = (look_of(&pic(640, 480, 1)), look_of(&pic(320, 240, 1)), look_of(&pic(640, 480, 5)));
        assert!((a ^ small).count_ones() <= 4);
        assert!((a ^ other).count_ones() > 4);
    }

    #[test]
    fn waits_grow_and_end() {
        assert_eq!([4, 5, 6, 10, 15, 20, 25, 500].map(wait_after), [0, 30, 0, 60, 120, 240, 300, 300]);
    }

    #[test]
    fn unused_apps() {
        let d = chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let apps = [("a", "A"), ("b", "B"), ("c", "C")].map(|(x, y)| (x.to_string(), y.to_string()));
        let last = note_open(&note_open("", "a", "2026-10-01"), "b", "2026-12-20");
        assert_eq!(unused(&last, "2026-11-20", d, &apps), vec![("A".into(), 82), ("C".into(), 32)]);
        assert_eq!(note_open(&last, "a", "2026-12-22"), "a 2026-12-22;b 2026-12-20");
    }

    #[test]
    fn colours_in_order() {
        assert_eq!((hue(255, 0, 0), hue(0, 255, 0), hue(0, 0, 255)), (0, 120, 240));
        assert!(hue(40, 40, 44) > 360);
    }

    #[test]
    fn rules_from_a_file() {
        let t = "NOXEN rules 1\nfl_0_when=Battery full\nlock_hash=x\nfl_0_do=Nonsense\nrt_1=Go home\n";
        let v = read_rules(t, |_, v| v != "Nonsense").unwrap();
        assert_eq!(v, vec![("fl_0_when".into(), "Battery full".into()), ("rt_1".into(), "Go home".into())]);
        assert!(read_rules("fl_0_when=Battery full", |_, _| true).is_none());
    }

    #[test]
    fn passwords() {
        let (a, b) = (password().unwrap(), password().unwrap());
        assert_eq!(a.len(), 16);
        assert_ne!(a, b);
    }
}
