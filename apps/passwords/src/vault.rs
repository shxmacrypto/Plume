//! The vault: one encrypted file, nothing ever written in clear.
//!
//! A random 256-bit data key seals the entries (AES-256-GCM). The master password, stretched with Argon2id, seals
//! the data key. Changing the master password makes a new data key. File layout (little endian):
//!
//!   "PPW1" | memory KiB u32 | passes u32 | lanes u32 | salt 16 | key nonce 12 | sealed data key 48 | data nonce 12 | sealed JSON
//!
//! The first 32 bytes (magic, Argon2 settings, salt) are the associated data of the data key's seal, and the first
//! 92 bytes (everything before the data nonce) that of the entries' seal: changing a parameter or the salt makes the
//! file unreadable rather than weaker.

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
/// Goes with the seal of `Vault::set_aside`: such bytes are never taken for a vault's items.
const ASIDE: &[u8] = b"PPW1 aside";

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
    /// A vault is already there (creating one would replace it).
    Exists,
    Io(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Wrong => write!(f, "wrong password"),
            Error::Corrupt => write!(f, "not a vault, or damaged"),
            Error::Newer => write!(f, "made by a newer version"),
            Error::Exists => write!(f, "a vault is already there"),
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

/// A password an item had before, and until when (Unix seconds).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Old {
    pub password: String,
    pub until: u64,
}

/// Earlier passwords kept for each item, and days an item stays in the bin.
pub const HISTORY: usize = 10;
pub const BIN_DAYS: u64 = 30;

