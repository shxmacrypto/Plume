//! The second way through (protocol 1.1): when the phone and this PC cannot reach each other directly, their messages
//! go through the relay's WebSocket, each one sealed end to end with AES-256-GCM (the `aes-gcm` crate Plume Passwords
//! uses). The keys come from the phone's key (or the QR code's pairing key) and both sides' fresh nonces, one key per
//! direction. Every frame carries an implicit counter that starts at 0 and only goes up by one: a frame changed,
//! replayed, dropped or swapped by the relay fails to open, and the session ends.
//!
//! A frame on the WebSocket: `~` then base64url of AES-GCM(plain = [kind][payload]), kind 0 text, 1 binary.

use super::proof::{b64, mac, unb64};
use aes_gcm::{
    Aes256Gcm, KeyInit, Nonce,
    aead::{Aead, Payload},
};

/// What proves the phone may use the relay path (signed with its key, checked by the PC).
pub fn tunnel_text(room: &str, who: &str, np: &str, nc: &str) -> String {
    format!("plume-link 1.1 tunnel\n{room}\n{who}\n{np}\n{nc}")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Pc,
    /// (the phone's side is musique-link.js; here for the tests)
    #[cfg_attr(not(test), allow(dead_code))]
    Phone,
}

pub const TEXT: u8 = 0;
pub const BINARY: u8 = 1;

/// Why a frame did not open.
#[derive(Debug, PartialEq, Eq)]
pub enum Broken {
    /// Not a frame at all.
    Form,
    /// Changed, replayed, dropped before it, swapped, or sealed with another key: the tag does not match.
    Tag,
    /// The counter is used up (never in practice).
    Worn,
}

pub struct Sealer {
    send: Aes256Gcm,
    recv: Aes256Gcm,
    send_dir: u8,
    recv_dir: u8,
    aad: Vec<u8>,
    sent: u64,
    got: u64,
}

fn nonce(dir: u8, n: u64) -> [u8; 12] {
    let mut b = [0u8; 12];
    b[3] = dir;
    b[4..].copy_from_slice(&n.to_be_bytes());
    b
}

impl Sealer {
    /// The keys of one session: `key` is the phone's key (or the pairing key), `np`/`nc` the nonces of this hello.
    pub fn new(key: &[u8], room: &str, who: &str, np: &str, nc: &str, side: Side) -> Sealer {
        let ks = mac(key, &format!("plume-link 1.1 seal\n{room}\n{who}\n{np}\n{nc}"));
        let pc = mac(&ks, "pc to phone");
        let ph = mac(&ks, "phone to pc");
        let make = |k: &[u8]| Aes256Gcm::new_from_slice(k).expect("32-byte key");
        let (send, recv, send_dir, recv_dir) = match side {
            Side::Pc => (make(&pc), make(&ph), 1, 2),
            Side::Phone => (make(&ph), make(&pc), 2, 1),
        };
        Sealer { send, recv, send_dir, recv_dir, aad: format!("plume-link 1.1 {room}").into_bytes(), sent: 0, got: 0 }
    }

    /// The next frame to send.
    pub fn seal(&mut self, kind: u8, payload: &[u8]) -> Result<String, Broken> {
        if self.sent == u64::MAX {
            return Err(Broken::Worn);
        }
        let mut plain = Vec::with_capacity(payload.len() + 1);
        plain.push(kind);
        plain.extend_from_slice(payload);
        let n = nonce(self.send_dir, self.sent);
        let ct = self.send.encrypt(Nonce::from_slice(&n), Payload { msg: &plain, aad: &self.aad }).map_err(|_| Broken::Form)?;
        self.sent += 1;
        Ok(format!("~{}", b64(&ct)))
    }

