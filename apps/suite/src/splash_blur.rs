//! The blur behind the feather of the start: what is on the screen behind the halo, softly blurred by Windows itself
//! (Windows.UI.Composition's host backdrop brush), seen through a radial mask that fades to nothing well inside the
//! halo. Nothing is captured or stored: Windows composes it.
//!
//! A second click-through window, just under the feather's. Only on Windows 11 (the window attribute it needs does
//! not exist before), with Windows' transparency effects on and not on battery saver; any failure: the halo alone.

use windows::{
    System::DispatcherQueueController,
    UI::Composition::{Compositor, ContainerVisual, Desktop::DesktopWindowTarget},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Dwm::{DWMWINDOWATTRIBUTE, DwmSetWindowAttribute},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            LibraryLoader::{GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
            WinRT::{Composition::ICompositorDesktopInterop, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions},
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, HTTRANSPARENT, HWND_TOPMOST, LWA_ALPHA, MA_NOACTIVATE, RegisterClassExW, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowPos, WM_MOUSEACTIVATE, WM_NCHITTEST, WNDCLASSEXW, WS_EX_LAYERED,
            WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
    core::{BOOL, Interface, w},
};

/// DWMWA_USE_HOSTBACKDROPBRUSH (Windows 11): the window may show the blurred screen behind it.
const USE_HOST_BACKDROP: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(17);

/// How much of the blur shows at `u` (distance / its radius): full in the middle, exactly nothing from the rim on,
/// and flat there (no edge).
pub fn blur_fall(u: f32) -> f32 {
    let v = (1.0 - u * u).clamp(0.0, 1.0);
    v * v * (3.0 - 2.0 * v)
}

/// How many discs make the fall-off (each step of opacity is then too small to see).
const LAYERS: usize = 32;

/// The discs, outermost first: (radius as a part of the whole, opacity). Between two radii, the opacities of the
/// discs that cover it add up (as layers do: 1 - Π(1 - o)) to `blur_fall` at the middle of that ring.
pub fn layers(n: usize) -> Vec<(f32, f32)> {
    let cover = |k: usize| if k > n { 0.0 } else { blur_fall((k as f32 - 0.5) / n as f32) };
    (1..=n).rev().map(|k| (k as f32 / n as f32, 1.0 - (1.0 - cover(k)) / (1.0 - cover(k + 1)).max(1e-6))).collect()
}

/// A point of composition in 3D (`Vector3`, whose crate this one does not name): three f32 side by side.
fn pt3<T: Copy>(x: f32, y: f32) -> T {
    assert_eq!(size_of::<T>(), 12);
    unsafe { std::mem::transmute_copy(&[x, y, 0.0f32]) }
}

/// Allowed by Windows' transparency effects (the registry value: None when absent, which means on) and battery
/// saver.
pub fn permits(transparency: Option<u32>, battery_saver: bool) -> bool {
    transparency != Some(0) && !battery_saver
}

fn test_env(name: &str) -> bool {
    cfg!(feature = "test-hook") && std::env::var_os(name).is_some()
}

/// Windows' transparency effects (Settings › Personalisation › Colours) and battery saver allow it.
fn allowed() -> Result<(), &'static str> {
    if test_env("PLUME_SUITE_SPLASH_NOBLUR") {
        return Err("switched off for this test");
    }
    let mut on = 1u32;
    let mut size = 4u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut on as *mut u32 as _),
            Some(&mut size),
        )
    };
    let transparency = if test_env("PLUME_SUITE_FAKE_NOTRANSPARENCY") { Some(0) } else { read.is_ok().then_some(on) };
    let mut power = SYSTEM_POWER_STATUS::default();
    // SystemStatusFlag 1: battery saver is on
    let saver = test_env("PLUME_SUITE_FAKE_SAVER") || (unsafe { GetSystemPowerStatus(&mut power) }.is_ok() && power.SystemStatusFlag == 1);
    match (permits(transparency, false), permits(None, saver)) {
        (false, _) => Err("transparency effects off"),
        (_, false) => Err("battery saver"),
        _ => Ok(()),
    }
}

/// CreateDispatcherQueueController, looked up when needed: a Windows without it still starts Plume Suite.
fn dispatcher_queue() -> Result<DispatcherQueueController, &'static str> {
    type Create = unsafe extern "system" fn(DispatcherQueueOptions, *mut *mut core::ffi::c_void) -> windows::core::HRESULT;
    unsafe {
        // Windows' own copy only: never a file of the same name in the program's folder
        let dll = LoadLibraryExW(w!("CoreMessaging.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|_| "no CoreMessaging")?;
        let f = GetProcAddress(dll, windows::core::s!("CreateDispatcherQueueController")).ok_or("no dispatcher queue")?;
        let create: Create = std::mem::transmute(f);
        let options =
            DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_NONE };
        let mut raw = std::ptr::null_mut();
        create(options, &mut raw).ok().map_err(|_| "dispatcher queue")?;
        if raw.is_null() {
            return Err("dispatcher queue");
        }
        Ok(DispatcherQueueController::from_raw(raw))
    }
}

unsafe extern "system" fn blur_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

pub struct Blur {
    hwnd: HWND,
    root: ContainerVisual,
    _target: DesktopWindowTarget,
    _queue: DispatcherQueueController,
}

