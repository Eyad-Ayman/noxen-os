//! Lettura e controllo dell'hardware via sysfs/procfs. Tutto best effort:
//! sul PC di sviluppo i file mancano e si torna ai valori di riserva.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn read_trim(p: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(p).ok().map(|s| s.trim_matches(|c: char| c.is_whitespace() || c == '\0').to_string())
}

fn class_dirs(class: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(format!("/sys/class/{class}"))
        .map(|it| it.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// A charger or a computer on the cable (full or not)
pub fn on_cable() -> bool {
    class_dirs("power_supply").iter().any(|d| {
        read_trim(d.join("online")).as_deref() == Some("1") && read_trim(d.join("type")).as_deref() != Some("Battery")
    })
}

/// (percentuale, in carica)
pub fn battery() -> Option<(i32, bool)> {
    for d in class_dirs("power_supply") {
        if read_trim(d.join("type")).as_deref() == Some("Battery") {
            if let Some(cap) = read_trim(d.join("capacity")).and_then(|c| c.parse().ok()) {
                let charging = read_trim(d.join("status")).as_deref() == Some("Charging");
                return Some((cap, charging));
            }
        }
    }
    None
}

/// What the battery holds when new (SM-T585)
const BATTERY_MAH: f64 = 7300.0;

/// Is a charger cable connected? Cheap sysfs read, for the fast cable watcher
pub fn charger_online() -> Option<bool> {
    let dirs = class_dirs("power_supply");
    let mut seen = false;
    for d in &dirs {
        if read_trim(d.join("type")).as_deref() == Some("Battery") {
            continue;
        }
        if let Some(v) = read_trim(d.join("online")) {
            seen = true;
            if v == "1" {
                return Some(true);
            }
        }
    }
    seen.then_some(false)
}

/// Battery voltage in mV, from the tablet's own fuel gauge
pub fn vbat_mv() -> Option<i32> {
    class_dirs("power_supply")
        .iter()
        .filter(|d| read_trim(d.join("type")).as_deref() == Some("Battery"))
        .find_map(|d| read_trim(d.join("voltage_now"))?.parse::<i64>().ok())
        .map(|uv| (uv / 1000) as i32)
        .filter(|mv| (2500..5000).contains(mv))
}

/// Battery numbers for Settings > Battery. Charge and current come from the
/// PMIC gauge when it answers; health and cycles from the battery driver when
/// it has them, otherwise cycles are counted by NOXEN OS itself
#[derive(Clone, Default, Debug)]
pub struct PowerInfo {
    /// charge left in mAh (gauge), None without a current sensor
    pub mah: Option<f64>,
    /// average current in mA over the last minutes, positive = draining
    pub ma: Option<f64>,
    pub capacity_mah: f64,
    pub health: Option<i32>,
    pub cycles: Option<f64>,
    /// true: counted by NOXEN OS (the battery does not report them)
    pub cycles_counted: bool,
}

pub fn power_info() -> PowerInfo {
    let mut info = PowerInfo { capacity_mah: BATTERY_MAH, ..Default::default() };
    for d in class_dirs("power_supply") {
        if read_trim(d.join("type")).as_deref() != Some("Battery") {
            continue;
        }
        let num = |f: &str| read_trim(d.join(f)).and_then(|v| v.parse::<f64>().ok());
        if let (Some(full), Some(design)) = (num("charge_full").or(num("energy_full")), num("charge_full_design").or(num("energy_full_design"))) {
            if design > 0.0 {
                info.health = Some(((full / design) * 100.0).round().clamp(1.0, 100.0) as i32);
            }
        }
        if let Some(c) = num("cycle_count").filter(|c| *c > 0.0) {
            info.cycles = Some(c);
            info.cycles_counted = false;
        }
    }
    info
}

/// CPU and graphics clocks, cores, swap: Settings > System
#[derive(Clone, Default, Debug)]
pub struct ClockInfo {
    pub cores_online: usize,
    pub cores_total: usize,
    pub cpu_mhz: i32,
    pub cpu_max_mhz: i32,
    pub gpu_mhz: Option<i32>,
    pub gpu_max_mhz: Option<i32>,
    pub swap_used_mb: i32,
    pub swap_total_mb: i32,
}

fn cpu_list_count(s: &str) -> usize {
    s.trim()
        .split(',')
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('-') {
            Some((a, b)) => b.parse::<usize>().unwrap_or(0).saturating_sub(a.parse::<usize>().unwrap_or(0)) + 1,
            None => 1,
        })
        .sum()
}

fn gpu_dir() -> Option<PathBuf> {
    for d in class_dirs("devfreq") {
        let name = read_trim(d.join("name")).unwrap_or_default().to_lowercase() + &d.to_string_lossy().to_lowercase();
        if name.contains("gpu") || name.contains("kgsl") || name.contains("adreno") {
            return Some(d);
        }
    }
    None
}

pub fn clock_info() -> ClockInfo {
    let cpu = Path::new("/sys/devices/system/cpu");
    let online = read_trim(cpu.join("online")).map(|s| cpu_list_count(&s)).unwrap_or(1);
    let total = read_trim(cpu.join("present")).map(|s| cpu_list_count(&s)).unwrap_or(online).max(online);
    let khz = |p: PathBuf| read_trim(p).and_then(|v| v.parse::<i64>().ok());
    let mut cur = 0i64;
    for i in 0..total {
        if let Some(f) = khz(cpu.join(format!("cpu{i}/cpufreq/scaling_cur_freq"))) {
            cur = cur.max(f);
        }
    }
    let max = (0..total).filter_map(|i| khz(cpu.join(format!("cpu{i}/cpufreq/scaling_max_freq")))).max().unwrap_or(0);
    let (gpu_mhz, gpu_max_mhz) = match gpu_dir() {
        Some(d) => (khz(d.join("cur_freq")).map(|h| (h / 1_000_000) as i32), khz(d.join("max_freq")).map(|h| (h / 1_000_000) as i32)),
        None => {
            let k = Path::new("/sys/class/kgsl/kgsl-3d0");
            (khz(k.join("gpuclk")).map(|h| (h / 1_000_000) as i32), khz(k.join("max_gpuclk")).map(|h| (h / 1_000_000) as i32))
        }
    };
    let info = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let field = |name: &str| -> i64 { info.lines().find(|l| l.starts_with(name)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse().ok()).unwrap_or(0) };
    let (st, sf) = (field("SwapTotal:"), field("SwapFree:"));
    ClockInfo {
        cores_online: online,
        cores_total: total,
        cpu_mhz: (cur / 1000) as i32,
        cpu_max_mhz: (max / 1000) as i32,
        gpu_mhz,
        gpu_max_mhz,
        swap_used_mb: ((st - sf) / 1024) as i32,
        swap_total_mb: (st / 1024) as i32,
    }
}

/// Battery Saver as the system has it (the helper keeps this flag)
pub fn saver_on() -> bool {
    Path::new("/var/lib/noxen/saver").exists()
}

/// (usata MB, totale MB)
pub fn memory() -> (i32, i32) {
    let info = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let field = |name: &str| -> i64 {
        info.lines()
            .find(|l| l.starts_with(name))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    };
    let total = field("MemTotal:");
    let avail = field("MemAvailable:");
    (((total - avail) / 1024) as i32, (total / 1024) as i32)
}

pub fn model() -> String {
    read_trim("/proc/device-tree/model").unwrap_or_else(|| "Development PC".into())
}

pub fn kernel() -> String {
    read_trim("/proc/sys/kernel/osrelease").unwrap_or_default()
}

/// A real sound card (not just the dummy/none): /proc/asound/cards lists it
pub fn has_audio() -> bool {
    fs::read_to_string("/proc/asound/cards").map(|c| c.lines().any(|l| l.contains('[') && !l.contains("Dummy"))).unwrap_or(false)
}

/// Industrial I/O sensors by what they measure (in_illuminance, in_accel...)
fn iio_has(prefix: &str) -> bool {
    fs::read_dir("/sys/bus/iio/devices")
        .map(|d| d.flatten().any(|e| fs::read_dir(e.path()).map(|f| f.flatten().any(|x| x.file_name().to_string_lossy().starts_with(prefix))).unwrap_or(false)))
        .unwrap_or(false)
}

/// In sysfs (IIO) or behind iio-sensor-proxy (a DSP's sensors)
pub fn has_light_sensor() -> bool {
    iio_has("in_illuminance") || crate::sensorproxy::has("HasAmbientLight")
}

pub fn has_accelerometer() -> bool {
    iio_has("in_accel") || crate::sensorproxy::has("HasAccelerometer")
}

/// A GNSS receiver the kernel exposes
pub fn has_gps() -> bool {
    fs::read_dir("/dev").map(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("gnss"))).unwrap_or(false)
}

