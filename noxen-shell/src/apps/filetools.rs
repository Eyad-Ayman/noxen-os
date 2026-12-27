//! "More" for the files selected in Files: tags, favourites, a zip with a
//! password, pictures without their place, a shorter or lighter video, a
//! GIF, pictures joined, and sending to a phone. Each makes a new file; the
//! one selected is never changed. ffmpeg and 7z do the heavy part.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::files::{self, Kind};

pub const COLOURS: [(&str, u32); 6] = [("Red", 0xff453a), ("Orange", 0xff9f0a), ("Yellow", 0xffd60a), ("Green", 0x30d158), ("Blue", 0x0a84ff), ("Purple", 0xbf5af2)];

// ---------- Tags and favourites ----------

/// One line each: "3 /home/.../a.pdf" (0 favourite, 1.. a colour)
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Marks {
    pub tags: BTreeMap<PathBuf, u8>,
    pub best: Vec<PathBuf>,
}

pub fn read_marks(t: &str) -> Marks {
    let mut m = Marks::default();
    for (n, p) in t.lines().filter_map(|l| l.split_once(' ')) {
        match n.parse::<u8>() {
            Ok(0) => m.best.push(p.into()),
            Ok(n) if n as usize <= COLOURS.len() => drop(m.tags.insert(p.into(), n)),
            _ => {}
        }
    }
    m
}

pub fn write_marks(m: &Marks) -> String {
    let line = |n: u8, p: &Path| format!("{n} {}", p.display());
    m.best.iter().map(|p| line(0, p)).chain(m.tags.iter().map(|(p, n)| line(*n, p))).filter(|l| !l.contains('\n')).collect::<Vec<_>>().join("\n")
}

thread_local! {
    static MARKS: std::cell::RefCell<Option<Marks>> = const { std::cell::RefCell::new(None) };
}

fn marks_file() -> PathBuf {
    crate::store::Store::data_dir().join("marks.txt")
}

pub fn marks() -> Marks {
    MARKS.with(|m| m.borrow_mut().get_or_insert_with(|| read_marks(&std::fs::read_to_string(marks_file()).unwrap_or_default())).clone())
}

fn keep(m: Marks) {
    let _ = std::fs::write(marks_file(), write_marks(&m));
    MARKS.with(|x| *x.borrow_mut() = Some(m));
}

pub fn tag_of(p: &Path) -> u8 {
    MARKS.with(|m| m.borrow_mut().get_or_insert_with(|| read_marks(&std::fs::read_to_string(marks_file()).unwrap_or_default())).tags.get(p).copied().unwrap_or(0))
}

pub fn set_tag(list: &[PathBuf], n: u8) {
    let mut m = marks();
    for p in list {
        if n == 0 {
            m.tags.remove(p);
        } else {
            m.tags.insert(p.clone(), n);
        }
    }
    keep(m);
}

/// On or off the favourites; true when it is on now
pub fn favourite(p: &Path) -> bool {
    let mut m = marks();
    let had = m.best.iter().any(|x| x == p);
    m.best.retain(|x| x != p);
    if !had {
        m.best.insert(0, p.to_path_buf());
        m.best.truncate(40);
    }
    keep(m);
    !had
}

/// What was moved or renamed keeps its marks
pub fn moved(from: &Path, to: &Path) {
    let mut m = marks();
    let new = |p: &Path| p.strip_prefix(from).ok().map(|r| if r.as_os_str().is_empty() { to.to_path_buf() } else { to.join(r) });
    let before = m.clone();
    m.best = m.best.into_iter().map(|p| new(&p).unwrap_or(p)).collect();
    m.tags = m.tags.into_iter().map(|(p, n)| (new(&p).unwrap_or(p), n)).collect();
    if m != before {
        keep(m);
    }
}

// ---------- What a picture says about where it was taken ----------

/// The turn of a picture (1 to 8) from its EXIF
fn turn(exif: &[u8]) -> Option<u16> {
    let t = exif.strip_prefix(b"Exif\0\0")?;
    let big = t.starts_with(b"MM");
    let u16_at = |i: usize| t.get(i..i + 2).map(|b| if big { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) });
    let u32_at = |i: usize| t.get(i..i + 4).map(|b| if big { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) });
    let dir = u32_at(4)? as usize;
    let n = u16_at(dir)? as usize;
    (0..n).map(|i| dir + 2 + i * 12).find(|e| u16_at(*e) == Some(0x112)).and_then(|e| u16_at(e + 8)).filter(|v| (1..=8).contains(v))
}

