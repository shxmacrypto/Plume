//! The JSON files of the services' "download my data": Spotify's library, playlists and listening history, and the
//! library and playlists of Apple Music. The shapes come from what other importers read (no service documents them):
//! every field may be missing, a number may be a text and the other way round, what is not known is skipped.

use super::{Heard, List, MAX_LIST, MAX_LISTS, MAX_SONGS, Saved, Song, clean, date, files::Gather};
use serde::{Deserialize, Deserializer, de};

/// A text, a number, true or false, or nothing: as a text ("" for anything else).
#[derive(Debug, Default, Clone)]
struct Any(String);

impl<'de> Deserialize<'de> for Any {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Any, D::Error> {
        struct V;
        impl<'de> de::Visitor<'de> for V {
            type Value = Any;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("anything")
            }
            fn visit_str<E>(self, v: &str) -> Result<Any, E> {
                Ok(Any(v.into()))
            }
            fn visit_bool<E>(self, v: bool) -> Result<Any, E> {
                Ok(Any(v.to_string()))
            }
            fn visit_u64<E>(self, v: u64) -> Result<Any, E> {
                Ok(Any(v.to_string()))
            }
            fn visit_i64<E>(self, v: i64) -> Result<Any, E> {
                Ok(Any(v.to_string()))
            }
            fn visit_f64<E>(self, v: f64) -> Result<Any, E> {
                Ok(Any(v.to_string()))
            }
            fn visit_unit<E>(self) -> Result<Any, E> {
                Ok(Any::default())
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut a: A) -> Result<Any, A::Error> {
                while a.next_element::<de::IgnoredAny>()?.is_some() {}
                Ok(Any::default())
            }
            fn visit_map<A: de::MapAccess<'de>>(self, mut a: A) -> Result<Any, A::Error> {
                while a.next_entry::<de::IgnoredAny, de::IgnoredAny>()?.is_some() {}
                Ok(Any::default())
            }
        }
        d.deserialize_any(V)
    }
}

impl Any {
    fn num(&self) -> f64 {
        self.0.trim().parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0 && *n < 1e12).unwrap_or(0.0)
    }
}

