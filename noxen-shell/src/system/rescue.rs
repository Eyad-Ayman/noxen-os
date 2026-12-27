//! Settings > NOXEN Recovery: what the recovery keeps on the data partition,
//! and what the system can ask it to do. The orders are one word in a file;
//! the recovery reads it when it starts, does it and comes back by itself.
use crate::controller::{ui_handle, State};
use crate::ctl_settings::{act as row, h, nav, note, val};
use crate::{AppWindow, Icons, SRow, Shell};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::path::{Path, PathBuf};

thread_local! {
    static ARMED: RefCell<String> = const { RefCell::new(String::new()) };
    /// the ZIP chosen to be installed
    static CHOSEN: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// A ZIP made by this project: the seal of its key is at its end. Only looked
/// for here; the recovery checks every byte before it writes anything
pub fn sealed(p: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(p) else { return false };
    let mut b = Vec::new();
    let n = f.metadata().map(|m| m.len()).unwrap_or(0);
    f.seek(SeekFrom::Start(n.saturating_sub(560))).is_ok() && f.read_to_end(&mut b).is_ok() && b.windows(8).any(|w| w == b"NOXENSIG")
}

/// Its page, with this ZIP ready to be installed
pub fn offer(ui: &AppWindow, p: &Path) {
    CHOSEN.with(|c| *c.borrow_mut() = Some(p.to_path_buf()));
    ARMED.with(|a| a.borrow_mut().clear());
    crate::ctl_settings::go(ui, "rescue");
    let w = ui.window().size().to_logical(ui.window().scale_factor());
    ui.global::<Shell>().invoke_open_app("settings".into(), w.width / 2.0 - 28.0, w.height / 2.0 - 28.0, 56.0);
}

/// After a job in the recovery: how it went, as a notification, once
pub fn wire(ui: &AppWindow) {
    if !dir().exists() {
        return;
    }
    let w = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_secs(8), move || {
        let Some(ui) = w.upgrade() else { return };
        let line = read("last");
        let Some((job, ok, at)) = last(&line) else { return };
        let Some(st) = crate::controller::shared() else { return };
        let Ok(mut s) = st.try_borrow_mut() else { return };
        if s.store.data.prefs.get("rv_told") == Some(&line) {
            return;
        }
        s.store.data.prefs.insert("rv_told".into(), line);
        s.store.save();
        let how = crate::i18n::tr(if ok { "It went well" } else { "It failed" });
        s.notify("settings", &crate::i18n::tr("NOXEN Recovery"), &format!("{job}: {how}   {at}"));
        crate::controller::push_notifs(&ui, &s);
    });
}

/// What can be asked for: word, title, what it is
const JOBS: [(&str, &str, &str); 4] = [
    ("snapshot", "Keep the system now", "A copy of the whole system without your files. Some minutes"),
    ("repair", "Check and repair the storage", "Only possible while the system does not run. A minute or two"),
    ("health", "Full health check", "Battery, storage chip, speed and system files, measured from outside"),
    ("report", "Write a report", "What went wrong at the last starts, in a file"),
];

fn dir() -> PathBuf {
    std::env::var_os("NOXEN_RECOVERY").map(PathBuf::from).unwrap_or_else(|| "/mnt/userdata/noxen-recovery".into())
}

fn read(name: &str) -> String {
    std::fs::read_to_string(dir().join(name)).unwrap_or_default().trim().to_string()
}

/// Whole snapshots, the newest first: name, size, version
fn snapshots() -> Vec<(String, String, String)> {
    let mut v: Vec<_> = std::fs::read_dir(dir().join("snapshots"))
        .map(|d| d.flatten().filter(|e| e.path().join("done").exists()).map(|e| {
            let f = |n: &str| std::fs::metadata(e.path().join(n)).map(|m| m.len()).unwrap_or(0);
            let n = e.file_name().to_string_lossy().into_owned();
            let ver = read(&format!("snapshots/{n}/version"));
            (n, crate::files::human_size(f("system.gz") + f("boot.gz")), ver)
        }).collect())
        .unwrap_or_default();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v
}

/// "2026-12-25_14-30" as it is read: "2026-12-25  14:30"
fn when(n: &str) -> String {
    match n.split_once('_') {
        Some((d, t)) => format!("{d}  {}", t.replace('-', ":")),
        None => n.to_string(),
    }
}

