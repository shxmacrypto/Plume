//! Reading and writing the Windows clipboard.
//!
//! What is copied is read when Windows says the clipboard changed (AddClipboardFormatListener, no polling): the
//! copied files, else the text (with its HTML and RTF formatting), else the picture, else the text of the HTML (the "copy"
//! button of some web pages gives nothing else). Who copied it, and from which site, is read while the clipboard is open:
//! between two questions another program can take its place. Content an app marks as private is never read: password
//! managers add `ExcludeClipboardContentFromMonitorProcessing`, or set `CanIncludeInClipboardHistory` /
//! `CanUploadToCloudClipboard` to 0.

use crate::{page, store::Kind};
use std::sync::OnceLock;
use windows::{
    Win32::{
        Foundation::{CloseHandle, GlobalFree, HANDLE, HGLOBAL, HWND},
        System::{
            DataExchange::*,
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
        },
        UI::WindowsAndMessaging::GetWindowThreadProcessId,
    },
    core::{HSTRING, PWSTR},
};

pub const CF_DIB: u32 = 8;
pub const CF_UNICODETEXT: u32 = 13;
pub const CF_HDROP: u32 = 15;
pub const CF_DIBV5: u32 = 17;

/// The formats Windows numbers when they are first asked for.
pub struct Formats {
    pub exclude: u32,
    pub include: u32,
    pub upload: u32,
    pub viewer_ignore: u32,
    pub html: u32,
    pub rtf: u32,
    pub png: u32,
    pub drop_effect: u32,
    pub svg: u32,
    /// The address of the page: Chromium's (Chrome, Edge, Electron…), Firefox's.
    pub source: u32,
    pub moz_source: u32,
    /// Programs that copy through OLE (Office, .NET, Firefox…).
    pub ole: u32,
}

pub fn formats() -> &'static Formats {
    static F: OnceLock<Formats> = OnceLock::new();
    F.get_or_init(|| {
        let r = |n: &str| unsafe { RegisterClipboardFormatW(&HSTRING::from(n)) };
        Formats {
            exclude: r("ExcludeClipboardContentFromMonitorProcessing"),
            include: r("CanIncludeInClipboardHistory"),
            upload: r("CanUploadToCloudClipboard"),
            viewer_ignore: r("Clipboard Viewer Ignore"),
            html: r("HTML Format"),
            rtf: r("Rich Text Format"),
            png: r("PNG"),
            drop_effect: r("Preferred DropEffect"),
            svg: r("image/svg+xml"),
            source: r("Chromium internal source URL"),
            moz_source: r("text/x-moz-url-priv"),
            ole: r("DataObject"),
        }
    })
}

/// Private content: the formats apps add so that clipboard histories leave it alone. `include` and `upload` are
/// the DWORD values of `CanIncludeInClipboardHistory` and `CanUploadToCloudClipboard` when present.
pub fn is_private(exclude: bool, include: Option<u32>, upload: Option<u32>, viewer_ignore: bool) -> bool {
    exclude || viewer_ignore || include == Some(0) || upload == Some(0)
}

/// A link: one word that starts like an address.
pub fn is_link(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() || t.len() > 4096 || t.chars().any(char::is_whitespace) {
        return false;
    }
    let l = t.to_lowercase();
    for p in ["http://", "https://", "ftp://", "mailto:", "file://"] {
        if let Some(rest) = l.strip_prefix(p) {
            return !rest.is_empty();
        }
    }
    l.strip_prefix("www.").is_some_and(|rest| rest.contains('.') && !rest.starts_with('.') && !rest.ends_with('.'))
}

pub fn kind_of_text(s: &str) -> Kind {
    if is_link(s) { Kind::Link } else { Kind::Text }
}

/// Texts larger than this are not kept (a whole log file copied by mistake).
pub const MAX_TEXT: usize = 4 << 20;
/// The formatting is kept up to this size.
const MAX_FORMAT: usize = 1 << 20;

#[derive(Debug, PartialEq)]
pub enum Captured {
    Text {
        text: String,
        html: Option<String>,
        rtf: Option<String>,
    },
    /// The bytes as the clipboard has them: a PNG, or a DIB.
    Image {
        data: Vec<u8>,
        png: bool,
    },
    Files(Vec<String>),
}

