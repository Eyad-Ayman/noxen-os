//! What the camera app does to pictures, apart from the camera itself: the
//! look (light and filters, the same on the preview and in the photo), the
//! crop of the zoom, many frames laid over each other for the night, the
//! sharpest of a few, scanned pages in one PDF.

/// Light in stops and a filter, ready to use on pixels
#[derive(Clone)]
pub struct Look {
    plain: bool,
    lut: [[u8; 256]; 3],
    /// colour kept, 256 = as it is
    sat: i32,
}

pub const FILTERS: [&str; 8] = ["Original", "Vivid", "Warm", "Cool", "Film", "Fade", "Mono", "Noir"];

impl Look {
    pub fn new(ev: f32, filter: i32) -> Look {
        let ev = ev.clamp(-2.0, 2.0);
        // contrast, black point, colour, red and blue
        let (con, lift, sat, red, blue) = match filter {
            1 => (0.25, 0.0, 1.35, 1.0, 1.0),
            2 => (0.05, 0.0, 1.05, 1.08, 0.88),
            3 => (0.05, 0.0, 0.98, 0.92, 1.09),
            4 => (0.3, 0.04, 0.85, 1.05, 0.93),
            5 => (-0.15, 0.09, 0.75, 1.02, 0.98),
            6 => (0.1, 0.0, 0.0, 1.0, 1.0),
            7 => (0.65, 0.0, 0.0, 1.0, 1.0),
            _ => (0.0, 0.0, 1.0, 1.0, 1.0),
        };
        let mut lut = [[0u8; 256]; 3];
        for (c, mul) in [red, 1.0f32, blue].into_iter().enumerate() {
            for (i, o) in lut[c].iter_mut().enumerate() {
                let x = (i as f32 / 255.0 * mul).min(1.0);
                // brighter without burning what is bright already
                let x = if ev >= 0.0 { 1.0 - (1.0 - x).powf(ev.exp2()) } else { x * (ev * 0.8).exp2() };
                let s = x * x * (3.0 - 2.0 * x);
                let x = lift + (1.0 - lift) * (x + (s - x) * con);
                *o = (x.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
        Look { plain: ev.abs() < 0.02 && !(1..=7).contains(&filter), lut, sat: (sat * 256.0) as i32 }
    }

    /// On pixels of `N` bytes, red first
    pub fn apply<const N: usize>(&self, px: &mut [u8]) {
        if self.plain {
            return;
        }
        for p in px.chunks_exact_mut(N) {
            let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
            let y = (77 * r + 150 * g + 29 * b) >> 8;
            let c = |v: i32| (y + (((v - y) * self.sat) >> 8)).clamp(0, 255) as usize;
            p[0] = self.lut[0][c(r)];
            p[1] = self.lut[1][c(g)];
            p[2] = self.lut[2][c(b)];
        }
    }
}

/// The part of an upright photo the screen showed: `ratio` long side to short
/// side, `zoom` times closer, around (cx, cy) of the picture, 0..1.
/// x, y, width, height
pub fn crop_rect(w: u32, h: u32, ratio: f32, zoom: f32, cx: f32, cy: f32) -> (u32, u32, u32, u32) {
    let (w, h) = (w.max(2), h.max(2));
    let (fw, fh) = (w as f32, h as f32);
    let (cw, ch) = if w >= h { (fw.min(fh * ratio), fh.min(fw / ratio)) } else { (fw.min(fh / ratio), fh.min(fw * ratio)) };
    let z = zoom.max(1.0);
    let (cw, ch) = (((cw / z) as u32).clamp(2, w) & !1, ((ch / z) as u32).clamp(2, h) & !1);
    let at = |c: f32, full: u32, part: u32| ((c * full as f32 - part as f32 / 2.0).max(0.0) as u32).min(full - part);
    (at(cx, w, cw), at(cy, h, ch), cw, ch)
}

/// How sharp the middle of a frame is
/// How grainy a frame is: the middle one of the differences between green
/// neighbours, in quarters of a step. Edges are few, grain is everywhere
pub fn grain(w: u32, h: u32, rgba: &[u8]) -> u32 {
    let (w, h) = (w as usize, h as usize);
    let mut hist = [0u32; 1024];
    let mut n = 0u32;
    for y in (h / 8..7 * h / 8).step_by(16) {
        let Some(row) = rgba.get(y * w * 4..(y + 1) * w * 4) else { break };
        for x in (w / 8..(7 * w / 8).saturating_sub(4)).step_by(8) {
            // what a slope leaves out: the one between against both sides
            let g = |i: usize| row[(x + i) * 4 + 1] as i32;
            hist[((g(0) + g(4) - 2 * g(2)).unsigned_abs() * 2).min(1023) as usize] += 1;
            n += 1;
        }
    }
    let mut left = n / 2;
    for (i, c) in hist.iter().enumerate() {
        if *c > left {
            return i as u32;
        }
        left -= c;
    }
    0
}

/// Frames to lay over each other for that much grain
pub fn frames_for(grain: u32) -> u32 {
    match grain {
        0..=4 => 2,
        5..=9 => 4,
        _ => 6,
    }
}

/// Coloured speckles out of a finished photo: each pixel's colour goes to
/// its neighbourhood's, by a small step at most, so that edges stay; its
/// brightness, where the detail is, stays as it was
pub fn calm_colour(w: u32, h: u32, rgb: &mut [u8]) {
    const B: usize = 8;
    const STEP: i32 = 14;
    let (w, h) = (w as usize, h as usize);
    let (bw, bh) = (w / B, h / B);
    if bw < 3 || bh < 3 || rgb.len() < w * h * 3 {
        return;
    }
    // red and blue against green, a block at a time
    let mut m = vec![[0i32; 2]; bw * bh];
    for (y, row) in rgb.chunks_exact(w * 3).take(bh * B).enumerate() {
        for (x, p) in row.chunks_exact(3).take(bw * B).enumerate() {
            let k = &mut m[y / B * bw + x / B];
            k[0] += p[0] as i32 - p[1] as i32;
            k[1] += p[2] as i32 - p[1] as i32;
        }
    }
    for k in m.iter_mut() {
        k[0] /= (B * B) as i32;
        k[1] /= (B * B) as i32;
    }
    for (y, row) in rgb.chunks_exact_mut(w * 3).enumerate() {
        // between the middles of four blocks
        let fy = (y as i32 * 2 + 1 - B as i32).clamp(0, ((bh - 1) * B * 2) as i32 - 1) as usize;
        let (by, ty) = (fy / (2 * B), (fy % (2 * B)) as i32);
        for (x, p) in row.chunks_exact_mut(3).enumerate() {
            let fx = (x as i32 * 2 + 1 - B as i32).clamp(0, ((bw - 1) * B * 2) as i32 - 1) as usize;
            let (bx, tx) = (fx / (2 * B), (fx % (2 * B)) as i32);
            let at = by * bw + bx;
            let q = 2 * B as i32;
            let g = p[1] as i32;
            for (c, i) in [(0, 0), (1, 2)] {
                let top = m[at][c] * (q - tx) + m[at + 1][c] * tx;
                let low = m[at + bw][c] * (q - tx) + m[at + bw + 1][c] * tx;
                let want = (top * (q - ty) + low * ty) / (q * q);
                let have = p[i] as i32 - g;
                p[i] = (p[i] as i32 + (want - have).clamp(-STEP, STEP)).clamp(0, 255) as u8;
            }
        }
    }
}

/// The preview without its boiling grain: what barely changed since the
/// frame before moves slowly, what really moved moves at once
#[derive(Default)]
pub struct Calm {
    was: Vec<u8>,
}
impl Calm {
    pub fn apply(&mut self, px: &mut [u8]) {
        if self.was.len() != px.len() {
            self.was = px.to_vec();
            return;
        }
        for (p, w) in px.iter_mut().zip(self.was.iter_mut()) {
            let d = *p as i16 - *w as i16;
            // a quarter of the way for grain, all of it from 24 steps on
            let part = (4 + d.abs() / 2).min(16);
            // rounded away from zero: a slow change arrives, too
            let v = (*w as i16 + (d * part + 15 * d.signum()) / 16) as u8;
            *p = v;
            *w = v;
        }
    }
}

pub fn sharpness(w: u32, h: u32, rgba: &[u8]) -> u64 {
    let (w, h) = (w as usize, h as usize);
    let mut s = 0u64;
    for y in (h / 4..3 * h / 4).step_by(8) {
        let Some(row) = rgba.get(y * w * 4..(y + 1) * w * 4) else { break };
        for x in (w / 4..(3 * w / 4).saturating_sub(2)).step_by(2) {
            s += (row[x * 4 + 1] as i32 - row[x * 4 + 9] as i32).unsigned_abs() as u64;
        }
    }
    s
}

/// Frames one after the other laid over the first, moved to fit it: the light
/// adds up, the grain does not, and hands that shake a little do not matter
pub struct Merge {
    w: usize,
    h: usize,
    sum: Vec<u16>,
    n: u32,
    /// how many were laid over each pixel is the same for all: a frame gives
    /// its edge pixel where it does not reach
    small: Vec<u8>,
    first: Vec<u8>,
}

const K: usize = 8;
/// Further apart than grain is: something moved there
const MOVED: i32 = 40;

impl Merge {
    pub fn new(w: u32, h: u32) -> Merge {
        Merge { w: w as usize, h: h as usize, sum: Vec::new(), n: 0, small: Vec::new(), first: Vec::new() }
    }
    pub fn count(&self) -> u32 {
        self.n
    }

    fn green_small(&self, f: &[u8]) -> Vec<u8> {
        let (sw, sh) = (self.w / K, self.h / K);
        let mut o = Vec::with_capacity(sw * sh);
        for y in 0..sh {
            for x in 0..sw {
                let mut s = 0u32;
                for (dy, dx) in [(1, 1), (1, 5), (5, 1), (5, 5), (3, 3), (3, 7), (7, 3), (7, 7)] {
                    s += f[((y * K + dy) * self.w + x * K + dx) * 4 + 1] as u32;
                }
                o.push((s / 8) as u8);
            }
        }
        o
    }

    /// The move of `b` that fits `a` best around `mid`: middle part, steps apart
    /// `near`: of moves that fit alike the smaller one (tiles, blinds and
    /// books look the same one step further, and a dark frame has little to go by)
    fn fit(w: usize, h: usize, a: &[u8], b: &[u8], mid: (i32, i32), reach: i32, step: usize, near: bool) -> ((i32, i32), u64) {
        let mut best = (mid, u64::MAX);
        let m = (mid.0.abs().max(mid.1.abs()) + reach) as usize + 1;
        for dy in mid.1 - reach..=mid.1 + reach {
            for dx in mid.0 - reach..=mid.0 + reach {
                let mut s = 0u64;
                for y in (m.max(h / 8)..(h - h / 8).min(h.saturating_sub(m))).step_by(step) {
                    let ra = y * w;
                    let rb = (y as i32 + dy) as usize * w;
                    for x in (m.max(w / 8)..(w - w / 8).min(w.saturating_sub(m))).step_by(step) {
                        s += a[ra + x].abs_diff(b[(rb as i32 + x as i32 + dx) as usize]) as u64;
                    }
                }
                if near {
                    s += s * (dx.abs() + dy.abs()) as u64 / 60;
                }
                if s < best.1 || (s == best.1 && dx.abs() + dy.abs() < best.0 .0.abs() + best.0 .1.abs()) {
                    best = ((dx, dy), s);
                }
            }
        }
        best
    }

    /// false when the frame does not fit (another size, moved too far)
    pub fn add(&mut self, w: u32, h: u32, f: &[u8]) -> bool {
        if (w as usize, h as usize) != (self.w, self.h) || f.len() < self.w * self.h * 4 || self.w < 64 || self.h < 64 || self.n >= 200 {
            return false;
        }
        let small = self.green_small(f);
        // the middle in full size, for the last few pixels
        let (pw, ph) = ((self.w / 3).min(640), (self.h / 3).min(480));
        let (px, py) = ((self.w - pw) / 2, (self.h - ph) / 2);
        let patch: Vec<u8> = (0..ph).flat_map(|y| (0..pw).map(move |x| (y, x))).map(|(y, x)| f[((py + y) * self.w + px + x) * 4 + 1]).collect();
        let (mut dx, mut dy) = (0i32, 0i32);
        if self.n == 0 {
            self.sum = vec![0; self.w * self.h * 3];
            self.small = small;
            self.first = patch;
        } else {
            let (sw, sh) = (self.w / K, self.h / K);
            let (c, _) = Self::fit(sw, sh, &self.small, &small, (0, 0), 7, 2, true);
            if c.0.abs() == 7 || c.1.abs() == 7 {
                return false;
            }
            let (d, _) = Self::fit(pw, ph, &self.first, &patch, (c.0 * K as i32, c.1 * K as i32), 5, 5, false);
            (dx, dy) = d;
        }
        let part = 65536 / self.n.max(1);
        for y in 0..self.h {
            let sy = (y as i32 + dy).clamp(0, self.h as i32 - 1) as usize;
            let row = &f[sy * self.w * 4..(sy + 1) * self.w * 4];
            let out = &mut self.sum[y * self.w * 3..(y + 1) * self.w * 3];
            for (x, o) in out.chunks_exact_mut(3).enumerate() {
                let sx = (x as i32 + dx).clamp(0, self.w as i32 - 1) as usize * 4;
                for c in 0..3 {
                    // something moved here (far from what the frames before
                    // agree on): their value again, no ghost of it
                    let (v, sofar) = (row[sx + c] as i32, (o[c] as u32 * part >> 16) as i32);
                    o[c] += if self.n > 0 && (v - sofar).abs() > MOVED { sofar as u16 } else { v as u16 };
                }
            }
        }
        self.n += 1;
        true
    }

    /// The frames' mean, no brighter: a photo by day with less grain
    pub fn mean(self) -> Vec<u8> {
        let part = 65536 / self.n.max(1);
        let mut out = vec![255u8; self.w * self.h * 4];
        for (o, p) in out.chunks_exact_mut(4).zip(self.sum.chunks_exact(3)) {
            for c in 0..3 {
                o[c] = ((p[c] as u32 * part + 32768) >> 16).min(255) as u8;
            }
        }
        out
    }

    /// The night picture as RGBA: brighter by what the frames allow
    pub fn finish(self) -> Vec<u8> {
        let n = self.n.max(1) as f32;
        // where the brightest part of the picture is
        let mut hist = [0u32; 256];
        let mut seen = 0u32;
        for p in self.sum.chunks_exact(3).step_by(37) {
            hist[((p[0].max(p[1]).max(p[2])) as f32 / n) as usize & 255] += 1;
            seen += 1;
        }
        let (mut left, mut top) = (seen / 50, 255usize);
        while top > 1 && hist[top] <= left {
            left -= hist[top];
            top -= 1;
        }
        // grain goes down with the root of the frames: that much more light
        // looks no worse than one frame did
        let gain = (225.0 / top as f32).clamp(1.0, (n.sqrt() * 1.5).max(1.0));
        let max = 255 * self.n.max(1) as usize;
        let lut: Vec<u8> = (0..=max)
            .map(|v| {
                let x = v as f32 / n / 255.0;
                let y = (x * gain).min(1.0);
                // the shadows a little more than the rest
                (y.powf(0.88) * 255.0).round() as u8
            })
            .collect();
        let mut out = Vec::with_capacity(self.w * self.h * 4);
        for p in self.sum.chunks_exact(3) {
            out.extend_from_slice(&[lut[p[0] as usize], lut[p[1] as usize], lut[p[2] as usize], 255]);
        }
        out
    }
}

/// Pages (JPEG files as they are, with their size) in one PDF, A4 wide
pub fn pdf(pages: &[(Vec<u8>, u32, u32)]) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut at = Vec::new();
    let mut obj = |out: &mut Vec<u8>, head: String, data: Option<&[u8]>| {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n{head}\n", at.len()).into_bytes());
        if let Some(d) = data {
            out.extend_from_slice(b"stream\n");
            out.extend_from_slice(d);
            out.extend_from_slice(b"\nendstream\n");
        }
        out.extend_from_slice(b"endobj\n");
    };
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 3 + i * 3)).collect();
    obj(&mut out, "<< /Type /Catalog /Pages 2 0 R >>".into(), None);
    obj(&mut out, format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()), None);
    for (i, (jpg, w, h)) in pages.iter().enumerate() {
        let (w, h) = ((*w).max(1), (*h).max(1));
        let pw = if w > h { 842.0 } else { 595.0f32 };
        let ph = pw * h as f32 / w as f32;
        let id = 3 + i * 3;
        obj(&mut out, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Resources << /XObject << /I {} 0 R >> >> /Contents {} 0 R >>", id + 1, id + 2), None);
        obj(&mut out, format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>", jpg.len()), Some(jpg));
        let draw = format!("q {pw:.2} 0 0 {ph:.2} 0 0 cm /I Do Q");
        obj(&mut out, format!("<< /Length {} >>", draw.len()), Some(draw.as_bytes()));
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).into_bytes());
    for a in &at {
        out.extend(format!("{a:010} 00000 n \n").into_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", at.len() + 1).into_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// grain of about `a` steps over a picture with an edge
    fn grainy(w: u32, h: u32, a: i32, seed: u32) -> Vec<u8> {
        let mut r = seed;
        (0..w * h).flat_map(|i| {
            let base = if i % w < w / 2 { 70 } else { 160 };
            let mut c = || { r = r.wrapping_mul(1664525).wrapping_add(1013904223); (base + (r >> 16) as i32 % (2 * a + 1) - a) as u8 };
            [c(), c(), c(), 255]
        }).collect()
    }
    fn off(px: &[u8], w: u32) -> f64 {
        px.chunks_exact(4).enumerate().map(|(i, p)| (p[1] as f64 - if (i as u32) % w < w / 2 { 70.0 } else { 160.0 }).powi(2)).sum::<f64>() / (px.len() / 4) as f64
    }

    #[test]
    fn frames_together_have_less_grain_and_no_ghost() {
        let (w, h) = (320, 240);
        let one = grainy(w, h, 15, 1);
        assert!(grain(w, h, &one) > 9 && grain(w, h, &grainy(w, h, 0, 1)) == 0);
        let mut m = Merge::new(w, h);
        for s in 1..=6 {
            let mut f = grainy(w, h, 15, s);
            // something bright passes through one of them
            if s == 4 {
                for y in 20..40 { for x in 20..40 { let i = ((y * w + x) * 4) as usize; f[i..i + 3].fill(250); } }
            }
            assert!(m.add(w, h, &f));
        }
        let out = m.mean();
        assert!(off(&out, w) < off(&one, w) / 4.0, "{} {}", off(&out, w), off(&one, w));
        let i = ((30 * w + 30) * 4) as usize;
        assert!((out[i + 1] as i32 - 70).abs() < 14, "{}", out[i + 1]);
    }

    #[test]
    fn the_preview_calms_down_and_still_follows() {
        let (w, h) = (64, 48);
        let mut c = Calm::default();
        let mut px = Vec::new();
        for s in 1..12 { px = grainy(w, h, 8, s); c.apply(&mut px); }
        assert!(off(&px, w) < off(&grainy(w, h, 8, 3), w) / 2.0);
        // a cut to white is there at once, a small step arrives in the end
        let mut white = vec![255u8; px.len()];
        c.apply(&mut white);
        assert!(white[1] >= 250);
        let mut p = vec![0; px.len()];
        for _ in 0..40 { p = vec![245u8; px.len()]; c.apply(&mut p); }
        assert_eq!(p[1], 245);
    }

    #[test]
    fn speckles_go_and_edges_stay() {
        let (w, h) = (64u32, 64u32);
        let mut r = 5u32;
        let mut px: Vec<u8> = (0..w * h).flat_map(|i| {
            r = r.wrapping_mul(1664525).wrapping_add(7);
            let n = (r >> 20) as i32 % 21 - 10;
            if i % w < w / 2 { [(120 + n) as u8, 120, (120 - n) as u8] } else { [230, 40, 40] }
        }).collect();
        calm_colour(w, h, &mut px);
        let at = |x: u32, y: u32| { let i = ((y * w + x) * 3) as usize; [px[i] as i32, px[i + 1] as i32, px[i + 2] as i32] };
        assert!((4..60).all(|y| (at(10, y)[0] - 120).abs() <= 4), "speckles");
        assert!(at(33, 30)[0] > 210 && at(50, 30) == [230, 40, 40], "{:?}", at(33, 30));
    }

    #[test]
    fn a_look_changes_what_it_says() {
        let px = [200u8, 100, 50, 255];
        let on = |ev, f| {
            let mut p = px;
            Look::new(ev, f).apply::<4>(&mut p);
            p
        };
        assert_eq!(on(0.0, 0), px);
        let m = on(0.0, 6);
        assert!(m[0] == m[1] && m[1] == m[2] && m[3] == 255);
        assert!(on(1.0, 0)[1] > 140 && on(-1.0, 0)[1] < 70);
        assert!(on(0.0, 2)[2] < 50 && on(0.0, 3)[2] > 50);
        for f in 0..FILTERS.len() as i32 {
            let mut w = [0u8, 0, 0, 255, 255, 255, 255, 255];
            Look::new(0.0, f).apply::<4>(&mut w);
            assert!(w[0] < 40 && w[5] > 215, "{f} {w:?}");
        }
    }

    #[test]
    fn a_crop_stays_in_the_picture() {
        assert_eq!(crop_rect(400, 300, 4.0 / 3.0, 1.0, 0.5, 0.5), (0, 0, 400, 300));
        assert_eq!(crop_rect(300, 400, 4.0 / 3.0, 2.0, 0.5, 0.5), (75, 100, 150, 200));
        let (x, y, w, h) = crop_rect(3272, 2458, 16.0 / 9.0, 4.0, 1.0, 1.0);
        assert!(x + w <= 3272 && y + h <= 2458 && (w as f32 / h as f32 - 16.0 / 9.0).abs() < 0.02);
    }

    /// a made-up scene, moved and full of grain
    fn frame(w: usize, h: usize, dx: i32, dy: i32, seed: u32) -> Vec<u8> {
        let mut r = seed.wrapping_mul(2654435761) | 1;
        let mut o = Vec::with_capacity(w * h * 4);
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                r ^= r << 13;
                r ^= r >> 17;
                r ^= r << 5;
                let (sx, sy) = (x - dx, y - dy);
                // patches in no simple order: tiles that repeat fit in many places
                let (cx, cy) = (sx.div_euclid(97), sy.div_euclid(71));
                let on = (cx * 7 + cy * 13 + cx * cy * 5).rem_euclid(3) == 0;
                let v = if on { 44 } else { 16 } + (r % 21) as i32 - 10;
                o.extend_from_slice(&[v as u8, v as u8, v as u8, 255]);
            }
        }
        o
    }

    #[test]
    fn a_night_picture_is_brighter_and_cleaner() {
        let (w, h) = (640usize, 480usize);
        let mut m = Merge::new(w as u32, h as u32);
        for (i, d) in [(0, 0), (5, -3), (-11, 7), (18, 12), (2, 2), (-6, -9), (9, 1), (0, 14)].into_iter().enumerate() {
            assert!(m.add(w as u32, h as u32, &frame(w, h, d.0, d.1, i as u32 + 1)));
        }
        assert!(!m.add(10, 10, &[0; 400]));
        assert_eq!(m.count(), 8);
        let o = m.finish();
        // grain and light inside a bright and a dark patch
        let part = |px: &[u8], x0: usize, y0: usize| {
            let v: Vec<f32> = (0..200).map(|i| px[((y0 + i / 20) * w + x0 + i % 20) * 4 + 1] as f32).collect();
            let m = v.iter().sum::<f32>() / 200.0;
            (m, (v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / 200.0).sqrt())
        };
        let one = frame(w, h, 0, 0, 1);
        // the fourth patch across: bright in the fourth row, dark in the fifth
        let (bright, dark) = (part(&o, 330, 240), part(&o, 330, 310));
        let (b1, d1) = (part(&one, 330, 240), part(&one, 330, 310));
        assert!(bright.0 > 2.5 * b1.0, "{bright:?} {b1:?}");
        // the step between them stands out of the grain far more than before
        let snr = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0) / (a.1 + b.1);
        assert!(snr(bright, dark) > 2.0 * snr(b1, d1), "{:?} {:?} {:?} {:?}", bright, dark, b1, d1);
    }

    #[test]
    fn a_pdf_points_at_its_objects() {
        let p = pdf(&[(vec![1, 2, 3], 700, 1000), (vec![4; 10], 1000, 700)]);
        let s = String::from_utf8_lossy(&p);
        assert!(s.contains("/Count 2") && s.contains("/Kids [3 0 R 6 0 R]"));
        let tail = s.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse::<usize>().unwrap();
        assert!(p[tail..].starts_with(b"xref\n0 9"));
        for (i, l) in String::from_utf8_lossy(&p[tail..]).lines().skip(3).take(8).enumerate() {
            let at: usize = l[..10].parse().unwrap();
            assert!(p[at..].starts_with(format!("{} 0 obj", i + 1).as_bytes()));
        }
    }
}
