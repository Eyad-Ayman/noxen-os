//! Android apps run straight on ART, as programs of this system. There is no
//! Android behind them: Android Translation Layer (its own ART, no container,
//! no second system to start) opens the APK in a process of its own, inside
//! the same sandbox as the Linux apps.
//!
//! noxen-android/<package>/  app.apk, info.json, icon.png
//! noxen-apps/<package>/     the app's own files (its home)
//! both in ~/Storage/.noxen where the device has a data partition (the system
//! one of the SM-T585 has 0.7 GB free, this one 9), else in ~/.local/share

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const RUNNER: &str = "/usr/bin/android-translation-layer";
/// The mobile apps system of older versions, until it is deleted
pub const OLD: &str = "/var/lib/waydroid";

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub package: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub code: u64,
    /// android.permission.* the app asks for
    #[serde(default)]
    pub perms: Vec<String>,
}

/// The translation layer is installed
pub fn ready() -> bool {
    Path::new(RUNNER).exists()
}

/// A package name and nothing else: it becomes the name of a folder
pub fn valid(p: &str) -> bool {
    p.len() < 200
        && p.contains('.')
        && !p.contains("..")
        && !p.starts_with(['.', '-'])
        && !p.ends_with('.')
        && p.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/nonexistent".into())
}

fn base() -> PathBuf {
    let big = home().join("Storage");
    if big.is_dir() { big.join(".noxen") } else { home().join(".local/share") }
}

fn root() -> PathBuf {
    base().join("noxen-android")
}

/// Where the APK of an app is kept
pub fn dir(pkg: &str) -> PathBuf {
    root().join(pkg)
}

/// The home of an app: everything it writes
pub fn data(pkg: &str) -> PathBuf {
    base().join("noxen-apps").join(pkg)
}

/// A folder for files on their way, on the storage: they can be larger than
/// the memory
pub fn scratch(what: &str) -> PathBuf {
    base().join("noxen-tmp").join(format!("{what}-{}", std::process::id()))
}

/// The app's files in the order ART gets them: the app itself, then its parts
pub fn files(pkg: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir(pkg)).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.starts_with("part") && n.ends_with(".apk")).collect();
    v.sort();
    v.insert(0, "app.apk".into());
    v
}

/// How an app that did not start in the usual way does (see try_new):
/// "careful", "alone" or both. Of this version of the layer only: the next
/// one may not need it
pub fn way(pkg: &str) -> String {
    let t = std::fs::read_to_string(dir(pkg).join("way")).unwrap_or_default();
    match t.split_once('\n') {
        Some((s, w)) if Some(s) == stamp().as_deref() => w.trim().to_string(),
        _ => String::new(),
    }
}

pub fn set_way(pkg: &str, way: &str) {
    let f = dir(pkg).join("way");
    if way.is_empty() {
        let _ = std::fs::remove_file(f);
    } else {
        let _ = std::fs::write(f, format!("{}\n{way}", stamp().unwrap_or_default()));
    }
}

/// What a new app wrote at a start that failed; the code made for it stays
pub fn fresh(pkg: &str) {
    if valid(pkg) {
        let _ = std::fs::remove_dir_all(storage(pkg));
    }
}

pub fn installed(pkg: &str) -> bool {
    valid(pkg) && dir(pkg).join("app.apk").exists()
}

pub fn info(pkg: &str) -> Option<Info> {
    if !installed(pkg) {
        return None;
    }
    serde_json::from_str(&std::fs::read_to_string(dir(pkg).join("info.json")).ok()?).ok()
}

/// The installed apps, by name
pub fn list() -> Vec<Info> {
    let mut v: Vec<Info> = std::fs::read_dir(root())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| info(&e.file_name().to_string_lossy()))
        .collect();
    v.sort_by_key(|i| i.name.to_lowercase());
    v
}

