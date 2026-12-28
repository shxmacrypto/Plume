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
/// Wrong tries in an hour, all addresses together, after which the permanent password no longer opens a session by
/// itself: the person at the PC is asked, as with a code, until they say yes to one or the hour is over.
pub const PW_BUDGET: usize = 20;
pub const GUARD_SECS: u64 = 3600;
/// A device whose link was cut (a phone that changed network or slept) may come back by itself for this long.
pub const BACK_FOR: Duration = Duration::from_secs(180);

pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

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
    /// The viewer proved it knows the secret before its offer (the relay may then give it TURN servers).
    proven: bool,
    /// It says it is the device whose link was cut: only its ticket is accepted.
    back: bool,
    since: Instant,
}

/// What lets the device of the session come back after a cut. Its key is random, given to that device over the
/// encrypted link itself (the relay never sees it), and dies with the session: Disconnect on either side ends it.
struct Ticket {
    key: Vec<u8>,
    name: String,
    mode: Mode,
    /// None: the session is still on.
    until: Option<Instant>,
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
    /// The viewer proved it knows the secret: tell it to go on with its offer, and ask the relay to give it its
    /// TURN servers with that message.
    Go { to: String },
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
    /// Wrong tries of the last hour, all addresses together, while the PC has a password.
    misses: Vec<Instant>,
    /// Until when the password needs the person at the PC to accept (on a clock that only goes forward: the PC's own
    /// may be set ahead, then back). viewer.json keeps it for the next start, see `guard_until`.
    guard: Option<Instant>,
    ticket: Option<Ticket>,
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

    /// The password needs the person at the PC to accept now.
    pub fn guarded(&self) -> bool {
        self.guard.is_some_and(|t| Instant::now() < t)
    }

    /// The end of the guard in Unix seconds, for viewer.json (0: none).
    pub fn guard_until(&self) -> u64 {
        match self.guard.map(|t| t.saturating_duration_since(Instant::now()).as_secs()) {
            Some(left) if left > 0 => now_secs() + left,
            _ => 0,
        }
    }

    /// The guard as viewer.json kept it: never longer than it can last (the clock may have been wrong when it was
    /// written).
    pub fn restore_guard(&mut self, until: u64) {
        let left = until.saturating_sub(now_secs()).min(GUARD_SECS);
        self.guard = (left > 0).then(|| Instant::now() + Duration::from_secs(left));
    }

    // ───────────── coming back after a cut ─────────────

    /// A session is linked: the ticket to give its device.
    pub fn new_ticket(&mut self, name: &str, mode: Mode) -> String {
        let key = crypto::random(32);
        let text = crypto::hex(&key);
        self.ticket = Some(Ticket { key, name: name.to_string(), mode, until: None });
        text
    }

    /// The link of the session was cut, nobody ended it: its device has `BACK_FOR` to come back.
    pub fn cut(&mut self) {
        if let Some(t) = &mut self.ticket {
            t.until.get_or_insert_with(|| Instant::now() + BACK_FOR);
        }
    }

    /// The session was ended by someone (or refused to come back): its ticket is worth nothing any more.
    pub fn forget_ticket(&mut self) {
        self.ticket = None;
    }

    /// The permanent password was changed or removed: a device that came in with the old one needs the new one to come
    /// back.
    pub fn password_changed(&mut self) {
        self.ticket.take_if(|t| t.mode == Mode::Password);
    }

    fn ticket(&self) -> Option<&Ticket> {
        self.ticket.as_ref().filter(|t| t.until.is_none_or(|u| Instant::now() < u))
    }

    /// The device that was cut and may come back: its name, and for how long.
    pub fn away(&self) -> Option<(&str, Duration)> {
        let t = self.ticket()?;
        Some((&t.name, t.until?.saturating_duration_since(Instant::now())))
    }

