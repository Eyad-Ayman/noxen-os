//! More of docs/IDEAS-300.md: what each app uses, a time limit an app, the
//! morning summary, lessons, revision cards, two-step codes and how the
//! storage is doing. Shown by rows in Settings, NOXEN Tools.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::Duration;

use chrono::{Datelike, Local, NaiveDate, Timelike};
use slint::ComponentHandle;

use crate::controller::{self, shared, ui_handle, State};
use crate::{AppWindow, Cal, Files, Shell, Sys};

type Prefs = BTreeMap<String, String>;

// ---------- Minutes and battery of each app ----------

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Use {
    pub secs: u32,
    /// percent of battery that went while it was in front
    pub pct: u32,
}

#[derive(Default)]
struct Today {
    day: String,
    apps: HashMap<String, Use>,
    /// seconds, percent, charging: at the last look
    last: Option<(i64, i32, bool)>,
    saved: i64,
}

thread_local! {
    static TODAY: RefCell<Today> = RefCell::new(Today::default());
    static OVER_SAID: RefCell<String> = const { RefCell::new(String::new()) };
    static HUNGRY_SAID: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// "2026-12-22|files 340 2;browser 1200 9"
fn keep_use(day: &str, m: &HashMap<String, Use>) -> String {
    let mut v: Vec<_> = m.iter().collect();
    v.sort_by(|a, b| b.1.secs.cmp(&a.1.secs).then(a.0.cmp(b.0)));
    format!("{day}|{}", v.iter().map(|(k, u)| format!("{k} {} {}", u.secs, u.pct)).collect::<Vec<_>>().join(";"))
}

fn read_use(t: &str, day: &str) -> HashMap<String, Use> {
    let Some((d, l)) = t.split_once('|') else { return HashMap::new() };
    if d != day {
        return HashMap::new();
    }
    l.split(';')
        .filter_map(|x| {
            let mut p = x.split(' ');
            Some((p.next()?.to_string(), Use { secs: p.next()?.parse().ok()?, pct: p.next()?.parse().ok()? }))
        })
        .collect()
}

/// More than 25% an hour, and enough of it to be sure
fn hungry(u: Use) -> bool {
    u.pct >= 8 && u.secs >= 600 && u.pct as u64 * 3600 / u.secs as u64 >= 25
}

fn front(ui: &AppWindow) -> String {
    let g = ui.global::<Shell>();
    if g.get_app_open() && !g.get_screen_off() { g.get_app_id().to_string() } else { String::new() }
}

/// Today's apps, the longest first
pub fn used() -> Vec<(String, Use)> {
    let mut v: Vec<(String, Use)> = TODAY.with(|t| t.borrow().apps.iter().map(|(k, u)| (k.clone(), *u)).collect());
    v.sort_by(|a, b| b.1.secs.cmp(&a.1.secs).then(a.0.cmp(&b.0)));
    v
}

fn count(ui: &AppWindow, p: &Prefs) {
    let (now, day) = (Local::now().timestamp(), Local::now().format("%F").to_string());
    let sys = ui.global::<Sys>();
    let (pct, charging) = (sys.get_battery(), sys.get_charging());
    let id = front(ui);
    let (u, save) = TODAY.with(|t| {
        let mut t = t.borrow_mut();
        if t.day != day {
            t.apps = read_use(p.get("app_use").map(String::as_str).unwrap_or(""), &day);
            t.day = day.clone();
            t.saved = now;
        }
        let before = t.last.replace((now, pct, charging));
        let (Some((at, was, plugged)), false) = (before, id.is_empty()) else { return (Use::default(), None) };
        let u = t.apps.entry(id.clone()).or_default();
        // a longer gap is the tablet asleep, not the app
        if (1..=90).contains(&(now - at)) {
            u.secs += (now - at) as u32;
            if !plugged && !charging && was > pct {
                u.pct += (was - pct) as u32;
            }
        }
        let u = *u;
        // every ten minutes: the storage wears with each write
        let save = (now - t.saved >= 600).then(|| {
            t.saved = now;
            keep_use(&day, &t.apps)
        });
        (u, save)
    });
    if let Some(v) = save {
        controller::remember("app_use", v);
    }
    if id.is_empty() {
        return;
    }
    if p.get("nx_hungry").map(|v| v == "1").unwrap_or(false) && hungry(u) && HUNGRY_SAID.with(|h| !h.borrow().contains(&id)) {
        HUNGRY_SAID.with(|h| h.borrow_mut().push(id.clone()));
        let name = app_name(&id);
        tell("settings", "Using a lot of battery", &name);
    }
    let most: u32 = p.get(&format!("limit_{id}")).and_then(|v| v.parse().ok()).and_then(|i: usize| LIMITS.get(i).copied()).unwrap_or(0);
    if most > 0 && u.secs >= most * 60 {
        let mark = format!("{day} {id}");
        if OVER_SAID.with(|o| o.replace(mark.clone())) != mark {
            tell("settings", "That was today's time for this app", &app_name(&id));
        }
        crate::nx::run("home");
    }
}

/// Minutes a day an app may be open; 0 no limit
pub const LIMITS: [u32; 6] = [0, 15, 30, 60, 120, 180];

pub fn app_name(id: &str) -> String {
    controller::app_names().into_iter().find(|(a, _)| a == id).map(|(_, n)| n).unwrap_or_else(|| id.to_string())
}

pub fn minutes(secs: u32) -> String {
    if secs >= 3600 { format!("{} h {} min", secs / 3600, secs % 3600 / 60) } else { format!("{} min", secs / 60) }
}

pub(crate) fn tell(app: &'static str, title: &str, text: &str) {
    let (title, text) = (crate::i18n::tr(title), crate::i18n::tr(text));
    slint::Timer::single_shot(Duration::ZERO, move || {
        let (Some(ui), Some(st)) = (ui_handle(), shared()) else { return };
        let Ok(mut s) = st.try_borrow_mut() else { return };
        controller::post(&ui, &mut s, app, &title, &text, crate::feedback::Sound::Notification);
    });
}

/// A film, or an app with "No alerts while it is open": what arrives waits
/// in the shade
pub fn hushed(ui: &AppWindow, p: &Prefs) -> bool {
    let id = front(ui);
    !id.is_empty() && ((id == "files" && ui.global::<Files>().get_viewer() == "video") || p.get(&format!("still_{id}")).map(|v| v == "1").unwrap_or(false))
}

// ---------- The day ----------

/// Weekday as typed in a lesson, Monday 0
fn weekday(t: &str) -> Option<u32> {
    let t: String = t.to_lowercase().chars().take(3).collect();
    ["mon", "tue", "wed", "thu", "fri", "sat", "sun"].iter().position(|d| *d == t).map(|i| i as u32)
}

/// "Sun 10:00 Physics" as it is kept
pub fn lesson(t: &str) -> Option<String> {
    let mut p = t.splitn(3, ' ');
    let (d, h, name) = (weekday(p.next()?)?, p.next()?, p.next()?);
    let (h, m) = h.split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then(|| format!("{} {h:02}:{m:02} {name}", ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][d as usize]))
}

