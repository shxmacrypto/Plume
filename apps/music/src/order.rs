//! The order of a playlist's songs: moving some of them, undoing it, the queue that follows, and a playlist imported
//! again without losing the person's order.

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
