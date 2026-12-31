//! The library: every song Plume Music knows (files on this PC, YouTube Music songs, SoundCloud tracks), the
//! playlists, likes and play counts. Kept in %LOCALAPPDATA%\Plume\Music\library.json (PLUME_MUSIC_DIR for tests).

use crate::{
    art,
    jam::bridge,
    there,
    uploads::{self, Upload},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::Metadata,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const AUDIO_EXT: [&str; 13] = ["mp3", "m4a", "mp4", "aac", "flac", "ogg", "oga", "opus", "wav", "alac", "aiff", "aif", "aifc"];

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PLUME_MUSIC_DIR") {
        return PathBuf::from(d);
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Plume").join("Music")
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Track {
    /// "f:<path>", "yt:<video id>", "sc:<page url>", or "in:<...>" for a song brought from an account or a file and
    /// not found yet (accounts/take.rs).
    pub key: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Seconds (0: unknown).
    pub dur: f64,
    /// A file on this PC (scanned, or downloaded).
    pub path: Option<PathBuf>,
    /// A YouTube video id to stream it.
    pub yt: Option<String>,
    /// A page yt-dlp can read (SoundCloud).
    pub url: Option<String>,
    /// Cover: an http(s) URL; files use their embedded picture.
    pub cover: Option<String>,
    pub year: u32,
    pub no: u32,
    pub added: u64,
    pub plays: u32,
    pub last: u64,
    pub liked: bool,
    /// ReplayGain of the file, in dB.
    pub gain: Option<f32>,
    /// The correction to the level every song plays at, in dB, once known (YouTube's own figure, or measured: loud.rs).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<f32>,
    /// The tempo (beats a minute) and the key (`beat::key_name`) estimated from its sound, once its shape was made.
    #[serde(skip_serializing_if = "no_tempo")]
    pub bpm: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tone: Option<u8>,
    pub explicit: bool,
    /// When its other version (explicit or clean) was last looked for (0: never).
    pub checked: u64,
    /// Somebody's upload of something that never came out: what it is, and what its uploader wrote (uploads.rs).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upload: Option<Box<Upload>>,
    /// Its name in the Plume account, when its key does not say it (account/tie.rs): its tags as they were the first time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// A file of it is on another device of the person's Plume account.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub away: bool,
}

fn no_tempo(b: &f32) -> bool {
    *b <= 0.0
}

impl Track {
    /// Something to play (a file, or a source yt-dlp can fetch).
    pub fn playable(&self) -> bool {
        self.yt.is_some() || self.url.is_some() || self.local()
    }
    /// This file says nothing the song does not have already.
    fn says(&self, f: &Track) -> bool {
        self.path == f.path
            && (&self.title, &self.artist, &self.album, self.year, self.no) == (&f.title, &f.artist, &f.album, f.year, f.no)
            && self.dur == f.dur
            && self.gain == f.gain
    }
    /// Its file is there (on a network share: as last known, see there.rs).
    pub fn local(&self) -> bool {
        self.path.as_ref().is_some_and(|p| there::file(p))
    }
    /// A file of a music folder that was removed from the list, kept only while it is in the queue.
    pub fn left(&self) -> bool {
        self.added == 0 && self.key.starts_with("f:")
    }
    pub fn album_key(&self) -> String {
        let artist = self.artist.split([',', '&']).next().unwrap_or("").trim().to_lowercase();
        format!("{}\u{1}{}", artist, self.album.to_lowercase())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub desc: String,
    pub tracks: Vec<String>,
    /// Where it was imported from (Spotify, Apple Music, SoundCloud, YouTube link).
    pub source: Option<String>,
    pub cover: Option<String>,
    pub created: u64,
    pub pinned: bool,
    /// The rules that fill it (a smart playlist): `tracks` is what they gave last.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub smart: Option<crate::smart::Smart>,
    /// Its name in the Plume account.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sync: Option<String>,
}

fn none(n: &u64) -> bool {
    *n == 0
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub tracks: HashMap<String, Track>,
    pub playlists: Vec<Playlist>,
    /// Folders scanned for music files (none is a choice too: the last one was removed).
    #[serde(default = "first_folders")]
    pub folders: Vec<PathBuf>,
    /// Recently played keys, newest first.
    pub recent: Vec<String>,
    /// Recent searches.
    pub searches: Vec<String>,
    /// Songs replaced by their other version (explicit or clean), to undo it.
    pub swaps: Vec<Swap>,
    /// The number of the last exchange with the Plume account that this library holds.
    #[serde(skip_serializing_if = "none")]
    pub synced: u64,
    #[serde(skip)]
    pub dirty: bool,
    /// library.json was there but could not be read (another program held it): this session never writes over it.
    #[serde(skip)]
    pub frozen: bool,
}

/// The songs of the queue kept from last time (`App::save_queue`). Nothing when it cannot be read.
fn queued(path: &Path) -> Vec<String> {
    let v: serde_json::Value = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    ["queue", "unshuffled"].iter().filter_map(|k| v[*k].as_array()).flatten().filter_map(|k| k.as_str().map(String::from)).collect()
}

/// How a state file of the app was read: what it holds (None: missing or unreadable), and whether the app may write
/// it. Missing: may write. Held by another program (a backup, an antivirus) even after a few tries: may NOT write, the
/// file is kept as it is. Not readable as ours (cut short, damaged): set aside as "<name>.broken-<time>.json", then
/// may write (the bad file is kept); when it cannot be set aside, may not write.
pub fn read_state<T: serde::de::DeserializeOwned>(path: &Path) -> (Option<T>, bool) {
    let mut tries = 0;
    let bytes = loop {
        match std::fs::read(path) {
            Ok(b) => break b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (None, true),
            Err(_) if tries < 4 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            Err(_) => return (None, false),
        }
    };
    match serde_json::from_slice(&bytes) {
        Ok(v) => (Some(v), true),
        Err(_) => {
            let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "state".into());
            let aside = path.with_file_name(format!("{stem}.broken-{}.json", now()));
            (None, !aside.exists() && std::fs::rename(path, &aside).is_ok())
        }
    }
}

/// A song replaced by its other version: what to put back.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Swap {
    pub old: String,
    pub new: String,
    /// Playlists and places where the old one was.
    pub places: Vec<(String, usize)>,
    pub liked_old: bool,
    /// What the new one had before (it may have been known already).
    pub liked_new: bool,
    pub plays_new: u32,
    pub last_new: u64,
    pub added_new: u64,
}

/// The user's Music folder (Windows' known folder), the default place to scan and download to.
pub fn music_folder() -> PathBuf {
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Music, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    };
    unsafe {
        if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Music, KF_FLAG_DEFAULT, None) {
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as _));
            if let Some(s) = s {
                return PathBuf::from(s);
            }
        }
    }
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Music")
}

/// The folders of a library that has no list of them yet.
fn first_folders() -> Vec<PathBuf> {
    if std::env::var_os("PLUME_MUSIC_DIR").is_some() { Vec::new() } else { vec![music_folder()] }
}

impl Library {
    fn file() -> PathBuf {
        data_dir().join("library.json")
    }

    pub fn load() -> Library {
        Self::load_from(&Self::file())
    }

    fn load_from(path: &Path) -> Library {
        // (a file that cannot be read is never replaced by an empty library: see read_state)
        let (lib, may_write) = read_state::<Library>(path);
        let mut lib = lib.unwrap_or_else(|| Library { folders: first_folders(), ..Default::default() });
        lib.frozen = !may_write;
        // songs that were only a name in a Jam (the app was closed during it): the next Jam gives their keys to others
        lib.tracks.retain(|k, _| !bridge::only_named(k));
        for l in lib.playlists.iter_mut().map(|p| &mut p.tracks).chain([&mut lib.recent]) {
            l.retain(|k| !bridge::only_named(k));
        }
        lib.swaps.retain(|s| !bridge::only_named(&s.old) && !bridge::only_named(&s.new));
        // songs only seen in a search or an autoplay last time, never kept: forgotten
        let keep: std::collections::HashSet<String> = lib
            .playlists
            .iter()
            .flat_map(|p| p.tracks.iter().cloned())
            .chain(lib.recent.iter().cloned())
            .chain(lib.swaps.iter().flat_map(|s| [s.old.clone(), s.new.clone()]))
            // (the queue goes on where it was: most songs of a radio or a mix were not heard yet)
            .chain(queued(&path.with_file_name("queue.json")))
            .collect();
        lib.tracks.retain(|k, t| t.added != 0 || t.away || t.plays > 0 || t.liked || keep.contains(k) || !t.left() && t.local());
        lib.recognise();
        lib
    }

    /// The songs that are other people's uploads of something that never came out: their artist and their title are
    /// read in what the uploader wrote, which is kept with them. Only artists the library has other songs of (from an
    /// album, or files).
    pub fn recognise(&mut self) {
        let todo: Vec<String> = self
            .tracks
            .values()
            .filter(|t| t.upload.is_none() && t.album.is_empty() && t.key.starts_with("yt:") && uploads::asked(&t.title))
            .map(|t| t.key.clone())
            .collect();
        if todo.is_empty() {
            return;
        }
        let mut names: std::collections::BTreeMap<String, String> = Default::default();
        for t in self.tracks.values().filter(|t| !t.album.is_empty() || t.key.starts_with("f:")) {
            for n in [t.artist.as_str()].into_iter().chain(t.artist.split(", ")).chain(t.artist.split(" & ")) {
                let known = names.entry(uploads::norm(n)).or_insert_with(|| n.to_string());
                if n < known.as_str() {
                    *known = n.to_string();
                }
            }
        }
        let names: Vec<(String, String)> = names.into_iter().collect();
        for k in todo {
            let Some(t) = self.tracks.get_mut(&k) else { continue };
            if let Some((artist, title, up)) = uploads::tell(&t.title, &t.artist, &names) {
                (t.artist, t.title, t.upload) = (artist, title, Some(Box::new(up)));
                self.dirty = true;
            }
        }
    }

