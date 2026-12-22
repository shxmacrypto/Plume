//! Ce qu'il y a de nouveau dans une version : le petit manifeste et les images rangés dans le dépôt, au tag de la version
//! (`docs/whatsnew/<version>/`), et à défaut le texte des notes de version que GitHub donne déjà.
//!
//! Ce n'est que de la décoration : rien de ce qui est lu ici ne choisit, ne télécharge ni ne vérifie l'installeur (c'est
//! [`crate::latest`], [`crate::download`] et leur SHA-256). Les adresses sont construites ici, jamais lues dans un
//! fichier : https, raw.githubusercontent.com, ce dépôt, le tag de la version, ce dossier, un nom de fichier simple.
//! Les redirections sont refusées, chaque fichier a une taille et une durée maximales.
//!
//! The optional video of a version is the exception to the folder: it is an asset of the version's release
//! (github.com/<repo>/releases/download/v<version>/<name>.mp4), downloaded only when the person plays it, into a file,
//! with GitHub's redirection to its file servers followed by hand (https, GitHub's hosts only).

use super::*;
use std::io::Write;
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

/// The video of a version: at most 128 MB (two minutes of 1080p at 8 Mbit/s; a showcase of 3 to 4 Mbit/s weighs 25 to
/// 60 MB), downloaded in at most ten minutes, and given up when nothing arrives for 16 s (WinINet counts in 4 s steps).
pub const VIDEO_MAX: u64 = 128 << 20;
const VIDEO_TIME: Duration = Duration::from_secs(10 * 60);
const VIDEO_LIMITS: Limits = Limits { connect: 8_000, send: 8_000, recv: 16_000, pause: Duration::ZERO };
/// GitHub sends a release asset from its file servers: one redirection, two at most; more is a loop.
const VIDEO_HOPS: usize = 3;

/// Le numéro d'une version (« v1.3.0 » ou « 1.3.0 ») s'il n'est fait que de chiffres et de points : deux à quatre
/// nombres d'au plus cinq chiffres. Tout le reste est refusé (il finit dans une adresse et dans un nom de dossier).
pub fn clean_version(tag: &str) -> Option<String> {
    let v = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    let parts: Vec<&str> = v.split('.').collect();
    let ok = |p: &&str| !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit());
    ((2..=4).contains(&parts.len()) && parts.iter().all(ok)).then(|| v.to_string())
}

/// Le nom d'une image : minuscules, chiffres, tirets (- et _), une seule extension (.png, .jpg ou .jpeg). Pas de dossier, pas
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

/// The name of a version's video: small letters, digits, `-` and `_`, then `.mp4`. No folder, no address.
pub fn video_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".mp4") else { return false };
    (1..=60).contains(&stem.len()) && stem.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Where a version's video is: an asset of its release on GitHub, next to the installer (never in the repository: a
/// video would weigh on every copy of it for ever), or the same path on the local test server.
pub fn video_address(version: &str, file: &str) -> Option<String> {
    video_address_for(&feed(), version, file)
}

fn video_address_for(feed: &str, version: &str, file: &str) -> Option<String> {
    let v = clean_version(version).filter(|v| v == version)?;
    if !video_name(file) {
        return None;
    }
    let base = if local(feed) { format!("{}/releases/download/v{v}", origin(feed)) } else { format!("https://github.com/{REPO}/releases/download/v{v}") };
    Some(format!("{base}/{file}"))
}

/// Where the video may be sent from: GitHub's own servers in https (github.com, *.githubusercontent.com, where it
/// keeps release assets), or the local test server itself. No user name, no backslash, no other port.
fn redirect_ok(feed: &str, to: &str) -> bool {
    if local(feed) {
        return to.strip_prefix(&origin(feed)).is_some_and(|rest| rest.starts_with('/'));
    }
    let Some(rest) = to.strip_prefix("https://") else { return false };
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host_port.is_empty() || host_port.contains(['@', '\\']) {
        return false;
    }
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (host_port, None),
    };
    let host = host.to_ascii_lowercase();
    port.is_none_or(|p| p == "443")
        && host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
        && (host == "github.com" || (host.ends_with(".githubusercontent.com") && !host.starts_with('.')))
}

