//! The screen, as tiles of what changed. Windows' Desktop Duplication gives the image of the main screen as soon as
//! something changes (no work while nothing moves); GDI takes over where it is not available (remote session,
//! old driver). Each changed 256 px tile is compressed to JPEG by Windows (WIC) and sent; the viewer puts it in place.
//!
//! Messages (little-endian), on the "screen" channel:
//!   tile       [1][u32 frame][u16 x][u16 y][u16 w][u16 h][jpeg]
//!   frame end  [2][u32 frame][u16 width][u16 height][i16 cursor x][i16 cursor y][u8 cursor visible]
//!   cursor     [3][i16 x][i16 y][u8 visible]
//!   goodbye    [4]  (the PC ends the session; sent by the session, see rtc.rs)
//!   screens    [5][u8 shown][u8 count]  (at the start and at each change: the viewer offers "Next screen" when
//!              count > 1, and asks for it with {"t":"screen"} on the input channel)
//!   covered    [6][u8]  (1: Windows shows its lock screen or an administrator's question, which no program can show
//!              or touch; 0: the desktop is back)

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HMODULE, LPARAM, POINT, RECT},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::*,
            Dxgi::{Common::*, *},
            Gdi::*,
            Imaging::*,
        },
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, IStream, STREAM_SEEK_CUR, STREAM_SEEK_SET},
        UI::{
            Shell::SHCreateMemStream,
            WindowsAndMessaging::{CURSOR_SHOWING, CURSORINFO, GetCursorInfo, GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN},
        },
    },
    core::{Interface, w},
};

pub const TILE: usize = 256;

/// Counters, for the tests and for tuning: frames sent, tiles, bytes, time spent grabbing and compressing (µs).
pub mod stats {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    pub static FRAMES: AtomicU64 = AtomicU64::new(0);
    pub static TILES: AtomicU64 = AtomicU64::new(0);
    pub static BYTES: AtomicU64 = AtomicU64::new(0);
    pub static GRAB_US: AtomicU64 = AtomicU64::new(0);
    pub static ENCODE_US: AtomicU64 = AtomicU64::new(0);
    pub fn add(c: &AtomicU64, v: u64) {
        c.fetch_add(v, Relaxed);
    }
    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    pub fn get() -> [u64; 5] {
        [FRAMES.load(Relaxed), TILES.load(Relaxed), BYTES.load(Relaxed), GRAB_US.load(Relaxed), ENCODE_US.load(Relaxed)]
    }
}
/// A message stays under the 64 KB that every WebRTC stack accepts.
const MAX_MSG: usize = 62 * 1024;

/// Where the image comes from on the Windows desktop, for the mouse: viewer pixel × scale + origin.
#[derive(Clone, Copy, Debug, Default)]
pub struct Geom {
    pub left: i32,
    pub top: i32,
    pub scale: i32,
    /// Size of the image sent.
    pub w: i32,
    pub h: i32,
}

/// A frame for the viewer: its messages, and whether it waits for an acknowledgement (frame end) or not (cursor).
pub struct Frame {
    pub msgs: Vec<Vec<u8>>,
    pub counted: bool,
}

/// What the session asks from the capture: one more frame (true: the whole screen).
pub type Want = bool;

struct Dxgi {
    ctx: ID3D11DeviceContext,
    dev: ID3D11Device,
    dup: IDXGIOutputDuplication,
    staging: Option<ID3D11Texture2D>,
    rect: RECT,
    /// How the picture of the card must be turned to be the one people see (a screen used upright).
    turn: Turn,
    /// The picture as the card gives it, when it must be turned.
    flat: Vec<u8>,
}

/// Quarter turns clockwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    None,
    Right,
    Half,
    Left,
}

impl Turn {
    fn of(r: DXGI_MODE_ROTATION) -> Turn {
        match r {
            DXGI_MODE_ROTATION_ROTATE90 => Turn::Right,
            DXGI_MODE_ROTATION_ROTATE180 => Turn::Half,
            DXGI_MODE_ROTATION_ROTATE270 => Turn::Left,
            _ => Turn::None,
        }
    }
}

