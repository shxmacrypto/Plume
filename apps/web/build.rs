include!("../../tools/icon_res.rs");

/// Les fichiers de l'interface, dans l'ordre où ils forment son seul document (servi par plume://).
/// `@chemin` : le contenu d'un fichier ; sinon le texte tel quel.
const UI: &[&str] = &[
    "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Plume UI</title><style>",
    "@src/ui/style.css",
    "@src/ui/style07.css",
    "@src/ui/search.css",
    "</style></head><body>",
    "@src/ui/body.html",
    "<script>const SCHEMA=",
    "@src/settings.json",
    ";",
    "@src/ui/i18n.js",
    "@src/ui/i18n07.js",
    "@src/ui/i18n_more.js",
    "@src/ui/app.js",
    "@src/ui/settings.js",
    "@src/ui/pure07.js",
    "@src/ui/feat_core.js",
    "@src/ui/feat_perf.js",
    "@src/ui/feat_tabs.js",
    "@src/ui/feat_nav.js",
    "@src/ui/feat_priv.js",
    "@src/ui/feat_site.js",
    "@src/ui/feat_look.js",
    "@src/ui/feat_tools.js",
    "@src/ui/feat_home.js",
    "@src/ui/search_pure.js",
    "@src/ui/feat_search.js",
    "@src/ui/devtools.js",
    "@src/ui/boot.js",
    "</script></body></html>",
];

/// Écrit `name` compressé (deflate) dans OUT_DIR : l'exe le garde ainsi, 3 fois plus petit, et le décompresse au démarrage.
fn pack(name: &str, parts: &[&str]) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut text = String::new();
    for p in parts {
        match p.strip_prefix('@') {
            Some(file) => {
                println!("cargo:rerun-if-changed={file}");
                text.push_str(&std::fs::read_to_string(dir.join(file)).unwrap_or_else(|e| panic!("{file}: {e}")));
            }
            None => text.push_str(p),
        }
    }
    let packed = miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 10);
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join(name), packed).unwrap();
}

fn main() {
    embed_icon(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/brand/plume-web.ico"), "Plume Web", "plume.exe");
    pack("ui.z", UI);
    pack("page.z", &["@src/page.js"]);
    pack("adlist.z", &["@assets/adlist.txt"]);
}
