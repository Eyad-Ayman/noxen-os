//! The last part of docs/IDEAS-300.md: what each app may do and gets, the
//! link with a phone or a computer, downloads that go on, settings that can
//! be taken back, and small checks every half minute. The pages are in
//! Settings, NOXEN Tools; the sheets and overlays in ui/noxen/plus.slint.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::Duration;

use chrono::{Datelike, Local, Timelike};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::controller::{self, model, shared, toast, ui_handle, State};
use crate::ctl_settings::{act as row_act, danger, h, nav, note, opt, pb, sw, val};
use crate::{AppWindow, Files, Icons, NotifItem, PRow, Perf, Plus, SRow, ScreenId, Shell, Sys};

type Prefs = BTreeMap<String, String>;

pub(crate) fn pref(k: &str) -> Option<String> {
    shared()?.try_borrow().ok()?.store.data.prefs.get(k).cloned()
}

pub(crate) fn set_pref(k: &str, v: &str) {
    let Some(st) = shared() else { return };
    if let Ok(mut st) = st.try_borrow_mut() {
        st.store.data.prefs.insert(k.into(), v.into());
        st.store.save();
    };
}

fn on(p: &Prefs, k: &str, def: bool) -> bool {
    p.get(k).map(|v| v == "1").unwrap_or(def)
}

/// Which of the choices is kept there; the first when none is
fn num(p: &Prefs, k: &str, list: &[&str]) -> usize {
    p.get(k).and_then(|v| list.iter().position(|x| x == v)).unwrap_or(0)
}

thread_local! {
    static LIVE: Cell<bool> = const { Cell::new(false) };
}

/// Also while the state is held
fn live_now() -> bool {
    LIVE.with(|l| l.get())
}

fn live() -> bool {
    shared().and_then(|st| st.try_borrow().ok().map(|s| s.live)).unwrap_or(false)
}

fn front(ui: &AppWindow) -> String {
    let g = ui.global::<Shell>();
    if g.get_app_open() && !g.get_screen_off() { g.get_app_id().to_string() } else { String::new() }
}

fn name_of(id: &str) -> String {
    controller::app_names().into_iter().find(|(a, _)| a == id).map(|(_, n)| n).unwrap_or_else(|| id.to_string())
}

fn tell(title: &str, text: &str) {
    crate::more::tell("settings", title, text);
}

/// From a thread
fn tell_any(title: &str, text: String) {
    let title = title.to_string();
    let _ = slint::invoke_from_event_loop(move || tell(&title, &text));
}

/// "a 3;b 5" as kept in one preference
fn read_counts(t: &str) -> HashMap<String, (u64, u64)> {
    t.split(';')
        .filter_map(|x| {
            let mut p = x.split(' ');
            Some((p.next().filter(|k| !k.is_empty())?.to_string(), (p.next()?.parse().ok()?, p.next()?.parse().ok()?)))
        })
        .collect()
}

fn write_counts(m: &HashMap<String, (u64, u64)>) -> String {
    let mut v: Vec<String> = m.iter().map(|(k, (a, b))| format!("{k} {a} {b}")).collect();
    v.sort();
    v.join(";")
}

// ---------- What an app gets while it is open ----------

/// Brightness choices on the page of an app; 0 leaves it as it is
pub const BRIGHT: [&str; 5] = ["As it is", "25%", "50%", "75%", "100%"];
/// Memory an app may take in the background, in MB
pub const RAM: [&str; 5] = ["No limit", "300 MB", "500 MB", "800 MB", "1200 MB"];

#[derive(Default)]
struct Before {
    app: String,
    bright: Option<(f32, bool)>,
    mode: Option<i32>,
}

thread_local! {
    static BEFORE: RefCell<Before> = RefCell::new(Before::default());
    static CLOSE_ONCE: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

/// Another app is in front ("" the home): the last one's settings go, this
/// one's come. Called by the interface when it changes
fn front_changed(ui: &AppWindow) {
    let id = front(ui);
    let old = BEFORE.with(|b| {
        let mut b = b.borrow_mut();
        if b.app == id { None } else { Some(std::mem::replace(&mut *b, Before { app: id.clone(), ..Default::default() })) }
    });
    let Some(old) = old else { return };
    let sys = ui.global::<Sys>();
    if let Some((v, auto)) = old.bright {
        sys.set_brightness(v);
        sys.set_auto_bright(auto);
        if live() {
            crate::system::set_brightness(v);
        }
    }
    if let Some(m) = old.mode {
        ui.global::<Perf>().invoke_set_mode(m);
    }
    crate::nx::gestures_wait(false);
    once_over(&old.app);
    if id.is_empty() {
        return;
    }
    let Some(st) = shared() else { return };
    let (bright, turbo, still, clean) = {
        let Ok(s) = st.try_borrow() else { return };
        let p = &s.store.data.prefs;
        (num(p, &format!("ab_{id}"), &BRIGHT), on(p, &format!("at_{id}"), false), on(p, &format!("ag_{id}"), false), on(p, &format!("af_{id}"), false))
    };
    let mut now = Before { app: id.clone(), ..Default::default() };
    if (1..BRIGHT.len()).contains(&bright) {
        now.bright = Some((sys.get_brightness(), sys.get_auto_bright()));
        let v = bright as f32 * 0.25;
        sys.set_auto_bright(false);
        sys.set_brightness(v);
        if live() {
            crate::system::set_brightness(v);
        }
    }
    let perf = ui.global::<Perf>();
    if turbo && perf.get_mode() != 1 {
        now.mode = Some(perf.get_mode());
        perf.invoke_set_mode(1);
    }
    crate::nx::gestures_wait(still);
    crate::gamepad::use_places(pref(&format!("pad_{id}")).map(|t| crate::gamepad::read(&t)).unwrap_or_default());
    if clean {
        perf.invoke_clean_ram();
    }
    BEFORE.with(|b| *b.borrow_mut() = now);

}

/// An Android app is asked for with little memory free
pub fn warn_heavy() {
    let free = mem_kb().0 / 1024;
    if free > 0 && free < 350 {
        controller::toast_any("Little memory is free: it may open slowly. Close an app you don't use");
    }
}

/// (available, total) in KB
fn mem_kb() -> (u64, u64) {
    let t = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let g = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).and_then(|l| l.split_whitespace().next()).and_then(|v| v.parse().ok()).unwrap_or(0);
    (g("MemAvailable:"), g("MemTotal:"))
}

/// Screenshots and the picture for a computer leave this app out
pub fn no_picture(id: &str) -> bool {
    pref(&format!("nopic_{id}")).as_deref() == Some("1") || crate::guard::is_locked(id)
}

/// May this screenshot be taken
pub fn may_shoot(ui: &AppWindow) -> bool {
    let id = front(ui);
    id.is_empty() || pref(&format!("nopic_{id}")).as_deref() != Some("1")
}

/// Camera or microphone "only this time": taken back when the app is left
pub fn once(app: &str, what: &str) {
    crate::perms::set(app, what, true);
    CLOSE_ONCE.with(|c| c.borrow_mut().push((app.to_string(), what.to_string())));
    keep_once();
}

pub fn is_once(app: &str, what: &str) -> bool {
    CLOSE_ONCE.with(|c| c.borrow().iter().any(|(a, w)| a == app && w == what))
}

fn once_over(app: &str) {
    // still on the page of Settings where it was given
    if app == "settings" || app.is_empty() {
        return;
    }
    let gone: Vec<(String, String)> = CLOSE_ONCE.with(|c| {
        let mut c = c.borrow_mut();
        let (a, b): (Vec<_>, Vec<_>) = c.drain(..).partition(|(a, _)| a == app);
        *c = b;
        a
    });
    if gone.is_empty() {
        return;
    }
    slint::Timer::single_shot(Duration::ZERO, move || {
        for (a, w) in &gone {
            crate::perms::set(a, w, false);
        }
        keep_once();
    });
}

/// Kept too: a power cut must not leave the camera allowed for good
fn keep_once() {
    let t = CLOSE_ONCE.with(|c| c.borrow().iter().map(|(a, w)| format!("{a}:{w}")).collect::<Vec<_>>().join(","));
    slint::Timer::single_shot(Duration::ZERO, move || controller::remember("perm_once", t));
}

// ---------- Notifications ----------

/// Hours at which the apps that wait tell what came
const DIGEST: [u32; 3] = [12, 17, 21];

thread_local! {
    static WAITING: RefCell<BTreeMap<String, u32>> = const { RefCell::new(BTreeMap::new()) };
    static DIGEST_DONE: Cell<u32> = const { Cell::new(99) };
}

/// Into the shade without a sound or a banner: this conversation is muted,
/// or its app tells three times a day
pub fn silent(p: &Prefs, app: &str, title: &str) -> bool {
    if chats(p).iter().any(|(a, t)| a == app && t == title) {
        return true;
    }
    let later = on(p, &format!("dig_{app}"), false);
    if later {
        WAITING.with(|w| *w.borrow_mut().entry(app.to_string()).or_insert(0) += 1);
    }
    later
}

pub fn chats(p: &Prefs) -> Vec<(String, String)> {
    p.get("mute_chats").map(|t| t.lines().filter_map(|l| l.split_once('\t')).map(|(a, b)| (a.to_string(), b.to_string())).collect()).unwrap_or_default()
}

/// "Mute" under a notification
pub fn mute_chat(s: &mut State, app: &str, title: &str) {
    let mut v = chats(&s.store.data.prefs);
    let one = (app.to_string(), title.replace(['\n', '\t'], " "));
    if !v.contains(&one) {
        v.insert(0, one);
        v.truncate(50);
        put_chats(s, &v);
    }
}

fn put_chats(s: &mut State, v: &[(String, String)]) {
    s.store.data.prefs.insert("mute_chats".into(), v.iter().map(|(a, b)| format!("{a}\t{b}")).collect::<Vec<_>>().join("\n"));
    s.store.save();
}

/// On the lock screen some apps say only that something came
pub fn veil(ui: &AppWindow, p: &Prefs, n: &mut NotifItem) {
    if ui.global::<Shell>().get_screen() == ScreenId::Lock && on(p, &format!("hide_{}", n.app_id), false) {
        n.app = name_of(&n.app_id).into();
        n.text = crate::i18n::tr("New notification").into();
    }
}

fn digest_tick() {
    let hour = Local::now().hour();
    if !DIGEST.contains(&hour) || DIGEST_DONE.with(|d| d.replace(hour)) == hour {
        return;
    }
    let v = WAITING.with(|w| std::mem::take(&mut *w.borrow_mut()));
    if !v.is_empty() {
        let t = v.iter().map(|(a, n)| format!("{}: {n}", name_of(a))).collect::<Vec<_>>().join("\n");
        tell("While you were busy", &t);
    }
}

// ---------- Memory ----------

thread_local! {
    /// pid -> (name, first MB, last MB, looks, times it grew)
    static GROW: RefCell<HashMap<u32, (String, u64, u64, u32, u32)>> = RefCell::new(HashMap::new());
    static SAID: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static WEEK: RefCell<Option<HashMap<String, (u64, u64)>>> = const { RefCell::new(None) };
    static LOOK: Cell<u32> = const { Cell::new(0) };
}

fn say_once(key: &str) -> bool {
    SAID.with(|s| {
        let mut s = s.borrow_mut();
        let new = !s.iter().any(|x| x == key);
        if new {
            s.push(key.to_string());
        }
        new
    })
}

/// An hour of looks every five minutes, nearly always bigger, and by much:
/// it does not give memory back
fn leaks(first: u64, last: u64, looks: u32, grew: u32) -> bool {
    looks >= 12 && grew * 10 >= looks * 7 && last >= first + 150 && last * 2 >= first * 3
}

fn week() -> String {
    let w = Local::now().iso_week();
    format!("{}-W{:02}", w.year(), w.week())
}

fn read_week(p: &Prefs) -> HashMap<String, (u64, u64)> {
    p.get("ram_week").and_then(|t| t.split_once('|')).filter(|(w, _)| *w == week()).map(|(_, l)| read_counts(l)).unwrap_or_default()
}

/// Average MB of each app this week, the biggest first
fn week_list(m: &HashMap<String, (u64, u64)>) -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = m.iter().filter(|(_, (_, n))| *n > 0).map(|(k, (s, n))| (k.clone(), s / n)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v
}

