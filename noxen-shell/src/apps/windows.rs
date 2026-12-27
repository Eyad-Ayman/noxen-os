//! Windows programs (NOXEN): Wine with Hangover in a small Debian box on
//! the data partition (noxen-helper winbox). The box is made once, from the
//! app, after the user agrees to the download. From then on a program is an
//! app like the others: tap an .exe in Files and it opens, whole screen; its
//! icon (its own) stays on the home; what an installer put in the Start menu
//! comes to the home by itself. Each is a desktop file "win-…", so opening,
//! pausing, the recent apps and removing are those of every Linux app.

use std::path::{Path, PathBuf};

use slint::{ComponentHandle, VecModel};

use crate::{AppWindow, WinG, WinProg};

/// The app ids of Windows programs
pub const PRE: &str = "linux.d.win-";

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

/// Windows itself (Wine's folder) is made: a minute and a half, once
fn windows_made() -> bool {
    box_dir().join(".noxen-wine").exists()
}

fn drive_c() -> PathBuf {
    box_dir().join("wine/prefix/drive_c")
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/tmp".into())
}

fn apps_dir() -> PathBuf {
    home().join(".local/share/applications")
}

pub fn mine(id: &str) -> bool {
    id.starts_with(PRE)
}

fn id_of(path: &str) -> String {
    let h = path.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    format!("{PRE}{h:016x}")
}

fn entry_file(id: &str) -> PathBuf {
    apps_dir().join(format!("{}.desktop", id.trim_start_matches("linux.d.")))
}

fn field(text: &str, key: &str) -> String {
    text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).unwrap_or_default().trim().to_string()
}

/// The program behind an app id
fn path_of(id: &str) -> Option<String> {
    let t = std::fs::read_to_string(entry_file(id)).ok()?;
    Some(field(&t, "X-NOXEN-Windows")).filter(|p| !p.is_empty())
}

/// How the interface starts it (ctl_wl::spawn_app)
pub fn argv(id: &str) -> Option<Vec<String>> {
    let path = path_of(id)?;
    #[cfg(feature = "native")]
    {
        let (sock, rt) = crate::ctl_wl::socket()?;
        Some(["doas", "/usr/libexec/noxen/noxen-helper", "winbox", "run", &path, &rt, &sock].map(String::from).to_vec())
    }
    #[cfg(not(feature = "native"))]
    Some(vec![path])
}

/// An installer runs once: it gets no icon on the home
fn installer(path: &str) -> bool {
    let l = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    l.ends_with(".msi") || ["setup", "install", "unins"].iter().any(|w| l.contains(w))
}

/// Write the program's desktop file (and icon) where there is none yet
fn register(path: &str, name: &str, hidden: bool) -> String {
    let id = id_of(path);
    let f = entry_file(&id);
    if !f.exists() {
        let stem = id.trim_start_matches("linux.d.");
        let png = home().join(format!(".local/share/noxen/windows/{stem}.png"));
        let icon = if crate::winfiles::save_icon(Path::new(path), &png) { png.to_string_lossy().into_owned() } else { String::new() };
        let exe = path.rsplit('/').next().unwrap_or(path);
        let clean = |t: &str| t.replace(['\n', '\r'], " ");
        let _ = std::fs::create_dir_all(apps_dir());
        let text = format!(
            "[Desktop Entry]\nType=Application\nName={}\nExec=noxen-windows\nIcon={icon}\nStartupWMClass={}\nNoDisplay={hidden}\nX-NOXEN-Windows={}\n",
            clean(name),
            clean(exe),
            clean(path)
        );
        let _ = std::fs::write(f, text);
    }
    id
}

/// The programs with an icon: (id, name, file)
fn programs() -> Vec<(String, String, String)> {
    let mut v: Vec<_> = std::fs::read_dir(apps_dir())
        .map(|d| d.flatten().collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| {
            let stem = e.file_name().to_string_lossy().strip_suffix(".desktop")?.to_string();
            let id = format!("linux.d.{stem}");
            if !mine(&id) {
                return None;
            }
            let t = std::fs::read_to_string(e.path()).ok()?;
            (field(&t, "NoDisplay") != "true").then(|| (id, field(&t, "Name"), field(&t, "X-NOXEN-Windows")))
        })
        .filter(|(_, _, p)| Path::new(p).exists())
        .collect();
    v.sort_by_key(|(_, n, _)| n.to_lowercase());
    v
}

fn links(dir: &Path, deep: u32, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() && deep > 0 {
            links(&p, deep - 1, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
            out.push(p);
        }
    }
}

/// What installers put in the Start menu and on Windows' desktop gets its
/// icon on the home. True: something new
fn scan() -> bool {
    let c = drive_c();
    let mut v = Vec::new();
    let menu = "Microsoft/Windows/Start Menu";
    links(&c.join("ProgramData").join(menu), 4, &mut v);
    for u in std::fs::read_dir(c.join("users")).into_iter().flatten().flatten() {
        links(&u.path().join("AppData/Roaming").join(menu), 4, &mut v);
        links(&u.path().join("Desktop"), 0, &mut v);
    }
    let mut new = false;
    for l in v {
        let Some(target) = std::fs::read(&l).ok().and_then(|d| crate::winfiles::link_target(&d)) else { continue };
        let Some(p) = crate::winfiles::on_disk(&c, &target) else { continue };
        let (path, name) = (p.to_string_lossy().into_owned(), l.file_stem().unwrap_or_default().to_string_lossy().into_owned());
        if !path.to_lowercase().ends_with(".exe") || installer(&path) || installer(&name) || entry_file(&id_of(&path)).exists() {
            continue;
        }
        register(&path, &name, false);
        new = true;
    }
    new
}