/// `src` (w × h pixels of 4 bytes) turned into `out`; the size it then has.
fn turned(src: &[u8], w: usize, h: usize, turn: Turn, out: &mut Vec<u8>) -> (usize, usize) {
    let (ow, oh) = if matches!(turn, Turn::Right | Turn::Left) { (h, w) } else { (w, h) };
    out.resize(w * h * 4, 0);
    let from = src.as_chunks::<4>().0;
    let to = out.as_chunks_mut::<4>().0;
    // by blocks: a turned row jumps from line to line, which the memory does not like on a whole screen
    const B: usize = 32;
    for by in (0..oh).step_by(B) {
        for bx in (0..ow).step_by(B) {
            for y in by..(by + B).min(oh) {
                for x in bx..(bx + B).min(ow) {
                    to[y * ow + x] = match turn {
                        Turn::None => from[y * w + x],
                        Turn::Right => from[(h - 1 - x) * w + y],
                        Turn::Half => from[(h - 1 - y) * w + (w - 1 - x)],
                        Turn::Left => from[x * w + (w - 1 - y)],
                    };
                }
            }
        }
    }
    (ow, oh)
}

/// A screen of this PC: its place on the Windows desktop, and its monitor (to find its Desktop Duplication).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub rect: RECT,
    monitor: HMONITOR,
    primary: bool,
}

/// The screens of this PC: the main one first, then from left to right.
pub fn screens() -> Vec<Screen> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> windows::core::BOOL {
        // SAFETY: `lp` is the list below, alive during EnumDisplayMonitors
        let list = unsafe { &mut *(lp.0 as *mut Vec<Screen>) };
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if unsafe { GetMonitorInfoW(m, &mut mi) }.as_bool() {
            list.push(Screen { rect: mi.rcMonitor, monitor: m, primary: mi.dwFlags & 1 != 0 }); // 1: MONITORINFOF_PRIMARY
        }
        windows::core::BOOL(1)
    }
    let mut list: Vec<Screen> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut list as *mut Vec<Screen> as isize));
    }
    in_order(list)
}

fn in_order(mut list: Vec<Screen>) -> Vec<Screen> {
    list.sort_by_key(|s| (!s.primary, s.rect.left, s.rect.top));
    list
}

/// The screen shown for a choice of the viewer (`pick` counts its "Next screen"): its rank, among `count`.
fn shown(pick: usize, count: usize) -> usize {
    if count == 0 { 0 } else { pick % count }
}

fn screens_msg(shown: usize, count: usize) -> Vec<u8> {
    vec![5, shown.min(255) as u8, count.min(255) as u8]
}

impl Dxgi {
    /// The duplication of a screen (`None`: the main one, at 0,0), on the graphics card that drives it.
    fn new(want: Option<HMONITOR>) -> Option<Dxgi> {
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
            let mut a = 0;
            while let Ok(adapter) = factory.EnumAdapters1(a) {
                a += 1;
                let mut o = 0;
                while let Ok(output) = adapter.EnumOutputs(o) {
                    o += 1;
                    let desc = output.GetDesc().ok()?;
                    let r = desc.DesktopCoordinates;
                    let main = r.left <= 0 && r.top <= 0 && r.right > 0 && r.bottom > 0;
                    if !want.map_or(main, |m| desc.Monitor == m) {
                        continue;
                    }
                    let mut dev = None;
                    let mut ctx = None;
                    D3D11CreateDevice(
                        &adapter,
                        D3D_DRIVER_TYPE_UNKNOWN,
                        HMODULE::default(),
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                        None,
                        D3D11_SDK_VERSION,
                        Some(&mut dev),
                        None,
                        Some(&mut ctx),
                    )
                    .ok()?;
                    let (dev, ctx) = (dev?, ctx?);
                    let out1: IDXGIOutput1 = output.cast().ok()?;
                    let dup = out1.DuplicateOutput(&dev).ok()?;
                    return Some(Dxgi { ctx, dev, dup, staging: None, rect: r, turn: Turn::of(desc.Rotation), flat: Vec::new() });
                }
            }
            None
        }
    }

    /// Ok(true): a new image in `buf`; Ok(false): nothing changed during `wait`; Err: start again (screen change,
    /// secure desktop, resolution change).
    fn grab(&mut self, buf: &mut Vec<u8>, wait: u32) -> Result<bool, ()> {
        unsafe {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut res = None;
            match self.dup.AcquireNextFrame(wait, &mut info, &mut res) {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
                Err(_) => return Err(()),
            }
            let result = (|| -> Result<bool, ()> {
                if info.LastPresentTime == 0 && !buf.is_empty() {
                    return Ok(false); // the pointer moved, not the image
                }
                let tex: ID3D11Texture2D = res.as_ref().ok_or(())?.cast().map_err(|_| ())?;
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                tex.GetDesc(&mut desc);
                let (w, h) = (desc.Width as usize, desc.Height as usize);
                if self.staging.is_none() {
                    let sd = D3D11_TEXTURE2D_DESC {
                        Width: desc.Width,
                        Height: desc.Height,
                        MipLevels: 1,
                        ArraySize: 1,
                        Format: desc.Format,
                        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        Usage: D3D11_USAGE_STAGING,
                        BindFlags: 0,
                        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                        MiscFlags: 0,
                    };
                    let mut st = None;
                    self.dev.CreateTexture2D(&sd, None, Some(&mut st)).map_err(|_| ())?;
                    self.staging = st;
                }
                let st = self.staging.as_ref().ok_or(())?;
                self.ctx.CopyResource(st, &tex);
                let mut map = D3D11_MAPPED_SUBRESOURCE::default();
                self.ctx.Map(st, 0, D3D11_MAP_READ, 0, Some(&mut map)).map_err(|_| ())?;
                let into = if self.turn == Turn::None { &mut *buf } else { &mut self.flat };
                into.resize(w * h * 4, 0);
                for y in 0..h {
                    let src = std::slice::from_raw_parts((map.pData as *const u8).add(y * map.RowPitch as usize), w * 4);
                    into[y * w * 4..(y + 1) * w * 4].copy_from_slice(src);
                }
                self.ctx.Unmap(st, 0);
                let size = if self.turn == Turn::None { (w, h) } else { turned(&self.flat, w, h, self.turn, buf) };
                // (a picture of another size than the screen: the screen changed in between, start again)
                if size == self.size() { Ok(true) } else { Err(()) }
            })();
            let _ = self.dup.ReleaseFrame();
            result
        }
    }

    fn size(&self) -> (usize, usize) {
        ((self.rect.right - self.rect.left) as usize, (self.rect.bottom - self.rect.top) as usize)
    }
}

