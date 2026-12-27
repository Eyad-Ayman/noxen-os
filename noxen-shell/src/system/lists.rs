//! Short lists the user writes in Settings, NOXEN Tools: tasks, days to
//! count down to, words that keep a notification quiet, and shortcuts the
//! keyboard writes out. One preference each, one line an entry.

use std::cell::RefCell;
use std::collections::BTreeMap;

use chrono::{Local, NaiveDate};

use crate::controller::State;

type Prefs = BTreeMap<String, String>;

/// (key, title, what to type, what tapping an entry does)
pub const KINDS: [(&str, &str, &str, &str); 11] = [
    ("tasks", "Tasks", "What is to be done. With a day it shows in Calendar too: 2027-06-15 18:00 Call the bank", "Tap a task when it is done"),
    ("later", "Read later", "A link: https://...", "Tap one to read it. Read, it leaves the list"),
    ("days", "Days left", "The date, then its name: 2027-06-15 Exams", "Tap one to remove it"),
    ("words", "Quiet words", "A word: notifications with it make no sound", "Tap one to remove it"),
    ("texts", "Typing shortcuts", "Shortcut = the whole text: addr = 12 Nile Street", "Type the shortcut, then a space. Tap one to remove it"),
    ("lessons", "Lessons", "Day, hour, name: Sun 10:00 Physics", "A notice ten minutes before, with the screen on. Tap one to remove it"),
    ("cards", "Revision cards", "Question = answer", "Tap one to remove it"),
    ("replies", "Ready answers", "A short answer: On my way", "They show when you answer a notification. Tap one to remove it"),
    ("links", "Downloads that go on", "The link: https://...", "Tap one to remove it"),
    ("home", "Devices of the home", "Name = its link: Lamp = http://192.168.1.9/toggle", "Tap one to remove it"),
    ("cmds", "Commands", "Name = the command", "Tap one to remove it"),
];

pub fn read(p: &Prefs, kind: &str) -> Vec<String> {
    p.get(&format!("ls_{kind}")).map(|t| t.lines().filter(|l| !l.trim().is_empty()).map(String::from).collect()).unwrap_or_default()
}

/// A task with a day, and with an hour or not: ("2027-06-15", "18:00", "Call")
fn dated(t: &str) -> Option<(String, String, String)> {
    let (d, rest) = t.split_once(' ')?;
    let d = NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()?.format("%Y-%m-%d").to_string();
    match rest.split_once(' ').map(|(h, r)| (chrono::NaiveTime::parse_from_str(h, "%H:%M"), r)) {
        Some((Ok(h), r)) => Some((d, h.format("%H:%M").to_string(), r.to_string())),
        _ => Some((d, String::new(), rest.to_string())),
    }
}

/// The tasks of one day: hour (or nothing) and what
pub fn tasks_on(p: &Prefs, day: &str) -> Vec<(String, String)> {
    let mut v: Vec<_> = read(p, "tasks").iter().filter_map(|t| dated(t)).filter(|t| t.0 == day).map(|t| (t.1, t.2)).collect();
    v.sort();
    v
}

fn write(s: &mut State, kind: &str, v: &[String]) {
    s.store.data.prefs.insert(format!("ls_{kind}"), v.join("\n"));
    s.store.save();
    if kind == "texts" {
        load(&s.store.data.prefs);
    }
}

