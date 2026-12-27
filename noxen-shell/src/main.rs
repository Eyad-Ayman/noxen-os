use noxen_shell::controller;
use noxen_shell::store::Store;
use noxen_shell::AppWindow;
use slint::ComponentHandle;

// the tablet: mimalloc for the whole process (see Cargo.toml)
#[cfg(feature = "fast-alloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> Result<(), slint::PlatformError> {
    #[cfg(all(feature = "native", target_os = "linux"))]
    noxen_shell::crashlog::install();
    // Sul telefono il backend arriva da SLINT_BACKEND (linuxkms-femtovg o linuxkms-software),
    // impostato dal servizio di avvio in base alla presenza della GPU.
    // The shell's code never goes out of RAM: with Android running the phone
    // swaps hard, and a swapped-out shell answered touches after seconds
    // (02/12: 108 MB resident down to 16 MB)
    #[cfg(all(feature = "native", target_os = "linux"))]
    unsafe {
        // MCL_ONFAULT = 4: lock pages as they are used, no prefault
        if libc::mlockall(libc::MCL_CURRENT | libc::MCL_FUTURE | 4) != 0 {
            eprintln!("noxen-shell: mlockall failed, the shell may be swapped out");
        }
        // The key of the saved passwords lives in this process once the
        // phone is unlocked: another program of the same user must not be
        // able to read our memory (ptrace, /proc/<pid>/mem) or get a dump
        libc::prctl(libc::PR_SET_DUMPABLE, 0);
        // CAP_SYS_NICE from the service is for our own place on the GPU: the
        // apps started from here do not get it
        libc::prctl(libc::PR_CAP_AMBIENT, libc::PR_CAP_AMBIENT_CLEAR_ALL, 0, 0, 0);
        // except Mesa's shader compiler (LLVM, 20 MB): used when shaders are
        // built at the start, then never, and it stayed locked in RAM (05/12).
        // And the tables of the programs that are only read, not run: a short
        // system may drop them and read them again from the card
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(60));
            let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
            let mut freed = 0usize;
            for l in maps.lines() {
                let table = l.contains(" r--p ") && (l.contains("/noxen-shell") || l.contains("libgallium"));
                if !table && !l.contains("libLLVM") {
                    continue;
                }
                let Some((a, b)) = l.split_whitespace().next().and_then(|r| r.split_once('-')) else { continue };
                let (Ok(a), Ok(b)) = (usize::from_str_radix(a, 16), usize::from_str_radix(b, 16)) else { continue };
                if libc::munlock(a as *const libc::c_void, b - a) == 0 {
                    freed += b - a;
                }
            }
            eprintln!("noxen-shell: {} MB of LLVM and tables unlocked", freed >> 20);
        });
    }
    noxen_shell::rest::draws();
    noxen_shell::controller::display_size_env();
    // NOXEN boot health: a crash loop (3 starts in 3 minutes) or the switch
    // in Settings starts the interface in Safe mode
    let safe = noxen_shell::care::note_start();
    noxen_shell::lab::note_boot();
    // NOXEN: redraw only what changed (a clock tick no longer repaints the
    // whole wallpaper). ~/.config/noxen/no-partial turns it off, Safe mode too
    #[cfg(feature = "native")]
    {
        let off = safe || std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config/noxen/no-partial").exists()).unwrap_or(false);
        if !off {
            if std::env::var_os("SLINT_SKIA_PARTIAL_RENDERING").is_none() {
                std::env::set_var("SLINT_SKIA_PARTIAL_RENDERING", "1");
            }
            i_slint_renderer_skia::noxen_partial(true);
        }
    }
    let ui = AppWindow::new()?;
    // the start picture's last line: the maker's own mark when this tablet
    // has it (tools/boot-art.py), else its name in letters
    {
        let shell = ui.global::<noxen_shell::Shell>();
        shell.set_device_line(noxen_shell::system::model().into());
        let mark = std::path::Path::new("/usr/share/noxen/device-mark.png");
        if let Some(i) = mark.exists().then(|| slint::Image::load_from_path(mark).ok()).flatten() {
            shell.set_device_mark(i);
        }
    }
    // Which renderer really runs: SLINT_BACKEND asks, the GPU adapter answers
    // in NOXEN_RENDERER (it falls back to the CPU when the GPU path fails)
    let backend = std::env::var("SLINT_BACKEND").unwrap_or_default();
    let on_cpu = backend.contains("software") || std::env::var("NOXEN_RENDERER").map(|r| r == "software").unwrap_or(false);
    eprintln!("noxen-shell: backend {backend}, renderer {}", if on_cpu { "CPU" } else { "GPU" });
    if on_cpu || safe {
        // Software rendering: instant transitions, flat shadows
        ui.global::<noxen_shell::Theme>().set_lite(true);
    } else if backend.contains("femtovg") || backend.contains("skia") {
        // GPU: animations stay, blurred shadows go (see Theme.flat)
        ui.global::<noxen_shell::Theme>().set_flat(true);
    }
    // test switches for frame timing runs (see Sys.icon-cache)
    if let Some(n) = std::env::var("NOXEN_ANIM_EXP").ok().and_then(|v| v.parse::<i32>().ok()) {
        ui.global::<noxen_shell::Shell>().set_anim_exp(n);
    }
    if std::env::var("NOXEN_ICON_CACHE").is_ok_and(|v| v == "0") {
        ui.global::<noxen_shell::Sys>().set_icon_cache(false);
    }
    if std::env::var_os("NOXEN_NO_WALLPAPER").is_some() {
        ui.global::<noxen_shell::Sys>().set_no_wallpaper(true);
    }
    if std::env::var_os("NOXEN_BENCH").is_some() {
        bench(&ui);
    }
    #[cfg(feature = "native")]
    if let Some(p) = std::env::var_os("NOXEN_TEST") {
        test_steps(&ui, p.into());
    }
    // The whole shell stays locked in RAM, heap included. 0.6.26 unlocked the
    // heap after the start to save memory: it went to the swap (17 MB
    // resident, 05/12) and every touch and frame waited for it to come back
    let store = Store::open(Store::data_dir());
    let _state = controller::wire(&ui, store, chrono::Local::now().naive_local(), true);
    let _timers = controller::start_timers(&ui, &_state);
    noxen_shell::blackbox::start();
    // Tasti volume e accensione dal kernel
    noxen_shell::keys::listen(|k| {
        let _ = slint::invoke_from_event_loop(move || controller::on_key(k));
    });
    // the keys are known now: "Device buttons only" only with Back and Home
    ui.global::<noxen_shell::Sys>().set_has_nav_keys(noxen_shell::keys::has_nav_keys());
    ui.run()
}

