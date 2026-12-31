//! The calls of the account (`services/account/PROTOCOL.md`): signing in, the devices, the batches. The app gives the way
//! to ask; tokens are in headers only, never in an address.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// How the app asks: never redirected, a time limit, `Err` when there is no answer. `headers`: "Name: value".
pub trait Net {
    fn ask(&self, method: &str, url: &str, headers: &[String], body: Option<&[u8]>) -> Result<(u16, Vec<u8>), String>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fail {
    /// Signed out: from another device, or the account is gone. Nothing is removed here.
    SignedOut,
    /// The account holds as much as it can.
    Full,
    /// Too many batches: they are to be packed first.
    PackFirst,
    /// No network, too many tries, or the server is down or full: later.
    Later(String),
    /// An answer that says no, with its code.
    No(String),
}

/// Whether the project offers the sign-in (Google, the only one).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Offers {
    pub google: bool,
}

/// A sign-in. Secret: the app keeps it sealed by Windows.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub user: String,
    pub email: String,
    /// The first name, when it was given.
    pub name: String,
    pub access: String,
    pub refresh: String,
    /// Seconds since 1970.
    pub until: u64,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Session(..)")
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub id: String,
    pub label: String,
    pub kind: String,
    /// Days, "2026-12-29".
    pub made: String,
    pub used: String,
    pub here: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub seq: u64,
    pub sealed: bool,
    pub body: Vec<u8>,
}

/// What came after a number, whole.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Read {
    pub seq: u64,
    pub parts: Vec<Part>,
    pub rows: u64,
    /// The oldest batch: its number, its bytes.
    pub first: (u64, u64),
    pub rest: u64,
}

/// Where the batches are kept.
pub trait Remote {
    fn read(&mut self, since: u64) -> Result<Read, Fail>;
    /// (the last number before it, its own)
    fn push(&mut self, body: &[u8]) -> Result<(u64, u64), Fail>;
    fn pack(&mut self, low: u64, high: u64, bodies: &[Vec<u8>]) -> Result<bool, Fail>;
}

