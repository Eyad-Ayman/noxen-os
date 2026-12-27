//! The words offered above the keyboard: the end of the word being typed,
//! the word that usually follows, a small correction, an emoji. What is
//! learned stays in one file on the tablet and never leaves it; password
//! fields and outside apps teach nothing.

use std::cell::RefCell;
use std::collections::HashMap;

/// The most written first (apps/words/typing.py; the Arabic one by hand)
const EN: &str = include_str!("typing-en.txt");
const AR: &str = include_str!("typing-ar.txt");
/// Written without its mark, and nothing else it could be
const MARKS: [(&str, &str); 26] = [
    ("i", "I"), ("im", "I'm"), ("ive", "I've"), ("dont", "don't"), ("doesnt", "doesn't"), ("didnt", "didn't"), ("cant", "can't"), ("couldnt", "couldn't"), ("wouldnt", "wouldn't"),
    ("shouldnt", "shouldn't"), ("isnt", "isn't"), ("arent", "aren't"), ("wasnt", "wasn't"), ("werent", "weren't"), ("havent", "haven't"), ("hasnt", "hasn't"), ("youre", "you're"),
    ("theyre", "they're"), ("thats", "that's"), ("whats", "what's"), ("youll", "you'll"), ("theyll", "they'll"), ("youve", "you've"), ("hes", "he's"), ("shes", "she's"), ("lets", "let's"),
];
/// Said with a picture
const EMOJI: [(&str, &str); 44] = [
    ("love", "❤️"), ("heart", "❤️"), ("happy", "😊"), ("laugh", "😂"), ("sad", "😢"), ("cry", "😭"), ("angry", "😡"), ("ok", "👌"), ("okay", "👌"), ("yes", "👍"), ("thanks", "🙏"), ("fire", "🔥"), ("party", "🎉"), ("coffee", "☕"), ("pizza", "🍕"), ("cake", "🎂"), ("sun", "☀️"), ("moon", "🌙"), ("star", "⭐"), ("cat", "🐱"), ("dog", "🐶"), ("music", "🎵"), ("phone", "📱"), ("book", "📚"),
    ("حب", "❤️"), ("قلب", "❤️"), ("بحبك", "❤️"), ("ضحك", "😂"), ("هههه", "😂"), ("زعلان", "😢"), ("عياط", "😭"), ("تمام", "👌"), ("ماشي", "👍"), ("شكرا", "🙏"), ("نار", "🔥"), ("مبروك", "🎉"), ("قهوة", "☕"), ("شمس", "☀️"), ("قمر", "🌙"), ("قطة", "🐱"), ("كلب", "🐶"), ("وردة", "🌹"), ("كورة", "⚽"), ("كتاب", "📚"),
];
const MOST: usize = 3000;

/// What the field with the keys is for
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Kind {
    #[default]
    Text,
    /// An address, a link, a command: letters as they are
    Plain,
    Number,
    Password,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Field {
    pub kind: Kind,
    /// The text before the cursor, when the app says it
    pub before: Option<String>,
    /// The app says when a field is a password. Android's do not always
    pub sure: bool,
    pub single_line: bool,
}

/// The same letters for looking up: hamza, taa marbuta, alif maqsura and
/// capitals are how people type less, not other words
pub fn plain(t: &str) -> String {
    t.chars()
        .filter(|c| !('\u{64B}'..='\u{652}').contains(c))
        .flat_map(|c| match c {
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ة' => 'ه',
            'ى' => 'ي',
            c => c,
        }.to_lowercase())
        .collect()
}

/// Letters that are said alike and written for each other: ظابط for ضابط
fn sound(t: &str) -> String {
    t.chars()
        .filter(|c| *c != 'ء')
        .map(|c| match c {
            'ظ' => 'ض',
            'ذ' => 'ز',
            'ث' | 'ص' => 'س',
            'ط' => 'ت',
            'ئ' => 'ي',
            'ؤ' => 'و',
            c => c,
        })
        .collect()
}

/// A common word: as it is, in plain letters, how common (40 the most, 0 the least)
struct Word {
    is: &'static str,
    plain: Vec<char>,
    sound: String,
    often: u32,
}

fn list(arabic: bool) -> &'static [Word] {
    static L: [std::sync::OnceLock<Vec<Word>>; 2] = [const { std::sync::OnceLock::new() }; 2];
    L[arabic as usize].get_or_init(|| {
        let all: Vec<&str> = if arabic { AR } else { EN }.split_whitespace().collect();
        let most = (all.len() as f32 + 10.0).ln();
        all.iter()
            .enumerate()
            .map(|(i, w)| {
                let p = plain(w);
                Word { is: w, sound: if arabic { sound(&p) } else { String::new() }, plain: p.chars().collect(), often: (40.0 * (1.0 - (i as f32 + 10.0).ln() / most) * 1.4).min(40.0) as u32 }
            })
            .collect()
    })
}

