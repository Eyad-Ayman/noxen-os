//! The offline dictionary, English and Arabic both ways: words.tsv (made by
//! apps/words/pack.py from FreeDict, GPL 2 or later), its lines in the order
//! of their bytes. A word is found by halving the file on the disk: some
//! twenty small reads, nothing kept in memory.

use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};

const FILE: &str = "/usr/share/noxen/words.tsv";

/// The same rule as in pack.py
fn key(t: &str) -> String {
    let t = crate::predict::plain(t).replace('\u{640}', "");
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    match t.strip_prefix("ال") {
        Some(r) if !t.contains(' ') && r.chars().count() > 2 => r.to_string(),
        _ => t,
    }
}

/// The word as it is written, and its meanings
pub fn meaning(q: &str) -> Option<(String, String)> {
    let mut f = std::fs::File::open(FILE).ok()?;
    let k = key(q);
    // "cars" when only "car" is there
    look(&mut f, &k).or_else(|| k.strip_suffix('s').filter(|s| s.len() > 2).and_then(|s| look(&mut f, s)))
}

/// Is it a word of the dictionary, as it is written?
pub fn is_word(w: &str) -> bool {
    std::fs::File::open(FILE).ok().is_some_and(|mut f| look(&mut f, &key(w)).is_some())
}

fn look<F: Read + Seek>(f: &mut F, k: &str) -> Option<(String, String)> {
    if k.is_empty() {
        return None;
    }
    let (mut lo, mut hi) = (0u64, f.seek(SeekFrom::End(0)).ok()?);
    // lo: the start of a line that is not after the one looked for
    while lo < hi {
        let mid = (lo + hi) / 2;
        let mut r = BufReader::with_capacity(512, &mut *f);
        // from one byte before: a line that starts at `mid` itself counts
        let from = if mid > lo { mid - 1 } else { mid };
        r.seek(SeekFrom::Start(from)).ok()?;
        let (mut at, mut l) = (from, Vec::new());
        if mid > lo {
            at += r.read_until(b'\n', &mut l).ok()? as u64;
        }
        if at >= hi {
            hi = mid;
            continue;
        }
        l.clear();
        let n = r.read_until(b'\n', &mut l).ok()? as u64;
        let t = String::from_utf8_lossy(&l);
        let mut p = t.trim_end().splitn(3, '\t');
        let here = p.next()?;
        match here.as_bytes().cmp(k.as_bytes()) {
            std::cmp::Ordering::Equal => return Some((p.next()?.into(), p.next()?.into())),
            std::cmp::Ordering::Less => lo = at + n,
            std::cmp::Ordering::Greater => hi = mid,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_is_found_by_halving() {
        let mut w: Vec<String> = (0..700).map(|i| format!("w{}{}", i * 7919 % 1000, "x".repeat(i % 9))).collect();
        w.extend(["كتاب".into(), "ماء".into()]);
        w.sort();
        w.dedup();
        let t: String = w.iter().map(|k| format!("{k}\t{k}!\tmeans {k}\n")).collect();
        let mut f = std::io::Cursor::new(t.into_bytes());
        for k in &w {
            assert_eq!(look(&mut f, k), Some((format!("{k}!"), format!("means {k}"))));
        }
        for k in ["", "a", "w5zz", "zzz", "كت", "ي"] {
            assert_eq!(look(&mut f, k), None);
        }
    }

    #[test]
    fn one_key_for_the_ways_of_writing() {
        assert_eq!(key(" الكِتاب "), "كتاب");
        assert_eq!(key("سيارة"), "سياره");
        assert_eq!(key("Good  Morning"), "good morning");
        assert_eq!(key("الف"), "الف");
    }
}
