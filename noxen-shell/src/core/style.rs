//! Colori dinamici Material 3 (spec 2025, quella di Material 3 Expressive)
//! calcolati con material-color-utilities a partire dallo sfondo o da un colore base.

use crate::{AppWindow, Style, Swatch, Theme};
use material_colors::color::Rgb;
use material_colors::dynamic_color::{DynamicScheme, Platform, SpecVersion};
use material_colors::hct::Hct;
use material_colors::quantize::{Quantizer, QuantizerCelebi};
use material_colors::scheme::variant::{SchemeExpressive, SchemeMonochrome, SchemeNeutral, SchemeTonalSpot, SchemeVibrant};
use material_colors::score::Score;
use slint::{Color, ComponentHandle, Model, ModelRc, VecModel};
use std::cell::RefCell;

// ---------- NOXEN theme engine ----------
// A theme is a set of surfaces for night and day; the accent colours the
// controls. Both are plain colour swaps: nothing extra is drawn, so a theme
// costs the tablet nothing at all.

/// (name, [surface, low, container, high, highest, text, text2, line] at
/// night, the same by day)
pub const THEMES: [(&str, [u32; 8], [u32; 8]); 5] = [
    ("NOXEN Obsidian", [0x08090d, 0x0e1016, 0x11131a, 0x1b1e28, 0x252938, 0xe5e7eb, 0x9298a8, 0x303442], [0xf3f4f7, 0xf8f9fb, 0xffffff, 0xffffff, 0xe5e7eb, 0x0b0c10, 0x5b6070, 0xd3d6de]),
    ("Midnight", [0x000000, 0x111113, 0x161618, 0x1c1c1e, 0x2c2c2e, 0xffffff, 0x9a9aa1, 0x38383a], [0xf2f2f7, 0xf7f7fa, 0xffffff, 0xffffff, 0xe5e5ea, 0x000000, 0x6c6c70, 0xc6c6c8]),
    ("Indigo Depth", [0x0a0c1d, 0x10132b, 0x141836, 0x1b2047, 0x262c5c, 0xe8e9ff, 0xa3a7d6, 0x2f3566], [0xeef0ff, 0xf5f6ff, 0xffffff, 0xffffff, 0xe0e3fb, 0x10132b, 0x565c8a, 0xcfd3f2]),
    ("Graphite", [0x121212, 0x171717, 0x1c1c1c, 0x242424, 0x2f2f2f, 0xf0f0f0, 0xa0a0a0, 0x3a3a3a], [0xececec, 0xf2f2f2, 0xfafafa, 0xffffff, 0xdedede, 0x111111, 0x5f5f5f, 0xcacaca]),
    ("Paper", [0x141210, 0x1a1815, 0x1f1c19, 0x2a2622, 0x36312c, 0xf2ece2, 0xaaa196, 0x3d3832], [0xf6f2ea, 0xfaf7f1, 0xfffdf8, 0xffffff, 0xebe4d7, 0x1c1a17, 0x6b645a, 0xd9d1c3]),
];

/// The accent: "Wallpaper" takes it from the wallpaper (the old way)
pub const ACCENTS: [(&str, u32); 11] = [
    ("Indigo", 0x6366f1),
    ("Wallpaper", 0),
    ("Blue", 0x0a84ff),
    ("Purple", 0xbf5af2),
    ("Pink", 0xff375f),
    ("Red", 0xff453a),
    ("Orange", 0xff9f0a),
    ("Yellow", 0xffd60a),
    ("Green", 0x30d158),
    ("Teal", 0x40c8e0),
    ("Silver", 0xaeb4c2),
];

#[derive(Clone, Copy, Default)]
struct Look {
    theme: usize,
    accent: usize,
}

thread_local! {
    static LOOK: std::cell::Cell<Look> = std::cell::Cell::new(Look::default());
    // the last apply(), to repaint when the theme changes
    static LAST: std::cell::Cell<Option<(bool, i32, i32, i32)>> = const { std::cell::Cell::new(None) };
}

/// The theme and accent from the saved choices (the labels picked)
pub fn set_look(prefs: &std::collections::BTreeMap<String, String>) -> bool {
    let theme = prefs.get("nx_theme").and_then(|v| THEMES.iter().position(|t| t.0 == v)).unwrap_or(0);
    let accent = prefs.get("nx_accent").and_then(|v| ACCENTS.iter().position(|t| t.0 == v)).unwrap_or(0);
    let old = LOOK.with(|l| l.get());
    LOOK.with(|l| l.set(Look { theme, accent }));
    old.theme != theme || old.accent != accent
}

