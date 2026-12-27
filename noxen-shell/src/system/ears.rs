//! Lily's hearing: one sentence from the microphone, written out by
//! noxen-ears (apps/ears, whisper.cpp) on the tablet itself. Nothing is sent
//! anywhere and nothing waits in memory: the program starts when her button
//! is touched and is gone with the answer (about 145 MB for two seconds on
//! the SM-T585). The sound is never written to a file.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

const RATE: usize = 16000;
/// a tenth of a second
const PIECE: usize = RATE / 10;

/// The model and the program: the system's own, or the user's
pub fn model() -> Option<std::path::PathBuf> {
    let home = crate::files::home().join(".local/share/noxen/lily/ears.bin");
    [std::path::PathBuf::from("/usr/share/noxen/ears.bin"), home].into_iter().find(|p| p.is_file())
}

fn program() -> Option<&'static str> {
    ["/usr/bin/noxen-ears", "/usr/libexec/noxen/noxen-ears"].into_iter().find(|p| std::path::Path::new(p).is_file())
}

pub fn ready() -> bool {
    model().is_some() && program().is_some()
}

/// How loud a piece is, 0 to 1
fn loud(p: &[i16]) -> f32 {
    if p.is_empty() {
        return 0.0;
    }
    let e: f64 = p.iter().map(|x| (*x as f64 / 32768.0).powi(2)).sum::<f64>() / p.len() as f64;
    e.sqrt() as f32
}

/// Decides when a sentence is over: the room's own noise is learned from its
/// quietest pieces, so a fan does not keep her listening
#[derive(Default)]
struct End {
    floor: f32,
    pieces: u32,
    spoke: u32,
    quiet: u32,
}

impl End {
    /// True when there is nothing more to wait for
    fn over(&mut self, l: f32) -> bool {
        self.pieces += 1;
        self.floor = if self.pieces == 1 { l } else if l < self.floor { l } else { self.floor * 1.01 };
        if l > (self.floor * 2.5).max(0.006) {
            self.spoke += 1;
            self.quiet = 0;
        } else {
            self.quiet += 1;
        }
        // nine tenths of a second of quiet after words, five seconds of
        // nothing at all, or twelve in all
        (self.spoke >= 2 && self.quiet >= 9) || (self.spoke < 2 && self.pieces >= 50) || self.pieces >= 120
    }
    fn words(&self) -> bool {
        self.spoke >= 2
    }
}

/// The model can say a sentence many times over: only the first is kept, and
/// what it writes for noises ("[Music]", "(wind)") is dropped
pub fn clean(t: &str) -> String {
    let mut out = String::new();
    let mut deep = 0;
    for c in t.chars() {
        match c {
            '[' | '(' | '*' if deep == 0 => deep = 1,
            ']' | ')' | '*' => deep = 0,
            _ if deep == 0 => out.push(c),
            _ => {}
        }
    }
    let mut seen: Vec<String> = Vec::new();
    // a full stop ends a sentence only before a space: "6.30" is a time
    let cut = out.replace(['!', '?', '؟', '\n'], ". ");
    for s in cut.split(". ") {
        let s = s.trim().trim_end_matches('.');
        let bare = |x: &str| x.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        if bare(s).is_empty() {
            continue;
        }
        if seen.iter().any(|x| bare(x) == bare(s)) {
            break;
        }
        seen.push(s.to_string());
    }
    // how it spells what is said to a tablet
    let mut t = seen.join(". ");
    for (a, b) in [("W-i-Fi", "Wi-Fi"), ("WIFI", "Wi-Fi"), ("طايمر", "تايمر"), ("تيمر", "تايمر"), ("يو تيوب", "يوتيوب")] {
        t = t.replace(a, b);
    }
    t
}

static TURN: AtomicU32 = AtomicU32::new(0);

/// Stop listening; what was heard so far is thrown away
pub fn stop() {
    TURN.fetch_add(1, Ordering::SeqCst);
}

