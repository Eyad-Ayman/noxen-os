//! Window manager: Split View, Slide Over and the desktop mode (NOXEN).
//!
//! Tablet mode keeps the shell's own app window for the main app (as
//! before) and adds two more: the second app of Split View and the one
//! floating in Slide Over. Desktop mode (like Samsung DeX) shows every app
//! as a window with a title bar, a taskbar and a start menu.
//!
//! The windows are rows of `Wm.wins` (ui/noxen/wm.slint). Built-in apps draw
//! themselves in them; outside apps (Wayland: the browser, Linux, Android
//! and Windows programs) are extra windows of the compositor (ctl_wl), each
//! drawn at its own size, 30 times a second at most.

use std::cell::RefCell;

use slint::{ComponentHandle, Model, SharedString, VecModel};

use crate::{AppEntry, AppWindow, LibCat, Shell, WinItem, Wm};

/// One window besides the main app
#[derive(Clone, Default)]
struct Win {
    key: i32,
    app: String,
    /// the compositor's window, for an outside app
    wl: Option<u32>,
    /// an outside app still starting
    starting: bool,
    /// place and size before it was snapped to a half
    restore: Option<(f32, f32, f32, f32)>,
}

#[derive(Default)]
struct State {
    wins: Vec<Win>,
    next_key: i32,
    next_z: i32,
    /// Super pressed with no other key since (alone: the start menu)
    meta_alone: bool,
}

thread_local! {
    static ST: RefCell<State> = RefCell::new(State { next_key: 1, ..Default::default() });
    static MODEL: std::rc::Rc<VecModel<WinItem>> = std::rc::Rc::new(VecModel::default());
    /// the last size each window's app area was given (points)
    static SIZES: RefCell<Vec<(i32, (f32, f32))>> = const { RefCell::new(Vec::new()) };
    /// the last apps whose window was closed, newest last
    static CLOSED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn model() -> std::rc::Rc<VecModel<WinItem>> {
    MODEL.with(|m| m.clone())
}

fn rows() -> Vec<WinItem> {
    let m = model();
    (0..m.row_count()).filter_map(|i| m.row_data(i)).collect()
}

fn row_of(key: i32) -> Option<usize> {
    let m = model();
    (0..m.row_count()).find(|&i| m.row_data(i).map(|r| r.key == key).unwrap_or(false))
}

fn get(key: i32) -> Option<WinItem> {
    row_of(key).and_then(|i| model().row_data(i))
}

fn put(ui: &AppWindow, item: WinItem) {
    if let Some(i) = row_of(item.key) {
        model().set_row_data(i, item.clone());
    }
    // the tablet panes hold their own copy
    let wm = ui.global::<Wm>();
    if wm.get_split_key() == item.key {
        wm.set_split_win(item.clone());
    }
    if wm.get_over_key() == item.key {
        wm.set_over_win(item);
    }
}

fn edit(ui: &AppWindow, key: i32, f: impl FnOnce(&mut WinItem)) {
    if let Some(mut r) = get(key) {
        f(&mut r);
        put(ui, r);
    }
}

fn wl_of(key: i32) -> Option<u32> {
    ST.with(|s| s.borrow().wins.iter().find(|w| w.key == key).and_then(|w| w.wl))
}

fn key_of_wl(id: u32) -> Option<i32> {
    ST.with(|s| s.borrow().wins.iter().find(|w| w.wl == Some(id)).map(|w| w.key))
}

/// The apps in windows now (Split View, Slide Over, the desktop)
pub fn open_apps() -> Vec<String> {
    ST.with(|s| s.borrow().wins.iter().map(|w| w.app.clone()).collect())
}

/// The compositor window `id` belongs to a NOXEN window
pub fn has_wl(id: u32) -> bool {
    key_of_wl(id).is_some()
}

/// the floating taskbar (56 px) and its gaps above and below
// the menu bar (28) and the floating Dock (64 + 2 x 10) of desktop mode
const TASKBAR: f32 = 112.0;

fn screen(ui: &AppWindow) -> (f32, f32) {
    let s = ui.window().size().to_logical(ui.window().scale_factor());
    (s.width.max(320.0), s.height.max(320.0))
}

/// Which of the windows' outside apps are on screen now: the compositor
/// draws only those (a minimised window or another desktop costs nothing)
fn sync_extras(ui: &AppWindow) {
    let wm = ui.global::<Wm>();
    let mode = wm.get_mode();
    let desk = wm.get_desk();
    let (split, over, over_hidden) = (wm.get_split_key(), wm.get_over_key(), wm.get_over_hidden());
    let ids: Vec<u32> = ST.with(|s| {
        s.borrow()
            .wins
            .iter()
            .filter(|w| {
                let Some(r) = get(w.key) else { return false };
                if mode == 1 {
                    !r.min && r.desk == desk
                } else {
                    w.key == split || (w.key == over && !over_hidden)
                }
            })
            .filter_map(|w| w.wl)
            .collect()
    });
    #[cfg(feature = "native")]
    crate::ctl_wl::set_extras(ids);
    #[cfg(not(feature = "native"))]
    let _ = ids;
}

fn set_win(key: i32, f: impl FnOnce(&mut Win)) {
    ST.with(|s| {
        if let Some(w) = s.borrow_mut().wins.iter_mut().find(|w| w.key == key) {
            f(w);
        }
    });
}

/// A new row for `app` with this name and icon; its key
/// "x,y,w,h" as kept for an app
fn read_place(t: &str) -> Option<(f32, f32, f32, f32)> {
    let v: Vec<f32> = t.split(',').filter_map(|x| x.parse().ok()).filter(|x: &f32| x.is_finite()).collect();
    if v.len() == 4 && v[2] >= 320.0 && v[3] >= 240.0 { Some((v[0], v[1], v[2], v[3])) } else { None }
}

fn saved_place(app: &str) -> Option<(f32, f32, f32, f32)> {
    let st = crate::controller::shared()?;
    let s = st.try_borrow().ok()?;
    read_place(s.store.data.prefs.get(&format!("win_{app}"))?)
}

/// Inside a screen that may have turned since
fn fit(p: (f32, f32, f32, f32), sw: f32, sh: f32) -> (f32, f32, f32, f32) {
    let (w, h) = (p.2.min(sw), p.3.min(sh));
    (p.0.clamp(0.0, (sw - w).max(0.0)), p.1.clamp(0.0, (sh - h).max(0.0)), w, h)
}

/// A window about to close: its place for the next time, and its app for
/// "Reopen the last closed window"
fn closing(key: i32) {
    let Some(r) = get(key) else { return };
    let app = r.app.to_string();
    // a Windows program or a cast is a file or a session, not an app
    if app.contains(['/', '\\']) || crate::controller::app_names().iter().all(|(id, _)| *id != app) {
        return;
    }
    // snapped or maximised: the size it had before
    let back = ST.with(|s| s.borrow().wins.iter().find(|w| w.key == key).and_then(|w| w.restore));
    let p = back.unwrap_or((r.x, r.y, r.w, r.h));
    crate::controller::remember(&format!("win_{app}"), format!("{:.0},{:.0},{:.0},{:.0}", p.0, p.1, p.2, p.3));
    CLOSED.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|a| *a != app);
        c.push(app);
        if c.len() > 10 {
            c.remove(0);
        }
    });
}

