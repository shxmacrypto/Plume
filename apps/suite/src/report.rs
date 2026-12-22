//! "Report a problem" (Settings › Repair): a problem or a suggestion, with a few words of the person's own, for the
//! Plume team's Discord. The dialog shows everything that would leave the PC: the person's words in their field, the
//! facts in the box below (for a problem, a plain text about this PC and its Plume apps; for a suggestion only the
//! versions and the language). **Send** posts exactly that to the Plume report relay (a Netlify Function of the
//! website, which holds the Discord webhook: the app never knows it), at most once every 30 seconds, on a background
//! thread with a time limit. Nothing is sent before that click. The old way stays: Copy, Save as a file (Downloads,
//! shown in Explorer), Open Discord (the invitation, in the browser).
//!
//! The relay's address: [`RELAY`]. PLUME_REPORT_URL replaces it for a test, only with a loopback address
//! (`http://127.0.0.1:<port>/…`); a test window (PLUME_SUITE_TEST_PORT set) without it never reaches the real address
//! and only notes what it would have sent.
//!
//! The text is in English whatever the interface's language (the people who read it read English), and never holds
//! the person's name, the PC's name, a path in the user's folder, a file name, history, accounts or serial numbers:
//! it only says versions, Windows, the display, the look and the hardware, then goes through [`scrub`] anyway.
//! The Plume apps keep no error or crash log, so there is none to add.
//!
//! Tests (a test-hook build with PLUME_SUITE_TEST_PORT): nothing reaches the clipboard, the browser or Explorer, the
//! hook notes what would have happened (`Hub::report_log`); the file is saved in PLUME_SUITE_REPORT_DIR, never in the
//! real Downloads folder.

use crate::{
    apps::ALL,
    i18n::fill,
    pages::tr,
    ui::{Hub, Id},
};
use plume_ui::{
    Align, Btn, Canvas, Cx, EditStyle, Font, PaintCx, St, lang,
    parts::{BTN_H, TITLE_H},
    rect,
};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    path::PathBuf,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1},
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW},
        System::{
            Com::CoTaskMemFree,
            Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW},
            SystemInformation::{GetLocalTime, GetPhysicallyInstalledSystemMemory, GlobalMemoryStatusEx, MEMORYSTATUSEX},
        },
        UI::{
            HiDpi::GetDpiForWindow,
            Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
        },
    },
    core::{HSTRING, w},
};

/// The Plume Discord's public invitation (it never expires; the same as on the website).
pub const DISCORD: &str = "https://discord.gg/dRdfgPbhkh";

/// What the report says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// yyyy-mm-dd
    pub date: String,
    pub suite: String,
    /// Each installed Plume app: its name and the version of its program (None: unreadable).
    pub apps: Vec<(String, Option<String>)>,
    pub windows: String,
    /// Windows' display scale of the hub's screen, and Plume's own interface size, in percent.
    pub display: u32,
    pub interface: u32,
    /// The interface's language: its English name and its code.
    pub lang: (String, String),
    pub theme: String,
    pub accent: String,
    pub glass: bool,
    /// Each graphics card: its name, its own memory and the memory of the PC it may share, in bytes.
    pub gpus: Vec<(String, u64, u64)>,
    pub ram: u64,
}

/// "12 GB", "512 MB", "31.8 GB".
pub fn size(bytes: u64) -> String {
    let gb = bytes as f64 / (1u64 << 30) as f64;
    if gb >= 1.0 {
        let r = (gb * 10.0).round() / 10.0;
        if r.fract() == 0.0 { format!("{r:.0} GB") } else { format!("{r:.1} GB") }
    } else {
        format!("{} MB", (bytes as f64 / (1u64 << 20) as f64).round())
    }
}

/// The report's text (English, one fact per line).
pub fn text(f: &Facts) -> String {
    let mut out = Vec::new();
    out.push(format!("Plume problem report, made on {}", f.date));
    out.push(String::new());
    out.push(format!("Plume Suite: {}", f.suite));
    if f.apps.is_empty() {
        out.push("Plume apps installed: none".into());
    } else {
        out.push(format!("Plume apps installed ({}):", f.apps.len()));
        for (name, v) in &f.apps {
            out.push(format!("- {name} {}", v.as_deref().unwrap_or("(version unknown)")));
        }
    }
    out.push(format!("Windows: {}", f.windows));
    out.push(format!("Display scale: {}%", f.display));
    out.push(format!("Plume interface size: {}%", f.interface));
    out.push(format!("App language: {} ({})", f.lang.0, f.lang.1));
    out.push(format!("Look: theme {}, accent {}, glass {}", f.theme, f.accent, if f.glass { "on" } else { "off" }));
    if f.gpus.is_empty() {
        out.push("Graphics card: unknown".into());
    }
    for (name, own, shared) in &f.gpus {
        out.push(format!("Graphics card: {name} ({} of its own memory, {} shared)", size(*own), size(*shared)));
    }
    out.push(format!("Memory (RAM): {}", if f.ram > 0 { size(f.ram) } else { "unknown".into() }));
    let mut s = out.join("\n");
    s.push('\n');
    s
}

/// What goes with a suggestion: only what helps to read it (the versions and the language), in English.
pub fn idea_text(f: &Facts) -> String {
    format!("Plume suggestion, made on {}\n\nPlume Suite: {}\nWindows: {}\nApp language: {} ({})\n", f.date, f.suite, f.windows, f.lang.0, f.lang.1)
}

/// What must never be in a report: the user's folder, their name, the PC's name.
#[derive(Clone, Debug, Default)]
pub struct Private {
    pub profile: Option<String>,
    pub user: Option<String>,
    pub pc: Option<String>,
}

impl Private {
    pub fn of_this_pc() -> Private {
        let env = |k: &str| std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        Private { profile: env("USERPROFILE"), user: env("USERNAME"), pc: env("COMPUTERNAME") }
    }
}

/// `find` (ASCII letters in any case) in `s`, from `from`: its byte position.
fn find_nocase(s: &str, find: &str, from: usize) -> Option<usize> {
    if find.is_empty() {
        return None;
    }
    let (hay, needle) = (s.as_bytes(), find.as_bytes());
    (from..=hay.len().saturating_sub(needle.len())).find(|&i| {
        s.is_char_boundary(i) && hay.len() >= i + needle.len() && hay[i..i + needle.len()].eq_ignore_ascii_case(needle) && s.is_char_boundary(i + needle.len())
    })
}

