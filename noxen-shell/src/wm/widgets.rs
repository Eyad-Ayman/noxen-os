//! The home's widgets: which ones, how big and where. They stand on the same
//! grid as the icons, on any page, and the icons flow around them. One list
//! for both ways of holding the tablet, with a place for each: the grids
//! have different columns. Saved in the preference "nx_wgrid"

use crate::{AppWindow, WGal, WItem, Wm};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::Rc;

pub struct Kind {
    pub id: &'static str,
    pub name: &'static str,
    /// its page of the gallery
    pub cat: i32,
    /// cells: the smallest, as added, the largest
    pub min: (i32, i32),
    pub def: (i32, i32),
    pub max: (i32, i32),
}

const fn k(id: &'static str, name: &'static str, cat: i32, min: (i32, i32), def: (i32, i32), max: (i32, i32)) -> Kind {
    Kind { id, name, cat, min, def, max }
}

/// 0 time, 1 the day, 2 weather and places, 3 music and pictures, 4 the
/// tablet, 5 apps and tools, 6 Android
pub const KINDS: &[Kind] = &[
    k("today", "Clock and weather", 0, (3, 2), (4, 2), (6, 3)),
    k("clock", "Clock with hands", 0, (2, 2), (2, 2), (4, 4)),
    k("digital", "Large time", 0, (2, 1), (3, 2), (6, 4)),
    k("world", "World clocks", 0, (2, 2), (4, 2), (6, 4)),
    k("alarm", "Next alarm", 0, (2, 1), (2, 2), (4, 2)),
    k("quick", "Quick: timer, note, sums", 0, (3, 2), (4, 2), (6, 2)),
    k("stopwatch", "Stopwatch", 0, (2, 1), (3, 1), (4, 2)),
    k("dayring", "The day so far", 0, (1, 1), (2, 2), (3, 3)),
    k("year", "The year", 0, (3, 2), (4, 2), (6, 4)),
    k("cal", "Calendar", 1, (2, 2), (2, 2), (3, 3)),
    k("month", "The month", 1, (3, 3), (3, 3), (5, 4)),
    k("next", "Up next", 1, (3, 2), (4, 2), (6, 4)),
    k("notes", "Last note", 1, (2, 2), (3, 2), (6, 5)),
    k("list", "Checklist", 1, (2, 2), (3, 3), (6, 5)),
    k("prayer", "Next prayer", 1, (2, 1), (2, 2), (4, 3)),
    k("hijri", "Hijri date", 1, (2, 1), (2, 2), (4, 2)),
    k("days", "Days left", 1, (2, 2), (2, 2), (4, 3)),
    k("water", "Water today", 1, (1, 1), (2, 2), (3, 3)),
    k("wxnow", "Weather now", 2, (2, 2), (2, 2), (3, 3)),
    k("wxhours", "Weather by the hour", 2, (3, 2), (4, 2), (6, 2)),
    k("wx", "Weather, large", 2, (3, 3), (3, 3), (5, 5)),
    k("sun", "Sunrise and sunset", 2, (2, 1), (2, 2), (4, 2)),
    k("moon", "Moon", 2, (2, 2), (2, 2), (3, 3)),
    k("map", "Map, large", 2, (3, 3), (3, 3), (6, 6)),
    k("music", "Music", 3, (3, 2), (4, 2), (6, 3)),
    k("radio", "Radio stations", 3, (3, 2), (3, 3), (6, 5)),
    k("photo", "Photo", 3, (2, 2), (2, 2), (6, 6)),
    k("bat", "Battery", 4, (1, 1), (2, 2), (3, 3)),
    k("batwide", "Battery in detail", 4, (3, 2), (4, 2), (6, 2)),
    k("ram", "Memory", 4, (1, 1), (2, 2), (3, 3)),
    k("disk", "Storage", 4, (1, 1), (2, 2), (3, 3)),
    k("stack", "Stack: battery, memory, storage", 4, (1, 1), (2, 2), (3, 3)),
    k("speed", "Speed", 4, (2, 1), (2, 2), (3, 2)),
    k("controls", "Switches", 4, (2, 2), (4, 2), (6, 3)),
    k("sliders", "Brightness and sound", 4, (2, 2), (3, 2), (6, 2)),
    k("screen", "Screen time", 4, (2, 2), (3, 2), (4, 2)),
    k("pc", "Computer", 4, (2, 1), (2, 2), (3, 2)),
    k("apps", "Apps for now", 5, (3, 1), (4, 1), (6, 2)),
    k("search", "Search", 5, (2, 1), (4, 1), (8, 1)),
    k("lily", "Ask Lily", 5, (2, 1), (4, 1), (8, 1)),
    k("files", "Last files", 5, (3, 2), (4, 2), (6, 5)),
    k("android", "Android widget", 6, (1, 1), (3, 2), (8, 6)),
];

