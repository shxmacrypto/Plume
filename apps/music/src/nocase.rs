//! Comparing text without regard to case, with every position taken on the text itself.
//!
//! A lower-cased copy can be longer or shorter in bytes than the text ("İ" → "i̇", "Ⱥ" → "ⱥ", Kelvin "K" → "k"), so a
//! position found in the copy may fall inside a letter of the text: slicing there panics. These helpers walk the text
//! letter by letter and only ever give positions that are letter boundaries of the text.

/// When `text` begins with `key` (`key` already in lower case), compared in lower case: the length in bytes of that
/// beginning in `text`. A letter of `text` that lowers to more than one letter must match whole.
pub fn starts_with(text: &str, key: &str) -> Option<usize> {
    let mut want = key.chars();
    let mut next = want.next();
    if next.is_none() {
        return Some(0);
    }
    for (j, c) in text.char_indices() {
        for l in c.to_lowercase() {
            match next {
                Some(k) if k == l => next = want.next(),
                _ => return None,
            }
        }
        if next.is_none() {
            return Some(j + c.len_utf8());
        }
    }
    None
}

/// The first place at or after `from` where `text` holds `key` (already in lower case), compared in lower case:
/// (start, end) in bytes of `text`.
pub fn find_from(text: &str, from: usize, key: &str) -> Option<(usize, usize)> {
    let rest = text.get(from..)?;
    rest.char_indices().find_map(|(j, _)| starts_with(&rest[j..], key).map(|n| (from + j, from + j + n)))
}

/// The first place where `text` holds `key` (already in lower case), compared in lower case.
pub fn find(text: &str, key: &str) -> Option<(usize, usize)> {
    find_from(text, 0, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_stay_on_the_text() {
        assert_eq!(starts_with("ȺȺȺ, x", "ⱥⱥⱥ"), Some(6));
        assert_eq!(starts_with("İLKİNİŞ", "i̇lki̇ni̇ş"), Some("İLKİNİŞ".len()));
        // a letter that lowers to two letters is not half matched
        assert_eq!(starts_with("İx", "i"), None);
        assert_eq!(starts_with("\u{212A}elvin", "kelvin"), Some(8));
        assert_eq!(starts_with("ab", "abc"), None);
        assert_eq!(starts_with("x", ""), Some(0));
        let t = "ȺȺȺȺȺȺȺȺ FEAT. éé";
        let (a, b) = find(t, " feat. ").unwrap();
        assert_eq!(&t[a..b], " FEAT. ");
        let t = "é\u{212A} feat. Zoë";
        let (a, _) = find(t, " feat. ").unwrap();
        assert_eq!(&t[..a], "é\u{212A}");
        assert_eq!(find_from("İİ, İİ", 4, "i̇"), Some((6, 8)));
        assert_eq!(find_from("İİ", 1, "x"), None, "a start inside a letter finds nothing");
        assert_eq!(find("abc", "zz"), None);
    }
}
