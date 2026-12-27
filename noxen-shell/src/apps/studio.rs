//! NOXEN Studio: the picture editor, boards, colours, the ruler, the touch
//! test and the storage cleaner. One app, nothing in memory until it opens;
//! the heavy work runs off the interface's thread.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use image::{Rgba, RgbaImage};
use slint::{Color, ComponentHandle, Model, ModelRc, VecModel};

use crate::controller::{model, remember, shared, toast, ui_handle};
use crate::files::{self, Kind};
use crate::{AppWindow, StuBoard, StuClean, StuInk, StuNode, StuPic, StuStroke, StudioG};

/// The longest side while editing: enough for the screen and a print, and
/// a photo of 13 million points does not fill 2 GB of memory
const LONGEST: u32 = 2560;
const UNDO: usize = 3;
const PICS: usize = 120;

pub const INKS: [u32; 8] = [0xff453a, 0xffb340, 0xffe45c, 0x4cd964, 0x4f9bff, 0xb388ff, 0xffffff, 0x101014];

fn rgb(x: u32) -> Color {
    Color::from_rgb_u8((x >> 16) as u8, (x >> 8) as u8, x as u8)
}

// ---------- The picture ----------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tool {
    Pen,
    Marker,
    Box,
    Hide,
    Crop,
}

/// Points as parts of the picture: x of its width, y of its height
#[derive(Clone)]
struct Stroke {
    tool: Tool,
    pts: Vec<(f32, f32)>,
    ink: u32,
    /// part of the picture's width
    w: f32,
}

#[derive(Default)]
struct Edit {
    base: Option<Arc<RgbaImage>>,
    strokes: Vec<Stroke>,
    /// the picture and its strokes before each change of the whole of it
    before: Vec<(Arc<RgbaImage>, Vec<Stroke>)>,
    /// goes up with every picture opened: late answers are dropped
    gen: u32,
    drawing: bool,
}

thread_local! {
    static EDIT: RefCell<Edit> = RefCell::new(Edit::default());
    static STROKES: Rc<VecModel<StuStroke>> = Rc::new(VecModel::default());
    static CELLS: Rc<VecModel<bool>> = Rc::new(VecModel::default());
    static PICS_M: Rc<VecModel<StuPic>> = Rc::new(VecModel::default());
    static COLOR: Cell<u32> = const { Cell::new(0) };
    static ARMED: RefCell<String> = const { RefCell::new(String::new()) };
    static BOARD: RefCell<Board> = RefCell::new(Board::default());
    static NODES: Rc<VecModel<StuNode>> = Rc::new(VecModel::default());
    static INK: Rc<VecModel<StuInk>> = Rc::new(VecModel::default());
    /// the PDF page being written on, and its picture
    static SHEET: RefCell<Option<(Sheet, PathBuf)>> = const { RefCell::new(None) };
}

fn corners(p: &[(f32, f32)]) -> Option<(f32, f32, f32, f32)> {
    let (a, b) = (*p.first()?, *p.last()?);
    Some((a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)))
}

/// The line on the screen, in thousandths of the picture's width
fn path(s: &Stroke, ratio: f32) -> String {
    let at = |(x, y): (f32, f32)| format!("{:.1} {:.1}", x * 1000.0, y * 1000.0 * ratio);
    match s.tool {
        Tool::Pen | Tool::Marker => {
            let mut t = String::new();
            for (i, p) in s.pts.iter().enumerate() {
                t.push_str(if i == 0 { "M " } else { " L " });
                t.push_str(&at(*p));
            }
            // a tap is a dot
            if s.pts.len() == 1 {
                t.push_str(&format!(" L {}", at((s.pts[0].0 + 0.0005, s.pts[0].1))));
            }
            t
        }
        _ => match corners(&s.pts) {
            Some((x0, y0, x1, y1)) => format!("M {} L {} L {} L {} Z", at((x0, y0)), at((x1, y0)), at((x1, y1)), at((x0, y1))),
            None => String::new(),
        },
    }
}

fn row(s: &Stroke, ratio: f32) -> StuStroke {
    let c = rgb(s.ink);
    StuStroke {
        path: path(s, ratio).into(),
        tint: if s.tool == Tool::Marker { c.with_alpha(0.4) } else { c },
        w: s.w,
        kind: s.tool as i32,
    }
}

/// Distance from p to the piece a-b
fn far(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = dx * dx + dy * dy;
    let t = if l <= 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l).clamp(0.0, 1.0) };
    ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
}

/// The corners of a line drawn by hand: points nearer than `eps` to the piece
/// between two others go
fn corners_of(p: &[(f32, f32)], eps: f32, out: &mut Vec<(f32, f32)>) {
    let (Some(a), Some(b)) = (p.first(), p.last()) else { return };
    let (k, d) = p.iter().enumerate().map(|(i, q)| (i, far(*q, *a, *b))).fold((0, 0.0), |m, x| if x.1 > m.1 { x } else { m });
    if d > eps && k > 0 && k + 1 < p.len() {
        corners_of(&p[..=k], eps, out);
        corners_of(&p[k..], eps, out);
    } else {
        out.push(*a);
    }
}

fn area(p: &[(f32, f32)]) -> f32 {
    (0..p.len()).map(|i| { let (a, b) = (p[i], p[(i + 1) % p.len()]); a.0 * b.1 - b.0 * a.1 }).sum::<f32>().abs() / 2.0
}

/// What was meant by a shape drawn by hand: a straight line, a rectangle, a
/// triangle, a slanted square, an ellipse or a circle. None: something else
fn meant(pts: &[(f32, f32)], ratio: f32) -> Option<Vec<(f32, f32)>> {
    if pts.len() < 3 {
        return None;
    }
    let p: Vec<(f32, f32)> = pts.iter().map(|p| (p.0, p.1 * ratio)).collect();
    let d = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);
    let long: f32 = p.windows(2).map(|w| d(w[0], w[1])).sum();
    let gap = d(p[0], p[p.len() - 1]);
    let (x0, x1) = p.iter().fold((f32::MAX, f32::MIN), |m, q| (m.0.min(q.0), m.1.max(q.0)));
    let (y0, y1) = p.iter().fold((f32::MAX, f32::MIN), |m, q| (m.0.min(q.1), m.1.max(q.1)));
    let (w, h) = (x1 - x0, y1 - y0);
    let back = |v: Vec<(f32, f32)>| Some(v.into_iter().map(|q| (q.0, q.1 / ratio)).collect::<Vec<_>>());
    if long < 0.03 {
        return None;
    }
    if gap > long * 0.93 {
        // nearly level or upright: quite so
        let (a, mut b) = (p[0], p[p.len() - 1]);
        if h < w * 0.06 { b.1 = a.1 } else if w < h * 0.06 { b.0 = a.0 }
        return back(vec![a, b]);
    }
    if gap > long * 0.18 || w < 0.01 || h < 0.01 {
        return None;
    }
    let full = area(&p) / (w * h);
    let shut = |mut v: Vec<(f32, f32)>| { v.push(v[0]); back(v) };
    if full > 0.87 {
        let (mut x1, mut y1) = (x1, y1);
        if (w - h).abs() < w.max(h) * 0.12 { let s = (w + h) / 2.0; x1 = x0 + s; y1 = y0 + s; }
        return shut(vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]);
    }
    // the far point from the start splits a closed line in two open ones
    let k = (0..p.len()).max_by(|a, b| d(p[0], p[*a]).total_cmp(&d(p[0], p[*b])))?;
    let (mut c, eps) = (Vec::new(), w.hypot(h) * 0.09);
    corners_of(&p[..=k], eps, &mut c);
    corners_of(&p[k..], eps, &mut c);
    // a line begun in the middle of a side has one corner that is none
    let n = c.len();
    if n > 3 && far(c[0], c[n - 1], c[1]) < eps { c.remove(0); }
    if (3..=4).contains(&c.len()) && area(&c) > area(&p) * 0.92 {
        return shut(c);
    }
    if (0.68..=0.87).contains(&full) {
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let (mut rx, mut ry) = (w / 2.0, h / 2.0);
        if (rx - ry).abs() < rx.max(ry) * 0.15 { rx = (rx + ry) / 2.0; ry = rx; }
        return back((0..=64).map(|i| { let (s, c) = (i as f32 / 64.0 * std::f32::consts::TAU).sin_cos(); (cx + rx * c, cy + ry * s) }).collect());
    }
    None
}

