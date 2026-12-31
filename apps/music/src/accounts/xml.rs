//! Just enough XML for two formats, read piece by piece: the library of iTunes and of Apple's Music app (a property
//! list), and the sheets of an Excel workbook (Deezer's export). No document type is followed, no entity but the five
//! of XML and the numbered ones is known: nothing in a file can grow or lead anywhere.

use super::{MAX_LIST, MAX_LISTS, MAX_SONGS, archive::Archive, clean, date};
use std::{
    borrow::Cow,
    collections::HashMap,
    io::{Read, Seek},
};

pub enum Piece<'a> {
    /// Its name (without prefix), its attributes, and whether it closes at once.
    Open(&'a str, &'a str, bool),
    Close(&'a str),
    Text(Cow<'a, str>),
}

pub struct Xml<'a> {
    s: &'a str,
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn plain(s: &str) -> Cow<'_, str> {
    if !s.contains('&') {
        return Cow::Borrowed(s);
    }
    let (mut out, mut rest) = (String::with_capacity(s.len()), s);
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.bytes().take(12).position(|b| b == b';');
        let c = end.and_then(|e| match &rest[1..e] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            n => {
                let n = n.strip_prefix('#')?;
                let v = n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok());
                char::from_u32(v?)
            }
        });
        match (c, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

impl<'a> Xml<'a> {
    pub fn new(s: &'a str) -> Xml<'a> {
        Xml { s }
    }
}

impl<'a> Iterator for Xml<'a> {
    type Item = Piece<'a>;

    fn next(&mut self) -> Option<Piece<'a>> {
        loop {
            if self.s.is_empty() {
                return None;
            }
            if !self.s.starts_with('<') {
                let end = self.s.find('<').unwrap_or(self.s.len());
                let (t, rest) = self.s.split_at(end);
                self.s = rest;
                return Some(Piece::Text(plain(t)));
            }
            let skip = |open: &str, close: &str| self.s.strip_prefix(open).map(|r| r.split_once(close).unwrap_or((r, "")));
            if let Some((t, rest)) = skip("<![CDATA[", "]]>") {
                self.s = rest;
                return Some(Piece::Text(Cow::Borrowed(t)));
            }
            if let Some((_, rest)) = skip("<!--", "-->").or_else(|| skip("<?", "?>")).or_else(|| skip("<!", ">")) {
                self.s = rest;
                continue;
            }
            // (a ">" inside a quoted value does not end the tag)
            let mut quote = 0u8;
            let end = self.s.bytes().position(|b| {
                match (quote, b) {
                    (0, b'"' | b'\'') => quote = b,
                    (q, b) if q == b && q != 0 => quote = 0,
                    _ => {}
                }
                quote == 0 && b == b'>'
            });
            let Some(end) = end else {
                self.s = "";
                return None;
            };
            let tag = &self.s[1..end];
            self.s = &self.s[end + 1..];
            if let Some(name) = tag.strip_prefix('/') {
                return Some(Piece::Close(local(name.trim())));
            }
            let (tag, empty) = tag.strip_suffix('/').map_or((tag, false), |t| (t, true));
            let (name, attrs) = tag.split_once(|c: char| c.is_ascii_whitespace()).unwrap_or((tag, ""));
            return Some(Piece::Open(local(name), attrs, empty));
        }
    }
}

/// The value of an attribute (its name without prefix).
pub fn attr(attrs: &str, name: &str) -> Option<String> {
    let mut rest = attrs;
    while let Some((n, r)) = rest.split_once('=') {
        let r = r.trim_start();
        let q = r.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (v, after) = r[1..].split_once(q)?;
        if local(n.trim()) == name {
            return Some(plain(v).into_owned());
        }
        rest = after;
    }
    None
}

// ───────────────────────── a property list (Library.xml) ─────────────────────────

#[derive(Debug)]
enum Val {
    Text(String),
    Yes,
    Dict(Vec<(String, Val)>),
    Array(Vec<Val>),
    None,
}

impl Val {
    fn get(&self, k: &str) -> Option<&Val> {
        let Val::Dict(d) = self else { return None };
        d.iter().find(|(n, _)| n == k).map(|(_, v)| v)
    }
    fn text(&self, k: &str) -> &str {
        match self.get(k) {
            Some(Val::Text(t)) => t,
            _ => "",
        }
    }
    fn yes(&self, k: &str) -> bool {
        matches!(self.get(k), Some(Val::Yes))
    }
}

/// The text up to the end of the element just opened.
fn text_of(x: &mut Xml) -> String {
    let (mut out, mut depth) = (String::new(), 0);
    for p in x.by_ref() {
        match p {
            Piece::Text(t) if out.len() < 4096 => out.push_str(&t),
            Piece::Text(_) => {}
            Piece::Open(_, _, false) => depth += 1,
            Piece::Open(..) => {}
            Piece::Close(_) if depth == 0 => break,
            Piece::Close(_) => depth -= 1,
        }
    }
    out
}

fn value(x: &mut Xml, name: &str, empty: bool, depth: u32) -> Val {
    match name {
        "true" | "false" => {
            if !empty {
                text_of(x);
            }
            if name == "true" { Val::Yes } else { Val::None }
        }
        _ if empty => Val::None,
        "dict" if depth < 12 => {
            let (mut d, mut key) = (Vec::new(), None);
            while let Some(p) = x.next() {
                match p {
                    Piece::Close(_) => break,
                    Piece::Open("key", _, false) => key = Some(text_of(x)),
                    Piece::Open(n, _, e) => {
                        let v = value(x, n, e, depth + 1);
                        if let Some(k) = key.take() {
                            d.push((k, v));
                        }
                    }
                    Piece::Text(_) => {}
                }
            }
            Val::Dict(d)
        }
        "array" if depth < 12 => {
            let mut a = Vec::new();
            while let Some(p) = x.next() {
                match p {
                    Piece::Close(_) => break,
                    Piece::Open(n, _, e) => a.push(value(x, n, e, depth + 1)),
                    Piece::Text(_) => {}
                }
            }
            Val::Array(a)
        }
        _ => Val::Text(text_of(x)),
    }
}

/// The library file of iTunes or of the Music app of a Mac ("Export Library").
pub fn itunes(s: &str) -> Option<super::Brought> {
    let mut x = Xml::new(s);
    // the outermost dictionary, then its two parts one entry at a time (a big library never stands whole in memory)
    x.by_ref().take(20).find(|p| matches!(p, Piece::Open("dict", _, false)))?;
    let mut out = super::Brought { from: "Apple Music", ..Default::default() };
    let mut songs: HashMap<String, super::Song> = HashMap::new();
    let (mut order, mut placed) = (Vec::new(), std::collections::HashSet::new());
    let mut key = String::new();
    let mut seen = false;
    while let Some(p) = x.next() {
        match p {
            Piece::Close(_) => break,
            Piece::Text(_) => {}
            Piece::Open("key", _, false) => key = text_of(&mut x),
            Piece::Open("dict", _, false) if key == "Tracks" => {
                seen = true;
                let mut id = String::new();
                while let Some(p) = x.next() {
                    match p {
                        Piece::Close(_) => break,
                        Piece::Text(_) => {}
                        Piece::Open("key", _, false) => id = text_of(&mut x),
                        Piece::Open(n, _, e) => {
                            let v = value(&mut x, n, e, 2);
                            // (films, episodes and podcasts are not songs)
                            let other = ["Movie", "TV Show", "Podcast", "Audiobook", "Has Video"].iter().any(|k| v.yes(k));
                            let artist = Some(v.text("Artist")).filter(|a| !a.is_empty()).unwrap_or(v.text("Album Artist"));
                            let s = super::Song {
                                title: clean(v.text("Name")),
                                artist: clean(artist),
                                album: clean(v.text("Album")),
                                dur: v.text("Total Time").parse::<f64>().ok().filter(|d| *d > 0.0 && *d < 1e9).unwrap_or(0.0) / 1000.0,
                                added: date(v.text("Date Added")),
                                explicit: v.yes("Explicit"),
                                ..Default::default()
                            };
                            if other || !s.good() {
                                continue;
                            }
                            if songs.len() >= MAX_SONGS {
                                out.cut = true;
                                continue;
                            }
                            let id = std::mem::take(&mut id);
                            if v.yes("Loved") || v.yes("Favorited") {
                                out.liked.push(s.clone());
                                placed.insert(id.clone());
                            }
                            order.push(id.clone());
                            songs.insert(id, s);
                        }
                    }
                }
            }
            Piece::Open("array", _, false) if key == "Playlists" => {
                while let Some(p) = x.next() {
                    match p {
                        Piece::Close(_) => break,
                        Piece::Text(_) => {}
                        Piece::Open(n, _, e) => {
                            let v = value(&mut x, n, e, 2);
                            // (the whole library, the lists the app makes itself, the folders)
                            let own = !v.yes("Master") && !v.yes("Folder") && !v.yes("Music") && v.get("Distinguished Kind").is_none();
                            let Some(Val::Array(items)) = v.get("Playlist Items").filter(|_| own) else { continue };
                            let mut l = super::List { name: clean(v.text("Name")), desc: clean(v.text("Description")), ..Default::default() };
                            for i in items.iter().take(MAX_LIST) {
                                let id = i.text("Track ID");
                                if let Some(s) = songs.get(id) {
                                    placed.insert(id.to_string());
                                    l.songs.push(s.clone());
                                }
                            }
                            if !l.songs.is_empty() && out.lists.len() < MAX_LISTS && out.songs() < MAX_SONGS {
                                out.lists.push(l);
                            }
                        }
                    }
                }
            }
            Piece::Open(n, _, e) => {
                value(&mut x, n, e, 2);
            }
        }
    }
    out.library = order.iter().filter(|id| !placed.contains(*id)).filter_map(|id| songs.get(id).cloned()).collect();
    seen.then_some(out)
}

// ───────────────────────── a workbook (.xlsx) ─────────────────────────

const MAX_ROWS: usize = 200_000;
const MAX_COLS: usize = 64;

/// The column of a cell ("C12": 2).
fn column(place: &str) -> Option<usize> {
    let mut n = 0usize;
    for b in place.bytes().take_while(u8::is_ascii_alphabetic) {
        n = n.checked_mul(26)?.checked_add((b.to_ascii_uppercase() - b'A') as usize + 1)?;
    }
    n.checked_sub(1)
}

/// The texts of the workbook's common list (each may be in several pieces).
fn shared(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let (mut cur, mut on, mut sound) = (None::<String>, false, false);
    for p in Xml::new(s) {
        match p {
            Piece::Open("si", _, empty) => {
                cur = Some(String::new());
                if empty {
                    out.push(cur.take().unwrap_or_default());
                }
            }
            Piece::Close("si") => out.push(cur.take().unwrap_or_default()),
            // (how a Japanese word is read, written beside it: not part of the text)
            Piece::Open("rPh", _, false) => sound = true,
            Piece::Close("rPh") => sound = false,
            Piece::Open("t", _, false) => on = !sound,
            Piece::Close("t") => on = false,
            Piece::Text(t) if on => {
                if let Some(c) = cur.as_mut().filter(|c| c.len() < 4096) {
                    c.push_str(&t);
                }
            }
            _ => {}
        }
        if out.len() > 2_000_000 {
            break;
        }
    }
    out
}

fn sheet(s: &str, shared: &[String]) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let (mut row, mut col, mut kind, mut text, mut on) = (Vec::<String>::new(), 0, String::new(), String::new(), false);
    for p in Xml::new(s) {
        match p {
            Piece::Open("row", _, empty) => {
                row = Vec::new();
                col = 0;
                if empty {
                    rows.push(Vec::new());
                }
            }
            Piece::Close("row") => rows.push(std::mem::take(&mut row)),
            Piece::Open("c", a, empty) => {
                // (its place is not always written: then it follows the one before)
                col = attr(a, "r").and_then(|r| column(&r)).unwrap_or(col);
                kind = attr(a, "t").unwrap_or_default();
                text.clear();
                if empty {
                    col += 1;
                }
            }
            Piece::Close("c") => {
                if col < MAX_COLS {
                    let v = match kind.as_str() {
                        "s" => text.trim().parse::<usize>().ok().and_then(|i| shared.get(i)).cloned().unwrap_or_default(),
                        _ => std::mem::take(&mut text),
                    };
                    if row.len() <= col {
                        row.resize(col + 1, String::new());
                    }
                    row[col] = v;
                }
                col += 1;
            }
            Piece::Open("v" | "t", _, false) => on = true,
            Piece::Close("v" | "t") => on = false,
            Piece::Text(t) if on && text.len() < 4096 => text.push_str(&t),
            _ => {}
        }
        if rows.len() >= MAX_ROWS {
            break;
        }
    }
    rows
}