/// "snapshot ok 2026-12-25_14:30": the job's title, how it went, when
fn last(line: &str) -> Option<(String, bool, String)> {
    let w: Vec<&str> = line.split_whitespace().collect();
    if w.len() < 3 {
        return None;
    }
    let t = JOBS.iter().find(|j| j.0 == w[0]).map(|j| j.1).unwrap_or(match w[0] {
        "install" => "Installing from a file",
        "fix" => "Fix it for me",
        "bring" => "The system brought back",
        "boot" | "boot-kept" => "The kernel brought back",
        _ => "Another job",
    });
    // words between are the job's own: "bring newest ok ..."
    Some((crate::i18n::tr(t), w[w.len() - 2] == "ok", when(w[w.len() - 1])))
}

pub fn page(ui: &AppWindow, _st: &State, key: &str) -> Option<(String, Vec<SRow>)> {
    if key != "rescue" {
        return None;
    }
    let i = ui.global::<Icons>();
    let armed = ARMED.with(|a| a.borrow().clone());
    let mut v = vec![note("A small system of its own beside this one. It can help when this one can't"), h("Do it now")];
    // both come out of one build with one version; the recovery leaves its own here
    let (rec, sys) = (read("recovery"), include_str!("../../../RELEASE").trim());
    if !rec.is_empty() {
        v.insert(0, val("", "Version", &rec));
        if rec != sys {
            v.insert(1, note("The recovery and the system are of two versions. Install the whole update to bring them together"));
        }
    }
    for (w, t, s) in JOBS {
        let s = if armed == w { "Tap again: the tablet restarts, does it and comes back by itself" } else { s };
        let g = match w {
            "snapshot" => i.get_backup_f(),
            "repair" => i.get_shield_f(),
            "health" => i.get_search(),
            _ => i.get_doc_f(),
        };
        v.push(row(&format!("pl:rv:{w}"), t, s, g));
    }
    let zip = CHOSEN.with(|c| c.borrow().clone());
    v.push(h("Install from a file"));
    match &zip {
        Some(p) => {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let s = if armed == "zip" { "Tap again: the tablet restarts, does it and comes back by itself" } else { "System, kernel, recovery and start picture together. Your files stay" };
            v.push(row("pl:rvzip", &name, s, i.get_update()));
            v.push(row("pl:rvpick", "Choose another file", "", i.get_folder_f()));
        }
        None => v.push(row("pl:rvpick", "Choose a NOXEN ZIP", "The recovery checks it, installs it and comes back by itself", i.get_folder_f())),
    }
    v.push(h("Kept systems"));
    let kept = snapshots();
    if kept.is_empty() {
        v.push(note("None yet. Keep one before an update: it is the way back"));
    }
    for (n, size, ver) in &kept {
        v.push(val("", &when(n), &format!("{ver}   {size}")));
    }
    if !kept.is_empty() {
        v.push(note("They are brought back in the recovery itself, because this system can't be replaced while it runs"));
    }
    if let Some((t, ok, at)) = last(&read("last")) {
        v.push(h("Last job"));
        v.push(val("", &t, &format!("{}   {at}", crate::i18n::tr(if ok { "It went well" } else { "It failed" }))));
        if !read("out.txt").is_empty() {
            v.push(nav("nav:rescueout", "What it said", "", i.get_doc_f()));
        }
    }
    v.push(h("If it is lost or does not start"));
    let own = owner();
    v.push(row("pl:rvowner", "Number to call when it is found", if own.is_empty() { "Shown on the recovery's first page. Empty now" } else { &own }, i.get_user_f()));
    let off = dir().join("unguarded").exists();
    v.push(row("pl:rvguard", if off { "Turn the boot guard on" } else { "Turn the boot guard off" }, if off { "It is off: failed starts are not helped" } else { "It is on: after failed starts it tries a safe one, then the interface before, then the recovery" }, i.get_security_f()));
    v.push(row(if armed == "go" { "act:torecovery" } else { "pl:rv:go" }, "Restart to NOXEN Recovery", if armed == "go" { "Tap again: open apps close" } else { "Going back, starting over, memory card, screen tests" }, i.get_restart()));
    Some((crate::i18n::tr("NOXEN Recovery"), v))
}

/// What the last job wrote
pub fn said() -> Vec<SRow> {
    read("out.txt").lines().rev().take(60).collect::<Vec<_>>().into_iter().rev().filter(|l| !l.trim().is_empty()).map(note).collect()
}

fn owner() -> String {
    read("look").lines().find_map(|l| l.strip_prefix("owner=")).unwrap_or("").to_string()
}

