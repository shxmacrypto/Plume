//! Playlist files (M3U and M3U8): what most players write and read. Read: songs that are files (their place given from
//! the playlist's folder, or whole), YouTube and SoundCloud links. Written: UTF-8, files under the playlist's folder by
//! their place from it (the folder can be moved with its songs), songs of YouTube and SoundCloud as links.

use crate::{
    community::yt_id_ok,
    library::{Library, Track},
};
use std::path::{Component, Path, PathBuf, Prefix};

/// The biggest list read, and the most songs taken from it.
const MAX_BYTES: u64 = 8 << 20;
const MAX_SONGS: usize = 10_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    File(PathBuf),
    Yt(String),
    Page(String),
    /// A radio, another site, a place that is not opened: its text.
    Other(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub place: Place,
    pub title: String,
    pub artist: String,
    pub dur: f64,
}

impl Entry {
    /// How a song that could not be taken is told.
    pub fn label(&self) -> String {
        match (&self.title, &self.artist, &self.place) {
            (t, a, _) if !t.is_empty() && !a.is_empty() => format!("{t} — {a}"),
            (t, _, _) if !t.is_empty() => t.clone(),
            (_, _, Place::File(p)) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            (_, _, Place::Yt(s) | Place::Page(s) | Place::Other(s)) => s.chars().take(80).collect(),
        }
    }
}

pub fn is_list(p: &Path) -> bool {
    p.extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case("m3u8") || x.eq_ignore_ascii_case("m3u"))
}

/// The text of a list: UTF-8, else the alphabet of this Windows (what old players write in .m3u).
pub(crate) fn text(b: &[u8]) -> String {
    use windows::Win32::Globalization::{CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};
    let b = b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(b);
    if let Ok(s) = std::str::from_utf8(b) {
        return s.to_string();
    }
    if b.is_empty() {
        return String::new();
    }
    unsafe {
        let n = MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, None);
        let mut w = vec![0u16; n.max(0) as usize];
        let n = MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, Some(&mut w));
        String::from_utf16_lossy(&w[..n.max(0) as usize])
    }
}

/// The YouTube video of a link.
fn video(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let (host, path) = rest.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").or(host.strip_prefix("music.")).or(host.strip_prefix("m.")).unwrap_or(&host);
    let id = match host {
        "youtu.be" => path.split(['?', '#', '/']).next()?,
        "youtube.com" => match path.strip_prefix("shorts/") {
            Some(s) => s.split(['?', '#', '/']).next()?,
            None => path.split_once('?')?.1.split(['&', '#']).find_map(|p| p.strip_prefix("v="))?,
        },
        _ => return None,
    };
    yt_id_ok(id).then(|| id.to_string())
}

fn soundcloud(url: &str) -> bool {
    let host = url.strip_prefix("https://").and_then(|r| r.split('/').next()).unwrap_or("");
    matches!(host, "soundcloud.com" | "www.soundcloud.com" | "m.soundcloud.com")
}

pub(crate) fn percent(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The computer and share of a network place.
fn share(p: &Path) -> Option<String> {
    match p.components().next()? {
        Component::Prefix(x) => match x.kind() {
            Prefix::UNC(a, b) | Prefix::VerbatimUNC(a, b) => Some(format!("{}\\{}", a.to_string_lossy(), b.to_string_lossy()).to_lowercase()),
            _ => None,
        },
        _ => None,
    }
}

/// Where a line leads. A list comes from anywhere: a place on the network is only opened when the person's own music
/// (`known`), or the list itself, is on that very share.
fn place(line: &str, dir: &Path, known: &[PathBuf]) -> Place {
    let low = line.to_ascii_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") {
        return match video(line) {
            Some(id) => Place::Yt(id),
            None if soundcloud(line) => Place::Page(line.to_string()),
            None => Place::Other(line.to_string()),
        };
    }
    let written = if low.starts_with("file:///") { percent(&line[8..]) } else { line.to_string() };
    // (another protocol; not a drive letter)
    if written.contains("://") {
        return Place::Other(line.to_string());
    }
    let p = dir.join(written.replace('/', "\\"));
    let allowed = match p.components().next() {
        Some(Component::Prefix(x)) => match x.kind() {
            Prefix::Disk(_) | Prefix::VerbatimDisk(_) => true,
            Prefix::UNC(..) | Prefix::VerbatimUNC(..) => {
                let s = share(&p);
                share(dir) == s || known.iter().any(|k| share(k) == s)
            }
            _ => false,
        },
        _ => false,
    };
    // (Windows' devices: "CON", "a.mp3:stream")
    let plain = p.components().all(|c| !matches!(c, Component::Normal(n) if n.to_string_lossy().contains(':')));
    if allowed && plain { Place::File(p) } else { Place::Other(line.to_string()) }
}

