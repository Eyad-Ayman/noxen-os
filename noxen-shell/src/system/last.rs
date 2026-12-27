//! The end of docs/IDEAS-300.md: how the start of the tablet was spent, moving
//! to a new tablet, buttons other programs bring, and apps drawn at half the
//! size. Shown by rows in Settings, NOXEN Tools. Nothing here runs by itself.
use crate::controller::State;
use crate::ctl_settings::{act as row, h, nav, note, val};
use crate::{AppWindow, Icons, SRow};
use slint::ComponentHandle;
use std::path::PathBuf;
use std::sync::Mutex;

// ---------- The start of the tablet ----------

/// Name and start of a process, in seconds since the kernel began
/// ("12 (a name) S 1 ..."; the start is the 22nd word)
fn began(stat: &str) -> Option<(String, f32)> {
    let (a, b) = (stat.find('(')?, stat.rfind(')')?);
    let t: f32 = stat.get(b + 1..)?.split_whitespace().nth(19)?.parse().ok()?;
    Some((stat.get(a + 1..b)?.to_string(), t / 100.0))
}

/// The first of each name in the first two minutes, in the order they came,
/// with how long nothing new started before it
fn steps(all: Vec<(String, f32)>) -> Vec<(String, f32, f32)> {
    let mut all: Vec<_> = all.into_iter().filter(|x| x.1 <= 120.0).collect();
    all.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut v: Vec<(String, f32, f32)> = Vec::new();
    for (n, t) in all {
        if !v.iter().any(|x| x.0 == n) {
            let gap = t - v.last().map(|x| x.1).unwrap_or(0.0);
            v.push((n, t, gap));
        }
    }
    v
}

fn processes() -> Vec<(String, f32)> {
    let Ok(d) = std::fs::read_dir("/proc") else { return Vec::new() };
    d.flatten()
        .filter(|e| e.file_name().to_string_lossy().bytes().all(|c| c.is_ascii_digit()))
        // the kernel's own threads have no command line
        .filter(|e| std::fs::read(e.path().join("cmdline")).is_ok_and(|c| !c.is_empty()))
        .filter_map(|e| began(&std::fs::read_to_string(e.path().join("stat")).ok()?))
        .collect()
}

fn startup() -> Vec<SRow> {
    let s = steps(processes());
    let mut v = vec![note("What is running now and began in the first two minutes, in its order. What began and ended is not seen here")];
    if let Some(x) = s.iter().find(|x| x.0 == "noxen-shell") {
        v.push(val("", "The interface began after", &format!("{:.1} s", x.1)));
    }
    let mut slow: Vec<_> = s.iter().filter(|x| x.2 >= 0.5).collect();
    slow.sort_by(|a, b| b.2.total_cmp(&a.2));
    if !slow.is_empty() {
        v.push(h("The longest waits"));
        v.extend(slow.iter().take(3).map(|x| val("", &x.0, &format!("{:.1} s", x.2))));
    }
    v.push(h("Step by step"));
    v.extend(s.iter().map(|x| val("", &x.0, &format!("{:.1} s", x.1))));
    v
}

// ---------- Buttons other programs bring ----------

/// A program puts NAME.desktop here (Name=, Exec=) and it can be chosen for
/// the gestures and the keys like the person's own commands
fn folder() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/noxen/controls"))
}

fn control(t: &str) -> Option<(String, String)> {
    let f = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string()).filter(|v| !v.is_empty() && v.len() <= 400);
    let name: String = f("Name=")?.chars().filter(|c| !c.is_control() && *c != ';').take(40).collect();
    // %f, %u and the like stand for files: there are none
    let exec = f("Exec=")?.split_whitespace().filter(|w| !(w.len() == 2 && w.starts_with('%'))).collect::<Vec<_>>().join(" ");
    Some((name, exec))
}

pub fn controls() -> Vec<(String, String)> {
    let Some(Ok(d)) = folder().map(std::fs::read_dir) else { return Vec::new() };
    let mut v: Vec<_> = d.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "desktop")).take(30).filter_map(|e| control(&std::fs::read_to_string(e.path()).ok()?)).collect();
    v.sort();
    v
}

// ---------- Apps drawn at half the size ----------

/// Read by the compositor's own thread when a window gets its name
static HALF: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn apply(prefs: &std::collections::BTreeMap<String, String>) {
    *HALF.lock().unwrap_or_else(|e| e.into_inner()) = prefs.iter().filter(|(_, v)| *v == "1").filter_map(|(k, _)| k.strip_prefix("half_")).map(str::to_lowercase).collect();
}

/// Whether the window of this name is drawn with a quarter of the points
pub fn half(app_id: &str) -> bool {
    let a = app_id.to_lowercase();
    a.contains('.') && HALF.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|x| *x == a)
}

// ---------- Pages ----------

pub fn page(ui: &AppWindow, _st: &State, key: &str) -> Option<(String, Vec<SRow>)> {
    let i = ui.global::<Icons>();
    let (t, v) = match key {
        "startup" => ("The start of the tablet", startup()),
        "newtablet" => (
            "Move to a new tablet",
            vec![
                h("On this tablet"),
                row("pl:seal", "1. Make an encrypted backup", "Notes, settings, looks and lists. It asks for a password", i.get_lock_f()),
                nav("nav:link", "2. Open the link", "The new tablet scans its code and takes the file from Documents, NOXEN Backups", i.get_wifi_f()),
                note("Without Wi-Fi the file can go over on a memory card"),
                h("On the new tablet"),
                note("Put the file in Documents, NOXEN Backups"),
                row("pl:unseal", "3. Restore the newest encrypted one", "It needs its password", i.get_restart()),
                note("Apps are not in the backup: install them again from the Store. Photos and files go over with the link or the card"),
            ],
        ),
        _ => return None,
    };
    Some((crate::i18n::tr(t), v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_is_put_in_order() {
        let s = "812 (a (b) c) S 1 812 812 0 -1 4194560 1 2 3 4 5 6 7 8 20 0 1 0 1234 99 88";
        assert_eq!(began(s), Some(("a (b) c".into(), 12.34)));
        assert_eq!(began("nothing"), None);
        let l = |n: &str, t: f32| (n.to_string(), t);
        let v = steps(vec![l("shell", 9.0), l("init", 0.5), l("udevd", 3.0), l("udevd", 2.0), l("late", 500.0)]);
        assert_eq!(v, vec![("init".into(), 0.5, 0.5), ("udevd".into(), 2.0, 1.5), ("shell".into(), 9.0, 7.0)]);
    }

    #[test]
    fn a_control_has_a_name_and_a_program() {
        assert_eq!(control("[Desktop Entry]\nName=Lamp; on\nExec=lamp on %u\n"), Some(("Lamp on".into(), "lamp on".into())));
        assert_eq!(control("Name=Only a name\n"), None);
        assert_eq!(control("Name=\nExec=x\n"), None);
    }

    #[test]
    fn half_size_is_for_the_chosen_app_only() {
        let p = [("half_com.Game.one", "1"), ("half_com.other", "0"), ("dark", "1")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        apply(&p);
        assert!(half("com.game.One") && !half("com.other") && !half("com.game") && !half("") && !half("dark"));
        apply(&Default::default());
        assert!(!half("com.game.one"));
    }
}
