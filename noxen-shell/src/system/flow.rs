//! What the tablet does by itself, and what it remembers of what was done:
//! Spaces (the Dock, hidden apps, gestures and alerts kept together under a
//! name), rules ("charger connected: Do Not Disturb on"), sets of gestures,
//! Undo, a second tap before a radio goes off, apps closed once you leave
//! them, the first Wi-Fi network, and the lists of file and camera use.
//!
//! The rules ride on `nx::tick`: nothing of its own wakes the processor.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::Local;
use slint::ComponentHandle;

use crate::controller::{self, model, shared, toast, ui_handle, State};
use crate::{AppWindow, Nx, Perf, Shell, Sys, Wm};

type Prefs = BTreeMap<String, String>;

fn later(f: impl FnOnce(&AppWindow) + 'static) {
    slint::Timer::single_shot(Duration::ZERO, move || {
        if let Some(ui) = ui_handle() {
            f(&ui);
        }
    });
}

// ---------- Spaces ----------

pub const SPACES: [&str; 4] = ["Work", "Study", "Home", "Play"];

/// What a Space keeps besides the Dock and the two switches
const SPACE_KEYS: [&str; 14] = [
    "hidden_apps", "notif_off", "g_dbl", "g_hold", "g_edgel", "g_edger", "g_3up", "g_3down", "g_3tap", "powerapp", "volkeys", "nx_widgets",
    "nx_labels", "nx_smartdock",
];

#[derive(serde::Serialize, serde::Deserialize, Default, Clone, PartialEq, Debug)]
struct Space {
    dock: Vec<String>,
    dnd: bool,
    dark: bool,
    prefs: BTreeMap<String, String>,
}

fn space_prefs(p: &Prefs) -> BTreeMap<String, String> {
    SPACE_KEYS.iter().filter_map(|k| Some((k.to_string(), p.get(*k)?.clone()))).collect()
}

/// The choices of a Space over the present ones. One it was saved without
/// goes back to its default
fn put_space(p: &mut Prefs, sp: &Space) {
    for k in SPACE_KEYS {
        match sp.prefs.get(k) {
            Some(v) => p.insert(k.to_string(), v.clone()),
            None => p.remove(k),
        };
    }
}

fn read_space(s: &State, i: usize) -> Option<Space> {
    serde_json::from_str(s.store.data.prefs.get(&format!("space_{i}"))?).ok()
}

pub fn space_saved(s: &State, i: usize) -> bool {
    read_space(s, i).is_some()
}

/// The Space in use (None: none opened yet)
pub fn space_now(s: &State) -> Option<usize> {
    s.store.data.prefs.get("space_now").and_then(|v| v.parse().ok())
}

pub fn save_space(ui: &AppWindow, s: &mut State, i: usize) {
    let Some(name) = SPACES.get(i) else { return };
    let sp = Space { dock: s.store.data.dock.clone(), dnd: s.toggle_on("dnd"), dark: s.toggle_on("dark"), prefs: space_prefs(&s.store.data.prefs) };
    let Ok(t) = serde_json::to_string(&sp) else { return };
    s.store.data.prefs.insert(format!("space_{i}"), t);
    s.store.data.prefs.insert("space_now".into(), i.to_string());
    s.store.save();
    toast(ui, &format!("{}: {}", crate::i18n::tr(name), crate::i18n::tr("saved as the tablet is now")));
}

/// After the caller is done: it takes the shell state
pub fn open_space(i: usize) {
    later(move |ui| {
        let Some(st) = shared() else { return };
        let sp = {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let Some(sp) = read_space(&s, i) else { return };
            put_space(&mut s.store.data.prefs, &sp);
            s.store.data.dock = sp.dock.clone();
            s.store.data.prefs.insert("space_now".into(), i.to_string());
            s.store.save();
            crate::wm::apply_prefs(ui, &s.store.data.prefs);
            controller::relist(ui, &s);
            sp
        };
        set_toggle(ui, "dnd", sp.dnd);
        set_toggle(ui, "dark", sp.dark);
        toast(ui, &format!("{}: {}", crate::i18n::tr("Space"), crate::i18n::tr(SPACES[i])));
    });
}

/// The saved Space after the one in use, around
fn next_of(saved: &[usize], now: Option<usize>) -> Option<usize> {
    now.and_then(|n| saved.iter().find(|i| **i > n)).or(saved.first()).copied()
}

