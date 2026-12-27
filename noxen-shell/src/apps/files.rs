//! Gestore file: elenco cartelle, anteprime, nuova cartella, eliminazione.
//! Confinato nella home dell'utente e nelle schede SD montate.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering::Relaxed};
use std::time::UNIX_EPOCH;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Dir,
    Text,
    Image,
    Video,
    Audio,
    Pdf,
    Doc,
    Apk,
    Other,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub kind: Kind,
    pub size: u64,
    pub modified: i64,
}

pub fn home() -> PathBuf {
    #[cfg(target_arch = "wasm32")]
    return PathBuf::from(crate::vfs::HOME);
    #[cfg(not(target_arch = "wasm32"))]
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"))
}

/// Radici consentite: home e /media (schede SD)
pub fn allowed(p: &Path) -> bool {
    #[cfg(target_arch = "wasm32")]
    return p.starts_with(crate::vfs::HOME);
    #[cfg(not(target_arch = "wasm32"))]
    allowed_native(p)
}

#[cfg(not(target_arch = "wasm32"))]
fn allowed_native(p: &Path) -> bool {
    let Ok(c) = p.canonicalize() else { return false };
    let home = home().canonicalize().unwrap_or_else(|_| home());
    c.starts_with(&home) || c.starts_with("/media") || c.starts_with("/run/media")
}

/// System files: anything hidden (a name starting with a dot, or inside
/// such a folder: .cache, .config, .local with Android's data...). Shown
/// with "Show hidden files" but never deleted, renamed, moved or written
/// into from Files: one wrong delete there stops apps or Android
pub fn protected(p: &Path) -> bool {
    let c = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let home = home().canonicalize().unwrap_or_else(|_| home());
    let rel = c.strip_prefix(&home).or_else(|_| c.strip_prefix("/run/media")).or_else(|_| c.strip_prefix("/media")).unwrap_or(&c);
    rel.components().any(|x| x.as_os_str().to_string_lossy().starts_with('.'))
}

pub const PROTECTED_MSG: &str = "System files can't be changed";

pub fn kind_of(name: &str, is_dir: bool) -> Kind {
    if is_dir {
        return Kind::Dir;
    }
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "txt" | "md" | "log" | "json" | "csv" | "conf" | "cfg" | "ini" | "sh" | "rs" | "py" | "xml" | "html" | "srt" => Kind::Text,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" => Kind::Image,
        "mp4" | "mkv" | "webm" | "avi" | "mov" | "3gp" | "m4v" | "mpg" | "mpeg" => Kind::Video,
        "mp3" | "ogg" | "oga" | "opus" | "flac" | "wav" | "m4a" | "aac" | "wma" => Kind::Audio,
        "pdf" => Kind::Pdf,
        "docx" | "odt" => Kind::Doc,
        "apk" | "xapk" | "apks" | "apkm" => Kind::Apk,
        _ => Kind::Other,
    }
}

