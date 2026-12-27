//! Camera app: the preview runs while the app is open and the screen on,
//! the shutter takes a photo or starts and stops a video, the buttons flip
//! between front and rear and step through the rear lenses.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::camera::{self, CamInfo, Dev, Lapse, Preview, Rec, Still};
use crate::eye;
use crate::shots::{self, Look};
use crate::controller::ui_handle;
use crate::{AppWindow, Cam, Shell};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

/// A photo is being taken: the preview stays off until the frame is in
static CAPTURING: AtomicBool = AtomicBool::new(false);
/// A frame is on its way to the interface: newer ones wait their turn
static PENDING: AtomicBool = AtomicBool::new(false);
/// The microphone works in recordings (off after one failed)
static REC_AUDIO: AtomicBool = AtomicBool::new(true);

/// The modes (Cam.mode)
const PHOTO: i32 = 0;
const VIDEO: i32 = 1;
const NIGHT: i32 = 2;
const SCAN: i32 = 3;
const LAPSE: i32 = 4;
/// Frames of a night picture, and how long it may take
const NIGHT_FRAMES: u32 = 10;
const NIGHT_MOST: Duration = Duration::from_secs(9);
/// A time-lapse keeps two frames a second: 15 times faster
const LAPSE_EVERY: Duration = Duration::from_millis(500);

/// Light and filter, for the camera's own thread
static LOOK: Mutex<Option<Arc<Look>>> = Mutex::new(None);
/// What the eyes look for in the preview: 0 nothing, 1 codes and faces,
/// 2 faces, 3 a sheet of paper
static WHAT: AtomicU32 = AtomicU32::new(0);
static TURN: AtomicU32 = AtomicU32::new(0);
static LOOKED: Mutex<Option<Instant>> = Mutex::new(None);
/// The time-lapse being made, its last frame, whether it waits for its first
struct Making {
    lapse: Option<Lapse>,
    path: PathBuf,
    last: Option<Instant>,
    rot: u32,
    mirrored: bool,
    failed: bool,
}
static MAKING: Mutex<Option<Making>> = Mutex::new(None);

#[derive(Default)]
struct St {
    cams: Vec<CamInfo>,
    idx: usize,
    /// The rear lens to go back to from the front camera
    rear: usize,
    preview: Option<Preview>,
    /// Screen rotation the preview was started for
    ui_rot: u32,
    retry_at: Option<Instant>,
    rec_path: Option<PathBuf>,
    rec_audio: bool,
    /// the preview runs with large frames (time-lapse)
    big: bool,
    /// when a code was last seen
    code_at: Option<Instant>,
    /// "wait for me": the faces there were, and how often there were more
    wait_from: Option<usize>,
    wait_more: u32,
    /// the sheet as last seen, how long it has been still, the one taken
    sheet: Option<[[f32; 2]; 4]>,
    still: u32,
    taken: Option<[[f32; 2]; 4]>,
}

thread_local! {
    static ST: RefCell<St> = RefCell::new(St::default());
    static TIMER: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
}

fn image(w: u32, h: u32, data: &[u8]) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(data, w, h))
}

/// A look at the preview now and then, and the time-lapse: both on the
/// camera's thread
fn frame_work(w: u32, h: u32, data: &[u8], look: &Option<Arc<Look>>) {
    let what = WHAT.load(Ordering::Relaxed);
    if what != 0 && w <= 640 {
        let every = Duration::from_millis(if what == 3 { 220 } else { 450 });
        let due = LOOKED.lock().map(|mut l| { let due = l.is_none_or(|t| t.elapsed() >= every); if due { *l = Some(Instant::now()); } due }).unwrap_or(false);
        if due {
            eye::look(w, h, eye::grey(data), TURN.load(Ordering::Relaxed), match what { 1 => "qf", 2 => "f", _ => "p" });
        }
    }
    if let Ok(mut m) = MAKING.try_lock() {
        if let Some(m) = m.as_mut().filter(|m| w > 640 && !m.failed && m.last.is_none_or(|t| t.elapsed() >= LAPSE_EVERY)) {
            m.last = Some(Instant::now());
            if m.lapse.is_none() {
                match Lapse::start(&m.path, w, h, m.rot, m.mirrored) {
                    Ok(l) => m.lapse = Some(l),
                    Err(e) => {
                        eprintln!("camera: time-lapse did not start: {e}");
                        m.failed = true;
                    }
                }
            }
            if let Some(l) = m.lapse.as_mut() {
                let mut px = data.to_vec();
                if let Some(k) = look {
                    k.apply::<4>(&mut px);
                }
                l.push(w, h, px);
            }
        }
    }
}

/// The preview's own grain filter
static CALM: Mutex<Option<shots::Calm>> = Mutex::new(None);

fn on_frame(w: u32, h: u32, mut data: Vec<u8>) {
    // the small frames only: a video's are four times the work
    if w <= 640 {
        if let Ok(mut c) = CALM.try_lock() {
            c.get_or_insert_with(Default::default).apply(&mut data);
        }
    }
    let look = LOOK.lock().ok().and_then(|l| l.clone());
    frame_work(w, h, &data, &look);
    if LIVE_ON.load(Ordering::Relaxed) && w <= 640 {
        live::keep(w, h, &data);
    }
    if PENDING.swap(true, Ordering::AcqRel) {
        return;
    }
    // the picture is made here, on the camera's thread: the shell's own
    // thread only swaps it in (it copied every frame itself, and the
    // preview stuttered while the screen was busy)
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&data, w, h);
    if let Some(k) = look {
        k.apply::<4>(buf.make_mut_bytes());
    }
    let _ = slint::invoke_from_event_loop(move || {
        PENDING.store(false, Ordering::Release);
        if let Some(ui) = ui_handle() {
            let c = ui.global::<Cam>();
            c.set_frame(Image::from_rgba8(buf));
            // the rear lens of the Galaxy Tab A moves (a dw9807 voice coil):
            // focus once on the first picture, then follow each frame
            let rear = ST.with(|s| { let s = s.borrow(); s.cams.get(s.idx).map(|c| !c.front).unwrap_or(false) });
            if rear && !c.get_live() {
                af::begin();
            }
            if rear {
                af::on_frame(&data, w, h);
            }
            c.set_live(true);
        }
    });
}

/// Clockwise degrees for photos and videos: the sensor's turn, less the
/// screen's when the phone is held on its side
fn total_rot(cam: &CamInfo, ui_rot: u32) -> u32 {
    (cam.rotation + 360 - ui_rot % 360) % 360
}

fn push_labels(ui: &AppWindow, s: &St) {
    let c = ui.global::<Cam>();
    let Some(cam) = s.cams.get(s.idx) else { return };
    let mp = cam.mp();
    c.set_label(if mp > 0 { format!("{mp} MP · 4:3").into() } else { "4:3".into() });
    c.set_front(cam.front);
    let rears = s.cams.iter().filter(|c| !c.front).count();
    c.set_lens(if !cam.front && rears > 1 { cam.lens_label().into() } else { "".into() });
    // every lens on the side in use, as pills over the picture
    let side: Vec<usize> = (0..s.cams.len()).filter(|&i| s.cams[i].front == cam.front).collect();
    let labels: Vec<slint::SharedString> = side.iter().map(|&i| s.cams[i].lens_label().into()).collect();
    c.set_lens_cur(side.iter().position(|&i| i == s.idx).unwrap_or(0) as i32);
    c.set_lenses(slint::ModelRc::new(slint::VecModel::from(labels)));
    c.set_can_flip(s.cams.iter().any(|c| c.front) && rears > 0);
    c.set_has_flash(!cam.front && camera::torch_led().is_some());
}

