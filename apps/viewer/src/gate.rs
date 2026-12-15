//! Who may connect. A viewer says hello, the PC sends a challenge, the viewer answers with its WebRTC offer signed
//! with the key of the one-time code or of the permanent password. A good signature with the code still needs the
//! person at the PC to accept; with the password it goes through.
//!
//! Five bad signatures in a row from one address lock that address out for 5 minutes, not the PC: someone who knows
//! the ID cannot keep its owner out. The relay tells each viewer's address (a whole /64 for IPv6); a relay that does
//! not (older than 1.7.1) gives none, and then all viewers share one count, as before.
//!
//! What this cannot do: the relay is trusted. It serves the viewer page, and the signed offer it carries lets whoever
//! runs it search the one-time codes offline (about 40 bits) or try passwords from a list, without any limit here.

use crate::crypto;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

pub const MAX_FAILURES: u32 = 5;
pub const LOCK: Duration = Duration::from_secs(5 * 60);
/// Viewers between hello and offer, in all and per address.
const MAX_PENDING: usize = 8;
const PER_SOURCE: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Code,
    Password,
}

/// A viewer that has said hello.
struct Pending {
    /// Where it comes from, as the relay tells it ("" when it does not).
    source: String,
    name: String,
    nv: String,
    nh: String,
    /// Offer checked, waiting for the person at the PC.
    asked: Option<Ready>,
    since: Instant,
}

/// Everything a session needs to answer the viewer.
#[derive(Clone, Debug)]
pub struct Ready {
    pub from: String,
    pub name: String,
    pub sdp: String,
    pub key: Vec<u8>,
    pub nv: String,
    pub nh: String,
    pub mode: Mode,
}

#[derive(Debug)]
pub enum Action {
    /// To the viewer, through the relay.
    Send { to: String, m: Value, close: bool },
    /// Ask the person at the PC.
    Ask { from: String, name: String },
    /// Open the session (signature good, and accepted or password).
    Start(Ready),
}

/// What the PC knows to check a viewer.
pub struct Secrets<'a> {
    pub id: &'a str,
    pub code: &'a str,
    /// (salt in hex, key) of the permanent password.
    pub password: Option<(&'a str, &'a [u8])>,
}

/// Wrong signatures in a row from one address, and until when it is locked out.
#[derive(Default)]
struct Strikes {
    count: u32,
    until: Option<Instant>,
}

#[derive(Default)]
pub struct Gate {
    pending: HashMap<String, Pending>,
    strikes: HashMap<String, Strikes>,
    /// A session is open (one at a time).
    pub busy: bool,
}

fn refuse(to: &str, why: &str) -> Action {
    Action::Send { to: to.into(), m: json!({ "t": "refused", "why": why }), close: true }
}

/// The name a viewer gives itself, made safe to show.
fn clean_name(s: &str) -> String {
    let n: String = s.chars().filter(|c| !c.is_control()).take(40).collect();
    let n = n.trim().to_string();
    if n.is_empty() { "?".into() } else { n }
}

impl Gate {
    /// Is this address locked out? (Its count starts again once the time is over.)
    fn locked_out(&mut self, source: &str) -> bool {
        let Some(s) = self.strikes.get_mut(source) else { return false };
        match s.until {
            Some(t) if Instant::now() < t => true,
            Some(_) => {
                self.strikes.remove(source);
                false
            }
            None => false,
        }
    }

    /// Some address is locked out right now (the window says that wrong codes were tried).
    pub fn locked(&mut self) -> bool {
        let now = Instant::now();
        self.strikes.retain(|_, s| s.until.is_none_or(|t| now < t));
        self.strikes.values().any(|s| s.until.is_some())
    }

    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    pub fn failures(&self) -> u32 {
        self.strikes.values().map(|s| s.count).sum()
    }

    /// Forgets the oldest viewer that said hello and was not finished (of one address, or of all); its tag.
    fn drop_oldest(&mut self, source: Option<&str>) -> Option<String> {
        let k = self
            .pending
            .iter()
            .filter(|(_, p)| p.asked.is_none() && source.is_none_or(|s| p.source == s))
            .min_by_key(|(_, p)| p.since)
            .map(|(k, _)| k.clone())?;
        self.pending.remove(&k);
        Some(k)
    }

    fn strike(&mut self, source: &str) -> bool {
        if self.strikes.len() > 10_000 {
            // never grows without end: the oldest counts go (a lock in force stays)
            self.strikes.retain(|_, s| s.until.is_some());
        }
        let s = self.strikes.entry(source.to_string()).or_default();
        s.count += 1;
        if s.count >= MAX_FAILURES {
            s.until = Some(Instant::now() + LOCK);
            return true;
        }
        false
    }

