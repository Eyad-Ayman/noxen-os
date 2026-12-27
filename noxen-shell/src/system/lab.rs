//! NOXEN Advanced Lab: what the pro pages read. Everything here only reads
//! /proc and /sys (changes go through the system helper, with the values
//! the kernel itself lists as available). Nothing runs in the background:
//! the status bar extras are taken on the shell's own clock tick, which
//! stops with the screen.

use std::collections::VecDeque;
use std::path::Path;

fn read(p: impl AsRef<Path>) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}

// ---- kernel controls ----

/// CPU governors this kernel offers (the helper accepts only these) and
/// the one in use
pub fn governors() -> (Vec<String>, String) {
    let allowed = ["schedutil", "ondemand", "performance", "powersave"];
    let all: Vec<String> = read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_available_governors").split_whitespace().filter(|g| allowed.contains(g)).map(String::from).collect();
    (all, read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor").trim().to_string())
}

fn main_disk() -> Option<String> {
    let rd = std::fs::read_dir("/sys/block").ok()?;
    let mut v: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| (n.starts_with("mmcblk") || n.starts_with("sd")) && !n.contains("boot") && !n.contains("rpmb")).collect();
    v.sort();
    v.into_iter().next()
}

/// I/O schedulers of the internal storage, and the one in use
pub fn io_scheds() -> (Vec<String>, String) {
    let Some(d) = main_disk() else { return (Vec::new(), String::new()) };
    let s = read(format!("/sys/block/{d}/queue/scheduler"));
    let mut cur = String::new();
    let all = s
        .split_whitespace()
        .map(|w| {
            if w.starts_with('[') {
                cur = w.trim_matches(|c| c == '[' || c == ']').to_string();
                cur.clone()
            } else {
                w.to_string()
            }
        })
        .collect();
    (all, cur)
}

pub fn kernel_info() -> Vec<(&'static str, String)> {
    let os = read("/etc/os-release").lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string())).unwrap_or_default();
    vec![
        ("Kernel", read("/proc/sys/kernel/osrelease").trim().to_string()),
        ("Built", read("/proc/sys/kernel/version").trim().to_string()),
        ("Base system", os),
        ("Model", read("/proc/device-tree/model").trim_end_matches('\0').trim().to_string()),
        ("Start options", read("/proc/cmdline").trim().to_string()),
    ]
}

/// Partitions of the internal storage: (name, size MB, where it is used)
pub fn partitions() -> Vec<(String, u64, String)> {
    let mounts = read("/proc/mounts");
    let mut labels = std::collections::HashMap::new();
    for dir in ["/dev/disk/by-partlabel", "/dev/disk/by-label"] {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                if let Ok(t) = std::fs::read_link(e.path()) {
                    if let Some(n) = t.file_name() {
                        labels.entry(n.to_string_lossy().to_string()).or_insert_with(|| e.file_name().to_string_lossy().to_string());
                    }
                }
            }
        }
    }
    read("/proc/partitions")
        .lines()
        .skip(2)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let name = f.get(3)?.to_string();
            let mb = f.get(2)?.parse::<u64>().ok()? / 1024;
            if !(name.starts_with("mmcblk") || name.starts_with("sd")) || name.contains("boot") || name.contains("rpmb") {
                return None;
            }
            let dev = format!("/dev/{name}");
            let mnt = mounts.lines().find(|m| m.split_whitespace().next() == Some(dev.as_str())).and_then(|m| m.split_whitespace().nth(1)).unwrap_or("").to_string();
            let label = labels.get(&name).cloned().unwrap_or_default();
            Some((if label.is_empty() { name } else { format!("{name} · {label}") }, mb, mnt))
        })
        .collect()
}

// ---- hardware ----

