//! Songs that never came out (leaks, snippets, demos) are on YouTube only as other people's uploads: "Artist - Title
//! (Unreleased) [Prod. X]" on the channel of a stranger. Here is what such a title says: the real artist, the clean
//! title, the producer and what kind of recording it is; and which of many uploads are worth showing. Pure: nothing is
//! asked of anyone. The artist is never made up: one that is known (searched, or in the library) has to be written in
//! the title.

use serde::{Deserialize, Serialize};

/// What kind of recording an upload is, when it is not simply the song.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Unreleased,
    Snippet,
    Demo,
    Remix,
    /// Slowed down, sped up, pitched.
    Speed,
    Cover,
    Live,
    /// Written by a later version.
    #[serde(other)]
    Other,
}

impl Kind {
    /// The recording is not one that came out: nothing official may take its place.
    pub fn loose(self) -> bool {
        matches!(self, Kind::Unreleased | Kind::Snippet | Kind::Demo)
    }
    /// The word that says it in a title (lyrics are looked for with it: a demo is not the song).
    fn word(self) -> &'static str {
        match self {
            Kind::Unreleased | Kind::Other => "",
            Kind::Snippet => "Snippet",
            Kind::Demo => "Demo",
            Kind::Remix => "Remix",
            Kind::Speed => "Slowed",
            Kind::Cover => "Cover",
            Kind::Live => "Live",
        }
    }
}

/// What is kept with a song that is somebody's upload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Upload {
    pub kind: Kind,
    /// The channel it is on.
    #[serde(default)]
    pub by: String,
    /// Its title there.
    #[serde(default)]
    pub said: String,
    /// Who produced it, when the title says so.
    #[serde(default)]
    pub prod: String,
}

impl Upload {
    /// The title with the kind of recording in it, to compare with the songs of a lyrics site.
    pub fn whole_title(&self, title: &str) -> String {
        match self.kind.word() {
            "" => title.to_string(),
            w if fold(title).contains(&fold(w)) => title.to_string(),
            w => format!("{title} ({w})"),
        }
    }
}

/// What the title of a video says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Read {
    /// "Playboi Carti, Young Thug".
    pub artist: String,
    pub title: String,
    pub prod: String,
    pub kind: Option<Kind>,
    /// Not said outright, but written the way leaks are ("HQ remaster", "best version", a channel of leaks).
    pub hint: bool,
    /// A fan's own making, or not one song: AI voices, type beats, instrumentals, mixes, reactions.
    pub made: bool,
    /// How good the sound is said to be.
    pub sound: i32,
}

// ───────────────────────── letters and words ─────────────────────────

/// Letters drawn as mathematical signs ("𝐔𝐧𝐫𝐞𝐥𝐞𝐚𝐬𝐞𝐝", "𝕁𝕦𝕚𝕔𝕖"), full-width letters: the ordinary ones.
fn letter(c: char) -> char {
    let n = c as u32;
    match n {
        0x1d400..=0x1d6a3 => {
            let i = (n - 0x1d400) % 52;
            (if i < 26 { b'A' + i as u8 } else { b'a' + (i - 26) as u8 }) as char
        }
        0x1d7ce..=0x1d7ff => (b'0' + ((n - 0x1d7ce) % 10) as u8) as char,
        0xff01..=0xff5e => char::from_u32(n - 0xfee0).unwrap_or(c),
        // the holes of the mathematical alphabets
        0x210d => 'H',
        0x2115 => 'N',
        0x2119 => 'P',
        0x211a => 'Q',
        0x211d => 'R',
        0x2124 => 'Z',
        0x2102 => 'C',
        _ => c,
    }
}

/// Lower case, ordinary letters, no accents: to compare.
fn fold(s: &str) -> String {
    s.chars()
        .map(letter)
        .flat_map(char::to_lowercase)
        .filter(|c| !matches!(*c as u32, 0x300..=0x36f | 0x200b..=0x200f | 0x2060..=0x206f | 0xfe0f))
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' => 'e',
            'ì' | 'í' | 'î' | 'ï' | 'ı' => 'i',
            'ñ' | 'ń' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            'š' | 'ş' | '$' => 's',
            'ž' | 'ż' => 'z',
            '’' | '‘' | '`' | '´' => '\'',
            c => c,
        })
        .collect()
}

/// A name for comparing: letters and digits only ("TRAVI$ SCOTT" is "Travis Scott").
pub fn norm(s: &str) -> String {
    fold(s).chars().filter(|c| c.is_alphanumeric()).collect()
}

fn words(s: &str) -> Vec<String> {
    fold(s).split(|c: char| !c.is_alphanumeric() && c != '\'').map(|w| w.trim_matches('\'').to_string()).filter(|w| !w.is_empty()).collect()
}

/// Words that say it never came out.
const LOOSE: &[&str] = &[
    "unreleased",
    "unrealeased",
    "unrelased",
    "unrealesed",
    "unrealised",
    "unreleashed",
    "unrelease",
    "leak",
    "leaked",
    "leaking",
    "cdq",
    "throwaway",
    "throwaways",
    "unfinished",
    "scrapped",
    "unheard",
    "deleted",
    "inedit",
    "inedite",
    "inedits",
    "inedita",
    "inedito",
    "filtrado",
    "filtrada",
    "fuite",
    "fuitee",
    "unveroffentlicht",
    "geleakt",
    "niewydane",
    "слив",
    "неизданное",
    "未発表",
    "未公開",
    "미공개",
];
const SNIPPET: &[&str] = &["snippet", "snippets", "snipped", "extrait", "сниппет"];
const DEMO: &[&str] = &["demo", "demos", "maquette", "демо"];
const SPEED: &[&str] =
    &["sped", "slowed", "nightcore", "reverb", "8d", "432hz", "speedup", "spedup", "pitched", "chopped", "screwed", "accelere", "ralenti", "daycore"];
const REMIX: &[&str] = &["remix", "rmx", "bootleg", "flip"];
const COVER: &[&str] = &["cover", "covered", "covers", "covering", "reprise", "karaoke"];
const LIVE: &[&str] = &["live", "concert", "festival", "coachella", "performs", "performed", "performing", "tour", "listening"];

