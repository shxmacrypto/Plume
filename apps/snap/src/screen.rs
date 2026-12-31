//! The screens, what is on them, and the windows there.
//!
//! Pictures are taken with GDI, one screen at a time in real pixels, so that screens of different scales and screens
//! on the left of or above the main one (negative coordinates) come out right. A window that refuses to be captured
//! (Plume Passwords, a film) is black or absent there: Windows decides, and Plume Snap does not look for a way around.

use crate::{
    area::{Px, px},
    light,
    pic::Bgra,
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmFlush, DwmGetWindowAttribute},
            Gdi::*,
        },
        System::Threading::{GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, PWSTR},
};

/// One screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    /// Windows' handle (0 for the made-up screens of the tests).
    pub handle: isize,
    pub rect: Px,
    /// Without the taskbar.
    pub work: Px,
    /// 1.0 at 100 %, 1.5 at 150 %.
    pub scale: f32,
    pub primary: bool,
}

/// The whole desktop: the smallest rectangle around every screen.
pub fn bounds(monitors: &[Monitor]) -> Px {
    monitors.iter().fold(Px::default(), |a, m| a.union(&m.rect))
}

/// The screen with the largest part of `r`, else the nearest one to its centre.
pub fn monitor_of<'a>(monitors: &'a [Monitor], r: &Px) -> Option<&'a Monitor> {
    let best = monitors.iter().max_by_key(|m| m.rect.intersect(r).area())?;
    if best.rect.intersect(r).area() > 0 {
        return Some(best);
    }
    let c = (r.x + r.w / 2, r.y + r.h / 2);
    monitors.iter().min_by_key(|m| {
        let (dx, dy) = ((m.rect.x - c.0).max(c.0 - m.rect.right()).max(0) as i64, (m.rect.y - c.1).max(c.1 - m.rect.bottom()).max(0) as i64);
        dx * dx + dy * dy
    })
}

fn from_rect(r: RECT) -> Px {
    px(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

pub fn monitors() -> Vec<Monitor> {
    #[cfg(feature = "test-hook")]
    if let Some(f) = fake::monitors() {
        return f;
    }
    unsafe extern "system" fn each(h: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
        unsafe {
            let out = &mut *(lp.0 as *mut Vec<Monitor>);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(h, &mut info).as_bool() {
                let (mut dx, mut dy) = (96, 96);
                let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
                out.push(Monitor {
                    handle: h.0 as isize,
                    rect: from_rect(info.rcMonitor),
                    work: from_rect(info.rcWork),
                    scale: dx as f32 / 96.0,
                    primary: info.dwFlags & 1 != 0,
                });
            }
        }
        true.into()
    }
    let mut out: Vec<Monitor> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut out as *mut _ as isize));
    }
    // (the main one first)
    out.sort_by_key(|m| !m.primary);
    out
}

/// The name Windows gives to a screen: it stays the same when another one comes or goes, and leaves with its own.
pub fn name_of(monitor: isize) -> Option<String> {
    let mut i = MONITORINFOEXW::default();
    i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let ok = unsafe { GetMonitorInfoW(HMONITOR(monitor as _), &mut i.monitorInfo) }.as_bool();
    let end = i.szDevice.iter().position(|c| *c == 0).unwrap_or(i.szDevice.len());
    ok.then(|| String::from_utf16_lossy(&i.szDevice[..end])).filter(|n| !n.is_empty())
}

/// This screen is no longer among those there are. When Windows names none, it is not known.
pub fn unplugged(name: &str, there: &[String]) -> bool {
    !there.is_empty() && !there.iter().any(|n| n == name)
}

pub fn cursor_pos() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

/// A memory surface GDI draws on, whose pixels can be read. Everything is released with it.
struct Surface {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    w: u32,
    h: u32,
}