    /// An upload whose names were read (a search, an artist's page): known by them from now on, a song the person has
    /// under its uploader's title too. A name the person changed stays.
    pub fn settle(&mut self, t: Track) -> String {
        let key = t.key.clone();
        match self.tracks.get_mut(&key) {
            Some(o) => {
                if o.upload.is_none() && o.album.is_empty() && t.upload.as_ref().is_some_and(|u| u.said == o.title) {
                    (o.title, o.artist, o.upload) = (t.title, t.artist, t.upload);
                    self.dirty |= o.added != 0;
                }
            }
            None => {
                self.tracks.insert(key.clone(), Track { added: 0, ..t });
            }
        }
        key
    }

    pub fn save(&mut self) {
        self.save_to(&Self::file());
    }

    fn save_to(&mut self, path: &Path) {
        if self.frozen {
            return;
        }
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        // (written only when the file really is: a rename refused, a backup holding library.json, and the next save
        // tries again)
        if let Ok(b) = serde_json::to_vec(self)
            && write_atomic(path, &b).is_ok()
        {
            self.dirty = false;
        }
    }

    /// Adds a song (or completes the one already known: new information wins, the user's own stays).
    pub fn upsert(&mut self, mut t: Track) -> String {
        let key = t.key.clone();
        match self.tracks.get_mut(&key) {
            Some(old) => {
                // another sound under the same name (the file was changed, another video was chosen): its loudness is
                // to be found again
                let moved = t.path.is_some() && (t.path != old.path || t.gain != old.gain || t.dur > 0.0 && (t.dur - old.dur).abs() > 0.05);
                if t.level.is_some() || moved || t.yt.is_some() && t.yt != old.yt {
                    old.level = t.level;
                    (old.bpm, old.tone) = (t.bpm, t.tone);
                }
                // (an upload known by its real names: its uploader's title does not come back)
                let theirs = t.upload.is_none() && old.upload.as_ref().is_some_and(|u| u.said == t.title);
                if !t.title.is_empty() && !theirs {
                    old.title = t.title;
                }
                if !t.artist.is_empty() && !theirs {
                    old.artist = t.artist;
                }
                if t.upload.is_some() {
                    old.upload = t.upload;
                }
                if !t.album.is_empty() {
                    old.album = t.album;
                }
                if t.dur > 0.0 {
                    old.dur = t.dur;
                }
                if t.cover.is_some() {
                    old.cover = t.cover;
                }
                if t.path.is_some() {
                    old.path = t.path;
                }
                if t.yt.is_some() {
                    old.yt = t.yt;
                }
                if t.url.is_some() {
                    old.url = t.url;
                }
                if t.gain.is_some() {
                    old.gain = t.gain;
                }
                if t.year > 0 {
                    old.year = t.year;
                }
                if t.no > 0 {
                    old.no = t.no;
                }
                // (a missing badge may only mean "not known")
                if t.explicit {
                    old.explicit = true;
                }
            }
            None => {
                if t.added == 0 {
                    t.added = now();
                }
                self.tracks.insert(key.clone(), t);
            }
        }
        self.dirty = true;
        key
    }

    pub fn playlist(&self, id: &str) -> Option<&Playlist> {
        self.playlists.iter().find(|p| p.id == id)
    }

    pub fn playlist_mut(&mut self, id: &str) -> Option<&mut Playlist> {
        self.dirty = true;
        self.playlists.iter_mut().find(|p| p.id == id)
    }

    pub fn new_playlist(&mut self, name: &str) -> String {
        let id = format!("p{:x}{:04x}", now(), self.playlists.len());
        self.playlists.push(Playlist { id: id.clone(), name: name.to_string(), created: now(), ..Default::default() });
        self.dirty = true;
        id
    }

    pub fn played(&mut self, key: &str) {
        if let Some(t) = self.tracks.get_mut(key) {
            if t.left() {
                return;
            }
            t.plays += 1;
            t.last = now();
        }
        self.recent.retain(|k| k != key);
        self.recent.insert(0, key.to_string());
        self.recent.truncate(200);
        self.dirty = true;
    }

