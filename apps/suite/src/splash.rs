//! The feather of the start: when Plume Suite starts, the feather of its logo appears alone in the middle of the
//! screen for about a second, then rises and fades while the hub's window appears.
//!
//! Nothing else is drawn: a layered, click-through, topmost tool window (no taskbar button, not in Alt+Tab) that
//! never takes the focus, drawn with Direct2D on its own thread, so the hub is created and loaded meanwhile. The hub's
//! window is hidden from the screen (DWM cloak) while the feather is there, and shown when the feather leaves; any click
//! or key leaves at once. A hard limit closes it whatever happens; any failure means no feather and a normal start.
//!
//! Switched off in Settings › Appearance (`"splash": false` in Suite/settings.json); never for a second launch, after
//! an update, in front of a full-screen program, with Windows' animation effects off, or in a remote session.

#[path = "splash_blur.rs"]
mod blur;

use serde_json::{Map, Value};
use std::{
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::{
            Direct2D::{
                CLSID_D2D1Shadow,
                Common::{
                    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_COMPOSITE_MODE_SOURCE_OVER,
                    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
                },
                D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_BITMAP_PROPERTIES, D2D1_CAP_STYLE_ROUND, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE,
                D2D1_DASH_STYLE_CUSTOM, D2D1_DASH_STYLE_SOLID, D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
                D2D1_GAMMA_2_2, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_LINE_JOIN_ROUND, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_PROPERTY_TYPE_FLOAT,
                D2D1_PROPERTY_TYPE_VECTOR4, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                D2D1_RENDER_TARGET_USAGE_NONE, D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION, D2D1_SHADOW_PROP_COLOR, D2D1_STROKE_STYLE_PROPERTIES,
                D2D1CreateFactory, ID2D1Bitmap, ID2D1BitmapRenderTarget, ID2D1DCRenderTarget, ID2D1DeviceContext, ID2D1Effect, ID2D1Factory, ID2D1Image,
                ID2D1LinearGradientBrush, ID2D1PathGeometry, ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
            },
            Dwm::{DWMWA_CLOAK, DwmFlush, DwmSetWindowAttribute},
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::{
                AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
                DeleteObject, GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
                MonitorFromPoint, MonitorFromWindow, SelectObject,
            },
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            Threading::{GetStartupInfoW, STARTUPINFOW},
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI, SetThreadDpiAwarenessContext},
            Input::KeyboardAndMouse::{GetAsyncKeyState, GetLastInputInfo, LASTINPUTINFO, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetSystemMetrics, HTTRANSPARENT, HWND_TOPMOST, MA_NOACTIVATE,
                MSG, PM_REMOVE, PeekMessageW, RegisterClassExW, SM_REMOTESESSION, SPI_GETCLIENTAREAANIMATION, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
                SWP_SHOWWINDOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetWindowPos, ShowWindowAsync, SystemParametersInfoW, TranslateMessage, ULW_ALPHA,
                UpdateLayeredWindow, WM_MOUSEACTIVATE, WM_NCHITTEST, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
                WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
    core::{BOOL, Interface, w},
};

// ───────────────────────── whether it shows ─────────────────────────

/// The key of the switch in Suite/settings.json (absent: on).
pub const KEY: &str = "splash";

/// How this program was started (a second launch, that only brings the open window forward, and `--register` /
/// `--unregister` end before: main.rs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Launch {
    /// The person opens Plume Suite.
    Open,
    /// Windows signs in and starts it (`--startup`).
    Startup,
    /// `--updated` / `--update-now`: right after an update, or to update now.
    AfterUpdate,
}

/// What decides whether the feather shows.
#[derive(Clone, Copy, Debug)]
pub struct Facts {
    pub launch: Launch,
    /// The switch of Settings › Appearance.
    pub switched_on: bool,
    /// A full-screen program, a presentation or a game is in front (`startup::busy`).
    pub busy: bool,
    /// Windows' "Animation effects".
    pub animations: bool,
    /// A remote desktop session, where it would stutter.
    pub remote: bool,
    /// An automatic test that did not ask for the feather (PLUME_SUITE_TEST_PORT without PLUME_SUITE_SPLASH_TEST).
    pub test_quiet: bool,
}

/// Shows or not. With the animation effects off there is nothing at all (not even a fade): the person asked Windows
/// for a still screen.
pub fn shows(f: Facts) -> bool {
    matches!(f.launch, Launch::Open | Launch::Startup) && f.switched_on && !f.busy && f.animations && !f.remote && !f.test_quiet
}

/// The switch as the settings file says it.
pub fn switched_on(all: &Map<String, Value>) -> bool {
    all.get(KEY).and_then(Value::as_bool).unwrap_or(true)
}

/// What goes into the settings file (on is the absence of the key, as before this choice existed).
pub fn written(on: bool) -> Value {
    if on { Value::Null } else { Value::Bool(false) }
}

/// A test setting (`test-hook` build only).
fn test_env(name: &str) -> Option<String> {
    if cfg!(feature = "test-hook") { std::env::var(name).ok() } else { None }
}

fn facts(launch: Launch) -> Facts {
    let animations = test_env("PLUME_SUITE_FAKE_NOANIM").is_none() && {
        let mut on = BOOL(1);
        unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut BOOL as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }
            .map_or(true, |_| on.as_bool())
    };
    Facts {
        launch,
        switched_on: switched_on(&crate::pages::settings()),
        busy: crate::startup::busy(),
        animations,
        remote: unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0,
        test_quiet: std::env::var_os("PLUME_SUITE_TEST_PORT").is_some() && std::env::var_os("PLUME_SUITE_SPLASH_TEST").is_none(),
    }
}

// ───────────────────────── the timeline ─────────────────────────

/// Seconds. It arrives and settles, the light passes, then it rises and fades.
pub const SETTLED: f32 = 0.72;
/// When the hub's window is shown, if it is ready (the feather leaves 0.1 s later, over it).
pub const REVEAL: f32 = 0.62;
pub const LEAVE: f32 = 0.28;
/// A hub that is not ready yet keeps the feather settled until then, at most.
pub const HOLD_MAX: f32 = 1.05;
/// A click or a key: it leaves this quickly.
pub const SKIP: f32 = 0.14;
/// Clicks and keys before this are the ones that opened Plume Suite.
const IGNORE_INPUT: f32 = 0.25;
/// Whatever happens, the window is gone this long after its first frame.
pub const HARD_LIMIT: f32 = 1.4;
/// Getting ready (Direct2D, the window) may take this long at most; slower, there is no feather.
pub const SETUP_MAX: f32 = 0.5;

