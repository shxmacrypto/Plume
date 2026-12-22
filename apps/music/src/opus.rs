//! Opus (.opus, and Opus in .ogg): the file is read by Symphonia, its sound decoded by Windows' own Opus decoder (a
//! Media Foundation transform, part of Windows 10 and 11). Symphonia has no Opus decoder of its own, so this one is
//! added to its list.

use std::sync::{LazyLock, Once};
use symphonia::core::{
    audio::{AsAudioBufferRef, AudioBuffer, AudioBufferRef, Channels, Signal, SignalSpec},
    codecs::{CODEC_TYPE_OPUS, CodecDescriptor, CodecParameters, CodecRegistry, Decoder, DecoderOptions, FinalizeResult},
    errors::{Error, Result},
    formats::Packet,
};
use windows::Win32::{
    Foundation::REGDB_E_CLASSNOTREG,
    Media::MediaFoundation::*,
    System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
};

/// Every sound Plume Music reads: Symphonia's decoders and this one.
pub fn codecs() -> &'static CodecRegistry {
    static ALL: LazyLock<CodecRegistry> = LazyLock::new(|| {
        let mut r = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut r);
        r.register_all::<Opus>();
        r
    });
    &ALL
}

/// Opus always decodes at this rate, and a packet holds 120 ms at most.
const RATE: u32 = 48_000;
const MOST: usize = 5760;
/// "OpusHead": the smallest header.
const HEAD: usize = 19;

/// Frames at the start of an Opus file that are not its sound (the decoder settles): its times count them. 0 for any
/// other kind.
pub fn lead(p: &CodecParameters) -> u64 {
    let head = p.extra_data.as_deref().filter(|h| p.codec == CODEC_TYPE_OPUS && h.len() >= HEAD);
    head.map_or(0, |h| u16::from_le_bytes([h[10], h[11]]) as u64)
}

/// The error when Windows has no Opus decoder.
pub const MISSING: &str = "no Opus decoder";

pub struct Opus {
    params: CodecParameters,
    t: IMFTransform,
    channels: usize,
    /// The gain the file asks for (its header), as a factor.
    gain: f32,
    /// Bytes an output needs at least.
    size: u32,
    buf: AudioBuffer<f32>,
}

// SAFETY: a decoder belongs to the thread of its song (Symphonia asks for these two of every decoder); the transform is
// made in the multithreaded apartment, where any thread may call it, and `&self` never calls it.
unsafe impl Send for Opus {}
unsafe impl Sync for Opus {}

fn mf(e: windows::core::Error) -> Error {
    Error::IoError(std::io::Error::other(format!("Windows' Opus decoder: {e}")))
}

fn mask(n: usize) -> Channels {
    match n {
        1 => Channels::FRONT_LEFT,
        n => Channels::from_bits((1u32 << n.min(8)) - 1).unwrap_or(Channels::FRONT_LEFT | Channels::FRONT_RIGHT),
    }
}

