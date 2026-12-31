//! Artists on YouTube Music: an artist's page (picture, most played songs, every album, single and EP, music videos,
//! the albums they appear on, similar artists), an album's page, the search of an artist known only by a NAME (a file,
//! an import), and what the songs' bylines say about who is who. What was fetched is kept in memory and on disk
//! (<data>/artists/), so a page opened once opens at once the next time.

use crate::{
    library::{Track, data_dir},
    nocase,
    uploads::{self, Read, Seen, Upload},
    yt,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{LazyLock, Mutex, MutexGuard},
};

/// An artist's page is fetched again when it is older than this (it is shown at once meanwhile).
const FRESH: u64 = 3 * 24 * 3600;
/// YouTube Music's search filter "artists".
const ARTISTS: &str = "EgWKAQIgAWoKEAkQBRAKEAMQBA%3D%3D";
/// The songs that never came out are looked for again after this long (they are kept with the page).
const LOOSE_FRESH: u64 = 7 * 24 * 3600;
/// What the pages kept on disk hold. 1: the name and the picture of the page's own header (before, the name could be
/// that of a menu in it), which videos are official, the live performances.
const FORM: u32 = 1;
/// The most items of a long list fetched (a discography has rarely more).
const MAX_LIST: usize = 400;

/// An album, single or EP (an album page of YouTube Music).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Release {
    /// "MPREb_…".
    pub id: String,
    pub title: String,
    /// What YouTube Music says under it ("Album • 2023", "Single • 2022", "2021").
    pub sub: String,
    pub cover: Option<String>,
    pub explicit: bool,
}

/// Another artist (similar, or a choice for a name).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Someone {
    /// "UC…".
    pub id: String,
    pub name: String,
    pub sub: String,
    pub picture: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtistPage {
    pub id: String,
    pub name: String,
    pub picture: Option<String>,
    /// Most played first (YouTube Music's "Top songs", then its full list when it gives one).
    pub top: Vec<Track>,
    pub albums: Vec<Release>,
    pub singles: Vec<Release>,
    /// Music videos (played as songs).
    pub videos: Vec<Track>,
    /// The videos YouTube Music calls "Live performances".
    pub lives: Vec<Track>,
    /// The keys of the videos it says are official.
    pub official: HashSet<String>,
    /// Songs that never came out, as other people put them on YouTube, and when they were looked for (0: never).
    pub loose: Vec<Track>,
    pub loose_at: u64,
    /// Albums of others the artist is on.
    pub appears: Vec<Release>,
    pub similar: Vec<Someone>,
    /// Where the full lists are (fetched after the page: (browse id, params)).
    pub top_more: Option<String>,
    pub albums_more: Option<(String, String)>,
    pub singles_more: Option<(String, String)>,
    pub videos_more: Option<String>,
    /// The full lists are in (the page alone shows 10 albums).
    pub complete: bool,
    /// When it was fetched (seconds).
    pub at: u64,
    /// See `FORM`.
    pub form: u32,
}

impl ArtistPage {
    /// The songs that never came out are to be looked for.
    pub fn loose_old(&self) -> bool {
        self.complete && !self.name.is_empty() && now().saturating_sub(self.loose_at) > LOOSE_FRESH
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AlbumPage {
    pub id: String,
    pub title: String,
    pub sub: String,
    /// The album's artists (name, page id; the id may be empty).
    pub artists: Vec<(String, String)>,
    pub cover: Option<String>,
    pub tracks: Vec<Track>,
    pub at: u64,
}

/// What an artist's NAME leads to.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    One(String),
    /// Several artists could be it: the person chooses.
    Choices(Vec<Someone>),
    None,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Memo {
    /// A song (its key) → its artists as YouTube Music links them (name, page id).
    bylines: HashMap<String, Vec<(String, String)>>,
    /// A name (lower case) chosen once → its page id.
    names: HashMap<String, String>,
    #[serde(skip)]
    dirty: bool,
    #[serde(skip)]
    loaded: bool,
    /// The known names (lower case) that hold a separator ("tyler, the creator"): the only ones `split` keeps whole,
    /// by what they start with up to that separator (`head`: "tyler"). `split` looks only at the names starting like
    /// the line where it cuts: it runs for every song of the library's Artists at each repaint.
    #[serde(skip)]
    known: HashMap<String, HashSet<String>>,
    #[serde(skip)]
    pages: HashMap<String, ArtistPage>,
    #[serde(skip)]
    albums: HashMap<String, AlbumPage>,
}

static MEMO: LazyLock<Mutex<Memo>> = LazyLock::new(Default::default);

impl Memo {
    /// A name now known (lower case).
    fn know(&mut self, name: String) {
        if name.len() > 1 && SEPS.iter().any(|s| name.contains(*s)) {
            self.known.entry(head(&name)).or_default().insert(name);
        }
    }
}

/// A text in lower case up to its first separator (", ", " & ", " feat. "…): "Tyler, The Creator, Kali" → "tyler".
fn head(s: &str) -> String {
    // (lowered letter by letter, as `nocase` compares)
    // (a Greek sigma at the end of a word has its own small letter: the same one both ways, or the names would not meet)
    let low: String = s.chars().flat_map(char::to_lowercase).map(|c| if c == 'ς' { 'σ' } else { c }).collect();
    let cut = SEPS.iter().filter_map(|sep| low.find(sep.to_lowercase().as_str())).min().unwrap_or(low.len());
    low[..cut].to_string()
}

fn memo() -> MutexGuard<'static, Memo> {
    let m = MEMO.lock().unwrap_or_else(|e| e.into_inner());
    if m.loaded {
        return m;
    }
    // the file is read without the lock (the window takes it for every artist line it draws)
    drop(m);
    let d = std::fs::read(dir().join("memo.json")).ok().and_then(|b| serde_json::from_slice::<Memo>(&b).ok());
    let mut m = MEMO.lock().unwrap_or_else(|e| e.into_inner());
    if !m.loaded {
        m.loaded = true;
        if let Some(d) = d {
            // (what was learned meanwhile wins over the file)
            for (k, v) in d.bylines {
                m.bylines.entry(k).or_insert(v);
            }
            for (k, v) in d.names {
                m.names.entry(k).or_insert(v);
            }
        }
        let names: Vec<String> = m.bylines.values().flatten().map(|(n, _)| n.to_lowercase()).collect();
        for n in names {
            m.know(n);
        }
    }
    m
}

pub fn dir() -> PathBuf {
    data_dir().join("artists")
}

fn now() -> u64 {
    crate::library::now()
}

/// Writes what was learned (the bylines and the names chosen), when something changed.
pub fn save() {
    save_in(&dir());
}

#[cfg(test)]
static LOCKED_WHILE_WRITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn save_in(dir: &std::path::Path) {
    let mut m = memo();
    if !m.dirty {
        return;
    }
    m.dirty = false;
    // (a big library learns many songs: the oldest are not worth more than 20,000)
    if m.bylines.len() > 20_000 {
        let extra: Vec<String> = m.bylines.keys().take(m.bylines.len() - 20_000).cloned().collect();
        for k in extra {
            m.bylines.remove(&k);
        }
    }
    // a copy taken under the lock; made into JSON and written without it (the window takes it for every artist line
    // it draws)
    let copy = json!({ "bylines": m.bylines, "names": m.names });
    drop(m);
    let _ = std::fs::create_dir_all(dir);
    if let Ok(b) = serde_json::to_vec(&copy) {
        let tmp = dir.join("memo.tmp");
        // (another thread must be able to take the lock now, the way the window does: it waits for it, so other
        // tests holding the lock a moment do not count, and a lock held here until after the write never lets it in)
        #[cfg(test)]
        {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _taken = MEMO.lock();
                let _ = tx.send(());
            });
            let free = rx.recv_timeout(std::time::Duration::from_secs(10)).is_ok();
            LOCKED_WHILE_WRITING.store(!free, std::sync::atomic::Ordering::SeqCst);
        }
        if std::fs::write(&tmp, b).is_ok() {
            let _ = std::fs::rename(tmp, dir.join("memo.json"));
        }
    }
}

