//! Widgets of the installed Android apps. The app itself makes its widget,
//! in a process that lives a few seconds: Android's part of the layer
//! (android.appwidget.NoxenWidgetActivity) asks the app's provider for it,
//! draws it once into a PNG and says where it can be pressed. What stays on
//! the home is that picture: an Android widget costs no memory of its own.
//! Made again every half hour, after its app was used, and after a press

use slint::Image;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// One an installed app offers
#[derive(Clone, Default)]
pub struct Offer {
    /// package/class
    pub arg: String,
    pub label: String,
    pub app: String,
    pub cells: (i32, i32),
    pub preview: Option<Image>,
}

/// package/class, both only names
pub fn split(arg: &str) -> Option<(&str, &str)> {
    let (p, c) = arg.split_once('/')?;
    let name = !c.is_empty() && c.len() < 300 && c.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'$'));
    (crate::art::valid(p) && name).then_some((p, c))
}

/// An app's own measure in dp, as cells of about 122 x 112
fn to_cells(w: i32, h: i32) -> (i32, i32) {
    (((w + 12).max(1) as f32 / 122.0).ceil().clamp(1.0, 8.0) as i32, ((h + 18).max(1) as f32 / 112.0).ceil().clamp(1.0, 6.0) as i32)
}

thread_local! {
    /// what the apps offer, and the apps (with their files' times) it is of
    static OFFERS: std::cell::RefCell<Option<(Vec<Stamp>, Vec<Offer>)>> = const { std::cell::RefCell::new(None) };
    /// by number: the picture, and the time of its file
    static SHOWN: std::cell::RefCell<HashMap<i32, (std::time::SystemTime, Image)>> = std::cell::RefCell::default();
}

type Stamp = (String, Option<std::time::SystemTime>);

pub fn installed() -> Vec<Offer> {
    let apps = crate::art::list();
    // read again when an app came, went or was updated
    let now: Vec<Stamp> = apps.iter().map(|a| (a.package.clone(), std::fs::metadata(crate::art::dir(&a.package).join("app.apk")).and_then(|m| m.modified()).ok())).collect();
    if let Some(v) = OFFERS.with(|o| o.borrow().as_ref().filter(|(was, _)| *was == now).map(|(_, v)| v.clone())) {
        return v;
    }
    let mut v = Vec::new();
    for a in apps {
        for p in crate::apk::providers(&crate::art::dir(&a.package).join("app.apk")).unwrap_or_default() {
            let preview = p.preview.and_then(|b| image::load_from_memory(&b).ok()).map(|i| {
                let i = i.thumbnail(500, 400).to_rgba8();
                Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(i.as_raw(), i.width(), i.height()))
            });
            let label = if p.label.is_empty() { a.name.clone() } else { p.label };
            v.push(Offer { arg: format!("{}/{}", a.package, p.class), label, app: a.name.clone(), cells: to_cells(p.min.0, p.min.1), preview });
        }
    }
    OFFERS.with(|o| *o.borrow_mut() = Some((now, v.clone())));
    v
}

pub fn cells(arg: &str) -> (i32, i32) {
    installed().iter().find(|o| o.arg == arg).map_or((3, 2), |o| o.cells)
}

/// In the app's own folder: its box sees nothing else
fn file(arg: &str, id: i32) -> Option<PathBuf> {
    let (p, _) = split(arg)?;
    Some(crate::art::data(p).join(".noxen-widgets").join(format!("{id}.png")))
}

/// The picture of one on the home, and 0 none yet, 1 there, 2 nothing came
pub fn picture(arg: &str, id: i32) -> (Image, i32) {
    let Some(f) = file(arg, id) else { return (Image::default(), 2) };
    let Some(t) = std::fs::metadata(&f).and_then(|m| m.modified()).ok() else {
        SHOWN.with(|s| s.borrow_mut().remove(&id));
        return (Image::default(), if f.with_extension("none").exists() { 2 } else { 0 });
    };
    SHOWN.with(|s| {
        let mut s = s.borrow_mut();
        if let Some((was, i)) = s.get(&id) {
            if *was == t {
                return (i.clone(), 1);
            }
        }
        // written by an app: nothing larger than the screen is read
        let read = || {
            let mut r = image::ImageReader::open(&f).ok()?.with_guessed_format().ok()?;
            let mut l = image::Limits::default();
            (l.max_image_width, l.max_image_height, l.max_alloc) = (Some(2400), Some(2400), Some(32 << 20));
            r.limits(l);
            Some(r.decode().ok()?.to_rgba8())
        };
        match read() {
            Some(i) => {
                let i = Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(i.as_raw(), i.width(), i.height()));
                s.insert(id, (t, i.clone()));
                (i, 1)
            }
            None => (Image::default(), 2),
        }
    })
}

/// To be made, one after the other: number, package/class, points, where
/// pressed (parts of its size)
struct Job {
    id: i32,
    arg: String,
    size: (i32, i32),
    press: Option<(f32, f32)>,
}

