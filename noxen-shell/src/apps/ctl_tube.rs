//! YouTube, native: lists, search and the picture are the interface's own, no
//! browser and no page of scripts. YouTube's data API answers with the lists
//! and with the video's own stream (H.264 up to 720p, which this processor
//! plays without dropping a frame), GStreamer plays it.
//!
//! No account: channels are followed here, on the tablet, and the home is made
//! from what was watched here. Closed, it leaves nothing in memory.
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};

use crate::controller;
use crate::player::{Event, Player};
use crate::{AppWindow, Tube, TubeItem};

const UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36";
const MAX_HEIGHT: u32 = 720;
/// a picture of a list: this size, corners already round (a round clip costs
/// the GPU a layer for each card)
const THUMB: (u32, u32) = (320, 180);
const THUMB_R: f32 = 15.0;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Vid {
    id: String,
    title: String,
    ch: String,
    /// "1.2M views · 3 years ago"
    info: String,
    dur: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    history: Vec<Vid>,
    later: Vec<Vid>,
    /// channel id, name
    follow: Vec<(String, String)>,
}

#[derive(Default)]
struct St {
    saved: Option<Saved>,
    list: Vec<Vid>,
    next: Vec<Vid>,
    now: Vid,
    channel: String,
    player: Option<Player>,
    /// when the page last said it is there
    seen: Option<Instant>,
    tries: u32,
    uri: String,
}

thread_local! {
    static ST: RefCell<St> = RefCell::new(St::default());
    static WATCH: slint::Timer = slint::Timer::default();
}
/// the newest question asked: older answers are thrown away
static LIST_NO: AtomicU64 = AtomicU64::new(0);
static PLAY_NO: AtomicU64 = AtomicU64::new(0);
/// a picture is on its way to the screen: the next one waits, never a queue
static FRAME: AtomicBool = AtomicBool::new(false);
static PLAYING: AtomicBool = AtomicBool::new(false);
static VISITOR: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// A video plays: the screen stays on
pub fn playing() -> bool {
    PLAYING.load(Relaxed)
}

fn file() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share/noxen/tube.json"))
}

fn saved<R>(f: impl FnOnce(&mut Saved) -> R) -> R {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let v = s.saved.get_or_insert_with(|| file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default());
        f(v)
    })
}

fn save() {
    let text = saved(|s| serde_json::to_string(s).ok());
    if let (Some(p), Some(t)) = (file(), text) {
        std::thread::spawn(move || {
            let new = p.with_extension("new");
            if std::fs::write(&new, t).is_ok() {
                let _ = std::fs::rename(new, p);
            }
        });
    }
}

fn with_ui(f: impl FnOnce(&AppWindow) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = controller::ui_handle() {
            f(&ui);
        }
    });
}

// ---------------------------------------------------------------- YouTube

/// (name, version, more of the client, its user agent)
fn client(vision: bool) -> Value {
    if vision {
        // the one app that is given one list with every size, at once
        json!({"clientName": "VISIONOS", "clientVersion": "0.1", "deviceMake": "Apple", "deviceModel": "RealityDevice14,1", "osName": "visionOS", "osVersion": "1.3.21O771"})
    } else {
        json!({"clientName": "WEB", "clientVersion": "2.20251201.00.00"})
    }
}

fn api(what: &str, mut body: Value, vision: bool) -> Option<Value> {
    if !crate::perms::allowed("tube", "net") {
        return None;
    }
    let mut c = client(vision);
    c["hl"] = "en".into();
    c["gl"] = "US".into();
    let vd = VISITOR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut req = ureq::post(&format!("https://www.youtube.com/youtubei/v1/{what}?prettyPrint=false")).set("User-Agent", UA).timeout(Duration::from_secs(12));
    if !vd.is_empty() {
        c["visitorData"] = vd.clone().into();
        req = req.set("X-Goog-Visitor-Id", &vd);
    }
    body["context"] = json!({ "client": c });
    let v: Value = req.send_json(body).ok()?.into_json().ok()?;
    if vd.is_empty() {
        if let Some(n) = v["responseContext"]["visitorData"].as_str() {
            *VISITOR.lock().unwrap_or_else(|e| e.into_inner()) = n.into();
        }
    }
    Some(v)
}

fn words(t: &Value) -> String {
    if let Some(s) = t["simpleText"].as_str() {
        return s.into();
    }
    t["runs"].as_array().map(|r| r.iter().filter_map(|x| x["text"].as_str()).collect()).unwrap_or_default()
}

fn join(a: &str, b: &str) -> String {
    [a.trim(), b.trim()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ")
}

/// the first text under a key, however deep
fn deep<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(o) => o.get(key).or_else(|| o.values().find_map(|x| deep(x, key))),
        Value::Array(a) => a.iter().find_map(|x| deep(x, key)),
        _ => None,
    }
}

