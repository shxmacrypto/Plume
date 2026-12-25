//! A word over the game, in a corner of its screen, for a moment. It never takes the keyboard nor the mouse (clicks go
//! through it), and is left out of the clips. Drawn once, by the processor: the game keeps the whole graphics card, and
//! nothing stays in memory once it has gone.

use crate::{
    draw::{col, rf},
    sys,
};
use plume_ui::{
    Color, Gfx, Rect, Theme,
    icons::{Icon, Part},
    parts::{ink_on, readable},
    rect,
    window::zoom,
};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::*,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, HSTRING, Result, w},
};
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Saved,
    Failed,
    Info,
}

/// Shows it on this screen for `secs` seconds, in place of the one before. From the thread of the windows.
pub fn show(gfx: &Rc<Gfx>, theme: &Theme, on: HMONITOR, kind: Kind, title: &str, words: &str, secs: f32) {
    #[cfg(feature = "test-hook")]
    TOLD.with(|t| *t.borrow_mut() = Some((kind, title.into(), words.into())));
    // a game that holds the screen would be disturbed, and nothing would be seen: the sound says it
    if exclusive() {
        return hide();
    }
    let (on, screen) = screen_of(on);
    let k = scale_of(on) * zoom();
    let Ok(image) = draw(gfx, theme, kind, title, words, k) else { return hide() };
    let at = place((screen.left, screen.top, screen.right), image.size.cx, k);
    // the one shown now changes in its place: it does not go and come back
    let old = UP.with(|u| u.borrow_mut().take());
    let (hwnd, seen) = match old {
        Some(mut o) => (std::mem::take(&mut o.hwnd), o.seen),
        None => (HWND::default(), 0.0),
    };
    let hwnd = if hwnd.is_invalid() { make_window(at, image.size) } else { Ok(hwnd) };
    let Ok(hwnd) = hwnd else { return };
    let mut up = Up { hwnd, image, at, seen: if motion() { seen } else { 1.0 }, moved: Instant::now(), leaves: false };
    unsafe {
        let _ = SetWindowTextW(hwnd, &HSTRING::from(crate::i18n::then(title, words).as_str()));
        up.lay();
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let stay = if secs.is_finite() { secs.clamp(0.5, 30.0) } else { 3.0 };
        SetTimer(Some(hwnd), STAY, (stay * 1000.0) as u32, None);
    }
    if up.seen < 1.0 && !fade(hwnd) {
        up.seen = 1.0;
        up.lay();
    }
    UP.with(|u| *u.borrow_mut() = Some(up));
}

/// Takes it away at once.
pub fn hide() {
    // (taken out first: its window ends by sending messages here)
    let up = UP.with(|u| u.borrow_mut().take());
    drop(up);
}

// ---- its window ----

/// It appears and goes in this time.
const FADE: Duration = Duration::from_millis(150);
/// Its only timer: the end of its stay.
const STAY: usize = 1;
/// The next image of a fade.
const WM_STEP: u32 = WM_APP + 1;

thread_local! {
    static UP: RefCell<Option<Up>> = const { RefCell::new(None) };
}

/// The one on the screen.
struct Up {
    hwnd: HWND,
    image: Image,
    at: POINT,
    /// From 0 (nothing) to 1.
    seen: f32,
    moved: Instant,
    leaves: bool,
}

