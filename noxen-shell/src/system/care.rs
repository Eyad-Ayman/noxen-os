//! NOXEN care: what the release spec asks of the system itself, all local,
//! nothing sent anywhere.
//! - System Monitor: CPU load, memory, storage, temperatures, battery. Read
//!   from /proc and /sys only while its page is on screen (Settings stops
//!   the timer when the page closes or the screen goes off)
//! - Health check: plain pass / warn / fail lines, never a fix on its own
//! - Boot health and Safe mode: three starts of the interface within three
//!   minutes (a crash loop) start it in Safe mode: whole-frame drawing and
//!   the lightest effects. A file turns it on by hand
//! - Backup & restore: settings, home, notes and the rest of NOXEN's own
//!   data in one archive with a checksum per file. A restore checks every
//!   file before it writes anything and keeps the current data as a backup
//!   first
//! - Diagnostic report: a text file with addresses taken out, saved on the
//!   tablet, shown in Files

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

static SAFE: AtomicBool = AtomicBool::new(false);
static SAFE_AUTO: AtomicBool = AtomicBool::new(false);

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"))
}
fn runtime() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}
fn safe_file() -> PathBuf {
    home().join(".config/noxen/safe-mode")
}

// ---- boot health, safe mode ----

/// Called once at start, before the window: notes this start and decides
/// Safe mode. The list lives in RAM, so a reboot starts it again
pub fn note_start() -> bool {
    let list = runtime().join("noxen-starts");
    let planned = runtime().join("noxen-planned");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut starts: Vec<u64> = if planned.exists() {
        // a restart the interface asked for itself is no crash
        let _ = std::fs::remove_file(&planned);
        Vec::new()
    } else {
        std::fs::read_to_string(&list).unwrap_or_default().lines().filter_map(|l| l.trim().parse().ok()).collect()
    };
    starts.retain(|t| now.saturating_sub(*t) < 180);
    starts.push(now);
    let _ = std::fs::write(&list, starts.iter().map(|t| t.to_string()).collect::<Vec<_>>().join("\n"));
    let auto = starts.len() >= 3;
    SAFE_AUTO.store(auto, Ordering::Relaxed);
    // NOXEN_SAFE: asked for in NOXEN Recovery, for this start of the tablet
    let safe = auto || safe_file().exists() || std::env::var_os("NOXEN_SAFE").is_some();
    SAFE.store(safe, Ordering::Relaxed);
    if safe {
        eprintln!("noxen: Safe mode ({})", if auto { "3 starts in 3 minutes" } else { "turned on in Settings" });
    }
    safe
}

pub fn safe_mode() -> bool {
    SAFE.load(Ordering::Relaxed)
}
pub fn safe_auto() -> bool {
    SAFE_AUTO.load(Ordering::Relaxed)
}
/// Safe mode for the next starts (Settings)
pub fn safe_next() -> bool {
    safe_file().exists()
}
pub fn set_safe_next(on: bool) {
    let f = safe_file();
    if on {
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&f, "on\n");
    } else {
        let _ = std::fs::remove_file(&f);
    }
}
/// Starts this boot (the crash-loop count)
pub fn starts_now() -> usize {
    std::fs::read_to_string(runtime().join("noxen-starts")).unwrap_or_default().lines().filter(|l| !l.trim().is_empty()).count()
}

/// The interface starts again (its service brings it back): marked as
/// planned so it is not counted as a crash
pub fn restart_interface() -> ! {
    eprintln!("noxen: restart asked for in the interface");
    let _ = std::fs::write(runtime().join("noxen-planned"), "1");
    let _ = std::fs::write(runtime().join("gpu-ui-planned"), "1");
    std::process::exit(0)
}

// ---- System Monitor ----

pub struct Snap {
    /// 0..100, since the last reading (None the first time)
    pub cpu: Option<f32>,
    pub cores_online: usize,
    pub cpu_mhz: u32,
    pub mem_used_mb: u64,
    pub mem_total_mb: u64,
    pub swap_used_mb: u64,
    pub swap_total_mb: u64,
    pub disk_free_mb: u64,
    pub disk_total_mb: u64,
    pub home_free_mb: u64,
    pub home_total_mb: u64,
    /// hottest thermal zone, °C
    pub temp_max: Option<f32>,
    pub temp_battery: Option<f32>,
    pub battery: Option<u32>,
    pub bat_status: String,
    pub current_ma: Option<i64>,
    pub uptime_s: u64,
    pub load1: f32,
}

thread_local! {
    static LAST_CPU: std::cell::Cell<Option<(u64, u64)>> = const { std::cell::Cell::new(None) };
    static LAST_PCT: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
}

