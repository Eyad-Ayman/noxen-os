//! Impostazioni: pagine Wi-Fi, Bluetooth, rete mobile, archiviazione, ecc.

use crate::controller::{catalog, glyph, model, shared, toast, Shared, State};
use crate::system as sys;
use crate::with;
use crate::*;
use slint::{ComponentHandle, SharedString};

fn wifi_rows(v: Vec<sys::WifiNet>) -> Vec<WifiRow> {
    v.into_iter().map(|n| WifiRow { ssid: n.ssid.into(), signal: n.signal, secure: n.secure, active: n.active }).collect()
}

fn scan(ui: &AppWindow, msg: Option<String>) {
    let s = ui.global::<Settings>();
    s.set_wifi_busy(true);
    s.set_wifi_msg("".into());
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        // just switched on, the radio needs a few seconds before it sees
        // anything: the wheel keeps turning while it tries again
        let mut nets = sys::wifi_scan();
        for _ in 0..3 {
            if !nets.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_secs(3));
            nets = sys::wifi_scan();
        }
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = weak.upgrade() else { return };
            let s = ui.global::<Settings>();
            s.set_wifi_busy(false);
            let label = msg.unwrap_or_else(|| if nets.is_empty() { crate::i18n::tr("No networks found") } else { crate::i18n::tr("{} networks").replacen("{}", &nets.len().to_string(), 1) });
            s.set_wifi_msg(label.into());
            s.set_networks(model(wifi_rows(nets)));
        });
    });
}

/// Reti finte per screenshot e test
pub fn demo_networks(ui: &AppWindow, nets: Vec<sys::WifiNet>) {
    let s = ui.global::<Settings>();
    s.set_wifi_msg(crate::i18n::tr("{} networks").replacen("{}", &nets.len().to_string(), 1).into());
    s.set_networks(model(wifi_rows(nets)));
}

// ---------- Pagine generiche ----------

thread_local! {
    static STACK: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    static ERASE_ARMED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static BUILD_TAPS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static BT: std::cell::RefCell<Vec<sys::BtDev>> = const { std::cell::RefCell::new(Vec::new()) };
    static BT_SCANNING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static BT_FORGET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static BT_BUSY: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    static BT_TICK: std::cell::RefCell<Option<slint::Timer>> = const { std::cell::RefCell::new(None) };
}

/// 20 s scan; the list refreshes every 3 s while it runs
fn bt_scan(ui: &AppWindow) {
    let weak = ui.as_weak();
    let tick = slint::Timer::default();
    tick.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(3), move || {
        if let Some(ui) = weak.upgrade() {
            bt_job(&ui, || None);
        }
    });
    BT_TICK.with(|t| *t.borrow_mut() = Some(tick));
    ui.global::<Settings>().set_busy_key("act:btscan".into());
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        sys::bt_scan(20);
        let _ = slint::invoke_from_event_loop(move || {
            BT_TICK.with(|t| *t.borrow_mut() = None);
            BT_SCANNING.with(|b| b.set(false));
            if let Some(ui) = weak.upgrade() {
                if ui.global::<Settings>().get_busy_key() == "act:btscan" {
                    ui.global::<Settings>().set_busy_key("".into());
                }
                bt_job(&ui, || None);
            }
        });
    });
}

/// Runs a Bluetooth job off the UI thread, then reloads the device list and
/// the page; `msg` is shown as a toast when the job returns one
thread_local! {
    /// the device list was asked for since the Bluetooth page opened
    static BT_ASKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Recently deleted: tapped once, a second tap empties it
    static TRASH_ARMED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// the saved networks were asked for since the First network page opened
    static WIFI_ASKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// NOXEN System Monitor: refreshes its page while it is on screen
    static MON_TIMER: std::cell::RefCell<Option<slint::Timer>> = const { std::cell::RefCell::new(None) };
    /// NOXEN backup to put back: tapped once, a second tap restores
    static RESTORE_ARMED: std::cell::RefCell<Option<usize>> = const { std::cell::RefCell::new(None) };
    /// NOXEN Focus session: its end, whether it turned Do Not Disturb on, its timer
    static FOCUS: std::cell::RefCell<Option<(std::time::Instant, bool, slint::Timer)>> = const { std::cell::RefCell::new(None) };
}

// ---- NOXEN care pages ----

fn monitor_rows() -> Vec<SRow> {
    let s = crate::care::sample();
    let mut v = vec![
        h("Processor"),
        val("", "Load", &match s.cpu { Some(c) => format!("{c:.0}%  ·  {} cores on, {} MHz now", s.cores_online, s.cpu_mhz), None => "Measuring…".into() }),
        val("", "Waiting work", &format!("{:.2} (more than {} means it is busy)", s.load1, s.cores_online)),
        h("Memory"),
        val("", "RAM", &format!("{} of {} in use", crate::care::gb(s.mem_used_mb), crate::care::gb(s.mem_total_mb))),
        val("", "RAM swap", &if s.swap_total_mb > 0 { format!("{} of {} in use", crate::care::gb(s.swap_used_mb), crate::care::gb(s.swap_total_mb)) } else { "Off".into() }),
        h("Storage"),
        val("", "System", &format!("{} free of {}", crate::care::gb(s.disk_free_mb), crate::care::gb(s.disk_total_mb))),
    ];
    if s.home_total_mb != s.disk_total_mb {
        v.push(val("", "Your files", &format!("{} free of {}", crate::care::gb(s.home_free_mb), crate::care::gb(s.home_total_mb))));
    }
    v.push(h("Temperature and battery"));
    v.push(val("", "Hottest part", &s.temp_max.map(|t| format!("{t:.0} °C")).unwrap_or_else(|| "Not reported".into())));
    if let Some(b) = s.battery {
        let cur = s.current_ma.map(|c| format!(", {} mA", c.abs())).unwrap_or_default();
        v.push(val("", "Battery", &format!("{b}% · {}{cur}", crate::i18n::tr(if s.bat_status.is_empty() { "Unknown" } else { &s.bat_status }))));
    }
    if let Some(t) = s.temp_battery {
        v.push(val("", "Battery temperature", &format!("{t:.0} °C")));
    }
    v.push(val("", "On for", &crate::care::uptime_words(s.uptime_s)));
    v.push(note("Read every 2 seconds while this page is open, and never in the background. Load and current are estimates"));
    v
}

// ---- NOXEN Advanced Lab ----

thread_local! {
    /// status bar extras chosen (RAM, heat, network) and the memory warning
    static LAB_FLAGS: std::cell::Cell<(bool, bool, bool, bool)> = const { std::cell::Cell::new((false, false, false, true)) };
    static LAB_TICK: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}
static PING: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
/// The last answer of the system files check
static FILES_CHECK: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// The Lab's own prefs: Restore defaults turns all of these off
const LAB_PREFS: [&str; 6] = ["sb_pct", "sb_ram", "sb_temp", "sb_net", "lab_extradim", "extradim"];

/// The Lab's choices on screen (at start and after each change)
pub fn lab_apply(ui: &AppWindow, st: &State) {
    let p = |k: &str| st.store.data.prefs.get(k).map(|v| v == "1").unwrap_or(false);
    let sys = ui.global::<Sys>();
    sys.set_sb_pct(p("sb_pct"));
    sys.set_sb_no_wifi(p("sb_nowifi"));
    sys.set_sb_no_bt(p("sb_nobt"));
    // the notifications wait in Notification Center: no icons in the bar
    // unless asked for
    sys.set_sb_no_notifs(pb(st, "sb_nonotifs", true));
    let lvl: f32 = st.store.data.prefs.get("extradim").and_then(|v| v.parse().ok()).unwrap_or(0.4);
    sys.set_dim_alpha(if p("lab_extradim") { 0.15 + 0.5 * lvl.clamp(0.0, 1.0) } else { 0.0 });
    let flags = (p("sb_ram"), p("sb_temp"), p("sb_net"), st.store.data.prefs.get("lab_psi").map(|v| v != "0").unwrap_or(true));
    LAB_FLAGS.with(|f| f.set(flags));
    if !(flags.0 || flags.1 || flags.2) {
        sys.set_sb_extra("".into());
    }
}

/// Every second with the screen on (the shell's clock tick)
pub fn lab_tick(ui: &AppWindow) {
    let n = LAB_TICK.with(|t| {
        let n = t.get().wrapping_add(1);
        t.set(n);
        n
    });
    let (ram, temp, net, psi) = LAB_FLAGS.with(|f| f.get());
    if (ram || temp || net) && n % 2 == 0 {
        ui.global::<Sys>().set_sb_extra(crate::lab::status_text(ram, temp, net).into());
    }
    if n % 60 == 1 {
        crate::lab::note_memory();
    }
    if psi && n % 15 == 7 && crate::lab::psi_alert() {
        if let Some(st) = shared() {
            if let Ok(mut st) = st.try_borrow_mut() {
                crate::controller::post(ui, &mut st, "settings", "Memory is running short", "Apps are waiting for memory. Close the ones you are not using", crate::feedback::Sound::Notification);
            }
        }
    }
}

fn lab_rows(i: &Icons<'_>) -> Vec<SRow> {
    vec![
        note("Pro settings for this tablet. Only what its kernel and drivers really support is here, and Restore defaults at the bottom puts the Lab's changes back"),
        nav("nav:lab_perf", "Performance Engine", "Speed modes, memory, start time, a report", i.get_chip_f()),
        nav("nav:lab_visual", "Visual Engine", "Animations, contrast, Extra dim, display", i.get_palette_f()),
        nav("nav:lab_ui", "System UI Mods", "Status bar extras, gestures, lock screen", i.get_tune_f()),
        nav("nav:lab_kernel", "Kernel Controls", "Processor governor, storage scheduler, RAM swap", i.get_code_f()),
        nav("nav:lab_hw", "Hardware Controls", "Sensors, display, audio, USB, network", i.get_devices_f()),
        nav("nav:lab_sec", "Privacy & Security", "Protection status of the tablet", i.get_security_f()),
        nav("nav:lab_dev", "Developer Tools", "Processes, services, crashes, logs", i.get_dashboard_f()),
        h("Recovery"),
        nav("nav:health", "Safe mode and health check", if crate::care::safe_mode() { "Safe mode is on" } else { "If something goes wrong" }, i.get_shield_f()),
        nav("nav:rescue", "NOXEN Recovery", "Keep the system, repair it, go back", i.get_backup_f()),
        act("act:labreset", "Restore defaults", "Turns off the status bar extras and Extra dim, and puts the processor and storage back as the speed mode sets them", i.get_restart()),
    ]
}

fn lab_perf_rows(st: &State, i: &Icons<'_>) -> Vec<SRow> {
    let mode = std::fs::read_to_string(std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default().join(".config/noxen/speed-mode")).or_else(|_| std::fs::read_to_string("/var/lib/noxen/speed-mode")).unwrap_or_default();
    let mode = match mode.trim() { "turbo" => "Turbo", "saver" => "Battery Saver", "lite" => "Ultra Lite", _ => "Balanced" };
    let mut v = vec![
        h("Profiles"),
        nav("nav:speed", "Speed mode", mode, i.get_bolt_f()),
        val("opt:saversched", "Battery Saver by the clock", &opt(st, "saversched")),
        h("Memory"),
        val("", "Memory pressure", &match crate::lab::psi_memory() { Some(p) if p >= 10.0 => format!("High: apps waited {p:.0}% of the last 10 seconds"), Some(p) => format!("Low ({p:.1}%)"), None => "Not reported by this kernel".into() }),
        val("", "Memory use history", &match crate::lab::memory_history() { Some((lo, avg, hi, n)) => format!("{lo}% to {hi}%, {avg}% on average, over {n} min"), None => "Measured once a minute with the screen on".into() }),
        sw("p:lab_psi", "Warn when memory runs short", "A notification when apps keep waiting for memory", pb(st, "lab_psi", true)),
        h("Start"),
        val("", "Start time", &crate::lab::boot_seconds().map(|s| format!("{s} s from power on to the interface")).unwrap_or_else(|| "Measured at the next start".into())),
    ];
    let starts = crate::lab::boot_history();
    if starts.len() > 1 {
        let list: Vec<String> = starts.iter().rev().map(|s| format!("{s} s")).collect();
        v.push(val("", "Last starts, newest first", &list.join(", ")));
    }
    v.push(h("Opening time of apps"));
    let times = crate::guard::open_times();
    if times.is_empty() {
        v.push(note("Open a mobile app, a Linux app or the browser: the time from the tap to its first picture shows here"));
    }
    let names = catalog();
    for (id, last, avg) in times.iter().take(8) {
        let name = names.iter().find(|a| a.0 == *id).map(|a| a.1.clone()).unwrap_or_else(|| id.clone());
        v.push(val("", &name, &format!("{}, {} on average", crate::guard::seconds(*last), crate::guard::seconds(*avg))));
    }
    v.push(h("What woke the tablet"));
    let wakes = crate::lab::wakeups();
    if wakes.is_empty() {
        v.push(note("Nothing since the start, or this kernel does not count it"));
    }
    for (name, n, secs) in wakes.iter().take(6) {
        v.push(val("", name, &format!("{n} times, {secs} s awake")));
    }
    v.push(h("Mobile apps"));
    v.push(val("opt:android_idle", "Close background mobile apps", &opt(st, "android_idle")));
    v.push(note("In the background a mobile app is paused and uses no processor. It goes on where it was when you open it again. Closed, it gives its memory back and starts anew the next time"));
    v.push(h("Optimization report"));
    let saver = mode == "Battery Saver";
    for (lvl, t) in crate::lab::optimization_report(saver, mode == "Ultra Lite") {
        v.push(val("", ["Good", "Tip", "Fix"][lvl.min(2) as usize], &t));
    }
    v.push(nav("nav:monitor", "System Monitor", "Live processor, memory and temperature", i.get_dashboard_f()));
    v
}

fn lab_kernel_rows() -> Vec<SRow> {
    let mut v = vec![h("Processor governor")];
    let (govs, cur) = crate::lab::governors();
    if govs.is_empty() {
        v.push(off("Processor governor", "This kernel offers no choice"));
    }
    for g in &govs {
        v.push(radio(&format!("gov:{g}"), match g.as_str() { "schedutil" => "schedutil: follows the work", "ondemand" => "ondemand: speeds up under load", "performance" => "performance: always the top speed", "powersave" => "powersave: always the lowest speed", _ => g.as_str() }, *g == cur));
    }
    v.push(note("Until the next restart or speed mode change: the speed mode chooses it again"));
    v.push(h("Storage scheduler"));
    let (ios, cur) = crate::lab::io_scheds();
    for g in &ios {
        v.push(radio(&format!("io:{g}"), match g.as_str() { "none" => "none: straight to the storage (fastest on flash)", "mq-deadline" => "mq-deadline: no request waits too long", "kyber" => "kyber: keeps reads quick", "bfq" => "bfq: fair between apps", _ => g.as_str() }, *g == cur));
    }
    if ios.is_empty() {
        v.push(off("Storage scheduler", "Not offered by this kernel"));
    }
    v.push(h("RAM swap (ZRAM)"));
    v.push(nav("nav:system", "RAM swap size", "In Settings, System, Memory", "".into()));
    v.push(h("Kernel"));
    for (k, t) in crate::lab::kernel_info() {
        if !t.is_empty() {
            v.push(val("", k, &t));
        }
    }
    v.push(h("Partitions"));
    for (n, mb, m) in crate::lab::partitions() {
        if mb >= 16 || !m.is_empty() {
            v.push(val("", &n, &format!("{}{}", crate::care::gb(mb), if m.is_empty() { String::new() } else { format!(" · {m}") })));
        }
    }
    v.push(note("Read only: partitions are never changed from here"));
    v
}

fn lab_hw_rows(i: &Icons<'_>) -> Vec<SRow> {
    let mut v = vec![h("Sensors")];
    let sens = crate::lab::sensors();
    if sens.is_empty() {
        v.push(val("", "No sensors found", ""));
    }
    for (n, r) in sens {
        v.push(val("", &n, &r));
    }
    v.push(h("Display"));
    for (n, r) in crate::lab::display_info() {
        v.push(val("", &n, &r));
    }
    v.push(h("Audio"));
    let cards = crate::lab::audio_cards();
    if cards.is_empty() {
        v.push(val("", "No sound card found", ""));
    }
    for c in cards {
        v.push(val("", &c, ""));
    }
    v.push(h("USB"));
    let usb = crate::lab::usb_devices();
    if usb.is_empty() {
        v.push(val("", "Nothing plugged in", ""));
    }
    for d in usb {
        v.push(val("", &d, ""));
    }
    v.push(nav("nav:devices", "Connected devices", "Bluetooth, USB mode, screen cast", i.get_devices_f()));
    v.push(h("Network"));
    for (n, r) in crate::lab::net_info() {
        v.push(val("", &n, &r));
    }
    let ping = PING.lock().map(|p| p.clone()).unwrap_or_default();
    v.push(act("act:ping", "Test the connection", if ping.is_empty() { "Four pings to the router: delay and loss" } else { ping.as_str() }, i.get_wifi_f()));
    v
}

fn lab_sec_rows(st: &State, i: &Icons<'_>) -> Vec<SRow> {
    let mut v = vec![h("Protection status")];
    for (t, lvl, d) in crate::lab::security(lock_type(st)) {
        v.push(val("", t, &format!("{}: {d}", ["OK", "Note", "Risk"][lvl.min(2) as usize])));
    }
    let files = FILES_CHECK.lock().map(|p| p.clone()).unwrap_or_default();
    v.push(act("act:filescheck", "Check the system files", if files.is_empty() { "Compares every installed file with its package. Takes a minute" } else { files.as_str() }, i.get_shield_f()));
    v.push(nav("nav:security", "Security & privacy", "Screen lock, saved passwords", i.get_security_f()));
    v.push(nav("nav:backup", "Backup & restore", "Every file checked before it is restored", i.get_backup_f()));
    v.push(note("No account, no ads, no tracking: nothing about you leaves the tablet"));
    v
}

/// Which apps ask for the PIN. The page asks for it too: without that,
/// anyone holding the open tablet could simply turn the lock off here
fn applock_rows(ui: &AppWindow, st: &State, i: &Icons<'_>) -> Vec<SRow> {
    if lock_type(st) == 0 {
        return vec![
            note("App lock uses the PIN or pattern of the screen lock. Set one first"),
            nav("nav:lockscreen", "Lock screen", lock_label(st), i.get_lock_f()),
        ];
    }
    if !crate::guard::page_open() {
        return vec![act("act:applock", "Enter your PIN or pattern", "To choose the locked apps", i.get_lock_f())];
    }
    let mut v = vec![note("A locked app asks for the PIN or pattern, then stays open to you until the screen goes off. Its picture is not kept in the recent apps")];
    for (id, name, _, _) in catalog() {
        v.push(row(2, &format!("al:{id}"), &name, "", glyph(ui, &id), crate::guard::in_list(&id), 0.0));
    }
    v
}

/// The apps that open without the PIN while kids mode is on
fn kids_rows(ui: &AppWindow, st: &State, i: &Icons<'_>) -> Vec<SRow> {
    if lock_type(st) == 0 {
        return vec![
            note("Kids mode uses the PIN or pattern of the screen lock. Set one first"),
            nav("nav:lockscreen", "Lock screen", lock_label(st), i.get_lock_f()),
        ];
    }
    if !crate::guard::page_open() {
        return vec![
            val("", "Kids mode", if crate::guard::kids_on() { "On" } else { "Off" }),
            act("act:askpin", "Enter your PIN or pattern", "To change it", i.get_lock_f()),
        ];
    }
    let mut v = vec![
        sw("x:kids", "Kids mode", "Only the apps chosen here open. Every other one, and these settings, ask for the PIN or pattern", crate::guard::kids_on()),
        note("Control Center stays reachable. Choose the apps first, then turn it on, go home and hand the tablet over"),
        h("Apps that open"),
    ];
    for (id, name) in crate::controller::app_names() {
        // Terminal opens inside Code: allowing it would allow both
        if id != "settings" && id != "terminal" {
            v.push(row(2, &format!("kid:{id}"), &name, "", glyph(ui, &id), crate::nx::listed(st, "kids_apps", &id), 0.0));
        }
    }
    v
}

/// One app until a time: nothing else opens and nothing is said meanwhile
fn exam_rows(ui: &AppWindow, st: &State, i: &Icons<'_>) -> Vec<SRow> {
    if let Some((app, left)) = crate::guard::exam() {
        return vec![
            val("", &crate::more::app_name(&app), &format!("{} {}", crate::i18n::tr("Minutes left:"), left)),
            if crate::guard::page_open() { act("pl:examend", "End it now", "", i.get_check()) } else { act("act:askpin", "Enter your PIN or pattern", "To end it now", i.get_lock_f()) },
        ];
    }
    if lock_type(st) == 0 {
        return vec![
            note("Exam mode uses the PIN or pattern of the screen lock. Set one first"),
            nav("nav:lockscreen", "Lock screen", lock_label(st), i.get_lock_f()),
        ];
    }
    let mut v = vec![
        note("Choose the minutes, then the app. It opens and is the only one until the time is over. No notification shows. Your PIN or pattern ends it before"),
        val("opt:nx_exammin", "Minutes", &opt(st, "nx_exammin")),
        h("The app"),
    ];
    for (id, name) in crate::controller::app_names() {
        if id != "settings" && id != "terminal" {
            v.push(act(&format!("pl:exam:{id}"), &name, "", glyph(ui, &id)));
        }
    }
    v
}

/// What a guest can do, and the second PIN
fn guest_rows(ui: &AppWindow, st: &State, i: &Icons<'_>) -> Vec<SRow> {
    if lock_type(st) == 0 {
        return vec![
            note("Guests use the PIN or pattern of the screen lock. Set one first"),
            nav("nav:lockscreen", "Lock screen", lock_label(st), i.get_lock_f()),
        ];
    }
    if !crate::guard::page_open() {
        return vec![act("act:askpin", "Enter your PIN or pattern", "To change it", i.get_lock_f())];
    }
    let mut v = vec![
        sw("p:nx_guest", "Guest button on the lock screen", "Opens the tablet without the PIN, with only the apps chosen here", pb(st, "nx_guest", false)),
        note("It ends when the screen locks: what the guest opened is closed. Your notifications don't show meanwhile, and every other app asks for your PIN or pattern"),
    ];
    if lock_type(st) == 1 {
        let has = st.store.data.prefs.contains_key("lock_second");
        v.push(act("pl:secondpin", if has { "Change the second PIN" } else { "Set a second PIN" }, "Typed on the lock screen it opens the tablet as a guest, and looks like an ordinary unlock", i.get_lock_f()));
        if has {
            v.push(act("pl:nosecondpin", "Remove the second PIN", "", i.get_trash()));
        }
    }
    v.push(h("Apps that open"));
    let chosen = crate::guard::guest_apps(&st.store.data.prefs);
    for (id, name) in crate::controller::app_names() {
        if id != "settings" && id != "terminal" && id != "code" {
            v.push(row(2, &format!("pl:guest:{id}"), &name, "", glyph(ui, &id), chosen.split(',').any(|x| x == id), 0.0));
        }
    }
    v
}

fn hidden_rows(ui: &AppWindow, st: &State) -> Vec<SRow> {
    let mut v = vec![
        note("A hidden app is not on the home, in the Dock or in the App Library. To keep people out of it use App lock"),
        act("act:hiddenpage", "Open the hidden apps", "Also a gesture: choose Hidden apps in Gestures. It asks for the PIN or pattern when there is one", ui.global::<Icons>().get_visibility()),
        sw("p:nx_hidesearch", "Hide them from search too", "", pb(st, "nx_hidesearch", false)),
        h("Hidden"),
    ];
    for (id, name) in crate::controller::app_names() {
        if id != "settings" {
            v.push(row(2, &format!("hid:{id}"), &name, "", glyph(ui, &id), crate::nx::hidden(st, &id), 0.0));
        }
    }
    v
}