/// A screen through GDI (slower, but works everywhere); `None`: the main one.
fn gdi_grab(buf: &mut Vec<u8>, rect: Option<RECT>) -> Option<(usize, usize)> {
    unsafe {
        let (x, y, w, h) = match rect {
            Some(r) => (r.left, r.top, r.right - r.left, r.bottom - r.top),
            None => (0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)),
        };
        if w <= 0 || h <= 0 {
            return None;
        }
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmi = BITMAPINFO {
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
        let ok = match CreateDIBSection(Some(mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(bmp) => {
                let old = SelectObject(mem, bmp.into());
                let ok = BitBlt(mem, 0, 0, w, h, Some(screen), x, y, SRCCOPY | CAPTUREBLT).is_ok();
                if ok {
                    let n = (w * h * 4) as usize;
                    buf.resize(n, 0);
                    buf.copy_from_slice(std::slice::from_raw_parts(bits as *const u8, n));
                }
                SelectObject(mem, old);
                let _ = DeleteObject(bmp.into());
                ok
            }
            Err(_) => false,
        };
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        ok.then_some((w as usize, h as usize))
    }
}

/// Windows shows something that no program can see or touch: the lock screen, an administrator's question. (The desktop
/// that gets the keyboard is then another one than ours.)
fn covered() -> bool {
    use windows::Win32::{
        Foundation::HANDLE,
        System::StationsAndDesktops::{CloseDesktop, DESKTOP_READOBJECTS, GetUserObjectInformationW, OpenInputDesktop, UOI_NAME},
    };
    unsafe {
        let Ok(d) = OpenInputDesktop(Default::default(), false, DESKTOP_READOBJECTS) else { return true };
        let mut name = [0u16; 64];
        let ok = GetUserObjectInformationW(HANDLE(d.0), UOI_NAME, Some(name.as_mut_ptr() as *mut _), size_of_val(&name) as u32, None).is_ok();
        let _ = CloseDesktop(d);
        ok && !String::from_utf16_lossy(&name).trim_end_matches('\0').eq_ignore_ascii_case("default")
    }
}

/// Where the shown screen is in a new list of screens (one was plugged in, unplugged or moved): the same one if it is
/// still there, else the main one.
fn same_screen(old: Option<Screen>, list: &[Screen]) -> usize {
    old.and_then(|o| list.iter().position(|s| s.monitor == o.monitor).or_else(|| list.iter().position(|s| s.rect == o.rect))).unwrap_or(0)
}

/// The pointer, in pixels of the image sent.
fn cursor(g: &Geom) -> (i16, i16, bool) {
    unsafe {
        let mut ci = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        if GetCursorInfo(&mut ci).is_err() {
            return (-1, -1, false);
        }
        let POINT { x, y } = ci.ptScreenPos;
        let s = g.scale.max(1);
        let (cx, cy) = ((x - g.left) / s, (y - g.top) / s);
        let inside = cx >= 0 && cy >= 0 && cx < g.w && cy < g.h;
        (cx.clamp(-1, i16::MAX as i32) as i16, cy.clamp(-1, i16::MAX as i32) as i16, inside && (ci.flags.0 & CURSOR_SHOWING.0) != 0)
    }
}

/// JPEG through Windows Imaging Component.
struct Jpeg {
    wic: IWICImagingFactory,
}

impl Jpeg {
    fn new() -> Option<Jpeg> {
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok().map(|wic| Jpeg { wic }) }
    }

    /// `bgr`: w × h pixels, 3 bytes each, rows of `stride` bytes.
    fn encode(&self, bgr: &[u8], w: u32, h: u32, stride: u32, quality: f32) -> Option<Vec<u8>> {
        unsafe {
            let stream: IStream = SHCreateMemStream(None)?;
            let enc = self.wic.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null()).ok()?;
            enc.Initialize(&stream, WICBitmapEncoderNoCache).ok()?;
            let mut frame = None;
            let mut props = None;
            enc.CreateNewFrame(&mut frame, &mut props).ok()?;
            let frame = frame?;
            if let Some(props) = &props {
                use windows::Win32::System::{
                    Com::StructuredStorage::PROPBAG2,
                    Variant::{VARIANT, VT_R4},
                };
                let name = w!("ImageQuality");
                let bag = PROPBAG2 { pstrName: windows::core::PWSTR(name.as_ptr() as *mut u16), ..Default::default() };
                let mut value = VARIANT::default();
                (*value.Anonymous.Anonymous).vt = VT_R4;
                (*value.Anonymous.Anonymous).Anonymous.fltVal = quality;
                let _ = props.Write(1, &bag, &value);
            }
            frame.Initialize(props.as_ref()).ok()?;
            frame.SetSize(w, h).ok()?;
            let mut fmt = GUID_WICPixelFormat24bppBGR;
            frame.SetPixelFormat(&mut fmt).ok()?;
            frame.WritePixels(h, stride, bgr).ok()?;
            frame.Commit().ok()?;
            enc.Commit().ok()?;
            let mut len = 0u64;
            stream.Seek(0, STREAM_SEEK_CUR, Some(&mut len)).ok()?;
            stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
            let mut out = vec![0u8; len as usize];
            let mut read = 0u32;
            stream.Read(out.as_mut_ptr() as *mut _, len as u32, Some(&mut read)).ok().ok()?;
            out.truncate(read as usize);
            Some(out)
        }
    }
}