pub fn icon(pkg: &str) -> Option<PathBuf> {
    // the app's own in two layers fits the others best (icons.rs)
    [LOOK, "icon.png"].iter().map(|f| dir(pkg).join(f)).find(|p| std::fs::metadata(p).is_ok_and(|m| m.len() > 0))
}

const LOOK: &str = "look.png";

/// Made from the APK; an empty file says there is none in it
fn look_file(pkg: &str) {
    let b = crate::apk::icon_layers(&dir(pkg).join("app.apk")).unwrap_or_default();
    let new = dir(pkg).join("look.new");
    if std::fs::write(&new, b).is_ok() {
        let _ = std::fs::rename(&new, dir(pkg).join(LOOK));
    }
}

/// Apps from before this was done: once, away from the interface
pub fn look_files() -> bool {
    let old: Vec<_> = list().into_iter().filter(|a| !dir(&a.package).join(LOOK).exists()).collect();
    old.iter().for_each(|a| look_file(&a.package));
    !old.is_empty()
}

/// The installed app a window belongs to: its app_id is the package name
pub fn by_window(app_id: &str) -> Option<String> {
    if !app_id.contains('.') {
        return None;
    }
    std::fs::read_dir(root()).ok()?.flatten().map(|e| e.file_name().to_string_lossy().to_string()).find(|p| p.eq_ignore_ascii_case(app_id))
}

/// Put an APK in place. `name` and `icon` from the Store win over what the
/// APK says of itself. The app's files stay on an update
pub fn install(apk: &Path, name: Option<&str>, icon: Option<&Path>) -> Result<Info, String> {
    let look = crate::apk::read(apk)?;
    if !valid(&look.package) {
        return Err("Not a valid APK file".into());
    }
    if !look.runs_here() {
        return Err("This app has no version for this processor".into());
    }
    let d = dir(&look.package);
    let had = d.exists();
    // in several files: only what this tablet uses of them
    let tmp = scratch("parts");
    let parts = if crate::bundle::is_bundle(apk) {
        crate::bundle::unpack(apk, &tmp, false).inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&tmp);
        })?
    } else {
        Vec::new()
    };
    let put = || -> std::io::Result<Info> {
        std::fs::create_dir_all(&d)?;
        let new = d.join("app.apk.new");
        for old in files(&look.package).iter().skip(1) {
            let _ = std::fs::remove_file(d.join(old));
        }
        match parts.first() {
            Some(first) => std::fs::rename(first, &new)?,
            None => {
                std::fs::copy(apk, &new)?;
            }
        }
        for (i, p) in parts.iter().enumerate().skip(1) {
            std::fs::rename(p, d.join(format!("part{i:02}.apk")))?;
        }
        let _ = std::fs::remove_file(d.join("way"));
        let pic = icon.and_then(|p| std::fs::read(p).ok()).or_else(|| crate::apk::icon_png(&new)).or_else(|| files(&look.package).iter().skip(1).find_map(|p| crate::apk::icon_png_in(&new, &d.join(p))));
        if let Some(b) = pic {
            std::fs::write(d.join("icon.png"), b)?;
        }
        let i = Info {
            package: look.package.clone(),
            name: name.map(String::from).unwrap_or_else(|| look.label.clone()),
            version: look.version_name.clone(),
            code: look.version_code.max(0) as u64,
            perms: look.perms.clone(),
        };
        std::fs::write(d.join("info.json"), serde_json::to_string(&i).unwrap_or_default())?;
        // last: from here on the app counts as installed
        std::fs::rename(&new, d.join("app.apk"))?;
        Ok(i)
    };
    let res = put();
    if res.is_ok() && !parts.is_empty() {
        crate::bundle::extra_files(apk, &look.package, &storage(&look.package));
    }
    let _ = std::fs::remove_dir_all(&tmp);
    if res.is_ok() {
        look_file(&look.package);
        // until the whole of it is done the app opens on the light one
        for f in [COMPILED, CHECKED, PROFILE, USED] {
            let _ = std::fs::remove_file(data(&look.package).join(f));
        }
        compile(&look.package, How::Light);
        let pkg = look.package.clone();
        std::thread::spawn(move || compile(&pkg, How::Whole));
    }
    res.map_err(|e| {
        let _ = std::fs::remove_file(d.join("app.apk.new"));
        if !had {
            let _ = std::fs::remove_dir_all(&d);
        }
        if e.raw_os_error() == Some(28) { "Not enough free space".to_string() } else { e.to_string() }
    })
}

