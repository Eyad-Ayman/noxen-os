//! The small things that make the tablet yours: actions for gestures and
//! keys, app pairs, hidden apps, an icon's own colours, the Dock that knows
//! the hour, snoozed notifications, Wi-Fi signal history and the Temporary
//! folder.
//!
//! Nothing here runs by itself while the screen is off: it answers a touch,
//! or rides on `daily::tick`.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::Duration;

use chrono::{Local, Timelike};
use slint::{Color, ComponentHandle, SharedString};

use crate::controller::{self, model, shared, toast, ui_handle, State};
use crate::{AppEntry, AppWindow, Audio, Letter, NotifItem, Nx, Perf, ScreenId, Shell, Sys, Theme, Wm};

// ---------- Actions ----------

/// What a gesture or a key can do: id, name. The name is what is saved, as
/// for the other choices in Settings
pub const ACTIONS: [(&str, &str); 40] = [
    ("widgets", "Arrange widgets"),
    ("search", "Command search"),
    ("home", "Go home"),
    ("back", "Go back"),
    ("recents", "Recent apps"),
    ("library", "App Library"),
    ("lily", "Lily"),
    ("controls", "Control Center"),
    ("notifs", "Notifications"),
    ("sleep", "Turn the screen off"),
    ("shot", "Take a screenshot"),
    ("torch", "Turn the flashlight on or off"),
    ("dnd", "Do Not Disturb on or off"),
    ("dark", "Dark theme on or off"),
    ("rotate", "Turn the screen"),
    ("reach", "Bring the top closer"),
    ("pair", "Open the last app pair"),
    ("desktop", "Desktop mode on or off"),
    ("note", "Quick note"),
    ("clean", "Free memory"),
    ("play", "Play or pause"),
    ("next", "Next song"),
    ("prev", "Previous song"),
    ("powermenu", "Power menu"),
    ("space", "Next Space"),
    ("hidden", "Hidden apps"),
    ("private", "Private files"),
    ("last", "Previous app"),
    ("reopen", "Reopen the last closed window"),
    ("shot5", "Screenshot in 5 seconds"),
    ("reading", "Reading mode on or off"),
    ("routine", "Run my routine"),
    ("tools", "NOXEN Tools"),
    ("speak", "Read the copied text aloud"),
    ("translate", "Translate the copied text"),
    ("magnify", "Magnify the screen"),
    ("frame", "Photo frame"),
    ("alike", "Close the apps like this one"),
    ("link", "Link a phone or a computer"),
    ("jot", "Write a task"),
];

/// Behind the lock screen only these work
fn safe_locked(id: &str) -> bool {
    matches!(id, "sleep" | "torch" | "play" | "next" | "prev")
}

pub fn action_of(label: &str) -> Option<&'static str> {
    ACTIONS.iter().find(|(_, n)| *n == label).map(|(id, _)| *id)
}

/// The choices of a gesture: nothing, the actions, then every app
pub fn choices() -> Vec<String> {
    let mut v = vec!["Off".to_string()];
    v.extend(ACTIONS.iter().map(|(_, n)| n.to_string()));
    v.extend(controller::app_names().into_iter().map(|(_, n)| n));
    v.extend(crate::plus::own_actions());
    v
}

/// Does what a gesture was set to. Always after the caller is done: most of
/// this needs the shell state the caller may hold
pub fn run_label(label: &str) {
    if label.is_empty() || label == "Off" {
        return;
    }
    let label = label.to_string();
    slint::Timer::single_shot(Duration::ZERO, move || {
        let Some(ui) = ui_handle() else { return };
        match action_of(&label) {
            Some(id) => act(&ui, id),
            None if label.starts_with("My: ") => {
                if !locked_screen(&ui) {
                    crate::plus::run_own(&label);
                }
            }
            None => {
                let app = crate::ctl_settings::shortcut_target(&ui, &label);
                if !app.is_empty() && !locked_screen(&ui) {
                    open_app(&ui, &app);
                }
            }
        }
    });
}

pub fn run(id: &str) {
    let id = id.to_string();
    slint::Timer::single_shot(Duration::ZERO, move || {
        if let Some(ui) = ui_handle() {
            act(&ui, &id);
        }
    });
}

fn locked_screen(ui: &AppWindow) -> bool {
    ui.global::<Shell>().get_screen() == ScreenId::Lock
}

/// An app from the middle of the screen
pub fn open_app(ui: &AppWindow, app: &str) {
    let w = ui.window().size().to_logical(ui.window().scale_factor());
    ui.global::<Shell>().invoke_open_app(app.into(), w.width / 2.0 - 28.0, w.height / 2.0 - 28.0, 56.0);
}

