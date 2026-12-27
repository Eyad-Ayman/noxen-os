//! What each app may use: camera, microphone, network. One list for the
//! three kinds of app, shown and switched in Settings > Apps > the app (and,
//! for Store apps, in their Store page).
//!
//! - NOXEN OS' own apps: on until turned off. The interface checks before
//!   it opens the camera, records sound or goes online for that app.
//! - Linux apps from the Store: camera and microphone off until turned on,
//!   network on. Enforced by the sandbox they start in.
//! - Android apps (each a program of its own on ART): camera, microphone and
//!   the user's files off until turned on. The same sandbox enforces it.
//!
//! Kept in the preferences as "perms": `app:what=1,app:what=0`. Notifications
//! stay where they were ("notif_off"): the same switch as in Notifications.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

static CACHE: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);

fn parse(t: &str) -> HashMap<String, bool> {
    t.split(',').filter_map(|e| e.split_once('=')).map(|(k, v)| (k.to_string(), v == "1")).collect()
}

fn dump(m: &HashMap<String, bool>) -> String {
    let mut v: Vec<String> = m.iter().map(|(k, on)| format!("{k}={}", *on as u8)).collect();
    v.sort();
    v.join(",")
}

/// The choice when nothing was chosen
pub fn default(app: &str, what: &str) -> bool {
    !((app.starts_with("linux.") || crate::art::valid(app)) && matches!(what, "cam" | "mic" | "files"))
}

/// Read once from the preferences (asked again until that worked: the
/// preferences can be busy at the very start)
fn with<R>(f: impl FnOnce(&mut HashMap<String, bool>) -> R) -> R {
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if c.is_none() {
        if let Some(st) = crate::controller::shared() {
            if let Ok(s) = st.try_borrow() {
                *c = Some(parse(s.store.data.prefs.get("perms").map(|x| x.as_str()).unwrap_or("")));
            }
        }
    }
    match c.as_mut() {
        Some(m) => f(m),
        None => f(&mut HashMap::new()),
    }
}

static NO_CAM: AtomicBool = AtomicBool::new(false);
static NO_MIC: AtomicBool = AtomicBool::new(false);

/// Camera and microphone off for every app at once (Settings > Security).
pub fn kill(cam: bool, mic: bool) {
    NO_CAM.store(cam, Ordering::Relaxed);
    NO_MIC.store(mic, Ordering::Relaxed);
}

pub fn killed(what: &str) -> bool {
    match what {
        "cam" => NO_CAM.load(Ordering::Relaxed),
        "mic" => NO_MIC.load(Ordering::Relaxed),
        _ => false,
    }
}

pub fn allowed(app: &str, what: &str) -> bool {
    if killed(what) {
        return false;
    }
    with(|m| m.get(&format!("{app}:{what}")).copied()).unwrap_or_else(|| default(app, what))
}

pub fn set(app: &str, what: &str, on: bool) {
    let text = with(|m| {
        if on == default(app, what) {
            m.remove(&format!("{app}:{what}"));
        } else {
            m.insert(format!("{app}:{what}"), on);
        }
        dump(m)
    });
    if let Some(st) = crate::controller::shared() {
        if let Ok(mut s) = st.try_borrow_mut() {
            s.store.data.prefs.insert("perms".into(), text);
            s.store.save();
        }
    }
}

/// (key, name, what it is for) of what a NOXEN app or a Store Linux app
/// uses, for its page. An Android app: what it asks for
pub fn of(app: &str) -> Vec<(&'static str, &'static str, &'static str)> {
    const CAM: (&str, &str, &str) = ("cam", "Camera", "Take photos and videos");
    const MIC: (&str, &str, &str) = ("mic", "Microphone", "Record sound");
    const NET: (&str, &str, &str) = ("net", "Network", "Wi-Fi and mobile data");
    const NOTIF: (&str, &str, &str) = ("notif", "Notifications", "Show in the shade and on the lock screen");
    if app.starts_with("linux.") {
        return vec![CAM, MIC, NET];
    }
    if crate::art::valid(app) {
        return crate::art::perms(app);
    }
    match app {
        "camera" => vec![CAM, MIC],
        "browser" => vec![NET],
        "mail" | "novagram" | "store" => vec![NET, NOTIF],
        "weather" | "radio" | "maps" | "code" | "tube" => vec![NET],
        "phone" | "messages" | "calendar" | "files" | "settings" => vec![NOTIF],
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_text() {
        assert!(default("mail", "net"));
        assert!(default("linux.foo", "net"));
        assert!(!default("linux.foo", "cam"));
        assert!(!default("linux.foo", "mic"));
        assert!(!default("org.foo.bar", "files"));
        assert!(default("org.foo.bar", "net"));
        let m = parse("camera:cam=0,linux.foo:mic=1,bad");
        assert_eq!(m.get("camera:cam"), Some(&false));
        assert_eq!(m.get("linux.foo:mic"), Some(&true));
        assert_eq!(m.len(), 2);
        assert_eq!(dump(&m), "camera:cam=0,linux.foo:mic=1");
        assert_eq!(of("linux.foo").len(), 3);
        assert!(of("camera").iter().any(|p| p.0 == "mic"));
        assert!(of("calculator").is_empty());
    }
}