fn gesture_check(ui: &AppWindow, st: &State) -> String {
    let v = crate::flow::conflicts(&st.store.data.prefs, ui.global::<Sys>().get_nav_buttons() || ui.global::<Sys>().get_nav_none());
    if v.is_empty() { crate::i18n::tr("Checked: no gesture gets in the way of another") } else { v.join(". ") }
}

fn space_rows(st: &State, i: &Icons<'_>) -> Vec<SRow> {
    let mut v = vec![note("A Space keeps the Dock, hidden apps, gestures, widgets, which apps may notify, Do Not Disturb and the dark theme together. Set the tablet as you like it, save it here, then change between Spaces with a tap, a gesture or a rule")];
    let now = crate::flow::space_now(st);
    for (n, name) in crate::flow::SPACES.iter().enumerate() {
        v.push(h(name));
        if crate::flow::space_saved(st, n) {
            v.push(radio(&format!("space:{n}"), "Use this Space", now == Some(n)));
        }
        v.push(act(&format!("spsave:{n}"), "Save the tablet as it is now", "", i.get_check()));
    }
    v
}

fn rule_rows(st: &State) -> Vec<SRow> {
    let mut v = vec![note("When something happens, the tablet does the rest. A rule by the clock can be up to ten minutes late while the screen is off")];
    for n in 0..crate::flow::RULES {
        v.push(h(&format!("{} {}", crate::i18n::tr("Rule"), n + 1)));
        for (k, t) in [("when", "When"), ("if", "Only"), ("do", "Do this")] {
            let k = format!("fl_{n}_{k}");
            v.push(val(&format!("opt:{k}"), t, &opt(st, &k)));
        }
    }
    v
}

fn leave_rows(ui: &AppWindow, st: &State) -> Vec<SRow> {
    let mut v = vec![note("An app chosen here is closed about a minute after you leave it, and what it was doing stops, music too. Saves memory and battery; opening it again takes longer")];
    let n = v.len();
    for (id, name, android, _) in catalog() {
        if crate::flow::can_close(&id, android) {
            v.push(row(2, &format!("bg:{id}"), &name, "", glyph(ui, &id), crate::nx::listed(st, "bg_off", &id), 0.0));
        }
    }
    if v.len() == n {
        v.push(note("No app of this kind is installed. NOXEN's own apps have no process to close"));
    }
    v
}

fn first_wifi_rows() -> Vec<SRow> {
    let Some(list) = crate::flow::known() else { return vec![note("Reading the saved networks…")] };
    if list.is_empty() {
        return vec![note("No saved network yet")];
    }
    let mut v = vec![note("When several of your networks are in reach, the chosen one is joined first")];
    v.extend(list.iter().map(|k| radio(&format!("wfirst:{}", k.uuid), &k.name, k.first)));
    v
}

/// A list of (when, what, which)
fn done_rows(list: Vec<crate::flow::Done>, about: &str, empty: &str, i: &Icons<'_>) -> Vec<SRow> {
    if list.is_empty() {
        return vec![note(about), note(empty)];
    }
    let names = crate::controller::app_names();
    let mut v = vec![note(about)];
    for (when, what, which) in list {
        let which = names.iter().find(|(id, _)| *id == which).map(|(_, n)| n.clone()).unwrap_or(which);
        v.push(val("", &which, &format!("{}, {when}", crate::i18n::tr(what))));
    }
    v.push(act("act:donelog", "Clear the list", "", i.get_trash()));
    v
}

fn tool_rows(st: &State, i: &Icons<'_>) -> Vec<SRow> {
    let (rate, left) = crate::extra::battery_words();
    let mut v = vec![nav("nav:whatsnew", "What's new", "", i.get_star_f())];
    v.extend(crate::plus::tool_rows(st, i));
    v.extend([
        h("Battery"),
        val("", "Now", &rate),
        val("", "Time left", &left),
    ]);
    for (d, n) in crate::extra::used_days(&st.store.data.prefs) {
        v.push(val("", &format!("Used on {d}"), &n));
    }
    v.push(note("Counted while the screen is on"));
    if crate::charge::possible() {
        v.push(sw("p:nx_stop80", "Stop charging at 80%", "And again from 75%. The battery ages much more slowly", pb(st, "nx_stop80", false)));
        v.push(sw("p:nx_nightcharge", "Slow charge at night", "From 23:00 to 6:00: less heat", pb(st, "nx_nightcharge", false)));
        v.push(val("", "The charger", crate::charge::words()));
        if crate::charge::holding() {
            v.push(act("pl:fullonce", "Fill it this once", "Until you pull the cable", i.get_bolt_f()));
        }
    }
    v.push(sw("p:nx_bat80", "Tell me at 80%", "To unplug the charger: the battery ages more slowly", pb(st, "nx_bat80", false)));
    v.push(sw("p:nx_slowcharge", "Tell me when it charges slowly", "", pb(st, "nx_slowcharge", false)));
    v.push(nav("nav:appuse", "Time and battery of apps", "Today, and the temperature of the battery", i.get_timer_f()));
    v.push(sw("p:nx_hotcharge", "Tell me when it is hot while charging", "At 43 °C", pb(st, "nx_hotcharge", true)));
    v.push(h("Notifications"));
    v.push(sw("p:nx_nightquiet", "Quieter at night", "Alerts at half volume from 22:00 to 7:00. Calls and alarms stay loud", pb(st, "nx_nightquiet", false)));
    v.push(sw("p:nx_copycode", "Copy codes by themselves", "A verification code in a notification goes to the keyboard's clipboard", pb(st, "nx_copycode", false)));
    for (app, n) in crate::extra::loudest().into_iter().take(5) {
        v.push(val("", &app, &format!("{n} since the last restart")));
    }
    v.push(h("Keyboard"));
    v.push(val("opt:nx_kbdsize", "Keyboard height", &opt(st, "nx_kbdsize")));
    v.push(val("opt:nx_kbdsmall", "Small floating keyboard", &opt(st, "nx_kbdsmall")));
    v.push(sw("p:nx_kbdnum", "A row of numbers", "Always above the letters", pb(st, "nx_kbdnum", false)));
    v.push(sw("p:nx_swipe", "Write by sliding", "Slide over the letters of a word without lifting the finger. It knows the common words and those you wrote before", pb(st, "nx_swipe", true)));
    v.push(sw("p:nx_dragtext", "Drag copied text", "With two apps on screen, what you copy can be dragged into the other one", pb(st, "nx_dragtext", true)));
    v.push(sw("p:nx_kbdsplit", "Two halves", "The letters near each thumb", pb(st, "nx_kbdsplit", false)));
    v.push(note("Slide on the space bar to move the cursor. Hold the full stop in Arabic for the vowel marks"));
    v.push(h("Home screen"));
    v.push(sw("p:nx_homelock", "Lock the home screen", "Icons can't be moved by mistake", pb(st, "nx_homelock", false)));
    v.push(act("act:sortname", "Sort the icons by name", "", i.get_restart()));
    v.push(act("act:sortcolour", "Sort the icons by colour", "", i.get_palette_f()));
    v.push(act("act:homekeep", "Keep the home as it is now", "Icons, Dock and folders", i.get_check()));
    if st.store.data.prefs.contains_key("home_kept") {
        v.push(act("act:homeback", "Bring the kept home back", "", i.get_restart()));
    }
    let p = &st.store.data.prefs;
    let g = |k: &str| p.get(k).map(String::as_str).unwrap_or("");
    for (n, d) in crate::extra::unused(g("app_last"), g("app_since"), chrono::Local::now().date_naive(), &crate::controller::app_names()).into_iter().take(8) {
        v.push(val("", &n, &format!("Not opened for {d} days")));
    }
    v.push(h("Every day"));
    v.push(sw("p:nx_morning", "Good morning", "Events, lessons, tasks and prayer once, the first time you look between 6 and 11", pb(st, "nx_morning", false)));
    v.push(nav("nav:study", "Revision", "A card you know comes back later and later", i.get_edit_f()));
    v.push(nav("nav:prayer", "Prayer times", "Worked out on the tablet for the place of the Weather app", i.get_alarm_f()));
    for (k, title, _, _) in crate::lists::KINDS.into_iter().filter(|x| !matches!(x.0, "links" | "home" | "cmds")) {
        v.push(nav(&format!("nav:ls_{k}"), title, &crate::lists::summary(&st.store.data.prefs, k), i.get_edit_f()));
    }
    v.push(h("My routine"));
    for n in 0..crate::extra::STEPS {
        let k = format!("rt_{n}");
        v.push(val(&format!("opt:{k}"), &format!("Step {}", n + 1), &opt(st, &k)));
    }
    v.push(act("act:rulesout", "Rules and routine to a file", "Documents, NOXEN Rules.txt: to share or to keep", i.get_doc_f()));
    v.push(act("act:rulesin", "Rules and routine from that file", "They take the place of yours", i.get_doc_f()));
    v.push(act("act:routine", "Run it now", "Also a gesture, a tile or a rule: Run my routine", i.get_bolt_f()));
    v.push(h("Sound"));
    v.push(val("opt:nx_tone", "Tone of music and video", &opt(st, "nx_tone")));
    v.push(note("From the next song or video, in the players of NOXEN"));
    v.push(val("opt:nx_maxvol", "Loudest media volume", &opt(st, "nx_maxvol")));
    let on = crate::extra::music_left();
    for m in [15u64, 30, 60] {
        v.push(act(&format!("mus:{m}"), &format!("Stop the music in {m} minutes"), "", i.get_timer_f()));
    }
    if let Some(m) = on {
        v.push(act("mus:0", "Cancel the timer", &format!("{m} min left"), i.get_timer_f()));
    }
    v.push(h("Speed and network"));
    v.push(nav("nav:opens", "How fast apps open", "The slowest first", i.get_bolt_f()));
    v.push(act("act:netspeed", "Test the internet speed", "Downloads 10 MB from Cloudflare", i.get_wifi_f()));
    v.push(h("Passwords"));
    v.push(act("act:newpass", "Make a strong password", "16 characters, straight to the clipboard, kept nowhere else", i.get_lock_f()));
    v.push(nav("nav:codes", "Two-step codes", "The six digits that sites ask for", i.get_lock_f()));
    v.push(h("Storage"));
    v.push(val("", "Health of the storage", &crate::more::storage_health()));
    v.push(val("", "Full in", &crate::more::space_words(&st.store.data.prefs)));
    v.push(act("act:sysfiles", "Check the system's files", "Compares them with what the packages brought. Changes nothing", i.get_search()));
    v.push(act("act:cardspeed", "Test the speed of the SD card", "Writes 32 MB on it and removes them", i.get_bolt_f()));
    v.push(h("Files"));
    v.push(act("act:copies", "Find copies of the same file", "Files of 100 KB or more, read whole. Nothing is deleted", i.get_search()));
    v.push(act("act:bigfiles", "Find the biggest files", "", i.get_search()));
    v.push(act("act:folders", "How big each folder is", "", i.get_folder_f()));
    v.push(act("act:alike", "Find pictures that look the same", "The newest 400. It can take three minutes. Nothing is deleted", i.get_picture_f()));
    v.push(act("lsadd:inside", "Search inside files", "Text, Office and PDF files, up to a minute", i.get_search()));
    v.push(act("act:sortdl", "Tidy Downloads", "Pictures, videos, music and documents go to their own folders", i.get_download()));
    if let Some((kind, list)) = crate::extra::found() {
        v.push(h(match kind.as_str() { "copies" => "Copies", "folders" => "Folders", "alike" => "They look the same", "inside" => "Files with these words", "sortdl" => "Where they went", "sysfiles" => "System files that changed", "near" => "On this network", "cmd" => "What it answered", _ => "The biggest" }));
        if list.is_empty() {
            v.push(note("Nothing found"));
        }
        v.extend(list.iter().map(|(a, b)| val("", a, b)));
    }
    v
}

fn list_page(st: &State, kind: &str, i: &Icons<'_>) -> (String, Vec<SRow>) {
    let Some((k, title, _, tap)) = crate::lists::KINDS.iter().find(|x| x.0 == kind) else { return ("NOXEN Tools".into(), Vec::new()) };
    let mut v = vec![act(&format!("lsadd:{k}"), "Add", "", i.get_edit_f())];
    let list = crate::lists::read(&st.store.data.prefs, k);
    if !list.is_empty() {
        v.push(note(tap));
    }
    let today = chrono::Local::now().date_naive();
    for (n, line) in list.iter().enumerate() {
        let (a, b) = crate::lists::show(k, line, today);
        v.push(act(&format!("lsdel:{k}:{n}"), &a, &b, i.get_check()));
    }
    (title.to_string(), v)
}

/// One of the searches of NOXEN Tools, off the interface's thread; what it
/// finds shows at the end of the page
fn look_for(kind: &str, words: String) {
    if busy_now() {
        return;
    }
    let kind = kind.to_string();
    busy_then(&format!("act:{kind}"), move || {
        let v = match kind.as_str() {
            "copies" => crate::extra::find_copies(),
            "folders" => crate::extra::folder_sizes(),
            "alike" => crate::extra::find_alike(),
            "sortdl" => crate::extra::sort_downloads(),
            "inside" => crate::extra::search_inside(&words),
            "sysfiles" => crate::more::system_files(),
            _ => crate::extra::find_big(),
        };
        let n = v.len();
        let _ = slint::invoke_from_event_loop(move || {
            if kind == "sortdl" {
                crate::ctl_files::reload();
            }
            crate::extra::set_found(&kind, v);
            if let Some(ui) = crate::controller::ui_handle() {
                refresh(&ui);
            }
        });
        Some(format!("{n} {}", crate::i18n::tr("found")))
    });
}

fn use_rows(st: &State) -> Vec<SRow> {
    let mut v = vec![
        sw("p:nx_hungry", "Tell me when an app uses a lot", "More than a quarter of the battery an hour", pb(st, "nx_hungry", false)),
        note("Today, while the app is in front. A limit of time is on the page of each app: Settings, Apps"),
    ];
    let names = crate::controller::app_names();
    for (id, u) in crate::more::used() {
        let name = names.iter().find(|(a, _)| *a == id).map(|(_, n)| n.clone()).unwrap_or(id);
        v.push(val("", &name, &format!("{}, {}% of battery", crate::more::minutes(u.secs), u.pct)));
    }
    let heat = crate::more::heat();
    if !heat.is_empty() {
        v.push(h("Battery temperature, the hottest of each hour"));
        v.extend(heat.iter().map(|(h, t)| val("", h, &format!("{t:.0} °C"))));
    }
    v
}

fn study_rows(st: &State, i: &Icons<'_>) -> Vec<SRow> {
    let p = &st.store.data.prefs;
    let mut v = Vec::new();
    match crate::more::card_now(p) {
        Some((q, a, n)) => {
            v.push(h(&format!("{n} {}", crate::i18n::tr("to revise today"))));
            v.push(val("", &q, a.as_deref().unwrap_or("")));
            if a.is_some() {
                v.push(act("card:yes", "I knew it", "It comes back later", i.get_check()));
                v.push(act("card:no", "Not yet", "It comes back tomorrow", i.get_restart()));
            } else {
                v.push(act("card:show", "Show the answer", "", i.get_search()));
            }
        }
        None => v.push(note("Nothing to revise today")),
    }
    v.push(nav("nav:ls_cards", "The cards", &crate::lists::summary(p, "cards"), i.get_edit_f()));
    v
}

fn code_rows(i: &Icons<'_>) -> Vec<SRow> {
    let mut v = vec![
        act("lsadd:codes", "Add an account", "The site shows a secret of letters: Name = SECRET", i.get_edit_f()),
        note("Kept encrypted, worked out without internet. Keep the site's recovery codes too: they are the way back in if this tablet is lost"),
    ];
    let list = crate::more::accounts();
    if !list.is_empty() {
        v.push(h("Tap one to copy its code"));
    }
    v.extend(list.iter().map(|n| act(&format!("code:{n}"), n, "", i.get_lock_f())));
    if !list.is_empty() {
        v.push(h("Remove"));
        let armed = CODE_ARMED.with(|c| c.borrow().clone());
        v.extend(list.iter().map(|n| danger(&format!("codedel:{n}"), n, if armed == *n { "Tap again: its secret can't be brought back" } else { "" })));
    }
    v
}

fn open_rows() -> Vec<SRow> {
    let mut v = vec![note("From the tap until the interface answers again, since the last restart. Mobile and Linux apps draw their window later than this")];
    let names = crate::controller::app_names();
    for (id, o) in crate::extra::opens() {
        let name = names.iter().find(|(a, _)| *a == id).map(|(_, n)| n.clone()).unwrap_or(id);
        v.push(val("", &name, &format!("{} ms, at worst {} ms, opened {} times", o.mean(), o.worst, o.times)));
    }
    v
}

fn prayer_rows(st: &State) -> Vec<SRow> {
    let mut v = vec![sw("p:nx_prayer", "Tell me when it begins", "Only while the screen is on: the tablet sleeps with it off", pb(st, "nx_prayer", false))];
    match crate::extra::prayers_today() {
        Some(t) => v.extend(crate::extra::PRAYERS.iter().zip(t).map(|(n, m)| val("", n, &crate::extra::hm(m)))),
        None => v.push(note("Choose your city in the Weather app first")),
    }
    v.push(note("The Egyptian way of counting. It can be a minute or two from the mosque near you"));
    v
}

fn trash_rows(st: &State, i: &Icons<'_>) -> Vec<SRow> {
    let mut v = vec![
        sw("p:trash", "Keep deleted files for 30 days", "Off: Files deletes for good at once", pb(st, "trash", true)),
        note("They still take space until they go. What is on an SD card is always deleted for good"),
    ];
    let list = crate::trash::list();
    if list.is_empty() {
        v.push(note("Nothing here"));
        return v;
    }
    let armed = TRASH_ARMED.with(|t| t.get());
    v.push(danger("act:trashempty", "Empty it now", if armed { "Tap again: they can't come back" } else { "Frees the space" }));
    v.push(h("Tap one to put it back"));
    for (id, d, left) in list.into_iter().take(100) {
        let place = d.from.rsplit('/').next().unwrap_or("").to_string();
        v.push(act(&format!("tr:{id}"), &d.name, &format!("{place}, {left} {}", crate::i18n::tr("days left")), i.get_restart()));
    }
    v
}

#[cfg(feature = "native")]
fn private_rows(st: &State, i: &Icons<'_>) -> Vec<SRow> {
    let locked = lock_type(st) != 0;
    if locked && !crate::guard::page_open() {
        return vec![act("act:askpin", "Enter your PIN or pattern", "To see the private files", i.get_lock_f())];
    }
    let mut v = Vec::new();
    if !locked {
        v.push(note("Set a PIN or pattern first: private files open with it"));
        v.push(nav("nav:lockscreen", "Lock screen", lock_label(st), i.get_lock_f()));
    }
    v.push(note("In Files, hold a file and choose Private: it is encrypted and leaves the folders. 48 MB at most each. If the PIN is forgotten nobody can open them. NOXEN backups do not hold them, and a small preview made earlier can stay until you clear the previews in Studio"));
    let list = crate::private::list();
    if list.is_empty() {
        v.push(note("No private files"));
        return v;
    }
    v.push(h("Tap a file to put it back in its folder"));
    for (file, d) in list {
        v.push(act(&format!("pf:{file}"), &d.name, &format!("{}, {}", crate::files::human_size(d.size), d.day), i.get_lock_f()));
    }
    v
}

#[cfg(not(feature = "native"))]
fn private_rows(_st: &State, _i: &Icons<'_>) -> Vec<SRow> {
    vec![note("No private files")]
}

fn signal_rows() -> Vec<SRow> {
    let Some((now, low, high)) = crate::nx::signal_range() else {
        return vec![note("No reading yet. While Wi-Fi is connected and the screen is on, one is taken every half minute")];
    };
    let mut v = vec![
        val("", "Now", &format!("{now} dBm, {}", crate::i18n::tr(crate::nx::signal_word(now)))),
        val("", "Weakest to strongest", &format!("{low} to {high} dBm")),
        note("Closer to 0 is stronger. Walk around with this page open to find the best place"),
        h("Last hour"),
    ];
    for (t, d) in crate::nx::signals() {
        v.push(val("", &t, &format!("{d} dBm, {}", crate::i18n::tr(crate::nx::signal_word(d)))));
    }
    v
}

fn lab_dev_rows(i: &Icons<'_>) -> Vec<SRow> {
    let mut v = vec![h("Biggest processes")];
    for (n, pid, mb) in crate::lab::processes(12) {
        v.push(val("", &n, &format!("{mb} MB · pid {pid}")));
    }
    v.push(h("Services running"));
    let sv = crate::lab::services();
    v.push(val("", &format!("{} services", sv.len()), &sv.join(", ")));
    v.push(h("Crashes"));
    let (n, last) = crate::lab::crashes();
    v.push(val("", "Interface crashes in the log", &if n == 0 { "None".to_string() } else { format!("{n}. Last: {last}") }));
    v.push(h("System properties"));
    for (k, t) in crate::lab::properties() {
        v.push(val("", k, &t));
    }
    v.push(h("Recent log"));
    for l in crate::lab::log_tail(15) {
        v.push(note(&l));
    }
    v.push(act("act:report", "Save a diagnostic report", "Checks and the last log lines, private details taken out", i.get_doc_f()));
    v.push(nav("nav:developer", "Developer options", "", i.get_code_f()));
    v
}

fn health_rows(i: &Icons<'_>) -> Vec<SRow> {
    let mut v = vec![h("Checks")];
    for c in crate::care::checks() {
        let tag = ["OK", "Check", "Problem"][c.level as usize];
        v.push(val("", c.title, &format!("{}: {}", crate::i18n::tr(tag), c.detail)));
    }
    v.push(note("Only reads: nothing is changed or repaired by itself"));
    v.push(h("Safe mode"));
    let now = crate::care::safe_mode();
    v.push(sw(
        "x:safemode",
        "Start in Safe mode",
        if crate::care::safe_auto() { "On now by itself: the interface restarted 3 times in 3 minutes" } else if now { "On now: whole-screen drawing and the lightest effects" } else { "Whole-screen drawing and the lightest effects, for when something goes wrong. Your data stays as it is" },
        crate::care::safe_next(),
    ));
    v.push(act("act:restartshell", "Restart the interface", "Open apps close. Takes a few seconds", i.get_restart()));
    v.push(h("Report"));
    v.push(nav("nav:blackbox", "Black box", "The last minute before a freeze or a sudden restart", i.get_history_f()));
    v.push(act("act:report", "Save a diagnostic report", "A text file with the checks and the last log lines, addresses and network names taken out. Saved in Documents, NOXEN Backups; nothing is sent", i.get_doc_f()));
    v
}

fn backup_rows(i: &Icons<'_>) -> Vec<SRow> {
    let mut v = vec![
        act("act:backup", "Back up now", "Settings, home screen, notes, calendar, alarms, contacts and saved passwords (still encrypted)", i.get_backup_f()),
        note("Saved in Documents, NOXEN Backups. Copy it to a computer or SD card to keep it safe"),
        h("Restore"),
    ];
    let list = crate::care::backups();
    if list.is_empty() {
        v.push(val("", "No backups yet", ""));
    }
    let armed = RESTORE_ARMED.with(|r| *r.borrow());
    for (n, (p, kb)) in list.iter().take(12).enumerate() {
        let name = p.file_name().map(|f| f.to_string_lossy().trim_end_matches(".tar.gz").to_string()).unwrap_or_default();
        let sub = if armed == Some(n) { "Tap again: every file is checked first, your data now is backed up, then the interface restarts".to_string() } else { format!("{kb} KB") };
        v.push(act(&format!("rst:{n}"), &name, &sub, i.get_history_f()));
    }
    v.extend(crate::plus::backup_rows(i));
    v
}

