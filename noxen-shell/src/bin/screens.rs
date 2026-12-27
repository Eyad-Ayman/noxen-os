//! NOXEN screens: the tablet shell drawn into PNG files with the software
//! renderer, no display. Usage: noxen-screens <folder>
//! NOXEN_W / NOXEN_H set the size in pixels, NOXEN_SCALE the scale (1.5, as
//! on the tablet); the default is the
//! Galaxy Tab A 10.1 on its side (1920 x 1200). NOXEN_ONLY=name runs one scene

use noxen_shell::controller;
use noxen_shell::*;
use chrono::NaiveDate;
use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter, WindowEvent};
use slint::ComponentHandle;
use slint::Model;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

// NOXEN_W / NOXEN_H: another screen size (pixels at scale 2)
fn w_px() -> u32 { std::env::var("NOXEN_W").ok().and_then(|v| v.parse().ok()).unwrap_or(1920) }
fn h_px() -> u32 { std::env::var("NOXEN_H").ok().and_then(|v| v.parse().ok()).unwrap_or(1200) }

struct Headless {
    window: Rc<MinimalSoftwareWindow>,
    clock: Rc<Cell<Duration>>,
}

type Sent = Box<dyn FnOnce() + Send>;
/// What threads asked the interface to do, run by `settle`
static SENT: std::sync::Mutex<Vec<Sent>> = std::sync::Mutex::new(Vec::new());
struct Proxy;

impl slint::platform::EventLoopProxy for Proxy {
    fn quit_event_loop(&self) -> Result<(), slint::EventLoopError> {
        Ok(())
    }
    fn invoke_from_event_loop(&self, event: Sent) -> Result<(), slint::EventLoopError> {
        SENT.lock().unwrap().push(event);
        Ok(())
    }
}

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.clock.get()
    }
    fn new_event_loop_proxy(&self) -> Option<Box<dyn slint::platform::EventLoopProxy>> {
        Some(Box::new(Proxy))
    }
}

struct Ctx {
    window: Rc<MinimalSoftwareWindow>,
    clock: Rc<Cell<Duration>>,
    out: String,
    frames: Vec<image::RgbImage>,
}

impl Ctx {
    fn advance(&self, ms: u64) {
        let steps = (ms / 16).max(1);
        for _ in 0..steps {
            self.clock.set(self.clock.get() + Duration::from_millis(ms / steps));
            slint::platform::update_timers_and_animations();
        }
    }

    /// Real time for the threads, then what they sent
    fn settle(&mut self, ms: u64) {
        for _ in 0..ms / 100 {
            std::thread::sleep(Duration::from_millis(100));
            let v = std::mem::take(&mut *SENT.lock().unwrap());
            for f in v {
                f();
            }
            self.advance(100);
            // rows are made when they are drawn
            self.window.request_redraw();
            let mut buf = vec![PremultipliedRgbaColor::default(); (w_px() * h_px()) as usize];
            self.window.draw_if_needed(|r| {
                r.render(&mut buf, w_px() as usize);
            });
        }
    }

    /// A tap at a place on the screen (in the interface's own units)
    fn tap(&mut self, x: f32, y: f32) {
        use slint::platform::{PointerEventButton, WindowEvent};
        let position = slint::LogicalPosition::new(x, y);
        self.window.dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
        self.advance(60);
        self.window.dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
        self.advance(60);
    }

    /// Hold at a place, move to another and let go
    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        use slint::platform::{PointerEventButton, WindowEvent};
        let at = |k: f32| slint::LogicalPosition::new(from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
        self.window.dispatch_event(WindowEvent::PointerPressed { position: at(0.0), button: PointerEventButton::Left });
        self.settle(1500);
        for k in 1..=10 {
            self.window.dispatch_event(WindowEvent::PointerMoved { position: at(k as f32 / 10.0) });
            self.advance(30);
        }
        self.window.dispatch_event(WindowEvent::PointerReleased { position: at(1.0), button: PointerEventButton::Left });
        self.advance(60);
    }

