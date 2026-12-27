//! Command search: one field over everything. Apps, actions, settings,
//! notes, events, files, what you copied, past notifications and sums. With
//! nothing typed it shows the shelf (what you chose to keep) and the last
//! things you used.

use std::path::Path;

use slint::{ComponentHandle, SharedString};

use crate::controller::{self, glyph, model, shared, toast, ui_handle, State};
use crate::{AppWindow, CmdRow, Files, Icons, Nx, Settings};

const SHELF: usize = 20;

pub fn open(ui: &AppWindow) {
    fill(ui, "");
    let nx = ui.global::<Nx>();
    nx.set_reach(false);
    nx.set_cmd_open(true);
}

fn head(t: &str) -> CmdRow {
    CmdRow { title: crate::i18n::tr(t).into(), ..Default::default() }
}

fn line(key: String, title: &str, sub: &str, glyph: SharedString) -> CmdRow {
    CmdRow { key: key.into(), title: title.into(), sub: sub.into(), glyph, ..Default::default() }
}

/// One line of a longer text
fn short(t: &str) -> String {
    let one = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 90 { format!("{}…", one.chars().take(90).collect::<String>()) } else { one }
}

/// The start of a word counts more than its middle
fn rank(name: &str, q: &str) -> Option<u8> {
    let n = name.to_lowercase();
    if n.starts_with(q) {
        Some(0)
    } else if n.split_whitespace().any(|w| w.starts_with(q)) {
        Some(1)
    } else if n.contains(q) {
        Some(2)
    } else {
        None
    }
}

/// What was typed as a sum: at least one sign, nothing but a sum
pub fn sum(q: &str) -> Option<String> {
    let t: String = q.trim().trim_end_matches('=').replace('*', "×").replace('/', "÷").replace('-', "−").chars().filter(|c| !c.is_whitespace()).collect();
    if !t.chars().any(|c| c.is_ascii_digit()) || !t.chars().skip(1).any(|c| matches!(c, '+' | '−' | '×' | '÷' | '^' | '(')) {
        return None;
    }
    crate::calc::eval(&t).map(crate::calc::format_num)
}

// ---------- The shelf ----------

pub fn shelf(s: &State) -> Vec<String> {
    s.store.data.prefs.get("shelf").and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default()
}

/// Keep it, or let it go
fn keep(key: &str) {
    let Some(st) = shared() else { return };
    let Ok(mut s) = st.try_borrow_mut() else { return };
    let mut v = shelf(&s);
    if v.iter().any(|k| k == key) {
        v.retain(|k| k != key);
    } else {
        v.insert(0, key.to_string());
        v.truncate(SHELF);
    }
    if let Ok(t) = serde_json::to_string(&v) {
        s.store.data.prefs.insert("shelf".into(), t);
        s.store.save();
    }
}

fn file_row(ui: &AppWindow, p: &Path, sub: &str) -> Option<CmdRow> {
    let name = p.file_name()?.to_string_lossy().to_string();
    let i = ui.global::<Icons>();
    let g = match crate::files::kind_of(&name, false) {
        crate::files::Kind::Image => i.get_picture_f(),
        crate::files::Kind::Video => i.get_video_f(),
        crate::files::Kind::Audio => i.get_music_f(),
        _ => i.get_doc_f(),
    };
    let mut r = line(format!("file:{}", p.display()), &name, sub, g);
    r.can_keep = true;
    Some(r)
}

fn clip_row(ui: &AppWindow, t: &str) -> CmdRow {
    let mut r = line(format!("clip:{t}"), &short(t), "", ui.global::<Icons>().get_copy());
    r.can_keep = true;
    r
}

fn app_row(ui: &AppWindow, id: &str, name: &str, icon: Option<&Path>) -> CmdRow {
    let mut r = line(format!("app:{id}"), &crate::i18n::tr(name), "", glyph(ui, id));
    if let Some(img) = icon.and_then(crate::icons::picture) {
        r.picture = img;
        r.has_picture = true;
    }
    r
}

