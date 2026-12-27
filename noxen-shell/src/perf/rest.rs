//! Apps at rest, and the drawing first: three things Apple's kernel does on
//! the iPad, from its published sources and notes (apple-oss-distributions/xnu,
//! doc/vm/freezer.md, doc/vm/memorystatus.md, doc/scheduler/
//! sched_clutch_edge.md). The ideas are theirs, the code is not.
//!
//! - The freezer: an app left paused for a while has its own memory packed
//!   (here into zram, so in RAM and not on the storage), before memory runs
//!   out and it would have to be closed. It comes back page by page as the app
//!   touches it: Apple does not read it back ahead either.
//! - Bands: the home is the last to be closed, then the app in front, then
//!   the frozen ones, then the ones just left.
//! - A nearer deadline for what draws: Linux lets a thread ask for a shorter
//!   turn, and in exchange it gets the processor sooner after waking.

use std::sync::Mutex;

/// Bands: the higher, the sooner the kernel closes it when memory is out.
/// APP_OOM in ctl_wl.rs (300) is what an app starts with, and the least it
/// may go back to
const FRONT: i32 = 300;
const FROZEN: i32 = 400;
const LEFT: i32 = 500;

/// The groups paused now and a number for each pause
static PAUSED: Mutex<Vec<(u32, u64)>> = Mutex::new(Vec::new());

/// The groups whose memory was packed, and how much of it
static PACKED: Mutex<Vec<(u32, u64)>> = Mutex::new(Vec::new());

/// Room for all that comes back, with some left over
fn fits(bytes: u64, free_kb: u64) -> bool {
    bytes / 1024 + 120 * 1024 < free_kb
}

/// The parts in pieces, dealt out to `n` threads in turn: each walks the
/// whole program, so what it needs first is not all with one of them
fn deal(all: &[(u32, usize, usize)], n: usize) -> Vec<Vec<(u32, usize, usize)>> {
    const PIECE: usize = 2 << 20;
    let mut v = vec![Vec::new(); n];
    let mut k = 0;
    for (pid, a, len) in all {
        let mut at = 0;
        while at < *len {
            v[k % n].push((*pid, a + at, (len - at).min(PIECE)));
            k += 1;
            at += PIECE;
        }
    }
    v
}

/// The thaw: a packed app gets its whole memory back at once, by two
/// processors beside it, instead of page by page under the finger. Measured
/// on the SM-T585 with 120 MB: the app waited 539 ms on its own, 147 ms
/// after a thaw of 179 ms, and that begins when the finger comes down
fn thaw(pgid: u32) {
    let packed = {
        let mut p = PACKED.lock().unwrap_or_else(|e| e.into_inner());
        p.iter().position(|x| x.0 == pgid).map(|i| p.swap_remove(i).1)
    };
    let Some(bytes) = packed else { return };
    if std::env::var("NOXEN_THAW").is_ok_and(|v| v == "0") || !fits(bytes, mem("MemAvailable:")) {
        return;
    }
    std::thread::spawn(move || {
        let from = std::time::Instant::now();
        let all: Vec<(u32, usize, usize)> = crate::warm::group(pgid)
            .into_iter()
            .flat_map(|p| own(&std::fs::read_to_string(format!("/proc/{p}/maps")).unwrap_or_default()).into_iter().map(move |(a, n)| (p, a, n)))
            .collect();
        // paused again meanwhile: enough
        let on = || !is_paused(pgid);
        std::thread::scope(|s| {
            // measured on the tablet, 120 MB: 328 ms with one, 178 with two,
            // 110 with four; the other four stay free for what draws
            for part in deal(&all, 4) {
                s.spawn(move || sys::back(&part, on));
            }
        });
        eprintln!("rest: {} MB of an app back in {} ms", bytes >> 20, from.elapsed().as_millis());
    });
}

/// Paused by us now
pub fn is_paused(pgid: u32) -> bool {
    PAUSED.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|p| p.0 == pgid)
}

