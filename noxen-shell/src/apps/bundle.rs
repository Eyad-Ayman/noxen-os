//! Apps delivered in several files: XAPK (APKPure), APKS (Google's own tool)
//! and APKM. One ZIP holds the app and its parts, one for each processor,
//! screen and language: only those this tablet can use are taken out.

use std::path::{Path, PathBuf};

const ABIS: [&str; 7] = ["arm64_v8a", "armeabi_v7a", "armeabi", "x86", "x86_64", "mips", "mips64"];
/// The nearest to this screen first
const SCREENS: [&str; 7] = ["hdpi", "xhdpi", "xxhdpi", "tvdpi", "mdpi", "xxxhdpi", "ldpi"];

#[derive(Debug, PartialEq)]
enum Part {
    Base,
    Abi(String),
    Screen(usize),
    Lang(String),
    /// a feature of the app: always wanted
    More,
}

fn stem(name: &str) -> &str {
    let n = name.rsplit('/').next().unwrap_or(name);
    n.strip_suffix(".apk").unwrap_or(n)
}

fn part(name: &str) -> Part {
    let s = stem(name).to_lowercase();
    if s == "base" || s == "base-master" {
        return Part::Base;
    }
    // config.arm64_v8a, split_config.ar, feature.config.hdpi, base-xhdpi
    let q = match s.rsplit_once("config.") {
        Some((_, q)) => q.to_string(),
        None => match s.rsplit_once('-') {
            Some((_, q)) if q != "master" => q.to_string(),
            _ => return Part::More,
        },
    };
    let q = q.replace('-', "_");
    if ABIS.contains(&q.as_str()) {
        return Part::Abi(q);
    }
    if let Some(i) = SCREENS.iter().position(|x| *x == q) {
        return Part::Screen(i);
    }
    let lang = q.split('_').next().unwrap_or("");
    if (2..=3).contains(&lang.len()) && lang.bytes().all(|c| c.is_ascii_lowercase()) {
        return Part::Lang(lang.to_string());
    }
    Part::More
}

/// (name, size) of the APK files in the ZIP -> those to install, the app
/// itself first
fn wanted(all: &[(String, u64)], langs: &[String]) -> Option<Vec<String>> {
    // Google's tool also puts whole copies for old devices in there
    let all: Vec<_> = all.iter().filter(|(n, _)| !n.starts_with("standalones/") && !n.contains("..")).collect();
    let base = all
        .iter()
        .find(|(n, _)| part(n) == Part::Base)
        .or_else(|| all.iter().filter(|(n, _)| part(n) == Part::More).max_by_key(|(_, s)| *s))?;
    let mut out = vec![base.0.clone()];
    let screen = all.iter().filter_map(|(n, _)| if let Part::Screen(i) = part(n) { Some(i) } else { None }).min();
    for (n, _) in &all {
        let take = *n != base.0
            && match part(n) {
                Part::Base => false,
                Part::Abi(a) => a == "arm64_v8a",
                Part::Screen(i) => Some(i) == screen,
                Part::Lang(l) => langs.contains(&l),
                Part::More => true,
            };
        if take {
            out.push(n.clone());
        }
    }
    out[1..].sort();
    Some(out)
}

