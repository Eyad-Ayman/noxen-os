//! The screen reader: one tap says what is under the finger, two taps use it,
//! two fingers scroll and swipe as one does otherwise. It reads the shell's own
//! pages from what is drawn (their texts, switches and icons), so no page had to
//! be written for it. What a website or an Android app draws is a picture to us:
//! there a finger works as always.

use std::cell::{Cell, RefCell};
use std::ops::ControlFlow;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use i_slint_core::accessibility::AccessibleStringProperty as Prop;
use i_slint_core::graphics::PathData;
use i_slint_core::item_tree::{ItemRc, ParentItemTraversalMode};
use i_slint_core::items::{AccessibleRole, BasicBorderRectangle, BorderRectangle, ComplexText, ImageItem, InputType, ItemRef, Opacity, Path, Rectangle, SimpleText, TextInput, TouchArea};
use i_slint_core::lengths::{LogicalPoint, LogicalRect};
use i_slint_core::window::WindowInner;
use slint::ComponentHandle;

use crate::controller::ui_handle;
use crate::{AppWindow, Icons, Shell};

static ON: AtomicBool = AtomicBool::new(false);

/// Two taps are one wish when the second comes this soon after the first
const TWICE_MS: u128 = 450;

pub struct Found {
    pub text: String,
    pub rect: LogicalRect,
}

#[derive(Default)]
struct Finger {
    /// the first finger of now goes through, moved by this much
    through: Option<(f32, f32)>,
    up: Option<Instant>,
    looked: Option<Instant>,
}

thread_local! {
    static F: RefCell<Finger> = RefCell::new(Finger::default());
    static LAST: RefCell<Option<Found>> = const { RefCell::new(None) };
    static VOICE: RefCell<Option<Child>> = const { RefCell::new(None) };
    static ASKED: Cell<bool> = const { Cell::new(false) };
}

/// The switch in Accessibility; called with every change of the settings
pub fn set(on: bool) {
    if ON.swap(on, Ordering::Relaxed) == on {
        ASKED.with(|a| a.set(true));
        return;
    }
    LAST.with(|l| l.borrow_mut().take());
    if on && ASKED.with(|a| a.replace(true)) {
        say(&crate::i18n::tr("Screen reader on. Tap to hear, tap twice to use, two fingers to scroll"));
    }
    // not at the start of the shell, only when it is switched by hand
    ASKED.with(|a| a.set(true));
}

/// Every finger before anything else sees it (kind 0 down, 1 move, 2 up). Where
/// it goes on, or None when it was only to listen
pub fn gate(kind: i32, slot: i32, x: f32, y: f32) -> Option<(f32, f32)> {
    if !ON.load(Ordering::Relaxed) || slot != 0 {
        return Some((x, y));
    }
    F.with(|f| {
        let mut f = f.borrow_mut();
        match kind {
            0 => {
                let twice = f.up.take().is_some_and(|t| t.elapsed().as_millis() < TWICE_MS);
                let to = if twice { LAST.with(|l| l.borrow().as_ref().map(|l| l.rect.center())) } else { None };
                f.through = to.map(|c| (c.x - x, c.y - y));
                if f.through.is_none() && content(x, y) {
                    f.through = Some((0.0, 0.0));
                }
                if f.through.is_none() {
                    f.looked = Some(Instant::now());
                    look(x, y);
                }
            }
            1 if f.through.is_none() && f.looked.is_some_and(|t| t.elapsed().as_millis() > 120) => {
                f.looked = Some(Instant::now());
                look(x, y);
            }
            2 if f.through.is_none() => f.up = Some(Instant::now()),
            _ => {}
        }
        let go = f.through.map(|(dx, dy)| (x + dx, y + dy));
        if kind == 2 {
            f.through = None;
        }
        go
    })
}

/// A website, an Android or a Linux app under the finger, and nothing of ours
fn content(x: f32, y: f32) -> bool {
    let Some(ui) = ui_handle() else { return true };
    let s = ui.global::<Shell>();
    s.get_app_open() && s.get_app_id().contains('.') && at(&ui, x, y).is_none()
}

fn look(x: f32, y: f32) {
    // after this event: the page may be in the middle of something
    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
        let Some(ui) = ui_handle() else { return };
        if ui.global::<Shell>().get_screen_off() {
            return;
        }
        let new = at(&ui, x, y);
        let same = LAST.with(|l| match (&*l.borrow(), &new) {
            (Some(a), Some(b)) => a.text == b.text && a.rect == b.rect && F.with(|f| f.try_borrow().is_ok_and(|f| f.up.is_none())),
            _ => false,
        });
        if let Some(n) = new.as_ref().filter(|_| !same) {
            say(&n.text);
        }
        LAST.with(|l| *l.borrow_mut() = new);
    });
}

