//! NOXEN Store: every Android app of F-Droid (fdroid.rs) in shelves like a
//! shop, the Linux apps, NOXEN's own apps, updates and what is installed.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::PathBuf;

use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use crate::controller::{self, removed, FIXED_APPS, REMOVED, SYSTEM_APPS};
use crate::fdroid::{App, Catalog};
use crate::{AppWindow, StoreFact, StoreG, StoreItem, StoreShelf};

/// Shown first, one a day on Today: good on a tablet, no Google in them
const PICKED: [&str; 24] = [
    "org.schabi.newpipe",
    "org.videolan.vlc",
    "app.organicmaps",
    "org.wikipedia",
    "de.danoeh.antennapod",
    "org.koreader.launcher.fdroid",
    "org.breezyweather",
    "com.github.libretube",
    "org.localsend.localsend_app",
    "com.beemdevelopment.aegis",
    "org.tasks",
    "org.fossify.gallery",
    "org.fossify.musicplayer",
    "org.fossify.calendar",
    "org.fossify.notes",
    "net.gsantner.markor",
    "com.fsck.k9",
    "com.keylesspalace.tusky",
    "org.thunderdog.challegram",
    "com.nextcloud.client",
    "de.markusfisch.android.binaryeye",
    "com.aurora.store",
    "org.fdroid.fdroid",
    "com.termux",
];

#[derive(Default)]
struct St {
    cat: Catalog,
    /// package -> (status text, progress 0..1)
    busy: HashMap<String, (String, f32)>,
    icons: HashMap<String, Image>,
    /// icons already asked for (some apps have none)
    asked: HashSet<String>,
    loaded: bool,
    /// how many catalogs came in so far
    made: u32,
}

thread_local! {
    static ST: RefCell<St> = RefCell::new(St::default());
}

fn dir() -> PathBuf {
    let d = crate::media::cache_dir().join("store");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// versionCode of every installed Android app
fn codes() -> HashMap<String, u64> {
    crate::art::list().into_iter().map(|i| (i.package, i.code)).collect()
}

fn has_update(a: &App, inst: &[String], codes: &HashMap<String, u64>) -> bool {
    a.code > 0 && inst.contains(&a.id) && codes.get(&a.id).is_some_and(|c| *c > 0 && a.code > *c)
}

/// One install at a time (1 GB of RAM): Install, Update and Update all queue here
static QUEUE: std::sync::Mutex<std::collections::VecDeque<App>> = std::sync::Mutex::new(std::collections::VecDeque::new());
static REFRESHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static REPO_LOADING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static WORKER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn enqueue(app: App) {
    {
        let mut q = QUEUE.lock().unwrap();
        if q.iter().any(|a| a.id == app.id) {
            return;
        }
        set_busy(&app.id, Some(("Waiting…".into(), 0.0)));
        q.push_back(app);
    }
    if WORKER.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| loop {
        let next = {
            let mut q = QUEUE.lock().unwrap();
            let n = q.pop_front();
            if n.is_none() {
                WORKER.store(false, std::sync::atomic::Ordering::SeqCst);
            }
            n
        };
        let Some(app) = next else { break };
        install_blocking(app);
    });
}

fn size_text(b: u64) -> String {
    if b >= 1 << 20 {
        format!("{:.0} MB", b as f64 / 1048576.0)
    } else {
        format!("{} KB", (b / 1024).max(1))
    }
}

fn installed_android() -> Vec<String> {
    crate::system::android_apps().into_iter().map(|(p, _, _)| p).collect()
}

/// Load the removed system apps from prefs (call at start)
pub fn load_prefs(prefs: &std::collections::BTreeMap<String, String>) {
    if let (Some(v), Ok(mut o)) = (prefs.get("optional_on"), controller::OPTIONAL_ON.lock()) {
        *o = v.split(',').filter(|s| !s.is_empty()).map(String::from).collect();
    }
    if let Some(v) = prefs.get("removed_apps") {
        if let Ok(mut r) = REMOVED.lock() {
            // a built-in app removed by an older version comes back (Clock)
            *r = v.split(',').filter(|s| !s.is_empty() && !FIXED_APPS.contains(s)).map(String::from).collect();
        }
    }
}

fn today() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() / 86400).unwrap_or(0)
}

/// Two colours for an app with none of its own yet: always the same for it
fn hue(id: &str) -> i32 {
    (id.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) % 8) as i32
}

fn android_item(st: &St, a: &App, inst: &[String], codes: &HashMap<String, u64>) -> StoreItem {
    let (action, busy, progress) = match st.busy.get(&a.id) {
        Some((t, p)) => (t.clone(), true, *p),
        None if has_update(a, inst, codes) => ("Update".to_string(), false, 0.0),
        None if inst.contains(&a.id) => ("Open".to_string(), false, 0.0),
        None => ("Install".to_string(), false, 0.0),
    };
    let icon = st.icons.get(&a.id).cloned();
    StoreItem {
        id: a.id.clone().into(),
        glyph: SharedString::default(),
        name: a.name.clone().into(),
        summary: a.summary.clone().into(),
        category: a.category.clone().into(),
        version: a.version.clone().into(),
        size: size_text(a.size).into(),
        has_icon: icon.is_some(),
        icon: icon.unwrap_or_default(),
        action: action.into(),
        busy,
        progress,
        fixed: false,
        hue: hue(&a.id),
        initial: initial(&a.name),
    }
}

/// A made-up catalog, for the pictures of the interface
#[cfg(feature = "screens")]
pub fn demo(ui: &AppWindow) {
    let names = ["Lumen Player", "Paper Notes", "Orbit Maps", "Tide Weather", "Quill Reader", "Stack Run", "Echo Podcasts", "Field Guide", "Block Garden", "Night Sky", "Loop Studio", "Penny Budget", "Knight Path", "Swift Mail", "Vault Keys", "Trail Log"];
    let what = ["Plays every video and song", "Write, draw and sort ideas", "Maps that work offline", "Clear forecasts, no ads", "Books and comics on a big screen", "One more jump, every time", "Shows for the road", "Birds, trees and stones around you", "Grow a garden of blocks", "The stars over your head"];
    let cats = ["Multimedia", "Writing", "Navigation", "Internet", "Reading", "Games"];
    let apps = (0..72usize)
        .map(|i| App {
            id: format!("org.demo.app{i}"),
            name: if i < 16 { names[i].into() } else { format!("{} {}", names[i % 16], i / 16 + 1) },
            summary: what[i % 10].into(),
            category: cats[i % 6].into(),
            version: "2.4".into(),
            code: 1,
            size: (3 + i as u64 % 40) << 20,
            description: "Made for a big screen and quick on a small processor.\n\n• Works offline\n• No ads, no account\n• Free and open source".into(),
            author: "Demo".into(),
            license: "GPL-3.0".into(),
            day: 20_000,
            ..Default::default()
        })
        .collect();
    ST.with(|st| {
        let mut st = st.borrow_mut();
        st.cat = Catalog { apps };
        st.loaded = true;
    });
    wire(ui);
    push(ui);
}

/// The letter on the tile of an app with no icon
fn initial(name: &str) -> SharedString {
    name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_default().into()
}

fn is_game(a: &App) -> bool {
    a.category.contains("Game")
}

/// The apps of one shelf or category page
fn shelf_apps<'a>(st: &'a St, key: &str) -> Vec<&'a App> {
    let all = st.cat.apps.iter();
    match key {
        "new" => all.filter(|a| !is_game(a)).take(300).collect(),
        "games" => all.filter(|a| is_game(a)).collect(),
        // small and quick on this tablet
        "small" => all.filter(|a| is_game(a) && a.size < 8 << 20).collect(),
        "picked" => PICKED.iter().filter_map(|id| st.cat.apps.iter().find(|a| a.id == *id)).collect(),
        c => all.filter(|a| a.category == c).collect(),
    }
}

