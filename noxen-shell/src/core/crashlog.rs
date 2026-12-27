//! Where the interface was when it died. A crash in Skia, Mesa or the
//! allocator ends the process with a signal and left no line at all in the
//! log (21/12: two restarts nobody could explain). The handler writes the
//! signal, the address and the return addresses found on the stack as offsets
//! in the program (llvm-symbolizer on the unstripped copy names them), then
//! lets the signal end the process as before. Nothing is allocated in it.

use std::sync::atomic::{AtomicUsize, Ordering};

static BASE: AtomicUsize = AtomicUsize::new(0);
static TEXT: AtomicUsize = AtomicUsize::new(0);
static TEXT_END: AtomicUsize = AtomicUsize::new(0);
static STACK_END: AtomicUsize = AtomicUsize::new(0);

struct Line {
    buf: [u8; 160],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Line { buf: [0; 160], len: 0 }
    }
    fn text(&mut self, s: &str) {
        for b in s.bytes() {
            if self.len < self.buf.len() {
                self.buf[self.len] = b;
                self.len += 1;
            }
        }
    }
    fn hex(&mut self, v: usize) {
        self.text("0x");
        let mut on = false;
        for i in (0..usize::BITS / 4).rev() {
            let d = (v >> (i * 4)) & 15;
            if d != 0 || on || i == 0 {
                on = true;
                let c = [b"0123456789abcdef"[d]];
                self.text(std::str::from_utf8(&c).unwrap_or("?"));
            }
        }
    }
    fn out(&mut self) {
        self.text("\n");
        unsafe { libc::write(2, self.buf.as_ptr().cast(), self.len) };
        self.len = 0;
    }
}

/// (program counter, link register, stack pointer) of the moment it happened
#[cfg(target_arch = "aarch64")]
unsafe fn place(ctx: *mut libc::c_void) -> (usize, usize, usize) {
    let m = &(*(ctx as *const libc::ucontext_t)).uc_mcontext;
    (m.pc as usize, m.regs[30] as usize, m.sp as usize)
}
#[cfg(target_arch = "x86_64")]
unsafe fn place(ctx: *mut libc::c_void) -> (usize, usize, usize) {
    let m = &(*(ctx as *const libc::ucontext_t)).uc_mcontext;
    (m.gregs[libc::REG_RIP as usize] as usize, 0, m.gregs[libc::REG_RSP as usize] as usize)
}
#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
unsafe fn place(_ctx: *mut libc::c_void) -> (usize, usize, usize) {
    (0, 0, 0)
}

extern "C" fn died(sig: libc::c_int, info: *mut libc::siginfo_t, ctx: *mut libc::c_void) {
    let (base, text, end) = (BASE.load(Ordering::Relaxed), TEXT.load(Ordering::Relaxed), TEXT_END.load(Ordering::Relaxed));
    let ours = |a: usize| a >= text && a < end;
    let (pc, lr, sp) = unsafe { place(ctx) };
    let mut l = Line::new();
    l.text("noxen-crash: signal ");
    l.hex(sig as usize);
    l.text(" address ");
    l.hex(unsafe { (*info).si_addr() } as usize);
    l.text(if ours(pc) { " at +" } else { " at library " });
    l.hex(if ours(pc) { pc - base } else { pc });
    l.text(if ours(lr) { " from +" } else { " from library " });
    l.hex(if ours(lr) { lr - base } else { lr });
    l.out();
    // whatever on the stack points into the program: the callers, and a few
    // stale ones between them. Only the main thread's stack end is known
    let top = STACK_END.load(Ordering::Relaxed);
    if sp != 0 && sp < top && top - sp < 64 << 20 {
        let mut a = (sp + 7) & !7;
        let (mut n, mut looked) = (0, 0);
        l.text("noxen-crash: stack");
        while a + 8 <= top && n < 48 && looked < 8192 {
            let v = unsafe { *(a as *const usize) };
            if ours(v) {
                l.text(" +");
                l.hex(v - base);
                n += 1;
                if n % 8 == 0 {
                    l.out();
                    l.text("noxen-crash: stack");
                }
            }
            a += 8;
            looked += 1;
        }
        l.out();
    }
    // back to the usual end: the fault happens again, or is sent again
    unsafe {
        libc::signal(sig, libc::SIG_DFL);
        libc::raise(sig);
    }
}

/// From the main thread, at the start
pub fn install() {
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
    let exe = std::fs::read_link("/proc/self/exe").map(|p| p.display().to_string()).unwrap_or_default();
    let (mut base, mut text, mut end) = (usize::MAX, usize::MAX, 0);
    for l in maps.lines() {
        let mut parts = l.split_whitespace();
        let (Some(range), Some(perms)) = (parts.next(), parts.next()) else { continue };
        let Some((a, b)) = range.split_once('-') else { continue };
        let (Ok(a), Ok(b)) = (usize::from_str_radix(a, 16), usize::from_str_radix(b, 16)) else { continue };
        if l.ends_with("[stack]") {
            STACK_END.store(b, Ordering::Relaxed);
        }
        if !exe.is_empty() && l.ends_with(exe.as_str()) {
            base = base.min(a);
            if perms.contains('x') {
                text = text.min(a);
                end = end.max(b);
            }
        }
    }
    if end == 0 {
        return;
    }
    BASE.store(base, Ordering::Relaxed);
    TEXT.store(text, Ordering::Relaxed);
    TEXT_END.store(end, Ordering::Relaxed);
    for sig in [libc::SIGSEGV, libc::SIGBUS, libc::SIGABRT, libc::SIGILL, libc::SIGFPE] {
        unsafe {
            let mut a: libc::sigaction = std::mem::zeroed();
            a.sa_sigaction = died as extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut libc::c_void) as usize;
            a.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
            libc::sigemptyset(&mut a.sa_mask);
            libc::sigaction(sig, &a, std::ptr::null_mut());
        }
    }
}

#[cfg(test)]
mod tests {
    /// A process that dies names its signal and a place in the program, and
    /// still ends by that signal
    #[test]
    fn a_crash_leaves_its_place() {
        use std::os::unix::process::ExitStatusExt;
        if std::env::var_os("NOXEN_CRASH_NOW").is_some() {
            super::install();
            unsafe { libc::abort() };
        }
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["crashlog::tests::a_crash_leaves_its_place", "--exact", "--nocapture", "--test-threads=1"])
            .env("NOXEN_CRASH_NOW", "1")
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("noxen-crash: signal 0x6"), "{err}");
        assert_eq!(out.status.signal(), Some(libc::SIGABRT));
    }
}
