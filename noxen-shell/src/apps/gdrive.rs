//! A Google account of the user's own: its name and picture at the top of
//! Settings, and Google Drive.
//!
//! The sign-in is Google's own page in the browser; the password is typed
//! there, never here. From then on Google's pages, Drive among them, know who
//! it is, and the browser hands over the name and the picture.
//!
//! A NOXEN that was registered with Google (NOXEN_GOOGLE_ID and
//! NOXEN_GOOGLE_SECRET when it is built) also gets a pass for Drive itself,
//! kept sealed in the vault: then Drive's files are in Settings and in Files,
//! and the tablet's last place can be written there every half hour. Google
//! gives no such pass to a program it does not know.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

use crate::controller::{self, ui_handle};
use crate::ctl_settings::{act as row_act, h, nav, note, pb, sw};
use crate::i18n::tr;
use crate::{AppWindow, Icons, SRow, Settings};

const AUTH: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN: &str = "https://oauth2.googleapis.com/token";
const API: &str = "https://www.googleapis.com/drive/v3";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3/files?uploadType=resumable&fields=id";
const SCOPE: &str = "https://www.googleapis.com/auth/drive";
const FOLDER: &str = "application/vnd.google-apps.folder";
/// The file with the tablet's last place
const PLACE: &str = "NOXEN tablet - last place.txt";

#[derive(Clone, Debug, Default, PartialEq)]
struct Item {
    id: String,
    name: String,
    kind: String,
    size: u64,
    when: String,
}

/// What the page shows
struct Now {
    /// from the top: (id, name)
    path: Vec<(String, String)>,
    items: Vec<Item>,
    busy: bool,
    word: String,
    /// what was looked for instead of a folder
    query: String,
    /// the first list was asked for
    asked: bool,
}

static NOW: Mutex<Now> = Mutex::new(Now { path: Vec::new(), items: Vec::new(), busy: false, word: String::new(), query: String::new(), asked: false });
/// The pass for the next hour, and when it ends
static PASS: Mutex<Option<(String, std::time::Instant)>> = Mutex::new(None);
/// The sign-in that waits: (state, verifier, port)
static WAITING: Mutex<Option<(String, String, u16)>> = Mutex::new(None);
static TURN: AtomicU32 = AtomicU32::new(0);
static PLACING: AtomicBool = AtomicBool::new(false);

fn now() -> std::sync::MutexGuard<'static, Now> {
    NOW.lock().unwrap_or_else(|e| e.into_inner())
}

/// Who is signed in, for the card in Settings (no secret in it)
#[derive(Clone, Default, Serialize, Deserialize)]
struct Who {
    name: String,
    mail: String,
    used: u64,
    total: u64,
    /// signed in on Google's pages only, with no pass for Drive
    #[serde(default)]
    web: bool,
}

fn dir() -> PathBuf {
    crate::files::home().join(".local/share/noxen/account")
}

fn who() -> Option<Who> {
    serde_json::from_str(&std::fs::read_to_string(dir().join("who.json")).ok()?).ok()
}

/// Drive can be asked from here
pub fn signed_in() -> bool {
    who().is_some_and(|w| !w.web)
}

// ---------- Small parts, tested ----------

/// base64 for addresses, without the end marks
fn b64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut o = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            o.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    o
}

fn enc(t: &str) -> String {
    utf8_percent_encode(t, NON_ALPHANUMERIC).to_string()
}

fn random() -> Option<String> {
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b).ok()?;
    Some(b64(&b))
}

fn challenge(verifier: &str) -> String {
    use sha2::Digest;
    b64(&sha2::Sha256::digest(verifier.as_bytes()))
}

fn auth_url(client: &str, state: &str, verifier: &str, port: u16) -> String {
    format!(
        "{AUTH}?response_type=code&client_id={}&redirect_uri={}&scope={}&state={state}&code_challenge={}&code_challenge_method=S256&access_type=offline&prompt=consent",
        enc(client),
        enc(&back(port)),
        enc(SCOPE),
        challenge(verifier)
    )
}

