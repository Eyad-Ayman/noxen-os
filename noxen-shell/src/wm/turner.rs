//! An app's picture turned for the screen, for a tablet on its side.
//!
//! The screen's hardware puts an app's picture over the interface by itself
//! (the backend's over.rs), but it can't turn one. With the tablet on its side
//! the interface therefore drew every app frame, itself around it: 10.5 to 15 ms
//! of the GPU for each, and a page scrolled at 37 to 49 frames a second instead
//! of 59 (26/12). Turning the app's picture alone takes 5.9 ms.
//!
//! Nothing is waited for here: the app's drawing, this and the screen follow
//! each other by the fences the kernel keeps with every buffer.

use crate::chip::{mine, Gl, E, QUAD};
use i_slint_backend_linuxkms as kms;
use std::cell::RefCell;
use std::os::fd::{AsFd, AsRawFd, OwnedFd};

const XR24: u32 = 0x3432_5258;
/// on the screen, on its way there, waiting to be, being drawn
const ROUND: usize = 4;
/// the app's buffers that come round again
const KEPT: usize = 6;

/// An app's buffer as it came
pub struct Source<'a> {
    pub fd: &'a OwnedFd,
    pub w: i32,
    pub h: i32,
    pub fourcc: u32,
    pub offset: u32,
    pub stride: u32,
    /// how its pixels lie: 0 is plain rows, the others are the graphics chip's own
    pub modifier: u64,
}

struct Target {
    fd: OwnedFd,
    stride: u32,
    offset: u32,
    img: E,
    tex: u32,
    fb: u32,
}

struct From {
    key: (u64, i32, i32, u32, u32, u32),
    img: E,
    tex: u32,
    used: u64,
}

struct Turner {
    g: Gl,
    dpy: E,
    ctx: E,
    turn: i32,
    to: Vec<Target>,
    size: (i32, i32),
    next: usize,
    from: Vec<From>,
    count: u64,
}

thread_local! {
    static TURNER: RefCell<Option<Turner>> = const { RefCell::new(None) };
    /// it did not work once: the interface draws the apps on their side
    static BAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The interface's own context comes back whatever happens
struct Back<'a>(&'a Gl, [E; 4]);
impl Drop for Back<'_> {
    fn drop(&mut self) {
        let [d, w, r, c] = self.1;
        unsafe { (self.0.current)(d, w, r, c) };
    }
}

impl Turner {
    fn new() -> Option<Turner> {
        let (dpy, share, conf, ver) = mine()?;
        let g = Gl::load()?;
        unsafe {
            let ctx = (g.create)(dpy, conf, share, [0x3098, ver, 0x3038].as_ptr());
            if ctx == 0 {
                return None;
            }
            let mut t = Turner { g, dpy, ctx, turn: -1, to: Vec::new(), size: (0, 0), next: 0, from: Vec::new(), count: 0 };
            t.turn = t.with(|t| t.program())??;
            Some(t)
        }
    }

    /// In this one's context, then back in the interface's
    fn with<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> Option<T> {
        let g = Gl::load()?;
        unsafe {
            let was = [self.dpy, (g.surface)(0x3059), (g.surface)(0x305A), (g.context)()];
            if (g.current)(self.dpy, 0, 0, self.ctx) == 0 {
                (g.current)(was[0], was[1], was[2], was[3]);
                return None;
            }
            let _back = Back(&g, was);
            Some(f(self))
        }
    }

    unsafe fn program(&mut self) -> Option<i32> {
        let g = &self.g;
        unsafe {
            let prog = (g.program)();
            for (kind, text) in [
                (0x8B31, "attribute vec2 p; varying highp vec2 t; uniform highp float r; void main(){ gl_Position=vec4(p,0.,1.); vec2 q=p*.5+.5; t=r>0.?vec2(q.y,1.-q.x):vec2(1.-q.y,q.x); }"),
                (0x8B30, "precision mediump float; varying highp vec2 t; uniform sampler2D s; void main(){ gl_FragColor=vec4(texture2D(s,t).rgb,1.); }"),
            ] {
                let s = (g.shader)(kind);
                (g.source)(s, 1, &text.as_ptr(), &(text.len() as i32));
                (g.compile)(s);
                (g.attach)(prog, s);
            }
            (g.place)(prog, 0, c"p".as_ptr() as *const u8);
            (g.link)(prog);
            let mut ok = 0;
            (g.program_is)(prog, 0x8B82, &mut ok);
            if ok == 0 {
                return None;
            }
            (g.use_)(prog);
            (g.enable)(0);
            (g.points)(0, 2, 0x1406, 0, 0, QUAD.as_ptr());
            Some((g.uniform)(prog, c"r".as_ptr() as *const u8))
        }
    }

