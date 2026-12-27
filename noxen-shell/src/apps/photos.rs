//! Photos: the pictures of the tablet by day and month, albums (their
//! folders) and favourites. Only the rows on the screen have their small
//! pictures in memory, so thousands of photos cost no more than a hundred.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use chrono::{Datelike, Local, NaiveDate};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::controller::{remember, shared, toast, ui_handle};
use crate::files::{self, Kind};
use crate::{AppWindow, PhAlbum, PhCell, PhRow, PhotosG, Shell, StudioG};

/// Rows that keep their small pictures: a screen shows about twelve
const WARM: usize = 40;
/// The longest side in the viewer
const LONGEST: u32 = 2048;
const FAV: &str = "\u{1}fav";

#[derive(Clone)]
struct Pic {
    path: PathBuf,
    size: u64,
    day: NaiveDate,
}

struct Row {
    first: usize,
    cells: Rc<VecModel<PhCell>>,
}

#[derive(Default)]
struct Book {
    all: Vec<Pic>,
    // what the page shows now: numbers in `all`
    shown: Vec<usize>,
    rows: Vec<Option<Row>>,
    warm: VecDeque<usize>,
    album: String,
    // what is looked for, in small letters
    find: String,
    cols: usize,
    at: usize,
    armed: bool,
}

thread_local! {
    static BOOK: RefCell<Book> = RefCell::default();
    static ROWS: Rc<VecModel<PhRow>> = Rc::default();
    static ALBUMS: Rc<VecModel<PhAlbum>> = Rc::default();
    static VIEW: Cell<u32> = const { Cell::new(0) };
}

/// Grows when the page changes: small pictures of the old one are dropped
static GEN: AtomicU32 = AtomicU32::new(0);
/// Small pictures waiting (generation, row, cell, file), the newest first,
/// and whether the one thread that makes them runs
static QUEUE: Mutex<(Vec<(u32, usize, usize, PathBuf)>, bool)> = Mutex::new((Vec::new(), false));

fn on_ui(f: impl FnOnce(AppWindow) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = ui_handle() {
            f(ui);
        }
    });
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// The heading a day goes under: days for the last week, then months
fn heading(day: NaiveDate, today: NaiveDate) -> String {
    let month = crate::i18n::tr(MONTHS[day.month0() as usize]);
    match (today - day).num_days() {
        i64::MIN..=0 => crate::i18n::tr("Today"),
        1 => crate::i18n::tr("Yesterday"),
        2..=6 => format!("{} {month}", day.day()),
        _ => format!("{month} {}", day.year()),
    }
}

/// Rows of `cols` under each heading: (heading, first, how many); a heading
/// has no pictures of its own
fn lay(days: &[NaiveDate], today: NaiveDate, cols: usize) -> Vec<(String, usize, usize)> {
    let mut v = Vec::new();
    let mut i = 0;
    while i < days.len() {
        let head = heading(days[i], today);
        let n = days[i..].iter().take_while(|d| heading(**d, today) == head).count();
        v.push((head, i, 0));
        let mut k = 0;
        while k < n {
            let c = cols.max(1).min(n - k);
            v.push((String::new(), i + k, c));
            k += c;
        }
        i += n;
    }
    v
}

fn favs() -> Vec<String> {
    shared()
        .and_then(|st| st.try_borrow().ok().and_then(|s| s.store.data.prefs.get("ph_fav").cloned()))
        .map(|t| t.lines().map(String::from).collect())
        .unwrap_or_default()
}