/// ART turns the code of Android's own part and of every app into code of
/// this processor before it runs. Left to itself it did both at the first
/// start of each app: 57 seconds for NewPipe on the SM-T585, and 75 MB of the
/// same files again in every app. The common part is made once, here, and
/// lent to the apps read only; an app's own while it installs. NewPipe's
/// first start then took 5 seconds (22/12)
///
/// noxen-art/<stamp>/  .cache/art/arm64/usr@..., args (how ART compiles an app)
const CACHE: &str = ".cache/art/arm64";
/// How the box names an app's APK, and how ART writes that in a file name
const APK_IN_BOX: &str = ".android-app/app.apk";
/// An APK with nothing in it: an empty zip
const NO_APK: [u8; 22] = [b'P', b'K', 5, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static SOCKET: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
static WARMING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Where the apps' windows go: the layer needs it to start
pub fn set_socket(s: &str) {
    *SOCKET.lock().unwrap_or_else(|e| e.into_inner()) = s.to_string();
}

/// The common part belongs to one version of ART and of the layer
fn stamp() -> Option<String> {
    let mut out = String::new();
    for f in ["/usr/lib/art/libart.so", "/usr/lib/java/dex/android_translation_layer/api-impl.jar", "/usr/lib/java/dex/art/core-oj-hostdex.jar"] {
        let m = std::fs::metadata(f).ok()?;
        let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
        out.push_str(&format!("{:x}-{t:x}-", m.len()));
    }
    Some(out.trim_end_matches('-').to_string())
}

fn common() -> Option<PathBuf> {
    Some(base().join("noxen-art").join(stamp()?))
}

/// bubblewrap arguments that lend the common part to an app
pub fn common_binds(pkg: &str) -> Vec<String> {
    let mut a = Vec::new();
    let Some(c) = common().filter(|c| c.join("args").exists()) else { return a };
    if std::fs::create_dir_all(data(pkg).join(CACHE)).is_err() {
        return a;
    }
    for e in std::fs::read_dir(c.join(CACHE)).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.starts_with("usr@") {
            // what the app once made for itself, some 80 MB, is of no use under the common one
            let own = data(pkg).join(CACHE).join(&n);
            if std::fs::symlink_metadata(&own).is_ok_and(|m| m.is_file() && m.len() > 0) {
                let _ = std::fs::remove_file(&own);
            }
            a.extend(["--ro-bind".to_string(), e.path().to_string_lossy().to_string(), home().join(CACHE).join(n).to_string_lossy().to_string()]);
        }
    }
    a
}

/// The processor so hot that the kernel slows everything down (86 C on the
/// SM-T585, 95 C reached with a large app compiling, 26/12): the compiler,
/// for which nobody waits, stops until it is cool again
fn too_hot(held: bool) -> bool {
    let t = std::fs::read_to_string("/sys/class/thermal/thermal_zone0/temp").ok().and_then(|t| t.trim().parse::<i32>().ok()).unwrap_or(0);
    t > if held { 76_000 } else { 86_000 }
}