/// Replaces every `find` (any case) by `by`; `whole`: only where it is not part of a longer word or name.
fn replace_nocase(s: &str, find: &str, by: &str, whole: bool) -> String {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-');
    let mut out = String::with_capacity(s.len());
    let mut at = 0;
    let mut from = 0;
    while let Some(i) = find_nocase(s, find, from) {
        let end = i + find.len();
        if whole && (word(s[..i].chars().next_back()) || word(s[end..].chars().next())) {
            from = i + s[i..].chars().next().map_or(1, |c| c.len_utf8());
            continue;
        }
        out.push_str(&s[at..i]);
        out.push_str(by);
        at = end;
        from = end;
    }
    out.push_str(&s[at..]);
    out
}

/// Takes out of a text what would say who or where: the user's folder (written `%USERPROFILE%`, with `\` or `/`,
/// and any `X:\Users\<name>`), the user's name, the PC's name and e-mail addresses.
pub fn scrub(text: &str, p: &Private) -> String {
    let mut s = text.to_string();
    if let Some(home) = p.profile.as_deref().map(|h| h.trim_end_matches(['\\', '/'])).filter(|h| h.len() > 3) {
        s = replace_nocase(&s, home, "%USERPROFILE%", false);
        s = replace_nocase(&s, &home.replace('\\', "/"), "%USERPROFILE%", false);
    }
    // any other user folder: X:\Users\<name>
    let mut out = String::with_capacity(s.len());
    let mut rest = s.as_str();
    // (the first one of either kind)
    while let Some(i) = [":\\users\\", ":/users/"].iter().filter_map(|p| find_nocase(rest, p, 0)).min() {
        let drive = i.checked_sub(1).filter(|&d| rest.as_bytes()[d].is_ascii_alphabetic());
        let Some(d) = drive else {
            out.push_str(&rest[..i + 1]);
            rest = &rest[i + 1..];
            continue;
        };
        out.push_str(&rest[..d]);
        out.push_str("%USERPROFILE%");
        let after = &rest[i + 8..];
        // the name goes up to the next separator, spaces included ("Jean Paul"); with no separator, to the first space
        let stop = after.find(['\\', '/', '"', '\'', ':', '\n', '\r', '\t', ';', ',', ')']).unwrap_or(after.len());
        let end = if after[stop..].starts_with(['\\', '/']) { stop } else { after[..stop].find(' ').unwrap_or(stop) };
        rest = &after[end..];
    }
    out.push_str(rest);
    s = out;
    // names (at least two letters, as whole words)
    if let Some(pc) = p.pc.as_deref().filter(|n| n.chars().count() >= 2) {
        s = replace_nocase(&s, pc, "<this PC>", true);
    }
    if let Some(user) = p.user.as_deref().filter(|n| n.chars().count() >= 2) {
        s = replace_nocase(&s, user, "<user>", true);
    }
    // e-mail addresses
    let mut out = Vec::new();
    for line in s.split('\n') {
        let words: Vec<String> = line
            .split(' ')
            .map(|w| {
                let (local, domain) = w.split_once('@').unwrap_or(("", ""));
                if !local.is_empty() && domain.contains('.') && !domain.starts_with('.') { "<e-mail>".to_string() } else { w.to_string() }
            })
            .collect();
        out.push(words.join(" "));
    }
    out.join("\n")
}

// ───────────────────────── what this PC says ─────────────────────────

fn today() -> String {
    let t = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}

fn hklm_text(key: &str, name: &str) -> Option<String> {
    let mut buf = [0u16; 512];
    let mut bytes = size_of_val(&buf) as u32;
    let r = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut bytes))
    };
    r.is_ok().then(|| String::from_utf16_lossy(&buf[..(bytes as usize / 2).min(buf.len())]).trim_end_matches('\0').trim().to_string()).filter(|s| !s.is_empty())
}

fn hklm_dword(key: &str, name: &str) -> Option<u32> {
    let mut v = 0u32;
    let mut bytes = 4u32;
    let r = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as _), Some(&mut bytes))
    };
    r.is_ok().then_some(v)
}

/// "Windows 11 Home 25H2 (build 26100.2605)" (read only from the registry).
fn windows_version() -> String {
    let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let build = hklm_text(key, "CurrentBuildNumber").or_else(|| hklm_text(key, "CurrentBuild")).unwrap_or_default();
    let number: u32 = build.parse().unwrap_or(0);
    let mut name = hklm_text(key, "ProductName").unwrap_or_else(|| "Windows".into());
    // Windows 11 still calls itself "Windows 10" there
    if number >= 22000 {
        name = name.replace("Windows 10", "Windows 11");
    }
    let release = hklm_text(key, "DisplayVersion").or_else(|| hklm_text(key, "ReleaseId"));
    let ubr = hklm_dword(key, "UBR").map(|u| format!(".{u}")).unwrap_or_default();
    let mut s = name;
    if let Some(r) = release {
        s = format!("{s} {r}");
    }
    if !build.is_empty() {
        s = format!("{s} (build {build}{ubr})");
    }
    s
}

/// The version written in a program ("1.6.0"; a fourth number only when it is not 0).
fn exe_version(exe: &std::path::Path) -> Option<String> {
    let name = HSTRING::from(exe);
    unsafe {
        let n = GetFileVersionInfoSizeW(&name, None);
        if n == 0 {
            return None;
        }
        let mut data = vec![0u8; n as usize];
        GetFileVersionInfoW(&name, None, n, data.as_mut_ptr() as _).ok()?;
        let mut p: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut len = 0u32;
        if !VerQueryValueW(data.as_ptr() as _, w!("\\"), &mut p, &mut len).as_bool() || p.is_null() || (len as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let fi = &*(p as *const VS_FIXEDFILEINFO);
        let (a, b, c, d) = (fi.dwFileVersionMS >> 16, fi.dwFileVersionMS & 0xffff, fi.dwFileVersionLS >> 16, fi.dwFileVersionLS & 0xffff);
        if (a, b, c, d) == (0, 0, 0, 0) {
            return None;
        }
        Some(if d == 0 { format!("{a}.{b}.{c}") } else { format!("{a}.{b}.{c}.{d}") })
    }
}

fn gpus() -> Vec<(String, u64, u64)> {
    let mut out: Vec<(String, u64, u64)> = Vec::new();
    unsafe {
        let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else { return out };
        let mut i = 0;
        while let Ok(a) = f.EnumAdapters1(i) {
            i += 1;
            let Ok(d) = a.GetDesc1() else { continue };
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let name = String::from_utf16_lossy(&d.Description[..d.Description.iter().position(|&c| c == 0).unwrap_or(d.Description.len())]).trim().to_string();
            // (the same card can be listed once per screen it drives)
            if !name.is_empty() && !out.iter().any(|(n, ..)| *n == name) {
                out.push((name, d.DedicatedVideoMemory as u64, d.SharedSystemMemory as u64));
            }
        }
    }
    out
}

fn ram() -> u64 {
    let mut kb = 0u64;
    if unsafe { GetPhysicallyInstalledSystemMemory(&mut kb) }.is_ok() && kb > 0 {
        return kb * 1024;
    }
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() { m.ullTotalPhys } else { 0 }
}

/// The English name of a language of Plume.
pub fn english_name(l: lang::Lang) -> &'static str {
    use lang::Lang::*;
    match l {
        En => "English",
        Fr => "French",
        Es => "Spanish",
        De => "German",
        It => "Italian",
        Pt => "Portuguese",
        Nl => "Dutch",
        Pl => "Polish",
        Tr => "Turkish",
        Ja => "Japanese",
        Zh => "Chinese (Simplified)",
    }
}