pub fn reopen(ui: &AppWindow) {
    match CLOSED.with(|c| c.borrow_mut().pop()) {
        Some(app) => open_win(ui, &app),
        None => crate::controller::toast(ui, "No window closed yet"),
    }
}

#[cfg(test)]
mod place_tests {
    use super::*;

    #[test]
    fn places() {
        assert_eq!(read_place("10,20,600,400"), Some((10.0, 20.0, 600.0, 400.0)));
        for bad in ["", "1,2,3", "0,0,10,10", "a,b,c,d", "0,0,NaN,400"] {
            assert_eq!(read_place(bad), None, "{bad}");
        }
        // kept lying down, opened standing up
        assert_eq!(fit((900.0, 50.0, 1000.0, 600.0), 800.0, 1200.0), (0.0, 50.0, 800.0, 600.0));
    }
}

fn push_win(ui: &AppWindow, app: &str, name: SharedString, glyph: SharedString, picture: slint::Image, has_picture: bool) -> i32 {
    let (sw, sh) = screen(ui);
    let (key, z, n) = ST.with(|s| {
        let mut s = s.borrow_mut();
        let key = s.next_key;
        s.next_key += 1;
        s.next_z += 1;
        let n = s.wins.len() as f32;
        s.wins.push(Win { key, app: app.to_string(), ..Default::default() });
        (key, s.next_z, n)
    });
    // cascade: each new window a little lower and to the right
    let (w, h) = ((sw * 0.55).clamp(480.0, 1100.0), ((sh - TASKBAR) * 0.7).clamp(360.0, 900.0));
    let step = (n % 6.0) * 36.0;
    let mut place = (((sw - w) / 2.0 - 90.0 + step).max(0.0), (40.0 + step).min(sh - TASKBAR - 120.0).max(0.0), w, h);
    // where this app's window was when it was closed, if it still fits
    if let Some(p) = saved_place(app) {
        place = fit(p, sw, sh - TASKBAR);
    }
    model().push(WinItem {
        key,
        app: app.into(),
        name,
        glyph,
        picture,
        has_picture,
        x: place.0,
        y: place.1,
        w: place.2,
        h: place.3,
        z,
        desk: ui.global::<Wm>().get_desk(),
        ..Default::default()
    });
    key
}

/// A new window for `app`; its key
fn create(ui: &AppWindow, app: &str) -> Option<i32> {
    let e: AppEntry = crate::controller::app_entry(ui, app)?;
    let key = push_win(ui, app, e.name.clone(), e.glyph.clone(), e.picture.clone(), e.has_picture);
    // an outside app: started (or brought back) as an extra window
    #[cfg(feature = "native")]
    {
        let live = crate::controller::shared().map(|st| st.try_borrow().map(|s| s.live).unwrap_or(false)).unwrap_or(false);
        if live {
            match crate::ctl_wl::open_extra(app, e.android) {
                Some(Some(id)) => {
                    set_win(key, |w| w.wl = Some(id));
                    edit(ui, key, |r| r.wl = true);
                }
                Some(None) => {
                    set_win(key, |w| w.starting = true);
                    edit(ui, key, |r| {
                        r.wl = true;
                        r.status = crate::i18n::tr(if e.android { "Starting mobile apps…" } else { "Opening…" }).into();
                    });
                }
                None => {}
            }
        }
    }
    side_effects(ui, app);
    Some(key)
}

/// What opening a built-in app does in the shell's own window, done for a
/// window too (Settings from its first page, Files reads what is new)
fn side_effects(ui: &AppWindow, app: &str) {
    match app {
        "settings" => crate::ctl_settings::go(ui, ""),
        #[cfg(feature = "native")]
        "files" => {
            let w = ui.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(300), move || {
                if let (Some(ui), Some(st)) = (w.upgrade(), crate::controller::shared()) {
                    crate::ctl_files::index(&ui, &st, true);
                }
            });
        }
        _ => {}
    }
}

fn top_window(except: i32) -> i32 {
    rows().into_iter().filter(|r| !r.min && r.key != except).max_by_key(|r| r.z).map(|r| r.key).unwrap_or(-1)
}

fn remove(ui: &AppWindow, key: i32) {
    let wl = wl_of(key);
    if ui.global::<Wm>().get_mode() == 1 {
        closing(key);
    }
    ST.with(|s| s.borrow_mut().wins.retain(|w| w.key != key));
    SIZES.with(|s| s.borrow_mut().retain(|(k, _)| *k != key));
    if let Some(i) = row_of(key) {
        model().remove(i);
    }
    let wm = ui.global::<Wm>();
    if wm.get_split_key() == key {
        wm.set_split_key(-1);
    }
    if wm.get_over_key() == key {
        wm.set_over_key(-1);
    }
    if wm.get_focus_key() == key {
        // the window under it gets the keys
        wm.set_focus_key(top_window(key));
    }
    sync_extras(ui);
    // an outside app: closed in desktop mode (its window was its place);
    // in tablet mode it goes to the background like any app
    #[cfg(feature = "native")]
    if let Some(id) = wl {
        if wm.get_mode() == 1 {
            crate::ctl_wl::close_window(id);
        }
    }
    let _ = wl;
}

fn find_app(app: &str) -> Option<i32> {
    ST.with(|s| s.borrow().wins.iter().find(|w| w.app == app).map(|w| w.key))
}

/// In a window, Split View or Slide Over
pub fn has_window(app: &str) -> bool {
    find_app(app).is_some()
}

fn main_app(ui: &AppWindow) -> Option<String> {
    let g = ui.global::<Shell>();
    if g.get_app_open() {
        Some(g.get_app_id().to_string())
    } else {
        None
    }
}

/// Split View with `app` beside the main app
fn split(ui: &AppWindow, app: &str) {
    let wm = ui.global::<Wm>();
    let Some(main) = main_app(ui) else {
        // nothing open: the app opens on its own, the next one goes beside it
        ui.global::<Shell>().invoke_open_app(app.into(), 0.0, 0.0, 60.0);
        return;
    };
    if main == app {
        crate::controller::toast(ui, "That app is already open");
        return;
    }
    if crate::guard::hold(ui, app, crate::guard::Want::Split(app.into())) {
        return;
    }
    let k = match find_app(app) {
        // the app in Slide Over moves into Split View
        Some(k) => {
            if wm.get_over_key() == k {
                wm.set_over_key(-1);
            }
            k
        }
        None => match create(ui, app) {
            Some(k) => {
                wm.set_split_ratio(0.5);
                k
            }
            None => return,
        },
    };
    if wm.get_split_key() >= 0 && wm.get_split_key() != k {
        remove(ui, wm.get_split_key());
    }
    wm.set_split_key(k);
    if let Some(r) = get(k) {
        wm.set_split_win(r);
    }
    sync_extras(ui);
}