pub fn has_backlight() -> bool {
    backlight_dir().is_some()
}

fn backlight_dir() -> Option<PathBuf> {
    class_dirs("backlight").into_iter().next()
}

pub fn brightness() -> Option<f32> {
    let d = backlight_dir()?;
    let cur: f32 = read_trim(d.join("brightness"))?.parse().ok()?;
    let max: f32 = read_trim(d.join("max_brightness"))?.parse().ok()?;
    Some(if max > 0.0 { cur / max } else { 1.0 })
}

/// Whether the panel's light is on (yes where it can't be read)
pub fn screen_lit() -> bool {
    backlight_dir().and_then(|d| read_trim(d.join("bl_power"))).map(|v| v == "0").unwrap_or(true)
}

/// Spegne o riaccende il pannello (bl_power: 0 acceso, 4 spento)
pub fn set_screen(on: bool) {
    if let Some(d) = backlight_dir() {
        let _ = fs::write(d.join("bl_power"), if on { "0" } else { "4" });
    }
    set_key_lights(on);
}

/// The light of the hardware keys (capacitive Menu and Back beside Home,
/// a keyboard backlight) follows the screen
pub fn set_key_lights(on: bool) {
    for d in class_dirs("leds") {
        let n = d.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
        if n.contains("touchkey") || n.contains("button-backlight") || n.ends_with("kbd_backlight") {
            let max = read_trim(d.join("max_brightness")).unwrap_or_else(|| "1".into());
            let _ = fs::write(d.join("brightness"), if on { max } else { "0".into() });
        }
    }
}

/// Writing the backlight can wait for the panel (about 16 ms a write on the
/// SM-T585's DSI panel, 12/12): done on a thread of its own, the latest value
/// only, so the brightness slider and the animations around it stay smooth
pub fn set_brightness(v: f32) {
    use std::sync::{Condvar, Mutex, OnceLock};
    static BL: OnceLock<Option<(PathBuf, f32, std::sync::Arc<(Mutex<Option<i64>>, Condvar)>)>> = OnceLock::new();
    let bl = BL.get_or_init(|| {
        let d = backlight_dir()?;
        let max = read_trim(d.join("max_brightness")).and_then(|m| m.parse::<f32>().ok())?;
        let q = std::sync::Arc::new((Mutex::new(None::<i64>), Condvar::new()));
        let (q2, path) = (q.clone(), d.join("brightness"));
        let spawned = std::thread::Builder::new().name("backlight".into()).spawn(move || {
            let mut last = read_trim(&path).and_then(|c| c.parse::<i64>().ok());
            loop {
                let val = {
                    let mut g = q2.0.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        if let Some(v) = g.take() {
                            break v;
                        }
                        g = q2.1.wait(g).unwrap_or_else(|e| e.into_inner());
                    }
                };
                if last != Some(val) {
                    let _ = fs::write(&path, val.to_string());
                    last = Some(val);
                }
            }
        });
        spawned.ok()?;
        Some((d, max, q))
    });
    if let Some((_, max, q)) = bl {
        let val = ((v.clamp(0.02, 1.0)) * max).round() as i64;
        *q.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(val);
        q.1.notify_one();
    }
}

fn torch_dir() -> Option<PathBuf> {
    class_dirs("leds").into_iter().find(|d| {
        let n = d.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
        n.contains("torch") || n.contains("flash")
    })
}

pub fn set_torch(on: bool) {
    if let Some(d) = torch_dir() {
        let max = read_trim(d.join("max_brightness")).unwrap_or_else(|| "1".into());
        let _ = fs::write(d.join("brightness"), if on { max } else { "0".into() });
    }
}

/// Esegue un comando ignorando gli errori (manca sul PC, fallisce senza permessi)
pub fn run(cmd: &str, args: &[&str]) -> bool {
    Command::new(cmd).args(args).status().map(|s| s.success()).unwrap_or(false)
}

/// Azioni che richiedono root: passano dall'helper con regola doas
pub fn helper(args: &[&str]) -> bool {
    let mut full = vec!["/usr/libexec/noxen/noxen-helper"];
    full.extend_from_slice(args);
    run("doas", &full)
}