fn start_rows(ui: &AppWindow, s: &State) -> Vec<CmdRow> {
    let mut v = Vec::new();
    let kept = shelf(s);
    let rows: Vec<CmdRow> = kept
        .iter()
        .filter_map(|k| match k.split_once(':')? {
            ("clip", t) => Some(clip_row(ui, t)),
            ("file", p) if Path::new(p).exists() => file_row(ui, Path::new(p), ""),
            _ => None,
        })
        .collect();
    if !rows.is_empty() {
        v.push(head("Shelf"));
        v.extend(rows);
    }
    let cat = controller::catalog();
    let recent: Vec<CmdRow> = s
        .recents
        .iter()
        .take(4)
        .filter_map(|r| cat.iter().find(|a| a.0 == r.id))
        .map(|(id, n, _, icon)| app_row(ui, id, n, icon.as_deref()))
        .collect();
    if !recent.is_empty() {
        v.push(head("Recent apps"));
        v.extend(recent);
    }
    let clips = controller::clips();
    if !clips.is_empty() {
        v.push(head("Copied"));
        v.extend(clips.iter().take(6).map(|t| clip_row(ui, t)));
    }
    let mut files: Vec<_> = s.fx.all.iter().collect();
    files.sort_by_key(|e| std::cmp::Reverse(e.modified));
    if !files.is_empty() {
        v.push(head("Recent files"));
        v.extend(files.iter().take(8).filter_map(|e| file_row(ui, &e.path, &controller::when(e.modified, chrono::Local::now().naive_local()))));
    }
    v
}

fn found(ui: &AppWindow, s: &State, q: &str) -> Vec<CmdRow> {
    let i = ui.global::<Icons>();
    let mut v = Vec::new();
    let mut group = |name: &str, mut rows: Vec<(u8, CmdRow)>, most: usize| {
        if rows.is_empty() {
            return;
        }
        rows.sort_by_key(|(r, _)| *r);
        v.push(head(name));
        v.extend(rows.into_iter().take(most).map(|(_, r)| r));
    };
    if let Some(r) = sum(q) {
        group("Calculator", vec![(0, line(format!("clip:{r}"), &r, &crate::i18n::tr("Tap to copy"), i.get_app_calculator()))], 1);
    }
    group(
        "Apps",
        controller::catalog().iter().filter(|a| !crate::nx::unsearchable(s, &a.0)).filter_map(|(id, n, _, icon)| Some((rank(&crate::i18n::tr(n), q).or_else(|| rank(n, q))?, app_row(ui, id, n, icon.as_deref())))).collect(),
        8,
    );
    group(
        "Actions",
        crate::nx::ACTIONS
            .iter()
            .filter(|(id, _)| *id != "search")
            .filter_map(|(id, n)| {
                let shown = crate::i18n::tr(n);
                Some((rank(&shown, q).or_else(|| rank(n, q))?, line(format!("act:{id}"), &shown, "", i.get_bolt_f())))
            })
            .collect(),
        6,
    );
    // Settings builds its pages to search them: from the third letter
    if q.chars().count() >= 3 {
        group(
            "Settings",
            crate::ctl_settings::search(ui, s, q).into_iter().map(|r| (0, line(r.key.to_string(), &r.title, &r.subtitle, i.get_gear_f()))).collect(),
            8,
        );
    }
    if q.chars().count() >= 2 {
        // the first meaning is what a tap copies
        let said = crate::words::meaning(q).map(|(w, m)| line(format!("clip:{}", m.split("; ").next().unwrap_or(&m)), &m, &w, i.get_globe()));
        group("Dictionary", said.map(|r| (0, r)).into_iter().collect(), 1);
    }
    let notes = &s.store.data.notes;
    group(
        "Notes",
        notes
            .iter()
            // a locked app keeps its words to itself
            .filter(|_| !crate::guard::is_locked("notes"))
            .filter_map(|n| {
                let text = if n.checklist { n.items.iter().map(|x| x.text.as_str()).collect::<Vec<_>>().join(", ") } else { n.body.clone() };
                let r = rank(&n.title, q).or_else(|| rank(&text, q).map(|r| r + 3))?;
                let title = if n.title.is_empty() { short(&text) } else { n.title.clone() };
                Some((r, line("app:notes".into(), &title, &short(&text), i.get_app_notes())))
            })
            .collect(),
        5,
    );
    group(
        "Events",
        s.store
            .data
            .events
            .iter()
            .filter(|_| !crate::guard::is_locked("calendar"))
            .filter_map(|e| Some((rank(&e.title, q)?, line("app:calendar".into(), &e.title, &format!("{} {}", e.date, e.time), i.get_app_calendar()))))
            .collect(),
        4,
    );
    if !crate::guard::is_locked("files") {
        group("Files", s.fx.all.iter().filter_map(|e| Some((rank(&e.name, q)?, file_row(ui, &e.path, &crate::files::human_size(e.size))?))).collect(), 10);
    }
    group("Copied", controller::clips().iter().filter_map(|t| Some((rank(t, q)?, clip_row(ui, t)))).collect(), 5);
    group(
        "Past notifications",
        crate::daily::past()
            .iter()
            .filter_map(|n| Some((rank(&n.title, q).or_else(|| rank(&n.text, q))?, line("nav:notifhist".into(), &n.title, &format!("{}  ·  {}", n.when, n.text), glyph(ui, &n.app)))))
            .collect(),
        6,
    );
    v
}