/// A copy, and where it comes from.
#[derive(Debug, PartialEq)]
pub struct Copy {
    pub what: Captured,
    pub from: From,
}

/// Where a copy comes from, as far as Windows and the program say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct From {
    /// The program's file name in lower case, and where it is.
    pub app: String,
    pub path: String,
    /// The site of the web page ("github.com").
    pub site: String,
}

#[derive(Debug, PartialEq)]
pub enum Read {
    /// Another program holds the clipboard: try again a little later.
    Busy,
    /// It is there, but the program that has it did not give it (it is busy): try again a little later.
    Late,
    /// Plume Clipboard put it there itself, or it was already read.
    Known,
    /// Nothing to keep, and why (for the log).
    Skip(String),
    Got(Box<Copy>),
}

fn skip(why: &str) -> Read {
    Read::Skip(why.to_string())
}

/// What is read, and what is refused before its content is.
pub struct Ask<'a> {
    pub images: bool,
    pub files: bool,
    /// The clipboard's number when it was last read: the same one is not read twice (Windows can tell of two changes when
    /// the second is already there).
    pub seen: u32,
    /// The program that made this change, looked up when Windows told of it: it can be gone since.
    pub first: Option<&'a Owner>,
    /// Why a copy from this program and this site is not kept, if it is not.
    pub refuse: &'a dyn Fn(&From) -> Option<String>,
}

/// The list of a CF_HDROP (DROPFILES followed by the paths).
pub fn parse_dropfiles(b: &[u8]) -> Vec<String> {
    if b.len() < 20 {
        return vec![];
    }
    let start = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
    let wide = u32::from_le_bytes([b[16], b[17], b[18], b[19]]) != 0;
    let Some(rest) = b.get(start..) else { return vec![] };
    let mut out = Vec::new();
    if wide {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        for part in units.split(|u| *u == 0) {
            if part.is_empty() {
                break;
            }
            out.push(String::from_utf16_lossy(part));
        }
    } else {
        for part in rest.split(|u| *u == 0) {
            if part.is_empty() {
                break;
            }
            out.push(String::from_utf8_lossy(part).into_owned());
        }
    }
    out
}

pub fn make_dropfiles(files: &[String]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&20u32.to_le_bytes());
    b.extend_from_slice(&[0u8; 12]); // pt, fNC
    b.extend_from_slice(&1u32.to_le_bytes()); // fWide
    for f in files {
        for u in f.encode_utf16() {
            b.extend_from_slice(&u.to_le_bytes());
        }
        b.extend_from_slice(&[0, 0]);
    }
    b.extend_from_slice(&[0, 0]);
    b
}

/// A CF_UNICODETEXT block up to its end.
pub fn utf16_text(b: &[u8]) -> String {
    let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|u| *u != 0).collect();
    String::from_utf16_lossy(&units)
}

/// A text format (HTML, RTF) up to its end, if it is valid UTF-8.
fn utf8_text(b: &[u8]) -> Option<String> {
    let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    std::str::from_utf8(&b[..end]).ok().map(str::to_string)
}

/// The bytes of a format, or why there are none.
enum Bytes {
    Here(Vec<u8>),
    TooLarge,
    /// A program can say that it has something and give it only when asked: it did not.
    Late,
}

impl Bytes {
    fn here(self) -> Option<Vec<u8>> {
        if let Bytes::Here(b) = self { Some(b) } else { None }
    }
}

/// The bytes of a format (the clipboard is open). `cut`: only its start when it is longer than `limit`.
unsafe fn read_format(fmt: u32, limit: usize, cut: bool) -> Bytes {
    unsafe {
        let Ok(h) = GetClipboardData(fmt) else { return Bytes::Late };
        let g = HGLOBAL(h.0);
        let size = GlobalSize(g);
        if size > limit && !cut {
            return Bytes::TooLarge;
        }
        let p = GlobalLock(g) as *const u8;
        if size == 0 || p.is_null() {
            return Bytes::Late;
        }
        let v = std::slice::from_raw_parts(p, size.min(limit)).to_vec();
        let _ = GlobalUnlock(g);
        Bytes::Here(v)
    }
}