/// Words of a fan's own making, or of something that is not one song.
const MADE: &[&str] = &[
    "typebeat",
    "instrumental",
    "instrumentals",
    "remake",
    "remade",
    "recreated",
    "recreation",
    "reaction",
    "reacts",
    "reacting",
    "reagit",
    "mix",
    "mixes",
    "playlist",
    "playlists",
    "compilation",
    "compilaton",
    "mashup",
    "mashups",
    "concept",
    "unofficial",
    "fanmade",
    "tutorial",
    "karaoke",
    "hour",
    "hours",
    "heure",
    "heures",
    "minutes",
    "songs",
    "tracks",
    "titres",
    "sons",
    "leaks",
    "mixtape",
    "interview",
    "trailer",
    "documentary",
    "acapella",
    "acappella",
    "stems",
    "parody",
    "parodie",
    "tribute",
    "inspired",
    "podcast",
    "review",
    "explained",
    "ranking",
    "ranked",
    "tier",
    "samples",
    "tracklist",
    "medley",
    "lofi",
    "megamix",
    "transitions",
    "imagine",
    "fake",
    "amv",
    "prank",
    "gameplay",
    "unboxing",
    "vlog",
    "drumless",
    "bandlab",
];

/// Words around a song that say nothing of which song it is.
const NOISE: &[&str] = &[
    "official",
    "officiel",
    "officielle",
    "oficial",
    "audio",
    "video",
    "videoclip",
    "clip",
    "music",
    "mv",
    "lyric",
    "lyrics",
    "lyrcs",
    "paroles",
    "letra",
    "testo",
    "visualizer",
    "visualiser",
    "visual",
    "visuals",
    "hq",
    "hd",
    "lq",
    "4k",
    "8k",
    "1080p",
    "720p",
    "high",
    "low",
    "highest",
    "best",
    "quality",
    "qualite",
    "version",
    "final",
    "finished",
    "full",
    "complete",
    "new",
    "newest",
    "latest",
    "nouveau",
    "remaster",
    "remastered",
    "remasterd",
    "remastering",
    "mastered",
    "restored",
    "refined",
    "enhanced",
    "updated",
    "fixed",
    "mixing",
    "mastering",
    "song",
    "track",
    "rare",
    "very",
    "extended",
    "looped",
    "loop",
    "original",
    "exclusive",
    "exclu",
    "explicit",
    "clean",
    "era",
    "file",
    "files",
    "reupload",
    "reuploaded",
    "bass",
    "boosted",
    "filtered",
    "drop",
    "preview",
    "studio",
    "session",
    "intro",
    "outro",
    "subtitulado",
    "espanol",
    "perfection",
    "memo",
    "tiktok",
    "longer",
    "instagram",
    "ig",
    "prod",
];
/// Small words: between the others they say nothing either.
const SMALL: &[&str] = &["the", "a", "of", "in", "and", "with", "to", "from", "by", "it", "this", "is", "for", "on", "de", "le", "la", "et"];
const MONTHS: &[&str] = &[
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "jan",
    "feb",
    "mar",
    "apr",
    "jun",
    "jul",
    "aug",
    "sep",
    "sept",
    "oct",
    "nov",
    "dec",
];

fn has(list: &[&str], w: &str) -> bool {
    list.contains(&w)
}

/// A date or a year ("2024", "7.24.23" once cut in words); not a song's "808" nor its "7AM".
fn dated(w: &str) -> bool {
    (w.len() == 4 && (w.starts_with("19") || w.starts_with("20")) && w.bytes().all(|b| b.is_ascii_digit())) || has(MONTHS, w)
}

fn noise(w: &str) -> bool {
    has(NOISE, w) || dated(w) || w.starts_with('#')
}

fn marks(w: &str) -> bool {
    has(LOOSE, w) || has(SNIPPET, w) || has(DEMO, w)
}

/// "V7", "v2": a version of a song that came out in another one.
fn version_no(w: &str) -> bool {
    w.len() == 2 && w.starts_with('v') && w.as_bytes()[1].is_ascii_digit()
}

/// "AI" as written for a voice made by a machine (not the French "J'ai").
fn by_machine(s: &str) -> bool {
    let c: Vec<char> = s.chars().map(letter).collect();
    (0..c.len().saturating_sub(1)).any(|i| {
        let before = i.checked_sub(1).map(|j| c[j]);
        let end = c.get(i + 2).copied();
        // (and "IA", the same in French and Spanish)
        matches!((c[i], c[i + 1]), ('A', 'I') | ('I', 'A'))
            && before.is_none_or(|b| !b.is_alphanumeric() && !matches!(b, '\'' | '’' | '`'))
            && end.is_none_or(|e| !e.is_alphanumeric())
    }) || fold(s).contains("a.i.")
}

/// Two words side by side.
fn pair(w: &[String], a: &str, b: &str) -> bool {
    w.windows(2).any(|p| p[0] == a && p[1] == b)
}

// ───────────────────────── the parts of a title ─────────────────────────

/// Where a group ("(…)", "[…]", "*…*") was, in the text without them.
const HOLE: u32 = 0xe000;

/// The text with a mark where each group was, and the groups.
fn groups(s: &str) -> (String, Vec<String>) {
    let (mut out, mut inside, mut list) = (String::new(), String::new(), Vec::new());
    let mut depth = 0usize;
    let mut starred = false;
    let close = |inside: &mut String, list: &mut Vec<String>, out: &mut String| {
        if list.len() < 200 {
            if let Some(h) = char::from_u32(HOLE + list.len() as u32) {
                out.push(' ');
                out.push(h);
                out.push(' ');
            }
            list.push(std::mem::take(inside).trim().to_string());
        }
    };
    let stars = s.matches('*').count();
    let all: Vec<char> = s.chars().collect();
    let word = |i: Option<usize>| i.and_then(|i| all.get(i)).is_some_and(|c| c.is_alphanumeric());
    for (i, &c) in all.iter().enumerate() {
        match c {
            // ("F*ck")
            '*' if word(i.checked_sub(1)) && word(Some(i + 1)) => {
                if depth > 0 || starred {
                    inside.push(c)
                } else {
                    out.push(c)
                }
            }
            '(' | '[' | '{' | '（' | '【' | '〔' if !starred => {
                depth += 1;
                if depth > 1 {
                    inside.push(' ');
                }
            }
            ')' | ']' | '}' | '）' | '】' | '〕' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    close(&mut inside, &mut list, &mut out);
                } else {
                    inside.push(' ');
                }
            }
            // "*NEW LEAK*" (a star alone is only a star)
            '*' if depth == 0 && stars.is_multiple_of(2) => {
                if starred {
                    close(&mut inside, &mut list, &mut out);
                }
                starred = !starred;
            }
            '*' => {}
            c if depth > 0 || starred => inside.push(c),
            ')' | ']' | '}' => {}
            c => out.push(c),
        }
    }
    // one never closed
    if !inside.trim().is_empty() {
        close(&mut inside, &mut list, &mut out);
    }
    (out, list)
}

