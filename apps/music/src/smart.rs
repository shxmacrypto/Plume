//! Smart playlists: a playlist made of rules the person chose ("liked", "not heard for 60 days", "120 BPM or more") which
//! fills itself from the library. The rules are kept with the playlist (`Playlist::smart`) and the songs they give are
//! kept in its `tracks` like those of any playlist, so that everything that reads a playlist reads this one too.

use crate::library::Track;
use serde::{Deserialize, Serialize};

/// The most rules of a playlist.
pub const MOST: usize = 5;
const DAY: u64 = 86_400;

/// What a rule looks at. Its code is what the file holds: one from a later version is a rule left aside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Artist,
    Title,
    Album,
    Genre,
    Liked,
    Here,
    Plays,
    Heard,
    Added,
    Year,
    Length,
    Tempo,
}

/// What is given with a rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Words,
    /// One of the genres known.
    Genre,
    /// A whole number.
    Number,
    /// Nothing: the rule says it all.
    None,
}

pub const FIELDS: [Field; 12] = [
    Field::Artist,
    Field::Title,
    Field::Album,
    Field::Genre,
    Field::Liked,
    Field::Here,
    Field::Plays,
    Field::Heard,
    Field::Added,
    Field::Year,
    Field::Length,
    Field::Tempo,
];

impl Field {
    pub fn code(self) -> &'static str {
        match self {
            Field::Artist => "artist",
            Field::Title => "title",
            Field::Album => "album",
            Field::Genre => "genre",
            Field::Liked => "liked",
            Field::Here => "here",
            Field::Plays => "plays",
            Field::Heard => "heard",
            Field::Added => "added",
            Field::Year => "year",
            Field::Length => "length",
            Field::Tempo => "tempo",
        }
    }

    fn parse(s: &str) -> Option<Field> {
        FIELDS.into_iter().find(|f| f.code() == s)
    }

    pub fn kind(self) -> Kind {
        match self {
            Field::Artist | Field::Title | Field::Album => Kind::Words,
            Field::Genre => Kind::Genre,
            Field::Liked | Field::Here => Kind::None,
            _ => Kind::Number,
        }
    }

    /// The number a new rule starts with.
    pub fn first(self) -> &'static str {
        match self {
            Field::Plays => "3",
            Field::Heard | Field::Added => "30",
            Field::Year => "2000",
            Field::Length => "4",
            Field::Tempo => "120",
            _ => "",
        }
    }
}

/// One rule. `other`: the second of its two ways (contains / does not contain, at least / at most, in the last days /
/// not for those days, liked / not liked).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub field: String,
    pub other: bool,
    pub value: String,
}

impl Rule {
    pub fn new(f: Field, other: bool, value: &str) -> Rule {
        Rule { field: f.code().into(), other, value: value.into() }
    }

    pub fn field(&self) -> Option<Field> {
        Field::parse(&self.field)
    }

    fn number(&self) -> Option<u64> {
        self.value.trim().parse().ok()
    }

    /// The rule can be followed (its words or its number are there).
    pub fn whole(&self) -> bool {
        self.field().is_some_and(|f| match f.kind() {
            Kind::None => true,
            Kind::Number => self.number().is_some(),
            Kind::Words => !crate::yt::fold_words(&self.value).is_empty(),
            Kind::Genre => !self.value.is_empty(),
        })
    }
}

/// What comes first in the playlist (and stays, when it holds a number of songs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum First {
    Added,
    Plays,
    Heard,
    Long,
    Artist,
    Tempo,
}

pub const FIRSTS: [First; 6] = [First::Added, First::Plays, First::Heard, First::Long, First::Artist, First::Tempo];

impl First {
    pub fn code(self) -> &'static str {
        match self {
            First::Added => "",
            First::Plays => "plays",
            First::Heard => "heard",
            First::Long => "long",
            First::Artist => "artist",
            First::Tempo => "tempo",
        }
    }
    pub fn parse(s: &str) -> First {
        FIRSTS.into_iter().find(|f| f.code() == s).unwrap_or(First::Added)
    }
}

