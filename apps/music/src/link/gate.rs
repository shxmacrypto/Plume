//! Who may connect: the first messages a phone sends through the relay (hello, offer), checked before anything is
//! answered. A right proof opens a WebRTC session; a wrong one is dropped and counted against the address the relay
//! names (never against a phone: someone else cannot lock you out), 5 in a row lock that address for 10 minutes.
//! The QR code's secret works once and for 5 minutes. No network here: the service passes messages in and out.

use super::proof;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

pub const MAX_WRONG: u32 = 5;
pub const LOCK: Duration = Duration::from_secs(10 * 60);
pub const PAIR_TIME: Duration = Duration::from_secs(5 * 60);
/// A hello whose offer never came is forgotten.
const PENDING: Duration = Duration::from_secs(60);
/// A description larger than this is not one a browser makes.
pub const MAX_SDP: usize = 12 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Room {
    Home,
    Pair,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
    Pair,
    Phone(String),
}

impl Who {
    pub fn text(&self) -> &str {
        match self {
            Who::Pair => "pair",
            Who::Phone(id) => id,
        }
    }
}

/// The QR code of a pairing.
pub struct PairCode {
    pub room: String,
    pub secret: Vec<u8>,
    pub until: Instant,
}

#[derive(Clone)]
struct Pending {
    who: Who,
    np: String,
    nc: String,
    src: String,
    since: Instant,
    /// The phone said it can use the relay path (protocol 1.1).
    tunnel: bool,
}

/// After a good offer: what a request for the relay path (when the direct one fails) is checked against.
struct Recent {
    p: Pending,
    key: Vec<u8>,
}

/// Everything a session needs once the offer is proved.
#[derive(Clone, Debug)]
pub struct Proved {
    pub room_id: String,
    pub who: Who,
    pub key: Vec<u8>,
    pub np: String,
    pub nc: String,
    /// Empty when the phone asked for the relay path at once (no WebRTC).
    pub offer: String,
    pub fp_offer: String,
    /// The phone can use the relay path (protocol 1.1).
    pub tunnel: bool,
    /// Where it comes from (wrong seals count there).
    pub src: String,
}

impl Proved {
    /// The answer to send, signed over both fingerprints. Err: the answer has no single fingerprint (never sent).
    pub fn answer(&self, sdp: &str) -> Result<Value, &'static str> {
        let fp = proof::fingerprint(sdp)?;
        let mac = proof::sign(&self.key, &proof::answer_text(&self.room_id, self.who.text(), &self.np, &self.nc, &self.fp_offer, &fp));
        Ok(json!({ "t": "answer", "sdp": sdp, "mac": mac }))
    }
}

#[derive(Debug)]
pub enum Act {
    Send(Room, Value),
    Start(Proved),
    /// The relay path, proved: for the session of the same hello, or a new one.
    Tunnel(Proved),
}

#[derive(Default)]
struct Strikes {
    count: u32,
    until: Option<Instant>,
}

#[derive(Default)]
pub struct Gate {
    pending: HashMap<Room, Pending>,
    recent: HashMap<Room, Recent>,
    strikes: HashMap<String, Strikes>,
    pub pair: Option<PairCode>,
    /// Wrong proofs seen (for the status and the tests).
    pub wrong: u32,
}

fn refused(room: Room, why: &str) -> Act {
    Act::Send(room, json!({ "t": "refused", "why": why }))
}

impl Gate {
    /// A new QR code: a fresh room and secret (None without randomness).
    pub fn new_pair(&mut self) -> Option<&PairCode> {
        self.pair = Some(PairCode { room: proof::hex(&proof::random(16)?), secret: proof::random(32)?, until: Instant::now() + PAIR_TIME });
        self.pending.remove(&Room::Pair);
        self.pair.as_ref()
    }

    pub fn pair_live(&self) -> bool {
        self.pair.as_ref().is_some_and(|p| Instant::now() < p.until)
    }

    fn locked(&mut self, src: &str) -> bool {
        let Some(s) = self.strikes.get(src) else { return false };
        match s.until {
            Some(t) if Instant::now() < t => true,
            Some(_) => {
                self.strikes.remove(src);
                false
            }
            None => false,
        }
    }