/// A program of ART in a box: no network, `own` for its home. What it wrote
/// on both outputs, and whether it ended well
fn boxed(own: &Path, binds: &[String], prog: &[String], log: &Path, secs: u64) -> bool {
    let Ok(out) = std::fs::File::create(log) else { return false };
    let Ok(err) = out.try_clone() else { return false };
    let mut c = std::process::Command::new("nice");
    c.args(["-n", "10", "bwrap", "--die-with-parent", "--unshare-net", "--dev-bind", "/", "/"]);
    if let Ok(big) = std::fs::canonicalize(home().join("Storage")) {
        if !big.starts_with(home()) {
            c.arg("--tmpfs").arg(big);
        }
    }
    c.arg("--bind").arg(own).arg(home()).args(binds).arg("--").args(prog);
    c.env("WAYLAND_DISPLAY", SOCKET.lock().unwrap_or_else(|e| e.into_inner()).as_str())
        .env("GDK_BACKEND", "wayland")
        .env("GTK_A11Y", "none")
        .env("NO_AT_BRIDGE", "1")
        .env("ANDROID_APP_DATA_DIR", home().join(".local/share/android_translation_layer"))
        .stdin(std::process::Stdio::null())
        .stdout(out)
        .stderr(err);
    // a group of its own: it is stopped as one
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    let Ok(mut child) = c.spawn() else { return false };
    // an app of 60 MB takes minutes; the time it was held does not count
    let mut left = secs * 5;
    #[cfg(feature = "native")]
    let mut held = false;
    // the light one is waited for, it is short
    #[cfg(feature = "native")]
    let patient = prog.iter().any(|a| a == "-j4");
    #[cfg(not(feature = "native"))]
    let held = false;
    loop {
        // compiling takes half of the cores: not while an app opens
        #[cfg(feature = "native")]
        if held != (crate::ctl_wl::any_starting() || (patient && too_hot(held))) {
            held = !held;
            unsafe { libc::kill(-(child.id() as i32), if held { libc::SIGSTOP } else { libc::SIGCONT }) };
        }
        match child.try_wait() {
            Ok(Some(s)) => return s.success(),
            Ok(None) if left > 0 => {
                left -= u64::from(!held);
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// How ART compiled the empty APK, made into the same for an app's
fn args_from(log: &str) -> Option<Vec<String>> {
    let l = log.lines().find_map(|l| l.split_once("Compiling dex file: dex2oat ").map(|x| x.1).filter(|x| x.contains("/none.apk")))?;
    Some(l.replace("@none.apk@", &format!("@{}@", APK_IN_BOX.replace('/', "@"))).replace("/none.apk", &format!("/{APK_IN_BOX}")).split_whitespace().map(String::from).collect())
}

/// Make the common part unless it is there. About half a minute, once
pub fn warm() -> bool {
    let _one = WARMING.lock().unwrap_or_else(|e| e.into_inner());
    if !ready() || SOCKET.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
        return false;
    }
    let Some(dir) = common() else { return false };
    if dir.join("args").exists() {
        return true;
    }
    let Some(up) = dir.parent() else { return false };
    // of an older version, or cut short
    let _ = std::fs::remove_dir_all(up);
    if std::fs::create_dir_all(dir.join(".local/share/android_translation_layer")).is_err() || std::fs::write(dir.join("none.apk"), NO_APK).is_err() {
        return false;
    }
    // the layer makes the common part, compiles the APK and ends there: there
    // is no app in it. That it fails is expected
    let log = dir.join("log");
    boxed(&dir, &[], &[RUNNER.to_string(), home().join("none.apk").to_string_lossy().to_string()], &log, 120);
    let text = std::fs::read(&log).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default();
    let made = std::fs::read_dir(dir.join(CACHE)).into_iter().flatten().flatten().any(|e| e.file_name().to_string_lossy().ends_with("boot.art"));
    match args_from(&text).filter(|_| made) {
        Some(a) => std::fs::write(dir.join("args"), a.join("\n")).is_ok(),
        None => {
            eprintln!("art: the common part was not made, each app makes its own");
            false
        }
    }
}

/// The libraries an app runs next to, for the compiler. ART refuses code
/// compiled without them ("Found duplicate classes, falling back to
/// extracting from APK") and interprets the whole app: 2 s more at the start
/// and slower ever after. `log`: how the common part was compiled
fn context_from(log: &str) -> Option<String> {
    let find = |n: &str| log.lines().filter_map(|l| l.split_once("Compiling dex file: dex2oat ")).flat_map(|(_, a)| a.split_whitespace()).filter_map(|a| a.strip_prefix("--dex-file=")).find(|a| a.ends_with(n)).map(String::from);
    Some(format!("--class-loader-context=PCL[{}];PCL[{}]", find("/ghax.jar")?, find("/api-impl.jar")?))
}

/// Written when an app was compiled for the libraries it runs next to
const COMPILED: &str = ".cache/art/compiled-1";

/// Written when an app got the light code for them, which is enough to open
const CHECKED: &str = ".cache/art/checked-1";

/// Whether the code made for an app is of an older system. ART would compile
/// all of it before the first picture then, minutes for a big app
pub fn stale(pkg: &str) -> bool {
    let now = stamp();
    now.is_some() && ![COMPILED, CHECKED].iter().any(|f| std::fs::read_to_string(data(pkg).join(f)).ok() == now)
}

/// The app opens without it (`stale`): it runs from the APK as it is, and the
/// light code is made behind it for the next time. Whether that is possible
pub fn open_now(pkg: &str) -> bool {
    if !stale(pkg) || !common().is_some_and(|d| d.join("args").exists()) {
        return false;
    }
    let pkg = pkg.to_string();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(12));
        compile(&pkg, How::Light);
    });
    true
}