/// A JPEG without EXIF, XMP and comments: no place, no camera, no date. The
/// turn stays, or it would lie on its side. The picture itself is not touched
pub fn bare_jpeg(b: &[u8]) -> Option<Vec<u8>> {
    if !b.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut out = vec![0xFF, 0xD8];
    let mut rest = Vec::new();
    let mut way = None;
    let mut i = 2;
    loop {
        let (m, k) = (*b.get(i)?, *b.get(i + 1)?);
        if m != 0xFF {
            return None;
        }
        // the picture starts here
        if k == 0xDA {
            rest.extend_from_slice(&b[i..]);
            break;
        }
        // filling between two parts
        if k == 0xFF {
            i += 1;
            continue;
        }
        let len = u16::from_be_bytes([*b.get(i + 2)?, *b.get(i + 3)?]) as usize;
        let part = b.get(i..i + 2 + len).filter(|_| len >= 2)?;
        match k {
            0xE1 => way = way.or_else(|| turn(&part[4..])),
            // comments and what editors add; the colour profile (E2) and
            // Adobe's (EE) change how it looks, they stay
            0xED | 0xFE => {}
            _ => rest.extend_from_slice(part),
        }
        i += 2 + len;
    }
    if let Some(w) = way.filter(|w| *w != 1) {
        let mut e: Vec<u8> = b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
        e.extend_from_slice(&w.to_be_bytes());
        e.extend_from_slice(&[0; 6]);
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&(e.len() as u16 + 2).to_be_bytes());
        out.extend(e);
    }
    out.extend(rest);
    Some(out)
}

/// A PNG without its text and EXIF parts
pub fn bare_png(b: &[u8]) -> Option<Vec<u8>> {
    let head = b.get(..8).filter(|h| h.starts_with(b"\x89PNG"))?;
    let mut out = head.to_vec();
    let mut i = 8;
    while i < b.len() {
        let len = u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize;
        let part = b.get(i..i.checked_add(len)?.checked_add(12)?)?;
        if !matches!(&part[4..8], b"eXIf" | b"tEXt" | b"iTXt" | b"zTXt" | b"tIME") {
            out.extend_from_slice(part);
        }
        i += len + 12;
        // the last part: without it the file is cut short
        if &part[4..8] == b"IEND" {
            return Some(out);
        }
    }
    None
}

// ---------- The work ----------

/// "a.jpg" and "small" -> a free "a small.jpg" beside it
fn beside(p: &Path, word: &str, ext: Option<&str>) -> PathBuf {
    let stem = p.file_stem().unwrap_or_default().to_string_lossy();
    let ext = ext.map(String::from).unwrap_or_else(|| p.extension().unwrap_or_default().to_string_lossy().to_string());
    files::free_name(p.parent().unwrap_or(Path::new("/")), &format!("{stem} {word}.{ext}"))
}

fn made(out: PathBuf, ok: bool) -> Result<PathBuf, String> {
    if ok && std::fs::metadata(&out).is_ok_and(|m| m.len() > 0) {
        return Ok(out);
    }
    let _ = std::fs::remove_file(&out);
    Err("It could not be made".into())
}

/// ffmpeg, behind everything else so the interface stays smooth
fn ffmpeg(before: &[&str], input: &Path, args: &[&str], out: PathBuf) -> Result<PathBuf, String> {
    let r = Command::new("nice").args(["-n", "15", "ffmpeg", "-nostdin", "-y", "-loglevel", "error"]).args(before).arg("-i").arg(input).args(args).arg(&out).output();
    match r {
        Ok(o) => {
            if !o.status.success() {
                eprintln!("ffmpeg: {}", String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or(""));
                // 127: nice did not find it
                if o.status.code() == Some(127) {
                    return Err("ffmpeg is not installed".into());
                }
            }
            made(out, o.status.success())
        }
        Err(_) => Err("ffmpeg is not installed".into()),
    }
}

pub fn no_place(p: &Path) -> Result<PathBuf, String> {
    let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if matches!(ext.as_str(), "mp4" | "mov" | "mkv" | "webm" | "3gp" | "m4v") {
        return ffmpeg(&[], p, &["-map_metadata", "-1", "-c", "copy"], beside(p, "clean", None));
    }
    let b = std::fs::read(p).map_err(|e| e.to_string())?;
    let new = bare_jpeg(&b).or_else(|| bare_png(&b)).ok_or("Only JPEG, PNG and videos")?;
    let out = beside(p, "clean", None);
    std::fs::write(&out, new).map_err(|e| e.to_string())?;
    Ok(out)
}

