//! Screen Cast: another device's screen on the tablet.
//!
//! - Android phone: scrcpy over Wireless debugging (adb pair, adb connect),
//!   its window like any Linux app's
//! - Laptop or computer: nothing to install there. The tablet serves a page
//!   over HTTPS (a certificate of its own, made once with openssl); the
//!   computer's Chrome or Edge shares its screen and sends pictures over a
//!   WebSocket, one at a time (the next one only after the tablet showed
//!   the last). A 4-digit code shown here keeps others out
//! - iPhone, iPad, Mac: UxPlay, an AirPlay receiver (Screen Mirroring)
//! - Windows (Win+K): miraclecast, a Miracast receiver over Wi-Fi Direct.
//!   Experimental: the Wi-Fi is taken over while it runs
//!
//! Everything stops when Stop is tapped or the app is closed; nothing runs
//! in the background otherwise.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use slint::ComponentHandle;

use crate::{AppWindow, CastG};

const PORT: u16 = 8443;

/// bumped by Stop: every running receiver ends
static GEN: AtomicU32 = AtomicU32::new(0);
static PC_ON: AtomicBool = AtomicBool::new(false);
/// processes started here (scrcpy, uxplay), to stop them
static CHILDREN: Mutex<Vec<std::process::Child>> = Mutex::new(Vec::new());

fn with_ui(f: impl FnOnce(&AppWindow) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = crate::controller::ui_handle() {
            f(&ui);
        }
    });
}

fn status(text: impl Into<String>) {
    let t: String = text.into();
    with_ui(move |ui| ui.global::<CastG>().set_status(t.into()));
}

fn has(prog: &str) -> bool {
    ["/usr/bin", "/usr/local/bin", "/bin", "/usr/sbin"].iter().any(|d| std::path::Path::new(d).join(prog).exists())
}

/// The tablet's address on the Wi-Fi (the computer opens it)
fn my_ip() -> Option<String> {
    // the route out says which address we use; no packet is sent
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip().to_string();
    (!ip.starts_with("0.") && ip != "172.16.42.1").then_some(ip)
}

fn data_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/tmp".into());
    home.join(".local/share/noxen/cast")
}

/// What is installed: Settings-free checks for the page
pub fn push(ui: &AppWindow) {
    let g = ui.global::<CastG>();
    g.set_has_phone(has("scrcpy") && has("adb"));
    g.set_has_airplay(has("uxplay"));
    g.set_has_miracast(has("miracle-wifid"));
    g.set_has_pc(has("openssl") || data_dir().join("cert.der").exists());
}

pub fn wire(ui: &AppWindow) {
    push(ui);
    let g = ui.global::<CastG>();
    let w = ui.as_weak();
    g.on_start(move |kind| {
        let Some(ui) = w.upgrade() else { return };
        start(&ui, kind.as_str());
    });
    let w = ui.as_weak();
    g.on_stop(move || {
        if let Some(ui) = w.upgrade() {
            stop(&ui);
        }
    });
    let w = ui.as_weak();
    g.on_pair(move || {
        if let Some(ui) = w.upgrade() {
            pair(&ui);
        }
    });
    let w = ui.as_weak();
    g.on_refresh(move || {
        if let Some(ui) = w.upgrade() {
            push(&ui);
            let g = ui.global::<CastG>();
            if g.get_running() == "" && !g.get_busy() {
                g.set_status("".into());
            }
        }
    });
    let w = ui.as_weak();
    g.on_install(move || {
        if let Some(ui) = w.upgrade() {
            install(&ui);
        }
    });
}

/// The app was closed: the computer's sharing stops (a phone or an iPhone
/// stays in its own window until Stop)
pub fn closed(ui: &AppWindow) {
    if ui.global::<CastG>().get_running() == "pc" {
        stop(ui);
    }
}

