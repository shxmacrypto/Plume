//! HTTP through WinINet (Windows' proxy settings, no cookies, no cache): GET and POST with headers, for YouTube
//! Music's search, the playlist pages, the lyrics and the covers.

use windows::{
    Win32::Networking::WinInet::*,
    core::{HSTRING, PCWSTR},
};

pub const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
/// Largest answer accepted (a playlist page is about 1 MB).
const MAX: usize = 24 * 1024 * 1024;

struct H(*mut core::ffi::c_void);
impl Drop for H {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = InternetCloseHandle(self.0);
            }
        }
    }
}

/// Largest tool download accepted (the FFmpeg archive is about 100 MB).
const MAX_TOOL: usize = 400 * 1024 * 1024;

/// (status, body). `headers`: "Name: value" lines.
pub fn request(method: &str, url: &str, headers: &[&str], body: Option<&[u8]>) -> Result<(u16, Vec<u8>), String> {
    request_max(method, url, headers, body, MAX)
}

fn request_max(method: &str, url: &str, headers: &[&str], body: Option<&[u8]>, max: usize) -> Result<(u16, Vec<u8>), String> {
    request_as(method, url, UA, headers, body, max)
}

/// As `request`, with a user agent of its own (Plume's relays want to know which app speaks).
pub fn request_as(method: &str, url: &str, agent: &str, headers: &[&str], body: Option<&[u8]>, max: usize) -> Result<(u16, Vec<u8>), String> {
    let mut out = Vec::new();
    let status = request_with(method, url, agent, headers, body, false, TIMEOUT, None, &mut |_, b| {
        out.extend_from_slice(b);
        if out.len() > max { Err("answer too large".into()) } else { Ok(()) }
    })?;
    Ok((status, out))
}

/// As `request_as`, for an answer not worth waiting for longer than `ms` (to connect, to send, between two reads).
pub fn request_within(method: &str, url: &str, agent: &str, headers: &[&str], body: Option<&[u8]>, ms: u32) -> Result<(u16, Vec<u8>), String> {
    let mut out = Vec::new();
    let status = request_with(method, url, agent, headers, body, false, ms, None, &mut |_, b| {
        out.extend_from_slice(b);
        if out.len() > MAX { Err("answer too large".into()) } else { Ok(()) }
    })?;
    Ok((status, out))
}

/// A POST sent once by this code: never again by itself, never redirected (the server may have acted on it). Note:
/// WinINet itself may still send it again when the connection is cut before an answer; what is posted carries an id
/// the server uses to see it once.
pub fn post_once(url: &str, agent: &str, headers: &[&str], body: &[u8], max: usize) -> Result<(u16, Vec<u8>), String> {
    let mut out = Vec::new();
    let status = request_with("POST", url, agent, headers, Some(body), true, TIMEOUT, None, &mut |_, b| {
        out.extend_from_slice(b);
        if out.len() > max { Err("answer too large".into()) } else { Ok(()) }
    })?;
    Ok((status, out))
}

/// An answer with its headers ("Name: value" lines), never redirected (a sign-in must not follow to another place).
pub fn ask(method: &str, url: &str, agent: &str, headers: &[&str], body: Option<&[u8]>, max: usize) -> Result<(u16, String, Vec<u8>), String> {
    let (mut heads, mut out) = (String::new(), Vec::new());
    let status = request_with(method, url, agent, headers, body, true, TIMEOUT, Some(&mut heads), &mut |_, b| {
        out.extend_from_slice(b);
        if out.len() > max { Err("answer too large".into()) } else { Ok(()) }
    })?;
    Ok((status, heads, out))
}

/// Where a body goes as it arrives: (status, bytes); an error stops the transfer.
pub type Sink<'a> = &'a mut dyn FnMut(u16, &[u8]) -> Result<(), String>;

/// A GET whose body goes to `sink` as it arrives (status, bytes), never all in memory: a song's sound. `sink` stops
/// the transfer by returning an error.
pub fn get_stream(url: &str, headers: &[&str], sink: Sink) -> Result<u16, String> {
    request_with("GET", url, UA, headers, None, false, TIMEOUT, None, sink)
}

