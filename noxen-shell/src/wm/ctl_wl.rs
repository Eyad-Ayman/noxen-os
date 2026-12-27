//! Outside apps in the shell: the compositor thread (wl.rs) on one side, the
//! app window on the other. For now one app: the browser (NOXEN Web), opened in
//! place of the built-in reader when it is installed. Android through
//! Android apps (art.rs) are programs like the others.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::Ordering;

use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

use crate::wl::{self, LayerContent, ToUi, ToWl};
use std::sync::Mutex;
use crate::{AppWindow, Shell, WlLayer};

/// App id in the shell -> program and the Wayland app_id it shows up with
const APPS: &[(&str, &[&str], &str)] = &[
    // NOXEN Web (WebKit, light)
    ("browser", &["/usr/bin/noxen-web"], "org.noxenos.web"),
    // NOXEN apps that are packages of their own (a program each, updated
    // one by one from the Store). Used only where they are switched on
    // (packaged_on) and until one fails to open: then the copy inside the
    // shell takes over
    ("calculator", &["/usr/bin/noxen-calc"], "org.noxenos.calc"),
];

/// NOXEN apps as their own programs: on where /var/lib/noxen/packaged-apps
/// is (phones that test it), off everywhere else for now
#[path = "zero.rs"]
pub mod zero;
/// a new app tried behind the screen, and repaired
#[path = "tryon.rs"]
pub mod tryon;

fn packaged_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::path::Path::new("/var/lib/noxen/packaged-apps").exists())
}

/// Packaged apps that did not open in this session: their built-in copy is used
static FAILED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Where an outside app's errors go: the user's runtime folder (the shell
/// is a normal user now and cannot write in /run)
fn app_log(app: &str) -> String {
    format!("{}/noxen-app-{app}.log", std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/run".into()))
}

fn packaged(app: &str) -> bool {
    app != "browser" && APPS.iter().any(|(a, _, _)| *a == app)
}

#[derive(Default)]
struct Wl {
    handle: Option<wl::Handle>,
    /// shell app id -> compositor window id
    windows: HashMap<String, u32>,
    /// launched, window not there yet
    pending: Option<String>,
    shown: Option<u32>,
    android_shown: bool,
    /// NOXEN: launched for Split View, Slide Over or a desktop window
    pending_extra: Vec<String>,
    /// the windows under the front one of a Windows program (its start
    /// picture, an installer's parts), last on top
    under: Vec<(String, u32)>,
    /// windows that asked for the whole screen
    full: Vec<u32>,
    /// windows that want the screen on its side (true) or upright (false)
    ways: HashMap<u32, bool>,
}

thread_local! {
    static WL: RefCell<Wl> = RefCell::new(Wl::default());
    static SCENE: RefCell<Scene> = RefCell::new(Scene::default());
    /// NOXEN: the scenes of the extra windows, by window
    static SCENES: RefCell<HashMap<u32, Scene>> = RefCell::new(HashMap::new());
}

/// Layers on screen (by surface) and textures waiting to be freed
#[derive(Default)]
struct Scene {
    cur: HashMap<u64, (Image, Option<gpu::Tex>)>,
    retire: Vec<Option<gpu::Tex>>,
    old: Vec<Option<gpu::Tex>>,
    /// shared memory surfaces: one texture each, kept and updated in place
    shm: HashMap<u64, gpu::ShmTex>,
    /// what the layer model shows now: (surface, texture, x, y, w, h). The
    /// same list again with no new pixels is not drawn again at all
    shown: Vec<(u64, u32, f32, f32, f32, f32)>,
}

/// The app on the screen by itself, without the interface drawing it (the
/// backend's over.rs): when its window is one solid picture and four frames in
/// a row nothing lay over it. At the first thing that is drawn there the
/// interface takes over again: with the app's last picture in the next frame,
/// and in the same instant the one over it goes
#[cfg(feature = "device")]
mod over {
    use super::*;
    use i_slint_backend_linuxkms as kms;
    use std::time::{Duration, Instant};

    struct Shown {
        id: u32,
        key: u64,
        at: [i32; 4],
        /// the app's own width and height: the other way round on its side
        size: (i32, i32),
        fourcc: u32,
        modifier: u64,
        offset: u32,
        stride: u32,
        fd: std::os::fd::OwnedFd,
        token: u64,
    }

    #[derive(Default)]
    struct Over {
        now: Option<Shown>,
        /// the buffers of the frames before it, the newest last
        before: Vec<u64>,
        /// the interface has the app's picture again, its next frame shows it
        leaving: bool,
        clean: u32,
        not_before: Option<Instant>,
        times: u32,
    }

    thread_local! {
        static OVER: RefCell<Over> = RefCell::new(Over::default());
    }

    /// NOXEN_OVER_WHY=1: what keeps a picture off the screen, once per reason
    fn why(layers: &[crate::wl::Layer], one: Option<usize>, seen: &i_slint_renderer_skia::NoxenView, visible: bool) {
        thread_local!(static LAST: RefCell<Option<String>> = RefCell::new(std::env::var("NOXEN_OVER_WHY").is_ok().then(String::new)));
        LAST.with(|l| {
            let mut l = l.borrow_mut();
            let Some(last) = l.as_mut() else { return };
            let kinds: Vec<String> = layers
                .iter()
                .map(|l| {
                    let h = if l.hidden { " hidden" } else { "" };
                    match &l.content {
                        LayerContent::Dma { w, h: hh, fourcc, modifier, .. } => format!("dma {w}x{hh} {fourcc:x} {modifier:x}{h}"),
                        LayerContent::Shm { .. } => format!("shm{h}"),
                        LayerContent::Keep => format!("keep{h}"),
                    }
                })
                .collect();
            let now = format!("visible {visible} one {one:?} seen {seen:?} layers {kinds:?}");
            if now != *last {
                eprintln!("over: not now, {now}");
                *last = now;
            }
        });
    }

    fn solid(f: u32) -> bool {
        matches!(f, 0x3432_5258 | 0x3432_4258)
    }

    /// Takes the scene if it can go on the screen as it is
    pub fn take(ui: &AppWindow, id: u32, layers: Vec<crate::wl::Layer>, visible: bool) -> Option<Vec<crate::wl::Layer>> {
        let (on, leaving) = OVER.with(|o| {
            let o = o.borrow();
            (o.now.is_some(), o.leaving)
        });
        if leaving {
            return Some(layers);
        }
        let seen = i_slint_renderer_skia::noxen_view();
        let mut top = layers.iter().enumerate().filter(|(_, l)| !l.hidden);
        let one = top.next().filter(|_| top.next().is_none()).map(|(i, _)| i);
        let size = if seen.turn == 0 { (seen.at[2], seen.at[3]) } else { (seen.at[3], seen.at[2]) };
        let fits = visible
            && one.is_some_and(|i| !layers[i].flip && matches!(&layers[i].content, LayerContent::Dma { w, h, fourcc, modifier, .. } if (*modifier == 0 || seen.turn != 0) && solid(*fourcc) && (*w, *h) == size));
        if on {
            let same = OVER.with(|o| o.borrow().now.as_ref().is_some_and(|n| n.id == id && one.is_some_and(|i| layers[i].key == n.key)));
            if !same || !visible {
                leave(ui);
                return Some(layers);
            }
            if matches!(layers[one.unwrap_or(0)].content, LayerContent::Keep) {
                // nothing new in it
                presented();
                release_hidden(layers, one);
                return None;
            }
            if !fits {
                leave(ui);
                return Some(layers);
            }
        } else {
            let ready = fits
                && OVER.with(|o| {
                    let o = o.borrow();
                    o.clean >= 4 && o.not_before.is_none_or(|t| Instant::now() >= t)
                })
                && kms::over_ready();
            if !ready {
                why(&layers, one, &seen, visible);
                return Some(layers);
            }
        }
        let i = one?;
        let LayerContent::Dma { w, h, fourcc, modifier, fd, offset, stride, token } = &layers[i].content else { return Some(layers) };
        let (Ok(mine), Ok(theirs)) = (fd.try_clone(), fd.try_clone()) else { return Some(layers) };
        let new = Shown { id, key: layers[i].key, at: seen.at, size, fourcc: *fourcc, modifier: *modifier, offset: *offset, stride: *stride, fd: mine, token: *token };
        let at = (seen.at[0], seen.at[1]);
        let pic = if seen.turn == 0 {
            Some(kms::OverPicture { fd: theirs, w: *w as u32, h: *h as u32, fourcc: *fourcc, offset: *offset, stride: *stride, at })
        } else {
            crate::turner::turned(&crate::turner::Source { fd: &theirs, w: *w, h: *h, fourcc: *fourcc, offset: *offset, stride: *stride, modifier: *modifier }, seen.turn, at)
        };
        let Some(pic) = pic else {
            if on {
                leave(ui);
            }
            return Some(layers);
        };
        let told = WL.with(|x| x.borrow().handle.as_ref().map(|h| (h.taken.clone(), h.tx.clone())));
        let shown = kms::over_show(
            &pic,
            Box::new(move || {
                if let Some((taken, tx)) = told {
                    taken.store(true, Ordering::Release);
                    let _ = tx.send(ToWl::Presented);
                }
            }),
        );
        let Some(used) = shown else {
            if on {
                leave(ui);
            }
            return Some(layers);
        };
        let free = OVER.with(|o| {
            let mut o = o.borrow_mut();
            if let Some(old) = o.now.replace(new) {
                o.before.push(old.token);
            } else {
                o.times += 1;
                if o.times <= 3 {
                    eprintln!("over: the app's picture goes on the screen by itself, turned {}°, {}x{} at {},{}", seen.turn, seen.at[2], seen.at[3], seen.at[0], seen.at[1]);
                }
            }
            let n = o.before.len().saturating_sub(used);
            o.before.drain(..n).collect::<Vec<_>>()
        });
        for t in free {
            send(ToWl::Release(t));
        }
        if on {
            // the buffers the interface showed last are the app's again (its
            // textures stay, nobody sees them)
            SCENE.with(|s| {
                let mut s = s.borrow_mut();
                let s = &mut *s;
                for t in s.cur.values_mut().filter_map(|c| c.1.as_mut()).chain(s.retire.iter_mut().flatten()).chain(s.old.iter_mut().flatten()) {
                    let k = t.take_token();
                    if k != 0 {
                        send(ToWl::Release(k));
                    }
                }
            });
        }
        release_hidden(layers, one);
        None
    }

    /// What lies under the app's picture is not looked at: given back
    fn release_hidden(layers: Vec<crate::wl::Layer>, one: Option<usize>) {
        for (i, l) in layers.into_iter().enumerate() {
            if Some(i) == one {
                continue;
            }
            match l.content {
                LayerContent::Dma { token, .. } => send(ToWl::Release(token)),
                // whole again when it is needed: rows of it were missed
                LayerContent::Shm { .. } => {
                    if let Some(t) = SCENE.with(|s| s.borrow_mut().shm.remove(&l.key)) {
                        gpu::free_shm(t);
                    }
                }
                LayerContent::Keep => {}
            }
        }
    }

    /// The interface shows the app again, from now on also in pictures of the
    /// screen. The one over it goes with the next frame
    pub fn leave(ui: &AppWindow) {
        let pic = OVER.with(|o| {
            let mut o = o.borrow_mut();
            o.clean = 0;
            if o.now.is_none() || std::mem::replace(&mut o.leaving, true) {
                return None;
            }
            let n = o.now.as_mut()?;
            let fd = n.fd.try_clone().ok()?;
            Some((n.size, n.fourcc, n.modifier, n.offset, n.stride, fd, std::mem::take(&mut n.token), n.key))
        });
        let Some((size, fourcc, modifier, offset, stride, fd, token, key)) = pic else { return };
        let g = ui.global::<Shell>();
        if g.get_wl_scene() && g.get_app_open() {
            let place = SCENE.with(|s| s.borrow().shown.iter().find(|l| l.0 == key).copied());
            if let Some((_, _, x, y, w, h)) = place {
                let content = LayerContent::Dma { w: size.0, h: size.1, fourcc, modifier, fd, offset, stride, token };
                let layer = crate::wl::Layer { key, x, y, w, h, hidden: false, flip: false, content };
                let (out, _, _, _) = SCENE.with(|sc| take_scene(&mut sc.borrow_mut(), vec![layer], true, true));
                g.set_wl_layers(slint::ModelRc::new(slint::VecModel::from(out)));
            } else {
                send(ToWl::Release(token));
            }
        } else {
            send(ToWl::Release(token));
        }
        i_slint_renderer_skia::noxen_full_redraw();
        ui.window().request_redraw();
    }

    /// After every frame of the interface, before it goes on the screen
    pub fn drawn() {
        let s = i_slint_renderer_skia::noxen_view();
        let (on, leaving) = OVER.with(|o| {
            let mut o = o.borrow_mut();
            if s.drawn || s.touched {
                o.clean = if s.whole && !s.covered { o.clean + 1 } else { 0 };
            }
            (o.now.is_some(), o.leaving)
        });
        if !on {
            return;
        }
        if leaving || (s.touched && !s.drawn) {
            // this frame has all there is to see
            kms::over_off();
            let free = OVER.with(|o| {
                let mut o = o.borrow_mut();
                o.leaving = false;
                o.clean = 0;
                o.not_before = Some(Instant::now() + Duration::from_millis(500));
                let mut v = std::mem::take(&mut o.before);
                v.extend(o.now.take().map(|n| n.token).filter(|t| *t != 0));
                v
            });
            slint::Timer::single_shot(Duration::from_millis(100), move || {
                for t in free {
                    send(ToWl::Release(t));
                }
                if OVER.with(|o| o.borrow().now.is_none()) {
                    kms::over_forget();
                    crate::turner::forget();
                }
            });
        } else {
            let moved = s.drawn && OVER.with(|o| o.borrow().now.as_ref().is_some_and(|n| n.at != s.at));
            if s.covered || moved {
                slint::Timer::single_shot(Duration::ZERO, || {
                    if let Some(ui) = crate::controller::ui_handle() {
                        leave(&ui);
                    }
                });
            }
        }
    }

    pub fn on() -> bool {
        OVER.with(|o| o.borrow().now.is_some())
    }
}

/// Before a picture of the screen is taken: the app is in it
pub fn in_picture(_ui: &AppWindow) {
    #[cfg(feature = "device")]
    over::leave(_ui);
}

/// A frame was handed to the renderer: once it is drawn, the compositor is
/// told (frame callbacks, next frame). False while no notifier is installed
static PACED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Frames the interface has drawn (the screen turn waits for the first one
/// in its new layout)
pub static FRAMES_DRAWN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
thread_local! {
    static PRESENT_PENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The UI took a frame from the compositor: with the rendering notifier,
/// "taken" is given back once the frame is really drawn (the app then draws
/// its next frame in step with the display); without it, at once
fn frame_taken(drawn_later: bool) {
    if drawn_later && PACED.load(Ordering::Relaxed) {
        PRESENT_PENDING.with(|p| p.set(true));
        return;
    }
    presented();
}

fn presented() {
    WL.with(|x| {
        if let Some(h) = &x.borrow().handle {
            h.taken.store(true, Ordering::Release);
            // wakes the compositor thread now instead of at its next tick
            let _ = h.tx.send(ToWl::Presented);
        }
    });
}

fn program(app: &str) -> Option<&'static str> {
    if packaged(app) && (!packaged_on() || FAILED.lock().map(|f| f.iter().any(|x| x == app)).unwrap_or(true)) {
        return None;
    }
    APPS.iter().find(|(a, _, _)| *a == app).and_then(|(_, p, _)| p.iter().copied().find(|p| std::path::Path::new(p).exists()))
}

/// The shell shows app GPU buffers as textures: told to the browser
/// (NOXEN_WL_GPU=1), which may then draw with the GPU
pub(crate) static GPU_IMPORT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// How readily the kernel closes an app when memory runs out: before the
/// interface (-800) and the services that keep the tablet online (-900)
const APP_OOM: u16 = 300;

/// The command that starts an app. A small sh sets its own value and becomes
/// the app: what the app starts inherits it. Without this an app had the
/// interface's -800 and was among the last to go. From the interface it can
/// not be written: its /proc files, and a forked copy's, are root's
pub(crate) fn app_command(prog: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    let mut c = std::process::Command::new("/bin/sh");
    c.arg("-c").arg(format!("echo {APP_OOM} > /proc/self/oom_score_adj 2>/dev/null; [ -z \"$NOXEN_PRELOAD\" ] || export LD_PRELOAD=\"$NOXEN_PRELOAD\"; unset NOXEN_PRELOAD; exec \"$@\"")).arg("sh").arg(prog);
    c
}

#[cfg(all(test, target_os = "linux"))]
mod command_tests {
    #[test]
    fn a_limited_app_keeps_to_four_cores() {
        let mut c = std::process::Command::new("sleep").arg("5").spawn().unwrap();
        super::half_the_cores(c.id());
        let s = std::fs::read_to_string(format!("/proc/{}/status", c.id())).unwrap();
        let _ = c.kill();
        let _ = c.wait();
        let l = s.lines().find_map(|l| l.strip_prefix("Cpus_allowed_list:")).unwrap().trim().to_string();
        assert!(l.split(&['-', ','][..]).all(|n| n.parse::<u32>().unwrap() < 4), "{l}");
    }

    #[test]
    fn an_app_goes_before_the_interface() {
        let o = super::app_command("/bin/sh").args(["-c", "cat /proc/self/oom_score_adj; echo \"$1\"", "x", "two words"]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&o.stdout), "300\ntwo words\n");
        // a library to load goes to the program, not to the sh before it
        let mut c = super::app_command("/bin/sh");
        let o = c.args(["-c", "echo \"$LD_PRELOAD,$NOXEN_PRELOAD\""]).env(crate::zygote::PRELOAD, "/nowhere.so").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&o.stdout), "/nowhere.so,\n");
        assert_eq!(String::from_utf8_lossy(&o.stderr).matches("nowhere.so").count(), 1);
    }
}

