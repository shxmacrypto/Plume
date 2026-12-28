//! Windows Media Foundation, the encoder that comes with Windows: H.264 and AAC in an MP4 file.
//!
//! Its libraries are loaded when a recording starts, not with the program: the rest of Plume Snap works on the "N"
//! editions of Windows, which do not have them.

use std::{ffi::c_void, path::Path, sync::OnceLock};
use windows::{
    Win32::{
        Foundation::E_INVALIDARG,
        Media::MediaFoundation::*,
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::{GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR, Result, s, w},
};

type Out = *mut *mut c_void;

struct Api {
    startup: unsafe extern "system" fn(u32, u32) -> HRESULT,
    shutdown: unsafe extern "system" fn() -> HRESULT,
    attributes: unsafe extern "system" fn(Out, u32) -> HRESULT,
    media_type: unsafe extern "system" fn(Out) -> HRESULT,
    sample: unsafe extern "system" fn(Out) -> HRESULT,
    buffer: unsafe extern "system" fn(u32, Out) -> HRESULT,
    manager: unsafe extern "system" fn(*mut u32, Out) -> HRESULT,
    allocator: unsafe extern "system" fn(*const GUID, Out) -> HRESULT,
    writer: unsafe extern "system" fn(PCWSTR, *mut c_void, *mut c_void, Out) -> HRESULT,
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
            writer: f!(rw, "MFCreateSinkWriterFromURL"),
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

fn raw(i: Option<&impl Interface>) -> *mut c_void {
    i.map_or(std::ptr::null_mut(), |i| i.as_raw())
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

pub fn allocator() -> Result<IMFVideoSampleAllocatorEx> {
    let a = need()?;
    unsafe { made(|o| (a.allocator)(&IMFVideoSampleAllocatorEx::IID, o)) }
}

/// A sample whose bytes are written by `fill`.
pub fn sample_of(len: usize, fill: impl FnOnce(&mut [u8])) -> Result<IMFSample> {
    let a = need()?;
    let size = u32::try_from(len).map_err(|_| windows::core::Error::from(E_INVALIDARG))?;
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

pub fn writer(path: &Path, at: &IMFAttributes) -> Result<IMFSinkWriter> {
    let a = need()?;
    let p = HSTRING::from(path);
    unsafe { made(|o| (a.writer)(PCWSTR(p.as_ptr()), std::ptr::null_mut(), raw(Some(at)), o)) }
}

pub fn reader(path: &Path) -> Result<IMFSourceReader> {
    let a = need()?;
    let p = HSTRING::from(path);
    unsafe { made(|o| (a.reader)(PCWSTR(p.as_ptr()), std::ptr::null_mut(), o)) }
}

fn pair(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}

/// How a video is written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Video {
    pub w: u32,
    pub h: u32,
    pub fps: u32,
    pub bits: u32,
}

fn video_type(v: &Video, format: &GUID) -> Result<IMFMediaType> {
    let t = media_type()?;
    unsafe {
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, format)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pair(v.w, v.h))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pair(v.fps, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
    }
    Ok(t)
}

fn bt709(t: &IMFMediaType) -> Result<()> {
    unsafe {
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)
    }
}

/// The pictures as the video processor of the graphics card gives them.
pub fn nv12(v: &Video) -> Result<IMFMediaType> {
    let t = video_type(v, &MFVideoFormat_NV12)?;
    unsafe { t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)? };
    bt709(&t)?;
    Ok(t)
}

/// The pictures as plain pixels, rows from the top.
fn rgb32(v: &Video) -> Result<IMFMediaType> {
    let t = video_type(v, &MFVideoFormat_RGB32)?;
    unsafe {
        t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        t.SetUINT32(&MF_MT_DEFAULT_STRIDE, v.w * 4)?;
    }
    Ok(t)
}

const RATE: u32 = super::mix::RATE as u32;

/// A file being written.
pub struct Sink {
    writer: IMFSinkWriter,
    video: u32,
    audio: Option<u32>,
}

