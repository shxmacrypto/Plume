//! The library and the account's view of it. Each song has a name that is the same on every device: its video, its page, or
//! its tags as they were the first time (kept with the song, `Track::name`). Nothing of this PC goes in a view: no path, no
//! file name, no setting.

use crate::{
    accounts::take,
    jam::bridge,
    library::{Library, Playlist, Track, now},
    smart::{Rule, Smart},
};
use plume_account::{
    hex,
    music::{Change, Info, List, Song, View, good_cover, good_name},
    random, text,
};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// The name of this song in the account (None: it has none, a guest of a Jam, an address that is not SoundCloud's).
fn name(t: &Track) -> Option<String> {
    if bridge::only_named(&t.key) || t.title.is_empty() {
        return None;
    }
    let n = match (&t.name, t.key.split_once(':')) {
        (Some(n), _) => n.clone(),
        (None, Some(("yt", id))) => format!("y:{id}"),
        (None, Some(("sc", url))) => format!("s:{url}"),
        _ => text::by_tags(&t.title, &t.artist, &t.album),
    };
    good_name(&n).then_some(n)
}

/// A song waiting for its real title is not named by it.
fn ready(t: &Track) -> bool {
    !t.title.starts_with(take::UNNAMED) || t.key.starts_with("yt:")
}

fn info(t: &Track) -> Info {
    Info {
        title: t.title.clone(),
        artist: t.artist.clone(),
        album: t.album.clone(),
        ms: (t.dur.clamp(0.0, 1e6) * 1000.0).round() as u64,
        year: t.year.min(9999),
        no: t.no.min(9999),
        explicit: t.explicit,
    }
}

fn smart_value(s: &Smart) -> Value {
    json!([s.any as u8, s.most, s.first, s.rules.iter().map(|r| json!([r.field, r.other as u8, r.value])).collect::<Vec<_>>()])
}

fn smart_of(v: &Value) -> Option<Smart> {
    let text = |v: &Value| v.as_str().map(crate::accounts::clean);
    let rules = v.get(3)?.as_array()?.iter().take(crate::smart::MOST).map(|r| Some(Rule { field: text(&r[0])?, other: r[1] == 1, value: text(&r[2])? }));
    Some(Smart { any: v[0] == 1, most: v[1].as_u64()?.min(100_000) as u32, first: text(&v[2])?, rules: rules.collect::<Option<_>>()? })
}

/// The library as the account sees it. Songs and playlists that go in it for the first time get their name (kept with the
/// library: `Library::dirty`).
pub fn view(lib: &mut Library) -> View {
    let listed: HashSet<String> = lib.playlists.iter().filter(|p| p.smart.is_none()).flat_map(|p| p.tracks.iter().cloned()).collect();
    let mut v = View::default();
    let mut names: HashMap<&str, String> = HashMap::new();
    let mut fresh = false;
    for t in lib.tracks.values_mut() {
        // (a folder that is away, a drive unplugged: the file is not gone. Nothing here asks the disk)
        let here = t.path.is_some() && !t.left();
        if !(t.liked || t.away || here || listed.contains(&t.key)) || !ready(t) {
            continue;
        }
        let Some(n) = name(t) else { continue };
        if t.name.is_none() && n.starts_with("m:") {
            t.name = Some(n.clone());
            fresh = true;
        }
        let t = &*t;
        let s = v.songs.entry(n.clone()).or_insert_with(|| Song {
            info: info(t),
            cover: t.cover.clone().filter(|c| good_cover(c)),
            added: t.added,
            ..Default::default()
        });
        // (two files of the same song are one)
        s.liked |= t.liked;
        s.here |= here;
        s.away |= t.away;
        if s.yt.is_none() && n.starts_with("m:") {
            s.yt = t.yt.clone();
        }
        names.insert(&t.key, n);
    }
    for p in &mut lib.playlists {
        if p.sync.is_none() {
            p.sync = Some(hex(&random::<8>()));
            fresh = true;
        }
        v.lists.push(List {
            id: p.sync.clone().unwrap_or_default(),
            name: p.name.clone(),
            desc: p.desc.clone(),
            cover: p.cover.clone(),
            source: p.source.clone(),
            created: p.created,
            pinned: p.pinned,
            smart: p.smart.as_ref().map(smart_value),
            items: if p.smart.is_some() { Vec::new() } else { p.tracks.iter().filter_map(|k| names.get(k.as_str()).cloned()).collect() },
        });
    }
    lib.dirty |= fresh;
    v
}