/// The parts between dashes, bars and the like. A dash inside a word ("T-Pain") is not one.
fn parts(s: &str) -> Vec<String> {
    let c: Vec<char> = s.chars().collect();
    let mut out = vec![String::new()];
    for (i, &x) in c.iter().enumerate() {
        let before = i.checked_sub(1).map(|j| c[j]).unwrap_or(' ');
        let after = c.get(i + 1).copied().unwrap_or(' ');
        let cut = match x {
            '|' | '│' | '•' | '~' | '·' | '⧸' => true,
            // (glued to a quote or a capital: 'Carti -"7AM"')
            '-' | '–' | '—' | '−' => before.is_whitespace() || after.is_whitespace(),
            '/' => before == '/' || after == '/',
            _ => false,
        };
        if cut {
            out.push(String::new());
        } else if let Some(l) = out.last_mut() {
            l.push(x);
        }
    }
    out.into_iter().map(|p| tidy(&p)).filter(|p| !p.is_empty()).collect()
}

fn tidy(s: &str) -> String {
    let t = s.split_whitespace().collect::<Vec<_>>().join(" ");
    t.trim_matches(|c: char| matches!(c, '-' | '–' | '—' | '|' | ',' | ';' | ':' | '/' | '~' | '_') || c.is_whitespace()).to_string()
}

/// Nothing but signs and pictures around the letters ("🔥 Song ✨").
fn undecorated(s: &str) -> String {
    let keep = |c: char| {
        let n = c as u32;
        !(matches!(n, 0x2190..=0x21ff | 0x2300..=0x27bf | 0x2b00..=0x2bff | 0x1f000..=0x1faff | 0xfe00..=0xfe0f | 0x200b..=0x200f | 0x2060..=0x206f | 0xfffc | 0x2070..=0x209f | 0x2200..=0x22ff | 0x02d0..=0x02ff | 0x1c00..=0x1c4f | 0xe0000..=0xe007f))
    };
    s.chars().filter(|c| keep(*c)).map(letter).collect()
}

enum Said {
    /// Nothing of the song: left out.
    Nothing,
    /// A part of the title.
    Title,
    Producer(String),
    With(String),
}

fn after_word<'a>(s: &'a str, starts: &[&str]) -> Option<&'a str> {
    let low = s.to_ascii_lowercase();
    starts.iter().find(|p| low.starts_with(**p)).map(|p| s[p.len()..].trim_start_matches(['.', ':', ' ']).trim())
}

const PROD: &[&str] = &["produced by ", "prod. by ", "prod by ", "prod.", "prod ", "prod:", "beat by ", "produit par "];
const WITH: &[&str] = &["featuring ", "feat. ", "feat ", "ft. ", "ft ", "feat.", "ft."];

/// "Whole Lotta Red V2 era", "ASTROWORLD throw away": when it was made, not its name.
fn of_an_era(w: &[String]) -> bool {
    w.last().is_some_and(|x| x == "era") || pair(w, "throw", "away")
}

/// What a group says.
fn said(g: &str) -> Said {
    if let Some(p) = after_word(g, PROD) {
        return Said::Producer(tidy(p));
    }
    if let Some(p) = after_word(g, WITH) {
        return Said::With(tidy(p));
    }
    let w = words(g);
    // "not real", "not a cover"
    if w.first().is_some_and(|f| f == "not") {
        return Said::Title;
    }
    let mark = w.iter().any(|x| marks(x) || has(SPEED, x)) || of_an_era(&w);
    // ("OG Version", "Remix", "Live at …": which one it is matters)
    if w.is_empty() || mark || w.iter().all(|x| noise(x) || has(SMALL, x)) && w.iter().any(|x| noise(x)) {
        return Said::Nothing;
    }
    Said::Title
}

/// Takes the words of a leak off the end (then off the start) of a part: "ROAR NEW UNRELEASED 7.24.23" is "ROAR".
fn bare(part: &str, leak: bool) -> String {
    let mut w: Vec<&str> = part.split_whitespace().collect();
    let idle = |x: &str| {
        let l = words(x);
        // (a sign alone, a date in figures)
        l.is_empty() || l.iter().all(|y| noise(y) || marks(y)) || (x.contains(['.', '/']) && x.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '/')))
    };
    let marked = |x: &str| words(x).iter().any(|y| marks(y));
    let run = w.iter().rev().take_while(|x| idle(x)).count();
    // (without a word of a leak: two such words at least, one of them surely of a video's name)
    let video = |x: &str| words(x).iter().any(|y| matches!(y.as_str(), "official" | "officiel" | "lyrics" | "paroles" | "audio" | "video" | "hq" | "hd"));
    let end = &w[w.len() - run..];
    // ("Song HQ": a word no song ends with)
    let sound = end.len() == 1 && words(end[0]).iter().all(|y| matches!(y.as_str(), "hq" | "hd" | "lq")) && !words(end[0]).is_empty();
    if run < w.len() && (end.iter().any(|x| marked(x)) || sound || end.len() > 1 && end.iter().any(|x| video(x))) {
        w.truncate(w.len() - run);
    }
    let run = w.iter().take_while(|x| idle(x)).count();
    if run < w.len() && w[..run].iter().any(|x| marked(x)) {
        w.drain(..run);
    }
    // (in the title of a leak, the year at the end is the leak's)
    if leak && w.len() > 1 && w.last().is_some_and(|x| x.len() == 4 && dated(x)) {
        w.pop();
    }
    // (who is tagged in it)
    w.retain(|x| !x.starts_with('@') || x.len() == 1);
    tidy(&w.join(" "))
}

const SEPS: &[&str] = &[
    " feat. ",
    " feat ",
    " ft. ",
    " ft ",
    " featuring ",
    " with ",
    " w/ ",
    " and ",
    " et ",
    " x ",
    " X ",
    " × ",
    " vs. ",
    " vs ",
    " + ",
    " & ",
    "&",
    ", ",
    ",",
    " / ",
    "/",
    ";",
];