/// What kept the tablet awake or woke it, from the kernel's own counters:
/// (name, times, seconds held), the most often first
pub fn wakeups() -> Vec<(String, u64, u64)> {
    let Ok(rd) = std::fs::read_dir("/sys/class/wakeup") else { return vec![] };
    let mut by: std::collections::BTreeMap<String, (u64, u64)> = Default::default();
    for d in rd.flatten().map(|e| e.path()) {
        let num = |f: &str| read(d.join(f)).trim().parse::<u64>().unwrap_or(0);
        let n = num("active_count");
        if n > 0 {
            let e = by.entry(read(d.join("name")).trim().to_string()).or_default();
            e.0 += n;
            e.1 += num("total_time_ms") / 1000;
        }
    }
    let mut v: Vec<_> = by.into_iter().map(|(k, (n, s))| (k, n, s)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v
}

/// Each sensor and what it reads now
pub fn sensors() -> Vec<(String, String)> {
    let mut v = Vec::new();
    let Ok(rd) = std::fs::read_dir("/sys/bus/iio/devices") else { return v };
    let mut devs: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    devs.sort();
    for d in devs {
        let name = read(d.join("name")).trim().to_string();
        let mut vals = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&d) {
            let mut files: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|f| f.starts_with("in_") && f.ends_with("_raw")).collect();
            files.sort();
            for f in files.iter().take(6) {
                let k = f.trim_start_matches("in_").trim_end_matches("_raw").replace('_', " ");
                vals.push(format!("{k} {}", read(d.join(f)).trim()));
            }
        }
        let what = if name.contains("lis") || name.contains("accel") || name.contains("bma") {
            "Motion (accelerometer)"
        } else if name.contains("cm3") || name.contains("light") || name.contains("als") {
            "Light"
        } else if name.contains("adc") {
            "Voltage and temperature inputs"
        } else {
            "Sensor"
        };
        v.push((format!("{what} · {name}"), if vals.is_empty() { "No readings".into() } else { vals.join(", ") }));
    }
    v
}

pub fn display_info() -> Vec<(String, String)> {
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir("/sys/class/drm") {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if !n.contains('-') {
                continue;
            }
            let modes = read(e.path().join("modes"));
            if modes.trim().is_empty() {
                continue;
            }
            v.push((n.split_once('-').map(|x| x.1.to_string()).unwrap_or(n.clone()), format!("{}, {}", modes.lines().next().unwrap_or(""), read(e.path().join("status")).trim())));
        }
    }
    v
}

pub fn audio_cards() -> Vec<String> {
    read("/proc/asound/cards").lines().filter(|l| l.trim_start().chars().next().is_some_and(|c| c.is_ascii_digit())).map(|l| l.split_once(':').map(|x| x.1.trim().to_string()).unwrap_or_else(|| l.trim().to_string())).collect()
}

pub fn usb_devices() -> Vec<String> {
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir("/sys/bus/usb/devices") {
        for e in rd.flatten() {
            let p = e.path();
            let prod = read(p.join("product")).trim().to_string();
            if prod.is_empty() {
                continue;
            }
            let man = read(p.join("manufacturer")).trim().to_string();
            v.push(if man.is_empty() { prod } else { format!("{prod} ({man})") });
        }
    }
    v.sort();
    v.dedup();
    v
}

// ---- developer tools ----

/// The biggest processes by memory: (name, pid, MB)
pub fn processes(n: usize) -> Vec<(String, u32, u64)> {
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir("/proc") {
        for e in rd.flatten() {
            let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else { continue };
            let st = read(e.path().join("status"));
            let name = st.lines().find_map(|l| l.strip_prefix("Name:")).unwrap_or("").trim().to_string();
            let kb = st.lines().find_map(|l| l.strip_prefix("VmRSS:")).and_then(|x| x.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0);
            if kb > 0 {
                v.push((name, pid, kb / 1024));
            }
        }
    }
    v.sort_by(|a, b| b.2.cmp(&a.2));
    v.truncate(n);
    v
}

pub fn services() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("/run/openrc/started").map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default();
    v.sort();
    v
}