fn memory_tick(ui: &AppWindow, p: &Prefs) {
    let n = LOOK.with(|l| l.replace(l.get().wrapping_add(1)));
    let (free, total) = mem_kb();
    // before the system has to close something by itself
    if on(p, "nx_lowram", true) && total > 0 && free * 100 < total * 8 && say_once(&format!("low {}", Local::now().format("%F %H"))) {
        let big = crate::lab::processes(1).into_iter().next().map(|(n, _, mb)| format!("{n}: {mb} MB")).unwrap_or_default();
        tell("Memory is nearly full", &format!("{}. {big}", crate::i18n::tr("Close an app you don't use")));
    }
    let front = front(ui);
    let apps: Vec<(String, i32)> = {
        let Some(st) = shared() else { return };
        let Ok(s) = st.try_borrow() else { return };
        s.recents.iter().filter(|r| crate::flow::can_close(&r.id, r.android)).map(|r| (r.id.clone(), crate::ctl_mem::app_mem(&r.id, r.android, s.live))).collect()
    };
    for (id, mb) in &apps {
        let most = p.get(&format!("rl_{id}")).and_then(|v| v.strip_suffix(" MB")).and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
        if most > 0 && *mb > most {
            if *id != front && !crate::wm::has_window(id) {
                let gone = id.clone();
                slint::Timer::single_shot(Duration::ZERO, move || {
                    if let Some(ui) = ui_handle() {
                        ui.global::<Shell>().invoke_close_recent(gone.into());
                    }
                });
                tell("Closed: over its memory limit", &format!("{}: {mb} MB", name_of(id)));
            } else if say_once(&format!("over {id}")) {
                tell("Over its memory limit", &format!("{}: {mb} MB", name_of(id)));
            }
        }
    }
    if n % 10 != 9 {
        return;
    }
    // every five minutes
    let kept = WEEK.with(|w| {
        let mut w = w.borrow_mut();
        let m = w.get_or_insert_with(|| read_week(p));
        for (id, mb) in apps.iter().filter(|(_, mb)| *mb > 0) {
            let e = m.entry(id.clone()).or_default();
            e.0 += *mb as u64;
            e.1 += 1;
        }
        (n % 60 == 59 && !m.is_empty()).then(|| format!("{}|{}", week(), write_counts(m)))
    });
    if let Some(t) = kept {
        controller::remember("ram_week", t);
    }
    crate::bg(|| {
        let v = crate::lab::processes(12);
        let _ = slint::invoke_from_event_loop(move || {
            GROW.with(|g| {
                let mut g = g.borrow_mut();
                g.retain(|pid, _| v.iter().any(|(_, p, _)| p == pid));
                for (name, pid, mb) in v {
                    let e = g.entry(pid).or_insert((name, mb, mb, 0, 0));
                    e.3 += 1;
                    e.4 += (mb > e.2) as u32;
                    e.2 = mb;
                    if leaks(e.1, e.2, e.3, e.4) && say_once(&format!("leak {pid}")) {
                        tell("An app keeps taking more memory", &format!("{}: {} → {} MB. {}", e.0, e.1, e.2, crate::i18n::tr("Close it and open it again")));
                    }
                }
            });
        });
    });
}

fn weekly_report(p: &Prefs) {
    let now = Local::now();
    let mark = week();
    if !on(p, "nx_ramreport", false) || now.weekday() != chrono::Weekday::Fri || now.hour() < 17 || p.get("ram_told") == Some(&mark) {
        return;
    }
    let m = WEEK.with(|w| w.borrow().clone()).unwrap_or_else(|| read_week(p));
    let v = week_list(&m);
    if v.is_empty() {
        return;
    }
    controller::remember("ram_told", mark);
    tell("Memory this week", &v.iter().take(5).map(|(id, mb)| format!("{}: {mb} MB", name_of(id))).collect::<Vec<_>>().join("\n"));
}

// ---------- Battery ----------

pub const UNTIL: [&str; 9] = ["Off", "12:00", "14:00", "16:00", "18:00", "20:00", "22:00", "23:00", "00:00"];

/// Minutes from now to "HH:MM", the next one
fn minutes_to(t: &str, now: i64) -> Option<i64> {
    let (h, m) = t.split_once(':')?;
    let at = h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?;
    Some((at - now).rem_euclid(1440))
}

fn until_tick(ui: &AppWindow, p: &Prefs) {
    let Some(want) = p.get("nx_until").filter(|v| *v != "Off") else { return };
    let sys = ui.global::<Sys>();
    let now = Local::now();
    let Some(left) = minutes_to(want, (now.hour() * 60 + now.minute()) as i64) else { return };
    // the hour came (or it was set for this very minute)
    if left == 0 {
        controller::remember("nx_until", "Off".into());
        return;
    }
    if sys.get_charging() || ui.global::<Perf>().get_mode() == 2 {
        return;
    }
    // ten minutes more than needed: the last percents go faster
    if crate::extra::minutes_left().is_some_and(|m| m < left + 10) {
        ui.global::<Perf>().invoke_set_mode(2);
        tell("Battery Saver is on", &format!("{} {want}", crate::i18n::tr("So the battery lasts until")));
    }
}

thread_local! {
    static VIDEO: Cell<(u32, bool)> = const { Cell::new((0, false)) };
    static SAVED_LOW: Cell<bool> = const { Cell::new(false) };
    static SOUND_TO: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Five minutes into a video the screen gives a little less light; the
/// slider stays where it was
fn video_tick(ui: &AppWindow, p: &Prefs) {
    let f = ui.global::<Files>();
    let playing = on(p, "nx_videodim", false) && front(ui) == "files" && f.get_viewer() == "video" && f.get_playing();
    let (n, dim) = VIDEO.with(|v| v.get());
    let sys = ui.global::<Sys>();
    if !playing {
        VIDEO.with(|v| v.set((0, false)));
        if dim {
            crate::system::set_brightness(sys.get_brightness());
        }
        return;
    }
    let now = n + 1 >= 10 && !sys.get_auto_bright();
    if now && !dim {
        crate::system::set_brightness(sys.get_brightness() * 0.8);
    }
    VIDEO.with(|v| v.set((n + 1, dim || now)));
}

/// Four percent left: what is not on the storage yet goes there now
fn last_percents(ui: &AppWindow) {
    let sys = ui.global::<Sys>();
    let low = sys.get_has_battery() && (0..=4).contains(&sys.get_battery()) && !sys.get_charging();
    if SAVED_LOW.with(|s| s.replace(low)) || !low {
        return;
    }
    crate::predict::save();
    if let Some(st) = shared() {
        if let Ok(s) = st.try_borrow() {
            s.store.save();
        }
    }
    crate::bg(|| {
        let _ = std::process::Command::new("sync").status();
    });
    tell("The battery is about to run out", "Your notes and settings are saved. Plug the charger in");
}

/// Each headset, and the tablet's speaker, with its own volume
fn sound_tick(ui: &AppWindow, p: &Prefs) {
    if !on(p, "nx_outvol", true) {
        return;
    }
    let t = std::fs::read_to_string(crate::system::ASOUND_CONF).unwrap_or_default();
    let to = sound_to(t.lines().next().unwrap_or(""));
    let old = SOUND_TO.with(|s| s.replace(Some(to.clone())));
    let sys = ui.global::<Sys>();
    if let Some(old) = old.filter(|o| *o != to) {
        controller::remember(&format!("vol_{old}"), format!("{:.3}", sys.get_media_volume()));
        if let Some(v) = pref(&format!("vol_{to}")).and_then(|v| v.parse::<f32>().ok()) {
            sys.set_media_volume(v.clamp(0.0, 1.0));
            controller::apply_volumes(ui);
        }
    }
}

/// The first line of asound.conf names the headphones
fn sound_to(line: &str) -> String {
    line.rsplit_once("Bluetooth ").map(|(_, m)| m.trim().replace(':', "")).filter(|m| !m.is_empty()).unwrap_or_else(|| "speaker".into())
}

// ---------- Network ----------

/// A known network much stronger than a weak one in use
fn stronger<'a>(near: &'a [crate::system::WifiNet], known: &[String]) -> Option<&'a str> {
    let now = near.iter().find(|n| n.active)?;
    if now.signal >= 45 {
        return None;
    }
    near.iter().filter(|n| !n.active && n.ssid != now.ssid && known.contains(&n.ssid) && n.signal >= now.signal + 25).max_by_key(|n| n.signal).map(|n| n.ssid.as_str())
}

fn wifi_tick(p: &Prefs) {
    if !on(p, "nx_strongwifi", false) || LOOK.with(|l| l.get()) % 6 != 0 {
        return;
    }
    let known: Vec<String> = crate::flow::known().unwrap_or_default().into_iter().map(|k| k.name).collect();
    crate::bg(move || {
        let near = crate::system::wifi_scan();
        if let Some(n) = stronger(&near, &known) {
            let ok = std::process::Command::new("nmcli").args(["-w", "20", "con", "up", "id", n]).output().is_ok_and(|o| o.status.success());
            if ok {
                controller::toast_any(&format!("{} {n}", crate::i18n::tr("Moved to a stronger network:")));
            }
        }
    });
}

/// The Wi-Fi in use as a code a phone's camera joins
fn wifi_code() -> Result<(String, String), String> {
    let ask = |a: &[&str]| std::process::Command::new("nmcli").args(a).output().map(|o| String::from_utf8_lossy(&o.stdout).trim_end_matches('\n').to_string()).unwrap_or_default();
    let on = ask(&["-t", "-f", "NAME,TYPE", "con", "show", "--active"]);
    let con = on.lines().map(crate::system::split_terse).find(|f| f.get(1).is_some_and(|t| t.contains("wireless"))).and_then(|f| f.into_iter().next()).ok_or("Connect to a Wi-Fi network first")?;
    let ssid = ask(&["-e", "no", "-g", "802-11-wireless.ssid", "con", "show", "id", &con]);
    let kind = ask(&["-g", "802-11-wireless-security.key-mgmt", "con", "show", "id", &con]);
    let key = ask(&["-s", "-e", "no", "-g", "802-11-wireless-security.psk", "con", "show", "id", &con]);
    if !kind.is_empty() && key.is_empty() {
        return Err("The system does not give out this network's password".into());
    }
    let name = if ssid.is_empty() { con } else { ssid };
    Ok((crate::qr::wifi(&name, &key), name))
}

/// Who else is on this Wi-Fi: every address is knocked at once, those that
/// answer are in the kernel's table
fn neighbours() -> Vec<(String, String)> {
    #[cfg(feature = "native")]
    let me = crate::cast::my_ip().unwrap_or_default();
    #[cfg(not(feature = "native"))]
    let me = String::new();
    let Some((net, _)) = me.rsplit_once('.') else { return Vec::new() };
    if let Ok(s) = std::net::UdpSocket::bind("0.0.0.0:0") {
        for i in 1..255 {
            let _ = s.send_to(b"", (format!("{net}.{i}"), 9));
            if i % 32 == 0 {
                std::thread::sleep(Duration::from_millis(60));
            }
        }
    }
    std::thread::sleep(Duration::from_secs(2));
    let router = crate::lab::gateway().unwrap_or_default();
    let mut v = arp(&std::fs::read_to_string("/proc/net/arp").unwrap_or_default());
    for (ip, what) in v.iter_mut() {
        if *ip == router {
            *what = format!("{} · {what}", crate::i18n::tr("Router"));
        }
    }
    v.insert(0, (me, crate::i18n::tr("This tablet")));
    v
}

fn arp(t: &str) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = t
        .lines()
        .skip(1)
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .filter(|f| f.len() >= 6 && f[2] != "0x0" && f[3] != "00:00:00:00:00:00" && f[5].starts_with("wl"))
        .map(|f| (f[0].to_string(), f[3].to_string()))
        .collect();
    v.sort_by_key(|(ip, _)| ip.rsplit('.').next().and_then(|n| n.parse::<u32>().ok()));
    v
}

// ---------- Downloads that go on ----------

static LOADING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The name a link is saved under
fn link_name(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or("");
    let last = path.split_once("://").map(|(_, r)| r).unwrap_or(path).split('/').skip(1).last().unwrap_or("");
    let n: String = percent_encoding::percent_decode_str(last).decode_utf8_lossy().chars().filter(|c| !c.is_control() && *c != '/').take(120).collect();
    if n.trim_start_matches('.').is_empty() { "download".into() } else { n.trim_start_matches('.').to_string() }
}

fn downloads_tick(p: &Prefs, now: bool) {
    use std::sync::atomic::Ordering;
    let list = crate::lists::read(p, "links");
    let night = on(p, "nx_nightdl", false) && !(1..6).contains(&Local::now().hour());
    if list.is_empty() || (night && !now) || !crate::system::wifi_connected() || LOADING.swap(true, Ordering::SeqCst) {
        return;
    }
    crate::bg(move || {
        let dir = crate::files::home().join("Downloads");
        for url in list {
            let name = link_name(&url);
            let part = dir.join(format!("{name}.part"));
            controller::work_notif("links", "files", "Downloading", &name, None);
            // -c: from where it stopped, after a lost network or a restart
            let ok = std::process::Command::new("wget").args(["-q", "-c", "-T", "30", "-O"]).arg(&part).arg("--").arg(&url).status().is_ok_and(|s| s.success());
            if !ok {
                controller::work_notif("links", "files", "It will go on later", &name, None);
                continue;
            }
            let to = crate::files::free_name(&dir, &name);
            if std::fs::rename(&part, &to).is_ok() {
                controller::work_notif("links", "files", "Downloaded", &name, None);
                let _ = slint::invoke_from_event_loop(move || {
                    let Some(st) = shared() else { return };
                    let Ok(mut s) = st.try_borrow_mut() else { return };
                    if let Some(i) = crate::lists::read(&s.store.data.prefs, "links").iter().position(|x| *x == url) {
                        crate::lists::remove(&mut s, "links", i);
                    }
                });
            }
        }
        LOADING.store(false, Ordering::SeqCst);
    });
}