/// Milliseconds to connect, to send, and between two reads.
const TIMEOUT: u32 = 15_000;

#[allow(clippy::too_many_arguments)]
fn request_with(
    method: &str,
    url: &str,
    agent: &str,
    headers: &[&str],
    body: Option<&[u8]>,
    once: bool,
    timeout: u32,
    heads: Option<&mut String>,
    sink: Sink,
) -> Result<u16, String> {
    let (secure, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err("bad url".into());
    };
    let (hostport, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) => (h, p.parse::<u16>().unwrap_or(if secure { 443 } else { 80 })),
        _ => (hostport, if secure { 443 } else { 80 }),
    };
    unsafe {
        let net = H(InternetOpenW(&HSTRING::from(agent), INTERNET_OPEN_TYPE_PRECONFIG.0, PCWSTR::null(), PCWSTR::null(), 0));
        if net.0.is_null() {
            return Err("network unavailable".into());
        }
        for opt in [INTERNET_OPTION_CONNECT_TIMEOUT, INTERNET_OPTION_SEND_TIMEOUT, INTERNET_OPTION_RECEIVE_TIMEOUT] {
            let _ = InternetSetOptionW(Some(net.0 as *const _), opt, Some(&timeout as *const u32 as *const _), 4);
        }
        let conn = H(InternetConnectW(net.0, &HSTRING::from(host), port, PCWSTR::null(), PCWSTR::null(), INTERNET_SERVICE_HTTP, 0, None));
        if conn.0.is_null() {
            return Err("cannot connect".into());
        }
        let mut flags = INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_NO_UI | INTERNET_FLAG_NO_COOKIES;
        if secure {
            flags |= INTERNET_FLAG_SECURE;
        }
        if once {
            flags |= INTERNET_FLAG_NO_AUTO_REDIRECT;
        }
        let req = H(HttpOpenRequestW(conn.0, &HSTRING::from(method), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), None, flags, None));
        if req.0.is_null() {
            return Err("cannot open request".into());
        }
        let mut all = String::new();
        for h in headers {
            all.push_str(h);
            all.push_str("\r\n");
        }
        let wh: Vec<u16> = all.encode_utf16().collect();
        // (no header: no pointer at all, WinINet would read behind it)
        let more = (!wh.is_empty()).then_some(&wh[..]);
        let sent = match body {
            Some(b) => HttpSendRequestW(req.0, more, Some(b.as_ptr() as *const _), b.len() as u32),
            None => HttpSendRequestW(req.0, more, None, 0),
        };
        sent.map_err(|e| format!("request failed: {}", e.message()))?;
        let (mut status, mut len) = (0u32, 4u32);
        let _ = HttpQueryInfoW(req.0, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, Some(&mut status as *mut u32 as _), &mut len, None);
        if let Some(h) = heads {
            let mut w = vec![0u16; 16 * 1024];
            let mut len = (w.len() * 2) as u32;
            if HttpQueryInfoW(req.0, HTTP_QUERY_RAW_HEADERS_CRLF, Some(w.as_mut_ptr() as _), &mut len, None).is_ok() {
                *h = String::from_utf16_lossy(&w[..(len as usize / 2).min(w.len())]);
            }
        }
        let mut buf = vec![0u8; 32 * 1024];
        loop {
            let mut n = 0u32;
            InternetReadFile(req.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n).map_err(|e| e.message().to_string())?;
            if n == 0 {
                break;
            }
            sink(status as u16, &buf[..n as usize])?;
        }
        Ok(status as u16)
    }
}

/// A large download (yt-dlp, FFmpeg), kept in memory until it is written.
pub fn get_tool(url: &str) -> Result<Vec<u8>, String> {
    match request_max("GET", url, &["Accept: */*"], None, MAX_TOOL)? {
        (200, b) => Ok(b),
        (s, _) => Err(format!("HTTP {s}")),
    }
}