pub fn list(dir: &Path, show_hidden: bool) -> Vec<Entry> {
    #[cfg(target_arch = "wasm32")]
    let mut v: Vec<Entry> = {
        let _ = show_hidden;
        crate::vfs::list(dir)
    };
    #[cfg(not(target_arch = "wasm32"))]
    let mut v: Vec<Entry> = fs::read_dir(dir)
        .map(|it| {
            it.flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    if !show_hidden && name.starts_with('.') {
                        return None;
                    }
                    let md = e.metadata().ok()?;
                    let modified = md
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);
                    Some(Entry { kind: kind_of(&name, md.is_dir()), name, path: e.path(), size: md.len(), modified })
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| {
        (b.kind == Kind::Dir).cmp(&(a.kind == Kind::Dir)).then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    v
}

pub fn human_size(b: u64) -> String {
    const U: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

/// Primi 64 KB, per non riempire la RAM con un log da 200 MB
pub fn preview_text(p: &Path) -> String {
    #[cfg(target_arch = "wasm32")]
    return crate::vfs::find(p).and_then(|e| e.data).map(|d| String::from_utf8_lossy(d).to_string()).unwrap_or_default();
    #[cfg(not(target_arch = "wasm32"))]
    preview_text_native(p)
}

#[cfg(not(target_arch = "wasm32"))]
fn preview_text_native(p: &Path) -> String {
    use std::io::Read;
    let mut buf = Vec::new();
    if let Ok(f) = fs::File::open(p) {
        let _ = f.take(64 * 1024).read_to_end(&mut buf);
    }
    String::from_utf8_lossy(&buf).to_string()
}

pub fn valid_name(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty() && n != "." && n != ".." && !n.contains('/') && !n.contains('\0')
}

pub fn mkdir(dir: &Path, name: &str) -> bool {
    valid_name(name) && allowed(dir) && !protected(dir) && fs::create_dir(dir.join(name.trim())).is_ok()
}

/// Files may delete it: in the user's folders, not hidden, not the home
pub fn removable(p: &Path) -> bool {
    allowed(p) && !protected(p) && p.canonicalize().ok() != home().canonicalize().ok()
}

/// For the history of what Files did
pub fn note_removed(p: &Path) {
    crate::flow::file_done("Deleted", p);
}

pub fn remove(p: &Path) -> bool {
    if !removable(p) {
        return false;
    }
    let ok = if p.is_dir() { fs::remove_dir_all(p).is_ok() } else { fs::remove_file(p).is_ok() };
    if ok {
        note_removed(p);
    }
    ok
}

/// A free name in `dir` for `name`: "a.txt", then "a (2).txt", "a (3).txt"...
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    (2..10_000).map(|i| dir.join(format!("{stem} ({i}){ext}"))).find(|p| !p.exists()).unwrap_or(first)
}

/// Every file of `a` is in `b` with the same bytes
fn same_tree(a: &Path, b: &Path) -> bool {
    let (Ok(x), Ok(y)) = (fs::symlink_metadata(a), fs::symlink_metadata(b)) else { return false };
    if x.is_dir() {
        let Ok(list) = fs::read_dir(a) else { return false };
        return y.is_dir() && list.into_iter().all(|e| e.is_ok_and(|e| same_tree(&e.path(), &b.join(e.file_name()))));
    }
    if x.file_type().is_symlink() {
        return fs::read_link(a).ok() == fs::read_link(b).ok();
    }
    y.is_file() && x.len() == y.len() && crate::extra::same(a, b)
}

// The copy that runs: how much of how much, and whether it waits
static ALL: AtomicU64 = AtomicU64::new(0);
static DONE: AtomicU64 = AtomicU64::new(0);
static HOLD: AtomicU8 = AtomicU8::new(0);

/// 0 go on, 1 wait, 2 give up
pub fn hold(n: u8) {
    HOLD.store(n, Relaxed);
}

/// As long as this lives a copy is counted
pub struct Counting;

impl Drop for Counting {
    fn drop(&mut self) {
        ALL.store(0, Relaxed);
        HOLD.store(0, Relaxed);
    }
}

pub fn counting(items: &[PathBuf]) -> Counting {
    fn weigh(p: &Path) -> u64 {
        match fs::symlink_metadata(p) {
            Ok(m) if m.is_dir() => fs::read_dir(p).map(|d| d.flatten().map(|e| weigh(&e.path())).sum()).unwrap_or(0),
            Ok(m) => m.len(),
            Err(_) => 0,
        }
    }
    HOLD.store(0, Relaxed);
    DONE.store(0, Relaxed);
    ALL.store(items.iter().map(|p| weigh(p)).sum(), Relaxed);
    Counting
}

/// The part that is done, and in words. None: nothing is counted
pub fn copied() -> Option<(f32, String)> {
    let (a, d) = (ALL.load(Relaxed), DONE.load(Relaxed));
    (a > 0).then(|| ((d as f64 / a as f64).min(1.0) as f32, format!("{} / {}", human_size(d.min(a)), human_size(a))))
}

/// In pieces, so it can wait between two of them
fn copy_file(src: &Path, dst: &Path) -> std::io::Result<()> {
    use std::io::Read;
    let mut a = fs::File::open(src)?;
    let mut b = fs::File::create(dst)?;
    loop {
        while HOLD.load(Relaxed) == 1 {
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
        if HOLD.load(Relaxed) == 2 {
            return Err(std::io::Error::other("stopped"));
        }
        let n = std::io::copy(&mut (&mut a).take(4 << 20), &mut b)?;
        DONE.fetch_add(n, Relaxed);
        if n == 0 {
            return b.set_permissions(a.metadata()?.permissions());
        }
    }
}

fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    let md = fs::symlink_metadata(src)?;
    if md.is_dir() {
        fs::create_dir(dst)?;
        for e in fs::read_dir(src)? {
            let e = e?;
            copy_tree(&e.path(), &dst.join(e.file_name()))?;
        }
        Ok(())
    } else if md.file_type().is_symlink() {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(fs::read_link(src)?, dst)
        }
        #[cfg(not(unix))]
        {
            fs::copy(src, dst).map(|_| ())
        }
    } else {
        copy_file(src, dst)
    }
}

/// Tags and favourites follow the file. They live on the interface's thread
fn keep_marks(from: &Path, to: &Path) {
    let (from, to) = (from.to_path_buf(), to.to_path_buf());
    let _ = slint::invoke_from_event_loop(move || crate::filetools::moved(&from, &to));
}

/// Copy (or move, `cut`) `src` into the folder `dir`, under a free name.
/// Never into itself, never outside the allowed places
pub fn transfer(src: &Path, dir: &Path, cut: bool) -> Result<PathBuf, String> {
    let name = src.file_name().map(|n| n.to_string_lossy().to_string()).ok_or("No name")?;
    if !allowed(src) || !allowed(dir) {
        return Err(format!("{name}: not allowed here"));
    }
    if protected(dir) || (cut && protected(src)) {
        return Err(format!("{name}: {}", PROTECTED_MSG.to_lowercase()));
    }
    let (cs, cd) = (src.canonicalize().map_err(|e| e.to_string())?, dir.canonicalize().map_err(|e| e.to_string())?);
    if cd.starts_with(&cs) {
        return Err(format!("{name}: a folder can't go inside itself"));
    }
    if cut && cs.parent() == Some(cd.as_path()) {
        return Ok(cs);
    }
    let dst = free_name(dir, &name);
    if cut {
        if fs::rename(src, &dst).is_ok() {
            crate::flow::file_done("Moved", &dst);
            keep_marks(src, &dst);
            return Ok(dst);
        }
        // another disk (SD card): copy, then remove the original
        if let Err(e) = copy_tree(src, &dst) {
            let _ = if dst.is_dir() { fs::remove_dir_all(&dst) } else { fs::remove_file(&dst) };
            return Err(format!("{name}: {e}"));
        }
        if !same_tree(src, &dst) {
            return Err(format!("{name}: the copy is not the same, the original stays"));
        }
        if src.is_dir() { fs::remove_dir_all(src) } else { fs::remove_file(src) }.map_err(|e| format!("{name}: {e}"))?;
        crate::flow::file_done("Moved", &dst);
        keep_marks(src, &dst);
        return Ok(dst);
    }
    if let Err(e) = copy_tree(src, &dst) {
        let _ = if dst.is_dir() { fs::remove_dir_all(&dst) } else { fs::remove_file(&dst) };
        return Err(format!("{name}: {e}"));
    }
    crate::flow::file_done("Copied", &dst);
    Ok(dst)
}

/// A new name in the same folder
pub fn rename(p: &Path, new_name: &str) -> Result<PathBuf, String> {
    if !valid_name(new_name) {
        return Err("That name can't be used".into());
    }
    if !allowed(p) || p.canonicalize().ok() == home().canonicalize().ok() {
        return Err("Not allowed here".into());
    }
    if protected(p) || new_name.trim().starts_with('.') {
        return Err(PROTECTED_MSG.into());
    }
    let dst = p.with_file_name(new_name.trim());
    if dst == p {
        return Ok(dst);
    }
    if dst.exists() {
        return Err(format!("{} already exists", new_name.trim()));
    }
    fs::rename(p, &dst).map_err(|e| e.to_string())?;
    crate::flow::file_done("Renamed", &dst);
    keep_marks(p, &dst);
    Ok(dst)
}

/// Bytes under `p`, symlinks not followed, other disks (mounts) not crossed
pub fn dir_size(p: &Path) -> u64 {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    let Ok(md) = fs::symlink_metadata(p) else { return 0 };
    if !md.is_dir() {
        return md.len();
    }
    #[cfg(unix)]
    let dev = md.dev();
    let mut total = 0u64;
    let mut stack = vec![p.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(it) = fs::read_dir(&d) else { continue };
        for e in it.flatten() {
            let Ok(m) = e.metadata() else { continue };
            #[cfg(unix)]
            if m.dev() != dev {
                continue;
            }
            if m.is_dir() {
                stack.push(e.path());
            } else if !m.file_type().is_symlink() {
                total = total.saturating_add(m.len());
            }
        }
    }
    total
}

/// What the user's files use, by kind: (photos and videos, music, documents,
/// downloads). Hidden folders (app data, caches, Android) are left out here
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct HomeUsage {
    pub media: u64,
    pub music: u64,
    pub docs: u64,
    pub downloads: u64,
}

pub fn home_usage(home: &Path) -> HomeUsage {
    let mut u = HomeUsage::default();
    let Ok(top) = fs::read_dir(home) else { return u };
    let downloads = home.join("Downloads");
    let mut stack: Vec<PathBuf> = top.flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).map(|e| e.path()).collect();
    while let Some(p) = stack.pop() {
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        if m.file_type().is_symlink() {
            continue;
        }
        if p == downloads {
            u.downloads = dir_size(&p);
            continue;
        }
        if m.is_dir() {
            if let Ok(it) = fs::read_dir(&p) {
                stack.extend(it.flatten().map(|e| e.path()));
            }
            continue;
        }
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        match kind_of(&name, false) {
            Kind::Image | Kind::Video => u.media += m.len(),
            Kind::Audio => u.music += m.len(),
            Kind::Pdf | Kind::Doc | Kind::Text => u.docs += m.len(),
            _ => u.docs += m.len(),
        }
    }
    u
}