/// Why a version's video did not arrive.
#[derive(Debug, PartialEq)]
pub enum VideoFail {
    /// Larger than allowed: announced so, or past the limit while it arrived.
    TooLarge,
    /// `progress` asked to stop (the person left the screen).
    Cancelled,
    /// Anything else: no network, missing (404), cut, too slow, a redirection refused, the disk.
    Other(String),
}

/// Downloads a version's video into `to` (created or replaced), at most `max` bytes (and never more than
/// [`VIDEO_MAX`]). `progress` gets the bytes so far and the size announced after each piece, and stops everything by
/// answering false. Whatever goes wrong, `to` is removed. Gives the size.
pub fn video(version: &str, name: &str, max: u64, to: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<u64, VideoFail> {
    let feed = feed();
    let url = video_address_for(&feed, version, name).ok_or(VideoFail::Other("refused name".into()))?;
    video_from(url, &feed, &VIDEO_LIMITS, max.min(VIDEO_MAX), VIDEO_TIME, to, progress)
}

fn video_from(
    url: String,
    feed: &str,
    lim: &Limits,
    max: u64,
    time: Duration,
    to: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<u64, VideoFail> {
    let r = fetch_video(url, feed, lim, max, time, to, progress);
    if r.is_err() {
        let _ = std::fs::remove_file(to);
    }
    r
}

fn fetch_video(
    mut url: String,
    feed: &str,
    lim: &Limits,
    max: u64,
    time: Duration,
    to: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<u64, VideoFail> {
    let start = Instant::now();
    let other = |f: Fail| VideoFail::Other(f.to_string());
    let disk = |e: std::io::Error| VideoFail::Other(e.to_string());
    // the redirections are followed here, one by one, each checked (WinINet would follow them anywhere)
    let mut hops = 0;
    let c = loop {
        let c = open(&url, lim, INTERNET_FLAG_NO_AUTO_REDIRECT, "*/*").map_err(other)?;
        match c.num(HTTP_QUERY_STATUS_CODE) {
            Some(200) => break c,
            Some(301 | 302 | 303 | 307 | 308) => {
                let next = c.text(HTTP_QUERY_LOCATION).filter(|t| !t.is_empty()).ok_or(VideoFail::Other("redirection without an address".into()))?;
                let next = if next.starts_with('/') && !next.starts_with("//") { format!("{}{next}", origin(&url)) } else { next };
                if !redirect_ok(feed, &next) {
                    return Err(VideoFail::Other("refused redirection".into()));
                }
                hops += 1;
                if hops > VIDEO_HOPS {
                    return Err(VideoFail::Other("too many redirections".into()));
                }
                url = next;
            }
            Some(code) => return Err(other(Fail::Http(code))),
            None => return Err(other(Fail::Dropped)),
        }
    };
    let size = c.num(HTTP_QUERY_CONTENT_LENGTH).map(u64::from);
    if size.is_some_and(|s| s > max) {
        return Err(VideoFail::TooLarge);
    }
    let mut file = std::fs::File::create(to).map_err(disk)?;
    let last = |e: windows::core::Error| other(Fail::wininet(WIN32_ERROR::from_error(&e).map_or(0, |w| w.0)));
    let (mut got, mut buf) = (0u64, vec![0u8; 64 * 1024]);
    loop {
        // only what has arrived: a read never waits longer than the receive limit
        let (mut ready, mut n) = (0u32, 0u32);
        unsafe { InternetQueryDataAvailable(c.req.0, Some(&mut ready), 0, None) }.map_err(last)?;
        if ready == 0 {
            break;
        }
        unsafe { InternetReadFile(c.req.0, buf.as_mut_ptr() as _, ready.min(buf.len() as u32), &mut n) }.map_err(last)?;
        if n == 0 {
            break;
        }
        got += u64::from(n);
        if got > max {
            return Err(VideoFail::TooLarge);
        }
        file.write_all(&buf[..n as usize]).map_err(disk)?;
        if !progress(got, size) {
            return Err(VideoFail::Cancelled);
        }
        if start.elapsed() > time {
            return Err(other(Fail::Timeout));
        }
    }
    // the connection ended before the size announced: cut on the way
    if size.is_some_and(|s| got < s) {
        return Err(other(Fail::Dropped));
    }
    file.flush().map_err(disk)?;
    Ok(got)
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
        sync::{Arc, Mutex},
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

    // ───────────────────────── the video of a version ─────────────────────────

    #[test]
    fn video_names_and_address() {
        for good in ["a.mp4", "whatsnew-1-10-0.mp4", "intro_2.mp4", &format!("{}.mp4", "a".repeat(60))] {
            assert!(video_name(good), "{good}");
        }
        for bad in [
            "",
            ".mp4",
            "x",
            "x.MP4",
            "X.mp4",
            "x.mov",
            "x.mkv",
            "x.webm",
            "x.png",
            "x.mp4.exe",
            "x.exe",
            "../x.mp4",
            "a/b.mp4",
            "a\\b.mp4",
            "https://evil.example/x.mp4",
            "//evil.example/x.mp4",
            "x.mp4?y",
            "x%2e.mp4",
            "con:.mp4",
            "x .mp4",
            &format!("{}.mp4", "a".repeat(61)),
        ] {
            assert!(!video_name(bad), "{bad}");
        }
        // a video is not a picture, a picture is not a video
        assert!(!picture_name("x.mp4") && !video_name("x.jpg"));
        assert_eq!(video_address_for(GH, "1.10.0", "intro.mp4"), Some(format!("https://github.com/{REPO}/releases/download/v1.10.0/intro.mp4")));
        assert_eq!(
            video_address_for("http://127.0.0.1:4810/latest.json", "1.10.0", "intro.mp4").as_deref(),
            Some("http://127.0.0.1:4810/releases/download/v1.10.0/intro.mp4")
        );
        for (v, f) in [("v1.10.0", "intro.mp4"), ("1.10.0/../../x", "intro.mp4"), ("1.10.0", "../intro.mp4"), ("1.10.0", "intro.png"), ("", "intro.mp4")] {
            assert_eq!(video_address_for(GH, v, f), None, "{v} {f}");
        }
    }

    /// GitHub answers a release asset with a redirection to its own file servers: only those are followed.
    #[test]
    fn video_redirects_stay_with_github() {
        let local = "http://127.0.0.1:4810/latest.json";
        for good in [
            "https://release-assets.githubusercontent.com/github-production-release-asset/1/2?sp=r&sig=x",
            "https://objects.githubusercontent.com/github-production-release-asset-2e65be/1/2",
            "https://github.com/shxmacrypto/Plume/releases/download/v1.10.0/intro.mp4",
            "https://OBJECTS.githubusercontent.com:443/x",
        ] {
            assert!(redirect_ok(GH, good), "{good}");
        }
        for bad in [
            "http://objects.githubusercontent.com/x",
            "https://evil.example/x.mp4",
            "https://githubusercontent.com.evil.example/x",
            "https://evil.example/.githubusercontent.com/x",
            "https://objects.githubusercontent.com@evil.example/x",
            "https://user@objects.githubusercontent.com/x",
            "https://objects.githubusercontent.com\\@evil.example/x",
            "https://evilgithub.com/x",
            "https://github.com.evil.example/x",
            "https://objects.githubusercontent.com:x/y",
            "/relative/x.mp4",
            "",
            "http://127.0.0.1:4810/x.mp4",
        ] {
            assert!(!redirect_ok(GH, bad), "{bad}");
        }
        // the test server: only itself, never the Internet
        assert!(redirect_ok(local, "http://127.0.0.1:4810/elsewhere/x.mp4"));
        for bad in ["http://127.0.0.1:4811/x.mp4", "https://objects.githubusercontent.com/x", "http://127.0.0.1:4810@evil.example/x"] {
            assert!(!redirect_ok(local, bad), "{bad}");
        }
    }

    /// What the test server answers for a path.
    #[derive(Clone)]
    enum Route {
        /// 200, the size announced, all of it
        Body(Vec<u8>),
        /// 200, no size announced: `times` × `chunk`, then the connection is closed
        Unsized(Vec<u8>, usize),
        /// 200, the whole size announced, only the first `n` bytes sent, then the connection is closed
        Cut(Vec<u8>, usize),
        /// this code, nothing else
        Code(u32),
        /// 302 to this address (a path: on the same server)
        Moved(String),
        /// 200, `n` bytes announced, one byte every `pause`
        Drip(usize, Duration),
    }

    /// A server that answers each path with its route; the paths asked for are counted.
    fn routes(list: Vec<(&'static str, Route)>) -> (String, Arc<Mutex<Vec<String>>>) {
        let srv = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", srv.local_addr().unwrap().port());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        let origin = base.clone();
        std::thread::spawn(move || {
            for s in srv.incoming().flatten() {
                let (list, log, origin) = (list.clone(), log.clone(), origin.clone());
                std::thread::spawn(move || {
                    let mut s = s;
                    let mut req = [0u8; 4096];
                    let n = s.read(&mut req).unwrap_or(0);
                    let path = String::from_utf8_lossy(&req[..n]).split_whitespace().nth(1).unwrap_or("").to_string();
                    log.lock().unwrap().push(path.clone());
                    let head = |code: u32, len: Option<usize>| match len {
                        Some(l) => format!("HTTP/1.1 {code} X\r\nContent-Length: {l}\r\nConnection: close\r\n\r\n"),
                        None => format!("HTTP/1.1 {code} X\r\nConnection: close\r\n\r\n"),
                    };
                    let Some((_, route)) = list.into_iter().find(|(p, _)| *p == path) else {
                        let _ = s.write_all(head(404, Some(0)).as_bytes());
                        return;
                    };
                    match route {
                        Route::Body(b) => {
                            let _ = s.write_all(head(200, Some(b.len())).as_bytes()).and_then(|_| s.write_all(&b));
                        }
                        Route::Unsized(chunk, times) => {
                            let _ = s.write_all(head(200, None).as_bytes());
                            for _ in 0..times {
                                if s.write_all(&chunk).is_err() {
                                    break;
                                }
                            }
                        }
                        Route::Cut(b, k) => {
                            let _ = s.write_all(head(200, Some(b.len())).as_bytes()).and_then(|_| s.write_all(&b[..k]));
                        }
                        Route::Code(c) => {
                            let _ = s.write_all(head(c, Some(0)).as_bytes());
                        }
                        Route::Moved(to) => {
                            let to = if to.starts_with('/') { format!("{origin}{to}") } else { to };
                            let _ = write!(s, "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        }
                        Route::Drip(k, pause) => {
                            let _ = s.write_all(head(200, Some(k)).as_bytes());
                            for _ in 0..k {
                                if s.write_all(&[7]).and_then(|_| s.flush()).is_err() {
                                    break;
                                }
                                std::thread::sleep(pause);
                            }
                        }
                    }
                });
            }
        });
        (base, asked)
    }

    /// The video arrives in a file, piece by piece, within its size and its time; whatever goes wrong leaves no file.
    #[test]
    fn video_download_limits() {
        let _one = crate::tests::one_at_a_time();
        let lim = Limits { connect: 2_000, send: 2_000, recv: 3_000, pause: Duration::ZERO };
        let body: Vec<u8> = (0..300_000u32).map(|i| (i % 249) as u8).collect();
        let (base, asked) = routes(vec![
            ("/full.mp4", Route::Body(body.clone())),
            ("/big.mp4", Route::Body(vec![1; 5000])),
            ("/endless.mp4", Route::Unsized(vec![2; 4096], 100)),
            ("/cut.mp4", Route::Cut(body.clone(), 100_000)),
            ("/gone.mp4", Route::Code(404)),
            ("/moved.mp4", Route::Moved("/full.mp4".into())),
            ("/away.mp4", Route::Moved("http://127.0.0.1:9/x.mp4".into())),
            ("/loop.mp4", Route::Moved("/loop.mp4".into())),
            ("/drip.mp4", Route::Drip(400, Duration::from_millis(40))),
        ]);
        let feed = format!("{base}/latest.json");
        let dir = std::env::temp_dir().join(format!("plume-video-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let to = dir.join("v.part");
        let get = |path: &str, max: u64, time: Duration, seen: &mut Vec<(u64, Option<u64>)>| {
            let r = video_from(format!("{base}{path}"), &feed, &lim, max, time, &to, &mut |got, total| {
                seen.push((got, total));
                true
            });
            (r, to.exists())
        };
        let long = Duration::from_secs(20);
        // the whole file, written as it comes, with its progress
        let mut seen = vec![];
        let (r, left) = get("/full.mp4", 1 << 20, long, &mut seen);
        assert_eq!(r, Ok(body.len() as u64));
        assert!(left && std::fs::read(&to).unwrap() == body);
        assert_eq!(seen.last(), Some(&(body.len() as u64, Some(body.len() as u64))));
        assert!(seen.len() > 1 && seen.windows(2).all(|w| w[0].0 <= w[1].0), "{seen:?}");
        std::fs::remove_file(&to).unwrap();
        // too large: refused on its announced size, or as soon as it passes the limit; nothing stays on the disk
        assert_eq!(get("/big.mp4", 1000, long, &mut vec![]), (Err(VideoFail::TooLarge), false));
        assert_eq!(get("/endless.mp4", 100_000, long, &mut vec![]), (Err(VideoFail::TooLarge), false));
        // cut in the middle, missing, a redirection elsewhere or in a loop: an error, no file
        let (r, left) = get("/cut.mp4", 1 << 20, long, &mut vec![]);
        assert!(matches!(r, Err(VideoFail::Other(_))) && !left, "{r:?}");
        assert_eq!(get("/gone.mp4", 1 << 20, long, &mut vec![]), (Err(VideoFail::Other("HTTP 404".into())), false));
        let (r, left) = get("/away.mp4", 1 << 20, long, &mut vec![]);
        assert_eq!((r, left), (Err(VideoFail::Other("refused redirection".into())), false));
        let (r, left) = get("/loop.mp4", 1 << 20, long, &mut vec![]);
        assert_eq!((r, left), (Err(VideoFail::Other("too many redirections".into())), false));
        assert!(!asked.lock().unwrap().iter().any(|p| p == "/x.mp4"), "the redirection elsewhere was followed");
        // a redirection on the same server (GitHub to its file servers, here)
        let (r, left) = get("/moved.mp4", 1 << 20, long, &mut vec![]);
        assert_eq!((r, left), (Ok(body.len() as u64), true));
        std::fs::remove_file(&to).unwrap();
        // the person leaves: stopped at once, no file
        let r = video_from(format!("{base}/full.mp4"), &feed, &lim, 1 << 20, long, &to, &mut |_, _| false);
        assert_eq!((r, to.exists()), (Err(VideoFail::Cancelled), false));
        // a trickle: given up at the end of the time allowed, not at the end of the file
        let t = Instant::now();
        let (r, left) = get("/drip.mp4", 1 << 20, Duration::from_millis(900), &mut vec![]);
        assert!(matches!(r, Err(VideoFail::Other(_))) && !left, "{r:?}");
        assert!(t.elapsed() < Duration::from_secs(8), "{:?}", t.elapsed());
        // never anywhere but the address given: a bad name or version asks for nothing
        let n = asked.lock().unwrap().len();
        assert!(video("1.10.0/../x", "intro.mp4", 1 << 20, &to, &mut |_, _| true).is_err());
        assert!(video("1.10.0", "../intro.mp4", 1 << 20, &to, &mut |_, _| true).is_err());
        assert_eq!(asked.lock().unwrap().len(), n);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