/// A marker file of NOXEN OS in /var/lib/noxen, set or cleared. The shell
/// is a normal user and that folder is root's: the helper does it (only the
/// few names it knows)
pub fn flag(name: &str, on: bool) -> bool {
    let p = Path::new("/var/lib/noxen").join(name);
    let direct = if on { fs::write(&p, b"1").is_ok() } else { !p.exists() || fs::remove_file(&p).is_ok() };
    direct || helper(&["flag", if on { "set" } else { "clear" }, name])
}

/// A tablet (the shorter side of the screen is 600 px or more at the default
/// display size): texts say "tablet" where they said "phone"
pub static TABLET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// "phone" or "tablet": what this device is called in texts
pub fn dev_word() -> &'static str {
    if TABLET.load(std::sync::atomic::Ordering::Relaxed) { "tablet" } else { "phone" }
}

/// dev_word in the current language, for the interface's sentences built
/// around it ("Restart the " + word). "Phone" and "Tablet" are the words the
/// translations hold (the lower-case ones are not collected); a language
/// that has no word for it keeps the English one
pub fn dev_word_tr() -> String {
    let (w, t) = if TABLET.load(std::sync::atomic::Ordering::Relaxed) { ("Tablet", crate::i18n::tr("Tablet")) } else { ("Phone", crate::i18n::tr("Phone")) };
    if t == w {
        return dev_word().to_string();
    }
    let mut c = t.chars();
    c.next().map(|f| f.to_lowercase().chain(c).collect()).unwrap_or_default()
}

/// A text written for a phone, as it reads on this device. Only the word
/// for the device itself changes: the Phone app, headphones
/// and phone numbers stay
pub fn dev_text(t: &str) -> String {
    if !TABLET.load(std::sync::atomic::Ordering::Relaxed) || !t.contains("phone") {
        return t.to_string();
    }
    let mut out = String::with_capacity(t.len() + 8);
    let mut rest = t;
    while let Some(i) = rest.find("phone") {
        let before = rest[..i].chars().last();
        let after = &rest[i + 5..];
        let own = before.map_or(true, |c| !c.is_alphanumeric())
            && !after.starts_with(" number") && !after.starts_with('s') && !after.chars().next().is_some_and(|c| c.is_alphanumeric());
        out.push_str(&rest[..i]);
        out.push_str(if own { "tablet" } else { "phone" });
        rest = after;
    }
    out.push_str(rest);
    out
}

/// dev_text for the fixed texts in the code: the changed text is kept, so
/// it can be handed out like the text it replaces
pub fn dev_str(t: &'static str) -> &'static str {
    if !TABLET.load(std::sync::atomic::Ordering::Relaxed) || !t.contains("phone") {
        return t;
    }
    static KEPT: std::sync::Mutex<Vec<(&'static str, &'static str)>> = std::sync::Mutex::new(Vec::new());
    let mut k = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, v)) = k.iter().find(|(a, _)| *a == t) {
        return v;
    }
    let v: &'static str = Box::leak(dev_text(t).into_boxed_str());
    k.push((t, v));
    v
}

/// The helper's output (Android queries): None when it failed
pub fn helper_out(args: &[&str]) -> Option<String> {
    let mut full = vec!["/usr/libexec/noxen/noxen-helper"];
    full.extend_from_slice(args);
    let o = Command::new("doas").args(&full).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

pub fn radio(kind: &str, on: bool) {
    // NetworkManager per wifi e dati, rfkill per il bluetooth
    match kind {
        // off the UI thread: NetworkManager can take seconds to answer
        "wifi" => {
            std::thread::spawn(move || {
                run("nmcli", &["radio", "wifi", if on { "on" } else { "off" }]);
                if on {
                    wifi_autoconnect();
                }
            });
        }
        "wwan" => {
            std::thread::spawn(move || {
                run("nmcli", &["radio", "wwan", if on { "on" } else { "off" }]);
                if on {
                    // the mobile connection with the operator's APN, made once
                    crate::modem::ensure_data_connection();
                    run("nmcli", &["connection", "up", "Mobile data"]);
                }
            });
        }
        "bluetooth" => {
            // through the helper (root): rfkill and the BlueZ adapter power
            let on = on;
            std::thread::spawn(move || {
                helper(&["bt", if on { "on" } else { "off" }]);
            });
        }
        "all" => {
            // airplane mode: rfkill needs root, as for Bluetooth
            let on = on;
            std::thread::spawn(move || {
                helper(&["airplane", if on { "off" } else { "on" }]);
            });
        }
        _ => {}
    }
}

/// A wireless network interface exists (driver and firmware loaded)
/// Associated to a network: a wireless interface that is up with carrier
pub fn wifi_connected() -> bool {
    class_dirs("net").iter().any(|d| {
        (d.join("wireless").exists() || d.join("phy80211").exists())
            && std::fs::read_to_string(d.join("operstate")).map(|v| v.trim() == "up").unwrap_or(false)
            && std::fs::read_to_string(d.join("carrier")).map(|v| v.trim() == "1").unwrap_or(false)
    })
}

/// Signal bars 1..4 of the connected Wi-Fi network: the kernel's
/// /proc/net/wireless level (dBm), else NetworkManager's 0..100 signal
pub fn wifi_level() -> i32 {
    if let Ok(t) = std::fs::read_to_string("/proc/net/wireless") {
        for l in t.lines().skip(2) {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() > 3 && f[0].starts_with("wlan") {
                if let Ok(dbm) = f[3].trim_end_matches('.').parse::<f32>() {
                    if dbm < 0.0 && dbm > -110.0 {
                        return if dbm >= -55.0 { 4 } else if dbm >= -65.0 { 3 } else if dbm >= -75.0 { 2 } else { 1 };
                    }
                }
            }
        }
    }
    // nmcli is slow to start (D-Bus): ask at most every 30 s, keep the answer
    use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    static LEVEL: AtomicI32 = AtomicI32::new(3);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if now.saturating_sub(LAST.load(Ordering::Relaxed)) < 30 {
        return LEVEL.load(Ordering::Relaxed);
    }
    LAST.store(now, Ordering::Relaxed);
    let out = Command::new("nmcli").args(["-t", "-f", "IN-USE,SIGNAL", "device", "wifi", "list", "--rescan", "no"]).output();
    if let Ok(o) = out {
        for l in String::from_utf8_lossy(&o.stdout).lines() {
            if let Some(v) = l.strip_prefix("*:").and_then(|v| v.trim().parse::<i32>().ok()) {
                let lv = if v >= 75 { 4 } else if v >= 50 { 3 } else if v >= 25 { 2 } else { 1 };
                LEVEL.store(lv, Ordering::Relaxed);
                return lv;
            }
        }
    }
    LEVEL.load(Ordering::Relaxed)
}

/// Swap split in MB: (compressed RAM used, its size, swap files used, their size)
pub fn swap_parts() -> (i64, i64, i64, i64) {
    let mut v = (0, 0, 0, 0);
    for l in fs::read_to_string("/proc/swaps").unwrap_or_default().lines().skip(1) {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 4 {
            continue;
        }
        let size = f[2].parse::<i64>().unwrap_or(0) / 1024;
        let used = f[3].parse::<i64>().unwrap_or(0) / 1024;
        if f[0].contains("zram") {
            v.0 += used;
            v.1 += size;
        } else {
            v.2 += used;
            v.3 += size;
        }
    }
    v
}

pub fn has_wifi() -> bool {
    class_dirs("net").iter().any(|d| d.join("wireless").exists() || d.join("phy80211").exists())
}

/// A mobile data interface exists
/// A Bluetooth device connected: the kernel lists each link as hci0:N
pub fn bt_connected() -> bool {
    std::fs::read_dir("/sys/class/bluetooth")
        .map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().contains(':')))
        .unwrap_or(false)
}