/// A number for what the account would be sent: the same number, nothing to send.
pub fn stamp(v: &View, heard: Option<&[plume_account::music::Heard]>) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    struct Into(DefaultHasher);
    impl std::io::Write for Into {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.write(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut h = Into(DefaultHasher::new());
    let _ = serde_json::to_writer(&mut h, v);
    h.0.write_u64(heard.map_or(0, |v| 1 + v.len() as u64));
    h.0.finish()
}

/// What `apply` leaves to the app.
#[derive(Default, Debug, PartialEq)]
pub struct Left {
    /// Songs that have another key now (old, new).
    pub moved: Vec<(String, String)>,
    /// Some songs are to be looked for on YouTube Music.
    pub look: bool,
    /// Playlists deleted.
    pub gone: Vec<String>,
}

/// A song that came from another device, as a new one of this library.
fn track(lib: &Library, n: &str, s: &Song) -> Track {
    let video = s.yt.as_deref().or(n.strip_prefix("y:")).map(String::from);
    let page = n.strip_prefix("s:").map(String::from);
    let key = match (&video, &page) {
        (Some(v), _) => format!("yt:{v}"),
        (_, Some(u)) => format!("sc:{u}"),
        // (as a song brought from another service: the finder gives it its sound)
        _ => {
            let k = format!("{}{:016x}", take::PASSING, take::ident(&s.info.title, &s.info.artist));
            // (two albums can hold a song of the same name: this one is another)
            if lib.tracks.contains_key(&k) { format!("{}{:016x}", take::PASSING, crate::yt::fnv(n)) } else { k }
        }
    };
    Track {
        key,
        title: s.info.title.clone(),
        artist: s.info.artist.clone(),
        album: s.info.album.clone(),
        dur: s.info.ms as f64 / 1000.0,
        year: s.info.year,
        no: s.info.no,
        explicit: s.info.explicit,
        cover: s.cover.clone().or_else(|| video.as_ref().map(|v| format!("https://i.ytimg.com/vi/{v}/hqdefault.jpg"))),
        yt: video,
        url: page,
        name: n.starts_with("m:").then(|| n.to_string()),
        ..Default::default()
    }
}

/// Does to the library what the other devices did.
pub fn apply(lib: &mut Library, changes: &[Change]) -> Left {
    let mut left = Left::default();
    let mut keys: HashMap<String, Vec<String>> = HashMap::new();
    for t in lib.tracks.values() {
        if let Some(n) = name(t) {
            keys.entry(n).or_default().push(t.key.clone());
        }
    }
    // (the one with a file first: a playlist takes it)
    for v in keys.values_mut() {
        v.sort_by_key(|k| (lib.tracks.get(k).is_none_or(|t| t.path.is_none()), k.clone()));
    }
    lib.dirty |= !changes.is_empty();
    let listed: HashSet<String> = lib.playlists.iter().filter(|p| p.smart.is_none()).flat_map(|p| p.tracks.iter().cloned()).collect();
    for c in changes {
        let mut each = |n: &str, f: &dyn Fn(&mut Track)| {
            for k in keys.get(n).into_iter().flatten() {
                if let Some(t) = lib.tracks.get_mut(k) {
                    f(t);
                }
            }
        };
        match c {
            Change::ListId(old, new) => lib.playlists.iter_mut().filter(|p| p.sync.as_deref() == Some(old)).for_each(|p| p.sync = Some(new.clone())),
            Change::Add(n, s) => {
                let have = keys.entry(n.clone()).or_default();
                if have.is_empty() {
                    let t = track(lib, n, s);
                    have.push(t.key.clone());
                    // (known here by its video, not in the library: that one)
                    let t = match lib.tracks.remove(&t.key) {
                        // (in the library under another name: it stays as it is)
                        Some(o) if o.liked || o.away || !o.left() && o.local() || listed.contains(&o.key) => {
                            lib.tracks.insert(o.key.clone(), o);
                            continue;
                        }
                        Some(o) => Track { name: t.name, ..o },
                        None => t,
                    };
                    left.look |= take::waiting(&t);
                    lib.tracks.insert(t.key.clone(), t);
                }
                for k in have.iter() {
                    if let Some(t) = lib.tracks.get_mut(k) {
                        (t.liked, t.away) = (s.liked, s.away);
                        t.added = if s.added > 0 { s.added } else { now() };
                    }
                }
            }
            Change::Liked(n, on) => each(n, &|t| t.liked = *on),
            Change::Away(n, on) => each(n, &|t| t.away = *on),
            Change::Added(n, at) => each(n, &|t| t.added = *at),
            Change::Info(n, i) => each(n, &|t| {
                if t.path.is_none() {
                    (t.title, t.artist, t.album) = (i.title.clone(), i.artist.clone(), i.album.clone());
                    (t.year, t.no, t.explicit) = (i.year, i.no, i.explicit);
                }
            }),
            Change::Found(n, y) => {
                for k in keys.remove(n).unwrap_or_default() {
                    let Some(t) = lib.tracks.get_mut(&k) else { continue };
                    if !t.key.starts_with(take::PASSING) {
                        // (a file that is gone: it plays from there)
                        t.yt = Some(y.clone());
                        keys.entry(n.clone()).or_default().push(k);
                        continue;
                    }
                    let to = Track { key: format!("yt:{y}"), yt: Some(y.clone()), cover: None, ..t.clone() };
                    keys.entry(n.clone()).or_default().push(to.key.clone());
                    left.moved.extend(lib.found(vec![(k, to)]));
                }
            }
            Change::List(l) => {
                let at = lib.playlists.iter().position(|p| p.sync.as_deref() == Some(l.id.as_str())).unwrap_or_else(|| {
                    let id = (0..).map(|i| format!("p{:x}{:04x}", now(), lib.playlists.len() + i)).find(|id| lib.playlist(id).is_none());
                    lib.playlists.push(Playlist { id: id.unwrap_or_default(), sync: Some(l.id.clone()), ..Default::default() });
                    lib.playlists.len() - 1
                });
                let p = &mut lib.playlists[at];
                let old = std::mem::take(&mut p.tracks);
                (p.name, p.desc, p.created, p.pinned) = (l.name.clone(), l.desc.clone(), l.created, l.pinned);
                p.smart = l.smart.as_ref().and_then(smart_of);
                // (a picture of this PC, a link that is not of the web: they are not in the account, they stay)
                if l.cover.is_some() || p.cover.as_ref().is_some_and(|c| good_cover(c)) {
                    p.cover.clone_from(&l.cover);
                }
                if l.source.is_some() || p.source.as_ref().is_some_and(|u| u.starts_with("https://")) {
                    p.source.clone_from(&l.source);
                }
                if p.smart.is_some() {
                    p.tracks = old;
                    continue;
                }
                let mut new: Vec<String> = Vec::with_capacity(l.items.len());
                let mut turn: HashMap<&str, usize> = HashMap::new();
                for n in &l.items {
                    let Some(ks) = keys.get(n).filter(|k| !k.is_empty()) else { continue };
                    // (two files that are one song for the account: each keeps its place)
                    let here: Vec<&String> = old.iter().filter(|k| ks.contains(k)).collect();
                    let i = turn.entry(n).or_insert(0);
                    new.push(here.get(*i).map_or_else(|| ks[0].clone(), |k| k.to_string()));
                    *i += 1;
                }
                // (a song the account cannot name stays after the one it followed)
                for (i, k) in old.iter().enumerate() {
                    if lib.tracks.get(k).is_none_or(|t| name(t).is_none() || !ready(t)) {
                        let after = old[..i].iter().rev().find_map(|b| new.iter().rposition(|x| x == b));
                        new.insert(after.map_or(0, |a| a + 1), k.clone());
                    }
                }
                lib.playlists[at].tracks = new;
            }
            Change::ListGone(id) => {
                left.gone.extend(lib.playlists.iter().filter(|p| p.sync.as_ref() == Some(id)).map(|p| p.id.clone()));
                lib.playlists.retain(|p| p.sync.as_ref() != Some(id));
            }
            Change::Order(ids) => lib.playlists.sort_by_key(|p| ids.iter().position(|i| p.sync.as_ref() == Some(i))),
        }
    }
    left
}

/// "Remove the songs from this PC", when signing out: what is only in the account goes, the files and their songs stay.
pub fn empty(lib: &mut Library) {
    lib.playlists.clear();
    lib.recent.clear();
    lib.swaps.clear();
    for t in lib.tracks.values_mut() {
        (t.liked, t.away) = (false, false);
        if t.path.is_none() {
            (t.added, t.plays, t.last) = (0, 0, 0);
        }
    }
    lib.dirty = true;
}

/// The songs heard, as the account names them.
pub fn heard(lib: &Library, h: &crate::history::History, since: u64) -> Vec<plume_account::music::Heard> {
    let names: Vec<Option<String>> = h
        .songs
        .iter()
        .map(|s| {
            let n = lib.tracks.get(&s.key).and_then(name).or_else(|| match s.key.split_once(':') {
                Some(("yt", id)) => Some(format!("y:{id}")),
                Some(("sc", u)) => Some(format!("s:{u}")),
                _ => (!s.title.is_empty()).then(|| text::by_tags(&s.title, &s.artist, "")),
            });
            n.filter(|n| good_name(n))
        })
        .collect();
    let one = |p: &crate::history::Play| {
        let s = h.songs.get(p.song as usize)?;
        Some(plume_account::music::Heard {
            at: p.at,
            secs: p.heard,
            name: names.get(p.song as usize)?.clone()?,
            title: s.title.clone(),
            artist: s.artist.clone(),
        })
    };
    h.plays.iter().filter(|p| p.at >= since).filter_map(one).collect()
}

/// Songs heard on the other devices, as lines of the history of this one.
pub fn lines(lib: &Library, v: &[plume_account::music::Heard]) -> Vec<(u64, u32, String, String, String)> {
    let keys: HashMap<String, &String> = lib.tracks.values().filter_map(|t| Some((name(t)?, &t.key))).collect();
    v.iter()
        .filter_map(|p| {
            let key = keys.get(&p.name).map(|k| k.to_string()).or_else(|| match p.name.split_at_checked(2)? {
                ("y:", id) => Some(format!("yt:{id}")),
                ("s:", u) => Some(format!("sc:{u}")),
                _ => Some(format!("{}{:016x}", take::PASSING, take::ident(&p.title, &p.artist))),
            })?;
            Some((p.at, p.secs, key, p.title.clone(), p.artist.clone()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Playlist;
    use std::path::PathBuf;

    fn song(key: &str, title: &str) -> Track {
        let (kind, rest) = key.split_once(':').unwrap();
        Track {
            key: key.into(),
            title: title.into(),
            artist: "Nova".into(),
            dur: 61.5,
            added: 1000,
            yt: (kind == "yt").then(|| rest.into()),
            url: (kind == "sc").then(|| rest.into()),
            path: (kind == "f").then(|| PathBuf::from(rest)),
            ..Default::default()
        }
    }

    fn library(tracks: Vec<Track>) -> Library {
        Library { tracks: tracks.into_iter().map(|t| (t.key.clone(), t)).collect(), ..Default::default() }
    }

    const A: &str = "yt:aaaaaaaaaaa";
    const B: &str = "yt:bbbbbbbbbbb";

    #[test]
    fn nothing_of_the_pc_goes_in_a_view() {
        let mut lib = library(vec![
            song("f:C:\\Users\\someone\\Music\\secret file.mp3", "Lamp"),
            song(A, "Kettle"),
            song("sc:https://soundcloud.com/nova/lamp", "Sound"),
        ]);
        lib.folders = vec![PathBuf::from("C:\\Users\\someone\\Music")];
        lib.searches = vec!["private".into()];
        lib.tracks.get_mut("sc:https://soundcloud.com/nova/lamp").unwrap().liked = true;
        lib.playlists = vec![Playlist {
            id: "p1".into(),
            name: "L".into(),
            tracks: vec![A.into(), "f:C:\\Users\\someone\\Music\\secret file.mp3".into()],
            cover: Some("C:\\Users\\someone\\a.jpg".into()),
            ..Default::default()
        }];
        let v = view(&mut lib);
        assert_eq!(v.songs.keys().collect::<Vec<_>>(), ["m:lamp\u{1f}nova\u{1f}", "s:https://soundcloud.com/nova/lamp", "y:aaaaaaaaaaa"]);
        assert!(v.songs["m:lamp\u{1f}nova\u{1f}"].here);
        assert_eq!(v.lists[0].items, ["y:aaaaaaaaaaa", "m:lamp\u{1f}nova\u{1f}"]);
        // what is sent, whole
        let (mut doc, mut clock) = Default::default();
        let r = plume_account::music::round(&mut doc, &mut clock, None, &v, "0a0b0c0d", 1_800_000_000_000);
        let sent = plume_account::batch::text(&r.wrote);
        for no in ["someone", "secret file", "mp3", "private", "C:"] {
            assert!(!sent.contains(no), "{no}: {sent}");
        }
        // the same names the next time, even when the tags change
        let id = lib.playlists[0].sync.clone();
        lib.tracks.values_mut().for_each(|t| t.title.push('!'));
        lib.dirty = false;
        let w = view(&mut lib);
        assert!(w.songs.keys().eq(v.songs.keys()) && lib.playlists[0].sync == id && !lib.dirty);
    }

    #[test]
    fn a_guest_and_an_unknown_address_stay_here() {
        let guest = format!("{}x", bridge::ONLY_NAMED);
        let mut lib = library(vec![
            song(A, "Kettle"),
            song("sc:https://example.com/x", "Elsewhere"),
            Track { key: guest.clone(), title: "Guest".into(), ..Default::default() },
        ]);
        lib.playlists = vec![Playlist {
            id: "p1".into(),
            name: "L".into(),
            tracks: vec!["sc:https://example.com/x".into(), A.into(), guest.clone()],
            ..Default::default()
        }];
        let v = view(&mut lib);
        assert_eq!(v.songs.len(), 1);
        // another device puts a song in this playlist: those stay where they were
        let mut l = v.lists[0].clone();
        l.items.push("y:bbbbbbbbbbb".into());
        let new = Song { info: Info { title: "B".into(), ..Default::default() }, ..Default::default() };
        apply(&mut lib, &[Change::Add("y:bbbbbbbbbbb".into(), new), Change::List(l)]);
        assert_eq!(lib.playlists[0].tracks, ["sc:https://example.com/x", A, &guest, B]);
        assert_eq!(lib.tracks[B].yt.as_deref(), Some("bbbbbbbbbbb"));
    }

    #[test]
    fn songs_of_the_other_devices_come_in() {
        let mut lib = library(vec![song(A, "Kettle")]);
        lib.tracks.get_mut(A).unwrap().liked = true;
        let s = |t: &str| Song { info: Info { title: t.into(), artist: "Nova".into(), ms: 9000, ..Default::default() }, added: 5, ..Default::default() };
        let m = "m:lamp\u{1f}nova\u{1f}";
        let left = apply(&mut lib, &[Change::Add(m.into(), Song { away: true, ..s("Lamp") }), Change::Liked("y:aaaaaaaaaaa".into(), false)]);
        assert!(left.look && !lib.tracks[A].liked);
        let key = lib.tracks.keys().find(|k| k.starts_with(take::PASSING)).unwrap().clone();
        assert!(lib.tracks[&key].away && lib.songs().iter().any(|t| t.key == key), "seen in the library, though its file is elsewhere");
        // its video is known now
        let left = apply(&mut lib, &[Change::Found(m.into(), "ccccccccccc".into())]);
        assert_eq!(left.moved, [(key, "yt:ccccccccccc".to_string())]);
        assert_eq!(lib.tracks["yt:ccccccccccc"].name.as_deref(), Some(m));
        assert!(view(&mut lib).songs[m].yt.as_deref() == Some("ccccccccccc"));
        // the whole library and what the account knows agree: nothing more to do
        let v = view(&mut lib);
        let (mut doc, mut clock) = Default::default();
        let r = plume_account::music::round(&mut doc, &mut clock, None, &v, "0a0b0c0d", 1_800_000_000_000);
        assert_eq!(r.changes, []);
    }

    #[test]
    fn smart_playlists_go_and_come_back_the_same() {
        let s = Smart { any: true, rules: vec![Rule { field: "artist".into(), other: true, value: "Nova".into() }], most: 50, first: "added".into() };
        let back = smart_of(&smart_value(&s)).unwrap();
        assert_eq!(smart_value(&back), smart_value(&s));
        for bad in [json!(null), json!([]), json!([1, 2, "added", [[1, 2, 3]]]), json!([1, -5, "added", []])] {
            assert!(smart_of(&bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn signing_out_may_leave_only_the_files() {
        let mut lib = library(vec![song("f:C:\\a.mp3", "Lamp"), song(A, "Kettle")]);
        lib.tracks.values_mut().for_each(|t| t.liked = true);
        lib.playlists = vec![Playlist { id: "p".into(), ..Default::default() }];
        empty(&mut lib);
        assert!(lib.playlists.is_empty() && view(&mut lib).songs.len() == 1 && lib.tracks["f:C:\\a.mp3"].path.is_some());
    }
}
