//! The person's music from elsewhere: a Spotify account, a ListenBrainz name, or the file a service gives
//! ("download my data"). What is read ends as `Brought`; `take` puts it in the library, `find` looks for each song
//! on YouTube Music in the background, `store` keeps the state (docs/ai/apps/music/internals-accounts.md).

pub mod archive;
pub mod export;
pub mod files;
pub mod find;
pub mod listenbrainz;
pub mod oauth;
pub mod spotify;
pub mod store;
pub mod table;
pub mod take;
pub mod web;
pub mod xml;

/// The most taken from one account or one file (a damaged or hostile file must not fill the memory).
pub const MAX_SONGS: usize = 100_000;
pub const MAX_LISTS: usize = 5_000;
/// The most songs of one playlist.
pub const MAX_LIST: usize = 20_000;
/// Longest title, artist, album or name kept.
const MAX_TEXT: usize = 300;

/// A song as the service names it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Seconds (0: not said).
    pub dur: f64,
    /// When the person added it (seconds since 1970, 0: not said).
    pub added: u64,
    /// The YouTube video, when the file gives it.
    pub yt: Option<String>,
    /// The recording's international code ("" when not said).
    pub isrc: String,
    pub cover: Option<String>,
    pub explicit: bool,
}

impl Song {
    /// Something to look for: a video, or a title and an artist.
    pub fn good(&self) -> bool {
        self.yt.is_some() || !self.title.is_empty() && !self.artist.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct List {
    /// What tells this playlist from the others at its service ("" for a file: its name does).
    pub id: String,
    pub name: String,
    pub desc: String,
    pub cover: Option<String>,
    pub songs: Vec<Song>,
}

/// A saved album (its title and artist) or a followed artist (its name, no artist).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Saved {
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub artist: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    /// Whose it is ("spotify", "file"...), once kept.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub from: String,
}

/// One song heard elsewhere.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    pub at: u64,
    /// Seconds.
    pub secs: u32,
    pub title: String,
    pub artist: String,
}

/// What an export holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Brought {
    /// The service, as it is named to the person ("" when the file does not say).
    pub from: &'static str,
    pub liked: Vec<Song>,
    /// Songs of the library that are neither liked nor in a playlist.
    pub library: Vec<Song>,
    pub lists: Vec<List>,
    pub albums: Vec<Saved>,
    pub artists: Vec<Saved>,
    pub heard: Vec<Heard>,
    /// Something was too big or damaged and was left out.
    pub cut: bool,
}

impl Brought {
    pub fn songs(&self) -> usize {
        self.liked.len() + self.library.len() + self.lists.iter().map(|l| l.songs.len()).sum::<usize>()
    }
    pub fn is_empty(&self) -> bool {
        self.songs() == 0 && self.albums.is_empty() && self.artists.is_empty() && self.heard.is_empty()
    }
}

/// Where a refresh was when it was cut (the app closed, the network lost): it goes on from there.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Job {
    /// 0: liked songs, 1: playlists, 2: albums, 3: artists.
    pub step: u8,
    /// How many of this step were already taken.
    pub at: usize,
}

/// What a refresh starts from.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub from: Job,
    /// Every liked song was read once: a page with nothing new is then the end.
    pub whole: bool,
    /// The liked songs already brought (`take::ident`).
    pub seen: std::collections::HashSet<u64>,
    /// The version of each playlist already brought: the same one is not read again.
    pub stamps: std::collections::HashMap<String, String>,
}

/// What an account gives, piece by piece: each is put in the library at once.
#[derive(Clone, Debug, PartialEq)]
pub enum Got {
    /// Liked songs, the newest first; how many were read so far, how many there are.
    Liked {
        songs: Vec<Song>,
        at: usize,
        all: usize,
    },
    /// Every liked song was read.
    LikedDone,
    /// One playlist, its version, its place among them.
    List {
        list: List,
        stamp: String,
        at: usize,
        all: usize,
    },
    /// A playlist the service does not let anybody read (its own).
    Closed {
        name: String,
    },
    Albums {
        albums: Vec<Saved>,
        at: usize,
        all: usize,
    },
    Artists {
        artists: Vec<Saved>,
        all: usize,
    },
    /// This step is over.
    Step(u8),
}