pub fn net_info() -> Vec<(String, String)> {
    let mut v = Vec::new();
    let addrs = std::process::Command::new("ip").args(["-o", "-4", "addr"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    if let Ok(rd) = std::fs::read_dir("/sys/class/net") {
        let mut names: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n != "lo").collect();
        names.sort();
        for n in names {
            let state = read(format!("/sys/class/net/{n}/operstate")).trim().to_string();
            let ip = addrs.lines().find(|l| l.split_whitespace().nth(1) == Some(n.as_str())).and_then(|l| l.split_whitespace().nth(3)).unwrap_or("").to_string();
            v.push((n, if ip.is_empty() { state } else { format!("{state}, {ip}") }));
        }
    }
    if let Some(gw) = gateway() {
        v.push(("Router".into(), gw));
    }
    let dns: Vec<String> = read("/etc/resolv.conf").lines().filter_map(|l| l.strip_prefix("nameserver ")).map(|s| s.trim().to_string()).collect();
    if !dns.is_empty() {
        v.push(("DNS".into(), dns.join(", ")));
    }
    v
}

pub fn gateway() -> Option<String> {
    for l in read("/proc/net/route").lines().skip(1) {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.get(1) == Some(&"00000000") {
            let g = u32::from_str_radix(f.get(2)?, 16).ok()?;
            let b = g.to_le_bytes();
            return Some(format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3]));
        }
    }
    None
}

/// Pings the router: what to show
pub fn ping_router() -> String {
    let Some(gw) = gateway() else { return "No router: not connected".into() };
    match std::process::Command::new("ping").args(["-c", "4", "-W", "2", &gw]).output() {
        Ok(o) => {
            let out = String::from_utf8_lossy(&o.stdout);
            let loss = out.lines().find(|l| l.contains("packet loss")).unwrap_or("").to_string();
            let rtt = out.lines().find(|l| l.contains("min/avg/max")).and_then(|l| l.split('=').nth(1)).unwrap_or("").trim().to_string();
            format!("Router {gw}: {loss} {rtt}")
        }
        Err(_) => "ping is missing".into(),
    }
}

pub fn log_tail(n: usize) -> Vec<String> {
    let log = read("/var/log/noxen-shell.log");
    let mut v: Vec<String> = log.lines().rev().filter(|l| !l.contains("libinput") && !l.trim().is_empty()).take(n).map(|l| l.chars().take(160).collect()).collect();
    v.reverse();
    v
}

/// (crashes in the log, the last one's place and message)
pub fn crashes() -> (usize, String) {
    let log = read("/var/log/noxen-shell.log");
    let lines: Vec<&str> = log.lines().collect();
    let idx: Vec<usize> = lines.iter().enumerate().filter(|(_, l)| l.contains("panicked at")).map(|(i, _)| i).collect();
    let last = idx.last().map(|&i| {
        let place = lines[i].split("panicked at").nth(1).unwrap_or("").trim().trim_end_matches(':').to_string();
        let msg = lines.get(i + 1).copied().unwrap_or("").trim().to_string();
        format!("{place}: {msg}")
    });
    (idx.len(), last.unwrap_or_default())
}

pub fn properties() -> Vec<(&'static str, String)> {
    let mem = read("/proc/meminfo").lines().next().and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).unwrap_or(0) / 1024;
    let cpus = read("/proc/cpuinfo").lines().filter(|l| l.starts_with("processor")).count();
    let part = read("/proc/cpuinfo").lines().find_map(|l| l.strip_prefix("CPU part").map(|x| x.trim_start_matches([' ', '\t', ':']).to_string())).unwrap_or_default();
    vec![
        ("NOXEN OS", crate::controller::VERSION.to_string()),
        ("Processor", format!("{cpus} cores{}", if part == "0xd03" { ", Cortex-A53".to_string() } else if part.is_empty() { String::new() } else { format!(", part {part}") })),
        ("Memory", format!("{mem} MB")),
        ("Architecture", std::env::consts::ARCH.to_string()),
    ]
}

// ---- security ----

/// A process whose name starts with one of these (names are cut at 15
/// letters: "sshd-session.pam")
fn running(names: &[&str]) -> bool {
    std::fs::read_dir("/proc").map(|rd| rd.flatten().any(|e| {
        let c = read(e.path().join("comm"));
        names.iter().any(|n| c.trim().starts_with(n))
    })).unwrap_or(false)
}

