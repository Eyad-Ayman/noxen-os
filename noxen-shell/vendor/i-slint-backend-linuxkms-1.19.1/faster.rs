// NOXEN OS: the screen a little faster than it was made for.
//
// The panel's link and its pixel clock are at their limit, but part of every
// line is a pause nobody sees: 120 pixels of 1360 on the SM-T585. A shorter
// pause is more refreshes a second with the same clocks. The mode is only
// asked for by the program that draws: a restart is always back at the
// panel's own.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

static WANTED: AtomicU32 = AtomicU32::new(0);
/// the pause the link needs between two lines, in pixels
const LEAST: u32 = 32;

/// Refreshes a second to try, 0: the panel's own. From the next frame on
pub fn set_faster_screen(hz: u32) {
    WANTED.store(hz, Relaxed);
}

pub(crate) fn wanted() -> u32 {
    WANTED.load(Relaxed)
}

/// struct drm_mode_modeinfo, as the kernel has it
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Raw {
    clock: u32,
    hdisplay: u16,
    hsync_start: u16,
    hsync_end: u16,
    htotal: u16,
    hskew: u16,
    vdisplay: u16,
    vsync_start: u16,
    vsync_end: u16,
    vtotal: u16,
    vscan: u16,
    vrefresh: u32,
    flags: u32,
    kind: u32,
    name: [u8; 32],
}

fn shorter(m: Raw, hz: u32) -> Option<Raw> {
    // a few percent of the panel's own rate, nothing else
    if hz <= m.vrefresh || hz * 10 > m.vrefresh * 11 || m.vtotal == 0 {
        return None;
    }
    let total = (m.clock as u64 * 1000 / (m.vtotal as u64 * hz as u64)) as u32;
    let cut = (m.htotal as u32).checked_sub(total)?;
    // whole bytes on each of the four lanes
    let pause = ((m.hsync_start as u32).checked_sub(m.hdisplay as u32)?.checked_sub(cut)?) & !3;
    if pause < LEAST {
        return None;
    }
    let cut = (m.hsync_start as u32 - m.hdisplay as u32 - pause) as u16;
    Some(Raw { hsync_start: m.hsync_start - cut, hsync_end: m.hsync_end - cut, htotal: m.htotal - cut, vrefresh: hz, ..m })
}

/// The panel's mode with a shorter pause; None: it has none to spare
#[cfg(feature = "drm")]
pub(crate) fn mode(own: drm::control::Mode, hz: u32) -> Option<drm::control::Mode> {
    // SAFETY: Mode is a transparent wrapper of this very structure, plain
    // numbers all of it (transmute refuses another size)
    let raw: Raw = unsafe { std::mem::transmute(own) };
    shorter(raw, hz).map(|r| unsafe { std::mem::transmute(r) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAB: Raw = Raw { clock: 159610, hdisplay: 1200, hsync_start: 1320, hsync_end: 1328, htotal: 1360, hskew: 0, vdisplay: 1920, vsync_start: 1936, vsync_end: 1940, vtotal: 1956, vscan: 0, vrefresh: 60, flags: 0, kind: 0x48, name: [0; 32] };

    #[test]
    fn a_shorter_pause_and_nothing_else() {
        let f = shorter(TAB, 64).unwrap();
        assert_eq!((f.hsync_start, f.hsync_end, f.htotal), (1232, 1240, 1272));
        assert_eq!((f.clock, f.vtotal, f.hdisplay, f.vrefresh), (159610, 1956, 1200, 64));
        assert_eq!(159_610_000 / (1272 * 1956), 64);
    }

    #[test]
    fn no_more_than_the_link_carries() {
        assert_eq!(shorter(TAB, 65), None, "no pause left");
        assert_eq!(shorter(TAB, 120), None);
        assert_eq!(shorter(TAB, 60), None, "its own already");
    }
}
