//! The library: every song Plume Music knows (files on this PC, YouTube Music songs, SoundCloud tracks), the
//! playlists, likes and play counts. Kept in %LOCALAPPDATA%\Plume\Music\library.json (PLUME_MUSIC_DIR for tests).

use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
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
    /// "f:<path>", "yt:<video id>" or "sc:<page url>".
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
    pub explicit: bool,
    /// When its other version (explicit or clean) was last looked for (0: never).
    pub checked: u64,
}

impl Track {
    /// Something to play (a file, or a source yt-dlp can fetch).
    pub fn playable(&self) -> bool {
        self.path.as_ref().is_some_and(|p| p.is_file()) || self.yt.is_some() || self.url.is_some()
    }
    /// This file says nothing the song does not have already.
    fn says(&self, f: &Track) -> bool {
        self.path == f.path
            && (&self.title, &self.artist, &self.album, self.year, self.no) == (&f.title, &f.artist, &f.album, f.year, f.no)
            && self.dur == f.dur
            && self.gain == f.gain
    }
    pub fn local(&self) -> bool {
        self.path.as_ref().is_some_and(|p| p.is_file())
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
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub tracks: HashMap<String, Track>,
    pub playlists: Vec<Playlist>,
    /// Folders scanned for music files.
    pub folders: Vec<PathBuf>,
    /// Recently played keys, newest first.
    pub recent: Vec<String>,
    /// Recent searches.
    pub searches: Vec<String>,
    /// Songs replaced by their other version (explicit or clean), to undo it.
    pub swaps: Vec<Swap>,
    #[serde(skip)]
    pub dirty: bool,
    /// library.json was there but could not be read (another program held it): this session never writes over it.
    #[serde(skip)]
    pub frozen: bool,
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
        let mut lib = lib.unwrap_or_default();
        lib.frozen = !may_write;
        // songs only seen in a search or an autoplay last time, never kept: forgotten
        let keep: std::collections::HashSet<String> = lib
            .playlists
            .iter()
            .flat_map(|p| p.tracks.iter().cloned())
            .chain(lib.recent.iter().cloned())
            .chain(lib.swaps.iter().flat_map(|s| [s.old.clone(), s.new.clone()]))
            .collect();
        lib.tracks.retain(|k, t| t.added != 0 || t.plays > 0 || t.liked || t.local() || keep.contains(k));
        if lib.folders.is_empty() && std::env::var_os("PLUME_MUSIC_DIR").is_none() {
            lib.folders.push(music_folder());
        }
        lib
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
                }
                if !t.title.is_empty() {
                    old.title = t.title;
                }
                if !t.artist.is_empty() {
                    old.artist = t.artist;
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
            t.plays += 1;
            t.last = now();
        }
        self.recent.retain(|k| k != key);
        self.recent.insert(0, key.to_string());
        self.recent.truncate(200);
        self.dirty = true;
    }

    /// Songs of the library view: files and downloads, liked songs, and songs saved to a playlist.
    pub fn songs(&self) -> Vec<&Track> {
        // (the songs of every playlist at once: each song used to look through every playlist, songs × playlist songs)
        let listed: HashSet<&str> = self.playlists.iter().flat_map(|p| p.tracks.iter().map(String::as_str)).collect();
        let mut v: Vec<&Track> = self.tracks.values().filter(|t| t.liked || listed.contains(t.key.as_str()) || t.local()).collect();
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

    fn in_playlist(&self, key: &str) -> bool {
        self.playlists.iter().any(|p| p.tracks.iter().any(|k| k == key))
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
            .filter(|t| t.added != 0 || t.plays > 0 || t.liked || t.local())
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

    /// Songs read from files or links: added, or the ones already known by the same file (however its path is written).
    pub fn take_in(&mut self, tracks: Vec<Track>) -> Vec<String> {
        let low = |p: &Path| p.to_string_lossy().to_lowercase();
        let known: HashMap<String, String> = self.tracks.values().filter_map(|t| Some((low(t.path.as_ref()?), t.key.clone()))).collect();
        tracks
            .into_iter()
            .map(|t| match t.path.as_ref().and_then(|p| known.get(&low(p))) {
                Some(k) => k.clone(),
                None => self.upsert(t),
            })
            .collect()
    }

    /// What a watched folder told: songs `found` (new or changed files), places `gone` (files or folders; a folder
    /// looked at again is there too). A file moved or renamed keeps its likes, its plays and its places in the
    /// playlists. Returns the keys that changed, old then new.
    pub fn changed(&mut self, found: Vec<Track>, gone: &[PathBuf]) -> Vec<(String, String)> {
        let lost: Vec<String> = if gone.is_empty() {
            Vec::new()
        } else {
            self.tracks
                .values()
                .filter(|t| t.key.starts_with("f:") && t.path.as_ref().is_some_and(|p| gone.iter().any(|g| p.starts_with(g)) && !p.is_file()))
                .map(|t| t.key.clone())
                .collect()
        };
        let mut moved = Vec::new();
        for t in found {
            let same = |o: &Track| {
                (&o.title, &o.artist, &o.album, o.no) == (&t.title, &t.artist, &t.album, t.no) && !o.artist.is_empty() && (o.dur - t.dur).abs() < 0.05
            };
            // (one song, and only one, is like this one: it is that file, elsewhere)
            let mut like = lost.iter().filter(|k| self.tracks.get(*k).is_some_and(same));
            if !self.tracks.contains_key(&t.key)
                && t.key.starts_with("f:")
                && let (Some(old), None) = (like.next(), like.next())
                && let Some(mut o) = self.tracks.remove(old)
            {
                o.key.clone_from(&t.key);
                o.path.clone_from(&t.path);
                moved.push((old.clone(), t.key.clone()));
                let keys = self.playlists.iter_mut().flat_map(|p| p.tracks.iter_mut()).chain(self.recent.iter_mut());
                for k in keys.chain(self.swaps.iter_mut().flat_map(|s| [&mut s.old, &mut s.new])).filter(|k| *k == old) {
                    k.clone_from(&t.key);
                }
                self.tracks.insert(t.key.clone(), o);
                self.dirty = true;
            }
            // (nothing new in it: nothing to write)
            if self.tracks.get(&t.key).is_none_or(|o| !o.says(&t)) {
                self.retag(t, false);
            }
        }
        if !gone.is_empty() {
            let had: Vec<(String, bool)> = lost.iter().map(|k| (k.clone(), self.tracks.contains_key(k))).collect();
            self.forget_missing();
            self.dirty |= had.iter().any(|(_, there)| *there);
        }
        moved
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

    /// Files that disappeared: the song stays (with its YouTube source if it has one) but loses its file. A file whose
    /// music folder, or whose drive or network share, is not there now (a USB drive unplugged) is away, not gone: its
    /// song stays as it is, plays and dates with it, and plays again once the drive is back.
    pub fn forget_missing(&mut self) {
        let missing: Vec<&PathBuf> = self.folders.iter().filter(|f| !f.is_dir()).collect();
        let mut roots: HashMap<PathBuf, bool> = HashMap::new();
        let mut away = |p: &Path| {
            let root: PathBuf = p.components().take_while(|c| matches!(c, std::path::Component::Prefix(_) | std::path::Component::RootDir)).collect();
            missing.iter().any(|f| p.starts_with(f)) || (!root.as_os_str().is_empty() && !*roots.entry(root).or_insert_with_key(|r| r.exists()))
        };
        let mut gone = Vec::new();
        for t in self.tracks.values_mut() {
            if t.path.as_ref().is_some_and(|p| !p.is_file() && !away(p)) {
                t.path = None;
                if !t.playable() && !t.liked {
                    gone.push(t.key.clone());
                }
            }
        }
        for k in gone {
            if !self.in_playlist(&k) {
                self.tracks.remove(&k);
            }
        }
    }
}

/// Reads a music file's tags (lofty). None: not audio, or unreadable.
pub fn read_file(path: &Path) -> Option<Track> {
    use lofty::{file::AudioFile, file::TaggedFileExt, prelude::Accessor, tag::ItemKey};
    let ext = path.extension()?.to_str()?.to_lowercase();
    if !AUDIO_EXT.contains(&ext.as_str()) {
        return None;
    }
    let f = lofty::read_from_path(path).ok()?;
    let dur = f.properties().duration().as_secs_f64();
    let tag = f.primary_tag().or_else(|| f.first_tag());
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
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
    if t.title.is_empty() {
        // "Artist - Title.mp3"
        match stem.split_once(" - ") {
            Some((a, b)) if t.artist.is_empty() => {
                t.artist = a.trim().to_string();
                t.title = b.trim().to_string();
            }
            _ => t.title = stem,
        }
    }
    Some(t)
}

/// The YouTube video a downloaded file came from, as Plume Music writes it in the file's comment ("plume:yt:<id>").
/// Only a real video id: anything else in a comment is not trusted.
pub fn yt_from_comment(c: &str) -> Option<String> {
    c.strip_prefix("plume:yt:").map(|s| s.trim().to_string()).filter(|id| crate::community::yt_id_ok(id))
}

/// Every music file under these folders (not following links, at most 20 levels deep).
pub fn scan(folders: &[PathBuf], mut each: impl FnMut(Track)) {
    fn walk(dir: &Path, depth: u32, each: &mut dyn FnMut(Track)) {
        if depth > 20 {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            let p = e.path();
            if ft.is_dir() {
                walk(&p, depth + 1, each);
            } else if ft.is_file()
                && let Some(t) = read_file(&p)
            {
                each(t);
            }
        }
    }
    for f in folders {
        walk(f, 0, &mut each);
    }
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
        assert!(l.changed(vec![song("a.mp3", "One"), song("b.mp3", "Two"), song("c.mp3", "Three")], &[]).is_empty());
        l.played(&song("a.mp3", "").key);
        l.tracks.get_mut(&song("a.mp3", "").key).unwrap().liked = true;
        let p = l.new_playlist("Kept");
        l.playlist_mut(&p).unwrap().tracks = vec![song("a.mp3", "").key, song("b.mp3", "").key];
        // moved: the same song elsewhere
        std::fs::create_dir(d.join("sub")).unwrap();
        std::fs::rename(d.join("a.mp3"), d.join("sub\\a.mp3")).unwrap();
        let moved = l.changed(vec![song("sub\\a.mp3", "One")], &[d.join("a.mp3")]);
        let new = song("sub\\a.mp3", "").key;
        assert_eq!(moved, vec![(song("a.mp3", "").key, new.clone())]);
        let t = &l.tracks[&new];
        assert!(t.liked && t.plays == 1 && t.path == Some(d.join("sub\\a.mp3")) && l.tracks.len() == 3);
        assert_eq!((l.recent.clone(), l.playlist(&p).unwrap().tracks[0].clone()), (vec![new.clone()], new));
        // told again, nothing new: nothing written
        l.dirty = false;
        l.changed(vec![song("b.mp3", "Two")], &[]);
        assert!(!l.dirty);
        // its loudness stays known while its sound is the same
        let b = song("b.mp3", "").key;
        l.tracks.get_mut(&b).unwrap().level = Some(-4.0);
        l.changed(vec![Track { year: 2019, ..song("b.mp3", "Two") }], &[]);
        assert_eq!(l.tracks[&b].level, Some(-4.0));
        l.changed(vec![Track { dur: l.tracks[&b].dur + 9.0, ..song("b.mp3", "Two") }], &[]);
        assert_eq!(l.tracks[&b].level, None);
        // changed by another program, a field emptied
        l.changed(vec![Track { artist: String::new(), year: 2020, ..song("b.mp3", "Two again") }], &[]);
        let t = &l.tracks[&song("b.mp3", "").key];
        assert!(l.dirty && t.title == "Two again" && t.artist.is_empty() && t.year == 2020);
        // deleted: out of the library, unless a playlist has it
        for n in ["b.mp3", "c.mp3"] {
            std::fs::remove_file(d.join(n)).unwrap();
        }
        l.changed(vec![], &[d.join("b.mp3"), d.join("c.mp3")]);
        assert!(l.tracks.contains_key(&song("b.mp3", "").key) && !l.tracks.contains_key(&song("c.mp3", "").key));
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
        l.forget_missing();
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
