//! A file (or several, or a folder) given by the person: what it is, whatever its name, and what it holds. Reads the
//! official exports of Spotify, Apple Music, YouTube Music (Google Takeout) and Deezer, the library file of iTunes,
//! and the tables of Exportify, Soundiiz, TuneMyMusic and others. Playlists of files (M3U) are not read here: m3u.rs.

use super::{
    Brought, MAX_SONGS, Song,
    archive::{self, Archive, MAX_ALL, MAX_ENTRY},
    export, table, xml,
};
use std::{
    collections::{HashMap, HashSet},
    io::{BufReader, Read, Seek},
    path::{Path, PathBuf},
};

/// What the files say, before the parts that need each other are put together.
#[derive(Default)]
pub struct Gather {
    pub out: Brought,
    /// Apple's songs: their number there, the song, whether it is a favourite.
    pub apple: Vec<(String, Song, bool)>,
    /// Apple's playlists: name, description, the numbers of their songs.
    pub apple_lists: Vec<(String, String, Vec<String>)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// It cannot be opened (another program holds it, it is not there any more).
    Closed,
    /// Nothing in it is music we can read.
    Unknown,
}

/// A file as text: UTF-8, UTF-16 (Excel's "Unicode text"), else the alphabet of this Windows.
pub fn text(b: &[u8]) -> String {
    let wide = |b: &[u8], big: bool| {
        let u: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| if big { u16::from_be_bytes(*c) } else { u16::from_le_bytes(*c) }).collect();
        String::from_utf16_lossy(&u)
    };
    match b {
        [0xff, 0xfe, rest @ ..] => wide(rest, false),
        [0xfe, 0xff, rest @ ..] => wide(rest, true),
        _ => crate::m3u::text(b),
    }
}

/// The files of a folder that may be a part of an export (a person often unpacks it first).
fn folder(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(d) = std::fs::read_dir(dir) else { return };
    let mut all: Vec<PathBuf> = d.flatten().map(|e| e.path()).collect();
    all.sort();
    for p in all {
        if out.len() >= 3000 {
            return;
        }
        if p.is_dir() {
            if depth < 6 {
                folder(&p, depth + 1, out);
            }
        } else if wanted(&p.to_string_lossy()) {
            out.push(p);
        }
    }
}

/// The kinds of files looked at inside an archive or a folder.
fn wanted(name: &str) -> bool {
    let low = name.to_lowercase();
    [".json", ".csv", ".tsv", ".xml", ".xlsx", ".zip"].iter().any(|x| low.ends_with(x)) && !low.contains("__macosx/")
}

/// Reads everything given. (Slow for a big export: never on the window's thread.)
pub fn read(paths: &[PathBuf]) -> Result<Brought, Why> {
    let mut all = Vec::new();
    for p in paths {
        if p.is_dir() { folder(p, 0, &mut all) } else { all.push(p.clone()) }
    }
    let (mut g, mut left, mut ours, mut opened) = (Gather::default(), MAX_ALL, false, all.is_empty());
    for p in &all {
        let Ok(mut f) = std::fs::File::open(p) else { continue };
        opened = true;
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut head = [0u8; 4];
        let n = f.read(&mut head).unwrap_or(0);
        if f.rewind().is_err() {
            continue;
        }
        if archive::is_zip(&head[..n]) {
            ours |= Archive::open(BufReader::new(f)).is_some_and(|mut z| zipped(&name, &mut z, 0, &mut left, &mut g));
        } else {
            let most = MAX_ENTRY.min(left);
            let mut b = Vec::new();
            if f.take(most as u64 + 1).read_to_end(&mut b).is_err() || b.len() > most {
                g.out.cut = true;
                continue;
            }
            left -= b.len();
            ours |= one(&name, &b, &mut g);
        }
    }
    if !opened {
        return Err(Why::Closed);
    }
    let out = finish(g);
    if ours && !out.is_empty() { Ok(out) } else { Err(Why::Unknown) }
}

fn zipped<R: Read + Seek>(name: &str, z: &mut Archive<R>, depth: u32, left: &mut usize, g: &mut Gather) -> bool {
    if z.entries.iter().any(|e| e.name.trim_start_matches('/') == "xl/workbook.xml") {
        let Some(sheets) = xml::workbook(z, left) else { return false };
        // (its name is the only thing that says whose it is)
        let deezer = name.to_lowercase().contains("deezer") || sheets.iter().any(|(n, _)| n.contains("listeningHistory") || n.contains("favoriteSong"));
        let mut ours = false;
        for (sheet, rows) in &sheets {
            ours |= table::read(sheet, rows, &mut g.out);
        }
        if ours && deezer {
            g.out.from = "Deezer";
        }
        return ours;
    }
    let mut ours = false;
    for i in 0..z.entries.len() {
        let n = z.entries[i].name.clone();
        if !wanted(&n) {
            continue;
        }
        let Some(b) = z.read(i, left) else {
            // (a file of numbers of several hundred megabytes, or damaged)
            g.out.cut = true;
            continue;
        };
        if archive::is_zip(&b) {
            if depth < 2
                && let Some(mut z) = archive::inside(b)
            {
                ours |= zipped(&n, &mut z, depth + 1, left, g);
            }
        } else {
            ours |= one(&n, &b, g);
        }
    }
    ours
}

