//! The sign-in in the person's own browser (OAuth with PKCE): Plume opens the service's page there, and waits for its
//! answer on this PC alone, at 127.0.0.1. Plume never sees a password. The answer is taken once, only with the secret
//! number given at the start (`state`), and is worth nothing to another program: the other half (`verifier`) never
//! leaves this one before the exchange.

use super::web::Fail;
use crate::{
    i18n::tr,
    link::proof::{b64, random},
    net::enc,
};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// The address the person registers; with PKCE another port of 127.0.0.1 is accepted when this one is taken.
pub const PORT: u16 = 8888;
pub const REDIRECT: &str = "http://127.0.0.1:8888/callback";
/// How long the browser may take.
pub const LIMIT: Duration = Duration::from_secs(300);

pub struct Door {
    ear: TcpListener,
    pub port: u16,
    state: String,
    pub verifier: String,
}

impl Door {
    pub fn open() -> Result<Door, Fail> {
        Self::open_at(PORT)
    }

    /// On any port, for a service that takes every port of this PC (the Plume account).
    pub fn open_any() -> Result<Door, Fail> {
        Self::open_at(0)
    }

    fn open_at(port: u16) -> Result<Door, Fail> {
        let no = |e: std::io::Error| Fail::Net(e.to_string());
        let ear = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).or_else(|_| TcpListener::bind((Ipv4Addr::LOCALHOST, 0))).map_err(no)?;
        ear.set_nonblocking(true).map_err(no)?;
        let port = ear.local_addr().map_err(no)?.port();
        let secret = |n| random(n).map(|b| b64(&b)).ok_or_else(|| Fail::Net("no randomness".into()));
        Ok(Door { ear, port, state: secret(24)?, verifier: secret(48)? })
    }

    pub fn redirect(&self) -> String {
        format!("http://127.0.0.1:{}/callback", self.port)
    }

    /// The same with the secret number in it, for a service that sends back what follows the "?" and has no `state` of its own.
    pub fn redirect_kept(&self) -> String {
        format!("{}?state={}", self.redirect(), self.state)
    }

    /// The page to open in the browser.
    pub fn page(&self, authorize: &str, client: &str, scope: &str) -> String {
        format!(
            "{authorize}?response_type=code&client_id={}&scope={}&redirect_uri={}&state={}&code_challenge_method=S256&code_challenge={}",
            enc(client),
            enc(scope),
            enc(&self.redirect()),
            self.state,
            b64(&Sha256::digest(self.verifier.as_bytes())),
        )
    }

    /// Waits for the browser; the door is closed when this ends, whatever happened.
    pub fn wait(self, stop: &AtomicBool, limit: Duration) -> Result<(String, String, String), Fail> {
        let end = Instant::now() + limit;
        loop {
            if stop.load(Ordering::Acquire) {
                return Err(Fail::Stopped);
            }
            if Instant::now() >= end {
                return Err(Fail::Late);
            }
            match self.ear.accept() {
                Ok((mut c, _)) => {
                    let Some(asked) = request(&mut c, self.port) else {
                        page(&mut c, 404, "", "");
                        continue;
                    };
                    let p = |k: &str| {
                        asked.split('&').filter_map(|x| x.split_once('=')).find(|(n, _)| *n == k).map(|(_, v)| crate::m3u::percent(v)).unwrap_or_default()
                    };
                    // (another page, an old tab: not the answer waited for)
                    if p("state") != self.state {
                        page(&mut c, 400, tr("This page is not the one Plume Music waits for."), tr("Start again from Plume Music."));
                        continue;
                    }
                    let code = p("code");
                    if code.is_empty() || code.len() > 4096 {
                        page(&mut c, 200, tr("Nothing was connected."), tr("You can go back to Plume Music."));
                        let why = p("error_code");
                        let plain = !why.is_empty() && why.len() < 60 && why.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
                        return Err(match p("error").as_str() {
                            "access_denied" if !plain || why == "access_denied" => Fail::Refused,
                            _ => Fail::Net(if plain { why } else { "no answer from the service".into() }),
                        });
                    }
                    page(&mut c, 200, tr("Connected."), tr("You can go back to Plume Music."));
                    return Ok((code, self.redirect(), self.verifier.clone()));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(60)),
            }
        }
    }
}

