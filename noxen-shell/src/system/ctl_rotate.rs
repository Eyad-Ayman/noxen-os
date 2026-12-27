//! Auto-rotate: the accelerometer (through
//! IIO; a DSP's accelerometer through iio-sensor-proxy) says how the phone is
//! held, the backend turns the screen and the
//! interface turns into place with an animation.
//!
//! Apps, the home and the shade turn; the lock screen stays upright.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::controller::{remember, shared, ui_handle};
use crate::{AppWindow, Shell, Sys};
use slint::ComponentHandle;

/// Wanted rotation from the sensor, degrees (0, 90, 270)
static WANTED: AtomicU32 = AtomicU32::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);
static SCREEN_ON: AtomicBool = AtomicBool::new(true);

thread_local! {
    static NOW: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static TIMER: std::cell::RefCell<Option<slint::Timer>> = const { std::cell::RefCell::new(None) };
}

fn accel_dir() -> Option<std::path::PathBuf> {
    std::fs::read_dir("/sys/bus/iio/devices").ok()?.flatten().map(|e| e.path()).find(|p| p.join("in_accel_x_raw").exists())
}

fn read(dir: &std::path::Path, axis: &str) -> Option<f32> {
    std::fs::read_to_string(dir.join(format!("in_accel_{axis}_raw"))).ok()?.trim().parse().ok()
}

/// "a, b, c; d, e, f; g, h, i" from in_mount_matrix (identity when missing)
fn mount_matrix(dir: &std::path::Path) -> [[f32; 3]; 3] {
    let id = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    // some drivers name it in_mount_matrix, st_accel (LIS2HH12 on the
    // Galaxy Tab A 10.1) mount_matrix
    let Ok(t) = ["in_mount_matrix", "in_accel_mount_matrix", "mount_matrix"]
        .iter()
        .find_map(|n| std::fs::read_to_string(dir.join(n)).ok())
        .ok_or(())
    else {
        return id;
    };
    let v: Vec<f32> = t.split(|c| c == ',' || c == ';').filter_map(|x| x.trim().parse().ok()).collect();
    if v.len() != 9 {
        return id;
    }
    [[v[0], v[1], v[2]], [v[3], v[4], v[5]], [v[6], v[7], v[8]]]
}

/// How far the phone leans from level, in degrees (0 = upright or exactly
/// on its side), for the camera's level line. None with no accelerometer
/// file or when the phone lies flat
pub fn roll_deg() -> Option<f32> {
    static DIR: std::sync::OnceLock<Option<(std::path::PathBuf, [[f32; 3]; 3])>> = std::sync::OnceLock::new();
    let (dir, m) = DIR.get_or_init(|| accel_dir().map(|d| { let m = mount_matrix(&d); (d, m) })).as_ref()?;
    let (rx, ry, rz) = (read(dir, "x")?, read(dir, "y")?, read(dir, "z")?);
    let x = m[0][0] * rx + m[0][1] * ry + m[0][2] * rz;
    let y = m[1][0] * rx + m[1][1] * ry + m[1][2] * rz;
    let z = m[2][0] * rx + m[2][1] * ry + m[2][2] * rz;
    if (x * x + y * y).sqrt() < z.abs() * 0.5 {
        return None;
    }
    let roll = x.atan2(y).to_degrees();
    Some((roll + 45.0).rem_euclid(90.0) - 45.0)
}

