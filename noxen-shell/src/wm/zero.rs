//! NOXEN Zero: the wait of an opening is taken before the opening.
//!
//! The seat: at rest on the home, the app that usually comes next (a web app
//! or an Android one) is
//! started behind the screen, loads its page without a sound and is paused.
//! Opening it is letting it go on: no program to start, no page to load.
//!
//! The finger: an app paused in the background goes on when the finger comes
//! down on its icon, not when it lifts. The time of the tap itself is used.
//! A finger that swipes, or stays for the menu, pauses it again.
//!
//! One seat at a time, only with memory to spare, on Wi-Fi, never for an app
//! under the App lock. NOXEN_ZERO=0: as it was.

use super::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// The file that keeps a web app silent; taken away when it is opened
const HOLD: &str = ".local/share/noxen-hold";
/// After its window is up: for the page to load
const LOADS: Duration = Duration::from_secs(9);
/// A guess that was wrong is not made again for this long
const AGAIN: Duration = Duration::from_secs(20 * 60);
/// An app waits this long, then its memory is given back
const WAITS: Duration = Duration::from_secs(30 * 60);
/// A finger that did not open anything by now wants something else
const TAP: Duration = Duration::from_millis(900);

#[derive(Default)]
struct Zero {
    seat: Option<(String, Instant)>,
    tried: HashMap<String, Instant>,
    /// woken by a finger, not opened yet
    woken: Option<String>,
    turn: u32,
}

thread_local! {
    static Z: RefCell<Zero> = RefCell::new(Zero::default());
}

fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| !std::env::var("NOXEN_ZERO").is_ok_and(|v| v == "0"))
}

/// Free memory and free swap in MB: enough for a whole web app twice over
fn room(free: u64, swap: u64) -> bool {
    free >= 750 && swap >= 1000
}

/// So little that a guess must not hold any
fn tight(free: u64) -> bool {
    free < 300
}

/// The way out is Wi-Fi: a guess never spends mobile data (/proc/net/route)
fn on_wifi(routes: &str) -> bool {
    let mut l = routes.lines().skip(1).filter(|l| l.split_whitespace().nth(1) == Some("00000000")).filter_map(|l| l.split_whitespace().next()).peekable();
    l.peek().is_some() && l.all(|i| i.starts_with("wl"))
}

/// Android apps that play a video with sound as soon as they are up: nothing
/// can keep them silent behind the screen
fn loud(app: &str) -> bool {
    ["musically", "trill", "tiktok", "youtube", "newpipe", "netflix", "game", "twitch"].iter().any(|w| app.contains(w))
}

/// An Android app that was opened before: its first time makes its files
fn android(app: &str) -> bool {
    !loud(app) && crate::art::ready() && crate::art::installed(app) && crate::art::storage(app).exists()
}

fn hold_file(app: &str) -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join(".local/share/noxen-apps").join(app).join(HOLD))
}

fn running(app: &str) -> bool {
    app_pids().iter().any(|(a, _)| a == app)
}

/// Seen now, in any way, or about to be
fn in_use(app: &str) -> bool {
    let main = WL.with(|w| {
        let w = w.borrow();
        w.pending.as_deref() == Some(app) || w.pending_extra.iter().any(|p| p == app) || (w.shown.is_some() && w.windows.get(app).copied() == w.shown)
    });
    main || crate::wm::open_apps().iter().any(|a| a == app)
}

/// It is opened for real: whatever was a guess is not one any more
pub fn opened(app: &str) {
    let ready = Z.with(|z| {
        let mut z = z.borrow_mut();
        z.turn = z.turn.wrapping_add(1);
        z.woken = None;
        z.tried.remove(app);
        z.seat.take_if(|s| s.0 == app).map(|s| s.1)
    });
    match ready {
        Some(t) => eprintln!("zero: {app} was ready, {} s ahead", t.elapsed().as_secs()),
        None => make_way(),
    }
    if web_app(app) {
        if let Some(f) = hold_file(app) {
            let _ = std::fs::remove_file(f);
        }
    }
}

/// Another app opens while the guess still loads its page: that took one and
/// a half of the cores from the one the user waits for (26/12). It stops where
/// it is and goes on when it is opened; without a window yet it is ended
fn make_way() {
    let Some((app, _)) = Z.with(|z| z.borrow().seat.clone()) else { return };
    if in_use(&app) || !app_pids().iter().any(|(a, p)| *a == app && !crate::rest::is_paused(*p)) {
        return;
    }
    if WL.with(|w| w.borrow().windows.contains_key(&app)) {
        pause_app(&app, true);
    } else {
        Z.with(|z| z.borrow_mut().tried.remove(&app));
        leave("another app opens");
    }
}

/// A finger came down on an icon. `""`: it swipes
pub fn touch(app: &str) {
    if !on() {
        return;
    }
    let turn = Z.with(|z| {
        let mut z = z.borrow_mut();
        z.turn = z.turn.wrapping_add(1);
        z.turn
    });
    rest_again();
    if app.is_empty() || crate::guard::is_locked(app) || in_use(app) {
        return;
    }
    let paused = app_pids().iter().any(|(a, p)| a == app && crate::rest::is_paused(*p));
    if !paused {
        return;
    }
    pause_app(app, false);
    Z.with(|z| z.borrow_mut().woken = Some(app.into()));
    slint::Timer::single_shot(TAP, move || {
        if Z.with(|z| z.borrow().turn) == turn {
            rest_again();
        }
    });
}