fn focus_rows(i: &Icons<'_>, focus_home: bool) -> Vec<SRow> {
    let left = FOCUS.with(|f| f.borrow().as_ref().map(|(end, _, _)| end.saturating_duration_since(std::time::Instant::now())));
    match left {
        Some(d) => vec![
            val("", "Focus session on", &format!("{} min left. Alerts are silent (Do Not Disturb)", d.as_secs().div_ceil(60))),
            act("act:focusstop", "End now", "", i.get_stop_f()),
        ],
        None => vec![
            note("Turns Do Not Disturb on for a while, then back off by itself. Alarms still ring"),
            val("", "Today", &format!("{} {}", crate::nx::focus_today(), crate::i18n::tr("minutes"))),
            sw("p:nx_focushome", "A quiet home screen", "During a session only the Dock is left on the home", focus_home),
            act("focus:15", "15 minutes", "", i.get_timer_f()),
            act("focus:25", "25 minutes", "", i.get_timer_f()),
            act("focus:50", "50 minutes", "", i.get_timer_f()),
            act("focus:90", "90 minutes", "", i.get_timer_f()),
            act("focus:120", "2 hours", "", i.get_timer_f()),
        ],
    }
}

/// The Monitor page refreshes itself every 2 s while it is on screen
fn monitor_timer(on: bool) {
    if !on {
        MON_TIMER.with(|t| t.borrow_mut().take());
        return;
    }
    if MON_TIMER.with(|t| t.borrow().is_some()) {
        return;
    }
    let tm = slint::Timer::default();
    tm.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(2), || {
        let Some(ui) = crate::controller::ui_handle() else { return };
        let sh = ui.global::<crate::Shell>();
        let top = STACK.with(|s| s.borrow().last().cloned());
        #[cfg(feature = "native")]
        let off = crate::ctl_wl::standby();
        #[cfg(not(feature = "native"))]
        let off = false;
        if off || !sh.get_app_open() || sh.get_app_id().as_str() != "settings" || top.as_deref() != Some("monitor") {
            // closed, another page or the screen off: no more readings
            slint::Timer::single_shot(std::time::Duration::ZERO, || monitor_timer(false));
            return;
        }
        refresh(&ui);
    });
    MON_TIMER.with(|t| *t.borrow_mut() = Some(tm));
}

fn focus_start(min: u64) {
    let Some(ui) = crate::controller::ui_handle() else { return };
    let dnd = shared().map(|st| st.borrow().toggle_on("dnd")).unwrap_or(false);
    // Do Not Disturb on, unless it already was (then it stays on after)
    if !dnd {
        ui.global::<Sys>().invoke_toggle("dnd".into());
    }
    let tm = slint::Timer::default();
    tm.start(slint::TimerMode::SingleShot, std::time::Duration::from_secs(min * 60), move || {
        crate::nx::focus_done(min);
        focus_end(true);
    });
    FOCUS.with(|f| *f.borrow_mut() = Some((std::time::Instant::now() + std::time::Duration::from_secs(min * 60), !dnd, tm)));
    crate::nx::focus(&ui, true);
    toast(&ui, &format!("{} {min} {}", crate::i18n::tr("Focus for"), crate::i18n::tr("minutes")));
    refresh(&ui);
}

fn focus_end(done: bool) {
    let Some((_, ours, _)) = FOCUS.with(|f| f.borrow_mut().take()) else { return };
    let Some(ui) = crate::controller::ui_handle() else { return };
    let dnd = shared().map(|st| st.borrow().toggle_on("dnd")).unwrap_or(false);
    if ours && dnd {
        ui.global::<Sys>().invoke_toggle("dnd".into());
    }
    crate::nx::focus(&ui, false);
    toast(&ui, if done { "Focus session done" } else { "Focus session ended" });
    refresh(&ui);
}

fn bt_job(ui: &AppWindow, job: impl FnOnce() -> Option<String> + Send + 'static) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let msg = job();
        let devs = sys::bt_devices();
        let _ = slint::invoke_from_event_loop(move || {
            BT.with(|b| *b.borrow_mut() = devs);
            let Some(ui) = weak.upgrade() else { return };
            // a pairing or connection ends with its message; the list
            // refreshes of a scan don't stop its wheel
            if let Some(m) = msg {
                BT_BUSY.with(|b| *b.borrow_mut() = None);
                if ui.global::<Settings>().get_busy_key().starts_with("bt:") {
                    ui.global::<Settings>().set_busy_key("".into());
                }
                toast(&ui, &m);
            }
            refresh(&ui);
        });
    });
}

fn bt_tap(ui: &AppWindow, mac: &str) {
    if BT_BUSY.with(|b| b.borrow().is_some()) {
        return;
    }
    let Some(d) = BT.with(|b| b.borrow().iter().find(|d| d.mac == mac).cloned()) else { return };
    let mac = mac.to_string();
    if BT_FORGET.with(|f| f.get()) && d.paired {
        BT_FORGET.with(|f| f.set(false));
        let name = d.name.clone();
        bt_job(ui, move || {
            sys::bt_forget(&mac);
            Some(format!("{name} forgotten"))
        });
        return;
    }
    BT_BUSY.with(|b| *b.borrow_mut() = Some(mac.clone()));
    ui.global::<Settings>().set_busy_key(format!("bt:{mac}").into());
    refresh(ui);
    let name = d.name.clone();
    bt_job(ui, move || {
        if d.connected {
            sys::bt_disconnect(&mac);
            Some(format!("{name} disconnected"))
        } else {
            let r = if d.paired { sys::bt_connect(&mac) } else { sys::bt_pair(&mac) };
            Some(match r {
                Ok(()) => format!("Connected to {name}"),
                Err(e) => e,
            })
        }
    });
}

/// Pagine disegnate a mano nello .slint
const CUSTOM: [&str; 10] = ["wifi", "sound", "battery", "storage", "android", "update", "appinfo", "style", "display", "keyboard"];

fn row(kind: i32, key: &str, title: &str, sub: &str, glyph: SharedString, on: bool, value: f32) -> SRow {
    SRow { kind, key: key.into(), title: crate::i18n::tr(title).into(), subtitle: crate::i18n::tr(sub).into(), glyph, on, value }
}
pub(crate) fn h(t: &str) -> SRow {
    row(0, "", t, "", "".into(), false, 0.0)
}
pub(crate) fn nav(k: &str, t: &str, sub: &str, g: SharedString) -> SRow {
    row(1, k, t, sub, g, false, 0.0)
}
pub(crate) fn sw(k: &str, t: &str, sub: &str, on: bool) -> SRow {
    row(2, k, t, sub, "".into(), on, 0.0)
}
/// CPU top speeds (kHz, label) for the Settings slider; read at boot from /var/lib/noxen/perf
const CPU_STEPS: [(u32, &str); 4] = [(787200, "787 MHz"), (998400, "998 MHz"), (1094400, "1.09 GHz"), (1190400, "1.19 GHz")];

fn khz_list(f: &str) -> Vec<u32> {
    std::fs::read_to_string(format!("/sys/devices/system/cpu/cpu0/cpufreq/{f}")).unwrap_or_default().split_whitespace().filter_map(|v| v.parse().ok()).collect()
}

/// Overclock offered: the device tree has turbo steps and boost can be set
fn oc_available() -> bool {
    std::path::Path::new("/sys/devices/system/cpu/cpufreq/boost").exists() && !khz_list("scaling_boost_frequencies").is_empty()
}

fn oc_on(st: &State) -> bool {
    pb(st, "overclock", false)
}

/// CPU top speeds on the slider, read from the processor of this phone
/// (every SoC its own list); the turbo steps join when overclock is on
fn cpu_steps(st: &State) -> Vec<u32> {
    let mut v: Vec<u32> = khz_list("scaling_available_frequencies").into_iter().filter(|k| *k >= 600000).collect();
    if v.is_empty() {
        v = CPU_STEPS.iter().map(|(k, _)| *k).collect();
    }
    if oc_on(st) {
        v.extend(khz_list("scaling_boost_frequencies"));
    }
    v.sort();
    v.dedup();
    v
}

fn khz_label(k: u32) -> String {
    if k >= 1_000_000 { format!("{:.2} GHz", k as f32 / 1_000_000.0) } else { format!("{} MHz", k / 1000) }
}

/// Refresh rate of the screen (Hz): the current display mode, 60 off the phone
fn panel_hz() -> u32 {
    #[cfg(feature = "device")]
    return i_slint_backend_linuxkms::panel_refresh_hz();
    #[cfg(not(feature = "device"))]
    60
}

/// Frame rates offered in Settings > Display: 0 (Dynamic) first, then 30,
/// 60, 90 and 120 up to what the panel does (and the panel's own rate)
fn fps_options() -> Vec<u32> {
    let panel = panel_hz();
    let mut v: Vec<u32> = [30, 60, 90, 120].into_iter().filter(|f| *f <= panel && !(*f == 60 && panel < 70 && panel > 60)).collect();
    if panel > 30 && !v.contains(&panel) {
        v.push(panel);
    }
    v.insert(0, 0);
    v
}

/// The saved frame rate (0 = Dynamic), never above the panel. Default: the
/// panel's own rate; Dynamic is opt-in until it is measured on the phones
fn fps_pref(st: &State) -> u32 {
    let f = st.store.data.prefs.get("frame_rate").and_then(|v| v.parse::<u32>().ok()).unwrap_or(panel_hz());
    // the faster screen counts as its 60
    if f == 60 && (61..70).contains(&panel_hz()) {
        return panel_hz();
    }
    if f == 0 { 0 } else { f.min(panel_hz()).max(30) }
}

/// The faster screen: a shorter pause between the lines, the same clocks. It
/// is tried for 15 seconds and goes back by itself; a second touch keeps it
const FASTER: u32 = 64;
thread_local! { static TRYING: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }

fn faster_screen(_hz: u32) {
    #[cfg(feature = "device")]
    i_slint_backend_linuxkms::set_faster_screen(_hz);
}

fn faster_word(st: &State) -> &'static str {
    if TRYING.with(|t| t.get()) % 2 == 1 {
        "Looks right? Touch again to keep it. It goes back by itself in 15 seconds"
    } else if pb(st, "nx_hz", false) {
        "On: 64 refreshes a second. Touch for the usual 60"
    } else {
        "Tries 64 refreshes a second for 15 seconds. The most this panel can take"
    }
}

fn faster_touch(ui: &AppWindow) {
    let Some(st) = shared() else { return };
    let trying = TRYING.with(|t| t.get()) % 2 == 1;
    let on = pb(&st.borrow(), "nx_hz", false);
    let turn = TRYING.with(|t| {
        t.set(t.get() + 1);
        t.get()
    });
    if trying || on {
        // kept, or back to usual: an even turn, nothing is being tried
        if turn % 2 == 1 {
            TRYING.with(|t| t.set(turn + 1));
        }
        crate::controller::remember("nx_hz", if trying { "1" } else { "0" }.into());
        faster_screen(if trying { FASTER } else { 0 });
    } else {
        faster_screen(FASTER);
        slint::Timer::single_shot(std::time::Duration::from_secs(15), move || {
            if TRYING.with(|t| t.get()) == turn {
                TRYING.with(|t| t.set(turn + 1));
                faster_screen(0);
                faster_shown();
            }
        });
    }
    let _ = ui;
    faster_shown();
}

/// The rate and the row, once the screen runs with it
fn faster_shown() {
    if let Some(ui) = crate::controller::ui_handle() {
        refresh(&ui);
    }
    slint::Timer::single_shot(std::time::Duration::from_millis(900), || {
        let (Some(ui), Some(st)) = (crate::controller::ui_handle(), shared()) else { return };
        if let Ok(s) = st.try_borrow() {
            apply_frame_rate(&ui, &s);
        };
    });
}

/// Frame rate rows on the Display page, and the cap in the renderer
pub fn apply_frame_rate(ui: &AppWindow, st: &State) {
    if TRYING.with(|t| t.get()) == 0 && pb(st, "nx_hz", false) {
        faster_screen(FASTER);
    }
    let panel = panel_hz();
    let opts = fps_options();
    let cur = fps_pref(st);
    let labels: Vec<SharedString> = opts.iter().map(|f| if *f == 0 {
        format!("Dynamic ({} to {} fps)", 30.min(panel), panel).into()
    } else {
        format!("{f} fps").into()
    }).collect();
    let g = ui.global::<Settings>();
    g.set_fps_choices(model(labels));
    g.set_fps_cur(opts.iter().position(|f| *f == cur).unwrap_or(0) as i32);
    #[cfg(feature = "device")]
    i_slint_backend_linuxkms::set_frame_rate(cur);
}

/// The graphics clock at its top step now (MHz), from devfreq or kgsl
fn gpu_max_label() -> String {
    let rd = |p: &str| std::fs::read_to_string(p).ok().and_then(|v| v.trim().parse::<u64>().ok());
    let mut hz = None;
    if let Ok(dir) = std::fs::read_dir("/sys/class/devfreq") {
        for d in dir.flatten() {
            let p = d.path();
            let name = std::fs::read_to_string(p.join("name")).unwrap_or_default();
            let tag = format!("{name}{}", p.display()).to_lowercase();
            if tag.contains("gpu") || tag.contains("kgsl") || tag.contains("adreno") {
                hz = rd(&p.join("max_freq").to_string_lossy());
                break;
            }
        }
    }
    if hz.is_none() {
        hz = rd("/sys/class/kgsl/kgsl-3d0/max_gpuclk");
    }
    match hz {
        Some(h) if h > 0 => format!("graphics top now {} MHz", h / 1_000_000),
        _ => "graphics top speed not reported".into(),
    }
}

/// The processor's sleep states deeper than the plain wait (state0): their
/// names, empty when the kernel of this phone has none
fn idle_states() -> Vec<String> {
    let mut v: Vec<(String, String)> = std::fs::read_dir("/sys/devices/system/cpu/cpu0/cpuidle").map(|it| it.flatten()
        .filter_map(|d| {
            let n = d.file_name().to_string_lossy().to_string();
            (n.starts_with("state") && n != "state0").then(|| (n, std::fs::read_to_string(d.path().join("name")).unwrap_or_default().trim().to_string()))
        }).collect()).unwrap_or_default();
    v.sort();
    v.into_iter().map(|(_, name)| name).filter(|n| !n.is_empty()).take(4).collect()
}

/// The chosen top speed (kHz): the saved one, else the top normal step
fn cpu_khz(st: &State, steps: &[u32]) -> u32 {
    let saved = st.store.data.prefs.get("cpu_khz").and_then(|v| v.parse::<u32>().ok())
        .or_else(|| st.store.data.prefs.get("cpu").and_then(|v| v.parse::<usize>().ok()).map(|i| CPU_STEPS[i.min(3)].0));
    let normal_top = khz_list("scaling_available_frequencies").into_iter().max().unwrap_or(1190400);
    let want = saved.unwrap_or(normal_top);
    *steps.iter().min_by_key(|k| (**k as i64 - want as i64).abs()).unwrap_or(&want)
}

pub(crate) fn val(k: &str, t: &str, sub: &str) -> SRow {
    row(3, k, t, sub, "".into(), false, 0.0)
}
/// RAM swap sizes on the slider, in MB: off, then a quarter, half, three
/// quarters and all of this device's memory (rounded up to a whole GB, so
/// a small memory keeps 256, 512, 768 MB and 1 GB; a big one gets
/// 1.5, 3, 4.5 and 6 GB). All compressed in memory. No swap file any more:
/// on the microSD it made the phone stall for minutes
fn zram_steps() -> [u32; 5] {
    static BASE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let base = *BASE.get_or_init(|| {
        let mb = std::fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|t| t.lines().find(|l| l.starts_with("MemTotal:")).and_then(|l| l.split_whitespace().nth(1).and_then(|k| k.parse::<u32>().ok())))
            .map(|kb| kb / 1024)
            .unwrap_or(1024);
        (mb.div_ceil(1024) * 1024).clamp(1024, 8192)
    });
    [0, base / 4, base / 2, base * 3 / 4, base]
}

fn mb_label(mb: u32) -> String {
    match mb {
        0 => "Off".into(),
        m if m < 1024 => format!("{m} MB"),
        m if m % 1024 == 0 => format!("{} GB", m / 1024),
        m => format!("{:.1} GB", m as f32 / 1024.0),
    }
}

/// The swap size a device starts with: half its memory, 1 GB at least, 4 GB
/// at most (the same sum as the service does at boot)
fn zram_default_mb() -> u32 {
    let base = zram_steps()[4];
    (base / 2).clamp(1024, 4096)
}

fn zram_step(st: &State) -> usize {
    let steps = zram_steps();
    // chosen on the slider: kept as its label ("1 GB"; 2 to 4 GB from 0.6.26,
    // with the swap file, are the top step now)
    if let Some(cur) = st.store.data.prefs.get("zram") {
        return steps.iter().position(|m| mb_label(*m) == *cur).unwrap_or(if cur == "Off" { 0 } else { 4 });
    }
    // never touched: what the system uses
    let mb = std::fs::read_to_string("/var/lib/noxen/zram").ok().and_then(|t| t.trim().parse::<u32>().ok()).unwrap_or_else(zram_default_mb);
    (0..5).min_by_key(|&i| (steps[i] as i64 - mb as i64).abs()).unwrap_or(4)
}
thread_local! { static ZRAM_GEN: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }

fn sl(k: &str, t: &str, v: f32) -> SRow {
    row(4, k, t, "", "".into(), false, v)
}
fn radio(k: &str, t: &str, on: bool) -> SRow {
    row(5, k, t, "", "".into(), on, 0.0)
}
pub(crate) fn act(k: &str, t: &str, sub: &str, g: SharedString) -> SRow {
    row(6, k, t, sub, g, false, 0.0)
}
pub(crate) fn danger(k: &str, t: &str, sub: &str) -> SRow {
    row(7, k, t, sub, "".into(), false, 0.0)
}
/// A feature this device can't do yet: shown, switched off, the reason under it
fn off(t: &str, reason: &str) -> SRow {
    row(9, "", t, reason, "".into(), false, 0.0)
}
/// Settings > About, the credits: what NOXEN OS is built with. Only what is
/// really in it, each with the job it does here
fn credit_pairs() -> Vec<crate::Credit> {
    // the four it could not be without; everything else is in the notices
    const MADE: [(&str, &str); 4] = [("Linux", "Kernel"), ("postmarketOS", "System base"), ("Mesa Panfrost", "Graphics driver"), ("Slint", "Interface toolkit")];
    let one = |i: usize| MADE.get(i).map(|(n, d)| (n.to_string(), crate::i18n::tr(d))).unwrap_or_default();
    (0..MADE.len())
        .step_by(2)
        .map(|i| {
            let ((a, ad), (b, bd)) = (one(i), one(i + 1));
            crate::Credit { a: a.into(), a_does: ad.into(), b: b.into(), b_does: bd.into() }
        })
        .collect()
}
/// The NOTICE file: the licence wants it kept with the program. What it says
/// of the recovery stays with the recovery, a program of its own. Its lines are
/// joined to whole paragraphs, the page breaks them where it needs to
fn notice() -> String {
    include_str!("../../../NOTICE").replace("\r\n", "\n").split("\n\n").filter(|p| !p.starts_with("NOXEN Recovery")).map(|p| p.split_whitespace().collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n\n")
}
thread_local! {
    /// Settings > About: the names and notices shown (a button opens them)
    static TEAM_OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn note(t: &str) -> SRow {
    row(8, "", t, "", "".into(), false, 0.0)
}

/// Valori a scelta: la riga mostra il valore e un tocco passa al successivo
// (no lists without a row: Performance, USB mode, Private DNS, animation
// scale and the old screen timeout list did nothing and are gone)
const OPTIONS: [(&str, &[&str]); 49] = [
    ("nx_icons", &["Glass", "Colourful", "Tinted", "Dark"]),
    ("nx_iconshape", &["Squircle", "Circle", "Rounded", "Square", "Leaf"]),
    ("nx_cards", &["Normal", "Sharper", "Rounder"]),
    ("nx_widgetlook", &["Their own colours", "Glass", "Solid", "Clear"]),
    ("nx_docklook", &["Glass", "Solid", "None"]),
    ("nx_glasstint", &["None", "Accent colour"]),
    ("nx_until", &crate::plus::UNTIL),
    ("cast_look", &["Sharp, 1080p", "Quick, 720p"]),
    ("nx_kbdsize", &["Normal", "Low", "Tall", "Very tall"]),
    ("nx_kbdsmall", &["Off", "On the right", "On the left"]),
    ("nx_tone", &["As it is", "More bass", "Clearer voices", "More treble"]),
    ("nx_maxvol", &["100%", "85%", "70%", "60%", "50%"]),
    ("nx_haptic", &["Normal", "Light", "Strong"]),
    ("nightcolor", &crate::night::TINTS),
    ("nx_standby", &["1 minute", "5 minutes", "15 minutes", "30 minutes"]),
    ("nx_docksize", &["Normal", "Small", "Large"]),
    ("nx_heat", &["Normal", "Earlier"]),
    ("nx_winanim", &["Grow", "Slide up", "Fade", "None"]),
    ("nx_pointer", &["Normal", "Large", "Very large"]),
    ("nx_hold", &["Normal", "Short", "Long"]),
    ("volkeys", &["Volume", "Brightness", "Songs"]),
    ("nx_glasslevel", &["Normal", "Clear", "Dense"]),
    ("nx_pace", &["Normal", "Very fast", "Fast", "Slow", "Very slow"]),
    ("nx_openanim", &["Smooth", "Quick", "Long and soft", "At once"]),
    ("nx_clockpos", &["Left", "Right"]),
    ("nx_batstyle", &["Bar", "Number inside", "Number only"]),
    ("quietsched", &crate::night::SCHEDULES),
    ("saversched", &crate::night::SCHEDULES),
    ("android_idle", &["Memory is short", "15 minutes", "2 minutes", "5 minutes", "30 minutes"]),
    ("nx_corners", &["Off", "Small", "Medium", "Large"]),
    ("nx_font", &["Inter", "Google Sans", "Google Sans Rounded", "Droid Sans", "Droid Serif"]),
    ("nx_clockfont", &["Inter", "Rounded", "Google Sans", "Serif", "Mono", "Droid Sans"]),
    ("nx_clockweight", &["Medium", "Regular", "Bold"]),
    ("nx_clockplace", &["Top", "Lower", "Where the picture is calm"]),
    ("nx_clocktint", &["Wallpaper", "Accent", "Silver", "Indigo"]),
    ("nx_dim", &["Off", "Light", "Strong"]),
    ("nx_theme", &["System", "NOXEN Obsidian", "Indigo Depth", "Graphite", "Paper", "Ocean", "Forest", "Rosewood", "Plum", "Ice"]),
    ("nx_accent", &["Blue", "Indigo", "Wallpaper", "Purple", "Pink", "Red", "Orange", "Yellow", "Green", "Teal", "Silver"]),
    ("nx_lockstyle", &["Glass", "Classic"]),
    ("nx_exammin", &["60 minutes", "15 minutes", "30 minutes", "45 minutes", "90 minutes", "120 minutes", "180 minutes"]),
    ("nx_desks", &["2 desktops", "3 desktops", "4 desktops"]),
    ("zram", &["512 MB", "768 MB", "1 GB", "Off", "256 MB"]),
    ("nightsched", &crate::night::SCHEDULES),
    ("lockscreen", &["Show all notifications", "Don't show notifications"]),
    ("lock_left", &["Flashlight", "Camera", "Calculator", "Notes", "None"]),
    ("lock_right", &["Camera", "Flashlight", "Calculator", "Notes", "None"]),
    ("gridcols", &["4 columns, rows that fit", "4 x 4 (columns x rows)", "4 x 3", "3 x 4", "3 x 3", "2 columns, big icons"]),
    ("iconsize", &["Small", "Normal", "Large"]),
    ("gridtab", &["As many columns as fit", "7 columns", "6 columns", "5 columns", "4 columns", "3 columns"]),
];

/// What a choice is before anyone changes it
pub(crate) fn first_value(k: &str) -> &'static str {
    if k == "nx_glass" {
        return "1";
    }
    OPTIONS.iter().find(|(n, _)| *n == k).map(|(_, v)| v[0]).unwrap_or("")
}

#[cfg(test)]
pub(crate) fn is_option(k: &str, v: &str) -> bool {
    OPTIONS.iter().any(|(n, l)| *n == k && l.contains(&v)) || (k == "nx_glass" && matches!(v, "0" | "1"))
}

/// A choice as its place in the list and back, for the code of a theme
pub(crate) fn option_place(k: &str, v: &str) -> Option<usize> {
    OPTIONS.iter().find(|(n, _)| *n == k)?.1.iter().position(|x| *x == v)
}

pub(crate) fn option_at(k: &str, i: usize) -> Option<&'static str> {
    OPTIONS.iter().find(|(n, _)| *n == k)?.1.get(i).copied()
}