impl Surface {
    fn new(w: u32, h: u32) -> Option<Surface> {
        if !crate::pic::fits(w, h) {
            return None;
        }
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bmp = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) if !bits.is_null() => b,
                _ => {
                    let _ = DeleteDC(dc);
                    return None;
                }
            };
            let old = SelectObject(dc, bmp.into());
            Some(Surface { dc, bmp, old, bits: bits as *mut u8, w, h })
        }
    }

    /// Lays a picture of the same size over what is there.
    fn lay(&self, b: &Bgra) {
        if (b.w, b.h) == (self.w, self.h) && b.px.len() == self.w as usize * self.h as usize * 4 {
            // SAFETY: as in `pixels`, and nothing else reads or writes there meanwhile
            unsafe {
                let _ = GdiFlush();
                std::ptr::copy_nonoverlapping(b.px.as_ptr(), self.bits, b.px.len());
            }
        }
    }

    fn pixels(&self) -> Bgra {
        // SAFETY: a DIB section of w × h pixels of 4 bytes, alive as long as `self`; GDI is done writing in it
        let raw = unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.bits, self.w as usize * self.h as usize * 4)
        };
        let mut b = Bgra { w: self.w, h: self.h, px: raw.to_vec() };
        b.opaque();
        b
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// What a screen shows now.
pub fn grab(m: &Monitor, pointer: bool) -> Option<Bgra> {
    let r = m.rect;
    #[cfg(feature = "test-hook")]
    if fake::on() {
        let b = fake::picture(r)?;
        return match light::white(m.handle) {
            Some(w) => light::made::through(&b, w),
            None => Some(b),
        };
    }
    let s = Surface::new(r.w.max(0) as u32, r.h.max(0) as u32)?;
    let ok = unsafe {
        let screen = GetDC(None);
        let ok = BitBlt(s.dc, 0, 0, r.w, r.h, Some(screen), r.x, r.y, ROP_CODE(SRCCOPY.0 | CAPTUREBLT.0)).is_ok();
        ReleaseDC(None, screen);
        ok
    };
    if !ok {
        return None;
    }
    // (GDI gives the colours of a screen in HDR pale and burnt out)
    if let Some(b) = light::white(m.handle).and_then(|w| light::still(m, w)) {
        s.lay(&b);
    }
    if pointer {
        draw_pointer(&s, r);
    }
    #[allow(unused_mut)]
    let mut b = s.pixels();
    #[cfg(feature = "test-hook")]
    fake::only(&mut b, r);
    Some(b)
}

fn draw_pointer(s: &Surface, r: Px) {
    unsafe {
        let mut ci = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        if GetCursorInfo(&mut ci).is_err() || ci.flags != CURSOR_SHOWING {
            return;
        }
        let mut ii = ICONINFO::default();
        if GetIconInfo(ci.hCursor.into(), &mut ii).is_err() {
            return;
        }
        let (x, y) = (ci.ptScreenPos.x - ii.xHotspot as i32 - r.x, ci.ptScreenPos.y - ii.yHotspot as i32 - r.y);
        let _ = DrawIconEx(s.dc, x, y, ci.hCursor.into(), 0, 0, 0, None, DI_NORMAL);
        for b in [ii.hbmMask, ii.hbmColor] {
            if !b.is_invalid() {
                let _ = DeleteObject(b.into());
            }
        }
    }
}

/// Waits until what was just hidden has left the screen.
pub fn settle() {
    unsafe {
        let _ = DwmFlush();
        let _ = DwmFlush();
    }
}

/// A window that can be captured.
#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub hwnd: isize,
    /// What is seen of it (without the invisible borders Windows keeps around it).
    pub rect: Px,
    pub title: String,
    /// The program, without ".exe".
    pub app: String,
    /// It asked Windows not to be captured.
    pub protected: bool,
}

/// The visible windows of the other programs, from the front to the back.
pub fn windows() -> Vec<Win> {
    #[cfg(feature = "test-hook")]
    if fake::on() {
        return fake::windows();
    }
    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
        let out = unsafe { &mut *(lp.0 as *mut Vec<Win>) };
        if let Some(w) = window(hwnd) {
            out.push(w);
        }
        true.into()
    }
    let mut out: Vec<Win> = vec![];
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

fn window(hwnd: HWND) -> Option<Win> {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }
        // on another desktop, or an app of the Store asleep
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as _, 4);
        if cloaked != 0 {
            return None;
        }
        // what lies over everything without being seen (the layers of games and graphics cards)
        let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32);
        if ex.contains(WS_EX_TRANSPARENT) {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == GetCurrentProcessId() {
            return None;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut class).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        // the desktop itself is a screen, not a window
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Windows.UI.Core.CoreWindow") {
            return None;
        }
        let rect = frame(hwnd)?;
        if rect.w < 8 || rect.h < 8 {
            return None;
        }
        let mut affinity = 0u32;
        let _ = GetWindowDisplayAffinity(hwnd, &mut affinity);
        Some(Win { hwnd: hwnd.0 as isize, rect, title: title(hwnd), app: program(pid), protected: affinity != 0 })
    }
}

/// The seen edges of a window.
pub fn frame(hwnd: HWND) -> Option<Px> {
    let mut r = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as _, size_of::<RECT>() as u32).is_err() {
            GetWindowRect(hwnd, &mut r).ok()?;
        }
    }
    Some(from_rect(r)).filter(|r| !r.is_empty())
}

