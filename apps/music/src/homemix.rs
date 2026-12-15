//! The mixes of the home: playlists made for the person on this PC from what they listen to (the listening history,
//! the library, the genres learned for "For you") and, for the new songs, from YouTube Music's radios of the songs
//! they love. Made once a day (and again when the history has grown a lot), on a thread below normal priority; the
//! last ones are kept in homemix.json and shown at once at the next launch. Nothing here is ever sent anywhere: the
//! radios are asked like "Song radio" asks them.
//!
//! The mixes and their rules (`build`):
//! - "Around <artist>" (up to 4): an artist the person plays a lot and the artists they play with them (in the same
//!   listening sessions, in the same playlists, of the same genre), their known songs, and a few new songs from the
//!   radio of the artist's most loved song.
//! - "Played a lot lately": songs heard 3 times or more in the last 21 days, the most heard first.
//! - "Not heard in a while": songs heard 3 times or more (or liked) and not heard for 60 days.
//! - "<Genre> you love" (up to 2): the person's own songs of their top genres, when the genres are known.
//! - "New to you": songs never heard, from the radios of the songs they love (none offline).
//!
//! Every mix: no song twice, no song in more than two mixes, never more than half the same songs as a mix before it
//! (then it is left out), explicit songs left out when the person wants clean versions, at most a few songs of one
//! artist (except "Around"), between a minimum (else left out) and a maximum length.

