//! "Report a problem" (Settings › Repair): a plain text about this PC and its Plume apps that the person can post on
//! the Plume Discord. Plume sends nothing: the dialog shows the whole text, exactly as it is copied or saved, and its
//! buttons copy it, save it in the Downloads folder (and show it in Explorer), or open the Discord's invitation in
//! the browser.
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
use plume_ui::{Align, Canvas, Color, Cx, Font, PaintCx, lang, m, rect};
use serde_json::{Value, json};
use std::path::PathBuf;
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
    while let Some(i) = find_nocase(rest, ":\\users\\", 0).or_else(|| find_nocase(rest, ":/users/", 0)) {
        let drive = i.checked_sub(1).filter(|&d| rest.as_bytes()[d].is_ascii_alphabetic());
        let Some(d) = drive else {
            out.push_str(&rest[..i + 1]);
            rest = &rest[i + 1..];
            continue;
        };
        out.push_str(&rest[..d]);
        out.push_str("%USERPROFILE%");
        let after = &rest[i + 8..];
        let end = after.find(['\\', '/', '"', '\'', ' ', '\n', '\r', '\t', ';', ',', ')']).unwrap_or(after.len());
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
        suite: plume_update::VERSION.into(),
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

/// The report of this PC, as the dialog shows it.
pub fn make(hub: &Hub) -> String {
    scrub(&text(&gather(hub)), &Private::of_this_pc())
}

/// A test window: nothing reaches the clipboard, the browser, Explorer or the real Downloads folder.
/// (One test, t_hub_report_real.py, asks for the real thing with PLUME_SUITE_REPORT_REAL: the real clipboard, a real
/// file and Explorer.)
fn testing() -> bool {
    cfg!(feature = "test-hook") && std::env::var_os("PLUME_SUITE_TEST_PORT").is_some() && std::env::var_os("PLUME_SUITE_REPORT_REAL").is_none()
}

/// Where "Save as a file" writes: PLUME_SUITE_REPORT_DIR, else the Downloads folder (never in a test window).
fn save_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("PLUME_SUITE_REPORT_DIR").filter(|d| !d.is_empty()) {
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

/// The dialog that is open.
pub struct Dialog {
    pub text: String,
    pub scroll: f32,
    room: f32,
}

impl Hub {
    pub fn open_report(&mut self, cx: &mut Cx) {
        self.report = Some(Dialog { text: make(self), scroll: 0.0, room: 0.0 });
        self.hover = None;
        cx.repaint();
    }

    fn report_note(&mut self, what: &str, detail: Value) {
        self.report_log.push(json!({ "what": what, "detail": detail }));
    }

    pub fn report_act(&mut self, id: Id, cx: &mut Cx) {
        let Some(text) = self.report.as_ref().map(|d| d.text.clone()) else { return };
        match id {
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
            Id::ReportClose => self.report = None,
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

    /// A card over the dimmed window: the title, one line, the whole text (it scrolls), the buttons.
    pub fn paint_report(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let Some((text, scroll)) = self.report.as_ref().map(|d| (d.text.clone(), d.scroll)) else { return };
        let t = self.theme.clone();
        let dim = rect(0.0, m::TITLE_H, cx.w, (cx.h - m::TITLE_H).max(0.0));
        c.fill(dim, Color::hexa(0x000000, if t.dark { 0.5 } else { 0.28 }));
        self.hits.add(dim, Id::DialogDim);
        let w = (cx.w - 48.0).clamp(200.0, 680.0);
        let h = (cx.h - m::TITLE_H - 32.0).clamp(240.0, 680.0);
        let card = rect(((cx.w - w) / 2.0).round(), (m::TITLE_H + ((cx.h - m::TITLE_H - h) / 2.0).max(16.0)).round(), w, h);
        c.fill_round(card, 20.0, t.solid);
        c.stroke_round(card, 20.0, t.ring, 1.0);
        self.hits.add(card, Id::DialogDim);
        let (ix, iw) = (card.x + 24.0, w - 48.0);
        let mut y = card.y + 24.0;
        let title = tr("Report a problem");
        c.text(title, rect(ix, y, iw, 24.0), Font::Large, t.t1, Align::Left);
        y += 32.0;
        let line = tr("Nothing is sent automatically. Below is the whole report: copy it or save it, then post it on the Plume Discord.");
        let lh = c.text_height(line, iw, Font::Small);
        c.text_block(line, rect(ix, y, iw, lh), Font::Small, t.t2);
        y += lh + 14.0;

        // the buttons, on more rows when they do not fit; Close on the right of the last row
        let buttons = [
            (tr("Copy"), true, Id::ReportCopy),
            (tr("Save as a file"), false, Id::ReportSave),
            (tr("Open Discord"), false, Id::ReportDiscord),
            (tr("Close"), false, Id::ReportClose),
        ];
        let widths: Vec<f32> = buttons.iter().map(|b| (c.text_width(b.0, Font::BodyBold) + 36.0).min(iw)).collect();
        let (mut px, mut row) = (0.0, 0);
        let mut places = Vec::new();
        for bw in &widths {
            if px > 0.0 && px + bw > iw {
                px = 0.0;
                row += 1;
            }
            places.push((px, row));
            px += bw + 10.0;
        }
        let rows = row + 1;
        let bh = rows as f32 * 34.0 + (rows - 1) as f32 * 10.0;
        let top = card.bottom() - 24.0 - bh;
        // the box with the text
        let tbox = rect(ix, y, iw, (top - 16.0 - y).max(40.0));
        c.fill_round(tbox, 12.0, t.bg);
        c.stroke_round(tbox, 12.0, t.sep, 1.0);
        let inner = tbox.inset_xy(14.0, 12.0);
        let th = c.text_height(&text, inner.w - 8.0, Font::Small);
        let room = (th - inner.h).max(0.0);
        let scroll = scroll.min(room);
        c.clip(inner);
        c.text_block(&text, rect(inner.x, inner.y - scroll, inner.w - 8.0, th), Font::Small, t.t1);
        c.unclip();
        if room > 0.0 {
            let bar_h = (inner.h * inner.h / th).max(28.0);
            let at = inner.y + (inner.h - bar_h) * scroll / room;
            c.fill_round(rect(tbox.right() - 8.0, at, 4.0, bar_h), 2.0, t.t3.fade(0.45));
        }
        if let Some(d) = &mut self.report {
            d.room = room;
            d.scroll = scroll;
        }
        let last = places.last().map_or(0, |p| p.1);
        for (k, (label, primary, id)) in buttons.into_iter().enumerate() {
            let (bx, r) = places[k];
            // Close goes to the right end of its row
            let bx = if id == Id::ReportClose && r == last { iw - widths[k] } else { bx };
            self.button(c, rect(ix + bx, top + r as f32 * 44.0, widths[k], 34.0), label, primary, Some(id));
        }
    }

    /// For the test hook.
    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    pub fn report_state(&self) -> Value {
        json!({
            "open": self.report.is_some(),
            "text": self.report.as_ref().map(|d| d.text.clone()),
            "scroll": self.report.as_ref().map(|d| d.scroll),
            "log": self.report_log,
            "discord": DISCORD,
            "file_name": file_name(&today()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sam() -> Private {
        Private { profile: Some(r"C:\Users\samue".into()), user: Some("samue".into()), pc: Some("DESKTOP-K3Q9ZP".into()) }
    }

    #[test]
    fn a_path_in_the_user_folder() {
        let p = sam();
        assert_eq!(scrub(r"C:\Users\samue\AppData\Local\Plume\Suite", &p), r"%USERPROFILE%\AppData\Local\Plume\Suite");
        // any case, slashes, inside a sentence
        assert_eq!(scrub(r"opened c:\USERS\Samue\Music twice", &p), r"opened %USERPROFILE%\Music twice");
        assert_eq!(scrub("C:/Users/samue/Desktop", &p), "%USERPROFILE%/Desktop");
        // another person's folder, or a profile that is not known: still taken out
        assert_eq!(scrub(r"D:\Users\bob\Videos\x", &Private::default()), r"%USERPROFILE%\Videos\x");
        assert_eq!(scrub(r"C:\Users\samue", &Private::default()), "%USERPROFILE%");
        // what is not a user folder stays
        assert_eq!(scrub(r"C:\Program Files\Plume", &p), r"C:\Program Files\Plume");
    }

    #[test]
    fn names_and_addresses() {
        let p = sam();
        assert_eq!(scrub("DESKTOP-K3Q9ZP crashed", &p), "<this PC> crashed");
        assert_eq!(scrub("on desktop-k3q9zp, by samue", &p), "on <this PC>, by <user>");
        // part of another word: stays (no false alarm on "samuel")
        assert_eq!(scrub("samuel and DESKTOP-K3Q9ZP2", &p), "samuel and DESKTOP-K3Q9ZP2");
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
