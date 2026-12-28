//! Windows Media Foundation: the way to the encoders of the graphics card (H.264) and to Windows' own AAC one.
//!
//! Its libraries are loaded when a capture starts, not with the program: the "N" editions of Windows do not have them,
//! and the window must open there and say so.

use std::{ffi::c_void, path::Path, sync::OnceLock};
use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::{GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR, Result, s, w},
};

type Out = *mut *mut c_void;
type Kind = *const MFT_REGISTER_TYPE_INFO;

struct Api {
    startup: unsafe extern "system" fn(u32, u32) -> HRESULT,
    shutdown: unsafe extern "system" fn() -> HRESULT,
    attributes: unsafe extern "system" fn(Out, u32) -> HRESULT,
    media_type: unsafe extern "system" fn(Out) -> HRESULT,
    sample: unsafe extern "system" fn(Out) -> HRESULT,
    buffer: unsafe extern "system" fn(u32, Out) -> HRESULT,
    manager: unsafe extern "system" fn(*mut u32, Out) -> HRESULT,
    allocator: unsafe extern "system" fn(*const GUID, Out) -> HRESULT,
    find: unsafe extern "system" fn(GUID, i32, Kind, Kind, *mut *mut Option<IMFActivate>, *mut u32) -> HRESULT,
    reader: unsafe extern "system" fn(PCWSTR, *mut c_void, Out) -> HRESULT,
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let plat = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let rw = LoadLibraryExW(w!("mfreadwrite.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        // SAFETY: each function has the signature Windows documents for its name; the libraries are never unloaded
        macro_rules! f {
            ($m:expr, $n:literal) => {
                std::mem::transmute(GetProcAddress($m, s!($n))?)
            };
        }
        #[allow(clippy::missing_transmute_annotations)]
        Some(Api {
            startup: f!(plat, "MFStartup"),
            shutdown: f!(plat, "MFShutdown"),
            attributes: f!(plat, "MFCreateAttributes"),
            media_type: f!(plat, "MFCreateMediaType"),
            sample: f!(plat, "MFCreateSample"),
            buffer: f!(plat, "MFCreateMemoryBuffer"),
            manager: f!(plat, "MFCreateDXGIDeviceManager"),
            allocator: f!(plat, "MFCreateVideoSampleAllocatorEx"),
            find: f!(plat, "MFTEnumEx"),
            reader: f!(rw, "MFCreateSourceReaderFromURL"),
        })
    })
    .as_ref()
}

fn need() -> Result<&'static Api> {
    api().ok_or_else(|| windows::core::Error::from_hresult(MF_E_PLATFORM_NOT_INITIALIZED))
}

/// Windows can encode videos here.
pub fn present() -> bool {
    api().is_some()
}

/// Media Foundation, for as long as this lives.
pub struct Session;

impl Session {
    pub fn start() -> Result<Session> {
        unsafe { (need()?.startup)(MF_VERSION, MFSTARTUP_LITE) }.ok()?;
        Ok(Session)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(a) = api() {
            unsafe {
                let _ = (a.shutdown)();
            }
        }
    }
}

/// What a creation function wrote, once it succeeded.
unsafe fn made<T: Interface>(f: impl FnOnce(Out) -> HRESULT) -> Result<T> {
    let mut p = std::ptr::null_mut();
    f(&mut p).ok()?;
    if p.is_null() {
        return Err(MF_E_UNEXPECTED.into());
    }
    // SAFETY: the function succeeded and gave this reference away
    Ok(unsafe { T::from_raw(p) })
}

pub fn attributes() -> Result<IMFAttributes> {
    let a = need()?;
    unsafe { made(|o| (a.attributes)(o, 8)) }
}

pub fn media_type() -> Result<IMFMediaType> {
    let a = need()?;
    unsafe { made(|o| (a.media_type)(o)) }
}

/// The graphics card, as the encoder wants it.
pub fn manager(device: &IUnknown) -> Result<IMFDXGIDeviceManager> {
    let a = need()?;
    let mut token = 0;
    unsafe {
        let m: IMFDXGIDeviceManager = made(|o| (a.manager)(&mut token, o))?;
        m.ResetDevice(device, token)?;
        Ok(m)
    }
}

