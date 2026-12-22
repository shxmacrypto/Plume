//! "Paste changed": a copied text pasted in another form (upper or lower case, on one line, a link without its trackers,
//! JSON put in order). The history keeps the text as it was copied.

use crate::{clip, i18n::tr};
use plume_ui::lang::Lang;

/// What can be done to a text, in the order of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    NoTrackers,
    Json,
    OneLine,
    Upper,
    Lower,
}

const ALL: [Change; 5] = [Change::NoTrackers, Change::Json, Change::OneLine, Change::Upper, Change::Lower];

impl Change {
    pub fn label(self) -> &'static str {
        match self {
            Change::NoTrackers => tr("Link without trackers"),
            Change::Json => tr("Tidy JSON"),
            Change::OneLine => tr("On one line"),
            Change::Upper => tr("UPPER CASE"),
            Change::Lower => tr("lower case"),
        }
    }

    /// The text in this form; None if it is that already, or if this form means nothing for it.
    pub fn apply(self, text: &str, lang: Lang) -> Option<String> {
        let new = match self {
            Change::NoTrackers => without_trackers(text)?,
            Change::Json => tidy_json(text)?,
            Change::OneLine => text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" "),
            // (Turkish has two letters i, each with its own capital)
            Change::Upper if lang == Lang::Tr => text.replace('i', "İ").to_uppercase(),
            Change::Lower if lang == Lang::Tr => text.replace('İ', "i").replace('I', "ı").to_lowercase(),
            Change::Upper => text.to_uppercase(),
            Change::Lower => text.to_lowercase(),
        };
        (new != text && !new.is_empty()).then_some(new)
    }
}

/// The forms that would change this text. The case of a link is left alone: it would no longer open.
pub fn changes(text: &str, lang: Lang) -> Vec<Change> {
    let link = clip::is_link(text.trim());
    ALL.into_iter().filter(|c| !(link && matches!(c, Change::Upper | Change::Lower)) && c.apply(text, lang).is_some()).collect()
}

/// Added to links to follow who opens them, whatever the site.
const TRACKERS: [&str; 24] = [
    "fbclid",
    "gclid",
    "gclsrc",
    "dclid",
    "gbraid",
    "wbraid",
    "msclkid",
    "yclid",
    "twclid",
    "ttclid",
    "li_fat_id",
    "igshid",
    "igsh",
    "mc_cid",
    "mc_eid",
    "mkt_tok",
    "_hsenc",
    "_hsmi",
    "vero_id",
    "vero_conv",
    "oly_anon_id",
    "oly_enc_id",
    "_openstat",
    "ref_src",
];

/// `si`, on the sites where it says who shared the link.
const SHARED_BY: [&str; 4] = ["youtube.com", "youtu.be", "spotify.com", "spotify.link"];

fn without_trackers(text: &str) -> Option<String> {
    let link = text.trim();
    if !clip::is_link(link) {
        return None;
    }
    let (rest, hash) = link.split_at(link.find('#').unwrap_or(link.len()));
    let (page, query) = rest.split_once('?')?;
    let host = page.split_once("://").map_or(page, |(_, h)| h).split('/').next().unwrap_or("").to_lowercase();
    let shared = SHARED_BY.iter().any(|s| host == *s || host.strip_suffix(s).is_some_and(|h| h.ends_with('.')));
    let kept: Vec<&str> = query
        .split('&')
        .filter(|p| {
            let name = p.split('=').next().unwrap_or("").to_lowercase();
            !(name.starts_with("utm_") || TRACKERS.contains(&name.as_str()) || (shared && name == "si"))
        })
        .collect();
    if kept.len() == query.split('&').count() {
        return None;
    }
    Some(if kept.is_empty() { format!("{page}{hash}") } else { format!("{page}?{}{hash}", kept.join("&")) })
}

