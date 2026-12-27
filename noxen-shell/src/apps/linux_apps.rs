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
    // the NOXEN app list: everyday, creative and system tools
    Curated { pkg: "gnome-sound-recorder", name: "Recorder", summary: "Record your voice and sounds", category: "Tools", desktop: "org.gnome.SoundRecorder", about: "Records from the microphone and keeps the recordings in a list you can play, rename and share.", hidden: false },
    Curated { pkg: "celluloid", name: "Video Player", summary: "Play videos with subtitles", category: "Video", desktop: "io.github.celluloid_player.Celluloid", about: "Plays almost any video file, with subtitles, audio tracks and playback speed.", hidden: false },
    Curated { pkg: "showtime", name: "Showtime", summary: "A simple video player", category: "Video", desktop: "org.gnome.Showtime", about: "Watch a video with nothing in the way: play, seek, subtitles.", hidden: false },
    Curated { pkg: "file-roller", name: "Archive Manager", summary: "Open and make ZIP, RAR, 7z", category: "Tools", desktop: "org.gnome.FileRoller", about: "Opens and extracts ZIP, RAR, 7z and TAR files, and packs your files into one.", hidden: false },
    Curated { pkg: "gnome-contacts", name: "Contacts", summary: "People and their numbers", category: "Tools", desktop: "org.gnome.Contacts", about: "Keeps names, phone numbers, emails and addresses.", hidden: false },
    Curated { pkg: "errands", name: "Errands", summary: "A simple task list", category: "Productivity", desktop: "io.github.mrvladus.List", about: "Tasks and sub-tasks with due dates and colors, kept on the tablet.", hidden: false },
    Curated { pkg: "planify", name: "Planify", summary: "Projects and tasks", category: "Productivity", desktop: "io.github.alainm23.planify", about: "Projects, boards and lists of tasks, with dates and reminders.", hidden: false },
    Curated { pkg: "papers", name: "Document Viewer", summary: "Read PDF files", category: "Books", desktop: "org.gnome.Papers", about: "Opens PDF documents with search, zoom and annotations.", hidden: false },
    Curated { pkg: "rnote", name: "Rnote", summary: "Draw and write by hand", category: "Creative", desktop: "com.github.flxzt.rnote", about: "An endless canvas for handwritten notes, sketches and whiteboards, with shapes and layers.", hidden: false },
    Curated { pkg: "xournalpp", name: "Xournal++", summary: "Handwritten notes on PDFs", category: "Creative", desktop: "com.github.xournalpp.xournalpp", about: "Write by hand on pages and on PDF files, then save them as PDF.", hidden: false },
    Curated { pkg: "drawing", name: "Drawing", summary: "A simple paint app", category: "Creative", desktop: "com.github.maoschanz.drawing", about: "Draw and edit pictures: pencil, shapes, text, crop and rotate. Good for screenshots.", hidden: false },
    Curated { pkg: "pinta", name: "Pinta", summary: "Edit pictures", category: "Creative", desktop: "com.github.PintaProject.Pinta", about: "Layers, effects and adjustments for photos and drawings.", hidden: false },
    Curated { pkg: "gcolor3", name: "Color Picker", summary: "Pick and save colors", category: "Creative", desktop: "nl.hjdskes.gcolor3", about: "Choose colors and keep a palette of them, with their codes.", hidden: false },
    Curated { pkg: "font-manager", name: "Font Manager", summary: "See and manage fonts", category: "Creative", desktop: "org.gnome.FontManager", about: "Preview every font on the tablet, compare them and add new ones.", hidden: false },
    Curated { pkg: "apostrophe", name: "Apostrophe", summary: "Write in Markdown", category: "Productivity", desktop: "org.gnome.gitlab.somas.Apostrophe", about: "A calm Markdown editor with a live preview and export to PDF and HTML.", hidden: false },
    Curated { pkg: "decoder", name: "Decoder", summary: "Make and scan QR codes", category: "Tools", desktop: "com.belmoussaoui.Decoder", about: "Turns text and links into QR codes, and reads QR codes from pictures.", hidden: false },
    Curated { pkg: "pdfarranger", name: "PDF Arranger", summary: "Merge and split PDFs", category: "Productivity", desktop: "com.github.jeromerobert.pdfarranger", about: "Join PDF files, split them, turn and reorder their pages.", hidden: false },
    Curated { pkg: "curtail", name: "Curtail", summary: "Make pictures smaller", category: "Creative", desktop: "com.github.huluti.Curtail", about: "Compresses PNG, JPEG and WebP pictures, keeping them looking the same.", hidden: false },
    Curated { pkg: "metadata-cleaner", name: "Metadata Cleaner", summary: "See and remove file details", category: "Tools", desktop: "fr.romainvigier.MetadataCleaner", about: "Shows the hidden details in pictures and documents (place, device, author) and removes them.", hidden: false },
    Curated { pkg: "obfuscate", name: "Obfuscate", summary: "Hide parts of a picture", category: "Creative", desktop: "com.belmoussaoui.Obfuscate", about: "Blur or cover names, numbers and faces in a screenshot before you share it.", hidden: false },
    Curated { pkg: "kooha", name: "Kooha", summary: "Record the screen", category: "Video", desktop: "io.github.seadve.Kooha", about: "Records the screen to a video file, with or without sound.", hidden: false },
    Curated { pkg: "baobab", name: "Disk Usage", summary: "See what fills your storage", category: "System", desktop: "org.gnome.baobab", about: "A map of your folders by size, to find what takes the space.", hidden: false },
    Curated { pkg: "resources", name: "Resources", summary: "Processes, memory and more", category: "System", desktop: "net.nokyan.Resources", about: "Processor, memory, storage and every running program, with graphs.", hidden: false },
    Curated { pkg: "gnome-disk-utility", name: "Disks", summary: "Storage, partitions and SD cards", category: "System", desktop: "org.gnome.DiskUtility", about: "Shows every disk and partition, checks them and formats SD cards and USB sticks.", hidden: false },
    Curated { pkg: "wike", name: "Wike", summary: "Read Wikipedia", category: "Books", desktop: "com.github.hugolabe.Wike", about: "Wikipedia in many languages, with bookmarks and history.", hidden: false },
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
    let p = PathBuf::from(format!("/usr/share/applications/{}.desktop", c.desktop));
    if p.exists() {
        return p;
    }
    // a package may name its desktop file differently in a newer version:
    // the one it brought, from the package list (installed ones only: the
    // lookup is a cached map, but most of the list is not installed)
    if !installed_set().contains(c.pkg) {
        return p;
    }
    repo_desktop(c.pkg).map(|d| PathBuf::from(format!("/usr/share/applications/{d}.desktop"))).filter(|p| p.exists()).unwrap_or(p)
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