fn read(p: impl AsRef<Path>) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}

fn cpu_times() -> Option<(u64, u64)> {
    let s = read("/proc/stat");
    let l = s.lines().next()?;
    let v: Vec<u64> = l.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
    if v.len() < 4 {
        return None;
    }
    let idle = v[3] + v.get(4).copied().unwrap_or(0);
    Some((v.iter().sum(), idle))
}

/// (free, total) MB of the filesystem holding `p`
pub fn disk(p: &str) -> (u64, u64) {
    #[cfg(feature = "native")]
    unsafe {
        let c = std::ffi::CString::new(p).unwrap_or_default();
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut s) == 0 {
            let b = s.f_frsize as u64;
            return (s.f_bavail as u64 * b / 1_048_576, s.f_blocks as u64 * b / 1_048_576);
        }
    }
    let _ = p;
    (0, 0)
}

fn meminfo() -> std::collections::HashMap<String, u64> {
    read("/proc/meminfo")
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            Some((it.next()?.trim_end_matches(':').to_string(), it.next()?.parse().ok()?))
        })
        .collect()
}

/// Degrees, only the battery's own sensor
pub fn battery_temp() -> Option<f32> {
    read(battery_dir()?.join("temp")).trim().parse::<f32>().ok().map(|t| t / 10.0)
}

fn battery_dir() -> Option<PathBuf> {
    std::fs::read_dir("/sys/class/power_supply").ok()?.flatten().map(|e| e.path()).find(|p| read(p.join("type")).trim() == "Battery")
}

/// The hottest thermal zone, °C
pub fn sample_temp() -> Option<f32> {
    let mut temp_max: Option<f32> = None;
    if let Ok(rd) = std::fs::read_dir("/sys/class/thermal") {
        for e in rd.flatten() {
            if let Ok(v) = read(e.path().join("temp")).trim().parse::<f32>() {
                let c = if v > 1000.0 { v / 1000.0 } else { v };
                if c > 0.0 && c < 150.0 {
                    temp_max = Some(temp_max.map_or(c, |t: f32| t.max(c)));
                }
            }
        }
    }
    temp_max
}

pub fn sample() -> Snap {
    // two readings a moment apart (a page built twice) say nothing: the
    // load is taken over at least half a second of all cores
    let now = cpu_times();
    let cpu = match (LAST_CPU.with(|c| c.get()), now) {
        (Some((t0, i0)), Some((t1, i1))) if t1 >= t0 + 200 => {
            let p = (100.0 * (1.0 - (i1.saturating_sub(i0)) as f32 / (t1 - t0) as f32)).clamp(0.0, 100.0);
            LAST_CPU.with(|c| c.set(now));
            LAST_PCT.with(|c| c.set(Some(p)));
            Some(p)
        }
        (None, _) => {
            LAST_CPU.with(|c| c.set(now));
            None
        }
        _ => LAST_PCT.with(|c| c.get()),
    };
    let m = meminfo();
    let kb = |k: &str| m.get(k).copied().unwrap_or(0);
    let (df, dt) = disk("/");
    let h = home();
    let (hf, ht) = disk(&h.to_string_lossy());
    let temp_max = sample_temp();
    let bd = battery_dir();
    let bread = |f: &str| bd.as_ref().map(|d| read(d.join(f)).trim().to_string()).unwrap_or_default();
    let cores_online = (0..16).filter(|i| Path::new(&format!("/sys/devices/system/cpu/cpu{i}")).exists() && read(format!("/sys/devices/system/cpu/cpu{i}/online")).trim() != "0").count().max(1);
    Snap {
        cpu,
        cores_online,
        cpu_mhz: read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq").trim().parse::<u32>().map(|k| k / 1000).unwrap_or(0),
        mem_used_mb: kb("MemTotal").saturating_sub(kb("MemAvailable")) / 1024,
        mem_total_mb: kb("MemTotal") / 1024,
        swap_used_mb: kb("SwapTotal").saturating_sub(kb("SwapFree")) / 1024,
        swap_total_mb: kb("SwapTotal") / 1024,
        disk_free_mb: df,
        disk_total_mb: dt,
        home_free_mb: hf,
        home_total_mb: ht,
        temp_max,
        temp_battery: bread("temp").parse::<f32>().ok().map(|t| t / 10.0),
        battery: bread("capacity").parse().ok(),
        bat_status: bread("status"),
        current_ma: bread("current_now").parse::<i64>().ok().map(|u| u / 1000),
        uptime_s: read("/proc/uptime").split('.').next().and_then(|s| s.parse().ok()).unwrap_or(0),
        load1: read("/proc/loadavg").split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0.0),
    }
}