pub fn next_space(ui: &AppWindow) {
    let next = shared().and_then(|st| {
        let s = st.try_borrow().ok()?;
        let saved: Vec<usize> = (0..SPACES.len()).filter(|i| space_saved(&s, *i)).collect();
        next_of(&saved, space_now(&s))
    });
    match next {
        Some(i) => open_space(i),
        None => toast(ui, "No Space saved yet: Settings, Multitasking & desktop, Spaces"),
    }
}

// ---------- Rules ----------

pub const RULES: usize = 5;

/// The switches a rule sets: what it says, which one, on or off
const SETS: [(&str, &str, bool); 10] = [
    ("Do Not Disturb on", "dnd", true),
    ("Do Not Disturb off", "dnd", false),
    ("Dark theme on", "dark", true),
    ("Dark theme off", "dark", false),
    ("Battery Saver on", "eco", true),
    ("Battery Saver off", "eco", false),
    ("Wi-Fi on", "wifi", true),
    ("Wi-Fi off", "wifi", false),
    ("Bluetooth on", "bt", true),
    ("Bluetooth off", "bt", false),
];

const EVENTS: [&str; 6] = ["Charger connected", "Charger disconnected", "Battery at 20%", "Battery full", "Wi-Fi connected", "Wi-Fi lost"];

/// The second thing that must be true
const IFS: [&str; 8] = ["While charging", "On battery", "With Wi-Fi", "Without Wi-Fi", "From 22:00 to 7:00", "From 7:00 to 22:00", "Battery over 50%", "Battery under 50%"];

fn holds(cond: &str, now: Seen) -> bool {
    let night = !(7..22).contains(&now.minute.div_euclid(60).rem_euclid(24));
    match cond {
        "While charging" => now.charging,
        "On battery" => !now.charging,
        "With Wi-Fi" => now.wifi,
        "Without Wi-Fi" => !now.wifi,
        "From 22:00 to 7:00" => night,
        "From 7:00 to 22:00" => !night,
        "Battery over 50%" => now.battery > 50,
        "Battery under 50%" => now.battery < 50,
        _ => true,
    }
}

fn look(ui: &AppWindow) -> Seen {
    let sys = ui.global::<Sys>();
    Seen {
        battery: sys.get_battery(),
        charging: sys.get_charging(),
        wifi: crate::system::wifi_connected(),
        minute: Local::now().naive_local().and_utc().timestamp().div_euclid(60),
    }
}

/// The name of the network just joined, for the rules that wait for it
pub fn name_network() {
    crate::bg(|| {
        let Ok(o) = std::process::Command::new("nmcli").args(["-t", "-f", "TYPE,NAME", "connection", "show", "--active"]).output() else { return };
        let name = String::from_utf8_lossy(&o.stdout).lines().find_map(|l| l.strip_prefix("802-11-wireless:")).map(|n| n.replace("\\:", ":").replace("\\\\", "\\"));
        if let Some(n) = name {
            let _ = slint::invoke_from_event_loop(move || event(&format!("On network: {n}")));
        }
    });
}

/// The choices of a row of the Rules page: `fl_<n>_when`, `fl_<n>_do`
pub fn rule_choices(k: &str) -> Vec<String> {
    let mut v = vec!["Off".to_string()];
    if k.ends_with("_when") {
        v.extend(EVENTS.iter().map(|e| e.to_string()));
        v.extend((0..24).map(|h| format!("At {h:02}:00")));
        v.extend(known().unwrap_or_default().into_iter().map(|k| format!("On network: {}", k.name)));
        v.extend(controller::app_names().into_iter().map(|(id, _)| format!("Opened: {id}")));
    } else if k.ends_with("_if") {
        v[0] = "Always".into();
        v.extend(IFS.map(String::from));
    } else {
        v.extend(SETS.iter().map(|s| s.0.to_string()));
        v.extend(["Free memory", "Turn the screen off", "Play or pause", "Run my routine"].map(String::from));
        v.extend(SPACES.iter().map(|s| format!("Space: {s}")));
    }
    v
}