/// After the mode, the camera, the light or the filter changed
fn refresh(ui: &AppWindow) {
    let c = ui.global::<Cam>();
    let mode = c.get_mode();
    // a video goes to its file as the camera gives it, a page is made white
    let plain = mode == VIDEO || mode == SCAN;
    let look = (!plain).then(|| Arc::new(Look::new(c.get_ev(), c.get_filter())));
    if let Ok(mut l) = LOOK.lock() {
        *l = look;
    }
    WHAT.store(match mode { SCAN => 3, PHOTO if !c.get_front() => 1, PHOTO => 2, _ => 0 }, Ordering::Relaxed);
}

/// The eyes answered (their thread)
fn seen(s: eye::Seen) {
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = ui_handle() {
            on_seen(&ui, s);
        }
    });
}

/// How far the corners moved, at most
fn moved(a: &[[f32; 2]; 4], b: &[[f32; 2]; 4]) -> f32 {
    a.iter().zip(b).map(|(p, q)| (p[0] - q[0]).abs().max((p[1] - q[1]).abs())).fold(0.0, f32::max)
}

/// `wide`: the picture's width for a height of 1
fn outline(q: &[[f32; 2]; 4], wide: f32) -> String {
    let p = |i: usize| format!("{:.0} {:.0}", q[i][0] * 1000.0 * wide, q[i][1] * 1000.0);
    format!("M {} L {} L {} L {} Z", p(0), p(1), p(2), p(3))
}

fn on_seen(ui: &AppWindow, s: eye::Seen) {
    let c = ui.global::<Cam>();
    let mode = c.get_mode();
    if !c.get_live() || c.get_busy() {
        return;
    }
    if let Some(code) = s.code.filter(|_| mode == PHOTO) {
        ST.with(|st| {
            let mut st = st.borrow_mut();
            if !code.is_empty() {
                st.code_at = Some(Instant::now());
                if c.get_code() != code.as_str() {
                    c.set_code_link(code.starts_with("http://") || code.starts_with("https://"));
                    c.set_code_theme(code.starts_with(crate::themes::CODE));
                    c.set_code(code.into());
                }
            } else if st.code_at.is_some_and(|t| t.elapsed() > Duration::from_secs(4)) {
                st.code_at = None;
                c.set_code("".into());
            }
        });
    }
    if let Some(f) = s.faces.filter(|_| mode == PHOTO) {
        let boxes: Vec<crate::CamFace> = f.iter().map(|r| crate::CamFace { x: r[0], y: r[1], w: r[2], h: r[3] }).collect();
        if let Some(m) = crate::controller::renew(&c.get_faces(), boxes) {
            c.set_faces(m);
        }
        // the picture stays with the faces, as on a call
        if c.get_front() && c.get_follow() {
            let (cx, cy, z) = if f.is_empty() { (0.5, 0.5, 1.0) } else { framing(&f) };
            if (c.get_cx() - cx).abs() > 0.05 || (c.get_cy() - cy).abs() > 0.05 || (c.get_zoom() - z).abs() > 0.15 {
                c.set_cx(cx);
                c.set_cy(cy);
                c.set_zoom(z);
            }
        }
        // "wait for me": one more face than there was, twice in a row
        if c.get_waiting() {
            let go = ST.with(|st| {
                let mut st = st.borrow_mut();
                let from = *st.wait_from.get_or_insert(f.len());
                st.wait_more = if f.len() > from { st.wait_more + 1 } else { 0 };
                st.wait_more >= 2
            });
            if go {
                c.set_waiting(false);
                start_countdown(ui, 3);
            }
        }
    }
    if let Some(p) = s.page.filter(|_| mode == SCAN) {
        let take = ST.with(|st| {
            let mut st = st.borrow_mut();
            let was = st.sheet;
            st.sheet = p;
            let Some(q) = p else {
                st.still = 0;
                st.taken = None;
                return false;
            };
            st.still = if was.is_some_and(|w| moved(&w, &q) < 0.02) { st.still + 1 } else { 0 };
            // the page just taken lies there still: not again
            let same = st.taken.is_some_and(|t| moved(&t, &q) < 0.08);
            if !same {
                st.taken = None;
            }
            c.get_auto_scan() && !same && st.still >= 4
        });
        c.set_outline(p.map(|q| outline(&q, if c.get_turn() % 180 == 90 { 0.75 } else { 4.0 / 3.0 })).unwrap_or_default().into());
        if take {
            ui.global::<Shell>().invoke_haptic();
            ST.with(|st| take_photo(ui, &mut st.borrow_mut()));
        }
    }
}

/// Where to look and how close, for all the faces to fit with room around:
/// the middle, and never past the edge of the picture
fn framing(f: &[[f32; 4]]) -> (f32, f32, f32) {
    let x0 = f.iter().map(|r| r[0]).fold(1.0, f32::min);
    let y0 = f.iter().map(|r| r[1]).fold(1.0, f32::min);
    let x1 = f.iter().map(|r| r[0] + r[2]).fold(0.0, f32::max);
    let y1 = f.iter().map(|r| r[1] + r[3]).fold(0.0, f32::max);
    let tall = f.iter().map(|r| r[3]).fold(0.0, f32::max);
    let need = (x1 - x0 + tall * 1.4).max(y1 - y0 + tall * 1.8).max(0.05);
    let z = (1.0 / need).clamp(1.0, 2.2);
    let half = 0.5 / z;
    let at = |v: f32| v.clamp(half, 1.0 - half);
    (at((x0 + x1) / 2.0), at((y0 + y1) / 2.0 + tall * 0.15), z)
}

/// Pages scanned and not saved yet
fn scan_dir() -> PathBuf {
    crate::files::home().join(".cache/noxen/scan")
}

fn scan_pages() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(scan_dir()).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "jpg")).collect()).unwrap_or_default();
    v.sort();
    v
}

/// The number of pages and the last one, small (reads a file: off the
/// interface thread)
fn show_pages() {
    let v = scan_pages();
    let pic = v.last().and_then(|p| image::open(p).ok()).map(|i| i.thumbnail(320, 320).to_rgba8());
    let n = v.len() as i32;
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = ui_handle() {
            let c = ui.global::<Cam>();
            c.set_pages(n);
            if let Some(t) = pic {
                c.set_page_image(image(t.width(), t.height(), t.as_raw()));
            }
        }
    });
}

fn save_scan() {
    std::thread::spawn(|| {
        let files = scan_pages();
        let pages: Vec<(Vec<u8>, u32, u32)> = files.iter().filter_map(|p| Some((std::fs::read(p).ok()?, image::image_dimensions(p).ok()?))).map(|(b, (w, h))| (b, w, h)).collect();
        let whole = !pages.is_empty() && pages.len() == files.len();
        let path = camera::new_path("Documents", "Scan", "pdf");
        let ok = whole && std::fs::write(&path, shots::pdf(&pages)).is_ok();
        if ok {
            for p in &files {
                let _ = std::fs::remove_file(p);
            }
        } else {
            let _ = std::fs::remove_file(&path);
        }
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_handle() {
                let t = if ok { format!("{} · {name}", crate::i18n::tr("Saved in Documents")) } else { crate::i18n::tr("The PDF could not be saved").to_string() };
                crate::controller::toast(&ui, &t);
            }
        });
        show_pages();
    });
}