pub fn has_cell() -> bool {
    class_dirs("net").iter().any(|d| {
        let n = d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        n.starts_with("rmnet") || n.starts_with("wwan")
    })
}

/// One line with what the phone is really doing: cores, clock, load, power and network devices
pub fn diag_line(shell_cpu: Option<f32>) -> String {
    let online = read_trim("/sys/devices/system/cpu/online").unwrap_or_else(|| "?".into());
    let khz = |f: &str| read_trim(format!("/sys/devices/system/cpu/cpu0/cpufreq/{f}")).and_then(|v| v.parse::<u64>().ok()).map(|k| k / 1000);
    let mhz = match khz("scaling_cur_freq") {
        Some(c) => format!("{c}/{} MHz {}", khz("cpuinfo_max_freq").unwrap_or(0),
            read_trim("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor").unwrap_or_default()),
        None => "no cpufreq".into(),
    };
    let load = read_trim("/proc/loadavg").map(|l| l.split_whitespace().take(3).collect::<Vec<_>>().join(" ")).unwrap_or_default();
    let names = |c: &str| class_dirs(c).iter().filter_map(|d| d.file_name().map(|n| n.to_string_lossy().to_string())).collect::<Vec<_>>().join(",");
    let shell = shell_cpu.map(|c| format!(" | shell {c:.0}%")).unwrap_or_default();
    format!(
        "{} | sound [{}] | cpu {online} {mhz} | load {load}{shell} | {} | power [{}] vbat {} | net [{}] | rproc [{}] | input [{}]",
        usb_diag(),
        fs::read_to_string("/proc/asound/cards").map(|c| c.lines().filter(|l| l.contains('[')).map(|l| l.trim().to_string()).collect::<Vec<_>>().join(",")).unwrap_or_else(|_| "no ALSA".into()),
        std::env::var("SLINT_BACKEND").unwrap_or_default(),
        class_dirs("power_supply")
            .iter()
            .map(|d| {
                let n = d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let st = read_trim(d.join("status")).unwrap_or_default();
                let on = read_trim(d.join("online")).unwrap_or_default();
                format!("{}{}{}", n, if st.is_empty() { String::new() } else { format!(":{st}") }, if on.is_empty() { String::new() } else { format!(":on{on}") })
            })
            .collect::<Vec<_>>()
            .join(","),
        vbat_mv().map(|v| format!("{v}mV")).unwrap_or_else(|| "?".into()),
        names("net"),
        names("remoteproc"),
        class_dirs("input").iter().filter_map(|d| read_trim(d.join("name"))).collect::<Vec<_>>().join(","),
    )
}

/// USB gadget state: controller, its state, and which gadget is bound to it
fn usb_diag() -> String {
    let udc = class_dirs("udc")
        .iter()
        .map(|d| format!("{}={}", d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), read_trim(d.join("state")).unwrap_or_default()))
        .collect::<Vec<_>>()
        .join(",");
    let bound = fs::read_dir("/sys/kernel/config/usb_gadget")
        .map(|it| it.flatten().filter_map(|g| read_trim(g.path().join("UDC")).map(|u| format!("{}:{}", g.file_name().to_string_lossy(), u))).collect::<Vec<_>>().join(","))
        .unwrap_or_else(|_| "no configfs".into());
    let usbin = charger_online().map(|v| v as u8).unwrap_or(0);
    format!("usb udc[{udc}] gadget[{bound}] vbus {usbin}")
}

/// Total CPU ticks used by this process (utime + stime)
/// CPU use per thread of this process since the last call: "name:tid 45%, ..."
pub fn thread_cpu() -> String {
    use std::collections::HashMap;
    static PREV: std::sync::Mutex<Option<(web_time::Instant, HashMap<String, u64>)>> = std::sync::Mutex::new(None);
    let mut now_map = HashMap::new();
    if let Ok(rd) = fs::read_dir("/proc/self/task") {
        for e in rd.flatten() {
            let tid = e.file_name().to_string_lossy().to_string();
            let Ok(st) = fs::read_to_string(e.path().join("stat")) else { continue };
            let (Some(a), Some(b)) = (st.find('('), st.rfind(')')) else { continue };
            let name = st[a + 1..b].to_string();
            let f: Vec<&str> = st[b + 2..].split_whitespace().collect();
            let t = f.get(11).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) + f.get(12).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            now_map.insert(format!("{name}:{tid}"), t);
        }
    }
    let now = web_time::Instant::now();
    let mut prev = PREV.lock().unwrap_or_else(|e| e.into_inner());
    let out = match prev.as_ref() {
        Some((t0, old)) => {
            let secs = now.duration_since(*t0).as_secs_f64().max(0.1);
            let mut v: Vec<(String, f64)> = now_map.iter().map(|(k, t)| (k.clone(), (t.saturating_sub(*old.get(k).unwrap_or(t))) as f64 / secs)).collect();
            v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            // USER_HZ is 100 on ARM Linux: ticks per second = percent of one core
            v.iter().take(4).map(|(k, p)| format!("{k} {p:.0}%")).collect::<Vec<_>>().join(", ")
        }
        None => "measuring…".into(),
    };
    *prev = Some((now, now_map));
    out
}

