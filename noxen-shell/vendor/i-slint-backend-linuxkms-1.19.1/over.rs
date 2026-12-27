// NOXEN OS: an app's picture straight on the screen.
//
// The screen's own hardware lays up to three pictures over each other. The
// interface needs one; the page of the browser or an Android app that covers
// its place, with nothing drawn over it, goes on the second one as it comes
// from the app. The graphics chip then draws the page alone, not the page and
// the whole interface around it again for every frame (13.6 + 12.3 ms of the
// 16.7 there are on the SM-T585: 39 frames a second at best, 26/12).
//
// All flips go through one place, one after the other: the kernel refuses a
// second one while the first is on its way.

use std::cell::{Cell, RefCell};
use std::os::fd::{AsFd, OwnedFd};
use std::sync::{Arc, Weak};

use drm::Device as _;
use drm::control::atomic::AtomicModeReq;
use drm::control::property::{Handle as Prop, Value};
use drm::control::{AtomicCommitFlags, Device as _, framebuffer, plane};

use crate::display::gbmdisplay::GbmDisplay;
use crate::drmoutput::SharedFd;

/// A linear buffer of an app, where it goes on the screen in its pixels
pub struct Picture {
    pub fd: OwnedFd,
    pub w: u32,
    pub h: u32,
    pub fourcc: u32,
    pub offset: u32,
    pub stride: u32,
    pub at: (i32, i32),
}

/// told once the picture is on its way: the app may draw the next one
pub type Sent = Box<dyn FnOnce() + Send>;

#[derive(Clone, Copy)]
pub(crate) struct Planes {
    primary: plane::Handle,
    primary_fb: Prop,
    over: plane::Handle,
    /// FB_ID, CRTC_ID, CRTC_X, _Y, _W, _H, SRC_X, _Y, _W, _H
    p: [Prop; 10],
    crtc: u32,
}

/// One flip to send: everything in it is a number, it goes to any thread
#[derive(Clone, Copy)]
pub(crate) enum Flip {
    /// the interface's own picture; `off`: and nothing over it any more
    Page { fb: framebuffer::Handle, off: Option<Planes> },
    Over { fb: framebuffer::Handle, planes: Planes, at: (i32, i32), size: (u32, u32) },
}

impl Flip {
    pub(crate) fn send(&self, dev: &impl drm::control::Device, crtc: drm::control::crtc::Handle) -> std::io::Result<()> {
        let mut req = AtomicModeReq::new();
        match *self {
            Flip::Page { fb, off: None } => return dev.page_flip(crtc, fb, drm::control::PageFlipFlags::EVENT, None),
            Flip::Page { fb, off: Some(p) } => {
                req.add_property(p.primary, p.primary_fb, Value::Unknown(u32::from(fb) as u64));
                req.add_property(p.over, p.p[0], Value::Unknown(0));
                req.add_property(p.over, p.p[1], Value::Unknown(0));
            }
            Flip::Over { fb, planes: p, at, size } => {
                let (w, h) = (size.0 as u64, size.1 as u64);
                let v = [u32::from(fb) as u64, p.crtc as u64, at.0 as i64 as u64, at.1 as i64 as u64, w, h, 0, 0, w << 16, h << 16];
                for (prop, v) in p.p.into_iter().zip(v) {
                    req.add_property(p.over, prop, Value::Unknown(v));
                }
            }
        }
        // the kernel waits for the app's drawing by itself (the buffer's fence)
        dev.atomic_commit(AtomicCommitFlags::NONBLOCK | AtomicCommitFlags::PAGE_FLIP_EVENT, req)
    }
}

/// The free picture of the screen's hardware, if there is one
pub(crate) fn planes(dev: &SharedFd, crtc: drm::control::crtc::Handle) -> Option<Planes> {
    dev.set_client_capability(drm::ClientCapability::UniversalPlanes, true).ok()?;
    dev.set_client_capability(drm::ClientCapability::Atomic, true).ok()?;
    let res = dev.resource_handles().ok()?;
    let (mut primary, mut over) = (None, None);
    for h in dev.plane_handles().ok()? {
        let Ok(info) = dev.get_plane(h) else { continue };
        if !res.filter_crtcs(info.possible_crtcs()).contains(&crtc) {
            continue;
        }
        let Some(props) = dev.get_properties(h).ok().and_then(|v| v.as_hashmap(dev).ok().map(|m| (v, m))) else { continue };
        let find = |n: &str| props.1.get(n).map(|i| i.handle());
        let kind = find("type").and_then(|t| props.0.iter().find(|(p, _)| **p == t).map(|(_, v)| *v));
        if kind == Some(drm::control::PlaneType::Primary as u32 as u64) && (primary.is_none() || info.crtc() == Some(crtc)) {
            // (before the interface's first frame is on the screen no picture is
            // tied to it yet: asked then, the answer was "none" for good, 26/12)
            primary = find("FB_ID").map(|f| (h, f)).or(primary);
        } else if kind == Some(drm::control::PlaneType::Overlay as u32 as u64) && over.is_none() {
            let names = ["FB_ID", "CRTC_ID", "CRTC_X", "CRTC_Y", "CRTC_W", "CRTC_H", "SRC_X", "SRC_Y", "SRC_W", "SRC_H"];
            let v: Vec<_> = names.iter().filter_map(|n| find(n)).collect();
            over = <[Prop; 10]>::try_from(v).ok().map(|p| (h, p));
        }
    }
    let ((primary, primary_fb), (over, p)) = (primary?, over?);
    Some(Planes { primary, primary_fb, over, p, crtc: crtc.into() })
}

