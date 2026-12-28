//! What the person listens to, for the "For you" part of the Search page: the broad genre of the songs they keep
//! (from Apple's public search, which YouTube Music lacks), their top genres, and the rows and mixes made from them.
//! Genres are kept for good in genres.json, the last rows and mixes in foryou.json (never in the library file).
//! What is really listened to (the listening history, `Heard`) weighs on the songs and artists counted.

use crate::{library::Track, net, yt};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

/// The broad genres: id, then English and French as a title ("Rap & hip-hop mix") and inside a sentence
/// ("Because you listen to rap and hip-hop").
const GENRES: [(&str, &str, &str, &str, &str); 18] = [
    ("pop", "Pop", "pop", "Pop", "de la pop"),
    ("hiphop", "Rap & hip-hop", "rap and hip-hop", "Rap & hip-hop", "du rap et du hip-hop"),
    ("rock", "Rock", "rock", "Rock", "du rock"),
    ("electronic", "Electronic", "electronic music", "Électro", "de l'électro"),
    ("rnb", "R&B & soul", "R&B and soul", "R&B & soul", "du R&B et de la soul"),
    ("latin", "Latin", "Latin music", "Latino", "de la musique latine"),
    ("jazz", "Jazz", "jazz", "Jazz", "du jazz"),
    ("classical", "Classical", "classical music", "Classique", "de la musique classique"),
    ("country", "Country", "country", "Country", "de la country"),
    ("metal", "Metal", "metal", "Metal", "du metal"),
    ("reggae", "Reggae", "reggae", "Reggae", "du reggae"),
    ("folk", "Folk", "folk", "Folk", "du folk"),
    ("chanson", "French pop", "French pop", "Chanson française", "de la chanson française"),
    ("afro", "Afro", "Afro music", "Afro", "de l'afro"),
    ("kpop", "K-pop & J-pop", "K-pop and J-pop", "K-pop & J-pop", "de la K-pop et de la J-pop"),
    ("soundtrack", "Soundtracks", "soundtracks", "Musiques de film", "des musiques de film"),
    ("blues", "Blues", "blues", "Blues", "du blues"),
    ("world", "World", "world music", "Musiques du monde", "des musiques du monde"),
];

/// Stored for a song whose genre is known but fits none of the broad ones (spoken word, comedy…).
pub const OTHER: &str = "other";

/// A broad genre's name as a title, in the interface's language.
pub fn title(id: &str) -> String {
    let fr = crate::i18n::french();
    GENRES.iter().find(|g| g.0 == id).map(|g| crate::i18n_more::tr(g.1).unwrap_or(if fr { g.3 } else { g.1 }).to_string()).unwrap_or_default()
}

/// A broad genre's name inside a sentence, in the interface's language.
pub fn inline(id: &str) -> String {
    let fr = crate::i18n::french();
    GENRES.iter().find(|g| g.0 == id).map(|g| crate::i18n_more::tr(g.2).unwrap_or(if fr { g.4 } else { g.2 }).to_string()).unwrap_or_default()
}

