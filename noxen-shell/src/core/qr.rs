//! QR codes made on the tablet: text in bytes, medium correction (15%),
//! versions 1 to 10 (up to 213 bytes). For the Wi-Fi and for links to a
//! phone; nothing is asked from any site.

/// Per version, medium: correction bytes a block, blocks of the first and
/// second kind, data bytes of the first kind (the second has one more)
const BLOCKS: [(usize, usize, usize, usize); 10] = [
    (10, 1, 0, 16), (16, 1, 0, 28), (26, 1, 0, 44), (18, 2, 0, 32), (24, 2, 0, 43),
    (16, 4, 0, 27), (18, 4, 0, 31), (22, 2, 2, 38), (22, 3, 2, 36), (26, 4, 1, 43),
];
const ALIGN: [&[usize]; 10] = [&[], &[6, 18], &[6, 22], &[6, 26], &[6, 30], &[6, 34], &[6, 22, 38], &[6, 24, 42], &[6, 26, 46], &[6, 28, 50]];

fn mul(a: u8, b: u8) -> u8 {
    let (mut a, mut b, mut r) = (a as u16, b, 0u16);
    while b > 0 {
        if b & 1 == 1 {
            r ^= a;
        }
        a <<= 1;
        if a & 0x100 != 0 {
            a ^= 0x11D;
        }
        b >>= 1;
    }
    r as u8
}

/// Reed-Solomon: what is left of the data over the generator of `n` roots
fn correction(data: &[u8], n: usize) -> Vec<u8> {
    let mut g = vec![0u8; n];
    g[n - 1] = 1;
    let mut root = 1u8;
    for _ in 0..n {
        for j in 0..n {
            g[j] = mul(g[j], root);
            if j + 1 < n {
                g[j] ^= g[j + 1];
            }
        }
        root = mul(root, 2);
    }
    let mut r = vec![0u8; n];
    for b in data {
        let f = b ^ r[0];
        r.rotate_left(1);
        r[n - 1] = 0;
        for (x, y) in r.iter_mut().zip(&g) {
            *x ^= mul(*y, f);
        }
    }
    r
}

fn room(v: usize) -> usize {
    let (_, a, b, d) = BLOCKS[v - 1];
    a * d + b * (d + 1)
}

/// All bytes of the code, blocks woven together
fn codewords(text: &[u8], v: usize) -> Vec<u8> {
    let cap = room(v);
    let mut bits: Vec<bool> = Vec::new();
    let mut put = |x: usize, n: usize| bits.extend((0..n).rev().map(|i| x >> i & 1 == 1));
    put(4, 4);
    put(text.len(), if v < 10 { 8 } else { 16 });
    for b in text {
        put(*b as usize, 8);
    }
    let end = (4).min(cap * 8 - bits.len());
    bits.extend(std::iter::repeat(false).take(end));
    while bits.len() % 8 != 0 {
        bits.push(false);
    }
    let mut data: Vec<u8> = bits.chunks(8).map(|c| c.iter().fold(0, |a, b| a << 1 | *b as u8)).collect();
    for p in [0xEC, 0x11].into_iter().cycle().take(cap - data.len()) {
        data.push(p);
    }
    let (n, a, b, d) = BLOCKS[v - 1];
    let mut at = 0;
    let blocks: Vec<&[u8]> = (0..a + b)
        .map(|i| {
            let l = d + (i >= a) as usize;
            at += l;
            &data[at - l..at]
        })
        .collect();
    let fix: Vec<Vec<u8>> = blocks.iter().map(|b| correction(b, n)).collect();
    let mut out: Vec<u8> = (0..=d).flat_map(|i| blocks.iter().filter_map(move |b| b.get(i).copied())).collect();
    out.extend((0..n).flat_map(|i| fix.iter().map(move |f| f[i])));
    out
}

struct Grid {
    n: usize,
    dark: Vec<bool>,
    fixed: Vec<bool>,
}

impl Grid {
    fn set(&mut self, x: usize, y: usize, on: bool) {
        self.dark[y * self.n + x] = on;
        self.fixed[y * self.n + x] = true;
    }

    fn format(&mut self, mask: u32) {
        // medium is 00
        let mut r = mask;
        for _ in 0..10 {
            r = r << 1 ^ (r >> 9) * 0x537;
        }
        let bits = (mask << 10 | r) ^ 0x5412;
        let bit = |i: usize| bits >> i & 1 == 1;
        let n = self.n;
        for i in 0..6 {
            self.set(8, i, bit(i));
        }
        self.set(8, 7, bit(6));
        self.set(8, 8, bit(7));
        self.set(7, 8, bit(8));
        for i in 9..15 {
            self.set(14 - i, 8, bit(i));
        }
        for i in 0..8 {
            self.set(n - 1 - i, 8, bit(i));
        }
        for i in 8..15 {
            self.set(8, n - 15 + i, bit(i));
        }
        self.set(8, n - 8, true);
    }
}