fn slide_over(ui: &AppWindow, app: &str) {
    let wm = ui.global::<Wm>();
    if main_app(ui).as_deref() == Some(app) {
        crate::controller::toast(ui, "That app is already open");
        return;
    }
    if crate::guard::hold(ui, app, crate::guard::Want::Over(app.into())) {
        return;
    }
    let k = match find_app(app) {
        Some(k) => {
            if wm.get_split_key() == k {
                wm.set_split_key(-1);
            }
            k
        }
        None => match create(ui, app) {
            Some(k) => k,
            None => return,
        },
    };
    if wm.get_over_key() >= 0 && wm.get_over_key() != k {
        remove(ui, wm.get_over_key());
    }
    wm.set_over_key(k);
    wm.set_over_hidden(false);
    if let Some(r) = get(k) {
        wm.set_over_win(r);
    }
    sync_extras(ui);
}

/// Stage: no more than three windows at once; the ones used longest ago
/// step aside into the strip. True when one did
fn stage_fit(ui: &AppWindow, key: i32) -> bool {
    let wm = ui.global::<Wm>();
    if wm.get_mode() != 1 || !ui.global::<crate::Nx>().get_stage() {
        return false;
    }
    let desk = wm.get_desk();
    let mut v: Vec<WinItem> = rows().into_iter().filter(|r| r.desk == desk && !r.min && r.key != key).collect();
    v.sort_by_key(|r| std::cmp::Reverse(r.z));
    let out: Vec<i32> = v.iter().skip(2).map(|r| r.key).collect();
    for k in &out {
        edit(ui, *k, |r| r.min = true);
    }
    !out.is_empty()
}

fn focus(ui: &AppWindow, key: i32) {
    let wm = ui.global::<Wm>();
    let z = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.next_z += 1;
        s.next_z
    });
    let was_min = get(key).map(|r| r.min).unwrap_or(false);
    edit(ui, key, |r| {
        r.z = z;
        r.min = false;
    });
    wm.set_focus_key(key);
    let stepped = stage_fit(ui, key);
    if was_min || stepped {
        sync_extras(ui);
    }
    #[cfg(feature = "native")]
    if let Some(id) = wl_of(key) {
        crate::ctl_wl::focus_window(id);
    }
}

/// Desktop mode: open `app` in a window (or bring its window forward)
fn open_win(ui: &AppWindow, app: &str) {
    let wm = ui.global::<Wm>();
    if wm.get_mode() != 1 {
        // tablet mode: the main app
        ui.global::<Shell>().invoke_open_app(app.into(), 0.0, 0.0, 60.0);
        return;
    }
    if crate::guard::hold(ui, app, crate::guard::Want::Window(app.into())) {
        return;
    }
    let desk = wm.get_desk();
    if let Some(k) = find_app(app) {
        edit(ui, k, |r| r.desk = desk);
        focus(ui, k);
        sync_extras(ui);
        return;
    }
    if let Some(k) = create(ui, app) {
        focus(ui, k);
        sync_extras(ui);
    }
}

/// The windows of this desktop: "app=x,y,w,h;..."
pub fn keep_set(ui: &AppWindow) -> String {
    let wm = ui.global::<Wm>();
    if wm.get_mode() != 1 {
        return String::new();
    }
    let names = crate::controller::app_names();
    let keys: Vec<i32> = ST.with(|s| s.borrow().wins.iter().map(|w| w.key).collect());
    keys.into_iter()
        .filter_map(get)
        .filter(|r| !r.min && r.desk == wm.get_desk() && names.iter().any(|(id, _)| *id == r.app.as_str()))
        .map(|r| format!("{}={:.0},{:.0},{:.0},{:.0}", r.app, r.x, r.y, r.w, r.h))
        .collect::<Vec<_>>()
        .join(";")
}

pub fn open_set(ui: &AppWindow, t: &str) {
    set_mode(ui, 1);
    let (sw, sh) = screen(ui);
    for (app, place) in t.split(';').filter_map(|x| x.split_once('=')) {
        let Some(p) = read_place(place).map(|p| fit(p, sw, sh)) else { continue };
        open_win(ui, app);
        // a locked app asks for its code first and opens where it was
        if let Some(k) = find_app(app) {
            edit(ui, k, |r| {
                r.max = false;
                (r.x, r.y, r.w, r.h) = p;
            });
        }
    }
    sync_extras(ui);
}

/// A desktop window that waits for an outside program's window (Screen
/// Cast), with what it says meanwhile
pub fn open_waiting(ui: &AppWindow, app: &str, name: &str, waiting: &str) -> i32 {
    if ui.global::<Wm>().get_mode() != 1 {
        set_mode(ui, 1);
    }
    if let Some(k) = find_app(app) {
        focus(ui, k);
        return k;
    }
    let glyph = ui.global::<crate::NoxIcons>().get_window();
    let key = push_win(ui, app, name.into(), glyph, slint::Image::default(), false);
    set_win(key, |w| w.starting = true);
    edit(ui, key, |r| {
        r.wl = true;
        r.status = crate::i18n::tr(waiting).into();
    });
    focus(ui, key);
    sync_extras(ui);
    key
}

/// A program that never showed a window (or failed): its window goes
pub fn program_gone(ui: &AppWindow, app: &str) {
    let starting = ST.with(|s| s.borrow().wins.iter().find(|w| w.app == app).map(|w| (w.key, w.wl.is_none())));
    if let Some((key, true)) = starting {
        remove(ui, key);
    }
}

/// Open an app the way the mode wants it (a window or the main app)
pub fn open_app_any(ui: &AppWindow, app: &str) {
    open_win(ui, app);
}

/// The shell is asked to open `app`: in desktop mode it becomes a window.
/// True: taken here
pub fn intercept_open(ui: &AppWindow, app: &str) -> bool {
    let wm = ui.global::<Wm>();
    if wm.get_mode() == 1 {
        // the caller holds the shell state: the window is made right after
        let w = ui.as_weak();
        let app = app.to_string();
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(ui) = w.upgrade() {
                open_win(&ui, &app);
            }
        });
        return true;
    }
    // tablet mode: an app in Split View or Slide Over leaves it to become
    // the main app (one app is never in two places)
    if let Some(k) = find_app(app) {
        remove(ui, k);
    }
    false
}

/// Desktop mode on (1) or off (0)
fn set_mode(ui: &AppWindow, mode: i32) {
    let wm = ui.global::<Wm>();
    if wm.get_mode() == mode {
        return;
    }
    let g = ui.global::<Shell>();
    wm.set_start_open(false);
    wm.set_library_open(false);
    wm.set_menu_open(false);
    wm.set_notifs_open(false);
    g.set_controls_open(false);
    if mode == 1 {
        // the main app becomes a window; the Split View and Slide Over apps
        // are windows already
        let main = main_app(ui);
        if main.is_some() {
            g.invoke_close_app();
        }
        wm.set_split_key(-1);
        wm.set_over_key(-1);
        wm.set_mode(1);
        g.set_screen(crate::ScreenId::Home);
        if let Some(a) = main {
            open_win(ui, &a);
        }
    } else {
        // back to the tablet: the window in front becomes the main app, the
        // others go to the background
        let front = get(wm.get_focus_key()).filter(|r| !r.min).map(|r| r.app.to_string());
        let keys: Vec<i32> = ST.with(|s| s.borrow().wins.iter().map(|w| w.key).collect());
        wm.set_mode(0);
        for k in keys {
            remove(ui, k);
        }
        wm.set_focus_key(-1);
        g.set_screen(crate::ScreenId::Home);
        if let Some(a) = front {
            // after this call: whoever asked for tablet mode may still hold
            // the shell state, and opening the app takes it too
            let w = ui.as_weak();
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                if let Some(ui) = w.upgrade() {
                    ui.global::<crate::Shell>().invoke_open_app(a.into(), 0.0, 0.0, 60.0);
                }
            });
        }
    }
    sync_extras(ui);
}