/// Every list on screen that shows an app
fn models(g: &StoreG) -> Vec<ModelRc<StoreItem>> {
    let mut v = vec![g.get_today(), g.get_results(), g.get_updates(), g.get_linux(), g.get_system(), g.get_installed()];
    for s in [g.get_shelves(), g.get_game_shelves()] {
        v.extend(s.iter().map(|s| s.items));
    }
    v
}

/// One app changed (its icon came, its download went on): only its rows
fn patch(ui: &AppWindow, id: &str, f: impl Fn(&mut StoreItem)) {
    let g = ui.global::<StoreG>();
    for m in models(&g) {
        for i in 0..m.row_count() {
            if let Some(mut it) = m.row_data(i).filter(|it| it.id.as_str() == id) {
                f(&mut it);
                m.set_row_data(i, it);
            }
        }
    }
    let mut d = g.get_detail();
    if d.id.as_str() == id {
        f(&mut d);
        g.set_detail(d);
    }
}

fn model(v: Vec<StoreItem>) -> ModelRc<StoreItem> {
    ModelRc::new(VecModel::from(v))
}

thread_local! {
    /// what the lists on screen were made from
    static MADE: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Everything the lists depend on, in one line
fn state_key(ui: &AppWindow) -> String {
    let mut inst: Vec<(String, u64)> = codes().into_iter().collect();
    inst.sort();
    let gone = REMOVED.lock().map(|r| r.join(",")).unwrap_or_default();
    let own = controller::OPTIONAL_ON.lock().map(|r| r.join(",")).unwrap_or_default();
    let (made, n, mut busy) = ST.with(|st| {
        let st = st.borrow();
        (st.made, st.cat.apps.len(), st.busy.keys().cloned().collect::<Vec<_>>())
    });
    busy.sort();
    format!(
        "{made} {n} {} {} {gone} {own} {inst:?} {busy:?} {:?} {} {}",
        today(),
        crate::i18n::current(),
        crate::linux_apps::apps_stamp(),
        crate::linux_apps::repo_ready(),
        ui.global::<crate::Sys>().get_update_progress() >= 0.0
    )
}

pub fn push(ui: &AppWindow) {
    if TIDIED.with(|t| t.get()) {
        return;
    }
    let t0 = std::time::Instant::now();
    let key = state_key(ui);
    MADE.with(|m| *m.borrow_mut() = key);
    push_all(ui);
    let took = t0.elapsed().as_millis();
    if took >= 12 {
        eprintln!("store: lists made in {took} ms");
    }
}

fn push_all(ui: &AppWindow) {
    // which part takes the time, when a part does
    let mut last = std::time::Instant::now();
    let mut part = move |name: &str| {
        let took = last.elapsed().as_millis();
        if took >= 8 {
            eprintln!("store: {name} in {took} ms");
        }
        last = std::time::Instant::now();
    };
    let g = ui.global::<StoreG>();
    let inst = installed_android();
    let codes = codes();
    part("what is installed");
    ST.with(|st| {
        let st = st.borrow();
        let item = |a: &App| android_item(&st, a, &inst, &codes);
        let shelf = |title: &str, key: &str| {
            let v: Vec<StoreItem> = shelf_apps(&st, key).into_iter().take(12).map(|a| item(a)).collect();
            (!v.is_empty()).then(|| StoreShelf { title: crate::i18n::tr(title).into(), key: key.into(), items: model(v) })
        };
        // the categories, the fullest first
        let mut count: Vec<(String, usize)> = Vec::new();
        for a in st.cat.apps.iter().filter(|a| !is_game(a)) {
            match count.iter_mut().find(|c| c.0 == a.category) {
                Some(c) => c.1 += 1,
                None => count.push((a.category.clone(), 1)),
            }
        }
        count.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let mut shelves: Vec<StoreShelf> = [shelf("Picked for NOXEN", "picked"), shelf("New and updated", "new")].into_iter().flatten().collect();
        shelves.extend(count.iter().filter(|c| c.1 >= 3).filter_map(|c| shelf(&c.0, &c.0)));
        g.set_shelves(ModelRc::new(VecModel::from(shelves)));
        let games: Vec<StoreShelf> = [shelf("New games", "games"), shelf("Small and quick", "small")].into_iter().flatten().collect();
        g.set_game_shelves(ModelRc::new(VecModel::from(games)));
        part("the shelves");
        // Today: a new page every day
        let day = today() as usize;
        let picked = shelf_apps(&st, "picked");
        let play = shelf_apps(&st, "small");
        let mut now: Vec<StoreItem> = Vec::new();
        if !picked.is_empty() {
            now.extend((0..picked.len().min(5)).map(|i| item(picked[(day + i * 5) % picked.len()])));
        }
        if !play.is_empty() {
            now.insert(now.len().min(1), item(play[day % play.len().min(60)]));
        }
        let mut seen = HashSet::new();
        now.retain(|a| seen.insert(a.id.clone()));
        g.set_today(model(now));
        let ups: Vec<StoreItem> = st.cat.apps.iter().filter(|a| has_update(a, &inst, &codes)).map(|a| item(a)).collect();
        g.set_updates(model(ups));
        // what is installed: from the Store or from a file
        let have: Vec<StoreItem> = crate::art::list()
            .into_iter()
            .map(|i| match st.cat.apps.iter().find(|a| a.id == i.package) {
                Some(a) => item(a),
                None => {
                    let icon = crate::art::icon(&i.package).and_then(|p| store_icon(&p));
                    StoreItem {
                        hue: hue(&i.package),
                        initial: initial(&i.name),
                        id: i.package.into(),
                        name: i.name.into(),
                        summary: crate::i18n::tr("Installed from a file").into(),
                        version: i.version.into(),
                        has_icon: icon.is_some(),
                        icon: icon.unwrap_or_default(),
                        action: "Open".into(),
                        ..Default::default()
                    }
                }
            })
            .collect();
        g.set_installed(model(have));
    });
    part("today, updates, installed");
    push_linux(ui);
    part("the Linux page");
    // NOXEN apps: the ones not on the phone first (to add), then the rest.
    // Each has its own version; its update comes with NOXEN OS
    let sys = ui.global::<crate::Sys>();
    let os_busy = sys.get_update_progress() >= 0.0;
    let os_p = sys.get_update_progress().max(0.0);
    let mut order: Vec<&(&str, &str, bool)> = SYSTEM_APPS.iter().filter(|a| removed(a.0)).collect();
    order.extend(SYSTEM_APPS.iter().filter(|a| !removed(a.0)));
    let system: Vec<StoreItem> = order.into_iter().filter(|a| controller::supported(a.0)).map(|(id, name, _)| sys_item(ui, id, name, os_busy, os_p)).collect();
    // their updates on the Updates page too, after the Android ones
    let mut ups: Vec<StoreItem> = g.get_updates().iter().collect();
    ups.extend(system.iter().filter(|a| a.action.as_str() == "Update" || (a.busy && crate::appinfo::update(&a.id[4..]).is_some())).cloned());
    g.set_updates(ModelRc::new(VecModel::from(ups)));
    g.set_system(model(system));
    push_results(ui);
    part("NOXEN's own and the results");
    // the open app page follows its row (Open after an install)
    if g.get_detail_open() {
        let cur = g.get_detail().id;
        let row = item_of(ui, cur.as_str());
        if let Some(it) = row {
            g.set_detail(it);
        }
    }
}

/// The page of Linux apps alone. The repositories' list comes a moment after
/// the Store opens: with it every list was made again and the page on screen
/// built twice, 110 and 75 ms in the middle of the opening (24/12)
fn push_linux(ui: &AppWindow) {
    let g = ui.global::<StoreG>();
    ST.with(|st| {
        let st = st.borrow();
        // Linux apps: curated, from the system's repositories
        let ic = ui.global::<crate::Icons>();
        let glyph_for = |c: &crate::linux_apps::Curated| match c.pkg {
            "amberol" => ic.get_music_f(),
            "foliate" => ic.get_doc_f(),
            "tuba" => ic.get_message_f(),
            "dialect" => ic.get_language_f(),
            "gnome-text-editor" => ic.get_edit_f(),
            "gnome-console" => ic.get_code_f(),
            "gnome-chess" => ic.get_star_f(),
            "loupe" => ic.get_picture_f(),
            "gnome-weather" => ic.get_sun_f(),
            "gnome-sudoku" => ic.get_keypad_f(),
            "gnome-mines" => ic.get_flag_f(),
            "warp" => ic.get_send_f(),
            "flare" | "dino" => ic.get_message_f(),
            "komikku" => ic.get_doc_f(),
            "solanum" => ic.get_timer_f(),
            "gnome-sound-recorder" => ic.get_mic_f(),
            "file-roller" => ic.get_folder_f(),
            "gnome-contacts" => ic.get_users_f(),
            "gcolor3" | "pinta" => ic.get_palette_f(),
            "font-manager" => ic.get_font_f(),
            "decoder" => ic.get_apps_f(),
            "metadata-cleaner" => ic.get_privacy_f(),
            "obfuscate" => ic.get_visibility_f(),
            "curtail" => ic.get_picture_f(),
            "baobab" => ic.get_storage_f(),
            "resources" => ic.get_chip_f(),
            "gnome-disk-utility" => ic.get_disk_f(),
            // the rest by what they are for, never one sign for all
            _ => match c.category {
                "Music" => ic.get_music_f(),
                "Video" => ic.get_video_f(),
                "Books" => ic.get_doc_f(),
                "Social" => ic.get_message_f(),
                "Photos" => ic.get_picture_f(),
                "Creative" => ic.get_edit_f(),
                "Productivity" => ic.get_check_f(),
                "System" => ic.get_gear_f(),
                "Games" => ic.get_star_f(),
                _ => ic.get_shapes_f(),
            },
        };
        let linux: Vec<StoreItem> = crate::linux_apps::CURATED
            .iter()
            .filter(|c| !c.hidden || crate::linux_apps::installed(c))
            .map(|c| {
                let id = crate::linux_apps::shell_id(c.pkg);
                let inst = crate::linux_apps::installed(c);
                let (action, busy, progress) = match st.busy.get(&id) {
                    Some((t, p)) => (t.clone(), true, *p),
                    None if inst => ("Open".to_string(), false, 0.0),
                    None => ("Install".to_string(), false, 0.0),
                };
                let icon = if inst { crate::linux_apps::icon(c).and_then(|p| slint::Image::load_from_path(&p).ok()) } else { None };
                StoreItem {
                    id: id.into(),
                    glyph: glyph_for(c),
                    name: c.name.into(),
                    summary: c.summary.into(),
                    category: "Picked for touch".into(),
                    version: SharedString::default(),
                    size: SharedString::default(),
                    has_icon: icon.is_some(),
                    icon: icon.unwrap_or_default(),
                    action: action.into(),
                    busy,
                    progress,
                    fixed: false,
                    hue: hue(c.pkg),
                    initial: SharedString::default(),
                }
            })
            .collect();
        // then every other graphical app the repositories offer, A to Z
        let mut linux = linux;
        let picked = linux.len();
        if crate::linux_apps::repo_ready() {
            let have = crate::linux_apps::installed_set();
            let curated: Vec<&str> = crate::linux_apps::CURATED.iter().map(|c| c.pkg).collect();
            for r in crate::linux_apps::repo_apps() {
                if curated.contains(&r.pkg.as_str()) {
                    continue;
                }
                let id = crate::linux_apps::repo_id(&r.pkg);
                let inst = have.contains(&r.pkg);
                let (action, busy, progress) = match st.busy.get(&id) {
                    Some((t, p)) => (t.clone(), true, *p),
                    None if inst => ("Open".to_string(), false, 0.0),
                    None => ("Install".to_string(), false, 0.0),
                };
                linux.push(StoreItem {
                    id: id.into(),
                    glyph: match r.kind { "Game" => ic.get_star_f(), "Qt" => ic.get_apps_f(), _ => ic.get_code_f() },
                    name: r.pkg.clone().into(),
                    summary: r.desc.clone().into(),
                    category: match r.kind { "Game" => "Games", "Qt" => "Qt and KDE apps", _ => "GTK and GNOME apps" }.into(),
                    version: SharedString::default(),
                    size: if r.size > 0 { size_text(r.size).into() } else { SharedString::default() },
                    has_icon: false,
                    icon: Image::default(),
                    action: action.into(),
                    busy,
                    progress,
                    fixed: false,
                    hue: hue(&r.pkg),
                    initial: SharedString::default(),
                });
            }
            // one heading per kind: games, GTK, Qt, each A to Z
            linux[picked..].sort_by(|a, b| a.category.cmp(&b.category).then_with(|| a.name.cmp(&b.name)));
        } else if SEEN.with(|s| s.get()).is_some_and(|t| t.elapsed() < KEEP) && !REPO_LOADING.swap(true, std::sync::atomic::Ordering::Relaxed) {
            std::thread::spawn(|| {
                let _ = crate::linux_apps::repo_apps();
                REPO_LOADING.store(false, std::sync::atomic::Ordering::Relaxed);
                with_ui(|ui| {
                    push_linux(ui);
                    push_results(ui);
                    let key = state_key(ui);
                    MADE.with(|m| *m.borrow_mut() = key);
                });
            });
        }
        g.set_linux(model(linux));
    });
}

/// An app as it stands now, wherever it is in the Store
fn item_of(ui: &AppWindow, id: &str) -> Option<StoreItem> {
    let a = ST.with(|st| {
        let st = st.borrow();
        st.cat.apps.iter().find(|a| a.id == id).map(|a| android_item(&st, a, &installed_android(), &codes()))
    });
    a.or_else(|| {
        let g = ui.global::<StoreG>();
        [g.get_linux(), g.get_system(), g.get_installed()].iter().find_map(|m| m.iter().find(|i| i.id.as_str() == id))
    })
}

/// The list of a category page or of a search
fn push_results(ui: &AppWindow) {
    let g = ui.global::<StoreG>();
    let (key, q) = (g.get_cat().to_string(), g.get_query().trim().to_lowercase());
    let mut out: Vec<StoreItem> = Vec::new();
    if !q.is_empty() || !key.is_empty() {
        let (inst, codes) = (installed_android(), codes());
        ST.with(|st| {
            let st = st.borrow();
            if q.is_empty() {
                out.extend(shelf_apps(&st, &key).into_iter().map(|a| android_item(&st, a, &inst, &codes)));
                return;
            }
            // by name first, then the ones that speak of it
            let mut hits: Vec<(u8, &App)> = st
                .cat
                .apps
                .iter()
                .filter_map(|a| {
                    let n = a.name.to_lowercase();
                    let rank = if n.starts_with(&q) { 0 } else if n.contains(&q) { 1 } else if a.summary.to_lowercase().contains(&q) || a.category.to_lowercase().contains(&q) || a.id.contains(&q) { 2 } else { return None };
                    Some((rank, a))
                })
                .collect();
            hits.sort_by_key(|h| h.0);
            out.extend(hits.into_iter().take(400).map(|(_, a)| android_item(&st, a, &inst, &codes)));
        });
        if !q.is_empty() {
            let hit = |a: &StoreItem| a.name.to_lowercase().contains(&q) || a.summary.to_lowercase().contains(&q);
            let own: Vec<StoreItem> = g.get_system().iter().filter(|a| hit(a)).collect();
            out.splice(0..0, own);
            out.extend(g.get_linux().iter().filter(|a| hit(a)));
        }
    }
    g.set_results(model(out));
}

// ---------- Icons: fetched when their row is on screen ----------

static ICONS: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());
static ICON_THREADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn icon_file(id: &str) -> PathBuf {
    dir().join(format!("{id}-v3.png"))
}

