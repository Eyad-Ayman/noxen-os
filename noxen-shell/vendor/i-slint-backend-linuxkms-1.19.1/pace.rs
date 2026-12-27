// NOXEN OS: frames straight to the screen while they are quick enough.
//
// Triple buffering keeps a slow frame from halving the rate, but it costs
// time: a finger's place was drawn, waited behind a queued frame and showed
// three refreshes later (77 ms on the SM-T585 at a steady 60 frames, 24/12).
// While frames are done within one refresh the event loop waits for the
// screen first, reads the finger then and draws: the frame shows at the next
// refresh. One late frame alone (a page being built) changes nothing: the
// queue would not have hidden it. Several among the last ones mean a motion
// too heavy for one refresh, and that one is drawn through the queue.

//
// A motion nobody holds goes another way: where everything will be is known
// before, so its frames are drawn ahead, up to two, and wait. A slow one then
// eats what the quick ones saved, and the eye sees none of it (the idea of
// Huawei's D-VSync, ASPLOS 2025). motion_clock.rs gives each the time it will
// be seen at. A finger on the glass ends it at once: that is drawn straight.

use std::cell::Cell;
use std::time::Duration;

/// Clean refreshes in the queue before frames go straight again
const FIRST: u32 = 12;
const MOST: u32 = 96;
/// So many late ones among the last eight bring the queue
const LATE: u32 = 3;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Pace {
    direct: bool,
    /// the last eight frames, a bit each: 1 = late
    recent: u8,
    /// refreshes in a row without a missed one
    clean: u32,
    need: u32,
    /// the frame being drawn or in flight began right after a refresh
    began: Option<Duration>,
    last: Option<Duration>,
}

impl Pace {
    const fn new() -> Self {
        Pace { direct: true, recent: 0, clean: 0, need: FIRST, began: None, last: None }
    }

    fn straight(&mut self) {
        self.direct = true;
        self.recent = 0;
        self.clean = 0;
        self.began = None;
    }

    fn begin(&mut self, now: Duration, period: Duration, ahead: bool) {
        // only one begun at a refresh tells how long a frame takes: one that
        // answers a touch in the middle of a refresh lands later anyway
        let fresh = self.last.is_some_and(|l| now.saturating_sub(l) < period / 3);
        // and one drawn ahead waits on purpose
        self.began = (self.direct && fresh && !ahead).then_some(now);
    }

    fn flip(&mut self, at: Duration, period: Duration) {
        let gap = self.last.replace(at).map(|l| at.saturating_sub(l));
        // a new motion after a rest: judged for itself
        if gap.is_some_and(|g| g >= period * 15) {
            self.need = (self.need / 2).max(FIRST);
            self.straight();
            return;
        }
        if self.direct {
            let Some(b) = self.began.take() else { return };
            let late = at.saturating_sub(b) > period * 3 / 2;
            self.recent = self.recent << 1 | late as u8;
            if self.recent.count_ones() >= LATE {
                self.direct = false;
                self.clean = 0;
                self.need = (self.need * 2).min(MOST);
            } else if self.recent == 0 {
                self.clean += 1;
                if self.clean >= MOST {
                    self.need = FIRST;
                }
            } else {
                self.clean = 0;
            }
            return;
        }
        match gap {
            Some(g) if g < period * 3 / 2 => self.clean += 1,
            _ => self.clean = 0,
        }
        if self.clean >= self.need {
            self.straight();
        }
    }
}

thread_local! {
    static PACE: Cell<Pace> = const { Cell::new(Pace::new()) };
}

/// NOXEN_KMS_DIRECT=0: always the queue, to compare
fn allowed() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("NOXEN_KMS_DIRECT").map(|v| v != "0").unwrap_or(true))
}

fn period() -> Duration {
    Duration::from_micros(1_000_000 / crate::display::panel_refresh_hz().max(1) as u64)
}

pub(crate) fn direct() -> bool {
    allowed() && PACE.with(|p| p.get().direct)
}

/// The first frames of a motion are the slow ones and nothing is saved yet
const SETTLED: u32 = 3;

thread_local! {
    /// a finger is on the glass
    static FINGER: Cell<bool> = const { Cell::new(false) };
    /// frames of this motion so far
    static RUN: Cell<u32> = const { Cell::new(0) };
}

pub(crate) fn finger(on: bool) {
    if FINGER.with(|f| f.replace(on)) != on {
        hurry(on || running());
    }
}

fn running() -> bool {
    (1..HURRY).contains(&RUN.with(Cell::get))
}

/// Frames a motion is hurried for: something that turns for minutes is not
/// worth the heat
const HURRY: u32 = 180;

/// The processor at its full step for the thread that draws, from the first
/// touch or frame: by itself it takes many frames to see that it is needed
/// (the touch boost of the phone kernels, for this one thread and no longer
/// than the motion). NOXEN_KMS_HURRY=0: never
fn hurry(on: bool) {
    thread_local! {
        static NOW: Cell<bool> = const { Cell::new(false) };
        static CAN: Cell<bool> = Cell::new(std::env::var("NOXEN_KMS_HURRY").map(|v| v != "0").unwrap_or(true));
    }
    if !CAN.with(Cell::get) || NOW.with(|n| n.replace(on)) == on {
        return;
    }
    if !clamp(if on { 1024 } else { 0 }) {
        CAN.with(|c| c.set(false));
    }
}