pub fn self_ticks() -> Option<u64> {
    let s = fs::read_to_string("/proc/self/stat").ok()?;
    let rest = &s[s.rfind(')')? + 2..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    Some(f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?)
}

pub fn wifi_on() -> bool {
    Command::new("nmcli")
        .args(["radio", "wifi"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "enabled")
        .unwrap_or(true)
}

/// Installed Android apps: package, name, icon
pub fn android_apps() -> Vec<(String, String, Option<PathBuf>)> {
    crate::art::list().into_iter().map(|i| (i.package.clone(), i.name, crate::art::icon(&i.package))).collect()
}

/// Memory of the Android apps that are open, in MB
#[cfg(feature = "native")]
pub fn android_memory() -> i32 {
    crate::ctl_mem::groups_mb(&crate::ctl_wl::android_pids())
}

// ---------- Wi-Fi ----------

#[derive(Clone, Debug, PartialEq)]
pub struct WifiNet {
    pub ssid: String,
    pub signal: i32,
    pub secure: bool,
    pub active: bool,
}

/// nmcli -t usa ':' come separatore e '\:' per i due punti dentro i valori
pub fn split_terse(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut esc = false;
    for c in line.chars() {
        if esc {
            out.last_mut().unwrap().push(c);
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else if c == ':' {
            out.push(String::new());
        } else {
            out.last_mut().unwrap().push(c);
        }
    }
    out
}

/// Output di: nmcli -t -f IN-USE,SSID,SIGNAL,SECURITY dev wifi list
pub fn parse_wifi(s: &str) -> Vec<WifiNet> {
    let mut v: Vec<WifiNet> = Vec::new();
    for line in s.lines() {
        let f = split_terse(line);
        if f.len() < 4 || f[1].is_empty() {
            continue;
        }
        let net = WifiNet {
            active: f[0].trim() == "*",
            ssid: f[1].clone(),
            signal: f[2].parse().unwrap_or(0),
            secure: !f[3].trim().is_empty() && f[3].trim() != "--",
        };
        // Stessa rete su più access point: teniamo il segnale migliore
        match v.iter_mut().find(|n| n.ssid == net.ssid) {
            Some(n) => {
                n.signal = n.signal.max(net.signal);
                n.active |= net.active;
            }
            None => v.push(net),
        }
    }
    v.sort_by(|a, b| b.active.cmp(&a.active).then(b.signal.cmp(&a.signal)));
    v
}

/// After Wi-Fi is switched on: join the saved network with the strongest
/// signal (NetworkManager alone picks the last used one, maybe out of range)
pub fn wifi_autoconnect() {
    let out = |args: &[&str]| Command::new("nmcli").args(args).output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    // Saved Wi-Fi profiles: uuid and the SSID they are for
    let mut saved: Vec<(String, String)> = Vec::new();
    for line in out(&["-t", "-f", "UUID,TYPE", "con", "show"]).lines() {
        let f = split_terse(line);
        if f.len() >= 2 && f[1].contains("wireless") {
            let ssid = out(&["-g", "802-11-wireless.ssid", "con", "show", &f[0]]).trim().to_string();
            if !ssid.is_empty() {
                saved.push((f[0].clone(), ssid));
            }
        }
    }
    if saved.is_empty() {
        return;
    }
    // The radio needs a moment after "on"; NM may join one by itself meanwhile
    for _ in 0..8 {
        std::thread::sleep(std::time::Duration::from_secs(2));
        if wifi_connected() {
            return;
        }
        let nets = wifi_scan();
        let best = nets.iter().filter(|n| saved.iter().any(|(_, s)| *s == n.ssid)).max_by_key(|n| n.signal);
        if let Some(n) = best {
            if let Some((uuid, _)) = saved.iter().find(|(_, s)| *s == n.ssid) {
                let _ = Command::new("nmcli").args(["con", "up", "uuid", uuid]).output();
                return;
            }
        }
    }
}

/// A fresh scan only while not connected: the Wi-Fi chip cannot scan
/// off channel while associated (that hung the whole phone), so when
/// connected the list is NetworkManager's last one
pub fn wifi_scan() -> Vec<WifiNet> {
    let rescan = if wifi_connected() { "no" } else { "yes" };
    Command::new("nmcli")
        .args(["-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY", "dev", "wifi", "list", "--rescan", rescan])
        .output()
        .map(|o| parse_wifi(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

/// What Battery Saver does on this phone, the same plan noxen-helper
/// applies: (cores left on, cores in all, top speed in kHz). One cluster:
/// half the cores; big.LITTLE: only the slowest cluster. Top speed: the
/// highest step at or below 67% of that cluster's own top
pub fn saver_plan() -> (usize, usize, u32) {
    let c = Path::new("/sys/devices/system/cpu");
    let total = fs::read_dir(c)
        .map(|rd| rd.flatten().filter(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.strip_prefix("cpu").map(|r| !r.is_empty() && r.chars().all(|x| x.is_ascii_digit())).unwrap_or(false)
        }).count())
        .unwrap_or(4)
        .max(1);
    let mut pols: Vec<PathBuf> = fs::read_dir(c.join("cpufreq"))
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.file_name().map(|n| n.to_string_lossy().starts_with("policy")).unwrap_or(false)).collect())
        .unwrap_or_default();
    if pols.is_empty() {
        pols.push(c.join("cpu0/cpufreq"));
    }
    let num = |p: &Path, f: &str| -> u32 { fs::read_to_string(p.join(f)).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0) };
    let slow = pols.iter().min_by_key(|p| num(p, "cpuinfo_max_freq")).cloned().unwrap_or_else(|| c.join("cpu0/cpufreq"));
    let on = if pols.len() > 1 {
        let r = fs::read_to_string(slow.join("related_cpus")).unwrap_or_default();
        r.split_whitespace().count().max(1)
    } else {
        total.div_ceil(2)
    };
    let mut fr: Vec<u32> = fs::read_to_string(slow.join("scaling_available_frequencies")).unwrap_or_default().split_whitespace().filter_map(|v| v.parse().ok()).collect();
    fr.sort();
    let khz = match fr.last() {
        Some(&mx) => {
            let lim = (mx as u64 * 67 / 100) as u32;
            fr.iter().copied().filter(|f| *f <= lim).max().unwrap_or(fr[0])
        }
        None => 787_200,
    };
    (on, total, khz)
}

/// Battery Saver in words for this phone: "2 of 4 cores, up to 787 MHz"
pub fn saver_words() -> String {
    let (on, total, khz) = saver_plan();
    let speed = if khz >= 1_000_000 { format!("{:.2} GHz", khz as f32 / 1_000_000.0) } else { format!("{} MHz", khz / 1000) };
    crate::i18n::tr("%1 of %2 cores, up to %3").replace("%1", &on.to_string()).replace("%2", &total.to_string()).replace("%3", &speed)
}

pub fn wifi_connect(ssid: &str, password: &str) -> Result<(), String> {
    if password.is_empty() {
        let out = Command::new("nmcli").args(["dev", "wifi", "connect", ssid]).output().map_err(|_| "NetworkManager not available".to_string())?;
        return if out.status.success() { Ok(()) } else { Err("Connection failed".into()) };
    }
    // The password never goes on a command line (every process can read
    // those in /proc): a keyfile only root can read, loaded by NetworkManager
    let _ = Command::new("nmcli").args(["connection", "delete", "id", ssid]).output();
    let uuid = fs::read_to_string("/proc/sys/kernel/random/uuid").map(|u| u.trim().to_string()).unwrap_or_default();
    if uuid.is_empty() {
        return Err("Connection failed".into());
    }
    let bytes: String = ssid.bytes().map(|b| format!("{b};")).collect();
    let psk: String = password.chars().filter(|c| *c != '\n' && *c != '\r').collect();
    // The shell runs as the phone's user (0.6.36): the keyfile folder is
    // root's, so the helper writes it, the password on its stdin
    #[cfg(unix)]
    if unsafe { libc::geteuid() } != 0 {
        use std::io::Write;
        let ssid_line = ssid.replace(['\n', '\r'], " ");
        let mut child = Command::new("doas")
            .args(["-n", "/usr/libexec/noxen/noxen-helper", "wifi-connect"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|_| "Connection failed".to_string())?;
        if let Some(mut i) = child.stdin.take() {
            let _ = write!(i, "{ssid_line}\n{uuid}\n{bytes}\n{psk}\n");
        }
        let out = child.wait_with_output().map_err(|_| "Connection failed".to_string())?;
        if out.status.success() {
            return Ok(());
        }
        let err = String::from_utf8_lossy(&out.stderr).to_string();
        return if err.contains("Secrets were required") || err.contains("secrets") || err.contains("802-1X") {
            Err("Wrong password".into())
        } else {
            Err("Connection failed".into())
        };
    }
    let file = format!("/etc/NetworkManager/system-connections/noxen-{uuid}.nmconnection");
    let body = format!(
        "[connection]\nid={}\nuuid={uuid}\ntype=wifi\nautoconnect=true\n\n[wifi]\nmode=infrastructure\nssid={bytes}\n\n[wifi-security]\nkey-mgmt=wpa-psk\npsk={psk}\n\n[ipv4]\nmethod=auto\n\n[ipv6]\nmethod=auto\n",
        ssid.replace(['\n', '\r'], " ")
    );
    {
        use std::io::Write;
        let mut o = fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&file).map_err(|_| "Connection failed".to_string())?;
        f.write_all(body.as_bytes()).map_err(|_| "Connection failed".to_string())?;
    }
    let _ = Command::new("nmcli").args(["connection", "load", &file]).output();
    let out = Command::new("nmcli").args(["--wait", "40", "connection", "up", "uuid", &uuid]).output().map_err(|_| "NetworkManager not available".to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).to_string();
        let _ = Command::new("nmcli").args(["connection", "delete", "uuid", &uuid]).output();
        let _ = fs::remove_file(&file);
        if err.contains("Secrets were required") || err.contains("secrets") || err.contains("802-1X") {
            Err("Wrong password".into())
        } else {
            Err("Connection failed".into())
        }
    }
}

// ---------- Audio ----------

/// Volume ALSA 0..1 (la shell gira fuori dalla sessione utente, niente PipeWire)
pub fn volume() -> Option<f32> {
    let ctl = mixer_control()?;
    if ctl == "Speaker" && rt5659() {
        let out = Command::new("amixer").args(["get", "DAC1"]).output().ok()?;
        return rt5659_level(&String::from_utf8_lossy(&out.stdout));
    }
    let out = Command::new("amixer").args(["-M", "get", &ctl]).output().ok()?;
    parse_volume(&String::from_utf8_lossy(&out.stdout))
}

/// The volume control of the current output: Master on a sound card, the
/// headphones' own A2DP control when the sound goes to Bluetooth (bluealsa)
fn mixer_control() -> Option<String> {
    let out = Command::new("amixer").arg("scontrols").output().ok()?;
    let names: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.split_once('\'').map(|(_, r)| r.rsplit_once('\'').map(|(n, _)| n.to_string()).unwrap_or_default()))
        .filter(|n| !n.is_empty())
        .collect();
    pick_control(&names)
}

