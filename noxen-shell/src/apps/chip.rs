//! Another device's screen, decoded by the video chip (s5p-mfc) and turned into
//! an ordinary texture by the GPU, with no copy on the processor: the chip
//! does 1080p at 134 pictures a second, a processor core 40 (measured 26/12).
//! One picture in, one out: 8 ms. GStreamer's v4l2h264dec holds some back and
//! copies out of memory that is slow to read, so the chip is asked directly.

use std::ffi::{c_void, CStr};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const NODE: &str = "/dev/video0";
/// It stood still once: not asked again until the next start
static BAD: AtomicBool = AtomicBool::new(false);

pub fn there() -> bool {
    !BAD.load(Ordering::Relaxed)
        && std::env::var("NOXEN_CHIP").map_or(true, |v| v != "0")
        && std::env::var("NOXEN_RENDERER").is_ok_and(|r| r == "gpu")
        && std::fs::read_to_string("/sys/class/video4linux/video0/name").is_ok_and(|n| n.trim() == "s5p-mfc-dec")
}

// ---- the chip, in V4L2's own words ----

const IN: u32 = 10;
const OUT: u32 = 9;
const S_FMT: u64 = 0xC0D0_5605;
const G_FMT: u64 = 0xC0D0_5604;
const REQBUFS: u64 = 0xC014_5608;
const QUERYBUF: u64 = 0xC058_5609;
const QBUF: u64 = 0xC058_560F;
const DQBUF: u64 = 0xC058_5611;
const EXPBUF: u64 = 0xC040_5610;
const STREAMON: u64 = 0x4004_5612;
const G_CTRL: u64 = 0xC008_561B;
const S_CTRL: u64 = 0xC008_561C;

#[repr(C, align(8))]
struct Raw<const N: usize>([u8; N]);

impl<const N: usize> Raw<N> {
    fn new() -> Self {
        Raw([0; N])
    }
    fn put(&mut self, at: usize, v: u32) {
        self.0[at..at + 4].copy_from_slice(&v.to_ne_bytes());
    }
    fn put64(&mut self, at: usize, v: u64) {
        self.0[at..at + 8].copy_from_slice(&v.to_ne_bytes());
    }
    fn get(&self, at: usize) -> u32 {
        u32::from_ne_bytes(self.0[at..at + 4].try_into().unwrap())
    }
    fn get64(&self, at: usize) -> u64 {
        u64::from_ne_bytes(self.0[at..at + 8].try_into().unwrap())
    }
    fn ask(&mut self, fd: RawFd, what: u64) -> std::io::Result<()> {
        let r = unsafe { libc::ioctl(fd, what as _, self.0.as_mut_ptr()) };
        if r < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
    }
}

/// v4l2_buffer with its planes (one is used)
struct Buf {
    b: Raw<88>,
    p: Box<Raw<512>>,
}

impl Buf {
    fn new(kind: u32, i: u32) -> Buf {
        let mut x = Buf { b: Raw::new(), p: Box::new(Raw::new()) };
        x.b.put(0, i);
        x.b.put(4, kind);
        x.b.put(60, 1); // mapped memory
        x.b.put64(64, x.p.0.as_mut_ptr() as u64);
        x.b.put(72, 1);
        x
    }
}

struct Map(*mut u8, usize);
impl Drop for Map {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.0 as *mut _, self.1) };
    }
}

struct Chip {
    // the maps go before the file they are of
    maps: Vec<Map>,
    free: Vec<u32>,
    fd: OwnedFd,
}

/// What comes out: one memory, brightness first, colours after it
struct Shape {
    w: u32,
    /// lines in memory, more than the picture has
    lines: u32,
    stride: u32,
    count: u32,
}

