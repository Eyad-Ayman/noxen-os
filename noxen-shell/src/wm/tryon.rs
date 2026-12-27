//! A new Android app is started once behind the screen before NOXEN says it is
//! installed. One that does not come up is started again in other ways, and
//! the way that worked is kept for it. What was made at that first start is
//! there when it is opened: it opens at once.

use super::*;
use std::time::{Duration, Instant};

/// The last app that showed a window, and when
static UP: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// The usual way first. "careful": ART checks all of the app's code. "alone":
/// not from the process that has the libraries ready
const WAYS: [&str; 3] = ["", "careful", "careful alone"];
/// Enough for the largest one on the light code
const COMES: Duration = Duration::from_secs(60);
/// It has to stay for so long
const STAYS: Duration = Duration::from_secs(5);

pub(super) fn up(app: &str) {
    let mut u = UP.lock().unwrap_or_else(|e| e.into_inner());
    if u.as_ref().is_none_or(|u| u.0 != app) {
        *u = Some((app.into(), Instant::now()));
    }
}

fn runs(app: &str) -> bool {
    app_pids().iter().any(|(a, _)| a == app)
}

#[derive(Debug, PartialEq)]
pub enum Tried {
    /// it opened; how many repairs that took
    Opens(usize),
    /// no room to try it, or the user opened it meanwhile
    NotTried,
    Fails(&'static str),
}

/// Not on the interface's own thread. `new`: nothing of the user's is in it
/// yet. `say` is told what goes on
pub fn check(app: &str, new: bool, say: &dyn Fn(&str)) -> Tried {
    if runs(app) || mem_available_mb() < 350 {
        return Tried::NotTried;
    }
    let mut why = "";
    for (n, way) in WAYS.iter().enumerate() {
        say(if n == 0 { "Checking that it opens…" } else { "Repairing it…" });
        crate::art::set_way(app, way);
        if n > 0 && new {
            crate::art::fresh(app);
        }
        *UP.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let (tx, rx) = std::sync::mpsc::channel();
        let a = app.to_string();
        let _ = slint::invoke_from_event_loop(move || {
            let _ = tx.send(zero::try_on(&a));
        });
        if !rx.recv_timeout(Duration::from_secs(5)).unwrap_or(false) {
            crate::art::set_way(app, "");
            return Tried::NotTried;
        }
        let from = Instant::now();
        let ok = loop {
            std::thread::sleep(Duration::from_millis(250));
            let up = UP.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|u| u.0 == app).map(|u| u.1);
            if !runs(app) {
                break false;
            }
            match up {
                Some(t) if t.elapsed() > STAYS => break true,
                None if from.elapsed() > COMES => break false,
                _ => {}
            }
        };
        eprintln!("try: {app} {} ({}) after {} ms", if ok { "opens" } else { "does not open" }, if way.is_empty() { "usual" } else { way }, from.elapsed().as_millis());
        if ok {
            return Tried::Opens(n);
        }
        why = reason(&std::fs::read(app_log(app)).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default());
        let a = app.to_string();
        let _ = slint::invoke_from_event_loop(move || kill_app(&a));
        std::thread::sleep(Duration::from_millis(600));
    }
    crate::art::set_way(app, "");
    Tried::Fails(why)
}

/// Why it ended, in words, from what it wrote
fn reason(log: &str) -> &'static str {
    let has = |l: &[&str]| l.iter().any(|w| log.contains(w));
    if has(&["Not enough free space", "ENOSPC", "No space left"]) {
        "There is not enough free space"
    } else if has(&["GooglePlayServicesNotAvailable", "GooglePlayServicesMissing", "Google Play services is missing"]) {
        "It needs Google Play services, which this tablet does not have"
    } else if has(&["UnsatisfiedLinkError", "dlopen failed", "CANNOT LINK EXECUTABLE"]) {
        "A part of it for this processor is missing. Try the full package (XAPK)"
    } else if has(&["OutOfMemoryError", "Out of memory"]) {
        "It needs more memory than this tablet has"
    } else {
        "It closes while it starts"
    }
}

/// What the install page says of it, in the user's language
pub fn words(t: &Tried, name: &str) -> String {
    let tr = crate::i18n::tr;
    let s = match t {
        Tried::Opens(0) => tr("{} is installed and checked. You'll find it on the home screen."),
        Tried::Opens(_) => tr("{} is installed. It did not open at first: repaired."),
        Tried::NotTried => tr("{} is installed. You'll find it on the home screen."),
        Tried::Fails(why) => format!("{} {}.", tr("{} is installed, but it does not run here yet."), tr(why)),
    };
    s.replacen("{}", name, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn why_it_ended() {
        assert!(reason("x\njava.lang.UnsatisfiedLinkError: no foo").contains("XAPK"));
        assert!(reason("com.google.android.gms.common.GooglePlayServicesNotAvailableException").contains("Google"));
        assert_eq!(reason("\nFatal signal 11"), "It closes while it starts");
    }

    #[test]
    fn what_is_said() {
        assert!(words(&Tried::Opens(0), "A").contains("checked"));
        assert!(words(&Tried::Opens(2), "A").contains("repaired"));
        assert!(words(&Tried::Fails("It closes while it starts"), "A").ends_with("starts."));
    }
}
