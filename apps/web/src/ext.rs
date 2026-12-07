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

/// Télécharge et décompresse une extension dans `root/<id>`. Renvoie le dossier.
pub fn fetch(id: &str, root: &Path) -> Result<PathBuf, String> {
    let url = format!(
        "https://clients2.google.com/service/update2/crx?response=redirect&prodversion=140.0.0.0\
         &acceptformat=crx2,crx3&x=id%3D{id}%26installsource%3Dondemand%26uc"
    );
    let tmp = std::env::temp_dir().join(format!("plume-{id}.crx"));
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    unsafe { URLDownloadToFileW(None, &HSTRING::from(url), &HSTRING::from(tmp.as_path()), 0, None) }.map_err(|e| format!("download: {e}"))?;
    let data = fs::read(&tmp).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&tmp);
    let dir = root.join(id);
    let _ = fs::remove_dir_all(&dir);
    unzip(crx_zip(&data)?, &dir)?;
    if !dir.join("manifest.json").exists() {
        return Err(crate::i18n::tr("The extension has no manifest.json").into());
    }
    Ok(dir)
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

fn unzip(z: &[u8], dir: &Path) -> Result<(), String> {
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