/// "0:10 - 1:05" -> (10, 65)
pub fn span(t: &str) -> Option<(u32, u32)> {
    let at = |x: &str| -> Option<u32> {
        let p: Vec<u32> = x.trim().split(':').map(|n| n.trim().parse().ok()).collect::<Option<_>>()?;
        (p.len() <= 3 && p.iter().skip(1).all(|n| *n < 60)).then(|| p.iter().fold(0u32, |a, n| a.saturating_mul(60).saturating_add(*n)))
    };
    let (a, b) = t.split_once(['-', '–']).or_else(|| t.trim().split_once(' '))?;
    let (a, b) = (at(a)?, at(b)?);
    (b > a).then_some((a, b))
}

pub fn trim(p: &Path, from: u32, to: u32) -> Result<PathBuf, String> {
    // no new picture is worked out: quick, from the nearest full frame
    ffmpeg(&["-ss", &from.to_string()], p, &["-t", &(to - from).to_string(), "-c", "copy", "-avoid_negative_ts", "make_zero"], beside(p, "cut", None))
}

pub fn lighter(p: &Path) -> Result<PathBuf, String> {
    let was = std::fs::metadata(p).map_err(|e| e.to_string())?.len();
    let out = ffmpeg(&[], p, &["-vf", "scale='min(1280,iw)':-2", "-c:v", "libx264", "-preset", "veryfast", "-crf", "28", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "96k", "-movflags", "+faststart"], beside(p, "small", Some("mp4")))?;
    if std::fs::metadata(&out).is_ok_and(|m| m.len() >= was) {
        let _ = std::fs::remove_file(&out);
        return Err("It is already as small as it gets".into());
    }
    Ok(out)
}

pub fn gif(p: &Path, from: u32, to: u32) -> Result<PathBuf, String> {
    // longer ones weigh more than the video itself
    let secs = (to - from).min(15);
    ffmpeg(&["-ss", &from.to_string()], p, &["-t", &secs.to_string(), "-vf", "fps=10,scale='min(420,iw)':-1:flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse"], beside(p, "loop", Some("gif")))
}

/// Songs at the loudness of the radio, so none jumps out
pub fn even(p: &Path) -> Result<PathBuf, String> {
    ffmpeg(&[], p, &["-vn", "-af", "loudnorm=I=-16:TP=-1.5:LRA=11", "-c:a", "aac", "-b:a", "192k"], beside(p, "even", Some("m4a")))
}

/// Pictures one under the other, all as wide as the narrowest
pub fn join(list: &[PathBuf]) -> Result<PathBuf, String> {
    let list = &list[..list.len().min(8)];
    let mut pics = Vec::new();
    for p in list {
        // smaller at once: eight full photos would not fit in the memory
        let i = image::ImageReader::open(p).ok().and_then(|r| r.with_guessed_format().ok()).and_then(|r| r.decode().ok()).ok_or("One of them is not a picture")?;
        pics.push(if i.width() > 1600 { i.thumbnail(1600, u32::MAX) } else { i }.to_rgb8());
    }
    let img = stack(&pics).ok_or("Choose two pictures or more")?;
    let out = beside(&list[0], "joined", Some("jpg"));
    img.save_with_format(&out, image::ImageFormat::Jpeg).map_err(|e| e.to_string())?;
    Ok(out)
}

fn stack(pics: &[image::RgbImage]) -> Option<image::RgbImage> {
    let w = pics.iter().map(|p| p.width()).min().filter(|_| pics.len() > 1)?;
    let hs: Vec<u32> = pics.iter().map(|p| (p.height() as u64 * w as u64 / p.width() as u64).max(1) as u32).collect();
    // a JPEG is no taller than this
    let total: u32 = hs.iter().sum();
    if total > 65_000 {
        return None;
    }
    let mut out = image::RgbImage::new(w, total);
    let mut y = 0;
    for (p, h) in pics.iter().zip(hs) {
        let r = if (p.width(), p.height()) == (w, h) { p.clone() } else { image::imageops::resize(p, w, h, image::imageops::FilterType::Triangle) };
        image::imageops::replace(&mut out, &r, 0, y as i64);
        y += h;
    }
    Some(out)
}

