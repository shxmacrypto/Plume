//! Putting in the library what was brought. A song that is known already (the same title and first artist) is used as
//! it is, a file of the person included; another one enters at once under a passing key, `in:<...>`, shown and in its
//! place, and `find` gives it its real key once it is found on YouTube Music. Nothing here removes or reorders what
//! the person has: only what is new is added.

use super::{
    Brought, List, Saved, Song,
    store::{Account, Disk, KeptList, Store, Want},
};
use crate::{
    artist::norm,
    library::{Library, Track},
    yt::fnv,
};
use std::collections::{HashMap, HashSet};

/// How a song not found yet begins its key.
pub const PASSING: &str = "in:";
/// What stands for the title of a video whose name is not known yet.
pub const UNNAMED: &str = "youtu.be/";

/// The same song for two services: its title and its first artist, letters and digits only.
pub fn ident(title: &str, artist: &str) -> u64 {
    let first = artist.split([',', ';', '&']).next().unwrap_or("");
    let n = |s: &str| {
        let n = norm(s);
        // (a title of signs alone, "???", is still a title)
        if n.is_empty() { s.trim().to_lowercase() } else { n }
    };
    fnv(&format!("{}\u{1}{}", n(title), n(first)))
}

/// Still to be looked for: no sound yet, or a video without its name.
pub fn waiting(t: &Track) -> bool {
    t.key.starts_with(PASSING) && !t.playable() || t.title.starts_with(UNNAMED)
}

/// The songs of the library by what they are.
pub struct Index(HashMap<u64, String>);

impl Index {
    pub fn of(lib: &Library) -> Index {
        let mut by: HashMap<u64, (u8, String)> = HashMap::with_capacity(lib.tracks.len());
        for t in lib.tracks.values().filter(|t| !t.title.is_empty() && !t.artist.is_empty() && !crate::jam::bridge::only_named(&t.key) && !t.left()) {
            // (of two, the one the person has most to do with; the same choice at each call)
            let worth = t.path.is_some() as u8 * 8 + t.liked as u8 * 4 + (t.added != 0) as u8 * 2 + t.playable() as u8;
            let e = by.entry(ident(&t.title, &t.artist)).or_insert_with(|| (worth, t.key.clone()));
            if worth > e.0 || worth == e.0 && t.key < e.1 {
                *e = (worth, t.key.clone());
            }
        }
        Index(by.into_iter().map(|(k, (_, v))| (k, v)).collect())
    }
    /// The key of this song: the library's, or the one it would enter with.
    pub fn key_of(&self, title: &str, artist: &str) -> String {
        let id = ident(title, artist);
        self.0.get(&id).cloned().unwrap_or_else(|| format!("{PASSING}{id:016x}"))
    }
}

/// One song in the library; its key. `at`: its date when the service does not say.
pub fn song(lib: &mut Library, ix: &mut Index, wants: &mut HashMap<String, Want>, s: &Song, at: u64) -> String {
    let id = ident(&s.title, &s.artist);
    let added = if s.added > 0 { s.added } else { at };
    let known = match &s.yt {
        Some(y) => Some(format!("yt:{y}")).filter(|k| lib.tracks.contains_key(k)),
        None => ix.0.get(&id).filter(|k| lib.tracks.contains_key(*k)).cloned(),
    };
    if let Some(k) = known {
        if let Some(t) = lib.tracks.get_mut(&k).filter(|t| t.added == 0) {
            t.added = added;
            lib.dirty = true;
        }
        return k;
    }
    let key = s.yt.as_ref().map_or_else(|| format!("{PASSING}{id:016x}"), |y| format!("yt:{y}"));
    let named = !s.title.is_empty();
    let t = Track {
        key: key.clone(),
        title: if named { s.title.clone() } else { format!("{UNNAMED}{}", s.yt.as_deref().unwrap_or("")) },
        artist: s.artist.clone(),
        album: s.album.clone(),
        dur: s.dur,
        yt: s.yt.clone(),
        cover: s.cover.clone(),
        added,
        explicit: s.explicit,
        ..Default::default()
    };
    if waiting(&t) {
        wants.insert(key.clone(), Want { isrc: s.isrc.clone(), ..Default::default() });
    }
    if named {
        ix.0.insert(id, key.clone());
    }
    lib.tracks.insert(key.clone(), t);
    lib.dirty = true;
    key
}