/// What came of it
pub enum Heard {
    /// how loud it is now, while listening
    Level(f32),
    /// the sentence is over, the words are being worked out
    Working,
    Words(String),
    /// nothing was said
    Nothing,
    /// the microphone or the program did not work
    Failed,
}

/// Listens on its own thread. `tell` is called there
pub fn listen(ar: bool, tell: impl Fn(Heard) + Send + 'static) {
    let me = TURN.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        let end = hear(ar, me, &tell);
        if TURN.load(Ordering::SeqCst) == me {
            tell(end);
        }
    });
}

fn hear(ar: bool, me: u32, tell: &dyn Fn(Heard)) -> Heard {
    let here = || TURN.load(Ordering::SeqCst) == me;
    let (Some(model), Some(prog)) = (model(), program()) else { return Heard::Failed };
    let rate = RATE.to_string();
    let Ok(mut mic) = Command::new("arecord").args(["-q", "-t", "raw", "-f", "S16_LE", "-c", "1", "-r", &rate]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else {
        return Heard::Failed;
    };
    let mut all: Vec<u8> = Vec::with_capacity(RATE * 2 * 6);
    let mut end = End::default();
    let mut b = vec![0u8; PIECE * 2];
    if let Some(mut out) = mic.stdout.take() {
        while here() && out.read_exact(&mut b).is_ok() {
            let p: Vec<i16> = b.chunks_exact(2).map(|x| i16::from_le_bytes([x[0], x[1]])).collect();
            all.extend_from_slice(&b);
            let l = loud(&p);
            tell(Heard::Level((l * 12.0).min(1.0)));
            if end.over(l) {
                break;
            }
        }
    }
    let _ = mic.kill();
    let _ = mic.wait();
    if !here() || (!end.words() && !all.is_empty()) {
        return Heard::Nothing;
    }
    if all.is_empty() {
        return Heard::Failed;
    }
    tell(Heard::Working);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).to_string();
    let Ok(mut c) = Command::new(prog).arg(model).arg(if ar { "ar" } else { "en" }).arg(threads).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else {
        return Heard::Failed;
    };
    // after the interface on the processor, not beside it
    crate::ctl_wl::usual_place_one(c.id());
    if let Some(mut i) = c.stdin.take() {
        let _ = i.write_all(&all);
    }
    let Ok(o) = c.wait_with_output() else { return Heard::Failed };
    // 3 and 4: too short, or silence
    match o.status.code() {
        Some(0) => {
            let t = String::from_utf8_lossy(&o.stdout).into_owned();
            let t = clean(t.split_once('\n').map_or("", |x| x.1));
            if t.is_empty() { Heard::Nothing } else { Heard::Words(t) }
        }
        Some(3 | 4) => Heard::Nothing,
        _ => Heard::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sentence_said_again_and_again_is_kept_once() {
        assert_eq!(clean(" Open YouTube. Open YouTube. Open You"), "Open YouTube");
        assert_eq!(clean("افتح الكاميرا."), "افتح الكاميرا");
        assert_eq!(clean("[Music]"), "");
        assert_eq!(clean("(wind) Turn it up!"), "Turn it up");
        assert_eq!(clean("Wake me at 6.30"), "Wake me at 6.30");
        assert_eq!(clean(" Turn off the W-i-Fi."), "Turn off the Wi-Fi");
        assert_eq!(clean("طايمر خمس دقايق."), "تايمر خمس دقايق");
    }

    #[test]
    fn she_stops_after_the_words() {
        let mut e = End::default();
        let n = [0.002f32; 5].into_iter().chain([0.08; 12]).chain([0.003; 30]).take_while(|l| !e.over(*l)).count();
        assert!(e.words());
        assert_eq!(n, 5 + 12 + 8);
    }

    #[test]
    fn a_noisy_room_is_not_speech() {
        let mut e = End::default();
        let n = [0.03f32; 200].into_iter().take_while(|l| !e.over(*l)).count();
        assert!(!e.words());
        assert_eq!(n, 49);
    }
}