// ───────────────────────── names ─────────────────────────

/// A name for comparing: lower case, letters and digits only.
pub fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// A song's artists as YouTube Music links them (from a search, a radio, an album, an artist's page).
pub fn learn(key: &str, who: Vec<(String, String)>) {
    if who.is_empty() || who.iter().all(|(_, id)| id.is_empty()) {
        return;
    }
    let mut m = memo();
    for (n, _) in &who {
        m.know(n.to_lowercase());
    }
    if m.bylines.get(key) != Some(&who) {
        m.bylines.insert(key.to_string(), who);
        m.dirty = true;
    }
}

/// The page id YouTube Music gave for this artist of this song (None: not known).
pub fn id_of(key: &str, name: &str) -> Option<String> {
    let m = memo();
    let n = norm(name);
    m.bylines.get(key)?.iter().find(|(x, id)| norm(x) == n && !id.is_empty()).map(|(_, id)| id.clone())
}

/// The page chosen once for this name.
pub fn chosen(name: &str) -> Option<String> {
    memo().names.get(&name.to_lowercase()).cloned()
}

pub fn choose(name: &str, id: &str) {
    let mut m = memo();
    m.names.insert(name.to_lowercase(), id.to_string());
    m.dirty = true;
}

const SEPS: [&str; 10] = [", ", " & ", " feat. ", " feat ", " ft. ", " featuring ", " x ", " X ", "; ", " / "];

/// The artists in a song's artist line, where each one is in it (byte ranges), in order. YouTube Music's own names
/// first (a name like "Tyler, The Creator" or "Earth, Wind & Fire" stays whole); otherwise the line is cut at ", ",
/// " & ", " feat. ", " x "…, a known artist's whole name kept together.
pub fn split(line: &str, key: &str) -> Vec<(usize, usize)> {
    if line.trim().is_empty() {
        return Vec::new();
    }
    let m = memo();
    // (every position below is taken on `line` itself: a lower-cased copy can be longer or shorter in bytes)
    // the song's byline: each of its names where it is
    if let Some(who) = m.bylines.get(key) {
        let mut out = Vec::new();
        let mut from = 0;
        for (n, _) in who {
            let l = n.to_lowercase();
            if !l.is_empty()
                && let Some((a, b)) = nocase::find_from(line, from, &l)
            {
                out.push((a, b));
                from = b;
            }
        }
        if out.len() == who.len() && !out.is_empty() {
            return out;
        }
    }
    // one name only: nothing to cut
    if !SEPS.iter().any(|s| line.contains(*s)) {
        let t = line.trim_end();
        let start = line.len() - line.trim_start().len();
        return vec![(start, t.len())];
    }
    let mut out = Vec::new();
    let mut i = 0;
    let n = line.len();
    while i < n {
        // spaces and separators before a name
        let rest = &line[i..];
        if let Some(sep) = SEPS.iter().find(|s| rest.starts_with(**s)) {
            i += sep.len();
            continue;
        }
        if rest.starts_with(' ') {
            i += 1;
            continue;
        }
        // a known name as a whole, the longest one that ends where a name can end (only names that hold a separator
        // matter, the others are found by cutting; a name that starts here starts like the text here)
        let whole = m
            .known
            .get(&head(rest))
            .into_iter()
            .flatten()
            .filter_map(|k| nocase::starts_with(rest, k))
            .filter(|&len| {
                let end = &rest[len..];
                end.is_empty() || SEPS.iter().any(|s| end.starts_with(*s))
            })
            .max();
        let end = match whole {
            Some(len) => i + len,
            None => SEPS.iter().filter_map(|s| rest.find(*s)).min().map(|j| i + j).unwrap_or(n),
        };
        let name = line[i..end].trim_end();
        if !name.is_empty() {
            out.push((i, i + name.len()));
        }
        i = end.max(i + 1);
        while i < n && !line.is_char_boundary(i) {
            i += 1;
        }
    }
    out
}

/// The artists' names of a line.
pub fn names(line: &str, key: &str) -> Vec<String> {
    split(line, key).into_iter().map(|(a, b)| line[a..b].to_string()).collect()
}

// ───────────────────────── YouTube Music's answers ─────────────────────────

fn runs_text(v: &Value) -> String {
    v["runs"].as_array().map(|r| r.iter().filter_map(|x| x["text"].as_str()).collect::<String>()).unwrap_or_default()
}

const PAGE_TYPE: &str = "/navigationEndpoint/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType";

fn page_type(v: &Value) -> &str {
    v.pointer(PAGE_TYPE).and_then(|p| p.as_str()).unwrap_or("")
}

fn browse_id(v: &Value) -> Option<String> {
    v.pointer("/navigationEndpoint/browseEndpoint/browseId").and_then(|b| b.as_str()).map(String::from)
}

/// The biggest picture of a thumbnail list, square.
fn picture(v: &Value) -> Option<String> {
    let list = v.as_array()?;
    let url = list.last()?["url"].as_str()?;
    Some(square(url))
}

/// A Google picture as a square of 544 px (an artist's banner is wide: its middle).
pub fn square(url: &str) -> String {
    match url.rfind("=w") {
        Some(i) if url.contains("googleusercontent") => format!("{}=w544-h544-p-l90-rj", &url[..i]),
        _ => url.to_string(),
    }
}

/// Every object under `key`, anywhere in `v`, in order.
fn find_all<'a>(v: &'a Value, key: &str, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                if k == key {
                    out.push(x);
                } else {
                    find_all(x, key, out);
                }
            }
        }
        Value::Array(a) => {
            for x in a {
                find_all(x, key, out);
            }
        }
        _ => {}
    }
}

