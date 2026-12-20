//! NOXEN OS shell: the tablet interface of NOXEN OS (a tablet build of
//! NOXEN OS). Rust for the logic, Slint (ui/) for the interface.
//!
//! The sources are grouped by job:
//! - core/    the controller that wires the interface, saved data, words, keys
//! - system/  the device: battery, screen, sound, memory, sleep, settings
//! - wm/      windows: the Wayland compositor for outside apps, Split View,
//!            Slide Over and the desktop mode (window manager)
//! - apps/    the system apps (Files, Browser, Mail, Store, Clock, ...) and
//!            outside programs (Linux, Android, Windows)
//! - perf/    the speed modes
slint::include_modules!();

// ---- core ----
#[path = "core/controller.rs"]
pub mod controller;
#[path = "core/store.rs"]
pub mod store;
#[path = "core/i18n.rs"]
pub mod i18n;
#[path = "core/perms.rs"]
pub mod perms;
#[path = "core/keys.rs"]
pub mod keys;
#[path = "core/feedback.rs"]
pub mod feedback;
#[macro_use]
#[path = "core/theme_file.rs"]
pub mod theme_file;
#[path = "core/style.rs"]
pub mod style;
#[path = "core/ctl_style.rs"]
pub mod ctl_style;
#[path = "core/night.rs"]
pub mod night;
#[path = "core/update.rs"]
pub mod update;
#[path = "core/credits.rs"]
pub mod credits;
#[path = "core/appinfo.rs"]
pub mod appinfo;
#[path = "core/demo.rs"]
pub mod demo;
#[cfg(feature = "native")]
#[path = "core/vault.rs"]
pub mod vault;

// ---- system ----
#[path = "system/system.rs"]
pub mod system;
#[path = "system/ctl_settings.rs"]
pub mod ctl_settings;
#[path = "system/ctl_battery.rs"]
pub mod ctl_battery;
#[path = "system/ctl_bright.rs"]
pub mod ctl_bright;
#[path = "system/ctl_mem.rs"]
pub mod ctl_mem;
#[path = "system/ctl_rotate.rs"]
pub mod ctl_rotate;
#[cfg(feature = "native")]
#[path = "system/ctl_sleep.rs"]
pub mod ctl_sleep;
#[cfg(feature = "native")]
#[path = "system/face.rs"]
pub mod face;
#[cfg(feature = "native")]
#[path = "system/bat_learn.rs"]
pub mod bat_learn;
// NOXEN: System Monitor, health check, Safe mode, backup, report
#[path = "system/care.rs"]
pub mod care;
#[path = "system/lab.rs"]
pub mod lab;
#[path = "system/ctl_audio.rs"]
pub mod ctl_audio;
#[path = "system/sensorproxy.rs"]
pub mod sensorproxy;
#[path = "system/modem.rs"]
pub mod modem;
#[path = "system/voice.rs"]
pub mod voice;
#[cfg(feature = "native")]
#[path = "system/evdev_lite.rs"]
pub mod evdev_lite;
#[path = "system/ctl_share.rs"]
pub mod ctl_share;
#[cfg(feature = "native")]
#[path = "system/ctl_pick.rs"]
pub mod ctl_pick;
#[path = "system/ctl_appopts.rs"]
pub mod ctl_appopts;

// ---- windows ----
#[cfg(feature = "native")]
#[path = "wm/wl.rs"]
pub mod wl;
#[cfg(feature = "native")]
#[path = "wm/ctl_wl.rs"]
pub mod ctl_wl;
#[path = "wm/wm.rs"]
pub mod wm;

// ---- speed ----
#[path = "perf/perf.rs"]
pub mod perf;

