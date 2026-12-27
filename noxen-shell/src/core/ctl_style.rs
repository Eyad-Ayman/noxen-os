//! Aspetto: tema chiaro e scuro, sfondo, palette, forme e pacchetti icone.

use crate::controller::{push_apps, push_toggles, Shared, State};
use crate::with;
use crate::*;
use chrono::{Local, Timelike};
use slint::ComponentHandle;
use slint::Model as _;

thread_local! {
    /// the pictures listed in the wallpaper picker, in its order
    static PICS: std::cell::RefCell<Vec<std::path::PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn is_dark(mode: i32) -> bool {
    match mode {
        0 => true,
        1 => false,
        _ => crate::style::auto_dark(Local::now().hour()),
    }
}

/// Applica allo schermo l'aspetto salvato
pub fn apply_from(ui: &AppWindow, st: &State) {
    let c = &st.store.data.style;
    let g = ui.global::<Style>();
    // source() reads the scheme (AMOLED takes the bright colours)
    g.set_scheme(c.scheme);
    crate::style::apply(ui, is_dark(c.theme_mode) || c.scheme == crate::style::AMOLED, c.wallpaper, c.palette, c.scheme);
    g.set_theme_mode(c.theme_mode);
    g.set_wallpaper(c.wallpaper);
    g.set_palette(c.palette);
    g.set_scheme(c.scheme);
    g.set_icon_shape(c.icon_shape);
    g.set_icon_pack(c.icon_pack);
}

fn sync_dark_toggle(ui: &AppWindow, st: &mut State) {
    let dark = is_dark(st.store.data.style.theme_mode) || st.store.data.style.scheme == crate::style::AMOLED;
    if let Some(t) = st.toggles.iter_mut().find(|t| t.id == "dark") {
        t.on = dark;
    }
    push_toggles(ui, st);
}

/// A picture of yours as the wallpaper (made to fit on a thread)
pub fn use_file(src: std::path::PathBuf, home: bool) {
    if let Some(ui) = crate::controller::ui_handle() {
        crate::controller::toast(&ui, "Setting your picture as the wallpaper…");
    }
    std::thread::spawn(move || {
        let r = crate::style::save_custom(&src, home);
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = crate::controller::ui_handle() else { return };
            match r {
                Ok(()) => {
                    crate::style::forget_custom(home);
                    crate::style::push_custom_thumbs(&ui);
                    let g = ui.global::<Style>();
                    if home {
                        g.invoke_set_home_wallpaper(crate::style::CUSTOM);
                    } else {
                        g.invoke_set_wallpaper(crate::style::CUSTOM);
                    }
                }
                Err(e) => crate::controller::toast(&ui, &format!("Could not use this picture: {}", e.chars().take(60).collect::<String>())),
            }
        });
    });
}

