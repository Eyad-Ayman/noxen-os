// NOXEN OS: the clock animations run on.
//
// The first frame of a motion is the expensive one: the page is made, the
// picture that moves is drawn and kept. It takes 40 ms or more, and with the
// real time the next frame started that far into the motion: a jump, right
// where the eye follows. This clock leaves the time of such a frame out, so
// the motion starts where it should and only ends a little later.
//
// Frames drawn ahead (pace.rs) are not seen when they are drawn: each gets the
// time one refresh after the one before it, so the steps are even whatever
// each took to draw. That time runs before the real one by the frames that
// wait; when drawing ahead ends it stands still until the real one is there.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_micros(16_667);
/// Late by less than this is not a hitch
const SLACK: Duration = Duration::from_millis(8);
/// Two frames wait, one is being drawn
const LEAD: u32 = 3;

/// One refresh of the screen as it runs now
fn refresh() -> Duration {
    match crate::display::panel_refresh_hz() {
        61.. => Duration::from_micros(1_000_000 / crate::display::panel_refresh_hz() as u64),
        _ => FRAME,
    }
}
/// At most this much is left out for one frame
const MOST: Duration = Duration::from_millis(150);

#[derive(Default)]
struct Clock {
    /// Real time left out so far
    skew: Duration,
    /// Real time of the last turn of the event loop
    last: Duration,
    /// The last turn drew a frame of a motion
    drew: bool,
    /// Frames of this motion so far
    run: u32,
    /// The last turn's frame was one drawn ahead
    ahead: bool,
    /// The time given to the frames drawn ahead
    plan: Duration,
}

impl Clock {
    fn now(&self, real: Duration) -> Duration {
        real.saturating_sub(self.skew).max(self.plan)
    }

    fn frame(&mut self, animating: bool, ahead: bool) {
        if ahead && !self.ahead {
            self.plan = self.now(self.last).max(self.plan);
        }
        self.ahead = ahead;
        self.drew = animating;
        self.run = if animating { self.run + 1 } else { 0 };
    }

    fn turn(&mut self, real: Duration) {
        let one = refresh();
        let took = real.saturating_sub(self.last);
        self.last = real;
        if !std::mem::take(&mut self.drew) {
            return;
        }
        if self.ahead {
            let base = real.saturating_sub(self.skew);
            let next = self.plan + one;
            // nothing is saved any more and this one was late: a refresh is
            // caught up at most, the rest is left out
            if base > next + one + SLACK {
                self.skew += (base - next - one).min(MOST);
            }
            // never further before the real time than the frames that wait
            self.plan = next.min(base + one * LEAD).max(self.plan);
            return;
        }
        // later in a motion a steady 30 frames a second must keep its pace
        let step = if self.run <= 3 { one } else { one * 2 };
        if took > step + SLACK {
            self.skew += (took - step).min(MOST);
        }
    }
}

static CLOCK: Mutex<Clock> = Mutex::new(Clock {
    skew: Duration::ZERO,
    last: Duration::ZERO,
    drew: false,
    run: 0,
    ahead: false,
    plan: Duration::ZERO,
});

fn real() -> Duration {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed()
}

/// NOXEN_REAL_CLOCK=1 keeps the real time, to compare
fn off() -> bool {
    static OFF: OnceLock<AtomicBool> = OnceLock::new();
    OFF.get_or_init(|| AtomicBool::new(std::env::var_os("NOXEN_REAL_CLOCK").is_some())).load(Relaxed)
}

/// What the platform gives Slint as the time since the start
pub fn now() -> Duration {
    let real = real();
    CLOCK.lock().unwrap().now(real)
}

/// A frame was drawn; `animating`: a motion goes on after it
pub fn frame(animating: bool, ahead: bool) {
    if !off() {
        CLOCK.lock().unwrap().frame(animating, ahead);
    }
}

/// The event loop starts a turn
pub fn turn() {
    if !off() {
        CLOCK.lock().unwrap().turn(real());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_slow_first_frame_is_left_out() {
        let mut c = Clock::default();
        c.turn(ms(1000));
        c.frame(true, false);
        c.turn(ms(1044));
        assert_eq!(c.skew, ms(44) - FRAME);
        // the next ones are on time
        for i in 1..=5 {
            c.frame(true, false);
            c.turn(ms(1044 + i * 17));
        }
        assert_eq!(c.skew, ms(44) - FRAME);
    }

    #[test]
    fn idle_time_and_a_steady_30_are_kept() {
        let mut c = Clock::default();
        c.turn(ms(0));
        c.frame(false, false);
        c.turn(ms(60_000));
        assert_eq!(c.skew, Duration::ZERO);
        c.run = 10;
        for i in 1..=10 {
            c.frame(true, false);
            c.turn(ms(60_000 + i * 33));
        }
        assert_eq!(c.skew, Duration::ZERO);
    }

    #[test]
    fn one_frame_leaves_out_so_much_and_no_more() {
        let mut c = Clock::default();
        c.frame(true, false);
        c.turn(ms(5000));
        assert_eq!(c.skew, MOST);
    }

    #[test]
    fn frames_ahead_step_evenly_and_hide_a_slow_one() {
        let mut c = Clock::default();
        c.last = ms(1000);
        let (mut real, mut seen) = (ms(1000), Vec::new());
        // quick ones of 8 ms until two wait, then one a refresh, one of 40 ms
        for took in [8, 8, 8, 17, 17, 17, 40, 8, 8, 17, 17] {
            c.frame(true, true);
            real += ms(took);
            c.turn(real);
            seen.push(c.now(real));
        }
        for w in seen.windows(2) {
            assert_eq!(w[1] - w[0], FRAME);
        }
        assert_eq!(c.skew, Duration::ZERO);
    }

    #[test]
    fn the_time_never_goes_back_nor_runs_away() {
        let mut c = Clock::default();
        c.last = ms(1000);
        let (mut real, mut was) = (ms(1000), ms(1000));
        // turns that drew nothing on the screen come at once
        for _ in 0..200 {
            c.frame(true, true);
            real += ms(1);
            c.turn(real);
            let now = c.now(real);
            assert!(now >= was && now <= real + FRAME * LEAD);
            was = now;
        }
        // a finger: it waits for the real time, then goes on with it
        for i in 1..=10 {
            c.frame(true, false);
            c.turn(real + ms(16 * i));
            let now = c.now(real + ms(16 * i));
            assert!(now >= was);
            was = now;
        }
        assert_eq!(was, real + ms(160) - c.skew);
    }

    #[test]
    fn a_very_slow_frame_ahead_is_left_out() {
        let mut c = Clock::default();
        c.last = ms(1000);
        c.frame(true, true);
        c.turn(ms(1100));
        let first = c.now(ms(1100));
        assert!(first <= ms(1000) + FRAME * 2 + Duration::from_micros(1));
        assert!(c.skew > ms(60));
    }
}
