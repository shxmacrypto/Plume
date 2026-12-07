//! Community playlists. Plume has no server and no accounts, so nothing is ever published by the app itself:
//! "Share on Plume Music" SENDS a playlist (after a dialog that shows what goes) to a small relay on Plume's site,
//! which passes it to the Plume team on Discord. The team publishes the ones it likes in one static file on the site,
//! `community/playlists.json`, which every app reads (at most once every few hours, never while the home waits) and
//! shows on its home. Both addresses can be pointed at a test server with PLUME_MUSIC_COMMUNITY (test builds only,
//! loopback only); a test window without it never reaches the real site.
//!
//! The rules are the same here, in the relay (netlify/functions/playlist.mjs) and in the team's tool
//! (tools/community_add.py): 2 to 300 songs, a name of 1 to 60 characters, a description up to 300, a signature up
//! to 40, a title or an artist or an album up to 200 each, a length up to 3 hours, a YouTube id of 11 letters.

use crate::library::Track;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const MIN_SONGS: usize = 2;
pub const MAX_SONGS: usize = 300;
pub const MAX_NAME: usize = 60;
pub const MAX_DESC: usize = 300;
pub const MAX_BY: usize = 40;
pub const MAX_FIELD: usize = 200;
const MAX_DUR: f64 = 3.0 * 3600.0;
/// The published file is read up to this size.
const MAX_LIST: usize = 4 * 1024 * 1024;
/// The published file is asked again after this many seconds.
pub const EVERY: u64 = 6 * 3600;
/// One share a minute at most.
pub const SHARE_GAP: u64 = 60;

/// Where the site is: Plume's, a loopback test server (test builds, PLUME_MUSIC_COMMUNITY), or nowhere (a test
/// window that was given none).
pub fn base() -> Option<String> {
    #[cfg(feature = "test-hook")]
    {
        if let Ok(b) = std::env::var("PLUME_MUSIC_COMMUNITY") {
            let b = b.trim_end_matches('/').to_string();
            let local =
                b.strip_prefix("http://127.0.0.1:").or_else(|| b.strip_prefix("http://localhost:")).is_some_and(|p| p.chars().all(|c| c.is_ascii_digit()));
            return local.then_some(b);
        }
        if std::env::var_os("PLUME_MUSIC_TEST_PORT").is_some() {
            return None;
        }
    }
    Some("https://plumeweb.netlify.app".into())
}

/// What the relay is told about the app: its name and version.
pub fn agent() -> String {
    format!("PlumeMusic/{} (community)", env!("CARGO_PKG_VERSION"))
}

/// A song of a community playlist.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Song {
    pub title: String,
    pub artist: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub album: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub dur: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yt: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub explicit: bool,
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

/// A published community playlist.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Published {
    pub id: String,
    pub name: String,
    pub description: String,
    pub by: String,
    /// "2026-12-06".
    pub added: String,
    pub pinned: bool,
    pub songs: Vec<Song>,
}

fn chars(s: &str) -> usize {
    s.chars().count()
}

/// A control character (C0, C1) or an invisible one: bidi overrides and isolates, zero-width spaces and marks, the
/// byte-order mark, soft hyphen, tag characters (the set of `jam::proto::clean`, the relay and the team's tool). The
/// joiner of compound emoji (U+200D) is not one; line breaks are kept by the callers that want them.
fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(c as u32, 0xAD | 0x61C | 0x180E | 0x200B | 0x200C | 0x200E | 0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB | 0xE0000..=0xE0FFF)
}

/// The text without control or invisible characters (line breaks stay): what the home shows of a published playlist.
pub fn visible(s: &str) -> String {
    s.chars().map(|c| if matches!(c, '\u{2028}' | '\u{2029}') { '\n' } else { c }).filter(|c| *c == '\n' || !invisible(*c)).collect()
}

fn cut(s: &str, n: usize) -> String {
    visible(s).chars().take(n).collect::<String>().trim().to_string()
}