/// The name the list gives itself, and its songs.
pub fn parse(bytes: &[u8], dir: &Path, known: &[PathBuf]) -> (Option<String>, Vec<Entry>) {
    let t = text(bytes);
    let (mut name, mut out) = (None, Vec::new());
    let (mut title, mut artist, mut dur) = (String::new(), String::new(), 0.0);
    for line in t.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(c) = line.strip_prefix('#') {
            if let Some(n) = c.strip_prefix("PLAYLIST:") {
                name = Some(n.trim().chars().take(200).collect::<String>()).filter(|n| !n.is_empty());
            } else if let Some(i) = c.strip_prefix("EXTINF:") {
                // "123 key="value",Artist - Title"
                let (head, said) = i.split_once(',').unwrap_or((i, ""));
                dur = head.split([' ', '\t']).next().and_then(|d| d.parse::<f64>().ok()).filter(|d| d.is_finite() && *d > 0.0 && *d < 1e6).unwrap_or(0.0);
                let said: String = said.trim().chars().take(400).collect();
                (artist, title) = match said.split_once(" - ") {
                    Some((a, t)) => (a.trim().to_string(), t.trim().to_string()),
                    None => (String::new(), said),
                };
            }
            continue;
        }
        if out.len() == MAX_SONGS {
            break;
        }
        out.push(Entry { place: place(line, dir, known), title: std::mem::take(&mut title), artist: std::mem::take(&mut artist), dur });
        dur = 0.0;
    }
    (name, out)
}

pub struct Read {
    pub name: String,
    pub tracks: Vec<Track>,
    pub missing: Vec<String>,
}

/// Reads a list and the songs it names (their tags): slow when there are many.
pub fn read(path: &Path, known: &[PathBuf]) -> std::io::Result<Read> {
    if std::fs::metadata(path)?.len() > MAX_BYTES {
        return Err(std::io::Error::other("too big"));
    }
    let bytes = std::fs::read(path)?;
    let dir = std::path::absolute(path)?.parent().map(Path::to_path_buf).unwrap_or_default();
    let (name, entries) = parse(&bytes, &dir, known);
    let (mut tracks, mut missing) = (Vec::new(), Vec::new());
    for e in entries {
        let t = match &e.place {
            Place::File(p) => std::path::absolute(p).ok().and_then(|q| crate::library::peek_file(&q)),
            Place::Yt(id) => Some(Track { key: format!("yt:{id}"), yt: Some(id.clone()), ..streamed(&e, id) }),
            Place::Page(url) => Some(Track { key: format!("sc:{url}"), url: Some(url.clone()), ..streamed(&e, url) }),
            Place::Other(_) => None,
        };
        match t {
            Some(t) => tracks.push(t),
            None => missing.push(e.label()),
        }
    }
    let name = name.unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
    Ok(Read { name, tracks, missing })
}

fn streamed(e: &Entry, or: &str) -> Track {
    Track { title: if e.title.is_empty() { or.to_string() } else { e.title.clone() }, artist: e.artist.clone(), dur: e.dur, ..Default::default() }
}