use crate::{
    library::Track,
    taste::{self, artist_of, ident},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Seconds heard for a song to count as listened to (as the Recap counts).
const LISTENED: u32 = crate::recap::LISTENED;
const DAY: u64 = 86_400;
/// A listen counts half as much after this many days (for "lately" and the artists' weight).
const HALF_LIFE: f32 = 14.0;
/// Two songs heard less than this apart are of one listening session.
const SESSION_GAP: u64 = 45 * 60;
/// Songs listened to (distinct) before the first mixes.
pub const ENOUGH: usize = 15;

pub const AROUND_MAX: usize = 4;
pub const GENRE_MAX: usize = 2;
/// A song is in at most this many mixes.
pub const PER_SONG: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "k", content = "v")]
pub enum Kind {
    /// The lead artist (as written on their songs).
    Around(String),
    Lately,
    Lost,
    /// A broad genre id (taste.rs).
    Genre(String),
    New,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomeMix {
    /// "home:a:<artist>", "home:lately", "home:lost", "home:g:<genre>", "home:new".
    pub id: String,
    pub kind: Kind,
    /// The artists it holds the most of (for its line under the title).
    pub artists: Vec<String>,
    pub tracks: Vec<Track>,
}

/// What a mix is made from, gathered on the window's thread and given to the maker's thread.
#[derive(Clone, Debug, Default)]
pub struct Input {
    pub now: u64,
    /// (when, seconds heard, key, title, artist), oldest first.
    pub listens: Vec<(u64, u32, String, String, String)>,
    /// The library's songs (key, song).
    pub tracks: HashMap<String, Track>,
    /// Each playlist's songs.
    pub playlists: Vec<Vec<String>>,
    /// Genres learned, by `ident`.
    pub genres: HashMap<String, String>,
    /// Explicit songs are left out.
    pub clean: bool,
}

/// One song as the person knows it.
#[derive(Clone, Debug)]
struct Song {
    track: Track,
    id: String,
    artist: String,
    /// Listens in all, the last one, those of the last 21 days, and the same with older ones counting less.
    total: u32,
    last: u64,
    lately: u32,
    recent: f32,
    liked: bool,
    in_playlist: bool,
}

impl Song {
    fn love(&self) -> f32 {
        self.total.min(40) as f32 * 0.5 + self.recent * 1.5 + if self.liked { 3.0 } else { 0.0 } + if self.in_playlist { 1.0 } else { 0.0 }
    }
}

/// The songs the person knows, by `ident` (a file and the YouTube song of one recording are one), and the
/// listening sessions (each a set of artists).
struct Known {
    songs: Vec<Song>,
    by_id: HashMap<String, usize>,
    sessions: Vec<HashSet<String>>,
    /// Keys and idents of every song the person has or heard (new songs are none of them).
    owned: HashSet<String>,
}

fn playable(t: &Track) -> bool {
    t.yt.is_some() || t.url.is_some() || t.path.as_ref().is_some_and(|p| p.is_file())
}

fn known(input: &Input) -> Known {
    let mut k = Known { songs: Vec::new(), by_id: HashMap::new(), sessions: Vec::new(), owned: HashSet::new() };
    let in_pl: HashSet<&str> = input.playlists.iter().flatten().map(|s| s.as_str()).collect();
    let now = input.now;
    let slot = |k: &mut Known, t: &Track| -> usize {
        let id = ident(t);
        if let Some(i) = k.by_id.get(&id) {
            // a playable copy of the song wins (a file that is gone, a song without a source)
            let s = &mut k.songs[*i];
            if !playable(&s.track) && playable(t) {
                s.track = t.clone();
            }
            return *i;
        }
        k.songs.push(Song {
            track: t.clone(),
            id: id.clone(),
            artist: artist_of(t),
            total: 0,
            last: 0,
            lately: 0,
            recent: 0.0,
            liked: false,
            in_playlist: false,
        });
        k.by_id.insert(id, k.songs.len() - 1);
        k.songs.len() - 1
    };
    let mut session: HashSet<String> = HashSet::new();
    let mut prev = 0u64;
    for (at, heard, key, title, artist) in &input.listens {
        if *at > now || title.is_empty() {
            continue;
        }
        let t = match input.tracks.get(key) {
            Some(t) => t.clone(),
            None => {
                Track { key: key.clone(), title: title.clone(), artist: artist.clone(), yt: key.strip_prefix("yt:").map(String::from), ..Default::default() }
            }
        };
        k.owned.insert(key.clone());
        k.owned.insert(ident(&t));
        if *heard < LISTENED {
            continue;
        }
        if *at > prev + SESSION_GAP && !session.is_empty() {
            k.sessions.push(std::mem::take(&mut session));
        }
        prev = *at;
        let i = slot(&mut k, &t);
        let s = &mut k.songs[i];
        session.insert(s.artist.clone());
        s.total += 1;
        s.last = s.last.max(*at);
        let age = now.saturating_sub(*at) as f32 / DAY as f32;
        s.recent += 0.5f32.powf(age / HALF_LIFE);
        if now.saturating_sub(*at) <= 21 * DAY {
            s.lately += 1;
        }
    }
    if !session.is_empty() {
        k.sessions.push(session);
    }
    // the library: likes, playlists, and the plays counted before the history existed
    let mut keys: Vec<&String> = input.tracks.keys().collect();
    keys.sort();
    for key in keys {
        let t = &input.tracks[key];
        let kept = t.added != 0 || t.plays > 0 || t.liked || in_pl.contains(key.as_str());
        if !kept || t.title.is_empty() {
            continue;
        }
        k.owned.insert(key.clone());
        k.owned.insert(ident(t));
        let i = slot(&mut k, t);
        let s = &mut k.songs[i];
        s.liked |= t.liked;
        s.in_playlist |= in_pl.contains(key.as_str());
        if s.total < t.plays {
            // (played before the history began: those plays count, their dates are not known)
            s.total = t.plays;
            s.last = s.last.max(t.last);
        }
    }
    k
}

/// Enough listening for mixes made for the person.
pub fn enough(input: &Input) -> bool {
    let k = known(input);
    k.songs.iter().filter(|s| s.total > 0).count() >= ENOUGH
}

/// The artists the person plays, the most first, with their weight.
fn artist_weights(k: &Known) -> Vec<(String, f32)> {
    let mut w: HashMap<&str, f32> = HashMap::new();
    for s in &k.songs {
        if !s.artist.is_empty() {
            *w.entry(&s.artist).or_default() += s.love();
        }
    }
    let mut v: Vec<(String, f32)> = w.into_iter().map(|(a, x)| (a.to_string(), x)).collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    v
}

/// How much two artists go together for the person: heard in the same sessions, in the same playlists, same genre.
/// How close two artists are: pairs heard together or kept together, and each artist's main genre (compared when
/// asked: building every same-genre pair grew with the square of the artists).
struct Affinity {
    pairs: HashMap<(String, String), f32>,
    main: HashMap<String, String>,
}

impl Affinity {
    /// The pairs kept.
    #[cfg(test)]
    fn len(&self) -> usize {
        self.pairs.len()
    }
}

fn affinity(k: &Known, input: &Input) -> Affinity {
    let mut a: HashMap<(String, String), f32> = HashMap::new();
    let mut add = |set: &HashSet<String>, w: f32| {
        let mut v: Vec<&String> = set.iter().filter(|x| !x.is_empty()).collect();
        if v.len() < 2 || v.len() > 40 {
            return;
        }
        v.sort();
        let w = if v.len() > 12 { w * 0.5 } else { w };
        for i in 0..v.len() {
            for j in i + 1..v.len() {
                *a.entry((v[i].clone(), v[j].clone())).or_default() += w;
            }
        }
    };
    for s in &k.sessions {
        add(s, 1.0);
    }
    for p in &input.playlists {
        let set: HashSet<String> = p.iter().filter_map(|key| input.tracks.get(key)).map(artist_of).collect();
        add(&set, 2.0);
    }
    // same main genre: a little
    let mut genre_of: HashMap<&str, HashMap<&str, f32>> = HashMap::new();
    for s in &k.songs {
        if let Some(g) = input.genres.get(&s.id).filter(|g| !g.is_empty() && *g != taste::OTHER) {
            *genre_of.entry(&s.artist).or_default().entry(g).or_default() += 1.0;
        }
    }
    let main: HashMap<String, String> = genre_of
        .iter()
        .filter_map(|(ar, gs)| gs.iter().max_by(|x, y| x.1.total_cmp(y.1).then(y.0.cmp(x.0))).map(|(g, _)| (ar.to_string(), g.to_string())))
        .collect();
    Affinity { pairs: a, main }
}

fn aff(a: &Affinity, x: &str, y: &str) -> f32 {
    let key = if x < y { (x.to_string(), y.to_string()) } else { (y.to_string(), x.to_string()) };
    // same main genre: a little
    let genre = if x != y && a.main.get(x).is_some_and(|g| a.main.get(y) == Some(g)) { 0.5 } else { 0.0 };
    a.pairs.get(&key).copied().unwrap_or(0.0) + genre
}

/// A group of artists for an "Around" mix: the lead first.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub lead: String,
    pub members: Vec<String>,
    /// The lead's most loved song with a YouTube id: its radio gives the group's new songs.
    pub seed: Option<String>,
}