pub fn yt_id_ok(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A song as it is sent: title, artist, album, length and YouTube id; a song that is only a file on this PC goes as
/// its title and artist (never its path). None: nothing to know it by.
pub fn song_of(t: &Track) -> Option<Song> {
    let title = cut(&t.title, MAX_FIELD);
    let artist = cut(&t.artist, MAX_FIELD);
    if title.is_empty() {
        return None;
    }
    match t.yt.as_deref().filter(|id| yt_id_ok(id)) {
        Some(id) => Some(Song {
            title,
            artist,
            album: cut(&t.album, MAX_FIELD),
            dur: if t.dur > 0.0 && t.dur <= MAX_DUR { (t.dur * 10.0).round() / 10.0 } else { 0.0 },
            yt: Some(id.to_string()),
            explicit: t.explicit,
        }),
        None => Some(Song { title, artist, ..Default::default() }),
    }
}

/// A file's song whose title is its file's name without the extension (it has no title tag; "Artist - Title.mp3"
/// gives its second part): that name is what goes as its title, and the share dialog says so.
pub fn title_from_file(t: &Track) -> bool {
    let Some(stem) = t.path.as_deref().and_then(|p| p.file_stem()).and_then(|s| s.to_str()) else { return false };
    let title = t.title.trim();
    !title.is_empty() && (stem.trim() == title || stem.split_once(" - ").is_some_and(|(_, b)| b.trim() == title))
}

/// What the share dialog shows and sends.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Share {
    pub name: String,
    pub description: String,
    pub by: String,
    pub songs: Vec<Song>,
    /// Songs of the playlist left out (beyond 300, or with nothing to know them by).
    pub left_out: usize,
    /// For each song sent: its title is its file's name (a file without a title tag). The dialog says so; never sent.
    pub from_file_name: Vec<bool>,
    /// A random id made at the first "Send" of the dialog (the relay forwards one playlist per id: a request sent
    /// again, by Windows or by a second click, is not a second playlist). Identifies nobody.
    pub nonce: String,
}

impl Share {
    pub fn new(name: &str, tracks: &[Track]) -> Share {
        let mut all = Vec::new();
        let mut named = Vec::new();
        for t in tracks {
            if let Some(s) = song_of(t) {
                named.push(s.yt.is_none() && title_from_file(t));
                all.push(s);
            }
        }
        let left_out = tracks.len() - all.len().min(MAX_SONGS);
        all.truncate(MAX_SONGS);
        named.truncate(MAX_SONGS);
        Share { name: cut(name, MAX_NAME), songs: all, left_out, from_file_name: named, ..Default::default() }
    }

    /// Ready to go: enough songs and a name.
    pub fn ready(&self) -> bool {
        self.songs.len() >= MIN_SONGS && !self.name.trim().is_empty()
    }

    /// The JSON sent, exactly.
    pub fn body(&self) -> Value {
        json!({
            "name": cut(&self.name, MAX_NAME),
            "description": cut(&self.description, MAX_DESC),
            "by": cut(&self.by, MAX_BY),
            "version": env!("CARGO_PKG_VERSION"),
            "lang": if crate::i18n::french() { "fr" } else { plume_ui::lang::current().code() },
            "songs": self.songs,
            "id": self.nonce,
        })
    }
}

