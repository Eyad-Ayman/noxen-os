//! What NOXEN does by the clock (quiet hours, Battery Saver at night, a new
//! wallpaper every day) and the list of past notifications.
//!
//! A schedule acts once when its hours begin and once when they end: what
//! the user changes by hand in between stays as they left it.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};

use chrono::{Datelike, Local, Timelike};
use slint::ComponentHandle;

use crate::controller::shared;
use crate::{AppWindow, Perf, Style, Sys};

/// Battery Saver, as the speed modes count them
const SAVER: i32 = 2;
/// The pictures that come with NOXEN: the daily wallpaper goes around these
const PICTURES: i32 = 17;
const KEEP: usize = 200;

#[derive(Clone)]
pub struct Past {
    pub app: String,
    pub title: String,
    pub text: String,
    pub when: String,
}

thread_local! {
    static PAST: RefCell<VecDeque<Past>> = const { RefCell::new(VecDeque::new()) };
}

/// Every notification passes here. In memory only: a restart forgets them
pub fn remember(app: &str, title: &str, text: &str) {
    let locked = crate::guard::is_locked(app);
    let when = Local::now().format("%d %b, %H:%M").to_string();
    PAST.with(|p| {
        let mut p = p.borrow_mut();
        p.push_front(Past {
            app: app.into(),
            title: title.into(),
            // a locked app keeps its words to itself
            text: if locked { "Locked app".into() } else { text.into() },
            when,
        });
        p.truncate(KEEP);
    });
}

pub fn past() -> Vec<Past> {
    PAST.with(|p| p.borrow().iter().cloned().collect())
}

pub fn forget() {
    PAST.with(|p| p.borrow_mut().clear());
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Step {
    Begin,
    End,
    Nothing,
}

/// `running`: it began and has not ended yet
fn step(inside: bool, running: bool) -> Step {
    match (inside, running) {
        (true, false) => Step::Begin,
        (false, true) => Step::End,
        _ => Step::Nothing,
    }
}

fn next_picture(now: i32) -> i32 {
    if (0..PICTURES).contains(&now) { (now + 1) % PICTURES } else { 0 }
}

fn put(pairs: &[(&str, String)]) {
    let Some(st) = shared() else { return };
    let Ok(mut s) = st.try_borrow_mut() else { return };
    for (k, v) in pairs {
        s.store.data.prefs.insert((*k).into(), v.clone());
    }
    s.store.save();
}

/// Twice a minute with the screen on, and after a schedule is changed
pub fn tick(ui: &AppWindow) {
    let Some(st) = shared() else { return };
    let (prefs, dnd): (BTreeMap<String, String>, bool) = {
        let Ok(s) = st.try_borrow() else { return };
        let keys = ["quietsched", "quiet_on", "saversched", "saver_back", "wp_daily", "wp_day"];
        let p = keys.iter().filter_map(|k| Some((k.to_string(), s.store.data.prefs.get(*k)?.clone()))).collect();
        (p, s.toggle_on("dnd"))
    };
    let get = |k: &str| prefs.get(k).map(String::as_str).unwrap_or("");
    let now = Local::now();
    let min = now.hour() as i32 * 60 + now.minute() as i32;
    let sun = crate::ctl_weather::current_latlon()
        .and_then(|(la, lo)| crate::night::sun_times(la, lo, now.ordinal(), now.offset().local_minus_utc() / 60));
    let inside = |sched: &str| crate::night::active(false, sched, min, sun);

    // quiet hours. "1": Do Not Disturb was turned on here; "0": it already was
    match step(inside(get("quietsched")), !get("quiet_on").is_empty()) {
        Step::Begin => {
            put(&[("quiet_on", if dnd { "0" } else { "1" }.into())]);
            if !dnd {
                ui.global::<Sys>().invoke_toggle("dnd".into());
            }
        }
        Step::End => {
            put(&[("quiet_on", String::new())]);
            if get("quiet_on") == "1" && dnd {
                ui.global::<Sys>().invoke_toggle("dnd".into());
            }
        }
        Step::Nothing => {}
    }

    // Battery Saver by the clock: the mode before it comes back after
    let perf = ui.global::<Perf>();
    match step(inside(get("saversched")), !get("saver_back").is_empty()) {
        Step::Begin => {
            put(&[("saver_back", perf.get_mode().to_string())]);
            if perf.get_mode() != SAVER {
                perf.invoke_set_mode(SAVER);
            }
        }
        Step::End => {
            put(&[("saver_back", String::new())]);
            if let (Ok(back), SAVER) = (get("saver_back").parse::<i32>(), perf.get_mode()) {
                perf.invoke_set_mode(back);
            }
        }
        Step::Nothing => {}
    }

    // a new wallpaper with the first look of the day
    if get("wp_daily") == "1" {
        let today = now.format("%F").to_string();
        if get("wp_day") != today {
            put(&[("wp_day", today)]);
            // the day it is turned on keeps the picture
            if !get("wp_day").is_empty() {
                let g = ui.global::<Style>();
                g.invoke_set_wallpaper(next_picture(g.get_wallpaper()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acts_only_at_the_edges() {
        assert_eq!(step(true, false), Step::Begin);
        assert_eq!(step(true, true), Step::Nothing);
        assert_eq!(step(false, true), Step::End);
        assert_eq!(step(false, false), Step::Nothing);
    }

    #[test]
    fn pictures_go_around() {
        assert_eq!(next_picture(0), 1);
        assert_eq!(next_picture(PICTURES - 1), 0);
        // the user's own picture
        assert_eq!(next_picture(100), 0);
        assert_eq!(next_picture(-1), 0);
    }

    #[test]
    fn history_is_short_and_newest_first() {
        forget();
        for n in 0..KEEP + 5 {
            remember("mail", &n.to_string(), "");
        }
        assert_eq!(past().len(), KEEP);
        assert_eq!(past()[0].title, (KEEP + 4).to_string());
    }
}
