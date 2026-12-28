//! Playlists from a link: Spotify (playlist, album, track), Apple Music (playlist, album, song), SoundCloud (set,
//! track) and YouTube / YouTube Music (playlist). Public pages only, no account. Spotify and Apple songs are then
//! found on YouTube Music (title, artist and length must match); SoundCloud plays from SoundCloud.
//!
//! How many songs a link gives (seen on 2026-12-06): Spotify's embed page lists the first 100 songs of a playlist;
//! its public page, drawn on Spotify's side for a program that is not a browser, says how many songs the list really
//! has (and shows its first 30). The songs after the 100th are only fetched by Spotify's web player, so a longer list
//! is read from its public page shown in a hidden page, as a visitor sees it (`spotify_more`, webpage.rs): every song.
//! Only when that page cannot be read (no WebView2, the page changed, a wall) or stops early does the import say
//! "100 of 261" and how to copy the rest. Apple's page lists the first 100 and says the true count. Deezer's public
//! API and yt-dlp give every song.

use crate::{i18n::tr, library::Track, net, yt};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// The name Plume Music gives when it reads a public page that is drawn for programs (not a browser's).
const PAGE_UA: &str = concat!("PlumeMusic/", env!("CARGO_PKG_VERSION"), " (Windows)");

/// Where Spotify's public pages are (a fake Spotify in the tests).
fn spotify_base() -> String {
    #[cfg(any(test, feature = "test-hook"))]
    if let Ok(b) = std::env::var("PLUME_MUSIC_SPOTIFY") {
        return b;
    }
    "https://open.spotify.com".into()
}

fn deezer_api() -> String {
    #[cfg(any(test, feature = "test-hook"))]
    if let Ok(b) = std::env::var("PLUME_MUSIC_DEEZER") {
        return b;
    }
    "https://api.deezer.com".into()
}

/// An Apple Music address as it is fetched (a fake Apple in the tests).
fn apple_url(url: &str) -> String {
    #[cfg(any(test, feature = "test-hook"))]
    if let Ok(b) = std::env::var("PLUME_MUSIC_APPLE")
        && let Some(path) = url.split("music.apple.com").nth(1)
    {
        return format!("{b}{path}");
    }
    url.to_string()
}