fn start_lapse(ui: &AppWindow, s: &mut St) {
    let Some(cam) = s.cams.get(s.idx) else { return };
    let rot = total_rot(cam, s.ui_rot);
    let path = camera::new_path("Videos", "VID", "mp4");
    if let Ok(mut m) = MAKING.lock() {
        *m = Some(Making { lapse: None, path, last: None, rot, mirrored: cam.front, failed: false });
    }
    let c = ui.global::<Cam>();
    c.set_recording(true);
    c.set_rec_time("0:00".into());
}

fn lapse_on() -> bool {
    MAKING.lock().map(|m| m.is_some()).unwrap_or(false)
}

fn stop_lapse(ui: &AppWindow) {
    let Some(m) = MAKING.lock().ok().and_then(|mut m| m.take()) else { return };
    ui.global::<Cam>().set_recording(false);
    keep_frame_as_last(ui);
    std::thread::spawn(move || {
        let path = m.path;
        let ok = m.lapse.is_some_and(|l| l.finish());
        if ok {
            eprintln!("camera: saved {}", path.display());
            return;
        }
        let _ = std::fs::remove_file(&path);
        let _ = slint::invoke_from_event_loop(|| {
            if let Some(ui) = ui_handle() {
                crate::controller::toast(&ui, &crate::i18n::tr("The video could not be saved"));
            }
        });
    });
}

/// A camera being opened on its own thread right now
static STARTING: AtomicBool = AtomicBool::new(false);
/// The last camera being closed on its own thread: the next one opens after it
static CLOSING: std::sync::Mutex<Option<std::thread::JoinHandle<()>>> = std::sync::Mutex::new(None);

/// Until the camera closed just before is really free. Taking a photo and
/// recording did not wait for it: "did not start" after 4 ms, and no photo.
/// Not on the interface's thread: it can take a second
fn wait_free() {
    if let Some(h) = CLOSING.lock().ok().and_then(|mut c| c.take()) {
        let _ = h.join();
    }
}

/// Opening and closing the sensor take up to a second each in libcamera:
/// on the shell's own thread the screen froze while the camera opened and
/// closed (14/12). Both run on threads of their own now
fn stop_preview(s: &mut St) {
    af::cancel();
    if let Some(p) = s.preview.take() {
        let prev = CLOSING.lock().ok().and_then(|mut c| c.take());
        let h = std::thread::spawn(move || {
            if let Some(h) = prev {
                let _ = h.join();
            }
            p.finish();
        });
        if let Ok(mut c) = CLOSING.lock() {
            *c = Some(h);
        }
    }
}

/// Leaving the app or switching camera: a recording ends and is kept
fn stop_all(ui: &AppWindow, s: &mut St) {
    stop_lapse(ui);
    eye::close();
    if s.preview.as_ref().is_some_and(|p| p.recording) {
        stop_recording(ui, s);
    }
    stop_preview(s);
    camera::set_torch(false);
    let c = ui.global::<Cam>();
    c.set_live(false);
    c.set_waiting(false);
    c.set_code("".into());
    c.set_outline("".into());
    c.set_faces(Default::default());
    s.sheet = None;
    s.taken = None;
}

fn start_preview(ui: &AppWindow, s: &mut St) {
    let Some(cam) = s.cams.get(s.idx).cloned() else { return };
    // Settings > Apps > Camera: the camera itself can be turned off
    if !crate::perms::allowed("camera", "cam") {
        ui.global::<Cam>().set_message(crate::i18n::tr("The camera is turned off for this app in Settings > Apps").into());
        s.retry_at = Some(Instant::now() + Duration::from_secs(3));
        return;
    }
    crate::flow::used("Camera", "camera");
    s.ui_rot = crate::ctl_rotate::current();
    let rot = total_rot(&cam, s.ui_rot);
    ui.global::<Cam>().set_turn(rot as i32);
    TURN.store(rot, Ordering::Relaxed);
    let big = ui.global::<Cam>().get_mode() == LAPSE;
    s.big = big;
    refresh(ui);
    eye::open(seen);
    if STARTING.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(move || {
        // the camera closed just before must be free first
        wait_free();
        let r = Preview::start_sized(&cam, rot, cam.front, None, big, on_frame);
        let front = cam.front;
        // a failed start's message only: the preview itself stays here when
        // the app is gone (Preview is not handed across), it is let go below
        let (p, err) = match r {
            Ok(p) => (Some(p), None),
            Err(e) => (None, Some(e)),
        };
        let keep = std::sync::Arc::new(std::sync::Mutex::new(p));
        let k2 = keep.clone();
        let _ = slint::invoke_from_event_loop(move || {
            STARTING.store(false, Ordering::Release);
            let Some(ui) = ui_handle() else { return };
            let p = k2.lock().ok().and_then(|mut p| p.take());
            ST.with(|st| {
                let mut s = st.borrow_mut();
                let c = ui.global::<Cam>();
                match (p, err) {
                    (Some(p), _) => {
                        if let Some(old) = s.preview.replace(p) {
                            s.preview = Some(old);
                        } else {
                            s.retry_at = None;
                            c.set_message("".into());
                            if c.get_flash() == 2 && !front {
                                camera::set_torch(true);
                            }
                        }
                        // the app may have closed meanwhile: the next tick
                        // closes the camera again, on its thread
                    }
                    (None, Some(e)) => {
                        eprintln!("camera: {e}");
                        c.set_message(format!("Camera not ready: {e}").into());
                        s.retry_at = Some(Instant::now() + Duration::from_secs(3));
                    }
                    _ => {}
                }
            });
        });
        // not taken by the interface (shell closing): closed here
        drop(keep);
    });
}

fn start_recording(ui: &AppWindow, s: &mut St) {
    let Some(cam) = s.cams.get(s.idx).cloned() else { return };
    stop_preview(s);
    let path = camera::new_path("Videos", "VID", "mp4");
    s.ui_rot = crate::ctl_rotate::current();
    let rot = total_rot(&cam, s.ui_rot);
    let audio = REC_AUDIO.load(Ordering::Relaxed) && crate::perms::allowed("camera", "mic");
    if audio {
        crate::flow::used("Microphone", "camera");
    }
    ui.global::<Cam>().set_turn(rot as i32);
    if STARTING.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(move || {
        wait_free();
        let r = Preview::start(&cam, rot, cam.front, Some(Rec { path: &path, rot, audio }), on_frame);
        let keep = Arc::new(Mutex::new(Some(r)));
        let k2 = keep.clone();
        let _ = slint::invoke_from_event_loop(move || {
            STARTING.store(false, Ordering::Release);
            let (Some(ui), Some(r)) = (ui_handle(), k2.lock().ok().and_then(|mut r| r.take())) else { return };
            ST.with(|st| recording_started(&ui, &mut st.borrow_mut(), r, path, audio));
        });
        // not taken by the interface (shell closing): closed here
        drop(keep);
    });
}

fn recording_started(ui: &AppWindow, s: &mut St, r: Result<Preview, String>, path: PathBuf, audio: bool) {
    match r {
        Ok(p) => {
            eprintln!("camera: recording {} (audio {audio})", path.display());
            s.preview = Some(p);
            s.rec_path = Some(path);
            s.rec_audio = audio;
            let c = ui.global::<Cam>();
            c.set_recording(true);
            c.set_rec_time("0:00".into());
        }
        Err(e) => {
            eprintln!("camera: recording did not start: {e}");
            let _ = std::fs::remove_file(&path);
            if audio {
                // most likely the microphone: try again without it
                REC_AUDIO.store(false, Ordering::Relaxed);
                start_recording(ui, s);
            } else {
                ui.global::<Cam>().set_message(crate::i18n::tr("Video recording is not available").into());
            }
        }
    }
}