fn act(ui: &AppWindow, id: &str) {
    if locked_screen(ui) && !safe_locked(id) {
        return;
    }
    let (sh, wm, nx) = (ui.global::<Shell>(), ui.global::<Wm>(), ui.global::<Nx>());
    match id {
        "search" => crate::command::open(ui),
        // on the home itself: from an app it is gone to first
        "widgets" => {
            if sh.get_app_open() {
                controller::on_key(crate::keys::Key::Home);
            }
            wm.set_wedit(true);
        }
        "lily" => crate::lily::open(ui),
        "home" => controller::on_key(crate::keys::Key::Home),
        "back" => ui.invoke_hw_back(),
        "recents" => ui.invoke_hw_recents(),
        "library" => wm.set_library_open(!wm.get_library_open()),
        "controls" => sh.set_controls_open(!sh.get_controls_open()),
        "notifs" => wm.set_notifs_open(!wm.get_notifs_open()),
        "sleep" => controller::on_key(crate::keys::Key::Power),
        "shot" => wm.invoke_screenshot(),
        "torch" => ui.global::<Sys>().invoke_toggle("torcia".into()),
        "dnd" => ui.global::<Sys>().invoke_toggle("dnd".into()),
        "dark" => ui.global::<Sys>().invoke_toggle("dark".into()),
        "rotate" => sh.invoke_rotate_screen(),
        "reach" => nx.set_reach(!nx.get_reach()),
        "pair" => match pairs().last() {
            Some((a, b)) => open_pair(a, b, None),
            None => toast(ui, "No app pair yet: open two apps in Split View, then save them from the three dots"),
        },
        "desktop" => wm.invoke_set_mode(if wm.get_mode() == 1 { 0 } else { 1 }),
        "note" => wm.invoke_quick_note(),
        "clean" => ui.global::<Perf>().invoke_clean_ram(),
        "play" => ui.global::<Audio>().invoke_toggle(),
        "next" => ui.global::<Audio>().invoke_next(),
        "prev" => ui.global::<Audio>().invoke_prev(),
        "powermenu" => sh.set_power_menu(true),
        "space" => crate::flow::next_space(ui),
        "hidden" => open_hidden(ui),
        "private" => open_settings("private"),
        "last" => previous_app(ui),
        "reopen" => crate::wm::reopen(ui),
        "reading" => crate::flow::reading(ui),
        "routine" => crate::extra::routine(),
        "tools" => open_settings("tools"),
        "shot5" => {
            toast(ui, "Screenshot in 5 seconds");
            slint::Timer::single_shot(Duration::from_secs(5), || {
                if let Some(ui) = ui_handle() {
                    ui.global::<Wm>().invoke_screenshot();
                }
            });
        }
        id => {
            crate::plus::nx_act(ui, id);
        }
    }
}

/// The app that was on the screen before this one (on the home: the last one)
fn previous_app(ui: &AppWindow) {
    let sh = ui.global::<Shell>();
    let cur = if sh.get_app_open() { sh.get_app_id().to_string() } else { String::new() };
    let id = {
        let Some(st) = shared() else { return };
        let Ok(s) = st.try_borrow() else { return };
        s.recents.iter().map(|r| r.id.clone()).find(|id| *id != cur)
    };
    match id {
        Some(id) => open_app(ui, &id),
        None => toast(ui, "No other app opened yet"),
    }
}

/// The gestures: name in the interface, preference, what it does unless changed
const GESTURES: [(&str, &str, &str); 7] = [
    ("dbl", "g_dbl", "Off"),
    ("hold", "g_hold", "Arrange widgets"),
    ("edge-l", "g_edgel", "Off"),
    ("edge-r", "g_edger", "Off"),
    ("3up", "g_3up", "Off"),
    ("3down", "g_3down", "Off"),
    ("3tap", "g_3tap", "Off"),
];

pub fn gesture_default(pref: &str) -> &'static str {
    GESTURES.iter().find(|(_, p, _)| *p == pref).map(|(_, _, d)| *d).unwrap_or("Off")
}

thread_local! {
    static WAITING: Cell<bool> = const { Cell::new(false) };
}

/// The app in front asked for no gestures by mistake
pub fn gestures_wait(on: bool) {
    WAITING.with(|w| w.set(on));
}

pub fn gesture(name: &str) {
    if WAITING.with(|w| w.get()) {
        return;
    }
    let Some((_, pref, def)) = GESTURES.iter().find(|(n, _, _)| *n == name) else { return };
    let Some(st) = shared() else { return };
    let label = st.try_borrow().ok().and_then(|s| s.store.data.prefs.get(*pref).cloned()).unwrap_or_else(|| def.to_string());
    run_label(&label);
}

// ---------- Three fingers ----------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Swipe {
    Up,
    Down,
    Tap,
}

/// Fingers on the glass: where each came down and where it is
#[derive(Default)]
pub struct Fingers {
    down: HashMap<i32, ((f32, f32), (f32, f32))>,
    /// the most at once since the first one came down
    most: usize,
    /// each finger that left while three were counted: how far it went
    moved: Vec<(f32, f32)>,
}

impl Fingers {
    /// kind 0 down, 1 move, 2 up. The answer comes when the last one leaves
    pub fn feed(&mut self, kind: i32, slot: i32, x: f32, y: f32) -> Option<Swipe> {
        match kind {
            0 => {
                self.down.insert(slot, ((x, y), (x, y)));
                self.most = self.most.max(self.down.len());
                None
            }
            1 => {
                if let Some(f) = self.down.get_mut(&slot) {
                    f.1 = (x, y);
                }
                None
            }
            _ => {
                if let Some((from, to)) = self.down.remove(&slot) {
                    self.moved.push((to.0 - from.0, to.1 - from.1));
                }
                if !self.down.is_empty() {
                    return None;
                }
                let (most, moved) = (std::mem::take(&mut self.most), std::mem::take(&mut self.moved));
                if most == 3 && moved.len() == 3 { judge(&moved) } else { None }
            }
        }
    }
}