fn zero(n: &u64) -> bool {
    *n == 0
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
    /// The passwords it had before, the last one first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<Old>,
    /// When it was thrown in the bin (Unix seconds; 0: it is not there).
    #[serde(skip_serializing_if = "zero")]
    pub deleted: u64,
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

    /// Does its 2FA key give codes here?
    pub fn has_code(&self) -> bool {
        crate::totp::Totp::parse(&self.totp).is_some()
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
        for o in &mut self.history {
            o.password.zeroize();
        }
    }

    /// Keeps the password it had until now, if it is another one.
    pub fn remember(&mut self, password: &str, until: u64) {
        if password.is_empty() || password == self.password || self.history.first().is_some_and(|o| o.password == password) {
            return;
        }
        self.history.insert(0, Old { password: password.to_string(), until });
        for mut o in self.history.drain(self.history.len().min(HISTORY)..) {
            o.password.zeroize();
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Data {
    pub entries: Vec<Entry>,
    /// Folders, also the empty ones.
    pub folders: Vec<String>,
    /// Thrown away, kept `BIN_DAYS` days, the last one first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bin: Vec<Entry>,
}

impl Data {
    pub fn wipe(&mut self) {
        for e in self.entries.iter_mut().chain(&mut self.bin) {
            e.wipe();
        }
        self.entries.clear();
        self.bin.clear();
        self.folders.clear();
    }

    /// Puts an item in the bin.
    pub fn throw(&mut self, id: &str, now: u64) -> bool {
        let Some(i) = self.entries.iter().position(|e| e.id == id) else { return false };
        let mut e = self.entries.remove(i);
        e.deleted = now;
        self.bin.insert(0, e);
        true
    }

    /// Takes an item back from the bin.
    pub fn take_back(&mut self, id: &str) -> bool {
        let Some(i) = self.bin.iter().position(|e| e.id == id) else { return false };
        let mut e = self.bin.remove(i);
        e.deleted = 0;
        self.entries.push(e);
        true
    }

    /// Removes for good the items of the bin for which `gone` says so. Returns how many.
    pub fn purge(&mut self, gone: impl Fn(&Entry) -> bool) -> usize {
        let before = self.bin.len();
        self.bin.retain_mut(|e| {
            let out = gone(e);
            if out {
                e.wipe();
            }
            !out
        });
        before - self.bin.len()
    }

    /// Removes for good what has been in the bin longer than `BIN_DAYS`.
    pub fn purge_old(&mut self, now: u64) -> usize {
        self.purge(|e| now.saturating_sub(e.deleted) > BIN_DAYS * 86_400)
    }

    /// Adds the entries of `other` this vault does not have; for the same item, the newer one wins (the password it
    /// replaces stays among the item's earlier ones). An item that is in the bin here comes back out of it; the bin of
    /// `other` is left out. Returns how many were added or updated.
    pub fn merge(&mut self, mut other: Data) -> usize {
        let mut n = 0;
        for e in std::mem::take(&mut other.entries) {
            if self.take_back(&e.id) {
                n += 1;
            }
            match self.entries.iter_mut().find(|x| x.id == e.id) {
                Some(x) if e.modified > x.modified => {
                    let mut was = std::mem::replace(x, e);
                    x.remember(&was.password, x.modified);
                    was.wipe();
                    n += 1;
                }
                Some(_) => {}
                None => {
                    self.entries.push(e);
                    n += 1;
                }
            }
        }
        for f in std::mem::take(&mut other.folders) {
            if !self.folders.contains(&f) {
                self.folders.push(f);
            }
        }
        other.wipe();
        n
    }
}

pub fn now() -> u64 {
    now_ms() / 1000
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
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

/// A new data key sealed with a new master password, made off the window's thread, then given to `Vault::set_key`.
pub struct NewKey {
    key: Zeroizing<[u8; 32]>,
    header: Header,
}

/// A new salt and a new data key for this master password (Argon2: call it off the window's thread).
pub fn new_key(pw: &str) -> Result<NewKey, Error> {
    let key = Zeroizing::new(random(32).try_into().unwrap());
    let header = Header::new(pw, &key)?;
    Ok(NewKey { key, header })
}

/// The vault file and, once unlocked, its key and its entries.
pub struct Vault {
    pub path: PathBuf,
    key: Option<Zeroizing<[u8; 32]>>,
    header: Option<Header>,
    pub data: Data,
    /// The sealed vault that could not be written yet (disk full, the file held by another program): it is what an unlock
    /// opens, and `retry` writes it.
    pending: Option<Vec<u8>>,
    /// The file on the disk holds items (an empty one is not worth a copy).
    filled: bool,
    /// The file on the disk as this vault last read or wrote it (its SHA-256).
    seen: Option<[u8; 32]>,
    /// The file was not that one any more (a sync or backup program put another there): it was kept before it was written
    /// over. Said once by the window.
    pub kept: Option<Kept>,
}

/// Where a file found in the place of the vault's was kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kept {
    /// Another state of this vault: among the automatic copies.
    Copy,
    /// Another vault: in this file, next to the vault.
    Other(String),
}

fn mark(file: &[u8]) -> [u8; 32] {
    <sha2::Sha256 as sha2::Digest>::digest(file).into()
}

impl Vault {
    pub fn new(path: PathBuf) -> Vault {
        let pending = read_unsaved(&path);
        Vault { path, key: None, header: None, data: Data::default(), pending, filled: true, seen: None, kept: None }
    }

    /// The same vault, locked: to be opened on another thread.
    pub fn twin(&self) -> Vault {
        Vault {
            path: self.path.clone(),
            key: None,
            header: None,
            data: Data::default(),
            pending: self.pending.clone(),
            filled: self.filled,
            seen: None,
            kept: None,
        }
    }

    pub fn exists(&self) -> bool {
        self.pending.is_some() || self.path.is_file()
    }

    /// The last changes are not in the vault's file yet.
    pub fn unsaved(&self) -> bool {
        self.pending.is_some()
    }

    /// They are at least in a file next to it: nothing is lost if the app ends now.
    pub fn rescued(&self) -> bool {
        self.pending.is_none() || self.pending == std::fs::read(unsaved_path(&self.path)).ok()
    }

    fn file(&self) -> Result<Vec<u8>, Error> {
        match &self.pending {
            Some(b) => Ok(b.clone()),
            None => std::fs::read(&self.path).map_err(|e| Error::Io(e.to_string())),
        }
    }

    pub fn unlocked(&self) -> bool {
        self.key.is_some()
    }

    /// A new, empty vault sealed with this master password, only if there is no vault at this place yet (one may
    /// have come since the window first looked: it is never replaced by an empty one). `Error::Exists` otherwise.
    pub fn create_new(&mut self, pw: &str) -> Result<(), Error> {
        if self.path.exists() {
            return Err(Error::Exists);
        }
        self.create(pw)
    }

    /// A new, empty vault sealed with this master password (replaces any file there).
    pub fn create(&mut self, pw: &str) -> Result<(), Error> {
        let key = Zeroizing::new(random(32).try_into().unwrap());
        self.header = Some(Header::new(pw, &key)?);
        self.key = Some(key);
        self.data = Data::default();
        self.pending = None;
        let bytes = self.sealed()?;
        self.write(&bytes)?;
        self.filled = false;
        Ok(())
    }

    pub fn unlock(&mut self, pw: &str) -> Result<(), Error> {
        let file = self.file()?;
        let seen = self.look(&file);
        let header = Header::parse(&file)?;
        let key = header.data_key(pw)?;
        // (the password opened the data key: if the items do not open with it, the file is damaged)
        self.data = decrypt_all(&file, &key).map_err(|e| if e == Error::Wrong { Error::Corrupt } else { e })?;
        self.seen = seen;
        self.key = Some(key);
        self.header = Some(header);
        Ok(())
    }

    /// Unlock with the data key itself (Windows Hello keeps a copy of it).
    pub fn unlock_with_key(&mut self, key: &[u8; 32]) -> Result<(), Error> {
        let file = self.file()?;
        let seen = self.look(&file);
        let header = Header::parse(&file)?;
        let key = Zeroizing::new(*key);
        self.data = decrypt_all(&file, &key)?;
        self.seen = seen;
        self.key = Some(key);
        self.header = Some(header);
        Ok(())
    }

    /// The mark of the file on the disk, `file` being what is read of the vault now. Taken before the key is made: that
    /// takes a moment, and what something else puts there meanwhile is not what was read.
    fn look(&self, file: &[u8]) -> Option<[u8; 32]> {
        match &self.pending {
            None => Some(mark(file)),
            Some(_) => std::fs::read(&self.path).ok().map(|b| mark(&b)),
        }
    }

    /// The data key, to hand to Windows Hello's copy.
    pub fn key(&self) -> Option<Zeroizing<[u8; 32]>> {
        self.key.clone()
    }

    /// Checks a password against the file, without unlocking anything.
    pub fn check(&self, pw: &str) -> bool {
        self.file().ok().and_then(|f| Header::parse(&f).ok()).is_some_and(|h| h.data_key(pw).is_ok())
    }

    /// Something being written when the vault is locked, sealed with the data key: only the open vault reads it back.
    pub fn set_aside(&self, plain: &[u8]) -> Option<Vec<u8>> {
        let nonce = random(12);
        let ct = seal(self.key.as_ref()?, &nonce, ASIDE, plain);
        Some([nonce, ct].concat())
    }

    /// What `set_aside` sealed. None: it was with another key (another vault, a new master password).
    pub fn read_aside(&self, sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
        let (nonce, ct) = sealed.split_at_checked(12)?;
        open(self.key.as_ref()?, nonce, ASIDE, ct)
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

    /// Writes the vault: a temporary file first, then it replaces the old one in one step. When it cannot be written,
    /// the sealed bytes stay here (`unsaved`), are put in a file next to it if that can be done, and `retry` writes them:
    /// locking meanwhile loses nothing.
    pub fn save(&mut self) -> Result<(), Error> {
        let bytes = self.sealed()?;
        let filled = !self.data.entries.is_empty() || !self.data.bin.is_empty();
        self.put(bytes, filled)
    }

    /// Writes again what could not be written, or a file that something else deleted while its items are still open here:
    /// asked before they leave the memory (a lock, the end of the program). True: everything is saved.
    pub fn retry(&mut self) -> bool {
        match self.pending.take() {
            Some(b) => self.put(b, true).is_ok(),
            None if self.gone() => self.save().is_ok(),
            None => true,
        }
    }

    /// This open vault holds items, and its file is not there any more.
    fn gone(&self) -> bool {
        self.unlocked() && !(self.data.entries.is_empty() && self.data.bin.is_empty()) && self.path.try_exists().is_ok_and(|there| !there)
    }

    fn put(&mut self, bytes: Vec<u8>, filled: bool) -> Result<(), Error> {
        let r = self.write(&bytes);
        match r {
            Ok(()) => {
                self.pending = None;
                self.filled = filled;
            }
            Err(_) => {
                let _ = write_atomic(&unsaved_path(&self.path), &bytes);
                self.pending = Some(bytes);
            }
        }
        r
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if let Some(seen) = self.seen
            && let Ok(there) = std::fs::read(&self.path)
            && mark(&there) != seen
        {
            self.kept = Some(self.keep_other(&there, bytes)?);
            // (kept once, even if the write below fails and is tried again and again: the copies are ten)
            self.seen = Some(mark(&there));
        }
        if self.filled {
            crate::copies::before_write(&self.path, now());
        }
        write_atomic(&self.path, bytes)?;
        self.seen = Some(mark(bytes));
        let _ = std::fs::remove_file(unsaved_path(&self.path));
        Ok(())
    }

    /// Keeps the file that something else put in the place of the vault's, about to be written over with `ours`. An error:
    /// it could not be kept, and must not be written over.
    fn keep_other(&self, there: &[u8], ours: &[u8]) -> Result<Kept, Error> {
        // (the same salt and sealed key: another state of this vault)
        if there.get(..HEAD).is_some_and(|h| h[..32] == ours[..32]) {
            return if crate::copies::keep(&self.path, there, now()) { Ok(Kept::Copy) } else { Err(Error::Io("copy".into())) };
        }
        let name = (1..1000).map(|n| format!("vault-other-{n}.ppw")).find(|n| !self.path.with_file_name(n).exists());
        let name = name.ok_or(Error::Io("copy".into()))?;
        write_atomic(&self.path.with_file_name(&name), there)?;
        Ok(Kept::Other(name))
    }

    /// The automatic copies this open vault can read, the newest first: when each was made, and how many items it holds.
    pub fn copies(&self) -> Vec<(PathBuf, [u16; 6], usize)> {
        crate::copies::list(&self.path)
            .into_iter()
            .filter_map(|p| {
                let mut d = self.read_copy(&p).ok()?;
                let n = d.entries.len();
                d.wipe();
                Some((p.clone(), crate::copies::made(&p)?, n))
            })
            .collect()
    }

    fn read_copy(&self, path: &Path) -> Result<Data, Error> {
        let key = self.key.as_ref().ok_or(Error::Wrong)?;
        let file = std::fs::read(path).map_err(|e| Error::Io(e.to_string()))?;
        Header::parse(&file)?;
        decrypt_all(&file, key)
    }

    /// The vault becomes what this copy holds. What it holds now is kept as a copy first; if that cannot be done, nothing
    /// changes. An error after that means "not saved yet" (`unsaved`).
    pub fn go_back(&mut self, copy: &Path) -> Result<(), Error> {
        let data = self.read_copy(copy)?;
        if !crate::copies::keep(&self.path, &self.sealed()?, now()) {
            return Err(Error::Io("copy".into()));
        }
        self.data.wipe();
        self.data = data;
        self.save()
    }

    /// A new master password: a new salt and a new data key (the old file cannot open the new one). The window makes
    /// the key on a thread (`new_key`, `set_key`); this does both at once (tests).
    #[cfg(test)]
    pub fn change_password(&mut self, pw: &str) -> Result<(), Error> {
        if !self.unlocked() {
            return Err(Error::Wrong);
        }
        let k = new_key(pw)?;
        self.set_key(k)
    }

    /// Seals the vault with a key made by `new_key` (on another thread: Argon2 takes a moment) and saves it. All or
    /// nothing: if it cannot be saved, the vault keeps the master password it had. The automatic copies follow: they open
    /// with the new password too, no longer with the old one.
    pub fn set_key(&mut self, k: NewKey) -> Result<(), Error> {
        if !self.unlocked() {
            return Err(Error::Wrong);
        }
        let old = (self.header.replace(k.header), self.key.replace(k.key));
        if let Err(e) = self.sealed().and_then(|b| self.write(&b)) {
            (self.header, self.key) = old;
            return Err(e);
        }
        self.pending = None;
        if let (Some(old), Some(key), Some(header)) = (&old.1, &self.key, &self.header) {
            for p in crate::copies::list(&self.path) {
                let Ok(file) = std::fs::read(&p) else { continue };
                let sealed = Header::parse(&file).ok().and_then(|_| open(old, &file[HEAD..HEAD + 12], &file[..HEAD], &file[HEAD + 12..])).map(|plain| {
                    let nonce = random(12);
                    [header.bytes.as_slice(), &nonce, &seal(key, &nonce, &header.bytes, &plain)].concat()
                });
                if let Some(b) = sealed {
                    let _ = write_atomic(&p, &b);
                }
            }
        }
        Ok(())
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
        bin: Vec<serde_json::Value>,
    }
    let plain = open(key, &file[HEAD..HEAD + 12], &file[..HEAD], &file[HEAD + 12..]).ok_or(Error::Wrong)?;
    let raw: Raw = serde_json::from_slice(&plain).map_err(|_| Error::Corrupt)?;
    let mut data = Data { entries: Vec::with_capacity(raw.entries.len()), folders: raw.folders, bin: Vec::with_capacity(raw.bin.len()) };
    let mut left_out = 0;
    for (binned, v) in raw.entries.into_iter().map(|v| (false, v)).chain(raw.bin.into_iter().map(|v| (true, v))) {
        let unknown_kind = v.get("kind").and_then(|k| k.as_str()).is_some_and(|k| serde_json::from_value::<Kind>(k.into()).is_err());
        if unknown_kind {
            left_out += 1;
            continue;
        }
        match serde_json::from_value(v) {
            Ok(e) if binned => data.bin.push(e),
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

/// Where the vault waits when its own file cannot be written.
fn unsaved_path(vault: &Path) -> PathBuf {
    vault.with_file_name("vault-unsaved.ppw")
}

/// What an earlier run could not write in the vault's file, if nothing was written there since.
fn read_unsaved(vault: &Path) -> Option<Vec<u8>> {
    let p = unsaved_path(vault);
    let time = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let t = time(&p)?;
    if time(vault).is_some_and(|v| v > t) {
        return None;
    }
    std::fs::read(&p).ok().filter(|b| Header::parse(b).is_ok())
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    write_atomic_by(path, |f| std::io::Write::write_all(f, bytes))
}

fn write_atomic_by(path: &Path, fill: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>) -> Result<(), Error> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| Error::Io(e.to_string()))?;
    }
    // "backup.ppw.tmp", never "backup.tmp": that one may be a file of the person's, next to a backup they save
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let write = || -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        fill(&mut f)?;
        // on the disk before it replaces the vault: a power cut right after must not leave an empty vault
        f.sync_all()
    };
    write().map_err(|e| {
        // (a full disk: what was written of it would only take more room)
        let _ = std::fs::remove_file(&tmp);
        Error::Io(e.to_string())
    })?;
    // (a backup or sync program reading the file holds it for a moment)
    let mut tries = 0;
    while let Err(e) = std::fs::rename(&tmp, path) {
        tries += 1;
        if tries == 5 {
            let _ = std::fs::remove_file(&tmp);
            return Err(Error::Io(e.to_string()));
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    Ok(())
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

    /// What a lock sets aside opens again with the same vault, and with no other.
    #[test]
    fn set_aside_and_read_again() {
        let (path, other) = (temp("aside"), temp("aside-other"));
        let mut v = Vault::new(path.clone());
        v.create("test master one").unwrap();
        let sealed = v.set_aside(b"half a login").unwrap();
        v.lock();
        let locked = (v.set_aside(b"x"), v.read_aside(&sealed));
        v.unlock("test master one").unwrap();
        let again = v.read_aside(&sealed);
        let mut w = Vault::new(other.clone());
        w.create("test master one").unwrap();
        let elsewhere = (w.read_aside(&sealed), w.read_aside(b"short"));
        for p in [path, other] {
            let _ = std::fs::remove_dir_all(p.parent().unwrap());
        }
        assert!(!sealed.windows(4).any(|w| w == b"half"));
        assert_eq!((locked, again.as_deref().map(Vec::as_slice), elsewhere), ((None, None), Some(&b"half a login"[..]), (None, None)));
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

    /// A vault that came after the window showed "Create your vault" (restored by another program meanwhile) is never
    /// replaced by a new, empty one.
    #[test]
    fn creating_never_replaces_a_vault() {
        let path = temp("exists");
        let mut v = Vault::new(path.clone());
        v.create("test master").unwrap();
        let mut e = Entry::new(Kind::Login);
        e.title = "Kept".into();
        v.data.entries.push(e);
        v.save().unwrap();
        v.lock();
        let before = std::fs::read(&path).unwrap();
        let mut w = Vault::new(path.clone());
        let r = w.create_new("another master");
        let after = std::fs::read(&path).unwrap();
        let mut x = Vault::new(path.clone());
        let opened = x.unlock("test master").map(|_| x.data.entries.len());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        assert_eq!(r, Err(Error::Exists));
        assert!(!w.unlocked());
        assert_eq!(after, before, "the vault was written over");
        assert_eq!(opened, Ok(1));
        // where there is none, it is made
        let path = temp("fresh");
        let mut n = Vault::new(path.clone());
        let made = n.create_new("test master");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        assert_eq!(made, Ok(()));
    }

    /// The new key is made apart (on a thread), then given to the vault: the old password no longer opens it.
    #[test]
    fn new_key_made_apart() {
        let path = temp("newkey");
        let mut v = Vault::new(path.clone());
        v.create("test master one").unwrap();
        let k = new_key("test master two").unwrap();
        v.set_key(k).unwrap();
        let (old, new) = (Vault::new(path.clone()).check("test master one"), Vault::new(path.clone()).check("test master two"));
        v.lock();
        let locked = v.set_key(new_key("x").unwrap());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        assert_eq!((old, new), (false, true));
        assert_eq!(locked, Err(Error::Wrong), "a locked vault takes no key");
    }

    /// A folder where the temporary file goes: every write of the vault fails, as with a full disk.
    fn block(path: &Path, on: bool) {
        for p in [path.to_path_buf(), unsaved_path(path)] {
            let mut t = p.into_os_string();
            t.push(".tmp");
            let _ = if on { std::fs::create_dir(t) } else { std::fs::remove_dir(t) };
        }
    }

    fn login(title: &str, password: &str) -> Entry {
        Entry { title: title.into(), password: password.into(), ..Entry::new(Kind::Login) }
    }

    /// A new master password that cannot be saved: the vault keeps the one it had, now and at the next save.
    #[test]
    fn a_failed_change_of_master_password_changes_nothing() {
        let path = temp("half");
        let mut v = Vault::new(path.clone());
        v.create("test master one").unwrap();
        v.data.entries.push(login("Kept", "a"));
        v.save().unwrap();
        block(&path, true);
        let failed = v.change_password("test master two").is_err();
        block(&path, false);
        let again = v.save();
        let (old, new) = (Vault::new(path.clone()).check("test master one"), Vault::new(path.clone()).check("test master two"));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        assert!(failed);
        assert_eq!((again, old, new), (Ok(()), true, false));
    }

    /// What could not be written waits: locking and unlocking keep it, and it goes to the file once that is possible, also
    /// after the app was closed.
    #[test]
    fn what_could_not_be_saved_is_not_lost() {
        let path = temp("unsaved");
        let mut v = Vault::new(path.clone());
        v.create("test master").unwrap();
        v.data.entries.push(login("New", "a"));
        block(&path, true);
        let failed = v.save().is_err();
        let (waits, safe) = (v.unsaved(), v.rescued());
        v.lock();
        let still = (v.retry(), v.unsaved());
        let mut t = v.twin();
        t.unlock("test master").unwrap();
        let seen = t.data.entries.len();
        drop((v, t));
        // only the vault's own file is held: the bytes go next to it, and the next start finds them
        block(&path, false);
        let held = path.with_file_name("vault.ppw.tmp");
        std::fs::create_dir(&held).unwrap();
        let mut w = Vault::new(path.clone());
        w.unlock("test master").unwrap();
        w.data.entries.push(login("Second", "b"));
        let (failed2, safe2) = (w.save().is_err(), w.rescued());
        drop(w);
        std::fs::remove_dir(&held).unwrap();
        let mut x = Vault::new(path.clone());
        let found = x.unsaved();
        x.unlock("test master").unwrap();
        let (n, saved, left) = (x.data.entries.len(), x.retry(), unsaved_path(&path).exists());
        let mut y = Vault::new(path.clone());
        y.unlock("test master").unwrap();
        let on_disk = y.data.entries.len();
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        assert_eq!((failed, waits, safe, still, seen), (true, true, false, (false, true), 1));
        // (the first item was only in memory: that run ended without a place to write it)
        assert_eq!((failed2, safe2, found, n, saved, left, on_disk), (true, true, true, 1, true, false, 1));
    }

    /// The automatic copies: one a day, sealed, able to give an earlier state back, and never open with an old password.
    #[test]
    fn going_back_to_a_copy() {
        let path = temp("back");
        let mut v = Vault::new(path.clone());
        v.create("test master one").unwrap();
        v.data.entries.push(login("First", "secret-one"));
        v.save().unwrap();
        let empty = crate::copies::list(&path).len();
        v.data.entries[0].title = "Changed by mistake".into();
        v.save().unwrap();
        let copies = v.copies();
        let sealed = !std::fs::read(&copies[0].0).unwrap().windows(10).any(|w| w == b"secret-one");
        v.change_password("test master two").unwrap();
        let (old, new) = (Vault::new(copies[0].0.clone()).check("test master one"), Vault::new(copies[0].0.clone()).check("test master two"));
        // (a copy is named after the second it was made in)
        std::thread::sleep(std::time::Duration::from_millis(1100));
        v.go_back(&copies[0].0).unwrap();
        let mut w = Vault::new(path.clone());
        w.unlock("test master two").unwrap();
        let (title, n) = (w.data.entries[0].title.clone(), w.copies().len());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        assert_eq!((empty, copies.len(), copies[0].2, sealed), (0, 1, 1, true));
        assert_eq!((old, new), (false, true));
        assert_eq!((title.as_str(), n), ("First", 2));
    }

    /// The right password on a damaged file says "damaged", not "wrong password".
    #[test]
    fn damaged_is_not_wrong() {
        let path = temp("damaged");
        let mut v = Vault::new(path.clone());
        v.create("test master").unwrap();
        let mut b = std::fs::read(&path).unwrap();
        let n = b.len();
        b[n - 3] ^= 1;
        std::fs::write(&path, b).unwrap();
        let r = (Vault::new(path.clone()).unlock("test master"), Vault::new(path.clone()).unlock("other one"));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        assert_eq!(r, (Err(Error::Corrupt), Err(Error::Wrong)));
    }

    #[test]
    fn bin_and_earlier_passwords() {
        let mut d = Data { entries: vec![login("A", "one"), login("B", "x")], ..Data::default() };
        let (a, b) = (d.entries[0].id.clone(), d.entries[1].id.clone());
        for (i, p) in (0..14).map(|i| (i, format!("pw{i}"))) {
            let was = std::mem::replace(&mut d.entries[0].password, p);
            d.entries[0].remember(&was, i);
        }
        let h: Vec<&str> = d.entries[0].history.iter().map(|o| o.password.as_str()).collect();
        assert_eq!((h.len(), h[0], h[9]), (HISTORY, "pw12", "pw3"));
        assert!(d.throw(&a, 1000) && d.throw(&b, 2000) && !d.throw(&a, 1));
        assert_eq!((d.entries.len(), d.bin.len(), d.bin[0].title.as_str()), (0, 2, "B"));
        // the bin goes through the file, and an old file without one still opens
        let json = serde_json::to_string(&d).unwrap();
        assert_eq!(serde_json::from_str::<Data>(&json).unwrap(), d);
        assert_eq!(d.purge_old(1000 + BIN_DAYS * 86_400), 0);
        assert_eq!(d.purge_old(1001 + BIN_DAYS * 86_400), 1);
        assert!(d.take_back(&b) && !d.take_back(&a));
        assert_eq!((d.entries[0].title.as_str(), d.entries[0].deleted), ("B", 0));
        // a restored backup takes an item out of the bin instead of making it twice
        let backup = d.clone();
        d.throw(&b, 5);
        assert_eq!((d.merge(backup), d.entries.len(), d.bin.len()), (1, 1, 0));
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

    /// A write that stops in the middle (a full disk) leaves the file as it was, and nothing beside it.
    #[test]
    fn a_write_that_fails_leaves_nothing_behind() {
        let path = temp("halfway");
        write_atomic(&path, b"before").unwrap();
        let r = write_atomic_by(&path, |f| {
            std::io::Write::write_all(f, b"half of i")?;
            Err(std::io::Error::other("the disk is full"))
        });
        let kept = std::fs::read(&path).unwrap();
        let files = std::fs::read_dir(path.parent().unwrap()).unwrap().count();
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        assert_eq!(r, Err(Error::Io("the disk is full".into())));
        assert_eq!((kept.as_slice(), files), (&b"before"[..], 1));
    }

    /// A file that a sync or backup program put in the place of the vault's while it was open is kept, not written over: a
    /// state of the same vault among the automatic copies, another vault next to it.
    #[test]
    fn a_file_put_there_by_something_else_is_kept() {
        let (path, other) = (temp("replaced"), temp("replaced-other"));
        let item = |t: &str| Entry { title: t.into(), ..Entry::new(Kind::Login) };
        let titles = |d: &Data| d.entries.iter().map(|e| e.title.clone()).collect::<Vec<_>>();
        let mut v = Vault::new(path.clone());
        v.create("test master one").unwrap();
        v.data.entries.push(item("here"));
        v.save().unwrap();
        // the same vault, open on another PC, whose file is copied here
        let mut w = Vault::new(path.clone());
        w.unlock("test master one").unwrap();
        w.data.entries.push(item("elsewhere"));
        w.save().unwrap();
        let untouched = (v.kept.clone(), w.kept.clone());
        v.data.entries.push(item("here too"));
        v.save().unwrap();
        let first = v.kept.take();
        let copies = v.copies();
        let states: Vec<Vec<String>> = copies.iter().map(|c| titles(&v.read_copy(&c.0).unwrap())).collect();
        // nothing else touches it: nothing more is kept
        v.save().unwrap();
        let quiet = (v.kept.clone(), v.copies().len());
        // another vault altogether
        let mut x = Vault::new(other.clone());
        x.create("test master two").unwrap();
        std::fs::copy(&other, &path).unwrap();
        v.save().unwrap();
        let second = v.kept.take();
        let same = std::fs::read(path.with_file_name("vault-other-1.ppw")).ok() == std::fs::read(&other).ok();
        let mut again = Vault::new(path.clone());
        again.unlock("test master one").unwrap();
        let now = titles(&again.data);
        for p in [&path, &other] {
            let _ = std::fs::remove_dir_all(p.parent().unwrap());
        }
        assert_eq!((untouched, first), ((None, None), Some(Kept::Copy)));
        assert!(states.contains(&vec!["here".to_string(), "elsewhere".into()]), "{states:?}");
        assert_eq!(quiet, (None, copies.len()));
        assert_eq!((second, same), (Some(Kept::Other("vault-other-1.ppw".into())), true));
        assert_eq!(now, ["here", "here too"]);
    }

    /// Such a file is kept once, not at each new try of a save that fails: the copies are only ten.
    #[test]
    fn a_kept_file_is_kept_once() {
        use std::os::windows::fs::OpenOptionsExt;
        let path = temp("kept-once");
        let item = |t: &str| Entry { title: t.into(), ..Entry::new(Kind::Login) };
        let mut v = Vault::new(path.clone());
        v.create("test master one").unwrap();
        v.data.entries.push(item("here"));
        v.save().unwrap();
        let mut w = Vault::new(path.clone());
        w.unlock("test master one").unwrap();
        w.data.entries.push(item("elsewhere"));
        w.save().unwrap();
        // a program that reads the file and lets nobody replace it
        let hold = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        v.data.entries.push(item("here too"));
        let failed = v.save().is_err();
        let first = v.kept.take();
        let again = (v.retry(), v.kept.take());
        drop(hold);
        let last = (v.retry(), v.kept.take(), v.unsaved());
        let mut x = Vault::new(path.clone());
        x.unlock("test master one").unwrap();
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        assert_eq!((failed, first), (true, Some(Kept::Copy)));
        assert_eq!((again, last), ((false, None), (true, None, false)));
        assert_eq!(x.data.entries.len(), 2);
    }

    /// Items still open here are written again before a lock when their file was deleted; a locked vault, or one that never
    /// held anything, does not come back.
    #[test]
    fn a_file_deleted_while_open_is_written_again() {
        let path = temp("deleted");
        let mut v = Vault::new(path.clone());
        v.create("test master one").unwrap();
        std::fs::remove_file(&path).unwrap();
        let empty = (v.retry(), path.exists());
        v.data.entries.push(Entry { title: "here".into(), ..Entry::new(Kind::Login) });
        v.save().unwrap();
        std::fs::remove_file(&path).unwrap();
        let back = (v.retry(), path.exists());
        v.lock();
        let mut w = Vault::new(path.clone());
        let opened = w.unlock("test master one").map(|()| w.data.entries.len());
        std::fs::remove_file(&path).unwrap();
        let locked = (v.retry(), path.exists());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        assert_eq!((empty, back, opened, locked), ((true, false), (true, true), Ok(1), (true, false)));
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
