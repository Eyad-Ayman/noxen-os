//! App lock, the clipboard that empties itself, opening times and the check
//! of the system's files. All of it stays on the tablet.
//!
//! App lock: an app in the list asks for the screen lock's PIN or pattern
//! before it opens, from anywhere (home, recent apps, notifications, Split
//! View, windows). Once given it stays open to you until the screen goes
//! off. It guards the interface: someone with a terminal or SSH and the
//! user's password still reaches the files.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

use slint::ComponentHandle;

use crate::controller::{shared, ui_handle, State};
use crate::{AppLockG, AppWindow, Shell, Sys, Wm};

/// What was asked for while the PIN is typed
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    Open(String, f32, f32, f32),
    Window(String),
    Split(String),
    Over(String),
    /// the App lock page itself (Settings)
    Page,
    /// the page of the hidden apps
    Hidden,
}

/// The App lock page in the unlocked set: no app has this id
const PAGE: &str = ":applock";

thread_local! {
    static LOCKED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    /// kids mode: the only apps that open without the PIN
    static KIDS: RefCell<Option<HashSet<String>>> = const { RefCell::new(None) };
    /// a guest has the tablet until the screen locks: the apps open to them
    static GUEST: RefCell<Option<HashSet<String>>> = const { RefCell::new(None) };
    /// the one app of an exam, and when it is over
    static EXAM: RefCell<Option<(String, Instant)>> = const { RefCell::new(None) };
    static OPENED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static WANT: RefCell<Option<Want>> = const { RefCell::new(None) };
    static CLIP_GEN: Cell<u32> = const { Cell::new(0) };
    static STARTED: RefCell<Option<(String, Instant)>> = const { RefCell::new(None) };
    static TIMES: RefCell<BTreeMap<String, Vec<u32>>> = const { RefCell::new(BTreeMap::new()) };
}

fn list(pref: Option<&String>) -> HashSet<String> {
    pref.map(|v| v.split(',').filter(|x| !x.is_empty()).map(String::from).collect()).unwrap_or_default()
}

pub fn is_locked(id: &str) -> bool {
    in_list(id) || KIDS.with(|k| blocked(k.borrow().as_ref(), id)) || GUEST.with(|k| blocked(k.borrow().as_ref(), id)) || exam().is_some_and(|(a, _)| a != id)
}

/// Under the App lock by its own switch
pub fn in_list(id: &str) -> bool {
    LOCKED.with(|l| l.borrow().contains(id))
}

fn blocked(kids: Option<&HashSet<String>>, id: &str) -> bool {
    kids.map(|k| !k.contains(id)).unwrap_or(false)
}

/// The app of the exam and the minutes left
pub fn exam() -> Option<(String, u64)> {
    EXAM.with(|e| e.borrow().as_ref().and_then(|(a, t)| Some((a.clone(), t.checked_duration_since(Instant::now())?.as_secs() / 60 + 1))))
}

pub fn exam_start(ui: &AppWindow, app: &str, minutes: u64) {
    OPENED.with(|o| o.borrow_mut().clear());
    EXAM.with(|e| *e.borrow_mut() = Some((app.to_string(), Instant::now() + std::time::Duration::from_secs(minutes * 60))));
    notes_again(ui);
    crate::nx::open_app(ui, app);
}

/// Over, by the PIN or by the time
pub fn exam_end(ui: &AppWindow) {
    if EXAM.with(|e| e.borrow_mut().take()).is_some() {
        notes_again(ui);
        crate::controller::toast(ui, "The exam is over");
    }
}

/// Every half minute
pub fn exam_tick(ui: &AppWindow) {
    if EXAM.with(|e| e.borrow().is_some()) && exam().is_none() {
        exam_end(ui);
    }
}

fn notes_again(ui: &AppWindow) {
    let w = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(0), move || {
        if let (Some(ui), Some(st)) = (w.upgrade(), crate::controller::shared()) {
            if let Ok(s) = st.try_borrow() {
                crate::controller::push_notifs(&ui, &s);
            }
        }
    });
}