/// All three the same way (up or down), or none of them moved. A pinch is
/// neither: its fingers go different ways
fn judge(moved: &[(f32, f32)]) -> Option<Swipe> {
    if moved.iter().all(|(x, y)| x.abs() < 14.0 && y.abs() < 14.0) {
        return Some(Swipe::Tap);
    }
    let vertical = moved.iter().all(|(x, y)| y.abs() > 60.0 && y.abs() > x.abs() * 1.3);
    if vertical && moved.iter().all(|(_, y)| *y < 0.0) {
        return Some(Swipe::Up);
    }
    if vertical && moved.iter().all(|(_, y)| *y > 0.0) {
        return Some(Swipe::Down);
    }
    None
}

thread_local! {
    static FINGERS: RefCell<Fingers> = RefCell::new(Fingers::default());
    /// any three-finger gesture set: with none the touches are not followed
    static THREE_ON: Cell<bool> = const { Cell::new(false) };
}

/// Every finger, from the touch screen's own events
pub fn finger(kind: i32, slot: i32, x: f32, y: f32) {
    crate::hand::touched();
    // a touch outside the keyboard may move the cursor: the offered words go
    if kind == 0 {
        if let Some(ui) = ui_handle() {
            let k = ui.global::<crate::Kbd>();
            let h = ui.window().size().to_logical(ui.window().scale_factor()).height;
            if y < h - k.get_kh() {
                crate::controller::cursor_moved();
                if slint::Model::row_count(&k.get_sugs()) > 0 {
                    k.set_sugs(Default::default());
                }
            }
        }
    }
    if !THREE_ON.with(|t| t.get()) {
        return;
    }
    let Some(s) = FINGERS.with(|f| f.borrow_mut().feed(kind, slot, x, y)) else { return };
    gesture(match s {
        Swipe::Up => "3up",
        Swipe::Down => "3down",
        Swipe::Tap => "3tap",
    });
}

// ---------- App pairs ----------

static PAIRS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

fn read_pairs(t: &str) -> Vec<(String, String)> {
    t.split(',').filter_map(|p| p.split_once('|')).filter(|(a, b)| !a.is_empty() && !b.is_empty()).map(|(a, b)| (a.into(), b.into())).collect()
}

pub fn pairs() -> Vec<(String, String)> {
    PAIRS.lock().map(|p| p.clone()).unwrap_or_default()
}

pub fn pair_id(a: &str, b: &str) -> String {
    format!("pair:{a}|{b}")
}

pub fn pair_of(id: &str) -> Option<(String, String)> {
    id.strip_prefix("pair:")?.split_once('|').map(|(a, b)| (a.to_string(), b.to_string()))
}

fn store_pairs(s: &mut State, v: Vec<(String, String)>) {
    let text: Vec<String> = v.iter().map(|(a, b)| format!("{a}|{b}")).collect();
    s.store.data.prefs.insert("pairs".into(), text.join(","));
    s.store.save();
    if let Ok(mut p) = PAIRS.lock() {
        *p = v;
    }
}

/// Both apps side by side. `at`: the icon it was opened from
pub fn open_pair(a: &str, b: &str, at: Option<(f32, f32, f32)>) {
    let (a, b) = (a.to_string(), b.to_string());
    slint::Timer::single_shot(Duration::ZERO, move || {
        let Some(ui) = ui_handle() else { return };
        let wm = ui.global::<Wm>();
        if wm.get_mode() == 1 {
            wm.invoke_open_win(a.into());
            wm.invoke_open_win(b.into());
            return;
        }
        if wm.get_split_key() >= 0 {
            wm.invoke_close_split();
        }
        match at {
            Some((x, y, size)) => ui.global::<Shell>().invoke_open_app(a.as_str().into(), x, y, size),
            None => open_app(&ui, &a),
        }
        // the second one when the first has grown. Not if the first asked
        // for a PIN and never opened
        slint::Timer::single_shot(Duration::from_millis(650), move || {
            let Some(ui) = ui_handle() else { return };
            let g = ui.global::<Shell>();
            if g.get_app_open() && g.get_app_id().as_str() == a {
                ui.global::<Wm>().invoke_split(b.into());
            }
        });
    });
}

/// The two apps on screen now become an icon on the home
fn save_pair(ui: &AppWindow) {
    let (wm, g) = (ui.global::<Wm>(), ui.global::<Shell>());
    if wm.get_split_key() < 0 || !g.get_app_open() {
        return;
    }
    let (a, b) = (g.get_app_id().to_string(), wm.get_split_win().app.to_string());
    if a.is_empty() || b.is_empty() {
        return;
    }
    let Some(st) = shared() else { return };
    let Ok(mut s) = st.try_borrow_mut() else { return };
    let mut v = pairs();
    if v.iter().any(|(x, y)| (*x == a && *y == b) || (*x == b && *y == a)) {
        drop(s);
        toast(ui, "This pair is already on the home screen");
        return;
    }
    v.push((a, b));
    store_pairs(&mut s, v);
    controller::relist(ui, &s);
    drop(s);
    toast(ui, "App pair saved on the home screen");
}

