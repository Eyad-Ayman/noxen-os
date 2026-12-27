//! A page of the tablet for a phone or a computer on the same Wi-Fi: files
//! both ways, the clipboard, the music, and the screen itself when allowed.
//! Opened by a QR code; the code holds a key made each time, nothing goes
//! through the internet. It closes by itself after half an hour unused.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use slint::ComponentHandle;

use crate::controller::{self, ui_handle};
use crate::{AppWindow, ScreenId, Shell, Sys};

const PORT: u16 = 8444;
/// Half an hour with no visit
const IDLE: i64 = 1800;
/// Wrong keys before it closes: someone is guessing
const GUESSES: u32 = 20;

static GEN: AtomicU32 = AtomicU32::new(0);
static ON: AtomicBool = AtomicBool::new(false);
static SEEN: AtomicI64 = AtomicI64::new(0);
static WRONG: AtomicU32 = AtomicU32::new(0);
static BUSY: AtomicU32 = AtomicU32::new(0);
static CONTROL: AtomicBool = AtomicBool::new(false);
/// Only these files (Send to a phone); empty: the whole page
static ONLY: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Files sent to the computer that has the page open; it asks for them
static OUT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
/// When the page last asked: the computer is there
static THERE: AtomicI64 = AtomicI64::new(0);

/// A device has the page open right now
pub fn there() -> bool {
    running() && now() - THERE.load(Ordering::Relaxed) < 15
}

/// To the computer's downloads, by itself
pub fn send(p: PathBuf) {
    let mut o = OUT.lock().unwrap_or_else(|e| e.into_inner());
    o.push(p);
}

pub fn running() -> bool {
    ON.load(Ordering::Relaxed)
}

/// May the computer see and touch the screen
pub fn set_control(on: bool) {
    CONTROL.store(on, Ordering::Relaxed);
}

pub fn stop() {
    GEN.fetch_add(1, Ordering::Relaxed);
    if ON.swap(false, Ordering::Relaxed) {
        crate::bg(|| {
            crate::system::helper(&["cast", "link-close"]);
        });
    }
}

