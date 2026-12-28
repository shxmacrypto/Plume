//! Where the pictures come from, without ever touching the game: nothing is put in its process, nothing is hooked.
//! - Windows.Graphics.Capture gives the window of the game alone (what covers it is not in the clip), or a whole screen;
//! - Desktop Duplication gives a screen, of which only the game's part is kept, and only while the game is in front:
//!   on Windows 10, where the first one draws a yellow border, and for the few games it does not see.
//!
//! A picture stays in the graphics card, and is given back as soon as it is converted.

use super::{
    card::Card,
    clock::{self, SECOND},
};
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};
use windows::{
    Foundation::{Metadata::ApiInformation, TimeSpan, TypedEventHandler},
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureAccess, GraphicsCaptureAccessKind, GraphicsCaptureItem, GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND, POINT, RECT, WAIT_OBJECT_0},
        Graphics::{
            Direct3D11::*,
            Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Dxgi::{
                Common::{
                    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED,
                },
                *,
            },
            Gdi::{
                ClientToScreen, DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
                MONITORINFOEXW, MonitorFromWindow,
            },
        },
        System::{
            Threading::{
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateEventW, CreateWaitableTimerExW, SetEvent, SetWaitableTimer, TIMER_ALL_ACCESS, WaitForSingleObject,
            },
            WinRT::{
                Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
                Graphics::Capture::IGraphicsCaptureItemInterop,
            },
        },
        UI::{
            Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState},
            WindowsAndMessaging::{
                GetClientRect, GetForegroundWindow, GetWindowDisplayAffinity, GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindow,
                WDA_EXCLUDEFROMCAPTURE,
            },
        },
    },
    core::{HSTRING, Interface, Result, factory},
};

/// What is recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The window of a game.
    Window(isize),
    /// A whole screen.
    Screen(isize),
    /// The tests' picture: drawn here, nothing of the person's screen.
    #[cfg(any(test, feature = "test-hook"))]
    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    Fake { w: u32, h: u32, fps: u32 },
}

/// Why no picture comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lost {
    /// The window is gone, or the screen is no longer there.
    Gone,
    /// Windows took it back (the screen's mode changed, the secure screen came): to be opened again.
    Again,
}

/// One picture. It goes back to Windows when it is dropped.
pub struct Shot {
    pub tex: ID3D11Texture2D,
    /// The part of it that is recorded.
    pub part: RECT,
    /// When it was shown.
    pub at: i64,
    held: Held,
}

enum Held {
    Frame(Direct3D11CaptureFrame),
    Dup(IDXGIOutputDuplication),
    #[cfg(any(test, feature = "test-hook"))]
    Nothing,
}

impl Drop for Shot {
    fn drop(&mut self) {
        match &self.held {
            Held::Frame(f) => {
                let _ = f.Close();
            }
            Held::Dup(d) => unsafe {
                let _ = d.ReleaseFrame();
            },
            #[cfg(any(test, feature = "test-hook"))]
            Held::Nothing => {}
        }
    }
}

impl Shot {
    pub fn size(&self) -> (u32, u32) {
        ((self.part.right - self.part.left).max(0) as u32, (self.part.bottom - self.part.top).max(0) as u32)
    }
}

/// A timer that is precise without making the whole PC tick faster.
pub struct Timer(HANDLE);

// SAFETY: a handle of the kernel, usable from any thread
unsafe impl Send for Timer {}