    /// A wrong try while the PC has a password: counted for all addresses together.
    fn miss(&mut self) {
        let now = Instant::now();
        self.misses.retain(|t| now.duration_since(*t).as_secs() < GUARD_SECS);
        self.misses.push(now);
        if self.misses.len() >= PW_BUDGET {
            self.guard = Some(now + Duration::from_secs(GUARD_SECS));
            self.misses.clear();
        }
    }

    /// The signature of `text` with the key of the mode the viewer says (or its `alt`): the mode and the key that
    /// verify. Whichever is right counts.
    fn verify(&self, back: bool, m: &Value, text: &str, sec: &Secrets) -> Option<(Mode, Vec<u8>)> {
        if back {
            let t = self.ticket()?;
            return (m["mode"].as_str() == Some("back") && crypto::verify(&t.key, text, m["mac"].as_str()?)).then(|| (t.mode, t.key.clone()));
        }
        let tries = [(m["mode"].as_str(), m["mac"].as_str()), (m["alt"]["mode"].as_str(), m["alt"]["mac"].as_str())];
        tries.iter().find_map(|&(mode, mac)| {
            let (mode, key) = match mode {
                Some("password") => (Mode::Password, sec.password?.1.to_vec()),
                Some("code") | None => (Mode::Code, crypto::code_key(sec.id, sec.code).to_vec()),
                Some(_) => return None,
            };
            crypto::verify(&key, text, mac?).then_some((mode, key))
        })
    }

