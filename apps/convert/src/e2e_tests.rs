//! End-to-end checks with the real FFmpeg: every preset makes a file that opens again with what was asked, the
//! source is never touched, a failure or a cancel leaves nothing behind. They run only when `PLUME_TOOLS_DIR` names
//! a folder holding ffmpeg.exe and ffprobe.exe (a test copy, never the real profile's); otherwise they say so and
//! pass.
//!
//!   PLUME_TOOLS_DIR=<temp copy of FFmpeg> cargo test -p plume-convert e2e -- --test-threads=1

use crate::{
    ffmpeg::{self, Info},
    image,
    opts::{Opts, Preset},
    queue::{self, CANCELLED, Ctl, Msg, Spec},
    tools,
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

fn ready() -> bool {
    if std::env::var_os("PLUME_TOOLS_DIR").is_some() && tools::ready() {
        return true;
    }
    eprintln!("e2e skipped: PLUME_TOOLS_DIR does not hold ffmpeg.exe and ffprobe.exe");
    false
}

fn com() {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
}

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("plume-convert-e2e-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Runs FFmpeg to make a test input.
fn make(args: &[&str], out: &Path) {
    let st = ffmpeg::command(&tools::ffmpeg()).args(["-hide_banner", "-v", "error", "-y"]).args(args).arg(out).status().unwrap();
    assert!(st.success(), "making {}", out.display());
}

/// `secs` of a 320×240 test picture at 25 fps with a tone, H.264 + AAC.
fn video(dir: &Path, name: &str, secs: u32, size: &str) -> PathBuf {
    let p = dir.join(name);
    let d = secs.to_string();
    make(
        &[
            "-f",
            "lavfi",
            "-i",
            &format!("testsrc2=s={size}:r=25:d={d}"),
            "-f",
            "lavfi",
            "-i",
            &format!("sine=f=440:d={d}"),
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-g",
            "25",
            "-c:a",
            "aac",
            "-shortest",
        ],
        &p,
    );
    p
}

fn photo(dir: &Path, name: &str, w: u32, h: u32) -> PathBuf {
    let p = dir.join(name);
    make(&["-f", "lavfi", "-i", &format!("testsrc2=s={w}x{h}:d=1"), "-frames:v", "1"], &p);
    p
}

fn spec(src: &Path, preset: Preset, o: Opts) -> Spec {
    Spec { src: src.to_path_buf(), preset, opts: o, out_dir: None, sub: PathBuf::new(), keep_meta: true, hw: false, extra: Vec::new() }
}

fn files_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

/// Runs a job; checks the source is byte for byte what it was.
fn go(s: &Spec) -> Result<(PathBuf, u64), String> {
    let before = std::fs::read(&s.src).unwrap();
    let r = queue::run(s, &Ctl::default(), &mut |_| {});
    assert_eq!(std::fs::read(&s.src).unwrap(), before, "the source changed: {}", s.src.display());
    r
}

fn ok(s: &Spec) -> (PathBuf, Info) {
    let (out, size) = go(s).unwrap_or_else(|e| panic!("{:?} failed: {e}", s.preset));
    assert_ne!(out, s.src);
    assert!(size > 0, "{:?}: empty result", s.preset);
    assert_eq!(std::fs::metadata(&out).unwrap().len(), size);
    let info = ffmpeg::probe(&tools::ffprobe(), &out).unwrap_or_else(|e| panic!("{:?}: the result does not open: {e}", s.preset));
    (out, info)
}

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn e2e_video_presets_make_files_that_open() {
    if !ready() {
        return;
    }
    let d = temp("video");
    let src = video(&d, "clip.mp4", 4, "320x240");
    let o = Opts::default();

    let (out, i) = ok(&spec(&src, Preset::Phone, o.clone()));
    assert_eq!(out.extension().unwrap(), "mp4");
    assert_eq!((i.vcodec.as_str(), i.acodec.as_str(), i.width, i.height), ("h264", "aac", 320, 240));
    assert!(near(i.duration, 4.0, 0.2), "{i:?}");

    let (out, i) = ok(&spec(&src, Preset::Smaller, o.clone()));
    assert_eq!(out.file_name().unwrap(), "clip (converted 2).mp4");
    assert_eq!((i.vcodec.as_str(), i.acodec.as_str()), ("h264", "aac"));

    let (out, i) = ok(&spec(&src, Preset::Discord, Opts { discord_mb: 10, ..o.clone() }));
    assert!(std::fs::metadata(&out).unwrap().len() <= ffmpeg::target_bytes(10));
    assert_eq!((i.vcodec.as_str(), i.acodec.as_str()), ("h264", "aac"));
    assert!(near(i.duration, 4.0, 0.2), "{i:?}");

    for (fmt, codec) in [("mp3", "mp3"), ("m4a", "aac"), ("wav", "pcm_s16le"), ("flac", "flac"), ("ogg", "vorbis")] {
        let (out, i) = ok(&spec(&src, Preset::Audio, Opts { audio_fmt: fmt.into(), ..o.clone() }));
        assert_eq!(out.extension().unwrap(), fmt);
        assert!(!i.has_video && i.has_audio && i.acodec == codec, "{fmt}: {i:?}");
        assert!(near(i.duration, 4.0, 0.2), "{fmt}: {i:?}");
    }

    let (out, i) = ok(&spec(&src, Preset::Gif, Opts { gif_width: 200, gif_fps: 10, ..o.clone() }));
    assert_eq!(out.extension().unwrap(), "gif");
    assert_eq!((i.vcodec.as_str(), i.width, i.height), ("gif", 200, 150));

    let (out, i) = ok(&spec(&src, Preset::Trim, Opts { trim_start: 1.0, trim_end: 3.0, trim_exact: true, ..o.clone() }));
    assert_eq!(out.extension().unwrap(), "mp4");
    assert!(near(i.duration, 2.0, 0.15) && i.has_audio, "exact trim: {i:?}");
    let (_, i) = ok(&spec(&src, Preset::Trim, Opts { trim_start: 1.0, trim_end: 3.0, trim_exact: false, ..o.clone() }));
    assert!(i.duration > 1.5 && i.duration < 3.2, "fast trim: {i:?}");

    let (_, i) = ok(&spec(&src, Preset::Mute, o.clone()));
    assert!(i.has_video && !i.has_audio, "{i:?}");

    for (deg, w, h) in [(90, 240, 320), (180, 320, 240), (270, 240, 320)] {
        let (_, i) = ok(&spec(&src, Preset::Rotate, Opts { rotate: deg, ..o.clone() }));
        assert_eq!((i.width, i.height, i.has_audio), (w, h, true), "rotate {deg}");
    }

    for (container, v, a, want_v, want_a) in [
        ("mp4", "h264", "aac", "h264", "aac"),
        ("mkv", "hevc", "opus", "hevc", "opus"),
        ("webm", "vp9", "opus", "vp9", "opus"),
        ("mov", "h264", "mp3", "h264", "mp3"),
        ("mkv", "copy", "flac", "h264", "flac"),
        ("mp4", "h264", "none", "h264", ""),
    ] {
        let c = Opts { container: container.into(), vcodec: v.into(), acodec: a.into(), height: 120, ..o.clone() };
        let (out, i) = ok(&spec(&src, Preset::Custom, c));
        assert_eq!(out.extension().unwrap(), container);
        assert_eq!((i.vcodec.as_str(), i.acodec.as_str()), (want_v, want_a), "{container} {v} {a}");
        if v != "copy" {
            assert_eq!((i.width, i.height), (160, 120), "{container} {v} {a}");
        }
    }

    // frames: 1 a second of 4 s, every one a picture that opens
    com();
    let (folder, _) = go(&spec(&src, Preset::Frames, Opts { frames_every: 1.0, frames_fmt: "png".into(), ..o.clone() })).unwrap();
    let names = files_in(&folder);
    assert!((4..=5).contains(&names.len()), "{names:?}");
    let wic = image::factory().unwrap();
    for n in &names {
        let p = image::load(&wic, &folder.join(n)).unwrap();
        assert_eq!((p.w, p.h), (320, 240));
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// Frames taken every few seconds: the first is always there, and the last one due too.
#[test]
fn e2e_frames_of_a_short_film() {
    if !ready() {
        return;
    }
    let d = temp("frames");
    for (secs, every, want) in [(2, 5.0, 1), (4, 10.0, 1), (4, 1.0, 4), (14, 10.0, 2)] {
        let src = video(&d, &format!("{secs} {every}.mp4"), secs, "160x120");
        let (folder, _) = go(&spec(&src, Preset::Frames, Opts { frames_every: every, ..Opts::default() })).unwrap();
        let n = files_in(&folder).len();
        // (the sound can make the film a hair longer than its seconds)
        assert!(n == want || every == 1.0 && n == want + 1, "{secs} s, one every {every} s: {n}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// A GIF or a film with an odd width or height is cut and turned like the others.
#[test]
fn e2e_odd_sides_are_cut_and_turned() {
    if !ready() {
        return;
    }
    let d = temp("odd");
    let gif = d.join("odd.gif");
    make(&["-f", "lavfi", "-i", "testsrc=s=321x241:r=10:d=2"], &gif);
    let webm = d.join("odd.webm");
    make(&["-f", "lavfi", "-i", "testsrc=s=321x241:r=10:d=2", "-c:v", "libvpx", "-pix_fmt", "yuv420p"], &webm);
    for src in [&gif, &webm] {
        let i = ffmpeg::probe(&tools::ffprobe(), src).unwrap();
        assert_eq!((i.width, i.height), (321, 241), "made with odd sides");
        let (_, i) = ok(&spec(src, Preset::Rotate, Opts::default()));
        assert_eq!((i.vcodec.as_str(), i.width, i.height), ("h264", 242, 322));
    }
    let (_, i) = ok(&spec(&gif, Preset::Trim, Opts { trim_start: 0.5, trim_end: 1.5, ..Opts::default() }));
    assert_eq!((i.vcodec.as_str(), i.width, i.height), ("h264", 322, 242));
    assert!(near(i.duration, 1.0, 0.15), "{i:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn e2e_percent_in_the_name() {
    if !ready() {
        return;
    }
    com();
    let d = temp("pct%");
    let src = video(&d, "100% sure.mp4", 3, "160x120");
    let (folder, _) = go(&spec(&src, Preset::Frames, Opts { frames_every: 1.0, ..Opts::default() })).unwrap_or_else(|e| panic!("frames: {e}"));
    let names = files_in(&folder);
    assert!(names.len() >= 3 && names.iter().all(|n| n.starts_with("frame_0")), "{names:?}");
    let wic = image::factory().unwrap();
    assert_eq!(image::load(&wic, &folder.join(&names[0])).unwrap().w, 160);
    let (_, i) = ok(&spec(&src, Preset::Phone, Opts::default()));
    assert_eq!(i.vcodec, "h264");
    // MOV and Opus: refused before anything is written
    let before = files_in(&d);
    let o = Opts { container: "mov".into(), acodec: "opus".into(), ..Opts::default() };
    assert_eq!(go(&spec(&src, Preset::Custom, o)).err().as_deref(), Some("MOV cannot hold Opus sound"));
    assert_eq!(files_in(&d), before);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn e2e_sound_file() {
    if !ready() {
        return;
    }
    let d = temp("sound");
    let src = d.join("song.wav");
    make(&["-f", "lavfi", "-i", "sine=f=330:d=3"], &src);
    let o = Opts::default();
    let (_, i) = ok(&spec(&src, Preset::Audio, Opts { audio_fmt: "flac".into(), ..o.clone() }));
    assert_eq!(i.acodec, "flac");
    let (out, i) = ok(&spec(&src, Preset::Trim, Opts { trim_start: 0.5, trim_end: 2.0, trim_exact: true, ..o.clone() }));
    assert_eq!(out.extension().unwrap(), "wav");
    assert!(near(i.duration, 1.5, 0.1), "{i:?}");
    // a picture-only preset on a sound fails and leaves nothing
    let before = files_in(&d);
    assert!(go(&spec(&src, Preset::Mute, o.clone())).is_err());
    assert!(go(&spec(&src, Preset::Phone, o.clone())).is_err());
    assert_eq!(files_in(&d), before);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn e2e_pictures() {
    if !ready() {
        return;
    }
    com();
    let d = temp("pics");
    let src = photo(&d, "shot.png", 300, 200);
    let wic = image::factory().unwrap();
    let o = Opts::default();
    for (fmt, ext) in [("jpeg", "jpg"), ("png", "png"), ("bmp", "bmp"), ("tiff", "tif"), ("ico", "ico")] {
        let (out, _) = go(&spec(&src, Preset::Images, Opts { img_fmt: fmt.into(), img_max: 150, ..o.clone() })).unwrap();
        assert_eq!(out.extension().unwrap(), ext);
        let p = image::load(&wic, &out).unwrap();
        if fmt == "ico" {
            assert_eq!(p.w, p.h);
        } else {
            assert_eq!((p.w, p.h), (150, 100), "{fmt}");
        }
    }
    let (out, _) = go(&spec(&src, Preset::Images, Opts { img_fmt: "webp".into(), img_max: 150, ..o.clone() })).unwrap();
    let i = ffmpeg::probe(&tools::ffprobe(), &out).unwrap();
    assert_eq!((i.vcodec.as_str(), i.width, i.height), ("webp", 150, 100));

    // a name that reads like the number of a picture in a series: one file, of the name announced
    let odd = photo(&d, "shot.jpg", 60, 40).with_file_name("my%20dog.jpg");
    std::fs::rename(d.join("shot.jpg"), &odd).unwrap();
    let before = files_in(&d);
    let (out, i) = ok(&spec(&odd, Preset::Images, Opts { img_fmt: "webp".into(), ..o.clone() }));
    assert_eq!((out.file_name().unwrap().to_str(), i.vcodec.as_str(), i.width), (Some("my%20dog (converted).webp"), "webp", 60));
    assert_eq!(files_in(&d).len(), before.len() + 1);

    // photos to one GIF: three frames, each shown 0.5 s
    let a = photo(&d, "shot 1.png", 300, 200);
    let b = photo(&d, "shot 2.png", 200, 300);
    let c = photo(&d, "shot 10.png", 100, 100);
    let mut s = spec(&c, Preset::Gif, Opts { gif_secs: 0.5, gif_width: 160, ..o.clone() });
    s.extra = vec![a.clone(), b.clone()];
    let (out, i) = ok(&s);
    assert_eq!(out.file_name().unwrap(), "shot 1 (converted).gif", "named after the first in name order");
    assert_eq!(i.vcodec, "gif");
    assert!(near(i.duration, 1.5, 0.1), "{i:?}");
    // a still GIF of one photo
    let (_, i) = ok(&spec(&b, Preset::Gif, o.clone()));
    assert_eq!(i.vcodec, "gif");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn e2e_failures_leave_nothing() {
    if !ready() {
        return;
    }
    let d = temp("fail");
    let src = video(&d, "clip.mp4", 2, "160x120");
    let bad = d.join("broken.mp4");
    std::fs::write(&bad, b"this is not a video at all").unwrap();
    let before = files_in(&d);
    let o = Opts::default();
    assert!(go(&spec(&bad, Preset::Phone, o.clone())).is_err());
    assert!(go(&spec(&bad, Preset::Images, Opts { img_fmt: "png".into(), ..o.clone() })).is_err());
    // refused once the name is taken: the empty reserved file goes away
    assert!(go(&spec(&src, Preset::Trim, Opts { trim_start: 30.0, ..o.clone() })).is_err());
    assert!(go(&spec(&src, Preset::Custom, Opts { container: "webm".into(), vcodec: "h264".into(), ..o.clone() })).is_err());
    assert!(go(&spec(&src, Preset::Discord, Opts { discord_mb: 0, ..o.clone() })).is_err());
    assert_eq!(files_in(&d), before);
    let _ = std::fs::remove_dir_all(&d);
}

/// A playlist is not a film, whatever its name; the piece it speaks of is one.
#[test]
fn e2e_a_playlist_is_not_a_film() {
    if !ready() {
        return;
    }
    let d = temp("list");
    std::fs::create_dir_all(d.join("pieces")).unwrap();
    let piece = video(&d.join("pieces"), "one.ts", 2, "160x120");
    let text = "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:2\n#EXTINF:2.0,\npieces/one.ts\n#EXT-X-ENDLIST\n";
    for name in ["film.m3u8", "film.mp4"] {
        std::fs::write(d.join(name), text).unwrap();
    }
    std::fs::write(d.join("film.txt"), "ffconcat version 1.0\nfile pieces/one.ts\n").unwrap();
    let before = files_in(&d);
    for name in ["film.m3u8", "film.mp4", "film.txt"] {
        let r = go(&spec(&d.join(name), Preset::Audio, Opts::default()));
        // (one named like a film is refused by FFmpeg itself, in its own words)
        assert!(r.is_err_and(|e| name.ends_with("mp4") || e == "Not a video or audio file"), "{name}");
    }
    assert_eq!(files_in(&d), before);
    ok(&spec(&piece, Preset::Phone, Opts::default()));
    let _ = std::fs::remove_dir_all(&d);
}

/// The kinds of files people have still open, and become an MP4 or an MP3.
#[test]
fn e2e_the_usual_kinds_are_read() {
    if !ready() {
        return;
    }
    let d = temp("kinds");
    let film = video(&d, "film.mkv", 2, "160x120");
    for ext in ["mp4", "mov", "m4v", "avi", "wmv", "flv", "mpg", "ts", "m2ts", "3gp", "ogv", "vob", "webm", "gif", "mxf"] {
        let p = d.join(format!("a.{ext}"));
        match ext {
            "3gp" => make(&["-i", &film.to_string_lossy(), "-an", "-s", "176x144", "-c:v", "h263"], &p),
            "mxf" => make(&["-i", &film.to_string_lossy(), "-c:v", "mpeg2video", "-ar", "48000"], &p),
            _ => make(&["-i", &film.to_string_lossy()], &p),
        }
        let (_, i) = ok(&spec(&p, Preset::Phone, Opts::default()));
        assert_eq!(i.vcodec, "h264", "{ext}");
    }
    for ext in ["mp3", "m4a", "aac", "wav", "flac", "ogg", "oga", "opus", "wma", "aiff", "ac3", "mka", "caf", "au", "wv", "tta", "w64"] {
        let p = d.join(format!("s.{ext}"));
        make(&["-i", &film.to_string_lossy(), "-vn", "-ar", "48000"], &p);
        let (_, i) = ok(&spec(&p, Preset::Audio, Opts::default()));
        assert_eq!(i.acodec, "mp3", "{ext}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// The mean colour of a picture's middle, 0..255 (red, green, blue).
fn middle(p: &Path) -> [u32; 3] {
    let wic = image::factory().unwrap();
    let p = image::load(&wic, p).unwrap();
    let (mut sum, mut n) = ([0u32; 3], 0);
    for y in p.h / 4..p.h * 3 / 4 {
        for x in p.w / 4..p.w * 3 / 4 {
            let i = ((y * p.w + x) * 4) as usize;
            for (k, s) in sum.iter_mut().enumerate() {
                *s += p.data[i + 2 - k] as u32;
            }
            n += 1;
        }
    }
    sum.map(|v| v / n)
}

/// A frame of a video, as a picture beside it.
fn frame(video: &Path, name: &str) -> PathBuf {
    let out = video.parent().unwrap().join(name);
    make(&["-i", &video.to_string_lossy(), "-frames:v", "1"], &out);
    out
}

/// An HDR film whose middle is a strong red comes out red, not greyish, whatever it becomes.
#[test]
fn e2e_hdr_films_keep_their_colours() {
    if !ready() {
        return;
    }
    com();
    let d = temp("hdr");
    for (transfer, name) in [("arib-std-b67", "hlg.mp4"), ("smpte2084", "pq.mp4")] {
        let src = d.join(name);
        // a red of the ordinary range, written as an HDR film writes it
        let vf = format!(
            "format=gbrpf32le,zscale=tin=bt709:pin=bt709:min=gbr:t=linear:p=bt709:m=gbr:npl=203,zscale=tin=linear:pin=bt709:min=gbr:t={transfer}:p=bt2020:m=bt2020nc:r=tv:npl=203,format=yuv420p10le"
        );
        make(
            &[
                "-f",
                "lavfi",
                "-i",
                "color=c=0xd02020:s=320x240:r=25:d=1",
                "-vf",
                &vf,
                "-c:v",
                "libx265",
                "-x265-params",
                "log-level=error",
                "-color_trc",
                transfer,
                "-color_primaries",
                "bt2020",
                "-colorspace",
                "bt2020nc",
            ],
            &src,
        );
        assert!(ffmpeg::probe(&tools::ffprobe(), &src).unwrap().hdr.is_some(), "{name}: made as an HDR film");
        let red = |p: &Path, what: &str| {
            let [r, g, b] = middle(p);
            assert!(r > 140 && g < 90 && b < 90, "{name}, {what}: {r} {g} {b}");
        };
        for p in [Preset::Phone, Preset::Discord, Preset::Rotate, Preset::Trim] {
            let (out, i) = ok(&spec(&src, p, Opts::default()));
            assert_eq!((i.vcodec.as_str(), i.hdr), ("h264", None), "{p:?}");
            red(&frame(&out, &format!("{name} {p:?}.png")), &format!("{p:?}"));
        }
        let (gif, _) = ok(&spec(&src, Preset::Gif, Opts { gif_width: 121, ..Opts::default() }));
        red(&gif, "GIF");
        let (dir, _) = go(&spec(&src, Preset::Frames, Opts { frames_every: 0.0, ..Opts::default() })).unwrap();
        red(&dir.join("frame_00001.png"), "frames");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// A photo in Display P3 becomes the same colours in sRGB, whatever the format: its file no longer names its own.
#[test]
fn e2e_a_photo_in_another_colour_space_keeps_its_colours() {
    if !ready() {
        return;
    }
    com();
    let d = temp("p3");
    let png = photo(&d, "p3.png", 64, 64);
    // sRGB's pure green, written in Display P3 (117, 251, 76) with its profile
    let raw = d.join("green.png");
    make(&["-f", "lavfi", "-i", "color=c=0x75fb4c:s=64x64:d=1", "-frames:v", "1", "-pix_fmt", "rgb24"], &raw);
    let bytes = std::fs::read(&raw).unwrap();
    std::fs::write(&png, with_profile(&bytes, include_bytes!("../../../crates/plume-ui/testdata/p3.icc"))).unwrap();
    for fmt in ["png", "jpeg", "tiff", "webp"] {
        let (out, _) = go(&spec(&png, Preset::Images, Opts { img_fmt: fmt.into(), img_quality: 100, ..Opts::default() })).unwrap();
        let [r, g, b] = middle(&out);
        assert!(r < 40 && g > 245 && b < 40, "{fmt}: {r} {g} {b}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// A PNG with a colour profile (an `iCCP` chunk after its header; the data stored, not compressed).
fn with_profile(png: &[u8], icc: &[u8]) -> Vec<u8> {
    let adler = |b: &[u8]| {
        let (mut a, mut c) = (1u32, 0u32);
        for v in b {
            a = (a + *v as u32) % 65_521;
            c = (c + a) % 65_521;
        }
        c << 16 | a
    };
    let crc = |b: &[u8]| {
        !b.iter().fold(!0u32, |mut c, v| {
            c ^= *v as u32;
            for _ in 0..8 {
                c = if c & 1 == 1 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 };
            }
            c
        })
    };
    let n = u16::try_from(icc.len()).unwrap();
    let mut data = b"iCCPP3\0\0\x78\x01\x01".to_vec();
    data.extend(n.to_le_bytes());
    data.extend((!n).to_le_bytes());
    data.extend(icc);
    data.extend(adler(icc).to_be_bytes());
    let mut out = png[..33].to_vec();
    out.extend((data.len() as u32 - 4).to_be_bytes());
    out.extend(&data);
    out.extend(crc(&data).to_be_bytes());
    // (FFmpeg may have named another colour space: only the profile is to be read)
    let mut at = 33;
    while at + 8 <= png.len() {
        let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize + 12;
        if !matches!(&png[at + 4..at + 8], b"iCCP" | b"sRGB" | b"cICP" | b"gAMA" | b"cHRM") {
            out.extend(&png[at..at + len]);
        }
        at += len;
    }
    out
}

/// A song with a cover keeps it as MP3, M4A and FLAC, copied as it is, and when it is cut.
#[test]
fn e2e_a_song_keeps_its_cover() {
    if !ready() {
        return;
    }
    let d = temp("cover");
    let art = photo(&d, "art.png", 120, 120);
    let src = d.join("song.flac");
    make(
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=f=330:d=3",
            "-i",
            &art.to_string_lossy(),
            "-map",
            "0",
            "-map",
            "1",
            "-c:v",
            "copy",
            "-disposition:v",
            "attached_pic",
            "-metadata",
            "title=Song",
        ],
        &src,
    );
    assert!(ffmpeg::probe(&tools::ffprobe(), &src).unwrap().cover.is_some());
    for (fmt, want) in [("mp3", true), ("m4a", true), ("flac", true), ("wav", false), ("ogg", false)] {
        let (out, i) = ok(&spec(&src, Preset::Audio, Opts { audio_fmt: fmt.into(), ..Opts::default() }));
        assert_eq!((i.cover.is_some(), i.has_video), (want, false), "{fmt}");
        assert!(near(i.duration, 3.0, 0.1), "{fmt}: {i:?}");
        if want {
            // the picture itself, and the song cut with its cover
            let cover = d.join(format!("{fmt}.png"));
            make(&["-i", &out.to_string_lossy(), "-map", "0:v", "-frames:v", "1", "-c", "copy", "-f", "image2"], &cover);
            assert_eq!(std::fs::read(&cover).unwrap(), std::fs::read(&art).unwrap(), "{fmt}");
            for exact in [true, false] {
                let o = Opts { trim_start: 1.0, trim_end: 2.0, trim_exact: exact, ..Opts::default() };
                let (_, i) = ok(&spec(&out, Preset::Trim, o));
                assert!(i.cover.is_some() && near(i.duration, 1.0, 0.2), "{fmt} cut, exact {exact}: {i:?}");
            }
        }
    }
    let mut s = spec(&src, Preset::Audio, Opts::default());
    s.keep_meta = false;
    assert!(ok(&s).1.cover.is_none());
    let _ = std::fs::remove_dir_all(&d);
}

/// A film recorded by a browser does not say how long it is: it is measured, and fits the size asked.
#[test]
fn e2e_a_film_without_a_length() {
    if !ready() {
        return;
    }
    let d = temp("live");
    let src = d.join("recorded.webm");
    make(
        &["-f", "lavfi", "-i", "testsrc2=s=320x240:r=25:d=4", "-f", "lavfi", "-i", "sine=d=4", "-c:v", "libvpx", "-c:a", "libopus", "-live", "1", "-f", "webm"],
        &src,
    );
    assert_eq!(ffmpeg::probe(&tools::ffprobe(), &src).unwrap().duration, 0.0, "made without a length");
    let (_, i) = ok(&spec(&src, Preset::Discord, Opts::default()));
    assert!(near(i.duration, 4.0, 0.2), "{i:?}");
    let _ = std::fs::remove_dir_all(&d);
}

/// Files of a folder dropped find the same folders in the one chosen; a failure leaves none.
#[test]
fn e2e_folders_keep_their_structure() {
    if !ready() {
        return;
    }
    com();
    let d = temp("folders");
    let day = d.join("Trip").join("Day 1");
    std::fs::create_dir_all(&day).unwrap();
    std::fs::create_dir_all(d.join("out")).unwrap();
    let a = photo(&day, "a.png", 80, 60);
    let mut s = spec(&a, Preset::Images, Opts { img_fmt: "jpeg".into(), ..Opts::default() });
    s.out_dir = Some(d.join("out"));
    s.sub = PathBuf::from("Trip").join("Day 1");
    let (out, _) = go(&s).unwrap();
    assert_eq!(out, d.join("out").join("Trip").join("Day 1").join("a (converted).jpg"));
    let bad = day.join("bad.png");
    std::fs::write(&bad, b"no picture").unwrap();
    s.src = bad;
    s.sub = PathBuf::from("Trip").join("Day 2");
    assert!(go(&s).is_err());
    assert_eq!(files_in(&d.join("out").join("Trip")), ["Day 1"]);
    let _ = std::fs::remove_dir_all(&d);
}

/// Cancels a job once it is under way; nothing of it stays, the source is whole.
fn cancel_midway(s: &Spec) {
    let before = std::fs::read(&s.src).unwrap();
    let dir = s.src.parent().unwrap().to_path_buf();
    let listed = files_in(&dir);
    let ctl = Arc::new(Ctl::default());
    let (c2, s2) = (ctl.clone(), s.clone());
    let job = std::thread::spawn(move || {
        com();
        let c3 = c2.clone();
        queue::run(&s2, &c2, &mut |m| {
            if let Msg::Progress(f) = m
                && f > 0.05
            {
                c3.cancel();
            }
        })
    });
    let r = job.join().unwrap();
    assert_eq!(r, Err(CANCELLED.to_string()), "{:?}", s.preset);
    assert!(ctl.cancelled());
    assert_eq!(files_in(&dir), listed, "{:?}: something stayed", s.preset);
    assert_eq!(std::fs::read(&s.src).unwrap(), before);
}

#[test]
fn e2e_cancel_in_the_middle() {
    if !ready() {
        return;
    }
    let d = temp("cancel");
    let src = video(&d, "long.mp4", 40, "1280x720");
    let o = Opts::default();
    cancel_midway(&spec(&src, Preset::Smaller, o.clone()));
    cancel_midway(&spec(&src, Preset::Discord, Opts { discord_mb: 10, ..o.clone() }));
    cancel_midway(&spec(&src, Preset::Frames, Opts { frames_every: 0.0, ..o.clone() }));
    cancel_midway(&spec(&src, Preset::Gif, o.clone()));
    let _ = std::fs::remove_dir_all(&d);
}