impl Timer {
    pub fn new() -> Result<Timer> {
        unsafe { CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0).map(Timer) }
    }

    /// Sleeps for `long` (100 ns).
    pub fn sleep(&self, long: i64) {
        if long <= 0 {
            return;
        }
        unsafe {
            if SetWaitableTimer(self.0, &-long, 0, None, None, false).is_ok() {
                WaitForSingleObject(self.0, 1000);
            }
        }
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// How many times a second a screen shows a picture.
pub fn refresh(monitor: HMONITOR) -> u32 {
    let mut i = MONITORINFOEXW { monitorInfo: MONITORINFO { cbSize: size_of::<MONITORINFOEXW>() as u32, ..Default::default() }, ..Default::default() };
    let mut d = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    unsafe {
        let ok = GetMonitorInfoW(monitor, &mut i as *mut _ as *mut MONITORINFO).as_bool()
            && EnumDisplaySettingsW(windows::core::PCWSTR(i.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut d).as_bool();
        // (0 and 1 mean "the default of the screen")
        if ok && d.dmDisplayFrequency > 1 { d.dmDisplayFrequency } else { 60 }
    }
}

/// The shortest time between two pictures asked of Windows, for `fps` pictures a second out of a screen that shows
/// `refresh`: those that would not be kept are not even copied. Half an interval of the screen under a whole number of
/// them: pictures do not come exactly on time.
pub fn interval(refresh: u32, fps: u32) -> i64 {
    let refresh = refresh.max(1) as i64;
    let every = (refresh / fps.max(1) as i64).max(1);
    ((2 * every - 1) * SECOND / (2 * refresh)).max(ALL)
}

/// The same for a game whose own pace does not go with the screen's (75 pictures a second on 144 Hz): all it draws.
const ALL: i64 = SECOND / 1000;

pub enum Grab {
    Window(Window),
    Screen(Screen),
    #[cfg(any(test, feature = "test-hook"))]
    Fake(Fake),
}

/// How the pictures are asked for.
#[derive(Clone, Copy)]
pub struct How {
    pub fps: u32,
    /// Of the screen the target is on.
    pub refresh: u32,
    pub pointer: bool,
    /// The screen shows more light than an ordinary one: its pictures are taken with it.
    pub hdr: bool,
    /// A game is taken from its screen, not from its window.
    pub front: bool,
}

impl Grab {
    pub fn open(card: &Card, target: Target, how: &How) -> Result<Grab> {
        // (as if Windows' capture did not answer for so many seconds; with a "!" after them, nor the screen)
        #[cfg(feature = "test-hook")]
        if let Ok(s) = std::env::var("PLUME_REPLAY_HELD")
            && (s.ends_with('!') || !silent())
        {
            std::thread::sleep(std::time::Duration::from_secs(s.trim_end_matches('!').parse().unwrap_or(0)));
        }
        match target {
            Target::Window(h) if how.front => Screen::open(card, Some(HWND(h as _)), how).map(Grab::Screen),
            Target::Window(_) => Window::open(card, target, how).map(Grab::Window),
            // (with the pointer, and the right way up on a turned screen: Desktop Duplication does neither)
            Target::Screen(_) if !silent() && windows_without_border() => Window::open(card, target, how).map(Grab::Window),
            Target::Screen(_) => match Screen::open(card, None, how) {
                // (a turned screen, one that hangs from the other card of a laptop, or too many programs that take it: with
                // the border rather than not at all)
                Err(e) if [DXGI_ERROR_UNSUPPORTED, DXGI_ERROR_NOT_CURRENTLY_AVAILABLE].contains(&e.code()) => Window::open(card, target, how).map(Grab::Window),
                r => r.map(Grab::Screen),
            },
            #[cfg(any(test, feature = "test-hook"))]
            Target::Fake { w, h, fps } => Fake::open(card, w, h, fps, how.hdr).map(Grab::Fake),
        }
    }

    /// The newest picture, waited for at most `wait` milliseconds. None: nothing new was shown.
    pub fn next(&mut self, wait: u32) -> std::result::Result<Option<Shot>, Lost> {
        match self {
            Grab::Window(g) => g.next(wait),
            Grab::Screen(g) => g.next(wait),
            #[cfg(any(test, feature = "test-hook"))]
            Grab::Fake(g) => g.next(),
        }
    }

    /// Some pictures of the clip had none: all are asked of Windows from now on.
    pub fn all(&mut self) {
        match self {
            #[cfg(feature = "test-hook")]
            Grab::Window(_) if std::env::var_os("PLUME_REPLAY_GAP").is_some() => {}
            Grab::Window(g) if can("MinUpdateInterval") => {
                let _ = g.session.SetMinUpdateInterval(TimeSpan { Duration: ALL });
            }
            Grab::Screen(g) => g.pause = 0,
            _ => {}
        }
    }
}

/// Windows.Graphics.Capture, for one window or a whole screen.
pub struct Window {
    /// None: a screen.
    hwnd: Option<HWND>,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    _item: GraphicsCaptureItem,
    device: IDirect3DDevice,
    size: SizeInt32,
    event: std::sync::Arc<Event>,
    format: DirectXPixelFormat,
}

struct Event(HANDLE);

// SAFETY: an event may be used from any thread
unsafe impl Send for Event {}
unsafe impl Sync for Event {}

impl Drop for Event {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // (the session first: no picture arrives any more when the event goes)
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// The names of what newer Windows can do more: asked by name, not by number of version.
fn can(property: &str) -> bool {
    ApiInformation::IsPropertyPresent(&HSTRING::from("Windows.Graphics.Capture.GraphicsCaptureSession"), &HSTRING::from(property)).unwrap_or(false)
}

/// Windows wants to be asked before it leaves its border out. Once; its answer only shows in the picture.
fn ask_for_no_border() {
    static ASKED: std::sync::Once = std::sync::Once::new();
    ASKED.call_once(|| {
        if !ApiInformation::IsTypePresent(&HSTRING::from("Windows.Graphics.Capture.GraphicsCaptureAccess")).unwrap_or(false) {
            return;
        }
        let (done, wait) = std::sync::mpsc::channel();
        if let Ok(op) = GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless)
            && op
                .SetCompleted(&windows_future::AsyncOperationCompletedHandler::new(move |_, _| {
                    let _ = done.send(());
                    Ok(())
                }))
                .is_ok()
        {
            let _ = wait.recv_timeout(std::time::Duration::from_secs(2));
        }
    });
}

fn kind(hdr: bool) -> (DirectXPixelFormat, DXGI_FORMAT) {
    if hdr {
        (DirectXPixelFormat::R16G16B16A16Float, DXGI_FORMAT_R16G16B16A16_FLOAT)
    } else {
        (DirectXPixelFormat::B8G8R8A8UIntNormalized, DXGI_FORMAT_B8G8R8A8_UNORM)
    }
}

/// Until when Windows' capture is left alone (`clock::now()`): it did not answer.
static SILENT: AtomicI64 = AtomicI64::new(0);

/// Windows' capture did not answer lately: everything is taken from the screen, which needs no service of Windows.
pub fn silent() -> bool {
    clock::now() < SILENT.load(Relaxed)
}

/// Windows' capture does not answer: it is asked again in ten minutes.
pub fn ask_nothing() {
    SILENT.store(clock::now() + 600 * SECOND, Relaxed);
}

/// A window can be captured without Windows drawing its yellow border around it (Windows 11).
pub fn windows_without_border() -> bool {
    // (asked once: Windows leaves a handle open each time)
    if let Some(k) = KNOWN.get() {
        return *k;
    }
    let here = GraphicsCaptureSession::IsSupported().unwrap_or(false);
    let yes = here && can("IsBorderRequired");
    if here {
        let _ = KNOWN.set(yes);
    }
    yes
}

static KNOWN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// The same for the thread of the window, which never waits for Windows' capture: what is known of it, or else what this
/// Windows is made of.
pub fn without_border_here() -> bool {
    static MADE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    KNOWN.get().copied().unwrap_or_else(|| *MADE.get_or_init(|| can("IsBorderRequired")))
}

impl Window {
    fn open(card: &Card, target: Target, how: &How) -> Result<Window> {
        let hwnd = if let Target::Window(h) = target { Some(HWND(h as _)) } else { None };
        let format = kind(how.hdr).0;
        ask_for_no_border();
        unsafe {
            let dxgi: IDXGIDevice = card.dev.cast()?;
            let device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
            let make: IGraphicsCaptureItemInterop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem = match target {
                Target::Screen(m) => make.CreateForMonitor(HMONITOR(m as _))?,
                _ => make.CreateForWindow(hwnd.unwrap_or_default())?,
            };
            let size = item.Size()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, format, 2, size)?;
            let event = std::sync::Arc::new(Event(CreateEventW(None, false, false, None)?));
            // (held by what Windows calls: the number of a closed event is given to another)
            let bell = event.clone();
            pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
                let _ = SetEvent(bell.0);
                Ok(())
            }))?;
            let session = pool.CreateCaptureSession(&item)?;
            // (a game draws its own pointer; Windows' one would cost the game its direct way to the screen)
            let _ = session.SetIsCursorCaptureEnabled(how.pointer);
            if can("IsBorderRequired") {
                let _ = session.SetIsBorderRequired(false);
            }
            if can("MinUpdateInterval") {
                let gap = interval(how.refresh, how.fps);
                #[cfg(feature = "test-hook")]
                let gap = std::env::var("PLUME_REPLAY_GAP").ok().and_then(|v| v.parse().ok()).unwrap_or(gap);
                let _ = session.SetMinUpdateInterval(TimeSpan { Duration: gap });
            }
            session.StartCapture()?;
            Ok(Window { hwnd, pool, session, _item: item, device, size, event, format })
        }
    }

    fn next(&mut self, wait: u32) -> std::result::Result<Option<Shot>, Lost> {
        unsafe {
            if WaitForSingleObject(self.event.0, wait) != WAIT_OBJECT_0 {
                return if self.hwnd.is_none_or(there) { Ok(None) } else { Err(Lost::Gone) };
            }
        }
        // only the newest picture counts
        let mut last: Option<Direct3D11CaptureFrame> = None;
        while let Ok(f) = self.pool.TryGetNextFrame() {
            if let Some(old) = last.replace(f) {
                let _ = old.Close();
            }
        }
        let Some(f) = last else { return Ok(None) };
        self.shot(f).map_err(|_| Lost::Again)
    }

    fn shot(&mut self, f: Direct3D11CaptureFrame) -> Result<Option<Shot>> {
        let size = f.ContentSize()?;
        if (size.Width, size.Height) != (self.size.Width, self.size.Height) && size.Width > 0 && size.Height > 0 {
            // (the pictures keep the old size until the pool has the new one: this one is left out)
            self.size = size;
            f.Close()?;
            self.pool.Recreate(&self.device, self.format, 2, size)?;
            return Ok(None);
        }
        let tex: ID3D11Texture2D = unsafe { f.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()? };
        let part = self.inside(size);
        let at = f.SystemRelativeTime().map(|t| t.Duration).unwrap_or_else(|_| clock::now());
        // (from here on, dropping it gives the picture back)
        let shot = Shot { tex, part, at, held: Held::Frame(f) };
        let (w, h) = shot.size();
        Ok((w > 1 && h > 1 && !self.hwnd.is_some_and(|h| unsafe { IsIconic(h) }.as_bool())).then_some(shot))
    }

    /// The inside of the window, without its title bar and borders.
    fn inside(&self, size: SizeInt32) -> RECT {
        let whole = RECT { left: 0, top: 0, right: size.Width, bottom: size.Height };
        let Some(hwnd) = self.hwnd else { return whole };
        let (mut frame, mut client, mut at) = (RECT::default(), RECT::default(), POINT::default());
        unsafe {
            if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut frame as *mut RECT as _, size_of::<RECT>() as u32).is_err()
                || GetClientRect(hwnd, &mut client).is_err()
                || !ClientToScreen(hwnd, &mut at).as_bool()
            {
                return whole;
            }
        }
        inside(frame, (at.x, at.y), (client.right, client.bottom), whole)
    }
}