fn mem(k: &str) -> u64 {
    std::fs::read_to_string("/proc/meminfo").ok().and_then(|m| m.lines().find(|l| l.starts_with(k))?.split_whitespace().nth(1)?.parse().ok()).unwrap_or(0)
}

/// Worth packing: less than half of the memory is free, and the compressed
/// swap has room (past it is the storage, which wears)
fn worth(free: u64, all: u64, swap_free: u64, swap_all: u64) -> bool {
    all > 0 && free * 2 < all && swap_all > 0 && swap_free * 2 > swap_all
}

/// The parts of a program that are its own memory: writable, private, no file
fn own(maps: &str) -> Vec<(usize, usize)> {
    maps.lines()
        .filter_map(|l| {
            let mut p = l.split_whitespace();
            let (range, perms, _, _, inode) = (p.next()?, p.next()?, p.next()?, p.next()?, p.next()?);
            let name = p.next().unwrap_or("");
            if !perms.starts_with("rw") || !perms.ends_with('p') || inode != "0" || name.starts_with("[v") || name.starts_with("[stack") {
                return None;
            }
            let (a, b) = range.split_once('-')?;
            let (a, b) = (usize::from_str_radix(a, 16).ok()?, usize::from_str_radix(b, 16).ok()?);
            // small ones are not worth the asking
            (b - a >= 256 * 1024).then_some((a, b - a))
        })
        .collect()
}

#[cfg(all(feature = "native", target_os = "linux"))]
mod sys {
    /// Its memory goes to the compressed swap now
    pub fn pack(pid: u32, parts: &[(usize, usize)], still: impl Fn() -> bool) -> i64 {
        const PAGEOUT: libc::c_int = 21;
        let mut done = 0i64;
        unsafe {
            let fd = libc::syscall(libc::SYS_pidfd_open, pid, 0) as libc::c_int;
            if fd < 0 {
                return -1;
            }
            // a few megabytes at a time: the app may be wanted back meanwhile
            'all: for (a, len) in parts {
                let mut at = 0;
                while at < *len {
                    if !still() {
                        break 'all;
                    }
                    let n = (len - at).min(4 << 20);
                    let v = libc::iovec { iov_base: (a + at) as *mut _, iov_len: n };
                    let r = libc::syscall(libc::SYS_process_madvise, fd, &v as *const libc::iovec, 1usize, PAGEOUT, 0u32);
                    if r < 0 {
                        let e = std::io::Error::last_os_error().raw_os_error();
                        // not allowed at all: nothing else will be either
                        if e == Some(libc::EPERM) || e == Some(libc::ENOSYS) {
                            done = -1;
                            break 'all;
                        }
                    } else {
                        done += r as i64;
                    }
                    at += n;
                }
            }
            libc::close(fd);
        }
        done
    }

    /// What was packed comes back to memory, before the app asks for it
    pub fn back(parts: &[(u32, usize, usize)], still: impl Fn() -> bool) {
        const WILLNEED: libc::c_int = 3;
        let mut open: Option<(u32, libc::c_int)> = None;
        for (pid, a, len) in parts {
            if !still() {
                break;
            }
            unsafe {
                if open.is_none_or(|o| o.0 != *pid) {
                    if let Some((_, fd)) = open.take() {
                        libc::close(fd);
                    }
                    let fd = libc::syscall(libc::SYS_pidfd_open, *pid, 0) as libc::c_int;
                    if fd < 0 {
                        continue;
                    }
                    open = Some((*pid, fd));
                }
                let Some((_, fd)) = open else { continue };
                let v = libc::iovec { iov_base: *a as *mut _, iov_len: *len };
                libc::syscall(libc::SYS_process_madvise, fd, &v as *const libc::iovec, 1usize, WILLNEED, 0u32);
            }
        }
        if let Some((_, fd)) = open {
            unsafe { libc::close(fd) };
        }
    }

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

    /// The length of a turn in ns, 0: the usual one. The place (nice) stays.
    /// `who` 0 is this thread
    pub fn turn(who: u32, ns: u64) -> bool {
        unsafe {
            *libc::__errno_location() = 0;
            let nice = libc::getpriority(libc::PRIO_PROCESS as _, who as _);
            if nice == -1 && *libc::__errno_location() != 0 {
                return false;
            }
            // the policy stays (0x08)
            let a = Attr { size: std::mem::size_of::<Attr>() as u32, flags: 0x08, nice, runtime: ns, ..Default::default() };
            libc::syscall(libc::SYS_sched_setattr, who, &a as *const Attr, 0) == 0
        }
    }

    pub fn signal(pgid: u32, stop: bool) {
        unsafe { libc::kill(-(pgid as libc::pid_t), if stop { libc::SIGSTOP } else { libc::SIGCONT }) };
    }

    /// The program that holds a lock others wait for: the sound card's mixer
    /// (ALSA's dmix) keeps one between all programs, in a semaphore that is 1
    /// while it is held
    pub fn holders(list: &str) -> Vec<u32> {
        const GETPID: libc::c_int = 11;
        const GETVAL: libc::c_int = 12;
        list.lines()
            .skip(1)
            .filter_map(|l| {
                let mut w = l.split_whitespace();
                let id: libc::c_int = w.nth(1)?.parse().ok()?;
                if w.nth(1)? != "1" {
                    return None;
                }
                unsafe { (libc::semctl(id, 0, GETVAL) > 0).then(|| libc::semctl(id, 0, GETPID)) }
            })
            .filter(|p| *p > 0)
            .map(|p| p as u32)
            .collect()
    }
}