/// The feather at one moment. Distances in DIP, the angle in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub alpha: f32,
    pub dx: f32,
    pub dy: f32,
    pub angle: f32,
    pub scale: f32,
    /// How much of the stem and of the white quill line is drawn (0 to 1).
    pub stem: f32,
    pub quill: f32,
    /// Where the band of light is along the feather (None: not there).
    pub sheen: Option<f32>,
    /// The luminous halo behind it (0 to 1).
    pub glow: f32,
}

fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - clamp01(x)).powi(3)
}

fn ease_in_out(x: f32) -> f32 {
    let x = clamp01(x);
    if x < 0.5 { 4.0 * x * x * x } else { 1.0 - (-2.0 * x + 2.0).powi(3) / 2.0 }
}

/// The pose at `t` seconds; the feather leaves from `leave` (its start and its length), if it does.
pub fn pose(t: f32, leave: Option<(f32, f32)>) -> Pose {
    let t = t.max(0.0);
    // arrival: it fades in while drifting down the last pixels, swaying like a real feather that settles
    let alpha = 1.0 - (1.0 - clamp01(t / 0.30)).powi(2);
    let fall = 1.0 - ease_out(t / 0.55);
    let sway = (-5.5 * t).exp();
    let phase = std::f32::consts::TAU * 1.45 * t;
    let mut p = Pose {
        alpha,
        dx: 7.0 * sway * phase.sin(),
        dy: -18.0 * fall,
        angle: -11.0 * sway * phase.cos(),
        scale: 0.94 + 0.06 * ease_out(t / 0.45),
        stem: ease_in_out((t - 0.08) / 0.22),
        quill: ease_in_out((t - 0.22) / 0.30),
        sheen: (0.38..0.70).contains(&t).then(|| ease_in_out((t - 0.38) / 0.32)),
        // the halo comes up with the feather, is strongest as it settles, and leaves with it
        glow: 0.86 * ease_out(t / 0.5) + 0.14 * (std::f32::consts::PI * clamp01((t - 0.40) / 0.45)).sin().powi(2),
    };
    if let Some((at, len)) = leave {
        // it lifts off, faster and faster, while it fades
        let x = clamp01((t - at) / len.max(0.01));
        let fade = (1.0 - (std::f32::consts::PI * x).cos()) / 2.0;
        p.alpha *= 1.0 - fade;
        p.glow *= 1.0 - fade;
        p.dy -= 30.0 * x * x;
        p.scale *= 1.0 + 0.05 * x;
    }
    p
}

/// When the feather starts to leave, decided at `t`: a click or key at `skip` leaves at once and quickly; otherwise
/// once settled and the hub ready (or not awaited), and at the latest at HOLD_MAX.
pub fn leaving(t: f32, hub_ready: bool, skip: Option<f32>) -> Option<(f32, f32)> {
    if let Some(s) = skip.filter(|s| *s <= t) {
        return Some((s, SKIP));
    }
    (t >= SETTLED && (hub_ready || t >= HOLD_MAX)).then_some((t.max(SETTLED), LEAVE))
}

/// Time to show the hub's window: just before the feather leaves, or at once after a click or key.
pub fn reveals(t: f32, hub_ready: bool, skip: bool) -> bool {
    skip || (hub_ready && t >= REVEAL) || t >= HOLD_MAX
}

// ───────────────────────── between the threads ─────────────────────────

#[derive(Default)]
struct Shared {
    /// A feather is playing (or about to).
    active: bool,
    /// The hub's window, cloaked while the feather is there.
    hub: Option<isize>,
    hub_ready: bool,
    revealed: bool,
    started: Option<Instant>,
    /// The hub's monitor, when it is not the one the feather chose.
    monitor: Option<isize>,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

fn shared() -> MutexGuard<'static, Option<Shared>> {
    SHARED.lock().unwrap_or_else(|e| e.into_inner())
}

fn cloak(hwnd: isize, on: bool) {
    let v = BOOL::from(on);
    unsafe {
        let _ = DwmSetWindowAttribute(HWND(hwnd as _), DWMWA_CLOAK, &v as *const BOOL as _, size_of::<BOOL>() as u32);
    }
}

/// The hub's window shows (once; also when the feather fails or ends early).
fn reveal() {
    let hub = {
        let mut g = shared();
        let Some(s) = g.as_mut() else { return };
        if s.revealed {
            return;
        }
        s.revealed = true;
        s.hub
    };
    if let Some(h) = hub {
        cloak(h, false);
    }
}

/// The feather is over: the hub shows, and nothing waits for it any more.
fn finished() {
    reveal();
    if let Some(s) = shared().as_mut() {
        s.active = false;
    }
}

/// The monitor where the hub's window will open: the one Windows passes to a program started from the taskbar or
/// the Start menu of another screen, else the primary one (where a window without a position opens).
fn launch_monitor() -> HMONITOR {
    unsafe {
        let mut si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
        GetStartupInfoW(&mut si);
        // STARTF_USEMONITOR: hStdOutput is the monitor
        if si.dwFlags.0 & 0x400 != 0 {
            let m = HMONITOR(si.hStdOutput.0);
            let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(m, &mut mi).as_bool() {
                return m;
            }
        }
        MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY)
    }
}

/// At the start of the program: the feather, if it shows for this launch. Returns at once.
pub fn open(launch: Launch) {
    if !shows(facts(launch)) {
        return;
    }
    let monitor = if launch == Launch::Startup { unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) } } else { launch_monitor() };
    *shared() = Some(Shared { active: true, started: Some(Instant::now()), ..Shared::default() });
    let hub_awaited = launch == Launch::Open;
    let m = monitor.0 as isize;
    let spawned = std::thread::Builder::new().name("feather".into()).spawn(move || {
        // whatever happens on this thread (even a panic), the hub shows in the end
        struct Done;
        impl Drop for Done {
            fn drop(&mut self) {
                finished();
            }
        }
        let _done = Done;
        play(HMONITOR(m as _), hub_awaited);
    });
    if spawned.is_err() {
        *shared() = None;
    }
}