pub(crate) fn opt(st: &State, k: &str) -> String {
    if k == "lang" {
        let cur = crate::i18n::current();
        return crate::i18n::languages().iter().find(|(c, _)| *c == cur).map(|(_, n)| n.to_string()).unwrap_or_else(|| "English".into());
    }
    if let Some(v) = crate::themes::current(st, k) {
        return v;
    }
    if let Some(v) = st.store.data.prefs.get(k) {
        return v.clone();
    }
    match k {
        // older switch: on = camera
        "powerapp" => if st.store.data.prefs.get("powercam").map(|v| v == "1").unwrap_or(false) { "Camera".into() } else { "Off".into() },
        "lock_left" => "Flashlight".into(),
        // rows that fit the screen: 4 x 4 forced was cramped on 480x854
        "gridcols" => "4 columns, rows that fit".into(),
        "iconsize" => "Normal".into(),
        "lock_right" => "Camera".into(),
        k if k.starts_with("g_") => crate::nx::gesture_default(k).into(),
        k if k.starts_with("fl_") && k.ends_with("_if") => "Always".into(),
        k if k.starts_with("fl_") || k.starts_with("rt_") => "Off".into(),
        k if k.starts_with("ab_") => crate::plus::BRIGHT[0].into(),
        k if k.starts_with("rl_") => crate::plus::RAM[0].into(),
        _ => OPTIONS.iter().find(|(n, _)| *n == k).map(|(_, v)| v[0].to_string()).unwrap_or_default(),
    }
}

/// Choices for a list row: fixed ones, or any app for the shortcuts
fn opt_list(k: &str) -> Vec<String> {
    match k {
        "lock_left" | "lock_right" | "powerapp" => {
            let mut v: Vec<String> = vec![if k == "powerapp" { "Off" } else { "None" }.into(), "Flashlight".into(), "Camera".into()];
            if k == "powerapp" {
                // the first press already turned the screen off
                v.extend(crate::nx::ACTIONS.iter().filter(|(id, _)| *id != "sleep").map(|(_, n)| n.to_string()));
            }
            v.extend(crate::controller::app_names().into_iter().filter(|(id, _)| id != "camera").map(|(_, n)| n));
            v
        }
        k if k.starts_with("g_") || k.starts_with("rt_") => crate::nx::choices(),
        k if k.starts_with("fl_") => crate::flow::rule_choices(k),
        k if k.starts_with("ab_") => crate::plus::BRIGHT.map(String::from).to_vec(),
        k if k.starts_with("rl_") => crate::plus::RAM.map(String::from).to_vec(),
        // every language the shell carries, each in its own name
        "lang" => crate::i18n::languages().iter().map(|(_, n)| n.to_string()).collect(),
        _ => OPTIONS.iter().find(|(n, _)| *n == k).map(|(_, v)| v.iter().map(|x| x.to_string()).collect()).unwrap_or_default(),
    }
}

fn opt_title(k: &str) -> &'static str {
    match k {
        "lang" => "Languages",
        "lock_left" => "Left shortcut",
        "lock_right" => "Right shortcut",
        "lockscreen" => "Notifications on the lock screen",
        "powerapp" => "Press power twice to open",
        "nightsched" => "Night Light turns on",
        "gridcols" | "gridtab" => "Home grid",
        "iconsize" => "Icon size",
        "nx_lockstyle" => "Lock screen style",
        "nx_icons" => "Icons",
        "nx_iconshape" => "Icon shape",
        "nx_cards" => "Corners of cards",
        "nx_widgetlook" => "Widgets",
        "nx_docklook" => "Dock",
        "nx_glasstint" => "Colour in the glass",
        "nx_theme" => "Colours",
        "nx_accent" => "Accent colour",
        "nx_font" => "Font",
        "nx_clockfont" => "Clock font",
        "nx_clockweight" => "Clock weight",
        "nx_clocktint" => "Clock colour",
        "nx_clockplace" => "Clock position",
        "nx_dim" => "Dim the wallpaper",
        "nx_corners" => "Rounded screen corners",
        "nx_exammin" => "Minutes",
        "nx_desks" => "Desktops",
        "android_idle" => "Close background mobile apps when",
        "quietsched" => "Quiet hours",
        "saversched" => "Battery Saver by the clock",
        "nx_hold" => "Long press",
        "volkeys" => "Volume keys",
        "nx_glasslevel" => "Transparency strength",
        "nx_pace" => "Animation speed",
        "nx_openanim" => "How an app opens",
        "nx_clockpos" => "Clock position",
        "nx_batstyle" => "Battery style",
        "g_dbl" => "Double tap on an empty spot",
        "g_hold" => "Hold an empty spot",
        "g_edgel" => "Left edge, upper part",
        "g_edger" => "Right edge, upper part",
        "g_3up" => "Three fingers up",
        "g_3down" => "Three fingers down",
        "g_3tap" => "Three-finger tap",
        "nx_winanim" => "How windows open",
        "nx_pointer" => "Mouse pointer",
        "nx_docksize" => "Dock size",
        "cast_look" => "Miracast picture",
        "nx_kbdsize" => "Keyboard height",
        "nx_kbdsmall" => "Small floating keyboard",
        "nx_tone" => "Tone of music and video",
        "nx_maxvol" => "Loudest media volume",
        "nx_haptic" => "Vibration strength",
        "nightcolor" => "Night Light colour",
        "nx_standby" => "Close apps after the screen turns off",
        "nx_heat" => "Lighter effects when warm",
        "nx_until" => "Make the battery last until",
        k if k.starts_with("ab_") => "Brightness",
        k if k.starts_with("rl_") => "Memory in the background",
        k if k.starts_with("rt_") => "Step of the routine",
        k if k.starts_with("fl_") => if k.ends_with("_when") { "When" } else if k.ends_with("_if") { "Only" } else { "Do this" },
        _ => "Choose",
    }
}

/// The language, from the first setup
pub fn pick_lang(ui: &AppWindow, s: &mut State, name: &str) {
    opt_picked(ui, s, "lang", name);
}

/// A choice from the sheet: saved and applied
fn opt_picked(ui: &AppWindow, s: &mut State, k: &str, val: &str) {
    if k == "lang" {
        let Some(code) = crate::i18n::languages().iter().find(|(_, n)| *n == val).map(|(c, _)| c.to_string()) else { return };
        s.store.data.prefs.insert("lang".into(), code.clone());
        s.store.save();
        // a moment of "Changing language" first, so the switch never looks
        // like a freeze; then every word changes in place, no restart
        let g = ui.global::<Settings>();
        g.set_lang_busy(true);
        let w = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(80), move || {
            crate::i18n::set(&code);
            if std::path::Path::new("/mnt/userdata").exists() {
                std::thread::spawn(|| crate::rescue::look(None));
            }
            let Some(ui) = w.upgrade() else { return };
            ui.global::<Sys>().set_dev(crate::system::dev_word_tr().into());
            ui.global::<Sys>().set_rtl(crate::i18n::rtl());
            if let Some(st) = shared() {
                if let Ok(s) = st.try_borrow() {
                    crate::controller::push_all(&ui, &s);
                    show(&ui, &s);
                }
            }
            let w2 = ui.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(600), move || {
                if let Some(ui) = w2.upgrade() {
                    ui.global::<Settings>().set_lang_busy(false);
                }
            });
        });
        return;
    }
    if crate::themes::chosen(ui, s, k, val) {
        return;
    }
    s.store.data.prefs.insert(k.to_string(), val.to_string());
    if k == "powerapp" {
        s.store.data.prefs.insert("powercam".into(), if val == "Off" { "0" } else { "1" }.into());
    }
    s.store.save();
    if matches!(k, "lock_left" | "lock_right" | "lockscreen") {
        apply_lock(ui, s);
    }
    if matches!(k, "gridcols" | "gridtab" | "iconsize") {
        apply_grid(ui, s);
    }
    if k.starts_with("nx_") || k.starts_with("g_") {
        crate::wm::apply_prefs(ui, &s.store.data.prefs);
    }
    if k == "nx_maxvol" {
        crate::controller::apply_volumes(ui);
    }
    if k == "nx_pointer" {
        toast(ui, "The new size shows after the interface restarts");
    }
    #[cfg(feature = "native")]
    if k == "android_idle" {
        crate::guard::set_android_idle(val);
    }
    if matches!(k, "quietsched" | "saversched") {
        // after this call: the state is borrowed here
        slint::Timer::single_shot(std::time::Duration::ZERO, || {
            if let Some(ui) = crate::controller::ui_handle() {
                crate::daily::tick(&ui);
                refresh(&ui);
            }
        });
    }
    if matches!(k, "nightsched" | "nightcolor") {
        let w = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(0), move || {
            if let Some(ui) = w.upgrade() {
                crate::controller::update_night(&ui);
            }
        });
    }
}

/// App id for a shortcut chosen by name ("Flashlight" is the torch tile)
pub fn shortcut_target(_ui: &AppWindow, label: &str) -> String {
    match label {
        "Flashlight" => "torcia".into(),
        "Camera" => "camera".into(),
        "None" | "Off" | "" => String::new(),
        // the apps in the Dock too, and a name saved in another language
        name => crate::controller::app_names().into_iter().find(|(_, n)| n == name || *n == crate::i18n::tr(name)).map(|(id, _)| id).unwrap_or_default(),
    }
}

fn shortcut_glyph(ui: &AppWindow, id: &str) -> slint::SharedString {
    let i = ui.global::<crate::Icons>();
    match id {
        "torcia" => i.get_torch(),
        "camera" => i.get_camera_f(),
        "" => "".into(),
        id => glyph(ui, id),
    }
}


// ---------- Hardware the settings depend on ----------

#[derive(Clone, Copy, Default)]
struct Hw {
    light: bool,
    accel: bool,
    gps: bool,
}

/// What this device has, read once (sensors don't come and go)
fn hw() -> Hw {
    static HW: std::sync::OnceLock<Hw> = std::sync::OnceLock::new();
    *HW.get_or_init(|| Hw { light: sys::has_light_sensor(), accel: sys::has_accelerometer(), gps: sys::has_gps() })
}

fn night_label(st: &State) -> String {
    let on = pb(st, "nightlight", false);
    let sched = opt(st, "nightsched");
    match (on, sched.as_str()) {
        (true, _) => "On".into(),
        (false, "Off") => "Off".into(),
        (false, s) => format!("Off, on {}", s.to_lowercase()),
    }
}

// ---------- Lock screen ----------

pub fn lock_type(st: &State) -> i32 {
    st.store.data.prefs.get("lock_type").and_then(|v| v.parse().ok()).filter(|t| (0..=2).contains(t)).unwrap_or(0)
}

fn lock_label(st: &State) -> &'static str {
    ["Swipe", "PIN", "Pattern"][lock_type(st) as usize]
}

/// The PIN or pattern is never kept as typed: a salted hash of it
pub fn lock_hash(code: &str) -> String {
    let salted = format!("noxen-os-lock:{code}");
    #[cfg(feature = "native")]
    {
        use sha2::Digest;
        let mut h = sha2::Sha256::new();
        h.update(salted.as_bytes());
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }
    #[cfg(not(feature = "native"))]
    {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        salted.hash(&mut h);
        format!("{:016x}", h.finish())
    }
}


/// Lock screen choices to the UI (at start and after every change)
pub fn apply_lock(ui: &AppWindow, st: &State) {
    let s = ui.global::<Sys>();
    s.set_lock_type(lock_type(st));
    s.set_lock_len(st.store.data.prefs.get("lock_len").and_then(|v| v.parse().ok()).unwrap_or(0));
    let l = shortcut_target(ui, &opt(st, "lock_left"));
    let r = shortcut_target(ui, &opt(st, "lock_right"));
    s.set_lock_left_glyph(shortcut_glyph(ui, &l));
    s.set_lock_right_glyph(shortcut_glyph(ui, &r));
    s.set_lock_left(l.into());
    s.set_lock_right(r.into());
    s.set_lock_notifs(opt(st, "lockscreen") != "Don't show notifications");
}

thread_local! {
    /// the text box is open for the emergency information, not the name
    static NAME_SOS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// the box adds to one of the lists of NOXEN Tools
    static CODE_ARMED: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    static NAME_LIST: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    /// the screen lock chosen while the current PIN is being checked
    static LOCK_NEXT: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
}

fn lock_choose(ui: &AppWindow, st: &mut State, kind: i32) {
    if kind == 0 {
        st.store.data.prefs.insert("lock_type".into(), "0".into());
        st.store.data.prefs.remove("lock_hash");
        // the saved passwords stay, no longer behind a code
        #[cfg(feature = "native")]
        crate::vault::set_pin(None);
        st.store.save();
        apply_lock(ui, st);
        toast(ui, "Screen lock: swipe");
    } else {
        let g = ui.global::<Settings>();
        g.set_lock_setup(kind);
        g.set_lock_setup_open(true);
    }
}

/// Face unlock's rows: set up, on or off, remove. Only with a PIN or pattern
/// (the face skips it) and where the helper and the front camera are
fn face_rows(v: &mut Vec<SRow>, st: &State, i: &Icons<'_>) {
    #[cfg(feature = "native")]
    {
        if !crate::face::available() {
            v.push(val("", "Face unlock", "Not installed on this tablet yet"));
        } else if lock_type(st) == 0 {
            v.push(val("", "Face unlock", "Set a PIN or pattern first: your face then opens it, and the PIN always works too"));
        } else {
            let has = crate::face::enrolled();
            v.push(act("act:faceset", if has { "Set up face again" } else { "Set up face unlock" }, "Hold the tablet in front of you and look at the front camera for 4 seconds", i.get_user_f()));
            if has {
                v.push(sw("p:nx_face", "Unlock with your face", "When the screen comes on the camera looks for a few seconds; the padlock opens and a swipe up skips the PIN", pb(st, "nx_face", true)));
                v.push(act("act:faceforget", "Remove face", "", i.get_trash()));
            }
            v.push(note("Less safe than a PIN or pattern: someone who looks like you, or a good photo, could open it. The face stays on this tablet only"));
        }
    }
    #[cfg(not(feature = "native"))]
    let _ = (v, st, i);
}

pub(crate) fn pb(st: &State, k: &str, def: bool) -> bool {
    st.store.data.prefs.get(k).map(|v| v == "1").unwrap_or(def)
}

