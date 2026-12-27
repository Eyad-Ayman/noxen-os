//! Miracast (Wi-Fi Display): what a Windows PC or an Android phone says to a
//! wireless display once the radio part (system/noxen-miracast) has joined
//! them. A conversation in RTSP where each side asks the other, then an MPEG
//! transport stream in RTP packets: H.264 to the decoder the other sources
//! use, plain sound to aplay.

use std::collections::HashMap;

/// Where the pictures come in
pub const PORT: u16 = 16384;

/// What this display can do, for the names the other side asks about. Sizes:
/// 640x480, 1280x720 at 30 and 60, and 1920x1080 at 30, or at 60 where the video
/// chip decodes. The source takes the biggest it is told of. Sound uncompressed,
/// which every source has
fn able(name: &str, most: Most) -> Option<String> {
    Some(match name {
        "wfd_video_formats" => format!(
            "{} 00000000 00000000 00 0000 0000 00 none none",
            match most {
                Most::Hd60 => "30 00 01 04 00000061",
                Most::Full30 => "30 00 01 04 000000E1",
                // level 4.2. Windows takes 1080p at 30 when it is offered too
                Most::Full60 => "40 00 01 10 00000141",
            }
        ),
        "wfd_audio_codecs" => "LPCM 00000002 00".into(),
        "wfd_client_rtp_ports" => format!("RTP/AVP/UDP;unicast {PORT} 0 mode=play"),
        "wfd_connector_type" => "05".into(),
        "wfd_content_protection" | "wfd_3d_video_formats" | "wfd_3d_formats" | "wfd_display_edid" | "wfd_coupled_sink" | "wfd_uibc_capability" | "wfd_standby_resume_capability" | "wfd_I2C" => "none".into(),
        _ => return None,
    })
}

/// The biggest picture to ask for
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Most {
    #[default]
    Hd60,
    Full30,
    Full60,
}

#[derive(Debug, PartialEq)]
pub struct Msg {
    first: String,
    head: HashMap<String, String>,
    body: String,
}

/// The first whole message in `b`, taken out of it
pub fn message(b: &mut Vec<u8>) -> Option<Msg> {
    let end = b.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
    let t = String::from_utf8_lossy(&b[..end]).into_owned();
    let mut l = t.lines().skip_while(|l| l.is_empty());
    let first = l.next().unwrap_or_default().to_string();
    let head: HashMap<String, String> = l.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string())).collect();
    let n = head.get("content-length").and_then(|n| n.parse::<usize>().ok()).unwrap_or(0).min(64 * 1024);
    if b.len() < end + n {
        return None;
    }
    let body = String::from_utf8_lossy(&b[end..end + n]).into_owned();
    b.drain(..end + n);
    Some(Msg { first, head, body })
}

#[derive(Default)]
pub struct Talk {
    seq: u32,
    url: String,
    session: String,
    pub most: Most,
    /// what our last question was, by its number
    asked: HashMap<u32, &'static str>,
}

#[derive(Debug, PartialEq)]
pub enum Now {
    Go,
    Playing,
    End,
}

impl Talk {
    fn ask(&mut self, what: &'static str, to: &str, more: &str, body: &str) -> String {
        self.seq += 1;
        self.asked.insert(self.seq, what);
        let len = if body.is_empty() { String::new() } else { format!("Content-Type: text/parameters\r\nContent-Length: {}\r\n", body.len()) };
        format!("{what} {to} RTSP/1.0\r\nCSeq: {}\r\n{more}{len}\r\n{body}", self.seq)
    }

    fn session(&self) -> String {
        format!("Session: {}\r\n", self.session)
    }