fn like(lib: &mut Library, k: &str) -> bool {
    let Some(t) = lib.tracks.get_mut(k).filter(|t| !t.liked) else { return false };
    t.liked = true;
    lib.dirty = true;
    true
}

/// Liked songs of an account, the newest first (`from`: how many came before them). Those already brought once are
/// left as they are: the person may have taken the heart off. Returns how many are new.
pub fn liked(lib: &mut Library, ix: &mut Index, acc: &mut Account, wants: &mut HashMap<String, Want>, songs: &[Song], now: u64) -> usize {
    let mut new = 0;
    for s in songs {
        if !acc.seen.insert(ident(&s.title, &s.artist)) {
            continue;
        }
        // (without a date: in the order they came)
        let at = now.saturating_sub(acc.seen.len() as u64);
        let k = song(lib, ix, wants, s, at);
        if like(lib, &k) {
            acc.liked.insert(k);
            new += 1;
        }
    }
    new
}

/// The songs at the end of a playlist, those it does not have.
fn append(lib: &mut Library, id: &str, keys: Vec<String>) -> usize {
    let Some(p) = lib.playlist_mut(id) else { return 0 };
    let mut have: HashSet<String> = p.tracks.iter().cloned().collect();
    let before = p.tracks.len();
    p.tracks.extend(keys.into_iter().filter(|k| have.insert(k.clone())));
    p.tracks.len() - before
}

/// A playlist of an account. `link`: its address at the service. A playlist the person deleted here stays deleted.
#[allow(clippy::too_many_arguments)]
pub fn list(
    lib: &mut Library,
    ix: &mut Index,
    acc: &mut Account,
    wants: &mut HashMap<String, Want>,
    l: &List,
    stamp: &str,
    link: Option<String>,
    now: u64,
) -> usize {
    let same = |s: &Option<String>| matches!((s, &link), (Some(a), Some(b)) if crate::import::same_source(a, b));
    if !acc.lists.contains_key(&l.id) {
        // (imported by its link before: that one goes on)
        let old = lib.playlists.iter().find(|p| p.smart.is_none() && same(&p.source)).map(|p| p.id.clone());
        let was = old.is_some();
        let id = old.unwrap_or_else(|| new_list(lib, l, link.clone()));
        acc.lists.insert(l.id.clone(), KeptList { id, was, ..Default::default() });
    }
    let Some(kept) = acc.lists.get_mut(&l.id) else { return 0 };
    kept.stamp = stamp.into();
    if lib.playlist(&kept.id).is_none() {
        return 0;
    }
    let mut keys = Vec::new();
    for (i, s) in l.songs.iter().enumerate() {
        let id = if s.title.is_empty() { fnv(s.yt.as_deref().unwrap_or("")) } else { ident(&s.title, &s.artist) };
        if kept.seen.insert(id) {
            keys.push(song(lib, ix, wants, s, now.saturating_sub(i as u64)));
        }
    }
    append(lib, &kept.id, keys)
}

fn new_list(lib: &mut Library, l: &List, link: Option<String>) -> String {
    let id = lib.new_playlist(if l.name.is_empty() { "…" } else { &l.name });
    if let Some(p) = lib.playlist_mut(&id) {
        (p.desc, p.cover, p.source) = (l.desc.clone(), l.cover.clone(), link);
    }
    id
}

/// Saved albums or followed artists, those not kept yet.
pub fn saved(kept: &mut Vec<Saved>, new: Vec<Saved>, from: &str) -> usize {
    let id = |s: &Saved| (s.title.to_lowercase(), s.artist.to_lowercase());
    let mut have: HashSet<_> = kept.iter().map(id).collect();
    let before = kept.len();
    kept.extend(new.into_iter().filter(|s| have.insert(id(s))).map(|s| Saved { from: from.into(), ..s }).take(100_000usize.saturating_sub(before)));
    kept.len() - before
}