/// A text of a service or a file, as it is kept: one line, no control character, not longer than it can be.
pub fn clean(s: &str) -> String {
    let s: String = s.chars().take(MAX_TEXT * 4).map(|c| if c.is_control() { ' ' } else { c }).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TEXT).collect()
}

/// A description some services give as a piece of a web page: its words.
pub fn plain_html(s: &str) -> String {
    xml::Xml::new(s).filter_map(|p| if let xml::Piece::Text(t) = p { Some(t.into_owned()) } else { None }).collect::<Vec<_>>().join(" ")
}

/// A picture's address that can be asked for (https only, not endless).
pub fn picture(s: &str) -> Option<String> {
    (s.starts_with("https://") && s.len() < 600 && !s.contains(char::is_whitespace)).then(|| s.to_string())
}

/// An international recording code as it is written everywhere: twelve letters and digits.
pub fn isrc(s: &str) -> String {
    let c: String = s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_uppercase();
    if c.len() == 12 && c.as_bytes()[..2].iter().all(u8::is_ascii_alphabetic) && c.as_bytes()[5..].iter().all(u8::is_ascii_digit) { c } else { String::new() }
}

/// A date as services write it: "2024-03-01T12:30:45Z", "2024-03-01 12:30", "2024-03-01", or seconds since 1970.
/// (0: not a date.) Without a time zone it is read as UTC: a few hours change nothing here.
pub fn date(s: &str) -> u64 {
    let s = s.trim();
    let b = s.as_bytes();
    if b.len() == 10 && b.iter().all(u8::is_ascii_digit) {
        return s.parse().unwrap_or(0);
    }
    let n = |a: usize, z: usize| s.get(a..z).filter(|t| t.bytes().all(|c| c.is_ascii_digit())).and_then(|t| t.parse::<i64>().ok());
    let (Some(y), Some(m), Some(d)) = (n(0, 4), n(5, 7), n(8, 10)) else { return 0 };
    if !(1990..=2100).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) || b[4] != b[7] || !matches!(b[4], b'-' | b'/') {
        return 0;
    }
    let (h, mi, sec) = (n(11, 13).unwrap_or(0).min(23), n(14, 16).unwrap_or(0).min(59), n(17, 19).unwrap_or(0).min(59));
    // days since 1970 of a date of our calendar
    let (y2, m2) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y2 / 400;
    let of_era = y2 - era * 400;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + (153 * m2 + 2) / 5 + d - 1 - 719_468;
    (days * 86_400 + h * 3600 + mi * 60 + sec) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_codes() {
        assert_eq!(date("1990-01-01"), 631_152_000);
        assert_eq!(date("2024-02-29T12:30:45Z"), 1_709_209_845);
        assert_eq!(date("2023-04-01 08:05"), 1_680_336_300);
        assert_eq!(date("1709209845"), 1_709_209_845);
        for bad in ["", "yesterday", "2024-13-01", "20é4-01-01", "2024-01", "01/02/2024", "2024é01é01"] {
            assert_eq!(date(bad), 0, "{bad}");
        }
        assert_eq!(isrc("us-rc1-76-07839"), "USRC17607839");
        assert_eq!(isrc("not a code"), "");
        assert_eq!(isrc("ééééé"), "");
    }

    #[test]
    fn texts_are_one_short_line() {
        assert_eq!(clean("  A\tsong\r\n\u{0}here "), "A song here");
        assert_eq!(clean(&"é".repeat(5000)).chars().count(), MAX_TEXT);
        assert_eq!(picture("http://a/b.jpg"), None);
        assert!(picture("https://i.scdn.co/image/ab").is_some());
    }
}