fn stop_recording(ui: &AppWindow, s: &mut St) {
    let Some(p) = s.preview.take() else { return };
    ui.global::<Cam>().set_recording(false);
    keep_frame_as_last(ui);
    let path = s.rec_path.take();
    // closing the file takes a moment: off the interface thread, and the
    // preview waits until the camera is free again
    CAPTURING.store(true, Ordering::Release);
    std::thread::spawn(move || {
        p.finish();
        if let Some(path) = path {
            eprintln!("camera: saved {}", path.display());
        }
        CAPTURING.store(false, Ordering::Release);
    });
}

fn keep_frame_as_last(ui: &AppWindow) {
    let c = ui.global::<Cam>();
    // the last preview frame stands for the video in the thumbnail, turned
    // as the screen showed it (the preview frames come unturned)
    let turn = c.get_turn();
    let thumb = c.get_frame().to_rgba8().and_then(|b| image::RgbaImage::from_raw(b.width(), b.height(), b.as_bytes().to_vec())).map(|i| {
        let t = image::DynamicImage::ImageRgba8(i).thumbnail(160, 160);
        let t = match turn { 90 => t.rotate90(), 180 => t.rotate180(), 270 => t.rotate270(), _ => t };
        t.to_rgba8()
    });
    match thumb {
        Some(t) => c.set_last(image(t.width(), t.height(), t.as_raw())),
        None => c.set_last(c.get_frame()),
    }
    c.set_has_last(true);
}

/// The photo in the corner, and over the preview to line up the next one
fn show_last(c: &Cam, w: u32, h: u32, px: &[u8]) {
    if let Some(i) = image::RgbaImage::from_raw(w, h, px.to_vec()) {
        let t = image::DynamicImage::ImageRgba8(i).thumbnail(160, 160).to_rgba8();
        c.set_last(image(t.width(), t.height(), t.as_raw()));
    }
    c.set_ghost_image(image(w, h, px));
    c.set_has_last(true);
}

fn take_photo(ui: &AppWindow, s: &mut St) {
    let Some(cam) = s.cams.get(s.idx).cloned() else { return };
    let c = ui.global::<Cam>();
    // being opened right now: a photo would find it taken
    if c.get_busy() || STARTING.load(Ordering::Acquire) {
        return;
    }
    c.set_busy(true);
    CAPTURING.store(true, Ordering::Release);
    stop_preview(s);
    let rot = total_rot(&cam, crate::ctl_rotate::current());
    let mode = c.get_mode();
    let ratio = if c.get_aspect() == 1 && mode != SCAN { 16.0 / 9.0 } else { 4.0 / 3.0 };
    // the front picture is a mirror on the screen, not in the photo
    let cx = if cam.front { 1.0 - c.get_cx() } else { c.get_cx() };
    let (zoom, at) = if mode == SCAN { (1.0, (0.5, 0.5)) } else { (c.get_zoom(), (cx, c.get_cy())) };
    let look = if mode == SCAN { Look::new(0.0, 0) } else { Look::new(c.get_ev(), c.get_filter()) };
    let dev = Dev { rot, ratio, zoom, at, look };
    c.set_progress(0.0);
    s.taken = s.sheet;
    s.still = 0;
    let flash = c.get_flash() == 1 && !cam.front;
    let torch = c.get_flash() == 2 && !cam.front;
    let before = if mode == PHOTO && LIVE_ON.load(Ordering::Relaxed) { live::take() } else { Vec::new() };
    std::thread::spawn(move || {
        wait_free();
        if flash {
            camera::set_torch(true);
        }
        let t0 = Instant::now();
        let take = || if mode == NIGHT { grab_night(&cam) } else if mode == SCAN { grab_sharpest(&cam, 2) } else { grab_calm(&cam) };
        // the sensor's driver may need a moment more: once again before
        // saying that there is no photo
        let got = take().or_else(|e| {
            eprintln!("camera: {e}, once more");
            std::thread::sleep(Duration::from_millis(400));
            take()
        });
        eprintln!("camera: frames in {} ms", t0.elapsed().as_millis());
        if flash {
            camera::set_torch(false);
        }
        // the camera is free: the preview comes back while the photo is saved
        CAPTURING.store(false, Ordering::Release);
        if mode == SCAN {
            finish_scan(got, &dev);
            return;
        }
        let res = got.and_then(|(w, h, data)| {
            let path = camera::new_path("Pictures", "IMG", "jpg");
            camera::develop(w, h, data, &dev, &path).map(|thumb| (path, thumb))
        });
        eprintln!("camera: photo in {} ms", t0.elapsed().as_millis());
        if let (Ok((path, _)), false) = (&res, before.is_empty()) {
            live::save(path.clone(), before, rot);
        }
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = ui_handle() else { return };
            let c = ui.global::<Cam>();
            c.set_busy(false);
            match res {
                Ok((path, (tw, th, td))) => {
                    eprintln!("camera: saved {}", path.display());
                    show_last(&c, tw, th, &td);
                }
                Err(e) => {
                    eprintln!("camera: photo failed: {e}");
                    crate::controller::toast(&ui, &crate::i18n::tr("The photo could not be taken"));
                }
            }
            if torch {
                camera::set_torch(true);
            }
        });
    });
}

/// Live photos: the preview's last second and a half is kept in memory
/// while the switch is on, and with a photo it goes beside it with the
/// second after. Small JPEGs one after another, each with its length
static LIVE_ON: AtomicBool = AtomicBool::new(false);
mod live {
    use super::*;
    const EVERY: Duration = Duration::from_millis(100);
    const BEFORE: usize = 15;
    const AFTER: usize = 10;
    pub type Shot = (u32, u32, Vec<u8>);
    static RING: Mutex<(Option<Instant>, std::collections::VecDeque<Shot>)> = Mutex::new((None, std::collections::VecDeque::new()));

    pub fn path(photo: &std::path::Path) -> PathBuf {
        let name = photo.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        photo.with_file_name(".live").join(format!("{name}.live"))
    }

    /// On the camera's thread
    pub fn keep(w: u32, h: u32, px: &[u8]) {
        let Ok(mut r) = RING.try_lock() else { return };
        if r.0.is_some_and(|t| t.elapsed() < EVERY) {
            return;
        }
        r.0 = Some(Instant::now());
        // half the size: a moving thumbnail, not a second photo
        let (hw, hh) = (w / 2, h / 2);
        let mut out = Vec::with_capacity((hw * hh * 3) as usize);
        for y in 0..hh {
            for x in 0..hw {
                let i = ((y * 2 * w + x * 2) * 4) as usize;
                out.extend_from_slice(px.get(i..i + 3).unwrap_or(&[0; 3]));
            }
        }
        if r.1.len() >= BEFORE {
            r.1.pop_front();
        }
        r.1.push_back((hw, hh, out));
    }

    pub fn take() -> Vec<Shot> {
        RING.lock().map(|mut r| r.1.drain(..).collect()).unwrap_or_default()
    }

    pub fn forget() {
        take();
    }