/// Everything the report says, read now.
pub fn gather(hub: &Hub) -> Facts {
    // the look in effect (the settings file, or the test variables that replace it)
    let choice = plume_ui::look::hub();
    let l = lang::current();
    let f = Facts {
        date: today(),
        suite: plume_update::SUITE_VERSION.into(),
        apps: ALL.iter().enumerate().filter(|(i, _)| hub.installed[*i]).map(|(_, a)| (a.name().to_string(), exe_version(&a.exe()))).collect(),
        windows: windows_version(),
        display: (unsafe { GetDpiForWindow(hub.win.hwnd) }.max(96) * 100).div_ceil(96),
        interface: (plume_ui::look::scale() * 100.0).round() as u32,
        lang: (english_name(l).into(), l.code().into()),
        theme: match choice.mode {
            plume_ui::look::Mode::System => format!("system ({} now)", if hub.theme.dark { "dark" } else { "light" }),
            m => m.code().into(),
        },
        accent: choice.accent.code().unwrap_or_else(|| "default".into()),
        glass: choice.glass,
        gpus: gpus(),
        ram: ram(),
    };
    if testing() && std::env::var_os("PLUME_SUITE_REPORT_SAMPLE").is_some() { sample(f) } else { f }
}

/// For the pictures of the website and of the what's new screen (a test window with PLUME_SUITE_REPORT_SAMPLE): the
/// facts of an invented PC, so that no picture shows the PC it was taken on.
fn sample(f: Facts) -> Facts {
    let apps = ["Plume Web", "Plume FEx", "Plume Music", "Plume Calendar", "Plume Notepad", "Plume Backup"];
    Facts {
        apps: apps.iter().map(|a| (a.to_string(), Some(f.suite.clone()))).collect(),
        windows: "Windows 11 Home 25H2 (build 26200.7000)".into(),
        gpus: vec![("Example Graphics 4060".into(), 8 << 30, 8 << 30)],
        ram: 16 << 30,
        ..f
    }
}

/// The facts of this PC as the dialog shows them: for a problem, then for a suggestion.
pub fn make(hub: &Hub) -> (String, String) {
    let f = gather(hub);
    let p = Private::of_this_pc();
    (scrub(&text(&f), &p), scrub(&idea_text(&f), &p))
}

/// A test window: nothing reaches the clipboard, the browser, Explorer or the real Downloads folder.
/// (One test, t_hub_report_real.py, asks for the real thing with PLUME_SUITE_REPORT_REAL: the real clipboard, a real
/// file and Explorer.)
fn testing() -> bool {
    cfg!(feature = "test-hook") && std::env::var_os("PLUME_SUITE_TEST_PORT").is_some() && std::env::var_os("PLUME_SUITE_REPORT_REAL").is_none()
}

/// Where "Save as a file" writes: PLUME_SUITE_REPORT_DIR, else the Downloads folder (never in a test window).
fn save_dir() -> Option<PathBuf> {
    // (a test build only: the published hub says it saved in Downloads, and it does)
    if cfg!(feature = "test-hook")
        && let Some(d) = std::env::var_os("PLUME_SUITE_REPORT_DIR").filter(|d| !d.is_empty())
    {
        return Some(PathBuf::from(d));
    }
    if testing() {
        return None;
    }
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

/// The name of the saved file.
pub fn file_name(date: &str) -> String {
    format!("plume-report-{date}.txt")
}

// ───────────────────────── sending ─────────────────────────

/// The Plume report relay (tools/REPORT-RELAY.md in the website's folder).
pub const RELAY: &str = "https://plumeweb.netlify.app/api/report";
/// The timer that watches a send's time limit.
pub const SEND_TIMER: usize = 9;
/// At most one send every 30 seconds from this hub.
pub const EVERY: Duration = Duration::from_secs(30);
/// The person's words: at most this many characters (the relay refuses more).
pub const MAX_WORDS: usize = 1500;

thread_local! {
    /// When this hub last sent (or tried to).
    static LAST_SEND: Cell<Option<Instant>> = const { Cell::new(None) };
    /// The send under way: an answer that comes for an older one (given up after its time limit) is ignored.
    static SEND_GEN: Cell<u64> = const { Cell::new(0) };
}

/// Where Send posts: the relay; PLUME_REPORT_URL instead, only with a loopback address; nowhere in a test window
/// without it (None: the hub only notes what it would have sent).
pub fn relay_url() -> Option<String> {
    let test_window = cfg!(feature = "test-hook") && std::env::var_os("PLUME_SUITE_TEST_PORT").is_some();
    relay_for(std::env::var("PLUME_REPORT_URL").ok().as_deref(), test_window)
}

/// [`relay_url`] from what it reads. Only a test build's test window sends nowhere: a published hub started with
/// PLUME_SUITE_TEST_PORT (the update-chain test does it for its window mark) still sends what it says it sent.
fn relay_for(report_url: Option<&str>, test_window: bool) -> Option<String> {
    if let Some(u) = report_url.filter(|u| loopback(u)) {
        return Some(u.to_string());
    }
    (!test_window).then(|| RELAY.to_string())
}

/// `http://127.0.0.1:<port>/…` and nothing else.
fn loopback(u: &str) -> bool {
    u.strip_prefix("http://127.0.0.1:").and_then(|r| r.split_once('/')).is_some_and(|(port, _)| port.parse::<u16>().is_ok())
}

/// The time allowed to the relay: 15 s for each step (connect, send, answer), 20 s in all. A test window may
/// shorten both with PLUME_REPORT_TIMEOUT_MS.
fn limits() -> (u32, Duration) {
    let test = (cfg!(feature = "test-hook") && std::env::var_os("PLUME_SUITE_TEST_PORT").is_some())
        .then(|| std::env::var("PLUME_REPORT_TIMEOUT_MS").ok().and_then(|v| v.parse::<u32>().ok()))
        .flatten()
        .filter(|&ms| (200..=60_000).contains(&ms));
    match test {
        Some(ms) => (ms, Duration::from_millis(ms as u64 + 1000)),
        None => (15_000, Duration::from_secs(20)),
    }
}

/// What the person sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Problem,
    Idea,
}