/// roll_deg() without waiting: the last reading, made by a thread of its own.
/// Each accelerometer read sleeps in the driver (st_accel wakes the sensor
/// and waits for a sample): three reads four times a second on the
/// interface thread held the camera preview to 2 frames a second (13/12).
/// The thread reads while it is asked, and stops two seconds after the last
/// question. None until the first reading, or as roll_deg()
pub fn roll_deg_cached() -> Option<f32> {
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
    static LAST: AtomicU32 = AtomicU32::new(u32::MAX);
    static ASKED: AtomicU64 = AtomicU64::new(0);
    static RUNNING: AtomicBool = AtomicBool::new(false);
    fn now_ms() -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
    }
    ASKED.store(now_ms(), Ordering::Relaxed);
    if !RUNNING.swap(true, Ordering::AcqRel) {
        std::thread::Builder::new()
            .name("level".into())
            .spawn(|| {
                while now_ms().saturating_sub(ASKED.load(Ordering::Relaxed)) < 2000 {
                    let v = roll_deg().map(f32::to_bits).unwrap_or(u32::MAX);
                    LAST.store(v, Ordering::Relaxed);
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
                LAST.store(u32::MAX, Ordering::Relaxed);
                RUNNING.store(false, Ordering::Release);
            })
            .ok();
    }
    let v = LAST.load(Ordering::Relaxed);
    (v != u32::MAX).then(|| f32::from_bits(v))
}

/// How the phone is held, from one reading: None when flat or unsure
fn orientation(x: f32, y: f32, z: f32) -> Option<u32> {
    let (ax, ay) = (x.abs(), y.abs());
    // flat on the table: nothing to decide
    if ax.max(ay) < z.abs() * 0.55 {
        return None;
    }
    if ax > ay * 1.6 {
        // x > 0 is the top to the left.
        // A device whose matrix gives the true Android frame (the Galaxy Tab A
        // 10.1) sets NOXEN_ROTATE_SWAP=1 for the other way round
        static SWAP: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let swap = *SWAP.get_or_init(|| std::env::var("NOXEN_ROTATE_SWAP").is_ok_and(|v| v == "1"));
        return Some(if (x > 0.0) != swap { 270 } else { 90 });
    }
    if ay > ax * 1.6 {
        // upside down stays upright, like Android
        return Some(0);
    }
    None
}

/// The same answer three times in a row counts
fn settle(o: Option<u32>, last: &mut Option<u32>, same: &mut u32) {
    if o.is_some() && o == *last {
        *same += 1;
    } else {
        *same = 0;
    }
    *last = o;
    if let (Some(o), true) = (o, *same >= 2) {
        WANTED.store(o, Ordering::Relaxed);
    }
}

/// The accelerometer behind iio-sensor-proxy (a DSP's sensors): it gives the
/// orientation itself. The claim is dropped while the screen is off, so the
/// DSP stops reading
#[cfg(unix)]
fn follow_proxy() {
    use crate::sensorproxy::{rotation, Conn, Val};
    eprintln!("rotate: accelerometer through iio-sensor-proxy");
    let (mut last, mut same) = (None, 0);
    let mut conn: Option<Conn> = None;
    let mut logged = 0;
    while RUNNING.load(Ordering::SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(200));
        if !SCREEN_ON.load(Ordering::Relaxed) {
            conn = None;
            continue;
        }
        if conn.is_none() {
            conn = Conn::system().and_then(|mut c| c.claim("Accelerometer").then_some(c));
            if conn.is_none() {
                std::thread::sleep(std::time::Duration::from_secs(2));
                continue;
            }
        }
        let Some(c) = conn.as_mut() else { continue };
        let o = match c.get("AccelerometerOrientation") {
            Some(Val::Str(s)) => {
                if logged < 5 && rotation(&s) != last {
                    eprintln!("rotate: proxy says {s}");
                    logged += 1;
                }
                rotation(&s)
            }
            Some(_) => None,
            None => {
                conn = None;
                continue;
            }
        };
        settle(o, &mut last, &mut same);
    }
}