thread_local! {
    /// NOXEN accessibility: high contrast (Settings > Accessibility)
    static CONTRAST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// High contrast on or off: the colours are painted again
pub fn set_contrast(ui: &AppWindow, on: bool) {
    let was = CONTRAST.with(|c| c.replace(on));
    if was != on {
        reapply(ui);
    }
}

/// Paint again with the new theme
pub fn reapply(ui: &AppWindow) {
    if let Some((d, w, p, k)) = LAST.with(|l| l.get()) {
        apply(ui, d, w, p, k);
    }
}

fn lum(c: u32) -> f32 {
    let f = |s: u32| ((c >> s) & 255) as f32 / 255.0;
    0.2126 * f(16) + 0.7152 * f(8) + 0.0722 * f(0)
}

/// Colori base offerti oltre a quelli presi dallo sfondo
/// the seed of NOXEN OS' backgrounds and panels (see apply)
const NOXEN_NIGHT: u32 = 0x4b3fa8;

pub const BASIC: [(&str, u32); 12] = [
    // the first six keep their place: saved choices are indexes
    ("Blue", 0x4285f4),
    ("Green", 0x2e9e5b),
    ("Purple", 0x8e6cef),
    ("Pink", 0xe8508a),
    ("Orange", 0xf08a24),
    ("Lime", 0xa8d930),
    // NOXEN OS' own colour: electric violet
    ("Noxen", 0x6c3bff),
    ("Indigo", 0x5b5fd6),
    ("Red", 0xd93b3b),
    ("Amber", 0xf2b705),
    ("Teal", 0x16a5a5),
    ("Cyan", 0x22b8e0),
];

/// AMOLED (colour style 5): black everywhere, the wallpaper included, and the
/// accent is one of the Windows Phone colours, as bright as on a Lumia
pub const AMOLED: i32 = 5;
pub const LUMIA: [(&str, u32); 15] = [
    ("Lime", 0xa4c400),
    ("Green", 0x60a917),
    ("Emerald", 0x00c853),
    ("Teal", 0x00aba9),
    ("Cyan", 0x1ba1e2),
    ("Cobalt", 0x2d7cff),
    ("Violet", 0xaa00ff),
    ("Pink", 0xf472d0),
    ("Magenta", 0xd80073),
    ("Crimson", 0xe0103c),
    ("Red", 0xe51400),
    ("Orange", 0xfa6800),
    ("Amber", 0xf0a30a),
    ("Yellow", 0xe3c800),
    ("Mauve", 0x9b7fd1),
];

fn lumia(palette: i32) -> u32 {
    LUMIA[(palette.max(0) as usize) % LUMIA.len()].1
}

thread_local! {
    /// Colori estratti da ogni sfondo, calcolati una volta
    static SEEDS: RefCell<Vec<Vec<Rgb>>> = RefCell::new(Vec::new());
    /// Sfondi chiari nella parte alta (servono icone e testo scuri)
    static LIGHT: RefCell<Vec<bool>> = RefCell::new(Vec::new());
}

/// The built-in wallpapers, full size, decoded only when chosen
const WP_FILES: [&[u8]; 13] = [
    include_bytes!("../../ui/wallpapers/nebula.jpg"),
    include_bytes!("../../ui/wallpapers/aurora.jpg"),
    include_bytes!("../../ui/wallpapers/ember.jpg"),
    include_bytes!("../../ui/wallpapers/glacier.jpg"),
    include_bytes!("../../ui/wallpapers/graphite.jpg"),
    include_bytes!("../../ui/wallpapers/prism.jpg"),
    include_bytes!("../../ui/wallpapers/lagoon.jpg"),
    include_bytes!("../../ui/wallpapers/sunrise.jpg"),
    include_bytes!("../../ui/wallpapers/forest.jpg"),
    include_bytes!("../../ui/wallpapers/rose.jpg"),
    include_bytes!("../../ui/wallpapers/midnight.jpg"),
    include_bytes!("../../ui/wallpapers/obsidian.png"),
    include_bytes!("../../ui/wallpapers/depth.png"),
];

thread_local! {
    /// the chosen wallpaper and its blurred copy, kept while it stays chosen
    static FULL: RefCell<(i32, slint::Image)> = RefCell::new((-1, slint::Image::default()));
    static FULL_BLUR: RefCell<(i32, slint::Image)> = RefCell::new((-1, slint::Image::default()));
}

thread_local! {
    /// the home screen's own wallpaper (-1: the lock screen's), and its picture
    static HOME_WP: std::cell::Cell<i32> = const { std::cell::Cell::new(-1) };
    static HOME_FULL: RefCell<(i32, slint::Image)> = RefCell::new((-1, slint::Image::default()));
}

/// The home screen wallpaper: the lock screen's picture (no second copy in
/// memory) or one of its own, decoded once
fn push_home(ui: &AppWindow) {
    let g = ui.global::<Style>();
    let hw = HOME_WP.with(|h| h.get());
    g.set_home_wallpaper(hw);
    if hw < 0 || (hw == g.get_wallpaper() && hw != CUSTOM) {
        HOME_FULL.with(|c| *c.borrow_mut() = (-1, slint::Image::default()));
        g.set_home_image(g.get_wp_image());
        return;
    }
    let hw = if hw == CUSTOM { CUSTOM } else { hw.clamp(0, WP_FILES.len() as i32 - 1) };
    if let Some(img) = HOME_FULL.with(|c| (c.borrow().0 == hw).then(|| c.borrow().1.clone())) {
        g.set_home_image(img);
        return;
    }
    if hw == CUSTOM {
        let img = load_file(&custom_path(true, false));
        HOME_FULL.with(|c| *c.borrow_mut() = (hw, img.clone()));
        g.set_home_image(img);
        return;
    }
    let img = image::load_from_memory(WP_FILES[hw as usize])
        .map(|i| {
            let i = i.to_rgba8();
            let (w, h) = i.dimensions();
            slint::Image::from_rgba8(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(i.as_raw(), w, h))
        })
        .unwrap_or_default();
    HOME_FULL.with(|c| *c.borrow_mut() = (hw, img.clone()));
    g.set_home_image(img);
}

/// Settings: the home screen's wallpaper (-1 the same as the lock screen)
pub fn set_home_wp(ui: &AppWindow, hw: i32) {
    HOME_WP.with(|h| h.set(hw));
    push_home(ui);
}

/// A picture of yours as the wallpaper (Settings > Wallpaper & home)
pub const CUSTOM: i32 = 100;

/// Where your wallpaper is kept: made to fit the screen when chosen, plus a
/// small copy for the Settings tile
pub fn custom_path(home: bool, thumb: bool) -> std::path::PathBuf {
    let home_dir = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_else(|| "/tmp".into());
    home_dir.join(".local/share/noxen").join(format!("wallpaper-{}{}.jpg", if home { "home" } else { "lock" }, if thumb { "-small" } else { "" }))
}

fn load_file(p: &std::path::Path) -> slint::Image {
    std::fs::read(p)
        .ok()
        .and_then(|b| image::load_from_memory(&b).ok())
        .map(|i| {
            let i = i.to_rgba8();
            let (w, h) = i.dimensions();
            slint::Image::from_rgba8(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(i.as_raw(), w, h))
        })
        .unwrap_or_default()
}

/// The Settings tiles of your own wallpapers (small copies)
pub fn push_custom_thumbs(ui: &AppWindow) {
    let g = ui.global::<Style>();
    g.set_custom_lock(load_file(&custom_path(false, true)));
    g.set_custom_home(load_file(&custom_path(true, true)));
}

/// A new picture was saved: decode it again next time
pub fn forget_custom(home: bool) {
    if home {
        HOME_FULL.with(|c| *c.borrow_mut() = (-1, slint::Image::default()));
    } else {
        FULL.with(|c| *c.borrow_mut() = (-1, slint::Image::default()));
        FULL_BLUR.with(|c| *c.borrow_mut() = (-1, slint::Image::default()));
    }
}

/// Make a picture fit the screen and keep it as the wallpaper (a worker
/// thread: decoding a camera photo takes a while)
pub fn save_custom(src: &std::path::Path, home: bool) -> Result<(), String> {
    let img = image::open(src).map_err(|e| e.to_string())?;
    let big = img.resize(1920, 1920, image::imageops::FilterType::Triangle).to_rgb8();
    let small = image::DynamicImage::ImageRgb8(big.clone()).thumbnail(240, 240).to_rgb8();
    let to = custom_path(home, false);
    let _ = std::fs::create_dir_all(to.parent().unwrap_or(std::path::Path::new("/tmp")));
    big.save_with_format(&to, image::ImageFormat::Jpeg).map_err(|e| e.to_string())?;
    small.save_with_format(custom_path(home, true), image::ImageFormat::Jpeg).map_err(|e| e.to_string())?;
    Ok(())
}

/// Your pictures, newest first: Pictures, Download, the camera's folder
pub fn find_pictures() -> Vec<std::path::PathBuf> {
    let home_dir = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    let mut out: Vec<(std::time::SystemTime, std::path::PathBuf)> = Vec::new();
    for d in ["Pictures", "Pictures/Screenshots", "Pictures/Camera", "Download", "Downloads", "DCIM", "DCIM/Camera", "Wallpapers",
        // the old Android storage (internal storage, ~/Storage)
        "Storage/DCIM/Camera", "Storage/DCIM/Screenshots", "Storage/Pictures", "Storage/Pictures/Screenshots", "Storage/Download"] {
        let Ok(rd) = std::fs::read_dir(home_dir.join(d)) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
            if !matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp") {
                continue;
            }
            let t = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            if !out.iter().any(|(_, q)| *q == p) {
                out.push((t, p));
            }
        }
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out.into_iter().take(60).map(|x| x.1).collect()
}