/// Every word looked for is in the picture's name, its folder or its date:
/// "camera march", "screenshots 2026", "25 ديسمبر", "favourites"
/// "yesterday", "red", "wide" as well: see `day_word` and `looks`
fn found(find: &str, p: &Path, day: NaiveDate, fav: bool, look: Option<u16>) -> bool {
    let month = MONTHS[day.month0() as usize];
    let album = Path::new(&folder(p)).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut t = format!("{} {album} {} {month} {} {}", p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), crate::i18n::tr(&album), crate::i18n::tr(month), day.format("%Y-%m-%d"));
    if fav {
        t += &format!(" favourites {}", crate::i18n::tr("Favourites"));
    }
    let t = t.to_lowercase();
    // a short number is a day of the month, not a piece of a file's name
    find.split_whitespace().all(|w| match w.parse::<u32>() {
        Ok(n) if w.len() < 3 => day.day() == n,
        _ => t.contains(w) || day_word(w, day, Local::now().date_naive()) || LOOKS.iter().zip(0..).any(|((_, l), n)| l.contains(&w) && look.is_some_and(|k| k & 1 << n != 0)),
    })
}

fn day_word(w: &str, day: NaiveDate, today: NaiveDate) -> bool {
    let ago = (today - day).num_days();
    match w {
        "today" | "النهارده" | "النهاردة" | "اليوم" => ago <= 0,
        "yesterday" | "امبارح" | "أمس" => ago == 1,
        "week" | "أسبوع" | "الأسبوع" | "الاسبوع" => (0..7).contains(&ago),
        _ => false,
    }
}

/// What a picture is made of, seen in its small picture: a bit for each. The
/// words that ask for it
const LOOKS: [(&str, &[&str]); 11] = [
    ("red", &["red", "أحمر", "احمر"]),
    ("orange", &["orange", "برتقالي"]),
    ("yellow", &["yellow", "أصفر", "اصفر"]),
    ("green", &["green", "أخضر", "اخضر"]),
    ("blue", &["blue", "أزرق", "ازرق"]),
    ("purple", &["purple", "pink", "بنفسجي", "وردي"]),
    ("white", &["white", "bright", "أبيض", "ابيض", "فاتح"]),
    ("black", &["black", "dark", "أسود", "اسود", "غامق"]),
    ("gray", &["gray", "grey", "رمادي"]),
    ("wide", &["wide", "عريضة", "بالعرض"]),
    ("tall", &["tall", "طويلة", "بالطول"]),
];

/// A colour counts from a fifth of the picture
fn looks(img: &image::RgbImage) -> u16 {
    let mut n = [0u32; 9];
    for p in img.pixels() {
        let [r, g, b] = p.0.map(i32::from);
        let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
        let k = if hi < 45 {
            7
        } else if hi - lo < 28 + hi / 12 {
            if lo > 205 { 6 } else { 8 }
        } else {
            let d = (hi - lo) as f32;
            let h = 60.0 * if hi == r { ((g - b) as f32 / d).rem_euclid(6.0) } else if hi == g { (b - r) as f32 / d + 2.0 } else { (r - g) as f32 / d + 4.0 };
            match h as i32 {
                0..15 | 345.. => 0,
                15..42 => 1,
                42..68 => 2,
                68..165 => 3,
                165..258 => 4,
                _ => 5,
            }
        };
        n[k] += 1;
    }
    let all = (img.width() * img.height()).max(1);
    let mut m = n.iter().enumerate().filter(|(_, c)| **c * 5 >= all).fold(0u16, |m, (i, _)| m | 1 << i);
    if img.width() * 4 > img.height() * 5 {
        m |= 1 << 9;
    } else if img.height() * 4 > img.width() * 5 {
        m |= 1 << 10;
    }
    m
}

/// How each picture looks, kept in a file: "bits<tab>when changed<tab>path"
static SEEN: Mutex<Option<std::collections::HashMap<PathBuf, (u16, i64)>>> = Mutex::new(None);
static LOOKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn look_of(p: &Path) -> Option<u16> {
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(p).map(|v| v.0)
}

