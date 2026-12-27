//! Speed modes (NOXEN): Balanced, Turbo, Battery Saver and Ultra Lite, the
//! performance meter and "Free memory".
//!
//! - Turbo: every core and the GPU at the top (the tablet's own default)
//! - Balanced: the clocks follow the work
//! - Battery Saver: the CPU capped near 60 %, the GPU low, 30 frames a second
//! - Ultra Lite: Turbo clocks and the shell draws less: no shadows, no
//!   blur, no wallpaper picture, no animations that follow the finger
//!
//! The clocks are set by the helper (`noxen-helper speed <mode>`, as root);
//! the mode is kept in the shell's preferences and in /var/lib/noxen

use std::cell::Cell;

use slint::ComponentHandle;

use crate::{AppWindow, Perf, Sys, Theme};

const NAMES: [&str; 4] = ["balanced", "turbo", "saver", "lite"];

thread_local! {
    /// what Lite and the wallpaper were before Ultra Lite (the user's own)
    static BEFORE: Cell<Option<(bool, bool)>> = const { Cell::new(None) };
    static HUD_TIMER: slint::Timer = slint::Timer::default();
    static LAST_FRAMES: Cell<(u32, Option<std::time::Instant>)> = const { Cell::new((0, None)) };
}

fn pref_path() -> std::path::PathBuf {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_else(|| "/tmp".into());
    home.join(".config/noxen/speed-mode")
}

fn saved_mode() -> i32 {
    let s = std::fs::read_to_string(pref_path()).ok().or_else(|| std::fs::read_to_string("/var/lib/noxen/speed-mode").ok()).unwrap_or_default();
    NAMES.iter().position(|n| *n == s.trim()).map(|i| i as i32).unwrap_or(1)
}

/// The frame rate cap of the screen (0: as fast as the panel)
fn frame_rate(_fps: u32) {
    #[cfg(feature = "device")]
    i_slint_backend_linuxkms::set_frame_rate(_fps);
}

fn apply(ui: &AppWindow, mode: i32, save: bool) {
    let mode = mode.clamp(0, 3);
    ui.global::<Perf>().set_mode(mode);
    // Ultra Lite: Lite drawing and no wallpaper picture; the user's own
    // choices come back when another mode is chosen
    let theme = ui.global::<Theme>();
    let sys = ui.global::<Sys>();
    if mode == 3 {
        if BEFORE.with(|b| b.get()).is_none() {
            BEFORE.with(|b| b.set(Some((theme.get_lite(), sys.get_no_wallpaper()))));
        }
        theme.set_lite(true);
        // NOXEN: the wallpaper stays (the screen redraws only what changed,
        // so a still picture costs nothing while you use it)
    } else if let Some((lite, nowp)) = BEFORE.with(|b| b.take()) {
        theme.set_lite(lite || crate::care::safe_mode());
        sys.set_no_wallpaper(nowp);
    }
    // Battery Saver: 30 frames a second; the others as the Display page says
    if mode == 2 {
        frame_rate(30);
    } else if let (Some(ui2), Some(st)) = (crate::controller::ui_handle(), crate::controller::shared()) {
        if let Ok(s) = st.try_borrow() {
            crate::ctl_settings::apply_frame_rate(&ui2, &s);
        }
    }
    if save {
        let p = pref_path();
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&p, NAMES[mode as usize]);
        // the clocks, as root, off the interface thread
        #[cfg(feature = "native")]
        {
            let name = NAMES[mode as usize];
            std::thread::spawn(move || {
                crate::system::helper(&["speed", name]);
            });
        }
    }
}

