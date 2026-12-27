// NOXEN OS: where the finger will be when the frame is seen.
//
// A touch is one to two frames old when its picture reaches the glass, so what
// is dragged trails behind the finger. A steady finger is put a few
// milliseconds further along its own way. A finger that slows, turns or stops
// gets no more than it really moved, so nothing runs past it and comes back.

use std::sync::atomic::{AtomicU32, Ordering};

static AHEAD_US: AtomicU32 = AtomicU32::new(0);
/// never further than this, in logical pixels
const MOST: f32 = 14.0;

/// How far ahead, in milliseconds; 0: off
pub fn set_touch_ahead(ms: u32) {
    AHEAD_US.store(ms.min(20) * 1000, Ordering::Relaxed);
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Track {
    last: Option<(u64, f32, f32)>,
    speed: Option<(f32, f32)>,
}

impl Track {
    pub(crate) fn down(&mut self, us: u64, x: f32, y: f32) {
        *self = Track { last: Some((us, x, y)), speed: None };
    }

    /// The place to use for this movement
    pub(crate) fn moved(&mut self, us: u64, x: f32, y: f32) -> (f32, f32) {
        self.at(us, x, y, AHEAD_US.load(Ordering::Relaxed) as f32)
    }

    fn at(&mut self, us: u64, x: f32, y: f32, ahead: f32) -> (f32, f32) {
        let Some((t, lx, ly)) = self.last.replace((us, x, y)) else { return (x, y) };
        let dt = us.saturating_sub(t) as f32;
        // a pause, or two readings of the same moment: nothing to go by
        if !(1000.0..40_000.0).contains(&dt) {
            self.speed = None;
            return (x, y);
        }
        let new = ((x - lx) / dt, (y - ly) / dt);
        let Some(old) = self.speed.replace(new) else { return (x, y) };
        // per axis: the slower of the last two, and nothing after a turn
        let steady = |a: f32, b: f32| if a * b <= 0.0 { 0.0 } else if a.abs() < b.abs() { a } else { b };
        let go = |v: f32| (v * ahead).clamp(-MOST, MOST);
        (x + go(steady(old.0, new.0)), y + go(steady(old.1, new.1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_steady_finger_is_met_and_a_stopping_one_is_not_passed() {
        let mut t = Track::default();
        t.down(0, 0.0, 0.0);
        assert_eq!(t.at(10_000, 10.0, 0.0, 8000.0), (10.0, 0.0));
        assert_eq!(t.at(20_000, 20.0, 0.0, 8000.0), (28.0, 0.0));
        // slows down: by the new, slower speed
        let (x, _) = t.at(30_000, 21.0, 0.0, 8000.0);
        assert!((x - 21.8).abs() < 0.01);
        // turns around: not at all
        assert_eq!(t.at(40_000, 15.0, 0.0, 8000.0).0, 15.0);
        // off
        assert_eq!(t.at(50_000, 5.0, 0.0, 0.0).0, 5.0);
    }

    #[test]
    fn never_far_and_not_after_a_pause() {
        let mut t = Track::default();
        t.down(0, 0.0, 0.0);
        t.at(10_000, 100.0, 0.0, 8000.0);
        assert_eq!(t.at(20_000, 200.0, 0.0, 8000.0).0, 214.0);
        assert_eq!(t.at(200_000, 300.0, 0.0, 8000.0).0, 300.0);
    }
}
