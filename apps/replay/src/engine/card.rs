//! The graphics card that shows the game: capturing and encoding there means that no picture ever crosses from one card
//! to another, nor through the PC's memory.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN},
            Direct3D11::*,
            Dxgi::*,
            Gdi::HMONITOR,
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

/// What the person chose in Windows for the brightness of ordinary windows on a screen (`name`: "\\.\DISPLAY1").
fn white(name: &[u16; 32]) -> Option<f32> {
    use windows::Win32::Devices::Display::*;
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
            if DisplayConfigGetDeviceInfo(&mut s.header) != 0 || s.viewGdiDeviceName != *name {
                continue;
            }
            let mut w = DISPLAYCONFIG_SDR_WHITE_LEVEL::default();
            w.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                size: size_of_val(&w) as u32,
                adapterId: p.targetInfo.adapterId,
                id: p.targetInfo.id,
            };
            // (1000 is 80 nits)
            return (DisplayConfigGetDeviceInfo(&mut w.header) == 0 && w.SDRWhiteLevel > 0).then_some(w.SDRWhiteLevel as f32 / 1000.0);
        }
    }
    None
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