/// Half size, averaging 2×2 pixels (very large screens: 4K and up).
fn halve(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let (w2, h2) = (w / 2, h / 2);
    let mut out = vec![0u8; w2 * h2 * 4];
    for y in 0..h2 {
        let r0 = &src[(2 * y) * w * 4..];
        let r1 = &src[(2 * y + 1) * w * 4..];
        for x in 0..w2 {
            for c in 0..3 {
                let s = r0[8 * x + c] as u32 + r0[8 * x + 4 + c] as u32 + r1[8 * x + c] as u32 + r1[8 * x + 4 + c] as u32;
                out[(y * w2 + x) * 4 + c] = (s / 4) as u8;
            }
        }
    }
    out
}

/// The tiles of `cur` that differ from `prev` (all of them if `full`).
pub fn changed_tiles(cur: &[u8], prev: &[u8], w: usize, h: usize, full: bool) -> Vec<(usize, usize, usize, usize)> {
    let mut out = Vec::new();
    for ty in (0..h).step_by(TILE) {
        for tx in (0..w).step_by(TILE) {
            let (tw, th) = (TILE.min(w - tx), TILE.min(h - ty));
            let differs = full
                || prev.len() != cur.len()
                || (ty..ty + th).any(|y| {
                    let a = (y * w + tx) * 4;
                    cur[a..a + tw * 4] != prev[a..a + tw * 4]
                });
            if differs {
                out.push((tx, ty, tw, th));
            }
        }
    }
    out
}

