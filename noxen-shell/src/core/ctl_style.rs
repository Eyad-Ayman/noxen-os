//! Aspetto: tema chiaro e scuro, sfondo, palette, forme e pacchetti icone.

use crate::controller::{push_apps, push_toggles, Shared, State};
use crate::with;
use crate::*;
use chrono::{Local, Timelike};
use slint::ComponentHandle;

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
    // source() reads the scheme (AMOLED takes the Lumia colours)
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

pub fn wire(ui: &AppWindow, st: &Shared) {
    {
        let mut s = st.borrow_mut();
        // once: the NOXEN OS look (Nebula, colourful rounded icons) over the
        // style saved by the old shell; changes after that are kept
        if !s.store.data.prefs.contains_key("nx_look_v1") {
            s.store.data.prefs.insert("nx_look_v1".into(), "1".into());
            let c = &mut s.store.data.style;
            c.wallpaper = 0;
            c.palette = 0;
            c.icon_shape = 1;
            c.icon_pack = 1;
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
        apply_from(ui, &s);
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
    setter!(on_set_theme, theme_mode, false);
    setter!(on_set_wallpaper, wallpaper, false);
    setter!(on_set_palette, palette, false);
    setter!(on_set_scheme, scheme, false);
    setter!(on_set_icon_shape, icon_shape, false);
    setter!(on_set_icon_pack, icon_pack, true);
}