fn back(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

/// The code Google sent back, from the first line of a request or from an
/// address that was pasted. Only with the state this sign-in made
fn code_in(t: &str, state: &str) -> Option<String> {
    let q = t.split_once('?')?.1;
    let q = q.split([' ', '#']).next()?;
    let get = |k: &str| q.split('&').find_map(|p| p.split_once('=').filter(|x| x.0 == k)).map(|x| percent_encoding::percent_decode_str(x.1).decode_utf8_lossy().into_owned());
    if get("state")? != state {
        return None;
    }
    get("code").filter(|c| !c.is_empty())
}

/// Google's names for things are letters, digits, - and _ only
fn good_id(t: &str) -> bool {
    !t.is_empty() && t.len() < 200 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Text inside a question to Drive
fn quoted(t: &str) -> String {
    t.replace('\\', "\\\\").replace('\'', "\\'")
}

/// A name from outside, safe as the name of a file here
fn file_name(name: &str, kind: &str) -> String {
    let mut n: String = name.chars().map(|c| if c == '/' || c.is_control() { '_' } else { c }).collect();
    n = n.trim().trim_start_matches('.').chars().take(120).collect();
    if n.is_empty() {
        n = "file".into();
    }
    // Google's own documents come as a PDF
    if kind.starts_with("application/vnd.google-apps.") && !n.to_lowercase().ends_with(".pdf") {
        n.push_str(".pdf");
    }
    n
}

fn items_in(v: &Value) -> Vec<Item> {
    let s = |x: &Value| x.as_str().unwrap_or("").to_string();
    v["files"]
        .as_array()
        .map(|l| {
            l.iter()
                .map(|f| Item { id: s(&f["id"]), name: s(&f["name"]), kind: s(&f["mimeType"]), size: s(&f["size"]).parse().unwrap_or(0), when: s(&f["modifiedTime"]).chars().take(10).collect() })
                .filter(|i| good_id(&i.id))
                .collect()
        })
        .unwrap_or_default()
}

// ---------- Google ----------

fn failed(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(401, _) => "Google wants you to sign in again".into(),
        ureq::Error::Status(403, r) => {
            let t = r.into_string().unwrap_or_default();
            if t.contains("accessNotConfigured") { "Turn on the Google Drive API in your Google Cloud project".into() } else { "Google refused it".into() }
        }
        ureq::Error::Status(404, _) => "It is no longer there".into(),
        ureq::Error::Status(n, _) => format!("Google answered {n}"),
        ureq::Error::Transport(_) => "No connection".into(),
    }
}

/// What Google knows this NOXEN by. For a program on somebody's own device
/// the second part is no secret (RFC 8252, 8.5): the sign-in is held
/// together by the verifier
fn own_key() -> Option<(String, String)> {
    let (a, b) = (option_env!("NOXEN_GOOGLE_ID")?, option_env!("NOXEN_GOOGLE_SECRET")?);
    a.ends_with(".apps.googleusercontent.com").then(|| (a.to_string(), b.to_string()))
}

fn swap(form: &[(&str, &str)]) -> Result<Value, String> {
    match ureq::post(TOKEN).timeout(Duration::from_secs(20)).send_form(form) {
        Ok(r) => r.into_json().map_err(|_| "Google's answer could not be read".into()),
        Err(ureq::Error::Status(_, r)) => {
            let t = r.into_string().unwrap_or_default();
            Err(if t.contains("invalid_grant") { "Google wants you to sign in again" } else { "Google did not take the key" }.into())
        }
        Err(e) => Err(failed(e)),
    }
}

fn keep_pass(v: &Value) -> Option<String> {
    let t = v["access_token"].as_str()?.to_string();
    let s = v["expires_in"].as_u64().unwrap_or(3000).saturating_sub(120);
    *PASS.lock().unwrap_or_else(|e| e.into_inner()) = Some((t.clone(), std::time::Instant::now() + Duration::from_secs(s)));
    Some(t)
}

fn pass() -> Result<String, String> {
    if let Some((t, end)) = &*PASS.lock().unwrap_or_else(|e| e.into_inner()) {
        if std::time::Instant::now() < *end {
            return Ok(t.clone());
        }
    }
    let (Some((id, secret)), Some(keep)) = (own_key(), crate::vault::get("google_token")) else {
        return Err(if crate::vault::unlocked() { "Sign in first" } else { "Unlock the tablet first" }.into());
    };
    let v = swap(&[("client_id", &id), ("client_secret", &secret), ("refresh_token", &keep), ("grant_type", "refresh_token")])?;
    keep_pass(&v).ok_or_else(|| "Google's answer could not be read".into())
}

/// For whole files: no limit on the time in all, only on silence
fn long() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(15)).timeout_read(Duration::from_secs(60)).timeout_write(Duration::from_secs(60)).build()
}