/// The lists are read in the background when the keyboard is first there: 30
/// to 60 ms on the tablet, never in front of a finger
pub fn warm() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(|| drop((list(false).len(), list(true).len())));
    });
}

fn is_arabic(t: &str) -> bool {
    t.chars().any(|c| ('\u{600}'..='\u{6FF}').contains(&c))
}

/// The rows of the keys: letters side by side are hit for each other
const ROWS: [&str; 6] = ["qwertyuiop", "asdfghjkl", "zxcvbnm", "ضصثقفغعهخحج", "شسيبلاتنمكط", "ذءؤرىةوزظد"];

fn beside(a: char, b: char) -> bool {
    let at = |c| ROWS.iter().enumerate().find_map(|(r, l)| l.chars().position(|x| x == c).map(|i| (r, i as i32)));
    match (at(a), at(b)) {
        (Some((r, i)), Some((s, j))) => (r as i32 - s as i32).abs() <= 1 && r / 3 == s / 3 && (i - j).abs() <= 1,
        _ => false,
    }
}

/// How far a typed word is from one it may be: one slip only. Smaller is a
/// likelier slip
fn slip(typed: &[char], word: &[char]) -> Option<f32> {
    let (a, b) = (typed, word);
    if a.len().abs_diff(b.len()) > 1 {
        return None;
    }
    let i = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    if a.len() == b.len() {
        if i == a.len() {
            return Some(0.0);
        }
        if i + 1 < a.len() && a[i] == b[i + 1] && a[i + 1] == b[i] && a[i + 2..] == b[i + 2..] {
            return Some(0.8);
        }
        // the wrong letter doubled: tommorow
        let once = |v: &[char]| { let mut v = v.to_vec(); v.dedup(); v };
        if a.len() > 5 && a[i + 1..] != b[i + 1..] && once(a) == once(b) {
            return Some(0.9);
        }
        return (a[i + 1..] == b[i + 1..]).then(|| if beside(a[i], b[i]) { 1.0 } else { 2.0 });
    }
    let (s, l) = if a.len() < b.len() { (a, b) } else { (b, a) };
    // one letter of a pair forgotten or pressed twice
    (s[i..] == l[i + 1..]).then(|| if i > 0 && l[i] == l[i - 1] { 0.7 } else { 1.2 })
}

/// One letter more, less, other, or two swapped
fn near(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (a, b) = if a.len() > b.len() { (b, a) } else { (a, b) };
    if b.len() - a.len() > 1 {
        return false;
    }
    let i = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if a.len() < b.len() {
        return a[i..] == b[i + 1..];
    }
    if i == a.len() {
        return true;
    }
    a[i + 1..] == b[i + 1..] || (i + 1 < a.len() && a[i] == b[i + 1] && a[i + 1] == b[i] && a[i + 2..] == b[i + 2..])
}

#[derive(Default)]
pub struct Model {
    words: HashMap<String, u32>,
    pairs: HashMap<(String, String), u32>,
}