/// The names in "A x B & C feat. D", each known one whole and written as it is known.
fn split_names(line: &str, known: &[String]) -> Vec<String> {
    if let Some(k) = known.iter().find(|k| norm(k) == norm(line)) {
        return vec![k.clone()];
    }
    let mut s = format!(" {line} ");
    let mut kept = Vec::new();
    // ("Tyler, The Creator")
    for k in known.iter().filter(|k| SEPS.iter().any(|x| k.contains(*x))) {
        if let Some((a, b)) = crate::nocase::find(&s, &k.to_lowercase()) {
            kept.push(k.clone());
            s.replace_range(a..b, &format!("\u{2}{}\u{2}", kept.len() - 1));
        }
    }
    for x in SEPS.iter().filter(|x| **x != " X ") {
        while let Some((a, b)) = crate::nocase::find(&s, x) {
            s.replace_range(a..b, "\u{1}");
        }
    }
    s.split('\u{1}')
        .map(tidy)
        .filter(|x| !x.is_empty())
        .map(|x| match x.strip_prefix('\u{2}').and_then(|r| r.strip_suffix('\u{2}')).and_then(|n| n.parse::<usize>().ok()) {
            Some(i) => kept.get(i).cloned().unwrap_or_default(),
            None => known.iter().find(|k| norm(k) == norm(&x)).cloned().unwrap_or(x),
        })
        .collect()
}

/// "Lana Del Rey-Black Beauty": the dash that ends (or begins) the artist's name is one between two parts.
fn unglued(s: &str, name: &str) -> String {
    let Some((a, b)) = crate::nocase::find(s, &name.to_lowercase()) else { return s.to_string() };
    let dash = |c: char| matches!(c, '-' | '–' | '—');
    if s[b..].starts_with(dash) && s[..a].trim_end_matches([' ', ']', ')']).chars().next_back().is_none_or(|c| !c.is_alphanumeric()) {
        format!("{} {}", &s[..b], &s[b..])
    } else if b == s.trim_end().len() && s[..a].ends_with(dash) {
        format!("{} {}", &s[..a], &s[a..])
    } else {
        s.to_string()
    }
}

/// "Song ft. X, Y": the song, and who is with.
fn without_feat(s: &str) -> (String, Option<String>) {
    let s = &format!("{s} ");
    let cut = [" feat. ", " feat ", " ft. ", " ft ", " featuring ", " w/ "].iter().filter_map(|k| crate::nocase::find(s, k)).min();
    match cut {
        Some((a, b)) if a > 0 => (tidy(&s[..a]), Some(tidy(&s[b..])).filter(|w| !w.is_empty())),
        _ => (s.trim_end().to_string(), None),
    }
}

/// "Song prod. X": the song, and who produced it.
fn without_prod(s: &str) -> (String, Option<String>) {
    let cut = [" prod. by ", " prod by ", " produced by ", " prod. ", " prod ", " prod.", " beat by "].iter().filter_map(|k| crate::nocase::find(s, k)).min();
    match cut {
        Some((a, b)) if a > 0 => (tidy(&s[..a]), Some(tidy(&s[b..]))),
        _ => (s.to_string(), None),
    }
}

/// A channel that is named after what it posts ("Travis Scott Leaks", "JuiceVault3").
fn of_leaks(channel: &str) -> bool {
    let c = norm(channel);
    ["leak", "unreleased", "unrlsd", "unrlsed", "unreleas3d", "vault", "snippet", "archive", "grail", "inedit", "unvaulted"].iter().any(|k| c.contains(k))
}

