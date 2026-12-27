//! Lettura di un APK prima di installarlo: pacchetto, versione, SDK minimo,
//! nome e architetture delle librerie native (il 735 è a 32 bit: serve armeabi-v7a).

use std::io::Read;
use std::path::Path;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct ApkInfo {
    pub package: String,
    pub label: String,
    pub version_name: String,
    pub version_code: i64,
    pub min_sdk: i64,
    pub abis: Vec<String>,
    pub size: u64,
    /// android.permission.* it asks for
    pub perms: Vec<String>,
    /// the name and the icon kept in the resources (0 none)
    pub label_res: u32,
    pub icon_res: u32,
}

impl ApkInfo {
    /// Nessuna libreria nativa (gira ovunque) oppure librerie anche a 32 bit
    pub fn runs_on_armv7(&self) -> bool {
        self.abis.is_empty() || self.abis.iter().any(|a| a == "armeabi-v7a" || a == "armeabi")
    }

    /// ART here is 64-bit only: no native code, or 64-bit code
    pub fn runs_on_arm64(&self) -> bool {
        self.abis.is_empty() || self.abis.iter().any(|a| a == "arm64-v8a")
    }

    /// The check for the processor this shell was built for
    pub fn runs_here(&self) -> bool {
        if cfg!(target_arch = "aarch64") { self.runs_on_arm64() } else { self.runs_on_armv7() }
    }
}

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

/// Pool di stringhe del formato XML binario di Android
fn string_pool(b: &[u8], start: usize) -> Option<Vec<String>> {
    let count = u32_at(b, start + 8)? as usize;
    let flags = u32_at(b, start + 16)?;
    let strings_start = u32_at(b, start + 20)? as usize;
    let utf8 = flags & 0x100 != 0;
    let header = u16_at(b, start + 2)? as usize;
    let mut out = Vec::with_capacity(count);
    for i in 0..count.min(100_000) {
        let off = u32_at(b, start + header + i * 4)? as usize;
        let mut p = start + strings_start + off;
        if utf8 {
            // lunghezza in caratteri, poi in byte (uno o due byte ciascuna)
            let c = *b.get(p)?;
            p += if c & 0x80 != 0 { 2 } else { 1 };
            let mut n = *b.get(p)? as usize;
            if n & 0x80 != 0 {
                n = ((n & 0x7f) << 8) | *b.get(p + 1)? as usize;
                p += 2;
            } else {
                p += 1;
            }
            out.push(String::from_utf8_lossy(b.get(p..p + n)?).into_owned());
        } else {
            let mut n = u16_at(b, p)? as usize;
            p += 2;
            if n & 0x8000 != 0 {
                n = ((n & 0x7fff) << 16) | u16_at(b, p)? as usize;
                p += 2;
            }
            let units: Vec<u16> = (0..n).filter_map(|k| u16_at(b, p + k * 2)).collect();
            out.push(String::from_utf16_lossy(&units));
        }
    }
    Some(out)
}

