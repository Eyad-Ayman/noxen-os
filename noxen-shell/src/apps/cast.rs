//! Screen Cast: another device's screen on the tablet.
//!
//! - Android phone: scrcpy over Wireless debugging. The phone scans a code
//!   once; after that it is found on the Wi-Fi by itself (adb's mDNS). Its
//!   window is like any Linux app's
//! - Laptop or computer: nothing to install there. The tablet serves a page
//!   over HTTPS (a certificate of its own, made once with openssl); the
//!   computer's Chrome or Edge shares its screen and sends it as H.264 over
//!   a WebSocket (as JPEG pictures where it can't), a few frames ahead at
//!   most. Over Wi-Fi or the USB cable. A 4-digit code keeps others out
//! - iPhone, iPad, Mac: UxPlay, an AirPlay receiver (Screen Mirroring)
//! - Windows (Win+K) and Android phones that cast: Miracast over Wi-Fi Direct.
//!   system/noxen-miracast is the radio part, wfd.rs the rest. The Wi-Fi stays
//!   connected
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
    with_ui(move |ui| ui.global::<CastG>().set_status(crate::i18n::tr(&t).into()));
}

fn has(prog: &str) -> bool {
    ["/usr/bin", "/usr/local/bin", "/bin", "/usr/sbin"].iter().any(|d| std::path::Path::new(d).join(prog).exists())
}

/// The tablet's address on the Wi-Fi (the computer opens it)
pub(crate) fn my_ip() -> Option<String> {
    // the route out says which address we use; no packet is sent
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip().to_string();
    (!ip.starts_with("0.") && ip != "172.16.42.1").then_some(ip)
}

/// The tablet's own address on the cable to a computer, while one is there
fn cable_ip() -> Option<&'static str> {
    let on = ["usb0", "usb1"].iter().any(|i| std::fs::read_to_string(format!("/sys/class/net/{i}/carrier")).is_ok_and(|c| c.trim() == "1"));
    on.then_some("172.16.42.1")
}

pub(crate) fn data_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/tmp".into());
    home.join(".local/share/noxen/cast")
}

/// Miracast in 720p, sooner here, instead of 1080p (Settings > Connected
/// devices, or the page itself). Asked on the interface's thread
fn quick() -> bool {
    crate::plus::pref("cast_look").is_some_and(|v| v.starts_with("Quick"))
}

/// 1080p at 60 only where the video chip decodes
#[cfg(feature = "native")]
fn chip() -> bool {
    crate::chip::there()
}
#[cfg(not(feature = "native"))]
fn chip() -> bool {
    false
}

/// What is installed: Settings-free checks for the page
pub fn push(ui: &AppWindow) {
    let g = ui.global::<CastG>();
    g.set_has_phone(has("scrcpy") && has("adb"));
    g.set_has_airplay(has("uxplay"));
    g.set_has_miracast(true);
    g.set_quick(quick());
    g.set_sixty(chip());
    g.set_has_pc(has("openssl") || data_dir().join("cert.der").exists());
}

/// The Wi-Fi the tablet is on, by name: a phone on another one never sees the
/// tablet, and nothing said so
fn wifi_name() {
    std::thread::spawn(|| {
        let out = std::process::Command::new("nmcli").args(["-t", "-f", "TYPE,NAME", "connection", "show", "--active"]).output();
        let out = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        let name = active_wifi(&out);
        with_ui(move |ui| ui.global::<CastG>().set_wifi(name.into()));
    });
}