    /// A message of the other side: what to send back, and where we are
    pub fn hear(&mut self, m: &Msg) -> (String, Now) {
        let mut out = String::new();
        let mut now = Now::Go;
        let seq = m.head.get("cseq").cloned().unwrap_or_default();
        let ok = |more: &str, body: &str| {
            let len = if body.is_empty() { String::new() } else { format!("Content-Type: text/parameters\r\nContent-Length: {}\r\n", body.len()) };
            format!("RTSP/1.0 200 OK\r\nCSeq: {seq}\r\n{more}{len}\r\n{body}")
        };
        if let Some(code) = m.first.strip_prefix("RTSP/1.0 ") {
            // an answer to us
            let what = seq.parse().ok().and_then(|n: u32| self.asked.remove(&n)).unwrap_or_default();
            if !code.starts_with("200") {
                // a refused "whole picture, please" or "are you there" is no end
                return (out, if matches!(what, "SETUP" | "PLAY") { Now::End } else { Now::Go });
            }
            match what {
                "SETUP" => {
                    self.session = m.head.get("session").map(|s| s.split(';').next().unwrap_or_default().trim().to_string()).unwrap_or_default();
                    let s = self.session();
                    out = self.ask("PLAY", &self.url.clone(), &s, "");
                }
                "PLAY" => now = Now::Playing,
                "TEARDOWN" => now = Now::End,
                _ => {}
            }
            return (out, now);
        }
        match m.first.split(' ').next().unwrap_or_default() {
            "OPTIONS" => {
                out = ok("Public: org.wfa.wfd1.0, SET_PARAMETER, GET_PARAMETER\r\n", "");
                if self.seq == 0 {
                    out += &self.ask("OPTIONS", "*", "Require: org.wfa.wfd1.0\r\n", "");
                }
            }
            "GET_PARAMETER" => {
                // empty: "are you still there"
                let body: String = m.body.lines().map(str::trim).filter_map(|l| able(l, self.most).map(|v| format!("{l}: {v}\r\n"))).collect();
                out = ok("", &body);
            }
            "SET_PARAMETER" => {
                let v = |k: &str| m.body.lines().find_map(|l| l.split_once(':').filter(|(a, _)| a.trim() == k).map(|(_, v)| v.trim().to_string()));
                if let Some(u) = v("wfd_presentation_URL") {
                    self.url = u.split_whitespace().next().unwrap_or_default().to_string();
                }
                out = ok("", "");
                match v("wfd_trigger_method").as_deref() {
                    Some("SETUP") => out += &self.ask("SETUP", &self.url.clone(), &format!("Transport: RTP/AVP/UDP;unicast;client_port={PORT}\r\n"), ""),
                    Some("PLAY") => {
                        let s = self.session();
                        out += &self.ask("PLAY", &self.url.clone(), &s, "");
                    }
                    Some("PAUSE") => {
                        let s = self.session();
                        out += &self.ask("PAUSE", &self.url.clone(), &s, "");
                    }
                    Some("TEARDOWN") => {
                        out += &self.bye();
                        now = Now::End;
                    }
                    _ => {}
                }
            }
            "TEARDOWN" => {
                out = ok("", "");
                now = Now::End;
            }
            _ => out = format!("RTSP/1.0 405 Method Not Allowed\r\nCSeq: {seq}\r\n\r\n"),
        }
        (out, now)
    }

    /// A packet was lost: a whole picture at once, not a smeared one until the next
    pub fn whole(&mut self) -> String {
        let s = self.session();
        self.ask("SET_PARAMETER", "rtsp://localhost/wfd1.0", &s, "wfd_idr_request\r\n")
    }

    pub fn bye(&mut self) -> String {
        if self.session.is_empty() {
            return String::new();
        }
        let s = self.session();
        self.ask("TEARDOWN", &self.url.clone(), &s, "")
    }
}

#[derive(Debug, PartialEq)]
pub enum Piece {
    /// One picture, H.264 with start codes
    Video(Vec<u8>),
    /// 48000 a second, two channels, 16 bit, high byte first
    Sound(Vec<u8>),
}

/// The transport stream back into pictures and sound
#[derive(Default)]
pub struct Stream {
    next: Option<u16>,
    map: Option<u16>,
    video: Option<u16>,
    sound: Option<u16>,
    v: Vec<u8>,
    s: Vec<u8>,
    /// packets were lost since it was last looked at
    pub lost: bool,
}

/// The data of a PES packet, without its head
fn pes(b: &[u8]) -> Option<&[u8]> {
    if b.len() < 9 || b[..3] != [0, 0, 1] {
        return None;
    }
    let n = u16::from_be_bytes([b[4], b[5]]) as usize;
    // 0: until the next one begins
    let end = if n == 0 { b.len() } else { (6 + n).min(b.len()) };
    b.get(9 + b[8] as usize..end)
}

