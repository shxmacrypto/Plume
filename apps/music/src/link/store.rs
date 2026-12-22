//! What the PC keeps of the phone link, in %LOCALAPPDATA%\Plume\Music\link.json (PLUME_MUSIC_DIR in tests): the
//! switch, its home room and the token that holds it at the relay, and each linked phone with its key. Every secret
//! is protected by Windows for this user (DPAPI, as Plume Viewer keeps its password key): another account, or a
//! copy of the file on another PC, cannot use it. A secret that cannot be read back is dropped, never guessed.

use super::proof::{b64, hex, random, unb64};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Phone {
    /// 16 random bytes in hex: the phone says it, the relay sees it.
    pub id: String,
    pub name: String,
    /// 32 random bytes, made by the PC at pairing; sent once, inside the encrypted channel.
    pub key: Vec<u8>,
    /// Seconds since 1970.
    pub added: u64,
    pub last: u64,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Disk {
    on: bool,
    /// Keep serving the phone when the window is closed (a tray icon): off by default.
    keep: bool,
    home: String,
    /// DPAPI-protected, base64url.
    token: String,
    salt: String,
    phones: Vec<DiskPhone>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct DiskPhone {
    id: String,
    name: String,
    key: String,
    added: u64,
    last: u64,
}

pub struct Store {
    pub on: bool,
    pub keep: bool,
    /// The home room (32 hex digits).
    pub home: String,
    /// Holds the home room at the relay (64 hex digits).
    pub token: String,
    /// Turns library keys (which can hold a path) into ids the phone sees.
    pub salt: Vec<u8>,
    pub phones: Vec<Phone>,
    path: PathBuf,
    frozen: bool,
}

fn protect(data: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::*,
    };
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(&input, windows::core::w!("Plume Music phone link"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
        Some(v)
    }
}

fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::*,
    };
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
        Some(v)
    }
}

/// Protected by Windows for this user (DPAPI), as base64url ("" when Windows refused).
pub(crate) fn seal(b: &[u8]) -> String {
    protect(b).map(|p| b64(&p)).unwrap_or_default()
}

/// What `seal` protected (None: not protected here, by this user).
pub(crate) fn open(s: &str) -> Option<Vec<u8>> {
    unprotect(&unb64(s)?)
}

pub fn now() -> u64 {
    crate::library::now()
}

impl Store {
    pub fn file() -> PathBuf {
        crate::library::data_dir().join("link.json")
    }

    pub fn load() -> Store {
        Self::load_from(&Self::file())
    }

    pub fn load_from(path: &Path) -> Store {
        // (the house way: a damaged file is set aside, one held by another program is never written over)
        let (disk, may_write) = crate::library::read_state::<Disk>(path);
        let disk = disk.unwrap_or_default();
        let token = open(&disk.token).filter(|t| t.len() == 32);
        let salt = open(&disk.salt).filter(|t| t.len() == 32);
        let home_ok = super::proof::is_hex_id(&disk.home, 16);
        let mut s = Store {
            on: disk.on,
            keep: disk.keep,
            home: disk.home.clone(),
            token: token.as_deref().map(hex).unwrap_or_default(),
            salt: salt.unwrap_or_default(),
            phones: disk
                .phones
                .iter()
                .filter(|p| super::proof::is_hex_id(&p.id, 16))
                .filter_map(|p| {
                    let key = open(&p.key).filter(|k| k.len() == 32)?;
                    Some(Phone { id: p.id.clone(), name: p.name.chars().take(40).collect(), key, added: p.added, last: p.last })
                })
                .collect(),
            path: path.to_path_buf(),
            frozen: !may_write,
        };
        // a new home (first time, or its token could not be read here): the relay will see a new room
        let mut changed = false;
        if (!home_ok || s.token.is_empty())
            && let (Some(h), Some(t)) = (random(16), random(32))
        {
            s.home = hex(&h);
            s.token = hex(&t);
            changed = true;
        }
        if s.salt.is_empty()
            && let Some(x) = random(32)
        {
            s.salt = x;
            changed = true;
        }
        if changed || s.phones.len() != disk.phones.len() {
            s.save();
        }
        s
    }

    /// Writes the store. The two switches (`on`, `keep`) belong to the window (`save_switches`): the file's values
    /// stay, whatever this copy of the store remembers of them (the link's own copy was read when it started).
    pub fn save(&self) {
        let disk: Option<Disk> = std::fs::read(&self.path).ok().and_then(|b| serde_json::from_slice(&b).ok());
        let (on, keep) = disk.map_or((self.on, self.keep), |d| (d.on, d.keep));
        self.write(on, keep);
    }

    /// Writes the store with the switches as they are here (the window changed one of them).
    pub fn save_switches(&self) {
        self.write(self.on, self.keep);
    }