fn get(url: &str) -> Result<Value, String> {
    ureq::get(url).set("Authorization", &format!("Bearer {}", pass()?)).timeout(Duration::from_secs(25)).call().map_err(failed)?.into_json().map_err(|_| "Google's answer could not be read".into())
}

/// The name, the picture and the room that is left
fn read_who() -> Result<(), String> {
    let v = get(&format!("{API}/about?fields=user(displayName,emailAddress,photoLink),storageQuota(limit,usage)"))?;
    let n = |x: &Value| x.as_str().and_then(|t| t.parse().ok()).unwrap_or(0);
    let w = Who {
        name: v["user"]["displayName"].as_str().unwrap_or("Google").to_string(),
        mail: v["user"]["emailAddress"].as_str().unwrap_or("").to_string(),
        used: n(&v["storageQuota"]["usage"]),
        total: n(&v["storageQuota"]["limit"]),
        web: false,
    };
    keep_who(&w, v["user"]["photoLink"].as_str().unwrap_or(""))
}

fn keep_who(w: &Who, photo: &str) -> Result<(), String> {
    let d = dir();
    std::fs::create_dir_all(&d).map_err(|_| "No room on the tablet")?;
    if let Some(p) = photo_at(photo) {
        let mut b = Vec::new();
        if let Ok(r) = ureq::get(&p).timeout(Duration::from_secs(15)).call() {
            if r.into_reader().take(1 << 20).read_to_end(&mut b).is_ok() && image::load_from_memory(&b).is_ok() {
                let _ = std::fs::write(d.join("photo"), &b);
            }
        }
    }
    std::fs::write(d.join("who.json"), serde_json::to_string(w).unwrap_or_default()).map_err(|_| "No room on the tablet".into())
}

/// The picture's address, only at Google, asked for large enough to be sharp
fn photo_at(p: &str) -> Option<String> {
    let host = p.strip_prefix("https://")?.split('/').next()?;
    if !host.ends_with(".googleusercontent.com") {
        return None;
    }
    Some(p.rsplit_once("=s").map_or(p.to_string(), |(a, _)| format!("{a}=s160")))
}

/// Told by the browser: Google's page shows this person
pub fn from_browser(name: String, mail: String, pic: String) {
    let old = who();
    // the fuller sign-in knows better
    if signed_in() || !mail.contains('@') || mail.len() > 200 {
        return;
    }
    if old.is_some_and(|w| w.name == name && w.mail == mail) && (pic.is_empty() || dir().join("photo").exists()) {
        return;
    }
    crate::bg(move || {
        let _ = std::fs::remove_file(dir().join("photo"));
        let w = Who { name: if name.is_empty() { mail.clone() } else { name.chars().take(80).collect() }, mail, web: true, ..Default::default() };
        let r = keep_who(&w, &pic);
        controller::toast_any(&tr(r.as_ref().map_or_else(|e| e.as_str(), |_| "Signed in")));
        redraw();
    });
}

fn finish(code: &str, verifier: &str, port: u16) -> Result<(), String> {
    let (id, secret) = own_key().ok_or("The key is not there")?;
    let v = swap(&[("client_id", &id), ("client_secret", &secret), ("code", code), ("code_verifier", verifier), ("grant_type", "authorization_code"), ("redirect_uri", &back(port))])?;
    let keep = v["refresh_token"].as_str().ok_or("Google did not give a lasting pass, try again")?;
    if !crate::vault::set("google_token", Some(keep)) {
        return Err("Unlock the tablet first".into());
    }
    keep_pass(&v);
    read_who()
}