/// A website as an app of its own: the web apps' program opens it, and to the
/// rest of the interface it is one more app. `hex`: the number of its address
pub fn add_site(hex: &str, name: &str, url: &str, icon: &str, glyph: &str) -> bool {
    let dir = expand(APP_DIRS[1]);
    let Some(text) = site_entry(hex, name, url, icon) else { return false };
    let text = format!("{text}X-Noxen-Glyph={}\n", glyph.chars().filter(char::is_ascii_alphanumeric).collect::<String>());
    let f = dir.join(format!("{SITE}{hex}.desktop"));
    let tmp = dir.join(format!(".{hex}.part"));
    // a new file in the folder each time: that is how the list hears of it
    std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&tmp, text)).and_then(|_| std::fs::rename(&tmp, &f)).is_ok()
}

const SITE: &str = "app.noxen.s";

fn site_entry(hex: &str, name: &str, url: &str, icon: &str) -> Option<String> {
    use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
    if !url.starts_with("http") || url.contains(|c: char| c.is_whitespace() || c.is_control() || c == '"') || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    // one line of the file, whatever a page calls itself. "n:" before it: a
    // word that begins with % is a field code, and command() leaves those out
    let name: String = name.chars().filter(|c| !c.is_control()).take(60).collect();
    let word = utf8_percent_encode(&name, NON_ALPHANUMERIC).to_string();
    let id = format!("s{hex}");
    Some(format!("[Desktop Entry]\nType=Application\nName={name}\nExec=/usr/bin/noxen-app --site {id} {url} n:{word}\nIcon={icon}\nStartupWMClass=app.noxen.{id}\nCategories=Network;\nTerminal=false\n"))
}

/// Is it a website added by hand
pub fn is_site(id: &str) -> bool {
    id.strip_prefix("linux.d.").and_then(|s| s.strip_prefix(SITE)).is_some_and(|h| !h.is_empty() && h.chars().all(|c| c.is_ascii_hexdigit()))
}