/// `get_tool` that reports its progress (0..1, when the server gives the size) and refuses a download cut short
/// (fewer bytes than announced): Plume Suite shows it on the app's card ("Getting FFmpeg… 45 %").
pub fn get_tool_progress(url: &str, progress: &mut dyn FnMut(f32)) -> Result<Vec<u8>, String> {
    unsafe {
        let net = H(InternetOpenW(&HSTRING::from(UA), INTERNET_OPEN_TYPE_PRECONFIG.0, PCWSTR::null(), PCWSTR::null(), 0));
        if net.0.is_null() {
            return Err("network unavailable".into());
        }
        for opt in [INTERNET_OPTION_CONNECT_TIMEOUT, INTERNET_OPTION_SEND_TIMEOUT, INTERNET_OPTION_RECEIVE_TIMEOUT] {
            let ms = 30_000u32;
            let _ = InternetSetOptionW(Some(net.0 as *const _), opt, Some(&ms as *const u32 as *const _), 4);
        }
        let flags = INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_NO_UI | INTERNET_FLAG_NO_COOKIES;
        let req = H(InternetOpenUrlW(net.0, &HSTRING::from(url), None, flags, None));
        if req.0.is_null() {
            return Err("cannot reach the download server".into());
        }
        let (mut status, mut len) = (0u32, 4u32);
        let _ = HttpQueryInfoW(req.0, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, Some(&mut status as *mut u32 as _), &mut len, None);
        if status != 200 {
            return Err(format!("HTTP {status}"));
        }
        let (mut total, mut len) = (0u32, 4u32);
        let _ = HttpQueryInfoW(req.0, HTTP_QUERY_CONTENT_LENGTH | HTTP_QUERY_FLAG_NUMBER, Some(&mut total as *mut u32 as _), &mut len, None);
        let (mut out, mut buf) = (Vec::with_capacity(total as usize), vec![0u8; 256 * 1024]);
        loop {
            let mut n = 0u32;
            InternetReadFile(req.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n).map_err(|e| e.message().to_string())?;
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n as usize]);
            if out.len() > MAX_TOOL {
                return Err("download too large".into());
            }
            if total > 0 {
                progress((out.len() as f32 / total as f32).min(1.0));
            }
        }
        if total > 0 && out.len() < total as usize {
            return Err("download cut short".into());
        }
        Ok(out)
    }
}

pub fn get(url: &str) -> Result<Vec<u8>, String> {
    match request("GET", url, &["Accept: */*", "Accept-Language: en-US,en;q=0.9"], None)? {
        (200, b) => Ok(b),
        (s, _) => Err(format!("HTTP {s}")),
    }
}

/// This error of `get` is an answer: there is no such page (anything else may work another time).
pub fn no_such_page(e: &str) -> bool {
    matches!(e, "HTTP 400" | "HTTP 404" | "HTTP 410")
}

pub fn get_text(url: &str) -> Result<String, String> {
    get(url).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// A page asked for under another name than a browser's (some sites draw the whole page on their side for a program,
/// and only an empty shell for a browser that runs their script). (status, body)
pub fn get_text_as(url: &str, ua: &str) -> Result<(u16, String), String> {
    request_as("GET", url, ua, &["Accept: text/html,*/*", "Accept-Language: en-US,en;q=0.9"], None, MAX)
        .map(|(s, b)| (s, String::from_utf8_lossy(&b).into_owned()))
}

pub fn get_json(url: &str) -> Result<serde_json::Value, String> {
    serde_json::from_slice(&get(url)?).map_err(|e| e.to_string())
}

/// `q` with %-escapes for a URL.
pub fn enc(q: &str) -> String {
    let mut s = String::new();
    for b in q.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => s.push(b as char),
            _ => s.push_str(&format!("%{b:02X}")),
        }
    }
    s
}

#[cfg(test)]
mod tests {
    /// Nobody answers there; and nothing is sent beside the question itself.
    #[test]
    fn a_question_without_headers() {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert!(super::request("GET", &format!("http://127.0.0.1:{port}/"), &[], None).is_err());
    }

    #[test]
    fn escapes() {
        assert_eq!(super::enc("a b&é"), "a%20b%26%C3%A9");
    }
}