/// Every video of an answer, in its order: search's kind and the kind of
/// the list beside a video. No shorts, no live ones to come
fn videos(v: &Value, out: &mut Vec<Vid>) {
    let mut add = |x: Vid| {
        if x.id.len() == 11 && !x.title.is_empty() && !out.iter().any(|o| o.id == x.id) {
            out.push(x);
        }
    };
    match v {
        Value::Object(o) => {
            if let Some(r) = o.get("videoRenderer") {
                let live = r["lengthText"].is_null();
                add(Vid {
                    id: r["videoId"].as_str().unwrap_or_default().into(),
                    title: words(&r["title"]),
                    ch: words(&r["ownerText"]),
                    info: join(&words(&r["shortViewCountText"]), &words(&r["publishedTimeText"])),
                    dur: if live { "LIVE".into() } else { words(&r["lengthText"]) },
                });
            } else if let Some(r) = o.get("lockupViewModel") {
                let kind = r["contentType"].as_str().unwrap_or("LOCKUP_CONTENT_TYPE_VIDEO");
                let m = &r["metadata"]["lockupMetadataViewModel"];
                let rows = m["metadata"]["contentMetadataViewModel"]["metadataRows"].as_array().cloned().unwrap_or_default();
                let row = |i: usize| -> Vec<String> {
                    rows.get(i).and_then(|r| r["metadataParts"].as_array()).map(|p| p.iter().filter_map(|x| x["accessibilityLabel"].as_str().or(x["text"]["content"].as_str())).map(|s| s.trim().to_string()).collect()).unwrap_or_default()
                };
                if kind == "LOCKUP_CONTENT_TYPE_VIDEO" {
                    add(Vid {
                        id: r["contentId"].as_str().unwrap_or_default().into(),
                        title: m["title"]["content"].as_str().unwrap_or_default().into(),
                        ch: row(0).join(" "),
                        info: row(1).join(" · "),
                        dur: deep(&r["contentImage"], "thumbnailBadgeViewModel").and_then(|b| b["text"].as_str()).unwrap_or_default().into(),
                    });
                }
            } else {
                o.values().for_each(|x| videos(x, out));
            }
        }
        Value::Array(a) => a.iter().for_each(|x| videos(x, out)),
        _ => {}
    }
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&")
}

/// A followed channel's newest videos: its small public feed (15, 20 KB)
fn feed(text: &str) -> Vec<(String, Vid)> {
    let tag = |t: &str, name: &str| -> String {
        let (a, b) = (format!("<{name}>"), format!("</{name}>"));
        t.split_once(&a).and_then(|x| x.1.split_once(&b)).map(|x| unescape(x.0)).unwrap_or_default()
    };
    let ch = tag(text, "title");
    text.split("<entry>")
        .skip(1)
        .map(|e| {
            let when = tag(e, "published");
            let day = when.get(..10).unwrap_or_default().to_string();
            (when, Vid { id: tag(e, "yt:videoId"), title: tag(e, "title"), ch: ch.clone(), info: day, dur: String::new() })
        })
        .filter(|(_, v)| v.id.len() == 11)
        .collect()
}

/// The list of sizes cut down to one H.264 picture and its sound. Left to
/// choose, the player takes VP9, which this processor decodes at 4 frames a
/// second
fn pick(master: &str, max: u32) -> Option<String> {
    let lines: Vec<&str> = master.lines().collect();
    let part = |l: &str, k: &str| l.split_once(k).map(|x| x.1.split(['"', ',']).next().unwrap_or_default().to_string());
    let mut best: Option<(u32, &str, &str)> = None;
    for (i, l) in lines.iter().enumerate() {
        if !l.starts_with("#EXT-X-STREAM-INF") || !l.contains("avc1") {
            continue;
        }
        let Some(url) = lines.get(i + 1).filter(|u| u.starts_with("https://")) else { continue };
        let h = part(l, "RESOLUTION=").and_then(|r| r.split_once('x').and_then(|x| x.1.parse::<u32>().ok())).unwrap_or(0);
        // later in the list at the same size: better sound
        if h > 0 && h <= max && best.is_none_or(|b| h >= b.0) {
            best = Some((h, l, url));
        }
    }
    let (_, inf, url) = best?;
    let mut out = vec!["#EXTM3U".to_string(), "#EXT-X-INDEPENDENT-SEGMENTS".into()];
    if let Some(g) = part(inf, "AUDIO=\"") {
        let group = format!("GROUP-ID=\"{g}\"");
        out.push(lines.iter().find(|l| l.starts_with("#EXT-X-MEDIA") && l.contains("TYPE=AUDIO") && l.contains(&group))?.to_string());
    }
    // no groups that are not in this list
    let inf: Vec<&str> = split_attrs(inf).into_iter().filter(|a| !a.starts_with("SUBTITLES=") && !a.starts_with("CLOSED-CAPTIONS=")).collect();
    out.push(inf.join(","));
    out.push(url.to_string());
    Some(out.join("\n") + "\n")
}

