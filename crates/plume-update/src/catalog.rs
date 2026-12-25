//! `apps.json`, published next to PlumeSetup.exe since 2.0.0 (build.ps1 writes it, release.ps1 uploads it): the
//! suite's version and, for each app, its own version and its program's size and SHA-256.
//!
//! ```json
//! {"format":1,"suite":"2.0.0","apps":{"web":{"version":"1.10.0","exe":"plume.exe","size":7340032,"sha256":"…"},…}}
//! ```
//!
//! It is read like the installer is downloaded: only from this repository's releases/download address of the tag
//! (or the local test server), at most [`MAX_BYTES`], parsed strictly. An app key this version does not know (an app
//! added later) and a field it does not know are ignored; anything wrong in an entry it knows, a suite version that
//! is not the tag's, or a format it does not know: the whole file is refused, as if it were missing. Missing (a
//! release before 2.0.0, or a failed upload): everything works as before, by the suite's tag alone.

use std::collections::BTreeMap;

/// The file's name in a release.
pub const FILE: &str = "apps.json";
/// More than this is not an `apps.json` (the real one is about 3 KB).
pub const MAX_BYTES: usize = 64 * 1024;
/// The format this version reads.
pub const FORMAT: u64 = 1;

/// The apps a release can name: key (the installer's `--install music`) and program.
pub const KEYS: [(&str, &str); 22] = [
    ("web", "plume.exe"),
    ("fex", "plume-fex.exe"),
    ("mail", "plume-mail.exe"),
    ("viewer", "plume-viewer.exe"),
    ("music", "plume-music.exe"),
    ("drop", "plume-drop.exe"),
    ("launcher", "plume-launcher.exe"),
    ("passwords", "plume-passwords.exe"),
    ("media", "plume-media.exe"),
    ("task", "plume-task.exe"),
    ("clean", "plume-clean.exe"),
    ("backup", "plume-backup.exe"),
    ("clipboard", "plume-clipboard.exe"),
    ("pdf", "plume-pdf.exe"),
    ("calendar", "plume-calendar.exe"),
    ("convert", "plume-convert.exe"),
    ("notepad", "plume-notepad.exe"),
    ("cut", "plume-cut.exe"),
    ("create", "plume-create.exe"),
    ("boost", "plume-boost.exe"),
    ("snap", "plume-snap.exe"),
    ("replay", "plume-replay.exe"),
];

/// The app whose program has this file name (`plume-fex.exe`: fex; any case). None for anything else.
pub fn key_of_exe(file_name: &str) -> Option<&'static str> {
    KEYS.iter().find(|(_, exe)| exe.eq_ignore_ascii_case(file_name)).map(|(k, _)| *k)
}

/// One app in a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub version: String,
    pub size: u64,
    /// lower case hexadecimal
    pub sha256: String,
}

/// A release's `apps.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    pub suite: String,
    pub apps: BTreeMap<String, Entry>,
}

/// "a.b.c", three numbers of at most five digits: the only form of version this file holds.
pub fn plain_version(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()))
}

fn hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Catalog {
    /// Reads `bytes` as the `apps.json` of the release `tag` (`v2.0.0` or `2.0.0`).
    pub fn parse(bytes: &[u8], tag: &str) -> Result<Catalog, String> {
        if bytes.len() > MAX_BYTES {
            return Err("apps.json is too large".into());
        }
        let text = std::str::from_utf8(bytes).map_err(|_| "apps.json is not text")?;
        let v: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("apps.json is not JSON: {e}"))?;
        let top = v.as_object().ok_or("apps.json is not an object")?;
        if top.get("format").and_then(|f| f.as_u64()) != Some(FORMAT) {
            return Err("apps.json has a format this version does not read".into());
        }
        let suite = top.get("suite").and_then(|s| s.as_str()).filter(|s| plain_version(s)).ok_or("apps.json has no suite version")?;
        let want = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
        if suite != want {
            return Err(format!("apps.json is for {suite}, not for {want}"));
        }
        let list = top.get("apps").and_then(|a| a.as_object()).ok_or("apps.json has no apps")?;
        let mut apps = BTreeMap::new();
        for (key, e) in list {
            // an app added after this version: not ours to read
            if !KEYS.iter().any(|(k, _)| k == key) {
                continue;
            }
            let bad = || format!("apps.json: the entry of {key} is wrong");
            let e = e.as_object().ok_or_else(bad)?;
            let version = e.get("version").and_then(|x| x.as_str()).filter(|x| plain_version(x)).ok_or_else(bad)?;
            let size = e.get("size").and_then(|x| x.as_u64()).filter(|s| (1..=64 << 20).contains(s)).ok_or_else(bad)?;
            let sha256 = e.get("sha256").and_then(|x| x.as_str()).filter(|x| hex64(x)).ok_or_else(bad)?;
            apps.insert(key.clone(), Entry { version: version.into(), size, sha256: sha256.to_ascii_lowercase() });
        }
        Ok(Catalog { suite: suite.into(), apps })
    }

    /// The version of the app `key` in this release, when it is newer than `own`.
    pub fn newer_for(&self, key: &str, own: &str) -> Option<String> {
        let e = self.apps.get(key)?;
        crate::newer(&e.version, own).then(|| e.version.clone())
    }
}