/// One stroke into the picture. The whole line is one mask first: a marker
/// that crosses itself does not get darker there
fn draw(img: &mut RgbaImage, s: &Stroke) {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let ink = [(s.ink >> 16) as u8, (s.ink >> 8) as u8, s.ink as u8];
    if s.tool == Tool::Hide {
        // one flat colour: a blur or big squares can be read back
        if let Some((x0, y0, x1, y1)) = corners(&s.pts) {
            for y in (y0 * h).max(0.0) as u32..((y1 * h).ceil().max(0.0) as u32).min(img.height()) {
                for x in (x0 * w).max(0.0) as u32..((x1 * w).ceil().max(0.0) as u32).min(img.width()) {
                    img.put_pixel(x, y, Rgba([128, 128, 128, 255]));
                }
            }
        }
        return;
    }
    let mut p: Vec<(f32, f32)> = s.pts.iter().map(|(x, y)| (x * w, y * h)).collect();
    if s.tool == Tool::Box {
        let Some((x0, y0, x1, y1)) = corners(&p) else { return };
        p = vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)];
    }
    if p.len() == 1 {
        p.push(p[0]);
    }
    let r = (s.w * w / 2.0).max(0.5);
    let edge = |v: f32, max: u32| v.max(0.0).min(max as f32) as usize;
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, 0.0f32, 0.0f32);
    for (x, y) in &p {
        (x0, y0, x1, y1) = (x0.min(*x), y0.min(*y), x1.max(*x), y1.max(*y));
    }
    let (bx, by) = (edge(x0 - r - 1.0, img.width()), edge(y0 - r - 1.0, img.height()));
    let (ex, ey) = (edge(x1 + r + 2.0, img.width()), edge(y1 + r + 2.0, img.height()));
    if ex <= bx || ey <= by {
        return;
    }
    let bw = ex - bx;
    let mut mask = vec![0u8; bw * (ey - by)];
    for ab in p.windows(2) {
        let (a, b) = (ab[0], ab[1]);
        for y in edge(a.1.min(b.1) - r - 1.0, img.height()).max(by)..edge(a.1.max(b.1) + r + 2.0, img.height()).min(ey) {
            for x in edge(a.0.min(b.0) - r - 1.0, img.width()).max(bx)..edge(a.0.max(b.0) + r + 2.0, img.width()).min(ex) {
                let c = ((r + 0.5 - far((x as f32 + 0.5, y as f32 + 0.5), a, b)).clamp(0.0, 1.0) * 255.0) as u8;
                let m = &mut mask[(y - by) * bw + x - bx];
                *m = (*m).max(c);
            }
        }
    }
    let strength = if s.tool == Tool::Marker { 0.4 } else { 1.0 };
    for (i, m) in mask.iter().enumerate().filter(|(_, m)| **m > 0) {
        let a = *m as f32 / 255.0 * strength;
        let px = img.get_pixel_mut((bx + i % bw) as u32, (by + i / bw) as u32);
        for k in 0..3 {
            px.0[k] = (px.0[k] as f32 * (1.0 - a) + ink[k] as f32 * a).round() as u8;
        }
        px.0[3] = px.0[3].max((a * 255.0) as u8);
    }
}

fn flatten(base: &RgbaImage, strokes: &[Stroke]) -> RgbaImage {
    let mut img = base.clone();
    for s in strokes.iter().filter(|s| s.tool != Tool::Crop) {
        draw(&mut img, s);
    }
    img
}

/// A photographed page: grey, and the paper white however the light fell.
/// Each point against the average around it
fn paper(img: &RgbaImage) -> RgbaImage {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let g: Vec<u8> = img.pixels().map(|p| ((p.0[0] as u32 * 77 + p.0[1] as u32 * 150 + p.0[2] as u32 * 29) >> 8) as u8).collect();
    let mut sum = vec![0u32; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut line = 0u32;
        for x in 0..w {
            line += g[y * w + x] as u32;
            sum[(y + 1) * (w + 1) + x + 1] = sum[y * (w + 1) + x + 1] + line;
        }
    }
    let r = (w.max(h) / 24).max(4);
    RgbaImage::from_fn(w as u32, h as u32, |x, y| {
        let (x, y) = (x as usize, y as usize);
        let (x0, y0, x1, y1) = (x.saturating_sub(r), y.saturating_sub(r), (x + r).min(w), (y + r).min(h));
        let at = |x: usize, y: usize| sum[y * (w + 1) + x] as i64;
        let mean = (at(x1, y1) + at(x0, y0) - at(x0, y1) - at(x1, y0)) as f32 / ((x1 - x0) * (y1 - y0)) as f32;
        let v = g[y * w + x] as f32 / mean.max(1.0);
        // paper from 0.88 of the average up, ink from 0.5 down
        let v = (((v - 0.5) / 0.38).clamp(0.0, 1.0) * 255.0) as u8;
        Rgba([v, v, v, 255])
    })
}

fn crop(img: &RgbaImage, p: &[(f32, f32)]) -> Option<RgbaImage> {
    let (x0, y0, x1, y1) = corners(p)?;
    let (w, h) = (img.width() as f32, img.height() as f32);
    let (x, y) = ((x0 * w) as u32, (y0 * h) as u32);
    let (cw, ch) = (((x1 - x0) * w) as u32, ((y1 - y0) * h) as u32);
    // a tap is not a crop
    if cw < 16 || ch < 16 {
        return None;
    }
    Some(image::imageops::crop_imm(img, x, y, cw.min(img.width() - x), ch.min(img.height() - y)).to_image())
}

fn effect(img: RgbaImage, what: &str) -> RgbaImage {
    match what {
        "gray" => image::DynamicImage::ImageRgba8(img).grayscale().to_rgba8(),
        "paper" => paper(&img),
        "left" => image::imageops::rotate270(&img),
        "right" => image::imageops::rotate90(&img),
        _ => img,
    }
}

fn load(p: &Path) -> Option<RgbaImage> {
    use image::ImageDecoder;
    let mut d = image::ImageReader::open(p).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    // a phone's photo says which side is up
    let turn = d.orientation().ok();
    let mut img = image::DynamicImage::from_decoder(d).ok()?;
    if let Some(t) = turn {
        img.apply_orientation(t);
    }
    if img.width().max(img.height()) > LONGEST {
        img = img.resize(LONGEST, LONGEST, image::imageops::FilterType::Triangle);
    }
    Some(img.to_rgba8())
}

fn jpeg(img: &RgbaImage, quality: u8) -> Option<Vec<u8>> {
    // what is see-through becomes white: JPEG has no such thing
    let flat = image::RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let p = img.get_pixel(x, y).0;
        let a = p[3] as u32;
        image::Rgb([0, 1, 2].map(|k| ((p[k] as u32 * a + 255 * (255 - a)) / 255) as u8))
    });
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&flat).ok()?;
    Some(out)
}

/// One A4 page with the picture as large as it fits
fn pdf(jpg: &[u8], w: u32, h: u32) -> Vec<u8> {
    let (pw, ph) = if w > h { (842.0f32, 595.0f32) } else { (595.0, 842.0) };
    pdf_on(jpg, w, h, pw, ph, 20.0)
}