/// (weekday, minute of the day, name)
fn when(l: &str) -> Option<(u32, i32, &str)> {
    let mut p = l.splitn(3, ' ');
    let (d, h, name) = (weekday(p.next()?)?, p.next()?, p.next()?);
    let (h, m) = h.split_once(':')?;
    Some((d, h.parse::<i32>().ok()? * 60 + m.parse::<i32>().ok()?, name))
}

/// For sorting: the week begins on Saturday here
pub fn lesson_order(l: &str) -> i32 {
    when(l).map(|(d, m, _)| ((d as i32 + 2) % 7) * 1440 + m).unwrap_or(i32::MAX)
}

/// A lesson that begins within ten minutes
fn soon(list: &[String], day: u32, now: i32) -> Option<String> {
    list.iter().filter_map(|l| when(l)).find(|(d, m, _)| *d == day && (1..=10).contains(&(m - now))).map(|(_, m, n)| format!("{} {n}", crate::extra::hm(m)))
}

/// What today holds, a line each: events, lessons, tasks, days left, prayer
fn day_lines(s: &State, now: chrono::NaiveDateTime) -> Vec<String> {
    let p = &s.store.data.prefs;
    let min = now.hour() as i32 * 60 + now.minute() as i32;
    let clock = crate::extra::hm(min);
    let mut v: Vec<String> = s.store.events_on(&now.format("%F").to_string()).into_iter().filter(|e| e.time.as_str() >= clock.as_str()).take(3).map(|e| format!("{} {}", e.time, e.title)).collect();
    v.extend(crate::lists::read(p, "lessons").iter().filter_map(|l| when(l)).filter(|(d, m, _)| *d == now.weekday().num_days_from_monday() && *m >= min).take(3).map(|(_, m, n)| format!("{} {n}", crate::extra::hm(m))));
    let tasks = crate::lists::read(p, "tasks");
    v.extend(tasks.iter().take(3).cloned());
    let today = now.date();
    v.extend(crate::lists::read(p, "days").iter().filter(|l| l.as_str() >= today.format("%F").to_string().as_str()).take(1).map(|l| {
        let (a, b) = crate::lists::show("days", l, today);
        format!("{a}: {b}")
    }));
    if let Some(t) = crate::extra::prayers_today() {
        if let Some(i) = (0..6).filter(|i| *i != 1).find(|i| t[*i] >= min) {
            v.push(format!("{} {}", crate::i18n::tr(crate::extra::PRAYERS[i]), crate::extra::hm(t[i])));
        }
    }
    v
}

