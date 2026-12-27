//! A battery that ages slower: the charge stops at 80 % and goes on at 75 %,
//! and at night it goes in slowly. The charger chip does the stopping
//! (`charge_behaviour`), as root through the helper; with the cable in and the
//! charge held the tablet runs from the cable.
//!
//! The tablet never sleeps on a cable, so one look a minute is enough, from a
//! thread of its own: the interface's clocks rest while the screen is off.
//! Whatever is not sure (no reading, the switches off) means the usual charge.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use chrono::Timelike;

pub const TOP: i32 = 80;
const AGAIN: i32 = 75;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Do {
    Usual,
    Hold,
    Gentle,
}

static STOP80: AtomicBool = AtomicBool::new(false);
static NIGHT: AtomicBool = AtomicBool::new(false);
static ONCE: AtomicBool = AtomicBool::new(false);
static RUNS: AtomicBool = AtomicBool::new(false);
static NOW: std::sync::Mutex<Do> = std::sync::Mutex::new(Do::Usual);

/// What to do now. `was`: what is being done
fn choose(stop: bool, night: bool, full_once: bool, online: bool, pct: i32, hour: u32, was: Do) -> Do {
    if !online {
        return Do::Usual;
    }
    if stop && !full_once && (pct >= TOP || (was == Do::Hold && pct > AGAIN)) {
        return Do::Hold;
    }
    if night && (hour >= 23 || hour < 6) {
        return Do::Gentle;
    }
    Do::Usual
}

fn dir() -> &'static Path {
    Path::new("/sys/class/power_supply")
}

fn chip() -> Option<PathBuf> {
    std::fs::read_dir(dir()).ok()?.flatten().map(|e| e.path()).find(|p| p.join("charge_behaviour").exists())
}

/// This tablet's charger can be told to stop
pub fn possible() -> bool {
    chip().is_some()
}

fn read(p: PathBuf) -> Option<i32> {
    std::fs::read_to_string(p).ok()?.trim().parse().ok()
}

fn percent() -> Option<i32> {
    std::fs::read_dir(dir()).ok()?.flatten().find_map(|e| read(e.path().join("capacity")))
}

fn step() {
    let Some(c) = chip() else { return };
    let online = read(c.join("online")) == Some(1);
    if !online {
        // "to 100 % this once" ends with the cable
        ONCE.store(false, Relaxed);
    }
    let was = *NOW.lock().unwrap_or_else(|e| e.into_inner());
    let want = match percent() {
        Some(p) => choose(STOP80.load(Relaxed), NIGHT.load(Relaxed), ONCE.load(Relaxed), online, p, chrono::Local::now().hour(), was),
        None => Do::Usual,
    };
    if want != was {
        let word = match want {
            Do::Usual => "auto",
            Do::Hold => "hold",
            Do::Gentle => "gentle",
        };
        if crate::system::helper(&["charge", word]) {
            *NOW.lock().unwrap_or_else(|e| e.into_inner()) = want;
        }
    }
}

/// The switches, at the start and when they change
pub fn apply(stop: bool, night: bool) {
    let was = (STOP80.swap(stop, Relaxed), NIGHT.swap(night, Relaxed));
    let same = was == (stop, night);
    // with both off from the start there is nothing to watch
    if (same && RUNS.load(Relaxed)) || (!stop && !night && !RUNS.load(Relaxed)) || !possible() {
        return;
    }
    if RUNS.swap(true, Relaxed) {
        std::thread::spawn(step);
        return;
    }
    std::thread::spawn(|| {
        // the shell may have ended while the charge was held
        crate::system::helper(&["charge", "auto"]);
        loop {
            step();
            std::thread::sleep(Duration::from_secs(60));
        }
    });
}

/// Fill it this once: before a journey
pub fn full_once() {
    ONCE.store(true, Relaxed);
    std::thread::spawn(step);
}

pub fn words() -> &'static str {
    match *NOW.lock().unwrap_or_else(|e| e.into_inner()) {
        Do::Hold => "Held at 80%. The tablet runs from the cable",
        Do::Gentle => "Charging slowly until 6 in the morning",
        Do::Usual => "The usual charge now",
    }
}

pub fn holding() -> bool {
    *NOW.lock().unwrap_or_else(|e| e.into_inner()) == Do::Hold
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_and_goes_on_without_flapping() {
        let c = |pct, was| choose(true, false, false, true, pct, 12, was);
        assert_eq!(c(79, Do::Usual), Do::Usual);
        assert_eq!(c(80, Do::Usual), Do::Hold);
        assert_eq!(c(77, Do::Hold), Do::Hold);
        assert_eq!(c(77, Do::Usual), Do::Usual);
        assert_eq!(c(75, Do::Hold), Do::Usual);
    }

    #[test]
    fn nothing_without_a_cable_and_full_when_asked() {
        assert_eq!(choose(true, true, false, false, 95, 2, Do::Hold), Do::Usual);
        assert_eq!(choose(true, false, true, true, 90, 12, Do::Hold), Do::Usual);
        assert_eq!(choose(false, true, false, true, 40, 23, Do::Usual), Do::Gentle);
        assert_eq!(choose(false, true, false, true, 40, 6, Do::Gentle), Do::Usual);
        // both: the stop comes first
        assert_eq!(choose(true, true, false, true, 85, 1, Do::Gentle), Do::Hold);
    }
}