impl Model {
    pub fn learn(&mut self, before: &str, word: &str) {
        let n = word.chars().count();
        // names and words, not numbers, codes or slips of one letter
        if !(2..=24).contains(&n) || !word.chars().all(|c| c.is_alphabetic() || c == '\'' || ('\u{64B}'..='\u{652}').contains(&c)) {
            return;
        }
        *self.words.entry(word.to_string()).or_insert(0) += 1;
        if !before.is_empty() {
            *self.pairs.entry((before.to_string(), word.to_string())).or_insert(0) += 1;
        }
        // too many: what was typed once goes first
        let mut under = 1;
        while self.words.len() > MOST {
            self.words.retain(|_, n| *n > under);
            under *= 2;
        }
        let mut under = 1;
        while self.pairs.len() > MOST {
            self.pairs.retain(|_, n| *n > under);
            under *= 2;
        }
    }

    fn unlearn(&mut self, word: &str) {
        if let Some(n) = self.words.get_mut(word) {
            *n -= 1;
            if *n == 0 {
                self.words.remove(word);
            }
        }
    }

    /// Three at most, the likeliest first
    pub fn offer(&self, before: &str, word: &str) -> Vec<String> {
        if word.is_empty() {
            let mut v: Vec<(&String, u32)> = self.pairs.iter().filter(|((a, _), n)| a == before && **n >= 2).map(|((_, b), n)| (b, *n)).collect();
            v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
            return v.into_iter().take(3).map(|(w, _)| w.clone()).collect();
        }
        let w = plain(word);
        let base = list(is_arabic(word));
        let letters: Vec<char> = w.chars().collect();
        let known = self.words.contains_key(word) || base.iter().any(|b| b.is == word || b.is == w);
        let said = (!known && letters.len() >= 3).then(|| sound(&w));
        let mut found: HashMap<&str, u32> = HashMap::new();
        // a common word by its place in the list
        for b in base {
            if b.is == word {
                continue;
            }
            let n = if b.plain == letters {
                // the same word written in full: أحمد for احمد
                2000
            } else if b.plain.starts_with(&letters) {
                300
            } else if said.as_ref().is_some_and(|s| !b.sound.is_empty() && *s == b.sound) {
                1000
            } else if !known && letters.len() >= 3 {
                match slip(&letters, &b.plain) {
                    // the end of a longer word is as likely as a slip in it
                    Some(d) => 305 - (d * 20.0) as u32,
                    None => continue,
                }
            } else {
                continue;
            };
            found.insert(b.is, n + b.often);
        }
        // a learned one by how often it was written
        for (k, n) in &self.words {
            if k == word {
                continue;
            }
            let p = plain(k);
            let how = if p == w {
                2000
            } else if p.starts_with(&w) {
                300
            } else if !known && letters.len() >= 3 && sound(&w) == sound(&p) {
                1000
            } else if !known && letters.len() >= 4 && near(&w, &p) {
                280
            } else {
                continue;
            };
            let e = found.entry(k.as_str()).or_insert(how);
            *e += (n * 12).min(240);
        }
        if !before.is_empty() {
            for (k, n) in found.iter_mut() {
                *n += self.pairs.get(&(before.to_string(), k.to_string())).copied().unwrap_or(0).min(20) * 60;
            }
        }
        let mut v: Vec<(&str, u32)> = found.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.len().cmp(&b.0.len())).then(a.0.cmp(b.0)));
        let first = word.chars().next().is_some_and(|c| c.is_uppercase());
        let mut out: Vec<String> = v
            .into_iter()
            .map(|(k, _)| {
                let mut c = k.chars();
                match c.next() {
                    Some(f) if first => f.to_uppercase().chain(c).collect(),
                    _ => k.to_string(),
                }
            })
            .take(3)
            .collect();
        if let Some((_, e)) = EMOJI.iter().find(|(k, _)| plain(k) == w) {
            out.truncate(2);
            out.push(e.to_string());
        }
        out
    }

    /// The word that was meant, when it is as good as certain: one slip away
    /// from a common English word, and itself no word at all. `real` asks the
    /// dictionary. Arabic is never changed by itself: a dialect is written in
    /// many ways, all of them right
    pub fn fix(&self, word: &str, real: impl Fn(&str) -> bool) -> Option<String> {
        let low = word.to_lowercase();
        if !word.chars().all(|c| c.is_ascii_alphabetic()) || word.chars().skip(1).any(|c| c.is_uppercase()) || self.words.get(word).is_some_and(|n| *n >= 2) || self.words.get(&low).is_some_and(|n| *n >= 2) {
            return None;
        }
        let first = word.starts_with(|c: char| c.is_uppercase());
        let same = |w: &str| {
            let mut c = w.chars();
            if first { c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default() } else { w.to_string() }
        };
        if let Some((_, full)) = MARKS.iter().find(|(k, _)| *k == low) {
            return Some(same(full)).filter(|w| w != word);
        }
        let letters: Vec<char> = low.chars().collect();
        let base = list(false);
        if letters.len() < 3 || base.iter().any(|b| b.is == low) {
            return None;
        }
        // the slip weighs, and how rare the word is
        let mut best = [(9.0f32, ""); 2];
        for b in base {
            let Some(d) = slip(&letters, &b.plain) else { continue };
            // three letters are near too many words; the first letter is seldom wrong
            if d > 1.2 || (letters.len() == 3 && b.often < 14) || (b.often < 2 && d > 1.0) || (letters[0] != b.plain[0] && d > 0.8 && letters.len() < 6) {
                continue;
            }
            let s = d + (40 - b.often) as f32 * 0.03;
            if s < best[0].0 {
                best = [(s, b.is), best[0]];
            } else if s < best[1].0 {
                best[1] = (s, b.is);
            }
        }
        // two words as likely: the fingers know better
        if best[0].1.is_empty() || best[1].0 - best[0].0 < 0.12 || real(&low) {
            return None;
        }
        Some(same(best[0].1))
    }

    pub fn write(&self) -> String {
        let mut v: Vec<String> = self.words.iter().map(|(k, n)| format!("{n} {k}")).chain(self.pairs.iter().map(|((a, b), n)| format!("{n} {a} {b}"))).collect();
        v.sort();
        v.join("\n")
    }

    pub fn read(t: &str) -> Model {
        let mut m = Model::default();
        for l in t.lines().take(MOST * 2) {
            let p: Vec<&str> = l.split(' ').collect();
            let Some(n) = p.first().and_then(|n| n.parse::<u32>().ok()) else { continue };
            match p[1..] {
                [w] => drop(m.words.insert(w.to_string(), n)),
                [a, b] => drop(m.pairs.insert((a.to_string(), b.to_string()), n)),
                _ => {}
            }
        }
        m
    }

    pub fn len(&self) -> usize {
        self.words.len()
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
}

