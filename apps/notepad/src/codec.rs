//! Bytes of a file to text and back: the encoding (UTF-8 with or without BOM, UTF-16, the ANSI code page of
//! Windows) and the line endings (Windows CRLF, Unix LF, old Mac CR).

use serde::{Deserialize, Serialize};
use windows::{
    Win32::{
        Foundation::{ERROR_NO_UNICODE_TRANSLATION, GetLastError},
        Globalization::{GetACP, MB_ERR_INVALID_CHARS, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar, WC_NO_BEST_FIT_CHARS, WideCharToMultiByte},
    },
    core::{BOOL, PCSTR},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Encoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    /// The ANSI code page of this PC (Windows-1252 in western Europe).
    Ansi,
}

pub const ENCODINGS: [Encoding; 5] = [Encoding::Utf8, Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be, Encoding::Ansi];

impl Encoding {
    pub fn label(self) -> String {
        match self {
            Encoding::Utf8 => "UTF-8".into(),
            Encoding::Utf8Bom => "UTF-8 BOM".into(),
            Encoding::Utf16Le => "UTF-16 LE".into(),
            Encoding::Utf16Be => "UTF-16 BE".into(),
            Encoding::Ansi => format!("ANSI ({})", ansi_name()),
        }
    }
    /// Short name for the test socket and the session file.
    pub fn key(self) -> &'static str {
        match self {
            Encoding::Utf8 => "utf8",
            Encoding::Utf8Bom => "utf8bom",
            Encoding::Utf16Le => "utf16le",
            Encoding::Utf16Be => "utf16be",
            Encoding::Ansi => "ansi",
        }
    }
    #[cfg_attr(not(any(test, feature = "test-hook")), allow(dead_code))]
    pub fn from_key(k: &str) -> Option<Encoding> {
        ENCODINGS.into_iter().find(|e| e.key() == k)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Eol {
    #[default]
    Crlf,
    Lf,
    Cr,
}

pub const EOLS: [Eol; 3] = [Eol::Crlf, Eol::Lf, Eol::Cr];

impl Eol {
    pub fn label(self) -> &'static str {
        match self {
            Eol::Crlf => "Windows (CRLF)",
            Eol::Lf => "Unix (LF)",
            Eol::Cr => "Macintosh (CR)",
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Eol::Crlf => "\r\n",
            Eol::Lf => "\n",
            Eol::Cr => "\r",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Eol::Crlf => "crlf",
            Eol::Lf => "lf",
            Eol::Cr => "cr",
        }
    }
    #[cfg_attr(not(any(test, feature = "test-hook")), allow(dead_code))]
    pub fn from_key(k: &str) -> Option<Eol> {
        EOLS.into_iter().find(|e| e.key() == k)
    }
}

pub fn ansi_page() -> u32 {
    unsafe { GetACP() }
}

fn ansi_name() -> String {
    match ansi_page() {
        p @ 1250..=1258 => format!("Windows-{p}"),
        932 => "Shift-JIS".into(),
        936 => "GBK".into(),
        949 => "EUC-KR".into(),
        950 => "Big5".into(),
        p => format!("CP{p}"),
    }
}

/// What was read from a file.
#[derive(Debug, PartialEq)]
pub struct Decoded {
    /// Lines separated by '\n' only.
    pub text: String,
    pub enc: Encoding,
    pub eol: Eol,
    /// Some bytes did not fit the encoding found and were replaced.
    pub lossy: bool,
    /// The file started with a byte order mark (UTF-8 BOM, or UTF-16's: a UTF-16 file may have none).
    pub bom: bool,
    /// The file used more than one kind of line ending: which line had which, to write them back as they were.
    pub lines: Option<LineMap>,
}

/// The line endings of a file that mixes them: a fingerprint of each line and the ending after it.
#[derive(Clone, Debug, PartialEq)]
pub struct LineMap {
    hashes: Vec<u64>,
    /// One fewer than the lines: the last line has no ending after it.
    ends: Vec<Eol>,
}