fn full_wallpaper(wp: i32) -> slint::Image {
    if wp == CUSTOM {
        if let Some(img) = FULL.with(|c| (c.borrow().0 == wp).then(|| c.borrow().1.clone())) {
            return img;
        }
        let img = load_file(&custom_path(false, false));
        FULL.with(|c| *c.borrow_mut() = (wp, img.clone()));
        return img;
    }
    let wp = wp.clamp(0, WP_FILES.len() as i32 - 1);
    if let Some(img) = FULL.with(|c| (c.borrow().0 == wp).then(|| c.borrow().1.clone())) {
        return img;
    }
    let img = image::load_from_memory(WP_FILES[wp as usize])
        .map(|i| {
            let i = i.to_rgba8();
            let (w, h) = i.dimensions();
            slint::Image::from_rgba8(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(i.as_raw(), w, h))
        })
        .unwrap_or_default();
    // the old one is dropped here: one full wallpaper in memory, not eleven
    FULL.with(|c| *c.borrow_mut() = (wp, img.clone()));
    img
}

/// Luminosita media della parte alta dell'immagine
fn is_light(img: &slint::Image) -> bool {
    let Some(buf) = img.to_rgba8() else { return false };
    let (w, h) = (buf.width() as usize, buf.height() as usize);
    let px = buf.as_slice();
    let (mut sum, mut n) = (0f64, 0f64);
    for y in (0..h * 2 / 5).step_by(8) {
        for x in (0..w).step_by(8) {
            let p = px[y * w + x];
            sum += 0.2126 * p.r as f64 + 0.7152 * p.g as f64 + 0.0722 * p.b as f64;
            n += 1.0;
        }
    }
    n > 0.0 && sum / n > 150.0
}

