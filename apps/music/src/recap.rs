//! The numbers of the Recap, from the listening history: time listened, different songs and artists, the top artists,
//! songs and genres, the day and the hour of the day the person listens most, and the longest streak of days. Days
//! and hours are those of the PC's clock (`off`: seconds to add to a UTC time), never UTC's.

use crate::history::{History, Song};
use std::collections::{HashMap, HashSet};

/// From this many seconds heard, a song counts as listened to (less is a skip; its seconds still count as time).
pub const LISTENED: u32 = 30;
/// Songs listened to before a period shows its Recap.
pub const ENOUGH: usize = 3;
pub const TOP: usize = 5;

/// Days since 1970-01-01 of a date (the proleptic Gregorian calendar; a public algorithm by Howard Hinnant).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date of a day since 1970-01-01: (year, month 1..12, day 1..31).
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }, m, d)
}

/// 0 Monday … 6 Sunday (1970-01-01 was a Thursday).
pub fn weekday(days: i64) -> u8 {
    (days + 3).rem_euclid(7) as u8
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Period {
    Month,
    Year,
    All,
}

impl Period {
    pub fn id(self) -> &'static str {
        match self {
            Period::Month => "month",
            Period::Year => "year",
            Period::All => "all",
        }
    }
    pub fn parse(s: &str) -> Option<Period> {
        [Period::Month, Period::Year, Period::All].into_iter().find(|p| p.id() == s)
    }
}