fn build(ui: &AppWindow, st: &State, page: &str) -> (String, Vec<SRow>) {
    let i = ui.global::<Icons>();
    if let Some(p) = crate::plus::page(ui, st, page) {
        return p;
    }
    let t = |id: &str| st.toggle_on(id);
    match page {
        "network" => {
            let mut v = vec![nav("nav:wifi", "Internet", if t("wifi") { "Wi-Fi on" } else { "Wi-Fi off" }, i.get_wifi_f())];
            if st.live && !sys::has_wifi() {
                v.push(act("act:wifirestart", "Restart the Wi-Fi chip", "It is not answering: no networks can be found", i.get_restart()));
            }
            let carrier = ui.global::<Settings>().get_modem_operator().to_string();
            let signal = ui.global::<Settings>().get_modem_signal().to_string();
            v.extend([
                // no modem: the switch could only lie, so it is shown off with the reason
                if st.modem_ok { sw("t:dati", "Mobile data", "Use data over the mobile network", t("dati")) } else { off("Mobile data", "Needs a modem driver") },
                sw("t:airplane", "Airplane mode", "Turns off all radios", t("airplane")),
                sw("p:nx_confirm", "Ask for a second tap", "In Control Center: Wi-Fi, Bluetooth, mobile data and airplane mode change only when tapped twice", pb(st, "nx_confirm", false)),
                off("Hotspot", "Needs mobile data and tethering support"),
                nav("nav:wififirst", "First network", "Which saved Wi-Fi is joined first", i.get_wifi_f()),
                h("SIM"),
                val("", "Carrier", if carrier.is_empty() { "No SIM card found" } else { &carrier }),
                val("", "Signal", if signal.is_empty() { "No signal" } else { &signal }),
            ]);
            ("Network & internet".into(), v)
        }
        "devices" => {
            let mut v = vec![sw("t:bt", "Bluetooth", "Headphones, speakers and cars", t("bt"))];
            if t("bt") {
                let devs = BT.with(|b| b.borrow().clone());
                let forget = BT_FORGET.with(|f| f.get());
                let paired: Vec<&sys::BtDev> = devs.iter().filter(|d| d.paired).collect();
                v.push(h("Paired devices"));
                if paired.is_empty() {
                    v.push(note("No paired devices"));
                }
                for d in &paired {
                    let mut charge = String::new();
                    let sub = if forget {
                        "Tap to forget"
                    } else if BT_BUSY.with(|b| b.borrow().as_deref() == Some(d.mac.as_str())) {
                        "Connecting…"
                    } else if d.connected {
                        match d.battery {
                            Some(b) => { charge = format!("{} {b}%", crate::i18n::tr("Connected · battery")); charge.as_str() }
                            None => "Connected · tap to disconnect",
                        }
                    } else {
                        "Tap to connect"
                    };
                    v.push(nav(&format!("bt:{}", d.mac), &d.name, sub, i.get_bluetooth_f()));
                }
                if !paired.is_empty() {
                    v.push(act("act:btforget", if forget { "Done" } else { "Forget a device" }, "", i.get_bluetooth_f()));
                }
                v.push(h("Available devices"));
                let scanning = BT_SCANNING.with(|b| b.get());
                for d in devs.iter().filter(|d| !d.paired) {
                    let sub = if BT_BUSY.with(|b| b.borrow().as_deref() == Some(d.mac.as_str())) { "Pairing…" } else { "Tap to pair" };
                    v.push(nav(&format!("bt:{}", d.mac), &d.name, sub, i.get_bluetooth_f()));
                }
                v.push(act("act:btscan", if scanning { "Searching…" } else { "Pair new device" }, "Put the device in pairing mode first", i.get_search()));
            }
            v.push(h("USB"));
            v.push(sw("usb:files", "File transfer", "Your folders on the computer, over the cable", pb(st, "usb_files", false)));
            v.push(h("Screen Cast"));
            v.push(val("opt:cast_look", "Miracast picture", &opt(st, "cast_look")));
            ("Connected devices".into(), v)
        }
        "apps" => {
            let mut v = vec![h("Recently opened")];
            for r in st.recents.iter().take(3) {
                v.push(nav(&format!("app:{}", r.id), &r.name, if r.android { "Mobile app" } else { "System app" }, glyph(ui, &r.id)));
            }
            if st.recents.is_empty() {
                v.push(note("No apps opened yet"));
            }
            let n = catalog().len();
            v.push(nav("nav:apps_all", &format!("See all {n} apps"), "", i.get_apps()));
            v.push(nav("nav:android", "Mobile apps", "Apps from the store", i.get_android_f()));
            v.push(nav("nav:leave", "Close when I leave", "Apps that must not stay in the background", i.get_close()));
            ("Apps".into(), v)
        }
        "apps_all" => {
            let v = catalog()
                .into_iter()
                .map(|(id, name, android, _)| {
                    let kind = if android { "Mobile app".to_string() } else if id.starts_with("linux.") { "Linux app".to_string() } else { format!("System app  ·  version {}", crate::appinfo::local(&id).version) };
                    nav(&format!("app:{id}"), &name, &kind, glyph(ui, &id))
                })
                .collect();
            ("All apps".into(), v)
        }
        "notifications" => {
            // Do Not Disturb, then every app with its own switch
            let mut v = vec![
                sw("t:dnd", "Do Not Disturb", "Silences calls and alerts", t("dnd")),
                nav("nav:focus", "Focus session", &FOCUS.with(|f| f.borrow().as_ref().map(|(e, _, _)| format!("{} min left", e.saturating_duration_since(std::time::Instant::now()).as_secs().div_ceil(60)))).unwrap_or_else(|| "Quiet for 25, 50 or 90 minutes".into()), i.get_timer_f()),
                val("opt:quietsched", "Quiet hours", &opt(st, "quietsched")),
                nav("nav:notifhist", "Notification history", "The last 60, also the ones you cleared", i.get_history_f()),
                h("Apps"),
            ];
            for (id, name, _) in crate::controller::SYSTEM_APPS.iter().filter(|a| !crate::controller::removed(a.0)) {
                let on = !crate::controller::notif_off(st, id);
                // Settings speaks for the system: updates of NOXEN OS, Android starting
                let (name, what) = match *id {
                    "settings" => ("System and updates", "Updates of NOXEN OS and mobile apps"),
                    "store" => (*name, "App updates"),
                    "files" => (*name, "Downloads"),
                    _ => (*name, ""),
                };
                v.push(row(2, &format!("n:{id}"), name, if on { what } else { "Off" }, crate::controller::glyph(ui, id), on, 0.0));
            }
            ("Notifications".into(), v)
        }
        "notifgroup" => ("Notification groups".into(), vec![
            sw("p:nx_group", "Keep each app's notifications together", "Off: only by time. It shows from the next notification", pb(st, "nx_group", true)),
        ]),
        "notifhist" => {
            let past = crate::daily::past();
            let mut v = vec![note("Kept in memory only: a restart forgets them")];
            if past.is_empty() {
                v.push(note("No notifications yet"));
            } else {
                v.push(act("act:histclear", "Clear the history", "", i.get_trash()));
            }
            let mut day = String::new();
            for n in past {
                // "25 Dec, 10:20": a heading for each day
                let d = n.when.split(',').next().unwrap_or("").to_string();
                if d != day {
                    v.push(note(&d));
                    day = d;
                }
                let sub = if n.text.is_empty() { n.when } else { format!("{}  ·  {}", n.when, n.text) };
                v.push(act("", &n.title, &sub, glyph(ui, &n.app)));
            }
            ("Notification history".into(), v)
        }
        // The Display page on screen is drawn by hand in settings.slint: these
        // rows mirror it, so that search finds its entries
        "display" => ("Display & touch".into(), vec![
            sl("sl:brightness", "Brightness", ui.global::<Sys>().get_brightness()),
            sw("x:autobright", "Adaptive brightness", if hw().light { "Follows the light around you" } else { "Bright by day, dim at night" }, pb(st, "autobright", false)),
            if hw().accel || !st.live { sw("x:autorotate", "Auto-rotate screen", crate::system::dev_str("Apps turn with the phone, the home stays upright"), pb(st, "autorotate", false)) } else { off("Auto-rotate screen", "Needs a sensor driver") },
            sw("p:tapwake", "Two taps wake the screen", "While the tablet is awake with a dark screen: on the charger, or playing music", pb(st, "tapwake", false)),
            nav("nav:nightlight", "Night Light", &night_label(st), i.get_nightlight_f()),
            sw("x:tabletui", "Tablet layout", "Two panes and a fuller home. Off: the phone layout, larger", !ui.global::<Sys>().get_tablet_off()),
            val("", "System navigation", "3-button, gesture navigation or the device's own buttons"),
            nav("nav:gestures", "Gestures", "What pressing power twice opens", i.get_gesture_f()),
            {
                let d = ui.global::<Sys>().get_display_size();
                let at = crate::controller::DISPLAY_ORDER.iter().position(|(n, _)| *n == d).unwrap_or(3);
                sl("sl:dispsize", &format!("Display size: {}", crate::controller::DISPLAY_ORDER[at].1), at as f32 / 4.0)
            },
            note("Makes everything on the screen smaller or larger"),
            val("", "Screen timeout", "Turn the screen off after a while"),
            val("", "Frame rate", "Dynamic, 30 or 60 fps (more on faster screens)"),
            val("opt:gridcols", "Home grid", &opt(st, "gridcols")),
            val("opt:iconsize", "Icon size", &opt(st, "iconsize")),
        ]),
        "nightlight" => {
            let mut v = vec![
                sw("p:nightlight", "Use Night Light", "Tints the screen amber, easier on the eyes at night", pb(st, "nightlight", false)),
                sl("sl:nightlevel", "Intensity", st.store.data.prefs.get("nightlevel").and_then(|v| v.parse().ok()).unwrap_or(0.5)),
                h("Schedule"),
                val("opt:nightsched", "Turn on by itself", &opt(st, "nightsched")),
                sw("p:nightsoft", "Little by little", "On its schedule the colour grows over the first hour", pb(st, "nightsoft", false)),
                h("Colour"),
                val("opt:nightcolor", "Night Light colour", &opt(st, "nightcolor")),
            ];
            if opt(st, "nightsched") == "Sunset to sunrise" {
                v.push(note("Sunset and sunrise where the Weather app shows you"));
            }
            ("Night Light".into(), v)
        }
        "a11y" => ("Accessibility".into(), vec![
            sw("p:nx_reader", "Screen reader", "One tap says what is there, two taps use it, two fingers scroll. Not for what websites and Android apps draw", pb(st, "nx_reader", false)),
            sw("p:boldtext", "Bold text", "Every letter a little heavier, easier to read", pb(st, "boldtext", false)),
            sw("p:noanim", "Remove animations", crate::system::dev_str("Instant transitions, smoother on this phone"), pb(st, "noanim", false)),
            sw("p:contrast", "High contrast", "Text at full strength, clearer lines and secondary text", pb(st, "contrast", false)),
            sw("p:nx_bigtouch", "Larger touch areas", "Switches and round buttons answer a little outside their edges too", pb(st, "nx_bigtouch", false)),
            sw("p:simple", "Simple mode", "Larger icons and text contrast, no widgets, no gestures, a home that can't be changed by mistake. Off: all as it was", pb(st, "simple", false)),
        ]),
        "monitor" => ("System Monitor".into(), monitor_rows()),
        "lab" => ("NOXEN Advanced Lab".into(), {
            let mut v = lab_rows(&i);
            v.push(nav("nav:tools", "NOXEN Tools", "Battery, prayer times, routine, files, passwords, network speed", i.get_bolt_f()));
            v
        }),
        "lab_perf" => ("Performance Engine".into(), lab_perf_rows(st, &i)),
        "lab_visual" => ("Visual Engine".into(), vec![
            h("Motion"),
            sw("p:noanim", "Remove animations", "Instant transitions, lighter on the processor", pb(st, "noanim", false)),
            nav("nav:speed", "Visual effects kill switch", "Ultra Lite: no blur, no wallpaper picture, the lightest drawing", i.get_bolt_f()),
            h("Readability"),
            sw("p:contrast", "High contrast", "Text at full strength, clearer lines", pb(st, "contrast", false)),
            sw("p:lab_extradim", "Extra dim", "Darker than the lowest brightness, for reading at night", pb(st, "lab_extradim", false)),
            sl("sl:extradim", "Extra dim strength", st.store.data.prefs.get("extradim").and_then(|v| v.parse().ok()).unwrap_or(0.4)),
            nav("nav:nightlight", "Night Light and reading", &night_label(st), i.get_nightlight_f()),
            h("Display"),
            nav("nav:display", "Display size, timeout, frame rate", "", i.get_brightness_f()),
            nav("nav:style", "Accent color, OLED black, icon shape, corners", "", i.get_palette_f()),
            off("Grayscale and saturation", "Needs a colour filter in the display driver, which this tablet's does not have"),
        ]),
        "lab_ui" => ("System UI Mods".into(), vec![
            h("Status bar"),
            sw("p:sb_pct", "Battery percentage", "The number beside the battery", pb(st, "sb_pct", false)),
            sw("p:sb_ram", "Memory in use", "RAM used, as a percentage", pb(st, "sb_ram", false)),
            sw("p:sb_temp", "Processor temperature", "The hottest part, in °C", pb(st, "sb_temp", false)),
            sw("p:sb_net", "Network speed", "Download and upload together, per second", pb(st, "sb_net", false)),
            note("Read every 2 seconds while the screen is on, never with it off"),
            h("Icons to leave out"),
            sw("p:sb_nowifi", "Hide the Wi-Fi icon", "", pb(st, "sb_nowifi", false)),
            sw("p:sb_nobt", "Hide the Bluetooth icon", "", pb(st, "sb_nobt", false)),
            sw("p:sb_nonotifs", "Hide the notification icons", "The notifications still arrive", pb(st, "sb_nonotifs", true)),
            h("More"),
            nav("nav:gestures", "Gestures and power button", "", i.get_gesture_f()),
            nav("nav:lockscreen", "Lock screen shortcuts and clock", "", i.get_lock_f()),
            nav("nav:multitask", "Navigation and windows", "", i.get_tabs_f()),
            nav("nav:notifgroup", "Notification groups", "", i.get_bell_f()),
        ]),
        "lab_kernel" => ("Kernel Controls".into(), lab_kernel_rows()),
        "lab_hw" => ("Hardware Controls".into(), lab_hw_rows(&i)),
        "lab_sec" => ("Privacy & Security".into(), lab_sec_rows(st, &i)),
        "lab_dev" => ("Developer Tools".into(), lab_dev_rows(&i)),
        "health" => ("Health check".into(), health_rows(&i)),
        "backup" => ("Backup & restore".into(), backup_rows(&i)),
        "focus" => ("Focus session".into(), focus_rows(&i, pb(st, "nx_focushome", false))),
        "guest" => ("Guests".into(), guest_rows(ui, st, &i)),
        "exam" => ("Exam mode".into(), exam_rows(ui, st, &i)),
        "security" => ("Security & privacy".into(), [vec![
            h("Device unlock"),
            nav("nav:lockscreen", "Lock screen", lock_label(st), i.get_lock_f()),
            val("", "Saved passwords", if lock_type(st) == 0 { "Kept encrypted, but with no PIN or pattern anyone holding the unlocked storage can open them. Set a screen lock to protect them" } else { "Encrypted, opened only by your PIN or pattern after a restart" }),
            act("act:applock", "App lock", &match crate::guard::locked_count() { 0 => "Ask for the PIN or pattern before some apps open".to_string(), 1 => "1 app locked".to_string(), n => format!("{n} apps locked") }, i.get_lock_f()),
            nav("nav:kids", "Kids mode", if crate::guard::kids_on() { "On" } else { "Only the apps you choose" }, i.get_user_f()),
            nav("nav:exam", "Exam mode", "One app for as long as you say, nothing else", i.get_timer_f()),
            nav("nav:guest", "Guests", "A button on the lock screen, and a second PIN", i.get_user_f()),
            nav("nav:hidden", "Hidden apps", "Off the home screen and the App Library", i.get_visibility()),
            h("Camera and microphone"),
            sw("p:nx_nocam", "Turn the camera off", "For every NOXEN and Linux app, and Face unlock. Mobile apps have their own permissions", pb(st, "nx_nocam", false)),
            sw("p:nx_nomic", "Turn the microphone off", "For every NOXEN and Linux app. Mobile apps have their own permissions", pb(st, "nx_nomic", false)),
            nav("nav:uselog", "When they were used", "", i.get_timer_f()),
            sw("p:nx_mixpin", "Mix the PIN keys", "The digits change places each time the screen locks", pb(st, "nx_mixpin", false)),
            val("", "Wrong codes", &{ let w = crate::extra::wrong_codes(&st.store.data.prefs); if w.is_empty() { "None".to_string() } else { w.join("; ") } }),
            h("Files"),
            act("act:private", "Private files", "Encrypted, opened with the PIN or pattern", i.get_lock_f()),
            nav("nav:trash", "Recently deleted", "Files wait 30 days before they go", i.get_trash()),
            sw("p:nx_noapk", "Don't install apps from files", "Mobile apps then come only from the Store", pb(st, "nx_noapk", false)),
            sw("p:nx_hideshots", "No pictures in the recent apps", "Only names and icons. A locked app never shows its picture", pb(st, "nx_hideshots", false)),
            nav("nav:filelog", "File history", "Copied, moved, renamed and deleted", i.get_folder_f()),
            sw("p:nx_temp", "Temporary folder", "A folder called Temporary in Files: what is in it for 7 days is deleted for good", pb(st, "nx_temp", false)),
            h("Clipboard"),
            sw("p:clip_clear", "Clear copied text", "What you copy is forgotten after one minute", pb(st, "clip_clear", false)),
            act("act:clipclear", "Clear it now", "", i.get_trash()),
            h("Privacy"),
            note(crate::system::dev_str("No account, no ads, no tracking: nothing about you leaves the phone")),
        ], crate::plus::security_rows(st)].concat()),
        "applock" => ("App lock".into(), applock_rows(ui, st, &i)),
        "kids" => ("Kids mode".into(), kids_rows(ui, st, &i)),
        "hidden" => ("Hidden apps".into(), hidden_rows(ui, st)),
        "wifisignal" => ("Wi-Fi signal".into(), signal_rows()),
        "spaces" => ("Spaces".into(), space_rows(st, &i)),
        "rules" => ("Rules".into(), rule_rows(st)),
        "tools" => ("NOXEN Tools".into(), tool_rows(st, &i)),
        "opens" => ("How fast apps open".into(), open_rows()),
        "appuse" => ("Time and battery of apps".into(), use_rows(st)),
        "study" => ("Revision".into(), study_rows(st, &i)),
        "codes" => ("Two-step codes".into(), code_rows(&i)),
        k if k.starts_with("ls_") => list_page(st, &k[3..], &i),
        "prayer" => ("Prayer times".into(), prayer_rows(st)),
        "leave" => ("Close when I leave".into(), leave_rows(ui, st)),
        "wififirst" => ("First network".into(), first_wifi_rows()),
        "private" => ("Private files".into(), private_rows(st, &i)),
        "trash" => ("Recently deleted".into(), trash_rows(st, &i)),
        "filelog" => ("File history".into(), done_rows(crate::flow::files_done(), "What Files copied, moved, renamed and deleted. Kept in memory: a restart forgets it", "Nothing yet", &i)),
        "uselog" => ("Camera and microphone use".into(), {
            let mut v = Vec::new();
            for (n, (_, apps)) in crate::flow::months(st.store.data.prefs.get("use_month").map(String::as_str).unwrap_or("")).into_iter().enumerate() {
                v.push(note(if n == 0 { "This month" } else { "The month before" }));
                let mut apps: Vec<_> = apps.into_iter().collect();
                apps.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
                for (k, times) in apps {
                    let (what, app) = k.split_once('/').unwrap_or((&k, ""));
                    v.push(val("", &crate::more::app_name(app), &format!("{}: {}", crate::i18n::tr(what), times)));
                }
            }
            v.extend(done_rows(crate::flow::uses(), "When the Camera app used them, and when a Linux app allowed to use them was opened. Mobile apps keep their own list. Kept in memory: a restart forgets it", "Not used yet", &i));
            v
        }),
        "lockscreen" => {
        let mut v = vec![
            h("Screen lock"),
            radio("lock:0", "Swipe", lock_type(st) == 0),
            radio("lock:1", "PIN", lock_type(st) == 1),
            radio("lock:2", "Pattern", lock_type(st) == 2),
            h("Face unlock"),
        ];
        face_rows(&mut v, st, &i);
        v.extend([
            h("Shortcuts"),
            val("opt:lock_left", "Left shortcut", &opt(st, "lock_left")),
            val("opt:lock_right", "Right shortcut", &opt(st, "lock_right")),
            h("Notifications"),
            val("opt:lockscreen", "On the lock screen", &opt(st, "lockscreen")),
            h("In an emergency"),
            val("act:sos", "Emergency info", &st.store.data.prefs.get("sos_text").cloned().filter(|t| !t.is_empty()).unwrap_or_else(|| crate::i18n::tr("Blood type, allergies, who to call. Anyone can read it without the PIN"))),
        ]);
        ("Lock screen".into(), v)
        }
        "location" => ("Location".into(), vec![
            // the same switch as the Location tile in quick settings
            sw("t:gps", "Use location", if hw().gps { "GPS of the modem" } else { "Works once the modem starts" }, t("gps")),
            note("Weather finds places by name, without location"),
        ]),
        "system" => {
            let sysg = ui.global::<Sys>();
            let (zu, zt, fu, ft) = if st.live { sys::swap_parts() } else { (65, 512, 0, 0) };
            let mut v = vec![
                val("opt:lang", "Languages", &opt(st, "lang")),
                nav("nav:gestures", "Gestures", &format!("{}: {}", crate::i18n::tr("Press power twice"), if opt(st, "powerapp") == "Off" { crate::i18n::tr("nothing") } else { crate::i18n::tr(&opt(st, "powerapp")) }), i.get_gesture_f()),
                nav("nav:keyboard", "Keyboard", "Vibration, key popup", i.get_keyboard_f()),
                nav("nav:datetime", "Date & time", &ui.global::<Settings>().get_timezone(), i.get_clock_f()),
                nav("nav:update", "System update", "", i.get_update_f()),
                h("For advanced users"),
                nav("nav:lab", "NOXEN Advanced Lab", "Performance, kernel, hardware, status bar, developer tools", i.get_tune_f()),
                // NOXEN care
                h("Care & recovery"),
                nav("nav:monitor", "System Monitor", "Processor, memory, storage, temperature", i.get_dashboard_f()),
                nav("nav:health", "Health check", if crate::care::safe_mode() { "Safe mode is on" } else { "Checks, Safe mode, diagnostic report" }, i.get_shield_f()),
                nav("nav:backup", "Backup & restore", "Your settings, home and data in one file", i.get_backup_f()),
                // memory: the choice first, then what it does right now
                h("Memory"),
                sl("sl:zram", &format!("RAM swap: {}", mb_label(zram_steps()[zram_step(st)])), zram_step(st) as f32 / 4.0),
                note("More apps stay open: memory they are not using is compressed in RAM. Fast, nothing written to storage"),
                val("", "RAM", &format!("{} of {} MB in use", sysg.get_mem_used(), sysg.get_mem_total())),
                // one line for the whole swap: the same total as the widget and recent apps
                val("", "RAM swap now", &if zt + ft > 0 {
                    let parts = if ft > 0 { format!(" ({zt} MB compressed in RAM + {ft} MB on storage)") } else { " (compressed in RAM)".to_string() };
                    format!("{} of {} MB in use{parts}", zu + fu, zt + ft)
                } else if zram_step(st) == 0 { "Off".to_string() } else { "Not running: move the slider to start it".to_string() }),
            ];
            v.extend([
                h("Performance"),
                if sysg.get_eco_on() {
                    val("", "Battery Saver on", &format!("{}, {}", crate::system::saver_words(), crate::i18n::tr("slower graphics, until you turn it off")))
                } else {
                    {
                        let steps = cpu_steps(st);
                        let k = cpu_khz(st, &steps);
                        let i = steps.iter().position(|x| *x == k).unwrap_or(0);
                        sl("sl:cpu", &format!("CPU top speed: {}{}", khz_label(k), if oc_on(st) && k > khz_list("scaling_available_frequencies").into_iter().max().unwrap_or(1190400) { " (overclock)" } else { "" }), i as f32 / (steps.len().max(2) - 1) as f32)
                    }
                },
                if oc_available() || !st.live {
                    sw("x:overclock", "Overclock", if std::path::Path::new("/var/lib/noxen/oc-crashed").exists() { crate::system::dev_str("Turned off: the phone restarted while testing it") } else { "Faster top speeds for this processor. Warmer, more battery; turns itself off after a crash" }, oc_on(st))
                } else {
                    off("Overclock", "Not available on this processor")
                },
                // both lived in the device tree and could stop the phone from
                // starting before any guard ran (03/12): off until they are
                // made safe, with the reason
                val("", "Processor", &sysg.get_cpu_clock()),
                val("", "Cores", &sysg.get_cores()),
                val("", "Graphics", &sysg.get_gpu_clock()),
            ]);
            // Deep sleep: read from this tablet's processor
            let deep = idle_states();
            v.push(if deep.is_empty() {
                off("Deep sleep", crate::system::dev_str("Not available on this phone yet"))
            } else {
                val("", "Deep sleep", &format!("On: the processor rests between tasks ({})", deep.join(", ")))
            });
            // sleep with the screen off: only phones whose device ships it
            #[cfg(feature = "native")]
            if crate::ctl_sleep::available() {
                v.push(sw("x:autosleep", "Sleep with the screen off", "Much longer battery. Messages and notifications arrive when the phone wakes up", pb(st, "autosleep", true)));
            }
            v.extend([
                h("More"),
                nav("nav:reset", "Reset options", "", i.get_restart()),
            ]);
            // unlocked by tapping Build number seven times in About phone
            if pb(st, "dev", false) {
                v.push(nav("nav:developer", "Developer options", "Frame rate, test updates", i.get_tune()));
            }
            ("System".into(), v)
        }
        "gestures" => ("Gestures".into(), vec![
            h("System navigation"),
            radio("navbtn:1", "3-button navigation", ui.global::<Sys>().get_nav_buttons()),
            radio("navbtn:0", "Gesture navigation", !ui.global::<Sys>().get_nav_buttons() && !ui.global::<Sys>().get_nav_none()),
            radio("navbtn:2", "Device buttons only", ui.global::<Sys>().get_nav_none()),
            h("Sets"),
            radio("gset:0", crate::flow::GESTURE_SETS[0].0, crate::flow::set_now(&st.store.data.prefs) == Some(0)),
            radio("gset:1", crate::flow::GESTURE_SETS[1].0, crate::flow::set_now(&st.store.data.prefs) == Some(1)),
            note(crate::flow::GESTURE_SETS[1].1),
            radio("gset:2", crate::flow::GESTURE_SETS[2].0, crate::flow::set_now(&st.store.data.prefs) == Some(2)),
            note(crate::flow::GESTURE_SETS[2].1),
            note(&gesture_check(ui, st)),
            h("Quick actions"),
            val("opt:powerapp", "Press power twice", &opt(st, "powerapp")),
            val("opt:g_dbl", "Double tap on an empty spot", &opt(st, "g_dbl")),
            val("opt:g_hold", "Hold an empty spot", &opt(st, "g_hold")),
            note("An empty spot of the home screen"),
            h("Edges and three fingers"),
            val("opt:g_edgel", "Left edge, upper part", &opt(st, "g_edgel")),
            val("opt:g_edger", "Right edge, upper part", &opt(st, "g_edger")),
            note("With gesture navigation: the lower part of the edge stays Back"),
            val("opt:g_3up", "Three fingers up", &opt(st, "g_3up")),
            val("opt:g_3down", "Three fingers down", &opt(st, "g_3down")),
            val("opt:g_3tap", "Three-finger tap", &opt(st, "g_3tap")),
            h("Buttons"),
            val("opt:volkeys", "Volume keys", &opt(st, "volkeys")),
            val("opt:nx_haptic", "Vibration strength", &opt(st, "nx_haptic")),
            sw("p:nx_navswap", "Swap Back and Recents", "The two side buttons under the screen change places", pb(st, "nx_navswap", false)),
            val("opt:nx_hold", "Long press", &opt(st, "nx_hold")),
        ]),
        "datetime" => {
            let auto = pb(st, "autotime", true);
            let now = chrono::Local::now();
            let mut v = vec![
                sw("x:autotime", "Set time automatically", "From the internet, when there is a connection", auto),
            ];
            if !auto {
                v.push(act("act:setdt", "Set date and time", &now.format("%d %b %Y, %H:%M").to_string(), i.get_calendar_f()));
            }
            v.push(act("act:tz", "Time zone", &ui.global::<Settings>().get_timezone(), i.get_world_f()));
            v.push(sw("p:h24", "Use 24-hour format", "13:00", pb(st, "h24", true)));
            ("Date & time".into(), v)
        }
        "reset" => ("Reset options".into(), vec![
            act("act:resetnet", "Reset Wi-Fi, mobile & Bluetooth", "Forget saved networks and paired devices", i.get_wifi_off()),
            act("act:resetprefs", "Reset app preferences", "Settings go back to their defaults, some after a restart. The screen lock stays", i.get_tune()),
            danger("act:erase", "Erase all data", if ERASE_ARMED.with(|e| e.get()) { "Tap again to erase notes, messages, calls and alarms" } else { "Notes, messages, contacts, alarms" }),
        ]),
        "developer" => ("Developer options".into(), vec![
            sw("p:fps", "Show frame rate", "Frames per second and renderer, in a corner", pb(st, "fps", false)),
            sw("ch:test", "Test updates", "New builds first, may have bugs", if st.live { crate::update::channel() == "test" } else { pb(st, "ch_test", false) }),
            sw("x:remote", "USB repair access", "Lets the NOXEN OS developer connect over the USB cable with his key, to fix this phone. From the next start", std::path::Path::new("/var/lib/noxen/remote-on").exists()),
            sw("p:nx_remoteoff", "Turn it off after a day", "For when it is forgotten. It closes at the next start after that", pb(st, "nx_remoteoff", false)),
        ]),
        "themes" => ("Themes & effects".into(), vec![
            h("Themes"),
            row(10, "", "", "", "".into(), false, 0.0),
            row(3, "th:mix", "Surprise me", "Colours, icons and fonts of three themes together", i.get_palette_f(), false, 0.0),
            act("pl:themecode", "Share my theme with a code", "Another NOXEN tablet wears it from its camera", i.get_palette_f()),
            h("Your themes"),
        ].into_iter().chain((1..=3).flat_map(|n| {
            let kept = crate::themes::mine(st, &n.to_string());
            let name = format!("{} {n}", crate::i18n::tr("Theme"));
            let mut v = Vec::new();
            if let Some(on) = kept {
                v.push(row(5, &format!("th:use:{n}"), &name, if on { "In use now" } else { "Tap to use it" }, i.get_palette_f(), on, 0.0));
            }
            v.push(row(3, &format!("th:keep:{n}"), &if kept.is_some() { format!("{name}: {}", crate::i18n::tr("keep the look of now in its place")) } else { format!("{name}: {}", crate::i18n::tr("keep the look of now")) }, "", i.get_check(), false, 0.0));
            v
        })).chain(vec![
            h("Colours"),
            val("opt:nx_theme", "Colours", &opt(st, "nx_theme")),
            val("opt:nx_accent", "Accent colour", &opt(st, "nx_accent")),
            note("Colours cost nothing: none of them makes the tablet slower. Dark or light comes from the Dark theme switch in Control Center"),
            h("Icons"),
            val("opt:nx_icons", "Icons", &opt(st, "nx_icons")),
            val("opt:nx_iconshape", "Icon shape", &opt(st, "nx_iconshape")),
            val("opt:iconsize", "Icon size", &opt(st, "iconsize")),
            sw("p:nx_labels", "App names", "The name under each icon on the home screen", pb(st, "nx_labels", true)),
            sw("p:nx_free", "Place icons freely", "An icon stays wherever you put it, with empty places around it", pb(st, "nx_free", true)),
            h("Widgets, Dock and cards"),
            val("opt:nx_widgetlook", "Widgets", &opt(st, "nx_widgetlook")),
            val("opt:nx_docklook", "Dock", &opt(st, "nx_docklook")),
            val("opt:nx_cards", "Corners of cards", &opt(st, "nx_cards")),
            h("Text"),
            val("opt:nx_font", "Font", &opt(st, "nx_font")),
            h("Lock screen clock"),
            val("opt:nx_clockfont", "Clock font", &opt(st, "nx_clockfont")),
            val("opt:nx_clockweight", "Clock weight", &opt(st, "nx_clockweight")),
            val("opt:nx_clocktint", "Clock colour", &opt(st, "nx_clocktint")),
            val("opt:nx_clockplace", "Clock position", &opt(st, "nx_clockplace")),
            nav("nav:looks", "Lock screens", "Keep three looks and change between them", i.get_lock_f()),
            h("Wallpaper"),
            nav("nav:style", "Choose wallpaper", "Flow follows day and night. Dune and Tide are new", i.get_palette_f()),
            sw("p:wp_daily", "A new wallpaper every day", "Goes around the pictures that come with NOXEN", pb(st, "wp_daily", false)),
            sw("p:nx_depth", "Wallpaper depth", "The wallpaper sits closer on the lock screen and settles back as you unlock", pb(st, "nx_depth", true)),
            val("opt:nx_dim", "Dim the wallpaper", &opt(st, "nx_dim")),
            sw("p:nx_daylight", "Wallpaper light by the hour", "The same picture in the light of the morning, the evening and the night", pb(st, "nx_daylight", false)),
            h("Effects"),
            sw("p:nx_shadows", "Shadows", "Soft shadows under panels, menus and windows. Off: flat, less work for the graphics", pb(st, "nx_shadows", false)),
            sw("p:nx_glass", "Transparency", "Panels, widgets and the Dock show a little of the wallpaper. Off: solid", pb(st, "nx_glass", true)),
            sw("p:nx_autoglass", "Solid when it gets slow", "Many late frames in a row: the glass turns solid until the next restart", pb(st, "nx_autoglass", true)),
            val("opt:nx_glasslevel", "Transparency strength", &opt(st, "nx_glasslevel")),
            val("opt:nx_glasstint", "Colour in the glass", &opt(st, "nx_glasstint")),
            sw("p:nx_motion", "Calm motion", "Shorter, quieter animations everywhere", pb(st, "nx_motion", false)),
            nav("nav:motion", "Motion lab", "Set how things move and see it at once", i.get_tune()),
            sw("p:nx_tilt", "Light that follows your hand", "The shine on the edges of the glass moves as the tablet leans. Uses the motion sensor on the home screen", pb(st, "nx_tilt", false)),
            sw("p:nx_edgelight", "Edge light", "A line of light around the screen when a notification comes", pb(st, "nx_edgelight", false)),
            h("Status bar and panels"),
            val("opt:nx_clockpos", "Clock position", &opt(st, "nx_clockpos")),
            val("opt:nx_batstyle", "Battery style", &opt(st, "nx_batstyle")),
            sw("p:nx_volleft", "Volume panel on the left", "", pb(st, "nx_volleft", false)),
            sw("p:nx_sliders", "Sliders first in Control Center", "With the tablet upright: brightness and sound above the switches", pb(st, "nx_sliders", false)),
            sw("p:nx_bootsnd", "A sound at start", "Once, when the interface is ready", pb(st, "nx_bootsnd", false)),
            h("Screen"),
            val("opt:nx_corners", "Rounded screen corners", &opt(st, "nx_corners")),
            sw("p:nx_pill", "Live pill", "The timer, the stopwatch and music in a small capsule at the top. Tap it for the controls", pb(st, "nx_pill", true)),
            sw("p:nx_speed", "Speed mode", "Shorter animations and no glass or shadows: less work for the graphics, everything answers sooner", pb(st, "nx_speed", false)),
        ]).collect()),
        "multitask" => {
            let wm = ui.global::<crate::Wm>();
            ("Multitasking & desktop".into(), vec![
                h("Tablet"),
                sw("p:nx_multitask", "Split View and Slide Over", "The three dots at the top of an app: two apps side by side, or one floating over the other", pb(st, "nx_multitask", true)),
                sw("p:nx_recent", "Recent apps in the Dock", "Up to three apps you opened lately, after a line", pb(st, "nx_recent", true)),
                val("opt:nx_docksize", "Dock size", &opt(st, "nx_docksize")),
                sw("p:nx_dockmore", "A second row for the Dock", "A small handle above the Dock opens it: the apps you use at this hour, or the last ones", pb(st, "nx_dockmore", false)),
                sw("p:nx_smartdock", "A Dock that knows the hour", "In their place: the apps you usually open at this time of day. Counted on the tablet only", pb(st, "nx_smartdock", false)),
                nav("nav:spaces", "Spaces", "A Dock, gestures and alerts for work, study, home and play", i.get_dashboard_f()),
                nav("nav:rules", "Rules", "When something happens, do this", i.get_bolt_f()),
                h("Home screen"),
                sw("p:nx_widgets", "Widgets", "Clock, weather, battery, calendar and music beside the apps", pb(st, "nx_widgets", true)),
                sw("p:nx_glass", "Glass panels", "The Dock, widgets and Control Center show the wallpaper blurred through them. Off: solid, a little lighter work", pb(st, "nx_glass", true)),
                sw("p:nx_labels", "App names", "The name under each icon on the home screen", pb(st, "nx_labels", true)),
                sw("p:nx_free", "Place icons freely", "An icon stays wherever you put it, with empty places around it", pb(st, "nx_free", true)),
                val("opt:iconsize", "Icon size", &opt(st, "iconsize")),
                h("Lock screen"),
                val("opt:nx_lockstyle", "Lock screen style", &opt(st, "nx_lockstyle")),
                sw("p:nx_lockwidgets", "Lock screen widgets", "Battery, the next event and the alarm beside the clock", pb(st, "nx_lockwidgets", true)),
                h("Desktop mode"),
                sw("p:nx_desktop", "Desktop mode", "Apps in windows, a menu bar on top and a Dock below, like a laptop", wm.get_mode() == 1),
                sw("p:nx_deskauto", "With a keyboard or a mouse", "Desktop mode starts when one is connected and ends when it goes", pb(st, "nx_deskauto", true)),
                sw("p:nx_stage", "Stage", "Three windows together, the others in a strip on the left", pb(st, "nx_stage", true)),
                sw("p:nx_snap", "Snap windows to the edges", "Drag a window to a side for half the screen, to the top for all of it", pb(st, "nx_snap", true)),
                val("opt:nx_desks", "Desktops", &opt(st, "nx_desks")),
                sw("p:nx_dimwin", "Darken the windows behind", "The one you work in stands out", pb(st, "nx_dimwin", false)),
                val("opt:nx_winanim", "How windows open", &opt(st, "nx_winanim")),
                val("opt:nx_pointer", "Mouse pointer", &opt(st, "nx_pointer")),
                sw("p:nx_dockhide", "Hide the Dock", "It comes back when you touch the bottom edge", pb(st, "nx_dockhide", false)),
                nav("nav:winsets", "Sets of windows", "Keep the windows open now and open them together", i.get_dashboard_f()),
                h("Keyboard shortcuts"),
                note("Alt+Tab switches windows, Alt+F4 closes one. Super opens Launchpad (the App Library on the tablet), Super+D shows the desktop, Super+T puts three windows side by side, Super+arrows snap and maximise, Super+Tab goes to the next desktop, Super+M turns desktop mode on or off, Super+A and Super+N open Control Center and the notifications"),
            ])
        }
        "speed" => {
            let p = ui.global::<crate::Perf>();
            let m = p.get_mode();
            let (ram, temp, mhz) = crate::perf::read_hud();
            let cleaned = p.get_cleaned().to_string();
            ("Speed & performance".into(), vec![
                h("Speed mode"),
                row(5, "speed:1", "Turbo", "Every core and the graphics at full speed, all the time. The fastest", "".into(), m == 1, 0.0),
                row(5, "speed:0", "Balanced", "The speed follows what you do: fast when you need it, cooler at rest", "".into(), m == 0, 0.0),
                row(5, "speed:2", "Battery Saver", "Lower clocks and 30 frames a second: the battery lasts much longer", "".into(), m == 2, 0.0),
                row(5, "speed:3", "Ultra Lite", "Turbo speed and the lightest drawing: no blur or shadows, your wallpaper stays", "".into(), m == 3, 0.0),
                h("Tools"),
                act("act:clean", "Free memory", if cleaned.is_empty() { "Close the apps in the background and clear the caches" } else { &cleaned }, i.get_restart()),
                act("act:hz", "Faster screen (trial)", faster_word(st), i.get_restart()),
                sw("p:nx_hud", "Performance meter", "Frames a second, processor clock, memory and temperature in a corner", p.get_hud()),
                val("opt:nx_heat", "Lighter effects when warm", &opt(st, "nx_heat")),
                val("opt:nx_standby", "Close apps after the screen turns off", &opt(st, "nx_standby")),
                sw("p:nx_zero", "Open your next app before you touch it", "NOXEN Zero: the web or Android app you usually open next waits behind the screen, paused. On Wi-Fi, with memory to spare", pb(st, "nx_zero", true)),
                val("", "Apps ready before you open them", &crate::warm::words()),
                h("Right now"),
                val("", "Processor", if mhz.is_empty() { "Not reported" } else { &mhz }),
                val("", "Memory in use", if ram.is_empty() { "Not reported" } else { &ram }),
                val("", "Temperature", if temp.is_empty() { "Not reported" } else { &temp }),
            ])
        }
        "about" => {
            let sysg = ui.global::<Sys>();
            let cores = std::fs::read_dir("/sys/devices/system/cpu").map(|d| d.flatten().filter(|e| { let n = e.file_name().to_string_lossy().to_string(); n.starts_with("cpu") && n[3..].chars().all(|c| c.is_ascii_digit()) && n.len() > 3 }).count()).unwrap_or(0);
            let top = sysg.get_cpu_clock().to_string();
            let top = top.rsplit("top ").next().unwrap_or("").to_string();
            let size = ui.window().size();
            let arch = if cfg!(target_arch = "aarch64") { "64-bit (aarch64)" } else if cfg!(target_arch = "arm") { "32-bit (armv7)" } else { std::env::consts::ARCH };
            let cpu = if cores > 0 && !top.is_empty() && top != "Not reported" { format!("{cores} cores · {top}") } else if cores > 0 { format!("{cores} cores") } else { "Not reported".into() };
            let set = ui.global::<Settings>();
            set.set_about_made(model(credit_pairs()));
            let open = TEAM_OPEN.with(|t| t.get());
            set.set_about_open(open);
            set.set_about_notice(if open { notice().into() } else { "".into() });
            let b = crate::update::build();
            (crate::system::dev_text("About phone"), vec![
                h("This device"),
                val("act:devname", "Device name", &device_name(st)),
                val("", "Model", &sysg.get_model()),
                val("", "Processor", &cpu),
                val("", "Memory", &format!("{} MB", sysg.get_mem_total())),
                val("", "Storage", &set.get_storage_total()),
                val("", "Screen", &format!("{} × {}", size.width.min(size.height), size.width.max(size.height))),
                h("Software"),
                val("", "Kernel", &sysg.get_kernel()),
                val("", "Architecture", arch),
                val("act:build", "Build number", &if b.number > 0 { format!("{} ({})", b.number, b.date) } else { format!("noxen-{}", crate::controller::VERSION) }),
                val("act:kind", "Kind of build", b.kind_name()),
                val("act:serial", "Serial number of the build", if b.serial.is_empty() { "Not reported" } else { &b.serial }),
                val("act:number", "NOXEN number", if crate::update::number().is_empty() { "Not reported" } else { crate::update::number() }),
                h("On the web"),
                act("act:site", "Website", "eyad-ayman.github.io", i.get_info_f()),
                act("act:web", "NOXEN OS", "eyad-ayman.github.io/noxen-os", i.get_info_f()),
                act("act:github", "Source code", "github.com/Eyad-Ayman/noxen-os", i.get_info_f()),
            ])
        }
        _ => (page.to_string(), vec![]),
    }
}