/// What a finger woke and did not open
fn rest_again() {
    let Some(app) = Z.with(|z| z.borrow_mut().woken.take()) else { return };
    if !in_use(&app) {
        pause_app(&app, true);
    }
}

/// The app started behind the screen
pub(super) fn waits() -> Option<String> {
    Z.with(|z| z.borrow().seat.as_ref().map(|s| s.0.clone()))
}

/// The seat's window is up: paused once the page had its time
pub(super) fn window(app: &str) {
    if !Z.with(|z| z.borrow().seat.as_ref().is_some_and(|s| s.0 == app)) {
        return;
    }
    let app = app.to_string();
    slint::Timer::single_shot(LOADS, move || {
        // opened meanwhile: no seat any more
        if Z.with(|z| z.borrow().seat.as_ref().is_some_and(|s| s.0 == app)) && !in_use(&app) {
            pause_app(&app, true);
            eprintln!("zero: {app} is ready");
        }
    });
}

/// A new app is tried (tryon.rs): it takes the seat, whoever had it. False:
/// it cannot start now
pub(super) fn try_on(app: &str) -> bool {
    leave("another one is tried");
    if in_use(app) {
        return false;
    }
    let Some(socket) = SOCKET_NAME.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return false };
    Z.with(|z| z.borrow_mut().seat = Some((app.to_string(), Instant::now())));
    spawn_app(app, crate::art::RUNNER, &[], &socket);
    true
}

fn leave(why: &str) {
    let Some((app, _)) = Z.with(|z| z.borrow_mut().seat.take()) else { return };
    if in_use(&app) {
        return;
    }
    eprintln!("zero: {app} not needed: {why}");
    kill_app(&app);
    crate::ctl_mem::mark_killed(&app);
}

/// Twice a minute. `rest`: on the home, nobody busy, power to spare
pub fn tick(rest: bool, hour: u32) {
    if !on() {
        return;
    }
    let free = mem_available_mb();
    let seat = Z.with(|z| z.borrow().seat.clone());
    if let Some((app, t)) = seat {
        let there = WL.with(|w| w.borrow().windows.contains_key(&app));
        if !running(&app) {
            Z.with(|z| z.borrow_mut().seat = None);
        } else if tight(free) {
            leave("memory is short");
        } else if t.elapsed() > WAITS {
            leave("not opened");
        } else if !there && t.elapsed() > Duration::from_secs(90) {
            leave("no window");
        }
        return;
    }
    let swap = swap_free_mb();
    if !rest || SCREEN_OFF.load(Ordering::Relaxed) || !room(free, swap) || !on_wifi(&std::fs::read_to_string("/proc/net/route").unwrap_or_default()) {
        return;
    }
    let wanted = crate::warm::likely(hour, 3);
    let app = Z.with(|z| {
        let mut z = z.borrow_mut();
        z.tried.retain(|_, t| t.elapsed() < AGAIN);
        wanted.into_iter().find(|a| (web_app(a) || android(a)) && !z.tried.contains_key(a) && !running(a) && !crate::guard::is_locked(a) && crate::perms::allowed(a, "net"))
    });
    let Some(app) = app else { return };
    let Some(socket) = SOCKET_NAME.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
    let argv = if web_app(&app) {
        let Some(argv) = crate::linux_apps::command(&app) else { return };
        // it must not make a sound before it is seen: no such file, no guess
        let Some(f) = hold_file(&app) else { return };
        if f.parent().map(std::fs::create_dir_all).is_none_or(|r| r.is_err()) || std::fs::write(&f, "").is_err() {
            return;
        }
        argv
    } else {
        vec![crate::art::RUNNER.to_string()]
    };
    Z.with(|z| {
        let mut z = z.borrow_mut();
        z.tried.insert(app.clone(), Instant::now());
        z.seat = Some((app.clone(), Instant::now()));
    });
    eprintln!("zero: {app} starts behind the screen, {free} MB free");
    spawn_app(&app, &argv[0], &argv[1..], &socket);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_on_wifi() {
        let head = "Iface\tDestination\tGateway\n";
        assert!(on_wifi(&format!("{head}wlan0\t00000000\t0100A8C0\nusb0\t00102AAC\t0\n")));
        assert!(!on_wifi(&format!("{head}wwan0\t00000000\t0100A8C0\n")));
        assert!(!on_wifi(&format!("{head}wlan0\t00000000\t0100A8C0\nwwan0\t00000000\t0\n")), "both ways: not sure");
        assert!(!on_wifi(&format!("{head}usb0\t00102AAC\t0\n")), "no way out");
        assert!(!on_wifi(""));
    }

    #[test]
    fn none_that_would_be_heard() {
        assert!(loud("com.zhiliaoapp.musically") && loud("org.schabi.newpipe"));
        assert!(!loud("com.whatsapp") && !loud("com.facebook.katana"));
    }

    #[test]
    fn only_with_room() {
        assert!(room(1100, 5000));
        assert!(!room(500, 5000));
        assert!(!room(1100, 300));
        assert!(tight(200) && !tight(750));
    }

    #[test]
    fn a_seat_ends_when_it_is_opened() {
        let a = "linux.d.app.noxen.none";
        Z.with(|z| z.borrow_mut().seat = Some((a.into(), Instant::now())));
        assert_eq!(waits().as_deref(), Some(a));
        opened("linux.d.app.noxen.other");
        assert!(Z.with(|z| z.borrow().seat.is_some()));
        opened(a);
        assert!(Z.with(|z| z.borrow().seat.is_none()));
    }
}