/// A picture off the net or the card: decoded away from the interface
fn fetch_picture(url: &str, file: &std::path::Path, side: u32) -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    if !file.exists() {
        if !url.starts_with("https://") {
            return None;
        }
        let mut b = Vec::new();
        ureq::get(url).timeout(std::time::Duration::from_secs(20)).call().ok()?.into_reader().take(6 << 20).read_to_end(&mut b).ok()?;
        let im = image::load_from_memory(&b).ok()?;
        // small on the card: read back in no time
        im.thumbnail(side, side).to_rgba8().save_with_format(file, image::ImageFormat::Png).ok()?;
    }
    let im = match image::load_from_memory(&std::fs::read(file).ok()?) {
        Ok(im) => im.to_rgba8(),
        Err(_) => {
            // half written: fetched again next time
            let _ = std::fs::remove_file(file);
            return None;
        }
    };
    Some(slint::SharedPixelBuffer::clone_from_slice(im.as_raw(), im.width(), im.height()))
}

/// The corners of an icon round and a thin edge, in its own pixels
fn cut_corners(mut px: slint::SharedPixelBuffer<slint::Rgba8Pixel>) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    let (w, h) = (px.width() as usize, px.height() as usize);
    if w < 8 || h < 8 {
        return px;
    }
    let (hw, hh) = (w as f32 / 2.0, h as f32 / 2.0);
    let r = w.min(h) as f32 * 0.235;
    let edge = (w.min(h) as f32 / 60.0).max(1.0);
    for (i, p) in px.make_mut_slice().iter_mut().enumerate() {
        // how far outside the round shape this pixel is
        let dx = ((i % w) as f32 + 0.5 - hw).abs() - (hw - r);
        let dy = ((i / w) as f32 + 0.5 - hh).abs() - (hh - r);
        let d = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
        let inside = (0.5 - d).clamp(0.0, 1.0);
        // grey at 16 %: to be seen on white and on black
        let line = (d + edge + 0.5).clamp(0.0, 1.0) * 0.16;
        let a = p.a as f32 / 255.0;
        let out = a + (1.0 - a) * line;
        if out > 0.0 {
            for c in [&mut p.r, &mut p.g, &mut p.b] {
                *c = ((*c as f32 * a * (1.0 - line) + 128.0 * (line * a + (1.0 - a) * line)) / out).round().clamp(0.0, 255.0) as u8;
            }
        }
        p.a = (out * inside * 255.0).round() as u8;
    }
    px
}

