//! Extensions Chrome : téléchargement depuis le Chrome Web Store (CRX), décompression
//! (CRX → ZIP, extracteur maison avec miniz_oxide, pur Rust) et lecture du manifeste.
use serde_json::{Value, json};
use std::{
    fs,
    path::{Component, Path, PathBuf},
};
use windows::{
    Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, Urlmon::URLDownloadToFileW},
    core::HSTRING,
};

/// Extensions suggérées (compatibles WebView2).
pub const RECOMMENDED: &[(&str, &str, &str)] = &[
    ("ddkjiahejlhfcafbddmgiahcphecmpfh", "uBlock Origin Lite", "adblock"),
    ("eimadpbcbfnmbkopoojfekhnkhdbieeh", "Dark Reader", "dark"),
    ("nngceckbapebfimnlniiiahkandclblb", "Bitwarden", "vault"),
    ("mnjggcdmjocbbbhaepdhchncahnbgone", "SponsorBlock", "skip"),
];

/// Extrait l'identifiant (32 lettres a-p) d'un lien du Chrome Web Store ou d'un ID brut.
pub fn store_id(link: &str) -> Option<String> {
    link.split(|c: char| !c.is_ascii_alphanumeric()).find(|s| s.len() == 32 && s.bytes().all(|b| (b'a'..=b'p').contains(&b))).map(String::from)
}

/// Télécharge une extension et la décompresse à côté de la copie installée, dans `root/<id>.part` (voir `unpack`).
/// Renvoie ce dossier.
pub fn fetch(id: &str, root: &Path) -> Result<PathBuf, String> {
    let url = crate::extupd::crx_url(id);
    let tmp = std::env::temp_dir().join(format!("plume-{id}.crx"));
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    unsafe { URLDownloadToFileW(None, &HSTRING::from(url), &HSTRING::from(tmp.as_path()), 0, None) }.map_err(|e| format!("download: {e}"))?;
    let data = fs::read(&tmp).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&tmp);
    unpack(&data, root, id)
}

/// Le fichier CRX décompressé dans `root/<id>.part`, jamais dans le dossier d'une extension installée : celui-ci ne
/// change qu'une fois l'ajout confirmé par la personne (`swap_in`). Une archive abîmée ne laisse rien derrière elle.
pub fn unpack(data: &[u8], root: &Path, id: &str) -> Result<PathBuf, String> {
    let part = root.join(format!("{id}.part"));
    let _ = fs::remove_dir_all(&part);
    let r = crx_zip(data)
        .and_then(|z| unzip(z, &part))
        .and_then(|_| if part.join("manifest.json").exists() { Ok(()) } else { Err(crate::i18n::tr("The extension has no manifest.json").into()) });
    if let Err(e) = r {
        let _ = fs::remove_dir_all(&part);
        return Err(e);
    }
    Ok(part)
}

/// `dir` avec un suffixe (`<id>.old`, `<id>.part`).
fn sibling(dir: &Path, suffix: &str) -> PathBuf {
    let mut s = dir.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// L'ajout est confirmé : `<id>.part` devient `<id>`, le dossier que WebView2 connaît (il nomme une extension
/// décompressée d'après son chemin). La copie installée attend dans `<id>.old` que WebView2 ait accepté la nouvelle.
pub fn swap_in(part: &Path) -> Result<PathBuf, String> {
    let name = part.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".part")).ok_or("not a download")?;
    let dir = part.with_file_name(name);
    let old = sibling(&dir, ".old");
    let _ = fs::remove_dir_all(&old);
    if dir.exists() {
        fs::rename(&dir, &old).map_err(|e| e.to_string())?;
    }
    if let Err(e) = fs::rename(part, &dir) {
        if old.exists() {
            let _ = fs::rename(&old, &dir);
        }
        return Err(e.to_string());
    }
    Ok(dir)
}

/// WebView2 a accepté la nouvelle copie : l'ancienne part.
pub fn swap_done(dir: &Path) {
    let _ = fs::remove_dir_all(sibling(dir, ".old"));
}