fn one(name: &str, b: &[u8], g: &mut Gather) -> bool {
    let start = b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(b);
    match start.iter().find(|c| !c.is_ascii_whitespace()) {
        Some(b'{' | b'[') => export::read(start, g),
        Some(b'<') => match xml::itunes(&text(b)) {
            Some(x) => {
                join(&mut g.out, x);
                true
            }
            None => false,
        },
        Some(_) => {
            let (songs, artists) = (g.out.songs(), g.out.artists.len());
            let rows = table::csv(&text(b));
            let ours = table::read(name, &rows, &mut g.out);
            // (what has videos comes from YouTube)
            let videos = g.out.lists.iter().map(|l| &l.songs).chain([&g.out.liked, &g.out.library]).flatten().any(|s| s.yt.is_some());
            if ours && g.out.from.is_empty() && (videos && songs < g.out.songs() || g.out.songs() == songs && artists < g.out.artists.len()) {
                g.out.from = "YouTube Music";
            } else if ours && g.out.from.is_empty() && name.to_lowercase().contains("apple music") {
                g.out.from = "Apple Music";
            }
            ours
        }
        None => false,
    }
}

fn join(out: &mut Brought, b: Brought) {
    if !b.from.is_empty() {
        out.from = b.from;
    }
    out.liked.extend(b.liked);
    out.library.extend(b.library);
    out.lists.extend(b.lists);
    out.albums.extend(b.albums);
    out.artists.extend(b.artists);
    out.heard.extend(b.heard);
    out.cut |= b.cut;
}

/// What tells two songs apart.
fn same(s: &Song) -> String {
    s.yt.clone().unwrap_or_else(|| format!("{:x}", super::take::ident(&s.title, &s.artist)))
}

fn finish(g: Gather) -> Brought {
    let Gather { mut out, apple, apple_lists } = g;
    // Apple: the songs are in one file, the playlists in another with their numbers
    let by: HashMap<&str, &Song> = apple.iter().map(|(id, s, _)| (id.as_str(), s)).collect();
    for (name, desc, ids) in apple_lists {
        let songs: Vec<Song> = ids.iter().filter_map(|i| by.get(i.as_str()).map(|s| (*s).clone())).collect();
        if !songs.is_empty() && out.songs() < MAX_SONGS {
            out.lists.push(super::List { name, desc, songs, ..Default::default() });
        }
    }
    for (_, s, fav) in &apple {
        if *fav { out.liked.push(s.clone()) } else { out.library.push(s.clone()) }
    }
    // Takeout: the playlists only have the videos, the library has their names
    let known: HashMap<String, Song> = out.library.iter().filter_map(|s| Some((s.yt.clone()?, s.clone()))).collect();
    for s in out.lists.iter_mut().flat_map(|l| &mut l.songs).chain(&mut out.liked) {
        if s.title.is_empty()
            && let Some(k) = s.yt.as_ref().and_then(|y| known.get(y))
        {
            *s = Song { added: s.added, ..k.clone() };
        }
    }
    let mut seen = HashSet::new();
    out.liked.retain(|s| seen.insert(same(s)));
    // the rest of the library: what is nowhere else, once
    seen.extend(out.lists.iter().flat_map(|l| &l.songs).map(same));
    out.library.retain(|s| seen.insert(same(s)));
    for l in &mut out.lists {
        let mut seen = HashSet::new();
        l.songs.retain(|s| seen.insert(same(s)));
    }
    let mut seen = HashSet::new();
    out.albums.retain(|a| seen.insert((a.title.to_lowercase(), a.artist.to_lowercase())));
    let mut seen = HashSet::new();
    out.artists.retain(|a| seen.insert(a.title.to_lowercase()));
    // the newest, as many as the history keeps, oldest first; the short history and the long one tell the same songs
    out.heard.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.title.cmp(&b.title)));
    out.heard.dedup_by(|b, a| b.at.abs_diff(a.at) <= 60 && b.title == a.title && b.artist == a.artist);
    let old = out.heard.len().saturating_sub(crate::history::KEEP);
    out.heard.drain(..old);
    out
}

#[cfg(test)]
pub mod tests {
    use super::{super::archive::tests::pack, *};

    pub fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-music-accounts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn gave(name: &str, b: &[u8]) -> Result<Brought, Why> {
        let d = dir(name.split('.').next().unwrap());
        let p = d.join(name);
        std::fs::write(&p, b).unwrap();
        let r = read(&[p]);
        let _ = std::fs::remove_dir_all(&d);
        r
    }