/// Inside the creation of the hub's window, before it shows: hidden from the screen while the feather is there.
pub fn hold(hwnd: HWND) {
    let started = {
        let mut g = shared();
        let Some(s) = g.as_mut().filter(|s| s.active && !s.revealed) else { return };
        s.hub = Some(hwnd.0 as isize);
        let m = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        s.monitor = Some(m.0 as isize);
        cloak(hwnd.0 as isize, true);
        s.started
    };
    // the watchdog: if the feather's thread is stuck, the hub still shows in time
    let Some(started) = started else { return };
    let _ = std::thread::Builder::new().name("feather watchdog".into()).spawn(move || {
        std::thread::sleep((started + whole_limit() + Duration::from_millis(100)).saturating_duration_since(Instant::now()));
        reveal();
    });
}

/// The hub's window is created, loaded and painted (still hidden if the feather is there).
pub fn ready() {
    if let Some(s) = shared().as_mut() {
        s.hub_ready = true;
    }
}

/// Waits (at most the hard limit) for the feather to end: before a `--startup` that has nothing to show ends.
pub fn wait() {
    let end = Instant::now() + whole_limit() + Duration::from_millis(200);
    while shared().as_ref().is_some_and(|s| s.active) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// Test builds can slow the feather down to film it (PLUME_SUITE_SPLASH_SPEED, 0.05 to 1).
fn speed() -> f32 {
    test_env("PLUME_SUITE_SPLASH_SPEED").and_then(|v| v.parse::<f32>().ok()).map_or(1.0, |s| s.clamp(0.05, 1.0))
}

/// The animation's hard limit.
fn limit() -> Duration {
    Duration::from_secs_f32(HARD_LIMIT / speed())
}

/// Everything, from the start of the program: getting ready, then the animation.
fn whole_limit() -> Duration {
    Duration::from_secs_f32(SETUP_MAX) + limit()
}

// ───────────────────────── the window and its frames ─────────────────────────

/// The feather's height, in DIP, and the size of the transparent window around it (room for its sway, rise, shadow
/// and light).
const FEATHER_H: f32 = 196.0;
const CANVAS: (f32, f32) = (560.0, 600.0);
/// Where the feather's centre rests in the window (the window's centre is the screen's).
const REST: (f32, f32) = (280.0, 318.0);
/// The halo's radius: exactly nothing beyond it, well inside the window (the feather rises 48 DIP at most).
pub const HALO_R: f32 = 232.0;
/// The blur of what is behind: it fades to nothing at this radius. Its window (the places this circle goes through)
/// stays inside the halo, so whatever Windows does in that window stays inside the light (tested).
pub const BLUR_R: f32 = 150.0;

/// The logo's feather (assets/brand/plume-suite.svg, 64×64 units): its middle and its height in units.
const MIDDLE: (f32, f32) = (31.8, 31.5);
const UNITS_H: f32 = 40.0;

unsafe extern "system" fn feather_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// The work area of a monitor (physical pixels) and its scale.
fn place(m: HMONITOR) -> Option<(RECT, f32)> {
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dx, mut dy) = (96u32, 96u32);
    unsafe {
        if !GetMonitorInfoW(m, &mut mi).as_bool() {
            return None;
        }
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    }
    Some((mi.rcWork, dx.max(96) as f32 / 96.0))
}

/// The window's rectangle (physical pixels): centred on the work area.
pub fn centred(work: RECT, scale: f32) -> RECT {
    let (w, h) = ((CANVAS.0 * scale).round() as i32, (CANVAS.1 * scale).round() as i32);
    let x = work.left + (work.right - work.left - w) / 2;
    let y = work.top + (work.bottom - work.top - h) / 2;
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

/// A point of Direct2D (`Vector2`, whose crate this one does not name): two f32 side by side.
fn pt2<T: Copy>(x: f32, y: f32) -> T {
    assert_eq!(size_of::<T>(), 8);
    unsafe { std::mem::transmute_copy(&[x, y]) }
}

macro_rules! v2 {
    ($x:expr, $y:expr) => {
        pt2($x, $y)
    };
}

fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: ((rgb >> 16) & 255) as f32 / 255.0, g: ((rgb >> 8) & 255) as f32 / 255.0, b: (rgb & 255) as f32 / 255.0, a }
}

/// The memory picture the frames are drawn into, given to the window with UpdateLayeredWindow.
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    rect: RECT,
    scale: f32,
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

impl Surface {
    fn new(m: HMONITOR) -> Option<Surface> {
        let (work, scale) = place(m)?;
        let rect = centred(work, scale);
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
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
            let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            let old = SelectObject(dc, bitmap.into());
            Some(Surface { dc, bitmap, old, rect, scale })
        }
    }

    fn size(&self) -> (i32, i32) {
        (self.rect.right - self.rect.left, self.rect.bottom - self.rect.top)
    }
}

/// Direct2D for the feather: its shapes, colours, and the two drawing surfaces (the window's, and the feather alone,
/// from which its shadow is made).
struct Painter {
    factory: ID2D1Factory,
    rt: ID2D1DCRenderTarget,
    art: ID2D1BitmapRenderTarget,
    shadow: Option<(ID2D1DeviceContext, ID2D1Effect)>,
    vane: ID2D1PathGeometry,
    quill: ID2D1PathGeometry,
    stem: ID2D1PathGeometry,
    lengths: (f32, f32),
    plume: ID2D1LinearGradientBrush,
    light: ID2D1LinearGradientBrush,
    /// The halo: computed on the processor each frame (smooth, dithered, exactly zero at its rim), then drawn.
    halo: ID2D1Bitmap,
    halo_px: std::cell::RefCell<Vec<u8>>,
    dither: Vec<f32>,
    size: (u32, u32),
    scale: f32,
    white: ID2D1SolidColorBrush,
    round: ID2D1StrokeStyle,
}

fn geometry(f: &ID2D1Factory, draw: impl FnOnce(&windows::Win32::Graphics::Direct2D::ID2D1GeometrySink)) -> Option<ID2D1PathGeometry> {
    unsafe {
        let g = f.CreatePathGeometry().ok()?;
        let sink = g.Open().ok()?;
        draw(&sink);
        sink.Close().ok()?;
        Some(g)
    }
}

fn bezier(sink: &windows::Win32::Graphics::Direct2D::ID2D1GeometrySink, c1: (f32, f32), c2: (f32, f32), to: (f32, f32)) {
    unsafe { sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v2!(c1.0, c1.1), point2: v2!(c2.0, c2.1), point3: v2!(to.0, to.1) }) };
}

fn stops(rt: &ID2D1RenderTarget, s: &[(f32, u32, f32)]) -> Option<windows::Win32::Graphics::Direct2D::ID2D1GradientStopCollection> {
    let s: Vec<D2D1_GRADIENT_STOP> = s.iter().map(|(p, rgb, a)| D2D1_GRADIENT_STOP { position: *p, color: color(*rgb, *a) }).collect();
    unsafe { rt.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }.ok()
}