unsafe fn bytes(fmt: u32, limit: usize) -> Option<Vec<u8>> {
    unsafe { read_format(fmt, limit, false) }.here()
}

fn has(fmt: u32) -> bool {
    unsafe { IsClipboardFormatAvailable(fmt).is_ok() }
}

unsafe fn dword(fmt: u32) -> Option<u32> {
    if !has(fmt) {
        return None;
    }
    // present but unreadable: counted as "no"
    let b = unsafe { bytes(fmt, 64) }.unwrap_or_default();
    Some(if b.len() >= 4 { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { 0 })
}

/// The path of a program that is running ("" if Windows does not say).
fn path_of(pid: u32) -> String {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if ok { String::from_utf16_lossy(&buf[..len as usize]) } else { String::new() }
    }
}

fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase()
}

/// The program that started another one.
fn parent_of(pid: u32) -> Option<u32> {
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(all, &mut e).is_ok();
        let mut found = None;
        while more && found.is_none() {
            found = (e.th32ProcessID == pid).then_some(e.th32ParentProcessID);
            more = Process32NextW(all, &mut e).is_ok();
        }
        let _ = CloseHandle(all);
        found.filter(|p| *p != 0)
    }
}

/// The program that made a change, and the clipboard's number then.
#[derive(Clone, Debug, Default)]
pub struct Owner {
    seq: u32,
    app: String,
    path: String,
}

pub fn owner_now() -> Owner {
    let seq = sequence();
    let (app, path) = owner();
    Owner { seq, app, path }
}

/// Whether the copy was made through OLE: the program says first what it has, then opens the clipboard again to write it
/// for good. Reading between the two makes its copy fail (it is waited for, while the clipboard is not free for it).
pub fn in_two_steps() -> bool {
    has(formats().ole)
}

/// The program that put something on the clipboard. The web page of an app (Plume Web, Teams, the new Outlook…) is shown by
/// Windows' own WebView2, which copies for it: the app is the one that started it.
fn owner() -> (String, String) {
    let mut pid = 0u32;
    if let Ok(hwnd) = unsafe { GetClipboardOwner() } {
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    }
    if pid == 0 {
        return Default::default();
    }
    let path = path_of(pid);
    let name = file_name(&path);
    if name == "msedgewebview2.exe"
        && let Some(app) = parent_of(pid).map(path_of).filter(|p| !p.is_empty())
    {
        return (file_name(&app), app);
    }
    (name, path)
}

/// The site of the page something was copied in, if the browser says it (nothing else of the address leaves this function).
unsafe fn site(f: &Formats) -> String {
    // (the site is at the start: an address can be very long)
    let start = |fmt: u32, n: usize| if has(fmt) { unsafe { read_format(fmt, n, true) }.here() } else { None };
    let text = |b: Vec<u8>| String::from_utf8_lossy(&b).split('\0').next().unwrap_or("").to_string();
    start(f.source, 2048)
        .and_then(|b| page::site_of(&text(b)))
        .or_else(|| start(f.moz_source, 4096).and_then(|b| page::site_of(&utf16_text(&b))))
        .or_else(|| start(f.html, 4096).and_then(|b| page::site_of(page::source_in_html(&text(b))?)))
        .unwrap_or_default()
}

pub fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// The largest picture read: the pixels of the largest one decoded, and its header. (What the "Largest picture"
/// setting limits is the PNG made of it, which is far smaller.)
const MAX_RAW_IMAGE: usize = crate::image::MAX_PIXELS as usize * 4 + 4096;

/// Reads what was copied, and gives the clipboard's number at that moment.
pub fn read(hwnd: HWND, ask: &Ask) -> (u32, Read) {
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return (0, Read::Busy);
        }
        // (nobody can change it from here on)
        let n = sequence();
        let own = GetClipboardOwner().is_ok_and(|o| o == hwnd);
        let r = if own || n == ask.seen { Read::Known } else { read_open(formats(), ask, true) };
        let _ = CloseClipboard();
        (n, r)
    }
}

/// The same, whoever wrote it and even if it is private (a test's own write).
#[cfg(feature = "test-hook")]
pub fn read_any(hwnd: HWND, private: bool) -> Read {
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return Read::Busy;
        }
        let r = read_open(formats(), &Ask { images: true, files: true, seen: 0, first: None, refuse: &|_| None }, private);
        let _ = CloseClipboard();
        r
    }
}