pub fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.id == id)
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Place {
    pub p: i32,
    pub c: i32,
    pub r: i32,
    pub w: i32,
    pub h: i32,
}

impl Place {
    fn hits(&self, o: &Place) -> bool {
        self.p == o.p && self.c < o.c + o.w && o.c < self.c + self.w && self.r < o.r + o.h && o.r < self.r + self.h
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    pub id: i32,
    pub kind: String,
    /// an Android widget: package/class
    pub arg: String,
    /// upright, sideways
    pub at: [Place; 2],
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Grid {
    pub cols: i32,
    pub rows: i32,
}

/// No place yet: the first free one is taken
const ANY: i32 = -1;

pub fn parse(s: &str) -> Vec<Item> {
    let place = |t: &str| {
        let n: Vec<i32> = t.split(',').filter_map(|x| x.parse().ok()).collect();
        match n[..] {
            [p, c, r, w, h] if (-1..100).contains(&p) && (-1..100).contains(&c) && (0..100).contains(&r) && (1..100).contains(&w) && (1..100).contains(&h) => Some(Place { p, c, r, w, h }),
            _ => None,
        }
    };
    let mut out: Vec<Item> = Vec::new();
    for part in s.split(';') {
        let f: Vec<&str> = part.split('|').collect();
        let [id, kd, arg, up, land] = f[..] else { continue };
        let (Ok(id), Some(up), Some(land)) = (id.parse(), place(up), place(land)) else { continue };
        if kind(kd).is_some() && !out.iter().any(|i| i.id == id) {
            out.push(Item { id, kind: kd.into(), arg: arg.into(), at: [up, land] });
        }
    }
    out
}

pub fn format(v: &[Item]) -> String {
    let p = |p: &Place| format!("{},{},{},{},{}", p.p, p.c, p.r, p.w, p.h);
    v.iter().map(|i| format!("{}|{}|{}|{}|{}", i.id, i.kind, i.arg, p(&i.at[0]), p(&i.at[1]))).collect::<Vec<_>>().join(";")
}

/// What the home has before anything is changed: four cards over the icons
/// upright, on the left sideways
pub fn first() -> Vec<Item> {
    let p = |c, r, w, h| Place { p: 0, c, r, w, h };
    [
        ("today", p(0, 0, 4, 2), p(0, 3, 4, 2)),
        ("cal", p(4, 0, 2, 2), p(4, 3, 2, 2)),
        ("wx", p(0, 2, 3, 3), p(0, 0, 3, 3)),
        ("map", p(3, 2, 3, 3), p(3, 0, 3, 3)),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (k, u, l))| Item { id: i as i32 + 1, kind: k.into(), arg: String::new(), at: [u, l] })
    .collect()
}

/// The list chosen in the editor before there were places: the same widgets,
/// each at the first free one
pub fn from_list(list: &str) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    for n in list.split(',') {
        if let Some(k) = kind(n.trim()) {
            let p = Place { p: 0, c: ANY, r: 0, w: k.def.0, h: k.def.1 };
            out.push(Item { id: out.len() as i32 + 1, kind: k.id.into(), arg: String::new(), at: [p, p] });
        }
    }
    out
}

/// Where each one stands on this grid. `lead` (the one in the hand) gets the
/// place it asks for; one that no longer fits, or stands under another,
/// goes to the nearest free place, on its page or a later one
pub fn settle(items: &[Item], side: usize, g: Grid, lead: Option<i32>) -> Vec<Place> {
    let mut out = vec![Place::default(); items.len()];
    let mut taken: Vec<Place> = Vec::new();
    let mut order: Vec<usize> = (0..items.len()).collect();
    // those with a place before those without one, and those the one in the
    // hand does not touch before those it pushes away: only these move
    let hand = items.iter().find(|i| Some(i.id) == lead).map(|i| i.at[side]);
    order.sort_by_key(|&i| (Some(items[i].id) != lead, items[i].at[side].c == ANY, hand.is_some_and(|h| h.hits(&items[i].at[side]))));
    for i in order {
        let k = kind(&items[i].kind);
        let (lo, hi) = k.map(|k| (k.min, k.max)).unwrap_or(((1, 1), (8, 8)));
        let mut p = items[i].at[side];
        p.w = p.w.clamp(lo.0, hi.0).min(g.cols).max(1);
        p.h = p.h.clamp(lo.1, hi.1).min(g.rows).max(1);
        let placed = p.c != ANY;
        p.p = p.p.max(0);
        p.c = p.c.clamp(0, g.cols - p.w);
        p.r = p.r.clamp(0, g.rows - p.h);
        if !placed || taken.iter().any(|t| t.hits(&p)) {
            let (c0, r0) = if placed { (p.c, p.r) } else { (0, 0) };
            'pages: for page in p.p.. {
                let mut best: Option<(i32, Place)> = None;
                for r in 0..=g.rows - p.h {
                    for c in 0..=g.cols - p.w {
                        let q = Place { p: page, c, r, ..p };
                        // down is nearer than across: a row reads as one
                        let far = if placed { (c - c0).abs() * 3 + (r - r0).abs() * 2 } else { r * 100 + c };
                        if best.is_none_or(|b| far < b.0) && !taken.iter().any(|t| t.hits(&q)) {
                            best = Some((far, q));
                        }
                    }
                }
                if let Some((_, q)) = best {
                    p = q;
                    break 'pages;
                }
            }
        }
        taken.push(p);
        out[i] = p;
    }
    out
}