/// What a title says, when one of `known` (names as they are to be shown) is written in it as its artist. None: no
/// artist known in it, or no title left.
pub fn read(title: &str, channel: &str, known: &[String]) -> Option<Read> {
    let title = undecorated(title);
    let all = words(&title);
    if all.is_empty() || known.is_empty() {
        return None;
    }
    let mut r = Read::default();
    let no_cover = pair(&all, "not", "a") && pair(&all, "a", "cover") || pair(&all, "not", "cover");
    r.made = all.iter().any(|w| has(MADE, w))
        || by_machine(&title)
        || by_machine(channel)
        || pair(&all, "type", "beat")
        || pair(&all, "how", "to")
        || pair(&all, "fan", "made")
        || pair(&all, "full", "album")
        || pair(&all, "full", "mixtape");
    // the tags at the end ("#yeat #underground") are not of the title
    let clean = title.split_whitespace().filter(|w| !w.starts_with('#')).collect::<Vec<_>>().join(" ");
    let clean = known.iter().fold(clean, |s, k| unglued(&s, k));
    let (text, list) = groups(&clean);
    let mut feats: Vec<String> = Vec::new();
    let mut kept: Vec<Option<String>> = Vec::new();
    for g in &list {
        kept.push(match said(g) {
            Said::Nothing => None,
            Said::Title => Some(g.clone()),
            Said::Producer(p) => {
                if r.prod.is_empty() {
                    r.prod = p;
                }
                None
            }
            Said::With(p) => {
                feats.push(p);
                None
            }
        });
    }
    let hole = |c: char| (c as u32).checked_sub(HOLE).map(|i| i as usize).filter(|i| *i < list.len());
    let no_holes = |s: &str| tidy(&s.chars().filter(|c| hole(*c).is_none()).collect::<String>());
    // the parts, without those that say nothing of the song
    let mut segs: Vec<String> = Vec::new();
    for p in parts(&text) {
        let holes: String = p.chars().filter(|c| hole(*c).is_some()).collect();
        let core = no_holes(&p);
        let core = bare(&core, all.iter().any(|w| marks(w)));
        let w = words(&core);
        if of_an_era(&w) && !segs.is_empty()
            || w.iter().all(|x| noise(x) || marks(x) || has(SMALL, x))
                && (w.is_empty() || w.iter().any(|x| marks(x)) || !segs.is_empty() && w.iter().any(|x| noise(x)))
        {
            // (what was next to it in brackets stays with the part before)
            if let Some(l) = segs.last_mut() {
                l.push_str(&holes);
            }
            continue;
        }
        let (core, prod) = without_prod(&core);
        if let Some(p) = prod.filter(|_| r.prod.is_empty()) {
            r.prod = p;
        }
        segs.push(if holes.is_empty() { core } else { format!("{core} {holes}") });
    }
    let is_known = |n: &str| known.iter().any(|k| norm(k) == norm(n));
    let main_names = |s: &str| {
        let (head, with) = without_feat(&no_holes(s));
        (split_names(&head, known), with.map(|w| split_names(&w, known)).unwrap_or_default())
    };
    let mut by = segs.iter().position(|s| main_names(s).0.iter().any(|n| is_known(n)));
    let mut song: Option<String> = None;
    if by.is_none() && segs.len() == 1 {
        // "Song by Artist", and in a title that says it is a leak "Song Artist", "Artist Song"
        let s = segs[0].clone();
        let loose = all.iter().any(|w| marks(w));
        for k in known {
            let Some(end) = strip_end(&no_holes(&s), k) else { continue };
            let sung = end.strip_suffix(" by").or(end.strip_suffix(" By")).or(end.strip_suffix(" BY"));
            if let Some(t) = sung.or(loose.then_some(end.as_str())).map(tidy).filter(|t| !t.is_empty()) {
                song = Some(t);
                r.artist = k.clone();
                break;
            }
        }
        if song.is_none() && loose {
            for k in known {
                if let Some(t) = strip_start(&no_holes(&s), k).filter(|t| !t.is_empty()) {
                    song = Some(t);
                    r.artist = k.clone();
                    break;
                }
            }
        }
        song.as_ref()?;
    }
    if by.is_none() && song.is_none() {
        // "Somebody - Song (feat. Artist)": the one written before the song is its artist
        let guest = feats.iter().any(|f| split_names(f, known).iter().any(|n| is_known(n))) || segs.iter().any(|s| main_names(s).1.iter().any(|n| is_known(n)));
        if !guest || segs.len() < 2 {
            return None;
        }
        by = Some(0);
    }
    if let Some(i) = by {
        let (mut names, with) = main_names(&segs[i]);
        names.extend(with);
        r.artist = names.join(", ");
        // (brackets next to the artist's name are of the song)
        let holes: String = segs[i].chars().filter(|c| hole(*c).is_some()).collect();
        let rest: Vec<String> = segs.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, s)| s.clone()).collect();
        song = Some(format!("{} {holes}", rest.join(" - ")));
    }
    let song = song?;
    let (head, with) = without_feat(&no_holes(&song));
    feats.extend(with);
    let head = unquoted(&head);
    // ("NEW … SNIPPET": no name of a song in it)
    let left = words(&head);
    if left.is_empty() || by.is_none() && left.iter().all(|w| noise(w) || marks(w) || has(SMALL, w)) {
        return None;
    }
    // "01 Lens": its number on somebody's list
    let head = match head.split_once(' ') {
        Some((n, rest)) if n.len() == 2 && n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit()) => tidy(rest),
        _ => head,
    };
    let mut out = head;
    for i in song.chars().filter_map(hole) {
        if let Some(Some(g)) = kept.get(i) {
            out.push_str(&format!(" ({g})"));
        }
    }
    let guests: Vec<String> = feats.iter().flat_map(|f| split_names(f, known)).filter(|n| !r.artist.split(", ").any(|a| norm(a) == norm(n))).collect();
    if !guests.is_empty() {
        out.push_str(&format!(" (feat. {})", guests.join(", ")));
    }
    r.title = out;
    // what it is. Words of the song's own bare name do not say it ("Live Forever", "Cover Girl")
    let own = words(r.title.split(" (").next().unwrap_or(""));
    let says = |list: &[&str]| all.iter().any(|w| has(list, w) && !own.contains(w));
    let og = all.iter().any(|w| w == "og") && ["version", "file", "verse", "mix", "leak", "audio", "og"].iter().any(|x| pair(&all, "og", x))
        || list.iter().any(|g| matches!(words(g).as_slice(), [w] if w == "og" || version_no(w)))
        || own.len() > 1 && own.last().is_some_and(|w| version_no(w));
    r.kind = if says(SPEED) || pair(&all, "speed", "up") {
        Some(Kind::Speed)
    } else if says(COVER) && !no_cover {
        Some(Kind::Cover)
    } else if says(REMIX) {
        Some(Kind::Remix)
    } else if says(SNIPPET) {
        Some(Kind::Snippet)
    } else if says(LIVE) && !says(LOOSE) {
        Some(Kind::Live)
    } else if says(DEMO) {
        Some(Kind::Demo)
    } else if says(LOOSE) || og {
        Some(Kind::Unreleased)
    } else {
        None
    };
    let any = |list: &[&str]| all.iter().any(|w| has(list, w));
    r.hint = r.kind.is_some_and(Kind::loose)
        || of_leaks(channel)
        || any(&["remaster", "remastered", "restored", "mastered", "grail", "alternate"])
        || pair(&all, "best", "version")
        || pair(&all, "best", "quality")
        || pair(&all, "final", "version")
        || pair(&all, "full", "version")
        || pair(&all, "full", "song")
        || pair(&all, "fixed", "mixing")
        || pair(&all, "throw", "away");
    r.sound = 2 * any(&["cdq"]) as i32
        + any(&["hq", "remaster", "remastered", "mastered", "restored", "highest", "studio"]) as i32
        + (pair(&all, "best", "quality") || pair(&all, "best", "version") || pair(&all, "high", "quality")) as i32
        + any(&["full", "finished", "complete"]) as i32
        - 2 * any(&["lq", "low", "looped", "loop", "filtered", "unfinished"]) as i32
        - any(&["extended", "sample", "bass", "boosted"]) as i32;
    Some(r)
}

/// The text without the name it ends with.
fn strip_end(s: &str, name: &str) -> Option<String> {
    let w: Vec<&str> = s.split_whitespace().collect();
    (1..w.len()).find(|i| norm(&w[*i..].join(" ")) == norm(name)).map(|i| w[..i].join(" "))
}

fn strip_start(s: &str, name: &str) -> Option<String> {
    let w: Vec<&str> = s.split_whitespace().collect();
    (1..w.len()).find(|i| norm(&w[..*i].join(" ")) == norm(name)).map(|i| tidy(&w[i..].join(" ")))
}

fn unquoted(s: &str) -> String {
    // (a title typed by hand often opens with one kind and closes with another)
    const DOUBLE: [char; 6] = ['"', '“', '”', '„', '«', '»'];
    let t = s.trim();
    for q in [&DOUBLE[..], &['\'']] {
        if let Some(x) = t.strip_prefix(q).and_then(|x| x.strip_suffix(q)).filter(|x| !x.contains(q)) {
            return tidy(x);
        }
    }
    tidy(t)
}

// ───────────────────────── which ones to show ─────────────────────────