pub fn remove_pair(ui: &AppWindow, s: &mut State, id: &str) {
    let old = (pairs(), s.store.data.dock.clone(), s.store.data.app_order.clone());
    let mut v = old.0.clone();
    v.retain(|(a, b)| pair_id(a, b) != id);
    store_pairs(s, v);
    crate::flow::offer(ui, "App pair removed", move |ui| {
        let Some(st) = shared() else { return };
        let Ok(mut s) = st.try_borrow_mut() else { return };
        s.store.data.dock = old.1;
        s.store.data.app_order = old.2;
        store_pairs(&mut s, old.0);
        controller::relist(ui, &s);
    });
}

// ---------- Hidden apps ----------

pub fn listed(s: &State, pref: &str, id: &str) -> bool {
    s.store.data.prefs.get(pref).map(|v| v.split(',').any(|x| x == id)).unwrap_or(false)
}

/// An id in or out of a list kept as "a,b,c"
pub fn set_listed(s: &mut State, pref: &str, id: &str, on: bool) {
    let mut v: Vec<String> = s.store.data.prefs.get(pref).map(|v| v.split(',').filter(|x| !x.is_empty() && *x != id).map(String::from).collect()).unwrap_or_default();
    if on {
        v.push(id.to_string());
    }
    s.store.data.prefs.insert(pref.into(), v.join(","));
    s.store.save();
}

pub fn hidden(s: &State, id: &str) -> bool {
    listed(s, "hidden_apps", id)
}

/// Not in the command search either, with the switch on
pub fn unsearchable(s: &State, id: &str) -> bool {
    s.store.data.prefs.get("nx_hidesearch").map(|v| v == "1").unwrap_or(false) && hidden(s, id)
}

/// The hidden apps on their own page, after the PIN or pattern when there
/// is one
pub fn open_hidden(ui: &AppWindow) {
    if ui.global::<Sys>().get_lock_type() != 0 && !crate::guard::page_open() {
        crate::guard::ask_hidden(ui);
        return;
    }
    let ids: Vec<String> = {
        let Some(st) = shared() else { return };
        let Ok(s) = st.try_borrow() else { return };
        controller::app_names().into_iter().map(|(id, _)| id).filter(|id| hidden(&s, id)).collect()
    };
    let nx = ui.global::<Nx>();
    nx.set_hidden_apps(model(controller::entries_for(ui, &ids)));
    nx.set_hidden_open(true);
}

/// Settings on one of its pages. After the caller: it takes the state
pub fn open_settings(page: &'static str) {
    slint::Timer::single_shot(Duration::ZERO, move || {
        if let Some(ui) = ui_handle() {
            open_app(&ui, "settings");
            ui.global::<crate::Settings>().invoke_open_page(page.into());
        }
    });
}

/// Settings can't be hidden: the way back is in there
pub fn hide(ui: &AppWindow, s: &mut State, id: &str, on: bool) {
    if id == "settings" {
        toast(ui, "Settings stays: hidden apps are brought back from there");
        return;
    }
    set_listed(s, "hidden_apps", id, on);
    if on {
        s.store.data.dock.retain(|d| d != id);
        s.store.save();
    }
    controller::relist(ui, s);
}

// ---------- An icon's own look ----------

/// Top and bottom colour. The first place in the editor is "as it was"
const COLORS: [(u32, u32); 11] = [
    (0x7f8cff, 0x3a46d6),
    (0x4f9bff, 0x1f62e0),
    (0x3fd8c5, 0x0b8c80),
    (0x5ee08a, 0x168a52),
    (0xffd04a, 0xff9500),
    (0xffb347, 0xe8651a),
    (0xff6a5e, 0xe0245e),
    (0xff7ac8, 0xc2257f),
    (0xa07bff, 0x5a2fe0),
    (0x9aa3b5, 0x4a5263),
    (0x3a3f52, 0x0d0f16),
];

fn rgb(x: u32) -> Color {
    Color::from_rgb_u8((x >> 16) as u8, (x >> 8) as u8, x as u8)
}

fn glyphs(ui: &AppWindow) -> Vec<SharedString> {
    let i = ui.global::<crate::Icons>();
    vec![
        i.get_star_f(), i.get_home_f(), i.get_folder_f(), i.get_bag_f(), i.get_music_f(), i.get_video_f(), i.get_picture_f(),
        i.get_camera_f(), i.get_message_f(), i.get_mail_f(), i.get_phone_f(), i.get_globe_f(), i.get_code_f(), i.get_doc_f(),
        i.get_notes_f(), i.get_calendar_f(), i.get_bolt_f(), i.get_sun_f(), i.get_moon_f(), i.get_lock_f(),
    ]
}

fn look(s: &State, kind: &str, id: &str) -> Option<usize> {
    s.store.data.prefs.get(&format!("{kind}_{id}")).and_then(|v| v.parse().ok())
}

/// The colours and the picture chosen for this icon, over its own
pub fn dress(ui: &AppWindow, s: &State, e: &mut AppEntry) {
    let id = e.id.to_string();
    if let Some((a, b)) = look(s, "lc", &id).and_then(|i| COLORS.get(i)) {
        e.tone = rgb(*a);
        e.tone2 = rgb(*b);
        e.tone_on = rgb(0xffffff);
    }
    if e.folder {
        return;
    }
    if let Some(g) = look(s, "lg", &id).and_then(|i| glyphs(ui).get(i).cloned()) {
        e.glyph = g;
        // an app with its own picture shows the chosen one instead
        e.has_picture = false;
    }
}

