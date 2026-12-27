//! One look for every icon. The system's own are a glyph on a plate; the
//! picture of an Android or Linux app is taken apart into the same two: the
//! colour of its plate, and what stands on it. The plate is then drawn by
//! the interface like every other (its shape, its light, its rim), and the
//! four packs (tinted, colourful, dark, clear) work on all of them.
//! Done once for each file, then kept

use image::{Rgba, RgbaImage};
use slint::{Color, Image};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Pixels a side: 60 points at 2.4, sharp on this screen
const N: u32 = 144;

#[derive(Clone, Default)]
pub struct Look {
    /// the whole icon, round corners cut: lists, windows, the opening
    pub picture: Image,
    /// what stands on the plate, in its own colours
    pub mark: Image,
    /// the same as one shape, to be coloured
    pub mono: Image,
    /// too dark to be seen on a dark plate: the shape is used there
    pub ink: bool,
    pub top: Color,
    pub bottom: Color,
}

/// The parts as pixels, for the tests too
pub struct Parts {
    pub picture: RgbaImage,
    pub mark: RgbaImage,
    pub mono: RgbaImage,
    pub ink: bool,
    pub top: [u8; 3],
    pub bottom: [u8; 3],
}

thread_local! {
    static DONE: RefCell<HashMap<PathBuf, (Option<std::time::SystemTime>, Option<Look>)>> = RefCell::default();
}

pub fn of(path: &Path) -> Option<Look> {
    let t = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    if let Some(l) = DONE.with(|d| d.borrow().get(path).filter(|(was, _)| *was == t).map(|(_, l)| l.clone())) {
        return l;
    }
    let l = read(path).and_then(|i| parts(&i)).map(|p| Look {
        picture: shown(&p.picture),
        mark: shown(&p.mark),
        mono: shown(&p.mono),
        ink: p.ink,
        top: Color::from_rgb_u8(p.top[0], p.top[1], p.top[2]),
        bottom: Color::from_rgb_u8(p.bottom[0], p.bottom[1], p.bottom[2]),
    });
    DONE.with(|d| d.borrow_mut().insert(path.to_path_buf(), (t, l.clone())));
    l
}

pub fn picture(path: &Path) -> Option<Image> {
    of(path).map(|l| l.picture)
}

fn shown(i: &RgbaImage) -> Image {
    Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(i.as_raw(), i.width(), i.height()))
}

fn read(path: &Path) -> Option<RgbaImage> {
    let b = std::fs::read(path).ok()?;
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) {
        return svg(std::str::from_utf8(&b).ok()?, 192);
    }
    Some(image::load_from_memory(&b).ok()?.to_rgba8())
}

/// A drawing made of shapes, as a square of `n` pixels
pub fn svg(text: &str, n: u32) -> Option<RgbaImage> {
    let t = resvg::usvg::Tree::from_str(text, &resvg::usvg::Options::default()).ok()?;
    let mut m = resvg::tiny_skia::Pixmap::new(n, n)?;
    let s = n as f32 / t.size().width().max(t.size().height());
    let (dx, dy) = ((n as f32 - t.size().width() * s) / 2.0, (n as f32 - t.size().height() * s) / 2.0);
    resvg::render(&t, resvg::tiny_skia::Transform::from_scale(s, s).post_translate(dx, dy), &mut m.as_mut());
    let px = m.pixels().iter().flat_map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect();
    RgbaImage::from_raw(n, n, px)
}

fn lum(c: [f32; 3]) -> f32 {
    (0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]) / 255.0
}

fn smooth(v: f32, a: f32, b: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn median(v: &[[f32; 3]]) -> [f32; 3] {
    let mut out = [0.0; 3];
    for (k, o) in out.iter_mut().enumerate() {
        let mut c: Vec<f32> = v.iter().map(|p| p[k]).collect();
        c.sort_by(f32::total_cmp);
        *o = c.get(c.len() / 2).copied().unwrap_or(0.0);
    }
    out
}

fn far(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)
}

fn rgb(p: &Rgba<u8>) -> [f32; 3] {
    [p[0] as f32, p[1] as f32, p[2] as f32]
}

fn share(a: &[f32]) -> f32 {
    a.iter().sum::<f32>() / a.len().max(1) as f32
}