/// JSON with two spaces per level. Its names stay in their order and its numbers as they are written.
fn tidy_json(text: &str) -> Option<String> {
    let text = text.trim();
    if !text.starts_with(['{', '[']) || serde_json::from_str::<serde::de::IgnoredAny>(text).is_err() {
        return None;
    }
    let mut out = String::with_capacity(text.len() * 2);
    let (mut depth, mut quoted, mut escaped) = (0usize, false, false);
    let line = |out: &mut String, depth: usize| {
        out.push('\n');
        out.extend(std::iter::repeat_n("  ", depth));
    };
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if quoted {
            out.push(c);
            quoted = escaped || c != '"';
            escaped = !escaped && c == '\\';
            continue;
        }
        match c {
            '{' | '[' => {
                out.push(c);
                // (an empty list stays on its line)
                let rest = chars.as_str().trim_start();
                if rest.starts_with(['}', ']']) {
                    out.extend(rest.chars().next());
                    chars = rest[1..].chars();
                } else {
                    depth += 1;
                    line(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                line(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                line(&mut out, depth);
            }
            ':' => out.extend([':', ' ']),
            c if c.is_ascii_whitespace() => {}
            c => {
                quoted = c == '"';
                out.push(c);
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_lose_only_their_trackers() {
        let f = |s: &str| Change::NoTrackers.apply(s, Lang::En);
        assert_eq!(f("https://shop.example/a?id=4&utm_source=x&UTM_medium=y&fbclid=z#top").as_deref(), Some("https://shop.example/a?id=4#top"));
        assert_eq!(f("https://shop.example/a?gclid=1").as_deref(), Some("https://shop.example/a"));
        assert_eq!(f("https://youtu.be/abc?si=who&t=42").as_deref(), Some("https://youtu.be/abc?t=42"));
        assert_eq!(f("https://www.youtube.com/watch?v=abc&si=who").as_deref(), Some("https://www.youtube.com/watch?v=abc"));
        // `si` means something else elsewhere, also on a site whose name only ends the same way
        for same in ["https://example.org/?si=3", "https://notyoutube.com/?si=3", "https://example.org/a#utm_source=x", "https://example.org/", "utm_source=x"]
        {
            assert_eq!(f(same), None, "{same}");
        }
    }

    #[test]
    fn json_keeps_its_order_and_its_numbers() {
        let f = |s: &str| Change::Json.apply(s, Lang::En);
        let tidy = "{\n  \"b\": 1.50,\n  \"a\": [\n    12345678901234567890123,\n    {}\n  ],\n  \"t\": \"x, {y}: \\\" é\"\n}";
        assert_eq!(f(r#" {"b":1.50,"a":[12345678901234567890123,{ }],"t":"x, {y}: \" é"} "#).as_deref(), Some(tidy));
        assert_eq!(f(tidy), None, "already so");
        for not in ["{a:1}", "hello", "12", "[1,2", ""] {
            assert_eq!(f(not), None, "{not}");
        }
        assert_eq!(f(r#"["\\",1]"#).as_deref(), Some("[\n  \"\\\\\",\n  1\n]"));
    }

    #[test]
    fn cases_and_lines() {
        assert_eq!(Change::Upper.apply("été straße", Lang::Fr).as_deref(), Some("ÉTÉ STRASSE"));
        assert_eq!(Change::Upper.apply("istanbul ılık", Lang::Tr).as_deref(), Some("İSTANBUL ILIK"));
        assert_eq!(Change::Lower.apply("İSTANBUL ILIK", Lang::Tr).as_deref(), Some("istanbul ılık"));
        assert_eq!(Change::OneLine.apply("  one\r\n\r\n  two \nthree", Lang::En).as_deref(), Some("one two three"));
    }

    #[test]
    fn only_what_would_change_it() {
        assert_eq!(changes("hello", Lang::En), [Change::Upper]);
        assert_eq!(changes("Hello\nyou", Lang::En), [Change::OneLine, Change::Upper, Change::Lower]);
        assert_eq!(changes("https://Example.org/a?utm_source=x", Lang::En), [Change::NoTrackers]);
        assert_eq!(changes("1234", Lang::En), []);
    }
}
