//! The order of a playlist's songs: moving some of them, undoing it, the queue that follows, and a playlist imported
//! again without losing the person's order.

use crate::library::Track;
use std::collections::{HashMap, HashSet};

/// Moves the songs at `rows` (any order, any of them) so that they sit together before position `to` of the list as it
/// is now (0: at the top, its length: at the bottom). Returns where the first of them is now.
pub fn move_rows<T: Clone>(list: &mut Vec<T>, rows: &[usize], to: usize) -> usize {
    let set: HashSet<usize> = rows.iter().copied().filter(|i| *i < list.len()).collect();
    let to = to.min(list.len());
    let mut moved = Vec::with_capacity(set.len());
    let mut rest = Vec::with_capacity(list.len());
    let mut at = 0;
    for (i, x) in list.iter().enumerate() {
        if set.contains(&i) {
            moved.push(x.clone());
        } else {
            if i < to {
                at += 1;
            }
            rest.push(x.clone());
        }
    }
    rest.splice(at..at, moved);
    *list = rest;
    at
}

/// Each song with its rank among its own copies (a song can be twice in a list).
fn numbered(list: &[String]) -> Vec<(&str, usize)> {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    list.iter()
        .map(|k| {
            let n = seen.entry(k).or_default();
            *n += 1;
            (k.as_str(), *n)
        })
        .collect()
}

/// `list` put back in the order of `like`: songs that came since stay after the others, in their order.
pub fn in_order_of(list: &[String], like: &[String]) -> Vec<String> {
    let rank: HashMap<(&str, usize), usize> = numbered(like).into_iter().enumerate().map(|(i, k)| (k, i)).collect();
    let mut v: Vec<(usize, &String)> =
        numbered(list).iter().zip(list).enumerate().map(|(i, (k, s))| (rank.get(k).copied().unwrap_or(like.len() + i), s)).collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1.clone()).collect()
}

/// The queue of a playlist that was put in the order `after`: its songs take that order in the places they hold;
/// songs queued by hand or by autoplay keep theirs. `cur` is where the song playing is. Returns the same for the new
/// queue.
pub fn queue_in_order(queue: &[String], cur: usize, after: &[String]) -> (Vec<String>, usize) {
    let rank: HashMap<(&str, usize), usize> = numbered(after).into_iter().enumerate().map(|(i, k)| (k, i)).collect();
    let mut places = Vec::new();
    let mut songs = Vec::new();
    for (i, k) in numbered(queue).iter().enumerate() {
        if let Some(r) = rank.get(k) {
            places.push(i);
            songs.push((*r, i));
        }
    }
    songs.sort();
    let mut out = queue.to_vec();
    let mut pos = cur;
    for (place, (_, from)) in places.into_iter().zip(songs) {
        out[place] = queue[from].clone();
        if from == cur {
            pos = place;
        }
    }
    (out, pos)
}

/// A playlist imported again: the person's order and the songs they have stay; the new ones go to the end.
/// Returns the list and how many are new. `same`: the same song under two keys.
pub fn merge(mine: &[String], theirs: &[String], same: impl Fn(&str, &str) -> bool) -> (Vec<String>, usize) {
    let mut out = mine.to_vec();
    for t in theirs {
        if !out.iter().any(|m| m == t || same(m, t)) {
            out.push(t.clone());
        }
    }
    let n = out.len() - mine.len();
    (out, n)
}

/// `now` with the songs that a removal took out (`before` was the list, `after` what it left) back beside the songs
/// they followed, never before place `from`. `cur` is where the song playing is; returns the same for the new list.
pub fn put_back(now: &[String], before: &[String], after: &[String], from: usize, cur: usize) -> (Vec<String>, usize) {
    // (which songs were taken out: those of `before` that `after` does not have, read side by side)
    let mut rest = after.iter().peekable();
    let (mut out, mut cur) = (now.to_vec(), cur);
    // where the song before the one looked at is now
    let mut last: Option<usize> = None;
    for k in before {
        let next = last.map_or(0, |l| l + 1).min(out.len());
        if rest.next_if(|a| *a == k).is_some() {
            if let Some(i) = out[next..].iter().position(|x| x == k) {
                last = Some(next + i);
            }
            continue;
        }
        let at = next.max(from).min(out.len());
        out.insert(at, k.to_string());
        if at <= cur && !now.is_empty() {
            cur += 1;
        }
        last = Some(at);
    }
    (out, cur)
}

/// How a list of songs is shown: in its own order, or by one of its columns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Own,
    Title,
    Artist,
    Album,
    Length,
    /// The last added first.
    Added,
    /// From the slowest to the fastest (what Plume Music estimated).
    Tempo,
}

pub const SORTS: [Sort; 7] = [Sort::Own, Sort::Title, Sort::Artist, Sort::Album, Sort::Length, Sort::Added, Sort::Tempo];

