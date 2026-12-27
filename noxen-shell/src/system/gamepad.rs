//! A game controller, over Bluetooth or USB. In an app its buttons are arrows
//! and Enter, or, when places were given, fingers on those places: the stick
//! is a finger that is pulled from its middle. Everywhere B goes back, the
//! middle button goes home and Select shows the open apps.
use std::collections::BTreeMap;
use std::sync::Mutex;

/// (name shown, evdev code)
pub const BUTTONS: [(&str, u16); 10] = [("A", 304), ("B", 305), ("X", 307), ("Y", 308), ("L1", 310), ("R1", 311), ("L2", 312), ("R2", 313), ("Start", 315), ("Stick", 0)];
const HOME: u16 = 316;
const SELECT: u16 = 314;

/// Where each button touches, in percent of the app's window
pub type Places = BTreeMap<String, (f32, f32)>;

/// "A 80 75;Stick 18 72"
pub fn read(t: &str) -> Places {
    t.split(';')
        .filter_map(|x| {
            let mut p = x.split(' ');
            let n = p.next()?;
            let ok = |v: f32| v.is_finite() && (0.0..=100.0).contains(&v);
            let (a, b): (f32, f32) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?);
            (BUTTONS.iter().any(|b| b.0 == n) && ok(a) && ok(b)).then(|| (n.to_string(), (a, b)))
        })
        .collect()
}

pub fn write(p: &Places) -> String {
    p.iter().map(|(k, (a, b))| format!("{k} {a:.0} {b:.0}")).collect::<Vec<_>>().join(";")
}

#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// kind (0 down, 1 move, 2 up), finger, percent of the window
    Finger(u8, i32, f32, f32),
    /// a key by its evdev code
    Key(u32),
    Back,
    Home,
    Recents,
}

#[derive(Default)]
pub struct State {
    pub places: Places,
    stick: (f32, f32),
    pulled: bool,
    hat: (i32, i32),
}

/// how far the stick's finger goes, in percent of the width
const REACH: f32 = 9.0;

impl State {
    pub fn button(&mut self, code: u16, down: bool) -> Option<Out> {
        match code {
            HOME => return down.then_some(Out::Home),
            SELECT => return down.then_some(Out::Recents),
            _ => {}
        }
        let i = BUTTONS.iter().position(|b| b.1 == code && code != 0)?;
        if let Some(&(x, y)) = self.places.get(BUTTONS[i].0) {
            return Some(Out::Finger(if down { 0 } else { 2 }, 10 + i as i32, x, y));
        }
        if !down {
            return None;
        }
        Some(match BUTTONS[i].0 {
            "B" => Out::Back,
            "A" => Out::Key(28),
            "X" => Out::Key(57),
            "Y" => Out::Key(18),
            "Start" => Out::Key(1),
            "L1" | "L2" => Out::Key(104),
            _ => Out::Key(109),
        })
    }

    /// The cross, as -1, 0 or 1 on one axis
    pub fn cross(&mut self, vertical: bool, v: i32) -> Option<Out> {
        let was = if vertical { std::mem::replace(&mut self.hat.1, v) } else { std::mem::replace(&mut self.hat.0, v) };
        if v == 0 || v == was {
            return None;
        }
        Some(Out::Key(match (vertical, v < 0) {
            (true, true) => 103,
            (true, false) => 108,
            (false, true) => 105,
            (false, false) => 106,
        }))
    }

    /// The left stick, -1 to 1
    pub fn stick(&mut self, vertical: bool, v: f32) -> Vec<Out> {
        if vertical { self.stick.1 = v } else { self.stick.0 = v }
        let Some(&(cx, cy)) = self.places.get("Stick") else { return Vec::new() };
        let (x, y) = self.stick;
        let far = (x * x + y * y).sqrt();
        let id = 10 + BUTTONS.len() as i32;
        if far < 0.22 {
            return if std::mem::take(&mut self.pulled) { vec![Out::Finger(2, id, cx, cy)] } else { Vec::new() };
        }
        let mut v = Vec::new();
        if !std::mem::replace(&mut self.pulled, true) {
            v.push(Out::Finger(0, id, cx, cy));
        }
        let k = 1.0 / far.max(1.0);
        v.push(Out::Finger(1, id, cx + x * k * REACH, cy + y * k * REACH));
        v
    }
}

/// An axis value between its ends as -1 to 1
fn part(v: i32, lo: i32, hi: i32) -> f32 {
    if hi <= lo { 0.0 } else { ((v - lo) as f32 / (hi - lo) as f32 * 2.0 - 1.0).clamp(-1.0, 1.0) }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn connected() -> usize {
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).len()
}

/// The app in front changed, or its places did
pub fn use_places(p: Places) {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(State { places: p, ..Default::default() });
}

#[cfg(feature = "native")]
fn done(v: Vec<Out>) {
    if v.is_empty() {
        return;
    }
    crate::keys::touch_activity();
    let _ = slint::invoke_from_event_loop(move || {
        let Some(ui) = crate::controller::ui_handle() else { return };
        for o in v {
            match o {
                Out::Finger(k, slot, x, y) => crate::ctl_wl::touch_shown(&ui, k, slot, x, y),
                Out::Key(c) => crate::ctl_wl::hw_key(Some(c), Vec::new(), ""),
                Out::Back => crate::controller::on_key(crate::keys::Key::Back),
                Out::Home => crate::controller::on_key(crate::keys::Key::Home),
                Out::Recents => crate::controller::on_key(crate::keys::Key::Recents),
            }
        }
    });
}