pub fn pick_control(names: &[String]) -> Option<String> {
    for want in ["Master", "A2DP", "Speaker", "PCM"] {
        if let Some(n) = names.iter().find(|n| n.contains(want)) {
            return Some(n.clone());
        }
    }
    names.first().cloned()
}

pub fn parse_volume(s: &str) -> Option<f32> {
    let start = s.find('[')?;
    let end = s[start..].find("%]")? + start;
    s[start + 1..end].parse::<f32>().ok().map(|v| v / 100.0)
}

pub fn set_volume(v: f32) {
    let Some(ctl) = mixer_control() else { return };
    if ctl == "Speaker" && rt5659() {
        rt5659_set(v);
        return;
    }
    run("amixer", &["-q", "-M", "set", &ctl, &format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round())]);
}

/// The RT5659 (Galaxy Tab A 10.1): its "Speaker" is the class-D amplifier's
/// analog gain, -46.5 to +12 dB. The slider drove it, so the top overdrove
/// the speaker, the bottom never went silent and the amplifier hissed
/// (12/12). Now the amplifiers stay at 0 dB and the slider moves the DAC's
/// digital volume (0.375 dB a step, 175 = 0 dB) over its top 50 dB, and
/// zero mutes it. DAC1 feeds the speaker and the headphones alike
const RT_DAC_TOP: i32 = 175;
const RT_RANGE_DB: f32 = 50.0;

fn rt5659() -> bool {
    static IS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *IS.get_or_init(|| {
        Command::new("amixer").arg("scontrols").output().map(|o| {
            let s = String::from_utf8_lossy(&o.stdout);
            s.contains("'SPKVOL L'") && s.contains("'DAC1'")
        }).unwrap_or(false)
    })
}

pub fn rt5659_steps(v: f32) -> i32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.001 { 0 } else { RT_DAC_TOP - ((1.0 - v) * RT_RANGE_DB / 0.375).round() as i32 }
}