/// A video found: its title, its channel, its length, how many times it was seen.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub id: String,
    pub title: String,
    pub channel: String,
    pub dur: f64,
    pub views: f64,
    /// YouTube Music says it is official (a clip, a song with its cover).
    pub official: bool,
    pub cover: Option<String>,
}

/// A name for the same song under several spellings: without its brackets.
fn bare_key(title: &str) -> String {
    let t = title.split(" (").next().unwrap_or(title).trim();
    let t = t.rsplit_once(' ').filter(|(_, v)| version_no(&fold(v))).map_or(t, |(a, _)| a);
    norm(t)
}

/// How many letters to change to make one of the other (at most `max`, more otherwise).
fn apart(a: &str, b: &str, max: usize) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().take(80).collect(), b.chars().take(80).collect());
    if a.len().abs_diff(b.len()) > max {
        return max + 1;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut left = i + 1;
        let mut corner = i;
        for (j, y) in b.iter().enumerate() {
            let up = row[j + 1];
            let here = (corner + (x != y) as usize).min(up + 1).min(left + 1);
            corner = up;
            row[j] = left;
            left = here;
        }
        row[b.len()] = left;
    }
    row[b.len()]
}

/// The same name, or a letter apart when it is long enough ("Margiela", "Margielaa"), or a word spelled otherwise in
/// a long one ("Thinkin Bout You", "Thinking About You").
fn close(a: &str, b: &str) -> bool {
    let n = a.chars().count().min(b.chars().count());
    a == b || n >= 7 && apart(a, b, 3) <= if n >= 13 { 3 } else { 1 }
}

/// "1.3M views" → 1300000.
pub fn views(s: &str) -> Option<f64> {
    let n = s.split_whitespace().next()?;
    s.to_lowercase().contains("view").then_some(())?;
    let (x, k) = match n.chars().last()? {
        'K' => (&n[..n.len() - 1], 1e3),
        'M' => (&n[..n.len() - 1], 1e6),
        'B' => (&n[..n.len() - 1], 1e9),
        _ => (n, 1.0),
    };
    x.replace(',', "").parse::<f64>().ok().map(|v| v * k)
}

/// The words typed ask for songs that never came out.
pub fn asked(typed: &str) -> bool {
    words(typed).iter().any(|w| marks(w))
}

/// The words typed without those that ask for a leak: what is left names the artist or the song.
pub fn plain(typed: &str) -> String {
    let left: Vec<&str> = typed.split_whitespace().filter(|w| !words(w).iter().any(|x| marks(x))).collect();
    left.join(" ")
}

/// These words typed are all in this song's names.
pub fn holds(typed: &str, title: &str, artist: &str) -> bool {
    let have = words(&format!("{title} {artist}"));
    words(typed).iter().filter(|w| !marks(w)).all(|w| have.contains(w))
}

/// What a song of the library that is somebody's upload really is: its artist, its title, and the rest. Only when its
/// title says outright that it never came out, and names an artist of the library. `names`: those (as `norm` gives
/// them, and as they are written).
pub fn tell(title: &str, channel: &str, names: &[(String, String)]) -> Option<(String, String, Upload)> {
    if !asked(title) {
        return None;
    }
    let whole = norm(title);
    let mut known: Vec<&(String, String)> = names.iter().filter(|(n, _)| n.chars().count() > 1 && whole.contains(n.as_str())).collect();
    known.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.cmp(b)));
    let known: Vec<String> = known.into_iter().map(|(_, k)| k.clone()).collect();
    let r = read(title, channel, &known)?;
    let kind = r.kind.filter(|k| k.loose())?;
    // (the artist's own channel: what it calls its song stays)
    if r.made || r.artist.split(", ").any(|a| norm(a) == norm(channel)) {
        return None;
    }
    Some((r.artist, r.title, Upload { kind, by: channel.to_string(), said: title.to_string(), prod: r.prod }))
}

/// The songs that never came out among these videos: each once, the best upload of it, by the artist `name` (alone,
/// with others or as a guest). `known`: other names to write as they are known; `official`: the titles of what the
/// artist did put out (a leak of a song that has come out since is not shown, its demo is).
pub fn pick(found: &[Seen], name: &str, known: &[String], official: &[String]) -> Vec<(Seen, Read)> {
    let mut names = vec![name.to_string()];
    names.extend(known.iter().filter(|k| norm(k) != norm(name)).cloned());
    let me = norm(name);
    sift(found, &names, official, |v, r| {
        let theirs = r.artist.split(", ").any(|a| norm(a) == me) || norm(&r.title).contains(&me);
        theirs && bare_key(&r.title) != me && !(v.official && (r.kind.is_none() || norm(&v.channel) == me))
    })
}

/// The same for a search: by one of the artists `names` (those of the songs found), said outright, and holding the
/// words typed.
pub fn among(found: &[Seen], typed: &str, names: &[String], official: &[String]) -> Vec<(Seen, Read)> {
    let mut out = sift(found, names, official, |v, r| {
        r.kind.is_some_and(Kind::loose) && !names.iter().any(|n| norm(n) == norm(&v.channel)) && holds(typed, &format!("{} {}", v.title, r.title), &r.artist)
    });
    out.truncate(8);
    out
}