fn pdf_on(jpg: &[u8], w: u32, h: u32, pw: f32, ph: f32, edge: f32) -> Vec<u8> {
    let k = ((pw - 2.0 * edge) / w as f32).min((ph - 2.0 * edge) / h as f32);
    let (iw, ih) = (w as f32 * k, h as f32 * k);
    let draw = format!("q {iw:.2} 0 0 {ih:.2} {:.2} {:.2} cm /I Do Q", (pw - iw) / 2.0, (ph - ih) / 2.0);
    let objs: [(String, &[u8]); 5] = [
        ("<< /Type /Catalog /Pages 2 0 R >>".into(), b""),
        ("<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(), b""),
        (format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw} {ph}] /Resources << /XObject << /I 4 0 R >> >> /Contents 5 0 R >>"), b""),
        (format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>", jpg.len()), jpg),
        (format!("<< /Length {} >>", draw.len()), draw.as_bytes()),
    ];
    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut at = Vec::new();
    for (i, (head, data)) in objs.iter().enumerate() {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n{head}\n", i + 1).into_bytes());
        if !data.is_empty() {
            out.extend_from_slice(b"stream\n");
            out.extend_from_slice(data);
            out.extend_from_slice(b"\nendstream\n");
        }
        out.extend_from_slice(b"endobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).into_bytes());
    for a in &at {
        out.extend(format!("{a:010} 00000 n \n").into_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", at.len() + 1).into_bytes());
    out
}

fn encode(img: &RgbaImage, format: &str) -> Option<(Vec<u8>, &'static str)> {
    let with = |f: image::ImageFormat| {
        let mut c = std::io::Cursor::new(Vec::new());
        img.write_to(&mut c, f).ok()?;
        Some(c.into_inner())
    };
    Some(match format {
        "JPEG" => (jpeg(img, 88)?, "jpg"),
        "WebP" => (with(image::ImageFormat::WebP)?, "webp"),
        "PDF" => (pdf(&jpeg(img, 90)?, img.width(), img.height()), "pdf"),
        _ => (with(image::ImageFormat::Png)?, "png"),
    })
}

/// The picture and its strokes on the screen
fn show(ui: &AppWindow, picture: bool) {
    let g = ui.global::<StudioG>();
    EDIT.with(|e| {
        let e = e.borrow();
        let Some(b) = &e.base else { return };
        let ratio = b.height() as f32 / b.width() as f32;
        STROKES.with(|m| m.set_vec(e.strokes.iter().map(|s| row(s, ratio)).collect::<Vec<_>>()));
        if picture {
            let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(b.as_raw(), b.width(), b.height());
            g.set_pic(slint::Image::from_rgba8(buf));
            g.set_pic_w(b.width() as f32);
            g.set_pic_h(b.height() as f32);
        }
    });
}

fn on_ui(f: impl FnOnce(AppWindow) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = ui_handle() {
            f(ui);
        }
    });
}

/// A page of a PDF to write on with the pen
#[derive(Clone)]
struct Sheet {
    pdf: PathBuf,
    page: u32,
    pages: u32,
}

/// Studio opens on this page; saved, it takes its place in a copy of the PDF
pub fn write_on(ui: &AppWindow, pdf: &Path, page: u32, pages: u32) {
    let sheet = Sheet { pdf: pdf.to_path_buf(), page, pages };
    let png = std::env::temp_dir().join(format!("noxen-page-{}-{page}.png", std::process::id()));
    toast(ui, "Opening the page");
    crate::bg(move || {
        let ok = crate::media::pdf_render(&sheet.pdf, page, 1600, &png);
        on_ui(move |ui| {
            if !ok {
                toast(&ui, "This page can't be opened");
                return;
            }
            crate::nx::open_app(&ui, "studio");
            slint::Timer::single_shot(std::time::Duration::from_millis(500), move || {
                let Some(ui) = ui_handle() else { return };
                open_picture(&ui, &png);
                let name = sheet.pdf.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                ui.global::<StudioG>().set_pic_name(name.into());
                SHEET.with(|s| *s.borrow_mut() = Some((sheet, png)));
            });
        });
    });
}

/// The arguments that put page `n` of `all` back as the new one
fn merge(n: u32, all: u32, old: &str, new: &str) -> Vec<String> {
    let mut v = Vec::new();
    if n > 1 {
        v.extend([old.to_string(), format!("1-{}", n - 1)]);
    }
    v.extend([new.to_string(), "1".to_string()]);
    if n < all {
        v.extend([old.to_string(), format!("{}-{all}", n + 1)]);
    }
    v
}

/// The written page inside a copy beside the PDF. The PDF itself is not
/// touched. How large the copy is
fn save_sheet(img: &RgbaImage, s: &Sheet) -> Option<u64> {
    let jpg = jpeg(img, 90)?;
    let (w, h) = img.dimensions();
    let one = std::env::temp_dir().join(format!("noxen-written-{}.pdf", std::process::id()));
    std::fs::write(&one, pdf_on(&jpg, w, h, 595.0, 595.0 * h as f32 / w as f32, 0.0)).ok()?;
    let name = s.pdf.file_stem()?.to_string_lossy().to_string();
    let out = files::free_name(s.pdf.parent()?, &format!("{name} written.pdf"));
    let ok = std::process::Command::new("mutool")
        .args(["merge", "-o"])
        .arg(&out)
        .args(merge(s.page, s.pages, &s.pdf.to_string_lossy(), &one.to_string_lossy()))
        .status()
        .is_ok_and(|r| r.success());
    let _ = std::fs::remove_file(&one);
    if !ok {
        let _ = std::fs::remove_file(&out);
        return None;
    }
    Some(std::fs::metadata(&out).ok()?.len())
}

fn drop_sheet() {
    if let Some((_, png)) = SHEET.with(|s| s.borrow_mut().take()) {
        let _ = std::fs::remove_file(png);
    }
}

fn open_picture(ui: &AppWindow, p: &Path) {
    drop_sheet();
    let g = ui.global::<StudioG>();
    let gen = EDIT.with(|e| {
        let mut e = e.borrow_mut();
        let gen = e.gen.wrapping_add(1);
        *e = Edit { gen, ..Edit::default() };
        gen
    });
    STROKES.with(|m| m.set_vec(Vec::new()));
    g.set_pic(Default::default());
    g.set_pic_name(p.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default().into());
    g.set_busy(true);
    g.set_page("edit".into());
    let p = p.to_path_buf();
    crate::bg(move || {
        let img = load(&p);
        on_ui(move |ui| {
            if EDIT.with(|e| e.borrow().gen) != gen {
                return;
            }
            let g = ui.global::<StudioG>();
            g.set_busy(false);
            match img {
                Some(i) => {
                    EDIT.with(|e| e.borrow_mut().base = Some(Arc::new(i)));
                    show(&ui, true);
                }
                None => {
                    g.set_page("pics".into());
                    toast(&ui, "This picture can't be opened");
                }
            }
        });
    });
}

/// Paper to write and draw on by hand: 0 white, 1 with lines, 2 with squares
fn sheet_of(kind: i32) -> RgbaImage {
    RgbaImage::from_fn(1600, 2200, |x, y| {
        let line = match kind {
            1 => y > 160 && (y - 160) % 80 < 2,
            2 => x % 80 < 2 || y % 80 < 2,
            _ => false,
        };
        if line { Rgba([205, 214, 228, 255]) } else { Rgba([255, 255, 255, 255]) }
    })
}

fn new_page(ui: &AppWindow, kind: i32) {
    EDIT.with(|e| {
        let mut e = e.borrow_mut();
        let gen = e.gen.wrapping_add(1);
        *e = Edit { gen, base: Some(Arc::new(sheet_of(kind))), ..Edit::default() };
    });
    STROKES.with(|m| m.set_vec(Vec::new()));
    let g = ui.global::<StudioG>();
    g.set_pic_name(format!("{} {}", crate::i18n::tr("Page"), chrono::Local::now().format("%d-%m %H.%M")).into());
    g.set_tool(0);
    g.set_ink(7);
    g.set_thick(0.05);
    g.set_page("edit".into());
    show(ui, true);
}

/// A change of the whole picture, off this thread. None: nothing to do
fn change(ui: &AppWindow, f: impl FnOnce(RgbaImage) -> Option<RgbaImage> + Send + 'static) {
    let g = ui.global::<StudioG>();
    if g.get_busy() {
        return;
    }
    let Some((base, strokes, gen)) = EDIT.with(|e| {
        let e = e.borrow();
        Some((e.base.clone()?, e.strokes.clone(), e.gen))
    }) else {
        return;
    };
    g.set_busy(true);
    crate::bg(move || {
        let out = f(flatten(&base, &strokes));
        on_ui(move |ui| {
            if EDIT.with(|e| e.borrow().gen) != gen {
                return;
            }
            ui.global::<StudioG>().set_busy(false);
            if let Some(img) = out {
                EDIT.with(|e| {
                    let mut e = e.borrow_mut();
                    e.before.push((base, strokes));
                    if e.before.len() > UNDO {
                        e.before.remove(0);
                    }
                    e.base = Some(Arc::new(img));
                    e.strokes.clear();
                });
            }
            show(&ui, true);
        });
    });
}

fn stroke(ui: &AppWindow, phase: i32, x: f32, y: f32) {
    let g = ui.global::<StudioG>();
    if g.get_busy() {
        return;
    }
    let (x, y) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
    let mut cut = None;
    EDIT.with(|e| {
        let mut e = e.borrow_mut();
        let Some(ratio) = e.base.as_ref().map(|b| b.height() as f32 / b.width() as f32) else { return };
        match phase {
            0 => {
                let tool = [Tool::Pen, Tool::Marker, Tool::Box, Tool::Hide, Tool::Crop][g.get_tool().clamp(0, 4) as usize];
                let w = (0.002 + 0.028 * g.get_thick()) * if tool == Tool::Marker { 3.0 } else { 1.0 };
                let s = Stroke { tool, pts: vec![(x, y)], ink: INKS[g.get_ink().clamp(0, 7) as usize], w };
                STROKES.with(|m| m.push(row(&s, ratio)));
                e.strokes.push(s);
                e.drawing = true;
            }
            _ if e.drawing => {
                let Some(s) = e.strokes.last_mut() else { return };
                let line = matches!(s.tool, Tool::Pen | Tool::Marker);
                let last = *s.pts.last().unwrap_or(&(x, y));
                // a finger that rests adds nothing
                if !line || (x - last.0).abs() + (y - last.1).abs() > 0.003 {
                    if !line && s.pts.len() > 1 {
                        s.pts.pop();
                    }
                    s.pts.push((x, y));
                    let r = row(s, ratio);
                    STROKES.with(|m| m.set_row_data(m.row_count().saturating_sub(1), r));
                }
                if phase == 2 {
                    e.drawing = false;
                    if g.get_straight() {
                        if let Some(s) = e.strokes.last_mut().filter(|s| matches!(s.tool, Tool::Pen | Tool::Marker)) {
                            if let Some(p) = meant(&s.pts, ratio) {
                                s.pts = p.into_iter().map(|p| (p.0.clamp(0.0, 1.0), p.1.clamp(0.0, 1.0))).collect();
                                let r = row(s, ratio);
                                STROKES.with(|m| m.set_row_data(m.row_count().saturating_sub(1), r));
                            }
                        }
                    }
                    let s = e.strokes.last().map(|s| (s.tool, s.pts.clone()));
                    match s {
                        Some((Tool::Crop, pts)) => {
                            e.strokes.pop();
                            cut = Some(pts);
                        }
                        // a tap with a box tool leaves nothing
                        Some((Tool::Box | Tool::Hide, pts)) if pts.len() < 2 => {
                            e.strokes.pop();
                            STROKES.with(|m| {
                                if m.row_count() > 0 {
                                    m.remove(m.row_count() - 1);
                                }
                            });
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    });
    if let Some(p) = cut {
        change(ui, move |img| crop(&img, &p));
    }
}

fn undo(ui: &AppWindow) {
    if ui.global::<StudioG>().get_busy() {
        return;
    }
    let whole = EDIT.with(|e| {
        let mut e = e.borrow_mut();
        if e.strokes.pop().is_some() {
            return false;
        }
        match e.before.pop() {
            Some((b, s)) => {
                e.base = Some(b);
                e.strokes = s;
                true
            }
            None => false,
        }
    });
    show(ui, whole);
}

fn save(ui: &AppWindow, format: &str, size: i32) {
    let g = ui.global::<StudioG>();
    if g.get_busy() {
        return;
    }
    let Some((base, strokes)) = EDIT.with(|e| {
        let e = e.borrow();
        Some((e.base.clone()?, e.strokes.clone()))
    }) else {
        return;
    };
    g.set_busy(true);
    let (name, format) = (g.get_pic_name().to_string(), format.to_string());
    let sheet = SHEET.with(|s| s.borrow().as_ref().map(|x| x.0.clone())).filter(|_| format == "PDF");
    crate::bg(move || {
        let mut img = flatten(&base, &strokes);
        if size < 100 {
            let to = |v: u32| (v * size.clamp(10, 100) as u32 / 100).max(1);
            img = image::imageops::resize(&img, to(img.width()), to(img.height()), image::imageops::FilterType::Triangle);
        }
        if let Some(s) = sheet {
            let done = save_sheet(&img, &s);
            on_ui(move |ui| {
                ui.global::<StudioG>().set_busy(false);
                toast(&ui, if done.is_some() { "Saved beside the PDF, as a copy" } else { "Couldn't save the PDF" });
            });
            return;
        }
        let dir = files::home().join("Pictures/Studio");
        let done = encode(&img, &format).and_then(|(bytes, ext)| {
            std::fs::create_dir_all(&dir).ok()?;
            let len = bytes.len() as u64;
            std::fs::write(files::free_name(&dir, &format!("{name}.{ext}")), bytes).ok()?;
            Some(len)
        });
        on_ui(move |ui| {
            ui.global::<StudioG>().set_busy(false);
            match done {
                Some(len) => toast(&ui, &format!("{} · {}", crate::i18n::tr("Saved in Pictures, Studio"), files::human_size(len))),
                None => toast(&ui, "Couldn't save the picture"),
            }
        });
    });
}

fn load_pics() {
    crate::bg(|| {
        let mut v = crate::media::scan(&files::home());
        v.retain(|e| e.kind == Kind::Image);
        v.sort_by_key(|e| std::cmp::Reverse(e.modified));
        v.truncate(PICS);
        let first: Vec<(PathBuf, String, u64)> = v.iter().map(|e| (e.path.clone(), e.name.clone(), e.size)).collect();
        on_ui(move |_| {
            let rows = first
                .into_iter()
                .map(|(p, n, size)| StuPic { path: p.to_string_lossy().to_string().into(), name: n.into(), info: files::human_size(size).into(), ..Default::default() })
                .collect::<Vec<_>>();
            PICS_M.with(|m| m.set_vec(rows));
        });
        // the small pictures one by one, as Files makes them
        for e in v {
            let t = crate::media::thumb_path(&e.path);
            if !t.exists() && !crate::media::image_thumb(&e.path, &t, 240) {
                continue;
            }
            let path = e.path.to_string_lossy().to_string();
            on_ui(move |_| {
                let Ok(img) = slint::Image::load_from_path(&t) else { return };
                PICS_M.with(|m| {
                    if let Some((i, mut r)) = m.iter().enumerate().find(|(_, r)| r.path.as_str() == path) {
                        r.thumb = img;
                        r.ready = true;
                        m.set_row_data(i, r);
                    }
                });
            });
        }
    });
}

// ---------- Boards ----------

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Node {
    id: i32,
    x: f32,
    y: f32,
    text: String,
    tint: usize,
    shape: i32,
    link: i32,
    pic: String,
}

/// A line of the pen, in the board's own places
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Line {
    tint: usize,
    w: f32,
    pts: Vec<(f32, f32)>,
}

impl Line {
    /// Its box with half its thickness around it, and the line inside that
    fn row(&self) -> StuInk {
        let far = |f: fn(f32, f32) -> f32, k: usize, from: f32| self.pts.iter().map(|p| if k == 0 { p.0 } else { p.1 }).fold(from, f);
        let pad = self.w / 2.0 + 1.0;
        let (x0, y0) = (far(f32::min, 0, f32::MAX) - pad, far(f32::min, 1, f32::MAX) - pad);
        let (x1, y1) = (far(f32::max, 0, f32::MIN) + pad, far(f32::max, 1, f32::MIN) + pad);
        let mut path = String::new();
        for (i, (x, y)) in self.pts.iter().enumerate() {
            path += &format!("{} {:.1} {:.1} ", if i == 0 { "M" } else { "L" }, x - x0, y - y0);
        }
        // a dot is a line that goes nowhere
        if let [(x, y)] = self.pts[..] {
            path += &format!("L {:.1} {:.1}", x - x0 + 0.1, y - y0);
        }
        StuInk { x: x0, y: y0, w: (x1 - x0).max(1.0), h: (y1 - y0).max(1.0), path: path.into(), tint: rgb(INKS[self.tint.min(INKS.len() - 1)]), thick: self.w }
    }

    /// Does the rubber at this place touch it
    fn near(&self, x: f32, y: f32, r: f32) -> bool {
        let hit = |a: (f32, f32), b: (f32, f32)| {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let l = dx * dx + dy * dy;
            let t = if l == 0.0 { 0.0 } else { (((x - a.0) * dx + (y - a.1) * dy) / l).clamp(0.0, 1.0) };
            (a.0 + t * dx - x).hypot(a.1 + t * dy - y) <= r + self.w / 2.0
        };
        self.pts.windows(2).any(|p| hit(p[0], p[1])) || self.pts.first().is_some_and(|p| hit(*p, *p))
    }
}

/// The pen on the board: 0 down, 1 moved, 2 up. A rubber takes whole lines
fn board_ink(ui: &AppWindow, phase: i32, x: f32, y: f32) {
    let g = ui.global::<StudioG>();
    if g.get_board_pen() == 2 {
        let gone = BOARD.with(|b| {
            let mut b = b.borrow_mut();
            let n = b.ink.len();
            b.ink.retain(|l| !l.near(x, y, 12.0));
            n != b.ink.len()
        });
        if gone {
            push_ink();
        }
        if phase == 2 {
            save_board();
        }
        return;
    }
    BOARD.with(|b| {
        let mut b = b.borrow_mut();
        if phase == 0 {
            b.ink.push(Line { tint: g.get_ink().max(0) as usize, w: 2.0 + g.get_thick() * 10.0, pts: vec![(x, y)] });
            let row = b.ink[b.ink.len() - 1].row();
            INK.with(|m| m.push(row));
            return;
        }
        let Some(l) = b.ink.last_mut() else { return };
        // steps smaller than the eye sees only make the file longer
        if l.pts.last().is_some_and(|p| (p.0 - x).hypot(p.1 - y) >= 2.0) {
            l.pts.push((x, y));
            let row = l.row();
            INK.with(|m| m.set_row_data(m.row_count().saturating_sub(1), row));
        }
    });
    if phase == 2 {
        save_board();
    }
}

fn push_ink() {
    let v: Vec<StuInk> = BOARD.with(|b| b.borrow().ink.iter().filter(|l| !l.pts.is_empty()).map(Line::row).collect());
    INK.with(|m| m.set_vec(v));
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Board {
    name: String,
    nodes: Vec<Node>,
    ink: Vec<Line>,
    #[serde(skip)]
    file: PathBuf,
}

impl Board {
    fn at(&self, id: i32) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }

    /// The middle of the one it hangs from
    fn from(&self, n: &Node) -> (f32, f32) {
        self.at(n.link).map(|i| &self.nodes[i]).map(|p| (p.x + 80.0, p.y + if p.pic.is_empty() { 28.0 } else { 70.0 })).unwrap_or((0.0, 0.0))
    }

    /// Gone, and what hung from it hangs from nothing
    fn remove(&mut self, id: i32) {
        self.nodes.retain(|n| n.id != id);
        for n in self.nodes.iter_mut().filter(|n| n.link == id) {
            n.link = -1;
        }
    }
}

fn boards_dir() -> PathBuf {
    files::home().join("Documents/NOXEN Boards")
}

fn node_row(b: &Board, n: &Node, pic: Option<slint::Image>) -> StuNode {
    let (lx, ly) = b.from(n);
    StuNode {
        id: n.id,
        x: n.x,
        y: n.y,
        text: n.text.clone().into(),
        tint: rgb(INKS[n.tint.min(INKS.len() - 1)]),
        shape: n.shape,
        link: if b.at(n.link).is_some() { n.link } else { -1 },
        lx,
        ly,
        has_pic: !n.pic.is_empty(),
        pic: pic.unwrap_or_default(),
    }
}

/// Every node again; the pictures already loaded are kept
fn push_board() {
    BOARD.with(|b| {
        let b = b.borrow();
        NODES.with(|m| {
            let old: Vec<StuNode> = m.iter().collect();
            let rows = b
                .nodes
                .iter()
                .map(|n| {
                    let pic = (!n.pic.is_empty()).then(|| {
                        old.iter().find(|o| o.id == n.id && o.has_pic).map(|o| o.pic.clone()).or_else(|| {
                            let p = Path::new(&n.pic);
                            let t = crate::media::thumb_path(p);
                            (t.exists() || crate::media::image_thumb(p, &t, 240)).then(|| slint::Image::load_from_path(&t).ok()).flatten()
                        })
                    });
                    node_row(&b, n, pic.flatten())
                })
                .collect::<Vec<_>>();
            m.set_vec(rows);
        });
    });
}

fn move_node(id: i32, x: f32, y: f32) {
    BOARD.with(|b| {
        let mut b = b.borrow_mut();
        let Some(i) = b.at(id) else { return };
        b.nodes[i].x = x;
        b.nodes[i].y = y;
        let b = &*b;
        NODES.with(|m| {
            for (k, n) in b.nodes.iter().enumerate().filter(|(_, n)| n.id == id || n.link == id) {
                if let Some(old) = m.row_data(k) {
                    m.set_row_data(k, node_row(b, n, Some(old.pic)));
                }
            }
        });
    });
}

fn save_board() {
    let (file, text) = BOARD.with(|b| {
        let b = b.borrow();
        (b.file.clone(), serde_json::to_string_pretty(&*b).unwrap_or_default())
    });
    if file.as_os_str().is_empty() || text.is_empty() {
        return;
    }
    // whole or not at all
    let tmp = file.with_extension("part");
    let ok = std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &file)).is_ok();
    if !ok {
        crate::controller::toast_any("Couldn't save the board");
    }
}

fn load_boards(ui: &AppWindow) {
    let mut v: Vec<files::Entry> = files::list(&boards_dir(), false).into_iter().filter(|e| e.name.ends_with(".json")).collect();
    v.sort_by_key(|e| std::cmp::Reverse(e.modified));
    let now = chrono::Local::now().naive_local();
    let rows = v
        .iter()
        .map(|e| {
            let n = std::fs::read_to_string(&e.path).ok().and_then(|t| serde_json::from_str::<Board>(&t).ok()).map(|b| b.nodes.len()).unwrap_or(0);
            StuBoard {
                file: e.path.to_string_lossy().to_string().into(),
                name: e.name.trim_end_matches(".json").into(),
                info: format!("{n} {}  ·  {}", crate::i18n::tr("notes"), crate::controller::when(e.modified, now)).into(),
            }
        })
        .collect();
    ui.global::<StudioG>().set_boards(model(rows));
}

fn open_board(ui: &AppWindow, b: Board) {
    let g = ui.global::<StudioG>();
    g.set_board_name(b.name.clone().into());
    g.set_sel(-1);
    NODES.with(|m| m.set_vec(Vec::new()));
    BOARD.with(|k| *k.borrow_mut() = b);
    g.set_board_pen(0);
    push_ink();
    push_board();
    g.set_page("board".into());
}

fn read_board(p: &Path) -> Option<Board> {
    let mut b: Board = serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()?;
    b.file = p.to_path_buf();
    b.name = p.file_stem()?.to_string_lossy().to_string();
    Some(b)
}

fn new_board(ui: &AppWindow, name: &str) {
    let name: String = name.trim().chars().filter(|c| !matches!(c, '/' | '\\' | '\0' | ':')).take(40).collect();
    let name = name.trim_start_matches('.').trim().to_string();
    if name.is_empty() {
        return;
    }
    let dir = boards_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        toast(ui, "Couldn't save the board");
        return;
    }
    let file = files::free_name(&dir, &format!("{name}.json"));
    let first = Node { id: 1, x: 220.0, y: 160.0, text: name.clone(), tint: 4, shape: 2, link: -1, pic: String::new() };
    let shown = file.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or(name);
    open_board(ui, Board { name: shown, nodes: vec![first], ink: Vec::new(), file });
    save_board();
}

fn add_node(ui: &AppWindow, x: f32, y: f32, linked: bool, pic: String) {
    let g = ui.global::<StudioG>();
    let sel = g.get_sel();
    let id = BOARD.with(|b| {
        let mut b = b.borrow_mut();
        let id = b.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        let from = b.at(sel).map(|i| b.nodes[i].clone()).filter(|_| linked);
        // beside the one it hangs from, each a step lower than the last
        let (x, y) = match &from {
            Some(f) => (f.x + 220.0, f.y + b.nodes.iter().filter(|n| n.link == f.id).count() as f32 * 76.0),
            None => (x + (id % 5) as f32 * 14.0, y + (id % 5) as f32 * 14.0),
        };
        b.nodes.push(Node { id, x, y, text: String::new(), tint: from.as_ref().map(|f| f.tint).unwrap_or(2), shape: 0, link: from.map(|f| f.id).unwrap_or(-1), pic });
        id
    });
    push_board();
    g.set_sel(id);
    g.set_sel_text("".into());
    save_board();
}

/// Changes the chosen node and shows it
fn with_sel(f: impl FnOnce(&mut Node)) {
    let Some(ui) = ui_handle() else { return };
    let sel = ui.global::<StudioG>().get_sel();
    BOARD.with(|b| {
        let mut b = b.borrow_mut();
        let Some(i) = b.at(sel) else { return };
        f(&mut b.nodes[i]);
        let b = &*b;
        NODES.with(|m| {
            if let Some(old) = m.row_data(i) {
                m.set_row_data(i, node_row(b, &b.nodes[i], Some(old.pic)));
            }
        });
    });
}

// ---------- Colours ----------

fn hsv(h: f32, s: f32, v: f32) -> u32 {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let u = |t: f32| ((t + v - c) * 255.0).round().clamp(0.0, 255.0) as u32;
    u(r) << 16 | u(g) << 8 | u(b)
}

fn to_hsv(c: u32) -> (f32, f32, f32) {
    let [r, g, b] = [c >> 16 & 255, c >> 8 & 255, c & 255].map(|x| x as f32 / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    let h = if d == 0.0 {
        0.0
    } else if hi == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if hi == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, if hi == 0.0 { 0.0 } else { d / hi }, hi)
}

fn light(c: u32) -> f32 {
    let f = |x: u32| {
        let v = (x & 255) as f32 / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c >> 16) + 0.7152 * f(c >> 8) + 0.0722 * f(c)
}

/// How far two colours are for the eye: 1 the same, 21 black on white
fn contrast(a: u32, b: u32) -> f32 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn set_color(ui: &AppWindow, c: u32) {
    COLOR.with(|k| k.set(c));
    let g = ui.global::<StudioG>();
    g.set_color(rgb(c));
    g.set_hex(format!("#{c:06X}").into());
    g.set_rgb(format!("{}, {}, {}", c >> 16 & 255, c >> 8 & 255, c & 255).into());
    g.set_on_white(format!("{:.1}", contrast(c, 0xffffff)).into());
    g.set_on_black(format!("{:.1}", contrast(c, 0)).into());
}

fn kept() -> Vec<u32> {
    shared()
        .and_then(|st| st.try_borrow().ok().and_then(|s| s.store.data.prefs.get("studio_colors").cloned()))
        .map(|t| t.split(',').filter_map(|x| u32::from_str_radix(x, 16).ok()).collect())
        .unwrap_or_default()
}

fn push_kept(ui: &AppWindow, v: &[u32]) {
    ui.global::<StudioG>().set_kept(model(v.iter().map(|c| rgb(*c)).collect()));
}

/// Around one point of a picture, the middle colour of a few pixels
fn colour_at(img: &RgbaImage, x: f32, y: f32) -> u32 {
    let (w, h) = (img.width() as i32, img.height() as i32);
    if w == 0 || h == 0 {
        return 0;
    }
    let (cx, cy) = ((x.clamp(0.0, 1.0) * w as f32) as i32, (y.clamp(0.0, 1.0) * h as f32) as i32);
    let mut v: [Vec<u8>; 3] = Default::default();
    for dy in -1..=1 {
        for dx in -1..=1 {
            let p = img.get_pixel((cx + dx).clamp(0, w - 1) as u32, (cy + dy).clamp(0, h - 1) as u32);
            (0..3).for_each(|k| v[k].push(p[k]));
        }
    }
    v.iter_mut().fold(0, |c, k| {
        k.sort_unstable();
        c << 8 | k[4] as u32
    })
}

thread_local! {
    static PROBE: Cell<Option<u32>> = const { Cell::new(None) };
}

fn probe(ui: &AppWindow, x: f32, y: f32) {
    let Some(c) = EDIT.with(|e| e.borrow().base.as_ref().map(|b| colour_at(b, x, y))) else { return };
    let t = match PROBE.with(|p| p.take()) {
        None => {
            PROBE.with(|p| p.set(Some(c)));
            format!("#{c:06X}  ·  {}", crate::i18n::tr("now what is behind it"))
        }
        Some(a) => {
            let r = contrast(a, c);
            // the two lines of WCAG 2: any text, and large text only
            let say = if r >= 4.5 { "easy to read" } else if r >= 3.0 { "only for large text" } else { "hard to read" };
            format!("#{a:06X} / #{c:06X}  ·  {r:.1}  ·  {}", crate::i18n::tr(say))
        }
    };
    ui.global::<StudioG>().set_probed(t.into());
}

/// The colours of a picture go first among the kept ones
fn keep_colours(ui: &AppWindow, img: Option<RgbaImage>) {
    let v = img.map(|i| {
        let s = image::imageops::thumbnail(&i, 128, 128);
        crate::style::palette(s.as_raw(), 6)
    }).unwrap_or_default();
    let Some(first) = v.first().copied() else {
        toast(ui, "This picture can't be opened");
        return;
    };
    let mut all = v;
    for c in kept() {
        if !all.contains(&c) {
            all.push(c);
        }
    }
    all.truncate(10);
    remember("studio_colors", all.iter().map(|c| format!("{c:06x}")).collect::<Vec<_>>().join(","));
    push_kept(ui, &all);
    let g = ui.global::<StudioG>();
    let (h, s, l) = to_hsv(first);
    g.set_hue(h / 360.0);
    g.set_sat(s);
    g.set_val(l);
    set_color(ui, first);
    g.set_page("color".into());
}

/// The camera: the colours of the photo just taken
pub fn colours_of(_ui: &AppWindow, p: &Path) {
    let p = p.to_path_buf();
    crate::bg(move || {
        let img = load(&p);
        on_ui(move |ui| keep_colours(&ui, img));
    });
}

/// A picture sent from the computer lands on one board, six in a row. The
/// board open right now shows it at once; any other page is left alone
pub fn from_computer(ui: &AppWindow, p: &Path) {
    let pic = p.to_string_lossy().to_string();
    let file = boards_dir().join("From the computer.json");
    let place = |n: usize| (40.0 + (n % 6) as f32 * 176.0, 40.0 + (n / 6) as f32 * 156.0);
    let open = BOARD.with(|b| b.borrow().file == file);
    if open {
        let (x, y) = place(BOARD.with(|b| b.borrow().nodes.len()));
        BOARD.with(|b| {
            let mut b = b.borrow_mut();
            let id = b.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
            b.nodes.push(Node { id, x, y, text: String::new(), tint: 2, shape: 0, link: -1, pic });
        });
        push_board();
        save_board();
    } else {
        let mut b = read_board(&file).unwrap_or_default();
        let (x, y) = place(b.nodes.len());
        let id = b.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        b.nodes.push(Node { id, x, y, text: String::new(), tint: 2, shape: 0, link: -1, pic });
        let tmp = file.with_extension("part");
        let ok = std::fs::create_dir_all(boards_dir()).is_ok() && std::fs::write(&tmp, serde_json::to_string_pretty(&b).unwrap_or_default()).and_then(|_| std::fs::rename(&tmp, &file)).is_ok();
        if !ok {
            toast(ui, "Couldn't save the board");
            return;
        }
    }
    toast(ui, "On the board: From the computer");
}

// ---------- The cleaner ----------

struct Bin {
    key: &'static str,
    title: &'static str,
    note: &'static str,
    paths: Vec<PathBuf>,
}

const SHOT_DAYS: i64 = 30;

fn cache_home() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).unwrap_or_else(|| files::home().join(".cache"))
}

/// What can go. Caches: only these two folders, which the apps fill again.
/// Everything else goes through Files' own rules
fn bins(now: i64) -> Vec<Bin> {
    let home = files::home();
    let old = |dir: &str, days: i64, ext: &str| -> Vec<PathBuf> {
        files::list(&home.join(dir), false)
            .into_iter()
            .filter(|e| e.kind != Kind::Dir && now - e.modified > days * 86_400 && e.name.to_lowercase().ends_with(ext))
            .map(|e| e.path)
            .collect()
    };
    vec![
        Bin { key: "thumbs", title: "Small previews of pictures", note: "Made again when Files needs them", paths: vec![crate::media::cache_dir()] },
        Bin { key: "web", title: "Browser cache", note: "Pages load a little slower the first time. Sign-ins stay", paths: vec![cache_home().join("noxen-web")] },
        Bin { key: "shots", title: "Screenshots older than 30 days", note: "Deleted for good", paths: old("Pictures/Screenshots", SHOT_DAYS, ".png") },
        Bin { key: "apks", title: "App installers in Downloads", note: "The apps stay installed", paths: old("Downloads", 0, ".apk") },
    ]
}

fn is_cache(key: &str) -> bool {
    matches!(key, "thumbs" | "web")
}

fn real_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).map(|m| m.is_dir()).unwrap_or(false)
}

fn weigh(p: &Path) -> u64 {
    if real_dir(p) { files::dir_size(p) } else { std::fs::symlink_metadata(p).map(|m| m.len()).unwrap_or(0) }
}

/// Empties a cache folder, the folder itself stays. Never through a link
fn empty_dir(p: &Path) {
    if !real_dir(p) || !p.starts_with(cache_home()) {
        return;
    }
    for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
        let q = e.path();
        let _ = if real_dir(&q) { std::fs::remove_dir_all(&q) } else { std::fs::remove_file(&q) };
    }
}

