//! The icon near the clock: Plume Replay's, with a small mark that says what it is doing.

use crate::pix::{self, Pix};
use plume_ui::Color;
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject},
        UI::{
            HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi},
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

/// The message the icon sends to the window (the mouse message is in the low word of `lParam`).
pub const WM_TRAY: u32 = WM_APP + 60;

/// What the mark says; its shape changes with its colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    /// Turned off, or not started yet: the icon is grey.
    #[default]
    Off,
    /// No game yet: a ring.
    Waiting,
    /// The last moments of a game are kept: a filled dot.
    Ready,
    /// Something is wrong: a triangle.
    Problem,
}

pub struct Tray {
    hwnd: HWND,
    now: Option<(Look, String)>,
}

impl Tray {
    pub fn new(hwnd: HWND) -> Tray {
        Tray { hwnd, now: None }
    }

    /// Puts the icon there, or changes it. Asked often: nothing is done when nothing changed.
    pub fn set(&mut self, look: Look, tip: &str) {
        if self.now.as_ref().is_some_and(|(l, t)| *l == look && t == tip) {
            return;
        }
        self.now = Some((look, tip.into()));
        self.put();
    }

    /// Explorer started again: the icon comes back. (Windows says the same when the scale of the taskbar changes: the
    /// icon is drawn again in its new size.)
    pub fn back(&mut self) {
        if self.now.is_some() {
            self.put();
        }
    }

    pub fn remove(&mut self) {
        rest();
        if self.now.take().is_some() && !off_for_test() {
            ask(NIM_DELETE, &data(self.hwnd));
        }
    }

    /// Tests: what was last put.
    #[cfg(any(test, feature = "test-hook"))]
    pub fn now(&self) -> Option<&(Look, String)> {
        self.now.as_ref()
    }

    fn put(&self) {
        rest();
        let Some((look, tip)) = &self.now else { return };
        if !off_for_test() && !place(self.hwnd, *look, tip) {
            // the session has just started and Explorer is busy, or not there yet
            LATER.with(|l| *l.borrow_mut() = Some(Later { hwnd: self.hwnd, look: *look, tip: tip.clone(), tries: 0, timer: 0 }));
            again();
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.remove();
    }
}

// ---- Windows ----

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() }
}

/// The icon as it must be now. False: Windows refused it.
fn place(hwnd: HWND, look: Look, tip: &str) -> bool {
    let mut d = data(hwnd);
    (d.uFlags, d.uCallbackMessage) = (NIF_MESSAGE | NIF_TIP, WM_TRAY);
    write_tip(&mut d.szTip, tip);
    let icon = picture(look, size()).and_then(|p| to_icon(&p));
    if let Some(i) = icon {
        d.uFlags |= NIF_ICON;
        d.hIcon = i;
    }
    // (changed when it is there already, or was added by a try that Explorer was slow to answer)
    // (an Explorer that does not answer makes each call wait for seconds: it is asked again later, not now)
    let start = Instant::now();
    let answers = || start.elapsed() < Duration::from_secs(1);
    let ok = ask(NIM_MODIFY, &d) || answers() && ask(NIM_ADD, &d) || answers() && ask(NIM_MODIFY, &d);
    // Explorer has its own copy
    if let Some(i) = icon {
        unsafe {
            let _ = DestroyIcon(i);
        }
    }
    ok
}

#[cfg(not(test))]
fn ask(what: NOTIFY_ICON_MESSAGE, d: &NOTIFYICONDATAW) -> bool {
    unsafe { Shell_NotifyIconW(what, d).as_bool() }
}
/// The unit tests have an Explorer of their own.
#[cfg(test)]
use tests::ask;

/// The words of the icon, cut where Windows would, but never in the middle of a character.
fn write_tip(to: &mut [u16; 128], tip: &str) {
    let room = to.len() - 1;
    let long = tip.encode_utf16().count() > room;
    let mut n = 0;
    for c in tip.chars() {
        if n + c.len_utf16() > room - long as usize {
            break;
        }
        n += c.encode_utf16(&mut to[n..]).len();
    }
    if long {
        to[n] = '…' as u16;
        n += 1;
    }
    to[n..].fill(0);
}