struct Kept {
    /// the buffer itself, whatever its file number
    ino: u64,
    shape: (u32, u32, u32, u32, u32),
    fb: framebuffer::Handle,
    buf: drm::buffer::Handle,
    used: u64,
}

struct Layout<'a>(&'a Picture, drm::buffer::Handle, drm::buffer::DrmFourcc);
impl drm::buffer::PlanarBuffer for Layout<'_> {
    fn size(&self) -> (u32, u32) {
        (self.0.w, self.0.h)
    }
    fn format(&self) -> drm::buffer::DrmFourcc {
        self.2
    }
    fn modifier(&self) -> Option<drm::buffer::DrmModifier> {
        None
    }
    fn pitches(&self) -> [u32; 4] {
        [self.0.stride, 0, 0, 0]
    }
    fn handles(&self) -> [Option<drm::buffer::Handle>; 4] {
        [Some(self.1), None, None, None]
    }
    fn offsets(&self) -> [u32; 4] {
        [self.0.offset, 0, 0, 0]
    }
}

/// The app's buffers as the screen knows them: a few that come round again
#[derive(Default)]
pub(crate) struct Buffers {
    kept: RefCell<Vec<Kept>>,
    turn: Cell<u64>,
}

impl Buffers {
    pub(crate) fn get(&self, dev: &SharedFd, p: &Picture) -> Option<framebuffer::Handle> {
        let ino = nix::sys::stat::fstat(p.fd.as_fd()).ok()?.st_ino as u64;
        let shape = (p.w, p.h, p.fourcc, p.offset, p.stride);
        let turn = self.turn.get() + 1;
        self.turn.set(turn);
        let mut kept = self.kept.borrow_mut();
        if let Some(k) = kept.iter_mut().find(|k| k.ino == ino && k.shape == shape) {
            k.used = turn;
            return Some(k.fb);
        }
        // the last ones shown may still be on the screen: never those
        while kept.len() >= 6 {
            let i = kept.iter().enumerate().min_by_key(|(_, k)| k.used)?.0;
            let k = kept.swap_remove(i);
            free(dev, &k, &kept);
        }
        let format = drm::buffer::DrmFourcc::try_from(p.fourcc).ok()?;
        let buf = dev.prime_fd_to_buffer(p.fd.as_fd()).ok()?;
        match dev.add_planar_framebuffer(&Layout(p, buf, format), drm::control::FbCmd2Flags::empty()) {
            Ok(fb) => {
                kept.push(Kept { ino, shape, fb, buf, used: turn });
                Some(fb)
            }
            Err(e) => {
                eprintln!("over: the screen does not take this picture: {e}");
                if !kept.iter().any(|k| k.buf == buf) {
                    let _ = dev.close_buffer(buf);
                }
                None
            }
        }
    }

    pub(crate) fn clear(&self, dev: &SharedFd) {
        let mut kept = self.kept.borrow_mut();
        while let Some(k) = kept.pop() {
            free(dev, &k, &kept);
        }
    }
}

fn free(dev: &SharedFd, k: &Kept, others: &[Kept]) {
    let _ = dev.destroy_framebuffer(k.fb);
    // one buffer has one number here, however often it was asked for
    if !others.iter().any(|o| o.buf == k.buf) {
        let _ = dev.close_buffer(k.buf);
    }
}

thread_local! {
    static DISPLAY: RefCell<Weak<GbmDisplay>> = const { RefCell::new(Weak::new()) };
}

pub(crate) fn is(d: &Arc<GbmDisplay>) {
    DISPLAY.with(|x| *x.borrow_mut() = Arc::downgrade(d));
}

fn with<T>(f: impl FnOnce(&GbmDisplay) -> T) -> Option<T> {
    DISPLAY.with(|d| d.borrow().upgrade()).map(|d| f(&d))
}

/// Whether the screen can show an app's picture by itself
/// (NOXEN_OVER=0: never)
pub fn over_ready() -> bool {
    with(|d| d.over_ready()).unwrap_or(false)
}

/// The picture on the screen, over the interface. How many before it are
/// still needed; None: it can't, the interface has to draw it
pub fn over_show(p: &Picture, sent: Sent) -> Option<usize> {
    with(|d| d.over_show(p, sent)).flatten()
}

/// Memory the screen can show and the graphics chip can draw into, in plain
/// rows: the buffer, its bytes a row and where it begins
pub fn over_blank(w: u32, h: u32) -> Option<(OwnedFd, u32, u32)> {
    with(|d| d.over_blank(w, h)).flatten()
}

/// Gone with the next frame of the interface, in the same instant
pub fn over_off() {
    with(|d| d.drm_output.over_off(true));
}

/// Some time after it is gone: the app's buffers are its own again
pub fn over_forget() {
    with(|d| d.over_forget());
}
