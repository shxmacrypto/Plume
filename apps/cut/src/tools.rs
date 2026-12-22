//! FFmpeg and ffprobe live in %LOCALAPPDATA%\Plume\tools, shared with Plume Convert, Plume Web and Plume Music.
//! They are downloaded the first time Plume Cut needs them (the only thing it fetches from the internet), and what
//! is already there is reused, never replaced. A copy of Plume Convert's `tools.rs` (ZIP reader + WinINet download,
//! pinned FFmpeg checked against its SHA-256).

use plume_update::tools::{self, Fail};
use std::{
    fs,
    path::{Component, Path, PathBuf},
};
use windows::{
    Win32::Networking::WinInet::*,
    core::{HSTRING, PCWSTR},
};

// FFmpeg is pinned, the same in Plume Convert, Cut, Music and Web (they share the tools folder; a test in Plume
// Convert's tools.rs compares the four): FFmpeg 9.1 "essentials" by gyan.dev, at the address of that version, and the
// SHA-256 its publisher states for it. The bytes are checked in memory before anything is written or run. How to move
// to a later version: see apps/convert/src/tools.rs.
const FFMPEG_URL: &str = "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip";
const FFMPEG_SHA256: &str = "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd";
/// Written in the tools folder when ffmpeg.exe and ffprobe.exe came from the pinned archive (an older FFmpeg found
/// there without it is left in place and used).
const FFMPEG_MARK: &str = "ffmpeg.pinned";
/// Shown (translated in i18n.rs) when the downloaded archive is not the pinned one.
pub const BAD_DOWNLOAD: &str = "The downloaded file is not the expected one, so nothing was installed";
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) PlumeCut";
/// Largest download accepted.
const MAX: usize = 400 * 1024 * 1024;

pub fn tools_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PLUME_TOOLS_DIR") {
        return PathBuf::from(d);
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join(r"Plume\tools")
}
pub fn ffmpeg() -> PathBuf {
    tools_dir().join("ffmpeg.exe")
}
pub fn ffprobe() -> PathBuf {
    tools_dir().join("ffprobe.exe")
}
pub fn ready() -> bool {
    ffmpeg().is_file() && ffprobe().is_file()
}

/// Downloads FFmpeg's archive and takes out what is missing (ffmpeg.exe, ffprobe.exe). Blocking: on a thread.
/// `progress`: 0..1 while downloading.
pub fn install(progress: &mut dyn FnMut(f32)) -> Result<(), String> {
    fetch(progress).map_err(Fail::into_message)
}

/// `install`, saying why it failed (`--install-tools`, which Plume Suite runs right after installing the app).
pub fn fetch(progress: &mut dyn FnMut(f32)) -> Result<(), Fail> {
    let (url, sha256) = source();
    install_steps(&url, &sha256, &tools_dir(), progress)
}

/// `plume-cut.exe --install-tools [--check] [--hub]`, without a window: FFmpeg, fetched when it is missing
/// (Plume Suite runs it right after installing the app; see plume_update::tools for the lines and exit codes).
pub fn command(args: &[String]) -> Option<i32> {
    let fetch = |p: &mut dyn FnMut(f32)| fetch(p);
    tools::command(args, &tools_dir(), &[tools::Tool { name: "ffmpeg", mb: 120, present: &ready, fetch: &fetch }])
}

/// Another program (Plume Suite, Convert, Music, Web) is fetching FFmpeg now: it will be there soon.
pub fn coming() -> bool {
    tools::busy(&tools_dir(), "ffmpeg")
}

/// The pinned archive and its SHA-256. A test build (`test-hook`) can take a local server's instead, from
/// PLUME_TEST_FFMPEG_URL and PLUME_TEST_FFMPEG_SHA256 (both): never a published build.
fn source() -> (String, String) {
    #[cfg(feature = "test-hook")]
    if let (Ok(url), Ok(sha256)) = (std::env::var("PLUME_TEST_FFMPEG_URL"), std::env::var("PLUME_TEST_FFMPEG_SHA256")) {
        return (url, sha256);
    }
    (FFMPEG_URL.to_string(), FFMPEG_SHA256.to_string())
}