thread_local! {
    static LESSON_SAID: RefCell<String> = const { RefCell::new(String::new()) };
}

fn day_tick(ui: &AppWindow) {
    let now = Local::now().naive_local();
    let (lines, lessons, brief, told) = {
        let Some(st) = shared() else { return };
        let Ok(s) = st.try_borrow() else { return };
        let p = &s.store.data.prefs;
        (day_lines(&s, now), crate::lists::read(p, "lessons"), p.get("nx_morning").map(|v| v == "1").unwrap_or(false), p.get("brief_day").cloned().unwrap_or_default())
    };
    // the Up next card, when the calendar has nothing for it
    ui.global::<Cal>().set_day_text(lines.iter().take(4).cloned().collect::<Vec<_>>().join("\n").into());
    if let Some(l) = soon(&lessons, now.weekday().num_days_from_monday(), now.hour() as i32 * 60 + now.minute() as i32) {
        let mark = format!("{} {l}", now.format("%F"));
        if LESSON_SAID.with(|s| s.replace(mark.clone())) != mark {
            tell("calendar", "A lesson soon", &l);
        }
    }
    // the first time the screen is on between 6 and 11
    let today = now.format("%F").to_string();
    if brief && (6..11).contains(&now.hour()) && told != today {
        controller::remember("brief_day", today);
        tell("calendar", "Good morning", &if lines.is_empty() { crate::i18n::tr("Nothing planned for today") } else { lines.join("\n") });
    }
}

// ---------- Heat ----------

thread_local! {
    /// (hour, hottest) of the battery, the last day
    static HEAT: RefCell<Vec<(String, f32)>> = const { RefCell::new(Vec::new()) };
    static HOT_SAID: Cell<bool> = const { Cell::new(false) };
}

/// Hot while it charges, and cooler again: 43 and 40 degrees
fn too_hot(t: f32, said: bool) -> (bool, bool) {
    if t >= 43.0 && !said { (true, true) } else { (false, said && t > 40.0) }
}

fn heat_tick(ui: &AppWindow, p: &Prefs) {
    let Some(t) = crate::care::battery_temp() else { return };
    let hour = Local::now().format("%a %H:00").to_string();
    HEAT.with(|h| {
        let mut h = h.borrow_mut();
        match h.last_mut() {
            Some((x, m)) if *x == hour => *m = m.max(t),
            _ => h.push((hour, t)),
        }
        if h.len() > 24 {
            h.remove(0);
        }
    });
    if p.get("nx_hotcharge").map(|v| v == "0").unwrap_or(false) || !ui.global::<Sys>().get_charging() {
        HOT_SAID.with(|s| s.set(false));
        return;
    }
    let (say, said) = too_hot(t, HOT_SAID.with(|s| s.get()));
    HOT_SAID.with(|s| s.set(said));
    if say {
        tell("settings", "The battery is hot while charging", "Unplug the charger until it cools down");
    }
}

pub fn heat() -> Vec<(String, f32)> {
    HEAT.with(|h| h.borrow().iter().rev().cloned().collect())
}

// ---------- The network just joined ----------

thread_local! {
    static WIFI: Cell<Option<bool>> = const { Cell::new(None) };
}