/// Estrae dal manifest binario gli attributi che ci servono
pub fn parse_manifest(b: &[u8], info: &mut ApkInfo) -> Option<()> {
    if u16_at(b, 0)? != 0x0003 {
        return None;
    }
    let total = (u32_at(b, 4)? as usize).min(b.len());
    let mut pos = u16_at(b, 2)? as usize;
    let mut strings: Vec<String> = Vec::new();
    let s = |strings: &Vec<String>, i: u32| strings.get(i as usize).cloned().unwrap_or_default();
    while pos + 8 <= total {
        let kind = u16_at(b, pos)?;
        let size = u32_at(b, pos + 4)? as usize;
        if size == 0 {
            break;
        }
        match kind {
            0x0001 => strings = string_pool(b, pos)?,
            0x0102 => {
                let tag = s(&strings, u32_at(b, pos + 20)?);
                let attr_start = u16_at(b, pos + 24)? as usize;
                let attr_size = u16_at(b, pos + 26)? as usize;
                let attr_count = u16_at(b, pos + 28)? as usize;
                for k in 0..attr_count {
                    let a = pos + 16 + attr_start + k * attr_size.max(20);
                    let name = s(&strings, u32_at(b, a + 4)?);
                    let raw = u32_at(b, a + 8)?;
                    let dtype = *b.get(a + 15)?;
                    let data = u32_at(b, a + 16)?;
                    let text = if raw != u32::MAX { Some(s(&strings, raw)) } else if dtype == 0x03 { Some(s(&strings, data)) } else { None };
                    let int = if (0x10..=0x11).contains(&dtype) { Some(data as i32 as i64) } else { None };
                    match (tag.as_str(), name.as_str()) {
                        ("manifest", "package") => info.package = text.unwrap_or_default(),
                        ("manifest", "versionName") => info.version_name = text.or(int.map(|i| i.to_string())).unwrap_or_default(),
                        ("manifest", "versionCode") => info.version_code = int.or(text.and_then(|t| t.parse().ok())).unwrap_or(0),
                        ("uses-sdk", "minSdkVersion") => info.min_sdk = int.or(text.and_then(|t| t.parse().ok())).unwrap_or(0),
                        ("uses-permission", "name") => {
                            if let Some(t) = text.and_then(|t| t.strip_prefix("android.permission.").map(String::from)) {
                                info.perms.push(t);
                            }
                        }
                        ("application", "icon") if dtype == 0x01 => info.icon_res = data,
                        ("application", "label") if dtype == 0x01 => info.label_res = data,
                        ("application", "label") => {
                            if let Some(t) = text.filter(|t| !t.is_empty()) {
                                info.label = t;
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        pos += size;
    }
    Some(())
}

/// An app in several files: what its own part says, the processors of all
#[cfg(not(target_arch = "wasm32"))]
fn read_bundle(path: &Path) -> Result<ApkInfo, String> {
    let tmp = crate::art::scratch("look");
    let res = crate::bundle::unpack(path, &tmp, true).and_then(|p| read(p.first().ok_or("Not a valid app file")?));
    let _ = std::fs::remove_dir_all(&tmp);
    let mut i = res?;
    if i.label == "part0" {
        i.label = path.file_stem().map(|s| s.to_string_lossy().replace(['_', '-'], " ")).unwrap_or_default();
    }
    if let Some(zip) = std::fs::File::open(path).ok().and_then(|f| zip::ZipArchive::new(f).ok()) {
        for n in zip.file_names().filter_map(|n| n.ok().map(|n| n.to_lowercase())) {
            for (part, abi) in [("arm64_v8a", "arm64-v8a"), ("armeabi_v7a", "armeabi-v7a"), ("x86_64", "x86_64")] {
                if n.ends_with(".apk") && n.contains(part) && !i.abis.iter().any(|a| a == abi) {
                    i.abis.push(abi.into());
                }
            }
        }
    }
    i.size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(i.size);
    Ok(i)
}

pub fn read(path: &Path) -> Result<ApkInfo, String> {
    #[cfg(target_arch = "wasm32")]
    let bytes: Vec<u8> = crate::vfs::find(path).and_then(|e| e.data).map(|d| d.to_vec()).ok_or_else(|| "File not found".to_string())?;
    #[cfg(not(target_arch = "wasm32"))]
    if crate::bundle::is_bundle(path) {
        return read_bundle(path);
    }
    #[cfg(target_arch = "wasm32")]
    let (size, bytes) = (bytes.len() as u64, std::io::Cursor::new(bytes));
    // read where it lies: TikTok's file is 500 MB, a quarter of the memory
    #[cfg(not(target_arch = "wasm32"))]
    let bytes = std::fs::File::open(path).map_err(|e| e.to_string())?;
    #[cfg(not(target_arch = "wasm32"))]
    let size = bytes.metadata().map(|m| m.len()).unwrap_or(0);
    let mut zip = zip::ZipArchive::new(bytes).map_err(|_| "Not a valid APK file".to_string())?;
    let mut info = ApkInfo { size, ..Default::default() };
    let mut abis: Vec<String> = Vec::new();
    let names: Vec<String> = zip.file_names().filter_map(|n| n.ok().map(|n| n.to_string())).collect();
    for name in names.iter() {
        {
            if let Some(rest) = name.strip_prefix("lib/") {
                if let Some(abi) = rest.split('/').next() {
                    if name.ends_with(".so") && !abis.iter().any(|a| a == abi) {
                        abis.push(abi.to_string());
                    }
                }
            }
        }
    }
    info.abis = abis;
    let mut buf = Vec::new();
    zip.by_name("AndroidManifest.xml").map_err(|_| "Missing AndroidManifest.xml".to_string())?.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    parse_manifest(&buf, &mut info).ok_or_else(|| "Unreadable manifest".to_string())?;
    if info.label.is_empty() && info.label_res != 0 {
        let mut b = Vec::new();
        if zip.by_name("resources.arsc").ok().and_then(|mut f| f.read_to_end(&mut b).ok()).is_some() {
            info.label = Table::new(&b).and_then(|t| t.text(info.label_res)).unwrap_or_default();
        }
    }
    if info.label.is_empty() {
        info.label = path.file_stem().map(|s| s.to_string_lossy().replace(['_', '-'], " ")).unwrap_or_default();
    }
    Ok(info)
}

/// One value of a resource: language, density, kind and value
#[derive(Debug, Clone, Copy, PartialEq)]
struct Res {
    lang: u32,
    density: u16,
    kind: u8,
    data: u32,
}

/// resources.arsc: only what the name and the icon of the app need
struct Table<'a> {
    b: &'a [u8],
    strings: Vec<String>,
    /// (first id of the type, where its chunk begins)
    types: Vec<(u32, usize)>,
}

impl<'a> Table<'a> {
    fn new(b: &'a [u8]) -> Option<Table<'a>> {
        if u16_at(b, 0)? != 0x0002 {
            return None;
        }
        let mut t = Table { b, strings: Vec::new(), types: Vec::new() };
        let mut pos = u16_at(b, 2)? as usize;
        while pos + 8 <= b.len() {
            let (kind, size) = (u16_at(b, pos)?, u32_at(b, pos + 4)? as usize);
            if size < 8 {
                break;
            }
            match kind {
                0x0001 if t.strings.is_empty() => t.strings = string_pool(b, pos)?,
                0x0200 => {
                    let pkg = u32_at(b, pos + 8)? << 24;
                    let mut p = pos + u16_at(b, pos + 2)? as usize;
                    while p + 20 <= (pos + size).min(b.len()) {
                        let n = u32_at(b, p + 4)? as usize;
                        if n < 8 {
                            break;
                        }
                        if u16_at(b, p)? == 0x0201 {
                            t.types.push((pkg | (b[p + 8] as u32) << 16, p));
                        }
                        p += n;
                    }
                }
                _ => {}
            }
            pos += size;
        }
        Some(t)
    }

    /// Every value of a resource, one for each language and density
    fn values(&self, id: u32) -> Vec<Res> {
        self.types.iter().filter(|(t, _)| *t == id & 0xffff_0000).filter_map(|(_, p)| self.value(*p, id & 0xffff)).collect()
    }

    fn value(&self, p: usize, i: u32) -> Option<Res> {
        let b = self.b;
        let (flags, count, start) = (*b.get(p + 9)?, u32_at(b, p + 12)?, u32_at(b, p + 16)? as usize);
        let offs = p + u16_at(b, p + 2)? as usize;
        let off = if flags & 1 != 0 {
            // only the ones that are there: (number, place / 4)
            (0..count as usize).find(|k| u16_at(b, offs + k * 4).map(u32::from) == Some(i)).and_then(|k| u16_at(b, offs + k * 4 + 2)).map(|o| o as usize * 4)?
        } else if i >= count {
            return None;
        } else if flags & 2 != 0 {
            u16_at(b, offs + i as usize * 2).filter(|o| *o != u16::MAX)? as usize * 4
        } else {
            u32_at(b, offs + i as usize * 4).filter(|o| *o != u32::MAX)? as usize
        };
        let e = p + start + off;
        let f = u16_at(b, e + 2)?;
        let (kind, data) = if f & 8 != 0 {
            ((f >> 8) as u8, u32_at(b, e + 4)?)
        } else if f & 1 != 0 {
            return None;
        } else {
            let v = e + u16_at(b, e)? as usize;
            (*b.get(v + 3)?, u32_at(b, v + 4)?)
        };
        Some(Res { lang: u32_at(b, p + 28)?, density: u16_at(b, p + 34)?, kind, data })
    }

    fn all_text(&self, id: u32, deep: u8) -> Vec<(Res, String)> {
        let mut out = Vec::new();
        for r in self.values(id) {
            if r.kind == 0x03 {
                out.extend(self.strings.get(r.data as usize).map(|s| (r, s.clone())));
            } else if r.kind == 0x01 && deep < 4 && r.data != id {
                out.extend(self.all_text(r.data, deep + 1));
            }
        }
        out
    }

    /// In the app's own language (English for nearly all)
    fn text(&self, id: u32) -> Option<String> {
        let v = self.all_text(id, 0);
        v.iter().find(|(r, _)| r.lang == 0).or(v.first()).map(|(_, s)| s.clone()).filter(|s| !s.trim().is_empty())
    }

    /// Picture files of the icon, the best size first
    fn pictures(&self, id: u32) -> Vec<String> {
        let mut v = self.all_text(id, 0);
        v.retain(|(_, s)| !s.to_lowercase().ends_with(".xml"));
        v.sort_by_key(|(r, _)| (r.density as i32 - 480).abs());
        v.into_iter().map(|(_, s)| s).collect()
    }
}

/// The icon of an APK as a PNG of 192 px at most. None: it is only drawn
/// with shapes (the shell shows the first letter then)
pub fn icon_png(path: &Path) -> Option<Vec<u8>> {
    icon_png_in(path, path)
}

/// The same with the pictures in another part of the app (`pictures`)
pub fn icon_png_in(path: &Path, pictures: &Path) -> Option<Vec<u8>> {
    let mut info = ApkInfo::default();
    {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(path).ok()?).ok()?;
        let mut b = Vec::new();
        zip.by_name("AndroidManifest.xml").ok()?.take(48 << 20).read_to_end(&mut b).ok()?;
        parse_manifest(&b, &mut info)?;
    }
    let path = pictures;
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).ok()?).ok()?;
    let mut get = |n: &str| -> Option<Vec<u8>> {
        let mut b = Vec::new();
        zip.by_name(n).ok()?.take(48 << 20).read_to_end(&mut b).ok()?;
        Some(b)
    };
    let arsc = get("resources.arsc")?;
    for n in Table::new(&arsc)?.pictures(info.icon_res) {
        if let Some(im) = get(&n).and_then(|b| image::load_from_memory(&b).ok()) {
            let mut out = std::io::Cursor::new(Vec::new());
            im.thumbnail(192, 192).write_to(&mut out, image::ImageFormat::Png).ok()?;
            return Some(out.into_inner());
        }
    }
    None
}

/// Android's icon in two layers (behind, in front), each larger than what is
/// seen: put together as a full square, no shape cut. None: the app has none
#[cfg(not(target_arch = "wasm32"))]
pub fn icon_layers(path: &Path) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).ok()?).ok()?;
    let mut get = |n: &str| -> Option<Vec<u8>> {
        let mut b = Vec::new();
        zip.by_name(n).ok()?.take(48 << 20).read_to_end(&mut b).ok()?;
        Some(b)
    };
    let mut info = ApkInfo::default();
    parse_manifest(&get("AndroidManifest.xml")?, &mut info)?;
    let arsc = get("resources.arsc")?;
    let t = Table::new(&arsc)?;
    let xml = t.all_text(info.icon_res, 0).into_iter().map(|(_, s)| s).filter(|s| s.ends_with(".xml")).find_map(|n| elements(&get(&n)?).filter(|e| e.first().is_some_and(|e| e.0 == "adaptive-icon")))?;
    let mut layer = |tag: &str| -> Option<image::RgbaImage> {
        let i = xml.iter().position(|e| e.0 == tag)?;
        // named, or written inside it
        let id = attr(&xml[i].1, "drawable").or_else(|| xml[i + 1..].iter().take_while(|e| !e.0.starts_with('/')).find_map(|e| attr(&e.1, "drawable")))?;
        drawable(&t, &mut get, id, 0)
    };
    let front = layer("foreground")?;
    let mut all = layer("background").unwrap_or_else(|| image::RgbaImage::from_pixel(LAYER, LAYER, image::Rgba([255; 4])));
    image::imageops::overlay(&mut all, &front, 0, 0);
    // 72 of the 108 points are what a launcher shows
    let seen = image::imageops::crop_imm(&all, LAYER / 6, LAYER / 6, LAYER * 2 / 3, LAYER * 2 / 3).to_image();
    let mut out = std::io::Cursor::new(Vec::new());
    seen.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

#[cfg(not(target_arch = "wasm32"))]
const LAYER: u32 = 288;

#[cfg(not(target_arch = "wasm32"))]
fn attr(a: &[Attr], n: &str) -> Option<Attr> {
    a.iter().find(|a| a.0 == n).cloned()
}

/// Red, green, blue, alpha of a colour written in a value, or named by it
#[cfg(not(target_arch = "wasm32"))]
fn colour(t: &Table, kind: u8, data: u32, deep: u8) -> Option<[u8; 4]> {
    match kind {
        0x1c..=0x1f => Some([(data >> 16) as u8, (data >> 8) as u8, data as u8, (data >> 24) as u8]),
        0x01 if data >> 16 == 0x0106 => match data & 0xffff {
            0x0b => Some([255; 4]),
            0x0c => Some([0, 0, 0, 255]),
            0x0d => Some([0; 4]),
            _ => None,
        },
        0x01 if deep < 5 => t.values(data).iter().find_map(|r| colour(t, r.kind, r.data, deep + 1)),
        _ => None,
    }
}

/// One layer as pixels: a colour, a picture, or a drawing made of shapes
#[cfg(not(target_arch = "wasm32"))]
fn drawable(t: &Table, get: &mut dyn FnMut(&str) -> Option<Vec<u8>>, a: Attr, deep: u8) -> Option<image::RgbaImage> {
    if let Some(c) = colour(t, a.2, a.3, 0) {
        return Some(image::RgbaImage::from_pixel(LAYER, LAYER, image::Rgba(c)));
    }
    if a.2 != 0x01 || deep > 3 {
        return None;
    }
    for f in t.pictures(a.3) {
        if let Some(i) = get(&f).and_then(|b| image::load_from_memory(&b).ok()) {
            return Some(i.resize_exact(LAYER, LAYER, image::imageops::FilterType::Triangle).to_rgba8());
        }
    }
    let files: Vec<String> = t.all_text(a.3, 0).into_iter().map(|(_, s)| s).filter(|s| s.ends_with(".xml")).collect();
    for f in files {
        let Some(e) = get(&f).and_then(|b| elements(&b)) else { continue };
        match e.first().map(|e| e.0.as_str()) {
            Some("vector") => {
                if let Some(i) = vector(t, get, &e).and_then(|s| crate::icons::svg(&s, LAYER)) {
                    return Some(i);
                }
            }
            Some("inset") => {
                let of = attr(&e[0].1, "drawable")?;
                let part = |n: &str| attr(&e[0].1, n).filter(|a| a.2 == 0x06).map(|a| fraction(a.3));
                let all = part("inset").unwrap_or(0.0);
                let (l, u, r, d) = (part("insetLeft").unwrap_or(all), part("insetTop").unwrap_or(all), part("insetRight").unwrap_or(all), part("insetBottom").unwrap_or(all));
                let i = drawable(t, get, of, deep + 1)?;
                let n = LAYER as f32;
                let (w, h) = (((1.0 - l - r) * n).clamp(1.0, 2.0 * n) as u32, ((1.0 - u - d) * n).clamp(1.0, 2.0 * n) as u32);
                let mut out = image::RgbaImage::new(LAYER, LAYER);
                image::imageops::overlay(&mut out, &image::imageops::resize(&i, w, h, image::imageops::FilterType::Triangle), (l * n) as i64, (u * n) as i64);
                return Some(out);
            }
            Some("layer-list") => {
                let mut out = image::RgbaImage::new(LAYER, LAYER);
                for i in e.iter().filter(|e| e.0 == "item" || e.0 == "bitmap").filter_map(|e| attr(&e.1, "drawable").or_else(|| attr(&e.1, "src"))).take(8) {
                    image::imageops::overlay(&mut out, &drawable(t, get, i, deep + 1)?, 0, 0);
                }
                return Some(out);
            }
            Some("shape") => {
                let solid = e.iter().find(|e| e.0 == "solid").and_then(|e| attr(&e.1, "color")).and_then(|a| colour(t, a.2, a.3, 0));
                let g = e.iter().find(|e| e.0 == "gradient");
                let of = |n: &str| g.and_then(|g| attr(&g.1, n)).and_then(|a| colour(t, a.2, a.3, 0));
                let first = of("startColor").or(solid)?;
                let last = of("endColor").unwrap_or(first);
                return Some(image::RgbaImage::from_fn(LAYER, LAYER, |_, y| image::Rgba([0, 1, 2, 3].map(|k| (first[k] as f32 + (last[k] as f32 - first[k] as f32) * y as f32 / LAYER as f32) as u8))));
            }
            _ => {}
        }
    }
    None
}

/// A share of something, as Android writes it
#[cfg(not(target_arch = "wasm32"))]
fn fraction(v: u32) -> f32 {
    ((v & 0xffff_ff00) as i32 as f32) / 256.0 * [1.0, 1.0 / 128.0, 1.0 / 32768.0, 1.0 / 8_388_608.0][((v >> 4) & 3) as usize]
}

/// Android's vector drawing as an SVG
#[cfg(not(target_arch = "wasm32"))]
fn vector(t: &Table, get: &mut dyn FnMut(&str) -> Option<Vec<u8>>, e: &[(String, Vec<Attr>)]) -> Option<String> {
    use std::fmt::Write;
    let num = |a: &[Attr], n: &str, or: f32| match attr(a, n) {
        Some((_, _, 0x04, v)) => Some(f32::from_bits(v)).filter(|v| v.is_finite()).unwrap_or(or),
        Some((_, _, 0x10 | 0x11, v)) => v as i32 as f32,
        _ => or,
    };
    // only what a path is made of gets into the text
    let data = |a: &[Attr]| -> Option<String> {
        let (_, s, k, v) = attr(a, "pathData")?;
        let s = s.or_else(|| (k == 0x01).then(|| t.text(v)).flatten())?;
        (s.len() < 400_000).then(|| s.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | ',' | '.' | '-' | '+')).collect())
    };
    let root = &e.first()?.1;
    let (w, h) = (num(root, "viewportWidth", 0.0), num(root, "viewportHeight", 0.0));
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let mut out = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\"><g opacity=\"{}\">", num(root, "alpha", 1.0).clamp(0.0, 1.0));
    // how many are open in each group: a cut lasts until its group ends
    let mut open = vec![0usize];
    let mut n = 0;
    for (tag, a) in &e[1..] {
        match tag.as_str() {
            "group" => {
                let (px, py) = (num(a, "pivotX", 0.0), num(a, "pivotY", 0.0));
                let _ = write!(out, "<g transform=\"translate({} {}) rotate({}) scale({} {}) translate({} {})\">", num(a, "translateX", 0.0) + px, num(a, "translateY", 0.0) + py, num(a, "rotation", 0.0), num(a, "scaleX", 1.0), num(a, "scaleY", 1.0), -px, -py);
                open.push(1);
            }
            "/group" => {
                for _ in 0..open.pop().filter(|_| !open.is_empty())? {
                    out.push_str("</g>");
                }
            }
            "clip-path" => {
                if let Some(d) = data(a) {
                    n += 1;
                    let _ = write!(out, "<clipPath id=\"c{n}\"><path d=\"{d}\"/></clipPath><g clip-path=\"url(#c{n})\">");
                    *open.last_mut()? += 1;
                }
            }
            "path" => {
                let Some(d) = data(a) else { continue };
                let mut paint = |name: &str, alpha: &str| -> String {
                    let Some(c) = attr(a, name) else { return format!("{name}=\"none\"").replace("Color", "") };
                    let kind = name.trim_end_matches("Color");
                    let op = num(a, alpha, 1.0).clamp(0.0, 1.0);
                    if let Some(c) = colour(t, c.2, c.3, 0) {
                        return format!("{kind}=\"rgb({},{},{})\" {kind}-opacity=\"{}\"", c[0], c[1], c[2], c[3] as f32 / 255.0 * op);
                    }
                    // a gradient, in a file of its own
                    n += 1;
                    let g = t.all_text(c.3, 0).into_iter().find(|(_, s)| s.ends_with(".xml")).and_then(|(_, f)| get(&f)).and_then(|b| elements(&b));
                    match g.and_then(|g| gradient(t, &g, n)) {
                        Some(g) => {
                            out.push_str(&g);
                            format!("{kind}=\"url(#g{n})\" {kind}-opacity=\"{op}\"")
                        }
                        None => format!("{kind}=\"none\""),
                    }
                };
                let (fill, stroke) = (paint("fillColor", "fillAlpha"), paint("strokeColor", "strokeAlpha"));
                let cap = ["butt", "round", "square"][(num(a, "strokeLineCap", 0.0) as usize).min(2)];
                let join = ["miter", "round", "bevel"][(num(a, "strokeLineJoin", 0.0) as usize).min(2)];
                let rule = if num(a, "fillType", 0.0) == 1.0 { "evenodd" } else { "nonzero" };
                let _ = write!(out, "<path d=\"{d}\" {fill} fill-rule=\"{rule}\" {stroke} stroke-width=\"{}\" stroke-linecap=\"{cap}\" stroke-linejoin=\"{join}\"/>", num(a, "strokeWidth", 0.0).max(0.0));
            }
            _ => {}
        }
    }
    for _ in 0..open.iter().sum::<usize>() {
        out.push_str("</g>");
    }
    out.push_str("</g></svg>");
    Some(out)
}