/// The cell of each of `n` icons (page x cells of a page + cell), and how
/// many pages there are
pub fn icon_cells(places: &[Place], n: usize, g: Grid) -> (Vec<i32>, i32) {
    let per = g.cols * g.rows;
    let mut out = Vec::with_capacity(n);
    let mut cell = 0;
    while out.len() < n {
        let (p, r, c) = (cell / per, cell % per / g.cols, cell % g.cols);
        let me = Place { p, c, r, w: 1, h: 1 };
        // (cell % per % cols: per is a whole number of rows)
        if !places.iter().any(|t| t.hits(&me)) {
            out.push(cell);
        }
        cell += 1;
    }
    let last = out.last().map_or(0, |c| c / per).max(places.iter().map(|p| p.p).max().unwrap_or(0));
    (out, last + 1)
}

/// Where an icon was put: page, column, row
pub type Spot = (i32, i32, i32);
/// Every icon that was put somewhere, by its id: upright, sideways
pub type Pins = std::collections::BTreeMap<String, [Option<Spot>; 2]>;

/// The same for icons that stay where they were put, empty places and all.
/// `first` (in the hand) get theirs before the others; one whose place is
/// taken goes to the nearest free one; one without a place, to the first
pub fn icon_spots(places: &[Place], want: &[Option<Spot>], first: &[usize], g: Grid) -> (Vec<i32>, i32) {
    let per = g.cols * g.rows;
    let mut full = std::collections::HashSet::new();
    let mut out = vec![0; want.len()];
    let mut order: Vec<usize> = first.iter().copied().filter(|i| *i < want.len()).collect();
    order.extend((0..want.len()).filter(|i| !first.contains(i) && want[*i].is_some()));
    order.extend((0..want.len()).filter(|i| !first.contains(i) && want[*i].is_none()));
    for i in order {
        let (page, near) = match want[i] {
            Some((p, c, r)) => (p.clamp(0, 99), Some((c.clamp(0, g.cols - 1), r.clamp(0, g.rows - 1)))),
            None => (0, None),
        };
        for p in page.. {
            let free = (0..per).filter(|k| {
                let me = Place { p, c: k % g.cols, r: k / g.cols, w: 1, h: 1 };
                !full.contains(&(p * per + k)) && !places.iter().any(|t| t.hits(&me))
            });
            let best = match near {
                Some((c, r)) => { let mut free = free; free.by_ref().min_by_key(|k| (k % g.cols - c).abs() + (k / g.cols - r).abs() * 2) }
                None => { let mut free = free; free.next() }
            };
            if let Some(k) = best {
                full.insert(p * per + k);
                out[i] = p * per + k;
                break;
            }
        }
    }
    let last = out.iter().map(|c| c / per).max().unwrap_or(0).max(places.iter().map(|p| p.p).max().unwrap_or(0));
    (out, last + 1)
}

// ---------- On the home ----------

#[derive(Default)]
struct Now {
    items: Vec<Item>,
    grid: Grid,
    side: usize,
    icons: usize,
    /// icons stay where they are put (Settings, Home screen)
    free: bool,
    pins: Pins,
    /// the icons shown now, and those chosen to move together
    ids: Vec<String>,
    picked: Vec<String>,
    model: Option<Rc<VecModel<WItem>>>,
}

thread_local! {
    static NOW: RefCell<Now> = RefCell::default();
}

fn with<T>(f: impl FnOnce(&mut Now) -> T) -> T {
    NOW.with(|n| f(&mut n.borrow_mut()))
}