/// The entry as kept, or what is wrong with it
fn clean(kind: &str, t: &str) -> Result<String, &'static str> {
    let t: String = t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(if kind == "links" { 2000 } else { 200 }).collect();
    if t.is_empty() {
        return Err("Nothing typed");
    }
    match kind {
        "days" => {
            let (d, name) = t.split_once(' ').ok_or("Type the date, then a name")?;
            let d = NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(|_| "Type the date like 2027-06-15")?;
            Ok(format!("{} {name}", d.format("%Y-%m-%d")))
        }
        "texts" => {
            let (a, b) = t.split_once('=').ok_or("Type it like: addr = 12 Nile Street")?;
            let (a, b) = (a.trim(), b.trim());
            if a.chars().count() < 2 || a.contains(' ') || b.is_empty() {
                return Err("The shortcut is one word of two letters or more");
            }
            Ok(format!("{a}={b}"))
        }
        "links" | "later" if !t.starts_with("http://") && !t.starts_with("https://") || t.contains(' ') => Err("A link starts with https://"),
        "home" | "cmds" => {
            let (a, b) = t.split_once('=').map(|(a, b)| (a.trim(), b.trim())).ok_or("Type it like: Name = what it does")?;
            if a.is_empty() || b.is_empty() {
                return Err("Type it like: Name = what it does");
            }
            if kind == "home" && !b.starts_with("http://") && !b.starts_with("https://") {
                return Err("The link starts with http://");
            }
            Ok(format!("{a}={b}"))
        }
        "lessons" => crate::more::lesson(&t).ok_or("Type it like: Sun 10:00 Physics"),
        "cards" => {
            let (q, a) = t.split_once('=').map(|(q, a)| (q.trim(), a.trim())).ok_or("Type it like: question = answer")?;
            if q.is_empty() || a.is_empty() { Err("Type it like: question = answer") } else { Ok(format!("{q}={a}")) }
        }
        _ => Ok(t),
    }
}

pub fn add(s: &mut State, kind: &str, t: &str) -> Result<(), &'static str> {
    let t = clean(kind, t)?;
    let mut v = read(&s.store.data.prefs, kind);
    if v.len() >= if kind == "cards" { 500 } else { 50 } {
        return Err("The list is full");
    }
    // the same shortcut twice: the new text wins
    if kind == "texts" {
        let short = t.split('=').next().unwrap_or("").to_string();
        v.retain(|x| x.split('=').next() != Some(short.as_str()));
    }
    if !v.contains(&t) {
        v.push(t);
    }
    if kind == "days" {
        v.sort();
    }
    if kind == "lessons" {
        v.sort_by_key(|l| crate::more::lesson_order(l));
    }
    write(s, kind, &v);
    Ok(())
}

pub fn remove(s: &mut State, kind: &str, i: usize) -> Option<String> {
    let mut v = read(&s.store.data.prefs, kind);
    let gone = (i < v.len()).then(|| v.remove(i))?;
    write(s, kind, &v);
    Some(gone)
}

/// (title, second line) of an entry
pub fn show(kind: &str, line: &str, today: NaiveDate) -> (String, String) {
    match kind {
        "days" => {
            let (d, name) = line.split_once(' ').unwrap_or(("", line));
            let left = NaiveDate::parse_from_str(d, "%Y-%m-%d").map(|d| (d - today).num_days()).unwrap_or(0);
            let words = match left {
                0 => "Today".to_string(),
                1 => "Tomorrow".to_string(),
                n if n > 1 => format!("{n} days left"),
                n => format!("{} days ago", -n),
            };
            (name.to_string(), words)
        }
        "texts" | "cards" | "home" | "cmds" => {
            let (a, b) = line.split_once('=').unwrap_or((line, ""));
            (a.to_string(), b.to_string())
        }
        _ => (line.to_string(), String::new()),
    }
}

/// How many wait, for the row that opens the list
pub fn summary(p: &Prefs, kind: &str) -> String {
    let v = read(p, kind);
    match (kind, v.first()) {
        (_, None) => "None yet".into(),
        ("days", _) => {
            let today = Local::now().date_naive();
            let next = v.iter().find(|l| l.as_str() >= today.format("%Y-%m-%d").to_string().as_str()).unwrap_or(&v[0]);
            let (a, b) = show(kind, next, today);
            format!("{a}: {b}")
        }
        _ => v.len().to_string(),
    }
}

pub fn quiet(p: &Prefs, title: &str, text: &str) -> bool {
    let all = format!("{title} {text}").to_lowercase();
    read(p, "words").iter().any(|w| all.contains(&w.to_lowercase()))
}