unsafe fn read_open(f: &Formats, ask: &Ask, private: bool) -> Read {
    unsafe {
        if private && is_private(has(f.exclude), dword(f.include), dword(f.upload), has(f.viewer_ignore)) {
            return skip("private");
        }
        let (mut app, mut path) = owner();
        if app.is_empty()
            && let Some(o) = ask.first.filter(|o| o.seq == sequence())
        {
            (app, path) = (o.app.clone(), o.path.clone());
        }
        let from = From { app, path, site: site(f) };
        if let Some(why) = (ask.refuse)(&from) {
            return Read::Skip(why);
        }
        match content(f, ask) {
            Ok(what) => Read::Got(Box::new(Copy { what, from })),
            Err(no) => no,
        }
    }
}

unsafe fn content(f: &Formats, ask: &Ask) -> Result<Captured, Read> {
    unsafe {
        if has(CF_HDROP) {
            if !ask.files {
                return Err(skip("files are not kept"));
            }
            return match read_format(CF_HDROP, 16 << 20, false) {
                Bytes::Late => Err(Read::Late),
                b => Some(parse_dropfiles(&b.here().unwrap_or_default())).filter(|l| !l.is_empty()).map(Captured::Files).ok_or(skip("no files")),
            };
        }
        let html = || if has(f.html) { bytes(f.html, MAX_FORMAT).and_then(|b| utf8_text(&b)) } else { None };
        if has(CF_UNICODETEXT) {
            let text = match read_format(CF_UNICODETEXT, MAX_TEXT * 2 + 2, false) {
                Bytes::Here(b) => utf16_text(&b),
                Bytes::TooLarge => return Err(skip("text too large")),
                Bytes::Late => return Err(Read::Late),
            };
            if !text.trim().is_empty() {
                let rtf = if has(f.rtf) { bytes(f.rtf, MAX_FORMAT).and_then(|b| utf8_text(&b)) } else { None };
                return Ok(Captured::Text { text, html: html().and_then(|h| page::without_address(&h)), rtf });
            }
        }
        // (an empty text can come with a picture)
        let mut why = if has(CF_UNICODETEXT) { skip("empty text") } else { skip("nothing kept") };
        for (fmt, png) in [(f.png, true), (CF_DIBV5, false), (CF_DIB, false)] {
            if has(fmt) {
                if !ask.images {
                    why = skip("pictures are not kept");
                    break;
                }
                return match read_format(fmt, MAX_RAW_IMAGE, false) {
                    Bytes::Here(data) => Ok(Captured::Image { data, png }),
                    Bytes::TooLarge => Err(skip("picture too large")),
                    Bytes::Late => Err(Read::Late),
                };
            }
        }
        // the page copied only HTML, or only a drawing (which is a text)
        if let Some(h) = html() {
            let text = page::text_of(&h);
            if !text.is_empty() {
                return Ok(Captured::Text { text, html: page::without_address(&h), rtf: None });
            }
        }
        if has(f.svg)
            && let Some(text) = bytes(f.svg, MAX_FORMAT).and_then(|b| utf8_text(&b)).filter(|t| !t.trim().is_empty())
        {
            return Ok(Captured::Text { text, html: None, rtf: None });
        }
        Err(why)
    }
}

/// The formats that keep a copy out of clipboard histories (Windows' Win+V, the cloud clipboard, and other
/// programs that watch the clipboard), each written with the value 0.
pub fn private_marks(f: &Formats) -> [u32; 3] {
    [f.exclude, f.include, f.upload]
}

/// What to put on the clipboard.
pub enum Put<'a> {
    Text { text: &'a str, html: Option<&'a str>, rtf: Option<&'a str> },
    Image { png: &'a [u8], dib: &'a [u8] },
    Files(&'a [String]),
}

unsafe fn set(fmt: u32, data: &[u8]) -> bool {
    unsafe {
        let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1)) else { return false };
        let p = GlobalLock(mem) as *mut u8;
        if p.is_null() {
            let _ = GlobalFree(Some(mem));
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        let _ = GlobalUnlock(mem);
        // the clipboard owns the memory from now on, unless it refused it
        if SetClipboardData(fmt, Some(HANDLE(mem.0))).is_err() {
            let _ = GlobalFree(Some(mem));
            return false;
        }
        true
    }
}