/// The numbers of songs a smart playlist can be held to (0: all of them).
pub const HOLDS: [u32; 5] = [0, 25, 50, 100, 250];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Smart {
    /// One rule is enough (else every rule).
    pub any: bool,
    pub rules: Vec<Rule>,
    /// Songs at the most (0: no limit).
    pub most: u32,
    /// See `First`.
    pub first: String,
}

/// The words of a rule and of a song, as they are compared.
fn folded(s: &str) -> String {
    crate::yt::fold_words(s).join(" ")
}

impl Smart {
    /// The songs of `tracks` that the rules ask for, in order. `genre`: a song's broad genre, when known; `now`: seconds.
    /// A rule not finished is left aside.
    pub fn pick<'a, 'g>(&self, tracks: impl Iterator<Item = &'a Track>, genre: impl Fn(&Track) -> Option<&'g str>, now: u64) -> Vec<String> {
        // (what each rule compares with, worked out once)
        let rules: Vec<(Field, bool, String, u64)> = self
            .rules
            .iter()
            .filter(|r| r.whole())
            .filter_map(|r| {
                let f = r.field()?;
                Some((f, r.other, if f.kind() == Kind::Words { folded(&r.value) } else { r.value.clone() }, r.number().unwrap_or(0)))
            })
            .collect();
        let follows = |t: &Track, (f, other, words, n): &(Field, bool, String, u64)| {
            let text = |s: &str| folded(s).contains(words.as_str()) != *other;
            // (a number nobody knows follows no rule)
            let number = |x: Option<f64>| x.is_some_and(|x| if *other { x <= *n as f64 } else { x >= *n as f64 });
            // (within the last days, or not since)
            let since = |at: u64| (at > 0 && now.saturating_sub(at) <= n.saturating_mul(DAY)) != *other;
            match f {
                Field::Artist => text(&t.artist),
                Field::Title => text(&t.title),
                Field::Album => text(&t.album),
                Field::Genre => (genre(t) == Some(words.as_str())) != *other,
                Field::Liked => t.liked != *other,
                Field::Here => t.path.is_some() != *other,
                Field::Plays => number(Some(t.plays as f64)),
                Field::Heard => since(t.last),
                Field::Added => since(t.added),
                Field::Year => number((t.year > 0).then_some(t.year as f64)),
                Field::Length => number((t.dur > 0.0).then_some(t.dur / 60.0)),
                Field::Tempo => number((t.bpm > 0.0).then_some(t.bpm.round() as f64)),
            }
        };
        let mut v: Vec<&Track> =
            tracks.filter(|t| rules.is_empty() || if self.any { rules.iter().any(|r| follows(t, r)) } else { rules.iter().all(|r| follows(t, r)) }).collect();
        // (always the same order: the key last)
        let down = |x: u64| std::cmp::Reverse(x);
        match First::parse(&self.first) {
            First::Added => v.sort_by_cached_key(|t| (down(t.added), folded(&t.artist), t.album.clone(), t.no, t.key.clone())),
            First::Plays => v.sort_by_cached_key(|t| (down(t.plays as u64), down(t.last), t.key.clone())),
            First::Heard => v.sort_by_cached_key(|t| (down(t.last), t.key.clone())),
            First::Long => v.sort_by_cached_key(|t| (t.last, t.key.clone())),
            First::Artist => v.sort_by_cached_key(|t| (folded(&t.artist), t.album.to_lowercase(), t.no, folded(&t.title), t.key.clone())),
            First::Tempo => v.sort_by_cached_key(|t| (t.bpm <= 0.0, (t.bpm * 10.0) as u64, t.key.clone())),
        }
        if self.most > 0 {
            v.truncate(self.most as usize);
        }
        v.into_iter().map(|t| t.key.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn songs() -> Vec<Track> {
        let t = |key: &str, title: &str, artist: &str, plays: u32, last_days: u64, added_days: u64| Track {
            key: key.into(),
            title: title.into(),
            artist: artist.into(),
            plays,
            last: if plays > 0 { NOW - last_days * DAY } else { 0 },
            added: NOW - added_days * DAY,
            dur: 200.0,
            ..Default::default()
        };
        vec![
            Track { liked: true, bpm: 96.2, year: 1999, ..t("a", "Étoile", "Nova Quill", 12, 80, 300) },
            Track { bpm: 128.0, path: Some("C:/x.flac".into()), dur: 400.0, ..t("b", "Blue Kettle", "The Tin Boats", 5, 2, 200) },
            Track { liked: true, year: 2021, ..t("c", "Kettle Song", "Nova Quill", 0, 0, 3) },
            Track { bpm: 150.0, year: 2010, ..t("d", "Lamp", "Velvet Ladder", 5, 40, 20) },
        ]
    }

    fn go(any: bool, rules: &[(Field, bool, &str)], most: u32, first: First) -> String {
        let s = Smart { any, rules: rules.iter().map(|(f, o, v)| Rule::new(*f, *o, v)).collect(), most, first: first.code().into() };
        let all = songs();
        s.pick(all.iter(), |t| if t.artist == "Nova Quill" { Some("pop") } else { None }, NOW).concat()
    }

    #[test]
    fn each_rule_gives_its_songs() {
        let one = |f: Field, other: bool, v: &str| go(false, &[(f, other, v)], 0, First::Artist);
        // (by artist: Nova Quill, The Tin Boats, Velvet Ladder)
        assert_eq!(one(Field::Artist, false, "nova"), "ac");
        assert_eq!(one(Field::Artist, true, "NOVA quill"), "bd");
        assert_eq!(one(Field::Title, false, "etoile"), "a");
        assert_eq!(one(Field::Genre, false, "pop"), "ac");
        assert_eq!(one(Field::Genre, true, "pop"), "bd");
        assert_eq!((one(Field::Liked, false, ""), one(Field::Liked, true, "")), ("ac".into(), "bd".into()));
        assert_eq!((one(Field::Here, false, ""), one(Field::Here, true, "")), ("b".into(), "acd".into()));
        assert_eq!((one(Field::Plays, false, "5"), one(Field::Plays, true, "5")), ("abd".into(), "cbd".into()));
        // never heard is not heard lately
        assert_eq!((one(Field::Heard, false, "30"), one(Field::Heard, true, "30")), ("b".into(), "acd".into()));
        assert_eq!((one(Field::Added, false, "20"), one(Field::Added, true, "20")), ("cd".into(), "ab".into()));
        // a year or a tempo nobody knows is neither before nor after
        assert_eq!((one(Field::Year, false, "2010"), one(Field::Year, true, "2010")), ("cd".into(), "ad".into()));
        assert_eq!((one(Field::Tempo, false, "128"), one(Field::Tempo, true, "127")), ("bd".into(), "a".into()));
        assert_eq!((one(Field::Length, false, "4"), one(Field::Length, true, "4")), ("b".into(), "acd".into()));
    }

    #[test]
    fn rules_together_and_the_songs_held() {
        let two = [(Field::Liked, false, ""), (Field::Plays, false, "5")];
        assert_eq!(go(false, &two, 0, First::Plays), "a");
        assert_eq!(go(true, &two, 0, First::Plays), "abdc");
        // the number of songs held keeps those that come first
        assert_eq!(go(false, &[], 2, First::Plays), "ab");
        assert_eq!(go(false, &[], 2, First::Added), "cd");
        assert_eq!(go(false, &[], 0, First::Heard), "bdac");
        assert_eq!(go(false, &[], 0, First::Long), "cadb");
        assert_eq!(go(false, &[], 0, First::Tempo), "abdc");
        // rules not finished, or of a later version, are left aside
        assert_eq!(go(false, &[(Field::Artist, false, " "), (Field::Plays, false, "x"), (Field::Genre, false, "")], 0, First::Heard), "bdac");
        let later = Smart { rules: vec![Rule { field: "mood".into(), ..Default::default() }], ..Default::default() };
        assert_eq!(later.pick(songs().iter(), |_| None, NOW).len(), 4);
    }

    #[test]
    fn a_file_of_another_version_still_reads() {
        let s: Smart = serde_json::from_str(r#"{"rules":[{"field":"plays","value":"3","shade":7}],"later":true}"#).unwrap();
        assert!(!s.any && s.most == 0 && s.rules[0].whole() && First::parse(&s.first) == First::Added);
        for f in FIELDS {
            assert_eq!(Field::parse(f.code()), Some(f));
            assert!(f.kind() != Kind::Number || Rule::new(f, false, f.first()).whole());
        }
    }
}