impl Chip {
    fn open(w: u32, h: u32) -> std::io::Result<Chip> {
        let fd = unsafe { libc::open(c"/dev/video0".as_ptr(), libc::O_RDWR | libc::O_NONBLOCK | libc::O_CLOEXEC) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let mut f = Raw::<208>::new();
        f.put(0, IN);
        f.put(8, w);
        f.put(12, h);
        f.put(16, u32::from_le_bytes(*b"H264"));
        f.put(20, 1);
        f.put(28, 2 << 20);
        f.0[188] = 1;
        f.ask(fd.as_raw_fd(), S_FMT)?;
        // by itself it gives another layout, two memories for a picture
        let mut f = Raw::<208>::new();
        f.put(0, OUT);
        f.put(8, w);
        f.put(12, h);
        f.put(16, u32::from_le_bytes(*b"NV12"));
        f.put(20, 1);
        f.0[188] = 1;
        f.ask(fd.as_raw_fd(), S_FMT)?;
        let mut r = Raw::<20>::new();
        r.put(0, 6);
        r.put(4, IN);
        r.put(8, 1);
        r.ask(fd.as_raw_fd(), REQBUFS)?;
        let mut c = Chip { maps: Vec::new(), free: Vec::new(), fd };
        for i in 0..r.get(0) {
            let mut b = Buf::new(IN, i);
            b.b.ask(c.fd.as_raw_fd(), QUERYBUF)?;
            let n = b.p.get(4) as usize;
            let m = unsafe { libc::mmap(std::ptr::null_mut(), n, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, c.fd.as_raw_fd(), b.p.get(8) as _) };
            if m == libc::MAP_FAILED {
                return Err(std::io::Error::last_os_error());
            }
            c.maps.push(Map(m as *mut u8, n));
            c.free.push(i);
        }
        // each picture as soon as it is done: a screen is sent in order
        for (id, v) in [(0x99_1101, 1), (0x99_1100, 0)] {
            let mut x = Raw::<8>::new();
            x.put(0, id);
            x.put(4, v);
            x.ask(c.fd.as_raw_fd(), S_CTRL)?;
        }
        Ok(c)
    }

    fn on(&self, kind: u32) -> std::io::Result<()> {
        let mut x = Raw::<8>::new();
        x.put(0, kind);
        x.ask(self.fd.as_raw_fd(), STREAMON)
    }

    /// One whole picture goes in. false: no room
    fn feed(&mut self, au: &[u8], t: u64) -> std::io::Result<bool> {
        let Some(i) = self.free.pop() else { return Ok(false) };
        let m = &self.maps[i as usize];
        if au.len() > m.1 {
            self.free.push(i);
            return Ok(false);
        }
        unsafe { std::ptr::copy_nonoverlapping(au.as_ptr(), m.0, au.len()) };
        let mut b = Buf::new(IN, i);
        b.p.put(0, au.len() as u32);
        b.b.put64(24, t / 1_000_000);
        b.b.put64(32, t % 1_000_000);
        b.b.ask(self.fd.as_raw_fd(), QBUF).map(|_| true)
    }

    fn shape(&self) -> std::io::Result<Shape> {
        // known once the first picture's head was read
        let t0 = Instant::now();
        let mut f = Raw::<208>::new();
        loop {
            f.put(0, OUT);
            match f.ask(self.fd.as_raw_fd(), G_FMT) {
                Ok(()) => break,
                Err(e) if t0.elapsed().as_millis() > 1500 => return Err(e),
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        if f.get(16) != u32::from_le_bytes(*b"NV12") || f.0[188] != 1 {
            return Err(std::io::Error::other("another layout"));
        }
        let mut need = Raw::<8>::new();
        need.put(0, 0x98_0927);
        need.ask(self.fd.as_raw_fd(), G_CTRL)?;
        let mut r = Raw::<20>::new();
        r.put(0, need.get(4) + 4);
        r.put(4, OUT);
        r.put(8, 1);
        r.ask(self.fd.as_raw_fd(), REQBUFS)?;
        Ok(Shape { w: f.get(8), lines: f.get(12), stride: f.get(32), count: r.get(0) })
    }

    fn share(&self, i: u32) -> std::io::Result<OwnedFd> {
        let mut x = Raw::<64>::new();
        x.put(0, OUT);
        x.put(4, i);
        x.put(12, libc::O_CLOEXEC as u32);
        x.ask(self.fd.as_raw_fd(), EXPBUF)?;
        Ok(unsafe { OwnedFd::from_raw_fd(x.get(16) as i32) })
    }

    fn give(&self, i: u32) -> std::io::Result<()> {
        Buf::new(OUT, i).b.ask(self.fd.as_raw_fd(), QBUF)
    }

    /// A picture that is done: (which, when it went in)
    fn take(&mut self) -> Option<(u32, u64)> {
        loop {
            let mut b = Buf::new(IN, 0);
            if b.b.ask(self.fd.as_raw_fd(), DQBUF).is_err() {
                break;
            }
            self.free.push(b.b.get(0));
        }
        loop {
            let mut b = Buf::new(OUT, 0);
            b.b.ask(self.fd.as_raw_fd(), DQBUF).ok()?;
            let i = b.b.get(0);
            if b.p.get(0) == 0 {
                // nothing in it
                let _ = self.give(i);
                continue;
            }
            return Some((i, b.b.get64(24) * 1_000_000 + b.b.get64(32)));
        }
    }
}

// ---- the GPU, beside the interface's own context ----

pub(crate) type E = usize;

macro_rules! gl {
    ($($n:ident: $s:literal ($($a:ty),*) $(-> $r:ty)?;)*) => {
        #[allow(non_snake_case)]
        pub(crate) struct Gl { $(pub(crate) $n: unsafe extern "C" fn($($a),*) $(-> $r)?,)* }
        impl Gl {
            pub(crate) fn load() -> Option<Gl> {
                Some(Gl { $($n: unsafe { std::mem::transmute::<usize, unsafe extern "C" fn($($a),*) $(-> $r)?>(sym($s)?) },)* })
            }
        }
    };
}

fn sym(n: &CStr) -> Option<usize> {
    unsafe {
        for lib in [c"libEGL.so.1", c"libGLESv2.so.2"] {
            let h = libc::dlopen(lib.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
            if h.is_null() {
                return None;
            }
            let p = libc::dlsym(h, n.as_ptr()) as usize;
            if p != 0 {
                return Some(p);
            }
        }
        let gpa = libc::dlsym(libc::dlopen(c"libEGL.so.1".as_ptr(), libc::RTLD_NOW), c"eglGetProcAddress".as_ptr());
        if gpa.is_null() {
            return None;
        }
        let gpa: unsafe extern "C" fn(*const std::ffi::c_char) -> usize = std::mem::transmute(gpa);
        Some(gpa(n.as_ptr())).filter(|p| *p != 0)
    }
}

gl! {
    display: c"eglGetCurrentDisplay" () -> E;
    context: c"eglGetCurrentContext" () -> E;
    surface: c"eglGetCurrentSurface" (i32) -> E;
    query: c"eglQueryContext" (E, E, i32, *mut i32) -> u32;
    choose: c"eglChooseConfig" (E, *const i32, *mut E, i32, *mut i32) -> u32;
    bind_api: c"eglBindAPI" (u32) -> u32;
    create: c"eglCreateContext" (E, E, E, *const i32) -> E;
    destroy: c"eglDestroyContext" (E, E) -> u32;
    current: c"eglMakeCurrent" (E, E, E, E) -> u32;
    image: c"eglCreateImageKHR" (E, E, u32, usize, *const i32) -> E;
    unimage: c"eglDestroyImageKHR" (E, E) -> u32;
    target: c"glEGLImageTargetTexture2DOES" (u32, E);
    gen: c"glGenTextures" (i32, *mut u32);
    del: c"glDeleteTextures" (i32, *const u32);
    bind: c"glBindTexture" (u32, u32);
    param: c"glTexParameteri" (u32, u32, i32);
    storage: c"glTexImage2D" (u32, i32, i32, i32, i32, i32, u32, u32, *const c_void);
    gen_fb: c"glGenFramebuffers" (i32, *mut u32);
    del_fb: c"glDeleteFramebuffers" (i32, *const u32);
    bind_fb: c"glBindFramebuffer" (u32, u32);
    fb_tex: c"glFramebufferTexture2D" (u32, u32, u32, u32, i32);
    fb_ok: c"glCheckFramebufferStatus" (u32) -> u32;
    shader: c"glCreateShader" (u32) -> u32;
    source: c"glShaderSource" (u32, i32, *const *const u8, *const i32);
    compile: c"glCompileShader" (u32);
    program: c"glCreateProgram" () -> u32;
    attach: c"glAttachShader" (u32, u32);
    place: c"glBindAttribLocation" (u32, u32, *const u8);
    link: c"glLinkProgram" (u32);
    program_is: c"glGetProgramiv" (u32, u32, *mut i32);
    use_: c"glUseProgram" (u32);
    uniform: c"glGetUniformLocation" (u32, *const u8) -> i32;
    set1: c"glUniform1f" (i32, f32);
    view: c"glViewport" (i32, i32, i32, i32);
    enable: c"glEnableVertexAttribArray" (u32);
    points: c"glVertexAttribPointer" (u32, i32, u32, u8, i32, *const f32);
    draw: c"glDrawArrays" (u32, i32, i32);
    finish: c"glFinish" ();
    flush: c"glFlush" ();
    forget: c"glInvalidateFramebuffer" (u32, i32, *const u32);
}

/// The interface's display and context, asked on its own thread
pub(crate) fn mine() -> Option<(E, E, E, i32)> {
    let g = Gl::load()?;
    unsafe {
        let (d, c) = ((g.display)(), (g.context)());
        if d == 0 || c == 0 {
            return None;
        }
        let (mut id, mut ver, mut n, mut conf) = (0, 2, 0, 0usize);
        (g.query)(d, c, 0x3028, &mut id);
        (g.query)(d, c, 0x3098, &mut ver);
        ((g.choose)(d, [0x3028, id, 0x3038].as_ptr(), &mut conf, 1, &mut n) != 0 && n == 1).then_some((d, c, conf, ver))
    }
}

/// How many textures go round: shown, waiting to be, being drawn, one to spare
const ROUND: usize = 4;
pub(crate) static QUAD: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];

struct Paint {
    g: Gl,
    dpy: E,
    ctx: E,
    /// the chip's memories: picture and texture of each
    from: Vec<(E, u32)>,
    to: [u32; ROUND],
    fb: [u32; ROUND],
    crop: i32,
    size: (u32, u32),
    next: usize,
}

impl Paint {
    fn new((dpy, share, conf, ver): (E, E, E, i32)) -> Option<Paint> {
        let g = Gl::load()?;
        unsafe {
            (g.bind_api)(0x30A0);
            let ctx = (g.create)(dpy, conf, share, [0x3098, ver, 0x3038].as_ptr());
            if ctx == 0 {
                return None;
            }
            let mut p = Paint { g, dpy, ctx, from: Vec::new(), to: [0; ROUND], fb: [0; ROUND], crop: 0, size: (0, 0), next: 0 };
            if (p.g.current)(dpy, 0, 0, ctx) == 0 {
                return None;
            }
            let g = &p.g;
            let prog = (g.program)();
            for (kind, text) in [
                (0x8B31, "attribute vec2 p; varying highp vec2 t; uniform highp float c; void main(){ gl_Position=vec4(p,0.,1.); t=vec2(p.x*.5+.5,(p.y*.5+.5)*c); }"),
                (0x8B30, "#extension GL_OES_EGL_image_external : require\nprecision mediump float; varying highp vec2 t; uniform samplerExternalOES s; void main(){ gl_FragColor=vec4(texture2D(s,t).rgb,1.); }"),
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
            p.crop = (g.uniform)(prog, c"c".as_ptr() as *const u8);
            (g.enable)(0);
            (g.points)(0, 2, 0x1406, 0, 0, QUAD.as_ptr());
            Some(p)
        }
    }

    /// The chip's memories, and as many textures as go round. `h`: lines of the
    /// picture itself
    fn sizes(&mut self, chip: &Chip, s: &Shape, w: u32, h: u32) -> Option<()> {
        let g = &self.g;
        unsafe {
            for i in 0..s.count {
                let fd = chip.share(i).ok()?;
                let a = [
                    0x3057, s.w as i32, 0x3056, s.lines as i32, 0x3271, i32::from_le_bytes(*b"NV12"),
                    0x3272, fd.as_raw_fd(), 0x3273, 0, 0x3274, s.stride as i32,
                    0x3275, fd.as_raw_fd(), 0x3276, (s.stride * s.lines) as i32, 0x3277, s.stride as i32,
                    // a screen's colours: BT.709, 16 to 235
                    0x327B, 0x3280, 0x327C, 0x3283, 0x3038,
                ];
                let img = (g.image)(self.dpy, 0, 0x3270, 0, a.as_ptr());
                if img == 0 {
                    return None;
                }
                let mut t = 0;
                (g.gen)(1, &mut t);
                (g.bind)(0x8D65, t);
                for (k, v) in [(0x2801, 0x2601), (0x2800, 0x2601), (0x2802, 0x812F), (0x2803, 0x812F)] {
                    (g.param)(0x8D65, k, v);
                }
                (g.target)(0x8D65, img);
                self.from.push((img, t));
            }
            (g.gen)(ROUND as i32, self.to.as_mut_ptr());
            (g.gen_fb)(ROUND as i32, self.fb.as_mut_ptr());
            for i in 0..ROUND {
                (g.bind)(0x0DE1, self.to[i]);
                for (k, v) in [(0x2801, 0x2601), (0x2800, 0x2601), (0x2802, 0x812F), (0x2803, 0x812F)] {
                    (g.param)(0x0DE1, k, v);
                }
                (g.storage)(0x0DE1, 0, 0x1908, w as i32, h as i32, 0, 0x1908, 0x1401, std::ptr::null());
                (g.bind_fb)(0x8D40, self.fb[i]);
                (g.fb_tex)(0x8D40, 0x8CE0, 0x0DE1, self.to[i], 0);
                if (g.fb_ok)(0x8D40) != 0x8CD5 {
                    return None;
                }
            }
            (g.view)(0, 0, w as i32, h as i32);
            (g.set1)(self.crop, h as f32 / s.lines as f32);
        }
        self.size = (w, h);
        Some(())
    }

    fn paint(&mut self, i: u32) -> u32 {
        let g = &self.g;
        unsafe {
            (g.bind_fb)(0x8D40, self.fb[self.next]);
            (g.bind)(0x8D65, self.from[i as usize].1);
            (g.draw)(5, 0, 4);
            // done before the chip writes there again and the interface reads
            (g.finish)();
        }
        self.to[self.next]
    }
}

impl Drop for Paint {
    fn drop(&mut self) {
        let g = &self.g;
        unsafe {
            for (img, t) in &self.from {
                (g.del)(1, t);
                (g.unimage)(self.dpy, *img);
            }
            (g.del_fb)(ROUND as i32, self.fb.as_ptr());
            (g.del)(ROUND as i32, self.to.as_ptr());
            (g.finish)();
            (g.current)(self.dpy, 0, 0, 0);
            (g.destroy)(self.dpy, self.ctx);
        }
    }
}

// ---- together ----

/// The bytes of the first NAL unit of this kind
fn nal(au: &[u8], kind: u8) -> Option<&[u8]> {
    let starts = |from: usize| au[from..].windows(3).position(|w| w == [0, 0, 1]).map(|p| from + p + 3);
    let mut at = starts(0)?;
    loop {
        let next = starts(at);
        if au.get(at)? & 31 == kind {
            let end = next.map_or(au.len(), |n| n - 3);
            return Some(&au[at..end]);
        }
        at = next?;
    }
}

/// Width and height, from the sequence parameters
pub fn size(sps: &[u8]) -> Option<(u32, u32)> {
    // without the bytes put in against false start codes
    let mut d = Vec::with_capacity(sps.len());
    for (i, b) in sps.iter().enumerate() {
        if !(*b == 3 && i >= 2 && sps[i - 1] == 0 && sps[i - 2] == 0) {
            d.push(*b);
        }
    }
    let mut at = 32; // type, profile, limits, level
    let mut bit = || {
        let v = d.get(at / 8).map(|b| b >> (7 - at % 8) & 1)? as u32;
        at += 1;
        Some(v)
    };
    let ue = |bit: &mut dyn FnMut() -> Option<u32>| {
        let mut n = 0;
        while bit()? == 0 {
            n += 1;
            if n > 31 {
                return None;
            }
        }
        let mut v = 1u64;
        for _ in 0..n {
            v = v << 1 | bit()? as u64;
        }
        Some((v - 1) as u32)
    };
    ue(&mut bit)?;
    let mut chroma = 1;
    if matches!(d.get(1)?, 100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128) {
        chroma = ue(&mut bit)?;
        ue(&mut bit)?;
        ue(&mut bit)?;
        bit()?;
        if bit()? == 1 {
            return None; // its own scaling lists: no screen sends them
        }
    }
    ue(&mut bit)?;
    match ue(&mut bit)? {
        0 => drop(ue(&mut bit)?),
        1 => return None,
        _ => {}
    }
    ue(&mut bit)?;
    bit()?;
    let w = (ue(&mut bit)? + 1) * 16;
    let rows = (ue(&mut bit)? + 1) * 16;
    let frames = bit()?;
    if frames == 0 {
        bit()?;
    }
    let h = rows * (2 - frames);
    bit()?;
    let (mut cw, mut ch) = (0, 0);
    if bit()? == 1 {
        let c = [ue(&mut bit)?, ue(&mut bit)?, ue(&mut bit)?, ue(&mut bit)?];
        cw = c[0].checked_add(c[1])?.checked_mul(2)?;
        ch = c[2].checked_add(c[3])?.checked_mul(2)?.checked_mul(2 - frames)?;
    }
    (chroma == 1 && w <= 4096 && h <= 4096).then_some(())?;
    Some((w.checked_sub(cw)?, h.checked_sub(ch)?))
}

pub struct Film {
    tx: Option<Sender<(Vec<u8>, Instant)>>,
    wake: Arc<OwnedFd>,
    alive: Arc<AtomicBool>,
    /// it needs a whole picture to go on
    whole: Arc<AtomicBool>,
}

impl Film {
    /// `show` gets a texture and its size, on the interface's thread; `None`
    /// takes the picture away
    pub fn new(show: fn(Option<(u32, u32, u32)>, u32), gen: u32) -> Option<Film> {
        if !there() {
            return None;
        }
        let e = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
        if e < 0 {
            return None;
        }
        let wake = Arc::new(unsafe { OwnedFd::from_raw_fd(e) });
        // the interface's context, to share its textures
        let (a, b) = channel();
        slint::invoke_from_event_loop(move || drop(a.send(mine()))).ok()?;
        let share = b.recv_timeout(Duration::from_secs(3)).ok()??;
        let (tx, rx) = channel();
        let alive = Arc::new(AtomicBool::new(true));
        let whole = Arc::new(AtomicBool::new(false));
        let (w, l, a) = (wake.clone(), alive.clone(), whole.clone());
        std::thread::Builder::new()
            .name("cast-chip".into())
            .spawn(move || {
                if let Err(e) = run(share, &rx, &w, &a, show, gen) {
                    eprintln!("cast: the video chip: {e}; on the processor from here");
                    BAD.store(true, Ordering::Relaxed);
                }
                l.store(false, Ordering::Release);
            })
            .ok()?;
        Some(Film { tx: Some(tx), wake, alive, whole })
    }

    /// false: ask for a whole picture
    pub fn push(&self, au: Vec<u8>) -> bool {
        let ok = self.tx.as_ref().is_some_and(|t| t.send((au, Instant::now())).is_ok());
        self.ring();
        ok && !self.whole.swap(false, Ordering::AcqRel)
    }

    /// It gave up: somebody else has to
    pub fn over(&self) -> bool {
        !self.alive.load(Ordering::Acquire)
    }

    fn ring(&self) {
        ring(&self.wake);
    }
}

fn ring(fd: &OwnedFd) {
    let one = 1u64;
    unsafe { libc::write(fd.as_raw_fd(), &one as *const u64 as *const _, 8) };
}

impl Drop for Film {
    fn drop(&mut self) {
        self.tx = None;
        self.ring();
    }
}

fn run(share: (E, E, E, i32), rx: &Receiver<(Vec<u8>, Instant)>, wake: &Arc<OwnedFd>, whole: &AtomicBool, show: fn(Option<(u32, u32, u32)>, u32), gen: u32) -> Result<(), String> {
    // a new one for every size: a phone that is turned sends another
    let mut first: Option<(Vec<u8>, Instant)> = None;
    let (mut stood, mut waiting) = (0, None::<Instant>);
    loop {
        let (au, came) = match first.take() {
            Some(x) => x,
            None => match rx.recv() {
                Ok(x) => x,
                Err(_) => return Ok(()),
            },
        };
        // only a whole picture starts it; the head without one for two seconds
        // has to do
        let sps = nal(&au, 7).filter(|_| nal(&au, 5).is_some() || waiting.is_some_and(|t| t.elapsed().as_secs() >= 2)).map(<[u8]>::to_vec);
        let Some(sps) = sps else {
            if waiting.is_none() {
                whole.store(true, Ordering::Release);
            }
            waiting.get_or_insert_with(Instant::now);
            continue;
        };
        waiting = None;
        let (w, h) = size(&sps).ok_or("a size it does not say")?;
        let mut paint = Paint::new(share).ok_or("no context of its own")?;
        let t0 = Instant::now();
        let r = one(&mut paint, (au, came), (w, h), rx, wake, show, gen);
        // the interface lets go of the textures before they go
        let (a, b) = channel::<()>();
        let _ = slint::invoke_from_event_loop(move || {
            show(None, gen);
            drop(a);
        });
        let _ = b.recv_timeout(Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(120));
        drop(paint);
        match r {
            Ok(Some(x)) => first = Some(x),
            Ok(None) => return Ok(()),
            Err(e) => {
                // once in a while is not a reason to leave it
                stood = if t0.elapsed().as_secs() > 30 { 1 } else { stood + 1 };
                if stood > 2 {
                    return Err(e);
                }
                eprintln!("cast: the video chip: {e}; again");
                while rx.try_recv().is_ok() {}
            }
        }
    }
}

/// Until the end (None) or a picture of another kind
#[allow(clippy::too_many_arguments)]
fn one(paint: &mut Paint, start: (Vec<u8>, Instant), (w, h): (u32, u32), rx: &Receiver<(Vec<u8>, Instant)>, wake: &Arc<OwnedFd>, show: fn(Option<(u32, u32, u32)>, u32), gen: u32) -> Result<Option<(Vec<u8>, Instant)>, String> {
    let s = |e: std::io::Error| e.to_string();
    let t0 = start.1;
    let mut chip = Chip::open(w, h).map_err(s)?;
    chip.feed(&start.0, 0).map_err(s)?;
    chip.on(IN).map_err(s)?;
    let shape = chip.shape().map_err(s)?;
    paint.sizes(&chip, &shape, w, h).ok_or("the GPU does not take its pictures")?;
    for i in 0..shape.count {
        chip.give(i).map_err(s)?;
    }
    chip.on(OUT).map_err(s)?;
    eprintln!("cast: the video chip takes {w}x{h}");
    // the interface has one it did not draw yet: the newest waits here for it
    let mut kept: Option<(u32, u64)> = None;
    let waits = Arc::new(AtomicBool::new(false));
    let mut line: std::collections::VecDeque<(Vec<u8>, Instant)> = Default::default();
    let (mut fed, mut got, mut last) = (1u32, 0u32, Instant::now());
    let (mut n, mut sum, mut most, mut left, mut since) = (0u32, 0u64, 0u64, 0u32, Instant::now());
    loop {
        let mut p = [
            libc::pollfd { fd: chip.fd.as_raw_fd(), events: libc::POLLIN | libc::POLLOUT, revents: 0 },
            libc::pollfd { fd: wake.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        ];
        unsafe { libc::poll(p.as_mut_ptr(), 2, 500) };
        let mut x = 0u64;
        unsafe { libc::read(wake.as_raw_fd(), &mut x as *mut u64 as *mut _, 8) };
        while let Some(new) = chip.take() {
            got += 1;
            last = Instant::now();
            if let Some((old, _)) = kept.replace(new) {
                left += 1; // a newer one is better than two late ones
                chip.give(old).map_err(s)?;
            }
        }
        if kept.is_some() && !waits.swap(true, Ordering::AcqRel) {
            let Some((i, t)) = kept.take() else { continue };
            let tex = paint.paint(i);
            paint.next = (paint.next + 1) % ROUND;
            let (w2, bell) = (waits.clone(), wake.clone());
            let _ = slint::invoke_from_event_loop(move || {
                show(Some((tex, w, h)), gen);
                w2.store(false, Ordering::Release);
                ring(&bell);
            });
            chip.give(i).map_err(s)?;
            let us = (t0.elapsed().as_micros() as u64).saturating_sub(t);
            (n, sum, most) = (n + 1, sum + us, most.max(us));
            if since.elapsed().as_secs() >= 4 {
                if std::env::var_os("NOXEN_WL_DEBUG").is_some() {
                    eprintln!("cast: chip {:.0} pictures a second, {left} left out, ready after {:.1} ms (most {:.1})", n as f32 / since.elapsed().as_secs_f32(), sum as f32 / n as f32 / 1000.0, most as f32 / 1000.0);
                }
                (n, sum, most, left, since) = (0, 0, 0, 0, Instant::now());
            }
        }
        loop {
            match rx.try_recv() {
                Ok(x) => line.push_back(x),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(_) => return Ok(None),
            }
        }
        while let Some((au, came)) = line.front() {
            // the head changes also when only the rate does: the chip takes that
            if nal(au, 7).and_then(size).is_some_and(|n| n != (w, h)) {
                return Ok(line.pop_front());
            }
            let t = came.duration_since(t0).as_micros() as u64;
            if chip.free.is_empty() || !chip.feed(au, t).map_err(s)? {
                break;
            }
            if fed == got {
                last = Instant::now();
            }
            fed += 1;
            line.pop_front();
        }
        if fed > got + 3 && last.elapsed().as_secs() >= 2 || line.len() > 120 {
            return Err(format!("it stood still ({fed} in, {got} out)"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_of_a_picture() {
        // x264's own: 1080 lines cropped from 1088, a byte against false codes
        let a = [0x67, 0x42, 0xc0, 0x2a, 0xda, 0x01, 0xe0, 0x08, 0x9f, 0x97, 0x01, 0x10, 0x00, 0x00, 0x03, 0x00, 0x10, 0x00, 0x00, 0x07, 0x88, 0xf1, 0x83, 0x2a];
        assert_eq!(size(&a), Some((1920, 1080)));
        assert_eq!(size(&a[..5]), None);
        assert_eq!(size(&[]), None);
        let mut au = vec![0, 0, 0, 1, 9, 0x10, 0, 0, 0, 1];
        au.extend(a);
        au.extend([0, 0, 1, 0x65, 1, 2]);
        assert!(nal(&au, 7).unwrap().starts_with(&a[..15]) && nal(&au, 5) == Some(&[0x65, 1, 2][..]) && nal(&au, 8).is_none());
    }
}