/// What the maker will ask YouTube Music: the groups and the songs whose radios it needs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub groups: Vec<Group>,
    /// YouTube ids of songs whose radios give new songs (the groups' seeds, then the most heard lately).
    pub seeds: Vec<String>,
}

pub fn plan(input: &Input) -> Plan {
    let k = known(input);
    let weights = artist_weights(&k);
    let af = affinity(&k, input);
    let songs_of = |a: &str| k.songs.iter().filter(|s| s.artist == a).count();
    let mut used: HashSet<String> = HashSet::new();
    let mut groups = Vec::new();
    for (lead, _) in &weights {
        if groups.len() >= AROUND_MAX {
            break;
        }
        if used.contains(lead) || songs_of(lead) < 3 {
            continue;
        }
        let mut others: Vec<(&String, f32)> =
            weights.iter().filter(|(o, _)| o != lead && !used.contains(o)).map(|(o, _)| (o, aff(&af, lead, o))).filter(|(_, x)| *x >= 2.0).collect();
        others.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
        let members: Vec<String> = others.into_iter().take(4).map(|(o, _)| o.clone()).collect();
        // (as `build` will: 8 known songs at least, else no mix and no radio asked for it)
        if songs_of(lead).min(12) + members.iter().map(|m| songs_of(m).min(6)).sum::<usize>() < 8 {
            continue;
        }
        used.insert(lead.clone());
        used.extend(members.iter().cloned());
        let mut mine: Vec<&Song> = k.songs.iter().filter(|s| s.artist == *lead && s.track.yt.is_some()).collect();
        mine.sort_by(|a, b| b.love().total_cmp(&a.love()).then(a.id.cmp(&b.id)));
        // (shown whole, as the artist pages cut it: "Tyler, The Creator", not "Tyler")
        let display = k.songs.iter().find(|s| s.artist == *lead).and_then(|s| first_artist(&s.track)).filter(|d| key_of(d) == *lead);
        groups.push(Group { lead: display.unwrap_or_else(|| lead.clone()), members, seed: mine.first().and_then(|s| s.track.yt.clone()) });
    }
    let mut seeds: Vec<String> = groups.iter().filter_map(|g| g.seed.clone()).collect();
    // (heard in the last weeks: a listen of two weeks ago counts 0.5)
    let mut lately: Vec<&Song> = k.songs.iter().filter(|s| s.recent >= 0.5 && s.track.yt.is_some()).collect();
    lately.sort_by(|a, b| b.recent.total_cmp(&a.recent).then(a.id.cmp(&b.id)));
    let mut artists: HashSet<&str> = HashSet::new();
    for s in lately {
        if seeds.len() >= groups.len() + 3 {
            break;
        }
        if artists.insert(&s.artist) && !seeds.contains(s.track.yt.as_ref().expect("yt")) {
            seeds.push(s.track.yt.clone().expect("yt"));
        }
    }
    Plan { groups, seeds }
}