#[derive(Default)]
struct Now {
    model: Model,
    before: String,
    word: String,
    /// the cursor moved: what is before it is not known until a space
    lost: bool,
    /// the end of what was typed here, to know where a sentence begins
    tail: String,
    /// a word put right by itself: what was typed, what is there now. The
    /// next key, when it takes back, brings the first one back
    fixed: Option<(String, String)>,
    dirty: bool,
}

thread_local! {
    static NOW: RefCell<Now> = RefCell::new(Now::default());
}

fn file() -> std::path::PathBuf {
    crate::store::Store::data_dir().join("words.txt")
}

pub fn load() {
    if let Ok(t) = std::fs::read_to_string(file()) {
        NOW.with(|n| n.borrow_mut().model = Model::read(&t));
    }
}

/// Every half minute, only when something was learned
pub fn save() {
    let t = NOW.with(|n| {
        let mut n = n.borrow_mut();
        std::mem::take(&mut n.dirty).then(|| n.model.write())
    });
    if let Some(t) = t {
        crate::bg(move || {
            let p = file();
            let tmp = p.with_extension("tmp");
            if std::fs::write(&tmp, t).is_ok() {
                let _ = std::fs::rename(&tmp, &p);
            }
        });
    }
}

pub fn count() -> usize {
    NOW.with(|n| n.borrow().model.len())
}

pub fn forget() {
    NOW.with(|n| *n.borrow_mut() = Now::default());
    let _ = std::fs::remove_file(file());
}

/// Another field, or the keyboard closed
pub fn reset() {
    NOW.with(|n| {
        let mut n = n.borrow_mut();
        n.before.clear();
        n.word.clear();
        n.tail.clear();
        n.fixed = None;
        n.lost = false;
    });
}