/// One light compiler at a time for the same reason
static LIGHT: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// The whole compilers run one after the other
static WHOLE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What to compile for: `Light` checks the code and is done in 3 s for
/// NewPipe, `Whole` turns all of it into code of this processor in 25-30 s.
/// The app opens as fast after the first (2.7 s and 2.6 s measured, 24/12);
/// the second makes it smoother in use, so nobody waits for it
#[derive(Clone, Copy, PartialEq)]
enum How {
    Light,
    Whole,
    /// a large app: only what it used in its first seconds, as ART wrote it
    /// down. Facebook: 2 min 16 s for 30 MB of code, open in 6.2 s and not
    /// in 10.3 (27/12)
    Used,
}

/// The arguments of the compiler for one app: `args` made for a whole one
fn compiler(args: &str, how: How) -> Option<(Vec<String>, String)> {
    let mut prog = vec!["/usr/bin/dex2oat".to_string()];
    let mut made = None;
    // next to the one in use, in its place when it is whole: the app may run
    let new = if how == How::Light { "light.dex" } else { "new.dex" };
    for a in args.lines() {
        match a.strip_prefix("--oat-file=").and_then(|f| f.rsplit_once('/')) {
            Some((d, f)) => {
                made = Some(f.trim_end_matches(".dex").to_string());
                prog.push(format!("--oat-file={d}/{new}"));
            }
            // what an app compiles by itself is light
            None if a.starts_with("--compiler-filter=") => {}
            None => prog.push(a.to_string()),
        }
    }
    match how {
        How::Light => prog.push("--compiler-filter=quicken".into()),
        // half of the eight cores stay free for who is using the device
        How::Whole => prog.extend(["--compiler-filter=speed".into(), "-j4".into()]),
        How::Used => prog.extend(["--compiler-filter=speed-profile".into(), format!("--profile-file={}", home().join(PROFILE).display()), "-j4".into()]),
    }
    Some((prog, made?))
}