/// NOXEN_TEST=<file>: steps for a test on the tablet, one a line, done as soon
/// as the file is there (it is deleted): "wait 800", "unlock", "open settings",
/// "close", "controls 1", "notifs 0", "library 1", "check 1" (compare every
/// frame with one drawn whole, see noxen_check). Each is named in the log
#[cfg(feature = "native")]
fn test_steps(ui: &noxen_shell::AppWindow, file: std::path::PathBuf) {
    use noxen_shell::{Shell, Wm};
    let weak = ui.as_weak();
    let left = std::cell::RefCell::new(std::collections::VecDeque::<String>::new());
    let next = std::cell::Cell::new(std::time::Instant::now());
    let timer = Box::leak(Box::new(slint::Timer::default()));
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(50), move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut left = left.borrow_mut();
        if left.is_empty() {
            let Ok(t) = std::fs::read_to_string(&file) else { return };
            let _ = std::fs::remove_file(&file);
            left.extend(t.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()));
        }
        if std::time::Instant::now() < next.get() {
            return;
        }
        let Some(line) = left.pop_front() else { return };
        let (what, arg) = line.split_once(' ').unwrap_or((&line, ""));
        let on = arg == "1";
        let shell = ui.global::<Shell>();
        if what != "wait" {
            eprintln!("test: {line}");
        }
        match what {
            "wait" => next.set(std::time::Instant::now() + std::time::Duration::from_millis(arg.parse().unwrap_or(500))),
            "unlock" => shell.invoke_unlock(),
            "open" => shell.invoke_open_app(arg.into(), 372.0, 900.0, 56.0),
            "close" => shell.invoke_close_app(),
            "back" => shell.invoke_wl_back(),
            "controls" => shell.set_controls_open(on),
            "notifs" => ui.global::<Wm>().set_notifs_open(on),
            "library" => ui.global::<Wm>().set_library_open(on),
            "mark" => i_slint_backend_linuxkms::frame_mark(arg),
            "check" => i_slint_renderer_skia::noxen_check(on),
            "recents" => ui.invoke_hw_recents(),
            // a file as if it was opened from Files, installed at once
            "install" => {
                noxen_shell::ctl_files::open_apk(&ui, std::path::Path::new(arg));
            }
            // the button on the page that shows
            "install-now" => ui.global::<noxen_shell::Files>().invoke_apk_install(),
            "turn" => noxen_shell::ctl_rotate::test_turn(arg.parse().ok().filter(|d| [0, 90, 270].contains(d))),
            // what lies over an app, and where the fingers are
            "state" => {
                use noxen_shell::{AppLockG, AppOpts, Clock, Files, Floats, LilyG, Nx, Pad, Pick, Plus, ScreenId, Setup, ShareG, Sys, Upd};
                let (wm, nx, fl) = (ui.global::<Wm>(), ui.global::<Nx>(), ui.global::<Floats>());
                let on: Vec<&str> = [
                    ("locked", shell.get_screen() == ScreenId::Lock), ("dark", shell.get_screen_off()), ("splash", shell.get_show_splash()),
                    ("controls", shell.get_controls_open()), ("notifs", wm.get_notifs_open()), ("library", wm.get_library_open()),
                    ("charging", shell.get_charge_anim()), ("power", shell.get_power_menu()), ("powering", !shell.get_powering().is_empty()),
                    ("reply", shell.get_quick_reply_open()), ("volume", shell.get_volume_hud()), ("setup", ui.global::<Setup>().get_show()),
                    ("news", ui.global::<Upd>().get_news()), ("update", ui.global::<Sys>().get_update_dialog()), ("alarm", ui.global::<Clock>().get_ringing()),
                    ("reach", nx.get_reach()), ("search", nx.get_cmd_open()), ("hidden", nx.get_hidden_open()), ("look", !nx.get_look_app().is_empty()),
                    ("sos", nx.get_sos_open()), ("lily", ui.global::<LilyG>().get_open()), ("options", ui.global::<AppOpts>().get_open()), ("files", ui.global::<Pick>().get_open()), ("share", ui.global::<ShareG>().get_open()),
                    ("lockpage", ui.global::<AppLockG>().get_shown()), ("sheet", ui.global::<Plus>().get_sheet_on()), ("ask", ui.global::<Plus>().get_ask_on()), ("picker", wm.get_picking() > 0), ("menu", !wm.get_ctx_app().is_empty()),
                    ("pad", ui.global::<Pad>().get_on() || ui.global::<Pad>().get_places_on()), ("float", ui.global::<Files>().get_afloat() || !fl.get_text().is_empty() || !fl.get_filming().is_empty()),
                    ("keyboard", shell.get_wl_kb()), ("app", shell.get_app_open()), ("window", shell.get_wl_app()), ("picture", shell.get_wl_has_frame()),
                ].iter().filter(|x| x.1).map(|x| x.0).collect();
                eprintln!("state: {} | mode {} | {}", on.join(" "), wm.get_mode(), noxen_shell::ctl_wl::touch_state());
            }
            _ => eprintln!("test: not known: {line}"),
        }
    });
}

