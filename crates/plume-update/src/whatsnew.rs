//! Ce qu'il y a de nouveau dans une version : le petit manifeste et les images rangés dans le dépôt, au tag de la version
//! (`docs/whatsnew/<version>/`), et à défaut le texte des notes de version que GitHub donne déjà.
//!
//! Ce n'est que de la décoration : rien de ce qui est lu ici ne choisit, ne télécharge ni ne vérifie l'installeur (c'est
//! [`crate::latest`], [`crate::download`] et leur SHA-256). Les adresses sont construites ici, jamais lues dans un
//! fichier : https, raw.githubusercontent.com, ce dépôt, le tag de la version, ce dossier, un nom de fichier simple.
//! Les redirections sont refusées, chaque fichier a une taille et une durée maximales.

use super::*;
use windows::Win32::Networking::WinInet::InternetQueryDataAvailable;

/// Le manifeste, et sa taille maximale.
pub const MANIFEST: &str = "whatsnew.json";
pub const MANIFEST_MAX: usize = 64 << 10;
/// Taille maximale d'une image, et de toutes celles d'une version.
pub const PICTURE_MAX: usize = 2 << 20;
pub const TOTAL_MAX: usize = 12 << 20;
/// La réponse de GitHub qui porte les notes de version.
const NOTES_MAX: usize = 512 << 10;
/// La liste des dossiers de nouveautés (un millier de versions tiennent dedans).
const LIST_MAX: usize = 1 << 20;

/// Délais de la décoration : plus courts que ceux de la mise à jour, et sans nouvel essai.
const LIMITS: Limits = Limits { connect: 8_000, send: 8_000, recv: 8_000, pause: Duration::ZERO };
/// Durée maximale d'un fichier entier, même s'il arrive au compte-gouttes.
const PER_FILE: Duration = Duration::from_secs(20);

/// Le numéro d'une version (« v1.3.0 » ou « 1.3.0 ») s'il n'est fait que de chiffres et de points : deux à quatre
/// nombres d'au plus cinq chiffres. Tout le reste est refusé (il finit dans une adresse et dans un nom de dossier).
pub fn clean_version(tag: &str) -> Option<String> {
    let v = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    let parts: Vec<&str> = v.split('.').collect();
    let ok = |p: &&str| !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit());
    ((2..=4).contains(&parts.len()) && parts.iter().all(ok)).then(|| v.to_string())
}

/// Le nom d'une image : minuscules, chiffres, tirets, une seule extension (.png, .jpg ou .jpeg). Pas de dossier, pas
/// d'adresse. (Pas de WebP : selon le PC, Windows ne le lit qu'avec une extension du Store.)
pub fn picture_name(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else { return false };
    (1..=60).contains(&stem.len())
        && stem.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        && matches!(ext, "png" | "jpg" | "jpeg")
}

/// L'adresse d'un fichier de nouveautés, ou None si la version ou le nom ne sont pas ceux d'un tel fichier.
pub fn address(version: &str, file: &str) -> Option<String> {
    address_for(&feed(), version, file)
}

fn address_for(feed: &str, version: &str, file: &str) -> Option<String> {
    let v = clean_version(version).filter(|v| v == version)?;
    if file != MANIFEST && !picture_name(file) {
        return None;
    }
    // le serveur d'essai local joue aussi raw.githubusercontent.com, sous /raw
    let host = if local(feed) { format!("{}/raw", origin(feed)) } else { "https://raw.githubusercontent.com".into() };
    Some(format!("{host}/{REPO}/v{v}/docs/whatsnew/{v}/{file}"))
}

/// Lit un fichier de nouveautés d'une version (le manifeste ou une image), d'au plus `max` octets.
pub fn file(version: &str, name: &str, max: usize) -> Result<Vec<u8>, String> {
    let url = address(version, name).ok_or("refused name")?;
    capped(&url, &LIMITS, max, PER_FILE)
}

/// Le texte des notes de la version publiée sur GitHub (du Markdown, à montrer comme un texte).
pub fn notes(version: &str) -> Result<String, String> {
    let v = clean_version(version).ok_or("refused version")?;
    let feed = feed();
    let url = if local(&feed) { format!("{}/releases/tags/v{v}", origin(&feed)) } else { format!("https://api.github.com/repos/{REPO}/releases/tags/v{v}") };
    let body = capped(&url, &LIMITS, NOTES_MAX, PER_FILE)?;
    let j: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    j["body"].as_str().filter(|b| !b.trim().is_empty()).map(String::from).ok_or_else(|| "no notes".into())
}

