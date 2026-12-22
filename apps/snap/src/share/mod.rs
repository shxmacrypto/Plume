//! Sharing with a link. This is the only thing in Plume Snap that leaves the PC, and only when the person presses Share:
//! the file goes to Plume's own server, which gives a link and erases the file after 7 days. The key that erases it
//! before stays on this PC, encrypted for this Windows account.
//!
//! The server's answers are not trusted: their size is limited, a link is only accepted when it is one of the server
//! itself, and no redirection is followed.

pub mod front;
mod http;

use crate::{files, msg, pic, record};
use http::{Reply, Trouble};
use serde::Deserialize;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

/// Plume's server.
const BASE: &str = "https://plume-snap.sxhmacrypto.workers.dev";
/// The server is on: before that, no button and no request.
const SHARE_LIVE: bool = false;

/// Where to share, if it can be done.
pub fn base() -> Option<String> {
    #[cfg(feature = "test-hook")]
    if let Ok(b) = std::env::var("PLUME_SNAP_SHARE") {
        return b.strip_prefix("http://127.0.0.1:").and_then(|p| p.parse::<u16>().ok()).map(|p| format!("http://127.0.0.1:{p}"));
    }
    SHARE_LIVE.then(|| BASE.to_string())
}

/// Why it did not work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// No connection to the server.
    Offline,
    /// Too many files sent in a short time.
    Rate,
    /// The server has no more room today.
    Full,
    /// Sharing is stopped on the server.
    Closed,
    /// The link was already erased.
    Gone,
    /// This kind of file is not taken.
    Type,
    /// Its size, and what the server takes, in bytes.
    TooBig(u64, u64),
    /// The file cannot be read.
    File,
    /// Anything else the server said.
    Server,
}

/// How it goes.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// From 0 to 1; below 0, the file is being prepared.
    Going(u64, f32),
    Done {
        id: u64,
        url: String,
        key: String,
        end: i64,
    },
    Failed(u64, Why),
    Erased(u64),
    NotErased(u64, Why),
}

/// What is sent: a capture of the history.
#[derive(Clone, Debug)]
pub struct Send {
    pub id: u64,
    pub file: PathBuf,
    pub video: bool,
    pub size: (u32, u32),
    pub secs: u32,
    /// Made smaller first, to fit.
    pub lighter: bool,
    /// Where a copy may be prepared.
    pub work: PathBuf,
}

#[derive(Deserialize)]
struct Status {
    open: bool,
    max_photo: u64,
    max_video: u64,
}

#[derive(Deserialize)]
struct Made {
    id: String,
    url: String,
    delete: String,
    expires: i64,
}

#[derive(Deserialize, Default)]
struct Refused {
    #[serde(default)]
    error: String,
}

fn why(r: &Reply, size: u64, limit: u64) -> Why {
    let e: Refused = serde_json::from_slice(&r.body).unwrap_or_default();
    match e.error.as_str() {
        "type" => Why::Type,
        "too_big" => Why::TooBig(size, limit),
        "rate" => Why::Rate,
        "full" => Why::Full,
        "closed" => Why::Closed,
        "gone" | "auth" => Why::Gone,
        _ => Why::Server,
    }
}