/// The saved ones, at start and after a restore
pub fn load(ui: &AppWindow, prefs: &std::collections::BTreeMap<String, String>) {
    let v = match (prefs.get("nx_wgrid"), prefs.get("nx_wlist")) {
        (Some(s), _) => parse(s),
        (None, Some(l)) => from_list(l),
        _ => first(),
    };
    let pins = prefs.get("nx_iconspots").and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default();
    let free = prefs.get("nx_free").map(|v| v != "0").unwrap_or(true);
    ui.global::<Wm>().set_free_icons(free);
    with(|n| (n.items, n.pins, n.free) = (v, pins, free));
    show(ui, None);
}

/// Another name for what stands somewhere: a folder made of an app takes its
/// place, the last app of a folder the folder's
pub fn renamed(prefs: &mut std::collections::BTreeMap<String, String>, old: &str, new: &str) {
    with(|n| {
        if let Some(p) = n.pins.remove(old) {
            n.pins.insert(new.into(), p);
            prefs.insert("nx_iconspots".into(), serde_json::to_string(&n.pins).unwrap_or_default());
        }
    });
}

/// Back to one after the other (a new order was asked for)
pub fn tidy(prefs: &mut std::collections::BTreeMap<String, String>) {
    with(|n| n.pins.clear());
    prefs.remove("nx_iconspots");
}

/// The places of a kept home
pub fn pins_back(prefs: &mut std::collections::BTreeMap<String, String>, kept: &str) {
    match serde_json::from_str::<Pins>(kept) {
        Ok(p) => {
            with(|n| n.pins = p);
            prefs.insert("nx_iconspots".into(), kept.into());
        }
        Err(_) => tidy(prefs),
    }
}

/// The switch in Settings
pub fn set_free(ui: &AppWindow, on: bool) {
    ui.global::<Wm>().set_free_icons(on);
    if with(|n| std::mem::replace(&mut n.free, on) != on) {
        show(ui, None);
    }
}

/// The list of the home was set: another app in it, or another order
pub fn icons_changed(ui: &AppWindow) {
    let ids: Vec<String> = ui.global::<crate::Shell>().get_apps().iter().map(|a| a.id.to_string()).collect();
    with(|n| {
        n.icons = ids.len();
        n.ids = ids;
    });
    show(ui, None);
}

/// An icon let go of over a cell, with the ones chosen to go along
fn icon_place(ui: &AppWindow, i: i32, page: i32, c: i32, r: i32) {
    with(|n| {
        let i = i.max(0) as usize;
        if i >= n.ids.len() || n.grid.cols < 1 || n.grid.rows < 1 {
            return;
        }
        let g = n.grid;
        let at = settle(&n.items, n.side, g, None);
        // everything else stays as it is seen now
        let (cells, _) = icons_at(n, &at);
        let per = g.cols * g.rows;
        let spot = |k: i32| (k / per, k % per % g.cols, k % per / g.cols);
        let mut want: Vec<Option<Spot>> = cells.iter().map(|k| Some(spot(*k))).collect();
        let mut first = vec![i];
        if n.picked.contains(&n.ids[i]) {
            first.extend((0..n.ids.len()).filter(|k| *k != i && n.picked.contains(&n.ids[*k])));
        }
        for k in &first {
            want[*k] = Some((page, c, r));
        }
        let (cells, _) = icon_spots(&at, &want, &first, g);
        for (id, k) in n.ids.iter().zip(cells) {
            n.pins.entry(id.clone()).or_default()[n.side] = Some(spot(k));
        }
        n.picked.clear();
    });
    save();
    show(ui, None);
}

fn icons_at(n: &Now, places: &[Place]) -> (Vec<i32>, i32) {
    if !n.free || n.pins.is_empty() || n.ids.len() != n.icons {
        return icon_cells(places, n.icons, n.grid);
    }
    let want: Vec<Option<Spot>> = n.ids.iter().map(|id| n.pins.get(id).and_then(|p| p[n.side])).collect();
    icon_spots(places, &want, &[], n.grid)
}

fn save() {
    let icons = with(|n| (!n.pins.is_empty()).then(|| serde_json::to_string(&n.pins).unwrap_or_default()));
    let s = with(|n| format(&n.items));
    if let Some(st) = crate::controller::shared() {
        if let Ok(mut s2) = st.try_borrow_mut() {
            s2.store.data.prefs.insert("nx_wgrid".into(), s);
            match icons {
                Some(i) => { s2.store.data.prefs.insert("nx_iconspots".into(), i); }
                None => { s2.store.data.prefs.remove("nx_iconspots"); }
            }
            s2.store.save();
        }
    }
}

