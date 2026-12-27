//! Lily: the assistant. She understands Egyptian Arabic and English
//! commands with rules, on the tablet: no model in memory, no service that
//! waits, no network. She answers in the language she was asked in, on the
//! screen and with the voice that is already installed (espeak-ng), which
//! runs only while she speaks.

use slint::{ComponentHandle, SharedString};

use crate::controller::{self, model, shared, ui_handle};
use crate::{AppWindow, Audio, Clock, LilyG, Nx, Shell, Sys, Tube, WebG};

/// What was asked for
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Hello,
    Thanks,
    Who,
    Help,
    Sum(String),
    /// seconds
    Timer(u32),
    TimerStop,
    Alarm(u32, u32),
    /// a switch, and on or off when it was said
    Switch(&'static str, Option<bool>),
    /// 0 to 100
    Bright(Amount),
    Volume(Amount),
    Note(String),
    Act(&'static str),
    Page(&'static str),
    Song(&'static str),
    Tube(String),
    Web(String),
    Time,
    Date,
    Battery,
    Weather,
    Memory,
    App(String),
    /// the day in a few words
    Morning,
    /// when this is said, do that: a routine by speech
    Teach(String, String),
    Forget(String),
    /// an app that is not there
    NoApp(String),
    /// a timer or an alarm without its time
    When(bool),
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Amount {
    To(u32),
    Up,
    Down,
}

pub fn arabic(t: &str) -> bool {
    t.chars().any(|c| ('\u{0621}'..='\u{064A}').contains(&c))
}

/// One way to write each letter: no vowel marks, one alef, plain digits
pub fn plain(t: &str) -> String {
    let mut o = String::with_capacity(t.len());
    for c in t.chars() {
        match c {
            '\u{064B}'..='\u{065F}' | '\u{0640}' | '\u{0670}' => {}
            'أ' | 'إ' | 'آ' | 'ٱ' => o.push('ا'),
            'ة' => o.push('ه'),
            'ى' => o.push('ي'),
            '٠'..='٩' => o.push((b'0' + (c as u32 - '٠' as u32) as u8) as char),
            '؟' | '?' | '!' | '،' | ',' | '؛' | ';' | '"' => o.push(' '),
            c => o.extend(c.to_lowercase()),
        }
    }
    o.split_whitespace().collect::<Vec<_>>().join(" ")
}

const NUM: &[(&str, u32)] = &[
    ("واحد", 1), ("واحده", 1), ("اتنين", 2), ("اثنين", 2), ("تلاته", 3), ("ثلاثه", 3), ("تلات", 3), ("ثلاث", 3), ("اربعه", 4), ("اربع", 4), ("خمسه", 5),
    ("خمس", 5), ("سته", 6), ("ست", 6), ("سبعه", 7), ("سبع", 7), ("تمانيه", 8), ("ثمانيه", 8), ("تمن", 8), ("تسعه", 9), ("تسع", 9), ("عشره", 10),
    ("عشر", 10), ("حداشر", 11), ("اتناشر", 12), ("تلتاشر", 13), ("اربعتاشر", 14), ("خمستاشر", 15), ("ربع", 15), ("تلت", 20), ("عشرين", 20), ("تلاتين", 30), ("ثلاثين", 30),
    ("اربعين", 40), ("خمسين", 50), ("ستين", 60), ("سبعين", 70), ("تمانين", 80), ("تسعين", 90), ("ميه", 100), ("one", 1), ("two", 2),
    ("three", 3), ("four", 4), ("five", 5), ("six", 6), ("seven", 7), ("eight", 8), ("nine", 9), ("ten", 10), ("eleven", 11), ("twelve", 12), ("thirteen", 13),
    ("fourteen", 14), ("fifteen", 15), ("sixteen", 16), ("seventeen", 17), ("eighteen", 18), ("nineteen", 19), ("quarter", 15), ("twenty", 20), ("thirty", 30), ("forty", 40), ("fifty", 50),
    ("sixty", 60), ("seventy", 70), ("eighty", 80), ("ninety", 90), ("hundred", 100), ("ساته", 6), ("سابعه", 7), ("تامنه", 8),
];

fn num(w: &str) -> Option<u32> {
    if let Ok(n) = w.trim_end_matches('%').parse() {
        return Some(n);
    }
    NUM.iter().find(|(n, _)| *n == w).map(|(_, v)| *v)
}

/// "5 دقايق", "ساعه ونص", "دقيقتين", "1 hour 20 minutes", in seconds
fn length(words: &[&str]) -> Option<u32> {
    let unit = |w: &str| -> Option<(u32, u32)> {
        Some(match w.strip_prefix('و').filter(|r| r.chars().count() > 2).unwrap_or(w) {
            "ثانيه" | "ثواني" | "ثوان" | "second" | "seconds" | "sec" => (1, 1),
            "ثانيتين" => (1, 2),
            "دقيقه" | "دقايق" | "دقائق" | "minute" | "minutes" | "min" | "mins" => (60, 1),
            "دقيقتين" => (60, 2),
            "ساعه" | "ساعات" | "hour" | "hours" => (3600, 1),
            "ساعتين" => (3600, 2),
            _ => return None,
        })
    };
    let (mut total, mut n, mut last, mut part) = (0u32, None::<u32>, 0u32, None::<u32>);
    for w in words {
        if let Some((u, times)) = unit(w) {
            total = total.saturating_add(match part.take() {
                // half an hour, a quarter of an hour
                Some(p) => u * p / 60,
                None => n.unwrap_or(times).saturating_mul(u),
            });
            (n, last) = (None, u);
            continue;
        }
        let bare = w.strip_prefix('و').filter(|r| r.chars().count() > 1).unwrap_or(w);
        let of = match bare {
            "نص" | "نصف" | "half" => Some(30),
            "ربع" | "quarter" => Some(15),
            "تلت" => Some(20),
            _ => None,
        };
        match of {
            // "ساعه ونص", "an hour and a half": of the last one
            Some(p) if last > 0 => {
                total += last * p / 60;
                last = 0;
            }
            Some(p) => part = Some(p),
            None => {
                if let Some(v) = num(bare) {
                    n = Some(n.map_or(v, |b| if b < v && b < 10 && v % 10 == 0 { b + v } else if v < 10 && b % 10 == 0 { b + v } else { v }));
                }
            }
        }
    }
    (total > 0 && total <= 86_399).then_some(total)
}

/// "7", "7:30", "سبعه ونص", "8 الا ربع", with morning or evening. Without
/// either: the next time the clock shows it
fn clock(words: &[&str], now: (u32, u32)) -> Option<(u32, u32)> {
    let (mut h, mut m, mut less, mut half) = (None::<u32>, 0i32, false, None::<bool>);
    for w in words {
        // 6:30, or 6.30 as the microphone writes it
        if let Some((a, b)) = w.split_once([':', '.']) {
            if let (Ok(a), Ok(b)) = (a.parse(), b.trim_end_matches(|c: char| c.is_alphabetic()).parse::<i32>()) {
                (h, m) = (Some(a), b);
                half = if w.ends_with("am") { Some(false) } else if w.ends_with("pm") { Some(true) } else { half };
                continue;
            }
        }
        let bare = w.strip_prefix('و').filter(|r| r.chars().count() > 1 && *w != "واحد" && *w != "واحده").unwrap_or(w);
        match bare {
            "الصبح" | "صباحا" | "الفجر" | "am" | "morning" | "a.m." => half = Some(false),
            "بالليل" | "مساء" | "المغرب" | "العشا" | "العصر" | "الضهر" | "الظهر" | "pm" | "evening" | "night" | "afternoon" | "p.m." => half = Some(true),
            "الا" | "to" => less = true,
            "نص" | "half" => m += 30,
            _ => {
                let t = bare.strip_prefix("ال").filter(|r| r.chars().count() > 2).unwrap_or(bare);
                let t = t.strip_suffix("am").map(|r| (r, Some(false))).or_else(|| t.strip_suffix("pm").map(|r| (r, Some(true)))).unwrap_or((t, None));
                if let Some(v) = num(t.0) {
                    half = t.1.or(half);
                    if h.is_none() {
                        h = Some(v);
                    } else {
                        m += if less { -(v as i32) } else { v as i32 };
                    }
                }
            }
        }
    }
    let h = h.filter(|h| *h < 24)?;
    if !(-59..60).contains(&m) {
        return None;
    }
    let mut at = (h * 60) as i32 + m;
    if h <= 12 {
        let base = ((h % 12) * 60) as i32 + m;
        at = match half {
            Some(false) => base,
            Some(true) => base + 720,
            None => {
                let now = (now.0 * 60 + now.1) as i32;
                let after = |t: i32| (t - now - 1).rem_euclid(1440);
                if after(base) <= after(base + 720) { base } else { base + 720 }
            }
        };
    }
    let at = at.rem_euclid(1440) as u32;
    Some((at / 60, at % 60))
}

/// The Arabic names of the apps, and the short English ones
const NAMES: &[(&str, &str)] = &[
    ("كاميرا", "camera"), ("الكاميرا", "camera"), ("ملفات", "files"), ("الملفات", "files"), ("اعدادات", "settings"), ("الاعدادات", "settings"), ("السيتنج", "settings"),
    ("ستينج", "settings"), ("الضبط", "settings"), ("يوتيوب", "tube"), ("اليوتيوب", "tube"), ("youtube", "tube"), ("خرايط", "maps"), ("الخرايط", "maps"), ("خريطه", "maps"),
    ("الخريطه", "maps"), ("حاسبه", "calculator"), ("الحاسبه", "calculator"), ("اله حاسبه", "calculator"), ("الاله الحاسبه", "calculator"), ("تقويم", "calendar"), ("التقويم", "calendar"),
    ("النتيجه", "calendar"), ("ملاحظات", "notes"), ("الملاحظات", "notes"), ("ساعه", "clock"), ("الساعه", "clock"), ("طقس", "weather"), ("الطقس", "weather"), ("موسيقي", "music"),
    ("الموسيقي", "music"), ("اغاني", "music"), ("الاغاني", "music"), ("راديو", "radio"), ("الراديو", "radio"), ("متجر", "store"), ("المتجر", "store"), ("استور", "store"),
    ("الاستور", "store"), ("متصفح", "browser"), ("المتصفح", "browser"), ("النت", "browser"), ("ايميل", "mail"), ("الايميل", "mail"), ("بريد", "mail"), ("البريد", "mail"),
    ("صور", "photos"), ("الصور", "photos"), ("المعرض", "photos"), ("gallery", "photos"), ("واتس", "whatsapp"), ("واتساب", "whatsapp"), ("الواتس", "whatsapp"), ("الواتساب", "whatsapp"),
    ("فيس", "facebook"), ("الفيس", "facebook"), ("فيسبوك", "facebook"), ("انستا", "instagram"), ("الانستا", "instagram"), ("انستجرام", "instagram"), ("تليجرام", "telegram"),
    ("التليجرام", "telegram"), ("تيك توك", "tiktok"), ("بينترست", "pinterest"),
];

/// The app of a name: the shell's own, or the one whose name says it
fn app_of(name: &str, apps: &[(String, String)]) -> Option<String> {
    let q = name.trim();
    if q.is_empty() {
        return None;
    }
    let q = NAMES.iter().find(|(n, _)| *n == q).map_or(q, |(_, id)| *id);
    if let Some(a) = apps.iter().find(|(id, _)| id == q) {
        return Some(a.0.clone());
    }
    let names: Vec<(&String, String)> = apps.iter().map(|(id, n)| (id, plain(n))).collect();
    names
        .iter()
        .find(|(_, n)| n == q)
        .or_else(|| names.iter().find(|(_, n)| q.chars().count() >= 3 && n.starts_with(q)))
        .or_else(|| names.iter().find(|(_, n)| q.chars().count() >= 4 && n.split(' ').any(|w| w == q)))
        .map(|(id, _)| (*id).clone())
}

/// What follows the first of these that starts a word
fn after<'a>(t: &'a str, starts: &[&str]) -> Option<&'a str> {
    starts.iter().find_map(|s| t.strip_prefix(s).filter(|r| r.is_empty() || r.starts_with(' ')).map(str::trim))
}

fn sum_of(t: &str) -> Option<String> {
    let mut o = String::new();
    for w in t.split_whitespace() {
        let s = match w {
            "احسب" | "احسبلي" | "كام" | "يساوي" | "بكام" | "what" | "is" | "what's" | "calculate" | "=" | "حاصل" => continue,
            "زائد" | "زايد" | "+" | "plus" => "+",
            "ناقص" | "-" | "minus" => "-",
            "في" | "ضرب" | "x" | "×" | "times" | "*" => "*",
            "علي" | "قسمه" | "÷" | "over" | "/" => "/",
            "divided" => "/",
            "by" => continue,
            w => match num(w) {
                Some(n) => {
                    o.push_str(&n.to_string());
                    continue;
                }
                None => w,
            },
        };
        o.push_str(s);
    }
    crate::command::sum(&o)
}

/// Her name and the polite words around a request
fn bare(t: &str) -> &str {
    let mut t = t;
    loop {
        let was = t;
        for s in ["يا لي لي", "يالي لي", "لي لي", "ليلي", "hey lily", "hi lily", "ok lily", "lily", "لو سمحتي", "لو سمحت", "من فضلك", "ممكن", "عايز", "عايزه", "please", "can you", "could you"] {
            if let Some(r) = after(t, &[s]) {
                t = r;
            }
        }
        for s in ["لو سمحتي", "لو سمحت", "من فضلك", "please", "يا لي لي"] {
            if let Some(r) = t.strip_suffix(s).filter(|r| r.ends_with(' ')) {
                t = r.trim();
            }
        }
        if t == was {
            return t;
        }
    }
}

pub fn understand(text: &str, apps: &[(String, String)], now: (u32, u32)) -> Ask {
    let all = plain(text);
    let t = bare(&all);
    let w: Vec<&str> = t.split(' ').filter(|w| !w.is_empty()).collect();
    let has = |l: &[&str]| l.iter().any(|x| if x.contains(' ') { t.contains(x) } else { w.contains(x) });
    if let Some(a) = teach(text) {
        return a;
    }
    if let Some(n) = after(t, &["انسي روتين", "انسى روتين", "امسحي روتين", "امسح روتين", "forget the routine", "forget routine"]).filter(|n| !n.is_empty()) {
        return Ask::Forget(n.to_string());
    }
    if has(&["صباح الخير", "good morning", "ملخص اليوم", "ملخص النهارده", "يومي عامل ايه", "my day", "عندي ايه النهارده"]) {
        return Ask::Morning;
    }
    if w.is_empty() || (w.len() <= 3 && has(&["hello", "hi", "hey", "اهلا", "هاي", "ازيك", "سلام", "السلام", "صباح", "مساء"])) {
        return Ask::Hello;
    }
    if has(&["شكرا", "thanks", "thank", "تسلمي", "متشكر"]) {
        return Ask::Thanks;
    }
    if has(&["انتي مين", "انت مين", "اسمك", "who are you", "your name"]) {
        return Ask::Who;
    }
    if has(&["مساعده", "help", "بتعرفي", "تقدري تعملي", "what can you do", "ساعديني"]) {
        return Ask::Help;
    }
    // a note keeps its words as they were written: before all the others
    let mut raw = text.trim();
    for k in ["اكتب ملاحظة", "اكتبي ملاحظة", "اكتب ملاحظه", "اكتبي ملاحظه", "سجلي ملاحظة", "سجل ملاحظة", "ملاحظة", "take a note", "make a note", "write a note", "note"] {
        if let Some(i) = raw.to_lowercase().find(k).filter(|i| *i == 0 || plain(&raw[..*i]).split(' ').all(|_| bare(&plain(&raw[..*i])).is_empty())) {
            // the lower-case text can only differ in length outside these two languages
            raw = raw.get(i + k.len()..).unwrap_or("").trim_start_matches([':', ' ']);
            return if raw.is_empty() { Ask::Act("note") } else { Ask::Note(raw.to_string()) };
        }
    }
    if let Some(s) = sum_of(t) {
        return Ask::Sum(s);
    }
    let off = has(&["اقفل", "اقفلي", "قفل", "اطفي", "طفي", "الغي", "شيل", "off", "disable", "stop", "وقف", "وقفي", "cancel"]);
    let on = has(&["افتح", "افتحي", "شغل", "شغلي", "نور", "نوري", "on", "enable", "turn on", "start"]);
    let to = if off { Some(false) } else if on { Some(true) } else { None };
    if has(&["تايمر", "التايمر", "موقت", "الموقت", "مؤقت", "timer", "countdown"]) {
        return if off { Ask::TimerStop } else { length(&w).map_or(Ask::When(false), Ask::Timer) };
    }
    if has(&["منبه", "المنبه", "صحيني", "alarm", "wake"]) {
        return clock(&w, now).map_or(Ask::When(true), |(h, m)| Ask::Alarm(h, m));
    }
    // more, less or a number: light and sound
    let level = w.iter().find_map(|x| num(x)).filter(|n| *n <= 100);
    let amount = level.map(Amount::To).or_else(|| {
        if has(&["علي", "عليي", "زود", "زودي", "ارفع", "ارفعي", "up", "louder", "brighter", "increase", "raise"]) {
            Some(Amount::Up)
        } else if has(&["وطي", "قلل", "قللي", "نزل", "نزلي", "down", "quieter", "dimmer", "decrease", "lower"]) {
            Some(Amount::Down)
        } else {
            None
        }
    });
    if has(&["الاضاءه", "اضاءه", "السطوع", "سطوع", "النور", "brightness", "brighter", "dimmer"]) {
        if let Some(a) = amount {
            return Ask::Bright(a);
        }
    }
    if has(&["الصوت", "صوت", "volume", "sound", "louder", "quieter"]) {
        if let Some(a) = amount {
            return Ask::Volume(a);
        }
        if off || has(&["اكتم", "اكتمي", "mute"]) {
            return Ask::Volume(Amount::To(0));
        }
    }
    const SWITCHES: [(&str, &[&str]); 11] = [
        ("wifi", &["واي فاي", "الواي فاي", "وايفاي", "الوايفاي", "wifi", "wi-fi"]),
        ("bt", &["بلوتوث", "البلوتوث", "bluetooth"]),
        ("torcia", &["كشاف", "الكشاف", "flashlight", "torch"]),
        ("airplane", &["طيران", "الطيران", "airplane", "flight mode"]),
        ("dati", &["بيانات", "الداتا", "داتا", "mobile data"]),
        ("eco", &["توفير البطاريه", "توفير الطاقه", "battery saver"]),
        ("night", &["الاضاءه الليليه", "فلتر", "night light"]),
        ("dark", &["الوضع الغامق", "الوضع الداكن", "الوضع الليلي", "غامق", "dark mode", "dark theme"]),
        ("dnd", &["عدم الازعاج", "الازعاج", "do not disturb"]),
        ("rot", &["الدوران التلقائي", "التدوير", "auto rotate", "auto-rotate", "rotation"]),
        ("gps", &["الموقع", "gps", "location"]),
    ];
    if let Some((id, _)) = SWITCHES.iter().find(|(_, n)| has(n)) {
        return Ask::Switch(id, to);
    }
    if has(&["سكرين شوت", "سكرين", "صوري الشاشه", "لقطه", "screenshot"]) {
        return Ask::Act("shot");
    }
    if has(&["اقفل الشاشه", "اطفي الشاشه", "نامي", "lock the screen", "screen off", "lock the tablet"]) {
        return Ask::Act("sleep");
    }
    if has(&["الشاشه الرئيسيه", "الهوم", "go home", "home screen"]) {
        return Ask::Act("home");
    }
    if has(&["نضف الرام", "نضفي الرام", "فضي الرام", "نضف", "نضفي", "free memory", "clean memory", "clean ram"]) {
        return Ask::Act("clean");
    }
    if has(&["الاشعارات", "notifications"]) {
        return Ask::Act("notifs");
    }
    // a video by its words: "شغل عمرو دياب علي يوتيوب"
    let tube = |s: &str| s.split(' ').any(|x| matches!(x, "يوتيوب" | "اليوتيوب" | "youtube"));
    if tube(t) && w.len() > 2 {
        let words: Vec<&str> = w
            .iter()
            .copied()
            .filter(|x| !matches!(*x, "يوتيوب" | "اليوتيوب" | "youtube" | "علي" | "في" | "on" | "for" | "افتح" | "افتحي" | "شغل" | "شغلي" | "دور" | "دوري" | "ابحث" | "ابحثي" | "عن" | "play" | "search" | "open" | "هاتي" | "هات"))
            .collect();
        if !words.is_empty() {
            return Ask::Tube(words.join(" "));
        }
    }
    if let Some(q) = after(t, &["ابحث عن", "ابحثي عن", "ابحث علي", "دور علي", "دوري علي", "سيرش علي", "search for", "search", "google", "look up"]).filter(|q| !q.is_empty()) {
        return Ask::Web(q.to_string());
    }
    if has(&["اللي بعدها", "الاغنيه الجايه", "next song", "next track", "skip"]) {
        return Ask::Song("next");
    }
    if has(&["اللي قبلها", "previous song", "previous track"]) {
        return Ask::Song("prev");
    }
    if has(&["وقف الاغنيه", "وقفي الاغنيه", "كمل الاغنيه", "كملي الاغنيه", "pause", "resume", "وقف الموسيقي", "وقفي الموسيقي"]) {
        return Ask::Song("play");
    }
    let opens = after(t, &["افتح لي", "افتحلي", "افتحيلي", "افتح", "افتحي", "شغل", "شغلي", "open the", "open", "launch", "start", "run", "روح علي", "روحي علي", "go to"]);
    if opens.is_none() {
        if has(&["الساعه كام", "كام الساعه", "what time", "the time", "الوقت"]) {
            return Ask::Time;
        }
        if has(&["النهارده ايه", "تاريخ", "التاريخ", "what day", "the date", "date"]) {
            return Ask::Date;
        }
        if has(&["بطاريه", "البطاريه", "الشحن", "battery"]) {
            return Ask::Battery;
        }
        if has(&["الجو", "طقس", "الطقس", "الحراره", "weather", "temperature"]) {
            return Ask::Weather;
        }
        if has(&["الرام", "رام", "memory", "ram"]) {
            return Ask::Memory;
        }
    }
    if let Some(q) = opens.filter(|q| !q.is_empty()) {
        let q = q.strip_prefix("برنامج ").or_else(|| q.strip_prefix("تطبيق ")).unwrap_or(q);
        if let Some(id) = app_of(q, apps) {
            return Ask::App(id);
        }
        const PAGES: [(&str, &[&str]); 6] = [
            ("battery", &["البطاريه", "battery settings"]),
            ("storage", &["التخزين", "المساحه", "storage"]),
            ("display", &["الشاشه", "display"]),
            ("sound", &["الصوت", "sound"]),
            ("style", &["الخلفيات", "الخلفيه", "wallpaper", "wallpapers"]),
            ("update", &["التحديثات", "التحديث", "updates", "update"]),
        ];
        if let Some((p, _)) = PAGES.iter().find(|(_, n)| n.contains(&q)) {
            return Ask::Page(p);
        }
        return Ask::NoApp(q.to_string());
    }
    // the name alone
    app_of(t, apps).map_or(Ask::Unknown, Ask::App)
}

/// Words that begin an order: "و" stuck to one of them begins the next
const VERBS: [&str; 44] = [
    "افتح", "افتحي", "اقفل", "اقفلي", "شغل", "شغلي", "طفي", "اطفي", "وطي", "علي", "زود", "زودي", "قلل", "قللي", "خلي", "نور", "نوري", "اكتب", "اكتبي", "سجل", "سجلي", "دور", "دوري", "ابحث", "ابحثي", "صحيني", "ظبط", "ظبطي", "اعمل", "اعملي", "نضف", "نضفي", "وقف", "وقفي", "اكتم", "اكتمي", "روح", "روحي", "هات", "هاتي", "قولي", "قوليلي", "تايمر", "منبه",
];

/// Several orders in one sentence, each as it was said. It is cut only where
/// both sides are understood: "bread and milk" in a note stays whole
pub fn orders(text: &str, apps: &[(String, String)], now: (u32, u32)) -> Vec<String> {
    cut(text.trim(), apps, now, 0).unwrap_or_else(|| vec![text.trim().to_string()])
}

fn cut(text: &str, apps: &[(String, String)], now: (u32, u32), deep: u32) -> Option<Vec<String>> {
    let clear = |t: &str| !matches!(understand(t, apps, now), Ask::Unknown | Ask::NoApp(_) | Ask::When(_)) && !bare(&plain(t)).is_empty();
    let words: Vec<&str> = text.split_whitespace().collect();
    if deep < 5 {
        for i in 1..words.len() {
            let w = plain(words[i]);
            let two = words.get(i + 1).map(|x| plain(x)).unwrap_or_default();
            // where the next order begins, counted in words, and its first one
            let (at, first) = match w.as_str() {
                "وبعدين" | "بعدين" | "ثم" | "then" => (i + 1, None),
                "وبعد" if matches!(two.as_str(), "كده" | "كدا") => (i + 2, None),
                "and" => (if two == "then" { i + 2 } else { i + 1 }, None),
                _ => match w.strip_prefix('و').filter(|r| VERBS.contains(r)) {
                    Some(_) => (i, words[i].strip_prefix('و')),
                    None if words[i - 1].ends_with(['،', ',', '.']) => (i, None),
                    None => continue,
                },
            };
            if at >= words.len() {
                continue;
            }
            let left = words[..i].join(" ");
            let mut right = words[at..].join(" ");
            if let Some(f) = first {
                right = std::iter::once(f).chain(words[at + 1..].iter().copied()).collect::<Vec<_>>().join(" ");
            }
            // what takes all the words after it is not cut
            if matches!(understand(&left, apps, now), Ask::Note(_) | Ask::Web(_) | Ask::Tube(_) | Ask::Teach(..)) || !clear(&left) {
                continue;
            }
            if let Some(mut rest) = cut(&right, apps, now, deep + 1) {
                rest.insert(0, left);
                return Some(rest);
            }
        }
    }
    clear(text).then(|| vec![text.to_string()])
}

/// "لما أقول تصبحي على خير اقفل الواي فاي ووطي الصوت", "when I say movie time, ..."
/// The name ends at a comma, at "اعملي", or where an order begins
fn teach(text: &str) -> Option<Ask> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let p: Vec<String> = words.iter().map(|w| plain(w).trim_end_matches(':').to_string()).collect();
    let is = |i: usize, l: &[&str]| p.get(i).is_some_and(|w| l.contains(&w.as_str()));
    let start = (0..p.len().min(4)).find_map(|i| {
        if is(i, &["لما", "كل"]) && is(i + 1, &["اقول", "اقولك"]) {
            Some(i + 2)
        } else if is(i, &["when"]) && is(i + 1, &["i"]) && is(i + 2, &["say"]) {
            Some(i + 3)
        } else {
            None
        }
    })?;
    let begins = |i: usize| VERBS.contains(&p[i].as_str()) || is(i, &["open", "turn", "set", "play", "mute", "do", "start"]);
    let comma = (start..words.len()).find(|i| words[*i].ends_with(['،', ',', ':']));
    let end = comma.map(|i| i + 1).or_else(|| (start + 1..words.len()).find(|i| begins(*i)))?;
    let name = plain(&words[start..end].join(" "));
    let mut from = end;
    // "do this:" is not an order of its own
    if from + 1 < words.len() && (is(from, &["اعملي", "اعمل", "do"])) {
        from += 1;
    }
    let what = words[from..].join(" ");
    (!name.is_empty() && !what.is_empty()).then_some(Ask::Teach(name, what))
}

/// The routines kept: name, tab, orders; one a line
pub fn taught(list: &str) -> Vec<(String, String)> {
    list.lines().filter_map(|l| l.split_once('\t')).map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

fn keep(list: &[(String, String)]) -> String {
    list.iter().map(|(a, b)| format!("{a}\t{}", b.replace(['\n', '\t'], " "))).collect::<Vec<_>>().join("\n")
}

// ---------- Doing it ----------

/// The marks help the voice; on the screen they are too much
fn shown(t: &str) -> String {
    t.chars().filter(|c| !matches!(c, '\u{064B}'..='\u{0652}')).collect()
}

fn say(ar: bool, a: &str, e: &str) -> String {
    if ar { a.into() } else { e.into() }
}

fn is_on(id: &str) -> Option<bool> {
    let st = shared()?;
    let s = st.try_borrow().ok()?;
    s.toggles.iter().find(|t| t.id == id).map(|t| t.on)
}

fn moved(now: f32, a: Amount) -> f32 {
    match a {
        Amount::To(n) => n as f32 / 100.0,
        Amount::Up => now + 0.2,
        Amount::Down => now - 0.2,
    }
    .clamp(0.0, 1.0)
}

fn length_text(s: u32, ar: bool) -> String {
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    let mut v = Vec::new();
    for (n, a, many, e) in [(h, "ساعة", "ساعات", "hour"), (m, "دقيقة", "دقايق", "minute"), (s, "ثانية", "ثواني", "second")] {
        if n > 0 {
            v.push(if ar { format!("{n} {}", if (3..=10).contains(&n) { many } else { a }) } else { format!("{n} {e}{}", if n == 1 { "" } else { "s" }) });
        }
    }
    v.join(if ar { " و" } else { " " })
}

/// Does it; the answer, and whether her card leaves (something opened)
fn answer(ui: &AppWindow, ask: Ask, ar: bool) -> (String, bool) {
    let sys = ui.global::<Sys>();
    match ask {
        Ask::Hello => (say(ar, "أهلًا، أنا لي لي. أعملك إيه؟", "Hi, I'm Lily. What can I do?"), false),
        Ask::Thanks => (say(ar, "العفو، تحت أمرك", "You're welcome"), false),
        Ask::Who => (say(ar, "أنا لي لي، مساعدة نوكسن. شغّالة على التابلت نفسه من غير نت", "I'm Lily, NOXEN's assistant. I work on this tablet, without the internet"), false),
        Ask::Help => (
            say(
                ar,
                "أفتح البرامج، وأظبط منبّه أو تايمر، وأتحكم في الواي فاي والإضاءة والصوت، وأكتب ملاحظة، وأحسب، وأدوّر على يوتيوب والنت",
                "I open apps, set alarms and timers, switch Wi-Fi, light and sound, write notes, do sums, and search YouTube and the web",
            ),
            false,
        ),
        Ask::Sum(s) => (say(ar, &format!("الناتج {s}"), &format!("That's {s}")), false),
        Ask::Timer(s) => {
            let c = ui.global::<Clock>();
            c.set_timer_input(format!("{:02}{:02}{:02}", s / 3600, s / 60 % 60, s % 60).into());
            c.invoke_timer_start();
            let l = length_text(s, ar);
            (say(ar, &format!("بدأت التايمر: {l}"), &format!("Timer started: {l}")), false)
        }
        Ask::TimerStop => {
            ui.global::<Clock>().invoke_timer_reset();
            (say(ar, "وقّفت التايمر", "Timer stopped"), false)
        }
        Ask::Alarm(h, m) => {
            ui.global::<Clock>().invoke_alarm_add(h as i32, m as i32, "".into());
            let (h12, late) = ((h + 11) % 12 + 1, h >= 12);
            (say(ar, &format!("ظبطت المنبّه الساعة {h12}:{m:02} {}", if late { "مساءً" } else { "الصبح" }), &format!("Alarm set for {h12}:{m:02} {}", if late { "PM" } else { "AM" })), false)
        }
        Ask::Switch(id, to) => {
            let was = is_on(id);
            let want = to.unwrap_or(!was.unwrap_or(false));
            if was == Some(want) {
                return (say(ar, if want { "هو شغّال أصلًا" } else { "هو مقفول أصلًا" }, if want { "It's on already" } else { "It's off already" }), false);
            }
            sys.invoke_toggle(id.into());
            // some ask first (Wi-Fi during a call), or have nothing to switch:
            // what it is now, not what was wanted
            match is_on(id) {
                Some(now) if now == want => (say(ar, if want { "تمام، شغّلته" } else { "تمام، قفلته" }, if want { "Done, it's on" } else { "Done, it's off" }), false),
                _ => (say(ar, "طلبت تغييره", "I asked for the change"), false),
            }
        }
        Ask::Bright(a) => {
            let v = moved(sys.get_brightness(), a).max(0.02);
            sys.set_brightness(v);
            sys.invoke_brightness_changed(v);
            (say(ar, &format!("الإضاءة {}٪", (v * 100.0).round()), &format!("Brightness {}%", (v * 100.0).round())), false)
        }
        Ask::Volume(a) => {
            let v = moved(sys.get_media_volume(), a);
            sys.set_media_volume(v);
            sys.invoke_media_volume_changed(v);
            (say(ar, &format!("الصوت {}٪", (v * 100.0).round()), &format!("Volume {}%", (v * 100.0).round())), false)
        }
        Ask::Note(t) => {
            let title: String = t.split_whitespace().take(5).collect::<Vec<_>>().join(" ");
            ui.global::<crate::Notes>().invoke_save(-1, title.into(), t.into());
            (say(ar, "كتبت الملاحظة", "Note saved"), false)
        }
        Ask::Act(id) => {
            crate::nx::run(id);
            (say(ar, "حاضر", "OK"), true)
        }
        Ask::Page(p) => {
            crate::nx::open_settings(p);
            (say(ar, "حاضر", "OK"), true)
        }
        Ask::Song(what) => {
            let a = ui.global::<Audio>();
            match what {
                "next" => a.invoke_next(),
                "prev" => a.invoke_prev(),
                _ => a.invoke_toggle(),
            }
            (say(ar, "حاضر", "OK"), false)
        }
        Ask::Tube(q) => {
            crate::nx::open_app(ui, "tube");
            ui.global::<Tube>().invoke_search(q.as_str().into());
            (say(ar, &format!("بدوّر على {q}"), &format!("Looking for {q}")), true)
        }
        Ask::Web(q) => {
            crate::nx::open_app(ui, "browser");
            // the engine is a program of its own: it takes a word once it is up
            let w = ui.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(1800), move || {
                if let Some(ui) = w.upgrade().filter(|ui| ui.global::<Shell>().get_app_id() == "browser") {
                    ui.global::<WebG>().invoke_go(q.as_str().into());
                }
            });
            (say(ar, "بدوّر على النت", "Searching the web"), true)
        }
        Ask::Time => {
            let n = chrono::Local::now();
            let t = n.format("%-I:%M").to_string();
            let late = chrono::Timelike::hour(&n) >= 12;
            (say(ar, &format!("الساعة {t} {}", if late { "مساءً" } else { "الصبح" }), &format!("It's {t} {}", if late { "PM" } else { "AM" })), false)
        }
        Ask::Date => {
            let n = chrono::Local::now();
            const D: [&str; 7] = ["الاتنين", "التلات", "الأربع", "الخميس", "الجمعة", "السبت", "الحد"];
            const M: [&str; 12] = ["يناير", "فبراير", "مارس", "أبريل", "مايو", "يونيو", "يوليو", "أغسطس", "سبتمبر", "أكتوبر", "نوفمبر", "ديسمبر"];
            let (wd, d, m) = (chrono::Datelike::weekday(&n).num_days_from_monday() as usize, chrono::Datelike::day(&n), chrono::Datelike::month0(&n) as usize);
            (say(ar, &format!("النهارده {}، {d} {}", D[wd], M[m]), &n.format("It's %A, %-d %B").to_string()), false)
        }
        Ask::Battery => {
            let (b, c) = (sys.get_battery(), sys.get_charging());
            (say(ar, &format!("البطارية {b}٪{}", if c { " وبتشحن" } else { "" }), &format!("The battery is at {b}%{}", if c { ", charging" } else { "" })), false)
        }
        Ask::Weather => {
            let (t, c) = (sys.get_weather_temp(), sys.get_weather_city());
            if t.is_empty() {
                crate::nx::open_app(ui, "weather");
                return (say(ar, "بفتحلك الطقس", "Opening the weather"), true);
            }
            (say(ar, &format!("دلوقتي {t} في {c}"), &format!("It's {t} in {c}")), false)
        }
        Ask::Memory => {
            let kb = |k: &str| std::fs::read_to_string("/proc/meminfo").ok().and_then(|m| m.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())).unwrap_or(0);
            let (free, all) = (kb("MemAvailable:") / 1024, kb("MemTotal:") / 1024);
            (say(ar, &format!("فاضل {free} ميجا رام من {all}"), &format!("{free} MB of {all} MB are free")), false)
        }
        Ask::App(id) => {
            crate::nx::open_app(ui, &id);
            (say(ar, "حاضر", "OK"), true)
        }
        Ask::Morning => (morning(ui, ar), false),
        Ask::Teach(name, what) => {
            let mut l = taught(&crate::plus::pref("lily_taught").unwrap_or_default());
            l.retain(|x| x.0 != name);
            l.push((name.clone(), what));
            // twenty are plenty
            if l.len() > 20 {
                l.remove(0);
            }
            controller::remember("lily_taught", keep(&l));
            (say(ar, &format!("حفظتها. قولي «{name}» وهعملهم"), &format!("Got it. Say \"{name}\" and I'll do them")), false)
        }
        Ask::Forget(name) => {
            let mut l = taught(&crate::plus::pref("lily_taught").unwrap_or_default());
            let n = l.len();
            l.retain(|x| x.0 != name);
            if l.len() == n {
                return (say(ar, &format!("مفيش روتين اسمه {name}"), &format!("There is no routine called {name}")), false);
            }
            controller::remember("lily_taught", keep(&l));
            (say(ar, "نسيته", "Forgotten"), false)
        }
        Ask::NoApp(n) => (say(ar, &format!("مش لاقية برنامج اسمه {n}"), &format!("I can't find an app called {n}")), false),
        Ask::When(alarm) => (if alarm { say(ar, "المنبّه الساعة كام؟", "At what time?") } else { say(ar, "التايمر قد إيه؟", "For how long?") }, false),
        Ask::Unknown => (say(ar, "مافهمتش دي. اكتب «مساعدة» وهوريك بعمل إيه", "I didn't get that. Say \"help\" to see what I do"), false),
    }
}