fn title(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) }.max(0) as usize;
    String::from_utf16_lossy(&buf[..n.min(buf.len())]).trim().to_string()
}

fn program(pid: u32) -> String {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return String::new();
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        std::path::Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

/// The screens of the tests: a made-up desktop, or everything of the real one painted black except the test's own
/// window. The real screen of the person is never kept by a test.
#[cfg(feature = "test-hook")]
pub mod fake {
    use super::*;
    use windows::{Win32::Foundation::COLORREF, core::w};

    fn numbers(name: &str) -> Vec<i32> {
        std::env::var(name).unwrap_or_default().split([',', ';']).filter_map(|n| n.trim().parse().ok()).collect()
    }

    pub fn on() -> bool {
        std::env::var_os("PLUME_SNAP_FAKE_SCREEN").is_some()
    }

    /// `PLUME_SNAP_FAKE_SCREEN="x,y,w,h,percent;…"`: the first one is the main one.
    pub fn monitors() -> Option<Vec<Monitor>> {
        if !on() {
            return None;
        }
        let list = numbers("PLUME_SNAP_FAKE_SCREEN")
            .as_chunks::<5>()
            .0
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let rect = px(n[0], n[1], n[2], n[3]);
                Monitor { handle: 0, rect, work: px(rect.x, rect.y, rect.w, rect.h - 48), scale: n[4] as f32 / 100.0, primary: i == 0 }
            })
            .collect::<Vec<_>>();
        Some(list)
    }

    /// The made-up windows, placed on the first screen.
    pub fn windows() -> Vec<Win> {
        let Some(m) = monitors().and_then(|m| m.first().copied()) else { return vec![] };
        let (x, y) = (m.rect.x, m.rect.y);
        let w = |n: isize, r: Px, title: &str, app: &str, protected| Win { hwnd: -n, rect: r, title: title.into(), app: app.into(), protected };
        vec![
            w(1, px(x + 180, y + 140, 760, 460), "Holiday plans - Notes", "notes", false),
            w(2, px(x + 820, y + 420, 700, 420), "Invoice 2026-114", "reader", false),
            w(3, px(x + 1240, y + 90, 420, 260), "Vault", "passwords", true),
        ]
    }

    pub fn picture(r: Px) -> Option<Bgra> {
        let s = Surface::new(r.w.max(0) as u32, r.h.max(0) as u32)?;
        let all = bounds(&monitors()?);
        unsafe {
            for y in 0..r.h {
                let k = (y + r.y - all.y) as f32 / all.h.max(1) as f32;
                let c = |a: f32, b: f32| (a + (b - a) * k) as u32;
                let brush = CreateSolidBrush(COLORREF(c(38.0, 122.0) | c(74.0, 170.0) << 8 | c(120.0, 196.0) << 16));
                FillRect(s.dc, &RECT { left: 0, top: y, right: r.w, bottom: y + 1 }, brush);
                let _ = DeleteObject(brush.into());
            }
            SetBkMode(s.dc, TRANSPARENT);
            let font = |h: i32, bold: bool| {
                CreateFontW(
                    -h,
                    0,
                    0,
                    0,
                    if bold { 700 } else { 400 },
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    CLEARTYPE_QUALITY,
                    0,
                    w!("Segoe UI"),
                )
            };
            for win in windows().iter().rev() {
                let q = win.rect.offset(-r.x, -r.y);
                let fill = |q: Px, c: u32| {
                    let b = CreateSolidBrush(COLORREF(c));
                    FillRect(s.dc, &RECT { left: q.x, top: q.y, right: q.right(), bottom: q.bottom() }, b);
                    let _ = DeleteObject(b.into());
                };
                // (Windows shows a window that refuses captures as a black hole)
                if win.protected {
                    fill(q, 0);
                    continue;
                }
                fill(q, 0xffffff);
                fill(px(q.x, q.y, q.w, 40), 0xf0ebe6);
                let line = |text: &str, x: i32, y: i32, h: i32, bold: bool, color: u32| {
                    let f = font(h, bold);
                    let old = SelectObject(s.dc, f.into());
                    SetTextColor(s.dc, COLORREF(color));
                    let t: Vec<u16> = text.encode_utf16().collect();
                    let _ = TextOutW(s.dc, q.x + x, q.y + y, &t);
                    SelectObject(s.dc, old);
                    let _ = DeleteObject(f.into());
                };
                line(&win.title, 16, 9, 16, false, 0x4a4038);
                if win.app == "notes" {
                    line("Three days in Lisbon", 32, 62, 30, true, 0x2a221c);
                    line("Train at 08:15 on Friday, platform 4.", 32, 122, 20, false, 0x3a322c);
                    line("Hotel booked until Monday, breakfast included.", 32, 158, 20, false, 0x3a322c);
                    line("Card number to give: 4970 1012 3456 7899", 32, 194, 20, false, 0x3a322c);
                    line("Remember the camera and the blue umbrella.", 32, 230, 20, false, 0x3a322c);
                    fill(px(q.x + 32, q.y + 290, 220, 120), 0xc8a24a);
                    fill(px(q.x + 270, q.y + 290, 220, 120), 0x6bb8f0);
                    fill(px(q.x + 508, q.y + 290, 220, 120), 0x7ec48a);
                } else {
                    line("Total to pay: 1 284.50 EUR", 32, 70, 26, true, 0x2a221c);
                    for i in 0..8 {
                        fill(px(q.x + 32, q.y + 130 + i * 32, 420 - i * 30, 12), 0xe6e0da);
                    }
                }
            }
        }
        Some(s.pixels())
    }

    /// `PLUME_SNAP_ONLY="x,y,w,h"`: the only part of the real screens a test may keep.
    pub fn only(b: &mut Bgra, at: Px) {
        let n = numbers("PLUME_SNAP_ONLY");
        let [x, y, w, h] = n[..] else {
            // no window of its own was named: nothing at all
            b.px.as_chunks_mut::<4>().0.fill([0, 0, 0, 255]);
            return;
        };
        let keep = px(x, y, w, h);
        for row in 0..b.h as i32 {
            for col in 0..b.w as i32 {
                if !keep.contains(at.x + col, at.y + row) {
                    let i = (row as usize * b.w as usize + col as usize) * 4;
                    b.px[i..i + 4].copy_from_slice(&[0, 0, 0, 255]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two() -> Vec<Monitor> {
        vec![
            Monitor { handle: 1, rect: px(0, 0, 2560, 1440), work: px(0, 0, 2560, 1392), scale: 1.5, primary: true },
            Monitor { handle: 2, rect: px(-1920, 200, 1920, 1080), work: px(-1920, 200, 1920, 1032), scale: 1.25, primary: false },
        ]
    }

    #[test]
    fn a_screen_that_goes_is_known_by_its_name() {
        let list = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(!unplugged("A", &list(&["B", "A"])) && unplugged("A", &list(&["B"])) && !unplugged("A", &[]));
        assert_eq!(name_of(0), None);
    }

    #[test]
    fn screens_on_the_left() {
        let m = two();
        assert_eq!(bounds(&m), px(-1920, 0, 4480, 1440));
        assert_eq!(monitor_of(&m, &px(-300, 300, 350, 100)).unwrap().handle, 2, "the larger part");
        assert_eq!(monitor_of(&m, &px(-100, 300, 350, 100)).unwrap().handle, 1);
        assert_eq!(monitor_of(&m, &px(-1900, -500, 10, 10)).unwrap().handle, 2, "outside: the nearest");
        assert!(monitor_of(&[], &px(0, 0, 1, 1)).is_none());
    }

    /// A surface gives back what was drawn, the first row first.
    #[test]
    fn surface_keeps_its_rows_in_order() {
        let s = Surface::new(4, 3).unwrap();
        unsafe {
            let b = CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x0000ff));
            FillRect(s.dc, &RECT { left: 0, top: 0, right: 4, bottom: 1 }, b);
            let _ = DeleteObject(b.into());
        }
        let p = s.pixels();
        assert_eq!((p.at(0, 0), p.at(3, 2)), (Some((255, 0, 0)), Some((0, 0, 0))));
        // another picture laid over it, and GDI goes on drawing there
        let mut over = Bgra::new(4, 3);
        over.px.as_chunks_mut::<4>().0.fill([9, 8, 7, 255]);
        s.lay(&over);
        unsafe {
            let b = CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x0000ff));
            FillRect(s.dc, &RECT { left: 3, top: 2, right: 4, bottom: 3 }, b);
            let _ = DeleteObject(b.into());
        }
        let p = s.pixels();
        assert_eq!((p.at(0, 0), p.at(2, 2), p.at(3, 2)), (Some((7, 8, 9)), Some((7, 8, 9)), Some((255, 0, 0))));
        s.lay(&Bgra::new(4, 2));
        assert_eq!(s.pixels().at(0, 0), Some((7, 8, 9)), "another size: left out");
        assert!(Surface::new(0, 5).is_none());
    }
}
