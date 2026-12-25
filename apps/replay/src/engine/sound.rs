//! The sound of a clip: what the PC plays (all of it, or the game alone), and the microphone when it was asked for.
//! One thread for all of them. It wakes five times a second and takes what was kept meanwhile: each piece says when it
//! was heard, so nothing is gained by listening more often (but see [`Near`]).

use super::{
    clock::{self, SECOND},
    mf,
    mp4::{AAC, Sound},
};
use std::{
    mem::ManuallyDrop,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc,
    },
    thread::JoinHandle,
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        Media::{Audio::*, MediaFoundation::*},
        System::{
            Com::{CLSCTX_ALL, CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, STGM_READ, StructuredStorage::PropVariantToStringAlloc},
            Threading::{AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW, SetEvent, WaitForSingleObject},
        },
    },
    core::{GUID, HSTRING, Interface, PWSTR, Result, implement, w},
};

pub const RATE: i64 = 48_000;
pub type Frame = [i16; 2];

/// What the PC plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pc {
    Nothing,
    /// Everything, but not our own "clip saved" sound where Windows can leave it out.
    All,
    /// A program and those it started.
    Program(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Want {
    pub pc: Pc,
    /// The microphone: its name for Windows (empty: the usual one).
    pub mic: Option<String>,
    /// How loud the microphone is in the clip (1: as it is).
    pub mic_gain: f32,
    /// The microphone also on a track of its own, for editors.
    pub apart: bool,
}

/// A sound that was asked for and is not there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deaf {
    Pc,
    Mic,
}

pub fn frames(t: i64) -> i64 {
    (t as i128 * RATE as i128 / SECOND as i128) as i64
}

/// A piece this close to the end of the one before simply follows it: clocks tremble, and a jump is heard as a click.
const NEAR: i64 = RATE / 25;
/// Past that much it still follows, but by one frame more or less, which is not heard: the clock of a device is never
/// quite the PC's, and the difference would grow until it jumps.
const OFF: i64 = RATE / 200;

/// One source on the clip's time: each piece is laid where its time says, silence fills the rest.
#[derive(Default)]
pub struct Lane {
    /// Frames already given away.
    base: i64,
    buf: Vec<Frame>,
    /// Where the next piece is expected.
    next: Option<i64>,
}

impl Lane {
    /// Lays a piece whose first frame belongs at `at` (frames).
    pub fn push(&mut self, at: i64, piece: &[Frame]) {
        let mut longer;
        let (at, piece) = match self.next {
            // (not where the sound is already given away, or its beginning would be lost)
            Some(n) if (n - at).abs() <= NEAR && (n >= self.base || at < self.base) => match piece {
                [short @ .., _] if n - at > OFF => (n, short),
                [.., last] if at - n > OFF => {
                    longer = piece.to_vec();
                    longer.push(*last);
                    (n, &longer[..])
                }
                _ => (n, piece),
            },
            _ => (at, piece),
        };
        self.next = Some(at + piece.len() as i64);
        // (a piece that comes too late for what was already given away loses its beginning)
        let skip = (self.base - at).clamp(0, piece.len() as i64) as usize;
        let from = (at + skip as i64 - self.base).max(0) as usize;
        let piece = &piece[skip..];
        // nothing sensible is far ahead: a wrong clock must not fill the memory
        if piece.is_empty() || from as i64 > RATE * 20 {
            return;
        }
        if self.buf.len() < from + piece.len() {
            self.buf.resize(from + piece.len(), [0; 2]);
        }
        self.buf[from..from + piece.len()].copy_from_slice(piece);
    }

    /// Lays a piece that came without its time: after the one before, or as if it had just been heard (`now`, frames).
    fn follow(&mut self, now: i64, piece: &[Frame]) {
        let at = now - piece.len() as i64;
        self.push(self.next.filter(|n| (n - at).abs() < RATE).unwrap_or(at), piece);
    }

    /// The sound up to frame `until`, silence included, once.
    pub fn take(&mut self, until: i64) -> Vec<Frame> {
        let n = (until - self.base).max(0) as usize;
        let have = n.min(self.buf.len());
        let mut out: Vec<Frame> = self.buf.drain(..have).collect();
        out.resize(n, [0; 2]);
        self.base += n as i64;
        out
    }
}

/// Past the top the sound is pressed, not cut.
fn press(v: f32) -> i16 {
    let v = v / 32768.0;
    let x = if v.abs() <= 0.8 { v } else { v.signum() * (0.8 + 0.2 * ((v.abs() - 0.8) / 0.2).tanh()) };
    (x * 32767.0) as i16
}

/// Lays `b` over `a`.
fn mix(a: &mut [Frame], b: &[Frame]) {
    for (a, b) in a.iter_mut().zip(b) {
        for c in 0..2 {
            if b[c] != 0 {
                a[c] = press(a[c] as f32 + b[c] as f32);
            }
        }
    }
}

/// `gain` times as loud.
fn louder(a: &mut [Frame], gain: f32) {
    for v in a.iter_mut().flatten() {
        *v = press(*v as f32 * gain);
    }
}