/// Sensor thread: reads 5 times a second while auto-rotate is on and the
/// screen is on
fn start_sensor() {
    // no sensor (and no threads) in the browser demo
    if cfg!(target_arch = "wasm32") {
        return;
    }
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        // the driver is a module: at boot it can show up after the shell;
        // a DSP's sensors (iio-sensor-proxy) take longer still
        let mut tries = 0;
        let dir = loop {
            if let Some(d) = accel_dir() {
                break d;
            }
            #[cfg(unix)]
            if crate::sensorproxy::Conn::system()
                .and_then(|mut c| c.get("HasAccelerometer"))
                .is_some_and(|v| matches!(v, crate::sensorproxy::Val::Bool(true)))
            {
                follow_proxy();
                return;
            }
            tries += 1;
            let limit = if crate::sensorproxy::may_come() { 120 } else { 30 };
            if tries > limit || !RUNNING.load(Ordering::SeqCst) {
                eprintln!("rotate: no accelerometer");
                RUNNING.store(false, Ordering::SeqCst);
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        };
        let m = mount_matrix(&dir);
        eprintln!("rotate: accelerometer at {}, mount {:?}", dir.display(), m);
        let (mut last, mut same) = (None, 0);
        let mut logged = 0;
        while RUNNING.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(200));
            if !SCREEN_ON.load(Ordering::Relaxed) {
                continue;
            }
            let (Some(rx), Some(ry), Some(rz)) = (read(&dir, "x"), read(&dir, "y"), read(&dir, "z")) else { continue };
            // the chip sits turned on the board: the device tree's mount
            // matrix brings its axes to the phone's
            let x = m[0][0] * rx + m[0][1] * ry + m[0][2] * rz;
            let y = m[1][0] * rx + m[1][1] * ry + m[1][2] * rz;
            let z = m[2][0] * rx + m[2][1] * ry + m[2][2] * rz;
            let o = orientation(x, y, z);
            if logged < 5 && o.is_some() && o != last {
                eprintln!("rotate: x {x} y {y} z {z} -> {o:?}");
                logged += 1;
            }
            settle(o, &mut last, &mut same);
        }
    });
}

fn stop_sensor() {
    RUNNING.store(false, Ordering::SeqCst);
    WANTED.store(0, Ordering::Relaxed);
}

/// Turn the screen to `deg` with the animation
thread_local! {
    static TURN_TIMER: std::cell::RefCell<Option<slint::Timer>> = const { std::cell::RefCell::new(None) };
}