/// The least the scheduler takes this thread's load for
fn clamp(least: u32) -> bool {
    #[repr(C)]
    #[derive(Default)]
    struct Attr {
        size: u32,
        policy: u32,
        flags: u64,
        nice: i32,
        priority: u32,
        runtime: u64,
        deadline: u64,
        period: u64,
        util_min: u32,
        util_max: u32,
    }
    // policy and priority stay as they are, only the least load is given
    const FLAGS: u64 = 0x08 | 0x10 | 0x20;
    let a = Attr { size: std::mem::size_of::<Attr>() as u32, flags: FLAGS, util_min: least, ..Default::default() };
    // SAFETY: the kernel only reads `size` bytes of `a`; 0 is this thread
    unsafe { nix::libc::syscall(nix::libc::SYS_sched_setattr, 0, &a as *const Attr, 0) == 0 }
}

/// A frame was drawn; `animating`: a motion goes on after it
pub(crate) fn motion(animating: bool) {
    RUN.with(|r| r.set(if animating { r.get().saturating_add(1) } else { 0 }));
    hurry(FINGER.with(Cell::get) || running());
}

/// Frames are drawn before their time (NOXEN_KMS_AHEAD=0: never)
pub(crate) fn ahead() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        crate::display::gbm_queue() && std::env::var("NOXEN_KMS_AHEAD").map(|v| v != "0").unwrap_or(true)
    }) && !FINGER.with(Cell::get)
        && RUN.with(Cell::get) >= SETTLED
}

/// A frame is about to be drawn
pub(crate) fn begin() {
    use nix::time::{ClockId, clock_gettime};
    let Ok(now) = clock_gettime(ClockId::CLOCK_MONOTONIC) else { return };
    PACE.with(|c| {
        let mut p = c.get();
        p.begin(Duration::from(now), period(), ahead());
        c.set(p);
    });
}

/// A frame landed on the refresh at `at` (CLOCK_MONOTONIC)
pub(crate) fn flip(at: Duration) {
    PACE.with(|c| {
        let mut p = c.get();
        p.flip(at, period());
        c.set(p);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Duration = Duration::from_micros(16_667);

    /// frames that each take `n` refreshes, begun right after the one before
    fn run(p: &mut Pace, at: &mut Duration, n: u32, frames: u32) {
        for _ in 0..frames {
            p.begin(*at + Duration::from_millis(1), T, false);
            *at += T * n;
            p.flip(*at, T);
        }
    }

    #[test]
    fn quick_frames_stay_direct() {
        let (mut p, mut at) = (Pace::new(), Duration::from_secs(1));
        run(&mut p, &mut at, 1, 500);
        assert!(p.direct);
    }

    #[test]
    fn one_late_frame_alone_changes_nothing() {
        let (mut p, mut at) = (Pace::new(), Duration::from_secs(1));
        for _ in 0..20 {
            run(&mut p, &mut at, 1, 10);
            run(&mut p, &mut at, 5, 1);
            assert!(p.direct);
        }
    }

    #[test]
    fn a_heavy_motion_goes_through_the_queue_for_a_while() {
        let (mut p, mut at) = (Pace::new(), Duration::from_secs(1));
        run(&mut p, &mut at, 1, 5);
        run(&mut p, &mut at, 2, LATE);
        assert!(!p.direct);
        run(&mut p, &mut at, 1, FIRST * 2 - 1);
        assert!(!p.direct);
        run(&mut p, &mut at, 1, 1);
        assert!(p.direct);
        // again soon: longer, and never without end
        for _ in 0..12 {
            run(&mut p, &mut at, 2, LATE);
            assert!(!p.direct);
            run(&mut p, &mut at, 1, MOST);
            assert!(p.direct);
        }
        assert_eq!(p.need, MOST);
        // a long quick time forgets it
        run(&mut p, &mut at, 1, MOST + 8);
        assert_eq!(p.need, FIRST);
    }

    #[test]
    fn a_new_motion_starts_straight() {
        let (mut p, mut at) = (Pace::new(), Duration::from_secs(1));
        run(&mut p, &mut at, 2, 20);
        assert!(!p.direct);
        at += Duration::from_millis(400);
        p.flip(at, T);
        assert!(p.direct);
    }

    #[test]
    fn a_pause_or_a_touch_between_refreshes_is_not_late() {
        let (mut p, mut at) = (Pace::new(), Duration::from_secs(1));
        run(&mut p, &mut at, 1, 5);
        // begun 10 ms after a refresh, on the screen two refreshes after it
        p.begin(at + Duration::from_millis(10), T, false);
        at += T * 2;
        p.flip(at, T);
        // and one after a second of rest
        at += Duration::from_secs(1);
        p.begin(at, T, false);
        p.flip(at + T * 2, T);
        assert!(p.direct);
    }

    #[test]
    fn frames_drawn_ahead_are_not_late() {
        let (mut p, mut at) = (Pace::new(), Duration::from_secs(1));
        run(&mut p, &mut at, 1, 5);
        for _ in 0..50 {
            p.begin(at + Duration::from_millis(1), T, true);
            p.flip(at + T * 3, T);
            at += T;
        }
        assert!(p.direct);
    }

    #[test]
    fn a_finger_ends_the_drawing_ahead() {
        for _ in 0..SETTLED {
            motion(true);
        }
        assert!(ahead());
        finger(true);
        assert!(!ahead());
        finger(false);
        assert!(ahead());
        motion(false);
        assert!(!ahead());
    }
}
