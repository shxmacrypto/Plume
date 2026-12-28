//! The graphics card that shows the game: capturing and encoding there means that no picture ever crosses from one card
//! to another, nor through the PC's memory.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use windows::{
    Win32::{
        Devices::Display::*,
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN},
            Direct3D11::*,
            Dxgi::*,
            Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO, MONITORINFOEXW},
        },
        Media::MediaFoundation::MF_E_UNEXPECTED,
    },
    core::{IUnknown, Interface, Result},
};

pub const NVIDIA: u32 = 0x10DE;
pub const AMD: u32 = 0x1002;
pub const INTEL: u32 = 0x8086;

pub struct Card {
    pub dev: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    pub vendor: u32,
    /// The number its maker gives to this model.
    pub device: u32,
    /// The screen it was asked for, as this card knows it.
    pub output: Option<IDXGIOutput>,
    all: Option<IDXGIFactory1>,
}

/// How many times a card stopped answering because of what was asked of it here.
static FALLS: AtomicU32 = AtomicU32::new(0);

impl Drop for Card {
    fn drop(&mut self) {
        // (unplugged, given a new driver, or stopped by another program, it gives other reasons)
        let why = unsafe { self.dev.GetDeviceRemovedReason() };
        if why.is_err_and(|e| [DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DRIVER_INTERNAL_ERROR].contains(&e.code())) {
            FALLS.fetch_add(1, Relaxed);
        }
    }
}

/// The card a screen hangs from. On a laptop with two cards it is often not the one the game runs on: the finished
/// picture is there already, and the game's card is left alone.
fn adapter_of(all: &IDXGIFactory1, monitor: HMONITOR) -> Option<(IDXGIAdapter1, IDXGIOutput)> {
    unsafe {
        let mut a = 0;
        while let Ok(adapter) = all.EnumAdapters1(a) {
            a += 1;
            let mut o = 0;
            while let Ok(output) = adapter.EnumOutputs(o) {
                o += 1;
                if output.GetDesc().is_ok_and(|d| d.Monitor == monitor) {
                    return Some((adapter, output));
                }
            }
        }
    }
    None
}

/// The light of a screen that shows more of it than an ordinary one (HDR is on): how bright the white of ordinary
/// windows is there, 1 being 80 nits. None: an ordinary screen.
pub fn light(output: &IDXGIOutput) -> Option<f32> {
    use windows::Win32::Graphics::Dxgi::Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
    let d = unsafe { output.cast::<IDXGIOutput6>().ok()?.GetDesc1() }.ok()?;
    (d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020).then(|| white(&d.DeviceName).unwrap_or(2.5))
}

/// One screen as Windows drives it (`name`: "\\.\DISPLAY1"): its way out of the card, and the sizes of both ends.
fn path_of(name: &[u16; 32]) -> Option<(DISPLAYCONFIG_PATH_INFO, Vec<DISPLAYCONFIG_MODE_INFO>)> {
    let (mut n, mut m) = (0, 0);
    unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut m).ok().ok()?;
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize];
        QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut n, paths.as_mut_ptr(), &mut m, modes.as_mut_ptr(), None).ok().ok()?;
        for p in paths.iter().take(n as usize) {
            let mut s = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            s.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of_val(&s) as u32,
                adapterId: p.sourceInfo.adapterId,
                id: p.sourceInfo.id,
            };
            if DisplayConfigGetDeviceInfo(&mut s.header) == 0 && s.viewGdiDeviceName == *name {
                modes.truncate(m as usize);
                return Some((*p, modes));
            }
        }
    }
    None
}

/// What the person chose in Windows for the brightness of ordinary windows on a screen.
fn white(name: &[u16; 32]) -> Option<f32> {
    let (p, _) = path_of(name)?;
    let mut w = DISPLAYCONFIG_SDR_WHITE_LEVEL::default();
    w.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
        size: size_of_val(&w) as u32,
        adapterId: p.targetInfo.adapterId,
        id: p.targetInfo.id,
    };
    // (1000 is 80 nits)
    (unsafe { DisplayConfigGetDeviceInfo(&mut w.header) } == 0 && w.SDRWhiteLevel > 0).then_some(w.SDRWhiteLevel as f32 / 1000.0)
}