/// `trial`: one in the hand, and the place it is over
fn show(ui: &AppWindow, trial: Option<(i32, Place)>) {
    let on = ui.global::<Wm>().get_home_widgets();
    let Some((items, places, cells, pages, g, model)) = with(|n| {
        if n.grid.cols < 1 || n.grid.rows < 1 {
            return None;
        }
        let mut items = if on { n.items.clone() } else { Vec::new() };
        if let Some((id, p)) = trial {
            if let Some(i) = items.iter_mut().find(|i| i.id == id) {
                i.at[n.side] = p;
            }
        }
        let places = settle(&items, n.side, n.grid, trial.map(|t| t.0));
        let (cells, pages) = icons_at(n, &places);
        let model = n.model.get_or_insert_with(|| Rc::new(VecModel::default())).clone();
        Some((items, places, cells, pages, n.grid, model))
    }) else {
        return;
    };
    let wm = ui.global::<Wm>();
    let rows: Vec<WItem> = items
        .iter()
        .zip(&places)
        .map(|(i, p)| {
            let k = kind(&i.kind);
            let (lo, hi) = k.map(|k| (k.min, k.max)).unwrap_or(((1, 1), (8, 8)));
            let (picture, state) = if i.kind == "android" { crate::awidgets::picture(&i.arg, i.id) } else { Default::default() };
            WItem {
                id: i.id,
                kind: i.kind.as_str().into(),
                arg: i.arg.as_str().into(),
                page: p.p,
                c: p.c,
                r: p.r,
                w: p.w,
                h: p.h,
                lw: lo.0.min(g.cols),
                lh: lo.1.min(g.rows),
                mw: hi.0.min(g.cols),
                mh: hi.1.min(g.rows),
                picture,
                state,
            }
        })
        .collect();
    // the same cards stay: only what changed of them is set, so a card keeps
    // its ready picture and moves instead of being made again
    let same = model.row_count() == rows.len() && (0..rows.len()).all(|i| model.row_data(i).is_some_and(|r| r.id == rows[i].id));
    if same {
        for (i, r) in rows.into_iter().enumerate() {
            if model.row_data(i).as_ref() != Some(&r) {
                model.set_row_data(i, r);
            }
        }
    } else if rows.len() + 1 == model.row_count() {
        let gone = (0..rows.len()).find(|&i| model.row_data(i).is_some_and(|r| r.id != rows[i].id)).unwrap_or(rows.len());
        model.remove(gone);
        for (i, r) in rows.into_iter().enumerate() {
            if model.row_data(i).as_ref() != Some(&r) {
                model.set_row_data(i, r);
            }
        }
    } else {
        model.set_vec(rows);
    }
    wm.set_witems(ModelRc::from(model));
    let per = g.cols * g.rows;
    let mut back = vec![-1; (pages * per) as usize];
    for (i, c) in cells.iter().enumerate() {
        if let Some(b) = back.get_mut(*c as usize) {
            *b = i as i32;
        }
    }
    set_list(cells, &wm.get_icon_cells(), |m| wm.set_icon_cells(m));
    set_list(back, &wm.get_cell_icons(), |m| wm.set_cell_icons(m));
    wm.set_home_pages(pages);
    let (put, picked) = with(|n| (n.free && !n.pins.is_empty(), n.ids.iter().map(|i| n.picked.contains(i)).collect::<Vec<_>>()));
    wm.set_icons_put(put);
    set_list(picked, &wm.get_icon_picked(), |m| wm.set_icon_picked(m));
}

/// A list the same as the one shown is left alone: nothing is drawn again
fn set_list<T: Clone + PartialEq + 'static>(new: Vec<T>, old: &ModelRc<T>, set: impl FnOnce(ModelRc<T>)) {
    if !(old.row_count() == new.len() && old.iter().eq(new.iter().cloned())) {
        set(ModelRc::new(VecModel::from(new)));
    }
}

/// The home measured its grid: turned, another icon size, an app more
fn grid(ui: &AppWindow, cols: i32, rows: i32, land: bool, icons: i32) {
    let new = with(|n| {
        let g = (Grid { cols, rows }, land as usize, icons.max(0) as usize);
        let new = g != (n.grid, n.side, n.icons);
        (n.grid, n.side, n.icons) = g;
        new
    });
    if new {
        show(ui, None);
    }
}

/// Let go of: kept where it is now, and so is whatever made room for it
fn place(ui: &AppWindow, id: i32, p: Place) {
    with(|n| {
        let side = n.side;
        if let Some(i) = n.items.iter_mut().find(|i| i.id == id) {
            i.at[side] = p;
        }
        let at = settle(&n.items, side, n.grid, Some(id));
        for (i, p) in n.items.iter_mut().zip(at) {
            i.at[side] = p;
        }
    });
    save();
    show(ui, None);
}

