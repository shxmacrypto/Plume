//! Between the songs of a Jam and the songs of this library. A song from the Jam is only ever the same recording (same
//! video, same page) or a safe match: never something that merely looks like it.

use super::proto::{Item, Song, clean, good_sc, good_yt};
use crate::{library::Track, yt};
use std::collections::HashMap;

/// The start of the keys of songs that are only known by their name (files of someone else's PC).
pub const ONLY_NAMED: &str = "jam:";

/// This key is of a song only known by its name. It lasts as long as the Jam: the next one gives it to another song.
pub fn only_named(key: &str) -> bool {
    key.starts_with(ONLY_NAMED)
}

/// Puts a song of the Jam among those the window knows; its key. One already known stays as the person has it, but a
/// key made from a name is always the song of this Jam.
pub fn put(t: Track, lib: &mut HashMap<String, Track>) -> String {
    let key = t.key.clone();
    if only_named(&key) {
        lib.insert(key.clone(), t);
    } else {
        lib.entry(key.clone()).or_insert(t);
    }
    key
}

/// What is told to the others. None: they could never find it (a file that does not say who plays it).
pub fn song(t: &Track) -> Option<Song> {
    let s = Song {
        title: clean(&t.title, 150),
        artist: clean(&t.artist, 150),
        album: clean(&t.album, 120),
        dur: if t.dur.is_finite() { t.dur.max(0.0) } else { 0.0 },
        yt: t.yt.clone().filter(|y| good_yt(y)),
        sc: t.url.clone().filter(|u| good_sc(u)),
    };
    (!s.title.is_empty() && (s.yt.is_some() || s.sc.is_some() || !s.artist.is_empty())).then_some(s)
}

fn same(a: &str, b: &str) -> bool {
    let plain = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let (a, b) = (plain(a), plain(b));
    !a.is_empty() && a == b
}

/// A file of this PC that is this song: same title, same artist, same length.
fn my_file<'a>(s: &Song, lib: &'a HashMap<String, Track>) -> Option<&'a Track> {
    let mut found: Vec<&Track> =
        lib.values().filter(|t| t.local() && s.dur > 0.0 && (t.dur - s.dur).abs() <= 1.0 && same(&t.title, &s.title) && same(&t.artist, &s.artist)).collect();
    found.sort_by(|a, b| same(&b.album, &s.album).cmp(&same(&a.album, &s.album)).then(a.key.cmp(&b.key)));
    found.first().copied()
}

/// The song of the library for a song of the Jam (a new one if need be).
pub fn track(i: &Item, lib: &HashMap<String, Track>) -> Track {
    let s = &i.song;
    let made = |key: String| Track {
        key,
        title: s.title.clone(),
        artist: s.artist.clone(),
        album: s.album.clone(),
        dur: s.dur,
        yt: s.yt.clone(),
        url: s.sc.clone().filter(|_| s.yt.is_none()),
        ..Default::default()
    };
    let key = match (&s.yt, &s.sc) {
        (Some(y), _) => format!("yt:{y}"),
        (None, Some(u)) => format!("sc:{u}"),
        _ => {
            return my_file(s, lib).cloned().unwrap_or_else(|| made(format!("{ONLY_NAMED}{}", i.id)));
        }
    };
    match lib.get(&key) {
        // ours, if it really has that source (the name shown is the person's own)
        Some(t) if t.yt == s.yt || t.url == s.sc => t.clone(),
        _ => made(key),
    }
}