/// An icon kept on the card by an app, as the Store shows it
fn store_icon(p: &std::path::Path) -> Option<Image> {
    let im = image::open(p).ok()?.thumbnail(144, 144).to_rgba8();
    Some(Image::from_rgba8(cut_corners(slint::SharedPixelBuffer::clone_from_slice(im.as_raw(), im.width(), im.height()))))
}

#[cfg(test)]
mod corner_tests {
    #[test]
    fn an_icon_loses_its_corners_only() {
        let white = slint::SharedPixelBuffer::clone_from_slice(&[255u8; 100 * 100 * 4], 100, 100);
        let px = super::cut_corners(white);
        let at = |x: usize, y: usize| px.as_slice()[y * 100 + x];
        assert_eq!(at(0, 0).a, 0);
        assert_eq!(at(99, 99).a, 0);
        assert_eq!((at(50, 50).r, at(50, 50).a), (255, 255));
        assert!(at(50, 0).a > 200 && at(50, 0).r < 250);
    }
}

fn want_icon(id: &str) {
    let url = ST.with(|st| {
        let mut st = st.borrow_mut();
        if !st.asked.insert(id.to_string()) {
            return None;
        }
        st.cat.apps.iter().find(|a| a.id == id).map(|a| a.icon.clone())
    });
    let Some(url) = url.filter(|u| !u.is_empty()) else { return };
    ICONS.lock().unwrap_or_else(|e| e.into_inner()).push((id.to_string(), url));
    use std::sync::atomic::Ordering::SeqCst;
    if ICON_THREADS.fetch_add(1, SeqCst) >= 3 {
        ICON_THREADS.fetch_sub(1, SeqCst);
        return;
    }
    std::thread::spawn(|| {
        loop {
            // the last asked first: what is on screen now
            let next = ICONS.lock().unwrap_or_else(|e| e.into_inner()).pop();
            let Some((id, url)) = next else { break };
            let Some(px) = fetch_picture(&url, &icon_file(&id), 144).map(cut_corners) else { continue };
            with_ui(move |ui| {
                let img = Image::from_rgba8(px);
                ST.with(|st| {
                    let mut st = st.borrow_mut();
                    if st.icons.len() > 500 {
                        st.icons.clear();
                        st.asked.clear();
                    }
                    st.icons.insert(id.clone(), img.clone());
                });
                patch(ui, &id, |it| {
                    it.icon = img.clone();
                    it.has_icon = true;
                });
            });
        }
        ICON_THREADS.fetch_sub(1, SeqCst);
    });
}

/// One NOXEN app as a Store row: Open, Install (not on the phone) or Update
fn sys_item(ui: &AppWindow, id: &str, name: &str, os_busy: bool, os_p: f32) -> StoreItem {
    let info = crate::appinfo::local(id);
    let up = crate::appinfo::update(id);
    let gone = removed(id);
    let (action, busy, progress) = if gone {
        ("Install", false, 0.0)
    } else if up.is_some() && os_busy {
        (if controller::apps_release() { "Updating" } else { "Updating with NOXEN OS" }, true, os_p)
    } else if up.is_some() {
        ("Update", false, 0.0)
    } else {
        ("Open", false, 0.0)
    };
    let summary = info.about.split(". ").next().unwrap_or("").trim_end_matches('.').to_string();
    StoreItem {
        id: format!("sys:{id}").into(),
        glyph: controller::glyph(ui, id),
        name: name.into(),
        summary: summary.into(),
        category: if controller::OPTIONAL_APPS.contains(&id) { "System app" } else { "System app  ·  built in" }.into(),
        version: info.version.clone().into(),
        size: format!("v{}", up.as_ref().map(|u| format!("{} → {}", info.version, u.version)).unwrap_or(info.version)).into(),
        icon: Image::default(),
        has_icon: false,
        action: action.into(),
        busy,
        progress,
        fixed: FIXED_APPS.contains(&id),
        hue: hue(id),
        initial: SharedString::default(),
    }
}

/// Pictures of a NOXEN app for its Store page: rendered from the shell itself
/// at build time (/usr/share/noxen/shots, or NOXEN_SHOTS in the previews)
fn sys_shots(id: &str) -> Vec<Image> {
    let dir = std::env::var("NOXEN_SHOTS").unwrap_or_else(|_| "/usr/share/noxen/shots".into());
    (0..4)
        .filter_map(|i| {
            ["jpg", "png"].iter().find_map(|e| {
                let p = std::path::Path::new(&dir).join(format!("{id}-{i}.{e}"));
                p.exists().then(|| Image::load_from_path(&p).ok()).flatten()
            })
        })
        .collect()
}

/// Store: Check for updates, from a NOXEN app's options
pub fn check_now(ui: &AppWindow) {
    ST.with(|st| st.borrow_mut().loaded = false);
    refresh(ui);
    controller::check_os_update(ui);
}

fn with_ui(f: impl FnOnce(&AppWindow) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = controller::ui_handle() {
            f(&ui);
        }
    });
}

fn set_busy(id: &str, text: Option<(String, f32)>) {
    let id = id.to_string();
    with_ui(move |ui| {
        ST.with(|st| {
            let mut st = st.borrow_mut();
            match &text {
                Some(t) => st.busy.insert(id.clone(), t.clone()),
                None => st.busy.remove(&id),
            };
        });
        match text {
            Some((t, p)) => patch(ui, &id, |it| {
                it.action = t.as_str().into();
                it.busy = true;
                it.progress = p;
            }),
            None => push(ui),
        }
    });
}