/// The first time a colour is asked for: every picture is looked at once, at
/// the lowest place, and the page fills as they come. After that only new ones
fn look_at_all(files: Vec<PathBuf>) {
    if LOOKING.swap(true, Ordering::Relaxed) {
        return;
    }
    crate::bg(move || {
        let kept = files::home().join(".local/share/noxen-photo-looks");
        let mut m: std::collections::HashMap<PathBuf, (u16, i64)> = std::fs::read_to_string(&kept)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let mut f = l.splitn(3, '\t');
                let (b, t) = (f.next()?.parse().ok()?, f.next()?.parse().ok()?);
                Some((PathBuf::from(f.next()?), (b, t)))
            })
            .collect();
        let show = |m: &std::collections::HashMap<PathBuf, (u16, i64)>| {
            *SEEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(m.clone());
            on_ui(|ui| {
                if BOOK.with(|b| !b.borrow().find.is_empty()) {
                    fill(&ui);
                }
            });
        };
        show(&m);
        let before = m.len();
        let mut new = 0;
        for p in &files {
            let at = std::fs::metadata(p).and_then(|x| x.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
            if m.get(p).is_some_and(|v| v.1 == at) {
                continue;
            }
            let t = crate::media::thumb_path(p);
            let small = if t.exists() || crate::media::image_thumb(p, &t, 240) { image::open(&t).ok() } else { None };
            // one that can't be read is not tried at every search
            m.insert(p.clone(), (small.map(|i| looks(&i.thumbnail(48, 48).to_rgb8())).unwrap_or(0), at));
            new += 1;
            if new % 60 == 0 {
                show(&m);
            }
        }
        let there: std::collections::HashSet<&PathBuf> = files.iter().collect();
        m.retain(|p, _| there.contains(p));
        if new > 0 || m.len() != before {
            show(&m);
            let text: String = m.iter().map(|(p, (b, t))| format!("{b}\t{t}\t{}\n", p.display())).collect();
            let tmp = kept.with_extension("part");
            let _ = std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &kept));
        }
        LOOKING.store(false, Ordering::Relaxed);
    });
}

fn folder(p: &Path) -> String {
    p.parent().map(|d| d.to_string_lossy().to_string()).unwrap_or_default()
}

fn load() {
    crate::bg(|| {
        let mut v = crate::media::scan(&files::home());
        v.retain(|e| e.kind == Kind::Image);
        v.sort_by_key(|e| std::cmp::Reverse(e.modified));
        let v: Vec<Pic> = v
            .into_iter()
            .map(|e| Pic {
                day: chrono::DateTime::from_timestamp(e.modified, 0).map(|d| d.with_timezone(&Local).date_naive()).unwrap_or_default(),
                path: e.path,
                size: e.size,
            })
            .collect();
        on_ui(move |ui| {
            BOOK.with(|b| b.borrow_mut().all = v);
            albums(&ui);
            fill(&ui);
            ui.global::<PhotosG>().set_ready(true);
        });
    });
}

/// The folders as albums, the fullest first, after the favourites
fn albums(ui: &AppWindow) {
    let fav = favs();
    let mut v: Vec<(String, String, usize, PathBuf)> = Vec::new();
    BOOK.with(|b| {
        let b = b.borrow();
        let mut liked = b.all.iter().filter(|p| fav.iter().any(|f| Path::new(f) == p.path)).peekable();
        let first = liked.peek().map(|p| p.path.clone());
        if let Some(first) = first {
            v.push((FAV.into(), crate::i18n::tr("Favourites"), liked.count(), first));
        }
        let from = v.len();
        for p in &b.all {
            let f = folder(&p.path);
            match v[from..].iter_mut().find(|a| a.0 == f) {
                Some(a) => a.2 += 1,
                None => {
                    let name = Path::new(&f).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    v.push((f, crate::i18n::tr(&name), 1, p.path.clone()));
                }
            }
        }
        v[from..].sort_by_key(|a| std::cmp::Reverse(a.2));
    });
    ALBUMS.with(|m| {
        m.set_vec(v.iter().map(|a| PhAlbum { key: a.0.clone().into(), name: a.1.clone().into(), count: a.2 as i32, ..Default::default() }).collect::<Vec<_>>())
    });
    let _ = ui;
    let covers: Vec<(String, PathBuf)> = v.into_iter().take(60).map(|a| (a.0, a.3)).collect();
    crate::bg(move || {
        for (key, p) in covers {
            let t = crate::media::thumb_path(&p);
            if !t.exists() && !crate::media::image_thumb(&p, &t, 240) {
                continue;
            }
            on_ui(move |_| {
                let Ok(img) = slint::Image::load_from_path(&t) else { return };
                ALBUMS.with(|m| {
                    if let Some((i, mut r)) = m.iter().enumerate().find(|(_, r)| r.key.as_str() == key) {
                        r.cover = img;
                        r.ready = true;
                        m.set_row_data(i, r);
                    }
                });
            });
        }
    });
}