/// Apple's genre name (English or French store) folded into a broad genre; `OTHER` when it fits none, "" when there
/// is no name. The order of the tests matters: "Hard Rock" is metal before rock, "K-Pop" is not pop.
pub fn fold(apple: &str) -> &'static str {
    let g = apple.trim().to_lowercase();
    if g.is_empty() {
        return "";
    }
    let has = |words: &[&str]| words.iter().any(|w| g.contains(w));
    if has(&["k-pop", "j-pop", "kpop", "jpop", "anime", "c-pop", "cantopop", "mandopop"]) {
        "kpop"
    } else if has(&["hip-hop", "hip hop", "rap", "trap", "drill", "grime"]) {
        "hiphop"
    } else if has(&["metal", "hard rock", "hardcore"]) {
        "metal"
    } else if has(&["latin", "latino", "salsa", "reggaeton", "reggaetón", "bachata", "cumbia", "urbano", "tropical", "tropiques", "flamenco", "tango"]) {
        "latin"
    } else if has(&["afro", "africa", "afrique", "amapiano", "zouk", "kompa", "coupé-décalé"]) {
        "afro"
    } else if has(&["reggae", "dancehall", "ska"]) || (g.contains("dub") && !g.contains("dubstep")) {
        "reggae"
    } else if has(&["r&b", "rnb", "soul", "funk", "neo-soul", "gospel"]) {
        "rnb"
    } else if has(&[
        "electro",
        "électro",
        "dance",
        "house",
        "techno",
        "trance",
        "edm",
        "drum",
        "dubstep",
        "disco",
        "club",
        "breakbeat",
        "ambient",
        "downtempo",
        "lo-fi",
    ]) {
        "electronic"
    } else if has(&["variété française", "variete francaise", "chanson", "french pop", "francophone", "pop française", "pop francaise"]) {
        "chanson"
    } else if has(&["classical", "classique", "opera", "opéra", "baroque", "orchestral", "piano"]) {
        "classical"
    } else if has(&["jazz", "swing", "bebop"]) {
        "jazz"
    } else if has(&["country", "americana", "bluegrass"]) {
        "country"
    } else if has(&["blues"]) {
        "blues"
    } else if has(&["folk", "singer/songwriter", "auteur", "songwriter", "acoustic", "acoustique"]) {
        "folk"
    } else if has(&["soundtrack", "bande originale", "bandes originales", "film", "musical", "comédies musicales", "video game", "jeux vidéo"]) {
        "soundtrack"
    } else if has(&["rock", "alternative", "alternatif", "punk", "grunge", "new wave"]) {
        "rock"
    } else if has(&["world", "monde", "worldwide", "brazil", "brésil", "mpb", "celtic", "indian", "bollywood", "arab", "arabe", "turk"]) {
        "world"
    } else if has(&["pop", "variété", "variete", "indie"]) {
        "pop"
    } else {
        OTHER
    }
}

/// A song by its words, whatever its source (a file and a YouTube song of the same recording are one).
pub fn ident(t: &Track) -> String {
    format!("{}\u{1}{}", artist_of(t), yt::bare_title(&t.title).to_lowercase())
}

/// The first artist, lowered (what the artist cap counts).
pub fn artist_of(t: &Track) -> String {
    t.artist.split([',', '&']).next().unwrap_or("").trim().to_lowercase()
}

/// Songs whose genre is worth asking: in a playlist, liked, or played several times.
pub fn wanted(t: &Track, in_playlist: bool) -> bool {
    !t.title.is_empty() && (in_playlist || t.liked || t.plays >= 3)
}

/// How much a song tells about the person: likes and plays count more than being in a playlist.
pub fn weight(t: &Track, in_playlist: bool) -> f32 {
    1.0 + if t.liked { 2.0 } else { 0.0 } + (t.plays.min(20) as f32) * 0.25 + if in_playlist { 0.5 } else { 0.0 }
}

/// What the listening history says lately (the last `RECENT_DAYS`): how much each song was really listened to (by
/// `ident`; a listen counts less as it gets older), and the artists of songs skipped quickly several times. Empty
/// (no history, or the history switched off): "For you" works as it always did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    pub songs: HashMap<String, f32>,
    /// By `artist_of`: how many of their songs were skipped quickly again and again.
    pub skipped: HashMap<String, u32>,
}

pub const RECENT_DAYS: u64 = 90;
/// A listen counts half as much after this many days.
const HALF_LIFE_DAYS: f32 = 30.0;
/// Skipped this many times (and more often skipped than listened to): it tells something against its artist.
const SKIPS: u32 = 3;

impl Heard {
    /// From (when, seconds heard, title, artist) of the songs heard, oldest or newest first.
    pub fn from_plays<'a>(plays: impl Iterator<Item = (u64, u32, &'a str, &'a str)>, now: u64) -> Heard {
        let mut h = Heard::default();
        let mut skips: HashMap<String, (u32, u32, String)> = HashMap::new();
        for (at, heard, title, artist) in plays {
            if at + RECENT_DAYS * 86_400 < now || title.is_empty() {
                continue;
            }
            let t = Track { title: title.to_string(), artist: artist.to_string(), ..Default::default() };
            let id = ident(&t);
            let e = skips.entry(id.clone()).or_insert_with(|| (0, 0, artist_of(&t)));
            if heard >= crate::recap::LISTENED {
                let age = now.saturating_sub(at) as f32 / 86_400.0;
                *h.songs.entry(id).or_default() += 0.5f32.powf(age / HALF_LIFE_DAYS);
                e.1 += 1;
            } else {
                e.0 += 1;
            }
        }
        for (skipped, listened, artist) in skips.into_values() {
            if skipped >= SKIPS && skipped > listened && !artist.is_empty() {
                *h.skipped.entry(artist).or_default() += 1;
            }
        }
        h
    }
}