/// Open a web page in the browser: started as from its icon, and told the
/// address over its socket. A link used to start a browser of its own beside
/// it, which nobody kept track of: the two met, one of them ended, and the
/// app closed again at every tap on its icon (seen on the tablet, 26/12)
pub fn open_url(ui: &AppWindow, url: &str) {
    if program("browser").is_none() {
        return;
    }
    let g = ui.global::<Shell>();
    let w = ui.window().size().to_logical(ui.window().scale_factor());
    if !(g.get_app_open() && g.get_app_id().as_str() == "browser") {
        g.invoke_open_app("browser".into(), w.width / 2.0 - 28.0, 60.0, 56.0);
    }
    crate::ctl_browser::open_page(url);
}

/// The app being opened, readable from other threads (the launch retries)
struct Waiting(std::sync::Mutex<Option<String>>);
impl Waiting {
    fn set(&self, v: Option<String>) {
        if let Ok(mut t) = WAITING_SINCE.lock() {
            *t = v.as_ref().map(|_| std::time::Instant::now());
        }
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = v;
    }
    fn with_pending<T>(&self, f: impl FnOnce(&Option<String>) -> T) -> T {
        f(&self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}
static WAITING: Waiting = Waiting(std::sync::Mutex::new(None));

pub fn start(ui: &AppWindow) {
    // Android's libraries linked once, when the start is over
    slint::Timer::single_shot(std::time::Duration::from_secs(8), || {
        std::thread::spawn(|| {
            crate::zygote::start(crate::zygote::Of::Android);
            // the web apps' after it, once the start is over and with room
            std::thread::sleep(std::time::Duration::from_secs(12));
            if mem_available_mb() > 500 {
                crate::zygote::start(crate::zygote::Of::Web);
            }
        });
    });
    let weak = ui.as_weak();
    let h = wl::start(move |ev| {
        let weak = weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                on_event(&ui, ev);
            }
        });
    });
    match &h {
        Some(h) => {
            eprintln!("wayland: apps connect to {}", h.socket);
            crate::art::set_socket(&h.socket);
            *SOCKET_NAME.lock().unwrap_or_else(|e| e.into_inner()) = Some(h.socket.clone());
            // after an update of ART: its common part made again, once the
            // start is over, not when an app is opened
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_secs(8));
                if crate::art::look_files() {
                    let _ = slint::invoke_from_event_loop(|| {
                        let (Some(ui), Some(st)) = (crate::controller::ui_handle(), crate::controller::shared()) else { return };
                        if let Ok(s) = st.try_borrow() {
                            crate::controller::push_apps(&ui, &s);
                        };
                    });
                }
                // the common part first: every app opens with it, half a minute
                if crate::art::ready() && !crate::art::list().is_empty() {
                    crate::art::warm();
                }
                // after an update this is minutes of work for half the cores:
                // not while the tablet is new in the hand (26/12): when the
                // screen goes off, a quarter of an hour at the latest
                for _ in 0..30 {
                    std::thread::sleep(std::time::Duration::from_secs(30));
                    if std::path::Path::new("/run/noxen-screen-off").exists() {
                        break;
                    }
                }
                if crate::art::ready() && !crate::art::list().is_empty() {
                    crate::art::warm();
                    crate::art::compile_old();
                }
                // from then on, each time the screen went off for a minute: a
                // large app opened since has its list of what it uses
                let off = || std::path::Path::new("/run/noxen-screen-off").exists();
                let mut done = false;
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(60));
                    if !off() {
                        done = false;
                    } else if !done && crate::art::ready() {
                        done = true;
                        crate::art::compile_old();
                    }
                }
            });
        }
        None => eprintln!("wayland: compositor not started"),
    }
    // GPU import of app pictures (dmabuf zero copy, kept textures for shared
    // memory) whenever the shell draws with GL; a failed import turns it off
    // again (ToWl::Gpu(false)) and the CPU path takes over
    if h.is_some() && std::env::var("NOXEN_RENDERER").map(|r| r == "gpu").unwrap_or(false) && gpu::available() {
        if let Some(h) = &h {
            let _ = h.tx.send(ToWl::Gpu(true));
            GPU_IMPORT.store(true, Ordering::Relaxed);
        }
    }
    // Frame pacing: the compositor hears that a frame was drawn right after
    // the renderer drew it. Renderers without notifiers (software) answer at
    // once as before
    let installed = ui
        .window()
        .set_rendering_notifier(|state, _| {
            if matches!(state, slint::RenderingState::AfterRendering) {
                // the first frame is drawn: the GL context is there, so the
                // GPU can say which layouts it reads
                if FRAMES_DRAWN.fetch_add(1, Ordering::Relaxed) == 0 && GPU_IMPORT.load(Ordering::Relaxed) {
                    // (only plain ones where the screen can show them by itself)
                    #[cfg(feature = "device")]
                    let plain = i_slint_backend_linuxkms::over_ready();
                    #[cfg(not(feature = "device"))]
                    let plain = false;
                    eprintln!("over: apps straight on the screen: {plain}");
                    let list = if plain { Vec::new() } else { gpu::layouts() };
                    if !list.is_empty() {
                        eprintln!("wayland: {} buffer layouts from the GPU offered to the apps", list.len());
                        send(ToWl::Formats(list));
                    }
                }
                if PRESENT_PENDING.with(|p| p.replace(false)) {
                    presented();
                }
                #[cfg(feature = "device")]
                over::drawn();
                let waiting = AFTER_FRAME.with(|a| std::mem::take(&mut *a.borrow_mut()));
                for f in waiting {
                    slint::Timer::single_shot(std::time::Duration::ZERO, f);
                }
            }
        })
        .is_ok();
    PACED.store(installed, Ordering::Relaxed);
    WL.with(|w| w.borrow_mut().handle = h);
    let g = ui.global::<Shell>();
    #[cfg(feature = "device")]
    {
        i_slint_backend_linuxkms::set_touch_hook(touch_hook);
        i_slint_backend_linuxkms::set_touch_gate(crate::reader::gate);
    }
    g.on_wl_touch(|kind, slot, x, y| {
        if kind == 2 {
            LAST_TAP.with(|t| t.set(Some(std::time::Instant::now())));
            // a field that already had the focus before the tap (a terminal
            // like Console: its text input is on from the start): the tap
            // opens the keyboard (05/12)
            let term = crate::controller::ui_handle().map(|ui| {
                let id = ui.global::<Shell>().get_app_id().to_lowercase();
                ["console", "kgx", "terminal", "term"].iter().any(|t| id.contains(t))
            }).unwrap_or(false);
            if KB_WANT.with(|k| k.get()) || term {
                if let Some(ui) = crate::controller::ui_handle() {
                    let g = ui.global::<Shell>();
                    if g.get_wl_app() && g.get_app_open() && !g.get_wl_kb() {
                        g.set_wl_kb(true);
                    }
                }
            }
        }
        if HOOK_ALIVE.with(|h| h.get()) {
            // every finger comes from the hook: the TouchArea only says that
            // a touch began on the app, and where the app sits on screen
            if kind == 0 {
                let (wx, wy) = WIN0.with(|w| w.get());
                OFFSET.with(|o| o.set((wx - x as f32, wy - y as f32)));
                let first = FIRST.with(|f| f.get());
                // of two fingers the first one left: Slint begins a new touch
                // with the other. The app has that finger already, and one
                // more that nobody lifts stopped all of its buttons (27/12)
                if FINGERS.with(|f| f.get()) != 0 || GLASS.with(|g| g.get()) & (1 << first) == 0 {
                    return;
                }
                HOOK_OWNS.with(|h| h.set(true));
                FINGERS.with(|f| f.set(1 << first));
                send_shown(|id| ToWl::Touch { id, kind: 0, slot: first, x: x as f64, y: y as f64, t: crate::wl::now_ms() });
            }
            return;
        }
        send_shown(|id| ToWl::Touch { id, kind: kind as u8, slot, x: x as f64, y: y as f64, t: crate::wl::now_ms() });
    });
    g.on_wl_back(|| {
        // Android: its own back key; a browser: Alt+Left
        let android = WL.with(|w| w.borrow().android_shown);
        send_shown(|_| if android { ToWl::Key(158) } else { ToWl::Chord(vec![56], 105) });
    });
    g.on_wl_size(|w, h| {
        let size = (w.round() as i32, h.round() as i32);
        // While the screen turns the app keeps its old size: told at once,
        // it drew itself again at the new size in the middle of the turn,
        // and every new frame of it made the turning layer draw the whole
        // interface again: the turn stuttered. It gets the size at the end
        let turning = crate::controller::ui_handle().map(|ui| ui.global::<Shell>().get_rotating()).unwrap_or(false);
        if turning {
            let first = PENDING_SIZE.with(|p| p.replace(Some(size)).is_none());
            if first {
                size_after_turn();
            }
            return;
        }
        PENDING_SIZE.with(|p| p.set(None));
        LAST_SIZE.with(|s| s.set(size));
        send(ToWl::Size { w: size.0, h: size.1 });
    });
}

thread_local! {
    // the app's new size, held back while the screen turns
    static PENDING_SIZE: std::cell::Cell<Option<(i32, i32)>> = const { std::cell::Cell::new(None) };
    // the size the app on screen has, in points
    static LAST_SIZE: std::cell::Cell<(i32, i32)> = const { std::cell::Cell::new((0, 0)) };
}

fn size_after_turn() {
    slint::Timer::single_shot(std::time::Duration::from_millis(60), || {
        let turning = crate::controller::ui_handle().map(|ui| ui.global::<Shell>().get_rotating()).unwrap_or(false);
        if turning {
            size_after_turn();
            return;
        }
        if let Some((w, h)) = PENDING_SIZE.with(|p| p.take()) {
            LAST_SIZE.with(|s| s.set((w, h)));
            send(ToWl::Size { w, h });
        }
    });
}

fn send(m: ToWl) {
    WL.with(|w| {
        if let Some(h) = &w.borrow().handle {
            let _ = h.tx.send(m);
        }
    });
}

/// How the app on the screen wants it: Some(true) on its side, None: any way
pub fn way() -> Option<bool> {
    WL.with(|w| {
        let w = w.borrow();
        w.shown.and_then(|id| w.ways.get(&id).copied())
    })
}

/// Some window still has a wish
pub fn any_way() -> bool {
    WL.with(|w| !w.borrow().ways.is_empty())
}

fn send_shown(f: impl FnOnce(u32) -> ToWl) {
    let id = WL.with(|w| w.borrow().shown);
    if let Some(id) = id {
        send(f(id));
    }
}