/// What the person left ticked of a file.
#[derive(Clone, Debug, Default)]
pub struct Picks {
    pub liked: bool,
    /// The songs of the library that are nowhere else: they make a playlist of this name.
    pub library: Option<String>,
    /// One per playlist.
    pub lists: Vec<bool>,
    pub albums: bool,
    pub artists: bool,
}

/// What a file holds, in the library. Brought again (a newer export), each playlist goes on in the same one here.
/// Returns how many songs came in and how many playlists.
pub fn file(lib: &mut Library, st: &mut Disk, b: &Brought, picks: &Picks, now: u64) -> (usize, usize) {
    let mut ix = Index::of(lib);
    let (mut songs, mut lists) = (0, 0);
    if picks.liked {
        for (i, s) in b.liked.iter().enumerate() {
            let k = song(lib, &mut ix, &mut st.wants, s, now.saturating_sub(i as u64));
            songs += like(lib, &k) as usize;
        }
    }
    let rest = picks.library.as_ref().filter(|_| !b.library.is_empty()).map(|name| List { name: name.clone(), songs: b.library.clone(), ..Default::default() });
    for l in b.lists.iter().zip(&picks.lists).filter(|(_, on)| **on).map(|(l, _)| l).chain(&rest) {
        let id = format!("{}\u{1}{}", b.from, l.name.to_lowercase());
        let kept = st.files.get(&id).filter(|p| lib.playlist(p).is_some()).cloned();
        let here = kept.unwrap_or_else(|| new_list(lib, l, None));
        st.files.insert(id, here.clone());
        let keys = l.songs.iter().enumerate().map(|(i, s)| song(lib, &mut ix, &mut st.wants, s, now.saturating_sub(i as u64))).collect();
        songs += append(lib, &here, keys);
        lists += 1;
    }
    if picks.albums {
        saved(&mut st.albums, b.albums.clone(), "file");
    }
    if picks.artists {
        saved(&mut st.artists, b.artists.clone(), "file");
    }
    (songs, lists)
}