/// The drawing picked when it was added
pub fn site_glyph(id: &str) -> String {
    let f = expand(APP_DIRS[1]).join(format!("{}.desktop", id.trim_start_matches("linux.d.")));
    std::fs::read_to_string(f).ok().and_then(|t| desktop_field(&t, "X-Noxen-Glyph")).unwrap_or_default()
}

/// Off the home, its logins and its kept pages too
pub fn remove_site(id: &str) {
    if !is_site(id) {
        return;
    }
    let stem = id.trim_start_matches("linux.d.");
    let _ = std::fs::remove_file(expand(APP_DIRS[1]).join(format!("{stem}.desktop")));
    // its own home (own_home in ctl_wl.rs): is_site leaves no way out of the folder
    let _ = std::fs::remove_dir_all(expand("~/.local/share/noxen-apps").join(id));
}

/// The command line from the desktop file, without the %f %U field codes
pub fn command(id: &str) -> Option<Vec<String>> {
    if crate::windows::mine(id) {
        return crate::windows::argv(id);
    }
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

/// Graphical apps that are not curated: no Android (the old Waydroid's own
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
            // NOXEN: the Screen Cast receivers and avahi's tools are run by
            // Screen Cast, not from the home
            if ["scrcpy", "uxplay", "avahi-discover", "bssh", "bvnc", "miracle"].iter().any(|x| low.starts_with(x)) {
                continue;
            }
            if low.starts_with("waydroid") || low.starts_with("noxen") || low.starts_with("noxen") || curated.contains(&low) || v.iter().any(|o: &Other| o.stem == stem) {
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
    Path::new("/run").join(format!("noxen-linux-{pkg}.progress"))
}

// ---- every graphical app in the system's repositories ----

/// An app from the Alpine / postmarketOS repositories, found in the package
/// index apk keeps on the tablet (no download to list them)
#[derive(Clone, Debug)]
pub struct RepoApp {
    pub pkg: String,
    pub desc: String,
    /// installed size in bytes
    pub size: u64,
    /// "GTK", "Qt", "Game"
    pub kind: &'static str,
}

static REPO: std::sync::Mutex<Option<(Vec<Option<std::time::SystemTime>>, Vec<RepoApp>)>> = std::sync::Mutex::new(None);
static INSTALLED: std::sync::Mutex<Option<(Option<std::time::SystemTime>, std::collections::HashSet<String>)>> = std::sync::Mutex::new(None);

pub fn repo_id(pkg: &str) -> String {
    format!("linux.r.{pkg}")
}

/// A package name apk would take (no options, no paths)
pub fn valid_pkg(p: &str) -> bool {
    !p.is_empty() && p.len() < 80 && p.chars().next().map(|c| c.is_ascii_alphanumeric()).unwrap_or(false) && p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
}

fn index_files() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir("/var/cache/apk")
        .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.file_name().and_then(|n| n.to_str()).map(|n| n.starts_with("APKINDEX.") && n.ends_with(".tar.gz")).unwrap_or(false)).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// The APKINDEX inside one index file (signature, then a tar in gzip), read
/// as it is unpacked: the three texts together were 36 MB of the interface's
/// memory (25/12)
#[cfg(feature = "native")]
fn index_reader(p: &Path) -> Option<Box<dyn std::io::BufRead>> {
    let f = std::fs::File::open(p).ok()?;
    find_index(std::io::BufReader::new(flate2::read::MultiGzDecoder::new(std::io::BufReader::new(f)))).map(|r| Box::new(r) as Box<dyn std::io::BufRead>)
}
#[cfg(not(feature = "native"))]
fn index_reader(_p: &Path) -> Option<Box<dyn std::io::BufRead>> {
    None
}

/// The tar entry "APKINDEX" of an unpacked index, ready to be read
#[cfg(any(feature = "native", test))]
fn find_index<R: std::io::BufRead>(mut r: R) -> Option<std::io::Take<R>> {
    use std::io::Read;
    let mut h = [0u8; 512];
    loop {
        r.read_exact(&mut h).ok()?;
        if h.iter().all(|b| *b == 0) {
            continue;
        }
        let text = |b: &[u8]| -> String { b.iter().take_while(|b| **b != 0 && **b != b' ').map(|b| *b as char).collect() };
        let size = u64::from_str_radix(&text(&h[124..136]), 8).unwrap_or(0);
        if text(&h[..100]) == "APKINDEX" {
            return Some(r.take(size));
        }
        let skip = size.div_ceil(512) * 512;
        if std::io::copy(&mut (&mut r).take(skip), &mut std::io::sink()).ok()? < skip {
            return None;
        }
    }
}