/// Worth asking its genre: as `wanted`, or listened to lately (two recent listens or so).
pub fn wanted_heard(t: &Track, in_playlist: bool, h: &Heard) -> bool {
    wanted(t, in_playlist) || (!t.title.is_empty() && h.songs.get(&ident(t)).is_some_and(|s| *s >= 1.5))
}

/// As `weight`, with what was really listened to lately on top; an artist whose songs are skipped again and again
/// counts a little less (never below half).
pub fn weight_heard(t: &Track, in_playlist: bool, h: &Heard) -> f32 {
    let w = weight(t, in_playlist) + h.songs.get(&ident(t)).copied().unwrap_or(0.0).min(12.0) * 0.5;
    match h.skipped.get(&artist_of(t)) {
        Some(n) => w * (1.0 - 0.15 * *n as f32).max(0.5),
        None => w,
    }
}

/// The person's top genres from (genre, weight) of their songs: at most `max`, each with two songs or more and at
/// least a tenth of the whole (one stray song does not make a taste). Ties go by name, so the order is stable.
pub fn top_genres(items: &[(String, f32)], max: usize) -> Vec<String> {
    let mut sum: HashMap<&str, (f32, usize)> = HashMap::new();
    let mut total = 0.0;
    for (g, w) in items {
        if g.is_empty() || g == OTHER {
            continue;
        }
        let e = sum.entry(g.as_str()).or_default();
        e.0 += w;
        e.1 += 1;
        total += w;
    }
    let mut v: Vec<(&str, f32, usize)> = sum.into_iter().map(|(g, (w, n))| (g, w, n)).collect();
    v.retain(|(_, w, n)| *n >= 2 && *w >= total * 0.1);
    v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
    v.into_iter().take(max).map(|(g, ..)| g.to_string()).collect()
}

// ───────────────────────── Apple's search ─────────────────────────

fn apple() -> String {
    #[cfg(any(test, feature = "test-hook"))]
    if let Ok(b) = std::env::var("PLUME_MUSIC_ITUNES") {
        return b;
    }
    "https://itunes.apple.com".into()
}