/// Mostra in cima alla pila la pagina giusta (a mano o generica)
// ---------- Settings > Storage: what uses the space ----------

/// One kind of data on the disk: (kind, label, bytes, detail)
struct UsageItem(&'static str, &'static str, u64, String);

struct Usage {
    used: u64,
    total: u64,
    items: Vec<UsageItem>,
}

fn plural_apps(n: usize) -> String {
    format!("{n} {}", if n == 1 { "app" } else { "apps" })
}

/// Slow (walks the home, asks the helper and apk): only on a thread
fn compute_usage() -> Usage {
    use crate::files;
    let home = files::home_of_uid(10000).unwrap_or_else(files::home);
    let (used, total) = files::disk_usage(&home).or_else(|| files::disk_usage(std::path::Path::new("/"))).unwrap_or((0, 0));
    let mut items = Vec::new();

    // Android apps: APK, data and media per app, from the helper
    let names: std::collections::HashMap<String, String> = sys::android_apps().into_iter().map(|(p, n, _)| (p, n)).collect();
    let apps: Vec<(String, u64)> = crate::art::sizes();
    let android: u64 = apps.iter().map(|a| a.1).sum();
    let detail = match apps.first() {
        Some((p, b)) => format!("{}, the largest is {} ({})", plural_apps(apps.len()), names.get(p).cloned().unwrap_or_else(|| p.clone()), files::human_size(*b)),
        None => "No mobile apps installed".into(),
    };
    items.push(UsageItem("android", "Mobile apps", android, detail));

    // Linux apps: their installed size as apk knows it
    let pkgs = crate::linux_apps::installed_pkgs();
    let linux = if pkgs.is_empty() {
        0
    } else {
        std::process::Command::new("apk")
            .args(["info", "-s"])
            .args(pkgs.iter().map(|(p, _)| p.as_str()))
            .output()
            .map(|o| files::parse_apk_sizes(&String::from_utf8_lossy(&o.stdout)))
            .unwrap_or(0)
    };
    let detail = if pkgs.is_empty() { "No Linux apps installed".to_string() } else { pkgs.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join(", ") };
    items.push(UsageItem("linux", "Linux apps", linux, detail));

    let hu = files::home_usage(&home);
    items.push(UsageItem("media", "Photos and videos", hu.media, "Pictures, camera and videos".into()));
    items.push(UsageItem("music", "Music", hu.music, "Songs and recordings".into()));
    items.push(UsageItem("docs", "Documents", hu.docs, "Documents and other files".into()));
    items.push(UsageItem("downloads", "Downloads", hu.downloads, "The Downloads folder".into()));
    let images = files::dir_size(std::path::Path::new("/var/lib/waydroid/images"));
    if images > 0 {
        items.push(UsageItem("images", "Old mobile apps system", images, "Not used any more: delete it in Mobile apps".into()));
    }

    // the rest of what is used: NOXEN OS itself, caches, app data
    let known: u64 = items.iter().map(|i| i.2).sum();
    items.push(UsageItem("system", "System", used.saturating_sub(known), "NOXEN OS, caches and app settings".into()));
    Usage { used, total, items }
}

fn demo_usage() -> Usage {
    const M: u64 = 1024 * 1024;
    let items = vec![
        UsageItem("android", "Mobile apps", 1240 * M, "6 apps, the largest is WhatsApp (412.0 MB)".into()),
        UsageItem("linux", "Linux apps", 96 * M, "Foot, Mousepad".into()),
        UsageItem("media", "Photos and videos", 702 * M, "Pictures, camera and videos".into()),
        UsageItem("music", "Music", 184 * M, "Songs and recordings".into()),
        UsageItem("docs", "Documents", 21 * M, "Documents and other files".into()),
        UsageItem("downloads", "Downloads", 58 * M, "The Downloads folder".into()),
        UsageItem("images", "Mobile apps system", 880 * M, "The mobile apps system images".into()),
        UsageItem("system", "System", 1129 * M, "NOXEN OS, caches and app settings".into()),
    ];
    Usage { used: items.iter().map(|i| i.2).sum(), total: 6010 * M, items }
}

fn push_storage(ui: &AppWindow, mut u: Usage) {
    use crate::files::human_size;
    let g = ui.global::<Settings>();
    let ic = ui.global::<Icons>();
    let total = u.total.max(1) as f32;
    // biggest first; System stays last, it is what is left
    u.items.sort_by(|a, b| (a.0 == "system").cmp(&(b.0 == "system")).then(b.2.cmp(&a.2)));
    let mut start = 0.0f32;
    let rows: Vec<StorageRow> = u
        .items
        .iter()
        .map(|i| {
            let frac = i.2 as f32 / total;
            let (icon, hue) = match i.0 {
                "android" => (ic.get_android_f(), 0),
                "linux" => (ic.get_apps_f(), 1),
                "media" => (ic.get_picture_f(), 2),
                "music" => (ic.get_music_f(), 3),
                "docs" => (ic.get_doc_f(), 4),
                "downloads" => (ic.get_download_f(), 5),
                "images" => (ic.get_disk_f(), 6),
                _ => (ic.get_phone_device_f(), 7),
            };
            let r = StorageRow { label: i.1.into(), size: human_size(i.2).into(), detail: i.3.clone().into(), frac, start, icon, hue };
            start += frac;
            r
        })
        .collect();
    g.set_storage_top(rows.iter().map(|r| r.frac).fold(0.0, f32::max));
    g.set_storage_rows(model(rows));
    if u.total > 0 {
        g.set_storage_used(human_size(u.used).into());
        g.set_storage_total(human_size(u.total).into());
        g.set_storage_ratio(u.used as f32 / total);
        g.set_storage_free(format!("{} free", human_size(u.total.saturating_sub(u.used))).into());
    }
    g.set_storage_busy(false);
}

/// Opens with the Storage page: the wheel turns while a thread measures
pub fn storage_scan(ui: &AppWindow, st: &State) {
    let g = ui.global::<Settings>();
    if g.get_storage_busy() {
        return;
    }
    if !st.live {
        push_storage(ui, demo_usage());
        return;
    }
    g.set_storage_busy(true);
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let u = compute_usage();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                push_storage(&ui, u);
            }
        });
    });
}

fn show(ui: &AppWindow, st: &State) {
    let top = STACK.with(|s| s.borrow().last().cloned());
    let g = ui.global::<Settings>();
    g.set_section(STACK.with(|s| s.borrow().first().cloned()).unwrap_or_default().into());
    match top {
        None => g.set_page("".into()),
        Some(p) if CUSTOM.contains(&p.as_str()) => {
            g.set_page(p.clone().into());
            if !st.live && p == "storage" {
                storage_scan(ui, st);
            }
            if st.live {
                match p.as_str() {
                    "wifi" => scan(ui, None),
                    "storage" => storage_scan(ui, st),
                    _ => {}
                }
            }
        }
        Some(p) => {
            // the list once when the page opens: an empty answer (no device
            // known yet) asked again at every refresh, a dozen times a second
            // without end (14/12)
            if st.live && p == "devices" && !BT_ASKED.with(|b| b.get()) && st.toggle_on("bt") {
                BT_ASKED.with(|b| b.set(true));
                bt_job(ui, || None);
            }
            if p != "devices" {
                BT_ASKED.with(|b| b.set(false));
            }
            if st.live && p == "wififirst" && !WIFI_ASKED.with(|b| b.replace(true)) {
                crate::flow::load_known();
            }
            if p != "trash" {
                TRASH_ARMED.with(|b| b.set(false));
            }
            if p != "wififirst" {
                WIFI_ASKED.with(|b| b.set(false));
            }
            if p != "backup" {
                RESTORE_ARMED.with(|r| *r.borrow_mut() = None);
            }
            monitor_timer(p == "monitor");
            let (title, rows) = build(ui, st, &p);
            g.set_title(crate::system::dev_text(&crate::i18n::tr(&title)).into());
            g.set_rows(model(rows));
            g.set_about_on(p == "about");
            g.set_page("gen".into());
        }
    }
}

/// Redraws the open page from a handler that already holds the state
pub fn reshow(ui: &AppWindow, st: &State) {
    show(ui, st);
}

pub fn refresh(ui: &AppWindow) {
    if let Some(st) = shared() {
        if let Ok(s) = st.try_borrow() {
            crate::wm::apply_prefs(ui, &s.store.data.prefs);
            show(ui, &s);
        }
    }
}

/// The same, only while this page is the one shown
pub fn refresh_if(ui: &AppWindow, page: &str) {
    if ui.global::<Shell>().get_app_id() == "settings" && STACK.with(|s| s.borrow().last().is_some_and(|p| p == page)) {
        refresh(ui);
    }
}

/// Apre una pagina dall'esterno (per esempio Info app)
pub fn push_page(ui: &AppWindow, st: &State, page: &str) {
    STACK.with(|s| s.borrow_mut().push(page.to_string()));
    show(ui, st);
}

/// Pages made of generated rows: their rows are searched one by one
// (the Lab pages that read processes, logs or the network are found by
// their titles on the Lab page: built on every letter typed they would lag)
const GEN_PAGES: [&str; 53] = ["newtablet", "exam", "recorder", "guest", "smooth", "rescue", "motion", "blackbox", "looks", "whatsnew", "tools", "link", "downs", "own", "frame", "memweek", "muted", "testing", "appuse", "study", "spaces", "rules", "leave", "hidden", "kids", "wifisignal", "lab", "lab_visual", "lab_ui", "lab_kernel", "themes", "multitask", "speed", "network", "devices", "apps", "notifications", "display", "nightlight", "security", "lockscreen", "location", "system", "gestures", "datetime", "reset", "developer", "about", "a11y", "health", "backup", "focus", "monitor"];
/// Hand-made pages: searched by title and these words
const CUSTOM_INDEX: [(&str, &str, &str); 12] = [
    ("wifi", "Wi-Fi", "internet wireless network password connect"),
    ("sound", "Sound & vibration", "volume ringtone ringer vibrate vibration silent mute sounds"),
    ("battery", "Battery", "charge charging level power percentage saver"),
    ("storage", "Storage", "disk space files memory free"),
    ("android", "Mobile apps", "android art apk"),
    ("update", "System update", "ota version update upgrade"),
    ("multitask", "Multitasking & desktop", "split view slide over desktop dex windows taskbar keyboard mouse dock recent widgets glass snap"),
    ("speed", "Speed & performance", "turbo fast speed balanced battery saver lite performance meter fps memory ram clean free"),
    ("style", "Wallpaper & home", "labels names widget home theme dark light colors colour icons wallpaper grid background"),
    ("display", "Display & touch", "brightness adaptive screen timeout navigation buttons gestures sleep rotate rotation night frame rate fps refresh hz smooth"),
    ("datetime", "Date & time", "clock time zone date hour"),
    ("keyboard", "Keyboard", "typing vibration popup keys input"),
];


pub fn search(ui: &AppWindow, st: &State, q: &str) -> Vec<SRow> {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return vec![];
    }
    let i = ui.global::<Icons>();
    let has = |s: &str| s.to_lowercase().contains(&q);
    let mut out: Vec<SRow> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (page, title, words) in CUSTOM_INDEX {
        if has(title) || words.split(' ').any(|w| w.starts_with(&q) || has(w)) {
            if seen.insert(title.to_string()) {
                out.push(nav(&format!("nav:{page}"), title, "Settings", i.get_search()));
            }
        }
    }
    for page in GEN_PAGES {
        let (ptitle, rows) = build(ui, st, page);
        if has(&ptitle) && seen.insert(ptitle.clone()) {
            out.push(nav(&format!("nav:{page}"), &ptitle, "Settings", i.get_search()));
        }
        for r in rows.iter().filter(|r| r.kind != 0 && !r.title.is_empty()) {
            if (has(&r.title) || has(&r.subtitle)) && seen.insert(format!("{page}/{}", r.title)) {
                // A sub page link opens that page, anything else opens the page holding it
                let key = if r.key.starts_with("nav:") { r.key.to_string() } else { format!("nav:{page}") };
                out.push(nav(&key, &r.title, &ptitle, i.get_search()));
            }
        }
        if out.len() >= 30 {
            break;
        }
    }
    out.truncate(30);
    out
}

/// Jump to a page from code that may already hold the shared state (no
/// callback: invoking open_page there borrowed the state twice and the shell
/// crashed on opening Settings in 0.4.88). Only for "" and custom pages
pub fn go(ui: &AppWindow, page: &str) {
    STACK.with(|k| *k.borrow_mut() = if page.is_empty() { vec![] } else { vec![page.to_string()] });
    ui.global::<Settings>().set_page(page.into());
}

fn perm_row(key: &str, label: &str, hint: &str, on: bool) -> crate::OptRow {
    crate::OptRow { key: key.into(), label: label.into(), hint: hint.into(), kind: 0, on, choices: slint::ModelRc::default(), sel: 0 }
}

/// The permissions of the app on the App info page: a Linux app's camera,
/// microphone and network, what an Android app asks for. The sandbox the app
/// starts in keeps them
fn app_perms(ui: &AppWindow, id: &str) {
    let set = ui.global::<Settings>();
    let rows: Vec<crate::OptRow> = crate::perms::of(id).into_iter().map(|(k, name, hint)| perm_row(k, name, hint, crate::perms::allowed(id, k))).collect();
    set.set_info_perm_note(if rows.is_empty() { "" } else { "A change counts the next time the app starts" }.into());
    set.set_info_perms(slint::ModelRc::new(slint::VecModel::from(rows)));
}

