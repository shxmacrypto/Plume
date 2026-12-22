//! One sound out of two (the PC's, the microphone's): each piece is laid where its time says, silence fills the rest.
//! 48 000 frames a second, two channels.

use super::clock::SECOND;

pub const RATE: usize = 48_000;
pub type Frame = [i16; 2];

/// A piece this close to the end of the one before simply follows it: clocks tremble, and every correction is a click.
const NEAR: i64 = (RATE / 25) as i64;

pub struct Mixer {
    /// Frames already given away.
    base: i64,
    /// What is after them.
    buf: Vec<[i32; 2]>,
    /// Where the next piece of each source is expected.
    next: Vec<Option<i64>>,
}

pub fn frames(t: i64) -> i64 {
    (t as i128 * RATE as i128 / SECOND as i128) as i64
}

impl Mixer {
    pub fn new(sources: usize) -> Mixer {
        Mixer { base: 0, buf: vec![], next: vec![None; sources] }
    }

    /// Lays a piece of the source `src`, whose first frame belongs at `t` (100 ns) in the video.
    pub fn push(&mut self, src: usize, t: i64, piece: &[Frame]) {
        let Some(next) = self.next.get_mut(src) else { return };
        let told = frames(t);
        let at = match *next {
            // (not where the sound is already given away, or its beginning would be lost)
            Some(n) if (n - told).abs() <= NEAR && (n >= self.base || told < self.base) => n,
            _ => told,
        };
        *next = Some(at + piece.len() as i64);
        // (a piece that comes too late for what was already given away loses its beginning)
        let skip = (self.base - at).clamp(0, piece.len() as i64) as usize;
        let from = (at + skip as i64 - self.base).max(0) as usize;
        let piece = &piece[skip..];
        // nothing sensible is minutes ahead: a wrong clock must not fill the memory
        if piece.is_empty() || from > RATE * 60 {
            return;
        }
        if self.buf.len() < from + piece.len() {
            self.buf.resize(from + piece.len(), [0; 2]);
        }
        for (b, p) in self.buf[from..].iter_mut().zip(piece) {
            b[0] += p[0] as i32;
            b[1] += p[1] as i32;
        }
    }

    /// Where the sound given away stops, in frames.
    pub fn given(&self) -> i64 {
        self.base
    }

    /// The sound up to `t`, silence included, once.
    pub fn take(&mut self, t: i64) -> Vec<Frame> {
        let n = (frames(t) - self.base).max(0) as usize;
        let have = n.min(self.buf.len());
        let clip = |v: i32| v.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        let mut out: Vec<Frame> = self.buf.drain(..have).map(|f| [clip(f[0]), clip(f[1])]).collect();
        out.resize(n, [0; 2]);
        self.base += n as i64;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: i64 = SECOND / 1000;

    #[test]
    fn two_sources_silence_and_clipping() {
        let mut m = Mixer::new(2);
        m.push(0, 0, &[[1000, -1000]; 480]);
        m.push(1, 5 * MS, &[[30000, 5]; 480]);
        let out = m.take(20 * MS);
        assert_eq!(out.len(), 960);
        assert_eq!(out[0], [1000, -1000]);
        assert_eq!(out[300], [31000, -995]);
        assert_eq!(out[600], [30000, 5]);
        assert_eq!(out[800], [0, 0], "nothing came: silence");
        m.push(0, 20 * MS, &[[30000, 0]; 10]);
        m.push(1, 20 * MS, &[[30000, 0]; 10]);
        assert_eq!(m.take(21 * MS)[0], [i16::MAX, 0], "not over the top");
    }

    #[test]
    fn a_trembling_clock_leaves_no_hole() {
        let mut m = Mixer::new(1);
        for (i, off) in [0i64, 3, -2, 5].iter().enumerate() {
            m.push(0, i as i64 * 10 * MS + off * MS, &[[7, 7]; 480]);
        }
        assert!(m.take(40 * MS).iter().all(|f| *f == [7, 7]));
        // a real hole stays one
        m.push(0, 200 * MS, &[[7, 7]; 480]);
        let out = m.take(210 * MS);
        assert_eq!((out.len(), out[0], out[out.len() - 1]), (8160, [0, 0], [7, 7]));
    }

    #[test]
    fn late_pieces_and_wrong_clocks() {
        let mut m = Mixer::new(1);
        m.take(100 * MS);
        m.push(0, 95 * MS, &[[9, 9]; 480]);
        let out = m.take(110 * MS);
        assert_eq!((out.len(), out[0], out[239], out[240]), (480, [9, 9], [9, 9], [0, 0]));
        m.push(0, 3600 * SECOND, &[[1, 1]; 10]);
        m.push(5, 0, &[[1, 1]; 10]);
        assert_eq!(m.take(120 * MS).len(), 480);
        assert_eq!(m.given(), 5760);
    }
}
