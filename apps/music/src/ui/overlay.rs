//! The lyrics over a game: a window of its own, see-through, always on top, that clicks go through. It is drawn into
//! a picture with an alpha channel and given to Windows whole (a layered window), so only the words and what the
//! theme puts around them hide the game. Ctrl+Shift+L shows it (Plume Music goes down to the taskbar) or hides it.
//! To move it and change its size, "Move and resize" makes it catch the mouse until "Done".

use super::{App, with_app};
use crate::{art, i18n::tr};
use plume_ui::{Color, Cx, Sender};
use std::{
    cell::Cell,
    collections::HashMap,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::{
            Direct2D::{
                Common::{D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT},
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_FEATURE_LEVEL_DEFAULT,
                D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
                D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1Bitmap, ID2D1Brush,
                ID2D1DCRenderTarget, ID2D1SolidColorBrush,
            },
            DirectWrite::{
                DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP, IDWriteTextFormat, IDWriteTextLayout,
            },
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::{
                AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
                DeleteObject, GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect,
                MonitorFromWindow, SelectObject,
            },
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey},
            WindowsAndMessaging::{
                CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, GWL_EXSTYLE, GWLP_USERDATA, GetClientRect, GetWindowLongPtrW,
                GetWindowLongW, GetWindowRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT,
                HTTRANSPARENT, HWND_TOPMOST, IDC_ARROW, LoadCursorW, MA_NOACTIVATE, MINMAXINFO, RegisterClassExW, SW_HIDE, SW_MINIMIZE, SW_SHOWNOACTIVATE,
                SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowLongPtrW, SetWindowLongW, SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow,
                WM_EXITSIZEMOVE, WM_GETMINMAXINFO, WM_HOTKEY, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_NCDESTROY, WM_NCHITTEST, WM_NCRBUTTONUP, WM_SIZE, WNDCLASSEXW,
                WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
    core::{PCWSTR, w},
};
use windows_numerics::{Matrix3x2, Vector2};

/// The window timer of the main window that draws the overlay.
pub const TIMER: usize = 5;
const HOTKEY: i32 = 0x504c;

/// The themes: their name in the settings and their size when first shown (DIP).
pub const THEMES: [(&str, f32, f32); 7] = [
    ("shadow", 900.0, 170.0),
    ("karaoke", 900.0, 150.0),
    ("line", 620.0, 84.0),
    ("veil", 900.0, 150.0),
    ("column", 400.0, 340.0),
    ("card", 340.0, 430.0),
    ("glass", 420.0, 300.0),
];

pub fn theme_labels() -> [&'static str; 7] {
    [tr("Soft shadow"), tr("Karaoke"), tr("One line"), tr("Light veil"), tr("Column"), tr("Glass card"), tr("Glass")]
}

/// The colors of the line being sung.
pub const COLORS: [&str; 7] = ["cover", "white", "rose", "blue", "green", "orange", "violet"];

/// What the window procedure reads (the window's own data).
struct WinData {
    sender: Sender,
    editing: Cell<bool>,
    /// "Done", in the window's pixels.
    done: Cell<RECT>,
}

/// The picture the window shows.
struct Surface {
    w: i32,
    h: i32,
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    /// The pixels (read by the tests only).
    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    bits: *mut u8,
    rt: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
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

pub struct Overlay {
    pub hwnd: HWND,
    data: *const WinData,
    surf: Option<Surface>,
    /// Turned on (Ctrl+Shift+L, the menu, the settings).
    pub on: bool,
    pub editing: bool,
    /// 0 hidden … 1 there.
    alpha: f32,
    last: Instant,
    formats: HashMap<(u32, u32, u8), IDWriteTextFormat>,
    /// The line sung, and since when.
    line: Option<usize>,
    line_at: Instant,
    /// The column and the card: the line they are on, softly (a fraction while they move).
    pos: f32,
    /// The cover of the card: its source, and the picture on this surface.
    cover: Option<(String, Option<ID2D1Bitmap>)>,
    /// The window is shown by Windows.
    shown: bool,
    /// Windows gave Ctrl+Shift+L to this window (false: another program has it. None: a test, never asked), and when it was
    /// last asked for.
    pub keys: Option<bool>,
    asked: Instant,
    /// What the picture was drawn from (None: draw it again).
    drawn: Option<Image>,
    /// For the tests: images drawn, and how many times to fail (making the surface, ending an image).
    #[cfg(feature = "test-hook")]
    pub images: u32,
    #[cfg(feature = "test-hook")]
    pub fail: (u32, u32),
}

/// Everything an image of the words is drawn from: the same again, and there is nothing to draw (a song paused, or
/// between two lines).
#[derive(PartialEq)]
struct Image {
    theme: &'static str,
    alpha: f32,
    sung: Sung,
    pos: f32,
    color: Color,
    bg: f32,
    size_k: f32,
    fresh: f32,
    glass: Option<Glassy>,
    dpi: f32,
}

/// While another program has Ctrl+Shift+L, it is asked for again this often (that program may be closed).
const KEYS_AGAIN: Duration = Duration::from_secs(5);

/// Asks Windows for a shortcut of the whole computer. False: another program has it.
fn take(hwnd: Option<HWND>, mods: HOT_KEY_MODIFIERS, key: u32) -> bool {
    unsafe { RegisterHotKey(hwnd, HOTKEY, mods | MOD_NOREPEAT, key) }.is_ok()
}

/// Ctrl+Shift+L, for this window. None: a test (it would take the keys of the whole computer).
fn take_keys(hwnd: HWND) -> Option<bool> {
    std::env::var_os("PLUME_MUSIC_TEST_PORT").is_none().then(|| take(Some(hwnd), MOD_CONTROL | MOD_SHIFT, 'L' as u32))
}

/// What the settings say of the shortcut.
pub fn keys_line(keys: Option<bool>) -> &'static str {
    if keys == Some(false) {
        tr("Another program uses Ctrl+Shift+L: use this switch, or close that program.")
    } else {
        tr("Ctrl+Shift+L shows or hides them, from any game.")
    }
}

/// The work area of a screen.
fn work_area(m: HMONITOR) -> Option<RECT> {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(m, &mut mi) }.as_bool().then_some(mi.rcWork)
}

/// Enough of the window (left, top, width, height) is on this screen to be seen and caught.
fn in_sight([x, y, w, h]: [i32; 4], work: &RECT) -> bool {
    (x + w).min(work.right) - x.max(work.left) >= 80 && (y + h).min(work.bottom) - y.max(work.top) >= 40
}

/// The window would be seen there now (the screen it was left on may be gone).
pub(super) fn on_a_screen(r: [i32; 4]) -> bool {
    let rc = RECT { left: r[0], top: r[1], right: r[0] + r[2], bottom: r[1] + r[3] };
    work_area(unsafe { MonitorFromRect(&rc, MONITOR_DEFAULTTONULL) }).is_some_and(|w| in_sight(r, &w))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn col(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }
}