/// at the commas outside quotes
fn split_attrs(l: &str) -> Vec<&str> {
    let (mut v, mut from, mut q) = (Vec::new(), 0, false);
    for (i, c) in l.char_indices() {
        match c {
            '"' => q = !q,
            ',' if !q => {
                v.push(&l[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    v.push(&l[from..]);
    v
}

struct Found {
    uri: String,
    channel: String,
    title: String,
    ch: String,
}

/// The video's own stream; Err: the words YouTube gives for it
fn find(id: &str) -> Result<Found, String> {
    let ask = || api("player", json!({"videoId": id, "contentCheckOk": true, "racyCheckOk": true}), true);
    let none = || "No connection to YouTube".to_string();
    if VISITOR.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
        let _ = api("search", json!({"query": "music"}), false);
    }
    let r = ask().ok_or_else(none)?;
    let d = &r["videoDetails"];
    let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let Some(list) = r["streamingData"]["hlsManifestUrl"].as_str() else {
        let why = s(&r["playabilityStatus"]["reason"]);
        return Err(if why.is_empty() { "YouTube did not give this video".into() } else { why });
    };
    let master = ureq::get(list).set("User-Agent", UA).timeout(Duration::from_secs(10)).call().ok().and_then(|r| r.into_string().ok()).ok_or_else(none)?;
    // a live one has its sound inside: the whole list, the player chooses
    let text = pick(&master, MAX_HEIGHT).ok_or("No picture this tablet can play")?;
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    // two names in turn: the player may still read the last one
    let p = dir.join(format!("noxen-tube-{}.m3u8", PLAY_NO.load(Relaxed) % 2));
    std::fs::write(&p, text).map_err(|e| e.to_string())?;
    let uri = crate::media::file_uri(&p).ok_or("path")?.to_string();
    Ok(Found { uri, channel: s(&d["channelId"]), title: s(&d["title"]), ch: s(&d["author"]) })
}

// ---------------------------------------------------------------- pictures

fn round(img: &mut image::RgbaImage, r: f32) {
    let (w, h) = (img.width() as f32, img.height() as f32);
    for (x, y, p) in img.enumerate_pixels_mut() {
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        let (dx, dy) = ((r - x).max(x - (w - r)).max(0.0), (r - y).max(y - (h - r)).max(0.0));
        let a = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
        if a < 1.0 {
            // colours already multiplied, as the renderer wants them
            p.0 = p.0.map(|c| (c as f32 * a) as u8);
        }
    }
}

fn thumb(id: &str) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    use std::io::Read;
    let mut b = Vec::new();
    ureq::get(&format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg")).timeout(Duration::from_secs(12)).call().ok()?.into_reader().take(400_000).read_to_end(&mut b).ok()?;
    let mut i = image::load_from_memory(&b).ok()?.to_rgba8();
    if i.dimensions() != THUMB {
        i = image::imageops::thumbnail(&i, THUMB.0, THUMB.1);
    }
    round(&mut i, THUMB_R);
    Some(SharedPixelBuffer::clone_from_slice(i.as_raw(), THUMB.0, THUMB.1))
}

/// The pictures of a list, four at a time; each comes to the screen alone.
/// They stop when another list was asked for
fn thumbs(vids: &[Vid], no: &'static AtomicU64, mine: u64, next: bool) {
    let ids: std::sync::Arc<Vec<String>> = std::sync::Arc::new(vids.iter().map(|v| v.id.clone()).collect());
    let at = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    for _ in 0..4 {
        let (ids, at) = (ids.clone(), at.clone());
        std::thread::spawn(move || loop {
            let i = at.fetch_add(1, Relaxed);
            if i >= ids.len() || no.load(Relaxed) != mine {
                return;
            }
            let Some(p) = thumb(&ids[i]) else { continue };
            with_ui(move |ui| put(ui, i, p, no, mine, next));
        });
    }
}

fn put(ui: &AppWindow, i: usize, p: SharedPixelBuffer<Rgba8Pixel>, no: &'static AtomicU64, mine: u64, next: bool) {
    if no.load(Relaxed) != mine {
        return;
    }
    let g = ui.global::<Tube>();
    let m = if next { g.get_next() } else { g.get_list() };
    if let Some(mut it) = m.row_data(i) {
        it.thumb = Image::from_rgba8_premultiplied(p);
        it.has_thumb = true;
        m.set_row_data(i, it);
    } else {
        // faster than its row (see `fill`)
        slint::Timer::single_shot(Duration::from_millis(120), move || with_ui(move |ui| put(ui, i, p, no, mine, next)));
    }
}

/// How many rows are there at once: what is seen first
const FIRST: usize = 6;

/// The rest of a list, two rows a time: all of them in one frame held the
/// screen for a tenth of a second (26/12)
fn fill(m: ModelRc<TubeItem>, v: Vec<Vid>, no: &'static AtomicU64, mine: u64) {
    if v.is_empty() {
        return;
    }
    slint::Timer::single_shot(Duration::from_millis(32), move || {
        if no.load(Relaxed) != mine {
            return;
        }
        let Some(l) = m.as_any().downcast_ref::<VecModel<TubeItem>>() else { return };
        let mut v = v;
        let rest = v.split_off(v.len().min(2));
        for it in model(&v).iter() {
            l.push(it);
        }
        fill(m, rest, no, mine);
    });
}

fn model(v: &[Vid]) -> ModelRc<TubeItem> {
    let items: Vec<TubeItem> = v
        .iter()
        .map(|v| TubeItem { id: v.id.as_str().into(), title: v.title.as_str().into(), ch: v.ch.as_str().into(), info: v.info.as_str().into(), dur: v.dur.as_str().into(), thumb: Image::default(), has_thumb: false })
        .collect();
    ModelRc::new(VecModel::from(items))
}

// ---------------------------------------------------------------- lists

const TOPICS: [(&str, &str); 9] = [
    ("Music", "music video"),
    ("Football", "football highlights"),
    ("Gaming", "gaming"),
    ("News", "news today"),
    ("Tech", "tech review"),
    ("Cooking", "easy recipes"),
    ("Comedy", "comedy"),
    ("Nature", "nature documentary 4k"),
    ("Learning", "explained documentary"),
];

fn show(ui: &AppWindow, v: Vec<Vid>, mine: u64) {
    let g = ui.global::<Tube>();
    g.set_loading(false);
    g.set_error(if v.is_empty() { "Nothing here. Check the Wi-Fi, or search for something else".into() } else { "".into() });
    let m = model(&v[..v.len().min(FIRST)]);
    g.set_list(m.clone());
    fill(m, v.iter().skip(FIRST).cloned().collect(), &LIST_NO, mine);
    thumbs(&v, &LIST_NO, mine, false);
    ST.with(|s| s.borrow_mut().list = v);
}

/// tab: 0 for you, 1 following, 2 later, 3 history, 4 and on the topics;
/// q: a search instead
fn load(ui: &AppWindow, tab: i32, q: &str) {
    let mine = LIST_NO.fetch_add(1, Relaxed) + 1;
    let g = ui.global::<Tube>();
    g.set_error("".into());
    if tab == 2 || tab == 3 {
        let v = saved(|s| if tab == 2 { s.later.clone() } else { s.history.clone() });
        show(ui, v, mine);
        if ST.with(|s| s.borrow().list.is_empty()) {
            g.set_error(if tab == 2 { "Tap the clock beside a video to keep it here" } else { "The videos you watch are listed here, only on this tablet" }.into());
        }
        return;
    }
    g.set_list(Default::default());
    g.set_loading(true);
    let (last, follow) = saved(|s| (s.history.first().map(|v| v.id.clone()), s.follow.clone()));
    if tab == 1 && follow.is_empty() {
        g.set_loading(false);
        g.set_error("Open a video and tap Follow: the channel's new videos come here, no account needed".into());
        return;
    }
    let q = if !q.is_empty() { q.to_string() } else { TOPICS.get((tab - 4).max(0) as usize).filter(|_| tab >= 4).map(|t| t.1.to_string()).unwrap_or_default() };
    std::thread::spawn(move || {
        let mut v = Vec::new();
        if tab == 1 && q.is_empty() {
            let jobs: Vec<_> = follow
                .into_iter()
                .take(40)
                .map(|(id, _)| {
                    std::thread::spawn(move || {
                        let t = ureq::get(&format!("https://www.youtube.com/feeds/videos.xml?channel_id={id}")).timeout(Duration::from_secs(10)).call().ok()?.into_string().ok()?;
                        Some(feed(&t))
                    })
                })
                .collect();
            let mut all: Vec<(String, Vid)> = jobs.into_iter().filter_map(|j| j.join().ok().flatten()).flatten().collect();
            all.sort_by(|a, b| b.0.cmp(&a.0));
            v = all.into_iter().map(|x| x.1).take(40).collect();
        } else if let (Some(id), true) = (&last, q.is_empty()) {
            // what goes with the last video watched here
            if let Some(r) = api("next", json!({ "videoId": id }), false) {
                videos(&r, &mut v);
            }
        }
        if v.is_empty() && tab != 1 {
            let q = if q.is_empty() { "trending this week".to_string() } else { q };
            if let Some(r) = api("search", json!({ "query": q }), false) {
                videos(&r, &mut v);
            }
        }
        v.truncate(40);
        with_ui(move |ui| {
            if LIST_NO.load(Relaxed) == mine {
                show(ui, v, mine);
            }
        });
    });
}

// ---------------------------------------------------------------- one video

fn marks(ui: &AppWindow) {
    let (id, ch) = ST.with(|s| {
        let s = s.borrow();
        (s.now.id.clone(), s.channel.clone())
    });
    let g = ui.global::<Tube>();
    let (f, l) = saved(|s| (s.follow.iter().any(|x| x.0 == ch), s.later.iter().any(|x| x.id == id)));
    g.set_followed(f);
    g.set_kept(l);
}

fn stop(ui: &AppWindow) {
    PLAY_NO.fetch_add(1, Relaxed);
    PLAYING.store(false, Relaxed);
    // the player goes away whole: its buffers are 30 MB and more
    let p = ST.with(|s| s.borrow_mut().player.take());
    if let Some(p) = p {
        std::thread::spawn(move || drop(p));
    }
    let g = ui.global::<Tube>();
    g.set_playing(false);
    g.set_waiting(false);
    g.set_has_frame(false);
    g.set_frame(Default::default());
}

fn start(ui: &AppWindow, uri: &str, at: u64) -> bool {
    let mine = PLAY_NO.load(Relaxed);
    FRAME.store(false, Relaxed);
    let p = Player::new(1280, move |w, h, data| {
        if FRAME.swap(true, Relaxed) {
            return;
        }
        // copied here, not on the interface's thread
        let b = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&data, w, h);
        let ok = slint::invoke_from_event_loop(move || {
            FRAME.store(false, Relaxed);
            if PLAY_NO.load(Relaxed) != mine {
                return;
            }
            if let Some(ui) = controller::ui_handle() {
                let g = ui.global::<Tube>();
                g.set_frame(Image::from_rgba8(b));
                if !g.get_has_frame() {
                    g.set_has_frame(true);
                    g.set_waiting(false);
                }
            }
        });
        if ok.is_err() {
            FRAME.store(false, Relaxed);
        }
    });
    let ok = match p {
        Ok(mut p) => {
            if at > 0 {
                p.start_at(at);
            }
            let ok = p.load_uri(uri).is_ok();
            // load_uri forgets the second to start from
            if at > 0 {
                p.start_at(at);
            }
            ST.with(|s| {
                let mut s = s.borrow_mut();
                s.player = Some(p);
                s.uri = uri.into();
            });
            ok
        }
        Err(e) => {
            eprintln!("tube: {e}");
            false
        }
    };
    PLAYING.store(ok, Relaxed);
    ui.global::<Tube>().set_playing(ok);
    ok
}

fn open(ui: &AppWindow, v: Vid) {
    stop(ui);
    let mine = PLAY_NO.load(Relaxed);
    let g = ui.global::<Tube>();
    g.set_title(v.title.as_str().into());
    g.set_channel(v.ch.as_str().into());
    g.set_info(v.info.as_str().into());
    g.set_problem("".into());
    g.set_waiting(true);
    g.set_progress(0.0);
    g.set_pos("0:00".into());
    g.set_dur(v.dur.as_str().into());
    g.set_speed("1x".into());
    g.set_next(Default::default());
    g.set_watching(true);
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.now = v.clone();
        s.channel.clear();
        s.next.clear();
        s.tries = 0;
        s.seen = Some(Instant::now());
    });
    marks(ui);
    // Music and the radio stop: one sound at a time
    ui.global::<crate::Audio>().invoke_stop();
    let id = v.id.clone();
    std::thread::spawn(move || {
        let r = find(&id);
        with_ui(move |ui| {
            if PLAY_NO.load(Relaxed) != mine {
                return;
            }
            let g = ui.global::<Tube>();
            match r {
                Ok(f) => {
                    ST.with(|s| {
                        let mut s = s.borrow_mut();
                        s.channel = f.channel;
                        if s.now.title.is_empty() {
                            s.now.title = f.title.clone();
                        }
                        if s.now.ch.is_empty() {
                            s.now.ch = f.ch.clone();
                        }
                    });
                    if g.get_title().is_empty() {
                        g.set_title(f.title.into());
                    }
                    g.set_channel(f.ch.into());
                    marks(ui);
                    let now = ST.with(|s| s.borrow().now.clone());
                    saved(|s| {
                        s.history.retain(|x| x.id != now.id);
                        s.history.insert(0, now);
                        s.history.truncate(100);
                    });
                    save();
                    if !start(ui, &f.uri, 0) {
                        g.set_waiting(false);
                        g.set_problem("The player did not start".into());
                    }
                }
                Err(e) => {
                    g.set_waiting(false);
                    g.set_problem(e.into());
                }
            }
        });
    });
    let id = v.id;
    std::thread::spawn(move || {
        let mut n = Vec::new();
        if let Some(r) = api("next", json!({ "videoId": id }), false) {
            videos(&r, &mut n);
        }
        n.retain(|x| x.id != id);
        n.truncate(20);
        with_ui(move |ui| {
            if PLAY_NO.load(Relaxed) != mine {
                return;
            }
            ui.global::<Tube>().set_next(model(&n));
            thumbs(&n, &PLAY_NO, mine, true);
            ST.with(|s| s.borrow_mut().next = n);
        });
    });
}

fn mmss(s: u64) -> String {
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Four times a second while the page is there
fn tick(ui: &AppWindow) {
    enum Do {
        Nothing,
        Again(String, u64),
        Ended,
        Failed(String),
    }
    let g = ui.global::<Tube>();
    let act = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.seen = Some(Instant::now());
        let Some(p) = s.player.as_ref() else { return Do::Nothing };
        let (pos, dur) = (p.position(), p.duration());
        let e = p.poll();
        if dur > 0 {
            g.set_pos(mmss(pos).into());
            g.set_dur(mmss(dur).into());
            g.set_progress((pos as f32 / dur as f32).min(1.0));
        }
        match e {
            // only music hands a next one over
            Event::None | Event::Next => Do::Nothing,
            Event::Eos => Do::Ended,
            Event::Error(e) => {
                s.tries += 1;
                eprintln!("tube: {e} at {pos}/{dur}, try {}", s.tries);
                // a part that did not come: on from the same second
                if s.tries <= 3 { Do::Again(s.uri.clone(), pos) } else { Do::Failed(e) }
            }
        }
    });
    match act {
        Do::Nothing => {}
        Do::Again(uri, at) => {
            g.set_waiting(true);
            start(ui, &uri, at);
        }
        Do::Ended => {
            PLAYING.store(false, Relaxed);
            g.set_playing(false);
            let next = ST.with(|s| s.borrow().next.first().cloned());
            if let (true, Some(v)) = (g.get_autoplay(), next) {
                open(ui, v);
            }
        }
        Do::Failed(e) => {
            stop(ui);
            g.set_problem(format!("The video stopped: {e}").into());
        }
    }
}