fn clean_load() {
    if let Some(ui) = ui_handle() {
        ui.global::<StudioG>().set_busy(true);
    }
    let armed = ARMED.with(|a| a.borrow().clone());
    crate::bg(move || {
        let mut rows: Vec<(String, String, String, bool, bool)> = bins(chrono::Local::now().timestamp())
            .iter()
            .map(|b| {
                let size: u64 = b.paths.iter().map(|p| weigh(p)).sum();
                let n = if is_cache(b.key) { String::new() } else { format!("{} {}, ", b.paths.len(), crate::i18n::tr("files")) };
                (b.key.to_string(), crate::i18n::tr(b.title), format!("{n}{}. {}", files::human_size(size), crate::i18n::tr(b.note)), armed == b.key, size > 0)
            })
            .collect();
        // the other caches: seen, not touched (an app may be using them)
        let known = [cache_home().join("noxen"), cache_home().join("noxen-web")];
        let mut rest: Vec<(String, u64)> = std::fs::read_dir(cache_home())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| !known.contains(&e.path()))
            .map(|e| (e.file_name().to_string_lossy().to_string(), weigh(&e.path())))
            .filter(|(_, s)| *s > 1024 * 1024)
            .collect();
        rest.sort_by_key(|(_, s)| std::cmp::Reverse(*s));
        for (n, s) in rest.into_iter().take(6) {
            rows.push((String::new(), format!("{}: {n}", crate::i18n::tr("Cache")), files::human_size(s), false, false));
        }
        on_ui(move |ui| {
            let g = ui.global::<StudioG>();
            g.set_busy(false);
            g.set_clean(model(rows.into_iter().map(|(key, title, sub, armed, can)| StuClean { key: key.into(), title: title.into(), sub: sub.into(), armed, can }).collect()));
        });
    });
}