// ---------- Settings that can be taken back ----------

thread_local! {
    static WAS: RefCell<Option<Prefs>> = const { RefCell::new(None) };
}

/// Choices a person makes; counters and dates are not
fn is_choice(k: &str) -> bool {
    k.starts_with("nx_") || k.starts_with("g_") || k.starts_with("fl_") || k.starts_with("rt_")
        || matches!(k, "lock_left" | "lock_right" | "lockscreen" | "gridcols" | "gridtab" | "iconsize" | "nightsched" | "nightcolor" | "quietsched" | "saversched" | "volkeys" | "powerapp" | "noanim" | "contrast" | "android_idle")
}

/// One line each, newest first: time, key, before, after. "-": not chosen
fn changes(was: &Prefs, now: &Prefs, when: &str) -> Vec<String> {
    let keys: std::collections::BTreeSet<&String> = was.keys().chain(now.keys()).filter(|k| is_choice(k)).collect();
    let v = |p: &Prefs, k: &str| p.get(k).map(|x| x.replace(['\t', '\n'], " ")).unwrap_or_else(|| "-".into());
    keys.into_iter().filter(|k| was.get(*k) != now.get(*k)).map(|k| format!("{when}\t{k}\t{}\t{}", v(was, k), v(now, k))).collect()
}

fn history_tick() {
    let new = {
        let Some(st) = shared() else { return };
        let Ok(s) = st.try_borrow() else { return };
        let now = &s.store.data.prefs;
        WAS.with(|w| {
            let mut w = w.borrow_mut();
            let v = w.as_ref().map(|was| changes(was, now, &Local::now().format("%d %b, %H:%M").to_string())).unwrap_or_default();
            if w.is_none() || !v.is_empty() {
                *w = Some(now.clone());
            }
            // everything at once is a backup put back or a Space, not a choice
            if v.is_empty() || v.len() > 12 { None } else { Some(v.into_iter().chain(now.get("set_hist").into_iter().flat_map(|t| t.lines().map(String::from))).take(30).collect::<Vec<_>>().join("\n")) }
        })
    };
    if let Some(t) = new {
        controller::remember("set_hist", t);
    }
}

fn history(p: &Prefs) -> Vec<[String; 4]> {
    p.get("set_hist").map(|t| t.lines().filter_map(|l| l.split('\t').map(String::from).collect::<Vec<_>>().try_into().ok()).collect()).unwrap_or_default()
}

fn take_back(ui: &AppWindow, n: usize) {
    let Some(st) = shared() else { return };
    let (k, v) = {
        let Ok(mut s) = st.try_borrow_mut() else { return };
        let Some([_, k, old, _]) = history(&s.store.data.prefs).into_iter().nth(n) else { return };
        if old == "-" {
            s.store.data.prefs.remove(&k);
        } else {
            s.store.data.prefs.insert(k.clone(), old.clone());
        }
        s.store.save();
        (k, old)
    };
    crate::wm::pref_changed(ui, &k, v == "1");
    if let Ok(s) = st.try_borrow() {
        crate::ctl_settings::reapply(ui, &s, &k, &v);
    }
    toast(ui, "As it was before");
}

// ---------- Simple mode ----------

/// Fewer and bigger things, nothing that moves by mistake
const SIMPLE: [(&str, &str); 12] = [
    ("iconsize", "Large"), ("gridtab", "4 columns"), ("nx_labels", "1"), ("nx_homelock", "1"), ("nx_bigtouch", "1"), ("contrast", "1"),
    ("nx_multitask", "0"), ("nx_widgets", "0"), ("g_dbl", "Off"), ("g_3up", "Off"), ("g_3down", "Off"), ("g_3tap", "Off"),
];

fn simple_put(p: &mut Prefs, on: bool) {
    if on {
        let old: Prefs = SIMPLE.iter().map(|(k, _)| (k.to_string(), p.get(*k).cloned().unwrap_or_else(|| "-".into()))).collect();
        if !p.contains_key("simple_back") {
            p.insert("simple_back".into(), serde_json::to_string(&old).unwrap_or_default());
        }
        p.extend(SIMPLE.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    } else if let Some(old) = p.remove("simple_back").and_then(|t| serde_json::from_str::<Prefs>(&t).ok()) {
        for (k, v) in old {
            if v == "-" { p.remove(&k); } else { p.insert(k, v); }
        }
    }
}

// ---------- The photo frame and the photo on the home ----------

thread_local! {
    static SHOWN: Cell<usize> = const { Cell::new(0) };
    static FRAME: slint::Timer = slint::Timer::default();
}

/// Chosen in Files, else the newest of Pictures
fn frame_list() -> Vec<PathBuf> {
    let v: Vec<PathBuf> = pref("frame_pics").unwrap_or_default().lines().map(PathBuf::from).filter(|p| p.exists()).collect();
    if !v.is_empty() {
        return v;
    }
    let mut l: Vec<_> = crate::files::list(&crate::files::home().join("Pictures"), false).into_iter().filter(|e| e.kind == crate::files::Kind::Image).collect();
    l.sort_by_key(|e| std::cmp::Reverse(e.modified));
    l.into_iter().take(40).map(|e| e.path).collect()
}

pub fn set_frame(list: &[PathBuf]) {
    controller::remember("frame_pics", list.iter().take(60).map(|p| p.display().to_string()).filter(|p| !p.contains('\n')).collect::<Vec<_>>().join("\n"));
    SHOWN.with(|s| s.set(0));
    slint::Timer::single_shot(Duration::from_millis(50), || photo(false));
}

/// The next picture, read and made small away from the interface's thread
fn photo(big: bool) {
    let list = frame_list();
    if list.is_empty() {
        return;
    }
    let n = SHOWN.with(|s| s.replace(s.get().wrapping_add(1)));
    let p = list[n % list.len()].clone();
    let most = if big { 1920 } else { 480 };
    crate::bg(move || {
        let Some(img) = image::ImageReader::open(&p).ok().and_then(|r| r.with_guessed_format().ok()).and_then(|r| r.decode().ok()) else { return };
        let img = img.thumbnail(most, most).to_rgb8();
        let buf = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::clone_from_slice(img.as_raw(), img.width(), img.height());
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = ui_handle() else { return };
            let g = ui.global::<Plus>();
            if big {
                g.set_frame_image(slint::Image::from_rgb8(buf));
            } else {
                g.set_photo(slint::Image::from_rgb8(buf));
                g.set_has_photo(true);
            }
        });
    });
}

pub fn frame(ui: &AppWindow, show: bool) {
    ui.global::<Plus>().set_frame_on(show);
    FRAME.with(|t| t.stop());
    if show {
        photo(true);
        FRAME.with(|t| t.start(slint::TimerMode::Repeated, Duration::from_secs(20), || photo(true)));
    } else {
        // a full picture is several MB
        ui.global::<Plus>().set_frame_image(Default::default());
    }
}

/// The screen is about to go off by itself. On the charger the frame comes
/// instead, over the lock screen: closing it leaves the tablet locked
pub fn frame_instead(ui: &AppWindow) -> bool {
    let g = ui.global::<Plus>();
    let charging = ui.global::<Sys>().get_charging();
    if g.get_frame_on() {
        if !charging {
            frame(ui, false);
        }
        return charging;
    }
    if !charging || pref("nx_frame").as_deref() != Some("1") || frame_list().is_empty() {
        return false;
    }
    ui.global::<Shell>().set_controls_open(false);
    ui.global::<Shell>().set_screen(ScreenId::Lock);
    crate::guard::screen_off(ui);
    frame(ui, true);
    true
}

// ---------- What the home shows ----------

fn home_tick(ui: &AppWindow) {
    let g = ui.global::<Plus>();
    g.set_charge_left(if ui.global::<Sys>().get_charging() { crate::extra::minutes_left().map(|m| crate::extra::span(m)).unwrap_or_default() } else { String::new() }.into());
    let now = Local::now();
    let min = now.hour() as i32 * 60 + now.minute() as i32;
    if let Some(t) = crate::extra::prayers_today() {
        // sunrise is not a prayer
        let (i, m) = (0..6).filter(|i| *i != 1).map(|i| (i, t[i])).find(|(_, m)| *m >= min).unwrap_or((0, t[0]));
        g.set_prayer(crate::i18n::tr(crate::extra::PRAYERS[i]).into());
        g.set_prayer_at(crate::extra::hm(m).into());
    }
    let days = {
        let Some(st) = shared() else { return };
        let Ok(s) = st.try_borrow() else { return };
        crate::lists::read(&s.store.data.prefs, "days")
    };
    let today = now.date_naive();
    let next = days.iter().filter(|l| l.as_str() >= today.format("%F").to_string().as_str()).min();
    let (name, left) = next.map(|l| crate::lists::show("days", l, today)).unwrap_or_default();
    g.set_day_name(name.into());
    g.set_day_left(left.into());
    if on_home("photo") && !g.get_has_photo() {
        photo(false);
    }
}

fn on_home(kind: &str) -> bool {
    pref("nx_wlist").is_some_and(|v| v.split(',').any(|k| k == kind))
}

/// The newest files, for the widget (Files counts them anyway)
pub fn recent_files(ui: &AppWindow, all: &[crate::files::Entry]) {
    let mut v: Vec<&crate::files::Entry> = all.iter().filter(|e| e.kind != crate::files::Kind::Dir).collect();
    v.sort_by_key(|e| std::cmp::Reverse(e.modified));
    let rows = v.iter().take(3).map(|e| PRow { key: format!("file:{}", e.path.display()).into(), title: e.name.clone().into(), sub: crate::files::human_size(e.size).into(), ..Default::default() }).collect();
    ui.global::<Plus>().set_recent_files(model(rows));
}

// ---------- Finding the tablet ----------

thread_local! {
    static RING: slint::Timer = slint::Timer::default();
    static RINGS: Cell<u32> = const { Cell::new(0) };
}

/// Loud, whatever the volume and Do Not Disturb say, for a minute at most
pub fn ring(start: bool) {
    RING.with(|t| t.stop());
    if !start {
        return;
    }
    RINGS.with(|r| r.set(0));
    let once = || {
        controller::play_system(crate::feedback::Sound::Ring(0), 1.0);
        crate::feedback::vibrate(400);
    };
    once();
    RING.with(|t| {
        t.start(slint::TimerMode::Repeated, Duration::from_secs(4), move || {
            if RINGS.with(|r| r.replace(r.get() + 1)) >= 15 {
                RING.with(|t| t.stop());
            } else {
                once();
            }
        })
    });
}

// ---------- Said aloud, translated, enlarged ----------

fn arabic(t: &str) -> bool {
    t.chars().filter(|c| ('\u{600}'..='\u{6FF}').contains(c)).count() * 3 > t.chars().filter(|c| c.is_alphabetic()).count()
}

/// The copied text in the voice of the maps' guidance; again: silence
fn speak() {
    static SAYING: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);
    let mut g = SAYING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(mut c) = g.take() {
        let going = matches!(c.try_wait(), Ok(None));
        let _ = c.kill();
        let _ = c.wait();
        if going {
            return;
        }
    }
    let Some(t) = controller::clip_latest() else {
        controller::toast_any("Copy a text first");
        return;
    };
    let voice = if arabic(&t) { "ar" } else { "en" };
    match std::process::Command::new("espeak-ng").args(["-v", voice, "-s", "150", "--", &t]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
        Ok(c) => *g = Some(c),
        Err(_) => controller::toast_any("The voice (espeak-ng) is not installed"),
    }
}

fn translate(ui: &AppWindow) {
    let Some(t) = controller::clip_latest() else {
        toast(ui, "Copy a text first");
        return;
    };
    let t: String = t.chars().take(1500).collect();
    let to = if arabic(&t) { "en" } else { "ar" };
    #[cfg(feature = "native")]
    crate::ctl_wl::open_url(ui, &format!("https://translate.google.com/?sl=auto&tl={to}&op=translate&text={}", percent_encoding::utf8_percent_encode(&t, percent_encoding::NON_ALPHANUMERIC)));
    #[cfg(not(feature = "native"))]
    let _ = (ui, to);
}

fn magnify(ui: &AppWindow) {
    let g = ui.global::<Plus>();
    if g.get_mag_on() {
        g.set_mag_on(false);
        g.set_mag_image(Default::default());
        return;
    }
    crate::ctl_wl::in_picture(ui);
    if let Ok(b) = ui.window().take_snapshot() {
        g.set_mag_image(slint::Image::from_rgba8(b));
        g.set_mag_on(true);
    }
}