fn open_look(ui: &AppWindow, id: &str) {
    let g = ui.global::<Nx>();
    g.set_look_colors(model(COLORS.iter().map(|(a, _)| rgb(*a)).collect()));
    g.set_look_glyphs(model(glyphs(ui)));
    g.set_look_folder(id.starts_with("folder."));
    g.set_look_app(id.into());
}

/// -1: as it was
fn set_look(ui: &AppWindow, kind: &str, i: i32) {
    let id = ui.global::<Nx>().get_look_app().to_string();
    let Some(st) = shared() else { return };
    let Ok(mut s) = st.try_borrow_mut() else { return };
    let k = format!("{kind}_{id}");
    if i < 0 {
        s.store.data.prefs.remove(&k);
    } else {
        s.store.data.prefs.insert(k, i.to_string());
    }
    s.store.save();
    controller::relist(ui, &s);
}

// ---------- The Dock that knows the hour ----------

fn part_of_day(hour: u32) -> u32 {
    match hour {
        5..=11 => 0,
        12..=16 => 1,
        17..=21 => 2,
        _ => 3,
    }
}

fn read_counts(t: &str) -> Vec<(String, u32)> {
    t.split(',').filter_map(|e| e.rsplit_once('=')).filter_map(|(a, n)| Some((a.to_string(), n.parse().ok()?))).collect()
}

/// One more opening. Old habits fade: past 50 every count is halved
fn count(t: &str, id: &str) -> String {
    let mut v = read_counts(t);
    match v.iter_mut().find(|(a, _)| a == id) {
        Some(e) => e.1 += 1,
        None => v.push((id.to_string(), 1)),
    }
    if v.iter().any(|(_, n)| *n > 50) {
        for e in v.iter_mut() {
            e.1 /= 2;
        }
        v.retain(|(_, n)| *n > 0);
    }
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.truncate(20);
    v.iter().map(|(a, n)| format!("{a}={n}")).collect::<Vec<_>>().join(",")
}

/// Counted only with the switch on, and written with the next save
pub fn opened(s: &mut State, id: &str) {
    if s.store.data.prefs.get("nx_smartdock").map(|v| v == "1") != Some(true) {
        return;
    }
    let k = format!("use_{}", part_of_day(Local::now().hour()));
    let v = count(s.store.data.prefs.get(&k).map(String::as_str).unwrap_or(""), id);
    s.store.data.prefs.insert(k, v);
}

/// The apps usually opened at this time, most used first (None: switch off
/// or nothing learnt yet)
pub fn usual(s: &State) -> Option<Vec<String>> {
    if s.store.data.prefs.get("nx_smartdock").map(|v| v == "1") != Some(true) {
        return None;
    }
    let v = read_counts(s.store.data.prefs.get(&format!("use_{}", part_of_day(Local::now().hour())))?);
    (!v.is_empty()).then(|| v.into_iter().map(|(a, _)| a).collect())
}

/// The first app of each letter in the App Library, for the strip of letters
pub fn letters(names: &[String]) -> Vec<(String, i32)> {
    let mut v: Vec<(String, i32)> = Vec::new();
    for (i, n) in names.iter().enumerate() {
        let c = n.chars().next().map(|c| if c.is_alphabetic() { c.to_uppercase().to_string() } else { "#".into() }).unwrap_or_else(|| "#".into());
        if v.last().map(|(l, _)| *l != c).unwrap_or(true) {
            v.push((c, i as i32));
        }
    }
    v
}

pub fn push_letters(ui: &AppWindow, all: &[AppEntry]) {
    let names: Vec<String> = all.iter().map(|a| a.name.to_string()).collect();
    ui.global::<Nx>().set_letters(model(letters(&names).into_iter().map(|(l, i)| Letter { l: l.into(), i }).collect()));
}

// ---------- Snoozed notifications ----------

thread_local! {
    static SNOOZED: RefCell<Vec<(i64, NotifItem)>> = const { RefCell::new(Vec::new()) };
}

/// Minutes from now to 8:00 tomorrow
fn until_morning(minute_of_day: i64) -> i64 {
    24 * 60 - minute_of_day + 8 * 60
}

/// minutes: -1 for tomorrow morning
fn snooze(ui: &AppWindow, id: i32, minutes: i32) {
    let Some(st) = shared() else { return };
    let Ok(mut s) = st.try_borrow_mut() else { return };
    let Some(n) = s.notifs.iter().find(|n| n.id == id).cloned() else { return };
    s.notifs.retain(|x| x.id != id);
    controller::push_notifs(ui, &s);
    drop(s);
    let now = Local::now();
    // -2: this conversation makes no sound any more
    if minutes == -2 {
        if let Ok(mut s) = st.try_borrow_mut() {
            crate::plus::mute_chat(&mut s, &n.app_id, &n.app);
        }
        toast(ui, "Muted. Bring it back in NOXEN Tools");
        return;
    }
    let min = if minutes < 0 { until_morning(now.hour() as i64 * 60 + now.minute() as i64) } else { minutes as i64 };
    SNOOZED.with(|z| z.borrow_mut().push((now.timestamp() + min * 60, n)));
    slint::Timer::single_shot(Duration::from_secs(min as u64 * 60 + 1), snooze_due);
    toast(ui, "It will come back");
}