fn stop(ui: &AppWindow) {
    GEN.fetch_add(1, Ordering::Relaxed);
    PC_ON.store(false, Ordering::Relaxed);
    let kids: Vec<_> = std::mem::take(&mut *CHILDREN.lock().unwrap_or_else(|e| e.into_inner()));
    for mut c in kids {
        let _ = c.kill();
        let _ = c.wait();
    }
    let was = ui.global::<CastG>().get_running().to_string();
    let g = ui.global::<CastG>();
    g.set_running("".into());
    g.set_live(false);
    g.set_frame(slint::Image::default());
    g.set_status("".into());
    std::thread::spawn(move || {
        if was == "miracast" {
            crate::system::helper(&["cast", "miracast-stop"]);
        }
        crate::system::helper(&["cast", "close"]);
    });
    crate::wm::program_gone(ui, "cast:phone");
    crate::wm::program_gone(ui, "cast:airplay");
}

fn start(ui: &AppWindow, kind: &str) {
    if ui.global::<CastG>().get_running() != "" {
        stop(ui);
    }
    let g = ui.global::<CastG>();
    match kind {
        "pc" => start_pc(ui),
        "phone" => {
            let addr = g.get_phone_addr().trim().to_string();
            if !valid_addr(&addr) {
                g.set_status("Type the phone's address and port, like 192.168.1.20:37155".into());
                return;
            }
            g.set_running("phone".into());
            start_phone(ui, addr);
        }
        "airplay" => {
            g.set_running("airplay".into());
            start_airplay(ui);
        }
        "miracast" => {
            g.set_running("miracast".into());
            g.set_status("Starting Miracast. The Wi-Fi disconnects while it runs…".into());
            std::thread::spawn(|| {
                let ok = crate::system::helper(&["cast", "miracast-start"]);
                status(if ok {
                    "Ready: on the Windows PC press Win+K and choose NOXEN Tablet"
                } else {
                    "Miracast didn't start on this Wi-Fi chip. Use the laptop option instead"
                });
            });
        }
        _ => {}
    }
}

fn valid_addr(a: &str) -> bool {
    let Some((ip, port)) = a.rsplit_once(':') else { return false };
    ip.parse::<std::net::Ipv4Addr>().is_ok() && port.parse::<u16>().is_ok()
}

// ---- Android phone ----

/// Pair once with the code the phone shows (Wireless debugging > Pair device)
fn pair(ui: &AppWindow) {
    let g = ui.global::<CastG>();
    let addr = g.get_pair_addr().trim().to_string();
    let code = g.get_pair_code().trim().to_string();
    if !valid_addr(&addr) || code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
        g.set_status("Type the pairing address (IP:port) and the 6-digit code the phone shows".into());
        return;
    }
    g.set_status("Pairing…".into());
    std::thread::spawn(move || {
        let out = std::process::Command::new("adb").args(["pair", &addr, &code]).output();
        let ok = out.as_ref().map(|o| String::from_utf8_lossy(&o.stdout).contains("Successfully")).unwrap_or(false);
        status(if ok { "Paired. Now type the address on the Wireless debugging page and tap Show" } else { "Pairing failed: check the code and that both are on the same Wi-Fi" });
    });
}