static JOBS: Mutex<(Vec<Job>, bool)> = Mutex::new((Vec::new(), false));

const EVERY: u64 = 30 * 60;

fn put(j: Job) {
    let start = {
        let mut q = JOBS.lock().unwrap_or_else(|e| e.into_inner());
        q.0.retain(|o| o.id != j.id || o.press.is_some());
        q.0.push(j);
        !std::mem::replace(&mut q.1, true)
    };
    if start {
        std::thread::spawn(|| loop {
            let j = {
                let mut q = JOBS.lock().unwrap_or_else(|e| e.into_inner());
                if q.0.is_empty() {
                    q.1 = false;
                    return;
                }
                q.0.remove(0)
            };
            make(&j);
            let _ = slint::invoke_from_event_loop(|| {
                if let Some(ui) = crate::controller::ui_handle() {
                    crate::widgets::again(&ui);
                }
            });
        });
    }
}

fn make(j: &Job) {
    let (Some((pkg, class)), Some(f)) = (split(&j.arg), file(&j.arg, j.id)) else { return };
    let Some(dir) = f.parent() else { return };
    let _ = std::fs::create_dir_all(dir);
    let none = f.with_extension("none");
    let _ = std::fs::remove_file(&none);
    let ok = crate::ctl_wl::android_widget(pkg, class, j.id, j.size, j.press);
    if !ok && !f.exists() {
        let _ = std::fs::write(&none, b"");
    }
}

/// Those that are old, or of another size: made again
fn look(all: bool) {
    for (id, arg, (c, r)) in crate::widgets::android() {
        let Some(f) = file(&arg, id) else { continue };
        let size = (c * 122 - 12, r * 112 - 18);
        let old = std::fs::metadata(&f).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_none_or(|d| d.as_secs() >= EVERY);
        // the size it was made for, in the name beside it
        let made = std::fs::read_to_string(f.with_extension("size")).unwrap_or_default();
        let want = format!("{}x{}", size.0, size.1);
        if all || old && !f.with_extension("none").exists() || made != want {
            let _ = f.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(f.with_extension("size"), want);
            put(Job { id, arg, size, press: None });
        }
    }
}

pub fn refresh() {
    look(false);
}

/// Called with the clock: never with the screen off, nor while an app is
/// in front (its frames come first)
pub fn minute(ui: &crate::AppWindow) {
    use slint::ComponentHandle;
    let g = ui.global::<crate::Shell>();
    if g.get_screen() == crate::ScreenId::Home && !g.get_app_open() {
        look(false);
    }
}

/// A press on one: a button in it is the app's to answer, anywhere else
/// opens the app
pub fn tap(id: i32, x: f32, y: f32) {
    let Some((_, arg, (c, r))) = crate::widgets::android().into_iter().find(|(i, ..)| *i == id) else { return };
    let Some((pkg, _)) = split(&arg) else { return };
    let spots = file(&arg, id).and_then(|f| std::fs::read_to_string(f.with_extension("spots")).ok()).unwrap_or_default();
    if in_place(&spots, x, y) {
        put(Job { id, arg: arg.clone(), size: (c * 122 - 12, r * 112 - 18), press: Some((x, y)) });
    } else if let Some(ui) = crate::controller::ui_handle() {
        crate::nx::open_app(&ui, pkg);
    }
}

/// A place that answers without the app's screen: "b left top right bottom"
/// in parts of the size. The last one drawn is on top; an "a" opens the app
fn in_place(spots: &str, x: f32, y: f32) -> bool {
    let mut hit = false;
    for l in spots.lines().take(200) {
        let mut p = l.split_whitespace();
        let kind = p.next();
        let n: Vec<f32> = p.filter_map(|v| v.parse().ok()).collect();
        if let [l, t, r, b] = n[..] {
            if x >= l && x <= r && y >= t && y <= b {
                hit = kind == Some("b");
            }
        }
    }
    hit
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_only() {
        assert_eq!(super::split("org.a.b/org.a.b.W$X"), Some(("org.a.b", "org.a.b.W$X")));
        for bad in ["org.a.b", "org.a.b/", "../x.y/z", "a.b/c d", "a.b/c;rm", "a.b/x/y"] {
            assert_eq!(super::split(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_button_answers_in_its_place_only() {
        let s = "a 0 0 1 1\nb 0.5 0.5 1 1\nb x\n";
        assert!(!super::in_place(s, 0.2, 0.2));
        assert!(super::in_place(s, 0.7, 0.7));
        assert!(!super::in_place("", 0.5, 0.5));
    }

    #[test]
    fn cells_of_androids_sizes() {
        assert_eq!(super::to_cells(110, 40), (1, 1));
        assert_eq!(super::to_cells(250, 110), (3, 2));
        assert_eq!(super::to_cells(9999, 0), (8, 1));
    }
}
