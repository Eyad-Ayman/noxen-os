//! Camera: libcamera through GStreamer (libcamerasrc). The phone's sensors
//! come from the device tree (each one says where it faces and how it is
//! turned on the board), the picture is turned upright here before it goes
//! to the interface, to the photo or to the video file.
//!
//! Preview: 1280x960 frames, turned, to an appsink in RGBA.
//! Photo: the preview stops, the camera runs once more at the sensor's full
//! size for a few frames (the exposure settles), the last one is saved as
//! JPEG in ~/Pictures.
//! Video: the same preview with a second branch to H.264 + AAC in MP4, in
//! ~/Videos.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct CamInfo {
    /// libcamera's camera id: the sensor's device tree path
    pub id: String,
    pub front: bool,
    /// Degrees clockwise the picture needs to stand upright on the phone
    pub rotation: u32,
    /// "imx363", "s5k3m3"... from the compatible
    pub model: String,
    /// Largest frame the sensor gives (0 when unknown)
    pub max: (u32, u32),
}

impl CamInfo {
    /// Rear lenses by what they are, as a zoom label
    pub fn lens_label(&self) -> &'static str {
        match self.model.as_str() {
            "s5k3m3" => "0.5×",
            _ => "1×",
        }
    }
    /// Megapixels of a photo
    pub fn mp(&self) -> u32 {
        ((self.max.0 as u64 * self.max.1 as u64 + 500_000) / 1_000_000) as u32
    }
}

/// Sensors from the V4L2 subdevices that carry a device tree "orientation"
/// (the camera sensors; the camss blocks have none). Rear first, the main
/// lens before the others.
pub fn list() -> Vec<CamInfo> {
    let mut out = Vec::new();
    let Ok(dir) = std::fs::read_dir("/sys/class/video4linux") else { return out };
    for e in dir.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.starts_with("v4l-subdev") {
            continue;
        }
        let Ok(node) = std::fs::canonicalize(e.path().join("device/of_node")) else { continue };
        let Some(orient) = read_u32(&node.join("orientation")) else { continue };
        let node_s = node.to_string_lossy().to_string();
        let Some(i) = node_s.find("/devicetree/base/") else { continue };
        let id = format!("/base/{}", &node_s[i + "/devicetree/base/".len()..]);
        let model = std::fs::read(node.join("compatible"))
            .ok()
            .and_then(|c| c.split(|b| *b == 0).next().map(|s| String::from_utf8_lossy(s).to_string()))
            .map(|c| c.rsplit(',').next().unwrap_or("").to_string())
            .unwrap_or_default();
        let max = max_size(&Path::new("/dev").join(&name)).unwrap_or((0, 0));
        out.push(CamInfo { id, front: orient == 0, rotation: read_u32(&node.join("rotation")).unwrap_or(0) % 360, model, max });
    }
    let rank = |c: &CamInfo| (c.front, c.lens_label() != "1×", c.id.clone());
    out.sort_by_key(rank);
    out
}

/// A big-endian u32 device tree property
fn read_u32(p: &Path) -> Option<u32> {
    let b = std::fs::read(p).ok()?;
    Some(u32::from_be_bytes(b.get(..4)?.try_into().ok()?))
}