/// Back on the list when their time has come. By the clock: after a sleep
/// `daily::tick` finds the ones the timer missed
pub fn snooze_due() {
    let now = Local::now().timestamp();
    let due: Vec<NotifItem> = SNOOZED.with(|z| {
        let mut z = z.borrow_mut();
        let (a, b): (Vec<_>, Vec<_>) = z.drain(..).partition(|(t, _)| *t <= now);
        *z = b;
        a.into_iter().map(|(_, n)| n).collect()
    });
    if due.is_empty() {
        return;
    }
    let (Some(ui), Some(st)) = (ui_handle(), shared()) else { return };
    let Ok(mut s) = st.try_borrow_mut() else {
        // the state is busy: the next tick takes them
        SNOOZED.with(|z| z.borrow_mut().extend(due.into_iter().map(|n| (now, n))));
        return;
    };
    for n in due {
        controller::post(&ui, &mut s, &n.app_id, &n.app, &n.text, crate::feedback::Sound::Notification);
    }
}

// ---------- Wi-Fi signal history ----------

const SIGNALS: usize = 120;

thread_local! {
    static SIGNAL: RefCell<VecDeque<(String, i32)>> = const { RefCell::new(VecDeque::new()) };
}

/// "wlan0: 0000   58.  -52.  -256 ..." -> -52
fn read_signal(t: &str) -> Option<i32> {
    let l = t.lines().nth(2)?;
    let v: f32 = l.split_whitespace().nth(3)?.trim_end_matches('.').parse().ok()?;
    (v < 0.0).then_some(v as i32)
}

fn sample_signal() {
    if let Some(v) = std::fs::read_to_string("/proc/net/wireless").ok().and_then(|t| read_signal(&t)) {
        SIGNAL.with(|s| {
            let mut s = s.borrow_mut();
            s.push_front((Local::now().format("%H:%M").to_string(), v));
            s.truncate(SIGNALS);
        });
    }
}

pub fn signal_word(dbm: i32) -> &'static str {
    match dbm {
        -55..=0 => "Excellent",
        -67..=-56 => "Good",
        -75..=-68 => "Weak",
        _ => "Very weak",
    }
}

/// (time, dBm), newest first, one reading every five minutes at most shown
pub fn signals() -> Vec<(String, i32)> {
    SIGNAL.with(|s| s.borrow().iter().step_by(10).cloned().collect())
}

/// (now, weakest, strongest)
pub fn signal_range() -> Option<(i32, i32, i32)> {
    SIGNAL.with(|s| {
        let s = s.borrow();
        let now = s.front()?.1;
        Some((now, s.iter().map(|x| x.1).min()?, s.iter().map(|x| x.1).max()?))
    })
}

// ---------- The Temporary folder ----------

pub const TEMP_DAYS: i64 = 7;

pub fn temp_dir() -> std::path::PathBuf {
    crate::files::home().join("Temporary")
}

/// What has been in there for a week. Counted from when it was put there:
/// an old file moved in today keeps its old date but gets a new "changed"
#[cfg(unix)]
fn temp_old(dir: &std::path::Path, now: i64) -> Vec<std::path::PathBuf> {
    use std::os::unix::fs::MetadataExt;
    std::fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .filter(|e| e.metadata().map(|m| now - m.mtime().max(m.ctime()) > TEMP_DAYS * 86_400).unwrap_or(false))
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(unix)]
fn temp_tidy() {
    let dir = temp_dir();
    // only the real folder, never where a link points
    if !std::fs::symlink_metadata(&dir).map(|m| m.is_dir()).unwrap_or(false) {
        return;
    }
    let now = Local::now().timestamp();
    crate::hand::later(move || {
        for p in temp_old(&dir, now) {
            // Files' own rules: inside the home, nothing hidden
            crate::files::remove(&p);
        }
    });
}

/// Once a day: what waited 30 days goes, and the USB repair access closes
/// when it was left on (with its switch)
fn daily_chores() {
    let Some(st) = shared() else { return };
    let today = Local::now().format("%F").to_string();
    let (live, due, close) = {
        let Ok(s) = st.try_borrow() else { return };
        let p = &s.store.data.prefs;
        (s.live, p.get("chores_day") != Some(&today), p.get("nx_remoteoff").map(|v| v == "1").unwrap_or(false))
    };
    if !live || !due {
        return;
    }
    controller::remember("chores_day", today);
    crate::hand::later(move || {
        crate::trash::tidy();
        let mark = std::path::Path::new("/var/lib/noxen/remote-on");
        let old = std::fs::metadata(mark).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() > 86_400);
        if close && old {
            crate::system::flag("remote-on", false);
        }
    });
}

// ---------- The clock ----------

/// With `daily::tick`: twice a minute, screen on
pub fn tick() {
    snooze_due();
    sample_signal();
    if let Some(ui) = ui_handle() {
        crate::flow::tick(&ui);
    }
    daily_chores();
    if let Some(ui) = ui_handle() {
        crate::extra::tick(&ui);
        crate::more::tick(&ui);
        crate::plus::tick(&ui);
    }
    #[cfg(unix)]
    {
        let Some(st) = shared() else { return };
        let today = Local::now().format("%F").to_string();
        let due = {
            let Ok(s) = st.try_borrow() else { return };
            let p = &s.store.data.prefs;
            s.live && p.get("nx_temp").map(|v| v == "1").unwrap_or(false) && p.get("temp_day") != Some(&today)
        };
        if due {
            controller::remember("temp_day", today);
            temp_tidy();
        }
    }
}

