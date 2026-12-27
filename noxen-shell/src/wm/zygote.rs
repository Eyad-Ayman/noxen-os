//! Android apps start from a process that has their libraries linked, like
//! Android's own zygote: 1.1 s less for each start on the SM-T585. The C side
//! and why it is safe: system/noxen-zygote/zygote.c. No app runs in it and no
//! app is started before it is asked for. Without it (or when it fails) apps
//! start the usual way.
//!
//! The web apps (noxen-app: Facebook, Instagram...) have one of their own:
//! nothing in the C side knows which program it stands in, and WebKit with
//! GTK is nearly all that is to be linked in both.

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::SystemTime;

/// Which program is linked and waiting
#[derive(Clone, Copy, PartialEq)]
pub enum Of {
    Android = 0,
    Web = 1,
}

pub const WEB: &str = "/usr/bin/noxen-app";

impl Of {
    /// The one for a program, by the name it is started with
    pub fn program(prog: &str) -> Option<Of> {
        if prog == crate::art::RUNNER {
            Some(Of::Android)
        } else {
            (prog == WEB || prog == "noxen-app").then_some(Of::Web)
        }
    }

    fn path(self) -> &'static str {
        if self == Of::Android { crate::art::RUNNER } else { WEB }
    }

    fn there(self) -> bool {
        if self == Of::Android { crate::art::ready() } else { std::path::Path::new(WEB).exists() }
    }
}

struct Zygote {
    child: Child,
    ctl: OwnedFd,
    /// the libraries it has linked: another state of the packages needs a new one
    of: Option<SystemTime>,
}

static ZYGOTE: [std::sync::Mutex<Option<Zygote>>; 2] = [const { std::sync::Mutex::new(None) }; 2];

fn dir() -> PathBuf {
    std::env::var_os("NOXEN_ZYGOTE_DIR").map(PathBuf::from).unwrap_or_else(|| "/usr/libexec/noxen".into())
}

/// For an Android app that starts the usual way: the repair of signal 34 in
/// the same library. Without the socket's number it does nothing else
pub fn repair(c: &mut Command) {
    let lib = dir().join("libnoxen-zygote.so");
    if lib.exists() {
        c.env(PRELOAD, lib);
    }
}

/// noxen-launch, the side of it in an app's sandbox
pub fn launcher() -> PathBuf {
    dir().join("noxen-launch")
}

/// When packages were last installed or removed
fn packages() -> Option<SystemTime> {
    ["/usr/lib/apk/db/installed", "/lib/apk/db/installed"].iter().find_map(|f| std::fs::metadata(f).ok()?.modified().ok())
}

/// Two ends, both closed in the programs the shell starts
fn pair(kind: i32) -> Option<(OwnedFd, OwnedFd)> {
    let mut f = [-1; 2];
    // SAFETY: two new descriptors, owned by nobody else
    unsafe {
        if libc::socketpair(libc::AF_UNIX, kind | libc::SOCK_CLOEXEC, 0, f.as_mut_ptr()) != 0 {
            return None;
        }
        Some((OwnedFd::from_raw_fd(f[0]), OwnedFd::from_raw_fd(f[1])))
    }
}