thread_local! {
    static TURNS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// How the new layout is pressed (across, down) to lie exactly over the old
/// screen once turned back. `ratio`: short side by long side
fn pressed(delta: i32, wide_now: bool, ratio: f32) -> (f32, f32) {
    if delta.abs() != 90 {
        (1.0, 1.0)
    } else if wide_now {
        (ratio, 1.0 / ratio)
    } else {
        (1.0 / ratio, ratio)
    }
}

fn turn(ui: &AppWindow, deg: u32) {
    let from = NOW.with(|n| n.replace(deg));
    if from == deg {
        return;
    }
    let mut delta = deg as i32 - from as i32;
    if delta > 180 {
        delta -= 360;
    }
    if delta < -180 {
        delta += 360;
    }
    let sh = ui.global::<Shell>();
    let anim = !ui.global::<crate::Theme>().get_lite();
    // the old screen, half its size, by the GPU (some 15 ms)
    #[cfg(feature = "native")]
    if anim && !sh.get_screen_off() {
        crate::ctl_wl::in_picture(ui);
        if let Some(i) = i_slint_renderer_skia::noxen_picture(ui.window(), 50) {
            sh.set_rot_old(i);
            sh.set_rot_under(true);
        }
    }
    let was = ui.window().size();
    #[cfg(feature = "device")]
    i_slint_backend_linuxkms::set_runtime_rotation(deg);
    sh.set_landscape(deg == 90 || deg == 270);
    // the new layout starts turned back and pressed into the place of the old
    // one, whose picture is over it: the first frame looks like the last. Then
    // both turn and take the new shape while the old one fades
    if anim {
        // while it turns the interface is drawn once into a layer and only
        // that picture is turned: smooth on a slow GPU
        sh.set_rotating(true);
        sh.set_rot_snap(true);
        sh.set_rot_from(-delta as f32);
        let (long, short) = (was.width.max(was.height).max(1) as f32, was.width.min(was.height).max(1) as f32);
        let (sx, sy) = pressed(delta, deg == 90 || deg == 270, short / long);
        sh.set_rot_sx(sx);
        sh.set_rot_sy(sy);
        // the turn starts once the new layout has been drawn into the layer.
        // That first frame takes 50 to 200 ms on the Tab A (a whole new
        // layout, 1200 x 1920): a fixed wait started the turn while it was
        // still being drawn and the turn began with a jump
        let f0 = crate::ctl_wl::FRAMES_DRAWN.load(std::sync::atomic::Ordering::Relaxed);
        let started = std::time::Instant::now();
        let w = ui.as_weak();
        let timer = slint::Timer::default();
        timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(8), move || {
            let drawn = crate::ctl_wl::FRAMES_DRAWN.load(std::sync::atomic::Ordering::Relaxed) > f0;
            if !drawn && started.elapsed() < std::time::Duration::from_millis(400) {
                return;
            }
            TURN_TIMER.with(|t| if let Some(t) = t.borrow().as_ref() { t.stop(); });
            let Some(ui) = w.upgrade() else { return };
            let sh = ui.global::<Shell>();
            sh.set_rot_snap(false);
            sh.set_rot_from(0.0);
            sh.set_rot_sx(1.0);
            sh.set_rot_sy(1.0);
            sh.set_rot_under(false);
            let w = ui.as_weak();
            // the turn's 420 ms, then the layer and the old picture go
            let turned = TURNS.with(|t| { t.set(t.get() + 1); t.get() });
            slint::Timer::single_shot(std::time::Duration::from_millis(460), move || {
                // turned again meanwhile: that turn ends it
                if TURNS.with(|t| t.get()) != turned || TURN_TIMER.with(|t| t.borrow().as_ref().is_some_and(|t| t.running())) {
                    return;
                }
                if let Some(ui) = w.upgrade() {
                    let sh = ui.global::<Shell>();
                    sh.set_rotating(false);
                    sh.set_rot_old(slint::Image::default());
                }
            });
        });
        TURN_TIMER.with(|t| *t.borrow_mut() = Some(timer));
    }
    ui.window().request_redraw();
    eprintln!("rotate: screen at {deg}°");
}

/// Everything turns with auto-rotate on: apps, home, shade and the lock
/// screen (tablets live on their side). Detox stays upright
fn allowed(ui: &AppWindow) -> bool {
    let sh = ui.global::<Shell>();
    !sh.get_screen_off() && !ui.global::<crate::DetoxG>().get_active()
        && matches!(sh.get_screen(), crate::ScreenId::Home | crate::ScreenId::Lock | crate::ScreenId::Switcher)
}

/// Turned by hand (the viewers' rotate button): wins over the sensor until
/// the app closes. u32::MAX = not set
static MANUAL: AtomicU32 = AtomicU32::new(u32::MAX);

/// Which way round: a hand's turn first, then what the app asks for (a game on
/// its side: either side, as the sensor says), then the sensor
fn wanted(ok: bool, manual: Option<u32>, app: Option<bool>, sensor: u32) -> u32 {
    match (ok, manual, app) {
        (false, ..) => 0,
        (_, Some(m), _) => m,
        (_, _, Some(true)) => if sensor == 270 { 270 } else { 90 },
        (_, _, Some(false)) => 0,
        _ => sensor,
    }
}