fn start_phone(ui: &AppWindow, addr: String) {
    #[cfg(feature = "native")]
    {
        let Some((sock, rt)) = crate::ctl_wl::socket() else { return };
        ui.global::<CastG>().set_status("Connecting to the phone…".into());
        crate::wm::open_waiting(ui, "cast:phone", "Phone screen", "Connecting to the phone…");
        crate::ctl_wl::expect_extra("cast:phone");
        let gen = GEN.load(Ordering::Relaxed);
        std::thread::spawn(move || {
            let c = std::process::Command::new("adb").args(["connect", &addr]).output();
            let ok = c.as_ref().map(|o| String::from_utf8_lossy(&o.stdout).contains("connected")).unwrap_or(false);
            if !ok || GEN.load(Ordering::Relaxed) != gen {
                status("Couldn't reach the phone: pair it first, and keep Wireless debugging on");
                with_ui(|ui| {
                    ui.global::<CastG>().set_running("".into());
                    crate::wm::program_gone(ui, "cast:phone");
                });
                return;
            }
            // some phones' own encoders (MediaTek on Android 16) start but
            // send no picture: then Android's software encoder, remembered
            let soft = SOFT_ENC.load(Ordering::Relaxed);
            match spawn_scrcpy(&addr, &sock, &rt, soft) {
                Ok(c) => {
                    let pid = c.id();
                    CHILDREN.lock().unwrap_or_else(|e| e.into_inner()).push(c);
                    status("Showing the phone's screen. Tap Stop to end");
                    if !soft {
                        std::thread::sleep(std::time::Duration::from_secs(7));
                        with_ui(move |_| {
                            if GEN.load(Ordering::Relaxed) != gen || crate::ctl_wl::window_of("cast:phone").is_some() {
                                return;
                            }
                            // no picture yet: the phone's own encoder sends nothing
                            {
                                let mut ch = CHILDREN.lock().unwrap_or_else(|e| e.into_inner());
                                if let Some(i) = ch.iter().position(|c| c.id() == pid) {
                                    let mut c = ch.remove(i);
                                    let _ = c.kill();
                                    let _ = c.wait();
                                }
                            }
                            SOFT_ENC.store(true, Ordering::Relaxed);
                            match spawn_scrcpy(&addr, &sock, &rt, true) {
                                Ok(c) => {
                                    CHILDREN.lock().unwrap_or_else(|e| e.into_inner()).push(c);
                                    status("Showing the phone's screen. Tap Stop to end");
                                }
                                Err(_) => status("scrcpy didn't start"),
                            }
                        });
                    }
                }
                Err(_) => {
                    status("scrcpy didn't start");
                    with_ui(|ui| crate::wm::program_gone(ui, "cast:phone"));
                }
            }
        });
    }
}

/// the phone's own encoder sent no picture once: use Android's software one
#[cfg(feature = "native")]
static SOFT_ENC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(feature = "native")]
fn spawn_scrcpy(addr: &str, sock: &str, rt: &str, soft: bool) -> std::io::Result<std::process::Child> {
    // drawn by the Mali (GLES: plain OpenGL would be the CPU). The tablet
    // decodes 1600 px at 300+ fps; the Wi-Fi is what is slow: from a phone's
    // 2.4 GHz hotspot it carried 11.6 Mbit/s with 25-80 ms pings, so 6 Mbit/s
    // video lagged. 1024 px at 3 Mbit/s fits with room to spare
    let mut a: Vec<&str> = vec!["-s", addr, "--window-title=Phone screen", "--stay-awake", "--render-driver=opengles2"];
    if soft {
        a.extend(["--video-encoder=c2.android.avc.encoder", "--max-size=800", "--video-bit-rate=2M", "--max-fps=30"]);
    } else {
        a.extend(["--max-size=1024", "--video-bit-rate=3M", "--max-fps=30"]);
    }
    std::process::Command::new("scrcpy")
        .args(a)
        .env("WAYLAND_DISPLAY", sock)
        .env("XDG_RUNTIME_DIR", rt)
        .env("SDL_VIDEODRIVER", "wayland")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
}

// ---- iPhone, iPad, Mac (AirPlay) ----

fn start_airplay(ui: &AppWindow) {
    #[cfg(feature = "native")]
    {
        let Some((sock, rt)) = crate::ctl_wl::socket() else { return };
        ui.global::<CastG>().set_status("Starting AirPlay…".into());
        crate::wm::open_waiting(ui, "cast:airplay", "iPhone screen", "Waiting: on the iPhone open Control Center, Screen Mirroring, NOXEN Tablet");
        crate::ctl_wl::expect_extra("cast:airplay");
        let gen = GEN.load(Ordering::Relaxed);
        std::thread::spawn(move || {
            // mDNS (so the iPhone finds the tablet) and the AirPlay ports
            crate::system::helper(&["cast", "airplay-open"]);
            if GEN.load(Ordering::Relaxed) != gen {
                return;
            }
            // fixed ports (-p): the ones the helper opened
            let child = std::process::Command::new("uxplay")
                .args(["-n", "NOXEN Tablet", "-nh", "-p", "-vs", "waylandsink", "-as", "pulsesink", "-fps", "30"])
                .env("WAYLAND_DISPLAY", &sock)
                .env("XDG_RUNTIME_DIR", &rt)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
            match child {
                Ok(c) => {
                    CHILDREN.lock().unwrap_or_else(|e| e.into_inner()).push(c);
                    status("Ready: on the iPhone open Control Center, Screen Mirroring, NOXEN Tablet");
                }
                Err(_) => status("UxPlay didn't start"),
            }
        });
    }
}