    pub fn write(shots: &[Shot], rot: u32) -> Vec<u8> {
        let mut out = Vec::new();
        for (w, h, px) in shots {
            let Some(i) = image::RgbImage::from_raw(*w, *h, px.clone()).map(image::DynamicImage::ImageRgb8) else { continue };
            let i = match rot { 90 => i.rotate90(), 180 => i.rotate180(), 270 => i.rotate270(), _ => i };
            let mut j = Vec::new();
            if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut j, 72).encode_image(&i.to_rgb8()).is_ok() {
                out.extend_from_slice(&(j.len() as u32).to_le_bytes());
                out.extend_from_slice(&j);
            }
        }
        out
    }

    pub fn read(mut b: &[u8]) -> Vec<Vec<u8>> {
        let mut v = Vec::new();
        while b.len() > 4 && v.len() < 64 {
            let n = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
            let Some(j) = b.get(4..4 + n) else { break };
            v.push(j.to_vec());
            b = &b[4 + n..];
        }
        v
    }

    /// Waits for the second after the photo, when the preview is back
    pub fn save(photo: PathBuf, mut shots: Vec<Shot>, rot: u32) {
        std::thread::spawn(move || {
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(4) && RING.lock().map(|r| r.1.len()).unwrap_or(AFTER) < AFTER {
                std::thread::sleep(Duration::from_millis(100));
            }
            shots.extend(take());
            let p = path(&photo);
            let ok = p.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&p, write(&shots, rot)).is_ok();
            eprintln!("camera: live photo of {} pictures, saved {ok}", shots.len());
        });
    }

    /// Once through, then the photo again
    pub fn play(photo: &std::path::Path) {
        static PLAYING: AtomicBool = AtomicBool::new(false);
        let Ok(b) = std::fs::read(path(photo)) else { return };
        if PLAYING.swap(true, Ordering::AcqRel) {
            return;
        }
        std::thread::spawn(move || {
            let still: Arc<Mutex<Option<slint::SharedPixelBuffer<Rgba8Pixel>>>> = Arc::default();
            let k = still.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let (Some(ui), Ok(mut k)) = (ui_handle(), k.lock()) {
                    *k = ui.global::<Cam>().get_review_image().to_rgba8();
                }
            });
            for j in read(&b) {
                let t = Instant::now();
                if let Ok(i) = image::load_from_memory(&j) {
                    let i = i.to_rgba8();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(c) = ui_handle().filter(|ui| ui.global::<Cam>().get_review()) {
                            c.global::<Cam>().set_review_image(image(i.width(), i.height(), i.as_raw()));
                        }
                    });
                }
                std::thread::sleep(EVERY.saturating_sub(t.elapsed()));
            }
            let _ = slint::invoke_from_event_loop(move || {
                PLAYING.store(false, Ordering::Release);
                if let (Some(ui), Some(b)) = (ui_handle(), still.lock().ok().and_then(|mut k| k.take())) {
                    ui.global::<Cam>().set_review_image(Image::from_rgba8(b));
                }
            });
        });
    }
}

type Frame = (u32, u32, Vec<u8>);

/// The sharpest of `n` frames in a row: a hand shakes, a child moves
fn grab_sharpest(cam: &CamInfo, n: u32) -> Result<Frame, String> {
    let mut best: Option<(u64, Frame)> = None;
    let mut k = 0;
    Still::grab_each(cam, 8, Duration::from_secs(4), |w, h, px| {
        let s = shots::sharpness(w, h, &px);
        if best.as_ref().is_none_or(|(b, _)| s > *b) {
            best = Some((s, (w, h, px)));
        }
        k += 1;
        k < n
    })?;
    best.map(|(_, f)| f).ok_or_else(|| "no frame".into())
}

/// A photo: as many frames laid over each other as its grain asks for. The
/// Tab's small sensor is grainy in every room; six frames have two and a
/// half times less of it than one
fn grab_calm(cam: &CamInfo) -> Result<Frame, String> {
    let t0 = Instant::now();
    let mut m: Option<(u32, u32, shots::Merge, u32)> = None;
    let mut k = 0;
    Still::grab_each(cam, 8, Duration::from_secs(6), |w, h, px| {
        let (_, _, merge, want) = m.get_or_insert_with(|| (w, h, shots::Merge::new(w, h), shots::frames_for(shots::grain(w, h, &px))));
        merge.add(w, h, &px);
        k += 1;
        // nobody holds still for long
        k < *want && t0.elapsed() < Duration::from_millis(4500)
    })?;
    let (w, h, m, want) = m.ok_or("no frame")?;
    eprintln!("camera: photo of {} frames, {want} wanted", m.count());
    if m.count() == 0 {
        return Err("no frame fits".into());
    }
    Ok((w, h, m.mean()))
}

/// Many frames, laid over each other
fn grab_night(cam: &CamInfo) -> Result<Frame, String> {
    let mut m: Option<(u32, u32, shots::Merge)> = None;
    let mut k = 0;
    Still::grab_each(cam, 8, NIGHT_MOST, |w, h, px| {
        let (_, _, merge) = m.get_or_insert_with(|| (w, h, shots::Merge::new(w, h)));
        merge.add(w, h, &px);
        k += 1;
        let p = k as f32 / NIGHT_FRAMES as f32;
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_handle() {
                ui.global::<Cam>().set_progress(p);
            }
        });
        k < NIGHT_FRAMES
    })?;
    let (w, h, m) = m.ok_or("no frame")?;
    eprintln!("camera: night picture of {} frames, {k} taken", m.count());
    if m.count() == 0 {
        return Err("no frame fits".into());
    }
    Ok((w, h, m.finish()))
}

/// A photo of paper becomes a flat page (on the thread of the photo)
fn finish_scan(got: Result<Frame, String>, dev: &Dev) {
    let done = |found: Option<bool>| {
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_handle() {
                ui.global::<Cam>().set_busy(false);
                if found != Some(true) {
                    let t = if found.is_none() { "The page could not be scanned" } else { "No edges found: the whole picture was kept" };
                    crate::controller::toast(&ui, &crate::i18n::tr(t));
                }
            }
        });
        show_pages();
    };
    let dir = scan_dir();
    let _ = std::fs::create_dir_all(&dir);
    let raw = dir.join("photo.tmp");
    let page = dir.join(format!("{}.jpg", chrono::Local::now().format("%Y%m%d%H%M%S%3f")));
    match got.and_then(|(w, h, d)| camera::develop(w, h, d, dev, &raw)) {
        Ok(_) => {
            let r2 = raw.clone();
            eye::page(&raw, &page, move |found| {
                let _ = std::fs::remove_file(&r2);
                done(found);
            });
        }
        Err(e) => {
            eprintln!("camera: scan failed: {e}");
            done(None);
        }
    }
}

fn pref_i(key: &str) -> i32 {
    crate::controller::shared().and_then(|st| st.try_borrow().ok().and_then(|s| s.store.data.prefs.get(key).and_then(|v| v.parse().ok()))).unwrap_or(0)
}

fn set_pref_i(key: &str, v: i32) {
    if let Some(st) = crate::controller::shared() {
        if let Ok(mut st) = st.try_borrow_mut() {
            st.store.data.prefs.insert(key.into(), v.to_string());
            st.store.save();
        }
    }
}

thread_local! {
    static COUNT: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
}

/// The self-timer stops (a second tap on the shutter, leaving the app)
fn stop_countdown(ui: &AppWindow) {
    COUNT.with(|c| c.borrow_mut().take());
    ui.global::<Cam>().set_counting(0);
}