impl Sink {
    /// The file is cut in pieces that each stand on their own ("fragmented" MP4): one that was never finished, because
    /// the PC stopped, can still be read up to its last piece.
    pub fn new(path: &Path, v: &Video, sound: bool, card: Option<&IMFDXGIDeviceManager>) -> Result<Sink> {
        let at = attributes()?;
        unsafe {
            at.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_FMPEG4)?;
            at.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            at.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, card.is_some() as u32)?;
            if let Some(c) = card {
                at.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, c)?;
            }
            let writer = writer(path, &at)?;
            let out = video_type(v, &MFVideoFormat_H264)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, v.bits)?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            // a whole picture every two seconds: a player goes there quickly, and a piece of the file ends there
            out.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, v.fps * 2)?;
            bt709(&out)?;
            let video = writer.AddStream(&out)?;
            let input = if card.is_some() { nv12(v)? } else { rgb32(v)? };
            writer.SetInputMediaType(video, &input, None::<&IMFAttributes>)?;
            let audio = if sound {
                let aac = media_type()?;
                aac.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                aac.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
                let pcm = media_type()?;
                pcm.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                pcm.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
                for t in [&aac, &pcm] {
                    t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
                    t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                    t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                }
                aac.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24_000)?;
                pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
                pcm.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * 4)?;
                let i = writer.AddStream(&aac)?;
                writer.SetInputMediaType(i, &pcm, None::<&IMFAttributes>)?;
                Some(i)
            } else {
                None
            };
            writer.BeginWriting()?;
            Ok(Sink { writer, video, audio })
        }
    }

    pub fn picture(&self, s: &IMFSample, at: i64, long: i64) -> Result<()> {
        unsafe {
            s.SetSampleTime(at)?;
            s.SetSampleDuration(long)?;
            self.writer.WriteSample(self.video, s)
        }
    }

    /// The pictures given that wait for the encoder, in bytes, and whether it has given its first one: it keeps 16 before
    /// that, and Windows counts them as waiting until then. When Windows does not say: 0.
    pub fn waiting(&self) -> (u64, bool) {
        let mut s = MF_SINK_WRITER_STATISTICS { cb: size_of::<MF_SINK_WRITER_STATISTICS>() as u32, ..Default::default() };
        match unsafe { self.writer.GetStatistics(self.video, &mut s) } {
            Ok(()) => (s.dwByteCountQueued as u64, s.qwNumSamplesEncoded > 0),
            Err(_) => (0, false),
        }
    }

    /// Sound whose first frame is the `first`th of the video.
    pub fn sound(&self, first: i64, piece: &[super::mix::Frame]) -> Result<()> {
        let Some(i) = self.audio.filter(|_| !piece.is_empty()) else { return Ok(()) };
        let s = sample_of(piece.len() * 4, |b| {
            for (o, f) in b.as_chunks_mut::<4>().0.iter_mut().zip(piece) {
                let ([a, b], [c, d]) = (f[0].to_le_bytes(), f[1].to_le_bytes());
                *o = [a, b, c, d];
            }
        })?;
        let time = |n: i64| (n as i128 * super::clock::SECOND as i128 / RATE as i128) as i64;
        unsafe {
            s.SetSampleTime(time(first))?;
            s.SetSampleDuration(time(first + piece.len() as i64) - time(first))?;
            self.writer.WriteSample(i, &s)
        }
    }

    /// Ends the file.
    pub fn finish(self) -> Result<()> {
        unsafe { self.writer.Finalize() }
    }
}