/// 32 random letters and digits from Windows' random source (BCryptGenRandom).
pub fn new_nonce() -> String {
    use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
    let mut b = [0u8; 16];
    if unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_err() {
        // (never seen; the time and the process make an id that is still unique enough to stop a resend)
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        b = (t ^ ((std::process::id() as u128) << 64)).to_le_bytes();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Why a share did not go.
#[derive(Clone, Debug, PartialEq)]
pub enum Failed {
    /// No network, or the site did not answer.
    Network,
    /// Too many shares for now (the relay's limits).
    Busy,
    /// Sharing is switched off on the site.
    Off,
    /// The relay refused what was sent (it says why).
    Refused(String),
    /// The relay could not pass it on.
    Relay,
}

/// Sends a playlist to the relay.
pub fn send(base: &str, body: &Value) -> Result<(), Failed> {
    let url = format!("{base}/api/playlist");
    let b = body.to_string();
    let (status, answer) = crate::net::post_once(&url, &agent(), &["Content-Type: application/json", "Accept: application/json"], b.as_bytes(), 64 * 1024)
        .map_err(|_| Failed::Network)?;
    let why = serde_json::from_slice::<Value>(&answer).ok().and_then(|v| v["why"].as_str().map(String::from)).unwrap_or_default();
    match status {
        200 => Ok(()),
        429 => Err(Failed::Busy),
        503 => Err(Failed::Off),
        502 => Err(Failed::Relay),
        400..=499 => Err(Failed::Refused(why)),
        _ => Err(Failed::Network),
    }
}

/// One published entry checked as the team's tool checks it; None: not shown.
fn entry(v: &Value) -> Option<Published> {
    tidy(serde_json::from_value(v.clone()).ok()?)
}

/// A published playlist checked, its texts without control or invisible characters (a name or a signature could
/// otherwise show reversed or spoofed on every home); None: not shown.
fn tidy(mut p: Published) -> Option<Published> {
    p.name = visible(&p.name).trim().to_string();
    p.description = visible(&p.description).trim().to_string();
    p.by = visible(&p.by).trim().to_string();
    for s in &mut p.songs {
        s.title = visible(&s.title).trim().to_string();
        s.artist = visible(&s.artist).trim().to_string();
        s.album = visible(&s.album).trim().to_string();
    }
    let ok_text = |s: &str, n: usize| chars(s) <= n;
    if p.id.is_empty()
        || chars(&p.id) > 40
        || p.name.trim().is_empty()
        || !ok_text(&p.name, MAX_NAME)
        || !ok_text(&p.description, MAX_DESC)
        || !ok_text(&p.by, MAX_BY)
        || !(MIN_SONGS..=MAX_SONGS).contains(&p.songs.len())
    {
        return None;
    }
    let songs_ok = p.songs.iter().all(|s| {
        !s.title.trim().is_empty()
            && ok_text(&s.title, MAX_FIELD)
            && ok_text(&s.artist, MAX_FIELD)
            && ok_text(&s.album, MAX_FIELD)
            && (0.0..=MAX_DUR).contains(&s.dur)
            && s.yt.as_deref().is_none_or(yt_id_ok)
    });
    songs_ok.then_some(p)
}

/// The published file read: pinned playlists first (in the file's order), then the others, newest first. None: not
/// a list (a broken file).
pub fn parse_list(bytes: &[u8]) -> Option<Vec<Published>> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let mut list: Vec<Published> = v.as_array()?.iter().filter_map(entry).collect();
    let mut seen = std::collections::HashSet::new();
    list.retain(|p| seen.insert(p.id.clone()));
    // (a stable sort: pinned ones keep the file's order, the others too when they share a date)
    list.sort_by(|a, b| b.pinned.cmp(&a.pinned).then_with(|| if a.pinned { std::cmp::Ordering::Equal } else { b.added.cmp(&a.added) }));
    Some(list)
}

/// Reads the published file. Ok(None): it is missing or broken (no row); Err: the network.
pub fn fetch(base: &str) -> Result<Option<Vec<Published>>, String> {
    let url = format!("{base}/community/playlists.json");
    let (status, b) = crate::net::request_as("GET", &url, &agent(), &["Accept: application/json"], None, MAX_LIST)?;
    match status {
        200 => Ok(parse_list(&b)),
        404 => Ok(None),
        s => Err(format!("HTTP {s}")),
    }
}

/// A community song as a song of the app: one with a YouTube id plays as it is; the others are looked for.
pub fn track_of(s: &Song) -> Option<Track> {
    let id = s.yt.as_deref().filter(|id| yt_id_ok(id))?;
    Some(Track {
        key: format!("yt:{id}"),
        title: s.title.clone(),
        artist: s.artist.clone(),
        album: s.album.clone(),
        dur: s.dur,
        yt: Some(id.to_string()),
        explicit: s.explicit,
        cover: thumbs().map(|h| format!("{h}/vi/{id}/mqdefault.jpg")),
        ..Default::default()
    })
}

/// Where YouTube's pictures of videos are (a test's fake server in a test window; none in a test without one).
fn thumbs() -> Option<String> {
    #[cfg(feature = "test-hook")]
    {
        if let Ok(b) = std::env::var("PLUME_MUSIC_YTM") {
            return Some(b);
        }
        if std::env::var_os("PLUME_MUSIC_TEST_PORT").is_some() {
            return None;
        }
    }
    Some("https://i.ytimg.com".into())
}

/// The last list read, when, and the community playlists saved as the person's own (id -> playlist id).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Cache {
    pub fetched: u64,
    pub list: Vec<Published>,
    pub saved: BTreeMap<String, String>,
    /// community.json was there but could not be read (another program held it): never written over this session.
    #[serde(skip)]
    pub frozen: bool,
}