/// The rows of the page: everything, one album or the favourites
fn fill(ui: &AppWindow) {
    GEN.fetch_add(1, Ordering::Relaxed);
    let fav = favs();
    let today = Local::now().date_naive();
    let rows = BOOK.with(|b| {
        let mut b = b.borrow_mut();
        let b = &mut *b;
        b.shown = (0..b.all.len())
            .filter(|&i| match b.album.as_str() {
                "" => true,
                FAV => fav.iter().any(|f| Path::new(f) == b.all[i].path),
                a => folder(&b.all[i].path) == a,
            })
            .filter(|&i| b.find.is_empty() || crate::see::shows(&b.find, &b.all[i].path) || found(&b.find, &b.all[i].path, b.all[i].day, fav.iter().any(|f| Path::new(f) == b.all[i].path), look_of(&b.all[i].path)))
            .collect();
        let days: Vec<NaiveDate> = b.shown.iter().map(|&i| b.all[i].day).collect();
        b.warm.clear();
        b.rows.clear();
        let mut out = Vec::new();
        for (head, first, n) in lay(&days, today, b.cols.max(3)) {
            if n == 0 {
                b.rows.push(None);
                out.push(PhRow { head: head.into(), ..Default::default() });
            } else {
                let cells = Rc::new(VecModel::from(
                    (first..first + n).map(|i| PhCell { fav: fav.iter().any(|f| Path::new(f) == b.all[b.shown[i]].path), ..Default::default() }).collect::<Vec<_>>(),
                ));
                out.push(PhRow { cells: ModelRc::from(cells.clone()), ..Default::default() });
                b.rows.push(Some(Row { first, cells }));
            }
        }
        out
    });
    let n = BOOK.with(|b| b.borrow().shown.len());
    ROWS.with(|m| m.set_vec(rows));
    ui.global::<PhotosG>().set_count(n as i32);
}

/// A row came on the screen: its small pictures, and the coldest row's go
fn want(row: usize) {
    let gen = GEN.load(Ordering::Relaxed);
    let jobs: Vec<(u32, usize, usize, PathBuf)> = BOOK.with(|b| {
        let mut b = b.borrow_mut();
        let b = &mut *b;
        let Some(Some(r)) = b.rows.get(row) else { return Vec::new() };
        let jobs = r.cells.iter().enumerate().filter(|(_, c)| !c.ready).map(|(k, _)| (gen, row, k, b.all[b.shown[r.first + k]].path.clone())).collect();
        b.warm.retain(|x| *x != row);
        b.warm.push_back(row);
        if b.warm.len() > WARM {
            if let Some(Some(old)) = b.warm.pop_front().and_then(|i| b.rows.get(i)) {
                for k in 0..old.cells.row_count() {
                    if let Some(c) = old.cells.row_data(k) {
                        old.cells.set_row_data(k, PhCell { fav: c.fav, ..Default::default() });
                    }
                }
            }
        }
        jobs
    });
    if jobs.is_empty() {
        return;
    }
    let start = {
        let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        q.0.extend(jobs.into_iter().rev());
        !std::mem::replace(&mut q.1, true)
    };
    if start {
        crate::hand::later(small_ones);
    }
}