impl Painter {
    fn new(surface: &Surface) -> Option<Painter> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dpi = 96.0 * surface.scale;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: if test_env("PLUME_SUITE_SPLASH_SOFTWARE").is_some() { D2D1_RENDER_TARGET_TYPE_SOFTWARE } else { D2D1_RENDER_TARGET_TYPE_DEFAULT },
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: dpi,
                dpiY: dpi,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let rt = factory.CreateDCRenderTarget(&props).ok()?;
            let (w, h) = surface.size();
            rt.BindDC(surface.dc, &RECT { left: 0, top: 0, right: w, bottom: h }).ok()?;
            let base: ID2D1RenderTarget = rt.cast().ok()?;
            let art = base.CreateCompatibleRenderTarget(None, None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok()?;
            // the soft shadow (Windows 8 and later); without it, the feather alone
            let shadow = (|| {
                let dc: ID2D1DeviceContext = rt.cast().ok()?;
                let e = dc.CreateEffect(&CLSID_D2D1Shadow).ok()?;
                let img: ID2D1Image = art.GetBitmap().ok()?.cast().ok()?;
                e.SetInput(0, &img, false);
                let sd = 7.0f32;
                e.SetValue(D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &sd.to_le_bytes()).ok()?;
                Some((dc, e))
            })();
            // the logo's feather, in its own units (assets/brand/plume-suite.svg)
            let vane = geometry(&factory, |s| {
                s.BeginFigure(v2!(48.5, 12.5), D2D1_FIGURE_BEGIN_FILLED);
                bezier(s, (35.9, 13.7), (25.1, 22.1), (21.9, 34.9));
                s.AddLine(v2!(20.5, 41.5));
                s.AddLine(v2!(26.9, 39.9));
                bezier(s, (31.5, 38.7), (35.5, 36.3), (38.5, 32.7));
                s.AddLine(v2!(32.3, 32.1));
                s.AddLine(v2!(41.1, 28.5));
                bezier(s, (44.9, 23.9), (48.1, 18.5), (48.5, 12.5));
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
            })?;
            let quill = geometry(&factory, |s| {
                s.BeginFigure(v2!(25.0, 37.5), D2D1_FIGURE_BEGIN_HOLLOW);
                bezier(s, (30.0, 28.0), (36.0, 21.0), (44.5, 15.5));
                s.EndFigure(D2D1_FIGURE_END_OPEN);
            })?;
            let stem = geometry(&factory, |s| {
                // drawn from the vane outwards
                s.BeginFigure(v2!(33.5, 29.0), D2D1_FIGURE_BEGIN_HOLLOW);
                s.AddLine(v2!(15.0, 50.5));
                s.EndFigure(D2D1_FIGURE_END_OPEN);
            })?;
            let lengths = (quill.ComputeLength(None, 0.05).ok()?, stem.ComputeLength(None, 0.05).ok()?);
            let plume = base
                .CreateLinearGradientBrush(
                    &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v2!(50.0, 12.0), endPoint: v2!(14.0, 52.0) },
                    None,
                    &stops(&base, &[(0.0, 0x7fdcff, 1.0), (0.55, 0x2f95ff, 1.0), (1.0, 0x7d7aff, 1.0)])?,
                )
                .ok()?;
            let light = base
                .CreateLinearGradientBrush(
                    &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v2!(0.0, 0.0), endPoint: v2!(1.0, 1.0) },
                    None,
                    &stops(&base, &[(0.0, 0xffffff, 0.0), (0.5, 0xffffff, 0.62), (1.0, 0xffffff, 0.0)])?,
                )
                .ok()?;
            let size = (w as u32, h as u32);
            let halo = base
                .CreateBitmap(
                    D2D_SIZE_U { width: size.0, height: size.1 },
                    None,
                    0,
                    &D2D1_BITMAP_PROPERTIES {
                        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                        dpiX: dpi,
                        dpiY: dpi,
                    },
                )
                .ok()?;
            let halo_px = std::cell::RefCell::new(vec![0u8; (size.0 * size.1 * 4) as usize]);
            let dither = dither(size);
            let white = base.CreateSolidColorBrush(&color(0xffffff, 0.88), None).ok()?;
            let round = factory.CreateStrokeStyle(&stroke(D2D1_DASH_STYLE_SOLID), None).ok()?;
            Some(Painter {
                factory,
                rt,
                art,
                shadow,
                vane,
                quill,
                stem,
                lengths,
                plume,
                light,
                halo,
                halo_px,
                dither,
                size,
                scale: surface.scale,
                white,
                round,
            })
        }
    }

    /// A stroke drawn up to `p` of its length `len` (stroke width `w`); None: nothing to draw yet.
    fn partial(&self, p: f32, len: f32, w: f32) -> Option<ID2D1StrokeStyle> {
        if p <= 0.002 {
            return None;
        }
        if p >= 0.998 {
            return Some(self.round.clone());
        }
        let dashes = [p * len / w, len / w + 2.0];
        unsafe { self.factory.CreateStrokeStyle(&stroke(D2D1_DASH_STYLE_CUSTOM), Some(&dashes)) }.ok()
    }

    /// Draws the frame of `pose`. False: Direct2D failed (the feather stops).
    fn frame(&self, pose: &Pose) -> bool {
        let k = FEATHER_H / UNITS_H * pose.scale;
        let (c, s) = (pose.angle.to_radians().cos() * k, pose.angle.to_radians().sin() * k);
        let (x0, y0) = (REST.0 + pose.dx, REST.1 + pose.dy);
        // units → DIP: around the feather's middle, scaled, turned, then placed
        let m = [c, s, -s, c, x0 - (MIDDLE.0 * c - MIDDLE.1 * s), y0 - (MIDDLE.0 * s + MIDDLE.1 * c)];
        let ident = [1.0f32, 0.0, 0.0, 1.0, 0.0, 0.0];
        unsafe {
            // the feather alone, opaque
            let a = &self.art;
            a.BeginDraw();
            a.Clear(Some(&color(0, 0.0)));
            a.SetTransform(&m as *const [f32; 6] as *const _);
            a.FillGeometry(&self.vane, &self.plume, None);
            if let Some(p) = pose.sheen {
                // a band of light that crosses the vane, from its tip to its base
                let (cx, cy) = (54.0 - 44.0 * p, 8.0 + 48.0 * p);
                let (ux, uy) = (-0.66 * 9.0, 0.75 * 9.0);
                self.light.SetStartPoint(v2!(cx - ux, cy - uy));
                self.light.SetEndPoint(v2!(cx + ux, cy + uy));
                a.FillGeometry(&self.vane, &self.light, None);
            }
            if let Some(st) = self.partial(pose.stem, self.lengths.1, 3.2) {
                a.DrawGeometry(&self.stem, &self.plume, 3.2, &st);
            }
            if let Some(st) = self.partial(pose.quill, self.lengths.0, 1.5) {
                a.DrawGeometry(&self.quill, &self.white, 1.5, &st);
            }
            if a.EndDraw(None, None).is_err() {
                return false;
            }
            let Ok(bitmap) = a.GetBitmap() else { return false };

            let rt = &self.rt;
            rt.BeginDraw();
            rt.Clear(Some(&color(0, 0.0)));
            rt.SetTransform(&ident as *const [f32; 6] as *const _);
            // the luminous halo behind it
            if pose.glow > 0.003 {
                let mut px = self.halo_px.borrow_mut();
                halo(&mut px, self.size, (x0 * self.scale, y0 * self.scale), HALO_R * self.scale, pose.glow, &self.dither);
                if self.halo.CopyFromMemory(None, px.as_ptr() as _, self.size.0 * 4).is_ok() {
                    let full = D2D_RECT_F { left: 0.0, top: 0.0, right: CANVAS.0, bottom: CANVAS.1 };
                    rt.DrawBitmap(&self.halo, Some(&full), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
                }
            }
            // the shade under it, that keeps it readable on a white desktop
            if let Some((dc, e)) = &self.shadow {
                // a blue shade, not a grey one: on white it reads as the feather's own coloured light
                let col = [0.08f32, 0.22, 0.85, 0.24 * pose.alpha * pose.alpha];
                let bytes: Vec<u8> = col.iter().flat_map(|f| f.to_le_bytes()).collect();
                let _ = e.SetValue(D2D1_SHADOW_PROP_COLOR.0 as u32, D2D1_PROPERTY_TYPE_VECTOR4, &bytes);
                if let Ok(out) = e.GetOutput() {
                    let off = [0.0f32, 6.0];
                    dc.DrawImage(&out, Some(&off as *const [f32; 2] as *const _), None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
                }
            }
            let full = D2D_RECT_F { left: 0.0, top: 0.0, right: CANVAS.0, bottom: CANVAS.1 };
            rt.DrawBitmap(&bitmap, Some(&full), pose.alpha, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
            rt.EndDraw(None, None).is_ok()
        }
    }
}

/// The halo's colour at `u` (0 at its centre, 1 at its rim): cyan, then blue, then a touch of indigo.
fn halo_colour(u: f32) -> (f32, f32, f32) {
    const STOPS: [(f32, u32); 4] = [(0.0, 0x95e4ff), (0.3, 0x4cb8ff), (0.65, 0x2f80ff), (1.0, 0x6a5cff)];
    let rgb = |c: u32| (((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0);
    let i = STOPS.iter().rposition(|(p, _)| *p <= u).unwrap_or(0).min(STOPS.len() - 2);
    let ((p0, c0), (p1, c1)) = (STOPS[i], STOPS[i + 1]);
    let k = clamp01((u - p0) / (p1 - p0));
    let (a, b) = (rgb(c0), rgb(c1));
    (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k)
}

/// The halo's strongest opacity, just behind the feather.
const HALO_PEAK: f32 = 0.72;

/// How the halo falls from its centre (1) to its rim (exactly 0, and flat there: no visible border): a bright core
/// and a wide soft skirt.
fn halo_fall(u: f32) -> f32 {
    let v = (1.0 - u * u).max(0.0);
    0.6 * v.powi(3) + 0.4 * v * v
}

/// One pixel of the halo (premultiplied BGRA) at `u` (distance / radius), with `noise` in -1..1 (dither): smooth,
/// brightest at the centre, exactly zero from the rim on. (The reference for the fast table of [`halo`].)
#[cfg(test)]
fn halo_pixel(u: f32, intensity: f32, noise: f32) -> [u8; 4] {
    if u >= 1.0 || intensity <= 0.0 {
        return [0; 4];
    }
    let a = HALO_PEAK * intensity.min(1.0) * halo_fall(u);
    let q = |v: f32| (v * 255.0 + noise * 0.5 + 0.5).floor().clamp(0.0, 255.0) as u8;
    let alpha = q(a);
    let (r, g, b) = halo_colour(u);
    [q(b * a).min(alpha), q(g * a).min(alpha), q(r * a).min(alpha), alpha]
}

/// Dither noise for a pixel: two hashed uniforms summed (triangular, -1..1), fixed for each place.
fn noise(x: u32, y: u32) -> f32 {
    let hash = |mut h: u32| {
        h ^= h >> 16;
        h = h.wrapping_mul(0x7feb_352d);
        h ^= h >> 15;
        h = h.wrapping_mul(0x846c_a68b);
        h ^= h >> 16;
        h as f32 / u32::MAX as f32
    };
    let k = x.wrapping_mul(0x9E37_79B9) ^ y.wrapping_mul(0x85EB_CA6B);
    hash(k) + hash(k ^ 0x68E3_1DA4) - 1.0
}

/// Steps of the halo's lookup table (on distance², so no square root per pixel).
const HALO_STEPS: usize = 1024;

/// The halo's pixels for this frame (centre and radius in pixels). `dither`: the noise of each pixel (fixed). Same
/// result as [`halo_pixel`] at each pixel's distance (to within the table's step), much faster.
fn halo(px: &mut [u8], size: (u32, u32), centre: (f32, f32), radius: f32, intensity: f32, dither: &[f32]) {
    px.fill(0);
    if intensity <= 0.0 {
        return;
    }
    // colour × opacity, premultiplied, ×255, for each step of distance²
    let table: Vec<[f32; 4]> = (0..HALO_STEPS)
        .map(|i| {
            let u = ((i as f32 + 0.5) / HALO_STEPS as f32).sqrt();
            let a = HALO_PEAK * intensity.min(1.0) * halo_fall(u) * 255.0;
            let (r, g, b) = halo_colour(u);
            [b * a, g * a, r * a, a]
        })
        .collect();
    let (w, h) = (size.0 as usize, size.1 as usize);
    let y0 = (centre.1 - radius).floor().max(0.0) as usize;
    let y1 = ((centre.1 + radius).ceil().max(0.0) as usize).min(h);
    let k = HALO_STEPS as f32 / (radius * radius);
    for y in y0..y1 {
        let dy = y as f32 + 0.5 - centre.1;
        let half = (radius * radius - dy * dy).max(0.0).sqrt();
        let xa = (centre.0 - half).floor().max(0.0) as usize;
        let xb = ((centre.0 + half).ceil().max(0.0) as usize).min(w);
        for x in xa..xb {
            let dx = x as f32 + 0.5 - centre.0;
            let i = ((dx * dx + dy * dy) * k) as usize;
            if i >= HALO_STEPS {
                continue;
            }
            let c = &table[i];
            let n = dither[y * w + x];
            let q = |v: f32| (v + n).clamp(0.0, 255.0) as u8;
            let alpha = q(c[3]);
            let o = (y * w + x) * 4;
            px[o] = q(c[0]).min(alpha);
            px[o + 1] = q(c[1]).min(alpha);
            px[o + 2] = q(c[2]).min(alpha);
            px[o + 3] = alpha;
        }
    }
}

/// The fixed dither of a picture of `size`: per pixel, 0.5 + triangular noise of ±0.5 (added before truncation).
fn dither(size: (u32, u32)) -> Vec<f32> {
    (0..size.1).flat_map(|y| (0..size.0).map(move |x| 0.5 + noise(x, y) * 0.5)).collect()
}

/// The blur's window, in pixels within the feather's: the places its circle goes through (the feather sways 8 DIP
/// and rises 50 at most), with a pixel to spare.
pub fn blur_area(scale: f32) -> RECT {
    let r = BLUR_R + 2.0;
    RECT {
        left: ((REST.0 - 8.0 - r) * scale).floor() as i32,
        top: ((REST.1 - 50.0 - r) * scale).floor() as i32,
        right: ((REST.0 + 8.0 + r) * scale).ceil() as i32,
        bottom: ((REST.1 + 2.0 + r) * scale).ceil() as i32,
    }
}

fn stroke(dash: windows::Win32::Graphics::Direct2D::D2D1_DASH_STYLE) -> D2D1_STROKE_STYLE_PROPERTIES {
    D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_ROUND,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        miterLimit: 10.0,
        dashStyle: dash,
        dashOffset: 0.0,
    }
}

fn new_window(rect: RECT) -> Option<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(feather_proc),
            hInstance: instance.into(),
            lpszClassName: w!("PlumeFeather"),
            ..Default::default()
        };
        RegisterClassExW(&class);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            w!("PlumeFeather"),
            w!("Plume Suite"),
            WS_POPUP,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .ok()
    }
}