/// The side of an icon at the scale of the taskbar.
fn size() -> u32 {
    unsafe {
        let dpi = FindWindowW(w!("Shell_TrayWnd"), None).map_or(0, |t| GetDpiForWindow(t));
        GetSystemMetricsForDpi(SM_CXSMICON, if dpi == 0 { GetDpiForSystem() } else { dpi }).clamp(16, 64) as u32
    }
}

fn to_icon(p: &Pix) -> Option<HICON> {
    let (w, h) = (p.w as i32, p.h as i32);
    let head = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: -h,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    unsafe {
        let colour = CreateDIBSection(None, &BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        // SAFETY: Windows made w × h pixels of 4 bytes, as many as `px` holds
        std::ptr::copy_nonoverlapping(p.px.as_ptr(), bits as *mut u8, p.px.len());
        // (an icon asks for a mask; the alpha is what counts)
        let none = vec![0u8; (w as usize).div_ceil(16) * 2 * h as usize];
        let mask = CreateBitmap(w, h, 1, 1, Some(none.as_ptr() as _));
        let icon = CreateIconIndirect(&ICONINFO { fIcon: true.into(), xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: colour });
        let _ = DeleteObject(mask.into());
        let _ = DeleteObject(colour.into());
        icon.ok()
    }
}

/// Tests put nothing near the clock (PLUME_REPLAY_TRAY=off, test builds).
fn off_for_test() -> bool {
    cfg!(feature = "test-hook") && std::env::var("PLUME_REPLAY_TRAY").is_ok_and(|v| v.eq_ignore_ascii_case("off"))
}

// ---- an icon that was refused ----

/// How long before each try, in seconds: a minute and a half in all. After that, Explorer says when it starts.
const WAITS: [u32; 6] = [1, 2, 4, 10, 25, 50];
/// Milliseconds in one of them.
const SECOND: u32 = if cfg!(test) { 10 } else { 1000 };

struct Later {
    hwnd: HWND,
    look: Look,
    tip: String,
    tries: usize,
    timer: usize,
}

thread_local! {
    static LATER: RefCell<Option<Later>> = const { RefCell::new(None) };
}

/// Nothing is tried any more.
fn rest() {
    if let Some(l) = LATER.with(|l| l.borrow_mut().take())
        && l.timer != 0
    {
        unsafe {
            let _ = KillTimer(None, l.timer);
        }
    }
}

/// The next try, in a while (a timer of the thread: it needs no window, and ends with the tries).
fn again() {
    LATER.with(|l| {
        let mut l = l.borrow_mut();
        let Some(it) = l.as_mut() else { return };
        match WAITS.get(it.tries) {
            Some(s) => {
                it.tries += 1;
                it.timer = unsafe { SetTimer(None, 0, s * SECOND, Some(try_again)) };
            }
            None => *l = None,
        }
    });
}

unsafe extern "system" fn try_again(_: HWND, _: u32, timer: usize, _: u32) {
    unsafe {
        let _ = KillTimer(None, timer);
    }
    let it = LATER.with(|l| l.borrow_mut().as_mut().filter(|l| l.timer == timer).map(|l| (l.hwnd, l.look, std::mem::take(&mut l.tip))));
    let Some((hwnd, look, tip)) = it else { return };
    // (Explorer may send messages meanwhile, "I started again" among them: nothing is held, and if something newer was
    // put or taken away then, this try has no more to say)
    let ok = place(hwnd, look, &tip);
    let mine = LATER.with(|l| match l.borrow_mut().as_mut().filter(|l| l.timer == timer) {
        Some(l) => {
            (l.timer, l.tip) = (0, tip);
            true
        }
        None => false,
    });
    match (mine, ok) {
        (true, true) => rest(),
        (true, false) => again(),
        _ => {}
    }
}

// ---- its picture ----

const LOGO: &[u8] = include_bytes!("../../../assets/brand/plume-replay-256.png");

/// The icon with its mark, `size` pixels wide (bytes: blue, green, red, alpha, not multiplied).
fn picture(look: Look, size: u32) -> Option<Pix> {
    let mut p = small(&pix::decode(LOGO)?, size);
    if look == Look::Off {
        grey(&mut p);
    }
    if let Some(m) = Mark::of(look, size) {
        m.draw(&mut p);
    }
    Some(p)
}

/// The logo without the empty room around it, each pixel the mean of those it covers. (Windows Imaging Component would
/// mix the invisible colours of the corners in.)
fn small(b: &Pix, size: u32) -> Pix {
    let alpha = |x: u32, y: u32| b.px[((y * b.w + x) * 4 + 3) as usize];
    let empty = (0..b.w.min(b.h) / 4).take_while(|i| (0..b.h).all(|y| alpha(*i, y) < 128)).count() as f32;
    let step = (b.w as f32 - 2.0 * empty) / size as f32;
    let mut out = Pix::new(size, size);
    // how much of the pixel i is between a and b
    let part = |i: u32, a: f32, b: f32| ((i as f32 + 1.0).min(b) - (i as f32).max(a)).max(0.0);
    let span = |i: u32| (empty + i as f32 * step, empty + (i + 1) as f32 * step);
    for y in 0..size {
        let (top, end) = span(y);
        for x in 0..size {
            let (left, right) = span(x);
            let (mut sum, mut all) = ([0.0f32; 4], 0.0);
            for sy in top as u32..(end.ceil() as u32).min(b.h) {
                for sx in left as u32..(right.ceil() as u32).min(b.w) {
                    let k = part(sx, left, right) * part(sy, top, end);
                    let q = &b.px[((sy * b.w + sx) * 4) as usize..][..4];
                    let a = q[3] as f32 * k;
                    (0..3).for_each(|i| sum[i] += q[i] as f32 * a);
                    (sum[3], all) = (sum[3] + a, all + k);
                }
            }
            let to = &mut out.px[((y * size + x) * 4) as usize..][..4];
            if sum[3] > 0.0 {
                (0..3).for_each(|i| to[i] = (sum[i] / sum[3]).round() as u8);
                to[3] = (sum[3] / all).round() as u8;
            }
        }
    }
    out
}

/// Without its colours, and a middle grey: it is seen on a dark and on a light taskbar.
fn grey(p: &mut Pix) {
    for q in p.px.as_chunks_mut::<4>().0 {
        let l = (q[0] as f32 * 0.114 + q[1] as f32 * 0.587 + q[2] as f32 * 0.299) / 255.0;
        q[..3].fill((95.0 + 160.0 * l.powi(2)) as u8);
    }
}

/// The mark, in pixels of the icon.
struct Mark {
    look: Look,
    colour: Color,
    /// Its middle, and half of its side.
    x: f32,
    y: f32,
    half: f32,
    /// How thick the ring is, and the empty space around the mark.
    line: f32,
    gap: f32,
}

impl Mark {
    fn of(look: Look, size: u32) -> Option<Mark> {
        let u = size as f32 / 16.0;
        let colour = match look {
            Look::Off => return None,
            Look::Waiting => Color::hex(0x8e8e93),
            Look::Ready => Color::hex(0x22b14c),
            Look::Problem => Color::hex(0xff7a00),
        };
        // (whole pixels: its edges are sharp at the smallest size)
        let half = (if look == Look::Problem { 5.5 } else { 4.5 } * u * 2.0).round() / 2.0;
        let middle = size as f32 - half;
        Some(Mark { look, colour, x: middle, y: middle, half, line: (2.0 * u).round(), gap: (1.25 * u).max(1.0) })
    }

    /// How far a point is from the edge of the outside shape (negative: inside).
    fn away(&self, x: f32, y: f32) -> f32 {
        let (x, y) = (x - self.x, y - self.y);
        if self.look != Look::Problem {
            return x.hypot(y) - self.half;
        }
        // a triangle on its base, wider than the discs (it has less body), its corners a little round
        let soft = self.half * 0.16;
        let (w, h) = (self.half - soft, self.half * 1.74 - 2.0 * soft);
        let y = y - (self.half - soft);
        let side = (x.abs() * h - y * w - w * h) / w.hypot(h);
        side.max(y) - soft
    }

    /// Draws it, the icon cut away around it.
    fn draw(&self, p: &mut Pix) {
        const N: u32 = 8;
        let c = [self.colour.b, self.colour.g, self.colour.r].map(|v| v * 255.0);
        for y in 0..p.h {
            for x in 0..p.w {
                let (mut mark, mut cut) = (0u32, 0u32);
                for i in 0..N * N {
                    let at = |v: u32, i: u32| v as f32 + (i as f32 + 0.5) / N as f32;
                    let d = self.away(at(x, i % N), at(y, i / N));
                    cut += (d < self.gap) as u32;
                    mark += (d <= 0.0 && (self.look != Look::Waiting || d > -self.line)) as u32;
                }
                if cut == 0 {
                    continue;
                }
                let all = (N * N) as f32;
                let q = &mut p.px[((y * p.w + x) * 4) as usize..][..4];
                let (m, under) = (mark as f32 / all, q[3] as f32 / 255.0 * (1.0 - cut as f32 / all));
                let a = m + under;
                if a > 0.0 {
                    (0..3).for_each(|i| q[i] = ((c[i] * m + q[i] as f32 * under) / a).round() as u8);
                }
                q[3] = (a * 255.0).round().min(255.0) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tip(s: &str) -> String {
        let mut to = [7u16; 128];
        write_tip(&mut to, s);
        let n = to.iter().position(|u| *u == 0).expect("it ends");
        String::from_utf16(&to[..n]).expect("whole characters")
    }

    #[test]
    fn long_words_are_cut_between_two_characters() {
        assert_eq!(tip("Plume Replay"), "Plume Replay");
        let just = "a".repeat(127);
        assert_eq!(tip(&just), just);
        assert_eq!(tip(&"a".repeat(128)), "a".repeat(126) + "…");
        // a character of two units that falls on the limit
        let long = "a".repeat(125) + "🎮🎮";
        assert_eq!(tip(&long), "a".repeat(125) + "…");
    }

    /// An Explorer that refuses the first times, then has an icon or not.
    #[derive(Default)]
    struct Explorer {
        refuses: u32,
        there: bool,
        asked: u32,
        tip: String,
    }
    thread_local! {
        static EXPLORER: RefCell<Explorer> = RefCell::default();
    }

    pub fn ask(what: NOTIFY_ICON_MESSAGE, d: &NOTIFYICONDATAW) -> bool {
        EXPLORER.with(|e| {
            let mut e = e.borrow_mut();
            e.asked += 1;
            if e.refuses > 0 {
                e.refuses -= 1;
                return false;
            }
            let ok = e.there != (what == NIM_ADD);
            e.there = what != NIM_DELETE && (e.there || what == NIM_ADD);
            if ok && what != NIM_DELETE {
                let tip = d.szTip;
                assert!(d.uCallbackMessage == WM_TRAY && !d.hIcon.is_invalid() && (d.uFlags & NIF_ICON) == NIF_ICON);
                e.tip = String::from_utf16_lossy(&tip[..tip.iter().position(|u| *u == 0).unwrap()]);
            }
            ok
        })
    }

    fn explorer<T>(f: impl FnOnce(&mut Explorer) -> T) -> T {
        EXPLORER.with(|e| f(&mut e.borrow_mut()))
    }

    /// The messages of the thread (its timers) for a moment.
    fn pump(ms: u64) {
        let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
        let mut m = MSG::default();
        while std::time::Instant::now() < end {
            while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&m) };
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// The messages of the thread until this is so (a full processor may be long), and a little more: nothing may follow.
    fn pump_until(f: impl Fn() -> bool) {
        for _ in 0..200 {
            if f() {
                break;
            }
            pump(50);
        }
        pump(300);
    }

    #[test]
    fn only_what_changed_is_put() {
        pix::init_thread();
        let mut t = Tray::new(HWND::default());
        assert!(t.now().is_none());
        t.set(Look::Ready, "Ready");
        assert_eq!(t.now(), Some(&(Look::Ready, "Ready".into())));
        let n = explorer(|e| (e.there, std::mem::take(&mut e.asked)));
        assert_eq!(n, (true, 2));
        t.set(Look::Ready, "Ready");
        assert_eq!(explorer(|e| e.asked), 0);
        t.set(Look::Ready, "Ready: a game");
        assert_eq!(explorer(|e| (e.asked, e.tip.clone())), (1, "Ready: a game".into()));
        // Explorer started again
        explorer(|e| e.there = false);
        t.back();
        assert!(explorer(|e| e.there));
        t.remove();
        assert!(t.now().is_none() && !explorer(|e| e.there));
        t.back();
        assert!(!explorer(|e| e.there), "what was taken away does not come back");
    }

    #[test]
    fn what_explorer_refuses_is_tried_again() {
        pix::init_thread();
        let mut t = Tray::new(HWND::default());
        explorer(|e| e.refuses = 7);
        t.set(Look::Waiting, "one");
        assert!(!explorer(|e| e.there));
        t.set(Look::Ready, "two");
        assert!(!explorer(|e| e.there));
        pump_until(|| explorer(|e| e.there));
        assert_eq!(explorer(|e| (e.there, e.tip.clone())), (true, "two".into()), "the last thing said");
        assert!(LATER.with(|l| l.borrow().is_none()), "nothing is tried any more");
        t.remove();
        // it is not tried for ever, nor once it is no longer wanted
        explorer(|e| (e.refuses, e.asked) = (1000, 0));
        t.set(Look::Ready, "three");
        let all = 3 * (1 + WAITS.len() as u32);
        pump_until(|| explorer(|e| e.asked) >= all);
        assert_eq!(explorer(|e| e.asked), all);
        t.set(Look::Ready, "four");
        t.remove();
        explorer(|e| (e.refuses, e.asked) = (0, 0));
        pump(100);
        assert_eq!(explorer(|e| e.asked), 0);
    }

    #[test]
    fn the_icons_are_given_back() {
        use windows::Win32::{
            Graphics::Gdi::*,
            System::Threading::{GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources},
        };
        pix::init_thread();
        let p = picture(Look::Problem, 24).unwrap();
        let icon = to_icon(&p).unwrap();
        // what Windows holds is the picture, alpha included
        let mut i = ICONINFO::default();
        unsafe {
            GetIconInfo(icon, &mut i).unwrap();
            let head = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 24,
                biHeight: -24,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            };
            let mut px = vec![0u8; p.px.len()];
            let dc = CreateCompatibleDC(None);
            assert_eq!(
                GetDIBits(dc, i.hbmColor, 0, 24, Some(px.as_mut_ptr() as _), &mut BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS),
                24
            );
            assert!(px == p.px);
            let _ = DeleteDC(dc);
            let _ = DeleteObject(i.hbmColor.into());
            let _ = DeleteObject(i.hbmMask.into());
            let _ = DestroyIcon(icon);
            let count = || (GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS), GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS));
            let before = count();
            for _ in 0..200 {
                assert!(place(HWND::default(), Look::Ready, "x") || !explorer(|e| e.there));
            }
            let after = count();
            // (the other tests make a few at the same time)
            assert!(after.0 < before.0 + 100 && after.1 < before.1 + 100, "{before:?} {after:?}");
        }
    }

    #[test]
    fn each_mark_is_told_by_its_shape() {
        pix::init_thread();
        for size in [16, 20, 24, 32, 40] {
            let all = [Look::Off, Look::Waiting, Look::Ready, Look::Problem].map(|l| picture(l, size).unwrap());
            let alpha = |p: &Pix, x: f32, y: f32| p.px[((y * p.h as f32) as u32 * p.w + (x * p.w as f32) as u32) as usize * 4 + 3];
            let [off, ring, dot, triangle] = &all;
            assert!(all.iter().all(|p| (p.w, p.h) == (size, size)));
            // the middle of the mark: empty for the ring, full for the others
            let m = 1.0 - 4.5 / 16.0;
            assert!(alpha(ring, m, m) < 40 && alpha(dot, m, m) == 255 && alpha(triangle, m, m) == 255, "{size}");
            // the rows of its colour: as wide above its middle as below for the dot, not for the triangle
            let rows = |p: &Pix, c: Color| -> Vec<usize> {
                let near = |q: &[u8]| [c.b, c.g, c.r].iter().zip(q).all(|(c, v)| (c * 255.0 - *v as f32).abs() < 3.0) && q[3] > 200;
                let all = p.px.as_chunks::<4>().0.chunks(size as usize).map(|r| r.iter().filter(|q| near(&q[..])).count());
                all.filter(|n| *n > 0).collect()
            };
            let of = |p: &Pix, l: Look| rows(p, Mark::of(l, size).unwrap().colour);
            let (d, t) = (of(dot, Look::Ready), of(triangle, Look::Problem));
            assert!(d[0].abs_diff(d[d.len() - 1]) <= 1 && d[d.len() / 2] >= size as usize / 2 - 1, "{size}: {d:?}");
            assert!(t.is_sorted_by(|a, b| a <= b || a - b <= 2) && t[t.len() - 1] >= t[0] + size as usize / 3, "{size}: {t:?}");
            // apart from the icon: something is empty between them
            assert!((0..size).any(|i| all[2].px[((i * size + i) * 4 + 3) as usize] < 90), "{size}");
            assert!(off.px.as_chunks::<4>().0.iter().all(|q| q[0] == q[1] && q[1] == q[2]), "grey");
            assert!(alpha(off, 0.5, 0.5) == 255);
        }
    }

    /// The four icons, on dark and on light taskbars, in their size and magnified: PLUME_REPLAY_PICTURES is the file.
    #[test]
    #[ignore = "makes a picture"]
    fn a_sheet_of_them() {
        let Some(file) = std::env::var_os("PLUME_REPLAY_PICTURES") else { return };
        pix::init_thread();
        let sizes = [16u32, 20, 24, 32];
        let (cell, big) = (300u32, 8u32);
        let mut out = Pix::new(4 * cell, sizes.len() as u32 * 2 * 272);
        let mut y0 = 0;
        for size in sizes {
            for paper in [0x1cu8, 0xee] {
                for (i, look) in [Look::Off, Look::Waiting, Look::Ready, Look::Problem].into_iter().enumerate() {
                    let p = picture(look, size).unwrap();
                    for y in 0..272u32 {
                        for x in 0..cell {
                            let on = |ox: u32, oy: u32, k: u32| {
                                let (x, y) = (x.checked_sub(ox)? / k, y.checked_sub(oy)? / k);
                                (x < size && y < size).then(|| &p.px[((y * size + x) * 4) as usize..][..4])
                            };
                            let q = on(8, 8, big).or_else(|| on(cell - 34, 8, 1));
                            let to = &mut out.px[(((y0 + y) * 4 * cell + i as u32 * cell + x) * 4) as usize..][..4];
                            let a = q.map_or(0.0, |q| q[3] as f32 / 255.0);
                            (0..3).for_each(|i| to[i] = (paper as f32 * (1.0 - a) + q.map_or(0.0, |q| q[i] as f32) * a) as u8);
                            to[3] = 255;
                        }
                    }
                }
                y0 += 272;
            }
        }
        std::fs::write(file, pix::encode(&out, None).unwrap()).unwrap();
    }
}