impl Cache {
    fn file() -> std::path::PathBuf {
        crate::library::data_dir().join("community.json")
    }
    pub fn load() -> Cache {
        // (the community playlists saved as the person's own are in it: a damaged file is set aside, one held by
        // another program is never written over, see `library::read_state`)
        let (c, may_write) = crate::library::read_state::<Cache>(&Self::file());
        let mut c = c.unwrap_or_default();
        c.frozen = !may_write;
        // (a list kept by an older version is checked as a fresh one is)
        c.list = std::mem::take(&mut c.list).into_iter().filter_map(tidy).collect();
        c
    }
    pub fn save(&self) {
        if self.frozen {
            return;
        }
        let _ = std::fs::create_dir_all(crate::library::data_dir());
        let tmp = Self::file().with_extension("tmp");
        if let Ok(b) = serde_json::to_vec(self)
            && std::fs::write(&tmp, b).is_ok()
        {
            let _ = std::fs::rename(&tmp, Self::file());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(key: &str, title: &str, yt: Option<&str>) -> Track {
        Track {
            key: key.into(),
            title: title.into(),
            artist: "Mina Volt".into(),
            album: "Neon".into(),
            dur: 201.04,
            yt: yt.map(String::from),
            ..Default::default()
        }
    }

    #[test]
    fn what_is_sent() {
        let file = Track { path: Some("C:\\Users\\someone\\Music\\x.mp3".into()), ..t("f:C:\\Users\\someone\\Music\\x.mp3", "Home Tape", None) };
        let s = Share::new("  Road trip  ", &[t("yt:abcdefghijk", "Sugar Satellite", Some("abcdefghijk")), file, t("yt:x", "", Some("x"))]);
        assert_eq!(s.name, "Road trip");
        assert_eq!(s.songs.len(), 2);
        assert_eq!(s.left_out, 1);
        let body = s.body().to_string();
        assert!(!body.contains("Users") && !body.contains("someone") && !body.contains(".mp3"), "{body}");
        assert_eq!(s.songs[1], Song { title: "Home Tape".into(), artist: "Mina Volt".into(), ..Default::default() });
        assert_eq!(s.songs[0].yt.as_deref(), Some("abcdefghijk"));
        assert_eq!(s.songs[0].dur, 201.0);
        let v = s.body();
        assert_eq!(v["by"], "");
        assert_eq!(v["songs"][1].as_object().unwrap().len(), 2);
        let many: Vec<Track> = (0..350).map(|i| t(&format!("yt:{i}"), &format!("S{i}"), None)).collect();
        let s = Share::new(&"n".repeat(80), &many);
        assert_eq!(s.songs.len(), MAX_SONGS);
        assert_eq!(s.left_out, 50);
        assert_eq!(s.name.chars().count(), MAX_NAME);
        assert!(!Share::new("x", &many[..1]).ready());
        let (a, b) = (new_nonce(), new_nonce());
        assert!(a.len() == 32 && a.chars().all(|c| c.is_ascii_hexdigit()) && a != b);
    }

    #[test]
    fn the_published_file() {
        let song = json!({"title": "A", "artist": "B", "yt": "abcdefghijk"});
        let p = |id: &str, added: &str, pinned: bool| json!({"id": id, "name": id, "added": added, "pinned": pinned, "songs": [song, song]});
        let file = json!([p("old", "2026-01-01", false), p("pin1", "2025-01-01", true), p("new", "2026-12-01", false), p("pin2", "2026-06-01", true),
            {"id": "bad", "name": "x", "songs": [song]}, {"id": "badid", "name": "x", "songs": [song, {"title": "A", "yt": "short"}]}]);
        let list = parse_list(file.to_string().as_bytes()).unwrap();
        let ids: Vec<&str> = list.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["pin1", "pin2", "new", "old"]);
        assert_eq!(parse_list(b"[]"), Some(vec![]));
        assert_eq!(parse_list(b"{oops"), None);
        assert_eq!(parse_list(b"{}"), None);
        assert!(track_of(&list[0].songs[0]).is_some_and(|t| t.key == "yt:abcdefghijk"));
        assert!(track_of(&Song { title: "x".into(), ..Default::default() }).is_none());
    }

    /// Bidi overrides, zero-width and other invisible characters never show on the home, never go out (audit #9).
    #[test]
    fn invisible_characters_are_dropped() {
        let hidden = "\u{202E}\u{202A}\u{2066}\u{2069}\u{200B}\u{200E}\u{200F}\u{FEFF}\u{0085}\u{009B}\u{00AD}\u{061C}\u{2060}\u{E0041}";
        let song = json!({"title": format!("Hid{hidden}den Song"), "artist": "Mina\u{0085} Volt", "album": "Ne\u{202E}on", "yt": "abcdefghijk"});
        let file = json!([{"id": "c1", "name": "Evil\u{202E}gnp.exe mix", "description": "Nice\u{2066} words\u{2069}\nnext", "by": "Cap\u{200F}tain\u{FEFF}",
            "added": "2026-12-01", "songs": [song, song]},
            {"id": "c2", "name": "\u{202E}\u{200B}", "songs": [song, song]}]);
        let list = parse_list(file.to_string().as_bytes()).unwrap();
        assert_eq!(list.len(), 1, "a name made only of invisible characters is no name");
        let p = &list[0];
        assert_eq!((p.name.as_str(), p.description.as_str(), p.by.as_str()), ("Evilgnp.exe mix", "Nice words\nnext", "Captain"));
        assert_eq!((p.songs[0].title.as_str(), p.songs[0].artist.as_str(), p.songs[0].album.as_str()), ("Hidden Song", "Mina Volt", "Neon"));
        // the joiner of compound emoji stays
        assert_eq!(visible("a\u{1F469}\u{200D}\u{1F4BB}b"), "a\u{1F469}\u{200D}\u{1F4BB}b");
        // and what the app sends has none either
        let s = Share::new(
            &format!("Road{hidden} trip"),
            &[t("yt:abcdefghijk", &format!("Sugar{hidden} Satellite"), Some("abcdefghijk")), t("f:x", "Home Tape", None)],
        );
        let body = s.body().to_string();
        assert_eq!(s.name, "Road trip");
        assert_eq!(s.songs[0].title, "Sugar Satellite");
        assert!(hidden.chars().all(|h| !body.contains(h)), "{body}");
    }

    /// The dialog knows which songs go under their file's name (audit #16); that is never sent.
    #[test]
    fn songs_named_by_their_file() {
        let file = |path: &str, title: &str, artist: &str| Track {
            key: format!("f:{path}"),
            title: title.into(),
            artist: artist.into(),
            path: Some(path.into()),
            ..Default::default()
        };
        let s = Share::new(
            "Mix",
            &[
                file("C:\\M\\Garage Take 3.mp3", "Garage Take 3", ""),
                file("C:\\M\\Dee Ombre - Kitchen Demo.flac", "Kitchen Demo", "Dee Ombre"),
                file("C:\\M\\track01.mp3", "Real Title", "Lou Gravel"),
                t("yt:abcdefghijk", "Sugar Satellite", Some("abcdefghijk")),
            ],
        );
        assert_eq!(s.from_file_name, [true, true, false, false]);
        let body = s.body().to_string();
        assert!(!body.contains("from_file_name") && !body.contains("M\\\\") && !body.contains(".mp3"), "{body}");
    }
}