/// The largest frame size the sensor lists on its pad 0
#[cfg(feature = "native")]
fn max_size(dev: &Path) -> Option<(u32, u32)> {
    use std::os::fd::AsRawFd;
    #[repr(C)]
    #[derive(Default)]
    struct CodeEnum {
        index: u32,
        pad: u32,
        code: u32,
        which: u32,
        flags: u32,
        stream: u32,
        reserved: [u32; 6],
    }
    #[repr(C)]
    #[derive(Default)]
    struct SizeEnum {
        index: u32,
        pad: u32,
        code: u32,
        min_width: u32,
        max_width: u32,
        min_height: u32,
        max_height: u32,
        which: u32,
        stream: u32,
        reserved: [u32; 7],
    }
    // _IOWR('V', 2, struct v4l2_subdev_mbus_code_enum), _IOWR('V', 74, struct v4l2_subdev_frame_size_enum)
    const ENUM_CODE: u32 = (3 << 30) | ((std::mem::size_of::<CodeEnum>() as u32) << 16) | (0x56 << 8) | 2;
    const ENUM_SIZE: u32 = (3 << 30) | ((std::mem::size_of::<SizeEnum>() as u32) << 16) | (0x56 << 8) | 74;
    const WHICH_ACTIVE: u32 = 1;
    let f = std::fs::File::open(dev).ok()?;
    let mut best = (0u32, 0u32);
    for ci in 0..16 {
        let mut c = CodeEnum { index: ci, which: WHICH_ACTIVE, ..Default::default() };
        // SAFETY: the struct matches the kernel's layout for this ioctl
        if unsafe { libc::ioctl(f.as_raw_fd(), ENUM_CODE as _, &mut c) } != 0 {
            break;
        }
        for si in 0..16 {
            let mut s = SizeEnum { index: si, code: c.code, which: WHICH_ACTIVE, ..Default::default() };
            // SAFETY: as above
            if unsafe { libc::ioctl(f.as_raw_fd(), ENUM_SIZE as _, &mut s) } != 0 {
                break;
            }
            if s.max_width as u64 * s.max_height as u64 > best.0 as u64 * best.1 as u64 {
                best = (s.max_width, s.max_height);
            }
        }
    }
    (best.0 > 0).then_some(best)
}

#[cfg(not(feature = "native"))]
fn max_size(_dev: &Path) -> Option<(u32, u32)> {
    None
}

/// videoflip method for `deg` clockwise, then a left-right mirror
pub fn flip_method(deg: u32, mirror: bool) -> &'static str {
    match (deg % 360, mirror) {
        (0, false) => "none",
        (90, false) => "clockwise",
        (180, false) => "rotate-180",
        (270, false) => "counterclockwise",
        (0, true) => "horizontal-flip",
        (90, true) => "upper-left-diagonal",
        (180, true) => "vertical-flip",
        _ => "upper-right-diagonal",
    }
}

/// videoflip method for the preview, which the screen turns by `deg` itself
/// (on the GPU): only the mirror is done here. A left-right mirror after a
/// quarter turn is an up-down one before it. Turning each frame by 90 degrees
/// on the CPU took a whole core at 1280x960 and the camera crawled (13/12)
pub fn preview_flip_method(deg: u32, mirror: bool) -> &'static str {
    match (mirror, deg % 180) {
        (false, _) => "none",
        (true, 0) => "horizontal-flip",
        (true, _) => "vertical-flip",
    }
}

/// ~/Pictures/IMG_20261207_153012.jpg (a _2, _3... when taken in the same second)
pub fn new_path(dir: &str, prefix: &str, ext: &str) -> PathBuf {
    let d = crate::files::home().join(dir);
    let _ = std::fs::create_dir_all(&d);
    let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
    let mut p = d.join(format!("{prefix}_{stamp}.{ext}"));
    let mut n = 2;
    while p.exists() {
        p = d.join(format!("{prefix}_{stamp}_{n}.{ext}"));
        n += 1;
    }
    p
}