fn net_tick() {
    let now = crate::system::wifi_connected();
    if WIFI.with(|w| w.replace(Some(now))) == Some(now) || !now {
        return;
    }
    crate::flow::name_network();
    crate::bg(|| {
        let ask = |a: &[&str]| std::process::Command::new("nmcli").args(a).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
        let open = is_open(&ask(&["-t", "-f", "IN-USE,SECURITY", "dev", "wifi", "list", "--rescan", "no"]));
        let portal = ask(&["networking", "connectivity", "check"]).trim() == "portal";
        let _ = slint::invoke_from_event_loop(move || {
            if portal {
                tell("settings", "This network wants you to sign in", "Open the browser: its page comes by itself");
            } else if open {
                tell("settings", "This Wi-Fi has no password", "Others nearby can see which sites you open. Not for banking or passwords");
            }
        });
    });
}

/// The network in use has no password, or the broken old kind
fn is_open(t: &str) -> bool {
    t.lines().find_map(|l| l.strip_prefix("*:")).is_some_and(|s| matches!(s.trim(), "" | "--" | "WEP"))
}

// ---------- The storage ----------

/// Files of installed packages that are not as they came. On a thread
pub fn system_files() -> Vec<(String, String)> {
    let Ok(o) = std::process::Command::new("apk").args(["audit", "--system"]).output() else { return vec![("apk".into(), "It could not be asked".into())] };
    changed(&String::from_utf8_lossy(&o.stdout))
}

/// "U usr/bin/x": changed, "X": gone. What was added is not a fault
fn changed(t: &str) -> Vec<(String, String)> {
    t.lines()
        .filter_map(|l| l.split_once(' '))
        .filter_map(|(k, f)| match k {
            "U" => Some((f.to_string(), "Changed".to_string())),
            "X" => Some((f.to_string(), "Missing".to_string())),
            _ => None,
        })
        .take(60)
        .collect()
}

/// The wear the storage chip reports: (worst of its two kinds of cells in
/// tenths of its life, true when its spare blocks run out)
fn worn(life: &str, spare: &str) -> Option<(u8, bool)> {
    let hex = |t: &str| u8::from_str_radix(t.trim().trim_start_matches("0x"), 16).ok();
    let w = life.split_whitespace().filter_map(hex).max().filter(|w| *w > 0)?;
    Some((w, hex(spare).unwrap_or(0) >= 2))
}

pub fn storage_health() -> String {
    let d = std::path::Path::new("/sys/block/mmcblk0/device");
    let r = |f: &str| std::fs::read_to_string(d.join(f)).unwrap_or_default();
    match worn(&r("life_time"), &r("pre_eol_info")) {
        Some((_, true)) => "Near its end: copy what matters elsewhere".into(),
        Some((w, _)) if w >= 11 => "Past the life it was made for".into(),
        Some((w, _)) => format!("{} to {}% of its life used", (w as u32 - 1) * 10, w as u32 * 10),
        None => "The chip does not say".into(),
    }
}

/// "2026-12-22 5120;..." free MB of each day, two weeks
fn add_free(kept: &str, day: &str, mb: u64) -> String {
    let mut v: Vec<String> = kept.split(';').filter(|x| !x.is_empty() && !x.starts_with(day)).map(String::from).collect();
    v.insert(0, format!("{day} {mb}"));
    v.truncate(14);
    v.join(";")
}

/// Days until it is full at the pace of these days. None: fewer than three
/// days known, or it does not fill up
fn full_in(kept: &str) -> Option<i64> {
    let v: Vec<(NaiveDate, i64)> = kept.split(';').filter_map(|x| x.split_once(' ')).filter_map(|(d, n)| Some((NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()?, n.parse().ok()?))).collect();
    let (new, old) = (v.first()?, v.last()?);
    let days = (new.0 - old.0).num_days();
    let gone = old.1 - new.1;
    (days >= 3 && gone > 0).then(|| new.1 * days / gone)
}

pub fn space_words(p: &Prefs) -> String {
    match full_in(p.get("space_days").map(String::as_str).unwrap_or("")) {
        Some(d) if d > 730 => "More than two years".into(),
        Some(d) => format!("About {d} days"),
        None => "It is not filling up, or not known yet".into(),
    }
}

fn space_tick(p: &Prefs) {
    let day = Local::now().format("%F").to_string();
    let kept = p.get("space_days").cloned().unwrap_or_default();
    if kept.starts_with(&day) {
        return;
    }
    let mb = crate::care::sample().home_free_mb;
    if mb > 0 {
        controller::remember("space_days", add_free(&kept, &day, mb));
    }
}