// ---------- The keyboard ----------

thread_local! {
    static TEXTS: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    /// the word being typed, no longer than the longest shortcut
    static WORD: RefCell<String> = const { RefCell::new(String::new()) };
}

pub fn load(p: &Prefs) {
    let v = read(p, "texts").iter().filter_map(|l| l.split_once('=')).map(|(a, b)| (a.to_string(), b.to_string())).collect();
    TEXTS.with(|t| *t.borrow_mut() = v);
}

/// A key of the on-screen keyboard. Some((letters to take back, text)) when
/// a space ends a shortcut. Nothing is kept but the current word
pub fn typed(key: &str) -> Option<(usize, String)> {
    if TEXTS.with(|t| t.borrow().is_empty()) {
        return None;
    }
    WORD.with(|w| {
        let mut w = w.borrow_mut();
        let mut c = key.chars();
        match (c.next(), c.next()) {
            (Some(' '), None) => {
                let word = std::mem::take(&mut *w);
                TEXTS.with(|t| t.borrow().iter().find(|(a, _)| *a == word).map(|(a, b)| (a.chars().count(), b.clone())))
            }
            (Some('\u{8}'), None) => {
                w.pop();
                None
            }
            (Some(c), None) if !c.is_control() && !c.is_whitespace() && !('\u{E000}'..='\u{F8FF}').contains(&c) => {
                // too long to be one: it stays wrong until the next space
                if w.chars().count() < 60 {
                    w.push(c);
                }
                None
            }
            _ => {
                w.clear();
                None
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefs(kind: &str, v: &str) -> Prefs {
        [(format!("ls_{kind}"), v.to_string())].into_iter().collect()
    }

    #[test]
    fn entries_are_checked() {
        assert_eq!(clean("tasks", "  buy   milk\n"), Ok("buy milk".into()));
        assert!(clean("tasks", "  ").is_err());
        assert_eq!(dated("2027-6-15 18:00 Call"), Some(("2027-06-15".into(), "18:00".into(), "Call".into())));
        assert_eq!(dated("2027-06-15 Call mum"), Some(("2027-06-15".into(), "".into(), "Call mum".into())));
        assert_eq!(dated("buy milk"), None);
        assert_eq!(clean("days", "2027-6-5 Exams"), Ok("2027-06-05 Exams".into()));
        assert!(clean("days", "Exams").is_err() && clean("days", "2027-13-05 Exams").is_err());
        assert_eq!(clean("texts", "addr = 12 Nile Street"), Ok("addr=12 Nile Street".into()));
        assert!(clean("texts", "a = b").is_err() && clean("texts", "two words = b").is_err());
    }

    #[test]
    fn days_left() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        assert_eq!(show("days", "2027-01-01 New year", d), ("New year".into(), "10 days left".into()));
        assert_eq!(show("days", "2026-12-22 Now", d).1, "Today");
        assert_eq!(show("days", "2026-12-20 Past", d).1, "2 days ago");
    }

    #[test]
    fn quiet_words() {
        let p = prefs("words", "Sale\nعرض");
        assert!(quiet(&p, "Shop", "Big SALE today") && quiet(&p, "", "عرض جديد"));
        assert!(!quiet(&p, "Mail", "Hello") && !quiet(&Prefs::new(), "a", "b"));
    }

    #[test]
    fn shortcuts() {
        load(&prefs("texts", "addr=12 Nile Street"));
        let write = |t: &str| t.chars().map(|c| typed(&c.to_string())).last().flatten();
        assert_eq!(write("addr "), Some((4, "12 Nile Street".into())));
        assert_eq!(write("addrs "), None);
        assert_eq!(write("addrs\u{8} "), Some((4, "12 Nile Street".into())));
        // part of a longer word
        assert_eq!(write("xaddr "), None);
        load(&Prefs::new());
        assert_eq!(write("addr "), None);
    }
}