fn ready_in(dir: &Path) -> bool {
    dir.join("ffmpeg.exe").is_file() && dir.join("ffprobe.exe").is_file()
}

/// `install` with the address, the expected SHA-256 and the folder given (the tests use a local server).
#[cfg(test)]
fn install_from(url: &str, sha256: &str, dir: &Path, progress: &mut dyn FnMut(f32)) -> Result<(), String> {
    install_steps(url, sha256, dir, progress).map_err(Fail::into_message)
}

fn install_steps(url: &str, sha256: &str, dir: &Path, progress: &mut dyn FnMut(f32)) -> Result<(), Fail> {
    if ready_in(dir) {
        return Ok(());
    }
    // one program at a time (Plume Suite, Convert, Music, Web share the folder): the one that waited finds it there
    let _lock = tools::lock(dir, "ffmpeg", &mut || {}).map_err(tools::disk)?;
    if ready_in(dir) {
        return Ok(());
    }
    // (the archive stays in memory: a refused one never reaches the disk)
    let data = download(url, progress).map_err(Fail::Net)?;
    if !plume_update::sha256_hex(&data).eq_ignore_ascii_case(sha256) {
        return Err(Fail::Check(crate::i18n::tr(BAD_DOWNLOAD).into()));
    }
    let _writing = tools::writing();
    fs::create_dir_all(dir).map_err(tools::disk)?;
    let missing: Vec<&str> = ["ffmpeg.exe", "ffprobe.exe"].into_iter().filter(|n| !dir.join(n).is_file()).collect();
    extract_only(&data, dir, &missing).map_err(|e| if e.starts_with("zip:") { Fail::Other(e) } else { Fail::Disk(e) })?;
    if !ready_in(dir) {
        return Err(Fail::Other("ffmpeg.exe not found in the archive".into()));
    }
    if missing.len() == 2 {
        let _ = fs::write(dir.join(FFMPEG_MARK), sha256);
    }
    Ok(())
}

// ───────────────────────── download ─────────────────────────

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

/// GET through WinINet (Windows' proxy settings, no cookies, no cache), following redirects.
fn download(url: &str, progress: &mut dyn FnMut(f32)) -> Result<Vec<u8>, String> {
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
            if out.len() > MAX {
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

// ───────────────────────── ZIP ─────────────────────────

fn u16le(d: &[u8], i: usize) -> usize {
    d.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).unwrap_or(0)
}
fn u32le(d: &[u8], i: usize) -> usize {
    d.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize).unwrap_or(0)
}