#[cfg(not(target_arch = "wasm32"))]
fn gradient(t: &Table, e: &[(String, Vec<Attr>)], n: usize) -> Option<String> {
    let (tag, a) = e.first()?;
    // a colour that depends on a state: the first one
    if tag == "selector" {
        let c = e.iter().find_map(|e| attr(&e.1, "color")).and_then(|c| colour(t, c.2, c.3, 0))?;
        return Some(format!("<linearGradient id=\"g{n}\"><stop offset=\"0\" stop-color=\"rgb({},{},{})\"/><stop offset=\"1\" stop-color=\"rgb({},{},{})\"/></linearGradient>", c[0], c[1], c[2], c[0], c[1], c[2]));
    }
    if tag != "gradient" {
        return None;
    }
    let num = |n: &str| attr(a, n).filter(|a| a.2 == 0x04).map(|a| f32::from_bits(a.3)).filter(|v| v.is_finite()).unwrap_or(0.0);
    let mut stops: Vec<(f32, [u8; 4])> = e.iter().filter(|e| e.0 == "item").filter_map(|e| Some((attr(&e.1, "offset").filter(|a| a.2 == 0x04).map_or(0.0, |a| f32::from_bits(a.3)), attr(&e.1, "color").and_then(|c| colour(t, c.2, c.3, 0))?))).collect();
    if stops.is_empty() {
        for (name, at) in [("startColor", 0.0), ("centerColor", 0.5), ("endColor", 1.0)] {
            stops.extend(attr(a, name).and_then(|c| colour(t, c.2, c.3, 0)).map(|c| (at, c)));
        }
    }
    let stops: String = stops.iter().map(|(o, c)| format!("<stop offset=\"{o}\" stop-color=\"rgb({},{},{})\" stop-opacity=\"{}\"/>", c[0], c[1], c[2], c[3] as f32 / 255.0)).collect();
    Some(if attr(a, "type").is_some_and(|t| t.3 == 1) {
        format!("<radialGradient id=\"g{n}\" gradientUnits=\"userSpaceOnUse\" cx=\"{}\" cy=\"{}\" r=\"{}\">{stops}</radialGradient>", num("centerX"), num("centerY"), num("gradientRadius").max(0.01))
    } else {
        format!("<linearGradient id=\"g{n}\" gradientUnits=\"userSpaceOnUse\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\">{stops}</linearGradient>", num("startX"), num("startY"), num("endX"), num("endY"))
    })
}

