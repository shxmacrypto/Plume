//! Asking the services: one question at a time, the answers checked (status, kind, size), "wait a moment" obeyed, and
//! what went wrong said in a way the page can explain. A sign-in is only ever in a header, never in an address or a log.

use crate::net;
use serde_json::Value;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// How Plume Music names itself to them (ListenBrainz refuses programs without a name).
pub const AGENT: &str = concat!("PlumeMusic/", env!("CARGO_PKG_VERSION"));
/// The biggest answer accepted (a page of 100 songs is about 300 KB).
const MAX: usize = 16 << 20;
/// Longer than this, "wait" is a quota: said to the person, tried again later.
const LONG: u64 = 90;

#[derive(Clone, Debug, PartialEq)]
pub enum Fail {
    /// The sign-in ended (180 days, or taken back by the person at the service).
    Again,
    /// Too many questions for now: try again in this many seconds.
    Quota(u64),
    /// The person did not allow what is needed.
    Refused,
    /// The service refuses this account (Spotify: its owner needs Premium).
    Premium,
    /// The id of the person's own app is not known there.
    Id,
    /// There is no such person, playlist or page.
    Gone,
    /// The person stopped it.
    Stopped,
    /// No answer from the browser in time.
    Late,
    /// The network, or an answer that cannot be read.
    Net(String),
}

impl Fail {
    /// Another try later may work without the person doing anything.
    pub fn passes(&self) -> bool {
        matches!(self, Fail::Quota(_) | Fail::Net(_))
    }
}

pub struct Answer {
    pub status: u16,
    heads: String,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn head(&self, name: &str) -> &str {
        self.heads.lines().filter_map(|l| l.split_once(':')).find(|(n, _)| n.trim().eq_ignore_ascii_case(name)).map_or("", |(_, v)| v.trim())
    }
    fn secs(&self, name: &str) -> Option<u64> {
        self.head(name).parse::<f64>().ok().filter(|s| (0.0..1e7).contains(s)).map(|s| s.ceil() as u64)
    }
    /// The answer as JSON. (A page "are you a person?" can come with a good status: it is not one.)
    pub fn json(&self) -> Result<Value, Fail> {
        if !self.head("content-type").to_ascii_lowercase().contains("json") {
            return Err(Fail::Net("not the answer of the service".into()));
        }
        serde_json::from_slice(&self.body).map_err(|_| Fail::Net("unreadable answer".into()))
    }
}

/// Waits, unless the person stops it.
pub fn rest(ms: u64, stop: &AtomicBool) -> Result<(), Fail> {
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        if stop.load(Ordering::Acquire) {
            return Err(Fail::Stopped);
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        std::thread::sleep(left.min(Duration::from_millis(100)));
    }
}

/// One question; asked again when the service is busy or says to wait, a few times.
pub fn ask(method: &str, url: &str, headers: &[&str], body: Option<&[u8]>, stop: &AtomicBool) -> Result<Answer, Fail> {
    let mut tries = 0;
    loop {
        if stop.load(Ordering::Acquire) {
            return Err(Fail::Stopped);
        }
        let r = net::ask(method, url, AGENT, headers, body, MAX);
        tries += 1;
        let wait = match r {
            Ok((status, heads, body)) => {
                let a = Answer { status, heads, body };
                match status {
                    429 => {
                        let wait = a.secs("retry-after").or_else(|| a.secs("x-ratelimit-reset-in")).unwrap_or(5 * tries);
                        // (its own words for "not today")
                        let quota = serde_json::from_slice::<Value>(&a.body).is_ok_and(|v| {
                            ["/error/reason", "/reason"]
                                .iter()
                                .any(|p| v.pointer(p).and_then(Value::as_str).is_some_and(|r| r.eq_ignore_ascii_case("QUOTA_EXCEEDED")))
                        });
                        if quota || wait > LONG || tries > 6 {
                            return Err(Fail::Quota(if quota { wait.max(3600) } else { wait.max(60) }));
                        }
                        wait * 1000 + 200
                    }
                    500..=599 if tries < 4 => 700 << tries,
                    500..=599 => return Err(Fail::Net(format!("HTTP {status}"))),
                    _ => return Ok(a),
                }
            }
            Err(_) if tries < 3 => 500 << tries,
            Err(e) => return Err(Fail::Net(e)),
        };
        rest(wait, stop)?;
    }
}