/// The inside of a window in its picture: where it is on the screen (`frame`), where its inside starts, and its size.
fn inside(frame: RECT, at: (i32, i32), client: (i32, i32), whole: RECT) -> RECT {
    let (x, y) = (at.0 - frame.left, at.1 - frame.top);
    let r = RECT { left: x.max(0), top: y.max(0), right: (x + client.0).min(whole.right), bottom: (y + client.1).min(whole.bottom) };
    if r.right - r.left < 16 || r.bottom - r.top < 16 { whole } else { r }
}

pub fn there(w: HWND) -> bool {
    unsafe { IsWindow(Some(w)).as_bool() }
}

/// Tests: a game without a window, that is always in front and fills its screen.
#[cfg(feature = "test-hook")]
pub const MADE_UP: isize = 1;

/// The game, or another window of its program, is the one in front.
pub fn is_front(game: HWND) -> bool {
    #[cfg(feature = "test-hook")]
    if game.0 as isize == MADE_UP {
        return true;
    }
    unsafe {
        let front = GetForegroundWindow();
        let (mut a, mut b) = (0, 0);
        GetWindowThreadProcessId(front, Some(&mut a));
        GetWindowThreadProcessId(game, Some(&mut b));
        front == game || a != 0 && a == b
    }
}

/// It has not answered Windows for five seconds: it is loading, and may draw nothing meanwhile.
pub fn busy(game: HWND) -> bool {
    unsafe { IsHungAppWindow(game) }.as_bool()
}