/// One thread, one photo at a time: 2 GB of memory
fn small_ones() {
    loop {
        let (gen, row, k, p) = {
            let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            match q.0.pop() {
                Some(j) => j,
                None => {
                    q.1 = false;
                    return;
                }
            }
        };
        if gen != GEN.load(Ordering::Relaxed) {
            continue;
        }
        let t = crate::media::thumb_path(&p);
        if !t.exists() && !crate::media::image_thumb(&p, &t, 240) {
            continue;
        }
        on_ui(move |_| {
            if gen != GEN.load(Ordering::Relaxed) {
                return;
            }
            let Ok(img) = slint::Image::load_from_path(&t) else { return };
            BOOK.with(|b| {
                let b = b.borrow();
                // it left the screen meanwhile
                if !b.warm.contains(&row) {
                    return;
                }
                if let Some(Some(r)) = b.rows.get(row) {
                    if let Some(c) = r.cells.row_data(k) {
                        r.cells.set_row_data(k, PhCell { thumb: img, ready: true, ..c });
                    }
                }
            });
        });
    }
}

// ---------- The viewer ----------

fn now_shown() -> Option<Pic> {
    BOOK.with(|b| {
        let b = b.borrow();
        b.shown.get(b.at).map(|&i| b.all[i].clone())
    })
}

fn view(ui: &AppWindow) {
    let g = ui.global::<PhotosG>();
    BOOK.with(|b| b.borrow_mut().armed = false);
    g.set_armed(false);
    let Some(p) = now_shown() else {
        g.set_viewer(false);
        return;
    };
    let (at, n) = BOOK.with(|b| (b.borrow().at, b.borrow().shown.len()));
    g.set_title(heading_full(p.day).into());
    g.set_info(format!("{} · {}", p.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), files::human_size(p.size)).into());
    g.set_pos(format!("{} / {n}", at + 1).into());
    g.set_fav(favs().iter().any(|f| Path::new(f) == p.path));
    g.set_viewer(true);
    let v = VIEW.with(|v| {
        v.set(v.get().wrapping_add(1));
        v.get()
    });
    crate::bg(move || {
        let img = image::open(&p.path).ok().map(|i| {
            let i = if i.width().max(i.height()) > LONGEST { i.thumbnail(LONGEST, LONGEST) } else { i };
            let i = i.to_rgba8();
            slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(i.as_raw(), i.width(), i.height())
        });
        on_ui(move |ui| {
            if VIEW.with(|x| x.get()) != v {
                return;
            }
            match img {
                Some(b) => ui.global::<PhotosG>().set_pic(slint::Image::from_rgba8(b)),
                None => toast(&ui, "This picture can't be opened"),
            }
        });
    });
}

fn heading_full(d: NaiveDate) -> String {
    format!("{} {} {}", d.day(), crate::i18n::tr(MONTHS[d.month0() as usize]), d.year())
}

fn step(ui: &AppWindow, by: i32) {
    let moved = BOOK.with(|b| {
        let mut b = b.borrow_mut();
        let to = b.at as i32 + by;
        let ok = to >= 0 && (to as usize) < b.shown.len();
        if ok {
            b.at = to as usize;
        }
        ok
    });
    if moved {
        view(ui);
    }
}

fn like(ui: &AppWindow) {
    let Some(p) = now_shown() else { return };
    let p = p.path.to_string_lossy().to_string();
    let mut v = favs();
    let had = v.iter().any(|f| *f == p);
    v.retain(|f| *f != p);
    if !had {
        v.insert(0, p);
    }
    remember("ph_fav", v.join("\n"));
    ui.global::<PhotosG>().set_fav(!had);
}