/// The SD card: writes 32 MB in a file of its own, waits until they are on
/// the card, removes it. On a thread
pub fn card_speed() -> String {
    use std::io::Write;
    let Some(dir) = card() else { return "No SD card".into() };
    let f = dir.join(".noxen-speed-test");
    let run = || -> std::io::Result<f64> {
        // never over a file that is there
        let mut o = std::fs::OpenOptions::new().write(true).create_new(true).open(&f)?;
        let block = vec![0xA5u8; 1 << 20];
        let from = std::time::Instant::now();
        let r = (0..32).try_for_each(|_| o.write_all(&block)).and_then(|_| o.sync_all());
        let s = from.elapsed().as_secs_f64().max(0.001);
        drop(o);
        let _ = std::fs::remove_file(&f);
        r.map(|_| 32.0 / s)
    };
    match run() {
        Ok(v) if v < 6.0 => format!("{v:.1} MB/s: slow, films and copies will take long"),
        Ok(v) => format!("{v:.1} MB/s"),
        Err(e) => format!("{}: {e}", crate::i18n::tr("The card can't be written")),
    }
}

fn card() -> Option<PathBuf> {
    let t = std::fs::read_to_string("/proc/mounts").ok()?;
    card_in(&t).map(PathBuf::from)
}

pub(crate) fn card_in(mounts: &str) -> Option<String> {
    mounts.lines().filter_map(|l| l.split_once(' ')).find(|(d, _)| d.starts_with("/dev/mmcblk") && !d.starts_with("/dev/mmcblk0")).and_then(|(_, r)| r.split(' ').next()).map(|m| m.replace("\\040", " "))
}

// ---------- Revision cards ----------

/// After "I knew it" a card comes back later and later (days), after "Not
/// yet" tomorrow
const STEPS: [i64; 6] = [1, 2, 4, 8, 16, 32];

/// `cards_at`: "2026-12-24 2<tab>question"
fn due(cards: &[String], at: &str, today: NaiveDate) -> Vec<String> {
    let when: HashMap<&str, NaiveDate> = at.lines().filter_map(|l| l.split_once('\t')).filter_map(|(a, q)| Some((q, NaiveDate::parse_from_str(a.split(' ').next()?, "%Y-%m-%d").ok()?))).collect();
    cards.iter().filter(|c| c.split_once('=').is_some_and(|(q, _)| when.get(q).is_none_or(|d| *d <= today))).cloned().collect()
}

fn answered(at: &str, q: &str, knew: bool, today: NaiveDate) -> String {
    let step = at.lines().filter_map(|l| l.split_once('\t')).find(|(_, x)| *x == q).and_then(|(a, _)| a.split(' ').nth(1)?.parse::<usize>().ok());
    let step = match (knew, step) {
        (true, Some(s)) => (s + 1).min(STEPS.len() - 1),
        _ => 0,
    };
    let mut v: Vec<String> = at.lines().filter(|l| l.split_once('\t').is_some_and(|(_, x)| x != q)).map(String::from).collect();
    v.push(format!("{} {step}\t{q}", today + chrono::Duration::days(STEPS[step])));
    v.join("\n")
}

thread_local! {
    static OPEN: Cell<bool> = const { Cell::new(false) };
}

/// (question, answer once asked for, how many wait)
pub fn card_now(p: &Prefs) -> Option<(String, Option<String>, usize)> {
    let v = due(&crate::lists::read(p, "cards"), p.get("cards_at").map(String::as_str).unwrap_or(""), Local::now().date_naive());
    let (q, a) = v.first()?.split_once('=')?;
    Some((q.to_string(), OPEN.with(|o| o.get()).then(|| a.to_string()), v.len()))
}

pub fn card_open(on: bool) {
    OPEN.with(|o| o.set(on));
}

pub fn card_done(s: &mut State, knew: bool) {
    card_open(false);
    let Some((q, _, _)) = card_now(&s.store.data.prefs) else { return };
    let at = answered(s.store.data.prefs.get("cards_at").map(String::as_str).unwrap_or(""), &q, knew, Local::now().date_naive());
    s.store.data.prefs.insert("cards_at".into(), at);
    s.store.save();
}

