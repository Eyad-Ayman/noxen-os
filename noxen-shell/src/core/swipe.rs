//! Writing by sliding over the letters: the finger's path is compared with the
//! path each known word would make on this keyboard. The words are the common
//! ones and those learned on the tablet; a word it never saw must be tapped
//! once first.

type P = (f32, f32);
const N: usize = 32;

/// The letters as they lie, in key widths and rows from the top left
pub struct Keys(Vec<(char, P)>);

impl Keys {
    /// `inset`: how far the second row is moved in, `caps`: a Shift key stands
    /// before the third row; both in shares of the keyboard's width
    pub fn new(rows: [&[String]; 3], inset: f32, caps: bool) -> Keys {
        let mut v = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            let n = row.len() as f32;
            let (from, to) = match r {
                1 => (inset, 1.0 - inset),
                2 => {
                    let all = n + 1.5 + if caps { 1.5 } else { 0.0 };
                    (if caps { 1.5 / all } else { 0.0 }, 1.0 - 1.5 / all)
                }
                _ => (0.0, 1.0),
            };
            for (i, k) in row.iter().enumerate() {
                if let Some(c) = k.chars().next() {
                    v.push((c, (from + (to - from) * (i as f32 + 0.5) / n, r as f32)));
                }
            }
        }
        Keys(v)
    }

    pub fn at(&self, c: char) -> Option<P> {
        // the hamza forms and accents lie under their plain letter
        let same = match c {
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ئ' => 'ي',
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        };
        let f = |c: char| self.0.iter().find(|k| k.0 == c).map(|k| k.1);
        f(c).or_else(|| f(same))
    }

    fn word(&self, w: &str) -> Option<Vec<P>> {
        let mut v: Vec<P> = Vec::new();
        for c in w.to_lowercase().chars().filter(|c| *c != '\'' && !('\u{64B}'..='\u{652}').contains(c)) {
            let p = self.at(c)?;
            if v.last() != Some(&p) {
                v.push(p);
            }
        }
        Some(v)
    }
}

fn gap(a: P, b: P) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

/// The same path as N points at equal distances
fn even(v: &[P]) -> Vec<P> {
    let all: f32 = v.windows(2).map(|w| gap(w[0], w[1])).sum();
    if v.len() < 2 || all < 1e-4 {
        return vec![v.first().copied().unwrap_or_default(); N];
    }
    let mut out = vec![v[0]];
    let (mut done, mut i) = (0.0, 0);
    for k in 1..N {
        let want = all * k as f32 / (N - 1) as f32;
        while i + 2 < v.len() && done + gap(v[i], v[i + 1]) < want {
            done += gap(v[i], v[i + 1]);
            i += 1;
        }
        let part = gap(v[i], v[i + 1]);
        let t = if part > 0.0 { ((want - done) / part).clamp(0.0, 1.0) } else { 0.0 };
        out.push((v[i].0 + (v[i + 1].0 - v[i].0) * t, v[i].1 + (v[i + 1].1 - v[i].1) * t));
    }
    out
}

/// `path` in the same measure as the keys. `wide`: one key's width over one
/// row's height, times the keys in a row, so that both ways count alike.
/// The likeliest words first; the weight is how often a word is written
pub fn read<'a>(keys: &Keys, path: &[P], wide: f32, words: impl Iterator<Item = (&'a str, u32)>) -> Vec<String> {
    let scale = |v: &[P]| v.iter().map(|p| (p.0 * wide, p.1)).collect::<Vec<P>>();
    if path.len() < 2 {
        return Vec::new();
    }
    let mine = scale(path);
    let (first, last) = (mine[0], mine[mine.len() - 1]);
    let way: f32 = mine.windows(2).map(|w| gap(w[0], w[1])).sum();
    let mine = even(&mine);
    let mut v: Vec<(f32, &str)> = words
        .filter_map(|(w, n)| {
            let k = scale(&keys.word(w)?);
            if k.len() < 2 || gap(k[0], first) > 1.1 || gap(k[k.len() - 1], last) > 1.3 {
                return None;
            }
            let its: f32 = k.windows(2).map(|w| gap(w[0], w[1])).sum();
            let k = even(&k);
            let far = k.iter().zip(&mine).map(|(a, b)| gap(*a, *b)).sum::<f32>() / N as f32;
            let score = far + (its - way).abs() / (its + way) * 0.8 - (n.min(60) as f32 + 1.0).ln() * 0.04;
            (far < 0.95).then_some((score, w))
        })
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<String> = Vec::new();
    for (_, w) in v {
        if !out.iter().any(|o| o == w) {
            out.push(w.to_string());
        }
        if out.len() == 4 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(r: [&str; 3]) -> [Vec<String>; 3] {
        r.map(|x| x.split(' ').map(String::from).collect())
    }

    fn slide(keys: &Keys, w: &str, off: f32) -> Vec<P> {
        // a finger that is never exactly on the middle
        even(&keys.word(w).unwrap()).into_iter().enumerate().map(|(i, p)| (p.0 + off * if i % 2 == 0 { 0.02 } else { 0.01 }, p.1 + off * 0.2)).collect()
    }

    #[test]
    fn english_words_by_their_path() {
        let r = rows(["q w e r t y u i o p", "a s d f g h j k l", "z x c v b n m"]);
        let k = Keys::new([&r[0], &r[1], &r[2]], 0.03, true);
        let words = ["the", "you", "hello", "water", "write", "phone", "house", "mother", "tree"];
        for w in ["hello", "water", "phone", "mother", "write"] {
            for off in [0.0, 1.0, -1.0] {
                assert_eq!(read(&k, &slide(&k, w, off), 10.0, words.iter().map(|w| (*w, 1)))[0], w);
            }
        }
    }

    #[test]
    fn arabic_words_and_nothing_for_noise() {
        let r = rows(["ض ص ث ق ف غ ع ه خ ح ج", "ش س ي ب ل ا ت ن م ك ط", "ذ ء ؤ ر ى ة و ز ظ د"]);
        let k = Keys::new([&r[0], &r[1], &r[2]], 0.0, false);
        let words = ["كويس", "مدرسة", "شكرا", "أهلا", "البيت"];
        for w in words {
            assert_eq!(read(&k, &slide(&k, w, 1.0), 11.0, words.iter().map(|w| (*w, 1)))[0], w);
        }
        assert!(read(&k, &[(0.5, 0.0)], 11.0, words.iter().map(|w| (*w, 1))).is_empty());
        assert!(read(&k, &[(0.0, 2.0), (0.01, 2.0)], 11.0, words.iter().map(|w| (*w, 1))).is_empty());
    }
}