fn on_event(ui: &AppWindow, ev: ToUi) {
    let g = ui.global::<Shell>();
    // an app window's picture may change in place (same GPU texture): the
    // next frame is drawn whole, not only what the shell itself changed
    #[cfg(feature = "device")]
    let ev = match ev {
        ToUi::Scene { id, layers } if WL.with(|x| x.borrow().shown) == Some(id) => match over::take(ui, id, layers, g.get_app_open()) {
            Some(layers) => ToUi::Scene { id, layers },
            None => return,
        },
        ev => ev,
    };
    i_slint_renderer_skia::noxen_full_redraw();
    match ev {
        ToUi::Opened { id, app_id, .. } => {
            let mut show = false;
            let mut extra_for: Option<String> = None;
            let mut now_full = None;
            WL.with(|w| {
                let mut w = w.borrow_mut();
                // which shell app this window belongs to
                let lower = app_id.to_lowercase();
                let app = crate::art::by_window(&lower)
                    .or_else(|| APPS
                    .iter()
                    .find(|(_, _, a)| lower.contains(a))
                    .map(|(s, _, _)| s.to_string()))
                    // an Android app before its window has its name
                    .or_else(|| (lower == "com.example.demo_application").then(|| w.pending.iter().chain(&w.pending_extra).find(|p| crate::art::valid(p)).cloned()).flatten())
                    // NOXEN Screen Cast: scrcpy's window, UxPlay's picture. The
                    // window comes before its name (SDL names it a moment
                    // later): no name while the phone is awaited is scrcpy
                    .or_else(|| if lower.contains("scrcpy") || lower.is_empty() { w.pending_extra.iter().find(|p| *p == "cast:phone").cloned() } else { None })
                    .or_else(|| if lower.contains("uxplay") || lower.contains("gstreamer") || lower.is_empty() { w.pending_extra.iter().find(|p| *p == "cast:airplay").cloned() } else { None })
                    .or_else(|| crate::linux_apps::matches_app_id(&lower))
                    // a window with no app_id while the browser was started
                    // in the background is the browser, not the app being
                    // opened (0.5.6: K-9 Mail showed the browser)
                    .or_else(|| if lower.is_empty() { PRELOAD.lock().ok().and_then(|mut p| p.take()).map(|a| a.to_string()) } else { None })
                    // NOXEN: a Windows program (Wine names its windows after the .exe)
                    // (an installer's second part has another name: it belongs to
                    // the program being opened, or to the one in front)
                    .or_else(|| {
                        let win = |p: &&String| crate::windows::mine(p);
                        let front = || w.shown.and_then(|s| w.windows.iter().find(|(_, v)| **v == s)).map(|(k, _)| k);
                        let last = || w.windows.keys().find(win);
                        if lower.ends_with(".exe") || lower.ends_with(".tmp") || lower.contains("wine") {
                            w.pending.iter().chain(&w.pending_extra).find(win).or_else(|| front().filter(win)).or_else(last).cloned()
                        } else {
                            None
                        }
                    })
                    .or_else(|| w.pending.clone().filter(|p| lower.is_empty() || !p.contains('.') || lower.contains(&p.to_lowercase())))
                    // the app started ahead of its opening: GTK says the name
                    // a moment after the window is there. Without this none of
                    // them ever had a window: 90 s of work after each start of
                    // the tablet, then closed (26/12)
                    .or_else(|| if lower.is_empty() && w.pending_extra.is_empty() { zero::waits().filter(|a| !w.windows.contains_key(a)) } else { None });
                if let Some(app) = app {
                    window_up(&app);
                    if !w.windows.contains_key(&app) {
                        w.windows.insert(app.clone(), id);
                    } else if crate::windows::mine(&app) {
                        if let Some(old) = w.windows.insert(app.clone(), id) {
                            w.under.push((app.clone(), old));
                        }
                    }
                    // NOXEN: wanted in Split View, Slide Over or a window
                    if let Some(i) = w.pending_extra.iter().position(|p| *p == app) {
                        w.pending_extra.remove(i);
                        extra_for = Some(app.clone());
                        return;
                    }
                    if w.pending.as_deref() == Some(app.as_str()) {
                        w.pending = None;
                        WAITING.set(None);
                    }
                    if g.get_app_open() && g.get_app_id().as_str() == app {
                        w.shown = Some(id);
                        now_full = Some(w.full.contains(&id));
                        show = true;
                    }
                }
            });
            if let Some(app) = extra_for {
                crate::wm::wl_opened(ui, &app, id);
            } else if show {
                g.set_wl_full(now_full.unwrap_or(false));
                send(ToWl::Show(Some(id)));
            } else if let Some(app) = WL.with(|w| w.borrow().windows.iter().find(|(k, v)| **v == id && *k != "browser").map(|(k, _)| k.clone())) {
                zero::window(&app);
            } else if WL.with(|w| w.borrow().windows.get("browser") == Some(&id)) {
                // the browser in standby: paused once its window is up
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_secs(4));
                    let _ = slint::invoke_from_event_loop(|| {
                        let Some(ui) = crate::controller::ui_handle() else { return };
                        let g = ui.global::<Shell>();
                        if !(g.get_app_open() && g.get_app_id().as_str() == "browser") {
                            pause_app("browser", true);
                        }
                    });
                });
            }
        }
        ToUi::Scene { id, layers } => {
            let shown = WL.with(|x| x.borrow().shown);
            // NOXEN: an extra window (Split View, Slide Over, a desktop window)
            if shown != Some(id) && crate::wm::has_wl(id) {
                let (out, failed, _, same) = SCENES.with(|s| take_scene(s.borrow_mut().entry(id).or_default(), layers, true, false));
                if failed {
                    send(ToWl::Gpu(false));
                }
                if !same {
                    crate::wm::wl_layers(ui, id, out);
                }
                return;
            }
            let visible = shown == Some(id) && g.get_app_open();
            let (out, failed, uploaded, same) = SCENE.with(|sc| take_scene(&mut sc.borrow_mut(), layers, visible, true));
            let _ = uploaded;
            if failed {
                send(ToWl::Gpu(false));
            }
            if visible && !same {
                g.set_wl_layers(slint::ModelRc::new(slint::VecModel::from(out)));
            }
            if visible {
                g.set_wl_scene(true);
                g.set_wl_has_frame(true);
                crate::guard::app_shown(&g.get_app_id());
            }
            frame_taken(visible && !same);
        }
        ToUi::Title { .. } => {}
        ToUi::Way { id, way } => {
            let on = WL.with(|w| {
                let mut w = w.borrow_mut();
                w.ways.remove(&id);
                match way {
                    0 | 6 | 8 | 11 => w.ways.insert(id, true),
                    1 | 7 | 9 | 12 => w.ways.insert(id, false),
                    _ => None,
                };
                !w.ways.is_empty()
            });
            if on {
                crate::ctl_rotate::watch();
            }
        }
        ToUi::Full { id, on } => {
            let shown = WL.with(|w| {
                let mut w = w.borrow_mut();
                w.full.retain(|x| *x != id);
                if on {
                    w.full.push(id);
                }
                w.shown == Some(id)
            });
            if shown {
                g.set_wl_full(on);
            }
        }
        // a text field in the app got focus: the keyboard opens by itself
        // Only after a tap in the app: a page that puts the cursor in a field
        // by itself (YouTube, search pages) opened the keyboard over half the
        // screen as soon as the browser opened (04/12)
        ToUi::Keyboard(on) => {
            KB_WANT.with(|k| k.set(on));
            let tapped = LAST_TAP.with(|t| t.get().map(|t| t.elapsed() < std::time::Duration::from_millis(3000)).unwrap_or(false));
            if g.get_wl_app() && g.get_app_open() && (!on || tapped) {
                g.set_wl_kb(on);
            }
        }
        ToUi::Field(f) => {
            FIELD.with(|x| *x.borrow_mut() = Some(f));
            crate::controller::field_changed(ui);
        }
        ToUi::Frame { id, buf } => {
            let shown = WL.with(|x| x.borrow().shown);
            if shown != Some(id) && crate::wm::has_wl(id) {
                crate::wm::wl_frame(ui, id, Image::from_rgba8_premultiplied(buf));
                return;
            }
            let visible = shown == Some(id) && g.get_app_open();
            if visible {
                g.set_wl_frame(Image::from_rgba8_premultiplied(buf));
                g.set_wl_scene(false);
                g.set_wl_has_frame(true);
                crate::guard::app_shown(&g.get_app_id());
            }
            frame_taken(visible);
        }
        ToUi::Dma { id, w, h, fourcc, modifier, fd, offset, stride, token } => {
            let shown = WL.with(|x| x.borrow().shown);
            if shown == Some(id) && g.get_app_open() {
                match gpu::import(w, h, fourcc, modifier, &fd, offset, stride) {
                    Some(tex) => {
                        let img = unsafe {
                            slint::BorrowedOpenGLTextureBuilder::new_gl_2d_rgba_texture(tex.tex, (w as u32, h as u32).into()).build()
                        };
                        g.set_wl_frame(img);
                        g.set_wl_has_frame(true);
                        crate::guard::app_shown(&g.get_app_id());
                        // the frame before last is surely off screen now
                        for old in gpu::push(tex, token) {
                            send(ToWl::Release(old));
                        }
                    }
                    None => {
                        eprintln!("wayland: GPU buffer import failed ({fourcc:#x}, modifier {modifier:#x}), copying on the CPU");
                        send(ToWl::Gpu(false));
                        send(ToWl::Release(token));
                    }
                }
            } else {
                send(ToWl::Release(token));
            }
            frame_taken(shown == Some(id) && g.get_app_open());
        }
        ToUi::Closed { id } => {
            WL.with(|w| w.borrow_mut().ways.remove(&id));
            // a Windows program closed one of its windows: the one under it
            let next = WL.with(|w| {
                let mut w = w.borrow_mut();
                if let Some(i) = w.under.iter().position(|(_, v)| *v == id) {
                    w.under.remove(i);
                    return Some(None);
                }
                let app = w.windows.iter().find(|(_, v)| **v == id).map(|(k, _)| k.clone())?;
                let i = w.under.iter().rposition(|(a, _)| *a == app)?;
                let (_, prev) = w.under.remove(i);
                w.windows.insert(app, prev);
                let front = w.shown == Some(id);
                if front {
                    w.shown = Some(prev);
                }
                // a window of the desktop goes the usual way
                front.then_some(Some(prev))
            });
            if let Some(next) = next {
                if let Some(prev) = next {
                    send(ToWl::Show(Some(prev)));
                }
                return;
            }
            SCENES.with(|s| {
                if let Some(mut sc) = s.borrow_mut().remove(&id) {
                    drop_scene(&mut sc);
                }
            });
            crate::wm::wl_closed(ui, id);
            let mut was_shown = false;
            WL.with(|w| {
                let mut w = w.borrow_mut();
                w.windows.retain(|_, v| *v != id);
                w.full.retain(|x| *x != id);
                if w.shown == Some(id) {
                    w.shown = None;
                    was_shown = true;
                }
            });
            if was_shown {
                g.set_wl_has_frame(false);
                if g.get_app_open() {
                    g.invoke_close_app();
                }
            }
        }
    }
}

/// A scene of app layers into textures: (layers for the UI, failed GPU
/// import, new pixels uploaded, same as last time). `sc` is the main
/// window's scene or an extra window's own one
fn take_scene(sc: &mut Scene, layers: Vec<crate::wl::Layer>, visible: bool, main: bool) -> (Vec<WlLayer>, bool, bool, bool) {
    let mut out: Vec<WlLayer> = Vec::new();
    let mut failed = false;
    let mut uploaded = false;
    let mut same = false;
    let mut next: HashMap<u64, (Image, Option<gpu::Tex>)> = HashMap::new();
    let mut next_shm: HashMap<u64, gpu::ShmTex> = HashMap::new();
    let mut list = Vec::with_capacity(layers.len());
    let mut under = Vec::new();
    for l in layers {
        let entry = match l.content {
            LayerContent::Keep => sc.cur.remove(&l.key),
            LayerContent::Shm { w, h, bgra, pixels, damage } => {
                if let Some(old) = sc.cur.remove(&l.key) {
                    sc.retire.push(old.1);
                }
                let old = sc.shm.remove(&l.key);
                if !visible {
                    // nothing uploaded: the texture would miss these
                    // rows, so it goes and comes back whole later
                    if let Some(t) = old {
                        gpu::free_shm(t);
                    }
                    None
                } else {
                    let had = old.as_ref().map(|t| t.tex.get());
                    let px = pixels.lock().unwrap_or_else(|e| e.into_inner());
                    match gpu::upload_shm(old, w, h, bgra, &px, &damage) {
                        Some(t) => {
                            uploaded |= had != Some(t.tex.get()) || !damage.is_empty();
                            let img = unsafe {
                                slint::BorrowedOpenGLTextureBuilder::new_gl_2d_rgba_texture(t.tex, (w as u32, h as u32).into()).build()
                            };
                            next_shm.insert(l.key, t);
                            Some((img, None))
                        }
                        None => {
                            // no GL context: a copy the renderer
                            // uploads itself (the old way)
                            let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(w as u32, h as u32);
                            let n = (w * h * 4) as usize;
                            let dst = buf.make_mut_bytes();
                            if px.len() >= n {
                                dst.copy_from_slice(&px[..n]);
                                if bgra {
                                    for p in dst.chunks_exact_mut(4) {
                                        p.swap(0, 2);
                                    }
                                }
                            }
                            uploaded = true;
                            Some((Image::from_rgba8_premultiplied(buf), None))
                        }
                    }
                }
            }
            LayerContent::Dma { w, h, fourcc, modifier, fd, offset, stride, token } => {
                if let Some(old) = sc.cur.remove(&l.key) {
                    sc.retire.push(old.1);
                }
                if !visible {
                    send(ToWl::Release(token));
                    None
                } else {
                    match gpu::import(w, h, fourcc, modifier, &fd, offset, stride) {
                        Some(mut tex) => {
                            tex.set_token(token);
                            let img = unsafe {
                                slint::BorrowedOpenGLTextureBuilder::new_gl_2d_rgba_texture(tex.tex, (w as u32, h as u32).into())
                                    .origin(if l.flip { slint::BorrowedOpenGLTextureOrigin::BottomLeft } else { slint::BorrowedOpenGLTextureOrigin::TopLeft })
                                    .build()
                            };
                            Some((img, Some(tex)))
                        }
                        None => {
                            eprintln!("wayland: GPU buffer import failed ({fourcc:#x}, modifier {modifier:#x})");
                            failed = true;
                            send(ToWl::Release(token));
                            None
                        }
                    }
                }
            }
        };
        if let Some((img, tex)) = entry {
            let tid = tex.as_ref().map(|t| t.tex.get()).or_else(|| next_shm.get(&l.key).map(|t| t.tex.get())).unwrap_or(0);
            list.push((l.key, tid, l.x, l.y, l.w, l.h));
            // window points to shell points (see wl::app_k)
            let k = crate::wl::app_k() as f32;
            if l.hidden {
                under.push(l.key);
            } else {
                out.push(WlLayer { x: l.x / k, y: l.y / k, w: l.w / k, h: l.h / k, img: img.clone() });
            }
            next.insert(l.key, (img, tex));
        }
    }
    // surfaces gone from the window
    let gone: Vec<_> = sc.cur.drain().map(|(_, v)| v.1).collect();
    sc.retire.extend(gone);
    sc.cur = next;
    for (_, t) in sc.shm.drain() {
        gpu::free_shm(t);
    }
    sc.shm = next_shm;
    // the same textures at the same places and no new pixels:
    // nothing to draw (texture 0 is a CPU copy, always new). A new
    // model otherwise, also when only rows of a kept texture
    // changed: that redraws with any renderer, partial ones too
    same = !uploaded && list == sc.shown && list.iter().all(|l| l.1 != 0);
    let mut tops = list.iter().filter(|l| !under.contains(&l.0));
    let one = tops.next().filter(|_| tops.next().is_none()).map(|l| l.1).unwrap_or(0);
    if main {
        i_slint_renderer_skia::noxen_view_watch(one);
    }
    sc.shown = list;
    // textures replaced two scenes ago are off screen now
    let old: Vec<_> = std::mem::take(&mut sc.old);
    for t in old.into_iter().flatten() {
        send(ToWl::Release(gpu::drop_tex(t)));
    }
    sc.old = std::mem::take(&mut sc.retire);
    (out, failed, uploaded, same)
}

