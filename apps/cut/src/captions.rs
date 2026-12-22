//! Captions in the SubRip form (`.srt`), which every player and site reads: read into texts of the timeline, and the
//! texts written back.

use crate::model::{Anim, Clip, Id, Project, TextStyle, Track, TrackKind};
use std::{fs, io, path::Path};

pub const EXT: &str = "srt";
/// A file larger than this is not captions.
const MAX: u64 = 20 << 20;

/// One caption: seconds from, to, and its words.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub from: f64,
    pub to: f64,
    pub text: String,
}

/// "00:01:02,500" (or with a point, or without the hours) → seconds.
fn time(s: &str) -> Option<f64> {
    let s = s.trim().replace(',', ".");
    let mut total = 0.0;
    let parts: Vec<&str> = s.split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    for p in parts {
        let v: f64 = p.trim().parse().ok().filter(|v: &f64| v.is_finite() && *v >= 0.0)?;
        total = total * 60.0 + v;
    }
    Some(total)
}

/// "00:00:01,000 --> 00:00:03,000 X1:…" → its two times.
fn times(line: &str) -> Option<(f64, f64)> {
    let (a, b) = line.split_once("-->")?;
    Some((time(a)?, time(b.split_whitespace().next()?)?))
}

/// The words without the marks some files hold: `<i>`, `<font …>`, `{\an8}`.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(['<', '{']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let close = if tail.starts_with('<') { '>' } else { '}' };
        let inside = &tail[1..];
        let mark = if close == '>' { inside.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/') } else { inside.starts_with('\\') };
        match tail.find(close).filter(|_| mark) {
            Some(e) => rest = &tail[e + 1..],
            None => {
                // a "<" of the text itself
                out.push_str(&tail[..1]);
                rest = inside;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The captions of a file's text, in the order of their times. What is not understood is passed over.
pub fn parse(text: &str) -> Vec<Cue> {
    let lines: Vec<&str> = text.lines().map(|l| l.trim_end_matches('\r')).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let Some((from, to)) = times(lines[i]) else {
            i += 1;
            continue;
        };
        i += 1;
        let begin = i;
        while i < lines.len() && !lines[i].trim().is_empty() && times(lines[i]).is_none() {
            i += 1;
        }
        // no empty line before the next one: its number is not part of these words
        let mut end = i;
        if i < lines.len() && times(lines[i]).is_some() && end > begin && lines[end - 1].trim().chars().all(|c| c.is_ascii_digit()) {
            end -= 1;
        }
        let words = plain(&lines[begin..end].join("\n")).lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
        if to > from && !words.is_empty() {
            out.push(Cue { from, to, text: words });
        }
    }
    out.sort_by(|a, b| a.from.total_cmp(&b.from));
    out
}

/// A caption file: UTF-8, UTF-16, or the old code page of this PC.
pub fn read(file: &Path) -> io::Result<Vec<Cue>> {
    if fs::metadata(file)?.len() > MAX {
        return Err(io::Error::other("too large"));
    }
    Ok(parse(&decode(&fs::read(file)?)))
}

fn decode(b: &[u8]) -> String {
    let wide = |b: &[u8], f: fn([u8; 2]) -> u16| String::from_utf16_lossy(&b.as_chunks::<2>().0.iter().map(|x| f(*x)).collect::<Vec<_>>());
    match b {
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => std::str::from_utf8(b).map_or_else(|_| old(b), str::to_string),
    }
}

/// Text in the code page Windows uses for programs of before Unicode.
fn old(b: &[u8]) -> String {
    use windows::Win32::Globalization::{CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};
    unsafe {
        let n = MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, None);
        let mut w = vec![0u16; n.max(0) as usize];
        MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, Some(&mut w));
        String::from_utf16_lossy(&w)
    }
}