/// apk's records (lines up to an empty one), one at a time in one buffer
fn records(mut r: impl std::io::BufRead, mut f: impl FnMut(&str)) {
    let (mut line, mut rec) = (Vec::new(), String::new());
    loop {
        line.clear();
        let n = r.read_until(b'\n', &mut line).unwrap_or(0);
        if n > 1 {
            rec.push_str(&String::from_utf8_lossy(&line));
            continue;
        }
        if !rec.is_empty() {
            f(&rec);
            rec.clear();
        }
        if n == 0 {
            return;
        }
    }
}

/// The Store is closed: its list goes
pub fn forget_repo() {
    *REPO.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Every graphical app the repositories offer, A to Z (read once, again
/// only when apk updated its index). Slow the first time (a second on the
/// tablet): call it off the interface thread
pub fn repo_apps() -> Vec<RepoApp> {
    let files = index_files();
    let stamp: Vec<_> = files.iter().map(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok()).collect();
    if let Some((s, v)) = REPO.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if *s == stamp {
            return v.clone();
        }
    }
    let mut map: std::collections::BTreeMap<String, RepoApp> = std::collections::BTreeMap::new();
    for f in &files {
        let Some(index) = index_reader(f) else { continue };
        records(index, |rec| {
            let (mut p, mut o, mut t, mut i, mut d) = ("", "", "", 0u64, "");
            for l in rec.lines() {
                match l.split_at_checked(2) {
                    Some(("P:", v)) => p = v,
                    Some(("o:", v)) => o = v,
                    Some(("T:", v)) => t = v,
                    Some(("I:", v)) => i = v.parse().unwrap_or(0),
                    Some(("D:", v)) => d = v,
                    _ => {}
                }
            }
            // the app itself, not its libraries, plugins or translations
            if p.is_empty() || p != o || !valid_pkg(p) {
                return;
            }
            if ["-dev", "-doc", "-lang", "-libs", "-dbg", "-static", "-tests", "-openrc"].iter().any(|s| p.ends_with(s))
                || ["lib", "py3-", "perl-", "lua", "ruby-", "php", "font-", "gst-", "qt5-", "qt6-", "kf5", "kf6", "gtk", "mesa", "xf86-", "linux-"].iter().any(|s| p.starts_with(s))
            {
                return;
            }
            // libraries and toolkits that pull in GTK or Qt are no apps
            let low = t.to_lowercase();
            if ["library", "toolkit", "bindings", "widgets for", "framework", " kit for", "plugin", "theme"].iter().any(|w| low.contains(w)) {
                return;
            }
            let has = |s: &str| d.split(' ').any(|x| x.starts_with(s));
            let kind = if has("so:libSDL2-2.0.so") || has("so:libSDL3.so") {
                "Game"
            } else if has("so:libgtk-4.so") || has("so:libgtk-3.so") || has("so:libadwaita-1.so") {
                "GTK"
            } else if has("so:libQt5Widgets.so") || has("so:libQt6Widgets.so") || has("so:libQt6Quick.so") || has("so:libQt5Quick.so") {
                "Qt"
            } else {
                return;
            };
            map.entry(p.to_string()).or_insert(RepoApp { pkg: p.to_string(), desc: t.to_string(), size: i, kind });
        });
    }
    let v: Vec<RepoApp> = map.into_values().collect();
    *REPO.lock().unwrap_or_else(|e| e.into_inner()) = Some((stamp, v.clone()));
    v
}

/// The list is already read (the Store can show it at once)
pub fn repo_ready() -> bool {
    REPO.lock().map(|g| g.is_some()).unwrap_or(false)
}

/// Packages installed on the system (apk's database)
pub fn installed_set() -> std::collections::HashSet<String> {
    let db = Path::new("/lib/apk/db/installed");
    let m = std::fs::metadata(db).and_then(|m| m.modified()).ok();
    let mut g = INSTALLED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((s, v)) = g.as_ref() {
        if *s == m {
            return v.clone();
        }
    }
    let mut v = std::collections::HashSet::new();
    if let Ok(f) = std::fs::File::open(db) {
        records(std::io::BufReader::new(f), |rec| v.extend(rec.lines().find_map(|l| l.strip_prefix("P:")).map(String::from)));
    }
    *g = Some((m, v.clone()));
    v
}

static DESKTOPS: std::sync::Mutex<Option<(Option<std::time::SystemTime>, std::collections::HashMap<String, String>)>> = std::sync::Mutex::new(None);

/// The desktop file an installed package brought (its home screen entry).
/// The package list is read once and again only when it changes: read for
/// every app on every refresh it held the interface for seconds after a tap
/// (perf, 20/12/2026)
pub fn repo_desktop(pkg: &str) -> Option<String> {
    let db = Path::new("/lib/apk/db/installed");
    let m = std::fs::metadata(db).and_then(|m| m.modified()).ok();
    let mut g = DESKTOPS.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().map(|(s, _)| *s != m).unwrap_or(true) {
        let text = std::fs::read_to_string(db).unwrap_or_default();
        let mut map = std::collections::HashMap::new();
        for rec in text.split("\n\n") {
            let mut name = "";
            let mut dir = "";
            for l in rec.lines() {
                if let Some(p) = l.strip_prefix("P:") {
                    name = p;
                } else if let Some(d) = l.strip_prefix("F:") {
                    dir = d;
                } else if let Some(f) = l.strip_prefix("R:") {
                    if dir == "usr/share/applications" && f.ends_with(".desktop") && !name.is_empty() {
                        map.entry(name.to_string()).or_insert_with(|| f.trim_end_matches(".desktop").to_string());
                    }
                }
            }
        }
        *g = Some((m, map));
    }
    g.as_ref().and_then(|(_, map)| map.get(pkg).cloned())
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;

    #[test]
    fn a_site_becomes_an_app() {
        let t = site_entry("1f3a", "\u{645}\u{648}\u{642}\u{639} News\nExec=rm", "https://news.example/a?b=1&c=%20", "/x.png").unwrap();
        // the page's name can't add a line of its own
        assert_eq!(t.lines().count(), 8);
        let exec = desktop_field(&t, "Exec").unwrap();
        let argv: Vec<&str> = exec.split_whitespace().filter(|a| !a.starts_with('%')).collect();
        assert_eq!(argv.len(), 5);
        assert_eq!(&argv[..4], ["/usr/bin/noxen-app", "--site", "s1f3a", "https://news.example/a?b=1&c=%20"]);
        assert!(argv[4].starts_with("n:%D9"));
        assert!(site_entry("1f3a", "x", "file:///etc/passwd", "").is_none() && site_entry("1f3a", "x", "https://a b", "").is_none() && site_entry("../x", "x", "https://a", "").is_none());
        assert!(is_site("linux.d.app.noxen.s1f3a") && !is_site("linux.d.app.noxen.s") && !is_site("linux.d.app.noxen.reddit"));
    }

    fn entry(name: &str, body: &[u8]) -> Vec<u8> {
        let mut h = vec![0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[124..135].copy_from_slice(format!("{:011o}", body.len()).as_bytes());
        h.extend_from_slice(body);
        h.resize(512 + body.len().div_ceil(512) * 512, 0);
        h
    }

    #[test]
    fn the_index_is_read_out_of_its_tar_record_by_record() {
        let body = b"P:one\nT:First\n\nP:two\nT:Caf\xc3\xa9\n\nP:last\nT:no empty line after";
        let mut tar = entry(".SIGN.RSA.key", &[7u8; 700]);
        tar.extend(vec![0u8; 1024]);
        tar.extend(entry("DESCRIPTION", b"v1"));
        tar.extend(entry("APKINDEX", body));
        let mut got = Vec::new();
        records(find_index(std::io::Cursor::new(tar)).expect("the entry"), |r| got.push(r.lines().map(String::from).collect::<Vec<_>>()));
        assert_eq!(got, [vec!["P:one", "T:First"], vec!["P:two", "T:Café"], vec!["P:last", "T:no empty line after"]]);
        // cut short or without the entry: none, and no endless loop
        assert!(find_index(std::io::Cursor::new(entry("other", b"x"))).is_none());
        assert!(find_index(std::io::Cursor::new(vec![1u8; 100])).is_none());
    }
}