fn snap(ui: &AppWindow, key: i32, side: i32) {
    let (sw, sh) = screen(ui);
    let Some(r) = get(key) else { return };
    let saved = (r.x, r.y, r.w, r.h);
    set_win(key, |w| {
        if w.restore.is_none() {
            w.restore = Some(saved);
        }
    });
    edit(ui, key, |r| {
        r.max = false;
        r.y = 0.0;
        r.h = sh - TASKBAR;
        r.w = (sw / 2.0).floor();
        r.x = if side < 0 { 0.0 } else { sw - r.w };
    });
    focus(ui, key);
}

/// The three windows used last share the desktop: side by side, or one under
/// the other upright. Apps in Split View wait for a second one in vain, a
/// desktop has room for three
fn thirds(ui: &AppWindow) {
    let (sw, sh) = screen(ui);
    let desk = ui.global::<Wm>().get_desk();
    let mut v: Vec<WinItem> = rows().into_iter().filter(|r| r.desk == desk && !r.min).collect();
    v.sort_by_key(|r| std::cmp::Reverse(r.z));
    v.truncate(3);
    if v.len() < 2 {
        crate::controller::toast(ui, "Open two or three windows first");
        return;
    }
    // from the left in the order they already stand
    v.sort_by(|a, b| (a.x + a.y).total_cmp(&(b.x + b.y)));
    let (n, h) = (v.len() as f32, sh - TASKBAR);
    for (i, r) in v.iter().enumerate() {
        let saved = (r.x, r.y, r.w, r.h);
        set_win(r.key, |w| {
            if w.restore.is_none() {
                w.restore = Some(saved);
            }
        });
        let i = i as f32;
        edit(ui, r.key, |r| {
            r.max = false;
            if sw > sh {
                (r.x, r.y, r.w, r.h) = ((sw / n * i).round(), 0.0, (sw / n).floor(), h);
            } else {
                (r.x, r.y, r.w, r.h) = (0.0, (h / n * i).round(), sw, (h / n).floor());
            }
        });
    }
}

fn maximize(ui: &AppWindow, key: i32) {
    let Some(r) = get(key) else { return };
    if r.max {
        edit(ui, key, |r| r.max = false);
        return;
    }
    // a window snapped to a half: back to where it was before
    let restore = ST.with(|s| s.borrow_mut().wins.iter_mut().find(|w| w.key == key).and_then(|w| w.restore.take()));
    if let Some((x, y, w, h)) = restore {
        edit(ui, key, |r| {
            r.x = x;
            r.y = y;
            r.w = w;
            r.h = h;
        });
    } else {
        edit(ui, key, |r| r.max = true);
    }
    focus(ui, key);
}

// ---- outside apps (called by ctl_wl) ----

/// An outside app started for a window has its window
pub fn wl_opened(ui: &AppWindow, app: &str, id: u32) {
    let key = ST.with(|s| {
        let mut s = s.borrow_mut();
        let w = s.wins.iter_mut().find(|w| w.app == app && (w.starting || w.wl.is_none()))?;
        w.wl = Some(id);
        w.starting = false;
        Some(w.key)
    });
    let Some(key) = key else { return };
    edit(ui, key, |r| {
        r.wl = true;
        r.status = "".into();
    });
    // its size, now that it can be told
    #[cfg(feature = "native")]
    if let Some((w, h)) = SIZES.with(|s| s.borrow().iter().find(|(k, _)| *k == key).map(|(_, v)| *v)) {
        crate::ctl_wl::size_of(id, w, h);
    }
    #[cfg(feature = "native")]
    if ui.global::<Wm>().get_focus_key() == key {
        crate::ctl_wl::focus_window(id);
    }
    sync_extras(ui);
}

pub fn wl_closed(ui: &AppWindow, id: u32) {
    if let Some(key) = key_of_wl(id) {
        set_win(key, |w| w.wl = None);
        remove(ui, key);
    }
}

/// A new picture of a window's outside app (CPU path)
pub fn wl_frame(ui: &AppWindow, id: u32, img: slint::Image) {
    let Some(key) = key_of_wl(id) else { return };
    edit(ui, key, |r| {
        r.frame = img;
        r.scene = false;
        r.ready = true;
    });
}

/// New layers of a window's outside app (GPU path)
pub fn wl_layers(ui: &AppWindow, id: u32, layers: Vec<crate::WlLayer>) {
    let Some(key) = key_of_wl(id) else { return };
    edit(ui, key, |r| {
        r.layers = slint::ModelRc::new(VecModel::from(layers));
        r.scene = true;
        r.ready = true;
    });
}

// ---- keys from a hardware keyboard ----

/// Linux key code of a key Slint names, and whether it needs Shift
fn evdev(t: &str) -> Option<(u32, bool)> {
    use slint::platform::Key;
    let named: [(Key, u32); 20] = [
        (Key::Backspace, 14),
        (Key::Tab, 15),
        (Key::Return, 28),
        (Key::Escape, 1),
        (Key::LeftArrow, 105),
        (Key::RightArrow, 106),
        (Key::UpArrow, 103),
        (Key::DownArrow, 108),
        (Key::Delete, 111),
        (Key::Home, 102),
        (Key::End, 107),
        (Key::PageUp, 104),
        (Key::PageDown, 109),
        (Key::F1, 59),
        (Key::F2, 60),
        (Key::F3, 61),
        (Key::F4, 62),
        (Key::F5, 63),
        (Key::F11, 87),
        (Key::F12, 88),
    ];
    for (key, code) in named {
        if t == SharedString::from(key).as_str() {
            return Some((code, false));
        }
    }
    let mut it = t.chars();
    let c = it.next()?;
    if it.next().is_some() {
        return None;
    }
    let lower = c.to_ascii_lowercase();
    let code = if let Some(i) = "qwertyuiop".find(lower) {
        16 + i as u32
    } else if let Some(i) = "asdfghjkl".find(lower) {
        30 + i as u32
    } else if let Some(i) = "zxcvbnm".find(lower) {
        44 + i as u32
    } else if let Some(d) = c.to_digit(10) {
        if d == 0 { 11 } else { 1 + d }
    } else {
        match c {
            ' ' => 57,
            '\n' | '\r' => 28,
            '-' => 12,
            '=' => 13,
            '[' => 26,
            ']' => 27,
            ';' => 39,
            '\'' => 40,
            ',' => 51,
            '.' => 52,
            '/' => 53,
            '\\' => 43,
            '`' => 41,
            _ => return None,
        }
    };
    Some((code, c.is_ascii_uppercase()))
}

/// An outside app gets the keys now
fn key_target(ui: &AppWindow) -> bool {
    let wm = ui.global::<Wm>();
    if wm.get_mode() == 1 {
        return wl_of(wm.get_focus_key()).is_some();
    }
    let g = ui.global::<Shell>();
    g.get_app_open() && g.get_wl_app()
}

