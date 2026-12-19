//! Face unlock (NOXEN): the front camera on the lock screen, the frames to a
//! small OpenCV helper (/usr/libexec/cheip/noxen-face) that finds a face and
//! compares it with the one saved at set-up. A match opens the padlock: the
//! next swipe up skips the PIN. Less safe than the PIN (a good photo can fool
//! one camera), so the PIN always works and Settings says so.
//!
//! The camera and the helper run only while the lock screen looks (a few
//! seconds after the screen comes on), on a thread of their own.
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::camera::{self, CamInfo, Preview};

const SCRIPT: &str = "/usr/libexec/cheip/noxen-face";
const MODEL: &str = "/usr/share/noxen-face/face_recognition_sface_2021dec_int8.onnx";

/// A new look (or stop) makes the one running give up
static GEN: AtomicU64 = AtomicU64::new(0);

fn front() -> Option<CamInfo> {
    camera::list().into_iter().find(|c| c.front)
}

/// The helper, its models and a front camera are there
pub fn available() -> bool {
    Path::new(SCRIPT).exists() && Path::new(MODEL).exists() && front().is_some()
}

fn face_file() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/tmp".into());
    home.join(".local/share/cheip/face.npy")
}

pub fn enrolled() -> bool {
    face_file().exists()
}

pub fn forget() {
    let _ = std::fs::remove_file(face_file());
}

fn run_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(|| "/tmp".into())
}

/// The camera stops looking (the screen went off, the lock screen went)
pub fn stop() {
    GEN.fetch_add(1, Ordering::SeqCst);
}

struct Helper {
    child: Child,
    inp: ChildStdin,
    out: BufReader<ChildStdout>,
}

impl Helper {
    fn start() -> Option<Helper> {
        if let Some(d) = face_file().parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let mut child = Command::new(SCRIPT)
            .arg("serve")
            .arg(face_file())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let inp = child.stdin.take()?;
        let mut out = BufReader::new(child.stdout.take()?);
        let mut first = String::new();
        if out.read_line(&mut first).ok()? == 0 || first.trim() != "ready" {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        Some(Helper { child, inp, out })
    }
    fn ask(&mut self, line: &str) -> String {
        if writeln!(self.inp, "{line}").is_err() {
            return String::new();
        }
        let mut a = String::new();
        let _ = self.out.read_line(&mut a);
        a.trim().to_string()
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A frame as PPM at half size (320x240 from the 640x480 preview): enough
/// for a face at arm's length, four times less for the helper to read
fn write_ppm(path: &Path, w: u32, h: u32, rgba: &[u8]) -> bool {
    let (ow, oh) = (w / 2, h / 2);
    let mut out = Vec::with_capacity((ow * oh * 3) as usize + 20);
    out.extend_from_slice(format!("P6\n{ow} {oh}\n255\n").as_bytes());
    for y in 0..oh {
        let row = ((y * 2) * w) as usize * 4;
        for x in 0..ow {
            let i = row + (x * 2) as usize * 4;
            if i + 2 < rgba.len() {
                out.extend_from_slice(&rgba[i..i + 3]);
            } else {
                out.extend_from_slice(&[0, 0, 0]);
            }
        }
    }
    std::fs::write(path, out).is_ok()
}

/// The front camera running, its newest frame kept
fn camera_on(rot_ui: u32) -> Option<(Preview, Arc<Mutex<Option<(u32, u32, Vec<u8>)>>>)> {
    let cam = front()?;
    let latest: Arc<Mutex<Option<(u32, u32, Vec<u8>)>>> = Arc::new(Mutex::new(None));
    let l2 = latest.clone();
    let rot = (cam.rotation + 360 - rot_ui % 360) % 360;
    let p = Preview::start(&cam, rot, false, None, move |w, h, px| {
        if let Ok(mut l) = l2.lock() {
            *l = Some((w, h, px));
        }
    })
    .ok()?;
    Some((p, latest))
}

/// Looks for the saved face for at most `secs`; `done(true)` on a match, on
/// the UI thread, unless stopped meanwhile
pub fn scan(secs: u64, rot_ui: u32, done: impl FnOnce(bool) + Send + 'static) {
    let gen = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        let ok = look(gen, secs, rot_ui);
        let _ = slint::invoke_from_event_loop(move || {
            if GEN.load(Ordering::SeqCst) == gen {
                done(ok);
            }
        });
    });
}

fn look(gen: u64, secs: u64, rot_ui: u32) -> bool {
    if !enrolled() {
        return false;
    }
    let Some(mut helper) = Helper::start() else {
        eprintln!("face: the helper did not start");
        return false;
    };
    let Some((prev, latest)) = camera_on(rot_ui) else {
        eprintln!("face: the front camera did not start");
        return false;
    };
    let frame = run_dir().join("noxen-face.ppm");
    let end = Instant::now() + Duration::from_secs(secs);
    let mut ok = false;
    let mut tries = 0;
    while Instant::now() < end && GEN.load(Ordering::SeqCst) == gen {
        let f = latest.lock().ok().and_then(|mut l| l.take());
        let Some((w, h, px)) = f else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        if !write_ppm(&frame, w, h, &px) {
            break;
        }
        tries += 1;
        let a = helper.ask(&format!("check {}", frame.display()));
        if a.starts_with("yes") {
            eprintln!("face: recognised ({a}) after {tries} frames");
            ok = true;
            break;
        }
    }
    prev.finish();
    let _ = std::fs::remove_file(&frame);
    if !ok {
        eprintln!("face: not recognised in {tries} frames");
    }
    ok
}

/// Set-up: about three seconds of frames, the face saved from the ones where
/// one shows. `done(true)` when saved
pub fn enroll(rot_ui: u32, done: impl FnOnce(bool) + Send + 'static) {
    let gen = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        let ok = (|| {
            let mut helper = Helper::start()?;
            let (prev, latest) = camera_on(rot_ui)?;
            // the exposure settles first
            std::thread::sleep(Duration::from_millis(900));
            let mut files = Vec::new();
            let end = Instant::now() + Duration::from_secs(4);
            while files.len() < 6 && Instant::now() < end && GEN.load(Ordering::SeqCst) == gen {
                let f = latest.lock().ok().and_then(|mut l| l.take());
                let Some((w, h, px)) = f else {
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                };
                let p = run_dir().join(format!("noxen-face-{}.ppm", files.len()));
                if write_ppm(&p, w, h, &px) {
                    files.push(p);
                }
                std::thread::sleep(Duration::from_millis(350));
            }
            prev.finish();
            let list: Vec<String> = files.iter().map(|p| p.display().to_string()).collect();
            let a = helper.ask(&format!("enroll {}", list.join(" ")));
            for p in &files {
                let _ = std::fs::remove_file(p);
            }
            eprintln!("face: set-up answered \"{a}\"");
            Some(a.starts_with("ok"))
        })()
        .unwrap_or(false);
        let _ = slint::invoke_from_event_loop(move || done(ok));
    });
}
