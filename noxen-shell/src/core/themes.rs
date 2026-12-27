//! Whole themes: the colours, the accent, the icons and their shape, the
//! wallpaper, the fonts, the glass, the widgets, the Dock and the corners,
//! changed together. A theme is only choices that Settings also has one by
//! one, so each part can be changed after.

use crate::controller::State;
use crate::{AppWindow, Settings, Style, ThemeCard};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::collections::BTreeMap;

/// The icon styles, by the names in Settings: the number the interface knows
pub const ICONS: [(&str, i32); 4] = [("Glass", 3), ("Colourful", 1), ("Tinted", 0), ("Dark", 2)];
pub const SHAPES: [(&str, i32); 5] = [("Squircle", 1), ("Circle", 0), ("Rounded", 2), ("Square", 3), ("Leaf", 4)];

/// What a theme decides, beside the wallpaper, the icons and their shape
const KEYS: [&str; 16] = [
    "nx_theme", "nx_accent", "nx_font", "nx_clockfont", "nx_clockweight", "nx_clocktint", "nx_dim", "nx_glass", "nx_glasslevel", "nx_glasstint", "nx_cards", "nx_widgetlook", "nx_docklook", "nx_corners",
    "nx_lockstyle", "nx_batstyle",
];

struct Preset {
    name: &'static str,
    wallpaper: i32,
    icons: i32,
    shape: i32,
    set: &'static [(&'static str, &'static str)],
}

/// What is not named in `set` goes back to its first value
const PRESETS: [Preset; 12] = [
    Preset { name: "Crystal", wallpaper: crate::style::FLOW, icons: 3, shape: 1, set: &[] },
    Preset { name: "Colour", wallpaper: 16, icons: 1, shape: 1, set: &[("nx_accent", "Blue"), ("nx_cards", "Rounder")] },
    Preset { name: "Obsidian", wallpaper: 11, icons: 2, shape: 1, set: &[("nx_theme", "NOXEN Obsidian"), ("nx_accent", "Silver"), ("nx_widgetlook", "Solid"), ("nx_docklook", "Solid"), ("nx_clocktint", "Silver")] },
    Preset { name: "Indigo", wallpaper: 12, icons: 3, shape: 1, set: &[("nx_theme", "Indigo Depth"), ("nx_accent", "Indigo"), ("nx_glasstint", "Accent colour"), ("nx_clocktint", "Indigo"), ("nx_widgetlook", "Glass")] },
    Preset { name: "Paper", wallpaper: 15, icons: 0, shape: 2, set: &[("nx_theme", "Paper"), ("nx_accent", "Orange"), ("nx_font", "Droid Serif"), ("nx_clockfont", "Serif"), ("nx_cards", "Sharper"), ("nx_widgetlook", "Solid")] },
    Preset { name: "Graphite", wallpaper: 4, icons: 2, shape: 3, set: &[("nx_theme", "Graphite"), ("nx_accent", "Silver"), ("nx_clockfont", "Mono"), ("nx_cards", "Sharper"), ("nx_docklook", "Solid")] },
    Preset { name: "Aurora", wallpaper: 1, icons: 3, shape: 0, set: &[("nx_theme", "Ocean"), ("nx_accent", "Teal"), ("nx_font", "Google Sans Rounded"), ("nx_clockfont", "Rounded"), ("nx_cards", "Rounder"), ("nx_glasstint", "Accent colour")] },
    Preset { name: "Ember", wallpaper: 2, icons: 1, shape: 1, set: &[("nx_theme", "Rosewood"), ("nx_accent", "Orange"), ("nx_clockweight", "Bold"), ("nx_glasstint", "Accent colour")] },
    Preset { name: "Rose", wallpaper: 9, icons: 0, shape: 0, set: &[("nx_theme", "Plum"), ("nx_accent", "Pink"), ("nx_font", "Google Sans Rounded"), ("nx_clockfont", "Rounded"), ("nx_cards", "Rounder"), ("nx_clocktint", "Accent")] },
    Preset { name: "Forest", wallpaper: 8, icons: 0, shape: 4, set: &[("nx_theme", "Forest"), ("nx_accent", "Green"), ("nx_font", "Google Sans"), ("nx_widgetlook", "Glass"), ("nx_glasstint", "Accent colour")] },
    Preset { name: "Glacier", wallpaper: 3, icons: 3, shape: 1, set: &[("nx_theme", "Ice"), ("nx_accent", "Teal"), ("nx_glasslevel", "Clear"), ("nx_widgetlook", "Clear"), ("nx_clockweight", "Regular")] },
    Preset { name: "Quiet", wallpaper: 10, icons: 2, shape: 1, set: &[("nx_accent", "Silver"), ("nx_widgetlook", "Clear"), ("nx_docklook", "None"), ("nx_clockweight", "Regular"), ("nx_dim", "Light")] },
];

type Kept = BTreeMap<String, String>;

fn by_name(list: &[(&str, i32)], name: &str) -> Option<i32> {
    list.iter().find(|x| x.0 == name).map(|x| x.1)
}