fn line_hash(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

impl LineMap {
    fn new(text: &str, ends: Vec<Eol>) -> LineMap {
        LineMap { hashes: text.split('\n').map(line_hash).collect(), ends }
    }

    /// The ending after each line of `text` (one fewer than its lines): a line that is still there keeps the
    /// ending it had, a new or moved line gets `default`. Lines are matched as they were: the same first lines,
    /// the same last lines, and in between, lines found again in the same order (a line changed in place, when
    /// as many lines are on both sides, keeps its ending too).
    pub fn ends_for(&self, text: &str, default: Eol) -> Vec<Eol> {
        let cur: Vec<u64> = text.split('\n').map(line_hash).collect();
        let orig = &self.hashes;
        let (n, m) = (cur.len(), orig.len());
        let mut map: Vec<Option<usize>> = vec![None; n];
        let mut p = 0;
        while p < n && p < m && cur[p] == orig[p] {
            map[p] = Some(p);
            p += 1;
        }
        let mut s = 0;
        while s < n - p && s < m - p && cur[n - 1 - s] == orig[m - 1 - s] {
            map[n - 1 - s] = Some(m - 1 - s);
            s += 1;
        }
        let (c0, c1, o0, o1) = (p, n - s, p, m - s);
        let pair = |map: &mut Vec<Option<usize>>, c: std::ops::Range<usize>, o: std::ops::Range<usize>| {
            if c.len() == o.len() {
                for (i, j) in c.zip(o) {
                    map[i] = Some(j);
                }
            }
        };
        let (mut gc, mut go) = (c0, o0);
        for i in c0..c1 {
            // a line found again a little further on, in order
            if let Some(k) = (go..o1.min(go + 64)).find(|&k| orig[k] == cur[i]) {
                pair(&mut map, gc..i, go..k);
                map[i] = Some(k);
                gc = i + 1;
                go = k + 1;
            }
        }
        pair(&mut map, gc..c1, go..o1);
        (0..n.saturating_sub(1)).map(|i| map[i].and_then(|j| self.ends.get(j).copied()).unwrap_or(default)).collect()
    }
}

/// '\r\n' and lone '\r' become '\n'. Also says which ending was used most (CRLF when there is none).
pub fn normalize(s: &str) -> (String, Eol) {
    let (text, eol, _) = normalize_lines(s);
    (text, eol)
}

/// As `normalize`, and the ending of each line when the text mixes more than one kind.
fn normalize_lines(s: &str) -> (String, Eol, Option<Vec<Eol>>) {
    if !s.contains('\r') {
        let lf = s.bytes().filter(|&b| b == b'\n').count();
        return (s.to_string(), if lf > 0 { Eol::Lf } else { Eol::Crlf }, None);
    }
    let (mut crlf, mut lf, mut cr) = (0usize, 0usize, 0usize);
    let mut ends = Vec::new();
    let mut out = String::with_capacity(s.len());
    let b = s.as_bytes();
    let mut last = 0;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\r' => {
                out.push_str(&s[last..i]);
                out.push('\n');
                if b.get(i + 1) == Some(&b'\n') {
                    crlf += 1;
                    ends.push(Eol::Crlf);
                    i += 1;
                } else {
                    cr += 1;
                    ends.push(Eol::Cr);
                }
                last = i + 1;
            }
            b'\n' => {
                lf += 1;
                ends.push(Eol::Lf);
            }
            _ => {}
        }
        i += 1;
    }
    out.push_str(&s[last..]);
    let eol = if crlf >= lf && crlf >= cr {
        Eol::Crlf
    } else if lf >= cr {
        Eol::Lf
    } else {
        Eol::Cr
    };
    let kinds = [crlf, lf, cr].iter().filter(|&&n| n > 0).count();
    (out, eol, (kinds > 1).then_some(ends))
}

fn utf16(bytes: &[u8], be: bool) -> (String, bool) {
    let units: Vec<u16> =
        bytes.as_chunks::<2>().0.iter().map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
    let mut lossy = bytes.len() % 2 == 1;
    let s: String = char::decode_utf16(units)
        .map(|r| {
            r.unwrap_or_else(|_| {
                lossy = true;
                '\u{FFFD}'
            })
        })
        .collect();
    (s, lossy)
}