/// The newest photo or video the camera saved, for the thumbnail
pub fn latest() -> Option<PathBuf> {
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for (dir, pre) in [("Pictures", "IMG_"), ("Videos", "VID_")] {
        let Ok(rd) = std::fs::read_dir(crate::files::home().join(dir)) else { continue };
        for e in rd.flatten() {
            if !e.file_name().to_string_lossy().starts_with(pre) {
                continue;
            }
            let Ok(t) = e.metadata().and_then(|m| m.modified()) else { continue };
            if best.as_ref().is_none_or(|(bt, _)| t > *bt) {
                best = Some((t, e.path()));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// The torch/flash LED (white:flash on the G8X), with its top brightness
pub fn torch_led() -> Option<(PathBuf, u32)> {
    let rd = std::fs::read_dir("/sys/class/leds").ok()?;
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().to_lowercase();
        if n.contains("flash") || n.contains("torch") {
            let max = std::fs::read_to_string(e.path().join("max_brightness")).ok()?.trim().parse().ok()?;
            return Some((e.path(), max));
        }
    }
    None
}

pub fn set_torch(on: bool) {
    if let Some((p, max)) = torch_led() {
        let _ = std::fs::write(p.join("brightness"), if on { max.to_string() } else { "0".into() });
    }
}

/// The middle of a frame at 16:9 (the sensor gives 4:3): the long side
/// stays, the short one is cut
pub fn crop_16_9(w: u32, h: u32, rgba: Vec<u8>) -> (u32, u32, Vec<u8>) {
    let Some(img) = image::RgbaImage::from_raw(w, h, rgba.clone()) else { return (w, h, rgba) };
    let (nw, nh) = if w >= h { (w, (w * 9 / 16).min(h)) } else { ((h * 9 / 16).min(w), h) };
    if nw == w && nh == h {
        return (w, h, rgba);
    }
    let cut = image::imageops::crop_imm(&img, (w - nw) / 2, (h - nh) / 2, nw, nh).to_image();
    (nw, nh, cut.into_raw())
}

/// Turn a captured RGBA frame upright and save it as JPEG; gives back a
/// small RGBA thumbnail of it
pub fn save_jpeg(w: u32, h: u32, rgba: Vec<u8>, rot: u32, dst: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let img = image::RgbaImage::from_raw(w, h, rgba).ok_or("bad frame")?;
    let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
    let rgb = match rot % 360 {
        90 => image::imageops::rotate90(&rgb),
        180 => image::imageops::rotate180(&rgb),
        270 => image::imageops::rotate270(&rgb),
        _ => rgb,
    };
    let tmp = dst.with_extension("part");
    let f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    let mut wr = std::io::BufWriter::new(f);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut wr, 92).encode_image(&rgb).map_err(|e| e.to_string())?;
    // on the storage before it has its name
    wr.into_inner().map_err(|e| e.to_string())?.sync_all().map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dst).map_err(|e| e.to_string())?;
    let t = image::DynamicImage::ImageRgb8(rgb).thumbnail(160, 160).to_rgba8();
    Ok((t.width(), t.height(), t.into_raw()))
}

/// What a photo is made with, besides its pixels
pub struct Dev {
    /// clockwise, to stand upright
    pub rot: u32,
    /// long side to short side, how much closer, around where (upright, 0..1)
    pub ratio: f32,
    pub zoom: f32,
    pub at: (f32, f32),
    pub look: crate::shots::Look,
}

/// A frame as the screen showed it, saved as JPEG; gives back a small RGBA
/// picture of it
pub fn develop(w: u32, h: u32, rgba: Vec<u8>, d: &Dev, dst: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let img = image::RgbaImage::from_raw(w, h, rgba).ok_or("bad frame")?;
    // the part first, then the turn: a quarter of the work at 2x
    let (uw, uh) = if d.rot % 180 == 90 { (h, w) } else { (w, h) };
    let (x, y, cw, ch) = crate::shots::crop_rect(uw, uh, d.ratio, d.zoom, d.at.0, d.at.1);
    let (rx, ry, rw, rh) = match d.rot % 360 {
        90 => (y, h - x - cw, ch, cw),
        180 => (w - x - cw, h - y - ch, cw, ch),
        270 => (w - y - ch, x, ch, cw),
        _ => (x, y, cw, ch),
    };
    let part = image::imageops::crop_imm(&img, rx, ry, rw, rh).to_image();
    drop(img);
    let rgb = image::DynamicImage::ImageRgba8(part).to_rgb8();
    let mut rgb = match d.rot % 360 {
        90 => image::imageops::rotate90(&rgb),
        180 => image::imageops::rotate180(&rgb),
        270 => image::imageops::rotate270(&rgb),
        _ => rgb,
    };
    let (cw, ch) = rgb.dimensions();
    crate::shots::calm_colour(cw, ch, &mut rgb);
    d.look.apply::<3>(&mut rgb);
    let tmp = dst.with_extension("part");
    let f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    let mut wr = std::io::BufWriter::new(f);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut wr, 93).encode_image(&rgb).map_err(|e| e.to_string())?;
    std::io::Write::flush(&mut wr).map_err(|e| e.to_string())?;
    // on the storage before it has its name
    wr.into_inner().map_err(|e| e.to_string())?.sync_all().map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dst).map_err(|e| e.to_string())?;
    let t = image::DynamicImage::ImageRgb8(rgb).thumbnail(640, 640).to_rgba8();
    Ok((t.width(), t.height(), t.into_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_photo_is_the_part_that_was_shown() {
        // upright 40x60: left half red, a green corner at the bottom right
        let up = image::RgbaImage::from_fn(40, 60, |x, y| if x >= 30 && y >= 45 { image::Rgba([0, 255, 0, 255]) } else if x < 20 { image::Rgba([255, 0, 0, 255]) } else { image::Rgba([0, 0, 255, 255]) });
        for rot in [0u32, 90, 180, 270] {
            // as the sensor gives it: turned back
            let raw = match rot { 90 => image::imageops::rotate270(&up), 180 => image::imageops::rotate180(&up), 270 => image::imageops::rotate90(&up), _ => up.clone() };
            let dst = std::env::temp_dir().join(format!("noxen-dev-{}-{rot}.jpg", std::process::id()));
            let d = Dev { rot, ratio: 1.5, zoom: 2.0, at: (1.0, 1.0), look: crate::shots::Look::new(0.0, 0) };
            let (w, h, px) = develop(raw.width(), raw.height(), raw.into_raw(), &d, &dst).unwrap();
            let _ = std::fs::remove_file(&dst);
            let t = image::RgbaImage::from_raw(w, h, px).unwrap();
            assert!((h as f32 / w as f32 - 1.5).abs() < 0.05, "{rot} {w}x{h}");
            let (g, b) = (t.get_pixel(w * 9 / 10, h * 9 / 10), t.get_pixel(w / 5, h / 5));
            assert!(g[1] > 180 && g[2] < 90, "{rot} {g:?}");
            assert!(b[2] > 180 && b[0] < 90, "{rot} {b:?}");
        }
    }
}

#[cfg(feature = "native")]
pub use real::{Lapse, Preview, Rec, Still};

#[cfg(feature = "native")]
mod real {
    use super::{flip_method, preview_flip_method, CamInfo};
    use crate::media;
    use gstreamer as gst;
    use gstreamer::prelude::*;
    use gstreamer_app as gst_app;
    use std::path::Path;
    use std::time::{Duration, Instant};

    fn make(name: &str) -> Result<gst::Element, String> {
        gst::ElementFactory::make(name).build().map_err(|_| format!("GStreamer element {name} missing"))
    }

    fn source(cam: &CamInfo) -> Result<gst::Element, String> {
        let src = make("libcamerasrc")?;
        src.set_property("camera-name", &cam.id);
        Ok(src)
    }

    fn rgba_caps(w: u32, h: u32) -> gst::Caps {
        gst::Caps::builder("video/x-raw").field("format", "RGBA").field("width", w as i32).field("height", h as i32).build()
    }

    fn appsink<F>(on_frame: F) -> gst_app::AppSink
    where
        F: Fn(u32, u32, Vec<u8>) + Send + Sync + 'static,
    {
        let sink = gst_app::AppSink::builder()
            .caps(&gst::Caps::builder("video/x-raw").field("format", "RGBA").build())
            .max_buffers(1)
            .drop(true)
            .sync(false)
            .build();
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
        sink
    }

    /// The running camera: preview only, or preview and recording
    pub struct Preview {
        pipe: gst::Pipeline,
        pub recording: bool,
        started: Instant,
    }

    pub struct Rec<'a> {
        pub path: &'a Path,
        /// Degrees clockwise for the file
        pub rot: u32,
        pub audio: bool,
    }

    impl Preview {
        /// `rot` clockwise and `mirror` for the screen; with `rec`, the file
        /// gets its own turned (never mirrored) copy of the frames
        pub fn start<F>(cam: &CamInfo, rot: u32, mirror: bool, rec: Option<Rec>, on_frame: F) -> Result<Self, String>
        where
            F: Fn(u32, u32, Vec<u8>) + Send + Sync + 'static,
        {
            Self::start_sized(cam, rot, mirror, rec, false, on_frame)
        }

        /// `big`: frames as large as a video's without recording one
        pub fn start_sized<F>(cam: &CamInfo, rot: u32, mirror: bool, rec: Option<Rec>, big: bool, on_frame: F) -> Result<Self, String>
        where
            F: Fn(u32, u32, Vec<u8>) + Send + Sync + 'static,
        {
            if !media::gst_ready() {
                return Err("GStreamer not available".into());
            }
            let pipe = gst::Pipeline::new();
            let src = source(cam)?;
            let caps = make("capsfilter")?;
            // The preview alone: 640x480. The Galaxy Tab A's one-core Mali
            // turns a 1640x1228 sensor frame into colour in 50 ms at 1280x960,
            // 29 ms at 960x720 and 13 ms at 640x480 (13/12). At 960x720 and 30
            // frames a second that was 83% of the GPU, and the shell, drawing
            // on the same GPU, showed the preview in jerks. A video file keeps
            // 1280x960; photos are taken at full size by Still
            let (pw, ph) = if big || rec.is_some() { (1280, 960) } else { (640, 480) };
            caps.set_property("caps", rgba_caps(pw, ph));
            let flip = make("videoflip")?;
            flip.set_property_from_str("method", preview_flip_method(rot, mirror));
            let sink = appsink(on_frame);
            pipe.add_many([&src, &caps, &flip, sink.upcast_ref()]).map_err(|e| e.to_string())?;
            let recording = rec.is_some();
            if let Some(r) = rec {
                let tee = make("tee")?;
                let q1 = make("queue")?;
                q1.set_property_from_str("leaky", "downstream");
                q1.set_property("max-size-buffers", 2u32);
                let q2 = make("queue")?;
                q2.set_property("max-size-time", 2_000_000_000u64);
                q2.set_property("max-size-buffers", 0u32);
                q2.set_property("max-size-bytes", 0u32);
                let vflip = make("videoflip")?;
                vflip.set_property_from_str("method", flip_method(r.rot, false));
                let conv = make("videoconvert")?;
                let i420 = make("capsfilter")?;
                i420.set_property("caps", gst::Caps::builder("video/x-raw").field("format", "I420").build());
                let enc = make("openh264enc")?;
                enc.set_property("bitrate", 8_000_000u32);
                enc.set_property_from_str("complexity", "low");
                // four of the cores: the others draw the preview
                let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4);
                enc.set_property("multi-thread", cores as u32);
                enc.set_property_from_str("slice-mode", "auto");
                let parse = make("h264parse")?;
                let mux = make("mp4mux")?;
                let file = make("filesink")?;
                file.set_property("location", r.path.to_string_lossy().to_string());
                pipe.add_many([&tee, &q1, &q2, &vflip, &conv, &i420, &enc, &parse, &mux, &file]).map_err(|e| e.to_string())?;
                gst::Element::link_many([&src, &caps, &tee]).map_err(|e| e.to_string())?;
                gst::Element::link_many([&tee, &q1, &flip, sink.upcast_ref()]).map_err(|e| e.to_string())?;
                gst::Element::link_many([&tee, &q2, &conv, &i420, &vflip, &enc, &parse, &mux]).map_err(|e| e.to_string())?;
                mux.link(&file).map_err(|e| e.to_string())?;
                if r.audio {
                    let asrc = make("alsasrc")?;
                    let aconv = make("audioconvert")?;
                    let ares = make("audioresample")?;
                    let acaps = make("capsfilter")?;
                    acaps.set_property("caps", gst::Caps::builder("audio/x-raw").field("rate", 48000i32).field("channels", 1i32).build());
                    let aq = make("queue")?;
                    let aenc = make("fdkaacenc").or_else(|_| make("avenc_aac"))?;
                    pipe.add_many([&asrc, &aconv, &ares, &acaps, &aq, &aenc]).map_err(|e| e.to_string())?;
                    gst::Element::link_many([&asrc, &aconv, &ares, &acaps, &aq, &aenc, &mux]).map_err(|e| e.to_string())?;
                }
            } else {
                gst::Element::link_many([&src, &caps, &flip, sink.upcast_ref()]).map_err(|e| e.to_string())?;
            }
            pipe.set_state(gst::State::Playing).map_err(|e| format!("camera did not start: {e}"))?;
            Ok(Preview { pipe, recording, started: Instant::now() })
        }

        pub fn elapsed(&self) -> Duration {
            self.started.elapsed()
        }

        /// The first error on the bus, if any
        pub fn error(&self) -> Option<String> {
            let bus = self.pipe.bus()?;
            while let Some(msg) = bus.pop() {
                if let gst::MessageView::Error(e) = msg.view() {
                    return Some(format!("{} ({})", e.error(), e.debug().map(|d| d.to_string()).unwrap_or_default()));
                }
            }
            None
        }

        /// End the file cleanly (the muxer writes its index on EOS), then stop
        pub fn finish(self) {
            if self.recording {
                self.pipe.send_event(gst::event::Eos::new());
                if let Some(bus) = self.pipe.bus() {
                    let _ = bus.timed_pop_filtered(gst::ClockTime::from_seconds(5), &[gst::MessageType::Eos, gst::MessageType::Error]);
                }
            }
            let _ = self.pipe.set_state(gst::State::Null);
        }
    }

    impl Drop for Preview {
        fn drop(&mut self) {
            let _ = self.pipe.set_state(gst::State::Null);
        }
    }

    /// A video made of frames taken now and then, played at 30 a second
    pub struct Lapse {
        pipe: gst::Pipeline,
        src: gst_app::AppSrc,
        size: (u32, u32),
        pub frames: u64,
    }

    impl Lapse {
        /// `rot` clockwise, and left-right mirrored back when the frames are
        /// mirrored for the screen
        pub fn start(path: &Path, w: u32, h: u32, rot: u32, mirrored: bool) -> Result<Lapse, String> {
            let pipe = gst::Pipeline::new();
            let info = gstreamer_video::VideoInfo::builder(gstreamer_video::VideoFormat::Rgba, w, h).fps(gst::Fraction::new(30, 1)).build().map_err(|e| e.to_string())?;
            let src = gst_app::AppSrc::builder().caps(&info.to_caps().map_err(|e| e.to_string())?).format(gst::Format::Time).is_live(false).build();
            // the mirror of the screen first, then the turn
            let un = make("videoflip")?;
            un.set_property_from_str("method", preview_flip_method(rot, mirrored));
            let flip = make("videoflip")?;
            flip.set_property_from_str("method", flip_method(rot, false));
            let conv = make("videoconvert")?;
            let i420 = make("capsfilter")?;
            i420.set_property("caps", gst::Caps::builder("video/x-raw").field("format", "I420").build());
            let enc = make("openh264enc")?;
            enc.set_property("bitrate", 10_000_000u32);
            let (parse, mux, file) = (make("h264parse")?, make("mp4mux")?, make("filesink")?);
            file.set_property("location", path.to_string_lossy().to_string());
            let all = [src.upcast_ref(), &un, &conv, &i420, &flip, &enc, &parse, &mux, &file];
            pipe.add_many(all).map_err(|e| e.to_string())?;
            gst::Element::link_many(all).map_err(|e| e.to_string())?;
            pipe.set_state(gst::State::Playing).map_err(|e| e.to_string())?;
            Ok(Lapse { pipe, src, size: (w, h), frames: 0 })
        }

        pub fn push(&mut self, w: u32, h: u32, px: Vec<u8>) {
            // the encoder behind: this one is left out
            if (w, h) != self.size || self.src.current_level_bytes() > 12_000_000 {
                return;
            }
            let mut b = gst::Buffer::from_mut_slice(px);
            if let Some(b) = b.get_mut() {
                b.set_pts(gst::ClockTime::from_nseconds(self.frames * 1_000_000_000 / 30));
                b.set_duration(gst::ClockTime::from_nseconds(1_000_000_000 / 30));
            }
            if self.src.push_buffer(b).is_ok() {
                self.frames += 1;
            }
        }

        /// The file is whole when this comes back true
        pub fn finish(self) -> bool {
            let _ = self.src.end_of_stream();
            let end = self.pipe.bus().and_then(|b| b.timed_pop_filtered(gst::ClockTime::from_seconds(20), &[gst::MessageType::Eos, gst::MessageType::Error]));
            let ok = end.is_some_and(|m| matches!(m.view(), gst::MessageView::Eos(_)));
            let _ = self.pipe.set_state(gst::State::Null);
            ok && self.frames > 0
        }
    }

    /// One full-size frame, after `settle` frames for the exposure
    pub struct Still;

    impl Still {
        pub fn grab(cam: &CamInfo, settle: u32) -> Result<(u32, u32, Vec<u8>), String> {
            let mut got = None;
            Self::grab_each(cam, settle, Duration::from_secs(4), |w, h, px| {
                got = Some((w, h, px));
                false
            })?;
            got.ok_or_else(|| "no frame".into())
        }

        /// Every full-size frame after the first `settle`, until `each` says
        /// false or the time is up. An error only when there was none
        pub fn grab_each(cam: &CamInfo, settle: u32, most: Duration, mut each: impl FnMut(u32, u32, Vec<u8>) -> bool) -> Result<(), String> {
            if !media::gst_ready() {
                return Err("GStreamer not available".into());
            }
            let (mw, mh) = if cam.max.0 > 0 { cam.max } else { (1280, 960) };
            // the software ISP leaves a few columns out at the edge: try the
            // sensor's size less 8, then smaller steps
            let mut last_err = String::new();
            for (w, h) in [((mw - 8) & !3, mh & !1), ((mw - 16) & !3, (mh - 8) & !1), (mw / 2 & !3, mh / 2 & !1)] {
                match Self::try_size(cam, w, h, settle, most, &mut each) {
                    Ok(()) => return Ok(()),
                    Err(e) => last_err = e,
                }
            }
            Err(last_err)
        }

        fn try_size(cam: &CamInfo, w: u32, h: u32, settle: u32, most: Duration, each: &mut impl FnMut(u32, u32, Vec<u8>) -> bool) -> Result<(), String> {
            let pipe = gst::Pipeline::new();
            let src = source(cam)?;
            let caps = make("capsfilter")?;
            caps.set_property("caps", rgba_caps(w, h));
            let sink = gst_app::AppSink::builder().max_buffers(2).drop(true).sync(false).build();
            pipe.add_many([&src, &caps, sink.upcast_ref()]).map_err(|e| e.to_string())?;
            gst::Element::link_many([&src, &caps, sink.upcast_ref()]).map_err(|e| e.to_string())?;
            let stop = |p: &gst::Pipeline| {
                let _ = p.set_state(gst::State::Null);
            };
            if pipe.set_state(gst::State::Playing).is_err() {
                stop(&pipe);
                return Err(format!("{w}x{h}: did not start"));
            }
            let t0 = Instant::now();
            let mut n = 0;
            let mut given = false;
            let mut got = None;
            while t0.elapsed() < most {
                if let Some(bus) = pipe.bus() {
                    while let Some(msg) = bus.pop() {
                        if let gst::MessageView::Error(e) = msg.view() {
                            stop(&pipe);
                            return if given { Ok(()) } else { Err(format!("{w}x{h}: {}", e.error())) };
                        }
                    }
                }
                if let Some(s) = sink.try_pull_sample(gst::ClockTime::from_mseconds(200)) {
                    n += 1;
                    if n > settle {
                        let Some((w, h, px)) = media::sample_rgba(&s) else { continue };
                        drop(s);
                        given = true;
                        if !each(w, h, px) {
                            break;
                        }
                    } else {
                        got = Some(s);
                    }
                }
            }
            // too slow to settle in time: the last one there is
            let frame = if given { None } else { got.as_ref().and_then(media::sample_rgba) };
            drop(got);
            stop(&pipe);
            if let Some((w, h, px)) = frame {
                each(w, h, px);
                given = true;
            }
            if given { Ok(()) } else { Err(format!("{w}x{h}: no frame")) }
        }
    }
}