fn rt5659_set(v: f32) {
    let n = rt5659_steps(v);
    // 31 = 0 dB on both amplifiers (Speaker 1.5 dB steps from -46.5,
    // Headphone 31 is its top, 0 dB)
    run("amixer", &["-q", "set", "Speaker", "31"]);
    run("amixer", &["-q", "set", "Headphone", "31"]);
    run("amixer", &["-q", "set", "DAC1", &n.to_string(), if n == 0 { "off" } else { "on" }]);
}

/// The slider level back from DAC1: "Playback 140 [80%] [...] [on]"
pub fn rt5659_level(s: &str) -> Option<f32> {
    let line = s.lines().find(|l| l.contains("Playback") && l.contains('['))?;
    if line.contains("[off]") {
        return Some(0.0);
    }
    let n: i32 = line.split("Playback").nth(1)?.split_whitespace().next()?.parse().ok()?;
    if n <= 0 {
        return Some(0.0);
    }
    Some((1.0 - (RT_DAC_TOP - n) as f32 * 0.375 / RT_RANGE_DB).clamp(0.0, 1.0))
}

// ---------- Bluetooth ----------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BtDev {
    pub mac: String,
    pub name: String,
    pub paired: bool,
    pub connected: bool,
    /// percent, when the device tells it
    pub battery: Option<u8>,
}

/// "Battery Percentage: 0x55 (85)" in what bluetoothctl says of a device
fn parse_bt_battery(info: &str) -> Option<u8> {
    let l = info.lines().find(|l| l.contains("Battery Percentage:"))?;
    l.split('(').nth(1)?.split(')').next()?.trim().parse().ok().filter(|n| *n <= 100)
}

fn btctl(args: &[&str]) -> String {
    // through the helper (root): as the user, scan and pair were refused by
    // BlueZ and the device list stayed empty
    let mut full = vec!["-n", "/usr/libexec/noxen/noxen-helper", "btctl"];
    full.extend_from_slice(args);
    let out = Command::new("doas").args(&full).output();
    match out {
        Ok(o) if o.status.success() || !o.stdout.is_empty() => String::from_utf8_lossy(&o.stdout).to_string(),
        _ => Command::new("bluetoothctl").args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default(),
    }
}

/// "Device AA:BB:.. Name" lines of bluetoothctl
pub fn parse_bt_devices(s: &str) -> Vec<(String, String)> {
    s.lines()
        .filter_map(|l| l.trim().strip_prefix("Device "))
        .filter_map(|r| r.split_once(' ').map(|(m, n)| (m.to_string(), n.trim().to_string())))
        .filter(|(m, _)| m.len() == 17)
        .collect()
}

/// Every known device: paired ones first, then the ones found by a scan.
/// Devices with no real name (only their address) are left out
pub fn bt_devices() -> Vec<BtDev> {
    let paired: Vec<String> = parse_bt_devices(&btctl(&["devices", "Paired"])).into_iter().map(|d| d.0).collect();
    let connected: Vec<String> = parse_bt_devices(&btctl(&["devices", "Connected"])).into_iter().map(|d| d.0).collect();
    let mut v: Vec<BtDev> = parse_bt_devices(&btctl(&["devices"]))
        .into_iter()
        .filter(|(m, n)| paired.contains(m) || n.replace('-', ":") != *m)
        .map(|(mac, name)| {
            let on = connected.contains(&mac);
            let battery = if on { parse_bt_battery(&btctl(&["info", &mac])) } else { None };
            BtDev { paired: paired.contains(&mac), connected: on, battery, mac, name }
        })
        .collect();
    v.sort_by_key(|d| (!d.connected, !d.paired, d.name.to_lowercase()));
    v
}

pub fn bt_scan(secs: u32) {
    let _ = btctl(&["pairable", "on"]);
    let t = secs.to_string();
    let _ = btctl(&["--timeout", &t, "scan", "on"]);
}

/// One bluetoothctl session fed line by line: the scan stays on while the
/// device is paired. A scan in its own bluetoothctl ends with it, and BlueZ
/// forgets a found device 30 s later: tapping it after that failed with
/// "Device not available"
fn btctl_session(steps: &[(&str, u64)], total: u64) -> String {
    use std::io::Write;
    let mut cmd = Command::new("doas");
    cmd.args(["-n", "/usr/libexec/noxen/noxen-helper", "btctl", "--agent", "NoInputNoOutput"]);
    let Ok(mut child) = cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn() else {
        return String::new();
    };
    let mut stdin = child.stdin.take();
    let mut out = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(o) = out.as_mut() {
            let _ = std::io::Read::read_to_string(o, &mut s);
        }
        s
    });
    let start = std::time::Instant::now();
    for (line, wait) in steps {
        if let Some(i) = stdin.as_mut() {
            let _ = writeln!(i, "{line}");
            let _ = i.flush();
        }
        std::thread::sleep(std::time::Duration::from_secs(*wait));
        if start.elapsed().as_secs() > total {
            break;
        }
    }
    if let Some(i) = stdin.as_mut() {
        let _ = writeln!(i, "quit");
    }
    drop(stdin);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    reader.join().unwrap_or_default()
}

/// Pair (no PIN, like headphones and speakers), trust and connect
pub fn bt_pair(mac: &str) -> Result<(), String> {
    let pair = format!("pair {mac}");
    let trust = format!("trust {mac}");
    let connect = format!("connect {mac}");
    let out = btctl_session(&[("power on", 1), ("pairable on", 0), ("scan on", 6), (&pair, 12), (&trust, 1), ("scan off", 1), (&connect, 10)], 40);
    let info = btctl(&["info", mac]);
    if !out.contains("Pairing successful") && !out.contains("AlreadyExists") && !info.contains("Paired: yes") {
        return Err("Pairing failed: put the device in pairing mode".into());
    }
    if info.contains("Connected: yes") || out.contains("Connection successful") {
        audio_route();
        return Ok(());
    }
    bt_connect(mac)
}

pub fn bt_connect(mac: &str) -> Result<(), String> {
    let mut out = btctl(&["--timeout", "15", "connect", mac]);
    if !out.contains("Connection successful") && !btctl(&["info", mac]).contains("Connected: yes") {
        // a device that sleeps (headphones put back in the case) answers to
        // a page only while it is seen: once more with the scan on
        let c = format!("connect {mac}");
        out = btctl_session(&[("power on", 1), ("scan on", 5), (&c, 10), ("scan off", 0)], 20);
    }
    if out.contains("Connection successful") || btctl(&["info", mac]).contains("Connected: yes") {
        audio_route();
        Ok(())
    } else if btctl(&["info", mac]).contains("Icon: input-") {
        // a mouse or keyboard asleep sends nothing: it connects by itself
        // (paired and trusted) as soon as it wakes
        Err("Move the mouse or press a key on it: it connects by itself when it wakes".into())
    } else {
        Err("Could not connect: turn the device on, near the tablet".into())
    }
}