/// A widget the app offers: its provider, its smallest size in dp
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Provider {
    pub class: String,
    pub label: String,
    pub min: (i32, i32),
    /// the picture the app has for it, as the file is
    pub preview: Option<Vec<u8>>,
}

/// One attribute: name, its words, the kind of value, the value
type Attr = (String, Option<String>, u8, u32);

/// Every element of a binary XML in its order, with its attributes
fn elements(b: &[u8]) -> Option<Vec<(String, Vec<Attr>)>> {
    if u16_at(b, 0)? != 0x0003 {
        return None;
    }
    let total = (u32_at(b, 4)? as usize).min(b.len());
    let mut pos = u16_at(b, 2)? as usize;
    let mut strings: Vec<String> = Vec::new();
    let mut out = Vec::new();
    while pos + 8 <= total {
        let size = u32_at(b, pos + 4)? as usize;
        if size < 8 {
            break;
        }
        match u16_at(b, pos)? {
            0x0001 => strings = string_pool(b, pos)?,
            0x0102 => {
                let s = |i: u32| strings.get(i as usize).cloned();
                let (start, each, n) = (u16_at(b, pos + 24)? as usize, u16_at(b, pos + 26)? as usize, u16_at(b, pos + 28)? as usize);
                let mut attrs = Vec::new();
                for k in 0..n {
                    let a = pos + 16 + start + k * each.max(20);
                    let (raw, kind, data) = (u32_at(b, a + 8)?, *b.get(a + 15)?, u32_at(b, a + 16)?);
                    let text = if raw != u32::MAX { s(raw) } else if kind == 0x03 { s(data) } else { None };
                    attrs.push((s(u32_at(b, a + 4)?).unwrap_or_default(), text, kind, data));
                }
                out.push((s(u32_at(b, pos + 20)?).unwrap_or_default(), attrs));
            }
            // the end of one: groups hold what is inside them
            0x0103 => out.push((format!("/{}", strings.get(u32_at(b, pos + 20)? as usize).cloned().unwrap_or_default()), Vec::new())),
            _ => {}
        }
        pos += size;
    }
    Some(out)
}