thread_local! {
    static AFTER_FRAME: RefCell<Vec<Box<dyn FnOnce()>>> = const { RefCell::new(Vec::new()) };
}

/// `f` once the next frame is drawn, or in 80 ms when none comes
pub fn after_frame(f: impl FnOnce() + 'static) {
    let f = std::rc::Rc::new(std::cell::Cell::new(Some(f)));
    let once = move |f: &std::rc::Rc<std::cell::Cell<Option<_>>>| {
        let f = f.clone();
        move || {
            if let Some(f) = f.take() {
                let f: Box<dyn FnOnce()> = Box::new(f);
                f();
            }
        }
    };
    AFTER_FRAME.with(|a| a.borrow_mut().push(Box::new(once(&f))));
    slint::Timer::single_shot(std::time::Duration::from_millis(80), once(&f));
}

/// The shell opens `app`: show its window, start it if it isn't running
pub fn open(ui: &AppWindow, app: &str, android: bool) {
    let g = ui.global::<Shell>();
    if app == "browser" {
        crate::ctl_browser::connect();
        crate::ctl_browser::wake();
    }
    // a Linux app from the Store: its desktop file says how to start it
    let linux = if app.starts_with("linux.") { crate::linux_apps::command(app) } else { None };
    let prog = if android { (crate::art::ready() && crate::art::installed(app)).then_some(crate::art::RUNNER) } else if linux.is_some() { Some("") } else { program(app) };
    let Some(prog) = prog else {
        // a system app: the outside app (if one was shown) goes to the background
        hide(ui);
        g.set_wl_app(false);
        if android {
            crate::controller::toast(ui, "Set up mobile apps first: Settings, Mobile apps");
        }
        return;
    };
    zero::opened(app);
    g.set_wl_app(true);
    g.set_wl_has_frame(false);
    let icon = if android { crate::art::icon(app).and_then(|p| crate::icons::picture(&p)) } else { None };
    g.set_wl_splash(icon.is_some() && WL.with(|w| !w.borrow().windows.contains_key(app)));
    g.set_wl_icon(icon.unwrap_or_default());
    last_picture(ui, app);
    g.set_wl_status(if android && !crate::art::storage(app).exists() { "The first time takes a little longer".into() } else { "Opening…".into() });
    WL.with(|w| w.borrow_mut().android_shown = android);
    g.set_wl_kb(false);
    let (win, socket) = WL.with(|w| {
        let w = w.borrow();
        (w.windows.get(app).copied(), w.handle.as_ref().map(|h| h.socket.clone()))
    });
    let Some(socket) = socket else { return };
    match win {
        Some(id) => {
            if android {
                crate::guard::app_starting(app);
            }
            pause_app(app, false);
            BG_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            WL.with(|w| w.borrow_mut().shown = Some(id));
            g.set_wl_full(WL.with(|w| w.borrow().full.contains(&id)));
            send(ToWl::Show(Some(id)));
        }
        None => {
            g.set_wl_full(false);
            // 0.6.24: a browser started in standby and paused before its
            // window came up (screen off a moment later) has no window yet:
            // it has to run again to make one. It stayed stopped on screen,
            // grey page, "the browser does not work"
            pause_app(app, false);
            WL.with(|w| {
                let mut w = w.borrow_mut();
                w.shown = None;
                w.pending = Some(app.to_string());
            });
            crate::guard::app_starting(app);
            send(ToWl::Show(None));
            WAITING.set(Some(app.to_string()));
            // asked for twice before its window is up: one is enough. Two of
            // an Android app shared its files, and the one that gave up
            // closed the window of the other
            if starting(app) {
                return;
            }
            if android && app_pids().iter().any(|(a, _)| a == app) {
                // running without a window: that one gives none any more
                kill_app(app);
            }
            match &linux {
                Some(argv) => spawn_app(app, &argv[0], &argv[1..], &socket),
                None => spawn_app(app, prog, &[], &socket),
            }
        }
    }
}

/// The NOXEN web apps keep a picture of the page last seen: shown at the tap,
/// until the app's own window (with the same picture) is up. Read on its own
/// thread, 60 to 100 ms on the tablet
fn last_picture(ui: &AppWindow, app: &str) {
    let g = ui.global::<Shell>();
    g.set_wl_last(Image::default());
    if !app.starts_with("linux.d.app.noxen.") || WL.with(|w| w.borrow().windows.contains_key(app)) {
        return;
    }
    let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else { return };
    let f = home.join(".local/share/noxen-apps").join(app).join(".local/share/noxen-last.png");
    let app = app.to_string();
    crate::bg(move || {
        let Some(i) = std::fs::read(&f).ok().and_then(|d| image::load_from_memory(&d).ok()) else { return };
        let i = i.to_rgba8();
        let (w, h) = i.dimensions();
        let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(i.as_raw(), w, h);
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = crate::controller::ui_handle() else { return };
            let g = ui.global::<Shell>();
            if g.get_app_id() == app.as_str() && !g.get_wl_has_frame() {
                g.set_wl_last(Image::from_rgba8(buf));
            }
        });
    });
}

/// An app started in the background, waiting for its window
static PRELOAD: std::sync::Mutex<Option<&'static str>> = std::sync::Mutex::new(None);

/// Minutes an Android app stays in the background, paused, before it closes.
/// 0: when memory is short
pub static ANDROID_IDLE_MIN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The next browser start is a standby one (NOXEN_WEB_STANDBY)
static BROWSER_STANDBY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

thread_local! {
    /// The last finger lifted in an outside app (the keyboard may open after it)
    static LAST_TAP: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
    // what the app's text input asks for right now (keyboard or not)
    static KB_WANT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The screen is off (locked): nothing new starts
static SCREEN_OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// What the screen going off paused, given back when it comes on
static STANDBY_PAUSED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
/// Screen off: every app with a process of its own stops (no CPU, no
/// battery) except the ones kept awake in Settings > Battery. Calls and messages live in the
/// shell and keep working. All of it is back the moment the screen is on
pub fn standby_enter(keep: &[String]) {
    SCREEN_OFF.store(true, Ordering::Relaxed);
    let apps: Vec<String> = {
        let p = PIDS.lock().unwrap_or_else(|e| e.into_inner());
        let mut v: Vec<String> = p.iter().map(|(a, _)| a.clone()).collect();
        v.dedup();
        v
    };
    let mut paused = STANDBY_PAUSED.lock().unwrap_or_else(|e| e.into_inner());
    for a in apps {
        if keep.contains(&a) || paused.contains(&a) {
            continue;
        }
        pause_app(&a, true);
        paused.push(a);
    }

}

/// Screen on: what standby paused goes on. Only the app on screen runs;
/// apps in the background stay paused as before
pub fn standby_leave() {
    if !SCREEN_OFF.swap(false, Ordering::Relaxed) {
        return;
    }
    let paused: Vec<String> = std::mem::take(&mut *STANDBY_PAUSED.lock().unwrap_or_else(|e| e.into_inner()));
    let shown_app: Option<String> = crate::controller::ui_handle().and_then(|ui| {
        let g = ui.global::<Shell>();
        (g.get_app_open() && g.get_wl_app()).then(|| g.get_app_id().to_string())
    });
    for a in paused {
        if shown_app.as_deref() == Some(a.as_str()) {
            pause_app(&a, false);
        }
    }

}

/// Desktop apps started by the shell: (app, pid)
static PIDS: std::sync::Mutex<Vec<(String, u32)>> = std::sync::Mutex::new(Vec::new());

fn mem_available_mb() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|m| m.lines().find(|l| l.starts_with("MemAvailable:")).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()))
        .map(|kb| kb / 1024)
        .unwrap_or(u64::MAX)
}

/// A process group just started goes after the interface on the processor,
/// not beside it: the tablet's speed service gives the interface nice -10,
/// which it would inherit. From here, not in the child: code between fork and
/// exec makes Rust copy this whole process first, a pause at every app start
pub(crate) fn usual_place(pid: u32) {
    unsafe { libc::setpriority(libc::PRIO_PGRP as _, pid as _, 0) };
    crate::rest::usual_turn(pid);
}

/// An app the user limited: the first four cores. What it starts later
/// inherits them
fn half_the_cores(pid: u32) {
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        for c in 0..4 {
            libc::CPU_SET(c, &mut set);
        }
        libc::sched_setaffinity(pid as _, std::mem::size_of::<libc::cpu_set_t>(), &set);
        libc::setpriority(libc::PRIO_PGRP as _, pid as _, 5);
    }
}

/// The same for one program that is not a group of its own
pub(crate) fn usual_place_one(pid: u32) {
    unsafe { libc::setpriority(libc::PRIO_PROCESS as _, pid as _, 0) };
}

/// 1.7 GB of RAM or more (the 2 GB tablet)
fn roomy() -> bool {
    static R: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *R.get_or_init(|| {
        std::fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|m| m.lines().find(|l| l.starts_with("MemTotal:")).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()))
            .is_some_and(|kb| kb >= 1_700_000)
    })
}

/// With little memory left, an app in the background is closed (Firefox in
/// the background kept 500 MB in swap and the whole phone lagged, 01/12)
fn trim_background_apps() {
    // The system idles at about 200 MB available with 900 MB of zram free:
    // the old 250 MB limit closed the browser every time it went to the
    // background, even while it was still starting. Only real pressure
    // counts now: little RAM and little swap left
    let swap_free = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|m| m.lines().find(|l| l.starts_with("SwapFree:")).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()))
        .map(|kb| kb / 1024)
        .unwrap_or(0);
    if mem_available_mb() > 110 || swap_free > 250 {
        return;
    }
    let shown = WL.with(|w| {
        let w = w.borrow();
        w.shown.and_then(|id| w.windows.iter().find(|(_, v)| **v == id).map(|(k, _)| k.clone()))
    });
    let mut pids = PIDS.lock().unwrap_or_else(|e| e.into_inner());
    let (keep, close): (Vec<_>, Vec<_>) = pids.drain(..).partition(|(app, _)| Some(app) == shown.as_ref());
    *pids = keep;
    for (app, pid) in close {
        eprintln!("wayland: low memory, closing {app} ({pid})");
        // the whole process group: Firefox has a process per tab
        let _ = std::process::Command::new("kill").args(["-TERM", &format!("-{pid}"), &pid.to_string()]).status();
    }
}

/// NOXEN "Free memory": every outside app in the background closes (the
/// one on screen and the ones in Split View, Slide Over or a window stay).
/// How many were closed
pub fn close_background_apps() -> usize {
    let shown = WL.with(|w| {
        let w = w.borrow();
        w.shown.and_then(|id| w.windows.iter().find(|(_, v)| **v == id).map(|(k, _)| k.clone()))
    });
    let mut keep_apps = crate::wm::open_apps();
    keep_apps.extend(shown);
    let mut pids = PIDS.lock().unwrap_or_else(|e| e.into_inner());
    let (keep, close): (Vec<_>, Vec<_>) = pids.drain(..).partition(|(app, _)| keep_apps.contains(app));
    *pids = keep;
    let n = close.len();
    for (app, pid) in close {
        eprintln!("noxen: free memory, closing {app} ({pid})");
        let _ = std::process::Command::new("kill").args(["-TERM", &format!("-{pid}"), &pid.to_string()]).status();
        crate::ctl_mem::mark_killed(&app);
    }
    n
}

/// Start an outside app on the shell's Wayland socket; its stderr goes to
/// /run/noxen-app-<app>.log, its processes are remembered for closing
/// Folders of NOXEN OS' own apps that an app from the Store has no business
/// reading: preferences and the vault, mail, the Telegram session, the
/// browser's cookies and history
fn private_dirs() -> Vec<std::path::PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else { return Vec::new() };
    [".local/share/noxen", ".config/noxen", ".local/share/noxen-mail", ".cache/noxen-mail", ".local/share/noxen-novagram", ".local/share/noxen-web", ".cache/noxen-web"]
        .iter()
        .map(|d| home.join(d))
        .filter(|d| d.is_dir())
        .collect()
}