fn rf(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let data = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WinData;
        if data.is_null() {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let d = &*data;
        match msg {
            WM_NCHITTEST => {
                if !d.editing.get() {
                    return LRESULT(HTTRANSPARENT as isize);
                }
                let (x, y) = ((lp.0 & 0xffff) as i16 as i32, ((lp.0 >> 16) & 0xffff) as i16 as i32);
                let mut r = RECT::default();
                let _ = GetWindowRect(hwnd, &mut r);
                let (px, py) = (x - r.left, y - r.top);
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                let done = d.done.get();
                if px >= done.left && px < done.right && py >= done.top && py < done.bottom {
                    return LRESULT(HTCLIENT as isize);
                }
                let e = 10;
                let corner = 26;
                let hit = if px >= w - corner && py >= h - corner {
                    HTBOTTOMRIGHT
                } else if px < e && py < e {
                    HTTOPLEFT
                } else if px >= w - e && py < e {
                    HTTOPRIGHT
                } else if px < e && py >= h - e {
                    HTBOTTOMLEFT
                } else if px < e {
                    HTLEFT
                } else if px >= w - e {
                    HTRIGHT
                } else if py < e {
                    HTTOP
                } else if py >= h - e {
                    HTBOTTOM
                } else {
                    HTCAPTION
                };
                LRESULT(hit as isize)
            }
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_LBUTTONUP | WM_NCRBUTTONUP => {
                d.sender.send(|h, cx| {
                    if let Some(app) = with_app(h) {
                        app.overlay_edit(false, cx);
                    }
                });
                LRESULT(0)
            }
            WM_SIZE | WM_EXITSIZEMOVE => {
                let end = msg == WM_EXITSIZEMOVE;
                d.sender.send(move |h, _| {
                    if let Some(app) = with_app(h) {
                        app.overlay_moved(end);
                    }
                });
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_GETMINMAXINFO => {
                let m = &mut *(lp.0 as *mut MINMAXINFO);
                m.ptMinTrackSize = POINT { x: 160, y: 56 };
                LRESULT(0)
            }
            WM_HOTKEY => {
                d.sender.send(|h, cx| {
                    if let Some(app) = with_app(h) {
                        app.toggle_overlay(cx);
                    }
                });
                LRESULT(0)
            }
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(data as *mut WinData));
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

impl Overlay {
    /// The window, hidden; with the shortcut (not in a test: it would take the keys of the whole computer).
    pub fn new(sender: Sender) -> Option<Overlay> {
        unsafe {
            let inst = GetModuleHandleW(None).ok()?;
            let class = w!("PlumeMusicLyricsOverlay");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(proc),
                hInstance: inst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassExW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                class,
                w!("Plume Music lyrics"),
                WS_POPUP,
                0,
                0,
                600,
                120,
                None,
                None,
                Some(inst.into()),
                None,
            )
            .ok()?;
            let data = Box::into_raw(Box::new(WinData { sender, editing: Cell::new(false), done: Cell::new(RECT::default()) }));
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, data as isize);
            Some(Overlay {
                hwnd,
                data,
                surf: None,
                on: false,
                editing: false,
                alpha: 0.0,
                last: Instant::now(),
                formats: HashMap::new(),
                line: None,
                line_at: Instant::now(),
                pos: 0.0,
                cover: None,
                shown: false,
                keys: take_keys(hwnd),
                asked: Instant::now(),
                drawn: None,
                #[cfg(feature = "test-hook")]
                images: 0,
                #[cfg(feature = "test-hook")]
                fail: (0, 0),
            })
        }
    }

    fn data(&self) -> &WinData {
        unsafe { &*self.data }
    }

    /// The picture of this source changed: read again.
    pub fn forget_cover(&mut self, src: &str) {
        if self.cover.as_ref().is_some_and(|c| c.0 == src) {
            self.cover = None;
            self.drawn = None;
        }
    }

    fn dpi(&self) -> f32 {
        unsafe { GetDpiForWindow(self.hwnd) }.max(96) as f32
    }

    /// Where the window is, in screen pixels.
    pub fn rect(&self) -> [i32; 4] {
        let mut r = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut r);
        }
        [r.left, r.top, r.right - r.left, r.bottom - r.top]
    }

    pub fn place(&self, r: [i32; 4]) {
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), r[0], r[1], r[2].max(160), r[3].max(56), SWP_NOACTIVATE);
        }
    }

    /// Clicks go through it, or it catches the mouse to be moved.
    fn set_editing(&mut self, on: bool) {
        self.editing = on;
        // (its frame and its "Done" come or go, even when the words stay as they are)
        self.drawn = None;
        self.data().editing.set(on);
        unsafe {
            let ex = GetWindowLongW(self.hwnd, GWL_EXSTYLE);
            let ex = if on { ex & !(WS_EX_TRANSPARENT.0 as i32) } else { ex | WS_EX_TRANSPARENT.0 as i32 };
            SetWindowLongW(self.hwnd, GWL_EXSTYLE, ex);
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    fn show(&mut self, on: bool) {
        if self.shown != on {
            self.shown = on;
            unsafe {
                let _ = ShowWindow(self.hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
    }

    fn format(&mut self, gfx: &plume_ui::Gfx, font: &str, size: f32, weight: u32, align: u8) -> Option<IDWriteTextFormat> {
        let key = ((size * 4.0) as u32, weight, align);
        if let Some(f) = self.formats.get(&key) {
            return Some(f.clone());
        }
        unsafe {
            let name = wide(&format!("{font}\0"));
            let f = gfx
                .dw
                .CreateTextFormat(
                    PCWSTR(name.as_ptr()),
                    gfx.fonts_for(font),
                    DWRITE_FONT_WEIGHT(weight as i32),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!(""),
                )
                .ok()?;
            let _ = f.SetTextAlignment(match align {
                1 => DWRITE_TEXT_ALIGNMENT_CENTER,
                2 => DWRITE_TEXT_ALIGNMENT_TRAILING,
                _ => DWRITE_TEXT_ALIGNMENT_LEADING,
            });
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            self.formats.insert(key, f.clone());
            Some(f)
        }
    }

    /// The picture, made again when the window changed size.
    fn surface(&mut self, d2d: &windows::Win32::Graphics::Direct2D::ID2D1Factory) -> Option<&Surface> {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let (w, h) = ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1));
        if self.surf.as_ref().is_some_and(|s| s.w == w && s.h == h) {
            return self.surf.as_ref();
        }
        self.surf = None;
        self.cover = None;
        self.drawn = None;
        unsafe {
            let dc = CreateCompatibleDC(None);
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            let old = SelectObject(dc, bmp.into());
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let made = d2d.CreateDCRenderTarget(&props).and_then(|rt| {
                rt.BindDC(dc, &RECT { left: 0, top: 0, right: w, bottom: h })?;
                let brush = rt.CreateSolidColorBrush(&col(Color::hex(0)), None)?;
                Ok((rt, brush))
            });
            #[cfg(feature = "test-hook")]
            let made = if self.fail.0 > 0 {
                self.fail.0 -= 1;
                Err(windows::Win32::Foundation::E_FAIL.into())
            } else {
                made
            };
            let Ok((rt, brush)) = made else {
                SelectObject(dc, old);
                let _ = DeleteObject(bmp.into());
                let _ = DeleteDC(dc);
                return None;
            };
            self.surf = Some(Surface { w, h, dc, bmp, old, bits: bits as *mut u8, rt, brush });
        }
        self.surf.as_ref()
    }

    /// The picture as it is: width, height and the pixels (blue, green, red, alpha; premultiplied).
    #[cfg(feature = "test-hook")]
    pub fn pixels(&self) -> Option<(i32, i32, Vec<u8>)> {
        let s = self.surf.as_ref()?;
        let n = (s.w * s.h * 4) as usize;
        Some((s.w, s.h, unsafe { std::slice::from_raw_parts(s.bits, n) }.to_vec()))
    }

    fn present(&self, alpha: f32) {
        let Some(s) = &self.surf else { return };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (alpha.clamp(0.0, 1.0) * 255.0) as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            let _ = UpdateLayeredWindow(
                self.hwnd,
                None,
                None,
                Some(&SIZE { cx: s.w, cy: s.h }),
                Some(s.dc),
                Some(&POINT { x: 0, y: 0 }),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.surf = None;
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// What is sung, for one image.
#[derive(PartialEq)]
struct Sung {
    title: String,
    artist: String,
    cover: Option<String>,
    lines: Vec<String>,
    /// The line sung (None: before the first).
    at: Option<usize>,
    /// How far into the line (0..1), for the karaoke.
    progress: f32,
    /// The karaoke's word being sung in the line and how far into it (the lyrics' word times).
    fill: Option<(usize, f32)>,
    /// Something to show (synced lyrics, or the examples while it is placed).
    words: bool,
    /// Why there are no words (the card says it).
    note: String,
}

/// Draws one image.
struct Pen<'a> {
    rt: &'a ID2D1DCRenderTarget,
    brush: &'a ID2D1SolidColorBrush,
    dw: &'a windows::Win32::Graphics::DirectWrite::IDWriteFactory,
}

impl Pen<'_> {
    fn fill(&self, r: D2D_RECT_F, radius: f32, c: Color) {
        unsafe {
            self.brush.SetColor(&col(c));
            self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, self.brush);
        }
    }

    fn stroke(&self, r: D2D_RECT_F, radius: f32, c: Color, width: f32) {
        unsafe {
            self.brush.SetColor(&col(c));
            self.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, self.brush, width, None);
        }
    }

    fn radial(&self, at: Vector2, r: f32, stops: &[(f32, Color)]) -> Option<ID2D1Brush> {
        unsafe {
            let list: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: col(*c) }).collect();
            let coll = self.rt.CreateGradientStopCollection(&list, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: at, gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 }, radiusX: r, radiusY: r };
            let b = self.rt.CreateRadialGradientBrush(&props, None, &coll).ok()?;
            Some(b.into())
        }
    }

    fn gradient(&self, from: Vector2, to: Vector2, stops: &[(f32, Color)]) -> Option<ID2D1Brush> {
        unsafe {
            let list: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: col(*c) }).collect();
            let coll = self.rt.CreateGradientStopCollection(&list, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
            let b = self.rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: from, endPoint: to }, None, &coll).ok()?;
            Some(b.into())
        }
    }

    /// A text laid out in a width: one line (made smaller to fit, then cut) or wrapped.
    fn layout(&self, f: &IDWriteTextFormat, s: &str, w: f32, wrap: bool) -> Option<IDWriteTextLayout> {
        let text = wide(if s.trim().is_empty() { "♪" } else { s });
        unsafe {
            let l = self.dw.CreateTextLayout(&text, f, w.max(1.0), 4000.0).ok()?;
            if wrap {
                let _ = l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            } else {
                let _ = l.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                let sign = self.dw.CreateEllipsisTrimmingSign(f).ok();
                let _ = l.SetTrimming(&trim, sign.as_ref());
            }
            Some(l)
        }
    }

    fn metrics(l: &IDWriteTextLayout) -> DWRITE_TEXT_METRICS {
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = l.GetMetrics(&mut m);
        }
        m
    }

    /// The text over a soft dark halo, readable on any game.
    fn text(&self, l: &IDWriteTextLayout, x: f32, y: f32, c: Color, shadow: f32) {
        unsafe {
            if shadow > 0.0 {
                for (dx, dy, a) in [
                    (0.0, 2.0, 0.42),
                    (2.0, 0.0, 0.18),
                    (-2.0, 0.0, 0.18),
                    (0.0, -1.5, 0.14),
                    (0.0, 4.0, 0.16),
                    (3.0, 3.0, 0.12),
                    (-3.0, 3.0, 0.12),
                    (4.5, 0.0, 0.08),
                    (-4.5, 0.0, 0.08),
                ] {
                    self.brush.SetColor(&col(Color::hex(0).fade(a * shadow * c.a)));
                    self.rt.DrawTextLayout(Vector2 { X: x + dx, Y: y + dy }, l, self.brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
            }
            self.brush.SetColor(&col(c));
            self.rt.DrawTextLayout(Vector2 { X: x, Y: y }, l, self.brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
    }
}

impl App {
    /// The overlay's window, made the first time.
    fn overlay_ready(&mut self) -> bool {
        if self.overlay.is_none() {
            self.overlay = Overlay::new(self.win.sender());
        }
        self.overlay.is_some()
    }

    /// Made at the start, for the shortcut.
    pub fn overlay_init(&mut self) {
        self.overlay_ready();
    }

    /// Every tick: the shortcut another program had is taken as soon as it is free.
    pub(super) fn overlay_keys_tick(&mut self, cx: &mut Cx) {
        if let Some(o) = self.overlay.as_mut().filter(|o| o.keys == Some(false) && o.asked.elapsed() > KEYS_AGAIN) {
            o.asked = Instant::now();
            if take_keys(o.hwnd) == Some(true) {
                o.keys = Some(true);
                cx.repaint();
            }
        }
    }

    fn overlay_theme(&self) -> (&'static str, f32, f32) {
        THEMES.iter().copied().find(|t| t.0 == self.set.overlay_theme).unwrap_or(THEMES[0])
    }

    /// Where a theme goes the first time: low in the middle of the screen of Plume Music, or on the right.
    fn overlay_default_rect(&self, dpi: f32) -> [i32; 4] {
        let (name, w, h) = self.overlay_theme();
        let k = dpi / 96.0;
        let work = work_area(unsafe { MonitorFromWindow(self.win.hwnd, MONITOR_DEFAULTTONEAREST) });
        let work = work.unwrap_or(RECT { left: 0, top: 0, right: 1920, bottom: 1040 });
        let (w, h) = ((w * k) as i32, (h * k) as i32);
        let (sw, sh) = (work.right - work.left, work.bottom - work.top);
        let (x, y) = match name {
            "column" | "card" | "glass" => (work.right - w - (40.0 * k) as i32, work.top + (sh - h) / 2),
            "line" => (work.left + (40.0 * k) as i32, work.bottom - h - (60.0 * k) as i32),
            _ => (work.left + (sw - w) / 2, work.bottom - h - (70.0 * k) as i32),
        };
        [x, y, w.min(sw), h.min(sh)]
    }

    /// Puts the window where this theme was left (its first place when that screen is not there).
    fn overlay_place(&mut self) {
        let Some(o) = &self.overlay else { return };
        let dpi = o.dpi();
        let r = self.set.overlay_rects.get(&self.set.overlay_theme).copied().filter(|r| on_a_screen(*r)).unwrap_or_else(|| self.overlay_default_rect(dpi));
        if let Some(o) = &self.overlay {
            o.place(r);
        }
    }

    /// Ctrl+Shift+L, the menu of the lyrics: shown (Plume Music goes down) or hidden.
    pub fn toggle_overlay(&mut self, cx: &mut Cx) {
        let on = !self.overlay.as_ref().is_some_and(|o| o.on);
        self.set_overlay(on, cx);
    }

    pub fn set_overlay(&mut self, on: bool, cx: &mut Cx) {
        if !self.overlay_ready() {
            return;
        }
        if on {
            self.overlay_place();
        }
        if let Some(o) = &mut self.overlay {
            o.on = on;
            if !on && o.editing {
                o.set_editing(false);
            }
            o.last = Instant::now();
        }
        // the karaoke fills word by word: every image of a 60 Hz screen
        cx.timer(TIMER, Some(if self.set.overlay_theme == "karaoke" { 16 } else { 33 }));
        if on && self.set.overlay_minimize && !self.overlay.as_ref().is_some_and(|o| o.editing) {
            unsafe {
                let _ = ShowWindow(self.win.hwnd, SW_MINIMIZE);
            }
        }
        cx.repaint();
    }

    /// "Move and resize": it catches the mouse until "Done" (or a right click).
    pub fn overlay_edit(&mut self, on: bool, cx: &mut Cx) {
        if !self.overlay_ready() {
            return;
        }
        if on && !self.overlay.as_ref().is_some_and(|o| o.on && on_a_screen(o.rect())) {
            self.overlay_place();
            if let Some(o) = &mut self.overlay {
                o.on = true;
            }
        }
        if let Some(o) = &mut self.overlay {
            o.set_editing(on);
        }
        if !on {
            self.overlay_moved(true);
        }
        // the karaoke fills word by word: every image of a 60 Hz screen
        cx.timer(TIMER, Some(if self.set.overlay_theme == "karaoke" { 16 } else { 33 }));
        cx.repaint();
    }

    /// The window was moved or resized: kept for this theme.
    pub fn overlay_moved(&mut self, save: bool) {
        let Some(o) = &self.overlay else { return };
        if !o.on {
            return;
        }
        let r = o.rect();
        // (not moved by the person but put elsewhere because its screen is away: the place they gave it stays)
        if save || o.editing || !self.set.overlay_rects.contains_key(&self.set.overlay_theme) {
            self.set.overlay_rects.insert(self.set.overlay_theme.clone(), r);
        }
        if save {
            self.set.save();
        }
        self.overlay_paint();
    }

    /// Another theme: in its own place.
    pub fn overlay_theme_changed(&mut self) {
        if self.overlay.as_ref().is_some_and(|o| o.on) {
            self.overlay_place();
            self.overlay_paint();
        }
    }

    /// The window timer: one image (or the timer stops when there is nothing to show).
    pub fn overlay_tick(&mut self, cx: &mut Cx) {
        let Some(o) = &self.overlay else {
            cx.timer(TIMER, None);
            return;
        };
        if !o.on && o.alpha <= 0.0 {
            cx.timer(TIMER, None);
            return;
        }
        self.overlay_paint();
    }

    fn overlay_color(&self) -> Color {
        match self.set.overlay_color.as_str() {
            "white" => Color::hex(0xffffff),
            "cover" => self.cover_colors()[0].mix(Color::hex(0xffffff), 0.15),
            name => super::accent_named(name, true),
        }
    }

    /// What is sung now.
    fn sung(&self, editing: bool) -> Sung {
        // a crossfade: one song at a time over the game, the coming one's once its sound is in front
        let coming =
            self.xf.as_ref().filter(|x| !x.landed && x.kl >= 0.5 && self.lyr_other.lyrics.as_ref().is_some_and(|(k, _)| *k == x.to)).map(|x| x.to.clone());
        let t = match &coming {
            Some(k) => self.lib.tracks.get(k).cloned(),
            None => self.current().cloned(),
        };
        let lyrics = if coming.is_some() { &self.lyr_other.lyrics } else { &self.lyrics };
        let heard = if coming.is_some() { self.cross_to_now() } else { self.heard_at() };
        let mut s = Sung {
            title: t.as_ref().map(|t| t.title.clone()).unwrap_or_default(),
            artist: t.as_ref().map(|t| t.artist.clone()).unwrap_or_default(),
            cover: t.as_ref().and_then(art::source),
            lines: Vec::new(),
            at: None,
            progress: 0.0,
            fill: None,
            words: false,
            note: String::new(),
        };
        let lyr = t.as_ref().and_then(|t| lyrics.as_ref().filter(|(k, _)| *k == t.key)).and_then(|(_, a)| a.lyrics.as_ref());
        match lyr {
            Some(l) if l.synced && !l.lines.is_empty() => {
                let pos = heard + 0.25;
                s.at = l.current(pos);
                if let Some(i) = s.at {
                    let start = l.time_of(i).unwrap_or(0.0);
                    let next = l.time_of(i + 1).unwrap_or(start + 4.0);
                    let chars = l.lines[i].1.chars().count() as f64;
                    let dur = (next - start).min(chars * 0.11 + 0.8).max(0.3);
                    s.progress = ((pos - start) / dur).clamp(0.0, 1.0) as f32;
                    // (none yet while the line is announced, a little before its first word)
                    s.fill = l.word_at(i, heard).or(Some((0, 0.0)));
                }
                s.lines = l.lines.iter().map(|(_, t)| t.clone()).collect();
                s.words = true;
            }
            Some(l) if !l.lines.is_empty() => s.note = tr("These lyrics are not timed.").into(),
            _ => s.note = if t.is_some() { tr("No lyrics for this song.").into() } else { String::new() },
        }
        if editing && !s.words {
            s.lines = [tr("The lyrics will show here"), tr("The line being sung lights up"), tr("Drag it, pull the corner"), tr("Then press Done")]
                .iter()
                .map(|l| l.to_string())
                .collect();
            s.at = Some(1);
            s.progress = 0.55;
            s.words = true;
            if s.title.is_empty() {
                s.title = "Plume Music".into();
            }
        }
        s
    }

    /// For the tests: what the overlay shows (the song, how many lines, the line sung).
    #[cfg(feature = "test-hook")]
    pub fn overlay_sung(&self) -> serde_json::Value {
        let s = self.sung(false);
        serde_json::json!({ "title": s.title, "lines": s.lines.len(), "at": s.at, "note": s.note })
    }

    /// Draws the overlay and gives it to Windows.
    pub fn overlay_paint(&mut self) {
        let Some(mut o) = self.overlay.take() else { return };
        // hidden while "Now playing" is in front (it shows the lyrics already), unless it is being placed
        let in_front = self.now_open && self.win.is_active() && !self.win.is_minimized();
        let want = o.on && (o.editing || !in_front);
        let dt = o.last.elapsed().as_secs_f32().min(0.1);
        o.last = Instant::now();
        let speed = if self.reduced() { 1.0 } else { dt / 0.28 };
        o.alpha = if want { (o.alpha + speed).min(1.0) } else { (o.alpha - speed * 1.4).max(0.0) };
        if o.alpha <= 0.0 {
            o.show(false);
            o.drawn = None;
            self.overlay = Some(o);
            return;
        }
        let mut sung = self.sung(o.editing);
        if sung.at != o.line {
            o.line = sung.at;
            o.line_at = Instant::now();
        }
        let target = sung.at.map_or(-1.0, |i| i as f32);
        if (o.pos - target).abs() > 6.0 || self.reduced() {
            o.pos = target;
        } else {
            o.pos += (target - o.pos) * (1.0 - (-dt / 0.16).exp());
            if (o.pos - target).abs() < 0.004 {
                o.pos = target;
            }
        }
        let color = self.overlay_color();
        let theme = self.overlay_theme().0;
        let (_, dw_, dh_) = self.overlay_theme();
        let size_k = [0.85, 1.0, 1.2][self.set.overlay_size.min(2) as usize];
        let bg = self.set.overlay_bg.clamp(0.0, 1.0);
        let dpi = o.dpi();
        let gfx = self.gfx.clone();
        let wic = self.wic.clone();
        let font = gfx.ui_font;
        if o.surface(&gfx.d2d).is_none() {
            self.overlay = Some(o);
            return;
        }
        // the card's cover, on this surface
        if theme == "card" && o.cover.as_ref().map(|c| &c.0) != sung.cover.as_ref() {
            let had = o.cover.is_some();
            // (not on the disk yet: looked for again at the next image)
            o.cover = sung.cover.as_ref().and_then(|src| {
                let path = art::cached(src)?;
                let s = o.surf.as_ref()?;
                let bmp = art::decode_file(&wic, &path, 96).and_then(|pic| unsafe { s.rt.CreateBitmapFromWicBitmap(&pic, None).ok() });
                Some((src.clone(), bmp))
            });
            if had || o.cover.is_some() {
                o.drawn = None;
            }
        }
        let fresh = ease(o.line_at.elapsed().as_secs_f32() / if self.reduced() { 0.001 } else { 0.3 });
        // the glass: how long the line has been sung, the time that moves its light, and the cover's colors in it
        let still = self.reduced();
        let glass = Glassy {
            line_t: if still { 10.0 } else { o.line_at.elapsed().as_secs_f32() },
            t: if still { 0.0 } else { self.t0.elapsed().as_secs_f32() },
            colors: self.cover_colors(),
        };
        // the same image again: nothing to draw (the karaoke alone shows how far the line is; being placed, always drawn)
        if theme != "karaoke" {
            (sung.progress, sung.fill) = (0.0, None);
        }
        let glass_now = (theme == "glass").then(|| glass.clone());
        // (one or two lines do not move between theirs)
        let pos = if matches!(theme, "column" | "card" | "glass") { o.pos } else { 0.0 };
        let image = Image { theme, alpha: o.alpha, sung, pos, color, bg, size_k, fresh, glass: glass_now, dpi };
        if !o.editing && o.drawn.as_ref() == Some(&image) {
            self.overlay = Some(o);
            return;
        }
        let sung = &image.sung;
        // the text formats this image needs, made first (they are kept)
        let mut fmts: HashMap<&'static str, IDWriteTextFormat> = HashMap::new();
        let base = |n: f32| n * size_k;
        let wanted: &[(&'static str, f32, u32, u8)] = match theme {
            "karaoke" => &[("big", base(36.0), 800, 1), ("small", base(22.0), 600, 1)],
            "line" => &[("big", base(19.0), 700, 0), ("small", base(12.0), 500, 0)],
            "veil" => &[("big", base(30.0), 700, 1), ("small", base(18.0), 500, 1)],
            "column" => &[("big", base(26.0), 800, 2), ("small", base(18.0), 600, 2)],
            "card" => &[("big", base(22.0), 800, 0), ("small", base(17.0), 600, 0), ("title", base(16.0), 700, 0), ("artist", base(13.0), 500, 0)],
            "glass" => &[("big", base(24.0), 800, 0), ("small", base(17.0), 600, 0), ("title", base(13.0), 650, 0)],
            _ => &[("big", base(32.0), 800, 1), ("small", base(17.0), 600, 1)],
        };
        for (name, size, weight, align) in wanted {
            if let Some(f) = o.format(&gfx, font, *size, *weight, *align) {
                fmts.insert(name, f);
            }
        }
        let editing = o.editing;
        let cover_bmp = o.cover.as_ref().and_then(|c| c.1.clone());
        let mut done = RECT::default();
        let ended;
        {
            let s = o.surf.as_ref().unwrap();
            let k = dpi / 96.0;
            let (w, h) = (s.w as f32 / k, s.h as f32 / k);
            let pen = Pen { rt: &s.rt, brush: &s.brush, dw: &gfx.dw };
            unsafe {
                s.rt.BeginDraw();
                s.rt.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: 0.0, M32: 0.0 });
                s.rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                s.rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                s.rt.Clear(Some(&col(Color::hex(0).fade(0.0)))); // see-through
                let white = Color::hex(0xffffff);
                let line = |i: isize| -> Option<&str> { if i < 0 { None } else { sung.lines.get(i as usize).map(|s| s.as_str()) } };
                let at = sung.at.map_or(-1, |i| i as isize);
                match theme {
                    "card" => {
                        paint_card(&pen, &fmts, w, h, sung, pos, color, bg, cover_bmp.as_ref(), size_k);
                    }
                    "glass" => paint_glass(&pen, &fmts, w, h, sung, pos, color, bg, &glass, k),
                    "column" => {
                        if bg > 0.0 {
                            pen.fill(rf(0.0, 0.0, w, h), 18.0, Color::hex(0).fade(bg * 0.6));
                        }
                        if sung.words {
                            paint_list(&pen, &fmts, rf(14.0, 10.0, w - 28.0, h - 20.0), sung, pos, color);
                        }
                    }
                    _ if !sung.words => {}
                    _ => {
                        // the themes made of one or two lines, drawn at their own size and fitted to the window
                        let fit = (w / dw_).min(h / dh_).clamp(0.4, 3.0);
                        let (cw, ch) = (dw_ * fit, dh_ * fit);
                        let (ox, oy) = if theme == "line" { (0.0, h - ch) } else { ((w - cw) / 2.0, h - ch) };
                        let m = Matrix3x2 { M11: k * fit, M12: 0.0, M21: 0.0, M22: k * fit, M31: ox * k, M32: oy * k };
                        s.rt.SetTransform(&m);
                        let (dw, dh) = (dw_, dh_);
                        if bg > 0.0 && theme != "veil" {
                            pen.fill(rf(0.0, 0.0, dw, dh), 18.0, Color::hex(0).fade(bg * 0.6));
                        }
                        let cur = line(at);
                        let rise = (1.0 - fresh) * 10.0;
                        match theme {
                            "karaoke" => {
                                if let (Some(c), Some(f)) = (cur, fmts.get("big"))
                                    && let Some(l) = pen.layout(f, c, dw - 40.0, false)
                                {
                                    // the whole line dim, then lit up to where it is sung
                                    let y = dh * 0.12 + rise;
                                    pen.text(&l, 20.0, y, white.fade(0.62 * fresh), 1.0);
                                    let m = Pen::metrics(&l);
                                    let x0 = 20.0 + m.left;
                                    // lit up to where the word being sung is (the line's share of its time while it is placed)
                                    let lit = match sung.fill {
                                        Some((k, frac)) => karaoke_x(&l, c, k, frac).map(|x| 20.0 + x - x0).unwrap_or(0.0),
                                        None => m.width * sung.progress,
                                    };
                                    s.rt.PushAxisAlignedClip(&rf(x0 - 4.0, 0.0, lit + 4.0, dh), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                                    pen.text(&l, 20.0, y, color.fade(fresh), 0.0);
                                    s.rt.PopAxisAlignedClip();
                                }
                                if let (Some(n), Some(f)) = (line(at + 1), fmts.get("small"))
                                    && let Some(l) = pen.layout(f, n, dw - 40.0, false)
                                {
                                    pen.text(&l, 20.0, dh * 0.6, white.fade(0.5), 0.9);
                                }
                            }
                            "line" => {
                                if let (Some(c), Some(f)) = (cur, fmts.get("big"))
                                    && let Some(l) = pen.layout(f, c, dw - 56.0, false)
                                {
                                    pen.text(&l, 40.0, dh * 0.18 + rise, color.fade(fresh), 1.0);
                                }
                                if let Some(f) = fmts.get("small") {
                                    let info = if sung.artist.is_empty() { sung.title.clone() } else { format!("{} · {}", sung.title, sung.artist) };
                                    if let Some(l) = pen.layout(f, &info, dw - 56.0, false) {
                                        pen.text(&l, 40.0, dh * 0.58, white.fade(0.55), 0.8);
                                    }
                                }
                                // a small note before the words
                                note_icon(&pen, 22.0, dh * 0.36, color);
                            }
                            "veil" => {
                                let v = bg.max(0.38);
                                if let Ok(b) = s.rt.CreateGradientStopCollection(
                                    &[
                                        D2D1_GRADIENT_STOP { position: 0.0, color: col(Color::hex(0).fade(v)) },
                                        D2D1_GRADIENT_STOP { position: 0.55, color: col(Color::hex(0).fade(v * 0.55)) },
                                        D2D1_GRADIENT_STOP { position: 1.0, color: col(Color::hex(0).fade(0.0)) },
                                    ],
                                    D2D1_GAMMA_2_2,
                                    D2D1_EXTEND_MODE_CLAMP,
                                ) && let Ok(rb) = s.rt.CreateRadialGradientBrush(
                                    &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                                        center: Vector2 { X: dw / 2.0, Y: dh / 2.0 },
                                        gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
                                        radiusX: dw * 0.5,
                                        radiusY: dh * 0.5,
                                    },
                                    None,
                                    &b,
                                ) {
                                    s.rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: dw / 2.0, Y: dh / 2.0 }, radiusX: dw * 0.5, radiusY: dh * 0.5 }, &rb);
                                }
                                if let (Some(c), Some(f)) = (cur, fmts.get("big"))
                                    && let Some(l) = pen.layout(f, c, dw - 60.0, false)
                                {
                                    pen.text(&l, 30.0, dh * 0.18 + rise, color.fade(fresh), 0.35);
                                }
                                if let (Some(n), Some(f)) = (line(at + 1), fmts.get("small"))
                                    && let Some(l) = pen.layout(f, n, dw - 60.0, false)
                                {
                                    pen.text(&l, 30.0, dh * 0.58, white.fade(0.6), 0.3);
                                }
                            }
                            _ => {
                                // soft shadow: the line before, the line sung, the next one
                                if let Some(f) = fmts.get("small") {
                                    if let Some(p) = line(at - 1)
                                        && let Some(l) = pen.layout(f, p, dw - 40.0, false)
                                    {
                                        pen.text(&l, 20.0, dh * 0.04, white.fade(0.55), 1.0);
                                    }
                                    if let Some(n) = line(at + 1)
                                        && let Some(l) = pen.layout(f, n, dw - 40.0, false)
                                    {
                                        pen.text(&l, 20.0, dh * 0.7, white.fade(0.55), 1.0);
                                    }
                                }
                                if let (Some(c), Some(f)) = (cur, fmts.get("big"))
                                    && let Some(l) = pen.layout(f, c, dw - 40.0, false)
                                {
                                    pen.text(&l, 20.0, dh * 0.28 + rise, color.fade(fresh), 1.0);
                                }
                            }
                        }
                        s.rt.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: 0.0, M32: 0.0 });
                    }
                }
                if editing {
                    done = paint_edit(&pen, &fmts, w, h, font, &gfx, k);
                }
                ended = s.rt.EndDraw(None, None);
            }
        }
        #[cfg(feature = "test-hook")]
        let ended = if o.fail.1 > 0 {
            o.fail.1 -= 1;
            Err(windows::core::Error::from(windows::Win32::Foundation::D2DERR_RECREATE_TARGET))
        } else {
            ended
        };
        // the graphics driver started again: the surface and its cover are made anew at the next image
        if ended.is_err() {
            (o.surf, o.cover, o.drawn) = (None, None, None);
            self.overlay = Some(o);
            return;
        }
        #[cfg(feature = "test-hook")]
        {
            o.images += 1;
        }
        o.drawn = Some(image);
        o.data().done.set(done);
        o.show(true);
        o.present(o.alpha);
        self.overlay = Some(o);
    }
}

