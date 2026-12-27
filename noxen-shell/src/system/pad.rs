//! The tablet as a trackpad and keyboard of a computer, over the USB cable.
//! The computer sees an ordinary mouse and keyboard, so it needs no program
//! and it works before its system starts too. The helper adds the two to the
//! USB link and takes them away again; the reports are written here.
use std::cell::RefCell;
use std::io::Write;

use slint::ComponentHandle;

use crate::controller::ui_handle;
use crate::{AppWindow, Pad};

const KEYS: &str = "/dev/hidg0";
const MOUSE: &str = "/dev/hidg1";

#[derive(Default)]
struct Open {
    keys: Option<std::fs::File>,
    mouse: Option<std::fs::File>,
    /// parts of a step smaller than one count
    rest: (f32, f32),
}

thread_local! { static OPEN: RefCell<Open> = RefCell::new(Open::default()); }

/// Never waits: a computer that sleeps takes no reports
fn open(p: &str) -> Option<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true);
    #[cfg(all(feature = "native", target_os = "linux"))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC);
    }
    o.open(p).ok()
}

/// Whole counts of a movement, the rest kept for the next one
fn counts(rest: f32, d: f32) -> (i8, f32) {
    let all = rest + d;
    let n = all.trunc().clamp(-127.0, 127.0);
    (n as i8, (all - n).clamp(-1.0, 1.0))
}

/// USB usage of a character and whether Shift goes with it, US layout
fn usage(c: char) -> Option<(u8, bool)> {
    let l = c.to_ascii_lowercase();
    Some(match c {
        'a'..='z' | 'A'..='Z' => (l as u8 - b'a' + 4, c.is_ascii_uppercase()),
        '1'..='9' => (c as u8 - b'1' + 30, false),
        '0' => (39, false),
        '\n' | '\r' => (40, false),
        '\t' => (43, false),
        ' ' => (44, false),
        _ => {
            // each pair: the key alone, and with Shift
            const PAIRS: [(char, char, u8); 11] = [('-', '_', 45), ('=', '+', 46), ('[', '{', 47), (']', '}', 48), ('\\', '|', 49), (';', ':', 51), ('\'', '"', 52), ('`', '~', 53), (',', '<', 54), ('.', '>', 55), ('/', '?', 56)];
            if let Some(p) = PAIRS.iter().find(|p| p.0 == c || p.1 == c) {
                return Some((p.2, p.1 == c));
            }
            let n = "!@#$%^&*()".find(c)?;
            (30 + n as u8, true)
        }
    })
}

fn named(k: &str) -> Option<u8> {
    Some(match k {
        "esc" => 41,
        "back" => 42,
        "tab" => 43,
        "enter" => 40,
        "right" => 79,
        "left" => 80,
        "down" => 81,
        "up" => 82,
        "del" => 76,
        _ => return None,
    })
}

fn send_key(mods: u8, key: u8) {
    OPEN.with(|o| {
        if let Some(f) = o.borrow_mut().keys.as_mut() {
            let _ = f.write_all(&[mods, 0, key, 0, 0, 0, 0, 0]);
            // and up again: the computer must not repeat it
            std::thread::sleep(std::time::Duration::from_millis(4));
            let _ = f.write_all(&[0; 8]);
        }
    });
}

fn mouse(buttons: u8, dx: i8, dy: i8, wheel: i8) {
    OPEN.with(|o| {
        if let Some(f) = o.borrow_mut().mouse.as_mut() {
            let _ = f.write_all(&[buttons, dx as u8, dy as u8, wheel as u8]);
        }
    });
}

/// Slow is exact, fast goes far
fn speed(d: f32) -> f32 {
    d * (1.0 + (d.abs() / 6.0).min(2.2))
}

pub fn open_pad(ui: &AppWindow) {
    let g = ui.global::<Pad>();
    g.set_state(1);
    g.set_on(true);
    std::thread::spawn(|| {
        let ok = crate::system::helper(&["hid", "on"]);
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = ui_handle() else { return };
            let ready = ok && OPEN.with(|o| {
                let mut o = o.borrow_mut();
                *o = Open { keys: open(KEYS), mouse: open(MOUSE), rest: (0.0, 0.0) };
                o.keys.is_some() && o.mouse.is_some()
            });
            ui.global::<Pad>().set_state(if ready { 2 } else { 3 });
        });
    });
}

fn close() {
    OPEN.with(|o| *o.borrow_mut() = Open::default());
    if let Some(ui) = ui_handle() {
        ui.global::<Pad>().set_on(false);
    }
    std::thread::spawn(|| crate::system::helper(&["hid", "off"]));
}

pub fn wire(ui: &AppWindow) {
    let g = ui.global::<Pad>();
    g.on_close(close);
    g.on_moved(|dx, dy, held| {
        let (x, y) = OPEN.with(|o| {
            let mut o = o.borrow_mut();
            let (x, rx) = counts(o.rest.0, speed(dx));
            let (y, ry) = counts(o.rest.1, speed(dy));
            o.rest = (rx, ry);
            (x, y)
        });
        if x != 0 || y != 0 {
            mouse(held as u8, x, y, 0);
        }
    });
    g.on_click(|b| {
        mouse(b as u8, 0, 0, 0);
        std::thread::sleep(std::time::Duration::from_millis(4));
        mouse(0, 0, 0, 0);
    });
    g.on_hold(|on| mouse(on as u8, 0, 0, 0));
    g.on_wheel(|n| mouse(0, 0, 0, n.clamp(-5, 5) as i8));
    g.on_text(|t| {
        for c in t.chars() {
            if let Some((k, shift)) = usage(c) {
                send_key(if shift { 2 } else { 0 }, k);
            }
        }
    });
    g.on_key(|name, mods| {
        let k = named(&name).or_else(|| name.chars().next().and_then(usage).map(|u| u.0));
        if let Some(k) = k {
            send_key(mods.clamp(0, 15) as u8, k);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_steps_add_up() {
        let (a, r) = counts(0.0, 0.6);
        let (b, r) = counts(r, 0.6);
        assert_eq!((a, b), (0, 1));
        assert!((r - 0.2).abs() < 0.001);
        assert_eq!(counts(0.0, 500.0).0, 127);
        assert_eq!(counts(0.0, -1.5).0, -1);
    }

    #[test]
    fn characters() {
        assert_eq!(usage('a'), Some((4, false)));
        assert_eq!(usage('Z'), Some((29, true)));
        assert_eq!(usage('0'), Some((39, false)));
        assert_eq!(usage(')'), Some((39, true)));
        assert_eq!(usage('?'), Some((56, true)));
        assert_eq!(usage('ع'), None);
    }
}