    /// A message of viewer `from`, which the relay says comes from `source` ("" if it does not say).
    pub fn on_message(&mut self, from: &str, source: &str, m: &Value, sec: &Secrets) -> Vec<Action> {
        // forget viewers that never finished (a minute is plenty; the person at the PC has 60 s to answer)
        self.pending.retain(|_, p| p.since.elapsed() < Duration::from_secs(120));
        match m["t"].as_str() {
            Some("hello") => {
                if self.busy {
                    return vec![refuse(from, "busy")];
                }
                if self.locked_out(source) {
                    return vec![refuse(from, "locked")];
                }
                let nv = m["nv"].as_str().unwrap_or("").to_string();
                if nv.len() < 16 || nv.len() > 64 {
                    return vec![refuse(from, "wrong")];
                }
                // hellos left unfinished never shut the others out: one address keeps its latest ones only, and
                // when the list is full the oldest goes (never one the person at the PC is being asked about)
                let mut dropped = Vec::new();
                if !source.is_empty() && self.pending.values().filter(|p| p.asked.is_none() && p.source == source).count() >= PER_SOURCE {
                    dropped.extend(self.drop_oldest(Some(source)));
                }
                if self.pending.len() >= MAX_PENDING {
                    match self.drop_oldest(None) {
                        Some(k) => dropped.push(k),
                        None => return vec![refuse(from, "busy")],
                    }
                }
                let nh = crypto::hex(&crypto::random(16));
                let mut modes = vec!["code"];
                // a salt is always sent, so a viewer cannot tell from it whether a password exists
                let salt = match sec.password {
                    Some((salt, _)) => {
                        modes.push("password");
                        salt.to_string()
                    }
                    None => crypto::hex(&crypto::sign(sec.id.as_bytes(), "salt").as_bytes()[..16]),
                };
                self.pending.insert(
                    from.into(),
                    Pending {
                        source: source.to_string(),
                        name: clean_name(m["name"].as_str().unwrap_or("")),
                        nv,
                        nh: nh.clone(),
                        asked: None,
                        since: Instant::now(),
                    },
                );
                let mut out = vec![Action::Send { to: from.into(), m: json!({ "t": "challenge", "nh": nh, "salt": salt, "modes": modes }), close: false }];
                out.extend(dropped.iter().map(|k| refuse(k, "busy")));
                out
            }
            Some("offer") => {
                let Some((nh, nv, name, asked, source)) =
                    self.pending.get(from).map(|p| (p.nh.clone(), p.nv.clone(), p.name.clone(), p.asked.is_some(), p.source.clone()))
                else {
                    return vec![refuse(from, "wrong")];
                };
                if asked {
                    return vec![];
                }
                if self.busy {
                    self.pending.remove(from);
                    return vec![refuse(from, "busy")];
                }
                if self.locked_out(&source) {
                    self.pending.remove(from);
                    return vec![refuse(from, "locked")];
                }
                let sdp = m["sdp"].as_str().unwrap_or("");
                let text = format!("offer\n{nh}\n{nv}\n{sdp}");
                // the offer is signed as the code or the password, and, for a secret that could be either, also the
                // other way ("alt"): whichever is right counts, and a wrong try counts once
                let tries = [(m["mode"].as_str(), m["mac"].as_str()), (m["alt"]["mode"].as_str(), m["alt"]["mac"].as_str())];
                let found = tries.iter().find_map(|&(mode, mac)| {
                    let (mode, key) = match mode {
                        Some("password") => (Mode::Password, sec.password?.1.to_vec()),
                        Some("code") | None => (Mode::Code, crypto::code_key(sec.id, sec.code).to_vec()),
                        Some(_) => return None,
                    };
                    crypto::verify(&key, &text, mac?).then_some((mode, key))
                });
                let Some((mode, key)) = found.filter(|_| !sdp.is_empty() && sdp.len() <= 20_000) else {
                    self.pending.remove(from);
                    if sec.password.is_none() && m["mode"] == "password" && m["alt"].is_null() {
                        // asked for a password this PC does not have: not a guess
                        return vec![refuse(from, "wrong")];
                    }
                    let locked = self.strike(&source);
                    return vec![refuse(from, if locked { "locked" } else { "wrong" })];
                };
                self.strikes.remove(&source);
                let ready = Ready { from: from.into(), name: name.clone(), sdp: sdp.into(), key, nv, nh, mode };
                if mode == Mode::Password {
                    self.pending.remove(from);
                    self.busy = true;
                    return vec![Action::Start(ready)];
                }
                if let Some(p) = self.pending.get_mut(from) {
                    p.asked = Some(ready);
                    p.since = Instant::now();
                }
                vec![Action::Send { to: from.into(), m: json!({ "t": "wait" }), close: false }, Action::Ask { from: from.into(), name }]
            }
            Some("bye") => {
                self.pending.remove(from);
                vec![]
            }
            _ => vec![],
        }
    }