/// The account is disconnected and its songs go with it: the hearts it put, the playlists it made, the albums and
/// artists it gave. What the person had before, plays or put elsewhere stays.
pub fn forget(lib: &mut Library, st: &mut Store, from: &str) {
    let acc = if from == "spotify" { &mut st.d.spotify } else { &mut st.d.brainz };
    let lists: HashSet<String> = acc.lists.values().filter(|l| !l.was).map(|l| l.id.clone()).collect();
    let mut maybe: HashSet<String> = std::mem::take(&mut acc.liked);
    for k in &maybe {
        if let Some(t) = lib.tracks.get_mut(k) {
            t.liked = false;
        }
    }
    maybe.extend(lib.playlists.iter().filter(|p| lists.contains(&p.id)).flat_map(|p| p.tracks.iter().cloned()));
    lib.playlists.retain(|p| !lists.contains(&p.id));
    let listed: HashSet<&String> = lib.playlists.iter().flat_map(|p| &p.tracks).collect();
    let gone: Vec<String> =
        maybe.into_iter().filter(|k| !listed.contains(k) && lib.tracks.get(k).is_some_and(|t| !t.liked && t.plays == 0 && t.path.is_none())).collect();
    for k in gone {
        // (still in the queue, perhaps: known until the next start, in no list)
        if let Some(t) = lib.tracks.get_mut(&k) {
            t.added = 0;
        }
        st.d.wants.remove(&k);
    }
    st.d.albums.retain(|a| a.from != from);
    st.d.artists.retain(|a| a.from != from);
    lib.dirty = true;
    st.dirty = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(title: &str, artist: &str) -> Song {
        Song { title: title.into(), artist: artist.into(), ..Default::default() }
    }
    fn names(lib: &Library, keys: &[String]) -> Vec<String> {
        keys.iter().map(|k| lib.tracks[k].title.clone()).collect()
    }

    #[test]
    fn the_same_song_whoever_names_it() {
        assert_eq!(ident("Don't Stop", "Ana, Ben"), ident("DON’T STOP", "ana & Ben"));
        assert_ne!(ident("Sea", "Ana"), ident("Sea (Live)", "Ana"));
        assert_ne!(ident("???", "Ana"), ident("!!!", "Ana"));
    }

    #[test]
    fn liked_songs_keep_their_order_and_the_persons_choices() {
        let (mut lib, mut acc, mut wants) = (Library::default(), Account::default(), HashMap::new());
        lib.upsert(Track {
            key: "f:c:\\sea.mp3".into(),
            title: "Sea".into(),
            artist: "Ana".into(),
            path: Some("c:\\sea.mp3".into()),
            added: 5,
            ..Default::default()
        });
        let mut ix = Index::of(&lib);
        let songs = [Song { isrc: "USRC17607839".into(), ..s("Tide", "Ben") }, s("Rock", "Cy"), s("Sea", "Ana")];
        assert_eq!(liked(&mut lib, &mut ix, &mut acc, &mut wants, &songs, 1000), 3);
        assert_eq!(names(&lib, &lib.liked()), ["Tide", "Rock", "Sea"]);
        // the file of the person is used, not brought a second time
        assert_eq!((lib.tracks.len(), wants.len()), (3, 2));
        assert_eq!(wants.values().filter(|w| w.isrc == "USRC17607839").count(), 1);
        // a heart taken off here is not put back by the next refresh; a new song comes
        let k = lib.liked()[1].clone();
        lib.tracks.get_mut(&k).unwrap().liked = false;
        let again = [s("New", "Dee"), songs[0].clone(), songs[1].clone(), songs[2].clone()];
        let mut ix = Index::of(&lib);
        assert_eq!(liked(&mut lib, &mut ix, &mut acc, &mut wants, &again, 2000), 1);
        assert_eq!(names(&lib, &lib.liked()), ["New", "Tide", "Sea"]);
    }

    #[test]
    fn a_playlist_brought_again_only_grows() {
        let (mut lib, mut acc, mut wants) = (Library::default(), Account::default(), HashMap::new());
        let l = List { id: "a1".into(), name: "Mix".into(), songs: vec![s("One", "A"), s("Two", "B"), s("Three", "C")], ..Default::default() };
        let link = || Some("https://open.spotify.com/playlist/a1".to_string());
        let mut bring = |lib: &mut Library, acc: &mut Account, l: &List| list(lib, &mut Index::of(lib), acc, &mut wants, l, "s", link(), 1000);
        assert_eq!(bring(&mut lib, &mut acc, &l), 3);
        // the person reorders and removes, the service gets one more
        lib.playlists[0].tracks.swap(0, 2);
        lib.playlists[0].tracks.remove(1);
        let more = List { songs: [vec![s("Zero", "Z")], l.songs.clone()].concat(), ..l.clone() };
        assert_eq!(bring(&mut lib, &mut acc, &more), 1);
        assert_eq!(names(&lib, &lib.playlists[0].tracks), ["Three", "One", "Zero"]);
        // deleted here: not brought back
        lib.playlists.clear();
        assert_eq!(bring(&mut lib, &mut acc, &more), 0);
        assert!(lib.playlists.is_empty());
    }

    #[test]
    fn a_playlist_imported_by_its_link_before_is_the_same_one() {
        let (mut lib, mut st) = (Library::default(), Store::load_from(std::path::Path::new("Z:\\nowhere\\accounts.json")));
        let id = lib.new_playlist("Mix, renamed");
        lib.playlist_mut(&id).unwrap().source = Some("https://open.spotify.com/playlist/a1?si=x".into());
        let l = List { id: "a1".into(), name: "Mix".into(), songs: vec![s("One", "A")], ..Default::default() };
        let mut ix = Index::of(&lib);
        list(&mut lib, &mut ix, &mut st.d.spotify, &mut st.d.wants, &l, "s", Some("https://open.spotify.com/playlist/a1".into()), 1000);
        assert_eq!((lib.playlists.len(), lib.playlists[0].name.as_str(), lib.playlists[0].tracks.len()), (1, "Mix, renamed", 1));
        // it was the person's: it stays when the account goes
        forget(&mut lib, &mut st, "spotify");
        assert_eq!(lib.playlists.len(), 1);
    }

    #[test]
    fn a_file_then_a_newer_one() {
        let (mut lib, mut st) = (Library::default(), Disk::default());
        let b = Brought {
            from: "Spotify",
            liked: vec![s("Sea", "Ana")],
            library: vec![s("Rock", "Cy")],
            lists: vec![
                List { name: "Mix".into(), songs: vec![s("Sea", "Ana"), s("Tide", "Ben")], ..Default::default() },
                List { name: "No".into(), songs: vec![s("X", "Y")], ..Default::default() },
            ],
            albums: vec![Saved { title: "Peaks".into(), artist: "Dee".into(), ..Default::default() }],
            ..Default::default()
        };
        let picks = Picks { liked: true, library: Some("Spotify library".into()), lists: vec![true, false], albums: true, artists: true };
        assert_eq!(file(&mut lib, &mut st, &b, &picks, 1000), (4, 2));
        assert_eq!(lib.playlists.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Mix", "Spotify library"]);
        assert_eq!((lib.tracks.len(), st.albums.len(), st.albums[0].from.as_str()), (3, 1, "file"));
        let mut newer = b.clone();
        newer.lists[0].songs.push(s("New", "Dee"));
        assert_eq!(file(&mut lib, &mut st, &newer, &picks, 2000), (1, 2));
        assert_eq!((lib.playlists.len(), lib.playlists[0].tracks.len(), st.albums.len()), (2, 3, 1));
        // a video of Takeout: its own key, its name looked for
        let v = Brought {
            from: "YouTube Music",
            lists: vec![List { name: "V".into(), songs: vec![Song { yt: Some("dQw4w9WgXcQ".into()), ..Default::default() }], ..Default::default() }],
            ..Default::default()
        };
        file(&mut lib, &mut st, &v, &Picks { lists: vec![true], ..Default::default() }, 3000);
        assert!(waiting(&lib.tracks["yt:dQw4w9WgXcQ"]) && st.wants.contains_key("yt:dQw4w9WgXcQ"));
    }

    #[test]
    fn an_account_that_leaves_takes_only_what_it_brought() {
        let mut lib = Library::default();
        let mut st = Store::load_from(std::path::Path::new("Z:\\nowhere\\accounts.json"));
        lib.upsert(Track {
            key: "yt:mine".into(),
            title: "Mine".into(),
            artist: "Me".into(),
            yt: Some("mine".into()),
            liked: true,
            added: 5,
            ..Default::default()
        });
        let mut ix = Index::of(&lib);
        let songs = [s("Mine", "Me"), s("Theirs", "T"), s("Kept", "K")];
        liked(&mut lib, &mut ix, &mut st.d.spotify, &mut st.d.wants, &songs, 1000);
        saved(&mut st.d.albums, vec![Saved { title: "A".into(), ..Default::default() }], "spotify");
        let own = lib.new_playlist("Own");
        let k = lib.liked().into_iter().find(|k| lib.tracks[k].title == "Kept").unwrap();
        lib.playlist_mut(&own).unwrap().tracks.push(k);
        forget(&mut lib, &mut st, "spotify");
        assert_eq!(names(&lib, &lib.liked()), ["Mine"]);
        assert_eq!((names(&lib, &lib.playlists[0].tracks), st.d.albums.len()), (vec!["Kept".to_string()], 0));
        assert!(lib.tracks.values().filter(|t| t.title == "Theirs").all(|t| t.added == 0));
    }
}