/// Is the list on the card from today
fn fresh(p: &std::path::Path) -> bool {
    p.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e.as_secs() < 20 * 3600)
}

thread_local! {
    /// when the Store was last on the screen
    static SEEN: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
    static TIDY: slint::Timer = slint::Timer::default();
    /// the catalog was given back: no lists are made from the empty one
    static TIDIED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
const KEEP: std::time::Duration = std::time::Duration::from_secs(300);

/// The Store closed for five minutes gives its catalog back: thousands of
/// apps with their texts and icons. Opened again it reads its file. What is
/// installed and what has an update stays
fn tidy(ui: &AppWindow) {
    if SEEN.with(|s| s.get()).is_some_and(|t| t.elapsed() < KEEP) || WORKER.load(std::sync::atomic::Ordering::SeqCst) || REFRESHING.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let done = ST.with(|st| {
        let mut st = st.borrow_mut();
        if !st.busy.is_empty() {
            return false;
        }
        st.cat = Catalog::default();
        st.icons = HashMap::new();
        st.asked = HashSet::new();
        st.loaded = false;
        true
    });
    if !done {
        return;
    }
    TIDIED.with(|t| t.set(true));
    crate::linux_apps::forget_repo();
    MADE.with(|m| m.borrow_mut().clear());
    let g = ui.global::<StoreG>();
    g.set_shelves(Default::default());
    g.set_game_shelves(Default::default());
    g.set_today(Default::default());
    g.set_linux(Default::default());
    g.set_results(Default::default());
    TIDY.with(|t| t.stop());
}

fn seen() {
    SEEN.with(|s| s.set(Some(std::time::Instant::now())));
}

fn watch() {
    TIDIED.with(|t| t.set(false));
    TIDY.with(|t| {
        if !t.running() {
            t.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(60), || {
                if let Some(ui) = controller::ui_handle() {
                    tidy(&ui);
                }
            });
        }
    });
}

fn refresh(ui: &AppWindow) {
    watch();
    // opened again with nothing new: the lists stay, made again they were a
    // stop of the whole interface as the Store came up
    if MADE.with(|m| *m.borrow() != state_key(ui)) {
        push(ui);
    }
    let g = ui.global::<StoreG>();
    if ST.with(|s| s.borrow().loaded) || REFRESHING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let empty = ST.with(|s| s.borrow().cat.apps.is_empty());
    g.set_loading(empty);
    let online = crate::perms::allowed("store", "net");
    std::thread::spawn(move || {
        // one file for each language: names and texts differ
        let lang = crate::i18n::current();
        let file = dir().join(format!("all-{}.json", lang.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>()));
        let show = |cat: Catalog| {
            with_ui(move |ui| {
                ST.with(|st| {
                    let mut st = st.borrow_mut();
                    st.cat = cat;
                    st.made += 1;
                });
                let g = ui.global::<StoreG>();
                g.set_loading(false);
                g.set_state("".into());
                push(ui);
            });
        };
        let mut have = !empty;
        if empty {
            if let Some(cat) = std::fs::File::open(&file).ok().and_then(|f| serde_json::from_reader::<_, Catalog>(std::io::BufReader::new(f)).ok()).filter(|c| !c.apps.is_empty()) {
                have = true;
                show(cat);
            }
        }
        let mut ok = have && fresh(&file);
        if !ok && online {
            let jar = dir().join("index.jar");
            let new = (|| -> Option<Catalog> {
                let mut r = ureq::get(crate::fdroid::INDEX).timeout(std::time::Duration::from_secs(300)).call().ok()?.into_reader().take(80 << 20);
                std::io::copy(&mut r, &mut std::fs::File::create(&jar).ok()?).ok()?;
                crate::fdroid::read_jar(&jar, &lang).filter(|c| !c.apps.is_empty())
            })();
            let _ = std::fs::remove_file(&jar);
            if let Some(cat) = new {
                let part = file.with_extension("new");
                if serde_json::to_string(&cat).ok().and_then(|t| std::fs::write(&part, t).ok()).is_some() {
                    let _ = std::fs::rename(&part, &file);
                }
                ok = true;
                show(cat);
            }
        }
        REFRESHING.store(false, std::sync::atomic::Ordering::SeqCst);
        with_ui(move |ui| {
            let g = ui.global::<StoreG>();
            g.set_loading(false);
            ST.with(|st| st.borrow_mut().loaded = ok);
            if !ok && !have {
                g.set_state(crate::i18n::tr("The Store needs the internet: connect to Wi-Fi").into());
            }
        });
    });
}

/// A Linux app from the Store: apk through the helper, progress from apk's
/// own progress lines, the app on the home when it is done
pub fn install_linux(pkg: &str) {
    if !crate::linux_apps::valid_pkg(pkg) {
        return;
    }
    let (id, name) = match crate::linux_apps::CURATED.iter().find(|c| c.pkg == pkg) {
        Some(c) => (crate::linux_apps::shell_id(c.pkg), c.name.to_string()),
        None => (crate::linux_apps::repo_id(pkg), pkg.to_string()),
    };
    let pkg = pkg.to_string();
    set_busy(&id, Some(("Downloading…".into(), 0.02)));
    controller::toast_any(&format!("Installing {name}"));
    controller::work_notif(&id, "store", &name, "Downloading…", Some(0.0));
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        // progress: apk writes "done/total" to the progress file
        let (done, id, name, pkg) = (done.clone(), id.clone(), name.clone(), pkg.clone());
        std::thread::spawn(move || {
            let f = crate::linux_apps::progress_file(&pkg);
            let _ = std::fs::remove_file(&f);
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(700));
                let t = std::fs::read_to_string(&f).unwrap_or_default();
                let p = t.lines().rev().find_map(|l| {
                    let (a, b) = l.trim().split_once('/')?;
                    let (a, b): (f32, f32) = (a.parse().ok()?, b.parse().ok()?);
                    (b > 0.0).then_some(a / b)
                });
                if let Some(p) = p {
                    let p = p.clamp(0.02, 0.98);
                    let text = if p < 0.9 { "Downloading…" } else { "Installing…" };
                    set_busy(&id, Some((text.into(), p)));
                    controller::work_notif(&id, "store", &name, text, Some(p));
                }
            }
        });
    }
    std::thread::spawn(move || {
        let ok = crate::system::helper(&["linux", "add", &pkg]);
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        let ok = ok && (crate::linux_apps::CURATED.iter().any(|c| c.pkg == pkg && crate::linux_apps::installed(c)) || crate::linux_apps::installed_set().contains(&pkg));
        set_busy(&id, None);
        if ok {
            controller::work_notif(&id, "store", &name, "Installed. Find it on the home screen", None);
            controller::toast_any(&format!("{name} installed"));
        } else {
            controller::work_notif(&id, "store", &name, "Install failed. Check the Wi-Fi and try again", None);
            controller::toast_any(&format!("{name}: install failed"));
        }
        with_ui(|ui| {
            if let Some(st) = controller::shared() {
                controller::push_apps(ui, &st.borrow());
            }
            push(ui);
        });
    });
}