/// The day: the time, the weather, the battery, the next alarm, what is planned
fn morning(ui: &AppWindow, ar: bool) -> String {
    let sys = ui.global::<Sys>();
    let mut v = vec![match (ar, chrono::Timelike::hour(&chrono::Local::now())) {
        (true, 4..=11) => "صباح النور".to_string(),
        (true, _) => "أهلًا".into(),
        (false, 4..=11) => "Good morning".into(),
        (false, _) => "Hello".into(),
    }];
    v.push(answer(ui, Ask::Date, ar).0);
    v.push(answer(ui, Ask::Time, ar).0);
    if !sys.get_weather_temp().is_empty() {
        v.push(answer(ui, Ask::Weather, ar).0);
    }
    v.push(answer(ui, Ask::Battery, ar).0);
    let day = chrono::Local::now().format("%F").to_string();
    let plans: Vec<String> = shared()
        .and_then(|st| st.try_borrow().ok().map(|s| s.store.events_on(&day).into_iter().take(4).map(|e| e.title).collect()))
        .unwrap_or_default();
    v.push(if plans.is_empty() { say(ar, "مفيش مواعيد النهارده", "Nothing is planned today") } else { format!("{} {}", say(ar, "عندك النهارده:", "Today you have:"), plans.join(if ar { "، " } else { ", " })) });
    v.join(if ar { "، " } else { ". " })
}