fn clean_run(ui: &AppWindow, key: &str) {
    if ui.global::<StudioG>().get_busy() {
        return;
    }
    if ARMED.with(|a| a.replace(key.to_string())) != key {
        clean_load();
        return;
    }
    ARMED.with(|a| a.borrow_mut().clear());
    let open = shared().and_then(|st| st.try_borrow().ok().map(|s| s.recents.iter().any(|r| r.id == "browser"))).unwrap_or(true);
    if key == "web" && open {
        toast(ui, "Close the browser first");
        clean_load();
        return;
    }
    ui.global::<StudioG>().set_busy(true);
    let key = key.to_string();
    crate::bg(move || {
        if let Some(b) = bins(chrono::Local::now().timestamp()).into_iter().find(|b| b.key == key) {
            for p in &b.paths {
                if is_cache(b.key) {
                    empty_dir(p);
                } else {
                    files::remove(p);
                }
            }
        }
        on_ui(|_| clean_load());
    });
}

// ---------- Wiring ----------

pub fn wire(ui: &AppWindow) {
    macro_rules! on {
        ($g:ident . $f:ident, |$ui:ident $(, $a:ident)*| $body:expr) => {
            $g.$f(move |$($a),*| {
                if let Some($ui) = ui_handle() {
                    $body;
                }
            });
        };
    }
    let g = ui.global::<StudioG>();
    g.set_inks(model(INKS.iter().map(|c| rgb(*c)).collect()));
    g.set_strokes(STROKES.with(|m| ModelRc::from(m.clone())));
    g.set_cells(CELLS.with(|m| ModelRc::from(m.clone())));
    g.set_nodes(NODES.with(|m| ModelRc::from(m.clone())));
    g.set_pics(PICS_M.with(|m| ModelRc::from(m.clone())));
    // pictures
    g.on_load_pics(load_pics);
    on!(g.on_pick, |ui, p| {
        if ui.global::<StudioG>().get_purpose() == 1 {
            add_node(&ui, 260.0, 220.0, false, p.to_string());
            ui.global::<StudioG>().set_page("board".into());
        } else {
            open_picture(&ui, Path::new(p.as_str()));
        }
    });
    on!(g.on_stroke, |ui, phase, x, y| stroke(&ui, phase, x, y));
    on!(g.on_undo, |ui| undo(&ui));
    on!(g.on_new_page, |ui, k| new_page(&ui, k));
    on!(g.on_effect, |ui, what| {
        let what = what.to_string();
        change(&ui, move |img| Some(effect(img, &what)));
    });
    on!(g.on_save, |ui, format, size| save(&ui, &format, size));
    on!(g.on_probe, |ui, x, y| probe(&ui, x, y));
    on!(g.on_pic_colours, |ui| {
        let img = EDIT.with(|e| e.borrow().base.as_ref().map(|b| (**b).clone()));
        keep_colours(&ui, img);
    });
    // boards
    on!(g.on_load_boards, |ui| load_boards(&ui));
    on!(g.on_open_board, |ui, f| match read_board(Path::new(f.as_str())) {
        Some(b) => open_board(&ui, b),
        None => toast(&ui, "This board can't be read"),
    });
    on!(g.on_new_board, |ui, n| new_board(&ui, &n));
    on!(g.on_remove_board, |ui, f| {
        let g = ui.global::<StudioG>();
        if g.get_board_armed() == f {
            g.set_board_armed("".into());
            files::remove(Path::new(f.as_str()));
            load_boards(&ui);
        } else {
            g.set_board_armed(f);
        }
    });
    on!(g.on_add_node, |ui, x, y, linked| add_node(&ui, x, y, linked, String::new()));
    g.on_move_node(move_node);
    on!(g.on_node_down, |ui, id| {
        let g = ui.global::<StudioG>();
        g.set_sel(id);
        g.set_sel_text(BOARD.with(|b| { let b = b.borrow(); b.at(id).map(|i| b.nodes[i].text.clone()).unwrap_or_default() }).into());
    });
    g.on_node_text(|t| with_sel(|n| n.text = t.to_string()));
    g.on_node_tint(|i| {
        with_sel(|n| n.tint = i.max(0) as usize);
        save_board();
    });
    g.on_node_shape(|| {
        with_sel(|n| n.shape = (n.shape + 1) % 3);
        save_board();
    });
    on!(g.on_node_remove, |ui| {
        let g = ui.global::<StudioG>();
        BOARD.with(|b| b.borrow_mut().remove(g.get_sel()));
        g.set_sel(-1);
        push_board();
        save_board();
    });
    g.on_save_board(save_board);
    g.set_board_ink(INK.with(|m| ModelRc::from(m.clone())));
    on!(g.on_ink_at, |ui, phase, x, y| board_ink(&ui, phase, x, y));
    g.on_ink_undo(|| {
        BOARD.with(|b| b.borrow_mut().ink.pop());
        push_ink();
        save_board();
    });
    // colours
    on!(g.on_color_set, |ui, h, s, v| {
        set_color(&ui, hsv(h, s, v));
        push_kept(&ui, &kept());
    });
    on!(g.on_color_keep, |ui| {
        let c = COLOR.with(|c| c.get());
        let mut v = kept();
        v.retain(|x| *x != c);
        v.insert(0, c);
        v.truncate(10);
        remember("studio_colors", v.iter().map(|c| format!("{c:06x}")).collect::<Vec<_>>().join(","));
        push_kept(&ui, &v);
    });
    on!(g.on_color_take, |ui, i| {
        if let Some(c) = kept().get(i as usize) {
            let g = ui.global::<StudioG>();
            let (h, s, v) = to_hsv(*c);
            g.set_hue(h / 360.0);
            g.set_sat(s);
            g.set_val(v);
            set_color(&ui, *c);
        }
    });
    on!(g.on_color_copy, |ui| {
        let t = ui.global::<StudioG>().get_hex();
        crate::command::copy(&ui, &t);
    });
    // the touch test
    on!(g.on_cells_start, |ui, n| {
        CELLS.with(|m| m.set_vec(vec![false; n.clamp(0, 4000) as usize]));
        ui.global::<StudioG>().set_touched(0);
    });
    on!(g.on_cell_hit, |ui, i| {
        CELLS.with(|m| {
            if m.row_data(i as usize) == Some(false) {
                m.set_row_data(i as usize, true);
                let g = ui.global::<StudioG>();
                g.set_touched(g.get_touched() + 1);
            }
        });
    });
    // the cleaner
    g.on_clean_load(|| {
        ARMED.with(|a| a.borrow_mut().clear());
        clean_load();
    });
    on!(g.on_clean_run, |ui, key| clean_run(&ui, &key));
}

