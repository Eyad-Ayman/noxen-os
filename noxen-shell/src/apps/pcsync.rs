//! A folder kept the same on the tablet and on a Windows computer: "Computer"
//! in the home. The link page (link.rs) gives the computer one small file,
//! "NOXEN sync.cmd"; while it runs there it asks here every quarter of a
//! minute. Nothing goes through the internet, and nothing here wakes the
//! tablet up: the thread sleeps until a computer calls.
//!
//! The computer knows this tablet by its certificate's key, the tablet knows
//! the computer by a key of its own, which opens this one folder and nothing
//! else. A file removed on one side goes to the bin on the other.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use crate::link::{answer, same_key, send_file, split, Tls};

const PORT: u16 = 8445;
/// Wrong keys before it closes until the next start: someone is guessing
const GUESSES: u32 = 50;

static ON: AtomicBool = AtomicBool::new(false);
static GEN: AtomicU32 = AtomicU32::new(0);
static WRONG: AtomicU32 = AtomicU32::new(0);
static BUSY: AtomicU32 = AtomicU32::new(0);

pub fn folder() -> PathBuf {
    crate::files::home().join("Computer")
}

fn key() -> Option<String> {
    let f = crate::cast::data_dir().join("sync-key");
    if let Some(k) = std::fs::read_to_string(&f).ok().map(|k| k.trim().to_string()).filter(|k| k.len() == 32) {
        return Some(k);
    }
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).ok()?;
    let k: String = b.iter().map(|x| format!("{x:02x}")).collect();
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(&f).and_then(|mut f| f.write_all(k.as_bytes())).ok()?;
    Some(k)
}

/// The switch in Settings; called with every change of the settings
pub fn set(on: bool) {
    if ON.swap(on, Ordering::Relaxed) == on {
        return;
    }
    let gen = GEN.fetch_add(1, Ordering::Relaxed) + 1;
    crate::bg(move || {
        // the one before waits for a caller: this is one
        let _ = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], PORT).into(), Duration::from_millis(300));
        if !on {
            crate::system::helper(&["cast", "sync-close"]);
            return;
        }
        let _ = std::fs::create_dir_all(folder());
        let (Some(key), Ok(tls)) = (key(), crate::cast::tls_config()) else { return };
        let mut tries = 0;
        let l = loop {
            match TcpListener::bind(("0.0.0.0", PORT)) {
                Ok(l) => break l,
                Err(_) if tries < 20 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(250));
                }
                Err(e) => {
                    eprintln!("sync: {e}");
                    return;
                }
            }
        };
        if !crate::system::helper(&["cast", "sync-open"]) {
            eprintln!("sync: the firewall did not open port {PORT}");
        }
        WRONG.store(0, Ordering::Relaxed);
        listen(l, Arc::new(tls), key, folder(), move || GEN.load(Ordering::Relaxed) == gen && WRONG.load(Ordering::Relaxed) < GUESSES);
    });
}

fn listen(l: TcpListener, tls: Arc<rustls::ServerConfig>, key: String, root: PathBuf, go: impl Fn() -> bool) {
    for s in l.incoming() {
        if !go() {
            return;
        }
        let Ok(s) = s else {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        };
        if BUSY.load(Ordering::Relaxed) >= 4 {
            continue;
        }
        BUSY.fetch_add(1, Ordering::Relaxed);
        let (tls, key, root) = (tls.clone(), key.clone(), root.clone());
        std::thread::spawn(move || {
            if let Err(e) = serve(s, tls, &key, &root) {
                eprintln!("sync: {e}");
            }
            BUSY.fetch_sub(1, Ordering::Relaxed);
        });
    }
}

/// "a/b/c.txt": no way out of the folder, nothing hidden, no link followed
fn place(root: &Path, rel: &str) -> Option<PathBuf> {
    if rel.is_empty() || rel.len() > 900 || rel.contains(['\\', '\0', '\n', '\r', '\t']) {
        return None;
    }
    let mut p = root.to_path_buf();
    for c in Path::new(rel).components() {
        let Component::Normal(n) = c else { return None };
        if n.to_string_lossy().starts_with('.') {
            return None;
        }
        p.push(n);
        if p.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
            return None;
        }
    }
    Some(p)
}

fn secs(m: &std::fs::Metadata) -> u64 {
    m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
}