/// `null` where a list or an object is expected: an empty one.
fn or_none<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// YourLibrary.json, Playlist1.json, Follow.json.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Whole {
    #[serde(deserialize_with = "or_none")]
    tracks: Vec<Named>,
    #[serde(deserialize_with = "or_none")]
    albums: Vec<Named>,
    #[serde(deserialize_with = "or_none")]
    artists: Vec<Named>,
    #[serde(deserialize_with = "or_none")]
    playlists: Vec<Playlist>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Named {
    artist: Any,
    album: Any,
    track: Any,
    name: Any,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Playlist {
    name: Any,
    description: Any,
    #[serde(deserialize_with = "or_none")]
    items: Vec<Item>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Item {
    #[serde(deserialize_with = "or_none")]
    track: Track,
    #[serde(deserialize_with = "or_none")]
    local_track: Local,
    added_date: Any,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Track {
    track_name: Any,
    artist_name: Any,
    album_name: Any,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Local {
    uri: Any,
}

/// One line of a listening history (Spotify, short or long), a song or a playlist of Apple's library.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Line {
    #[serde(rename = "endTime")]
    end_time: Any,
    #[serde(rename = "artistName")]
    artist_name: Any,
    #[serde(rename = "trackName")]
    track_name: Any,
    #[serde(rename = "msPlayed")]
    ms: Any,
    ts: Any,
    ms_played: Any,
    master_metadata_track_name: Any,
    master_metadata_album_artist_name: Any,
    #[serde(rename = "Content Type")]
    content: Any,
    #[serde(rename = "Track Identifier")]
    id: Any,
    #[serde(rename = "Title")]
    title: Any,
    #[serde(rename = "Artist")]
    artist: Any,
    #[serde(rename = "Album")]
    album: Any,
    #[serde(rename = "Track Duration")]
    dur: Any,
    #[serde(rename = "Date Added To Library")]
    added: Any,
    #[serde(rename = "Date Added To iCloud Music Library")]
    added_too: Any,
    #[serde(rename = "Favorite Status - Track")]
    favorite: Any,
    #[serde(rename = "Track Like Rating")]
    rating: Any,
    #[serde(rename = "Container Type")]
    container: Any,
    #[serde(rename = "Container Description")]
    desc: Any,
    #[serde(rename = "Playlist Item Identifiers", deserialize_with = "or_none")]
    items: Vec<Any>,
}

/// "spotify:local:Artist:Album:Title:201", its parts written for an address.
fn local(uri: &str) -> Option<Song> {
    let p: Vec<&str> = uri.strip_prefix("spotify:local:")?.split(':').collect();
    let [artist, album, title, dur] = p[..] else { return None };
    let t = |s: &str| clean(&crate::m3u::percent(&s.replace('+', " ")));
    Some(Song { title: t(title), artist: t(artist), album: t(album), dur: dur.parse().unwrap_or(0.0), ..Default::default() })
}

fn yes(s: &str) -> bool {
    let s = s.trim().to_ascii_lowercase();
    s == "true" || s == "love" || s == "loved" || s.starts_with("like") || s.starts_with("favorite")
}

/// Reads one JSON file into `g`. False: not one of ours.
pub fn read(b: &[u8], g: &mut Gather) -> bool {
    match b.iter().find(|c| !c.is_ascii_whitespace()) {
        Some(b'{') => serde_json::from_slice::<Whole>(b).is_ok_and(|w| whole(w, g)),
        Some(b'[') => serde_json::from_slice::<Vec<Line>>(b).is_ok_and(|l| lines(l, g)),
        _ => false,
    }
}

fn whole(w: Whole, g: &mut Gather) -> bool {
    let out = &mut g.out;
    let before = (out.songs(), out.albums.len(), out.artists.len());
    for t in w.tracks {
        let s = Song { title: clean(&t.track.0), artist: clean(&t.artist.0), album: clean(&t.album.0), ..Default::default() };
        if s.good() {
            if out.liked.len() >= MAX_SONGS {
                out.cut = true;
                break;
            }
            out.liked.push(s);
        }
    }
    let albums = w.albums.into_iter().map(|a| Saved { title: clean(&a.album.0), artist: clean(&a.artist.0), ..Default::default() });
    out.albums.extend(albums.filter(|a| !a.title.is_empty()).take(MAX_LIST));
    let artists = w.artists.into_iter().map(|a| Saved { title: clean(&a.name.0), ..Default::default() });
    out.artists.extend(artists.filter(|a| !a.title.is_empty()).take(MAX_LIST));
    let mut room = MAX_SONGS.saturating_sub(out.songs());
    for p in w.playlists.into_iter().take(MAX_LISTS) {
        let mut l = List { name: clean(&p.name.0), desc: clean(&p.description.0), ..Default::default() };
        out.cut |= p.items.len() > MAX_LIST.min(room);
        for i in p.items.into_iter().take(MAX_LIST.min(room)) {
            let s = Song {
                title: clean(&i.track.track_name.0),
                artist: clean(&i.track.artist_name.0),
                album: clean(&i.track.album_name.0),
                added: date(&i.added_date.0),
                ..Default::default()
            };
            l.songs.extend(Some(s).filter(Song::good).or_else(|| local(&i.local_track.uri.0).filter(Song::good)));
        }
        room -= l.songs.len();
        if !l.songs.is_empty() {
            out.lists.push(l);
        }
    }
    let ours = before != (out.songs(), out.albums.len(), out.artists.len());
    if ours {
        out.from = "Spotify";
    }
    ours
}

fn lines(all: Vec<Line>, g: &mut Gather) -> bool {
    let mut ours = false;
    for l in all {
        if !l.items.is_empty() || l.container.0.eq_ignore_ascii_case("playlist") {
            ours = true;
            if g.apple_lists.len() < MAX_LISTS {
                g.apple_lists.push((clean(&l.title.0), clean(&l.desc.0), l.items.into_iter().take(MAX_LIST).map(|i| i.0).collect()));
            }
            g.out.from = "Apple Music";
            continue;
        }
        let short = !l.track_name.0.is_empty();
        let (title, artist) = if short { (&l.track_name, &l.artist_name) } else { (&l.master_metadata_track_name, &l.master_metadata_album_artist_name) };
        if !title.0.is_empty() {
            let (at, ms) = if short { (&l.end_time, &l.ms) } else { (&l.ts, &l.ms_played) };
            let secs = (ms.num() / 1000.0).min(86_400.0) as u32;
            // (the service says when the song ended)
            let at = date(&at.0).saturating_sub(secs as u64);
            let h = Heard { at, secs, title: clean(&title.0), artist: clean(&artist.0) };
            ours = true;
            g.out.from = "Spotify";
            if at > 0 && !h.title.is_empty() && !h.artist.is_empty() {
                g.out.heard.push(h);
            }
            continue;
        }
        let song = l.content.0.is_empty() || matches!(l.content.0.to_ascii_lowercase().as_str(), "song" | "songs" | "music" | "track");
        let d = l.dur.num();
        let s = Song {
            title: clean(&l.title.0),
            artist: clean(&l.artist.0),
            album: clean(&l.album.0),
            dur: if d > 10_800.0 { d / 1000.0 } else { d },
            added: Some(date(&l.added.0)).filter(|d| *d > 0).unwrap_or_else(|| date(&l.added_too.0)),
            ..Default::default()
        };
        if song && s.good() && !l.id.0.is_empty() {
            ours = true;
            g.out.from = "Apple Music";
            if g.apple.len() < MAX_SONGS {
                g.apple.push((l.id.0, s, yes(&l.favorite.0) || yes(&l.rating.0)));
            } else {
                g.out.cut = true;
            }
        }
    }
    ours
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const LIBRARY: &str = r#"{"tracks":[{"artist":"Ana","album":"Shore","track":"Sea","uri":"spotify:track:1"},{"artist":null,"album":"","track":"Nobody"}],
 "albums":[{"artist":"Ben","album":"Peaks","uri":"spotify:album:2"}],"shows":[{"name":"A show"}],"episodes":[],"bannedTracks":[{"artist":"X","track":"No"}],
 "artists":[{"name":"Cy","uri":"spotify:artist:3"}],"other":["x"]}"#;
    pub const PLAYLISTS: &str = r#"{"playlists":[{"name":"Été","lastModifiedDate":"2024-02-01","description":"warm","numberOfFollowers":2,"items":[
  {"track":{"trackName":"Tide","artistName":"Ben","albumName":"Peaks","trackUri":"spotify:track:4"},"episode":null,"localTrack":null,"addedDate":"2024-02-29"},
  {"track":null,"episode":{"episodeName":"Talk"},"localTrack":null,"addedDate":"2024-02-29"},
  {"track":null,"episode":null,"localTrack":{"uri":"spotify:local:The+Dee:Al%C3%B4:Rock+on:215"},"addedDate":null}]},
  {"name":"Empty","items":null}]}"#;
    pub const HEARD: &str = r#"[{"endTime":"2024-02-29 12:30","artistName":"Ana","trackName":"Sea","msPlayed":180000},{"endTime":"x","artistName":"A","trackName":"B","msPlayed":"5"}]"#;

    fn got(s: &str) -> (Gather, bool) {
        let mut g = Gather::default();
        let ok = read(s.as_bytes(), &mut g);
        (g, ok)
    }

    #[test]
    fn spotify_library_and_playlists() {
        let (g, ok) = got(LIBRARY);
        assert!(ok);
        assert_eq!((g.out.from, g.out.liked.len(), g.out.albums.len(), g.out.artists.len()), ("Spotify", 1, 1, 1));
        assert_eq!((g.out.liked[0].title.as_str(), g.out.albums[0].title.as_str(), g.out.artists[0].title.as_str()), ("Sea", "Peaks", "Cy"));
        let (g, ok) = got(PLAYLISTS);
        assert!(ok);
        assert_eq!((g.out.lists.len(), g.out.lists[0].desc.as_str()), (1, "warm"));
        let s: Vec<_> = g.out.lists[0].songs.iter().map(|s| (s.title.as_str(), s.artist.as_str(), s.album.as_str(), s.dur)).collect();
        assert_eq!(s, [("Tide", "Ben", "Peaks", 0.0), ("Rock on", "The Dee", "Alô", 215.0)]);
    }

    #[test]
    fn spotify_history_short_and_long() {
        let (g, ok) = got(HEARD);
        assert!(ok);
        assert_eq!(g.out.heard, [Heard { at: 1_709_209_800 - 180, secs: 180, title: "Sea".into(), artist: "Ana".into() }]);
        let (g, ok) = got(
            r#"[{"ts":"2024-02-29T12:30:00Z","ms_played":60000,"master_metadata_track_name":"Sea","master_metadata_album_artist_name":"Ana","spotify_track_uri":"spotify:track:1"},
                {"ts":"2024-02-29T12:30:00Z","ms_played":60000,"master_metadata_track_name":null,"episode_name":"Talk"}]"#,
        );
        assert!(ok);
        assert_eq!((g.out.heard.len(), g.out.heard[0].secs), (1, 60));
    }

    #[test]
    fn other_files_are_left_alone() {
        for s in ["", "{}", "[]", "[1,2]", r#"{"tracks":{"a":1}}"#, r#"[{"header":"YouTube","title":"Watched"}]"#, r#"{"email":"x"}"#, "[{", "nonsense"] {
            assert!(!got(s).1, "{s}");
        }
        // folded without end: refused by the reader, no crash
        assert!(!got(&"[".repeat(100_000)).1);
    }
}