/// The cursor stands after `t`: the word being written goes on from there
pub fn at(t: &str) {
    NOW.with(|n| {
        let mut n = n.borrow_mut();
        let of = |c: char| c.is_alphabetic() || c == '\'' || ('\u{64B}'..='\u{652}').contains(&c);
        let from = t.char_indices().rev().take_while(|(_, c)| of(*c)).last().map_or(t.len(), |(i, _)| i);
        n.word = t[from..].to_string();
        let head = &t[..from];
        n.before = head.strip_suffix(' ').map(|h| h.rsplit(|c| !of(c)).next().unwrap_or_default().to_string()).unwrap_or_default();
        n.tail = t.to_string();
        n.fixed = None;
        n.lost = false;
    })
}

/// A sentence begins here: a big letter. `empty`: the field is known to be empty
pub fn sentence(empty: bool) -> bool {
    NOW.with(|n| {
        let n = n.borrow();
        if n.lost || !n.word.is_empty() {
            return false;
        }
        let t = n.tail.trim_end_matches([' ', '"', '(']);
        if t.is_empty() { empty } else { t.ends_with('\n') || (t.len() < n.tail.len() && t.ends_with(['.', '!', '?'])) }
    })
}

/// A space or a mark is about to end the word: what to write in its place
pub fn fix(real: impl Fn(&str) -> bool) -> Option<(usize, String)> {
    NOW.with(|n| {
        let mut n = n.borrow_mut();
        if n.lost || n.word.is_empty() {
            return None;
        }
        let w = n.model.fix(&n.word, real)?;
        let old = std::mem::replace(&mut n.word, w.clone());
        let len = old.chars().count();
        let to = n.tail.len().saturating_sub(old.len());
        if n.tail.ends_with(&old) {
            n.tail.truncate(to);
            n.tail.push_str(&w);
        }
        n.fixed = Some((old, w.clone()));
        Some((len, w))
    })
}

/// Backspace right after a word was put right: letters to take back (the mark
/// after it too) and the word as it was typed. It is known from now on
pub fn unfix() -> Option<(usize, String)> {
    NOW.with(|n| {
        let mut n = n.borrow_mut();
        let (old, new) = n.fixed.take()?;
        n.model.unlearn(&new);
        for _ in 0..2 {
            n.model.learn("", &old);
        }
        n.dirty = true;
        let to = n.tail.len().saturating_sub(new.len() + 1);
        if n.tail.is_char_boundary(to) {
            n.tail.truncate(to);
        }
        n.tail.push_str(&old);
        n.before.clear();
        n.word = old.clone();
        Some((new.chars().count() + 1, old))
    })
}

/// The last key was a space after a letter: another one makes a full stop
pub fn after_word() -> bool {
    NOW.with(|n| {
        let mut c = n.borrow().tail.chars().rev().collect::<Vec<_>>().into_iter();
        c.next() == Some(' ') && c.next().is_some_and(|c| c.is_alphanumeric())
    })
}