pub fn gb(mb: u64) -> String {
    if mb >= 1024 {
        format!("{:.1} GB", mb as f64 / 1024.0)
    } else {
        format!("{mb} MB")
    }
}

pub fn uptime_words(s: u64) -> String {
    let (d, h, m) = (s / 86400, (s / 3600) % 24, (s / 60) % 60);
    if d > 0 {
        format!("{d} d {h} h")
    } else if h > 0 {
        format!("{h} h {m} min")
    } else {
        format!("{m} min")
    }
}

// ---- health check ----

/// 0 pass, 1 warn, 2 fail
pub struct Check {
    pub level: u8,
    pub title: &'static str,
    pub detail: String,
}

pub fn checks() -> Vec<Check> {
    let s = sample();
    let mut v = Vec::new();
    let space = |free: u64, total: u64| -> u8 {
        if total == 0 {
            1
        } else if free * 100 < total * 3 || free < 200 {
            2
        } else if free * 100 < total * 10 || free < 800 {
            1
        } else {
            0
        }
    };
    v.push(Check { level: space(s.disk_free_mb, s.disk_total_mb), title: "System storage", detail: format!("{} free of {}", gb(s.disk_free_mb), gb(s.disk_total_mb)) });
    if s.home_total_mb != s.disk_total_mb {
        v.push(Check { level: space(s.home_free_mb, s.home_total_mb), title: "Your storage", detail: format!("{} free of {}", gb(s.home_free_mb), gb(s.home_total_mb)) });
    }
    let avail = s.mem_total_mb.saturating_sub(s.mem_used_mb);
    v.push(Check { level: if avail < 120 { 2 } else if avail < 300 { 1 } else { 0 }, title: "Memory", detail: format!("{} free of {}", gb(avail), gb(s.mem_total_mb)) });
    if let Some(t) = s.temp_max {
        v.push(Check { level: if t >= 85.0 { 2 } else if t >= 70.0 { 1 } else { 0 }, title: "Processor temperature", detail: format!("{t:.0} °C") });
    }
    if let Some(t) = s.temp_battery {
        v.push(Check { level: if t >= 45.0 { 2 } else if t >= 40.0 { 1 } else { 0 }, title: "Battery temperature", detail: format!("{t:.0} °C") });
    }
    let n = starts_now();
    v.push(Check {
        level: if safe_auto() { 2 } else if n >= 2 { 1 } else { 0 },
        title: "Interface",
        detail: if safe_auto() { "It restarted 3 times in 3 minutes: running in Safe mode".into() } else if n <= 1 { "Started once since the last restart".into() } else { format!("Started {n} times in the last minutes") },
    });
    let helper = Path::new("/usr/libexec/noxen/noxen-helper").exists();
    v.push(Check { level: if helper { 0 } else { 2 }, title: "System helper", detail: if helper { "In place".into() } else { "Missing: Wi-Fi, updates and installs can't work".into() } });
    let log = Path::new("/var/log/noxen-shell.log");
    let big = std::fs::metadata(log).map(|m| m.len()).unwrap_or(0) / 1_048_576;
    v.push(Check { level: if big > 200 { 1 } else { 0 }, title: "Logs", detail: format!("{big} MB") });
    let kernel = read("/proc/sys/kernel/osrelease").trim().to_string();
    v.push(Check { level: 0, title: "Build", detail: format!("NOXEN OS {}, kernel {kernel}", crate::controller::VERSION) });
    v
}

// ---- backup & restore ----

const MAGIC: &str = "NOXEN-BACKUP 1";

pub fn backup_dir() -> PathBuf {
    let docs = home().join("Documents");
    let base = if docs.is_dir() { docs } else { home() };
    base.join("NOXEN Backups")
}

/// NOXEN's own files, as (path under home, file)
fn backed_files() -> Vec<String> {
    let h = home();
    let mut v = Vec::new();
    for dir in [".local/share/noxen", ".config/noxen"] {
        if let Ok(rd) = std::fs::read_dir(h.join(dir)) {
            for e in rd.flatten() {
                let p = e.path();
                let name = e.file_name().to_string_lossy().to_string();
                // the safe-mode switch is not data, the theme file is rebuilt
                if p.is_file() && name != "safe-mode" && !name.ends_with(".tmp") && std::fs::metadata(&p).map(|m| m.len() < 64 << 20).unwrap_or(false) {
                    v.push(format!("{dir}/{name}"));
                }
            }
        }
    }
    if h.join(".local/state/noxen-battery").is_file() {
        v.push(".local/state/noxen-battery".into());
    }
    v.sort();
    v
}