/// Tapped twice: to the trash, or gone when there is none
fn remove(ui: &AppWindow) {
    let sure = BOOK.with(|b| std::mem::replace(&mut b.borrow_mut().armed, true));
    if !sure {
        ui.global::<PhotosG>().set_armed(true);
        return;
    }
    let Some(p) = now_shown() else { return };
    let keep = shared().and_then(|st| st.try_borrow().ok().map(|s| crate::ctl_files::trash_on(&s))).unwrap_or(true);
    // with the trash on it goes there or stays where it is
    let done = if keep { crate::trash::put(&p.path).is_some() } else { files::remove(&p.path) };
    if !done {
        toast(ui, "Couldn't delete the picture");
        return;
    }
    BOOK.with(|b| {
        let mut b = b.borrow_mut();
        let at = b.at;
        if at < b.shown.len() {
            let i = b.shown.remove(at);
            b.all.remove(i);
        }
        let last = b.shown.len().saturating_sub(1);
        b.at = at.min(last);
    });
    let at = BOOK.with(|b| b.borrow().at);
    fill(ui);
    albums(ui);
    BOOK.with(|b| b.borrow_mut().at = at);
    view(ui);
}

/// The app closed: nothing of it stays in memory
pub fn closed(ui: &AppWindow) {
    GEN.fetch_add(1, Ordering::Relaxed);
    VIEW.with(|v| v.set(v.get().wrapping_add(1)));
    let cols = BOOK.with(|b| b.borrow().cols);
    BOOK.with(|b| *b.borrow_mut() = Book { cols, ..Book::default() });
    ROWS.with(|m| m.set_vec(Vec::new()));
    ALBUMS.with(|m| m.set_vec(Vec::new()));
    let g = ui.global::<PhotosG>();
    g.set_pic(Default::default());
    g.set_viewer(false);
    g.set_album("".into());
    g.set_tab(0);
    g.set_ready(false);
}