/// Writes the pieces of `from` as an ordinary MP4, which every app opens and moves in quickly. Nothing is encoded again:
/// the pictures and the sound are the same bytes. Returns the length (100 ns).
pub fn tidy(from: &Path, to: &Path) -> Result<i64> {
    let r = reader(from)?;
    let at = attributes()?;
    unsafe {
        at.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
        at.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
        let w = writer(to, &at)?;
        r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, true)?;
        let mut streams = vec![];
        while let Ok(t) = r.GetNativeMediaType(streams.len() as u32, 0) {
            r.SetCurrentMediaType(streams.len() as u32, None, &t)?;
            let i = w.AddStream(&t)?;
            w.SetInputMediaType(i, &t, None::<&IMFAttributes>)?;
            streams.push((i, false));
        }
        if streams.is_empty() {
            return Err(MF_E_INVALIDMEDIATYPE.into());
        }
        w.BeginWriting()?;
        let mut long = 0;
        while streams.iter().any(|s| !s.1) {
            let (mut n, mut flags, mut time, mut sample) = (0u32, 0u32, 0i64, None);
            r.ReadSample(MF_SOURCE_READER_ANY_STREAM.0 as u32, 0, Some(&mut n), Some(&mut flags), Some(&mut time), Some(&mut sample))?;
            // (an error and not the end: what is written so far must not pass for the whole)
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err(MF_E_INVALIDMEDIATYPE.into());
            }
            let s = streams.get_mut(n as usize).ok_or(MF_E_INVALIDSTREAMNUMBER)?;
            if let Some(sample) = sample {
                long = long.max(time + sample.GetSampleDuration().unwrap_or(0));
                w.WriteSample(s.0, &sample)?;
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                s.1 = true;
                w.NotifyEndOfSegment(s.0)?;
            }
        }
        w.Finalize()?;
        Ok(long)
    }
}

/// Encodes a video again so that it takes at most `most` bytes. Its size in pixels, its pace and its sound stay.
pub fn lighter(from: &Path, to: &Path, most: u64) -> Result<()> {
    let at = attributes()?;
    let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    let sound = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    unsafe {
        let r = reader(from)?;
        let native = r.GetNativeMediaType(video, 0)?;
        let (size, rate) = (native.GetUINT64(&MF_MT_FRAME_SIZE)?, native.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(pair(30, 1)));
        let fps = ((rate >> 32) / (rate & 0xffff_ffff).max(1)).clamp(5, 60) as u32;
        let long = duration(&r)?.max(super::clock::SECOND);
        let aac = r.GetNativeMediaType(sound, 0).ok();
        let noise = aac.as_ref().and_then(|t| t.GetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND).ok()).unwrap_or(0) as u64;
        let secs = long as f64 / super::clock::SECOND as f64;
        let bits = ((most as f64 / secs - noise as f64) * 8.0).clamp(150_000.0, 20_000_000.0) as u32;
        let v = Video { w: (size >> 32) as u32, h: size as u32, fps, bits };

        at.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
        at.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
        let w = writer(to, &at)?;
        let out = video_type(&v, &MFVideoFormat_H264)?;
        out.SetUINT32(&MF_MT_AVG_BITRATE, v.bits)?;
        out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
        bt709(&out)?;
        let to_video = w.AddStream(&out)?;
        let plain = media_type()?;
        plain.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        plain.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        r.SetCurrentMediaType(video, None, &plain)?;
        w.SetInputMediaType(to_video, &r.GetCurrentMediaType(video)?, None::<&IMFAttributes>)?;
        let to_sound = match &aac {
            Some(t) => {
                r.SetCurrentMediaType(sound, None, t)?;
                let i = w.AddStream(t)?;
                w.SetInputMediaType(i, t, None::<&IMFAttributes>)?;
                Some(i)
            }
            None => None,
        };
        w.BeginWriting()?;
        let mut left: Vec<(u32, u32, bool)> = vec![(video, to_video, false)];
        left.extend(to_sound.map(|i| (sound, i, false)));
        // (the two in turn, by time: the file is read as it is played)
        let mut times = [0i64; 2];
        while let Some(k) = (0..left.len()).filter(|k| !left[*k].2).min_by_key(|k| times[*k]) {
            let (mut flags, mut time, mut sample) = (0u32, 0i64, None);
            r.ReadSample(left[k].0, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample))?;
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err(MF_E_INVALIDMEDIATYPE.into());
            }
            if let Some(s) = sample {
                times[k] = time;
                w.WriteSample(left[k].1, &s)?;
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                left[k].2 = true;
                w.NotifyEndOfSegment(left[k].1)?;
            }
        }
        w.Finalize()
    }
}

/// The length of a file, in 100 ns.
unsafe fn duration(r: &IMFSourceReader) -> Result<i64> {
    let v = unsafe { r.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)? };
    u64::try_from(&v).map(|n| n as i64)
}