/// Outside apps of the App Library group of the one in front (or used last)
fn close_alike(ui: &AppWindow) {
    let group: HashMap<String, String> = {
        use slint::Model;
        ui.global::<crate::Wm>().get_library().iter().flat_map(|c| c.apps.iter().map(move |a| (a.id.to_string(), c.name.to_string())).collect::<Vec<_>>()).collect()
    };
    let front = front(ui);
    let list: Vec<(String, bool)> = {
        let Some(st) = shared() else { return };
        let Ok(s) = st.try_borrow() else { return };
        s.recents.iter().map(|r| (r.id.clone(), crate::flow::can_close(&r.id, r.android))).collect()
    };
    let like = if front.is_empty() { list.first().map(|(id, _)| id.clone()).unwrap_or_default() } else { front };
    let Some(g) = group.get(&like) else { return };
    let v: Vec<String> = list.into_iter().filter(|(id, can)| *can && *id != like && group.get(id) == Some(g)).map(|(id, _)| id).collect();
    toast(ui, &format!("{}: {}", crate::i18n::tr("Closed"), v.len()));
    for id in v {
        ui.global::<Shell>().invoke_close_recent(id.into());
    }
}

// ---------- Lines the person wrote: commands and the home's devices ----------

/// "Lamp=http://192.168.1.9/toggle"
fn pair(l: &str) -> Option<(&str, &str)> {
    l.split_once('=').map(|(a, b)| (a.trim(), b.trim()))
}

thread_local! {
    /// kept beside the state: the lists of choices are asked for while it is held
    static OWN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Names for the gestures
pub fn own_actions() -> Vec<String> {
    OWN.with(|o| o.borrow().clone())
}

pub fn run_own(label: &str) -> bool {
    let Some(name) = label.strip_prefix("My: ") else { return false };
    let Some(st) = shared() else { return true };
    let Ok(s) = st.try_borrow() else { return true };
    let find = |k: &str| crate::lists::read(&s.store.data.prefs, k).iter().find_map(|l| pair(l).filter(|(n, _)| *n == name).map(|(_, v)| v.to_string()));
    if let Some(c) = find("cmds").or_else(|| crate::last::controls().into_iter().find(|c| c.0 == name).map(|c| c.1)) {
        run_command(name.to_string(), c);
    } else if let Some(u) = find("home") {
        call_home(name.to_string(), u);
    }
    true
}

/// As this user, twenty seconds at most
fn run_command(name: String, cmd: String) {
    if !live() {
        return;
    }
    crate::bg(move || {
        let o = std::process::Command::new("timeout").args(["20", "sh", "-c", &cmd]).stdin(std::process::Stdio::null()).output();
        let t = o.map(|o| (o.status.success(), String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).to_string())).unwrap_or((false, "sh".into()));
        let _ = slint::invoke_from_event_loop(move || {
            let v: Vec<(String, String)> = t.1.lines().take(40).map(|l| (l.chars().take(200).collect(), String::new())).collect();
            crate::extra::set_found("cmd", v);
            if let Some(ui) = ui_handle() {
                toast(&ui, &format!("{name}: {}", crate::i18n::tr(if t.0 { "Done" } else { "It failed" })));
                crate::ctl_settings::refresh(&ui);
            }
        });
    });
}

fn call_home(name: String, url: String) {
    #[cfg(feature = "native")]
    crate::bg(move || {
        let ok = ureq::get(&url).timeout(Duration::from_secs(8)).call().is_ok();
        controller::toast_any(&format!("{name}: {}", crate::i18n::tr(if ok { "Done" } else { "It did not answer" })));
    });
    #[cfg(not(feature = "native"))]
    let _ = (name, url);
}

// ---------- The lock ----------

fn lock_changed(ui: &AppWindow) {
    let locked = ui.global::<Shell>().get_screen() == ScreenId::Lock;
    if locked {
        // nothing opened before stays readable over the lock
        let g = ui.global::<Plus>();
        crate::may::done(ui, crate::may::Choice::Gone);
        g.set_sheet_on(false);
        g.set_ask_on(false);
        g.set_qr_on(false);
        g.set_look_on(false);
        g.set_mag_on(false);
    }
    // the words of some apps show only unlocked
    if let Some(st) = shared() {
        if let Ok(s) = st.try_borrow() {
            controller::push_notifs(ui, &s);
        }
    }
    if live() && pref("nx_usblock").as_deref() == Some("1") {
        crate::bg(move || {
            crate::system::helper(&["usbguard", if locked { "on" } else { "off" }]);
        });
    }
}

/// The third wrong code: the front camera, once every five minutes
pub fn wrong_code(n: u32) {
    thread_local! { static LAST: Cell<i64> = const { Cell::new(0) }; }
    let now = Local::now().timestamp();
    if n < 3 || pref("nx_trycam").as_deref() != Some("1") || !live() || now - LAST.with(|l| l.get()) < 300 {
        return;
    }
    LAST.with(|l| l.set(now));
    #[cfg(feature = "native")]
    {
        // Face unlock holds the same camera
        crate::face::stop();
        crate::bg(|| {
            std::thread::sleep(Duration::from_millis(700));
            let Some(cam) = crate::camera::list().into_iter().find(|c| c.front) else { return };
            let dir = crate::files::home().join("Pictures/Wrong codes");
            let _ = std::fs::create_dir_all(&dir);
            match crate::camera::Still::grab(&cam, 6) {
                Ok((w, h, px)) => {
                    let _ = crate::camera::save_jpeg(w, h, px, cam.rotation, &dir.join(format!("{}.jpg", Local::now().format("%Y-%m-%d %H.%M.%S"))));
                }
                Err(e) => eprintln!("wrong code picture: {e}"),
            }
        });
    }
}

// ---------- Permissions nobody uses ----------

/// Linux apps not opened for a month that may still use camera or microphone
fn idle_perms(last: &str, today: chrono::NaiveDate, perms: &str) -> Vec<(String, String)> {
    let old = |id: &str| last.split(';').filter_map(|x| x.split_once(' ')).find(|(a, _)| *a == id).and_then(|(_, d)| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()).is_some_and(|d| (today - d).num_days() >= 30);
    perms.split(',').filter_map(|e| e.strip_suffix("=1")).filter_map(|e| e.rsplit_once(':')).filter(|(id, w)| id.starts_with("linux.") && matches!(*w, "cam" | "mic") && old(id)).map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

fn day_chores(p: &Prefs) {
    let today = Local::now().date_naive();
    let mark = today.format("%F").to_string();
    if p.get("plus_day") == Some(&mark) {
        return;
    }
    controller::remember("plus_day", mark);
    let g = |k: &str| p.get(k).map(String::as_str).unwrap_or("");
    if on(p, "nx_oldperm", false) {
        let v = idle_perms(g("app_last"), today, g("perms"));
        if !v.is_empty() {
            for (id, what) in &v {
                crate::perms::set(id, what, false);
            }
            tell("Permissions taken back", &v.iter().map(|(id, w)| format!("{}: {}", name_of(id), crate::i18n::tr(if w == "cam" { "Camera" } else { "Microphone" }))).collect::<Vec<_>>().join("\n"));
        }
    }
}

/// On the charger, once a day: small pictures nobody looked at for long
fn charge_chores(ui: &AppWindow, p: &Prefs) {
    let mark = Local::now().format("%F").to_string();
    if !ui.global::<Sys>().get_charging() || p.get("charge_day") == Some(&mark) {
        return;
    }
    controller::remember("charge_day", mark);
    crate::hand::later(|| {
        let old = Duration::from_secs(45 * 86_400);
        for e in std::fs::read_dir(crate::media::cache_dir()).into_iter().flatten().flatten() {
            let stale = e.metadata().is_ok_and(|m| m.is_file() && m.accessed().or(m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d > old));
            if stale {
                let _ = std::fs::remove_file(e.path());
            }
        }
        crate::see::new_ones();
    });
}

// ---------- The camera and microphone dots ----------

/// Any program at all recording: the sound card says it
fn recording() -> bool {
    std::fs::read_dir("/proc/asound").into_iter().flatten().flatten().filter(|c| c.file_name().to_string_lossy().starts_with("card")).any(|c| {
        std::fs::read_dir(c.path()).into_iter().flatten().flatten().filter(|p| {
            let n = p.file_name().to_string_lossy().to_string();
            n.starts_with("pcm") && n.ends_with('c')
        }).any(|p| std::fs::read_to_string(p.path().join("sub0/status")).is_ok_and(|t| t.contains("RUNNING")))
    })
}

// ---------- Files: More ----------

thread_local! {
    static PICKED: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    /// what the typed text is for
    static ASKED: RefCell<String> = const { RefCell::new(String::new()) };
}

fn sheet(ui: &AppWindow, title: &str, rows: Vec<PRow>) {
    let g = ui.global::<Plus>();
    g.set_sheet_title(crate::i18n::tr(title).into());
    g.set_sheet_rows(ModelRc::new(VecModel::from(rows)));
    g.set_sheet_on(true);
}

fn ask(ui: &AppWindow, what: &str, title: &str, hint: &str, secret: bool) {
    ASKED.with(|a| *a.borrow_mut() = what.to_string());
    let g = ui.global::<Plus>();
    g.set_ask_title(crate::i18n::tr(title).into());
    g.set_ask_hint(crate::i18n::tr(hint).into());
    g.set_ask_secret(secret);
    g.set_ask_on(true);
}

/// A line to write, from another part of the interface
pub fn ask_about(ui: &AppWindow, what: &str, title: &str, hint: &str) {
    ask(ui, what, title, hint, false);
}

pub fn web_groups(ui: &AppWindow, list: Vec<(String, usize)>) {
    let mut v = vec![PRow { key: "wgnew".into(), title: crate::i18n::tr("Keep these tabs together").into(), ..Default::default() }];
    for (i, (n, k)) in list.iter().enumerate() {
        v.push(PRow { key: format!("wg:{i}").into(), title: n.into(), sub: format!("{k}").into(), ..Default::default() });
    }
    if !list.is_empty() {
        v.push(PRow { key: "wgdel".into(), title: crate::i18n::tr("Remove the last kept group").into(), ..Default::default() });
    }
    sheet(ui, "Groups of tabs", v);
}

pub fn show_code(ui: &AppWindow, title: &str, text: &str, under: &str) {
    match crate::qr::picture(text) {
        Some(i) => {
            let g = ui.global::<Plus>();
            g.set_qr_image(i);
            g.set_qr_title(crate::i18n::tr(title).into());
            g.set_qr_text(under.into());
            g.set_qr_on(true);
        }
        None => toast(ui, "Too long for a code"),
    }
}

/// "More" in Files, for what is selected
pub fn file_tools(ui: &AppWindow, list: Vec<PathBuf>) {
    let mut can = crate::filetools::offers(&list, crate::filetools::card().is_some());
    if crate::gdrive::signed_in() && !list.iter().any(|p| p.is_dir()) {
        can.push(("drive", "Google Drive", "A copy into the folder that is open there"));
    }
    let rows = can.into_iter().map(|(k, t, s)| PRow { key: format!("ft:{k}").into(), title: crate::i18n::tr(t).into(), sub: crate::i18n::tr(s).into(), ..Default::default() }).collect();
    PICKED.with(|p| *p.borrow_mut() = list);
    sheet(ui, "What to do with it", rows);
}

pub fn favourites(ui: &AppWindow) {
    let m = crate::filetools::marks();
    let row = |p: &PathBuf, n: u8| PRow {
        key: format!("{}:{}", if p.is_dir() { "dir" } else { "file" }, p.display()).into(),
        title: p.file_name().unwrap_or_default().to_string_lossy().to_string().into(),
        sub: p.parent().and_then(|d| d.file_name()).unwrap_or_default().to_string_lossy().to_string().into(),
        dot: n > 0,
        colour: colour(n),
    };
    let rows: Vec<PRow> = m.best.iter().filter(|p| p.exists()).map(|p| row(p, 0)).chain(m.tags.iter().filter(|(p, _)| p.exists()).map(|(p, n)| row(p, *n))).collect();
    if rows.is_empty() {
        toast(ui, "Hold a file, then More: Favourite or Colour tag");
    } else {
        sheet(ui, "Favourites and tags", rows);
    }
}

pub fn colour(n: u8) -> slint::Color {
    crate::filetools::COLOURS.get((n as usize).wrapping_sub(1)).map(|(_, c)| slint::Color::from_argb_encoded(0xff00_0000 | c)).unwrap_or_default()
}

/// Work on files behind a card in the shade; the interface stays free
pub(crate) fn work(what: &'static str, f: impl FnOnce() -> Result<PathBuf, String> + Send + 'static) {
    controller::work_notif("filetools", "files", what, &crate::i18n::tr("Working…"), None);
    controller::toast_any("Working… The notifications say when it is ready");
    crate::bg(move || {
        let t = match f() {
            Ok(p) => format!("{}: {}", crate::i18n::tr("Ready"), p.file_name().unwrap_or_default().to_string_lossy()),
            Err(e) => crate::i18n::tr(&e),
        };
        controller::work_notif("filetools", "files", what, &t, None);
        controller::toast_any(&t);
        let _ = slint::invoke_from_event_loop(crate::ctl_files::reload);
    });
}

fn file_tool(ui: &AppWindow, k: &str) {
    let list = PICKED.with(|p| p.borrow().clone());
    let Some(first) = list.first().cloned() else { return };
    match k {
        "look" => look(ui, first),
        "best" => {
            let on = crate::filetools::favourite(&first);
            toast(ui, if on { "Added to the favourites" } else { "Taken off the favourites" });
        }
        "tag" => {
            let mut v: Vec<PRow> = crate::filetools::COLOURS.iter().enumerate().map(|(i, (n, _))| PRow { key: format!("tag:{}", i + 1).into(), title: crate::i18n::tr(n).into(), dot: true, colour: colour(i as u8 + 1), ..Default::default() }).collect();
            v.push(PRow { key: "tag:0".into(), title: crate::i18n::tr("No tag").into(), ..Default::default() });
            sheet(ui, "Colour tag", v);
        }
        "phone" => {
            #[cfg(feature = "native")]
            if crate::link::there() {
                // the page is open on the computer: straight to it
                list.into_iter().for_each(crate::link::send);
                toast(ui, "Sent to the computer");
                return;
            }
            link(list)
        }
        "drive" => crate::gdrive::send(list),
        "bare" => work("Without place and date", move || list.iter().map(|p| crate::filetools::no_place(p)).collect::<Result<Vec<_>, _>>().map(|mut v| v.remove(0))),
        "join" => work("Join the pictures", move || crate::filetools::join(&list)),
        "frame" => {
            set_frame(&list);
            toast(ui, "Done. The photo widget and the frame are in NOXEN Tools");
        }
        "trim" => ask(ui, "trim", "From and to, like 0:10 - 0:45", "0:10 - 0:45", false),
        "gif" => ask(ui, "gif", "From and to, like 0:10 - 0:20", "0:10 - 0:20", false),
        "light" => work("Make it lighter", move || list.iter().map(|p| crate::filetools::lighter(p)).collect::<Result<Vec<_>, _>>().map(|mut v| v.remove(0))),
        "even" => work("Even out the loudness", move || list.iter().map(|p| crate::filetools::even(p)).collect::<Result<Vec<_>, _>>().map(|mut v| v.remove(0))),
        "zip" => work("Compress", move || crate::filetools::zip(&list, "")),
        "lock" => ask(ui, "lock", "A password for the zip", "Without it the files can't be opened again", true),
        "open" => unpack(first, String::new()),
        "card" => {
            let Some(card) = crate::filetools::card() else { return };
            work("Move to the SD card", move || list.iter().map(|p| crate::files::transfer(p, &card, true)).collect::<Result<Vec<_>, _>>().map(|mut v| v.remove(0)));
        }
        _ => {}
    }
}

fn unpack(p: PathBuf, pw: String) {
    let asked = !pw.is_empty();
    work("Extract", move || match crate::filetools::unzip(&p, &pw) {
        Err(e) if e == "password" => {
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = ui_handle() {
                    ask(&ui, "open", if asked { "Wrong password, try again" } else { "The password of this file" }, "Password", true);
                }
            });
            Err("It needs its password".into())
        }
        r => r,
    });
}