/// Every half minute: a controller that came since then
#[cfg(feature = "native")]
pub fn look() {
    use crate::evdev_lite::{open_path, EV_KEY};
    std::thread::spawn(|| {
        for e in std::fs::read_dir("/dev/input").into_iter().flatten().flatten() {
            let p = e.path().to_string_lossy().into_owned();
            if !p.contains("/event") || SEEN.lock().unwrap_or_else(|e| e.into_inner()).contains(&p) {
                continue;
            }
            let Some(mut dev) = open_path(&p) else { continue };
            if !dev.has_key(304) {
                continue;
            }
            SEEN.lock().unwrap_or_else(|e| e.into_inner()).push(p.clone());
            let ends = [dev.ends(0), dev.ends(1)];
            let _ = std::thread::Builder::new().name("gamepad".into()).spawn(move || {
                while let Ok(events) = dev.read_events() {
                    let mut out = Vec::new();
                    {
                        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
                        let s = s.get_or_insert_with(State::default);
                        for ev in events {
                            match (ev.kind, ev.code) {
                                (EV_KEY, c) if ev.value < 2 => out.extend(s.button(c, ev.value == 1)),
                                (3, c @ (0 | 1)) => {
                                    let (lo, hi) = ends[c as usize].unwrap_or((-32768, 32767));
                                    out.extend(s.stick(c == 1, part(ev.value, lo, hi)));
                                }
                                (3, c @ (16 | 17)) => out.extend(s.cross(c == 17, ev.value.signum())),
                                _ => {}
                            }
                        }
                    }
                    done(out);
                }
                SEEN.lock().unwrap_or_else(|e| e.into_inner()).retain(|x| *x != p);
            });
        }
    });
}

// ---------- The editor ----------

thread_local! { static EDITED: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) }; }

/// Where a right hand and a left hand usually are in a game
const USUAL: &str = "A 82 82;B 90 74;X 74 74;Y 82 66;L1 10 40;R1 90 40;L2 10 28;R2 90 28;Start 50 8;Stick 18 78";

/// The app opens, then its buttons lie over it
pub fn edit(ui: &crate::AppWindow, app: &str) {
    use slint::ComponentHandle;
    EDITED.with(|e| *e.borrow_mut() = app.to_string());
    let kept = crate::plus::pref(&format!("pad_{app}")).map(|t| read(&t)).filter(|p| !p.is_empty()).unwrap_or_else(|| read(USUAL));
    let v: Vec<crate::Place> = kept.into_iter().map(|(name, (x, y))| crate::Place { name: name.into(), x, y }).collect();
    ui.global::<crate::Pad>().set_places(slint::ModelRc::new(slint::VecModel::from(v)));
    crate::nx::open_app(ui, app);
    slint::Timer::single_shot(std::time::Duration::from_millis(1200), || {
        if let Some(ui) = crate::controller::ui_handle() {
            ui.global::<crate::Pad>().set_places_on(true);
        }
    });
}

pub fn wire(ui: &crate::AppWindow) {
    use slint::{ComponentHandle, Model};
    ui.global::<crate::Pad>().on_places_done(|keep| {
        let Some(ui) = crate::controller::ui_handle() else { return };
        let g = ui.global::<crate::Pad>();
        g.set_places_on(false);
        let p: Places = if keep { g.get_places().iter().map(|p| (p.name.to_string(), (p.x, p.y))).collect() } else { Places::new() };
        let app = EDITED.with(|e| e.borrow().clone());
        crate::controller::remember(&format!("pad_{app}"), write(&p));
        use_places(p);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_as_text() {
        let p = read("A 80 75;Stick 18 72;Q 1 1;B 200 3;X nan 2;Y");
        assert_eq!(p.len(), 2);
        assert_eq!(write(&p), "A 80 75;Stick 18 72");
    }

    #[test]
    fn a_button_is_a_finger_only_with_a_place() {
        let mut s = State::default();
        assert_eq!(s.button(304, true), Some(Out::Key(28)));
        assert_eq!(s.button(304, false), None);
        s.places = read("A 80 75");
        assert_eq!(s.button(304, true), Some(Out::Finger(0, 10, 80.0, 75.0)));
        assert_eq!(s.button(304, false), Some(Out::Finger(2, 10, 80.0, 75.0)));
        assert_eq!(s.button(HOME, true), Some(Out::Home));
        assert_eq!(s.button(999, true), None);
    }

    #[test]
    fn the_stick_pulls_one_finger_and_lets_go() {
        let mut s = State { places: read("Stick 20 70"), ..Default::default() };
        assert!(s.stick(false, 0.1).is_empty());
        let v = s.stick(false, 1.0);
        assert_eq!(v.len(), 2);
        assert!(matches!(v[0], Out::Finger(0, _, x, _) if x == 20.0));
        assert_eq!(s.stick(false, 0.9).len(), 1);
        assert!(matches!(s.stick(false, 0.0)[..], [Out::Finger(2, _, _, _)]));
        assert_eq!(part(255, 0, 255), 1.0);
        assert_eq!(part(5, 5, 5), 0.0);
    }

    #[test]
    fn the_cross_presses_once() {
        let mut s = State::default();
        assert_eq!(s.cross(true, -1), Some(Out::Key(103)));
        assert_eq!(s.cross(true, -1), None);
        assert_eq!(s.cross(true, 0), None);
    }
}