fn tile_msg(jpeg: &Jpeg, img: &[u8], w: usize, frame: u32, (tx, ty, tw, th): (usize, usize, usize, usize), bgr: &mut Vec<u8>) -> Option<Vec<u8>> {
    bgr.clear();
    let stride = (tw * 3 + 3) & !3;
    for y in ty..ty + th {
        let row = &img[(y * w + tx) * 4..(y * w + tx + tw) * 4];
        for px in row.as_chunks::<4>().0 {
            bgr.extend_from_slice(&px[..3]);
        }
        bgr.resize(bgr.len() + stride - tw * 3, 0);
    }
    let mut data = None;
    for q in [0.78, 0.55, 0.3] {
        let j = jpeg.encode(bgr, tw as u32, th as u32, stride as u32, q)?;
        if j.len() + 13 <= MAX_MSG {
            data = Some(j);
            break;
        }
    }
    let j = data?;
    let mut m = Vec::with_capacity(13 + j.len());
    m.push(1);
    m.extend_from_slice(&frame.to_le_bytes());
    for v in [tx, ty, tw, th] {
        m.extend_from_slice(&(v as u16).to_le_bytes());
    }
    m.extend_from_slice(&j);
    Some(m)
}

fn cursor_msg(c: (i16, i16, bool)) -> Vec<u8> {
    let mut m = vec![3];
    m.extend_from_slice(&c.0.to_le_bytes());
    m.extend_from_slice(&c.1.to_le_bytes());
    m.push(c.2 as u8);
    m
}

fn frame_end(frame: u32, w: usize, h: usize, c: (i16, i16, bool)) -> Vec<u8> {
    let mut m = vec![2];
    m.extend_from_slice(&frame.to_le_bytes());
    m.extend_from_slice(&(w as u16).to_le_bytes());
    m.extend_from_slice(&(h as u16).to_le_bytes());
    m.extend_from_slice(&c.0.to_le_bytes());
    m.extend_from_slice(&c.1.to_le_bytes());
    m.push(c.2 as u8);
    m
}

