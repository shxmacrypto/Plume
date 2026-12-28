//! The last moments, kept in memory as the encoder gave them: nothing is written to the disk until a clip is asked.
//!
//! They are held in pieces that each begin with a whole picture (one a second). The oldest piece goes when the next one
//! is already older than what is kept. A clip takes hold of the pieces it needs: nothing is copied, and the capture
//! goes on meanwhile.

use super::clock::SECOND;
use std::{collections::VecDeque, sync::Arc};

/// What a packet belongs to: the picture, or a sound (0: everything together; 1: the microphone alone).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Track {
    Picture,
    Sound(u8),
}

#[derive(Clone, Copy, Debug)]
pub struct Packet {
    pub track: Track,
    /// When (100 ns, the PC's clock).
    pub at: i64,
    /// A whole picture.
    pub key: bool,
    /// Where its bytes are in the piece.
    pub from: u32,
    pub len: u32,
}

#[derive(Default)]
pub struct Piece {
    pub bytes: Box<[u8]>,
    pub packets: Vec<Packet>,
    /// The time of its first picture.
    pub start: i64,
}

impl Piece {
    pub fn data(&self, p: &Packet) -> &[u8] {
        self.bytes.get(p.from as usize..(p.from + p.len) as usize).unwrap_or(&[])
    }
}

pub struct Ring {
    /// What is kept (100 ns), and the most memory it may take.
    keep: i64,
    most: usize,
    pieces: VecDeque<Arc<Piece>>,
    /// The piece being filled: its bytes, its packets, its start.
    bytes: Vec<u8>,
    packets: Vec<Packet>,
    start: i64,
    held: usize,
    newest: i64,
    /// Encoded pictures are awaited until one that stands on its own.
    begun: bool,
}

/// The pieces of a clip, and what it is to hold.
#[derive(Clone)]
pub struct Cut {
    pub pieces: Vec<Arc<Piece>>,
    /// From this whole picture, until.
    pub from: i64,
    pub until: i64,
}

/// Kept over what is asked: a clip is taken an instant after the key, and starts at the whole picture before.
const MORE: i64 = 2 * SECOND;

/// Without a picture for that long, what was before and what comes after are not one clip (the PC slept, or the capture
/// took long to come back). Even when nothing moves, there is a picture each second.
const HOLE: i64 = 5 * SECOND;

impl Ring {
    pub fn new(keep: i64, most: usize) -> Ring {
        Ring { keep, most, pieces: VecDeque::new(), bytes: vec![], packets: vec![], start: 0, held: 0, newest: 0, begun: false }
    }

    /// How much is kept (100 ns).
    pub fn keep(&self) -> i64 {
        self.keep
    }

    /// Changes how much is kept, without losing what is there.
    pub fn resize(&mut self, keep: i64, most: usize) {
        (self.keep, self.most) = (keep, most);
        self.trim();
    }

    /// A picture: `write` lays its bytes at the end of the piece.
    pub fn picture(&mut self, at: i64, key: bool, write: impl FnOnce(&mut Vec<u8>)) {
        if key {
            if self.begun && at - self.newest > HOLE {
                self.clear();
            }
            // (known before the piece is closed: what this picture makes too old goes at once)
            self.newest = self.newest.max(at);
            self.close();
            self.start = at;
            self.begun = true;
        }
        if self.begun {
            self.newest = self.newest.max(at);
            self.lay(Track::Picture, at, key, write);
        }
    }

    pub fn sound(&mut self, n: u8, at: i64, write: impl FnOnce(&mut Vec<u8>)) {
        // Allow for encoder delay. A longer gap starts a new clip at the next key frame.
        if self.begun && at.saturating_sub(self.newest) <= HOLE + MORE {
            self.lay(Track::Sound(n), at, false, write);
        }
    }

    fn lay(&mut self, track: Track, at: i64, key: bool, write: impl FnOnce(&mut Vec<u8>)) {
        let from = self.bytes.len();
        write(&mut self.bytes);
        let len = self.bytes.len() - from;
        self.held += len;
        self.packets.push(Packet { track, at, key, from: from as u32, len: len as u32 });
    }

    /// Ends the piece being filled. It is copied to a place of its exact size: a buffer that grows takes up to twice
    /// what it holds.
    fn close(&mut self) {
        if self.packets.is_empty() {
            return;
        }
        let bytes = self.bytes.as_slice().into();
        self.bytes.clear();
        self.pieces.push_back(Arc::new(Piece { bytes, packets: std::mem::take(&mut self.packets), start: self.start }));
        self.trim();
    }