/// The name this device goes by: About, Bluetooth, the network
pub fn device_name(st: &State) -> String {
    st.store.data.prefs.get("devname").cloned().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| crate::system::dev_text("NOXEN phone"))
}

/// Letters, digits, spaces and . _ - only, 30 at most: what a hostname and
/// a Bluetooth name both take (the helper checks it again)
fn clean_name(t: &str) -> String {
    let s: String = t.trim().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-')).take(30).collect();
    s.trim().to_string()
}

pub fn wire(ui: &AppWindow, st: &Shared) {
    // the language chosen in Settings > System > Language
    if let Ok(s) = st.try_borrow() {
        if let Some(l) = s.store.data.prefs.get("lang") {
            crate::i18n::set(l);
            ui.global::<Sys>().set_dev(crate::system::dev_word_tr().into());
            ui.global::<Sys>().set_rtl(crate::i18n::rtl());
        }
    }
    ui.global::<Settings>().on_info_perm(|key, on| {
        let Some(ui) = crate::controller::ui_handle() else { return };
        let set = ui.global::<Settings>();
        let id = set.get_info_id().to_string();
        crate::perms::set(&id, key.as_str(), on);
        app_perms(&ui, &id);
    });
    ui.global::<Settings>().on_name_done({
        let w = ui.as_weak();
        move |t| {
            let Some(ui) = w.upgrade() else { return };
            let Some(st) = shared() else { return };
            let list = NAME_LIST.with(|n| std::mem::take(&mut *n.borrow_mut()));
            if list == "inside" {
                ui.global::<Settings>().set_name_open(false);
                if t.trim().chars().count() >= 3 {
                    look_for("inside", t.to_string());
                } else {
                    toast(&ui, "Three letters or more");
                }
                return;
            }
            if !list.is_empty() {
                let r = match st.try_borrow_mut() {
                    Ok(_) if list == "codes" => crate::more::account_add(&t),
                    Ok(mut s) => crate::lists::add(&mut s, &list, &t),
                    Err(_) => return,
                };
                match r {
                    Ok(()) => ui.global::<Settings>().set_name_open(false),
                    // the box stays open with what was typed
                    Err(e) => {
                        NAME_LIST.with(|n| *n.borrow_mut() = list);
                        toast(&ui, e);
                    }
                }
                refresh(&ui);
                return;
            }
            // the same box writes the emergency information
            if NAME_SOS.with(|n| n.replace(false)) {
                ui.global::<Settings>().set_name_open(false);
                if let Ok(mut s) = st.try_borrow_mut() {
                    s.store.data.prefs.insert("sos_text".into(), t.trim().chars().take(300).collect());
                    s.store.save();
                }
                refresh(&ui);
                return;
            }
            let name = clean_name(&t);
            if name.is_empty() {
                toast(&ui, "Letters and numbers only");
                return;
            }
            ui.global::<Settings>().set_name_open(false);
            let live = {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                s.store.data.prefs.insert("devname".into(), name.clone());
                s.store.save();
                s.live
            };
            if live {
                let n = name.clone();
                std::thread::spawn(move || {
                    crate::system::helper(&["devname", &n]);
                });
            }
            refresh(&ui);
            toast(&ui, &format!("This device is now {name}"));
        }
    });
    ui.global::<Settings>().on_choice_picked({
        let w = ui.as_weak();
        move |k, i| {
            let Some(ui) = w.upgrade() else { return };
            let Some(st) = shared() else { return };
            let mut s = st.borrow_mut();
            let list = opt_list(&k);
            if let Some(v) = list.get(i as usize) {
                opt_picked(&ui, &mut s, &k, v);
            }
            ui.global::<Settings>().set_choice_open(false);
            show(&ui, &s);
        }
    });
    let s = ui.global::<Settings>();
    apply_lock(ui, &st.borrow());
    apply_grid(ui, &st.borrow());
    #[cfg(feature = "native")]
    crate::vault::start();
    ui.global::<Sys>().on_pin_wrong(crate::extra::wrong_code);
    ui.global::<Sys>().on_lock_check(|code| {
        if crate::extra::must_wait() {
            return false;
        }
        if crate::controller::ui_handle().is_some_and(|ui| crate::guard::second_pin(&ui, code.as_str())) {
            crate::extra::right_code();
            return true;
        }
        let ok = lock_check(code.as_str());
        if ok {
            crate::extra::right_code();
        }
        // the PIN's length, learnt at the first right code (locks set before
        // 0.6.35): from then on the keypad unlocks at the last digit, no OK
        if ok && code.chars().all(|c| c.is_ascii_digit()) {
            if let Some(st) = shared() {
                if let Ok(mut st) = st.try_borrow_mut() {
                    if lock_type(&st) == 1 && !st.store.data.prefs.contains_key("lock_len") {
                        st.store.data.prefs.insert("lock_len".into(), code.chars().count().to_string());
                        st.store.save();
                        if let Some(ui) = crate::controller::ui_handle() {
                            ui.global::<Sys>().set_lock_len(code.chars().count() as i32);
                        }
                    }
                }
            }
        }
        ok
    });
    fn lock_check(code: &str) -> bool {
        let Some(st) = shared() else { return false };
        // The vault knows the code: its key opens with it and with nothing
        // else, and that also opens the saved passwords for this session
        #[cfg(feature = "native")]
        if crate::vault::has_pin() {
            return crate::vault::check_pin(code);
        }
        let Ok(mut st) = st.try_borrow_mut() else { return false };
        let kept = st.store.data.prefs.get("lock_hash").cloned();
        // the vault file is gone (storage cleaned by hand) while the lock
        // says it lives there: no code could ever be right. The phone opens,
        // the passwords it held are lost with it
        if kept.as_deref() == Some("vault") {
            eprintln!("lock: the vault is missing, the screen lock cannot be checked");
            return true;
        }
        let ok = kept.is_some_and(|h| h == lock_hash(code));
        // a lock from 0.6.34 or older (a plain hash of the code in the
        // preferences): moved into the vault at the first right code
        #[cfg(feature = "native")]
        if ok && crate::vault::unlocked() && crate::vault::set_pin(Some(code)) {
            st.store.data.prefs.insert("lock_hash".into(), "vault".into());
            st.store.save();
        }
        ok
    }
    s.on_lock_verified(with!(ui, st, |ui, s| {
        let kind = LOCK_NEXT.with(|n| n.get());
        lock_choose(&ui, &mut s, kind);
        show(&ui, &s);
    }));
    s.on_lock_set(with!(ui, st, |ui, s, kind, code| {
        s.store.data.prefs.insert("lock_type".into(), kind.to_string());
        // how many digits: the keypad unlocks as soon as the last one is typed
        if kind == 1 {
            s.store.data.prefs.insert("lock_len".into(), code.chars().count().to_string());
        } else {
            s.store.data.prefs.remove("lock_len");
        }
        // the code goes into the vault (it wraps the key of the saved
        // passwords); only where there is none, the old salted hash
        #[cfg(feature = "native")]
        let in_vault = crate::vault::unlocked() && crate::vault::set_pin(Some(code.as_str()));
        #[cfg(not(feature = "native"))]
        let in_vault = false;
        s.store.data.prefs.insert("lock_hash".into(), if in_vault { "vault".into() } else { lock_hash(code.as_str()) });
        s.store.save();
        apply_lock(&ui, &s);
        toast(&ui, if kind == 1 { "PIN set" } else { "Pattern set" });
        show(&ui, &s);
    }));
    s.on_search(with!(ui, st, |ui, s, q| {
        let hits = search(&ui, &s, &q);
        ui.global::<Settings>().set_hits(model(hits));
    }));
    s.set_timezone(if st.borrow().live { sys::timezone() } else { "Europe/Rome".into() }.into());
    // frame rate cap in the renderer, from the saved choice
    apply_frame_rate(ui, &st.borrow());
    // Auto-rotate on the Display page: only with a sensor that has a driver
    ui.global::<Sys>().set_has_accel(!st.borrow().live || hw().accel);
    #[cfg(feature = "native")]
    ui.global::<Sys>().set_has_nav_keys(!st.borrow().live || crate::keys::has_nav_keys());

    s.on_storage_scan(with!(ui, st, |ui, s| {
        storage_scan(&ui, &s);
    }));
    s.on_open_page(with!(ui, st, |ui, s, page| {
        STACK.with(|k| *k.borrow_mut() = if page.is_empty() { vec![] } else { vec![page.to_string()] });
        ERASE_ARMED.with(|e| e.set(false));
        show(&ui, &s);
        if page.as_str() == "display" {
            apply_frame_rate(&ui, &s);
        }
        if page.as_str() == "update" {
            crate::updates::opened(&ui);
        }
        if page.as_str() == "battery" {
            // the app list fills in once the page has slid in, with a wheel
            // meanwhile, instead of jumping in at the next battery reading
            ui.global::<Sys>().set_bat_ready(false);
            let w = ui.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(380), move || {
                if let Some(ui) = w.upgrade() {
                    crate::ctl_battery::push(&ui);
                }
            });
        }
    }));
    s.on_back(with!(ui, st, |ui, s| {
        STACK.with(|k| {
            k.borrow_mut().pop();
        });
        show(&ui, &s);
    }));
    s.on_row_clicked(with!(ui, st, |ui, s, key| {
        let key = key.to_string();
        if let Some(p) = key.strip_prefix("nav:") {
            push_page(&ui, &s, p);
        } else if let Some(k) = key.strip_prefix("pl:") {
            if s.live || matches!(k, "colours" | "frame" | "desks") {
                let k = k.to_string();
                // after this handler: it holds the state
                slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                    if let Some(ui) = crate::controller::ui_handle() {
                        crate::plus::act(&ui, &k);
                    }
                });
            }
        } else if let Some(i) = key.strip_prefix("fps:") {
            // Settings > Display > Frame rate (index into the choices shown)
            if let Some(f) = i.parse::<usize>().ok().and_then(|i| fps_options().get(i).copied()) {
                s.store.data.prefs.insert("frame_rate".into(), f.to_string());
                s.store.save();
                apply_frame_rate(&ui, &s);
            }
        } else if let Some(m) = key.strip_prefix("speed:") {
            // NOXEN speed modes
            if let Ok(m) = m.parse::<i32>() {
                drop(s);
                ui.global::<crate::Perf>().invoke_set_mode(m);
                refresh(&ui);
                return;
            }
        } else if key == "act:hz" {
            drop(s);
            faster_touch(&ui);
        } else if key == "act:clean" {
            drop(s);
            ui.global::<crate::Perf>().invoke_clean_ram();
            let w = ui.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(2200), move || {
                if let Some(ui) = w.upgrade() {
                    refresh(&ui);
                }
            });
            refresh(&ui);
            return;
        } else if let Some(id) = key.strip_prefix("app:") {
            // a NOXEN app: its own options and info page
            if crate::controller::SYSTEM_APPS.iter().any(|a| a.0 == id) {
                drop(s);
                crate::ctl_appopts::show(&ui, id);
                return;
            }
            let Some((_, name, android, _)) = catalog().into_iter().find(|(a, _, _, _)| a == id) else { return };
            let set = ui.global::<Settings>();
            set.set_info_id(id.into());
            set.set_info_name(name.into());
            set.set_info_android(android);
            set.set_info_kind((if android { "Mobile app" } else if id.starts_with("linux.") { "Linux app" } else { "System app" }).into());
            set.set_info_glyph(glyph(&ui, id));
            app_perms(&ui, id);
            push_page(&ui, &s, "appinfo");
        } else if let Some(k) = key.strip_prefix("th:") {
            crate::themes::act(&ui, &mut s, k);
            show(&ui, &s);
        } else if let Some(k) = key.strip_prefix("opt:") {
            // a list to choose from, as a sheet (was: tap to cycle)
            let list = opt_list(k);
            if !list.is_empty() {
                let cur = opt(&s, k);
                let g = ui.global::<Settings>();
                g.set_choice_key(k.into());
                g.set_choice_title(crate::i18n::tr(opt_title(k)).into());
                g.set_choice_cur(list.iter().position(|x| *x == cur).map(|p| p as i32).unwrap_or(-1));
                g.set_choice_items(slint::ModelRc::new(slint::VecModel::from(list.into_iter().map(slint::SharedString::from).collect::<Vec<_>>())));
                g.set_choice_open(true);
            }
        } else if key == "act:backup" {
            if s.live && !busy_now() {
                busy_then("act:backup", || {
                    Some(match crate::care::backup("") {
                        Ok(_) => "Backup saved in Documents, NOXEN Backups".to_string(),
                        Err(e) => format!("{}: {e}", crate::i18n::tr("Backup failed")),
                    })
                });
            }
        } else if let Some(g) = key.strip_prefix("gov:") {
            if s.live && !busy_now() {
                let g = g.to_string();
                busy_while(&key, move || {
                    sys::helper(&["governor", &g]);
                });
            }
        } else if let Some(g) = key.strip_prefix("io:") {
            if s.live && !busy_now() {
                let g = g.to_string();
                busy_while(&key, move || {
                    sys::helper(&["iosched", &g]);
                });
            }
        } else if key == "act:ping" {
            if s.live && !busy_now() {
                busy_then("act:ping", || {
                    let r = crate::lab::ping_router();
                    if let Ok(mut p) = PING.lock() {
                        *p = r;
                    }
                    None
                });
            }
        } else if key == "act:applock" {
            if STACK.with(|k| k.borrow().last().map(|p| p != "applock").unwrap_or(true)) {
                push_page(&ui, &s, "applock");
            }
            if lock_type(&s) != 0 && !crate::guard::page_open() {
                crate::guard::ask_page(&ui);
            }
        } else if let Some(n) = key.strip_prefix("space:").and_then(|n| n.parse::<usize>().ok()) {
            crate::flow::open_space(n);
            slint::Timer::single_shot(std::time::Duration::from_millis(120), || {
                if let Some(ui) = crate::controller::ui_handle() {
                    refresh(&ui);
                }
            });
        } else if let Some(n) = key.strip_prefix("spsave:").and_then(|n| n.parse::<usize>().ok()) {
            crate::flow::save_space(&ui, &mut s, n);
            show(&ui, &s);
        } else if let Some(n) = key.strip_prefix("gset:").and_then(|n| n.parse::<usize>().ok()) {
            crate::flow::use_set(&mut s, n);
            crate::wm::apply_prefs(&ui, &s.store.data.prefs);
            show(&ui, &s);
        } else if let Some(u) = key.strip_prefix("wfirst:") {
            if s.live && !busy_now() {
                let u = u.to_string();
                busy_then(&key, move || crate::flow::set_first(&u));
            }
        } else if matches!(key.as_str(), "act:sortname" | "act:sortcolour") {
            crate::extra::home_sort(&ui, &mut s, key == "act:sortcolour");
            toast(&ui, "Done");
        } else if key == "act:homekeep" {
            let ok = crate::extra::home_keep(&mut s);
            toast(&ui, if ok { "Kept" } else { "Couldn't keep it" });
            show(&ui, &s);
        } else if key == "act:homeback" {
            let ok = crate::extra::home_back(&ui, &mut s);
            toast(&ui, if ok { "Done" } else { "No home kept yet" });
        } else if key == "act:rulesout" {
            let ok = crate::extra::rules_out(&s.store.data.prefs).is_ok();
            toast(&ui, if ok { "Saved in Documents, NOXEN Rules.txt" } else { "Couldn't write the file" });
        } else if key == "act:rulesin" {
            let n = crate::extra::rules_in(&mut s);
            toast(&ui, if n.is_some() { "Done" } else { "No NOXEN Rules.txt in Documents" });
            show(&ui, &s);
        } else if key == "act:routine" {
            crate::nx::run("routine");
        } else if let Some(m) = key.strip_prefix("mus:").and_then(|m| m.parse::<u64>().ok()) {
            crate::extra::stop_music_in(m);
            show(&ui, &s);
        } else if let Some(k) = key.strip_prefix("card:") {
            match k {
                "show" => crate::more::card_open(true),
                k => crate::more::card_done(&mut s, k == "yes"),
            }
            show(&ui, &s);
        } else if let Some(n) = key.strip_prefix("code:") {
            match crate::more::account_code(n) {
                Some((c, left)) => {
                    crate::controller::clip_copied(&c);
                    toast(&ui, &format!("{c}: copied, good for {left} s"));
                }
                None => toast(&ui, "Unlock the tablet with its PIN first"),
            }
        } else if let Some(n) = key.strip_prefix("codedel:") {
            if CODE_ARMED.with(|c| c.replace(n.to_string())) == n {
                CODE_ARMED.with(|c| c.borrow_mut().clear());
                let ok = crate::more::account_drop(n);
                toast(&ui, if ok { "Removed" } else { "Unlock the tablet with its PIN first" });
            }
            show(&ui, &s);
        } else if key == "act:cardspeed" {
            if s.live && !busy_now() {
                busy_then("act:cardspeed", || Some(crate::more::card_speed()));
            }
        } else if key == "act:newpass" {
            match crate::extra::password() {
                Some(p) => {
                    crate::controller::clip_copied(&p);
                    toast(&ui, "The password is in the keyboard's clipboard");
                }
                None => toast(&ui, "No random numbers from the system"),
            }
        } else if key == "act:netspeed" {
            #[cfg(feature = "native")]
            if s.live && !busy_now() {
                busy_then("act:netspeed", || Some(crate::extra::net_speed().unwrap_or_else(|e| e)));
            }
        } else if let Some(kind) = key.strip_prefix("act:").filter(|k| matches!(*k, "copies" | "bigfiles" | "folders" | "alike" | "sortdl" | "sysfiles")) {
            look_for(kind, String::new());
        } else if key == "act:hiddenpage" {
            // after this handler: it reads the state
            slint::Timer::single_shot(std::time::Duration::ZERO, || {
                if let Some(ui) = crate::controller::ui_handle() {
                    crate::nx::open_hidden(&ui);
                }
            });
        } else if key == "act:trashempty" {
            if TRASH_ARMED.with(|t| t.replace(true)) {
                TRASH_ARMED.with(|t| t.set(false));
                if s.live && !busy_now() {
                    busy_then("act:trashempty", || {
                        let b = crate::trash::size();
                        crate::trash::empty();
                        Some(format!("{} {}", crate::files::human_size(b.saturating_sub(crate::trash::size())), crate::i18n::tr("freed")))
                    });
                }
            }
            show(&ui, &s);
        } else if let Some(id) = key.strip_prefix("tr:").and_then(|n| n.parse::<u64>().ok()) {
            if s.live && !busy_now() {
                busy_then(&key, move || {
                    Some(match crate::trash::restore(id) {
                        Ok(p) => {
                            let _ = slint::invoke_from_event_loop(crate::ctl_files::reload);
                            format!("{}: {}", crate::i18n::tr("Back in"), p.parent().map(|d| d.display().to_string()).unwrap_or_default())
                        }
                        Err(e) => crate::i18n::tr(&e),
                    })
                });
            }
        } else if key == "act:donelog" {
            crate::flow::forget_logs();
            show(&ui, &s);
        } else if key == "act:private" {
            push_page(&ui, &s, "private");
            if lock_type(&s) != 0 && !crate::guard::page_open() {
                crate::guard::ask_page(&ui);
            }
        } else if let Some(f) = key.strip_prefix("pf:") {
            #[cfg(feature = "native")]
            if s.live && !busy_now() && (lock_type(&s) == 0 || crate::guard::page_open()) {
                let f = f.to_string();
                busy_then(&key, move || {
                    Some(match crate::private::take_out(&f) {
                        Ok(p) => format!("{}: {}", crate::i18n::tr("Back in"), p.parent().map(|d| d.display().to_string()).unwrap_or_default()),
                        Err(e) => e,
                    })
                });
            }
            #[cfg(not(feature = "native"))]
            let _ = f;
        } else if key == "act:histclear" {
            crate::daily::forget();
            show(&ui, &s);
        } else if key == "act:clipclear" {
            crate::controller::clip_forget();
            toast(&ui, "Copied text cleared");
        } else if key == "act:filescheck" {
            if s.live && !busy_now() {
                busy_then("act:filescheck", || {
                    let r = crate::guard::check_files();
                    if let Ok(mut p) = FILES_CHECK.lock() {
                        *p = r;
                    }
                    None
                });
            }
        } else if key == "act:torecovery" {
            ui.global::<Shell>().set_powering("reboot".into());
            std::thread::spawn(|| { crate::system::helper(&["power", "recovery"]); });
        } else if key == "act:labreset" {
            for k in LAB_PREFS {
                s.store.data.prefs.remove(k);
            }
            s.store.data.prefs.remove("lab_psi");
            s.store.save();
            lab_apply(&ui, &s);
            if s.live {
                // the speed mode sets the governor again; the storage back to none
                let mode = std::fs::read_to_string("/var/lib/noxen/speed-mode").unwrap_or_default().trim().to_string();
                let mode = if mode.is_empty() { "balanced".to_string() } else { mode };
                busy_then("act:labreset", move || {
                    sys::helper(&["speed", &mode]);
                    sys::helper(&["iosched", "none"]);
                    Some("Advanced Lab back to defaults".to_string())
                });
            } else {
                toast(&ui, "Advanced Lab back to defaults");
                show(&ui, &s);
            }
        } else if key == "act:report" {
            if s.live && !busy_now() {
                busy_then("act:report", || {
                    Some(match crate::care::report() {
                        Ok(_) => "Report saved in Documents, NOXEN Backups".to_string(),
                        Err(e) => format!("{}: {e}", crate::i18n::tr("Report failed")),
                    })
                });
            }
        } else if key == "act:restartshell" {
            if s.live {
                s.store.save();
                toast(&ui, "Restarting the interface…");
                slint::Timer::single_shot(std::time::Duration::from_millis(700), || crate::care::restart_interface());
            }
        } else if let Some(n) = key.strip_prefix("rst:").and_then(|n| n.parse::<usize>().ok()) {
            if RESTORE_ARMED.with(|r| *r.borrow()) != Some(n) {
                RESTORE_ARMED.with(|r| *r.borrow_mut() = Some(n));
                show(&ui, &s);
            } else if s.live {
                RESTORE_ARMED.with(|r| *r.borrow_mut() = None);
                if let Some((file, _)) = crate::care::backups().into_iter().nth(n) {
                    match crate::care::restore(&file) {
                        Ok(_) => {
                            // the restored data is read at the next start: no
                            // save from this one may write over it
                            toast(&ui, "Restored: the interface restarts");
                            slint::Timer::single_shot(std::time::Duration::from_millis(900), || crate::care::restart_interface());
                        }
                        Err(e) => {
                            toast(&ui, &format!("{}: {}", crate::i18n::tr("Nothing changed"), crate::i18n::tr(&e)));
                            show(&ui, &s);
                        }
                    }
                }
            }
        } else if let Some(m) = key.strip_prefix("focus:").and_then(|m| m.parse::<u64>().ok()) {
            drop(s);
            slint::Timer::single_shot(std::time::Duration::ZERO, move || focus_start(m));
            return;
        } else if key == "act:focusstop" {
            drop(s);
            slint::Timer::single_shot(std::time::Duration::ZERO, || focus_end(false));
            return;
        } else if key == "act:kind" {
            let says = crate::update::build().kind_says();
            if !says.is_empty() {
                toast(&ui, says);
            }
        } else if key == "act:number" || key == "act:serial" {
            let n = if key == "act:serial" { crate::update::build().serial.as_str() } else { crate::update::number() };
            if !n.is_empty() {
                crate::controller::clip_copied(n);
                toast(&ui, "Copied");
            }
        } else if ["act:web", "act:github", "act:site"].contains(&&*key) {
            let url = match &*key {
                "act:web" => "https://eyad-ayman.github.io/noxen-os/",
                "act:site" => "https://eyad-ayman.github.io/",
                _ => "https://github.com/Eyad-Ayman/noxen-os",
            };
            toast(&ui, url.trim_start_matches("https://").trim_end_matches('/'));
            // after this handler: opening the browser takes the shell state,
            // which Settings holds right now (it restarted the shell, 14/12)
            let w = ui.as_weak();
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                if let Some(ui) = w.upgrade() {
                    crate::ctl_wl::open_url(&ui, url);
                }
            });
        } else if key == "act:team" {
            TEAM_OPEN.with(|t| t.set(!t.get()));
            let w = ui.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(0), move || {
                if let Some(ui) = w.upgrade() {
                    refresh(&ui);
                }
            });
        } else if key == "act:askpin" {
            if lock_type(&s) != 0 && !crate::guard::page_open() {
                crate::guard::ask_page(&ui);
            }
        } else if let Some(k) = key.strip_prefix("lsadd:") {
            let (k, what) = match crate::lists::KINDS.iter().find(|x| x.0 == k) {
                Some((k, _, what, _)) => (*k, *what),
                None if k == "inside" => ("inside", "Words to look for"),
                None if k == "codes" => ("codes", "Name = the secret letters"),
                None => return,
            };
            ask_line(&ui, k, what);
        } else if let Some((k, n)) = key.strip_prefix("lsdel:").and_then(|x| x.split_once(':')) {
            if let Some(line) = n.parse().ok().and_then(|n| crate::lists::remove(&mut s, k, n)) {
                let k = k.to_string();
                crate::flow::offer(&ui, if k == "tasks" { "Done" } else { "Removed" }, move |ui| {
                    if let Some(st) = shared() {
                        if let Ok(mut s) = st.try_borrow_mut() {
                            let _ = crate::lists::add(&mut s, &k, &line.replacen('=', " = ", 1));
                        }
                    }
                    refresh(ui);
                });
            }
            show(&ui, &s);
        } else if key == "act:sos" {
            NAME_LIST.with(|n| n.borrow_mut().clear());
            NAME_SOS.with(|n| n.set(true));
            let g = ui.global::<Settings>();
            g.set_name_title(crate::i18n::tr("Emergency info").into());
            g.set_name_text(s.store.data.prefs.get("sos_text").cloned().unwrap_or_default().into());
            g.set_name_open(true);
        } else if key == "act:devname" {
            NAME_LIST.with(|n| n.borrow_mut().clear());
            NAME_SOS.with(|n| n.set(false));
            let g = ui.global::<Settings>();
            g.set_name_title(crate::i18n::tr("Device name").into());
            g.set_name_text(device_name(&s).into());
            g.set_name_open(true);
        } else if key == "act:build" {
            let n = BUILD_TAPS.with(|b| {
                b.set(b.get() + 1);
                b.get()
            });
            if pb(&s, "dev", false) {
                toast(&ui, "Developer options are already on");
            } else if n >= 7 {
                s.store.data.prefs.insert("dev".into(), "1".into());
                s.store.save();
                toast(&ui, "Developer options are on, in Settings > System");
            } else if n >= 3 {
                toast(&ui, &format!("{} more taps to enable developer options", 7 - n));
            }
        } else if key == "act:faceset" {
            #[cfg(feature = "native")]
            if s.live && !busy_now() {
                ui.global::<Settings>().set_busy_key("act:faceset".into());
                crate::face::enroll(crate::ctl_rotate::current(), |ok| {
                    if let Some(ui) = crate::controller::ui_handle() {
                        ui.global::<Settings>().set_busy_key("".into());
                        toast(&ui, if ok { "Face saved: it opens the lock from now on" } else { "No face seen: hold the tablet in front of you, in good light, and try again" });
                        refresh(&ui);
                    }
                });
            }
        } else if key == "act:faceforget" {
            #[cfg(feature = "native")]
            crate::face::forget();
            toast(&ui, "Face removed");
        } else if key == "act:wifirestart" {
            if s.live && !busy_now() {
                busy_then("act:wifirestart", || {
                    Some(if sys::helper(&["wifi-restart"]) { "Wi-Fi restarted" } else { crate::system::dev_str("Wi-Fi did not come back: restart the phone") }.to_string())
                });
            }
        } else if let Some(v) = key.strip_prefix("navbtn:") {
            // the pref callback borrows the state: after this handler is done
            let v: i32 = v.parse().unwrap_or(0);
            let w = ui.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(0), move || {
                if let Some(ui) = w.upgrade() {
                    ui.global::<Sys>().invoke_pref("nav_buttons".into(), v);
                    refresh(&ui);
                }
            });
        } else if key == "act:btforget" {
            BT_FORGET.with(|f| f.set(!f.get()));
            show(&ui, &s);
        } else if key == "act:tz" {
            // the time zone picker over everything (Clock's city list, all zones)
            drop(s);
            crate::ctl_clock::open_zone_picker(&ui);
        } else if key == "act:setdt" {
            // the first-start date and time pickers, Done applies
            let now = chrono::Local::now();
            let g = ui.global::<crate::Setup>();
            use chrono::{Datelike, Timelike};
            g.set_year(now.year());
            g.set_month(now.month() as i32);
            g.set_day(now.day() as i32);
            g.set_hour(now.hour() as i32);
            g.set_minute(now.minute() as i32);
            g.invoke_month_changed(now.year(), now.month() as i32);
            g.set_editing(true);
            g.set_step(1);
            g.set_show(true);
        } else if key == "act:btscan" {
            if s.live && !BT_SCANNING.with(|b| b.replace(true)) {
                show(&ui, &s);
                drop(s);
                bt_scan(&ui);
            }
        } else if key == "act:resetnet" {
            BT.with(|b| b.borrow_mut().clear());
            if s.live {
                if !busy_now() {
                    busy_then("act:resetnet", || {
                        sys::helper(&["netreset"]);
                        for d in sys::bt_devices().into_iter().filter(|d| d.paired) {
                            sys::bt_forget(&d.mac);
                        }
                        Some("Saved Wi-Fi networks and paired devices forgotten".into())
                    });
                }
            } else {
                toast(&ui, "Saved Wi-Fi networks and paired devices forgotten");
            }
        } else if key == "act:resetprefs" {
            // the screen lock and developer options are not preferences:
            // clearing them would drop the PIN without asking for it
            let keep: Vec<(String, String)> = ["dev", "lock_type", "lock_hash", "lock_len", "kids_on", "kids_apps", "app_locked", "sos_text"]
                .iter()
                .filter_map(|k| s.store.data.prefs.get(*k).map(|v| (k.to_string(), v.clone())))
                .collect();
            s.store.data.prefs.clear();
            s.store.data.prefs.extend(keep);
            s.store.save();
            apply_lock(&ui, &s);
            apply_grid(&ui, &s);
            toast(&ui, "App preferences reset, some apply after a restart");
            show(&ui, &s);
        } else if key == "act:erase" {
            if ERASE_ARMED.with(|e| e.replace(true)) {
                ERASE_ARMED.with(|e| e.set(false));
                let d = &mut s.store.data;
                d.notes.clear();
                d.messages.clear();
                d.calls.clear();
                d.contacts.clear();
                d.events.clear();
                d.alarms.clear();
                s.store.save();
                crate::ctl_clock::push_alarms(&ui, &[]);
                toast(&ui, "All data erased");
            }
            show(&ui, &s);
        }
    }));
    s.on_row_toggled(|key, on| {
        let Some(ui) = crate::controller::ui_handle() else { return };
        let key = key.to_string();
        if let Some(id) = key.strip_prefix("t:") {
            ui.global::<Sys>().invoke_toggle(id.into());
        } else if let Some(id) = key.strip_prefix("n:") {
            // notifications of one app: the same list the app's own options use
            if let Some(st) = shared() {
                let mut s = st.borrow_mut();
                let mut l: Vec<String> = s.store.data.prefs.get("notif_off").cloned().unwrap_or_default().split(',').filter(|x| !x.is_empty() && *x != id).map(String::from).collect();
                if !on {
                    l.push(id.to_string());
                }
                s.store.data.prefs.insert("notif_off".into(), l.join(","));
                s.store.save();
                show(&ui, &s);
            }
        } else if key == "ch:test" {
            // the update channel lives in the system (helper): apk repository and manifest
            let live = shared().map(|st| st.borrow().live).unwrap_or(false);
            if !live {
                if let Some(st) = shared() {
                    let mut s = st.borrow_mut();
                    s.store.data.prefs.insert("ch_test".into(), if on { "1" } else { "0" }.into());
                    s.store.save();
                }
            } else if !busy_now() {
                busy_then("ch:test", move || {
                    let ch = if on { "test" } else { "stable" };
                    Some(if !sys::helper(&["channel", ch]) {
                        "Could not change the update channel".to_string()
                    } else if on {
                        "Test updates on: check for updates".to_string()
                    } else {
                        "Back to stable updates".to_string()
                    })
                });
            }
        } else if key == "x:autotime" {
            if let Some(st) = shared() {
                let mut s = st.borrow_mut();
                s.store.data.prefs.insert("autotime".into(), if on { "1" } else { "0" }.into());
                s.store.save();
                let live = s.live;
                show(&ui, &s);
                drop(s);
                if live {
                    busy_while("x:autotime", move || { crate::system::helper(&["autotime", if on { "on" } else { "off" }]); });
                }
            }
        } else if key == "x:autosleep" {
            if let Some(st) = shared() {
                let mut s = st.borrow_mut();
                s.store.data.prefs.insert("autosleep".into(), if on { "1" } else { "0" }.into());
                s.store.save();
            }
        } else if key == "x:remote" {
            crate::system::flag("remote-on", on);
        } else if key == "x:safemode" {
            crate::care::set_safe_next(on);
            toast(&ui, if on { "Safe mode from the next start: Restart the interface" } else { "Safe mode off from the next start" });
            refresh(&ui);
        } else if key == "x:overclock" {
            if let Some(st) = shared() {
                let mut s = st.borrow_mut();
                s.store.data.prefs.insert("overclock".into(), if on { "1" } else { "0" }.into());
                s.store.save();
                // the speed picked on the slider (it may be a turbo step)
                let khz = s.store.data.prefs.get("cpu_khz").and_then(|v| v.parse::<u32>().ok());
                let live = s.live;
                drop(s);
                if live {
                    crate::system::flag("oc-crashed", false);
                    busy_while("x:overclock", move || {
                        crate::system::helper(&["overclock", if on { "on" } else { "off" }]);
                        if on {
                            // boost on and the chosen top speed applied now
                            match khz {
                                Some(k) => { crate::system::helper(&["perf", &k.to_string()]); }
                                None => { crate::system::helper(&["cpu-apply"]); }
                            }
                            // ten stable minutes: the overclock is kept across restarts
                            std::thread::spawn(|| {
                                std::thread::sleep(std::time::Duration::from_secs(600));
                                crate::system::helper(&["overclock", "ok"]);
                            });
                        }
                    });
                }
                toast(&ui, if on { "Overclock on: the faster steps are on the CPU slider" } else { "Overclock off" });
            }
        } else if key == "x:autobright" {
            crate::ctl_bright::set(&ui, on);
        } else if key == "x:autorotate" {
            crate::ctl_rotate::set(&ui, on);
        } else if key == "x:tabletui" {
            crate::controller::tablet_ui_picked(&ui, on);
        } else if key == "usb:files" {
            crate::controller::set_usb_files(&ui, on);
        } else if key == "style:dark" {
            ui.global::<Style>().invoke_set_theme(if on { 0 } else { 1 });
        } else if let Some(id) = key.strip_prefix("al:") {
            // the page was left open and the screen went off: ask again
            if !crate::guard::page_open() {
                crate::guard::ask_page(&ui);
            } else if let Some(st) = shared() {
                crate::guard::set_locked(&mut st.borrow_mut(), id, on);
            }
        } else if let Some(id) = key.strip_prefix("bg:") {
            if let Some(st) = shared() {
                crate::nx::set_listed(&mut st.borrow_mut(), "bg_off", id, on);
            }
        } else if let Some(id) = key.strip_prefix("hid:") {
            if let Some(st) = shared() {
                crate::nx::hide(&ui, &mut st.borrow_mut(), id, on);
            }
        } else if key == "x:kids" || key.starts_with("kid:") {
            if !crate::guard::page_open() {
                crate::guard::ask_page(&ui);
            } else if let Some(st) = shared() {
                let mut s = st.borrow_mut();
                match key.strip_prefix("kid:") {
                    Some(id) => {
                        crate::nx::set_listed(&mut s, "kids_apps", id, on);
                        crate::guard::read_kids(&s, false);
                    }
                    None => {
                        s.store.data.prefs.insert("kids_on".into(), if on { "1" } else { "0" }.into());
                        s.store.save();
                        crate::guard::read_kids(&s, on);
                    }
                }
            }
        } else if let Some(k) = key.strip_prefix("p:") {
            if let Some(st) = shared() {
                let mut s = st.borrow_mut();
                s.store.data.prefs.insert(k.to_string(), if on { "1" } else { "0" }.into());
                s.store.save();
                if k == "simple" {
                    drop(s);
                    crate::plus::simple(&ui, on);
                    refresh(&ui);
                    return;
                }
                if k == "h24" {
                    crate::controller::set_h24(on);
                }
                if k == "noanim" {
                    crate::controller::set_lite_pref(&ui, on);
                }
                if k == "tapwake" {
                    crate::keys::TAP_WAKE.store(on, std::sync::atomic::Ordering::Relaxed);
                }
                #[cfg(feature = "native")]
                if k == "boldtext" {
                    i_slint_renderer_skia::noxen_bold(on);
                    ui.window().request_redraw();
                }
                if k == "contrast" {
                    crate::style::set_contrast(&ui, on);
                }
                if k.starts_with("sb_") || k == "lab_extradim" || k == "lab_psi" {
                    lab_apply(&ui, &s);
                }
                if k.starts_with("nx_") {
                    drop(s);
                    crate::wm::pref_changed(&ui, k, on);
                    refresh(&ui);
                    return;
                }
                if k == "trash" {
                    ui.global::<crate::Files>().set_trash_on(on);
                }
                if k == "nightsoft" {
                    drop(s);
                    crate::controller::update_night(&ui);
                    refresh(&ui);
                    return;
                }
                if k == "labels" {
                    ui.global::<Style>().set_labels(on);
                }
                if k == "nightlight" {
                    crate::controller::push_toggles(&ui, &s);
                    drop(s);
                    crate::controller::update_night(&ui);
                }
            }
        }
        refresh(&ui);
    });
    s.on_row_slid(|key, v| {
        let Some(ui) = crate::controller::ui_handle() else { return };
        if key.as_str() == "sl:cpu" {
            if let Some(st) = crate::controller::shared() {
                let mut st = st.borrow_mut();
                let steps = cpu_steps(&st);
                let i = ((v * (steps.len().max(2) - 1) as f32).round() as usize).min(steps.len().saturating_sub(1));
                let k = steps.get(i).copied().unwrap_or(1190400);
                if cpu_khz(&st, &steps) != k {
                    st.store.data.prefs.insert("cpu_khz".into(), k.to_string());
                    st.store.save();
                    if st.live {
                        // /var/lib/noxen belongs to root: the shell's own write
                        // failed in silence and cpu-apply never saw the new speed
                        // (overclock stuck at 1.19 GHz). The helper writes the
                        // file and applies it
                        busy_while("sl:cpu", move || { crate::system::helper(&["perf", &k.to_string()]); });
                    }
                    drop(st);
                    refresh(&ui);
                }
            }
            return;
        }
        if key.as_str() == "sl:zram" {
            let step = ((v * 4.0).round() as usize).min(4);
            if let Some(st) = crate::controller::shared() {
                let mut st = st.borrow_mut();
                if zram_step(&st) != step {
                    st.store.data.prefs.insert("zram".into(), mb_label(zram_steps()[step]));
                    st.store.save();
                    let live = st.live;
                    drop(st);
                    refresh(&ui);
                    // applied once the finger rests: resizing swap is slow
                    if live {
                        let g = ZRAM_GEN.with(|c| { c.set(c.get() + 1); c.get() });
                        slint::Timer::single_shot(std::time::Duration::from_millis(1500), move || {
                            if ZRAM_GEN.with(|c| c.get()) == g {
                                let mb = zram_steps()[step];
                                busy_while("sl:zram", move || {
                                    sys::helper(&["zram", &mb.to_string()]);
                                });
                            }
                        });
                    }
                }
            }
            return;
        }
        if key.as_str() == "sl:dispsize" {
            let step = crate::controller::DISPLAY_ORDER[((v * 4.0).round() as usize).min(4)].0;
            if ui.global::<Sys>().get_display_size() != step {
                ui.global::<Sys>().invoke_set_display_size(step);
            }
            refresh(&ui);
            return;
        }
        if key.as_str() == "sl:extradim" {
            if let Some(st) = crate::controller::shared() {
                if let Ok(mut st) = st.try_borrow_mut() {
                    st.store.data.prefs.insert("extradim".into(), format!("{v:.2}"));
                    st.store.save();
                    lab_apply(&ui, &st);
                }
            }
            return;
        }
        if key.as_str() == "sl:nightlevel" {
            if let Some(st) = crate::controller::shared() {
                if let Ok(mut st) = st.try_borrow_mut() {
                    st.store.data.prefs.insert("nightlevel".into(), format!("{v:.2}"));
                    st.store.save();
                }
            }
            crate::controller::update_night(&ui);
            return;
        }
        if key.as_str() == "sl:brightness" {
            let sysg = ui.global::<Sys>();
            sysg.set_brightness(v);
            sysg.invoke_brightness_changed(v);
        }
    });
    s.on_wifi_scan(with!(ui, st, |ui, s| {
        // one search at a time: the wheel is already turning
        if s.live && !ui.global::<Settings>().get_wifi_busy() {
            scan(&ui, None);
        }
    }));
    s.on_wifi_connect(with!(ui, st, |ui, s, ssid, pass| {
        if !s.live {
            return;
        }
        let g = ui.global::<Settings>();
        g.set_wifi_busy(true);
        g.set_wifi_msg(format!("Connecting to {ssid}…").into());
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let res = sys::wifi_connect(&ssid, &pass);
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = weak.upgrade() else { return };
                let msg = match res {
                    Ok(()) => format!("Connected to {ssid}"),
                    Err(e) => e,
                };
                scan(&ui, Some(msg));
            });
        });
    }));
}