/// A dimension as Android writes it, in dp
fn dp(v: u32) -> i32 {
    let m = ((v & 0xffff_ff00) as i32 as f32) / 256.0;
    let f = [1.0, 1.0 / 128.0, 1.0 / 32768.0, 1.0 / 8_388_608.0][((v >> 4) & 3) as usize];
    (m * f).round().clamp(0.0, 4000.0) as i32
}

/// The widgets of an app: its receivers that say they are one
pub fn providers(path: &Path) -> Option<Vec<Provider>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).ok()?).ok()?;
    let mut get = |n: &str| -> Option<Vec<u8>> {
        let mut b = Vec::new();
        zip.by_name(n).ok()?.take(48 << 20).read_to_end(&mut b).ok()?;
        Some(b)
    };
    let manifest = elements(&get("AndroidManifest.xml")?)?;
    let find = |a: &[Attr], n: &str| a.iter().find(|a| a.0 == n).cloned();
    // the receiver a meta-data stands in: the last one before it
    let (mut pkg, mut at, mut found) = (String::new(), None, Vec::new());
    for (tag, a) in &manifest {
        match tag.as_str() {
            "manifest" => pkg = find(a, "package").and_then(|a| a.1).unwrap_or_default(),
            "receiver" => at = find(a, "name").and_then(|n| n.1).filter(|_| find(a, "enabled").is_none_or(|e| e.2 != 0x12 || e.3 != 0)).map(|n| (n, find(a, "label"))),
            "activity" | "service" | "provider" | "activity-alias" => at = None,
            "meta-data" if find(a, "name").and_then(|n| n.1).as_deref() == Some("android.appwidget.provider") => {
                if let (Some((n, l)), Some(r)) = (at.clone(), find(a, "resource")) {
                    found.push((n, l, r.3));
                }
            }
            _ => {}
        }
    }
    if found.is_empty() {
        return Some(Vec::new());
    }
    let arsc = get("resources.arsc")?;
    let t = Table::new(&arsc)?;
    let mut out = Vec::new();
    for (name, label, xml) in found {
        let class = if let Some(n) = name.strip_prefix('.') { format!("{pkg}.{n}") } else if name.contains('.') { name } else { format!("{pkg}.{name}") };
        let Some(x) = t.all_text(xml, 0).into_iter().map(|(_, s)| s).find(|s| s.ends_with(".xml")).and_then(|f| get(&f)).and_then(|b| elements(&b)) else { continue };
        let Some((_, a)) = x.iter().find(|(t, _)| t == "appwidget-provider") else { continue };
        let size = |n: &str| match find(a, n) {
            Some((_, _, 0x05, v)) => dp(v),
            Some((_, _, 0x01, id)) => t.values(id).iter().find(|r| r.kind == 0x05).map_or(0, |r| dp(r.data)),
            _ => 0,
        };
        let label = match label {
            Some((_, _, 0x01, id)) => t.text(id).unwrap_or_default(),
            Some((_, Some(s), ..)) => s,
            _ => String::new(),
        };
        let preview = find(a, "previewImage").filter(|p| p.2 == 0x01).and_then(|p| t.pictures(p.3).into_iter().next()).and_then(|f| get(&f)).filter(|b| b.len() < 4 << 20);
        out.push(Provider { class, label, min: (size("minWidth"), size("minHeight")), preview });
    }
    Some(out)
}