pub fn wire(ui: &AppWindow, st: &Shared) {
    {
        let mut s = st.borrow_mut();
        // once: the NOXEN OS look (Nebula, colourful rounded icons) over the
        // style saved by the old shell; changes after that are kept
        if !s.store.data.prefs.contains_key("nx_look_v1") {
            s.store.data.prefs.insert("nx_look_v1".into(), "1".into());
            let c = &mut s.store.data.style;
            c.wallpaper = crate::style::FLOW;
            c.palette = 0;
            c.icon_shape = 1;
            c.icon_pack = 1;
            s.store.save();
        }
        // once: Flow in place of the first wallpaper, if that was still there
        if !s.store.data.prefs.contains_key("nx_look_v2") {
            s.store.data.prefs.insert("nx_look_v2".into(), "1".into());
            if s.store.data.style.wallpaper == 0 {
                s.store.data.style.wallpaper = crate::style::FLOW;
            }
            s.store.save();
        }
        // once: the clear glass icons; the colourful ones are in Themes
        if !s.store.data.prefs.contains_key("nx_look_v3") {
            s.store.data.prefs.insert("nx_look_v3".into(), "1".into());
            s.store.data.style.icon_pack = 3;
            s.store.save();
        }
        // once: a full Dock as on an iPad (the phone's Phone and Messages
        // are not on the tablet, which left the browser and Camera alone)
        if !s.store.data.prefs.contains_key("nx_dock_v1") {
            s.store.data.prefs.insert("nx_dock_v1".into(), "1".into());
            let mut d = s.store.data.dock.clone();
            d.retain(|x| x != "phone" && x != "messages");
            for id in ["browser", "files", "mail", "notes", "calendar", "camera"] {
                if d.len() < 6 && !d.iter().any(|x| x == id) {
                    d.push(id.to_string());
                }
            }
            s.store.data.dock = d;
            s.store.save();
        }
        if !s.store.data.prefs.contains_key("nx_dock_v2") {
            s.store.data.prefs.insert("nx_dock_v2".into(), "1".into());
            if s.store.data.dock.len() < 7 && !s.store.data.dock.iter().any(|x| x == "photos") {
                s.store.data.dock.push("photos".into());
            }
            s.store.save();
        }
        // once: the home in its new order, the tools in a folder. The order
        // there was is kept beside it
        if !s.store.data.prefs.contains_key("nx_home_v1") {
            let was = s.store.data.app_order.join(",");
            s.store.data.prefs.insert("nx_home_v1".into(), was);
            let d = &mut s.store.data;
            let tools: Vec<String> = ["code", "terminal", "windows", "cast"].iter().filter(|a| !d.folders.iter().any(|f| f.apps.iter().any(|x| x == *a))).map(|a| a.to_string()).collect();
            if tools.len() >= 2 {
                d.folders.push(crate::store::Folder { id: "folder.tools".into(), name: crate::i18n::tr("Tools"), apps: tools });
            }
            let old = std::mem::take(&mut d.app_order);
            d.app_order = crate::controller::HOME.iter().map(|x| x.to_string()).chain(old.into_iter().filter(|o| !crate::controller::HOME.contains(&o.as_str()))).collect();
            // the Dock too, if it is still the one it came with
            let dock = ["browser", "files", "photos", "camera", "notes", "calendar", "mail"];
            if d.dock.len() == dock.len() && dock.iter().all(|x| d.dock.iter().any(|y| y == x)) {
                d.dock = dock.iter().map(|x| x.to_string()).collect();
            }
            s.store.save();
        }
        apply_from(ui, &s);
        crate::themes::push(ui, &s);
        sync_dark_toggle(ui, &mut s);
    }
    let g = ui.global::<Style>();
    macro_rules! setter {
        ($cb:ident, $field:ident, $apps:expr) => {
            g.$cb(with!(ui, st, |ui, s, v| {
                s.store.data.style.$field = v;
                if stringify!($field) == "wallpaper" {
                    s.store.data.style.palette = 0;
                }
                s.store.save();
                apply_from(&ui, &s);
                sync_dark_toggle(&ui, &mut s);
                if $apps {
                    push_apps(&ui, &s);
                }
            }));
        };
    }
    g.on_set_home_wallpaper(with!(ui, st, |ui, s, i| {
        s.store.data.prefs.insert("nx_homewp".into(), i.to_string());
        s.store.save();
        crate::style::set_home_wp(&ui, i);
    }));
    // your pictures: found and made small in the background, a few at a time
    g.on_scan_pics(|| {
        let Some(ui) = crate::controller::ui_handle() else { return };
        let g = ui.global::<Style>();
        g.set_pics(slint::ModelRc::new(slint::VecModel::<slint::Image>::default()));
        g.set_pics_busy(true);
        std::thread::spawn(|| {
            let list = crate::style::find_pictures();
            let paths = list.clone();
            let _ = slint::invoke_from_event_loop(move || PICS.with(|p| *p.borrow_mut() = paths));
            let mut batch: Vec<(u32, u32, Vec<u8>)> = Vec::new();
            let n = list.len();
            for (k, p) in list.into_iter().enumerate() {
                let t = image::open(&p).map(|i| i.thumbnail(240, 240).to_rgba8()).ok();
                let t = t.map(|t| (t.width(), t.height(), t.into_raw())).unwrap_or((1, 1, vec![0, 0, 0, 0]));
                batch.push(t);
                if batch.len() == 6 || k + 1 == n {
                    let b = std::mem::take(&mut batch);
                    let _ = slint::invoke_from_event_loop(move || {
                        let Some(ui) = crate::controller::ui_handle() else { return };
                        let g = ui.global::<Style>();
                        let mut v: Vec<slint::Image> = g.get_pics().iter().collect();
                        for (w, h, px) in b {
                            v.push(slint::Image::from_rgba8(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&px, w, h)));
                        }
                        g.set_pics(slint::ModelRc::new(slint::VecModel::from(v)));
                    });
                }
            }
            let _ = slint::invoke_from_event_loop(|| {
                if let Some(ui) = crate::controller::ui_handle() {
                    ui.global::<Style>().set_pics_busy(false);
                }
            });
        });
    });
    g.on_use_pic(|i, home| {
        if let Some(src) = PICS.with(|p| p.borrow().get(i as usize).cloned()) {
            use_file(src, home);
        }
    });
    crate::style::push_custom_thumbs(ui);
    setter!(on_set_theme, theme_mode, false);
    setter!(on_set_wallpaper, wallpaper, false);
    setter!(on_set_palette, palette, false);
    setter!(on_set_scheme, scheme, false);
    setter!(on_set_icon_shape, icon_shape, false);
    setter!(on_set_icon_pack, icon_pack, true);
}