/// The recovery speaks the system's language and knows whom to call. Written
/// when one of them changed
pub fn look(owner_now: Option<&str>) {
    let own = owner_now.map(clean).unwrap_or_else(owner);
    let lang = if crate::i18n::current().starts_with("ar") { "ar" } else { "en" };
    if read("look") != format!("lang={lang}\nowner={own}") {
        crate::system::helper(&["rescue", "look", lang, &own]);
    }
}

/// A number or an address: nothing that means something to a script or a page
fn clean(t: &str) -> String {
    t.chars().filter(|c| c.is_ascii_alphanumeric() || " .@_+-".contains(*c)).take(40).collect::<String>().trim().to_string()
}

pub fn act(ui: &AppWindow, k: &str, arg: &str) -> bool {
    match k {
        "rv" => {
            let sure = ARMED.with(|a| a.replace(arg.to_string()) == arg);
            if sure && JOBS.iter().any(|j| j.0 == arg) {
                ARMED.with(|a| a.borrow_mut().clear());
                let w = arg.to_string();
                ui.global::<Shell>().set_powering("reboot".into());
                std::thread::spawn(move || {
                    look(None);
                    if !crate::system::helper(&["rescue", "ask", &w]) {
                        let _ = slint::invoke_from_event_loop(|| {
                            if let Some(ui) = ui_handle() {
                                ui.global::<Shell>().set_powering("".into());
                                crate::controller::toast(&ui, "This tablet's recovery can't do that yet");
                            }
                        });
                    }
                });
                return true;
            }
        }
        "rvpick" => {
            #[cfg(feature = "native")]
            crate::ctl_pick::ask(ui, "Choose a NOXEN ZIP", false, false, "", |files| {
                let (Some(ui), Some(f)) = (ui_handle(), files.and_then(|f| f.into_iter().next())) else { return };
                if sealed(Path::new(&f)) {
                    CHOSEN.with(|c| *c.borrow_mut() = Some(f.into()));
                    crate::ctl_settings::refresh(&ui);
                } else {
                    crate::controller::toast(&ui, "That's not a NOXEN ZIP");
                }
            });
            return true;
        }
        "rvzip" => {
            let sure = ARMED.with(|a| a.replace("zip".into()) == "zip");
            if let (true, Some(p)) = (sure, CHOSEN.with(|c| c.borrow().clone())) {
                ARMED.with(|a| a.borrow_mut().clear());
                ui.global::<Shell>().set_powering("reboot".into());
                std::thread::spawn(move || {
                    look(None);
                    if !crate::system::helper(&["rescue", "install", &p.to_string_lossy()]) {
                        let _ = slint::invoke_from_event_loop(|| {
                            if let Some(ui) = ui_handle() {
                                ui.global::<Shell>().set_powering("".into());
                                crate::controller::toast(&ui, "The recovery can't take this file. Put it in Downloads, with a simple name");
                            }
                        });
                    }
                });
                return true;
            }
        }
        "rvowner" => {
            crate::plus::ask_about(ui, "rvowner", "Number to call when it is found", "+20 …");
            return true;
        }
        "rvguard" => {
            let on = dir().join("unguarded").exists();
            crate::system::helper(&["rescue", if on { "guard-on" } else { "guard-off" }]);
        }
        _ => return false,
    }
    crate::ctl_settings::refresh(ui);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_job_is_read() {
        let (_, ok, at) = last("bring newest ok 2026-12-25_14:30").unwrap();
        assert!(ok && at == "2026-12-25  14:30");
        assert!(!last("repair failed 2026-12-25_14:30").unwrap().1);
        assert!(last("").is_none() && last("x").is_none());
    }

    #[test]
    fn a_seal_is_seen() {
        let p = std::env::temp_dir().join(format!("noxen-seal-{}.zip", std::process::id()));
        let mut d = vec![7u8; 4000];
        std::fs::write(&p, &d).unwrap();
        assert!(!sealed(&p));
        d.extend(b"NOXENSIG");
        d.extend([1u8; 512]);
        std::fs::write(&p, &d).unwrap();
        assert!(sealed(&p));
        std::fs::remove_file(&p).unwrap();
        assert!(!sealed(&p));
    }

    #[test]
    fn the_owner_cannot_write_orders() {
        assert_eq!(clean("+20 100\nlang=<ar>\"; rm -rf /"), "+20 100langar rm -rf");
        assert!(clean(&"9".repeat(99)).len() == 40);
    }
}