/// A GET that waits and tries again when the service says "too many requests" (429) or is busy (503): 2, 4, 8, 16 s.
fn get_patient(url: &str) -> Result<String, String> {
    let mut wait = 2;
    loop {
        match net::get_text(url) {
            Err(e) if (e == "HTTP 429" || e == "HTTP 503") && wait <= 16 => {
                std::thread::sleep(Duration::from_secs(wait));
                wait *= 2;
            }
            r => return r,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    Spotify,
    Apple,
    Deezer,
    SoundCloud,
    YouTube,
}

pub fn service(url: &str) -> Option<Service> {
    let u = url.trim().to_lowercase();
    if !u.starts_with("https://") && !u.starts_with("http://") {
        return None;
    }
    if u.contains("open.spotify.com/") {
        Some(Service::Spotify)
    } else if u.contains("music.apple.com/") {
        Some(Service::Apple)
    } else if u.contains("deezer.com/") || u.contains("deezer.page.link/") || u.contains("dzr.page.link/") {
        Some(Service::Deezer)
    } else if u.contains("soundcloud.com/") {
        Some(Service::SoundCloud)
    } else if u.contains("youtube.com/") || u.contains("youtu.be/") {
        Some(Service::YouTube)
    } else {
        None
    }
}

/// The same list at the same service: links of one playlist differ by their language or their sharing code.
pub fn same_source(a: &str, b: &str) -> bool {
    let id = |u: &str| -> Option<String> {
        let u = u.trim();
        let s = service(u)?;
        if s == Service::YouTube {
            let q = u.split_once('?')?.1;
            return q.split(['&', '#']).find_map(|p| p.strip_prefix("list=")).map(|l| format!("yt:{l}"));
        }
        let path = u.split("://").nth(1)?.split(['?', '#']).next()?.trim_end_matches('/');
        let parts: Vec<&str> = path.split('/').skip(1).filter(|p| !p.is_empty() && !p.starts_with("intl-") && p.len() != 2).collect();
        Some(format!("{s:?}:{}", parts.join("/")))
    };
    // songs copied one by one are compared as they were pasted
    if spotify_track_ids(a).len() > 1 || spotify_track_ids(b).len() > 1 {
        return a.trim() == b.trim();
    }
    matches!((id(a), id(b)), (Some(x), Some(y)) if x == y)
}

/// The Spotify songs in a text: the links Spotify copies with Ctrl+A, Ctrl+C in a playlist (every song: the way to
/// get the songs a link could not give), or spotify:track: URIs. In order, without repeats.
pub fn spotify_track_ids(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for marker in ["open.spotify.com/track/", "spotify:track:"] {
        let mut rest = text;
        while let Some(i) = rest.find(marker) {
            let after = &rest[i + marker.len()..];
            let id: String = after.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
            if id.len() == 22 && !out.contains(&id) {
                out.push(id.clone());
            }
            rest = &after[id.len()..];
        }
    }
    // keep the order of the text (both kinds mixed)
    out.sort_by_key(|id| text.find(id.as_str()).unwrap_or(usize::MAX));
    out
}

/// A Spotify song from its public page: title, artists, length.
pub fn spotify_track(id: &str) -> Option<Track> {
    let html = get_patient(&format!("{}/embed/track/{id}", spotify_base())).ok()?;
    let start = html.find(r#"<script id="__NEXT_DATA__" type="application/json">"#)?;
    let rest = &html[start..];
    let json = &rest[rest.find('>')? + 1..rest.find("</script>")?];
    let v: Value = serde_json::from_str(json).ok()?;
    let e = v.pointer("/props/pageProps/state/data/entity")?;
    let title = e["name"].as_str().or(e["title"].as_str())?.to_string();
    let artist = e["artists"].as_array().map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    Some(Track {
        title,
        artist,
        dur: e["duration"].as_f64().unwrap_or(0.0) / 1000.0,
        explicit: e["isExplicit"].as_bool().unwrap_or(false),
        ..Default::default()
    })
}

/// What a link holds: its name, its cover, and its songs (Spotify/Apple songs not matched yet).
pub struct Found {
    pub name: String,
    pub cover: Option<String>,
    pub tracks: Vec<Track>,
    pub service: Service,
    /// How many songs the service says the list has (None: it does not say, or its page changed).
    pub declared: Option<usize>,
}

fn no_songs() -> String {
    tr("No songs found at this link. Is the playlist public?").into()
}

/// The service's page is not made as it was.
fn not_read() -> String {
    tr("The page behind this link could not be read.").into()
}

pub fn read(url: &str) -> Result<Found, String> {
    let url = url.trim();
    match service(url).ok_or(tr("This link is not from Spotify, Apple Music, Deezer, SoundCloud or YouTube."))? {
        Service::Spotify => spotify(url),
        Service::Apple => apple(url),
        Service::Deezer => deezer(url),
        s @ (Service::SoundCloud | Service::YouTube) => {
            let (name, tracks) = yt::list(url)?;
            if tracks.is_empty() {
                return Err(no_songs());
            }
            let cover = tracks.first().and_then(|t| t.cover.clone());
            Ok(Found { name, cover, tracks, service: s, declared: None })
        }
    }
}

/// open.spotify.com/(intl-xx/)?(playlist|album|track)/<id> → the public embed page, which lists the first 100 songs;
/// and the public page, which says how many there are (and lists the first ones: what is used when the embed page
/// changed, and the whole of an album when it gives more than the embed page). The songs after those: `spotify_more`.
fn spotify(url: &str) -> Result<Found, String> {
    let path = url.split("open.spotify.com/").nth(1).ok_or(tr("Use a Spotify playlist, album or song link."))?;
    let parts: Vec<&str> = path.split(['/', '?', '#']).filter(|p| !p.is_empty() && !p.starts_with("intl-")).collect();
    let (kind, id) = match parts.as_slice() {
        [k, id, ..] if matches!(*k, "playlist" | "album" | "track") => (*k, *id),
        _ => return Err(tr("Use a Spotify playlist, album or song link.").into()),
    };
    let embed = spotify_embed(kind, id);
    let page = if kind == "track" { None } else { spotify_page(kind, id) };
    let declared = page.as_ref().and_then(|p| p.total);
    let found = match (embed, page) {
        (Ok(mut f), Some(p)) => {
            // an album the public page shows longer than the embed page does
            if p.tracks.len() > f.tracks.len() {
                f.tracks =
                    p.tracks.into_iter().map(|t| if kind == "album" { Track { album: f.name.clone(), cover: f.cover.clone(), ..t } } else { t }).collect();
            }
            f
        }
        (Ok(f), None) => f,
        // the embed page changed: the public page's first songs rather than nothing
        (Err(_), Some(p)) if !p.tracks.is_empty() => {
            let name = p.name.clone().unwrap_or_else(|| "Spotify".into());
            let tracks = p.tracks.into_iter().map(|t| if kind == "album" { Track { album: name.clone(), ..t } } else { t }).collect();
            Found { name, cover: None, tracks, service: Service::Spotify, declared: None }
        }
        (Err(e), _) => return Err(e),
    };
    Ok(Found { declared, ..found })
}

fn spotify_embed(kind: &str, id: &str) -> Result<Found, String> {
    let html = net::get_text(&format!("{}/embed/{kind}/{id}", spotify_base()))?;
    let start = html.find(r#"<script id="__NEXT_DATA__" type="application/json">"#).ok_or_else(not_read)?;
    let rest = &html[start..];
    let json = &rest[rest.find('>').ok_or_else(not_read)? + 1..rest.find("</script>").ok_or_else(not_read)?];
    let v: Value = serde_json::from_str(json).map_err(|_| not_read())?;
    let e = v.pointer("/props/pageProps/state/data/entity").ok_or_else(no_songs)?;
    let name = e["name"].as_str().or(e["title"].as_str()).unwrap_or("Spotify").to_string();
    let cover = e["coverArt"]["sources"]
        .as_array()
        .and_then(|s| s.iter().max_by_key(|x| x["width"].as_u64().unwrap_or(0)))
        .and_then(|x| x["url"].as_str())
        .map(String::from);
    let mut tracks = Vec::new();
    let list = e["trackList"].as_array().cloned().unwrap_or_default();
    if list.is_empty() && kind == "track" {
        tracks.push(Track {
            title: e["title"].as_str().or(e["name"].as_str()).unwrap_or("").into(),
            artist: e["artists"].as_array().map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default(),
            dur: e["duration"].as_f64().unwrap_or(0.0) / 1000.0,
            cover: cover.clone(),
            ..Default::default()
        });
    }
    for t in list {
        let title = t["title"].as_str().unwrap_or("").to_string();
        if title.is_empty() {
            continue;
        }
        tracks.push(Track {
            title,
            artist: t["subtitle"].as_str().unwrap_or("").replace('\u{a0}', " "),
            album: if kind == "album" { name.clone() } else { String::new() },
            dur: t["duration"].as_f64().unwrap_or(0.0) / 1000.0,
            explicit: t["isExplicit"].as_bool().unwrap_or(false),
            cover: if kind == "album" { cover.clone() } else { None },
            ..Default::default()
        });
    }
    if tracks.is_empty() {
        return Err(no_songs());
    }
    Ok(Found { name, cover, tracks, service: Service::Spotify, declared: None })
}

/// What Spotify's public page says of a playlist or an album when it is drawn on Spotify's side.
#[derive(Debug, Default)]
struct SpotifyPage {
    name: Option<String>,
    /// How many songs the list has.
    total: Option<usize>,
    /// Its first songs (30 for a playlist; an album's songs).
    tracks: Vec<Track>,
}

/// The public page, read the way a program reads it (never fails the import: None when it changed or did not come).
fn spotify_page(kind: &str, id: &str) -> Option<SpotifyPage> {
    match net::get_text_as(&format!("{}/{kind}/{id}", spotify_base()), PAGE_UA) {
        Ok((200, html)) => read_spotify_page(&html, kind, id),
        _ => None,
    }
}

fn read_spotify_page(html: &str, kind: &str, id: &str) -> Option<SpotifyPage> {
    let meta_count = html.split(r#"name="music:song_count" content=""#).nth(1).and_then(|r| r.split('"').next()).and_then(|n| n.trim().parse::<usize>().ok());
    let state = html
        .split(r#"<script id="initialState" type="text/plain">"#)
        .nth(1)
        .and_then(|r| r.split("</script>").next())
        .and_then(|b| base64(b.trim()))
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let uri = format!("spotify:{kind}:{id}");
    let e = state.as_ref().and_then(|v| v.pointer("/entities/items")).and_then(|items| items.get(&uri));
    let list = e.and_then(|e| ["content", "tracksV2", "tracks"].iter().find_map(|k| e.get(*k).filter(|x| x.get("totalCount").is_some())));
    let mut page = SpotifyPage {
        name: e.and_then(|e| e["name"].as_str()).map(String::from),
        total: list.and_then(|l| l["totalCount"].as_u64()).map(|n| n as usize).or(meta_count),
        tracks: Vec::new(),
    };
    let names = |v: Option<&Value>, at: &str| -> String {
        v.and_then(|a| a.as_array()).map(|a| a.iter().filter_map(|x| x.pointer(at).and_then(|n| n.as_str())).collect::<Vec<_>>().join(", ")).unwrap_or_default()
    };
    for it in list.and_then(|l| l["items"].as_array()).into_iter().flatten() {
        let t = if let Some(d) = it.pointer("/itemV3/data") {
            // a playlist's song
            let rated = d.pointer("/consumptionExperienceTrait/contentRatings").and_then(|r| r.as_array());
            Track {
                title: d.pointer("/identityTrait/name").and_then(|n| n.as_str()).unwrap_or("").to_string(),
                artist: names(d.pointer("/identityTrait/contributors/items"), "/name"),
                album: d.pointer("/identityTrait/contentHierarchyParent/identityTrait/name").and_then(|n| n.as_str()).unwrap_or("").to_string(),
                dur: d.pointer("/consumptionExperienceTrait/duration/seconds").and_then(|n| n.as_f64()).unwrap_or(0.0),
                explicit: rated.is_some_and(|r| r.iter().any(|x| x.as_str() == Some("CONTENT_RATING_EXPLICIT"))),
                ..Default::default()
            }
        } else if let Some(d) = it.get("track") {
            // an album's song
            Track {
                title: d["name"].as_str().unwrap_or("").to_string(),
                artist: names(d.pointer("/artists/items"), "/profile/name"),
                dur: d.pointer("/duration/totalMilliseconds").and_then(|n| n.as_f64()).unwrap_or(0.0) / 1000.0,
                explicit: d.pointer("/contentRating/label").and_then(|l| l.as_str()) == Some("EXPLICIT"),
                ..Default::default()
            }
        } else {
            continue;
        };
        if !t.title.is_empty() {
            page.tracks.push(t);
        }
    }
    (page.total.is_some() || !page.tracks.is_empty()).then_some(page)
}

/// Standard base64 (the public page's state).
fn base64(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        acc = (acc << 6) | val(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// The folder of one page read (the hidden browser's profile), in the app's data folder.
pub fn page_reader_dir(data: &Path) -> PathBuf {
    // the process and a counter: never the folder of another read of this app (a cancelled one still cleaning up)
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    data.join(format!("page-reader-{}-{n}", std::process::id()))
}

/// The process of a page reader's folder name: "page-reader-<pid>" (before 1.8) or "page-reader-<pid>-<n>".
fn reader_pid(name: &str) -> Option<u32> {
    let rest = name.strip_prefix("page-reader-")?;
    let (pid, n) = rest.split_once('-').unwrap_or((rest, "0"));
    let digits = |s: &str| !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit());
    (digits(pid) && digits(n)).then(|| pid.parse().ok()).flatten()
}

/// A process with this id runs now (unsure: yes, so nothing is removed).
pub fn process_alive(pid: u32) -> bool {
    use windows::Win32::{
        Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, STILL_ACTIVE},
        System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    unsafe {
        match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(h) => {
                let mut code = 0u32;
                let ok = GetExitCodeProcess(h, &mut code).is_ok();
                let _ = CloseHandle(h);
                !ok || code == STILL_ACTIVE.0 as u32
            }
            // no such process; any other refusal (another user's process): treated as running
            Err(e) => e.code() != ERROR_INVALID_PARAMETER.to_hresult(),
        }
    }
}

/// Removes the page readers' folders left by a Plume Music that is no longer running (killed during an import). Only
/// folders of this app's own data folder named "page-reader-<process id>[-<n>]", whose process is gone, are touched.
pub fn sweep_page_readers(data: &Path, alive: &dyn Fn(u32) -> bool) {
    let me = std::process::id();
    for e in std::fs::read_dir(data).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(pid) = reader_pid(&name) else { continue };
        if pid != me && e.file_type().is_ok_and(|t| t.is_dir()) && !alive(pid) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// A Spotify playlist (or album) whose links gave fewer songs than it has: its public page read in a hidden browser
/// page, as a visitor sees it (see webpage.rs), completes the list. What the links gave stays where the page does not
/// say better; nothing is lost when the page cannot be read. `progress(read, total)`.
pub fn spotify_more(url: &str, found: &mut Found, stop: &std::sync::atomic::AtomicBool, progress: &mut dyn FnMut(usize, usize)) -> crate::webpage::Outcome {
    use crate::webpage::{Outcome, read_list};
    let Some(total) = found.declared.filter(|d| *d > found.tracks.len()) else { return Outcome::Rows { rows: Vec::new(), ended: true } };
    let path = url.split("open.spotify.com/").nth(1).unwrap_or("");
    let parts: Vec<&str> = path.split(['/', '?', '#']).filter(|p| !p.is_empty() && !p.starts_with("intl-")).collect();
    let (kind, id) = match parts.as_slice() {
        [k, id, ..] if matches!(*k, "playlist" | "album") => (*k, *id),
        _ => return Outcome::NoList,
    };
    let page = format!("{}/{kind}/{id}", spotify_base());
    // a calm pace: about 2 steps a second, 30 songs a step; at most 15 minutes
    let limit = Duration::from_secs((60 + total as u64 / 4).min(900));
    let profile = page_reader_dir(&crate::library::data_dir());
    let out = read_list(&page, total, limit, &profile, stop, &mut |n| progress(n, total));
    if let Outcome::Rows { rows, .. } = &out {
        let album = (kind == "album").then(|| found.name.clone());
        let mut by_place: std::collections::BTreeMap<usize, Track> =
            std::mem::take(&mut found.tracks).into_iter().enumerate().map(|(i, t)| (i + 1, t)).collect();
        for r in rows {
            // the links' songs stay (they say whether a song is explicit); the page adds the others
            by_place.entry(r.pos).or_insert_with(|| match (&r.id, r.title.is_empty()) {
                // a row whose link is all there is: its song page says the rest
                (Some(id), true) => Track { key: format!("sp:{id}"), ..Default::default() },
                _ => Track {
                    title: r.title.clone(),
                    artist: r.artists.clone(),
                    album: album.clone().unwrap_or_else(|| r.album.clone()),
                    dur: r.dur,
                    cover: if album.is_some() { found.cover.clone() } else { None },
                    ..Default::default()
                },
            });
        }
        found.tracks = by_place.into_values().collect();
    }
    out
}

/// The kind and number in a Deezer address ("playlist", "123").
fn deezer_ref(s: &str) -> Option<(String, String)> {
    for kind in ["playlist", "album", "track"] {
        let marker = format!("/{kind}/");
        let mut rest = s;
        while let Some(i) = rest.find(&marker) {
            let after = &rest[i + marker.len()..];
            let id: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !id.is_empty() && rest[..i].contains("deezer.com") {
                return Some((kind.to_string(), id));
            }
            rest = after;
        }
    }
    None
}

fn deezer_track(t: &Value, album: Option<&str>, cover: Option<&str>) -> Option<Track> {
    let title = t["title"].as_str().or(t["title_short"].as_str())?.to_string();
    Some(Track {
        title,
        artist: t["artist"]["name"].as_str().unwrap_or("").to_string(),
        album: t["album"]["title"].as_str().or(album).unwrap_or("").to_string(),
        dur: t["duration"].as_f64().unwrap_or(0.0),
        explicit: t["explicit_lyrics"].as_bool().unwrap_or(false),
        cover: t["album"]["cover_xl"].as_str().or(cover).map(String::from),
        ..Default::default()
    })
}

/// Deezer has a free public API: a playlist, an album or a song, every song of it.
fn deezer(url: &str) -> Result<Found, String> {
    // a short sharing link (deezer.page.link/…) leads to the real address
    let found = deezer_ref(url).or_else(|| net::get_text(url).ok().and_then(|page| deezer_ref(&page.replace("\\/", "/"))));
    let (kind, id) = found.ok_or(tr("Use a Deezer playlist, album or song link."))?;
    let api = |path: &str| -> Result<Value, String> {
        let v = net::get_json(&format!("{}/{path}", deezer_api()))?;
        if let Some(e) = v["error"]["message"].as_str() {
            // (800: "no data", nothing public there)
            return Err(if v["error"]["code"] == 800 { no_songs() } else { format!("Deezer: {e}") });
        }
        Ok(v)
    };
    let mut tracks = Vec::new();
    let mut declared = None;
    let (name, cover) = match kind.as_str() {
        "track" => {
            let v = api(&format!("track/{id}"))?;
            tracks.extend(deezer_track(&v, None, None));
            (v["title"].as_str().unwrap_or("Deezer").to_string(), v["album"]["cover_xl"].as_str().map(String::from))
        }
        "album" => {
            let v = api(&format!("album/{id}"))?;
            let (al, cover) = (v["title"].as_str().unwrap_or("").to_string(), v["cover_xl"].as_str().map(String::from));
            declared = v["nb_tracks"].as_u64().map(|n| n as usize);
            let mut next = Some(format!("album/{id}/tracks?limit=100"));
            // (at most 100 pages, as for a playlist: an answer that always says "next" has an end)
            let mut pages = 0;
            while let Some(path) = next.take() {
                let page = api(&path)?;
                for t in page["data"].as_array().into_iter().flatten() {
                    tracks.extend(deezer_track(t, Some(&al), cover.as_deref()));
                }
                pages += 1;
                next = page["next"].as_str().and_then(|n| n.split("api.deezer.com/").nth(1)).map(String::from).filter(|_| pages < 100);
            }
            (al, cover)
        }
        _ => {
            let v = api(&format!("playlist/{id}"))?;
            let name = v["title"].as_str().unwrap_or("Deezer").to_string();
            let cover = v["picture_xl"].as_str().map(String::from);
            declared = v["nb_tracks"].as_u64().map(|n| n as usize);
            let mut next = Some(format!("playlist/{id}/tracks?limit=100"));
            let mut pages = 0;
            while let Some(path) = next.take() {
                let page = api(&path)?;
                for t in page["data"].as_array().into_iter().flatten() {
                    tracks.extend(deezer_track(t, None, None));
                }
                pages += 1;
                next = page["next"].as_str().and_then(|n| n.split("api.deezer.com/").nth(1)).map(String::from).filter(|_| pages < 100);
            }
            (name, cover)
        }
    };
    if tracks.is_empty() {
        return Err(no_songs());
    }
    Ok(Found { name, cover, tracks, service: Service::Deezer, declared })
}

/// Apple Music pages carry their content as JSON ("serialized-server-data").
fn apple(url: &str) -> Result<Found, String> {
    let html = net::get_text(&apple_url(url))?;
    let marker = r#"id="serialized-server-data">"#;
    let start = html.find(marker).ok_or_else(not_read)? + marker.len();
    let end = start + html[start..].find("</script>").ok_or_else(not_read)?;
    let v: Value = serde_json::from_str(&html[start..end]).map_err(|_| not_read())?;
    let mut tracks = Vec::new();
    collect_apple(&v, &mut tracks);
    // the page's own title: "Name - Playlist - Apple Music"
    let name = html
        .split("<title>")
        .nth(1)
        .and_then(|t| t.split("</title>").next())
        .map(|t| html_unescape(t.split(" - ").next().unwrap_or(t).split(" by ").next().unwrap_or(t).trim()))
        .unwrap_or_else(|| "Apple Music".into());
    let cover = html.split(r#"property="og:image" content=""#).nth(1).and_then(|t| t.split('"').next()).map(String::from);
    // how many songs the list has: "trackCount" in its data, or "Playlist · 261 Songs" in its description
    let declared = find_number(&v, "trackCount").or_else(|| {
        let d = html.split(r#"property="og:description" content=""#).nth(1)?.split('"').next()?;
        let w: Vec<&str> = d.split_whitespace().collect();
        w.windows(2).find(|p| p[1].eq_ignore_ascii_case("songs")).and_then(|p| p[0].replace([',', '.', '\u{a0}', '\u{202f}'], "").parse().ok())
    });
    let mut seen = std::collections::HashSet::new();
    tracks.retain(|t| seen.insert((t.title.clone(), t.artist.clone())));
    // the share picture has white borders: the first song's square artwork is the cover
    let cover = tracks.first().and_then(|t| t.cover.clone()).or(cover);
    if tracks.is_empty() {
        return Err(no_songs());
    }
    Ok(Found { name, cover, tracks, service: Service::Apple, declared })
}

/// The first number named `key` anywhere in `v`.
fn find_number(v: &Value, key: &str) -> Option<usize> {
    match v {
        Value::Object(o) => o.get(key).and_then(|n| n.as_u64()).map(|n| n as usize).or_else(|| o.values().find_map(|x| find_number(x, key))),
        Value::Array(a) => a.iter().find_map(|x| find_number(x, key)),
        _ => None,
    }
}

fn collect_apple(v: &Value, out: &mut Vec<Track>) {
    match v {
        Value::Object(o) => {
            if let (Some(title), Some(artist), Some(dur)) =
                (o.get("title").and_then(|x| x.as_str()), o.get("artistName").and_then(|x| x.as_str()), o.get("duration").and_then(|x| x.as_f64()))
            {
                let album = o.get("tertiaryLinks").and_then(|l| l.get(0)).and_then(|l| l["title"].as_str()).unwrap_or("");
                let album = album.trim_end_matches(" - Single").trim_end_matches(" - EP").to_string();
                let cover = o
                    .get("artwork")
                    .and_then(|a| a.pointer("/dictionary/url"))
                    .and_then(|u| u.as_str())
                    .map(|u| u.replace("{w}", "600").replace("{h}", "600").replace("{c}", "bb").replace("{f}", "jpg"));
                out.push(Track { title: title.into(), artist: artist.into(), album, dur: dur / 1000.0, cover, ..Default::default() });
                return;
            }
            for x in o.values() {
                collect_apple(x, out);
            }
        }
        Value::Array(a) => {
            for x in a {
                collect_apple(x, out);
            }
        }
        _ => {}
    }
}

fn html_unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .chars()
        // invisible direction marks Apple puts around names
        .filter(|c| !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{feff}'))
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the window says when a link gives nothing is said in the person's language.
    #[test]
    fn why_a_link_gave_nothing_has_its_french() {
        let (code, words) = (include_str!("import.rs"), include_str!("i18n.rs"));
        let code = code.split("mod tests").next().unwrap();
        for bare in ["Err(\"", "ok_or(\""] {
            assert!(!code.contains(bare), "{bare}");
        }
        let said: Vec<&str> = code.split("tr(\"").skip(1).filter_map(|t| t.split('"').next()).collect();
        assert!(said.len() >= 5);
        for t in said {
            assert!(words.contains(&format!("\"{t}\" =>")), "{t}");
        }
    }

    /// A Deezer album whose answers always say "next page" stops after 100 pages, as a playlist does (audit #12).
    #[test]
    fn deezer_album_pages_have_an_end() {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let n = asked.clone();
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let mut c = c;
                let mut buf = [0u8; 4096];
                let got = c.read(&mut buf).unwrap_or(0);
                let path = String::from_utf8_lossy(&buf[..got]).split(' ').nth(1).unwrap_or("/").to_string();
                let body = if path.starts_with("/album/777/tracks") {
                    let k = n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    format!(
                        r#"{{"data":[{{"id":{k},"title":"Endless {k}","duration":100,"artist":{{"name":"Loop Band"}}}}],"next":"https://api.deezer.com/album/777/tracks?index={k}"}}"#
                    )
                } else {
                    r#"{"title":"Never Ends","nb_tracks":5,"cover_xl":null}"#.to_string()
                };
                let _ = c.write_all(
                    format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                        .as_bytes(),
                );
            }
        });
        // (only this test sets it: the other tests never call Deezer)
        unsafe { std::env::set_var("PLUME_MUSIC_DEEZER", format!("http://127.0.0.1:{port}")) };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(deezer("https://www.deezer.com/album/777").map(|f| f.tracks.len()));
        });
        let got = rx.recv_timeout(Duration::from_secs(60));
        assert!(matches!(got, Ok(Ok(n)) if n <= 100), "{got:?}, pages asked: {}", asked.load(std::sync::atomic::Ordering::SeqCst));
    }

    /// Each page read has a folder of its own (a cancelled import's clean-up never removes the next one's), and the
    /// folders of a Plume Music killed during a read are removed at the next launch, nothing else (audit #6).
    #[test]
    fn page_reader_folders() {
        let d = std::env::temp_dir().join(format!("plume-music-test-readers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (page_reader_dir(&d), page_reader_dir(&d));
        assert_ne!(a, b, "two reads, two folders");
        assert!(a.starts_with(&d) && a.file_name().unwrap().to_string_lossy().starts_with(&format!("page-reader-{}", std::process::id())));
        for n in [
            "page-reader-4000000001",
            "page-reader-4000000002-7",
            "page-reader-4000000003-2",
            "page-reader-x",
            "page-reader-12-ab",
            "other-4000000001",
            "page-reader-4000000004.txt",
        ] {
            if n.ends_with(".txt") {
                std::fs::write(d.join(n), b"x").unwrap();
            } else {
                std::fs::create_dir_all(d.join(n).join("EBWebView")).unwrap();
            }
        }
        std::fs::create_dir_all(&a).unwrap();
        // 4000000003 still runs
        sweep_page_readers(&d, &|pid| pid == 4000000003 || pid == std::process::id());
        let mut left: Vec<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        let mut want = vec![
            a.file_name().unwrap().to_string_lossy().into_owned(),
            "other-4000000001".into(),
            "page-reader-12-ab".into(),
            "page-reader-4000000003-2".into(),
            "page-reader-4000000004.txt".into(),
            "page-reader-x".into(),
        ];
        want.sort();
        assert_eq!(left, want);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn links_of_one_list() {
        let s = |a: &str, b: &str| same_source(a, b);
        assert!(s("https://open.spotify.com/playlist/abc?si=1", "https://open.spotify.com/intl-fr/playlist/abc?si=2"));
        assert!(!s("https://open.spotify.com/playlist/abc", "https://open.spotify.com/playlist/abd"));
        assert!(!s("https://open.spotify.com/playlist/abc", "https://open.spotify.com/album/abc"));
        assert!(s("https://music.apple.com/fr/playlist/x/pl.u-1", "https://music.apple.com/us/playlist/x/pl.u-1"));
        assert!(s("https://www.youtube.com/playlist?list=PL1", "https://music.youtube.com/playlist?list=PL1&si=9"));
        assert!(!s("https://www.youtube.com/playlist?list=PL1", "https://www.youtube.com/playlist?list=PL2"));
        assert!(s("https://soundcloud.com/me/sets/one?utm=1", "https://soundcloud.com/me/sets/one"));
        assert!(s("https://www.deezer.com/fr/playlist/12", "https://www.deezer.com/playlist/12"));
        assert!(!s("not a link", "not a link"));
    }

    #[test]
    fn services() {
        assert_eq!(service("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=x"), Some(Service::Spotify));
        assert_eq!(service("https://music.apple.com/us/playlist/x/pl.1"), Some(Service::Apple));
        assert_eq!(service("https://soundcloud.com/a/sets/b"), Some(Service::SoundCloud));
        assert_eq!(service("https://www.youtube.com/playlist?list=PL1"), Some(Service::YouTube));
        assert_eq!(service("hello"), None);
        assert_eq!(service("https://www.deezer.com/fr/playlist/1071669561"), Some(Service::Deezer));
        assert_eq!(deezer_ref("https://www.deezer.com/fr/playlist/1071669561?utm=x"), Some(("playlist".into(), "1071669561".into())));
        assert_eq!(deezer_ref("https://www.deezer.com/album/302127"), Some(("album".into(), "302127".into())));
        let copied = "https://open.spotify.com/track/3YeJXuRSNS5FYwOsDu44kD\r\nhttps://open.spotify.com/track/1bDbXMyjaUIooNwFE9wn0N?si=x\r\nspotify:track:3YeJXuRSNS5FYwOsDu44kD";
        assert_eq!(spotify_track_ids(copied), vec!["3YeJXuRSNS5FYwOsDu44kD".to_string(), "1bDbXMyjaUIooNwFE9wn0N".to_string()]);
        assert!(spotify_track_ids("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M").is_empty());
    }

    #[test]
    fn spotify_public_page() {
        assert_eq!(base64("aGVsbG8gd29ybGQ=").unwrap(), b"hello world");
        assert_eq!(base64("aGk").unwrap(), b"hi");
        assert!(base64("a$b").is_none());
        // the page as Spotify draws it for a program (invented songs): count, first songs
        let state = serde_json::json!({"entities": {"items": {"spotify:playlist:abc": {"name": "Invented", "content": {"totalCount": 261, "items": [
            {"itemV3": {"data": {"identityTrait": {"name": "Paper Kettle", "contributors": {"items": [{"name": "The Tin Boats"}, {"name": "Velvet Ladder"}]},
                "contentHierarchyParent": {"identityTrait": {"name": "Harbour"}}},
                "consumptionExperienceTrait": {"duration": {"seconds": 201}, "contentRatings": ["CONTENT_RATING_EXPLICIT"]}}}},
            {"itemV3": {"data": {"identityTrait": {"name": ""}}}}]}}}}});
        let b64 = |b: &[u8]| {
            const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            b.chunks(3)
                .flat_map(|c| {
                    let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
                    (0..=c.len()).map(move |i| A[(n >> (18 - 6 * i) & 63) as usize] as char).collect::<Vec<_>>()
                })
                .collect::<String>()
        };
        let html = format!(
            r#"<head><meta name="music:song_count" content="999"/></head><script id="initialState" type="text/plain">{}</script>"#,
            b64(state.to_string().as_bytes())
        );
        let p = read_spotify_page(&html, "playlist", "abc").unwrap();
        assert_eq!(p.total, Some(261));
        assert_eq!(p.tracks.len(), 1);
        let t = &p.tracks[0];
        assert!(t.title == "Paper Kettle" && t.artist == "The Tin Boats, Velvet Ladder" && t.album == "Harbour" && t.dur == 201.0 && t.explicit, "{t:?}");
        // the state gone: the count of the meta tag; nothing at all: None
        assert_eq!(read_spotify_page(r#"<meta name="music:song_count" content="80"/>"#, "playlist", "abc").unwrap().total, Some(80));
        assert!(read_spotify_page("<html>web player</html>", "playlist", "abc").is_none());
    }

    #[test]
    #[ignore] // network
    fn live_spotify_and_apple() {
        let f = read("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M").unwrap();
        assert!(f.tracks.len() >= 20 && f.tracks.iter().all(|t| !t.title.is_empty() && t.dur > 30.0), "{}", f.tracks.len());
        let d = read("https://www.deezer.com/playlist/1071669561").unwrap();
        assert!(d.tracks.len() >= 20 && d.tracks.iter().all(|t| !t.title.is_empty() && !t.artist.is_empty() && t.dur > 30.0), "{}", d.tracks.len());
        let t = spotify_track("3YeJXuRSNS5FYwOsDu44kD").expect("song page");
        assert!(t.title.contains("Dark Knight Dummo") && t.artist.contains("Trippie Redd") && t.dur > 200.0, "{t:?}");
        let f = read("https://music.apple.com/us/playlist/todays-hits/pl.f4d106fed2bd41149aaacabb233eb5eb").unwrap();
        assert!(f.tracks.len() >= 20, "{}", f.tracks.len());
        assert!(f.tracks.iter().all(|t| !t.artist.is_empty()));
    }
}
