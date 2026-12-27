//! What Windows' own files say: the picture inside an .exe and the program a
//! shortcut (.lnk) opens. Read by hand, a few KB at a time: an installer can
//! be hundreds of MB.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

fn u16_at(d: &[u8], o: usize) -> Option<usize> {
    Some(u16::from_le_bytes(d.get(o..o + 2)?.try_into().ok()?) as usize)
}

fn u32_at(d: &[u8], o: usize) -> Option<usize> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize)
}

/// The resources of a program: the section, and the address it is loaded at
fn resources(f: &mut (impl Read + Seek)) -> Option<(Vec<u8>, usize)> {
    let mut head = Vec::new();
    f.by_ref().take(8192).read_to_end(&mut head).ok()?;
    if head.get(..2)? != b"MZ" {
        return None;
    }
    let pe = u32_at(&head, 0x3c)?;
    if head.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let sections = u16_at(&head, pe + 6)?;
    let table = pe + 24 + u16_at(&head, pe + 20)?;
    for i in 0..sections.min(96) {
        let s = table + i * 40;
        if head.get(s..s + 8)? == b".rsrc\0\0\0" {
            let (address, size, at) = (u32_at(&head, s + 12)?, u32_at(&head, s + 16)?, u32_at(&head, s + 20)?);
            f.seek(SeekFrom::Start(at as u64)).ok()?;
            let mut d = Vec::new();
            f.by_ref().take(size.min(48 << 20) as u64).read_to_end(&mut d).ok()?;
            return Some((d, address));
        }
    }
    None
}

/// The entries of one folder of the resources: (number, folder?, where)
fn entries(d: &[u8], dir: usize) -> Vec<(usize, bool, usize)> {
    let n = u16_at(d, dir + 12).unwrap_or(0) + u16_at(d, dir + 14).unwrap_or(0);
    (0..n.min(4096))
        .filter_map(|i| {
            let e = dir + 16 + i * 8;
            let to = u32_at(d, e + 4)?;
            Some((u32_at(d, e)?, to & 0x8000_0000 != 0, to & 0x7fff_ffff))
        })
        .collect()
}

/// The data behind an entry, in its first language
fn data(d: &[u8], base: usize, mut e: (usize, bool, usize)) -> Option<&[u8]> {
    for _ in 0..3 {
        if !e.1 {
            let at = u32_at(d, e.2)?.checked_sub(base)?;
            return d.get(at..at.checked_add(u32_at(d, e.2 + 4)?)?);
        }
        e = *entries(d, e.2).first()?;
    }
    None
}

/// The biggest picture of a program's own icon, as an .ico with only that one
fn biggest_icon(d: &[u8], base: usize) -> Option<Vec<u8>> {
    let kind = |k: usize| entries(d, 0).into_iter().find(|e| e.0 == k && e.1).map(|e| entries(d, e.2));
    let group = data(d, base, *kind(14)?.first()?)?;
    let best = (0..u16_at(group, 4)?)
        .filter_map(|i| group.get(6 + i * 14..6 + i * 14 + 14))
        // 0 is 256 across; then the most colours
        .max_by_key(|e| (if e[0] == 0 { 256 } else { e[0] as usize }, u16_at(e, 6)))?;
    let id = u16_at(best, 12)?;
    let pic = data(d, base, kind(3)?.into_iter().find(|e| e.0 == id)?)?;
    let mut ico = vec![0, 0, 1, 0, 1, 0];
    ico.extend_from_slice(&best[..8]);
    ico.extend_from_slice(&(pic.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes());
    ico.extend_from_slice(pic);
    Some(ico)
}

/// The program's icon, saved as a PNG
pub fn save_icon(exe: &Path, png: &Path) -> bool {
    let Some(ico) = std::fs::File::open(exe).ok().and_then(|mut f| resources(&mut f)).and_then(|(d, base)| biggest_icon(&d, base)) else { return false };
    let Ok(pic) = image::load_from_memory_with_format(&ico, image::ImageFormat::Ico) else { return false };
    if let Some(d) = png.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    pic.to_rgba8().save_with_format(png, image::ImageFormat::Png).is_ok()
}

/// The Windows path a shortcut opens: "C:\\Program Files\\App\\app.exe"
pub fn link_target(d: &[u8]) -> Option<String> {
    if u32_at(d, 0)? != 0x4c {
        return None;
    }
    let flags = u32_at(d, 20)?;
    let mut at = 0x4c;
    if flags & 1 != 0 {
        at += 2 + u16_at(d, at)?;
    }
    if flags & 2 == 0 {
        return None;
    }
    let info = d.get(at..at + u32_at(d, at)?)?;
    // a program on this machine, not on the network
    if u32_at(info, 8)? & 1 == 0 {
        return None;
    }
    // the wide text where there is one
    if u32_at(info, 4)? >= 0x24 {
        let from = u32_at(info, 28)?;
        let w: Vec<u16> = info.get(from..)?.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|c| *c != 0).collect();
        if !w.is_empty() {
            return Some(String::from_utf16_lossy(&w));
        }
    }
    let s: Vec<u8> = info.get(u32_at(info, 16)?..)?.iter().copied().take_while(|b| *b != 0).collect();
    (!s.is_empty()).then(|| String::from_utf8_lossy(&s).into_owned())
}