impl Sort {
    /// Its name in settings.json.
    pub fn code(self) -> &'static str {
        match self {
            Sort::Own => "",
            Sort::Title => "title",
            Sort::Artist => "artist",
            Sort::Album => "album",
            Sort::Length => "length",
            Sort::Added => "added",
            Sort::Tempo => "tempo",
        }
    }
    pub fn parse(s: &str) -> Sort {
        SORTS.into_iter().find(|x| x.code() == s).unwrap_or_default()
    }
}

/// The places in `list` of the songs that hold every word of `find` (title, artist or album, whatever the case and the
/// accents), in the order `sort` (songs that say nothing there come last; equal ones keep the list's order).
pub fn arrange<'a>(list: &[String], find: &str, sort: Sort, song: impl Fn(&str) -> Option<&'a Track>) -> Vec<usize> {
    let words = crate::yt::fold_words(find);
    let mut v: Vec<usize> = (0..list.len()).collect();
    if !words.is_empty() {
        v.retain(|i| {
            song(&list[*i]).is_some_and(|t| {
                let hay = crate::yt::fold_words(&format!("{} {} {}", t.title, t.artist, t.album)).join(" ");
                words.iter().all(|w| hay.contains(w.as_str()))
            })
        });
    }
    let text = |i: &usize, f: fn(&Track) -> &String| {
        let s = song(&list[*i]).map(|t| crate::yt::fold_words(f(t)).join(" ")).unwrap_or_default();
        (s.is_empty(), s)
    };
    match sort {
        Sort::Own => {}
        Sort::Title => v.sort_by_cached_key(|i| text(i, |t| &t.title)),
        Sort::Artist => v.sort_by_cached_key(|i| text(i, |t| &t.artist)),
        Sort::Album => v.sort_by_cached_key(|i| text(i, |t| &t.album)),
        Sort::Length => v.sort_by_cached_key(|i| {
            let ms = song(&list[*i]).map_or(0, |t| (t.dur * 1000.0) as u64);
            (ms == 0, ms)
        }),
        Sort::Added => v.sort_by_cached_key(|i| std::cmp::Reverse(song(&list[*i]).map_or(0, |t| t.added))),
        Sort::Tempo => v.sort_by_cached_key(|i| {
            let bpm = song(&list[*i]).map_or(0, |t| (t.bpm * 10.0) as u64);
            (bpm == 0, bpm)
        }),
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(s: &str) -> Vec<String> {
        s.chars().map(String::from).collect()
    }
    fn j(v: &[String]) -> String {
        v.concat()
    }

    #[test]
    fn moving() {
        let go = |s: &str, rows: &[usize], to: usize| {
            let mut v = l(s);
            let at = move_rows(&mut v, rows, to);
            (j(&v), at)
        };
        assert_eq!(go("abcde", &[0], 3), ("bcade".into(), 2));
        assert_eq!(go("abcde", &[3], 1), ("adbce".into(), 1));
        // where it already is: nothing changes
        assert_eq!(go("abcde", &[2], 2), ("abcde".into(), 2));
        assert_eq!(go("abcde", &[2], 3), ("abcde".into(), 2));
        // several together, whatever the order they were picked in, even around the place
        assert_eq!(go("abcde", &[4, 0], 2), ("baecd".into(), 1));
        assert_eq!(go("abcde", &[1, 2, 3], 2), ("abcde".into(), 1));
        assert_eq!(go("abcde", &[1, 3], 5), ("acebd".into(), 3));
        assert_eq!(go("abcde", &[4, 2], 0), ("ceabd".into(), 0));
        // out of range
        assert_eq!(go("ab", &[7], 9), ("ab".into(), 2));
    }

    #[test]
    fn undoing() {
        assert_eq!(j(&in_order_of(&l("cab"), &l("abc"))), "abc");
        // a song was removed and another added since
        assert_eq!(j(&in_order_of(&l("cxa"), &l("abc"))), "acx");
        // copies
        assert_eq!(j(&in_order_of(&l("bbaa"), &l("abab"))), "abab");
    }

    #[test]
    fn songs_come_back_where_they_were() {
        let go = |now: &str, before: &str, after: &str| j(&put_back(&l(now), &l(before), &l(after), 0, 0).0);
        // nothing changed since: the list of before
        assert_eq!(go("ad", "abcd", "ad"), "abcd");
        assert_eq!(go("bcd", "abcd", "bcd"), "abcd");
        assert_eq!(go("", "ab", ""), "ab");
        // songs added, moved or removed since stay as they are
        assert_eq!(go("axd", "abcd", "ad"), "abcxd");
        assert_eq!(go("da", "abcd", "ad"), "dabc");
        assert_eq!(go("d", "abcd", "ad"), "bcd");
        // a song twice in the list: the one taken out comes back, no other
        assert_eq!(go("aca", "abaca", "aca"), "abaca");
        // the queue: "c" plays (place 1 now); what comes back never lands before it, and it stays the one playing
        let (q, p) = put_back(&l("bcd"), &l("abcde"), &l("bcd"), 2, 1);
        assert_eq!((j(&q), p), ("bcade".into(), 1));
        let (q, p) = put_back(&l("acd"), &l("abcd"), &l("acd"), 0, 1);
        assert_eq!((j(&q), p), ("abcd".into(), 2));
    }

    #[test]
    fn a_list_found_and_sorted() {
        let t = |title: &str, artist: &str, album: &str, dur: f64, added: u64| Track {
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            dur,
            added,
            ..Default::default()
        };
        let songs: HashMap<&str, Track> = HashMap::from([
            ("1", t("Étoile", "Nova Quill", "", 200.0, 5)),
            ("2", t("blue kettle", "The Tin Boats", "Harbour", 0.0, 9)),
            ("3", t("Anchor", "Étienne Bay", "Boats", 100.0, 1)),
        ]);
        let list = l("1232");
        let go = |find: &str, sort: Sort| arrange(&list, find, sort, |k| songs.get(k));
        assert_eq!(go("", Sort::Own), [0, 1, 2, 3]);
        // whatever the case and the accents, in the title, the artist or the album; every word
        assert_eq!(go("etoile", Sort::Own), [0]);
        assert_eq!(go("BOATS", Sort::Own), [1, 2, 3]);
        assert_eq!(go("boats blue", Sort::Own), [1, 3]);
        assert!(go("zebra", Sort::Own).is_empty());
        assert_eq!(go("", Sort::Title), [2, 1, 3, 0]);
        assert_eq!(go("", Sort::Artist), [2, 0, 1, 3]);
        // nothing said: last
        assert_eq!(go("", Sort::Album), [2, 1, 3, 0]);
        assert_eq!(go("", Sort::Length), [2, 0, 1, 3]);
        assert_eq!(go("", Sort::Added), [1, 3, 0, 2]);
        // no tempo known: the order of the list; else slow to fast, the unknown ones last
        assert_eq!(go("", Sort::Tempo), [0, 1, 2, 3]);
        let mut known = songs.clone();
        known.get_mut("1").unwrap().bpm = 124.0;
        known.get_mut("3").unwrap().bpm = 88.0;
        assert_eq!(arrange(&list, "", Sort::Tempo, |k| known.get(k)), [2, 0, 1, 3]);
        for s in SORTS {
            assert_eq!(Sort::parse(s.code()), s);
        }
        assert_eq!(Sort::parse("from a later version"), Sort::Own);
    }

    #[test]
    fn the_queue_follows() {
        // "b" plays; the playlist becomes c b a d
        let (q, p) = queue_in_order(&l("abcd"), 1, &l("cbad"));
        assert_eq!((j(&q), p), ("cbad".into(), 1));
        // the song playing is moved to the end
        let (q, p) = queue_in_order(&l("abcd"), 0, &l("bcda"));
        assert_eq!((j(&q), p), ("bcda".into(), 3));
        // a song queued by hand (x) and autoplay (z) keep their places
        let (q, p) = queue_in_order(&l("axbcz"), 0, &l("acb"));
        assert_eq!((j(&q), p), ("axcbz".into(), 0));
        // x is the one playing
        let (q, p) = queue_in_order(&l("axbc"), 1, &l("cba"));
        assert_eq!((j(&q), p), ("cxba".into(), 1));
        // a song removed from the queue stays out of it
        let (q, p) = queue_in_order(&l("acd"), 1, &l("dcba"));
        assert_eq!((j(&q), p), ("dca".into(), 1));
        // a song twice in the playlist, the second one playing
        let (q, p) = queue_in_order(&l("aba"), 2, &l("aab"));
        assert_eq!((j(&q), p), ("aab".into(), 1));
    }

    #[test]
    fn importing_again() {
        let same = |a: &str, b: &str| a == "B" && b == "b";
        let (v, n) = merge(&l("cBa"), &l("abcde"), same);
        assert_eq!((j(&v), n), ("cBade".into(), 2));
        let (v, n) = merge(&l("cba"), &l("ab"), same);
        assert_eq!((j(&v), n), ("cba".into(), 0));
    }

    #[test]
    fn long_lists() {
        let before: Vec<String> = (0..5000).map(|i| i.to_string()).collect();
        let mut after = before.clone();
        let rows: Vec<usize> = (0..5000).step_by(2).collect();
        let t = std::time::Instant::now();
        move_rows(&mut after, &rows, 5000);
        let (q, p) = queue_in_order(&before, 10, &after);
        assert!(t.elapsed().as_millis() < 500);
        assert_eq!((q, p), (after, 2500 + 5));
    }
}