impl Opus {
    fn open(params: &CodecParameters) -> windows::core::Result<Opus> {
        static STARTUP: Once = Once::new();
        let head = params.extra_data.as_deref().unwrap_or_default();
        let channels = head.get(9).map_or(2, |c| *c as usize).clamp(1, 8);
        // (Q7.8 decibels)
        let gain = head.get(16..18).map_or(0.0, |b| i16::from_le_bytes([b[0], b[1]]) as f32 / 256.0);
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            STARTUP.call_once(|| {
                let _ = MFStartup(MF_VERSION, MFSTARTUP_LITE);
            });
            let t: IMFTransform = CoCreateInstance(&CLSID_MSOpusDecoder, None, CLSCTX_INPROC_SERVER)?;
            let ty = MFCreateMediaType()?;
            ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            ty.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Opus)?;
            ty.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
            ty.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels as u32)?;
            if head.len() >= HEAD {
                // (every frame is wanted, as loud as it is: what comes before the sound is cut by the player, audio.rs,
                // and the gain is applied here)
                let mut head = head.to_vec();
                head[10..12].fill(0);
                head[16..18].fill(0);
                ty.SetBlob(&MF_MT_USER_DATA, &head)?;
            }
            t.SetInputType(0, &ty, 0)?;
            let mut i = 0;
            let out = loop {
                let o = t.GetOutputAvailableType(0, i)?;
                if o.GetGUID(&MF_MT_SUBTYPE)? == MFAudioFormat_Float {
                    break o;
                }
                i += 1;
            };
            t.SetOutputType(0, &out, 0)?;
            let channels = (out.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as usize).clamp(1, 8);
            let size = t.GetOutputStreamInfo(0)?.cbSize.max((MOST * channels * 4) as u32);
            t.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            let mut params = params.clone();
            params.with_channels(mask(channels));
            Ok(Opus { params, t, channels, gain: 10f32.powf(gain / 20.0), size, buf: AudioBuffer::new(MOST as u64 * 2, SignalSpec::new(RATE, mask(channels))) })
        }
    }

    fn feed(&mut self, packet: &Packet) -> windows::core::Result<()> {
        unsafe {
            let len = packet.data.len() as u32;
            let b = MFCreateMemoryBuffer(len.max(1))?;
            let mut p = std::ptr::null_mut();
            b.Lock(&mut p, None, None)?;
            std::ptr::copy_nonoverlapping(packet.data.as_ptr(), p, len as usize);
            b.Unlock()?;
            b.SetCurrentLength(len)?;
            let s = MFCreateSample()?;
            s.AddBuffer(&b)?;
            // (in 100 ns)
            s.SetSampleTime(packet.ts() as i64 * 10_000_000 / RATE as i64)?;
            s.SetSampleDuration(packet.block_dur() as i64 * 10_000_000 / RATE as i64)?;
            self.t.ProcessInput(0, &s, 0)?;
        }
        while self.pull()? {}
        Ok(())
    }

    /// Takes one output, if there is one.
    fn pull(&mut self) -> windows::core::Result<bool> {
        unsafe {
            let s = MFCreateSample()?;
            let b = MFCreateMemoryBuffer(self.size)?;
            s.AddBuffer(&b)?;
            let mut out = [MFT_OUTPUT_DATA_BUFFER { pSample: std::mem::ManuallyDrop::new(Some(s)), ..Default::default() }];
            let mut status = 0;
            let r = self.t.ProcessOutput(0, &mut out, &mut status);
            let [o] = out;
            let _ = std::mem::ManuallyDrop::into_inner(o.pSample);
            let _ = std::mem::ManuallyDrop::into_inner(o.pEvents);
            match r {
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(false),
                r => r?,
            }
            let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
            b.Lock(&mut p, None, Some(&mut len))?;
            let have = self.buf.frames();
            let n = (len as usize / 4 / self.channels).min(self.buf.capacity() - have);
            if n > 0 {
                let x = std::slice::from_raw_parts(p as *const f32, n * self.channels);
                self.buf.render_reserved(Some(n));
                for c in 0..self.channels {
                    for (i, y) in self.buf.chan_mut(c)[have..have + n].iter_mut().enumerate() {
                        *y = x[i * self.channels + c] * self.gain;
                    }
                }
            }
            b.Unlock()?;
            Ok(len > 0)
        }
    }
}

impl Decoder for Opus {
    fn try_new(params: &CodecParameters, _: &DecoderOptions) -> Result<Opus> {
        Opus::open(params).map_err(|e| if e.code() == REGDB_E_CLASSNOTREG { Error::Unsupported(MISSING) } else { mf(e) })
    }

    fn supported_codecs() -> &'static [CodecDescriptor] {
        &[CodecDescriptor { codec: CODEC_TYPE_OPUS, short_name: "opus", long_name: "Opus", inst_func: |p, o| Ok(Box::new(Opus::try_new(p, o)?)) }]
    }

    fn reset(&mut self) {
        unsafe {
            let _ = self.t.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
        }
        self.buf.clear();
    }

    fn codec_params(&self) -> &CodecParameters {
        &self.params
    }

    fn decode(&mut self, packet: &Packet) -> Result<AudioBufferRef<'_>> {
        self.buf.clear();
        if self.feed(packet).is_err() {
            self.buf.clear();
            return Err(Error::DecodeError("opus: damaged packet"));
        }
        // (what is before the start: `lead`)
        self.buf.trim(0, packet.trim_end() as usize);
        Ok(self.buf.as_audio_buffer_ref())
    }

    fn finalize(&mut self) -> FinalizeResult {
        FinalizeResult::default()
    }

    fn last_decoded(&self) -> AudioBufferRef<'_> {
        self.buf.as_audio_buffer_ref()
    }
}