/// WebView2 a refusé (ou Plume s'est arrêté avant sa réponse) : la copie installée revient telle qu'elle était.
pub fn swap_back(dir: &Path) {
    let old = sibling(dir, ".old");
    let _ = fs::remove_dir_all(dir);
    if old.exists() {
        let _ = fs::rename(&old, dir);
    }
}

/// Au démarrage, avant WebView2 : ce qu'un ajout interrompu a laissé (`<id>.part`, `<id>.old`) est défait, l'extension
/// installée reste comme avant. Seulement les dossiers nommés d'après un identifiant du Chrome Web Store.
pub fn recover(root: &Path) {
    let Ok(rd) = fs::read_dir(root) else { return };
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let store = |s: &str| store_id(s).as_deref() == Some(s);
        if n.strip_suffix(".part").is_some_and(store) {
            let _ = fs::remove_dir_all(e.path());
        } else if let Some(id) = n.strip_suffix(".old").filter(|s| store(s)) {
            swap_back(&root.join(id));
        }
    }
}

/// Extensions que WebView2 signale mais que `meta.json` ne connaît pas (fichier perdu ou illisible, ajout interrompu
/// juste après l'accord de WebView2) : retrouvées par leur nom dans les dossiers de `root`. `ubol_id` : l'identifiant
/// que `ubol.json` donne à la copie de uBlock Origin Lite ajoutée par Plume. Renvoie true si `meta` a changé.
pub fn adopt(meta: &mut Value, reported: &[(String, String)], root: &Path, ubol_id: &str) -> bool {
    if !meta.is_object() {
        *meta = json!({});
    }
    let mut changed = false;
    for (id, name) in reported {
        if meta[id].is_object() {
            continue;
        }
        let used: Vec<PathBuf> = meta.as_object().into_iter().flatten().filter_map(|(_, e)| e["dir"].as_str().map(PathBuf::from)).collect();
        let Ok(rd) = fs::read_dir(root) else { return changed };
        let found = rd.flatten().map(|e| e.path()).find(|d| {
            let n = d.file_name().and_then(|n| n.to_str()).unwrap_or("");
            d.is_dir() && !n.contains('.') && !used.contains(d) && d.join("manifest.json").is_file() && manifest_name(d, &manifest(d)) == *name
        });
        let Some(d) = found else { continue };
        let folder = d.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        let mut m = manifest_info(&d);
        m["dir"] = json!(d);
        if folder == crate::ubol::FOLDER {
            m["store"] = json!(crate::ubol::STORE_ID);
            m["auto"] = json!(id == ubol_id);
        } else {
            m["store"] = json!(folder);
        }
        meta[id] = m;
        changed = true;
    }
    changed
}

/// `meta.json`, ou rien s'il manque ou ne se lit pas (les extensions sont alors retrouvées par `adopt`).
pub fn load_meta(root: &Path) -> Value {
    crate::store::json(&root.join("meta.json")).good().filter(Value::is_object).unwrap_or(json!({}))
}

fn u32le(d: &[u8], o: usize) -> usize {
    d.get(o..o + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()) as usize)
}
fn u16le(d: &[u8], o: usize) -> usize {
    d.get(o..o + 2).map_or(0, |b| u16::from_le_bytes(b.try_into().unwrap()) as usize)
}

/// Partie ZIP d'un fichier CRX2/CRX3.
fn crx_zip(d: &[u8]) -> Result<&[u8], String> {
    if d.starts_with(b"PK") {
        return Ok(d);
    }
    if !d.starts_with(b"Cr24") {
        return Err(crate::i18n::tr("Not an extension file (is the extension still available?)").into());
    }
    let start = match u32le(d, 4) {
        3 => 12 + u32le(d, 8),
        2 => 16 + u32le(d, 8) + u32le(d, 12),
        v => return Err(format!("CRX v{v}")),
    };
    d.get(start..).ok_or_else(|| crate::i18n::tr("The extension file is incomplete").into())
}