    /// Opens the next frame received: it must be exactly the next one.
    pub fn open(&mut self, frame: &str) -> Result<(u8, Vec<u8>), Broken> {
        let ct = frame.strip_prefix('~').and_then(unb64).ok_or(Broken::Form)?;
        if self.got == u64::MAX {
            return Err(Broken::Worn);
        }
        let n = nonce(self.recv_dir, self.got);
        let plain = self.recv.decrypt(Nonce::from_slice(&n), Payload { msg: &ct, aad: &self.aad }).map_err(|_| Broken::Tag)?;
        let (&kind, rest) = plain.split_first().ok_or(Broken::Form)?;
        if kind > BINARY {
            return Err(Broken::Form);
        }
        self.got += 1;
        Ok((kind, rest.to_vec()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::proof::hex;

    fn pair() -> (Sealer, Sealer) {
        let key = [5u8; 32];
        (Sealer::new(&key, "room", "who", "np", "nc", Side::Pc), Sealer::new(&key, "room", "who", "np", "nc", Side::Phone))
    }

    /// Values computed with the browser's WebCrypto (the steps of musique-link.js): both ends agree.
    #[test]
    fn same_as_webcrypto() {
        let ks = mac(&[5u8; 32], "plume-link 1.1 seal\nroom\nwho\nnp\nnc");
        assert_eq!(hex(&mac(&ks, "pc to phone")), "a0c17bc72638fe07e561538d8973bdaecaf7a0ed9437e5e690d705d239db2881");
        assert_eq!(hex(&mac(&ks, "phone to pc")), "a36d0b4606b47ec758233f07a004630554d29585138852422b0ff4d3d6008666");
        let (mut pc, _) = pair();
        let f = pc.seal(TEXT, br#"{"t":"hello"}"#).unwrap();
        assert_eq!(hex(&unb64(&f[1..]).unwrap()), "12a3cee1dabda17118c03732367c6886b82531691be89811549519590a91");
        // a frame sealed by musique-link.js (its first, phone to PC)
        let (mut pc, _) = pair();
        assert_eq!(pc.open("~xB-0br4Pxz8N-HjeyZ2qsWuWXpytLP_cOGlfNyV80dTN6A"), Ok((TEXT, br#"{"t":"ack","n":8}"#.to_vec())));
    }

    #[test]
    fn both_ways_in_order() {
        let (mut pc, mut ph) = pair();
        for i in 0..50u8 {
            let f = pc.seal(BINARY, &[i; 100]).unwrap();
            assert_eq!(ph.open(&f).unwrap(), (BINARY, vec![i; 100]));
            let g = ph.seal(TEXT, b"ack").unwrap();
            assert_eq!(pc.open(&g).unwrap(), (TEXT, b"ack".to_vec()));
        }
    }

    #[test]
    fn a_hostile_relay_is_caught() {
        // a bit flipped
        let (mut pc, mut ph) = pair();
        let f = pc.seal(TEXT, b"hello").unwrap();
        let mut raw = unb64(&f[1..]).unwrap();
        raw[3] ^= 1;
        assert_eq!(ph.open(&format!("~{}", b64(&raw))), Err(Broken::Tag), "flipped");
        // replayed
        let (mut pc, mut ph) = pair();
        let f = pc.seal(TEXT, b"one").unwrap();
        assert!(ph.open(&f).is_ok());
        assert_eq!(ph.open(&f), Err(Broken::Tag), "replayed");
        // dropped: the one after cannot open
        let (mut pc, mut ph) = pair();
        let _lost = pc.seal(TEXT, b"one").unwrap();
        let two = pc.seal(TEXT, b"two").unwrap();
        assert_eq!(ph.open(&two), Err(Broken::Tag), "dropped before it");
        // reordered
        let (mut pc, mut ph) = pair();
        let a = pc.seal(TEXT, b"a").unwrap();
        let b = pc.seal(TEXT, b"b").unwrap();
        assert_eq!(ph.open(&b), Err(Broken::Tag), "swapped");
        let _ = a;
        // sent back to its sender (a reflected frame): another key, another direction
        let (mut pc, _) = pair();
        let f = pc.seal(TEXT, b"x").unwrap();
        assert_eq!(pc.open(&f), Err(Broken::Tag), "reflected");
        // another session (other nonces): nothing carries over
        let (mut pc, _) = pair();
        let mut other = Sealer::new(&[5u8; 32], "room", "who", "np", "nc2", Side::Phone);
        assert_eq!(other.open(&pc.seal(TEXT, b"x").unwrap()), Err(Broken::Tag), "another session");
        // another room
        let mut wrong_room = Sealer::new(&[5u8; 32], "room2", "who", "np", "nc", Side::Phone);
        let (mut pc, _) = pair();
        assert_eq!(wrong_room.open(&pc.seal(TEXT, b"x").unwrap()), Err(Broken::Tag), "another room");
        // junk
        let (_, mut ph) = pair();
        for junk in ["", "~", "~!!", "hello", "~AAAA"] {
            assert!(ph.open(junk).is_err(), "{junk}");
        }
    }

    #[test]
    fn nonces_never_repeat() {
        let (mut pc, _) = pair();
        let a = pc.seal(TEXT, b"same").unwrap();
        let b = pc.seal(TEXT, b"same").unwrap();
        assert_ne!(a, b, "the same words never give the same frame");
        pc.sent = u64::MAX;
        assert_eq!(pc.seal(TEXT, b"x"), Err(Broken::Worn), "a used-up counter is never reused");
    }
}