/// The capture loop of a session: runs until the session drops `want`.
/// `pick`: how many times the viewer asked for the next screen (0: the main one).
pub fn run(want: Receiver<Want>, out: SyncSender<Frame>, geom: Arc<Mutex<Geom>>, pick: Arc<AtomicUsize>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let Some(jpeg) = Jpeg::new() else { return };
    let mut dxgi: Option<Dxgi> = None;
    let mut list: Vec<Screen> = Vec::new();
    // the screen shown
    let mut screen: Option<Screen> = None;
    // the viewer's taps on "Next screen" already followed; None: the screens must be looked at again
    let mut picked: Option<usize> = None;
    let mut taps = 0;
    let mut looked = Instant::now();
    let mut hidden = false;
    let mut quick = false;
    let mut raw = Vec::new();
    let mut prev: Vec<u8> = Vec::new();
    let mut bgr = Vec::with_capacity(TILE * TILE * 3 + TILE * 4);
    let mut credit = 0u32;
    let mut full = true;
    let mut frame = 0u32;
    let mut last_cursor = (i16::MIN, i16::MIN, false);
    let mut last_gdi = Instant::now() - Duration::from_secs(1);
    let mut retry_dxgi = Instant::now();
    loop {
        // credits from the session (each one: the viewer can take one more frame)
        loop {
            match want.try_recv() {
                Ok(f) => {
                    credit += 1;
                    full |= f;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        if looked.elapsed() > Duration::from_millis(500) || picked.is_none() {
            looked = Instant::now();
            let now = covered();
            if now != hidden {
                hidden = now;
                full = true;
                if out.send(Frame { msgs: vec![vec![6, now as u8]], counted: false }).is_err() {
                    return;
                }
            }
            // a screen plugged in, unplugged, moved or turned
            if picked.is_some() && !hidden && screens() != list {
                picked = None;
            }
        }
        // the screen the viewer chose (at the start: the main one); the viewer hears which one, among how many
        let p = pick.load(Ordering::SeqCst);
        if picked != Some(p) {
            list = screens();
            let at = shown(same_screen(screen, &list) + (p - taps), list.len());
            picked = Some(p);
            taps = p;
            screen = list.get(at).copied();
            // (a duplication that ends as soon as it is made is left alone for a while: GDI)
            dxgi = if quick { None } else { Dxgi::new(screen.map(|s| s.monitor)) };
            quick = false;
            retry_dxgi = Instant::now();
            full = true;
            // nothing of the screen before is reused (not even its size)
            prev.clear();
            raw.clear();
            if out.send(Frame { msgs: vec![screens_msg(at, list.len())], counted: false }).is_err() {
                return;
            }
        }
        if hidden || list.is_empty() {
            // nothing can be shown for now (the last image stays)
            std::thread::sleep(Duration::from_millis(100));
            if list.is_empty() {
                picked = None;
            }
            continue;
        }
        let g = *geom.lock().unwrap();
        if credit == 0 {
            // nothing may be sent yet: only the pointer, which is light
            let c = cursor(&g);
            if c != last_cursor && g.w > 0 {
                last_cursor = c;
                if out.send(Frame { msgs: vec![cursor_msg(c)], counted: false }).is_err() {
                    return;
                }
            }
            match want.recv_timeout(Duration::from_millis(15)) {
                Ok(f) => {
                    credit += 1;
                    full |= f;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            continue;
        }
        // a new image
        if dxgi.is_none() && retry_dxgi.elapsed() > Duration::from_secs(3) {
            // (still refused: what GDI sent stays valid, the whole screen is not sent again)
            dxgi = Dxgi::new(screen.map(|s| s.monitor));
            retry_dxgi = Instant::now();
        }
        let grab_start = Instant::now();
        let (w, h, fresh) = match dxgi.as_mut() {
            Some(d) => match d.grab(&mut raw, 40) {
                Ok(fresh) => {
                    let (w, h) = d.size();
                    (w, h, fresh)
                }
                Err(()) => {
                    // the duplication ended: another resolution, a screen that left, the lock screen… The screens are
                    // looked at again (GDI shows this one meanwhile, if the duplication does not come back at once)
                    dxgi = None;
                    picked = None;
                    quick = retry_dxgi.elapsed() < Duration::from_secs(1);
                    continue;
                }
            },
            None => {
                // GDI: no change notice, so at most 15 images a second
                let since = last_gdi.elapsed();
                if since < Duration::from_millis(66) {
                    std::thread::sleep(Duration::from_millis(66) - since);
                }
                last_gdi = Instant::now();
                match gdi_grab(&mut raw, screen.map(|s| s.rect)) {
                    Some((w, h)) => (w, h, true),
                    None => {
                        std::thread::sleep(Duration::from_millis(200));
                        picked = None;
                        continue;
                    }
                }
            }
        };
        let scale = if w > 2560 { 2 } else { 1 };
        let (iw, ih) = (w / scale, h / scale);
        if !fresh && full && prev.len() == iw * ih * 4 {
            // nothing new, but the whole screen is wanted (the viewer asked again): the last image, whole
            let g = Geom { left: g.left, top: g.top, scale: scale as i32, w: iw as i32, h: ih as i32 };
            let c = cursor(&g);
            frame = frame.wrapping_add(1);
            let mut msgs: Vec<Vec<u8>> =
                changed_tiles(&prev, &prev, iw, ih, true).into_iter().filter_map(|t| tile_msg(&jpeg, &prev, iw, frame, t, &mut bgr)).collect();
            msgs.push(frame_end(frame, iw, ih, c));
            credit -= 1;
            full = false;
            if out.send(Frame { msgs, counted: true }).is_err() {
                return;
            }
            continue;
        }
        if !fresh || raw.len() != w * h * 4 || w == 0 {
            let c = cursor(&g);
            if c != last_cursor && g.w > 0 {
                last_cursor = c;
                if out.send(Frame { msgs: vec![cursor_msg(c)], counted: false }).is_err() {
                    return;
                }
            }
            continue;
        }
        stats::add(&stats::GRAB_US, grab_start.elapsed().as_micros() as u64);
        // very large screens are sent at half size
        let img = if scale == 2 { halve(&raw, w, h) } else { std::mem::take(&mut raw) };
        let origin = dxgi.as_ref().map(|d| (d.rect.left, d.rect.top)).unwrap_or_else(|| screen.map_or((0, 0), |s| (s.rect.left, s.rect.top)));
        let g = Geom { left: origin.0, top: origin.1, scale: scale as i32, w: iw as i32, h: ih as i32 };
        *geom.lock().unwrap() = g;
        let tiles = changed_tiles(&img, &prev, iw, ih, full);
        let c = cursor(&g);
        if tiles.is_empty() {
            if scale == 1 {
                raw = img;
            }
            if c != last_cursor {
                last_cursor = c;
                if out.send(Frame { msgs: vec![cursor_msg(c)], counted: false }).is_err() {
                    return;
                }
            }
            continue;
        }
        frame = frame.wrapping_add(1);
        let enc_start = Instant::now();
        stats::add(&stats::TILES, tiles.len() as u64);
        let mut msgs: Vec<Vec<u8>> = tiles.into_iter().filter_map(|t| tile_msg(&jpeg, &img, iw, frame, t, &mut bgr)).collect();
        stats::add(&stats::ENCODE_US, enc_start.elapsed().as_micros() as u64);
        stats::add(&stats::FRAMES, 1);
        stats::add(&stats::BYTES, msgs.iter().map(|m| m.len() as u64).sum());
        last_cursor = c;
        msgs.push(frame_end(frame, iw, ih, c));
        credit -= 1;
        full = false;
        // the image sent becomes the reference; the buffer of the one before is reused
        let old = std::mem::replace(&mut prev, img);
        if scale == 1 {
            raw = old;
        }
        if out.send(Frame { msgs, counted: true }).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_that_changed() {
        let (w, h) = (600, 300);
        let a = vec![0u8; w * h * 4];
        let mut b = a.clone();
        assert_eq!(changed_tiles(&b, &a, w, h, false).len(), 0);
        assert_eq!(changed_tiles(&b, &a, w, h, true).len(), 6);
        b[(280 * w + 590) * 4] = 9; // bottom right tile
        assert_eq!(changed_tiles(&b, &a, w, h, false), vec![(512, 256, 88, 44)]);
    }

    #[test]
    fn jpeg_tile() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let jpeg = Jpeg::new().unwrap();
        let (w, h) = (300, 200);
        let img: Vec<u8> = (0..w * h * 4).map(|i| (i % 251) as u8).collect();
        let m = tile_msg(&jpeg, &img, w, 7, (256, 0, 44, 200), &mut Vec::new()).unwrap();
        assert_eq!(m[0], 1);
        assert_eq!(u32::from_le_bytes(m[1..5].try_into().unwrap()), 7);
        assert_eq!(&m[13..15], &[0xff, 0xd8]); // JPEG start
        assert!(m.len() <= MAX_MSG);
    }

    fn fake(left: i32, top: i32, w: i32, h: i32, primary: bool) -> Screen {
        Screen { rect: RECT { left, top, right: left + w, bottom: top + h }, monitor: HMONITOR::default(), primary }
    }

    #[test]
    fn screens_main_first_then_left_to_right() {
        let list = in_order(vec![fake(1920, 0, 1280, 1024, false), fake(0, 0, 1920, 1080, true), fake(-1920, 0, 1920, 1080, false)]);
        assert_eq!(list.iter().map(|s| s.rect.left).collect::<Vec<_>>(), vec![0, -1920, 1920]);
        // "Next screen" goes round
        assert_eq!((0..5).map(|p| shown(p, 3)).collect::<Vec<_>>(), vec![0, 1, 2, 0, 1]);
        assert_eq!(shown(7, 0), 0);
        assert_eq!(screens_msg(1, 3), vec![5, 1, 3]);
    }

    /// The real screens of this PC: the capture starts on the main one and moves to the next when asked.
    #[test]
    fn capture_follows_the_chosen_screen() {
        unsafe {
            // as the app (main.rs): screen places in real pixels
            let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let list = screens();
        assert!(!list.is_empty(), "no screen found");
        assert!(list[0].primary, "the main screen comes first");
        let (want_tx, want_rx) = std::sync::mpsc::channel();
        let (frame_tx, frame_rx) = std::sync::mpsc::sync_channel(2);
        let geom = Arc::new(Mutex::new(Geom::default()));
        let pick = Arc::new(AtomicUsize::new(0));
        let (g, p) = (geom.clone(), pick.clone());
        let t = std::thread::spawn(move || run(want_rx, frame_tx, g, p));
        // until a whole frame: the screens message seen before it, and the frame's size
        let next = |want_screens: u8| {
            want_tx.send(true).unwrap();
            let mut said = None;
            let until = Instant::now() + Duration::from_secs(10);
            while Instant::now() < until {
                let f = frame_rx.recv_timeout(Duration::from_secs(10)).expect("a frame");
                for m in &f.msgs {
                    if m[0] == 5 {
                        said = Some((m[1], m[2]));
                    }
                }
                if f.counted {
                    let end = f.msgs.last().unwrap();
                    let (w, h) = (u16::from_le_bytes([end[5], end[6]]) as i32, u16::from_le_bytes([end[7], end[8]]) as i32);
                    assert_eq!(said.map(|s| s.0), Some(want_screens), "screens message before the frame");
                    return (said.unwrap(), w, h, *geom.lock().unwrap());
                }
            }
            panic!("no frame");
        };
        let size = |s: &Screen| {
            let (w, h) = (s.rect.right - s.rect.left, s.rect.bottom - s.rect.top);
            if w > 2560 { (w / 2, h / 2) } else { (w, h) }
        };
        let ((shown0, count), w, h, g) = next(0);
        assert_eq!((shown0, count as usize), (0, list.len()));
        assert_eq!((w, h), size(&list[0]), "the main screen");
        assert_eq!((g.left, g.top), (list[0].rect.left, list[0].rect.top));
        eprintln!("screens: {}", list.len());
        if list.len() > 1 {
            pick.fetch_add(1, Ordering::SeqCst);
            let ((shown1, _), w, h, g) = next(1);
            assert_eq!(shown1, 1);
            assert_eq!((w, h), size(&list[1]), "the second screen");
            assert_eq!((g.left, g.top), (list[1].rect.left, list[1].rect.top), "the mouse lands on the second screen");
            // and round again to the main one
            pick.fetch_add(list.len() - 1, Ordering::SeqCst);
            let ((shown2, _), w, h, _) = next(0);
            assert_eq!((shown2, (w, h)), (0, size(&list[0])));
        }
        drop(want_tx);
        drop(frame_rx);
        t.join().unwrap();
    }

    /// A screen used upright: the card gives its picture lying down.
    #[test]
    fn a_turned_screen_is_turned_back() {
        // 3 × 2 pixels:  1 2 3
        //                4 5 6
        let px = |l: &[u8]| l.iter().flat_map(|v| [*v, *v, *v, 255]).collect::<Vec<u8>>();
        let src = px(&[1, 2, 3, 4, 5, 6]);
        let mut out = Vec::new();
        assert_eq!(turned(&src, 3, 2, Turn::Right, &mut out), (2, 3));
        assert_eq!(out, px(&[4, 1, 5, 2, 6, 3]));
        assert_eq!(turned(&src, 3, 2, Turn::Half, &mut out), (3, 2));
        assert_eq!(out, px(&[6, 5, 4, 3, 2, 1]));
        assert_eq!(turned(&src, 3, 2, Turn::Left, &mut out), (2, 3));
        assert_eq!(out, px(&[3, 6, 2, 5, 1, 4]));
        // two quarter turns make a half turn, on a size that is not a multiple of a block
        let (w, h) = (70, 41);
        let big: Vec<u8> = (0..w * h * 4).map(|i| (i % 253) as u8).collect();
        let (mut a, mut b, mut c) = (Vec::new(), Vec::new(), Vec::new());
        let (w2, h2) = turned(&big, w, h, Turn::Right, &mut a);
        assert_eq!(turned(&a, w2, h2, Turn::Right, &mut b), (w, h));
        turned(&big, w, h, Turn::Half, &mut c);
        assert_eq!(b, c);
        assert_eq!(Turn::of(DXGI_MODE_ROTATION_IDENTITY), Turn::None);
        assert_eq!(Turn::of(DXGI_MODE_ROTATION_ROTATE270), Turn::Left);
    }

    /// A screen is unplugged: the one shown stays shown if it is still there, else the main one comes.
    #[test]
    fn an_unplugged_screen_gives_its_place_to_the_main_one() {
        let one = |n: isize, left: i32| Screen { monitor: HMONITOR(n as *mut _), ..fake(left, 0, 1920, 1080, n == 1) };
        let all = [one(1, 0), one(2, 1920), one(3, 3840)];
        assert_eq!(same_screen(Some(all[2]), &all), 2);
        assert_eq!(same_screen(Some(all[2]), &[one(1, 0), one(3, 1920)]), 1, "it moved");
        assert_eq!(same_screen(Some(all[1]), &[one(1, 0)]), 0, "it left");
        assert_eq!(same_screen(None, &all), 0);
        // (Windows may give the same screen another handle)
        assert_eq!(same_screen(Some(all[1]), &[one(7, 0), one(8, 1920)]), 1);
    }

    #[test]
    fn half_size() {
        let src = vec![100u8; 8 * 4 * 4];
        let out = halve(&src, 8, 4);
        assert_eq!(out.len(), 4 * 2 * 4);
        assert_eq!(out[0], 100);
    }
}