pub fn bt_disconnect(mac: &str) {
    let _ = btctl(&["disconnect", mac]);
    audio_route();
}

pub fn bt_forget(mac: &str) {
    let _ = btctl(&["remove", mac]);
    audio_route();
}

/// The connected Bluetooth device that plays audio (A2DP sink), if any
pub fn bt_audio_sink() -> Option<String> {
    parse_bt_devices(&btctl(&["devices", "Connected"]))
        .into_iter()
        .map(|d| d.0)
        .find(|m| btctl(&["info", m]).contains("Audio Sink"))
}

pub const ASOUND_CONF: &str = "/etc/asound.conf";

/// First line of /etc/asound.conf for a target: the file itself is written
/// by the helper (the shell is a normal user), this line says which one is
/// there. `bt`: the Bluetooth headphones, else the phone's own sound card
pub fn asound_mark(bt: Option<&str>) -> String {
    match bt {
        Some(mac) => format!("# NOXEN OS: sound goes to Bluetooth {mac}"),
        None => "# NOXEN OS: sound goes to the phone, v2".into(),
    }
}

/// ALSA "default" for every app: the Bluetooth headphones when connected
/// (bluealsa), otherwise the sound card
pub fn audio_route() {
    let bt = bt_audio_sink();
    let want = asound_mark(bt.as_deref());
    let have = fs::read_to_string(ASOUND_CONF).ok().and_then(|t| t.lines().next().map(str::to_string));
    if have.as_deref() != Some(want.as_str()) {
        helper(&["audio-route", bt.as_deref().unwrap_or("phone")]);
    }
}

pub fn bt_paired() -> Vec<String> {
    Command::new("bluetoothctl")
        .args(["devices", "Paired"])
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter_map(|l| l.strip_prefix("Device ").and_then(|r| r.split_once(' ')).map(|(_, n)| n.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// The country of the clock's time zone (ISO 3166 code, like IT or US):
/// radio and podcasts from there. zone1970.tab can list several countries per
/// zone, zone.tab one: read zone.tab first
pub fn country_code() -> String {
    let tz = timezone();
    for f in ["/usr/share/zoneinfo/zone.tab", "/usr/share/zoneinfo/zone1970.tab"] {
        if let Ok(t) = fs::read_to_string(f) {
            if let Some(code) = country_of(&t, &tz) {
                return code;
            }
        }
    }
    "US".into()
}

pub fn country_of(table: &str, tz: &str) -> Option<String> {
    table
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .find(|c| c.len() >= 3 && c[2] == tz)
        .map(|c| c[0].split(',').next().unwrap_or("US").to_string())
}

pub fn timezone() -> String {
    fs::read_link("/etc/localtime")
        .ok()
        .and_then(|p| p.to_str().and_then(|s| s.split("zoneinfo/").nth(1)).map(|s| s.to_string()))
        .unwrap_or_else(|| "Europe/Rome".into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn tablet_words() {
        TABLET.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(dev_text("About phone"), "About tablet");
        assert_eq!(dev_text("restart the phone"), "restart the tablet");
        assert_eq!(dev_text("headphones and a phone number"), "headphones and a phone number");
        assert_eq!(dev_text("This phone has a 32-bit processor"), "This tablet has a 32-bit processor");
        TABLET.store(false, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(dev_text("About phone"), "About phone");
    }

    use super::*;

    #[test]
    fn tz_country() {
        let t = "# comment\nIT\t+4154+01229\tEurope/Rome\nGB\t+513030-0000731\tEurope/London\n";
        assert_eq!(country_of(t, "Europe/Rome").as_deref(), Some("IT"));
        assert_eq!(country_of(t, "Europe/London").as_deref(), Some("GB"));
        assert_eq!(country_of(t, "Asia/Tokyo"), None);
    }

    #[test]
    fn bt_parse() {
        let v = parse_bt_devices("Device 11:22:33:44:55:66 JBL Flip 4\nDevice AA:BB:CC:DD:EE:FF AA-BB-CC-DD-EE-FF\nnoise\n");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0], ("11:22:33:44:55:66".into(), "JBL Flip 4".into()));
        assert!(asound_mark(Some("11:22:33:44:55:66")).ends_with("11:22:33:44:55:66"));
        assert!(!asound_mark(None).contains("Bluetooth"));
        assert_eq!(pick_control(&["Mic".into(), "JBL A2DP".into()]).as_deref(), Some("JBL A2DP"));
        assert_eq!(pick_control(&["DAC1".into(), "Speaker".into()]).as_deref(), Some("Speaker"));
    }

    #[test]
    fn wifi_parse() {
        let s = "*:Casa Casale:82:WPA2\n :Casa Casale:40:WPA2\n :Bar\\:Centro:55:\n :FASTWEB-12:61:WPA1 WPA2\n ::30:WPA2\n";
        let v = parse_wifi(s);
        assert_eq!(v.len(), 3);
        assert_eq!(v[0], WifiNet { ssid: "Casa Casale".into(), signal: 82, secure: true, active: true });
        assert_eq!(v[2].ssid, "Bar:Centro");
        assert!(!v[2].secure);
    }

    #[test]
    fn volume_parse() {
        let s = "Simple mixer control 'Master',0\n  Mono: Playback 42 [65%] [on]";
        assert_eq!(parse_volume(s), Some(0.65));
    }

    #[test]
    fn rt5659_volume() {
        use super::{rt5659_level, rt5659_steps};
        let s = "Simple mixer control 'DAC1',0\n  Capabilities: pvolume pswitch\n  Playback channels: Front Left - Front Right\n  Limits: Playback 0 - 175\n  Mono:\n  Front Left: Playback 175 [100%] [-0.00dB] [on]\n";
        assert_eq!(rt5659_level(s), Some(1.0));
        assert_eq!(rt5659_level(&s.replace("[on]", "[off]")), Some(0.0));
        assert_eq!(rt5659_steps(0.0), 0);
        assert_eq!(rt5659_steps(1.0), 175);
        for v in [0.1f32, 0.5, 0.9] {
            let back = rt5659_level(&s.replace("175 [100%]", &format!("{} [x%]", rt5659_steps(v)))).unwrap();
            assert!((back - v).abs() < 0.01, "{v} -> {back}");
        }
    }
}