/// The artists of a byline (name, page id), the album, and the length.
fn byline(runs: &[Value]) -> (Vec<(String, String)>, String, f64) {
    let (mut who, mut album, mut dur) = (Vec::new(), String::new(), 0.0);
    for r in runs {
        let text = r["text"].as_str().unwrap_or("");
        match page_type(r) {
            "MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL" => who.push((text.to_string(), browse_id(r).unwrap_or_default())),
            "MUSIC_PAGE_TYPE_ALBUM" => album = text.to_string(),
            _ => {
                if text.contains(':')
                    && let Some(d) = yt::parse_clock(text)
                {
                    dur = d;
                }
            }
        }
    }
    (who, album, dur)
}

/// A song of a list (an artist's top songs, an album, a playlist). `album`: the album's name, artists and cover when
/// the rows do not say them.
fn list_song(r: &Value, album: Option<&AlbumPage>) -> Option<Track> {
    let id = r.pointer("/playlistItemData/videoId").and_then(|x| x.as_str())?;
    let cols = r["flexColumns"].as_array().cloned().unwrap_or_default();
    let col = |i: usize| cols.get(i).map(|c| c["musicResponsiveListItemFlexColumnRenderer"]["text"].clone()).unwrap_or(Value::Null);
    let title = runs_text(&col(0));
    let mut who = Vec::new();
    let mut alb = String::new();
    let mut dur = 0.0;
    for i in 1..cols.len() {
        let runs = col(i)["runs"].as_array().cloned().unwrap_or_default();
        let (w, a, d) = byline(&runs);
        if who.is_empty() {
            who = w;
        }
        if alb.is_empty() {
            alb = a;
        }
        if d > 0.0 {
            dur = d;
        }
    }
    // an album's rows: the artists only when they differ from the album's
    if who.is_empty() {
        match album {
            Some(a) => who = a.artists.clone(),
            None => {
                if let Some(t) = col(1)["runs"].as_array().and_then(|r| r.first()).and_then(|r| r["text"].as_str()) {
                    who.push((t.to_string(), String::new()));
                }
            }
        }
    }
    for c in r["fixedColumns"].as_array().into_iter().flatten() {
        let t = runs_text(&c["musicResponsiveListItemFixedColumnRenderer"]["text"]);
        if let Some(d) = yt::parse_clock(&t).filter(|_| t.contains(':')) {
            dur = d;
        }
    }
    let cover = r.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails").and_then(picture).or_else(|| album.and_then(|a| a.cover.clone()));
    let key = format!("yt:{id}");
    learn(&key, who.clone());
    Some(Track {
        key,
        title,
        artist: who.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", "),
        album: if alb.is_empty() { album.map(|a| a.title.clone()).unwrap_or_default() } else { alb },
        dur,
        yt: Some(id.to_string()),
        cover,
        explicit: yt::explicit_badge(r),
        ..Default::default()
    })
}

fn release(r: &Value) -> Option<Release> {
    let id = browse_id(r)?;
    Some(Release {
        id,
        title: runs_text(&r["title"]),
        sub: runs_text(&r["subtitle"]),
        cover: r.pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails").and_then(picture),
        explicit: yt::explicit_badge(r),
    })
}

/// A video of a carousel (a music video), as a song.
fn video(r: &Value) -> Option<Track> {
    let id = r.pointer("/navigationEndpoint/watchEndpoint/videoId").and_then(|x| x.as_str())?;
    let runs = r["subtitle"]["runs"].as_array().cloned().unwrap_or_default();
    let (mut who, _, _) = byline(&runs);
    if who.is_empty()
        && let Some(t) = runs.first().and_then(|r| r["text"].as_str())
    {
        who.push((t.to_string(), String::new()));
    }
    let key = format!("yt:{id}");
    learn(&key, who.clone());
    Some(Track {
        key,
        title: runs_text(&r["title"]),
        artist: who.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", "),
        yt: Some(id.to_string()),
        cover: r
            .pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails")
            .and_then(|t| t.as_array()?.last()?["url"].as_str().map(String::from)),
        explicit: yt::explicit_badge(r),
        ..Default::default()
    })
}

/// Keeps the keys of the videos of these rows that YouTube Music calls official clips.
fn official<'a>(rows: impl Iterator<Item = &'a Value>, out: &mut HashSet<String>) {
    for r in rows.filter(|r| yt::video_type(r) == "MUSIC_VIDEO_TYPE_OMV") {
        let id = r.pointer("/playlistItemData/videoId").or(r.pointer("/navigationEndpoint/watchEndpoint/videoId")).and_then(|x| x.as_str());
        out.extend(id.map(|i| format!("yt:{i}")));
    }
}

fn someone(r: &Value) -> Option<Someone> {
    let id = browse_id(r).filter(|b| b.starts_with("UC"))?;
    Some(Someone {
        id,
        name: runs_text(&r["title"]),
        sub: runs_text(&r["subtitle"]),
        picture: r.pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails").and_then(picture),
    })
}

/// Reads an artist's page (`browse` of its "UC…" id).
pub fn parse_artist(id: &str, v: &Value) -> ArtistPage {
    let mut p = ArtistPage { id: id.to_string(), at: now(), form: FORM, ..Default::default() };
    // the header's OWN title and picture: the menus and dialogs inside it have titles too ("Subscribe to this artist")
    let headers = || v["header"].as_object().into_iter().flat_map(|h| h.values());
    if let Some(h) = headers().find(|h| !runs_text(&h["title"]).is_empty()) {
        p.name = runs_text(&h["title"]);
        p.picture = ["foregroundThumbnail", "thumbnail"]
            .iter()
            .find_map(|k| h[*k].pointer("/musicThumbnailRenderer/thumbnail/thumbnails").or(h[*k].get("thumbnails")).and_then(picture));
    }
    let sections = v
        .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(|s| s.as_array())
        .cloned()
        .unwrap_or_default();
    for s in sections {
        if let Some(shelf) = s.get("musicShelfRenderer") {
            // the most played songs
            for it in shelf["contents"].as_array().into_iter().flatten() {
                if let Some(t) = list_song(&it["musicResponsiveListItemRenderer"], None) {
                    p.top.push(t);
                }
            }
            p.top_more = shelf.pointer("/bottomEndpoint/browseEndpoint/browseId").and_then(|b| b.as_str()).map(String::from);
            continue;
        }
        let Some(c) = s.get("musicCarouselShelfRenderer") else { continue };
        let head = &c["header"]["musicCarouselShelfBasicHeaderRenderer"];
        let title = runs_text(&head["title"]).to_lowercase();
        let more = head.pointer("/moreContentButton/buttonRenderer/navigationEndpoint/browseEndpoint");
        let more_id = more.and_then(|m| m["browseId"].as_str()).map(String::from);
        let more_params = more.and_then(|m| m["params"].as_str()).unwrap_or("").to_string();
        let items: Vec<&Value> = c["contents"].as_array().into_iter().flatten().filter_map(|i| i.get("musicTwoRowItemRenderer")).collect();
        let albums = items.iter().any(|r| page_type(r) == "MUSIC_PAGE_TYPE_ALBUM");
        let artists = items.iter().any(|r| page_type(r) == "MUSIC_PAGE_TYPE_ARTIST");
        let videos = items.iter().any(|r| r.pointer("/navigationEndpoint/watchEndpoint/videoId").is_some());
        if albums && title.starts_with("album") {
            p.albums = items.iter().filter_map(|r| release(r)).collect();
            p.albums_more = more_id.map(|i| (i, more_params));
        } else if albums && title.starts_with("single") {
            p.singles = items.iter().filter_map(|r| release(r)).collect();
            p.singles_more = more_id.map(|i| (i, more_params));
        } else if albums {
            // "Appears on", "Featured on" when it holds albums
            p.appears.extend(items.iter().filter_map(|r| release(r)));
        } else if artists {
            p.similar = items.iter().filter_map(|r| someone(r)).collect();
        } else if videos && title == "videos" {
            p.videos = items.iter().filter_map(|r| video(r)).collect();
            p.videos_more = more_id;
            official(items.iter().copied(), &mut p.official);
        } else if videos && title.starts_with("live") {
            p.lives = items.iter().filter_map(|r| video(r)).collect();
        }
    }
    apart_lives(&mut p);
    // (a song in the top songs and in a single: once each, the singles of an album not again among the singles)
    let album_titles: HashSet<String> = p.albums.iter().map(|a| norm(&a.title)).collect();
    p.singles.retain(|s| !album_titles.contains(&norm(&s.title)) || s.sub.to_lowercase().contains("ep"));
    p
}

