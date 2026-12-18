//! Linux apps in the Store: a curated set of light GTK apps from Alpine
//! (the same repositories as the system), installed with apk by the helper
//! and opened as Wayland windows like the browser. Each one was checked
//! for armv7 on Alpine edge (02/12/2026). 0.5.9: only light apps made for
//! touch are offered; heavy ones (WebKit, GL) stay known only for removal
use std::path::{Path, PathBuf};

pub struct Curated {
    pub pkg: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
    pub category: &'static str,
    /// desktop file id (also the Wayland app_id)
    pub desktop: &'static str,
    pub about: &'static str,
    /// still known (to open and remove it if installed) but no longer offered:
    /// its layout does not fit a phone
    pub hidden: bool,
}

pub const CURATED: &[Curated] = &[
    Curated { pkg: "amberol", name: "Amberol", summary: "A small, beautiful music player", category: "Music", desktop: "io.bassi.Amberol", about: "Plays your music files with the album colors behind them. Drag a folder in, press play. Nothing else to set up.", hidden: true },
    Curated { pkg: "foliate", name: "Foliate", summary: "Read ebooks, EPUB and more", category: "Books", desktop: "com.github.johnfactotum.Foliate", about: "Reads EPUB, Mobi, FB2 and comic books, with themes, bookmarks, notes and a dictionary.", hidden: true },
    Curated { pkg: "tuba", name: "Tuba", summary: "Mastodon and the Fediverse", category: "Social", desktop: "dev.geopjr.Tuba", about: "Follow people on Mastodon and the Fediverse: timelines, replies, notifications, made for phones.", hidden: false },
    Curated { pkg: "dialect", name: "Dialect", summary: "Translate text between languages", category: "Tools", desktop: "app.drey.Dialect", about: "Translates text with free translation services, with pronunciation and history.", hidden: false },
    Curated { pkg: "gnome-console", name: "Console", summary: "A terminal for the phone", category: "Tools", desktop: "org.gnome.Console", about: "Run commands on NOXEN OS, with tabs and a touch keyboard.", hidden: false },
    Curated { pkg: "gnome-chess", name: "Chess", summary: "Play chess against the phone", category: "Games", desktop: "org.gnome.Chess", about: "Chess against the computer or a friend, at several levels.", hidden: false },
    Curated { pkg: "gnome-text-editor", name: "Text Editor", summary: "Write and edit text files", category: "Tools", desktop: "org.gnome.TextEditor", about: "A simple text editor with tabs, search, dark mode and autosave.", hidden: false },
    Curated { pkg: "loupe", name: "Image Viewer", summary: "Look at photos and pictures", category: "Photos", desktop: "org.gnome.Loupe", about: "Opens photos and pictures fast, with zoom and rotate by touch.", hidden: true },
    Curated { pkg: "gnome-weather", name: "Weather", summary: "Forecast for your places", category: "Weather", desktop: "org.gnome.Weather", about: "Current conditions and the forecast by hour and by day for the places you add.", hidden: true },
    Curated { pkg: "gnome-sudoku", name: "Sudoku", summary: "The classic number puzzle", category: "Games", desktop: "org.gnome.Sudoku", about: "Sudoku at four levels, with hints, notes and a printable mode.", hidden: true },
    // made for phones (GNOME mobile / Phosh apps), in the Alpine repositories
    Curated { pkg: "warp", name: "Warp", summary: "Send files to a computer or phone", category: "Tools", desktop: "app.drey.Warp", about: "Sends files between devices with a short code, over the internet, encrypted end to end.", hidden: false },
    Curated { pkg: "flare", name: "Flare", summary: "Signal messages", category: "Social", desktop: "de.schmidhuberj.Flare", about: "An unofficial Signal client: link it to your phone's Signal and chat from here.", hidden: false },
    Curated { pkg: "dino", name: "Dino", summary: "Chat over XMPP", category: "Social", desktop: "im.dino.Dino", about: "Modern XMPP chat with encryption, group chats and file sharing.", hidden: false },
    Curated { pkg: "komikku", name: "Komikku", summary: "Read manga and comics", category: "Books", desktop: "info.febvre.Komikku", about: "Reads manga, webtoons and comics from many online sources or from files, made for phones.", hidden: false },
    Curated { pkg: "solanum", name: "Solanum", summary: "Focus timer", category: "Tools", desktop: "org.gnome.Solanum", about: "Work in short focused sessions with breaks in between, the Pomodoro way.", hidden: false },
    Curated { pkg: "gnome-mines", name: "Mines", summary: "Clear the field, mind the mines", category: "Games", desktop: "org.gnome.Mines", about: "The puzzle of the hidden mines, in small, medium and large fields.", hidden: true },
];