    #[test]
    fn spotify_as_a_zip_or_as_its_files() {
        let z = pack(&[
            ("Spotify Account Data/YourLibrary.json", export::tests::LIBRARY.as_bytes()),
            ("Spotify Account Data/Playlist1.json", export::tests::PLAYLISTS.as_bytes()),
            ("Spotify Account Data/StreamingHistory_music_0.json", export::tests::HEARD.as_bytes()),
            ("Spotify Account Data/Userdata.json", br#"{"username":"someone","email":"a@b.c"}"#),
            ("Spotify Account Data/ReadMeFirst.pdf", b"%PDF"),
        ]);
        let b = gave("my_spotify_data.zip", &z).unwrap();
        assert_eq!((b.from, b.liked.len(), b.lists.len(), b.albums.len(), b.artists.len(), b.heard.len(), b.cut), ("Spotify", 1, 1, 1, 1, 1, false));
        // unpacked by the person: the folder itself
        let d = dir("folder");
        std::fs::create_dir_all(d.join("Spotify Account Data")).unwrap();
        std::fs::write(d.join("Spotify Account Data/YourLibrary.json"), export::tests::LIBRARY).unwrap();
        std::fs::write(d.join("photo.jpg"), b"x").unwrap();
        let b = read(std::slice::from_ref(&d)).unwrap();
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!((b.from, b.liked.len()), ("Spotify", 1));
    }

    /// Apple's export: archives inside the archive, the playlists by the numbers of their songs.
    #[test]
    fn apple_with_zips_inside() {
        let songs = r#"[{"Content Type":"Song","Track Identifier":11,"Title":"Sea","Artist":"Ana","Album":"Shore","Track Duration":201500,"Date Added To Library":"2024-02-29T12:30:45Z","Favorite Status - Track":"FAVORITE"},
          {"Content Type":"Song","Track Identifier":12,"Title":"Tide","Artist":"Ben","Track Like Rating":null},
          {"Content Type":"Song","Track Identifier":13,"Title":"Rock","Artist":"Cy"},{"Content Type":"Music Video","Track Identifier":14,"Title":"V","Artist":"D"}]"#;
        let lists = r#"[{"Container Type":"Playlist","Container Identifier":1,"Title":"Mix","Playlist Item Identifiers":[12,11,99]}]"#;
        let inner = pack(&[
            ("Apple Music Activity/Apple Music Library Tracks.json.zip", &pack(&[("Apple Music Library Tracks.json", songs.as_bytes())])),
            ("Apple Music Activity/Apple Music Library Playlists.json.zip", &pack(&[("Apple Music Library Playlists.json", lists.as_bytes())])),
        ]);
        let b = gave("Apple Media Services information.zip", &pack(&[("Apple Media Services information/Apple_Media_Services.zip", &inner)])).unwrap();
        assert_eq!((b.from, b.liked.len(), b.liked[0].dur), ("Apple Music", 1, 201.5));
        assert_eq!(b.lists[0].songs.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Tide", "Sea"]);
        assert_eq!(b.library.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Rock"]);
    }

    #[test]
    fn itunes_takeout_deezer() {
        assert_eq!(gave("Library.xml", xml::tests::ITUNES.as_bytes()).unwrap().from, "Apple Music");
        let z = pack(&[
            ("Takeout/YouTube et YouTube Music/playlists/Été-videos.csv", "ID vidéo,Date\ndQw4w9WgXcQ,2024-02-29T12:30:45+00:00\n".as_bytes()),
            (
                "Takeout/YouTube et YouTube Music/musique/titres.csv",
                "ID vidéo,Titre,Album,Artiste 1\ndQw4w9WgXcQ,Sea,Shore,Ana\nabcdefghi_1,Tide,Peaks,Ben\n".as_bytes(),
            ),
        ]);
        let b = gave("takeout.zip", &z).unwrap();
        assert_eq!((b.from, b.lists[0].songs[0].title.as_str(), b.library.len()), ("YouTube Music", "Sea", 1));
        assert!(b.lists[0].songs[0].added > 0);
        let x = xml::tests::book(&[("1_basicInfo", &[&["User"], &["me"]]), ("8_favoriteSong", &[&["Song Title", "Artist"], &["Sea", "Ana"]])]);
        let b = gave("deezer-data_1.xlsx", &x).unwrap();
        assert_eq!((b.from, b.liked.len()), ("Deezer", 1));
    }

    #[test]
    fn what_is_not_music_is_said_so() {
        assert_eq!(gave("a.zip", &pack(&[("b.txt", b"hello")])), Err(Why::Unknown));
        assert_eq!(gave("a.csv", b"Date,Amount\n1,2\n"), Err(Why::Unknown));
        assert_eq!(gave("a.exe", b"MZ\x90\0\x03"), Err(Why::Unknown));
        assert_eq!(gave("empty.json", b""), Err(Why::Unknown));
        assert_eq!(read(&[PathBuf::from("Z:\\nowhere\\x.zip")]), Err(Why::Closed));
        assert_eq!(text(b"\xff\xfeA\0\xe9\0"), "Aé");
    }

    /// An archive that holds itself many times over: read two floors deep, no more.
    #[test]
    fn zips_in_zips_end() {
        let mut z = pack(&[("YourLibrary.json", export::tests::LIBRARY.as_bytes())]);
        for _ in 0..6 {
            z = pack(&[("in.zip", &z)]);
        }
        assert_eq!(gave("deep.zip", &z), Err(Why::Unknown));
    }
}