/// The page is gone (closed, another app in its place): the video stops at
/// once, the lists go after three minutes
fn watch(ui: &AppWindow) {
    let gone = ST.with(|s| s.borrow().seen.map(|t| t.elapsed()).unwrap_or_default());
    let g = ui.global::<Tube>();
    if gone > Duration::from_millis(1500) && ST.with(|s| s.borrow().player.is_some()) {
        stop(ui);
        g.set_watching(false);
        g.set_full(false);
    }
    if gone > Duration::from_secs(180) {
        LIST_NO.fetch_add(1, Relaxed);
        g.set_list(Default::default());
        g.set_next(Default::default());
        ST.with(|s| *s.borrow_mut() = St::default());
        WATCH.with(|t| t.stop());
    }
}

pub fn wire(ui: &AppWindow) {
    let g = ui.global::<Tube>();
    let names: Vec<slint::SharedString> = ["For you", "Following", "Later", "History"].into_iter().chain(TOPICS.iter().map(|t| t.0)).map(Into::into).collect();
    g.set_topics(ModelRc::new(VecModel::from(names)));
    macro_rules! on {
        ($set:ident, |$ui:ident $(, $a:ident)*| $b:expr) => {{
            let w = ui.as_weak();
            g.$set(move |$($a),*| {
                if let Some($ui) = w.upgrade() {
                    $b
                }
            });
        }};
    }
    on!(on_opened, |ui| {
        ST.with(|s| s.borrow_mut().seen = Some(Instant::now()));
        let w = ui.as_weak();
        WATCH.with(|t| {
            t.start(slint::TimerMode::Repeated, Duration::from_millis(1000), move || {
                if let Some(ui) = w.upgrade() {
                    watch(&ui);
                }
            })
        });
        if ST.with(|s| s.borrow().list.is_empty()) {
            let g = ui.global::<Tube>();
            load(&ui, g.get_tab(), "");
        }
    });
    on!(on_tick, |ui| tick(&ui));
    on!(on_choose, |ui, i| {
        ui.global::<Tube>().set_tab(i);
        load(&ui, i, "");
    });
    on!(on_search, |ui, q| {
        let q = q.trim().to_string();
        if !q.is_empty() {
            ui.global::<Tube>().set_tab(-1);
            // a link: the video itself
            match link(&q) {
                Some(id) => open(&ui, Vid { id, ..Default::default() }),
                None => load(&ui, -1, &q),
            }
        }
    });
    on!(on_open, |ui, i, next| {
        let v = ST.with(|s| {
            let s = s.borrow();
            if next { s.next.get(i as usize).cloned() } else { s.list.get(i as usize).cloned() }
        });
        if let Some(v) = v {
            open(&ui, v);
        }
    });
    on!(on_leave, |ui| {
        stop(&ui);
        let g = ui.global::<Tube>();
        g.set_full(false);
        g.set_watching(false);
    });
    on!(on_retry, |ui| {
        let v = ST.with(|s| s.borrow().now.clone());
        open(&ui, v);
    });
    on!(on_toggle, |ui| {
        let on = ST.with(|s| {
            let mut s = s.borrow_mut();
            let p = s.player.as_mut()?;
            // at the end: from the start again
            if !p.is_playing() && p.duration() > 0 && p.position() + 1 >= p.duration() {
                p.seek_fraction(0.0);
            }
            let on = !p.is_playing();
            p.set_playing(on);
            Some(on)
        });
        if let Some(on) = on {
            PLAYING.store(on, Relaxed);
            ui.global::<Tube>().set_playing(on);
        }
    });
    on!(on_seek, |ui, f| {
        ST.with(|s| {
            if let Some(p) = s.borrow().player.as_ref() {
                p.seek_fraction(f);
            }
        });
        ui.global::<Tube>().set_progress(f);
    });
    on!(on_jump, |ui, d| {
        ST.with(|s| {
            if let Some(p) = s.borrow().player.as_ref() {
                let all = p.duration();
                if all > 0 {
                    let to = (p.position() as i64 + d as i64).clamp(0, all as i64 - 1);
                    p.seek_fraction(to as f32 / all as f32);
                    ui.global::<Tube>().set_progress(to as f32 / all as f32);
                }
            }
        });
    });
    on!(on_next_speed, |ui| {
        let g = ui.global::<Tube>();
        let (t, r) = match g.get_speed().as_str() {
            "1x" => ("1.25x", 1.25),
            "1.25x" => ("1.5x", 1.5),
            "1.5x" => ("2x", 2.0),
            "2x" => ("0.75x", 0.75),
            _ => ("1x", 1.0),
        };
        g.set_speed(t.into());
        ST.with(|s| {
            if let Some(p) = s.borrow_mut().player.as_mut() {
                p.set_rate(r);
            }
        });
    });
    on!(on_follow, |ui| {
        let (id, name) = ST.with(|s| {
            let s = s.borrow();
            (s.channel.clone(), s.now.ch.clone())
        });
        if !id.is_empty() {
            saved(|s| {
                let n = s.follow.len();
                s.follow.retain(|x| x.0 != id);
                if s.follow.len() == n {
                    s.follow.insert(0, (id, name));
                }
            });
            save();
            marks(&ui);
        }
    });
    on!(on_keep, |ui| {
        let v = ST.with(|s| s.borrow().now.clone());
        saved(|s| {
            let n = s.later.len();
            s.later.retain(|x| x.id != v.id);
            if s.later.len() == n {
                s.later.insert(0, v);
            }
        });
        save();
        marks(&ui);
    });
    on!(on_forget, |ui| {
        saved(|s| s.history.clear());
        save();
        load(&ui, 3, "");
    });
}