/// Small random numbers from a seed (splitmix64): the same day gives the same mixes.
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

/// Counts how often each song is used, across the mixes made so far.
struct Picker {
    uses: HashMap<String, usize>,
    clean: bool,
}

impl Picker {
    /// Up to `n` songs from `from` in order: each once, not explicit when clean, not used `PER_SONG` times already,
    /// at most `cap` of one artist (counting `artists`). Songs in no mix yet come first, so mixes differ.
    fn take(&self, from: &[Track], n: usize, cap: usize, artists: &mut HashMap<String, usize>, taken: &mut HashSet<String>) -> Vec<Track> {
        let mut out = Vec::new();
        let unused = |t: &&Track| !self.uses.contains_key(&ident(t));
        for t in from.iter().filter(unused).chain(from.iter().filter(|t| !unused(t))) {
            if out.len() >= n {
                break;
            }
            let (id, a) = (ident(t), artist_of(t));
            if t.title.is_empty()
                || (self.clean && t.explicit)
                || taken.contains(&id)
                || self.uses.get(&id).copied().unwrap_or(0) >= PER_SONG
                || artists.get(&a).copied().unwrap_or(0) >= cap
            {
                continue;
            }
            *artists.entry(a).or_default() += 1;
            taken.insert(id);
            out.push(t.clone());
        }
        out
    }
}

/// Share of the songs of `b` that are also in `a` (a new mix `b` mostly made of an earlier one `a` is a copy).
pub fn overlap(a: &[Track], b: &[Track]) -> f32 {
    let x: HashSet<String> = a.iter().map(ident).collect();
    let common = b.iter().filter(|t| x.contains(&ident(t))).count();
    common as f32 / b.len().max(1) as f32
}

/// The first artist of a song's credit, as written and whole ("Tyler, The Creator"), as the artist pages cut it.
fn first_artist(t: &Track) -> Option<String> {
    crate::artist::names(&t.artist, &t.key).into_iter().next().map(|n| n.trim().to_string()).filter(|n| !n.is_empty())
}

/// What an artist counts as here (`taste::artist_of`: lower case, up to a comma or "&"); a mix's id is made of it.
fn key_of(name: &str) -> String {
    name.split([',', '&']).next().unwrap_or("").trim().to_lowercase()
}

/// The artists a mix holds the most of (as written), at most `n`.
fn main_artists(tracks: &[Track], n: usize) -> Vec<String> {
    let mut count: Vec<(String, usize, usize)> = Vec::new();
    for (i, t) in tracks.iter().enumerate() {
        let Some(name) = first_artist(t) else {
            continue;
        };
        match count.iter_mut().find(|c| c.0.to_lowercase() == name.to_lowercase()) {
            Some(c) => c.1 += 1,
            None => count.push((name, 1, i)),
        }
    }
    count.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
    count.into_iter().take(n).map(|c| c.0).collect()
}