pub fn b64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = c.iter().fold(0u32, |n, x| n << 8 | *x as u32) << (8 * (3 - c.len()));
        for i in 0..4 {
            s.push(if i <= c.len() { A[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    s
}

pub fn unb64(s: &str) -> Option<Vec<u8>> {
    let s = s.trim_end_matches('=').as_bytes();
    let mut out = Vec::with_capacity(s.len() / 4 * 3 + 2);
    for c in s.chunks(4) {
        let mut n = 0u32;
        for x in c {
            let v = match x {
                b'A'..=b'Z' => x - b'A',
                b'a'..=b'z' => x - b'a' + 26,
                b'0'..=b'9' => x - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return None,
            };
            n = n << 6 | v as u32;
        }
        n <<= 6 * (4 - c.len());
        out.extend_from_slice(
            &n.to_be_bytes()[1..][..match c.len() {
                4 => 3,
                3 => 2,
                2 => 1,
                _ => return None,
            }],
        );
    }
    Some(out)
}

pub fn b64url(b: &[u8]) -> String {
    b64(b).trim_end_matches('=').replace('+', "-").replace('/', "_")
}

pub fn challenge(verifier: &str) -> String {
    b64url(&Sha256::digest(verifier.as_bytes()))
}

fn escape(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

pub struct Client<N: Net> {
    pub url: String,
    key: String,
    /// What the app's data is called ("music").
    app: String,
    net: N,
    pub session: Option<Session>,
    /// Called with a new session before it is used: its refresh token serves once.
    keep: Box<dyn FnMut(&Session) + Send>,
    now: fn() -> u64,
}

fn secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl<N: Net> Client<N> {
    pub fn new(url: &str, key: &str, app: &str, net: N, session: Option<Session>, keep: Box<dyn FnMut(&Session) + Send>) -> Self {
        Client { url: url.trim_end_matches('/').into(), key: key.into(), app: app.into(), net, session, keep, now: secs }
    }

    fn send(&self, method: &str, path: &str, bearer: Option<&str>, body: Option<Value>) -> Result<Value, Fail> {
        let mut heads = vec![format!("apikey: {}", self.key), "Accept: application/json".into()];
        if let Some(b) = bearer {
            heads.push(format!("Authorization: Bearer {b}"));
        }
        let body = body.map(|b| b.to_string().into_bytes());
        if body.is_some() {
            heads.push("Content-Type: application/json".into());
        }
        let (status, b) = self.net.ask(method, &format!("{}{path}", self.url), &heads, body.as_deref()).map_err(Fail::Later)?;
        let v: Value = serde_json::from_slice(&b).unwrap_or_default();
        if (200..300).contains(&status) {
            // (a page put in the way by a hotel or a proxy is not an answer)
            return if v.is_null() && !b.is_empty() { Err(Fail::Later("not an answer of the server".into())) } else { Ok(v) };
        }
        let code = v["error_code"].as_str().or_else(|| v["code"].as_str()).unwrap_or("").to_string();
        Err(match (status, code.as_str()) {
            (_, "PT413") => Fail::Full,
            (_, "PT409") => Fail::PackFirst,
            (_, "PT401") => Fail::SignedOut,
            (401 | 403, _) if bearer.is_some() => Fail::SignedOut,
            (408 | 429 | 500..=599, _) => Fail::Later(format!("HTTP {status}")),
            // (a page of a proxy, a project that is asleep)
            (_, "") => Fail::Later(format!("HTTP {status}")),
            _ => Fail::No(code),
        })
    }

    pub fn offers(&self) -> Result<Offers, Fail> {
        let v = self.send("GET", "/auth/v1/settings", None, None)?;
        Ok(Offers { google: v["external"]["google"].as_bool().unwrap_or(false) })
    }

    /// The page to open in the person's own browser. `back`: the address of this PC that waits.
    pub fn sign_in_page(&self, back: &str, challenge: &str) -> String {
        format!(
            "{}/auth/v1/authorize?provider=google&redirect_to={}&code_challenge={challenge}&code_challenge_method=s256&prompt=select_account",
            self.url,
            escape(back)
        )
    }

    fn take(&mut self, v: &Value) -> Result<(), Fail> {
        let s = |v: &Value| v.as_str().unwrap_or("").to_string();
        let old = self.session.take().unwrap_or_default();
        let u = &v["user"];
        let full = [&u["user_metadata"]["given_name"], &u["user_metadata"]["full_name"], &u["user_metadata"]["name"]].into_iter().find_map(Value::as_str);
        let name: String = full.unwrap_or("").split_whitespace().next().unwrap_or("").chars().filter(|c| !c.is_control()).take(40).collect();
        let new = Session {
            user: s(&u["id"]),
            email: s(&u["email"]).chars().filter(|c| !c.is_control()).take(320).collect(),
            name: if name.is_empty() && old.user == s(&u["id"]) { old.name.clone() } else { name },
            access: s(&v["access_token"]),
            refresh: s(&v["refresh_token"]),
            until: (self.now)() + v["expires_in"].as_u64().unwrap_or(0).min(86_400),
        };
        // (they go in a header)
        let plain = |t: &str| !t.is_empty() && t.len() < 16_384 && t.bytes().all(|b| b.is_ascii_graphic());
        if new.user.is_empty() || !plain(&new.access) || !plain(&new.refresh) {
            self.session = Some(old).filter(|o| !o.user.is_empty());
            return Err(Fail::Later("not an answer of the server".into()));
        }
        (self.keep)(&new);
        self.session = Some(new);
        Ok(())
    }

    pub fn exchange(&mut self, code: &str, verifier: &str) -> Result<(), Fail> {
        let v = self.send("POST", "/auth/v1/token?grant_type=pkce", None, Some(json!({"auth_code": code, "code_verifier": verifier})))?;
        self.take(&v)
    }

    fn refresh(&mut self) -> Result<(), Fail> {
        let Some(s) = &self.session else { return Err(Fail::SignedOut) };
        match self.send("POST", "/auth/v1/token?grant_type=refresh_token", None, Some(json!({"refresh_token": s.refresh}))) {
            Ok(v) => self.take(&v),
            // (refused for good, whatever the reason is called)
            Err(Fail::No(_) | Fail::SignedOut) => Err(Fail::SignedOut),
            Err(e) => Err(e),
        }
    }

    /// A call of the person who is signed in; a token that ended is renewed once.
    fn call(&mut self, method: &str, path: &str, body: Option<Value>) -> Result<Value, Fail> {
        if self.session.as_ref().ok_or(Fail::SignedOut)?.until < (self.now)() + 60 {
            self.refresh()?;
        }
        let access = |c: &Self| c.session.as_ref().map(|s| s.access.clone());
        let first = access(self);
        match self.send(method, path, first.as_deref(), body.clone()) {
            Err(Fail::SignedOut) => {
                self.refresh()?;
                self.send(method, path, access(self).as_deref(), body)
            }
            r => r,
        }
    }

    fn rpc(&mut self, name: &str, body: Value) -> Result<Value, Fail> {
        self.call("POST", &format!("/rest/v1/rpc/{name}"), Some(body))
    }

    pub fn hello(&mut self, label: &str) -> Result<(), Fail> {
        let label: String = label.chars().filter(|c| !c.is_control()).take(60).collect();
        self.rpc("plume_hello", json!({"label": label, "kind": "pc"})).map(|_| ())
    }

    pub fn devices(&mut self) -> Result<Vec<Device>, Fail> {
        let v = self.rpc("plume_devices", json!({}))?;
        let s = |v: &Value| v.as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(80).collect::<String>();
        Ok(v.as_array()
            .into_iter()
            .flatten()
            .take(200)
            .map(|d| Device {
                id: s(&d["id"]),
                label: s(&d["label"]),
                kind: s(&d["kind"]),
                made: s(&d["made"]),
                used: s(&d["used"]),
                here: d["here"] == json!(true),
            })
            .collect())
    }

    pub fn sign_out_device(&mut self, id: &str) -> Result<(), Fail> {
        self.rpc("plume_sign_out", json!({"device": id})).map(|_| ())
    }

    pub fn sign_out_others(&mut self) -> Result<(), Fail> {
        self.call("POST", "/auth/v1/logout?scope=others", None).map(|_| ())
    }

    /// Signs out here, whatever the server answers.
    pub fn sign_out(&mut self) {
        if self.session.is_some() {
            let _ = self.call("POST", "/auth/v1/logout?scope=local", None);
        }
        self.session = None;
    }

    /// The account and everything in it, for good.
    pub fn delete(&mut self) -> Result<(), Fail> {
        let v = self.call("POST", "/functions/v1/delete-account", Some(json!({"confirm": "delete"})))?;
        if v["deleted"] != json!(true) {
            return Err(Fail::Later("not deleted".into()));
        }
        self.session = None;
        Ok(())
    }
}

impl<N: Net> Remote for Client<N> {
    fn read(&mut self, since: u64) -> Result<Read, Fail> {
        let mut out = Read::default();
        let mut after = (0, -1);
        // (400 rows of an account at most: a server that never ends is not followed)
        for _ in 0..500 {
            let v = self.rpc("plume_read", json!({"app": self.app, "since": since, "after_seq": after.0, "after_part": after.1}))?;
            let n = |v: &Value| v.as_u64().unwrap_or(0);
            (out.seq, out.rows, out.first, out.rest) = (n(&v["seq"]), n(&v["rows"]), (n(&v["first"][0]), n(&v["first"][1])), n(&v["rest"]));
            for p in v["parts"].as_array().into_iter().flatten() {
                let body = p[3].as_str().and_then(unb64).ok_or_else(|| Fail::Later("not an answer of the server".into()))?;
                out.parts.push(Part { seq: n(&p[0]), sealed: p[4] == json!(true), body });
            }
            if out.parts.iter().map(|p| p.body.len()).sum::<usize>() > 8 << 20 {
                break;
            }
            match (v["next"][0].as_i64(), v["next"][1].as_i64()) {
                (Some(s), Some(p)) if (s, p) > after => after = (s, p),
                _ => return Ok(out),
            }
        }
        Err(Fail::Later("an answer without end".into()))
    }

    fn push(&mut self, body: &[u8]) -> Result<(u64, u64), Fail> {
        let v = self.rpc("plume_push", json!({"app": self.app, "body": b64(body)}))?;
        v["was"].as_u64().zip(v["seq"].as_u64()).ok_or_else(|| Fail::Later("not an answer of the server".into()))
    }

    fn pack(&mut self, low: u64, high: u64, bodies: &[Vec<u8>]) -> Result<bool, Fail> {
        let bodies: Vec<String> = bodies.iter().map(|b| b64(b)).collect();
        Ok(self.rpc("plume_pack", json!({"app": self.app, "low": low, "high": high, "bodies": bodies}))?["packed"] == json!(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_both_ways() {
        for n in 0..70usize {
            let b: Vec<u8> = (0..n).map(|i| (i * 37 + n) as u8).collect();
            assert_eq!(unb64(&b64(&b)).unwrap(), b);
        }
        assert_eq!((b64(b"Plume"), b64(b"ab")), ("UGx1bWU=".into(), "YWI=".into()));
        assert!(unb64("a b").is_none() && unb64("abcde").is_none());
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn a_session_is_never_written_in_a_log() {
        let s = Session { access: "secret".into(), refresh: "secret".into(), ..Default::default() };
        assert_eq!(format!("{s:?}"), "Session(..)");
    }
}