/// Google's page in the browser; the answer comes to a door only this
/// tablet can reach, open for five minutes
fn sign_in(ui: &AppWindow) {
    let Some((id, _)) = own_key() else {
        // Google's page, and after it the one with the name and the picture
        return crate::ctl_wl::open_url(ui, "https://accounts.google.com/ServiceLogin?continue=https%3A%2F%2Fmyaccount.google.com%2F");
    };
    let (Some(state), Some(verifier)) = (random(), random()) else { return };
    let Ok(door) = std::net::TcpListener::bind(("127.0.0.1", 0)) else { return controller::toast(ui, "It did not work, try again") };
    let port = door.local_addr().map_or(0, |a| a.port());
    let _ = door.set_nonblocking(true);
    *WAITING.lock().unwrap_or_else(|e| e.into_inner()) = Some((state.clone(), verifier.clone(), port));
    let me = TURN.fetch_add(1, Relaxed) + 1;
    let url = auth_url(&id, &state, &verifier, port);
    std::thread::spawn(move || {
        let end = std::time::Instant::now() + Duration::from_secs(300);
        while std::time::Instant::now() < end && TURN.load(Relaxed) == me {
            let Ok((mut s, _)) = door.accept() else {
                std::thread::sleep(Duration::from_millis(300));
                continue;
            };
            let _ = s.set_nonblocking(false);
            let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
            let mut b = [0u8; 4096];
            let n = s.read(&mut b).unwrap_or(0);
            let line = String::from_utf8_lossy(&b[..n]).lines().next().unwrap_or("").to_string();
            let code = code_in(&line, &state);
            let refused = line.contains("error=");
            let t = tr(if code.is_some() { "Done. You can go back to Settings" } else { "Not signed in" });
            let t = format!("<!doctype html><meta charset=utf-8><meta name=viewport content=\"width=device-width\"><body style=\"font:22px system-ui;text-align:center;padding-top:30vh\">{t}");
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{t}", t.len());
            if let Some(c) = code {
                end_sign_in(finish(&c, &verifier, port));
                return;
            }
            if refused {
                end_sign_in(Err("Not signed in".into()));
                return;
            }
        }
    });
    crate::ctl_wl::open_url(ui, &url);
}

fn end_sign_in(r: Result<(), String>) {
    TURN.fetch_add(1, Relaxed);
    *WAITING.lock().unwrap_or_else(|e| e.into_inner()) = None;
    controller::toast_any(&tr(match &r {
        Ok(()) => "Signed in",
        Err(e) => e,
    }));
    redraw();
}

/// The address the browser of another device ended on
pub fn pasted(t: &str) {
    let Some((state, verifier, port)) = WAITING.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return controller::toast_any(&tr("Start the sign-in first")) };
    match code_in(t.trim(), &state) {
        Some(c) => crate::bg(move || end_sign_in(finish(&c, &verifier, port))),
        None => controller::toast_any(&tr("That is not the address")),
    }
}

fn sign_out(ui: &AppWindow) {
    if who().is_some_and(|w| w.web) {
        crate::ctl_wl::open_url(ui, "https://accounts.google.com/Logout");
    }
    TURN.fetch_add(1, Relaxed);
    let keep = crate::vault::get("google_token");
    crate::vault::set("google_token", None);
    *PASS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let _ = std::fs::remove_file(dir().join("who.json"));
    let _ = std::fs::remove_file(dir().join("photo"));
    let mut n = now();
    n.path.clear();
    n.items.clear();
    n.query.clear();
    n.asked = false;
    drop(n);
    if let Some(t) = keep {
        crate::bg(move || {
            let _ = ureq::post("https://oauth2.googleapis.com/revoke").timeout(Duration::from_secs(15)).send_form(&[("token", &t)]);
        });
    }
    controller::toast_any(&tr("Signed out"));
    redraw();
}

// ---------- Drive ----------

fn redraw() {
    let _ = slint::invoke_from_event_loop(|| {
        if let Some(ui) = ui_handle() {
            card(&ui);
            crate::ctl_settings::refresh(&ui);
        }
    });
}

/// What is in the folder on the page, or what was looked for
fn load() {
    let q = {
        let mut n = now();
        n.busy = true;
        n.word.clear();
        n.items.clear();
        if n.query.is_empty() { format!("'{}' in parents and trashed = false", n.path.last().map_or("root", |p| p.0.as_str())) } else { format!("name contains '{}' and trashed = false", quoted(&n.query)) }
    };
    redraw();
    let me = TURN.fetch_add(1, Relaxed) + 1;
    crate::bg(move || {
        let r = get(&format!("{API}/files?q={}&orderBy=folder,name_natural&pageSize=300&fields=files(id,name,mimeType,size,modifiedTime)", enc(&q)));
        // another folder was opened meanwhile
        if TURN.load(Relaxed) != me {
            return;
        }
        let mut n = now();
        n.busy = false;
        match r {
            Ok(v) => n.items = items_in(&v),
            Err(e) => n.word = e,
        }
        drop(n);
        redraw();
    });
}