/// Linux apps from the Store start inside bubblewrap with those folders
/// covered by empty ones: the rest of the system is as they expect it.
/// The browser too, keeping its own folders (`keep`): a page that broke
/// out of the engine would not find the mail or the Telegram session.
/// Tried once; where it cannot run (no bubblewrap, no user namespaces in
/// the kernel) apps start as before
fn sandbox_args(keep: &str) -> Option<Vec<String>> {
    // (plain apps work, an app with a sandbox of its own inside works)
    static OK: std::sync::OnceLock<(bool, bool)> = std::sync::OnceLock::new();
    let mut a: Vec<String> = vec!["--die-with-parent".into(), "--dev-bind".into(), "/".into(), "/".into()];
    for d in private_dirs() {
        if !keep.is_empty() && d.to_string_lossy().contains(keep) {
            continue;
        }
        a.push("--tmpfs".into());
        a.push(d.to_string_lossy().to_string());
    }
    let (plain, nested) = *OK.get_or_init(|| {
        let run = |inner: &[&str]| {
            std::process::Command::new("bwrap")
                .args(&a)
                .args(inner)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
        };
        let plain = run(&["true"]);
        // the browser's engine starts its own sandbox for every page, with
        // its own namespaces and /proc: that has to work inside ours
        let nested = plain && run(&["bwrap", "--unshare-all", "--dev-bind", "/", "/", "--proc", "/proc", "--dev", "/dev", "true"]);
        eprintln!(
            "wayland: NOXEN OS' own data is {} Store apps, {} the browser",
            if plain { "hidden from" } else { "open to (no bubblewrap here)" },
            if nested { "hidden from" } else { "open to" }
        );
        (plain, nested)
    });
    if keep.is_empty() { plain.then_some(a) } else { nested.then_some(a) }
}

/// A home of its own for a Store app, as on Android: the app's files
/// (settings, logins, caches) live in ~/.local/share/noxen-apps/<app> and
/// that folder is its whole home. It does not see the files of any other
/// app. The user's own folders (Documents, Downloads, Pictures, Music,
/// Videos) are shared by all, and the look of the system (GTK settings,
/// fonts) is readable
fn own_home(app: &str, share: bool) -> Vec<String> {
    let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else { return Vec::new() };
    let name: String = app.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect();
    let own = if crate::art::installed(app) { crate::art::data(app) } else { home.join(".local/share/noxen-apps").join(name) };
    if std::fs::create_dir_all(&own).is_err() {
        return Vec::new();
    }
    let p = |x: &std::path::Path| x.to_string_lossy().to_string();
    let mut a = Vec::new();
    // ~/Storage is on another partition, outside the home that is replaced
    // below: closed too, the other apps' files are in there
    if let Ok(big) = std::fs::canonicalize(home.join("Storage")) {
        if !big.starts_with(&home) {
            a.extend(["--tmpfs".to_string(), p(&big)]);
        }
    }
    a.extend(["--bind".to_string(), p(&own), p(&home)]);
    for d in ["Documents", "Downloads", "Pictures", "Music", "Videos", "Movies"] {
        if share && home.join(d).is_dir() {
            a.extend(["--bind".to_string(), p(&home.join(d)), p(&home.join(d))]);
        }
    }
    for d in [".config/gtk-3.0", ".config/gtk-4.0", ".config/fontconfig", ".local/share/fonts", ".icons", ".themes"] {
        if home.join(d).exists() {
            a.extend(["--ro-bind".to_string(), p(&home.join(d)), p(&home.join(d))]);
        }
    }
    a
}

/// bubblewrap arguments that put /dev/null in the place of the camera
/// (video and media devices) or of the sound card's recording devices, for
/// an app that was not given them. Only the devices themselves: where a
/// sound server records for the apps (PipeWire, PulseAudio) the microphone
/// is not closed by this
fn denied_devices(cam: bool, mic: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut deny = |p: std::path::PathBuf| {
        out.extend(["--dev-bind".to_string(), "/dev/null".to_string(), p.to_string_lossy().to_string()]);
    };
    if cam {
        for e in std::fs::read_dir("/dev").into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("video") || n.starts_with("media") || n.starts_with("v4l-subdev") {
                deny(e.path());
            }
        }
    }
    if mic {
        for e in std::fs::read_dir("/dev/snd").into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("pcm") && n.ends_with('c') {
                deny(e.path());
            }
        }
    }
    out
}

/// What an Android app sees besides its own home: its APK (read only) and,
/// when allowed, the user's folders where Android keeps them
fn art_box(app: &str) -> Vec<String> {
    let p = |x: &std::path::Path| x.to_string_lossy().to_string();
    let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else { return Vec::new() };
    let mut a = vec!["--ro-bind".to_string(), p(&crate::art::dir(app)), p(&home.join(".android-app"))];
    a.extend(crate::art::common_binds(app));
    if crate::perms::allowed(app, "files") {
        // inside the box the app's own folder is the home
        let sd = home.join(".local/share/android_translation_layer/app.apk_");
        for (ours, theirs) in crate::art::SHARED {
            if home.join(ours).is_dir() {
                a.extend(["--bind".to_string(), p(&home.join(ours)), p(&sd.join(theirs))]);
            }
        }
    }
    a
}

/// The APK, the size of the window and what the translation layer reads
/// from the environment
fn art_args(c: &mut std::process::Command, app: &str, boxed: bool) {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    // the translation layer makes only the last folder of this path
    let _ = std::fs::create_dir_all(crate::art::data_base(app));
    let (apk, data) = if boxed { (home.join(".android-app"), home.join(".local/share/android_translation_layer")) } else { (crate::art::dir(app), crate::art::data_base(app)) };
    for f in crate::art::files(app) {
        c.arg(apk.join(f));
    }
    if crate::art::way(app).contains("careful") {
        c.env("ATL_CAREFUL", "1");
    }
    // the shell compiles, in the background and with an end: one that an app starts itself goes on
    // after the app is gone, for a quarter of an hour with a large one
    if boxed {
        c.env("ATL_NO_COMPILE", "1");
    }
    if let Some(ui) = crate::controller::ui_handle() {
        let s = ui.window().size().to_logical(ui.window().scale_factor());
        c.arg("-w").arg((s.width as i32).to_string()).arg("-h").arg((s.height as i32).to_string());
    }
    c.env("ANDROID_APP_DATA_DIR", data).env("ATL_DISABLE_WINDOW_DECORATIONS", "1").env("ATL_UGLY_ENABLE_WEBVIEW", "1");
    // a large app: what it uses at its start is written down for the compiler
    if crate::art::large(app) {
        c.env("NOXEN_RECORD", "1");
    }
    // what the app hears when it asks whether it may
    c.env("NOXEN_MAY", ["files", "mic"].into_iter().filter(|w| crate::perms::allowed(app, w)).collect::<Vec<_>>().join(","));
    if crate::perms::allowed(app, "mic") {
        c.env("ATL_UGLY_ENABLE_MICROPHONE", "1");
    }
}

/// An Android app draws one of its widgets into a picture and ends, 25 s at
/// most. In its own box, as when it is opened, with a window nobody sees
pub fn android_widget(pkg: &str, class: &str, id: i32, size: (i32, i32), press: Option<(f32, f32)>) -> bool {
    let running = app_pids().iter().any(|(a, _)| a == pkg);
    // two of one app share its files (see open): its own turn comes later
    if running || !crate::art::ready() || !crate::art::installed(pkg) || mem_available_mb() < 350 {
        return false;
    }
    let Some(socket) = SOCKET_NAME.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return false };
    // never without the box
    let Some(mut b) = sandbox_args("") else { return false };
    b.extend(own_home(pkg, false));
    b.extend(denied_devices(true, true));
    if !crate::perms::allowed(pkg, "net") {
        b.push("--unshare-net".into());
    }
    b.extend(art_box(pkg));
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    let out = home.join(".noxen-widgets").join(id.to_string());
    let done = crate::art::data(pkg).join(".noxen-widgets").join(format!("{id}.done"));
    let _ = std::fs::remove_file(&done);
    let mut c = app_command("bwrap");
    c.args(&b).arg("--").arg(crate::art::RUNNER).args(crate::art::files(pkg).into_iter().map(|f| home.join(".android-app").join(f)));
    c.args(["-l", "android.appwidget.NoxenWidgetActivity", "-w"]).arg(size.0.to_string()).arg("-h").arg(size.1.to_string());
    let at = press.map(|(x, y)| format!("{x:.4} {y:.4}")).unwrap_or_default();
    c.env("NOXEN_WIDGET", class)
        .env("NOXEN_WIDGET_OUT", out)
        .env("NOXEN_WIDGET_ID", id.to_string())
        .env("NOXEN_WIDGET_SIZE", format!("{} {}", size.0, size.1))
        .env("NOXEN_WIDGET_PRESS", at)
        .env("ANDROID_APP_DATA_DIR", home.join(".local/share/android_translation_layer"))
        .env("ATL_DISABLE_WINDOW_DECORATIONS", "1")
        .env("WAYLAND_DISPLAY", socket)
        .env("XDG_RUNTIME_DIR", std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/run/user/0".into()))
        .env("GDK_BACKEND", "wayland")
        .env("GTK_A11Y", "none")
        .env("NO_AT_BRIDGE", "1")
        // drawn by the processor: one still picture, and the GPU stays free
        .env("GSK_RENDERER", "cairo")
        .env("GDK_DISABLE", "gl,vulkan")
        .env_remove("DISPLAY")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null());
    match std::fs::File::create(app_log(&format!("widget-{id}"))) {
        Ok(f) => { c.stderr(f); }
        Err(_) => { c.stderr(std::process::Stdio::null()); }
    }
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    let Ok(mut child) = c.spawn() else { return false };
    usual_place(child.id());
    let t = std::time::Instant::now();
    // its own app opened meanwhile, or no answer: it ends
    while t.elapsed() < std::time::Duration::from_secs(25) {
        if matches!(child.try_wait(), Ok(Some(_))) || app_pids().iter().any(|(a, _)| a == pkg) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
    let _ = child.wait();
    done.exists()
}

/// What was copied in the shell, for Paste in every app (None: forgotten)
pub fn clip(t: Option<&str>) {
    send(ToWl::Clip(t.map(String::from)));
}