/// NOXEN_BENCH=1: a speed test with no touch at all, the same every time.
/// 15 s after the start (the shell opens on the lock screen): 8 s of the
/// lock screen following a finger up and down (it moves and fades), then
/// unlock, and 8 s of the controls panel pulled down and up over the home.
/// "bench: ..." lines in the log mark each part (NOXEN_FRAME_STATS=1 gives
/// the timings in between)
fn bench(ui: &noxen_shell::AppWindow) {
    use noxen_shell::Shell;
    let weak = ui.as_weak();
    let start = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let stage = std::cell::Cell::new(0u8);
    let timer = Box::leak(Box::new(slint::Timer::default()));
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(8), move || {
        let Some(ui) = weak.upgrade() else { return };
        let now = std::time::Instant::now();
        if now < start {
            return;
        }
        let t = (now - start).as_secs_f32();
        let wave = |t: f32| 0.5 * (1.0 - (t * std::f32::consts::TAU).cos());
        let shell = ui.global::<Shell>();
        let mark = |n: u8, text: &str| {
            if stage.get() < n {
                stage.set(n);
                eprintln!("bench: {text}");
            }
        };
        if t < 8.0 {
            mark(1, "lock start");
            shell.set_bench_drag(-210.0 * wave(t));
        } else if t < 11.0 {
            mark(2, "lock end");
            shell.set_bench_drag(0.0);
            if stage.get() == 2 {
                stage.set(3);
                shell.invoke_unlock();
            }
        } else if t < 19.0 {
            mark(4, "home start");
            shell.set_controls_drag(350.0 * wave(t - 11.0));
        } else {
            shell.set_controls_drag(0.0);
            mark(5, "home end");
            mark(6, "done");
        }
    });
}