fn sift(found: &[Seen], names: &[String], official: &[String], wanted: impl Fn(&Seen, &Read) -> bool) -> Vec<(Seen, Read)> {
    let out: Vec<String> = official.iter().map(|t| bare_key(t)).filter(|t| !t.is_empty()).collect();
    let mut list: Vec<(Seen, Read)> = Vec::new();
    for v in found {
        if v.dur < 40.0 || v.dur > 600.0 || v.views < 300.0 || list.iter().any(|(x, _)| x.id == v.id) {
            continue;
        }
        let Some(r) = read(&v.title, &v.channel, names) else { continue };
        let other = matches!(r.kind, Some(Kind::Remix | Kind::Speed | Kind::Cover | Kind::Live | Kind::Other));
        // (seconds of a song hardly anybody has seen: not worth a line)
        let scrap = r.kind == Some(Kind::Snippet) && v.views < 1500.0;
        if r.made || scrap || other || !wanted(v, &r) {
            continue;
        }
        let key = bare_key(&r.title);
        // (an earlier version of a song that came out is worth hearing: a demo, "OG version", "V2")
        let earlier = r.kind == Some(Kind::Demo)
            || r.kind == Some(Kind::Unreleased) && {
                let w = words(&r.title);
                w.iter().any(|x| x == "og" || version_no(x))
            };
        if key.is_empty() || !earlier && out.iter().any(|o| close(o, &key) || key.len() >= 5 && o.starts_with(&key)) {
            continue;
        }
        list.push((v.clone(), r));
    }
    // the same song uploaded ten times: together, by its name (or one of its two names: "Song (Other Name)")
    let mut sets: Vec<Vec<(Seen, Read)>> = Vec::new();
    for x in list {
        let k = bare_key(&x.1.title);
        let at = sets.iter().position(|s| {
            s.iter().any(|y| close(&bare_key(&y.1.title), &k) || inner(&y.1.title).contains(&k) || inner(&x.1.title).contains(&bare_key(&y.1.title)))
        });
        match at {
            Some(i) => sets[i].push(x),
            None => sets.push(vec![x]),
        }
    }
    let mut best: Vec<(f64, Seen, Read)> = Vec::new();
    for s in sets {
        // said outright by one of its uploads, or written the way leaks are
        if !s.iter().any(|x| x.1.kind.is_some() || x.1.hint) {
            continue;
        }
        let all: f64 = s.iter().map(|x| x.0.views).sum();
        let worth = |x: &(Seen, Read)| {
            let snippet = x.1.kind == Some(Kind::Snippet) || x.0.dur < 75.0;
            x.1.sound as f64 * 0.6 + (x.0.views + 1.0).log10() - if snippet { 6.0 } else { 0.0 } + if x.1.kind.is_some() { 0.5 } else { 0.0 }
        };
        let Some((v, mut r)) = s.into_iter().max_by(|a, b| worth(a).total_cmp(&worth(b))) else { continue };
        let snippet = r.kind == Some(Kind::Snippet);
        r.kind = r.kind.or(Some(Kind::Unreleased));
        best.push((if snippet { all / 1e6 } else { all }, v, r));
    }
    best.sort_by(|a, b| b.0.total_cmp(&a.0));
    best.into_iter().map(|(_, v, r)| (v, r)).collect()
}

