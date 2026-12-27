//! The hand first: what runs behind the interface waits while a finger is on
//! the glass, a dragged thing meets the finger instead of trailing it, and
//! every late frame is written down with its reason.
//!
//! The same counts make the smoothness test: the same motions, driven by the
//! clock, on each version of the system. A version that lost more than a few
//! frames against the one before says so.
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use slint::ComponentHandle;

use crate::controller::{ui_handle, State};
use crate::ctl_settings::{act as row, h, note, sw, val};
use crate::{AppWindow, Icons, SRow, Shell};

/// Work may begin this long after the last touch
const QUIET: u64 = 900;
/// Never kept waiting longer than this: a long read of a book is one touch after another
const PATIENCE: u64 = 20_000;

static LAST: AtomicU64 = AtomicU64::new(0);

fn now() -> u64 {
    static T: OnceLock<Instant> = OnceLock::new();
    T.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// A finger came down, moved or left
pub fn touched() {
    LAST.store(now(), Relaxed);
}

fn wait_for(since: u64, waited: u64) -> Option<u64> {
    (since < QUIET && waited < PATIENCE).then(|| (QUIET - since).max(50))
}

/// Blocks a background thread while the hand is busy. Never on the interface
pub fn quiet() {
    let from = now();
    loop {
        let last = LAST.load(Relaxed);
        let since = if last == 0 { u64::MAX } else { now().saturating_sub(last) };
        match wait_for(since, now().saturating_sub(from)) {
            Some(ms) => std::thread::sleep(Duration::from_millis(ms)),
            None => return,
        }
    }
}

/// Work nobody waits for: after the hand, and behind everything else
pub fn later<F: FnOnce() + Send + 'static>(f: F) {
    crate::bg(move || {
        #[cfg(all(feature = "native", target_os = "linux"))]
        // SAFETY: this thread's own place in the queue, nothing else
        unsafe {
            libc::setpriority(libc::PRIO_PROCESS, 0, 10);
        }
        #[cfg(not(target_arch = "wasm32"))]
        quiet();
        f();
    });
}

pub fn apply(on: bool) {
    let _ = on;
    #[cfg(feature = "device")]
    i_slint_backend_linuxkms::set_touch_ahead(if on { 8 } else { 0 });
}

// ---------- Late frames ----------

#[derive(Clone, PartialEq, Debug)]
struct Late {
    when: String,
    ms: u32,
    why: &'static str,
    app: String,
}

thread_local! {
    static SEEN: std::cell::RefCell<std::collections::VecDeque<Late>> = const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
}

/// (drawn, late) since the start
fn counts() -> (u32, u32) {
    #[cfg(feature = "device")]
    return i_slint_backend_linuxkms::frames_and_late();
    #[cfg(not(feature = "device"))]
    (0, 0)
}

/// A half minute in which a quarter of the frames came late
fn heavy(drawn: u32, late: u32) -> bool {
    drawn >= 150 && late * 4 >= drawn
}

/// Two such half minutes in a row: the glass goes solid until the next start,
/// or until its switch in Settings is touched
fn lighter(ui: &AppWindow) {
    thread_local! { static BEFORE: std::cell::Cell<(u32, u32, u32)> = const { std::cell::Cell::new((0, 0, 0)) }; }
    let (d, l) = counts();
    let (d0, l0, row) = BEFORE.with(|b| b.get());
    let row = if heavy(d.saturating_sub(d0), l.saturating_sub(l0)) { row + 1 } else { 0 };
    BEFORE.with(|b| b.set((d, l, row)));
    let wm = ui.global::<crate::Wm>();
    if row >= 2 && wm.get_glass() && crate::plus::pref("nx_autoglass").as_deref() != Some("0") {
        eprintln!("hand: many late frames, the glass is solid now");
        wm.set_glass(false);
    }
}

/// Every half minute: the late frames with the app that was in front
pub fn tick(ui: &AppWindow) {
    lighter(ui);
    #[cfg(feature = "device")]
    {
        use i_slint_backend_linuxkms::Why;
        let sh = ui.global::<Shell>();
        let app = if sh.get_app_open() { sh.get_app_id().to_string() } else { String::new() };
        let new = i_slint_backend_linuxkms::take_late();
        SEEN.with(|s| {
            let mut s = s.borrow_mut();
            for l in new {
                s.push_back(Late {
                    when: chrono::DateTime::<chrono::Local>::from(l.at).format("%H:%M:%S").to_string(),
                    ms: l.ms as u32,
                    why: match l.why {
                        Why::Memory => "Memory had to come back first",
                        Why::Drawing => "Too much to draw",
                        Why::Graphics => "The graphics were still busy",
                    },
                    app: app.clone(),
                });
            }
            while s.len() > 80 {
                s.pop_front();
            }
        });
    }
}