fn say(t: &str) {
    let ar = t.chars().any(|c| ('\u{600}'..='\u{6ff}').contains(&c));
    VOICE.with(|v| {
        let mut v = v.borrow_mut();
        if let Some(mut c) = v.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        let t: String = t.chars().take(600).collect();
        *v = Command::new("espeak-ng").args(["-v", if ar { "ar" } else { "en" }, "-s", "175", "--", &t]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok();
    });
}

fn place(i: &ItemRc) -> LogicalRect {
    let g = i.geometry();
    let (a, b) = (i.map_to_window(g.origin), i.map_to_window(LogicalPoint::new(g.max_x(), g.max_y())));
    LogicalRect::new(LogicalPoint::new(a.x.min(b.x), a.y.min(b.y)), (((b.x - a.x).abs()), ((b.y - a.y).abs())).into())
}

/// Drawn at all: a page that waits outside or is see-through says nothing
fn seen(i: &ItemRc) -> bool {
    let mut up = Some(i.clone());
    while let Some(p) = up {
        if ItemRef::downcast_pin::<Opacity>(p.borrow()).is_some_and(|o| Opacity::FIELD_OFFSETS.opacity().apply_pin(o).get() < 0.1) {
            return false;
        }
        up = p.parent_item(ParentItemTraversalMode::StopAtPopups);
    }
    i.is_visible()
}

enum What {
    Text(String),
    Icon(String),
    State(bool),
}

/// What is under this place of the window: a button or a row with all its words,
/// or a text
pub fn at(ui: &AppWindow, x: f32, y: f32) -> Option<Found> {
    let p = LogicalPoint::new(x, y);
    let root = ItemRc::new_root(WindowInner::from_pub(ui.window()).try_component()?);
    let size = place(&root).size;
    let mut words: Vec<(LogicalRect, What)> = Vec::new();
    let mut touch: Option<LogicalRect> = None;
    // back to front: a full rectangle hides what was before it
    root.visit_descendants(|i| {
        let item = i.borrow();
        let full = |b: slint::Brush| b.color().alpha() > 250;
        let cover = if let Some(r) = ItemRef::downcast_pin::<Rectangle>(item) {
            full(Rectangle::FIELD_OFFSETS.background().apply_pin(r).get())
        } else if let Some(r) = ItemRef::downcast_pin::<BasicBorderRectangle>(item) {
            full(BasicBorderRectangle::FIELD_OFFSETS.background().apply_pin(r).get())
        } else if let Some(r) = ItemRef::downcast_pin::<BorderRectangle>(item) {
            full(BorderRectangle::FIELD_OFFSETS.background().apply_pin(r).get())
        } else {
            ItemRef::downcast_pin::<ImageItem>(item).is_some()
        };
        if cover {
            let r = place(i);
            if r.area() > 40_000.0 && r.contains(p) && seen(i) {
                words.retain(|(w, _)| !r.contains_rect(w));
                if touch.is_some_and(|t| r.contains_rect(&t)) {
                    touch = None;
                }
            }
            return ControlFlow::<()>::Continue(());
        }
        if let Some(t) = ItemRef::downcast_pin::<TouchArea>(item) {
            let r = place(i);
            // a layer that only catches a swipe is no button
            if r.contains(p) && r.area() < size.area() * 0.3 && TouchArea::FIELD_OFFSETS.enabled().apply_pin(t).get() && seen(i) {
                touch = Some(r);
            }
        }
        let mut what = if let Some(t) = ItemRef::downcast_pin::<SimpleText>(item) {
            Some(What::Text(SimpleText::FIELD_OFFSETS.text().apply_pin(t).get().into()))
        } else if let Some(t) = ItemRef::downcast_pin::<ComplexText>(item) {
            Some(What::Text(ComplexText::FIELD_OFFSETS.text().apply_pin(t).get().into()))
        } else if let Some(t) = ItemRef::downcast_pin::<TextInput>(item) {
            // never what is typed into a password
            (TextInput::FIELD_OFFSETS.input_type().apply_pin(t).get() == InputType::Text).then(|| What::Text(TextInput::FIELD_OFFSETS.text().apply_pin(t).get().into()))
        } else if let Some(t) = ItemRef::downcast_pin::<Path>(item) {
            match Path::FIELD_OFFSETS.elements().apply_pin(t).get() {
                PathData::Commands(d) => icon(ui, &d).map(What::Icon),
                _ => None,
            }
        } else {
            None
        };
        if what.is_none() && i.is_accessible() {
            what = match i.accessible_role() {
                AccessibleRole::Switch => i.accessible_string_property(Prop::Checked).map(|c| What::State(c == "true")),
                AccessibleRole::Button => i.accessible_string_property(Prop::Label).map(|l| What::Text(l.into())),
                _ => None,
            };
        }
        if let Some(w) = what.filter(|w| !matches!(w, What::Text(t) if t.trim().is_empty())) {
            let r = place(i);
            if r.width() > 0.0 && r.height() > 0.0 && seen(i) {
                words.push((r, w));
            }
        }
        ControlFlow::Continue(())
    });
    let near = |r: &LogicalRect| r.inflate(6.0, 6.0).contains(p);
    let rect = touch.or_else(|| words.iter().rev().find(|(r, w)| near(r) && matches!(w, What::Text(_))).map(|(r, _)| *r))?;
    let mut mine: Vec<(LogicalRect, What)> = words.into_iter().filter(|(r, _)| rect.contains(r.center())).collect();
    // as it is read: line by line
    mine.sort_by(|a, b| ((a.0.center().y / 14.0) as i32, a.0.origin.x as i32).cmp(&((b.0.center().y / 14.0) as i32, b.0.origin.x as i32)));
    let mut out: Vec<String> = Vec::new();
    for (_, w) in &mine {
        if let What::Text(t) = w {
            let t = t.trim().to_string();
            if !out.contains(&t) {
                out.push(t);
            }
        }
    }
    // an icon only speaks where no word does
    if out.is_empty() {
        out.extend(mine.iter().find_map(|(_, w)| if let What::Icon(n) = w { Some(crate::i18n::tr(n)) } else { None }));
    }
    if let Some(on) = mine.iter().find_map(|(_, w)| if let What::State(s) = w { Some(*s) } else { None }) {
        out.push(crate::i18n::tr(if on { "On" } else { "Off" }));
    }
    if out.is_empty() {
        // the bar at the bottom is the way home
        out.push(crate::i18n::tr(if rect.min_y() > size.height - 60.0 && rect.height() < 40.0 { "Home" } else { "Button" }));
    }
    Some(Found { text: out.join(". "), rect })
}

/// The name of one of our icons, from its drawing
fn icon(ui: &AppWindow, d: &str) -> Option<String> {
    let i = ui.global::<Icons>();
    macro_rules! names {
        ($($get:ident $n:literal),* $(,)?) => { $(if i.$get() == d { return Some($n.into()); })* };
    }
    names!(
        get_back "Back", get_back_f "Back", get_fwd "Forward", get_fwd_f "Forward", get_close "Close", get_close_f "Close", get_search "Search", get_search_f "Search",
        get_plus "Add", get_plus_f "Add", get_trash "Delete", get_trash_f "Delete", get_more "More", get_more_f "More", get_menu "Menu", get_gear "Settings", get_gear_f "Settings",
        get_play "Play", get_play_f "Play", get_pause "Pause", get_pause_f "Pause", get_stop "Stop", get_stop_f "Stop", get_next "Next", get_next_f "Next", get_prev "Previous", get_prev_f "Previous",
        get_shuffle "Shuffle", get_star "Favourite", get_star_f "Favourite", get_share "Share", get_copy "Copy", get_paste "Paste", get_download "Download", get_download_f "Download",
        get_refresh "Refresh", get_refresh_f "Refresh", get_restart "Refresh", get_edit "Edit", get_edit_f "Edit", get_check "Done", get_check_f "Done", get_mic "Microphone", get_mic_f "Microphone",
        get_camera "Camera", get_camera_f "Camera", get_flash "Flash", get_flash_f "Flash", get_flip "Turn the camera", get_flip_f "Turn the camera", get_torch "Torch", get_torch_f "Torch",
        get_wifi "Wi-Fi", get_wifi_f "Wi-Fi", get_bluetooth "Bluetooth", get_bluetooth_f "Bluetooth", get_rotate "Rotation", get_rotate_f "Rotation", get_speaker "Sound", get_speaker_f "Sound", get_mute "Silent", get_mute_f "Silent",
        get_moon "Dark", get_moon_f "Dark", get_sun "Brightness", get_sun_f "Brightness", get_dnd "Do not disturb", get_dnd_f "Do not disturb", get_airplane "Flight mode", get_airplane_f "Flight mode",
        get_lock "Lock", get_lock_f "Lock", get_lockopen "Unlocked", get_power "Power", get_power_f "Power", get_home "Home", get_home_f "Home", get_send "Send", get_send_f "Send",
        get_backspace "Delete the last letter", get_keyboard "Keyboard", get_keyboard_f "Keyboard", get_help "Help", get_help_f "Help", get_info "About", get_info_f "About", get_tabs "Tabs", get_tabs_f "Tabs",
        get_visibility "Show", get_visibility_f "Show", get_folder "Folder", get_folder_f "Folder", get_picture "Picture", get_picture_f "Picture", get_attach "Attach", get_reply "Reply", get_up "Up", get_down "Down", get_chevron "More", get_expand_more "Open", get_expand_less "Close",
    );
    None
}