/// Called often on the UI thread: follow the sensor when allowed
fn tick() {
    let Some(ui) = ui_handle() else { return };
    let on = ui.global::<Sys>().get_auto_rotate();
    SCREEN_ON.store(!ui.global::<Shell>().get_screen_off(), Ordering::Relaxed);
    let ok = allowed(&ui);
    let manual = MANUAL.load(Ordering::Relaxed);
    if manual != u32::MAX && !ok {
        // the app closed: upright again, the hand turn is over
        MANUAL.store(u32::MAX, Ordering::Relaxed);
    }
    let sensor = if on { WANTED.load(Ordering::Relaxed) } else { 0 };
    let g = ui.global::<Shell>();
    let app = if g.get_wl_app() && g.get_app_open() { crate::ctl_wl::way() } else { None };
    let want = wanted(ok, (manual != u32::MAX).then_some(manual), app, sensor);
    if !on && want == 0 && (manual == u32::MAX || !ok) && !crate::ctl_wl::any_way() {
        TIMER.with(|t| *t.borrow_mut() = None);
    }
    turn(&ui, want);
}

/// Degrees the interface is turned now (0, 90, 270)
pub fn current() -> u32 {
    NOW.with(|n| n.get())
}

/// The rotate button: portrait to landscape and back, whatever the sensor says
pub fn rotate_by_hand(ui: &AppWindow) {
    let now = NOW.with(|n| n.get());
    let next = if now == 0 { 90 } else { 0 };
    MANUAL.store(next, Ordering::Relaxed);
    turn(ui, next);
    watch();
}

/// The tick that ends a turn when the app closes, also with auto-rotate off
pub fn watch() {
    TIMER.with(|t| {
        let mut t = t.borrow_mut();
        if t.is_none() {
            let timer = slint::Timer::default();
            timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(150), tick);
            *t = Some(timer);
        }
    });
}

/// The test file's `turn 0`, `turn 90`, `turn 270`; anything else: the sensor again
pub fn test_turn(deg: Option<u32>) {
    MANUAL.store(deg.unwrap_or(u32::MAX), Ordering::Relaxed);
}

/// Switch auto-rotate on or off (quick settings tile, Display settings)
pub fn set(ui: &AppWindow, on: bool) {
    ui.global::<Sys>().set_auto_rotate(on);
    remember("autorotate", if on { "1" } else { "0" }.into());
    apply(ui, on);
    if let Some(st) = shared() {
        if let Ok(s) = st.try_borrow() {
            crate::controller::push_toggles(ui, &s);
        }
    }
}

/// At start and on change: the sensor runs only while auto-rotate is on
pub fn apply(ui: &AppWindow, on: bool) {
    if on {
        start_sensor();
    } else {
        stop_sensor();
    }
    TIMER.with(|t| {
        let mut t = t.borrow_mut();
        if on {
            let timer = slint::Timer::default();
            timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(150), tick);
            *t = Some(timer);
        } else {
            *t = None;
        }
    });
    if !on {
        turn(ui, 0);
    }
}

#[cfg(test)]
mod tests {
    /// Pressed, then turned a quarter: the new layout lies exactly over the
    /// screen, whichever way it was held
    #[test]
    fn an_app_can_ask_for_its_side() {
        use super::wanted;
        assert_eq!(wanted(true, None, Some(true), 0), 90);
        assert_eq!(wanted(true, None, Some(true), 270), 270);
        assert_eq!(wanted(true, None, Some(false), 90), 0);
        assert_eq!(wanted(true, None, None, 90), 90);
        assert_eq!(wanted(true, Some(0), Some(true), 90), 0);
        assert_eq!(wanted(false, None, Some(true), 90), 0);
    }

    #[test]
    fn a_turn_starts_over_the_old_screen() {
        for (delta, w, h) in [(90, 1920.0f32, 1200.0f32), (-90, 1200.0, 1920.0)] {
            let (sx, sy) = super::pressed(delta, w > h, 1200.0 / 1920.0);
            assert!((w * sx - h).abs() < 0.01 && (h * sy - w).abs() < 0.01);
        }
        assert_eq!(super::pressed(180, true, 0.6), (1.0, 1.0));
    }
}