/// What a guest can open unless other apps were chosen
const GUEST_APPS: &str = "browser,calculator,clock,weather,maps,camera,tube";

pub fn guest_apps(p: &BTreeMap<String, String>) -> String {
    p.get("guest_apps").cloned().unwrap_or_else(|| GUEST_APPS.into())
}

pub fn guest_on() -> bool {
    GUEST.with(|k| k.borrow().is_some())
}

/// The tablet in a guest's hands: from the lock screen's button, or by the
/// second PIN, which looks like an ordinary unlock. It ends when the screen
/// locks
pub fn guest_in(s: &State) {
    GUEST.with(|k| *k.borrow_mut() = Some(list(Some(&guest_apps(&s.store.data.prefs)))));
    OPENED.with(|o| o.borrow_mut().clear());
}

/// Is this the second PIN? Only the lock screen asks: everywhere else it is
/// a wrong code
pub fn second_pin(ui: &AppWindow, code: &str) -> bool {
    use slint::ComponentHandle;
    if ui.global::<Shell>().get_screen() != crate::ScreenId::Lock {
        return false;
    }
    let Some(st) = crate::controller::shared() else { return false };
    let Ok(s) = st.try_borrow() else { return false };
    let yes = s.store.data.prefs.get("lock_second").is_some_and(|h| *h == crate::ctl_settings::lock_hash(code));
    if yes {
        guest_in(&s);
        crate::controller::push_notifs(ui, &s);
    }
    yes
}

pub fn kids_on() -> bool {
    KIDS.with(|k| k.borrow().is_some())
}

/// Kids mode from the saved choices. `fresh`: just turned on, so what was
/// opened with the PIN asks again
pub fn read_kids(s: &State, fresh: bool) {
    let p = &s.store.data.prefs;
    let on = p.get("kids_on").map(|v| v == "1").unwrap_or(false);
    KIDS.with(|k| *k.borrow_mut() = on.then(|| list(p.get("kids_apps"))));
    if fresh {
        OPENED.with(|o| o.borrow_mut().clear());
    }
}

pub fn locked_count() -> usize {
    LOCKED.with(|l| l.borrow().len())
}

fn must_ask(locked: bool, opened: bool, lock_type: i32) -> bool {
    locked && !opened && lock_type != 0
}

/// True: the PIN is asked first and the caller stops here; what it wanted
/// is done again after the right code
pub fn hold(ui: &AppWindow, id: &str, want: Want) -> bool {
    let opened = OPENED.with(|o| o.borrow().contains(id));
    if !must_ask(is_locked(id), opened, ui.global::<Sys>().get_lock_type()) {
        return false;
    }
    ask(ui, want);
    true
}

fn ask(ui: &AppWindow, want: Want) {
    WANT.with(|w| *w.borrow_mut() = Some(want));
    ui.global::<AppLockG>().set_shown(true);
}

pub fn page_open() -> bool {
    OPENED.with(|o| o.borrow().contains(PAGE))
}

pub fn ask_page(ui: &AppWindow) {
    ask(ui, Want::Page);
}

pub fn ask_hidden(ui: &AppWindow) {
    ask(ui, Want::Hidden);
}

/// What the guest had open goes, the notifications come back
fn guest_left(ui: &AppWindow) {
    let w = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(0), move || {
        let Some(ui) = w.upgrade() else { return };
        ui.global::<Shell>().invoke_close_all();
        if let Some(st) = crate::controller::shared() {
            if let Ok(s) = st.try_borrow() {
                crate::controller::push_notifs(&ui, &s);
            }
        }
    });
}