pub fn uninstall_linux(id: &str) {
    // a Windows program: its icon goes, Windows' own list removes the rest
    // and a website added as an app is only its entry
    if crate::windows::mine(id) || crate::linux_apps::is_site(id) {
        #[cfg(feature = "native")]
        crate::ctl_wl::kill_app(id);
        if crate::linux_apps::is_site(id) {
            crate::linux_apps::remove_site(id);
        } else {
            crate::windows::forget(id);
        }
        controller::forget_catalog();
        let id = id.to_string();
        with_ui(move |ui| {
            if let Some(st) = controller::shared() {
                let mut s = st.borrow_mut();
                s.store.data.app_order.retain(|o| *o != id);
                s.store.data.dock.retain(|d| *d != id);
                s.recents.retain(|r| r.id.as_str() != id);
                s.store.save();
                controller::push_apps(ui, &s);
                controller::push_recents(ui, &s);
            }
        });
        return;
    }
    let (pkg, name) = match (crate::linux_apps::by_id(id), id.strip_prefix("linux.r.")) {
        (Some(c), _) => (c.pkg.to_string(), c.name.to_string()),
        (None, Some(p)) if crate::linux_apps::valid_pkg(p) => (p.to_string(), p.to_string()),
        _ => return,
    };
    let id = id.to_string();
    set_busy(&id, Some(("Removing…".into(), 1.0)));
    controller::toast_any(&format!("Removing {name}"));
    #[cfg(feature = "native")]
    crate::ctl_wl::kill_app(&id);
    std::thread::spawn(move || {
        crate::system::helper(&["linux", "del", &pkg]);
        let gone = !crate::linux_apps::CURATED.iter().any(|c| c.pkg == pkg && crate::linux_apps::installed(c)) && !crate::linux_apps::installed_set().contains(&pkg);
        // its private home goes with it (settings, logins, caches)
        if gone {
            if let Some(home) = std::env::var_os("HOME") {
                let name: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect();
                let _ = std::fs::remove_dir_all(std::path::Path::new(&home).join(".local/share/noxen-apps").join(name));
            }
        }
        controller::toast_any(&if gone { format!("{name} removed") } else { format!("Couldn't remove {name}, try again") });
        set_busy(&id, None);
        with_ui(move |ui| {
            if let Some(st) = controller::shared() {
                let mut s = st.borrow_mut();
                if gone {
                    s.store.data.app_order.retain(|o| *o != id);
                    s.store.data.dock.retain(|d| *d != id);
                    s.recents.retain(|r| r.id.as_str() != id);
                    s.store.save();
                }
                controller::push_apps(ui, &s);
                controller::push_recents(ui, &s);
            }
            push(ui);
        });
    });
}

/// Remove an Android app with everything it kept, then refresh the home and
/// the Store
pub fn uninstall_android(pkg: &str) {
    let pkg = pkg.to_string();
    let name = crate::art::info(&pkg).map(|i| i.name).unwrap_or_else(|| pkg.clone());
    #[cfg(feature = "native")]
    crate::ctl_wl::kill_app(&pkg);
    set_busy(&pkg, Some(("Removing…".into(), 1.0)));
    std::thread::spawn(move || {
        // a moment for the app to end: it may still write
        std::thread::sleep(std::time::Duration::from_millis(600));
        let gone = crate::art::remove(&pkg);
        controller::toast_any(&if gone { format!("{name} removed") } else { format!("Couldn't remove {name}") });
        set_busy(&pkg, None);
        with_ui(move |ui| {
            if let Some(st) = controller::shared() {
                let mut s = st.borrow_mut();
                if gone {
                    s.store.data.app_order.retain(|o| *o != pkg);
                    s.store.data.dock.retain(|d| *d != pkg);
                    s.recents.retain(|r| r.id.as_str() != pkg);
                    s.store.save();
                }
                controller::push_apps(ui, &s);
                controller::push_recents(ui, &s);
            }
            push(ui);
        });
    });
}

fn install(app: App) {
    enqueue(app);
}

fn install_blocking(app: App) {
    let updating = installed_android().contains(&app.id);
    {
        let id = app.id.clone();
        let key = format!("install:{id}");
        let name = app.name.clone();
        let note = |text: &str, p: Option<f32>| controller::work_notif(&key, "store", &name, text, p);
        set_busy(&id, Some(("Downloading…".into(), 0.0)));
        note("Downloading…", Some(0.0));
        controller::toast_any(&format!("Downloading {name}"));
        let path = dir().join(format!("{id}.apk"));
        let ok = (|| -> Option<()> {
            let r = ureq::get(&app.apk).timeout(std::time::Duration::from_secs(600)).call().ok()?;
            let total = r.header("Content-Length").and_then(|v| v.parse::<u64>().ok()).unwrap_or(app.size.max(1));
            let mut rd = r.into_reader();
            let mut f = std::fs::File::create(&path).ok()?;
            let mut buf = vec![0u8; 64 * 1024];
            let mut got = 0u64;
            let mut last = 0u64;
            use sha2::Digest;
            let mut h = sha2::Sha256::new();
            loop {
                let n = rd.read(&mut buf).ok()?;
                if n == 0 {
                    break;
                }
                f.write_all(&buf[..n]).ok()?;
                h.update(&buf[..n]);
                got += n as u64;
                if got - last > 256 * 1024 {
                    last = got;
                    let text = format!("Downloading {} of {}", size_text(got), size_text(total));
                    let p = got as f32 / total as f32;
                    set_busy(&id, Some((text.clone(), p)));
                    note(&text, Some(p * 0.95));
                }
            }
            let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
            if !app.sha256.is_empty() && hex != app.sha256.to_lowercase() {
                let _ = std::fs::remove_file(&path);
                return None;
            }
            Some(())
        })();
        if ok.is_none() {
            set_busy(&id, None);
            note("Download failed. Check the Wi-Fi and try again", None);
            controller::toast_any(&format!("{name}: download failed"));
            with_ui(|ui| ui.global::<StoreG>().set_state("Download failed, try again".into()));
            return;
        }
        let verb = if updating { "Updating…" } else { "Installing…" };
        set_busy(&id, Some((verb.into(), 0.97)));
        note(verb, Some(0.97));
        let icon = dir().join(format!("{id}-v3.png"));
        let res = crate::art::install(&path, Some(&name), Some(icon.as_path()).filter(|p| p.exists()));
        let _ = std::fs::remove_file(&path);
        // started once behind the screen, and repaired when it does not come up
        let tried = res.as_ref().ok().map(|i| {
            crate::ctl_wl::tryon::check(&i.package, !updating, &|t| {
                let t = crate::i18n::tr(t);
                set_busy(&id, Some((t.clone(), 0.98)));
                note(&t, Some(0.98));
            })
        });
        set_busy(&id, None);
        if let Err(e) = res {
            note(&format!("The app could not be installed: {e}"), None);
            controller::toast_any(&format!("{name} was not installed: {e}"));
        } else {
            if updating {
                note("Updated", None);
                controller::toast_any(&format!("{name} updated"));
            } else if let Some(t @ (crate::ctl_wl::tryon::Tried::Fails(_) | crate::ctl_wl::tryon::Tried::Opens(1..))) = &tried {
                let words = crate::ctl_wl::tryon::words(t, &name);
                note(&words, None);
                controller::toast_any(&words);
            } else {
                note("Installed. Tap Open in the Store or find it on the home screen", None);
                controller::toast_any(&format!("{name} installed"));
            }
            with_ui(|ui| {
                if let Some(st) = controller::shared() {
                    controller::push_apps(ui, &st.borrow());
                }
                push(ui);
            });
        }
    }
}