pub fn is_bundle(path: &Path) -> bool {
    path.extension().is_some_and(|e| ["xapk", "apks", "apkm"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Take the app and its parts out into `to` as part0.apk (the app itself),
/// part1.apk... `first`: only the app itself, to look at it
pub fn unpack(path: &Path, to: &Path, first: bool) -> Result<Vec<PathBuf>, String> {
    let bad = || "Not a valid app file".to_string();
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(f).map_err(|_| bad())?;
    let mut all = Vec::new();
    for i in 0..zip.len() {
        if let Ok(e) = zip.by_index_raw(i) {
            let n = e.name().map(|n| n.to_string()).unwrap_or_default();
            if n.to_lowercase().ends_with(".apk") {
                all.push((n, e.size()));
            }
        }
    }
    let mut langs = vec!["en".to_string(), "ar".to_string()];
    langs.push(crate::i18n::current().to_lowercase().split(['-', '_']).next().unwrap_or("en").to_string());
    let mut names = wanted(&all, &langs).ok_or_else(bad)?;
    if first {
        names.truncate(1);
    }
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (i, n) in names.iter().enumerate() {
        let p = to.join(format!("part{i}.apk"));
        let mut e = zip.by_name(n).map_err(|_| bad())?;
        let mut w = std::fs::File::create(&p).map_err(|e| e.to_string())?;
        std::io::copy(&mut e, &mut w).map_err(|e| if e.raw_os_error() == Some(28) { "Not enough free space".to_string() } else { e.to_string() })?;
        out.push(p);
    }
    Ok(out)
}

/// The large files some games bring along: Android/obb/<package>/ in the
/// app's own storage
pub fn extra_files(path: &Path, pkg: &str, storage: &Path) {
    let Some(mut zip) = std::fs::File::open(path).ok().and_then(|f| zip::ZipArchive::new(f).ok()) else { return };
    let inside = format!("Android/obb/{pkg}/");
    for i in 0..zip.len() {
        let Ok(mut e) = zip.by_index(i) else { continue };
        let Some(file) = e.name().ok().and_then(|n| n.strip_prefix(inside.as_str()).map(String::from)) else { continue };
        if !file.ends_with(".obb") || file.contains('/') {
            continue;
        }
        let d = storage.join(&inside);
        if std::fs::create_dir_all(&d).is_ok() {
            if let Ok(mut w) = std::fs::File::create(d.join(file)) {
                let _ = std::io::copy(&mut e, &mut w);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(l: &[(&str, u64)]) -> Vec<String> {
        let v: Vec<(String, u64)> = l.iter().map(|(n, s)| (n.to_string(), *s)).collect();
        wanted(&v, &["en".into(), "ar".into()]).unwrap_or_default()
    }

    #[test]
    fn only_what_this_tablet_uses() {
        // APKPure's way
        let x = pick(&[("com.a.b.apk", 90), ("config.arm64_v8a.apk", 200), ("config.armeabi_v7a.apk", 20), ("config.ar.apk", 1), ("config.fr.apk", 1), ("config.xxhdpi.apk", 4), ("config.xhdpi.apk", 3)]);
        assert_eq!(x, ["com.a.b.apk", "config.ar.apk", "config.arm64_v8a.apk", "config.xhdpi.apk"]);
        // Google's way, with a feature of its own
        let g = pick(&[("standalones/standalone-x86.apk", 900), ("splits/base-master.apk", 9), ("splits/base-arm64_v8a.apk", 9), ("splits/base-x86_64.apk", 9), ("splits/base-pt_br.apk", 1), ("splits/maps-master.apk", 5), ("splits/base-hdpi.apk", 1)]);
        assert_eq!(g, ["splits/base-master.apk", "splits/base-arm64_v8a.apk", "splits/base-hdpi.apk", "splits/maps-master.apk"]);
        assert!(pick(&[("config.ar.apk", 1)]).is_empty(), "no app in it");
        assert!(pick(&[]).is_empty());
    }

    #[test]
    fn names_of_parts() {
        assert_eq!(part("split_config.arm64_v8a.apk"), Part::Abi("arm64_v8a".into()));
        assert_eq!(part("reels.config.mdpi.apk"), Part::Screen(4));
        assert_eq!(part("config.zh.apk"), Part::Lang("zh".into()));
        assert_eq!(part("base.apk"), Part::Base);
        assert_eq!(part("com.game.assetpack.apk"), Part::More);
    }

    #[test]
    fn by_its_name() {
        assert!(is_bundle(Path::new("/a/Face.XAPK")) && is_bundle(Path::new("x.apks")));
        assert!(!is_bundle(Path::new("x.apk")) && !is_bundle(Path::new("xapk")));
    }
}