static VOICE: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);

fn hush() {
    if let Some(mut c) = VOICE.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}

fn speak(t: &str, ar: bool) {
    hush();
    let v = if ar { "ar" } else { "en+f3" };
    let c = std::process::Command::new("espeak-ng")
        .args(["-v", v, "-s", "150", "-p", "62", "--", t])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    *VOICE.lock().unwrap_or_else(|e| e.into_inner()) = c.ok();
}

fn voice_on() -> bool {
    shared().and_then(|st| st.try_borrow().ok().map(|s| s.store.data.prefs.get("lily_voice").map_or(true, |v| v == "1"))).unwrap_or(true)
}

/// Which language she listens for: the one she was last asked in
fn hears_arabic() -> bool {
    crate::plus::pref("lily_ears").map_or_else(|| crate::i18n::current() == "ar", |v| v == "ar")
}

/// Her button: listens, or stops listening
fn listen(ui: &AppWindow) {
    let g = ui.global::<LilyG>();
    if g.get_hearing() != 0 {
        crate::ears::stop();
        g.set_hearing(0);
        return;
    }
    let ar = hears_arabic();
    if !crate::perms::allowed("lily", "mic") {
        g.set_reply(say(ar, "الميكروفون مقفول من الإعدادات، الأمان", "The microphone is off in Settings, Security").into());
        return;
    }
    // not her own voice
    hush();
    g.set_said(SharedString::default());
    g.set_reply(say(ar, "سامعاك…", "Listening…").into());
    g.set_level(0.0);
    g.set_hearing(1);
    crate::ears::listen(ar, move |h| {
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = ui_handle() else { return };
            let g = ui.global::<LilyG>();
            // closed or stopped meanwhile
            if !g.get_open() || g.get_hearing() == 0 {
                return;
            }
            use crate::ears::Heard;
            match h {
                Heard::Level(l) => g.set_level(l),
                Heard::Working => {
                    g.set_hearing(2);
                    g.set_level(0.0);
                    g.set_reply("…".into());
                }
                Heard::Words(t) => {
                    g.set_hearing(0);
                    ask(&ui, &t);
                }
                Heard::Nothing => {
                    g.set_hearing(0);
                    g.set_reply(say(ar, "ماسمعتش حاجة، جرّب تاني", "I heard nothing, try again").into());
                }
                Heard::Failed => {
                    g.set_hearing(0);
                    g.set_reply(say(ar, "الميكروفون مش شغال", "The microphone did not answer").into());
                }
            }
        });
    });
}