/// `fd` stays open in the program `c` starts
pub fn hand_over(c: &mut Command, fd: RawFd) {
    // SAFETY: fcntl is allowed between fork and exec
    unsafe {
        c.pre_exec(move || if libc::fcntl(fd, libc::F_SETFD, 0) < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
    }
}

/// `fd` stays open in the program started next, which is started right after
/// and `fd` closed. Unlike `hand_over` nothing runs between fork and exec, so
/// the program is started without a copy of the shell's memory tables: with
/// one, every page the shell wrote next was copied, in the opening animation
pub fn keep_open(fd: RawFd) {
    // SAFETY: a flag of a descriptor of ours
    unsafe {
        libc::fcntl(fd, libc::F_SETFD, 0);
    }
}

/// The graphics driver for apps, apart from the one of the shell
const APP_DRIVER: &str = "/usr/lib/noxen-mesa";
const APP_DRIVER_OFF: &str = "/var/lib/noxen/app-driver-off";

/// Whether the driver in `own` fits the system's in `sys`: the same Mesa. After
/// an update of the system's the apps go back to it by themselves
fn fits(own: &std::path::Path, sys: &std::path::Path) -> bool {
    let Ok(d) = std::fs::read_dir(own) else { return false };
    let mut names = d.flatten().map(|e| e.file_name()).filter(|n| n.to_string_lossy().starts_with("libgallium-"));
    match (names.next(), names.next()) {
        (Some(n), None) => sys.join(n).exists() && own.join("libEGL.so.1").exists() && own.join("libgbm.so.1").exists(),
        _ => false,
    }
}

/// Apps draw with the driver of their own when there is one: the system's
/// makes programs the Mali refuses ("Failed to choose spill node", then
/// "js fault" and missing pictures, NewPipe 24/12). The shell stays on its own
pub fn app_driver(c: &mut Command) {
    let own = std::path::Path::new(APP_DRIVER);
    if !std::path::Path::new(APP_DRIVER_OFF).exists() && fits(own, std::path::Path::new("/usr/lib")) {
        c.env("LD_LIBRARY_PATH", own).env("GBM_BACKENDS_PATH", own.join("gbm"));
    }
}

/// Start it unless it runs. It links for about a second, then it sleeps
pub fn start(of: Of) {
    let lib = dir().join("libnoxen-zygote.so");
    if !of.there() || !lib.exists() || !launcher().exists() {
        return;
    }
    let mut z = ZYGOTE[of as usize].lock().unwrap_or_else(|e| e.into_inner());
    if let Some(old) = z.as_mut() {
        if matches!(old.child.try_wait(), Ok(None)) && old.of == packages() {
            return;
        }
    }
    stop(z.take());
    // keeps message borders and tells it when the shell is gone
    let Some((ctl, its)) = pair(libc::SOCK_SEQPACKET) else { return };
    let mut c = crate::ctl_wl::app_command(of.path());
    // only the runner itself may load it: in the sh before it, sh would become
    // the zygote and every app ended at once with 127 (25/12)
    c.env(PRELOAD, lib).env("NOXEN_ZYGOTE_FD", its.as_raw_fd().to_string());
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::inherit()).process_group(0);
    app_driver(&mut c);
    hand_over(&mut c, its.as_raw_fd());
    match c.spawn() {
        Ok(child) => {
            eprintln!("zygote: process {} for {}", child.id(), of.path());
            crate::ctl_wl::usual_place(child.id());
            *z = Some(Zygote { child, ctl, of: packages() });
        }
        Err(e) => eprintln!("zygote: {e}"),
    }
}