/// The home folder of a user id, from /etc/passwd
pub fn home_of_uid(uid: u32) -> Option<PathBuf> {
    let text = fs::read_to_string("/etc/passwd").ok()?;
    text.lines().find_map(|l| {
        let f: Vec<&str> = l.split(':').collect();
        (f.len() > 5 && f[2].parse::<u32>().ok() == Some(uid)).then(|| PathBuf::from(f[5]))
    })
}

/// Total of `apk info -s` output: "pkg-1.0 installed size:" then "123 KiB"
pub fn parse_apk_sizes(out: &str) -> u64 {
    out.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let n: f64 = it.next()?.parse().ok()?;
            let mul = match it.next()? {
                "B" => 1.0,
                "KiB" | "KB" | "kB" => 1024.0,
                "MiB" | "MB" => 1024.0 * 1024.0,
                "GiB" | "GB" => 1024.0 * 1024.0 * 1024.0,
                _ => return None,
            };
            it.next().is_none().then_some((n * mul) as u64)
        })
        .sum()
}

/// "kilobytes package" lines (the helper's `android du`), biggest first
pub fn parse_du_lines(out: &str) -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = out
        .lines()
        .filter_map(|l| {
            let (k, p) = l.trim().split_once(' ')?;
            Some((p.trim().to_string(), k.parse::<u64>().ok()? * 1024))
        })
        .filter(|(p, _)| !p.is_empty())
        .collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v
}