impl Kind {
    pub fn code(self) -> &'static str {
        match self {
            Kind::Problem => "problem",
            Kind::Idea => "idea",
        }
    }
}

/// Why a send did not go (or was not tried).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// no connection to the relay
    Offline,
    /// no answer within the time limit
    Slow,
    /// 429: too many reports right now
    TooMany,
    /// 503: the relay is switched off
    Off,
    /// any other answer
    Refused,
    /// a suggestion without words
    Empty,
    /// more than MAX_WORDS characters
    TooLong,
    /// less than 30 s since the last send: the seconds left
    Wait(u64),
}

/// Where the Send button is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sending {
    Idle,
    Busy,
    Sent,
    Failed(Why),
}

impl Sending {
    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    pub fn code(self) -> String {
        match self {
            Sending::Idle => "idle".into(),
            Sending::Busy => "sending".into(),
            Sending::Sent => "sent".into(),
            Sending::Failed(w) => format!("failed:{}", format!("{w:?}").to_lowercase()),
        }
    }

    /// The sentence the dialog shows (None: nothing to say).
    pub fn sentence(self) -> Option<String> {
        let s = match self {
            Sending::Idle => return None,
            Sending::Busy => tr("Sending…").to_string(),
            Sending::Sent => tr("Sent. Thank you! The Plume team will read it on Discord.").to_string(),
            Sending::Failed(Why::Offline) => {
                tr("Could not reach the Plume server. Check your internet connection, or copy the report and post it on Discord.").to_string()
            }
            Sending::Failed(Why::Slow) => {
                tr("The Plume server did not answer in time. Try again later, or copy the report and post it on Discord.").to_string()
            }
            Sending::Failed(Why::TooMany) => {
                tr("Too many reports are being sent right now. Try again in a few minutes, or copy the report and post it on Discord.").to_string()
            }
            Sending::Failed(Why::Off) => tr("Sending is switched off for now. Copy the report and post it on Discord instead.").to_string(),
            Sending::Failed(Why::Refused) => tr("The Plume server refused the report. Copy it and post it on Discord instead.").to_string(),
            Sending::Failed(Why::Empty) => tr("Write a few words about your suggestion first.").to_string(),
            Sending::Failed(Why::TooLong) => fill(tr("Your text is too long: at most {n} characters."), &[("n", &MAX_WORDS.to_string())]),
            Sending::Failed(Why::Wait(s)) => fill(tr("Wait {s} s before sending again."), &[("s", &s.to_string())]),
        };
        Some(s)
    }
}

/// What the relay's answer means.
pub fn outcome(r: &Result<plume_update::Posted, plume_update::PostFail>) -> Sending {
    use plume_update::PostFail;
    match r {
        Ok(p) if (200..300).contains(&p.status) => {
            let ok = serde_json::from_slice::<Value>(&p.body).ok().is_some_and(|v| v["ok"] == Value::Bool(true));
            if ok { Sending::Sent } else { Sending::Failed(Why::Refused) }
        }
        Ok(p) if p.status == 429 => Sending::Failed(Why::TooMany),
        Ok(p) if p.status == 503 => Sending::Failed(Why::Off),
        Ok(_) => Sending::Failed(Why::Refused),
        Err(PostFail::Timeout) => Sending::Failed(Why::Slow),
        Err(PostFail::Offline | PostFail::Other(_)) => Sending::Failed(Why::Offline),
    }
}

/// The JSON Send posts: the kind, the person's words, the facts shown, the version, the language, and the report's
/// id (None: not made yet, for the test hook's view before the first click).
pub fn body(kind: Kind, words: &str, facts: &str, version: &str, lang: &str, id: Option<&str>) -> String {
    let mut b = json!({ "kind": kind.code(), "message": words.trim(), "report": facts, "version": version, "lang": lang });
    if let Some(id) = id {
        b["id"] = Value::from(id);
    }
    b.to_string()
}