/// A key went to the field: what to offer now
/// `learn`: the field is known not to be a password
pub fn typed(key: &str, learn: bool) -> Vec<String> {
    // a paste, words by voice: the cursor stands at their end
    if key.chars().nth(1).is_some() {
        let all = NOW.with(|n| n.borrow().tail.clone()) + key;
        at(&all[all.char_indices().rev().nth(63).map_or(0, |(i, _)| i)..]);
        return NOW.with(|n| { let n = n.borrow(); n.model.offer(&n.before, &n.word) });
    }
    NOW.with(|n| {
        let mut n = n.borrow_mut();
        // what was put right can be taken back only by the very next key
        if n.word.is_empty() || !key.starts_with([' ', '.', ',', '!', '?', '،', '؟']) {
            n.fixed = None;
        }
        match key.chars().next() {
            Some('\u{8}') => drop(n.tail.pop()),
            Some('\r') => n.tail.push('\n'),
            Some(c) if ('\u{E000}'..='\u{F8FF}').contains(&c) => n.tail.clear(),
            _ => n.tail.push_str(key),
        }
        if n.tail.chars().count() > 64 {
            let from = n.tail.char_indices().rev().nth(31).map_or(0, |(i, _)| i);
            n.tail.drain(..from);
        }
        let mut c = key.chars();
        match (c.next(), c.next()) {
            (Some('\u{8}'), None) => {
                if n.word.pop().is_none() {
                    n.lost = true;
                    n.before.clear();
                }
            }
            (Some(c), None) if c.is_alphabetic() || c == '\'' || ('\u{64B}'..='\u{652}').contains(&c) => {
                if n.word.chars().count() < 40 {
                    n.word.push(c);
                }
            }
            (Some(c), rest) => {
                let word = std::mem::take(&mut n.word);
                let lost = std::mem::take(&mut n.lost);
                if !word.is_empty() && !lost && !('\u{E000}'..='\u{F8FF}').contains(&c) && !c.is_numeric() {
                    let before = std::mem::take(&mut n.before);
                    if learn {
                        // a big letter at the start of a sentence is not the word's
                        let small = word.to_lowercase();
                        let common = small != word && list(false).iter().any(|b| b.is == small);
                        n.model.learn(&before, if common { &small } else { &word });
                        n.dirty = true;
                    }
                }
                // a sentence ends here: nothing follows from it
                n.before = if c == ' ' && rest.is_none() && !lost { word } else { String::new() };
                // an arrow, a paste
                n.lost = ('\u{E000}'..='\u{F8FF}').contains(&c) || rest.is_some();
            }
            _ => {}
        }
        if n.lost { Vec::new() } else { n.model.offer(&n.before, &n.word) }
    })
}

/// A word written by sliding is in the field: its letters are what a tap on
/// another offer takes back
pub fn slid(word: &str) {
    NOW.with(|n| {
        let mut n = n.borrow_mut();
        n.word = word.to_string();
        n.tail.push_str(word);
        n.fixed = None;
    });
}

/// Every word known in this writing, with how often it was written
pub fn with_words<R>(arabic: bool, f: impl FnOnce(&mut dyn Iterator<Item = (&str, u32)>) -> R) -> R {
    NOW.with(|n| {
        let n = n.borrow();
        f(&mut list(arabic).iter().map(|w| (w.is, 1 + w.often / 2)).chain(n.model.words.iter().map(|(w, c)| (w.as_str(), *c * 4))))
    })
}

/// An offered word tapped: letters to take back
pub fn picked() -> usize {
    NOW.with(|n| {
        let mut n = n.borrow_mut();
        let w = std::mem::take(&mut n.word);
        let to = n.tail.len().saturating_sub(w.len());
        if n.tail.ends_with(&w) {
            n.tail.truncate(to);
        }
        w.chars().count()
    })
}