fn plain(s: &str, most: usize) -> bool {
    !s.is_empty() && s.len() <= most && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// The link the server gave, only if it is one of its own.
fn link(base: &str, m: &Made) -> bool {
    let path = m.url.strip_prefix(base).and_then(|p| p.strip_prefix('/')).unwrap_or("");
    path.len() <= 100 && path.split('/').all(|p| plain(p, 80) && p.trim_matches('.') == p) && plain(&m.id, 64) && plain(&m.delete, 200)
}

/// The identifier in a link: its last part, without an extension.
pub fn id_of(url: &str) -> Option<&str> {
    let last = url.rsplit('/').next()?;
    let id = last.split('.').next()?;
    plain(id, 64).then_some(id)
}

/// Sends in the background; the news come as messages. Setting the flag gives up.
pub fn send(s: Send) -> Arc<AtomicBool> {
    let stop = Arc::new(AtomicBool::new(false));
    let c = stop.clone();
    std::thread::spawn(move || {
        pic::init_thread();
        let id = s.id;
        let r = upload(&s, &c, &|p| msg::post(msg::Msg::Share(News::Going(id, p))));
        // (given up: the window already knows)
        if c.load(Relaxed) {
            // the server may have finished meanwhile: what nobody will have the link of goes
            if let (Some(b), Ok(News::Done { url, key, .. })) = (base(), &r) {
                let _ = erase(&b, url, key);
            }
            return;
        }
        msg::post(msg::Msg::Share(r.unwrap_or_else(|w| News::Failed(id, w))));
    });
    stop
}

/// Erases a shared file from the server, in the background.
pub fn forget(id: u64, url: String, key: String) {
    std::thread::spawn(move || {
        let r = base().ok_or(Why::Closed).and_then(|b| erase(&b, &url, &key));
        msg::post(msg::Msg::Share(match r {
            // (erased already: the same for the person)
            Ok(()) | Err(Why::Gone) => News::Erased(id),
            Err(w) => News::NotErased(id, w),
        }));
    });
}

fn erase(base: &str, url: &str, key: &str) -> Result<(), Why> {
    let id = id_of(url).ok_or(Why::Gone)?;
    let r = http::ask("DELETE", &format!("{base}/api/{id}"), &[("Authorization", &format!("Bearer {key}"))], &[], &|_| true).map_err(|_| Why::Offline)?;
    match r.status {
        200..=299 => Ok(()),
        404 | 410 => Err(Why::Gone),
        _ => Err(why(&r, 0, 0)),
    }
}

/// A copy to send, erased when it is no longer needed.
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn upload(s: &Send, stop: &AtomicBool, tell: &dyn Fn(f32)) -> Result<News, Why> {
    let base = base().ok_or(Why::Closed)?;
    tell(-1.0);
    let r = http::ask("GET", &format!("{base}/api/status"), &[], &[], &|_| true).map_err(|_| Why::Offline)?;
    let st: Status = serde_json::from_slice(&r.body).ok().filter(|_| r.status == 200).ok_or(Why::Server)?;
    if !st.open {
        return Err(Why::Closed);
    }
    let limit = if s.video { st.max_video } else { st.max_photo };
    let (kind, bytes) = if s.video { ("video/mp4", video(s, limit)?) } else { photo(s, limit)? };
    if bytes.len() as u64 > limit {
        return Err(Why::TooBig(bytes.len() as u64, limit));
    }
    let mut head = vec![("Content-Type", kind.to_string()), ("X-Plume-Snap", "1".into()), ("X-Size", format!("{}x{}", s.size.0, s.size.1))];
    if s.video {
        head.push(("X-Duration", s.secs.max(1).to_string()));
    }
    let head: Vec<(&str, &str)> = head.iter().map(|(a, b)| (*a, b.as_str())).collect();
    let go = |p: f32| {
        tell(p);
        !stop.load(Relaxed)
    };
    let r = http::ask("POST", &format!("{base}/api/upload"), &head, &bytes, &go).map_err(|e| match e {
        Trouble::Stopped | Trouble::Net => Why::Offline,
    })?;
    if r.status != 201 {
        return Err(why(&r, bytes.len() as u64, limit));
    }
    let m: Made = serde_json::from_slice(&r.body).ok().filter(|m| link(&base, m)).ok_or(Why::Server)?;
    if s.video {
        poster(&base, &m, &s.file);
    }
    Ok(News::Done { id: s.id, url: m.url, key: m.delete, end: m.expires })
}

/// The first picture of a video, for the preview of the link. Without it the link works all the same.
fn poster(base: &str, m: &Made, file: &Path) {
    let jpeg = record::picture_of(file, 1280).and_then(|p| pic::smaller(&p, 1280)).and_then(|p| pic::encode(&p, pic::Format::Jpeg(82)));
    if let Some(j) = jpeg.filter(|j| j.len() < 1_000_000) {
        let key = format!("Bearer {}", m.delete);
        let _ = http::ask("PUT", &format!("{base}/api/{}/poster", m.id), &[("Content-Type", "image/jpeg"), ("Authorization", &key)], &j, &|_| true);
    }
}

/// The picture, drawn again: nothing but its pixels leaves (no date, no place, no name).
fn photo(s: &Send, limit: u64) -> Result<(&'static str, Vec<u8>), Why> {
    let b = pic::load(&s.file).ok_or(Why::File)?;
    if !s.lighter {
        let jpeg = matches!(pic::Format::of(&s.file, 92), pic::Format::Jpeg(_));
        let how = if jpeg { pic::Format::Jpeg(92) } else { pic::Format::Png };
        return Ok((if jpeg { "image/jpeg" } else { "image/png" }, pic::encode(&b, how).ok_or(Why::File)?));
    }
    // JPEG, a little less fine each time, then smaller
    let mut out = vec![];
    for (long, q) in [(u32::MAX, 92), (u32::MAX, 84), (3840, 84), (2560, 80), (1920, 76)] {
        out = pic::smaller(&b, long).and_then(|p| pic::encode(&p, pic::Format::Jpeg(q))).ok_or(Why::File)?;
        if out.len() as u64 <= limit {
            break;
        }
    }
    Ok(("image/jpeg", out))
}

/// The video with its index first (a browser plays it at once), made lighter if asked.
fn video(s: &Send, limit: u64) -> Result<Vec<u8>, Why> {
    let size = std::fs::metadata(&s.file).map_err(|_| Why::File)?.len();
    let mut file = s.file.clone();
    let mut _light = None;
    if s.lighter {
        let _ = std::fs::create_dir_all(&s.work);
        let t = Temp(files::free_path(&s.work, &format!("share-{}", s.id), "mp4"));
        // (a margin: an encoder does not keep exactly to what it is asked)
        record::mf::Session::start().and_then(|_m| record::mf::lighter(&s.file, &t.0, limit * 88 / 100)).map_err(|_| Why::File)?;
        file = t.0.clone();
        _light = Some(t);
    } else if size > limit {
        return Err(Why::TooBig(size, limit));
    }
    front::read(&file).ok_or(Why::File)
}

/// The days left of a link that ends at `end` (seconds since 1970): 0 when it has ended.
pub fn days_left(end: i64, now: i64) -> u32 {
    ((end - now).max(0) as u64).div_ceil(86_400) as u32
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Encrypts the key of a link for this Windows account, as text for the history.
pub fn seal(key: &str) -> Option<String> {
    let out = dpapi(key.as_bytes(), true)?;
    Some(out.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn unseal(s: &str) -> Option<String> {
    if !s.len().is_multiple_of(2) || !s.is_ascii() || s.len() > 10_000 {
        return None;
    }
    let raw: Option<Vec<u8>> = (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect();
    String::from_utf8(dpapi(&raw?, false)?).ok()
}

fn dpapi(bytes: &[u8], lock: bool) -> Option<Vec<u8>> {
    use windows::{
        Win32::{
            Foundation::{HLOCAL, LocalFree},
            Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData},
        },
        core::w,
    };
    let input = CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if lock {
            CryptProtectData(&input, w!("Plume Snap"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        } else {
            CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        }
        // SAFETY: Windows wrote `cbData` bytes there, freed just after
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
        Some(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(url: &str) -> Made {
        Made { id: "aB3-x_9".into(), url: url.into(), delete: "k".repeat(40), expires: 5 }
    }

    /// Only a link of the server itself is shown, copied or opened.
    #[test]
    fn a_link_from_elsewhere_is_refused() {
        assert!(link(BASE, &made(&format!("{BASE}/aB3-x_9"))) && link(BASE, &made(&format!("{BASE}/v/aB3-x_9.mp4"))));
        for bad in [
            "https://evil.example/aB3".to_string(),
            format!("{BASE}.evil.example/a"),
            format!("{BASE}@evil.example/a"),
            BASE.to_string(),
            format!("{BASE}/"),
            format!("{BASE}/../x"),
            format!("{BASE}/a?b=c"),
            format!("{BASE}/a\" onload"),
            format!("{BASE}//x"),
        ] {
            assert!(!link(BASE, &made(&bad)), "{bad}");
        }
        assert_eq!(id_of(&format!("{BASE}/v/aB3-x_9.mp4")), Some("aB3-x_9"));
    }

    #[test]
    fn every_refusal_has_a_reason() {
        let r = |e: &str| Reply { status: 400, body: format!("{{\"error\":\"{e}\"}}").into_bytes() };
        for (e, w) in [("type", Why::Type), ("rate", Why::Rate), ("full", Why::Full), ("closed", Why::Closed), ("gone", Why::Gone), ("bad", Why::Server)] {
            assert_eq!(why(&r(e), 0, 0), w);
        }
        assert_eq!(why(&r("too_big"), 9, 5), Why::TooBig(9, 5));
        assert_eq!(why(&Reply { status: 502, body: b"<html>".to_vec() }, 0, 0), Why::Server);
    }

    #[test]
    fn the_key_is_kept_encrypted() {
        let s = seal("secret-key").unwrap();
        assert!(!s.contains("secret") && s.len() > 100);
        assert_eq!(unseal(&s).as_deref(), Some("secret-key"));
        assert!(unseal("zz").is_none() && unseal("abc").is_none() && unseal("é9").is_none());
    }

    #[test]
    fn days() {
        assert_eq!([days_left(7 * 86_400, 0), days_left(86_401, 0), days_left(5, 0), days_left(0, 9)], [7, 2, 1, 0]);
    }

    /// Nothing is sent anywhere until the lead turns it on.
    #[test]
    fn off_until_the_server_is_there() {
        assert!(SHARE_LIVE || base().is_none() || cfg!(feature = "test-hook"));
        assert!(BASE.starts_with("https://"));
    }
}