/// Windows' AAC encoder.
pub struct Aac {
    mft: IMFTransform,
    sample: IMFSample,
    /// Frames given to it, and packets it gave.
    given: i64,
    out: i64,
}

impl Aac {
    pub fn new(bits: u32) -> Result<Aac> {
        unsafe {
            let mft: IMFTransform = CoCreateInstance(&AACMFTEncoder, None, CLSCTX_INPROC_SERVER)?;
            let aac = mf::media_type()?;
            aac.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            aac.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
            let pcm = mf::media_type()?;
            pcm.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            pcm.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            for t in [&aac, &pcm] {
                t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32)?;
                t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            }
            aac.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bits / 8)?;
            pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
            pcm.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE as u32 * 4)?;
            mft.SetOutputType(0, &aac, 0)?;
            mft.SetInputType(0, &pcm, 0)?;
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            let size = mft.GetOutputStreamInfo(0)?.cbSize.max(8192);
            Ok(Aac { mft, sample: mf::sample_of(size as usize, |_| {})?, given: 0, out: 0 })
        }
    }

    /// Encodes a piece. `f` gets each packet, with the number of its first frame.
    pub fn push(&mut self, piece: &[Frame], mut f: impl FnMut(i64, &[u8])) -> Result<()> {
        if piece.is_empty() {
            return Ok(());
        }
        let s = mf::sample_of(piece.len() * 4, |b| {
            for (o, f) in b.as_chunks_mut::<4>().0.iter_mut().zip(piece) {
                let ([a, b], [c, d]) = (f[0].to_le_bytes(), f[1].to_le_bytes());
                *o = [a, b, c, d];
            }
        })?;
        let time = |n: i64| (n as i128 * SECOND as i128 / RATE as i128) as i64;
        unsafe {
            s.SetSampleTime(time(self.given))?;
            s.SetSampleDuration((time(self.given + piece.len() as i64) - time(self.given)).max(1))?;
            self.given += piece.len() as i64;
            self.mft.ProcessInput(0, &s, 0)?;
            loop {
                let mut b = [MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: ManuallyDrop::new(Some(self.sample.clone())),
                    dwStatus: 0,
                    pEvents: ManuallyDrop::new(None),
                }];
                let mut status = 0;
                let r = self.mft.ProcessOutput(0, &mut b, &mut status);
                drop(ManuallyDrop::take(&mut b[0].pSample));
                drop(ManuallyDrop::take(&mut b[0].pEvents));
                match r {
                    Ok(()) => {
                        let at = self.out * AAC;
                        self.out += 1;
                        mf::bytes_of(&self.sample, |d| f(at, d))?;
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                    Err(e) => return Err(e),
                }
            }
        }
    }
}

/// How late Windows' AAC encoder is: the first sound given comes out that many frames later (measured: not at all, it
/// keeps its first packet for itself).
pub const DELAY: i64 = 0;

/// A device, or a program, being listened to.
struct Ear {
    what: What,
    open: Option<Open>,
    lane: Lane,
    /// When to try again a device that went away.
    again: i64,
    /// When to see whether the usual device is still the one listened to.
    look: i64,
    /// The highest sound since it was last asked (for the meter).
    peak: i16,
    /// Since when it does not answer (0: it does; `i64::MAX`: this was told).
    gone: i64,
}

#[derive(Clone, Debug, PartialEq)]
enum What {
    Pc(Pc),
    Mic(String),
    #[cfg(any(test, feature = "test-hook"))]
    Tone(f64, i64),
}

enum Open {
    Device(Device),
    /// And which device the PC used then.
    Program(Near, String),
}

/// The speakers a sound was mixed for, in Windows' order, and what is made of them for two.
struct Speakers {
    mask: u32,
    /// What each gives to the left and to the right.
    share: Vec<[f32; 2]>,
    out: Vec<Frame>,
}

impl Speakers {
    const TWO: u32 = 0x3;

    fn new(mask: u32) -> Speakers {
        const SIDE: f32 = std::f32::consts::FRAC_1_SQRT_2;
        // front left, front right, front centre, low, back left, back right, left and right of the centre, back centre,
        // side left, side right (what is above the head: on both sides)
        let of = |bit: u32| match bit {
            0 => [1.0, 0.0],
            1 => [0.0, 1.0],
            4 | 6 | 9 => [SIDE, 0.0],
            5 | 7 | 10 => [0.0, SIDE],
            8 => [0.5, 0.5],
            _ => [SIDE, SIDE],
        };
        Speakers { mask, share: (0..32).filter(|b| mask >> b & 1 == 1).map(of).collect(), out: vec![] }
    }

    /// Those of a device: Windows makes two channels of eight by dividing all by four, and a clip from a PC with a
    /// "7.1" headset would hardly be heard. So all are asked for, and put together here.
    fn of(client: &IAudioClient) -> Speakers {
        let mut mask = 0;
        unsafe {
            if let Ok(f) = client.GetMixFormat() {
                // SAFETY: Windows' own description; the longer form is there when it says so
                if (*f).nChannels > 2 && (*f).wFormatTag == 0xFFFE && (*f).cbSize >= 22 {
                    mask = (*(f as *const WAVEFORMATEXTENSIBLE)).dwChannelMask;
                    if mask.count_ones() != (*f).nChannels as u32 {
                        mask = 0;
                    }
                }
                CoTaskMemFree(Some(f as _));
            }
        }
        Speakers::new(if mask == 0 { Speakers::TWO } else { mask })
    }

