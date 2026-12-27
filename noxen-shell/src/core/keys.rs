//! Tasti fisici del telefono (volume e accensione) letti da evdev,
//! in un thread: the kernel gives them as gpio-keys.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    VolumeUp,
    VolumeDown,
    Power,
    PowerLong,
    /// Power and volume down together: a screenshot
    Screenshot,
    /// Hardware Home key (KEY_HOME): back to the home screen
    Home,
    /// Hardware Back key (KEY_BACK): one step back, as the back gesture
    Back,
    /// Hardware Menu / recent apps key (KEY_MENU, KEY_APPSELECT): the app
    /// switcher, as the recents button
    Recents,
    /// The buttons of a headset
    Play,
    Next,
    Prev,
    /// Two taps on the glass: only wakes a dark screen
    Wake,
}

/// Settings > Display: two taps wake the screen
pub static TAP_WAKE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The second of two taps, `now` in ms: near enough to the first, not a bounce
#[cfg(any(feature = "native", test))]
fn second_tap(last: &mut u64, now: u64) -> bool {
    let gap = now.saturating_sub(*last);
    let yes = *last != 0 && (70..=420).contains(&gap);
    *last = if yes { 0 } else { now };
    yes
}

#[cfg(feature = "native")]
const BTN_TOUCH: u16 = 0x14a;

#[cfg(feature = "native")]
const KEY_NEXTSONG: u16 = 163;
#[cfg(feature = "native")]
const KEY_PLAYPAUSE: u16 = 164;
#[cfg(feature = "native")]
const KEY_PREVIOUSSONG: u16 = 165;
#[cfg(feature = "native")]
const KEY_MEDIA: u16 = 226;

