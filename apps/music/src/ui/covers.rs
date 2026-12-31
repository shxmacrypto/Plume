//! The covers given to the graphics card, whose memory is the PC's own on most laptops: many while pages are scrolled,
//! few once they are still. What the last image showed is never dropped: nothing on screen is made again.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// The covers kept (bytes, and how many): pages of cards to scroll back to without decoding…
pub const KEPT: usize = 104 << 20;
const COUNT: usize = 300;
/// …and once no other cover was shown for `STILL`.
const KEPT_STILL: usize = 12 << 20;
const STILL: Duration = Duration::from_secs(5);

/// In the key of a source: its picture in its own shape (a video's), not cut square.
pub const WIDE: u64 = 1 << 47;

struct Held {
    src: u64,
    px: u32,
    /// The image that showed it last.
    at: u64,
}

/// Which covers the graphics card holds, by the key of their picture.
#[derive(Default)]
pub struct Covers {
    held: HashMap<u64, Held>,
    image: u64,
    /// When the last one came, until those too many since are dropped.
    came: Option<Instant>,
}

fn bytes(px: u32) -> usize {
    (px * px * 4) as usize
}

impl Covers {
    /// The cover `src` (`art::key`), `px` pixels wide, is shown by this image: the key of its picture.
    pub fn show(&mut self, src: u64, px: u32) -> u64 {
        let k = src ^ (px as u64) << 48;
        if self.held.insert(k, Held { src, px, at: self.image }).is_none() {
            self.came = Some(Instant::now());
        }
        k
    }

    /// An image is done: the covers to drop so that at most `most` bytes are kept, those shown longest ago first.
    pub fn done(&mut self, most: usize) -> Vec<u64> {
        let now = self.image;
        self.image += 1;
        self.trim(now, most)
    }

    /// Every tick: the covers to drop once the page is still.
    pub fn still(&mut self) -> Vec<u64> {
        if self.came.is_none_or(|t| t.elapsed() < STILL) {
            return Vec::new();
        }
        self.came = None;
        self.trim(self.image.saturating_sub(1), KEPT_STILL)
    }

    /// Nobody sees the window: all but what its last image showed.
    pub fn rest(&mut self) -> Vec<u64> {
        self.trim(self.image.saturating_sub(1), 0)
    }

    /// Drops the oldest until `most` bytes are left, never those of the image `now`.
    fn trim(&mut self, now: u64, most: usize) -> Vec<u64> {
        let mut all: usize = self.held.values().map(|h| bytes(h.px)).sum();
        let mut left = self.held.len();
        if all <= most && left <= COUNT {
            return Vec::new();
        }
        let mut old: Vec<(u64, u64, u32)> = self.held.iter().filter(|(_, h)| h.at < now).map(|(k, h)| (h.at, *k, h.px)).collect();
        old.sort_unstable();
        // (a little further than asked: not one more at every image of a long scroll)
        let (aim, few) = (most - most / 8, COUNT - COUNT / 8);
        let mut gone = Vec::new();
        for (_, k, px) in old {
            if all <= aim && left <= few {
                break;
            }
            all -= bytes(px);
            left -= 1;
            self.held.remove(&k);
            gone.push(k);
        }
        gone
    }

    /// The picture of `src` changed: every size and shape of it, to be dropped.
    pub fn forget(&mut self, src: u64) -> Vec<u64> {
        let gone: Vec<u64> = self.held.iter().filter(|(_, h)| (h.src ^ src) & !WIDE == 0).map(|(k, _)| *k).collect();
        for k in &gone {
            self.held.remove(k);
        }
        gone
    }

    /// How many are kept, and their size (tests).
    #[cfg(any(test, feature = "test-hook"))]
    pub fn size(&self) -> (usize, usize) {
        (self.held.len(), self.held.values().map(|h| bytes(h.px)).sum())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_scroll_stays_within_its_memory_and_keeps_what_is_seen() {
        let mut c = Covers::default();
        let mut seen = Vec::new();
        for page in 0..200u64 {
            seen = (0..30).map(|i| c.show(page * 12 + i, 320)).collect();
            let gone = c.done(KEPT);
            assert!(c.size().1 <= KEPT && !seen.iter().any(|k| gone.contains(k)), "{page}");
        }
        let there = |c: &Covers| seen.iter().all(|k| c.held.contains_key(k));
        // still: not yet, then only a little more than what is seen, once
        assert!(c.still().is_empty());
        c.came = Instant::now().checked_sub(STILL);
        assert!(!c.still().is_empty() && c.size().1 <= KEPT_STILL && there(&c) && c.still().is_empty());
        // out of sight: only the last image
        c.show(5000, 48);
        c.done(KEPT);
        seen.iter().enumerate().for_each(|(i, _)| assert!(c.show(199 * 12 + i as u64, 320) != 0));
        c.done(KEPT);
        assert_eq!((c.rest().len(), c.size().0, there(&c)), (1, 30, true));
        // small ones: not more of them for all that
        for page in 0..20 {
            (0..40).for_each(|i| assert!(c.show(10_000 + page * 40 + i, 48) != 0));
            c.done(KEPT);
        }
        assert!((COUNT - COUNT / 8..=COUNT).contains(&c.size().0));
        c.rest();
        // more on screen than the limit: all of it stays
        for i in 0..500 {
            c.show(i, 200);
        }
        assert_eq!((c.done(1 << 20).len(), c.size().0), (40, 500));
    }

    #[test]
    fn a_picture_that_changed_leaves_in_every_size_and_shape() {
        let mut c = Covers::default();
        let mut all = [c.show(1, 48), c.show(1, 320), c.show(1 ^ WIDE, 160)].to_vec();
        c.show(2, 48);
        let mut gone = c.forget(1);
        gone.sort_unstable();
        all.sort_unstable();
        assert_eq!((gone, c.size().0), (all, 1));
    }
}
