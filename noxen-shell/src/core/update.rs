//! OTA v1: un manifest JSON per canale e un repository apk firmato.
//! Il manifest dice qual è l'ultima versione; l'installazione la fa apk
//! tramite l'helper privilegiato.

use serde::Deserialize;
use std::fs;

/// NOXEN OS updates come from Eyad Ayman's own repository (its GitHub Pages)
pub const DEFAULT_MANIFEST: &str = "https://eyad-ayman.github.io/noxen-os/ota/stable/manifest.json";

#[derive(Deserialize, Debug, Clone)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    /// Bytes of the packages together, and the day it came out
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub date: String,
    /// Modelli supportati da questa release (compatible del device tree). Vuoto = tutti
    #[serde(default)]
    pub devices: Vec<String>,
    /// Versions and notes of the NOXEN apps in this release (apps.json)
    #[serde(default)]
    pub apps: serde_json::Value,
    /// "apps": this release only brings new versions of NOXEN apps. The
    /// phone shows them one by one in the Store (no "System update"), and
    /// after installing only the interface starts again, not the phone
    #[serde(default)]
    pub kind: String,
    /// NOXEN numbers (Settings > About) this release is for. Empty = everyone
    #[serde(default)]
    pub only: Vec<String>,
    /// The build's number: a newer build of the same version is an update too
    /// (test builds). 0 = not said
    #[serde(default)]
    pub build: u32,
}

/// Which build this is (tools/share/number.sh), from /usr/share/noxen/build
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Build {
    pub number: u32,
    /// "official", "test", "own", "dev"; empty when the system does not say
    pub kind: String,
    pub date: String,
    pub serial: String,
}

pub fn build() -> &'static Build {
    static B: std::sync::OnceLock<Build> = std::sync::OnceLock::new();
    B.get_or_init(|| build_of(&fs::read_to_string("/usr/share/noxen/build").unwrap_or_default()))
}

fn build_of(t: &str) -> Build {
    let v = |k: &str| t.lines().find_map(|l| l.trim().split_once('=').filter(|(a, _)| *a == k)).map(|(_, v)| v.chars().take(48).collect::<String>()).unwrap_or_default();
    Build { number: v("number").parse().unwrap_or(0), kind: v("kind"), date: v("date"), serial: v("serial") }
}

impl Build {
    pub fn kind_name(&self) -> &'static str {
        match self.kind.as_str() {
            "official" => "Official",
            "test" => "Test",
            "own" => "Private",
            "dev" => "Unfinished",
            _ => "Not reported",
        }
    }

    /// What may be expected of it, in a line
    pub fn kind_says(&self) -> &'static str {
        match self.kind.as_str() {
            "official" => "Tested, for everybody",
            "test" => "Being tried out: things may still go wrong",
            "own" => "Made for this tablet, not to be shared",
            "dev" => "Made while working on it",
            _ => "",
        }
    }
}

/// Is what the manifest offers newer than this system?
pub fn newer(m: &Manifest, version: &str) -> bool {
    is_newer(&m.version, version) || (m.build > build().number && build().number > 0 && !is_newer(version, &m.version))
}

/// The tablet's own number, the same after every reset and in the recovery:
/// made from the number burned into its storage chip, which cannot be read
/// back out of it. XXXX-XXXX-XXXX, empty where there is no such chip
pub fn number() -> &'static str {
    static N: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    N.get_or_init(|| {
        let read = |i: u8, f: &str| fs::read_to_string(format!("/sys/block/mmcblk{i}/device/{f}")).unwrap_or_default().trim().to_string();
        (0..3).find(|i| read(*i, "type") == "MMC").map(|i| number_of(&read(i, "cid"))).unwrap_or_default()
    })
}

/// The last two digits of the chip's number are a check sum some kernels
/// leave empty: not counted
#[cfg(feature = "native")]
fn number_of(cid: &str) -> String {
    use sha2::Digest;
    if cid.len() != 32 {
        return String::new();
    }
    let hex: String = sha2::Sha256::digest(format!("noxen-id:{}", &cid[..30])).iter().take(6).map(|b| format!("{b:02X}")).collect();
    format!("{}-{}-{}", &hex[..4], &hex[4..8], &hex[8..])
}
#[cfg(not(feature = "native"))]
fn number_of(_: &str) -> String {
    String::new()
}

fn plain_number(n: &str) -> String {
    n.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_uppercase()
}

