//! FFmpeg and ffprobe live in %LOCALAPPDATA%\Plume\tools, shared with Plume Web and Plume Music. They are
//! downloaded the first time a conversion needs them (the only thing Plume Convert fetches from the internet), and
//! what is already there is reused, never replaced. The download is a pinned version checked against its SHA-256
//! (see `FFMPEG_URL`) before anything is extracted.
//! The ZIP reader and the download are small copies of Plume Music's (`zip.rs`, `net.rs`), with a progress report
//! and room for FFmpeg's 100 MB archive.

use plume_update::tools::{self, Fail};
use std::{
    fs,
    path::{Component, Path, PathBuf},
};
use windows::{
    Win32::Networking::WinInet::*,
    core::{HSTRING, PCWSTR},
};

// FFmpeg is pinned: one fixed build, at the address of that version (a GitHub release asset of a fixed tag, which
// never changes), and the SHA-256 of its archive. The downloaded bytes are checked against it in memory before
// anything is written or run; a different file is refused and nothing is kept.
// Build: FFmpeg 9.1 "essentials" by Gyan Doshi (gyan.dev), tag 9.1, published 2026-11-20.
// Checksum as published by the publisher, in two places that agree (read 2026-12-07):
//  - https://www.gyan.dev/ffmpeg/builds/packages/ffmpeg-9.1-essentials_build.zip.sha256
//  - the "digest" of the asset ffmpeg-9.1-essentials_build.zip (119467219 bytes) in
//    https://api.github.com/repos/GyanD/codexffmpeg/releases/tags/9.1
// To move to a later version V: take the "release" build listed on https://www.gyan.dev/ffmpeg/builds/, set the URL to
// .../releases/download/V/ffmpeg-V-essentials_build.zip, copy the SHA-256 from
// https://www.gyan.dev/ffmpeg/builds/packages/ffmpeg-V-essentials_build.zip.sha256 and check it equals the asset's
// "digest" on api.github.com/repos/GyanD/codexffmpeg/releases/tags/V; then update the comment above.
const FFMPEG_URL: &str = "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip";
const FFMPEG_SHA256: &str = "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd";
/// Written in the tools folder (holding FFMPEG_SHA256) when ffmpeg.exe and ffprobe.exe both came from the pinned
/// archive. An FFmpeg found there without it came from an older Plume (the unpinned "latest" download): it is
/// left in place and used, never deleted.
const FFMPEG_MARK: &str = "ffmpeg.pinned";
/// Shown (translated in i18n.rs) when the downloaded archive is not the pinned one.
pub const BAD_DOWNLOAD: &str = "The downloaded file is not the expected one, so nothing was installed";
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) PlumeConvert";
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

/// The pinned archive and its SHA-256. A test build (`test-hook`) can take a local server's instead, from
/// PLUME_TEST_FFMPEG_URL and PLUME_TEST_FFMPEG_SHA256 (both): never a published build.
fn source() -> (String, String) {
    #[cfg(feature = "test-hook")]
    if let (Ok(url), Ok(sha256)) = (std::env::var("PLUME_TEST_FFMPEG_URL"), std::env::var("PLUME_TEST_FFMPEG_SHA256")) {
        return (url, sha256);
    }
    (FFMPEG_URL.to_string(), FFMPEG_SHA256.to_string())
}