// ---------- The smoothness test ----------

fn file() -> PathBuf {
    crate::store::Store::data_dir().join("smooth")
}

/// "version<TAB>late per thousand<TAB>frames", one line for each version
fn read(t: &str) -> Vec<(String, u32, u32)> {
    t.lines()
        .filter_map(|l| {
            let mut p = l.split('\t');
            Some((p.next()?.to_string(), p.next()?.parse().ok()?, p.next()?.parse().ok()?))
        })
        .collect()
}

fn keep(old: &str, ver: &str, late: u32, all: u32) -> String {
    let mut v: Vec<_> = read(old).into_iter().filter(|x| x.0 != ver).collect();
    v.push((ver.to_string(), late * 1000 / all.max(1), all));
    let from = v.len().saturating_sub(6);
    v[from..].iter().map(|(a, b, c)| format!("{a}\t{b}\t{c}\n")).collect()
}

/// What the last two versions say about each other
fn verdict(v: &[(String, u32, u32)]) -> &'static str {
    match v {
        [.., a, b] if b.1 > a.1 + 30 => "This version drops more frames than the one before",
        [.., a, b] if b.1 + 30 < a.1 => "This version is smoother than the one before",
        [.., _, _] => "As smooth as the version before",
        _ => "",
    }
}

fn smooth_text(late: u32) -> String {
    let good = 1000 - late.min(1000);
    format!("{}.{} %", good / 10, good % 10)
}

/// Eight seconds of the same motions: the controls pulled, an app opened and
/// closed, the App Library up and down
pub fn test(ui: &AppWindow) {
    let sh = ui.global::<Shell>();
    if sh.get_app_open() {
        sh.invoke_close_app();
    }
    let weak = ui.as_weak();
    let start = Instant::now() + Duration::from_millis(900);
    let from = std::cell::Cell::new(None);
    let part = std::cell::Cell::new(0u8);
    let timer = std::rc::Rc::new(slint::Timer::default());
    let own = timer.clone();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(8), move || {
        let Some(ui) = weak.upgrade() else { return };
        let Some(t) = Instant::now().checked_duration_since(start).map(|d| d.as_secs_f32()) else { return };
        if from.get().is_none() {
            from.set(Some(counts()));
        }
        let sh = ui.global::<Shell>();
        let once = |n: u8| part.get() < n && { part.set(n); true };
        if t < 3.0 {
            sh.set_controls_drag(350.0 * 0.5 * (1.0 - (t * std::f32::consts::TAU).cos()));
        } else if t < 5.5 {
            if once(1) {
                sh.set_controls_drag(0.0);
                let s = ui.window().size().to_logical(ui.window().scale_factor());
                sh.invoke_open_app("calculator".into(), s.width / 2.0 - 32.0, s.height * 0.7, 64.0);
            }
            if t > 4.2 && once(2) {
                sh.invoke_close_app();
            }
        } else if t < 8.0 {
            if once(3) {
                ui.global::<crate::Wm>().set_library_open(true);
            }
            if t > 6.7 && once(4) {
                ui.global::<crate::Wm>().set_library_open(false);
            }
        } else {
            own.stop();
            let (a0, l0) = from.get().unwrap_or_default();
            let (a1, l1) = counts();
            let (all, late) = (a1.wrapping_sub(a0), l1.wrapping_sub(l0));
            if all < 60 {
                crate::controller::toast(&ui, "It could not be measured here");
                return;
            }
            let f = file();
            let old = std::fs::read_to_string(&f).unwrap_or_default();
            let _ = std::fs::write(&f, keep(&old, env!("CARGO_PKG_VERSION"), late, all));
            crate::nx::open_settings("smooth");
        }
    });
    // the timer lives until it stops itself
    std::mem::forget(timer);
}

/// Six seconds without a touch: a screen that shows nothing new should draw nothing
fn still(ui: &AppWindow) {
    crate::controller::toast(ui, "Don't touch the screen for six seconds");
    // the message itself comes and goes first
    slint::Timer::single_shot(std::time::Duration::from_millis(5000), move || {
        let a = counts().0;
        slint::Timer::single_shot(std::time::Duration::from_millis(6000), move || {
            let n = counts().0.wrapping_sub(a);
            if let Some(ui) = ui_handle() {
                let t = crate::i18n::tr(still_text(n));
                crate::controller::toast(&ui, &format!("{t}: {:.0} fps", n as f32 / 6.0));
            }
        });
    });
}

/// The clock and the battery may change once in a while
fn still_text(n: u32) -> &'static str {
    match n {
        0..=12 => "Good: it rests while nothing moves",
        13..=90 => "Something small keeps moving",
        _ => "Something draws all the time: close apps and widgets one by one to find it",
    }
}