pub fn open(ui: &AppWindow) {
    let g = ui.global::<LilyG>();
    g.set_hearing(0);
    g.set_can_hear(crate::ears::ready());
    g.set_ears_ar(hears_arabic());
    let ar = crate::i18n::current() == "ar";
    g.set_said(SharedString::default());
    g.set_reply(say(ar, "أهلًا، أعملك إيه؟", "Hi, what can I do?").into());
    let tips: &[&str] = if ar { &["افتح يوتيوب", "تايمر 5 دقايق", "البطارية كام", "نوّر الكشاف"] } else { &["Open YouTube", "Timer 5 minutes", "How's the battery?", "افتح الكاميرا"] };
    g.set_tips(model(tips.iter().map(|t| SharedString::from(*t)).collect()));
    g.set_voice(voice_on());
    ui.global::<Nx>().set_cmd_open(false);
    g.set_open(true);
}

pub fn ask(ui: &AppWindow, text: &str) {
    let g = ui.global::<LilyG>();
    let n = chrono::Local::now();
    let at = (chrono::Timelike::hour(&n), chrono::Timelike::minute(&n));
    let ar = arabic(text) || (text.trim().is_empty() && crate::i18n::current() == "ar");
    g.set_said(text.trim().into());
    let apps = controller::app_names();
    // a routine by its name: what it stands for
    let said = bare(&plain(text)).to_string();
    let run = taught(&crate::plus::pref("lily_taught").unwrap_or_default()).into_iter().find(|(a, _)| *a == said).map(|(_, b)| b);
    let (mut replies, mut leaves) = (Vec::<String>::new(), false);
    for o in orders(run.as_deref().unwrap_or(text), &apps, at) {
        let (r, l) = answer(ui, understand(&o, &apps, at), ar);
        leaves |= l;
        // "OK, OK, OK" says no more than one
        if !replies.contains(&r) {
            replies.push(r);
        }
    }
    let reply = replies.join(if ar { "، " } else { ". " });
    g.set_reply(shown(&reply).into());
    if voice_on() {
        speak(&reply, ar);
    }
    if leaves {
        g.set_open(false);
    }
}

