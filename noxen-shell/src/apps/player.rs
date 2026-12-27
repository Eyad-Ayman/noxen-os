//! Lettore audio/video su GStreamer (playbin). I fotogrammi video escono da
//! un appsink in RGBA e arrivano alla UI tramite la callback `on_frame`.
//! The processor decodes the picture: 480p keeps it smooth.

#[cfg(not(feature = "native"))]
#[allow(unused_imports)]
use std::path::Path;

pub enum Event {
    None,
    Eos,
    Error(String),
    /// the one that was queued has begun, with no pause between
    Next,
}

#[cfg(feature = "native")]
pub use real::{set_media_gain, set_tone, Player};
#[cfg(not(feature = "native"))]
pub fn set_media_gain(_g: f32) {}
#[cfg(not(feature = "native"))]
pub fn set_tone(_i: usize) {}
#[cfg(not(feature = "native"))]
pub use stub::Player;

/// Demo web: niente decodifica, il tempo avanza a ogni controllo del timer (250 ms)
#[cfg(not(feature = "native"))]
mod stub {
    use super::Event;
    use std::cell::Cell;
    use std::path::Path;

    pub struct Player {
        playing: bool,
        pos: Cell<f64>,
        dur: u64,
    }

    impl Player {
        pub fn new<F>(_max_width: u32, _on_frame: F) -> Result<Self, String>
        where
            F: Fn(u32, u32, Vec<u8>) + Send + Sync + 'static,
        {
            Ok(Player { playing: false, pos: Cell::new(0.0), dur: 0 })
        }
        pub fn load(&mut self, path: &Path) -> Result<(), String> {
            #[cfg(target_arch = "wasm32")]
            let secs = crate::vfs::find(path).map(|e| e.secs).unwrap_or(0);
            #[cfg(not(target_arch = "wasm32"))]
            let secs = {
                let _ = path;
                0
            };
            self.dur = if secs > 0 { secs } else { 180 };
            self.pos.set(0.0);
            self.playing = true;
            Ok(())
        }
        pub fn load_uri(&mut self, _uri: &str) -> Result<(), String> {
            self.dur = 0;
            self.pos.set(0.0);
            self.playing = true;
            Ok(())
        }
        pub fn is_playing(&self) -> bool {
            self.playing
        }
        pub fn queue(&self, _path: Option<&Path>) {}
        pub fn start_at(&self, secs: u64) {
            self.pos.set(secs as f64);
        }
        pub fn set_rate(&mut self, _rate: f64) {}
        pub fn set_playing(&mut self, play: bool) {
            self.playing = play;
        }
        pub fn stop(&mut self) {
            self.playing = false;
            self.pos.set(0.0);
        }
        pub fn position(&self) -> u64 {
            self.pos.get() as u64
        }
        pub fn duration(&self) -> u64 {
            self.dur
        }
        pub fn seek_fraction(&self, f: f32) {
            self.pos.set(self.dur as f64 * f.clamp(0.0, 1.0) as f64);
        }
        pub fn poll(&self) -> Event {
            if self.playing {
                self.pos.set(self.pos.get() + 0.25);
            }
            if self.dur > 0 && self.pos.get() >= self.dur as f64 {
                return Event::Eos;
            }
            Event::None
        }
    }
}

#[cfg(feature = "native")]
mod real {
use super::Event;
use crate::media;
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use std::path::Path;

pub struct Player {
    playbin: gst::Element,
    _sink: gst_app::AppSink,
    playing: bool,
    rate: f64,
    /// second to go to as soon as the length is known
    start: std::cell::Cell<Option<u64>>,
    ahead: std::sync::Arc<std::sync::Mutex<Ahead>>,
}

/// What follows without a pause, and whether it was already handed over
#[derive(Default)]
struct Ahead {
    uri: Option<String>,
    given: bool,
}

/// 0 as it is, 1 more bass, 2 clearer voices, 3 more treble
static TONE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// decibels of the low, middle and high band
const TONES: [[f64; 3]; 4] = [[0.0; 3], [6.0, 0.0, -1.0], [-6.0, 5.0, 1.0], [-1.0, 0.0, 6.0]];

/// From the next song or video
pub fn set_tone(i: usize) {
    TONE.store(i.min(TONES.len() - 1), std::sync::atomic::Ordering::Relaxed);
}

/// Media volume of the players, against the hardware level (the system
/// sounds have their own): every player follows it at once
static GAIN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000); // 1.0
static PLAYBINS: std::sync::Mutex<Vec<gst::glib::WeakRef<gst::Element>>> = std::sync::Mutex::new(Vec::new());