// ---------- Two-step codes ----------

/// The letters of the secret, A-Z and 2-7
fn base32(t: &str) -> Option<Vec<u8>> {
    let (mut acc, mut bits, mut out) = (0u32, 0, Vec::new());
    for c in t.chars().filter(|c| !matches!(c, ' ' | '-' | '=')) {
        let v = match c.to_ascii_uppercase() {
            c @ 'A'..='Z' => c as u32 - 'A' as u32,
            c @ '2'..='7' => c as u32 - '2' as u32 + 26,
            _ => return None,
        };
        acc = (acc << 5 | v) & 0xFFFFF;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    (out.len() >= 10).then_some(out)
}

/// RFC 6238: six digits, a new one every 30 seconds
#[cfg(feature = "native")]
fn code(secret: &[u8], at: u64) -> String {
    use sha1::{Digest, Sha1};
    let sha = |parts: [&[u8]; 2]| -> Vec<u8> {
        let mut h = Sha1::new();
        h.update(parts[0]);
        h.update(parts[1]);
        h.finalize().to_vec()
    };
    let mut key = if secret.len() > 64 { sha([secret, &[]]) } else { secret.to_vec() };
    key.resize(64, 0);
    let pad = |x: u8| key.iter().map(|b| b ^ x).collect::<Vec<u8>>();
    let h = sha([&pad(0x5c), &sha([&pad(0x36), &(at / 30).to_be_bytes()])]);
    let o = (h[19] & 15) as usize;
    let n = u32::from_be_bytes([h[o] & 0x7f, h[o + 1], h[o + 2], h[o + 3]]);
    format!("{:06}", n % 1_000_000)
}

/// Encrypted with the other secrets, never in the settings file
fn secrets() -> Vec<(String, String)> {
    crate::vault::get("totp").map(|t| t.lines().filter_map(|l| l.split_once('\t')).map(|(a, b)| (a.to_string(), b.to_string())).collect()).unwrap_or_default()
}

fn keep_secrets(v: &[(String, String)]) -> bool {
    let t = v.iter().map(|(a, b)| format!("{a}\t{b}")).collect::<Vec<_>>().join("\n");
    crate::vault::set("totp", (!v.is_empty()).then_some(t.as_str()))
}

pub fn accounts() -> Vec<String> {
    secrets().into_iter().map(|x| x.0).collect()
}

/// "Name = SECRET"
pub fn account_add(t: &str) -> Result<(), &'static str> {
    let (name, secret) = t.split_once('=').ok_or("Type it like: Name = the secret letters")?;
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let secret = secret.trim().to_string();
    if name.is_empty() || base32(&secret).is_none() {
        return Err("The secret is letters A to Z and digits 2 to 7");
    }
    let mut v = secrets();
    v.retain(|x| x.0 != name);
    v.push((name, secret));
    if keep_secrets(&v) { Ok(()) } else { Err("Unlock the tablet with its PIN first") }
}

pub fn account_drop(name: &str) -> bool {
    let mut v = secrets();
    v.retain(|x| x.0 != name);
    keep_secrets(&v)
}

/// The code of now and how many seconds it still works
#[cfg(feature = "native")]
pub fn account_code(name: &str) -> Option<(String, u64)> {
    let now = Local::now().timestamp().max(0) as u64;
    let s = secrets().into_iter().find(|x| x.0 == name)?.1;
    Some((code(&base32(&s)?, now), 30 - now % 30))
}

#[cfg(not(feature = "native"))]
pub fn account_code(_name: &str) -> Option<(String, u64)> {
    None
}

// ---------- Hooks ----------