/// A look at a file without leaving the list
fn look(ui: &AppWindow, p: PathBuf) {
    let g = ui.global::<Plus>();
    let kind = crate::files::kind_of(&p.file_name().unwrap_or_default().to_string_lossy(), false);
    g.set_look_title(p.file_name().unwrap_or_default().to_string_lossy().to_string().into());
    g.set_look_image(Default::default());
    g.set_look_text("".into());
    g.set_look_on(true);
    crate::bg(move || {
        use crate::files::Kind;
        let t = crate::media::cache_dir().join("look.png");
        let _ = std::fs::create_dir_all(crate::media::cache_dir());
        let (img, text) = match kind {
            Kind::Image => (image::open(&p).ok().map(|i| i.thumbnail(1000, 1000).to_rgba8()), String::new()),
            Kind::Pdf => (crate::media::pdf_render(&p, 1, 800, &t).then(|| image::open(&t).ok().map(|i| i.to_rgba8())).flatten(), String::new()),
            Kind::Video => (crate::media::video_thumb(&p, &t, 800).and_then(|_| image::open(&t).ok()).map(|i| i.to_rgba8()), String::new()),
            Kind::Doc => (None, crate::media::office_text(&p).unwrap_or_default().chars().take(4000).collect()),
            Kind::Text => (None, crate::files::preview_text(&p).chars().take(4000).collect()),
            _ => (None, std::fs::metadata(&p).map(|m| crate::files::human_size(m.len())).unwrap_or_default()),
        };
        let _ = std::fs::remove_file(&t);
        let buf = img.map(|i| slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(i.as_raw(), i.width(), i.height()));
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = ui_handle() else { return };
            let g = ui.global::<Plus>();
            if let Some(b) = buf {
                g.set_look_image(slint::Image::from_rgba8(b));
            }
            g.set_look_text(text.into());
        });
    });
}

fn asked(ui: &AppWindow, t: String) {
    let what = ASKED.with(|a| std::mem::take(&mut *a.borrow_mut()));
    let first = PICKED.with(|p| p.borrow().first().cloned());
    match (what.as_str(), first) {
        ("trim" | "gif", Some(p)) => match crate::filetools::span(&t) {
            Some((a, b)) if what == "trim" => work("Cut the video", move || crate::filetools::trim(&p, a, b)),
            Some((a, b)) => work("Make a GIF", move || crate::filetools::gif(&p, a, b)),
            None => {
                toast(ui, "Type it like 0:10 - 0:45");
                ASKED.with(|a| *a.borrow_mut() = what);
                return;
            }
        },
        ("lock", _) if !t.is_empty() => {
            let list = PICKED.with(|p| p.borrow().clone());
            work("Compress with a password", move || crate::filetools::zip(&list, &t));
        }
        ("open", Some(p)) => unpack(p, t),
        ("gdpaste", _) => crate::gdrive::pasted(&t),
        ("gdfind", _) => crate::gdrive::find(&t),
        ("rvowner", _) => {
            crate::rescue::look(Some(&t));
            crate::ctl_settings::refresh(ui);
        }
        ("secondpin", _) => {
            let good = (4..=8).contains(&t.len()) && t.chars().all(|c| c.is_ascii_digit());
            #[cfg(feature = "native")]
            let own = crate::vault::check_pin(&t);
            #[cfg(not(feature = "native"))]
            let own = false;
            // the keypad opens at the last digit of the owner's PIN: a longer
            // one could never be typed to its end
            let long = ui.global::<Sys>().get_lock_len();
            if !good || own || (long >= 4 && t.len() as i32 > long) {
                toast(ui, if own { "That is your own PIN" } else { "4 to 8 digits, not longer than your own PIN" });
            } else {
                crate::controller::remember("lock_second", crate::ctl_settings::lock_hash(&t));
                toast(ui, "The second PIN is set");
            }
            crate::ctl_settings::refresh(ui);
        }
        ("webnote", _) => crate::ctl_browser::write_note(ui, &t),
        ("webgroup", _) => crate::ctl_browser::keep_group(ui, &t),
        ("seal", _) => {
            if t.chars().count() < 8 {
                toast(ui, "Eight characters or more");
                ASKED.with(|a| *a.borrow_mut() = what);
                return;
            }
            work("Encrypted backup", move || crate::care::seal(&t));
        }
        ("unseal", _) => {
            controller::toast_any("Checking the backup…");
            crate::bg(move || match crate::care::unseal(&t) {
                Ok(_) => {
                    controller::toast_any("Restored: the interface restarts");
                    let _ = slint::invoke_from_event_loop(|| slint::Timer::single_shot(Duration::from_millis(900), || crate::care::restart_interface()));
                }
                Err(e) => controller::toast_any(&format!("{}: {}", crate::i18n::tr("Nothing changed"), crate::i18n::tr(&e))),
            });
        }
        ("qnote", _) if !t.trim().is_empty() => {
            let saved = shared().and_then(|st| st.try_borrow_mut().ok().map(|mut s| {
                let title: String = t.trim().lines().next().unwrap_or("").chars().take(40).collect();
                s.store.upsert_note(-1, &title, t.trim(), chrono::Local::now().timestamp());
                s.store.save();
            })).is_some();
            if saved {
                controller::notes_resort(ui);
            }
            toast(ui, if saved { "Kept in Notes" } else { "Try again in a moment" });
        }
        ("desks", _) => {
            controller::remember("desk_names", t.chars().take(100).collect());
            slint::Timer::single_shot(Duration::ZERO, || {
                if let Some(ui) = ui_handle() {
                    crate::ctl_settings::refresh(&ui);
                }
            });
        }
        _ => {}
    }
    ui.global::<Plus>().set_ask_on(false);
}

/// The name of a desktop: "Work, Study"
pub fn desk_name(n: i32) -> Option<String> {
    pref("desk_names")?.split([',', '،']).nth(n as usize).map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

// ---------- The link with a phone or a computer ----------

fn link(only: Vec<PathBuf>) {
    #[cfg(feature = "native")]
    crate::bg(move || {
        let one = !only.is_empty();
        match crate::link::start(only) {
            Ok(url) => {
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = ui_handle() {
                        show_code(&ui, if one { "Scan it with the phone" } else { "Scan it, or type the address" }, &url, &url);
                        crate::ctl_settings::refresh(&ui);
                    }
                });
            }
            Err(e) => controller::toast_any(&e),
        }
    });
    #[cfg(not(feature = "native"))]
    drop(only);
}

fn there() -> bool {
    #[cfg(feature = "native")]
    return crate::link::there();
    #[cfg(not(feature = "native"))]
    false
}

fn linked() -> bool {
    #[cfg(feature = "native")]
    return crate::link::running();
    #[cfg(not(feature = "native"))]
    false
}

// ---------- Pages of Settings ----------

/// Rows of NOXEN Tools that open these pages
pub fn tool_rows(st: &State, i: &Icons<'_>) -> Vec<SRow> {
    vec![
        h("More"),
        nav("nav:perapp", "Each app on its own", "Brightness, speed, memory, internet and alerts for each", i.get_dashboard_f()),
        nav("nav:link", "Phone and computer", if linked() { "On" } else { "Files, clipboard, music and the screen over the Wi-Fi" }, i.get_wifi_f()),
        nav("nav:downs", "Downloads that go on", "After a lost network, or only at night", i.get_download()),
        nav("nav:own", "My commands and devices", "Commands, and lamps and plugs that answer to a link", i.get_code_f()),
        nav("nav:frame", "Photo frame and photo widget", "While charging, and on the home", i.get_picture_f()),
        nav("nav:memweek", "Memory of apps", "This week, limits and warnings", i.get_chip_f()),
        nav("nav:muted", "Muted conversations", "", i.get_bell_f()),
        nav("nav:sethist", "Settings changed lately", "Take one of them back", i.get_restart()),
        nav("nav:recorder", "Voice recorder", "With marks, and recordings that belong to a note", i.get_bell_f()),
        row_act("pl:film:quiet", "Record the screen", "Eight pictures a second. Tap the red time at the top to stop", i.get_picture_f()),
        row_act("pl:film:sound", "Record the screen and your voice", "", i.get_picture_f()),
        nav("nav:ls_later", "Read later", &crate::lists::summary(&st.store.data.prefs, "later"), i.get_star_f()),
        nav("nav:smooth", "Smoothness", "Late frames with their reason, and a test for each version", i.get_dashboard_f()),
        nav("nav:startup", "The start of the tablet", "What began when, and the longest waits", i.get_dashboard_f()),
        nav("nav:newtablet", "Move to a new tablet", "", i.get_restart()),
        nav("nav:testing", "Test the tablet", "Screen, touch, sound, microphone and buttons", i.get_check()),
        sw("p:nx_folderfirst", "A tap on a folder opens its first app", "Hold the folder to open it", pb(st, "nx_folderfirst", false)),
        sw("p:nx_dots", "A dot while the microphone is used", "By any program, at the top of the screen", pb(st, "nx_dots", true)),
        sw("p:nx_lowblack", "Black wallpaper at 15%", "Until it charges again. This screen lights all of itself, so it saves next to nothing", pb(st, "nx_lowblack", false)),
        val("opt:nx_until", "Make the battery last until", &opt(st, "nx_until")),
        sw("p:nx_videodim", "Dim long videos a little", "After five minutes", pb(st, "nx_videodim", false)),
        sw("p:nx_outvol", "Each headset with its own volume", "And the speaker with its own", pb(st, "nx_outvol", true)),
        sw("p:nx_words", "Words above the keyboard", "Learned on the tablet only, never from passwords", pb(st, "nx_words", true)),
        row_act("pl:forget", "Forget the learned words", &format!("{}", crate::predict::count()), i.get_trash()),
        h("With the copied text"),
        row_act("pl:speak", "Read it aloud", "Again to stop", i.get_bell_f()),
        row_act("pl:translate", "Translate it", "Opens Google Translate with the text in it", i.get_globe()),
    ]
}