/// Les versions qui ont des nouveautés, telles que le dépôt les range au tag de `version` : les noms des dossiers de
/// docs/whatsnew (une seule requête à l'API de GitHub). Seuls les noms de version propres sont gardés.
pub fn versions(version: &str) -> Result<Vec<String>, String> {
    let v = clean_version(version).filter(|v| v == version).ok_or("refused version")?;
    let feed = feed();
    let url = if local(&feed) {
        format!("{}/contents/docs/whatsnew?ref=v{v}", origin(&feed))
    } else {
        format!("https://api.github.com/repos/{REPO}/contents/docs/whatsnew?ref=v{v}")
    };
    folders(&capped(&url, &LIMITS, LIST_MAX, PER_FILE)?)
}

/// Les dossiers nommés comme une version, dans la réponse de l'API (une liste d'entrées `{"name", "type"}`).
fn folders(body: &[u8]) -> Result<Vec<String>, String> {
    let j: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    let list = j.as_array().ok_or("not a folder")?;
    let name = |e: &Value| e["name"].as_str().filter(|n| e["type"] == "dir" && clean_version(n).as_deref() == Some(*n)).map(String::from);
    Ok(list.iter().take(1000).filter_map(name).collect())
}

/// La page de la version sur GitHub, à ouvrir dans le navigateur.
pub fn release_page(version: &str) -> Option<String> {
    clean_version(version).map(|v| format!("https://github.com/{REPO}/releases/tag/v{v}"))
}

/// Les notes de version sur le site, ouvertes à cette version (sans version reconnue : en haut de la page).
pub fn notes_page(version: &str) -> String {
    match clean_version(version) {
        Some(v) => format!("{NOTES}#v{v}"),
        None => NOTES.to_string(),
    }
}

/// La page des notes de version du site (en anglais ou en français, lisible sans compte GitHub).
pub const NOTES: &str = "https://plumeweb.netlify.app/notes";

/// Les essais remplacent GitHub par un serveur local.
pub fn test_feed() -> bool {
    std::env::var("PLUME_UPDATE_FEED").is_ok_and(|u| local(&u))
}

/// GET sans redirection, sans nouvel essai, d'au plus `max` octets et au plus `per_file` de durée.
fn capped(url: &str, lim: &Limits, max: usize, per_file: Duration) -> Result<Vec<u8>, String> {
    capped_once(url, lim, max, per_file).map_err(|f| f.to_string())
}