pub fn page(ui: &AppWindow, st: &State, key: &str) -> Option<(String, Vec<SRow>)> {
    if key != "smooth" {
        return None;
    }
    let i = ui.global::<Icons>();
    let on = st.store.data.prefs.get("nx_ahead").is_none_or(|v| v == "1");
    let mut v = vec![
        sw("p:nx_ahead", "Meet the finger", "What you drag stays under the finger instead of behind it", on),
        note("Work in the background waits while you touch the screen"),
        h("Smoothness test"),
        row("pl:smooth", "Test it now", "Eight seconds: the screen moves by itself", i.get_play_f()),
        row("pl:still", "Does it rest?", "Looks for drawing while nothing on the screen changes", i.get_search()),
    ];
    let r = read(&std::fs::read_to_string(file()).unwrap_or_default());
    v.extend(r.iter().rev().map(|(ver, late, n)| val("", &format!("NOXEN OS {ver}"), &format!("{}   {n}", smooth_text(*late)))));
    let w = verdict(&r);
    if !w.is_empty() {
        v.push(note(w));
    }
    v.push(h("Frames that came late"));
    let (all, late) = counts();
    if all > 0 {
        v.push(val("", "Since the start", &format!("{late} / {all}")));
    }
    let l: Vec<Late> = SEEN.with(|s| s.borrow().iter().rev().take(25).cloned().collect());
    if l.is_empty() {
        v.push(note("None written down yet"));
    }
    v.extend(l.iter().map(|l| {
        let app = if l.app.is_empty() { crate::i18n::tr("Home") } else { crate::more::app_name(&l.app) };
        row("", &format!("{app}   {} ms", l.ms), &format!("{}   {}", l.when, crate::i18n::tr(l.why)), Default::default())
    }));
    Some((crate::i18n::tr("Smoothness"), v))
}

pub fn act(ui: &AppWindow, k: &str) -> bool {
    if k == "still" {
        still(ui);
        return true;
    }
    if k != "smooth" {
        return false;
    }
    // Settings itself is closed by the test
    if let Some(ui) = ui_handle() {
        test(&ui);
    } else {
        test(ui);
    }
    true
}

/// Work that asks the network now and then, `last` seconds ago and wanted
/// `every` so many: with the screen dark all of it goes in the first minutes
/// of each half hour, so the Wi-Fi wakes once for all and not once for each
pub fn its_turn(last: Option<u64>, every: u64, dark: bool, minute: u32) -> bool {
    let Some(last) = last else { return true };
    if !dark {
        return last >= every;
    }
    // a little early to go with the others, and never twice as late
    (minute % 30 < 3 && last + 300 >= every) || last >= every * 2
}
pub fn turn_now(last: Option<std::time::Instant>, every: u64) -> bool {
    let dark = crate::controller::ui_handle().is_some_and(|ui| slint::ComponentHandle::global::<crate::Shell>(&ui).get_screen_off());
    its_turn(last.map(|t| t.elapsed().as_secs()), every, dark, chrono::Timelike::minute(&chrono::Local::now()))
}

#[cfg(test)]
mod turn_tests {
    use super::its_turn;
    #[test]
    fn the_network_wakes_once_for_all() {
        assert!(its_turn(None, 900, true, 17));
        assert!(its_turn(Some(900), 900, false, 17) && !its_turn(Some(800), 900, false, 0));
        assert!(!its_turn(Some(1000), 900, true, 17) && its_turn(Some(1000), 900, true, 31));
        assert!(its_turn(Some(1800), 900, true, 17));
        // what has just been asked is not asked again
        assert!(!its_turn(Some(60), 900, true, 1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_waits_for_the_hand_but_not_for_ever() {
        assert_eq!(wait_for(100, 0), Some(800));
        assert_eq!(wait_for(QUIET, 0), None);
        assert_eq!(wait_for(100, PATIENCE), None);
        assert_eq!(wait_for(u64::MAX, 0), None);
    }

    #[test]
    fn versions_are_compared() {
        let t = keep("", "1.0", 10, 1000);
        let t = keep(&t, "1.1", 90, 1000);
        assert_eq!(verdict(&read(&t)), "This version drops more frames than the one before");
        // the same version again takes its own place
        let t = keep(&t, "1.1", 5, 1000);
        assert_eq!(read(&t).len(), 2);
        assert_eq!(verdict(&read(&t)), "As smooth as the version before");
        assert_eq!(smooth_text(5), "99.5 %");
        assert!(still_text(3).starts_with("Good") && still_text(200) != still_text(20));
    }
}