#[cfg(test)]
#[test]
fn dimensions_as_android_writes_them() {
    // 110dip and 40dip whole, 73.5dip with a fraction
    assert_eq!(dp(110 << 8 | 1), 110);
    assert_eq!(dp(40 << 8 | 1), 40);
    assert_eq!(dp(((73.5 * 128.0) as u32) << 8 | 0x11), 74);
}

/// Livello API Android in nome leggibile
pub fn android_name(sdk: i64) -> String {
    let v = match sdk {
        0 => return "any".into(),
        21 | 22 => "5",
        23 => "6",
        24 | 25 => "7",
        26 | 27 => "8",
        28 => "9",
        29 => "10",
        30 => "11",
        31 | 32 => "12",
        33 => "13",
        34 => "14",
        35 => "15",
        36 => "16",
        _ if sdk < 21 => "4",
        _ => "17+",
    };
    format!("Android {v}")
}

/// Manifest binario minimo costruito a mano (pool UTF-16), per test e demo
pub fn build_manifest(package: &str, version: &str, code: u32, min_sdk: u32) -> Vec<u8> {
        let strs = ["manifest", "package", "versionName", "versionCode", package, version, "uses-sdk", "minSdkVersion"];
        let mut pool = Vec::new();
        let mut offs = Vec::new();
        for s in strs {
            offs.push(pool.len() as u32);
            let u: Vec<u16> = s.encode_utf16().collect();
            pool.extend((u.len() as u16).to_le_bytes());
            for c in u {
                pool.extend(c.to_le_bytes());
            }
            pool.extend([0, 0]);
        }
        while pool.len() % 4 != 0 {
            pool.push(0);
        }
        let hdr = 28u32;
        let strings_start = hdr + 4 * strs.len() as u32;
        let mut sp = Vec::new();
        sp.extend(1u16.to_le_bytes());
        sp.extend((hdr as u16).to_le_bytes());
        sp.extend((strings_start + pool.len() as u32).to_le_bytes());
        sp.extend((strs.len() as u32).to_le_bytes());
        sp.extend(0u32.to_le_bytes());
        sp.extend(0u32.to_le_bytes());
        sp.extend(strings_start.to_le_bytes());
        sp.extend(0u32.to_le_bytes());
        for o in offs {
            sp.extend(o.to_le_bytes());
        }
        sp.extend(pool);
        let elem = |tag: u32, attrs: &[(u32, u32, u8, u32)]| -> Vec<u8> {
            let mut e = Vec::new();
            e.extend(0x0102u16.to_le_bytes());
            e.extend(16u16.to_le_bytes());
            e.extend((36 + 20 * attrs.len() as u32).to_le_bytes());
            e.extend(1u32.to_le_bytes());
            e.extend(u32::MAX.to_le_bytes());
            e.extend(u32::MAX.to_le_bytes());
            e.extend(tag.to_le_bytes());
            e.extend(20u16.to_le_bytes());
            e.extend(20u16.to_le_bytes());
            e.extend((attrs.len() as u16).to_le_bytes());
            e.extend([0u8; 6]);
            for (name, raw, dtype, data) in attrs {
                e.extend(u32::MAX.to_le_bytes());
                e.extend(name.to_le_bytes());
                e.extend(raw.to_le_bytes());
                e.extend(8u16.to_le_bytes());
                e.push(0);
                e.push(*dtype);
                e.extend(data.to_le_bytes());
            }
            e
        };
        let m = elem(0, &[(1, 4, 3, 4), (2, 5, 3, 5), (3, u32::MAX, 0x10, code)]);
        let u = elem(6, &[(7, u32::MAX, 0x10, min_sdk)]);
        let mut out = Vec::new();
        out.extend(3u16.to_le_bytes());
        out.extend(8u16.to_le_bytes());
        out.extend((8 + sp.len() + m.len() + u.len()).to_le_bytes()[..4].to_vec());
        out.extend(sp);
        out.extend(m);
        out.extend(u);
        out
    }