/// Where the karaoke's light stops in the one-line layout of `text` (from the layout's left): word `k`, `frac` of it.
fn karaoke_x(l: &IDWriteTextLayout, text: &str, k: usize, frac: f32) -> Option<f32> {
    let ranges = super::lyrics::word_ranges(text);
    let ((start, len), frac) = match ranges.get(k) {
        Some(r) => (*r, frac),
        None => (*ranges.last()?, 1.0),
    };
    let mut m = windows::Win32::Graphics::DirectWrite::DWRITE_HIT_TEST_METRICS::default();
    let (mut a, mut b, mut y) = (0f32, 0f32, 0f32);
    unsafe {
        l.HitTestTextPosition(start, false, &mut a, &mut y, &mut m).ok()?;
        l.HitTestTextPosition(start + len - 1, true, &mut b, &mut y, &mut m).ok()?;
    }
    Some(a + (b - a).max(0.0) * frac)
}

/// A small note (♪), drawn.
fn note_icon(pen: &Pen, x: f32, y: f32, c: Color) {
    unsafe {
        pen.brush.SetColor(&col(Color::hex(0).fade(0.35)));
        pen.rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x + 1.0, Y: y + 11.0 }, radiusX: 4.6, radiusY: 4.0 }, pen.brush);
        pen.brush.SetColor(&col(c));
        pen.rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y + 10.0 }, radiusX: 4.0, radiusY: 3.4 }, pen.brush);
        pen.rt.FillRectangle(&rf(x + 2.6, y - 3.0, 1.8, 13.0), pen.brush);
        pen.rt.FillRectangle(&rf(x + 2.6, y - 3.0, 6.5, 2.2), pen.brush);
    }
}