/// The mixes, from what the person listens to and the radios found (YouTube id of a seed -> its songs; empty
/// offline). The same input and seed always give the same mixes.
pub fn build(input: &Input, plan: &Plan, found: &HashMap<String, Vec<Track>>, seed: u64) -> Vec<HomeMix> {
    let k = known(input);
    let now = input.now;
    let mut pk = Picker { uses: HashMap::new(), clean: input.clean };
    let mut mixes: Vec<HomeMix> = Vec::new();
    let rng = |salt: &str| Rng(seed ^ crate::yt::fnv(salt));
    let fresh = |t: &&Track| !k.owned.contains(&t.key) && !k.owned.contains(&ident(t));
    let keep = |pk: &mut Picker, mixes: &mut Vec<HomeMix>, id: String, kind: Kind, tracks: Vec<Track>, min: usize| {
        if tracks.len() < min || mixes.iter().any(|m| overlap(&m.tracks, &tracks) >= 0.5) {
            return false;
        }
        for t in &tracks {
            *pk.uses.entry(ident(t)).or_default() += 1;
        }
        let artists = main_artists(&tracks, 4);
        mixes.push(HomeMix { id, kind, artists, tracks });
        true
    };
    let by_love = |mut v: Vec<&Song>| {
        v.sort_by(|a, b| b.love().total_cmp(&a.love()).then(a.id.cmp(&b.id)));
        v.into_iter().map(|s| s.track.clone()).collect::<Vec<Track>>()
    };
    let usable = |s: &&Song| playable(&s.track);

    // played a lot lately: 3 times or more in 21 days, and clearly more than the person's other songs of these days
    let heard_lately: Vec<u32> = k.songs.iter().map(|s| s.lately).filter(|n| *n > 0).collect();
    let usual = heard_lately.iter().sum::<u32>() as f32 / heard_lately.len().max(1) as f32;
    let mut lately: Vec<&Song> = k.songs.iter().filter(usable).filter(|s| s.lately >= 3 && s.lately as f32 >= usual * 1.5).collect();
    lately.sort_by(|a, b| b.recent.total_cmp(&a.recent).then(a.id.cmp(&b.id)));
    let lately: Vec<Track> = lately.into_iter().map(|s| s.track.clone()).collect();
    let got = pk.take(&lately, 30, 5, &mut HashMap::new(), &mut HashSet::new());
    keep(&mut pk, &mut mixes, "home:lately".into(), Kind::Lately, got, 8);

    // around an artist: their songs, the group's, then a few new ones from the radio
    for g in &plan.groups {
        // (the lead is shown whole; its songs and the mix's id go by what it counts as: "tyler")
        let lead = key_of(&g.lead);
        let lead_songs = by_love(k.songs.iter().filter(usable).filter(|s| s.artist == lead).collect());
        let mut artists = HashMap::new();
        let mut taken = HashSet::new();
        let mut list = pk.take(&lead_songs, 12, 12, &mut artists, &mut taken);
        for m in &g.members {
            let theirs = by_love(k.songs.iter().filter(usable).filter(|s| s.artist == *m).collect());
            list.extend(pk.take(&theirs, 6, 6, &mut artists, &mut taken));
        }
        // (an artist heard now and then makes no mix: 8 known songs at least)
        if list.len() < 8 {
            continue;
        }
        let mut new: Vec<Track> = g.seed.as_ref().and_then(|s| found.get(s)).map(|v| v.iter().filter(fresh).cloned().collect()).unwrap_or_default();
        rng(&format!("new:{lead}")).shuffle(&mut new);
        let room = 30usize.saturating_sub(list.len()).min(8);
        list.extend(pk.take(&new, room, 2, &mut artists, &mut taken));
        rng(&format!("around:{lead}")).shuffle(&mut list);
        keep(&mut pk, &mut mixes, format!("home:a:{lead}"), Kind::Around(g.lead.clone()), list, 10);
    }

    // not heard in a while
    let lost: Vec<&Song> =
        k.songs.iter().filter(usable).filter(|s| (s.total >= 3 || (s.liked && s.total >= 1)) && s.last > 0 && s.last + 60 * DAY < now).collect();
    let mut lost: Vec<Track> = by_love(lost).into_iter().take(50).collect();
    rng("lost").shuffle(&mut lost);
    let got = pk.take(&lost, 30, 4, &mut HashMap::new(), &mut HashSet::new());
    keep(&mut pk, &mut mixes, "home:lost".into(), Kind::Lost, got, 8);

    // a top genre: the person's own songs of it
    let items: Vec<(String, f32)> = k.songs.iter().filter_map(|s| input.genres.get(&s.id).map(|g| (g.clone(), s.love()))).collect();
    for g in taste::top_genres(&items, GENRE_MAX) {
        let mine: Vec<Track> = by_love(k.songs.iter().filter(usable).filter(|s| input.genres.get(&s.id) == Some(&g)).collect()).into_iter().take(40).collect();
        let mut mine = mine;
        rng(&format!("genre:{g}")).shuffle(&mut mine);
        let got = pk.take(&mine, 25, 4, &mut HashMap::new(), &mut HashSet::new());
        keep(&mut pk, &mut mixes, format!("home:g:{g}"), Kind::Genre(g.clone()), got, 12);
    }

    // new to you: every radio in turn, songs never heard nor kept, none already in a mix
    let in_mixes: HashSet<String> = mixes.iter().flat_map(|m| m.tracks.iter().map(ident)).collect();
    let mut lists: Vec<Vec<Track>> =
        plan.seeds.iter().filter_map(|s| found.get(s)).map(|v| v.iter().filter(fresh).filter(|t| !in_mixes.contains(&ident(t))).cloned().collect()).collect();
    let mut turn = Vec::new();
    while lists.iter().any(|l| !l.is_empty()) {
        for l in lists.iter_mut() {
            if !l.is_empty() {
                turn.push(l.remove(0));
            }
        }
    }
    let got = pk.take(&turn, 25, 2, &mut HashMap::new(), &mut HashSet::new());
    keep(&mut pk, &mut mixes, "home:new".into(), Kind::New, got, 10);

    // the order shown: around first, then lately, new, genres, lost
    let rank = |m: &HomeMix| match m.kind {
        Kind::Around(_) => 0,
        Kind::Lately => 1,
        Kind::New => 2,
        Kind::Genre(_) => 3,
        Kind::Lost => 4,
    };
    mixes.sort_by_key(|m| rank(m));
    mixes
}