    fn write(&self, on: bool, keep: bool) {
        if self.frozen {
            return;
        }
        let token = super::proof::unhex(&self.token).unwrap_or_default();
        let disk = Disk {
            on,
            keep,
            home: self.home.clone(),
            token: seal(&token),
            salt: seal(&self.salt),
            phones: self.phones.iter().map(|p| DiskPhone { id: p.id.clone(), name: p.name.clone(), key: seal(&p.key), added: p.added, last: p.last }).collect(),
        };
        if let Some(d) = self.path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let tmp = self.path.with_extension("tmp");
        if let Ok(b) = serde_json::to_vec_pretty(&disk)
            && std::fs::write(&tmp, b).is_ok()
        {
            let _ = std::fs::rename(&tmp, &self.path);
        }
    }

    pub fn key_of(&self, id: &str) -> Option<Vec<u8>> {
        self.phones.iter().find(|p| p.id == id).map(|p| p.key.clone())
    }

    /// A new phone: its id and key (None: no randomness, nothing is linked).
    pub fn add(&mut self, name: &str) -> Option<Phone> {
        let p = Phone { id: hex(&random(16)?), name: name.to_string(), key: random(32)?, added: now(), last: now() };
        self.phones.push(p.clone());
        self.save();
        Some(p)
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let n = self.phones.len();
        self.phones.retain(|p| p.id != id);
        let gone = self.phones.len() != n;
        if gone {
            self.save();
        }
        gone
    }

    pub fn seen(&mut self, id: &str) {
        if let Some(p) = self.phones.iter_mut().find(|p| p.id == id) {
            p.last = now();
            self.save();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-link-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.join("link.json")
    }

    #[test]
    fn keys_survive_a_restart_and_never_lie_in_clear() {
        let f = tmp("a");
        let mut s = Store::load_from(&f);
        assert!(!s.on, "off by default");
        assert!(super::super::proof::is_hex_id(&s.home, 16) && s.token.len() == 64 && s.salt.len() == 32);
        let p = s.add("Pixel 8").unwrap();
        assert_eq!(p.key.len(), 32);
        s.on = true;
        s.save_switches();
        let text = std::fs::read_to_string(&f).unwrap();
        for secret in [hex(&p.key), b64(&p.key), s.token.clone(), b64(&super::super::proof::unhex(&s.token).unwrap()), hex(&s.salt)] {
            assert!(!text.contains(&secret), "a secret in clear in link.json");
        }
        let again = Store::load_from(&f);
        assert!(again.on);
        assert_eq!((again.home.clone(), again.token.clone(), again.salt.clone()), (s.home.clone(), s.token.clone(), s.salt.clone()));
        assert_eq!(again.phones, s.phones);
        assert_eq!(again.key_of(&p.id), Some(p.key.clone()));
    }

    #[test]
    fn a_removed_phone_has_no_key_any_more() {
        let f = tmp("b");
        let mut s = Store::load_from(&f);
        let a = s.add("A").unwrap();
        let b = s.add("B").unwrap();
        assert!(s.remove(&a.id));
        assert!(!s.remove(&a.id));
        let again = Store::load_from(&f);
        assert_eq!(again.key_of(&a.id), None);
        assert_eq!(again.key_of(&b.id), Some(b.key));
    }

    #[test]
    fn secrets_that_cannot_be_read_back_are_dropped() {
        let f = tmp("c");
        let id = "ab".repeat(16);
        // a key protected elsewhere (here: not protected at all), a bad id, a damaged token
        let disk = format!(
            r#"{{"on":true,"home":"{}","token":"AAAA","salt":"","phones":[{{"id":"{id}","name":"X","key":"{}","added":1,"last":1}},{{"id":"..\\x","name":"Y","key":"","added":1,"last":1}}]}}"#,
            "cd".repeat(16),
            b64(&[1u8; 32])
        );
        std::fs::write(&f, disk).unwrap();
        let s = Store::load_from(&f);
        assert!(s.phones.is_empty());
        assert_ne!(s.home, "cd".repeat(16), "the token could not be read: a new home");
        assert_eq!(s.token.len(), 64);
        // damaged file: a fresh store, off
        std::fs::write(&f, b"{not json").unwrap();
        assert!(!Store::load_from(&f).on);
    }

    /// The switches written by the window stay when the link's own copy of the store saves (a phone seen, linked,
    /// removed): that copy was read when the link started.
    #[test]
    fn the_windows_switches_are_not_undone_by_the_link() {
        let f = tmp("d");
        let mut service = Store::load_from(&f);
        service.on = true;
        service.save_switches();
        let p = service.add("Phone").unwrap();
        // the window: "Keep serving my phone" on
        let mut window = Store::load_from(&f);
        window.keep = true;
        window.save_switches();
        // the link, later, with its old copy (keep: false)
        service.seen(&p.id);
        service.remove(&p.id);
        let again = Store::load_from(&f);
        assert!(again.keep && again.on);
        // and the window can switch off
        let mut window = Store::load_from(&f);
        window.on = false;
        window.save_switches();
        service.add("Other");
        assert!(!Store::load_from(&f).on);
    }
}