/// A text made by Plume (a snippet, the text of a picture) with the ends of line that texts have on Windows' clipboard:
/// some programs show the others on one line. A text copied elsewhere is given back as it came.
pub fn crlf(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\n', "\r\n")
}

fn wide_z(s: &str) -> Vec<u8> {
    s.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect()
}

fn bytes_z(s: &str) -> Vec<u8> {
    s.bytes().chain(Some(0)).collect()
}

/// Puts an item on the clipboard, for the window `hwnd` (which is how `read` knows it again). False if it could not.
/// `private`: marked so that clipboard histories (Windows' own, Plume's) leave it alone (a sensitive item; tests).
pub fn write_ex(hwnd: HWND, put: &Put, private: bool) -> bool {
    let f = formats();
    unsafe {
        let mut tries = 0;
        while OpenClipboard(Some(hwnd)).is_err() {
            tries += 1;
            if tries > 10 {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        let _ = EmptyClipboard();
        let ok = match put {
            Put::Text { text, html, rtf } => {
                let ok = set(CF_UNICODETEXT, &wide_z(text));
                if let Some(h) = html {
                    set(f.html, &bytes_z(h));
                }
                if let Some(r) = rtf {
                    set(f.rtf, &bytes_z(r));
                }
                ok
            }
            Put::Image { png, dib } => {
                let a = set(f.png, png);
                let b = set(CF_DIB, dib);
                a || b
            }
            Put::Files(list) => {
                let ok = set(CF_HDROP, &make_dropfiles(list));
                set(f.drop_effect, &1u32.to_le_bytes());
                ok
            }
        };
        if private {
            for fmt in private_marks(f) {
                set(fmt, &0u32.to_le_bytes());
            }
        }
        let _ = CloseClipboard();
        ok
    }
}

/// Everything on the clipboard, to put it back as it was (tests: the user's clipboard is theirs).
#[cfg(feature = "test-hook")]
pub mod saved {
    use super::*;
    use windows::Win32::Graphics::Gdi::{GetEnhMetaFileBits, HENHMETAFILE, SetEnhMetaFileBits};

    const CF_BITMAP: u32 = 2;
    const CF_METAFILEPICT: u32 = 3;
    const CF_PALETTE: u32 = 9;
    const CF_ENHMETAFILE: u32 = 14;

    #[derive(Debug, PartialEq)]
    pub struct Saved(pub Vec<(u32, Vec<u8>)>);

    /// Formats whose data is not memory (GDI objects, owner drawing): Windows rebuilds the usual ones.
    fn is_gdi(fmt: u32) -> bool {
        matches!(fmt, CF_BITMAP | CF_METAFILEPICT | CF_PALETTE | 0x80 | 0x82 | 0x83 | 0x8E) || (0x300..=0x3FF).contains(&fmt)
    }

    pub fn save(hwnd: HWND) -> Option<Saved> {
        unsafe {
            OpenClipboard(Some(hwnd)).ok()?;
            let mut out = Vec::new();
            let mut fmt = 0u32;
            loop {
                fmt = EnumClipboardFormats(fmt);
                if fmt == 0 {
                    break;
                }
                if fmt == CF_ENHMETAFILE {
                    if let Ok(h) = GetClipboardData(fmt) {
                        let emf = HENHMETAFILE(h.0);
                        let n = GetEnhMetaFileBits(emf, None);
                        let mut buf = vec![0u8; n as usize];
                        GetEnhMetaFileBits(emf, Some(&mut buf));
                        out.push((fmt, buf));
                    }
                    continue;
                }
                if is_gdi(fmt) {
                    continue;
                }
                if let Some(b) = bytes(fmt, 512 << 20) {
                    out.push((fmt, b));
                }
            }
            let _ = CloseClipboard();
            Some(Saved(out))
        }
    }

    pub fn restore(hwnd: HWND, s: &Saved) -> bool {
        unsafe {
            if OpenClipboard(Some(hwnd)).is_err() {
                return false;
            }
            let _ = EmptyClipboard();
            let mut ok = true;
            for (fmt, data) in &s.0 {
                if *fmt == CF_ENHMETAFILE {
                    let h = SetEnhMetaFileBits(data);
                    ok &= SetClipboardData(*fmt, Some(HANDLE(h.0))).is_ok();
                } else {
                    ok &= set(*fmt, data);
                }
            }
            let _ = CloseClipboard();
            ok
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links() {
        for s in ["https://example.com", " http://a.b/c?d=e ", "www.plume.app", "mailto:me@example.com", "ftp://host/file", "file:///C:/x.txt"] {
            assert!(is_link(s), "{s}");
            assert_eq!(kind_of_text(s), Kind::Link);
        }
        for s in ["", "hello", "https://", "see https://example.com", "www.", "www.nodot", "www.trailing.", "example.com"] {
            assert!(!is_link(s), "{s}");
        }
        assert_eq!(kind_of_text("two words"), Kind::Text);
    }

    #[test]
    fn private_formats() {
        assert!(!is_private(false, None, None, false));
        assert!(is_private(true, None, None, false));
        assert!(is_private(false, Some(0), None, false));
        assert!(!is_private(false, Some(1), Some(1), false));
        assert!(is_private(false, Some(1), Some(0), false));
        assert!(is_private(false, None, None, true));
    }

    #[test]
    fn dropfiles_round_trip() {
        let files = vec![r"C:\Users\me\a.txt".to_string(), r"D:\photos\été 2026.jpg".to_string()];
        let b = make_dropfiles(&files);
        assert_eq!(parse_dropfiles(&b), files);
        // ANSI list, as old programs give it
        let mut a = Vec::new();
        a.extend_from_slice(&20u32.to_le_bytes());
        a.extend_from_slice(&[0u8; 16]);
        a.extend_from_slice(b"C:\\x.txt\0C:\\y.txt\0\0");
        assert_eq!(parse_dropfiles(&a), vec![r"C:\x.txt", r"C:\y.txt"]);
        assert!(parse_dropfiles(b"short").is_empty());
    }

    #[test]
    fn texts() {
        let b = wide_z("héllo 👋");
        assert_eq!(utf16_text(&b), "héllo 👋");
        assert_eq!(utf8_text(b"Version:0.9\0junk").as_deref(), Some("Version:0.9"));
        assert!(utf8_text(&[0xff, 0xfe]).is_none());
        for (t, want) in [("a\nb", "a\r\nb"), ("a\r\nb", "a\r\nb"), ("a\r\n\nb\n", "a\r\n\r\nb\r\n"), ("a", "a")] {
            assert_eq!(crlf(t), want);
        }
    }

    /// A sensitive item put back is marked for every kind of clipboard watcher, not only Windows' own history: each
    /// mark alone already makes it private to a reader like ours.
    #[test]
    fn private_writes_carry_every_mark() {
        let f = formats();
        let marks = private_marks(f);
        assert!(marks.contains(&f.exclude), "other clipboard programs would keep it");
        assert!(marks.contains(&f.include) && marks.contains(&f.upload));
        for m in marks {
            let has = |x: u32| m == x;
            assert!(is_private(has(f.exclude), has(f.include).then_some(0), has(f.upload).then_some(0), false));
        }
    }

    /// A screenshot of three 4K screens is read whatever the "Largest picture" setting says: its PNG decides.
    #[test]
    fn large_screenshots_are_read() {
        const { assert!(MAX_RAW_IMAGE > 3 * 3840 * 2160 * 4 + 124) };
        const { assert!(MAX_RAW_IMAGE > 7680 * 4320 * 4 + 124) };
    }

    #[test]
    fn the_program_that_started_another() {
        let mut other =
            std::process::Command::new("cmd").args(["/c", "pause"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn().unwrap();
        let parent = parent_of(other.id());
        let _ = other.kill();
        let _ = other.wait();
        assert_eq!(parent, Some(std::process::id()));
        let me = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        assert_eq!(file_name(&path_of(std::process::id())), file_name(&me));
        assert_eq!((parent_of(u32::MAX), path_of(u32::MAX)), (None, String::new()));
    }

    #[test]
    fn registered_formats() {
        let f = formats();
        assert!(f.exclude >= 0xC000 && f.png >= 0xC000 && f.html != f.rtf);
    }
}
