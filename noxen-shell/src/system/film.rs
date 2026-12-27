//! Records the screen to a video. This tablet has no video encoder a program
//! can use, so the processor does it: half the size and eight pictures a
//! second, enough to show somebody how a thing is done. A locked screen and
//! apps marked "No pictures of it" are left out.
use std::cell::RefCell;
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::time::{Duration, Instant};

use slint::ComponentHandle;

use crate::controller::{toast, ui_handle};
use crate::{AppWindow, Floats, ScreenId, Shell};

const EVERY: Duration = Duration::from_millis(125);
/// A forgotten recording ends by itself
const LONGEST: u64 = 60 * 60;

type Shot = (u32, u32, Vec<u8>);

struct Now {
    to: SyncSender<Shot>,
    since: Instant,
}

thread_local! {
    static NOW: RefCell<Option<Now>> = const { RefCell::new(None) };
    static TICK: slint::Timer = slint::Timer::default();
}
/// the encoder still works on a picture: the next one is left out
static BUSY: AtomicBool = AtomicBool::new(false);

/// Half the size, both sides even (the video format wants it)
fn half(w: u32, h: u32, rgba: &[u8]) -> Shot {
    let (hw, hh) = ((w / 2) & !1, (h / 2) & !1);
    let mut out = Vec::with_capacity((hw * hh * 3) as usize);
    let at = |x: u32, y: u32, c: usize| rgba[((y * w + x) * 4) as usize + c] as u16;
    for y in 0..hh {
        for x in 0..hw {
            for c in 0..3 {
                let s = at(x * 2, y * 2, c) + at(x * 2 + 1, y * 2, c) + at(x * 2, y * 2 + 1, c) + at(x * 2 + 1, y * 2 + 1, c);
                out.push((s / 4) as u8);
            }
        }
    }
    (hw, hh, out)
}

fn encoder(w: u32, h: u32, sound: bool, out: &std::path::Path) -> std::io::Result<Child> {
    let mut c = Command::new("ffmpeg");
    c.args(["-loglevel", "error", "-y", "-use_wallclock_as_timestamps", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{w}x{h}"), "-i", "-"]);
    if sound {
        c.args(["-f", "alsa", "-ac", "1", "-i", "default", "-c:a", "aac", "-b:a", "64k"]);
    }
    // a turned screen has another shape: it is fitted into the first one
    c.args(["-c:v", "libx264", "-preset", "ultrafast", "-crf", "26", "-pix_fmt", "yuv420p", "-threads", "3", "-shortest", "-movflags", "+faststart"]);
    c.arg(out).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
}

pub fn on() -> bool {
    NOW.with(|n| n.borrow().is_some())
}

pub fn start(ui: &AppWindow, sound: bool) {
    if on() {
        return;
    }
    let sound = sound && crate::plus::pref("nx_nomic").as_deref() != Some("1");
    let dir = crate::files::home().join("Videos/Screen");
    let _ = std::fs::create_dir_all(&dir);
    let path = crate::files::free_name(&dir, &format!("Screen {}.mp4", chrono::Local::now().format("%F %H.%M")));
    let (to, from) = sync_channel::<Shot>(1);
    std::thread::spawn(move || {
        let mut enc: Option<(Child, u32, u32)> = None;
        let mut ok = true;
        for (w, h, rgba) in from {
            let (w, h, pic) = half(w, h, &rgba);
            if enc.is_none() {
                match encoder(w, h, sound, &path) {
                    Ok(c) => enc = Some((c, w, h)),
                    Err(_) => {
                        ok = false;
                        break;
                    }
                }
            }
            let Some((c, ew, eh)) = enc.as_mut() else { break };
            let pic = if (w, h) == (*ew, *eh) { pic } else { fit(&pic, w, h, *ew, *eh) };
            let sent = c.stdin.as_mut().is_some_and(|i| i.write_all(&pic).is_ok());
            BUSY.store(false, Relaxed);
            if !sent {
                ok = false;
                break;
            }
        }
        BUSY.store(false, Relaxed);
        if let Some((mut c, ..)) = enc {
            drop(c.stdin.take());
            ok &= c.wait().is_ok_and(|s| s.success());
        }
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_handle() {
                stop(&ui);
                toast(&ui, if ok { "Saved in Videos, Screen" } else { "The recording could not be saved" });
            }
        });
    });
    NOW.with(|n| *n.borrow_mut() = Some(Now { to, since: Instant::now() }));
    TICK.with(|t| t.start(slint::TimerMode::Repeated, EVERY, picture));
    ui.global::<Floats>().set_filming("0:00".into());
}

/// The whole picture inside another shape, black around it
fn fit(p: &[u8], w: u32, h: u32, ew: u32, eh: u32) -> Vec<u8> {
    let mut out = vec![0u8; (ew * eh * 3) as usize];
    let k = (ew as f32 / w as f32).min(eh as f32 / h as f32);
    let (nw, nh) = (((w as f32 * k) as u32).min(ew), ((h as f32 * k) as u32).min(eh));
    let (ox, oy) = ((ew - nw) / 2, (eh - nh) / 2);
    for y in 0..nh {
        for x in 0..nw {
            let (sx, sy) = (((x as f32 / k) as u32).min(w - 1), ((y as f32 / k) as u32).min(h - 1));
            let (a, b) = (((sy * w + sx) * 3) as usize, (((y + oy) * ew + x + ox) * 3) as usize);
            out[b..b + 3].copy_from_slice(&p[a..a + 3]);
        }
    }
    out
}

fn picture() {
    let Some(ui) = ui_handle() else { return };
    let Some(s) = NOW.with(|n| n.borrow().as_ref().map(|n| n.since.elapsed().as_secs())) else { return };
    if s >= LONGEST {
        stop(&ui);
        return;
    }
    let g = ui.global::<Floats>();
    let t = format!("{}:{:02}", s / 60, s % 60);
    if g.get_filming() != t.as_str() {
        g.set_filming(t.into());
    }
    let sh = ui.global::<Shell>();
    if sh.get_screen_off() || sh.get_screen() == ScreenId::Lock || (sh.get_app_open() && crate::plus::no_picture(&sh.get_app_id())) || BUSY.swap(true, Relaxed) {
        return;
    }
    crate::ctl_wl::in_picture(&ui);
    let sent = ui.window().take_snapshot().is_ok_and(|b| {
        NOW.with(|n| n.borrow().as_ref().is_some_and(|n| n.to.try_send((b.width(), b.height(), b.as_bytes().to_vec())).is_ok()))
    });
    if !sent {
        BUSY.store(false, Relaxed);
    }
}

/// The encoder finishes the file on its own thread
pub fn stop(ui: &AppWindow) {
    TICK.with(|t| t.stop());
    NOW.with(|n| n.borrow_mut().take());
    ui.global::<Floats>().set_filming("".into());
}

pub fn wire(ui: &AppWindow) {
    let w = ui.as_weak();
    ui.global::<Floats>().on_film_stop(move || {
        if let Some(ui) = w.upgrade() {
            stop(&ui);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_the_size_and_even() {
        let p = vec![100u8; 7 * 6 * 4];
        let (w, h, v) = half(7, 6, &p);
        assert_eq!((w, h), (2, 2));
        assert_eq!(v, vec![100; 12]);
    }

    #[test]
    fn a_turned_screen_keeps_its_shape() {
        let v = fit(&[9u8; 4 * 2 * 3], 4, 2, 2, 4);
        assert_eq!(v.len(), 2 * 4 * 3);
        assert_eq!(v.iter().filter(|x| **x == 9).count(), 2 * 3);
    }
}