/// A report's id: 32 hexadecimal characters from Windows' random source. It names this one message so that the
/// relay can tell a request Windows sent again by itself (a cut connection) from a new message; it says nothing
/// about the person or the PC and is not shown.
pub fn new_id() -> String {
    use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
    let mut b = [0u8; 16];
    if unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_err() {
        // (never seen; still unique enough to tell two messages apart)
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let h = <sha2::Sha256 as sha2::Digest>::digest(format!("{t}-{}", std::process::id()).as_bytes());
        b.copy_from_slice(&h[..16]);
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// What Copy and Save as a file give: the person's words (when there are), then the facts, as the dialog shows them.
pub fn composed(words: &str, facts: &str) -> String {
    let w = words.trim();
    if w.is_empty() { facts.to_string() } else { format!("{w}\n\n{facts}") }
}

/// The dialog that is open.
pub struct Dialog {
    /// The facts for a problem, and for a suggestion.
    pub text: String,
    pub short: String,
    pub kind: Kind,
    /// The person's words (the field's text).
    pub words: String,
    /// The id of the message being sent: made at the first click on Send, kept for every request of that same
    /// message (a second click after a failure included), forgotten when the message changes (its kind or its words)
    /// and with the dialog.
    pub id: Option<String>,
    pub sending: Sending,
    started: Option<Instant>,
    /// The field is to be shown at the next image (it opens with the dialog).
    field_pending: bool,
    pub scroll: f32,
    room: f32,
}

impl Dialog {
    /// The facts that go with the kind chosen.
    pub fn facts(&self) -> &str {
        if self.kind == Kind::Idea { &self.short } else { &self.text }
    }
}

impl Hub {
    pub fn open_report(&mut self, cx: &mut Cx) {
        let (text, short) = make(self);
        self.report = Some(Dialog {
            text,
            short,
            kind: Kind::Problem,
            words: String::new(),
            id: None,
            sending: Sending::Idle,
            started: None,
            field_pending: true,
            scroll: 0.0,
            room: 0.0,
        });
        self.hover = None;
        cx.repaint();
    }

    /// Closes the dialog and its text field.
    pub fn close_report(&mut self, cx: &mut Cx) {
        if self.report.take().is_some() {
            SEND_GEN.with(|g| g.set(g.get() + 1));
            cx.timer(SEND_TIMER, None);
            cx.after(|w| {
                w.edit_set_text("");
                w.edit_hide();
            });
        }
        cx.repaint();
    }

    fn report_note(&mut self, what: &str, detail: Value) {
        self.report_log.push(json!({ "what": what, "detail": detail }));
    }

    /// The person typed in the field.
    pub fn report_words(&mut self, words: String, cx: &mut Cx) {
        if let Some(d) = &mut self.report {
            if d.words != words {
                // other words are another message: a new id at its Send, and a sent message can be followed by it
                d.id = None;
                if d.sending == Sending::Sent {
                    d.sending = Sending::Idle;
                }
            }
            d.words = words;
            // a sentence about the words themselves goes away once they change
            if matches!(d.sending, Sending::Failed(Why::Empty | Why::TooLong)) {
                d.sending = Sending::Idle;
            }
            cx.repaint();
        }
    }

    /// Send: checks the words and the 30 seconds, then posts on a background thread.
    pub fn report_send(&mut self, cx: &mut Cx) {
        let Some(d) = &mut self.report else { return };
        if matches!(d.sending, Sending::Busy | Sending::Sent) {
            return;
        }
        let words = d.words.trim().to_string();
        if d.kind == Kind::Idea && words.is_empty() {
            d.sending = Sending::Failed(Why::Empty);
            cx.repaint();
            return;
        }
        if words.chars().count() > MAX_WORDS {
            d.sending = Sending::Failed(Why::TooLong);
            cx.repaint();
            return;
        }
        if let Some(at) = LAST_SEND.with(|l| l.get())
            && at.elapsed() < EVERY
        {
            d.sending = Sending::Failed(Why::Wait((EVERY - at.elapsed()).as_secs() + 1));
            cx.repaint();
            return;
        }
        let id = d.id.get_or_insert_with(new_id).clone();
        let payload = body(d.kind, &words, d.facts(), plume_update::SUITE_VERSION, lang::current().code(), Some(&id));
        LAST_SEND.with(|l| l.set(Some(Instant::now())));
        let ticket = SEND_GEN.with(|g| {
            g.set(g.get() + 1);
            g.get()
        });
        let url = relay_url();
        d.sending = Sending::Busy;
        d.started = Some(Instant::now());
        if testing() || url.as_deref().is_some_and(loopback) {
            self.report_note("send", json!({ "url": url, "body": payload }));
        }
        let Some(url) = url else {
            // a test window without a test relay: noted above, nothing leaves the PC
            if let Some(d) = &mut self.report {
                d.sending = Sending::Sent;
            }
            cx.repaint();
            return;
        };
        let (step_ms, _) = limits();
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let agent = format!("PlumeSuite/{} (report)", plume_update::SUITE_VERSION);
            let r = plume_update::http_post(&url, payload.as_bytes(), "application/json", &agent, step_ms);
            let status = r.as_ref().ok().map(|p| p.status);
            let got = outcome(&r);
            sender.send(move |h, cx| {
                if let Some(hub) = h.as_any().downcast_mut::<Hub>() {
                    hub.report_answer(ticket, got, status, cx);
                }
            });
        });
        cx.timer(SEND_TIMER, Some(250));
        cx.repaint();
    }

    /// The relay answered (or the network gave up).
    fn report_answer(&mut self, ticket: u64, got: Sending, status: Option<u32>, cx: &mut Cx) {
        if SEND_GEN.with(|g| g.get()) != ticket {
            return;
        }
        if testing() || relay_url().as_deref().is_some_and(loopback) {
            self.report_note("send-answer", json!({ "status": status, "sending": got.code() }));
        }
        if let Some(d) = &mut self.report
            && d.sending == Sending::Busy
        {
            d.sending = got;
            d.started = None;
        }
        cx.timer(SEND_TIMER, None);
        cx.repaint();
    }

    /// Every quarter of a second while sending: past the time limit, the send is given up.
    pub fn report_tick(&mut self, cx: &mut Cx) {
        let (_, all) = limits();
        match &mut self.report {
            Some(d) if d.sending == Sending::Busy => {
                if d.started.is_some_and(|s| s.elapsed() > all) {
                    d.sending = Sending::Failed(Why::Slow);
                    d.started = None;
                    // (its answer, if it ever comes, is ignored)
                    SEND_GEN.with(|g| g.set(g.get() + 1));
                    cx.timer(SEND_TIMER, None);
                    cx.repaint();
                }
            }
            _ => cx.timer(SEND_TIMER, None),
        }
    }

    pub fn report_act(&mut self, id: Id, cx: &mut Cx) {
        let Some(text) = self.report.as_ref().map(|d| composed(&d.words, d.facts())) else { return };
        match id {
            Id::ReportSend => self.report_send(cx),
            Id::ReportProblem | Id::ReportIdea => {
                if let Some(d) = &mut self.report
                    && d.sending != Sending::Busy
                {
                    let kind = if id == Id::ReportIdea { Kind::Idea } else { Kind::Problem };
                    if kind != d.kind {
                        d.kind = kind;
                        d.id = None;
                        d.scroll = 0.0;
                        // a new kind is a new message: it can be sent (the 30 seconds still count)
                        if d.sending != Sending::Busy {
                            d.sending = Sending::Idle;
                        }
                    }
                }
            }
            Id::ReportCopy => {
                let ok = if testing() {
                    self.report_note("copy", Value::from(text.clone()));
                    true
                } else {
                    self.win.copy_text(&text.replace('\n', "\r\n"))
                };
                let said = if ok { tr("Copied to the clipboard.") } else { tr("Could not copy to the clipboard.") };
                self.say(said.to_string(), cx);
            }
            Id::ReportSave => {
                let name = file_name(&today());
                let r = save_dir().ok_or_else(|| "no folder".to_string()).and_then(|dir| {
                    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                    let path = dir.join(&name);
                    std::fs::write(&path, text.as_bytes()).map_err(|e| e.to_string())?;
                    Ok(path)
                });
                match r {
                    Ok(path) => {
                        if testing() {
                            self.report_note("save", json!({ "path": path.to_string_lossy(), "explorer": true }));
                        } else {
                            // Explorer opens on the Downloads folder with the file selected
                            use std::os::windows::process::CommandExt;
                            let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
                        }
                        self.say(fill(tr("Saved in your Downloads folder: {file}"), &[("file", &name)]), cx);
                    }
                    Err(e) => {
                        if testing() {
                            self.report_note("save-failed", Value::from(e.clone()));
                        }
                        self.say(fill(tr("Could not save the report: {e}"), &[("e", &e)]), cx);
                    }
                }
            }
            Id::ReportDiscord => {
                if testing() {
                    self.report_note("discord", Value::from(DISCORD));
                } else {
                    self.win.open(DISCORD);
                }
            }
            Id::ReportClose => self.close_report(cx),
            _ => {}
        }
        cx.repaint();
    }

    /// The wheel over the dialog scrolls its text.
    pub fn report_wheel(&mut self, dy: f32) {
        if let Some(d) = &mut self.report {
            d.scroll = (d.scroll - dy * 60.0).clamp(0.0, d.room);
        }
    }

    /// A card over the dimmed window: the title, what is sent and when, the kind, the person's words (a real text
    /// field of Windows), the facts (they scroll), what became of the send, the buttons.
    pub fn paint_report(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let Some((facts, scroll, kind, sending, pending, words)) =
            self.report.as_ref().map(|d| (d.facts().to_string(), d.scroll, d.kind, d.sending, d.field_pending, d.words.clone()))
        else {
            return;
        };
        let t = self.theme.clone();
        let w = (cx.w - 48.0).clamp(200.0, 640.0);
        let h = (cx.h - TITLE_H - 32.0).clamp(240.0, 680.0);
        let veil = c.veil(cx.w, cx.h, &"report");
        self.hits.add(rect(0.0, 0.0, cx.w, cx.h), Id::DialogDim);
        let card = c.sheet_at(rect(((cx.w - w) / 2.0).round(), (TITLE_H + ((cx.h - TITLE_H - h) / 2.0).max(16.0)).round(), w, h), veil);
        let (ix, iw) = (card.x + 24.0, w - 48.0);
        let mut y = card.y + 22.0;
        let title = if kind == Kind::Idea { tr("Make a suggestion") } else { tr("Report a problem") };
        c.text(title, rect(ix, y, iw, 24.0), Font::Large, t.t1, Align::Left);
        y += 30.0;
        let line = tr("Sent only when you press Send, to the Plume team's Discord. No name, no file: only your words and what is shown below.");
        let lh = c.text_height(line, iw, Font::Small);
        c.text_block(line, rect(ix, y, iw, lh), Font::Small, t.t2);
        y += lh + 12.0;

        // a problem or a suggestion
        let labels = [tr("A problem"), tr("A suggestion")];
        let ids = [Id::ReportProblem, Id::ReportIdea];
        let hot = ids.iter().position(|id| self.hover == Some(*id));
        let r = rect(ix, y, c.choices_w(&labels).min(iw), 32.0);
        for (q, id) in c.choices(r, &labels, (kind == Kind::Idea) as usize, hot, &ids).into_iter().zip(ids) {
            self.hits.add(q, id);
        }
        y += 32.0 + 14.0;

        // the buttons, on more rows when they do not fit; Close on the right of the last row
        let send_label = match sending {
            Sending::Busy => tr("Sending…"),
            Sending::Sent => tr("Sent"),
            _ => tr("Send"),
        };
        let can_send = !matches!(sending, Sending::Busy | Sending::Sent);
        let buttons = [
            (send_label, true, Id::ReportSend),
            (tr("Copy"), false, Id::ReportCopy),
            (tr("Save as a file"), false, Id::ReportSave),
            (tr("Open Discord"), false, Id::ReportDiscord),
            (tr("Close"), false, Id::ReportClose),
        ];
        let widths: Vec<f32> = buttons.iter().map(|b| c.btn_w(&Btn::new(b.0)).min(iw)).collect();
        let (mut bx, mut row) = (0.0, 0);
        let mut places = Vec::new();
        for bw in &widths {
            if bx > 0.0 && bx + bw > iw {
                bx = 0.0;
                row += 1;
            }
            places.push((bx, row));
            bx += bw + 10.0;
        }
        let rows = row + 1;
        let bh = rows as f32 * BTN_H + (rows - 1) as f32 * 10.0;
        let top = card.bottom() - 22.0 - bh;
        // what became of the send, above the buttons
        let said = sending.sentence();
        let sh = said.as_deref().map_or(0.0, |s| c.text_height(s, iw, Font::Small) + 10.0);
        let below = top - sh;

        // the person's words: a label, then the field (it gives room to the facts in a low window)
        let label = if kind == Kind::Idea { tr("Your suggestion") } else { tr("What happened? (optional)") };
        c.text(label, rect(ix, y, iw, 18.0), Font::SmallBold, t.t2, Align::Left);
        y += 22.0;
        let room = below - 12.0 - y - (22.0 + 40.0 + 12.0);
        let fh = room.clamp(44.0, 96.0);
        let field = rect(ix, y, iw, fh);
        c.field(field, label, self.win.edit_visible(), St::default(), &"report-words");
        let inner = field.inset_xy(10.0, 8.0);
        if pending {
            let st = EditStyle { fg: t.t1, bg: t.fill.over(t.solid), size: 13.0, select: None, placeholder: String::new(), password: false, multiline: true };
            self.win.edit_show(inner, &words, &st);
            if let Some(d) = &mut self.report {
                d.field_pending = false;
            }
        } else {
            self.win.edit_place(inner);
        }
        y += fh + 12.0;

        // the facts that go with the words
        c.text(tr("Sent with your words:"), rect(ix, y, iw, 18.0), Font::SmallBold, t.t2, Align::Left);
        y += 22.0;
        let tbox = rect(ix, y, iw, (below - 12.0 - y).max(40.0));
        c.fill_round(tbox, 11.0, t.fill.fade(0.6));
        c.stroke_round(tbox, 11.0, t.sep, 1.0);
        let inner = tbox.inset_xy(14.0, 10.0);
        let th = c.text_height(&facts, inner.w - 8.0, Font::Small);
        let room = (th - inner.h).max(0.0);
        let scroll = scroll.min(room);
        c.clip(inner);
        c.text_block(&facts, rect(inner.x, inner.y - scroll, inner.w - 8.0, th), Font::Small, t.t1);
        c.unclip();
        c.scroll_bar(tbox.inset_xy(0.0, 6.0), th + tbox.h - 12.0 - inner.h, scroll, St::default(), &"report-facts");
        if let Some(d) = &mut self.report {
            d.room = room;
            d.scroll = scroll;
        }
        if let Some(s) = said.as_deref() {
            let ink = match sending {
                Sending::Sent => t.green,
                Sending::Busy => t.t2,
                _ => t.red,
            };
            c.text_block(s, rect(ix, below, iw, sh - 10.0), Font::Small, ink);
        }
        let last = places.last().map_or(0, |p| p.1);
        for (k, (label, primary, id)) in buttons.into_iter().enumerate() {
            let (bx, r) = places[k];
            // Close goes to the right end of its row
            let bx = if id == Id::ReportClose && r == last { iw - widths[k] } else { bx };
            let id = if id == Id::ReportSend && !can_send { None } else { Some(id) };
            self.button(c, rect(ix + bx, top + r as f32 * 42.0, widths[k], BTN_H), label, primary, id);
        }
    }

    /// For the test hook.
    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    pub fn report_state(&self) -> Value {
        let d = self.report.as_ref();
        json!({
            "open": d.is_some(),
            "text": d.map(|d| d.text.clone()),
            "short": d.map(|d| d.short.clone()),
            "kind": d.map(|d| d.kind.code()),
            "words": d.map(|d| d.words.clone()),
            "facts": d.map(|d| d.facts().to_string()),
            "composed": d.map(|d| composed(&d.words, d.facts())),
            "body": d.map(|d| body(d.kind, &d.words, d.facts(), plume_update::SUITE_VERSION, lang::current().code(), d.id.as_deref())),
            "id": d.and_then(|d| d.id.clone()),
            "sending": d.map(|d| d.sending.code()),
            "sentence": d.and_then(|d| d.sending.sentence()),
            "field": self.win.edit_visible(),
            "field_text": self.win.edit_text(),
            "scroll": d.map(|d| d.scroll),
            "log": self.report_log,
            "discord": DISCORD,
            "relay": relay_url(),
            "file_name": file_name(&today()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sam() -> Private {
        Private { profile: Some(r"C:\Users\marta".into()), user: Some("marta".into()), pc: Some("DESKTOP-AB12CDE".into()) }
    }

    #[test]
    fn only_a_test_window_sends_nowhere() {
        // a published hub (even started with PLUME_SUITE_TEST_PORT) sends to the relay, and says so truly
        assert_eq!(relay_for(None, false).as_deref(), Some(RELAY));
        // a test build's test window: nowhere, unless a local test relay is given
        assert_eq!(relay_for(None, true), None);
        assert_eq!(relay_for(Some("http://127.0.0.1:48961/api/report"), true).as_deref(), Some("http://127.0.0.1:48961/api/report"));
        assert_eq!(relay_for(Some("http://127.0.0.1:48961/api/report"), false).as_deref(), Some("http://127.0.0.1:48961/api/report"));
        // anything else in PLUME_REPORT_URL is ignored
        for bad in ["https://evil.example/api", "http://127.0.0.1:1@evil.example/x", "http://localhost:80/x"] {
            assert_eq!(relay_for(Some(bad), false).as_deref(), Some(RELAY), "{bad}");
        }
    }

    #[test]
    fn a_path_in_the_user_folder() {
        let p = sam();
        assert_eq!(scrub(r"C:\Users\marta\AppData\Local\Plume\Suite", &p), r"%USERPROFILE%\AppData\Local\Plume\Suite");
        // any case, slashes, inside a sentence
        assert_eq!(scrub(r"opened c:\USERS\Marta\Music twice", &p), r"opened %USERPROFILE%\Music twice");
        assert_eq!(scrub("C:/Users/marta/Desktop", &p), "%USERPROFILE%/Desktop");
        // another person's folder, or a profile that is not known: still taken out
        assert_eq!(scrub(r"D:\Users\bob\Videos\x", &Private::default()), r"%USERPROFILE%\Videos\x");
        assert_eq!(scrub(r"C:\Users\marta", &Private::default()), "%USERPROFILE%");
        // both kinds of slashes in one text, and a name with a space in it
        let none = Private::default();
        assert_eq!(scrub(r"C:/Users/ann/a then D:\Users\bob\b", &none), r"%USERPROFILE%/a then %USERPROFILE%\b");
        assert_eq!(scrub(r"D:\Users\bob\b then C:/Users/ann/a", &none), r"%USERPROFILE%\b then %USERPROFILE%/a");
        assert_eq!(scrub(r"open C:\Users\Jean Paul\Videos now", &none), r"open %USERPROFILE%\Videos now");
        assert_eq!(scrub(r"C:\Users\bob crashed, C:\Windows\x", &none), r"%USERPROFILE% crashed, C:\Windows\x");
        // what is not a user folder stays
        assert_eq!(scrub(r"C:\Program Files\Plume", &p), r"C:\Program Files\Plume");
    }

    #[test]
    fn names_and_addresses() {
        let p = sam();
        assert_eq!(scrub("DESKTOP-AB12CDE crashed", &p), "<this PC> crashed");
        assert_eq!(scrub("on desktop-ab12cde, by marta", &p), "on <this PC>, by <user>");
        // part of another word: stays (no false alarm on "martal")
        assert_eq!(scrub("martal and DESKTOP-AB12CDE2", &p), "martal and DESKTOP-AB12CDE2");
        assert_eq!(scrub("write to sam.e@example.org now", &p), "write to <e-mail> now");
        // a one-letter name is not hunted everywhere
        let short = Private { user: Some("a".into()), ..Private::default() };
        assert_eq!(scrub("a cat", &short), "a cat");
        // nothing to take out: unchanged, accents and all
        assert_eq!(scrub("Graphics card: Intel Arc (8 GB)\nÉté 日本語", &p), "Graphics card: Intel Arc (8 GB)\nÉté 日本語");
    }

    fn facts() -> Facts {
        Facts {
            date: "2026-12-05".into(),
            suite: "1.7.0".into(),
            apps: vec![("Plume Web".into(), Some("1.7.0".into())), ("Plume Music".into(), None)],
            windows: "Windows 11 Home 25H2 (build 26200.7171)".into(),
            display: 150,
            interface: 110,
            lang: ("German".into(), "de".into()),
            theme: "dark".into(),
            accent: "#dc2626".into(),
            glass: true,
            gpus: vec![("NVIDIA GeForce RTX 4070".into(), 12 * (1 << 30), 16 * (1 << 30))],
            ram: 32 * (1 << 30),
        }
    }

    #[test]
    fn what_the_report_says() {
        let s = text(&facts());
        let want = "Plume problem report, made on 2026-12-05\n\nPlume Suite: 1.7.0\nPlume apps installed (2):\n- Plume Web 1.7.0\n- Plume Music (version unknown)\n\
                    Windows: Windows 11 Home 25H2 (build 26200.7171)\nDisplay scale: 150%\nPlume interface size: 110%\nApp language: German (de)\n\
                    Look: theme dark, accent #dc2626, glass on\nGraphics card: NVIDIA GeForce RTX 4070 (12 GB of its own memory, 16 GB shared)\nMemory (RAM): 32 GB\n";
        assert_eq!(s, want);
        // nothing installed, nothing known
        let bare = Facts { apps: vec![], gpus: vec![], ram: 0, glass: false, ..facts() };
        let s = text(&bare);
        assert!(
            s.contains("Plume apps installed: none\n")
                && s.contains("Graphics card: unknown\n")
                && s.contains("Memory (RAM): unknown\n")
                && s.contains("glass off"),
            "{s}"
        );
        // in English whatever the language, and scrubbing leaves it as it is
        assert_eq!(scrub(&text(&facts()), &sam()), text(&facts()));
        assert_eq!(file_name("2026-12-05"), "plume-report-2026-12-05.txt");
        assert_eq!((size(512 << 20), size(8 << 30), size(34_225_520_640)), ("512 MB".into(), "8 GB".into(), "31.9 GB".into()));
        for l in lang::ALL {
            assert!(english_name(l.0).is_ascii());
        }
    }

    #[test]
    fn what_a_suggestion_says() {
        assert_eq!(
            idea_text(&facts()),
            "Plume suggestion, made on 2026-12-05\n\nPlume Suite: 1.7.0\nWindows: Windows 11 Home 25H2 (build 26200.7171)\nApp language: German (de)\n"
        );
    }

    #[test]
    fn what_send_posts() {
        let id = new_id();
        let b: Value = serde_json::from_str(&body(Kind::Idea, "  Une idée\nen deux lignes \n", "Plume Suite: 1.7.0\n", "1.7.0", "fr", Some(&id))).unwrap();
        assert_eq!(
            b,
            json!({ "kind": "idea", "message": "Une idée\nen deux lignes", "report": "Plume Suite: 1.7.0\n", "version": "1.7.0", "lang": "fr", "id": id })
        );
        assert_eq!(serde_json::from_str::<Value>(&body(Kind::Problem, "", "x", "1.7.0", "en", None)).unwrap()["kind"], "problem");
        assert!(serde_json::from_str::<Value>(&body(Kind::Problem, "", "x", "1.7.0", "en", None)).unwrap().get("id").is_none());
        // the id: 32 hexadecimal characters, a new one each time
        assert!(id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()), "{id}");
        assert_ne!(new_id(), new_id());
        // Copy and Save: the words first, then the facts; without words, the facts alone (as before)
        assert_eq!(composed("  hi \n", "facts\n"), "hi\n\nfacts\n");
        assert_eq!(composed(" \n ", "facts\n"), "facts\n");
    }

    #[test]
    fn where_send_posts() {
        for u in ["http://127.0.0.1:48641/api/report", "http://127.0.0.1:1/"] {
            assert!(loopback(u), "{u}");
        }
        for u in [
            "https://127.0.0.1:48641/x",
            "http://localhost:48641/x",
            "http://127.0.0.1.evil.example:80/x",
            "http://127.0.0.1:99999/x",
            "http://127.0.0.1:48641",
            "http://10.0.0.1:80/x",
        ] {
            assert!(!loopback(u), "{u}");
        }
        assert!(RELAY.starts_with("https://plumeweb.netlify.app/"));
    }

    #[test]
    fn what_the_answer_means() {
        use plume_update::{PostFail, Posted};
        let p = |status: u32, body: &str| Ok(Posted { status, body: body.as_bytes().to_vec() });
        assert_eq!(outcome(&p(200, r#"{"ok":true}"#)), Sending::Sent);
        assert_eq!(outcome(&p(200, "<html>a captive portal</html>")), Sending::Failed(Why::Refused));
        assert_eq!(outcome(&p(429, r#"{"ok":false,"why":"busy"}"#)), Sending::Failed(Why::TooMany));
        assert_eq!(outcome(&p(503, r#"{"ok":false,"why":"off"}"#)), Sending::Failed(Why::Off));
        for s in [400, 405, 413, 502, 404] {
            assert_eq!(outcome(&p(s, "")), Sending::Failed(Why::Refused), "{s}");
        }
        assert_eq!(outcome(&Err(PostFail::Offline)), Sending::Failed(Why::Offline));
        assert_eq!(outcome(&Err(PostFail::Timeout)), Sending::Failed(Why::Slow));
        // every state but Idle has its sentence
        for s in [Sending::Busy, Sending::Sent, Sending::Failed(Why::Wait(12)), Sending::Failed(Why::TooLong), Sending::Failed(Why::Empty)] {
            assert!(s.sentence().is_some_and(|t| !t.is_empty() && !t.contains('{')), "{s:?}");
        }
        assert_eq!(Sending::Failed(Why::TooMany).code(), "failed:toomany");
    }

    #[test]
    fn this_pc() {
        // the real facts of the PC that runs the tests: every line is there, and nothing private
        let f = Facts { windows: windows_version(), gpus: gpus(), ram: ram(), date: today(), ..facts() };
        let s = scrub(&text(&f), &Private::of_this_pc());
        assert!(s.contains("\nWindows: Windows") && s.contains("(build "), "{s}");
        assert!(f.ram > 0 && f.date.len() == 10, "{f:?}");
        let p = Private::of_this_pc();
        for secret in [p.user, p.pc, p.profile].into_iter().flatten() {
            assert!(!s.to_lowercase().contains(&secret.to_lowercase()), "{secret} in {s}");
        }
    }
}
