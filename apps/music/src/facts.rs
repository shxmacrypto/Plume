//! What a song's file really holds ("Song details"): how its sound is written, its rate, its bits, its channels and how
//! much of it there is a second. Read from the file itself, never guessed from its name.

use std::{fs::File, path::Path};
use symphonia::core::{
    codecs::{self as c, CodecType},
    formats::FormatOptions,
    io::MediaSourceStream,
    meta::MetadataOptions,
    probe::Hint,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// "FLAC", "MP3"… (empty: one we have no name for).
    pub kind: &'static str,
    /// Nothing of the sound was thrown away to write it.
    pub whole: bool,
    pub rate: u32,
    /// Bits of a sample, when the file says them (the others have none).
    pub bits: Option<u32>,
    pub channels: usize,
    /// Kilobits of sound a second, its pictures and tags left out.
    pub kbps: u32,
    pub bytes: u64,
}

/// The sound written as it is (WAV, AIFF…).
const PCM: [CodecType; 12] = [
    c::CODEC_TYPE_PCM_S16LE,
    c::CODEC_TYPE_PCM_S16BE,
    c::CODEC_TYPE_PCM_S24LE,
    c::CODEC_TYPE_PCM_S24BE,
    c::CODEC_TYPE_PCM_S32LE,
    c::CODEC_TYPE_PCM_S32BE,
    c::CODEC_TYPE_PCM_F32LE,
    c::CODEC_TYPE_PCM_F32BE,
    c::CODEC_TYPE_PCM_F64LE,
    c::CODEC_TYPE_PCM_F64BE,
    c::CODEC_TYPE_PCM_U8,
    c::CODEC_TYPE_PCM_S8,
];

fn kind(t: CodecType) -> (&'static str, bool) {
    match t {
        c::CODEC_TYPE_FLAC => ("FLAC", true),
        c::CODEC_TYPE_ALAC => ("ALAC", true),
        c::CODEC_TYPE_MP3 => ("MP3", false),
        c::CODEC_TYPE_MP2 => ("MP2", false),
        c::CODEC_TYPE_MP1 => ("MP1", false),
        c::CODEC_TYPE_AAC => ("AAC", false),
        c::CODEC_TYPE_VORBIS => ("Vorbis", false),
        c::CODEC_TYPE_OPUS => ("Opus", false),
        c::CODEC_TYPE_PCM_ALAW | c::CODEC_TYPE_PCM_MULAW => ("PCM", false),
        t if PCM.contains(&t) => ("PCM", true),
        _ => ("", false),
    }
}

/// Reads a file (its packets, without playing them; at most 30 minutes of them). Blocking: call it on a thread.
pub fn read(path: &Path) -> Result<Facts, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let bytes = file.metadata().map_err(|e| e.to_string())?.len();
    let mss = MediaSourceStream::new(crate::header::source(file)?, Default::default());
    let mut hint = Hint::new();
    if let Some(e) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(e);
    }
    let probed =
        symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default()).map_err(|e| format!("format: {e}"))?;
    let mut format = probed.format;
    let track = format.default_track().ok_or("no audio track")?.clone();
    let p = &track.codec_params;
    let rate = p.sample_rate.filter(|r| crate::header::good_rate(*r)).unwrap_or(0);
    let (kind, whole) = kind(p.codec);
    let (mut sound, mut ticks) = (0u64, 0u64);
    // (what a tick is worth, in seconds)
    let tick = p.time_base.map(|b| b.numer as f64 / b.denom as f64).or((rate > 0).then(|| 1.0 / rate as f64)).unwrap_or(0.0);
    let mut start = None;
    while let Ok(k) = format.next_packet() {
        if k.track_id() != track.id {
            continue;
        }
        sound += k.buf().len() as u64;
        let from = *start.get_or_insert(k.ts());
        ticks = ticks.max((k.ts() + k.dur()).saturating_sub(from));
        if ticks as f64 * tick > 1800.0 {
            break;
        }
    }
    let secs = ticks as f64 * tick;
    let kbps = if secs > 0.5 { (sound as f64 * 8.0 / secs / 1000.0).round() as u32 } else { 0 };
    let bits = p.bits_per_sample.filter(|b| whole && *b > 0);
    Ok(Facts { kind, whole, rate, bits, channels: p.channels.map_or(0, |c| c.count()), kbps, bytes })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wav_says_what_it_is() {
        let f = std::env::temp_dir().join(format!("plume-facts-{}.wav", std::process::id()));
        std::fs::write(&f, crate::header::tests::wav(44_100, 2, 4, 44_100 * 3)).unwrap();
        let x = read(&f).unwrap();
        assert_eq!((x.kind, x.whole, x.rate, x.bits, x.channels), ("PCM", true, 44_100, Some(16), 2));
        assert!((1405..=1417).contains(&x.kbps), "{}", x.kbps);
        assert_eq!(x.bytes, std::fs::metadata(&f).unwrap().len());
        std::fs::write(&f, b"not a song").unwrap();
        assert!(read(&f).is_err());
        let _ = std::fs::remove_file(&f);
    }

    /// The real files of a folder, by hand: `PLUME_FACTS=<folder> cargo test -p plume-music facts -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn reads_files() {
        let Some(dir) = std::env::var_os("PLUME_FACTS") else { return };
        for e in std::fs::read_dir(dir).unwrap().flatten().filter(|e| e.path().is_file()) {
            let t = std::time::Instant::now();
            println!("{:?} {:?} {:?}", e.file_name(), read(&e.path()), t.elapsed());
        }
    }
}