// ---- laptop or computer (the browser shares its screen) ----

fn pin() -> String {
    let mut b = [0u8; 2];
    #[cfg(feature = "native")]
    let _ = getrandom::getrandom(&mut b);
    format!("{:04}", u16::from_le_bytes(b) % 10000)
}

fn start_pc(ui: &AppWindow) {
    let g = ui.global::<CastG>();
    let Some(ip) = my_ip() else {
        g.set_status("Connect the tablet to Wi-Fi first (the computer must be on the same one)".into());
        return;
    };
    let code = pin();
    g.set_pc_url(format!("https://{ip}:{PORT}").into());
    g.set_pc_code(code.clone().into());
    g.set_running("pc".into());
    g.set_status("Getting ready…".into());
    let gen = GEN.load(Ordering::Relaxed);
    PC_ON.store(true, Ordering::Relaxed);
    std::thread::spawn(move || {
        crate::system::helper(&["cast", "pc-open"]);
        let cfg = match tls_config() {
            Ok(c) => Arc::new(c),
            Err(e) => {
                status(format!("Couldn't start: {e}"));
                return;
            }
        };
        let listener = match TcpListener::bind(("0.0.0.0", PORT)) {
            Ok(l) => l,
            Err(e) => {
                status(format!("Couldn't start: {e}"));
                return;
            }
        };
        let _ = listener.set_nonblocking(true);
        status("Waiting for the computer");
        while GEN.load(Ordering::Relaxed) == gen && PC_ON.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((s, _)) => {
                    let _ = s.set_nonblocking(false);
                    let (cfg, code) = (cfg.clone(), code.clone());
                    std::thread::spawn(move || {
                        let _ = serve(s, cfg, &code, gen);
                    });
                }
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(250)),
            }
        }
    });
}

/// The tablet's own certificate (made once). The browser warns about it the
/// first time: Advanced, Continue
fn tls_config() -> Result<rustls::ServerConfig, String> {
    let d = data_dir();
    let (cert, key) = (d.join("cert.der"), d.join("key.der"));
    if !cert.exists() || !key.exists() {
        let _ = std::fs::create_dir_all(&d);
        let pem = d.join("key.pem");
        let ok = std::process::Command::new("openssl")
            .args(["req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-days", "3650", "-subj", "/CN=NOXEN Tablet", "-outform", "DER"])
            .arg("-keyout")
            .arg(&pem)
            .arg("-out")
            .arg(&cert)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
            && std::process::Command::new("openssl").args(["pkcs8", "-topk8", "-nocrypt", "-outform", "DER", "-in"]).arg(&pem).arg("-out").arg(&key).status().map(|s| s.success()).unwrap_or(false);
        let _ = std::fs::remove_file(&pem);
        if !ok {
            return Err("openssl is missing".into());
        }
    }
    let c = std::fs::read(&cert).map_err(|e| e.to_string())?;
    let k = std::fs::read(&key).map_err(|e| e.to_string())?;
    rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(vec![rustls::pki_types::CertificateDer::from(c)], rustls::pki_types::PrivateKeyDer::Pkcs8(rustls::pki_types::PrivatePkcs8KeyDer::from(k)))
        .map_err(|e| e.to_string())
}