/// One more, at the first free place from the page shown on
pub fn add(ui: &AppWindow, kd: &str, arg: &str, page: i32) -> Option<i32> {
    let k = kind(kd)?;
    let id = with(|n| {
        let id = n.items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        let size = if kd == "android" { crate::awidgets::cells(arg) } else { k.def };
        let p = Place { p: page.max(0), c: ANY, r: 0, w: size.0, h: size.1 };
        let mut at = [p, p];
        // the other way of holding it: from its first page
        at[1 - n.side].p = 0;
        n.items.push(Item { id, kind: kd.into(), arg: arg.into(), at });
        // it stays where it lands, on the side being looked at
        if n.grid.cols > 0 {
            let side = n.side;
            let now = settle(&n.items, side, n.grid, None);
            if let (Some(i), Some(p)) = (n.items.last_mut(), now.last()) {
                i.at[side] = *p;
            }
        }
        id
    });
    save();
    show(ui, None);
    Some(id)
}

fn remove(ui: &AppWindow, id: i32) {
    with(|n| n.items.retain(|i| i.id != id));
    save();
    show(ui, None);
}

/// Only these, each at the first free place (the pictures of the tests)
pub fn show_only(ui: &AppWindow, kinds: &[&str]) {
    with(|n| n.items = from_list(&kinds.join(",")));
    show(ui, None);
}

/// The Android widgets on the home: (id, package/class, cells)
pub fn android() -> Vec<(i32, String, (i32, i32))> {
    with(|n| {
        if n.grid.cols < 1 {
            return Vec::new();
        }
        let at = settle(&n.items, n.side, n.grid, None);
        n.items.iter().zip(at).filter(|(i, _)| i.kind == "android").map(|(i, p)| (i.id, i.arg.clone(), (p.w, p.h))).collect()
    })
}

/// A picture of an Android widget came in
pub fn again(ui: &AppWindow) {
    show(ui, None);
}

fn gallery(ui: &AppWindow, cat: i32) {
    let v: Vec<WGal> = if cat == 6 {
        crate::awidgets::installed()
            .into_iter()
            .map(|a| WGal { kind: "android".into(), arg: a.arg.into(), name: a.label.into(), sub: a.app.into(), w: a.cells.0, h: a.cells.1, has_picture: a.preview.is_some(), picture: a.preview.unwrap_or_default() })
            .collect()
    } else {
        KINDS.iter().filter(|k| k.cat == cat).map(|k| WGal { kind: k.id.into(), name: crate::i18n::tr(k.name).into(), w: k.def.0, h: k.def.1, ..Default::default() }).collect()
    };
    ui.global::<Wm>().set_wgallery(ModelRc::new(VecModel::from(v)));
}

pub fn wire(ui: &AppWindow) {
    let wm = ui.global::<Wm>();
    macro_rules! cb {
        ($on:ident, |$ui:ident $(, $a:ident)*| $body:expr) => {{
            let w = ui.as_weak();
            wm.$on(move |$($a),*| {
                if let Some($ui) = w.upgrade() {
                    $body
                }
            });
        }};
    }
    cb!(on_grid_is, |ui, c, r, land, n| grid(&ui, c, r, land, n));
    cb!(on_widget_over, |ui, id, p, c, r, w, h| show(&ui, Some((id, Place { p, c, r, w, h }))));
    cb!(on_widget_place, |ui, id, p, c, r, w, h| place(&ui, id, Place { p, c, r, w, h }));
    cb!(on_widget_add, |ui, k, a, page| {
        if let Some(id) = add(&ui, &k, &a, page) {
            let at = with(|n| n.items.iter().find(|i| i.id == id).map(|i| i.at[n.side].p)).unwrap_or(0);
            ui.global::<Wm>().set_go_page(at);
            crate::awidgets::refresh();
        }
    });
    cb!(on_widget_remove, |ui, id| remove(&ui, id));
    cb!(on_widgets_reset, |ui| {
        with(|n| n.items = first());
        save();
        show(&ui, None);
    });
    cb!(on_icon_place, |ui, i, p, c, r| icon_place(&ui, i, p, c, r));
    cb!(on_icon_pick, |ui, i| {
        with(|n| {
            if i < 0 {
                n.picked.clear();
            } else if let Some(id) = n.ids.get(i as usize).cloned() {
                if n.picked.contains(&id) { n.picked.retain(|p| *p != id) } else { n.picked.push(id) }
            }
        });
        show(&ui, None);
    });
    cb!(on_icons_tidy, |ui| {
        with(|n| n.pins.clear());
        save();
        show(&ui, None);
    });
    cb!(on_gallery, |ui, cat| gallery(&ui, cat));
    cb!(on_water, |ui, by| water(&ui, by));
    cb!(on_android_tap, |_ui, id, x, y| crate::awidgets::tap(id, x, y));
    minute(ui);
}