    fn trim(&mut self) {
        while let Some(second) = self.pieces.get(1).map(|p| p.start) {
            // (the oldest piece is still needed as long as the next one starts after the beginning of what is kept)
            if second > self.newest - self.keep - MORE && self.held <= self.most {
                break;
            }
            let Some(old) = self.pieces.pop_front() else { break };
            self.held -= old.bytes.len();
        }
    }

    /// The `long` before `until` (100 ns). The clip starts at a whole picture: up to a second earlier than asked.
    pub fn before(&mut self, until: i64, long: i64) -> Option<Cut> {
        // (what is being filled is closed where it is: the pictures go on in a piece that does not start with a whole one)
        self.close();
        let until = until.min(self.newest);
        self.cut(until - long, until)
    }

    /// From the whole picture just before `t`, up to `until`.
    fn cut(&self, t: i64, until: i64) -> Option<Cut> {
        let whole = |p: &Arc<Piece>| p.packets.iter().any(|p| p.key);
        let first = self.pieces.iter().rposition(|p| whole(p) && p.start <= t).or_else(|| self.pieces.iter().position(whole))?;
        let from = self.pieces[first].start;
        // (sound that belongs to its first moments may have come with the piece before)
        let pieces = self.pieces.iter().skip(first.saturating_sub(1)).cloned().collect();
        (until >= from).then_some(Cut { pieces, from, until })
    }

    /// How long a clip can be now, and the memory it takes.
    pub fn state(&self) -> (i64, usize) {
        let first = self.pieces.front().map_or(self.start, |p| p.start);
        (if self.begun { (self.newest - first).clamp(0, self.keep.max(0)) } else { 0 }, self.held)
    }

    /// Forgets everything (the game changed, its size changed).
    pub fn clear(&mut self) {
        *self = Ring::new(self.keep, self.most);
    }
}

