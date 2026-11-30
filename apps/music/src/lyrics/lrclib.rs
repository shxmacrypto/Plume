//! LRCLIB: a free, open lyrics database (no key, no account), asked in every likely spelling.

use super::{
    Found,
    names::{Match, judge, same_name, spellings},
};
use crate::{library::Track, net};
use serde_json::Value;

fn base() -> String {
    #[cfg(any(test, feature = "test-hook"))]
    if let Ok(b) = std::env::var("PLUME_MUSIC_LRCLIB") {
        return b;
    }
    "https://lrclib.net".into()
}

/// Ok(None): LRCLIB does not know it (404). Err: no network, or LRCLIB is down.
fn ask(path: &str) -> Result<Option<Value>, String> {
    // "too many requests": LRCLIB asks to slow down
    for pause in [2, 4, 0] {
        let (status, body) = net::request("GET", &format!("{}{path}", base()), &["Accept: application/json", "Lrclib-Client: Plume Music"], None)?;
        match status {
            200 => return serde_json::from_slice(&body).map(Some).map_err(|e| e.to_string()),
            404 | 400 => return Ok(None),
            429 if pause > 0 => std::thread::sleep(std::time::Duration::from_secs(pause)),
            s => return Err(format!("LRCLIB: HTTP {s}")),
        }
    }
    Err("LRCLIB: busy".into())
}

pub struct Answer {
    pub found: Vec<Found>,
    /// LRCLIB says nobody sings in this song.
    pub instrumental: bool,
    /// The network failed at some point (what was not found may exist).
    pub error: Option<String>,
}

/// The lyrics of a song. `all`: everything that could be it, to choose from; otherwise the search stops at the first
/// timed lyrics of the same recording.
pub fn search(t: &Track, all: bool) -> Answer {
    let mut a = Answer { found: Vec::new(), instrumental: false, error: None };
    let (titles, artists) = spellings(&t.title, &t.artist);
    let (Some(title), Some(artist)) = (titles.first(), artists.first()) else { return a };
    let e = net::enc;
    let mut paths: Vec<String> = Vec::new();
    let mut add = |p: String| {
        if !paths.contains(&p) {
            paths.push(p);
        }
    };
    // exactly this song
    let get = |ti: &str, ar: &str, album: &str| {
        let mut p = format!("/api/get?artist_name={}&track_name={}", e(ar), e(ti));
        if !album.is_empty() {
            p.push_str(&format!("&album_name={}", e(album)));
        }
        if t.dur > 0.0 {
            p.push_str(&format!("&duration={}", t.dur.round() as u64));
        }
        p
    };
    if !t.album.is_empty() {
        add(get(title, artist, &t.album));
    }
    add(get(title, artist, ""));
    // the name of the song with each artist, then other spellings of its title
    let field = |ti: &str, ar: &str| format!("/api/search?track_name={}&artist_name={}", e(ti), e(ar));
    add(field(title, artist));
    for ar in artists.iter().skip(1).take(3) {
        add(field(title, ar));
    }
    for ti in titles.iter().skip(1).take(3) {
        add(field(ti, artist));
    }
    // in all fields at once
    let words = |ti: &str, ar: &str| format!("/api/search?q={}", e(&format!("{ti} {ar}")));
    add(words(title, artist));
    for ti in titles.iter().skip(1).take(2) {
        add(words(ti, artist));
    }
    if let Some(ar) = artists.get(1) {
        add(words(title, ar));
    }
    // the title alone, for an artist written in another script
    add(format!("/api/search?track_name={}", e(title)));
    let mut seen: Vec<i64> = Vec::new();
    for p in paths {
        let v = match ask(&p) {
            Ok(Some(v)) => v,
            Ok(None) => continue,
            Err(e) => {
                a.error = Some(e);
                // no network: no use asking eight more times
                break;
            }
        };
        let one = [v.clone()];
        for x in v.as_array().map(|l| l.as_slice()).unwrap_or(&one) {
            let id = x["id"].as_i64().unwrap_or(0);
            if id != 0 && seen.contains(&id) {
                continue;
            }
            seen.push(id);
            take(t, x, &mut a);
        }
        if !all && a.found.iter().any(|f| f.synced && f.fit == Match::Same) {
            break;
        }
        if !all && a.instrumental {
            break;
        }
    }
    a.found.sort_by_key(|f| std::cmp::Reverse((f.fit, f.synced, -((f.dur - t.dur).abs() * 10.0) as i64)));
    a
}

/// One answer of LRCLIB, kept if it can be this song.
fn take(t: &Track, x: &Value, a: &mut Answer) {
    let s = |k: &str| x[k].as_str().unwrap_or("").to_string();
    let (title, artist, dur) = (s("trackName"), s("artistName"), x["duration"].as_f64().unwrap_or(0.0));
    let fit = judge((&t.title, &t.artist, t.dur), (&title, &artist, dur));
    // in the list to choose from: at least the names must be right
    if fit == Match::No && !same_name((&t.title, &t.artist), (&title, &artist)) {
        return;
    }
    if x["instrumental"].as_bool() == Some(true) {
        if fit == Match::Same {
            a.instrumental = true;
        }
        return;
    }
    for (key, synced) in [("syncedLyrics", true), ("plainLyrics", false)] {
        let text = s(key);
        if super::usable(&text) {
            a.found.push(Found {
                source: "LRCLIB".into(),
                title: title.clone(),
                artist: artist.clone(),
                album: s("albumName"),
                dur,
                synced,
                fit,
                id: format!("lrclib:{}:{}", x["id"], if synced { "s" } else { "p" }),
                text,
            });
            // the plain text of timed lyrics is the same text
            break;
        }
    }
}