/// (title, 0 ok / 1 note / 2 risk, detail)
pub fn security(lock_type: i32) -> Vec<(&'static str, u8, String)> {
    let mut v = vec![(
        "Screen lock",
        if lock_type == 0 { 2 } else { 0 },
        if lock_type == 0 { "Swipe only: anyone can open the tablet. Set a PIN or pattern".to_string() } else { "PIN or pattern set".to_string() },
    )];
    let fw = Path::new("/run/openrc/started/nftables").exists();
    v.push(("Firewall", if fw { 0 } else { 1 }, if fw { "On: only the ports NOXEN opens can be reached".into() } else { "Not running".into() }));
    let ssh = Path::new("/run/openrc/started/sshd").exists() || Path::new("/run/openrc/started/dropbear").exists() || running(&["sshd", "dropbear"]);
    v.push(("Remote login (SSH)", if ssh { 1 } else { 0 }, if ssh { "Running: reachable over the USB cable and the network with its key".into() } else { "Off".into() }));
    let adb = running(&["adbd"]);
    v.push(("Android debugging", if adb { 1 } else { 0 }, if adb { "Running".into() } else { "Off".into() }));
    let vault = std::env::var_os("HOME").map(|h| Path::new(&h).join(".local/share/noxen/vault.json").exists()).unwrap_or(false);
    v.push(("Saved passwords", 0, if vault { "Encrypted on the tablet".into() } else { "None saved".into() }));
    let n = crate::care::backups().len();
    v.push(("Backups", if n == 0 { 1 } else { 0 }, if n == 0 { "None yet: make one in Backup & restore".into() } else { format!("{n} on the tablet") }));
    v
}

// ---- performance ----

thread_local! {
    static MEM_HIST: std::cell::RefCell<VecDeque<u8>> = const { std::cell::RefCell::new(VecDeque::new()) };
    static NET_LAST: std::cell::Cell<Option<(u64, u64, std::time::Instant)>> = const { std::cell::Cell::new(None) };
    static PSI_WARNED: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

fn mem_pct() -> Option<u8> {
    let m = read("/proc/meminfo");
    let get = |k: &str| m.lines().find_map(|l| l.strip_prefix(k)).and_then(|x| x.split_whitespace().next()?.parse::<u64>().ok());
    let (t, a) = (get("MemTotal:")?, get("MemAvailable:")?);
    Some((100 * t.saturating_sub(a) / t.max(1)) as u8)
}

/// Once a minute with the screen on: memory in use, the last 3 hours
pub fn note_memory() {
    if let Some(p) = mem_pct() {
        MEM_HIST.with(|h| {
            let mut h = h.borrow_mut();
            h.push_back(p);
            while h.len() > 180 {
                h.pop_front();
            }
        });
    }
}

/// (lowest, average, highest, minutes measured)
pub fn memory_history() -> Option<(u8, u8, u8, usize)> {
    MEM_HIST.with(|h| {
        let h = h.borrow();
        if h.is_empty() {
            return None;
        }
        let sum: u32 = h.iter().map(|x| *x as u32).sum();
        Some((*h.iter().min()?, (sum / h.len() as u32) as u8, *h.iter().max()?, h.len()))
    })
}

/// Memory pressure (share of time tasks waited for memory, last 10 s)
pub fn psi_memory() -> Option<f32> {
    read("/proc/pressure/memory").lines().find(|l| l.starts_with("some"))?.split_whitespace().find_map(|w| w.strip_prefix("avg10=")).and_then(|v| v.parse().ok())
}

/// True when memory pressure is high and no warning was shown lately
pub fn psi_alert() -> bool {
    let Some(p) = psi_memory() else { return false };
    if p < 15.0 {
        return false;
    }
    let recent = PSI_WARNED.with(|w| w.get().is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(600)));
    if recent {
        return false;
    }
    PSI_WARNED.with(|w| w.set(Some(std::time::Instant::now())));
    true
}

/// The first interface start of this boot: seconds since power on, kept
/// in the runtime folder (a restart of the interface keeps the first)
pub fn note_boot() {
    let Some(rt) = std::env::var_os("XDG_RUNTIME_DIR") else { return };
    let f = Path::new(&rt).join("noxen-boot-ui");
    if !f.exists() {
        if let Some(up) = read("/proc/uptime").split('.').next().and_then(|s| s.parse::<u64>().ok()) {
            // an interface started long after power on (an update in place)
            // says nothing about the start: "0", measured at the next one
            let _ = std::fs::write(f, if up < 600 { up.to_string() } else { "0".into() });
            if up < 600 {
                let mut l = boot_history();
                l.push(up);
                let l: Vec<String> = l.iter().rev().take(10).rev().map(|s| s.to_string()).collect();
                if let Some(p) = boot_file() {
                    let _ = std::fs::write(p, l.join("\n"));
                }
            }
        }
    }
}