/// The name of our Wayland socket, for other threads
static SOCKET_NAME: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn spawn_app(app: &str, prog: &str, args: &[String], socket: &str) {
    let art = prog == crate::art::RUNNER;
    // Windows programs have a box of their own (noxen-helper winbox)
    let boxed = if art || (app.starts_with("linux.") && !crate::windows::mine(app)) {
        for (k, what) in [("cam", "Camera"), ("mic", "Microphone")] {
            if crate::perms::allowed(app, k) {
                crate::flow::used(what, app);
            }
        }
        // camera and microphone only for the apps allowed in their Store page
        sandbox_args("").map(|mut a| {
            a.extend(own_home(app, !art || crate::perms::allowed(app, "files")));
            a.extend(denied_devices(!crate::perms::allowed(app, "cam"), !crate::perms::allowed(app, "mic")));
            if !crate::perms::allowed(app, "net") {
                a.push("--unshare-net".into());
            }
            if art {
                a.extend(art_box(app));
            }
            a
        })
    } else if app == "browser" {
        sandbox_args("noxen-web").map(|mut a| {
            if !crate::perms::allowed("browser", "net") {
                a.push("--unshare-net".into());
            }
            a
        })
    } else {
        None
    };
    let linked = boxed.as_ref().filter(|_| !(art && crate::art::way(app).contains("alone"))).and_then(|_| crate::zygote::Of::program(prog)).and_then(crate::zygote::offer);
    let mut c = match &boxed {
        Some(b) => {
            let mut c = app_command("bwrap");
            c.args(b).arg("--");
            // Android's way: from the process with the libraries linked
            if let Some(fd) = &linked {
                let n = std::os::fd::AsRawFd::as_raw_fd(fd);
                c.arg(crate::zygote::launcher()).arg(n.to_string());
                crate::zygote::keep_open(n);
            }
            c.arg(prog);
            c
        }
        None => app_command(prog),
    };
    c.args(args);
    if art {
        art_args(&mut c, app, boxed.is_some());
        if linked.is_none() {
            crate::zygote::repair(&mut c);
        }
    }
    c.env("WAYLAND_DISPLAY", &socket)
        .env("XDG_SESSION_TYPE", "wayland")
        .env("GDK_BACKEND", "wayland")
        .env("MOZ_ENABLE_WAYLAND", "1")
        .env("XDG_RUNTIME_DIR", std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/run/user/0".into()))
        // No LIBGL_ALWAYS_SOFTWARE / MOZ_WEBRENDER: with them Firefox
        // 153 segfaults at start on the phone (tested 01/12); without
        // them it runs and draws into shm buffers
        .env_remove("DISPLAY")
        // GTK apps (Linux apps): GL drawing when the shell takes GPU buffers
        // (below), the shell keyboard as input method, no accessibility bus,
        // phone look
        .env("GTK_IM_MODULE", "wayland")
        .env("GTK_A11Y", "none")
        .env("NO_AT_BRIDGE", "1")
        .env("ADW_DISABLE_PORTAL", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null());
    // NOXEN Web picks its renderer itself (CPU by default, the GPU when its
    // "Faster scrolling (GPU)" option is on and the shell imports GPU
    // buffers): forcing cairo here made that option do nothing but a slow
    // read-back of every page tile
    if app == "browser" {
        c.env("NOXEN_WL_GPU", if GPU_IMPORT.load(Ordering::Relaxed) { "1" } else { "0" });
        // a tablet: the pages sites make for computers (the shell draws tabs on top)
        c.env("NOXEN_WEB_DESK", if crate::system::TABLET.load(Ordering::Relaxed) { "1" } else { "0" });
        if BROWSER_STANDBY.swap(false, Ordering::Relaxed) {
            c.env("NOXEN_WEB_STANDBY", "1");
        }
    } else if GPU_IMPORT.load(Ordering::Relaxed) {
        // Linux apps (GTK 4) draw with GL like the browser does: scrolling,
        // menus and animations on the GPU instead of the 1.2 GHz CPU, the
        // buffers handed over without a copy. No Vulkan
        c.env("GDK_DISABLE", "vulkan").env("GSK_RENDERER", "gl").env("NOXEN_WL_GPU", "1");
    } else if art {
        // games draw with GL themselves: it stays there
        c.env("GSK_RENDERER", "cairo").env("GDK_DISABLE", "vulkan");
    } else {
        c.env("GSK_RENDERER", "cairo").env("GDK_DISABLE", "gl,vulkan");
    }
    crate::zygote::app_driver(&mut c);
    // A NOXEN app of its own draws through the compositor: the shell's own
    // screen settings (SLINT_BACKEND=linuxkms...) made it quit at once, which
    // is why the Calculator package never opened on the phone
    if packaged(app) {
        c.env_remove("SLINT_BACKEND").env_remove("SLINT_SCALE_FACTOR").env_remove("SLINT_KMS_ROTATION").env_remove("NOXEN_RENDERER");
    }
    // open and save with the NOXEN OS picker (system/portal), not GTK's own
    // desktop dialog; only when the portal is there, else GTK's dialog stays
    if app != "browser" && std::path::Path::new("/usr/share/xdg-desktop-portal/portals/noxen.portal").exists() && std::path::Path::new("/usr/libexec/xdg-desktop-portal").exists() {
        c.env("GDK_DEBUG", "portals").env("XDG_CURRENT_DESKTOP", "noxen");
    }
    if art {
        crate::anotes::watch(app);
    }
    // stderr in /run, to see why an app closed
    match std::fs::File::create(app_log(app)) {
        Ok(f) => { c.stderr(f); }
        Err(_) => { c.stderr(std::process::Stdio::null()); }
    }
    // own process group, so a low-memory close takes every process
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    match c.spawn() {
        Ok(mut child) => {
            usual_place(child.id());
            if crate::controller::shared().and_then(|st| st.try_borrow().ok().map(|s| s.store.data.prefs.get(&format!("cpu_{app}")).is_some_and(|v| v == "1"))).unwrap_or(false) {
                half_the_cores(child.id());
            }
            PIDS.lock().unwrap_or_else(|e| e.into_inner()).push((app.to_string(), child.id()));
            set_starting(app, true);
            crate::warm::starting(app);
            // An app that dies at start must not leave "Opening…" on
            // screen: back to the home, after a few seconds
            let app_s = app.to_string();
            if art {
                watch_start(app, child.id());
            }
            std::thread::spawn(move || {
                let t = std::time::Instant::now();
                let pid = child.id();
                let end = child.wait();
                // why it ended: 143 and 15 are our own request to close
                if crate::windows::mine(&app_s) {
                    crate::windows::ended();
                }
                eprintln!("wayland: {app_s} ended after {} s, {}", t.elapsed().as_secs(), match &end { Ok(s) => s.to_string(), Err(e) => e.to_string() });
                // it can no longer take back its wish to keep the screen on
                if app_s == "browser" {
                    if let Some(d) = std::env::var_os("XDG_RUNTIME_DIR") {
                        let _ = std::fs::remove_file(std::path::Path::new(&d).join("noxen-inhibit"));
                    }
                }
                let quick = match end {
                    // (a browser that finds another one running hands over
                    // to it and ends well: its window is on its way)
                    Ok(s) => t.elapsed() < std::time::Duration::from_secs(if art { 90 } else { 30 }) && !(app_s == "browser" && s.success()),
                    Err(_) => false,
                };
                // its number may soon belong to another program
                PIDS.lock().unwrap_or_else(|e| e.into_inner()).retain(|(_, p)| *p != pid);
                if quick {
                    eprintln!("wayland: {app_s} closed at start");
                    let _ = slint::invoke_from_event_loop(move || {
                        let Some(ui) = crate::controller::ui_handle() else { return };
                        if app_pids().iter().any(|(a, _)| *a == app_s) {
                            return;
                        }
                        let g = ui.global::<Shell>();
                        let no_window = WL.with(|w| !w.borrow().windows.contains_key(&app_s));
                        if no_window && packaged(&app_s) {
                            // a NOXEN app of its own that did not open: say
                            // why (the last line it wrote) and use the copy
                            // inside the shell from now on
                            let why = std::fs::read_to_string(app_log(&app_s)).ok().and_then(|t| t.lines().rev().find(|l| !l.trim().is_empty()).map(|l| l.chars().take(110).collect::<String>())).unwrap_or_default();
                            eprintln!("wayland: packaged {app_s} failed: {why}");
                            if let Ok(mut f) = FAILED.lock() {
                                f.push(app_s.clone());
                            }
                            if g.get_app_open() && g.get_app_id().as_str() == app_s {
                                g.set_wl_app(false);
                                crate::controller::toast(&ui, &format!("Opened the built-in copy. {why}"));
                            }
                            return;
                        }
                        if no_window && g.get_app_open() && g.get_app_id().as_str() == app_s {
                            if crate::windows::mine(&app_s) {
                                WAITING.set(None);
                                crate::controller::toast(&ui, "The program didn't start");
                            }
                            if crate::art::installed(&app_s) {
                                WAITING.set(None);
                                // once more by itself: a start that broke
                                // (1 of 11 for Telegram) worked the next time
                                if once_more(&app_s, std::time::Instant::now()) {
                                    let log = app_log(&app_s);
                                    let _ = std::fs::copy(&log, format!("{log}.first"));
                                    eprintln!("wayland: {app_s} is started once more");
                                    open(&ui, &app_s, true);
                                    return;
                                }
                                crate::controller::toast(&ui, "This app does not run here yet");
                            }
                            g.invoke_close_app();
                        }
                    });
                }
            });
        }
        Err(e) => {
            eprintln!("wayland: {prog}: {e}");
        }
    }
}

/// An app that broke down at its start gets one second try in two minutes
fn once_more(app: &str, now: std::time::Instant) -> bool {
    static TRIED: std::sync::Mutex<Vec<(String, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());
    let mut t = TRIED.lock().unwrap_or_else(|e| e.into_inner());
    t.retain(|(_, at)| now.duration_since(*at).as_secs() < 120);
    if t.iter().any(|(a, _)| a == app) {
        return false;
    }
    t.push((app.to_string(), now));
    true
}

/// What ART writes when an app broke down
fn broke_down(log: &str) -> bool {
    log.contains("Runtime aborting") || log.contains("\nFatal signal ")
}

/// An Android app that breaks down at its start does not always end: ART
/// stood still inside its own report, and "The first time takes a little
/// longer" stayed on the screen for good (LocalSend, 26/12). Its log is read
/// for a minute; broken, it is ended, and what follows is said as for any
/// app that closed at start
fn watch_start(app: &str, pid: u32) {
    let app = app.to_string();
    std::thread::spawn(move || {
        for _ in 0..80 {
            std::thread::sleep(std::time::Duration::from_millis(750));
            if !app_pids().iter().any(|(a, p)| *a == app && *p == pid) {
                return;
            }
            // the report is at the end of it
            use std::io::{Read, Seek, SeekFrom};
            let Ok(mut f) = std::fs::File::open(app_log(&app)) else { return };
            let n = f.metadata().map(|m| m.len()).unwrap_or(0);
            let mut b = Vec::new();
            if f.seek(SeekFrom::Start(n.saturating_sub(256 << 10))).is_err() || f.take(256 << 10).read_to_end(&mut b).is_err() {
                return;
            }
            if broke_down(&String::from_utf8_lossy(&b)) {
                eprintln!("wayland: {app} broke down, ended");
                // at once: it answers no polite request any more. Its whole
                // group, which is its own since the start
                unsafe { libc::kill(-(pid as i32), libc::SIGKILL) };
                return;
            }
        }
    });
}

/// When each app was started, until its window is up
static STARTING: std::sync::Mutex<Vec<(String, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());

/// Its process runs and its window is still to come
fn starting(app: &str) -> bool {
    let recent = STARTING.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(a, t)| a == app && t.elapsed().as_secs() < 60);
    recent && app_pids().iter().any(|(a, _)| a == app)
}

/// Any app that is on its way to the screen
pub fn any_starting() -> bool {
    STARTING.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(_, t)| t.elapsed().as_secs() < 15)
}

/// Its first window came: how long that took, and what it read
fn window_up(app: &str) {
    tryon::up(app);
    let from = STARTING.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(a, _)| a == app).map(|(_, t)| *t);
    set_starting(app, false);
    let pid = PIDS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(a, _)| a == app).map(|(_, p)| *p);
    if let (Some(t), Some(pid)) = (from, pid) {
        crate::warm::up(app, pid, t.elapsed().as_millis().min(60_000) as u32);
    }
}

fn set_starting(app: &str, on: bool) {
    let mut s = STARTING.lock().unwrap_or_else(|e| e.into_inner());
    s.retain(|(a, _)| a != app);
    if on {
        s.push((app.to_string(), std::time::Instant::now()));
    }
}

/// Close an outside app for real (from the recent apps): its processes are
/// ended and its memory given back at once
static BG_GEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// An outside app in the background is paused (no CPU at all, no battery);
/// it goes on exactly where it was when shown again
fn pause_app(app: &str, stop: bool) {
    let pids: Vec<u32> = PIDS.lock().map(|p| p.iter().filter(|(a, _)| a == app).map(|(_, pid)| *pid).collect()).unwrap_or_default();
    for pid in pids {
        // the whole group: the browser's web and network processes too. Asked
        // of the kernel itself: a "kill" program each time was a copy of the
        // whole interface first, just when an app was wanted back
        crate::rest::paused(pid, stop);
    }
}

/// The apps with a process of their own and their process group
pub fn app_pids() -> Vec<(String, u32)> {
    PIDS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The Android apps that are open: their process groups
pub fn android_pids() -> Vec<u32> {
    app_pids().into_iter().filter(|(a, _)| crate::art::installed(a)).map(|(_, p)| p).collect()
}

/// An Android app the user opened stays in the background, paused, until
/// memory is short, as on any Android device
pub fn stays_ready(app: &str) -> bool {
    ANDROID_IDLE_MIN.load(Ordering::Relaxed) == 0 && crate::art::installed(app)
}

/// How many Android and web apps stay besides the one on screen. Paused and
/// packed they cost a third of their memory and come back with a thaw
/// (rest.rs): five with room in the compressed swap, else three
fn cached_apps(swap_free_mb: u64) -> usize {
    if swap_free_mb > 1500 { 5 } else { 3 }
}

fn web_app(app: &str) -> bool {
    app.starts_with("linux.d.app.noxen.")
}

fn swap_free_mb() -> u64 {
    std::fs::read_to_string("/proc/meminfo").ok().and_then(|m| m.lines().find(|l| l.starts_with("SwapFree:"))?.split_whitespace().nth(1)?.parse::<u64>().ok()).unwrap_or(0) / 1024
}

/// More than that in the background: the one started first closes
fn trim_cached() {
    let on = crate::wm::open_apps();
    let shown = WL.with(|w| {
        let w = w.borrow();
        w.shown.and_then(|id| w.windows.iter().find(|(_, v)| **v == id).map(|(k, _)| k.clone()))
    });
    let kept = crate::controller::standby_kept();
    let back: Vec<String> = app_pids().into_iter().map(|(a, _)| a).filter(|a| (stays_ready(a) || web_app(a)) && Some(a) != shown.as_ref() && !on.contains(a) && !kept.contains(a)).collect();
    for a in back.iter().take(back.len().saturating_sub(cached_apps(swap_free_mb()))) {
        kill_app(a);
        crate::ctl_mem::mark_killed(a);
    }
}

pub fn kill_app(app: &str) {
    pause_app(app, false);
    let mut pids = PIDS.lock().unwrap_or_else(|e| e.into_inner());
    pids.retain(|(a, pid)| {
        if a == app {
            let _ = std::process::Command::new("kill").args(["-TERM", &format!("-{pid}"), &pid.to_string()]).status();
            false
        } else {
            true
        }
    });
    WL.with(|w| {
        w.borrow_mut().windows.remove(app);
    });
}

pub fn android_pending() -> bool {
    // a launch that never ends keeps nothing awake
    WAITING.with_pending(|p| p.is_some()) && WAITING_SINCE.lock().map(|t| t.map(|t| t.elapsed().as_secs() < 90).unwrap_or(false)).unwrap_or(false)
}

static WAITING_SINCE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// The app window closed or went to the background
pub fn hide(ui: &AppWindow) {
    let g = ui.global::<Shell>();
    if !g.get_wl_app() {
        return;
    }
    // the app that goes to the background
    let gone: Option<String> = WL.with(|w| {
        let w = w.borrow();
        let id = w.shown?;
        w.windows.iter().find(|(_, v)| **v == id).map(|(k, _)| k.clone())
    });
    WL.with(|w| w.borrow_mut().android_shown = false);
    // an app kept awake in Settings > Battery (music, a download) goes on
    // playing in the background
    let gone = gone.filter(|a| !crate::controller::standby_kept().contains(a));
    if let Some(app) = gone.filter(|a| {
        // paused, not closed
        let stays = stays_ready(a);
        if stays {
            pause_app(a, true);
            trim_cached();
        }
        !stays
    }) {
        pause_app(&app, true);
        if web_app(&app) {
            trim_cached();
        }
        // three minutes in the background (Android apps: as chosen in
        // Settings): closed, its memory back
        // the browser with 1.7 GB or more: half an hour. Paused it takes no
        // processor and moves to the compressed swap; closed, WhatsApp and
        // Facebook start from nothing after every look at another app.
        // Short of memory it closes at once (trim_background_apps)
        let secs = if crate::art::installed(&app) {
            ANDROID_IDLE_MIN.load(Ordering::Relaxed).max(1) * 60
        } else if web_app(&app) && roomy() && swap_free_mb() > 1500 {
            // no more than five of them (trim_cached)
            3 * 3600
        } else if (app == "browser" || web_app(&app)) && roomy() {
            1800
        } else {
            180
        };
        let gen = BG_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(secs));
            let _ = slint::invoke_from_event_loop(move || {
                let shown_now = WL.with(|w| {
                    let w = w.borrow();
                    w.shown.is_some() && w.windows.get(&app).copied() == w.shown
                });
                if !shown_now && BG_GEN.load(std::sync::atomic::Ordering::Relaxed) == gen {
                    eprintln!("wayland: {app} closed after {secs} s in the background");
                    pause_app(&app, false);
                    kill_app(&app);
                    crate::ctl_mem::mark_killed(&app);
                }
            });
        });
    }
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(2));
        trim_background_apps();
    });
    WL.with(|w| w.borrow_mut().shown = None);
    send(ToWl::Show(None));
    g.set_wl_kb(false);
    g.set_wl_has_frame(false);
    g.set_wl_last(Image::default());
    g.set_wl_frame(Image::default());
    for t in gpu::clear() {
        send(ToWl::Release(t));
    }
    g.set_wl_layers(slint::ModelRc::default());
    g.set_wl_scene(false);
    SCENE.with(|sc| drop_scene(&mut sc.borrow_mut()));
    // a frame given but never drawn must not hold the app back
    if PRESENT_PENDING.with(|p| p.replace(false)) {
        presented();
    }
}

