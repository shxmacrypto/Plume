//! An encrypted backup: the key, what opens it, and the files as they are kept at the destination.
//!
//! A random 256-bit key belongs to the plan. It is never written in clear: this PC keeps it sealed for the Windows
//! account (DPAPI, in plans.json); the backup holds it sealed by the password (`Lock`: Argon2id, then AES-256-GCM), in
//! the plan's folder and again in every version, so that a backup opens on another PC with the password alone. The
//! recovery text is the key itself, written with letters and digits: it opens the backup without the password.
//!
//! A file keeps its name, its date and its folder (they are not hidden). Its content becomes:
//!
//! ```text
//! "PLUMEBK1" | nonce 12 | the file's own random key, sealed by the plan's 32 + 16 | pieces of 64 KiB, each sealed + 16
//! ```
//!
//! The nonce of a piece is its number and whether it is the last one: a piece changed, moved, missing or added is
//! refused, and so is a file cut short. An empty file has one empty piece. The size of the content is known from the
//! size of the file, which is what lets a run see what changed without reading anything.

use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, AeadInPlace, OsRng, Payload, rand_core::RngCore},
};
use argon2::{Algorithm, Argon2, Params, Version};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{self, Read};
use zeroize::{Zeroize, Zeroizing};

const MAGIC: &[u8; 8] = b"PLUMEBK1";
const TAG: usize = 16;
const HEAD: usize = 8 + 12 + 32 + TAG;
const PIECE: usize = 64 << 10;
/// Goes with the seal of the plan's key: such bytes are never taken for anything else.
const BOX: &[u8] = b"PLUMEBK1 key";
/// Shown where a file of a backup does not open (`engine::REASONS`).
pub const DAMAGED: &str = "This file of the backup is damaged: it cannot be read.";

/// Argon2id: 64 MiB, 3 passes, 1 lane, as Plume Passwords. Tests use a light setting.
#[cfg(not(test))]
const KDF: (u32, u32, u32) = (64 * 1024, 3, 1);
#[cfg(test)]
const KDF: (u32, u32, u32) = (64, 1, 1);

/// The fewest characters of a password.
pub const SHORTEST: usize = 8;

/// The key of a plan. `id`: names it without telling anything of it.
#[derive(Clone)]
pub struct Key {
    bytes: Zeroizing<[u8; 32]>,
    pub id: String,
}

/// The key as the backup holds it: sealed by the password.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lock {
    pub id: String,
    pub salt: String,
    /// Argon2id: memory in KiB, passes, lanes.
    pub kdf: (u32, u32, u32),
    /// nonce 12 | key 32 + 16, in hexadecimal.
    pub key: String,
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    OsRng.fill_bytes(&mut b);
    b
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    let s = s.as_bytes();
    if !s.len().is_multiple_of(2) || !s.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    s.chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect()
}

/// May these settings be run? A damaged or hostile file must not take gigabytes, nor a minute.
fn allowed((mem, passes, lanes): (u32, u32, u32)) -> bool {
    (8..=256 * 1024).contains(&mem) && (1..=10).contains(&passes) && (1..=16).contains(&lanes) && mem as u64 * passes as u64 <= 4 * 64 * 1024 * 3
}

fn stretch(password: &str, salt: &[u8], kdf: (u32, u32, u32)) -> Option<Zeroizing<[u8; 32]>> {
    let params = Params::new(kdf.0, kdf.1, kdf.2, Some(32)).ok()?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params).hash_password_into(password.as_bytes(), salt, key.as_mut()).ok()?;
    Some(key)
}

/// 32 signs: no I, L, O, U, which are taken for others.
const SIGNS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

impl Key {
    fn of(bytes: Zeroizing<[u8; 32]>) -> Key {
        let id = hex(&Sha256::new().chain_update(b"plume-backup key id").chain_update(bytes.as_ref()).finalize()[..8]);
        Key { bytes, id }
    }

    /// The key as a text to print or to save: 14 groups of 4 signs, the last ones to notice a mistake.
    pub fn recovery(&self) -> Zeroizing<String> {
        let mut b = Zeroizing::new(self.bytes.to_vec());
        b.extend_from_slice(&Sha256::digest(self.bytes.as_ref())[..3]);
        let mut out = Zeroizing::new(String::with_capacity(72));
        for i in 0..56 {
            if i > 0 && i % 4 == 0 {
                out.push('-');
            }
            let v = (0..5).fold(0, |v, k| v << 1 | (b[(i * 5 + k) / 8] >> (7 - (i * 5 + k) % 8) & 1) as usize);
            out.push(SIGNS[v] as char);
        }
        out
    }