/// Put an app under the lock, or take it out
pub fn set_locked(s: &mut State, id: &str, on: bool) {
    let mut l = list(s.store.data.prefs.get("app_locked"));
    if on {
        l.insert(id.to_string());
    } else {
        l.remove(id);
    }
    let mut v: Vec<String> = l.iter().cloned().collect();
    v.sort();
    s.store.data.prefs.insert("app_locked".into(), v.join(","));
    s.store.save();
    LOCKED.with(|k| *k.borrow_mut() = l);
    // a fresh lock counts at once
    OPENED.with(|o| o.borrow_mut().remove(id));
}

/// The screen went off: every locked app asks again
pub fn screen_off(ui: &AppWindow) {
    OPENED.with(|o| o.borrow_mut().clear());
    WANT.with(|w| w.borrow_mut().take());
    ui.global::<AppLockG>().set_shown(false);
    if GUEST.with(|g| g.borrow_mut().take()).is_some() {
        guest_left(ui);
    }
    crate::extra::mix_keys(ui);
}

pub fn wire(ui: &AppWindow, s: &State) {
    ui.global::<Sys>().on_guest_in(|| {
        let (Some(ui), Some(st)) = (ui_handle(), crate::controller::shared()) else { return };
        if let Ok(s) = st.try_borrow() {
            // only with the switch on: nothing else may open the tablet
            if s.store.data.prefs.get("nx_guest").map(String::as_str) == Some("1") {
                guest_in(&s);
                crate::controller::push_notifs(&ui, &s);
            }
        };
    });
    LOCKED.with(|l| *l.borrow_mut() = list(s.store.data.prefs.get("app_locked")));
    read_kids(s, false);
    #[cfg(feature = "native")]
    set_android_idle(s.store.data.prefs.get("android_idle").map(String::as_str).unwrap_or(""));
    ui.global::<AppLockG>().on_done(|| {
        let Some(ui) = ui_handle() else { return };
        let Some(want) = WANT.with(|w| w.borrow_mut().take()) else { return };
        let id = match &want {
            Want::Open(a, ..) | Want::Window(a) | Want::Split(a) | Want::Over(a) => a.clone(),
            Want::Page | Want::Hidden => PAGE.to_string(),
        };
        OPENED.with(|o| o.borrow_mut().insert(id));
        let wm = ui.global::<Wm>();
        match want {
            Want::Open(a, x, y, size) => ui.global::<Shell>().invoke_open_app(a.into(), x, y, size),
            Want::Window(a) => wm.invoke_open_win(a.into()),
            Want::Split(a) => wm.invoke_split(a.into()),
            Want::Over(a) => wm.invoke_slide_over(a.into()),
            Want::Page => crate::ctl_settings::refresh(&ui),
            Want::Hidden => crate::nx::open_hidden(&ui),
        }
    });
}

// ---------- The clipboard ----------

/// Something was copied: with the switch on it is forgotten a minute after
/// the last copy
pub fn copied() {
    let gen = CLIP_GEN.with(|g| {
        g.set(g.get().wrapping_add(1));
        g.get()
    });
    let on = shared()
        .and_then(|st| st.try_borrow().ok().map(|s| s.store.data.prefs.get("clip_clear").map(|v| v == "1").unwrap_or(false)))
        .unwrap_or(false);
    if on {
        slint::Timer::single_shot(Duration::from_secs(60), move || {
            if CLIP_GEN.with(|g| g.get()) == gen {
                crate::controller::clip_forget();
            }
        });
    }
}

// ---------- Opening times ----------

/// An outside app starts from nothing (no window of its own yet)
pub fn app_starting(id: &str) {
    STARTED.with(|s| *s.borrow_mut() = Some((id.to_string(), Instant::now())));
}

/// Its first picture is on the screen. Called on every frame: one look at
/// an empty slot when nothing is starting
pub fn app_shown(id: &str) {
    let ms = STARTED.with(|s| {
        let mut s = s.borrow_mut();
        if s.as_ref().map(|(a, _)| a == id) != Some(true) {
            return None;
        }
        s.take().map(|(_, t)| t.elapsed().as_millis() as u32)
    });
    if let Some(ms) = ms {
        eprintln!("open: {id} on screen in {ms} ms");
        TIMES.with(|t| {
            let mut t = t.borrow_mut();
            let v = t.entry(id.to_string()).or_default();
            v.push(ms);
            if v.len() > 5 {
                v.remove(0);
            }
        });
    }
}