/// nmcli's "802-11-wireless:Home\: up" is the Wi-Fi "Home: up"
fn active_wifi(out: &str) -> String {
    out.lines().find_map(|l| l.strip_prefix("802-11-wireless:")).unwrap_or_default().replace("\\:", ":").replace("\\\\", "\\")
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
    g.on_choose_quick(move |on| {
        crate::plus::set_pref("cast_look", if on { "Quick, 720p" } else { "Sharp, 1080p" });
        if let Some(ui) = w.upgrade() {
            ui.global::<CastG>().set_quick(quick());
        }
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
    g.on_scan(move || {
        if let Some(ui) = w.upgrade() {
            scan(&ui);
        }
    });
    let w = ui.as_weak();
    g.on_refresh(move || {
        if let Some(ui) = w.upgrade() {
            push(&ui);
            wifi_name();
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
    g.set_pair_shown(false);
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
            // empty: looked for on the Wi-Fi
            if !addr.is_empty() && !valid_addr(&addr) {
                g.set_status(crate::i18n::tr("Type the phone's address and port, like 192.168.1.20:37155").into());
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
            g.set_status(crate::i18n::tr("Starting Miracast…").into());
            #[cfg(feature = "native")]
            {
                let gen = GEN.load(Ordering::Relaxed);
                let most = if quick() { crate::wfd::Most::Hd60 } else if chip() { crate::wfd::Most::Full60 } else { crate::wfd::Most::Full30 };
                std::thread::spawn(move || miracast(gen, most));
            }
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

/// "adb-R58M12-abc  _adb-tls-connect._tcp  192.168.1.20:37155": the addresses
/// of one kind of service, with their names
fn services(out: &str, kind: &str) -> Vec<(String, String)> {
    out.lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            let at = w.iter().position(|x| x.trim_end_matches('.').starts_with(kind))?;
            let addr = w.get(at + 1)?;
            (at > 0 && valid_addr(addr)).then(|| (w[..at].join(" "), addr.to_string()))
        })
        .collect()
}

/// Asks adb again and again, until `secs` are over or Stop
fn look_for(kind: &str, name: Option<&str>, secs: u64, gen: u32) -> Option<String> {
    let t = std::time::Instant::now();
    while t.elapsed().as_secs() < secs && GEN.load(Ordering::Relaxed) == gen {
        if let Ok(o) = std::process::Command::new("adb").args(["mdns", "services"]).output() {
            let found = services(&String::from_utf8_lossy(&o.stdout), kind);
            if let Some((_, a)) = found.into_iter().find(|(n, _)| name.is_none_or(|x| n.contains(x))) {
                return Some(a);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(900));
    }
    None
}

fn letters(n: usize) -> String {
    let mut b = vec![0u8; n];
    #[cfg(feature = "native")]
    let _ = getrandom::getrandom(&mut b);
    b.iter().map(|x| b"abcdefghijkmnpqrstuvwxyz23456789"[*x as usize % 32] as char).collect()
}

/// Android's "Pair device with QR code": the phone reads a name and a word
/// from the picture and shows itself under that name; nothing is typed
fn scan(ui: &AppWindow) {
    stop(ui);
    let g = ui.global::<CastG>();
    let (name, word) = (format!("noxen-{}", letters(6)), letters(10));
    let Some(pic) = crate::qr::picture(&format!("WIFI:T:ADB;S:{name};P:{word};;")) else { return };
    g.set_pair_image(pic);
    g.set_pair_shown(true);
    g.set_status(crate::i18n::tr("Waiting for the phone to scan the code").into());
    let gen = GEN.load(Ordering::Relaxed);
    std::thread::spawn(move || {
        crate::system::helper(&["cast", "phone-open"]);
        let Some(addr) = look_for("_adb-tls-pairing", Some(&name), 120, gen) else {
            if GEN.load(Ordering::Relaxed) == gen {
                status(crate::i18n::tr("No phone scanned the code. Both must be on the same Wi-Fi"));
                with_ui(|ui| ui.global::<CastG>().set_pair_shown(false));
            }
            return;
        };
        let out = std::process::Command::new("adb").args(["pair", &addr, &word]).output();
        let ok = out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("Successfully"));
        with_ui(move |ui| {
            if GEN.load(Ordering::Relaxed) != gen {
                return;
            }
            let g = ui.global::<CastG>();
            g.set_pair_shown(false);
            if ok {
                g.set_phone_addr("".into());
                start(ui, "phone");
            } else {
                g.set_status(crate::i18n::tr("Pairing failed. Try the code again").into());
            }
        });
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
            let addr = if addr.is_empty() {
                crate::system::helper(&["cast", "phone-open"]);
                look_for("_adb-tls-connect", None, 15, gen).unwrap_or_default()
            } else {
                addr
            };
            if addr.is_empty() {
                if GEN.load(Ordering::Relaxed) == gen {
                    status(crate::i18n::tr("No phone found. Turn Wireless debugging on, on the same Wi-Fi, and pair it once"));
                    with_ui(|ui| {
                        ui.global::<CastG>().set_running("".into());
                        crate::wm::program_gone(ui, "cast:phone");
                    });
                }
                return;
            }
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
        let Some((_, rt)) = crate::ctl_wl::socket() else { return };
        let g = ui.global::<CastG>();
        g.set_status(crate::i18n::tr("Starting AirPlay…").into());
        // the box the phone fits its picture in: along the tablet as it is held.
        // An upright iPhone in a lying box came as a thin, soft strip
        let sz = ui.window().size();
        let size = if sz.height >= sz.width { "900x1600@60" } else { "1600x900@60" };
        let gen = GEN.load(Ordering::Relaxed);
        std::thread::spawn(move || {
            // mDNS (so the iPhone finds the tablet) and the AirPlay ports
            let found = crate::system::helper(&["cast", "airplay-open"]);
            if GEN.load(Ordering::Relaxed) != gen {
                return;
            }
            let gone = |why: &str| {
                status(why);
                with_ui(|ui| ui.global::<CastG>().set_running("".into()));
            };
            if !found {
                gone(&crate::i18n::tr("AirPlay can't be announced on this Wi-Fi. Restart the tablet and try again"));
                return;
            }
            // UxPlay hands its H.264 over untouched. Its own window went through
            // the video chip, whose memory is slow to read: 4 to 10 pictures a
            // second, and stretched to the window
            let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| Ok((l.local_addr()?.port(), l)));
            let Ok((port, listener)) = port else {
                gone("UxPlay didn't start");
                return;
            };
            std::thread::spawn(move || airplay_film(listener, gen));
            let log = std::path::Path::new(&rt).join("noxen-airplay.log");
            let out = std::fs::File::create(&log).map(std::process::Stdio::from).unwrap_or_else(|_| std::process::Stdio::null());
            let pay = format!("config-interval=1 ! rtpstreampay ! tcpclientsink host=127.0.0.1 port={port} sync=false");
            // fixed ports (-p): the ones the helper opened
            let child = std::process::Command::new("uxplay")
                .args(["-n", "NOXEN Tablet", "-nh", "-p", "-vs", "fakesink", "-vrtp", &pay, "-as", "alsasink", "-vsync", "no", "-s", size, "-fps", "60"])
                .env("XDG_RUNTIME_DIR", &rt)
                .stdin(std::process::Stdio::null())
                .stdout(out)
                .stderr(std::process::Stdio::null())
                .spawn();
            match child {
                Ok(mut c) => {
                    // it said "Ready" even when UxPlay had ended at once
                    std::thread::sleep(std::time::Duration::from_millis(2500));
                    if matches!(c.try_wait(), Ok(Some(_))) {
                        let why = std::fs::read_to_string(&log).unwrap_or_default();
                        let why = why.lines().rev().find(|l| l.contains("rror") || l.contains("ERROR")).unwrap_or("").trim().chars().take(140).collect::<String>();
                        eprintln!("cast: uxplay ended: {why}");
                        gone(&format!("{} {why}", crate::i18n::tr("AirPlay stopped at once.")));
                        return;
                    }
                    if GEN.load(Ordering::Relaxed) != gen {
                        let _ = c.kill();
                        let _ = c.wait();
                        return;
                    }
                    CHILDREN.lock().unwrap_or_else(|e| e.into_inner()).push(c);
                    status(&crate::i18n::tr(AIR_READY));
                }
                Err(_) => gone("UxPlay didn't start"),
            }
        });
    }
}

#[cfg(feature = "native")]
const MIRA_READY: &str = "Ready: on Windows press Win+K and choose NOXEN Tablet. On an Android phone: Cast or Smart View";

/// The radio part tells what happens, a line at a time; when somebody joined,
/// their pictures are fetched
#[cfg(feature = "native")]
fn miracast(gen: u32, most: crate::wfd::Most) {
    use std::io::BufRead;
    let on = move || GEN.load(Ordering::Relaxed) == gen;
    let failed = |why: &str| {
        eprintln!("cast: miracast: {why}");
        let why = why.to_string();
        with_ui(move |ui| {
            if on() {
                let g = ui.global::<CastG>();
                g.set_running("".into());
                g.set_live(false);
                g.set_status(format!("{} {why}", crate::i18n::tr("Miracast didn't start. Turn the Wi-Fi on and try again.")).into());
            }
        });
    };
    let child = std::process::Command::new("doas")
        .args(["/usr/libexec/noxen/noxen-helper", "cast", "miracast-start"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn();
    let Ok(mut c) = child else { return failed("") };
    let Some(o) = c.stdout.take() else { return failed("") };
    let mut said = false;
    for l in std::io::BufReader::new(o).lines().map_while(Result::ok) {
        if !on() {
            break;
        }
        eprintln!("cast: miracast: {}", l.split(' ').next().unwrap_or_default());
        match l.split_once(' ').unwrap_or((&l, "")) {
            ("ready", _) => {
                said = true;
                status(crate::i18n::tr(MIRA_READY));
            }
            ("asks", who) => status(format!("{} {who}…", crate::i18n::tr("Joining"))),
            ("pin", n) => status(format!("{} {n}", crate::i18n::tr("Type this number there:"))),
            ("up", ip) => {
                let ip = ip.trim().to_string();
                std::thread::spawn(move || mira_film(&ip, gen, most));
            }
            ("down", _) => status(crate::i18n::tr(MIRA_READY)),
            ("fail", why) => {
                said = true;
                failed(why);
            }
            _ => {}
        }
    }
    let _ = c.wait();
    if !said && on() {
        failed("");
    }
}

/// A picture the video chip and the GPU made ready; None: it goes away
#[cfg(feature = "native")]
fn mira_show(t: Option<(u32, u32, u32)>, gen: u32) {
    let Some(ui) = crate::controller::ui_handle() else { return };
    let g = ui.global::<CastG>();
    let ours = GEN.load(Ordering::Relaxed) == gen && g.get_running() == "miracast";
    match t.map(|(t, w, h)| (std::num::NonZeroU32::new(t), w, h)) {
        Some((Some(t), w, h)) if ours => {
            g.set_frame(unsafe { slint::BorrowedOpenGLTextureBuilder::new_gl_2d_rgba_texture(t, (w, h).into()).build() });
            g.set_live(true);
        }
        Some(_) => {}
        None => g.set_frame(slint::Image::default()),
    }
}

#[cfg(feature = "native")]
fn mira_film(ip: &str, gen: u32, most: crate::wfd::Most) {
    let on = move || GEN.load(Ordering::Relaxed) == gen;
    // the video chip, and the processor when there is none or it gives up
    let mut quick = crate::chip::Film::new(mira_show, gen);
    let mut film = None;
    // the sound has its own line: a full one never holds the pictures back. It
    // is let go when more than 60 ms (ten each) wait: what waits once would
    // stay late to the end
    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(24);
    let waits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let left = waits.clone();
    std::thread::spawn(move || {
        let mut p: Option<std::process::Child> = None;
        let mut skip = false;
        for s in rx {
            let n = left.fetch_sub(1, Ordering::AcqRel) - 1;
            skip = n > 6 || (skip && n > 1);
            if skip {
                continue;
            }
            if p.is_none() {
                p = std::process::Command::new("aplay").args(["-q", "-t", "raw", "-f", "S16_BE", "-c", "2", "-r", "48000", "-B", "80000", "-F", "20000"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().ok();
                // a pipe holds a third of a second of sound: 40 ms will do
                #[cfg(target_os = "linux")]
                if let Some(i) = p.as_ref().and_then(|c| c.stdin.as_ref()) {
                    use std::os::fd::AsRawFd;
                    unsafe { libc::fcntl(i.as_raw_fd(), libc::F_SETPIPE_SZ, 8192) };
                }
            }
            if p.as_mut().and_then(|c| c.stdin.as_mut()).is_some_and(|i| i.write_all(&s).is_err()) {
                if let Some(mut c) = p.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            }
        }
        if let Some(mut c) = p {
            drop(c.stdin.take());
            let _ = c.kill();
            let _ = c.wait();
        }
    });
    let r = crate::wfd::watch(ip, most, &on, &|| status(crate::i18n::tr("Connected")), &mut |v| {
        if let Some(c) = &quick {
            let ok = c.push(v);
            if !c.over() {
                return ok;
            }
            quick = None;
            return false;
        }
        if film.is_none() {
            film = film::Film::new(gen, "miracast");
            if film.is_none() {
                status("Miracast: no video decoder");
            }
        }
        if let Some(f) = &mut film {
            f.push(v);
        }
        true
    }, &mut |s| {
        waits.fetch_add(1, Ordering::AcqRel);
        if tx.try_send(s).is_err() {
            waits.fetch_sub(1, Ordering::AcqRel);
        }
    });
    if let Err(e) = &r {
        eprintln!("cast: miracast: {e}");
    }
    drop((quick, film));
    with_ui(move |ui| {
        let g = ui.global::<CastG>();
        if on() && g.get_running() == "miracast" {
            g.set_live(false);
            g.set_frame(slint::Image::default());
            g.set_status(match r {
                Ok(()) => crate::i18n::tr(MIRA_READY).into(),
                Err(_) => crate::i18n::tr("It joined, but sent no picture. Disconnect it there and connect again").into(),
            });
        }
    });
}

#[cfg(feature = "native")]
const AIR_READY: &str = "Ready: on the iPhone open Control Center, Screen Mirroring, NOXEN Tablet";

/// Each time an iPhone starts mirroring UxPlay connects here; the pictures go
/// to the page itself, whole and in their own shape
#[cfg(feature = "native")]
fn airplay_film(listener: std::net::TcpListener, gen: u32) {
    let _ = listener.set_nonblocking(true);
    while GEN.load(Ordering::Relaxed) == gen {
        let Ok((mut c, _)) = listener.accept() else {
            std::thread::sleep(std::time::Duration::from_millis(100));
            continue;
        };
        let _ = c.set_nonblocking(false);
        let _ = c.set_read_timeout(Some(std::time::Duration::from_millis(500)));
        let Some(mut film) = film::Film::new(gen, "airplay") else {
            status("AirPlay: no video decoder");
            return;
        };
        let mut b = vec![0u8; 64 * 1024];
        while GEN.load(Ordering::Relaxed) == gen {
            match c.read(&mut b) {
                Ok(0) => break,
                Ok(n) => film.push(b[..n].to_vec()),
                // a still screen sends nothing for a while
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => {}
                Err(_) => break,
            }
        }
        drop(film);
        with_ui(move |ui| {
            let g = ui.global::<CastG>();
            if GEN.load(Ordering::Relaxed) == gen && g.get_running() == "airplay" {
                g.set_live(false);
                g.set_frame(slint::Image::default());
                g.set_status(crate::i18n::tr(AIR_READY).into());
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
    // over the cable too: no Wi-Fi is needed then
    let ways: Vec<String> = my_ip().into_iter().chain(cable_ip().map(String::from)).map(|ip| format!("https://{ip}:{PORT}")).collect();
    if ways.is_empty() {
        g.set_status(crate::i18n::tr("Connect the tablet to the computer's Wi-Fi, or to the computer with the USB cable").into());
        return;
    }
    let code = pin();
    g.set_pc_url(ways[0].as_str().into());
    g.set_pc_url2(ways.get(1).map(|w| w.as_str()).unwrap_or("").into());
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
pub(crate) fn tls_config() -> Result<rustls::ServerConfig, String> {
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
    // what this side can read: "h" H.264, "j" pictures only
    #[cfg(feature = "native")]
    let mut film = film::Film::new(gen, "pc");
    #[cfg(feature = "native")]
    let can = film.is_some();
    #[cfg(not(feature = "native"))]
    let can = false;
    tls.write_all(&[0x81, 1, if can { b'h' } else { b'j' }]).map_err(|e| e.to_string())?;
    tls.flush().map_err(|e| e.to_string())?;
    loop {
        if GEN.load(Ordering::Relaxed) != gen {
            let _ = tls.write_all(&[0x88, 0]);
            return Ok(());
        }
        let (op, data) = read_frame(&mut tls)?;
        match op {
            // H.264 begins with a start code, a JPEG with ff d8
            #[cfg(feature = "native")]
            2 if data.starts_with(&[0, 0]) => {
                if let Some(f) = film.as_mut() {
                    f.push(data);
                }
                tls.write_all(&[0x81, 1, b'n']).map_err(|e| e.to_string())?;
                tls.flush().map_err(|e| e.to_string())?;
            }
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

/// The computer's H.264, decoded as it comes
#[cfg(feature = "native")]
mod film {
    use super::*;
    use gstreamer as gst;
    use gstreamer::prelude::*;
    use gstreamer_app as gst_app;

    pub struct Film {
        pipe: gst::Pipeline,
        src: gst_app::AppSrc,
        t0: std::time::Instant,
    }

    /// A picture on its way to the interface: newer ones wait their turn
    static PENDING: AtomicBool = AtomicBool::new(false);

    impl Film {
        /// `who`: "pc" and "miracast" H.264 as it is, "airplay" in RTP packets
        pub fn new(gen: u32, who: &'static str) -> Option<Film> {
            if !crate::media::gst_ready() {
                return None;
            }
            let make = |n: &str| gst::ElementFactory::make(n).build().ok();
            let rtp = who == "airplay";
            let caps = if rtp {
                gst::Caps::builder("application/x-rtp-stream").field("media", "video").field("clock-rate", 90000i32).field("encoding-name", "H264").build()
            } else {
                gst::Caps::builder("video/x-h264").field("stream-format", "byte-stream").field("alignment", "au").build()
            };
            let t0 = std::time::Instant::now();
            let src = gst_app::AppSrc::builder().caps(&caps).format(gst::Format::Time).is_live(true).build();
            let (parse, dec, conv) = (make("h264parse")?, make("avdec_h264")?, make("videoconvert")?);
            // decoding on one core, the colours on others: 40 whole 1080p
            // pictures a second on the tablet (25/12)
            let queue = gst::ElementFactory::make("queue").property("max-size-buffers", 3u32).build().ok()?;
            conv.set_property("n-threads", 2u32);
            // several frames at once in the decoder are several frames late
            if dec.find_property("thread-type").is_some() {
                dec.set_property_from_str("thread-type", "slice");
            }
            let sink = gst_app::AppSink::builder().caps(&gst::Caps::builder("video/x-raw").field("format", "RGBA").build()).max_buffers(1).drop(true).sync(false).build();
            sink.set_callbacks(
                gst_app::AppSinkCallbacks::builder()
                    .new_sample(move |s| {
                        let sample = s.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                        if PENDING.swap(true, Ordering::AcqRel) {
                            return Ok(gst::FlowSuccess::Ok);
                        }
                        late(&sample, t0);
                        let Some(buf) = pixels(&sample) else {
                            PENDING.store(false, Ordering::Release);
                            return Ok(gst::FlowSuccess::Ok);
                        };
                        with_ui(move |ui| {
                            PENDING.store(false, Ordering::Release);
                            let g = ui.global::<CastG>();
                            if GEN.load(Ordering::Relaxed) == gen && g.get_running() == who {
                                g.set_frame(slint::Image::from_rgba8(buf));
                                g.set_live(true);
                            }
                        });
                        Ok(gst::FlowSuccess::Ok)
                    })
                    .build(),
            );
            let pipe = gst::Pipeline::new();
            let rtp = if rtp { vec![make("rtpstreamdepay")?, make("rtph264depay")?] } else { Vec::new() };
            let mut all: Vec<&gst::Element> = vec![src.upcast_ref()];
            all.extend(&rtp);
            all.extend([&parse, &dec, &queue, &conv, sink.upcast_ref()]);
            pipe.add_many(&all).ok()?;
            gst::Element::link_many(&all).ok()?;
            pipe.set_state(gst::State::Playing).ok()?;
            PENDING.store(false, Ordering::Release);
            Some(Film { pipe, src, t0 })
        }

        pub fn push(&mut self, data: Vec<u8>) {
            let mut b = gst::Buffer::from_mut_slice(data);
            if let Some(b) = b.get_mut() {
                b.set_pts(gst::ClockTime::from_nseconds(self.t0.elapsed().as_nanos() as u64));
            }
            let _ = self.src.push_buffer(b);
        }
    }

    /// How long decoding took, told now and then (NOXEN_WL_DEBUG)
    fn late(s: &gst::Sample, t0: std::time::Instant) {
        static N: AtomicU32 = AtomicU32::new(0);
        static SUM: AtomicU32 = AtomicU32::new(0);
        let Some(p) = s.buffer().and_then(|b| b.pts()) else { return };
        SUM.fetch_add((t0.elapsed().as_micros() as u64).saturating_sub(p.useconds()).min(1_000_000) as u32, Ordering::Relaxed);
        if N.fetch_add(1, Ordering::Relaxed) % 120 == 119 {
            let ms = SUM.swap(0, Ordering::Relaxed) / 120_000;
            if std::env::var_os("NOXEN_WL_DEBUG").is_some() {
                eprintln!("cast: a picture is decoded in {ms} ms, {} high", s.caps().and_then(|c| c.structure(0).and_then(|c| c.get::<i32>("height").ok())).unwrap_or(0));
            }
        }
    }

    /// One copy, straight into the picture the interface shows
    fn pixels(sample: &gst::Sample) -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
        let info = gstreamer_video::VideoInfo::from_caps(sample.caps()?).ok()?;
        let map = sample.buffer()?.map_readable().ok()?;
        let (w, h, stride) = (info.width(), info.height(), info.stride()[0] as usize);
        let row = w as usize * 4;
        let mut out = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
        for (y, o) in out.make_mut_bytes().chunks_exact_mut(row).enumerate() {
            o.copy_from_slice(map.get(y * stride..y * stride + row)?);
        }
        Some(out)
    }

    impl Drop for Film {
        fn drop(&mut self) {
            let _ = self.pipe.set_state(gst::State::Null);
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wifi_has_a_name() {
        assert_eq!(active_wifi("loopback:lo\n802-11-wireless:Home\\: up\n"), "Home: up");
        assert_eq!(active_wifi("loopback:lo\n"), "");
    }

    #[test]
    fn the_phone_is_found() {
        let out = "List of discovered mdns services\nadb-R58M1-xYz\t_adb-tls-connect._tcp\t192.168.1.20:37155\nnoxen-ab12cd\t_adb-tls-pairing._tcp.\t192.168.1.21:40001\nbad\t_adb-tls-connect._tcp\tnothing\n";
        assert_eq!(services(out, "_adb-tls-connect"), [("adb-R58M1-xYz".to_string(), "192.168.1.20:37155".to_string())]);
        assert_eq!(services(out, "_adb-tls-pairing"), [("noxen-ab12cd".to_string(), "192.168.1.21:40001".to_string())]);
        assert!(services("", "_adb").is_empty() && letters(9).len() == 9);
    }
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
 let ready=false,latest=null,busy=false,enc=null,film=false,out=0,count=0,size='';
 // a real video: a few frames ahead at most, the rest is left out before it is encoded
 function sendFilm(){
  if(!latest||ws.readyState!==1||out>3||enc&&enc.encodeQueueSize>1)return;
  const f=latest;latest=null;
  const w=f.displayWidth||f.videoWidth||f.width,h=f.displayHeight||f.videoHeight||f.height;
  const k=Math.min(1,1280/Math.max(w,h)),W=Math.max(2,Math.round(w*k/2)*2),H=Math.max(2,Math.round(h*k/2)*2);
  try{
   if(size!==W+'x'+H){
    size=W+'x'+H;cv.width=W;cv.height=H;count=0;
    if(!enc)enc=new VideoEncoder({output:c=>{const b=new Uint8Array(c.byteLength);c.copyTo(b);if(ws.readyState===1){out++;ws.send(b)}},error:()=>{film=false;enc=null;ready=true}});
    enc.configure({codec:'avc1.42E028',width:W,height:H,bitrate:5e6,framerate:30,latencyMode:'realtime',avc:{format:'annexb'}});
   }
   cx.drawImage(f,0,0,W,H);if(f.close)f.close();
   const v=new VideoFrame(cv,{timestamp:Math.round(performance.now()*1000)});
   enc.encode(v,{keyFrame:count++%90===0});v.close();
  }catch(e){film=false;enc=null;ready=true}
 }
 async function send(){
  if(film){sendFilm();return}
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
 let opened=false;
 ws.onopen=()=>{opened=true;$('s').textContent='Sharing with the tablet'};
 ws.onmessage=async e=>{
  if(e.data==='h'&&window.VideoEncoder){
   try{film=(await VideoEncoder.isConfigSupported({codec:'avc1.42E028',width:1280,height:720,bitrate:5e6,framerate:30,latencyMode:'realtime',avc:{format:'annexb'}})).supported}catch(x){}
  }
  if(e.data==='n')out=Math.max(0,out-1);
  ready=true;send()};
 ws.onclose=()=>{$('s').textContent=opened?'Stopped':'The tablet refused the code or stopped';track.stop()};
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