    /// The smart playlists filled again from the library (`genre`: a song's broad genre, when known). True when one of
    /// them changed.
    pub fn fill_smart<'g>(&mut self, genre: &impl Fn(&Track) -> Option<&'g str>, now: u64) -> bool {
        if !self.playlists.iter().any(|p| p.smart.is_some()) {
            return false;
        }
        let found: Vec<Option<Vec<String>>> = {
            let mine = self.mine();
            self.playlists.iter().map(|p| p.smart.as_ref().map(|s| s.pick(mine.iter().copied(), genre, now))).collect()
        };
        let mut any = false;
        for (p, new) in self.playlists.iter_mut().zip(found) {
            if let Some(new) = new.filter(|n| *n != p.tracks) {
                p.tracks = new;
                any = true;
            }
        }
        self.dirty |= any;
        any
    }

    /// What a smart playlist chooses from: the songs of the library view, and those listened to without being kept.
    pub fn mine(&self) -> Vec<&Track> {
        // (not what another smart playlist holds: a song would stay in one because it is in the other)
        let listed: HashSet<&str> = self.playlists.iter().filter(|p| p.smart.is_none()).flat_map(|p| p.tracks.iter().map(String::as_str)).collect();
        let known = |t: &Track| !crate::jam::bridge::only_named(&t.key) && (t.path.is_some() || t.yt.is_some() || t.url.is_some());
        self.tracks
            .values()
            .filter(|t| known(t) && !t.left() && (t.liked || t.plays > 0 || listed.contains(t.key.as_str()) || t.added > 0 && t.path.is_some()))
            .collect()
    }

    /// Songs of the library view: files and downloads, liked songs, and songs saved to a playlist.
    pub fn songs(&self) -> Vec<&Track> {
        // (the songs of every playlist at once: each song used to look through every playlist, songs × playlist songs)
        let listed = self.listed();
        let mut v: Vec<&Track> = self.tracks.values().filter(|t| t.liked || t.away || listed.contains(t.key.as_str()) || !t.left() && t.local()).collect();
        v.sort_by(|a, b| {
            a.artist
                .to_lowercase()
                .cmp(&b.artist.to_lowercase())
                .then(a.album.cmp(&b.album))
                .then(a.no.cmp(&b.no))
                .then(a.title.cmp(&b.title))
                .then(a.key.cmp(&b.key))
        });
        v
    }

    /// The songs of every playlist.
    fn listed(&self) -> HashSet<&str> {
        self.playlists.iter().flat_map(|p| p.tracks.iter().map(String::as_str)).collect()
    }

    /// Albums (artist, album, its songs in order), the most recently added first. The order never depends on the map (it
    /// changes at every call): a playlist gives the same date to all its albums.
    pub fn albums(&self) -> Vec<(String, String, Vec<String>)> {
        let mut map: HashMap<String, (String, String, Vec<&Track>, u64)> = HashMap::new();
        for t in self.songs() {
            if t.album.is_empty() {
                continue;
            }
            let e = map.entry(t.album_key()).or_insert_with(|| (t.artist.clone(), t.album.clone(), Vec::new(), 0));
            e.3 = e.3.max(t.added);
            e.2.push(t);
        }
        let mut v: Vec<_> = map.into_iter().collect();
        v.sort_by(|(ka, a), (kb, b)| b.3.cmp(&a.3).then(ka.cmp(kb)));
        v.into_iter()
            .map(|(_, (ar, al, mut ts, _))| {
                ts.sort_by(|a, b| a.no.cmp(&b.no).then(a.title.cmp(&b.title)).then(a.key.cmp(&b.key)));
                (ar, al, ts.into_iter().map(|t| t.key.clone()).collect())
            })
            .collect()
    }

    /// Artists and how many songs each has (a song counts for its first artist). The names are cut as the artist page
    /// cuts them (`artist::names`): "Tyler, The Creator" stays one artist, the page of the name finds its songs.
    pub fn artists(&self) -> Vec<(String, usize)> {
        let mut map: HashMap<String, (String, usize)> = HashMap::new();
        for t in self.songs() {
            let name = crate::artist::names(&t.artist, &t.key).into_iter().next().unwrap_or_default().trim().to_string();
            if name.is_empty() {
                continue;
            }
            map.entry(name.to_lowercase()).or_insert_with(|| (name.clone(), 0)).1 += 1;
        }
        let mut v: Vec<_> = map.into_values().collect();
        v.sort_by_key(|a| a.0.to_lowercase());
        v
    }

    pub fn liked(&self) -> Vec<String> {
        let mut v: Vec<&Track> = self.tracks.values().filter(|t| t.liked).collect();
        v.sort_by(|a, b| b.added.cmp(&a.added).then(a.key.cmp(&b.key)));
        v.into_iter().map(|t| t.key.clone()).collect()
    }

    pub fn downloaded(&self) -> Vec<String> {
        let mut v: Vec<&Track> = self.tracks.values().filter(|t| t.local() && (t.yt.is_some() || t.url.is_some())).collect();
        v.sort_by(|a, b| b.added.cmp(&a.added).then(a.key.cmp(&b.key)));
        v.into_iter().map(|t| t.key.clone()).collect()
    }

    /// Simple local search: every word must appear in the title, artist or album.
    pub fn search(&self, q: &str) -> Vec<String> {
        let words: Vec<String> = q.to_lowercase().split_whitespace().map(String::from).collect();
        if words.is_empty() {
            return Vec::new();
        }
        let mut v: Vec<&Track> = self
            .tracks
            .values()
            // (the person's songs: not those only seen in a search or on an artist's page)
            .filter(|t| t.added != 0 || t.plays > 0 || t.liked || !t.left() && t.local())
            .filter(|t| {
                let hay = format!("{} {} {}", t.title, t.artist, t.album).to_lowercase();
                words.iter().all(|w| hay.contains(w.as_str()))
            })
            .collect();
        v.sort_by(|a, b| b.plays.cmp(&a.plays).then(a.title.cmp(&b.title)).then(a.key.cmp(&b.key)));
        v.into_iter().take(50).map(|t| t.key.clone()).collect()
    }

    /// Puts the other version of a song (explicit or clean) in its place in every playlist; its likes, plays and dates
    /// go with it. The old entry stays in the library, and `undo_swaps` puts everything back.
    pub fn swap(&mut self, old_key: &str, new: Track) -> bool {
        let Some(old) = self.tracks.get(old_key).cloned() else { return false };
        if new.key == old_key || new.key.is_empty() {
            return false;
        }
        let before = self.tracks.get(&new.key).cloned();
        let mut rec = Swap {
            old: old_key.to_string(),
            new: new.key.clone(),
            liked_old: old.liked,
            liked_new: before.as_ref().is_some_and(|t| t.liked),
            plays_new: before.as_ref().map_or(0, |t| t.plays),
            last_new: before.as_ref().map_or(0, |t| t.last),
            added_new: before.as_ref().map_or(0, |t| t.added),
            ..Default::default()
        };
        let explicit = new.explicit;
        let key = self.upsert(new);
        if let Some(n) = self.tracks.get_mut(&key) {
            n.explicit = explicit;
            n.liked |= old.liked;
            n.plays += old.plays;
            n.last = n.last.max(old.last);
            // the same place among the liked songs (sorted by date)
            if old.added != 0 {
                n.added = old.added;
            }
            n.checked = now();
        }
        if let Some(o) = self.tracks.get_mut(old_key) {
            o.liked = false;
            o.checked = now();
        }
        for p in self.playlists.iter_mut() {
            for (i, k) in p.tracks.iter_mut().enumerate() {
                if k == old_key {
                    *k = key.clone();
                    rec.places.push((p.id.clone(), i));
                }
            }
        }
        self.swaps.push(rec);
        self.dirty = true;
        true
    }

    /// Puts back every song replaced by its other version. Returns how many.
    pub fn undo_swaps(&mut self) -> usize {
        let all = std::mem::take(&mut self.swaps);
        let n = all.len();
        for s in all.into_iter().rev() {
            // per playlist, as many places as were changed: where it was put when it is still there, else another place
            // of the new version in that playlist (the person moved songs, added or removed some since)
            let mut ids: Vec<&String> = Vec::new();
            for (pid, _) in &s.places {
                if !ids.contains(&pid) {
                    ids.push(pid);
                }
            }
            for pid in ids {
                let Some(p) = self.playlists.iter_mut().find(|p| p.id == *pid) else { continue };
                let at: Vec<usize> = s.places.iter().filter(|(x, _)| x == pid).map(|(_, i)| *i).collect();
                let mut left = at.len();
                for i in at {
                    if let Some(k) = p.tracks.get_mut(i)
                        && *k == s.new
                    {
                        *k = s.old.clone();
                        left -= 1;
                    }
                }
                for k in p.tracks.iter_mut().filter(|k| **k == s.new).take(left) {
                    *k = s.old.clone();
                }
            }
            if let Some(o) = self.tracks.get_mut(&s.old) {
                o.liked = s.liked_old;
            }
            if let Some(t) = self.tracks.get_mut(&s.new) {
                t.liked = s.liked_new;
                t.plays = s.plays_new;
                t.last = s.last_new;
                t.added = s.added_new;
            }
        }
        self.dirty = true;
        n
    }

    /// Songs read from files or links: added, or the ones already known by the same file (however its path is written) or
    /// the same link: those stay as they are (a list says less of a song than what is known of it).
    pub fn take_in(&mut self, tracks: Vec<Track>) -> Vec<String> {
        let known: HashMap<String, String> = self.tracks.values().filter_map(|t| Some((low(t.path.as_ref()?), t.key.clone()))).collect();
        tracks
            .into_iter()
            .map(|t| {
                let key = match &t.path {
                    Some(p) => known.get(&low(p)).cloned(),
                    None => self.tracks.contains_key(&t.key).then(|| t.key.clone()),
                };
                match key {
                    Some(k) => {
                        if let Some(o) = self.tracks.get_mut(&k).filter(|o| o.added == 0) {
                            o.added = now();
                        }
                        k
                    }
                    None => self.upsert(t),
                }
            })
            .collect()
    }

    /// Where the songs' files are.
    pub fn files(&self) -> Vec<PathBuf> {
        self.tracks.values().filter_map(|t| t.path.clone()).collect()
    }

    /// What a look at the music folders told (`Seen`, made on a thread). A file moved, or renamed (its capitals alone
    /// too), keeps its likes, its plays and its places in the playlists: the song that lost its file is the one song like
    /// it that has one and that the person did nothing with yet. A file really gone: its song stays when it can be
    /// streamed, when it is liked or in a playlist. Returns the keys that changed, old then new. (Nothing here asks the
    /// disk for each song: this runs on the window's thread.)
    pub fn changed(&mut self, seen: Seen) -> Vec<(String, String)> {
        let mut moved: Vec<(String, String)> = Vec::new();
        // the songs that are files, by their place whatever its capitals
        let mut at: HashMap<String, Vec<String>> = HashMap::new();
        for k in self.tracks.keys().filter(|k| k.starts_with("f:")) {
            at.entry(k[2..].to_lowercase()).or_default().push(k.clone());
        }
        let told: HashSet<PathBuf> = seen.found.iter().filter_map(|t| t.path.clone()).collect();
        for t in seen.found {
            for k in t.path.as_ref().and_then(|p| at.get(&low(p))).into_iter().flatten() {
                // (a folder can tell capitals apart: two files, both there, are two songs)
                if *k != t.key && !told.contains(Path::new(&k[2..])) && self.join(k, &t) {
                    moved.push((k.clone(), t.key.clone()));
                }
            }
            // (nothing new in it: nothing to write)
            if self.tracks.get(&t.key).is_none_or(|o| !o.says(&t)) {
                let (key, before, dirty) = (t.key.clone(), self.tracks.get(&t.key).cloned(), self.dirty);
                self.retag(t, false);
                self.dirty = dirty || self.tracks.get(&key) != before.as_ref();
            } else if let Some(o) = self.tracks.get_mut(&t.key).filter(|o| o.added == 0) {
                o.added = now();
                self.dirty = true;
            }
        }
        self.rename(&moved);
        if !seen.named.is_empty() {
            let mut known: HashMap<String, String> = self.tracks.keys().filter(|k| k.starts_with("f:")).map(|k| (k[2..].to_lowercase(), k.clone())).collect();
            known.extend(self.tracks.values().filter_map(|t| Some((low(t.path.as_ref()?), t.key.clone()))));
            for t in seen.named {
                let Some(o) = t.path.as_ref().and_then(|p| known.get(&low(p))).and_then(|k| self.tracks.get_mut(k)) else {
                    self.upsert(t);
                    continue;
                };
                // (what is known of it stays: its name says less)
                if o.path.is_none() || o.added == 0 {
                    o.path = t.path;
                    o.added = if o.added == 0 { now() } else { o.added };
                    self.dirty = true;
                }
            }
        }
        // the songs without their file: is it somewhere else now?
        let twins = self.twins(&seen.missing);
        for (old, new) in &twins {
            if let Some(n) = self.tracks.get(new).cloned() {
                self.join(old, &n);
            }
        }
        self.rename(&twins);
        moved.extend(twins);
        if !seen.wait && !seen.missing.is_empty() {
            let mut gone = Vec::new();
            for t in self.tracks.values_mut() {
                if t.path.as_ref().is_some_and(|p| seen.missing.contains(p)) {
                    t.path = None;
                    self.dirty = true;
                    if t.yt.is_none() && t.url.is_none() && !t.liked {
                        gone.push(t.key.clone());
                    }
                }
            }
            let listed = self.listed();
            gone.retain(|k| !listed.contains(k.as_str()));
            for k in gone {
                self.tracks.remove(&k);
            }
        }
        moved
    }

    /// The songs that lost their file (`missing`, or before), each with the song that is the same recording at another
    /// place: the only one like it, its file there, never played, not liked, in no playlist.
    fn twins(&self, missing: &HashSet<PathBuf>) -> Vec<(String, String)> {
        let has = |t: &Track| t.path.as_ref().is_some_and(|p| !missing.contains(p));
        let files = || self.tracks.values().filter(|t| t.key.starts_with("f:") && t.added != 0 && !t.artist.is_empty());
        let lost: Vec<&Track> = files().filter(|t| !has(t)).collect();
        if lost.is_empty() {
            return Vec::new();
        }
        let listed = self.listed();
        fn says(t: &Track) -> (&str, &str, &str, u32) {
            (&t.title, &t.artist, &t.album, t.no)
        }
        let mut free: HashMap<(&str, &str, &str, u32), Vec<&Track>> = HashMap::new();
        for t in files().filter(|t| has(t) && t.plays == 0 && !t.liked && !listed.contains(t.key.as_str())) {
            free.entry(says(t)).or_default().push(t);
        }
        lost.iter()
            .filter_map(|o| {
                let mut like = free.get(&says(o))?.iter().filter(|t| (o.dur - t.dur).abs() < 0.05);
                match (like.next(), like.next()) {
                    (Some(t), None) if t.local() => Some((o.key.clone(), t.key.clone())),
                    _ => None,
                }
            })
            .collect()
    }

    /// The song `old` is this one now: what the person did with it goes there (its playlists: `rename`).
    fn join(&mut self, old: &str, new: &Track) -> bool {
        let Some(mut o) = self.tracks.remove(old) else { return false };
        match self.tracks.get_mut(&new.key) {
            Some(n) => {
                n.liked |= o.liked;
                n.plays += o.plays;
                n.last = n.last.max(o.last);
                n.added = if n.added == 0 || o.added == 0 { n.added.max(o.added) } else { n.added.min(o.added) };
                n.level = n.level.or(o.level);
                if n.bpm <= 0.0 {
                    (n.bpm, n.tone) = (o.bpm, o.tone);
                }
                n.checked = n.checked.max(o.checked);
                n.explicit |= o.explicit;
                n.away |= o.away;
                n.name = n.name.take().or(o.name);
            }
            None => {
                o.key.clone_from(&new.key);
                o.path.clone_from(&new.path);
                self.tracks.insert(new.key.clone(), o);
            }
        }
        self.dirty = true;
        true
    }

    /// Songs brought from elsewhere were found on YouTube Music (their passing key, what was found): each gets its real
    /// key and its sound, and keeps the names and the cover its service gave. Returns the keys that changed.
    pub fn found(&mut self, done: Vec<(String, Track)>) -> Vec<(String, String)> {
        let mut moved = Vec::new();
        for (old, t) in done {
            let Some(o) = self.tracks.get_mut(&old) else { continue };
            let unnamed = o.title.starts_with(crate::accounts::take::UNNAMED);
            if o.album.is_empty() || unnamed {
                o.album.clone_from(&t.album);
            }
            if unnamed {
                (o.title, o.artist) = (t.title.clone(), t.artist.clone());
            }
            if t.dur > 0.0 {
                o.dur = t.dur;
            }
            if o.cover.is_none() {
                o.cover.clone_from(&t.cover);
            }
            (o.year, o.no) = (o.year.max(t.year), o.no.max(t.no));
            (o.yt, o.url, o.explicit) = (t.yt.clone(), t.url.clone(), o.explicit || t.explicit);
            self.dirty = true;
            if t.key != old && self.join(&old, &t) {
                moved.push((old, t.key));
            }
        }
        self.rename(&moved);
        moved
    }

    /// These songs have another key (old, new): in the playlists, the recent songs and the versions replaced.
    fn rename(&mut self, moved: &[(String, String)]) {
        if moved.is_empty() {
            return;
        }
        let to: HashMap<&str, &str> = moved.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        for list in self.playlists.iter_mut().map(|p| &mut p.tracks).chain([&mut self.recent]) {
            if !list.iter().any(|k| to.contains_key(k.as_str())) {
                continue;
            }
            // (both were there: once is enough; a song the person put twice stays twice)
            let mut from: HashMap<String, String> = list.iter().filter(|k| !to.contains_key(k.as_str())).map(|k| (k.clone(), k.clone())).collect();
            let old = std::mem::take(list);
            list.extend(old.into_iter().filter_map(|k| {
                let Some(n) = to.get(k.as_str()) else { return Some(k) };
                (*from.entry(n.to_string()).or_insert_with(|| k.clone()) == k).then(|| n.to_string())
            }));
        }
        for k in self.swaps.iter_mut().flat_map(|s| [&mut s.old, &mut s.new]) {
            if let Some(n) = to.get(k.as_str()) {
                *k = n.to_string();
            }
        }
    }

    /// "Remove" on a music folder: its songs leave the library with it, except those that another folder of the list
    /// holds, the liked ones and those of a playlist. `used`: songs of the queue, kept as long as they are in it, out of sight.
    pub fn drop_folder(&mut self, folder: &Path, used: &HashSet<String>) {
        self.folders.retain(|f| f != folder);
        let listed = self.listed();
        let out: HashSet<String> = self
            .tracks
            .values()
            .filter(|t| t.key.starts_with("f:") && !t.liked && !listed.contains(t.key.as_str()))
            .filter(|t| {
                let p = Path::new(&t.key[2..]);
                under(p, folder) && !self.folders.iter().any(|f| under(p, f))
            })
            .map(|t| t.key.clone())
            .collect();
        self.recent.retain(|k| !out.contains(k));
        self.tracks.retain(|k, t| {
            if out.contains(k) {
                (t.added, t.plays, t.last) = (0, 0, 0);
            }
            !out.contains(k) || used.contains(k)
        });
        self.dirty = true;
    }

    /// The file of a song says something else now: exactly that is known of it (an emptied field too).
    /// `person`: the person changed it here.
    pub fn retag(&mut self, t: Track, person: bool) -> String {
        if let Some(o) = self.tracks.get_mut(&t.key) {
            // (a downloaded song: what its service said stays where the file says nothing)
            let file = person || t.key.starts_with("f:");
            // (another sound: its loudness is to be found again)
            if t.gain != o.gain || t.dur > 0.0 && (t.dur - o.dur).abs() > 0.05 {
                o.level = None;
                (o.bpm, o.tone) = (0.0, None);
            }
            if file || !t.artist.is_empty() {
                o.artist.clone_from(&t.artist);
            }
            if file || !t.album.is_empty() {
                o.album.clone_from(&t.album);
            }
            if file {
                (o.year, o.no) = (t.year, t.no);
            }
        }
        self.upsert(t)
    }
}