/// (app id, the last time in ms, the average), slowest first
pub fn open_times() -> Vec<(String, u32, u32)> {
    let mut v: Vec<(String, u32, u32)> = TIMES.with(|t| {
        t.borrow().iter().filter_map(|(a, v)| Some((a.clone(), *v.last()?, v.iter().sum::<u32>() / v.len() as u32))).collect()
    });
    v.sort_by(|a, b| b.2.cmp(&a.2));
    v
}

pub fn seconds(ms: u32) -> String {
    format!("{}.{} s", ms / 1000, ms % 1000 / 100)
}

// ---------- Android at rest ----------

/// How long an Android app stays in the background before it closes.
/// 0, the default: when memory is short
#[cfg(feature = "native")]
pub fn set_android_idle(choice: &str) {
    let min = choice.split(' ').next().and_then(|n| n.parse().ok()).unwrap_or(0);
    crate::ctl_wl::ANDROID_IDLE_MIN.store(min, std::sync::atomic::Ordering::Relaxed);
}

// ---------- The system's files ----------

/// `apk audit --system`: "U path" changed, "X path" or "D path" missing
fn read_audit(out: &str) -> (Vec<String>, Vec<String>) {
    let (mut changed, mut missing) = (vec![], vec![]);
    for l in out.lines() {
        match l.split_once(' ') {
            Some(("U", p)) => changed.push(p.trim().to_string()),
            Some(("X" | "D", p)) => missing.push(p.trim().to_string()),
            _ => {}
        }
    }
    (changed, missing)
}

/// Every installed file against what its package says it should be. Reads
/// the whole system: a minute or so, off the main thread
pub fn check_files() -> String {
    let out = match std::process::Command::new("apk").args(["audit", "--system"]).output() {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).to_string(),
        Ok(o) => {
            let e = String::from_utf8_lossy(&o.stderr);
            return format!("Could not check: {}", e.lines().next().unwrap_or("apk gave no answer"));
        }
        Err(_) => return "Could not check: apk is not here".into(),
    };
    let (changed, missing) = read_audit(&out);
    if changed.is_empty() && missing.is_empty() {
        return "Every system file is as its package installed it".into();
    }
    let first: Vec<&str> = missing.iter().chain(&changed).take(4).map(String::as_str).collect();
    format!("{} changed, {} missing: {}", changed.len(), missing.len(), first.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_only_when_it_should() {
        assert!(must_ask(true, false, 1));
        assert!(must_ask(true, false, 2));
        // no PIN set: there is nothing to ask for
        assert!(!must_ask(true, false, 0));
        assert!(!must_ask(true, true, 1));
        assert!(!must_ask(false, false, 1));
    }

    #[test]
    fn kids_see_only_their_apps() {
        let k = list(Some(&"music,calculator".to_string()));
        assert!(blocked(Some(&k), "settings"));
        assert!(!blocked(Some(&k), "music"));
        assert!(!blocked(None, "settings"));
    }

    #[test]
    fn list_of_apps() {
        assert!(list(None).is_empty());
        assert_eq!(list(Some(&"mail,,notes".to_string())).len(), 2);
    }

    #[test]
    fn audit_lines() {
        let (c, m) = read_audit("U usr/bin/noxen-shell\nX usr/bin/foo\nA etc/new\nD lib/bar\n");
        assert_eq!(c, ["usr/bin/noxen-shell"]);
        assert_eq!(m, ["usr/bin/foo", "lib/bar"]);
    }

    #[test]
    fn opening_time() {
        app_starting("a");
        app_shown("b");
        assert!(open_times().is_empty());
        app_shown("a");
        app_shown("a");
        assert_eq!(open_times().len(), 1);
        assert_eq!(seconds(1240), "1.2 s");
    }
}