// ---------- What some of them say, once a minute at most ----------

/// 0 new, 0.5 full: from a new moon in January 2000, good to a few hours
pub fn moon(unix: i64) -> f32 {
    ((unix - 947_182_440) as f64 / 86_400.0 / 29.530_588_853).rem_euclid(1.0) as f32
}

/// The civil Hijri calendar (30 year cycle): a day off the sighted one at most
/// places, most months. (year, month 1 to 12, day)
pub fn hijri(days_from_1970: i64) -> (i64, i64, i64) {
    // 1 Muharram 1: 16 July 622 (Julian), 492 148 days before 1970
    let d = days_from_1970 + 492_148;
    let y = (30 * d + 10_646).div_euclid(10_631);
    let start = |y: i64| (y - 1) * 354 + (3 + 11 * y).div_euclid(30);
    let left = d - start(y);
    let m = (left * 2 / 59 + 1).min(12);
    (y, m, left - (59 * (m - 1) + 1) / 2 + 1)
}

const HIJRI: [&str; 12] = ["Muharram", "Safar", "Rabi al-Awwal", "Rabi al-Thani", "Jumada al-Ula", "Jumada al-Akhira", "Rajab", "Shaban", "Ramadan", "Shawwal", "Dhu al-Qadah", "Dhu al-Hijjah"];

const MOONS: [&str; 8] = ["New moon", "Waxing crescent", "First quarter", "Waxing gibbous", "Full moon", "Waning gibbous", "Last quarter", "Waning crescent"];

/// Glasses of water: "day,count" (it starts again each day)
fn glasses(s: Option<&String>, day: i64) -> i32 {
    s.and_then(|s| s.split_once(',')).filter(|(d, _)| d.parse() == Ok(day)).and_then(|(_, n)| n.parse().ok()).unwrap_or(0)
}

fn water(ui: &AppWindow, by: i32) {
    use chrono::Datelike;
    let day = chrono::Local::now().num_days_from_ce() as i64;
    if let Some(st) = crate::controller::shared() {
        if let Ok(mut s) = st.try_borrow_mut() {
            let n = (glasses(s.store.data.prefs.get("w_water"), day) + by).clamp(0, 99);
            s.store.data.prefs.insert("w_water".into(), format!("{day},{n}"));
            s.store.save();
            ui.global::<Wm>().set_water_count(n);
        }
    }
}