pub fn page(ui: &AppWindow, st: &State, key: &str) -> Option<(String, Vec<SRow>)> {
    if let Some(p) = crate::gdrive::page(ui, st, key) {
        return Some(p);
    }
    if let Some(p) = crate::rescue::page(ui, st, key).or_else(|| crate::last::page(ui, st, key)).or_else(|| crate::hand::page(ui, st, key)).or_else(|| crate::record::page(ui, st, key)) {
        return Some(p);
    }
    if key == "rescueout" {
        return Some((crate::i18n::tr("What it said"), crate::rescue::said()));
    }
    if key == "blackbox" {
        let mut v = vec![note("The last minute before the tablet stopped by itself. Kept in memory that survives a restart, so nothing is written to the storage while you use it")];
        match crate::blackbox::report() {
            Some((when, lines)) => {
                let (why, what) = crate::blackbox::explain(&lines);
                v.push(h(&when));
                v.push(val("", why, &crate::blackbox::last_app(&lines).map(|a| name_of(&a)).unwrap_or_default()));
                v.push(note(what));
                v.push(h("The numbers"));
                v.extend(lines.iter().map(|l| note(l)));
            }
            None => v.push(note("It has never stopped by itself")),
        }
        return Some((crate::i18n::tr("Black box"), v));
    }
    let i = ui.global::<Icons>();
    let p = &st.store.data.prefs;
    let mut v = Vec::new();
    let title = match key {
        "link" => {
            v.push(note("A page on the tablet for another device on the same Wi-Fi. The first time its browser warns about the certificate: it is the tablet's own. Choose Advanced, then Continue"));
            if linked() {
                v.push(row_act("pl:link", "Show a new code", "The old one stops working", i.get_restart()));
                v.push(row_act("pl:unlink", "Close the link", "", i.get_close()));
            } else {
                v.push(row_act("pl:link", "Open the link", "It closes by itself after half an hour unused", i.get_wifi_f()));
            }
            v.push(sw("p:nx_linkctl", "See and touch the screen from there", "Only unlocked, and never the locked apps", pb(st, "nx_linkctl", false)));
            v.push(sw("p:nx_pcsync", "Keep a folder the same on a computer", "'Computer' in Files. Get its program from the page of the link, once. The older version of a file goes to Recently deleted", pb(st, "nx_pcsync", false)));
            v.push(h("Over the cable"));
            v.push(row_act("pl:pad", "Trackpad and keyboard of the computer", "It needs no program there. The cable's network stops for a moment", i.get_text()));
            v.push(h("This Wi-Fi"));
            v.push(row_act("pl:wificode", "Share the Wi-Fi with a code", "The camera of a phone joins it. The code holds the password", i.get_wifi_f()));
            v.push(row_act("pl:near", "Devices on this network", "Their addresses. Some sleep and do not answer", i.get_search()));
            found(&mut v, "near", "On this network");
            v.push(sw("p:nx_strongwifi", "Move to a stronger known network", "When the one in use is weak and another is much stronger", pb(st, "nx_strongwifi", false)));
            "Phone and computer"
        }
        "motion" => {
            v.push(crate::ctl_settings::val("opt:nx_openanim", "How an app opens", &crate::ctl_settings::opt(st, "nx_openanim")));
            v.push(crate::ctl_settings::val("opt:nx_pace", "Animation speed", &crate::ctl_settings::opt(st, "nx_pace")));
            v.push(sw("p:nx_motion", "Calm motion", "Shorter, quieter animations everywhere", pb(st, "nx_motion", false)));
            v.push(row_act("pl:trymotion", "Try it", "Opens the Calculator and closes it again", i.get_play_f()));
            let slow = crate::budget::words();
            if !slow.is_empty() {
                v.push(note(&slow));
            }
            "Motion lab"
        }
        "downs" => {
            v.push(row_act("lsadd:links", "Add a link", "", i.get_edit_f()));
            v.push(sw("p:nx_nightdl", "Only at night", "From 1:00 to 6:00, with the screen on or the tablet awake", pb(st, "nx_nightdl", false)));
            let l = crate::lists::read(p, "links");
            if !l.is_empty() {
                v.push(row_act("pl:getnow", "Download them now", "", i.get_download()));
                v.push(h("Waiting"));
                v.extend(l.iter().enumerate().map(|(n, u)| row_act(&format!("lsdel:links:{n}"), &link_name(u), "Tap to remove it", i.get_download())));
            }
            v.push(note("They go to Downloads. A lost network or a restart does not start them over"));
            "Downloads that go on"
        }
        "own" => {
            for (k, head, sub) in [("cmds", "Commands", "Run as your user, twenty seconds at most"), ("home", "Devices of the home", "A lamp or a plug that answers to a link on your network")] {
                v.push(h(head));
                v.push(row_act(&format!("lsadd:{k}"), "Add", sub, i.get_edit_f()));
                let l = crate::lists::read(p, k);
                v.extend(l.iter().filter_map(|l| pair(l)).map(|(n, c)| row_act(&format!("pl:own:My: {n}"), n, c, i.get_bolt_f())));
                if !l.is_empty() {
                    v.push(nav(&format!("nav:ls_{k}"), "Remove one", "", i.get_trash()));
                }
            }
            v.push(note("They are also choices for the gestures, as My: name"));
            found(&mut v, "cmd", "What it answered");
            "My commands and devices"
        }
        "frame" => {
            v.push(sw("p:nx_frame", "Photo frame while charging", "Instead of turning the screen off, over the lock screen", pb(st, "nx_frame", false)));
            v.push(row_act("pl:frame", "Show it now", "", i.get_picture_f()));
            let n = p.get("frame_pics").map(|t| t.lines().count()).unwrap_or(0);
            v.push(val("", "Pictures", &if n == 0 { crate::i18n::tr("The newest of Pictures") } else { n.to_string() }));
            if n > 0 {
                v.push(row_act("pl:frameall", "Use the newest instead", "", i.get_restart()));
            }
            v.push(note("Choose others in Files: hold a picture, then More. The Photo widget is in the home's widget editor"));
            "Photo frame and photo widget"
        }
        "memweek" => {
            v.push(sw("p:nx_lowram", "Warn before the memory is full", "", pb(st, "nx_lowram", true)));
            v.push(sw("p:nx_ramreport", "A report every Friday", "The apps that take the most", pb(st, "nx_ramreport", false)));
            v.push(h("On average, this week"));
            let m = WEEK.with(|w| w.borrow().clone()).unwrap_or_else(|| read_week(p));
            let l = week_list(&m);
            if l.is_empty() {
                v.push(note("Nothing measured yet"));
            }
            v.extend(l.iter().take(20).map(|(id, mb)| val("", &name_of(id), &format!("{mb} MB"))));
            v.push(note("A limit for each app is in NOXEN Tools, Each app on its own"));
            "Memory of apps"
        }
        "muted" => {
            let l = chats(p);
            v.push(note(if l.is_empty() { "Hold a notification, then Mute: that conversation arrives without a sound" } else { "Tap one to hear it again" }));
            v.extend(l.iter().enumerate().map(|(n, (a, t))| row_act(&format!("pl:unmute:{n}"), t, &name_of(a), i.get_bell_f())));
            "Muted conversations"
        }
        "sethist" => {
            let l = history(p);
            v.push(note(if l.is_empty() { "What you change in Settings shows here within a minute" } else { "Tap one to put it back as it was before" }));
            let word = |t: &str| match t { "1" => crate::i18n::tr("On"), "0" => crate::i18n::tr("Off"), "-" => crate::i18n::tr("As it came"), t => crate::i18n::tr(t) };
            v.extend(l.iter().enumerate().map(|(n, [t, k, a, b])| row_act(&format!("pl:back:{n}"), &crate::ctl_settings::title_of(ui, st, k), &format!("{t}: {} → {}", word(a), word(b)), i.get_restart())));
            "Settings changed lately"
        }
        "testing" => {
            v.push(row_act("pl:colours", "The screen", "Five full colours: look for dots and stains. Tap for the next", i.get_palette_f()));
            v.push(row_act("pl:sound", "The speaker", "A short sound", i.get_bell_f()));
            v.push(row_act("pl:buzz", "The vibration", "", i.get_bell_f()));
            v.push(row_act("pl:mic", "The microphone", "Records three seconds and plays them", i.get_mic_f()));
            v.push(h("Buttons"));
            v.push(val("", "Last one pressed", &LAST_KEY.with(|k| k.borrow().clone())));
            v.push(note("Press a volume button or Home, then come back here"));
            "Test the tablet"
        }
        "whatsnew" => {
            v = vec![
                SRow { kind: 11, ..Default::default() },
                h("The new look"),
                nav("nav:themes", "Twelve whole themes", "Colours, icons, fonts, widgets and the Dock in one tap, or make your own", i.get_palette_f()),
                nav("nav:style", "Flow, Dune and Tide", "Wallpapers drawn for NOXEN. Flow follows day and night", i.get_palette_f()),
                nav("nav:looks", "Lock screens", "Keep three looks and change between them", i.get_lock_f()),
                note("Glass icons, large weather and map widgets, a new Control Center, and in desktop mode a strip of windows on the left"),
                h("Apps"),
                note("The Store is new, with every F-Droid app that has a build for this tablet"),
                note("Android apps run straight on ART, with no Android system behind them. An app that needs Google services may not open"),
                note("Photos: your pictures by day and month, albums and favourites. Swipe between them, tap twice to come closer"),
                h("Typing"),
                nav("nav:tools", "Small floating keyboard", "In a corner, the app keeps its height", i.get_text()),
                h("With other devices"),
                nav("nav:link", "Phone and computer", "Files, clipboard, music and the screen over the Wi-Fi", i.get_wifi_f()),
                nav("nav:downs", "Downloads that go on", "After a lost network, or only at night", i.get_picture_f()),
            ];
            "What's new"
        }
        "looks" => {
            v = looks_rows(st, &i);
            "Lock screens"
        }
        "winsets" => {
            v = windows_rows(st, &i);
            "Sets of windows"
        }
        "perapp" => {
            v.extend(controller::app_names().into_iter().map(|(id, n)| nav(&format!("nav:pa_{id}"), &n, "", controller::icon_path(&id).into())));
            "Each app on its own"
        }
        k if k.starts_with("pa_") => return Some((name_of(&k[3..]), app_rows(st, &k[3..], &i))),
        _ => return None,
    };
    Some((title.to_string(), v))
}

/// What one app gets and may do; the switches keep themselves (p: and opt:)
fn app_rows(st: &State, id: &str, i: &Icons<'_>) -> Vec<SRow> {
    let p = |k: &str, def: bool| pb(st, &format!("{k}_{id}"), def);
    let k = |k: &str| format!("p:{k}_{id}");
    let outside = id.contains('.');
    let linux = id.starts_with("linux.");
    let mut v = vec![
        h("While it is open"),
        val(&format!("opt:ab_{id}"), "Brightness", &opt(st, &format!("ab_{id}"))),
        sw(&k("at"), "Turbo", "Full speed while it is in front, then as before", p("at", false)),
        sw(&k("ag"), "No gestures by mistake", "The edges, three fingers and double taps wait", p("ag", false)),
        sw(&k("af"), "Free memory first", "Other apps are closed when it opens", p("af", false)),
        sw(&k("still"), "No alerts while it is open", "For games and films: other apps' notifications wait without a sound or a banner", p("still", false)),
        sw(&k("nopic"), "No pictures of it", "Screenshots and the linked computer leave it out", p("nopic", false)),
        h("Its notifications"),
        sw(&k("dig"), "Three times a day", "They wait silently; at 12:00, 17:00 and 21:00 a notice says how many", p("dig", false)),
        sw(&k("hide"), "Hide the words while locked", "The lock screen says only that something came", p("hide", false)),
    ];
    if outside {
        v.push(row_act(&format!("pl:places:{id}"), "Places for a game controller", "Which part of the screen each button touches", i.get_dashboard_f()));
    }
    if outside || id == "browser" {
        v.push(h("Limits"));
        v.push(val(&format!("opt:rl_{id}"), "Memory in the background", &opt(st, &format!("rl_{id}"))));
    }
    if outside {
        v.push(sw(&k("cpu"), "At most half of the processor", "Four of the eight cores: slower itself, cooler, and nothing else waits for it. Counts from its next start", p("cpu", false)));
        v.push(sw(&k("half"), "Draw it with a quarter of the points", "For heavy games: softer, and much less work. Counts from its next start", p("half", false)));
    }
    if linux {
        for (what, name) in [("cam", "Camera"), ("mic", "Microphone")] {
            if is_once(id, what) {
                v.push(val("", name, "Allowed until you leave the app"));
            } else if !crate::perms::allowed(id, what) {
                v.push(row_act(&format!("pl:once:{what}:{id}"), &format!("{}: {}", crate::i18n::tr(name), crate::i18n::tr("only this time")), "Open it afterwards. Taken back when you leave it", i.get_lock_f()));
            }
        }
    }
    v
}

