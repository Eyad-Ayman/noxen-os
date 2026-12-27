//! The black box: what the tablet was doing just before it stopped.
//!
//! A freeze or a sudden restart leaves nothing in a log on the storage, and
//! writing every few seconds would wear it. The kernel keeps a piece of RAM
//! apart that a restart does not clear (ramoops); /dev/pmsg0 writes into it.
//! One short line goes there every few seconds with the screen on, and at the
//! next start the service (system/noxen-blackbox) saves the last ones and the
//! kernel's own last words, only when the tablet did not go down properly.

use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

const REPORT: &str = "/var/log/noxen-blackbox.txt";
const EVERY: u64 = 4;

/// When the interface last answered, in seconds from the start
static BEAT: AtomicU64 = AtomicU64::new(0);

fn first(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default().lines().next().unwrap_or_default().trim().to_string()
}

/// "some avg10=1.23 avg60=..." : the share of time something waited
fn waits(t: &str) -> &str {
    t.split_whitespace().find_map(|w| w.strip_prefix("avg10=")).unwrap_or("-")
}

fn line(now: &str, free: &str, mem: &str, io: &str, heat: &str, clock: &str, stuck: u64, app: &str) -> String {
    let mut l = format!("noxen {now} free {free} waits mem {} io {} heat {heat} clock {clock} app {app}", waits(mem), waits(io));
    if stuck > EVERY * 2 {
        l.push_str(&format!(" INTERFACE STUCK {stuck} s"));
    }
    l.push('\n');
    l
}

/// The app in front, written by the interface when it changes
static APP: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub fn app(id: &str) {
    *APP.lock().unwrap_or_else(|e| e.into_inner()) = id.to_string();
}

/// Its own thread: it goes on writing when the interface hangs
pub fn start() {
    let Ok(mut box_) = std::fs::OpenOptions::new().write(true).open("/dev/pmsg0") else {
        eprintln!("black box: no memory for it on this device");
        return;
    };
    let from = Instant::now();
    let heat = (0..8).map(|z| format!("/sys/class/thermal/thermal_zone{z}/temp")).find(|p| std::path::Path::new(p).exists()).unwrap_or_default();
    let _ = std::thread::Builder::new().name("noxen-box".into()).stack_size(128 * 1024).spawn(move || loop {
        std::thread::sleep(Duration::from_secs(EVERY));
        // asleep: nothing wakes for this
        if std::path::Path::new("/run/noxen-screen-off").exists() {
            BEAT.store(from.elapsed().as_secs(), Relaxed);
            std::thread::sleep(Duration::from_secs(EVERY * 4));
            continue;
        }
        let _ = slint::invoke_from_event_loop(move || BEAT.store(from.elapsed().as_secs(), Relaxed));
        let free = std::fs::read_to_string("/proc/meminfo").ok().and_then(|m| m.lines().find_map(|l| l.strip_prefix("MemAvailable:")).map(|v| v.trim().to_string())).unwrap_or_default();
        let l = line(
            &chrono::Local::now().format("%F %T").to_string(),
            &free,
            &first("/proc/pressure/memory"),
            &first("/proc/pressure/io"),
            &first(&heat),
            &first("/sys/devices/system/cpu/cpufreq/policy0/scaling_cur_freq"),
            from.elapsed().as_secs().saturating_sub(BEAT.load(Relaxed)),
            &APP.lock().unwrap_or_else(|e| e.into_inner()),
        );
        let _ = box_.write_all(l.as_bytes());
    });
}

/// The saved report of the last sudden stop: when, and its lines
pub fn report() -> Option<(String, Vec<String>)> {
    let t = std::fs::read_to_string(REPORT).ok()?;
    read(&t)
}

fn read(t: &str) -> Option<(String, Vec<String>)> {
    let mut l = t.lines();
    let when = l.next()?.strip_prefix("stopped ")?.to_string();
    Some((when, l.map(String::from).collect()))
}

/// The number after a word of a line ("free 412345 kB" -> 412345)
fn after(l: &str, word: &str) -> Option<f32> {
    let mut w = l.split_whitespace().skip_while(|x| *x != word);
    w.next()?;
    w.next()?.parse().ok()
}

/// What the last minute points at, in plain words, and what can be done. Only
/// what the numbers show: with nothing odd in them it says so
pub fn explain(lines: &[String]) -> (&'static str, &'static str) {
    let most = |f: &dyn Fn(&str) -> Option<f32>| lines.iter().filter_map(|l| f(l)).fold(0.0f32, f32::max);
    let heat = most(&|l| after(l, "heat")) / 1000.0;
    let io = most(&|l| after(l, "io"));
    // "waits mem 12.50": the word before the number is mem
    let mem = most(&|l| after(l, "mem"));
    let free = lines.iter().filter_map(|l| after(l, "free")).fold(f32::MAX, f32::min);
    if heat >= 95.0 {
        ("It was too hot", "Let it cool down, and do not charge it while it works hard")
    } else if free < 50_000.0 || mem > 40.0 {
        ("The memory was full", "Close apps you do not use, or set a memory limit in Each app on its own")
    } else if io > 60.0 {
        ("It was waiting for the storage", "Free some room, and check the storage chip in Storage")
    } else if lines.iter().any(|l| l.contains("INTERFACE STUCK")) {
        ("The interface stopped answering", "If it happens again with the same app, that app is the reason")
    } else {
        ("Nothing odd in the last minute", "The battery may have run out, or the power button was held")
    }
}

/// The app in front at the end
pub fn last_app(lines: &[String]) -> Option<String> {
    let l = lines.last()?;
    Some(l.split(" app ").nth(1)?.split_whitespace().next()?.to_string())
}

/// Said once for each report
pub fn news(seen: &str) -> Option<String> {
    let (when, _) = report()?;
    (when != seen).then_some(when)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_say_what_waited() {
        let p = "some avg10=12.50 avg60=3.00 avg300=1.00 total=99";
        let l = line("2026-12-25 08:00:00", "412345 kB", p, "", "41000", "1690000", 3, "browser");
        assert_eq!(l, "noxen 2026-12-25 08:00:00 free 412345 kB waits mem 12.50 io - heat 41000 clock 1690000 app browser\n");
        assert!(line("t", "f", p, p, "h", "c", 20, "").contains("INTERFACE STUCK 20 s"));
    }

    #[test]
    fn a_report_is_explained() {
        let l = |t: &str| vec![t.to_string()];
        assert_eq!(explain(&l("noxen d t free 412345 kB waits mem 1.0 io 2.0 heat 99000 clock 1 app browser")).0, "It was too hot");
        assert_eq!(explain(&l("noxen d t free 20000 kB waits mem 1.0 io - heat 41000 clock 1 app browser")).0, "The memory was full");
        assert_eq!(explain(&l("noxen d t free 412345 kB waits mem 1.0 io 80.0 heat 41000 clock 1 app x")).0, "It was waiting for the storage");
        assert_eq!(explain(&l("noxen d t free 412345 kB waits mem 1.0 io - heat 41000 clock 1 app x")).0, "Nothing odd in the last minute");
        assert_eq!(last_app(&l("noxen d t free 1 kB heat 1 clock 1 app browser")), Some("browser".into()));
    }

    #[test]
    fn a_report_has_its_time() {
        assert_eq!(read("stopped 2026-12-25 08:00\na\nb\n"), Some(("2026-12-25 08:00".into(), vec!["a".into(), "b".into()])));
        assert!(read("").is_none());
        assert!(read("nothing").is_none());
    }
}
