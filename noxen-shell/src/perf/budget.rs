//! The motion budget: every app's opening is timed frame by frame, and an app
//! that kept missing its frames opens plainer the next time (no rounded clip
//! around the growing window, the dearest part of that motion). The choice is
//! made before the motion starts, not after it stuttered. A plain opening
//! that is quick again earns the full one back.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::Instant;

use slint::ComponentHandle;

use crate::{AppWindow, Shell};

/// A frame later than this was seen: more than two and a half of the screen's
const LATE: u128 = 42;

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Cost {
    /// openings in a row that were slow (up) or quick (down)
    score: i32,
    pub plain: bool,
}

impl Cost {
    /// `late` frames of `all` in one opening
    pub fn learn(&mut self, late: u32, all: u32) {
        // nothing to judge: it was cut short, or answered by the first frame
        if all < 4 {
            return;
        }
        let slow = late * 5 >= all;
        self.score = if slow { self.score.max(0) + 1 } else { self.score.min(0) - 1 };
        if self.score >= 2 {
            self.plain = true;
        } else if self.score <= -6 {
            self.plain = false;
            self.score = 0;
        }
    }
}

#[derive(Default)]
struct Now {
    app: String,
    last: Option<Instant>,
    late: u32,
    all: u32,
}

thread_local! {
    static COSTS: RefCell<BTreeMap<String, Cost>> = const { RefCell::new(BTreeMap::new()) };
    static NOW: RefCell<Now> = RefCell::new(Now::default());
}

/// Before the window starts to grow
pub fn opening(ui: &AppWindow, app: &str) {
    let plain = COSTS.with(|c| c.borrow().get(app).is_some_and(|c| c.plain));
    ui.global::<Shell>().set_plain_open(plain);
    NOW.with(|n| *n.borrow_mut() = Now { app: app.into(), ..Now::default() });
}

/// One step of the motion, 0 to 1
fn step(t: f32) {
    let done = NOW.with(|n| {
        let mut n = n.borrow_mut();
        if n.app.is_empty() {
            return None;
        }
        let now = Instant::now();
        if let Some(l) = n.last.replace(now) {
            n.all += 1;
            n.late += (now.duration_since(l).as_millis() > LATE) as u32;
        }
        (t >= 0.999).then(|| std::mem::take(&mut *n))
    });
    if let Some(n) = done {
        COSTS.with(|c| c.borrow_mut().entry(n.app).or_default().learn(n.late, n.all));
    }
}

/// For the motion lab
pub fn words() -> String {
    let v: Vec<String> = COSTS.with(|c| c.borrow().iter().filter(|(_, c)| c.plain).map(|(k, _)| k.rsplit('.').next().unwrap_or(k).to_string()).collect());
    if v.is_empty() { String::new() } else { format!("{}: {}", crate::i18n::tr("These open in a lighter way, to stay smooth"), v.join(", ")) }
}

pub fn wire(ui: &AppWindow) {
    ui.global::<Shell>().on_open_step(step);
    ui.global::<Shell>().on_read_tilt(|| {
        let Some(ui) = crate::controller::ui_handle() else { return };
        // flat on the table there is no lean
        let a = crate::ctl_rotate::roll_deg_cached().unwrap_or(0.0);
        ui.global::<Shell>().set_tilt((a * 2.0).round() / 2.0);
        // in steps of ten: each one draws every glass on the screen again
        if ui.global::<crate::Nx>().get_tilt_light() {
            let th = ui.global::<crate::Theme>();
            let to = 150.0 + (a / 10.0).round() * 10.0;
            if th.get_light() != to {
                th.set_light(to);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_after_two_slow_and_back_after_six_quick() {
        let mut c = Cost::default();
        c.learn(5, 12);
        assert!(!c.plain);
        c.learn(1, 20);
        c.learn(5, 12);
        assert!(!c.plain, "one good one in between starts over");
        c.learn(5, 12);
        assert!(c.plain);
        c.learn(0, 2);
        (0..5).for_each(|_| c.learn(0, 20));
        assert!(c.plain);
        c.learn(0, 20);
        assert!(!c.plain);
    }
}