/// The wallpaper blurred, for glass layers (PIN pad, sheets): sampled down to
/// 144 x 256 and blurred there, once per wallpaper change
pub fn blurred(img: &slint::Image) -> Option<slint::Image> {
    let buf = img.to_rgba8()?;
    let (w, h) = (buf.width() as usize, buf.height() as usize);
    let (bw, bh) = (144usize, 256usize);
    if w < bw || h < bh {
        return None;
    }
    let px = buf.as_slice();
    let mut a = vec![[0f32; 3]; bw * bh];
    for by in 0..bh {
        for bx in 0..bw {
            let p = px[(by * h / bh) * w + bx * w / bw];
            a[by * bw + bx] = [p.r as f32, p.g as f32, p.b as f32];
        }
    }
    // three separable box passes (about a gaussian), radius 7 at this size
    let r = 7i32;
    for _ in 0..3 {
        for horiz in [true, false] {
            let src = a.clone();
            let (n, m) = if horiz { (bh, bw) } else { (bw, bh) };
            for line in 0..n {
                for k in 0..m {
                    let (mut acc, mut cnt) = ([0f32; 3], 0f32);
                    for d in -r..=r {
                        let kk = k as i32 + d;
                        if kk < 0 || kk >= m as i32 {
                            continue;
                        }
                        let idx = if horiz { line * bw + kk as usize } else { kk as usize * bw + line };
                        let c = src[idx];
                        acc[0] += c[0];
                        acc[1] += c[1];
                        acc[2] += c[2];
                        cnt += 1.0;
                    }
                    let idx = if horiz { line * bw + k } else { k * bw + line };
                    a[idx] = [acc[0] / cnt, acc[1] / cnt, acc[2] / cnt];
                }
            }
        }
    }
    let mut out = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(bw as u32, bh as u32);
    for (d, c) in out.make_mut_slice().iter_mut().zip(a.iter()) {
        *d = slint::Rgba8Pixel { r: c[0] as u8, g: c[1] as u8, b: c[2] as u8, a: 255 };
    }
    Some(slint::Image::from_rgba8(out))
}

pub fn wallpaper_light(ui: &AppWindow, wp: i32) -> bool {
    if wp == CUSTOM {
        return is_light(&full_wallpaper(CUSTOM));
    }
    if let Some((_, l)) = BUILTIN.get(wp as usize) {
        return *l;
    }
    LIGHT.with(|l| {
        if l.borrow().is_empty() {
            let imgs = ui.global::<Style>().get_wallpapers();
            *l.borrow_mut() = (0..imgs.row_count()).map(|i| is_light(&imgs.row_data(i).unwrap())).collect();
        }
        l.borrow().get(wp as usize).copied().unwrap_or(false)
    })
}

fn rgb(c: u32) -> Rgb {
    Rgb::new(((c >> 16) & 255) as u8, ((c >> 8) & 255) as u8, (c & 255) as u8)
}

fn col(c: Rgb) -> Color {
    Color::from_rgb_u8(c.red, c.green, c.blue)
}