    fn format(&self) -> WAVEFORMATEXTENSIBLE {
        let n = self.share.len() as u16;
        WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: 0xFFFE, // the longer form: which speakers
                nChannels: n,
                nSamplesPerSec: RATE as u32,
                nAvgBytesPerSec: RATE as u32 * n as u32 * 2,
                nBlockAlign: n * 2,
                wBitsPerSample: 16,
                cbSize: 22,
            },
            Samples: WAVEFORMATEXTENSIBLE_0 { wValidBitsPerSample: 16 },
            dwChannelMask: self.mask,
            SubFormat: KSDATAFORMAT_SUBTYPE_PCM,
        }
    }

    /// Two channels from all of them; the sum may be too loud: pressed, not cut.
    fn mix(&mut self, all: &[i16]) -> &[Frame] {
        self.out.clear();
        self.out.extend(all.chunks_exact(self.share.len()).map(|f| {
            let (l, r) = f.iter().zip(&self.share).fold((0.0, 0.0), |s, (v, k)| (s.0 + *v as f32 * k[0], s.1 + *v as f32 * k[1]));
            [press(l), press(r)]
        }));
        &self.out
    }
}

/// "Plain numbers", in the longer form of a format.
const KSDATAFORMAT_SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);

/// Windows keeps what a device hears until the next visit (two seconds of it).
struct Device {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    speakers: Speakers,
    /// The usual device was opened: what is played (`true`) or the microphone, and which one it was. Windows does not
    /// say when the person chooses another one, and this one would go on without a sound.
    usual: Option<(bool, String)>,
}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

/// The sound of a program, or of all but one. Windows keeps three hundredths of a second of it, whatever is asked for:
/// with a visit every fifth of a second, five sixths of the sound were lost. A thread of its own takes each piece as
/// soon as it is there, and does nothing else.
struct Near {
    kept: Arc<Mutex<Pieces>>,
    bell: Arc<Bell>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// Given in exchange for what is taken: nothing is allocated once it runs.
    spare: Pieces,
}

/// Pieces of sound that wait for a visit.
#[derive(Default)]
struct Pieces {
    /// When each was heard, and how long it is.
    list: Vec<(i64, usize)>,
    frames: Vec<Frame>,
    /// Windows gives no more: it has to be opened again.
    over: bool,
}

impl Pieces {
    fn push(&mut self, at: i64, piece: &[Frame]) {
        // (nobody came for ten seconds: the PC has other worries)
        if self.frames.len() > RATE as usize * 10 {
            self.list.clear();
            self.frames.clear();
        }
        self.list.push((at, piece.len()));
        self.frames.extend_from_slice(piece);
    }
}

/// Rung by Windows at each piece, and by us at the end.
struct Bell(HANDLE);

// SAFETY: an event may be used from any thread
unsafe impl Send for Bell {}
unsafe impl Sync for Bell {}

impl Drop for Bell {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn hold(p: &Mutex<Pieces>) -> MutexGuard<'_, Pieces> {
    p.lock().unwrap_or_else(|e| e.into_inner())
}

impl Near {
    /// `with`: this program and those it started; else all the others.
    fn open(pid: u32, with: bool, mut speakers: Speakers) -> Result<Near> {
        let bell = Arc::new(Bell(unsafe { CreateEventW(None, false, false, None)? }));
        let (kept, stop) = (Arc::new(Mutex::new(Pieces::default())), Arc::new(AtomicBool::new(false)));
        let (tell, told) = mpsc::channel();
        let (b, k, s) = (bell.clone(), kept.clone(), stop.clone());
        let listen = move || {
            super::init_thread();
            super::quietly();
            let begin = || -> Result<(IAudioClient, IAudioCaptureClient)> {
                let client = program(pid, with)?;
                let flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK | CONVERT;
                unsafe {
                    client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, &speakers.format().Format, None)?;
                    client.SetEventHandle(b.0)?;
                    let capture = client.GetService()?;
                    client.Start()?;
                    Ok((client, capture))
                }
            };
            let (client, capture) = match begin() {
                Ok(o) => o,
                Err(e) => {
                    let _ = tell.send(Err(e));
                    return;
                }
            };
            let _ = tell.send(Ok(()));
            // (served before a game that takes the whole processor, as Windows does for whoever plays sound)
            let first = unsafe { AvSetMmThreadCharacteristicsW(w!("Audio"), &mut 0) };
            let mut r = Ok(());
            while r.is_ok() && !s.load(Relaxed) {
                r = unsafe {
                    WaitForSingleObject(b.0, 1000);
                    drain(&capture, &mut speakers, |t, piece| {
                        let at = t.unwrap_or_else(|| clock::now() - piece.len() as i64 * SECOND / RATE);
                        hold(&k).push(at, piece)
                    })
                };
            }
            hold(&k).over = true;
            unsafe {
                let _ = client.Stop();
                if let Ok(h) = first {
                    let _ = AvRevertMmThreadCharacteristics(h);
                }
            }
        };
        let thread = std::thread::Builder::new().name("heard".into()).spawn(listen).map_err(|_| windows::core::Error::empty())?;
        told.recv().unwrap_or_else(|_| Err(windows::core::Error::empty()))?;
        Ok(Near { kept, bell, stop, thread: Some(thread), spare: Pieces::default() })
    }

    /// What was heard since the last time.
    fn take(&mut self, mut f: impl FnMut(Option<i64>, &[Frame])) -> Result<()> {
        let p = &mut self.spare;
        std::mem::swap(&mut *hold(&self.kept), p);
        let mut from = 0;
        for (at, n) in p.list.drain(..) {
            f(Some(at), &p.frames[from..from + n]);
            from += n;
        }
        p.frames.clear();
        if std::mem::take(&mut p.over) { Err(windows::core::Error::empty()) } else { Ok(()) }
    }
}