/// Power held right now (the keys sit on two input devices: the combo for a
/// screenshot needs both)
static POWER_DOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static VOLDOWN_DOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The power press under way: its id, bit 31 once it is used (long press or
/// screenshot) so its release is not a short press too
static POWER_HELD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Seconds since the epoch of the last touch or key (screen timeout)
pub static LAST_ACTIVITY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Seconds since the shell started, on a monotonic clock: setting the date or
/// time must not look like hours of inactivity and turn the screen off
pub fn mono_secs() -> u64 {
    static START: std::sync::OnceLock<web_time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(web_time::Instant::now).elapsed().as_secs() + 1
}

/// Milliseconds on the same clock (double presses)
pub fn mono_ms() -> u64 {
    static START: std::sync::OnceLock<web_time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(web_time::Instant::now).elapsed().as_millis() as u64 + 1
}

/// The device's own navigation keys: bit 1 Back, bit 2 Home or Menu
pub static NAV_KEYS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Back and Home (or Menu) as real keys: "Device buttons only" can work
pub fn has_nav_keys() -> bool {
    NAV_KEYS.load(std::sync::atomic::Ordering::Relaxed) == 3
}

pub fn touch_activity() {
    LAST_ACTIVITY.store(mono_secs(), std::sync::atomic::Ordering::Relaxed);
}

#[cfg(feature = "native")]
pub fn listen<F: Fn(Key) + Send + Sync + Clone + 'static>(on_key: F) {
    use crate::evdev_lite::{enumerate, EV_KEY, KEY_APPSELECT, KEY_BACK, KEY_HOME, KEY_HOMEPAGE, KEY_MENU, KEY_POWER, KEY_VOLUMEDOWN, KEY_VOLUMEUP};
    touch_activity();
    for mut dev in enumerate() {
        // Back with Home or Menu: the device has its own navigation keys
        // (the Galaxy Tab A's touch keys and home button, an S4's keys)
        if dev.has_key(KEY_BACK) || dev.has_key(KEY_HOME) || dev.has_key(KEY_HOMEPAGE) || dev.has_key(KEY_MENU) || dev.has_key(KEY_APPSELECT) {
            use std::sync::atomic::Ordering::Relaxed;
            let mut k = NAV_KEYS.load(Relaxed);
            if dev.has_key(KEY_BACK) { k |= 1; }
            if dev.has_key(KEY_HOME) || dev.has_key(KEY_HOMEPAGE) || dev.has_key(KEY_MENU) || dev.has_key(KEY_APPSELECT) { k |= 2; }
            NAV_KEYS.store(k, Relaxed);
        }
        if !(dev.has_key(KEY_VOLUMEUP) || dev.has_key(KEY_VOLUMEDOWN) || dev.has_key(KEY_POWER) || dev.has_key(KEY_HOME) || dev.has_key(KEY_HOMEPAGE) || dev.has_key(KEY_BACK) || dev.has_key(KEY_MENU) || dev.has_key(KEY_APPSELECT) || dev.has_key(KEY_MEDIA) || dev.has_key(KEY_PLAYPAUSE)) {
            // Touchscreen and the rest: only note that the user is there
            let on_key = on_key.clone();
            let mut tap = 0;
            let _ = std::thread::Builder::new().name("touch-watch".into()).spawn(move || loop {
                let Ok(events) = dev.read_events() else { return };
                if TAP_WAKE.load(std::sync::atomic::Ordering::Relaxed) && events.iter().any(|e| e.kind == EV_KEY && e.code == BTN_TOUCH && e.value == 1) && second_tap(&mut tap, mono_ms()) {
                    on_key(Key::Wake);
                }
                touch_activity();
            });
            continue;
        }
        let on_key = on_key.clone();
        // Power: short press on release, long press after 600 ms held
        let held = &POWER_HELD;
        let mut tap = 0;
        let _ = std::thread::Builder::new().name("keys".into()).spawn(move || loop {
            let Ok(events) = dev.read_events() else { return };
            for ev in events {
                if ev.kind != EV_KEY {
                    continue;
                }
                touch_activity();
                // the tablet's glass has its touch keys on the same device
                if ev.code == BTN_TOUCH {
                    if ev.value == 1 && TAP_WAKE.load(std::sync::atomic::Ordering::Relaxed) && second_tap(&mut tap, mono_ms()) {
                        on_key(Key::Wake);
                    }
                    continue;
                }
                if ev.code == KEY_POWER {
                    use std::sync::atomic::Ordering::SeqCst;
                    if ev.value == 1 {
                        POWER_DOWN.store(true, SeqCst);
                        let id = (held.fetch_add(1, SeqCst) + 1) & 0x7fff_ffff;
                        held.store(id, SeqCst);
                        if VOLDOWN_DOWN.load(SeqCst) {
                            held.store(id | 0x8000_0000, SeqCst);
                            on_key(Key::Screenshot);
                            continue;
                        }
                        let on_key = on_key.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_millis(600));
                            // Still the same press and not released: long press
                            if held.compare_exchange(id, id | 0x8000_0000, SeqCst, SeqCst).is_ok() {
                                on_key(Key::PowerLong);
                            }
                        });
                    } else if ev.value == 0 {
                        POWER_DOWN.store(false, SeqCst);
                        let v = held.load(SeqCst);
                        if v & 0x8000_0000 == 0 {
                            // Released before 600 ms: short press. Bump so the timer sees a new id
                            held.store((v + 1) & 0x7fff_ffff, SeqCst);
                            on_key(Key::Power);
                        } else {
                            held.store((v + 1) & 0x7fff_ffff, SeqCst);
                        }
                    }
                    continue;
                }
                if ev.code == KEY_VOLUMEDOWN {
                    use std::sync::atomic::Ordering::SeqCst;
                    VOLDOWN_DOWN.store(ev.value != 0, SeqCst);
                    if ev.value == 1 && POWER_DOWN.load(SeqCst) {
                        // the power press becomes part of the screenshot
                        POWER_HELD.fetch_or(0x8000_0000, SeqCst);
                        on_key(Key::Screenshot);
                        continue;
                    }
                    if ev.value == 2 && POWER_DOWN.load(SeqCst) {
                        continue;
                    }
                }
                // Solo la pressione (1) e la ripetizione (2), non il rilascio
                if ev.value == 0 {
                    continue;
                }
                match ev.code {
                    KEY_VOLUMEUP => on_key(Key::VolumeUp),
                    KEY_VOLUMEDOWN => on_key(Key::VolumeDown),
                    KEY_HOME | KEY_HOMEPAGE if ev.value == 1 => on_key(Key::Home),
                    KEY_BACK if ev.value == 1 => on_key(Key::Back),
                    KEY_MENU | KEY_APPSELECT if ev.value == 1 => on_key(Key::Recents),
                    KEY_MEDIA | KEY_PLAYPAUSE if ev.value == 1 => on_key(Key::Play),
                    KEY_NEXTSONG if ev.value == 1 => on_key(Key::Next),
                    KEY_PREVIOUSSONG if ev.value == 1 => on_key(Key::Prev),
                    _ => {}
                }
            }
        });
    }
}

#[cfg(not(feature = "native"))]
pub fn listen<F: Fn(Key) + Send + Sync + Clone + 'static>(_on_key: F) {}

#[cfg(test)]
mod tap_tests {
    #[test]
    fn two_taps_wake() {
        let mut l = 0;
        assert!(!super::second_tap(&mut l, 1000));
        assert!(super::second_tap(&mut l, 1200));
        // a third is a first again
        assert!(!super::second_tap(&mut l, 1400));
        // too late, too near
        assert!(!super::second_tap(&mut l, 3000));
        assert!(!super::second_tap(&mut l, 3030));
    }
}