/// `plume-convert.exe --install-tools [--check] [--hub]`, without a window: FFmpeg, fetched when it is missing
/// (Plume Suite runs it right after installing the app; see plume_update::tools for the lines and exit codes).
pub fn command(args: &[String]) -> Option<i32> {
    let fetch = |p: &mut dyn FnMut(f32)| fetch(p);
    tools::command(args, &tools_dir(), &[tools::Tool { name: "ffmpeg", mb: 120, present: &ready, fetch: &fetch }])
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
    // one program at a time (Plume Suite, Cut, Music, Web share the folder): the one that waited finds it there
    let _lock = tools::lock(dir, "ffmpeg", &mut || {}).map_err(tools::disk)?;
    if ready_in(dir) {
        return Ok(());
    }
    // (the archive stays in memory: a refused one never reaches the disk)
    let data = download(url, progress).map_err(Fail::Net)?;
    if !plume_update::sha256_hex(&data).eq_ignore_ascii_case(sha256) {
        return Err(Fail::Check(BAD_DOWNLOAD.into()));
    }
    let _writing = tools::writing();
    fs::create_dir_all(dir).map_err(tools::disk)?;
    let missing: Vec<&str> = ["ffmpeg.exe", "ffprobe.exe"].into_iter().filter(|n| !dir.join(n).is_file()).collect();
    extract_only(&data, dir, &missing).map_err(|e| if e.starts_with("zip:") { Fail::Other(e) } else { Fail::Disk(e) })?;
    if !ready_in(dir) {
        return Err(Fail::Other("ffmpeg.exe not found in the archive".into()));
    }
    // both from the pinned archive: the folder says so (an older FFmpeg kept beside it gets no mark)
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

    /// A ZIP with one stored file, written by hand.
    fn zip_with(name: &str, data: &[u8]) -> Vec<u8> {
        zip_of(&[(name, data)])
    }

    /// A ZIP with stored files, written by hand.
    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = Vec::new();
        let mut locals = Vec::new();
        for (name, data) in files {
            let n = name.as_bytes();
            locals.push(z.len());
            // local header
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

    /// A one-shot HTTP server on 127.0.0.1 that answers any GET with `body`. Returns its address.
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
                let head = format!("HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
                let _ = s.flush();
            }
        });
        format!("http://127.0.0.1:{port}/ffmpeg-test-essentials_build.zip")
    }

    fn fresh_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-convert-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    fn fake_ffmpeg_zip() -> Vec<u8> {
        zip_of(&[
            ("ffmpeg-9.9-essentials_build/bin/ffmpeg.exe", b"MZ fake ffmpeg"),
            ("ffmpeg-9.9-essentials_build/bin/ffprobe.exe", b"MZ fake ffprobe"),
            ("ffmpeg-9.9-essentials_build/README.txt", b"readme"),
        ])
    }

    #[test]
    fn right_hash_is_extracted() {
        let z = fake_ffmpeg_zip();
        let sum = plume_update::sha256_hex(&z);
        let d = fresh_dir("pin-ok");
        let mut seen = 0.0f32;
        install_from(&serve_once(z), &sum, &d, &mut |f| seen = f).unwrap();
        assert_eq!(fs::read(d.join("ffmpeg.exe")).unwrap(), b"MZ fake ffmpeg");
        assert_eq!(fs::read(d.join("ffprobe.exe")).unwrap(), b"MZ fake ffprobe");
        assert!(seen > 0.99, "progress reached {seen}");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn wrong_hash_is_refused_and_nothing_is_kept() {
        let z = fake_ffmpeg_zip();
        // the hash of other bytes: what a replaced file on the server would give
        let other = plume_update::sha256_hex(b"the archive Plume expects");
        let d = fresh_dir("pin-bad");
        let r = install_from(&serve_once(z), &other, &d, &mut |_| {});
        assert_eq!(r, Err(BAD_DOWNLOAD.to_string()));
        let left: Vec<_> = fs::read_dir(&d).map(|r| r.flatten().map(|e| e.file_name()).collect()).unwrap_or_default();
        assert!(left.is_empty(), "left on disk: {left:?}");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn sha256_known_vectors_and_pin_shape() {
        assert_eq!(plume_update::sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(plume_update::sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(FFMPEG_SHA256.len() == 64 && FFMPEG_SHA256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        // a fixed version's own address, not a "latest" one
        assert!(FFMPEG_URL.starts_with("https://github.com/GyanD/codexffmpeg/releases/download/"));
        assert!(!FFMPEG_URL.contains("latest") && !FFMPEG_URL.contains("release-essentials"));
    }

    /// The value of `const <name>: &str = "...";` in a source file.
    fn constant(src: &str, name: &str) -> Option<String> {
        let at = src.find(&format!("const {name}: &str = \""))? + name.len() + 16;
        Some(src[at..].split('"').next()?.to_string())
    }

    /// One FFmpeg for the whole suite: Convert, Cut, Music and Web share the tools folder, so they must download the
    /// same pinned archive and check the same SHA-256. A later update that forgets one of the four fails here.
    #[test]
    fn every_app_pins_the_same_ffmpeg() {
        let others = [
            ("Cut", include_str!("../../cut/src/tools.rs")),
            ("Music", include_str!("../../music/src/yt.rs")),
            ("Web", include_str!("../../web/src/media.rs")),
        ];
        for (app, src) in others {
            assert_eq!(constant(src, "FFMPEG_URL").as_deref(), Some(FFMPEG_URL), "{app}: FFMPEG_URL");
            assert_eq!(constant(src, "FFMPEG_SHA256").as_deref(), Some(FFMPEG_SHA256), "{app}: FFMPEG_SHA256");
            assert_eq!(constant(src, "FFMPEG_MARK").as_deref(), Some(FFMPEG_MARK), "{app}: FFMPEG_MARK");
        }
    }

    /// The real pinned download, once, by hand (about 120 MB from GitHub):
    /// `cargo test -p plume-convert real_pinned_download -- --ignored --nocapture`. Into a throwaway folder under
    /// %TEMP%, never the person's tools folder; the programs are not run; the folder is deleted at the end.
    #[test]
    #[ignore]
    fn real_pinned_download() {
        let d = fresh_dir("real-pin");
        let mut last = 0.0f32;
        let r = install_from(FFMPEG_URL, FFMPEG_SHA256, &d, &mut |f| last = f);
        let found: Vec<(String, u64, String)> = fs::read_dir(&d)
            .map(|r| {
                r.flatten()
                    .map(|e| {
                        (
                            e.file_name().to_string_lossy().into_owned(),
                            e.metadata().map(|m| m.len()).unwrap_or(0),
                            plume_update::sha256_hex(&fs::read(e.path()).unwrap_or_default()),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        println!("result {r:?}, progress {last}, folder {}:", d.display());
        for (n, len, sum) in &found {
            println!("  {n}  {len} bytes  SHA-256 {sum}");
        }
        let _ = fs::remove_dir_all(&d);
        assert_eq!(r, Ok(()));
        assert!(found.iter().any(|(n, len, _)| n == "ffmpeg.exe" && *len > 1_000_000));
        assert!(found.iter().any(|(n, len, _)| n == "ffprobe.exe" && *len > 1_000_000));
        assert!(found.iter().any(|(n, _, _)| n == FFMPEG_MARK));
        assert!(!d.exists());
    }

    #[test]
    fn extracts_and_keeps_existing() {
        let d = std::env::temp_dir().join(format!("plume-convert-zip-{}", std::process::id()));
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
