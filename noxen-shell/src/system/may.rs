//! "May this app see your photos and files?": an Android app asks while it
//! runs, as on any Android tablet. The question names the app that is on the
//! screen and nothing else; Allow is the same switch as in Settings > Apps.
//! What an app sees is decided when it starts (its sandbox), so after Allow
//! it starts again. Said no twice: it is not asked again, the switch stays.

use crate::{AppWindow, PRow, Plus, Shell};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;

type Answer = Box<dyn FnOnce(bool)>;

struct Asked {
    app: String,
    what: Vec<&'static str>,
    answers: Vec<Answer>,
}

thread_local! {
    static ASKED: RefCell<Option<Asked>> = const { RefCell::new(None) };
}

/// Refusals so far, "app:what=n,…"
fn refusals(text: &str, app: &str, what: &str) -> u32 {
    let k = format!("{app}:{what}");
    text.split(',').filter_map(|e| e.split_once('=')).find(|(a, _)| *a == k).and_then(|(_, n)| n.parse().ok()).unwrap_or(0)
}

fn one_more(text: &str, app: &str, what: &str) -> String {
    let (k, n) = (format!("{app}:{what}"), refusals(text, app, what) + 1);
    let mut v: Vec<String> = text.split(',').filter(|e| !e.is_empty() && e.split('=').next() != Some(&k)).map(String::from).collect();
    v.push(format!("{k}={n}"));
    v.join(",")
}

fn kept() -> String {
    crate::controller::shared().and_then(|s| s.try_borrow().ok().and_then(|s| s.store.data.prefs.get("may_refused").cloned())).unwrap_or_default()
}

/// What of `wanted` has to be asked: None when there is nothing to ask and the
/// answer is no
fn to_ask(app: &str, wanted: &[String], no: &str) -> Vec<&'static str> {
    let offers = crate::art::perms(app);
    ["files", "mic", "cam"]
        .into_iter()
        .filter(|w| wanted.iter().any(|x| x == w) && offers.iter().any(|o| o.0 == *w) && !crate::perms::killed(w) && refusals(no, app, w) < 2)
        .collect()
}

pub fn ask(ui: &AppWindow, app: &str, wanted: &[String], answer: impl FnOnce(bool) + 'static) {
    let g = ui.global::<Shell>();
    let front = g.get_app_open() && g.get_app_id() == app && g.get_screen() == crate::ScreenId::Home;
    let what = if front && crate::art::installed(app) { to_ask(app, wanted, &kept()) } else { Vec::new() };
    if what.is_empty() {
        eprintln!("may: {app} {wanted:?}: not asked");
        return answer(false);
    }
    // the same question again while it is on the screen: one question, both hear
    // the answer
    let mut answer: Option<Answer> = Some(Box::new(answer));
    ASKED.with(|a| {
        if let Some(a) = a.borrow_mut().as_mut().filter(|a| a.app == app && a.what == what) {
            a.answers.extend(answer.take());
        }
    });
    let Some(answer) = answer else { return };
    done(ui, Choice::Gone);
    // switched on in Settings while it ran: it only has to start again
    if what.iter().all(|w| crate::perms::allowed(app, w)) {
        return again(ui, app);
    }
    let tr = crate::i18n::tr;
    let name = crate::more::app_name(app);
    let title = tr(match what[0] {
        "files" => "May {} see your photos and files?",
        "mic" => "May {} use the microphone?",
        _ => "May {} use the camera?",
    })
    .replace("{}", &name);
    let row = |k: &str, t: &str, s: &str| PRow { key: k.into(), title: tr(t).into(), sub: tr(s).into(), ..Default::default() };
    let p = ui.global::<Plus>();
    p.set_sheet_title(title.into());
    p.set_sheet_rows(ModelRc::new(VecModel::from(vec![
        row("may:yes", "Allow", if what.len() > 1 { "Also the microphone or camera it asks for. It opens again by itself" } else { "It opens again by itself" }),
        row("may:no", "Don't allow", "You can change this in Settings > Apps"),
    ])));
    p.set_sheet_asks(true);
    p.set_sheet_on(true);
    eprintln!("may: {app} asks for {what:?}");
    ASKED.with(|a| *a.borrow_mut() = Some(Asked { app: app.to_string(), what, answers: vec![answer] }));
}

#[derive(Clone, Copy, PartialEq)]
pub enum Choice {
    Yes,
    No,
    /// the app or the screen went away under the question: no, and nobody
    /// refused anything
    Gone,
}

/// The person chose, or the question went away
pub fn done(ui: &AppWindow, choice: Choice) {
    let Some(a) = ASKED.with(|a| a.borrow_mut().take()) else { return };
    let p = ui.global::<Plus>();
    p.set_sheet_asks(false);
    p.set_sheet_on(false);
    if choice == Choice::Yes {
        for w in &a.what {
            crate::perms::set(&a.app, w, true);
        }
        again(ui, &a.app);
    } else {
        if choice == Choice::No {
            let mut t = kept();
            for w in &a.what {
                t = one_more(&t, &a.app, w);
            }
            crate::controller::remember("may_refused", t);
        }
        for say in a.answers {
            say(false);
        }
    }
}

fn again(ui: &AppWindow, app: &str) {
    #[cfg(feature = "native")]
    {
        crate::ctl_wl::kill_app(app);
        let (w, app) = (ui.as_weak(), app.to_string());
        slint::Timer::single_shot(std::time::Duration::from_millis(500), move || {
            if let Some(ui) = w.upgrade() {
                crate::ctl_wl::open(&ui, &app, true);
            }
        });
    }
    #[cfg(not(feature = "native"))]
    let _ = (ui, app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_is_counted() {
        let t = one_more("", "a.b", "files");
        assert_eq!((t.as_str(), refusals(&t, "a.b", "files"), refusals(&t, "a.b", "mic"), refusals(&t, "a.bc", "files")), ("a.b:files=1", 1, 0, 0));
        let t = one_more(&one_more(&t, "a.b", "mic"), "a.b", "files");
        assert_eq!((refusals(&t, "a.b", "files"), refusals(&t, "a.b", "mic")), (2, 1));
    }
}
