//! What is kept of the accounts, in accounts.json beside the library: the sign-ins (sealed by Windows for this user,
//! DPAPI), what each account already gave (so that a refresh only adds what is new, and never brings back what the
//! person removed here), the saved albums and followed artists, and the songs still to be found.

use super::{Job, Plan, Saved, listenbrainz::Listen};
use crate::{library, link::store as seal};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

/// A playlist of a service that was brought.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KeptList {
    /// The playlist here.
    pub id: String,
    /// The version last read (the service's own mark).
    pub stamp: String,
    /// Its songs already brought (`take::ident`).
    pub seen: HashSet<u64>,
    /// It was here before (imported by its link, the person's): never removed with the account.
    pub was: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Counts {
    pub songs: usize,
    pub lists: usize,
    pub albums: usize,
    pub artists: usize,
}

/// One connected account.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    /// The last refresh that went to its end, and the last one tried (seconds since 1970).
    pub last: u64,
    pub tried: u64,
    /// Not before this moment (the service asked to wait).
    pub not_before: u64,
    /// Once a day, when Plume Music starts.
    pub daily: bool,
    /// The sign-in ended: the person connects again.
    pub again: bool,
    pub counts: Counts,
    /// Every liked song was read once.
    pub whole: bool,
    /// Liked songs already brought.
    pub seen: HashSet<u64>,
    /// The songs this account liked here (those the person had liked already are not in it).
    pub liked: HashSet<String>,
    pub lists: HashMap<String, KeptList>,
    /// A refresh cut before its end.
    pub job: Option<Job>,
    /// The person stopped it: it goes on when they say so.
    pub stopped: bool,
}

impl Account {
    pub fn plan(&self) -> Plan {
        Plan {
            from: self.job.clone().unwrap_or_default(),
            whole: self.whole,
            seen: self.seen.clone(),
            stamps: self.lists.iter().map(|(k, l)| (k.clone(), l.stamp.clone())).collect(),
        }
    }
}

/// A song not found yet on YouTube Music.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Want {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub isrc: String,
    /// How many times it was looked for, and when last.
    pub tries: u32,
    pub last: u64,
}