#[cfg(feature = "native")]
fn sha256(p: &Path) -> Option<String> {
    use sha2::Digest;
    let b = std::fs::read(p).ok()?;
    Some(sha2::Sha256::digest(&b).iter().map(|x| format!("{x:02x}")).collect())
}
#[cfg(not(feature = "native"))]
fn sha256(_p: &Path) -> Option<String> {
    None
}

fn stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d %H.%M.%S").to_string()
}

fn run(cmd: &mut std::process::Command) -> Result<(), String> {
    match cmd.stdin(std::process::Stdio::null()).output() {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("failed").to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// A new backup: its file
pub fn backup(label: &str) -> Result<PathBuf, String> {
    let files = backed_files();
    if files.is_empty() {
        return Err("Nothing to back up yet".into());
    }
    let h = home();
    let mut manifest = format!("{MAGIC}\nversion {}\ncreated {}\n", crate::controller::VERSION, stamp());
    for f in &files {
        let sum = sha256(&h.join(f)).ok_or("A file could not be read")?;
        manifest.push_str(&format!("{sum}  {f}\n"));
    }
    let dir = backup_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join(format!("NOXEN backup{label} {}.tar.gz", stamp()));
    let stage = runtime().join("noxen-backup-stage");
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    std::fs::write(stage.join("MANIFEST"), &manifest).map_err(|e| e.to_string())?;
    for f in &files {
        let dst = stage.join("home").join(f);
        if let Some(d) = dst.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::copy(h.join(f), &dst).map_err(|e| e.to_string())?;
    }
    let tmp = out.with_extension("part");
    let r = run(std::process::Command::new("tar").arg("czf").arg(&tmp).arg("-C").arg(&stage).arg("MANIFEST").arg("home"));
    let _ = std::fs::remove_dir_all(&stage);
    r?;
    std::fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Backups on the tablet, newest first: (file, size in KB)
pub fn backups() -> Vec<(PathBuf, u64)> {
    let mut v: Vec<(PathBuf, u64, std::time::SystemTime)> = std::fs::read_dir(backup_dir())
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_name().to_string_lossy().ends_with(".tar.gz"))
                .filter_map(|e| {
                    let m = e.metadata().ok()?;
                    Some((e.path(), m.len() / 1024, m.modified().ok()?))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.2.cmp(&a.2));
    v.into_iter().map(|(p, k, _)| (p, k)).collect()
}

const LOCK: [&str; 6] = ["enc", "-aes-256-cbc", "-pbkdf2", "-iter", "300000", "-salt"];

/// openssl with the password on its input: on the command line any program
/// could read it
fn openssl(more: &[&str], from: &Path, to: &Path, password: &str) -> Result<(), String> {
    use std::io::Write;
    let mut c = std::process::Command::new("openssl")
        .args(LOCK)
        .args(more)
        .args(["-pass", "stdin", "-in"])
        .arg(from)
        .arg("-out")
        .arg(to)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|_| "openssl is not installed".to_string())?;
    if let Some(mut i) = c.stdin.take() {
        let _ = writeln!(i, "{password}");
    }
    if c.wait().is_ok_and(|s| s.success()) { Ok(()) } else { Err("Wrong password, or a damaged file".into()) }
}

/// A backup nobody opens without the password
pub fn seal(password: &str) -> Result<PathBuf, String> {
    let plain = backup(" to encrypt")?;
    let out = backup_dir().join(format!("NOXEN encrypted {}.noxen", stamp()));
    let r = openssl(&[], &plain, &out, password);
    let _ = std::fs::remove_file(&plain);
    if r.is_err() {
        let _ = std::fs::remove_file(&out);
    }
    r.map(|_| out)
}

/// The newest encrypted one
pub fn sealed() -> Option<PathBuf> {
    std::fs::read_dir(backup_dir()).ok()?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "noxen")).max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
}

pub fn unseal(password: &str) -> Result<usize, String> {
    let from = sealed().ok_or("No encrypted backup")?;
    let plain = runtime().join("noxen-unsealed.tar.gz");
    let r = openssl(&["-d"], &from, &plain, password).and_then(|_| restore(&plain));
    let _ = std::fs::remove_file(&plain);
    r
}