/// Extrait seulement les fichiers nommés (à plat, dans `dir`).
pub fn unzip_only(z: &[u8], dir: &Path, names: &[&str]) -> Result<(), String> {
    unzip_filter(z, dir, Some(names))
}

pub fn unzip(z: &[u8], dir: &Path) -> Result<(), String> {
    unzip_filter(z, dir, None)
}

/// Extracteur ZIP minimal (stocké / deflate), protégé contre les chemins « ../ » et contre les archives
/// tronquées ou fabriquées (chaque lecture est bornée : une erreur, jamais un plantage de Plume).
fn unzip_filter(z: &[u8], dir: &Path, only: Option<&[&str]>) -> Result<(), String> {
    let eocd = (0..z.len().saturating_sub(21)).rev().find(|&i| z[i..].starts_with(&[0x50, 0x4b, 0x05, 0x06])).ok_or("zip: EOCD")?;
    let (count, mut p) = (u16le(z, eocd + 10), u32le(z, eocd + 16));
    for _ in 0..count {
        if !z.get(p..).is_some_and(|r| r.starts_with(&[0x50, 0x4b, 0x01, 0x02])) {
            return Err("zip: central dir".into());
        }
        let (method, csize) = (u16le(z, p + 10), u32le(z, p + 20));
        let (nlen, elen, clen, local) = (u16le(z, p + 28), u16le(z, p + 30), u16le(z, p + 32), u32le(z, p + 42));
        let name = String::from_utf8_lossy(z.get(p + 46..p + 46 + nlen).ok_or("zip: name")?).replace('\\', "/");
        p += 46 + nlen + elen + clen;
        let rel = Path::new(&name);
        if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
            continue; // chemin dangereux ignoré
        }
        let out = match only {
            Some(names) => match rel.file_name().and_then(|f| f.to_str()).filter(|f| names.contains(f)) {
                Some(f) => dir.join(f),
                None => continue,
            },
            None => dir.join(rel),
        };
        if name.ends_with('/') {
            let _ = fs::create_dir_all(&out);
            continue;
        }
        let data_at = local + 30 + u16le(z, local + 26) + u16le(z, local + 28);
        let raw = z.get(data_at..data_at.saturating_add(csize)).ok_or("zip: data")?;
        let bytes = match method {
            0 => raw.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec(raw).map_err(|_| "zip: inflate")?,
            m => return Err(format!("zip: method {m}")),
        };
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&out, bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Le manifeste d'une extension décompressée.
pub fn manifest(dir: &Path) -> Value {
    fs::read_to_string(dir.join("manifest.json")).ok().and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok()).unwrap_or_default()
}

/// Chemin d'un fichier de l'extension, dans son dossier seulement (pas de « .. », pas de chemin absolu).
fn inside(dir: &Path, rel: &str) -> Option<PathBuf> {
    let r = Path::new(rel.trim_start_matches('/'));
    (!rel.is_empty() && r.components().all(|c| matches!(c, Component::Normal(_)))).then(|| dir.join(r))
}

/// Nom de l'extension tel qu'elle le montre (« __MSG_nom__ » lu dans sa langue par défaut).
pub fn manifest_name(dir: &Path, m: &Value) -> String {
    let raw = m["name"].as_str().unwrap_or("").to_string();
    let Some(key) = raw.strip_prefix("__MSG_").and_then(|k| k.strip_suffix("__")) else { return raw.chars().take(80).collect() };
    let loc = m["default_locale"].as_str().unwrap_or("en");
    let msgs: Value = inside(dir, &format!("_locales/{loc}/messages.json"))
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default();
    let found = msgs.as_object().and_then(|o| o.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).and_then(|(_, v)| v["message"].as_str().map(String::from)));
    found.unwrap_or(raw).chars().take(80).collect()
}