fn boot_file() -> Option<std::path::PathBuf> {
    let d = Path::new(&std::env::var_os("HOME")?).join(".local/share/noxen");
    std::fs::create_dir_all(&d).ok()?;
    Some(d.join("boot-times"))
}

/// The last ten starts, in seconds, the newest last
pub fn boot_history() -> Vec<u64> {
    boot_file().map(|p| read(p).lines().filter_map(|l| l.trim().parse().ok()).collect()).unwrap_or_default()
}

/// Seconds from power on to the interface, this boot
pub fn boot_seconds() -> Option<u64> {
    let rt = std::env::var_os("XDG_RUNTIME_DIR")?;
    read(Path::new(&rt).join("noxen-boot-ui")).trim().parse().ok().filter(|s| *s > 0)
}

/// The status bar extras the user picked, as one short text
pub fn status_text(ram: bool, temp: bool, net: bool) -> String {
    let mut parts = Vec::new();
    if net {
        let (mut rx, mut tx) = (0u64, 0u64);
        if let Ok(rd) = std::fs::read_dir("/sys/class/net") {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n == "lo" || n.starts_with("usb") || n.starts_with("rndis") {
                    continue;
                }
                rx += read(e.path().join("statistics/rx_bytes")).trim().parse::<u64>().unwrap_or(0);
                tx += read(e.path().join("statistics/tx_bytes")).trim().parse::<u64>().unwrap_or(0);
            }
        }
        let now = std::time::Instant::now();
        let s = NET_LAST.with(|l| l.replace(Some((rx, tx, now))));
        if let Some((r0, t0, i0)) = s {
            let dt = now.duration_since(i0).as_secs_f64().max(0.5);
            let speed = ((rx.saturating_sub(r0) + tx.saturating_sub(t0)) as f64 / dt) as u64;
            parts.push(if speed >= 1_048_576 { format!("{:.1} MB/s", speed as f64 / 1_048_576.0) } else { format!("{} KB/s", speed / 1024) });
        }
    }
    if ram {
        if let Some(p) = mem_pct() {
            parts.push(format!("RAM {p}%"));
        }
    }
    if temp {
        if let Some(t) = crate::care::sample_temp() {
            parts.push(format!("{t:.0}°"));
        }
    }
    parts.join("  ")
}

/// Ways to make the tablet faster, from what it measures now
pub fn optimization_report(saver: bool, ultra: bool) -> Vec<(u8, String)> {
    let s = crate::care::sample();
    let mut v = Vec::new();
    if s.swap_total_mb == 0 {
        v.push((1, "RAM swap is off: turning it on keeps more apps open (Settings, System)".to_string()));
    }
    let avail = s.mem_total_mb.saturating_sub(s.mem_used_mb);
    if avail < 300 {
        v.push((2, format!("Only {} MB of memory free: close apps you are not using", avail)));
    }
    if s.disk_free_mb < 800 {
        v.push((2, format!("System storage is almost full ({} MB free)", s.disk_free_mb)));
    }
    if s.home_free_mb < 1024 && s.home_total_mb > 0 {
        v.push((1, format!("Your storage has {} MB free", s.home_free_mb)));
    }
    if let Some(t) = s.temp_max {
        if t >= 70.0 {
            v.push((1, format!("The processor is warm ({t:.0} °C): effects get lighter by themselves")));
        }
    }
    if let Some(p) = psi_memory() {
        if p >= 10.0 {
            v.push((1, format!("Apps waited for memory {p:.0}% of the last seconds")));
        }
    }
    let (_, gov) = governors();
    if gov == "performance" && !saver {
        v.push((0, "The processor runs at full speed all the time (performance): fastest, warmest".to_string()));
    }
    if saver {
        v.push((0, "Battery Saver is on: slower graphics until you turn it off".to_string()));
    }
    if ultra {
        v.push((0, "Ultra Lite is on: the lightest drawing".to_string()));
    }
    if v.iter().all(|x| x.0 == 0) {
        v.insert(0, (0, "Nothing to fix: memory, storage and temperature are fine".to_string()));
    }
    v
}
