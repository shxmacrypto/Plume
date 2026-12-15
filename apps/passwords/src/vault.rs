//! The vault: one encrypted file, nothing ever written in clear.
//!
//! A random 256-bit data key seals the entries (AES-256-GCM). The master password, stretched with Argon2id, seals
//! the data key. Changing the master password makes a new data key. File layout (little endian):
//!
//!   "PPW1" | memory KiB u32 | passes u32 | lanes u32 | salt 16 | key nonce 12 | sealed data key 48 | data nonce 12 | sealed JSON
//!
//! The first 92 bytes (everything before the data nonce) are bound to both seals as associated data: changing a
//! parameter or the salt makes the file unreadable rather than weaker.

use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, OsRng, Payload, rand_core::RngCore},
};
use argon2::{Algorithm, Argon2, Params, Version};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use zeroize::{Zeroize, Zeroizing};

const MAGIC: &[u8; 4] = b"PPW1";
const HEAD: usize = 4 + 12 + 16 + 12 + 48;

/// Argon2id: 64 MiB, 3 passes, 1 lane (about a third of a second on a usual PC). Tests use a light setting.
#[cfg(not(test))]
pub const KDF: (u32, u32, u32) = (64 * 1024, 3, 1);
#[cfg(test)]
pub const KDF: (u32, u32, u32) = (1024, 1, 1);

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The master password does not open this file.
    Wrong,
    /// Not a vault, or damaged.
    Corrupt,
    /// Written by a later version: it holds kinds of items this one does not know (saving would drop them).
    Newer,
    Io(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Wrong => write!(f, "wrong password"),
            Error::Corrupt => write!(f, "not a vault, or damaged"),
            Error::Newer => write!(f, "made by a newer version"),
            Error::Io(e) => write!(f, "{e}"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Login,
    Totp,
    Note,
    Card,
}

/// One item of the vault. One flat shape for every kind: the fields a kind does not use stay empty.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub folder: String,
    pub tags: Vec<String>,
    pub favorite: bool,
    pub username: String,
    pub password: String,
    pub url: String,
    pub notes: String,
    /// 2FA: a base32 secret or an otpauth:// address.
    pub totp: String,
    pub card_holder: String,
    pub card_number: String,
    pub card_expiry: String,
    pub card_cvv: String,
    /// Unix seconds.
    pub created: u64,
    pub modified: u64,
}

impl Entry {
    pub fn new(kind: Kind) -> Entry {
        let now = now();
        Entry { id: new_id(), kind, created: now, modified: now, ..Default::default() }
    }

    /// Everything a search can match (never the secrets).
    pub fn haystack(&self) -> String {
        format!("{} {} {} {} {} {}", self.title, self.username, self.url, self.folder, self.tags.join(" "), self.card_holder).to_lowercase()
    }