impl Up {
    /// Gives the picture to Windows, as visible as it is now.
    fn lay(&self) {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (self.seen.clamp(0.0, 1.0) * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let (size, from) = (self.image.size, POINT::default());
        unsafe {
            let _ = UpdateLayeredWindow(self.hwnd, None, Some(&self.at), Some(&size), Some(self.image.dc), Some(&from), COLORREF(0), Some(&blend), ULW_ALPHA);
        }
    }

    /// One image of its coming or its going. False: it has gone.
    fn step(&mut self) -> bool {
        let more = self.moved.elapsed().as_secs_f32() / FADE.as_secs_f32();
        self.moved = Instant::now();
        if !self.leaves && self.seen >= 1.0 {
            return true;
        }
        self.seen = (self.seen + if self.leaves { -more } else { more }).clamp(0.0, 1.0);
        if self.leaves && self.seen <= 0.0 {
            return false;
        }
        self.lay();
        true
    }
}

/// Asks for the images of a fade, a short thread for its time: a timer would wait for the app's own window to be drawn,
/// and the word would come all at once. False: there will be none.
fn fade(hwnd: HWND) -> bool {
    let (to, start) = (hwnd.0 as isize, Instant::now());
    let ask = move || loop {
        std::thread::sleep(Duration::from_millis(10));
        // (the last one is asked once all the time has passed: a fade never stops half way)
        let last = start.elapsed() > FADE + Duration::from_millis(20);
        if unsafe { PostMessageW(Some(HWND(to as _)), WM_STEP, WPARAM(0), LPARAM(0)) }.is_err() || last {
            return;
        }
    };
    std::thread::Builder::new().name("fade".into()).spawn(ask).is_ok()
}

impl Drop for Up {
    fn drop(&mut self) {
        if !self.hwnd.is_invalid() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

fn make_window(at: POINT, size: SIZE) -> Result<HWND> {
    unsafe {
        let me = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW { lpfnWndProc: Some(heard), hInstance: me, lpszClassName: w!("PlumeReplayWord"), ..Default::default() };
        // (refused the second time: it is there already)
        RegisterClassW(&class);
        let ex = WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED;
        let hwnd = CreateWindowExW(ex, class.lpszClassName, None, WS_POPUP, at.x, at.y, size.cx, size.cy, None, None, Some(me), None)?;
        // (before Windows 10 2004 this is refused: it would be in the clips, so it is not shown; tests take a picture of it
        // with PLUME_REPLAY_EXCLUDE=0)
        if (!cfg!(feature = "test-hook") || std::env::var("PLUME_REPLAY_EXCLUDE").as_deref() != Ok("0"))
            && let Err(e) = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)
        {
            let _ = DestroyWindow(hwnd);
            return Err(e);
        }
        Ok(hwnd)
    }
}

unsafe extern "system" fn heard(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER | WM_STEP => {
            let stays = UP.with(|u| {
                let Ok(mut u) = u.try_borrow_mut() else { return true };
                let Some(up) = u.as_mut().filter(|u| u.hwnd == hwnd) else { return true };
                if msg == WM_STEP {
                    return up.step();
                }
                unsafe {
                    let _ = KillTimer(Some(hwnd), STAY);
                }
                (up.leaves, up.moved) = (true, Instant::now());
                motion() && fade(hwnd)
            });
            if !stays {
                hide();
            }
            LRESULT(0)
        }
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        // the screens changed: its place may no longer exist
        WM_DISPLAYCHANGE => {
            hide();
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// This screen and its room. The game may have just closed, or its screen been unplugged: then the main one, since what
/// is said ("Clip saved") still has to be read.
fn screen_of(on: HMONITOR) -> (HMONITOR, RECT) {
    let r = sys::monitor_rect(on);
    if r.right > r.left {
        return (on, r);
    }
    let main = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
    (main, sys::monitor_rect(main))
}

/// The scale of a screen: 1.5 at 150 %.
fn scale_of(on: HMONITOR) -> f32 {
    let (mut x, mut y) = (0, 0);
    let known = unsafe { GetDpiForMonitor(on, MDT_EFFECTIVE_DPI, &mut x, &mut y) }.is_ok();
    if known && x > 0 { x as f32 / 96.0 } else { 1.0 }
}

/// Where the picture goes so that the card is at the top right of a screen (its left, top and right).
fn place((left, top, right): (i32, i32, i32), wide: i32, k: f32) -> POINT {
    let gap = ((EDGE - ROOM) * k).round() as i32;
    POINT { x: (right - gap - wide).max(left), y: top + gap }
}

/// A game holds the whole screen for itself: words over it are not shown (tests: PLUME_REPLAY_EXCLUSIVE, whatever the PC
/// is doing).
pub fn exclusive() -> bool {
    if cfg!(feature = "test-hook") {
        return std::env::var_os("PLUME_REPLAY_EXCLUSIVE").is_some();
    }
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN)
}

/// Windows' "Animation effects" (tests: PLUME_UI_MOTION, as for the kit).
fn motion() -> bool {
    if let Some(v) = std::env::var_os("PLUME_UI_MOTION") {
        return v != "0";
    }
    let mut on = BOOL(1);
    let r = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut BOOL as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    !cfg!(feature = "test-hook") && (r.is_err() || on.as_bool())
}

// ---- its picture ----

/// From the card to the edges of the screen, and the room around it for its shadow.
const EDGE: f32 = 24.0;
const ROOM: f32 = 22.0;
const WIDE: (f32, f32) = (280.0, 380.0);
const PAD: (f32, f32) = (16.0, 14.0);
const MARK: f32 = 28.0;
const GAP: f32 = 13.0;
const TITLE: (f32, i32, f32) = (14.0, 600, 19.0);
const WORDS: (f32, i32, f32) = (12.5, 400, 17.0);
const BETWEEN: f32 = 2.0;

const TICK: Icon = Icon { name: "word_tick", vb: 28.0, parts: &[Part::P("M8.6 14.4l3.7 3.7 7.3-7.6")] };
const TRIANGLE: Icon = Icon { name: "word_triangle", vb: 28.0, parts: &[Part::P("M14 4.6 25 23.4H3z")] };
const BANG: Icon = Icon { name: "word_bang", vb: 28.0, parts: &[Part::P("M14 11.2v5.4M14 20.4h.01")] };
const LETTER: Icon = Icon { name: "word_i", vb: 28.0, parts: &[Part::P("M14 13.3v6.4M14 8.7h.01")] };

/// A picture Windows can lay over the screen: 4 bytes a pixel, the colours already multiplied by the alpha.
struct Image {
    dc: HDC,
    bitmap: HBITMAP,
    size: SIZE,
}

impl Image {
    fn new(w: i32, h: i32) -> Option<Image> {
        let head =
            BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let info = BITMAPINFO { bmiHeader: head, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        unsafe {
            let dc = CreateCompatibleDC(None);
            let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            SelectObject(dc, bitmap.into());
            Some(Image { dc, bitmap, size: SIZE { cx: w, cy: h } })
        }
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

/// One line, or a whole text (`wrap`) in a width.
fn layout(gfx: &Gfx, s: &str, font: (f32, i32, f32), wide: f32, wrap: bool) -> Result<IDWriteTextLayout> {
    unsafe {
        let family = HSTRING::from(gfx.ui_font);
        let (style, stretch) = (DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL);
        let f = gfx.dw.CreateTextFormat(&family, gfx.ui_fonts.as_ref(), DWRITE_FONT_WEIGHT(font.1), style, stretch, font.0, w!(""))?;
        f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
        let sign = gfx.dw.CreateEllipsisTrimmingSign(&f)?;
        if !wrap {
            f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign)?;
        }
        gfx.dw.CreateTextLayout(&s.encode_utf16().collect::<Vec<_>>(), &f, wide.max(1.0), 1000.0)
    }
}

/// The lines of a text in a width, `most` of them: the last one holds all the rest, and is cut by an ellipsis if it is
/// too long.
fn lines(gfx: &Gfx, s: &str, font: (f32, i32, f32), wide: f32, most: usize) -> Result<Vec<String>> {
    // (a path or a name never brings its own lines)
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.is_empty() {
        return Ok(Vec::new());
    }
    let whole = layout(gfx, &s, font, wide, true)?;
    let mut n = 0;
    // (without room for them, Windows only says how many there are)
    let _ = unsafe { whole.GetLineMetrics(None, &mut n) };
    if n < 2 {
        return Ok(vec![s]);
    }
    let mut each = vec![DWRITE_LINE_METRICS::default(); n as usize];
    unsafe { whole.GetLineMetrics(Some(&mut each), &mut n)? };
    let units: Vec<u16> = s.encode_utf16().collect();
    let (mut rest, mut out) = (&units[..], Vec::new());
    for l in &each[..each.len().min(most) - 1] {
        let (a, b) = rest.split_at((l.length as usize).min(rest.len()));
        out.push(a);
        rest = b;
    }
    out.push(rest);
    Ok(out.into_iter().map(|p| String::from_utf16_lossy(p).trim().to_string()).collect())
}

fn width(gfx: &Gfx, s: &str, font: (f32, i32, f32)) -> Result<f32> {
    let mut m = DWRITE_TEXT_METRICS::default();
    unsafe { layout(gfx, s, font, 10_000.0, false)?.GetMetrics(&mut m)? };
    Ok(m.width.ceil())
}

/// The card with its shadow, `k` pixels for a unit.
fn draw(gfx: &Gfx, t: &Theme, kind: Kind, title: &str, words: &str, k: f32) -> Result<Image> {
    let beside = 2.0 * PAD.0 + MARK + GAP;
    let longest = width(gfx, title, TITLE)?.max(width(gfx, words, WORDS)?) + 1.0;
    let wide = (longest + beside).clamp(WIDE.0, WIDE.1).ceil();
    let room = wide - beside;
    let (top, under) = (lines(gfx, title, TITLE, room, 2)?, lines(gfx, words, WORDS, room, 3)?);
    let text_h = top.len() as f32 * TITLE.2 + under.len() as f32 * WORDS.2 + if under.is_empty() { 0.0 } else { BETWEEN };
    let high = text_h.max(MARK) + 2.0 * PAD.1;
    let (w, h) = (((wide + 2.0 * ROOM) * k).ceil() as i32, ((high + 2.0 * ROOM) * k).ceil() as i32);
    let image = Image::new(w, h).ok_or_else(windows::core::Error::empty)?;
    let props = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0 * k,
        dpiY: 96.0 * k,
        ..Default::default()
    };
    unsafe {
        let rt = gfx.d2d.CreateDCRenderTarget(&props)?;
        rt.BindDC(image.dc, &RECT { left: 0, top: 0, right: w, bottom: h })?;
        rt.BeginDraw();
        rt.Clear(None);
        // (no colour under the letters: they are laid over whatever the game shows)
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let ink = rt.CreateSolidColorBrush(&col(Color::hex(0)), None)?;
        let pen = Pen { rt: &rt, ink: &ink, gfx };
        // on whole pixels: its edges are sharp
        let snap = |v: f32| (v * k).round() / k;
        let card = rect(snap(ROOM), snap(ROOM), snap(wide), snap(high));
        pen.shadow(card);
        // (a game moves behind: nothing of it shows through, with the glass look too)
        let paper = t.solid.over(t.bg);
        pen.round(card, CORNER, paper);
        pen.edge(card, if t.dark { Color::hexa(0xffffff, 0.14) } else { Color::hexa(0x000000, 0.1) }, 1.0 / k);
        pen.mark(kind, t, paper, rect(card.x + PAD.0, card.y + (card.h - MARK) / 2.0, MARK, MARK));
        let x = card.x + PAD.0 + MARK + GAP;
        let mut y = card.y + (card.h - text_h) / 2.0;
        for l in &top {
            pen.text(l, rect(x, y, room, TITLE.2), TITLE, t.t1)?;
            y += TITLE.2;
        }
        y += BETWEEN;
        for l in &under {
            pen.text(l, rect(x, y, room, WORDS.2), WORDS, t.t2)?;
            y += WORDS.2;
        }
        rt.EndDraw(None, None)?;
        let _ = GdiFlush();
    }
    Ok(image)
}

/// The corners of the card.
const CORNER: f32 = 14.0;

struct Pen<'a> {
    rt: &'a ID2D1DCRenderTarget,
    ink: &'a ID2D1SolidColorBrush,
    gfx: &'a Gfx,
}

impl Pen<'_> {
    unsafe fn round(&self, q: Rect, radius: f32, c: Color) {
        unsafe {
            self.ink.SetColor(&col(c));
            self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rf(q), radiusX: radius, radiusY: radius }, self.ink);
        }
    }