fn gain() -> f64 {
    f32::from_bits(GAIN.load(std::sync::atomic::Ordering::Relaxed)) as f64
}

pub fn set_media_gain(g: f32) {
    GAIN.store(g.clamp(0.0, 1.0).to_bits(), std::sync::atomic::Ordering::Relaxed);
    let mut list = PLAYBINS.lock().unwrap_or_else(|e| e.into_inner());
    list.retain(|w| match w.upgrade() {
        Some(pb) => {
            pb.set_property("volume", gain());
            true
        }
        None => false,
    });
}

impl Player {
    pub fn new<F>(max_width: u32, on_frame: F) -> Result<Self, String>
    where
        F: Fn(u32, u32, Vec<u8>) + Send + Sync + 'static,
    {
        if !media::gst_ready() {
            return Err("GStreamer non disponibile".into());
        }
        let playbin = gst::ElementFactory::make("playbin").build().map_err(|e| e.to_string())?;
        let (bin, sink) = media::video_branch(None)?;
        // Il limite di larghezza lo mette videoscale tramite le caps dell'appsink
        sink.set_caps(Some(
            &gst::Caps::builder("video/x-raw")
                .field("format", "RGBA")
                .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
                .field("width", gst::IntRange::new(16, max_width as i32))
                .build(),
        ));
        sink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |s| {
                    let sample = s.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    if let Some((w, h, data)) = media::sample_rgba(&sample) {
                        on_frame(w, h, data);
                    }
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        playbin.set_property("video-sink", &bin);
        if let Ok(name) = std::env::var("NOXEN_AUDIO_SINK") {
            if let Ok(a) = gst::ElementFactory::make(&name).build() {
                playbin.set_property("audio-sink", &a);
            }
        }
        playbin.set_property("volume", gain());
        PLAYBINS.lock().unwrap_or_else(|e| e.into_inner()).push(playbin.downgrade());
        // shortly before the end the player asks for more: the next song is
        // read while this one still plays
        let ahead: std::sync::Arc<std::sync::Mutex<Ahead>> = Default::default();
        let a = ahead.clone();
        playbin.connect("about-to-finish", false, move |v| {
            let mut a = a.lock().unwrap_or_else(|e| e.into_inner());
            if let (Some(uri), Ok(pb)) = (a.uri.take(), v[0].get::<gst::Element>()) {
                pb.set_property("uri", uri);
                a.given = true;
            }
            None
        });
        // after a jump the decoder gives pictures with parts of them missing
        // until it has a whole one, and squares of the old place stay on the
        // screen: such a picture is not shown, the last whole one stays
        playbin.connect("deep-element-added", false, |v| {
            if let Some(Ok(e)) = v.get(2).map(|e| e.get::<gst::Element>()) {
                for (name, on) in [("output-corrupt", false), ("discard-corrupted-frames", true)] {
                    if e.find_property(name).is_some_and(|p| p.value_type() == bool::static_type()) {
                        e.set_property(name, on);
                    }
                }
            }
            None
        });
        Ok(Player { playbin, _sink: sink, playing: false, rate: 1.0, start: Default::default(), ahead })
    }

    pub fn load(&mut self, path: &Path) -> Result<(), String> {
        let uri = media::file_uri(path).ok_or("percorso non valido")?;
        let _ = self.playbin.set_state(gst::State::Null);
        self.fresh();
        // Film.srt beside Film.mp4: its subtitles
        let srt = path.with_extension("srt");
        let sub = if srt.is_file() { media::file_uri(&srt) } else { None };
        self.playbin.set_property("suburi", sub.map(|s| s.to_string()));
        self.playbin.set_property("uri", &uri);
        self.playbin.set_state(gst::State::Playing).map_err(|e| e.to_string())?;
        self.playing = true;
        Ok(())
    }

    /// A stream or a podcast episode on the network (http, https)
    pub fn load_uri(&mut self, uri: &str) -> Result<(), String> {
        let _ = self.playbin.set_state(gst::State::Null);
        self.fresh();
        self.playbin.set_property("suburi", None::<String>);
        self.playbin.set_property("uri", uri);
        self.playbin.set_state(gst::State::Playing).map_err(|e| e.to_string())?;
        self.playing = true;
        Ok(())
    }

    /// Stopped, about to play something else: normal speed, the tone as set
    fn fresh(&mut self) {
        self.rate = 1.0;
        self.start.set(None);
        *self.ahead.lock().unwrap_or_else(|e| e.into_inner()) = Ahead::default();
        let b = TONES[TONE.load(std::sync::atomic::Ordering::Relaxed)];
        // no filter at all when there is nothing to change
        let eq = (b != TONES[0]).then(|| gst::ElementFactory::make("equalizer-3bands").build().ok()).flatten();
        if let Some(q) = &eq {
            for (i, v) in b.iter().enumerate() {
                q.set_property(&format!("band{i}"), *v);
            }
        }
        self.playbin.set_property("audio-filter", eq);
    }

    /// The song after this one (None: nothing follows)
    pub fn queue(&self, path: Option<&Path>) {
        let mut a = self.ahead.lock().unwrap_or_else(|e| e.into_inner());
        if !a.given {
            a.uri = path.and_then(media::file_uri).map(|u| u.to_string());
        }
    }

    pub fn start_at(&self, secs: u64) {
        self.start.set(Some(secs));
    }

    pub fn set_rate(&mut self, rate: f64) {
        self.rate = rate.clamp(0.25, 3.0);
        if let Some(t) = self.playbin.query_position::<gst::ClockTime>() {
            self.go(t);
        }
    }

    fn go(&self, t: gst::ClockTime) {
        let _ = self.playbin.seek(self.rate, gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT, gst::SeekType::Set, t, gst::SeekType::None, gst::ClockTime::NONE);
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn set_playing(&mut self, play: bool) {
        let _ = self.playbin.set_state(if play { gst::State::Playing } else { gst::State::Paused });
        self.playing = play;
    }

    pub fn stop(&mut self) {
        let _ = self.playbin.set_state(gst::State::Null);
        self.playing = false;
    }

    pub fn position(&self) -> u64 {
        self.playbin.query_position::<gst::ClockTime>().map(|t| t.seconds()).unwrap_or(0)
    }

    pub fn duration(&self) -> u64 {
        self.playbin.query_duration::<gst::ClockTime>().map(|t| t.seconds()).unwrap_or(0)
    }

    pub fn seek_fraction(&self, f: f32) {
        let d = self.playbin.query_duration::<gst::ClockTime>().unwrap_or(gst::ClockTime::ZERO);
        let t = gst::ClockTime::from_nseconds((d.nseconds() as f64 * f.clamp(0.0, 1.0) as f64) as u64);
        self.go(t);
    }

    /// Da chiamare ogni tanto dal thread della UI
    pub fn poll(&self) -> Event {
        if let Some(s) = self.start.get().filter(|_| self.duration() > 0) {
            self.start.set(None);
            self.go(gst::ClockTime::from_seconds(s));
        }
        let Some(bus) = self.playbin.bus() else { return Event::None };
        while let Some(msg) = bus.pop() {
            match msg.view() {
                gst::MessageView::Eos(_) => return Event::Eos,
                gst::MessageView::StreamStart(_) => {
                    if std::mem::take(&mut self.ahead.lock().unwrap_or_else(|e| e.into_inner()).given) {
                        return Event::Next;
                    }
                }
                gst::MessageView::Error(e) => return Event::Error(e.error().to_string()),
                _ => {}
            }
        }
        Event::None
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.playbin.set_state(gst::State::Null);
    }
}

}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;
    use crate::media;
    use std::process::Command;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn plays_video_frames_and_reaches_eos() {
        let dir = std::env::temp_dir().join(format!("noxen-player-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("clip.mp4");
        let ok = Command::new("ffmpeg")
            .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=640x360:rate=25:duration=1", "-c:v", "mpeg4"])
            .arg(&src)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok || !media::gst_ready() {
            return;
        }
        std::env::set_var("NOXEN_AUDIO_SINK", "fakesink");
        let (tx, rx) = mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        let mut p = Player::new(480, move |w, h, data| {
            let _ = tx.lock().unwrap().send((w, h, data.len()));
        })
        .unwrap();
        p.load(&src).unwrap();
        let (w, h, len) = rx.recv_timeout(Duration::from_secs(10)).expect("nessun fotogramma");
        assert_eq!((w, h), (480, 270), "ridimensionato a 480 mantenendo le proporzioni");
        assert_eq!(len, 480 * 270 * 4);
        let mut eos = false;
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(100));
            if let Event::Eos = p.poll() {
                eos = true;
                break;
            }
        }
        assert!(eos, "il video da 1 s deve finire");
        // queued: it goes on into the next one, once, then ends
        p.load(&src).unwrap();
        p.queue(Some(&src));
        let (mut on, mut end) = (0, false);
        for _ in 0..80 {
            std::thread::sleep(Duration::from_millis(100));
            match p.poll() {
                Event::Next => on += 1,
                Event::Eos => {
                    end = true;
                    break;
                }
                _ => {}
            }
        }
        assert!(on == 1 && end, "{on} {end}");
    }
}