fn fill(ui: &AppWindow, q: &str) {
    let Some(st) = shared() else { return };
    let Ok(s) = st.try_borrow() else { return };
    let q = q.trim().to_lowercase();
    let mut v = if q.is_empty() { start_rows(ui, &s) } else { found(ui, &s, &q) };
    let kept = shelf(&s);
    for r in v.iter_mut().filter(|r| r.can_keep) {
        r.kept = kept.iter().any(|k| k == r.key.as_str());
    }
    ui.global::<Nx>().set_cmd_rows(model(v));
}

/// Copies from the shell itself: the interface does it with a text field
pub fn copy(ui: &AppWindow, t: &str) {
    let nx = ui.global::<Nx>();
    nx.set_copy_text(t.into());
    nx.set_copy_seq(nx.get_copy_seq().wrapping_add(1));
    toast(ui, "Copied");
}

fn go(ui: &AppWindow, key: &str) {
    let Some((kind, what)) = key.split_once(':') else { return };
    match kind {
        "app" => crate::nx::open_app(ui, what),
        "act" => crate::nx::run(what),
        "nav" => {
            crate::nx::open_app(ui, "settings");
            let page = what.to_string();
            let w = ui.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(60), move || {
                if let Some(ui) = w.upgrade() {
                    // a PIN is asked first: the page waits for nobody
                    if ui.global::<crate::Shell>().get_app_id() == "settings" {
                        ui.global::<Settings>().invoke_open_page(page.into());
                    }
                }
            });
        }
        "clip" => copy(ui, what),
        "file" => open_file(ui, Path::new(what)),
        _ => {}
    }
}

/// One file in Files' own viewer
pub fn open_file(ui: &AppWindow, p: &Path) {
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let Some(e) = p.parent().map(|d| crate::files::list(d, false)).and_then(|l| l.into_iter().find(|e| e.name == name)) else {
        toast(ui, "This file is gone");
        return;
    };
    crate::nx::open_app(ui, "files");
    let w = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(500), move || {
        let (Some(ui), Some(st)) = (w.upgrade(), shared()) else { return };
        if ui.global::<crate::Shell>().get_app_id() != "files" {
            return;
        }
        {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            s.fx.sel.clear();
            s.fx.list = vec![e];
        }
        ui.global::<Files>().invoke_open(0);
    });
}

pub fn wire(ui: &AppWindow) {
    let nx = ui.global::<Nx>();
    nx.on_cmd_find(|q| {
        if let Some(ui) = ui_handle() {
            fill(&ui, &q);
        }
    });
    nx.on_cmd_run(|key| {
        let Some(ui) = ui_handle() else { return };
        ui.global::<Nx>().set_cmd_open(false);
        go(&ui, &key);
    });
    nx.on_cmd_keep(|key, q| {
        keep(&key);
        if let Some(ui) = ui_handle() {
            fill(&ui, &q);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums() {
        assert_eq!(sum("2+3*4").as_deref(), Some("14"));
        assert_eq!(sum("10 / 4 =").as_deref(), Some("2.5"));
        assert_eq!(sum("2024"), None);
        assert_eq!(sum("-5"), None);
        assert_eq!(sum("wi-fi"), None);
        assert_eq!(sum("mp3-player"), None);
    }

    #[test]
    fn ranks() {
        assert_eq!(rank("Notes", "no"), Some(0));
        assert_eq!(rank("Quick note", "no"), Some(1));
        assert_eq!(rank("Piano", "no"), Some(2));
        assert_eq!(rank("Files", "no"), None);
    }

    #[test]
    fn one_line() {
        assert_eq!(short("a\n  b\tc"), "a b c");
        assert_eq!(short(&"x".repeat(200)).chars().count(), 91);
    }
}