    /// A buffer as a texture
    unsafe fn texture(&self, s: &Source) -> Option<(E, u32)> {
        let g = &self.g;
        let a = [
            0x3057, s.w, 0x3056, s.h, 0x3271, s.fourcc as i32,
            0x3272, s.fd.as_raw_fd(), 0x3273, s.offset as i32, 0x3274, s.stride as i32,
            0x3443, s.modifier as u32 as i32, 0x3444, (s.modifier >> 32) as i32, 0x3038,
        ];
        unsafe {
            let img = (g.image)(self.dpy, 0, 0x3270, 0, a.as_ptr());
            if img == 0 {
                return None;
            }
            let mut t = 0;
            (g.gen)(1, &mut t);
            (g.bind)(0x0DE1, t);
            // one pixel is one pixel: nothing to smooth
            for (k, v) in [(0x2801, 0x2600), (0x2800, 0x2600), (0x2802, 0x812F), (0x2803, 0x812F)] {
                (g.param)(0x0DE1, k, v);
            }
            (g.target)(0x0DE1, img);
            Some((img, t))
        }
    }

    unsafe fn targets(&mut self, w: i32, h: i32) -> Option<()> {
        if self.size == (w, h) && self.to.len() == ROUND {
            return Some(());
        }
        unsafe {
            self.let_go();
            for _ in 0..ROUND {
                let (fd, stride, offset) = kms::over_blank(w as u32, h as u32)?;
                let (img, tex) = self.texture(&Source { fd: &fd, w, h, fourcc: XR24, offset, stride, modifier: 0 })?;
                let mut fb = 0;
                (self.g.gen_fb)(1, &mut fb);
                (self.g.bind_fb)(0x8D40, fb);
                (self.g.fb_tex)(0x8D40, 0x8CE0, 0x0DE1, tex, 0);
                let ok = (self.g.fb_ok)(0x8D40) == 0x8CD5;
                self.to.push(Target { fd, stride, offset, img, tex, fb });
                if !ok {
                    return None;
                }
            }
        }
        self.size = (w, h);
        Some(())
    }

    unsafe fn let_go(&mut self) {
        let g = &self.g;
        unsafe {
            for t in self.to.drain(..) {
                (g.del_fb)(1, &t.fb);
                (g.del)(1, &t.tex);
                (g.unimage)(self.dpy, t.img);
            }
            for f in self.from.drain(..) {
                (g.del)(1, &f.tex);
                (g.unimage)(self.dpy, f.img);
            }
            (g.flush)();
        }
        self.size = (0, 0);
        self.next = 0;
    }

    unsafe fn source(&mut self, s: &Source) -> Option<u32> {
        let ino = nix_ino(s.fd)?;
        let key = (ino, s.w, s.h, s.fourcc, s.offset, s.stride);
        self.count += 1;
        if let Some(f) = self.from.iter_mut().find(|f| f.key == key) {
            f.used = self.count;
            return Some(f.tex);
        }
        if self.from.len() >= KEPT {
            let i = self.from.iter().enumerate().min_by_key(|(_, f)| f.used)?.0;
            let f = self.from.swap_remove(i);
            unsafe {
                (self.g.del)(1, &f.tex);
                (self.g.unimage)(self.dpy, f.img);
            }
        }
        let (img, tex) = unsafe { self.texture(s)? };
        self.from.push(From { key, img, tex, used: self.count });
        Some(tex)
    }

    unsafe fn paint(&mut self, s: &Source, deg: i32) -> Option<usize> {
        unsafe {
            self.targets(s.h, s.w)?;
            let tex = self.source(s)?;
            let i = self.next;
            self.next = (i + 1) % ROUND;
            let g = &self.g;
            (g.bind_fb)(0x8D40, self.to[i].fb);
            // what was in it is not read back
            (g.forget)(0x8D40, 1, [0x8CE0u32].as_ptr());
            (g.view)(0, 0, self.size.0, self.size.1);
            (g.set1)(self.turn, if deg == 90 { 1.0 } else { 0.0 });
            (g.bind)(0x0DE1, tex);
            (g.draw)(5, 0, 4);
            (g.flush)();
            Some(i)
        }
    }
}

/// The buffer itself, whatever its file number
fn nix_ino(fd: &OwnedFd) -> Option<u64> {
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    (unsafe { libc::fstat(fd.as_fd().as_raw_fd(), &mut st) } == 0).then_some(st.st_ino as u64)
}

/// The app's picture, turned by `deg` (90 or 270), for this place on the
/// screen. None: it can't, the interface has to draw it. On its thread only
pub fn turned(s: &Source, deg: i32, at: (i32, i32)) -> Option<kms::OverPicture> {
    if BAD.with(|b| b.get()) {
        return None;
    }
    let done = TURNER.with(|t| {
        let mut t = t.borrow_mut();
        if t.is_none() {
            *t = Turner::new();
        }
        let t = t.as_mut()?;
        let i = t.with(|t| unsafe { t.paint(s, deg) })??;
        let to = &t.to[i];
        Some(kms::OverPicture { fd: to.fd.try_clone().ok()?, w: t.size.0 as u32, h: t.size.1 as u32, fourcc: XR24, offset: to.offset, stride: to.stride, at })
    });
    if done.is_none() {
        eprintln!("over: the app's picture can't be turned, the interface draws it");
        BAD.with(|b| b.set(true));
        forget();
    }
    done
}

/// No app is on the screen by itself any more: its memory back (37 MB)
pub fn forget() {
    TURNER.with(|t| {
        if let Some(t) = t.borrow_mut().as_mut() {
            t.with(|t| unsafe { t.let_go() });
        }
    });
}