// ---------- Wiring ----------

/// The choices of this module, from the saved preferences
pub fn apply(ui: &AppWindow, prefs: &std::collections::BTreeMap<String, String>) {
    let o = |k: &str| prefs.get(k).map(String::as_str).unwrap_or("");
    let on = |k: &str| o(k) == "1";
    let set = |k: &str| !matches!(o(k), "" | "Off");
    let nx = ui.global::<Nx>();
    nx.set_zone_l(set("g_edgel"));
    nx.set_zone_r(set("g_edger"));
    THREE_ON.with(|t| t.set(set("g_3up") || set("g_3down") || set("g_3tap")));
    nx.set_hold(match o("nx_hold") { "Short" => 320, "Long" => 750, _ => 480 });
    nx.set_nav_swap(on("nx_navswap"));
    nx.set_home_locked(on("nx_homelock"));
    let kb = ui.global::<crate::Kbd>();
    kb.set_tall(match o("nx_kbdsize") { "Low" => 0.86, "Tall" => 1.16, "Very tall" => 1.32, _ => 1.0 });
    kb.set_small(match o("nx_kbdsmall") { "On the right" => 1, "On the left" => 2, _ => 0 });
    kb.set_numbers(on("nx_kbdnum"));
    kb.set_split(on("nx_kbdsplit"));
    ui.global::<crate::Sys>().set_guest(on("nx_guest"));
    kb.set_swipe(prefs.get("nx_swipe").map(String::as_str) != Some("0"));
    nx.set_dock_scale(match o("nx_docksize") { "Small" => 0.85, "Large" => 1.15, _ => 1.0 });
    nx.set_dock_more(on("nx_dockmore"));
    crate::feedback::set_strength(match o("nx_haptic") { "Light" => 60, "Strong" => 180, _ => 100 });
    crate::wm::set_groups(prefs);
    crate::extra::apply(prefs);
    ui.global::<crate::Files>().set_trash_on(o("trash") != "0");
    nx.set_vol_left(on("nx_volleft"));
    nx.set_edge_light(on("nx_edgelight"));
    nx.set_sliders_first(on("nx_sliders"));
    nx.set_glass_add(match o("nx_glasslevel") { "Clear" => -0.2, "Dense" => 0.2, _ => 0.0 });
    nx.set_sos_text(o("sos_text").into());
    crate::perms::kill(on("nx_nocam"), on("nx_nomic"));
    let th = ui.global::<Theme>();
    th.set_touch_pad(if on("nx_bigtouch") { 10.0 } else { 0.0 });
    th.set_clock_right(o("nx_clockpos") == "Right");
    th.set_bat_style(match o("nx_batstyle") { "Number inside" => 1, "Number only" => 2, _ => 0 });
    th.set_pace(match o("nx_pace") { "Very fast" => 0.4, "Fast" => 0.65, "Slow" => 1.5, "Very slow" => 2.5, _ => 1.0 });
    let (i, x) = match o("nx_openanim") { "Quick" => (270, 230), "Long and soft" => (620, 520), "At once" => (90, 90), _ => (400, 360) };
    th.set_open_in(i);
    th.set_open_out(x);
    nx.set_tilt_light(on("nx_tilt"));
    if !on("nx_tilt") {
        th.set_light(150.0);
    }
    crate::style::set_day(ui, on("nx_daylight"));
    crate::flow::apply(ui, prefs);
    crate::plus::apply(ui, prefs);
}

/// Minutes of finished focus sessions today
pub fn focus_today() -> u64 {
    let Some(t) = shared().and_then(|st| st.try_borrow().ok().and_then(|s| s.store.data.prefs.get("focus_day").cloned())) else { return 0 };
    read_focus(&t, &Local::now().format("%F").to_string())
}

/// "2026-12-22 50" -> 50 on that day, 0 on any other
fn read_focus(t: &str, today: &str) -> u64 {
    t.split_once(' ').filter(|(d, _)| *d == today).and_then(|(_, n)| n.parse().ok()).unwrap_or(0)
}

pub fn focus_done(min: u64) {
    let n = focus_today() + min;
    controller::remember("focus_day", format!("{} {n}", Local::now().format("%F")));
}

/// Focus session: only the Dock is left on the home, with the switch on
pub fn focus(ui: &AppWindow, running: bool) {
    let on = shared().and_then(|st| st.try_borrow().ok().map(|s| s.store.data.prefs.get("nx_focushome").map(|v| v == "1").unwrap_or(false))).unwrap_or(false);
    ui.global::<Nx>().set_quiet_home(running && on);
}