fn frame(v: usize) -> Grid {
    let n = 17 + 4 * v;
    let mut g = Grid { n, dark: vec![false; n * n], fixed: vec![false; n * n] };
    for i in 0..n {
        g.set(6, i, i % 2 == 0);
        g.set(i, 6, i % 2 == 0);
    }
    for (cx, cy) in [(3i32, 3i32), (n as i32 - 4, 3), (3, n as i32 - 4)] {
        for dy in -4..=4i32 {
            for dx in -4..=4i32 {
                let (x, y, d) = (cx + dx, cy + dy, dx.abs().max(dy.abs()));
                if x >= 0 && y >= 0 && x < n as i32 && y < n as i32 {
                    g.set(x as usize, y as usize, d != 2 && d != 4);
                }
            }
        }
    }
    let a = ALIGN[v - 1];
    for (i, &cx) in a.iter().enumerate() {
        for (j, &cy) in a.iter().enumerate() {
            // the three corners hold the big squares
            if (i, j) == (0, 0) || (i, j) == (0, a.len() - 1) || (i, j) == (a.len() - 1, 0) {
                continue;
            }
            for dy in 0..5 {
                for dx in 0..5 {
                    let d = (dx as i32 - 2).abs().max((dy as i32 - 2).abs());
                    g.set(cx + dx - 2, cy + dy - 2, d != 1);
                }
            }
        }
    }
    g.format(0);
    if v >= 7 {
        let mut r = v as u32;
        for _ in 0..12 {
            r = r << 1 ^ (r >> 11) * 0x1F25;
        }
        let bits = (v as u32) << 12 | r;
        for i in 0..18 {
            let (a, b) = (n - 11 + i % 3, i / 3);
            g.set(a, b, bits >> i & 1 == 1);
            g.set(b, a, bits >> i & 1 == 1);
        }
    }
    g
}

/// The squares the data goes to, in order
fn path(g: &Grid) -> Vec<(usize, usize)> {
    let n = g.n as i32;
    let mut v = Vec::new();
    let mut right = n - 1;
    while right >= 1 {
        if right == 6 {
            right = 5;
        }
        for k in 0..n {
            for x in [right, right - 1] {
                let y = if (right + 1) & 2 == 0 { n - 1 - k } else { k };
                if !g.fixed[(y * n + x) as usize] {
                    v.push((x as usize, y as usize));
                }
            }
        }
        right -= 2;
    }
    v
}

fn masked(m: u32, x: usize, y: usize) -> bool {
    match m {
        0 => (x + y) % 2 == 0,
        1 => y % 2 == 0,
        2 => x % 3 == 0,
        3 => (x + y) % 3 == 0,
        4 => (x / 3 + y / 2) % 2 == 0,
        5 => x * y % 2 + x * y % 3 == 0,
        6 => (x * y % 2 + x * y % 3) % 2 == 0,
        _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
    }
}

/// How hard it is to read: long runs, blocks of one colour, false corners
fn penalty(g: &Grid) -> usize {
    let n = g.n;
    let at = |x: usize, y: usize| g.dark[y * n + x];
    let mut p = 0;
    for turn in [false, true] {
        for a in 0..n {
            let line: Vec<bool> = (0..n).map(|b| if turn { at(a, b) } else { at(b, a) }).collect();
            let mut i = 0;
            while i < n {
                let run = line[i..].iter().take_while(|c| **c == line[i]).count();
                if run >= 5 {
                    p += run - 2;
                }
                i += run;
            }
            const EYE: [bool; 11] = [true, false, true, true, true, false, true, false, false, false, false];
            p += 40 * line.windows(11).filter(|w| w.iter().eq(EYE.iter()) || w.iter().rev().eq(EYE.iter())).count();
        }
    }
    for y in 0..n - 1 {
        for x in 0..n - 1 {
            if at(x, y) == at(x + 1, y) && at(x, y) == at(x, y + 1) && at(x, y) == at(x + 1, y + 1) {
                p += 3;
            }
        }
    }
    let dark = g.dark.iter().filter(|d| **d).count();
    p + (dark * 20).abs_diff(n * n * 10) / (n * n) * 10
}

/// The side in squares and which are dark, row by row. None: too long
pub fn encode(text: &str) -> Option<(usize, Vec<bool>)> {
    let v = (1..=10).find(|v| text.len() + if *v < 10 { 2 } else { 3 } <= room(*v))?;
    let base = frame(v);
    let bytes = codewords(text.as_bytes(), v);
    let p = path(&base);
    (0..8)
        .map(|m| {
            let mut g = Grid { n: base.n, dark: base.dark.clone(), fixed: base.fixed.clone() };
            for (i, (x, y)) in p.iter().enumerate() {
                let bit = bytes.get(i / 8).is_some_and(|b| b >> (7 - i % 8) & 1 == 1);
                g.dark[y * g.n + x] = bit != masked(m, *x, *y);
            }
            g.format(m);
            (penalty(&g), g)
        })
        .min_by_key(|(p, _)| *p)
        .map(|(_, g)| (g.n, g.dark))
}

