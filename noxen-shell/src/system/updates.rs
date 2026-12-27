//! The System update page: what is new in parts, how far it is, tonight or
//! by itself, what changed after it, and the list of the earlier ones.
//! Looking and installing stay in the controller; this says it to the page
//! (ui/noxen/update.slint) and chooses the hour of the night.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use chrono::{Local, Timelike};
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::controller::{self, VERSION};
use crate::i18n::tr;
use crate::plus::pref;
use crate::update::Manifest;
use crate::{AppWindow, Icons, Sys, Upd, UpdPart};

pub const NOW: i32 = 0;
pub const LOOKING: i32 = 1;
pub const FOUND: i32 = 2;
pub const DOWNLOADING: i32 = 3;
pub const INSTALLING: i32 = 4;
pub const RESTART: i32 = 5;
pub const FAILED: i32 = 6;

/// One is waiting: the red 1 on the Settings icon
static WAITS: AtomicBool = AtomicBool::new(false);
/// This one was started by the night: it restarts by itself
static BY_NIGHT: AtomicBool = AtomicBool::new(false);

#[derive(Serialize, Deserialize, Clone, Default)]
struct Kept {
    version: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    date: String,
}

fn file(n: &str) -> PathBuf {
    crate::store::Store::data_dir().join(n)
}

fn on(k: &str, def: bool) -> bool {
    pref(k).map_or(def, |v| v == "1")
}

pub fn waiting() -> bool {
    WAITS.load(Relaxed)
}

// ---------- The notes, tested ----------

fn plain(t: &str) -> String {
    // [words](address) stays as its words
    let mut o = String::new();
    let mut r = t;
    while let Some(a) = r.find('[') {
        let Some(b) = r[a..].find("](").map(|x| x + a) else { break };
        let Some(c) = r[b..].find(')').map(|x| x + b) else { break };
        o.push_str(&r[..a]);
        o.push_str(&r[a + 1..b]);
        r = &r[c + 1..];
    }
    o.push_str(r);
    o.replace("**", "").replace('`', "").trim().to_string()
}

/// The release's text in parts: a heading starts one, its lines follow.
/// Text without headings is one part with no title
pub fn parts(notes: &str) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = Vec::new();
    for l in notes.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("---")) {
        if l.starts_with('#') {
            v.push((plain(l.trim_start_matches('#')), String::new()));
            continue;
        }
        let point = l.strip_prefix("- ").or_else(|| l.strip_prefix("* "));
        let t = plain(point.unwrap_or(l));
        if t.is_empty() {
            continue;
        }
        if v.is_empty() {
            v.push(Default::default());
        }
        if let Some(p) = v.last_mut() {
            if !p.1.is_empty() {
                p.1.push('\n');
            }
            if point.is_some() {
                p.1.push_str("• ");
            }
            p.1.push_str(&t);
        }
    }
    v.retain(|p| !p.0.is_empty() || !p.1.is_empty());
    v.truncate(12);
    v
}

/// Which picture a part gets, by its words
fn sort_of(t: &str) -> i32 {
    let t = t.to_lowercase();
    let has = |l: &[&str]| l.iter().any(|w| t.contains(w));
    if has(&["speed", "fast", "smooth", "سرع"]) {
        0
    } else if has(&["battery", "charg", "بطاري", "شحن"]) {
        1
    } else if has(&["camera", "photo", "كامير", "صور"]) {
        2
    } else if has(&["secur", "privacy", "lock", "أمان", "خصوص"]) {
        3
    } else if has(&["android", "app", "برامج", "تطبيق"]) {
        4
    } else if has(&["look", "design", "theme", "شكل", "تصميم"]) {
        5
    } else if has(&["wi-fi", "wifi", "network", "web", "واي فاي", "شبك"]) {
        6
    } else {
        7
    }
}

/// Minutes left, from what was done in so many seconds
fn left(done: f32, secs: u64) -> Option<u64> {
    (done > 0.04 && done < 1.0 && secs >= 5).then(|| ((secs as f64 * (1.0 - done as f64) / done as f64) / 60.0).ceil() as u64)
}