/// Where a period starts (UTC seconds): local midnight of the first day of this month or this year, or 0.
pub fn period_start(p: Period, now: u64, off: &dyn Fn(u64) -> i64) -> u64 {
    let (y, m, _) = civil_from_days((now as i64 + off(now)).div_euclid(86_400));
    let local = match p {
        Period::Month => days_from_civil(y, m, 1) * 86_400,
        Period::Year => days_from_civil(y, 1, 1) * 86_400,
        Period::All => return 0,
    };
    // the offset of that moment (summer time may differ from today's)
    let guess = local - off(now);
    (local - off(guess.max(0) as u64)).max(0) as u64
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TopArtist {
    pub name: String,
    pub plays: usize,
    pub secs: u64,
    /// The key of their song listened to most (for a picture).
    pub song: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TopSong {
    pub key: String,
    pub title: String,
    pub artist: String,
    pub plays: usize,
    pub secs: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recap {
    /// Seconds heard (skips included).
    pub secs: u64,
    /// Songs listened to (heard `LISTENED` seconds or more).
    pub listens: usize,
    pub songs: usize,
    pub artists: usize,
    pub top_artists: Vec<TopArtist>,
    pub top_songs: Vec<TopSong>,
    /// Broad genres (`taste` ids) and their share of the time listened to songs of a known genre, at most three.
    pub genres: Vec<(String, f32)>,
    /// 0 Monday … 6 Sunday; 0 … 23. None: nothing listened to.
    pub day: Option<u8>,
    pub hour: Option<u8>,
    /// The most days in a row with a song listened to.
    pub streak: u32,
    /// The oldest song of the whole history (None: empty).
    pub first: Option<u64>,
}

impl Recap {
    pub fn enough(&self) -> bool {
        self.listens >= ENOUGH
    }
}

/// The first artist of an "A, B & C" credit of the song `key`, as written, and the same lowered (what counts as one
/// artist). Cut as the artist pages cut it (`artist::names`): "Tyler, The Creator" is one artist, not "Tyler".
pub fn main_artist(artist: &str, key: &str) -> (String, String) {
    let name = crate::artist::names(artist, key).into_iter().next().unwrap_or_default().trim().to_string();
    let low = name.to_lowercase();
    (name, low)
}

/// The Recap of the songs started in [from, to).
pub fn compute(h: &History, from: u64, to: u64, off: &dyn Fn(u64) -> i64, genre: &dyn Fn(&Song) -> Option<String>) -> Recap {
    let mut r = Recap { first: h.plays.first().map(|p| p.at), ..Default::default() };
    // per song: plays, seconds; per artist (lowered): name, plays, seconds, their songs' plays
    let mut songs: HashMap<u32, (usize, u64)> = HashMap::new();
    let mut artists: HashMap<String, (String, usize, u64)> = HashMap::new();
    let mut genres: HashMap<String, u64> = HashMap::new();
    let mut known: HashMap<u32, Option<String>> = HashMap::new();
    // each song's main artist, worked out once per song
    let mut lead: HashMap<u32, (String, String)> = HashMap::new();
    let (mut by_day, mut by_hour) = ([0u64; 7], [0u64; 24]);
    let mut days: HashSet<i64> = HashSet::new();
    for p in h.plays.iter().filter(|p| p.at >= from && p.at < to) {
        r.secs += p.heard as u64;
        if p.heard < LISTENED {
            continue;
        }
        r.listens += 1;
        let s = h.song(p);
        let e = songs.entry(p.song).or_default();
        e.0 += 1;
        e.1 += p.heard as u64;
        let (name, low) = lead.entry(p.song).or_insert_with(|| main_artist(&s.artist, &s.key)).clone();
        if !low.is_empty() {
            let a = artists.entry(low).or_insert_with(|| (name, 0, 0));
            a.1 += 1;
            a.2 += p.heard as u64;
        }
        if let Some(g) = known.entry(p.song).or_insert_with(|| genre(s).filter(|g| !g.is_empty() && g != crate::taste::OTHER)) {
            *genres.entry(g.clone()).or_default() += p.heard as u64;
        }
        let local = p.at as i64 + off(p.at);
        let day = local.div_euclid(86_400);
        by_day[weekday(day) as usize] += p.heard as u64;
        by_hour[(local.rem_euclid(86_400) / 3600) as usize] += p.heard as u64;
        days.insert(day);
    }
    r.songs = songs.len();
    r.artists = artists.len();
    // the most first; ties: more time, then the name (always the same order)
    let mut top: Vec<(u32, usize, u64)> = songs.iter().map(|(s, (n, secs))| (*s, *n, *secs)).collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then_with(|| h.songs[a.0 as usize].key.cmp(&h.songs[b.0 as usize].key)));
    r.top_songs = top
        .iter()
        .take(TOP)
        .map(|(i, n, secs)| {
            let s = &h.songs[*i as usize];
            TopSong { key: s.key.clone(), title: s.title.clone(), artist: s.artist.clone(), plays: *n, secs: *secs }
        })
        .collect();
    let mut ta: Vec<(String, (String, usize, u64))> = artists.into_iter().collect();
    ta.sort_by(|a, b| b.1.1.cmp(&a.1.1).then(b.1.2.cmp(&a.1.2)).then(a.0.cmp(&b.0)));
    r.top_artists = ta
        .into_iter()
        .take(TOP)
        .map(|(low, (name, plays, secs))| {
            let song = top.iter().find(|(i, ..)| lead.get(i).is_some_and(|l| l.1 == low)).map(|(i, ..)| h.songs[*i as usize].key.clone()).unwrap_or_default();
            TopArtist { name, plays, secs, song }
        })
        .collect();
    let total: u64 = genres.values().sum();
    let mut g: Vec<(String, u64)> = genres.into_iter().collect();
    g.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    r.genres = g.into_iter().take(3).map(|(id, s)| (id, s as f32 / total.max(1) as f32)).collect();
    let most = |v: &[u64]| v.iter().enumerate().filter(|x| *x.1 > 0).max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(&a.0))).map(|x| x.0 as u8);
    r.day = most(&by_day);
    r.hour = most(&by_hour);
    let mut d: Vec<i64> = days.into_iter().collect();
    d.sort_unstable();
    let (mut run, mut best) = (0u32, 0u32);
    for (i, day) in d.iter().enumerate() {
        run = if i > 0 && d[i - 1] + 1 == *day { run + 1 } else { 1 };
        best = best.max(run);
    }
    r.streak = best;
    r
}

/// The days of a year (local days) for the listening calendar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct YearDays {
    pub year: i64,
    /// Its first day, since 1970.
    pub start: i64,
    /// Seconds heard, and songs listened to, each day. A day with nothing listened to (only skips) has no second.
    pub secs: Vec<u32>,
    pub listens: Vec<u32>,
    /// The song heard the longest each day that has one ("Title · Artist").
    pub top: HashMap<u16, String>,
    /// The year of the oldest song of the history (this year when there is none).
    pub oldest: i64,
}