    /// The key of a recovery text, typed with or without its dashes, in small letters or capitals. None: it is not one,
    /// or a sign is wrong.
    pub fn from_recovery(text: &str) -> Option<Key> {
        let mut b = Zeroizing::new([0u8; 35]);
        let mut n = 0;
        for c in text.chars().filter(|c| !c.is_whitespace() && !matches!(c, '-' | '\u{2010}'..='\u{2015}')) {
            let c = match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                c => c,
            };
            let v = SIGNS.iter().position(|s| *s as char == c)?;
            if n == 56 {
                return None;
            }
            for k in 0..5 {
                b[(n * 5 + k) / 8] |= ((v >> (4 - k) & 1) as u8) << (7 - (n * 5 + k) % 8);
            }
            n += 1;
        }
        let key = Zeroizing::new(<[u8; 32]>::try_from(&b[..32]).ok()?);
        (n == 56 && Sha256::digest(key.as_ref())[..3] == b[32..]).then(|| Key::of(key))
    }

    /// The key sealed for this Windows account, on this PC.
    pub fn kept_here(&self) -> Option<String> {
        here(self.bytes.as_ref(), true).map(|b| hex(&b))
    }

    pub fn from_here(sealed: &str) -> Option<Key> {
        let b = here(&unhex(sealed)?, false)?;
        Some(Key::of(Zeroizing::new(b.as_slice().try_into().ok()?)))
    }
}

/// DPAPI: seals or opens for the Windows account.
fn here(data: &[u8], seal: bool) -> Option<Zeroizing<Vec<u8>>> {
    use windows::{
        Win32::{
            Foundation::{HLOCAL, LocalFree},
            Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData},
        },
        core::w,
    };
    let blob = |b: &[u8]| CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 };
    let (input, with) = (blob(data), blob(BOX));
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if seal {
            CryptProtectData(&input, w!("Plume Backup"), Some(&with), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        } else {
            CryptUnprotectData(&input, None, Some(&with), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        }
        let b = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let v = Zeroizing::new(b.to_vec());
        b.zeroize();
        let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
        Some(v)
    }
}

/// A new key, and its lock for this password. (Argon2: off the window's thread.)
pub fn new(password: &str) -> Option<(Key, Lock)> {
    let key = Key::of(Zeroizing::new(random()));
    let (salt, nonce) = (random::<16>(), random::<12>());
    let by = stretch(password, &salt, KDF)?;
    let sealed = Aes256Gcm::new(by.as_ref().into()).encrypt(&nonce.into(), Payload { msg: key.bytes.as_ref(), aad: BOX }).ok()?;
    let lock = Lock { id: key.id.clone(), salt: hex(&salt), kdf: KDF, key: hex(&[&nonce[..], &sealed].concat()) };
    // (what will be needed the day everything else is lost is tried now)
    (lock.open(password)?.bytes == key.bytes && Key::from_recovery(&key.recovery())?.bytes == key.bytes).then_some((key, lock))
}

impl Lock {
    /// The key, from the password or the recovery text. (Argon2: off the window's thread.)
    pub fn open(&self, typed: &str) -> Option<Key> {
        if let Some(k) = Key::from_recovery(typed).filter(|k| k.id == self.id) {
            return Some(k);
        }
        if !allowed(self.kdf) {
            return None;
        }
        let (salt, sealed) = (unhex(&self.salt)?, unhex(&self.key)?);
        if sealed.len() != 12 + 32 + TAG {
            return None;
        }
        let by = stretch(typed, &salt, self.kdf)?;
        let key = Aes256Gcm::new(by.as_ref().into()).decrypt(sealed[..12].into(), Payload { msg: &sealed[12..], aad: BOX }).ok().map(Zeroizing::new)?;
        Some(Key::of(Zeroizing::new(key.as_slice().try_into().ok()?))).filter(|k| k.id == self.id)
    }
}

// ───────────────────────── the files ─────────────────────────

/// The size of a file at the destination, from the size of its content.
pub fn sealed_len(len: u64) -> u64 {
    HEAD as u64 + len + TAG as u64 * len.div_ceil(PIECE as u64).max(1)
}

/// The size of the content, from the size of the file at the destination.
pub fn plain_len(len: u64) -> u64 {
    let body = len.saturating_sub(HEAD as u64);
    body.saturating_sub(TAG as u64 * body.div_ceil((PIECE + TAG) as u64))
}