fn download(i: &Item) -> Result<PathBuf, String> {
    let url = if i.kind.starts_with("application/vnd.google-apps.") { format!("{API}/files/{}/export?mimeType=application%2Fpdf", i.id) } else { format!("{API}/files/{}?alt=media", i.id) };
    let r = long().get(&url).set("Authorization", &format!("Bearer {}", pass()?)).call();
    let r = r.map_err(failed)?;
    let d = crate::files::home().join("Downloads").join("Google Drive");
    std::fs::create_dir_all(&d).map_err(|_| "No room on the tablet")?;
    let to = d.join(file_name(&i.name, &i.kind));
    let part = d.join(format!(".{}.part", i.id));
    let done = (|| {
        let mut f = std::fs::File::create(&part)?;
        let n = std::io::copy(&mut r.into_reader(), &mut f)?;
        f.sync_all()?;
        if i.size > 0 && n != i.size {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        std::fs::rename(&part, &to)
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
        return Err("It stopped halfway, try again".into());
    }
    Ok(to)
}

/// A file into the folder that is open (the top when none is)
fn upload(p: &Path, folder: &str) -> Result<(), String> {
    let mut f = std::fs::File::open(p).map_err(|_| "The file does not open")?;
    let len = f.metadata().map_err(|_| "The file does not open")?.len();
    let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let r = ureq::post(UPLOAD)
        .set("Authorization", &format!("Bearer {}", pass()?))
        .set("X-Upload-Content-Length", &len.to_string())
        .timeout(Duration::from_secs(25))
        .send_json(json!({ "name": name, "parents": [folder] }))
        .map_err(failed)?;
    let at = r.header("Location").filter(|l| l.starts_with("https://www.googleapis.com/")).ok_or("Google's answer could not be read")?.to_string();
    long().put(&at).set("Content-Length", &len.to_string()).send(&mut f).map_err(failed)?;
    Ok(())
}

/// "Save to Google Drive" in Files
pub fn send(list: Vec<PathBuf>) {
    let folder = now().path.last().map_or("root".to_string(), |p| p.0.clone());
    crate::plus::work("Google Drive", move || {
        for p in &list {
            upload(p, &folder)?;
        }
        list.into_iter().next().ok_or_else(|| "Nothing was chosen".into())
    });
}

// ---------- The tablet's last place ----------

fn place_text(when: &str, battery: i32, at: Option<(f64, f64)>, net: &str) -> String {
    let mut t = format!("NOXEN OS tablet\nSeen: {when}\nBattery: {battery}%\n");
    match at {
        Some((a, b)) => t += &format!("Place: https://maps.google.com/?q={a:.5},{b:.5}\n"),
        None => t += "Place: not known (GPS off, or indoors)\n",
    }
    if !net.is_empty() {
        t += &format!("Wi-Fi: {net}\n");
    }
    t
}

fn put_place(text: &str) -> Result<(), String> {
    let v = get(&format!("{API}/files?q={}&pageSize=1&fields=files(id)", enc(&format!("name = '{}' and 'root' in parents and trashed = false", quoted(PLACE)))))?;
    let id = match v["files"][0]["id"].as_str().filter(|i| good_id(i)) {
        Some(i) => i.to_string(),
        None => {
            let r = ureq::post(&format!("{API}/files?fields=id")).set("Authorization", &format!("Bearer {}", pass()?)).timeout(Duration::from_secs(20)).send_json(json!({ "name": PLACE, "mimeType": "text/plain" }));
            let v: Value = r.map_err(failed)?.into_json().map_err(|_| "Google's answer could not be read")?;
            v["id"].as_str().filter(|i| good_id(i)).ok_or("Google's answer could not be read")?.to_string()
        }
    };
    ureq::request("PATCH", &format!("https://www.googleapis.com/upload/drive/v3/files/{id}?uploadType=media"))
        .set("Authorization", &format!("Bearer {}", pass()?))
        .set("Content-Type", "text/plain; charset=utf-8")
        .timeout(Duration::from_secs(20))
        .send_string(text)
        .map_err(failed)?;
    Ok(())
}

/// Every half hour, only when it was turned on
pub fn tick(ui: &AppWindow, on: bool) {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    if !on || !signed_in() {
        return;
    }
    {
        let mut l = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if !crate::hand::turn_now(*l, 1800) {
            return;
        }
        *l = Some(std::time::Instant::now());
    }
    place(ui, false);
}

fn place(ui: &AppWindow, tell: bool) {
    if PLACING.swap(true, Relaxed) {
        return;
    }
    let battery = ui.global::<crate::Sys>().get_battery();
    crate::bg(move || {
        let net = if crate::system::wifi_connected() { crate::system::wifi_scan().into_iter().find(|n| n.active).map(|n| n.ssid).unwrap_or_default() } else { String::new() };
        let r = put_place(&place_text(&chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(), battery, crate::modem::location(), &net));
        PLACING.store(false, Relaxed);
        if tell {
            controller::toast_any(&tr(match &r {
                Ok(()) => "Written into your Drive",
                Err(e) => e,
            }));
        }
    });
}

// ---------- Settings ----------

/// The card at the top of Settings
pub fn card(ui: &AppWindow) {
    let g = ui.global::<Settings>();
    match who() {
        Some(w) => {
            g.set_acct_name(w.name.into());
            g.set_acct_mail(w.mail.into());
            let img = std::fs::read(dir().join("photo")).ok().and_then(|b| image::load_from_memory(&b).ok()).map(|i| {
                let i = i.resize_to_fill(112, 112, image::imageops::FilterType::Triangle).to_rgba8();
                Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(i.as_raw(), 112, 112))
            });
            g.set_acct_photo(img.is_some());
            g.set_acct_pic(img.unwrap_or_default());
        }
        None => {
            g.set_acct_name("".into());
            g.set_acct_mail("".into());
            g.set_acct_photo(false);
            g.set_acct_pic(Image::default());
        }
    }
}

pub fn page(ui: &AppWindow, st: &controller::State, key: &str) -> Option<(String, Vec<SRow>)> {
    let i = ui.global::<Icons>();
    let mut v = Vec::new();
    match key {
        "google" => {
            match who() {
                Some(w) if w.web => {
                    v.push(note(&format!("{}\n{}", w.name, w.mail)));
                    v.push(row_act("pl:gdweb", "Google Drive", "Your files, to open, download and add to", i.get_cloud_f()));
                    v.push(row_act("pl:gdfindweb", "Find my devices", "Google's map of your phones", i.get_search()));
                    v.push(h("Account"));
                    v.push(row_act("pl:gdout", "Sign out", "In the browser too", i.get_close()));
                }
                Some(w) => {
                    v.push(note(&format!("{}\n{}", w.name, w.mail)));
                    let room = if w.total > 0 { format!("{} / {}", crate::files::human_size(w.used), crate::files::human_size(w.total)) } else { crate::files::human_size(w.used) };
                    v.push(nav("nav:gdrive", "Google Drive", &room, i.get_cloud_f()));
                    v.push(h("Find the tablet"));
                    v.push(sw("p:nx_drivefind", "Write its last place into my Drive", "Every half hour while it is awake: time, battery, Wi-Fi name and GPS place", pb(st, "nx_drivefind", false)));
                    v.push(row_act("pl:gdplace", "Write it now", PLACE, i.get_restart()));
                    v.push(h("Account"));
                    v.push(row_act("pl:gdout", "Sign out", "Google's pass is given back and forgotten here", i.get_close()));
                }
                None => {
                    v.push(note("Your name and picture here, and Google Drive for your files. You sign in on Google's own page, NOXEN never sees the password"));
                    v.push(row_act("pl:gdin", "Sign in with Google", "", i.get_account_f()));
                    if own_key().is_some() {
                        v.push(row_act("pl:gdpaste", "I signed in on another device", "Paste the address its browser ended on", i.get_edit_f()));
                    }
                }
            }
            Some((tr("Google account"), v))
        }
        "gdrive" => {
            if signed_in() && !std::mem::replace(&mut now().asked, true) {
                // after this: the page is being made
                slint::Timer::single_shot(Duration::ZERO, load);
            }
            let n = now();
            let looked = !n.query.is_empty();
            if !n.path.is_empty() || looked {
                v.push(row_act("pl:gdup", "Back", "", i.get_back()));
            }
            v.push(row_act("pl:gdfind", "Search in Drive", if looked { &n.query } else { "" }, i.get_search()));
            v.push(row_act("pl:gdagain", "Refresh", "To add files: hold them in Files, More, Google Drive", i.get_restart()));
            if n.busy {
                v.push(note("Loading…"));
            } else if !n.word.is_empty() {
                v.push(note(&n.word));
            } else if n.items.is_empty() {
                v.push(note("Nothing here"));
            } else {
                v.push(h(n.path.last().map_or("My Drive", |p| p.1.as_str())));
            }
            for (k, f) in n.items.iter().enumerate() {
                let folder = f.kind == FOLDER;
                let sub = if folder { String::new() } else if f.size > 0 { format!("{} · {}", crate::files::human_size(f.size), f.when) } else { f.when.clone() };
                v.push(row_act(&format!("pl:gdo:{k}"), &f.name, &sub, if folder { i.get_folder_f() } else { i.get_download() }));
            }
            Some((n.path.last().map_or("Google Drive".to_string(), |p| p.1.clone()), v))
        }
        _ => None,
    }
}

pub fn find(t: &str) {
    now().query = t.trim().chars().take(80).collect();
    load();
}

/// True when it was one of these
pub fn act(ui: &AppWindow, k: &str, arg: &str) -> bool {
    match k {
        "gdweb" => crate::ctl_wl::open_url(ui, "https://drive.google.com/drive/my-drive"),
        "gdfindweb" => crate::ctl_wl::open_url(ui, "https://www.google.com/android/find"),
        "gdin" => sign_in(ui),
        "gdout" => sign_out(ui),
        "gdplace" => place(ui, true),
        "gdagain" => load(),
        "gdup" => {
            let mut n = now();
            if n.query.is_empty() {
                n.path.pop();
            }
            n.query.clear();
            drop(n);
            load();
        }
        "gdo" => {
            let Some(f) = arg.parse::<usize>().ok().and_then(|x| now().items.get(x).cloned()) else { return true };
            if f.kind == FOLDER {
                let mut n = now();
                n.query.clear();
                n.path.push((f.id, f.name));
                drop(n);
                load();
            } else {
                crate::plus::work("Google Drive", move || download(&f));
            }
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_challenge_is_the_one_of_the_standard() {
        // RFC 7636, appendix B
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!(b64(b"f"), "Zg");
        assert_eq!(b64(b"fo"), "Zm8");
        assert_eq!(b64(b"foo"), "Zm9v");
    }

    #[test]
    fn only_this_sign_in_is_taken() {
        assert_eq!(code_in("GET /?state=abc&code=4%2F0Ax HTTP/1.1", "abc").as_deref(), Some("4/0Ax"));
        assert_eq!(code_in("http://127.0.0.1:4000/?code=xy&state=abc#", "abc").as_deref(), Some("xy"));
        assert_eq!(code_in("GET /?state=other&code=1 HTTP/1.1", "abc"), None);
        assert_eq!(code_in("GET /?state=abc&error=access_denied HTTP/1.1", "abc"), None);
        assert_eq!(code_in("GET /favicon.ico HTTP/1.1", "abc"), None);
    }

    #[test]
    fn keys_and_names() {
        assert_eq!(photo_at("https://lh3.googleusercontent.com/a/x=s32-c-mo").as_deref(), Some("https://lh3.googleusercontent.com/a/x=s160"));
        assert!(photo_at("https://lh3.googleusercontent.com.evil.org/a").is_none() && photo_at("http://lh3.googleusercontent.com/a").is_none());
        assert_eq!(file_name("../../etc/passwd", "text/plain"), "_.._etc_passwd");
        assert_eq!(file_name("Plan", "application/vnd.google-apps.document"), "Plan.pdf");
        assert_eq!(file_name("...", "x"), "file");
        assert_eq!(quoted("it's"), "it\\'s");
        assert!(good_id("1aB-_9") && !good_id("a/b") && !good_id(""));
    }

    #[test]
    fn lists() {
        let v = json!({"files": [{"id": "a1", "name": "Work", "mimeType": FOLDER, "modifiedTime": "2026-12-20T10:00:00Z"}, {"id": "b/2", "name": "bad"}, {"id": "c3", "name": "x.pdf", "mimeType": "application/pdf", "size": "2048"}]});
        let l = items_in(&v);
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].when.as_str(), l[1].size), ("2026-12-20", 2048));
        assert!(place_text("2026-12-25 07:00", 80, Some((30.04442, 31.23571)), "Home").contains("?q=30.04442,31.23571"));
    }
}