pub fn year_days(h: &History, year: i64, off: &dyn Fn(u64) -> i64) -> YearDays {
    let local = |at: u64| (at as i64 + off(at)).div_euclid(86_400);
    let start = days_from_civil(year, 1, 1);
    let n = (days_from_civil(year + 1, 1, 1) - start) as usize;
    let mut d = YearDays { year, start, secs: vec![0; n], listens: vec![0; n], top: HashMap::new(), oldest: year };
    if let Some(p) = h.plays.first() {
        d.oldest = civil_from_days(local(p.at)).0;
    }
    let mut songs: HashMap<(u16, u32), u32> = HashMap::new();
    // (two days of room: no offset is longer)
    let (from, to) = (((start - 2) * 86_400).max(0) as u64, ((start + n as i64 + 2) * 86_400).max(0) as u64);
    for p in h.plays.iter().filter(|p| p.at >= from && p.at < to) {
        let Some(i) = usize::try_from(local(p.at) - start).ok().filter(|i| *i < n) else { continue };
        d.secs[i] = d.secs[i].saturating_add(p.heard);
        if p.heard >= LISTENED {
            d.listens[i] += 1;
            *songs.entry((i as u16, p.song)).or_default() += p.heard;
        }
    }
    for i in 0..n {
        if d.listens[i] == 0 {
            d.secs[i] = 0;
        }
    }
    let mut best: HashMap<u16, (u32, u32)> = HashMap::new();
    for ((day, song), secs) in songs {
        let b = best.entry(day).or_insert((secs, song));
        // (always the same one: the first known when two were heard as long)
        if secs > b.0 || secs == b.0 && song < b.1 {
            *b = (secs, song);
        }
    }
    d.top = best
        .into_iter()
        .map(|(day, (_, song))| {
            let s = &h.songs[song as usize];
            (day, [s.title.as_str(), s.artist.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · "))
        })
        .collect();
    d
}

/// The songs listened to on a local day, each once, in the order they were first heard.
pub fn day_songs(h: &History, day: i64, off: &dyn Fn(u64) -> i64) -> Vec<Song> {
    let (from, to) = (((day - 2) * 86_400).max(0) as u64, ((day + 3) * 86_400).max(0) as u64);
    let mut seen = HashSet::new();
    h.plays
        .iter()
        .filter(|p| p.at >= from && p.at < to && p.heard >= LISTENED && (p.at as i64 + off(p.at)).div_euclid(86_400) == day)
        .filter(|p| seen.insert(p.song))
        .map(|p| h.song(p).clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(days_from_civil(2026, 12, 5), 20_792);
        for z in [-1000, 0, 59, 60, 11_016, 11_017, 20_792, 40_000] {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z);
        }
        assert_eq!(civil_from_days(20_792), (2026, 12, 5));
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
        assert_eq!(weekday(0), 3); // a Thursday
        assert_eq!(weekday(days_from_civil(2026, 12, 5)), 5); // a Saturday
        assert_eq!(Period::parse("year"), Some(Period::Year));
        assert_eq!(Period::parse("x"), None);
    }

    /// Paris in winter: UTC+1.
    fn paris(_: u64) -> i64 {
        3600
    }

    fn day(y: i64, m: u32, d: u32, h: u32, min: u32) -> u64 {
        // a local time in Paris (UTC+1), as UTC seconds
        (days_from_civil(y, m, d) * 86_400 + (h * 3600 + min * 60) as i64 - 3600) as u64
    }

    fn history(plays: &[(u64, u32, &str, &str, &str)]) -> History {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let f = std::env::temp_dir().join(format!("plume-recap-{}-{n}.tsv", std::process::id()));
        let _ = std::fs::remove_file(&f);
        let mut h = History::load_from(&f, 10_000, 1 << 24);
        for (at, heard, key, title, artist) in plays {
            h.add(*at, *heard, key, title, artist);
        }
        let _ = std::fs::remove_file(&f);
        h
    }

    fn genre(s: &Song) -> Option<String> {
        Some(
            match main_artist(&s.artist, &s.key).0.as_str() {
                "Kid Marmalade" | "Lou Gravel" => "hiphop",
                "Mina Volt" => "pop",
                "Nobody Knows" => "",
                _ => crate::taste::OTHER,
            }
            .into(),
        )
    }

    #[test]
    fn the_calendar_of_a_year() {
        let h = history(&[
            (day(2025, 12, 31, 23, 30), 100, "yt:n", "New Year", "Mina Volt"),
            // (half past midnight in Paris: still the day before in UTC)
            (day(2026, 1, 1, 0, 30), 200, "yt:a", "One", "Lou Gravel"),
            (day(2026, 1, 1, 9, 0), 90, "yt:b", "Two", ""),
            (day(2026, 1, 1, 9, 30), 90, "yt:b", "Two", ""),
            (day(2026, 1, 1, 10, 0), 150, "yt:a", "One", "Lou Gravel"),
            // only a skip: no music that day
            (day(2026, 3, 1, 10, 0), 5, "yt:a", "One", "Lou Gravel"),
            (day(2026, 12, 31, 23, 59), 60, "yt:b", "Two", ""),
        ]);
        let y = year_days(&h, 2026, &paris);
        assert_eq!((y.year, y.start, y.secs.len(), y.oldest), (2026, days_from_civil(2026, 1, 1), 365, 2025));
        assert_eq!((y.secs[0], y.listens[0], y.secs[59], y.secs[364]), (530, 4, 0, 60));
        assert_eq!(y.secs.iter().filter(|s| **s > 0).count(), 2);
        assert_eq!((y.top[&0].as_str(), y.top[&364].as_str()), ("One · Lou Gravel", "Two"));
        assert_eq!(year_days(&h, 2025, &paris).secs[364], 100);
        assert_eq!(year_days(&h, 2024, &paris).secs.len(), 366);
        let keys = |d: i64| day_songs(&h, d, &paris).into_iter().map(|s| s.key).collect::<Vec<_>>();
        assert_eq!(keys(y.start), ["yt:a", "yt:b"]);
        assert_eq!(keys(y.start - 1), ["yt:n"]);
        assert!(keys(y.start + 59).is_empty());
        // nothing heard yet
        let none = year_days(&history(&[]), 2026, &paris);
        assert_eq!((none.oldest, none.secs.iter().sum::<u32>()), (2026, 0));
    }

    #[test]
    fn the_numbers() {
        let h = history(&[
            // November (another month)
            (day(2026, 11, 28, 22, 0), 200, "yt:old", "Old Song", "Mina Volt"),
            // December: Kid Marmalade three times, Lou Gravel twice, Mina Volt once, a skip, an unknown genre
            (day(2026, 12, 1, 21, 10), 200, "yt:a", "Concrete Lullaby", "Kid Marmalade"),
            (day(2026, 12, 1, 21, 20), 180, "yt:a", "Concrete Lullaby", "Kid Marmalade"),
            (day(2026, 12, 2, 21, 5), 150, "yt:b", "Pigeon Money", "Kid Marmalade, Lou Gravel"),
            (day(2026, 12, 2, 8, 0), 240, "yt:c", "Elevator Psalm", "Lou Gravel"),
            (day(2026, 12, 3, 21, 40), 100, "yt:c", "Elevator Psalm", "Lou Gravel"),
            (day(2026, 12, 3, 9, 0), 120, "yt:d", "Sugar Satellite", "Mina Volt"),
            (day(2026, 12, 3, 9, 5), 8, "yt:e", "Tin Halo", "Dee Ombre"),
            (day(2026, 12, 5, 0, 30), 60, "yt:f", "Unfindable Hum", "Nobody Knows"),
        ]);
        let from = day(2026, 12, 1, 0, 0);
        let r = compute(&h, from, day(2026, 12, 31, 0, 0), &paris, &genre);
        assert_eq!(r.secs, 200 + 180 + 150 + 240 + 100 + 120 + 8 + 60);
        assert_eq!(r.listens, 7); // the 8-second skip is time, not a listen
        assert_eq!(r.songs, 5);
        assert_eq!(r.artists, 4); // "Kid Marmalade, Lou Gravel" is Kid Marmalade's
        let names: Vec<(&str, usize)> = r.top_artists.iter().map(|a| (a.name.as_str(), a.plays)).collect();
        assert_eq!(names, [("Kid Marmalade", 3), ("Lou Gravel", 2), ("Mina Volt", 1), ("Nobody Knows", 1)]);
        assert_eq!(r.top_artists[0].song, "yt:a");
        let songs: Vec<(&str, usize)> = r.top_songs.iter().map(|s| (s.key.as_str(), s.plays)).collect();
        // a and c twice (a has more time), then the ones played once by time
        assert_eq!(songs, [("yt:a", 2), ("yt:c", 2), ("yt:b", 1), ("yt:d", 1), ("yt:f", 1)]);
        // genres by time: hip-hop 870 s, pop 120 s; the unknown and "other" do not count
        assert_eq!(r.genres.len(), 2);
        assert_eq!(r.genres[0].0, "hiphop");
        assert!((r.genres[0].1 - 870.0 / 990.0).abs() < 1e-4);
        // 21 h local is the busiest hour (200+180+150+100), not 20 h UTC
        assert_eq!(r.hour, Some(21));
        // Tuesday Dec 1 (380 s) < Wednesday Dec 2 (390 s): Wednesday
        assert_eq!(r.day, Some(2));
        // Dec 1, 2, 3 in a row, then the 5th (00:30 local, still the 4th in UTC: the 5th here)
        assert_eq!(r.streak, 3);
        assert_eq!(r.first, Some(day(2026, 11, 28, 22, 0)));
        assert!(r.enough());
        // the same plays, read as UTC: the late-night play moves to the 4th, and the streak grows to 4
        let utc = compute(&h, from - 3600, day(2026, 12, 31, 0, 0), &|_| 0, &genre);
        assert_eq!(utc.streak, 4);
        assert_eq!(utc.hour, Some(20));
        // all time: November counts
        let all = compute(&h, 0, u64::MAX, &paris, &genre);
        assert_eq!(all.listens, 8);
        assert_eq!(all.top_artists[2], TopArtist { name: "Mina Volt".into(), plays: 2, secs: 320, song: "yt:old".into() });
    }

    /// An artist whose name holds a comma ("Tyler, The Creator") is counted and shown under that whole name, as
    /// YouTube Music names them, not as its first word ("Tyler").
    #[test]
    fn an_artist_whose_name_holds_a_comma() {
        crate::artist::learn("yt:recpk00001", vec![("Paper, The Kettle".into(), "UCpk".into()), ("Lou Gravel".into(), "UClg".into())]);
        crate::artist::learn("yt:recpk00002", vec![("Paper, The Kettle".into(), "UCpk".into())]);
        let h = history(&[
            (day(2026, 12, 1, 10, 0), 200, "yt:recpk00001", "Hum", "Paper, The Kettle, Lou Gravel"),
            (day(2026, 12, 1, 10, 5), 200, "yt:recpk00002", "Whistle", "Paper, The Kettle"),
            (day(2026, 12, 1, 10, 9), 200, "yt:recpk00003", "Other", "Paper"),
        ]);
        let r = compute(&h, 0, u64::MAX, &paris, &genre);
        let names: Vec<(&str, usize)> = r.top_artists.iter().map(|a| (a.name.as_str(), a.plays)).collect();
        assert_eq!(names, [("Paper, The Kettle", 2), ("Paper", 1)]);
        assert_eq!(r.artists, 2);
        assert_eq!(r.top_artists[0].song, "yt:recpk00001");
    }

    #[test]
    fn periods() {
        let now = day(2026, 12, 5, 15, 0);
        assert_eq!(period_start(Period::Month, now, &paris), day(2026, 12, 1, 0, 0));
        assert_eq!(period_start(Period::Year, now, &paris), day(2026, 1, 1, 0, 0));
        assert_eq!(period_start(Period::All, now, &paris), 0);
        // just after midnight on the 1st, local: already the new month
        let now = day(2027, 1, 1, 0, 20);
        assert_eq!(period_start(Period::Month, now, &paris), day(2027, 1, 1, 0, 0));
        assert_eq!(period_start(Period::Year, now, &paris), day(2027, 1, 1, 0, 0));
    }

    #[test]
    fn little_or_nothing() {
        let r = compute(&history(&[]), 0, u64::MAX, &paris, &genre);
        assert_eq!(r, Recap::default());
        assert!(!r.enough());
        let r =
            compute(&history(&[(day(2026, 12, 1, 9, 0), 10, "yt:a", "A", "B"), (day(2026, 12, 1, 9, 1), 300, "yt:b", "B", "")]), 0, u64::MAX, &paris, &genre);
        assert_eq!((r.listens, r.songs, r.artists, r.secs, r.streak), (1, 1, 0, 310, 1));
        assert!(r.top_artists.is_empty() && r.genres.is_empty() && !r.enough());
        assert_eq!(r.hour, Some(9));
    }

    #[test]
    fn a_long_streak_and_a_gap() {
        let mut v = Vec::new();
        for d in 1..=10 {
            v.push((day(2026, 3, d, 12, 0), 100, "yt:a", "A", "Band"));
        }
        for d in 13..=30 {
            v.push((day(2026, 3, d, 12, 0), 100, "yt:a", "A", "Band"));
        }
        // a skip alone does not keep a streak going
        v.push((day(2026, 3, 31, 12, 0), 5, "yt:a", "A", "Band"));
        v.push((day(2026, 4, 1, 12, 0), 100, "yt:a", "A", "Band"));
        let r = compute(&history(&v), 0, u64::MAX, &paris, &genre);
        assert_eq!(r.streak, 18);
    }
}