fn hw_key(ui: &AppWindow, t: &str, ctrl: bool, alt: bool, shift: bool, meta: bool) -> bool {
    use slint::platform::Key;
    let wm = ui.global::<Wm>();
    let is = |key: Key| t == SharedString::from(key).as_str();
    // modifiers alone
    if is(Key::Meta) || is(Key::MetaR) {
        ST.with(|s| s.borrow_mut().meta_alone = true);
        return true;
    }
    if is(Key::Control) || is(Key::ControlR) || is(Key::Shift) || is(Key::ShiftR) || is(Key::Alt) || is(Key::AltGr) {
        return false;
    }
    ST.with(|s| s.borrow_mut().meta_alone = false);
    let n = model().row_count() as i32;
    // Alt+Tab: the windows (desktop) or the recent apps (tablet)
    if alt && is(Key::Tab) {
        if wm.get_mode() == 1 {
            if n > 0 {
                let i = if wm.get_switch_open() { (wm.get_switch_idx() + if shift { n - 1 } else { 1 }) % n } else { 1.min(n - 1) };
                wm.set_switch_idx(i);
                wm.set_switch_open(true);
            }
        } else {
            ui.invoke_hw_recents();
        }
        return true;
    }
    // Alt+F4: the window in front closes (the app in tablet mode)
    if alt && is(Key::F4) {
        if wm.get_mode() == 1 {
            let k = wm.get_focus_key();
            if k >= 0 {
                remove(ui, k);
            }
        } else if ui.global::<Shell>().get_app_open() {
            ui.global::<Shell>().invoke_close_app();
            ui.global::<Shell>().set_screen(crate::ScreenId::Home);
        }
        return true;
    }
    let g = ui.global::<Shell>();
    if is(Key::Escape) && (wm.get_start_open() || wm.get_library_open() || wm.get_switch_open() || wm.get_menu_open() || wm.get_picking() > 0 || g.get_controls_open() || wm.get_notifs_open()) {
        wm.set_start_open(false);
        wm.set_library_open(false);
        wm.set_switch_open(false);
        wm.set_menu_open(false);
        wm.set_picking(0);
        wm.set_notifs_open(false);
        g.set_controls_open(false);
        return true;
    }
    if meta {
        let k = wm.get_focus_key();
        let desk = wm.get_mode() == 1 && k >= 0;
        let lower = t.to_lowercase();
        if lower == "d" {
            wm.invoke_show_desktop();
        } else if lower == "t" && wm.get_mode() == 1 {
            wm.invoke_thirds();
        } else if lower == "e" {
            open_win(ui, "files");
        } else if lower == "i" {
            open_win(ui, "settings");
        } else if lower == "a" {
            g.set_controls_open(!g.get_controls_open());
        } else if lower == "n" {
            wm.set_notifs_open(!wm.get_notifs_open());
        } else if lower == "f" || lower == " " {
            crate::nx::run("search");
        } else if lower == "z" {
            reopen(ui);
        } else if let Some(d) = lower.parse::<usize>().ok().filter(|d| (1..=9).contains(d)) {
            let id = crate::controller::shared().and_then(|st| st.try_borrow().ok().and_then(|s| s.store.data.dock.get(d - 1).cloned()));
            if let Some(id) = id {
                open_win(ui, &id);
            }
        } else if lower == "m" {
            set_mode(ui, if wm.get_mode() == 1 { 0 } else { 1 });
        } else if is(Key::LeftArrow) && desk {
            snap(ui, k, -1);
        } else if is(Key::RightArrow) && desk {
            snap(ui, k, 1);
        } else if is(Key::UpArrow) && desk {
            maximize(ui, k);
        } else if is(Key::DownArrow) && desk {
            wm.invoke_min_win(k);
        } else if is(Key::Tab) {
            wm.set_desk((wm.get_desk() + 1) % wm.get_desks().max(1));
            sync_extras(ui);
        } else {
            return false;
        }
        return true;
    }
    // everything else: the outside app that has the keys
    if !key_target(ui) {
        return false;
    }
    #[cfg(feature = "native")]
    {
        let one = t.chars().count() == 1;
        let printable = one && t.chars().all(|c| !c.is_control() && !('\u{E000}'..='\u{F8FF}').contains(&c));
        if printable && !ctrl && !alt {
            crate::ctl_wl::hw_key(None, Vec::new(), t);
        } else if let Some((code, upper)) = evdev(t) {
            let mut mods = Vec::new();
            if ctrl {
                mods.push(29);
            }
            if alt {
                mods.push(56);
            }
            if shift || upper {
                mods.push(42);
            }
            crate::ctl_wl::hw_key(Some(code), mods, t);
        } else {
            return false;
        }
    }
    #[cfg(not(feature = "native"))]
    let _ = (ctrl, shift, evdev(t));
    true
}

fn hw_key_up(ui: &AppWindow, t: &str) {
    use slint::platform::Key;
    let wm = ui.global::<Wm>();
    let is = |key: Key| t == SharedString::from(key).as_str();
    if (is(Key::Alt) || is(Key::AltGr)) && wm.get_switch_open() {
        wm.set_switch_open(false);
        if let Some(r) = model().row_data(wm.get_switch_idx().max(0) as usize) {
            if r.desk != wm.get_desk() {
                wm.set_desk(r.desk);
            }
            focus(ui, r.key);
            sync_extras(ui);
        }
        return;
    }
    if (is(Key::Meta) || is(Key::MetaR)) && ST.with(|s| std::mem::take(&mut s.borrow_mut().meta_alone)) {
        if wm.get_mode() == 1 {
            wm.set_start_open(!wm.get_start_open());
        } else {
            wm.set_library_open(!wm.get_library_open());
        }
    }
}

/// The App Library's groups and every app A to Z (from the controller)
pub const GROUP_NAMES: [&str; 7] = ["Productivity", "Internet", "Photo & Media", "System", "Mobile apps", "Linux", "Other"];

thread_local! {
    /// apps moved to another group of the App Library (prefs "grp_<app>")
    static GROUPS: RefCell<std::collections::HashMap<String, usize>> = RefCell::new(Default::default());
}

pub fn set_groups(prefs: &std::collections::BTreeMap<String, String>) {
    let m = prefs
        .iter()
        .filter_map(|(k, v)| Some((k.strip_prefix("grp_")?.to_string(), v.parse::<usize>().ok()?.checked_sub(1)?)))
        .filter(|(_, g)| *g < GROUP_NAMES.len())
        .collect();
    GROUPS.with(|g| *g.borrow_mut() = m);
}