/// The address of a release's `apps.json` (this repository's, or the local test server's). None: `tag` is not a
/// version number.
pub fn url(tag: &str) -> Option<String> {
    Some(format!("{}/{FILE}", crate::release_base(tag)?))
}

/// The `apps.json` of the release `tag`. Ok(None): the release has none (an older release: HTTP 404). Err: it could
/// not be read (network), or it is not a valid one for this tag.
pub fn fetch(tag: &str) -> Result<Option<Catalog>, String> {
    let url = url(tag).ok_or("the release has no valid version number")?;
    fetch_from(&url, tag, &crate::NET)
}

pub(crate) fn fetch_from(url: &str, tag: &str, lim: &crate::Limits) -> Result<Option<Catalog>, String> {
    match crate::get_small(url, lim, MAX_BYTES) {
        Ok(bytes) => Catalog::parse(&bytes, tag).map(Some),
        Err(e) if e == crate::Fail::Http(404).to_string() => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn good() -> String {
        format!(
            r#"{{"format":1,"suite":"2.0.0","apps":{{"web":{{"version":"1.10.0","exe":"plume.exe","size":7340032,"sha256":"{SHA}"}},"music":{{"version":"1.9.1","size":9000000,"sha256":"{}"}},"clean":{{"version":"1.9.0","size":3000000,"sha256":"{SHA}"}}}}}}"#,
            SHA.to_uppercase()
        )
    }

    #[test]
    fn a_good_file_is_read() {
        let c = Catalog::parse(good().as_bytes(), "v2.0.0").unwrap();
        assert_eq!(c.suite, "2.0.0");
        assert_eq!(c.apps.len(), 3);
        assert_eq!(c.apps["web"], Entry { version: "1.10.0".into(), size: 7340032, sha256: SHA.into() });
        // the hash is kept in lower case
        assert_eq!(c.apps["music"].sha256, SHA);
        assert_eq!(Catalog::parse(good().as_bytes(), "2.0.0").unwrap(), c);
        // comparisons: by numbers, not by text (1.10.0 is newer than 1.9.0)
        assert_eq!(c.newer_for("web", "1.9.0").as_deref(), Some("1.10.0"));
        assert_eq!(c.newer_for("web", "1.10.0"), None);
        assert_eq!(c.newer_for("web", "1.11.0"), None, "never down");
        assert_eq!(c.newer_for("music", "1.9.0").as_deref(), Some("1.9.1"));
        assert_eq!(c.newer_for("clean", "1.9.0"), None);
        assert_eq!(c.newer_for("fex", "1.9.0"), None, "an app the release does not name");
    }

    #[test]
    fn unknown_keys_and_fields_are_ignored() {
        let text = format!(
            r#"{{"format":1,"suite":"3.0.0","note":"x","apps":{{"weather":{{"version":"banana","size":-1}},"pdf":{{"version":"1.9.2","size":5,"sha256":"{SHA}","signed":true}}}}}}"#
        );
        let c = Catalog::parse(text.as_bytes(), "v3.0.0").unwrap();
        assert_eq!(c.apps.keys().collect::<Vec<_>>(), ["pdf"]);
    }

    /// A later release brings an app this Plume Suite has never heard of: its other apps are still read, whatever the
    /// place of the new one and whatever its line holds.
    #[test]
    fn an_app_of_a_later_release_keeps_nothing_from_being_read() {
        let known = |k: &str| format!(r#""{k}":{{"version":"3.0.0","size":5,"sha256":"{SHA}"}}"#);
        let new = format!(r#""an-app-of-later":{{"version":"1.0.0","exe":"plume-later.exe","size":5,"sha256":"{SHA}","needs":["cut"]}}"#);
        for apps in [
            format!("{new},{},{}", known("cut"), known("web")),
            format!("{},{new},{}", known("cut"), known("web")),
            format!("{},{},{new}", known("cut"), known("web")),
        ] {
            let c = Catalog::parse(format!(r#"{{"format":1,"suite":"3.0.0","apps":{{{apps}}}}}"#).as_bytes(), "v3.0.0").unwrap();
            assert_eq!(c.apps.keys().collect::<Vec<_>>(), ["cut", "web"]);
            assert_eq!(c.newer_for("web", "2.0.0").as_deref(), Some("3.0.0"));
        }
    }

    /// Anything wrong in what it knows: the whole file is refused (as if missing), never half read.
    #[test]
    fn hostile_or_broken_files_are_refused() {
        let entry = |v: &str| format!(r#"{{"format":1,"suite":"2.0.0","apps":{{"web":{v}}}}}"#);
        let bad: Vec<String> = vec![
            String::new(),
            "null".into(),
            "[]".into(),
            "\"2.0.0\"".into(),
            "{".into(),
            "{\"format\":1,\"suite\":\"2.0.0\",\"apps\":{}".into(),
            // format
            r#"{"suite":"2.0.0","apps":{}}"#.into(),
            r#"{"format":2,"suite":"2.0.0","apps":{}}"#.into(),
            r#"{"format":"1","suite":"2.0.0","apps":{}}"#.into(),
            // suite version: missing, not the tag's, not a plain version
            r#"{"format":1,"apps":{}}"#.into(),
            r#"{"format":1,"suite":"1.9.0","apps":{}}"#.into(),
            r#"{"format":1,"suite":"v2.0.0","apps":{}}"#.into(),
            r#"{"format":1,"suite":"2.0.0/../x","apps":{}}"#.into(),
            r#"{"format":1,"suite":2,"apps":{}}"#.into(),
            // apps
            r#"{"format":1,"suite":"2.0.0"}"#.into(),
            r#"{"format":1,"suite":"2.0.0","apps":[]}"#.into(),
            entry("1"),
            entry("[]"),
            entry(&format!(r#"{{"size":5,"sha256":"{SHA}"}}"#)),
            entry(&format!(r#"{{"version":"1.10","size":5,"sha256":"{SHA}"}}"#)),
            entry(&format!(r#"{{"version":"1.10.0.1","size":5,"sha256":"{SHA}"}}"#)),
            entry(&format!(r#"{{"version":"1.1x.0","size":5,"sha256":"{SHA}"}}"#)),
            entry(&format!(r#"{{"version":"1.999999.0","size":5,"sha256":"{SHA}"}}"#)),
            entry(&format!(r#"{{"version":"<b>1.0.0","size":5,"sha256":"{SHA}"}}"#)),
            entry(&format!(r#"{{"version":1.1,"size":5,"sha256":"{SHA}"}}"#)),
            entry(&format!(r#"{{"version":"1.10.0","sha256":"{SHA}"}}"#)),
            entry(&format!(r#"{{"version":"1.10.0","size":0,"sha256":"{SHA}"}}"#)),
            entry(&format!(r#"{{"version":"1.10.0","size":-5,"sha256":"{SHA}"}}"#)),
            entry(&format!(r#"{{"version":"1.10.0","size":5.5,"sha256":"{SHA}"}}"#)),
            entry(&format!(r#"{{"version":"1.10.0","size":99999999999,"sha256":"{SHA}"}}"#)),
            entry(&format!(r#"{{"version":"1.10.0","size":"5","sha256":"{SHA}"}}"#)),
            entry(r#"{"version":"1.10.0","size":5}"#),
            entry(r#"{"version":"1.10.0","size":5,"sha256":"abc"}"#),
            entry(&format!(r#"{{"version":"1.10.0","size":5,"sha256":"{}"}}"#, "z".repeat(64))),
            entry(&format!(r#"{{"version":"1.10.0","size":5,"sha256":"{SHA}0"}}"#)),
        ];
        for b in &bad {
            assert!(Catalog::parse(b.as_bytes(), "v2.0.0").is_err(), "accepted: {b}");
        }
        // not text, and too large (even when it would be valid JSON)
        assert!(Catalog::parse(&[0xff, 0xfe, 0x7b], "v2.0.0").is_err());
        let big = format!(r#"{{"format":1,"suite":"2.0.0","pad":"{}","apps":{{}}}}"#, " ".repeat(MAX_BYTES));
        assert!(Catalog::parse(big.as_bytes(), "v2.0.0").unwrap_err().contains("too large"));
        // the same with room: fine
        let ok = format!(r#"{{"format":1,"suite":"2.0.0","pad":"{}","apps":{{}}}}"#, " ".repeat(1000));
        assert!(Catalog::parse(ok.as_bytes(), "v2.0.0").is_ok());
    }

    #[test]
    fn keys_and_programs() {
        assert_eq!(key_of_exe("plume.exe"), Some("web"));
        assert_eq!(key_of_exe("PLUME-FEX.EXE"), Some("fex"));
        assert_eq!(key_of_exe("plume-suite.exe"), None);
        assert_eq!(key_of_exe("PlumeSetup.exe"), None);
        // the start table of every app (startup.rs) names the same programs
        let table = include_str!("startup.rs");
        for (k, exe) in KEYS {
            assert!(table.contains(&format!("s(\"{k}\", ")) && table.contains(&format!("\"{exe}\"")), "{k}");
        }
        assert!(plain_version("1.10.0") && plain_version("2.0.0") && !plain_version("2.0") && !plain_version("v2.0.0") && !plain_version("1..0"));
    }

    #[test]
    fn its_address_is_the_release_of_this_repository() {
        let _one = crate::tests::one_at_a_time();
        unsafe { std::env::remove_var("PLUME_UPDATE_FEED") };
        assert_eq!(url("v2.0.0").unwrap(), format!("https://github.com/{}/releases/download/v2.0.0/apps.json", crate::REPO));
        assert_eq!(url("2.0.0").unwrap(), format!("https://github.com/{}/releases/download/v2.0.0/apps.json", crate::REPO));
        assert!(url("v2.0.0/../../evil").is_none() && url("").is_none() && url("latest").is_none());
        unsafe { std::env::set_var("PLUME_UPDATE_FEED", "http://127.0.0.1:9401/latest.json") };
        assert_eq!(url("v2.0.0").unwrap(), "http://127.0.0.1:9401/releases/download/v2.0.0/apps.json");
        // a feed that is not this PC is not used
        unsafe { std::env::set_var("PLUME_UPDATE_FEED", "http://127.0.0.1:1@evil.example/latest.json") };
        assert!(url("v2.0.0").unwrap().starts_with("https://github.com/"));
        unsafe { std::env::remove_var("PLUME_UPDATE_FEED") };
    }

    /// Over the network: found and read; missing (404: an older release) is not an error; a server that sends more
    /// than the limit is cut off; a server error is an error.
    #[test]
    fn fetched_missing_too_large_and_failing() {
        use std::io::{Read, Write};
        let _one = crate::tests::one_at_a_time();
        let srv = std::net::TcpListener::bind("127.0.0.1:9402").unwrap();
        let body = good();
        std::thread::spawn(move || {
            for s in srv.incoming().flatten() {
                let mut s = s;
                let mut req = [0u8; 2048];
                let n = s.read(&mut req).unwrap_or(0);
                let path = String::from_utf8_lossy(&req[..n]).split_whitespace().nth(1).unwrap_or("").to_string();
                let (code, data): (u32, Vec<u8>) = match path.as_str() {
                    "/good/apps.json" => (200, body.clone().into_bytes()),
                    "/big/apps.json" => (200, vec![b' '; MAX_BYTES + 10]),
                    "/err/apps.json" => (500, Vec::new()),
                    _ => (404, b"Not Found".to_vec()),
                };
                let _ = write!(s, "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len());
                let _ = s.write_all(&data);
            }
        });
        let lim = crate::Limits { connect: 2_000, send: 2_000, recv: 2_000, pause: std::time::Duration::from_millis(50) };
        let base = "http://127.0.0.1:9402";
        let c = fetch_from(&format!("{base}/good/apps.json"), "v2.0.0", &lim).unwrap().unwrap();
        assert_eq!(c.apps["web"].version, "1.10.0");
        assert_eq!(fetch_from(&format!("{base}/good/apps.json"), "v2.0.1", &lim).unwrap_err(), "apps.json is for 2.0.0, not for 2.0.1");
        assert_eq!(fetch_from(&format!("{base}/missing/apps.json"), "v2.0.0", &lim), Ok(None));
        assert_eq!(fetch_from(&format!("{base}/big/apps.json"), "v2.0.0", &lim).unwrap_err(), "download too large");
        assert!(fetch_from(&format!("{base}/err/apps.json"), "v2.0.0", &lim).is_err());
    }
}