fn stamp(secs: f64) -> String {
    let ms = (secs.max(0.0) * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

/// The captions as a file: numbered, with Windows' line ends (UTF-8).
pub fn write(cues: &[Cue]) -> String {
    let mut s = String::new();
    for (i, c) in cues.iter().enumerate() {
        let words = c.text.lines().map(str::trim_end).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\r\n");
        s.push_str(&format!("{}\r\n{} --> {}\r\n{words}\r\n\r\n", i + 1, stamp(c.from), stamp(c.to)));
    }
    s
}

/// How a caption looks: at the bottom, on a dark box, there and gone at once.
fn look(text: String) -> TextStyle {
    TextStyle { text, size: 0.05, bold: false, bg_opacity: 0.6, anim_in: Anim::None, anim_out: Anim::None, ..TextStyle::default() }
}

/// Puts captions on a new track of texts, on top. One that would lie over the next ends where it begins. Returns the
/// clips made.
pub fn add(p: &mut Project, cues: &[Cue]) -> Vec<Id> {
    let fps = p.fps();
    let at = |s: f64| (s * fps).round() as i64;
    let mut clips: Vec<Clip> = Vec::new();
    for c in cues {
        let start = at(c.from);
        if let Some(last) = clips.last_mut() {
            if last.start == start {
                // two at once: one text
                if let Some(st) = &mut last.text {
                    st.text = format!("{}\n{}", st.text, c.text);
                }
                last.len = last.len.max(at(c.to) - start);
                continue;
            }
            last.len = last.len.min(start - last.start);
        }
        clips.push(Clip { start, len: (at(c.to) - start).max(1), y: 0.38, text: Some(look(c.text.clone())), ..Clip::default() });
    }
    if clips.is_empty() {
        return Vec::new();
    }
    for c in &mut clips {
        c.id = p.new_id();
    }
    let ids = clips.iter().map(|c| c.id).collect();
    let t = p.insert_track(0, TrackKind::Text);
    p.tracks[t] = Track { clips, ..p.tracks[t].clone() };
    ids
}

/// The texts of the edit, as captions (those of the hidden tracks left out).
pub fn from_project(p: &Project) -> Vec<Cue> {
    let fps = p.fps();
    let mut out: Vec<Cue> = p
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Text && !t.hidden)
        .flat_map(|t| &t.clips)
        .filter_map(|c| c.text.as_ref().map(|st| (c, st.text.trim())))
        .filter(|(_, t)| !t.is_empty())
        .map(|(c, t)| Cue { from: c.start as f64 / fps, to: c.end() as f64 / fps, text: t.to_string() })
        .collect();
    out.sort_by(|a, b| a.from.total_cmp(&b.from));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "\u{feff}1\r\n00:00:01,000 --> 00:00:02,500\r\n<i>Hello</i> {\\an8}there\r\nsecond line\r\n\r\n2\r\n00:00:02,400 --> 00:00:04,000\r\n1 < 2 and {so}\r\n3\r\n00:01:00.000 --> 00:01:02.000 X1:10\r\nNo empty line before\r\n\r\nnonsense\r\n4\r\n00:00:09,000 --> 00:00:08,000\r\nends before it begins\r\n";

    #[test]
    fn captions_are_read_whatever_wrote_them() {
        let list = parse(&decode(FILE.as_bytes()));
        let got: Vec<(f64, f64, &str)> = list.iter().map(|c| (c.from, c.to, c.text.as_str())).collect();
        assert_eq!(got, [(1.0, 2.5, "Hello there\nsecond line"), (2.4, 4.0, "1 < 2 and {so}"), (60.0, 62.0, "No empty line before")]);
        // UTF-16, and an old file that is not UTF-8
        let wide: Vec<u8> = [0xff, 0xfe].into_iter().chain(FILE.encode_utf16().skip(1).flat_map(u16::to_le_bytes)).collect();
        assert_eq!(parse(&decode(&wide)), list);
        let old = parse(&decode(b"1\n00:00:00,000 --> 00:00:01,000\ncaf\xe9\n"));
        assert_eq!(old.len(), 1);
        assert!(old[0].text.starts_with("caf") && old[0].text.chars().count() == 4, "{old:?}");
        assert!(parse("nothing here").is_empty());
    }

    /// Imported captions become texts at their times, never over each other; written again, the file says the same.
    #[test]
    fn captions_go_to_the_timeline_and_back() {
        let mut p = Project::default();
        let before = p.tracks.len();
        let ids = add(&mut p, &parse(&decode(FILE.as_bytes())));
        assert_eq!((ids.len(), p.tracks.len(), p.tracks[0].kind), (3, before + 1, TrackKind::Text));
        let c = &p.tracks[0].clips;
        assert_eq!((c[0].start, c[0].len, c[1].start, c[1].end(), c[2].start), (30, 42, 72, 120, 1800));
        assert!(c.windows(2).all(|w| w[0].end() <= w[1].start));
        let text = write(&from_project(&p));
        assert!(text.starts_with("1\r\n00:00:01,000 --> 00:00:02,400\r\nHello there\r\nsecond line\r\n\r\n2\r\n"), "{text}");
        assert_eq!(parse(&text), from_project(&p));
        p.tracks[0].hidden = true;
        assert!(from_project(&p).is_empty());
        assert!(add(&mut p, &[]).is_empty() && p.tracks.len() == before + 1);
        assert_eq!(stamp(3725.0405), "01:02:05,041");
    }
}