/// The app page: everything about it, its screenshots loaded from the card
/// cache (fetched once in the background)
pub fn open_detail(ui: &AppWindow, id: &str) {
    let g = ui.global::<StoreG>();
    g.set_detail_perms(false);
    if let Some(sid) = id.strip_prefix("sys:") {
        push(ui);
        let Some(item) = g.get_system().iter().find(|a| a.id.as_str() == id) else { return };
        let info = crate::appinfo::local(sid);
        let mut desc = info.about.clone();
        if let Some(u) = crate::appinfo::update(sid) {
            desc.push_str(&format!("\n\nComing in version {}: {}", u.version, if u.new.is_empty() { "fixes and improvements" } else { u.new.as_str() }));
        }
        desc.push_str(&format!("\n\nNew in version {}: {}", info.version, info.new));
        g.set_detail(item);
        facts(&g, &[("Version", &info.version), ("Developer", "NOXEN"), ("Updates", "With NOXEN OS")]);
        g.set_detail_desc(desc.into());
        g.set_detail_meta(
            format!(
                "Version {}  ·  NOXEN  ·  {}  ·  Updates come with NOXEN OS",
                info.version,
                if FIXED_APPS.contains(&sid) { "Built in" } else { "Can be removed" }
            )
            .into(),
        );
        g.set_detail_shots(ModelRc::new(VecModel::from(sys_shots(sid))));
        g.set_detail_open(true);
        return;
    }
    if let Some(c) = crate::linux_apps::by_id(id) {
        push(ui);
        let Some(item) = g.get_linux().iter().find(|a| a.id.as_str() == id) else { return };
        g.set_detail(item);
        g.set_detail_perms(true);
        g.set_perm_cam(crate::perms::allowed(id, "cam"));
        g.set_perm_mic(crate::perms::allowed(id, "mic"));
        facts(&g, &[("Source", "Alpine Linux"), ("Package", c.pkg), ("Kind", "Linux app")]);
        g.set_detail_desc(c.about.into());
        g.set_detail_meta(format!("Linux app  ·  {}  ·  from the Alpine repositories, signed", c.pkg).into());
        g.set_detail_shots(ModelRc::default());
        g.set_detail_open(true);
        return;
    }
    if id.starts_with("linux.r.") {
        push(ui);
        let Some(item) = g.get_linux().iter().find(|a| a.id.as_str() == id) else { return };
        let pkg = id.trim_start_matches("linux.r.");
        g.set_detail_desc(format!("{}\n\nFrom the Alpine Linux repositories. Apps made for a computer may need a mouse or a keyboard; ones made for phones (GNOME, Plasma Mobile) work best by touch.", item.summary).into());
        facts(&g, &[("Source", "Alpine Linux"), ("Package", pkg), ("Size", item.size.as_str())]);
        let size = if item.size.is_empty() { String::new() } else { format!("  ·  {}", item.size) };
        g.set_detail_meta(format!("Linux app  ·  {pkg}{size}  ·  from the Alpine repositories, signed").into());
        g.set_detail(item);
        g.set_detail_perms(true);
        g.set_perm_cam(crate::perms::allowed(id, "cam"));
        g.set_perm_mic(crate::perms::allowed(id, "mic"));
        g.set_detail_shots(ModelRc::default());
        g.set_detail_open(true);
        return;
    }
    let Some(item) = item_of(ui, id) else { return };
    let app = ST.with(|st| st.borrow().cat.apps.iter().find(|a| a.id == id).cloned()).unwrap_or_else(|| App { version: item.version.to_string(), description: item.summary.to_string(), ..Default::default() });
    g.set_detail(item);
    g.set_detail_desc(if app.description.is_empty() { app.summary.clone().into() } else { app.description.clone().into() });
    let updated = chrono::DateTime::from_timestamp(app.day as i64 * 86400, 0).filter(|_| app.day > 0).map(|d| d.format("%d/%m/%Y").to_string()).unwrap_or_default();
    let size = if app.size > 0 { size_text(app.size) } else { String::new() };
    facts(&g, &[("Size", &size), ("Version", &app.version), ("Category", &app.category), ("Updated", &updated), ("Developer", &app.author), ("Licence", &app.license)]);
    g.set_detail_meta(crate::i18n::tr("Runs straight on NOXEN OS with ART. An app that needs Google services may not open").into());
    g.set_detail_shots(ModelRc::default());
    g.set_detail_open(true);
    let (shots, id) = (app.shots, app.id);
    if shots.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        for (i, u) in shots.iter().enumerate() {
            let Some(px) = fetch_picture(u, &dir().join(format!("{id}-shot{i}.png")), 1000) else { continue };
            // each one as it comes, beside the ones there: a new list each
            // time sent all of them to the graphics chip again (26/12)
            let id = id.clone();
            with_ui(move |ui| {
                let g = ui.global::<StoreG>();
                if g.get_detail().id.as_str() != id {
                    return;
                }
                let (img, m) = (Image::from_rgba8(px), g.get_detail_shots());
                match m.as_any().downcast_ref::<VecModel<Image>>() {
                    Some(l) if l.row_count() > 0 => l.push(img),
                    _ => g.set_detail_shots(ModelRc::new(VecModel::from(vec![img]))),
                }
            });
        }
    });
}

/// What the strip under the name of an app says; empty ones left out
fn facts(g: &StoreG, v: &[(&str, &str)]) {
    let v: Vec<StoreFact> = v.iter().filter(|f| !f.1.is_empty()).map(|(k, v)| StoreFact { k: crate::i18n::tr(k).into(), v: (*v).into() }).collect();
    g.set_detail_facts(ModelRc::new(VecModel::from(v)));
}

/// Put a NOXEN app back on the home (its options page, Install)
pub fn add_system(ui: &AppWindow, id: &str) {
    set_removed(ui, id, false);
}

/// Remove a NOXEN app from the home (long press, Remove)
pub fn remove_system(ui: &AppWindow, id: &str) {
    set_removed(ui, id, true);
}

/// NOXEN apps that are packages of their own (shell id -> package): the
/// Store really downloads or removes them. Until one is installed the
/// built-in copy of the app keeps working
// The Calculator package (0.6.5) did not open on the phone: back to the
// built-in one until separate apps are proven there
pub const PACKAGED: &[(&str, &str, &str)] = &[];

fn package_job(ui: &AppWindow, id: &str, gone: bool) {
    let Some(pkg) = PACKAGED.iter().find(|p| p.0 == id).map(|p| p.1) else { return };
    let live = controller::shared().map(|st| st.borrow().live).unwrap_or(false);
    if !live {
        return;
    }
    if !gone {
        controller::toast(ui, "Downloading…");
    }
    std::thread::spawn(move || {
        let ok = crate::system::helper(&["app", if gone { "del" } else { "add" }, pkg]);
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = controller::ui_handle() {
                if !gone {
                    controller::toast(&ui, if ok { "Installed" } else { "Download failed: the app works anyway, try again later" });
                }
            }
        });
    });
}

fn set_removed(ui: &AppWindow, id: &str, gone: bool) {
    controller::forget_catalog();
    package_job(ui, id, gone);
    if controller::OPTIONAL_APPS.contains(&id) {
        let list = {
            let mut o = controller::OPTIONAL_ON.lock().unwrap_or_else(|e| e.into_inner());
            o.retain(|x| x != id);
            if !gone {
                o.push(id.to_string());
            }
            o.join(",")
        };
        if let Some(st) = controller::shared() {
            let mut s = st.borrow_mut();
            s.store.data.prefs.insert("optional_on".into(), list);
            s.store.data.dock.retain(|d| d != id);
            if gone {
                controller::wipe_app_data(&mut s.store.data, id);
            }
            s.store.save();
            controller::push_apps(ui, &s);
        }
        let name = controller::SYSTEM_APPS.iter().find(|a| a.0 == id).map(|a| a.1).unwrap_or(id);
        controller::toast(ui, &if gone { format!("{name} uninstalled. Get it again from the Store") } else { format!("{name} added to the home screen") });
        push(ui);
        return;
    }
    let list = {
        let mut r = REMOVED.lock().unwrap_or_else(|e| e.into_inner());
        r.retain(|x| x != id);
        if gone {
            r.push(id.to_string());
        }
        r.join(",")
    };
    if let Some(st) = controller::shared() {
        let mut s = st.borrow_mut();
        s.store.data.prefs.insert("removed_apps".into(), list);
        // uninstalled for real: its data goes too
        s.store.data.dock.retain(|d| d != id);
        if gone {
            controller::wipe_app_data(&mut s.store.data, id);
        }
        s.store.save();
        controller::push_apps(ui, &s);
    }
    let name = controller::SYSTEM_APPS.iter().find(|a| a.0 == id).map(|a| a.1).unwrap_or(id);
    controller::toast(ui, &if gone { format!("{name} uninstalled. Get it again from the Store") } else { format!("{name} is back on the home screen") });
    push(ui);
}