fn capped_once(url: &str, lim: &Limits, max: usize, per_file: Duration) -> Result<Vec<u8>, Fail> {
    let start = Instant::now();
    let large = || Fail::Other("file too large".into());
    let c = open(url, lim, INTERNET_FLAG_NO_AUTO_REDIRECT, "*/*")?;
    match c.num(HTTP_QUERY_STATUS_CODE) {
        Some(200) => {}
        Some(code) => return Err(Fail::Http(code)),
        None => return Err(Fail::Dropped),
    }
    let size = c.num(HTTP_QUERY_CONTENT_LENGTH);
    if size.is_some_and(|s| s as usize > max) {
        return Err(large());
    }
    let last = |e: windows::core::Error| Fail::wininet(WIN32_ERROR::from_error(&e).map_or(0, |w| w.0));
    let (mut out, mut buf) = (Vec::new(), vec![0u8; 16 * 1024]);
    loop {
        // seulement ce qui est déjà arrivé : une lecture n'attend jamais plus que le délai de réception
        let (mut ready, mut n) = (0u32, 0u32);
        unsafe { InternetQueryDataAvailable(c.req.0, Some(&mut ready), 0, None) }.map_err(last)?;
        if ready == 0 {
            break;
        }
        unsafe { InternetReadFile(c.req.0, buf.as_mut_ptr() as _, ready.min(buf.len() as u32), &mut n) }.map_err(last)?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n as usize]);
        if out.len() > max {
            return Err(large());
        }
        if start.elapsed() > per_file {
            return Err(Fail::Timeout);
        }
    }
    if size.is_some_and(|s| out.len() < s as usize) {
        return Err(Fail::Dropped);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    const GH: &str = "https://api.github.com/repos/shxmacrypto/Plume/releases/latest";

    #[test]
    fn versions_are_digits_and_dots() {
        assert_eq!(clean_version("v1.3.0").as_deref(), Some("1.3.0"));
        assert_eq!(clean_version("1.3").as_deref(), Some("1.3"));
        for bad in ["", "v", "1", "1.3.0-beta", "1..3", "../1.3", "1.3.0/..", "1.3.0\\x", "1.3.0?x", "1.3.0 ", "a.b.c", "1.2.3.4.5", "123456.1", "vv1.3.0"] {
            assert_eq!(clean_version(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_this_host_and_folder() {
        let a = |f: &str| address_for(GH, "1.3.0", f);
        let base = format!("https://raw.githubusercontent.com/{REPO}/v1.3.0/docs/whatsnew/1.3.0/");
        assert_eq!(a("whatsnew.json"), Some(format!("{base}whatsnew.json")));
        assert_eq!(a("jam-dark.png"), Some(format!("{base}jam-dark.png")));
        for bad in [
            "https://evil.example/x.png",
            "//evil.example/x.png",
            "../x.png",
            "a/b.png",
            "a\\b.png",
            "x.png?y",
            "x.exe",
            "x.webp",
            "x.svg",
            ".png",
            "x",
            "X.PNG",
            "x%2e.png",
            "x.png.exe",
            "con:.png",
            "other.json",
        ] {
            assert_eq!(a(bad), None, "{bad}");
        }
        assert_eq!(address_for(GH, "v1.3.0", "whatsnew.json"), None);
        assert_eq!(address_for(GH, "1.3.0/../../x", "whatsnew.json"), None);
        assert!(address_for("http://127.0.0.1:4810/latest.json", "1.3.0", "a.png").unwrap().starts_with("http://127.0.0.1:4810/raw/"));
        assert_eq!(release_page("v1.3.0").unwrap(), format!("https://github.com/{REPO}/releases/tag/v1.3.0"));
        assert_eq!(notes_page("v1.4.0"), "https://plumeweb.netlify.app/notes#v1.4.0");
        assert_eq!(notes_page("1.10.2"), "https://plumeweb.netlify.app/notes#v1.10.2");
        assert_eq!(notes_page("v1.4<script>"), "https://plumeweb.netlify.app/notes");
        assert_eq!(release_page("<x>"), None);
    }

    #[test]
    fn folders_are_versions() {
        let body = br#"[{"name":"1.3.0","type":"dir"},{"name":"README.md","type":"file"},{"name":"1.10.2","type":"dir"},
            {"name":"1.3.1","type":"file"},{"name":"../x","type":"dir"},{"name":"v1.4.0","type":"dir"},{"type":"dir"},7,
            {"name":"1.3.2","type":"dir"}]"#;
        assert_eq!(folders(body).unwrap(), ["1.3.0", "1.10.2", "1.3.2"]);
        assert!(folders(br#"{"message":"API rate limit exceeded"}"#).is_err());
        assert!(folders(b"<html>").is_err());
        assert_eq!(folders(b"[]").unwrap(), Vec::<String>::new());
    }

    /// Répond `head`, puis `times` fois `chunk`.
    fn serve(head: &'static str, chunk: Vec<u8>, times: usize, pause: Duration) -> String {
        let srv = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/f", srv.local_addr().unwrap().port());
        std::thread::spawn(move || {
            for mut s in srv.incoming().flatten() {
                let _ = s.read(&mut [0u8; 4096]);
                let _ = s.write_all(head.as_bytes());
                for _ in 0..times {
                    if s.write_all(&chunk).is_err() {
                        break;
                    }
                    let _ = s.flush();
                    std::thread::sleep(pause);
                }
            }
        });
        url
    }

    #[test]
    fn limits_hold() {
        let _one = crate::tests::one_at_a_time();
        let lim = Limits { connect: 2_000, send: 2_000, recv: 3_000, pause: Duration::ZERO };
        let get = |url: &str, max: usize, t: u64| capped(url, &lim, max, Duration::from_millis(t));
        // ce qui tient dans la limite arrive en entier
        let u = serve("HTTP/1.1 200 OK\r\nContent-Length: 1000\r\nConnection: close\r\n\r\n", vec![7; 1000], 1, Duration::ZERO);
        assert_eq!(get(&u, 1000, 9000).unwrap(), vec![7u8; 1000]);
        // une taille annoncée trop grande, ou pas annoncée du tout
        let u = serve("HTTP/1.1 200 OK\r\nContent-Length: 5000\r\nConnection: close\r\n\r\n", vec![7; 5000], 1, Duration::ZERO);
        assert_eq!(get(&u, 1000, 9000).unwrap_err(), "file too large");
        let u = serve("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n", vec![7; 4000], 50, Duration::ZERO);
        assert_eq!(get(&u, 1000, 9000).unwrap_err(), "file too large");
        // une redirection n'est jamais suivie
        let u = serve("HTTP/1.1 302 Found\r\nLocation: http://evil.example/x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", vec![], 0, Duration::ZERO);
        assert_eq!(get(&u, 1000, 9000).unwrap_err(), "HTTP 302");
        // au compte-gouttes : abandonné au bout de la durée prévue, pas à la fin
        let u = serve("HTTP/1.1 200 OK\r\nContent-Length: 900\r\nConnection: close\r\n\r\n", vec![7; 1], 900, Duration::from_millis(50));
        let t = Instant::now();
        assert!(get(&u, 1000, 800).is_err());
        assert!(t.elapsed() < Duration::from_secs(12), "{:?}", t.elapsed());
    }
}