    /// A wrong proof, or a frame on the relay path that did not open.
    pub fn strike(&mut self, src: &str) {
        self.wrong += 1;
        if self.strikes.len() > 10_000 {
            self.strikes.retain(|_, s| s.until.is_some());
        }
        let s = self.strikes.entry(src.to_string()).or_default();
        s.count += 1;
        if s.count >= MAX_WRONG {
            s.until = Some(Instant::now() + LOCK);
        }
    }

    /// A message of the phone in `room` (its address `src`, as the relay says). `key_of` gives a linked phone's key.
    pub fn on_message(&mut self, room: Room, room_id: &str, src: &str, m: &Value, key_of: &dyn Fn(&str) -> Option<Vec<u8>>) -> Vec<Act> {
        self.pending.retain(|_, p| p.since.elapsed() < PENDING);
        self.recent.retain(|_, r| r.p.since.elapsed() < PENDING);
        match m["t"].as_str() {
            Some("hello") => {
                if m["v"].as_u64() != Some(1) {
                    return vec![refused(room, "version")];
                }
                if self.locked(src) {
                    return vec![refused(room, "locked")];
                }
                let np = m["np"].as_str().unwrap_or("");
                if !proof::is_hex_id(np, 16) {
                    return vec![refused(room, "wrong")];
                }
                let who = match (room, m["who"].as_str().unwrap_or("")) {
                    (Room::Pair, "pair") => {
                        if !self.pair_live() {
                            return vec![refused(room, "expired")];
                        }
                        Who::Pair
                    }
                    (Room::Home, id) if proof::is_hex_id(id, 16) => {
                        // (a removed phone: told so, not counted: it may share its address with another phone)
                        if key_of(id).is_none() {
                            return vec![refused(room, "unknown")];
                        }
                        Who::Phone(id.to_string())
                    }
                    _ => return vec![refused(room, "wrong")],
                };
                let Some(nc) = proof::random(16).map(|b| proof::hex(&b)) else { return vec![refused(room, "busy")] };
                let tunnel = m["tunnel"].as_u64() == Some(1);
                self.pending.insert(room, Pending { who, np: np.to_string(), nc: nc.clone(), src: src.to_string(), since: Instant::now(), tunnel });
                // (1.1: this PC can also carry the session through the relay; a 1.0 phone ignores the field)
                vec![Act::Send(room, json!({ "t": "challenge", "nc": nc, "tunnel": 1 }))]
            }
            Some("offer") => {
                let Some(p) = self.pending.remove(&room) else { return vec![refused(room, "wrong")] };
                if p.src != src {
                    return vec![refused(room, "wrong")];
                }
                if self.locked(src) {
                    return vec![refused(room, "locked")];
                }
                let key = match &p.who {
                    Who::Pair => match &self.pair {
                        Some(c) if Instant::now() < c.until && c.room == room_id => proof::pair_key(&c.secret),
                        _ => return vec![refused(room, "expired")],
                    },
                    Who::Phone(id) => match key_of(id.as_str()) {
                        Some(k) => k,
                        None => return vec![refused(room, "unknown")],
                    },
                };
                let sdp = m["sdp"].as_str().unwrap_or("");
                let mac = m["mac"].as_str().unwrap_or("");
                let fp = match proof::fingerprint(sdp) {
                    Ok(fp) if sdp.len() <= MAX_SDP => fp,
                    _ => {
                        self.strike(src);
                        return vec![refused(room, "wrong")];
                    }
                };
                if !proof::verify(&key, &proof::offer_text(room_id, p.who.text(), &p.np, &p.nc, &fp), mac) {
                    self.strike(src);
                    return vec![refused(room, "wrong")];
                }
                // a right proof: this address starts again from zero, and a QR code is used up
                self.strikes.remove(src);
                if p.who == Who::Pair {
                    self.pair = None;
                }
                self.recent.insert(room, Recent { p: p.clone(), key: key.clone() });
                vec![Act::Start(Proved {
                    room_id: room_id.to_string(),
                    who: p.who,
                    key,
                    np: p.np,
                    nc: p.nc,
                    offer: sdp.to_string(),
                    fp_offer: fp,
                    tunnel: p.tunnel,
                    src: src.to_string(),
                })]
            }
            // 1.1: the relay path, at once (no offer) or after the direct one failed (same hello)
            Some("tunnel") => {
                let (p, key) = match (self.pending.remove(&room), self.recent.remove(&room)) {
                    (Some(p), _) => {
                        let key = match &p.who {
                            Who::Pair => match &self.pair {
                                Some(c) if Instant::now() < c.until && c.room == room_id => proof::pair_key(&c.secret),
                                _ => return vec![refused(room, "expired")],
                            },
                            Who::Phone(id) => match key_of(id.as_str()) {
                                Some(k) => k,
                                None => return vec![refused(room, "unknown")],
                            },
                        };
                        (p, key)
                    }
                    (None, Some(r)) => (r.p, r.key),
                    (None, None) => return vec![refused(room, "wrong")],
                };
                if p.src != src || !p.tunnel {
                    return vec![refused(room, "wrong")];
                }
                if self.locked(src) {
                    return vec![refused(room, "locked")];
                }
                let mac = m["mac"].as_str().unwrap_or("");
                if !proof::verify(&key, &super::seal::tunnel_text(room_id, p.who.text(), &p.np, &p.nc), mac) {
                    self.strike(src);
                    return vec![refused(room, "wrong")];
                }
                self.strikes.remove(src);
                if p.who == Who::Pair {
                    self.pair = None;
                }
                vec![Act::Tunnel(Proved {
                    room_id: room_id.to_string(),
                    who: p.who,
                    key,
                    np: p.np,
                    nc: p.nc,
                    offer: String::new(),
                    fp_offer: String::new(),
                    tunnel: true,
                    src: src.to_string(),
                })]
            }
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FP: &str = "6B:8B:5D:EA:59:04:20:23:29:C8:87:1C:CD:87:32:BE:DD:8C:66:A5:8E:50:55:EA:8C:D3:B6:5C:09:5E:D6:BC";
    const FP2: &str = "AA:8B:5D:EA:59:04:20:23:29:C8:87:1C:CD:87:32:BE:DD:8C:66:A5:8E:50:55:EA:8C:D3:B6:5C:09:5E:D6:BC";

    fn sdp(fp: &str) -> String {
        format!("v=0\r\nm=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\na=fingerprint:sha-256 {fp}\r\n")
    }

    /// The phone's side of the first messages, as musique-link.js does it.
    #[allow(clippy::too_many_arguments)]
    fn phone(g: &mut Gate, room: Room, room_id: &str, who: &str, key: &[u8], src: &str, fp: &str, keys: &dyn Fn(&str) -> Option<Vec<u8>>) -> Vec<Act> {
        let np = "11".repeat(16);
        let a = g.on_message(room, room_id, src, &json!({ "t": "hello", "v": 1, "who": who, "np": np }), keys);
        let Some(Act::Send(_, c)) = a.first() else { panic!("{a:?}") };
        let Some(nc) = c["nc"].as_str() else { return a };
        let mac = proof::sign(key, &proof::offer_text(room_id, who, &np, nc, fp));
        g.on_message(room, room_id, src, &json!({ "t": "offer", "sdp": sdp(fp), "mac": mac }), keys)
    }

    fn why(a: &[Act]) -> String {
        match a.first() {
            Some(Act::Send(_, m)) => m["why"].as_str().unwrap_or("?").to_string(),
            Some(Act::Start(_)) => "start".into(),
            Some(Act::Tunnel(_)) => "tunnel".into(),
            None => "nothing".into(),
        }
    }

    #[test]
    fn a_linked_phone_comes_in_with_its_key_and_the_answer_binds_both_fingerprints() {
        let mut g = Gate::default();
        let (id, key) = ("ab".repeat(16), vec![5u8; 32]);
        let k2 = key.clone();
        let i2 = id.clone();
        let keys = move |x: &str| (x == i2).then(|| k2.clone());
        let home = "cd".repeat(16);
        let a = phone(&mut g, Room::Home, &home, &id, &key, "1.2.3.4", FP, &keys);
        let Some(Act::Start(p)) = a.first() else { panic!("{a:?}") };
        assert_eq!(p.who, Who::Phone(id.clone()));
        assert_eq!(p.fp_offer, FP);
        let ans = p.answer(&sdp(FP2)).unwrap();
        let text = proof::answer_text(&home, &id, &p.np, &p.nc, FP, FP2);
        assert!(proof::verify(&key, &text, ans["mac"].as_str().unwrap()));
        // a relay that swapped the PC's fingerprint: the phone's check fails
        assert!(!proof::verify(&key, &proof::answer_text(&home, &id, &p.np, &p.nc, FP, FP), ans["mac"].as_str().unwrap()));
        assert!(p.answer("v=0\r\n").is_err());
    }

    #[test]
    fn wrong_proofs_are_refused_counted_per_address_and_lock_only_that_address() {
        let mut g = Gate::default();
        let (id, key) = ("ab".repeat(16), vec![5u8; 32]);
        let (i2, k2) = (id.clone(), key.clone());
        let keys = move |x: &str| (x == i2).then(|| k2.clone());
        let home = "cd".repeat(16);
        for n in 0..MAX_WRONG {
            let a = phone(&mut g, Room::Home, &home, &id, &[9u8; 32], "6.6.6.6", FP, &keys);
            assert_eq!(why(&a), "wrong", "{n}");
        }
        assert_eq!(g.wrong, MAX_WRONG);
        assert_eq!(why(&phone(&mut g, Room::Home, &home, &id, &key, "6.6.6.6", FP, &keys)), "locked", "that address is locked, even with the right key");
        assert_eq!(why(&phone(&mut g, Room::Home, &home, &id, &key, "1.2.3.4", FP, &keys)), "start", "the phone itself, from its own address");
        // a removed (unknown) phone is refused and NOT counted
        let w = g.wrong;
        assert_eq!(why(&phone(&mut g, Room::Home, &home, &"ef".repeat(16), &key, "1.2.3.4", FP, &keys)), "unknown");
        assert_eq!(g.wrong, w);
    }

    #[test]
    fn a_tampered_offer_is_refused() {
        let mut g = Gate::default();
        let (id, key) = ("ab".repeat(16), vec![5u8; 32]);
        let (i2, k2) = (id.clone(), key.clone());
        let keys = move |x: &str| (x == i2).then(|| k2.clone());
        let home = "cd".repeat(16);
        let np = "11".repeat(16);
        let a = g.on_message(Room::Home, &home, "1.1.1.1", &json!({ "t": "hello", "v": 1, "who": id, "np": np }), &keys);
        let Some(Act::Send(_, c)) = a.first() else { panic!() };
        let nc = c["nc"].as_str().unwrap();
        // signed over FP, but the relay put its own fingerprint in the description
        let mac = proof::sign(&key, &proof::offer_text(&home, &id, &np, nc, FP));
        let a = g.on_message(Room::Home, &home, "1.1.1.1", &json!({ "t": "offer", "sdp": sdp(FP2), "mac": mac }), &keys);
        assert_eq!(why(&a), "wrong");
        // an offer with no hello, or from another address than the hello
        assert_eq!(why(&g.on_message(Room::Home, &home, "1.1.1.1", &json!({ "t": "offer", "sdp": sdp(FP), "mac": mac }), &keys)), "wrong");
        // the proof is tied to its room: a home proof does not open another room
        let a = phone(&mut g, Room::Home, &"ee".repeat(16), &id, &key, "1.1.1.1", FP, &keys);
        assert_eq!(why(&a), "start", "(signed for that room id)");
        // versions, bad nonces, a phone id in the pairing room
        assert_eq!(why(&g.on_message(Room::Home, &home, "1.1.1.1", &json!({ "t": "hello", "v": 2, "who": id, "np": np }), &keys)), "version");
        assert_eq!(why(&g.on_message(Room::Home, &home, "1.1.1.1", &json!({ "t": "hello", "v": 1, "who": id, "np": "x" }), &keys)), "wrong");
        assert_eq!(why(&g.on_message(Room::Pair, &home, "1.1.1.1", &json!({ "t": "hello", "v": 1, "who": id, "np": np }), &keys)), "wrong");
        assert_eq!(why(&g.on_message(Room::Home, &home, "1.1.1.1", &json!({ "t": "hello", "v": 1, "who": "pair", "np": np }), &keys)), "wrong");
    }

    #[test]
    fn the_relay_path_needs_its_own_proof_and_a_1_1_phone() {
        let mut g = Gate::default();
        let (id, key) = ("ab".repeat(16), vec![5u8; 32]);
        let (i2, k2) = (id.clone(), key.clone());
        let keys = move |x: &str| (x == i2).then(|| k2.clone());
        let home = "cd".repeat(16);
        let np = "11".repeat(16);
        let hello = |g: &mut Gate, tunnel: u64| {
            let a = g.on_message(Room::Home, &home, "1.1.1.1", &json!({ "t": "hello", "v": 1, "who": id, "np": np, "tunnel": tunnel }), &keys);
            let Some(Act::Send(_, c)) = a.first() else { panic!() };
            assert_eq!(c["tunnel"], 1, "the challenge says this PC can");
            c["nc"].as_str().unwrap().to_string()
        };
        // at once, with the right key
        let nc = hello(&mut g, 1);
        let mac = proof::sign(&key, &crate::link::seal::tunnel_text(&home, &id, &np, &nc));
        let a = g.on_message(Room::Home, &home, "1.1.1.1", &json!({ "t": "tunnel", "mac": mac }), &keys);
        assert_eq!(why(&a), "tunnel");
        // a wrong key: refused and counted
        let nc = hello(&mut g, 1);
        let bad = proof::sign(&[9u8; 32], &crate::link::seal::tunnel_text(&home, &id, &np, &nc));
        let w = g.wrong;
        assert_eq!(why(&g.on_message(Room::Home, &home, "1.1.1.1", &json!({ "t": "tunnel", "mac": bad }), &keys)), "wrong");
        assert_eq!(g.wrong, w + 1);
        // a phone that did not say it can (1.0): never
        let nc = hello(&mut g, 0);
        let mac = proof::sign(&key, &crate::link::seal::tunnel_text(&home, &id, &np, &nc));
        assert_eq!(why(&g.on_message(Room::Home, &home, "1.1.1.1", &json!({ "t": "tunnel", "mac": mac }), &keys)), "wrong");
        // after a good offer (the direct path failed): the same hello's nonces
        let nc = hello(&mut g, 1);
        let omac = proof::sign(&key, &proof::offer_text(&home, &id, &np, &nc, FP));
        assert_eq!(why(&g.on_message(Room::Home, &home, "1.1.1.1", &json!({ "t": "offer", "sdp": sdp(FP), "mac": omac }), &keys)), "start");
        let mac = proof::sign(&key, &crate::link::seal::tunnel_text(&home, &id, &np, &nc));
        assert_eq!(why(&g.on_message(Room::Home, &home, "1.1.1.1", &json!({ "t": "tunnel", "mac": mac }), &keys)), "tunnel");
        assert_eq!(why(&g.on_message(Room::Home, &home, "1.1.1.1", &json!({ "t": "tunnel", "mac": mac }), &keys)), "wrong", "once");
    }

    #[test]
    fn the_qr_code_works_once_and_only_in_its_time() {
        let mut g = Gate::default();
        let none = |_: &str| None;
        assert_eq!(why(&phone(&mut g, Room::Pair, &"aa".repeat(16), "pair", &[0u8; 32], "1.1.1.1", FP, &none)), "expired", "no QR code shown");
        let (room, secret) = {
            let c = g.new_pair().unwrap();
            (c.room.clone(), c.secret.clone())
        };
        assert_eq!(secret.len(), 32);
        let key = proof::pair_key(&secret);
        assert_eq!(why(&phone(&mut g, Room::Pair, &room, "pair", &proof::pair_key(&[1u8; 32]), "1.1.1.1", FP, &none)), "wrong", "a wrong secret");
        assert!(g.pair_live(), "a wrong try does not burn the code");
        assert_eq!(why(&phone(&mut g, Room::Pair, &room, "pair", &key, "1.1.1.1", FP, &none)), "start");
        assert!(g.pair.is_none(), "used once");
        assert_eq!(why(&phone(&mut g, Room::Pair, &room, "pair", &key, "1.1.1.1", FP, &none)), "expired", "not twice");
        // too old
        g.new_pair();
        let c = g.pair.as_mut().unwrap();
        c.until = Instant::now() - Duration::from_secs(1);
        let (room, key) = (c.room.clone(), proof::pair_key(&c.secret));
        assert_eq!(why(&phone(&mut g, Room::Pair, &room, "pair", &key, "1.1.1.1", FP, &none)), "expired");
    }
}
