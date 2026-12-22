//! Subtitles from an .srt or .vtt file next to the video ("Movie.srt", "Movie.en.srt", "Movie.fr.vtt"…).

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// "00:01:02,500" → 62.5
fn time(s: &str) -> Option<f64> {
    let s = s.trim();
    let (hms, ms) = s.split_once([',', '.']).unwrap_or((s, "0"));
    let mut parts = hms.split(':').map(|p| p.trim().parse::<f64>());
    let (h, m, sec) = match (parts.next(), parts.next(), parts.next()) {
        (Some(Ok(h)), Some(Ok(m)), Some(Ok(s))) => (h, m, s),
        (Some(Ok(m)), Some(Ok(s)), None) => (0.0, m, s),
        _ => return None,
    };
    let digits: String = ms.chars().take_while(|c| c.is_ascii_digit()).collect();
    let frac = if digits.is_empty() { 0.0 } else { digits.parse::<f64>().ok()? / 10f64.powi(digits.len() as i32) };
    Some(h * 3600.0 + m * 60.0 + sec + frac)
}

/// Removes <i>, <b>, <font …> and {\an8}-style marks; "&amp;", "&lt;"… (WebVTT) become their characters.
fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth = 0i32;
    let mut brace = false;
    for ch in s.chars() {
        match ch {
            '<' => depth += 1,
            '>' if depth > 0 => depth -= 1,
            '{' => brace = true,
            '}' if brace => brace = false,
            _ if depth == 0 && !brace => out.push(ch),
            _ => {}
        }
    }
    let mut out = out.trim().to_string();
    if out.contains('&') {
        // ("&amp;" last: "&amp;lt;" is the text "&lt;")
        for (mark, c) in [("&lt;", "<"), ("&gt;", ">"), ("&nbsp;", "\u{a0}"), ("&lrm;", "\u{200e}"), ("&rlm;", "\u{200f}"), ("&amp;", "&")] {
            out = out.replace(mark, c);
        }
    }
    out
}

/// "00:00:01,000 --> 00:00:02,500 X1:0" → (1.0, 2.5).
fn timing(line: &str) -> Option<(f64, f64)> {
    let (a, b) = line.split_once("-->")?;
    Some((time(a)?, time(b.split_whitespace().next().unwrap_or(""))?))
}

pub fn parse(text: &str) -> Vec<Cue> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = vec![];
    let finish = |cue: Option<(f64, f64, Vec<&str>)>, cues: &mut Vec<Cue>| {
        let Some((start, end, lines)) = cue else { return };
        let body = lines.into_iter().map(clean).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
        if !body.is_empty() && end > start {
            cues.push(Cue { start, end, text: body });
        }
    };
    // read line by line: a timing line starts a cue, a blank line (spaces count as blank) ends it; the number line
    // before a timing is skipped, even when no blank line came before it
    let mut cur: Option<(f64, f64, Vec<&str>)> = None;
    for line in text.lines().map(str::trim_end) {
        if let Some((start, end)) = timing(line) {
            if let Some(c) = &mut cur
                && c.2.last().is_some_and(|l| l.trim().chars().all(|ch| ch.is_ascii_digit()))
            {
                c.2.pop();
            }
            finish(cur.take(), &mut cues);
            cur = Some((start, end, vec![]));
        } else if line.trim().is_empty() {
            finish(cur.take(), &mut cues);
        } else if let Some(c) = &mut cur {
            c.2.push(line);
        }
    }
    finish(cur, &mut cues);
    cues.sort_by(|a, b| a.start.total_cmp(&b.start));
    cues
}

/// Windows-1252's characters at 0x80…0x9F (the other bytes are Latin-1's).
const CP1252: [char; 32] = [
    '\u{20AC}', '\u{81}', '\u{201A}', '\u{192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{2C6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}',
    '\u{8D}', '\u{17D}', '\u{8F}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{2DC}', '\u{2122}',
    '\u{161}', '\u{203A}', '\u{153}', '\u{9D}', '\u{17E}', '\u{178}',
];