/// Extracts only the named files, flat, into `dir` (stored or deflate; "../" paths are skipped). A file already
/// there is left alone; a new one is written beside and renamed when complete.
pub fn extract_only(z: &[u8], dir: &Path, names: &[&str]) -> Result<(), String> {
    let eocd = (0..z.len().saturating_sub(21)).rev().find(|&i| z[i..].starts_with(&[0x50, 0x4b, 0x05, 0x06])).ok_or("zip: EOCD")?;
    let (count, mut p) = (u16le(z, eocd + 10), u32le(z, eocd + 16));
    for _ in 0..count {
        if p + 46 > z.len() || !z[p..].starts_with(&[0x50, 0x4b, 0x01, 0x02]) {
            return Err("zip: central dir".into());
        }
        let (method, csize) = (u16le(z, p + 10), u32le(z, p + 20));
        let (nlen, elen, clen, local) = (u16le(z, p + 28), u16le(z, p + 30), u16le(z, p + 32), u32le(z, p + 42));
        let name = String::from_utf8_lossy(z.get(p + 46..p + 46 + nlen).ok_or("zip: name")?).replace('\\', "/");
        p += 46 + nlen + elen + clen;
        let rel = Path::new(&name);
        if rel.components().any(|c| !matches!(c, Component::Normal(_))) || name.ends_with('/') {
            continue;
        }
        let Some(f) = rel.file_name().and_then(|f| f.to_str()).filter(|f| names.contains(f)) else { continue };
        let target = dir.join(f);
        if target.exists() {
            continue;
        }
        let data_at = local + 30 + u16le(z, local + 26) + u16le(z, local + 28);
        let raw = z.get(data_at..data_at + csize).ok_or("zip: data")?;
        let bytes = match method {
            0 => raw.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec(raw).map_err(|_| "zip: inflate")?,
            m => return Err(format!("zip: method {m}")),
        };
        let part = dir.join(format!("{f}.part"));
        if let Err(e) = fs::write(&part, bytes).and_then(|_| fs::rename(&part, &target)) {
            // no half-written exe left behind
            let _ = fs::remove_file(&part);
            return Err(e.to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ZIP with stored files, written by hand.
    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = Vec::new();
        let mut locals = Vec::new();
        for (name, data) in files {
            let n = name.as_bytes();
            locals.push(z.len());
            z.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            z.extend_from_slice(&(data.len() as u32).to_le_bytes());
            z.extend_from_slice(&(data.len() as u32).to_le_bytes());
            z.extend_from_slice(&(n.len() as u16).to_le_bytes());
            z.extend_from_slice(&0u16.to_le_bytes());
            z.extend_from_slice(n);
            z.extend_from_slice(data);
        }
        let cd = z.len();
        for ((name, data), local) in files.iter().zip(&locals) {
            let n = name.as_bytes();
            z.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02, 20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            z.extend_from_slice(&(data.len() as u32).to_le_bytes());
            z.extend_from_slice(&(data.len() as u32).to_le_bytes());
            z.extend_from_slice(&(n.len() as u16).to_le_bytes());
            z.extend_from_slice(&[0; 12]);
            z.extend_from_slice(&(*local as u32).to_le_bytes());
            z.extend_from_slice(n);
        }
        let cd_len = z.len() - cd;
        let count = (files.len() as u16).to_le_bytes();
        z.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, count[0], count[1], count[0], count[1]]);
        z.extend_from_slice(&(cd_len as u32).to_le_bytes());
        z.extend_from_slice(&(cd as u32).to_le_bytes());
        z.extend_from_slice(&[0, 0]);
        z
    }

    /// A one-shot HTTP server on 127.0.0.1 that answers one GET with `body`.
    fn serve_once(body: Vec<u8>) -> String {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = l.accept() {
                let mut req = Vec::new();
                let mut b = [0u8; 1024];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut b) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => req.extend_from_slice(&b[..n]),
                    }
                }
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
            }
        });
        format!("http://127.0.0.1:{port}/ffmpeg-test-essentials_build.zip")
    }

    fn fake_ffmpeg_zip() -> Vec<u8> {
        zip_of(&[("ffmpeg-9.9-essentials_build/bin/ffmpeg.exe", b"MZ fake ffmpeg"), ("ffmpeg-9.9-essentials_build/bin/ffprobe.exe", b"MZ fake ffprobe")])
    }

    /// The pinned FFmpeg: the right bytes are extracted (and the folder marked), other bytes are refused and
    /// nothing is kept.
    #[test]
    fn ffmpeg_is_checked_against_its_pin() {
        // (the refusal is read in English: no other test changes the language meanwhile)
        let _one = crate::i18n::LANG.lock().unwrap_or_else(|e| e.into_inner());
        let z = fake_ffmpeg_zip();
        let sum = plume_update::sha256_hex(&z);
        let d = std::env::temp_dir().join(format!("plume-cut-pin-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        install_from(&serve_once(z.clone()), &sum, &d, &mut |_| {}).unwrap();
        assert_eq!(fs::read(d.join("ffmpeg.exe")).unwrap(), b"MZ fake ffmpeg");
        assert_eq!(fs::read(d.join("ffprobe.exe")).unwrap(), b"MZ fake ffprobe");
        assert_eq!(fs::read_to_string(d.join(FFMPEG_MARK)).unwrap(), sum);
        fs::remove_dir_all(&d).unwrap();
        let r = install_from(&serve_once(z), &plume_update::sha256_hex(b"another archive"), &d, &mut |_| {});
        assert_eq!(r, Err(BAD_DOWNLOAD.to_string()));
        assert!(!d.exists(), "nothing kept");
        assert!(FFMPEG_URL.contains("/releases/download/") && !FFMPEG_URL.contains("latest"));
    }

    /// A server on 127.0.0.1 that answers every GET with `body` after `delay_ms`, counting the requests.
    fn serve_counting(body: Vec<u8>, delay_ms: u64) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = count.clone();
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let body = body.clone();
                std::thread::spawn(move || {
                    let mut req = Vec::new();
                    let mut b = [0u8; 1024];
                    while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                        match s.read(&mut b) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => req.extend_from_slice(&b[..n]),
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = s.write_all(head.as_bytes());
                    let _ = s.write_all(&body);
                });
            }
        });
        (format!("http://127.0.0.1:{port}/ffmpeg-test-essentials_build.zip"), count)
    }

    /// Two programs (here two threads: the lock is the same between them) install FFmpeg at the same moment: it is
    /// downloaded once, both find it there, nothing is written twice.
    #[test]
    fn two_installs_at_once_download_once() {
        let z = fake_ffmpeg_zip();
        let sum = plume_update::sha256_hex(&z);
        let (url, count) = serve_counting(z, 600);
        let d = std::env::temp_dir().join(format!("plume-cut-twice-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let run = |url: String, sum: String, d: PathBuf| std::thread::spawn(move || install_from(&url, &sum, &d, &mut |_| {}));
        let a = run(url.clone(), sum.clone(), d.clone());
        std::thread::sleep(std::time::Duration::from_millis(100));
        let b = run(url, sum, d.clone());
        assert_eq!(a.join().unwrap(), Ok(()));
        assert_eq!(b.join().unwrap(), Ok(()));
        assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 1, "FFmpeg was downloaded more than once");
        assert_eq!(fs::read(d.join("ffmpeg.exe")).unwrap(), b"MZ fake ffmpeg");
        let mut left: Vec<String> = fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["ffmpeg.exe", "ffmpeg.pinned", "ffprobe.exe"], "only the tools are left (no lock, no .part)");
        let _ = fs::remove_dir_all(&d);
    }

    /// A ZIP with one stored file, written by hand.
    fn zip_with(name: &str, data: &[u8]) -> Vec<u8> {
        let mut z = Vec::new();
        let n = name.as_bytes();
        // local header
        z.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        z.extend_from_slice(&(data.len() as u32).to_le_bytes());
        z.extend_from_slice(&(data.len() as u32).to_le_bytes());
        z.extend_from_slice(&(n.len() as u16).to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        z.extend_from_slice(n);
        z.extend_from_slice(data);
        let cd = z.len();
        z.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02, 20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        z.extend_from_slice(&(data.len() as u32).to_le_bytes());
        z.extend_from_slice(&(data.len() as u32).to_le_bytes());
        z.extend_from_slice(&(n.len() as u16).to_le_bytes());
        z.extend_from_slice(&[0; 12]);
        z.extend_from_slice(&0u32.to_le_bytes());
        z.extend_from_slice(n);
        let cd_len = z.len() - cd;
        z.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, 1, 0, 1, 0]);
        z.extend_from_slice(&(cd_len as u32).to_le_bytes());
        z.extend_from_slice(&(cd as u32).to_le_bytes());
        z.extend_from_slice(&[0, 0]);
        z
    }

    #[test]
    fn extracts_and_keeps_existing() {
        let d = std::env::temp_dir().join(format!("plume-cut-zip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let z = zip_with("ffmpeg-7/bin/ffmpeg.exe", b"MZ new");
        extract_only(&z, &d, &["ffmpeg.exe"]).unwrap();
        assert_eq!(fs::read(d.join("ffmpeg.exe")).unwrap(), b"MZ new");
        // never replaced
        fs::write(d.join("ffmpeg.exe"), b"MZ mine").unwrap();
        extract_only(&z, &d, &["ffmpeg.exe"]).unwrap();
        assert_eq!(fs::read(d.join("ffmpeg.exe")).unwrap(), b"MZ mine");
        // a "../" path is skipped
        let evil = zip_with("../evil.exe", b"x");
        extract_only(&evil, &d, &["evil.exe"]).unwrap();
        assert!(!d.parent().unwrap().join("evil.exe").exists() && !d.join("evil.exe").exists());
        assert!(extract_only(b"nope", &d, &["a"]).is_err());
        let _ = fs::remove_dir_all(&d);
    }
}