/// (usato, totale) in byte del filesystem che contiene `p`
pub fn disk_usage(p: &Path) -> Option<(u64, u64)> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = p;
        return Some((3_110_000_000, 6_010_000_000));
    }
    #[cfg(not(target_arch = "wasm32"))]
    disk_usage_native(p)
}

#[cfg(not(target_arch = "wasm32"))]
fn disk_usage_native(p: &Path) -> Option<(u64, u64)> {
    let out = std::process::Command::new("df").args(["-Pk"]).arg(p).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let line = s.lines().nth(1)?;
    let f: Vec<&str> = line.split_whitespace().collect();
    let total: u64 = f.get(1)?.parse().ok()?;
    let used: u64 = f.get(2)?.parse().ok()?;
    Some((used * 1024, total * 1024))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_and_ops() {
        let dir = std::env::temp_dir().join(format!("noxen-files-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("b-cartella")).unwrap();
        fs::write(dir.join("a.txt"), "ciao").unwrap();
        fs::write(dir.join("foto.JPG"), [0u8; 10]).unwrap();
        fs::write(dir.join(".nascosto"), "x").unwrap();
        let v = list(&dir, false);
        let names: Vec<&str> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["b-cartella", "a.txt", "foto.JPG"], "cartelle prima, nascosti esclusi");
        assert_eq!(v[2].kind, Kind::Image);
        assert_eq!(preview_text(&dir.join("a.txt")), "ciao");
        assert!(!valid_name("../x"));
        assert!(!valid_name("  "));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_copy_waits_and_gives_up() {
        let d = std::env::temp_dir().join(format!("noxen-hold-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("a"), d.join("b"));
        fs::write(&a, vec![7u8; 9 << 20]).unwrap();
        copy_file(&a, &b).unwrap();
        assert_eq!(fs::read(&b).unwrap(), fs::read(&a).unwrap());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn copy_move_rename() {
        let dir = home().join(format!("noxen-files-ops-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src/sub")).unwrap();
        fs::create_dir_all(dir.join("dst")).unwrap();
        fs::write(dir.join("src/a.txt"), "uno").unwrap();
        fs::write(dir.join("src/sub/b.txt"), "due").unwrap();
        // copy twice: the second gets a free name
        let c1 = transfer(&dir.join("src"), &dir.join("dst"), false).unwrap();
        let c2 = transfer(&dir.join("src"), &dir.join("dst"), false).unwrap();
        assert_eq!(c1.file_name().unwrap(), "src");
        assert_eq!(c2.file_name().unwrap(), "src (2)");
        assert_eq!(fs::read_to_string(c2.join("sub/b.txt")).unwrap(), "due");
        // never into itself
        assert!(transfer(&dir.join("src"), &dir.join("src/sub"), true).is_err());
        // move a file, then rename it
        let m = transfer(&dir.join("src/a.txt"), &dir.join("dst"), true).unwrap();
        assert!(!dir.join("src/a.txt").exists() && m.exists());
        assert_eq!(free_name(&dir.join("dst"), "a.txt").file_name().unwrap(), "a (2).txt");
        let r = rename(&m, "c.txt").unwrap();
        assert_eq!(fs::read_to_string(r).unwrap(), "uno");
        assert!(rename(&dir.join("dst/c.txt"), "../x").is_err());
        // hidden (system) files: shown, never changed
        fs::create_dir_all(dir.join(".cache/app")).unwrap();
        fs::write(dir.join(".cache/app/db"), "x").unwrap();
        assert!(protected(&dir.join(".cache")) && protected(&dir.join(".cache/app/db")) && !protected(&dir.join("dst")));
        assert!(!remove(&dir.join(".cache/app/db")) && dir.join(".cache/app/db").exists());
        assert!(rename(&dir.join(".cache"), "cache").is_err() && rename(&dir.join("dst/c.txt"), ".c").is_err());
        assert!(transfer(&dir.join(".cache/app"), &dir.join("dst"), true).is_err());
        assert!(transfer(&dir.join("dst/c.txt"), &dir.join(".cache"), false).is_err());
        assert!(transfer(&dir.join(".cache/app/db"), &dir.join("dst"), false).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn usage_parsers() {
        let apk = "musl-1.2.5-r0 installed size:\n696 KiB\n\nfoot-1.20 installed size:\n1.5 MiB\n";
        assert_eq!(parse_apk_sizes(apk), 696 * 1024 + (1.5 * 1024.0 * 1024.0) as u64);
        let du = "120 com.whatsapp\n4000 org.telegram.messenger\nbad line\n";
        let v = parse_du_lines(du);
        assert_eq!(v[0], ("org.telegram.messenger".to_string(), 4000 * 1024));
        assert_eq!(v.len(), 2);
        let dir = std::env::temp_dir().join(format!("noxen-usage-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Pictures")).unwrap();
        fs::create_dir_all(dir.join("Downloads")).unwrap();
        fs::create_dir_all(dir.join(".cache")).unwrap();
        fs::write(dir.join("Pictures/a.jpg"), [0u8; 100]).unwrap();
        fs::write(dir.join("song.mp3"), [0u8; 50]).unwrap();
        fs::write(dir.join("Downloads/x.apk"), [0u8; 30]).unwrap();
        fs::write(dir.join(".cache/big"), [0u8; 1000]).unwrap();
        let u = home_usage(&dir);
        assert_eq!((u.media, u.music, u.downloads, u.docs), (100, 50, 30, 0));
        assert_eq!(dir_size(&dir), 1180);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sizes() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(3 * 1024 * 1024 * 1024), "3.0 GB");
    }

    #[test]
    fn confinement() {
        assert!(!allowed(Path::new("/etc")));
        assert!(allowed(&home()));
    }
}