    /// A wrong try of viewer `from`: its address gets a strike (locked out at the fifth), the password's budget one
    /// miss; the viewer is refused.
    fn wrong(&mut self, from: &str, source: &str, sec: &Secrets) -> Vec<Action> {
        self.pending.remove(from);
        if sec.password.is_some() {
            self.miss();
        }
        let locked = self.strike(source);
        vec![refuse(from, if locked { "locked" } else { "wrong" })]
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
                let back = m["back"].as_bool() == Some(true);
                if back && self.ticket().is_none() {
                    return vec![refuse(from, "ended")];
                }
                // (the device that was cut comes back while its old session still waits for it)
                if self.busy && !back {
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
                // both modes and a salt are always offered, so a viewer cannot tell whether a password exists (a
                // password tried on a PC without one is a wrong try like any other)
                let salt = match sec.password {
                    Some((salt, _)) => salt.to_string(),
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
                        proven: false,
                        back,
                        since: Instant::now(),
                    },
                );
                let mut out = vec![Action::Send {
                    to: from.into(),
                    m: json!({ "t": "challenge", "nh": nh, "salt": salt, "modes": ["code", "password"], "proof": true }),
                    close: false,
                }];
                out.extend(dropped.iter().map(|k| refuse(k, "busy")));
                out
            }
            // the secret proved before the offer: the viewer may then get TURN servers for its link
            Some("proof") => {
                let Some((nh, nv, asked, proven, source, back)) =
                    self.pending.get(from).map(|p| (p.nh.clone(), p.nv.clone(), p.asked.is_some(), p.proven, p.source.clone(), p.back))
                else {
                    return vec![refuse(from, "wrong")];
                };
                if asked || proven {
                    return vec![];
                }
                if self.busy && !back {
                    self.pending.remove(from);
                    return vec![refuse(from, "busy")];
                }
                if self.locked_out(&source) {
                    self.pending.remove(from);
                    return vec![refuse(from, "locked")];
                }
                if self.verify(back, m, &format!("proof\n{nh}\n{nv}"), sec).is_none() {
                    return self.wrong(from, &source, sec);
                }
                self.strikes.remove(&source);
                if let Some(p) = self.pending.get_mut(from) {
                    p.proven = true;
                }
                vec![Action::Go { to: from.into() }]
            }
            Some("offer") => {
                let Some((nh, nv, name, asked, source, back)) =
                    self.pending.get(from).map(|p| (p.nh.clone(), p.nv.clone(), p.name.clone(), p.asked.is_some(), p.source.clone(), p.back))
                else {
                    return vec![refuse(from, "wrong")];
                };
                if asked {
                    return vec![];
                }
                if self.busy && !back {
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
                let Some((mode, key)) = self.verify(back, m, &text, sec).filter(|_| !sdp.is_empty() && sdp.len() <= 20_000) else {
                    return self.wrong(from, &source, sec);
                };
                self.strikes.remove(&source);
                let mut ready = Ready { from: from.into(), name: name.clone(), sdp: sdp.into(), key, nv, nh, mode };
                if back {
                    // the same device, already let in: nobody is asked again, and it keeps the name it was accepted with
                    ready.name = self.ticket().map_or(name, |t| t.name.clone());
                    // the old link is over: its time to come back runs from here, until a new link is made (a new ticket)
                    self.cut();
                    self.pending.remove(from);
                    self.busy = true;
                    return vec![Action::Start(ready)];
                }
                // too many wrong tries this hour: the password, too, waits for the person at the PC
                if mode == Mode::Password && !self.guarded() {
                    self.pending.remove(from);
                    self.busy = true;
                    self.ticket = None;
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
                self.ticket = None;
                if r.mode == Mode::Password {
                    // the owner is back in with the password: it opens by itself again
                    self.guard = None;
                    self.misses.clear();
                }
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

    /// The challenge is the same whether the PC has a password or not: both modes, a salt.
    #[test]
    fn a_viewer_cannot_tell_whether_a_password_exists() {
        let key = crypto::password_key("hunter22", b"salt-salt-salt-1");
        let with = Secrets { id: "123456789", code: "abcdefgh", password: Some(("73616c7473616c7473616c7473616c74", &key)) };
        let without = Secrets { id: "123456789", code: "abcdefgh", password: None };
        let challenge = |sec: &Secrets| {
            let mut g = Gate::default();
            match &g.on_message("c-1", "", &json!({ "t": "hello", "name": "x", "nv": NV }), sec)[0] {
                Action::Send { m, .. } => (m["modes"].clone(), m["salt"].as_str().unwrap().len()),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(challenge(&with), challenge(&without));
        // a password tried on a PC without one counts as a wrong try, as on a PC with one
        let mut g = Gate::default();
        for i in 0..MAX_FAILURES {
            let why = attempt(&mut g, &format!("c-{i}"), "198.51.100.7", &key, "password", &without);
            assert_eq!(why, if i + 1 == MAX_FAILURES { "locked" } else { "wrong" });
        }
    }

    /// The viewer proves the secret before its offer; only then is it told to go on (and the relay gives it TURN
    /// servers). A wrong proof is a wrong try.
    #[test]
    fn proof_before_the_relays_turn_servers() {
        let sec = Secrets { id: "123456789", code: "abcdefgh", password: None };
        let key = crypto::code_key("123456789", "abcdefgh");
        let mut g = Gate::default();
        let nh = hello(&mut g, "c-1", &sec);
        let bad = json!({ "t": "proof", "mode": "code", "mac": crypto::sign(&crypto::code_key("123456789", "zzzzzzzz"), &format!("proof\n{nh}\n{NV}")) });
        assert!(matches!(&g.on_message("c-1", "198.51.100.7", &bad, &sec)[0], Action::Send { m, close: true, .. } if m["why"] == "wrong"));
        assert_eq!(g.failures(), 1);
        let nh = hello(&mut g, "c-2", &sec);
        let good = json!({ "t": "proof", "mode": "code", "mac": crypto::sign(&key, &format!("proof\n{nh}\n{NV}")) });
        assert!(matches!(&g.on_message("c-2", "", &good, &sec)[..], [Action::Go { to }] if to == "c-2"));
        // then the offer, as before
        assert!(matches!(&g.on_message("c-2", "", &offer(&key, &nh, "code"), &sec)[1], Action::Ask { .. }));
    }

    /// Many wrong tries from many addresses: the password no longer opens by itself, the person at the PC is asked.
    /// Once they say yes, or after the hour, it opens by itself again. The owner is never shut out.
    #[test]
    fn many_wrong_tries_make_the_password_ask() {
        let key = crypto::password_key("hunter22", b"salt-salt-salt-1");
        let sec = Secrets { id: "123456789", code: "abcdefgh", password: Some(("73616c74", &key)) };
        let bad = crypto::password_key("guess", b"salt-salt-salt-1");
        let mut g = Gate::default();
        for i in 0..PW_BUDGET {
            assert_eq!(attempt(&mut g, &format!("c-{i}"), &format!("198.51.{}.7", i), &bad, "password", &sec), "wrong");
        }
        assert!(g.guarded());
        assert_eq!(attempt(&mut g, "c-owner", "203.0.113.20", &key, "password", &sec), "ask");
        let a = g.accept("c-owner");
        assert!(matches!(&a[0], Action::Start(r) if r.mode == Mode::Password));
        assert!(!g.guarded(), "said yes: the password opens by itself again");
        g.busy = false;
        assert_eq!(attempt(&mut g, "c-owner2", "203.0.113.20", &key, "password", &sec), "start");
        // the hour over: by itself again
        g.busy = false;
        g.guard = Some(Instant::now() - Duration::from_secs(1));
        assert_eq!(attempt(&mut g, "c-owner3", "203.0.113.20", &key, "password", &sec), "start");
    }

    /// The clock of the PC set a year ahead, then back: the guard lasts an hour at most, and it survives a restart.
    #[test]
    fn a_wrong_clock_does_not_keep_the_guard() {
        let mut g = Gate::default();
        assert_eq!(g.guard_until(), 0);
        g.restore_guard(now_secs() + 365 * 86_400);
        let left = g.guard_until() - now_secs();
        assert!(g.guarded() && (3590..=GUARD_SECS).contains(&left), "{left}");
        g.restore_guard(now_secs() + 60);
        assert!(g.guarded() && g.guard_until() <= now_secs() + 60);
        g.restore_guard(now_secs() - 5);
        assert!(!g.guarded() && g.guard_until() == 0);
    }

    fn come_back(g: &mut Gate, from: &str, key: &[u8], sec: &Secrets) -> String {
        let hi = json!({ "t": "hello", "name": "Someone else", "nv": NV, "back": true });
        let nh = match &g.on_message(from, "203.0.113.20", &hi, sec)[0] {
            Action::Send { m, .. } if m["t"] == "challenge" => m["nh"].as_str().unwrap().to_string(),
            Action::Send { m, .. } => return m["why"].as_str().unwrap().into(),
            other => panic!("{other:?}"),
        };
        match g.on_message(from, "203.0.113.20", &offer(key, &nh, "back"), sec).as_slice() {
            [Action::Start(r)] => format!("start {} {:?}", r.name, r.mode),
            [Action::Send { m, .. }] => m["why"].as_str().unwrap_or("").into(),
            other => panic!("{other:?}"),
        }
    }

    /// The link is cut (the phone changed network): its device comes back with its ticket, without a new yes, even while
    /// the PC still waits for the old link. Nobody else can, and not after Disconnect or the three minutes.
    #[test]
    fn the_device_that_was_cut_comes_back() {
        let sec = Secrets { id: "123456789", code: "abcdefgh", password: None };
        let mut g = Gate::default();
        assert_eq!(come_back(&mut g, "c-0", &[1; 32], &sec), "ended", "no session: nothing to come back to");
        g.busy = true;
        let key = crypto::unhex(&g.new_ticket("Phone", Mode::Code)).unwrap();
        assert_eq!(key.len(), 32);
        assert!(g.away().is_none(), "still on");
        assert_eq!(come_back(&mut g, "c-1", &key, &sec), "start Phone Code", "the PC has not noticed the cut yet");
        // a stranger, or the code: refused while the session is on
        assert_eq!(come_back(&mut g, "c-2", &[7; 32], &sec), "wrong");
        assert_eq!(hello_from(&mut g, "c-3", "203.0.113.9", &sec), Err("busy".into()));
        // the ticket does not open the usual door
        g.busy = false;
        g.cut();
        assert!(g.away().is_some_and(|(n, d)| n == "Phone" && d <= BACK_FOR));
        let nh = hello(&mut g, "c-4", &sec);
        assert!(matches!(&g.on_message("c-4", "", &offer(&key, &nh, "back"), &sec)[0], Action::Send { m, .. } if m["why"] == "wrong"));
        assert_eq!(come_back(&mut g, "c-5", &key, &sec), "start Phone Code");
        // too late
        g.busy = false;
        g.ticket.as_mut().unwrap().until = Some(Instant::now() - Duration::from_secs(1));
        assert_eq!(come_back(&mut g, "c-6", &key, &sec), "ended");
        // ended by someone
        let key = crypto::unhex(&g.new_ticket("Phone", Mode::Password)).unwrap();
        g.forget_ticket();
        assert_eq!(come_back(&mut g, "c-7", &key, &sec), "ended");
        // someone else is let in: the old ticket is dead
        let key2 = crypto::unhex(&g.new_ticket("Phone", Mode::Code)).unwrap();
        g.cut();
        assert_eq!(attempt(&mut g, "c-8", "203.0.113.30", &crypto::code_key("123456789", "abcdefgh"), "code", &sec), "ask");
        assert!(matches!(&g.accept("c-8")[0], Action::Start(_)));
        assert_eq!(come_back(&mut g, "c-9", &key2, &sec), "ended");
    }

    /// A return that never links leaves the device the time it had, not more: only a link that is made starts afresh.
    #[test]
    fn a_return_that_does_not_link_ends_with_its_time() {
        let sec = Secrets { id: "123456789", code: "abcdefgh", password: None };
        let mut g = Gate { busy: true, ..Gate::default() };
        let key = crypto::unhex(&g.new_ticket("Phone", Mode::Code)).unwrap();
        // it is back before the PC noticed the cut, and nothing links
        assert_eq!(come_back(&mut g, "c-1", &key, &sec), "start Phone Code");
        g.busy = false;
        let until = g.ticket.as_ref().unwrap().until.expect("its time is counted from the return");
        assert!(g.away().is_some_and(|(n, d)| n == "Phone" && d <= BACK_FOR));
        // more tries do not give it more time
        assert_eq!(come_back(&mut g, "c-2", &key, &sec), "start Phone Code");
        g.busy = false;
        assert_eq!(g.ticket.as_ref().unwrap().until, Some(until));
        g.ticket.as_mut().unwrap().until = Some(Instant::now() - Duration::from_secs(1));
        assert_eq!(come_back(&mut g, "c-3", &key, &sec), "ended");
        // linked this time: a fresh ticket, without a limit while the session lasts
        let key = crypto::unhex(&g.new_ticket("Phone", Mode::Code)).unwrap();
        assert_eq!(come_back(&mut g, "c-4", &key, &sec), "start Phone Code");
        g.new_ticket("Phone", Mode::Code);
        assert!(g.away().is_none());
    }

    #[test]
    fn another_password_asks_for_it_again() {
        let sec = Secrets { id: "123456789", code: "abcdefgh", password: None };
        let mut g = Gate::default();
        let key = crypto::unhex(&g.new_ticket("Phone", Mode::Password)).unwrap();
        g.password_changed();
        assert_eq!(come_back(&mut g, "c-1", &key, &sec), "ended");
        // a device let in with a code has nothing to do with the password
        let key = crypto::unhex(&g.new_ticket("Phone", Mode::Code)).unwrap();
        g.password_changed();
        assert_eq!(come_back(&mut g, "c-2", &key, &sec), "start Phone Code");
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