/// Pictures of the graphics card that come back by themselves once the encoder has read them.
pub fn allocator() -> Result<IMFVideoSampleAllocatorEx> {
    let a = need()?;
    unsafe { made(|o| (a.allocator)(&IMFVideoSampleAllocatorEx::IID, o)) }
}

/// A sample whose bytes are written by `fill`.
pub fn sample_of(len: usize, fill: impl FnOnce(&mut [u8])) -> Result<IMFSample> {
    let a = need()?;
    let size = u32::try_from(len).map_err(|_| windows::core::Error::from(MF_E_UNEXPECTED))?;
    unsafe {
        let b: IMFMediaBuffer = made(|o| (a.buffer)(size, o))?;
        let mut p = std::ptr::null_mut();
        b.Lock(&mut p, None, None)?;
        if p.is_null() {
            return Err(MF_E_UNEXPECTED.into());
        }
        // SAFETY: a buffer of `len` bytes, locked until the line after; cleared first, for no byte is left unwritten
        std::ptr::write_bytes(p, 0, len);
        fill(std::slice::from_raw_parts_mut(p, len));
        b.Unlock()?;
        b.SetCurrentLength(size)?;
        let s: IMFSample = made(|o| (a.sample)(o))?;
        s.AddBuffer(&b)?;
        Ok(s)
    }
}

/// The bytes of a sample.
pub fn bytes_of<R>(s: &IMFSample, f: impl FnOnce(&[u8]) -> R) -> Result<R> {
    unsafe {
        let b = s.ConvertToContiguousBuffer()?;
        let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
        b.Lock(&mut p, None, Some(&mut n))?;
        // SAFETY: `n` bytes, locked until Unlock
        let r = f(if p.is_null() { &[] } else { std::slice::from_raw_parts(p, n as usize) });
        b.Unlock()?;
        Ok(r)
    }
}

/// The encoders of this kind, best first.
pub fn find(category: GUID, flags: MFT_ENUM_FLAG, input: (GUID, GUID), output: (GUID, GUID)) -> Vec<IMFActivate> {
    let Some(a) = api() else { return vec![] };
    let of = |(major, sub): (GUID, GUID)| MFT_REGISTER_TYPE_INFO { guidMajorType: major, guidSubtype: sub };
    let (input, output) = (of(input), of(output));
    let (mut list, mut n) = (std::ptr::null_mut::<Option<IMFActivate>>(), 0u32);
    unsafe {
        if (a.find)(category, flags.0, &input, &output, &mut list, &mut n).is_err() || list.is_null() {
            return vec![];
        }
        // SAFETY: an array of `n` references, ours; the array itself is given back to Windows
        let out = (0..n as usize).filter_map(|i| std::ptr::read(list.add(i))).collect();
        windows::Win32::System::Com::CoTaskMemFree(Some(list as *const c_void));
        out
    }
}

/// A text of an encoder's description.
pub fn text(a: &IMFAttributes, key: &GUID) -> Option<String> {
    unsafe {
        let n = a.GetStringLength(key).ok()?;
        let mut b = vec![0u16; n as usize + 1];
        a.GetString(key, &mut b, None).ok()?;
        Some(String::from_utf16_lossy(&b[..n as usize]))
    }
}

pub fn reader(path: &Path, at: Option<&IMFAttributes>) -> Result<IMFSourceReader> {
    let a = need()?;
    let p = HSTRING::from(path);
    unsafe { made(|o| (a.reader)(PCWSTR(p.as_ptr()), at.map_or(std::ptr::null_mut(), |a| a.as_raw()), o)) }
}

pub fn pair(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}

/// The shape of a video.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Video {
    pub w: u32,
    pub h: u32,
    pub fps: u32,
    /// Bits a second, on average.
    pub bits: u32,
    /// How much wider than drawn the screen shows the game (`card::wider`), and so the video.
    pub wide: f64,
}

pub fn video_type(v: &Video, format: &GUID) -> Result<IMFMediaType> {
    let t = media_type()?;
    unsafe {
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, format)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pair(v.w, v.h))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pair(v.fps, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
    }
    Ok(t)
}

/// The pictures as the graphics card gives them to the encoder.
pub fn nv12(v: &Video) -> Result<IMFMediaType> {
    let t = video_type(v, &MFVideoFormat_NV12)?;
    unsafe { t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)? };
    Ok(t)
}
