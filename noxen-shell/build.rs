fn main() {
    // The Cheip OS version: the release workflow writes it into Cargo.toml;
    // a build from the source tree (version 0.0.0 there) takes it from the
    // RELEASE file, so ports built from main show the real version
    let pkg = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    // NOXEN OS has its own version, in NOXEN_VERSION (0.1 to start)
    let noxen = std::fs::read_to_string("NOXEN_VERSION").map(|s| s.trim().to_string()).unwrap_or_default();
    let ver = if !noxen.is_empty() {
        noxen
    } else if pkg != "0.0.0" {
        pkg
    } else {
        std::fs::read_to_string("../RELEASE").map(|s| s.trim().to_string()).unwrap_or_else(|_| "0.0.0".into())
    };
    println!("cargo:rustc-env=CHEIP_VERSION={ver}");
    // mimalloc's malloc and friends in the dynamic symbol table, so the
    // shared libraries (Mesa, Skia's, GLib) take them instead of musl's
    if std::env::var_os("CARGO_FEATURE_FAST_ALLOC").is_some() {
        for f in ["malloc", "free", "calloc", "realloc", "aligned_alloc", "posix_memalign", "memalign", "malloc_usable_size", "valloc", "pvalloc", "reallocarray"] {
            println!("cargo:rustc-link-arg-bins=-Wl,--export-dynamic-symbol={f}");
        }
    }
    println!("cargo:rerun-if-changed=../RELEASE");
    println!("cargo:rerun-if-changed=NOXEN_VERSION");
    // The shared translations are named after the old shell
    // (cheip-shell.po); Slint looks for this crate's name: a copy under it
    let tr = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("translations");
    for d in std::fs::read_dir("../translations").map(|r| r.flatten().map(|e| e.path()).collect::<Vec<_>>()).unwrap_or_default() {
        let po = d.join("LC_MESSAGES").join("cheip-shell.po");
        if po.exists() {
            let to = tr.join(d.file_name().unwrap()).join("LC_MESSAGES");
            std::fs::create_dir_all(&to).unwrap();
            std::fs::copy(&po, to.join(format!("{}.po", std::env::var("CARGO_PKG_NAME").unwrap()))).unwrap();
        }
    }
    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles)
        // translations/<lang>/LC_MESSAGES/cheip-shell.po, built in; no
        // context per component, so one word is translated once
        .with_bundled_translations(tr)
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    println!("cargo:rerun-if-changed=../translations");
    // the same files for the words the Rust code shows (src/i18n.rs)
    let mut langs = String::from("pub static LANGS: &[(&str, &str, &str)] = &[\n");
    let names = [("it", "Italiano"), ("es", "Español"), ("fr", "Français"), ("de", "Deutsch"), ("pt", "Português"), ("ar", "العربية"), ("ru", "Русский"), ("pl", "Polski"), ("nl", "Nederlands"), ("tr", "Türkçe"), ("hu", "Magyar")];
    let mut dirs: Vec<_> = std::fs::read_dir("../translations").map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    dirs.sort();
    for d in dirs {
        let po = d.join("LC_MESSAGES").join("cheip-shell.po");
        if !po.exists() {
            continue;
        }
        let code = d.file_name().unwrap().to_string_lossy().to_string();
        let name = names.iter().find(|(c, _)| *c == code).map(|(_, n)| n.to_string()).unwrap_or_else(|| code.clone());
        let abs = std::fs::canonicalize(&po).unwrap();
        langs.push_str(&format!("    ({code:?}, {name:?}, include_str!({:?})),\n", abs.to_string_lossy()));
    }
    langs.push_str("];\n");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("langs.rs");
    std::fs::write(out, langs).unwrap();
    slint_build::compile_with_config("ui/main.slint", config).expect("compilazione UI Slint fallita");
}