impl Drop for Near {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        unsafe {
            let _ = SetEvent(self.bell.0);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

pub fn devices() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn usual(all: &IMMDeviceEnumerator, render: bool) -> Result<IMMDevice> {
    unsafe { all.GetDefaultAudioEndpoint(if render { eRender } else { eCapture }, eConsole) }
}

fn taken(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

fn id_of(d: &IMMDevice) -> String {
    unsafe { d.GetId() }.map(taken).unwrap_or_default()
}

/// A microphone of the PC.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mic {
    /// For Windows (`Want::mic`).
    pub id: String,
    pub name: String,
    /// The one Windows uses when nothing is chosen.
    pub usual: bool,
    /// Of a Bluetooth headset: as long as it is listened to, everything heard in the headset sounds like a telephone.
    pub bluetooth: bool,
}

/// What Windows says of a device: 14 is its name ("Microphone (USB Audio)"), 24 what it hangs on ("USB", "BTHHFENUM",
/// "ROOT" when it is only a program).
fn told(d: &IMMDevice, pid: u32) -> String {
    const OF: GUID = GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0);
    let key = windows::Win32::Foundation::PROPERTYKEY { fmtid: OF, pid };
    unsafe { d.OpenPropertyStore(STGM_READ).and_then(|s| s.GetValue(&key)).and_then(|v| PropVariantToStringAlloc(&v)) }.map(taken).unwrap_or_default()
}

/// The microphones that are plugged in, the usual one first. It asks Windows' sound service: for a worker thread.
pub fn mics() -> Vec<Mic> {
    let list = || -> Result<Vec<Mic>> {
        let all = devices()?;
        let first = usual(&all, false).map(|d| id_of(&d)).unwrap_or_default();
        let found = unsafe { all.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)? };
        let mut out = vec![];
        for i in 0..unsafe { found.GetCount()? } {
            let Ok(d) = (unsafe { found.Item(i) }) else { continue };
            let id = id_of(&d);
            if !id.is_empty() {
                out.push(Mic { usual: id == first, name: told(&d, 14), bluetooth: told(&d, 24).to_uppercase().starts_with("BTH"), id });
            }
        }
        out.sort_by_key(|m| (!m.usual, m.name.to_lowercase()));
        Ok(out)
    };
    super::init_thread();
    list().unwrap_or_default()
}

/// The PC has a device that is only a program (the mixers of Voicemeeter, SteelSeries, Elgato): it plays again, on the
/// real one, what the others play on it. Everything taken together would then be heard twice.
pub fn mixer(all: &IMMDeviceEnumerator) -> bool {
    let list = || -> Result<bool> {
        let found = unsafe { all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)? };
        Ok((0..unsafe { found.GetCount()? }).filter_map(|i| unsafe { found.Item(i) }.ok()).any(|d| told(&d, 24).eq_ignore_ascii_case("ROOT")))
    };
    list().unwrap_or(false)
}

/// Windows brings any sound to the form we want.
const CONVERT: u32 = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;

/// Windows can listen to one program, or to all but one, without the defect that makes it crackle after a while
/// (repaired in Windows 11 24H2, never in Windows 10).
pub fn programs_apart() -> bool {
    #[cfg(any(test, feature = "test-hook"))]
    if std::env::var_os("PLUME_REPLAY_OLD_SOUND").is_some() {
        return false;
    }
    super::build() >= 26100
}

/// It holds the event: Windows may answer after we stopped waiting.
#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done(Arc<Bell>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(&self, _: windows::core::Ref<'_, IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        unsafe { SetEvent(self.0.0) }
    }
}

/// The sound of a program and those it started (`with`), or of all the others.
fn program(pid: u32, with: bool) -> Result<IAudioClient> {
    use windows::Win32::System::{
        Com::{BLOB, StructuredStorage::*},
        Variant::VT_BLOB,
    };
    let mut p = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: pid,
                ProcessLoopbackMode: if with { PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE } else { PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE },
            },
        },
    };
    unsafe {
        // (never cleared: Windows would free memory that is not its own)
        let var = ManuallyDrop::new(PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_BLOB,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: PROPVARIANT_0_0_0 { blob: BLOB { cbSize: size_of_val(&p) as u32, pBlobData: &mut p as *mut _ as *mut u8 } },
                }),
            },
        });
        let bell = Arc::new(Bell(CreateEventW(None, false, false, None)?));
        let done: IActivateAudioInterfaceCompletionHandler = Done(bell.clone()).into();
        let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*var), &done)?;
        WaitForSingleObject(bell.0, 3000);
        let (mut hr, mut got) = (windows::core::HRESULT(0), None);
        op.GetActivateResult(&mut hr, &mut got)?;
        hr.ok()?;
        got.ok_or_else(windows::core::Error::empty)?.cast::<IAudioClient>()
    }
}