/// Lines around the one sung, it bigger and in color, the others fading toward the edges (aligned as their format says).
fn paint_list(pen: &Pen, fmts: &HashMap<&str, IDWriteTextFormat>, area: D2D_RECT_F, sung: &Sung, pos: f32, color: Color) {
    let (Some(big), Some(small)) = (fmts.get("big"), fmts.get("small")) else { return };
    let w = area.right - area.left;
    let h = area.bottom - area.top;
    let gap = 10.0;
    // the lines from a few before to a few after, with their heights
    let first = (pos.floor() as isize - 6).max(0);
    let last = (pos.ceil() as isize + 8).min(sung.lines.len() as isize - 1);
    if last < first {
        return;
    }
    let mut items = Vec::new();
    for i in first..=last {
        let near = (1.0 - (i as f32 - pos).abs()).clamp(0.0, 1.0);
        let f = if near > 0.5 { big } else { small };
        let Some(l) = pen.layout(f, &sung.lines[i as usize], w, true) else { continue };
        let m = Pen::metrics(&l);
        items.push((i, l, m.height, near));
    }
    // the line sung sits a third of the way down; the others around it
    let mut y_of = HashMap::new();
    let mut y = 0.0;
    for (i, _, hh, _) in &items {
        y_of.insert(*i, y);
        y += hh + gap;
    }
    let fl = pos.floor() as isize;
    let frac = pos - fl as f32;
    let y0 = y_of.get(&fl).copied().unwrap_or(0.0);
    let y1 = y_of.get(&(fl + 1)).copied().unwrap_or(y0);
    let anchor = y0 + (y1 - y0) * frac;
    let top = area.top + h * 0.34 - anchor;
    for (i, l, hh, near) in &items {
        let ly = top + y_of[i];
        if ly + hh < area.top || ly > area.bottom {
            continue;
        }
        // softly gone at the top and the bottom
        let edge = ((ly - area.top) / 40.0).min((area.bottom - (ly + hh)) / 40.0).clamp(0.0, 1.0);
        let dist = (*i as f32 - pos).abs();
        let base = if dist < 1.5 { 0.55 } else { 0.32 };
        let c = Color::hex(0xffffff).fade(base).mix(color, *near);
        let c = Color { a: (base + (1.0 - base) * near) * edge, ..c };
        pen.text(l, area.left, ly, c, 0.9);
    }
}