/// Called with the clock
pub fn minute(ui: &AppWindow) {
    use chrono::{Datelike, Timelike};
    crate::awidgets::minute(ui);
    // the usual apps change with the hour and with what was opened
    if ui.global::<crate::Wm>().get_picking() == 0 && with(|n| n.items.iter().any(|i| i.kind == "apps")) {
        ui.global::<crate::Nx>().invoke_suggest_now();
    }
    let now = chrono::Local::now();
    let wm = ui.global::<Wm>();
    let tr = |s: &str| crate::i18n::tr(s);
    let m = moon(now.timestamp());
    wm.set_moon(m);
    wm.set_moon_name(tr(MOONS[(m * 8.0).round() as usize % 8]).into());
    let day = now.num_days_from_ce() as i64;
    let (y, mo, d) = hijri(day - 719_163);
    wm.set_hijri_day(d.to_string().into());
    wm.set_hijri_month(format!("{} {}", tr(HIJRI[(mo - 1) as usize]), y).into());
    wm.set_day_frac((now.hour() * 60 + now.minute()) as f32 / 1440.0);
    let long = if now.date_naive().leap_year() { 366 } else { 365 };
    wm.set_year_day(now.ordinal() as i32);
    wm.set_year_days(long);
    if let Some(st) = crate::controller::shared() {
        if let Ok(s) = st.try_borrow() {
            wm.set_water_count(glasses(s.store.data.prefs.get("w_water"), day));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: Grid = Grid { cols: 6, rows: 9 };

    fn apart(v: &[Place], g: Grid) {
        for (i, a) in v.iter().enumerate() {
            assert!(a.c >= 0 && a.r >= 0 && a.c + a.w <= g.cols && a.r + a.h <= g.rows, "{a:?}");
            assert!(v[i + 1..].iter().all(|b| !a.hits(b)), "{v:?}");
        }
    }

    #[test]
    fn written_and_read_back() {
        let v = first();
        assert_eq!(parse(&format(&v)), v);
        assert!(parse("").is_empty());
        assert!(parse("1|nothing||0,0,0,1,1|0,0,0,1,1;x;2|cal||0,0|1").is_empty());
        assert!(parse("1|cal||0,0,0,999999999,2|0,0,0,2,2").is_empty());
    }

    #[test]
    fn the_first_home_stands_on_both_sides() {
        let v = first();
        for (side, g) in [(0, UP), (1, Grid { cols: 10, rows: 5 })] {
            let at = settle(&v, side, g, None);
            apart(&at, g);
            // nothing had to move
            assert_eq!(at, v.iter().map(|i| i.at[side]).collect::<Vec<_>>());
        }
    }

    #[test]
    fn every_kind_fits_any_grid() {
        let list = KINDS.iter().map(|k| k.id).collect::<Vec<_>>().join(",");
        let v = from_list(&list);
        assert_eq!(v.len(), KINDS.len());
        for g in [Grid { cols: 3, rows: 1 }, UP, Grid { cols: 10, rows: 5 }, Grid { cols: 1, rows: 1 }] {
            apart(&settle(&v, 0, g, None), g);
        }
        for k in KINDS {
            assert!(k.min.0 <= k.def.0 && k.def.0 <= k.max.0 && k.min.1 <= k.def.1 && k.def.1 <= k.max.1, "{}", k.id);
        }
    }

    #[test]
    fn the_one_in_the_hand_wins() {
        let mut v = first();
        v[1].at[0] = Place { p: 0, c: 0, r: 0, w: 2, h: 2 };
        let at = settle(&v, 0, UP, Some(2));
        apart(&at, UP);
        assert_eq!(at[1], Place { p: 0, c: 0, r: 0, w: 2, h: 2 });
        assert_ne!(at[0], v[0].at[0]);
        // the ones not in the way stay
        assert_eq!(at[2], v[2].at[0]);
    }

    #[test]
    fn icons_flow_around() {
        let v = first();
        let at = settle(&v, 0, UP, None);
        let (cells, pages) = icon_cells(&at, 30, UP);
        assert_eq!(cells[0], 30);
        assert_eq!((cells[23], cells[24]), (53, 54));
        assert_eq!(pages, 2);
        // a widget alone on a later page keeps that page
        let far = [Place { p: 3, c: 0, r: 0, w: 2, h: 2 }];
        assert_eq!(icon_cells(&far, 2, UP), (vec![0, 1], 4));
    }

    #[test]
    fn icons_stay_where_they_are_put() {
        let g = UP;
        let w = [Place { p: 0, c: 0, r: 0, w: 6, h: 2 }];
        // one low on the page, one on the next, one never placed
        let (cells, pages) = icon_spots(&w, &[Some((0, 5, 8)), Some((1, 2, 3)), None], &[], g);
        assert_eq!((cells, pages), (vec![53, 54 + 20, 12], 2));
        // under a widget: the nearest free place, and nobody twice in one
        let (cells, _) = icon_spots(&w, &[Some((0, 1, 1)), Some((0, 1, 1))], &[], g);
        assert_eq!(cells[0], 13);
        assert_ne!(cells[0], cells[1]);
        // the one in the hand gets the place, the other makes room
        let (cells, _) = icon_spots(&w, &[Some((0, 3, 4)), Some((0, 3, 4))], &[1], g);
        assert_eq!(cells[1], 27);
        assert_ne!(cells[0], 27);
        // a smaller grid: all of them still somewhere, apart
        let want: Vec<_> = (0..40).map(|i| Some((0, i % 6, i / 6))).collect();
        let (mut cells, _) = icon_spots(&[], &want, &[], Grid { cols: 3, rows: 3 });
        cells.sort();
        cells.dedup();
        assert_eq!(cells.len(), 40);
    }

    #[test]
    fn moon_and_hijri() {
        // full moon 13 January 2025 22:27 UTC, new moon 29 January 2025 12:36
        assert!((moon(1_736_807_220) - 0.5).abs() < 0.03);
        let n = moon(1_738_154_160);
        assert!(n < 0.03 || n > 0.97);
        // 1 Muharram 1446: 8 July 2024 by this calendar (7 or 8 as sighted). 1 Ramadan 1446: 1 March 2025
        let (y, m, d) = hijri(19_912);
        assert_eq!((y, m), (1446, 1));
        assert!(d <= 2);
        let (y, m, d) = hijri(20_148);
        assert!((y, m) == (1446, 9) && d <= 2 || (y, m, d) == (1446, 8, 29), "{y} {m} {d}");
    }

    #[test]
    fn water_starts_again_each_day() {
        assert_eq!(glasses(Some(&"10,3".into()), 10), 3);
        assert_eq!(glasses(Some(&"10,3".into()), 11), 0);
        assert_eq!(glasses(None, 11), 0);
    }
}