impl Drop for Blur {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

impl Blur {
    /// On the feather's thread, before its window is created (so that window is above this one). `rect`: the
    /// feather's window; `radius`: the blur's, in pixels.
    pub fn new(rect: RECT, radius: f32) -> Result<Blur, &'static str> {
        allowed()?;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let queue = dispatcher_queue()?;
            let instance = GetModuleHandleW(None).map_err(|_| "module")?;
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(blur_proc),
                hInstance: instance.into(),
                lpszClassName: w!("PlumeFeatherBlur"),
                ..Default::default()
            };
            RegisterClassExW(&class);
            let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                w!("PlumeFeatherBlur"),
                w!("Plume Suite"),
                WS_POPUP,
                rect.left,
                rect.top,
                w,
                h,
                None,
                None,
                Some(instance.into()),
                None,
            )
            .map_err(|_| "window")?;
            let built = (|| -> Result<_, &'static str> {
                SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), 255, LWA_ALPHA).map_err(|_| "layered")?;
                // does not exist before Windows 11: then no blur
                let on = BOOL(1);
                DwmSetWindowAttribute(hwnd, USE_HOST_BACKDROP, &on as *const BOOL as _, 4).map_err(|_| "no host backdrop (before Windows 11)")?;
                let compositor = Compositor::new().map_err(|_| "compositor")?;
                let interop: ICompositorDesktopInterop = compositor.cast().map_err(|_| "interop")?;
                let target = interop.CreateDesktopWindowTarget(hwnd, true).map_err(|_| "target")?;
                let root = compositor.CreateContainerVisual().map_err(|_| "root")?;
                root.SetOpacity(0.0).map_err(|_| "opacity")?;
                let backdrop = compositor.CreateHostBackdropBrush().map_err(|_| "backdrop")?;
                let children = root.Children().map_err(|_| "children")?;
                // concentric discs of the blurred screen, each clipped to its circle: their opacities add up to the
                // smooth fall-off of `blur_fall` (the outer ones faint, the inner ones nearly opaque)
                for (frac, opacity) in layers(LAYERS) {
                    let r = radius * frac;
                    let disc = compositor.CreateSpriteVisual().map_err(|_| "sprite")?;
                    disc.SetSize(super::pt2(2.0 * r, 2.0 * r)).map_err(|_| "size")?;
                    disc.SetOffset(pt3(-r, -r)).map_err(|_| "offset")?;
                    disc.SetBrush(&backdrop).map_err(|_| "brush")?;
                    disc.SetOpacity(opacity).map_err(|_| "layer opacity")?;
                    let circle = compositor.CreateEllipseGeometry().map_err(|_| "ellipse")?;
                    circle.SetCenter(super::pt2(r, r)).map_err(|_| "centre")?;
                    circle.SetRadius(super::pt2(r, r)).map_err(|_| "radius")?;
                    disc.SetClip(&compositor.CreateGeometricClipWithGeometry(&circle).map_err(|_| "clip")?).map_err(|_| "set clip")?;
                    children.InsertAtTop(&disc).map_err(|_| "insert")?;
                }
                target.SetRoot(&root).map_err(|_| "set root")?;
                Ok((root, target))
            })();
            let (root, target) = match built {
                Ok(b) => b,
                Err(e) => {
                    let _ = DestroyWindow(hwnd);
                    return Err(e);
                }
            };
            Ok(Blur { hwnd, root, _target: target, _queue: queue })
        }
    }

    /// Shown (still invisible: opacity 0), just under the feather's window that is shown after it.
    pub fn show(&self) {
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }

    /// This frame: how much shows (0 to 1) and where its middle is (pixels in the window).
    pub fn set(&self, amount: f32, centre: (f32, f32)) {
        let _ = self.root.SetOpacity(amount.clamp(0.0, 1.0));
        let _ = self.root.SetOffset(pt3(centre.0, centre.1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_with_transparency_off_or_battery_saver() {
        assert!(permits(None, false) && permits(Some(1), false));
        assert!(!permits(Some(0), false));
        assert!(!permits(Some(1), true) && !permits(None, true));
    }

    #[test]
    fn the_discs_add_up_to_a_soft_fall() {
        let l = layers(LAYERS);
        assert_eq!(l.len(), LAYERS);
        assert!(l.iter().all(|(_, o)| (0.0..=1.0).contains(o)));
        // the cover at the middle of each ring is the fall-off there, and the outermost ring is nearly nothing
        for k in 1..=LAYERS {
            let u = (k as f32 - 0.5) / LAYERS as f32;
            let through: f32 = l.iter().filter(|(f, _)| *f >= k as f32 / LAYERS as f32).map(|(_, o)| 1.0 - o).product();
            assert!(((1.0 - through) - blur_fall(u)).abs() < 1e-4, "{k}");
        }
        assert!(l[0].1 < 0.01, "{l:?}");
        // no step between two rings bigger than a few percent
        let covers: Vec<f32> = (1..=LAYERS).map(|k| blur_fall((k as f32 - 0.5) / LAYERS as f32)).collect();
        assert!(covers.windows(2).all(|w| (w[0] - w[1]).abs() < 0.075), "{covers:?}");
        assert_eq!(blur_fall(1.3), 0.0);
    }
}
