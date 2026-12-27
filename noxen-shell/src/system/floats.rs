//! A copied text on a small piece of glass: held and let go over another app's
//! field, it is written there. It shows only with a second app on screen.
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition};

use crate::{AppWindow, Floats, Kbd, Wm};

/// The first words of it, on one line
fn short(t: &str) -> String {
    let one = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 40 { one.chars().take(39).chain(['…']).collect() } else { one }
}

/// Called with every text that was copied
pub fn copied(ui: &AppWindow, t: &str) {
    let wm = ui.global::<Wm>();
    let beside = wm.get_split_key() >= 0 || wm.get_over_key() >= 0 || (wm.get_mode() == 1 && slint::Model::row_count(&wm.get_wins()) > 1);
    let on = crate::plus::pref("nx_dragtext").as_deref() != Some("0");
    if !on || !beside || t.trim().is_empty() || t.len() > 20_000 {
        return;
    }
    let f = ui.global::<Floats>();
    f.set_shown(short(t).into());
    f.set_text(t.into());
}

pub fn wire(ui: &AppWindow) {
    let w = ui.as_weak();
    ui.global::<Floats>().on_drop_at(move |x, y, moved| {
        let Some(ui) = w.upgrade() else { return };
        let f = ui.global::<Floats>();
        let t = f.get_text();
        if !moved {
            return;
        }
        f.set_text("".into());
        // after this touch is over: a tap there puts the cursor in the field
        let w = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(60), move || {
            let Some(ui) = w.upgrade() else { return };
            let position = LogicalPosition::new(x, y);
            let button = PointerEventButton::Left;
            ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
            ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
            let w = ui.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(320), move || {
                if let Some(ui) = w.upgrade() {
                    ui.global::<Kbd>().invoke_paste_clip(t);
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn one_short_line() {
        assert_eq!(super::short(" a\n b "), "a b");
        assert_eq!(super::short(&"x".repeat(90)).chars().count(), 40);
    }
}