pub fn shell_id(pkg: &str) -> String {
    format!("linux.{pkg}")
}

pub fn by_id(id: &str) -> Option<&'static Curated> {
    let pkg = id.strip_prefix("linux.")?;
    CURATED.iter().find(|c| c.pkg == pkg)
}

fn desktop_path(c: &Curated) -> PathBuf {
    PathBuf::from(format!("/usr/share/applications/{}.desktop", c.desktop))
}

pub fn installed(c: &Curated) -> bool {
    desktop_path(c).exists()
}

fn desktop_field(text: &str, key: &str) -> Option<String> {
    let mut in_entry = false;
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with('[') {
            in_entry = l == "[Desktop Entry]";
            continue;
        }
        if in_entry {
            if let Some(v) = l.strip_prefix(key).and_then(|r| r.strip_prefix('=')) {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

/// The desktop file behind a shell id: a curated app, or any app installed
/// from the terminal ("linux.d.<file name>")
fn desktop_for(id: &str) -> Option<PathBuf> {
    if let Some(c) = by_id(id) {
        return Some(desktop_path(c));
    }
    let stem = id.strip_prefix("linux.d.")?;
    APP_DIRS.iter().map(|d| expand(d).join(format!("{stem}.desktop"))).find(|p| p.exists())
}

/// The command line from the desktop file, without the %f %U field codes
pub fn command(id: &str) -> Option<Vec<String>> {
    let text = std::fs::read_to_string(desktop_for(id)?).ok()?;
    let exec = desktop_field(&text, "Exec")?;
    let argv: Vec<String> = exec.split_whitespace().filter(|a| !a.starts_with('%')).map(|a| a.trim_matches('"').to_string()).collect();
    (!argv.is_empty()).then_some(argv)
}

/// The app's icon from the icon theme: the biggest PNG, else the SVG
pub fn icon(c: &Curated) -> Option<PathBuf> {
    icon_of(&desktop_path(c), c.desktop)
}

fn icon_of(desktop: &Path, fallback: &str) -> Option<PathBuf> {
    let name = std::fs::read_to_string(desktop).ok().and_then(|t| desktop_field(&t, "Icon")).unwrap_or_else(|| fallback.to_string());
    if name.starts_with('/') {
        return Some(PathBuf::from(name)).filter(|p| p.exists());
    }
    for size in ["256x256", "128x128", "96x96", "64x64", "48x48"] {
        let p = PathBuf::from(format!("/usr/share/icons/hicolor/{size}/apps/{name}.png"));
        if p.exists() {
            return Some(p);
        }
    }
    let svg = PathBuf::from(format!("/usr/share/icons/hicolor/scalable/apps/{name}.svg"));
    if svg.exists() {
        return Some(svg);
    }
    let pix = PathBuf::from(format!("/usr/share/pixmaps/{name}.png"));
    pix.exists().then_some(pix)
}

/// Installed Linux apps: (package, name), for Settings > Storage
pub fn installed_pkgs() -> Vec<(String, String)> {
    CURATED.iter().filter(|c| installed(c)).map(|c| (c.pkg.to_string(), c.name.to_string())).collect()
}

/// Installed Linux apps for the home: (shell id, name, icon). The curated
/// ones, then every other graphical app installed with apk in the terminal
pub fn installed_apps() -> Vec<(String, String, Option<PathBuf>)> {
    let mut v: Vec<_> = CURATED.iter().filter(|c| installed(c)).map(|c| (shell_id(c.pkg), c.name.to_string(), icon(c))).collect();
    for e in others() {
        v.push((format!("linux.d.{}", e.stem), e.name, e.icon));
    }
    v
}

/// Where desktop files live (system, then the user's own)
const APP_DIRS: [&str; 2] = ["/usr/share/applications", "~/.local/share/applications"];

fn expand(d: &str) -> PathBuf {
    match d.strip_prefix("~/") {
        Some(rest) => PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(rest),
        None => PathBuf::from(d),
    }
}

/// The folders' last change: the home looks again only when it moves (an
/// app installed or removed in the terminal)
pub fn apps_stamp() -> Vec<Option<std::time::SystemTime>> {
    APP_DIRS.iter().map(|d| std::fs::metadata(expand(d)).and_then(|m| m.modified()).ok()).collect()
}

#[derive(Clone)]
struct Other {
    stem: String,
    name: String,
    wm_class: String,
    icon: Option<PathBuf>,
}

static OTHERS: std::sync::Mutex<Option<(Vec<Option<std::time::SystemTime>>, Vec<Other>)>> = std::sync::Mutex::new(None);

/// Graphical apps that are not curated: no Android (Waydroid's own
/// entries), nothing hidden, nothing that needs a terminal, nothing of the
/// system's. Read again only when a folder changed
fn others() -> Vec<Other> {
    let stamp = apps_stamp();
    let mut g = OTHERS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((s, v)) = g.as_ref() {
        if *s == stamp {
            return v.clone();
        }
    }
    let curated: Vec<String> = CURATED.iter().map(|c| c.desktop.to_lowercase()).collect();
    let mut v = Vec::new();
    for d in APP_DIRS {
        let Ok(rd) = std::fs::read_dir(expand(d)) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("desktop") {
                continue;
            }
            let stem = p.file_stem().and_then(|x| x.to_str()).unwrap_or_default().to_string();
            let low = stem.to_lowercase();
            if low.starts_with("waydroid") || low.starts_with("cheip") || low.starts_with("noxen") || curated.contains(&low) || v.iter().any(|o: &Other| o.stem == stem) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&p) else { continue };
            let yes = |k: &str| desktop_field(&text, k).map(|x| x.eq_ignore_ascii_case("true")).unwrap_or(false);
            if yes("NoDisplay") || yes("Hidden") || yes("Terminal") || desktop_field(&text, "Type").map(|t| t != "Application").unwrap_or(true) || desktop_field(&text, "Exec").is_none() {
                continue;
            }
            let Some(name) = desktop_field(&text, "Name") else { continue };
            let wm_class = desktop_field(&text, "StartupWMClass").unwrap_or_default().to_lowercase();
            v.push(Other { icon: icon_of(&p, &stem), stem, name, wm_class });
        }
    }
    v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    *g = Some((stamp, v.clone()));
    v
}

/// The Wayland app_id belongs to this Linux app
pub fn matches_app_id(app_id_lower: &str) -> Option<String> {
    CURATED
        .iter()
        .find(|c| installed(c) && (app_id_lower == c.desktop.to_lowercase() || app_id_lower.contains(&c.pkg.replace("gnome-", ""))))
        .map(|c| shell_id(c.pkg))
        .or_else(|| {
            others()
                .into_iter()
                .find(|o| app_id_lower == o.stem.to_lowercase() || (!o.wm_class.is_empty() && app_id_lower == o.wm_class))
                .map(|o| format!("linux.d.{}", o.stem))
        })
}

pub fn progress_file(pkg: &str) -> PathBuf {
    Path::new("/run").join(format!("cheip-linux-{pkg}.progress"))
}
