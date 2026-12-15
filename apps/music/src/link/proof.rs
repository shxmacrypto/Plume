//! The proofs of the phone link (PlumeSite/tools/LINK-PROTOCOL.md, section 3). Each side shows that it holds the
//! shared key AND binds the two DTLS fingerprints of the WebRTC descriptions into an HMAC, so a relay that swaps a
//! description (to sit in the middle) is caught before any data is accepted. Every key is random (128 bits or more),
//! never typed by a person: an HMAC seen by the relay gives it nothing to search offline.

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};

type HmacSha256 = Hmac<Sha256>;

/// `n` random bytes from Windows. Never a weak fallback: without randomness there is no key.
pub fn random(n: usize) -> Option<Vec<u8>> {
    let mut b = vec![0u8; n];
    unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().ok()?;
    Some(b)
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

/// Lowercase hex of exactly `bytes` bytes (ids, nonces, rooms).
pub fn is_hex_id(s: &str, bytes: usize) -> bool {
    s.len() == bytes * 2 && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// base64url without padding.
pub fn b64(b: &[u8]) -> String {
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for ch in b.chunks(3) {
        let n = ch.iter().enumerate().fold(0u32, |n, (i, x)| n | (*x as u32) << (16 - 8 * i));
        for i in 0..=ch.len() {
            out.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

pub fn unb64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = B64.iter().position(|x| *x == c)? as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    // (a length that base64 never makes, or stray bits: refused)
    (bits < 6 && acc == 0).then_some(out)
}

pub fn sha256_hex(b: &[u8]) -> String {
    hex(&Sha256::digest(b))
}

pub fn mac(key: &[u8], text: &str) -> Vec<u8> {
    let mut m = <HmacSha256 as Mac>::new_from_slice(key).expect("hmac takes any key length");
    m.update(text.as_bytes());
    m.finalize().into_bytes().to_vec()
}

pub fn sign(key: &[u8], text: &str) -> String {
    hex(&mac(key, text))
}

/// Constant-time check of an HMAC given in hex.
pub fn verify(key: &[u8], text: &str, mac_hex: &str) -> bool {
    let Some(m) = unhex(mac_hex) else { return false };
    let mut h = <HmacSha256 as Mac>::new_from_slice(key).expect("hmac takes any key length");
    h.update(text.as_bytes());
    h.verify_slice(&m).is_ok()
}

/// The key of a pairing, from the secret of the QR code.
pub fn pair_key(secret: &[u8]) -> Vec<u8> {
    mac(secret, "plume-link 1 pair key")
}

/// The DTLS fingerprint of a description: the value of its `a=fingerprint:sha-256` lines, upper-case. A description
/// with none, with two different ones, or with another hash too, is refused (str0m and the browsers would check the
/// certificate against one of them: which one must not be left to a relay).
pub fn fingerprint(sdp: &str) -> Result<String, &'static str> {
    let mut found: Option<String> = None;
    for line in sdp.lines() {
        let line = line.trim_end_matches('\r');
        let Some(v) = line.strip_prefix("a=fingerprint:") else { continue };
        let (algo, value) = v.split_once(' ').ok_or("bad fingerprint")?;
        if !algo.eq_ignore_ascii_case("sha-256") {
            return Err("not sha-256");
        }
        let value = value.trim().to_ascii_uppercase();
        let good =
            value.len() == 32 * 3 - 1 && value.split(':').count() == 32 && value.split(':').all(|p| p.len() == 2 && p.bytes().all(|c| c.is_ascii_hexdigit()));
        if !good {
            return Err("bad fingerprint");
        }
        match &found {
            Some(f) if *f != value => return Err("two fingerprints"),
            _ => found = Some(value),
        }
    }
    found.ok_or("no fingerprint")
}

/// What the phone's offer proves (signed by the phone, checked by the PC).
pub fn offer_text(room: &str, who: &str, np: &str, nc: &str, fp_offer: &str) -> String {
    format!("plume-link 1 offer\n{room}\n{who}\n{np}\n{nc}\n{fp_offer}")
}

/// What the PC's answer proves: both fingerprints (signed by the PC, checked by the phone).
pub fn answer_text(room: &str, who: &str, np: &str, nc: &str, fp_offer: &str, fp_answer: &str) -> String {
    format!("plume-link 1 answer\n{room}\n{who}\n{np}\n{nc}\n{fp_offer}\n{fp_answer}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const FP: &str = "6B:8B:5D:EA:59:04:20:23:29:C8:87:1C:CD:87:32:BE:DD:8C:66:A5:8E:50:55:EA:8C:D3:B6:5C:09:5E:D6:BC";
    const FP2: &str = "AA:8B:5D:EA:59:04:20:23:29:C8:87:1C:CD:87:32:BE:DD:8C:66:A5:8E:50:55:EA:8C:D3:B6:5C:09:5E:D6:BC";

    #[test]
    fn base64url_round_trips_and_refuses_junk() {
        for n in 0..70 {
            let b: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
            let s = b64(&b);
            assert!(!s.contains('=') && !s.contains('+') && !s.contains('/'));
            assert_eq!(unb64(&s).as_deref(), Some(&b[..]), "{n}");
        }
        assert_eq!(b64(b"\xfb\xff"), "-_8");
        assert_eq!(unb64("a"), None);
        assert_eq!(unb64("ab$c"), None);
        assert_eq!(unb64("-_9"), None, "stray bits");
        assert_eq!(b64(&[0u8; 32]).len(), 43);
    }

    #[test]
    fn hex_ids() {
        assert!(is_hex_id(&"ab".repeat(16), 16));
        assert!(!is_hex_id(&"AB".repeat(16), 16));
        assert!(!is_hex_id(&"ab".repeat(15), 16));
        assert!(!is_hex_id("../../../../../../../../etc/pass", 16));
        assert_eq!(unhex("0aff"), Some(vec![10, 255]));
        assert_eq!(unhex("+1"), None);
        assert_eq!(unhex("é1"), None);
    }

    /// Values computed with the browser's WebCrypto (the same steps as musique-link.js), so both ends agree.
    #[test]
    fn same_as_webcrypto() {
        let secret = [7u8; 32];
        assert_eq!(hex(&pair_key(&secret)), "b0ecc5e311f26b9f5999ea283b1da0ca72ae91f25d6523d0ede958904503539d");
        let k = pair_key(&secret);
        let t = offer_text("r", "pair", "np", "nc", FP);
        let m = sign(&k, &t);
        assert_eq!(m, "6b77f44561ae4bef4976873d520908f619d8109c80f47758d5b32d313ff70e44");
        assert!(verify(&k, &t, &m));
        assert!(!verify(&k, &offer_text("r", "pair", "np", "nc", FP2), &m), "another fingerprint");
        assert!(!verify(&k, &t, "zz"));
        assert!(!verify(&pair_key(&[8u8; 32]), &t, &m), "another secret");
    }

    #[test]
    fn fingerprints() {
        let line = |algo: &str, fp: &str| format!("a=fingerprint:{algo} {fp}\r\n");
        let base = "v=0\r\nm=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\n";
        assert_eq!(fingerprint(&format!("{base}{}", line("sha-256", FP))), Ok(FP.to_string()));
        assert_eq!(fingerprint(&format!("{base}{}", line("sha-256", &FP.to_lowercase()))), Ok(FP.to_string()));
        // the same one twice (session and media level) is fine
        assert_eq!(fingerprint(&format!("{}{base}{}", line("sha-256", FP), line("SHA-256", FP))), Ok(FP.to_string()));
        assert!(fingerprint(base).is_err(), "none");
        assert!(fingerprint(&format!("{base}{}{}", line("sha-256", FP), line("sha-256", FP2))).is_err(), "two");
        assert!(fingerprint(&format!("{base}{}{}", line("sha-256", FP), line("sha-1", "AA:BB"))).is_err(), "another hash");
        assert!(fingerprint(&format!("{base}{}", line("sha-256", "AA:BB"))).is_err(), "short");
        assert!(fingerprint(&format!("{base}a=fingerprint:sha-256\r\n")).is_err(), "empty");
    }
}