/// The tapped word is in the field, a space after it
pub fn wrote(word: &str, learn: bool) -> Vec<String> {
    NOW.with(|n| {
        let mut n = n.borrow_mut();
        let before = std::mem::take(&mut n.before);
        if learn {
            n.model.learn(&before, word);
            n.dirty = true;
        }
        n.tail.push_str(word);
        n.tail.push(' ');
        n.fixed = None;
        n.before = word.to_string();
        n.word.clear();
        n.model.offer(&n.before, "")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finishes_corrects_and_follows() {
        let mut m = Model::default();
        assert!(m.offer("", "tom").contains(&"tomorrow".to_string()));
        assert!(m.offer("", "Tom").contains(&"Tomorrow".to_string()));
        // hamza left out, a letter wrong, two swapped
        assert_eq!(m.offer("", "اهلا")[0], "أهلا");
        assert!(m.offer("", "shcool").contains(&"school".to_string()));
        assert!(m.offer("", "scool").contains(&"school".to_string()));
        // letters said alike, in any place of the word
        assert!(m.offer("", "فاظي").contains(&"فاضي".to_string()));
        assert!(m.offer("", "ثهل").contains(&"سهل".to_string()));
        assert!(m.offer("", "love").contains(&"❤️".to_string()));
        assert!(m.offer("good", "").is_empty());
        m.learn("good", "luck");
        assert!(m.offer("good", "").is_empty(), "once is not a habit");
        m.learn("good", "luck");
        assert_eq!(m.offer("good", ""), vec!["luck"]);
        assert_eq!(m.offer("good", "l")[0], "luck");
    }

    #[test]
    fn numbers_and_codes_teach_nothing() {
        let mut m = Model::default();
        for w in ["1234", "a1b2", "x", "pass_word", ""] {
            m.learn("", w);
        }
        assert!(m.is_empty());
        for i in 0..5000u32 {
            let w: String = i.to_string().chars().map(|c| (b'a' + c as u8 - b'0') as char).chain("zz".chars()).collect();
            m.learn("", &w);
            if i % 2 == 0 {
                m.learn("", &w);
            }
        }
        assert!(m.len() <= MOST);
        let back = Model::read(&m.write());
        assert_eq!(back.len(), m.len());
    }

    #[test]
    fn a_word_is_taken_back_letter_by_letter() {
        reset();
        for k in ["t", "o", "x", "\u{8}", "m"] {
            typed(k, true);
        }
        assert_eq!(picked(), 3);
        // past the start of the word: nothing is offered from a guess
        reset();
        typed("a", true);
        typed("\u{8}", true);
        assert!(typed("\u{8}", true).is_empty());
        assert!(typed("t", true).is_empty());
        typed(" ", true);
        assert!(!typed("t", true).is_empty());
    }

    #[test]
    fn only_a_sure_slip_is_put_right() {
        let mut m = Model::default();
        let no = |_: &str| false;
        for (typed, meant) in [("teh", "the"), ("becuase", "because"), ("tommorow", "tomorrow"), ("freind", "friend"), ("recieve", "receive"), ("schoool", "school"), ("dont", "don't"), ("i", "I"), ("Im", "I'm"), ("Teh", "The"), ("beautifil", "beautiful"), ("diferent", "different")] {
            assert_eq!(m.fix(typed, no).as_deref(), Some(meant), "{typed}");
        }
        // words, names in capitals, codes, other writings: as they were typed
        for w in ["the", "school", "I'm", "OK", "iPhone", "xq", "zzkw", "شكرن", "a1b"] {
            assert_eq!(m.fix(w, no), None, "{w}");
        }
        assert_eq!(m.fix("teh", |_| true), None, "a word of the dictionary");
        m.learn("", "teh");
        m.learn("", "teh");
        assert_eq!(m.fix("teh", no), None, "the person's own word");
    }

    #[test]
    fn a_word_put_right_can_be_had_back() {
        NOW.with(|n| *n.borrow_mut() = Now::default());
        for k in ["t", "e", "h"] {
            typed(k, true);
        }
        assert_eq!(fix(|_| false), Some((3, "the".into())));
        typed(" ", true);
        assert_eq!(unfix(), Some((4, "teh".into())));
        typed(" ", true);
        // from now on it is a word
        for k in ["t", "e", "h"] {
            typed(k, true);
        }
        assert_eq!(fix(|_| false), None);
        // another key in between: too late
        for k in [" ", "b", "e", "c", "u", "a", "s", "e"] {
            typed(k, true);
        }
        assert!(fix(|_| false).is_some());
        typed(" ", true);
        typed("x", true);
        assert_eq!(unfix(), None);
        NOW.with(|n| *n.borrow_mut() = Now::default());
    }

    #[test]
    fn where_a_sentence_begins() {
        reset();
        assert!(sentence(true) && !sentence(false));
        for (t, big) in [("Hello", false), ("Hello ", false), ("Hello.", false), ("Hello. ", true), ("Hello\n", true), ("What? ", true), ("1.5", false)] {
            at(t);
            assert_eq!(sentence(true), big, "{t:?}");
        }
        at("so good l");
        assert!(typed("u", false).iter().any(|w| w.starts_with("lu")));
        at("one ");
        assert!(after_word());
        at("one. ");
        assert!(!after_word());
        reset();
    }

    #[test]
    fn a_password_teaches_nothing() {
        NOW.with(|n| *n.borrow_mut() = Now::default());
        for k in ["h", "u", "n", "t", "e", "r", " "] {
            typed(k, false);
        }
        assert_eq!(count(), 0);
    }
}