/// Bytes of a Windows code page as text. The flag says that some bytes are not valid in that code page (a lead
/// byte without its second byte, a sequence the page does not define): they were replaced.
pub fn from_page(bytes: &[u8], page: u32) -> (String, bool) {
    if bytes.is_empty() {
        return (String::new(), false);
    }
    unsafe {
        // first asked to refuse invalid sequences: that is how a loss is known (some code pages refuse the flag
        // itself: ERROR_INVALID_FLAGS, then nothing can be said)
        let strict = MultiByteToWideChar(page, MB_ERR_INVALID_CHARS, bytes, None);
        let lossy = strict <= 0 && GetLastError() == ERROR_NO_UNICODE_TRANSLATION;
        let n = MultiByteToWideChar(page, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, None);
        if n <= 0 {
            return (String::from_utf8_lossy(bytes).into_owned(), true);
        }
        let mut w = vec![0u16; n as usize];
        let n = MultiByteToWideChar(page, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, Some(&mut w));
        (String::from_utf16_lossy(w.get(..n.max(0) as usize).unwrap_or(&[])), lossy)
    }
}

/// Bytes that are not valid UTF-8 but mostly are: valid multi-byte sequences (accents, symbols, other scripts)
/// at least twice as many as invalid spots, and at least one. A file in an ANSI code page practically never forms
/// valid multi-byte UTF-8 (an accent there is one byte followed by a plain letter), while a UTF-8 file with a stray
/// byte or two has many. Such a file is read as UTF-8, the bad bytes shown as U+FFFD and reported.
fn mostly_utf8(bytes: &[u8]) -> bool {
    let (mut valid, mut invalid) = (0usize, 0usize);
    let mut rest = bytes;
    loop {
        let (good, next) = match std::str::from_utf8(rest) {
            Ok(s) => (s, None),
            Err(e) => {
                let (good, bad) = rest.split_at(e.valid_up_to());
                // (the bytes before `valid_up_to` are valid UTF-8)
                let good = std::str::from_utf8(good).unwrap_or("");
                let skip = e.error_len().unwrap_or(bad.len()).max(1).min(bad.len());
                (good, Some(&bad[skip..]))
            }
        };
        valid += good.chars().filter(|c| c.len_utf8() > 1).count();
        match next {
            Some(r) => {
                invalid += 1;
                rest = r;
            }
            None => break,
        }
    }
    valid >= 1 && valid >= 2 * invalid
}

/// Text in a Windows code page; the flag says that some characters had no place in it (written as "?").
pub fn to_page(s: &str, page: u32) -> (Vec<u8>, bool) {
    if s.is_empty() {
        return (Vec::new(), false);
    }
    let w: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        let mut used = BOOL(0);
        // UTF-7 and UTF-8 refuse the flags and the "default char" question
        let utf = page == 65000 || page == 65001;
        let flags = if utf { 0 } else { WC_NO_BEST_FIT_CHARS };
        let used_ptr = if utf { None } else { Some(&mut used as *mut BOOL) };
        let n = WideCharToMultiByte(page, flags, &w, None, PCSTR::null(), used_ptr);
        if n <= 0 {
            return (s.as_bytes().to_vec(), true);
        }
        let mut out = vec![0u8; n as usize];
        let used_ptr = if utf { None } else { Some(&mut used as *mut BOOL) };
        let n = WideCharToMultiByte(page, flags, &w, Some(&mut out), PCSTR::null(), used_ptr);
        out.truncate(n.max(0) as usize);
        (out, used.as_bool())
    }
}