/// Studio was closed: the pictures leave the memory
pub fn closed(ui: &AppWindow) {
    drop_sheet();
    EDIT.with(|e| {
        let mut e = e.borrow_mut();
        let gen = e.gen.wrapping_add(1);
        *e = Edit { gen, ..Edit::default() };
    });
    STROKES.with(|m| m.set_vec(Vec::new()));
    PICS_M.with(|m| m.set_vec(Vec::new()));
    let g = ui.global::<StudioG>();
    g.set_pic(Default::default());
    g.set_busy(false);
    g.set_page("".into());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_written_page_takes_its_place() {
        assert_eq!(merge(1, 1, "a", "b"), ["b", "1"]);
        assert_eq!(merge(1, 3, "a", "b"), ["b", "1", "a", "2-3"]);
        assert_eq!(merge(2, 3, "a", "b"), ["a", "1-1", "b", "1", "a", "3-3"]);
        assert_eq!(merge(3, 3, "a", "b"), ["a", "1-2", "b", "1"]);
    }

    fn white(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, 255]))
    }

    #[test]
    fn pen_and_marker() {
        let line = |tool, pts: Vec<(f32, f32)>| Stroke { tool, pts, ink: 0x000000, w: 0.1 };
        let img = flatten(&white(100, 100), &[line(Tool::Pen, vec![(0.1, 0.5), (0.9, 0.5)])]);
        assert_eq!(img.get_pixel(50, 50).0, [0, 0, 0, 255]);
        assert_eq!(img.get_pixel(50, 10).0, [255, 255, 255, 255]);
        // crossing itself: not darker than one pass
        let img = flatten(&white(100, 100), &[line(Tool::Marker, vec![(0.1, 0.5), (0.9, 0.5), (0.1, 0.5)])]);
        assert_eq!(img.get_pixel(50, 50).0[0], 153);
    }

    #[test]
    fn shapes_drawn_by_hand() {
        // a hand that shakes a little, on a picture twice as high as wide
        let shake = |i: usize| ((i * 7919) % 13) as f32 / 13.0 * 0.008 - 0.004;
        let side = |c: &[(f32, f32)]| -> Vec<(f32, f32)> {
            c.windows(2).flat_map(|w| (0..25).map(move |i| { let t = i as f32 / 25.0; (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t) })).enumerate().map(|(i, p)| (p.0 + shake(i), p.1 + shake(i + 5) / 2.0)).collect()
        };
        assert_eq!(meant(&side(&[(0.1, 0.1), (0.8, 0.102)]), 2.0).map(|v| (v.len(), v[0].1 == v[1].1)), Some((2, true)));
        assert_eq!(meant(&side(&[(0.2, 0.1), (0.8, 0.1), (0.8, 0.3), (0.2, 0.3), (0.2, 0.1)]), 2.0).map(|v| v.len()), Some(5), "a rectangle");
        assert_eq!(meant(&side(&[(0.5, 0.1), (0.8, 0.4), (0.2, 0.4), (0.5, 0.1)]), 2.0).map(|v| v.len()), Some(4), "a triangle");
        let round: Vec<_> = (0..60).map(|i| { let a = i as f32 / 60.0 * std::f32::consts::TAU; (0.5 + 0.2 * a.cos() + shake(i), 0.25 + 0.1 * a.sin()) }).collect();
        assert_eq!(meant(&round, 2.0).map(|v| v.len()), Some(65), "a circle");
        let word: Vec<_> = (0..80).map(|i| (0.1 + i as f32 * 0.008, 0.2 + 0.03 * (i as f32 * 0.7).sin())).collect();
        assert_eq!(meant(&word, 2.0), None, "writing stays writing");
        assert_eq!(meant(&[(0.1, 0.1)], 2.0), None);
    }

    #[test]
    fn off_the_edge_is_fine() {
        let s = Stroke { tool: Tool::Pen, pts: vec![(0.0, 0.0), (1.0, 1.0)], ink: 0, w: 0.5 };
        flatten(&white(20, 10), &[s]);
        let s = Stroke { tool: Tool::Hide, pts: vec![(0.5, 0.5), (1.0, 1.0)], ink: 0, w: 0.5 };
        let img = flatten(&white(20, 10), &[s]);
        assert_eq!(img.get_pixel(19, 9).0, [128, 128, 128, 255]);
        assert_eq!(img.get_pixel(1, 1).0, [255, 255, 255, 255]);
    }

    #[test]
    fn a_colour_and_a_palette() {
        let mut i = white(90, 90);
        for (x, _, p) in i.enumerate_pixels_mut() {
            *p = if x < 60 { Rgba([200, 30, 30, 255]) } else { Rgba([20, 40, 160, 255]) };
        }
        assert_eq!(colour_at(&i, 0.1, 0.5), 0xc81e1e);
        assert_eq!(colour_at(&i, 1.0, 1.0), 0x1428a0);
        let v = crate::style::palette(i.as_raw(), 6);
        assert_eq!(v.len(), 2, "{v:06x?}");
        assert!(v[0] >> 16 > 180 && v[1] & 255 > 140, "{v:06x?}");
    }

    #[test]
    fn crops() {
        let c = crop(&white(200, 100), &[(0.75, 1.0), (0.25, 0.0)]).unwrap();
        assert_eq!((c.width(), c.height()), (100, 100));
        assert!(crop(&white(200, 100), &[(0.5, 0.5)]).is_none());
    }

    #[test]
    fn a_page_in_the_shade() {
        // darker to the right, with a line of ink
        let img = RgbaImage::from_fn(240, 120, |x, y| {
            let p = 220 - (x / 2) as u8;
            let v = if (55..58).contains(&y) { p / 4 } else { p };
            Rgba([v, v, v, 255])
        });
        let out = paper(&img);
        assert!(out.get_pixel(10, 10).0[0] > 230);
        assert!(out.get_pixel(230, 10).0[0] > 230);
        assert!(out.get_pixel(120, 56).0[0] < 40);
    }

    #[test]
    fn formats() {
        let img = white(32, 20);
        for (f, ext) in [("PNG", "png"), ("JPEG", "jpg"), ("WebP", "webp")] {
            let (b, e) = encode(&img, f).unwrap();
            assert_eq!(e, ext);
            assert_eq!(image::load_from_memory(&b).unwrap().width(), 32);
        }
        let (b, _) = encode(&img, "PDF").unwrap();
        assert!(b.starts_with(b"%PDF-1.4") && b.ends_with(b"%%EOF\n"));
        // the table of contents points at each object
        let t = String::from_utf8_lossy(&b).to_string();
        let start: usize = t.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
        assert!(b[start..].starts_with(b"xref"));
    }

    #[test]
    fn colours() {
        assert_eq!(hsv(0.0, 1.0, 1.0), 0xff0000);
        assert_eq!(hsv(120.0, 1.0, 1.0), 0x00ff00);
        assert_eq!(hsv(200.0, 0.0, 1.0), 0xffffff);
        for c in [0x4f9bff, 0xffb340, 0x101014, 0xff453a] {
            let (h, s, v) = to_hsv(c);
            assert_eq!(hsv(h, s, v), c);
        }
        assert!((contrast(0, 0xffffff) - 21.0).abs() < 0.01);
    }

    #[test]
    fn the_pen_and_the_rubber() {
        let l = Line { tint: 1, w: 4.0, pts: vec![(10.0, 10.0), (110.0, 10.0)] };
        let r = l.row();
        assert_eq!((r.x, r.y, r.w, r.h), (7.0, 7.0, 106.0, 6.0));
        assert_eq!(r.path.as_str(), "M 3.0 3.0 L 103.0 3.0 ");
        // between two far points too, not only at them
        assert!(l.near(60.0, 20.0, 12.0) && !l.near(60.0, 40.0, 12.0) && !l.near(140.0, 10.0, 12.0));
        assert!(Line { tint: 0, w: 4.0, pts: vec![(5.0, 5.0)] }.near(8.0, 5.0, 12.0));
        // a board from before the pen opens
        assert!(serde_json::from_str::<Board>("{\"name\":\"a\",\"nodes\":[]}").unwrap().ink.is_empty());
    }

    #[test]
    fn a_board_loses_a_node() {
        let n = |id, link| Node { id, link, ..Default::default() };
        let mut b = Board { nodes: vec![n(1, -1), n(2, 1), n(3, 2)], ..Default::default() };
        b.remove(2);
        assert_eq!(b.nodes.len(), 2);
        assert_eq!(b.nodes[1].link, -1);
        let t = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<Board>(&t).unwrap().nodes.len(), 2);
    }
}