/// Every sheet of a workbook, with its name. None: this archive is not one.
#[allow(clippy::type_complexity)]
pub fn workbook<R: Read + Seek>(z: &mut Archive<R>, left: &mut usize) -> Option<Vec<(String, Vec<Vec<String>>)>> {
    let mut part = |name: &str| {
        let i = z.entries.iter().position(|e| e.name.trim_start_matches('/') == name)?;
        z.read(i, left).map(|b| super::files::text(&b))
    };
    let book = part("xl/workbook.xml")?;
    let links = part("xl/_rels/workbook.xml.rels").unwrap_or_default();
    let to: HashMap<String, String> = Xml::new(&links)
        .filter_map(|p| match p {
            Piece::Open("Relationship", a, _) => Some((attr(a, "Id")?, attr(a, "Target")?)),
            _ => None,
        })
        .collect();
    let texts = shared(&part("xl/sharedStrings.xml").unwrap_or_default());
    let mut out = Vec::new();
    for p in Xml::new(&book) {
        let Piece::Open("sheet", a, _) = p else { continue };
        let (Some(name), Some(id)) = (attr(a, "name"), attr(a, "id")) else { continue };
        let Some(t) = to.get(&id) else { continue };
        let place = t.strip_prefix('/').map_or_else(|| format!("xl/{t}"), String::from);
        if let Some(s) = part(&place) {
            out.push((name, sheet(&s, &texts)));
        }
        if out.len() >= 64 {
            break;
        }
    }
    Some(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const ITUNES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple Computer//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
 <key>Major Version</key><integer>1</integer>
 <key>Features</key><dict><key>x</key><integer>5</integer></dict>
 <key>Tracks</key><dict>
  <key>101</key><dict><key>Track ID</key><integer>101</integer><key>Name</key><string>Salt &amp; Sea</string><key>Artist</key><string>Ana</string>
   <key>Album</key><string>Shore</string><key>Total Time</key><integer>201500</integer><key>Date Added</key><date>2024-02-29T12:30:45Z</date><key>Loved</key><true/></dict>
  <key>102</key><dict><key>Name</key><string>Tide&#33;</string><key>Artist</key><string>Ben</string><key>Explicit</key><true/></dict>
  <key>103</key><dict><key>Name</key><string>Alone</string><key>Album Artist</key><string>Cy</string></dict>
  <key>104</key><dict><key>Name</key><string>Film</string><key>Artist</key><string>D</string><key>Movie</key><true/></dict>
 </dict>
 <key>Playlists</key><array>
  <dict><key>Name</key><string>Library</string><key>Master</key><true/><key>Playlist Items</key><array><dict><key>Track ID</key><integer>103</integer></dict></array></dict>
  <dict><key>Name</key><string>Été 🌊</string><key>Playlist Items</key><array>
    <dict><key>Track ID</key><integer>102</integer></dict><dict><key>Track ID</key><integer>101</integer></dict><dict><key>Track ID</key><integer>999</integer></dict></array></dict>
  <dict><key>Name</key><string>Empty</string></dict>
 </array>
</dict></plist>"#;

    #[test]
    fn an_itunes_library() {
        let b = itunes(ITUNES).unwrap();
        assert_eq!(b.liked.len(), 1);
        let s = &b.liked[0];
        assert_eq!((s.title.as_str(), s.artist.as_str(), s.album.as_str(), s.dur, s.added), ("Salt & Sea", "Ana", "Shore", 201.5, 1_709_209_845));
        assert_eq!(b.lists.len(), 1);
        assert_eq!(b.lists[0].name, "Été 🌊");
        assert_eq!(b.lists[0].songs.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Tide!", "Salt & Sea"]);
        assert!(b.lists[0].songs[0].explicit);
        assert_eq!(b.library.iter().map(|s| (s.title.as_str(), s.artist.as_str())).collect::<Vec<_>>(), [("Alone", "Cy")]);
    }

    /// Cut anywhere, or folded a thousand times: less, never a crash nor a wait.
    #[test]
    fn a_damaged_library_never_crashes() {
        for (i, _) in ITUNES.char_indices() {
            itunes(&ITUNES[..i]);
        }
        let deep = format!("<plist><dict><key>Tracks</key><dict><key>1</key>{}", "<dict><key>a</key>".repeat(20_000));
        assert!(itunes(&deep).is_some());
        assert!(itunes("<html><body>hello</body></html>").is_none());
        assert_eq!(plain("a &amp; b &nope; &#x41;&#99999999; & c &é;"), "a & b &nope; A&#99999999; & c &é;");
    }

    #[test]
    fn attributes() {
        assert_eq!(attr(r#"r:id="rId1" name='A "b" &gt;'"#, "name").as_deref(), Some("A \"b\" >"));
        assert_eq!(attr(r#"r:id="rId1""#, "id").as_deref(), Some("rId1"));
        assert_eq!(attr("broken=", "x"), None);
        assert_eq!((column("A1"), column("AB12"), column("12"), column("ZZZZZZZZZZZZZZZZZZZZ1")), (Some(0), Some(27), None, None));
    }

    /// A workbook made the way Excel writes them.
    pub fn book(sheets: &[(&str, &[&[&str]])]) -> Vec<u8> {
        let mut texts: Vec<String> = Vec::new();
        let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;");
        let mut files: Vec<(String, String)> = Vec::new();
        let (mut list, mut links) = (String::new(), String::new());
        for (i, (name, rows)) in sheets.iter().enumerate() {
            let mut s = String::from("<worksheet><sheetData>");
            for (y, r) in rows.iter().enumerate() {
                s.push_str(&format!("<row r=\"{}\">", y + 1));
                for (x, v) in r.iter().enumerate().filter(|(_, v)| !v.is_empty()) {
                    let place = format!("{}{}", (b'A' + x as u8) as char, y + 1);
                    if v.parse::<f64>().is_ok() {
                        s.push_str(&format!("<c r=\"{place}\"><v>{v}</v></c>"));
                    } else {
                        s.push_str(&format!("<c r=\"{place}\" t=\"s\"><v>{}</v></c>", texts.len()));
                        texts.push(esc(v));
                    }
                }
                s.push_str("</row>");
            }
            files.push((format!("xl/worksheets/sheet{}.xml", i + 1), s + "</sheetData></worksheet>"));
            list.push_str(&format!("<sheet name=\"{}\" sheetId=\"{}\" r:id=\"rId{}\"/>", esc(name), i + 1, i + 1));
            links.push_str(&format!("<Relationship Id=\"rId{}\" Target=\"worksheets/sheet{}.xml\"/>", i + 1, i + 1));
        }
        files.push(("xl/workbook.xml".into(), format!("<workbook><sheets>{list}</sheets></workbook>")));
        files.push(("xl/_rels/workbook.xml.rels".into(), format!("<Relationships>{links}</Relationships>")));
        files.push(("xl/sharedStrings.xml".into(), format!("<sst>{}</sst>", texts.iter().map(|t| format!("<si><r><t>{t}</t></r></si>")).collect::<String>())));
        let refs: Vec<(&str, &[u8])> = files.iter().map(|(a, b)| (a.as_str(), b.as_bytes())).collect();
        super::super::archive::tests::pack(&refs)
    }

    #[test]
    fn a_workbook() {
        let z = book(&[("One & two", &[&["Title", "", "Artist"], &["Sea", "12", "Ana"]]), ("Empty", &[])]);
        let mut a = super::super::archive::inside(z).unwrap();
        let w = workbook(&mut a, &mut 1_000_000).unwrap();
        assert_eq!(w[0].0, "One & two");
        assert_eq!(w[0].1, [vec!["Title", "", "Artist"], vec!["Sea", "12", "Ana"]]);
        assert_eq!(w[1], ("Empty".into(), Vec::new()));
        let mut other = super::super::archive::inside(super::super::archive::tests::pack(&[("a.json", b"[]")])).unwrap();
        assert!(workbook(&mut other, &mut 1000).is_none());
    }
}