fn new_key() -> Option<String> {
    let mut b = [0u8; 12];
    getrandom::getrandom(&mut b).ok()?;
    Some(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Starts it; the address to show as a QR code. Not on the interface's thread
pub fn start(only: Vec<PathBuf>) -> Result<String, String> {
    let ip = crate::cast::my_ip().ok_or("Connect to a Wi-Fi network first")?;
    let key = new_key().ok_or("No random numbers from the system")?;
    let tls = Arc::new(crate::cast::tls_config()?);
    let gen = GEN.fetch_add(1, Ordering::Relaxed) + 1;
    // the one before lets go of the port within a quarter of a second
    let mut tries = 0;
    let listener = loop {
        match TcpListener::bind(("0.0.0.0", PORT)) {
            Ok(l) => break l,
            Err(_) if tries < 8 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(150));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    if !crate::system::helper(&["cast", "link-open"]) {
        eprintln!("link: the firewall did not open port {PORT}");
    }
    *ONLY.lock().unwrap_or_else(|e| e.into_inner()) = only;
    OUT.lock().unwrap_or_else(|e| e.into_inner()).clear();
    THERE.store(0, Ordering::Relaxed);
    WRONG.store(0, Ordering::Relaxed);
    SEEN.store(now(), Ordering::Relaxed);
    ON.store(true, Ordering::Relaxed);
    let url = format!("https://{ip}:{PORT}/?k={key}");
    std::thread::spawn(move || {
        while GEN.load(Ordering::Relaxed) == gen {
            if now() - SEEN.load(Ordering::Relaxed) > IDLE || WRONG.load(Ordering::Relaxed) >= GUESSES {
                stop();
                controller::toast_any("The link with the other device is closed");
                break;
            }
            match listener.accept() {
                Ok((s, _)) if BUSY.load(Ordering::Relaxed) < 8 => {
                    BUSY.fetch_add(1, Ordering::Relaxed);
                    let _ = s.set_nonblocking(false);
                    let (tls, key) = (tls.clone(), key.clone());
                    std::thread::spawn(move || {
                        let _ = serve(s, tls, &key);
                        BUSY.fetch_sub(1, Ordering::Relaxed);
                    });
                }
                Ok(_) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(120)),
            }
        }
    });
    Ok(url)
}

fn now() -> i64 {
    chrono::Local::now().timestamp()
}

/// "/get?k=1&p=a%20b" -> ("/get", [("k","1"),("p","a b")])
pub(crate) fn split(target: &str) -> (String, Vec<(String, String)>) {
    let (path, q) = target.split_once('?').unwrap_or((target, ""));
    let un = |t: &str| percent_encoding::percent_decode_str(&t.replace('+', " ")).decode_utf8_lossy().to_string();
    (path.to_string(), q.split('&').filter_map(|p| p.split_once('=')).map(|(a, b)| (a.to_string(), un(b))).collect())
}

/// A place the page may show: in the home, not hidden, not outside by ".."
/// or a link
fn place(home: &Path, rel: &str) -> Option<PathBuf> {
    let home = home.canonicalize().ok()?;
    let p = home.join(rel.trim_start_matches('/')).canonicalize().ok()?;
    let inside = p.strip_prefix(&home).ok()?;
    (!inside.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.'))).then_some(p)
}

/// A name with no folder in it and nothing hidden
fn clean_name(t: &str) -> Option<String> {
    let n = t.rsplit(['/', '\\']).next()?.trim();
    let n: String = n.chars().filter(|c| !c.is_control()).take(120).collect();
    (!n.is_empty() && !n.starts_with('.')).then_some(n)
}

/// Every byte is looked at, so the time says nothing about the key
pub(crate) fn same_key(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

pub(crate) type Tls = rustls::StreamOwned<rustls::ServerConnection, TcpStream>;

pub(crate) fn answer(t: &mut Tls, code: &str, kind: &str, body: &[u8]) -> std::io::Result<()> {
    write!(t, "HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n", body.len())?;
    t.write_all(body)?;
    t.flush()
}

pub(crate) fn send_file(t: &mut Tls, p: &Path) -> std::io::Result<()> {
    let mut f = std::fs::File::open(p)?;
    let len = f.metadata()?.len();
    let name = percent_encoding::utf8_percent_encode(&p.file_name().unwrap_or_default().to_string_lossy(), percent_encoding::NON_ALPHANUMERIC).to_string();
    write!(t, "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {len}\r\nContent-Disposition: attachment; filename*=UTF-8''{name}\r\nConnection: close\r\n\r\n")?;
    std::io::copy(&mut f, t)?;
    t.flush()
}

/// Asks the interface for something, two seconds at most
fn ask<T: Send + 'static>(f: impl FnOnce(&AppWindow) -> Option<T> + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    slint::invoke_from_event_loop(move || {
        let _ = tx.send(ui_handle().and_then(|ui| f(&ui)));
    })
    .ok()?;
    rx.recv_timeout(Duration::from_secs(2)).ok().flatten()
}

fn locked(ui: &AppWindow) -> bool {
    ui.global::<Shell>().get_screen() == ScreenId::Lock || ui.global::<Shell>().get_screen_off()
}

fn serve(sock: TcpStream, cfg: Arc<rustls::ServerConfig>, key: &str) -> Result<(), String> {
    let _ = sock.set_read_timeout(Some(Duration::from_secs(20)));
    let _ = sock.set_write_timeout(Some(Duration::from_secs(60)));
    let conn = rustls::ServerConnection::new(cfg).map_err(|e| e.to_string())?;
    let mut t = rustls::StreamOwned::new(conn, sock);
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if t.read(&mut b).map_err(|e| e.to_string())? == 0 || head.len() > 8192 {
            return Ok(());
        }
        head.push(b[0]);
    }
    let head = String::from_utf8_lossy(&head).to_string();
    let mut first = head.split_whitespace();
    let (verb, target) = (first.next().unwrap_or(""), first.next().unwrap_or("/"));
    let (path, q) = split(target);
    let arg = |k: &str| q.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str()).unwrap_or("");
    let len: u64 = head.lines().find_map(|l| l.split_once(':').filter(|(a, _)| a.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse().ok())).unwrap_or(0);
    let e = |e: std::io::Error| e.to_string();
    // the icon a browser asks for by itself is no guess
    if path == "/favicon.ico" {
        return answer(&mut t, "404 Not Found", "text/plain", b"").map_err(e);
    }
    if !same_key(arg("k"), key) {
        WRONG.fetch_add(1, Ordering::Relaxed);
        return answer(&mut t, "403 Forbidden", "text/plain", b"Scan the code on the tablet again").map_err(e);
    }
    SEEN.store(now(), Ordering::Relaxed);
    let home = crate::files::home();
    let only = ONLY.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let no = |t: &mut Tls| answer(t, "404 Not Found", "text/plain", b"Not there").map_err(|e| e.to_string());
    if !only.is_empty() {
        // files chosen by hand: these and nothing else
        return match path.as_str() {
            "/" => {
                let rows: String = only.iter().enumerate().map(|(i, p)| format!("<a class=r href=\"/get?k={key}&i={i}\">{}</a>", html(&p.file_name().unwrap_or_default().to_string_lossy()))).collect();
                answer(&mut t, "200 OK", "text/html; charset=utf-8", FILES.replace("ROWS", &rows).as_bytes()).map_err(e)
            }
            "/get" => match arg("i").parse::<usize>().ok().and_then(|i| only.get(i)) {
                Some(p) => send_file(&mut t, p).map_err(e),
                None => no(&mut t),
            },
            _ => no(&mut t),
        };
    }
    match (verb, path.as_str()) {
        ("GET", "/") => answer(&mut t, "200 OK", "text/html; charset=utf-8", PAGE.as_bytes()).map_err(e),
        // the program that keeps "Computer" the same on that computer
        ("GET", "/sync") => match crate::cast::my_ip().and_then(|ip| crate::pcsync::program(&ip)) {
            Some(s) => {
                write!(t, "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nContent-Disposition: attachment; filename=\"NOXEN sync.cmd\"\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", s.len()).map_err(e)?;
                t.write_all(s.as_bytes()).and_then(|_| t.flush()).map_err(e)
            }
            None => answer(&mut t, "409 Conflict", "text/plain", b"").map_err(e),
        },
        ("GET", "/list") => {
            let Some(d) = place(&home, arg("d")) else { return no(&mut t) };
            let v: Vec<serde_json::Value> = crate::files::list(&d, false).into_iter().map(|f| serde_json::json!({ "n": f.name, "d": f.kind == crate::files::Kind::Dir, "s": crate::files::human_size(f.size) })).collect();
            answer(&mut t, "200 OK", "application/json", serde_json::Value::from(v).to_string().as_bytes()).map_err(e)
        }
        ("GET", "/get") => match place(&home, arg("p")).filter(|p| p.is_file()) {
            Some(p) => send_file(&mut t, &p).map_err(e),
            None => no(&mut t),
        },
        ("POST", "/put") => {
            let dir = if arg("d").is_empty() { Some(home.join("Downloads")) } else { place(&home, arg("d")) };
            let (Some(dir), Some(name)) = (dir.filter(|d| d.is_dir()), clean_name(arg("n"))) else { return no(&mut t) };
            // half a gigabyte stays free: a full storage stops everything
            if crate::files::disk_usage(&dir).is_some_and(|(used, total)| total.saturating_sub(used) < len + 512 * 1024 * 1024) {
                return answer(&mut t, "507 Insufficient Storage", "text/plain", b"Not enough room on the tablet").map_err(e);
            }
            let tmp = dir.join(format!(".{name}.part"));
            let got = std::fs::File::create(&tmp).and_then(|mut f| std::io::copy(&mut (&mut t).take(len), &mut f)).unwrap_or(0);
            if got != len || std::fs::rename(&tmp, crate::files::free_name(&dir, &name)).is_err() {
                let _ = std::fs::remove_file(&tmp);
                return answer(&mut t, "500 Error", "text/plain", b"It did not arrive whole").map_err(e);
            }
            controller::toast_any(&format!("{}: {name}", crate::i18n::tr("Received")));
            answer(&mut t, "200 OK", "text/plain", b"ok").map_err(e)
        }
        ("GET", "/clip") => {
            let c = ask(|ui| if locked(ui) { None } else { controller::clip_latest() }).unwrap_or_default();
            answer(&mut t, "200 OK", "text/plain; charset=utf-8", c.as_bytes()).map_err(e)
        }
        ("POST", "/clip") => {
            let mut b = Vec::new();
            (&mut t).take(len.min(65_536)).read_to_end(&mut b).map_err(e)?;
            let text = String::from_utf8_lossy(&b).to_string();
            let _ = slint::invoke_from_event_loop(move || controller::clip_copied(&text));
            answer(&mut t, "200 OK", "text/plain", b"ok").map_err(e)
        }
        // how many files wait for this device
        ("GET", "/out") => {
            THERE.store(now(), Ordering::Relaxed);
            let v: Vec<String> = OUT.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|p| p.file_name().unwrap_or_default().to_string_lossy().to_string()).collect();
            answer(&mut t, "200 OK", "application/json", serde_json::Value::from(v).to_string().as_bytes()).map_err(e)
        }
        // the first of them, and it is off the list
        ("GET", "/take") => {
            let p = { let mut o = OUT.lock().unwrap_or_else(|e| e.into_inner()); if o.is_empty() { None } else { Some(o.remove(0)) } };
            match p.filter(|p| p.is_file()) {
                Some(p) => send_file(&mut t, &p).map_err(e),
                None => no(&mut t),
            }
        }
        // the page open on the computer goes on here
        ("POST", "/open") => {
            let mut b = Vec::new();
            (&mut t).take(len.min(4096)).read_to_end(&mut b).map_err(e)?;
            let text = String::from_utf8_lossy(&b).trim().to_string();
            let web = (text.starts_with("https://") || text.starts_with("http://")) && !text.contains(char::is_whitespace);
            let ok = web && ask(move |ui| { if locked(ui) { None } else { crate::ctl_wl::open_url(ui, &text); Some(true) } }).unwrap_or(false);
            answer(&mut t, if ok { "200 OK" } else { "403 Forbidden" }, "text/plain", b"").map_err(e)
        }
        // a picture for the reference board
        ("POST", "/board") => {
            let Some(name) = clean_name(arg("n")).filter(|n| [".jpg", ".jpeg", ".png", ".webp"].iter().any(|x| n.to_lowercase().ends_with(x))) else { return no(&mut t) };
            let dir = home.join("Pictures/Reference");
            if len > 64 * 1024 * 1024 || std::fs::create_dir_all(&dir).is_err() || crate::files::disk_usage(&dir).is_some_and(|(used, total)| total.saturating_sub(used) < len + 512 * 1024 * 1024) {
                return answer(&mut t, "507 Insufficient Storage", "text/plain", b"Not enough room on the tablet").map_err(e);
            }
            let (tmp, p) = (dir.join(format!(".{name}.part")), crate::files::free_name(&dir, &name));
            let got = std::fs::File::create(&tmp).and_then(|mut f| std::io::copy(&mut (&mut t).take(len), &mut f)).unwrap_or(0);
            if got != len || std::fs::rename(&tmp, &p).is_err() {
                let _ = std::fs::remove_file(&tmp);
                return answer(&mut t, "500 Error", "text/plain", b"It did not arrive whole").map_err(e);
            }
            // the small picture here, not on the interface's thread
            let th = crate::media::thumb_path(&p);
            let _ = crate::media::image_thumb(&p, &th, 240);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = ui_handle() {
                    crate::studio::from_computer(&ui, &p);
                }
            });
            answer(&mut t, "200 OK", "text/plain", b"ok").map_err(e)
        }
        ("POST", "/do") => {
            let what = arg("a").to_string();
            let ok = ask(move |ui| Some(act(ui, &what))).unwrap_or(false);
            answer(&mut t, if ok { "200 OK" } else { "403 Forbidden" }, "text/plain", b"").map_err(e)
        }
        ("GET", "/screen") => {
            if !CONTROL.load(Ordering::Relaxed) {
                return answer(&mut t, "403 Forbidden", "text/plain", b"off").map_err(e);
            }
            let shot = ask(|ui| {
                let hidden = ui.global::<Shell>().get_app_open() && crate::plus::no_picture(&ui.global::<Shell>().get_app_id());
                if locked(ui) || hidden { None } else { crate::ctl_wl::in_picture(ui); ui.window().take_snapshot().ok().map(|b| (b.width(), b.height(), b.as_bytes().to_vec())) }
            });
            let jpg = shot.and_then(|(w, h, px)| {
                let img = image::RgbaImage::from_raw(w, h, px)?;
                let small = image::DynamicImage::ImageRgba8(img).thumbnail(960, 960).to_rgb8();
                let mut out = Vec::new();
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 60).encode_image(&small).ok()?;
                Some(out)
            });
            match jpg {
                Some(j) => answer(&mut t, "200 OK", "image/jpeg", &j).map_err(e),
                None => answer(&mut t, "409 Conflict", "text/plain", b"locked").map_err(e),
            }
        }
        ("POST", "/tap") => {
            let (kind, x, y) = (arg("e").to_string(), arg("x").parse::<f32>().unwrap_or(-1.0), arg("y").parse::<f32>().unwrap_or(-1.0));
            let ok = CONTROL.load(Ordering::Relaxed) && ask(move |ui| Some(touch(ui, &kind, x, y))).unwrap_or(false);
            answer(&mut t, if ok { "200 OK" } else { "403 Forbidden" }, "text/plain", b"").map_err(e)
        }
        _ => no(&mut t),
    }
}