/// The night's hour: between 2 and 5, on the charger, nobody looking, once
fn due(hour: u32, charging: bool, battery: i32, screen_off: bool, tried_today: bool) -> bool {
    (2..5).contains(&hour) && charging && battery >= 30 && screen_off && !tried_today
}

// ---------- To the page ----------

fn rows(ui: &AppWindow, notes: &str) -> ModelRc<UpdPart> {
    let i = ui.global::<Icons>();
    let v: Vec<UpdPart> = parts(notes)
        .into_iter()
        .map(|(t, b)| {
            let k = sort_of(&t);
            let glyph = match k {
                0 => i.get_bolt_f(),
                1 => i.get_battery_f(),
                2 => i.get_camera_f(),
                3 => i.get_shield_f(),
                4 => i.get_apps_f(),
                5 => i.get_palette_f(),
                6 => i.get_wifi_f(),
                _ => i.get_star_f(),
            };
            UpdPart { glyph, title: if t.is_empty() { tr("In this version") } else { t }.into(), body: b.into(), hue: k }
        })
        .collect();
    ModelRc::new(VecModel::from(v))
}

/// Where it stands, and a word about it
pub fn stage(ui: &AppWindow, n: i32, word: &str) {
    let g = ui.global::<Upd>();
    g.set_stage(n);
    g.set_word(if word.is_empty() { String::new() } else { tr(word) }.into());
    if n != DOWNLOADING && n != INSTALLING {
        g.set_left("".into());
        g.set_part(0.0);
    }
    let w = matches!(n, FOUND | RESTART) || (n == FAILED && ui.global::<Sys>().get_update_available());
    if WAITS.swap(w, Relaxed) != w {
        // the icon's number, once nothing holds the state
        slint::Timer::single_shot(Duration::ZERO, || {
            if let (Some(ui), Some(st)) = (controller::ui_handle(), controller::shared()) {
                if let Ok(st) = st.try_borrow() {
                    controller::push_apps(&ui, &st);
                }
            }
        });
    }
    if n == FAILED {
        BY_NIGHT.store(false, Relaxed);
    }
}

pub fn found(ui: &AppWindow, m: &Manifest) {
    let g = ui.global::<Upd>();
    g.set_version(m.version.clone().into());
    g.set_size(if m.size > 0 { crate::files::human_size(m.size) } else { String::new() }.into());
    g.set_date(m.date.chars().take(10).collect::<String>().into());
    g.set_parts(rows(ui, &m.notes));
    g.set_tonight(pref("upd_tonight").as_deref() == Some(m.version.as_str()));
    checked(ui);
    stage(ui, FOUND, "");
}

/// Nothing newer; the server's text is this version's own when it is the same
pub fn none(ui: &AppWindow, m: Option<&Manifest>) {
    let g = ui.global::<Upd>();
    g.set_version(VERSION.into());
    g.set_size("".into());
    g.set_date("".into());
    g.set_parts(m.filter(|m| m.version.trim_start_matches('v') == VERSION).map(|m| rows(ui, &m.notes)).unwrap_or_default());
    checked(ui);
    stage(ui, NOW, "");
}

fn checked(ui: &AppWindow) {
    let t = Local::now().format("%F %H:%M").to_string();
    ui.global::<Upd>().set_checked(t.as_str().into());
    controller::remember("upd_checked", t);
}

pub fn progress(ui: &AppWindow, part: f32, downloading: bool, secs: u64) {
    let g = ui.global::<Upd>();
    g.set_stage(if downloading { DOWNLOADING } else { INSTALLING });
    g.set_part(part);
    g.set_left(match left(part, secs) {
        Some(m) if m > 1 => format!("{m} {}", tr("minutes left")),
        Some(_) => tr("About a minute left"),
        None => String::new(),
    }.into());
}