fn present(hwnd: HWND, s: &Surface) -> bool {
    let (w, h) = s.size();
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    let at = POINT { x: s.rect.left, y: s.rect.top };
    unsafe {
        UpdateLayeredWindow(hwnd, None, Some(&at), Some(&SIZE { cx: w, cy: h }), Some(s.dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA)
            .is_ok()
    }
}

/// A click or a key since the feather appeared (moving the mouse alone does not count).
struct Input {
    tick: u32,
    cursor: POINT,
}

impl Input {
    fn now() -> Input {
        let mut li = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        let mut cursor = POINT::default();
        unsafe {
            let _ = GetLastInputInfo(&mut li);
            let _ = GetCursorPos(&mut cursor);
        }
        Input { tick: li.dwTime, cursor }
    }

    fn pressed(&mut self) -> bool {
        let now = Input::now();
        let button = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().any(|vk| unsafe { GetAsyncKeyState(vk.0 as i32) } as u16 & 0x8000 != 0);
        let other = now.tick != self.tick && now.cursor.x == self.cursor.x && now.cursor.y == self.cursor.y;
        *self = now;
        button || other
    }
}

/// What a test build notes about the run (PLUME_SUITE_SPLASH_LOG).
#[derive(Default)]
struct Notes {
    frames: u32,
    longest_gap: f32,
    rect: RECT,
    scale: f32,
    skipped: Option<f32>,
    revealed: Option<f32>,
    leave: Option<f32>,
    ended: f32,
    shadow: bool,
    failed: Option<&'static str>,
    /// From the start of the program to the first frame (seconds).
    setup: f32,
    /// The blur of what is behind: "on", or why not.
    blur: &'static str,
    /// Time spent drawing and presenting frames (seconds): total and longest.
    work: f32,
    work_max: f32,
}

fn note(n: &Notes) {
    let Some(path) = test_env("PLUME_SUITE_SPLASH_LOG") else { return };
    let ms = |s: f32| (s * 1000.0).round();
    let text = serde_json::json!({
        "frames": n.frames,
        "longest_gap_ms": ms(n.longest_gap),
        "rect": [n.rect.left, n.rect.top, n.rect.right - n.rect.left, n.rect.bottom - n.rect.top],
        "scale": n.scale,
        "skipped_ms": n.skipped.map(ms),
        "revealed_ms": n.revealed.map(ms),
        "leave_ms": n.leave.map(ms),
        "ended_ms": ms(n.ended),
        "shadow": n.shadow,
        "setup_ms": ms(n.setup),
        "blur": n.blur,
        "failed": n.failed,
        "speed": speed(),
        "rest": [REST.0, REST.1],
        "work_ms_avg": ms(n.work / n.frames.max(1) as f32),
        "work_ms_max": ms(n.work_max),
        "halo_radius": HALO_R,
    });
    let _ = std::fs::write(path, text.to_string());
}

/// The feather's thread: its window, its frames at the screen's pace, then nothing left.
fn play(monitor: HMONITOR, hub_awaited: bool) {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut notes = Notes::default();
    let opened = shared().as_ref().and_then(|s| s.started).unwrap_or_else(Instant::now);
    let speed = speed();
    let Some(mut surface) = Surface::new(monitor) else {
        notes.failed = Some("surface");
        note(&notes);
        return;
    };
    let Some(mut painter) = Painter::new(&surface) else {
        notes.failed = Some("direct2d");
        note(&notes);
        return;
    };
    // the blur of what is behind, under the feather's window (created first, so it is below it)
    // only as big as the places its circle goes through (the feather sways 8 DIP and rises 50 at most)
    let area = {
        let a = blur_area(surface.scale);
        RECT { left: surface.rect.left + a.left, top: surface.rect.top + a.top, right: surface.rect.left + a.right, bottom: surface.rect.top + a.bottom }
    };
    let made = blur::Blur::new(area, BLUR_R * surface.scale);
    notes.blur = made.as_ref().err().copied().unwrap_or("on");
    let mut blur = made.ok();
    let Some(hwnd) = new_window(surface.rect) else {
        notes.failed = Some("window");
        note(&notes);
        return;
    };
    let mut current = monitor.0 as isize;
    notes.shadow = painter.shadow.is_some();
    notes.setup = opened.elapsed().as_secs_f32();
    if opened.elapsed().as_secs_f32() > SETUP_MAX {
        // a slow start: the hub matters more than the feather
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        notes.failed = Some("slow");
        note(&notes);
        return;
    }
    // the animation's clock starts with its first frame (fully transparent), so none of it is lost
    let started = Instant::now();
    let clock = || started.elapsed().as_secs_f32() * speed;
    let mut input = Input::now();
    // films of the test build: the person at the computer does not cut them short
    let no_skip = test_env("PLUME_SUITE_SPLASH_NOSKIP").is_some();
    let (mut leave, mut skip, mut shown, mut last) = (None::<(f32, f32)>, None::<f32>, false, None::<Instant>);
    loop {
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let t = clock();
        if started.elapsed() >= limit() {
            break;
        }
        let (hub_ready, moved_to) = {
            let g = shared();
            let s = g.as_ref();
            (s.is_some_and(|s| s.hub_ready) || !hub_awaited, s.and_then(|s| s.monitor).filter(|m| *m != current))
        };
        // the hub opened on another screen: the feather goes to its middle
        if let Some(m) = moved_to
            && let Some(s) = Surface::new(HMONITOR(m as _))
            && let Some(p) = Painter::new(&s)
        {
            (surface, painter, current) = (s, p, m);
            blur = None;
        }
        // (the first moments do not count: the key or click that opened Plume Suite may only now be let go)
        if t < IGNORE_INPUT {
            input = Input::now();
        } else if skip.is_none() && shown && !no_skip && input.pressed() {
            skip = Some(t);
            notes.skipped = Some(t);
        }
        if leave.is_none() {
            leave = leaving(t, hub_ready, skip);
            notes.leave = leave.map(|l| l.0);
        }
        if notes.revealed.is_none() && reveals(t, hub_ready, skip.is_some()) {
            reveal();
            notes.revealed = Some(t);
        }
        if leave.is_some_and(|(at, len)| t >= at + len) {
            break;
        }
        let busy = Instant::now();
        let p = pose(t, leave);
        if !painter.frame(&p) || !present(hwnd, &surface) {
            notes.failed = Some("frame");
            break;
        }
        if let Some(b) = &blur {
            let k = surface.scale;
            b.set(p.glow, ((REST.0 + p.dx) * k - (area.left - surface.rect.left) as f32, (REST.1 + p.dy) * k - (area.top - surface.rect.top) as f32));
        }
        let spent = busy.elapsed().as_secs_f32();
        notes.work += spent;
        notes.work_max = notes.work_max.max(spent);
        if !shown {
            shown = true;
            if let Some(b) = &blur {
                b.show();
            }
            unsafe {
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        }
        let now = Instant::now();
        if let Some(l) = last {
            notes.longest_gap = notes.longest_gap.max((now - l).as_secs_f32());
        }
        last = Some(now);
        notes.frames += 1;
        // the next frame at the screen's next refresh
        if unsafe { DwmFlush() }.is_err() {
            std::thread::sleep(Duration::from_millis(8));
        }
    }
    unsafe {
        let _ = ShowWindowAsync(hwnd, SW_HIDE);
        let _ = DestroyWindow(hwnd);
    }
    drop(blur);
    notes.rect = surface.rect;
    notes.scale = surface.scale;
    notes.ended = clock();
    note(&notes);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> Facts {
        Facts { launch: Launch::Open, switched_on: true, busy: false, animations: true, remote: false, test_quiet: false }
    }

    #[test]
    fn shows_only_at_a_real_start() {
        assert!(shows(open()));
        assert!(shows(Facts { launch: Launch::Startup, ..open() }));
        assert!(!shows(Facts { launch: Launch::AfterUpdate, ..open() }));
        assert!(!shows(Facts { switched_on: false, ..open() }));
        assert!(!shows(Facts { busy: true, ..open() }));
        assert!(!shows(Facts { animations: false, ..open() }));
        assert!(!shows(Facts { remote: true, ..open() }));
        assert!(!shows(Facts { test_quiet: true, ..open() }));
        assert!(!shows(Facts { launch: Launch::Startup, busy: true, ..open() }));
    }

    #[test]
    fn the_switch_in_the_file() {
        let mut all = Map::new();
        assert!(switched_on(&all)); // on by default
        all.insert(KEY.into(), written(false));
        assert!(!switched_on(&all));
        assert_eq!(written(true), Value::Null); // on again: the key goes
        all.insert(KEY.into(), Value::from("broken"));
        assert!(switched_on(&all));
    }

    #[test]
    fn arrives_settles_and_leaves() {
        let start = pose(0.0, None);
        assert_eq!(start.alpha, 0.0);
        assert!(start.dy < -15.0 && start.angle < -10.0 && start.stem == 0.0 && start.quill == 0.0);
        // settled: whole, in place, drawn, the light gone
        let rest = pose(SETTLED, None);
        assert!(rest.alpha > 0.999 && rest.dy.abs() < 0.5 && rest.dx.abs() < 0.5 && rest.angle.abs() < 0.5, "{rest:?}");
        assert!(rest.stem == 1.0 && rest.quill == 1.0 && rest.sheen.is_none());
        // the quill draws itself after the stem starts, and the light passes in between
        assert!(pose(0.2, None).stem > pose(0.2, None).quill);
        assert!(pose(0.55, None).sheen.is_some() && pose(0.6, None).glow > 0.5);
        // leaving: up and transparent
        let leave = Some((SETTLED, LEAVE));
        let mid = pose(SETTLED + LEAVE / 2.0, leave);
        assert!(mid.alpha < 1.0 && mid.dy < 0.0);
        let gone = pose(SETTLED + LEAVE, leave);
        assert!(gone.alpha.abs() < 1e-4 && gone.glow.abs() < 1e-4);
    }

    #[test]
    fn smooth() {
        // no jump between two frames at 60 Hz, leaving included
        let leave = Some((SETTLED, LEAVE));
        let mut last = pose(0.0, leave);
        let mut t = 0.0;
        while t < SETTLED + LEAVE {
            t += 1.0 / 60.0;
            let p = pose(t, leave);
            assert!((p.alpha - last.alpha).abs() < 0.12 && (p.dy - last.dy).abs() < 4.0 && (p.angle - last.angle).abs() < 2.5, "{t}: {p:?}");
            last = p;
        }
    }

    #[test]
    fn short_and_never_holds_the_hub() {
        // a ready hub: shown at REVEAL, the feather leaves when settled, all within about a second
        assert!(!reveals(REVEAL - 0.01, true, false) && reveals(REVEAL, true, false));
        assert_eq!(leaving(SETTLED - 0.01, true, None), None);
        assert_eq!(leaving(SETTLED, true, None), Some((SETTLED, LEAVE)));
        const { assert!(SETTLED + LEAVE <= 1.0 + 1e-6) };
        // a hub not ready: the feather stays settled, at most until HOLD_MAX
        assert_eq!(leaving(0.9, false, None), None);
        assert!(!reveals(0.9, false, false));
        assert_eq!(leaving(HOLD_MAX, false, None), Some((HOLD_MAX, LEAVE)));
        assert!(reveals(HOLD_MAX, false, false));
        const { assert!(HOLD_MAX + LEAVE < HARD_LIMIT) };
        // ready late: it leaves from then
        assert_eq!(leaving(0.95, true, None), Some((0.95, LEAVE)));
        // a click or key: shown at once, and the feather goes quickly
        assert!(reveals(0.1, false, true));
        assert_eq!(leaving(0.3, false, Some(0.25)), Some((0.25, SKIP)));
        assert_eq!(leaving(0.2, false, Some(0.25)), None);
    }

    #[test]
    fn the_halo_is_light_that_ends_at_its_rim() {
        // nothing at the rim and beyond, whatever the noise
        for n in [-1.0, 0.0, 1.0] {
            assert_eq!(halo_pixel(1.0, 1.0, n), [0; 4]);
            assert_eq!(halo_pixel(1.7, 1.0, n), [0; 4]);
            assert_eq!(halo_pixel(0.3, 0.0, n), [0; 4]);
        }
        // brightest behind the feather, falling smoothly, always valid premultiplied colour
        let mut last = 255u8;
        for i in 0..100 {
            let p = halo_pixel(i as f32 / 100.0, 1.0, 0.0);
            assert!(p[3] <= last && p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3], "{i}: {p:?}");
            last = p[3];
        }
        assert!(halo_pixel(0.0, 1.0, 0.0)[3] > 120);
        // coloured light, never grey: blue above red everywhere
        for i in 0..20 {
            let (r, _, b) = halo_colour(i as f32 / 20.0);
            assert!(b > r + 0.3, "{i}");
        }
        // the window's edge is far beyond the rim, wherever the feather is during its motion
        let leave = Some((SETTLED, LEAVE));
        let mut t = 0.0;
        while t < SETTLED + LEAVE {
            let p = pose(t, leave);
            let (x, y) = (REST.0 + p.dx, REST.1 + p.dy);
            assert!(x - HALO_R > 20.0 && CANVAS.0 - x - HALO_R > 20.0 && y - HALO_R > 20.0 && CANVAS.1 - y - HALO_R > 20.0, "{t}");
            t += 0.01;
        }
        // the frame's pixels: exactly zero outside the circle
        let (w, h) = (100u32, 80u32);
        let mut px = vec![7u8; (w * h * 4) as usize];
        halo(&mut px, (w, h), (50.0, 40.0), 30.0, 1.0, &dither((w, h)));
        for y in 0..h {
            for x in 0..w {
                let d = ((x as f32 + 0.5 - 50.0).powi(2) + (y as f32 + 0.5 - 40.0).powi(2)).sqrt();
                if d >= 30.0 {
                    assert_eq!(&px[((y * w + x) * 4) as usize..][..4], &[0; 4], "{x},{y}");
                }
            }
        }
    }

    #[test]
    fn the_fast_halo_matches_the_exact_one() {
        let (w, h) = (200u32, 200u32);
        let mut px = vec![0u8; (w * h * 4) as usize];
        let d = dither((w, h));
        halo(&mut px, (w, h), (100.0, 100.0), 90.0, 0.8, &d);
        for (x, y) in [(100, 100), (130, 80), (40, 150), (170, 100), (100, 12)] {
            let u = ((x as f32 + 0.5 - 100.0).powi(2) + (y as f32 + 0.5 - 100.0).powi(2)).sqrt() / 90.0;
            let exact = halo_pixel(u, 0.8, noise(x, y));
            let got = &px[((y * w + x) * 4) as usize..][..4];
            for c in 0..4 {
                assert!((got[c] as i32 - exact[c] as i32).abs() <= 2, "{x},{y}: {got:?} {exact:?}");
            }
        }
    }

    #[test]
    fn the_blur_window_stays_inside_the_halo() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let a = blur_area(scale);
            // each corner is inside the halo at rest (bottom ones) or risen (top ones)
            let inside = |x: i32, y: i32, cy: f32| {
                let (dx, dy) = (x as f32 - REST.0 * scale, y as f32 - cy * scale);
                (dx * dx + dy * dy).sqrt() < (HALO_R - 2.0) * scale
            };
            assert!(inside(a.left, a.bottom, REST.1) && inside(a.right, a.bottom, REST.1), "{scale}");
            assert!(inside(a.left, a.top, REST.1 - 50.0) && inside(a.right, a.top, REST.1 - 50.0), "{scale}");
            // and it holds the blur's circle wherever the feather is
            assert!(a.left as f32 <= (REST.0 - 8.0 - BLUR_R) * scale && a.bottom as f32 >= (REST.1 + BLUR_R) * scale);
        }
    }

    #[test]
    fn centred_on_the_work_area() {
        // taskbar at the bottom, 100 %
        let r = centred(RECT { left: 0, top: 0, right: 1920, bottom: 1032 }, 1.0);
        assert_eq!((r.left + r.right, r.top + r.bottom), (1920, 1032));
        assert_eq!((r.right - r.left, r.bottom - r.top), (560, 600));
        // taskbar on the left of a second screen at 150 % placed left of the primary
        let work = RECT { left: -2560 + 62, top: 0, right: 0, bottom: 1440 };
        let r = centred(work, 1.5);
        assert_eq!((r.right - r.left, r.bottom - r.top), (840, 900));
        assert!(((r.left + r.right) - (work.left + work.right)).abs() <= 1 && ((r.top + r.bottom) - (work.top + work.bottom)).abs() <= 1);
    }
}