fn serve(sock: TcpStream, cfg: Arc<rustls::ServerConfig>, code: &str, gen: u32) -> Result<(), String> {
    let _ = sock.set_read_timeout(Some(std::time::Duration::from_secs(20)));
    let conn = rustls::ServerConnection::new(cfg).map_err(|e| e.to_string())?;
    let mut tls = rustls::StreamOwned::new(conn, sock);
    // the request head
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if tls.read(&mut b).map_err(|e| e.to_string())? == 0 || head.len() > 8192 {
            return Ok(());
        }
        head.push(b[0]);
    }
    let head = String::from_utf8_lossy(&head).to_string();
    let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
    let header = |k: &str| head.lines().find_map(|l| l.split_once(':').filter(|(a, _)| a.trim().eq_ignore_ascii_case(k)).map(|(_, v)| v.trim().to_string()));
    if !path.starts_with("/ws") {
        let body = PAGE.as_bytes();
        let _ = write!(tls, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
        let _ = tls.write_all(body);
        let _ = tls.flush();
        return Ok(());
    }
    if !path.contains(&format!("code={code}")) {
        let _ = tls.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return Ok(());
    }
    let Some(key) = header("Sec-WebSocket-Key") else { return Ok(()) };
    let accept = {
        use sha1::Digest;
        let mut h = sha1::Sha1::new();
        h.update(key.as_bytes());
        h.update(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
        b64(&h.finalize())
    };
    write!(tls, "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n").map_err(|e| e.to_string())?;
    tls.flush().map_err(|e| e.to_string())?;
    status("The computer is connected: choose the screen to share there");
    loop {
        if GEN.load(Ordering::Relaxed) != gen {
            let _ = tls.write_all(&[0x88, 0]);
            return Ok(());
        }
        let (op, data) = read_frame(&mut tls)?;
        match op {
            2 => {
                // one picture: shown, then the computer may send the next
                if let Ok(img) = image::load_from_memory_with_format(&data, image::ImageFormat::Jpeg) {
                    let img = img.to_rgba8();
                    let (w, h) = img.dimensions();
                    let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(img.as_raw(), w, h);
                    let (tx, rx) = std::sync::mpsc::channel::<()>();
                    with_ui(move |ui| {
                        let g = ui.global::<CastG>();
                        if g.get_running() == "pc" {
                            g.set_frame(slint::Image::from_rgba8(buf));
                            g.set_live(true);
                        }
                        let _ = tx.send(());
                    });
                    let _ = rx.recv_timeout(std::time::Duration::from_secs(2));
                }
                // "next": a one-byte text frame
                tls.write_all(&[0x81, 1, b'n']).map_err(|e| e.to_string())?;
                tls.flush().map_err(|e| e.to_string())?;
            }
            8 => break,
            _ => {}
        }
    }
    with_ui(|ui| {
        let g = ui.global::<CastG>();
        g.set_live(false);
        if g.get_running() == "pc" {
            g.set_status("The computer stopped sharing".into());
        }
    });
    Ok(())
}

fn read_frame(s: &mut impl Read) -> Result<(u8, Vec<u8>), String> {
    let mut h = [0u8; 2];
    s.read_exact(&mut h).map_err(|e| e.to_string())?;
    let op = h[0] & 0x0f;
    let masked = h[1] & 0x80 != 0;
    let mut len = (h[1] & 0x7f) as u64;
    if len == 126 {
        let mut b = [0u8; 2];
        s.read_exact(&mut b).map_err(|e| e.to_string())?;
        len = u16::from_be_bytes(b) as u64;
    } else if len == 127 {
        let mut b = [0u8; 8];
        s.read_exact(&mut b).map_err(|e| e.to_string())?;
        len = u64::from_be_bytes(b);
    }
    if len > 8 << 20 {
        return Err("frame too big".into());
    }
    let mut mask = [0u8; 4];
    if masked {
        s.read_exact(&mut mask).map_err(|e| e.to_string())?;
    }
    let mut data = vec![0u8; len as usize];
    s.read_exact(&mut data).map_err(|e| e.to_string())?;
    if masked {
        for (i, b) in data.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
    }
    Ok((op, data))
}

fn b64(d: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::new();
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        o.push(T[(n >> 18) as usize & 63] as char);
        o.push(T[(n >> 12) as usize & 63] as char);
        o.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        o.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    o
}

// ---- installing the receivers ----

fn install(ui: &AppWindow) {
    let g = ui.global::<CastG>();
    g.set_busy(true);
    g.set_status("Installing the screen receivers (about 25 MB)…".into());
    std::thread::spawn(|| {
        let ok = crate::system::helper(&["cast", "install"]);
        with_ui(move |ui| {
            let g = ui.global::<CastG>();
            g.set_busy(false);
            push(ui);
            g.set_status(if ok { "Ready".into() } else { "Install failed. Check the Wi-Fi and try again".into() });
        });
    });
}

/// The page the computer opens: it shares its screen with the tablet
const PAGE: &str = r#"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Show this screen on NOXEN Tablet</title>
<style>
body{font-family:system-ui,sans-serif;background:#0b0d14;color:#e8eaf2;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0}
.c{max-width:420px;padding:32px;border-radius:24px;background:#161a26;text-align:center}
h1{font-size:22px;margin:0 0 8px}p{color:#9aa3b8;line-height:1.5}
input{font-size:28px;letter-spacing:8px;width:160px;text-align:center;padding:10px;border-radius:14px;border:1px solid #333a4d;background:#0b0d14;color:#fff}
button{margin-top:18px;font-size:17px;padding:14px 28px;border:0;border-radius:28px;background:#6d7cff;color:#fff;cursor:pointer}
#s{margin-top:16px;color:#8fd19e;min-height:24px}
</style></head><body><div class="c">
<h1>Show this screen on the tablet</h1>
<p>Type the code the tablet shows, then choose the screen or window to share.</p>
<input id="code" maxlength="4" inputmode="numeric" autofocus><br>
<button id="go">Share screen</button>
<div id="s"></div>
<p style="font-size:13px">Works in Chrome and Edge. Keep this tab open while sharing.</p>
</div><script>
const $=id=>document.getElementById(id);
$('go').onclick=async()=>{
 const code=$('code').value.trim();
 if(!/^\d{4}$/.test(code)){$('s').textContent='Type the 4-digit code';return}
 let stream;
 try{stream=await navigator.mediaDevices.getDisplayMedia({video:{frameRate:30},audio:false})}catch(e){$('s').textContent='Sharing was cancelled';return}
 const track=stream.getVideoTracks()[0];
 const ws=new WebSocket('wss://'+location.host+'/ws?code='+code);ws.binaryType='arraybuffer';
 const cv=new OffscreenCanvas(16,16);const cx=cv.getContext('2d');
 let ready=false,latest=null,busy=false;
 async function send(){
  if(!ready||busy||!latest||ws.readyState!==1)return;
  busy=true;ready=false;const f=latest;latest=null;
  try{
   const w=f.displayWidth||f.videoWidth||f.width,h=f.displayHeight||f.videoHeight||f.height;
   const k=Math.min(1,1600/Math.max(w,h));cv.width=Math.round(w*k);cv.height=Math.round(h*k);
   cx.drawImage(f,0,0,cv.width,cv.height);if(f.close)f.close();
   const b=await cv.convertToBlob({type:'image/jpeg',quality:0.72});ws.send(await b.arrayBuffer());
  }catch(e){ready=true}
  busy=false;
 }
 ws.onopen=()=>{$('s').textContent='Sharing with the tablet';ready=true;send()};
 ws.onmessage=()=>{ready=true;send()};
 ws.onclose=()=>{$('s').textContent=ws.readyState===3&&!ready?'The tablet refused the code or stopped':'Stopped';track.stop()};
 track.onended=()=>ws.close();
 if(window.MediaStreamTrackProcessor){
  const r=new MediaStreamTrackProcessor({track}).readable.getReader();
  (async()=>{for(;;){const {value,done}=await r.read();if(done)break;if(latest&&latest.close)latest.close();latest=value;send()}})();
 }else{
  const v=document.createElement('video');v.muted=true;v.srcObject=stream;await v.play();
  setInterval(()=>{latest=v;send()},33);
 }
};
</script></body></html>"#;