/// The text of a subtitle file: UTF-8, UTF-16 with its mark, else Windows-1252 (older files).
fn text_of(bytes: Vec<u8>) -> String {
    let utf16 = |rest: &[u8], le: bool| {
        let units = rest.as_chunks::<2>().0.iter().map(|&c| if le { u16::from_le_bytes(c) } else { u16::from_be_bytes(c) });
        char::decode_utf16(units).map(|c| c.unwrap_or('\u{FFFD}')).collect()
    };
    match bytes.as_slice() {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, true),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, false),
        _ => match String::from_utf8(bytes) {
            Ok(s) => s,
            Err(e) => e.into_bytes().iter().map(|&b| if (0x80..0xA0).contains(&b) { CP1252[b as usize - 0x80] } else { b as char }).collect(),
        },
    }
}

/// Reads an .srt or .vtt file.
pub fn load(path: &Path) -> Vec<Cue> {
    let Ok(bytes) = std::fs::read(path) else { return vec![] };
    parse(&text_of(bytes))
}

/// The text shown at `t` (several cues can overlap).
pub fn at(cues: &[Cue], t: f64) -> Option<String> {
    let shown: Vec<&str> = cues.iter().take_while(|c| c.start <= t).filter(|c| c.end > t).map(|c| c.text.as_str()).collect();
    (!shown.is_empty()).then(|| shown.join("\n"))
}

/// Subtitle files next to a video: same name, any language suffix, except those of another video of the folder
/// whose name goes further ("Movie.part2.srt" is for "Movie.part2.mp4", not for "Movie.mp4").
pub fn find(video: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(stem)) = (video.parent(), video.file_stem()) else { return vec![] };
    let of = |stem: &str| format!("{}.", stem.to_lowercase());
    let mine = of(&stem.to_string_lossy());
    let files: Vec<PathBuf> = std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    let others: Vec<String> = files
        .iter()
        .filter(|p| crate::image::is_video(p))
        .filter_map(|p| p.file_stem().map(|s| of(&s.to_string_lossy())))
        .filter(|s| s.len() > mine.len() && s.starts_with(&mine))
        .collect();
    let mut out: Vec<PathBuf> = files
        .into_iter()
        .filter(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            (name.ends_with(".srt") || name.ends_with(".vtt")) && name.starts_with(&mine) && !others.iter().any(|o| name.starts_with(o))
        })
        .collect();
    out.sort();
    out
}