/// Compile an installed app now, not at its first start. Without it the app
/// still opens, only later. Whether it is in place
fn compile(pkg: &str, how: How) -> bool {
    if !warm() {
        return false;
    }
    let _one = if how == How::Whole { &WHOLE } else { &LIGHT }.lock().unwrap_or_else(|e| e.into_inner());
    // two asked for it
    if how == How::Light && !stale(pkg) {
        return true;
    }
    let Some(dir) = common() else { return false };
    let Some(args) = std::fs::read_to_string(dir.join("args")).ok() else { return false };
    let log = std::fs::read(dir.join("log")).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default();
    // Facebook has 200 MB of code: all of it takes half an hour of heat and
    // 600 MB. Such an app runs on the light one, ART compiles what is used
    let how = if how == How::Whole && large(pkg) { How::Used } else { how };
    let written = profile(pkg);
    if how == How::Used && !wants_used(pkg) {
        let _ = std::fs::write(data(pkg).join(COMPILED), stamp().unwrap_or_default());
        return true;
    }
    let mut binds = common_binds(pkg);
    let p = |x: PathBuf| x.to_string_lossy().to_string();
    binds.extend(["--ro-bind".to_string(), p(self::dir(pkg)), p(home().join(".android-app"))]);
    let ctx = context_from(&log);
    // the parts of an app that hold code, each next to those before it
    let mut before = String::new();
    let mut all = true;
    for f in files(pkg) {
        if f != "app.apk" && !has_code(&self::dir(pkg).join(&f)) {
            continue;
        }
        let args = args.replace("/app.apk", &format!("/{f}")).replace("@app.apk@", &format!("@{f}@"));
        let ctx = ctx.as_ref().map(|c| c.replacen(']', &format!("{before}]"), 1));
        all &= compile_file(pkg, how, &args, ctx, &binds);
        before.push_str(&format!(":{}", home().join(".android-app").join(&f).display()));
    }
    if all {
        let _ = std::fs::write(data(pkg).join(if how == How::Light { CHECKED } else { COMPILED }), stamp().unwrap_or_default());
    }
    if how == How::Used {
        // also when it did not work: once for each version of the list
        let _ = std::fs::write(data(pkg).join(USED), format!("{}\n{written}", stamp().unwrap_or_default().trim()));
    }
    all
}

fn has_code(apk: &Path) -> bool {
    std::fs::File::open(apk).ok().and_then(|f| zip::ZipArchive::new(f).ok()).is_some_and(|mut z| z.by_name("classes.dex").is_ok())
}

/// What ART wrote down of an app (NOXEN_RECORD, android.atl.ATLRecord)
const PROFILE: &str = ".cache/art/app.prof";
/// The common part and the size of the list its code was made with
const USED: &str = ".cache/art/used-1";

fn profile(pkg: &str) -> u64 {
    std::fs::metadata(data(pkg).join(PROFILE)).map(|m| m.len()).unwrap_or(0)
}

/// Too much code to compile all of it
pub fn large(pkg: &str) -> bool {
    static KNOWN: std::sync::Mutex<Vec<(String, Option<std::time::SystemTime>, bool)>> = std::sync::Mutex::new(Vec::new());
    let at = std::fs::metadata(dir(pkg).join("app.apk")).and_then(|m| m.modified()).ok();
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(k) = known.iter().find(|k| k.0 == pkg && k.1 == at) {
        return k.2;
    }
    let is = code_size(pkg) > 60 << 20;
    known.retain(|k| k.0 != pkg);
    known.push((pkg.to_string(), at, is));
    is
}

/// Whether the list has something the code of a large app was not made with:
/// `kept` is what USED holds
fn newer(kept: &str, stamp: &str, written: u64) -> bool {
    let (s, n) = kept.split_once('\n').unwrap_or((kept, ""));
    written > 1000 && (s != stamp.trim() || written > n.trim().parse::<u64>().unwrap_or(0) * 5 / 4)
}

fn wants_used(pkg: &str) -> bool {
    large(pkg) && newer(&std::fs::read_to_string(data(pkg).join(USED)).unwrap_or_default(), &stamp().unwrap_or_default(), profile(pkg))
}

/// The bytes of code in an app
fn code_size(pkg: &str) -> u64 {
    let Some(mut z) = std::fs::File::open(dir(pkg).join("app.apk")).ok().and_then(|f| zip::ZipArchive::new(f).ok()) else { return 0 };
    (0..z.len()).filter_map(|i| z.by_index_raw(i).ok().filter(|e| e.name().is_ok_and(|n| n.ends_with(".dex"))).map(|e| e.size())).sum()
}