/// The inside of a game covers its whole screen.
pub fn fills(game: HWND) -> bool {
    #[cfg(feature = "test-hook")]
    if game.0 as isize == MADE_UP {
        return true;
    }
    let (mut client, mut at) = (RECT::default(), POINT::default());
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        if !GetMonitorInfoW(MonitorFromWindow(game, MONITOR_DEFAULTTONEAREST), &mut i).as_bool()
            || GetClientRect(game, &mut client).is_err()
            || !ClientToScreen(game, &mut at).as_bool()
        {
            return false;
        }
    }
    let all = i.rcMonitor;
    on_screen((at.x, at.y), (client.right, client.bottom), all) == Some(RECT { left: 0, top: 0, right: all.right - all.left, bottom: all.bottom - all.top })
}

/// A game holds the whole screen for itself ("exclusive full screen"): its window may then give nothing, or black.
pub fn exclusive() -> bool {
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN)
}

/// Where the inside of a game is on its screen (`all`: the screen, on the desktop). None when another program is in
/// front: what the person does elsewhere is never in a clip.
fn in_front(game: HWND, all: RECT) -> Option<RECT> {
    let (mut client, mut at) = (RECT::default(), POINT::default());
    if !is_front(game) {
        return None;
    }
    unsafe {
        if IsIconic(game).as_bool() || GetClientRect(game, &mut client).is_err() || !ClientToScreen(game, &mut at).as_bool() {
            return None;
        }
    }
    on_screen((at.x, at.y), (client.right, client.bottom), all)
}