    /// The person at the PC said yes.
    pub fn accept(&mut self, from: &str) -> Vec<Action> {
        match self.pending.remove(from).and_then(|p| p.asked) {
            Some(r) if !self.busy => {
                self.busy = true;
                vec![Action::Start(r)]
            }
            Some(_) => vec![refuse(from, "busy")],
            None => vec![],
        }
    }

    /// The person at the PC said no (or did not answer).
    pub fn deny(&mut self, from: &str) -> Vec<Action> {
        match self.pending.remove(from) {
            Some(_) => vec![refuse(from, "denied")],
            None => vec![],
        }
    }

    /// The viewer left the relay before the end.
    pub fn gone(&mut self, from: &str) -> bool {
        self.pending.remove(from).is_some_and(|p| p.asked.is_some())
    }
}

/// The answer to send, signed with the session key.
pub fn answer(r: &Ready, sdp: &str) -> Value {
    json!({ "t": "answer", "sdp": sdp, "mac": crypto::sign(&r.key, &format!("answer\n{}\n{}\n{}", r.nv, r.nh, sdp)) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NV: &str = "00112233445566778899aabbccddeeff";

    fn hello_from(g: &mut Gate, from: &str, source: &str, sec: &Secrets) -> Result<String, String> {
        let a = g.on_message(from, source, &json!({ "t": "hello", "name": "Phone", "nv": NV }), sec);
        match &a[0] {
            Action::Send { m, .. } if m["t"] == "challenge" => Ok(m["nh"].as_str().unwrap().to_string()),
            Action::Send { m, .. } => Err(m["why"].as_str().unwrap_or("").to_string()),
            other => panic!("{other:?}"),
        }
    }

    fn hello(g: &mut Gate, from: &str, sec: &Secrets) -> String {
        hello_from(g, from, "", sec).unwrap()
    }

    fn offer(key: &[u8], nh: &str, mode: &str) -> Value {
        let sdp = "v=0\r\n";
        json!({ "t": "offer", "mode": mode, "sdp": sdp, "mac": crypto::sign(key, &format!("offer\n{nh}\n{NV}\n{sdp}")) })
    }

    /// The whole try of one viewer: hello then offer. "start", "ask", or the reason it was refused.
    fn attempt(g: &mut Gate, from: &str, source: &str, key: &[u8], mode: &str, sec: &Secrets) -> String {
        let nh = match hello_from(g, from, source, sec) {
            Ok(nh) => nh,
            Err(why) => return why,
        };
        match g.on_message(from, source, &offer(key, &nh, mode), sec).as_slice() {
            [Action::Start(_)] => "start".into(),
            [_, Action::Ask { .. }] => "ask".into(),
            [Action::Send { m, .. }] => m["why"].as_str().unwrap_or("").into(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn code_needs_a_yes() {
        let sec = Secrets { id: "123456789", code: "abcdefgh", password: None };
        let mut g = Gate::default();
        let nh = hello(&mut g, "c-1", &sec);
        let a = g.on_message("c-1", "", &offer(&crypto::code_key("123456789", "abcdefgh"), &nh, "code"), &sec);
        assert!(matches!(&a[1], Action::Ask { name, .. } if name == "Phone"));
        assert!(!g.busy);
        let a = g.accept("c-1");
        assert!(matches!(&a[0], Action::Start(r) if r.mode == Mode::Code));
        assert!(g.busy);
        // a second viewer is told the PC is busy
        let a = g.on_message("c-2", "", &json!({ "t": "hello", "nv": NV }), &sec);
        assert!(matches!(&a[0], Action::Send { m, close: true, .. } if m["why"] == "busy"));
    }

    /// A stranger who knows the ID says hello again and again and never sends an offer: the owner still gets in.
    #[test]
    fn unfinished_hellos_do_not_shut_the_owner_out() {
        let key = crypto::password_key("hunter22", b"salt-salt-salt-1");
        let sec = Secrets { id: "123456789", code: "abcdefgh", password: Some(("73616c74", &key)) };
        let mut g = Gate::default();
        for i in 0..10 {
            assert!(hello_from(&mut g, &format!("c-s{i}"), "198.51.100.7", &sec).is_ok());
        }
        assert!(g.pending.len() <= PER_SOURCE, "one address keeps its latest hellos only: {}", g.pending.len());
        // the same from four addresses: the list stays open
        for a in 0..4 {
            for i in 0..3 {
                let _ = hello_from(&mut g, &format!("c-{a}-{i}"), &format!("198.51.100.{}", 10 + a), &sec);
            }
        }
        assert_eq!(attempt(&mut g, "c-owner", "203.0.113.20", &key, "password", &sec), "start");
        // a viewer whose hello was dropped is told so (it is not a wrong code)
        let mut g = Gate::default();
        hello_from(&mut g, "c-a", "198.51.100.7", &sec).unwrap();
        hello_from(&mut g, "c-b", "198.51.100.7", &sec).unwrap();
        let a = g.on_message("c-c", "198.51.100.7", &json!({ "t": "hello", "name": "x", "nv": NV }), &sec);
        assert!(matches!(&a[0], Action::Send { m, .. } if m["t"] == "challenge"));
        assert!(matches!(&a[1], Action::Send { to, m, close: true } if to == "c-a" && m["why"] == "busy"), "{a:?}");
        assert_eq!(g.failures(), 0, "no strike for it");
    }

    /// A viewer waiting for the person at the PC is never dropped to make room.
    #[test]
    fn a_viewer_being_asked_about_stays() {
        let sec = Secrets { id: "123456789", code: "abcdefgh", password: None };
        let mut g = Gate::default();
        assert_eq!(attempt(&mut g, "c-asked", "203.0.113.20", &crypto::code_key("123456789", "abcdefgh"), "code", &sec), "ask");
        for i in 0..20 {
            let _ = hello_from(&mut g, &format!("c-{i}"), &format!("198.51.100.{i}"), &sec);
        }
        assert!(matches!(&g.accept("c-asked")[0], Action::Start(_)));
    }

    #[test]
    fn password_goes_through() {
        let key = crypto::password_key("hunter22", b"salt-salt-salt-1");
        let sec = Secrets { id: "123456789", code: "abcdefgh", password: Some(("73616c74", &key)) };
        let mut g = Gate::default();
        let nh = hello(&mut g, "c-1", &sec);
        let a = g.on_message("c-1", "", &offer(&key, &nh, "password"), &sec);
        assert!(matches!(&a[0], Action::Start(r) if r.mode == Mode::Password));
    }

    #[test]
    fn wrong_codes_lock_out_their_address_only() {
        let key = crypto::password_key("hunter22", b"salt-salt-salt-1");
        let sec = Secrets { id: "123456789", code: "abcdefgh", password: Some(("73616c74", &key)) };
        let bad = crypto::code_key("123456789", "zzzzzzzz");
        let mut g = Gate::default();
        // a stranger who knows the ID tries wrong codes from one address
        for i in 0..MAX_FAILURES {
            let why = attempt(&mut g, &format!("c-{i}"), "198.51.100.7", &bad, "code", &sec);
            assert_eq!(why, if i + 1 == MAX_FAILURES { "locked" } else { "wrong" }, "{i}");
        }
        assert_eq!(attempt(&mut g, "c-x", "198.51.100.7", &key, "password", &sec), "locked", "locked out, even with the right password");
        assert!(g.locked());
        // the owner, from another address, comes in with the password, and with the code
        assert_eq!(attempt(&mut g, "c-owner", "203.0.113.20", &key, "password", &sec), "start");
        g.busy = false;
        assert_eq!(attempt(&mut g, "c-owner2", "2001:db8:1:2::/64", &crypto::code_key("123456789", "abcdefgh"), "code", &sec), "ask");
        // the owner's own slips count apart, and a success wipes them
        g.pending.clear();
        for _ in 0..MAX_FAILURES - 1 {
            assert_eq!(attempt(&mut g, "c-o", "203.0.113.20", &bad, "code", &sec), "wrong");
        }
        assert_eq!(attempt(&mut g, "c-o", "203.0.113.20", &key, "password", &sec), "start");
        g.busy = false;
        assert_eq!(attempt(&mut g, "c-o", "203.0.113.20", &bad, "code", &sec), "wrong");
        // after the 5 minutes, the stranger may try again
        g.strikes.get_mut("198.51.100.7").unwrap().until = Some(Instant::now() - Duration::from_secs(1));
        assert_eq!(attempt(&mut g, "c-y", "198.51.100.7", &bad, "code", &sec), "wrong");
    }

    #[test]
    fn without_addresses_from_the_relay_one_count_for_all_as_before() {
        let sec = Secrets { id: "123456789", code: "abcdefgh", password: None };
        let bad = crypto::code_key("123456789", "zzzzzzzz");
        let mut g = Gate::default();
        for i in 0..MAX_FAILURES {
            let why = attempt(&mut g, &format!("c-{i}"), "", &bad, "code", &sec);
            assert_eq!(why, if i + 1 == MAX_FAILURES { "locked" } else { "wrong" }, "{i}");
        }
        let a = g.on_message("c-x", "", &json!({ "t": "hello", "nv": NV }), &sec);
        assert!(matches!(&a[0], Action::Send { m, .. } if m["why"] == "locked"));
    }

    #[test]
    fn a_password_that_looks_like_a_code_works() {
        // "monchat1": 8 small letters and digits, as a code is; the page signs it both ways in one offer
        let key = crypto::password_key("monchat1", b"salt-salt-salt-1");
        let sec = Secrets { id: "123456789", code: "abcdefgh", password: Some(("73616c74", &key)) };
        let mut g = Gate::default();
        let nh = hello(&mut g, "c-1", &sec);
        let text = format!("offer\n{nh}\n{NV}\nv=0\r\n");
        let m = json!({ "t": "offer", "mode": "code", "sdp": "v=0\r\n", "mac": crypto::sign(&crypto::code_key("123456789", "monchat1"), &text),
                        "alt": { "mode": "password", "mac": crypto::sign(&key, &text) } });
        let a = g.on_message("c-1", "", &m, &sec);
        assert!(matches!(&a[0], Action::Start(r) if r.mode == Mode::Password && r.key == key), "{a:?}");
        // the answer is signed with the key that was right
        let Action::Start(r) = &a[0] else { unreachable!() };
        assert!(crypto::verify(&key, &format!("answer\n{NV}\n{nh}\nSDP"), answer(r, "SDP")["mac"].as_str().unwrap()));
        // the same secret when it is the code
        let sec2 = Secrets { id: "123456789", code: "monchat1", password: Some(("73616c74", &key)) };
        let mut g = Gate::default();
        let nh = hello(&mut g, "c-2", &sec2);
        let text = format!("offer\n{nh}\n{NV}\nv=0\r\n");
        let other = crypto::password_key("something-else", b"salt-salt-salt-1");
        let m = json!({ "t": "offer", "mode": "code", "sdp": "v=0\r\n", "mac": crypto::sign(&crypto::code_key("123456789", "monchat1"), &text),
                        "alt": { "mode": "password", "mac": crypto::sign(&other, &text) } });
        assert!(matches!(&g.on_message("c-2", "", &m, &sec2)[1], Action::Ask { .. }));
        // both wrong: one failure, not two
        let mut g = Gate::default();
        let nh = hello(&mut g, "c-3", &sec);
        let text = format!("offer\n{nh}\n{NV}\nv=0\r\n");
        let m = json!({ "t": "offer", "mode": "code", "sdp": "v=0\r\n", "mac": crypto::sign(&[9; 32], &text), "alt": { "mode": "password", "mac": crypto::sign(&[8; 32], &text) } });
        assert!(matches!(&g.on_message("c-3", "", &m, &sec)[0], Action::Send { m, .. } if m["why"] == "wrong"));
        assert_eq!(g.failures(), 1);
    }

    #[test]
    fn password_mode_without_password_is_wrong() {
        let sec = Secrets { id: "123456789", code: "abcdefgh", password: None };
        let mut g = Gate::default();
        let nh = hello(&mut g, "c-1", &sec);
        let a = g.on_message("c-1", "", &offer(b"whatever", &nh, "password"), &sec);
        assert!(matches!(&a[0], Action::Send { m, .. } if m["why"] == "wrong"));
    }

    #[test]
    fn deny_and_answer_signature() {
        let sec = Secrets { id: "123456789", code: "abcdefgh", password: None };
        let mut g = Gate::default();
        let nh = hello(&mut g, "c-1", &sec);
        g.on_message("c-1", "", &offer(&crypto::code_key("123456789", "abcdefgh"), &nh, "code"), &sec);
        assert!(matches!(&g.deny("c-1")[0], Action::Send { m, .. } if m["why"] == "denied"));
        let r = Ready { from: "c".into(), name: "n".into(), sdp: String::new(), key: vec![1; 32], nv: "a".into(), nh: "b".into(), mode: Mode::Code };
        let v = answer(&r, "SDP");
        assert!(crypto::verify(&[1; 32], "answer\na\nb\nSDP", v["mac"].as_str().unwrap()));
    }
}