impl Stream {
    pub fn packet(&mut self, p: &[u8], out: &mut Vec<Piece>) {
        // RTP: its head, the list of sources, the extension, the padding
        if p.len() < 12 || p[0] >> 6 != 2 {
            return;
        }
        let seq = u16::from_be_bytes([p[2], p[3]]);
        if let Some(n) = self.next {
            let ahead = seq.wrapping_sub(n);
            if ahead > 0x8000 {
                return; // late or twice
            }
            self.lost |= ahead != 0;
        }
        self.next = Some(seq.wrapping_add(1));
        let mut at = 12 + (p[0] & 15) as usize * 4;
        if p[0] & 16 != 0 {
            let Some(l) = p.get(at + 2..at + 4) else { return };
            at += 4 + u16::from_be_bytes([l[0], l[1]]) as usize * 4;
        }
        for t in p.get(at..).unwrap_or_default().chunks_exact(188) {
            self.ts(t, out);
        }
    }

    fn ts(&mut self, t: &[u8], out: &mut Vec<Piece>) {
        if t[0] != 0x47 || t[1] & 0x80 != 0 {
            return;
        }
        let (start, pid) = (t[1] & 0x40 != 0, u16::from_be_bytes([t[1] & 0x1f, t[2]]));
        let at = match t[3] >> 4 & 3 {
            1 => 4,
            3 => 5 + t[4] as usize,
            _ => return,
        };
        let Some(d) = t.get(at..).filter(|d| !d.is_empty()) else { return };
        if pid == 0 || Some(pid) == self.map {
            if start {
                if let Some(d) = d.get(1 + d[0] as usize..) {
                    self.table(pid == 0, d);
                }
            }
        } else if Some(pid) == self.video {
            if start {
                self.picture(out);
            }
            if self.v.len() < 4 << 20 {
                self.v.extend_from_slice(d);
            }
            // its length is known, or this packet was filled up because there
            // was no more: no wait for the next one to begin
            if whole(&self.v) || (t[3] & 0x20 != 0 && (t[4] == 0 || t[5] == 0)) {
                self.picture(out);
            }
        } else if Some(pid) == self.sound {
            if start {
                self.noise(out);
            }
            if self.s.len() < 1 << 20 {
                self.s.extend_from_slice(d);
            }
            if whole(&self.s) {
                self.noise(out);
            }
        }
    }

    fn picture(&mut self, out: &mut Vec<Piece>) {
        let v = std::mem::take(&mut self.v);
        if let Some(d) = pes(&v).filter(|d| !d.is_empty()) {
            out.push(Piece::Video(d.to_vec()));
        }
    }

    fn noise(&mut self, out: &mut Vec<Piece>) {
        let s = std::mem::take(&mut self.s);
        // four bytes say how it is packed
        if let Some(d) = pes(&s).and_then(|d| d.get(4..)).filter(|d| !d.is_empty()) {
            out.push(Piece::Sound(d[..d.len() & !3].to_vec()));
        }
    }

    /// The table of tables, or the one of the film: which number is what
    fn table(&mut self, first: bool, d: &[u8]) {
        if d.len() < 12 {
            return;
        }
        let end = (3 + (u16::from_be_bytes([d[1], d[2]]) & 0xfff) as usize).min(d.len()).saturating_sub(4);
        let pid = |a: u8, b: u8| u16::from_be_bytes([a & 0x1f, b]);
        if first {
            let mut i = 8;
            while i + 4 <= end {
                if (d[i], d[i + 1]) != (0, 0) {
                    self.map = Some(pid(d[i + 2], d[i + 3]));
                }
                i += 4;
            }
            return;
        }
        let mut i = 12 + (u16::from_be_bytes([d[10], d[11]]) & 0xfff) as usize;
        while i + 5 <= end {
            match d[i] {
                0x1b => self.video = Some(pid(d[i + 1], d[i + 2])),
                0x83 => self.sound = Some(pid(d[i + 1], d[i + 2])),
                _ => {}
            }
            i += 5 + (u16::from_be_bytes([d[i + 3], d[i + 4]]) & 0xfff) as usize;
        }
    }
}

