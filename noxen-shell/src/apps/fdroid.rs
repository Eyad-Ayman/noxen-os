//! Every Android app of F-Droid, read from its own index on the tablet: about
//! 9 MB fetched once a day at most, read as a stream (never whole in memory)
//! and kept as a small list of what the Store shows. Only builds that run on
//! this processor.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

pub const INDEX: &str = "https://f-droid.org/repo/index-v1.jar";
const REPO: &str = "https://f-droid.org/repo";
/// The newest Android the apps are asked to run on
const MAX_SDK: i64 = 35;

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct App {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub category: String,
    pub version: String,
    /// versionCode of `apk` (updates: newer than the installed one)
    pub code: u64,
    pub size: u64,
    pub apk: String,
    pub sha256: String,
    pub icon: String,
    pub description: String,
    pub author: String,
    pub license: String,
    pub shots: Vec<String>,
    /// last change, in days since 1970
    pub day: u32,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Catalog {
    pub apps: Vec<App>,
}

// ---- the index as F-Droid writes it: only the fields used here ----

#[derive(Deserialize)]
struct Index {
    #[serde(default)]
    apps: Vec<IxApp>,
    #[serde(default)]
    packages: HashMap<String, Vec<IxPkg>>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct IxApp {
    package_name: String,
    name: Option<String>,
    summary: Option<String>,
    description: Option<String>,
    categories: Vec<String>,
    icon: Option<String>,
    author_name: Option<String>,
    license: Option<String>,
    last_updated: i64,
    localized: Langs,
}

/// The languages NOXEN OS speaks; the others are skipped while reading
#[derive(Deserialize, Default)]
#[serde(default)]
struct Langs {
    #[serde(rename = "en-US")]
    en: Option<Loc>,
    ar: Option<Loc>,
    #[serde(rename = "hu-HU")]
    hu: Option<Loc>,
    #[serde(rename = "it-IT")]
    it: Option<Loc>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Loc {
    name: Option<String>,
    summary: Option<String>,
    description: Option<String>,
    icon: Option<String>,
    phone_screenshots: Vec<String>,
    ten_inch_screenshots: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct IxPkg {
    version_code: i64,
    version_name: String,
    min_sdk_version: i64,
    nativecode: Vec<String>,
    size: u64,
    hash: String,
    hash_type: String,
    apk_name: String,
}

/// Descriptions are HTML: plain text, paragraphs kept
pub fn plain(t: &str, limit: usize) -> String {
    let mut out = String::with_capacity(t.len().min(limit * 2));
    let mut rest = t;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let Some(e) = rest[i..].find('>') else {
            rest = &rest[i..];
            break;
        };
        let tag = rest[i + 1..i + e].trim_matches('/').trim().to_lowercase();
        match tag.split_whitespace().next().unwrap_or("") {
            "br" | "p" | "ul" | "ol" | "h1" | "h2" | "h3" => out.push('\n'),
            "li" if !rest[i..].starts_with("</") => out.push_str("\n• "),
            _ => {}
        }
        rest = &rest[i + e + 1..];
    }
    out.push_str(rest);
    for (a, b) in [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&nbsp;", " "), ("&amp;", "&")] {
        out = out.replace(a, b);
    }
    while out.contains("\n\n\n") {
        out = out.replace("\n\n\n", "\n\n");
    }
    let out = out.trim();
    if out.chars().count() <= limit {
        return out.to_string();
    }
    let cut: String = out.chars().take(limit).collect();
    format!("{}…", cut.rsplit_once(' ').map(|c| c.0).unwrap_or(&cut))
}

/// Does this build run here
fn fits(p: &IxPkg) -> bool {
    let here = if cfg!(target_arch = "arm") { "armeabi-v7a" } else { "arm64-v8a" };
    (p.nativecode.is_empty() || p.nativecode.iter().any(|n| n == here)) && p.min_sdk_version <= MAX_SDK && p.hash_type == "sha256" && !p.apk_name.contains('/')
}

/// The index to the Store's list, for one language ("ar", "hu", "it", else
/// English)
fn build(ix: Index, lang: &str) -> Catalog {
    let mut packages = ix.packages;
    let mut apps = Vec::with_capacity(ix.apps.len());
    for a in ix.apps {
        // the name becomes a folder and an address: nothing odd in it
        if !crate::art::valid(&a.package_name) {
            continue;
        }
        let Some(p) = packages.remove(&a.package_name).and_then(|v| v.into_iter().filter(fits).max_by_key(|p| p.version_code)) else { continue };
        let l = a.localized;
        let mine = match lang {
            "ar" => l.ar,
            "hu" => l.hu,
            "it" => l.it,
            _ => None,
        }
        .unwrap_or_default();
        let en = l.en.unwrap_or_default();
        let pick = |a: Option<String>, b: Option<String>, c: Option<String>| [a, b, c].into_iter().flatten().map(|t| t.trim().to_string()).find(|t| !t.is_empty()).unwrap_or_default();
        let id = a.package_name;
        let icon = match (&en.icon, &a.icon) {
            (Some(i), _) if !i.is_empty() => format!("{REPO}/{id}/en-US/{i}"),
            (_, Some(i)) if !i.is_empty() => format!("{REPO}/icons-640/{i}"),
            _ => String::new(),
        };
        // pictures made on a tablet first
        let (kind, names) = if en.ten_inch_screenshots.is_empty() { ("phoneScreenshots", &en.phone_screenshots) } else { ("tenInchScreenshots", &en.ten_inch_screenshots) };
        let shots = names.iter().take(6).map(|n| format!("{REPO}/{id}/en-US/{kind}/{n}")).collect();
        let name = pick(mine.name, en.name, a.name);
        apps.push(App {
            name: if name.is_empty() { id.clone() } else { name },
            summary: pick(mine.summary, en.summary, a.summary).trim_end_matches('.').to_string(),
            category: a.categories.into_iter().next().unwrap_or_else(|| "Other".into()),
            version: p.version_name,
            code: p.version_code.max(0) as u64,
            size: p.size,
            apk: format!("{REPO}/{}", p.apk_name),
            sha256: p.hash,
            icon,
            description: plain(&pick(mine.description, en.description, a.description), 1500),
            author: a.author_name.unwrap_or_default(),
            license: a.license.unwrap_or_default(),
            shots,
            day: (a.last_updated / 86_400_000).max(0) as u32,
            id,
        });
    }
    // the newest first: how every list of the Store is ordered
    apps.sort_by(|a, b| b.day.cmp(&a.day).then_with(|| a.name.cmp(&b.name)));
    Catalog { apps }
}

pub fn read(r: impl Read, lang: &str) -> Option<Catalog> {
    let ix: Index = serde_json::from_reader(std::io::BufReader::with_capacity(256 * 1024, r)).ok()?;
    Some(build(ix, lang))
}

/// The list out of the file F-Droid serves (a zip with one JSON in it)
pub fn read_jar(path: &Path, lang: &str) -> Option<Catalog> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).ok()?).ok()?;
    let f = zip.by_name("index-v1.json").ok()?;
    read(f, lang)
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = r#"{"repo":{"name":"F-Droid"},"requests":{"install":[]},
    "apps":[
     {"packageName":"org.a.one","name":"One","summary":"First.","categories":["Games"],"icon":"org.a.one.1.png","license":"MIT","lastUpdated":1700000000000,
      "localized":{"en-US":{"name":"One!","description":"<p>Hi &amp; bye</p><ul><li>a</li><li>b</li></ul>","phoneScreenshots":["1.png","2.png"]},"fr-FR":{"name":"Un"},"ar":{"name":"واحد"}}},
     {"packageName":"org.b.two","summary":"32-bit only","lastUpdated":1800000000000},
     {"packageName":"../evil","name":"x"},
     {"packageName":"org.c.three","name":"Three","lastUpdated":1800000000000}],
    "packages":{
     "org.a.one":[{"versionCode":3,"versionName":"3","minSdkVersion":21,"nativecode":["x86_64"],"size":9,"hash":"cc","hashType":"sha256","apkName":"o3.apk"},
                  {"versionCode":2,"versionName":"2","minSdkVersion":21,"nativecode":["arm64-v8a","armeabi-v7a"],"size":8,"hash":"bb","hashType":"sha256","apkName":"o2.apk","uses-permission":[["x",null]]}],
     "org.b.two":[{"versionCode":1,"nativecode":["mips"],"hash":"a","hashType":"sha256","apkName":"t.apk"}],
     "../evil":[{"versionCode":1,"hash":"a","hashType":"sha256","apkName":"e.apk"}],
     "org.c.three":[{"versionCode":1,"versionName":"1","hash":"a","hashType":"sha256","apkName":"c.apk"}]}}"#;

    #[test]
    fn index_to_list() {
        let c = read(T.as_bytes(), "en").unwrap();
        assert_eq!(c.apps.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["org.c.three", "org.a.one"]);
        let a = &c.apps[1];
        assert_eq!((a.name.as_str(), a.summary.as_str(), a.code, a.sha256.as_str()), ("One!", "First", 2, "bb"));
        assert_eq!(a.apk, "https://f-droid.org/repo/o2.apk");
        assert_eq!(a.description, "Hi & bye\n\n• a\n• b");
        assert_eq!(a.shots.len(), 2);
        assert_eq!(read(T.as_bytes(), "ar").unwrap().apps[1].name, "واحد");
        assert!(read(&T.as_bytes()[..200], "en").is_none());
        // kept and read back
        let j = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<Catalog>(&j).unwrap().apps, c.apps);
    }

    #[test]
    fn long_texts_are_cut_at_a_word() {
        assert_eq!(plain("one two three", 9), "one two…");
        assert_eq!(plain("a < b", 20), "a < b");
    }
}