/// A path in small letters: the disk does not tell "Song.mp3" from "song.mp3".
fn low(p: &Path) -> String {
    p.to_string_lossy().to_lowercase()
}

/// `p` is this folder, or in it (whatever the capitals).
pub fn under(p: &Path, folder: &Path) -> bool {
    low(p).strip_prefix(low(folder).trim_end_matches('\\')).is_some_and(|r| r.is_empty() || r.starts_with('\\'))
}

/// `p` as the disk writes it below its music folder. (A renamed file is told by its old name and its new one, and Windows
/// opens it under both.)
pub fn spelled(p: &Path, folders: &[PathBuf]) -> PathBuf {
    let Some(folder) = folders.iter().find(|f| under(p, f)) else { return p.to_path_buf() };
    let mut out = folder.clone();
    for c in p.components().skip(folder.components().count()) {
        out.push(name_on_disk(&out.join(c)).unwrap_or_else(|| c.as_os_str().to_os_string()));
    }
    out
}

/// The last part of a path, as its folder writes it.
fn name_on_disk(p: &Path) -> Option<std::ffi::OsString> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW};
    let mut d = WIN32_FIND_DATAW::default();
    unsafe {
        let h = FindFirstFileW(&windows::core::HSTRING::from(p), &mut d).ok()?;
        let _ = FindClose(h);
    }
    let end = d.cFileName.iter().position(|c| *c == 0).unwrap_or(d.cFileName.len());
    Some(std::ffi::OsString::from_wide(&d.cFileName[..end]))
}

/// What a look at the disk told. Made on a thread: a folder can be big, or on a slow share.
#[derive(Default)]
pub struct Seen {
    /// Music files read: new, changed, or as they were.
    pub found: Vec<Track>,
    /// Files that are only online (OneDrive "free up space"), known by their name alone: opening one would download it.
    pub named: Vec<Track>,
    /// Songs' files that are not there any more (`missing`).
    pub missing: HashSet<PathBuf>,
    /// A song of `missing` that is nowhere else stays for now: another folder may tell its new place in a moment.
    pub wait: bool,
    /// Pictures kept (`art::source`) that are not what the files say now.
    pub covers: Vec<String>,
}

impl Seen {
    /// Looks at one file.
    pub fn file(&mut self, p: &Path) {
        if only_online(p) { self.named.extend(by_name(p)) } else { self.found.extend(read_file(p)) }
    }

    /// Forgets what is under none of these folders (one was removed from the list during the look).
    pub fn only_in(&mut self, folders: &[PathBuf]) {
        for v in [&mut self.found, &mut self.named] {
            v.retain(|t| t.path.as_ref().is_some_and(|p| folders.iter().any(|f| under(p, f))));
        }
    }
}