fn by_id(list: &[(&'static str, i32)], id: i32) -> &'static str {
    list.iter().find(|x| x.1 == id).unwrap_or(&list[0]).0
}

/// The choices that live with the style, not in the preferences
pub fn current(st: &State, k: &str) -> Option<String> {
    let c = &st.store.data.style;
    match k {
        "nx_icons" => Some(by_id(&ICONS, c.icon_pack).into()),
        "nx_iconshape" => Some(by_id(&SHAPES, c.icon_shape).into()),
        _ => None,
    }
}

/// One of those was chosen. True: it is saved here
pub fn chosen(ui: &AppWindow, st: &mut State, k: &str, v: &str) -> bool {
    let c = &mut st.store.data.style;
    match k {
        "nx_icons" => c.icon_pack = by_name(&ICONS, v).unwrap_or(3),
        "nx_iconshape" => c.icon_shape = by_name(&SHAPES, v).unwrap_or(1),
        _ => return false,
    }
    st.store.save();
    let g = ui.global::<Style>();
    g.set_icon_pack(st.store.data.style.icon_pack);
    g.set_icon_shape(st.store.data.style.icon_shape);
    true
}

/// Everything a theme decides, as it is now. A choice at its first value is
/// the same as one never made
fn now(st: &State) -> Kept {
    let c = &st.store.data.style;
    let mut m: Kept = KEYS
        .iter()
        .filter_map(|k| {
            let v = st.store.data.prefs.get(*k)?;
            (!v.is_empty() && *v != crate::ctl_settings::first_value(k)).then(|| (k.to_string(), v.clone()))
        })
        .collect();
    for (k, v) in [("wallpaper", c.wallpaper), ("icons", c.icon_pack), ("shape", c.icon_shape)] {
        m.insert(k.into(), v.to_string());
    }
    m
}

fn of(p: &Preset) -> Kept {
    let mut m: Kept = p.set.iter().filter(|(k, v)| *v != crate::ctl_settings::first_value(k)).map(|(k, v)| (k.to_string(), v.to_string())).collect();
    for (k, v) in [("wallpaper", p.wallpaper), ("icons", p.icons), ("shape", p.shape)] {
        m.insert(k.into(), v.to_string());
    }
    m
}

/// Put a theme on
fn wear(ui: &AppWindow, st: &mut State, t: &Kept) {
    let num = |k: &str, max: i32| t.get(k).and_then(|v| v.parse::<i32>().ok()).filter(|v| (-1..=max).contains(v));
    for k in KEYS {
        match t.get(k) {
            Some(v) => st.store.data.prefs.insert(k.to_string(), v.clone()),
            None => st.store.data.prefs.remove(k),
        };
    }
    // the home shows the theme's wallpaper too
    st.store.data.prefs.remove("nx_homewp");
    let c = &mut st.store.data.style;
    c.wallpaper = num("wallpaper", 99).unwrap_or(c.wallpaper);
    c.icon_pack = num("icons", 3).unwrap_or(c.icon_pack).max(0);
    c.icon_shape = num("shape", 4).unwrap_or(c.icon_shape).max(0);
    c.palette = 0;
    if c.scheme == crate::style::AMOLED {
        c.scheme = 0;
    }
    st.store.save();
    crate::wm::apply_prefs(ui, &st.store.data.prefs);
    crate::ctl_style::apply_from(ui, st);
    push(ui, st);
}

/// What a camera reads on another tablet: the choices by their places in
/// the lists, a letter each
pub const CODE: &str = "NOXENTHEME1:";

pub fn code(st: &State) -> String {
    write_code(&now(st))
}

fn write_code(t: &Kept) -> String {
    let mut s = String::from(CODE);
    for (i, k) in KEYS.iter().enumerate() {
        if let Some(p) = t.get(*k).and_then(|v| crate::ctl_settings::option_place(k, v).or_else(|| v.parse().ok())) {
            s.push((b'a' + i as u8) as char);
            s.push_str(&p.to_string());
        }
    }
    for (c, k) in [('W', "wallpaper"), ('I', "icons"), ('S', "shape")] {
        // a picture of your own stays here
        if let Some(v) = t.get(k).and_then(|v| v.parse::<i32>().ok()).filter(|v| (0..100).contains(v)) {
            s.push_str(&format!("{c}{v}"));
        }
    }
    s
}

/// Only choices that exist here come out of it, whatever the code says
fn read_code(text: &str) -> Option<Kept> {
    let body = text.strip_prefix(CODE).filter(|b| b.len() <= 120 && b.is_ascii())?;
    let mut t = Kept::new();
    let mut at = body.char_indices().peekable();
    while let Some((i, c)) = at.next() {
        while at.peek().is_some_and(|(_, d)| d.is_ascii_digit()) {
            at.next();
        }
        let end = at.peek().map(|(j, _)| *j).unwrap_or(body.len());
        let n: usize = body[i + 1..end].parse().ok()?;
        match c {
            'W' if n < 100 => { t.insert("wallpaper".into(), n.to_string()); }
            'I' if n <= 3 => { t.insert("icons".into(), n.to_string()); }
            'S' if n <= 4 => { t.insert("shape".into(), n.to_string()); }
            'a'..='z' => {
                let k = KEYS.get((c as u8 - b'a') as usize)?;
                let v = if *k == "nx_glass" { ["0", "1"].get(n).copied() } else { crate::ctl_settings::option_at(k, n) }?;
                t.insert(k.to_string(), v.to_string());
            }
            _ => return None,
        }
    }
    Some(t)
}

/// Wears a theme seen by the camera. False: not a theme this tablet knows
pub fn from_code(ui: &AppWindow, text: &str) -> bool {
    let (Some(t), Some(st)) = (read_code(text), crate::controller::shared()) else { return false };
    let Ok(mut st) = st.try_borrow_mut() else { return false };
    wear(ui, &mut st, &t);
    true
}

fn slot(n: &str) -> String {
    format!("mytheme_{n}")
}

/// A theme of yours, if one is kept in this place
pub fn mine(st: &State, n: &str) -> Option<bool> {
    let t: Kept = serde_json::from_str(st.store.data.prefs.get(&slot(n))?).ok()?;
    Some(t == now(st))
}

/// A row of the Themes page: "3" a theme, "use:1", "keep:1", "mix"
pub fn act(ui: &AppWindow, st: &mut State, key: &str) {
    if let Some(n) = key.strip_prefix("use:") {
        let t = st.store.data.prefs.get(&slot(n)).and_then(|t| serde_json::from_str::<Kept>(t).ok());
        if let Some(t) = t {
            wear(ui, st, &t);
        }
    } else if let Some(n) = key.strip_prefix("keep:") {
        if let Ok(t) = serde_json::to_string(&now(st)) {
            st.store.data.prefs.insert(slot(n), t);
            st.store.save();
        }
    } else if key == "mix" {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as usize / 1000).unwrap_or(0);
        wear(ui, st, &mix(seed));
    } else if let Some(p) = key.parse::<usize>().ok().and_then(|n| PRESETS.get(n)) {
        wear(ui, st, &of(p));
    }
}

/// The colours of one theme with the shapes of another and the fonts of a
/// third: always parts that were drawn to go together
fn mix(seed: usize) -> Kept {
    let n = PRESETS.len();
    let mut t = of(&PRESETS[seed % n]);
    let (shape, font) = (of(&PRESETS[seed / 13 % n]), of(&PRESETS[seed / 169 % n]));
    for (from, keys) in [(&shape, &["shape", "icons", "nx_cards", "nx_widgetlook", "nx_docklook"][..]), (&font, &["nx_font", "nx_clockfont", "nx_clockweight"][..])] {
        for k in keys {
            match from.get(*k) {
                Some(v) => t.insert(k.to_string(), v.clone()),
                None => t.remove(*k),
            };
        }
    }
    t
}

/// The cards at the top of the Themes page
pub fn push(ui: &AppWindow, st: &State) {
    let cur = now(st);
    let v: Vec<ThemeCard> = PRESETS
        .iter()
        .map(|p| {
            let t = of(p);
            let g = |k: &str| t.get(k).map(String::as_str).unwrap_or("");
            let (surface, accent) = crate::style::sample(g("nx_theme"), g("nx_accent"));
            ThemeCard { name: crate::i18n::tr(p.name).into(), wallpaper: p.wallpaper, icons: p.icons, shape: p.shape, surface, accent, on: t == cur }
        })
        .collect();
    ui.global::<Settings>().set_theme_cards(ModelRc::new(VecModel::from(v)));
}

/// How far the corners of cards, widgets and the Dock are rounded
pub fn round(v: &str) -> f32 {
    match v {
        "Sharper" => 0.45,
        "Rounder" => 1.3,
        _ => 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_only_use_choices_that_exist() {
        for p in &PRESETS {
            for (k, v) in p.set {
                assert!(KEYS.contains(k), "{}: {k}", p.name);
                assert!(crate::ctl_settings::is_option(k, v), "{}: {k} = {v}", p.name);
            }
            assert!(ICONS.iter().any(|i| i.1 == p.icons) && SHAPES.iter().any(|s| s.1 == p.shape), "{}", p.name);
        }
    }

    #[test]
    fn a_theme_goes_through_its_code() {
        for p in &PRESETS {
            let c = write_code(&of(p));
            assert_eq!(read_code(&c), Some(of(p)), "{c}");
            assert!(crate::qr::encode(&c).is_some(), "{c}");
        }
        for bad in ["", "NOXENTHEME1:a99", "NOXENTHEME1:zz", "NOXENTHEME1:W500", "NOXENTHEME1:I9", "http://x"] {
            assert_eq!(read_code(bad), None, "{bad}");
        }
    }

    #[test]
    fn themes_differ_and_mixes_are_whole() {
        for (i, a) in PRESETS.iter().enumerate() {
            assert!(PRESETS[i + 1..].iter().all(|b| of(a) != of(b)), "{}", a.name);
        }
        for s in [0, 7, 991, 123_456] {
            let t = mix(s);
            assert!(["wallpaper", "icons", "shape"].iter().all(|k| t.contains_key(*k)));
        }
    }
}
