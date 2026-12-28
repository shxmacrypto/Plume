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

use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::{
    path::Path,
    sync::{Mutex, OnceLock},
    time::Instant,
};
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

/// jam.json: what this PC makes its names from.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Disk {
    /// 32 random bytes, protected by Windows for this user.
    key: String,
}

/// The secret kept in `dir`, made the first time. When it cannot be kept there, another one each time.
fn secret_in(dir: &Path) -> Vec<u8> {
    use crate::link::store::{open, seal};
    let path = dir.join("jam.json");
    let (disk, may_write) = crate::library::read_state::<Disk>(&path);
    if let Some(k) = disk.and_then(|d| open(&d.key)).filter(|k| k.len() == 32) {
        return k;
    }
    let new = crate::link::proof::random(32).unwrap_or_else(|| random_hex().into_bytes());
    let key = seal(&new);
    if may_write
        && !key.is_empty()
        && let Ok(b) = serde_json::to_vec(&Disk { key })
    {
        let _ = std::fs::create_dir_all(dir);
        let _ = crate::library::write_atomic(&path, &b);
    }
    new
}

/// The name made from this secret for the Jam of this code: the same each time, and nothing in common with the name in
/// another Jam.
fn name_in(secret: &[u8], code: &Code) -> String {
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(secret).expect("hmac takes any key length");
    m.update(code.0.as_bytes());
    m.finalize().into_bytes().iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// The Jams started here since the app was opened, and the name this PC has in each.
static STARTED: Mutex<Vec<(Code, String)>> = Mutex::new(Vec::new());

/// The name of this PC in this Jam. The same each time it comes in, so that someone removed stays out. A Jam that is
/// only starting has no code yet: a random name, kept with `started` once the code is known.
pub fn name_here(code: Option<&Code>) -> String {
    let Some(code) = code else { return random_hex() };
    if let Some((_, n)) = STARTED.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(c, _)| c == code) {
        return n.clone();
    }
    static SECRET: OnceLock<Vec<u8>> = OnceLock::new();
    name_in(SECRET.get_or_init(|| secret_in(&crate::library::data_dir())), code)
}

pub fn started(code: &Code, name: &str) {
    STARTED.lock().unwrap_or_else(|e| e.into_inner()).push((code.clone(), name.into()));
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
    fn one_name_in_one_jam() {
        let (a, b) = (Code::new("abcdefgh2345").unwrap(), Code::new("abcdefgh2346").unwrap());
        let dir = std::env::temp_dir().join(format!("plume-music-test-jam-name-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mine = secret_in(&dir);
        // (the same after a restart, another for another person, none of it in clear in the file)
        assert_eq!(mine, secret_in(&dir));
        assert!(mine.len() == 32 && mine != secret_in(&dir.join("other")));
        let file = std::fs::read(dir.join("jam.json")).unwrap();
        assert!(!file.windows(32).any(|w| w == mine));
        let n = name_in(&mine, &a);
        assert!(n.len() == 32 && n.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()), "{n}");
        assert_eq!(n, name_in(&mine, &a));
        assert_ne!(n, name_in(&mine, &b));
        assert_ne!(n, name_in(&secret_in(&dir.join("other")), &a));
        // a file that is not ours is replaced, one that cannot be written stops nothing
        std::fs::write(dir.join("jam.json"), r#"{"key":"AAAA"}"#).unwrap();
        let again = secret_in(&dir);
        assert!(again.len() == 32 && again == secret_in(&dir));
        std::fs::write(dir.join("file"), "x").unwrap();
        assert_eq!(secret_in(&dir.join("file")).len(), 32);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The one who started a Jam comes back to it with the name it was started with.
    #[test]
    fn a_jam_started_here_keeps_its_name() {
        let c = Code::new("startedhere2").unwrap();
        let n = name_here(None);
        started(&c, &n);
        assert_eq!(name_here(Some(&c)), n);
        assert_ne!(name_here(None), n);
    }

    #[test]
    fn random_names_differ() {
        let (a, b) = (random_hex(), random_hex());
        assert!(a.len() == 32 && a != b && a.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    }
}