pub fn wire(ui: &AppWindow) {
    // Phones updated from an older NOXEN OS have the built-in copies only:
    // two minutes after start (network up), the packaged apps that are on
    // the home are fetched once in the background
    if controller::shared().map(|st| st.borrow().live).unwrap_or(false) {
        let want: Vec<&'static str> = PACKAGED
            .iter()
            .filter(|(id, _, bin)| !removed(id) && !std::path::Path::new(bin).exists())
            .filter(|(id, _, _)| !std::path::Path::new(&format!("/var/lib/noxen/pkg-tried-{id}")).exists())
            .map(|p| p.1)
            .collect();
        if !want.is_empty() {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(120));
                for pkg in want {
                    let id = PACKAGED.iter().find(|p| p.1 == pkg).map(|p| p.0).unwrap_or(pkg);
                    if std::path::Path::new("/var/lib/noxen").exists() {
                        crate::system::flag(&format!("pkg-tried-{id}"), true);
                    }
                    crate::system::helper(&["app", "add", pkg]);
                }
            });
        }
    }
    let g = ui.global::<StoreG>();
    let w = ui.as_weak();
    g.on_alive(seen);
    g.on_refresh(move || {
        if let Some(ui) = w.upgrade() {
            seen();
            refresh(&ui);
        }
    });
    let w = ui.as_weak();
    g.on_act(move |id| {
        let Some(ui) = w.upgrade() else { return };
        if let Some(sys_id) = id.strip_prefix("sys:") {
            if removed(sys_id) {
                set_removed(&ui, sys_id, false);
            } else if crate::appinfo::update(sys_id).is_some() {
                if ui.global::<crate::Sys>().get_update_progress() < 0.0 {
                    controller::start_os_update(&ui);
                    controller::toast(&ui, if controller::apps_release() { "Downloading the update" } else { "Updating with NOXEN OS" });
                }
            } else {
                let w = ui.window().size().to_logical(ui.window().scale_factor());
                ui.global::<crate::Shell>().invoke_open_app(sys_id.into(), w.width / 2.0 - 28.0, w.height / 2.0 - 28.0, 56.0);
            }
            return;
        }
        if let Some(c) = crate::linux_apps::by_id(&id) {
            if crate::linux_apps::installed(c) {
                let w = ui.window().size().to_logical(ui.window().scale_factor());
                ui.global::<crate::Shell>().invoke_open_app(id.clone(), w.width / 2.0 - 28.0, w.height / 2.0 - 28.0, 56.0);
            } else {
                install_linux(c.pkg);
            }
            return;
        }
        if let Some(pkg) = id.strip_prefix("linux.r.") {
            if crate::linux_apps::installed_set().contains(pkg) {
                // its home screen entry (the desktop file it brought)
                match crate::linux_apps::repo_desktop(pkg) {
                    Some(stem) => {
                        let w = ui.window().size().to_logical(ui.window().scale_factor());
                        ui.global::<crate::Shell>().invoke_open_app(format!("linux.d.{stem}").into(), w.width / 2.0 - 28.0, w.height / 2.0 - 28.0, 56.0);
                    }
                    None => controller::toast(&ui, "This app has no window to open: find it in the Terminal"),
                }
            } else {
                install_linux(pkg);
            }
            return;
        }
        if !crate::art::ready() {
            ui.global::<StoreG>().set_state("Mobile apps need setting up first: Settings, Mobile apps".into());
            crate::ctl_settings::go(&ui, "android");
            let w = ui.window().size().to_logical(ui.window().scale_factor());
            ui.global::<crate::Shell>().invoke_open_app("settings".into(), w.width / 2.0 - 28.0, 60.0, 56.0);
            return;
        }
        let app = ST.with(|st| st.borrow().cat.apps.iter().find(|a| a.id == id.as_str()).cloned());
        let Some(app) = app else { return };
        let inst = installed_android();
        if has_update(&app, &inst, &codes()) {
            install(app);
            return;
        }
        if inst.contains(&app.id) {
            // installed: the button opens it (remove is the small bin)
            let w = ui.window().size().to_logical(ui.window().scale_factor());
            ui.global::<crate::Shell>().invoke_open_app(app.id.clone().into(), w.width / 2.0 - 28.0, w.height / 2.0 - 28.0, 56.0);
            return;
        }
        install(app);
    });
    let w = ui.as_weak();
    g.on_remove(move |id| {
        let Some(ui) = w.upgrade() else { return };
        if let Some(sys_id) = id.strip_prefix("sys:") {
            if !FIXED_APPS.contains(&sys_id) {
                set_removed(&ui, sys_id, true);
            }
            return;
        }
        if id.starts_with("linux.") {
            uninstall_linux(id.as_str());
            return;
        }
        if installed_android().contains(&id.to_string()) {
            uninstall_android(id.as_str());
        }
    });
    g.on_update_all(move || {
        let ui = controller::ui_handle();
        let Some(ui) = ui else { return };
        let ids: Vec<String> = ui.global::<StoreG>().get_updates().iter().filter(|a| !a.busy).map(|a| a.id.to_string()).collect();
        if ids.iter().any(|i| i.starts_with("sys:")) && ui.global::<crate::Sys>().get_update_progress() < 0.0 {
            controller::start_os_update(&ui);
        }
        let apps: Vec<App> = ST.with(|st| st.borrow().cat.apps.iter().filter(|a| ids.contains(&a.id)).cloned().collect());
        if apps.is_empty() {
            return;
        }
        controller::toast_any(&format!("Updating {} apps, one at a time", apps.len()));
        for a in apps {
            enqueue(a);
        }
    });
    // updates check: two minutes after start, then every 6 hours. The
    // catalog comes from the site; installed versions come from Android only
    // if it is already running
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(120));
        let mut told = 0usize;
        loop {
            with_ui(|ui| {
                ST.with(|st| st.borrow_mut().loaded = false);
                refresh(ui);
            });
            std::thread::sleep(std::time::Duration::from_secs(60));
            let (tx, rx) = std::sync::mpsc::channel();
            with_ui(move |ui| {
                let names: Vec<String> = ui.global::<StoreG>().get_updates().iter().map(|a| a.name.to_string()).collect();
                tidy(ui);
                let _ = tx.send(names);
            });
            if let Ok(names) = rx.recv_timeout(std::time::Duration::from_secs(10)) {
                let off = controller::shared().map(|s| controller::notif_off(&s.borrow(), "store")).unwrap_or(false);
                if !off && !names.is_empty() && names.len() != told {
                    let text = if names.len() == 1 { format!("{} has an update. Tap to update", names[0]) } else { format!("{} apps can be updated: {}", names.len(), names.join(", ")) };
                    controller::work_notif("store-updates", "store", "App updates", &text, None);
                }
                told = names.len();
            }
            std::thread::sleep(std::time::Duration::from_secs(6 * 3600));
        }
    });
    let w = ui.as_weak();
    g.on_search(move |q| {
        let Some(ui) = w.upgrade() else { return };
        ui.global::<StoreG>().set_query(q);
        push_results(&ui);
    });
    g.on_want(|id| want_icon(id.as_str()));
    g.on_open_cat(|key, title| {
        let Some(ui) = controller::ui_handle() else { return };
        let g = ui.global::<StoreG>();
        g.set_query("".into());
        g.set_cat(key);
        g.set_cat_title(title);
        push_results(&ui);
    });
    let w = ui.as_weak();
    g.on_set_perm(|id, what, on| {
        let Some(ui) = controller::ui_handle() else { return };
        if !matches!(what.as_str(), "cam" | "mic") {
            return;
        }
        crate::perms::set(id.as_str(), what.as_str(), on);
        let g = ui.global::<StoreG>();
        g.set_perm_cam(crate::perms::allowed(id.as_str(), "cam"));
        g.set_perm_mic(crate::perms::allowed(id.as_str(), "mic"));
    });
    g.on_open_detail(move |id| {
        let Some(ui) = w.upgrade() else { return };
        open_detail(&ui, id.as_str());
    });
}