/// APK finto ma valido per la demo: manifest e librerie a 32 e 64 bit
#[cfg(not(target_arch = "wasm32"))]
pub fn demo_apk(package: &str, version: &str, code: u32, min_sdk: u32) -> Vec<u8> {
    use std::io::Write;
    let mut out = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut out);
        let o = zip::write::SimpleFileOptions::default();
        let _ = z.start_file("AndroidManifest.xml", o);
        let _ = z.write_all(&build_manifest(package, version, code, min_sdk));
        for abi in ["armeabi-v7a", "arm64-v8a"] {
            let _ = z.start_file(format!("lib/{abi}/libapp.so"), o);
            let _ = z.write_all(&[0u8; 2048]);
        }
        let _ = z.start_file("classes.dex", o);
        let _ = z.write_all(&[0u8; 300_000]);
        let _ = z.finish();
    }
    out.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_binary_manifest() {
        let mut i = ApkInfo::default();
        parse_manifest(&build_manifest("com.example.demo", "1.2.3", 42, 26), &mut i).unwrap();
        assert_eq!(i.package, "com.example.demo");
        assert_eq!(i.version_name, "1.2.3");
        assert_eq!(i.version_code, 42);
        assert_eq!(i.min_sdk, 26);
        assert_eq!(android_name(26), "Android 8");
        let arm64 = ApkInfo { abis: vec!["arm64-v8a".into()], ..Default::default() };
        assert!(!arm64.runs_on_armv7());
        assert!(ApkInfo::default().runs_on_armv7());
        assert!(arm64.runs_on_arm64());
        let x86 = ApkInfo { abis: vec!["x86_64".into()], ..Default::default() };
        assert!(!x86.runs_on_arm64());
        // 32-bit code only: not on a 64-bit ART
        assert!(!ApkInfo { abis: vec!["armeabi-v7a".into()], ..Default::default() }.runs_on_arm64());
    }

    /// A table with one type: entry 0 a text in two languages, entry 1 a
    /// picture in two sizes, entry 2 pointing at entry 0
    fn table() -> Vec<u8> {
        let le = |v: u32| v.to_le_bytes();
        let strs = ["Hello", "Ciao", "res/a.png", "res/b.png", "res/c.xml"];
        let (mut pool, mut offs) = (Vec::new(), Vec::new());
        for s in strs {
            offs.extend(le(pool.len() as u32));
            pool.extend([s.len() as u8, s.len() as u8]);
            pool.extend(s.as_bytes());
            pool.push(0);
        }
        while pool.len() % 4 != 0 {
            pool.push(0);
        }
        let mut sp = vec![1, 0, 28, 0];
        sp.extend(le((28 + offs.len() + pool.len()) as u32));
        for v in [strs.len() as u32, 0, 0x100, 28 + offs.len() as u32, 0] {
            sp.extend(le(v));
        }
        sp.extend(offs);
        sp.extend(pool);
        let ty = |lang: u32, density: u16, vals: [Option<(u8, u32)>; 3]| {
            let (mut o, mut e) = (Vec::new(), Vec::new());
            for v in vals {
                match v {
                    Some((k, d)) => {
                        o.extend(le(e.len() as u32));
                        e.extend([8, 0, 0, 0, 0, 0, 0, 0, 8, 0, 0, k]);
                        e.extend(le(d));
                    }
                    None => o.extend(le(u32::MAX)),
                }
            }
            let h = 20 + 28;
            let mut t = vec![1, 2, h as u8, 0];
            t.extend(le((h + o.len() + e.len()) as u32));
            t.extend([1, 0, 0, 0]);
            t.extend(le(3));
            t.extend(le((h + o.len()) as u32));
            t.extend(le(28));
            t.extend(le(0));
            t.extend(le(lang));
            t.extend([0, 0]);
            t.extend(density.to_le_bytes());
            t.extend([0; 12]);
            t.extend(o);
            t.extend(e);
            t
        };
        let mut types = ty(0x6974, 0, [Some((3, 1)), None, None]);
        types.extend(ty(0, 0, [Some((3, 0)), Some((3, 4)), Some((1, 0x7f01_0000))]));
        types.extend(ty(0, 160, [None, Some((3, 2)), None]));
        types.extend(ty(0, 480, [None, Some((3, 3)), None]));
        let mut pk = vec![0, 2, 12, 0];
        pk.extend(le(12 + types.len() as u32));
        pk.extend(le(0x7f));
        pk.extend(types);
        let mut out = vec![2, 0, 12, 0];
        out.extend(le((12 + sp.len() + pk.len()) as u32));
        out.extend(le(1));
        out.extend(sp);
        out.extend(pk);
        out
    }

    #[test]
    fn names_and_icons_from_the_resources() {
        let b = table();
        let t = Table::new(&b).unwrap();
        assert_eq!(t.text(0x7f01_0000).as_deref(), Some("Hello"));
        assert_eq!(t.text(0x7f01_0002).as_deref(), Some("Hello"));
        assert_eq!(t.pictures(0x7f01_0001), ["res/b.png", "res/a.png"]);
        assert_eq!(t.text(0x7f01_0009), None);
        assert_eq!(t.text(0x7f05_0000), None);
        // a broken file is refused, never a crash
        for n in 0..b.len() {
            if let Some(t) = Table::new(&b[..n]) {
                let _ = t.pictures(0x7f01_0001);
            }
        }
    }
}