/// The glass card: the song at the top, a line, the words under it.
#[allow(clippy::too_many_arguments)]
fn paint_card(
    pen: &Pen,
    fmts: &HashMap<&str, IDWriteTextFormat>,
    w: f32,
    h: f32,
    sung: &Sung,
    pos: f32,
    color: Color,
    bg: f32,
    cover: Option<&ID2D1Bitmap>,
    k: f32,
) {
    let card = rf(1.0, 1.0, w - 2.0, h - 2.0);
    // dark enough to read on a bright game, with the light of glass over it
    pen.fill(card, 22.0, Color::hex(0x0c0c12).fade(0.34 + bg * 0.5));
    if let Some(g) = pen.gradient(
        Vector2 { X: 0.0, Y: 0.0 },
        Vector2 { X: w * 0.35, Y: h },
        &[(0.0, Color::hex(0xffffff).fade(0.20)), (0.38, Color::hex(0xffffff).fade(0.07)), (1.0, Color::hex(0xffffff).fade(0.04))],
    ) {
        unsafe { pen.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: card, radiusX: 22.0, radiusY: 22.0 }, &g) };
    }
    pen.stroke(rf(1.5, 1.5, w - 3.0, h - 3.0), 21.5, Color::hex(0xffffff).fade(0.20), 1.0);
    if let Some(g) = pen.gradient(
        Vector2 { X: 20.0, Y: 0.0 },
        Vector2 { X: w - 20.0, Y: 0.0 },
        &[(0.0, Color::hex(0xffffff).fade(0.0)), (0.5, Color::hex(0xffffff).fade(0.55)), (1.0, Color::hex(0xffffff).fade(0.0))],
    ) {
        unsafe { pen.rt.FillRectangle(&rf(20.0, 1.5, w - 40.0, 1.0), &g) };
    }
    // the song
    let cs = 40.0 * k;
    let cr = rf(18.0, 16.0, cs, cs);
    match cover {
        Some(b) => unsafe {
            pen.fill(rf(18.0, 18.0, cs, cs), 10.0, Color::hex(0).fade(0.3));
            pen.rt.DrawBitmap(b, Some(&cr), 1.0, windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        },
        None => pen.fill(cr, 10.0, color.fade(0.8)),
    }
    let tx = 18.0 + cs + 12.0;
    if let Some(f) = fmts.get("title")
        && let Some(l) = pen.layout(f, &sung.title, w - tx - 18.0, false)
    {
        pen.text(&l, tx, 16.0 + cs * 0.5 - 20.0 * k, Color::hex(0xffffff), 0.5);
    }
    if let Some(f) = fmts.get("artist")
        && let Some(l) = pen.layout(f, &sung.artist, w - tx - 18.0, false)
    {
        pen.text(&l, tx, 16.0 + cs * 0.5 + 1.0, Color::hex(0xffffff).fade(0.7), 0.4);
    }
    let sep = 16.0 + cs + 14.0;
    if let Some(g) = pen.gradient(
        Vector2 { X: 18.0, Y: 0.0 },
        Vector2 { X: w - 18.0, Y: 0.0 },
        &[(0.0, Color::hex(0xffffff).fade(0.0)), (0.5, Color::hex(0xffffff).fade(0.45)), (1.0, Color::hex(0xffffff).fade(0.0))],
    ) {
        unsafe { pen.rt.FillRectangle(&rf(18.0, sep, w - 36.0, 1.0), &g) };
    }
    let area = rf(20.0, sep + 12.0, w - 40.0, h - sep - 24.0);
    if sung.words {
        unsafe { pen.rt.PushAxisAlignedClip(&area, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
        paint_list(pen, fmts, area, sung, pos, color);
        unsafe { pen.rt.PopAxisAlignedClip() };
    } else if !sung.note.is_empty()
        && let Some(f) = fmts.get("artist")
        && let Some(l) = pen.layout(f, &sung.note, w - 40.0, true)
    {
        pen.text(&l, 20.0, sep + 16.0, Color::hex(0xffffff).fade(0.6), 0.3);
    }
}

/// What moves in the glass card.
#[derive(Clone, PartialEq)]
struct Glassy {
    /// Seconds since the line sung changed.
    line_t: f32,
    /// Seconds, for the light that travels over it (0: still).
    t: f32,
    /// The cover's colors, flowing softly inside the glass.
    colors: [Color; 5],
}

/// The glass card: a pane with a rounded bevel, a bright rim and a light that travels over it, the cover's colors
/// flowing inside it, and the lyrics, bent and split at its top and bottom edges like through the rim of a lens. Nothing
/// of the screen behind is read (no capture: the game stays its own); the glass is made of its own light.
#[allow(clippy::too_many_arguments)]
fn paint_glass(pen: &Pen, fmts: &HashMap<&str, IDWriteTextFormat>, w: f32, h: f32, sung: &Sung, pos: f32, color: Color, bg: f32, g: &Glassy, k: f32) {
    let white = Color::hex(0xffffff);
    let radius = 26.0f32.min(h / 2.0);
    let card = rf(1.0, 1.0, w - 2.0, h - 2.0);
    let round = |r: D2D_RECT_F, rad: f32| D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad };
    unsafe {
        // the body: a deep frosted tint, darker as asked
        pen.fill(card, radius, Color::hex(0x0b0d16).fade(0.36 + bg * 0.5));
        // the cover's colors flowing inside, clipped to the card
        let geo = pen.rt.GetFactory().and_then(|f| f.CreateRoundedRectangleGeometry(&round(card, radius)));
        if let Ok(geo) = &geo {
            for (i, c) in g.colors.iter().take(3).enumerate() {
                let f = i as f32;
                let cx = w * (0.5 + 0.38 * (g.t * (0.21 + f * 0.07) + f * 2.1).sin());
                let cy = h * (0.5 + 0.34 * (g.t * (0.17 + f * 0.05) + f * 1.3).cos());
                let r = w.max(h) * (0.42 + 0.06 * (g.t * 0.3 + f).sin());
                if let Some(b) = pen.radial(Vector2 { X: cx, Y: cy }, r, &[(0.0, c.fade(0.3)), (0.6, c.fade(0.1)), (1.0, c.fade(0.0))]) {
                    pen.rt.FillGeometry(geo, &b, None);
                }
            }
        }
        // light from above, fading by the middle; light gathered at the bottom
        if let Some(b) = pen.gradient(Vector2 { X: 0.0, Y: 0.0 }, Vector2 { X: 0.0, Y: h * 0.55 }, &[(0.0, white.fade(0.18)), (1.0, white.fade(0.0))]) {
            pen.rt.FillRoundedRectangle(&round(card, radius), &b);
        }
        if let Some(b) = pen.gradient(Vector2 { X: 0.0, Y: h * 0.72 }, Vector2 { X: 0.0, Y: h }, &[(0.0, white.fade(0.0)), (1.0, white.fade(0.07))]) {
            pen.rt.FillRoundedRectangle(&round(card, radius), &b);
        }
        // a light that travels slowly across, corner to corner
        if g.t > 0.0
            && let Ok(geo) = &geo
        {
            let s = (g.t / 7.0).fract();
            let (lx, ly) = (-w * 0.3 + s * w * 1.6, -h * 0.2 + s * h * 1.4);
            if let Some(b) = pen.radial(Vector2 { X: lx, Y: ly }, w.max(h) * 0.35, &[(0.0, white.fade(0.12)), (1.0, white.fade(0.0))]) {
                pen.rt.FillGeometry(geo, &b, None);
            }
        }
        // the bevel: rings inside the edge, lit at the top left, in shade at the bottom right
        for i in 0..6 {
            let d = 2.0 + i as f32 * 2.2;
            let a = (1.0 - i as f32 / 6.0).powi(2);
            let r = rf(1.0 + d, 1.0 + d, w - 2.0 - 2.0 * d, h - 2.0 - 2.0 * d);
            if let Some(b) = pen.gradient(
                Vector2 { X: 0.0, Y: 0.0 },
                Vector2 { X: w, Y: h },
                &[(0.0, white.fade(0.22 * a)), (0.45, white.fade(0.03 * a)), (1.0, Color::hex(0).fade(0.22 * a))],
            ) {
                pen.rt.DrawRoundedRectangle(&round(r, (radius - d).max(2.0)), &b, 2.2, None);
            }
        }
        // the rim: bright where the light comes from, its reflection at the bottom right
        if let Some(b) = pen.gradient(
            Vector2 { X: 0.0, Y: 0.0 },
            Vector2 { X: w.min(h * 2.0), Y: h },
            &[(0.0, white.fade(0.9)), (0.25, white.fade(0.25)), (0.55, white.fade(0.08)), (0.8, white.fade(0.2)), (1.0, white.fade(0.6))],
        ) {
            pen.rt.DrawRoundedRectangle(&round(rf(1.5, 1.5, w - 3.0, h - 3.0), radius - 0.5), &b, 1.3, None);
        }
    }
    // the song, small, at the top
    let head = 14.0 + 22.0 * k.min(1.4);
    if let Some(f) = fmts.get("title") {
        let info = if sung.artist.is_empty() { sung.title.clone() } else { format!("{} · {}", sung.title, sung.artist) };
        if let Some(l) = pen.layout(f, &info, w - 64.0, false) {
            note_icon(pen, 22.0, 12.0, color);
            pen.text(&l, 38.0, 14.0, white.fade(0.72), 0.3);
        }
    }
    if let Some(b) =
        pen.gradient(Vector2 { X: 22.0, Y: 0.0 }, Vector2 { X: w - 22.0, Y: 0.0 }, &[(0.0, white.fade(0.0)), (0.5, white.fade(0.35)), (1.0, white.fade(0.0))])
    {
        unsafe { pen.rt.FillRectangle(&rf(22.0, head + 6.0, w - 44.0, 1.0), &b) };
    }
    let area = rf(22.0, head + 12.0, w - 44.0, h - head - 22.0);
    if sung.words {
        unsafe { pen.rt.PushAxisAlignedClip(&area, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
        glass_lines(pen, fmts, area, sung, pos, color, g, k);
        unsafe { pen.rt.PopAxisAlignedClip() };
    } else if !sung.note.is_empty()
        && let Some(f) = fmts.get("small")
        && let Some(l) = pen.layout(f, &sung.note, w - 44.0, true)
    {
        pen.text(&l, 22.0, head + 18.0, white.fade(0.6), 0.3);
    }
}

/// The lines in the glass: the one sung big, in color, glowing, arriving with a little bounce; those near the top
/// and bottom edges squeezed toward the rim and split in color, as through the curved edge of the glass.
#[allow(clippy::too_many_arguments)]
fn glass_lines(pen: &Pen, fmts: &HashMap<&str, IDWriteTextFormat>, area: D2D_RECT_F, sung: &Sung, pos: f32, color: Color, g: &Glassy, k: f32) {
    let (Some(big), Some(small)) = (fmts.get("big"), fmts.get("small")) else { return };
    let w = area.right - area.left;
    let h = area.bottom - area.top;
    let gap = 10.0;
    let first = (pos.floor() as isize - 6).max(0);
    let last = (pos.ceil() as isize + 8).min(sung.lines.len() as isize - 1);
    if last < first {
        return;
    }
    let mut items = Vec::new();
    for i in first..=last {
        let near = (1.0 - (i as f32 - pos).abs()).clamp(0.0, 1.0);
        let f = if near > 0.5 { big } else { small };
        let Some(l) = pen.layout(f, &sung.lines[i as usize], w, true) else { continue };
        let m = Pen::metrics(&l);
        items.push((i, l, m.height, m.width, near));
    }
    let mut y_of = HashMap::new();
    let mut y = 0.0;
    for (i, _, hh, _, _) in &items {
        y_of.insert(*i, y);
        y += hh + gap;
    }
    let fl = pos.floor() as isize;
    let frac = pos - fl as f32;
    let y0 = y_of.get(&fl).copied().unwrap_or(0.0);
    let y1 = y_of.get(&(fl + 1)).copied().unwrap_or(y0);
    let top = area.top + h * 0.36 - (y0 + (y1 - y0) * frac);
    let white = Color::hex(0xffffff);
    let band = 44.0;
    let base = |m: Matrix3x2| unsafe { pen.rt.SetTransform(&m) };
    let plain = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: 0.0, M32: 0.0 };
    // the line sung arrives with a little bounce (and its glow grows)
    let pop = crate::ui::anim::bounce(g.line_t, 2.4, 0.38);
    for (i, l, hh, lw, near) in &items {
        let ly = top + y_of[i];
        if ly + hh < area.top - band || ly > area.bottom + band {
            continue;
        }
        // near the rim: squeezed toward it and split in color
        let (dt, db) = (ly + hh / 2.0 - area.top, area.bottom - (ly + hh / 2.0));
        let e = (1.0 - dt.min(db) / band).clamp(0.0, 1.0);
        let (ay, sy) = if dt < db { (area.top, 1.0 - 0.42 * e) } else { (area.bottom, 1.0 - 0.42 * e) };
        let dist = (*i as f32 - pos).abs();
        let soft = if dist < 1.5 { 0.6 } else { 0.36 };
        let mut c = white.fade(soft).mix(color, *near);
        c.a = soft + (1.0 - soft) * near;
        c.a *= 1.0 - 0.55 * e;
        let current = sung.at == Some(*i as usize);
        // the line sung grows from its left edge
        let s = if current { 0.94 + 0.06 * pop } else { 1.0 };
        let (ax, cy) = (area.left, ly + hh / 2.0);
        let m = Matrix3x2 { M11: s * k, M12: 0.0, M21: 0.0, M22: s * sy * k, M31: (ax - ax * s) * k, M32: (ay - ay * sy + (cy - cy * s) * sy) * k };
        base(m);
        if current && *near > 0.3 {
            // its glow: a soft light behind it in its color
            let glow = (pop.min(1.0) * 0.32 * near).max(0.0);
            if let Some(b) = pen.radial(Vector2 { X: area.left + lw / 2.0, Y: cy }, lw.max(80.0) * 0.62, &[(0.0, color.fade(glow)), (1.0, color.fade(0.0))]) {
                unsafe {
                    pen.rt.FillEllipse(
                        &D2D1_ELLIPSE { point: Vector2 { X: area.left + lw / 2.0, Y: cy }, radiusX: lw.max(80.0) * 0.62, radiusY: hh * 0.5 + 18.0 },
                        &b,
                    )
                };
            }
            for (dx, dy) in [(-1.2, 0.0), (1.2, 0.0), (0.0, -1.2), (0.0, 1.2)] {
                pen.text(l, area.left + dx, ly + dy, color.fade(0.16 * c.a), 0.0);
            }
        }
        if e > 0.02 {
            pen.text(l, area.left - 1.6 * e, ly, Color::hex(0xff5a6e).fade(0.45 * e * c.a), 0.0);
            pen.text(l, area.left + 1.6 * e, ly, Color::hex(0x5ac8ff).fade(0.45 * e * c.a), 0.0);
        }
        pen.text(l, area.left, ly, c, 0.55);
    }
    base(plain);
}

/// While it is placed: a blue outline, the corner to pull, a line of help and "Done". Returns where "Done" is (pixels).
fn paint_edit(pen: &Pen, _fmts: &HashMap<&str, IDWriteTextFormat>, w: f32, h: f32, font: &str, gfx: &plume_ui::Gfx, k: f32) -> RECT {
    let blue = Color::hex(0x0a84ff);
    pen.fill(rf(0.0, 0.0, w, h), 14.0, Color::hex(0x0a84ff).fade(0.08));
    pen.stroke(rf(1.5, 1.5, w - 3.0, h - 3.0), 14.0, blue, 2.0);
    // the corner
    unsafe {
        pen.brush.SetColor(&col(Color::hex(0xffffff)));
        pen.rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: w - 12.0, Y: h - 12.0 }, radiusX: 8.0, radiusY: 8.0 }, pen.brush);
        pen.brush.SetColor(&col(blue));
        pen.rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: w - 12.0, Y: h - 12.0 }, radiusX: 8.0, radiusY: 8.0 }, pen.brush, 3.0, None);
    }
    let make = |size: f32, weight: u32| unsafe {
        let name = wide(&format!("{font}\0"));
        gfx.dw
            .CreateTextFormat(
                PCWSTR(name.as_ptr()),
                gfx.fonts_for(font),
                DWRITE_FONT_WEIGHT(weight as i32),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!(""),
            )
            .ok()
    };
    let (Some(fb), Some(fh)) = (make(13.0, 600), make(12.0, 500)) else { return RECT::default() };
    let label = tr("Done");
    let Some(lb) = pen.layout(&fb, label, 200.0, false) else { return RECT::default() };
    let bw = Pen::metrics(&lb).width + 28.0;
    let b = rf(w - bw - 8.0, 8.0, bw, 30.0);
    pen.fill(b, 15.0, blue);
    pen.text(&lb, b.left + 14.0, b.top + 6.5, Color::hex(0xffffff), 0.0);
    if w > bw + 200.0 {
        let help = tr("Drag to move, pull the corner to resize");
        if let Some(l) = pen.layout(&fh, help, w - bw - 40.0, false) {
            let m = Pen::metrics(&l);
            let p = rf(8.0, 8.0, m.width + 24.0, 30.0);
            pen.fill(p, 15.0, Color::hex(0x1c1c1e).fade(0.88));
            pen.text(&l, p.left + 12.0, p.top + 7.5, Color::hex(0xffffff).fade(0.85), 0.0);
        }
    }
    RECT { left: (b.left * k) as i32, top: (b.top * k) as i32, right: ((b.right) * k) as i32, bottom: (b.bottom * k) as i32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shortcut another program has is said to be so, and is taken once it is free. (Ctrl+Alt+Shift+Win+F24: no keyboard
    /// has it, no program uses it.)
    #[test]
    fn a_shortcut_of_another_program_is_not_ours() {
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        let all = MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_WIN;
        let ask = move || take(None, all, VK_F24.0 as u32);
        assert!(ask());
        assert!(!std::thread::spawn(ask).join().unwrap(), "held by another");
        unsafe { UnregisterHotKey(None, HOTKEY) }.unwrap();
        assert!(std::thread::spawn(ask).join().unwrap(), "free again");
        assert_ne!(keys_line(Some(false)), keys_line(Some(true)));
        assert_eq!(keys_line(None), keys_line(Some(true)));
    }

    /// A place kept is used again only where the window would be seen and caught.
    #[test]
    fn a_place_kept_is_used_only_on_a_screen() {
        let first = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        let left = RECT { left: -2560, top: -200, right: 0, bottom: 1200 };
        let words = [500, 800, 900, 170];
        assert!(in_sight(words, &first) && !in_sight(words, &left));
        // on the second screen, at negative coordinates
        let there = [-2000, -150, 900, 170];
        assert!(in_sight(there, &left) && !in_sight(there, &first));
        // partly off the edge on purpose
        assert!(in_sight([1700, 990, 900, 170], &first));
        // a corner left
        assert!(!in_sight([1900, 800, 900, 170], &first) && !in_sight([500, 1020, 900, 170], &first));
    }
}