/// "Movie.fr.srt" → "fr" ; "Movie.srt" → "".
pub fn label(video: &Path, srt: &Path) -> String {
    let stem = video.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let name = srt.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    name.get(stem.len()..).unwrap_or("").trim_start_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_srt() {
        let s = "\u{feff}1\r\n00:00:01,000 --> 00:00:02,500\r\n<i>Hello</i>\r\nthere\r\n\r\n2\r\n00:00:03.250 --> 00:00:04,000 X1:0\r\n{\\an8}Top\r\n";
        let c = parse(s);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].text, "Hello\nthere");
        assert_eq!(c[1].start, 3.25);
        assert_eq!(c[1].text, "Top");
        assert_eq!(at(&c, 1.5).as_deref(), Some("Hello\nthere"));
        assert_eq!(at(&c, 2.7), None);
    }

    /// Files as they are found: a separator line holding spaces, a missing blank line between two cues.
    #[test]
    fn parses_untidy_srt() {
        let spaces = "1\n00:00:01,000 --> 00:00:02,000\nHello\n  \n2\n00:00:03,000 --> 00:00:04,000\nWorld\n";
        let c = parse(spaces);
        assert_eq!(c.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["Hello", "World"], "{c:?}");
        let tight = "1\n00:00:01,000 --> 00:00:02,000\nHello\n2\n00:00:03,000 --> 00:00:04,000\nWorld\n";
        let c = parse(tight);
        assert_eq!(c.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["Hello", "World"], "{c:?}");
        assert_eq!(at(&c, 3.5).as_deref(), Some("World"));
        // a line of text that is only a number stays when no timing follows it
        let number = "1\n00:00:01,000 --> 00:00:02,000\nThe answer is\n42\n\n2\n00:00:03,000 --> 00:00:04,000\nYes\n";
        let c = parse(number);
        assert_eq!(c.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["The answer is\n42", "Yes"], "{c:?}");
    }

    /// WebVTT: a heading, notes, styles, names for the cues, times without hours, settings after them.
    #[test]
    fn parses_vtt() {
        let s = "WEBVTT - film\nKind: captions\n\nNOTE\nmade by hand\n\nSTYLE\n::cue { color: red }\n\nintro\n00:01.000 --> 00:02.500 align:start position:10%\n<v Ann>Fish &amp; chips\n&lt;loud&gt;\n\n01:00:03.000 --> 01:00:04.000\nEnd &amp;lt;\n";
        let c = parse(s);
        assert_eq!(c.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["Fish & chips\n<loud>", "End &lt;"], "{c:?}");
        assert_eq!((c[0].start, c[0].end, c[1].start), (1.0, 2.5, 3603.0));
    }

    /// Older files written in Windows-1252, and files saved as UTF-16 ("Unicode" in old Notepad).
    #[test]
    fn reads_older_encodings() {
        let dir = std::env::temp_dir().join(format!("plume-media-srt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cp = dir.join("a.srt");
        std::fs::write(&cp, b"1\r\n00:00:01,000 --> 00:00:02,000\r\nC\x92est l\x85 \x93oui\x94 \x80 \xe9t\xe9\r\n").unwrap();
        let text = "1\r\n00:00:01,000 --> 00:00:02,000\r\nC\u{2019}est l\u{e0} \u{e9}t\u{e9}\r\n";
        let le = dir.join("b.srt");
        let mut b = vec![0xFF, 0xFE];
        b.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        std::fs::write(&le, b).unwrap();
        let be = dir.join("c.srt");
        let mut b = vec![0xFE, 0xFF];
        b.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
        std::fs::write(&be, b).unwrap();
        let (a, l, bg) = (load(&cp), load(&le), load(&be));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(a.first().map(|c| c.text.as_str()), Some("C\u{2019}est l\u{2026} \u{201c}oui\u{201d} \u{20ac} \u{e9}t\u{e9}"));
        assert_eq!(l.first().map(|c| c.text.as_str()), Some("C\u{2019}est l\u{e0} \u{e9}t\u{e9}"));
        assert_eq!(bg.first().map(|c| c.text.as_str()), Some("C\u{2019}est l\u{e0} \u{e9}t\u{e9}"));
    }

    /// "Movie.part2.srt" belongs to "Movie.part2.mp4", not to "Movie.mp4" next to it.
    #[test]
    fn finds_only_its_own_subtitles() {
        let dir = std::env::temp_dir().join(format!("plume-media-find-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for f in [
            "Movie.mp4",
            "Movie.part2.mkv",
            "Movie.srt",
            "Movie.fr.srt",
            "Movie.de.vtt",
            "Movie.part2.srt",
            "Movie.part2.en.srt",
            "Movie 2.srt",
            "Movie.notes.txt",
            "Clip.mp4",
            "Clip.director.srt",
        ] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let names = |v: &str| find(&dir.join(v)).iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect::<Vec<_>>();
        let (movie, part2, clip) = (names("Movie.mp4"), names("Movie.part2.mkv"), names("Clip.mp4"));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(movie, ["Movie.de.vtt", "Movie.fr.srt", "Movie.srt"]);
        assert_eq!(part2, ["Movie.part2.en.srt", "Movie.part2.srt"]);
        // with no other video of that name, a suffix is a version of the same video's subtitles
        assert_eq!(clip, ["Clip.director.srt"]);
    }

    #[test]
    fn labels() {
        assert_eq!(label(Path::new("C:/v/Movie.mp4"), Path::new("C:/v/Movie.fr.srt")), "fr");
        assert_eq!(label(Path::new("C:/v/Movie.mp4"), Path::new("C:/v/Movie.srt")), "");
    }
}