/// Infos utiles du manifeste : page popup, page d'options, icône (data: URI).
pub fn manifest_info(dir: &Path) -> Value {
    let m = manifest(dir);
    let popup = m["action"]["default_popup"].as_str().or(m["browser_action"]["default_popup"].as_str()).unwrap_or("");
    let options = m["options_ui"]["page"].as_str().or(m["options_page"].as_str()).unwrap_or("");
    // plus grande icône ≤ 64 px
    let icon = m["icons"]
        .as_object()
        .and_then(|o| {
            o.iter()
                .filter_map(|(k, v)| Some((k.parse::<u32>().ok()?, v.as_str()?)))
                .filter(|(k, _)| *k <= 64)
                .max_by_key(|(k, _)| *k)
                .map(|(_, v)| v.to_string())
        })
        // l'icône est un fichier de l'extension, jamais un fichier ailleurs sur le disque
        .and_then(|f| inside(dir, &f))
        .and_then(|f| fs::read(f).ok())
        .map(|b| format!("data:image/png;base64,{}", b64(&b)))
        .unwrap_or_default();
    let side = m["side_panel"]["default_path"].as_str().unwrap_or("");
    json!({"popup": popup.trim_start_matches('/'), "options": options.trim_start_matches('/'), "side": side.trim_start_matches('/'), "icon": icon})
}