/// The part of a screen a window's inside covers, in the screen's own pixels.
fn on_screen(at: (i32, i32), client: (i32, i32), all: RECT) -> Option<RECT> {
    let r = RECT {
        left: (at.0 - all.left).max(0),
        top: (at.1 - all.top).max(0),
        right: (at.0 - all.left + client.0).min(all.right - all.left),
        bottom: (at.1 - all.top + client.1).min(all.bottom - all.top),
    };
    (r.right - r.left >= 16 && r.bottom - r.top >= 16).then_some(r)
}

/// Desktop Duplication: a whole screen, or the part of it where a game is.
pub struct Screen {
    dup: IDXGIOutputDuplication,
    /// The game, when only it is wanted.
    only: Option<HWND>,
    /// The screen, on the desktop.
    all: RECT,
    timer: Timer,
    /// The pause between two pictures, on a screen faster than the video.
    pause: i64,
    last: i64,
    /// When something else than the game was last in front.
    away: i64,
}

/// What Windows still has of a screen when the game comes back in front may show the program that was there: pictures
/// are taken again from a little later (the window that closes is animated).
const BACK: i64 = SECOND / 2;

impl Screen {
    fn open(card: &Card, only: Option<HWND>, how: &How) -> Result<Screen> {
        // (a game that Windows leaves out of every copy of the screen: what is behind it would be taken in its place)
        let mut seen = 0;
        if only.is_some_and(|g| unsafe { GetWindowDisplayAffinity(g, &mut seen) }.is_ok() && seen == WDA_EXCLUDEFROMCAPTURE.0) {
            return Err(DXGI_ERROR_UNSUPPORTED.into());
        }
        let out = card.output.as_ref().ok_or(windows::core::Error::from_hresult(DXGI_ERROR_NOT_FOUND))?;
        let first = kind(how.hdr).1;
        unsafe {
            let dup = match out.cast::<IDXGIOutput5>() {
                Ok(o) => o.DuplicateOutput1(&card.dev, 0, &[first, DXGI_FORMAT_B8G8R8A8_UNORM][..if how.hdr { 2 } else { 1 }]),
                Err(e) => Err(e),
            }
            .or_else(|_| out.cast::<IDXGIOutput1>()?.DuplicateOutput(&card.dev))?;
            let d = dup.GetDesc();
            // (a turned screen gives its pictures unturned: nothing here turns them back)
            if d.Rotation != DXGI_MODE_ROTATION_IDENTITY && d.Rotation != DXGI_MODE_ROTATION_UNSPECIFIED {
                return Err(DXGI_ERROR_UNSUPPORTED.into());
            }
            let at = out.GetDesc()?.DesktopCoordinates;
            Ok(Screen {
                all: RECT { left: at.left, top: at.top, right: at.left + d.ModeDesc.Width as i32, bottom: at.top + d.ModeDesc.Height as i32 },
                dup,
                only,
                timer: Timer::new()?,
                pause: if how.refresh > how.fps + how.fps / 4 { interval(how.refresh, how.fps) } else { 0 },
                last: 0,
                away: 0,
            })
        }
    }