/// A song known only by its name, found on YouTube Music: accepted only when its title, its artist and its length agree.
pub fn safe(want: &Track, got: &Track) -> bool {
    want.dur > 0.0 && got.dur > 0.0 && (want.dur - got.dur).abs() <= 3.0 && got.yt.as_deref().is_some_and(good_yt) && yt::score(want, got) >= 0.85
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(key: &str, title: &str, artist: &str, dur: f64) -> Track {
        Track { key: key.into(), title: title.into(), artist: artist.into(), dur, ..Default::default() }
    }
    fn item(song: Song) -> Item {
        Item { id: "s1".into(), by: "p1".into(), song }
    }

    #[test]
    fn what_is_told() {
        let mut a = t("yt:abcdefghijk", "Song", "", 100.0);
        assert!(song(&a).is_none(), "a file without artist");
        a.yt = Some("abcdefghijk".into());
        a.path = Some("C:\\secret\\x.mp3".into());
        a.cover = Some("http://x/y.png".into());
        let s = song(&a).unwrap().to_json().unwrap().to_string();
        assert!(s.contains("abcdefghijk") && !s.contains("secret") && !s.contains("http"), "{s}");
        a.yt = Some("--exec".into());
        assert!(song(&a).is_none());
        let b = Track { url: Some("https://soundcloud.com/a/b?si=1".into()), ..t("sc:x", "S", "A", 1.0) };
        assert!(song(&b).unwrap().sc.is_none(), "a link with more in it is left out");
    }

    #[test]
    fn songs_of_the_jam_here() {
        let mut lib = HashMap::new();
        let mine = Track { yt: Some("abcdefghijk".into()), liked: true, ..t("yt:abcdefghijk", "My name for it", "A", 100.0) };
        lib.insert(mine.key.clone(), mine);
        let same = Song { title: "Song".into(), artist: "A".into(), dur: 100.0, yt: Some("abcdefghijk".into()), ..Default::default() };
        assert!(track(&item(same.clone()), &lib).liked);
        let other = Song { yt: Some("zbcdefghijk".into()), ..same };
        let got = track(&item(other), &lib);
        assert!(got.key == "yt:zbcdefghijk" && got.title == "Song" && got.added == 0);
        let sc = Song { title: "S".into(), sc: Some("https://soundcloud.com/a/b".into()), ..Default::default() };
        assert_eq!(track(&item(sc), &lib).url.as_deref(), Some("https://soundcloud.com/a/b"));
        // a file: ours only when everything agrees
        let dir = std::env::temp_dir().join("plume-jam-bridge");
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("x.wav");
        std::fs::write(&p, b"x").unwrap();
        lib.insert("f:x".into(), Track { path: Some(p), ..t("f:x", "Blue Kettle!", "The Tin Boats", 90.4) });
        let file = |title: &str, dur: f64| item(Song { title: title.into(), artist: "the tin boats".into(), dur, ..Default::default() });
        assert_eq!(track(&file("Blue kettle", 90.0), &lib).key, "f:x");
        for (title, dur) in [("Blue Kettle (Live)", 90.0), ("Blue Kettle", 95.0), ("Blue Kettle", 0.0)] {
            assert_eq!(track(&file(title, dur), &lib).key, "jam:s1", "{title} {dur}");
        }
    }

    /// Every Jam numbers its songs from the start: "s1" of this one is not "s1" of the last.
    #[test]
    fn a_name_only_is_of_this_jam() {
        let mut lib = HashMap::new();
        assert_eq!(put(t("jam:s1", "Last week", "A", 100.0), &mut lib), "jam:s1");
        put(t("jam:s1", "Tonight", "B", 200.0), &mut lib);
        assert_eq!(lib["jam:s1"].title, "Tonight");
        lib.insert("yt:abcdefghijk".into(), Track { liked: true, ..t("yt:abcdefghijk", "My name for it", "A", 100.0) });
        put(t("yt:abcdefghijk", "Theirs", "A", 100.0), &mut lib);
        assert!(lib["yt:abcdefghijk"].liked && lib["yt:abcdefghijk"].title == "My name for it");
    }

    #[test]
    fn only_safe_matches() {
        let want = t("jam:s1", "Blue Kettle", "The Tin Boats", 200.0);
        let got = |title: &str, artist: &str, dur: f64| Track { yt: Some("abcdefghijk".into()), ..t("yt:abcdefghijk", title, artist, dur) };
        assert!(safe(&want, &got("Blue Kettle", "The Tin Boats", 201.5)));
        for (a, b, d) in [
            ("Blue Kettle (Live)", "The Tin Boats", 200.0),
            ("Blue Kettle", "The Tin Boats", 205.0),
            ("Blue Kettle", "Stone Ships", 200.0),
            ("Kettle", "The Tin Boats", 200.0),
            ("Blue Kettle (Karaoke)", "The Tin Boats", 200.0),
            ("Blue Kettle", "The Tin Boats", 0.0),
        ] {
            assert!(!safe(&want, &got(a, b, d)), "{a} {b} {d}");
        }
        assert!(!safe(&t("x", "Blue Kettle", "The Tin Boats", 0.0), &got("Blue Kettle", "The Tin Boats", 200.0)));
    }
}