/// What follows "/callback?" in the request (None: another request, or not for this address).
fn request(c: &mut TcpStream, port: u16) -> Option<String> {
    let _ = c.set_nonblocking(false);
    let _ = c.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = c.set_write_timeout(Some(Duration::from_secs(3)));
    let end = Instant::now() + Duration::from_secs(5);
    let (mut b, mut buf) = (Vec::new(), [0u8; 2048]);
    while !b.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = c.read(&mut buf).ok().filter(|n| *n > 0)?;
        b.extend_from_slice(&buf[..n]);
        if b.len() > 16 * 1024 || Instant::now() > end {
            return None;
        }
    }
    let text = String::from_utf8_lossy(&b);
    let mut lines = text.lines();
    let first = lines.next()?;
    let host = lines.filter_map(|l| l.split_once(':')).find(|(n, _)| n.eq_ignore_ascii_case("host")).map(|(_, v)| v.trim())?;
    if host != format!("127.0.0.1:{port}") {
        return None;
    }
    first.strip_prefix("GET /callback?")?.split(' ').next().map(String::from)
}

/// The page shown in the browser: plain, nothing loaded from anywhere.
fn page(c: &mut TcpStream, status: u16, title: &str, line: &str) {
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>Plume Music</title><style>\
         :root{{color-scheme:light dark}}body{{margin:0;min-height:100vh;display:grid;place-content:center;text-align:center;\
         font:17px/1.5 'Segoe UI Variable','Segoe UI',sans-serif;background:Canvas;color:CanvasText}}h1{{font-size:28px;font-weight:600;margin:0 0 8px}}\
         p{{margin:0;opacity:.75}}</style></head><body><h1>{title}</h1><p>{line}</p></body></html>"
    );
    let _ = c.write_all(
        format!(
            "HTTP/1.1 {status} OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
             Referrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    );
    let _ = c.shutdown(std::net::Shutdown::Write);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(port: u16, path: &str, host: &str) -> String {
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        c.write_all(format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes()).unwrap();
        let mut s = String::new();
        let _ = c.read_to_string(&mut s);
        s
    }

    #[test]
    fn the_right_answer_once() {
        let d = Door::open_at(0).unwrap();
        let (port, state) = (d.port, d.state.clone());
        let host = format!("127.0.0.1:{port}");
        let url = d.page("https://accounts.example/authorize", "abc", "a b");
        assert!(url.contains("scope=a%20b") && url.contains(&format!("redirect_uri=http%3A%2F%2F127.0.0.1%3A{port}%2Fcallback")) && url.contains(&state));
        assert!(!url.contains(&d.verifier), "the secret half is never in the address");
        let t = std::thread::spawn(move || d.wait(&AtomicBool::new(false), Duration::from_secs(20)));
        // a wrong number, another page, another name for this PC: refused, and the real answer still comes
        assert!(get(port, "/callback?code=bad&state=wrong", &host).starts_with("HTTP/1.1 400"));
        assert!(get(port, "/favicon.ico", &host).starts_with("HTTP/1.1 404"));
        assert!(get(port, &format!("/callback?code=bad&state={state}"), "evil.example").starts_with("HTTP/1.1 404"));
        let r = get(port, &format!("/callback?code=good%2Fcode&state={state}"), &host);
        assert!(r.starts_with("HTTP/1.1 200") && r.contains("Plume Music"), "{r}");
        assert_eq!(t.join().unwrap().unwrap().0, "good/code");
        // closed at once
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    }

    #[test]
    fn refused_late_stopped_and_a_port_taken() {
        let d = Door::open_at(0).unwrap();
        let (port, state) = (d.port, d.state.clone());
        let t = std::thread::spawn(move || d.wait(&AtomicBool::new(false), Duration::from_secs(20)));
        get(port, &format!("/callback?error=access_denied&state={state}"), &format!("127.0.0.1:{port}"));
        assert_eq!(t.join().unwrap(), Err(Fail::Refused));
        // the browser was closed: it ends by itself
        assert_eq!(Door::open_at(0).unwrap().wait(&AtomicBool::new(false), Duration::from_millis(150)), Err(Fail::Late));
        assert_eq!(Door::open_at(0).unwrap().wait(&AtomicBool::new(true), Duration::from_secs(20)), Err(Fail::Stopped));
        // the usual port is taken by another program: another one
        let busy = TcpListener::bind("127.0.0.1:0").unwrap();
        let taken = busy.local_addr().unwrap().port();
        let d = Door::open_at(taken).unwrap();
        assert_ne!(d.port, taken);
        assert!(d.redirect().contains(&d.port.to_string()));
    }
}