/// Back inside the app; false when there is nothing to go back from
pub fn back(ui: &AppWindow) -> bool {
    let g = ui.global::<PhotosG>();
    if g.get_viewer() {
        g.invoke_close_viewer();
        return true;
    }
    if !g.get_album().is_empty() {
        g.invoke_open_album("".into());
        return true;
    }
    false
}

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
    let g = ui.global::<PhotosG>();
    g.set_rows(ROWS.with(|m| ModelRc::from(m.clone())));
    g.set_albums(ALBUMS.with(|m| ModelRc::from(m.clone())));
    g.on_load(load);
    g.on_want(|r| want(r.max(0) as usize));
    on!(g.on_layout, |ui, cols| {
        let cols = cols.clamp(3, 12) as usize;
        if BOOK.with(|b| std::mem::replace(&mut b.borrow_mut().cols, cols)) != cols {
            fill(&ui);
        }
    });
    on!(g.on_look_for, |ui, t| {
        BOOK.with(|b| b.borrow_mut().find = t.trim().to_lowercase());
        let t = t.trim().to_lowercase();
        if t.split_whitespace().any(|w| LOOKS.iter().any(|(_, l)| l.contains(&w))) {
            look_at_all(BOOK.with(|b| b.borrow().all.iter().map(|p| p.path.clone()).collect()));
        }
        // and by what is in them
        crate::see::ask(t, BOOK.with(|b| b.borrow().all.iter().map(|p| p.path.clone()).collect()), || {
            on_ui(|ui| {
                if BOOK.with(|b| !b.borrow().find.is_empty()) {
                    fill(&ui);
                }
            })
        });
        fill(&ui);
    });
    on!(g.on_open_album, |ui, key| {
        let name = ALBUMS.with(|m| m.iter().find(|a| a.key == key).map(|a| a.name).unwrap_or_default());
        BOOK.with(|b| b.borrow_mut().album = key.to_string());
        let g = ui.global::<PhotosG>();
        g.set_album(key);
        g.set_album_name(name);
        fill(&ui);
    });
    on!(g.on_open, |ui, row, k| {
        let at = BOOK.with(|b| b.borrow().rows.get(row.max(0) as usize).and_then(|r| r.as_ref().map(|r| r.first + k.max(0) as usize)));
        if let Some(at) = at {
            BOOK.with(|b| b.borrow_mut().at = at);
            ui.global::<PhotosG>().set_pic(Default::default());
            view(&ui);
        }
    });
    on!(g.on_step, |ui, by| step(&ui, by));
    on!(g.on_like, |ui| like(&ui));
    on!(g.on_remove, |ui| remove(&ui));
    on!(g.on_wallpaper, |_ui| {
        if let Some(p) = now_shown() {
            crate::ctl_style::use_file(p.path, false);
        }
    });
    on!(g.on_edit, |ui| {
        if let Some(p) = now_shown() {
            ui.global::<Shell>().invoke_open_app("studio".into(), 200.0, 200.0, 56.0);
            let s = ui.global::<StudioG>();
            s.set_purpose(0);
            s.invoke_pick(p.path.to_string_lossy().to_string().into());
        }
    });
    on!(g.on_close_viewer, |ui| {
        VIEW.with(|v| v.set(v.get().wrapping_add(1)));
        let g = ui.global::<PhotosG>();
        g.set_viewer(false);
        g.set_pic(Default::default());
        // a heart given or taken shows in the grid and the albums
        albums(&ui);
        fill(&ui);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_says_its_colours() {
        let of = |w, h, c: [u8; 3]| looks(&image::RgbImage::from_pixel(w, h, image::Rgb(c)));
        let bit = |n: &str| 1u16 << LOOKS.iter().position(|(k, _)| *k == n).unwrap();
        for (c, n) in [([220, 30, 30], "red"), ([240, 140, 30], "orange"), ([240, 220, 40], "yellow"), ([40, 170, 60], "green"), ([40, 90, 220], "blue"), ([190, 60, 200], "purple"), ([250, 250, 250], "white"), ([10, 10, 14], "black"), ([128, 128, 128], "gray")] {
            assert_eq!(of(30, 30, c), bit(n), "{n}");
        }
        assert_eq!(of(48, 27, [250, 250, 250]), bit("white") | bit("wide"));
        assert_eq!(of(27, 48, [250, 250, 250]), bit("white") | bit("tall"));
        let d = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        assert!(day_word("today", d, d) && day_word("امبارح", d.pred_opt().unwrap(), d) && !day_word("yesterday", d, d) && day_word("week", d.pred_opt().unwrap(), d));
    }


    fn d(m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, day).unwrap()
    }

    #[test]
    fn pictures_are_found_by_words() {
        let (p, d) = (Path::new("/h/Pictures/Screenshots/Shot_7.png"), NaiveDate::from_ymd_opt(2026, 12, 25).unwrap());
        for yes in ["shot", "screenshots 2026", "december 25", "25"] {
            assert!(found(yes, p, d, false, None), "{yes}");
        }
        assert!(!found("7", p, d, false, None) && !found("camera", p, d, false, None) && !found("favourites", p, d, false, None));
        // a colour only once the picture was looked at
        assert!(!found("red", p, d, false, None) && !found("red", p, d, false, Some(2)) && found("أحمر", p, d, false, Some(1)));
        assert!(found("favourites december", p, d, true, None));
    }

    #[test]
    fn days_then_months() {
        let today = d(12, 22);
        assert_ne!(heading(d(12, 22), today), heading(d(12, 21), today));
        assert_ne!(heading(d(12, 18), today), heading(d(12, 17), today));
        // older than a week: one heading for the month
        assert_eq!(heading(d(12, 10), today), heading(d(12, 2), today));
        assert_ne!(heading(d(12, 10), today), heading(d(11, 30), today));
    }

    #[test]
    fn rows_keep_every_picture_once() {
        let today = d(12, 22);
        let days = [d(12, 22), d(12, 22), d(12, 22), d(12, 22), d(12, 22), d(12, 21), d(11, 3), d(11, 1)];
        let r = lay(&days, today, 4);
        assert_eq!(r.iter().filter(|x| x.2 == 0).count(), 3, "three headings");
        let mut seen: Vec<usize> = r.iter().flat_map(|x| x.1..x.1 + x.2).collect();
        assert_eq!(seen.len(), days.len());
        seen.dedup();
        assert_eq!(seen, (0..days.len()).collect::<Vec<_>>());
        assert!(r.iter().all(|x| x.2 <= 4));
        assert!(lay(&[], today, 4).is_empty());
    }
}