fn whole(b: &[u8]) -> bool {
    b.len() > 6 && (b[4], b[5]) != (0, 0) && b.len() >= 6 + u16::from_be_bytes([b[4], b[5]]) as usize
}

/// Talks to the source at `ip` until it stops or `on` says no. `show` gets
/// the pictures, `sound` the sound. Err: why it never came to a picture
#[cfg(feature = "native")]
pub fn watch(ip: &str, most: Most, on: &dyn Fn() -> bool, playing: &dyn Fn(), show: &mut dyn FnMut(Vec<u8>) -> bool, sound: &mut dyn FnMut(Vec<u8>)) -> Result<(), String> {
    use std::io::{ErrorKind, Read, Write};
    use std::net::{TcpStream, UdpSocket};
    use std::time::{Duration, Instant};
    // "address" or "address:port"
    let addr: std::net::SocketAddr = ip.parse().or_else(|_| format!("{ip}:7236").parse()).map_err(|_| format!("address {ip}"))?;
    // pictures may come before the last answer does
    let udp = UdpSocket::bind(("0.0.0.0", PORT)).map_err(|e| e.to_string())?;
    #[cfg(target_os = "linux")]
    unsafe {
        use std::os::fd::AsRawFd;
        // a whole picture comes in one burst
        let n: libc::c_int = 2 << 20;
        libc::setsockopt(udp.as_raw_fd(), libc::SOL_SOCKET, libc::SO_RCVBUF, &n as *const _ as *const _, 4);
    }
    let _ = udp.set_read_timeout(Some(Duration::from_millis(20)));
    // the source opens its door a moment after the radio is there
    let t0 = Instant::now();
    let mut tcp = loop {
        match TcpStream::connect_timeout(&addr, Duration::from_secs(2)) {
            Ok(c) => break c,
            Err(e) if t0.elapsed().as_secs() > 20 || !on() => return Err(format!("no answer: {e}")),
            Err(_) => std::thread::sleep(Duration::from_millis(300)),
        }
    };
    let _ = tcp.set_nodelay(true);
    let _ = tcp.set_nonblocking(true);
    let (mut talk, mut stream) = (Talk { most, ..Default::default() }, Stream::default());
    let (mut b, mut p, mut out) = (Vec::new(), vec![0u8; 65536], Vec::new());
    let (mut started, mut heard, mut asked) = (false, Instant::now(), Instant::now());
    let send = |tcp: &mut TcpStream, t: &str| -> bool {
        let _ = tcp.set_nonblocking(false);
        let r = tcp.set_write_timeout(Some(Duration::from_secs(2))).and_then(|_| tcp.write_all(t.as_bytes())).is_ok();
        let _ = tcp.set_nonblocking(true);
        r
    };
    loop {
        if !on() {
            let bye = talk.bye();
            send(&mut tcp, &bye);
            return Ok(());
        }
        let mut c = [0u8; 4096];
        match tcp.read(&mut c) {
            Ok(0) => return if started { Ok(()) } else { Err("it hung up".into()) },
            Ok(n) => {
                b.extend_from_slice(&c[..n]);
                heard = Instant::now();
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
            Err(e) => return if started { Ok(()) } else { Err(e.to_string()) },
        }
        while let Some(m) = message(&mut b) {
            if std::env::var_os("NOXEN_WL_DEBUG").is_some() {
                eprintln!("wfd: < {} | {}", m.first, m.body.replace("\r\n", " | "));
            }
            let (answer, now) = talk.hear(&m);
            if !answer.is_empty() && !send(&mut tcp, &answer) {
                return Err("it hung up".into());
            }
            match now {
                Now::Playing if !started => {
                    started = true;
                    eprintln!("wfd: playing");
                    playing();
                }
                Now::End => return if started { Ok(()) } else { Err("it changed its mind".into()) },
                _ => {}
            }
        }
        if !started && heard.elapsed().as_secs() > 15 {
            return Err("it went silent".into());
        }
        // what waits, then the conversation again
        for _ in 0..64 {
            let Ok((n, from)) = udp.recv_from(&mut p) else { break };
            if from.ip() != addr.ip() {
                continue;
            }
            heard = Instant::now();
            stream.packet(&p[..n], &mut out);
            for x in out.drain(..) {
                match x {
                    // false: begin again with a whole one
                    Piece::Video(v) => stream.lost |= !show(v),
                    Piece::Sound(s) => sound(s),
                }
            }
        }
        if stream.lost && started && asked.elapsed().as_millis() > 700 {
            stream.lost = false;
            asked = Instant::now();
            let t = talk.whole();
            send(&mut tcp, &t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(t: &str) -> Msg {
        let mut b = t.as_bytes().to_vec();
        let x = message(&mut b).unwrap();
        assert!(b.is_empty());
        x
    }

    #[test]
    fn the_whole_conversation() {
        let mut t = Talk::default();
        let (a, _) = t.hear(&m("OPTIONS * RTSP/1.0\r\nCSeq: 1\r\nRequire: org.wfa.wfd1.0\r\n\r\n"));
        assert!(a.starts_with("RTSP/1.0 200 OK\r\nCSeq: 1\r\nPublic: org.wfa.wfd1.0") && a.contains("OPTIONS * RTSP/1.0\r\nCSeq: 1\r\nRequire"));
        t.hear(&m("RTSP/1.0 200 OK\r\nCSeq: 1\r\nPublic: org.wfa.wfd1.0, SETUP\r\n\r\n"));
        assert!(able("wfd_video_formats", Most::Full30).unwrap().contains(" 000000E1 ") && able("wfd_video_formats", Most::Full60).unwrap().starts_with("40 00 01 10 00000141 "));
        let q = "wfd_video_formats\r\nwfd_audio_codecs\r\nwfd_client_rtp_ports\r\nmicrosoft_cursor\r\n";
        let (a, _) = t.hear(&m(&format!("GET_PARAMETER rtsp://localhost/wfd1.0 RTSP/1.0\r\nCSeq: 2\r\nContent-Type: text/parameters\r\nContent-Length: {}\r\n\r\n{q}", q.len())));
        let back = m(&a);
        assert!(back.body.contains("wfd_audio_codecs: LPCM 00000002 00\r\n") && back.body.contains("16384 0 mode=play") && !back.body.contains("microsoft"));
        let set = |s: &str| m(&format!("SET_PARAMETER rtsp://localhost/wfd1.0 RTSP/1.0\r\nCSeq: 3\r\nContent-Length: {}\r\n\r\n{s}", s.len()));
        t.hear(&set("wfd_presentation_URL: rtsp://10.0.0.1/wfd1.0/streamid=0 none\r\n"));
        let (a, _) = t.hear(&set("wfd_trigger_method: SETUP\r\n"));
        assert!(a.contains("SETUP rtsp://10.0.0.1/wfd1.0/streamid=0 RTSP/1.0\r\nCSeq: 2\r\nTransport: RTP/AVP/UDP;unicast;client_port=16384\r\n"), "{a}");
        let (a, _) = t.hear(&m("RTSP/1.0 200 OK\r\nCSeq: 2\r\nSession: 6B8B4567;timeout=30\r\n\r\n"));
        assert!(a.starts_with("PLAY rtsp://10.0.0.1") && a.contains("Session: 6B8B4567\r\n"));
        assert_eq!(t.hear(&m("RTSP/1.0 200 OK\r\nCSeq: 3\r\n\r\n")).1, Now::Playing);
        // still there? yes, and nothing more
        assert_eq!(t.hear(&m("GET_PARAMETER rtsp://localhost/wfd1.0 RTSP/1.0\r\nCSeq: 9\r\n\r\n")), ("RTSP/1.0 200 OK\r\nCSeq: 9\r\n\r\n".into(), Now::Go));
        // the source can't make a whole picture on demand: no reason to stop
        t.whole();
        assert_eq!(t.hear(&m("RTSP/1.0 451 Parameter Not Understood\r\nCSeq: 4\r\n\r\n")).1, Now::Go);
        let (a, now) = t.hear(&set("wfd_trigger_method: TEARDOWN\r\n"));
        assert!(a.contains("TEARDOWN rtsp") && now == Now::End);
    }

    #[test]
    fn half_a_message_waits() {
        let mut b = b"SET_PARAMETER x RTSP/1.0\r\nCSeq: 1\r\nContent-Length: 5\r\n\r\nabc".to_vec();
        assert_eq!(message(&mut b), None);
        b.extend(b"deOPTIONS");
        assert_eq!(message(&mut b).unwrap().body, "abcde");
        assert_eq!(b, b"OPTIONS");
    }

    fn ts(pid: u16, start: bool, data: &[u8]) -> Vec<u8> {
        let mut t = vec![0x47, (pid >> 8) as u8 | if start { 0x40 } else { 0 }, pid as u8];
        let room = 184 - data.len();
        if room == 0 {
            t.push(0x10);
        } else {
            t.extend([0x30, room as u8 - 1]);
            if room > 1 {
                t.push(0);
                t.extend(vec![0xff; room - 2]);
            }
        }
        t.extend(data);
        assert_eq!(t.len(), 188);
        t
    }

    fn rtp(seq: u16, t: &[Vec<u8>]) -> Vec<u8> {
        let mut p = vec![0x80, 33];
        p.extend(seq.to_be_bytes());
        p.extend([0; 8]);
        p.extend(t.concat());
        p
    }

    #[test]
    fn pictures_and_sound_out_of_the_stream() {
        let pat = [0, 0, 0xb0, 13, 0, 1, 0xc1, 0, 0, 0, 1, 0xe1, 0x00, 0, 0, 0, 0];
        let pmt = [0, 2, 0xb0, 23, 0, 1, 0xc1, 0, 0, 0xf0, 0x11, 0xf0, 0, 0x1b, 0xf0, 0x11, 0xf0, 0, 0x83, 0xf1, 0x00, 0xf0, 0, 0, 0, 0, 0];
        let head = |id: u8, n: usize| [vec![0, 0, 1, id], ((n + 3) as u16).to_be_bytes().to_vec(), vec![0x80, 0, 0]].concat();
        let film: Vec<u8> = (0..300).map(|i| i as u8).collect();
        let v = [head(0xe0, 300), film.clone()].concat();
        let noise = [vec![0xa0, 6, 0, 9], vec![1, 2, 3, 4, 5, 6, 7, 8]].concat();
        let a = [head(0xbd, 12), noise].concat();
        let (mut s, mut out) = (Stream::default(), Vec::new());
        s.packet(&rtp(65535, &[ts(0, true, &pat), ts(0x100, true, &pmt), ts(0x1011, true, &v[..184])]), &mut out);
        assert!(out.is_empty());
        s.packet(&rtp(0, &[ts(0x1011, false, &v[184..]), ts(0x1100, true, &a)]), &mut out);
        assert_eq!(out, [Piece::Video(film.clone()), Piece::Sound(vec![1, 2, 3, 4, 5, 6, 7, 8])]);
        assert!(!s.lost);
        // one of no said length ends with a packet that had to be filled up, or
        // where the next begins; a lost packet is noticed
        out.clear();
        let open = [vec![0, 0, 1, 0xe0, 0, 0, 0x80, 0, 0], vec![7; 50]].concat();
        s.packet(&rtp(5, &[ts(0x1011, true, &open)]), &mut out);
        assert!(s.lost && out == [Piece::Video(vec![7; 50])]);
        out.clear();
        let full = [vec![0, 0, 1, 0xe0, 0, 0, 0x80, 0, 0], vec![7; 175]].concat();
        s.packet(&rtp(6, &[ts(0x1011, true, &full)]), &mut out);
        assert!(out.is_empty());
        s.packet(&rtp(7, &[ts(0x1011, true, &open)]), &mut out);
        assert_eq!(out, [Piece::Video(vec![7; 175]), Piece::Video(vec![7; 50])]);
        // the same packet again, and nonsense
        out.clear();
        s.packet(&rtp(7, &[ts(0x1011, true, &open)]), &mut out);
        for n in [0, 1, 11, 12, 100] {
            s.packet(&vec![0x9f; n], &mut out);
        }
        assert!(out.is_empty());
    }
}
