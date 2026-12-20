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

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.clock.get()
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
    std::fs::write(&page, "%%MediaBox 0 0 360 500\n%%Font F1 Helvetica\nBT /F1 26 Tf 30 430 Td (NOXEN OS) Tj ET\nBT /F1 13 Tf 30 400 Td (Installation guide for MSM8x26 Lumias) Tj ET\nBT /F1 11 Tf 30 360 Td (1. Back up the eMMC in mass storage mode) Tj ET\nBT /F1 11 Tf 30 340 Td (2. Boot menu, BootShim, lk2nd) Tj ET\nBT /F1 11 Tf 30 320 Td (3. Write the NOXEN OS image) Tj ET\n").unwrap();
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
    let home = std::env::temp_dir().join("noxen-demo-home");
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
    ui.global::<Shell>().set_show_splash(false);
    ui.show().unwrap();
    let scale: f32 = std::env::var("NOXEN_SCALE").ok().and_then(|v| v.parse().ok()).unwrap_or(1.5);
    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: scale });
    window.set_size(slint::PhysicalSize::new(w_px(), h_px()));
    let now = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap().and_hms_opt(10, 24, 0).unwrap();
    let store = noxen_shell::demo::store();
    let st = controller::wire(&ui, store, now, false);
    noxen_shell::demo::apply(&ui, &st);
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
    ctx.advance(1500);
    if want("lock") {
        ctx.shot("lock");
    }
    shell.invoke_unlock();
    ctx.advance(900);
    if want("home") {
        ctx.shot("home");
    }
    if want("library") {
        wm.set_library_open(true);
        ctx.advance(700);
        ctx.shot("app-library");
        wm.set_library_open(false);
        ctx.advance(700);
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
        ctx.shot("desktop-windows");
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
    if want("settings") {
        open("settings");
        ctx.advance(1000);
        for p in std::env::var("NOXEN_PAGES").unwrap_or_else(|_| "multitask,speed,about".into()).split(',') {
            ui.global::<Settings>().invoke_open_page(p.into());
            ctx.advance(600);
            ctx.shot(&format!("settings-{p}"));
        }
    }
}