/// Fake Bluetooth devices for screenshots and tests (Bluetooth switched on)
pub fn demo_bt(ui: &AppWindow, devs: Vec<sys::BtDev>) {
    if let Some(st) = shared() {
        if let Some(t) = st.borrow_mut().toggles.iter_mut().find(|t| t.id == "bt") {
            t.on = true;
        }
    }
    BT.with(|b| *b.borrow_mut() = devs);
    refresh(ui);
}

/// The Settings page on screen now (for live readings)
pub fn page_open(page: &str) -> bool {
    crate::controller::ui_handle()
        .map(|ui| ui.global::<Shell>().get_app_open() && ui.global::<Shell>().get_app_id() == "settings" && ui.global::<crate::Settings>().get_page() == page)
        .unwrap_or(false)
}

/// Home grid columns and icon size from Settings
pub fn apply_grid(ui: &AppWindow, st: &State) {
    let style = ui.global::<crate::Style>();
    // "4 x 3": four columns, three rows; older values ("3 columns") have no
    // rows and keep as many as fit
    let g = opt(st, "gridcols");
    let mut digits = g.chars().filter_map(|c| c.to_digit(10)).map(|d| d as i32);
    style.set_grid_cols(digits.next().unwrap_or(4));
    style.set_grid_rows(if g.contains(" x ") { digits.next().unwrap_or(0) } else { 0 });
    // tablets, sideways: "6 columns", or 0 for as many as fit
    style.set_grid_land(opt(st, "gridtab").chars().find_map(|c| c.to_digit(10)).map(|d| d as i32).unwrap_or(0));
    style.set_icon_size(match opt(st, "iconsize").as_str() {
        "Small" => 0,
        "Large" => 2,
        _ => 1,
    });
}

/// The box that adds a line to a list
fn ask_line(ui: &AppWindow, k: &str, what: &str) {
    NAME_SOS.with(|n| n.set(false));
    NAME_LIST.with(|n| *n.borrow_mut() = k.to_string());
    let g = ui.global::<Settings>();
    // the secret of a two-step code teaches the keyboard nothing
    g.set_name_private(k == "codes");
    g.set_name_title(crate::i18n::tr(what).into());
    g.set_name_text("".into());
    g.set_name_open(true);
}

/// Straight to writing a line, from a gesture
pub fn write_line(kind: &'static str) {
    crate::nx::open_settings(if kind == "tasks" { "ls_tasks" } else { "tools" });
    slint::Timer::single_shot(std::time::Duration::from_millis(500), move || {
        if let (Some(ui), Some(k)) = (crate::controller::ui_handle(), crate::lists::KINDS.iter().find(|x| x.0 == kind)) {
            ask_line(&ui, k.0, k.2);
        }
    });
}

/// The name of a kept choice as its page shows it
pub fn title_of(ui: &AppWindow, st: &State, k: &str) -> String {
    thread_local! { static NAMES: std::cell::RefCell<std::collections::HashMap<String, String>> = std::cell::RefCell::new(Default::default()); }
    let t = opt_title(k);
    if t != "Choose" {
        return t.to_string();
    }
    // the pages are built once for this, as the search in Settings does
    if NAMES.with(|n| n.borrow().is_empty()) {
        let v = GEN_PAGES.iter().flat_map(|p| build(ui, st, p).1).filter_map(|r| Some((r.key.strip_prefix("p:")?.to_string(), r.title.to_string()))).collect();
        NAMES.with(|n| *n.borrow_mut() = v);
    }
    NAMES.with(|n| n.borrow().get(k).cloned()).unwrap_or_else(|| k.to_string())
}

/// A choice changed from outside its row: what is not read from the
/// preferences each time
pub fn reapply(ui: &AppWindow, st: &State, k: &str, v: &str) {
    match k {
        "lock_left" | "lock_right" | "lockscreen" => apply_lock(ui, st),
        "gridcols" | "gridtab" | "iconsize" => apply_grid(ui, st),
        "contrast" => crate::style::set_contrast(ui, v == "1"),
        "noanim" => crate::controller::set_lite_pref(ui, v == "1"),
        "nx_maxvol" => crate::controller::apply_volumes(ui),
        #[cfg(feature = "native")]
        "android_idle" => crate::guard::set_android_idle(v),
        _ => {}
    }
}

/// A row is applying something: a second tap waits for it
fn busy_now() -> bool {
    crate::controller::ui_handle().map(|ui| !ui.global::<Settings>().get_busy_key().is_empty()).unwrap_or(false)
}

/// Like busy_while, and the message `work` returns shows as a toast
pub fn busy_then(key: &str, work: impl FnOnce() -> Option<String> + Send + 'static) {
    if let Some(ui) = crate::controller::ui_handle() {
        ui.global::<Settings>().set_busy_key(key.into());
    }
    std::thread::spawn(move || {
        let msg = work();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = crate::controller::ui_handle() {
                ui.global::<Settings>().set_busy_key("".into());
                if let Some(m) = msg {
                    toast(&ui, &m);
                }
                refresh(&ui);
            }
        });
    });
}

/// A row applying a change: the wheel turns until `work` is done, then the
/// readings (clock, cores, memory) are taken again and the page redrawn
pub fn busy_while(key: &str, work: impl FnOnce() + Send + 'static) {
    if let Some(ui) = crate::controller::ui_handle() {
        ui.global::<Settings>().set_busy_key(key.into());
    }
    std::thread::spawn(move || {
        let t = std::time::Instant::now();
        work();
        // the wheel turns for at least most of a second: a quick helper call
        // made it flash too fast to see (overclock, deep sleep)
        if let Some(rest) = std::time::Duration::from_millis(900).checked_sub(t.elapsed()) {
            std::thread::sleep(rest);
        }
        let _ = slint::invoke_from_event_loop(|| {
            if let Some(ui) = crate::controller::ui_handle() {
                crate::controller::refresh_hw_now(&ui);
                ui.global::<Settings>().set_busy_key("".into());
                refresh(&ui);
            }
        });
    });
}