/// A zip any computer opens; with a password, AES
pub fn zip(list: &[PathBuf], password: &str) -> Result<PathBuf, String> {
    let first = list.first().ok_or("Nothing selected")?;
    let dir = first.parent().ok_or("Nothing selected")?;
    let stem = if list.len() == 1 { first.file_stem().unwrap_or_default().to_string_lossy().to_string() } else { "Files".into() };
    let out = files::free_name(dir, &format!("{stem}.zip"));
    let mut c = Command::new("nice");
    c.args(["-n", "15", "7z", "a", "-tzip", "-bd", "-y"]).current_dir(dir);
    if !password.is_empty() {
        c.args(["-mem=AES256", &format!("-p{password}")]);
    }
    c.arg("--").arg(&out).args(list.iter().filter_map(|p| p.file_name()));
    match c.output() {
        Ok(o) if o.status.code() != Some(127) => made(out, o.status.success()),
        _ => Err("7z is not installed".into()),
    }
}

pub fn packed(p: &Path) -> bool {
    matches!(p.extension().unwrap_or_default().to_string_lossy().to_lowercase().as_str(), "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "bz2" | "zst")
}

/// Into a folder of its own. "password" when it asks for one
pub fn unzip(p: &Path, password: &str) -> Result<PathBuf, String> {
    let dir = files::free_name(p.parent().ok_or("No folder")?, &p.file_stem().unwrap_or_default().to_string_lossy());
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let o = Command::new("nice").args(["-n", "15", "7z", "x", "-bd", "-y", &format!("-p{password}")]).arg(format!("-o{}", dir.display())).arg("--").arg(p).output();
    let bad = |e: &str| {
        let _ = std::fs::remove_dir_all(&dir);
        Err(e.to_string())
    };
    match o {
        Ok(o) if o.status.success() => Ok(dir),
        Ok(o) if o.status.code() == Some(127) => bad("7z is not installed"),
        Ok(o) if String::from_utf8_lossy(&[&o.stdout[..], &o.stderr[..]].concat()).to_lowercase().contains("password") => bad("password"),
        Ok(_) => bad("This file can't be opened"),
        Err(_) => bad("7z is not installed"),
    }
}

/// The SD card that is in, if any
pub fn card() -> Option<PathBuf> {
    crate::more::card_in(&std::fs::read_to_string("/proc/mounts").unwrap_or_default()).map(PathBuf::from)
}

/// (key, name, line under it) of what can be done with these
pub fn offers(list: &[PathBuf], card: bool) -> Vec<(&'static str, &'static str, &'static str)> {
    let kind = |p: &PathBuf| files::kind_of(&p.file_name().unwrap_or_default().to_string_lossy(), p.is_dir());
    let all = |k: Kind| !list.is_empty() && list.iter().all(|p| kind(p) == k);
    let one = list.len() == 1;
    let mut v = Vec::new();
    if one && !all(Kind::Dir) {
        v.push(("look", "Quick look", "Without opening it"));
    }
    if one {
        v.push(("best", "Favourite", "On or off the list of favourites"));
    }
    v.push(("tag", "Colour tag", "A coloured dot beside the name"));
    if !list.iter().any(|p| p.is_dir()) {
        v.push(("phone", "Send to a phone", "A code for its camera, on the same Wi-Fi"));
    }
    if all(Kind::Image) || all(Kind::Video) {
        v.push(("bare", "Without place and date", "A copy to share that does not say where it was taken"));
    }
    if all(Kind::Image) && list.len() > 1 {
        v.push(("join", "Join the pictures", "One under the other, eight at most"));
    }
    if all(Kind::Image) {
        v.push(("frame", "Show on the home and while charging", "For the photo widget and the photo frame"));
    }
    if all(Kind::Video) {
        if one {
            v.push(("trim", "Cut the video", "From one moment to another"));
            v.push(("gif", "Make a GIF", "Fifteen seconds at most"));
        }
        v.push(("light", "Make it lighter", "HD, a smaller file. It takes longer than the video lasts"));
    }
    if all(Kind::Audio) {
        v.push(("even", "Even out the loudness", "A copy as loud as the others"));
    }
    if one && packed(&list[0]) {
        v.push(("open", "Extract", "Into a folder of its own"));
    }
    v.push(("zip", "Compress", "A zip file"));
    v.push(("lock", "Compress with a password", "A zip file that asks for it"));
    if card {
        v.push(("card", "Move to the SD card", "The original goes once the copy is the same"));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_come_back_and_follow() {
        let t = "0 /home/u/Work\n3 /home/u/a b.pdf\n9 /home/u/no\nbroken";
        let m = read_marks(t);
        assert_eq!((m.best.len(), m.tags.len()), (1, 1));
        assert_eq!(m.tags[Path::new("/home/u/a b.pdf")], 3);
        assert_eq!(read_marks(&write_marks(&m)), m);
    }

    #[test]
    fn times_of_a_video() {
        assert_eq!(span("0:10 - 1:05"), Some((10, 65)));
        assert_eq!(span("5-20"), Some((5, 20)));
        assert_eq!(span("1:00:00 1:00:30"), Some((3600, 3630)));
        for bad in ["", "10", "20-5", "0:70-0:80", "a-b", "1:2:3:4 - 5"] {
            assert_eq!(span(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_shared_photo_says_nothing() {
        // a real JPEG with EXIF (turned, with a place), XMP and a comment in it
        let img = image::RgbImage::from_fn(24, 16, |x, y| image::Rgb([x as u8 * 9, y as u8 * 9, 90]));
        let mut j = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut j), image::ImageFormat::Jpeg).unwrap();
        let part = |k: u8, d: &[u8]| [&[0xFF, k][..], &(d.len() as u16 + 2).to_be_bytes(), d].concat();
        let exif = b"Exif\0\0II*\0\x08\0\0\0\x02\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\x25\x88\x04\0\x01\0\0\0\x99\0\0\0\0\0\0\0GPS-HERE";
        let full = [&j[..2], &part(0xE1, exif), &part(0xE1, b"http://ns.adobe.com/xap/1.0/\0CAIRO"), &part(0xFE, b"my home"), &j[2..]].concat();
        let has = |b: &[u8], w: &[u8]| b.windows(w.len()).any(|x| x == w);
        assert!(has(&full, b"GPS-HERE"));
        let clean = bare_jpeg(&full).unwrap();
        for w in [&b"GPS-HERE"[..], b"CAIRO", b"my home"] {
            assert!(!has(&clean, w));
        }
        // still the same picture, still turned
        assert_eq!(image::load_from_memory(&clean).unwrap().to_rgb8(), image::load_from_memory(&j).unwrap().to_rgb8());
        let at = clean.windows(6).position(|w| w == b"Exif\0\0").unwrap();
        assert_eq!(turn(&clean[at..]), Some(6));
        assert!(bare_jpeg(&full[..40]).is_none() && bare_jpeg(b"GIF89a").is_none());
    }

    #[test]
    fn a_png_keeps_its_picture() {
        let img = image::RgbImage::from_pixel(5, 4, image::Rgb([1, 2, 3]));
        let mut p = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut p), image::ImageFormat::Png).unwrap();
        // after the header (8 + 25 bytes)
        let text = [&5u32.to_be_bytes()[..], b"tEXt", b"CAIRO", &[0; 4]].concat();
        let full = [&p[..33], &text, &p[33..]].concat();
        let clean = bare_png(&full).unwrap();
        assert_eq!(clean, p);
        assert!(bare_png(&full[..50]).is_none());
    }

    #[test]
    fn pictures_are_stacked() {
        let a = image::RgbImage::from_pixel(10, 10, image::Rgb([255, 0, 0]));
        let b = image::RgbImage::from_pixel(20, 10, image::Rgb([0, 255, 0]));
        let s = stack(&[a.clone(), b]).unwrap();
        assert_eq!((s.width(), s.height()), (10, 15));
        assert_eq!((s.get_pixel(5, 5).0, s.get_pixel(5, 12).0), ([255, 0, 0], [0, 255, 0]));
        assert!(stack(&[a]).is_none());
    }

    /// With ffmpeg here: a video cut, lighter and as a GIF
    #[test]
    fn videos_with_ffmpeg() {
        let d = std::env::temp_dir().join(format!("noxen-ft-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let v = d.join("v.mp4");
        let made = Command::new("ffmpeg").args(["-nostdin", "-y", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=640x360:rate=25:duration=6", "-c:v", "libx264", "-qp", "5", "-g", "25"]).arg(&v).status().is_ok_and(|s| s.success());
        if !made {
            eprintln!("no ffmpeg here, skipped");
            let _ = std::fs::remove_dir_all(&d);
            return;
        }
        let cut = trim(&v, 1, 3).unwrap();
        let small = lighter(&v).unwrap();
        let g = gif(&v, 0, 2).unwrap();
        assert!(cut.ends_with("v cut.mp4") && g.ends_with("v loop.gif"));
        let len = |p: &Path| std::fs::metadata(p).unwrap().len();
        assert!(len(&cut) < len(&v) && len(&small) < len(&v));
        assert!(std::fs::read(&g).unwrap().starts_with(b"GIF89a"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