/// Colori dominanti di un'immagine secondo l'algoritmo dei Pixel
fn seeds_of(img: &slint::Image) -> Vec<Rgb> {
    let Some(buf) = img.to_rgba8() else { return vec![rgb(0x4285f4)] };
    let (w, h) = (buf.width() as usize, buf.height() as usize);
    let px = buf.as_slice();
    let step = ((w * h) / 12000).max(1);
    let mut pixels = Vec::with_capacity(w * h / step + 1);
    let mut i = 0;
    while i < w * h {
        let p = px[i];
        pixels.push(Rgb::new(p.r, p.g, p.b));
        i += step;
    }
    let q = QuantizerCelebi::quantize(&pixels, 128);
    let mut v = Score::score(&q.color_to_count, Some(3), Some(rgb(0x4285f4)), None);
    v.truncate(3);
    v
}

fn ensure_seeds(ui: &AppWindow) {
    SEEDS.with(|s| {
        if !s.borrow().is_empty() {
            return;
        }
        let imgs = ui.global::<Style>().get_wallpapers();
        let v: Vec<Vec<Rgb>> = (0..imgs.row_count()).map(|i| seeds_of(&imgs.row_data(i).unwrap())).collect();
        *s.borrow_mut() = v;
    });
}

/// Colori e luminosita degli sfondi inclusi, calcolati in anticipo con lo
/// stesso algoritmo (test print_wallpaper_seeds): niente lavoro all'avvio.
const BUILTIN: [(&[u32], bool); 13] = [
    // NOXEN OS wallpapers: their colours (accent first) and whether the top is light
    (&[0x6c3bff, 0xd43bff, 0x1a0b3d], false),
    (&[0x18e0a8, 0x2fb6ff, 0x041a1f], false),
    (&[0xff6a1f, 0xd9234f, 0x3a0d12], false),
    (&[0x4a8fe0, 0x8fc2ff, 0xe9f3ff], true),
    (&[0x6a7080, 0x4a4f5a, 0x111214], false),
    (&[0x8c56f5, 0x2f7bff, 0xff4f9a], false),
    (&[0x22d3c5, 0x1a8fe0, 0x064a52], false),
    (&[0xff8f6a, 0xffa65c, 0xffe6d2], true),
    (&[0x3ec46d, 0x1f8a5b, 0x0f2a1a], false),
    (&[0xb79cff, 0xffa8d2, 0xfbe4f0], true),
    (&[0x5b6bff, 0x1a2350, 0x000000], false),
    // NOXEN Obsidian Flow and Indigo Depth (the brand's own)
    (&[0x6366f1, 0x818cf8, 0x08090d], false),
    (&[0x6366f1, 0x2a2d6e, 0x11131a], false),
];

fn wallpaper_seeds(ui: &AppWindow, wp: i32) -> Vec<Rgb> {
    if wp == CUSTOM {
        // the colours of your picture, from its small blurred copy (fast)
        return blurred(&full_wallpaper(CUSTOM)).map(|b| seeds_of(&b)).unwrap_or_else(|| vec![rgb(0x6366f1)]);
    }
    if let Some((s, _)) = BUILTIN.get(wp as usize) {
        return s.iter().map(|c| rgb(*c)).collect();
    }
    ensure_seeds(ui);
    SEEDS.with(|s| s.borrow().get(wp as usize).cloned().unwrap_or_else(|| vec![rgb(0x4285f4)]))
}

/// Colore sorgente scelto: i primi sono dallo sfondo, poi i colori base
pub fn source(ui: &AppWindow, wp: i32, palette: i32) -> Rgb {
    if ui.global::<Style>().get_scheme() == AMOLED {
        return rgb(lumia(palette));
    }
    let ws = wallpaper_seeds(ui, wp);
    let p = palette.max(0) as usize;
    if p < ws.len() {
        ws[p]
    } else {
        BASIC.get(p - ws.len()).map(|(_, c)| rgb(*c)).unwrap_or(ws[0])
    }
}

pub fn scheme(src: Rgb, kind: i32, dark: bool) -> DynamicScheme {
    let hct = Hct::new(src);
    let v = SpecVersion::Spec2025;
    let p = Platform::Phone;
    match kind {
        1 => SchemeVibrant::with_spec(hct, dark, None, v, p).scheme,
        2 => SchemeExpressive::with_spec(hct, dark, None, v, p).scheme,
        3 => SchemeNeutral::with_spec(hct, dark, None, v, p).scheme,
        4 => SchemeMonochrome::with_spec(hct, dark, None, v, p).scheme,
        _ => SchemeTonalSpot::with_spec(hct, dark, None, v, p).scheme,
    }
}

