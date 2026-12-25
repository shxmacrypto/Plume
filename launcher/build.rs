// Intègre l'icône, et compresse les programmes que porte l'installeur (voir src/pack.rs) : OUT_DIR/payload.bin, le
// flux, et OUT_DIR/payload.rs, sa table. Recompile l'installeur quand l'un d'eux change.
include!("../tools/icon_res.rs");
#[path = "src/exever.rs"]
mod exever;
#[path = "src/pack.rs"]
mod pack;
#[allow(dead_code)]
#[path = "src/payload.rs"]
mod payload;

use std::{fmt::Write, path::PathBuf};

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    // La version de l'installeur est celle de la suite (Cargo.toml de l'espace de travail), quelle que soit celle
    // de launcher/Cargo.toml : un build fait par build.ps1 seul (sans release.ps1) ne peut plus porter une
    // ancienne version. PLUME_TEST_VERSION (essais seulement) en donne une autre.
    let version = workspace_version(&root);
    println!("cargo:rustc-env=PLUME_SETUP_VERSION={version}");
    // (lue par embed_icon pour les informations de version de l'exe, celles que Plume Suite lit sans le lancer)
    unsafe { std::env::set_var("CARGO_PKG_VERSION", &version) };
    embed_icon(&root.join("../assets/brand/plume-suite.ico"), "Plume Suite Setup", "PlumeSetup.exe");
    // Plume Mail fait partie de la suite depuis la 1.3.0 ; PLUME_WITH_MAIL=0 l'en retire
    println!("cargo:rerun-if-env-changed=PLUME_WITH_MAIL");
    let mail = std::env::var("PLUME_WITH_MAIL").map_or(true, |v| v != "0");

    // (nom installé, chemin) dans l'ordre du flux : ce qu'installe un premier lancement d'abord (Plume Suite et la
    // police), puis Plume Web et les applications dans l'ordre de `ONES` : on ne décompresse que jusqu'au dernier voulu
    let var = |name: &str| {
        println!("cargo:rerun-if-env-changed={name}");
        PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name} manquant (utiliser build.ps1)")))
    };
    let mut files = vec![
        ("plume-suite.exe".to_string(), var("PLUME_SUITE_EXE")),
        // Inter (SIL OFL), la police de toutes les applis : un seul fichier pour toutes, à côté des programmes
        ("InterVariable.ttf".to_string(), root.join("../assets/fonts/InterVariable.ttf")),
        ("InterVariable-OFL.txt".to_string(), root.join("../assets/fonts/OFL.txt")),
        ("plume.exe".to_string(), var("PLUME_CORE_EXE")),
        ("WebView2Loader.dll".to_string(), var("PLUME_LOADER_DLL")),
    ];
    let mut apps = vec![
        "fex",
        "viewer",
        "music",
        "drop",
        "launcher",
        "passwords",
        "media",
        "task",
        "clean",
        "backup",
        "clipboard",
        "pdf",
        "calendar",
        "convert",
        "notepad",
        "cut",
        "create",
        "boost",
        "snap",
        "replay",
    ];
    if mail {
        apps.push("mail");
    }
    for app in apps {
        files.push((format!("plume-{app}.exe"), var(&format!("PLUME_{}_EXE", app.to_uppercase()))));
    }

    let mut data = Vec::with_capacity(files.len());
    for (name, path) in files {
        println!("cargo:rerun-if-changed={}", path.display());
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        data.push((name, bytes));
    }
    let packed = pack::pack(&data).expect("compression");

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    std::fs::write(out.join("payload.bin"), &packed.blob).unwrap();
    let mut src = format!(
        "/// Le flux compressé (voir `payload`).\nstatic BLOB: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/payload.bin\"));\nconst DICT_SIZE: u32 = {};\n/// Les fichiers du flux, dans l'ordre.\nstatic FILES: [payload::Entry; {}] = [\n",
        packed.dict_size,
        packed.table.len()
    );
    for (name, offset, size, crc) in &packed.table {
        writeln!(src, "    payload::Entry {{ name: {name:?}, offset: {offset}, size: {size}, crc: {crc:#010x} }},").unwrap();
    }
    src.push_str("];\n");
    // each program's own version (since 2.0.0 the apps have their own), said by --list; read here, so that the
    // installer never carries the code that looks for it (see src/exever.rs)
    let versions: Vec<(String, String)> =
        data.iter().filter(|(n, _)| n.ends_with(".exe")).filter_map(|(n, b)| exever::exe_version(b).map(|v| (n.clone(), v))).collect();
    writeln!(src, "/// The version information of each program carried (name, \"a.b.c\").\nstatic VERSIONS: [(&str, &str); {}] = [", versions.len()).unwrap();
    for (n, v) in &versions {
        writeln!(src, "    ({n:?}, {v:?}),").unwrap();
    }
    src.push_str("];\n");
    std::fs::write(out.join("payload.rs"), src).unwrap();
}

/// La version de `[workspace.package]` dans le Cargo.toml de la suite (ou PLUME_TEST_VERSION, pour les essais).
fn workspace_version(root: &std::path::Path) -> String {
    println!("cargo:rerun-if-env-changed=PLUME_TEST_VERSION");
    if let Ok(v) = std::env::var("PLUME_TEST_VERSION")
        && !v.is_empty()
    {
        return v;
    }
    let toml = root.join("../Cargo.toml");
    println!("cargo:rerun-if-changed={}", toml.display());
    let text = std::fs::read_to_string(&toml).expect("Cargo.toml de l'espace de travail");
    let mut in_package = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = line == "[workspace.package]";
        } else if in_package && let Some(v) = line.strip_prefix("version").map(str::trim_start).and_then(|l| l.strip_prefix('=')) {
            return v.trim().trim_matches('"').to_string();
        }
    }
    panic!("pas de version dans [workspace.package] de {}", toml.display());
}