/// A live performance is among those, not among the clips too.
fn apart_lives(p: &mut ArtistPage) {
    let lives: HashSet<&String> = p.lives.iter().map(|t| &t.key).collect();
    p.videos.retain(|t| !lives.contains(&t.key));
}

/// Reads an album's page (`browse` of its "MPREb_…" id).
pub fn parse_album(id: &str, v: &Value) -> AlbumPage {
    let mut a = AlbumPage { id: id.to_string(), at: now(), ..Default::default() };
    let mut heads = Vec::new();
    find_all(v, "musicResponsiveHeaderRenderer", &mut heads);
    if heads.is_empty() {
        find_all(v, "musicDetailHeaderRenderer", &mut heads);
    }
    if let Some(h) = heads.first() {
        a.title = runs_text(&h["title"]);
        a.sub = runs_text(&h["subtitle"]);
        let runs = h["straplineTextOne"]["runs"].as_array().cloned().unwrap_or_default();
        let (who, _, _) = byline(&runs);
        a.artists =
            if who.is_empty() { runs.first().and_then(|r| r["text"].as_str()).map(|t| vec![(t.to_string(), String::new())]).unwrap_or_default() } else { who };
        let mut thumbs = Vec::new();
        find_all(&h["thumbnail"], "thumbnails", &mut thumbs);
        a.cover = thumbs.first().and_then(|t| picture(t));
    }
    let mut rows = Vec::new();
    find_all(v, "musicResponsiveListItemRenderer", &mut rows);
    let head = a.clone();
    a.tracks = rows.into_iter().filter_map(|r| list_song(r, Some(&head))).collect();
    a
}

/// The items of a grid (an artist's every album or single) and where the rest is.
fn grid(v: &Value) -> (Vec<Release>, Option<String>) {
    let mut grids = Vec::new();
    find_all(v, "gridRenderer", &mut grids);
    find_all(v, "gridContinuation", &mut grids);
    let mut out = Vec::new();
    let mut next = None;
    for g in grids {
        out.extend(g["items"].as_array().into_iter().flatten().filter_map(|i| i.get("musicTwoRowItemRenderer")).filter_map(release));
        if next.is_none() {
            next = g.pointer("/continuations/0/nextContinuationData/continuation").and_then(|c| c.as_str()).map(String::from);
        }
    }
    (out, next)
}

/// The songs of a playlist page (an artist's full "Top songs", its videos) and where the rest is.
fn playlist(v: &Value) -> (Vec<Track>, Option<String>) {
    let mut rows = Vec::new();
    find_all(v, "musicResponsiveListItemRenderer", &mut rows);
    let out = rows.into_iter().filter_map(|r| list_song(r, None)).collect();
    let mut tok = Vec::new();
    find_all(v, "continuationCommand", &mut tok);
    let next = tok.first().and_then(|t| t["token"].as_str()).map(String::from);
    (out, next)
}