/// The self-timer: the seconds over the picture, then the photo
fn start_countdown(ui: &AppWindow, secs: i32) {
    ui.global::<Cam>().set_counting(secs);
    let t = slint::Timer::default();
    t.start(slint::TimerMode::Repeated, Duration::from_secs(1), || {
        let Some(ui) = ui_handle() else { return };
        let c = ui.global::<Cam>();
        let sh = ui.global::<Shell>();
        if !(sh.get_app_open() && sh.get_app_id() == "camera") {
            stop_countdown(&ui);
            return;
        }
        let left = c.get_counting() - 1;
        if left > 0 {
            c.set_counting(left);
            ui.global::<Shell>().invoke_haptic();
            return;
        }
        stop_countdown(&ui);
        ST.with(|st| take_photo(&ui, &mut st.borrow_mut()));
    });
    COUNT.with(|c| *c.borrow_mut() = Some(t));
}

/// Every 250 ms on the interface thread
fn tick() {
    let Some(ui) = ui_handle() else { return };
    let sh = ui.global::<Shell>();
    let c = ui.global::<Cam>();
    let want = c.get_available() && sh.get_app_open() && sh.get_app_id() == "camera" && !sh.get_screen_off();
    ST.with(|st| {
        let mut s = st.borrow_mut();
        if !want {
            if s.preview.is_some() || c.get_live() {
                stop_all(&ui, &mut s);
            }
            if c.get_review() && !sh.get_app_open() {
                c.set_review(false);
            }
            return;
        }
        if c.get_level() {
            // read by a thread of its own: each read sleeps in the driver
            match crate::ctl_rotate::roll_deg_cached() {
                Some(r) => {
                    // a little smoothing: the sensor is read four times a second
                    c.set_roll(if c.get_roll_ok() { c.get_roll() * 0.4 + r * 0.6 } else { r });
                    c.set_roll_ok(true);
                }
                None => c.set_roll_ok(false),
            }
        }
        let running = s.preview.as_ref().map(|p| (p.error(), p.recording, p.elapsed()));
        if let Some((err, recording, elapsed)) = running {
            if let Some(e) = err {
                eprintln!("camera: {e}");
                let early = recording && s.rec_audio && elapsed < Duration::from_secs(3);
                if early {
                    // the microphone failed: the same video again without sound
                    REC_AUDIO.store(false, Ordering::Relaxed);
                    let path = s.rec_path.take();
                    s.preview.take();
                    if let Some(path) = path {
                        let _ = std::fs::remove_file(path);
                    }
                    start_recording(&ui, &mut s);
                } else {
                    if recording {
                        stop_recording(&ui, &mut s);
                    }
                    stop_preview(&mut s);
                    c.set_message(crate::i18n::tr("Camera stopped").into());
                    s.retry_at = Some(Instant::now() + Duration::from_secs(3));
                }
                return;
            }
            let mode = c.get_mode();
            if let Ok(m) = MAKING.try_lock() {
                if let Some(m) = m.as_ref() {
                    let n = m.lapse.as_ref().map(|l| l.frames).unwrap_or(0);
                    // how long the video is by now
                    c.set_rec_time(format!("{}:{:02}.{}", n / 1800, n / 30 % 60, n % 30 / 3).into());
                }
            }
            if recording {
                let t = elapsed.as_secs();
                c.set_rec_time(format!("{}:{:02}", t / 60, t % 60).into());
            } else if !lapse_on() && (crate::ctl_rotate::current() != s.ui_rot || s.big != (mode == LAPSE)) {
                // the phone turned: the picture turns with it. Or a mode with
                // frames of another size
                stop_preview(&mut s);
            }
            return;
        }
        if CAPTURING.load(Ordering::Acquire) || STARTING.load(Ordering::Acquire) || s.retry_at.is_some_and(|t| Instant::now() < t) {
            return;
        }
        start_preview(&ui, &mut s);
    });
}

fn switch_to(ui: &AppWindow, idx: usize) {
    ST.with(|st| {
        let mut s = st.borrow_mut();
        if idx == s.idx || idx >= s.cams.len() || lapse_on() || s.preview.as_ref().is_some_and(|p| p.recording) {
            return;
        }
        stop_preview(&mut s);
        camera::set_torch(false);
        s.idx = idx;
        if !s.cams[idx].front {
            s.rear = idx;
        }
        s.retry_at = None;
        let c = ui.global::<Cam>();
        c.set_live(false);
        c.set_zoom(1.0);
        c.set_cx(0.5);
        c.set_cy(0.5);
        c.set_faces(Default::default());
        c.set_waiting(false);
        push_labels(ui, &s);
        refresh(ui);
    });
}

/// A volume key while the camera shows: the shutter. false: not here
pub fn volume_shutter(ui: &AppWindow) -> bool {
    let (sh, c) = (ui.global::<Shell>(), ui.global::<Cam>());
    let here = sh.get_app_open() && sh.get_app_id() == "camera" && c.get_live() && !c.get_review() && !sh.get_screen_off();
    if here {
        slint::Timer::single_shot(Duration::ZERO, || {
            if let Some(ui) = ui_handle() {
                ui.global::<Cam>().invoke_shutter();
            }
        });
    }
    here
}