fn found(v: &mut Vec<SRow>, kind: &str, title: &str) {
    if let Some((_, l)) = crate::extra::found().filter(|(k, _)| k == kind) {
        v.push(h(title));
        if l.is_empty() {
            v.push(note("Nothing found"));
        }
        v.extend(l.iter().map(|(a, b)| val("", a, b)));
    }
}

thread_local! {
    static LAST_KEY: RefCell<String> = RefCell::new("—".into());
}

/// Every hardware button passes here
pub fn key_seen(name: &str) {
    LAST_KEY.with(|k| *k.borrow_mut() = format!("{name}, {}", Local::now().format("%H:%M:%S")));
}

/// Rows of the pages of Settings that were there already
pub fn windows_rows(st: &State, i: &Icons<'_>) -> Vec<SRow> {
    let p = &st.store.data.prefs;
    let mut v = vec![h("Sets of windows")];
    for n in 1..=3 {
        let kept = p.get(&format!("wset_{n}")).map(|t| t.split(';').filter_map(|x| x.split('=').next()).map(name_of).collect::<Vec<_>>().join(", "));
        if let Some(l) = &kept {
            v.push(row_act(&format!("pl:wopen:{n}"), &format!("{} {n}", crate::i18n::tr("Open set")), l, i.get_dashboard_f()));
        }
        v.push(row_act(&format!("pl:wkeep:{n}"), &format!("{} {n}", crate::i18n::tr("Keep the windows open now as set")), if kept.is_some() { "In place of the one there" } else { "" }, i.get_check()));
    }
    v.push(row_act("pl:desks", "Names of the desktops", p.get("desk_names").map(String::as_str).unwrap_or("Work, Study"), i.get_edit_f()));
    v
}

/// What makes a lock screen's look, beside its wallpaper
const LOOK_KEYS: [&str; 4] = ["nx_clockfont", "nx_clockweight", "nx_clocktint", "nx_lockstyle"];

/// "wallpaper;font;weight;colour;style", empty where nothing was chosen
fn look_text(wp: i32, p: &Prefs) -> String {
    std::iter::once(wp.to_string()).chain(LOOK_KEYS.iter().map(|k| p.get(*k).cloned().unwrap_or_default())).collect::<Vec<_>>().join(";")
}

fn look_read(t: &str) -> Option<(i32, Vec<String>)> {
    let v: Vec<String> = t.split(';').map(String::from).collect();
    if v.len() != LOOK_KEYS.len() + 1 {
        return None;
    }
    Some((v[0].parse().ok()?, v[1..].to_vec()))
}

fn looks_rows(st: &State, i: &Icons<'_>) -> Vec<SRow> {
    let p = &st.store.data.prefs;
    let now = look_text(st.store.data.style.wallpaper, p);
    let mut v = Vec::new();
    for n in 1..=3 {
        v.push(h(&format!("{} {n}", crate::i18n::tr("Look"))));
        let kept = p.get(&format!("look_{n}"));
        if kept.is_some() {
            v.push(row_act(&format!("pl:lookuse:{n}"), "Use it", if kept == Some(&now) { "In use now" } else { "" }, i.get_lock_f()));
        }
        v.push(row_act(&format!("pl:lookkeep:{n}"), "Keep the look of now here", if kept.is_some() { "In place of the one there" } else { "" }, i.get_check()));
    }
    v.push(note("A look is the wallpaper and the clock: its font, weight, colour and style"));
    v
}

fn look_use(ui: &AppWindow, n: &str) {
    let Some((wp, v)) = pref(&format!("look_{n}")).and_then(|t| look_read(&t)) else { return };
    if let Some(st) = shared() {
        let Ok(mut s) = st.try_borrow_mut() else { return };
        for (k, x) in LOOK_KEYS.iter().zip(&v) {
            if x.is_empty() {
                s.store.data.prefs.remove(*k);
            } else {
                s.store.data.prefs.insert(k.to_string(), x.clone());
            }
        }
        s.store.save();
    }
    for (k, x) in LOOK_KEYS.iter().zip(&v) {
        crate::wm::pref_changed(ui, k, x == "1");
    }
    ui.global::<crate::Style>().invoke_set_wallpaper(wp);
}

pub fn security_rows(st: &State) -> Vec<SRow> {
    vec![
        h("While locked"),
        sw("p:nx_usblock", "New USB devices wait", "A keyboard or a disk plugged in while locked works after you unlock", pb(st, "nx_usblock", false)),
        sw("p:nx_trycam", "A picture after three wrong codes", "Front camera, kept in Pictures, Wrong codes", pb(st, "nx_trycam", false)),
        h("Apps not used"),
        sw("p:nx_oldperm", "Take back camera and microphone", "From Linux apps not opened for a month", pb(st, "nx_oldperm", false)),
    ]
}

pub fn backup_rows(i: &Icons<'_>) -> Vec<SRow> {
    let mut v = vec![h("With a password"), row_act("pl:seal", "Encrypted backup", "Safe to keep on a computer or a cloud. Without the password nobody opens it, you neither", i.get_lock_f())];
    if let Some(p) = crate::care::sealed() {
        v.push(danger("pl:unseal", "Restore the newest encrypted one", &p.file_name().unwrap_or_default().to_string_lossy()));
    }
    v
}

/// A row "pl:..." was tapped. The state is free
pub fn act(ui: &AppWindow, key: &str) {
    let (k, arg) = key.split_once(':').unwrap_or((key, ""));
    if crate::gdrive::act(ui, k, arg) || crate::rescue::act(ui, k, arg) || crate::hand::act(ui, k) || crate::record::act(ui, k, arg) {
        return;
    }
    match k {
        "gdpaste" => ask(ui, "gdpaste", "The address the browser ended on", "http://127.0.0.1:…", false),
        "gdfind" => ask(ui, "gdfind", "Search in Drive", "Name of the file", false),
        "link" => link(Vec::new()),
        "unlink" => {
            #[cfg(feature = "native")]
            crate::link::stop();
        }
        "trymotion" => {
            let g = ui.global::<Shell>();
            let s = ui.window().size().to_logical(ui.window().scale_factor());
            g.invoke_open_app("calculator".into(), s.width / 2.0 - 32.0, s.height * 0.7, 64.0);
            slint::Timer::single_shot(std::time::Duration::from_millis(1500), || {
                if let Some(ui) = ui_handle() {
                    if ui.global::<Shell>().get_app_id() == "calculator" {
                        ui.global::<Shell>().invoke_close_app();
                    }
                }
            });
        }
        "themecode" => {
            let code = shared().and_then(|st| st.try_borrow().ok().map(|s| crate::themes::code(&s)));
            match code {
                Some(c) => show_code(ui, "My theme", &c, &crate::i18n::tr("Point the camera of another NOXEN tablet at it")),
                None => toast(ui, "Try again in a moment"),
            }
        }
        "wificode" => crate::bg(|| match wifi_code() {
            Ok((code, name)) => {
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = ui_handle() {
                        show_code(&ui, "Scan it to join the Wi-Fi", &code, &name);
                    }
                });
            }
            Err(e) => controller::toast_any(&e),
        }),
        "near" => crate::ctl_settings::busy_then("pl:near", || {
            let v = neighbours();
            let n = v.len();
            let _ = slint::invoke_from_event_loop(move || crate::extra::set_found("near", v));
            Some(format!("{n} {}", crate::i18n::tr("found")))
        }),
        "getnow" => {
            let p = shared().and_then(|st| st.try_borrow().ok().map(|s| s.store.data.prefs.clone())).unwrap_or_default();
            downloads_tick(&p, true);
        }
        "own" => {
            run_own(arg);
        }
        "once" => {
            if let Some((what, app)) = arg.split_once(':') {
                once(app, what);
            }
        }
        "guest" => {
            let list = shared().and_then(|st| st.try_borrow().ok().map(|s| crate::guard::guest_apps(&s.store.data.prefs))).unwrap_or_default();
            let mut v: Vec<&str> = list.split(',').filter(|x| !x.is_empty()).collect();
            match v.iter().position(|x| *x == arg) {
                Some(i) => { v.remove(i); }
                None => v.push(arg),
            }
            crate::controller::remember("guest_apps", v.join(","));
            crate::ctl_settings::refresh(ui);
        }
        "film" => {
            crate::film::start(ui, arg == "sound");
            crate::controller::on_key(crate::keys::Key::Home);
        }
        "exam" => {
            let min = pref("nx_exammin").and_then(|t| t.split(' ').next().and_then(|n| n.parse().ok())).unwrap_or(60);
            crate::guard::exam_start(ui, arg, min);
        }
        "examend" => {
            crate::guard::exam_end(ui);
            crate::ctl_settings::refresh(ui);
        }
        "secondpin" => ask(ui, "secondpin", "A second PIN", "4 to 8 digits, not your own PIN", true),
        "nosecondpin" => {
            if let Some(st) = shared() {
                if let Ok(mut s) = st.try_borrow_mut() {
                    s.store.data.prefs.remove("lock_second");
                    s.store.save();
                }
            }
            crate::ctl_settings::refresh(ui);
        }
        "places" => crate::gamepad::edit(ui, arg),
        "pad" => crate::pad::open_pad(ui),
        "fullonce" => crate::charge::full_once(),
        "frame" => frame(ui, true),
        "frameall" => controller::remember("frame_pics", String::new()),
        "forget" => crate::predict::forget(),
        "speak" => speak(),
        "translate" => translate(ui),
        "unmute" => {
            if let (Some(st), Ok(n)) = (shared(), arg.parse::<usize>()) {
                if let Ok(mut s) = st.try_borrow_mut() {
                    let mut v = chats(&s.store.data.prefs);
                    if n < v.len() {
                        v.remove(n);
                        put_chats(&mut s, &v);
                    }
                }
            }
        }
        "back" => take_back(ui, arg.parse().unwrap_or(usize::MAX)),
        "colours" => ui.global::<Plus>().set_test_on(true),
        "sound" => controller::play_system(crate::feedback::Sound::Notification, ui.global::<Sys>().get_volume().max(0.4)),
        "buzz" => crate::feedback::vibrate(400),
        "mic" => {
            if live() {
                crate::ctl_settings::busy_then("pl:mic", || {
                    let f = std::env::temp_dir().join(format!("noxen-mic-{}.wav", std::process::id()));
                    let run = |c: &str, a: &[&str]| std::process::Command::new(c).args(a).arg(&f).output().is_ok_and(|o| o.status.success());
                    let ok = run("arecord", &["-q", "-d", "3", "-f", "S16_LE", "-r", "48000"]) && run("aplay", &["-q"]);
                    let _ = std::fs::remove_file(&f);
                    Some(if ok { "Did you hear yourself?" } else { "The microphone did not answer" }.to_string())
                });
            }
        }
        "wopen" => {
            if let Some(t) = pref(&format!("wset_{arg}")) {
                crate::wm::open_set(ui, &t);
            }
        }
        "wkeep" => {
            let t = crate::wm::keep_set(ui);
            if t.is_empty() {
                toast(ui, "Open some windows in desktop mode first");
            } else {
                controller::remember(&format!("wset_{arg}"), t);
                toast(ui, "Kept");
            }
        }
        "lookuse" => look_use(ui, arg),
        "lookkeep" => {
            let t = shared().and_then(|st| st.try_borrow().ok().map(|s| look_text(s.store.data.style.wallpaper, &s.store.data.prefs)));
            if let Some(t) = t {
                controller::remember(&format!("look_{arg}"), t);
                toast(ui, "Kept");
            }
        }
        "desks" => ask(ui, "desks", "Names, with a comma between them", "Work, Study", false),
        "seal" => ask(ui, "seal", "A password for the backup", "Eight characters or more. Don't forget it", true),
        "unseal" => ask(ui, "unseal", "The password of the backup", "Your data now is backed up first", true),
        _ => {}
    }
    crate::ctl_settings::refresh(ui);
}

/// The actions for gestures, tiles and search
pub fn nx_act(ui: &AppWindow, id: &str) -> bool {
    match id {
        "speak" => speak(),
        "translate" => translate(ui),
        "magnify" => magnify(ui),
        "frame" => frame(ui, true),
        "alike" => close_alike(ui),
        "link" => link(Vec::new()),
        "jot" => crate::ctl_settings::write_line("tasks"),
        _ => return false,
    }
    true
}