fn open(what: &What) -> Result<Option<Open>> {
    let own = std::process::id();
    let kept = 20_000_000; // two seconds wait in Windows between two visits
    let mut which = None;
    // (what the PC plays goes through its usual device, whoever is listened to)
    let near = |pid: u32, with: bool| -> Result<Option<Open>> {
        let d = usual(&devices()?, true)?;
        let speakers = Speakers::of(&unsafe { d.Activate(CLSCTX_ALL, None) }?);
        Ok(Some(Open::Program(Near::open(pid, with, speakers)?, id_of(&d))))
    };
    let mut device = |render: bool, name: &str| -> Result<IAudioClient> {
        unsafe {
            let all = devices()?;
            let named = if name.is_empty() { None } else { all.GetDevice(&HSTRING::from(name)).ok() };
            // (a device that is not plugged in: the usual one)
            let d = match named.filter(|d| d.GetState().is_ok_and(|s| s == DEVICE_STATE_ACTIVE)) {
                Some(d) => d,
                None => {
                    let d = usual(&all, render)?;
                    which = Some((render, id_of(&d)));
                    d
                }
            };
            d.Activate(CLSCTX_ALL, None)
        }
    };
    let (client, flags) = match what {
        What::Pc(Pc::Nothing) => return Ok(None),
        What::Pc(Pc::All) => {
            let apart = programs_apart() && !devices().is_ok_and(|all| mixer(&all));
            if apart && let Ok(o) = near(own, false) {
                return Ok(o);
            }
            (device(true, "")?, AUDCLNT_STREAMFLAGS_LOOPBACK | CONVERT)
        }
        // (when Windows refuses, nothing: the rest of what the PC plays was not wanted)
        What::Pc(Pc::Program(pid)) => return near(*pid, true),
        What::Mic(name) => (device(false, name)?, CONVERT),
        #[cfg(any(test, feature = "test-hook"))]
        What::Tone(..) => return Ok(None),
    };
    let speakers = if matches!(what, What::Pc(_)) { Speakers::of(&client) } else { Speakers::new(Speakers::TWO) };
    unsafe {
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, kept, 0, &speakers.format().Format, None)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        Ok(Some(Open::Device(Device { client, capture, speakers, usual: which })))
    }
}

impl Ear {
    fn new(what: What) -> Ear {
        Ear { what, open: None, lane: Lane::default(), again: 0, look: 0, peak: 0, gone: 0 }
    }

    /// Takes what was heard since the last visit. `zero`: the time of frame 0.
    fn visit(&mut self, zero: i64) -> Result<()> {
        let r = self.listen(zero);
        let there = self.open.is_some();
        #[cfg(any(test, feature = "test-hook"))]
        let there = there || matches!(self.what, What::Tone(..)) && r.is_ok();
        self.gone = match self.gone {
            _ if there => 0,
            0 => clock::now(),
            since => since,
        };
        r
    }

    fn listen(&mut self, zero: i64) -> Result<()> {
        #[cfg(any(test, feature = "test-hook"))]
        if let What::Tone(hz, given) = &mut self.what {
            if dumb(*hz == VOICE) {
                return Err(windows::Win32::Foundation::E_FAIL.into());
            }
            // the sound of the tests: nothing is played nor listened to
            let until = frames(clock::now() - zero) - RATE / 50;
            // (a beep of a hundredth of a second at each second of the PC's clock, or a tone)
            let beep = std::env::var_os("PLUME_REPLAY_FLASH").is_some();
            let piece: Vec<Frame> = (*given..until)
                .map(|i| {
                    let loud = !beep || (zero + i * SECOND / RATE).rem_euclid(SECOND) < SECOND / 100;
                    let v = if loud { ((i as f64 * *hz * std::f64::consts::TAU / RATE as f64).sin() * 6000.0) as i16 } else { 0 };
                    [v, v]
                })
                .collect();
            self.lane.push(*given, &piece);
            *given = until.max(*given);
            return Ok(());
        }
        let now = clock::now();
        if self.open.is_none() {
            if now < self.again {
                return Ok(());
            }
            self.again = now + SECOND;
            self.open = open(&self.what)?;
            self.look = now + LOOK;
        }
        let hear = |t: Option<i64>, piece: &[Frame]| {
            self.peak = piece.iter().flatten().fold(self.peak, |m, v| m.max(v.saturating_abs()));
            match t {
                Some(t) => self.lane.push(frames(t - zero), piece),
                None => self.lane.follow(frames(clock::now() - zero), piece),
            }
        };
        let r = match &mut self.open {
            Some(Open::Device(d)) => unsafe { drain(&d.capture, &mut d.speakers, hear) },
            Some(Open::Program(n, _)) => n.take(hear),
            None => return Ok(()),
        };
        if r.is_err() {
            // the device went away (headphones unplugged): the next usual one
            self.open = None;
            self.again = now + SECOND / 2;
        } else if now > self.look {
            // another device was chosen in Windows, or the microphone the person chose is plugged in at last
            self.look = now + LOOK;
            let named = if let What::Mic(name) = &self.what { name.as_str() } else { "" };
            let better = |render: bool, was: &str| -> Result<bool> {
                let all = devices()?;
                let back = || unsafe { all.GetDevice(&HSTRING::from(named)).and_then(|d| d.GetState()) }.is_ok_and(|s| s == DEVICE_STATE_ACTIVE);
                Ok(!named.is_empty() && back() || id_of(&usual(&all, render)?) != was)
            };
            let other = match &self.open {
                Some(Open::Device(d)) => d.usual.as_ref().is_some_and(|(render, was)| better(*render, was).unwrap_or(false)),
                // (it may not have the same speakers)
                Some(Open::Program(_, was)) => better(true, was).unwrap_or(false),
                None => false,
            };
            if other {
                self.open = None;
                self.again = 0;
            }
        }
        Ok(())
    }
}