/// Which of these files are not there any more (blocking). A file whose music folder, or whose drive or network share, is
/// not there now (a USB drive unplugged) is away, not gone: its song stays as it is, plays and dates with it, and plays
/// again once the drive is back.
pub fn missing(files: Vec<PathBuf>, folders: &[PathBuf]) -> HashSet<PathBuf> {
    // (sure answers only: "no such file", "no such folder", a name no file can have; not a share that failed, nor a refusal)
    let gone = |p: &Path| match std::fs::metadata(p) {
        Ok(m) => !m.is_file(),
        Err(e) => matches!(e.raw_os_error(), Some(2 | 3 | 123 | 161 | 267)),
    };
    let look = |files: Vec<PathBuf>, test: &dyn Fn(&Path) -> bool| -> HashSet<PathBuf> {
        let not_here: Vec<&PathBuf> = folders.iter().filter(|f| !f.is_dir()).collect();
        let mut roots: HashMap<PathBuf, bool> = HashMap::new();
        files
            .into_iter()
            .filter(|p| {
                let root = there::root(p);
                let here = root.as_os_str().is_empty() || *roots.entry(root).or_insert_with_key(|r| r.exists());
                here && !not_here.iter().any(|f| under(p, f)) && test(p)
            })
            .collect()
    };
    let out = look(files, &gone);
    // (asked again: a share can go away while its songs are looked at)
    if out.is_empty() { out } else { look(out.into_iter().collect(), &|_| true) }
}

/// Reading this file would download it first (OneDrive and the like).
pub fn online(m: &Metadata) -> bool {
    // FILE_ATTRIBUTE_OFFLINE, RECALL_ON_OPEN, RECALL_ON_DATA_ACCESS
    m.file_attributes() & (0x1000 | 0x4_0000 | 0x40_0000) != 0
}

fn only_online(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| online(&m))
}

fn is_audio(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| AUDIO_EXT.contains(&e.to_lowercase().as_str()))
}

/// A music file by its name alone.
fn by_name(path: &Path) -> Option<Track> {
    if !is_audio(path) {
        return None;
    }
    let mut t = Track { key: format!("f:{}", path.display()), path: Some(path.to_path_buf()), ..Default::default() };
    title_from_name(&mut t, path);
    Some(t)
}

/// A file without a title: "Artist - Title.mp3".
fn title_from_name(t: &mut Track, path: &Path) {
    if !t.title.is_empty() {
        return;
    }
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    match stem.split_once(" - ") {
        Some((a, b)) if t.artist.is_empty() => {
            t.artist = a.trim().to_string();
            t.title = b.trim().to_string();
        }
        _ => t.title = stem.to_string(),
    }
}

/// A song a list names: its tags, or its name alone when its file is only online.
pub fn peek_file(path: &Path) -> Option<Track> {
    if only_online(path) { by_name(path) } else { read_file(path) }
}

/// Reads a music file's tags (lofty). None: not audio, or unreadable.
pub fn read_file(path: &Path) -> Option<Track> {
    use lofty::{file::AudioFile, file::TaggedFileExt, prelude::Accessor, tag::ItemKey};
    if !is_audio(path) {
        return None;
    }
    let f = lofty::read_from_path(path).ok()?;
    let dur = f.properties().duration().as_secs_f64();
    let tag = f.primary_tag().or_else(|| f.first_tag());
    let mut t = Track { key: format!("f:{}", path.display()), path: Some(path.to_path_buf()), dur, ..Default::default() };
    if let Some(tag) = tag {
        t.title = tag.title().map(|s| s.to_string()).unwrap_or_default();
        t.artist = tag.artist().map(|s| s.to_string()).unwrap_or_default();
        t.album = tag.album().map(|s| s.to_string()).unwrap_or_default();
        t.year = tag.year().unwrap_or(0);
        t.no = tag.track().unwrap_or(0);
        t.gain = tag.get_string(&ItemKey::ReplayGainTrackGain).and_then(|g| g.trim().trim_end_matches("dB").trim().parse().ok());
        // songs downloaded by Plume Music remember their YouTube source in the comment
        if let Some(id) = tag.comment().and_then(|c| yt_from_comment(&c)) {
            t.yt = Some(id);
            t.key = format!("yt:{}", t.yt.as_deref().unwrap_or(""));
        }
    }
    title_from_name(&mut t, path);
    Some(t)
}

/// The YouTube video a downloaded file came from, as Plume Music writes it in the file's comment ("plume:yt:<id>").
/// Only a real video id: anything else in a comment is not trusted.
pub fn yt_from_comment(c: &str) -> Option<String> {
    c.strip_prefix("plume:yt:").map(|s| s.trim().to_string()).filter(|id| crate::community::yt_id_ok(id))
}

/// Every music file under these folders (not following links, at most 20 levels deep). `kept`: the pictures kept, to
/// tell those that are older than what they were made from.
pub fn scan(folders: &[PathBuf], kept: Option<&art::Kept>, seen: &mut Seen) {
    fn walk(dir: &Path, depth: u32, kept: Option<&art::Kept>, seen: &mut Seen) {
        if depth > 20 {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let (mut files, mut dirs) = (Vec::new(), Vec::new());
        for e in rd.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => dirs.push(e.path()),
                Ok(t) if t.is_file() => files.extend(e.metadata().ok().map(|m| (e.path(), m))),
                _ => {}
            }
        }
        let beside = kept.and_then(|_| art::beside(&files));
        for (p, m) in &files {
            if online(m) {
                seen.named.extend(by_name(p));
            } else if let Some(t) = read_file(p) {
                if kept.is_some_and(|k| k.old(p, m, beside)) {
                    seen.covers.push(art::file_source(p));
                }
                seen.found.push(t);
            }
        }
        for d in dirs {
            walk(&d, depth + 1, kept, seen);
        }
    }
    for (i, f) in folders.iter().enumerate() {
        // (a folder inside another one of the list is read with it)
        if !inside_another(folders, i) {
            walk(f, 0, kept, seen);
        }
    }
}

/// The folder number `i` is in another one of the list (or is there twice).
pub fn inside_another(folders: &[PathBuf], i: usize) -> bool {
    folders.iter().enumerate().any(|(j, o)| j != i && under(&folders[i], o) && (!under(o, &folders[i]) || j < i))
}