/// The names in the brackets of a title.
fn inner(title: &str) -> Vec<String> {
    title.split(" (").skip(1).map(|g| norm(g.trim_end_matches(')'))).filter(|g| g.len() > 3).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(n: &[&str]) -> Vec<String> {
        n.iter().map(|x| x.to_string()).collect()
    }

    /// Titles as they are on YouTube (read on 2026-12-29).
    #[test]
    fn what_a_title_says() {
        use Kind::*;
        for (title, channel, who, artist, song, kind) in [
            ("Juice WRLD - Truth No Dare (Unreleased) [Prod. Max Chris]", "Max Chris", "Juice WRLD", "Juice WRLD", "Truth No Dare", Some(Unreleased)),
            ("Cursed - Juice WRLD (Unreleased)", "Aidespade", "Juice WRLD", "Juice WRLD", "Cursed", Some(Unreleased)),
            ("Juice WRLD- Outer Space (UNRELEASED)", "SixEyesLeaks", "Juice WRLD", "Juice WRLD", "Outer Space", Some(Unreleased)),
            (
                "Lil Uzi Vert & Playboi Carti - Sauce Real Hard (New Leak Full CDQ Song)",
                "x",
                "Playboi Carti",
                "Lil Uzi Vert, Playboi Carti",
                "Sauce Real Hard",
                Some(Unreleased),
            ),
            ("PLAYBOI CARTI ~ BANDO (PROD. YUGEN X TA2CUTE) [DELETED]", "x", "Playboi Carti", "Playboi Carti", "BANDO", Some(Unreleased)),
            ("Playboi Carti - PHANTOM | MUSIC V1 ERA", "[cartileaks]", "Playboi Carti", "Playboi Carti", "PHANTOM", None),
            ("Playboi Carti - ATL (In Line) (Snippet) (2019)", "TEAM RED Archive", "Playboi Carti", "Playboi Carti", "ATL (In Line)", Some(Snippet)),
            ("Thinking about you - Frank Ocean (Snippet)", "x", "Frank Ocean", "Frank Ocean", "Thinking about you", Some(Snippet)),
            ("Travis Scott - Escape Plan (snippet) HQ*", "x", "Travis Scott", "Travis Scott", "Escape Plan", Some(Snippet)),
            ("Lana Del Rey - National Anthem (Demo)", "x", "Lana Del Rey", "Lana Del Rey", "National Anthem", Some(Demo)),
            (
                "Travis Scott - LOST FOREVER (OG Version) ft. Westside Gunn & James Blake",
                "x",
                "Travis Scott",
                "Travis Scott",
                "LOST FOREVER (OG Version) (feat. Westside Gunn, James Blake)",
                Some(Unreleased),
            ),
            ("TRAVI$ SCOTT - Paper Boat (Leaked)", "x", "Travis Scott", "Travis Scott", "Paper Boat", Some(Unreleased)),
            ("Nekfeu Feat. Alpha Wann - A Force de Vivre Mal [INEDIT]", "x", "Nekfeu", "Nekfeu, Alpha Wann", "A Force de Vivre Mal", Some(Unreleased)),
            // another take of the song, never called unreleased
            ("XXXTENTACION - Night (Slowed + Reverb) unreleased", "x", "XXXTENTACION", "XXXTENTACION", "Night", Some(Speed)),
            ("Juice WRLD - Paper Boat (Unreleased) (Kettle Remix)", "x", "Juice WRLD", "Juice WRLD", "Paper Boat (Kettle Remix)", Some(Remix)),
            ("Frank Ocean - Rushes (cover)", "x", "Frank Ocean", "Frank Ocean", "Rushes (cover)", Some(Cover)),
            // the song's own words
            ("Oasis - Live Forever", "x", "Oasis", "Oasis", "Live Forever", None),
        ] {
            let r = read(title, channel, &known(&[who])).unwrap_or_else(|| panic!("nothing read in {title}"));
            assert_eq!((r.artist.as_str(), r.title.as_str(), r.kind), (artist, song, kind), "{title}");
            assert!(!r.made, "{title}");
        }
        assert_eq!(read("Juice WRLD - Truth No Dare (Unreleased) [Prod. Max Chris]", "x", &known(&["Juice WRLD"])).unwrap().prod, "Max Chris");
    }

    /// The artist is one that is known AND written in the title: never made up.
    #[test]
    fn no_artist_is_made_up() {
        for title in ["Somebody Else - Paper Boat (Unreleased)", "New unreleased song", "unreleased", "", "Juice WRLDS - Paper Boat (Unreleased)"] {
            assert_eq!(read(title, "Juice WRLD leaks", &known(&["Juice WRLD"])), None, "{title}");
        }
        assert_eq!(read("Juice WRLD - Paper Boat (Unreleased)", "x", &[]), None);
    }

    #[test]
    fn a_fans_own_making() {
        let k = known(&["Damso", "Playboi Carti", "Ninho"]);
        for (title, channel) in [
            ("DAMSO – DÉMONS & DÉSIRS (AI Fan-Made Music) 2026", "x"),
            ("Damso - Mauvaise Étoile (Exclu 2026) (Fan Made)", "x"),
            ("DAMSO - Brûle-moi (Inédit)", "Ghost Prod IA"),
            ("Ninho - Seul au Sommet (Leak) (FanMade)", "x"),
            ("[FREE] Playboi Carti - Type Beat (Unreleased)", "x"),
            ("Playboi Carti - Paper Boat (Instrumental) (Unreleased)", "x"),
            ("Playboi Carti - Paper Boat (Unreleased) (Remake)", "x"),
            ("Playboi Carti - Paper Boat (AI Cover)", "x"),
            ("Playboi Carti - Unreleased Mix (1 hour)", "x"),
        ] {
            assert!(read(title, channel, &k).is_some_and(|r| r.made), "{title}");
        }
        // (the French "J'ai" is not a machine)
        assert!(!read("Ninho - J'AI PAYÉ CASH (Inédit)", "x", &k).unwrap().made);
    }

    fn seen(id: &str, title: &str, views: f64, dur: f64) -> Seen {
        Seen { id: id.into(), title: title.into(), channel: "somebody".into(), dur, views, ..Default::default() }
    }

    #[test]
    fn each_song_once_and_the_best_of_it() {
        let found = [
            seen("a", "Juice WRLD - Night Drive (Unreleased)", 9e5, 180.0),
            seen("b", "Juice WRLD - Night Drive (Unreleased) (CDQ)", 5e5, 181.0),
            seen("c", "Juice WRLD - Night Drive (Snippet)", 9e6, 45.0),
            seen("d", "Juice WRLD - Night Drives (Leak)", 1e4, 180.0),
            // it came out since; its demo did not
            seen("e", "Juice WRLD - Harbour Lights (Unreleased)", 5e6, 200.0),
            seen("f", "Juice WRLD - Harbour Lights (Demo)", 5e4, 200.0),
            // of a fan, of another artist, hardly seen, a whole mix
            seen("g", "Juice WRLD - Kettle (Unreleased) (AI cover)", 5e6, 200.0),
            seen("h", "Somebody - Kettle (Unreleased)", 5e6, 200.0),
            seen("i", "Juice WRLD - Paper Boat (Unreleased)", 20.0, 200.0),
            seen("j", "Juice WRLD - Paper Boat (Unreleased)", 5e6, 2000.0),
        ];
        let got = pick(&found, "Juice WRLD", &[], &known(&["Harbour Lights"]));
        let ids: Vec<&str> = got.iter().map(|(v, _)| v.id.as_str()).collect();
        assert_eq!(ids, ["b", "f"], "{got:?}");
        assert_eq!((got[0].1.title.as_str(), got[1].1.kind), ("Night Drive", Some(Kind::Demo)));
        // a search: only what holds the words typed
        let names = known(&["Juice WRLD"]);
        let got = among(&found, "juice wrld night drive unreleased", &names, &[]);
        assert_eq!(got.iter().map(|(v, _)| v.id.as_str()).collect::<Vec<_>>(), ["b"]);
        assert!(among(&found, "another song leak", &names, &[]).is_empty());
        assert_eq!((unquoted("“Kettle\""), unquoted("\"Kettle\" and \"Lamp\"")), ("Kettle".to_string(), "\"Kettle\" and \"Lamp\"".to_string()));
        assert_eq!((plain("juice wrld snippet"), plain("nekfeu inédit"), plain("unreleased")), ("juice wrld".to_string(), "nekfeu".to_string(), String::new()));
        assert!(asked("juice wrld unreleased") && asked("nekfeu inédit") && !asked("juice wrld lucid dreams"));
    }

    #[test]
    fn an_upload_of_the_library() {
        let names: Vec<(String, String)> = ["Juice WRLD", "Ye", "Damso", "Max"].iter().map(|n| (norm(n), n.to_string())).collect();
        let (artist, title, up) = tell("Juice WRLD - Truth No Dare (Unreleased) [Prod. Max Chris]", "Max Chris", &names).unwrap();
        assert_eq!((artist.as_str(), title.as_str()), ("Juice WRLD", "Truth No Dare"));
        assert_eq!(
            up,
            Upload {
                kind: Kind::Unreleased,
                by: "Max Chris".into(),
                said: "Juice WRLD - Truth No Dare (Unreleased) [Prod. Max Chris]".into(),
                prod: "Max Chris".into()
            }
        );
        // nothing says it, nobody known is in it, a fan's, the artist's own channel, a remix: left as they are
        for (title, by) in [
            ("Juice WRLD - Truth No Dare", "x"),
            ("Kettle - Truth No Dare (Unreleased)", "x"),
            ("Juice WRLD - Truth No Dare (Unreleased) (AI)", "x"),
            ("Juice WRLD - Truth No Dare (Demo)", "Juice WRLD"),
            ("Juice WRLD - Truth No Dare (Unreleased) (Remix)", "x"),
        ] {
            assert_eq!(tell(title, by, &names), None, "{title}");
        }
    }

    #[test]
    fn the_title_lyrics_are_looked_for_with() {
        let up = |kind| Upload { kind, by: String::new(), said: String::new(), prod: String::new() };
        assert_eq!(up(Kind::Demo).whole_title("National Anthem"), "National Anthem (Demo)");
        assert_eq!(up(Kind::Demo).whole_title("National Anthem (Demo 2)"), "National Anthem (Demo 2)");
        assert_eq!(up(Kind::Unreleased).whole_title("Cursed"), "Cursed");
    }

    #[test]
    fn how_many_views() {
        assert_eq!((views("1.3M views"), views("549K views"), views("300 views"), views("3:45")), (Some(1.3e6), Some(549e3), Some(300.0), None));
    }
}