    fn next(&mut self, wait: u32) -> std::result::Result<Option<Shot>, Lost> {
        if self.pause > 0 {
            self.timer.sleep(self.last + self.pause - clock::now());
        }
        let part = match self.only {
            None => RECT { left: 0, top: 0, right: self.all.right - self.all.left, bottom: self.all.bottom - self.all.top },
            Some(game) => match in_front(game, self.all) {
                Some(r) => r,
                None if !there(game) => return Err(Lost::Gone),
                None => {
                    // (nothing is taken of what is shown meanwhile)
                    self.away = clock::now();
                    self.timer.sleep(SECOND / 10);
                    return Ok(None);
                }
            },
        };
        let (mut info, mut res) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
        unsafe {
            match self.dup.AcquireNextFrame(wait, &mut info, &mut res) {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(None),
                Err(_) => return Err(Lost::Again),
            }
            // only the pointer moved: the picture is the same
            let tex = res.and_then(|r| r.cast::<ID3D11Texture2D>().ok());
            let at = clock::of_ticks(info.LastPresentTime);
            let (Some(tex), true) = (tex, info.LastPresentTime != 0 && at > self.away + BACK) else {
                let _ = self.dup.ReleaseFrame();
                return Ok(None);
            };
            self.last = clock::now();
            let shot = Shot { tex, part, at, held: Held::Dup(self.dup.clone()) };
            // (another program may have come in front while this picture was awaited)
            if self.only.is_some_and(|g| in_front(g, self.all).is_none()) {
                self.away = clock::now();
                return Ok(None);
            }
            Ok(Some(shot))
        }
    }
}

/// The tests' picture: a white bar that moves by 8 pixels per picture, over a colour per second. PLUME_REPLAY_BLACK: all
/// black, as a game that cannot be captured; PLUME_REPLAY_FLASH: all white at each second of the PC's clock, when the
/// tests' sound beeps; PLUME_REPLAY_STILL=<n>: after that many pictures, nothing moves any more; PLUME_REPLAY_BUSY: hundreds
/// of squares that change place at each picture, so that a clip weighs what one of a real game does.
#[cfg(any(test, feature = "test-hook"))]
pub struct Fake {
    ctx: ID3D11DeviceContext1,
    tex: ID3D11Texture2D,
    view: ID3D11RenderTargetView,
    size: (u32, u32),
    fps: u32,
    timer: Timer,
    start: i64,
    count: i64,
    hdr: bool,
}