/// "size<tab>when<tab>a/b.txt", a line for each file
fn list(root: &Path, dir: &Path, out: &mut String, left: &mut usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let (p, Ok(t)) = (e.path(), e.file_type()) else { continue };
        let Some(rel) = p.strip_prefix(root).ok().and_then(|r| r.to_str()) else { continue };
        if e.file_name().to_string_lossy().starts_with('.') || rel.contains(['\n', '\r', '\t', '\\']) || *left == 0 {
            continue;
        }
        if t.is_dir() {
            list(root, &p, out, left);
        } else if let (true, Ok(m)) = (t.is_file(), e.metadata()) {
            *left -= 1;
            *out += &format!("{}\t{}\t{rel}\n", m.len(), secs(&m));
        }
    }
}

fn serve(sock: std::net::TcpStream, cfg: Arc<rustls::ServerConfig>, key: &str, root: &Path) -> Result<(), String> {
    let e = |e: std::io::Error| e.to_string();
    sock.set_read_timeout(Some(Duration::from_secs(20))).map_err(e)?;
    sock.set_write_timeout(Some(Duration::from_secs(60))).map_err(e)?;
    let mut t: Tls = rustls::StreamOwned::new(rustls::ServerConnection::new(cfg).map_err(|e| e.to_string())?, sock);
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if t.read(&mut b).map_err(e)? == 0 || head.len() > 8192 {
            return Ok(());
        }
        head.push(b[0]);
    }
    let head = String::from_utf8_lossy(&head).to_string();
    let mut first = head.split_whitespace();
    let (verb, target) = (first.next().unwrap_or(""), first.next().unwrap_or("/"));
    let (path, q) = split(target);
    let arg = |k: &str| q.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str()).unwrap_or("");
    let given = head.lines().find_map(|l| l.split_once(':').filter(|(a, _)| a.eq_ignore_ascii_case("x-noxen-key")).map(|(_, v)| v.trim().to_string())).unwrap_or_default();
    if !same_key(&given, key) {
        WRONG.fetch_add(1, Ordering::Relaxed);
        return answer(&mut t, "403 Forbidden", "text/plain", b"").map_err(e);
    }
    let len: u64 = head.lines().find_map(|l| l.split_once(':').filter(|(a, _)| a.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse().ok())).unwrap_or(0);
    let at = place(root, arg("p"));
    match (verb, path.as_str(), at) {
        ("GET", "/list", _) => {
            let mut s = String::new();
            // the folder itself gone (a memory that is not mounted) is not "every file was removed"
            if !root.is_dir() {
                return answer(&mut t, "503 Not There", "text/plain", b"").map_err(e);
            }
            list(root, root, &mut s, &mut 20_000);
            answer(&mut t, "200 OK", "text/plain; charset=utf-8", s.as_bytes()).map_err(e)
        }
        ("GET", "/get", Some(p)) if p.is_file() => send_file(&mut t, &p).map_err(e),
        ("POST", "/put", Some(p)) => {
            let dir = p.parent().unwrap_or(root).to_path_buf();
            std::fs::create_dir_all(&dir).map_err(e)?;
            if crate::files::disk_usage(&dir).is_some_and(|(used, total)| total.saturating_sub(used) < len + 512 * 1024 * 1024) {
                return answer(&mut t, "507 Insufficient Storage", "text/plain", b"").map_err(e);
            }
            let tmp = dir.join(format!(".sync-{}.part", p.file_name().unwrap_or_default().to_string_lossy()));
            let when = UNIX_EPOCH + Duration::from_secs(arg("t").parse().unwrap_or(0));
            let done = std::fs::File::create(&tmp).and_then(|mut f| {
                let n = std::io::copy(&mut (&mut t).take(len), &mut f)?;
                f.set_modified(when)?;
                f.sync_all()?;
                Ok(n)
            });
            // whole, or not at all; one that changed here meanwhile waits for the next round
            let same = p.metadata().map(|m| secs(&m)).unwrap_or(0) == arg("was").parse().unwrap_or(0);
            // the version it had here waits in Recently deleted
            if !done.is_ok_and(|n| n == len) || !same || (p.exists() && (!p.is_file() || crate::trash::put(&p).is_none())) || std::fs::rename(&tmp, &p).is_err() {
                let _ = std::fs::remove_file(&tmp);
                return answer(&mut t, "409 Conflict", "text/plain", b"").map_err(e);
            }
            answer(&mut t, "200 OK", "text/plain", b"ok").map_err(e)
        }
        // removed on the computer: the bin here
        ("POST", "/bin", Some(p)) if p.is_file() && secs(&p.metadata().map_err(e)?) == arg("was").parse().unwrap_or(0) => {
            let ok = crate::trash::put(&p).is_some();
            answer(&mut t, if ok { "200 OK" } else { "409 Conflict" }, "text/plain", b"").map_err(e)
        }
        _ => answer(&mut t, "404 Not Found", "text/plain", b"").map_err(e),
    }
}

fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3)
        .flat_map(|c| {
            let n = u32::from(c[0]) << 16 | u32::from(*c.get(1).unwrap_or(&0)) << 8 | u32::from(*c.get(2).unwrap_or(&0));
            (0..4).map(move |i| if i <= c.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' })
        })
        .collect()
}

/// The tablet's certificate, as curl wants to hear of it: the hash of its key
fn pin() -> Option<String> {
    use ring::signature::KeyPair;
    let der = std::fs::read(crate::cast::data_dir().join("key.der")).ok()?;
    let rng = ring::rand::SystemRandom::new();
    let k = ring::signature::EcdsaKeyPair::from_pkcs8(&ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING, &der, &rng).ok()?;
    // what stands before the point of a P-256 key in a certificate
    let mut spki = b"\x30\x59\x30\x13\x06\x07\x2a\x86\x48\xce\x3d\x02\x01\x06\x08\x2a\x86\x48\xce\x3d\x03\x01\x07\x03\x42\x00".to_vec();
    spki.extend_from_slice(k.public_key().as_ref());
    Some(format!("sha256//{}", base64(ring::digest::digest(&ring::digest::SHA256, &spki).as_ref())))
}

/// The file for the computer. None while the switch is off
pub fn program(ip: &str) -> Option<String> {
    ON.load(Ordering::Relaxed).then_some(())?;
    let (key, pin) = (key()?, pin()?);
    Some(made(ip, PORT, &key, &pin))
}

fn made(ip: &str, port: u16, key: &str, pin: &str) -> String {
    include_str!("pcsync.cmd").replace("\r\n", "\n").replace("@IP@", ip).replace("@PORT@", &port.to_string()).replace("@KEY@", key).replace("@PIN@", pin).replace('\n', "\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_its_folder() {
        let r = std::env::temp_dir().join(format!("noxen-pcsync-{}", std::process::id()));
        std::fs::create_dir_all(r.join("a/.git")).unwrap();
        std::fs::write(r.join("a/x.txt"), "12345").unwrap();
        std::fs::write(r.join("a/.git/config"), "no").unwrap();
        assert_eq!(place(&r, "a/x.txt"), Some(r.join("a/x.txt")));
        assert!(place(&r, "new/deep/file").is_some());
        for bad in ["", "../x", "a/../../x", "/etc/passwd", ".ssh/x", "a/.git/config", "a\\b", "a\nb"] {
            assert!(place(&r, bad).is_none(), "{bad:?}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", r.join("out")).unwrap();
            assert!(place(&r, "out/passwd").is_none() && place(&r, "out").is_none());
        }
        let mut s = String::new();
        list(&r, &r, &mut s, &mut 100);
        let l: Vec<&str> = s.lines().collect();
        assert_eq!(l.len(), 1);
        assert!(l[0].starts_with("5\t") && l[0].ends_with("\ta/x.txt"));
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn base64_as_everyone_writes_it() {
        assert_eq!([&b"M"[..], b"Ma", b"Man", b"\xff\xfe\xfd\xfc"].map(base64), ["TQ==", "TWE=", "TWFu", "//79/A=="]);
    }

    /// For a trial with the real file on a computer: NOXEN_SYNC_TRY=FOLDER
    /// serves FOLDER/tablet for two minutes and leaves FOLDER/sync.cmd
    #[test]
    fn a_trial_with_a_computer() {
        let Some(d) = std::env::var_os("NOXEN_SYNC_TRY").map(PathBuf::from) else { return };
        let tls = Arc::new(crate::cast::tls_config().unwrap());
        std::fs::create_dir_all(d.join("tablet")).unwrap();
        std::fs::write(d.join("sync.cmd"), made("127.0.0.1", 18445, "0123456789abcdef0123456789abcdef", &pin().unwrap())).unwrap();
        let l = TcpListener::bind("0.0.0.0:18445").unwrap();
        std::thread::spawn(move || listen(l, tls, "0123456789abcdef0123456789abcdef".into(), d.join("tablet"), || true));
        std::thread::sleep(Duration::from_secs(120));
    }
}