pub fn push_library(ui: &AppWindow, all: Vec<AppEntry>) {
    let wm = ui.global::<Wm>();
    let group = |e: &AppEntry| -> usize {
        let id = e.id.as_str();
        if let Some(g) = GROUPS.with(|g| g.borrow().get(id).copied()) {
            return g;
        }
        match id {
            "notes" | "calendar" | "mail" | "files" | "calculator" | "clock" | "code" => 0,
            "browser" | "maps" | "weather" => 1,
            "music" | "radio" | "camera" | "studio" | "photos" | "tube" => 2,
            "settings" | "store" | "windows" | "cast" => 3,
            _ if id.starts_with("web:") => 1,
            _ if id.starts_with("linux.") => 5,
            _ if e.android => 4,
            _ => 6,
        }
    };
    let names = GROUP_NAMES;
    let i = ui.global::<crate::Icons>();
    let glyphs = [i.get_app_notes(), i.get_app_browser(), i.get_app_music(), i.get_app_settings(), i.get_app_store(), i.get_code_f(), i.get_star_f()];
    let mut cats: Vec<LibCat> = Vec::new();
    for (gi, name) in names.iter().enumerate() {
        let apps: Vec<AppEntry> = all.iter().filter(|e| group(e) == gi).cloned().collect();
        if apps.is_empty() {
            continue;
        }
        cats.push(LibCat { name: crate::i18n::tr(name).into(), glyph: glyphs[gi].clone(), apps: slint::ModelRc::new(VecModel::from(apps)) });
    }
    wm.set_library(slint::ModelRc::new(VecModel::from(cats)));
    wm.set_all_apps(slint::ModelRc::new(VecModel::from(all)));
}

/// The NOXEN options from the saved preferences (Settings)
pub fn apply_prefs(ui: &AppWindow, prefs: &std::collections::BTreeMap<String, String>) {
    crate::nx::apply(ui, prefs);
    let b = |k: &str, def: bool| prefs.get(k).map(|v| v == "1").unwrap_or(def);
    // the theme engine: colours, shadows, motion
    if crate::style::set_look(prefs) {
        crate::style::reapply(ui);
    }
    let th = ui.global::<crate::Theme>();
    // Speed mode: the lightest look (no shadows, glass or long animations)
    let speed = b("nx_speed", false);
    th.set_flat(speed || !b("nx_shadows", false));
    th.set_calm(speed || b("nx_motion", false));
    th.set_depth(b("nx_depth", true));
    let is = |k: &str, l: &[&str]| prefs.get(k).and_then(|v| l.iter().position(|x| x == v)).unwrap_or(0) as i32;
    th.set_widget_look(is("nx_widgetlook", &["Their own colours", "Glass", "Solid", "Clear"]));
    th.set_dock_look(is("nx_docklook", &["Glass", "Solid", "None"]));
    th.set_round(crate::themes::round(prefs.get("nx_cards").map(String::as_str).unwrap_or("")));
    let hw = prefs.get("nx_homewp").and_then(|v| v.parse::<i32>().ok()).unwrap_or(-1);
    if hw != ui.global::<crate::Style>().get_home_wallpaper() || ui.global::<crate::Style>().get_home_image().size().width == 0 {
        crate::style::set_home_wp(ui, hw);
    }
    let o = |k: &str| prefs.get(k).map(String::as_str).unwrap_or("");
    let (body, display) = match o("nx_font") {
        "Google Sans Rounded" => ("Google Sans Rounded", "Google Sans Rounded"),
        "Droid Sans" => ("Droid Sans", "Droid Sans"),
        "Droid Serif" => ("Droid Serif", "Droid Serif"),
        "Google Sans" => ("Google Sans Flex", "Google Sans Rounded"),
        _ => ("Inter", "Inter"),
    };
    th.set_body(body.into());
    th.set_display(display.into());
    th.set_clock_font(match o("nx_clockfont") {
        "Google Sans" => "Google Sans Flex",
        "Serif" => "Droid Serif",
        "Mono" => "JetBrains Mono",
        "Droid Sans" => "Droid Sans",
        "Rounded" => "Google Sans Rounded",
        _ => "Inter",
    }.into());
    th.set_clock_weight(match o("nx_clockweight") { "Regular" => 400, "Bold" => 700, _ => 500 });
    th.set_clock_tint(match o("nx_clocktint") { "Accent" => 1, "Silver" => 2, "Indigo" => 3, _ => 0 });
    ui.global::<crate::Style>().set_clock_place(match o("nx_clockplace") { "Lower" => 1, "Where the picture is calm" => 2, _ => 0 });
    th.set_wp_dim(match o("nx_dim") { "Light" => 0.15, "Strong" => 0.35, _ => 0.0 });
    let wm = ui.global::<Wm>();
    wm.set_multitask_on(b("nx_multitask", true));
    wm.set_show_recent(b("nx_recent", true));
    wm.set_snap_on(b("nx_snap", true));
    ui.global::<crate::Nx>().set_stage(b("nx_stage", true));
    wm.set_home_widgets(b("nx_widgets", true));
    crate::widgets::load(ui, prefs);
    wm.set_glass(!speed && b("nx_glass", true));
    wm.set_pill_on(b("nx_pill", true));
    wm.set_corners(match o("nx_corners") { "Small" => 16.0, "Medium" => 26.0, "Large" => 38.0, _ => 0.0 });
    wm.set_desk_auto(b("nx_deskauto", true));
    wm.set_lock_widgets(b("nx_lockwidgets", true));
    wm.set_home_labels(b("nx_labels", true));
    crate::widgets::set_free(ui, b("nx_free", true));
    wm.set_taskbar_left(b("nx_tbleft", false));
    // the option stores the label picked
    wm.set_lock_style(prefs.get("nx_lockstyle").map(|v| (v == "Classic") as i32).unwrap_or(0));
    let desks = prefs.get("nx_desks").and_then(|v| v.chars().next()).and_then(|c| c.to_digit(10)).unwrap_or(2) as i32;
    wm.set_desks(desks.clamp(1, 4));
    if wm.get_desk() >= wm.get_desks() {
        wm.set_desk(0);
    }
    // Split View off: the apps in it go
    if !wm.get_multitask_on() && wm.get_mode() == 0 {
        for k in [wm.get_split_key(), wm.get_over_key()] {
            if k >= 0 {
                remove(ui, k);
            }
        }
    }
}

/// A NOXEN switch in Settings changed (already saved)
pub fn pref_changed(ui: &AppWindow, k: &str, on: bool) {
    match k {
        "nx_desktop" => {
            AUTO.with(|a| a.set(false));
            // Settings may hold the shell state here: switch right after
            let w = ui.as_weak();
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                if let Some(ui) = w.upgrade() {
                    set_mode(&ui, on as i32);
                }
            });
        }
        "nx_hud" => ui.global::<crate::Perf>().set_hud(on),
        "nx_temp" if on => {
            let _ = std::fs::create_dir_all(crate::nx::temp_dir());
        }
        _ => {}
    }
    if let Some(st) = crate::controller::shared() {
        if let Ok(s) = st.try_borrow() {
            apply_prefs(ui, &s.store.data.prefs);
        }
    }
}

thread_local! {
    /// desktop mode was turned on because a keyboard or mouse came
    static AUTO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static INPUT_SEEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static INPUT_TIMER: slint::Timer = slint::Timer::default();
}

/// A real keyboard or mouse is connected (USB, Bluetooth): a keyboard has
/// LEDs (EV=120013), a mouse or touchpad moves relatively (REL=). The
/// tablet's own keys and touch screen have neither
fn input_devices() -> (bool, bool) {
    let all = std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default();
    let (mut kbd, mut mouse) = (false, false);
    for block in all.split("\n\n") {
        if block.lines().any(|l| l.starts_with("B: EV=120013")) {
            kbd = true;
        }
        if block.lines().any(|l| l.starts_with("B: REL=") && l.trim_end() != "B: REL=0") {
            mouse = true;
        }
    }
    (kbd, mouse)
}