/// Every texture of a scene given back
fn drop_scene(sc: &mut Scene) {
    let mut all: Vec<_> = sc.cur.drain().map(|(_, v)| v.1).collect();
    all.extend(sc.retire.drain(..));
    all.extend(sc.old.drain(..));
    for t in all.into_iter().flatten() {
        send(ToWl::Release(gpu::drop_tex(t)));
    }
    for (_, t) in sc.shm.drain() {
        gpu::free_shm(t);
    }
    sc.shown.clear();
}

// ---- NOXEN: outside apps in Split View, Slide Over and desktop windows ----

/// Open `app` as an extra window: its window id if it is already running
/// (it comes out of the background), None while it starts (wm hears of it
/// through wl_opened). False: no such outside app
pub fn open_extra(app: &str, android: bool) -> Option<Option<u32>> {
    let linux = if app.starts_with("linux.") { crate::linux_apps::command(app) } else { None };
    let prog = if android { (crate::art::ready() && crate::art::installed(app)).then_some(crate::art::RUNNER) } else if linux.is_some() { Some("") } else { program(app) };
    let prog = prog?;
    let (win, socket) = WL.with(|w| {
        let w = w.borrow();
        (w.windows.get(app).copied(), w.handle.as_ref().map(|h| h.socket.clone()))
    });
    let socket = socket?;
    zero::opened(app);
    pause_app(app, false);
    if let Some(id) = win {
        // the main window of the shell does not lose it twice
        let main = WL.with(|w| w.borrow().shown == Some(id));
        if main {
            return None;
        }
        return Some(Some(id));
    }
    WL.with(|w| {
        let mut w = w.borrow_mut();
        if !w.pending_extra.iter().any(|p| p == app) {
            w.pending_extra.push(app.to_string());
        }
    });
    if starting(app) {
        return Some(None);
    }
    match &linux {
        Some(argv) => spawn_app(app, &argv[0], &argv[1..], &socket),
        None => spawn_app(app, prog, &[], &socket),
    }
    Some(None)
}

/// NOXEN: a window is expected for `app` (a Windows program started by the
/// helper); it goes to the window manager when it comes
pub fn expect_extra(app: &str) {
    WL.with(|w| {
        let mut w = w.borrow_mut();
        if !w.pending_extra.iter().any(|p| p == app) {
            w.pending_extra.push(app.to_string());
        }
    });
}

/// The shell's Wayland socket and runtime folder
pub fn socket() -> Option<(String, String)> {
    let s = WL.with(|w| w.borrow().handle.as_ref().map(|h| h.socket.clone()))?;
    let rt = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/run/user/0".into());
    Some((s, rt))
}

/// The extra windows on screen now
pub fn set_extras(ids: Vec<u32>) {
    // scenes of windows no longer shown: their textures go
    SCENES.with(|s| {
        let mut s = s.borrow_mut();
        let gone: Vec<u32> = s.keys().copied().filter(|k| !ids.contains(k)).collect();
        for k in gone {
            if let Some(mut sc) = s.remove(&k) {
                drop_scene(&mut sc);
            }
        }
    });
    send(ToWl::Extra(ids));
}

/// An extra window's size in points
pub fn size_of(id: u32, w: f32, h: f32) {
    send(ToWl::SizeOf { id, w: w.round() as i32, h: h.round() as i32 });
}

/// A finger or the mouse on an extra window (its own points)
pub fn touch_extra(id: u32, kind: u8, slot: i32, x: f32, y: f32) {
    send(ToWl::Touch { id, kind, slot, x: x as f64, y: y as f64, t: crate::wl::now_ms() });
}

/// A finger that is not on the glass (a controller's button), in percent of
/// the app on screen
pub fn touch_shown(ui: &AppWindow, kind: u8, slot: i32, x: f32, y: f32) {
    if !(ui.global::<Shell>().get_app_open() && ui.global::<Shell>().get_wl_app()) {
        return;
    }
    let (w, h) = LAST_SIZE.with(|s| s.get());
    let (x, y) = ((x / 100.0).clamp(0.0, 1.0) * w as f32, (y / 100.0).clamp(0.0, 1.0) * h as f32);
    send_shown(|id| ToWl::Touch { id, kind, slot, x: x as f64, y: y as f64, t: crate::wl::now_ms() });
}

/// Keys go to this window
pub fn focus_window(id: u32) {
    send(ToWl::Focus(id));
}

/// Ask an app's window to close
pub fn close_window(id: u32) {
    send(ToWl::Close { id });
}

/// The window id of an app, if it runs
pub fn window_of(app: &str) -> Option<u32> {
    WL.with(|w| w.borrow().windows.get(app).copied())
}

/// A key from a hardware keyboard for the window that has the keys (Linux
/// key code); text for printable keys
pub fn hw_key(code: Option<u32>, mods: Vec<u32>, text: &str) {
    match code {
        Some(c) if mods.is_empty() => send(ToWl::Key(c)),
        Some(c) => send(ToWl::Chord(mods, c)),
        None if !text.is_empty() => send(ToWl::Text(text.to_string())),
        None => {}
    }
}

/// Edit bar for the outside app: Ctrl+A, X, C, V; true if taken
pub fn edit(ui: &AppWindow, k: &str) -> bool {
    let g = ui.global::<Shell>();
    if !(g.get_wl_app() && g.get_app_open() && g.get_wl_kb()) {
        return false;
    }
    let code = match k {
        "a" => 30,
        "x" => 45,
        "c" => 46,
        "v" => 47,
        "z" => 44,
        // the word before the cursor
        "back" => 14,
        _ => return false,
    };
    send(ToWl::Chord(vec![29], code));
    true
}

thread_local! {
    static FIELD: RefCell<Option<crate::predict::Field>> = const { RefCell::new(None) };
}

/// The field of the outside app that has the keys; None when the shell has them
pub fn field(ui: &AppWindow) -> Option<crate::predict::Field> {
    let g = ui.global::<Shell>();
    if !(g.get_wl_app() && g.get_app_open() && g.get_wl_kb()) {
        return None;
    }
    let mut f = FIELD.with(|f| f.borrow().clone()).unwrap_or_default();
    // an Android app may not say that a field is a password
    f.sure &= !crate::art::installed(&g.get_app_id());
    Some(f)
}

/// Keyboard keys for the outside app; true if taken
pub fn key(ui: &AppWindow, t: &str) -> bool {
    let g = ui.global::<Shell>();
    if !(g.get_wl_app() && g.get_app_open() && g.get_wl_kb()) {
        return false;
    }
    use slint::platform::Key;
    let code = |k: Key| -> String { slint::SharedString::from(k).to_string() };
    let m = if t == code(Key::Backspace) {
        ToWl::Key(14)
    } else if t == "\n" || t == "\r" || t == code(Key::Return) {
        ToWl::Key(28)
    } else if t == code(Key::LeftArrow) {
        ToWl::Key(105)
    } else if t == code(Key::RightArrow) {
        ToWl::Key(106)
    } else if t == code(Key::UpArrow) {
        ToWl::Key(103)
    } else if t == code(Key::DownArrow) {
        ToWl::Key(108)
    } else {
        ToWl::Text(t.to_string())
    };
    send(m);
    true
}


/// App buffers as GL textures in the shell's own context (zero copy):
/// EGL_EXT_image_dma_buf_import + GL_OES_EGL_image
mod gpu {
    use std::cell::RefCell;
    use std::num::NonZeroU32;
    use std::os::fd::{AsRawFd, OwnedFd};

    pub struct Tex {
        pub tex: NonZeroU32,
        image: usize,
        token: u64,
    }

    struct Fns {
        dpy: unsafe extern "C" fn() -> usize,
        ctx: unsafe extern "C" fn() -> usize,
        create: unsafe extern "C" fn(usize, usize, u32, usize, *const i32) -> usize,
        destroy: unsafe extern "C" fn(usize, usize) -> u32,
        target: unsafe extern "C" fn(u32, usize),
        gen: unsafe extern "C" fn(i32, *mut u32),
        del: unsafe extern "C" fn(i32, *const u32),
        bind: unsafe extern "C" fn(u32, u32),
        param: unsafe extern "C" fn(u32, u32, i32),
        get: unsafe extern "C" fn(u32, *mut i32),
        active: unsafe extern "C" fn(u32),
        tex_image: unsafe extern "C" fn(u32, i32, i32, i32, i32, i32, u32, u32, *const std::ffi::c_void),
        tex_sub_image: unsafe extern "C" fn(u32, i32, i32, i32, i32, i32, u32, u32, *const std::ffi::c_void),
        pixel_store: unsafe extern "C" fn(u32, i32),
        get_string: unsafe extern "C" fn(u32) -> *const std::ffi::c_char,
        bind_buffer: unsafe extern "C" fn(u32, u32),
        get_error: unsafe extern "C" fn() -> u32,
    }

    fn sym(lib: &std::ffi::CStr, name: &std::ffi::CStr) -> usize {
        unsafe {
            let h = libc::dlopen(lib.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
            if h.is_null() {
                return 0;
            }
            libc::dlsym(h, name.as_ptr()) as usize
        }
    }

    fn fns() -> Option<&'static Fns> {
        use std::sync::OnceLock;
        static F: OnceLock<Option<Fns>> = OnceLock::new();
        F.get_or_init(|| {
            let egl = c"libEGL.so.1";
            let gles = c"libGLESv2.so.2";
            let gpa = sym(egl, c"eglGetProcAddress");
            if gpa == 0 {
                return None;
            }
            let gpa: unsafe extern "C" fn(*const std::ffi::c_char) -> usize = unsafe { std::mem::transmute(gpa) };
            let ext = |n: &std::ffi::CStr| unsafe { gpa(n.as_ptr()) };
            let gl = |n: &std::ffi::CStr| {
                let p = sym(gles, n);
                if p != 0 { p } else { ext(n) }
            };
            let v = [
                sym(egl, c"eglGetCurrentDisplay"),
                sym(egl, c"eglGetCurrentContext"),
                ext(c"eglCreateImageKHR"),
                ext(c"eglDestroyImageKHR"),
                ext(c"glEGLImageTargetTexture2DOES"),
                gl(c"glGenTextures"),
                gl(c"glDeleteTextures"),
                gl(c"glBindTexture"),
                gl(c"glTexParameteri"),
                gl(c"glGetIntegerv"),
                gl(c"glActiveTexture"),
                gl(c"glTexImage2D"),
                gl(c"glTexSubImage2D"),
                gl(c"glPixelStorei"),
                gl(c"glGetString"),
                gl(c"glBindBuffer"),
                gl(c"glGetError"),
            ];
            if v.iter().any(|p| *p == 0) {
                return None;
            }
            unsafe {
                Some(Fns {
                    dpy: std::mem::transmute(v[0]),
                    ctx: std::mem::transmute(v[1]),
                    create: std::mem::transmute(v[2]),
                    destroy: std::mem::transmute(v[3]),
                    target: std::mem::transmute(v[4]),
                    gen: std::mem::transmute(v[5]),
                    del: std::mem::transmute(v[6]),
                    bind: std::mem::transmute(v[7]),
                    param: std::mem::transmute(v[8]),
                    get: std::mem::transmute(v[9]),
                    active: std::mem::transmute(v[10]),
                    tex_image: std::mem::transmute(v[11]),
                    tex_sub_image: std::mem::transmute(v[12]),
                    pixel_store: std::mem::transmute(v[13]),
                    get_string: std::mem::transmute(v[14]),
                    bind_buffer: std::mem::transmute(v[15]),
                    get_error: std::mem::transmute(v[16]),
                })
            }
        })
        .as_ref()
    }

    pub fn available() -> bool {
        fns().is_some()
    }

    /// The layouts (fourcc, modifier) the driver samples from, tiled and
    /// compressed (AFBC on Mali), from EGL_EXT_image_dma_buf_import_modifiers.
    /// An app window in one of them takes less of the memory's time to draw
    /// and to show. Empty without the extension or with NOXEN_WL_LINEAR=1
    pub fn layouts() -> Vec<(u32, u64)> {
        type Query = unsafe extern "C" fn(usize, i32, i32, *mut u64, *mut u32, *mut i32) -> u32;
        let mut out = Vec::new();
        if std::env::var("NOXEN_WL_LINEAR").is_ok_and(|v| v == "1") {
            return out;
        }
        let Some(f) = fns() else { return out };
        let gpa = sym(c"libEGL.so.1", c"eglGetProcAddress");
        if gpa == 0 {
            return out;
        }
        unsafe {
            if (f.ctx)() == 0 {
                return out;
            }
            let gpa: unsafe extern "C" fn(*const std::ffi::c_char) -> usize = std::mem::transmute(gpa);
            let q = gpa(c"eglQueryDmaBufModifiersEXT".as_ptr());
            if q == 0 {
                return out;
            }
            let q: Query = std::mem::transmute(q);
            for code in [*b"AR24", *b"XR24", *b"AB24", *b"XB24"] {
                let code = u32::from_le_bytes(code);
                let (mut mods, mut ext, mut n) = ([0u64; 64], [0u32; 64], 0i32);
                if q((f.dpy)(), code as i32, 64, mods.as_mut_ptr(), ext.as_mut_ptr(), &mut n) == 0 {
                    continue;
                }
                for i in 0..(n.max(0) as usize).min(64) {
                    // external only: not for an ordinary texture
                    if ext[i] == 0 && mods[i] != 0x00ff_ffff_ffff_ffff {
                        out.push((code, mods[i]));
                    }
                }
            }
        }
        out
    }