/// A Windows program ended: an installer may have brought new ones. Its last
/// part can still be at work after the first one ended
pub fn ended() {
    std::thread::spawn(|| {
        for wait in [1, 20] {
            std::thread::sleep(std::time::Duration::from_secs(wait));
            if scan() {
                let _ = slint::invoke_from_event_loop(|| {
                    crate::controller::forget_catalog();
                    if let Some(ui) = crate::controller::ui_handle() {
                        push(&ui);
                        crate::controller::toast(&ui, "The new program is on the home screen");
                    }
                });
            }
        }
    });
}

/// Off the home. Only its icon: the file, or what an installer put, stays.
/// The entry is kept, hidden, or the Start menu would bring it back
pub fn forget(id: &str) {
    let f = entry_file(id);
    if let Ok(t) = std::fs::read_to_string(&f) {
        let _ = std::fs::remove_file(&f);
        let _ = std::fs::write(&f, t.replace("NoDisplay=false", "NoDisplay=true"));
    }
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
        .map(|(_, n, p)| {
            let from = Path::new(&p).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
            let detail = if p.starts_with(&*drive_c().to_string_lossy()) { crate::i18n::tr("Installed") } else { from };
            let id = id_of(&p);
            let png = home().join(format!(".local/share/noxen/windows/{}.png", id.trim_start_matches("linux.d.")));
            let icon = slint::Image::load_from_path(&png).unwrap_or_default();
            WinProg { name: n.into(), path: p.into(), detail: detail.into(), icon }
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

/// Set up: the helper downloads Debian and Hangover and makes Windows' own
/// folder; its progress is read from /run/noxen-winbox-progress ("fraction|text")
fn setup(ui: &AppWindow) {
    work(ui, "setup", None);
}

/// A long job of the helper with its progress on the page; `then`: the
/// program to open when it is done
fn work(ui: &AppWindow, job: &'static str, then: Option<String>) {
    let g = ui.global::<WinG>();
    if g.get_state() == "work" {
        return;
    }
    g.set_state("work".into());
    g.set_progress(-1.0);
    g.set_status(crate::i18n::tr("Starting…").into());
    let w = ui.as_weak();
    std::thread::spawn(move || {
        #[cfg(feature = "native")]
        let ok = crate::system::helper(&["winbox", job]);
        #[cfg(not(feature = "native"))]
        let ok = {
            let _ = job;
            false
        };
        let _ = slint::invoke_from_event_loop(move || {
            POLL.with(|t| t.stop());
            let Some(ui) = w.upgrade() else { return };
            let g = ui.global::<WinG>();
            if ok && ready() && windows_made() {
                g.set_state("ready".into());
                match then {
                    Some(path) => run(&ui, &path),
                    None => crate::controller::toast(&ui, "Windows programs are ready"),
                }
            } else {
                let last = std::fs::read_to_string("/run/noxen-winbox-progress").unwrap_or_default();
                let why = last.split_once('|').filter(|(f, _)| f.trim() == "-1").map(|(_, t)| t.trim().to_string()).unwrap_or_default();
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

fn open(ui: &AppWindow, id: &str) {
    let w = ui.window().size().to_logical(ui.window().scale_factor());
    ui.global::<crate::Shell>().invoke_open_app(id.into(), w.width / 2.0 - 28.0, w.height / 2.0 - 28.0, 56.0);
}

/// Open a program, as any app opens
fn run(ui: &AppWindow, path: &str) {
    if !ready() {
        open(ui, "windows");
        crate::controller::toast(ui, "Set up Windows programs first");
        return;
    }
    if !windows_made() {
        // only the first time after a setup by an older version
        open(ui, "windows");
        work(ui, "prep", Some(path.to_string()));
        return;
    }
    let name = name_of(path);
    let path = path.to_string();
    let w = ui.as_weak();
    // the icon of a big program is read off the interface
    std::thread::spawn(move || {
        let id = register(&path, &name, installer(&path));
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = w.upgrade() else { return };
            crate::controller::forget_catalog();
            push(&ui);
            open(&ui, &id);
        });
    });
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
            forget(&id_of(&p));
            crate::controller::forget_catalog();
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
    {
        // Windows' own list of what is installed
        let w = ui.as_weak();
        g.on_uninstall(move || {
            if let Some(ui) = w.upgrade() {
                run(&ui, &drive_c().join("windows/system32/uninstaller.exe").to_string_lossy());
            }
        });
    }
}

/// Files opens a .exe: run it here
pub fn is_program(path: &str) -> bool {
    let l = path.to_lowercase();
    l.ends_with(".exe") || l.ends_with(".msi")
}

pub fn run_from_files(ui: &AppWindow, path: &str) {
    run(ui, path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_has_its_own_id_and_installers_stay_off_the_home() {
        let a = id_of("/home/user/Downloads/a b.exe");
        assert!(mine(&a) && a != id_of("/home/user/Downloads/ab.exe") && a.len() == PRE.len() + 16);
        assert!(installer("/x/7z2600-x64-Setup.exe") && installer("/x/thing.MSI") && installer("/x/unins000.exe"));
        assert!(!installer("/install/notepad++.exe"));
        assert_eq!(field("Name=A = b\nIcon=\n", "Name"), "A = b");
    }
}