/// How much wider than drawn a screen shows everything (1: as it is). A game played in 1440 × 1080 on a screen of
/// 1920 × 1080 is widened by the card on its way out, after every picture that can be captured.
pub fn wider(monitor: HMONITOR) -> f64 {
    let mut i = MONITORINFOEXW { monitorInfo: MONITORINFO { cbSize: size_of::<MONITORINFOEXW>() as u32, ..Default::default() }, ..Default::default() };
    if !unsafe { GetMonitorInfoW(monitor, &mut i as *mut _ as *mut MONITORINFO) }.as_bool() {
        return 1.0;
    }
    let Some((p, modes)) = path_of(&i.szDevice) else { return 1.0 };
    // SAFETY: the kind of each mode says which of its shapes is there
    let drawn = modes.iter().find(|m| m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE && (m.adapterId, m.id) == (p.sourceInfo.adapterId, p.sourceInfo.id));
    let shown = modes.iter().find(|m| m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_TARGET && (m.adapterId, m.id) == (p.targetInfo.adapterId, p.targetInfo.id));
    let (Some(d), Some(s)) = (drawn, shown) else { return 1.0 };
    let (d, s) = unsafe { (d.Anonymous.sourceMode, s.Anonymous.targetMode.targetVideoSignalInfo.activeSize) };
    let turned = [DISPLAYCONFIG_ROTATION_ROTATE90, DISPLAYCONFIG_ROTATION_ROTATE270].contains(&p.targetInfo.rotation);
    let s = if turned { (s.cy, s.cx) } else { (s.cx, s.cy) };
    stretch((d.width, d.height), s, [DISPLAYCONFIG_SCALING_CENTERED, DISPLAYCONFIG_SCALING_ASPECTRATIOCENTEREDMAX].contains(&p.targetInfo.scaling))
}

/// A desktop of `drawn` points on a screen that receives `shown`. `bars`: the card puts black around instead. (Intel's
/// driver says "as it is" when it stretches: two different shapes tell enough.)
fn stretch(drawn: (u32, u32), shown: (u32, u32), bars: bool) -> f64 {
    if bars || [drawn.0, drawn.1, shown.0, shown.1].contains(&0) {
        return 1.0;
    }
    let k = (shown.0 as f64 * drawn.1 as f64) / (shown.1 as f64 * drawn.0 as f64);
    // (1366 × 768 is not quite 16:9; beyond four times, a driver says anything)
    if (k - 1.0).abs() < 0.015 || !(0.25..=4.0).contains(&k) { 1.0 } else { k }
}