    pub fn import(w: i32, h: i32, fourcc: u32, modifier: u64, fd: &OwnedFd, offset: u32, stride: u32) -> Option<Tex> {
        let f = fns()?;
        unsafe {
            // the shell's GL context stays current on the UI thread between frames
            if (f.ctx)() == 0 {
                return None;
            }
            let dpy = (f.dpy)();
            let mut attrs = vec![
                0x3057, w, // EGL_WIDTH
                0x3056, h, // EGL_HEIGHT
                0x3271, fourcc as i32, // EGL_LINUX_DRM_FOURCC_EXT
                0x3272, fd.as_raw_fd(), // PLANE0_FD
                0x3273, offset as i32, // PLANE0_OFFSET
                0x3274, stride as i32, // PLANE0_PITCH
            ];
            // DRM_FORMAT_MOD_INVALID: the driver's own layout, no modifier given
            if modifier != 0x00ff_ffff_ffff_ffff {
                attrs.extend_from_slice(&[0x3443, (modifier & 0xffff_ffff) as i32, 0x3444, (modifier >> 32) as i32]);
            }
            attrs.push(0x3038); // EGL_NONE
            let image = (f.create)(dpy, 0, 0x3270, 0, attrs.as_ptr()); // EGL_LINUX_DMA_BUF_EXT
            if image == 0 {
                return None;
            }
            // keep the renderer's GL state as it was (Skia caches bindings)
            let mut active = 0i32;
            let mut bound = 0i32;
            (f.get)(0x84E0, &mut active); // GL_ACTIVE_TEXTURE
            (f.active)(0x84C0); // GL_TEXTURE0
            (f.get)(0x8069, &mut bound); // GL_TEXTURE_BINDING_2D
            let mut tex = 0u32;
            (f.gen)(1, &mut tex);
            (f.bind)(0x0DE1, tex);
            (f.param)(0x0DE1, 0x2801, 0x2601); // MIN_FILTER LINEAR
            (f.param)(0x0DE1, 0x2800, 0x2601); // MAG_FILTER LINEAR
            (f.param)(0x0DE1, 0x2802, 0x812F); // WRAP_S CLAMP_TO_EDGE
            (f.param)(0x0DE1, 0x2803, 0x812F); // WRAP_T
            (f.target)(0x0DE1, image);
            (f.bind)(0x0DE1, bound as u32);
            (f.active)(active as u32);
            let Some(tex) = NonZeroU32::new(tex) else {
                (f.destroy)(dpy, image);
                return None;
            };
            Some(Tex { tex, image, token: 0 })
        }
    }

    /// A texture the shell owns for a shared memory surface: created once,
    /// then only the damaged rows are uploaded into it
    pub struct ShmTex {
        pub tex: NonZeroU32,
        pub w: i32,
        pub h: i32,
        /// stored as BGRA (GL_EXT_texture_format_BGRA8888): the app's
        /// ARGB8888 bytes go in as they are, no swizzle on any CPU
        bgra: bool,
    }

    /// GL_EXT_texture_format_BGRA8888 (Mesa has it on every GLES driver,
    /// freedreno included). Asked once, with the shell's context current
    fn has_bgra(f: &Fns) -> bool {
        use std::sync::OnceLock;
        static B: OnceLock<bool> = OnceLock::new();
        *B.get_or_init(|| unsafe {
            let p = (f.get_string)(0x1F03); // GL_EXTENSIONS
            !p.is_null() && std::ffi::CStr::from_ptr(p).to_string_lossy().split(' ').any(|e| e == "GL_EXT_texture_format_BGRA8888")
        })
    }

    /// Put a shared memory picture (w x h, rows of w*4 bytes, premultiplied,
    /// BGRA when `bgra`) into `tex`: whole when the texture is new or of
    /// another size or format, otherwise only the rows in `rows` (y0, y1).
    /// Whole rows go up as one block each, so no GL_UNPACK_ROW_LENGTH
    /// (GLES 2 has none). Returns None without a GL context: the caller
    /// shows the picture another way
    pub fn upload_shm(tex: Option<ShmTex>, w: i32, h: i32, bgra: bool, pixels: &[u8], rows: &[(i32, i32)]) -> Option<ShmTex> {
        let f = fns()?;
        if w <= 0 || h <= 0 || pixels.len() < (w * h * 4) as usize {
            return tex;
        }
        unsafe {
            if (f.ctx)() == 0 {
                return None;
            }
            let gl_bgra = bgra && has_bgra(f);
            // BGRA bytes with no BGRA textures: swapped here, rows only
            let swap = bgra && !gl_bgra;
            let fmt: u32 = if gl_bgra { 0x80E1 } else { 0x1908 }; // GL_BGRA_EXT : GL_RGBA
            // keep the renderer's GL state as it was (Skia caches bindings
            // and pixel store state)
            let (mut active, mut bound, mut align, mut row_len, mut pbo) = (0i32, 0i32, 4i32, 0i32, 0i32);
            (f.get)(0x84E0, &mut active); // GL_ACTIVE_TEXTURE
            (f.active)(0x84C0); // GL_TEXTURE0
            (f.get)(0x8069, &mut bound); // GL_TEXTURE_BINDING_2D
            (f.get)(0x0CF5, &mut align); // GL_UNPACK_ALIGNMENT
            // GLES 3 only: on GLES 2 these fail (GL_INVALID_ENUM, cleared
            // below) and the values stay 0, which is what we need anyway
            (f.get)(0x0CF2, &mut row_len); // GL_UNPACK_ROW_LENGTH
            (f.get)(0x88EF, &mut pbo); // GL_PIXEL_UNPACK_BUFFER_BINDING
            while (f.get_error)() != 0 {}
            if pbo != 0 {
                (f.bind_buffer)(0x88EC, 0); // GL_PIXEL_UNPACK_BUFFER
            }
            if row_len != 0 {
                (f.pixel_store)(0x0CF2, 0);
            }
            (f.pixel_store)(0x0CF5, 4);
            let reuse = tex.as_ref().filter(|t| t.w == w && t.h == h && t.bgra == gl_bgra).map(|t| t.tex);
            let fresh = reuse.is_none();
            let id = match reuse {
                Some(t) => t.get(),
                None => {
                    if let Some(old) = tex {
                        (f.del)(1, &old.tex.get());
                    }
                    let mut t = 0u32;
                    (f.gen)(1, &mut t);
                    t
                }
            };
            (f.bind)(0x0DE1, id);
            let mut tmp: Vec<u8> = Vec::new();
            let mut put = |y0: i32, y1: i32, whole: bool| {
                let bytes = &pixels[(y0 * w * 4) as usize..(y1 * w * 4) as usize];
                let data = if swap {
                    tmp.clear();
                    tmp.extend(bytes.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]));
                    tmp.as_ptr()
                } else {
                    bytes.as_ptr()
                };
                if whole {
                    (f.tex_image)(0x0DE1, 0, fmt as i32, w, h, 0, fmt, 0x1401, data as *const _); // GL_UNSIGNED_BYTE
                } else {
                    (f.tex_sub_image)(0x0DE1, 0, 0, y0, w, y1 - y0, fmt, 0x1401, data as *const _);
                }
            };
            if fresh {
                (f.param)(0x0DE1, 0x2801, 0x2601); // MIN_FILTER LINEAR
                (f.param)(0x0DE1, 0x2800, 0x2601); // MAG_FILTER LINEAR
                (f.param)(0x0DE1, 0x2802, 0x812F); // WRAP_S CLAMP_TO_EDGE
                (f.param)(0x0DE1, 0x2803, 0x812F); // WRAP_T
                put(0, h, true);
            } else {
                for &(y0, y1) in rows {
                    let (y0, y1) = (y0.clamp(0, h), y1.clamp(0, h));
                    if y1 > y0 {
                        put(y0, y1, false);
                    }
                }
            }
            (f.pixel_store)(0x0CF5, align);
            if row_len != 0 {
                (f.pixel_store)(0x0CF2, row_len);
            }
            if pbo != 0 {
                (f.bind_buffer)(0x88EC, pbo as u32);
            }
            (f.bind)(0x0DE1, bound as u32);
            (f.active)(active as u32);
            let tex = NonZeroU32::new(id)?;
            Some(ShmTex { tex, w, h, bgra: gl_bgra })
        }
    }

    pub fn free_shm(t: ShmTex) {
        if let Some(f) = fns() {
            unsafe {
                if (f.ctx)() != 0 {
                    (f.del)(1, &t.tex.get());
                }
            }
        }
    }

    impl Tex {
        pub fn set_token(&mut self, t: u64) {
            self.token = t;
        }
        /// The buffer is the app's again, the texture stays
        pub fn take_token(&mut self) -> u64 {
            std::mem::take(&mut self.token)
        }
    }

    /// Free a texture; returns its buffer token for the app
    pub fn drop_tex(t: Tex) -> u64 {
        let k = t.token;
        free(t);
        k
    }

    fn free(t: Tex) {
        if let Some(f) = fns() {
            unsafe {
                if (f.ctx)() != 0 {
                    let id = t.tex.get();
                    (f.del)(1, &id);
                    (f.destroy)((f.dpy)(), t.image);
                }
            }
        }
    }

    thread_local! {
        static LIVE: RefCell<Vec<Tex>> = const { RefCell::new(Vec::new()) };
    }

    /// A new frame on screen; returns the buffers that can go back to the app
    pub fn push(mut t: Tex, token: u64) -> Vec<u64> {
        t.token = token;
        LIVE.with(|l| {
            let mut l = l.borrow_mut();
            l.push(t);
            let mut out = Vec::new();
            // keep the shown frame and the one before (maybe still being drawn)
            while l.len() > 2 {
                let old = l.remove(0);
                out.push(old.token);
                free(old);
            }
            out
        })
    }

    /// Window closed or hidden: all textures go
    pub fn clear() -> Vec<u64> {
        LIVE.with(|l| l.borrow_mut().drain(..).map(|t| { let k = t.token; free(t); k }).collect())
    }
}

/// Screen off: no frames for the app on screen (it stops drawing); back on: again
pub fn screen(ui: &AppWindow, on: bool) {
    let g = ui.global::<Shell>();
    if !g.get_wl_app() || !g.get_app_open() {
        return;
    }
    let shown = WL.with(|w| w.borrow().shown);
    if on {
        if shown.is_none() {
            let app = g.get_app_id().to_string();
            if let Some(id) = WL.with(|w| w.borrow().windows.get(&app).copied()) {
                WL.with(|w| w.borrow_mut().shown = Some(id));
                send(ToWl::Show(Some(id)));
            }
        }
    } else if shown.is_some() {
        in_picture(ui);
        WL.with(|w| w.borrow_mut().shown = None);
        send(ToWl::Show(None));
    }
}


// Fingers on a Wayland app (pinch zoom in the browser, maps in Android):
// Slint follows one finger and lifts it when a second one lands, so the
// backend reports every finger here and they go to the app as they are
thread_local! {
    static HOOK_ALIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static HOOK_OWNS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static WIN0: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((0.0, 0.0)) };
    static FIRST: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
    static OFFSET: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((0.0, 0.0)) };
    // fingers down on the app, one bit per slot
    static FINGERS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    // fingers down on the glass, wherever
    static GLASS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

#[cfg_attr(not(feature = "device"), allow(dead_code))]
fn touch_hook(kind: i32, slot: i32, x: f32, y: f32) {
    crate::nx::finger(kind, slot, x, y);
    crate::controller::finger_for_picture(kind, y);
    HOOK_ALIVE.with(|h| h.set(true));
    if !(0..32).contains(&slot) {
        return;
    }
    let bit = 1u32 << slot;
    let glass = GLASS.with(|g| g.get());
    match kind {
        0 => GLASS.with(|g| g.set(glass | bit)),
        2 => GLASS.with(|g| g.set(glass & !bit)),
        _ => {}
    }
    // the first finger on an empty glass: whatever an app still holds is gone
    if kind == 0 && glass & !bit == 0 {
        FINGERS.with(|f| f.set(0));
        send(ToWl::LetGo);
    }
    if kind == 0 && FINGERS.with(|f| f.get()) == 0 {
        // a new touch: the app owns it only if it lands on the app (the
        // TouchArea, right after this, says so)
        HOOK_OWNS.with(|h| h.set(false));
        WIN0.with(|w| w.set((x, y)));
        FIRST.with(|f| f.set(slot));
        return;
    }
    if !HOOK_OWNS.with(|h| h.get()) {
        return;
    }
    let (ox, oy) = OFFSET.with(|o| o.get());
    let (lx, ly) = ((x - ox) as f64, (y - oy) as f64);
    let fingers = FINGERS.with(|f| f.get());
    match kind {
        0 => {
            FINGERS.with(|f| f.set(fingers | bit));
            send_shown(|id| ToWl::Touch { id, kind: 0, slot, x: lx, y: ly, t: crate::wl::now_ms() });
        }
        1 if fingers & bit != 0 => {
            send_shown(|id| ToWl::Touch { id, kind: 1, slot, x: lx, y: ly, t: crate::wl::now_ms() });
        }
        2 if fingers & bit != 0 => {
            FINGERS.with(|f| f.set(fingers & !bit));
            send_shown(|id| ToWl::Touch { id, kind: 2, slot, x: lx, y: ly, t: crate::wl::now_ms() });
            if fingers & !bit == 0 {
                HOOK_OWNS.with(|h| h.set(false));
            }
        }
        _ => {}
    }
}

/// For the "state" step of a test: which fingers are where
pub fn touch_state() -> String {
    format!(
        "glass {:b}, the app's {:b}, first {}, hook {} owns {}, window {:?}, at {:?}",
        GLASS.with(|g| g.get()), FINGERS.with(|f| f.get()), FIRST.with(|f| f.get()), HOOK_ALIVE.with(|h| h.get()), HOOK_OWNS.with(|h| h.get()),
        WL.with(|w| w.borrow().shown), OFFSET.with(|o| o.get())
    )
}

/// The screen is off (standby): background work that only serves the screen waits
pub fn standby() -> bool {
    SCREEN_OFF.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_start_that_broke_gets_one_more_try() {
        let t = std::time::Instant::now();
        let later = |s| t + std::time::Duration::from_secs(s);
        assert!(super::once_more("a", t));
        assert!(!super::once_more("a", later(5)));
        assert!(super::once_more("b", later(6)));
        assert!(super::once_more("a", later(130)));
    }
    #[test]
    fn a_broken_app_is_seen_in_its_log() {
        assert!(super::broke_down("I/x(1): a\nRuntime aborting...\nAll threads:"));
        assert!(super::broke_down("*** ***\nFatal signal 11 (SIGSEGV), code 2"));
        // an app may write about signals and go on
        assert!(!super::broke_down("JVM launched successfully\nW/x(1): no Fatal signal handler\n"));
    }
}