fn chosen(only: &[String], me: &str) -> bool {
    only.is_empty() || (!me.is_empty() && only.iter().any(|n| plain_number(n) == plain_number(me)))
}

#[derive(Deserialize)]
struct Config {
    manifest: String,
}

/// "stable" (everyone) or "test" (new builds, tried first): /etc/noxen/channel
pub fn channel() -> String {
    match fs::read_to_string("/etc/noxen/channel").map(|s| s.trim().to_string()) {
        Ok(c) if c == "test" => c,
        _ => "stable".into(),
    }
}

pub fn manifest_url() -> String {
    fs::read_to_string("/etc/noxen/update.json")
        .ok()
        .and_then(|s| serde_json::from_str::<Config>(&s).ok())
        .map(|c| c.manifest)
        .unwrap_or_else(|| DEFAULT_MANIFEST.replace("/ota/stable/", &format!("/ota/{}/", channel())))
}

#[cfg(not(feature = "native"))]
pub fn fetch(_url: &str) -> Result<Manifest, String> {
    Err("offline".into())
}

#[cfg(feature = "native")]
pub fn fetch(url: &str) -> Result<Manifest, String> {
    ureq::get(url)
        .timeout(std::time::Duration::from_secs(15))
        .call()
        .map_err(|e| e.to_string())?
        .into_json::<Manifest>()
        .map_err(|e| e.to_string())
}

fn parts(v: &str) -> Vec<u64> {
    v.trim_start_matches('v')
        .split(|c: char| c == '.' || c == '-')
        .map(|p| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0))
        .collect()
}

/// true se `remote` è più recente di `local`
pub fn is_newer(remote: &str, local: &str) -> bool {
    let (r, l) = (parts(remote), parts(local));
    for i in 0..r.len().max(l.len()) {
        let (a, b) = (*r.get(i).unwrap_or(&0), *l.get(i).unwrap_or(&0));
        if a != b {
            return a > b;
        }
    }
    false
}

/// Il telefono è tra quelli supportati dal manifest?
pub fn supports_device(m: &Manifest) -> bool {
    if !chosen(&m.only, number()) {
        return false;
    }
    if m.devices.is_empty() {
        return true;
    }
    let compat = fs::read("/proc/device-tree/compatible").unwrap_or_default();
    let list: Vec<String> = compat
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).to_string())
        .collect();
    // Sul PC non c'è device tree: lasciamo passare
    list.is_empty() || m.devices.iter().any(|d| list.contains(d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        let b = build_of("number=12\nkind=test\nversion=1.0.0\ndate=2026-12-26\nserial=NX-1.0.0-T-0012-261226-AB12\n");
        assert_eq!((b.number, b.kind_name(), b.serial.as_str()), (12, "Test", "NX-1.0.0-T-0012-261226-AB12"));
        assert_eq!(build_of("").kind_name(), "Not reported");
        assert!(is_newer("0.1.1", "0.1.0"));
        assert!(is_newer("0.2", "0.1.9"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.1.1"));
        assert!(!is_newer("0.1", "0.1.0"));
    }

    #[test]
    fn manifest_parse() {
        let m: Manifest = serde_json::from_str(r#"{"version":"0.1.1","notes":"Fix","devices":[]}"#).unwrap();
        assert_eq!(m.version, "0.1.1");
        assert!(supports_device(&m));
        let m: Manifest = serde_json::from_str(r#"{"version":"0.1.1","only":["FFFF-FFFF-FFFF"]}"#).unwrap();
        assert!(!supports_device(&m));
    }

    #[test]
    fn chosen_tablets() {
        let me = "12AB-34CD-56EF";
        assert!(chosen(&[], me) && chosen(&[], ""));
        assert!(chosen(&["12ab34cd56ef".into()], me));
        assert!(chosen(&["0000-0000-0000".into(), me.into()], me));
        assert!(!chosen(&["0000-0000-0000".into()], me));
        assert!(!chosen(&["".into()], ""));
    }

    #[cfg(feature = "native")]
    #[test]
    fn number_from_the_chip() {
        let a = number_of("150100424a4e42345207f16a3c2be1ab");
        assert_eq!(a, number_of("150100424a4e42345207f16a3c2be100"));
        assert_ne!(a, number_of("150100424a4e42345207f16a3c2be2ab"));
        assert_eq!((a.len(), number_of("").as_str()), (14, ""));
    }
}