    /// A line inside the edge.
    unsafe fn edge(&self, q: Rect, c: Color, wide: f32) {
        let (q, radius) = (q.inset(wide / 2.0), CORNER - wide / 2.0);
        unsafe {
            self.ink.SetColor(&col(c));
            self.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rf(q), radiusX: radius, radiusY: radius }, self.ink, wide, None);
        }
    }

    /// Soft, a little lower than the card; it fades to nothing inside [`ROOM`].
    unsafe fn shadow(&self, q: Rect) {
        const N: i32 = 17;
        for i in (1..=N).rev() {
            let grow = i as f32;
            let near = 1.0 - (grow - 1.0) / N as f32;
            unsafe {
                self.round(rect(q.x - grow, q.y - grow + 4.0, q.w + 2.0 * grow, q.h + 2.0 * grow), CORNER + grow, Color::hexa(0x000000, 0.045 * near * near))
            };
        }
    }

    unsafe fn icon(&self, ic: &Icon, q: Rect, c: Color, wide: f32, full: bool) {
        let s = q.w / ic.vb;
        let shape = self.gfx.icon(ic);
        unsafe {
            self.ink.SetColor(&col(c));
            self.rt.SetTransform(&Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: q.x, M32: q.y });
            if full {
                self.rt.FillGeometry(&shape, self.ink, None);
            }
            self.rt.DrawGeometry(&shape, self.ink, wide, &self.gfx.round);
            self.rt.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
        }
    }

    /// A tick in a disc, a triangle, an i in a disc: the shape alone says which, without the colour.
    unsafe fn mark(&self, kind: Kind, t: &Theme, paper: Color, q: Rect) {
        let full = match kind {
            Kind::Saved => t.green,
            Kind::Failed => t.orange,
            Kind::Info => readable(t.accent, paper).mix(t.accent, 0.7),
        };
        let on = ink_on(full);
        unsafe {
            if kind == Kind::Failed {
                self.icon(&TRIANGLE, q, full, 3.4, true);
                return self.icon(&BANG, q, on, 2.4, false);
            }
            self.round(q.inset(1.0), q.w / 2.0, full);
            self.icon(if kind == Kind::Saved { &TICK } else { &LETTER }, q, on, if kind == Kind::Saved { 2.5 } else { 2.6 }, false);
        }
    }

    unsafe fn text(&self, s: &str, q: Rect, font: (f32, i32, f32), c: Color) -> Result<()> {
        unsafe {
            let l = layout(self.gfx, s, font, q.w, false)?;
            l.SetMaxHeight(q.h)?;
            l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            self.ink.SetColor(&col(c));
            self.rt.DrawTextLayout(Vector2 { X: q.x, Y: q.y }, &l, self.ink, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
        Ok(())
    }
}

// ---- tests ----

#[cfg(feature = "test-hook")]
type Told = (Kind, String, String);
#[cfg(feature = "test-hook")]
thread_local! {
    static TOLD: RefCell<Option<Told>> = const { RefCell::new(None) };
}

/// Tests: the last word asked for, and where it is while it is shown (in pixels, its shadow included; from 0 to 1).
#[cfg(feature = "test-hook")]
#[allow(clippy::type_complexity)]
pub fn told() -> Option<(Told, Option<([i32; 4], f32)>)> {
    let up = UP.with(|u| u.borrow().as_ref().map(|u| ([u.at.x, u.at.y, u.image.size.cx, u.image.size.cy], u.seen)));
    TOLD.with(|t| t.borrow().clone()).map(|t| (t, up))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pix::{self, Pix};

    fn gfx() -> Gfx {
        pix::init_thread();
        Gfx::new().unwrap()
    }

    /// The pixels of a picture (their colours multiplied by the alpha).
    fn pixels(i: &Image) -> Pix {
        let mut p = Pix::new(i.size.cx as u32, i.size.cy as u32);
        let mut b = BITMAP::default();
        unsafe {
            assert!(GetObjectW(i.bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut BITMAP as _)) > 0);
            // SAFETY: the bits of a bitmap of that size, that lives as long as the picture
            let n = p.px.len();
            p.px.copy_from_slice(std::slice::from_raw_parts(b.bmBits as *const u8, n));
        }
        p
    }

    const LONG: &str = "Le clip n’a pas pu être enregistré dans D:\\Mes vidéos\\Captures\\Jeux. Ce qui est gardé en mémoire est toujours là : libérez de la place et appuyez à nouveau sur la touche.";

    #[test]
    fn a_long_text_takes_two_lines() {
        let g = gfx();
        assert!(lines(&g, " \n ", WORDS, 200.0, 2).unwrap().is_empty());
        assert_eq!(lines(&g, "Clip saved", WORDS, 200.0, 2).unwrap(), ["Clip saved"]);
        let two = lines(&g, LONG, WORDS, 290.0, 2).unwrap();
        assert!(two.len() == 2 && two.join(" ") == LONG, "nothing is lost before the drawing cuts it: {two:?}");
        assert!(width(&g, &two[0], WORDS).unwrap() <= 291.0);
        // a name without a space, longer than the line
        assert_eq!(lines(&g, &"x".repeat(300), WORDS, 290.0, 2).unwrap().concat(), "x".repeat(300));
    }

    #[test]
    fn what_to_do_is_said_whole() {
        let g = gfx();
        let french = [
            "Choisissez le mode fenêtré sans bordure dans les réglages vidéo du jeu. Quelques jeux interdisent d'être enregistrés.",
            "C'est une édition N : ajoutez le Media Feature Pack dans les fonctionnalités facultatives de Windows, puis redémarrez le PC.",
        ];
        for s in [crate::engine::Trouble::Black, crate::engine::Trouble::NoWindowsPart].map(|t| crate::ui::trouble(t).1).into_iter().chain(french) {
            let room = WIDE.1 - 2.0 * PAD.0 - MARK - GAP;
            for l in lines(&g, s, WORDS, room, 3).unwrap() {
                assert!(width(&g, &l, WORDS).unwrap() <= room + 1.0, "cut: {l}");
            }
        }
    }

    #[test]
    fn its_size_and_its_place() {
        let (g, t) = (gfx(), Theme::dark());
        let size = |title: &str, words: &str, k: f32| draw(&g, &t, Kind::Info, title, words, k).unwrap().size;
        let (least, most, high) = (WIDE.0 + 2.0 * ROOM, WIDE.1 + 2.0 * ROOM, MARK + 2.0 * (PAD.1 + ROOM));
        let short = size("Clip saved", "", 1.0);
        assert_eq!((short.cx, short.cy), (least as i32, high as i32));
        assert_eq!((size(LONG, LONG, 1.0).cx, size(LONG, LONG, 2.0).cx), (most as i32, most as i32 * 2));
        // the card, without its shadow, is 24 units from the edges, on whichever screen
        for (k, screen) in [(1.0, (0, 0, 1920)), (1.5, (-2560, 300, 0)), (2.0, (1920, -200, 5760))] {
            let s = size("Clip saved", "Game", k);
            let at = place(screen, s.cx, k);
            let room = (ROOM * k).round() as i32;
            assert!((screen.2 - (at.x + s.cx - room) - (EDGE * k) as i32).abs() <= 1 && (at.y + room - screen.1 - (EDGE * k) as i32).abs() <= 1);
            assert!(at.x + s.cx <= screen.2, "never on the next screen");
        }
    }

    #[test]
    fn a_game_that_has_closed_is_on_the_main_screen() {
        // (what Windows answers for a window that is no longer there: no screen)
        let gone = sys::monitor_of(HWND(0x7fff_fff0 as _));
        let (main, room) = screen_of(gone);
        assert!(!main.is_invalid() && (room.left, room.top) == (0, 0) && room.right > 0, "{room:?}");
        assert_eq!(screen_of(main).0, main);
    }

    #[test]
    fn the_shadow_ends_inside_the_picture() {
        let g = gfx();
        for t in [Theme::dark(), Theme::light(), Theme::glass(true)] {
            let p = pixels(&draw(&g, &t, Kind::Failed, "Title", "Words", 1.25).unwrap());
            let alpha = |x: u32, y: u32| p.px[((y * p.w + x) * 4 + 3) as usize];
            assert!((0..p.w).all(|x| alpha(x, 0) <= 1 && alpha(x, p.h - 1) <= 3) && (0..p.h).all(|y| alpha(0, y) <= 1 && alpha(p.w - 1, y) <= 1));
            assert_eq!(alpha(p.w / 2, p.h / 2), 255, "the card itself hides what is behind it");
        }
    }

    /// Every kind, in dark and in light, over a made-up game: PLUME_REPLAY_PICTURES is the file.
    #[test]
    #[ignore = "makes a picture"]
    fn a_sheet_of_them() {
        let Some(file) = std::env::var_os("PLUME_REPLAY_PICTURES") else { return };
        let k = std::env::var("PLUME_REPLAY_SCALE").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0f32);
        let g = gfx();
        let all = [
            (Kind::Saved, "Clip enregistré · 1:00", "Exemple de jeu"),
            (Kind::Saved, "Clip enregistré · 0:30", ""),
            (Kind::Info, "Plume Replay est toujours là", "Près de l’horloge. Pour le quitter, utilisez le menu de son icône."),
            (Kind::Info, "Un jeu dont le nom est vraiment très long, édition complète est un jeu", "Ses derniers instants sont gardés à partir de maintenant."),
            (Kind::Failed, "Rien à enregistrer", "Aucun jeu n’est gardé en ce moment."),
            (Kind::Failed, "Le disque est plein", LONG),
        ];
        let (w, h) = ((424.0 * k) as u32 + 8, (152.0 * k) as u32);
        let mut out = Pix::new(w * 3, h * all.len() as u32);
        for (i, q) in out.px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i as u32 % (w * 3), i as u32 / (w * 3));
            let wave = ((x as f32 / 37.0).sin() * (y as f32 / 23.0).cos() * 40.0) as i32;
            let c = [[60, 90, 50], [225, 215, 200], [30, 24, 40]][(x / w) as usize].map(|v: i32| (v + wave).clamp(0, 255) as u8);
            *q = [c[0], c[1], c[2], 255];
        }
        for (row, (kind, title, words)) in all.into_iter().enumerate() {
            for (column, t) in [Theme::dark(), Theme::light(), Theme::glass(true)].iter().enumerate() {
                let p = pixels(&draw(&g, t, kind, title, words, k).unwrap());
                for y in 0..p.h.min(h) {
                    for x in 0..p.w.min(w) {
                        let from = &p.px[((y * p.w + x) * 4) as usize..][..4];
                        let to = &mut out.px[(((row as u32 * h + y) * out.w + column as u32 * w + x) * 4) as usize..][..4];
                        (0..3).for_each(|i| to[i] = (from[i] as u32 + to[i] as u32 * (255 - from[3] as u32) / 255).min(255) as u8);
                    }
                }
            }
        }
        std::fs::write(file, pix::encode(&out, None).unwrap()).unwrap();
    }
}