    /// A quick swipe; with `half` a picture is taken on the way, the finger
    /// still down
    fn swipe(&mut self, from: (f32, f32), to: (f32, f32), half: Option<&str>) {
        use slint::platform::{PointerEventButton, WindowEvent};
        let at = |k: f32| slint::LogicalPosition::new(from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
        self.window.dispatch_event(WindowEvent::PointerPressed { position: at(0.0), button: PointerEventButton::Left });
        for k in 1..=10 {
            self.window.dispatch_event(WindowEvent::PointerMoved { position: at(k as f32 / 10.0) });
            self.advance(16);
            if k == 6 {
                if let Some(n) = half {
                    self.settle(200);
                    self.shot(n);
                }
            }
        }
        self.window.dispatch_event(WindowEvent::PointerReleased { position: at(1.0), button: PointerEventButton::Left });
        self.advance(16);
    }

    /// One drawing, no picture of it
    fn draw(&self) {
        self.window.request_redraw();
        let mut buf = vec![PremultipliedRgbaColor::default(); (w_px() * h_px()) as usize];
        self.window.draw_if_needed(|r| {
            r.render(&mut buf, w_px() as usize);
        });
    }

    fn shot(&mut self, name: &str) {
        self.window.request_redraw();
        let mut buf = vec![PremultipliedRgbaColor::default(); (w_px() * h_px()) as usize];
        self.window.draw_if_needed(|r| {
            r.render(&mut buf, w_px() as usize);
        });
        let mut img = image::RgbImage::new(w_px(), h_px());
        for (i, p) in buf.iter().enumerate() {
            img.put_pixel(i as u32 % w_px(), i as u32 / w_px(), image::Rgb([p.red, p.green, p.blue]));
        }
        let path = format!("{}/{:02}-{name}.png", self.out, self.frames.len() + 1);
        img.save(&path).expect("salvataggio PNG");
        println!("{path}");
        self.frames.push(img);
    }
}

fn sh(cmd: &str, args: &[&str]) -> bool {
    std::process::Command::new(cmd).args(args).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

/// Home finta con media veri: immagini, video, musica con tag, PDF, DOCX
fn demo_home(home: &std::path::Path) {
    use std::io::Write;
    let _ = std::fs::remove_dir_all(home);
    for d in ["Documents", "Downloads", "Pictures", "Movies", "Music"] {
        std::fs::create_dir_all(home.join(d)).unwrap();
    }
    // Immagini astratte generate: niente foto vere
    let palette = [(198, 255, 61), (255, 122, 26), (61, 169, 255), (255, 79, 163), (177, 140, 255), (40, 40, 40), (255, 210, 60), (60, 220, 170), (230, 230, 230)];
    for (i, (r, g, b)) in palette.iter().enumerate() {
        let img = image::RgbImage::from_fn(600, 600, |x, y| {
            let t = ((x as f32 / 600.0) + (y as f32 / 600.0)) / 2.0;
            let ring = (((x as f32 - 300.0).powi(2) + (y as f32 - 300.0).powi(2)).sqrt() / (40.0 + i as f32 * 8.0)) as u32 % 2;
            let k = if ring == 0 { 1.0 } else { 0.55 };
            image::Rgb([(*r as f32 * k * (1.0 - t * 0.5)) as u8, (*g as f32 * k * (1.0 - t * 0.5)) as u8, (*b as f32 * k * (1.0 - t * 0.5)) as u8])
        });
        img.save(home.join(format!("Pictures/IMG_2026112{}_{:02}.jpg", i % 5, i))).unwrap();
    }
    let movies = home.join("Movies");
    for (name, src, d) in [("Sunset test.mp4", "mandelbrot=size=640x360:rate=15", "4"), ("Bars.mp4", "smptehdbars=size=640x360:rate=15", "75"), ("Life.mp4", "life=size=640x360:rate=15:mold=10:ratio=0.2", "12"), ("Pattern.mp4", "testsrc2=size=640x360:rate=15", "203")] {
        let out = movies.join(name);
        sh("ffmpeg", &["-y", "-f", "lavfi", "-i", src, "-t", d, "-c:v", "mpeg4", "-q:v", "8", out.to_str().unwrap()]);
    }
    let cover = home.join("cover.png");
    image::RgbImage::from_fn(400, 400, |x, y| {
        let v = ((x / 50 + y / 50) % 2) as u8;
        if v == 0 { image::Rgb([198, 255, 61]) } else { image::Rgb([20, 20, 20]) }
    })
    .save(&cover)
    .unwrap();
    let music = home.join("Music");
    for (i, (title, artist, secs)) in [("Night Drive", "Second Dream", "214"), ("Lake Maggiore", "Second Dream", "187"), ("Overtake", "NOXEN", "163"), ("Garage Loop", "NOXEN", "241")].iter().enumerate() {
        let out = music.join(format!("{:02} {title}.flac", i + 1));
        let mut args = vec!["-y", "-f", "lavfi", "-i", "anullsrc=r=22050:cl=mono"];
        if i < 2 {
            args.extend(["-i", cover.to_str().unwrap(), "-map", "0:a", "-map", "1:v", "-disposition:v", "attached_pic"]);
        }
        let t = format!("title={title}");
        let a = format!("artist={artist}");
        args.extend(["-t", secs, "-metadata", &t, "-metadata", &a, out.to_str().unwrap()]);
        sh("ffmpeg", &args);
    }
    let _ = std::fs::remove_file(&cover);
    // PDF con testo, creato con MuPDF
    let page = home.join("page.txt");
    std::fs::write(&page, "%%MediaBox 0 0 360 500\n%%Font F1 Helvetica\nBT /F1 26 Tf 30 430 Td (NOXEN OS) Tj ET\nBT /F1 13 Tf 30 400 Td (Installation guide for the Galaxy Tab A) Tj ET\nBT /F1 11 Tf 30 360 Td (1. Back up the eMMC in mass storage mode) Tj ET\nBT /F1 11 Tf 30 340 Td (2. Boot menu, BootShim, lk2nd) Tj ET\nBT /F1 11 Tf 30 320 Td (3. Write the NOXEN OS image) Tj ET\n").unwrap();
    sh("mutool", &["create", "-o", home.join("Documents/NOXEN OS install guide.pdf").to_str().unwrap(), page.to_str().unwrap(), page.to_str().unwrap()]);
    sh("mutool", &["create", "-o", home.join("Downloads/lk2nd-notes.pdf").to_str().unwrap(), page.to_str().unwrap()]);
    let _ = std::fs::remove_file(&page);
    let docx = home.join("Documents/Client brief.docx");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&docx).unwrap());
    z.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(b"<w:document><w:body><w:p><w:r><w:t>Client brief</w:t></w:r></w:p><w:p><w:r><w:t>Build a launcher with round minimal icons, ChromeOS style.</w:t></w:r></w:p><w:p><w:r><w:t>Files app with gallery, video and music player.</w:t></w:r></w:p></w:body></w:document>").unwrap();
    z.finish().unwrap();
    std::fs::write(home.join("Documents/groceries.txt"), "Milk\nBread\nCat food\n").unwrap();
    std::fs::write(home.join("Downloads/firmware.zip"), vec![0u8; 3_400_000]).unwrap();
    std::fs::write(home.join("Downloads/Speed Launcher.apk"), noxen_shell::apk::demo_apk("org.noxenstudio.speedlauncher", "2.4.0", 24, 26)).unwrap();
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "screens".into());
    std::fs::create_dir_all(&out).unwrap();
    for e in std::fs::read_dir(&out).unwrap().flatten() {
        if e.path().extension().map(|x| x == "png").unwrap_or(false) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    // its own for each run: two sets made at once emptied each other's
    let home = std::env::temp_dir().join(format!("noxen-demo-home-{}", std::process::id()));
    demo_home(&home);
    std::env::set_var("HOME", &home);
    std::env::set_var("XDG_CACHE_HOME", home.join(".cache"));
    std::env::set_var("NOXEN_AUDIO_SINK", "fakesink");

    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let clock = Rc::new(Cell::new(Duration::ZERO));
    slint::platform::set_platform(Box::new(Headless { window: window.clone(), clock: clock.clone() })).unwrap();
    let mut ctx = Ctx { window: window.clone(), clock, out: out.clone(), frames: vec![] };

    let ui = AppWindow::new().unwrap();
    // the CPU renderer here does not clip pictures to round corners
    ui.global::<Sys>().set_round_clip(false);
    if let Ok(l) = std::env::var("NOXEN_LANG") {
        noxen_shell::i18n::set(&l);
    }
    // the start animation alone: NOXEN_ONLY=splash
    let splash = std::env::var("NOXEN_ONLY").map(|o| o.split(',').any(|x| x == "splash")).unwrap_or(false);
    ui.global::<Shell>().set_show_splash(splash);
    ui.global::<Shell>().set_device_line("Samsung Galaxy Tab A6".into());
    if let Some(i) = std::env::var_os("NOXEN_DEVICE_MARK").and_then(|p| slint::Image::load_from_path(std::path::Path::new(&p)).ok()) {
        ui.global::<Shell>().set_device_mark(i);
    }
    ui.show().unwrap();
    let scale: f32 = std::env::var("NOXEN_SCALE").ok().and_then(|v| v.parse().ok()).unwrap_or(1.5);
    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: scale });
    window.set_size(slint::PhysicalSize::new(w_px(), h_px()));
    let now = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap().and_hms_opt(10, 24, 0).unwrap();
    let store = noxen_shell::demo::store();
    let st = controller::wire(&ui, store, now, false);
    noxen_shell::demo::apply(&ui, &st);
    noxen_shell::ctl_weather::demo(&ui);
    ui.global::<Sys>().set_tablet(true);
    // NOXEN_LIGHT=1: the light theme
    if std::env::var_os("NOXEN_LIGHT").is_some() {
        ui.global::<Sys>().invoke_toggle("dark".into());
    }
    let shell = ui.global::<Shell>();
    let wm = ui.global::<Wm>();
    let only = std::env::var("NOXEN_ONLY").ok();
    let want = |n: &str| only.as_deref().map(|o| o.split(',').any(|x| x == n)).unwrap_or(true);
    let open = |id: &str| shell.invoke_open_app(id.into(), 152.0, 300.0, 56.0);
    if splash {
        for (n, t) in [("0-first", 30), ("1-light", 600), ("2-awake", 900), ("3-leaving", 850)] {
            ctx.advance(t);
            ctx.shot(&format!("splash-{n}"));
        }
        shell.set_show_splash(false);
    }
    ctx.advance(1500);
    if want("setup") {
        let g = ui.global::<noxen_shell::Setup>();
        g.set_show(true);
        for (n, s) in [("hello", 0), ("language", 6), ("look", 7), ("wifi", 8), ("zone", 5), ("date", 1), ("code", 9), ("privacy", 11), ("moves", 12), ("welcome", 10)] {
            g.set_step(s);
            ctx.advance(900);
            ctx.shot(&format!("setup-{n}"));
        }
        // the cards over the pages, by touch (the upright size only)
        if h_px() > w_px() {
            g.set_step(8);
            ctx.advance(700);
            ctx.tap(200.0, 453.0);
            ctx.advance(700);
            ctx.shot("setup-password");
            ctx.tap(200.0, 231.0);
            g.set_step(9);
            ctx.advance(900);
            ctx.tap(400.0, 1179.0);
            ctx.advance(700);
            ctx.shot("setup-code-keys");
            ctx.tap(400.0, 1194.0);
            ctx.advance(500);
        }
        g.invoke_pick_lang(1);
        ctx.advance(1200);
        for (n, s) in [("ar-language", 6), ("ar-wifi", 8), ("ar-date", 1), ("ar-moves", 12)] {
            g.set_step(s);
            ctx.advance(900);
            ctx.shot(&format!("setup-{n}"));
        }
        g.invoke_pick_lang(0);
        ctx.advance(1200);
        g.set_show(false);
        ctx.advance(300);
    }
    if want("lock") {
        ctx.shot("lock");
        ui.global::<noxen_shell::Style>().set_clock_place(1);
        ctx.settle(300);
        ctx.shot("lock-lower");
        ui.global::<noxen_shell::Style>().set_clock_place(0);
        ctx.settle(300);
        // with no PIN the whole lock screen goes up under the finger
        if w_px() > h_px() && ui.global::<Sys>().get_lock_type() == 0 {
            ctx.swipe((640.0, 700.0), (640.0, 250.0), Some("lock-lifted"));
            ctx.settle(600);
            assert!(shell.get_screen() != ScreenId::Lock, "swiping up did not unlock");
        }
    }
    shell.invoke_unlock();
    ctx.advance(900);
    if want("home") {
        ctx.shot("home");
        // every kind of widget: a page of them at a time, then arranging
        {
            let wm = ui.global::<noxen_shell::Wm>();
            let all: Vec<&str> = noxen_shell::widgets::KINDS.iter().map(|k| k.id).filter(|k| *k != "android").collect();
            for (i, some) in all.chunks(7).enumerate() {
                noxen_shell::widgets::show_only(&ui, some);
                ctx.settle(300);
                ctx.shot(&format!("widgets-{i}"));
            }
            noxen_shell::widgets::show_only(&ui, &["today", "cal", "clock", "bat"]);
            wm.set_wedit(true);
            ctx.settle(400);
            ctx.shot("widgets-edit");
            wm.invoke_gallery(0);
            wm.set_wadd(true);
            ctx.settle(400);
            ctx.shot("widgets-gallery");
            wm.set_wadd(false);
            wm.set_wedit(false);
            wm.invoke_widgets_reset();
            ctx.settle(300);
        }
        // the charge as water, the tablet leaning a little
        shell.set_tilt(12.0);
        shell.set_charge_anim(true);
        ctx.settle(900);
        ctx.shot("home-charging");
        shell.set_charge_anim(false);
        shell.set_tilt(0.0);
        ctx.settle(500);
        // a real finger on the folder: its card has to come up, and close
        if w_px() > h_px() {
            let i = shell.get_apps().iter().position(|a| a.folder).expect("a folder on the demo home");
            // where the grid has icon i: ten places in a row, the widgets
            // take theirs first (src/wm/widgets.rs)
            let cells: Vec<i32> = wm.get_icon_cells().iter().collect();
            let at = |i: usize| {
                let c = cells.get(i).copied().unwrap_or(i as i32);
                assert!(c < 50, "icon {i} is not on the first page");
                (85.3 + 123.2 * (c % 10) as f32, 84.0 + 108.0 * (c / 10) as f32)
            };
            let (fx, fy) = at(i);
            ctx.tap(fx, fy);
            assert!(shell.get_folder_open(), "the tap on the folder (place {i}) did not open it");
            ctx.settle(700);
            ctx.shot("home-folder");
            ctx.tap(60.0, 700.0);
            ctx.settle(500);
            assert!(!shell.get_folder_open(), "a tap outside did not close the folder");
            // one app dragged onto another makes a folder of both
            let (n, folders) = (shell.get_apps().iter().count(), shell.get_apps().iter().filter(|a| a.folder).count());
            ctx.drag(at(1), at(2));
            ctx.settle(500);
            let now = shell.get_apps().iter().filter(|a| a.folder).count();
            assert!(now == folders + 1 && shell.get_apps().iter().count() == n - 1, "dragging an app onto another made no folder");
            ctx.shot("home-merged");
            // one put in an empty place low on the page stays there, and
            // nothing else moves
            let ids = || shell.get_apps().iter().map(|a| a.id.to_string()).collect::<Vec<_>>();
            let spots = || ids().into_iter().zip(wm.get_icon_cells().iter()).collect::<std::collections::BTreeMap<_, _>>();
            let before = spots();
            let to = (0..50).rev().find(|c| wm.get_cell_icons().iter().nth(*c as usize).is_none_or(|i| i < 0) && !wm.get_witems().iter().any(|w| w.page == 0 && w.c <= c % 10 && c % 10 < w.c + w.w && w.r <= c / 10 && c / 10 < w.r + w.h)).expect("an empty place");
            let who = ids()[0].clone();
            let c = before[&who];
            let mid = |c: i32| (85.3 + 123.2 * (c % 10) as f32, 84.0 + 108.0 * (c / 10) as f32);
            ctx.drag(mid(c), mid(to));
            ctx.settle(600);
            let after = spots();
            assert_eq!(after[&who], to, "the icon did not stay where it was put");
            assert!(before.iter().all(|(id, c)| *id == who || after[id] == *c), "another icon moved: {before:?} {after:?}");
            ctx.shot("home-free");
            wm.set_wedit(true);
            wm.invoke_icon_pick(1);
            wm.invoke_icon_pick(2);
            ctx.settle(400);
            ctx.shot("home-pick");
            wm.set_wedit(false);
            wm.invoke_icons_tidy();
            ctx.settle(400);
            // the panels follow the finger down, and back up
            ctx.swipe((1000.0, 8.0), (1000.0, 420.0), Some("pull-controls"));
            assert!(shell.get_controls_open(), "pulling down on the right did not open Control Center");
            ctx.settle(600);
            ctx.swipe((200.0, 700.0), (200.0, 300.0), None);
            assert!(!shell.get_controls_open(), "pushing up did not close Control Center");
            ctx.settle(500);
            ctx.swipe((300.0, 8.0), (300.0, 560.0), Some("pull-notifs"));
            assert!(wm.get_notifs_open(), "pulling down on the left did not open the notifications");
            ctx.settle(600);
            ctx.shot("notifs-open");
            ctx.swipe((900.0, 700.0), (900.0, 250.0), None);
            ctx.settle(600);
            assert!(!wm.get_notifs_open(), "pushing up did not close the notifications");
            // pushed up past the end, from the backdrop and from the panel
            // itself: the panel must let go of the finger
            ctx.swipe((1000.0, 8.0), (1000.0, 420.0), None);
            ctx.settle(600);
            ctx.swipe((200.0, 780.0), (200.0, 20.0), None);
            ctx.settle(500);
            assert!(!shell.get_controls_open(), "a long push up left Control Center open");
            ctx.swipe((300.0, 8.0), (300.0, 560.0), None);
            ctx.settle(600);
            assert!(wm.get_notifs_open(), "the top edge was dead after a long push up");
            ctx.swipe((100.0, 85.0), (100.0, 10.0), None);
            ctx.settle(600);
            assert!(!wm.get_notifs_open(), "pushing the panel itself up did not close it");
            // the same from a card and from under the cards
            for from in [180.0, 600.0] {
                ctx.swipe((300.0, 8.0), (300.0, 560.0), None);
                ctx.settle(600);
                assert!(wm.get_notifs_open(), "the notifications did not open again");
                ctx.swipe((200.0, from), (200.0, from - 150.0), None);
                ctx.settle(600);
                assert!(!wm.get_notifs_open(), "pushing up from {from} did not close the notifications");
            }
            // changed one's mind: down, then up again
            ctx.swipe((1000.0, 8.0), (1000.0, 20.0), None);
            ctx.settle(400);
            assert!(!shell.get_controls_open(), "a touch of the edge opened Control Center");
        }
    }
    if want("tube") {
        noxen_shell::ctl_tube::demo(&ui, false);
        open("tube");
        ctx.advance(1500);
        ctx.shot("tube");
        noxen_shell::ctl_tube::demo(&ui, true);
        ctx.advance(900);
        ctx.shot("tube-video");
        ui.global::<noxen_shell::Tube>().set_full(true);
        ctx.advance(400);
        ctx.shot("tube-full");
        ui.global::<noxen_shell::Tube>().set_full(false);
        ui.global::<noxen_shell::Tube>().set_watching(false);
        shell.invoke_close_app();
        ctx.advance(900);
    }
    if want("recents") {
        // the recent apps from an open app: the picture taken on the way ran
        // the page's handlers with the state held, and the shell fell (24/12)
        open("settings");
        ctx.advance(1500);
        ui.invoke_hw_recents();
        ctx.advance(1200);
        assert!(shell.get_screen() == ScreenId::Switcher && !shell.get_app_open(), "the recent apps did not open from an app");
        ctx.shot("recents-from-app");
        {
            let _held = st.borrow_mut();
            shell.invoke_refresh_mem();
        }
        shell.set_screen(ScreenId::Home);
        ctx.advance(900);
    }
    if want("library") {
        wm.set_library_open(true);
        ctx.advance(700);
        ctx.shot("app-library");
        wm.set_library_open(false);
        ctx.advance(700);
    }
    if want("search") {
        let nx = ui.global::<noxen_shell::Nx>();
        noxen_shell::command::open(&ui);
        ctx.advance(500);
        ctx.shot("search-empty");
        nx.invoke_cmd_find("no".into());
        ctx.advance(300);
        ctx.shot("search-results");
        nx.set_cmd_open(false);
        nx.invoke_look_open("notes".into());
        ctx.advance(300);
        ctx.shot("icon-look");
        nx.set_look_app("".into());
        ctx.advance(300);
    }
    if want("lily") {
        noxen_shell::lily::open(&ui);
        ctx.advance(600);
        ctx.shot("lily");
        noxen_shell::lily::ask(&ui, "كام 5 في 7");
        ctx.advance(300);
        assert!(ui.global::<noxen_shell::LilyG>().get_reply().contains("35"), "Lily's sum");
        ctx.shot("lily-arabic");
        let g = ui.global::<noxen_shell::LilyG>();
        g.set_can_hear(true);
        g.set_hearing(1);
        g.set_level(0.8);
        ctx.advance(300);
        ctx.shot("lily-listening");
        g.set_hearing(0);
        g.set_can_hear(false);
        noxen_shell::lily::ask(&ui, "open settings");
        ctx.advance(900);
        assert!(shell.get_app_open() && shell.get_app_id() == "settings", "Lily did not open Settings");
        shell.invoke_close_app();
        ctx.advance(800);
    }
    if want("studio") {
        open("studio");
        ctx.advance(1200);
        ctx.shot("studio");
        let g = ui.global::<noxen_shell::StudioG>();
        for p in ["pics", "boards", "color", "ruler", "touch", "clean"] {
            g.set_page(p.into());
            // the page is built by the first drawing and comes up after it
            ctx.settle(700);
            ctx.shot(&format!("studio-{p}"));
        }
        g.set_page("".into());
        shell.invoke_close_app();
        ctx.advance(800);
    }
    // the ideas of 26/12: the search from above, the pen, the news, the reader
    if want("news") {
        let nx = ui.global::<Nx>();
        let (mx, my) = (w_px() as f32 / scale / 2.0, h_px() as f32 / scale);
        ctx.swipe((mx, my * 0.45), (mx + 6.0, my * 0.45 + 220.0), None);
        ctx.settle(700);
        ctx.shot("news-search");
        assert!(nx.get_cmd_open(), "pulling the home down did not open the search");
        nx.set_cmd_open(false);
        ctx.settle(500);
        ctx.swipe((mx + 150.0, my * 0.5), (mx - 200.0, my * 0.5 + 40.0), None);
        ctx.settle(700);
        assert!(!nx.get_cmd_open(), "a swipe to the side opened the search");
        open("studio");
        ctx.advance(1200);
        let g = ui.global::<noxen_shell::StudioG>();
        g.invoke_new_board("Trip".into());
        ctx.settle(700);
        g.set_board_pen(1);
        for (k, tint) in [(0, 0), (1, 4), (2, 3)] {
            g.set_ink(tint);
            for i in 0..=40 {
                let a = i as f32 / 40.0;
                g.invoke_ink_at(if i == 0 { 0 } else if i == 40 { 2 } else { 1 }, 60.0 + a * 420.0, 160.0 + k as f32 * 110.0 + (a * 12.0).sin() * 40.0);
            }
        }
        ctx.settle(400);
        // and by the finger, through the page
        ctx.swipe((mx - 120.0, my * 0.7), (mx + 160.0, my * 0.78), None);
        ctx.settle(300);
        assert_eq!(g.get_board_ink().row_count(), 4, "the finger's line is not on the board");
        ctx.shot("news-pen");
        g.set_board_pen(2);
        ctx.swipe((mx, my * 0.65), (mx, my * 0.83), None);
        ctx.settle(300);
        assert_eq!(g.get_board_ink().row_count(), 3, "the rubber took nothing");
        shell.invoke_close_app();
        ctx.advance(900);
        let read = |x: f32, y: f32| noxen_shell::reader::at(&ui, x, y).map(|f| format!("{} [{}x{}]", f.text, f.rect.size.width as i32, f.rect.size.height as i32));
        let grid = |name: &str| {
            let mut seen = Vec::new();
            let t = std::time::Instant::now();
            let (mut n, mut y) = (0, 20.0);
            while y < my {
                for k in 1..8 {
                    n += 1;
                    if let Some(s) = read(mx * 2.0 * k as f32 / 8.0, y) {
                        if !seen.contains(&s) {
                            seen.push(s);
                        }
                    }
                }
                y += 34.0;
            }
            println!("READER {name}: {} ms for one place\n  {}", t.elapsed().as_millis() / n, seen.join("\n  "));
        };
        grid("home");
        open("settings");
        ctx.advance(1000);
        for p in ["whatsnew", "a11y", "link"] {
            ui.global::<Settings>().invoke_open_page(p.into());
            ctx.advance(32);
            ctx.draw();
            ctx.advance(600);
            ctx.shot(&format!("news-{p}"));
            grid(p);
        }
        shell.invoke_close_app();
        ctx.advance(800);
    }
    if want("calc") {
        ui.global::<noxen_shell::Calc>().set_sci(true);
        open("calculator");
        ctx.advance(1200);
        ctx.shot("calculator-scientific");
        ui.global::<noxen_shell::Calc>().set_sci(false);
        shell.invoke_close_app();
        ctx.advance(800);
    }
    if want("cards") {
        open("clock");
        ctx.advance(1200);
        ctx.tap(400.0, 1120.0);
        ctx.advance(900);
        ctx.shot("card-time");
        shell.invoke_close_app();
        ctx.advance(800);
        open("settings");
        ctx.advance(1000);
        ui.global::<Settings>().invoke_row_clicked("opt:nx_font".into());
        ctx.advance(700);
        ctx.shot("card-choice");
        ui.global::<Settings>().set_choice_open(false);
        ctx.advance(500);
        ctx.tap(200.0, 111.0);
        ctx.advance(900);
        ctx.shot("card-keyboard");
        shell.set_volume_hud(true);
        ui.global::<Sys>().set_media_active(true);
        // a screenshot just taken: a made-up picture at the corner
        let pic = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&[90u8, 140, 220, 255].repeat(200 * 320), 200, 320);
        shell.set_shot_image(slint::Image::from_rgba8(pic));
        shell.set_shot_show(true);
        ctx.advance(600);
        ctx.shot("card-volume");
        shell.set_volume_hud(false);
        shell.set_shot_show(false);
        // the player in full, with its volume line
        if let Ok(mut on) = noxen_shell::controller::OPTIONAL_ON.lock() {
            on.push("music".into());
        }
        let au = ui.global::<noxen_shell::Audio>();
        au.set_active(true);
        au.set_title("Song".into());
        au.set_full(true);
        shell.invoke_close_app();
        ctx.advance(800);
        open("music");
        ctx.advance(1000);
        ctx.shot("card-player");
        au.set_full(false);
        au.set_active(false);
        shell.invoke_close_app();
        ctx.advance(800);
    }
    if want("apps") {
        // the optional apps as if installed from the Store
        if let Ok(mut on) = noxen_shell::controller::OPTIONAL_ON.lock() {
            on.extend(["music", "weather", "maps"].map(String::from));
        }
        open("photos");
        ctx.settle(1500);
        ctx.shot("photos");
        ui.global::<noxen_shell::PhotosG>().set_tab(1);
        ctx.settle(600);
        ctx.shot("photos-albums");
        ui.global::<noxen_shell::PhotosG>().set_tab(0);
        ctx.advance(300);
        ui.global::<noxen_shell::PhotosG>().invoke_open(1, 0);
        ctx.settle(900);
        ctx.shot("photos-viewer");
        shell.invoke_close_app();
        ctx.advance(800);
        for id in ["clock", "calendar", "files", "notes", "mail", "store", "music", "weather", "browser", "maps"] {
            open(id);
            ctx.advance(1300);
            ctx.shot(&format!("app-{id}"));
            shell.invoke_close_app();
            ctx.advance(800);
        }
    }
    if want("camera") {
        // a made-up picture: a face, a page, a code are what the eyes would say
        let c = ui.global::<noxen_shell::Cam>();
        let mut px = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(640, 480);
        for (i, p) in px.make_mut_slice().iter_mut().enumerate() {
            let (x, y) = ((i % 640) as f32 / 640.0, (i / 640) as f32 / 480.0);
            let sun = (1.0 - ((x - 0.7).hypot(y - 0.3) * 5.0)).clamp(0.0, 1.0);
            let hill = y > 0.62 + 0.1 * (x * 9.0).sin();
            *p = if hill { slint::Rgba8Pixel { r: 40, g: (90.0 + 60.0 * y) as u8, b: 70, a: 255 } } else { slint::Rgba8Pixel { r: (120.0 + 130.0 * sun + 60.0 * y) as u8, g: (150.0 + 90.0 * sun) as u8, b: (220.0 - 60.0 * y) as u8, a: 255 } };
        }
        let img = slint::Image::from_rgba8(px);
        c.set_available(true);
        c.set_message("".into());
        c.set_live(true);
        c.set_can_flip(true);
        c.set_frame(img.clone());
        c.set_last(img.clone());
        c.set_page_image(img.clone());
        c.set_ghost_image(img);
        c.set_has_last(true);
        c.set_filters(slint::ModelRc::new(slint::VecModel::from(noxen_shell::shots::FILTERS.map(slint::SharedString::from).to_vec())));
        open("camera");
        ctx.advance(1500);
        ctx.shot("camera-photo");
        c.set_code("https://example.org/menu".into());
        c.set_code_link(true);
        c.set_zoom(2.0);
        c.set_ev(0.8);
        c.set_grid(true);
        c.set_faces(slint::ModelRc::new(slint::VecModel::from(vec![noxen_shell::CamFace { x: 0.4, y: 0.35, w: 0.12, h: 0.2 }])));
        ctx.advance(700);
        ctx.shot("camera-code");
        c.set_zoom(1.0);
        c.set_ev(0.0);
        c.set_mode(3);
        c.set_pages(3);
        c.set_outline("M 330 180 L 960 210 L 1010 820 L 280 790 Z".into());
        ctx.advance(700);
        ctx.shot("camera-scan");
        c.set_mode(2);
        c.set_busy(true);
        c.set_progress(0.6);
        ctx.advance(700);
        ctx.shot("camera-night");
        c.set_busy(false);
        c.set_mode(4);
        c.set_recording(true);
        ctx.advance(700);
        ctx.shot("camera-lapse");
        c.set_recording(false);
        c.set_mode(0);
        shell.invoke_close_app();
        ctx.advance(800);
    }
    if want("store") {
        noxen_shell::ctl_store::demo(&ui);
        open("store");
        // drawn all the way, as on the tablet: a page is made when first drawn
        ctx.settle(1500);
        ctx.advance(300);
        ctx.shot("store-today");
        let g = ui.global::<noxen_shell::StoreG>();
        for (n, t) in [("games", 1), ("apps", 2), ("linux", 3), ("updates", 5), ("search", 6)] {
            g.set_tab(t);
            ctx.settle(300);
            ctx.advance(700);
            ctx.shot(&format!("store-{n}"));
        }
        g.set_query("a".into());
        g.invoke_search("a".into());
        ctx.settle(300);
        ctx.advance(700);
        ctx.shot("store-results");
        g.invoke_open_detail("org.demo.app4".into());
        ctx.settle(300);
        ctx.advance(900);
        ctx.shot("store-app");
        g.set_detail_open(false);
        shell.invoke_close_app();
        ctx.advance(800);
    }
    if want("looks") {
        for i in 0..12 {
            ui.global::<Settings>().invoke_row_clicked(format!("th:{i}").into());
            ctx.advance(1200);
            ctx.shot(&format!("look-{i:02}"));
        }
        ui.global::<Settings>().invoke_row_clicked("th:0".into());
        ctx.advance(900);
    }
    if want("control") {
        shell.set_controls_open(true);
        ctx.advance(700);
        ctx.shot("control-center");
        shell.set_controls_open(false);
        ctx.advance(700);
    }
    if want("app") {
        open("settings");
        ctx.advance(1200);
        ctx.shot("app-settings");
        wm.set_menu_open(true);
        ctx.advance(500);
        ctx.shot("multitask-menu");
        wm.set_menu_open(false);
        ctx.advance(400);
    }
    if want("split") {
        if !shell.get_app_open() {
            open("settings");
            ctx.advance(1200);
        }
        wm.invoke_split("files".into());
        ctx.advance(1200);
        ctx.shot("split-view");
        wm.invoke_slide_over("calculator".into());
        ctx.advance(1200);
        ctx.shot("slide-over");
        wm.invoke_close_over();
        wm.invoke_close_split();
        ctx.advance(800);
    }
    if want("switcher") {
        shell.invoke_close_app();
        ctx.advance(800);
        shell.set_screen(ScreenId::Switcher);
        ctx.advance(900);
        ctx.shot("app-switcher");
        shell.set_screen(ScreenId::Home);
        ctx.advance(800);
    }
    if want("perf") {
        ui.global::<Perf>().set_hud(true);
        ctx.advance(300);
        shell.set_controls_open(true);
        ctx.advance(700);
        ctx.shot("speed-modes");
        shell.set_controls_open(false);
        ui.global::<Perf>().set_hud(false);
        ctx.advance(700);
    }
    if want("desktop") {
        if shell.get_app_open() {
            shell.invoke_close_app();
            ctx.advance(800);
        }
        wm.invoke_set_mode(1);
        ctx.advance(900);
        ctx.shot("desktop");
        open("files");
        ctx.advance(900);
        open("settings");
        ctx.advance(900);
        // a window is made when it is first drawn, then it grows in
        ctx.settle(800);
        ctx.shot("desktop-windows");
        for id in ["notes", "calendar"] {
            open(id);
            ctx.advance(900);
        }
        ctx.settle(1200);
        ctx.shot("desktop-stage");
        wm.set_start_open(true);
        ctx.advance(700);
        ctx.shot("desktop-start");
        wm.set_start_open(false);
        ctx.advance(500);
        wm.invoke_set_mode(0);
        ctx.advance(900);
    }
    if want("windows") {
        open("windows");
        ctx.advance(1200);
        ctx.shot("windows-programs");
        shell.invoke_close_app();
        ctx.advance(800);
    }
    if want("applock") {
        // a PIN set, Notes locked: opening it asks first
        ui.global::<Sys>().set_lock_type(1);
        noxen_shell::guard::set_locked(&mut st.borrow_mut(), "notes", true);
        open("notes");
        ctx.advance(900);
        assert!(!shell.get_app_open(), "a locked app opened without the PIN");
        assert!(ui.global::<AppLockG>().get_shown());
        ctx.shot("applock-ask");
        // the right code
        ui.global::<AppLockG>().set_shown(false);
        ui.global::<AppLockG>().invoke_done();
        ctx.advance(900);
        assert!(shell.get_app_open() && shell.get_app_id() == "notes");
        shell.invoke_close_app();
        ctx.advance(800);
        // the screen off: it asks again
        noxen_shell::guard::screen_off(&ui);
        open("notes");
        ctx.advance(300);
        assert!(!shell.get_app_open(), "the lock did not come back");
        noxen_shell::guard::screen_off(&ui);
        ui.global::<Sys>().set_lock_type(0);
        noxen_shell::guard::set_locked(&mut st.borrow_mut(), "notes", false);
        println!("app lock: ok");
    }
    if want("fresh") {
        use noxen_shell::{Floats, Kbd, Pad, Place, Wm};
        use slint::Model;
        // Files: tabs, and a second folder
        open("files");
        ctx.advance(900);
        let f = ui.global::<Files>();
        f.invoke_open_storage();
        ctx.advance(200);
        f.invoke_tab_new();
        assert_eq!(f.get_tabs().row_count(), 2, "a new tab did not come");
        f.set_two(true);
        f.invoke_two_show();
        assert!(f.get_two_entries().row_count() > 0, "the second folder is empty");
        ctx.advance(400);
        ctx.shot("files-two");
        f.invoke_tab_close(1);
        assert_eq!(f.get_tabs().row_count(), 1, "a tab did not close");
        f.set_two(false);
        shell.invoke_close_app();
        ctx.advance(800);
        // the emoji search takes the letters, not the field
        open("notes");
        ctx.advance(900);
        let k = ui.global::<Kbd>();
        k.set_emoji_find(true);
        for c in "cat".chars() {
            k.invoke_key(c.to_string().into());
        }
        assert_eq!(k.get_emoji_query(), "cat");
        assert!(k.get_emoji_found().row_count() > 0, "no emoji for cat");
        k.set_emoji_find(false);
        ui.global::<Notes>().set_recording("0:12".into());
        ctx.shot("notes-fresh");
        ui.global::<Notes>().set_recording("".into());
        shell.invoke_close_app();
        ctx.advance(800);
        // the computer's trackpad, a controller's places
        let pad = ui.global::<Pad>();
        pad.set_state(2);
        pad.set_on(true);
        ctx.advance(200);
        ctx.shot("pad");
        pad.set_on(false);
        let places: Vec<Place> = [("A", 82.0, 82.0), ("B", 90.0, 74.0), ("Stick", 18.0, 78.0)].iter().map(|p| Place { name: p.0.into(), x: p.1, y: p.2 }).collect();
        pad.set_places(slint::ModelRc::new(slint::VecModel::from(places)));
        pad.set_places_on(true);
        ctx.advance(100);
        ctx.shot("places");
        pad.set_places_on(false);
        // a copied text and the red time
        let fl = ui.global::<Floats>();
        fl.set_shown("A copied text".into());
        fl.set_text("A copied text".into());
        fl.set_filming("0:07".into());
        ctx.advance(200);
        ctx.shot("floats");
        fl.set_text("".into());
        fl.set_filming("".into());
        for page in ["recorder", "exam", "guest", "smooth", "tools"] {
            open("settings");
            ctx.advance(900);
            ui.global::<Settings>().invoke_open_page(page.into());
            ctx.settle(700);
            ctx.shot(&format!("page-{page}"));
            shell.invoke_close_app();
            ctx.advance(800);
        }
        // a guest: Notes asks for the PIN, the calculator opens
        ui.global::<Sys>().set_lock_type(1);
        noxen_shell::guard::guest_in(&st.borrow());
        assert!(noxen_shell::guard::is_locked("notes") && noxen_shell::guard::is_locked("settings"));
        assert!(!noxen_shell::guard::is_locked("clock"));
        noxen_shell::guard::screen_off(&ui);
        ctx.advance(100);
        assert!(!noxen_shell::guard::guest_on() && !noxen_shell::guard::is_locked("notes"));
        ui.global::<Sys>().set_lock_type(0);
        ui.global::<Sys>().set_guest(true);
        shell.set_screen(ScreenId::Lock);
        ctx.advance(900);
        ctx.shot("lock-guest");
        ui.global::<Sys>().set_guest(false);
        shell.invoke_unlock();
        ctx.settle(900);
        // three windows side by side, the Dock's windows, the desktops
        let wm = ui.global::<Wm>();
        wm.invoke_set_mode(1);
        ctx.advance(1500);
        ui.global::<Nx>().set_stage(false);
        for a in ["clock", "notes", "calendar"] {
            wm.invoke_open_win(a.into());
            ctx.advance(500);
        }
        wm.invoke_thirds();
        ctx.settle(1200);
        let w: Vec<_> = wm.get_wins().iter().filter(|w| !w.min).collect();
        assert_eq!(w.len(), 3, "three windows were not kept");
        ctx.shot("thirds");
        wm.set_peek_x(600.0);
        wm.set_peek_app("clock".into());
        ctx.settle(300);
        ctx.shot("peek");
        wm.set_peek_app("".into());
        wm.invoke_win_to_desk(w[0].key, 1);
        assert_eq!(wm.get_wins().iter().filter(|w| w.desk == 1).count(), 1, "the window did not change desktop");
        wm.set_moving_win(true);
        wm.set_drop_desk(1);
        ctx.settle(300);
        ctx.shot("moving");
        wm.set_moving_win(false);
        wm.set_drop_desk(-1);
        wm.invoke_set_mode(0);
        ctx.advance(800);
        println!("fresh parts: ok");
    }
    if want("rescue") {
        let d = std::env::temp_dir().join("nx-rescue-pictures");
        for (n, v) in [("2026-12-25_14-30", "1.0.0"), ("2026-12-18_21-05", "0.9.4")] {
            let s = d.join("snapshots").join(n);
            let _ = std::fs::create_dir_all(&s);
            let _ = std::fs::write(s.join("system.gz"), vec![0u8; 3_000_000]);
            let _ = std::fs::write(s.join("version"), v);
            let _ = std::fs::write(s.join("done"), "");
        }
        let _ = std::fs::write(d.join("last"), "health ok 2026-12-25_14:41");
        let _ = std::fs::write(d.join("out.txt"), "Battery 86%, in good health\nStorage chip: fine");
        std::env::set_var("NOXEN_RECOVERY", &d);
        open("settings");
        ctx.advance(1000);
        ui.global::<Settings>().invoke_open_page("rescue".into());
        ctx.advance(32);
        ctx.draw();
        ctx.advance(700);
        ctx.shot("rescue");
        let _ = std::fs::remove_dir_all(&d);
    }
    if want("lockpull") {
        // the lock screen half way up under the finger, its edge lit
        shell.set_screen(ScreenId::Lock);
        ctx.settle(1500);
        let (x, h) = (w_px() as f32 * 0.62, h_px() as f32);
        let at = |y: f32| slint::LogicalPosition::new(x / scale, y / scale);
        ctx.window.dispatch_event(WindowEvent::PointerPressed { position: at(h * 0.8), button: slint::platform::PointerEventButton::Left });
        for i in 1..=6 {
            ctx.window.dispatch_event(WindowEvent::PointerMoved { position: at(h * (0.8 - 0.05 * i as f32)) });
            ctx.advance(32);
            ctx.draw();
        }
        ctx.shot("lock-pulled");
        ctx.window.dispatch_event(WindowEvent::PointerReleased { position: at(h * 0.5), button: slint::platform::PointerEventButton::Left });
        ctx.settle(1500);
        shell.set_screen(ScreenId::Home);
        ctx.settle(800);
    }
    if want("updates") {
        open("settings");
        ctx.advance(1000);
        ui.global::<Settings>().invoke_open_page("update".into());
        ctx.advance(32);
        ctx.draw();
        ctx.advance(700);
        for n in [0, 1, 2, 4, 5, 6] {
            noxen_shell::updates::demo(&ui, n);
            ctx.advance(900);
            ctx.draw();
            ctx.advance(700);
            ctx.shot(&format!("update-{n}"));
        }
        ui.global::<noxen_shell::Upd>().set_news(true);
        ctx.advance(32);
        ctx.draw();
        ctx.advance(900);
        ctx.shot("update-news");
        ui.global::<noxen_shell::Upd>().set_news(false);
    }
    if want("settings") {
        open("settings");
        ctx.advance(1000);
        for p in std::env::var("NOXEN_PAGES").unwrap_or_else(|_| "multitask,speed,about".into()).split(',') {
            ui.global::<Settings>().invoke_open_page(p.into());
            // the page is built by the first drawing, and slides in after it
            ctx.advance(32);
            ctx.draw();
            ctx.advance(600);
            ctx.shot(&format!("settings-{p}"));
            if p == "about" {
                ui.global::<Settings>().invoke_row_clicked("act:team".into());
                ctx.settle(900);
                ctx.swipe((w_px() as f32 / 2.0, h_px() as f32 * 0.8), (w_px() as f32 / 2.0, h_px() as f32 * 0.1), None);
                ctx.settle(900);
                ctx.shot("settings-about-open");
            }
        }
    }
}