fn compile_file(pkg: &str, how: How, args: &str, ctx: Option<String>, binds: &[String]) -> bool {
    let Some((mut prog, made)) = compiler(args, how) else { return false };
    prog.extend(ctx);
    let own = data(pkg);
    let cache = own.join(CACHE);
    let apk = || std::fs::metadata(self::dir(pkg).join("app.apk")).and_then(|m| m.modified()).ok();
    let before = apk();
    let (new, log) = if how == How::Light { ("light", "light.log") } else { ("new", "compile.log") };
    let mut put = before.is_some() && boxed(&own, binds, &prog, &own.join(".cache/art").join(log), 900);
    // updated or removed meanwhile: this is the code of the old one
    put = put && apk() == before;
    for e in ["vdex", "dex"] {
        let new = cache.join(format!("{new}.{e}"));
        put = put && std::fs::rename(&new, cache.join(format!("{made}.{e}"))).is_ok();
        let _ = std::fs::remove_file(new);
    }
    if !put {
        eprintln!("art: {pkg} was not compiled ({})", if how == How::Light { "light" } else { "whole" });
    }
    put
}

/// Apps installed before (or before an update of ART) compiled anew: all of
/// them ready to open first, then the long work
pub fn compile_old() {
    let old: Vec<String> = list().into_iter().map(|i| i.package).filter(|p| std::fs::read_to_string(data(p).join(COMPILED)).ok() != stamp() || wants_used(p)).collect();
    for how in [How::Light, How::Whole] {
        for p in &old {
            compile(p, how);
        }
    }
}

/// The app and everything it kept
pub fn remove(pkg: &str) -> bool {
    if !valid(pkg) {
        return false;
    }
    let ok = std::fs::remove_dir_all(dir(pkg)).is_ok();
    let _ = std::fs::remove_dir_all(data(pkg));
    ok && !dir(pkg).exists()
}

/// (package, bytes) of every app with its files, the largest first. Slow
pub fn sizes() -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = list().into_iter().map(|i| (i.package.clone(), crate::files::dir_size(&dir(&i.package)) + crate::files::dir_size(&data(&i.package)))).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v
}

/// What this app can be given here: (key, name, hint). Only what it asks for
pub fn perms(pkg: &str) -> Vec<(&'static str, &'static str, &'static str)> {
    let asks = info(pkg).map(|i| i.perms).unwrap_or_default();
    let any = |l: &[&str]| asks.iter().any(|p| l.iter().any(|x| p.contains(x)));
    let mut v = Vec::new();
    if any(&["CAMERA"]) {
        v.push(("cam", "Camera", "Take photos and videos"));
    }
    if any(&["RECORD_AUDIO"]) {
        v.push(("mic", "Microphone", "Record sound"));
    }
    if any(&["EXTERNAL_STORAGE", "READ_MEDIA"]) {
        v.push(("files", "Photos and files", "Your pictures, music, documents and downloads"));
    }
    if any(&["INTERNET"]) {
        v.push(("net", "Network", "Wi-Fi and mobile data"));
    }
    v
}

/// The folder ANDROID_APP_DATA_DIR points to, made ready (the translation
/// layer makes only the last part of the path)
pub fn data_base(pkg: &str) -> PathBuf {
    data(pkg).join(".local/share/android_translation_layer")
}

/// The app's storage as it sees it (/sdcard)
pub fn storage(pkg: &str) -> PathBuf {
    data_base(pkg).join("app.apk_")
}

/// The user's folders by the names Android gives them
pub const SHARED: [(&str, &str); 6] = [("Downloads", "Download"), ("Documents", "Documents"), ("Pictures", "Pictures"), ("Music", "Music"), ("Videos", "Movies"), ("Photos", "DCIM")];