/// What is set for this event, in the order of the page
fn todo(p: &Prefs, event: &str, now: Seen) -> Vec<String> {
    (0..RULES)
        .filter(|i| p.get(&format!("fl_{i}_when")).map(String::as_str) == Some(event))
        .filter(|i| p.get(&format!("fl_{i}_if")).is_none_or(|c| holds(c, now)))
        .filter_map(|i| p.get(&format!("fl_{i}_do")).cloned())
        .filter(|d| d != "Off")
        .collect()
}

pub fn rules_on(p: &Prefs) -> usize {
    let set = |k: String| p.get(&k).map(|v| v != "Off").unwrap_or(false);
    (0..RULES).filter(|i| set(format!("fl_{i}_when")) && set(format!("fl_{i}_do"))).count()
}

/// Something happened: the rules for it are done, after the caller
pub fn event(name: &str) {
    let name = name.to_string();
    later(move |ui| {
        let list = {
            let Some(st) = shared() else { return };
            let Ok(s) = st.try_borrow() else { return };
            if rules_on(&s.store.data.prefs) == 0 {
                return;
            }
            todo(&s.store.data.prefs, &name, look(ui))
        };
        for d in list {
            eprintln!("rule: {name}: {d}");
            act(ui, &d);
        }
    });
}

fn act(ui: &AppWindow, what: &str) {
    if let Some((_, id, on)) = SETS.iter().find(|s| s.0 == what) {
        set_toggle(ui, id, *on);
    } else if let Some(i) = what.strip_prefix("Space: ").and_then(|n| SPACES.iter().position(|s| *s == n)) {
        if shared().and_then(|st| st.try_borrow().ok().map(|s| space_saved(&s, i))).unwrap_or(false) {
            open_space(i);
        }
    } else {
        match what {
            "Free memory" => ui.global::<Perf>().invoke_clean_ram(),
            "Run my routine" => crate::extra::routine(),
            // the action is the power key: pressed again it would turn it on
            "Turn the screen off" if !ui.global::<Shell>().get_screen_off() => crate::nx::run("sleep"),
            "Play or pause" => crate::nx::run("play"),
            _ => {}
        }
    }
}

thread_local! {
    /// a tap from the code, not from a finger: no second tap is asked
    static SURE: Cell<bool> = const { Cell::new(false) };
    static ARMED: RefCell<Option<(String, Instant)>> = const { RefCell::new(None) };
}

/// A Control Center switch put on or off, whatever it was. The caller must
/// not hold the state
fn set_toggle(ui: &AppWindow, id: &str, on: bool) {
    let now = shared().and_then(|st| st.try_borrow().ok().map(|s| s.toggle_on(id)));
    if now != Some(!on) {
        return;
    }
    if id == "eco" {
        controller::set_saver(ui, on);
        return;
    }
    SURE.with(|s| s.set(true));
    ui.global::<Sys>().invoke_toggle(id.into());
    SURE.with(|s| s.set(false));
}