/// Every half minute while the screen is on
pub fn tick(ui: &AppWindow) {
    let p = {
        let Some(st) = shared() else { return };
        let Ok(s) = st.try_borrow() else { return };
        if !s.live {
            return;
        }
        let id = front(ui);
        let limit = format!("limit_{id}");
        ["app_use", "nx_hungry", "nx_hotcharge", "space_days", limit.as_str()].iter().filter_map(|k| Some((k.to_string(), s.store.data.prefs.get(*k)?.clone()))).collect::<Prefs>()
    };
    count(ui, &p);
    heat_tick(ui, &p);
    space_tick(&p);
    net_tick();
    day_tick(ui);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(t: &str) -> NaiveDate {
        NaiveDate::parse_from_str(t, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn use_is_kept_for_the_day() {
        let m: HashMap<String, Use> = [("files".to_string(), Use { secs: 340, pct: 2 }), ("browser".to_string(), Use { secs: 1200, pct: 9 })].into_iter().collect();
        let t = keep_use("2026-12-22", &m);
        assert_eq!(t, "2026-12-22|browser 1200 9;files 340 2");
        assert_eq!(read_use(&t, "2026-12-22"), m);
        assert!(read_use(&t, "2026-12-23").is_empty());
        assert!(hungry(Use { secs: 1200, pct: 9 }) && !hungry(Use { secs: 3600, pct: 9 }) && !hungry(Use { secs: 60, pct: 2 }));
    }

    #[test]
    fn lessons() {
        assert_eq!(lesson("sunday 9:05 Physics lab").as_deref(), Some("Sun 09:05 Physics lab"));
        assert!(lesson("Someday 9:05 X").is_none() && lesson("Sun 25:00 X").is_none() && lesson("Sun 9:00").is_none());
        let l = vec!["Sun 09:05 Physics".to_string()];
        assert_eq!(soon(&l, 6, 536).as_deref(), Some("09:05 Physics"));
        assert_eq!(soon(&l, 6, 545), None);
        assert_eq!(soon(&l, 5, 536), None);
        assert!(lesson_order("Sat 08:00 A") < lesson_order("Sun 08:00 B") && lesson_order("Sun 08:00 B") < lesson_order("Fri 08:00 C"));
    }

    #[test]
    fn storage() {
        assert_eq!(worn("0x01 0x03\n", "0x01\n"), Some((3, false)));
        assert_eq!(worn("0x0b 0x01", "0x03"), Some((11, true)));
        assert_eq!(worn("", ""), None);
        assert_eq!(full_in("2026-12-22 1000;2026-12-12 2000"), Some(10));
        assert_eq!(full_in("2026-12-22 2000;2026-12-12 1000"), None);
        assert_eq!(full_in("2026-12-22 1000;2026-12-21 2000"), None);
        assert_eq!(add_free("2026-12-21 9", "2026-12-22", 5), "2026-12-22 5;2026-12-21 9");
        assert_eq!(card_in("/dev/mmcblk0p24 / ext4 rw 0 0\n/dev/mmcblk1p1 /media/My\\040card vfat rw 0 0").as_deref(), Some("/media/My card"));
        assert_eq!(card_in("/dev/mmcblk0p24 / ext4 rw 0 0"), None);
    }

    #[test]
    fn audit() {
        assert_eq!(changed("U usr/bin/a\nA usr/bin/b\nX usr/lib/c\n"), vec![("usr/bin/a".into(), "Changed".into()), ("usr/lib/c".into(), "Missing".into())]);
    }

    #[test]
    fn open_networks() {
        assert!(is_open(" :WPA2\n*:\n") && is_open("*:WEP"));
        assert!(!is_open("*:WPA2 WPA3\n :\n") && !is_open(" :\n"));
    }

    #[test]
    fn heat_is_said_once() {
        assert_eq!(too_hot(44.0, false), (true, true));
        assert_eq!(too_hot(44.0, true), (false, true));
        assert_eq!(too_hot(39.0, true), (false, false));
    }

    #[test]
    fn cards_come_back() {
        let cards = vec!["one=1".to_string(), "two=2".to_string()];
        let t = d("2026-12-22");
        assert_eq!(due(&cards, "", t).len(), 2);
        let at = answered("", "one", true, t);
        assert_eq!(at, "2026-12-23 0\tone");
        assert_eq!(due(&cards, &at, t), vec!["two=2".to_string()]);
        let at = answered(&at, "one", true, d("2026-12-23"));
        assert_eq!(at, "2026-12-25 1\tone");
        assert_eq!(answered(&at, "one", false, d("2026-12-25")), "2026-12-26 0\tone");
    }

    #[cfg(feature = "native")]
    #[test]
    fn two_step_codes() {
        // the numbers of RFC 6238, last six digits
        let k = base32("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ").unwrap();
        assert_eq!(k, b"12345678901234567890");
        assert_eq!(code(&k, 59), "287082");
        assert_eq!(code(&k, 1111111109), "081804");
        assert_eq!(code(&k, 20000000000), "353130");
        assert!(base32("no1").is_none());
    }
}