#[cfg(any(test, feature = "test-hook"))]
impl Fake {
    fn open(card: &Card, w: u32, h: u32, fps: u32, hdr: bool) -> Result<Fake> {
        use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
        let d = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: kind(hdr).1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            ..Default::default()
        };
        let (mut tex, mut view) = (None, None);
        unsafe {
            card.dev.CreateTexture2D(&d, None, Some(&mut tex))?;
            let tex = tex.ok_or(windows::core::Error::from_hresult(DXGI_ERROR_NOT_FOUND))?;
            card.dev.CreateRenderTargetView(&tex, None, Some(&mut view))?;
            let view = view.ok_or(windows::core::Error::from_hresult(DXGI_ERROR_NOT_FOUND))?;
            Ok(Fake { ctx: card.ctx.cast()?, tex, view, size: (w, h), fps, timer: Timer::new()?, start: clock::now(), count: 0, hdr })
        }
    }

    fn next(&mut self) -> std::result::Result<Option<Shot>, Lost> {
        let still = std::env::var("PLUME_REPLAY_STILL").ok().and_then(|v| v.parse::<i64>().ok());
        if still.is_some_and(|n| self.count >= n) {
            self.timer.sleep(SECOND / 4);
            return Ok(None);
        }
        let at = self.start + self.count * SECOND / self.fps as i64;
        self.timer.sleep(at - clock::now());
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        let bar = (self.count as i32 * 8) % w;
        let mut ground = match (self.count / self.fps as i64) % 3 {
            0 => [0.55f32, 0.12, 0.12, 1.0],
            1 => [0.12, 0.50, 0.14, 1.0],
            _ => [0.14, 0.20, 0.60, 1.0],
        };
        let mut light = [1.0f32; 4];
        if self.hdr {
            // the same colours on a screen that shows more light: linear, its ordinary white at 200 nits (2.5), and a bar
            // four times brighter
            let linear = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            ground.iter_mut().take(3).for_each(|v| *v = linear(*v) * 2.5);
            light = [10.0, 10.0, 10.0, 1.0];
        }
        if std::env::var_os("PLUME_REPLAY_BLACK").is_some() {
            (ground, light) = ([0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]);
        }
        if std::env::var_os("PLUME_REPLAY_FLASH").is_some() {
            ground = if at.rem_euclid(SECOND) < SECOND / self.fps as i64 { [1.0; 4] } else { [0.1, 0.1, 0.1, 1.0] };
        }
        unsafe {
            self.ctx.ClearRenderTargetView(&self.view, &ground);
            if std::env::var_os("PLUME_REPLAY_BUSY").is_some() {
                let mut seed = (self.count as u64 * 0x9e37_79b9_7f4a_7c15) | 1;
                let mut any = |most: i32| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    (seed >> 33) as i32 % most.max(1)
                };
                for _ in 0..16 {
                    let colour = [any(255) as f32 / 255.0, any(255) as f32 / 255.0, any(255) as f32 / 255.0, 1.0];
                    let squares: Vec<RECT> =
                        (0..40).map(|_| (any(w - 24), any(h - 24))).map(|(x, y)| RECT { left: x, top: y, right: x + 24, bottom: y + 24 }).collect();
                    self.ctx.ClearView(&self.view, &colour, Some(&squares));
                }
            }
            self.ctx.ClearView(&self.view, &light, Some(&[RECT { left: bar, top: 0, right: (bar + 24).min(w), bottom: h }]));
        }
        self.count += 1;
        Ok(Some(Shot { tex: self.tex.clone(), part: RECT { left: 0, top: 0, right: w, bottom: h }, at, held: Held::Nothing }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_that_would_not_be_kept_are_not_copied() {
        let ms = |refresh, fps| interval(refresh, fps) as f64 / 10_000.0;
        // (how many intervals of the screen, how many pictures a second: more than one before, at most that many)
        for (refresh, fps, every) in [(60, 60, 1), (75, 60, 1), (144, 60, 2), (240, 60, 4), (60, 30, 2), (360, 60, 6)] {
            let one = 1000.0 / refresh as f64;
            let t = ms(refresh, fps);
            assert!(t < (every as f64 - 0.4) * one && t > (every as f64 - 1.0) * one, "{refresh} {fps}: {t}");
        }
        assert!(interval(1000, 120) >= ALL && interval(0, 0) > 0);
    }

    #[test]
    fn the_title_bar_is_left_out() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        // a window at (100, 50), 1296 × 759 with its borders, its inside at (108, 81)
        assert_eq!(inside(r(100, 50, 1396, 809), (108, 81), (1280, 720), r(0, 0, 1296, 759)), r(8, 31, 1288, 751));
        // a borderless game: everything
        assert_eq!(inside(r(0, 0, 1920, 1080), (0, 0), (1920, 1080), r(0, 0, 1920, 1080)), r(0, 0, 1920, 1080));
        // nonsense: the whole picture
        assert_eq!(inside(r(0, 0, 10, 10), (5000, 0), (5, 5), r(0, 0, 800, 600)), r(0, 0, 800, 600));
    }

    #[test]
    fn only_the_games_part_of_a_screen() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        let second = r(1920, 0, 3840, 1080);
        assert_eq!(on_screen((1920, 0), (1920, 1080), second), Some(r(0, 0, 1920, 1080)));
        assert_eq!(on_screen((2020, 131), (1280, 720), second), Some(r(100, 131, 1380, 851)));
        assert_eq!(on_screen((1900, -20), (400, 300), second), Some(r(0, 0, 380, 280)), "what is past the edge is left out");
        assert_eq!(on_screen((0, 0), (1280, 720), second), None, "on the other screen");
    }

    #[test]
    fn a_precise_nap() {
        let t = Timer::new().unwrap();
        let a = clock::now();
        for _ in 0..20 {
            t.sleep(SECOND / 500);
        }
        let d = clock::now() - a;
        assert!(d >= SECOND / 26, "{d}");
        t.sleep(-5);
    }
}
