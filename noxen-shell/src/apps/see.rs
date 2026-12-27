//! Photos found by what is in them ("sea", "a red car", "قطة"): noxen-look
//! (apps/look, a small CLIP) on the tablet itself. It runs when it is needed
//! and is gone after: for each picture 512 bytes stay on the disk, and in
//! memory only while something is looked for.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

const PROGRAM: &str = "/usr/bin/noxen-look";
const MODEL: &str = "/usr/share/noxen/look.bin";
const SAID: usize = 512;
const SIDE: u32 = 224;
/// the last lines of things.txt tell how a picture looks, not what is in it
const HOW: usize = 8;
/// how sure it has to be. Of ten pictures without any thing in them none
/// reached it, a sunset had 0.49 (apps/look)
const SURE: f32 = 0.25;

type Seen = HashMap<PathBuf, (i64, Vec<i8>)>;

/// The words looked for and the pictures that show them
static HITS: Mutex<Option<(String, HashSet<PathBuf>)>> = Mutex::new(None);
static ASKED: AtomicU32 = AtomicU32::new(0);
static BUSY: AtomicBool = AtomicBool::new(false);

pub fn ready() -> bool {
    Path::new(PROGRAM).is_file() && Path::new(MODEL).is_file()
}

pub fn shows(find: &str, p: &Path) -> bool {
    HITS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|(f, h)| f == find && h.contains(p))
}

fn kept() -> PathBuf {
    crate::files::home().join(".local/share/noxen-photo-things")
}

fn read(mut b: &[u8]) -> Seen {
    let mut m = Seen::new();
    while b.len() >= 10 {
        let n = u16::from_le_bytes([b[0], b[1]]) as usize;
        if b.len() < 10 + n + SAID {
            break;
        }
        let at = i64::from_le_bytes(b[2..10].try_into().unwrap_or_default());
        let p = PathBuf::from(String::from_utf8_lossy(&b[10..10 + n]).to_string());
        m.insert(p, (at, b[10 + n..10 + n + SAID].iter().map(|x| *x as i8).collect()));
        b = &b[10 + n + SAID..];
    }
    m
}

fn written(m: &Seen) -> Vec<u8> {
    let mut o = Vec::with_capacity(m.len() * 600);
    for (p, (at, v)) in m {
        let n = p.to_string_lossy();
        let Ok(l) = u16::try_from(n.len()) else { continue };
        o.extend(l.to_le_bytes());
        o.extend(at.to_le_bytes());
        o.extend(n.as_bytes());
        o.extend(v.iter().map(|x| *x as u8));
    }
    o
}

fn keep(m: &Seen) {
    let tmp = kept().with_extension("part");
    let _ = std::fs::write(&tmp, written(m)).and_then(|_| std::fs::rename(&tmp, kept()));
}

/// The program over some bytes, behind everything else
fn run(args: &[&str], input: Vec<u8>) -> Option<Vec<i8>> {
    let mut c = Command::new("nice").args(["-n", "15", PROGRAM, MODEL]).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut i = c.stdin.take()?;
    let t = std::thread::spawn(move || i.write_all(&input).is_ok());
    let mut o = Vec::new();
    let got = c.stdout.take()?.read_to_end(&mut o).is_ok();
    let sent = t.join().unwrap_or(false);
    (c.wait().ok()?.success() && got && sent).then(|| o.into_iter().map(|b| b as i8).collect())
}

fn small(p: &Path) -> Option<Vec<u8>> {
    let t = crate::media::thumb_path(p);
    if !t.exists() && !crate::media::image_thumb(p, &t, 240) {
        return None;
    }
    Some(image::open(&t).ok()?.resize_to_fill(SIDE, SIDE, image::imageops::FilterType::CatmullRom).to_rgb8().into_raw())
}