/// The old mobile apps system still on the storage
pub fn old_there() -> bool {
    std::fs::read_dir(OLD).map(|mut d| d.next().is_some()).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_light_compiler_leaves_the_rest_alone() {
        let args = "--dex-file=/home/user/.android-app/app.apk\n--oat-file=/h/.cache/art/arm64/home@user@.android-app@app.apk@classes.dex\n--host";
        let (l, made) = compiler(args, How::Light).unwrap();
        assert_eq!(made, "home@user@.android-app@app.apk@classes");
        assert!(l.contains(&"--oat-file=/h/.cache/art/arm64/light.dex".to_string()) && l.contains(&"--compiler-filter=quicken".to_string()));
        let (w, _) = compiler(args, How::Whole).unwrap();
        assert!(w.contains(&"--oat-file=/h/.cache/art/arm64/new.dex".to_string()) && w.iter().filter(|a| a.starts_with("--compiler-filter")).eq(["--compiler-filter=speed"]));
        assert!(compiler("--host", How::Light).is_none());
        let (u, _) = compiler(args, How::Used).unwrap();
        assert!(u.contains(&"--compiler-filter=speed-profile".to_string()) && u.iter().any(|a| a.starts_with("--profile-file=") && a.ends_with("/.cache/art/app.prof")));
    }

    #[test]
    fn a_large_app_again_when_it_used_more() {
        assert!(newer("", "a", 40000) && !newer("", "a", 0));
        assert!(!newer("a\n40000", "a\n", 40000) && !newer("a\n40000", "a", 45000));
        assert!(newer("a\n40000", "a", 60000) && newer("b\n40000", "a", 40000));
    }

    #[test]
    fn package_names() {
        assert!(valid("org.schabi.newpipe"));
        assert!(valid("com.Foo_bar.x2"));
        for p in ["", "newpipe", "..", "a..b", "../a.b", "a/b.c", ".a.b", "-a.b", "a.b.", "a b.c"] {
            assert!(!valid(p), "{p}");
        }
    }

    #[test]
    fn compile_context() {
        let l = "I/x(1): Compiling dex file: dex2oat --dex-file=/d/api-impl.jar --host\nI/x(1): Compiling dex file: dex2oat --dex-file=/d/ghax.jar --host\n";
        assert_eq!(context_from(l).unwrap(), "--class-loader-context=PCL[/d/ghax.jar];PCL[/d/api-impl.jar]");
        assert!(context_from("nothing").is_none());
    }

    #[test]
    fn compile_arguments() {
        let log = "x\nI/android-translation-layer(1): Compiling dex file: dex2oat --dex-file=/usr/lib/a.jar --host\nI/android-translation-layer(1): Compiling dex file: dex2oat --dex-file=/home/user/none.apk --oat-file=/home/user/.cache/art/arm64/home@user@none.apk@classes.dex --host\n";
        let a = args_from(log).unwrap();
        assert_eq!(a, ["--dex-file=/home/user/.android-app/app.apk", "--oat-file=/home/user/.cache/art/arm64/home@user@.android-app@app.apk@classes.dex", "--host"]);
        assert!(args_from("nothing").is_none());
    }

    #[test]
    fn the_context_of_a_part() {
        let c = "--class-loader-context=PCL[/a/ghax.jar];PCL[/a/api-impl.jar]";
        assert_eq!(c.replacen(']', ":/h/.android-app/app.apk]", 1), "--class-loader-context=PCL[/a/ghax.jar:/h/.android-app/app.apk];PCL[/a/api-impl.jar]");
    }

    #[test]
    fn info_text() {
        let i = Info { package: "a.b".into(), name: "A".into(), version: "1".into(), code: 7, perms: vec!["android.permission.CAMERA".into()] };
        assert_eq!(serde_json::from_str::<Info>(&serde_json::to_string(&i).unwrap()).unwrap(), i);
        // a file of an older version, with less in it
        assert_eq!(serde_json::from_str::<Info>(r#"{"package":"a.b","name":"A"}"#).unwrap().code, 0);
    }
}