thread_local! {
    /// the light look was turned on by the heat (not by you)
    static HOT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Thermal Intelligence (release spec): hot, the effects get lighter (no
/// blur, no shadows) until the tablet cools; your own choice comes back.
/// Looked at every 30 s by the clock, only while the screen is on
pub fn thermal_check(ui: &AppWindow) {
    let batt = std::fs::read_dir("/sys/class/power_supply")
        .ok()
        .and_then(|d| d.flatten().map(|e| e.path().join("temp")).find(|p| p.exists()))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|v| v.trim().parse::<f32>().ok())
        .map(|v| v / 10.0);
    let cpu = (0..8)
        .filter_map(|z| std::fs::read_to_string(format!("/sys/class/thermal/thermal_zone{z}/temp")).ok())
        .filter_map(|v| v.trim().parse::<f32>().ok())
        .map(|v| v / 1000.0)
        .fold(None, |m: Option<f32>, v| Some(m.map_or(v, |m| m.max(v))));
    // "Earlier" (Settings, Speed): four degrees sooner, eight for the chip
    let early = crate::controller::shared().and_then(|st| st.try_borrow().ok().map(|s| s.store.data.prefs.get("nx_heat").map(|v| v == "Earlier").unwrap_or(false))).unwrap_or(false);
    let (b, c) = if early { (4.0, 8.0) } else { (0.0, 0.0) };
    let hot = batt.is_some_and(|t| t >= 42.0 - b) || cpu.is_some_and(|t| t >= 78.0 - c);
    let cool = batt.is_none_or(|t| t < 39.0 - b) && cpu.is_none_or(|t| t < 68.0 - c);
    let theme = ui.global::<Theme>();
    let was = HOT.with(|h| h.get());
    if hot && !was && !theme.get_lite() {
        HOT.with(|h| h.set(true));
        theme.set_lite(true);
        crate::controller::toast(ui, "The tablet is warm: lighter effects until it cools");
    } else if was && cool {
        HOT.with(|h| h.set(false));
        // it was off before the heat (it is only turned on when off):
        // off again, unless Ultra Lite was chosen meanwhile
        if ui.global::<Perf>().get_mode() != 3 {
            theme.set_lite(crate::care::safe_mode());
        }
    }
}

/// Memory, temperature and clock for the meter
pub fn read_hud() -> (String, String, String) {
    let info = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let kb = |k: &str| info.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).unwrap_or(0);
    let (total, avail) = (kb("MemTotal:"), kb("MemAvailable:"));
    let ram = if total > 0 { format!("RAM {} MB", (total - avail) / 1024) } else { String::new() };
    // the battery's or the first thermal zone's temperature
    let temp = std::fs::read_dir("/sys/class/power_supply")
        .ok()
        .and_then(|d| d.flatten().map(|e| e.path().join("temp")).find(|p| p.exists()))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|v| v.trim().parse::<f32>().ok())
        .map(|v| v / 10.0)
        .or_else(|| std::fs::read_to_string("/sys/class/thermal/thermal_zone0/temp").ok().and_then(|v| v.trim().parse::<f32>().ok()).map(|v| v / 1000.0))
        .map(|c| format!("{c:.0}°C"))
        .unwrap_or_default();
    // the fastest core's clock now
    let mhz = (0..8)
        .filter_map(|c| std::fs::read_to_string(format!("/sys/devices/system/cpu/cpu{c}/cpufreq/scaling_cur_freq")).ok())
        .filter_map(|v| v.trim().parse::<u64>().ok())
        .max()
        .map(|k| format!("{} MHz", k / 1000))
        .unwrap_or_default();
    (ram, temp, mhz)
}

fn hud_tick(ui: &AppWindow) {
    let p = ui.global::<Perf>();
    #[cfg(feature = "native")]
    let frames = crate::ctl_wl::FRAMES_DRAWN.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(feature = "native"))]
    let frames = 0u32;
    let (last, at) = LAST_FRAMES.with(|l| l.get());
    let now = std::time::Instant::now();
    if let Some(at) = at {
        let secs = now.duration_since(at).as_secs_f32().max(0.1);
        p.set_hud_fps(format!("{:.0} fps", frames.wrapping_sub(last) as f32 / secs).into());
    }
    LAST_FRAMES.with(|l| l.set((frames, Some(now))));
    let (ram, temp, mhz) = read_hud();
    p.set_hud_ram(ram.into());
    p.set_hud_temp(temp.into());
    p.set_hud_cpu(mhz.into());
}

fn mem_avail_mb() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|m| m.lines().find(|l| l.starts_with("MemAvailable:")).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()))
        .map(|kb| kb / 1024)
        .unwrap_or(0)
}

/// Free memory: the apps in the background close (not the ones on screen),
/// the page cache goes; the meter says how much came back
fn clean(ui: &AppWindow) {
    let p = ui.global::<Perf>();
    p.set_cleaned(crate::i18n::tr("Working…").into());
    let before = mem_avail_mb();
    #[cfg(feature = "native")]
    crate::ctl_wl::close_background_apps();
    let w = ui.as_weak();
    std::thread::spawn(move || {
        #[cfg(feature = "native")]
        crate::system::helper(&["clean"]);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let after = mem_avail_mb();
        let freed = after.saturating_sub(before);
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = w.upgrade() {
                let t = crate::i18n::tr("{} MB freed").replacen("{}", &freed.to_string(), 1);
                ui.global::<Perf>().set_cleaned(t.into());
            }
        });
    });
}

pub fn wire(ui: &AppWindow) {
    let p = ui.global::<Perf>();
    // the saved mode, without calling the helper again (the speed service
    // set the clocks at boot)
    apply(ui, saved_mode(), false);
    {
        let w = ui.as_weak();
        p.on_set_mode(move |m| {
            if let Some(ui) = w.upgrade() {
                apply(&ui, m, true);
            }
        });
    }
    {
        let w = ui.as_weak();
        p.on_clean_ram(move || {
            if let Some(ui) = w.upgrade() {
                clean(&ui);
            }
        });
    }
    p.on_set_freeze(|_| {});
    // the meter: once a second, only while it is shown
    let w = ui.as_weak();
    HUD_TIMER.with(|t| {
        t.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(1), move || {
            if let Some(ui) = w.upgrade() {
                if ui.global::<Perf>().get_hud() {
                    hud_tick(&ui);
                }
            }
        })
    });
}