// ---- apps ----
#[path = "apps/files.rs"]
pub mod files;
#[path = "apps/ctl_files.rs"]
pub mod ctl_files;
#[path = "apps/calc.rs"]
pub mod calc;
#[path = "apps/calendar.rs"]
pub mod calendar;
#[path = "apps/camera.rs"]
pub mod camera;
#[cfg(feature = "native")]
#[path = "apps/ctl_camera.rs"]
pub mod ctl_camera;
#[path = "apps/ctl_clock.rs"]
pub mod ctl_clock;
#[path = "apps/ctl_weather.rs"]
pub mod ctl_weather;
#[path = "apps/web.rs"]
pub mod web;
#[path = "apps/ctl_web.rs"]
pub mod ctl_web;
#[cfg(feature = "native")]
#[path = "apps/ctl_browser.rs"]
pub mod ctl_browser;
/// Web demo (no native browser): no websites on the home
#[cfg(not(feature = "native"))]
pub mod ctl_browser {
    pub fn shortcuts() -> Vec<(String, String, String, Option<std::path::PathBuf>)> {
        Vec::new()
    }
    pub fn shortcut_glyph(_id: &str) -> String {
        String::new()
    }
    pub fn shortcut_url(_id: &str) -> Option<String> {
        None
    }
    pub fn remove_shortcut(_id: &str) {}
}
#[cfg(feature = "native")]
#[path = "apps/mail.rs"]
pub mod mail;
#[cfg(feature = "native")]
#[path = "apps/ctl_mail.rs"]
pub mod ctl_mail;
#[cfg(feature = "native")]
#[path = "apps/ctl_maps.rs"]
pub mod ctl_maps;
#[cfg(feature = "native")]
#[path = "apps/ctl_code.rs"]
pub mod ctl_code;
#[cfg(feature = "native")]
#[path = "apps/ctl_store.rs"]
pub mod ctl_store;
#[path = "apps/apk.rs"]
pub mod apk;
#[path = "apps/linux_apps.rs"]
pub mod linux_apps;
#[path = "apps/windows.rs"]
pub mod windows;
#[cfg(feature = "native")]
#[path = "apps/cast.rs"]
pub mod cast;
#[path = "apps/media.rs"]
pub mod media;
#[path = "apps/player.rs"]
pub mod player;
#[cfg(target_arch = "wasm32")]
#[path = "apps/vfs.rs"]
pub mod vfs;
#[cfg(target_arch = "wasm32")]
#[path = "apps/vfs_data.rs"]
mod vfs_data;

/// Work off the UI thread. On the phone this is std::thread::spawn; the
/// browser demo has no threads (a spawn there stops the whole page), so the
/// work runs right away: on the web it only meets the demo's in-memory data
pub fn bg<F: FnOnce() + Send + 'static>(f: F) {
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(f);
    #[cfg(target_arch = "wasm32")]
    f();
}

/// Demo nel browser: stessa shell, dati finti, nessun accesso al sistema
#[cfg(all(target_arch = "wasm32", feature = "web"))]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn web_main() {
    use slint::ComponentHandle;
    // A panic in the browser stops the whole demo: say where in the console
    std::panic::set_hook(Box::new(|info| web_log(&format!("NOXEN OS demo panic: {info}"))));
    let ui = AppWindow::new().expect("finestra");
    // The phone's screen, 360x640 points: the page keeps the canvas at that
    // CSS size and scales it to the drawn phone. A size taken from the browser
    // window drew the shell zoomed in on 2x and 3x displays
    ui.window().set_size(slint::LogicalSize::new(360.0, 640.0));
    let now = chrono::Local::now().naive_local();
    // The demo opens like a phone started for the first time (big clock,
    // Settings, Files, Browser and Store, dock with Phone, Messages and
    // Camera), with the demo's contacts, notes and messages inside
    let mut store = demo::store();
    let first = store::Data::first_start();
    store.data.app_order = first.app_order;
    store.data.dock = first.dock;
    store.data.prefs.extend(first.prefs);
    let st = controller::wire(&ui, store, now, false);
    demo::apply(&ui, &st);
    ctl_files::index(&ui, &st, false);
    std::mem::forget(controller::start_timers(&ui, &st));
    let w = ui.global::<Weather>();
    w.set_temp("8°".into());
    w.set_place(crate::i18n::tr("Sesto Calende").into());
    w.set_desc(crate::i18n::tr("Mostly sunny").into());
    // Straight to the home, as after the first unlock
    ui.global::<Shell>().invoke_unlock();
    ui.run().expect("event loop");
}

#[cfg(all(target_arch = "wasm32", feature = "web"))]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn web_log(s: &str);
}