/// `live`: on the phone (not the demo)
pub fn wire(ui: &AppWindow, live: bool) {
    let cams = if live { camera::list() } else { Vec::new() };
    for c in &cams {
        eprintln!("camera: {} {} {} rot {} max {:?}", c.id, c.model, if c.front { "front" } else { "rear" }, c.rotation, c.max);
    }
    let c = ui.global::<Cam>();
    c.set_available(!cams.is_empty());
    // a tap on the picture focuses again
    c.on_focus(|x, y| {
        // where that is in the frame as the camera gives it
        let (u, v) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
        let at = match TURN.load(Ordering::Relaxed) { 90 => (v, 1.0 - u), 180 => (1.0 - u, 1.0 - v), 270 => (1.0 - v, u), _ => (u, v) };
        let rear = ui_handle().is_some_and(|ui| !ui.global::<Cam>().get_front());
        if rear {
            af::begin_at(at);
        }
    });
    ST.with(|st| {
        let mut s = st.borrow_mut();
        s.cams = cams;
        push_labels(ui, &s);
    });
    if let Some(p) = camera::latest() {
        // the thumbnail of the newest photo, small, off the interface thread
        std::thread::spawn(move || {
            let Ok(img) = image::open(&p) else { return };
            let t = img.thumbnail(640, 640).to_rgba8();
            let (w, h) = (t.width(), t.height());
            let data = t.into_raw();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = ui_handle() {
                    let c = ui.global::<Cam>();
                    show_last(&c, w, h, &data);
                }
            });
        });
    }

    c.on_shutter(|| {
        let Some(ui) = ui_handle() else { return };
        ST.with(|st| {
            let mut s = st.borrow_mut();
            let mode = ui.global::<Cam>().get_mode();
            if mode == LAPSE {
                if lapse_on() {
                    stop_lapse(&ui);
                } else if s.preview.is_some() && s.big {
                    start_lapse(&ui, &mut s);
                }
            } else if mode == VIDEO {
                if s.preview.as_ref().is_some_and(|p| p.recording) {
                    stop_recording(&ui, &mut s);
                } else if !CAPTURING.load(Ordering::Acquire) {
                    start_recording(&ui, &mut s);
                }
            } else {
                let c = ui.global::<Cam>();
                if c.get_counting() > 0 {
                    stop_countdown(&ui);
                } else if c.get_waiting() {
                    c.set_waiting(false);
                } else if c.get_timer() < 0 && mode == PHOTO && !c.get_busy() {
                    s.wait_from = None;
                    s.wait_more = 0;
                    c.set_waiting(true);
                } else if c.get_timer() > 0 && !c.get_busy() {
                    start_countdown(&ui, c.get_timer());
                } else {
                    take_photo(&ui, &mut s);
                }
            }
        });
    });
    c.set_timer(match pref_i("cam_timer") { 3 => 3, 10 => 10, -1 => -1, _ => 0 });
    c.set_filters(slint::ModelRc::new(slint::VecModel::from(shots::FILTERS.map(|f| crate::i18n::tr(f).into()).to_vec())));
    c.set_auto_scan(true);
    c.on_look_changed(|| {
        if let Some(ui) = ui_handle() {
            refresh(&ui);
        }
    });
    c.on_scan_save(save_scan);
    c.on_scan_undo(|| {
        std::thread::spawn(|| {
            if let Some(p) = scan_pages().last() {
                let _ = std::fs::remove_file(p);
            }
            show_pages();
        });
    });
    if live {
        std::thread::spawn(show_pages);
    }
    c.on_use_code(|| {
        let Some(ui) = ui_handle() else { return };
        let c = ui.global::<Cam>();
        let t = c.get_code().to_string();
        if c.get_code_theme() {
            let ok = crate::themes::from_code(&ui, &t);
            crate::controller::toast(&ui, &crate::i18n::tr(if ok { "The theme is on" } else { "This tablet does not know that theme" }));
        } else if c.get_code_link() {
            crate::ctl_wl::open_url(&ui, &t);
        } else {
            crate::controller::clip_copied(&t);
            crate::controller::toast(&ui, &crate::i18n::tr("Copied: paste it from the keyboard"));
        }
        c.set_code("".into());
    });
    c.on_palette_last(|| {
        let (Some(ui), Some(p)) = (ui_handle(), camera::latest()) else { return };
        ui.global::<Cam>().set_review(false);
        ui.global::<Shell>().invoke_open_app("studio".into(), 200.0, 200.0, 56.0);
        crate::studio::colours_of(&ui, &p);
    });
    c.set_live_photo(pref_i("cam_live") == 1);
    LIVE_ON.store(pref_i("cam_live") == 1, Ordering::Relaxed);
    c.on_live_photo_toggle(|| {
        let Some(ui) = ui_handle() else { return };
        let c = ui.global::<Cam>();
        let on = !c.get_live_photo();
        c.set_live_photo(on);
        LIVE_ON.store(on, Ordering::Relaxed);
        live::forget();
        set_pref_i("cam_live", on as i32);
    });
    c.on_play_live(|| {
        if let Some(p) = camera::latest() {
            live::play(&p);
        }
    });
    c.on_edit_last(|| {
        let (Some(ui), Some(p)) = (ui_handle(), camera::latest()) else { return };
        ui.global::<Cam>().set_review(false);
        ui.global::<Shell>().invoke_open_app("studio".into(), 200.0, 200.0, 56.0);
        let s = ui.global::<crate::StudioG>();
        s.set_purpose(0);
        s.invoke_pick(p.to_string_lossy().to_string().into());
    });
    c.set_aspect(pref_i("cam_aspect").clamp(0, 1));
    c.set_grid(pref_i("cam_grid") == 1);
    c.set_level(pref_i("cam_level") == 1);
    c.on_timer_next(|| {
        let Some(ui) = ui_handle() else { return };
        let c = ui.global::<Cam>();
        let t = match c.get_timer() { 0 => 3, 3 => 10, 10 => -1, _ => 0 };
        c.set_timer(t);
        set_pref_i("cam_timer", t);
    });
    c.on_aspect_next(|| {
        let Some(ui) = ui_handle() else { return };
        let c = ui.global::<Cam>();
        let a = 1 - c.get_aspect().clamp(0, 1);
        c.set_aspect(a);
        set_pref_i("cam_aspect", a);
    });
    c.on_grid_toggle(|| {
        let Some(ui) = ui_handle() else { return };
        let c = ui.global::<Cam>();
        let g = !c.get_grid();
        c.set_grid(g);
        set_pref_i("cam_grid", g as i32);
    });
    c.on_pick_lens(|i| {
        let Some(ui) = ui_handle() else { return };
        let next = ST.with(|st| {
            let s = st.borrow();
            let front = s.cams.get(s.idx)?.front;
            (0..s.cams.len()).filter(|&k| s.cams[k].front == front).nth(i.max(0) as usize)
        });
        if let Some(k) = next {
            switch_to(&ui, k);
        }
    });
    c.on_flip(|| {
        let Some(ui) = ui_handle() else { return };
        let next = ST.with(|st| {
            let s = st.borrow();
            let cur = s.cams.get(s.idx)?;
            if cur.front {
                Some(s.rear)
            } else {
                s.cams.iter().position(|c| c.front)
            }
        });
        if let Some(i) = next {
            switch_to(&ui, i);
        }
    });
    c.on_next_lens(|| {
        let Some(ui) = ui_handle() else { return };
        let next = ST.with(|st| {
            let s = st.borrow();
            let rears: Vec<usize> = (0..s.cams.len()).filter(|&i| !s.cams[i].front).collect();
            let at = rears.iter().position(|&i| i == s.idx)?;
            Some(rears[(at + 1) % rears.len()])
        });
        if let Some(i) = next {
            switch_to(&ui, i);
        }
    });
    c.on_flash_mode(|| {
        let Some(ui) = ui_handle() else { return };
        let c = ui.global::<Cam>();
        let m = (c.get_flash() + 1) % 3;
        c.set_flash(m);
        let running = ST.with(|st| st.borrow().preview.is_some());
        camera::set_torch(m == 2 && running && !c.get_front());
    });
    c.on_set_mode(|m| {
        let Some(ui) = ui_handle() else { return };
        let c = ui.global::<Cam>();
        if !c.get_recording() && !c.get_busy() && c.get_mode() != m {
            stop_countdown(&ui);
            c.set_waiting(false);
            c.set_code("".into());
            c.set_outline("".into());
            c.set_faces(Default::default());
            // a video and a page are the whole picture
            if m != PHOTO && m != NIGHT {
                c.set_zoom(1.0);
                c.set_cx(0.5);
                c.set_cy(0.5);
            }
            c.set_mode(m);
            refresh(&ui);
        }
    });
    c.on_open_last(|| {
        let Some(p) = camera::latest() else { return };
        let title = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        std::thread::spawn(move || {
            let has_live = live::path(&p).is_file();
            let is_video = p.extension().is_some_and(|e| e == "mp4");
            let img = if is_video {
                let dst = crate::media::thumb_path(&p);
                crate::media::video_thumb(&p, &dst, 720).and_then(|_| image::open(&dst).ok())
            } else {
                image::open(&p).ok()
            };
            let pic = img.map(|i| i.thumbnail(1080, 1920).to_rgba8()).map(|t| (t.width(), t.height(), t.into_raw()));
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ui_handle() else { return };
                let c = ui.global::<Cam>();
                if let Some((w, h, d)) = pic {
                    c.set_review_image(image(w, h, &d));
                }
                c.set_review_title(if is_video { format!("{title} · in Videos").into() } else { format!("{title} · in Pictures").into() });
                c.set_review_photo(!is_video);
                c.set_review_live(!is_video && has_live);
                c.set_review(true);
            });
        });
    });
    c.on_close_review(|| {
        if let Some(ui) = ui_handle() {
            ui.global::<Cam>().set_review(false);
        }
    });

    if live {
        let t = slint::Timer::default();
        t.start(slint::TimerMode::Repeated, Duration::from_millis(250), tick);
        TIMER.with(|x| *x.borrow_mut() = Some(t));
    }
}

/// Contrast autofocus for the rear camera's voice coil (dw9807): move the
/// lens through its range, score how sharp the middle of each picture is,
/// then go back over the best part in finer steps and stay on the sharpest
#[cfg(feature = "native")]
mod af {
    use std::cell::RefCell;