/// The list of these songs, for a file put in `dir`; and how many had nothing to write (a file gone).
pub fn write(name: &str, keys: &[String], lib: &Library, dir: &Path) -> (String, usize) {
    let line = |s: &str| s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_string();
    let mut out = String::from("#EXTM3U\r\n");
    if !line(name).is_empty() {
        out.push_str(&format!("#PLAYLIST:{}\r\n", line(name)));
    }
    let mut left = 0;
    for t in keys.iter().filter_map(|k| lib.tracks.get(k)) {
        let place = if let Some(p) = t.path.as_ref().filter(|_| t.local()) {
            match p.strip_prefix(dir) {
                // (a name that begins with '#' would be read as a remark)
                Ok(r) if r.to_string_lossy().starts_with('#') => format!(".\\{}", r.display()),
                Ok(r) => r.display().to_string(),
                Err(_) => p.display().to_string(),
            }
        } else if let Some(id) = &t.yt {
            format!("https://music.youtube.com/watch?v={id}")
        } else if let Some(u) = &t.url {
            line(u)
        } else {
            left += 1;
            continue;
        };
        let (title, artist) = (line(&t.title), line(&t.artist));
        let said = if artist.is_empty() { title } else { format!("{artist} - {title}") };
        let secs = if t.dur > 0.0 { t.dur.round() as i64 } else { -1 };
        out.push_str(&format!("#EXTINF:{secs},{said}\r\n{place}\r\n"));
    }
    (out, left)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(p: &str) -> Place {
        Place::File(PathBuf::from(p))
    }

    #[test]
    fn lists_of_other_players_are_read() {
        let t = "\u{feff}#EXTM3U\r\n#PLAYLIST: Rainy days\r\n#EXTINF:187 tvg-id=\"x\",Mira Holt - Slow Harbour\r\nsub/été 1.mp3\r\n\r\n#EXTINF:-1,Alone\n..\\b.flac\nD:\\Music\\c.ogg\nfile:///D:/My%20Music/d%C3%A9.mp3\nhttps://music.youtube.com/watch?v=abcDEF12-_x&list=x\nhttps://youtu.be/abcDEF12-_y?t=3\nhttps://soundcloud.com/some/song\nhttp://radio.example/stream\nhttps://www.youtube.com/watch?v=short\n";
        let (name, e) = parse(t.as_bytes(), Path::new(r"C:\Lists"), &[]);
        assert_eq!(name.as_deref(), Some("Rainy days"));
        let places: Vec<Place> = e.iter().map(|e| e.place.clone()).collect();
        assert_eq!(
            places,
            vec![
                file(r"C:\Lists\sub\été 1.mp3"),
                file(r"C:\Lists\..\b.flac"),
                file(r"D:\Music\c.ogg"),
                file(r"D:\My Music\dé.mp3"),
                Place::Yt("abcDEF12-_x".into()),
                Place::Yt("abcDEF12-_y".into()),
                Place::Page("https://soundcloud.com/some/song".into()),
                Place::Other("http://radio.example/stream".into()),
                Place::Other("https://www.youtube.com/watch?v=short".into()),
            ]
        );
        assert_eq!((e[0].title.as_str(), e[0].artist.as_str(), e[0].dur), ("Slow Harbour", "Mira Holt", 187.0));
        assert_eq!((e[1].title.as_str(), e[1].artist.as_str(), e[1].dur), ("Alone", "", 0.0));
        assert_eq!(e[2].title, "", "a name is its own song's only");
        assert_eq!(e[2].label(), "c.ogg");
    }

    #[test]
    fn a_list_opens_no_place_it_should_not() {
        let dir = Path::new(r"C:\Lists");
        for bad in
            [r"\\far\music\a.mp3", "//far/music/a.mp3", "file://far/music/a.mp3", r"\\.\PhysicalDrive0", r"\\?\GLOBALROOT\x", "a.mp3:hidden", "smb://far/a.mp3"]
        {
            assert!(matches!(place(bad, dir, &[]), Place::Other(_)), "{bad}");
        }
        // the person's own share, or the list's
        let nas = [PathBuf::from(r"\\nas\music")];
        assert_eq!(place(r"\\NAS\Music\a.mp3", dir, &nas), file(r"\\NAS\Music\a.mp3"));
        assert!(matches!(place(r"\\nas\other\a.mp3", dir, &nas), Place::Other(_)));
        assert_eq!(place("a.mp3", Path::new(r"\\nas\music\lists"), &[]), file(r"\\nas\music\lists\a.mp3"));
        assert_eq!(parse(&[0xff, 0xfe, 0, b'\n', 0xe9], dir, &[]).1.len(), 2, "any bytes");
    }

    #[test]
    fn what_is_written_is_read_back() {
        let d = crate::files::tests::scratch("m3u");
        std::fs::create_dir_all(d.join("sub")).unwrap();
        let mut lib = Library::default();
        let mut keys = Vec::new();
        for name in ["sub\\Été 夜.wav", "#1 song.wav"] {
            let p = d.join(name);
            std::fs::write(&p, include_bytes!("testdata/tone.wav")).unwrap();
            keys.push(lib.upsert(crate::library::read_file(&p).unwrap()));
        }
        keys.push(lib.upsert(Track {
            key: "yt:abcDEF12-_x".into(),
            title: "Paper\nComet".into(),
            artist: "Lou Gravel".into(),
            dur: 200.4,
            yt: Some("abcDEF12-_x".into()),
            ..Default::default()
        }));
        keys.push(lib.upsert(Track { key: r"f:C:\gone.mp3".into(), title: "Gone".into(), path: Some(r"C:\plume-none\gone.mp3".into()), ..Default::default() }));
        let (text, left) = write("My\r\nlist", &keys, &lib, &d);
        assert_eq!(left, 1);
        assert!(
            text.contains("\r\nsub\\Été 夜.wav\r\n")
                && text.contains("#EXTINF:200,Lou Gravel - Paper Comet\r\nhttps://music.youtube.com/watch?v=abcDEF12-_x\r\n")
        );
        let list = d.join("My list.m3u8");
        std::fs::write(&list, &text).unwrap();
        let r = read(&list, &[]).unwrap();
        assert_eq!((r.name.as_str(), r.missing.len()), ("My  list", 0));
        assert_eq!(r.tracks.iter().map(|t| t.key.clone()).collect::<Vec<_>>(), keys[..3], "the same songs, not twins of them");
        let _ = std::fs::remove_dir_all(&d);
    }
}
