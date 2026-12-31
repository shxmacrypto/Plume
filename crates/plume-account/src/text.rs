//! Texts as they are compared in the name of a song: the same on every device and in the page.

use windows::Win32::Globalization::{NormalizationC, NormalizeString};

fn nfc(s: &str) -> String {
    if s.is_ascii() {
        return s.into();
    }
    let w: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        let n = NormalizeString(NormalizationC, &w, None);
        let mut out = vec![0u16; n.max(0) as usize + 8];
        let n = NormalizeString(NormalizationC, &w, Some(&mut out));
        if n > 0 { String::from_utf16_lossy(&out[..n as usize]) } else { s.into() }
    }
}

/// NFC, small letters, one space for every run of blanks, none at the ends, 200 characters at most.
pub fn fold(s: &str) -> String {
    let blank = |c: char| matches!(c, '\0'..='\u{20}' | '\u{7f}'..='\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}');
    let t = nfc(s).to_lowercase();
    let words: Vec<&str> = t.split(blank).filter(|w| !w.is_empty()).collect();
    words.join(" ").chars().take(200).collect()
}

/// The name of a song known by its tags only.
pub fn by_tags(title: &str, artist: &str, album: &str) -> String {
    format!("m:{}\u{1f}{}\u{1f}{}", fold(title), fold(artist), fold(album))
}
