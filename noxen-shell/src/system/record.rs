//! The voice recorder: marks while it records, and a recording that belongs to
//! a note. The files are ordinary ones in Recordings, the marks lie beside each
//! as a small text, so any other program can play and move them.
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Instant;

use slint::ComponentHandle;

use crate::controller::{toast, ui_handle, State};
use crate::ctl_settings::{act as row, danger, h, note, val};
use crate::{AppWindow, Icons, Notes, SRow};

struct Now {
    child: Child,
    path: PathBuf,
    since: Instant,
    marks: Vec<u32>,
}

thread_local! {
    static NOW: RefCell<Option<Now>> = const { RefCell::new(None) };
    static TICK: slint::Timer = slint::Timer::default();
    static OPEN: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    static ARMED: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

fn dir() -> PathBuf {
    crate::files::home().join("Recordings")
}

fn clock(s: u32) -> String {
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn marks_of(p: &Path) -> Vec<u32> {
    std::fs::read_to_string(p.with_extension("marks")).unwrap_or_default().lines().filter_map(|l| l.trim().parse().ok()).collect()
}

/// "Note 12 2026-12-25 15.40": the note's number is in the name, so the link
/// lives as long as the file does
fn name_for(note: Option<i32>, at: &str) -> String {
    match note {
        Some(n) => format!("Note {n} {at}.wav"),
        None => format!("Recording {at}.wav"),
    }
}

fn note_of(p: &Path) -> Option<i32> {
    p.file_name()?.to_str()?.strip_prefix("Note ")?.split(' ').next()?.parse().ok()
}

/// Newest first
fn all() -> Vec<PathBuf> {
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "wav"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).collect()
}

/// 16-bit mono at 48 kHz is 96 000 bytes a second
fn length(p: &Path) -> u32 {
    (std::fs::metadata(p).map(|m| m.len()).unwrap_or(0).saturating_sub(44) / 96_000) as u32
}

pub fn running() -> bool {
    NOW.with(|n| n.borrow().is_some())
}

fn show(ui: &AppWindow) {
    let t = NOW.with(|n| n.borrow().as_ref().map(|n| clock(n.since.elapsed().as_secs() as u32)));
    let g = ui.global::<Notes>();
    g.set_recording(t.unwrap_or_default().into());
    crate::ctl_settings::refresh_if(ui, "recorder");
}

pub fn start(ui: &AppWindow, note: Option<i32>) {
    if running() {
        return;
    }
    if crate::plus::pref("nx_nomic").as_deref() == Some("1") {
        toast(ui, "The microphone is turned off in Security & privacy");
        return;
    }
    let _ = std::fs::create_dir_all(dir());
    let path = crate::files::free_name(&dir(), &name_for(note, &chrono::Local::now().format("%F %H.%M").to_string()));
    let child = Command::new("arecord").args(["-q", "-f", "S16_LE", "-c", "1", "-r", "48000"]).arg(&path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    let Ok(child) = child else {
        toast(ui, "The microphone did not open");
        return;
    };
    NOW.with(|n| *n.borrow_mut() = Some(Now { child, path, since: Instant::now(), marks: Vec::new() }));
    TICK.with(|t| {
        t.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(1), || {
            let Some(ui) = ui_handle() else { return };
            // it ended by itself: no microphone, or no room left
            let over = NOW.with(|n| n.borrow_mut().as_mut().is_some_and(|n| !matches!(n.child.try_wait(), Ok(None))));
            if over {
                stop(&ui);
                toast(&ui, "The recording stopped by itself");
            } else {
                show(&ui);
            }
        });
    });
    show(ui);
}

pub fn mark(ui: &AppWindow) {
    let t = NOW.with(|n| {
        n.borrow_mut().as_mut().map(|n| {
            let t = n.since.elapsed().as_secs() as u32;
            if n.marks.last() != Some(&t) {
                n.marks.push(t);
            }
            t
        })
    });
    if let Some(t) = t {
        toast(ui, &format!("{} {}", crate::i18n::tr("Marked at"), clock(t)));
        show(ui);
    }
}

pub fn stop(ui: &AppWindow) {
    TICK.with(|t| t.stop());
    if let Some(mut n) = NOW.with(|n| n.borrow_mut().take()) {
        // asked to end, not killed: it then writes the length into the file
        let _ = Command::new("kill").args(["-INT", &n.child.id().to_string()]).status();
        if !n.marks.is_empty() {
            let t: String = n.marks.iter().map(|m| format!("{m}\n")).collect();
            let _ = std::fs::write(n.path.with_extension("marks"), t);
        }
        std::thread::spawn(move || {
            let _ = n.child.wait();
        });
    }
    show(ui);
}

/// From a second of it: the player begins there
fn play(ui: &AppWindow, p: &Path, from: u32) {
    if from == 0 {
        crate::ctl_audio::play_file(ui, p);
        return;
    }
    let cut = std::env::temp_dir().join("noxen-from-mark.wav");
    let p = p.to_path_buf();
    crate::bg(move || {
        // 16-bit mono: the place is a sum, no program is needed
        let ok = (|| {
            let b = std::fs::read(&p).ok()?;
            let at = 44 + from as usize * 96_000;
            let data = b.get(at..)?;
            let mut out = b.get(..44)?.to_vec();
            out[4..8].copy_from_slice(&(36 + data.len() as u32).to_le_bytes());
            out[40..44].copy_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(data);
            std::fs::write(&cut, out).ok()
        })();
        let _ = slint::invoke_from_event_loop(move || {
            if let (Some(()), Some(ui)) = (ok, ui_handle()) {
                crate::ctl_audio::play_file(&ui, &cut);
            }
        });
    });
}

pub fn page(ui: &AppWindow, _st: &State, key: &str) -> Option<(String, Vec<SRow>)> {
    if key != "recorder" {
        return None;
    }
    let i = ui.global::<Icons>();
    let mut v = Vec::new();
    let now = NOW.with(|n| n.borrow().as_ref().map(|n| (n.since.elapsed().as_secs() as u32, n.marks.clone())));
    match now {
        Some((t, marks)) => {
            v.push(val("", "Recording", &clock(t)));
            v.push(row("pl:recmark", "Mark this moment", &marks.iter().map(|m| clock(*m)).collect::<Vec<_>>().join("  "), i.get_star_f()));
            v.push(row("pl:recstop", "Stop", "", i.get_check()));
        }
        None => v.push(row("pl:recstart", "Record", "It goes on with the screen off. Mark the moments you want to find again", i.get_bell_f())),
    }
    let list = all();
    if list.is_empty() {
        v.push(note("Recordings are kept in Files, in the folder Recordings"));
    } else {
        v.push(h("Recordings"));
    }
    let open = OPEN.with(|o| o.borrow().clone());
    for (n, p) in list.iter().enumerate().take(100) {
        let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        v.push(row(&format!("pl:recopen:{n}"), &name, &clock(length(p)), i.get_bell_f()));
        if open.as_ref() == Some(p) {
            v.push(row(&format!("pl:recplay:{n}/0"), "Play it from the start", "", i.get_play_f()));
            for m in marks_of(p) {
                v.push(row(&format!("pl:recplay:{n}/{m}"), &format!("{} {}", crate::i18n::tr("From the mark at"), clock(m)), "", i.get_star_f()));
            }
            let sure = ARMED.with(|a| a.borrow().as_ref() == Some(p));
            v.push(danger(&format!("pl:recdel:{n}"), "Delete it", if sure { "Tap again to delete it" } else { "" }));
        }
    }
    Some(("Voice recorder".into(), v))
}

pub fn act(ui: &AppWindow, k: &str, arg: &str) -> bool {
    let nth = |a: &str| a.parse::<usize>().ok().and_then(|n| all().into_iter().nth(n));
    match k {
        "recstart" => start(ui, None),
        "recstop" => stop(ui),
        "recmark" => mark(ui),
        "recopen" => {
            let p = nth(arg);
            ARMED.with(|a| a.borrow_mut().take());
            OPEN.with(|o| {
                let mut o = o.borrow_mut();
                *o = if *o == p { None } else { p };
            });
        }
        "recplay" => {
            if let Some((n, t)) = arg.split_once('/') {
                if let Some(p) = nth(n) {
                    play(ui, &p, t.parse().unwrap_or(0));
                }
            }
        }
        "recdel" => {
            if let Some(p) = nth(arg) {
                if ARMED.with(|a| a.replace(Some(p.clone()))) == Some(p.clone()) {
                    let _ = std::fs::remove_file(p.with_extension("marks"));
                    let _ = std::fs::remove_file(&p);
                    ARMED.with(|a| a.borrow_mut().take());
                }
            }
        }
        _ => return false,
    }
    crate::ctl_settings::refresh(ui);
    true
}

pub fn wire(ui: &AppWindow) {
    let g = ui.global::<Notes>();
    let w = ui.as_weak();
    g.on_record(move |id| {
        let Some(ui) = w.upgrade() else { return };
        if running() {
            stop(&ui);
            let n = all().iter().filter(|p| note_of(p) == Some(id)).count() as i32;
            ui.global::<Notes>().set_sounds(n);
        } else {
            start(&ui, Some(id));
        }
    });
    g.on_count_sounds(|id| all().iter().filter(|p| note_of(p) == Some(id)).count() as i32);
    let w = ui.as_weak();
    g.on_play_sound(move |id| {
        let Some(ui) = w.upgrade() else { return };
        // the newest of this note; the others are in the recorder's list
        if let Some(p) = all().into_iter().find(|p| note_of(p) == Some(id)) {
            play(&ui, &p, 0);
        }
    });
    let w = ui.as_weak();
    g.on_mark(move || {
        if let Some(ui) = w.upgrade() {
            mark(&ui);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_is_in_the_name() {
        let n = name_for(Some(12), "2026-12-25 15.40");
        assert_eq!(note_of(Path::new(&n)), Some(12));
        assert_eq!(note_of(Path::new(&name_for(None, "x"))), None);
        assert_eq!(clock(75), "1:15");
        assert_eq!(clock(3700), "1:01:40");
    }
}