impl Want {
    /// Time to look for it (again): at once, then after a day, three days, a week, two weeks, each month.
    pub fn due(&self, now: u64) -> bool {
        const DAYS: [u64; 6] = [0, 1, 3, 7, 14, 30];
        now >= self.last.saturating_add(DAYS[(self.tries as usize).min(5)] * 86_400)
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Disk {
    pub spotify: Account,
    /// The id of the person's own app at Spotify (not a secret).
    pub spotify_id: String,
    /// Sealed.
    spotify_token: String,
    pub brainz: Account,
    pub brainz_name: String,
    /// Sealed.
    brainz_token: String,
    /// Send what is played to ListenBrainz (off until the person says so).
    pub send: bool,
    /// Played while the network was away.
    pub to_send: Vec<Listen>,
    /// Playlists brought from files: "service\u{1}name" to the playlist here.
    pub files: HashMap<String, String>,
    pub albums: Vec<Saved>,
    pub artists: Vec<Saved>,
    pub wants: HashMap<String, Want>,
    /// The person paused the search of the songs.
    pub paused: bool,
}

/// The most songs kept to be sent later.
const TO_SEND: usize = 1000;

pub struct Store {
    pub d: Disk,
    pub dirty: bool,
    path: PathBuf,
    frozen: bool,
}

impl Store {
    pub fn load() -> Store {
        Self::load_from(&library::data_dir().join("accounts.json"))
    }

    pub fn load_from(path: &Path) -> Store {
        // (the house way: a damaged file is set aside, one held by another program is never written over)
        let (d, may_write) = library::read_state::<Disk>(path);
        let mut d = d.unwrap_or_default();
        // sign-ins sealed on another PC, or for another Windows account ("Move to another PC" brings this file): they open
        // there only, so the page asks to connect again instead of offering a refresh that cannot work
        if !d.spotify_token.is_empty() && Self::unseal(&d.spotify_token).is_none() {
            d.spotify.again = true;
        }
        if !d.brainz_token.is_empty() && Self::unseal(&d.brainz_token).is_none() {
            (d.brainz_token, d.send) = (String::new(), false);
        }
        Store { d, dirty: false, path: path.into(), frozen: !may_write }
    }

    pub fn save(&mut self) {
        if self.frozen || !self.dirty {
            return;
        }
        if let Some(p) = self.path.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        if let Ok(b) = serde_json::to_vec(&self.d)
            && library::write_atomic(&self.path, &b).is_ok()
        {
            self.dirty = false;
        }
    }

    fn unseal(s: &str) -> Option<String> {
        if s.is_empty() { None } else { seal::open(s).and_then(|b| String::from_utf8(b).ok()) }
    }

    pub fn spotify_token(&self) -> Option<String> {
        Self::unseal(&self.d.spotify_token)
    }

    /// Kept at once: the one before may not work any more.
    pub fn set_spotify_token(&mut self, t: &str) {
        self.d.spotify_token = if t.is_empty() { String::new() } else { seal::seal(t.as_bytes()) };
        self.dirty = true;
        self.save();
    }

    /// Connected once and not disconnected since (the sign-in may have ended: `again`).
    pub fn spotify_on(&self) -> bool {
        !self.d.spotify_token.is_empty() || self.d.spotify.again
    }

    pub fn brainz_token(&self) -> String {
        Self::unseal(&self.d.brainz_token).unwrap_or_default()
    }

    pub fn has_brainz_token(&self) -> bool {
        !self.d.brainz_token.is_empty()
    }

    pub fn set_brainz_token(&mut self, t: &str) {
        self.d.brainz_token = if t.is_empty() { String::new() } else { seal::seal(t.as_bytes()) };
        self.dirty = true;
        self.save();
    }

    /// A song to be sent when it can be.
    pub fn queue(&mut self, l: Listen) {
        self.d.to_send.push(l);
        let old = self.d.to_send.len().saturating_sub(TO_SEND);
        self.d.to_send.drain(..old);
        self.dirty = true;
    }

    /// Songs have another key.
    pub fn moved(&mut self, moved: &[(String, String)]) {
        for (a, b) in moved {
            self.d.wants.remove(a);
            for acc in [&mut self.d.spotify, &mut self.d.brainz] {
                if acc.liked.remove(a) {
                    acc.liked.insert(b.clone());
                }
            }
            self.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_ins_are_sealed_and_come_back() {
        let dir = super::super::files::tests::dir("store");
        let p = dir.join("accounts.json");
        let mut s = Store::load_from(&p);
        assert!(!s.spotify_on() && s.spotify_token().is_none());
        s.set_spotify_token("the-secret-sign-in");
        s.set_brainz_token("another-secret");
        s.d.spotify.seen.insert(u64::MAX);
        s.dirty = true;
        s.save();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(!text.contains("the-secret-sign-in") && !text.contains("another-secret"));
        let mut s = Store::load_from(&p);
        assert_eq!((s.spotify_token().as_deref(), s.brainz_token().as_str(), s.spotify_on()), (Some("the-secret-sign-in"), "another-secret", true));
        assert!(s.d.spotify.seen.contains(&u64::MAX));
        s.set_spotify_token("");
        assert!(!s.spotify_on() && !std::fs::read_to_string(&p).unwrap().contains(&seal::seal(b"x")[..20]) || s.has_brainz_token());
        // sealed on another PC: Spotify asks to connect again, ListenBrainz goes on by its public name
        s.set_spotify_token("the-secret-sign-in");
        s.d.send = true;
        s.dirty = true;
        s.save();
        let mut d: Disk = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        assert!(!d.spotify.again && d.send);
        (d.spotify_token, d.brainz_token) = ("AAAA".into(), "AAAA".into());
        std::fs::write(&p, serde_json::to_vec(&d).unwrap()).unwrap();
        let s = Store::load_from(&p);
        assert!(s.spotify_on() && s.d.spotify.again && s.spotify_token().is_none());
        assert!(!s.has_brainz_token() && !s.d.send);
        // a damaged file is set aside, not lost
        std::fs::write(&p, b"{").unwrap();
        assert!(Store::load_from(&p).d.wants.is_empty());
        assert!(std::fs::read_dir(&dir).unwrap().flatten().any(|f| f.file_name().to_string_lossy().starts_with("accounts.broken-")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn looked_for_again_less_and_less() {
        let w = |tries, last| Want { tries, last, ..Default::default() };
        assert!(w(0, 0).due(10));
        assert!(!w(1, 1000).due(1000 + 86_000) && w(1, 1000).due(1000 + 86_400));
        assert!(!w(50, 1000).due(1000 + 29 * 86_400) && w(50, 1000).due(1000 + 30 * 86_400));
    }
}