/// UTF-16 without a BOM: one byte of each pair is mostly zero (plain Latin text).
fn looks_utf16(bytes: &[u8]) -> Option<bool> {
    if bytes.len() < 4 || bytes.len() % 2 == 1 {
        return None;
    }
    let sample = &bytes[..bytes.len().min(8192)];
    let pairs = sample.len() / 2;
    let (mut even, mut odd) = (0usize, 0usize);
    for c in sample.as_chunks::<2>().0 {
        even += (c[0] == 0) as usize;
        odd += (c[1] == 0) as usize;
    }
    if odd * 10 >= pairs * 4 && even * 10 < pairs {
        Some(false)
    } else if even * 10 >= pairs * 4 && odd * 10 < pairs {
        Some(true)
    } else {
        None
    }
}

/// Reads bytes as the encoding found: a BOM first, then valid UTF-8, UTF-16 without a BOM, mostly valid UTF-8
/// (see `mostly_utf8`), else ANSI.
pub fn decode(bytes: &[u8]) -> Decoded {
    decode_page(bytes, ansi_page())
}

/// As `decode`, with `page` as the ANSI code page (tests read as an East-Asian PC would).
pub fn decode_page(bytes: &[u8], page: u32) -> Decoded {
    let enc = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        Encoding::Utf8Bom
    } else if bytes.starts_with(&[0xFF, 0xFE]) {
        Encoding::Utf16Le
    } else if bytes.starts_with(&[0xFE, 0xFF]) {
        Encoding::Utf16Be
    } else if let Some(be) = looks_utf16(bytes) {
        // zero bytes are valid UTF-8 but never in a real text file: UTF-16 without a BOM
        if be { Encoding::Utf16Be } else { Encoding::Utf16Le }
    } else if std::str::from_utf8(bytes).is_ok() || mostly_utf8(bytes) {
        Encoding::Utf8
    } else {
        Encoding::Ansi
    };
    decode_as_page(bytes, enc, page)
}

/// Reads bytes as a given encoding ("Reopen with"); a BOM of that encoding is skipped.
pub fn decode_as(bytes: &[u8], enc: Encoding) -> Decoded {
    decode_as_page(bytes, enc, ansi_page())
}

fn decode_as_page(bytes: &[u8], enc: Encoding, page: u32) -> Decoded {
    let strip = |bom: &[u8]| bytes.strip_prefix(bom).map_or((bytes, false), |b| (b, true));
    let (raw, lossy, bom) = match enc {
        Encoding::Utf8 | Encoding::Utf8Bom => {
            let (b, bom) = strip(&[0xEF, 0xBB, 0xBF]);
            match std::str::from_utf8(b) {
                Ok(s) => (s.to_string(), false, bom),
                Err(_) => (String::from_utf8_lossy(b).into_owned(), true, bom),
            }
        }
        Encoding::Utf16Le => {
            let (b, bom) = strip(&[0xFF, 0xFE]);
            let (s, lossy) = utf16(b, false);
            (s, lossy, bom)
        }
        Encoding::Utf16Be => {
            let (b, bom) = strip(&[0xFE, 0xFF]);
            let (s, lossy) = utf16(b, true);
            (s, lossy, bom)
        }
        Encoding::Ansi => {
            let (s, lossy) = from_page(bytes, page);
            (s, lossy, false)
        }
    };
    // a UTF-8 file read as UTF-8 BOM (and back) keeps what it had: the encoding says it
    let enc = match (enc, bom) {
        (Encoding::Utf8, true) => Encoding::Utf8Bom,
        (Encoding::Utf8Bom, false) => Encoding::Utf8,
        (e, _) => e,
    };
    let (text, eol, ends) = normalize_lines(&raw);
    let lines = ends.map(|e| LineMap::new(&text, e));
    Decoded { text, enc, eol, lossy, bom, lines }
}

/// The bytes of a file: `text` has '\n' between lines. The flag says that some characters could not be written
/// (ANSI only). UTF-16 is written with its byte order mark.
#[cfg_attr(not(test), allow(dead_code))]
pub fn encode(text: &str, enc: Encoding, eol: Eol) -> (Vec<u8>, bool) {
    encode_with(text, enc, eol, true, None)
}