/// It is in: what is new waits for the next start
pub fn installed(ui: &AppWindow, notes: &str) {
    let k = Kept { version: ui.global::<Sys>().get_update_version().into(), notes: notes.into(), date: Local::now().format("%F").to_string() };
    let _ = std::fs::write(file("update.json"), serde_json::to_string(&k).unwrap_or_default());
    stage(ui, RESTART, "");
    if BY_NIGHT.swap(false, Relaxed) {
        slint::Timer::single_shot(Duration::from_secs(20), || {
            let Some(ui) = controller::ui_handle() else { return };
            // somebody woke it meanwhile: the question stays on the screen
            if ui.global::<crate::Shell>().get_screen_off() {
                ui.global::<Sys>().invoke_reboot_now();
            }
        });
    }
}

fn log() -> Vec<Kept> {
    std::fs::read_to_string(file("updates.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn show_log(ui: &AppWindow, l: &[Kept]) {
    let v: Vec<UpdPart> = l.iter().rev().take(6).map(|k| UpdPart { title: format!("NOXEN OS {}", k.version).into(), body: k.date.as_str().into(), ..Default::default() }).collect();
    ui.global::<Upd>().set_history(ModelRc::new(VecModel::from(v)));
}

/// The start: after an update, what is new, once
fn first(ui: &AppWindow) {
    let mut l = log();
    if let Some(k) = std::fs::read_to_string(file("update.json")).ok().and_then(|t| serde_json::from_str::<Kept>(&t).ok()) {
        if k.version.trim_start_matches('v') == VERSION {
            let g = ui.global::<Upd>();
            g.set_news_parts(rows(ui, &k.notes));
            g.set_news(!parts(&k.notes).is_empty());
            l.push(Kept { notes: String::new(), ..k });
            let from = l.len().saturating_sub(20);
            let _ = std::fs::write(file("updates.json"), serde_json::to_string(&l[from..]).unwrap_or_default());
            let _ = std::fs::remove_file(file("update.json"));
        }
    }
    show_log(ui, &l);
}

fn switches(ui: &AppWindow) {
    let g = ui.global::<Upd>();
    g.set_auto_look(on("upd_auto", true));
    g.set_night(on("upd_night", false));
    g.set_test(crate::update::channel() == "test");
}

/// The page was opened: like asking for it
pub fn opened(ui: &AppWindow) {
    slint::Timer::single_shot(Duration::from_millis(450), || {
        let Some(ui) = controller::ui_handle() else { return };
        switches(&ui);
        if matches!(ui.global::<Upd>().get_stage(), NOW | FAILED) && !ui.global::<Sys>().get_update_available() {
            controller::check_os_update(&ui);
        }
    });
    let _ = ui;
}

/// Every two minutes, the screen off too. `n`: how many times before
pub fn tick(ui: &AppWindow, n: u32) {
    let s = ui.global::<Sys>();
    if s.get_update_ready() || s.get_update_progress() >= 0.0 {
        return;
    }
    // only NOXEN's own server is asked without a tap
    if n % 180 == 0 && on("upd_auto", true) && crate::update::manifest_url().starts_with("https://eyad-ayman.github.io/noxen-os/") {
        return controller::check_os_update(ui);
    }
    if !s.get_update_available() || !(on("upd_night", false) || ui.global::<Upd>().get_tonight()) {
        return;
    }
    let now = Local::now();
    let today = now.format("%F").to_string();
    if due(now.hour(), s.get_charging(), s.get_battery(), ui.global::<crate::Shell>().get_screen_off(), pref("upd_tried").as_ref() == Some(&today)) {
        controller::remember("upd_tried", today);
        BY_NIGHT.store(true, Relaxed);
        controller::start_os_update(ui);
    }
}

/// Once after it happened: the tablet stopped by itself, or the interface
/// before the last update had to come back
fn say_stopped() {
    slint::Timer::single_shot(std::time::Duration::from_secs(12), || {
        let seen = crate::plus::pref("box_seen").unwrap_or_default();
        let stopped = crate::blackbox::news(&seen);
        let back = std::env::var_os("XDG_RUNTIME_DIR").map(|d| std::path::Path::new(&d).join("noxen-went-back")).filter(|p| p.exists());
        if stopped.is_none() && back.is_none() {
            return;
        }
        let (Some(ui), Some(st)) = (crate::controller::ui_handle(), crate::controller::shared()) else { return };
        if let Ok(mut s) = st.try_borrow_mut() {
            let tr = crate::i18n::tr;
            if stopped.is_some() {
                crate::controller::post(&ui, &mut s, "settings", &tr("The tablet stopped by itself"), &tr("Its last minute is in Settings, Health check, Black box"), crate::feedback::Sound::Notification);
            }
            if let Some(p) = back {
                crate::controller::post(&ui, &mut s, "settings", &tr("The interface before the update is back"), &tr("The new one did not stay up. Your data is as it was"), crate::feedback::Sound::Notification);
                let _ = std::fs::remove_file(p);
            }
        }
        if let Some(when) = stopped {
            crate::controller::remember("box_seen", when);
        }
    });
}

pub fn wire(ui: &AppWindow) {
    say_stopped();
    let g = ui.global::<Upd>();
    g.set_version(VERSION.into());
    let w = ui.as_weak();
    g.on_set(move |k, v| {
        let Some(ui) = w.upgrade() else { return };
        controller::remember(if k == "night" { "upd_night" } else { "upd_auto" }, if v { "1" } else { "0" }.into());
        switches(&ui);
    });
    let w = ui.as_weak();
    g.on_at_night(move || {
        let Some(ui) = w.upgrade() else { return };
        let g = ui.global::<Upd>();
        let on = !g.get_tonight();
        g.set_tonight(on);
        controller::remember("upd_tonight", if on { g.get_version().to_string() } else { String::new() });
    });
    slint::Timer::single_shot(Duration::from_millis(1500), || {
        let Some(ui) = controller::ui_handle() else { return };
        switches(&ui);
        ui.global::<Upd>().set_checked(pref("upd_checked").unwrap_or_default().into());
        first(&ui);
    });
}

/// For the pictures: each state with made-up notes
pub fn demo(ui: &AppWindow, n: i32) {
    let g = ui.global::<Upd>();
    g.set_version("1.1.0".into());
    g.set_checked("2026-12-25 07:00".into());
    let notes = "## Faster everywhere\nApps and pages open at once.\n## Lily\n- Hears Arabic and English\n- Works without internet\n## Camera\nSharper video and a new lapse mode.\n## Privacy\nEach app asks before it uses the microphone.";
    g.set_parts(rows(ui, notes));
    g.set_news_parts(rows(ui, notes));
    g.set_size("46.2 MB".into());
    g.set_date("2026-12-25".into());
    show_log(ui, &[Kept { version: "1.0.0".into(), date: "2026-12-10".into(), ..Default::default() }]);
    stage(ui, n, if n == FAILED { "Server unreachable" } else { "" });
    if n == INSTALLING {
        progress(ui, 0.62, false, 200);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_in_parts() {
        let p = parts("Intro **bold**\n\n## Speed\n- One\n- [Two](https://x.y)\n### Camera\nText `a`\n---\n");
        assert_eq!(p, vec![(String::new(), "Intro bold".to_string()), ("Speed".into(), "• One\n• Two".into()), ("Camera".into(), "Text a".into())]);
        assert!(parts("  \n").is_empty());
        assert_eq!(plain("a [b"), "a [b");
        assert_eq!((sort_of("Faster"), sort_of("الكاميرا"), sort_of("Other")), (0, 2, 7));
    }

    #[test]
    fn the_night_and_the_time_left() {
        assert!(due(3, true, 80, true, false));
        assert!(!due(5, true, 80, true, false) && !due(3, false, 80, true, false) && !due(3, true, 20, true, false));
        assert!(!due(3, true, 80, false, false) && !due(3, true, 80, true, true));
        assert_eq!(left(0.5, 120), Some(2));
        assert_eq!(left(0.01, 120), None);
        assert_eq!(left(1.0, 120), None);
    }
}
