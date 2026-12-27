//! The eyes of the camera app: a small OpenCV helper (noxen_eye.py, built into
//! the shell) that finds codes, faces and sheets of paper in the preview and
//! makes flat pages. It runs only while the camera app is open.
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::Mutex;

const CODE: &str = include_str!("noxen_eye.py");

/// Everything 0..1 of the picture as the screen shows it
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// None when it was not asked for
    pub code: Option<String>,
    pub faces: Option<Vec<[f32; 4]>>,
    pub page: Option<Option<[[f32; 2]; 4]>>,
}

type Done = Box<dyn FnOnce(Option<bool>) + Send>;
enum Job {
    /// width, height, grey pixels, degrees to turn, what to look for
    Look(u32, u32, Vec<u8>, u32, &'static str),
    /// a photo, the page to make, then whether a sheet was found (None: failed)
    Page(PathBuf, PathBuf, Done),
}

static LOOKS: Mutex<Option<SyncSender<Job>>> = Mutex::new(None);

pub fn parse(line: &str) -> Seen {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { return Seen::default() };
    let f = |v: &serde_json::Value| v.as_f64().unwrap_or(0.0) as f32;
    Seen {
        code: v["q"].as_str().map(str::to_string),
        faces: v["f"].as_array().map(|a| a.iter().filter(|r| r.as_array().is_some_and(|r| r.len() == 4)).map(|r| [f(&r[0]), f(&r[1]), f(&r[2]), f(&r[3])]).collect()),
        page: v["p"].as_array().map(|a| (a.len() == 4).then(|| std::array::from_fn(|i| [f(&a[i][0]), f(&a[i][1])]))),
    }
}

/// The grey of an RGBA frame: its green, near enough and free
pub fn grey(rgba: &[u8]) -> Vec<u8> {
    rgba.chunks_exact(4).map(|p| p[1]).collect()
}

fn run_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

fn start() -> Option<(Child, std::process::ChildStdin, BufReader<std::process::ChildStdout>)> {
    let p = run_dir().join("noxen-eye.py");
    std::fs::write(&p, CODE).ok()?;
    let mut c = Command::new("nice").args(["-n", "5", "python3", "-I"]).arg(&p).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let (i, mut o) = (c.stdin.take()?, BufReader::new(c.stdout.take()?));
    let mut l = String::new();
    if o.read_line(&mut l).is_err() || l.trim() != "ready" {
        let _ = c.kill();
        let _ = c.wait();
        eprintln!("camera: the vision helper did not start");
        return None;
    }
    Some((c, i, o))
}

fn work(rx: Receiver<Job>, seen: impl Fn(Seen)) {
    let mut h = start();
    let raw = run_dir().join("noxen-eye.raw");
    for job in rx {
        let line = match &job {
            Job::Look(w, hh, px, turn, what) => {
                if h.is_none() || std::fs::write(&raw, px).is_err() {
                    continue;
                }
                format!("look\t{}\t{w}\t{hh}\t{turn}\t{what}", raw.display())
            }
            Job::Page(src, dst, _) => format!("page\t{}\t{}", src.display(), dst.display()),
        };
        let mut a = String::new();
        if let Some((_, i, o)) = h.as_mut() {
            if writeln!(i, "{line}").is_err() || o.read_line(&mut a).unwrap_or(0) == 0 {
                // it died: looks end here, pages are kept as they are
                if let Some((mut c, _, _)) = h.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            }
        }
        match job {
            Job::Look(..) => seen(parse(&a)),
            Job::Page(_, _, done) => {
                let v: serde_json::Value = serde_json::from_str(&a).unwrap_or_default();
                done((v["ok"] == true).then(|| v["found"] == true));
            }
        }
    }
    if let Some((mut c, i, _)) = h {
        drop(i);
        let _ = c.kill();
        let _ = c.wait();
    }
    let _ = std::fs::remove_file(&raw);
}

/// The helper starts (a second and a half on its own thread); `seen` is called
/// on that thread for each look
pub fn open(seen: impl Fn(Seen) + Send + 'static) {
    let Ok(mut l) = LOOKS.lock() else { return };
    if l.is_some() {
        return;
    }
    let (tx, rx) = sync_channel(2);
    if std::thread::Builder::new().name("eye".into()).spawn(move || work(rx, seen)).is_ok() {
        *l = Some(tx);
    }
}

/// Ends after the page it is making, if any
pub fn close() {
    if let Ok(mut l) = LOOKS.lock() {
        l.take();
    }
}

/// Dropped when it still looks at the ones before
pub fn look(w: u32, h: u32, px: Vec<u8>, turn: u32, what: &'static str) {
    if let Some(tx) = LOOKS.lock().ok().and_then(|l| l.clone()) {
        let _ = tx.try_send(Job::Look(w, h, px, turn, what));
    }
}

/// Never on the interface thread: it may wait for a look to end
pub fn page(src: &Path, dst: &Path, done: impl FnOnce(Option<bool>) + Send + 'static) {
    let mut job = Job::Page(src.into(), dst.into(), Box::new(done));
    for _ in 0..100 {
        let Some(tx) = LOOKS.lock().ok().and_then(|l| l.clone()) else { break };
        match tx.try_send(job) {
            Ok(()) => return,
            Err(TrySendError::Full(j)) => job = j,
            Err(TrySendError::Disconnected(j)) => {
                job = j;
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    if let Job::Page(_, _, done) = job {
        done(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_answer_is_read() {
        let s = parse(r#"{"q":"hi","f":[[0.1,0.2,0.3,0.4]],"p":[[0,0],[1,0],[1,1],[0,0.5]]}"#);
        assert_eq!(s.code.as_deref(), Some("hi"));
        assert_eq!(s.faces.unwrap(), vec![[0.1, 0.2, 0.3, 0.4]]);
        assert_eq!(s.page.unwrap().unwrap()[3], [0.0, 0.5]);
        assert_eq!(parse(r#"{"p":[]}"#).page, Some(None));
        assert_eq!(parse(""), Seen::default());
        assert_eq!(parse(r#"{"error":"x"}"#), Seen::default());
    }
}