/// A finger of the page: x and y from 0 to 1 of the screen
fn touch(ui: &AppWindow, kind: &str, x: f32, y: f32) -> bool {
    use slint::platform::{PointerEventButton, WindowEvent};
    if locked(ui) || !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
        return false;
    }
    let s = ui.window().size().to_logical(ui.window().scale_factor());
    let position = slint::LogicalPosition::new(x * s.width, y * s.height);
    let button = PointerEventButton::Left;
    ui.window().dispatch_event(match kind {
        "d" => WindowEvent::PointerPressed { position, button },
        "u" => WindowEvent::PointerReleased { position, button },
        _ => WindowEvent::PointerMoved { position },
    });
    true
}

fn act(ui: &AppWindow, what: &str) -> bool {
    // finding the tablet works with the screen locked: that is when it is lost
    match what {
        "ring" => crate::plus::ring(true),
        "quiet" => crate::plus::ring(false),
        "play" | "next" | "prev" => crate::nx::run(what),
        "louder" | "softer" => {
            let sys = ui.global::<Sys>();
            sys.set_media_volume((sys.get_media_volume() + if what == "louder" { 0.1 } else { -0.1 }).clamp(0.0, 1.0));
            controller::apply_volumes(ui);
        }
        "home" | "back" | "recents" if !locked(ui) && CONTROL.load(Ordering::Relaxed) => crate::nx::run(what),
        _ => return false,
    }
    true
}

