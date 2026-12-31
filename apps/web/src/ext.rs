//! Extensions Chrome : téléchargement depuis le Chrome Web Store (CRX), décompression
//! (CRX → ZIP, extracteur maison avec miniz_oxide, pur Rust) et lecture du manifeste.
use crate::{App, Ev};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fs,
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};
use webview2_com::{
    BrowserExtensionEnableCompletedHandler, Microsoft::Web::WebView2::Win32::ICoreWebView2BrowserExtension, ProfileAddBrowserExtensionCompletedHandler,
};
use windows::{
    Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, Urlmon::URLDownloadToFileW},
    core::{HSTRING, PWSTR},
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

/// Gives a folder just unpacked its name. Windows refuses while an antivirus still reads one of its new files: asked
/// again until `wait` is over.
pub fn settle(from: &Path, to: &Path, wait: Duration) -> std::io::Result<()> {
    let end = Instant::now() + wait;
    loop {
        match fs::rename(from, to) {
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && Instant::now() < end => std::thread::sleep(Duration::from_millis(50)),
            r => return r,
        }
    }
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
    if let Err(e) = settle(part, &dir, Duration::from_millis(500)) {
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

/// The folder of the extension `e` of `meta.json` on this PC, if it is there. The list may come from another PC (Plume
/// Suite's move file): only the last name of its path counts, and only a plain one.
fn folder_here(e: &Value, root: &Path) -> Option<PathBuf> {
    let name = e["dir"].as_str()?.rsplit(['\\', '/']).next()?;
    let dir = root.join(name);
    (!name.is_empty() && !name.contains(['.', ':']) && dir.join("manifest.json").is_file()).then_some(dir)
}

/// An extension of `meta.json` that WebView2 does not have (its own list stays on the PC when Plume Web's data moves).
#[derive(Debug, PartialEq)]
pub enum Missing {
    /// its folder is here: to be added
    Add(PathBuf),
    /// it is that one, under the name WebView2 gave its folder on this PC
    Known(String),
    /// no folder, or refused too many times
    Gone,
}

/// How many starts try to add an extension that WebView2 does not take.
const TRIES: u64 = 3;

/// What to do with each extension of `meta` that is not among those WebView2 has (`reported`, those switched off
/// included).
pub fn missing(meta: &Value, reported: &[String], root: &Path) -> Vec<(String, Missing)> {
    let has = |id: &String| reported.contains(id);
    let all = || meta.as_object().into_iter().flatten();
    all()
        .filter(|(id, _)| !has(id))
        .map(|(id, e)| {
            let Some(dir) = folder_here(e, root) else { return (id.clone(), Missing::Gone) };
            let twin = all().find(|(i, t)| has(i) && folder_here(t, root).is_some_and(|d| d.as_os_str().eq_ignore_ascii_case(&dir)));
            let what = match twin {
                Some((i, _)) => Missing::Known(i.clone()),
                None if e["tries"].as_u64().unwrap_or(0) >= TRIES => Missing::Gone,
                None => Missing::Add(dir),
            };
            (id.clone(), what)
        })
        .collect()
}

/// The extensions WebView2 has keep the folder of this PC (one with a key of its own has the same id everywhere).
/// Returns true if `meta` changed.
pub fn at_home(meta: &mut Value, reported: &[String], root: &Path) -> bool {
    let mut changed = false;
    for (_, e) in meta.as_object_mut().into_iter().flatten().filter(|(id, _)| reported.contains(id)) {
        if let Some(dir) = folder_here(e, root).filter(|d| e["dir"].as_str().map(Path::new) != Some(d.as_path())) {
            e["dir"] = json!(dir);
            changed = true;
        }
    }
    changed
}

/// The extension `old` of `meta.json` is `new` from now on (None: it is there no more).
pub fn rename(meta: &mut Value, old: &str, new: Option<&str>) {
    let Some(m) = meta.as_object_mut() else { return };
    let Some(mut was) = m.remove(old) else { return };
    let Some(new) = new else { return };
    if let Some(e) = m.get_mut(new) {
        // WebView2 had it already: it stays as it is, and Plume still knows the uBlock Origin Lite it added
        if was["auto"] == true {
            e["auto"] = json!(true);
        }
    } else {
        if let Some(o) = was.as_object_mut() {
            o.remove("tries");
        }
        m.insert(new.into(), was);
    }
}

/// The same in a list of ids (the buttons kept in the bar).
pub fn rename_in(list: &Value, old: &str, new: Option<&str>) -> Value {
    let mut out: Vec<Value> = vec![];
    for id in list.as_array().into_iter().flatten() {
        let id = if *id == old { new.map(|n| json!(n)) } else { Some(id.clone()) };
        out.extend(id.filter(|id| !out.contains(id)));
    }
    json!(out)
}

impl App {
    /// The first list of a session: the extensions of `meta.json` that WebView2 does not have are added again, one after
    /// the other (a new PC, or Windows installed again, with the data of Plume Web brought back).
    pub fn exts_missing(&mut self, reported: &[String]) {
        if at_home(&mut self.ext_meta, reported, &self.ext_dir) {
            self.save_ext_meta();
        }
        let away = missing(&self.ext_meta, reported, &self.ext_dir);
        if away.is_empty() {
            return;
        }
        let mut add = VecDeque::new();
        for (old, what) in away {
            match what {
                Missing::Add(dir) => add.push_back((old, dir)),
                Missing::Known(id) => self.ext_renamed(&old, Some(&id)),
                Missing::Gone => self.ext_renamed(&old, None),
            }
        }
        self.ext_add_next(add);
    }

    fn ext_add_next(&mut self, mut rest: VecDeque<(String, PathBuf)>) {
        // (the last one is done: an uBlock Origin Lite that is not there any more is downloaded again)
        let Some((old, dir)) = rest.pop_front() else { return self.ubol_tick() };
        let (Some(p7), Some(e)) = (self.profile7(), self.ext_meta.get_mut(&old)) else { return self.ext_add_next(rest) };
        // written first: an extension that ends the engine is not tried for ever either
        e["tries"] = json!(e["tries"].as_u64().unwrap_or(0) + 1);
        let on = e["on"] != false;
        self.save_ext_meta();
        let (proxy, path) = (self.proxy.clone(), HSTRING::from(dir.as_path()));
        let after = rest.clone();
        let send = move |id: Option<String>| {
            let (old, dir, rest) = (old.clone(), dir.clone(), rest.clone());
            let _ = proxy.send_event(Ev::Do(Box::new(move |app: &mut App| {
                if let Some(id) = id {
                    app.ext_added_again(&old, &id, &dir);
                }
                app.ext_add_next(rest);
            })));
        };
        let added = Box::new(move |res: windows::core::Result<()>, ext: Option<ICoreWebView2BrowserExtension>| {
            let Some(ext) = ext.filter(|_| res.is_ok()) else {
                send(None);
                return Ok(());
            };
            let mut id = PWSTR::null();
            let _ = unsafe { ext.Id(&mut id) };
            let id = Some(webview2_com::take_pwstr(id)).filter(|id| !id.is_empty());
            // it was switched off on the other PC: known here only once it is off
            let (send2, id2) = (send.clone(), id.clone());
            let off = Box::new(move |_| {
                send2(id2);
                Ok(())
            });
            if on || unsafe { ext.Enable(false, &BrowserExtensionEnableCompletedHandler::create(off)) }.is_err() {
                send(id);
            }
            Ok(())
        });
        if unsafe { p7.AddBrowserExtension(&path, &ProfileAddBrowserExtensionCompletedHandler::create(added)) }.is_err() {
            self.ext_add_next(after);
        }
    }

    fn ext_added_again(&mut self, old: &str, id: &str, dir: &Path) {
        self.ext_renamed(old, Some(id));
        for (k, v) in manifest_info(dir).as_object().into_iter().flatten() {
            self.ext_meta[id][k] = v.clone();
        }
        self.ext_meta[id]["dir"] = json!(dir);
        self.save_ext_meta();
        // a container already open looked for it in the folder of the other PC
        self.conts_follow(&[id.to_string()]);
        self.refresh_exts();
    }

    /// An extension has another id, or is there no more: everything that names it follows.
    fn ext_renamed(&mut self, old: &str, new: Option<&str>) {
        rename(&mut self.ext_meta, old, new);
        self.save_ext_meta();
        self.ubol_renamed(old, new);
        let pins = rename_in(&self.cfg["pinExt"], old, new);
        if self.cfg["pinExt"].is_array() && self.cfg["pinExt"] != pins {
            self.cfg["pinExt"] = pins;
            self.save();
            self.push();
        }
    }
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

/// Bytes written in base64, as DevTools gives a picture. None: something else.
pub fn unb64(s: &str) -> Option<Vec<u8>> {
    let s = s.trim_end_matches('=').as_bytes();
    let mut out = Vec::with_capacity(s.len() / 4 * 3 + 2);
    for c in s.chunks(4) {
        let mut n = 0u32;
        for i in 0..4 {
            let v = match c.get(i) {
                Some(b @ b'A'..=b'Z') => b - b'A',
                Some(b @ b'a'..=b'z') => b - b'a' + 26,
                Some(b @ b'0'..=b'9') => b - b'0' + 52,
                Some(b'+') => 62,
                Some(b'/') => 63,
                None if c.len() > 1 => 0,
                _ => return None,
            };
            n = n << 6 | v as u32;
        }
        out.extend_from_slice(&n.to_be_bytes()[1..c.len()]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_both_ways() {
        for d in [&b""[..], b"a", b"ab", b"abc", b"\x89PNG\xff\x00\xfe"] {
            assert_eq!(super::unb64(&super::b64(d)).as_deref(), Some(d));
        }
        for bad in ["A", "AB*C", "AAAAA", "AA AA"] {
            assert_eq!(super::unb64(bad), None, "{bad}");
        }
    }

    /// A file of the folder that somebody is still reading.
    #[test]
    fn a_folder_being_read_gets_its_name_a_little_later() {
        use super::*;
        let root = std::env::temp_dir().join(format!("plume-settle-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("a")).unwrap();
        fs::write(root.join("a").join("f"), "x").unwrap();
        let held = fs::File::open(root.join("a").join("f")).unwrap();
        assert_eq!(fs::rename(root.join("a"), root.join("b")).map_err(|e| e.kind()), Err(std::io::ErrorKind::PermissionDenied), "Windows refuses");
        assert!(settle(&root.join("a"), &root.join("b"), Duration::from_millis(100)).is_err() && root.join("a").exists(), "not for ever");
        let reader = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        settle(&root.join("a"), &root.join("b"), Duration::from_secs(20)).unwrap();
        reader.join().unwrap();
        assert!(root.join("b").join("f").exists() && !root.join("a").exists());
        let _ = fs::remove_dir_all(&root);
    }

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

    /// The list of another PC: its user, its ids; WebView2 knows none of them here.
    #[test]
    fn the_extensions_of_another_pc_are_found_in_the_folders_of_this_one() {
        use super::Missing::{Add, Gone, Known};
        use serde_json::json;
        use std::fs;
        let root = std::env::temp_dir().join(format!("plume-ext-moved-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for f in ["dark", "off", "both", "refused", "keyed", "up.next", "nomanifest"] {
            fs::create_dir_all(root.join(f)).unwrap();
            fs::write(root.join(f).join("manifest.json"), "{}").unwrap();
        }
        fs::remove_file(root.join(r"nomanifest\manifest.json")).unwrap();
        let there = |f: &str| json!({"dir": format!(r"C:\Users\someone\AppData\Local\Plume\extensions\{f}"), "store": f});
        let mut meta = json!({
            "a": there("dark"), "b": there("both"), "c": there("off"), "d": there("refused"), "e": there("absent"), "f": there("nomanifest"),
            "g": there("up.next"), "h": there(".."), "i": there(r"dark\.."), "j": there(""), "k": {"dir": "C:"}, "l": {"dir": 3}, "m": "text", "n": there("keyed"),
            "b here": {"dir": root.join("Both"), "store": "both"},
            "off here": {"dir": root.join("own"), "on": false},
        });
        meta["c"]["on"] = json!(false);
        meta["d"]["tries"] = json!(super::TRIES);
        let reported = ["b here", "off here", "n", "edge"].map(String::from);
        let got = super::missing(&meta, &reported, &root);
        let want = |id: &str| got.iter().find(|(i, _)| i == id).map(|(_, m)| m);
        assert_eq!(want("a"), Some(&Add(root.join("dark"))));
        assert_eq!(want("b"), Some(&Known("b here".into())), "the same folder is not added twice");
        assert_eq!(want("c"), Some(&Add(root.join("off"))));
        for id in ["d", "e", "f", "g", "h", "i", "j", "k", "l", "m"] {
            assert_eq!(want(id), Some(&Gone), "{id}");
        }
        // what WebView2 has is left alone, switched off or not
        assert!(want("b here").is_none() && want("off here").is_none() && want("n").is_none());
        // one that WebView2 has under the same id: its folder is the one of this PC
        assert!(super::at_home(&mut meta, &reported, &root));
        assert_eq!(meta["n"]["dir"], json!(root.join("keyed")));
        assert_eq!(meta["a"], there("dark"), "not yet known here");
        assert!(!super::at_home(&mut meta, &reported, &root));
        assert_eq!(super::missing(&json!({}), &reported, &root), []);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_extension_keeps_its_choices_under_its_new_id() {
        use serde_json::json;
        let mut meta = json!({"old": {"dir": "x", "on": false, "store": "s", "tries": 1}, "ubol": {"auto": true, "on": false}, "ubol here": {"auto": false, "on": true}, "z": {}});
        super::rename(&mut meta, "old", Some("new"));
        assert_eq!(meta["new"], json!({"dir": "x", "on": false, "store": "s"}));
        // already known here: its state here stays
        super::rename(&mut meta, "ubol", Some("ubol here"));
        assert_eq!(meta["ubol here"], json!({"auto": true, "on": true}));
        super::rename(&mut meta, "z", None);
        super::rename(&mut meta, "unknown", Some("y"));
        assert!(meta.as_object().unwrap().len() == 2 && meta.get("new").is_some());
        // the same id again
        super::rename(&mut meta, "new", Some("new"));
        assert_eq!(meta["new"]["store"], "s");
        let pins = json!(["a", "old", "b"]);
        assert_eq!(super::rename_in(&pins, "old", Some("new")), json!(["a", "new", "b"]));
        assert_eq!(super::rename_in(&pins, "old", Some("b")), json!(["a", "b"]));
        assert_eq!(super::rename_in(&pins, "old", None), json!(["a", "b"]));
        assert_eq!(super::rename_in(&json!(null), "old", None), json!([]));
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