// ---------- Hooks ----------

pub fn apply(ui: &AppWindow, p: &Prefs) {
    #[cfg(feature = "native")]
    {
        crate::link::set_control(on(p, "nx_linkctl", false));
        // not in the demo and the pictures
        if live_now() {
            crate::pcsync::set(on(p, "nx_pcsync", false));
        }
    }
    #[cfg(any(feature = "device", feature = "screens"))]
    crate::reader::set(on(p, "nx_reader", false));
    OWN.with(|o| *o.borrow_mut() = ["cmds", "home"].iter().flat_map(|k| crate::lists::read(p, k)).filter_map(|l| pair(&l).map(|(n, _)| format!("My: {n}"))).chain(crate::last::controls().into_iter().map(|(n, _)| format!("My: {n}"))).collect());
    crate::last::apply(p);
    let g = ui.global::<Plus>();
    g.set_dock_hide(on(p, "nx_dockhide", false));
    g.set_folder_first(on(p, "nx_folderfirst", false));
    g.set_dots(on(p, "nx_dots", true));
    g.set_phrases(model(crate::lists::read(p, "replies").into_iter().map(Into::into).collect()));
    ui.global::<crate::Kbd>().set_offer(on(p, "nx_words", true));
    crate::hand::apply(on(p, "nx_ahead", true));
}

/// "Simple mode" in Accessibility went on or off
pub fn simple(ui: &AppWindow, on: bool) {
    let Some(st) = shared() else { return };
    {
        let Ok(mut s) = st.try_borrow_mut() else { return };
        simple_put(&mut s.store.data.prefs, on);
        s.store.save();
    }
    if let Ok(s) = st.try_borrow() {
        for (k, _) in SIMPLE {
            let v = s.store.data.prefs.get(k).cloned().unwrap_or_default();
            crate::ctl_settings::reapply(ui, &s, k, &v);
        }
    }
    crate::wm::pref_changed(ui, "simple", on);
}

pub fn tick(ui: &AppWindow) {
    let p = {
        let Some(st) = shared() else { return };
        let Ok(s) = st.try_borrow() else { return };
        if !s.live {
            return;
        }
        s.store.data.prefs.clone()
    };
    memory_tick(ui, &p);
    weekly_report(&p);
    until_tick(ui, &p);
    video_tick(ui, &p);
    last_percents(ui);
    sound_tick(ui, &p);
    wifi_tick(&p);
    downloads_tick(&p, false);
    crate::gdrive::tick(ui, on(&p, "nx_drivefind", false));
    digest_tick();
    history_tick();
    day_chores(&p);
    charge_chores(ui, &p);
    home_tick(ui);
    let sys = ui.global::<Sys>();
    crate::style::low_black(on(&p, "nx_lowblack", false) && !sys.get_charging() && sys.get_battery() <= 15);
    crate::style::day_tick(ui);
    ui.global::<Plus>().set_pc_there(there());
    crate::predict::save();
    crate::hand::tick(ui);
    crate::guard::exam_tick(ui);
    crate::charge::apply(on(&p, "nx_stop80", false), on(&p, "nx_nightcharge", false));
    #[cfg(feature = "native")]
    crate::gamepad::look();
    // at rest: nothing open, nobody unlocking
    let sh = ui.global::<crate::Shell>();
    let rest = !sh.get_app_open() && sh.get_screen() == crate::ScreenId::Home && !sh.get_screen_off();
    if rest {
        crate::warm::rehearse(Local::now().hour());
    }
    #[cfg(feature = "native")]
    {
        let power = sys.get_charging() || (sys.get_battery() > 25 && ui.global::<crate::Perf>().get_mode() != 2);
        crate::ctl_wl::zero::tick(rest && power && on(&p, "nx_zero", true), Local::now().hour());
    }
}

pub fn wire(ui: &AppWindow, s: &State) {
    apply(ui, &s.store.data.prefs);
    crate::gdrive::card(ui);
    crate::updates::wire(ui);
    crate::pad::wire(ui);
    crate::floats::wire(ui);
    crate::record::wire(ui);
    #[cfg(feature = "native")]
    crate::warm::graphics();
    crate::film::wire(ui);
    crate::gamepad::wire(ui);
    // left allowed by a power cut
    let left: Vec<(String, String)> = s.store.data.prefs.get("perm_once").map(|t| t.split(',').filter_map(|x| x.rsplit_once(':')).map(|(a, b)| (a.to_string(), b.to_string())).collect()).unwrap_or_default();
    if !left.is_empty() {
        slint::Timer::single_shot(Duration::from_millis(200), move || {
            for (a, w) in &left {
                crate::perms::set(a, w, false);
            }
            keep_once();
        });
    }
    LIVE.with(|l| l.set(s.live));
    if s.live {
        crate::predict::load();
    }
    let with = |f: fn(&AppWindow)| move || {
        // after the caller: it may hold the state
        slint::Timer::single_shot(Duration::ZERO, move || {
            if let Some(ui) = ui_handle() {
                f(&ui);
            }
        });
    };
    let g = ui.global::<Plus>();
    g.on_front_changed(with(front_changed));
    g.on_lock_changed(with(lock_changed));
    g.on_magnify(with(magnify));
    g.on_favourites(with(favourites));
    g.on_frame_close(with(|ui| frame(ui, false)));
    g.on_look_dots(|| {
        if let Some(ui) = ui_handle() {
            ui.global::<Plus>().set_mic_on(recording());
        }
    });
    g.on_ask_done(|t| {
        if let Some(ui) = ui_handle() {
            asked(&ui, t.to_string());
        }
    });
    g.on_pick(|key| {
        let key = key.to_string();
        slint::Timer::single_shot(Duration::ZERO, move || {
            let Some(ui) = ui_handle() else { return };
            let (k, v) = key.split_once(':').unwrap_or((&key, ""));
            ui.global::<Plus>().set_sheet_on(false);
            match k {
                "ft" => file_tool(&ui, v),
                "may" => crate::may::done(&ui, match v { "yes" => crate::may::Choice::Yes, "gone" => crate::may::Choice::Gone, _ => crate::may::Choice::No }),
                "tag" => {
                    PICKED.with(|p| crate::filetools::set_tag(&p.borrow(), v.parse().unwrap_or(0)));
                    crate::ctl_files::reload();
                }
                "qtimer" => {
                    let c = ui.global::<crate::Clock>();
                    if c.get_timer_state() == 0 {
                        c.set_timer_input(format!("{v}00").into());
                        c.invoke_timer_start();
                    } else {
                        c.invoke_timer_reset();
                    }
                }
                "qnote" => ask(&ui, "qnote", "New note", "Write it and it is kept in Notes", false),
                "wgnew" => ask(&ui, "webgroup", "Name of the group", "Holiday, work…", false),
                "wg" => crate::ctl_browser::open_group(v.parse().unwrap_or(usize::MAX)),
                "wgdel" => {
                    crate::ctl_browser::drop_group(0);
                    toast(&ui, "Removed");
                }
                "qlily" => crate::lily::open(&ui),
                "qlink" => link(Vec::new()),
                "file" => crate::command::open_file(&ui, std::path::Path::new(v)),
                "dir" => crate::ctl_files::go_to(&ui, PathBuf::from(v)),
                _ => {}
            }
        });
    });
    g.on_folder_tap(|id, x, y, size| {
        let Some(ui) = ui_handle() else { return };
        let sh = ui.global::<Shell>();
        let first = ui.global::<Plus>().get_folder_first().then(|| controller::folder_first(&id)).flatten();
        match first {
            Some(app) => sh.invoke_open_app(app.into(), x, y, size),
            None => sh.invoke_open_folder(id),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(v: &[(&str, &str)]) -> Prefs {
        v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    #[test]
    fn a_leak_is_not_a_busy_app() {
        assert!(leaks(200, 420, 14, 12));
        assert!(!leaks(200, 420, 6, 6), "too early");
        assert!(!leaks(200, 420, 20, 5), "up and down");
        assert!(!leaks(900, 1060, 20, 18), "big, and hardly bigger");
    }

    #[test]
    fn weeks_and_counts() {
        let m = read_counts("browser 900 3;files 100 1;;bad x 1");
        assert_eq!(m.len(), 2);
        assert_eq!(read_counts(&write_counts(&m)), m);
        assert_eq!(week_list(&m), vec![("browser".to_string(), 300), ("files".to_string(), 100)]);
        assert!(read_week(&p(&[("ram_week", "2001-W01|a 1 1")])).is_empty());
    }

    #[test]
    fn hours_ahead() {
        assert_eq!(minutes_to("18:00", 17 * 60), Some(60));
        assert_eq!(minutes_to("00:00", 23 * 60), Some(60));
        assert_eq!(minutes_to("12:00", 13 * 60), Some(23 * 60));
        assert_eq!(minutes_to("Off", 0), None);
    }

    #[test]
    fn a_stronger_network() {
        let n = |s: &str, g: i32, a: bool| crate::system::WifiNet { ssid: s.into(), signal: g, secure: true, active: a };
        let known = vec!["Home".to_string(), "Up".to_string()];
        assert_eq!(stronger(&[n("Home", 30, true), n("Up", 70, false), n("Cafe", 90, false)], &known), Some("Up"));
        assert_eq!(stronger(&[n("Home", 60, true), n("Up", 90, false)], &known), None);
        assert_eq!(stronger(&[n("Home", 30, true), n("Up", 45, false)], &known), None);
        assert_eq!(stronger(&[n("Up", 90, false)], &known), None);
    }

    #[test]
    fn neighbours_that_answered() {
        let t = "IP address       HW type     Flags       HW address            Mask     Device\n192.168.1.20 0x1 0x2 aa:bb:cc:dd:ee:01 * wlan0\n192.168.1.1 0x1 0x2 aa:bb:cc:dd:ee:02 * wlan0\n192.168.1.7 0x1 0x0 00:00:00:00:00:00 * wlan0\n172.16.42.2 0x1 0x2 aa:bb:cc:dd:ee:03 * usb0\n";
        assert_eq!(arp(t).into_iter().map(|x| x.0).collect::<Vec<_>>(), ["192.168.1.1", "192.168.1.20"]);
    }

    #[test]
    fn names_of_links() {
        assert_eq!(link_name("https://a.org/b/My%20File.zip?x=1"), "My File.zip");
        assert_eq!(link_name("https://a.org/"), "download");
        assert_eq!(link_name("https://a.org"), "download");
        assert_eq!(link_name("https://a.org/x/..%2F..%2Fetc"), "....etc".trim_start_matches('.'));
    }

    #[test]
    fn a_setting_is_taken_back() {
        let was = p(&[("nx_words", "1"), ("app_last", "x"), ("iconsize", "Small")]);
        let now = p(&[("nx_words", "0"), ("app_last", "y"), ("iconsize", "Small"), ("nx_frame", "1")]);
        let v = changes(&was, &now, "22 Dec, 10:00");
        assert_eq!(v, ["22 Dec, 10:00\tnx_frame\t-\t1", "22 Dec, 10:00\tnx_words\t1\t0"]);
        let l = history(&p(&[("set_hist", &v.join("\n"))]));
        assert_eq!((l.len(), l[1][2].as_str()), (2, "1"));
    }

    #[test]
    fn simple_mode_goes_and_comes_back() {
        let first = p(&[("iconsize", "Small"), ("g_dbl", "Quick note"), ("other", "1")]);
        let mut q = first.clone();
        simple_put(&mut q, true);
        assert_eq!((q["iconsize"].as_str(), q["g_dbl"].as_str(), q["nx_widgets"].as_str()), ("Large", "Off", "0"));
        // twice on: what was before is not lost
        simple_put(&mut q, true);
        simple_put(&mut q, false);
        assert_eq!(q, first);
    }

    #[test]
    fn who_may_not_use_the_camera_any_more() {
        let d = chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let v = idle_perms("linux.old 2026-10-01;linux.new 2026-12-20;camera 2026-01-01", d, "camera:cam=1,linux.old:cam=1,linux.old:net=1,linux.new:mic=1,linux.never:cam=1");
        assert_eq!(v, [("linux.old".to_string(), "cam".to_string())]);
    }

    #[test]
    fn muted_waiting_and_voices() {
        let q = p(&[("mute_chats", "mail\tNews"), ("dig_store", "1")]);
        assert!(silent(&q, "mail", "News") && !silent(&q, "mail", "Mum") && silent(&q, "store", "x"));
        assert_eq!(sound_to("# NOXEN OS: sound goes to Bluetooth AA:BB:CC:DD:EE:FF"), "AABBCCDDEEFF");
        assert_eq!(sound_to("# NOXEN OS: sound goes to the phone, v2"), "speaker");
        assert!(arabic("اهلا يا صاحبي") && !arabic("hello there") && arabic("افتح ملف pdf"));
        assert_eq!(pair("Lamp = http://a/b?x=1"), Some(("Lamp", "http://a/b?x=1")));
    }
}