/// Black on white with the quiet border a camera needs, about 600 px wide
pub fn picture(text: &str) -> Option<slint::Image> {
    let (n, dark) = encode(text)?;
    let k = (600 / (n + 8)).max(2);
    let w = (n + 8) * k;
    let mut buf = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(w as u32, w as u32);
    for (i, px) in buf.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (i % w / k, i / w / k);
        let on = (4..n + 4).contains(&x) && (4..n + 4).contains(&y) && dark[(y - 4) * n + x - 4];
        *px = if on { slint::Rgb8Pixel::new(0, 0, 0) } else { slint::Rgb8Pixel::new(255, 255, 255) };
    }
    Some(slint::Image::from_rgb8(buf))
}

/// What a phone's camera understands as "join this Wi-Fi"
pub fn wifi(name: &str, password: &str) -> String {
    let esc = |t: &str| t.chars().flat_map(|c| if "\\;,:\"".contains(c) { vec!['\\', c] } else { vec![c] }).collect::<String>();
    if password.is_empty() { format!("WIFI:T:nopass;S:{};;", esc(name)) } else { format!("WIFI:T:WPA;S:{};P:{};;", esc(name), esc(password)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads a code back the way a camera does, from its squares only
    fn decode(n: usize, dark: &[bool]) -> String {
        let v = (n - 17) / 4;
        let at = |x: usize, y: usize| dark[y * n + x];
        let mut bits = 0u32;
        for i in (0..15).rev() {
            let b = match i { 0..=5 => at(8, i), 6 => at(8, 7), 7 => at(8, 8), 8 => at(7, 8), i => at(14 - i, 8) };
            bits = bits << 1 | b as u32;
        }
        bits ^= 0x5412;
        assert_eq!(bits >> 13, 0, "medium");
        let mask = bits >> 10 & 7;
        let base = frame(v);
        let all: Vec<bool> = path(&base).into_iter().map(|(x, y)| at(x, y) != masked(mask, x, y)).collect();
        let bytes: Vec<u8> = all.chunks_exact(8).map(|c| c.iter().fold(0, |a, b| a << 1 | *b as u8)).collect();
        let (ec, a, b, d) = BLOCKS[v - 1];
        let mut blocks = vec![Vec::new(); a + b];
        let mut it = bytes.into_iter();
        for i in 0..=d {
            for (k, bl) in blocks.iter_mut().enumerate() {
                if i < d || k >= a {
                    bl.push(it.next().unwrap());
                }
            }
        }
        for _ in 0..ec {
            for bl in blocks.iter_mut() {
                bl.push(it.next().unwrap());
            }
        }
        // each block, as a polynomial, is zero at every root
        for bl in &blocks {
            let mut root = 1;
            for _ in 0..ec {
                assert_eq!(bl.iter().fold(0, |s, c| mul(s, root) ^ c), 0);
                root = mul(root, 2);
            }
        }
        let data: Vec<u8> = blocks.iter().flat_map(|b| b[..b.len() - ec].to_vec()).collect();
        let bit = |i: usize| data[i / 8] >> (7 - i % 8) & 1;
        let num = |from: usize, len: usize| (from..from + len).fold(0usize, |a, i| a << 1 | bit(i) as usize);
        assert_eq!(num(0, 4), 4, "bytes");
        let l = if v < 10 { 8 } else { 16 };
        let len = num(4, l);
        String::from_utf8((0..len).map(|i| num(4 + l + i * 8, 8) as u8).collect()).unwrap()
    }

    #[test]
    fn every_size_reads_back() {
        for len in [1, 14, 15, 26, 27, 42, 43, 62, 63, 84, 85, 106, 107, 122, 123, 152, 153, 180, 181, 213] {
            let t: String = "https://192.168.1.20:8444/?k=".chars().chain(('a'..='z').cycle()).take(len).collect();
            let (n, d) = encode(&t).unwrap();
            assert_eq!(decode(n, &d), t);
        }
        assert!(encode(&"x".repeat(214)).is_none());
        let (n, d) = encode("واي فاي البيت").unwrap();
        assert_eq!(decode(n, &d), "واي فاي البيت");
    }

    #[test]
    fn known_values() {
        // the worked example of the standard: "01234567" at 1-M
        let data = [0x10, 0x20, 0x0C, 0x56, 0x61, 0x80, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11];
        assert_eq!(correction(&data, 10), [0xA5, 0x24, 0xD4, 0xC1, 0xED, 0x36, 0xC7, 0x87, 0x2C, 0x55]);
        assert_eq!(wifi("My;Net", "a:b"), "WIFI:T:WPA;S:My\\;Net;P:a\\:b;;");
        assert_eq!(wifi("Open", ""), "WIFI:T:nopass;S:Open;;");
    }
}