pub enum Lookup {
    Found(&'static str),
    /// Apple has no song close enough (remembered: never asked again).
    Unknown,
    /// The network: asked again later.
    Failed,
}

/// The broad genre of a song from Apple's public search: the store of the interface's language first, the other
/// one when the song is not in it (many French artists are missing from the American store and the other way).
/// Only a strict match counts, as for covers.
pub fn lookup(t: &Track) -> Lookup {
    lookup_with(t, &net::get_json)
}

fn lookup_with(t: &Track, get: &dyn Fn(&str) -> Result<serde_json::Value, String>) -> Lookup {
    let term = net::enc(&format!("{} {}", t.artist.split(',').next().unwrap_or(""), yt::bare_title(&t.title)));
    let stores = if crate::i18n::french() { ["FR", "US"] } else { ["US", "FR"] };
    for c in stores {
        let v = match get(&format!("{}/search?term={term}&entity=song&limit=5&country={c}", apple())) {
            Ok(v) => v,
            Err(e) if net::no_such_page(&e) => continue,
            // (only an answer is remembered)
            Err(_) => return Lookup::Failed,
        };
        let found = v["results"].as_array().into_iter().flatten().find(|r| {
            let got = Track {
                title: r["trackName"].as_str().unwrap_or("").into(),
                artist: r["artistName"].as_str().unwrap_or("").into(),
                dur: r["trackTimeMillis"].as_f64().unwrap_or(0.0) / 1000.0,
                ..Default::default()
            };
            yt::score(t, &got) >= 0.6
        });
        if let Some(r) = found {
            let g = fold(r["primaryGenreName"].as_str().unwrap_or(""));
            return if g.is_empty() { Lookup::Unknown } else { Lookup::Found(g) };
        }
    }
    // Apple's search often misses the song itself (many French rap songs) while it knows the artist: the artist's
    // own genre then, asked once per artist
    let artist = plain(t.artist.split(',').next().unwrap_or(""));
    if artist.is_empty() {
        return Lookup::Unknown;
    }
    static ARTISTS: std::sync::Mutex<Option<HashMap<String, &'static str>>> = std::sync::Mutex::new(None);
    if let Some(g) = ARTISTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).get(&artist) {
        return if g.is_empty() { Lookup::Unknown } else { Lookup::Found(g) };
    }
    let mut genre = "";
    for c in stores {
        let term = net::enc(t.artist.split(',').next().unwrap_or("").trim());
        let v = match get(&format!("{}/search?term={term}&entity=musicArtist&limit=5&country={c}", apple())) {
            Ok(v) => v,
            Err(e) if net::no_such_page(&e) => continue,
            Err(_) => return Lookup::Failed,
        };
        let found = v["results"].as_array().into_iter().flatten().find(|r| plain(r["artistName"].as_str().unwrap_or("")) == artist);
        if let Some(r) = found {
            genre = fold(r["primaryGenreName"].as_str().unwrap_or(""));
            break;
        }
    }
    ARTISTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(artist, genre);
    if genre.is_empty() { Lookup::Unknown } else { Lookup::Found(genre) }
}