/// Applica tema chiaro o scuro con i colori calcolati
pub fn apply(ui: &AppWindow, dark: bool, wp: i32, palette: i32, kind: i32) {
    LAST.with(|l| l.set(Some((dark, wp, palette, kind))));
    let amoled = kind == AMOLED;
    let dark = dark || amoled;
    let src = if amoled { rgb(lumia(palette)) } else { source(ui, wp, palette) };
    let s = scheme(src, if amoled { 1 } else { kind }, dark);
    let t = ui.global::<Theme>();
    t.set_dark(dark);
    t.set_primary(col(s.primary()));
    t.set_on_primary(col(s.on_primary()));
    t.set_primary_container(col(s.primary_container()));
    t.set_on_primary_container(col(s.on_primary_container()));
    t.set_secondary(col(s.secondary()));
    t.set_on_secondary(col(s.on_secondary()));
    t.set_secondary_container(col(s.secondary_container()));
    t.set_on_secondary_container(col(s.on_secondary_container()));
    t.set_tertiary(col(s.tertiary()));
    t.set_on_tertiary(col(s.on_tertiary()));
    t.set_tertiary_container(col(s.tertiary_container()));
    t.set_on_tertiary_container(col(s.on_tertiary_container()));
    t.set_error(col(s.error()));
    t.set_on_error(col(s.on_error()));
    t.set_error_container(col(s.error_container()));
    t.set_on_error_container(col(s.on_error_container()));
    t.set_surface(col(s.surface()));
    t.set_surface_dim(col(s.surface_dim()));
    t.set_surface_bright(col(s.surface_bright()));
    t.set_container_lowest(col(s.surface_container_lowest()));
    t.set_container_low(col(s.surface_container_low()));
    t.set_container(col(s.surface_container()));
    t.set_container_high(col(s.surface_container_high()));
    t.set_container_highest(col(s.surface_container_highest()));
    t.set_on_surface(col(s.on_surface()));
    t.set_on_surface_variant(col(s.on_surface_variant()));
    t.set_outline(col(s.outline()));
    t.set_outline_variant(col(s.outline_variant()));
    t.set_inverse_surface(col(s.inverse_surface()));
    t.set_inverse_on_surface(col(s.inverse_on_surface()));
    t.set_inverse_primary(col(s.inverse_primary()));
    t.set_scrim(col(s.scrim()));
    // The colour goes on icons, buttons, switches and highlights only:
    // backgrounds, cards and panels keep NOXEN OS' own night tint whatever
    // the wallpaper: a quiet blue-violet, the same with every accent (a
    // strong tinted veil over everything was tiring to look at)
    // iPadOS-like system greys, no tint: black and #1c1c1e cards at night,
    // #f2f2f7 and white cards by day
    // the NOXEN theme picked in Settings > Themes
    let look = LOOK.with(|l| l.get());
    let th = THEMES[look.theme.min(THEMES.len() - 1)];
    let c = if dark { th.1 } else { th.2 };
    let o = if dark { th.2 } else { th.1 };
    t.set_surface(hex(c[0]));
    t.set_surface_dim(hex(c[0]));
    t.set_surface_bright(hex(c[4]));
    t.set_container_lowest(hex(if dark { c[0] } else { c[3] }));
    t.set_container_low(hex(c[1]));
    t.set_container(hex(c[2]));
    t.set_container_high(hex(c[3]));
    t.set_container_highest(hex(c[4]));
    t.set_on_surface(hex(c[5]));
    t.set_on_surface_variant(hex(c[6]));
    t.set_outline(mix(c[6], c[7], 0.35));
    t.set_outline_variant(hex(c[7]));
    t.set_inverse_surface(hex(o[3]));
    t.set_inverse_on_surface(hex(o[5]));
    // the accent: buttons, switches, highlights
    let acc = ACCENTS[look.accent.min(ACCENTS.len() - 1)].1;
    if acc != 0 && !amoled {
        let on = if lum(acc) > 0.6 { 0x0b0c10 } else { 0xffffff };
        t.set_primary(hex(acc));
        t.set_on_primary(hex(on));
        t.set_primary_container(mix(c[0], acc, if dark { 0.32 } else { 0.18 }));
        t.set_on_primary_container(if dark { mix(acc, 0xffffff, 0.7) } else { mix(acc, 0x000000, 0.55) });
        t.set_secondary_container(mix(c[0], acc, if dark { 0.2 } else { 0.12 }));
        t.set_on_secondary_container(hex(c[5]));
        t.set_inverse_primary(mix(acc, if dark { 0x000000 } else { 0xffffff }, 0.3));
    }
    let _ = NOXEN_NIGHT;
    // high contrast: text at full strength, secondary text and lines close
    // to it, so nothing is told by a faint grey alone
    if CONTRAST.with(|c| c.get()) {
        t.set_on_surface(hex(if dark { 0xffffff } else { 0x000000 }));
        t.set_on_surface_variant(mix(c[6], c[5], 0.75));
        t.set_outline(mix(c[7], c[5], 0.7));
        t.set_outline_variant(mix(c[7], c[5], 0.45));
    }
    if amoled {
        amoled_overrides(&t, lumia(palette));
    }
    ui.global::<Style>().set_amoled(amoled);
    swatches(ui, dark, wp, palette, kind);
    // Testo e orologio sopra lo sfondo
    let light = !amoled && wallpaper_light(ui, wp);
    let on_wp = scheme(src, if amoled { 1 } else { kind }, !light);
    let g = ui.global::<Style>();
    g.set_wp_light(light);
    let full = full_wallpaper(wp);
    if FULL_BLUR.with(|c| c.borrow().0 != wp) {
        if let Some(b) = blurred(&full) {
            FULL_BLUR.with(|c| *c.borrow_mut() = (wp, b));
        }
    }
    g.set_wp_image(full);
    push_home(ui);
    g.set_wp_blur(FULL_BLUR.with(|c| c.borrow().1.clone()));
    g.set_wp_ink(if light { Color::from_rgb_u8(0x1b, 0x1b, 0x1f) } else { Color::from_rgb_u8(255, 255, 255) });
    g.set_wp_accent(if amoled { hex(lumia(palette)) } else { col(if light { on_wp.on_primary_fixed_variant() } else { on_wp.primary_fixed() }) });
    // for the Cheip apps that run as their own program
    let _ = std::fs::write(crate::theme_file::path(), theme_export::export(&t));

}