fn html(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

const FILES: &str = r#"<!doctype html><meta charset=utf-8><meta name=viewport content="width=device-width,initial-scale=1"><title>NOXEN OS</title>
<style>body{font:17px system-ui;margin:0;padding:24px;background:#f2f2f7;color:#111}@media(prefers-color-scheme:dark){body{background:#000;color:#eee}.r{background:#1c1c1e!important}}
.r{display:block;padding:16px;margin:8px 0;background:#fff;border-radius:14px;color:#0a84ff;text-decoration:none;overflow-wrap:anywhere}</style><h2>From the tablet</h2>ROWS"#;

const PAGE: &str = r#"<!doctype html><meta charset=utf-8><meta name=viewport content="width=device-width,initial-scale=1"><title>NOXEN OS</title>
<style>:root{--b:#f2f2f7;--c:#fff;--t:#111;--m:#6b6b70}@media(prefers-color-scheme:dark){:root{--b:#000;--c:#1c1c1e;--t:#eee;--m:#98989f}}
body{font:16px system-ui;margin:0 auto;max-width:760px;padding:20px;background:var(--b);color:var(--t)}h2{font-size:20px;margin:26px 0 8px}
.c{background:var(--c);border-radius:16px;padding:14px}.f{display:flex;padding:11px 4px;border-bottom:1px solid #8883;cursor:pointer;gap:12px}.f b{flex:1;font-weight:500;overflow-wrap:anywhere}.f span{color:var(--m)}
button{font:inherit;border:0;border-radius:12px;padding:10px 16px;margin:4px 4px 4px 0;background:#0a84ff;color:#fff;cursor:pointer}button.g{background:#8883;color:var(--t)}
textarea{width:100%;box-sizing:border-box;height:80px;font:inherit;border:0;border-radius:12px;padding:10px;background:var(--b);color:var(--t)}#s{width:100%;border-radius:12px;touch-action:none;user-select:none}#m{color:var(--m)}</style>
<h1>NOXEN OS</h1><div id=m></div>
<h2>Files <small id=w></small></h2><div class=c><button id=u>Send files to the tablet</button><button class=g id=up>Up</button><input id=i type=file multiple hidden><div id=l></div></div>
<h2>A folder on both</h2><div class=c><button id=sy>Get the program for Windows</button><p style="color:var(--m);margin:6px 0 0">While it runs, "NOXEN Tablet" on this computer and "Computer" on the tablet stay the same. It holds a key: give it to nobody</p></div>
<h2>Continue on the tablet</h2><div class=c><input id=ou placeholder=https:// style="width:100%;box-sizing:border-box;font:inherit;border:0;border-radius:12px;padding:10px;background:var(--b);color:var(--t)"><button id=ob>Open it there</button></div>
<h2>Reference board</h2><div class=c id=bd><button id=bb>Pictures to the board</button><input id=bi type=file accept="image/jpeg,image/png,image/webp" multiple hidden><p style="color:var(--m);margin:6px 0 0">Or drop pictures here. They land on one board in Studio</p></div>
<h2>Clipboard</h2><div class=c><textarea id=t></textarea><button id=cs>To the tablet</button><button class=g id=cg>From the tablet</button></div>
<h2>Tablet</h2><div class=c><button class=g data-a=prev>Previous</button><button class=g data-a=play>Play or pause</button><button class=g data-a=next>Next</button><button class=g data-a=softer>Softer</button><button class=g data-a=louder>Louder</button><button data-a=ring>Ring to find it</button><button class=g data-a=quiet>Stop ringing</button></div>
<h2>Screen</h2><div class=c><button id=v>Show the screen</button><button class=g data-a=back>Back</button><button class=g data-a=home>Home</button><button class=g data-a=recents>Recent apps</button><img id=s draggable=false hidden></div>
<script>
const $=i=>document.getElementById(i),k=new URLSearchParams(location.search).get('k'),u=(p,o={})=>p+'?'+new URLSearchParams({k,...o});let d='';
const say=t=>$('m').textContent=t;
async function list(){const r=await fetch(u('/list',{d}));if(!r.ok)return say('That folder is not there');$('w').textContent='/'+d;$('l').replaceChildren(...(await r.json()).map(f=>{const e=document.createElement('div');e.className='f';const b=document.createElement('b'),s=document.createElement('span');b.textContent=(f.d?'\u25B8 ':'')+f.n;s.textContent=f.d?'':f.s;e.append(b,s);const p=(d?d+'/':'')+f.n;e.onclick=()=>{if(f.d){d=p;list()}else location=u('/get',{p})};return e}))}
$('up').onclick=()=>{d=d.split('/').slice(0,-1).join('/');list()};$('u').onclick=()=>$('i').click();
$('i').onchange=async()=>{for(const f of $('i').files){say('Sending '+f.name);const r=await fetch(u('/put',{n:f.name,d}),{method:'POST',body:f});say(r.ok?f.name+' is on the tablet':await r.text())}$('i').value='';list()};
$('sy').onclick=async()=>{const r=await fetch(u('/sync'));if(!r.ok)return say('Turn it on first: on the tablet, Settings, NOXEN Tools, Phone and computer');location=u('/sync')};
$('cs').onclick=async()=>{await fetch(u('/clip'),{method:'POST',body:$('t').value});say('Copied on the tablet')};$('cg').onclick=async()=>{$('t').value=await(await fetch(u('/clip'))).text()};
$('ob').onclick=async()=>{const r=await fetch(u('/open'),{method:'POST',body:$('ou').value});say(r.ok?'Open on the tablet':'Unlock the tablet, and give a whole web address')};
const board=async l=>{for(const f of l){say('Sending '+f.name);const r=await fetch(u('/board',{n:f.name}),{method:'POST',body:f});say(r.ok?f.name+' is on the board':r.status==404?'JPEG, PNG or WebP pictures only':await r.text())}};
$('bb').onclick=()=>$('bi').click();$('bi').onchange=async()=>{await board($('bi').files);$('bi').value=''};
document.ondragover=e=>e.preventDefault();document.ondrop=e=>{e.preventDefault();if(e.target.closest('#bd'))board(e.dataTransfer.files)};
const out=async()=>{try{for(const n of await(await fetch(u('/out'))).json()){const r=await fetch(u('/take'));if(!r.ok)break;const a=document.createElement('a');a.href=URL.createObjectURL(await r.blob());a.download=n;a.click();setTimeout(()=>URL.revokeObjectURL(a.href),60000);say(n+' came from the tablet')}}catch(e){}setTimeout(out,4000)};out();
document.querySelectorAll('[data-a]').forEach(b=>b.onclick=async()=>{const r=await fetch(u('/do',{a:b.dataset.a}),{method:'POST'});if(!r.ok)say('Unlock the tablet and allow control in Settings, NOXEN Tools')});
let on=false;const s=$('s');async function shot(){if(!on)return;const r=await fetch(u('/screen'));if(r.status==200){const o=s.src;s.src=URL.createObjectURL(await r.blob());s.hidden=false;if(o)URL.revokeObjectURL(o);setTimeout(shot,350)}else{say(r.status==409?'The tablet is locked':'Allow control in Settings, NOXEN Tools');setTimeout(shot,3000)}}
$('v').onclick=()=>{on=!on;$('v').textContent=on?'Hide the screen':'Show the screen';if(!on)s.hidden=true;shot()};
let q=Promise.resolve(),down=false,last=0;const tap=(e,v)=>{const b=s.getBoundingClientRect(),x=(v.clientX-b.left)/b.width,y=(v.clientY-b.top)/b.height;q=q.then(()=>fetch(u('/tap',{e,x,y}),{method:'POST'})).catch(()=>{})};
s.onpointerdown=v=>{down=true;s.setPointerCapture(v.pointerId);tap('d',v)};s.onpointermove=v=>{if(down&&Date.now()-last>60){last=Date.now();tap('m',v)}};s.onpointerup=v=>{down=false;tap('u',v)};
list();
</script>"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_in_the_home() {
        let root = std::env::temp_dir().join(format!("noxen-link-{}", std::process::id()));
        let home = root.join("home");
        std::fs::create_dir_all(home.join("Music")).unwrap();
        std::fs::create_dir_all(home.join(".config")).unwrap();
        std::fs::write(home.join(".config/keys"), "x").unwrap();
        std::fs::write(root.join("secret"), "x").unwrap();
        assert!(place(&home, "Music").is_some() && place(&home, "").is_some());
        for bad in ["../secret", "Music/../../secret", "/../secret", ".config", ".config/keys", "Music/../.config/keys", "nothing"] {
            assert!(place(&home, bad).is_none(), "{bad}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("secret"), home.join("link")).unwrap();
            assert!(place(&home, "link").is_none());
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn names_keys_and_addresses() {
        assert_eq!(clean_name("../../a.txt").as_deref(), Some("a.txt"));
        assert_eq!(clean_name("C:\\x\\b.jpg").as_deref(), Some("b.jpg"));
        assert!(clean_name("..").is_none() && clean_name(".profile").is_none() && clean_name("a/").is_none());
        assert!(same_key("abc", "abc") && !same_key("abc", "abd") && !same_key("", "abc"));
        let (p, q) = split("/get?k=1&p=a%20b%2Fc");
        assert_eq!((p.as_str(), q[1].1.as_str()), ("/get", "a b/c"));
        assert_eq!(html("<a \"b\">&"), "&lt;a &quot;b&quot;&gt;&amp;");
    }

    /// The whole way over TLS: the page with the key, nothing without it
    #[test]
    fn the_key_is_needed() {
        let Ok(cfg) = crate::cast::tls_config() else {
            eprintln!("no openssl here, skipped");
            return;
        };
        let cfg = Arc::new(cfg);
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let _ = serve(s, cfg.clone(), "0123");
            }
        });
        let get = |p: &str| {
            let o = std::process::Command::new("curl").args(["-sk", "-m", "8", "-o", "-", "-w", "\n%{http_code}", &format!("https://127.0.0.1:{port}{p}")]).output();
            o.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default()
        };
        let page = get("/?k=0123");
        if page.is_empty() {
            eprintln!("no curl here, skipped");
            return;
        }
        assert!(page.ends_with("200") && page.contains("NOXEN OS"));
        for p in ["/", "/?k=", "/?k=0124", "/list?d=", "/clip", "/get?p=Music"] {
            assert!(get(p).ends_with("403"), "{p}");
        }
        assert!(get("/get?k=0123&p=../../etc/passwd").ends_with("404"));
        // the screen is off until it is allowed
        assert!(get("/screen?k=0123").ends_with("403"));
    }
}