/// A plate of more than two colours leaves some of itself in the mark. It
/// changes softly from one point to the next, a mark begins at once: from
/// the empty places on, whatever is reached without a jump is plate
fn wash(a: &mut [f32], c: impl Fn(usize) -> [f32; 3], n: usize) {
    let was = a.to_vec();
    let mut todo: Vec<usize> = (0..n * n).filter(|i| a[*i] == 0.0).collect();
    while let Some(i) = todo.pop() {
        let (x, y) = (i % n, i / n);
        for j in [(x > 0).then(|| i - 1), (x + 1 < n).then(|| i + 1), (y > 0).then(|| i - n), (y + 1 < n).then(|| i + n)].into_iter().flatten() {
            if a[j] > 0.0 && far(c(i), c(j)) < 6.0 {
                a[j] = 0.0;
                todo.push(j);
            }
        }
    }
    // it was all as soft as that: better too much than nothing
    if share(a) < 0.015 {
        a.copy_from_slice(&was);
    }
}

pub fn parts(src: &RgbaImage) -> Option<Parts> {
    let (w, h) = src.dimensions();
    if w < 8 || h < 8 || w > 4096 || h > 4096 {
        return None;
    }
    // what of it is there: files often have empty room around
    let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
    for (x, y, p) in src.enumerate_pixels() {
        if p[3] > 40 {
            (l, t, r, b) = (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1));
        }
    }
    if r <= l || b <= t {
        return None;
    }
    let side = (r - l).max(b - t);
    let mut sq = RgbaImage::new(side, side);
    let cut = image::imageops::crop_imm(src, l, t, r - l, b - t).to_image();
    image::imageops::overlay(&mut sq, &cut, ((side - (r - l)) / 2) as i64, ((side - (b - t)) / 2) as i64);
    // colours of see-through pixels must not come in when it is made smaller
    let solid = share(&sq.pixels().map(|p| if p[3] > 200 { 1.0 } else { 0.0 }).collect::<Vec<_>>());
    let at = |x: f32, y: f32| sq.get_pixel((x * (side - 1) as f32) as u32, (y * (side - 1) as f32) as u32)[3] > 200;
    // it has a plate: square, round, or with round corners
    let plate = solid > 0.70 && at(0.5, 0.05) && at(0.5, 0.95) && at(0.05, 0.5) && at(0.95, 0.5);
    let n = N as usize;
    let mut a = vec![0f32; n * n];
    let mut col = vec![[0f32; 3]; n * n];
    let (top, bottom);
    if plate {
        let im = image::imageops::resize(&sq, N, N, image::imageops::FilterType::Triangle);
        // its colour, just inside its edge, above and below
        let mut ring: [Vec<[f32; 3]>; 2] = Default::default();
        let mid = N as f32 / 2.0;
        for k in 0..96 {
            let (s, c) = (k as f32 / 96.0 * std::f32::consts::TAU).sin_cos();
            let mut d = mid * 1.41;
            while d > 0.0 {
                let (x, y) = (mid + c * d, mid + s * d);
                if x >= 0.0 && y >= 0.0 && x < N as f32 && y < N as f32 && im.get_pixel(x as u32, y as u32)[3] > 240 {
                    let (x, y) = (mid + c * (d - 7.0), mid + s * (d - 7.0));
                    ring[(s > 0.0) as usize].push(rgb(im.get_pixel(x as u32, y as u32)));
                    break;
                }
                d -= 1.0;
            }
        }
        (top, bottom) = (median(&ring[0]), median(&ring[1]));
        let same = ring.iter().zip([top, bottom]).map(|(v, m)| v.iter().filter(|p| far(**p, m) < 48.0).count()).sum::<usize>() as f32 / 96.0;
        for y in 0..n {
            let f = y as f32 / (n - 1) as f32;
            let base = [0, 1, 2].map(|k| top[k] + (bottom[k] - top[k]) * f);
            for x in 0..n {
                let p = im.get_pixel(x as u32, y as u32);
                let c = rgb(p);
                let i = y * n + x;
                if same < 0.6 {
                    // a picture from edge to edge: kept whole
                    (a[i], col[i]) = (p[3] as f32 / 255.0, c);
                    continue;
                }
                // not the edge itself, nor a shadow outside it
                let near = |dx: i32, dy: i32| {
                    let (x, y) = (x as i32 + dx, y as i32 + dy);
                    x < 0 || y < 0 || x >= n as i32 || y >= n as i32 || im.get_pixel(x as u32, y as u32)[3] > 235
                };
                let inside = [(0, 0), (3, 0), (-3, 0), (0, 3), (0, -3), (2, 2), (-2, 2), (2, -2), (-2, -2)].iter().all(|(dx, dy)| near(*dx, *dy));
                let v = if inside { smooth(far(c, base), 10.0, 64.0) } else { 0.0 };
                a[i] = v;
                // the plate's colour taken out of the soft edges
                col[i] = if v > 0.02 { [0, 1, 2].map(|k| (base[k] + (c[k] - base[k]) / v).clamp(0.0, 255.0)) } else { c };
            }
        }
        if same >= 0.6 {
            wash(&mut a, |i| rgb(im.get_pixel((i % n) as u32, (i / n) as u32)), n);
        }
    } else {
        // a shape on its own: it gets a plate, light or dark, and room
        let m = (N as f32 * 0.66) as u32;
        let im = image::imageops::resize(&sq, m, m, image::imageops::FilterType::Triangle);
        let off = ((N - m) / 2) as usize;
        let (mut sum, mut all) = (0.0, 0.001);
        for (x, y, p) in im.enumerate_pixels() {
            let i = (y as usize + off) * n + x as usize + off;
            (a[i], col[i]) = (p[3] as f32 / 255.0, rgb(p));
            sum += lum(col[i]) * a[i];
            all += a[i];
        }
        (top, bottom) = if sum / all > 0.82 { ([58.0, 63.0, 82.0], [30.0, 33.0, 44.0]) } else { ([255.0; 3], [246.0, 247.0, 250.0]) };
    }
    // one shape of it, for the tinted and the clear pack
    let covers = share(&a);
    let mut mono = a.clone();
    if !(0.015..=0.62).contains(&covers) {
        let ch = |f: &dyn Fn([f32; 3]) -> f32| -> Vec<f32> { (0..n * n).map(|i| f(col[i])).collect() };
        let light = ch(&|c| c[0].min(c[1]).min(c[2]));
        let dark = ch(&|c| 255.0 - c[0].max(c[1]).max(c[2]));
        let pick = |v: Vec<f32>| -> Option<Vec<f32>> {
            let mut s = v.clone();
            s.sort_by(f32::total_cmp);
            let (low, high) = (s[s.len() / 2], s[s.len() * 99 / 100]);
            let m: Vec<f32> = v.iter().zip(&a).map(|(v, a)| smooth(*v, low + (high - low) * 0.35, low + (high - low) * 0.75) * a).collect();
            (high - low > 70.0 && (0.02..=0.55).contains(&share(&m))).then_some(m)
        };
        mono = pick(light).or_else(|| pick(dark)).unwrap_or_else(|| (0..n * n).map(|i| a[i] * (0.15 + 0.85 * lum(col[i]))).collect());
    }
    let weight = a.iter().sum::<f32>().max(0.001);
    let ink = (0..n * n).map(|i| lum(col[i]) * a[i]).sum::<f32>() / weight < 0.24;
    // the same light from above as the system's own plates
    let white = lum(top) > 0.85;
    let lift = |c: [f32; 3], f: f32| c.map(|v| if f > 0.0 { v + (255.0 - v) * f } else { v * (1.0 + f) }.round().clamp(0.0, 255.0));
    let (p0, p1) = (lift(top, if white { 0.0 } else { 0.10 }), lift(bottom, if white { -0.06 } else { -0.18 }));
    let img = |f: &dyn Fn(usize) -> ([f32; 3], f32)| {
        RgbaImage::from_fn(N, N, |x, y| {
            let (c, a) = f(y as usize * n + x as usize);
            Rgba([c[0] as u8, c[1] as u8, c[2] as u8, (a * 255.0).round() as u8])
        })
    };
    let half = N as f32 / 2.0;
    let round = N as f32 * 0.235;
    let picture = img(&|i| {
        let (x, y) = ((i % n) as f32, (i / n) as f32);
        let f = y / (n - 1) as f32;
        let c = [0, 1, 2].map(|k| (p0[k] + (p1[k] - p0[k]) * f) * (1.0 - a[i]) + col[i][k] * a[i]);
        let (dx, dy) = ((x + 0.5 - half).abs() - (half - round), (y + 0.5 - half).abs() - (half - round));
        (c, (0.5 - (dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - round)).clamp(0.0, 1.0))
    });
    Some(Parts {
        picture,
        mark: img(&|i| (col[i], a[i])),
        mono: img(&|i| ([255.0; 3], mono[i])),
        ink,
        top: p0.map(|v| v as u8),
        bottom: p1.map(|v| v as u8),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(f: impl Fn(f32, f32) -> [u8; 4]) -> RgbaImage {
        RgbaImage::from_fn(192, 192, |x, y| Rgba(f(x as f32 - 95.5, y as f32 - 95.5)))
    }

    #[test]
    fn a_round_icon_gives_its_plate_and_its_mark() {
        let p = parts(&icon(|x, y| if x.hypot(y) < 30.0 { [255, 255, 255, 255] } else if x.hypot(y) < 94.0 { [200, 20, 30, 255] } else { [0, 0, 0, 0] })).unwrap();
        // red to its very corner now, white in the middle, nothing between
        assert!(p.top[0] > 190 && p.top[1] < 60 && p.bottom[0] > 140, "{:?} {:?}", p.top, p.bottom);
        assert_eq!(p.mark.get_pixel(72, 72)[3], 255);
        assert_eq!(p.mark.get_pixel(20, 72)[3], 0);
        assert_eq!(p.mark.get_pixel(1, 72)[3], 0, "the old edge is gone");
        assert!(p.picture.get_pixel(12, 12)[0] > 140 && p.picture.get_pixel(12, 12)[3] == 255);
        assert_eq!(p.picture.get_pixel(0, 0)[3], 0);
        assert!(!p.ink);
    }

    #[test]
    fn a_shape_alone_gets_a_plate_it_shows_on() {
        let bar = |c: [u8; 3]| icon(move |x, y| if x.abs() < 90.0 && y.abs() < 30.0 { [c[0], c[1], c[2], 255] } else { [0; 4] });
        let p = parts(&bar([10, 10, 10])).unwrap();
        assert!(p.top[0] > 240 && p.ink);
        let p = parts(&bar([255, 255, 255])).unwrap();
        assert!(p.top[0] < 90 && !p.ink);
        assert_eq!(p.mark.get_pixel(4, 72)[3], 0, "room around it");
    }

    #[test]
    fn a_white_sign_on_many_colours_is_still_a_shape() {
        let p = parts(&icon(|x, y| if x.hypot(y) < 40.0 { [255; 4] } else { [(x + 128.0) as u8, 40, (y + 128.0) as u8, 255] })).unwrap();
        assert!(p.mono.get_pixel(72, 72)[3] > 240);
        assert!(p.mono.get_pixel(8, 72)[3] < 40);
    }

    #[test]
    fn a_plate_of_several_colours_leaves_nothing_behind() {
        // teal on the left, red on the right, a white dot in the middle
        let p = parts(&icon(|x, y| if x.hypot(y) < 40.0 { [255; 4] } else { let k = (x + 96.0) / 192.0; [(150.0 + 55.0 * k) as u8, (150.0 - 60.0 * k) as u8, 150, 255] })).unwrap();
        assert_eq!(p.mark.get_pixel(72, 72)[3], 255);
        for x in [6, 16, 30, 114, 128, 138] {
            assert_eq!(p.mark.get_pixel(x, 72)[3], 0, "at {x}");
        }
    }

    #[test]
    fn nothing_in_it_gives_nothing() {
        assert!(parts(&RgbaImage::new(64, 64)).is_none());
        assert!(svg("<svg", 64).is_none());
    }

    /// Looked at by eye: every APK, PNG and SVG of a folder (NOXEN_ICONS) in
    /// its parts, written to NOXEN_ICONS_OUT. Does nothing without them
    #[test]
    fn a_folder_of_real_ones() {
        let (Some(d), Some(o)) = (std::env::var_os("NOXEN_ICONS"), std::env::var_os("NOXEN_ICONS_OUT")) else { return };
        let files = std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_file());
        for f in files {
            let name = f.file_name().unwrap().to_string_lossy().to_string();
            let i = if name.ends_with(".apk") {
                let layers = crate::apk::icon_layers(&f);
                eprintln!("{name}: layers {} widgets {:?}", layers.is_some(), crate::apk::providers(&f).map(|v| v.len()));
                layers.or_else(|| crate::apk::icon_png(&f)).and_then(|b| image::load_from_memory(&b).ok()).map(|i| i.to_rgba8())
            } else {
                read(&f)
            };
            let Some(p) = i.as_ref().and_then(parts) else {
                eprintln!("{name}: nothing");
                continue;
            };
            let mut sheet = RgbaImage::from_pixel(N * 3, N, Rgba([90, 90, 110, 255]));
            for (k, i) in [&p.picture, &p.mark, &p.mono].into_iter().enumerate() {
                image::imageops::overlay(&mut sheet, i, (k as u32 * N) as i64, 0);
            }
            sheet.save(std::path::Path::new(&o).join(format!("{name}.png"))).unwrap();
        }
    }
}