    pub fn wipe(&mut self) {
        for s in [
            &mut self.title,
            &mut self.folder,
            &mut self.username,
            &mut self.password,
            &mut self.url,
            &mut self.notes,
            &mut self.totp,
            &mut self.card_holder,
            &mut self.card_number,
            &mut self.card_expiry,
            &mut self.card_cvv,
        ] {
            s.zeroize();
        }
        for t in &mut self.tags {
            t.zeroize();
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Data {
    pub entries: Vec<Entry>,
    /// Folders, also the empty ones.
    pub folders: Vec<String>,
}

impl Data {
    pub fn wipe(&mut self) {
        for e in &mut self.entries {
            e.wipe();
        }
        self.entries.clear();
        self.folders.clear();
    }

    /// Adds the entries of `other` this vault does not have; for the same item, the newer one wins.
    /// Returns how many were added or updated.
    pub fn merge(&mut self, other: Data) -> usize {
        let mut n = 0;
        for e in other.entries {
            match self.entries.iter_mut().find(|x| x.id == e.id) {
                Some(x) if e.modified > x.modified => {
                    *x = e;
                    n += 1;
                }
                Some(_) => {}
                None => {
                    self.entries.push(e);
                    n += 1;
                }
            }
        }
        for f in other.folders {
            if !self.folders.contains(&f) {
                self.folders.push(f);
            }
        }
        n
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn random(n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    OsRng.fill_bytes(&mut b);
    b
}

/// A uniform random number below `n` (no modulo bias).
pub fn random_below(n: u32) -> u32 {
    assert!(n > 0);
    let zone = u32::MAX - (u32::MAX % n);
    loop {
        let v = OsRng.next_u32();
        if v < zone {
            return v % n;
        }
    }
}

fn new_id() -> String {
    random(8).iter().map(|b| format!("{b:02x}")).collect()
}

fn derive(pw: &str, salt: &[u8], kdf: (u32, u32, u32)) -> Result<Zeroizing<[u8; 32]>, Error> {
    let params = Params::new(kdf.0, kdf.1, kdf.2, Some(32)).map_err(|_| Error::Corrupt)?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params).hash_password_into(pw.as_bytes(), salt, key.as_mut()).map_err(|_| Error::Corrupt)?;
    Ok(key)
}

fn seal(key: &[u8; 32], nonce: &[u8], aad: &[u8], plain: &[u8]) -> Vec<u8> {
    Aes256Gcm::new(key.into()).encrypt(nonce.into(), Payload { msg: plain, aad }).expect("AES-GCM")
}

fn open(key: &[u8; 32], nonce: &[u8], aad: &[u8], sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    Aes256Gcm::new(key.into()).decrypt(nonce.into(), Payload { msg: sealed, aad }).ok().map(Zeroizing::new)
}

/// What the file says before the sealed data.
struct Header {
    bytes: [u8; HEAD],
}

impl Header {
    fn new(pw: &str, data_key: &[u8; 32]) -> Result<Header, Error> {
        let mut bytes = [0u8; HEAD];
        bytes[..4].copy_from_slice(MAGIC);
        bytes[4..8].copy_from_slice(&KDF.0.to_le_bytes());
        bytes[8..12].copy_from_slice(&KDF.1.to_le_bytes());
        bytes[12..16].copy_from_slice(&KDF.2.to_le_bytes());
        bytes[16..32].copy_from_slice(&random(16));
        bytes[32..44].copy_from_slice(&random(12));
        let kek = derive(pw, &bytes[16..32], KDF)?;
        let wrapped = seal(&kek, &bytes[32..44], &bytes[..32], data_key);
        bytes[44..92].copy_from_slice(&wrapped);
        Ok(Header { bytes })
    }

    fn parse(file: &[u8]) -> Result<Header, Error> {
        if file.len() < HEAD + 12 + 16 || &file[..4] != MAGIC {
            return Err(Error::Corrupt);
        }
        let mut bytes = [0u8; HEAD];
        bytes.copy_from_slice(&file[..HEAD]);
        Ok(Header { bytes })
    }

    fn kdf(&self) -> (u32, u32, u32) {
        let u = |i: usize| u32::from_le_bytes(self.bytes[i..i + 4].try_into().unwrap());
        (u(4), u(8), u(12))
    }

    fn data_key(&self, pw: &str) -> Result<Zeroizing<[u8; 32]>, Error> {
        let kdf = self.kdf();
        if !kdf_allowed(kdf) {
            return Err(Error::Corrupt);
        }
        let kek = derive(pw, &self.bytes[16..32], kdf)?;
        let dk = open(&kek, &self.bytes[32..44], &self.bytes[..32], &self.bytes[44..92]).ok_or(Error::Wrong)?;
        let mut key = Zeroizing::new([0u8; 32]);
        key.copy_from_slice(&dk);
        Ok(key)
    }
}

/// Whether the Argon2 settings a file asks for (memory KiB, passes, lanes) may be run: a damaged or hostile file
/// must not make us allocate gigabytes or work for a minute. Every file Plume ever wrote asks 64 MiB, 3 passes,
/// 1 lane; this allows up to 256 MiB, 10 passes and four times that work in all (about a second and a half).
fn kdf_allowed(kdf: (u32, u32, u32)) -> bool {
    let (mem, passes, lanes) = kdf;
    (8..=256 * 1024).contains(&mem) && (1..=10).contains(&passes) && (1..=16).contains(&lanes) && mem as u64 * passes as u64 <= 4 * 64 * 1024 * 3
}

/// The vault file and, once unlocked, its key and its entries.
pub struct Vault {
    pub path: PathBuf,
    key: Option<Zeroizing<[u8; 32]>>,
    header: Option<Header>,
    pub data: Data,
}

impl Vault {
    pub fn new(path: PathBuf) -> Vault {
        Vault { path, key: None, header: None, data: Data::default() }
    }

    pub fn exists(&self) -> bool {
        self.path.is_file()
    }

    pub fn unlocked(&self) -> bool {
        self.key.is_some()
    }

    /// A new, empty vault sealed with this master password (replaces any file there).
    pub fn create(&mut self, pw: &str) -> Result<(), Error> {
        let key = Zeroizing::new(random(32).try_into().unwrap());
        self.header = Some(Header::new(pw, &key)?);
        self.key = Some(key);
        self.data = Data::default();
        self.save()
    }

    pub fn unlock(&mut self, pw: &str) -> Result<(), Error> {
        let file = std::fs::read(&self.path).map_err(|e| Error::Io(e.to_string()))?;
        let header = Header::parse(&file)?;
        let key = header.data_key(pw)?;
        self.data = decrypt_all(&file, &key)?;
        self.key = Some(key);
        self.header = Some(header);
        Ok(())
    }

    /// Unlock with the data key itself (Windows Hello keeps a copy of it).
    pub fn unlock_with_key(&mut self, key: &[u8; 32]) -> Result<(), Error> {
        let file = std::fs::read(&self.path).map_err(|e| Error::Io(e.to_string()))?;
        let header = Header::parse(&file)?;
        let key = Zeroizing::new(*key);
        self.data = decrypt_all(&file, &key)?;
        self.key = Some(key);
        self.header = Some(header);
        Ok(())
    }

    /// The data key, to hand to Windows Hello's copy.
    pub fn key(&self) -> Option<Zeroizing<[u8; 32]>> {
        self.key.clone()
    }

    /// Checks a password against the file, without unlocking anything.
    pub fn check(&self, pw: &str) -> bool {
        std::fs::read(&self.path).ok().and_then(|f| Header::parse(&f).ok()).is_some_and(|h| h.data_key(pw).is_ok())
    }

    pub fn lock(&mut self) {
        self.key = None;
        self.header = None;
        self.data.wipe();
    }

    /// The sealed file, as it would be written now.
    pub fn sealed(&self) -> Result<Vec<u8>, Error> {
        let (Some(key), Some(header)) = (&self.key, &self.header) else { return Err(Error::Wrong) };
        let plain = Zeroizing::new(serde_json::to_vec(&self.data).map_err(|e| Error::Io(e.to_string()))?);
        let nonce = random(12);
        let ct = seal(key, &nonce, &header.bytes, &plain);
        Ok([header.bytes.as_slice(), &nonce, &ct].concat())
    }

    /// Writes the vault: a temporary file first, then it replaces the old one in one step.
    pub fn save(&self) -> Result<(), Error> {
        let bytes = self.sealed()?;
        write_atomic(&self.path, &bytes)
    }

    /// A new master password: a new salt and a new data key (the old file cannot open the new one).
    pub fn change_password(&mut self, pw: &str) -> Result<(), Error> {
        if !self.unlocked() {
            return Err(Error::Wrong);
        }
        let key = Zeroizing::new(random(32).try_into().unwrap());
        self.header = Some(Header::new(pw, &key)?);
        self.key = Some(key);
        self.save()
    }

    /// Reads another vault file (a backup) with its password: its items, and how many were left out because a later
    /// version made them and this one does not know their kind.
    pub fn read_other(path: &Path, pw: &str) -> Result<(Data, usize), Error> {
        let file = std::fs::read(path).map_err(|e| Error::Io(e.to_string()))?;
        let key = Header::parse(&file)?.data_key(pw)?;
        decrypt(&file, &key)
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        self.data.wipe();
    }
}

/// The items of a file, and how many of them are of a kind this version does not know (left out: a later version
/// made them).
fn decrypt(file: &[u8], key: &[u8; 32]) -> Result<(Data, usize), Error> {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Raw {
        entries: Vec<serde_json::Value>,
        folders: Vec<String>,
    }
    let plain = open(key, &file[HEAD..HEAD + 12], &file[..HEAD], &file[HEAD + 12..]).ok_or(Error::Wrong)?;
    let raw: Raw = serde_json::from_slice(&plain).map_err(|_| Error::Corrupt)?;
    let mut data = Data { entries: Vec::with_capacity(raw.entries.len()), folders: raw.folders };
    let mut left_out = 0;
    for v in raw.entries {
        let unknown_kind = v.get("kind").and_then(|k| k.as_str()).is_some_and(|k| serde_json::from_value::<Kind>(k.into()).is_err());
        if unknown_kind {
            left_out += 1;
            continue;
        }
        match serde_json::from_value(v) {
            Ok(e) => data.entries.push(e),
            Err(_) => {
                data.wipe();
                return Err(Error::Corrupt);
            }
        }
    }
    Ok((data, left_out))
}

/// The items of the vault itself: all of them, or none (an item left out would be gone at the next save).
fn decrypt_all(file: &[u8], key: &[u8; 32]) -> Result<Data, Error> {
    match decrypt(file, key)? {
        (data, 0) => Ok(data),
        (mut data, _) => {
            data.wipe();
            Err(Error::Newer)
        }
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| Error::Io(e.to_string()))?;
    }
    // "backup.ppw.tmp", never "backup.tmp": that one may be a file of the person's, next to a backup they save
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let write = || -> std::io::Result<()> {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        // on the disk before it replaces the vault: a power cut right after must not leave an empty vault
        f.sync_all()
    };
    write().map_err(|e| Error::Io(e.to_string()))?;
    std::fs::rename(&tmp, path).map_err(|e| Error::Io(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-passwords-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.join("vault.ppw")
    }

    #[test]
    fn round_trip_and_wrong_password() {
        let path = temp("rt");
        let mut v = Vault::new(path.clone());
        v.create("test master one").unwrap();
        let mut e = Entry::new(Kind::Login);
        e.title = "Example".into();
        e.username = "tester".into();
        e.password = "test-secret-123".into();
        v.data.entries.push(e.clone());
        v.save().unwrap();
        // nothing readable on disk
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.windows(15).any(|w| w == b"test-secret-123"));
        assert!(!raw.windows(6).any(|w| w == b"tester"));
        v.lock();
        assert!(v.data.entries.is_empty());

        let mut w = Vault::new(path.clone());
        assert_eq!(w.unlock("not the password"), Err(Error::Wrong));
        assert!(!w.unlocked());
        assert!(w.check("test master one"));
        assert!(!w.check("test master two"));
        w.unlock("test master one").unwrap();
        assert_eq!(w.data.entries, vec![e.clone()]);

        // the data key alone opens it too (Windows Hello's way)
        let key = w.key().unwrap();
        let mut h = Vault::new(path.clone());
        h.unlock_with_key(&key).unwrap();
        assert_eq!(h.data.entries.len(), 1);

        // a new master password: the old one no longer works, nor the old data key
        w.change_password("test master two").unwrap();
        let mut x = Vault::new(path.clone());
        assert_eq!(x.unlock("test master one"), Err(Error::Wrong));
        assert_eq!(x.unlock_with_key(&key), Err(Error::Wrong));
        x.unlock("test master two").unwrap();
        assert_eq!(x.data.entries, vec![e]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn tampering_is_refused() {
        let path = temp("tamper");
        let mut v = Vault::new(path.clone());
        v.create("test master").unwrap();
        v.lock();
        let good = std::fs::read(&path).unwrap();
        // a weaker parameter in the header, a flipped byte of the data, a cut file
        for (i, cut) in [(8usize, false), (good.len() - 3, false), (0, true)] {
            let mut bad = good.clone();
            if cut {
                bad.truncate(50);
            } else {
                bad[i] ^= 1;
            }
            std::fs::write(&path, &bad).unwrap();
            assert!(Vault::new(path.clone()).unlock("test master").is_err());
        }
        std::fs::write(&path, b"hello").unwrap();
        assert_eq!(Vault::new(path.clone()).unlock("test master"), Err(Error::Corrupt));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// A backup's header says how hard Argon2 works. Every file Plume ever wrote asks 64 MiB, 3 passes, 1 lane; one
    /// asking 1 GiB and 64 passes froze the window for a minute (or ended the app when the memory was not there).
    #[test]
    fn hostile_kdf_settings_are_refused() {
        const MIB: u32 = 1024;
        for ok in [KDF, (64 * MIB, 3, 1), (1024, 1, 1), (256 * MIB, 3, 1), (128 * MIB, 6, 4)] {
            assert!(kdf_allowed(ok), "{ok:?} refused");
        }
        for bad in [
            (1024 * MIB, 64, 1),
            (1024 * MIB, 1, 1),
            (512 * MIB, 3, 1),
            (64 * MIB, 64, 1),
            (64 * MIB, 13, 1),
            (256 * MIB, 10, 1),
            (64 * MIB, 3, 17),
            (4, 1, 1),
            (64 * MIB, 0, 1),
        ] {
            assert!(!kdf_allowed(bad), "{bad:?} allowed");
        }
    }

    /// The same, the whole way: a file asking 1 GiB and 64 passes is refused at once, Argon2 never runs.
    #[test]
    fn hostile_backup_is_refused_at_once() {
        let path = temp("hostile");
        let mut v = Vault::new(path.clone());
        v.create("test master").unwrap();
        v.lock();
        let mut bad = std::fs::read(&path).unwrap();
        bad[4..8].copy_from_slice(&(1024u32 * 1024).to_le_bytes());
        bad[8..12].copy_from_slice(&64u32.to_le_bytes());
        std::fs::write(&path, &bad).unwrap();
        let t = std::time::Instant::now();
        let r = Vault::read_other(&path, "test master").map(|_| ());
        let took = t.elapsed();
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        assert_eq!(r, Err(Error::Corrupt));
        assert!(took < std::time::Duration::from_secs(1), "took {took:?}");
    }

    /// A file sealed like the vault but holding this JSON (what a later version may write).
    fn write_json(path: &Path, pw: &str, json: &str) {
        let mut v = Vault::new(path.to_path_buf());
        v.create(pw).unwrap();
        let (key, header) = (v.key.clone().unwrap(), v.header.as_ref().unwrap().bytes);
        let nonce = random(12);
        let ct = seal(&key, &nonce, &header, json.as_bytes());
        std::fs::write(path, [header.as_slice(), &nonce, &ct].concat()).unwrap();
    }

    /// A backup made by a later version, holding a kind of item this version does not know: the items it knows are
    /// restored and the others counted, instead of "not a Plume Passwords backup".
    #[test]
    fn backup_from_a_newer_version() {
        let path = temp("newer");
        let json = r#"{"entries":[{"id":"a1","kind":"login","title":"Mail","password":"pw-1","future_field":7},
            {"id":"b2","kind":"passkey","title":"Future thing","password":"pw-2"},
            {"id":"c3","kind":"note","title":"Wifi","notes":"on the router"}],"folders":["Work"]}"#;
        write_json(&path, "test master", json);
        let r = Vault::read_other(&path, "test master").map(|(d, left)| (d.entries.iter().map(|e| e.title.clone()).collect::<Vec<_>>(), d.folders, left));
        // as the vault itself, it is not opened: saving would drop the item this version does not know
        let mut v = Vault::new(path.clone());
        let unlocked = v.unlock("test master");
        let (still_wrong, damaged) = (Vault::read_other(&path, "not it").err(), {
            write_json(&path, "test master", r#"{"entries":[{"id":"x","kind":"login","title":7}]}"#);
            Vault::read_other(&path, "test master").err()
        });
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        assert_eq!(r, Ok((vec!["Mail".to_string(), "Wifi".to_string()], vec!["Work".to_string()], 1)));
        assert_eq!((unlocked, v.unlocked(), v.data.entries.len()), (Err(Error::Newer), false, 0));
        // a wrong password and a damaged item still say so
        assert_eq!((still_wrong, damaged), (Some(Error::Wrong), Some(Error::Corrupt)));
    }

    /// For the window's test script (`cargo test -- --ignored write_newer_backup`): writes to PLUME_PW_NEWER_OUT a
    /// backup made "by a later version" (master password "newer master 3333"): one login, one unknown item.
    #[test]
    #[ignore]
    fn write_newer_backup() {
        let path = PathBuf::from(std::env::var_os("PLUME_PW_NEWER_OUT").expect("PLUME_PW_NEWER_OUT"));
        let json = r#"{"entries":[{"id":"n1","kind":"login","title":"Forum","username":"me","password":"pw-n"},
            {"id":"n2","kind":"passkey","title":"Future thing"}],"folders":[]}"#;
        write_json(&path, "newer master 3333", json);
    }

    #[test]
    fn merge_keeps_newer() {
        let mut a = Data::default();
        let mut e = Entry::new(Kind::Note);
        e.title = "one".into();
        a.entries.push(e.clone());
        let mut b = Data::default();
        let mut e2 = e.clone();
        e2.title = "one, newer".into();
        e2.modified += 10;
        b.entries.push(e2);
        b.entries.push(Entry::new(Kind::Card));
        b.folders.push("Work".into());
        assert_eq!(a.merge(b), 2);
        assert_eq!(a.entries.len(), 2);
        assert_eq!(a.entries[0].title, "one, newer");
        assert_eq!(a.folders, vec!["Work".to_string()]);
    }

    /// A backup saved as "backup.ppw" must not take the place of the person's own "backup.tmp" next to it.
    #[test]
    fn writing_leaves_other_files_alone() {
        let path = temp("other");
        let dir = path.parent().unwrap().to_path_buf();
        let theirs = dir.join("backup.tmp");
        std::fs::write(&theirs, b"the person's own file").unwrap();
        write_atomic(&dir.join("backup.ppw"), b"sealed bytes").unwrap();
        let kept = std::fs::read(&theirs).ok();
        let written = std::fs::read(dir.join("backup.ppw")).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(written, b"sealed bytes");
        assert_eq!(kept.as_deref(), Some(&b"the person's own file"[..]), "backup.tmp is gone");
    }

    /// Saving and opening the vault must not leave a secret in memory given back to Windows (where another read of
    /// this process's memory, a crash dump or the page file would find it). The quote makes the JSON escape it.
    #[test]
    fn no_secret_left_in_freed_memory() {
        const MARK: &str = "Qx7-leak-marker-vault";
        let path = temp("leak");
        let mut v = Vault::new(path.clone());
        v.create("test master").unwrap();
        for i in 0..40 {
            let mut e = Entry::new(Kind::Login);
            e.title = format!("Site {i}");
            e.password = format!("{MARK}\"{i}");
            e.notes = format!("line one\n{MARK} {i}\nline three");
            v.data.entries.push(e);
        }
        let (r, saved) = crate::alloc::freed_with(MARK, || v.save());
        r.unwrap();
        v.lock();
        let (r, opened) = crate::alloc::freed_with(MARK, || {
            let mut w = Vault::new(path.clone());
            let r = w.unlock("test master");
            let n = w.data.entries.len();
            drop(w);
            r.map(|_| n)
        });
        assert_eq!(r, Ok(40));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        assert_eq!((saved, opened), (0, 0), "freed blocks still holding a secret (saving, opening)");
    }

    #[test]
    fn random_below_is_in_range() {
        for n in [1u32, 2, 7, 62, 1000] {
            for _ in 0..200 {
                assert!(random_below(n) < n);
            }
        }
    }
}