thread_local! {
    static APPS_STAMP: std::cell::RefCell<Vec<Option<std::time::SystemTime>>> = std::cell::RefCell::new(crate::linux_apps::apps_stamp());
}

/// The test hook's commands, run one after the other 900 ms apart (time for
/// each screen to settle before a picture)
fn test_commands(ui: &AppWindow, text: &str) {
    let lines: Vec<String> = text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    for (i, l) in lines.into_iter().enumerate() {
        let w = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(900 * i as u64), move || {
            let Some(ui) = w.upgrade() else { return };
            let shell = ui.global::<Shell>();
            let dark = || ui.global::<crate::Theme>().get_dark();
            match l.as_str() {
                "home" => {
                    ui.global::<Wm>().set_library_open(false);
                    shell.set_controls_open(false);
                    if shell.get_app_open() {
                        shell.invoke_close_app();
                    }
                }
                "library" => ui.global::<Wm>().set_library_open(true),
                "controls" => shell.set_controls_open(true),
                "light" => {
                    if dark() {
                        ui.global::<crate::Sys>().invoke_toggle("dark".into());
                    }
                }
                "dark" => {
                    if !dark() {
                        ui.global::<crate::Sys>().invoke_toggle("dark".into());
                    }
                }
                l if l.starts_with("shot:") => crate::controller::test_shot(&ui, &l[5..]),
                "desktop" => set_mode(&ui, 1),
                "tablet" => set_mode(&ui, 0),
                "launchpad" => ui.global::<Wm>().set_start_open(true),
                l if l.starts_with("settings:") => {
                    if ui.global::<Wm>().get_mode() == 1 {
                        ui.global::<Wm>().invoke_open_win("settings".into());
                    } else {
                        shell.invoke_open_app("settings".into(), 600.0, 400.0, 56.0);
                    }
                    ui.global::<crate::Settings>().invoke_open_page(l[9..].into());
                }
                // an app opened by its id, a page in the browser
                l if l.starts_with("open:") => shell.invoke_open_app(l[5..].into(), 600.0, 400.0, 56.0),
                l if l.starts_with("url:") => crate::ctl_wl::open_url(&ui, &l[4..]),
                // a finger drag "x1,y1,x2,y2,ms" (logical pixels), as on the glass
                l if l.starts_with("drag:") => test_drag(&ui, &l[5..]),
                // frames over "ms": the shell's and the apps' own, in the log
                l if l.starts_with("measure:") => test_measure(l[8..].parse().unwrap_or(2000)),
                _ => {}
            }
        });
    }
}

fn test_drag(ui: &AppWindow, spec: &str) {
    use slint::platform::{PointerEventButton, WindowEvent};
    let v: Vec<f32> = spec.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    if v.len() < 5 {
        return;
    }
    let (x1, y1, x2, y2, ms) = (v[0], v[1], v[2], v[3], v[4].max(16.0));
    let at = |t: f32| slint::LogicalPosition::new(x1 + (x2 - x1) * t, y1 + (y2 - y1) * t);
    ui.window().dispatch_event(WindowEvent::PointerPressed { position: at(0.0), button: PointerEventButton::Left });
    let steps = (ms / 16.0) as u32;
    for i in 1..=steps {
        let w = ui.as_weak();
        let p = at(i as f32 / steps as f32);
        slint::Timer::single_shot(std::time::Duration::from_millis(16 * i as u64), move || {
            let Some(ui) = w.upgrade() else { return };
            ui.window().dispatch_event(WindowEvent::PointerMoved { position: p });
            if i == steps {
                ui.window().dispatch_event(WindowEvent::PointerReleased { position: p, button: PointerEventButton::Left });
            }
        });
    }
}

fn test_measure(ms: u64) {
    use std::sync::atomic::Ordering;
    let f0 = crate::ctl_wl::FRAMES_DRAWN.load(Ordering::Relaxed);
    let c0 = crate::wl::APP_COMMITS.load(Ordering::Relaxed);
    let t0 = std::time::Instant::now();
    slint::Timer::single_shot(std::time::Duration::from_millis(ms), move || {
        let s = t0.elapsed().as_secs_f32();
        let f = crate::ctl_wl::FRAMES_DRAWN.load(Ordering::Relaxed) - f0;
        let c = crate::wl::APP_COMMITS.load(Ordering::Relaxed) - c0;
        eprintln!("measure: {:.1} s, shell {:.0} fps, apps {:.0} frames/s", s, f as f32 / s, c as f32 / s);
    });
}

fn watch_input(ui: &AppWindow) {
    let w = ui.as_weak();
    INPUT_TIMER.with(|t| {
        t.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(3), move || {
            let Some(ui) = w.upgrade() else { return };
            if ui.global::<Shell>().get_screen_off() {
                return;
            }
            // test hook over the cable: commands in $XDG_RUNTIME_DIR/noxen-ctl
            // (home, library, controls, light, dark, shot:<name>), one a line
            if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
                let f = std::path::Path::new(&dir).join("noxen-ctl");
                if let Ok(text) = std::fs::read_to_string(&f) {
                    let _ = std::fs::remove_file(&f);
                    test_commands(&ui, &text);
                }
            }
            // an app installed or removed in the terminal: the home again
            let stamp = crate::linux_apps::apps_stamp();
            if APPS_STAMP.with(|s| s.replace(stamp.clone())) != stamp {
                if let Some(st) = crate::controller::shared() {
                    if let Ok(s) = st.try_borrow() {
                        crate::controller::push_apps(&ui, &s);
                    }
                }
            }
            let (kbd, mouse) = input_devices();
            let wm = ui.global::<Wm>();
            wm.set_has_keyboard(kbd);
            wm.set_has_mouse(mouse);
            let any = kbd || mouse;
            let was = INPUT_SEEN.with(|s| s.replace(any));
            if any == was || !wm.get_desk_auto() {
                return;
            }
            if any && wm.get_mode() == 0 {
                AUTO.with(|a| a.set(true));
                set_mode(&ui, 1);
                crate::controller::toast(&ui, "Desktop mode: a keyboard or mouse is connected");
            } else if !any && wm.get_mode() == 1 && AUTO.with(|a| a.get()) {
                AUTO.with(|a| a.set(false));
                set_mode(&ui, 0);
            }
        })
    });
}