pub fn wire(ui: &AppWindow) {
    let g = ui.global::<LilyG>();
    g.on_ask(|t| {
        // after the caller: what she does needs the shell's state
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(ui) = ui_handle() {
                ask(&ui, &t);
            }
        });
    });
    g.on_hush(|| {
        hush();
        crate::ears::stop();
        if let Some(ui) = ui_handle() {
            ui.global::<LilyG>().set_hearing(0);
        }
    });
    g.on_show(|| {
        if let Some(ui) = ui_handle() {
            open(&ui);
        }
    });
    g.on_listen(|| {
        if let Some(ui) = ui_handle() {
            listen(&ui);
        }
    });
    g.on_ears_set(|ar| {
        controller::remember("lily_ears", if ar { "ar" } else { "en" }.into());
        if let Some(ui) = ui_handle() {
            ui.global::<LilyG>().set_ears_ar(ar);
        }
    });
    g.on_voice_set(|on| {
        if !on {
            hush();
        }
        if let Some(st) = shared() {
            if let Ok(mut s) = st.try_borrow_mut() {
                s.store.data.prefs.insert("lily_voice".into(), if on { "1" } else { "0" }.into());
                s.store.save();
            }
        }
        if let Some(ui) = ui_handle() {
            ui.global::<LilyG>().set_voice(on);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(t: &str) -> Ask {
        let apps: Vec<(String, String)> = [("camera", "Camera"), ("tube", "YouTube"), ("settings", "Settings"), ("clock", "Clock"), ("linux.d.app.noxen.instagram", "Instagram"), ("linux.d.app.noxen.whatsapp", "WhatsApp")]
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        understand(t, &apps, (10, 0))
    }

    #[test]
    fn opens_apps_in_both_languages() {
        assert_eq!(u("افتح الكاميرا"), Ask::App("camera".into()));
        assert_eq!(u("يا لي لي افتحي الإنستا لو سمحتي"), Ask::App("linux.d.app.noxen.instagram".into()));
        assert_eq!(u("Hey Lily, open WhatsApp please"), Ask::App("linux.d.app.noxen.whatsapp".into()));
        assert_eq!(u("واتساب"), Ask::App("linux.d.app.noxen.whatsapp".into()));
        assert_eq!(u("open youtube"), Ask::App("tube".into()));
        assert_eq!(u("افتح الساعة"), Ask::App("clock".into()));
        assert_eq!(u("افتح برنامج كلام"), Ask::NoApp("كلام".into()));
        assert_eq!(u("افتح التخزين"), Ask::Page("storage"));
    }

    #[test]
    fn many_orders_at_once() {
        let apps = vec![("camera".to_string(), "Camera".to_string()), ("tube".to_string(), "YouTube".to_string())];
        let o = |t: &str| orders(t, &apps, (10, 0));
        assert_eq!(o("اقفل الواي فاي ووطي الصوت وافتح الكاميرا"), vec!["اقفل الواي فاي", "وطي الصوت", "افتح الكاميرا"]);
        assert_eq!(o("turn off wifi and then open camera"), vec!["turn off wifi", "open camera"]);
        assert_eq!(o("نوّر الكشاف وبعدين تايمر 5 دقايق"), vec!["نوّر الكشاف", "تايمر 5 دقايق"]);
        // one order with "and" in it
        assert_eq!(o("اكتب ملاحظة اشتري لبن وافتح الباب"), vec!["اكتب ملاحظة اشتري لبن وافتح الباب"]);
        assert_eq!(o("تايمر ساعة ونص"), vec!["تايمر ساعة ونص"]);
        assert_eq!(o("set a timer for 1 hour and 20 minutes"), vec!["set a timer for 1 hour and 20 minutes"]);
        assert_eq!(o("كلام مش مفهوم خالص"), vec!["كلام مش مفهوم خالص"]);
        assert_eq!(o(""), vec![""]);
    }

    #[test]
    fn routines_by_speech() {
        assert_eq!(u("لما أقول وقت النوم اقفل الواي فاي ووطي الصوت"), Ask::Teach("وقت النوم".into(), "اقفل الواي فاي ووطي الصوت".into()));
        assert_eq!(u("لما أقول فيلم، اعملي: وطي الإضاءة"), Ask::Teach("فيلم".into(), "وطي الإضاءة".into()));
        assert_eq!(u("When I say movie time, open YouTube and mute the sound"), Ask::Teach("movie time".into(), "open YouTube and mute the sound".into()));
        assert_eq!(u("انسي روتين وقت النوم"), Ask::Forget("وقت النوم".into()));
        let l = vec![("a b".to_string(), "x, y".to_string())];
        assert_eq!(taught(&keep(&l)), l);
        assert_eq!(u("صباح الخير"), Ask::Morning);
        assert_eq!(u("good morning"), Ask::Morning);
    }

    #[test]
    fn times() {
        assert_eq!(u("تايمر 5 دقايق"), Ask::Timer(300));
        assert_eq!(u("تايمر ٥ دقايق"), Ask::Timer(300));
        assert_eq!(u("تايمر ربع ساعة"), Ask::Timer(900));
        assert_eq!(u("تايمر ساعة ونص"), Ask::Timer(5400));
        assert_eq!(u("تايمر دقيقتين"), Ask::Timer(120));
        assert_eq!(u("set a timer for 1 hour 20 minutes"), Ask::Timer(4800));
        assert_eq!(u("timer twenty five minutes"), Ask::Timer(1500));
        assert_eq!(u("تايمر"), Ask::When(false));
        assert_eq!(u("اقفل التايمر"), Ask::TimerStop);
        assert_eq!(u("صحيني الساعة 7 الصبح"), Ask::Alarm(7, 0));
        // as the microphone writes them
        assert_eq!(u("Wake me at 6.30 in the morning"), Ask::Alarm(6, 30));
        assert_eq!(u("Set a timer for five minutes"), Ask::Timer(300));
        assert_eq!(u("تايمر خمس دقايق"), Ask::Timer(300));
        assert_eq!(u("Turn off the Wi-Fi"), Ask::Switch("wifi", Some(false)));
        assert_eq!(u("شغل الواي فاي"), Ask::Switch("wifi", Some(true)));
        assert_eq!(u("منبه الساعة سبعة ونص مساء"), Ask::Alarm(19, 30));
        assert_eq!(u("منبه 8 إلا ربع الصبح"), Ask::Alarm(7, 45));
        assert_eq!(u("wake me at 6:15 am"), Ask::Alarm(6, 15));
        assert_eq!(u("alarm 7pm"), Ask::Alarm(19, 0));
        // at ten in the morning, "9" is tonight and "11" is soon
        assert_eq!(u("منبه الساعة 9"), Ask::Alarm(21, 0));
        assert_eq!(u("منبه الساعة 11"), Ask::Alarm(11, 0));
        assert_eq!(u("منبه"), Ask::When(true));
    }

    #[test]
    fn switches_and_levels() {
        assert_eq!(u("اقفل الواي فاي"), Ask::Switch("wifi", Some(false)));
        assert_eq!(u("نوّر الكشاف"), Ask::Switch("torcia", Some(true)));
        assert_eq!(u("turn off bluetooth"), Ask::Switch("bt", Some(false)));
        assert_eq!(u("dark mode"), Ask::Switch("dark", None));
        assert_eq!(u("خلي الإضاءة 40"), Ask::Bright(Amount::To(40)));
        assert_eq!(u("وطي الصوت"), Ask::Volume(Amount::Down));
        assert_eq!(u("علي الصوت"), Ask::Volume(Amount::Up));
        assert_eq!(u("volume 70%"), Ask::Volume(Amount::To(70)));
        assert_eq!(u("mute the sound"), Ask::Volume(Amount::To(0)));
    }

    #[test]
    fn words_and_sums() {
        assert_eq!(u("كام 5 في 7"), Ask::Sum("35".into()));
        assert_eq!(u("what is 12 plus 8"), Ask::Sum("20".into()));
        assert_eq!(u("اكتب ملاحظة اشتري لبن وعيش"), Ask::Note("اشتري لبن وعيش".into()));
        assert_eq!(u("Take a note Call Omar at 5"), Ask::Note("Call Omar at 5".into()));
        assert_eq!(u("شغل عمرو دياب على يوتيوب"), Ask::Tube("عمرو دياب".into()));
        assert_eq!(u("search for solar panels"), Ask::Web("solar panels".into()));
        assert_eq!(u("ابحث عن أسعار الذهب"), Ask::Web("اسعار الذهب".into()));
        assert_eq!(u("الساعة كام؟"), Ask::Time);
        assert_eq!(u("البطارية كام"), Ask::Battery);
        assert_eq!(u("How's the battery?"), Ask::Battery);
        assert_eq!(u("إزيك"), Ask::Hello);
        assert_eq!(u("كلام مش مفهوم خالص"), Ask::Unknown);
    }

    #[test]
    fn every_tip_is_understood() {
        for t in ["افتح يوتيوب", "تايمر 5 دقايق", "البطارية كام", "نوّر الكشاف", "Open YouTube", "Timer 5 minutes", "How's the battery?", "افتح الكاميرا", "مساعدة", "help"] {
            assert_ne!(u(t), Ask::Unknown, "{t}");
        }
    }

    #[test]
    fn marks_are_for_the_voice() {
        assert_eq!(shown("شغّالة أصلًا"), "شغالة أصلا");
    }
}