fn nonce(n: u64, last: bool) -> [u8; 12] {
    let mut b = [0u8; 12];
    b[3..11].copy_from_slice(&n.to_be_bytes());
    b[11] = last as u8;
    b
}

fn damaged() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, DAMAGED)
}

/// Fills `buf` with up to `size` bytes: less only at the end.
fn fill(from: &mut impl Read, buf: &mut Vec<u8>, size: usize) -> io::Result<()> {
    buf.clear();
    from.take(size as u64).read_to_end(buf).map(|_| ())
}

/// Reads a content and gives the file to keep (`seal`), or the other way round. One piece is read ahead: the last one
/// is sealed as the last one.
pub struct Through<R> {
    from: R,
    cipher: Aes256Gcm,
    seal: bool,
    piece: Vec<u8>,
    ahead: Vec<u8>,
    n: u64,
    over: bool,
    out: Vec<u8>,
    at: usize,
}

impl<R: Read> Through<R> {
    pub fn seal(from: R, key: &Key) -> io::Result<Through<R>> {
        let own = Zeroizing::new(random::<32>());
        let nonce = random::<12>();
        let sealed = Aes256Gcm::new(key.bytes.as_ref().into())
            .encrypt(&nonce.into(), Payload { msg: own.as_ref(), aad: MAGIC })
            .map_err(|_| io::Error::other("AES-GCM"))?;
        let head = [&MAGIC[..], &nonce, &sealed].concat();
        Self::new(from, own.as_ref(), true, head)
    }

    pub fn open(mut from: R, key: &Key) -> io::Result<Through<R>> {
        let mut head = Vec::with_capacity(HEAD);
        fill(&mut from, &mut head, HEAD)?;
        if head.len() != HEAD || &head[..8] != MAGIC {
            return Err(damaged());
        }
        let own = Aes256Gcm::new(key.bytes.as_ref().into())
            .decrypt(head[8..20].into(), Payload { msg: &head[20..], aad: MAGIC })
            .map(Zeroizing::new)
            .map_err(|_| damaged())?;
        Self::new(from, &own, false, Vec::new())
    }

    fn new(mut from: R, own: &[u8], seal: bool, out: Vec<u8>) -> io::Result<Through<R>> {
        let cipher = Aes256Gcm::new_from_slice(own).map_err(|_| damaged())?;
        let mut ahead = Vec::with_capacity(PIECE + TAG);
        fill(&mut from, &mut ahead, if seal { PIECE } else { PIECE + TAG })?;
        Ok(Through { from, cipher, seal, piece: Vec::with_capacity(PIECE + TAG), ahead, n: 0, over: false, out, at: 0 })
    }

    fn next(&mut self) -> io::Result<()> {
        std::mem::swap(&mut self.piece, &mut self.ahead);
        fill(&mut self.from, &mut self.ahead, if self.seal { PIECE } else { PIECE + TAG })?;
        let last = self.ahead.is_empty();
        let nonce = nonce(self.n, last).into();
        if self.seal {
            self.cipher.encrypt_in_place(&nonce, b"", &mut self.piece).map_err(|_| io::Error::other("AES-GCM"))?;
        } else {
            self.cipher.decrypt_in_place(&nonce, b"", &mut self.piece).map_err(|_| damaged())?;
        }
        self.n += 1;
        self.over = last;
        std::mem::swap(&mut self.out, &mut self.piece);
        self.at = 0;
        Ok(())
    }
}