pub fn b64(d: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(d.len().div_ceil(3) * 4);
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

#[cfg(test)]
mod tests {
    #[test]
    fn store_id_parse() {
        assert_eq!(
            super::store_id("https://chromewebstore.google.com/detail/ublock-origin-lite/ddkjiahejlhfcafbddmgiahcphecmpfh?hl=fr").as_deref(),
            Some("ddkjiahejlhfcafbddmgiahcphecmpfh")
        );
        assert_eq!(super::store_id("https://example.com/"), None);
    }

    #[test]
    fn malformed_archives_fail_without_panicking() {
        let dir = std::env::temp_dir().join(format!("plume-unzip-test-{}", std::process::id()));
        // EOCD that announces one entry at an offset past the end of the file
        let mut z = vec![0u8; 10];
        z.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0xff, 0xff, 0, 0, 0, 0]);
        assert!(super::unzip(&z, &dir).is_err());
        // central entry whose name runs past the end of the file
        let mut z = vec![0x50, 0x4b, 0x01, 0x02];
        z.extend_from_slice(&[0u8; 24]);
        z.extend_from_slice(&[0xff, 0xff, 0, 0, 0, 0]); // name length 65535
        z.extend_from_slice(&[0u8; 14]);
        z.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, 1, 0, 1, 0, 46, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(super::unzip(&z, &dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manifest_icon_stays_inside_the_extension() {
        let root = std::env::temp_dir().join(format!("plume-ext-icon-test-{}", std::process::id()));
        let dir = root.join("ext");
        std::fs::create_dir_all(dir.join("_locales/fr")).unwrap();
        std::fs::write(root.join("secret.txt"), b"SECRET").unwrap();
        std::fs::write(dir.join("manifest.json"), r#"{"name":"__MSG_appName__","default_locale":"fr","icons":{"48":"../secret.txt"}}"#).unwrap();
        std::fs::write(dir.join("_locales/fr/messages.json"), r#"{"appname":{"message":"Mon extension"}}"#).unwrap();
        assert_eq!(super::manifest_info(&dir)["icon"], "", "a path outside the extension is not read");
        assert_eq!(super::manifest_name(&dir, &super::manifest(&dir)), "Mon extension");
        std::fs::write(dir.join("i.png"), b"PNG").unwrap();
        std::fs::write(dir.join("manifest.json"), r#"{"name":"X","icons":{"48":"/i.png"}}"#).unwrap();
        assert!(super::manifest_info(&dir)["icon"].as_str().unwrap().starts_with("data:image/png;base64,"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A download of an extension that is already installed never touches the installed copy until the person
    /// confirms and WebView2 accepts: a damaged archive, a refusal or a crash leave it as it was.
    #[test]
    fn an_installed_extension_stays_until_the_new_copy_is_accepted() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("plume-ext-swap-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let id = "abcdefghijklmnopabcdefghijklmnop";
        let dir = root.join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("manifest.json"), r#"{"name":"Old","version":"1"}"#).unwrap();
        let installed = || fs::read_to_string(dir.join("manifest.json")).unwrap_or_default();
        // a damaged download: an error, the installed copy intact, nothing left behind
        assert!(super::unpack(b"Cr24\x03\x00\x00\x00garbage", &root, id).is_err());
        assert_eq!(installed(), r#"{"name":"Old","version":"1"}"#);
        assert!(!root.join(format!("{id}.part")).exists());
        // a good download waits beside it
        let part = root.join(format!("{id}.part"));
        fs::create_dir_all(&part).unwrap();
        fs::write(part.join("manifest.json"), r#"{"name":"New","version":"2"}"#).unwrap();
        assert!(installed().contains("Old"));
        // confirmed, then WebView2 refuses: back as it was
        let d = super::swap_in(&part).unwrap();
        assert_eq!(d, dir);
        assert!(installed().contains("New"));
        super::swap_back(&d);
        assert!(installed().contains("Old") && !root.join(format!("{id}.old")).exists());
        // confirmed, then Plume stops before WebView2's answer: the next start puts the installed copy back
        fs::create_dir_all(&part).unwrap();
        fs::write(part.join("manifest.json"), r#"{"name":"New","version":"2"}"#).unwrap();
        super::swap_in(&part).unwrap();
        fs::create_dir_all(root.join(format!("{id}.part"))).unwrap(); // and a download left over
        fs::create_dir_all(root.join("ubol-lite.part")).unwrap(); // not ours to judge
        super::recover(&root);
        assert!(installed().contains("Old"));
        assert!(!root.join(format!("{id}.old")).exists() && !root.join(format!("{id}.part")).exists() && root.join("ubol-lite.part").exists());
        // confirmed and accepted: the new copy stays, the old one goes
        fs::create_dir_all(&part).unwrap();
        fs::write(part.join("manifest.json"), r#"{"name":"New","version":"2"}"#).unwrap();
        let d = super::swap_in(&part).unwrap();
        super::swap_done(&d);
        assert!(installed().contains("New") && !root.join(format!("{id}.old")).exists());
        let _ = fs::remove_dir_all(&root);
    }

    /// meta.json lost or unreadable: the extensions WebView2 reports are found again by name, Edge's own are not.
    #[test]
    fn extensions_are_found_again_without_meta_json() {
        use serde_json::json;
        use std::fs;
        let root = std::env::temp_dir().join(format!("plume-ext-adopt-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (f, n) in [("abcdefghijklmnopabcdefghijklmnop", "Dark Reader"), (crate::ubol::FOLDER, "uBlock Origin Lite")] {
            fs::create_dir_all(root.join(f)).unwrap();
            fs::write(root.join(f).join("manifest.json"), json!({"name": n}).to_string()).unwrap();
        }
        fs::write(root.join("meta.json"), "{\"broken").unwrap();
        let mut meta = super::load_meta(&root);
        assert_eq!(meta, json!({}));
        let reported = [
            ("w1".to_string(), "Dark Reader".to_string()),
            ("w2".to_string(), "uBlock Origin Lite".to_string()),
            ("edge".to_string(), "Microsoft Clipboard".to_string()),
        ];
        assert!(super::adopt(&mut meta, &reported, &root, "w2"));
        assert_eq!(meta["w1"]["store"], "abcdefghijklmnopabcdefghijklmnop");
        assert_eq!((meta["w2"]["store"].as_str(), meta["w2"]["auto"].as_bool()), (Some(crate::ubol::STORE_ID), Some(true)));
        assert!(meta.get("edge").is_none());
        assert!(!super::adopt(&mut meta, &reported, &root, "w2"), "nothing new the second time");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    #[ignore] // réseau
    fn fetch_ubol() {
        let root = std::env::temp_dir().join("plume-ext-test");
        let dir = super::fetch("ddkjiahejlhfcafbddmgiahcphecmpfh", &root).unwrap();
        let info = super::manifest_info(&dir);
        println!("EXT {} popup={} icon={}", dir.display(), info["popup"], info["icon"].as_str().unwrap().len());
        let _ = std::fs::remove_dir_all(root);
    }
}
