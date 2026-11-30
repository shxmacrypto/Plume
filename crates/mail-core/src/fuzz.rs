//! Nourrir les lecteurs (IMAP, messages, HTML) de données hostiles : au hasard, abîmées, immenses, emboîtées. Rien
//! ne doit paniquer ni rester bloqué. Le hasard est rejouable : une graine fixe, et le temps borné.

use std::time::{Duration, Instant};

/// Un générateur simple et rejouable (xorshift).
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }

    /// Une copie abîmée : octets changés, morceaux coupés, doublés, déplacés, mots piégés insérés.
    pub fn mangle(&mut self, data: &[u8]) -> Vec<u8> {
        #[rustfmt::skip]
        const TRAPS: [&[u8]; 24] = [
            b"\r\n", b"\r\n\r\n", b"\0", b"{", b"}", b"{99999999999999999999}\r\n", b"{5}\r\n", b"(", b")", b"((((((((", b"\"", b"\\", b"<", b">", b"&#", b"&",
            b"<!--", b"=?utf-8?q?=0D=0A?=", b"=?", b"--b1\r\n", b"--b1--", b"\xff\xfe", "é€🔑".as_bytes(), "\u{202e}\u{200b}".as_bytes(),
        ];
        let mut out = data.to_vec();
        for _ in 0..1 + self.below(8) {
            let at = self.below(out.len() + 1);
            match self.below(6) {
                0 if at < out.len() => out[at] = self.next() as u8,
                1 => out.truncate(at),
                2 => {
                    let trap = TRAPS[self.below(TRAPS.len())];
                    out.splice(at..at, trap.iter().copied());
                }
                3 => {
                    let end = (at + self.below(64)).min(out.len());
                    let piece = out[at..end].to_vec();
                    out.splice(at..at, piece);
                }
                4 => {
                    let end = (at + self.below(32)).min(out.len());
                    out.drain(at..end);
                }
                _ => {
                    let n = self.below(12);
                    let noise = self.bytes(n);
                    out.splice(at..at, noise);
                }
            }
        }
        out
    }
}

/// Répète `f` pendant ce temps, avec un générateur neuf à chaque graine ; une seule exécution ne doit jamais traîner.
pub fn run(seconds: f32, mut f: impl FnMut(&mut Rng)) -> usize {
    // PLUME_FUZZ=20 : vingt fois plus longtemps, avant une version
    let seconds = seconds * std::env::var("PLUME_FUZZ").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0);
    // PLUME_FUZZ_SEED=18863 : à partir de cette graine
    let first = std::env::var("PLUME_FUZZ_SEED").ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(1) - 1;
    let (start, mut n) = (Instant::now(), first);
    while start.elapsed().as_secs_f32() < seconds {
        let one = Instant::now();
        f(&mut Rng::new(n as u64 + 1));
        assert!(one.elapsed() < Duration::from_secs(5), "seed {} took {:?}", n + 1, one.elapsed());
        n += 1;
    }
    n - first
}