/// Between two looks at which device is the usual one.
const LOOK: i64 = 5 * SECOND;

/// The tests' microphone.
#[cfg(any(test, feature = "test-hook"))]
const VOICE: f64 = 660.0;

/// Tests: the microphone (or the sound of the PC) does not answer now. `<from>-<until>`, in seconds since a sound was first asked
/// for ("0-": it never does).
#[cfg(any(test, feature = "test-hook"))]
fn dumb(mic: bool) -> bool {
    static FIRST: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    let Ok(v) = std::env::var(if mic { "PLUME_REPLAY_DUMB" } else { "PLUME_REPLAY_DUMB_PC" }) else { return false };
    let since = (clock::now() - FIRST.get_or_init(clock::now)) / SECOND;
    let (from, until) = v.split_once('-').unwrap_or((&v, ""));
    since >= from.parse().unwrap_or(0) && since < until.parse().unwrap_or(i64::MAX)
}

/// What Windows kept since the last time: each piece and when it was heard, when that is known.
unsafe fn drain(capture: &IAudioCaptureClient, speakers: &mut Speakers, mut f: impl FnMut(Option<i64>, &[Frame])) -> Result<()> {
    unsafe {
        while capture.GetNextPacketSize()? > 0 {
            let (mut p, mut n, mut flags, mut t) = (std::ptr::null_mut(), 0u32, 0u32, 0u64);
            capture.GetBuffer(&mut p, &mut n, &mut flags, None, Some(&mut t))?;
            let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
            let wrong = flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0;
            let at = (!wrong && t != 0).then_some(t as i64);
            let each = speakers.share.len();
            // SAFETY: `n` frames of the format asked for (a 16-bit value for each speaker), ours until ReleaseBuffer
            if silent || p.is_null() {
                f(at, &vec![[0; 2]; n as usize]);
            } else if each == 2 {
                f(at, std::slice::from_raw_parts(p as *const Frame, n as usize));
            } else {
                f(at, speakers.mix(std::slice::from_raw_parts(p as *const i16, n as usize * each)));
            }
            capture.ReleaseBuffer(n)?;
        }
        Ok(())
    }
}

/// All the sounds of a clip, from what is heard to the packets of its tracks.
pub struct Sounds {
    /// The time of frame 0.
    zero: i64,
    ears: Vec<Ear>,
    /// How loud the microphone is, and which ear it is.
    gain: f32,
    mic: usize,
    /// One encoder per track: everything together, then the microphone apart.
    tracks: Vec<(u8, Aac)>,
    pub about: Vec<Sound>,
}

/// Sound given to the encoder is this late: a piece of it may still be on its way.
const LATE: i64 = SECOND / 10;

const BITS: u32 = 160_000;

impl Sounds {
    /// Opens what was asked. What is missing is told, the rest goes on.
    pub fn open(w: &Want, zero: i64, names: [&str; 2]) -> (Option<Sounds>, Vec<Deaf>) {
        let mut ears = vec![];
        let mut deaf = vec![];
        // (a program of the tests never listens to the PC nor to its microphone: only to one program, if it is named)
        #[cfg(any(test, feature = "test-hook"))]
        let made_up = cfg!(test) || !matches!(w.pc, Pc::Program(p) if std::env::var("PLUME_REPLAY_LISTEN").is_ok_and(|n| n == p.to_string()));
        #[cfg(not(any(test, feature = "test-hook")))]
        let made_up = false;
        let mut add = |what: What, missing: Deaf| {
            let mut e = Ear::new(what);
            if e.visit(zero).is_err() {
                deaf.push(missing);
                e.gone = i64::MAX;
            }
            ears.push(e);
        };
        if w.pc != Pc::Nothing {
            #[cfg(any(test, feature = "test-hook"))]
            let real = if made_up { What::Tone(440.0, 0) } else { What::Pc(w.pc) };
            #[cfg(not(any(test, feature = "test-hook")))]
            let real = What::Pc(w.pc);
            add(real, Deaf::Pc);
        }
        if let Some(m) = &w.mic {
            #[cfg(any(test, feature = "test-hook"))]
            let real = if cfg!(any(test, feature = "test-hook")) { What::Tone(VOICE, 0) } else { What::Mic(m.clone()) };
            #[cfg(not(any(test, feature = "test-hook")))]
            let real = What::Mic(m.clone());
            add(real, Deaf::Mic);
        }
        let _ = made_up;
        if ears.is_empty() {
            return (None, deaf);
        }
        let mut tracks = vec![];
        let mut about = vec![];
        let two = ears.len() == 2;
        for (n, name) in names.iter().enumerate().take(if w.apart && two { 2 } else { 1 }) {
            match Aac::new(BITS) {
                Ok(a) => {
                    tracks.push((n as u8, a));
                    about.push(Sound { track: n as u8, name: name.to_string(), bits: BITS });
                }
                Err(_) => {
                    deaf.push(Deaf::Pc);
                    return (None, deaf);
                }
            }
        }
        (Some(Sounds { zero, ears, gain: w.mic_gain, mic: (w.pc != Pc::Nothing) as usize, tracks, about }), deaf)
    }