/// The mixes kept between launches, and what they were made from.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Saved {
    /// The local day they were made for, and when (seconds).
    pub day: i64,
    pub made: u64,
    /// Songs heard (history lines) when they were made.
    pub heard: usize,
    pub seed: u64,
    pub mixes: Vec<HomeMix>,
    /// Mixes saved as playlists today: mix id, playlist id.
    pub saved: BTreeMap<String, String>,
}

impl Saved {
    fn file() -> std::path::PathBuf {
        crate::library::data_dir().join("homemix.json")
    }
    pub fn load() -> Saved {
        std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let _ = std::fs::create_dir_all(crate::library::data_dir());
        let tmp = Self::file().with_extension("tmp");
        if let Ok(b) = serde_json::to_vec(self)
            && std::fs::write(&tmp, b).is_ok()
        {
            let _ = std::fs::rename(&tmp, Self::file());
        }
    }
}

/// Lines of history added since the mixes were made that call for new ones.
pub const GREW: usize = 30;

/// New mixes are due: another day, the history grew a lot (not more often than every 10 minutes), or none yet.
pub fn due(s: &Saved, day: i64, heard: usize, now: u64) -> bool {
    s.made == 0 || s.day != day || (heard >= s.heard + GREW && now >= s.made + 600)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Many artists of one genre: their genre is compared when asked, never built as every pair (audit #8).
    #[test]
    fn same_genre_is_not_every_pair() {
        let mut input = Input { now: NOW, ..Default::default() };
        for i in 0..2000 {
            let t = song(&format!("gen{i:08}"), &format!("Tune {i}"), &format!("Artist {i:04}"));
            input.genres.insert(crate::taste::ident(&t), "pop".into());
            // one listen each, a day apart (no session holds two of them)
            input.listens.push((NOW - (2000 - i as u64) * 86_400, 200, t.key.clone(), t.title.clone(), t.artist.clone()));
            input.tracks.insert(t.key.clone(), t);
        }
        let k = known(&input);
        let started = std::time::Instant::now();
        let a = affinity(&k, &input);
        assert!(a.len() < 10_000, "{} pairs kept", a.len());
        assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
        // the same genre still brings two artists a little closer
        let (x, y) = (artist_of(&song("a", "x", "Artist 0001")), artist_of(&song("b", "y", "Artist 0002")));
        assert_eq!(aff(&a, &x, &y), 0.5);
        assert_eq!(aff(&a, &x, &x), 0.0);
    }

    const NOW: u64 = 1_790_000_000;

    fn song(key: &str, title: &str, artist: &str) -> Track {
        Track { key: format!("yt:{key}"), yt: Some(key.into()), title: title.into(), artist: artist.into(), added: 1, ..Default::default() }
    }

    /// A made-up person: two families of artists heard in their own sessions, songs on repeat lately, songs loved
    /// long ago, one explicit song.
    fn person() -> Input {
        let mut tracks = HashMap::new();
        let mut listens = Vec::new();
        let fam_a = ["Kid Marmalade", "Lou Gravel", "Dee Ombre"];
        let fam_b = ["Mina Volt", "The Velvet Hours", "Opal Arcade"];
        let mut all = Vec::new();
        for (f, fam) in [fam_a, fam_b].iter().enumerate() {
            for (j, a) in fam.iter().enumerate() {
                for n in 0..6 {
                    let t = song(&format!("f{f}a{j}s{n}"), &format!("{a} tune {n}"), a);
                    all.push((f, t.clone()));
                    tracks.insert(t.key.clone(), t);
                }
            }
        }
        // a session a day for 40 days, each with one family
        for d in 0..40u64 {
            let f = (d % 2) as usize;
            let day_songs: Vec<&Track> = all.iter().filter(|(x, _)| *x == f).map(|(_, t)| t).collect();
            for (i, t) in day_songs.iter().enumerate().filter(|(i, _)| (i + d as usize).is_multiple_of(3)) {
                listens.push((NOW - (40 - d) * DAY + i as u64 * 200, 180, t.key.clone(), t.title.clone(), t.artist.clone()));
            }
        }
        // on repeat lately
        for d in 0..10u64 {
            for n in 0..8 {
                let t = &tracks[&format!("yt:f0a{}s{}", n / 4, n % 4)];
                listens.push((NOW - d * DAY + 50_000 + n * 300, 200, t.key.clone(), t.title.clone(), t.artist.clone()));
            }
        }
        // loved long ago, never since
        for n in 0..10 {
            let t = song(&format!("old{n}"), &format!("Old gold {n}"), &format!("Retro Band {}", n % 4));
            for r in 0..4 {
                listens.push((NOW - 200 * DAY + n * 1000 + r * 50, 200, t.key.clone(), t.title.clone(), t.artist.clone()));
            }
            tracks.insert(t.key.clone(), t);
        }
        listens.sort_by_key(|l| l.0);
        let mut x = song("bad", "Rude Words", "Kid Marmalade");
        x.explicit = true;
        x.liked = true;
        tracks.insert(x.key.clone(), x);
        let genres = tracks.values().map(|t| (ident(t), if t.artist.contains("Retro") { "rock" } else { "pop" }.to_string())).collect();
        Input { now: NOW, listens, tracks, playlists: vec![], genres, clean: false }
    }

    fn radio(seed: &str) -> Vec<Track> {
        (0..20).map(|i| song(&format!("new{seed}{i}"), &format!("Fresh {seed} {i}"), &format!("Stranger {}", i % 7))).collect()
    }

    #[test]
    fn mixes_for_a_made_up_person() {
        let input = person();
        assert!(enough(&input));
        let plan = plan(&input);
        // the two families make groups; the old bands (three songs each, long ago) do not, and no radio is asked for them
        assert_eq!(plan.groups.len(), 2, "{:?}", plan.groups);
        assert!(plan.seeds.len() <= 5 && plan.seeds.iter().all(|s| !s.starts_with("old")), "{:?}", plan.seeds);
        // the families stay together
        let g0 = &plan.groups[0];
        assert_eq!(g0.lead, "Kid Marmalade");
        assert!(g0.members.iter().all(|m| ["lou gravel", "dee ombre"].contains(&m.as_str())) && !g0.members.is_empty(), "{:?}", g0.members);
        let found: HashMap<String, Vec<Track>> = plan.seeds.iter().map(|s| (s.clone(), radio(s))).collect();
        let mixes = build(&input, &plan, &found, 7);
        let ids: Vec<&str> = mixes.iter().map(|m| m.id.as_str()).collect();
        assert!(ids.contains(&"home:lately") && ids.contains(&"home:lost") && ids.contains(&"home:new"), "{ids:?}");
        assert!(ids.iter().filter(|i| i.starts_with("home:a:")).count() >= 2, "{ids:?}");
        let mut uses: HashMap<String, usize> = HashMap::new();
        for (i, m) in mixes.iter().enumerate() {
            let set: HashSet<String> = m.tracks.iter().map(ident).collect();
            assert_eq!(set.len(), m.tracks.len(), "a song twice in {}", m.id);
            assert!(m.tracks.len() <= 30 && m.tracks.len() >= 8, "{} {}", m.id, m.tracks.len());
            for t in &m.tracks {
                *uses.entry(ident(t)).or_default() += 1;
            }
            // (in the order they are made: lately, around, lost, genres, new)
            let made = |m: &HomeMix| match m.kind {
                Kind::Lately => 0,
                Kind::Around(_) => 1,
                Kind::Lost => 2,
                Kind::Genre(_) => 3,
                Kind::New => 4,
            };
            for o in mixes.iter().filter(|o| made(o) < made(m) || (made(o) == made(m) && o.id < m.id && mixes.iter().position(|x| x.id == o.id) < Some(i))) {
                assert!(overlap(&o.tracks, &m.tracks) < 0.5, "{} copies {}", m.id, o.id);
            }
        }
        assert!(uses.values().all(|n| *n <= PER_SONG));
        let lost = mixes.iter().find(|m| m.id == "home:lost").unwrap();
        assert!(lost.tracks.iter().all(|t| t.title.starts_with("Old gold")));
        let new = mixes.iter().find(|m| m.id == "home:new").unwrap();
        assert!(new.tracks.iter().all(|t| t.title.starts_with("Fresh")));
        let lately = mixes.iter().find(|m| m.id == "home:lately").unwrap();
        assert_eq!(lately.tracks.len(), 8, "{:?}", lately.tracks);
        assert!(lately.tracks.iter().all(|t| ["Kid Marmalade", "Lou Gravel"].contains(&t.artist.as_str())), "{:?}", lately.tracks);
        // "Around": the families, never an artist heard long ago a few times
        let fam_b = ["home:a:mina volt", "home:a:the velvet hours", "home:a:opal arcade"];
        assert!(ids.contains(&"home:a:kid marmalade") && ids.iter().any(|i| fam_b.contains(i)) && !ids.iter().any(|i| i.contains("retro")), "{ids:?}");
        // the same day: the same mixes
        assert_eq!(build(&input, &plan, &found, 7), mixes);
        // clean: no explicit song anywhere
        assert!(mixes.iter().any(|m| m.tracks.iter().any(|t| t.explicit)));
        let clean = Input { clean: true, ..input.clone() };
        assert!(build(&clean, &plan, &found, 7).iter().all(|m| m.tracks.iter().all(|t| !t.explicit)));
        // offline: no "New to you", the others still made from the library
        let off = build(&input, &plan, &HashMap::new(), 7);
        assert!(off.iter().all(|m| m.id != "home:new") && off.len() >= 3);
    }

    /// An artist whose own name holds a comma ("Tyler, The Creator", as YouTube Music names them) gets "Around" their
    /// whole name, and the line under a mix names them whole (both said "Tyler"); the mix still holds their songs.
    #[test]
    fn an_around_mix_names_an_artist_whose_name_holds_a_comma() {
        let mut input = person();
        let renamed = |a: &str| if a == "Kid Marmalade" { "Kettle, The Paper".to_string() } else { a.to_string() };
        for t in input.tracks.values_mut() {
            t.artist = renamed(&t.artist);
            if t.artist == "Kettle, The Paper" {
                crate::artist::learn(&t.key, vec![("Kettle, The Paper".into(), "UCkettlepaper".into())]);
            }
        }
        for l in input.listens.iter_mut() {
            l.4 = renamed(&l.4);
        }
        let plan = plan(&input);
        let g = plan.groups.iter().find(|g| g.lead.starts_with("Kettle")).expect("a group around them");
        assert_eq!(g.lead, "Kettle, The Paper");
        let found: HashMap<String, Vec<Track>> = plan.seeds.iter().map(|s| (s.clone(), radio(s))).collect();
        let mixes = build(&input, &plan, &found, 7);
        let m = mixes.iter().find(|m| m.kind == Kind::Around("Kettle, The Paper".into())).expect("their mix");
        assert!(m.tracks.iter().filter(|t| t.artist == "Kettle, The Paper").count() >= 3, "{:?}", m.tracks);
        assert!(m.artists.contains(&"Kettle, The Paper".to_string()) && !m.artists.iter().any(|a| a == "Kettle"), "{:?}", m.artists);
        // (its id stays what it was: a mix saved as a playlist today is still found)
        assert_eq!(m.id, "home:a:kettle");
    }

    #[test]
    fn a_new_person() {
        let mut input = person();
        input.listens.truncate(5);
        input.tracks.retain(|_, t| t.liked);
        assert!(!enough(&input));
        assert!(!enough(&Input::default()));
        assert!(build(&Input::default(), &Plan::default(), &HashMap::new(), 1).is_empty());
    }

    #[test]
    fn when_new_mixes_are_due() {
        let s = Saved { day: 100, made: NOW, heard: 50, ..Default::default() };
        assert!(!due(&s, 100, 50, NOW + 10));
        assert!(due(&s, 101, 50, NOW + 10));
        assert!(!due(&s, 100, 50 + GREW, NOW + 60));
        assert!(due(&s, 100, 50 + GREW, NOW + 700));
        assert!(due(&Saved::default(), 100, 0, NOW));
    }
}
