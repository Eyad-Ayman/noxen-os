//! Windows programs (NOXEN): Wine with Hangover in a small Debian box on
//! the data partition (noxen-helper winbox). The box is made once, from the
//! app, after the user agrees to the download; programs then open in
//! desktop windows like any other app.

use std::path::PathBuf;

use slint::{ComponentHandle, VecModel};

use crate::{AppWindow, WinG, WinProg};

fn box_dir() -> PathBuf {
    if std::path::Path::new("/mnt/userdata").is_dir() {
        PathBuf::from("/mnt/userdata/noxen-windows")
    } else {
        PathBuf::from("/var/lib/noxen-windows")
    }
}

fn ready() -> bool {
    box_dir().join(".noxen-ready").exists()
}

/// The programs opened before: one "name|path" a line
fn list_path() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/tmp".into());
    home.join(".config/noxen/windows-programs")
}

fn programs() -> Vec<(String, String)> {
    std::fs::read_to_string(list_path())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('|'))
        .map(|(n, p)| (n.to_string(), p.to_string()))
        .filter(|(_, p)| std::path::Path::new(p).exists())
        .collect()
}

fn save(list: &[(String, String)]) {
    let p = list_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let s: String = list.iter().map(|(n, p)| format!("{n}|{p}\n")).collect();
    let _ = std::fs::write(p, s);
}

/// A program's name from its file: "notepad++.exe" -> "Notepad++"
fn name_of(path: &str) -> String {
    let stem = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut c = stem.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => "Program".into(),
    }
}

fn push(ui: &AppWindow) {
    let g = ui.global::<WinG>();
    let rows: Vec<WinProg> = programs()
        .into_iter()
        .map(|(n, p)| {
            let detail = std::path::Path::new(&p).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
            WinProg { name: n.into(), path: p.into(), detail: detail.into() }
        })
        .collect();
    g.set_programs(slint::ModelRc::new(VecModel::from(rows)));
    if g.get_state() != "work" {
        g.set_state(if ready() { "ready" } else { "none" }.into());
    }
    g.set_engine(if ready() { crate::i18n::tr("Hangover (Wine 11 with Box64 and FEX) in a Debian box on the data partition").into() } else { "".into() });
}

thread_local! {
    static POLL: slint::Timer = slint::Timer::default();
}

/// Set up: the helper downloads Debian and Hangover; its progress is read
/// from /run/noxen-winbox-progress ("fraction|text")
fn setup(ui: &AppWindow) {
    let g = ui.global::<WinG>();
    if g.get_state() == "work" {
        return;
    }
    g.set_state("work".into());
    g.set_progress(-1.0);
    g.set_status(crate::i18n::tr("Starting…").into());
    let _ = std::fs::remove_file("/run/noxen-winbox-progress");
    let w = ui.as_weak();
    std::thread::spawn(move || {
        #[cfg(feature = "native")]
        let ok = crate::system::helper(&["winbox", "setup"]);
        #[cfg(not(feature = "native"))]
        let ok = false;
        let _ = slint::invoke_from_event_loop(move || {
            POLL.with(|t| t.stop());
            let Some(ui) = w.upgrade() else { return };
            let g = ui.global::<WinG>();
            if ok && ready() {
                g.set_state("ready".into());
                crate::controller::toast(&ui, "Windows programs are ready");
            } else {
                let last = std::fs::read_to_string("/run/noxen-winbox-progress").unwrap_or_default();
                let why = last.split_once('|').map(|(_, t)| t.trim().to_string()).unwrap_or_default();
                g.set_state("error".into());
                g.set_status(if why.is_empty() { crate::i18n::tr("Setting up stopped. Check the internet connection and try again").into() } else { why.into() });
            }
            push(&ui);
        });
    });
    let w = ui.as_weak();
    POLL.with(|t| {
        t.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(800), move || {
            let Some(ui) = w.upgrade() else { return };
            let Ok(s) = std::fs::read_to_string("/run/noxen-winbox-progress") else { return };
            if let Some((f, text)) = s.trim().split_once('|') {
                let g = ui.global::<WinG>();
                g.set_progress(f.parse::<f32>().unwrap_or(-1.0));
                g.set_status(text.into());
            }
        })
    });
}

/// Run a program: a desktop window waits for it, the helper starts Wine
fn run(ui: &AppWindow, path: &str) {
    if !ready() {
        crate::controller::toast(ui, "Set up Windows programs first");
        return;
    }
    let mut list = programs();
    if !list.iter().any(|(_, p)| p == path) {
        list.insert(0, (name_of(path), path.to_string()));
        save(&list);
        push(ui);
    }
    let app = format!("wine:{path}");
    crate::wm::open_program(ui, &app, &name_of(path));
    #[cfg(feature = "native")]
    {
        let Some((sock, rt)) = crate::ctl_wl::socket() else { return };
        crate::ctl_wl::expect_extra(&app);
        let path = path.to_string();
        let w = ui.as_weak();
        std::thread::spawn(move || {
            let t0 = std::time::Instant::now();
            let ok = crate::system::helper(&["winbox", "run", &path, &rt, &sock]);
            // ended at once with an error, or never made a window: the
            // waiting window goes
            let quick = t0.elapsed() < std::time::Duration::from_secs(3);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = w.upgrade() {
                    if !ok && quick {
                        crate::controller::toast(&ui, "The program didn't start");
                    }
                    crate::wm::program_gone(&ui, &app);
                }
            });
        });
    }
}

pub fn wire(ui: &AppWindow) {
    let g = ui.global::<WinG>();
    g.set_size(crate::i18n::tr("about 900 MB").into());
    push(ui);
    {
        let w = ui.as_weak();
        g.on_setup(move || {
            if let Some(ui) = w.upgrade() {
                setup(&ui);
            }
        });
    }
    g.on_cancel(|| {});
    {
        let w = ui.as_weak();
        g.on_browse(move || {
            let Some(ui) = w.upgrade() else { return };
            #[cfg(feature = "native")]
            {
                let w2 = ui.as_weak();
                crate::ctl_pick::ask(&ui, "Choose a Windows program (.exe)", false, false, "", move |files| {
                    let (Some(ui), Some(files)) = (w2.upgrade(), files) else { return };
                    if let Some(f) = files.into_iter().find(|f| {
                        let l = f.to_lowercase();
                        l.ends_with(".exe") || l.ends_with(".msi")
                    }) {
                        run(&ui, &f);
                    } else {
                        crate::controller::toast(&ui, "That's not a Windows program");
                    }
                });
            }
            #[cfg(not(feature = "native"))]
            let _ = ui;
        });
    }
    {
        let w = ui.as_weak();
        g.on_run(move |p| {
            if let Some(ui) = w.upgrade() {
                run(&ui, &p);
            }
        });
    }
    {
        let w = ui.as_weak();
        g.on_forget(move |p| {
            let mut list = programs();
            list.retain(|(_, x)| x.as_str() != p.as_str());
            save(&list);
            if let Some(ui) = w.upgrade() {
                push(&ui);
            }
        });
    }
    {
        let w = ui.as_weak();
        g.on_open_folder(move || {
            if let Some(ui) = w.upgrade() {
                crate::wm::open_app_any(&ui, "files");
            }
        });
    }
    g.on_desktop_files(|| {});
}

/// Files opens a .exe: run it here
pub fn is_program(path: &str) -> bool {
    let l = path.to_lowercase();
    l.ends_with(".exe") || l.ends_with(".msi")
}

pub fn run_from_files(ui: &AppWindow, path: &str) {
    run(ui, path);
}