    /// Takes what was heard, up to a tenth of a second ago, and gives its packets: track, time, bytes.
    pub fn visit(&mut self, mut f: impl FnMut(u8, i64, &[u8])) -> Result<()> {
        // (before the visits: a device may take long to open, and what the others hear meanwhile is for the next time)
        let until = frames(clock::now() - LATE - self.zero);
        for e in &mut self.ears {
            let _ = e.visit(self.zero);
        }
        let mut heard: Vec<Vec<Frame>> = self.ears.iter_mut().map(|e| e.lane.take(until)).collect();
        let zero = self.zero;
        let time = |n: i64| zero + (n as i128 * SECOND as i128 / RATE as i128) as i64;
        if self.gain != 1.0
            && let Some(mic) = heard.get_mut(self.mic)
        {
            louder(mic, self.gain);
        }
        if let Some((n, a)) = self.tracks.get_mut(1)
            && let Some(mic) = heard.get(1)
        {
            a.push(mic, |at, d| f(*n, time(at), d))?;
        }
        if heard.len() == 2 {
            let mic = heard.pop().unwrap_or_default();
            mix(&mut heard[0], &mic);
        }
        if let (Some((n, a)), Some(all)) = (self.tracks.first_mut(), heard.first()) {
            a.push(all, |at, d| f(*n, time(at), d))?;
        }
        Ok(())
    }

    /// The highest sound of each source since the last time (0 to 1). One that answers is never quite at 0: it is there, even
    /// when nobody speaks.
    pub fn peaks(&mut self) -> Vec<f32> {
        let peak = |e: &mut Ear| (std::mem::take(&mut e.peak) as f32 / i16::MAX as f32).max(if e.gone == 0 { 0.0015 } else { 0.0 });
        self.ears.iter_mut().map(peak).collect()
    }