/// Its end of the socket closes, it leaves; the apps it started stay
fn stop(z: Option<Zygote>) {
    if let Some(Zygote { mut child, ctl, .. }) = z {
        drop(ctl);
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

/// A library for the program `app_command` starts, not for its sh
pub const PRELOAD: &str = "NOXEN_PRELOAD";

/// The end for noxen-launch when an app can start from it
pub fn offer(of: Of) -> Option<OwnedFd> {
    let mut z = ZYGOTE[of as usize].lock().unwrap_or_else(|e| e.into_inner());
    let fresh = z.as_mut().is_some_and(|z| matches!(z.child.try_wait(), Ok(None)) && z.of == packages());
    if !fresh {
        drop(z);
        // for the next app; this one does not wait for it
        start(of);
        return None;
    }
    let (its, ours) = pair(libc::SOCK_STREAM)?;
    send(z.as_ref()?.ctl.as_raw_fd(), its.as_raw_fd()).then_some(ours)
}

/// One byte with the descriptor `fd`
fn send(sock: RawFd, fd: RawFd) -> bool {
    let mut b = [b'x'];
    // room for one descriptor, aligned like a cmsghdr
    let mut room = [0u64; 8];
    // SAFETY: every pointer is to a local that outlives the call, and the
    // control part is within `room` (CMSG_SPACE(4) is 24)
    unsafe {
        let mut io = libc::iovec { iov_base: b.as_mut_ptr().cast(), iov_len: 1 };
        let mut m: libc::msghdr = std::mem::zeroed();
        m.msg_iov = &mut io;
        m.msg_iovlen = 1;
        m.msg_control = room.as_mut_ptr().cast();
        m.msg_controllen = libc::CMSG_SPACE(4) as _;
        let h = libc::CMSG_FIRSTHDR(&m);
        if h.is_null() {
            return false;
        }
        (*h).cmsg_level = libc::SOL_SOCKET;
        (*h).cmsg_type = libc::SCM_RIGHTS;
        (*h).cmsg_len = libc::CMSG_LEN(4) as _;
        std::ptr::write_unaligned(libc::CMSG_DATA(h).cast::<RawFd>(), fd);
        libc::sendmsg(sock, &m, libc::MSG_NOSIGNAL | libc::MSG_DONTWAIT) == 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn each_program_has_its_own() {
        assert!(Of::program(crate::art::RUNNER) == Some(Of::Android));
        assert!(Of::program("noxen-app") == Some(Of::Web) && Of::program(WEB) == Some(Of::Web));
        assert!(Of::program("firefox").is_none());
    }

    #[test]
    fn a_descriptor_goes_over() {
        let (a, b) = pair(libc::SOCK_SEQPACKET).unwrap();
        let (x, y) = pair(libc::SOCK_STREAM).unwrap();
        assert!(send(a.as_raw_fd(), x.as_raw_fd()));
        drop(x);
        let mut room = [0u64; 8];
        let mut c = [0u8; 1];
        // SAFETY: as in `send`
        let got = unsafe {
            let mut io = libc::iovec { iov_base: c.as_mut_ptr().cast(), iov_len: 1 };
            let mut m: libc::msghdr = std::mem::zeroed();
            m.msg_iov = &mut io;
            m.msg_iovlen = 1;
            m.msg_control = room.as_mut_ptr().cast();
            m.msg_controllen = 64;
            assert_eq!(libc::recvmsg(b.as_raw_fd(), &mut m, 0), 1);
            std::fs::File::from_raw_fd(std::ptr::read_unaligned(libc::CMSG_DATA(libc::CMSG_FIRSTHDR(&m)).cast::<RawFd>()))
        };
        (&got).write_all(b"k").unwrap();
        drop(got);
        let mut s = String::new();
        std::fs::File::from(y).read_to_string(&mut s).unwrap();
        assert_eq!(s, "k");
        // the shell gone: the zygote hears it
        drop(a);
        let mut e = [0u8; 1];
        assert_eq!(std::fs::File::from(b).read(&mut e).unwrap(), 0);
    }
}

#[cfg(test)]
mod driver_tests {
    #[test]
    fn the_app_driver_only_beside_the_same_mesa() {
        let t = std::env::temp_dir().join(format!("noxen-drv-{}", std::process::id()));
        let (own, sys) = (t.join("own"), t.join("sys"));
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(&sys).unwrap();
        assert!(!super::fits(&own, &sys));
        for f in ["libgallium-1.0.so", "libEGL.so.1", "libgbm.so.1"] {
            std::fs::write(own.join(f), "").unwrap();
        }
        assert!(!super::fits(&own, &sys));
        std::fs::write(sys.join("libgallium-1.0.so"), "").unwrap();
        assert!(super::fits(&own, &sys));
        // the system's Mesa was updated
        std::fs::rename(sys.join("libgallium-1.0.so"), sys.join("libgallium-1.1.so")).unwrap();
        assert!(!super::fits(&own, &sys));
        let _ = std::fs::remove_dir_all(&t);
    }
}
