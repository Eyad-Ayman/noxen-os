//! Private files: taken out of the folders and kept encrypted with the
//! vault's key (see `vault`), so the storage alone shows neither what is in
//! them nor their names. Settings > Security shows and gives them back after
//! the PIN or pattern.
//!
//! One file each: "NXP1", the length of the sealed header, the header (name,
//! folder, size, day), the sealed contents. The original goes only after the
//! encrypted copy was read back from the disk and found the same.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::{files, vault};

/// Sealed and checked in memory: the tablet has 2 GB for everything
pub const MAX: u64 = 48 << 20;
const MAGIC: &[u8; 4] = b"NXP1";
const EXT: &str = "nxp";

#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Debug)]
pub struct Head {
    pub name: String,
    pub from: String,
    pub size: u64,
    pub day: String,
}

fn dir() -> PathBuf {
    crate::store::Store::data_dir().join("private")
}

fn pack(head: &[u8], body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(8 + head.len() + body.len());
    v.extend_from_slice(MAGIC);
    v.extend_from_slice(&(head.len() as u32).to_le_bytes());
    v.extend_from_slice(head);
    v.extend_from_slice(body);
    v
}

/// (sealed header, sealed contents)
fn unpack(b: &[u8]) -> Option<(&[u8], &[u8])> {
    if b.get(..4)? != MAGIC {
        return None;
    }
    let n = u32::from_le_bytes(b.get(4..8)?.try_into().ok()?) as usize;
    let end = 8usize.checked_add(n)?;
    Some((b.get(8..end)?, b.get(end..)?))
}

fn head_of(p: &Path) -> Option<Head> {
    let mut f = std::fs::File::open(p).ok()?;
    let mut top = [0u8; 8];
    f.read_exact(&mut top).ok()?;
    let n = u32::from_le_bytes(top[4..].try_into().ok()?);
    if &top[..4] != MAGIC || n > 64 * 1024 {
        return None;
    }
    let mut h = vec![0u8; n as usize];
    f.read_exact(&mut h).ok()?;
    serde_json::from_slice(&vault::open_bytes(&h)?).ok()
}

/// (file, what it is), by name. Only the headers are read
pub fn list() -> Vec<(String, Head)> {
    let Ok(rd) = std::fs::read_dir(dir()) else { return Vec::new() };
    let mut v: Vec<(String, Head)> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == EXT))
        .filter_map(|e| Some((e.file_name().to_string_lossy().to_string(), head_of(&e.path())?)))
        .collect();
    v.sort_by_key(|(_, h)| h.name.to_lowercase());
    v
}

/// Written whole and on the disk, readable by the user only
fn write_new(p: &Path, b: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(p)?;
    f.write_all(b)?;
    f.sync_all()
}

/// Moves a file in. On an error the original is where it was
pub fn put(p: &Path) -> Result<(), String> {
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).ok_or("No name")?;
    let fail = |why: &str| format!("{name}: {}", crate::i18n::tr(why));
    if !vault::unlocked() || !vault::has_pin() {
        return Err(crate::i18n::tr("Set a PIN or pattern first: private files open with it"));
    }
    let md = std::fs::symlink_metadata(p).map_err(|e| format!("{name}: {e}"))?;
    if !md.is_file() {
        return Err(fail("only files, not folders"));
    }
    if md.len() > MAX {
        return Err(fail("too big, 48 MB at most"));
    }
    if !files::allowed(p) || files::protected(p) {
        return Err(fail("system files can't be changed"));
    }
    let plain = std::fs::read(p).map_err(|e| format!("{name}: {e}"))?;
    let from = p.parent().and_then(|d| d.canonicalize().ok()).unwrap_or_default();
    let head = Head { name: name.clone(), from: from.to_string_lossy().into(), size: plain.len() as u64, day: chrono::Local::now().format("%d %b %Y").to_string() };
    let head = serde_json::to_vec(&head).map_err(|e| e.to_string())?;
    let (Some(h), Some(b)) = (vault::seal_bytes(&head), vault::seal_bytes(&plain)) else { return Err(fail("could not be encrypted")) };
    let d = dir();
    std::fs::create_dir_all(&d).map_err(|e| format!("{name}: {e}"))?;
    let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|t| t.as_nanos()).unwrap_or(0);
    let (tmp, out) = (d.join(format!("{id:x}.tmp")), d.join(format!("{id:x}.{EXT}")));
    let written = write_new(&tmp, &pack(&h, &b)).and_then(|_| std::fs::rename(&tmp, &out));
    drop((h, b));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("{name}: {e}"));
    }
    // read back before the original goes
    let same = head_of(&out).is_some()
        && std::fs::read(&out).ok().and_then(|f| unpack(&f).and_then(|(_, b)| vault::open_bytes(b))).is_some_and(|x| x == plain);
    // not files::remove: the file history would keep its name
    if !same || std::fs::remove_file(p).is_err() {
        let _ = std::fs::remove_file(&out);
        return Err(fail("nothing changed, the copy could not be checked"));
    }
    Ok(())
}

/// Back to its folder (Documents when that is gone). Its new place
pub fn take_out(file: &str) -> Result<PathBuf, String> {
    let ok = file.strip_suffix(".nxp").is_some_and(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_hexdigit()));
    if !ok {
        return Err("No such file".into());
    }
    let p = dir().join(file);
    let all = std::fs::read(&p).map_err(|e| e.to_string())?;
    let bad = || crate::i18n::tr("It could not be opened: nothing changed");
    let (h, b) = unpack(&all).ok_or_else(bad)?;
    let head: Head = vault::open_bytes(h).and_then(|h| serde_json::from_slice(&h).ok()).ok_or_else(bad)?;
    let plain = vault::open_bytes(b).ok_or_else(bad)?;
    if plain.len() as u64 != head.size || !files::valid_name(&head.name) {
        return Err(bad());
    }
    let mut to = PathBuf::from(&head.from);
    if !to.is_dir() || !files::allowed(&to) || files::protected(&to) {
        to = files::home().join("Documents");
        std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    }
    let out = files::free_name(&to, &head.name);
    if let Err(e) = write_new(&out, &plain) {
        // a full disk: the half written copy goes, the private one stays
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            let _ = std::fs::remove_file(&out);
        }
        return Err(e.to_string());
    }
    std::fs::remove_file(&p).map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout() {
        let f = pack(b"head", b"the contents");
        assert_eq!(unpack(&f), Some((&b"head"[..], &b"the contents"[..])));
        assert!(unpack(b"NXP1").is_none());
        assert!(unpack(b"PNG1\0\0\0\0").is_none());
        // a length past the end, and the longest there is
        assert!(unpack(&f[..10]).is_none());
        assert!(unpack(b"NXP1\xff\xff\xff\xffabc").is_none());
    }

    #[test]
    fn no_way_out_of_the_folder() {
        for bad in ["../vault.json", "", ".nxp", "a/b.nxp", "xyz.nxp", "12ab.tmp"] {
            assert!(take_out(bad).is_err(), "{bad}");
        }
    }
}