pub fn wire(ui: &AppWindow) {
    let wm = ui.global::<Wm>();
    wm.set_wins(slint::ModelRc::from(model()));
    if let Some(st) = crate::controller::shared() {
        if let Ok(s) = st.try_borrow() {
            apply_prefs(ui, &s.store.data.prefs);
            // at start a keyboard already there does not switch the mode
            if s.live {
                INPUT_SEEN.with(|x| x.set({
                    let (k, m) = input_devices();
                    k || m
                }));
                watch_input(ui);
            }
        }
    }
    crate::widgets::wire(ui);
    macro_rules! cb {
        ($on:ident, |$ui:ident $(, $a:ident)*| $body:expr) => {{
            let w = ui.as_weak();
            wm.$on(move |$($a),*| {
                if let Some($ui) = w.upgrade() {
                    $body
                }
            });
        }};
    }
    cb!(on_set_mode, |ui, m| set_mode(&ui, m));
    cb!(on_split, |ui, app| split(&ui, &app));
    cb!(on_slide_over, |ui, app| slide_over(&ui, &app));
    cb!(on_close_split, |ui| {
        let k = ui.global::<Wm>().get_split_key();
        if k >= 0 {
            remove(&ui, k);
        }
    });
    cb!(on_close_over, |ui| {
        let k = ui.global::<Wm>().get_over_key();
        if k >= 0 {
            remove(&ui, k);
        }
    });
    cb!(on_swap_split, |ui| {
        let wm = ui.global::<Wm>();
        wm.set_split_swap(!wm.get_split_swap());
        wm.set_split_ratio(1.0 - wm.get_split_ratio());
    });
    cb!(on_split_promote, |ui| {
        // the second app takes the whole screen, the main one goes
        let wm = ui.global::<Wm>();
        let Some(r) = get(wm.get_split_key()) else { return };
        let app = r.app.to_string();
        remove(&ui, r.key);
        wm.set_split_swap(false);
        ui.global::<Shell>().invoke_open_app(app.into(), 0.0, 0.0, 60.0);
    });
    cb!(on_over_to_split, |ui| {
        let wm = ui.global::<Wm>();
        let k = wm.get_over_key();
        if k < 0 {
            return;
        }
        if wm.get_split_key() >= 0 {
            remove(&ui, wm.get_split_key());
        }
        wm.set_over_key(-1);
        wm.set_split_key(k);
        wm.set_split_ratio(0.5);
        if let Some(r) = get(k) {
            wm.set_split_win(r);
        }
        sync_extras(&ui);
    });
    cb!(on_split_to_over, |ui| {
        let wm = ui.global::<Wm>();
        let k = wm.get_split_key();
        if k < 0 {
            return;
        }
        if wm.get_over_key() >= 0 {
            remove(&ui, wm.get_over_key());
        }
        wm.set_split_key(-1);
        wm.set_over_key(k);
        wm.set_over_hidden(false);
        if let Some(r) = get(k) {
            wm.set_over_win(r);
        }
        sync_extras(&ui);
    });
    cb!(on_open_win, |ui, app| open_win(&ui, &app));
    cb!(on_close_win, |ui, k| remove(&ui, k));
    cb!(on_focus, |ui, k| {
        if ui.global::<Wm>().get_focus_key() != k || get(k).map(|r| r.min).unwrap_or(false) {
            focus(&ui, k);
        }
    });
    cb!(on_move_win, |ui, k, x, y| edit(&ui, k, |r| {
        r.x = x;
        r.y = y;
    }));
    cb!(on_resize_win, |ui, k, w, h| edit(&ui, k, |r| {
        r.w = w.max(320.0);
        r.h = h.max(240.0);
    }));
    cb!(on_min_win, |ui, k| {
        edit(&ui, k, |r| r.min = true);
        let wm = ui.global::<Wm>();
        if wm.get_focus_key() == k {
            wm.set_focus_key(top_window(k));
        }
        sync_extras(&ui);
    });
    cb!(on_max_win, |ui, k| maximize(&ui, k));
    cb!(on_snap_win, |ui, k, side| snap(&ui, k, side));
    cb!(on_thirds, |ui| thirds(&ui));
    wm.on_has_win(|app| has_window(&app));
    cb!(on_win_to_desk, |ui, k, d| {
        edit(&ui, k, |r| r.desk = d);
        let wm = ui.global::<Wm>();
        if wm.get_focus_key() == k {
            wm.set_focus_key(top_window(k));
        }
        sync_extras(&ui);
    });
    cb!(on_show_desktop, |ui| {
        // all minimised; again: all back
        let desk = ui.global::<Wm>().get_desk();
        let mine: Vec<WinItem> = rows().into_iter().filter(|r| r.desk == desk).collect();
        let all_min = mine.iter().all(|r| r.min);
        for r in mine {
            edit(&ui, r.key, |x| x.min = !all_min);
        }
        sync_extras(&ui);
    });
    cb!(on_set_desk, |ui, d| {
        let wm = ui.global::<Wm>();
        wm.set_desk(d);
        wm.set_start_open(false);
        sync_extras(&ui);
        if let Some(n) = crate::plus::desk_name(d) {
            crate::controller::toast(&ui, &n);
        }
    });
    cb!(on_wl_touch, |ui, k, kind, x, y| {
        let _ = &ui;
        #[cfg(feature = "native")]
        if let Some(id) = wl_of(k) {
            crate::ctl_wl::touch_extra(id, kind as u8, 0, x, y);
        }
        let _ = (k, kind, x, y);
    });
    cb!(on_wl_size, |ui, k, w, h| {
        let _ = &ui;
        SIZES.with(|s| {
            let mut s = s.borrow_mut();
            s.retain(|(x, _)| *x != k);
            s.push((k, (w, h)));
        });
        #[cfg(feature = "native")]
        if let Some(id) = wl_of(k) {
            crate::ctl_wl::size_of(id, w, h);
        }
    });
    // the mouse wheel: a short drag, which every app scrolls with
    cb!(on_wl_scroll, |ui, k, x, y, dx, dy| {
        let _ = &ui;
        #[cfg(feature = "native")]
        if let Some(id) = wl_of(k) {
            crate::ctl_wl::touch_extra(id, 0, 9, x, y);
            crate::ctl_wl::touch_extra(id, 1, 9, x + dx, y + dy);
            crate::ctl_wl::touch_extra(id, 2, 9, x + dx, y + dy);
        }
        let _ = (k, x, y, dx, dy);
    });
    {
        let w = ui.as_weak();
        wm.on_hw_key(move |t, ctrl, alt, shift, meta| w.upgrade().map(|ui| hw_key(&ui, &t, ctrl, alt, shift, meta)).unwrap_or(false));
    }
    cb!(on_hw_key_up, |ui, t| hw_key_up(&ui, &t));
    cb!(on_ctx_check, |ui, app| {
        let wm = ui.global::<Wm>();
        wm.set_ctx_pinned(crate::controller::in_dock(&app));
        wm.set_ctx_removable(crate::controller::app_entry(&ui, &app).map(|e| e.removable).unwrap_or(false));
        let nx = ui.global::<crate::Nx>();
        nx.set_ctx_folder(app.starts_with("folder."));
        nx.set_ctx_pair(app.starts_with("pair:"));
    });
    cb!(on_screenshot, |ui| {
        // after the panel has left the screen
        let w = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(350), move || {
            if let Some(ui) = w.upgrade() {
                crate::controller::take_screenshot(&ui);
            }
        });
    });
    cb!(on_quick_note, |ui| {
        // Notes in Slide Over (a window on the desktop)
        if ui.global::<Wm>().get_mode() == 1 {
            open_win(&ui, "notes");
        } else if main_app(&ui).as_deref() != Some("notes") {
            slide_over(&ui, "notes");
        }
    });
}