    /// V4L2_CID_FOCUS_ABSOLUTE and VIDIOC_S_CTRL
    const CID_FOCUS_ABSOLUTE: u32 = 0x009a_090a;
    const VIDIOC_S_CTRL: libc::c_ulong = 0xc008_561c;
    /// the part of the dw9807 range the sweep uses: the coil goes to 1023,
    /// but the lens hits its end stop up there (an audible click), and the
    /// closest focus on this tablet is near 520
    const MAX_POS: i32 = 800;
    /// the largest single move: a bigger jump makes the lens knock
    const STEP: i32 = 24;
    /// frames thrown away after a move, while the lens settles and the
    /// frames already on their way still show the old position
    const SETTLE: u32 = 3;

    #[repr(C)]
    struct V4l2Control {
        id: u32,
        value: i32,
    }

    struct Sweep {
        fd: std::fs::File,
        steps: Vec<i32>,
        scores: Vec<u64>,
        at: usize,
        wait: u32,
        fine: bool,
    }

    thread_local! {
        static AF: RefCell<Option<Sweep>> = const { RefCell::new(None) };
        /// where the lens was last sent (it rests at 0 when the coil powers up)
        static POS: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
    }

    /// The lens subdevice, found by its driver name
    fn open_lens() -> Option<std::fs::File> {
        let dir = std::fs::read_dir("/sys/class/video4linux").ok()?;
        for e in dir.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !name.starts_with("v4l-subdev") {
                continue;
            }
            let label = std::fs::read_to_string(e.path().join("name")).unwrap_or_default();
            if label.starts_with("dw9807") {
                return std::fs::OpenOptions::new().read(true).write(true).open(format!("/dev/{name}")).ok();
            }
        }
        None
    }

    /// Glide the lens to `pos` in small steps, so it never knocks
    fn move_lens(fd: &std::fs::File, pos: i32) {
        let pos = pos.clamp(0, MAX_POS);
        let mut cur = POS.with(|p| p.get());
        while cur != pos {
            cur += (pos - cur).clamp(-STEP, STEP);
            set_lens(fd, cur);
            if cur != pos {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        set_lens(fd, pos);
        POS.with(|p| p.set(pos));
    }

    fn set_lens(fd: &std::fs::File, pos: i32) {
        use std::os::fd::AsRawFd;
        let mut c = V4l2Control { id: CID_FOCUS_ABSOLUTE, value: pos };
        // the coil refuses a new position while it is still moving: try again
        for _ in 0..5 {
            // SAFETY: a valid fd and a v4l2_control the size the ioctl expects
            if unsafe { libc::ioctl(fd.as_raw_fd(), VIDIOC_S_CTRL as _, &mut c) } == 0 {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    thread_local! {
        /// the middle of what has to be sharp, 0..1 of the frame
        static AT: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((0.5, 0.5)) };
    }

    pub fn begin() {
        begin_at((0.5, 0.5));
    }

    /// Start (or restart) a focus sweep over the whole range
    pub fn begin_at(at: (f32, f32)) {
        AT.with(|a| a.set(at));
        let Some(fd) = open_lens() else { return };
        let steps: Vec<i32> = (0..=12).map(|i| i * MAX_POS / 12).collect();
        move_lens(&fd, steps[0]);
        AF.with(|a| *a.borrow_mut() = Some(Sweep { fd, steps, scores: Vec::new(), at: 0, wait: SETTLE + 2, fine: false }));
    }

    /// Sharpness of a third of the picture around the place: summed green differences two pixels
    /// apart, on every fourth row
    fn score(data: &[u8], w: u32, h: u32) -> u64 {
        let (w, h) = (w as usize, h as usize);
        let (ax, ay) = AT.with(|a| a.get());
        let x0 = ((ax * w as f32) as usize).saturating_sub(w / 6).min(w - w / 3);
        let y0 = ((ay * h as f32) as usize).saturating_sub(h / 6).min(h - h / 3);
        let mut s = 0u64;
        for y in (y0..y0 + h / 3).step_by(4) {
            let row = &data[y * w * 4..(y + 1) * w * 4];
            for x in (x0..x0 + w / 3 - 2).step_by(2) {
                let a = row[x * 4 + 1] as i32;
                let b = row[(x + 2) * 4 + 1] as i32;
                s += (a - b).unsigned_abs() as u64;
            }
        }
        s
    }

    pub fn on_frame(data: &[u8], w: u32, h: u32) {
        AF.with(|a| {
            let mut a = a.borrow_mut();
            let Some(sw) = a.as_mut() else { return };
            if sw.wait > 0 {
                sw.wait -= 1;
                return;
            }
            sw.scores.push(score(data, w, h));
            sw.at += 1;
            if sw.at < sw.steps.len() {
                move_lens(&sw.fd, sw.steps[sw.at]);
                sw.wait = SETTLE;
                return;
            }
            let best = sw.scores.iter().enumerate().max_by_key(|(_, s)| **s).map(|(i, _)| sw.steps[i]).unwrap_or(0);
            if sw.fine {
                move_lens(&sw.fd, best);
                *a = None;
                return;
            }
            // a finer pass around the best coarse step
            let span = MAX_POS / 12;
            sw.steps = (-4..=4).map(|i| (best + i * span / 4).clamp(0, MAX_POS)).collect();
            sw.steps.dedup();
            sw.scores.clear();
            sw.at = 0;
            sw.fine = true;
            move_lens(&sw.fd, sw.steps[0]);
            sw.wait = SETTLE + 1;
        });
    }

    /// Camera off: no sweep left half way
    pub fn cancel() {
        AF.with(|a| a.borrow_mut().take());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_live_photo_is_read_back() {
        let shots: Vec<live::Shot> = (0..3).map(|k| (32, 24, vec![k * 40; 32 * 24 * 3])).collect();
        let b = live::write(&shots, 90);
        let v = live::read(&b);
        assert_eq!(v.len(), 3);
        let i = image::load_from_memory(&v[1]).unwrap();
        assert_eq!((i.width(), i.height()), (24, 32));
        // cut short: what is whole comes back
        assert_eq!(live::read(&b[..b.len() - 5]).len(), 2);
    }

    #[test]
    fn faces_are_framed_inside_the_picture() {
        for f in [vec![[0.0, 0.0, 0.1, 0.15]], vec![[0.45, 0.4, 0.1, 0.13]], vec![[0.1, 0.4, 0.1, 0.1], [0.8, 0.4, 0.1, 0.1]], vec![[0.2, 0.1, 0.6, 0.8]]] {
            let (x, y, z) = framing(&f);
            let half = 0.5 / z;
            assert!((1.0..=2.2).contains(&z) && x - half > -0.001 && x + half < 1.001 && y - half > -0.001 && y + half < 1.001);
            for r in &f {
                assert!(r[0] >= x - half - 0.001 && r[0] + r[2] <= x + half + 0.001, "{r:?} {x} {z}");
            }
        }
        assert!(framing(&[[0.45, 0.4, 0.1, 0.13]]).2 > 2.0);
    }
    #[test]
    fn a_sheet_is_drawn_and_compared() {
        let a = [[0.1, 0.1], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]];
        let mut b = a;
        b[2][1] = 0.95;
        assert!((moved(&a, &b) - 0.05).abs() < 1e-4);
        assert_eq!(outline(&a, 1.0), "M 100 100 L 900 100 L 900 900 L 100 900 Z");
    }
}