/// A name without its case, accents left as they are, spaces and signs gone: "Lil' Origami" and "lil origami" are one.
fn plain(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

// ───────────────────────── what is kept ─────────────────────────

/// Genres learned, by `ident`: a broad genre, `OTHER`, or "" (Apple did not know the song).
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Genres {
    pub songs: HashMap<String, String>,
}

impl Genres {
    fn file() -> PathBuf {
        crate::library::data_dir().join("genres.json")
    }
    pub fn load() -> Genres {
        std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        save_json(&Self::file(), self);
    }
}

fn save_json(path: &std::path::Path, v: &impl Serialize) {
    let _ = std::fs::create_dir_all(crate::library::data_dir());
    let tmp = path.with_extension("tmp");
    if let Ok(b) = serde_json::to_vec(v)
        && std::fs::write(&tmp, b).is_ok()
    {
        let _ = std::fs::rename(&tmp, path);
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Row {
    pub genre: String,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Mix {
    /// "g:<genre>" or "discover".
    pub id: String,
    /// "" for the discoveries.
    pub genre: String,
    pub tracks: Vec<Track>,
    /// How many of them the person already had.
    pub loved: usize,
}

/// The last rows and mixes made, and for which day and genres.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Plan {
    pub day: u64,
    pub seed: u64,
    pub top: Vec<String>,
    pub rows: Vec<Row>,
    pub mixes: Vec<Mix>,
    /// When it was made (seconds).
    pub made: u64,
    /// Mixes saved as playlists: mix id, playlist id.
    pub saved: std::collections::BTreeMap<String, String>,
}

impl Plan {
    fn file() -> PathBuf {
        crate::library::data_dir().join("foryou.json")
    }
    pub fn load() -> Plan {
        std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        save_json(&Self::file(), self);
    }
    pub fn empty(&self) -> bool {
        self.rows.is_empty() && self.mixes.is_empty()
    }
}

/// Today, as days since 1970 (local midnight is not worth the trouble: a new day at 00:00 UTC is fine).
pub fn today() -> u64 {
    crate::library::now() / 86_400
}

// ───────────────────────── making the rows and mixes ─────────────────────────

/// What one top genre gives to work with.
#[derive(Clone, Debug, Default)]
pub struct Source {
    pub genre: String,
    /// The person's own songs of that genre, the most loved first.
    pub loved: Vec<Track>,
    /// Songs found through YouTube Music for it (the radios of a few of the loved ones), in the order found.
    pub found: Vec<Track>,
}

/// Small random numbers from a seed (splitmix64): the same seed always gives the same mixes.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
    }
}

fn rng_for(seed: u64, salt: &str) -> Rng {
    Rng(seed ^ yt::fnv(salt))
}

/// Songs picked in order with at most `cap` per artist (counting those already in `artists`).
fn pick(from: &[Track], n: usize, cap: usize, artists: &mut HashMap<String, usize>, taken: &mut HashSet<String>) -> Vec<Track> {
    let mut out = Vec::new();
    for t in from {
        if out.len() >= n {
            break;
        }
        let a = artist_of(t);
        if taken.contains(&ident(t)) || artists.get(&a).copied().unwrap_or(0) >= cap {
            continue;
        }
        *artists.entry(a).or_default() += 1;
        taken.insert(ident(t));
        out.push(t.clone());
    }
    out
}

pub const ROW: usize = 10;
pub const MIX: usize = 25;
/// Songs the person already loves in a genre mix (the rest is new).
pub const MIX_LOVED: usize = 10;

/// The rows ("Because you listen to…") and mixes ("<Genre> mix", "Discoveries") from the top genres. New songs are
/// never ones the person has (`owned`: keys and `ident`s), never twice, and an artist comes back at most twice in a
/// row and three times in a mix. The same sources and seed always give the same result.
pub fn build(sources: &[Source], owned: &HashSet<String>, seed: u64) -> (Vec<Row>, Vec<Mix>) {
    // each genre's new songs, cleaned and shuffled
    let mut seen = HashSet::new();
    let fresh: Vec<Vec<Track>> = sources
        .iter()
        .map(|s| {
            let mut v: Vec<Track> = s
                .found
                .iter()
                .filter(|t| !t.title.is_empty() && !owned.contains(&t.key) && !owned.contains(&ident(t)) && seen.insert(ident(t)) && seen.insert(t.key.clone()))
                .cloned()
                .collect();
            rng_for(seed, &s.genre).shuffle(&mut v);
            v
        })
        .collect();
    let mut rows = Vec::new();
    for (s, v) in sources.iter().zip(&fresh) {
        let got = pick(v, ROW, 2, &mut HashMap::new(), &mut HashSet::new());
        if got.len() >= 4 {
            rows.push(Row { genre: s.genre.clone(), tracks: got });
        }
    }
    // the genre mixes: loved songs and new ones (those not in the row first), mixed together
    let mut mixes = Vec::new();
    let mut used = HashSet::new();
    for (s, v) in sources.iter().zip(&fresh).take(3) {
        let mut rng = rng_for(seed, &format!("mix:{}", s.genre));
        let mut loved: Vec<Track> = s.loved.iter().take(MIX_LOVED * 2).cloned().collect();
        rng.shuffle(&mut loved);
        let mut artists = HashMap::new();
        let mut taken = HashSet::new();
        let loved = pick(&loved, MIX_LOVED, 3, &mut artists, &mut taken);
        let in_row: HashSet<String> = rows.iter().filter(|r| r.genre == s.genre).flat_map(|r| r.tracks.iter().map(ident)).collect();
        let order: Vec<Track> = v.iter().filter(|t| !in_row.contains(&ident(t))).chain(v.iter().filter(|t| in_row.contains(&ident(t)))).cloned().collect();
        let new = pick(&order, MIX - loved.len(), 3, &mut artists, &mut taken);
        if new.len() < 5 || loved.len() + new.len() < 10 {
            continue;
        }
        used.extend(new.iter().map(ident));
        let n_loved = loved.len();
        let mut all: Vec<Track> = loved.into_iter().chain(new).collect();
        rng.shuffle(&mut all);
        mixes.push(Mix { id: format!("g:{}", s.genre), genre: s.genre.clone(), tracks: all, loved: n_loved });
    }
    // the discoveries: new songs of every top genre in turn, those not in a mix first
    let mut lists: Vec<Vec<Track>> =
        fresh.iter().map(|v| v.iter().filter(|t| !used.contains(&ident(t))).chain(v.iter().filter(|t| used.contains(&ident(t)))).cloned().collect()).collect();
    let mut turn = Vec::new();
    while lists.iter().any(|l| !l.is_empty()) {
        for l in lists.iter_mut() {
            if !l.is_empty() {
                turn.push(l.remove(0));
            }
        }
    }
    let disc = pick(&turn, MIX, 2, &mut HashMap::new(), &mut HashSet::new());
    if disc.len() >= 10 {
        mixes.push(Mix { id: "discover".into(), genre: String::new(), tracks: disc, loved: 0 });
    }
    (rows, mixes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Apple refusing at any of its questions is not "Apple does not know this song", which is kept for good.
    #[test]
    fn a_refusal_is_not_an_answer() {
        use std::cell::Cell;
        let song = |artist: &str| Track { title: "Slow Harbour".into(), artist: artist.into(), ..Default::default() };
        let ask = |artist: &str, bad: usize, e: &str| {
            let n = Cell::new(0);
            lookup_with(&song(artist), &|_| {
                n.set(n.get() + 1);
                if n.get() == bad { Err(e.into()) } else { Ok(serde_json::json!({ "results": [] })) }
            })
        };
        // (the song in two stores, then the artist in two)
        for bad in 1..=4 {
            for e in ["HTTP 403", "HTTP 503", "no network"] {
                assert!(matches!(ask("Refused Holt", bad, e), Lookup::Failed), "{bad} {e}");
            }
        }
        assert!(matches!(ask("Missing Holt", 1, "HTTP 404"), Lookup::Unknown));
        assert!(matches!(ask("Refused Holt", 0, ""), Lookup::Unknown));
    }

    fn t(key: &str, title: &str, artist: &str) -> Track {
        Track { key: key.into(), title: title.into(), artist: artist.into(), yt: Some(key.into()), ..Default::default() }
    }

    #[test]
    fn folding() {
        assert_eq!(fold("Hip-Hop/Rap"), "hiphop");
        assert_eq!(fold("Hip-hop/Rap"), "hiphop");
        assert_eq!(fold("Rap français"), "hiphop");
        assert_eq!(fold("Dance"), "electronic");
        assert_eq!(fold("Electronica"), "electronic");
        assert_eq!(fold("Électronique"), "electronic");
        assert_eq!(fold("Variété française"), "chanson");
        assert_eq!(fold("French Pop"), "chanson");
        assert_eq!(fold("Musique latine"), "latin");
        assert_eq!(fold("Salsa et tropiques"), "latin");
        assert_eq!(fold("Urbano latino"), "latin");
        assert_eq!(fold("Hard Rock"), "metal");
        assert_eq!(fold("Alternative"), "rock");
        assert_eq!(fold("Rock"), "rock");
        assert_eq!(fold("K-Pop"), "kpop");
        assert_eq!(fold("Pop"), "pop");
        assert_eq!(fold("Pop latino"), "latin");
        assert_eq!(fold("R&B/Soul"), "rnb");
        assert_eq!(fold("Classique"), "classical");
        assert_eq!(fold("Singer/Songwriter"), "folk");
        assert_eq!(fold("Bandes originales"), "soundtrack");
        assert_eq!(fold("Afrobeats"), "afro");
        assert_eq!(fold("Reggae"), "reggae");
        assert_eq!(fold("Jazz"), "jazz");
        assert_eq!(fold("Country"), "country");
        assert_eq!(fold("Dubstep"), "electronic");
        assert_eq!(fold("Indie Pop"), "pop");
        assert_eq!(fold("Variété internationale"), "pop");
        assert_eq!(fold("Punk"), "rock");
        assert_eq!(fold("Comedy"), OTHER);
        assert_eq!(fold("  "), "");
        // every broad genre has its names
        for g in GENRES {
            assert!(!g.1.is_empty() && !g.2.is_empty() && !g.3.is_empty() && !g.4.is_empty());
        }
    }

    #[test]
    fn top() {
        let items = |v: &[(&str, f32)]| v.iter().map(|(g, w)| (g.to_string(), *w)).collect::<Vec<_>>();
        let v = items(&[("rock", 1.0), ("rock", 3.0), ("pop", 1.0), ("pop", 1.0), ("pop", 1.0), ("jazz", 1.0), ("", 9.0), (OTHER, 9.0)]);
        assert_eq!(top_genres(&v, 4), vec!["rock", "pop"]); // jazz: one song only; unknown and other never count
        let v = items(&[("a", 1.0), ("a", 1.0), ("b", 1.0), ("b", 1.0), ("c", 1.0), ("c", 1.0), ("d", 1.0), ("d", 1.0), ("e", 1.0), ("e", 1.0)]);
        assert_eq!(top_genres(&v, 4), vec!["a", "b", "c", "d"]); // ties by name, at most four
        // a tiny share is not a taste
        let mut v = items(&[("x", 1.0), ("x", 1.0)]);
        v.extend((0..30).map(|_| ("pop".to_string(), 1.0)));
        assert_eq!(top_genres(&v, 4), vec!["pop"]);
        assert!(top_genres(&[], 4).is_empty());
    }

    #[test]
    fn weights() {
        let mut a = t("yt:a", "Song", "Band");
        assert!(!wanted(&a, false));
        assert!(wanted(&a, true));
        a.plays = 3;
        assert!(wanted(&a, false));
        let b = Track { liked: true, ..t("yt:b", "Song", "Band") };
        assert!(weight(&b, false) > weight(&t("yt:c", "S", "B"), true));
        assert_eq!(ident(&t("yt:x", "Song (feat. Other)", "Band, Other")), ident(&t("f:y", "Song", "band")));
    }

    #[test]
    fn what_is_really_listened_to() {
        let now = 1_780_000_000u64;
        let day = 86_400u64;
        let mine = [t("yt:a", "Concrete Lullaby", "Kid Marmalade"), t("yt:b", "Sugar Satellite", "Mina Volt"), t("yt:c", "Rust Parade", "Granite Owls")];
        // no history: exactly as before
        let none = Heard::from_plays(std::iter::empty(), now);
        assert_eq!(none, Heard::default());
        for m in &mine {
            for pl in [false, true] {
                assert_eq!(weight_heard(m, pl, &none), weight(m, pl));
                assert_eq!(wanted_heard(m, pl, &none), wanted(m, pl));
            }
        }
        let mut plays: Vec<(u64, u32, &str, &str)> = Vec::new();
        // Mina Volt listened to every day lately; the same song half a year ago counts for nothing
        for d in 0..10 {
            plays.push((now - d * day, 200, "Sugar Satellite", "Mina Volt"));
        }
        plays.push((now - 200 * day, 200, "Rust Parade", "Granite Owls"));
        // Granite Owls skipped quickly four times lately
        for d in 0..4 {
            plays.push((now - d * day, 6, "Rust Parade", "Granite Owls"));
        }
        // one skip of Kid Marmalade means nothing
        plays.push((now - day, 9, "Concrete Lullaby", "Kid Marmalade"));
        let h = Heard::from_plays(plays.iter().copied(), now);
        assert!(h.songs[&ident(&mine[1])] > 8.0);
        assert!(!h.songs.contains_key(&ident(&mine[2])));
        assert_eq!(h.skipped.get("granite owls"), Some(&1));
        assert!(!h.skipped.contains_key("kid marmalade"));
        // listened to: weighs more, and is worth learning even outside a playlist
        assert!(weight_heard(&mine[1], false, &h) > weight(&mine[1], false) + 3.0);
        assert!(!wanted(&mine[1], false) && wanted_heard(&mine[1], false, &h));
        // skipped again and again: a little less, never below half
        let w = weight_heard(&mine[2], true, &h);
        assert!(w < weight(&mine[2], true) && w >= weight(&mine[2], true) * 0.5);
        assert_eq!(weight_heard(&mine[0], true, &h), weight(&mine[0], true));
        // the top genres follow: by playlists alone rock leads; with the listening, pop does
        let items = |h: &Heard| {
            let mut v = Vec::new();
            for (m, g, n) in [(&mine[1], "pop", 2), (&mine[2], "rock", 3)] {
                for _ in 0..n {
                    v.push((g.to_string(), weight_heard(m, true, h)));
                }
            }
            v
        };
        assert_eq!(top_genres(&items(&Heard::default()), 4), vec!["rock", "pop"]);
        assert_eq!(top_genres(&items(&h), 4), vec!["pop", "rock"]);
        // listens fade: the same ten listens two months ago count about a quarter
        let old = Heard::from_plays((0..10).map(|d| (now - (60 + d) * day, 200u32, "Sugar Satellite", "Mina Volt")), now);
        let ratio = old.songs[&ident(&mine[1])] / h.songs[&ident(&mine[1])];
        assert!((0.15..0.35).contains(&ratio), "{ratio}");
    }

    fn source(genre: &str, loved: usize, found: usize, artists: usize) -> Source {
        Source {
            genre: genre.into(),
            loved: (0..loved).map(|i| t(&format!("yt:{genre}-mine{i}"), &format!("{genre} mine {i}"), &format!("{genre} own artist {}", i % 4))).collect(),
            found: (0..found).map(|i| t(&format!("yt:{genre}-new{i}"), &format!("{genre} new {i}"), &format!("{genre} artist {}", i % artists))).collect(),
        }
    }

    #[test]
    fn mixes() {
        let mut a = source("rock", 14, 60, 12);
        let b = source("pop", 6, 40, 10);
        // the radio also gives back songs the person has, and the same song twice
        a.found.push(a.loved[0].clone());
        a.found.push(t("yt:other-id", "rock mine 1", "rock own artist 1"));
        a.found.push(a.found[3].clone());
        let owned: HashSet<String> = a.loved.iter().chain(&b.loved).flat_map(|t| [t.key.clone(), ident(t)]).collect();
        let (rows, mixes) = build(&[a.clone(), b.clone()], &owned, 7);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].genre, "rock");
        assert_eq!(rows[0].tracks.len(), ROW);
        let ids: Vec<&str> = mixes.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["g:rock", "g:pop", "discover"]);
        for r in &rows {
            let mut per = HashMap::new();
            for t in &r.tracks {
                assert!(!owned.contains(&t.key) && !owned.contains(&ident(t)), "an owned song in a row");
                *per.entry(artist_of(t)).or_insert(0) += 1;
            }
            assert!(per.values().all(|n| *n <= 2), "artist cap in a row");
        }
        for m in &mixes {
            assert!(m.tracks.len() <= MIX && m.tracks.len() >= 10);
            let names: HashSet<String> = m.tracks.iter().map(ident).collect();
            assert_eq!(names.len(), m.tracks.len(), "a song twice in {}", m.id);
            let mut per = HashMap::new();
            for t in &m.tracks {
                *per.entry(artist_of(t)).or_insert(0) += 1;
            }
            assert!(per.values().all(|n| *n <= 3), "artist cap in {}", m.id);
            // the new part: never a song the person has
            let new = m.tracks.iter().filter(|t| !t.key.contains("-mine")).count();
            assert_eq!(new, m.tracks.len() - m.loved);
            assert!(m.tracks.iter().filter(|t| !t.key.contains("-mine")).all(|t| !owned.contains(&t.key) && !owned.contains(&ident(t))));
        }
        assert_eq!(mixes[0].tracks.len(), MIX);
        assert_eq!(mixes[0].loved, MIX_LOVED);
        assert_eq!(mixes[1].loved, 6);
        assert_eq!(mixes[2].loved, 0);
        // the same day gives the same mixes; another seed others
        assert_eq!(build(&[a.clone(), b.clone()], &owned, 7), (rows.clone(), mixes.clone()));
        assert_ne!(build(&[a.clone(), b.clone()], &owned, 8).1, mixes);
    }

    #[test]
    fn little_to_work_with() {
        // too few new songs: no row and no mix rather than a sad one
        let (rows, mixes) = build(&[source("jazz", 3, 3, 3)], &HashSet::new(), 1);
        assert!(rows.is_empty() && mixes.is_empty());
        // one artist only: the cap keeps the row short
        let (rows, _) = build(&[source("jazz", 3, 30, 1)], &HashSet::new(), 1);
        assert!(rows.is_empty());
        assert!(build(&[], &HashSet::new(), 1).0.is_empty());
    }
}