/// Artists of a search (filter "artists").
pub fn parse_search(v: &Value) -> Vec<Someone> {
    let mut rows = Vec::new();
    find_all(v, "musicResponsiveListItemRenderer", &mut rows);
    rows.into_iter()
        .filter_map(|r| {
            let id = browse_id(r).filter(|b| b.starts_with("UC"))?;
            let cols = r["flexColumns"].as_array()?;
            let col = |i: usize| cols.get(i).map(|c| runs_text(&c["musicResponsiveListItemFlexColumnRenderer"]["text"])).unwrap_or_default();
            Some(Someone { id, name: col(0), sub: col(1), picture: r.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails").and_then(picture) })
        })
        .collect()
}

// ───────────────────────── fetching ─────────────────────────

/// The first answer's visitor (YouTube Music gives the rest of a long list only to the same visitor).
fn visitor(v: &Value) -> Option<String> {
    v.pointer("/responseContext/visitorData").and_then(|x| x.as_str()).map(String::from)
}

fn more_grid(id: &str, params: &str) -> Vec<Release> {
    let body = if params.is_empty() { json!({ "browseId": id }) } else { json!({ "browseId": id, "params": params }) };
    let Ok(v) = yt::innertube_visitor("browse", body, None) else { return Vec::new() };
    let who = visitor(&v);
    let (mut out, mut next) = grid(&v);
    while let Some(tok) = next.take() {
        if out.len() >= MAX_LIST {
            break;
        }
        let Ok(c) = yt::innertube_visitor("browse", json!({ "continuation": tok }), who.as_deref()) else { break };
        let (more, n) = grid(&c);
        if more.is_empty() {
            break;
        }
        out.extend(more);
        next = n;
    }
    out
}

fn more_songs(id: &str, max: usize, clips: &mut HashSet<String>) -> Vec<Track> {
    let Ok(v) = yt::innertube_visitor("browse", json!({ "browseId": id }), None) else { return Vec::new() };
    let who = visitor(&v);
    let mut clips_of = |v: &Value| {
        let mut rows = Vec::new();
        find_all(v, "musicResponsiveListItemRenderer", &mut rows);
        official(rows.into_iter(), clips);
    };
    clips_of(&v);
    let (mut out, mut next) = playlist(&v);
    while let Some(tok) = next.take() {
        if out.len() >= max {
            break;
        }
        let Ok(c) = yt::innertube_visitor("browse", json!({ "continuation": tok }), who.as_deref()) else { break };
        clips_of(&c);
        let (more, n) = playlist(&c);
        if more.is_empty() {
            break;
        }
        out.extend(more);
        next = n;
    }
    out.truncate(max);
    out
}

fn page_file(id: &str) -> PathBuf {
    dir().join(format!("{}.json", crate::library::safe_name(id)))
}

/// An artist's page as it was last fetched (memory, then disk), and whether it is still fresh.
pub fn cached(id: &str) -> Option<(ArtistPage, bool)> {
    let mut m = memo();
    if let Some(p) = m.pages.get(id) {
        return Some((p.clone(), now().saturating_sub(p.at) < FRESH));
    }
    let mut p: ArtistPage = std::fs::read(page_file(id)).ok().and_then(|b| serde_json::from_slice(&b).ok())?;
    if p.form != FORM {
        // (kept by an older version: its name may not be the artist's; fetched again)
        p.name.clear();
        p.at = 0;
    }
    for t in p.top.iter().chain(&p.videos) {
        m.know(t.artist.to_lowercase());
    }
    m.pages.insert(id.to_string(), p.clone());
    let fresh = now().saturating_sub(p.at) < FRESH;
    Some((p, fresh))
}

fn keep(p: &ArtistPage) {
    let _ = std::fs::create_dir_all(dir());
    if let Ok(b) = serde_json::to_vec(p) {
        let tmp = page_file(&p.id).with_extension("tmp");
        if std::fs::write(&tmp, b).is_ok() {
            let _ = std::fs::rename(tmp, page_file(&p.id));
        }
    }
    let mut m = memo();
    m.know(p.name.to_lowercase());
    m.pages.insert(p.id.clone(), p.clone());
}

/// Fetches an artist's page: `first` gets it as soon as the page itself is read, then the full lists come (every album
/// and single, the most played songs) and the whole page is returned (and kept).
pub fn fetch(id: &str, first: impl FnOnce(ArtistPage)) -> Result<ArtistPage, String> {
    let v = yt::innertube("browse", json!({ "browseId": id }))?;
    let mut p = parse_artist(id, &v);
    if p.name.is_empty() && p.top.is_empty() && p.albums.is_empty() {
        // (an empty page: kept so, it is an answer too)
        p.complete = true;
        keep(&p);
        save();
        return Ok(p);
    }
    first(p.clone());
    if let Some((bid, params)) = p.albums_more.clone() {
        let all = more_grid(&bid, &params);
        if all.len() > p.albums.len() {
            p.albums = all;
        }
    }
    if let Some((bid, params)) = p.singles_more.clone() {
        let all = more_grid(&bid, &params);
        if all.len() > p.singles.len() {
            p.singles = all;
        }
    }
    if let Some(bid) = p.top_more.clone() {
        let all = more_songs(&bid, 100, &mut HashSet::new());
        if all.len() > p.top.len() {
            p.top = all;
        }
    }
    if let Some(bid) = p.videos_more.clone() {
        let all = more_songs(&bid, 60, &mut p.official);
        if all.len() > p.videos.len() {
            p.videos = all;
            apart_lives(&mut p);
        }
    }
    p.complete = true;
    // (what was found of its songs that never came out stays with it)
    if let Some((old, _)) = cached(id) {
        (p.loose, p.loose_at) = (old.loose, old.loose_at);
    }
    keep(&p);
    save();
    Ok(p)
}

// ───────────────────────── songs that never came out ─────────────────────────

/// An upload as a song: the names read in its title, the uploader kept with it. `ids`: artists' pages known.
fn upload_track(v: &Seen, r: &Read, ids: &[(String, String)]) -> Track {
    let key = format!("yt:{}", v.id);
    let who = r.artist.split(", ").map(|n| (n.to_string(), ids.iter().find(|(k, _)| k == n).map(|(_, id)| id.clone()).unwrap_or_default())).collect();
    learn(&key, who);
    Track {
        key,
        title: r.title.clone(),
        artist: r.artist.clone(),
        dur: v.dur,
        yt: Some(v.id.clone()),
        cover: v.cover.clone(),
        upload: r.kind.map(|kind| Box::new(Upload { kind, by: v.channel.clone(), said: v.title.clone(), prod: r.prod.clone() })),
        ..Default::default()
    }
}

/// The songs of this artist that never came out, among what YouTube Music lists of other people's uploads (three
/// searches; blocking). Kept with its page. Err: it could not be asked.
pub fn find_loose(p: &ArtistPage) -> Result<ArtistPage, String> {
    let out: Vec<String> =
        p.top.iter().chain(&p.videos).map(|t| yt::bare_title(&t.title)).chain(p.singles.iter().chain(&p.albums).map(|r| r.title.clone())).collect();
    let known: Vec<String> = p.similar.iter().map(|s| s.name.clone()).collect();
    let ask = |w: &str| yt::search_uploads(&format!("{} {w}", p.name));
    let pick = |found: &[Seen]| uploads::pick(found, &p.name, &known, &out);
    let mut found = ask("unreleased")?;
    found.extend(ask("leak")?);
    // (nothing: the French word)
    found.extend(ask(if pick(&found).is_empty() { "inédit" } else { "snippet" })?);
    let ids: Vec<(String, String)> = std::iter::once((p.name.clone(), p.id.clone())).chain(p.similar.iter().map(|s| (s.name.clone(), s.id.clone()))).collect();
    let loose: Vec<Track> = pick(&found).iter().take(40).map(|(v, r)| upload_track(v, r, &ids)).collect();
    // (the page may have been fetched again meanwhile)
    let mut p = cached(&p.id).map_or_else(|| p.clone(), |(p, _)| p);
    (p.loose, p.loose_at) = (loose, now());
    keep(&p);
    save();
    Ok(p)
}

/// One of the artists of these songs is named in the words typed.
pub fn named_in(typed: &str, songs: &[Track]) -> bool {
    songs.iter().any(|t| names(&t.artist, &t.key).iter().any(|n| uploads::holds(n, typed, "")))
}

/// The same among the videos found by a search: by the artists of the `songs` it found, holding the words typed.
pub fn loose_in(typed: &str, found: &[Seen], songs: &[Track]) -> Vec<Track> {
    let mut ids: Vec<(String, String)> = Vec::new();
    for t in songs {
        for n in names(&t.artist, &t.key) {
            if ids.len() < 12 && !ids.iter().any(|(k, _)| *k == n) {
                let id = id_of(&t.key, &n).unwrap_or_default();
                ids.push((n, id));
            }
        }
    }
    let known: Vec<String> = ids.iter().map(|(n, _)| n.clone()).collect();
    let out: Vec<String> = songs.iter().map(|t| yt::bare_title(&t.title)).collect();
    uploads::among(found, typed, &known, &out).iter().map(|(v, r)| upload_track(v, r, &ids)).collect()
}

fn album_file(id: &str) -> PathBuf {
    dir().join(format!("album-{}.json", crate::library::safe_name(id)))
}

/// An album's page as it was fetched (an album does not change: kept a month).
pub fn cached_album(id: &str) -> Option<AlbumPage> {
    let mut m = memo();
    if let Some(a) = m.albums.get(id) {
        return Some(a.clone());
    }
    let a: AlbumPage = std::fs::read(album_file(id)).ok().and_then(|b| serde_json::from_slice(&b).ok())?;
    if now().saturating_sub(a.at) > 30 * 24 * 3600 {
        return None;
    }
    m.albums.insert(id.to_string(), a.clone());
    Some(a)
}

pub fn fetch_album(id: &str) -> Result<AlbumPage, String> {
    let v = yt::innertube("browse", json!({ "browseId": id }))?;
    let a = parse_album(id, &v);
    if a.tracks.is_empty() && a.title.is_empty() {
        return Err("empty".into());
    }
    if let Ok(b) = serde_json::to_vec(&a) {
        let _ = crate::library::write_atomic(&album_file(id), &b);
    }
    memo().albums.insert(id.to_string(), a.clone());
    save();
    Ok(a)
}

/// Which artist page a NAME is (a song from a file, an import). `titles`: the person's songs by that name, to tell
/// two artists of the same name apart. When unsure: the choices, never a guess.
pub fn find(name: &str, titles: &[String]) -> Result<Found, String> {
    if let Some(id) = chosen(name) {
        return Ok(Found::One(id));
    }
    let v = yt::innertube("search", json!({ "query": name, "params": ARTISTS }))?;
    let all = parse_search(&v);
    let want = norm(name);
    let same: Vec<Someone> = all.iter().filter(|s| norm(&s.name) == want).cloned().collect();
    let found = match same.len() {
        0 => {
            // nobody of that very name: the closest few to choose from
            let near: Vec<Someone> =
                all.into_iter().filter(|s| !want.is_empty() && (norm(&s.name).contains(&want) || want.contains(&norm(&s.name)))).take(5).collect();
            if near.is_empty() { Found::None } else { Found::Choices(near) }
        }
        1 => Found::One(same[0].id.clone()),
        _ => {
            // several of the same name: the one whose songs are the person's
            let mine: HashSet<String> = titles.iter().map(|t| norm(&yt::bare_title(t))).filter(|t| !t.is_empty()).collect();
            let mut scored = Vec::new();
            for s in same.iter().take(4) {
                let page = match cached(&s.id) {
                    Some((p, true)) => p,
                    _ => fetch(&s.id, |_| {}).unwrap_or_default(),
                };
                let theirs: HashSet<String> = page
                    .top
                    .iter()
                    .map(|t| norm(&yt::bare_title(&t.title)))
                    .chain(page.albums.iter().chain(&page.singles).map(|r| norm(&r.title)))
                    .chain(page.videos.iter().map(|t| norm(&yt::bare_title(&t.title))))
                    .collect();
                scored.push((mine.iter().filter(|t| theirs.contains(*t)).count(), s.id.clone()));
            }
            let best = scored.iter().map(|s| s.0).max().unwrap_or(0);
            let tops: Vec<&(usize, String)> = scored.iter().filter(|s| s.0 == best).collect();
            if best > 0 && tops.len() == 1 { Found::One(tops[0].1.clone()) } else { Found::Choices(same) }
        }
    };
    if let Found::One(id) = &found {
        choose(name, id);
        save();
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The memo's lock is not held while the file is written (the window waits on it for every artist line it
    /// draws) (audit #11).
    #[test]
    fn the_memo_is_written_without_its_lock() {
        let d = std::env::temp_dir().join(format!("plume-music-test-memo-{}", std::process::id()));
        learn("yt:memo1", vec![("Paper Comet".into(), "UCmemo1".into())]);
        save_in(&d);
        let written = std::fs::read(d.join("memo.json")).is_ok();
        let _ = std::fs::remove_dir_all(&d);
        assert!(written);
        assert!(!LOCKED_WHILE_WRITING.load(std::sync::atomic::Ordering::SeqCst), "the lock was held during the write");
    }

    #[test]
    fn splitting() {
        learn("yt:tyler", vec![("Tyler, The Creator".into(), "UCa".into()), ("Kali Uchis".into(), "UCb".into())]);
        let line = "Tyler, The Creator, Kali Uchis";
        let n: Vec<&str> = split(line, "yt:tyler").into_iter().map(|(a, b)| &line[a..b]).collect();
        assert_eq!(n, ["Tyler, The Creator", "Kali Uchis"]);
        // a file: cut at the usual separators, a known name kept whole
        let line = "Alpha Beta & Gamma feat. Tyler, The Creator";
        let n: Vec<&str> = split(line, "f:x").into_iter().map(|(a, b)| &line[a..b]).collect();
        assert_eq!(n, ["Alpha Beta", "Gamma", "Tyler, The Creator"]);
        let line = "Solo";
        assert_eq!(names(line, "f:y"), ["Solo"]);
        assert!(split("", "f:z").is_empty());
        let line = "Émile, Zoë";
        assert_eq!(names(line, "f:w"), ["Émile", "Zoë"]);
    }

    fn two_row(id: &str, title: &str, sub: &str, kind: &str) -> Value {
        json!({ "musicTwoRowItemRenderer": { "title": { "runs": [{ "text": title }] }, "subtitle": { "runs": [{ "text": sub }] },
            "navigationEndpoint": { "browseEndpoint": { "browseId": id, "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": kind } } } },
            "thumbnailRenderer": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [{ "url": "https://lh3.googleusercontent.com/x=w226-h226-l90-rj" }] } } } } })
    }

    fn carousel(title: &str, items: Vec<Value>, more: Option<Value>) -> Value {
        let mut head = json!({ "title": { "runs": [{ "text": title }] } });
        if let Some(m) = more {
            head["moreContentButton"] = json!({ "buttonRenderer": { "navigationEndpoint": { "browseEndpoint": m } } });
        }
        json!({ "musicCarouselShelfRenderer": { "header": { "musicCarouselShelfBasicHeaderRenderer": head }, "contents": items } })
    }

    #[test]
    fn an_artist_page() {
        // the shape YouTube Music answered on 2026-12-06 (invented names)
        let artist = json!({ "text": "Invented Band", "navigationEndpoint": { "browseEndpoint": { "browseId": "UCinvented", "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ARTIST" } } } } });
        let song = json!({ "musicResponsiveListItemRenderer": { "playlistItemData": { "videoId": "vid00000001" },
            "flexColumns": [{ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "First Song" }] } } },
                            { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [artist] } } }] } });
        let v = json!({
            "header": { "musicImmersiveHeaderRenderer": { "title": { "runs": [{ "text": "Invented Band" }] },
                "menu": { "menuRenderer": { "items": [{ "title": { "runs": [{ "text": "Subscribe to this artist" }] } }] } },
                "thumbnail": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [{ "url": "https://yt3.googleusercontent.com/p=w540-h225-p-l90-rj" }] } } } } },
            "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [{ "tabRenderer": { "content": { "sectionListRenderer": { "contents": [
                { "musicShelfRenderer": { "contents": [song], "bottomEndpoint": { "browseEndpoint": { "browseId": "VLtop" } } } },
                carousel("Albums", vec![two_row("MPREb_a1", "One", "2024", "MUSIC_PAGE_TYPE_ALBUM")], Some(json!({ "browseId": "MPADUCinvented", "params": "p1" }))),
                carousel("Singles & EPs", vec![two_row("MPREb_s1", "Two", "Single • 2023", "MUSIC_PAGE_TYPE_ALBUM")], None),
                carousel("Featured on", vec![two_row("VLRD1", "A mix", "Playlist", "MUSIC_PAGE_TYPE_PLAYLIST")], None),
                carousel("Fans might also like", vec![two_row("UCother", "Other Band", "1M", "MUSIC_PAGE_TYPE_ARTIST")], None),
            ] } } } }] } }
        });
        let p = parse_artist("UCinvented", &v);
        assert_eq!(p.name, "Invented Band");
        assert_eq!(p.picture.as_deref(), Some("https://yt3.googleusercontent.com/p=w544-h544-p-l90-rj"));
        assert_eq!(p.top.len(), 1);
        assert_eq!((p.top[0].key.as_str(), p.top[0].artist.as_str()), ("yt:vid00000001", "Invented Band"));
        assert_eq!(id_of("yt:vid00000001", "invented band").as_deref(), Some("UCinvented"));
        assert_eq!(p.top_more.as_deref(), Some("VLtop"));
        assert_eq!(p.albums.len(), 1);
        assert_eq!(p.albums_more, Some(("MPADUCinvented".into(), "p1".into())));
        assert_eq!(p.singles[0].sub, "Single • 2023");
        assert!(p.appears.is_empty(), "a carousel of playlists is not 'appears on'");
        assert_eq!(p.similar[0].id, "UCother");
        // a grid and its continuation
        let g = json!({ "contents": { "x": [{ "gridRenderer": { "items": [two_row("MPREb_a2", "Three", "Album • 2020", "MUSIC_PAGE_TYPE_ALBUM")],
            "continuations": [{ "nextContinuationData": { "continuation": "tok" } }] } }] } });
        let (items, next) = grid(&g);
        assert_eq!((items.len(), next.as_deref()), (1, Some("tok")));
        let c = json!({ "continuationContents": { "gridContinuation": { "items": [two_row("MPREb_a3", "Four", "", "MUSIC_PAGE_TYPE_ALBUM")] } } });
        assert_eq!(
            grid(&c),
            (
                vec![Release {
                    id: "MPREb_a3".into(),
                    title: "Four".into(),
                    sub: String::new(),
                    cover: Some("https://lh3.googleusercontent.com/x=w544-h544-p-l90-rj".into()),
                    explicit: false
                }],
                None
            )
        );
    }

    /// The headers YouTube Music answered on 2026-12-29, shortened: the menu of an artist's page holds a dialog whose
    /// title is read before the artist's (the names of the fields are in alphabetical order), in English as in French.
    #[test]
    fn the_name_of_the_page_is_the_artists() {
        let ask = |text: &str| {
            json!({ "menuRenderer": { "items": [{ "toggleMenuServiceItemRenderer": { "defaultServiceEndpoint": { "modalEndpoint": { "modal": {
            "modalWithTitleAndButtonRenderer": { "title": { "runs": [{ "text": text }] }, "content": { "runs": [{ "text": "Sign in" }] } } } } } } }] } })
        };
        let shot = |url: &str| json!({ "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [{ "url": url }] } } });
        for text in ["Subscribe to this artist", "S'abonner à cet artiste"] {
            let v = json!({ "header": { "musicImmersiveHeaderRenderer": { "title": { "runs": [{ "text": "Stromae" }] }, "menu": ask(text),
                "subscriptionButton": { "subscribeButtonRenderer": { "title": { "runs": [{ "text": text }] }, "buttonText": { "runs": [{ "text": "Subscribe" }] } } },
                "thumbnail": shot("https://yt3.googleusercontent.com/s=w540-h225-p-l90-rj") } } });
            let p = parse_artist("UCs", &v);
            assert_eq!((p.name.as_str(), p.picture.as_deref()), ("Stromae", Some("https://yt3.googleusercontent.com/s=w544-h544-p-l90-rj")), "{text}");
            // the channel of somebody (another header, its own picture before its banner)
            let v = json!({ "header": { "musicVisualHeaderRenderer": { "title": { "runs": [{ "text": "Somebody" }] }, "menu": ask(text),
                "thumbnail": shot("https://yt3.googleusercontent.com/banner=w540-h225-p-l90-rj"),
                "foregroundThumbnail": shot("https://yt3.googleusercontent.com/face=w226-h226-p-l90-rj") } } });
            let p = parse_artist("UCx", &v);
            assert_eq!((p.name.as_str(), p.picture.as_deref()), ("Somebody", Some("https://yt3.googleusercontent.com/face=w544-h544-p-l90-rj")), "{text}");
            // no name of its own: none, never the menu's
            let v = json!({ "header": { "musicHeaderRenderer": { "menu": ask(text) } } });
            assert_eq!(parse_artist("UCx", &v).name, "", "{text}");
        }
        assert_eq!(parse_artist("UCx", &json!({})).name, "");
    }

    /// A page kept by an older version may bear the menu's name: shown without it, and fetched again.
    #[test]
    fn a_page_kept_by_an_older_version() {
        let old: ArtistPage = serde_json::from_value(json!({ "id": "UColdform", "name": "Subscribe to this artist", "complete": true, "at": now() })).unwrap();
        assert_eq!((old.form, old.loose_at), (0, 0));
        let _ = std::fs::create_dir_all(dir());
        std::fs::write(page_file("UColdform"), serde_json::to_vec(&old).unwrap()).unwrap();
        let (p, fresh) = cached("UColdform").unwrap();
        let _ = std::fs::remove_file(page_file("UColdform"));
        assert_eq!((p.name.as_str(), fresh), ("", false));
        assert!(!p.loose_old(), "nothing is looked for without its name");
    }

    #[test]
    fn clips_and_live_performances() {
        let film = |id: &str, title: &str, kind: &str| {
            json!({ "musicTwoRowItemRenderer": { "title": { "runs": [{ "text": title }] }, "subtitle": { "runs": [{ "text": "Invented Band" }] },
                "navigationEndpoint": { "watchEndpoint": { "videoId": id, "watchEndpointMusicSupportedConfigs": { "watchEndpointMusicConfig": { "musicVideoType": kind } } } } } })
        };
        let (omv, ugc) = ("MUSIC_VIDEO_TYPE_OMV", "MUSIC_VIDEO_TYPE_UGC");
        let v = json!({ "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [{ "tabRenderer": { "content": { "sectionListRenderer": { "contents": [
            carousel("Videos", vec![film("vidclip0001", "First Song", omv), film("vidfan00001", "First Song", ugc), film("vidlive0001", "First Song (Live)", omv)], None),
            carousel("Live performances", vec![film("vidlive0001", "First Song (Live)", omv)], None),
        ] } } } }] } } });
        let p = parse_artist("UCinvented", &v);
        let keys = |l: &[Track]| l.iter().map(|t| t.key.clone()).collect::<Vec<_>>();
        assert_eq!((keys(&p.videos), keys(&p.lives)), (vec!["yt:vidclip0001".to_string(), "yt:vidfan00001".into()], vec!["yt:vidlive0001".to_string()]));
        assert!(p.official.contains("yt:vidclip0001") && !p.official.contains("yt:vidfan00001"));
    }

    #[test]
    fn an_upload_as_a_song() {
        let v = Seen {
            id: "upl00000001".into(),
            title: "Invented Band - Kettle (Unreleased) [Prod. X]".into(),
            channel: "a fan".into(),
            dur: 180.0,
            views: 1e5,
            ..Default::default()
        };
        let song = Track { key: "yt:sng00000001".into(), title: "First Song".into(), artist: "Invented Band".into(), ..Default::default() };
        learn(&song.key, vec![("Invented Band".into(), "UCinvented".into())]);
        assert!(named_in("invented band leak", std::slice::from_ref(&song)) && !named_in("somebody else leak", std::slice::from_ref(&song)));
        let got = loose_in("invented band kettle", &[v], &[song]);
        let t = &got[0];
        assert_eq!((t.key.as_str(), t.title.as_str(), t.artist.as_str(), t.added), ("yt:upl00000001", "Kettle", "Invented Band", 0));
        let u = t.upload.as_ref().unwrap();
        assert_eq!((u.kind, u.by.as_str(), u.prod.as_str()), (uploads::Kind::Unreleased, "a fan", "X"));
        assert_eq!(id_of("yt:upl00000001", "Invented Band").as_deref(), Some("UCinvented"), "its artist's name opens the artist's page");
    }

    #[test]
    fn an_album_page() {
        let artist = json!({ "text": "Invented Band", "navigationEndpoint": { "browseEndpoint": { "browseId": "UCinvented", "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ARTIST" } } } } });
        let row = |id: &str, t: &str| {
            json!({ "musicResponsiveListItemRenderer": { "playlistItemData": { "videoId": id },
            "flexColumns": [{ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": t }] } } }, { "musicResponsiveListItemFlexColumnRenderer": { "text": {} } }],
            "fixedColumns": [{ "musicResponsiveListItemFixedColumnRenderer": { "text": { "runs": [{ "text": "3:05" }] } } }] } })
        };
        let v = json!({ "contents": { "twoColumnBrowseResultsRenderer": {
            "tabs": [{ "tabRenderer": { "content": { "sectionListRenderer": { "contents": [{ "musicResponsiveHeaderRenderer": {
                "title": { "runs": [{ "text": "The Record" }] }, "subtitle": { "runs": [{ "text": "Album • 2021" }] }, "straplineTextOne": { "runs": [artist] } } }] } } } }],
            "secondaryContents": { "sectionListRenderer": { "contents": [{ "musicShelfRenderer": { "contents": [row("alb00000001", "Track A"), row("alb00000002", "Track B")] } }] } } } } });
        let a = parse_album("MPREb_x", &v);
        assert_eq!((a.title.as_str(), a.sub.as_str()), ("The Record", "Album • 2021"));
        assert_eq!(a.artists, vec![("Invented Band".to_string(), "UCinvented".to_string())]);
        assert_eq!(a.tracks.len(), 2);
        assert_eq!(
            (a.tracks[1].title.as_str(), a.tracks[1].artist.as_str(), a.tracks[1].album.as_str(), a.tracks[1].dur),
            ("Track B", "Invented Band", "The Record", 185.0)
        );
    }

    /// Letters whose lower case has another length in bytes (İ → i̇, Ⱥ → ⱥ, Kelvin K → k): every range must stay on
    /// the line itself (audit #1: the app died on such a line).
    #[test]
    fn split_letters_that_change_length() {
        let cut = |line: &str, key: &str| -> Vec<String> {
            let r = split(line, key);
            r.iter().map(|&(a, b)| line.get(a..b).expect("a range off the line's characters").to_string()).collect()
        };
        assert_eq!(cut("İLKİNİŞ, Ezhel", "f:a1"), ["İLKİNİŞ", "Ezhel"]);
        assert_eq!(cut("İİİé, x", "f:a2"), ["İİİé", "x"]);
        assert_eq!(cut("ȺȺȺ, x", "f:a3"), ["ȺȺȺ", "x"]);
        assert_eq!(cut("\u{212A}\u{212A}\u{212A}é & Zoë", "f:a4"), ["\u{212A}\u{212A}\u{212A}é", "Zoë"]);
        assert_eq!(cut("ȺȺȺ feat. İİ, Ωmega x Ⱥé", "f:a5"), ["ȺȺȺ", "İİ", "Ωmega", "Ⱥé"]);
        // a known name holding a separator, after letters that grow when lowered
        learn("yt:k1", vec![("Ⱥlpha, The Inventeds".into(), "UCk1".into())]);
        assert_eq!(cut("İİİ & Ⱥlpha, The Inventeds", "f:a6"), ["İİİ", "Ⱥlpha, The Inventeds"]);
        assert_eq!(cut("ȺȺȺ & ⱥLPHA, THE INVENTEDS", "f:a7"), ["ȺȺȺ", "ⱥLPHA, THE INVENTEDS"]);
        // the song's own byline (YouTube Music's names), found in a line whose lower case is longer
        learn("yt:k2", vec![("İLKİNİŞ".into(), "UCk2".into()), ("Ezhel".into(), "UCk3".into())]);
        assert_eq!(cut("İLKİNİŞ, Ezhel", "yt:k2"), ["İLKİNİŞ", "Ezhel"]);
        learn("yt:k3", vec![("ȺȺȺ Band".into(), "UCk4".into()), ("Kelvin \u{212A}".into(), "UCk5".into())]);
        assert_eq!(cut("ȺȺȺ Band, Kelvin \u{212A}", "yt:k3"), ["ȺȺȺ Band", "Kelvin \u{212A}"]);
        // never a panic, whatever the mix
        for line in ["İ", "İ,", ", İ", "İ, İ, İ", "ȺȺ x İİ x \u{212A}", "x , İİİİİİ ; Ⱥ / é", " İİİ  &  ȺȺȺ "] {
            let _ = cut(line, "f:any");
            let _ = names(line, "yt:k2");
        }
    }

    #[test]
    fn names_compare() {
        assert_eq!(norm("JuicemanSF"), norm("juicemansf"));
        assert_eq!(norm("A$AP Rocky"), "aaprocky");
    }
}