/// Look at the pictures not seen yet. `more` after every handful; it says
/// whether to go on
fn look_at(files: &[PathBuf], more: &dyn Fn(&Seen) -> bool) {
    if !ready() || BUSY.swap(true, Ordering::Relaxed) {
        return;
    }
    let mut m = read(&std::fs::read(kept()).unwrap_or_default());
    let had = m.len();
    let there: HashSet<&PathBuf> = files.iter().collect();
    m.retain(|p, _| there.contains(p));
    let mut changed = m.len() != had;
    let when = |p: &Path| std::fs::metadata(p).and_then(|x| x.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
    let new: Vec<(&PathBuf, i64)> = files.iter().map(|p| (p, when(p))).filter(|(p, at)| m.get(*p).is_none_or(|v| v.0 != *at)).collect();
    for part in new.chunks(24) {
        let mut raw = Vec::with_capacity(part.len() * (SIDE * SIDE * 3) as usize);
        let mut who = Vec::new();
        for (p, at) in part {
            match small(p) {
                Some(px) => {
                    raw.extend(px);
                    who.push((*p, *at));
                }
                // one that can't be read is not tried again
                None => {
                    m.insert((*p).clone(), (*at, vec![0; SAID]));
                }
            }
        }
        if !who.is_empty() {
            let Some(o) = run(&["pics", "3"], raw).filter(|o| o.len() == who.len() * SAID) else { break };
            for ((p, at), v) in who.into_iter().zip(o.chunks_exact(SAID)) {
                m.insert(p.clone(), (at, v.to_vec()));
            }
        }
        changed = true;
        if !more(&m) {
            break;
        }
    }
    if changed {
        keep(&m);
    }
    BUSY.store(false, Ordering::Relaxed);
}

/// While it charges: the new pictures, so a search finds them at once
pub fn new_ones() {
    if ready() {
        let v: Vec<PathBuf> = crate::media::scan(&crate::files::home()).into_iter().filter(|e| e.kind == crate::files::Kind::Image).map(|e| e.path).collect();
        look_at(&v, &|_| true);
    }
}

/// Everyday words that a dictionary answers badly or not at all
const HAND: [(&str, &str); 44] = [
    ("بحر", "the sea"), ("شاطئ", "a beach"), ("شط", "a beach"), ("بلاج", "a beach"), ("جبل", "a mountain"), ("سما", "the sky"), ("سماء", "the sky"), ("غروب", "a sunset"), ("شمس", "the sun"),
    ("قطه", "a cat"), ("قط", "a cat"), ("كلب", "a dog"), ("عصفور", "a bird"), ("حصان", "a horse"), ("سمك", "fish"), ("ورد", "flowers"), ("ورده", "a flower"), ("شجر", "trees"), ("شجره", "a tree"),
    ("عربيه", "a car"), ("سياره", "a car"), ("موتوسيكل", "a motorcycle"), ("عجله", "a bicycle"), ("طياره", "an airplane"), ("مركب", "a boat"), ("قطر", "a train"), ("بيت", "a house"), ("شارع", "a street"),
    ("مسجد", "a mosque"), ("جامع", "a mosque"), ("اكل", "food"), ("طعام", "food"), ("كيكه", "a cake"), ("تورته", "a cake"), ("قهوه", "a cup of coffee"), ("ناس", "people"), ("طفل", "a child"), ("بيبي", "a baby"),
    ("فرح", "a wedding"), ("ورقه", "a page of text"), ("فاتوره", "a receipt"), ("كتاب", "a book"), ("كوره", "a ball"), ("ليل", "the night"),
];

/// What was typed, in the words the model knows
fn english(find: &str) -> Option<String> {
    if !find.chars().any(|c| ('\u{600}'..='\u{6ff}').contains(&c)) {
        return Some(find.to_string());
    }
    let mut out = Vec::new();
    for w in find.split_whitespace() {
        let k = crate::predict::plain(w);
        let bare = k.strip_prefix("ال").filter(|r| r.chars().count() > 2).unwrap_or(&k);
        let one = HAND.iter().find(|(a, _)| *a == bare || *a == k).map(|(_, e)| e.to_string());
        out.push(one.or_else(|| crate::words::meaning(w).map(|(_, m)| m.split("; ").next().unwrap_or_default().to_string()))?);
    }
    Some(out.join(" "))
}

/// How much more the picture is the word than any everyday thing
fn how_sure(pic: &[i8], word: &[f32], things: &[Vec<f32>]) -> f32 {
    let v = unit(pic);
    if v.iter().all(|x| *x == 0.0) {
        return 0.0;
    }
    let mine = dot(&v, word) * 50.0;
    let all: f32 = things.iter().map(|t| (dot(&v, t) * 50.0 - mine).exp()).sum();
    1.0 / (1.0 + all)
}

fn unit(v: &[i8]) -> Vec<f32> {
    let n = v.iter().map(|x| (*x as f32).powi(2)).sum::<f32>().sqrt();
    v.iter().map(|x| if n > 0.0 { *x as f32 / n } else { 0.0 }).collect()
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Something is looked for: the pictures that show it, those already looked at
/// first, then the others as they are. `tell` when there is more to show
pub fn ask(find: String, files: Vec<PathBuf>, tell: fn()) {
    let me = ASKED.fetch_add(1, Ordering::SeqCst) + 1;
    if find.chars().count() < 2 || !ready() {
        *HITS.lock().unwrap_or_else(|e| e.into_inner()) = None;
        return;
    }
    crate::hand::later(move || {
        let here = || ASKED.load(Ordering::SeqCst) == me;
        // still typing?
        std::thread::sleep(std::time::Duration::from_millis(450));
        if !here() {
            return;
        }
        let Some(e) = english(&find) else { return };
        let Some(o) = run(&["words"], format!("a photo of {}\n", e.replace('\n', " ")).into_bytes()).filter(|o| o.len() > SAID * (HOW + 1) && o.len() % SAID == 0) else { return };
        let mut v = o.chunks_exact(SAID).map(unit);
        let word = v.next().unwrap_or_default();
        let mut things: Vec<Vec<f32>> = v.collect();
        things.truncate(things.len() - HOW);
        // the word itself is no rival of its own
        things.retain(|t| dot(t, &word) < 0.95);
        let show = |m: &Seen| {
            if here() {
                let h = m.iter().filter(|(_, (_, v))| how_sure(v, &word, &things) >= SURE).map(|(p, _)| p.clone()).collect();
                *HITS.lock().unwrap_or_else(|e| e.into_inner()) = Some((find.clone(), h));
                tell();
            }
            here()
        };
        show(&read(&std::fs::read(kept()).unwrap_or_default()));
        look_at(&files, &show);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_seen_is_kept() {
        let mut m = Seen::new();
        m.insert("/home/user/Pictures/بحر.jpg".into(), (7, (0..SAID).map(|i| i as i8).collect()));
        m.insert("/b".into(), (-1, vec![-128; SAID]));
        let b = written(&m);
        assert_eq!(read(&b), m);
        assert_eq!(read(&b[..b.len() - 1]).len(), 1);
        assert!(read(&[]).is_empty());
    }

    #[test]
    fn the_word_against_the_things() {
        let dir = |i: usize| (0..SAID).map(|k| if k == i { 100i8 } else { 0 }).collect::<Vec<i8>>();
        let things = vec![unit(&dir(1)), unit(&dir(2))];
        assert!(how_sure(&dir(0), &unit(&dir(0)), &things) > 0.99);
        assert!(how_sure(&dir(1), &unit(&dir(0)), &things) < 0.01);
        assert_eq!(how_sure(&[0; SAID], &unit(&dir(0)), &things), 0.0);
    }

    #[test]
    fn arabic_words_in_english() {
        assert_eq!(english("البحر").as_deref(), Some("the sea"));
        assert_eq!(english("قطة").as_deref(), Some("a cat"));
        assert_eq!(english("red car").as_deref(), Some("red car"));
    }
}