/// Checks a backup and puts it back. Nothing is written until every file
/// matches its checksum; the current data is backed up first
pub fn restore(file: &Path) -> Result<usize, String> {
    let stage = runtime().join("noxen-restore-stage");
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    let done = (|| {
        run(std::process::Command::new("tar").arg("xzf").arg(file).arg("-C").arg(&stage))?;
        let man = std::fs::read_to_string(stage.join("MANIFEST")).map_err(|_| "Not a NOXEN backup".to_string())?;
        let mut lines = man.lines();
        if lines.next() != Some(MAGIC) {
            return Err("Not a NOXEN backup".into());
        }
        let mut files = Vec::new();
        for l in lines {
            let Some((sum, path)) = l.split_once("  ") else { continue };
            if sum.len() != 64 {
                continue;
            }
            // only NOXEN's own folders, no way out of them
            let ok = (path.starts_with(".local/share/noxen/") || path.starts_with(".config/noxen/") || path == ".local/state/noxen-battery") && !path.contains("..");
            if !ok {
                return Err("The backup names a file outside NOXEN's data".into());
            }
            let src = stage.join("home").join(path);
            if sha256(&src).as_deref() != Some(sum) {
                return Err("The backup is damaged: a file does not match".into());
            }
            files.push((src, path.to_string()));
        }
        if files.is_empty() {
            return Err("The backup is empty".into());
        }
        // the data now, kept: a way back
        backup(" before restore")?;
        let h = home();
        for (src, path) in &files {
            let dst = h.join(path);
            if let Some(d) = dst.parent() {
                std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
            }
            let tmp = dst.with_extension("restore.tmp");
            std::fs::copy(src, &tmp).map_err(|e| e.to_string())?;
            std::fs::rename(&tmp, &dst).map_err(|e| e.to_string())?;
        }
        Ok(files.len())
    })();
    let _ = std::fs::remove_dir_all(&stage);
    done
}

// ---- diagnostic report ----

fn redact(s: &str) -> String {
    // IPv4 and MAC addresses, Wi-Fi names
    let mut out = String::with_capacity(s.len());
    for line in s.lines() {
        let low = line.to_lowercase();
        if low.contains("ssid") || low.contains("password") || low.contains("psk") {
            out.push_str("[line hidden: network name or password]\n");
            continue;
        }
        let words: Vec<String> = line
            .split(' ')
            .map(|w| {
                let t = w.trim_matches(|c: char| !c.is_ascii_hexdigit() && c != '.' && c != ':');
                let ip = t.split('.').count() == 4 && t.split('.').all(|p| !p.is_empty() && p.len() <= 3 && p.chars().all(|c| c.is_ascii_digit()));
                let ip = ip || (t.contains('.') && t.split(':').next().map(|a| a.split('.').count() == 4 && a.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))).unwrap_or(false));
                let mac = t.len() == 17 && t.split(':').count() == 6 && t.split(':').all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()));
                if ip {
                    w.replace(t, "x.x.x.x")
                } else if mac {
                    w.replace(t, "xx:xx:xx:xx:xx:xx")
                } else {
                    w.to_string()
                }
            })
            .collect();
        out.push_str(&words.join(" "));
        out.push('\n');
    }
    out
}

/// A report for whoever helps: saved next to the backups
pub fn report() -> Result<PathBuf, String> {
    let s = sample();
    let mut t = format!(
        "NOXEN OS diagnostic report\nCreated {}\nVersion {}\nKernel {}\nUp {}\nSafe mode {}\nInterface starts this boot {}\n\n",
        stamp(),
        crate::controller::VERSION,
        read("/proc/sys/kernel/osrelease").trim(),
        uptime_words(s.uptime_s),
        if safe_mode() { "on" } else { "off" },
        starts_now()
    );
    t.push_str("== Health ==\n");
    for c in checks() {
        t.push_str(&format!("[{}] {}: {}\n", ["ok", "warn", "FAIL"][c.level as usize], c.title, c.detail));
    }
    t.push_str(&format!("\n== Memory ==\n{} of {} used, swap {} of {}\n", gb(s.mem_used_mb), gb(s.mem_total_mb), gb(s.swap_used_mb), gb(s.swap_total_mb)));
    t.push_str(&format!("\n== Battery ==\n{}% {} {} mA\n", s.battery.unwrap_or(0), s.bat_status, s.current_ma.unwrap_or(0)));
    let log = read("/var/log/noxen-shell.log");
    let tail: Vec<&str> = log.lines().rev().filter(|l| !l.contains("libinput")).take(200).collect();
    t.push_str("\n== Last interface log lines ==\n");
    for l in tail.iter().rev() {
        t.push_str(l);
        t.push('\n');
    }
    let dir = backup_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join(format!("NOXEN report {}.txt", stamp()));
    std::fs::write(&out, redact(&t)).map_err(|e| e.to_string())?;
    Ok(out)
}