/// Where a service is. In a test: a server of the test, or nowhere (a test never asks the real one).
pub fn host(var: &str, real: &str) -> String {
    #[cfg(any(test, feature = "test-hook"))]
    {
        if let Ok(v) = std::env::var(var) {
            return v;
        }
        if cfg!(test) || std::env::var_os("PLUME_MUSIC_TEST_PORT").is_some() {
            return "http://127.0.0.1:9".into();
        }
    }
    let _ = var;
    real.into()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::{Arc, Mutex},
    };

    /// What the false service was asked: "GET /path", its headers, its body.
    pub type Seen = Arc<Mutex<Vec<(String, String, String)>>>;
    /// Status, headers, body.
    pub type Said = (u16, Vec<(&'static str, String)>, String);

    /// A false service on this PC: `answer` gets the request's first line ("GET /v1/me/tracks?offset=0"), its headers
    /// and its body.
    pub fn serve(answer: impl Fn(&str, &str, &str) -> Said + Send + 'static) -> (String, Seen) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", l.local_addr().unwrap());
        let seen = Seen::default();
        let kept = seen.clone();
        std::thread::spawn(move || {
            for c in l.incoming() {
                let Ok(mut c) = c else { continue };
                let _ = c.set_read_timeout(Some(Duration::from_secs(5)));
                let (mut b, mut buf) = (Vec::new(), [0u8; 4096]);
                let (head, mut body) = loop {
                    let Ok(n) = c.read(&mut buf) else { break (String::new(), Vec::new()) };
                    if n == 0 {
                        break (String::new(), Vec::new());
                    }
                    b.extend_from_slice(&buf[..n]);
                    if let Some(i) = b.windows(4).position(|w| w == b"\r\n\r\n") {
                        break (String::from_utf8_lossy(&b[..i]).into_owned(), b[i + 4..].to_vec());
                    }
                };
                if head.is_empty() {
                    continue;
                }
                let len =
                    head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok())).unwrap_or(0);
                while body.len() < len {
                    let Ok(n) = c.read(&mut buf) else { break };
                    if n == 0 {
                        break;
                    }
                    body.extend_from_slice(&buf[..n]);
                }
                let (first, heads) = head.split_once("\r\n").unwrap_or((&head, ""));
                let line = first.trim_end_matches(" HTTP/1.1").to_string();
                let body = String::from_utf8_lossy(&body).into_owned();
                let (status, extra, out) = answer(&line, heads, &body);
                kept.lock().unwrap().push((line, heads.to_string(), body));
                let kind = if extra.iter().any(|(n, _)| *n == "Content-Type") { String::new() } else { "Content-Type: application/json\r\n".into() };
                let more: String = extra.iter().map(|(n, v)| format!("{n}: {v}\r\n")).collect();
                let _ = c.write_all(format!("HTTP/1.1 {status} X\r\n{kind}{more}Content-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len()).as_bytes());
            }
        });
        (at, seen)
    }

    #[test]
    fn waits_when_told_to_and_says_why_it_stops() {
        let n = std::sync::atomic::AtomicU32::new(0);
        let (at, seen) = serve(move |line, _, _| match line {
            "GET /busy" if n.fetch_add(1, Ordering::Relaxed) == 0 => (429, vec![("Retry-After", "1".into())], "{}".into()),
            "GET /quota" => (429, vec![("Retry-After", "5".into())], r#"{"error":{"status":429,"reason":"QUOTA_EXCEEDED"}}"#.into()),
            "GET /long" => (429, vec![("Retry-After", "4000".into())], String::new()),
            "GET /html" => (200, vec![("Content-Type", "text/html".into())], "<html>Verifying your browser</html>".into()),
            "GET /moved" => (302, vec![("Location", "/busy".into())], String::new()),
            _ => (200, vec![], r#"{"ok":1}"#.into()),
        });
        let go = AtomicBool::new(false);
        let get = |p: &str| ask("GET", &format!("{at}{p}"), &["Authorization: Bearer secret"], None, &go);
        let t = Instant::now();
        assert_eq!(get("/busy").unwrap().json().unwrap()["ok"], 1);
        assert!(t.elapsed() >= Duration::from_secs(1));
        assert_eq!(get("/quota").err(), Some(Fail::Quota(3600)));
        assert_eq!(get("/long").err(), Some(Fail::Quota(4000)));
        assert!(matches!(get("/html").unwrap().json(), Err(Fail::Net(_))));
        // the sign-in does not follow to another address
        let n = seen.lock().unwrap().len();
        assert_eq!(get("/moved").unwrap().status, 302);
        assert_eq!(seen.lock().unwrap().len(), n + 1);
        assert!(seen.lock().unwrap()[0].1.contains(AGENT));
        go.store(true, Ordering::Release);
        assert_eq!(get("/busy").err(), Some(Fail::Stopped));
    }
}