/// "3:07", "1:02:03".
pub fn clock(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// Writes a whole file through a temporary one beside it, renamed over it: a reader (or a crash) never sees half of
/// it. The folder is made if needed.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("tmp");
    let written = std::fs::File::create(&tmp).and_then(|mut f| {
        std::io::Write::write_all(&mut f, bytes)?;
        // on the disk before it takes the old one's place (a power cut)
        f.sync_all()
    });
    written.and_then(|_| std::fs::rename(&tmp, path)).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// A file name that Windows accepts.
pub fn safe_name(s: &str) -> String {
    let n: String = s.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { '_' } else { c }).collect();
    n.trim().trim_end_matches('.').chars().take(150).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file's comment "plume:yt:<id>" counts only with a real video id (audit #14).
    #[test]
    fn a_comment_gives_only_a_real_video_id() {
        assert_eq!(yt_from_comment("plume:yt:abcDEF12-_x").as_deref(), Some("abcDEF12-_x"));
        assert_eq!(yt_from_comment("plume:yt: abcDEF12-_x ").as_deref(), Some("abcDEF12-_x"));
        for bad in [
            "plume:yt:",
            "plume:yt:../../x",
            "plume:yt:abc",
            "plume:yt:abcDEF12-_xy",
            "plume:yt:--help",
            "plume:yt:abc def ghij",
            "plume:yt:ab/cd/ef/gh",
            "other",
        ] {
            assert_eq!(yt_from_comment(bad), None, "{bad}");
        }
    }

    /// A file moved, renamed, changed or deleted in a watched folder.
    #[test]
    fn a_folder_that_changes() {
        let d = crate::files::tests::scratch("changed");
        let mut l = Library { folders: vec![d.clone()], ..Default::default() };
        let song = |name: &str, title: &str| Track {
            key: format!("f:{}", d.join(name).display()),
            path: Some(d.join(name)),
            title: title.into(),
            artist: "Mira Holt".into(),
            dur: 100.0,
            ..Default::default()
        };
        for n in ["a.mp3", "b.mp3", "c.mp3"] {
            std::fs::write(d.join(n), b"x").unwrap();
        }
        // what a look at the folder tells
        let told = |found: Vec<Track>, gone: &[&str]| Seen {
            found,
            missing: missing(gone.iter().map(|n| d.join(n)).collect(), std::slice::from_ref(&d)),
            ..Default::default()
        };
        assert!(l.changed(told(vec![song("a.mp3", "One"), song("b.mp3", "Two"), song("c.mp3", "Three")], &[])).is_empty());
        l.played(&song("a.mp3", "").key);
        l.tracks.get_mut(&song("a.mp3", "").key).unwrap().liked = true;
        let p = l.new_playlist("Kept");
        l.playlist_mut(&p).unwrap().tracks = vec![song("a.mp3", "").key, song("b.mp3", "").key];
        // moved: the same song elsewhere
        std::fs::create_dir(d.join("sub")).unwrap();
        std::fs::rename(d.join("a.mp3"), d.join("sub\\a.mp3")).unwrap();
        let moved = l.changed(told(vec![song("sub\\a.mp3", "One")], &["a.mp3"]));
        let new = song("sub\\a.mp3", "").key;
        assert_eq!(moved, vec![(song("a.mp3", "").key, new.clone())]);
        let t = &l.tracks[&new];
        assert!(t.liked && t.plays == 1 && t.path == Some(d.join("sub\\a.mp3")) && l.tracks.len() == 3);
        assert_eq!((l.recent.clone(), l.playlist(&p).unwrap().tracks[0].clone()), (vec![new.clone()], new));
        // told again, nothing new: nothing written
        l.dirty = false;
        l.changed(told(vec![song("b.mp3", "Two")], &[]));
        assert!(!l.dirty);
        // its loudness stays known while its sound is the same
        let b = song("b.mp3", "").key;
        l.tracks.get_mut(&b).unwrap().level = Some(-4.0);
        l.changed(told(vec![Track { year: 2019, ..song("b.mp3", "Two") }], &[]));
        assert_eq!(l.tracks[&b].level, Some(-4.0));
        l.changed(told(vec![Track { dur: 109.0, ..song("b.mp3", "Two") }], &[]));
        assert_eq!(l.tracks[&b].level, None);
        // changed by another program, a field emptied
        l.changed(told(vec![Track { artist: String::new(), year: 2020, ..song("b.mp3", "Two again") }], &[]));
        let t = &l.tracks[&song("b.mp3", "").key];
        assert!(l.dirty && t.title == "Two again" && t.artist.is_empty() && t.year == 2020);
        // deleted: out of the library, unless a playlist has it
        for n in ["b.mp3", "c.mp3"] {
            std::fs::remove_file(d.join(n)).unwrap();
        }
        l.changed(told(vec![], &["b.mp3", "c.mp3"]));
        assert!(l.tracks.contains_key(&song("b.mp3", "").key) && !l.tracks.contains_key(&song("c.mp3", "").key));
        let _ = std::fs::remove_dir_all(&d);
    }

    fn wav(p: &Path) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, include_bytes!("testdata/tone.wav")).unwrap();
    }

    /// A look at all the music folders, as at each launch.
    fn look(l: &mut Library) -> Vec<(String, String)> {
        let (files, mut seen) = (l.files(), Seen::default());
        scan(&l.folders, None, &mut seen);
        seen.missing = missing(files, &l.folders);
        l.changed(seen)
    }

    fn key(p: &Path) -> String {
        format!("f:{}", p.display())
    }

    /// Files renamed or moved while the app was closed keep their likes, their plays and their places, as when it is
    /// open; and nothing is written when nothing changed.
    #[test]
    fn a_file_moved_while_the_app_was_closed() {
        let d = scratch("closed");
        let mut l = Library { folders: vec![d.join("one"), d.join("two")], ..Default::default() };
        let (old, new) = (d.join("one\\Mira Holt - Slow Harbour.wav"), d.join("two\\x\\Mira Holt - Slow Harbour.wav"));
        wav(&old);
        wav(&d.join("one\\Mira Holt - Other.wav"));
        assert!(look(&mut l).is_empty() && l.tracks.len() == 2);
        l.played(&key(&old));
        l.tracks.get_mut(&key(&old)).unwrap().liked = true;
        let id = l.new_playlist("Kept");
        l.playlist_mut(&id).unwrap().tracks = vec![key(&old)];
        l.dirty = false;
        assert!(look(&mut l).is_empty() && !l.dirty, "nothing changed: nothing written");
        std::fs::create_dir_all(new.parent().unwrap()).unwrap();
        std::fs::rename(&old, &new).unwrap();
        assert_eq!(look(&mut l), [(key(&old), key(&new))]);
        let t = &l.tracks[&key(&new)];
        assert!(t.liked && t.plays == 1 && l.tracks.len() == 2 && l.dirty);
        assert_eq!((&l.playlist(&id).unwrap().tracks, &l.recent), (&vec![key(&new)], &vec![key(&new)]));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The disk does not tell "band" from "Band": the song renamed is the same song, not a second one.
    #[test]
    fn a_folder_whose_capitals_changed() {
        let d = scratch("capitals");
        let mut l = Library { folders: vec![d.clone()], ..Default::default() };
        let old = d.join("mira holt\\slow harbour.wav");
        wav(&old);
        look(&mut l);
        l.played(&key(&old));
        std::fs::rename(d.join("mira holt"), d.join("Mira Holt")).unwrap();
        std::fs::rename(d.join("Mira Holt\\slow harbour.wav"), d.join("Mira Holt\\Slow Harbour.wav")).unwrap();
        let new = d.join("Mira Holt\\Slow Harbour.wav");
        assert_eq!(look(&mut l), [(key(&old), key(&new))]);
        assert!(l.tracks.len() == 1 && l.tracks[&key(&new)].plays == 1 && l.tracks[&key(&new)].path.as_ref() == Some(&new));
        // the watch tells the old name too, which Windows still opens
        assert_eq!(spelled(&old, std::slice::from_ref(&d)), new);
        assert_eq!(spelled(&d.join("Mira Holt\\gone.wav"), std::slice::from_ref(&d)), d.join("Mira Holt\\gone.wav"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Moved to another music folder: that one is told later. The song waits for it with what the person did.
    #[test]
    fn a_file_gone_waits_for_its_new_place() {
        let d = scratch("waits");
        let mut l = Library { folders: vec![d.join("one"), d.join("two")], ..Default::default() };
        let (old, new) = (d.join("one\\Mira Holt - Slow Harbour.wav"), d.join("two\\Mira Holt - Slow Harbour.wav"));
        wav(&old);
        look(&mut l);
        l.played(&key(&old));
        std::fs::create_dir_all(d.join("two")).unwrap();
        std::fs::rename(&old, &new).unwrap();
        let gone = missing(vec![old.clone()], &l.folders);
        assert_eq!(gone.len(), 1);
        assert!(l.changed(Seen { missing: gone.clone(), wait: true, ..Default::default() }).is_empty());
        assert_eq!(l.tracks[&key(&old)].plays, 1, "not forgotten yet");
        let mut seen = Seen::default();
        seen.file(&new);
        l.changed(seen);
        assert_eq!(l.changed(Seen { missing: gone, ..Default::default() }), [(key(&old), key(&new))]);
        assert!(l.tracks.len() == 1 && l.tracks[&key(&new)].plays == 1);
        // two files alike: which one it is cannot be known, so nothing is guessed
        let again = d.join("two\\b\\Mira Holt - Slow Harbour.wav");
        wav(&again);
        wav(&d.join("two\\c\\Mira Holt - Slow Harbour.wav"));
        std::fs::remove_file(&new).unwrap();
        assert!(look(&mut l).is_empty() && l.tracks.len() == 2);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// "Remove" on a music folder takes its songs away, but not those the person kept, those of another folder, nor
    /// those of the queue (kept out of sight until the next launch).
    #[test]
    fn a_folder_removed_takes_its_songs_with_it() {
        let d = scratch("dropped");
        let mut l = Library { folders: vec![d.join("Music"), d.join("Music\\Inside")], ..Default::default() };
        let p = |n: &str| d.join("Music").join(n);
        for n in ["plain.wav", "liked.wav", "listed.wav", "queued.wav", "Inside\\other.wav"] {
            wav(&p(n));
        }
        look(&mut l);
        assert_eq!(l.tracks.len(), 5);
        l.played(&key(&p("plain.wav")));
        l.played(&key(&p("queued.wav")));
        l.tracks.get_mut(&key(&p("liked.wav"))).unwrap().liked = true;
        let id = l.new_playlist("Kept");
        l.playlist_mut(&id).unwrap().tracks = vec![key(&p("listed.wav"))];
        l.drop_folder(&d.join("Music"), &HashSet::from([key(&p("queued.wav"))]));
        let mut shown: Vec<String> = l.songs().iter().map(|t| t.title.clone()).collect();
        shown.sort();
        assert_eq!(shown, ["liked", "listed", "other"]);
        assert!(l.tracks.contains_key(&key(&p("queued.wav"))) && l.search("queued").is_empty() && l.recent.is_empty());
        // heard to its end in the queue: still not back
        l.played(&key(&p("queued.wav")));
        assert!(l.recent.is_empty());
        let f = d.join("library.json");
        l.save_to(&f);
        assert_eq!(Library::load_from(&f).tracks.len(), 3);
        // (a library not there yet begins with Windows' Music folder)
        assert_eq!(Library::load_from(&d.join("none.json")).folders, first_folders());
        // the last folder removed stays removed; and put back, its songs are back
        l.drop_folder(&d.join("Music\\Inside"), &HashSet::new());
        l.save_to(&f);
        let mut l = Library::load_from(&f);
        assert!(l.folders.is_empty() && l.tracks.len() == 2);
        l.folders.push(d.join("Music"));
        look(&mut l);
        assert_eq!(l.songs().len(), 5);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A radio or a mix is heard over several days: its songs not played yet are still known at the next launch; those
    /// only seen in a search are not.
    #[test]
    fn the_songs_of_the_queue_are_kept() {
        let d = scratch("queue");
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("library.json");
        let mut l = Library::default();
        for k in ["yt:next", "yt:mixed", "yt:seen"] {
            l.tracks.insert(k.into(), Track { key: k.into(), title: k.into(), yt: Some(k[3..].into()), ..Default::default() });
        }
        l.save_to(&f);
        let known = |queue: &str| {
            std::fs::write(d.join("queue.json"), queue).unwrap();
            let l = Library::load_from(&f);
            assert!(l.songs().is_empty() && l.search("yt").is_empty(), "never shown as the person's songs");
            let mut v: Vec<String> = l.tracks.into_keys().collect();
            v.sort();
            v
        };
        assert_eq!(known(r#"{"queue":["yt:next","yt:gone",3],"pos":0,"unshuffled":["yt:mixed","yt:next"]}"#), ["yt:mixed", "yt:next"]);
        assert_eq!(known(r#"{"queue":["yt:next"],"unshuffled":null}"#), ["yt:next"]);
        for damaged in ["", "[1]", r#"{"queue":["yt:ne"#, r#"{"queue":"yt:next"}"#] {
            assert!(known(damaged).is_empty(), "{damaged}");
        }
        std::fs::remove_file(d.join("queue.json")).unwrap();
        assert!(Library::load_from(&f).tracks.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A list opened (Plume's own export, another player's) never changes what is known of a song.
    #[test]
    fn a_list_does_not_rename_known_songs() {
        let mut l = Library::default();
        let t = Track {
            key: "yt:abcDEF12-_x".into(),
            title: "Slow - Harbour".into(),
            artist: "Mira Holt".into(),
            dur: 187.4,
            liked: true,
            added: 5,
            yt: Some("abcDEF12-_x".into()),
            ..Default::default()
        };
        l.upsert(t.clone());
        for said in ["abcDEF12-_x", "Harbour"] {
            assert_eq!(
                l.take_in(vec![Track { title: said.into(), artist: "Mira Holt - Slow".into(), dur: 187.0, liked: false, added: 0, ..t.clone() }]),
                [t.key.as_str()]
            );
            assert_eq!(l.tracks[&t.key], t);
        }
        // only seen in a search until now: kept from now on
        l.tracks.get_mut(&t.key).unwrap().added = 0;
        l.take_in(vec![t.clone()]);
        assert!(l.tracks[&t.key].added > 0);
        assert_eq!(l.take_in(vec![Track { key: "yt:new00000001".into(), title: "New".into(), ..Default::default() }]), ["yt:new00000001"]);
    }

    /// A file only online (OneDrive) is known by its name, never opened; once here, by its tags. What is known stays.
    #[test]
    fn a_file_only_online_is_not_opened() {
        use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_OFFLINE, SetFileAttributesW};
        let d = scratch("online");
        let mut l = Library { folders: vec![d.clone()], ..Default::default() };
        let (p, q) = (d.join("Mira Holt - Slow Harbour.wav"), d.join("notes.txt"));
        wav(&p);
        std::fs::write(&q, b"x").unwrap();
        let set = |a| unsafe { SetFileAttributesW(&windows::core::HSTRING::from(p.as_path()), a).unwrap() };
        set(FILE_ATTRIBUTE_OFFLINE);
        look(&mut l);
        let t = l.tracks[&key(&p)].clone();
        assert_eq!((t.title.as_str(), t.artist.as_str(), t.dur, l.tracks.len()), ("Slow Harbour", "Mira Holt", 0.0, 1));
        assert_eq!(peek_file(&p).map(|t| t.dur), Some(0.0));
        set(FILE_ATTRIBUTE_NORMAL);
        look(&mut l);
        let here = l.tracks[&key(&p)].clone();
        assert!(here.dur > 0.0 && here.added == t.added);
        set(FILE_ATTRIBUTE_OFFLINE);
        l.dirty = false;
        look(&mut l);
        assert!(l.tracks[&key(&p)] == here && !l.dirty);
        set(FILE_ATTRIBUTE_NORMAL);
        let _ = std::fs::remove_dir_all(&d);
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-music-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn one_song() -> Library {
        let mut l = Library::default();
        l.upsert(Track { key: "yt:abcdefghijk".into(), title: "Paper Comet".into(), artist: "Lou Gravel".into(), added: 5, ..Default::default() });
        l.new_playlist("Kept");
        l
    }

    /// A library.json that cannot be parsed is set aside, never written over (audit #2).
    #[test]
    fn a_broken_library_is_kept_aside() {
        let d = scratch("broken");
        let path = d.join("library.json");
        // a library cut short (the PC stopped, a disk error): it is not JSON any more
        let full = serde_json::to_vec(&one_song()).unwrap();
        let cut = &full[..full.len() / 2];
        std::fs::write(&path, cut).unwrap();
        let mut lib = Library::load_from(&path);
        assert!(lib.tracks.is_empty());
        lib.upsert(Track { key: "f:C:\\x.mp3".into(), title: "New".into(), ..Default::default() });
        lib.save_to(&path);
        let aside: Vec<PathBuf> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()).filter(|p| p != &path).collect();
        assert_eq!(aside.len(), 1, "the broken file is kept next to it: {aside:?}");
        assert_eq!(std::fs::read(&aside[0]).unwrap(), cut, "kept as it was");
        assert!(aside[0].file_name().unwrap().to_string_lossy().starts_with("library.broken-"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Songs of a Jam only known by their name, kept by an older version: they are not taken for those of the next Jam.
    #[test]
    fn songs_only_named_in_a_jam_are_not_kept() {
        let d = scratch("jam-names");
        let path = d.join("library.json");
        let mut lib = one_song();
        lib.upsert(Track { key: "jam:s1".into(), title: "Theirs".into(), artist: "A".into(), liked: true, added: 5, ..Default::default() });
        lib.playlists[0].tracks = vec!["jam:s1".into(), "yt:abcdefghijk".into(), "jam:s2".into()];
        lib.recent = vec!["jam:s1".into(), "yt:abcdefghijk".into()];
        lib.save_to(&path);
        let lib = Library::load_from(&path);
        assert_eq!(lib.tracks.keys().collect::<Vec<_>>(), ["yt:abcdefghijk"]);
        assert_eq!(lib.playlists[0].tracks, ["yt:abcdefghijk"]);
        assert_eq!(lib.recent, ["yt:abcdefghijk"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A library that could not be written stays to be saved: the next save tries again.
    #[test]
    fn a_save_that_did_not_land_is_tried_again() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = scratch("unsaved");
        let path = d.join("library.json");
        let mut lib = one_song();
        lib.save_to(&path);
        assert!(!lib.dirty);
        lib.new_playlist("Later");
        assert!(lib.dirty);
        // another program holds the file, without sharing its deletion: the rename over it is refused
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        lib.save_to(&path);
        assert!(lib.dirty, "not written: still to be saved");
        drop(held);
        lib.save_to(&path);
        assert!(!lib.dirty);
        assert_eq!(Library::load_from(&path).playlists.len(), 2);
        assert!(!d.join("library.tmp").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A library.json another program holds (a backup, an antivirus) is never replaced by an empty library.
    #[test]
    fn a_library_held_by_another_program_is_not_written_over() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = scratch("held");
        let path = d.join("library.json");
        let full = serde_json::to_vec(&one_song()).unwrap();
        std::fs::write(&path, &full).unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        let mut lib = Library::load_from(&path);
        assert!(lib.tracks.is_empty());
        lib.upsert(Track { key: "f:C:\\y.mp3".into(), title: "New".into(), ..Default::default() });
        lib.dirty = true;
        lib.save_to(&path);
        // (the other program lets go; the app saves again later in the session)
        drop(held);
        lib.save_to(&path);
        assert_eq!(String::from_utf8_lossy(&std::fs::read(&path).unwrap()), String::from_utf8_lossy(&full), "the person's library is still there, untouched");
        // read once it is free again: as it was
        assert_eq!(Library::load_from(&path).tracks.len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Every album of an imported playlist has the same date: they must still come in the same order each time (the page
    /// asks at every repaint, so at every move of the mouse).
    #[test]
    fn lists_keep_their_order() {
        let mut l = Library::default();
        for i in 0..60 {
            let key = format!("yt:{i}");
            l.upsert(Track {
                key: key.clone(),
                title: format!("Song {}", i % 7),
                artist: format!("Band {}", i % 20),
                album: format!("Album {}", i % 30),
                added: 5,
                liked: true,
                ..Default::default()
            });
        }
        let (albums, liked, artists, songs) = (l.albums(), l.liked(), l.artists(), l.songs().iter().map(|t| t.key.clone()).collect::<Vec<_>>());
        assert!(albums.len() >= 30);
        for _ in 0..20 {
            assert_eq!(l.albums(), albums);
            // the same songs in another map (another run of the app)
            let again = Library { tracks: l.tracks.iter().map(|(k, t)| (k.clone(), t.clone())).collect(), ..Default::default() };
            assert_eq!(again.albums(), albums);
            assert_eq!(again.liked(), liked);
            assert_eq!(again.artists(), artists);
            assert_eq!(again.songs().iter().map(|t| t.key.clone()).collect::<Vec<_>>(), songs);
        }
    }

    /// Songs brought from an account take their real keys: their places, their hearts and their names stay.
    #[test]
    fn songs_found_take_their_real_key() {
        let mut l = Library::default();
        let t = |key: &str, title: &str| Track { key: key.into(), title: title.into(), artist: "Ana".into(), added: 10, ..Default::default() };
        for k in ["in:1", "in:2", "in:3"] {
            l.upsert(Track { liked: k != "in:3", cover: Some("https://c".into()), ..t(k, &format!("Song {k}")) });
        }
        l.upsert(Track { yt: Some("b".into()), plays: 4, ..t("yt:b", "Known") });
        let id = l.new_playlist("Mix");
        l.playlist_mut(&id).unwrap().tracks = ["in:3", "in:1", "yt:b", "in:2"].map(String::from).into();
        let got = |id: &str| Track { yt: Some(id.into()), cover: Some("https://other".into()), dur: 200.0, ..t(&format!("yt:{id}"), "As YouTube says") };
        let moved = l.found(vec![("in:1".into(), got("a")), ("in:2".into(), got("b")), ("in:9".into(), got("z"))]);
        assert_eq!(moved, [("in:1".to_string(), "yt:a".to_string()), ("in:2".to_string(), "yt:b".to_string())]);
        assert_eq!(l.playlists[0].tracks, ["in:3", "yt:a", "yt:b"]);
        let a = &l.tracks["yt:a"];
        assert_eq!((a.title.as_str(), a.cover.as_deref(), a.dur, a.liked, a.playable()), ("Song in:1", Some("https://c"), 200.0, true, true));
        let b = &l.tracks["yt:b"];
        assert_eq!((b.title.as_str(), b.plays, b.liked), ("Known", 4, true));
        assert!(!l.tracks.contains_key("in:1") && l.tracks.contains_key("in:3") && !l.tracks.contains_key("yt:z"));
    }

    #[test]
    fn upsert_keeps_user_data() {
        let mut l = Library::default();
        l.upsert(Track { key: "yt:a".into(), title: "A".into(), ..Default::default() });
        l.tracks.get_mut("yt:a").unwrap().liked = true;
        l.upsert(Track { key: "yt:a".into(), artist: "B".into(), ..Default::default() });
        let t = &l.tracks["yt:a"];
        assert!(t.liked && t.title == "A" && t.artist == "B");
        assert_eq!(l.liked(), vec!["yt:a".to_string()]);
    }

    #[test]
    fn swap_keeps_order_likes_and_plays() {
        let mut l = Library::default();
        for (k, liked, plays) in [("yt:a", false, 1), ("yt:clean", true, 7), ("yt:c", false, 0)] {
            l.upsert(Track { key: k.into(), title: k.into(), added: 100, ..Default::default() });
            let t = l.tracks.get_mut(k).unwrap();
            t.liked = liked;
            t.plays = plays;
            t.last = 50;
        }
        let id = l.new_playlist("Mix");
        l.playlist_mut(&id).unwrap().tracks = vec!["yt:a".into(), "yt:clean".into(), "yt:c".into(), "yt:clean".into()];
        let before_tracks = l.playlist(&id).unwrap().tracks.clone();
        assert!(l.swap("yt:clean", Track { key: "yt:dirty".into(), title: "Dirty".into(), explicit: true, ..Default::default() }));
        let p = &l.playlist(&id).unwrap().tracks;
        assert_eq!(p, &["yt:a", "yt:dirty", "yt:c", "yt:dirty"]);
        let (n, o) = (&l.tracks["yt:dirty"], &l.tracks["yt:clean"]);
        assert!(n.liked && n.plays == 7 && n.explicit && n.added == 100 && !o.liked);
        assert_eq!(l.liked(), vec!["yt:dirty".to_string()]);
        // nothing replaced by itself or by nothing
        assert!(!l.swap("yt:a", Track { key: "yt:a".into(), ..Default::default() }));
        assert!(!l.swap("yt:none", Track { key: "yt:x".into(), ..Default::default() }));
        // undo: as it was
        assert_eq!(l.undo_swaps(), 1);
        assert_eq!(l.playlist(&id).unwrap().tracks, before_tracks);
        assert!(l.tracks["yt:clean"].liked && !l.tracks["yt:dirty"].liked && l.tracks["yt:dirty"].plays == 0);
        assert!(l.swaps.is_empty());
    }

    /// An artist whose own name holds a comma or an "&" ("Tyler, The Creator", "Earth, Wind & Fire") is one artist in
    /// the library's Artists, under that whole name: the name its artist page looks for (a card "Tyler" led to a page
    /// without its songs).
    #[test]
    fn an_artist_whose_name_holds_a_comma() {
        crate::artist::learn("yt:libpk000001", vec![("Paper, The Kettle".into(), "UCpk".into()), ("Lou Gravel".into(), "UClg".into())]);
        crate::artist::learn("yt:libpk000002", vec![("Paper, The Kettle".into(), "UCpk".into())]);
        let mut l = Library::default();
        for (k, artist) in [
            ("yt:libpk000001", "Paper, The Kettle, Lou Gravel"),
            ("yt:libpk000002", "Paper, The Kettle"),
            ("f:C:\\m\\x.mp3", "Mina Volt & Dee Ombre"),
            ("f:C:\\m\\y.mp3", "Mina Volt"),
        ] {
            l.upsert(Track { key: k.into(), title: "Hum".into(), artist: artist.into(), liked: true, ..Default::default() });
        }
        assert_eq!(l.artists(), [("Mina Volt".to_string(), 2), ("Paper, The Kettle".to_string(), 2)]);
        // the same name the artist page asks for
        assert_eq!(crate::artist::names("Paper, The Kettle, Lou Gravel", "yt:libpk000001")[0], "Paper, The Kettle");
    }

    /// A music folder that is not there at launch (a USB drive unplugged, a network share away) is away, not emptied:
    /// its songs stay with their plays, dates and file (the scan at every launch used to forget them, and they came back
    /// later as new songs, never played). A file gone from a folder that is there is forgotten, as before.
    #[test]
    fn songs_of_a_folder_that_is_away_are_kept() {
        let d = scratch("away");
        let here = d.join("here");
        std::fs::create_dir_all(&here).unwrap();
        let away = d.join("unplugged");
        // a drive letter that is not on this PC
        let no_drive = (b'D'..=b'Z').rev().map(|c| PathBuf::from(format!("{}:\\", c as char))).find(|p| !p.exists()).expect("a free drive letter");
        let mut l = Library { folders: vec![here.clone(), away.clone(), no_drive.join("Music")], ..Default::default() };
        let song = |p: PathBuf| Track { key: format!("f:{}", p.display()), title: "Hum".into(), path: Some(p), added: 100, plays: 7, ..Default::default() };
        for p in [away.join("Band").join("a.mp3"), no_drive.join("Music").join("b.mp3"), no_drive.join("Elsewhere").join("c.mp3"), here.join("gone.mp3")] {
            l.upsert(song(p));
        }
        let away_too = missing(l.files(), &l.folders);
        l.changed(Seen { missing: away_too, ..Default::default() });
        assert_eq!(l.tracks.len(), 3, "{:?}", l.tracks.keys().collect::<Vec<_>>());
        assert!(!l.tracks.contains_key(&format!("f:{}", here.join("gone.mp3").display())), "gone from a folder that is there: forgotten");
        for t in l.tracks.values() {
            assert!(t.path.is_some() && t.plays == 7 && t.added == 100, "{t:?}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Songs replaced by their other version are put back even when the playlist changed since (a song moved, one added
    /// above it, one removed): "Songs put back" must be true.
    #[test]
    fn versions_are_put_back_after_the_playlist_changed() {
        let mut l = Library::default();
        for k in ["yt:a", "yt:b", "yt:clean", "yt:c", "yt:d"] {
            l.upsert(Track { key: k.into(), title: k.into(), added: 100, ..Default::default() });
        }
        let id = l.new_playlist("Mix");
        l.playlist_mut(&id).unwrap().tracks = vec!["yt:a".into(), "yt:clean".into(), "yt:b".into(), "yt:clean".into()];
        let other = l.new_playlist("Other");
        l.playlist_mut(&other).unwrap().tracks = vec!["yt:c".into(), "yt:clean".into()];
        assert!(l.swap("yt:clean", Track { key: "yt:dirty".into(), title: "Dirty".into(), explicit: true, ..Default::default() }));
        // days later: the first one moved to the top, a song added above the other; in "Other", the song before removed
        l.playlist_mut(&id).unwrap().tracks = vec!["yt:dirty".into(), "yt:d".into(), "yt:a".into(), "yt:b".into(), "yt:dirty".into()];
        l.playlist_mut(&other).unwrap().tracks = vec!["yt:dirty".into()];
        assert_eq!(l.undo_swaps(), 1);
        assert_eq!(l.playlist(&id).unwrap().tracks, ["yt:clean", "yt:d", "yt:a", "yt:b", "yt:clean"]);
        assert_eq!(l.playlist(&other).unwrap().tracks, ["yt:clean"]);
        // a place the person emptied since (the song removed from the playlist) stays empty
        let mut l2 = Library::default();
        for k in ["yt:a", "yt:clean"] {
            l2.upsert(Track { key: k.into(), title: k.into(), ..Default::default() });
        }
        let p = l2.new_playlist("P");
        l2.playlist_mut(&p).unwrap().tracks = vec!["yt:clean".into(), "yt:a".into()];
        assert!(l2.swap("yt:clean", Track { key: "yt:dirty".into(), title: "Dirty".into(), ..Default::default() }));
        l2.playlist_mut(&p).unwrap().tracks = vec!["yt:a".into()];
        l2.undo_swaps();
        assert_eq!(l2.playlist(&p).unwrap().tracks, ["yt:a"]);
    }

    #[test]
    fn helpers() {
        assert_eq!(clock(187.4), "3:07");
        assert_eq!(clock(3723.0), "1:02:03");
        assert_eq!(safe_name("AC/DC: Back?"), "AC_DC_ Back_");
        let mut l = Library::default();
        l.upsert(Track { key: "f:x".into(), title: "Blinding Lights".into(), artist: "The Weeknd".into(), ..Default::default() });
        assert_eq!(l.search("weeknd light"), vec!["f:x".to_string()]);
        assert!(l.search("drake").is_empty());
    }
}