impl<R: Read> Read for Through<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.at == self.out.len() {
            if self.over {
                return Ok(0);
            }
            self.next()?;
        }
        let n = buf.len().min(self.out.len() - self.at);
        buf[..n].copy_from_slice(&self.out[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(mut r: impl Read) -> io::Result<Vec<u8>> {
        let mut v = Vec::new();
        r.read_to_end(&mut v).map(|_| v)
    }

    #[test]
    fn every_size_comes_back_and_is_known_beforehand() {
        let (key, _) = new("correct horse").unwrap();
        for len in [0, 1, 15, 16, PIECE - 1, PIECE, PIECE + 1, 2 * PIECE - 16, 2 * PIECE, 3 * PIECE + 7] {
            let plain: Vec<u8> = (0..len).map(|i| (i * 7 + i / 251) as u8).collect();
            let kept = all(Through::seal(&plain[..], &key).unwrap()).unwrap();
            assert_eq!(kept.len() as u64, sealed_len(len as u64), "{len}");
            assert_eq!(plain_len(kept.len() as u64), len as u64, "{len}");
            assert_eq!(all(Through::open(&kept[..], &key).unwrap()).unwrap(), plain, "{len}");
            // (twice the same content: nothing tells it)
            assert_ne!(all(Through::seal(&plain[..], &key).unwrap()).unwrap(), kept);
        }
        assert_eq!(plain_len(10), 0);
    }

    #[test]
    fn a_file_changed_cut_or_put_together_is_refused() {
        let (key, _) = new("correct horse").unwrap();
        let plain = vec![7u8; 3 * PIECE];
        let kept = all(Through::seal(&plain[..], &key).unwrap()).unwrap();
        let opens = |b: &[u8], k: &Key| Through::open(b, k).and_then(all);
        assert!(opens(&kept, &key).is_ok());
        for at in [0, 9, 30, HEAD, HEAD + PIECE + 20, kept.len() - 1] {
            let mut b = kept.clone();
            b[at] ^= 1;
            assert_eq!(opens(&b, &key).unwrap_err().to_string(), DAMAGED, "{at}");
        }
        let one = PIECE + TAG;
        for b in [&kept[..0], &kept[..HEAD], &kept[..HEAD + one], &kept[..HEAD + 2 * one], &kept[..kept.len() - 1]] {
            assert!(opens(b, &key).is_err(), "cut at {}", b.len());
        }
        let swapped = [&kept[..HEAD], &kept[HEAD + one..HEAD + 2 * one], &kept[HEAD..HEAD + one], &kept[HEAD + 2 * one..]].concat();
        assert!(opens(&swapped, &key).is_err(), "two pieces changed places");
        assert!(opens(&[&kept[..], &kept[HEAD..HEAD + one]].concat(), &key).is_err(), "one more piece");
        assert!(opens(&kept, &new("correct horse").unwrap().0).is_err(), "the same password, another plan");
    }

    #[test]
    fn the_password_or_the_recovery_text_opens_it_and_nothing_else() {
        let (key, lock) = new("pässword 1").unwrap();
        // as it is read on another PC
        let lock: Lock = serde_json::from_str(&serde_json::to_string(&lock).unwrap()).unwrap();
        assert!(lock.open("pässword 1").unwrap().bytes == key.bytes);
        for no in ["", "pässword 2", "Pässword 1", "pässword 1 "] {
            assert!(lock.open(no).is_none(), "{no}");
        }
        let text = key.recovery();
        assert_eq!((text.len(), text.split('-').count()), (69, 14));
        assert!(lock.open(&text).unwrap().bytes == key.bytes);
        let typed = format!("  {} ", text.replace('-', " ").to_lowercase().replace('0', "o").replace('1', "l"));
        assert!(lock.open(&typed).unwrap().bytes == key.bytes, "typed by hand");
        // one sign wrong, one missing, one more, another plan's
        let other = if text.starts_with('A') { 'B' } else { 'A' };
        assert!(Key::from_recovery(&format!("{other}{}", &text[1..])).is_none());
        assert!(Key::from_recovery(&text[1..]).is_none() && Key::from_recovery(&format!("{}A", text.as_str())).is_none());
        assert!(lock.open(&new("x").unwrap().0.recovery()).is_none());
        // the lock is all there is at the destination: neither the key nor the password is in it
        let said = serde_json::to_string(&lock).unwrap();
        assert!(!said.contains(&hex(key.bytes.as_ref())) && !said.contains("pässword"));
    }

    #[test]
    fn this_pc_keeps_the_key_sealed() {
        let (key, _) = new("correct horse").unwrap();
        let kept = key.kept_here().unwrap();
        assert!(!kept.contains(&hex(key.bytes.as_ref())));
        assert!(Key::from_here(&kept).unwrap().bytes == key.bytes);
        let mut other = unhex(&kept).unwrap();
        let end = other.len() - 1;
        other[end] ^= 1;
        assert!(Key::from_here(&hex(&other)).is_none() && Key::from_here("").is_none() && Key::from_here("zz").is_none());
    }

    #[test]
    fn a_hostile_lock_costs_nothing() {
        let (_, lock) = new("correct horse").unwrap();
        for kdf in [(u32::MAX, 1, 1), (64, u32::MAX, 1), (0, 0, 0), (256 * 1024, 10, 1)] {
            assert!(Lock { kdf, ..lock.clone() }.open("correct horse").is_none());
        }
        for key in ["", "00", "é", &"f".repeat(1 << 16)] {
            assert!(Lock { key: key.into(), ..lock.clone() }.open("correct horse").is_none());
        }
        assert!(Lock { salt: String::new(), ..lock.clone() }.open("correct horse").is_none());
    }
}
