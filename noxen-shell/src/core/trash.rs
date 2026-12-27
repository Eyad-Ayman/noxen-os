//! Recently deleted: what Files deletes waits here for 30 days, then goes
//! for good. Deleting is a rename inside the user's own storage, so it is
//! instant for any size; the space comes back when it is emptied.
//!
//! One folder each in the shell's data, named by the moment (ms): "item" is
//! the file or folder as it was, "info.json" says its name and its place.
//! What is on an SD card can't be renamed into here: `put` says so and the
//! caller deletes it as before (the question in Files tells it).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::files;

pub const DAYS: u64 = 30;

#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Debug)]
pub struct Info {
    pub name: String,
    pub from: String,
}

fn dir() -> PathBuf {
    crate::store::Store::data_dir().join("trash")
}

fn now_ms() -> u64 {
    chrono::Local::now().timestamp_millis().max(0) as u64
}

/// The moment in a folder's name (None: not one of ours, never touched)
fn moment(name: &str) -> Option<u64> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    name.parse().ok()
}

fn free_id() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let t = now_ms();
    // several files in the same millisecond: one after the other
    let last = LAST.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |l| Some(t.max(l + 1))).unwrap_or(t);
    t.max(last + 1)
}

/// Its number in here, or None when it could not be moved (nothing changed)
pub fn put(p: &Path) -> Option<u64> {
    if !files::removable(p) {
        return None;
    }
    let name = p.file_name()?.to_string_lossy().to_string();
    let from = p.parent()?.canonicalize().ok()?.to_string_lossy().to_string();
    let id = free_id();
    let d = dir().join(id.to_string());
    std::fs::create_dir_all(dir()).ok()?;
    std::fs::create_dir(&d).ok()?;
    let info = serde_json::to_string(&Info { name, from }).ok()?;
    if std::fs::write(d.join("info.json"), info).is_ok() && std::fs::rename(p, d.join("item")).is_ok() {
        files::note_removed(p);
        return Some(id);
    }
    let _ = std::fs::remove_file(d.join("info.json"));
    let _ = std::fs::remove_dir(&d);
    None
}

fn info(id: u64) -> Option<Info> {
    serde_json::from_str(&std::fs::read_to_string(dir().join(id.to_string()).join("info.json")).ok()?).ok()
}

fn ids() -> Vec<u64> {
    let mut v: Vec<u64> = std::fs::read_dir(dir()).map(|d| d.flatten().filter_map(|e| moment(&e.file_name().to_string_lossy())).collect()).unwrap_or_default();
    v.sort_by(|a, b| b.cmp(a));
    v
}

fn left(id: u64, now: u64) -> u64 {
    DAYS.saturating_sub(now.saturating_sub(id) / 86_400_000)
}

/// (number, what it was, days left), the last deleted first
pub fn list() -> Vec<(u64, Info, u64)> {
    let now = now_ms();
    ids().into_iter().filter_map(|id| Some((id, info(id)?, left(id, now)))).collect()
}

/// Bytes kept. It walks folders: off the interface's thread
pub fn size() -> u64 {
    files::dir_size(&dir())
}

/// Back where it was (Documents when that folder is gone)
pub fn restore(id: u64) -> Result<PathBuf, String> {
    let d = dir().join(id.to_string());
    let i = info(id).ok_or("It is no longer here")?;
    if !files::valid_name(&i.name) {
        return Err("It is no longer here".into());
    }
    let mut to = PathBuf::from(&i.from);
    if !to.is_dir() || !files::allowed(&to) || files::protected(&to) {
        to = files::home().join("Documents");
        std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    }
    let out = files::free_name(&to, &i.name);
    std::fs::rename(d.join("item"), &out).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(d.join("info.json"));
    let _ = std::fs::remove_dir(&d);
    crate::flow::file_done("Restored", &out);
    Ok(out)
}

fn drop_one(id: u64) -> bool {
    let d = dir().join(id.to_string());
    // only a real folder of ours, never where a link points
    std::fs::symlink_metadata(&d).map(|m| m.is_dir()).unwrap_or(false) && std::fs::remove_dir_all(&d).is_ok()
}

/// For good. How many went
pub fn empty() -> usize {
    ids().into_iter().filter(|id| drop_one(*id)).count()
}

/// The ones whose 30 days are over. A clock that went back keeps them
pub fn tidy() {
    let now = now_ms();
    for id in ids().into_iter().filter(|id| left(*id, now) == 0) {
        drop_one(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_folders() {
        assert_eq!(moment("1766400000000"), Some(1766400000000));
        for bad in ["", "..", "item", "12a", "-5", "99999999999999999999999"] {
            assert_eq!(moment(bad), None, "{bad}");
        }
    }

    #[test]
    fn thirty_days() {
        let day = 86_400_000;
        let id = 1_766_400_000_000;
        assert_eq!(left(id, id), 30);
        assert_eq!(left(id, id + 29 * day), 1);
        assert_eq!(left(id, id + 30 * day), 0);
        // the clock went back
        assert_eq!(left(id, id - day), 30);
    }

    #[test]
    fn numbers_never_repeat() {
        let a: Vec<u64> = (0..50).map(|_| free_id()).collect();
        assert!(a.windows(2).all(|w| w[1] > w[0]));
    }
}