fn hex(c: u32) -> Color {
    Color::from_rgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn mix(a: u32, b: u32, t: f32) -> Color {
    let ch = |s: u32| -> (f32, f32, f32) { (((s >> 16) & 255) as f32, ((s >> 8) & 255) as f32, (s & 255) as f32) };
    let (ar, ag, ab) = ch(a);
    let (br, bg, bb) = ch(b);
    let m = |x: f32, y: f32| (x + (y - x) * t).round().clamp(0.0, 255.0) as u8;
    Color::from_rgb_u8(m(ar, br), m(ag, bg), m(ab, bb))
}

/// Black surfaces, grey containers just lifted off the black, the Lumia
/// colour itself as the accent (black or white text on it, whichever reads)
fn amoled_overrides(t: &Theme, c: u32) {
    let lum = 0.2126 * ((c >> 16) & 255) as f32 + 0.7152 * ((c >> 8) & 255) as f32 + 0.0722 * (c & 255) as f32;
    let on = if lum > 140.0 { hex(0x000000) } else { hex(0xffffff) };
    t.set_primary(hex(c));
    t.set_on_primary(on);
    t.set_primary_container(mix(c, 0x000000, 0.62));
    t.set_on_primary_container(mix(c, 0xffffff, 0.55));
    t.set_secondary(mix(c, 0xffffff, 0.35));
    t.set_secondary_container(hex(0x1c1c1c));
    t.set_on_secondary_container(mix(c, 0xffffff, 0.6));
    t.set_tertiary(mix(c, 0xffffff, 0.45));
    t.set_tertiary_container(mix(c, 0x000000, 0.7));
    t.set_on_tertiary_container(mix(c, 0xffffff, 0.6));
    t.set_surface(hex(0x000000));
    t.set_surface_dim(hex(0x000000));
    t.set_surface_bright(hex(0x262626));
    t.set_container_lowest(hex(0x000000));
    t.set_container_low(hex(0x0b0b0b));
    t.set_container(hex(0x121212));
    t.set_container_high(hex(0x1a1a1a));
    t.set_container_highest(hex(0x232323));
    t.set_on_surface(hex(0xffffff));
    t.set_on_surface_variant(hex(0xb4b4b4));
    t.set_outline(hex(0x6e6e6e));
    t.set_outline_variant(hex(0x2e2e2e));
    t.set_inverse_primary(mix(c, 0x000000, 0.4));
}

/// Anteprime dei colori disponibili per la pagina Sfondo e stile
fn swatches(ui: &AppWindow, dark: bool, wp: i32, palette: i32, kind: i32) {
    if kind == AMOLED {
        let v: Vec<Swatch> = LUMIA
            .iter()
            .enumerate()
            .map(|(i, (n, c))| Swatch {
                id: i as i32,
                label: (*n).into(),
                primary: hex(*c),
                secondary: hex(0x000000),
                tertiary: mix(*c, 0xffffff, 0.45),
                selected: i as i32 == palette.max(0) % LUMIA.len() as i32,
            })
            .collect();
        ui.global::<Style>().set_swatches(ModelRc::new(VecModel::from(v)));
        return;
    }
    let ws = wallpaper_seeds(ui, wp);
    let mut v = Vec::new();
    let all: Vec<(String, Rgb)> = ws
        .iter()
        .enumerate()
        .map(|(i, c)| (format!("Wallpaper {}", i + 1), *c))
        .chain(BASIC.iter().map(|(n, c)| (n.to_string(), rgb(*c))))
        .collect();
    for (i, (label, c)) in all.into_iter().enumerate() {
        let s = scheme(c, kind, dark);
        v.push(Swatch {
            id: i as i32,
            label: label.into(),
            primary: col(s.primary()),
            secondary: col(s.secondary_container()),
            tertiary: col(s.tertiary()),
            selected: i as i32 == palette,
        });
    }
    ui.global::<Style>().set_swatches(ModelRc::new(VecModel::from(v)));
}

/// Colori delle app per il pacchetto icone "Colors"
pub fn app_tone(id: &str) -> (Color, Color) {
    let c = |x: u32| Color::from_rgb_u8((x >> 16) as u8, (x >> 8) as u8, x as u8);
    let (bg, fg) = match id {
        // NOXEN OS icons: a two-colour gradient each (top, bottom), white glyph
        "browser" => (0x4f9bff, 0xffffff),
        "camera" => (0x5a6070, 0xffffff),
        "files" => (0x4fb0ff, 0xffffff),
        "calendar" => (0xff6a5e, 0xffffff),
        "notes" => (0xffd04a, 0xffffff),
        "clock" => (0x3a3f52, 0xffffff),
        "settings" => (0x9aa3b5, 0xffffff),
        "calculator" => (0xffb347, 0xffffff),
        "mail" => (0x5ad1ff, 0xffffff),
        "store" => (0x9b6bff, 0xffffff),
        "weather" => (0x5fd0ff, 0xffffff),
        "music" => (0xff6a8a, 0xffffff),
        "radio" => (0xe56bff, 0xffffff),
        "maps" => (0x5ee08a, 0xffffff),
        "code" => (0x2a3a5c, 0x8fd3ff),
        "terminal" => (0x2c2c2e, 0x30d158),
        "windows" => (0x3fa0ff, 0xffffff),
        "cast" => (0xff7a59, 0xffffff),
        "remote" => (0x4f5f69, 0xffffff),
        "log" => (0x37474f, 0x80cbc4),
        _ => {
            let h = id.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
            let palette = [0xa07bff, 0x3fd8c5, 0xffb347, 0x7f8cff, 0xff7a9a, 0x6fe08f];
            (palette[(h % palette.len() as u32) as usize], 0xffffff)
        }
    };
    (c(bg), c(fg))
}

/// The bottom colour of an app icon's gradient (top: app_tone)
pub fn app_tone2(id: &str) -> Color {
    let c = |x: u32| Color::from_rgb_u8((x >> 16) as u8, (x >> 8) as u8, x as u8);
    c(match id {
        "browser" => 0x5b3bf0,
        "camera" => 0x1f2229,
        "files" => 0x1f62e0,
        "calendar" => 0xe0245e,
        "notes" => 0xff9500,
        "clock" => 0x0d0f16,
        "settings" => 0x4a5263,
        "calculator" => 0xff6a1f,
        "mail" => 0x1f7bff,
        "store" => 0x4a1fd6,
        "weather" => 0x1b7fd4,
        "music" => 0xd4146b,
        "radio" => 0x7a1fd6,
        "maps" => 0x168a52,
        "code" => 0x0c1222,
        "terminal" => 0x0a0a0b,
        "windows" => 0x0f4fc0,
        "cast" => 0xc2410c,
        "remote" => 0x1f2a30,
        "log" => 0x162026,
        _ => {
            let h = id.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
            let palette = [0x5a2fe0, 0x0b8c80, 0xe8651a, 0x3a46d6, 0xd92e5c, 0x27a052];
            palette[(h % palette.len() as u32) as usize]
        }
    })
}

/// Tema scuro automatico: scuro dalle 19 alle 7
pub fn auto_dark(hour: u32) -> bool {
    !(7..19).contains(&hour)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schemes_have_contrast() {
        for kind in 0..5 {
            for dark in [false, true] {
                let s = scheme(rgb(0xe8508a), kind, dark);
                let a = Hct::new(s.on_primary()).get_tone();
                let b = Hct::new(s.primary()).get_tone();
                assert!((a - b).abs() > 35.0, "kind {kind} dark {dark}: {a} {b}");
            }
        }
    }
}

#[cfg(all(test, feature = "screens"))]
mod gen {
    #[test]
    #[ignore]
    fn print_wallpaper_seeds() {
        for n in ["nebula", "aurora", "ember", "glacier", "graphite", "prism", "lagoon", "sunrise", "forest", "rose", "midnight"] {
            let img = slint::Image::load_from_path(std::path::Path::new(&format!("ui/wallpapers/{n}.jpg"))).unwrap();
            let s: Vec<String> = super::seeds_of(&img).iter().map(|c| format!("0x{:02x}{:02x}{:02x}", c.red, c.green, c.blue)).collect();
            println!("SEED {n} [{}] light={}", s.join(", "), super::is_light(&img));
        }
    }
}

mod theme_export {
    use crate::Theme;
    crate::theme_io!(Theme);
}
