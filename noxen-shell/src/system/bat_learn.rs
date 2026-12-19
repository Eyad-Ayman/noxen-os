//! Battery health measured by NOXEN OS itself, for gauges that report the
//! design capacity but not what the battery holds now (the SM-T585's
//! sm5703 reports charge_full_design only, and its charge_now is just the
//! percentage times the design capacity).
//!
//! While the tablet charges, the current going into the battery is added
//! up between two percentages. A charge of 30 points or more with no gap
//! (the tablet asleep, the charger pulled) gives one measure of the whole
//! capacity: mAh added x 100 / points gained. The last five measures are
//! kept and their middle one is shown, so one odd charge does not move it.
//! Nothing runs while the battery is not charging except one look a
//! minute at the charger state.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MIN_POINTS: f64 = 30.0;

/// The measured capacity in mAh and how many charges it comes from
pub static LEARNED: Mutex<Option<(f64, usize)>> = Mutex::new(None);
/// mAh put into the battery since the measuring started (cycles = this / design)
pub static CHARGED: Mutex<f64> = Mutex::new(0.0);
/// a charge being measured: points at the start, mAh added so far
pub static SESSION: Mutex<Option<(f64, f64)>> = Mutex::new(None);

fn state_file() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".local/state/noxen-battery"))
}

fn battery_dir() -> Option<PathBuf> {
    std::fs::read_dir("/sys/class/power_supply").ok()?.flatten().map(|e| e.path()).find(|p| {
        std::fs::read_to_string(p.join("type")).map(|t| t.trim() == "Battery").unwrap_or(false)
            && p.join("current_now").exists()
            && p.join("capacity").exists()
    })
}

fn read(d: &std::path::Path, f: &str) -> Option<f64> {
    std::fs::read_to_string(d.join(f)).ok()?.trim().parse().ok()
}

fn load() -> Vec<f64> {
    let Some(p) = state_file() else { return Vec::new() };
    let t = std::fs::read_to_string(p).unwrap_or_default();
    let mut list = Vec::new();
    for l in t.lines() {
        if let Some(v) = l.strip_prefix("charged ") {
            *CHARGED.lock().unwrap_or_else(|e| e.into_inner()) = v.trim().parse().unwrap_or(0.0);
        } else if let Ok(v) = l.trim().parse::<f64>() {
            list.push(v);
        }
    }
    list
}

fn save(list: &[f64]) {
    let Some(p) = state_file() else { return };
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let charged = *CHARGED.lock().unwrap_or_else(|e| e.into_inner());
    let mut t = format!("charged {charged:.0}\n");
    for v in list {
        t.push_str(&format!("{v:.0}\n"));
    }
    let _ = std::fs::write(p, t);
}

fn publish(list: &[f64]) {
    let mut v = list.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    *LEARNED.lock().unwrap_or_else(|e| e.into_inner()) = v.get(v.len() / 2).map(|m| (*m, v.len()));
}

/// Starts the measuring thread (once)
pub fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("bat-learn".into()).spawn(run);
    });
}

fn run() {
    let Some(dir) = battery_dir() else { return };
    let design = read(&dir, "charge_full_design").map(|v| v / 1000.0).filter(|v| *v > 500.0);
    let mut list = load();
    publish(&list);
    // (points at the start, mAh so far, last sample time)
    let mut cur: Option<(f64, f64, Instant)> = None;
    let mut saved_charged = *CHARGED.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let charging = std::fs::read_to_string(dir.join("status")).map(|s| s.trim() == "Charging").unwrap_or(false);
        let pct = read(&dir, "capacity");
        if !charging || pct.is_none() {
            // the charge ended: a long enough one is a measure
            if let (Some((p0, mah, _)), Some(p1)) = (cur.take(), pct) {
                finish(&mut list, p0, p1, mah, design);
            }
            *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = None;
            std::thread::sleep(Duration::from_secs(60));
            continue;
        }
        let pct = pct.unwrap_or(0.0);
        let now = Instant::now();
        // the current into the battery, µA (positive while charging here)
        let ma = read(&dir, "current_now").map(|v| v.abs() / 1000.0).unwrap_or(0.0);
        match cur.as_mut() {
            Some((_, mah, t)) => {
                let dt = now.duration_since(*t).as_secs_f64();
                if dt > 45.0 {
                    // a gap (asleep): this charge cannot be measured any more
                    cur = Some((pct, 0.0, now));
                } else {
                    *mah += ma * dt / 3600.0;
                    *t = now;
                    let mut c = CHARGED.lock().unwrap_or_else(|e| e.into_inner());
                    *c += ma * dt / 3600.0;
                }
            }
            None => cur = Some((pct, 0.0, now)),
        }
        if let Some((p0, mah, _)) = cur {
            *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = Some((p0, mah));
            // full: measure now
            if pct >= 100.0 {
                finish(&mut list, p0, pct, mah, design);
                cur = Some((pct, 0.0, now));
            }
        }
        let charged = *CHARGED.lock().unwrap_or_else(|e| e.into_inner());
        if charged - saved_charged > 50.0 {
            saved_charged = charged;
            save(&list);
        }
        std::thread::sleep(Duration::from_secs(20));
    }
}

fn finish(list: &mut Vec<f64>, p0: f64, p1: f64, mah: f64, design: Option<f64>) {
    let points = p1 - p0;
    if points < MIN_POINTS || mah <= 0.0 {
        return;
    }
    let full = mah * 100.0 / points;
    // a measure far off the design (a broken reading) is not kept
    if let Some(d) = design {
        if full < d * 0.3 || full > d * 1.3 {
            return;
        }
    }
    list.push(full);
    if list.len() > 5 {
        list.remove(0);
    }
    publish(list);
    save(list);
}

/// Health in % of the design capacity, with the design in mAh
pub fn health() -> Option<(i32, f64, usize)> {
    let (full, n) = (*LEARNED.lock().ok()?)?;
    let design = read(&battery_dir()?, "charge_full_design")? / 1000.0;
    (design > 0.0).then(|| (((full / design) * 100.0).round().clamp(1.0, 100.0) as i32, full, n))
}

/// Full charges' worth put into the battery since measuring started
pub fn cycles() -> Option<f64> {
    let design = read(&battery_dir()?, "charge_full_design")? / 1000.0;
    let c = *CHARGED.lock().ok()?;
    (design > 0.0).then(|| c / design)
}

/// A charge being measured: the points it started at
pub fn measuring() -> Option<f64> {
    SESSION.lock().ok()?.map(|s| s.0)
}