pub fn wire(ui: &AppWindow, s: &State) {
    if let Ok(mut p) = PAIRS.lock() {
        *p = read_pairs(s.store.data.prefs.get("pairs").map(String::as_str).unwrap_or(""));
    }
    apply(ui, &s.store.data.prefs);
    // the home was built before the pairs were read
    if !pairs().is_empty() {
        controller::relist(ui, s);
    }
    let nx = ui.global::<Nx>();
    nx.on_gesture(|g| gesture(&g));
    nx.on_snooze(|id, min| {
        if let Some(ui) = ui_handle() {
            snooze(&ui, id, min);
        }
    });
    nx.on_pair_save(|| {
        if let Some(ui) = ui_handle() {
            save_pair(&ui);
        }
    });
    nx.on_hide_app(|id| {
        let (Some(ui), Some(st)) = (ui_handle(), shared()) else { return };
        let Ok(mut s) = st.try_borrow_mut() else { return };
        let dock = s.store.data.dock.clone();
        hide(&ui, &mut s, &id, true);
        drop(s);
        if id != "settings" {
            crate::flow::offer(&ui, "Hidden. It is in Settings, Security, Hidden apps", move |ui| {
                let Some(st) = shared() else { return };
                let Ok(mut s) = st.try_borrow_mut() else { return };
                s.store.data.dock = dock;
                hide(ui, &mut s, &id, false);
            });
        }
    });
    nx.on_look_open(|id| {
        if let Some(ui) = ui_handle() {
            open_look(&ui, &id);
        }
    });
    nx.on_look_color(|i| {
        if let Some(ui) = ui_handle() {
            set_look(&ui, "lc", i);
        }
    });
    nx.on_look_glyph(|i| {
        if let Some(ui) = ui_handle() {
            set_look(&ui, "lg", i);
        }
    });
    if s.live && s.store.data.prefs.get("nx_bootsnd").map(|v| v == "1").unwrap_or(false) {
        // once the first screen is up and the sound card is ready
        slint::Timer::single_shot(Duration::from_secs(4), || {
            if let Some(ui) = ui_handle() {
                let sys = ui.global::<Sys>();
                if sys.get_ringer() == 0 {
                    controller::play_system(crate::feedback::Sound::Unlock, sys.get_volume());
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three(moves: [(f32, f32); 3]) -> Option<Swipe> {
        let mut f = Fingers::default();
        for i in 0..3 {
            assert_eq!(f.feed(0, i, 100.0 * i as f32, 500.0), None);
        }
        for (i, (x, y)) in moves.iter().enumerate() {
            f.feed(1, i as i32, 100.0 * i as f32 + x, 500.0 + y);
        }
        f.feed(2, 0, 0.0, 0.0);
        f.feed(2, 1, 0.0, 0.0);
        f.feed(2, 2, 0.0, 0.0)
    }

    #[test]
    fn three_fingers() {
        assert_eq!(three([(0.0, -120.0), (5.0, -130.0), (0.0, -110.0)]), Some(Swipe::Up));
        assert_eq!(three([(0.0, 120.0), (5.0, 130.0), (0.0, 110.0)]), Some(Swipe::Down));
        assert_eq!(three([(2.0, 3.0), (0.0, 0.0), (1.0, 1.0)]), Some(Swipe::Tap));
        // a pinch, and a swipe to the side
        assert_eq!(three([(0.0, -120.0), (0.0, 120.0), (0.0, -120.0)]), None);
        assert_eq!(three([(200.0, 0.0), (200.0, 0.0), (200.0, 0.0)]), None);
    }

    #[test]
    fn two_or_four_fingers_are_not_three() {
        for n in [1, 2, 4] {
            let mut f = Fingers::default();
            for i in 0..n {
                f.feed(0, i, 0.0, 500.0);
            }
            let mut last = None;
            for i in 0..n {
                last = f.feed(2, i, 0.0, 0.0);
            }
            assert_eq!(last, None);
        }
    }

    #[test]
    fn pairs_text() {
        assert_eq!(read_pairs("notes|files,,mail|"), [("notes".to_string(), "files".to_string())]);
        assert_eq!(pair_of(&pair_id("a.b", "linux.c")), Some(("a.b".into(), "linux.c".into())));
        assert_eq!(pair_of("notes"), None);
    }

    #[test]
    fn counts() {
        assert_eq!(count("", "mail"), "mail=1");
        assert_eq!(count("notes=2,mail=2", "mail"), "mail=3,notes=2");
        assert_eq!(count("mail=50,notes=1", "mail"), "mail=25");
    }

    #[test]
    fn focus_counts_one_day() {
        assert_eq!(read_focus("2026-12-22 75", "2026-12-22"), 75);
        assert_eq!(read_focus("2026-12-21 75", "2026-12-22"), 0);
        assert_eq!(read_focus("", "2026-12-22"), 0);
    }

    #[test]
    fn letters_once_each() {
        let n: Vec<String> = ["2048", "Browser", "Calendar", "camera", "Files"].iter().map(|s| s.to_string()).collect();
        assert_eq!(letters(&n), [("#".into(), 0), ("B".into(), 1), ("C".into(), 2), ("F".into(), 4)]);
    }

    #[test]
    fn morning() {
        assert_eq!(until_morning(20 * 60), 12 * 60);
        assert_eq!(until_morning(0), 32 * 60);
    }

    #[test]
    fn signal_line() {
        let t = "Inter-| sta-|   Quality        |\n face | tus | link level noise |\n wlan0: 0000   58.  -52.  -256        0\n";
        assert_eq!(read_signal(t), Some(-52));
        assert_eq!(read_signal("a\nb\n"), None);
    }

    #[test]
    fn every_action_has_its_own_name() {
        let mut names: Vec<_> = ACTIONS.iter().map(|a| a.1).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), ACTIONS.len());
        assert_eq!(action_of("Go home"), Some("home"));
        assert_eq!(action_of("Notes"), None);
    }
}