impl Card {
    /// The card that shows `monitor`; the main one when no card says it does.
    pub fn of(monitor: HMONITOR) -> Result<Card> {
        let all: Option<IDXGIFactory1> = unsafe { CreateDXGIFactory1() }.ok();
        let found = all.as_ref().and_then(|a| adapter_of(a, monitor));
        let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
        let (mut dev, mut ctx) = (None, None);
        unsafe {
            match &found {
                Some((a, _)) => {
                    D3D11CreateDevice(a, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?
                }
                None => {
                    D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?
                }
            }
        }
        let (Some(dev), Some(ctx)) = (dev, ctx) else { return Err(MF_E_UNEXPECTED.into()) };
        // the encoder uses it from its own threads
        if let Ok(m) = ctx.cast::<ID3D11Multithread>() {
            unsafe {
                let _ = m.SetMultithreadProtected(true);
            }
        }
        let desc = unsafe { dev.cast::<IDXGIDevice>()?.GetAdapter()?.GetDesc()? };
        Ok(Card { dev, ctx, vendor: desc.VendorId, device: desc.DeviceId, output: found.map(|f| f.1), all })
    }

    /// The screens changed since (one more, another mode, HDR turned on or off): what is known of them is old.
    pub fn old(&self) -> bool {
        self.all.as_ref().is_some_and(|a| !unsafe { a.IsCurrent() }.as_bool())
    }

    /// Windows took the card back (its driver was updated, or it stopped answering).
    pub fn gone(&self) -> bool {
        unsafe { self.dev.GetDeviceRemovedReason() }.is_err()
    }

    /// How many times the card stopped answering because of this program, since its start. After once, nothing is painted by
    /// our own programs any more; after twice, the card is left alone: each time the game freezes, and Windows stops the whole
    /// PC when it happens more than five times in a minute.
    pub fn falls() -> u32 {
        #[cfg(feature = "test-hook")]
        if let Some(n) = std::env::var("PLUME_REPLAY_FALLS").ok().and_then(|v| v.parse().ok()) {
            return n;
        }
        FALLS.load(Relaxed)
    }

    /// Before one of our programs draws: what the encoder's threads, which share the card's settings, may have left on is taken
    /// off.
    pub fn clean(c: &ID3D11DeviceContext) {
        unsafe {
            c.IASetInputLayout(None);
            c.HSSetShader(None, None);
            c.DSSetShader(None, None);
            c.GSSetShader(None, None);
            c.RSSetState(None);
            c.OMSetBlendState(None, None, u32::MAX);
            c.OMSetDepthStencilState(None, 0);
        }
    }

    pub fn unknown(&self) -> Result<IUnknown> {
        self.dev.cast()
    }

    /// When the game takes all of the card, the tiny work of a capture must still pass, or the clip stutters. Never the
    /// highest class: it is known to freeze some drivers. What Windows refuses is left as it is.
    pub fn go_first(&self) {
        // D3DKMT_SCHEDULINGPRIORITYCLASS_HIGH
        type Set = unsafe extern "system" fn(windows::Win32::Foundation::HANDLE, i32) -> i32;
        use windows::Win32::System::{
            LibraryLoader::{GetModuleHandleW, GetProcAddress},
            Threading::GetCurrentProcess,
        };
        unsafe {
            if let Ok(gdi) = GetModuleHandleW(windows::core::w!("gdi32.dll"))
                && let Some(f) = GetProcAddress(gdi, windows::core::s!("D3DKMTSetProcessSchedulingPriorityClass"))
            {
                // SAFETY: the signature Windows documents for this name
                let f: Set = std::mem::transmute(f);
                let _ = f(GetCurrentProcess(), 4);
            }
            if let Ok(d) = self.dev.cast::<IDXGIDevice>() {
                let _ = d.SetGPUThreadPriority(5);
            }
        }
    }
}

#[cfg(test)]
mod shape {
    use super::stretch;

    /// Only asks Windows about the main screen of this PC: `cargo test -p plume-replay -- --ignored the_screen_here --nocapture`.
    #[test]
    #[ignore = "says what this PC's own screen does"]
    fn the_screen_here() {
        let k = super::wider(windows::Win32::Graphics::Gdi::HMONITOR(crate::engine::main_screen() as _));
        println!("the main screen shows everything {k:.3} times wider");
        assert!((0.25..=4.0).contains(&k));
    }

    #[test]
    fn a_desktop_that_the_card_widens() {
        let near = |a: f64, b: f64| (a - b).abs() < 0.001;
        assert!(near(stretch((1440, 1080), (1920, 1080), false), 4.0 / 3.0));
        assert!(near(stretch((1280, 1080), (1920, 1080), false), 1.5));
        assert!(near(stretch((1024, 768), (1920, 1080), false), 4.0 / 3.0));
        assert!(near(stretch((1920, 1080), (1920, 1200), false), 0.9), "or makes taller");
        assert_eq!(stretch((1440, 1080), (1920, 1080), true), 1.0, "black on both sides: the shape is kept");
        assert_eq!(stretch((1920, 1080), (1920, 1080), false), 1.0);
        assert_eq!(stretch((2560, 1440), (1920, 1080), false), 1.0, "larger, but the same shape");
        assert_eq!(stretch((1366, 768), (1920, 1080), false), 1.0);
        assert_eq!(stretch((0, 0), (1920, 1080), false), 1.0);
        assert_eq!(stretch((100, 1000), (5000, 100), false), 1.0, "nonsense");
    }
}
