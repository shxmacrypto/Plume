//! One request to the server, with Windows' own HTTP (WinHTTP: its certificates, its proxy). No cookie, no
//! redirection, an answer of 64 KB at most.

use std::ffi::c_void;
use windows::{
    Win32::Networking::WinHttp::*,
    core::{HSTRING, PCWSTR, w},
};

pub struct Reply {
    pub status: u32,
    pub body: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    Net,
    /// The person gave up.
    Stopped,
}

/// Closed with the value.
struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}
fn handle(h: *mut c_void) -> Result<Handle, Trouble> {
    if h.is_null() { Err(Trouble::Net) } else { Ok(Handle(h)) }
}

const MOST: usize = 64 << 10;

/// "https://host[:port]/path" → (secure, host, port, path).
fn split(url: &str) -> Option<(bool, &str, u16, &str)> {
    let (secure, rest) = url.strip_prefix("https://").map(|r| (true, r)).or_else(|| url.strip_prefix("http://").map(|r| (false, r)))?;
    let at = rest.find('/').unwrap_or(rest.len());
    let (host, path) = rest.split_at(at);
    let (host, port) = match host.split_once(':') {
        Some((h, p)) => (h, p.parse().ok()?),
        None => (host, if secure { 443 } else { 80 }),
    };
    // (in clear only to this PC: the tests)
    (!host.is_empty() && (secure || host == "127.0.0.1")).then_some((secure, host, port, path))
}

/// `go` is told how much of the body is sent (0 to 1); false gives up.
pub fn ask(method: &str, url: &str, head: &[(&str, &str)], body: &[u8], go: &dyn Fn(f32) -> bool) -> Result<Reply, Trouble> {
    let (secure, host, port, path) = split(url).ok_or(Trouble::Net)?;
    // (header values come from this program, but a line end in one would add another header)
    if head.iter().any(|(k, v)| k.contains(['\r', '\n']) || v.contains(['\r', '\n'])) {
        return Err(Trouble::Net);
    }
    unsafe {
        let session = handle(WinHttpOpen(w!("PlumeSnap"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        let net = |_| Trouble::Net;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 60_000, 60_000).map_err(net)?;
        let connection = handle(WinHttpConnect(session.0, &HSTRING::from(host), port, 0))?;
        let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let r = handle(WinHttpOpenRequest(connection.0, &HSTRING::from(method), &HSTRING::from(path), None, None, std::ptr::null(), flags))?;
        let set = |option: u32, value: u32| WinHttpSetOption(Some(r.0), option, Some(&value.to_ne_bytes()));
        set(WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER).map_err(net)?;
        set(WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION).map_err(net)?;
        for (k, v) in head {
            let line: Vec<u16> = format!("{k}: {v}\r\n").encode_utf16().collect();
            WinHttpAddRequestHeaders(r.0, &line, WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE).map_err(net)?;
        }
        WinHttpSendRequest(r.0, None, None, 0, body.len() as u32, 0).map_err(net)?;
        let mut sent = 0;
        for piece in body.chunks(64 << 10) {
            if !go(sent as f32 / body.len() as f32) {
                return Err(Trouble::Stopped);
            }
            let mut n = 0u32;
            // (a server that refuses may answer and close before the end: its answer says why)
            if WinHttpWriteData(r.0, Some(piece.as_ptr() as _), piece.len() as u32, &mut n).is_err() {
                break;
            }
            sent += n as usize;
        }
        if !go(1.0) {
            return Err(Trouble::Stopped);
        }
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).map_err(net)?;
        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(
            r.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as _),
            &mut size,
            std::ptr::null_mut(),
        )
        .map_err(net)?;
        let mut out = vec![];
        let mut buf = [0u8; 8192];
        loop {
            let mut n = 0u32;
            WinHttpReadData(r.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n).map_err(net)?;
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..(n as usize).min(buf.len())]);
            if out.len() > MOST {
                return Err(Trouble::Net);
            }
        }
        Ok(Reply { status, body: out })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn addresses() {
        assert_eq!(split("https://a.b/c/d"), Some((true, "a.b", 443, "/c/d")));
        assert_eq!(split("http://127.0.0.1:8797/x"), Some((false, "127.0.0.1", 8797, "/x")));
        assert_eq!(split("http://a.b/c"), None, "never in clear");
        assert_eq!(split("ftp://a.b/c"), None);
    }

    /// A small server of our own, for one request: what it received.
    fn serve(answer: String) -> (String, std::thread::JoinHandle<Vec<u8>>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut got = vec![];
            let mut buf = [0; 65536];
            loop {
                let text = String::from_utf8_lossy(&got).into_owned();
                if let Some(i) = text.find("\r\n\r\n") {
                    let len = text.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ").and_then(|n| n.parse::<usize>().ok())).unwrap_or(0);
                    if got.len() >= i + 4 + len {
                        break;
                    }
                }
                let n = s.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
            }
            let _ = s.write_all(answer.as_bytes());
            got
        });
        (url, t)
    }

    #[test]
    fn a_request_goes_and_its_answer_comes_back() {
        let (url, t) = serve("HTTP/1.1 201 Created\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".into());
        let body = vec![b'x'; 200_000];
        let r = ask("POST", &format!("{url}/api/upload"), &[("X-Size", "3x4")], &body, &|_| true).unwrap();
        assert_eq!((r.status, r.body.as_slice()), (201, b"ok".as_slice()));
        let got = String::from_utf8_lossy(&t.join().unwrap()).into_owned();
        assert!(got.starts_with("POST /api/upload HTTP/1.1\r\n") && got.contains("X-Size: 3x4") && got.ends_with(&"x".repeat(1000)));
        assert!(!got.to_lowercase().contains("cookie"));
    }

    #[test]
    fn no_redirection_and_no_endless_answer() {
        let (url, _t) = serve("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into());
        assert_eq!(ask("GET", &format!("{url}/a"), &[], &[], &|_| true).map(|r| r.status), Ok(302));
        let (url, _t) = serve(format!("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{}", "x".repeat(200_000)));
        assert!(ask("GET", &format!("{url}/a"), &[], &[], &|_| true).is_err());
    }

    #[test]
    fn giving_up_stops_it() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/", l.local_addr().unwrap().port());
        assert_eq!(ask("POST", &url, &[], &[0; 100_000], &|_| false).map(|r| r.status), Err(Trouble::Stopped));
    }
}
