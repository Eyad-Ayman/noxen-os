// NOXEN OS: which frames came late, and why. Always on: three clock readings
// and one getrusage a frame. The shell shows the list in Settings and uses it
// to compare two versions with the same motions (the smoothness test).

use std::cell::{Cell, RefCell};
use std::time::Instant;

/// A frame that took longer than this is kept
const LATE_MS: f32 = 20.0;
const KEPT: usize = 60;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Why {
    /// parts of the shell or of a picture came back from the storage or zram
    Memory,
    /// the items took long to walk and to draw
    Drawing,
    /// the screen or the graphics were still busy with the frame before
    Graphics,
}

#[derive(Clone, Copy, Debug)]
pub struct Late {
    pub ms: f32,
    pub why: Why,
    pub at: std::time::SystemTime,
}

#[derive(Default)]
struct Frame {
    start: Option<Instant>,
    drawn: Option<Instant>,
    faults: i64,
}

thread_local! {
    static NOW: RefCell<Frame> = RefCell::new(Frame::default());
    static LIST: RefCell<std::collections::VecDeque<Late>> = const { RefCell::new(std::collections::VecDeque::new()) };
    static COUNT: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
}

fn faults() -> i64 {
    use nix::sys::resource::{getrusage, UsageWho};
    getrusage(UsageWho::RUSAGE_THREAD).map(|u| u.major_page_faults() as i64).unwrap_or(0)
}

pub(crate) fn begin() {
    NOW.with(|n| *n.borrow_mut() = Frame { start: Some(Instant::now()), faults: faults(), ..Default::default() });
}

pub(crate) fn drawn() {
    NOW.with(|n| n.borrow_mut().drawn = Some(Instant::now()));
}

fn judge(all: f32, draw: f32, faults: i64) -> Why {
    if faults > 0 && draw * 2.0 > all {
        Why::Memory
    } else if draw * 2.0 > all {
        Why::Drawing
    } else {
        Why::Graphics
    }
}

pub(crate) fn done() {
    let f = NOW.with(|n| std::mem::take(&mut *n.borrow_mut()));
    let Some(start) = f.start else { return };
    let ms = |a: Instant, b: Instant| b.saturating_duration_since(a).as_secs_f32() * 1000.0;
    let all = ms(start, Instant::now());
    let late = all > LATE_MS;
    COUNT.with(|c| c.set((c.get().0.wrapping_add(1), c.get().1.wrapping_add(late as u32))));
    if !late {
        return;
    }
    let draw = f.drawn.map(|d| ms(start, d)).unwrap_or(all);
    let why = judge(all, draw, faults() - f.faults);
    LIST.with(|l| {
        let mut l = l.borrow_mut();
        if l.len() == KEPT {
            l.pop_front();
        }
        l.push_back(Late { ms: all, why, at: std::time::SystemTime::now() });
    });
}

/// The late frames not taken yet, the oldest first
pub fn take_late() -> Vec<Late> {
    LIST.with(|l| l.borrow_mut().drain(..).collect())
}

/// Frames drawn since the start, and how many of them were late
pub fn frames_and_late() -> (u32, u32) {
    COUNT.with(|c| c.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reason() {
        assert_eq!(judge(30.0, 25.0, 0), Why::Drawing);
        assert_eq!(judge(30.0, 25.0, 3), Why::Memory);
        assert_eq!(judge(30.0, 5.0, 3), Why::Graphics);
    }
}