/// The most memory `keep` seconds may take at `bits` a second: the encoder may go over its average for a while.
pub fn most(keep: i64, bits: u32) -> usize {
    let secs = (keep + MORE) / SECOND + 1;
    (bits as u64 / 8 * secs as u64 / 2 * 3) as usize + (4 << 20)
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = SECOND;

    /// 10 pictures a second of `len` bytes, a whole one each second, and a sound with each.
    fn fill(r: &mut Ring, from: i64, secs: i64, len: usize) {
        for n in 0..secs * 10 {
            let at = from + n * S / 10;
            r.picture(at, n % 10 == 0, |b| b.extend(std::iter::repeat_n(n as u8, len)));
            r.sound(0, at - S / 50, |b| b.extend([1, 2, 3]));
        }
    }

    #[test]
    fn the_oldest_goes() {
        let mut r = Ring::new(5 * S, 1 << 30);
        fill(&mut r, 100 * S, 20, 100);
        let (long, held) = r.state();
        assert_eq!(long, 5 * S);
        assert!(held < 9 * 10 * 103 && held > 7 * 10 * 103, "{held}");
        // whenever the key is pressed, even if the clip is taken an instant later: all that was asked is there
        for n in 0..30 {
            let at = 120 * S + n * S / 10;
            r.picture(at, n % 10 == 0, |b| b.extend([0; 100]));
            let c = r.before(at - S / 2, 5 * S).unwrap();
            assert!(c.until - c.from >= 5 * S && c.until - c.from < 6 * S, "{n}: {}", c.until - c.from);
        }
        let mut r = Ring::new(5 * S, 1 << 30);
        fill(&mut r, 100 * S, 20, 100);
        let c = r.before(i64::MAX, 3 * S).unwrap();
        // the newest picture is at 119.9 s: the whole picture before 116.9 s is at 116 s
        assert_eq!((c.from, c.until), (116 * S, 119 * S + S / 10 * 9));
        let c = r.before(i64::MAX, 100 * S).unwrap();
        assert!(c.from <= 113 * S, "all there is");
        // the key was pressed at 118.2 s: what came after is not in the clip
        let c = r.before(118 * S + S / 5, 2 * S).unwrap();
        assert_eq!((c.from, c.until), (116 * S, 118 * S + S / 5));
        assert!(r.before(S, S).is_none(), "long gone");
    }

    #[test]
    fn it_starts_with_a_whole_picture() {
        let mut r = Ring::new(5 * S, 1 << 30);
        assert!(r.before(i64::MAX, S).is_none() && r.state() == (0, 0));
        r.sound(0, 0, |b| b.push(1));
        r.picture(0, false, |b| b.push(1));
        assert_eq!(r.state(), (0, 0), "a picture that needs the one before is of no use alone");
        r.picture(S, true, |b| b.push(1));
        r.picture(2 * S, false, |b| b.push(1));
        assert_eq!(r.before(i64::MAX, 10 * S).map(|c| (c.from, c.until)), Some((S, 2 * S)));
    }

    #[test]
    fn a_clip_does_not_stop_the_capture() {
        let mut r = Ring::new(4 * S, 1 << 30);
        fill(&mut r, 0, 3, 50);
        let a = r.before(i64::MAX, 2 * S).unwrap();
        // the pictures after go on where they were, and the next clip holds them all
        r.picture(3 * S - S / 20, false, |b| b.push(9));
        let b = r.before(i64::MAX, 2 * S).unwrap();
        let count = |c: &Cut| c.pieces.iter().flat_map(|p| &p.packets).filter(|p| p.track == Track::Picture && p.at >= c.from).count();
        // (2 s before the last picture, at 2.9 s, is 0.9 s: the whole picture before it is the first of all)
        assert_eq!((a.from, b.from), (0, 0));
        assert_eq!((count(&a), count(&b)), (30, 31));
        // the pieces of a clip stay whole while the ring goes on
        let sum: usize = a.pieces.iter().map(|p| p.bytes.len()).sum();
        fill(&mut r, 3 * S, 30, 50);
        assert_eq!(a.pieces.iter().map(|p| p.bytes.len()).sum::<usize>(), sum);
        assert!(a.pieces.iter().all(|p| p.packets.iter().all(|k| p.data(k).len() == k.len as usize)));
    }

    #[test]
    fn a_long_hole_is_not_in_a_clip() {
        let mut r = Ring::new(60 * S, 1 << 30);
        fill(&mut r, 0, 30, 50);
        // the capture was opened again: a second and a half without a picture
        fill(&mut r, 31 * S + S / 2, 10, 50);
        assert_eq!(r.before(i64::MAX, 60 * S).unwrap().from, 0);
        // the PC slept
        fill(&mut r, 9000 * S, 10, 50);
        let c = r.before(i64::MAX, 60 * S).unwrap();
        assert_eq!((c.from, c.until), (9000 * S, 9009 * S + S / 10 * 9));
        assert_eq!(r.state().0, 9 * S + S / 10 * 9);
    }

    #[test]
    fn sound_without_pictures_does_not_fill_the_memory() {
        let hear = |r: &mut Ring, from: i64, secs: i64| (0..secs * 50).for_each(|n| r.sound(0, from + n * S / 50, |b| b.extend([7; 400])));
        let heard = |r: &Ring| r.pieces.iter().flat_map(|p| &p.packets).chain(&r.packets).filter(|p| p.track == Track::Sound(0) && p.len == 400).count();
        let mut r = Ring::new(15 * S, 1 << 30);
        fill(&mut r, 0, 20, 50);
        let was = r.state().1;
        // the PC is locked: no picture for three hours, and the sound goes on
        hear(&mut r, 20 * S, 3 * 3600);
        assert!(heard(&r) <= 7 * 50 && r.state().1 <= was + 7 * 50 * 400, "{} {}", heard(&r), r.state().1);
        // what was kept before can still be saved, and that changes nothing to it
        let c = r.before(i64::MAX, 10 * S).unwrap();
        assert_eq!((c.from, c.until), (9 * S, 19 * S + S / 10 * 9));
        hear(&mut r, 11_000 * S, 3600);
        assert!(heard(&r) <= 7 * 50);
        let real: usize = r.pieces.iter().map(|p| p.bytes.len()).sum::<usize>() + r.bytes.len();
        assert_eq!(real, r.state().1);
        // the pictures come back: it starts again from them, with their sound
        fill(&mut r, 20_000 * S, 3, 50);
        hear(&mut r, 20_003 * S, 1);
        assert_eq!((r.state().0, heard(&r)), (2 * S + S / 10 * 9, 50));
        // a short hole is in the clip, with all its sound, even when it comes before the picture that ends the hole
        let mut r = Ring::new(60 * S, 1 << 30);
        fill(&mut r, 0, 10, 50);
        hear(&mut r, 10 * S, 6);
        r.picture(14 * S + S / 10 * 8, true, |b| b.push(1));
        assert_eq!((r.before(i64::MAX, 60 * S).unwrap().from, heard(&r)), (0, 300));
    }

    #[test]
    fn never_more_memory_than_said() {
        let mut r = Ring::new(60 * S, 20_000);
        fill(&mut r, 0, 60, 500);
        assert!(r.state().1 <= 20_000 + 5_100, "{}", r.state().1);
        let real: usize = r.pieces.iter().map(|p| p.bytes.len()).sum::<usize>() + r.bytes.len();
        assert_eq!(real, r.state().1);
        r.resize(S, 1 << 30);
        assert!(r.state().0 <= S);
        r.clear();
        assert_eq!(r.state(), (0, 0));
        assert!(most(30 * S, 20_000_000) > 75_000_000 && most(30 * S, 20_000_000) < 130_000_000);
    }
}