#[cfg(not(all(feature = "native", target_os = "linux")))]
mod sys {
    pub fn pack(_: u32, _: &[(usize, usize)], _: impl Fn() -> bool) -> i64 {
        -1
    }
    pub fn back(_: &[(u32, usize, usize)], _: impl Fn() -> bool) {}
    pub fn turn(_: u32, _: u64) -> bool {
        false
    }
    pub fn signal(_: u32, _: bool) {}
    pub fn holders(_: &str) -> Vec<u32> {
        Vec::new()
    }
}

/// Stopped in the middle of a sound an app may hold the lock of the sound
/// card: every other program that plays then waits for it, for as long as it
/// is paused. It goes on for a moment, until it is stopped without
fn let_go(pgid: u32, turn: u64) {
    for _ in 0..50 {
        let list = std::fs::read_to_string("/proc/sysvipc/sem").unwrap_or_default();
        let held = sys::holders(&list);
        if held.is_empty() || !crate::warm::group(pgid).iter().any(|p| held.contains(p)) {
            return;
        }
        // whoever wants it back waits for these 2 ms: a stop after that would stay
        let p = PAUSED.lock().unwrap_or_else(|e| e.into_inner());
        if !p.contains(&(pgid, turn)) {
            return;
        }
        sys::signal(pgid, false);
        std::thread::sleep(std::time::Duration::from_millis(2));
        sys::signal(pgid, true);
        drop(p);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    eprintln!("rest: {pgid} keeps the lock of the sound card");
}

/// The thread that calls this draws and answers the finger. 1 ms instead of
/// 2.8. NOXEN_TURN=0: as it was
pub fn draws() {
    if std::env::var("NOXEN_TURN").is_ok_and(|v| v == "0") {
        return;
    }
    if !sys::turn(0, 1_000_000) {
        eprintln!("rest: no shorter turn on this kernel");
    }
}

/// An app starts with the usual turn, not the interface's
pub fn usual_turn(pid: u32) {
    let _ = sys::turn(pid, 0);
}

fn band(pids: &[u32], v: i32) {
    for p in pids {
        // refused for a program that is not the user's: it stays where it was
        let _ = std::fs::write(format!("/proc/{p}/oom_score_adj"), v.to_string());
    }
}

/// An app is paused or goes on
pub fn paused(pgid: u32, stop: bool) {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let turn = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    {
        let mut p = PAUSED.lock().unwrap_or_else(|e| e.into_inner());
        p.retain(|x| x.0 != pgid);
        if stop {
            p.push((pgid, turn));
        }
    }
    if !stop {
        thaw(pgid);
    }
    sys::signal(pgid, stop);
    if !cfg!(all(feature = "native", target_os = "linux")) {
        return;
    }
    std::thread::spawn(move || {
        let still = || PAUSED.lock().unwrap_or_else(|e| e.into_inner()).contains(&(pgid, turn));
        let pids = crate::warm::group(pgid);
        if !stop {
            band(&pids, FRONT);
            return;
        }
        band(&pids, LEFT);
        let_go(pgid, turn);
        // back within half a minute is common: not for that
        std::thread::sleep(std::time::Duration::from_secs(30));
        if std::env::var("NOXEN_FREEZE").is_ok_and(|v| v == "0") || !still() || !worth(mem("MemAvailable:"), mem("MemTotal:"), mem("SwapFree:"), mem("SwapTotal:")) {
            return;
        }
        let mut sum = 0;
        for p in &pids {
            let parts = own(&std::fs::read_to_string(format!("/proc/{p}/maps")).unwrap_or_default());
            let n = sys::pack(*p, &parts, still);
            if n < 0 {
                eprintln!("rest: packing is not allowed for {p}");
                continue;
            }
            sum += n;
        }
        // also when it was wanted back in the middle: what is packed is packed
        if sum > 0 {
            let mut p = PACKED.lock().unwrap_or_else(|e| e.into_inner());
            p.retain(|x| x.0 != pgid);
            p.push((pgid, sum as u64));
        }
        if sum > 0 && still() {
            band(&pids, FROZEN);
            eprintln!("rest: looked through {} MB of a paused app, free now {} MB", sum >> 20, mem("MemAvailable:") >> 10);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_its_own_memory() {
        let m = "7f00000000-7f00100000 rw-p 00000000 00:00 0 \n\
                 7f00200000-7f00300000 r-xp 00000000 08:01 12 /usr/lib/x.so\n\
                 7f00400000-7f00500000 rw-p 00000000 08:01 12 /usr/lib/x.so\n\
                 7f00600000-7f00700000 rw-s 00000000 00:01 0 /memfd:a (deleted)\n\
                 7f00800000-7f00801000 rw-p 00000000 00:00 0 [heap]\n\
                 7f00900000-7f00a00000 rw-p 00000000 00:00 0 [stack]\n\
                 7f00b00000-7f00c00000 rw-p 00000000 00:00 0 [heap]";
        assert_eq!(own(m), vec![(0x7f00000000, 0x100000), (0x7f00b00000, 0x100000)]);
    }

    #[test]
    fn a_thaw_reaches_every_part_once() {
        let v = deal(&[(1, 0, 5 << 20), (2, 100 << 20, 1 << 20)], 2);
        assert_eq!(v[0], vec![(1, 0, 2 << 20), (1, 4 << 20, 1 << 20)]);
        assert_eq!(v[1], vec![(1, 2 << 20, 2 << 20), (2, 100 << 20, 1 << 20)]);
        assert!(fits(200 << 20, 700 * 1024));
        assert!(!fits(200 << 20, 300 * 1024), "no room: page by page, as before");
    }

    #[test]
    fn packed_when_it_helps() {
        assert!(worth(700, 2000, 2400, 2500));
        assert!(!worth(1200, 2000, 2400, 2500), "enough is free");
        assert!(!worth(700, 2000, 1000, 2500), "the swap is filling");
        assert!(!worth(700, 2000, 0, 0), "no swap");
    }

    #[cfg(all(feature = "native", target_os = "linux"))]
    #[test]
    fn a_paused_program_goes_on() {
        use std::os::unix::process::CommandExt;
        let mut c = std::process::Command::new("sleep").arg("30").process_group(0).spawn().unwrap();
        let state = |p: u32| std::fs::read_to_string(format!("/proc/{p}/stat")).unwrap().rsplit_once(") ").unwrap().1.chars().next().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        paused(c.id(), true);
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(state(c.id()), 'T');
        // holds no lock: stays as it is
        let_go(c.id(), 1);
        assert_eq!(state(c.id()), 'T');
        paused(c.id(), false);
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(state(c.id()), 'S');
        let _ = c.kill();
        let _ = c.wait();
    }
}