/// Reading: Night Light and Do Not Disturb together, on or off
pub fn reading(ui: &AppWindow) {
    let warm = shared().and_then(|st| st.try_borrow().ok().map(|s| s.store.data.prefs.get("nightlight").map(|v| v == "1").unwrap_or(false)));
    let Some(warm) = warm else { return };
    ui.global::<Sys>().invoke_toggle("night".into());
    set_toggle(ui, "dnd", !warm);
    controller::toast(ui, if warm { "Reading mode off" } else { "Reading mode on: warm screen, no alerts" });
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Seen {
    battery: i32,
    charging: bool,
    wifi: bool,
    /// minutes of local time
    minute: i64,
}

/// What happened between two looks. After a sleep the last hour counts, not
/// the whole night
fn between(a: Seen, b: Seen) -> Vec<String> {
    let mut v = Vec::new();
    if a.battery > 20 && b.battery <= 20 && !b.charging {
        v.push("Battery at 20%".to_string());
    }
    if a.battery < 100 && b.battery >= 100 {
        v.push("Battery full".into());
    }
    if a.wifi != b.wifi {
        v.push(if b.wifi { "Wi-Fi connected" } else { "Wi-Fi lost" }.into());
    }
    for m in (a.minute + 1).max(b.minute - 59)..=b.minute {
        if m.rem_euclid(60) == 0 {
            v.push(format!("At {:02}:00", m.div_euclid(60).rem_euclid(24)));
        }
    }
    v
}

thread_local! {
    static SEEN: Cell<Option<Seen>> = const { Cell::new(None) };
    /// apps to close once left: how many looks they were away
    static AWAY: RefCell<HashMap<String, u32>> = RefCell::new(HashMap::new());
}

/// With `nx::tick`
pub fn tick(ui: &AppWindow) {
    let (rules, live) = {
        let Some(st) = shared() else { return };
        let Ok(s) = st.try_borrow() else { return };
        (rules_on(&s.store.data.prefs) > 0, s.live)
    };
    if !live {
        return;
    }
    if rules {
        let now = look(ui);
        if let Some(before) = SEEN.with(|s| s.replace(Some(now))) {
            for e in between(before, now) {
                event(&e);
            }
        }
    } else {
        SEEN.with(|s| s.set(None));
    }
    close_left(ui);
}

// ---------- Apps closed once left ----------

/// Apps with a process of their own can be closed; NOXEN's live in the shell
pub fn can_close(id: &str, android: bool) -> bool {
    android || id.starts_with("linux.") || id == "browser"
}

/// Two looks away (half a minute to a minute) and it is closed, as from the
/// recent apps
fn close_left(ui: &AppWindow) {
    let g = ui.global::<Shell>();
    let front = if g.get_app_open() { g.get_app_id().to_string() } else { String::new() };
    let gone: Vec<String> = {
        let Some(st) = shared() else { return };
        let Ok(s) = st.try_borrow() else { return };
        s.recents
            .iter()
            .filter(|r| can_close(&r.id, r.android) && crate::nx::listed(&s, "bg_off", &r.id))
            .filter(|r| r.id != front && !crate::wm::has_window(&r.id))
            .map(|r| r.id.clone())
            .collect()
    };
    let close: Vec<String> = AWAY.with(|a| {
        let mut a = a.borrow_mut();
        a.retain(|k, _| gone.contains(k));
        for id in &gone {
            *a.entry(id.clone()).or_insert(0) += 1;
        }
        let v: Vec<String> = a.iter().filter(|(_, n)| **n >= 2).map(|(k, _)| k.clone()).collect();
        for id in &v {
            a.remove(id);
        }
        v
    });
    for id in close {
        later(move |ui| ui.global::<Shell>().invoke_close_recent(id.into()));
    }
}

// ---------- Sets of gestures ----------

pub const GESTURE_SETS: [(&str, &str, [&str; 7]); 3] = [
    ("None", "Only the usual gestures", ["Off"; 7]),
    ("Simple", "Double tap turns the screen off, three fingers down take a screenshot", ["Turn the screen off", "Off", "Off", "Off", "Off", "Take a screenshot", "Off"]),
    (
        "Everything",
        "Edges for recent apps and Control Center, three fingers for search, screenshot and one-handed use",
        ["Turn the screen off", "Off", "Recent apps", "Control Center", "Command search", "Take a screenshot", "Bring the top closer"],
    ),
];

const GESTURE_KEYS: [(&str, &str); 7] = [
    ("g_dbl", "Double tap on an empty spot"),
    ("g_hold", "Hold an empty spot"),
    ("g_edgel", "Left edge, upper part"),
    ("g_edger", "Right edge, upper part"),
    ("g_3up", "Three fingers up"),
    ("g_3down", "Three fingers down"),
    ("g_3tap", "Three-finger tap"),
];

pub fn use_set(s: &mut State, i: usize) {
    let Some((_, _, set)) = GESTURE_SETS.get(i) else { return };
    for ((k, _), v) in GESTURE_KEYS.iter().zip(set) {
        s.store.data.prefs.insert(k.to_string(), v.to_string());
    }
    s.store.save();
}

/// The set these choices are (None: chosen one by one)
pub fn set_now(p: &Prefs) -> Option<usize> {
    GESTURE_SETS.iter().position(|(_, _, set)| GESTURE_KEYS.iter().zip(set).all(|((k, _), v)| p.get(*k).map(String::as_str).unwrap_or("Off") == *v))
}

/// Choices that get in each other's way, each in a sentence
pub fn conflicts(p: &Prefs, buttons: bool) -> Vec<String> {
    let tr = crate::i18n::tr;
    let on: Vec<(&str, &str, &str)> =
        GESTURE_KEYS.iter().filter_map(|(k, n)| p.get(*k).map(|v| (*k, *n, v.as_str()))).filter(|(_, _, v)| !matches!(*v, "" | "Off")).collect();
    let mut out = Vec::new();
    for (i, a) in on.iter().enumerate() {
        if let Some(b) = on[i + 1..].iter().find(|b| b.2 == a.2) {
            out.push(format!("{} + {}: {}", tr(a.1), tr(b.1), tr("both do the same thing")));
        }
    }
    let has = |k: &str| on.iter().any(|g| g.0 == k);
    if buttons && (has("g_edgel") || has("g_edger")) {
        out.push(tr("The edges work only with gesture navigation, and buttons are on now"));
    }
    if has("g_hold") {
        out.push(tr("Holding an empty spot no longer opens the home screen menu"));
    }
    if has("g_3up") || has("g_3down") || has("g_3tap") {
        out.push(tr("Three fingers also reach the app under them: a map or a game may move"));
    }
    out
}

// ---------- Undo ----------

thread_local! {
    #[allow(clippy::type_complexity)]
    static UNDO: RefCell<Option<Box<dyn FnOnce(&AppWindow)>>> = const { RefCell::new(None) };
    static UNDO_GEN: Cell<u32> = const { Cell::new(0) };
}

/// Says what was done, with Undo beside it for six seconds
pub fn offer(ui: &AppWindow, text: &str, back: impl FnOnce(&AppWindow) + 'static) {
    UNDO.with(|u| *u.borrow_mut() = Some(Box::new(back)));
    ui.global::<Nx>().set_undo_text(crate::i18n::tr(text).into());
    let gen = UNDO_GEN.with(|g| {
        g.set(g.get().wrapping_add(1));
        g.get()
    });
    slint::Timer::single_shot(Duration::from_secs(6), move || {
        if UNDO_GEN.with(|g| g.get()) == gen {
            UNDO.with(|u| u.borrow_mut().take());
            if let Some(ui) = ui_handle() {
                ui.global::<Nx>().set_undo_text("".into());
            }
        }
    });
}

// ---------- A second tap ----------

/// Control Center, with the switch on: the first tap on a radio only asks.
/// True: stop here
pub fn must_confirm(ui: &AppWindow, s: &State, id: &str) -> bool {
    let name = match id {
        "wifi" => "Wi-Fi",
        "bt" => "Bluetooth",
        "airplane" => "Airplane mode",
        "dati" => "Mobile data",
        _ => return false,
    };
    if SURE.with(|x| x.get()) || !ui.global::<Shell>().get_controls_open() || s.store.data.prefs.get("nx_confirm").map(|v| v != "1").unwrap_or(true) {
        return false;
    }
    let again = ARMED.with(|a| a.borrow_mut().take()).map(|(x, t)| x == id && t.elapsed() < Duration::from_secs(3)).unwrap_or(false);
    if again {
        return false;
    }
    ARMED.with(|a| *a.borrow_mut() = Some((id.to_string(), Instant::now())));
    toast(ui, &format!("{}: {}", crate::i18n::tr(name), crate::i18n::tr("tap again to change it")));
    true
}

// ---------- What was done ----------

const KEEP: usize = 80;

/// (when, what, which)
pub type Done = (String, &'static str, String);

static FILE_LOG: Mutex<VecDeque<Done>> = Mutex::new(VecDeque::new());
static USE_LOG: Mutex<VecDeque<Done>> = Mutex::new(VecDeque::new());

fn log(l: &Mutex<VecDeque<Done>>, what: &'static str, which: &str) {
    let mut l = l.lock().unwrap_or_else(|e| e.into_inner());
    let e = (Local::now().format("%d %b, %H:%M").to_string(), what, which.to_string());
    // the camera tries again every few seconds: one line a minute is enough
    if l.front() != Some(&e) {
        l.push_front(e);
        l.truncate(KEEP);
    }
}

/// A file was copied, moved, renamed or deleted. From any thread, in memory
/// only: a restart forgets it
pub fn file_done(what: &'static str, p: &std::path::Path) {
    log(&FILE_LOG, what, &p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
}

/// An app got the camera or the microphone
pub fn used(what: &'static str, app: &str) {
    log(&USE_LOG, what, app);
    let key = format!("{what}/{app}");
    let _ = slint::invoke_from_event_loop(move || {
        let Some(st) = crate::controller::shared() else { return };
        let Ok(mut s) = st.try_borrow_mut() else { return };
        let now = chrono::Local::now().format("%Y-%m").to_string();
        let v = count(s.store.data.prefs.get("use_month").map(String::as_str).unwrap_or(""), &now, &key);
        s.store.data.prefs.insert("use_month".into(), v);
        s.store.save();
    });
}

/// "2026-12;Camera/camera=3;...": how often each app used what, this month
/// and the one before
fn count(old: &str, now: &str, key: &str) -> String {
    let mut months: Vec<(String, std::collections::BTreeMap<String, u32>)> = months(old);
    if months.first().is_none_or(|m| m.0 != now) {
        months.insert(0, (now.into(), Default::default()));
    }
    months.truncate(2);
    *months[0].1.entry(key.replace([';', '=', '|'], "")).or_default() += 1;
    months.iter().map(|(m, v)| std::iter::once(m.clone()).chain(v.iter().map(|(k, n)| format!("{k}={n}"))).collect::<Vec<_>>().join(";")).collect::<Vec<_>>().join("|")
}

pub fn months(s: &str) -> Vec<(String, std::collections::BTreeMap<String, u32>)> {
    s.split('|')
        .filter(|m| !m.is_empty())
        .map(|m| {
            let mut p = m.split(';');
            (p.next().unwrap_or("").to_string(), p.filter_map(|x| x.split_once('=')).filter_map(|(k, n)| Some((k.to_string(), n.parse().ok()?))).collect())
        })
        .collect()
}

#[cfg(test)]
mod month_tests {
    #[test]
    fn counted_by_the_month() {
        let a = super::count("", "2026-12", "Camera/camera");
        let a = super::count(&a, "2026-12", "Camera/camera");
        assert_eq!(a, "2026-12;Camera/camera=2");
        let b = super::count(&a, "2027-01", "Microphone/x");
        assert_eq!(b, "2027-01;Microphone/x=1|2026-12;Camera/camera=2");
        assert_eq!(super::months(&super::count(&b, "2027-02", "Camera/x")).len(), 2);
    }
}

pub fn files_done() -> Vec<Done> {
    FILE_LOG.lock().map(|l| l.iter().cloned().collect()).unwrap_or_default()
}

pub fn uses() -> Vec<Done> {
    USE_LOG.lock().map(|l| l.iter().cloned().collect()).unwrap_or_default()
}

pub fn forget_logs() {
    for l in [&FILE_LOG, &USE_LOG] {
        l.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

// ---------- The first Wi-Fi network ----------

#[derive(Clone, PartialEq, Debug)]
pub struct Known {
    pub uuid: String,
    pub name: String,
    pub first: bool,
}

/// `None`: not read yet
static KNOWN: Mutex<Option<Vec<Known>>> = Mutex::new(None);

/// nmcli -t -f UUID,TYPE,AUTOCONNECT-PRIORITY,NAME connection show
fn read_known(t: &str) -> Vec<Known> {
    let mut v: Vec<(i32, Known)> = t
        .lines()
        .filter_map(|l| {
            let mut p = l.splitn(4, ':');
            let (uuid, kind, prio, name) = (p.next()?, p.next()?, p.next()?, p.next()?);
            if kind != "802-11-wireless" {
                return None;
            }
            Some((prio.parse().unwrap_or(0), Known { uuid: uuid.into(), name: name.replace("\\:", ":").replace("\\\\", "\\"), first: false }))
        })
        .collect();
    let top = v.iter().map(|x| x.0).max().unwrap_or(0);
    for (p, k) in v.iter_mut() {
        k.first = top > 0 && *p == top;
    }
    let mut v: Vec<Known> = v.into_iter().map(|x| x.1).collect();
    v.sort_by_key(|k| (!k.first, k.name.to_lowercase()));
    v
}

fn ask_known() -> Vec<Known> {
    std::process::Command::new("nmcli")
        .args(["-t", "-f", "UUID,TYPE,AUTOCONNECT-PRIORITY,NAME", "connection", "show"])
        .output()
        .map(|o| read_known(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

pub fn known() -> Option<Vec<Known>> {
    KNOWN.lock().ok().and_then(|k| k.clone())
}

fn keep_known(v: Vec<Known>) {
    if let Ok(mut k) = KNOWN.lock() {
        *k = Some(v);
    }
}

/// Reads the saved networks, then the open page again
pub fn load_known() {
    crate::bg(|| {
        keep_known(ask_known());
        let _ = slint::invoke_from_event_loop(|| later(crate::ctl_settings::refresh));
    });
}

/// The network joined first when several are in reach. On a thread: nmcli
/// takes a moment
pub fn set_first(uuid: &str) -> Option<String> {
    let mut ok = true;
    for k in ask_known() {
        let p = if k.uuid == uuid { "10" } else { "0" };
        if k.uuid == uuid || k.first {
            ok &= std::process::Command::new("nmcli")
                .args(["connection", "modify", "uuid", &k.uuid, "connection.autoconnect-priority", p])
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
        }
    }
    keep_known(ask_known());
    Some(if ok { "Saved: this network is joined first" } else { "NetworkManager refused the change" }.to_string())
}

// ---------- Split View suggestions ----------

/// The app's pair first, then the ones opened lately
fn suggest(cur: &str, pairs: &[(String, String)], recent: &[String], most: usize) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    let mates = pairs.iter().filter_map(|(a, b)| if a == cur { Some(b) } else if b == cur { Some(a) } else { None });
    for id in mates.chain(recent) {
        if id != cur && !v.contains(id) {
            v.push(id.clone());
        }
    }
    v.truncate(most);
    v
}

fn push_suggestions(ui: &AppWindow) {
    let cur = ui.global::<Shell>().get_app_id().to_string();
    let recent: Vec<String> = {
        let Some(st) = shared() else { return };
        let Ok(s) = st.try_borrow() else { return };
        s.recents.iter().map(|r| r.id.clone()).filter(|id| !crate::nx::hidden(&s, id)).collect()
    };
    let ids = suggest(&cur, &crate::nx::pairs(), &recent, 4);
    ui.global::<Nx>().set_suggest(model(controller::entries_for(ui, &ids)));
}

/// The second row of the Dock: the usual apps of this hour or the last
/// ones, without those the Dock already shows
fn push_dock_row(ui: &AppWindow) {
    let ids: Vec<String> = {
        let Some(st) = shared() else { return };
        let Ok(s) = st.try_borrow() else { return };
        let mut v = crate::nx::usual(&s).unwrap_or_default();
        v.extend(s.recents.iter().map(|r| r.id.clone()));
        v.retain(|id| !crate::nx::hidden(&s, id) && !s.store.data.dock.contains(id));
        suggest("", &[], &v, 6)
    };
    ui.global::<Nx>().set_suggest(model(controller::entries_for(ui, &ids)));
}

// ---------- Wiring ----------

/// With `nx::apply`
pub fn apply(ui: &AppWindow, prefs: &Prefs) {
    let nx = ui.global::<Nx>();
    let o = |k: &str| prefs.get(k).map(String::as_str).unwrap_or("");
    nx.set_dim_others(o("nx_dimwin") == "1");
    nx.set_win_anim(match o("nx_winanim") { "Slide up" => 1, "Fade" => 2, "None" => 3, _ => 0 });
    #[cfg(feature = "device")]
    i_slint_backend_linuxkms::set_pointer_scale(match o("nx_pointer") { "Large" => 150, "Very large" => 220, _ => 100 });
}

pub fn wire(ui: &AppWindow) {
    let nx = ui.global::<Nx>();
    nx.on_undo(|| {
        let Some(ui) = ui_handle() else { return };
        ui.global::<Nx>().set_undo_text("".into());
        if let Some(f) = UNDO.with(|u| u.borrow_mut().take()) {
            f(&ui);
        }
    });
    nx.on_suggest_now(|| {
        if let Some(ui) = ui_handle() {
            if ui.global::<Wm>().get_picking() > 0 {
                push_suggestions(&ui);
            } else {
                push_dock_row(&ui);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefs(v: &[(&str, &str)]) -> Prefs {
        v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    #[test]
    fn a_space_goes_and_comes_back() {
        let mut p = prefs(&[("g_dbl", "Go home"), ("hidden_apps", "notes"), ("lang", "ar")]);
        let sp = Space { dock: vec!["files".into()], dnd: true, dark: false, prefs: space_prefs(&p) };
        let sp: Space = serde_json::from_str(&serde_json::to_string(&sp).unwrap()).unwrap();
        p.insert("g_dbl".into(), "Off".into());
        p.insert("volkeys".into(), "Songs".into());
        put_space(&mut p, &sp);
        // what it had is back, what it had not is the default, the rest is left alone
        assert_eq!(p, prefs(&[("g_dbl", "Go home"), ("hidden_apps", "notes"), ("lang", "ar")]));
        assert!(!space_prefs(&p).contains_key("lang"));
    }

    #[test]
    fn spaces_go_around() {
        assert_eq!(next_of(&[], None), None);
        assert_eq!(next_of(&[0, 2], None), Some(0));
        assert_eq!(next_of(&[0, 2], Some(0)), Some(2));
        assert_eq!(next_of(&[0, 2], Some(2)), Some(0));
    }

    #[test]
    fn rules() {
        let p = prefs(&[("fl_0_when", "At 07:00"), ("fl_0_do", "Dark theme off"), ("fl_1_when", "At 07:00"), ("fl_1_do", "Off"), ("fl_2_when", "Battery full")]);
        let now = Seen { battery: 40, charging: false, wifi: true, minute: 23 * 60 };
        assert_eq!(todo(&p, "At 07:00", now), ["Dark theme off"]);
        assert!(todo(&p, "Battery full", now).is_empty());
        // the second condition
        for (c, yes) in [("Always", true), ("While charging", false), ("From 22:00 to 7:00", true), ("Battery under 50%", true), ("Without Wi-Fi", false)] {
            let p = prefs(&[("fl_0_when", "At 07:00"), ("fl_0_do", "Dark theme off"), ("fl_0_if", c)]);
            assert_eq!(todo(&p, "At 07:00", now).len(), yes as usize, "{c}");
        }
        assert_eq!(rules_on(&p), 1);
        for w in EVENTS {
            assert!(rule_choices("fl_0_when").contains(&w.to_string()));
        }
    }

    #[test]
    fn events_between_two_looks() {
        let a = Seen { battery: 21, charging: false, wifi: true, minute: 6 * 60 + 59 };
        assert!(between(a, a).is_empty());
        assert_eq!(between(a, Seen { battery: 20, wifi: false, minute: 7 * 60, ..a }), ["Battery at 20%", "Wi-Fi lost", "At 07:00"]);
        assert!(between(a, Seen { battery: 20, charging: true, ..a }).is_empty());
        // asleep from 6:59 to 12:30: only the last hour, not six rules at once
        assert_eq!(between(a, Seen { minute: 12 * 60 + 30, ..a }), ["At 12:00"]);
        // each hour once, whatever the looks are
        let b = Seen { minute: 7 * 60, ..a };
        assert!(between(b, Seen { minute: 7 * 60 + 1, ..a }).is_empty());
    }

    #[test]
    fn gesture_sets_use_real_actions() {
        for (_, _, set) in GESTURE_SETS {
            for v in set {
                assert!(v == "Off" || crate::nx::action_of(v).is_some(), "{v}");
            }
        }
        assert_eq!(set_now(&Prefs::new()), Some(0));
        assert_eq!(set_now(&prefs(&[("g_dbl", "Go home")])), None);
        assert!(conflicts(&Prefs::new(), true).is_empty());
        assert_eq!(conflicts(&prefs(&[("g_dbl", "Go home"), ("g_edgel", "Go home")]), true).len(), 2);
    }

    #[test]
    fn saved_networks() {
        let v = read_known("a-1:802-11-wireless:0:Home\\: 5G\nb-2:802-11-wireless:10:Office\nc-3:loopback:0:lo\n");
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].name.as_str(), v[0].first), ("Office", true));
        assert_eq!((v[1].name.as_str(), v[1].first), ("Home: 5G", false));
        // none chosen yet
        assert!(!read_known("a-1:802-11-wireless:0:Home").iter().any(|k| k.first));
    }

    #[test]
    fn suggestions() {
        let pairs = [("notes".to_string(), "files".to_string())];
        let recent: Vec<String> = ["mail", "files", "notes", "maps", "music", "code"].iter().map(|s| s.to_string()).collect();
        assert_eq!(suggest("files", &pairs, &recent, 4), ["notes", "mail", "maps", "music"]);
    }
}