    /// What went away and has not come back for two seconds (a headset with an empty battery), each time told once.
    pub fn lost(&mut self) -> Vec<Deaf> {
        let (now, mic) = (clock::now(), self.mic);
        let lost = self.ears.iter_mut().enumerate().filter(|(_, e)| e.gone != 0 && now - e.gone > 2 * SECOND);
        lost.map(|(n, e)| {
            e.gone = i64::MAX;
            if n == mic { Deaf::Mic } else { Deaf::Pc }
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_fills_the_holes() {
        let mut l = Lane::default();
        for (i, off) in [0i64, 90, -60, 200].iter().enumerate() {
            l.push(i as i64 * 480 + off, &[[7, 7]; 480]);
        }
        assert!(l.take(1920).iter().all(|f| *f == [7, 7]), "a trembling clock leaves no hole");
        // a real hole stays one
        l.push(9600, &[[7, 7]; 480]);
        let out = l.take(10_080);
        assert_eq!((out.len(), out[0], out[out.len() - 1]), (8160, [0, 0], [7, 7]));
        // too late: its beginning is lost
        l.push(9900, &[[9, 9]; 480]);
        let out = l.take(10_560);
        assert_eq!((out.len(), out[0]), (480, [9, 9]));
        // a wrong clock
        l.push(RATE * 3600, &[[1, 1]; 10]);
        assert_eq!(l.take(10_600).len(), 40);
    }

    /// A device whose clock is not quite the PC's: never a hole, never a jump, and its sound stays at its place.
    #[test]
    fn a_device_that_runs_slow_or_fast() {
        for ppm in [-300i64, -40, 0, 60, 900] {
            let mut l = Lane::default();
            let mut heard = vec![];
            // two minutes, by pieces of 10 ms; the device counts 480 frames in a little more or less than that
            for i in 0..12_000i64 {
                l.push(i * 480 + i * 480 * ppm / 1_000_000, &[[7, 7]; 480]);
                if i % 20 == 19 {
                    heard.extend(l.take((i - 10) * 480));
                }
            }
            assert!(heard.iter().all(|f| *f == [7, 7]), "{ppm}: no hole");
            let end = 12_000 * 480 + 12_000 * 480 * ppm / 1_000_000;
            assert!((l.next.unwrap() - end).abs() <= OFF + 480, "{ppm}: {} for {end}", l.next.unwrap());
        }
    }

    #[test]
    fn pieces_without_a_time_follow_each_other() {
        let mut l = Lane::default();
        // twenty pieces read at once, 200 ms after the start
        (0..20).for_each(|_| l.follow(9600, &[[7, 7]; 480]));
        assert_eq!(l.next, Some(9120 + 20 * 480));
        assert!(l.take(9600)[9120..].iter().all(|f| *f == [7, 7]));
        // nothing for a minute, then sound again: at its place, not after the last one
        l.follow(60 * RATE, &[[7, 7]; 480]);
        assert_eq!(l.next, Some(60 * RATE));
    }

    /// How much is heard of all the PC plays (or of one program, PLUME_REPLAY_LISTEN; or the usual device whole,
    /// PLUME_REPLAY_OLD_SOUND), and when: what is in it is never looked at.
    #[test]
    #[ignore = "opens the sound device"]
    fn the_whole_pc_answers() {
        super::super::init_thread();
        let what = std::env::var("PLUME_REPLAY_LISTEN").ok().and_then(|p| p.parse().ok()).map_or(Pc::All, Pc::Program);
        let t0 = clock::now();
        let mut o = open(&What::Pc(what)).unwrap().unwrap();
        println!("{what:?} open in {:.0} ms, alone {}", (clock::now() - t0) as f64 / 1e4, matches!(o, Open::Program(..)));
        let t0 = clock::now();
        let (mut first, mut all, mut top) = (None, 0i64, 0i16);
        for _ in 0..25 {
            std::thread::sleep(std::time::Duration::from_millis(200));
            let (mut packets, mut count, mut timeless, mut last, mut worst) = (0, 0, 0, None, 0f64);
            let hear = |t: Option<i64>, piece: &[Frame]| {
                let at = t.unwrap_or(0);
                let first = *first.get_or_insert(at);
                // (where the stamp puts it, against the number of frames before it)
                let off = ((at - first) - all * SECOND / RATE) as f64 / 1e4;
                worst = if off.abs() > worst.abs() { off } else { worst };
                (last, packets, count, timeless) =
                    (Some(at + piece.len() as i64 * SECOND / RATE), packets + 1, count + piece.len(), timeless + t.is_none() as u32);
                all += piece.len() as i64;
                // (only of a program that was made for the test)
                if what != Pc::All {
                    top = piece.iter().flatten().fold(top, |m, v| m.max(v.saturating_abs()));
                }
            };
            match &mut o {
                Open::Device(d) => unsafe { drain(&d.capture, &mut d.speakers, hear) }.unwrap(),
                Open::Program(n, _) => n.take(hear).unwrap(),
            }
            let now = clock::now();
            let ago = last.map_or(f64::NAN, |l| (now - l) as f64 / 1e4);
            println!(
                "{:.2} s: {packets} pieces, {count} frames, {timeless} without a time; the last ended {ago:.1} ms ago; at most {worst:.2} ms from where the count puts them",
                (now - t0) as f64 / 1e7
            );
        }
        println!("{:.0} frames a second, the loudest {top}", all as f64 * 1e7 / (clock::now() - t0) as f64);
    }

    #[test]
    fn many_speakers_make_two() {
        // 7.1: a stereo sound is on the first two, and keeps its level
        let mut s = Speakers::new(0x63F);
        assert_eq!({ s.format().Format.nChannels }, 8);
        let one = |s: &mut Speakers, f: [i16; 8]| s.mix(&f)[0];
        let near = |a: Frame, b: Frame| assert!((a[0] - b[0]).abs() <= 1 && (a[1] - b[1]).abs() <= 1, "{a:?} {b:?}");
        near(one(&mut s, [1000, -2000, 0, 0, 0, 0, 0, 0]), [1000, -2000]);
        near(one(&mut s, [0, 0, 1000, 0, 0, 0, 0, 0]), [707, 707]);
        near(one(&mut s, [0, 0, 0, 0, 1000, 0, 0, 0]), [707, 0]);
        near(one(&mut s, [0, 0, 0, 0, 0, 0, 0, 1000]), [0, 707]);
        // everything at once: loud, not broken
        let all = one(&mut s, [30_000; 8]);
        assert!(all[0] > 32_000 && all[1] > 32_000, "{all:?}");
        assert_eq!(Speakers::new(Speakers::TWO).share, [[1.0, 0.0], [0.0, 1.0]]);
    }

    #[test]
    fn two_sounds_do_not_go_over_the_top() {
        let mut a = [[30_000, -100], [1000, 0]];
        mix(&mut a, &[[30_000, 50], [500, 0]]);
        assert!(a[0][0] > 30_000 && a[0][1] == -49 || a[0][1] == -50, "{a:?}");
        assert!((1498..=1501).contains(&a[1][0]), "{a:?}");
        let mut b = [[1000, -30_000]];
        louder(&mut b, 2.0);
        assert!((1998..=2001).contains(&b[0][0]) && b[0][1] < -30_000, "{b:?}");
    }
}