/// "C:\\Program Files\\App\\app.exe" under Wine's drive_c, whatever the case
pub fn on_disk(drive_c: &Path, target: &str) -> Option<PathBuf> {
    let rest = target.get(2..).filter(|_| target.to_lowercase().starts_with("c:"))?;
    let mut p = drive_c.to_path_buf();
    for part in rest.split(['\\', '/']).filter(|x| !x.is_empty()) {
        if part == ".." {
            return None;
        }
        let exact = p.join(part);
        p = if exact.exists() {
            exact
        } else {
            let low = part.to_lowercase();
            std::fs::read_dir(&p).ok()?.flatten().find(|e| e.file_name().to_string_lossy().to_lowercase() == low)?.path()
        };
    }
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(target: &str) -> Vec<u8> {
        let mut d = vec![0u8; 0x4c];
        d[0] = 0x4c;
        d[20] = 3;
        d.extend([4, 0, 9, 9, 9, 9]);
        let len = 0x1c + target.len() + 1;
        for v in [len, 0x1c, 1, 0, 0x1c, 0, 0] {
            d.extend((v as u32).to_le_bytes());
        }
        d.extend(target.as_bytes());
        d.push(0);
        d
    }

    #[test]
    fn a_shortcut_says_its_program() {
        assert_eq!(link_target(&link("C:\\Program Files\\A\\a.exe")).as_deref(), Some("C:\\Program Files\\A\\a.exe"));
        assert_eq!(link_target(b"no"), None);
        assert_eq!(link_target(&[0x4c, 0, 0, 0]), None);
    }

    #[test]
    fn a_program_is_found_whatever_its_case() {
        let d = std::env::temp_dir().join(format!("noxen-win-{}", std::process::id()));
        std::fs::create_dir_all(d.join("Program Files/App")).unwrap();
        std::fs::write(d.join("Program Files/App/App.EXE"), "x").unwrap();
        assert_eq!(on_disk(&d, "c:\\program files\\app\\app.exe"), Some(d.join("Program Files/App/App.EXE")));
        assert_eq!(on_disk(&d, "C:\\..\\x.exe"), None);
        assert_eq!(on_disk(&d, "D:\\x.exe"), None);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A small program with one 2x2 icon in it, and its icon read back
    #[test]
    fn a_program_shows_its_own_icon() {
        // the picture: an .ico made by the image crate, its header taken off
        let mut ico = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 200, 30, 255])).write_to(&mut ico, image::ImageFormat::Ico).unwrap();
        let ico = ico.into_inner();
        let pic = ico[22..].to_vec();
        let mut group = vec![0, 0, 1, 0, 1, 0];
        group.extend(&ico[6..18]);
        group.extend([7, 0]);
        let base = 0x3000usize;
        let mut r = vec![0u8; 0x200];
        let mut put = |o: usize, v: u32| r[o..o + 4].copy_from_slice(&v.to_le_bytes());
        // two kinds, one entry each, straight to the data
        put(12, 2 << 16);
        for (i, (kind, id, dir, leaf, at, len)) in [(3u32, 7u32, 0x40u32, 0x80u32, 0x200u32, pic.len() as u32), (14, 1, 0x60, 0x90, 0x200 + pic.len() as u32, group.len() as u32)].into_iter().enumerate() {
            put(16 + i * 8, kind);
            put(20 + i * 8, 0x8000_0000 | dir);
            put(dir as usize + 12, 1 << 16);
            put(dir as usize + 16, id);
            put(dir as usize + 20, leaf);
            put(leaf as usize, base as u32 + at);
            put(leaf as usize + 4, len);
        }
        r.extend(&pic);
        r.extend(&group);
        let mut exe = vec![0u8; 0x200];
        exe[..2].copy_from_slice(b"MZ");
        exe[0x3c] = 0x40;
        exe[0x40..0x44].copy_from_slice(b"PE\0\0");
        exe[0x46] = 1;
        let s = 0x40 + 24;
        exe[s..s + 5].copy_from_slice(b".rsrc");
        for (o, v) in [(12, base), (16, r.len()), (20, 0x200)] {
            exe[s + o..s + o + 4].copy_from_slice(&(v as u32).to_le_bytes());
        }
        exe.extend(&r);
        let d = std::env::temp_dir().join(format!("noxen-exe-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.exe"), &exe).unwrap();
        assert!(save_icon(&d.join("a.exe"), &d.join("i/a.png")));
        let i = image::open(d.join("i/a.png")).unwrap().to_rgba8();
        assert_eq!((i.dimensions(), i.get_pixel(1, 1).0), ((2, 2), [10, 200, 30, 255]));
        // a cut one: no icon, no crash
        for n in (0..exe.len()).step_by(37) {
            std::fs::write(d.join("b.exe"), &exe[..n]).unwrap();
            save_icon(&d.join("b.exe"), &d.join("i/b.png"));
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
}