/// The id in a link to a video
fn link(t: &str) -> Option<String> {
    let rest = ["youtu.be/", "watch?v=", "&v=", "/shorts/", "/live/", "/embed/"].iter().find_map(|k| t.split_once(k)).filter(|_| t.contains("youtu"))?.1;
    let id: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
    (id.len() == 11).then_some(id)
}

/// A made-up list, for the pictures of the interface
#[cfg(feature = "screens")]
pub fn demo(ui: &AppWindow, watching: bool) {
    let names = ["A night train across the desert", "How a watch is made, by hand", "Ten quiet minutes by the sea", "The city that builds itself", "Cooking with one pan", "Learning to fly a glider", "The last lighthouse keeper", "Drawing light with a pencil", "A small studio, built in a week"];
    let v: Vec<Vid> = names
        .iter()
        .enumerate()
        .map(|(i, n)| Vid { id: format!("demo{i:07}"), title: n.to_string(), ch: ["Slow Rails", "Workshop", "Tide", "Atlas"][i % 4].into(), info: format!("{}K views · {} days ago", 120 + i * 37, i + 1), dur: format!("{}:{:02}", 4 + i * 3, i * 7 % 60) })
        .collect();
    let art = |i: usize, w: u32, h: u32| {
        let (a, b) = [([60u8, 70, 210], [240u8, 120, 160]), ([10, 90, 120], [120, 230, 210]), ([90, 30, 120], [255, 150, 90]), ([20, 30, 60], [110, 130, 255])][i % 4];
        image::RgbaImage::from_fn(w, h, |x, y| {
            let t = (x as f32 / w as f32 + y as f32 / h as f32) / 2.0;
            let hill = (y as f32 / h as f32) > 0.72 + 0.10 * ((x as f32 / w as f32) * 7.0 + i as f32).sin();
            let k = if hill { 0.35 } else { 1.0 };
            image::Rgba([0, 1, 2, 3].map(|c| if c == 3 { 255 } else { ((a[c] as f32 + (b[c] as f32 - a[c] as f32) * t) * k) as u8 }))
        })
    };
    let g = ui.global::<Tube>();
    g.set_list(model(&v));
    g.set_next(model(&v[1..]));
    for (m, n) in [(g.get_list(), v.len()), (g.get_next(), v.len() - 1)] {
        for i in 0..n {
            let mut p = art(i, THUMB.0, THUMB.1);
            round(&mut p, THUMB_R);
            let mut it = m.row_data(i).unwrap();
            it.thumb = Image::from_rgba8_premultiplied(SharedPixelBuffer::clone_from_slice(p.as_raw(), THUMB.0, THUMB.1));
            it.has_thumb = true;
            m.set_row_data(i, it);
        }
    }
    ST.with(|s| s.borrow_mut().list = v.clone());
    if watching {
        g.set_title(v[0].title.as_str().into());
        g.set_channel(v[0].ch.as_str().into());
        g.set_info(v[0].info.as_str().into());
        g.set_frame(Image::from_rgba8(SharedPixelBuffer::clone_from_slice(art(0, 1280, 720).as_raw(), 1280, 720)));
        g.set_has_frame(true);
        g.set_playing(true);
        g.set_progress(0.36);
        g.set_pos("1:27".into());
        g.set_dur("4:00".into());
        g.set_watching(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_h264_picture_with_its_sound() {
        let m = "#EXTM3U\n#EXT-X-MEDIA:URI=\"https://a/low\",TYPE=AUDIO,GROUP-ID=\"233\",NAME=\"x\"\n#EXT-X-MEDIA:URI=\"https://a/high\",TYPE=AUDIO,GROUP-ID=\"234\",NAME=\"x\"\n\
#EXT-X-STREAM-INF:BANDWIDTH=1,CODECS=\"avc1.4D401F,mp4a.40.2\",RESOLUTION=1280x720,FRAME-RATE=30,AUDIO=\"234\",SUBTITLES=\"vtt\",CLOSED-CAPTIONS=NONE\nhttps://v/720\n\
#EXT-X-STREAM-INF:BANDWIDTH=2,CODECS=\"avc1.640028,mp4a.40.2\",RESOLUTION=1920x1080,AUDIO=\"234\"\nhttps://v/1080\n\
#EXT-X-STREAM-INF:BANDWIDTH=3,CODECS=\"vp09.00.40.08,mp4a.40.2\",RESOLUTION=1280x720,AUDIO=\"234\"\nhttps://v/vp9\n";
        let t = pick(m, 720).unwrap();
        assert!(t.contains("https://v/720") && t.contains("https://a/high"), "{t}");
        assert!(!t.contains("1080") && !t.contains("vp9") && !t.contains("https://a/low") && !t.contains("SUBTITLES") && !t.contains("CLOSED"), "{t}");
        assert!(t.contains("CODECS=\"avc1.4D401F,mp4a.40.2\""), "commas inside quotes stay: {t}");
        assert!(pick("#EXTM3U\n", 720).is_none());
    }

    #[test]
    fn videos_of_both_kinds() {
        let v = json!({"a": [{"videoRenderer": {"videoId": "abcdefghijk", "title": {"runs": [{"text": "One "}, {"text": "two"}]}, "ownerText": {"runs": [{"text": "Ch"}]},
                "lengthText": {"simpleText": "3:20"}, "shortViewCountText": {"simpleText": "5K views"}, "publishedTimeText": {"simpleText": "1 day ago"}}},
            {"lockupViewModel": {"contentId": "ABCDEFGHIJK", "contentType": "LOCKUP_CONTENT_TYPE_VIDEO",
                "contentImage": {"x": [{"thumbnailBadgeViewModel": {"text": "6:07"}}]},
                "metadata": {"lockupMetadataViewModel": {"title": {"content": "Three"}, "metadata": {"contentMetadataViewModel": {"metadataRows": [
                    {"metadataParts": [{"text": {"content": "Earth "}}]}, {"metadataParts": [{"text": {"content": "6.8M"}, "accessibilityLabel": "6.8 million views"}, {"text": {"content": "5y ago"}}]}]}}}}}},
            {"lockupViewModel": {"contentId": "PLxxxxxxxxx", "contentType": "LOCKUP_CONTENT_TYPE_PLAYLIST"}},
            {"videoRenderer": {"videoId": "abcdefghijk", "title": {"simpleText": "again"}}}]});
        let mut o = Vec::new();
        videos(&v, &mut o);
        assert_eq!(o.len(), 2);
        assert_eq!(o[0], Vid { id: "abcdefghijk".into(), title: "One two".into(), ch: "Ch".into(), info: "5K views · 1 day ago".into(), dur: "3:20".into() });
        assert_eq!(o[1], Vid { id: "ABCDEFGHIJK".into(), title: "Three".into(), ch: "Earth".into(), info: "6.8 million views · 5y ago".into(), dur: "6:07".into() });
    }

    #[test]
    fn a_channels_feed_and_links() {
        let t = "<feed><title>Ch &amp; Co</title><entry><yt:videoId>abcdefghijk</yt:videoId><title>A &lt;b&gt;</title><published>2026-12-24T10:00:00+00:00</published></entry></feed>";
        let f = feed(t);
        assert_eq!(f.len(), 1);
        assert_eq!((f[0].1.title.as_str(), f[0].1.ch.as_str(), f[0].1.info.as_str()), ("A <b>", "Ch & Co", "2026-12-24"));
        assert_eq!(link("https://youtu.be/abcdefghijk?t=3").as_deref(), Some("abcdefghijk"));
        assert_eq!(link("https://m.youtube.com/watch?app=x&v=abcdefghijk").as_deref(), Some("abcdefghijk"));
        assert_eq!(link("watch?v=abcdefghijk of my cat"), None);
    }

    #[test]
    fn corners_are_round_and_the_middle_whole() {
        let mut i = image::RgbaImage::from_pixel(THUMB.0, THUMB.1, image::Rgba([200, 100, 50, 255]));
        round(&mut i, THUMB_R);
        assert_eq!(i.get_pixel(0, 0).0, [0, 0, 0, 0]);
        assert_eq!(i.get_pixel(160, 0).0, [200, 100, 50, 255]);
        assert_eq!(i.get_pixel(160, 90).0, [200, 100, 50, 255]);
    }
}
