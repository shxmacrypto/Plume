//! The Jam: friends hear the same songs at the same moment, each from their own Plume Music. No sound travels between
//! people; a small server (apps/music/jam-server, protocol in its README) keeps the queue and the position.
//!
//! - `sync`: what the player must do, from what the server says and what the player reports. No network, no player,
//!   no clock of its own: every call is given the time.
//! - `bridge`: the songs of a Jam and the songs of this library.
//! - `link`: the WebSocket to the server (reconnects by itself), and `session`, which joins the two for the window.
//! - `discord`: "Listening to…" with a button to join, when the person wants it.

pub mod bridge;
pub mod clock;
pub mod discord;
pub mod link;
pub mod proto;
pub mod session;
pub mod sync;

use std::time::Instant;
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};

/// Where Jams live. Another one can be given when building.
pub const SERVER: &str = match option_env!("PLUME_MUSIC_JAM_SERVER") {
    Some(s) => s,
    None => "https://plume-music-jam.sxhmacrypto.workers.dev",
};

/// The address used: in a test build, a server on this PC can take its place.
pub fn server() -> String {
    #[cfg(feature = "test-hook")]
    if let Ok(s) = std::env::var("PLUME_MUSIC_JAM_SERVER") {
        return s;
    }
    SERVER.into()
}

/// Milliseconds since a fixed moment: never jumps when Windows' clock is set.
#[derive(Clone, Copy, Debug)]
pub struct Epoch(Instant);

impl Epoch {
    pub fn start() -> Epoch {
        Epoch(Instant::now())
    }
    /// (For the tests: a PC whose clock started earlier.)
    #[allow(dead_code)]
    pub fn at(i: Instant) -> Epoch {
        Epoch(i)
    }
    pub fn now(&self) -> f64 {
        self.0.elapsed().as_secs_f64() * 1000.0
    }
    /// The time of a moment.
    pub fn ms(&self, i: Instant) -> f64 {
        i.saturating_duration_since(self.0).as_secs_f64() * 1000.0
    }
    /// The moment of a time given by `now`.
    pub fn instant(&self, ms: f64) -> Instant {
        self.0 + std::time::Duration::from_secs_f64(ms.max(0.0) / 1000.0)
    }
}

/// The secret of a Jam: whoever has it can come in. Never written in a log (`{:?}` hides it).
#[derive(Clone, PartialEq, Eq)]
pub struct Code(String);

impl std::fmt::Debug for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Code(…)")
    }
}

impl Code {
    /// 12 letters and digits that cannot be confused (no 0/o, 1/i/l).
    pub fn new(s: &str) -> Option<Code> {
        let good = |c: char| matches!(c, '2'..='9' | 'a'..='h' | 'j' | 'k' | 'm' | 'n' | 'p'..='z');
        (s.len() == 12 && s.chars().all(good)).then(|| Code(s.into()))
    }
    pub fn text(&self) -> &str {
        &self.0
    }
    /// The link to give to friends.
    pub fn link(&self, server: &str) -> String {
        format!("{}/j/{}", server.trim_end_matches('/'), self.0)
    }
}

/// `plume-music://jam/<code>`, or the https link of our server. Anything else, however close, is refused: what comes
/// after the scheme is given by a web page or another program.
pub fn parse_link(s: &str) -> Option<Code> {
    parse_link_of(s, &server())
}

fn parse_link_of(s: &str, server: &str) -> Option<Code> {
    let s = s.trim_matches([' ', '\t', '\r', '\n']);
    if let Some(c) = s.strip_prefix("plume-music://jam/") {
        return Code::new(c);
    }
    Code::new(s.strip_prefix(server.trim_end_matches('/'))?.strip_prefix("/j/")?)
}

/// A random name for this PC in one Jam (never the same in another one).
pub fn random_hex() -> String {
    let mut b = [0u8; 16];
    if unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_err() {
        // Windows always has random numbers; if it ever fails, two PCs still differ
        b = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(1).to_le_bytes();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "https://plume-music-jam.sxhmacrypto.workers.dev";

    #[test]
    fn links() {
        let ok = Code::new("abcdefgh2345");
        assert!(ok.is_some());
        for good in ["plume-music://jam/abcdefgh2345", " plume-music://jam/abcdefgh2345\r\n", "https://plume-music-jam.sxhmacrypto.workers.dev/j/abcdefgh2345"]
        {
            assert_eq!(parse_link_of(good, S), ok, "{good}");
        }
        for bad in [
            "",
            "abcdefgh2345",
            "plume-music://jam/",
            "plume-music://jam/abcdefgh234",
            "plume-music://jam/abcdefgh23456",
            "plume-music://jam/abcdefgh2345/",
            "plume-music://jam/abcdefgh2345?x=1",
            "plume-music://jam/abcdefgh2345#x",
            "plume-music://jam/abcdefgh2345\" --x",
            "plume-music://jam/ABCDEFGH2345",
            "plume-music://jam/abcdefgh234o",
            "plume-music://jam/abcdefgh234\u{0435}",
            "plume-music://jam/../../etc/pa",
            "plume-music://jam//abcdefgh234",
            "PLUME-MUSIC://jam/abcdefgh2345",
            "plume-music:jam/abcdefgh2345",
            "plume-music://other/abcdefgh2345",
            "xplume-music://jam/abcdefgh2345",
            "http://plume-music-jam.sxhmacrypto.workers.dev/j/abcdefgh2345",
            "https://plume-music-jam.sxhmacrypto.workers.dev.evil.com/j/abcdefgh2345",
            "https://plume-music-jam.sxhmacrypto.workers.dev@evil.com/j/abcdefgh2345",
            "https://plume-music-jam.sxhmacrypto.workers.dev:8443/j/abcdefgh2345",
            "https://user@plume-music-jam.sxhmacrypto.workers.dev/j/abcdefgh2345",
            "https://plume-music-jam.sxhmacrypto.workers.dev/j/abcdefgh2345/x",
            "https://plume-music-jam.sxhmacrypto.workers.dev/j/abcdefgh2345?u=1",
            "https://plume-music-jam.sxhmacrypto.workers.dev/x/j/abcdefgh2345",
            "https://evil.com/j/abcdefgh2345",
            "javascript:plume-music://jam/abcdefgh2345",
        ] {
            assert_eq!(parse_link_of(bad, S), None, "{bad}");
        }
    }

    #[test]
    fn code_is_hidden_and_round_trips() {
        let c = Code::new("abcdefgh2345").unwrap();
        assert_eq!(format!("{c:?}"), "Code(…)");
        assert_eq!(parse_link_of(&c.link(S), S), Some(c.clone()));
        assert!(!format!("{:?}", Some(c)).contains("abcdef"));
    }

    #[test]
    fn random_names_differ() {
        let (a, b) = (random_hex(), random_hex());
        assert!(a.len() == 32 && a != b && a.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    }
}