/// As `encode`; `bom`: whether UTF-16 starts with a byte order mark (UTF-8's is in the encoding); `lines`: the
/// endings the file had, line by line, when it mixed them (kept lines keep theirs, new lines get `eol`).
pub fn encode_with(text: &str, enc: Encoding, eol: Eol, bom: bool, lines: Option<&LineMap>) -> (Vec<u8>, bool) {
    let owned;
    let s = match lines {
        Some(map) => {
            let ends = map.ends_for(text, eol);
            let mut out = String::with_capacity(text.len() + ends.len());
            for (i, line) in text.split('\n').enumerate() {
                if i > 0 {
                    out.push_str(ends.get(i - 1).copied().unwrap_or(eol).as_str());
                }
                out.push_str(line);
            }
            owned = out;
            &owned
        }
        None if eol == Eol::Lf => text,
        None => {
            owned = text.replace('\n', eol.as_str());
            &owned
        }
    };
    match enc {
        Encoding::Utf8 => (s.as_bytes().to_vec(), false),
        Encoding::Utf8Bom => {
            let mut v = Vec::with_capacity(s.len() + 3);
            v.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            v.extend_from_slice(s.as_bytes());
            (v, false)
        }
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let be = enc == Encoding::Utf16Be;
            let mut v = Vec::with_capacity(s.len() * 2 + 2);
            if bom {
                v.extend_from_slice(if be { &[0xFE, 0xFF] } else { &[0xFF, 0xFE] });
            }
            for u in s.encode_utf16() {
                v.extend_from_slice(&if be { u.to_be_bytes() } else { u.to_le_bytes() });
            }
            (v, false)
        }
        Encoding::Ansi => to_page(s, ansi_page()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_endings() {
        assert_eq!(normalize("a\r\nb\r\nc\nd"), ("a\nb\nc\nd".to_string(), Eol::Crlf));
        assert_eq!(normalize("a\nb\nc"), ("a\nb\nc".to_string(), Eol::Lf));
        assert_eq!(normalize("a\rb\rc\r\n"), ("a\nb\nc\n".to_string(), Eol::Cr));
        assert_eq!(normalize("one line").1, Eol::Crlf);
        let (bytes, _) = encode("a\nb", Encoding::Utf8, Eol::Crlf);
        assert_eq!(bytes, b"a\r\nb");
        let (bytes, _) = encode("a\nb", Encoding::Utf8, Eol::Cr);
        assert_eq!(bytes, b"a\rb");
    }

    #[test]
    fn utf8_with_and_without_bom() {
        let d = decode("héllo\r\nwörld".as_bytes());
        assert_eq!((d.text.as_str(), d.enc, d.eol, d.lossy), ("héllo\nwörld", Encoding::Utf8, Eol::Crlf, false));
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice("é".as_bytes());
        let d = decode(&bom);
        assert_eq!((d.text.as_str(), d.enc), ("é", Encoding::Utf8Bom));
        let (out, lossy) = encode("é", Encoding::Utf8Bom, Eol::Crlf);
        assert_eq!((out, lossy), (bom, false));
    }

    #[test]
    fn utf16_both_ways() {
        for enc in [Encoding::Utf16Le, Encoding::Utf16Be] {
            let (bytes, _) = encode("Ça va 😀\nok", enc, Eol::Crlf);
            assert_eq!(bytes.len(), 2 + 2 * "Ça va 😀\r\nok".encode_utf16().count());
            let d = decode(&bytes);
            assert_eq!((d.text.as_str(), d.enc, d.eol), ("Ça va 😀\nok", enc, Eol::Crlf));
        }
        // no BOM: found by its zero bytes
        let le: Vec<u8> = "plain text here".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        assert_eq!(decode(&le).enc, Encoding::Utf16Le);
        let be: Vec<u8> = "plain text here".encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        assert_eq!(decode(&be).enc, Encoding::Utf16Be);
    }

    #[test]
    fn ansi_detection_and_code_pages() {
        // "café crème" in Windows-1252: not valid UTF-8
        let bytes = [b'c', b'a', b'f', 0xE9, b' ', b'c', b'r', 0xE8, b'm', b'e'];
        assert_eq!(decode(&bytes).enc, Encoding::Ansi);
        assert_eq!(from_page(&bytes, 1252), ("café crème".to_string(), false));
        assert_eq!(to_page("café crème", 1252), (bytes.to_vec(), false));
        // a character Windows-1252 does not have
        let (out, lossy) = to_page("a€b✓", 1252);
        assert!(lossy);
        assert_eq!(out[..3], [b'a', 0x80, b'b']);
        if ansi_page() == 1252 {
            let d = decode(&bytes);
            assert_eq!(d.text, "café crème");
        }
    }

    // ---- N4: a file opened and saved comes back byte for byte; N5: ANSI decoding says when bytes are lost ----

    /// Opened then saved without an edit.
    fn roundtrip(b: &[u8]) -> Vec<u8> {
        let d = decode(b);
        encode_with(&d.text, d.enc, d.eol, d.bom, d.lines.as_ref()).0
    }
    /// Opened, `from` replaced by `to` once, saved.
    fn edited(b: &[u8], from: &str, to: &str) -> Vec<u8> {
        let d = decode(b);
        encode_with(&d.text.replacen(from, to, 1), d.enc, d.eol, d.bom, d.lines.as_ref()).0
    }
    /// Read with a given ANSI code page: text, encoding found, lossy.
    fn decode_page(b: &[u8], page: u32) -> (String, Encoding, bool) {
        let d = super::decode_page(b, page);
        (d.text, d.enc, d.lossy)
    }
    fn ansi(b: &[u8], page: u32) -> (String, bool) {
        from_page(b, page)
    }
    fn le(s: &str, bom: bool) -> Vec<u8> {
        let mut v = if bom { vec![0xFF, 0xFE] } else { vec![] };
        v.extend(s.encode_utf16().flat_map(|u| u.to_le_bytes()));
        v
    }
    fn be(s: &str, bom: bool) -> Vec<u8> {
        let mut v = if bom { vec![0xFE, 0xFF] } else { vec![] };
        v.extend(s.encode_utf16().flat_map(|u| u.to_be_bytes()));
        v
    }
    const MIXED: &str = "one\r\ntwo\nthree\rfour\r\nfive\nsix\r\n";

    #[test]
    fn n4_unchanged_file_is_byte_identical() {
        let texts = ["a\r\nb\r\nc\r\n", "a\nb\nc", "a\rb\rc\r", MIXED, "lf\nlf\ncrlf\r\n", "x,\"a\rb\"\r\ny,z\r\n", "", "no ending"];
        for t in texts {
            for bytes in [t.as_bytes().to_vec(), [&[0xEF, 0xBB, 0xBF][..], t.as_bytes()].concat()] {
                assert_eq!(roundtrip(&bytes), bytes, "UTF-8 {t:?}");
            }
            if t.len() >= 2 {
                for bytes in [le(t, true), le(t, false), be(t, true), be(t, false)] {
                    assert_eq!(roundtrip(&bytes), bytes, "UTF-16 {t:?} {:?}", &bytes[..2]);
                }
            }
        }
        // accents in UTF-8 and UTF-16, mixed endings
        let t = "café\r\nthé\nüber\r";
        assert_eq!(roundtrip(t.as_bytes()), t.as_bytes());
        assert_eq!(roundtrip(&le(t, false)), le(t, false));
        assert_eq!(roundtrip(&be(t, true)), be(t, true));
    }

    #[test]
    fn n4_one_character_changed_changes_only_its_bytes() {
        let want = MIXED.replacen("three", "thrEe", 1);
        assert_eq!(edited(MIXED.as_bytes(), "three", "thrEe"), want.as_bytes());
        let want = MIXED.replacen("six", "siX", 1);
        assert_eq!(edited(MIXED.as_bytes(), "six", "siX"), want.as_bytes());
        assert_eq!(edited(&le(MIXED, false), "two", "twO"), le(&MIXED.replacen("two", "twO", 1), false));
        assert_eq!(edited(&be(MIXED, true), "four", "fouR"), be(&MIXED.replacen("four", "fouR", 1), true));
    }

    #[test]
    fn n5_mostly_utf8_with_a_stray_byte_stays_utf8_and_says_so() {
        // "Größe: 5 €, café, naïve" in UTF-8, one stray Windows-1252 byte (0xE9) in the middle
        let mut b = "Größe: 5 €, café".as_bytes().to_vec();
        b.push(0xE9);
        b.extend_from_slice(", naïve\r\n".as_bytes());
        for page in [1252, 932] {
            let (text, enc, lossy) = decode_page(&b, page);
            assert_eq!((enc, lossy), (Encoding::Utf8, true), "page {page}");
            assert_eq!(text, "Größe: 5 €, café\u{FFFD}, naïve\n", "page {page}");
        }
        // a real Windows-1252 file is still ANSI, and nothing is lost
        let cafe = [b'c', b'a', b'f', 0xE9, b' ', b'c', b'r', 0xE8, b'm', b'e'];
        let (text, enc, lossy) = decode_page(&cafe, 1252);
        assert_eq!((text.as_str(), enc, lossy), ("café crème", Encoding::Ansi, false));
    }

    #[test]
    fn n5_ansi_reports_invalid_sequences() {
        if !unsafe { windows::Win32::Globalization::IsValidCodePage(932) }.as_bool() {
            return;
        }
        // "日本" in Shift-JIS, read with code page 932: nothing lost
        assert_eq!(ansi(&[0x93, 0xFA, 0x96, 0x7B], 932), ("日本".to_string(), false));
        // a lead byte with no valid second byte, then a lone lead byte at the end
        let (text, lossy) = ansi(&[b'a', 0x81, 0x20, b'b', 0x93], 932);
        assert!(lossy, "{text:?}");
        assert!(text.starts_with('a') && text.contains('b'), "{text:?}");
        // Windows-1252 has a character for every byte: never lossy
        assert_eq!(ansi(&[0xE9, 0x80], 1252), ("é€".to_string(), false));
        // a whole file on a Japanese PC: Shift-JIS stays ANSI and whole; a bad sequence in it is reported
        let sjis = [0x93, 0xFA, 0x96, 0x7B, 0x8C, 0xEA, b'\r', b'\n'];
        assert_eq!(decode_page(&sjis, 932), ("日本語\n".to_string(), Encoding::Ansi, false));
        let (_, enc, lossy) = decode_page(&[0x93, 0xFA, 0x96, 0x7B, 0x81, 0x20, b'x'], 932);
        assert_eq!((enc, lossy), (Encoding::Ansi, true));
    }

    #[test]
    fn n4_lines_added_and_removed_keep_the_others_endings() {
        // a line added after "two": the kept lines keep theirs, the new one gets the most used kind (CRLF)
        let want = "one\r\ntwo\nnew\r\nthree\rfour\r\nfive\nsix\r\n";
        assert_eq!(edited(MIXED.as_bytes(), "two\n", "two\nnew\n"), want.as_bytes());
        // "four" removed
        let want = "one\r\ntwo\nthree\rfive\nsix\r\n";
        assert_eq!(edited(MIXED.as_bytes(), "four\n", ""), want.as_bytes());
        // a line typed at the end of a file with no ending after its last line
        let t = "a\nb\r\nc";
        assert_eq!(edited(t.as_bytes(), "c", "c\nd"), "a\nb\r\nc\r\nd".as_bytes());
        // the same line twice: each keeps its own ending
        let t = "x\r\nx\nx\ry";
        assert_eq!(edited(t.as_bytes(), "y", "z"), "x\r\nx\nx\rz".as_bytes());
    }

    #[test]
    fn reopen_as_other_encoding() {
        let d = decode_as("é".as_bytes(), Encoding::Utf16Le);
        assert_eq!(d.text.chars().count(), 1);
        let d = decode_as(&[0xC3, 0x28], Encoding::Utf8);
        assert!(d.lossy);
        assert_eq!(Encoding::from_key("utf16be"), Some(Encoding::Utf16Be));
        assert_eq!(Eol::from_key("lf"), Some(Eol::Lf));
    }
}
