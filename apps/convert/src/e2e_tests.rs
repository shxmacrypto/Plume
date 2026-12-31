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
    Spec { src: src.to_path_buf(), preset, opts: o, out_dir: None, sub: PathBuf::new(), keep_meta: true, keep_date: false, hw: false, extra: Vec::new() }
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

/// What ffprobe says of one entry of a file ("stream=codec_tag_string", "format_tags=location").
fn told(p: &Path, entry: &str) -> String {
    let out = ffmpeg::command(&tools::ffprobe()).args(["-v", "error", "-show_entries", entry, "-of", "default=nw=1:nk=1"]).arg(p).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// "Advanced": every choice offered makes a file, or says plainly why it cannot.
#[test]
fn e2e_every_advanced_choice_works_or_says_why() {
    if !ready() {
        return;
    }
    let d = temp("choices");
    let src = video(&d, "clip.mp4", 1, "160x120");
    // (the sound of a DVD: six channels, two of them at the sides)
    let dvd = d.join("dvd.mkv");
    let six = "anoisesrc=d=1:a=0.1,aformat=channel_layouts=5.1(side)";
    make(&["-f", "lavfi", "-i", "testsrc2=s=160x120:r=25:d=1", "-f", "lavfi", "-i", six, "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "ac3"], &dvd);
    let mut wrong = Vec::new();
    let mut run = |src: &Path, container: &str, v: &str, a: &str, rate: u32| {
        let o = Opts { container: container.into(), vcodec: v.into(), acodec: a.into(), sample_rate: rate, crf: 32, ..Opts::default() };
        match go(&spec(src, Preset::Custom, o)) {
            Ok((out, _)) => {
                let i = ffmpeg::probe(&tools::ffprobe(), &out).unwrap();
                let (want_v, want_a) = (if v == "copy" { "h264" } else { v }, if a == "none" { "" } else { a });
                if i.vcodec != want_v || a != "copy" && i.acodec != want_a || !near(i.duration, 1.0, 0.2) {
                    wrong.push(format!("{container} {v} {a} {rate}: {i:?}"));
                }
            }
            Err(e) if e.starts_with("WebM needs ") || e.starts_with("MOV cannot hold ") => {}
            Err(e) => wrong.push(format!("{container} {v} {a} {rate}: {e}")),
        }
    };
    for c in ["mp4", "mkv", "webm", "mov"] {
        for v in ["h264", "hevc", "vp9", "av1", "copy"] {
            run(&src, c, v, if c == "webm" { "opus" } else { "aac" }, 0);
        }
        for a in ["aac", "mp3", "opus", "flac", "copy", "none"] {
            for (src, rate) in [(&src, 0), (&src, 44100), (&src, 48000), (&dvd, 0)] {
                run(src, c, if c == "webm" { "vp9" } else { "h264" }, a, rate);
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let _ = std::fs::remove_dir_all(&d);
}

/// "Copy" puts a film in another container as it is; an H.265 one says its codec the way Apple's players read it.
#[test]
fn e2e_a_film_is_moved_to_another_container() {
    if !ready() {
        return;
    }
    let d = temp("remux");
    let lavfi = ["-f", "lavfi", "-i", "testsrc2=s=160x120:r=25:d=1", "-f", "lavfi", "-i", "sine=d=1"];
    let hevc = d.join("phone.mkv");
    make(&[&lavfi[..], &["-c:v", "libx265", "-x265-params", "log-level=error", "-c:a", "aac"]].concat(), &hevc);
    let web = d.join("web.mkv");
    make(&[&lavfi[..], &["-c:v", "libvpx-vp9", "-c:a", "libopus"]].concat(), &web);
    let copy = |container: &str| Opts { container: container.into(), vcodec: "copy".into(), acodec: "copy".into(), ..Opts::default() };
    for c in ["mp4", "mov"] {
        let (out, i) = ok(&spec(&hevc, Preset::Custom, copy(c)));
        assert_eq!((i.vcodec.as_str(), i.acodec.as_str()), ("hevc", "aac"));
        assert!(told(&out, "stream=codec_tag_string").starts_with("hvc1"), "{c}: {}", told(&out, "stream=codec_tag_string"));
    }
    let (_, i) = ok(&spec(&web, Preset::Custom, copy("webm")));
    assert_eq!((i.vcodec.as_str(), i.acodec.as_str()), ("vp9", "opus"));
    for (src, c) in [(&hevc, "webm"), (&web, "mov")] {
        let e = go(&spec(src, Preset::Custom, copy(c))).unwrap_err();
        assert!(e.starts_with("WebM needs ") || e.starts_with("MOV cannot hold "), "{c}: {e}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// The pixels of a DVD or of a DV tape are not square: what is made has the shape seen on the screen.
#[test]
fn e2e_a_film_with_wide_pixels_keeps_its_shape() {
    if !ready() {
        return;
    }
    com();
    let d = temp("wide");
    let src = d.join("dvd.mpg");
    make(&["-f", "lavfi", "-i", "testsrc2=s=720x576:r=25:d=1", "-vf", "setsar=64/45", "-c:v", "mpeg2video", "-q:v", "3"], &src);
    let (_, i) = ok(&spec(&src, Preset::Gif, Opts { gif_width: 480, ..Opts::default() }));
    assert_eq!((i.width, i.height), (480, 270), "GIF");
    let (dir, _) = go(&spec(&src, Preset::Frames, Opts::default())).unwrap();
    let p = image::load(&image::factory().unwrap(), &dir.join("frame_00001.png")).unwrap();
    assert_eq!((p.w, p.h), (1024, 576), "frames");
    for (preset, want) in [(Preset::Phone, (1024, 576)), (Preset::Trim, (1024, 576)), (Preset::Rotate, (576, 1024))] {
        let (_, i) = ok(&spec(&src, preset, Opts::default()));
        assert_eq!((i.width, i.height), want, "{preset:?}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// Kinds FFmpeg reads and cannot write (a camera's .lrv, a sound in .ape, a name without an end) are copied in MKV or MKA.
#[test]
fn e2e_a_kind_that_cannot_be_written() {
    if !ready() {
        return;
    }
    let d = temp("noext");
    let film = video(&d, "a.mp4", 2, "160x120");
    let song = d.join("b.flac");
    make(&["-f", "lavfi", "-i", "sine=d=2"], &song);
    let fast = Opts { trim_start: 0.5, trim_end: 1.5, trim_exact: false, ..Opts::default() };
    for name in ["gopro.lrv", "camera.MOD", "film"] {
        let p = d.join(name);
        std::fs::copy(&film, &p).unwrap();
        for (preset, o) in [(Preset::Mute, Opts::default()), (Preset::Trim, fast.clone())] {
            let (out, i) = ok(&spec(&p, preset, o));
            assert_eq!((out.extension().unwrap().to_str(), i.vcodec.as_str()), (Some("mkv"), "h264"), "{name}");
        }
    }
    let ape = d.join("song.ape");
    std::fs::copy(&song, &ape).unwrap();
    let (out, i) = ok(&spec(&ape, Preset::Trim, fast));
    assert_eq!((out.extension().unwrap().to_str(), i.acodec.as_str()), (Some("mka"), "flac"));
    let _ = std::fs::remove_dir_all(&d);
}

/// The place an iPhone writes in its films follows, when metadata is kept, and only then.
#[test]
fn e2e_the_place_of_an_iphone_film_follows() {
    if !ready() {
        return;
    }
    let d = temp("place");
    let clip = video(&d, "clip.mp4", 1, "160x120");
    let src = d.join("IMG_0001.MOV");
    let place = "com.apple.quicktime.location.ISO6709=+48.8584+002.2945+035.000/";
    make(&["-i", &clip.to_string_lossy(), "-c", "copy", "-metadata", "title=Paris", "-metadata", place, "-movflags", "use_metadata_tags"], &src);
    assert!(told(&src, "format_tags=location").is_empty(), "written the way an iPhone does");
    for preset in [Preset::Phone, Preset::Smaller, Preset::Discord, Preset::Trim, Preset::Mute, Preset::Rotate] {
        let mut s = spec(&src, preset, Opts::default());
        let (out, _) = ok(&s);
        assert!(told(&out, "format_tags=location").starts_with("+48.8584+002.2945"), "{preset:?}: {}", told(&out, "format_tags=location"));
        assert_eq!(told(&out, "format_tags=title"), "Paris", "{preset:?}");
        s.keep_meta = false;
        let (out, _) = ok(&s);
        let whole = String::from_utf8_lossy(&std::fs::read(&out).unwrap()).into_owned();
        assert!(!whole.contains("48.8584") && !whole.contains("Paris"), "{preset:?}: said although not kept");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// An HDR film with an odd width or height (possible in VP9) becomes a GIF, pictures and a shorter WebM.
#[test]
fn e2e_an_hdr_film_with_odd_sides() {
    if !ready() {
        return;
    }
    com();
    let d = temp("hdrodd");
    let src = d.join("odd.webm");
    let hdr = "format=yuv420p10le,setparams=color_trc=smpte2084:color_primaries=bt2020:colorspace=bt2020nc";
    make(&["-f", "lavfi", "-i", "testsrc=s=321x241:r=10:d=1", "-vf", hdr, "-c:v", "libvpx-vp9", "-cpu-used", "8"], &src);
    let i = ffmpeg::probe(&tools::ffprobe(), &src).unwrap();
    assert!((i.width, i.height, i.hdr.is_some()) == (321, 241, true), "{i:?}");
    for (width, want) in [(480, 320..=322), (201, 200..=202)] {
        let (_, i) = ok(&spec(&src, Preset::Gif, Opts { gif_width: width, ..Opts::default() }));
        assert!(want.contains(&i.width), "{i:?}");
    }
    let (dir, _) = go(&spec(&src, Preset::Frames, Opts::default())).unwrap();
    assert!(image::load(&image::factory().unwrap(), &dir.join("frame_00001.png")).unwrap().w >= 321);
    let (_, i) = ok(&spec(&src, Preset::Trim, Opts { trim_end: 0.5, ..Opts::default() }));
    assert_eq!((i.vcodec.as_str(), i.hdr), ("vp9", None));
    let _ = std::fs::remove_dir_all(&d);
}

/// The pictures "Trim" shows are the first and the last ones of what it makes, the picture before the start when it copies.
#[test]
fn e2e_the_pictures_of_a_cut() {
    use ffmpeg::Seek;
    if !ready() {
        return;
    }
    com();
    let d = temp("preview");
    let ctl = Ctl::default();
    let size = (160, 120);
    let see = |f: &Path, at: f64, seek: Seek| {
        let i = ffmpeg::probe(&tools::ffprobe(), f).unwrap();
        queue::picture(f, &i, at, seek, size, false, &ctl).unwrap_or_else(|| panic!("nothing at {at} of {}", f.display()))
    };
    let far = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / a.len() as f64;
    // (its sound is longer than its pictures: the file says when the last one ends; just after it, it is shown too)
    let src = video(&d, "a film 100%.mp4", 6, "320x240");
    let long = d.join("long.mp4");
    make(&["-i", src.to_str().unwrap(), "-f", "lavfi", "-i", "sine=d=9", "-map", "0:v", "-map", "1:a", "-c:v", "copy", "-c:a", "aac"], &long);
    let i = ffmpeg::probe(&tools::ffprobe(), &long).unwrap();
    assert!(i.duration > 8.9 && (i.pictures - 6.0).abs() < 0.05, "{i:?}");
    assert!(far(&see(&long, 6.4, Seek::Exact), &see(&src, 5.9, Seek::Exact)) < 3.0);
    for (exact, seek) in [(true, Seek::Exact), (false, Seek::Before)] {
        let (out, i) = ok(&spec(&src, Preset::Trim, Opts { trim_start: 2.6, trim_end: 4.2, trim_exact: exact, ..Opts::default() }));
        let first = see(&out, 0.0, Seek::Exact);
        let (same, other) = (far(&first, &see(&src, 2.6, seek)), far(&first, &see(&src, 3.6, Seek::Exact)));
        assert!(same < 3.0 && other > 2.0 * same, "exact {exact}: {same} from the picture shown, {other} from another");
        if exact {
            let last = far(&see(&out, i.duration - 0.04, Seek::Exact), &see(&src, 4.16, Seek::Exact));
            assert!(last < 3.0, "the last one: {last}");
        }
    }
    // the line is made of key pictures, whatever the film: a phone's, a DVD's, an odd one, one without a length, a GIF
    let (tall, dvd, gif, webm) = (d.join("tall.mov"), d.join("dvd.mpg"), d.join("a.gif"), d.join("odd.webm"));
    make(&["-f", "lavfi", "-i", "testsrc2=s=1080x1920:r=30:d=3", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"], &tall);
    make(&["-f", "lavfi", "-i", "testsrc2=s=720x576:r=25:d=3", "-vf", "setsar=64/45", "-c:v", "mpeg2video", "-q:v", "3"], &dvd);
    make(&["-f", "lavfi", "-i", "testsrc2=s=200x100:r=10:d=3"], &gif);
    make(&["-f", "lavfi", "-i", "testsrc2=s=321x241:r=25:d=3", "-c:v", "libvpx", "-f", "webm", "-live", "1"], &webm);
    for f in [&tall, &dvd, &gif, &webm] {
        let i = ffmpeg::probe(&tools::ffprobe(), f).unwrap();
        for at in [0.2, 1.5, 2.8] {
            let px = [Seek::Key, Seek::Before].into_iter().find_map(|s| queue::picture(f, &i, at, s, (84, 88), true, &ctl));
            assert!(px.is_some_and(|p| p.iter().any(|b| *b > 60)), "{} at {at}", f.display());
        }
        let size = ffmpeg::within(i.width, i.height, (322, 182));
        assert!(queue::picture(f, &i, 2.9, Seek::Exact, size, false, &ctl).is_some(), "{}", f.display());
    }
    // told to stop, it stops
    ctl.cancel();
    assert!(queue::picture(&src, &ffmpeg::probe(&tools::ffprobe(), &src).unwrap(), 1.0, Seek::Exact, size, false, &ctl).is_none());
    let _ = std::fs::remove_dir_all(&d);
}

/// A photo Windows has no codec for is read by FFmpeg: whole, upright, in its colours; and says so when FFmpeg is not there.
#[test]
fn e2e_a_photo_windows_cannot_read() {
    if !ready() {
        return;
    }
    com();
    let d = temp("codec");
    let wic = image::factory().unwrap();
    let ctl = Ctl::default();
    let png = photo(&d, "a.png", 320, 200);
    let avif = d.join("50%20d.avif");
    make(&["-i", &png.to_string_lossy(), "-c:v", "libaom-av1", "-cpu-used", "8", "-still-picture", "1", "-f", "avif"], &avif);
    // FFmpeg's own way, whatever codec this PC has
    let to = d.join("t%03d.png");
    queue::to_png(&avif, &to, &ctl).unwrap();
    let (a, b) = (image::load(&wic, &png).unwrap(), image::load(&wic, &to).unwrap());
    assert_eq!((b.w, b.h), (320, 200));
    let far = a.data.iter().zip(&b.data).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>() / a.data.len() as u64;
    assert!(far < 8, "not the same picture: {far}");
    ok(&spec(&avif, Preset::Images, Opts { img_fmt: "jpeg".into(), ..Opts::default() }));
    // a kind Windows does not know at all goes that way by itself
    let j2k = d.join("scan.j2k");
    make(&["-i", &png.to_string_lossy(), "-c:v", "jpeg2000", "-f", "image2", "-update", "1"], &j2k);
    assert!(image::load(&wic, &j2k).is_err(), "Windows reads JPEG 2000 now: another kind is needed here");
    let read = image::read(&wic, &j2k, &|s, t| queue::to_png(s, t, &ctl)).unwrap();
    assert_eq!((read.w, read.h), (320, 200));
    // neither can: Windows' reason is the one given, and nothing stays
    let bad = d.join("bad.heic");
    std::fs::write(&bad, b"no picture").unwrap();
    let before = files_in(&d);
    let e = go(&spec(&bad, Preset::Images, Opts { img_fmt: "jpeg".into(), ..Opts::default() })).unwrap_err();
    assert!(e.starts_with("Windows cannot read this picture"), "{e}");
    assert_eq!(files_in(&d), before);
    // (real photos of a phone, when a folder of them is given)
    for f in std::env::var_os("PLUME_TEST_PHOTOS").map(|p| std::fs::read_dir(p).unwrap().flatten().map(|e| e.path()).collect::<Vec<_>>()).unwrap_or_default() {
        if ffmpeg::may_need_codec(&f) {
            queue::to_png(&f, &to, &ctl).unwrap();
            let (a, b) = (image::load(&wic, &f).unwrap(), image::load(&wic, &to).unwrap());
            let far = a.data.iter().zip(&b.data).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>() / a.data.len().max(1) as u64;
            // (for photos that name the light of television, BT.601 or BT.709, Windows' codec lifts the shadows by up to 15; FFmpeg
            // leaves them as they are written, as with every film: 8 on average on a Nokia's)
            assert!((a.w, a.h) == (b.w, b.h) && far < 10, "{}: {}x{} and {}x{}, {far}", f.display(), a.w, a.h, b.w, b.h);
            eprintln!("{}: {}x{}, {far} away from Windows' reading", f.display(), a.w, a.h);
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// The dates of the original, when they are to be kept.
#[test]
fn e2e_the_dates_of_the_original() {
    if !ready() {
        return;
    }
    com();
    let d = temp("dates");
    let (film, pic) = (video(&d, "a.mp4", 1, "160x120"), photo(&d, "b.png", 60, 40));
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_500_000_000);
    for f in [&film, &pic] {
        use std::os::windows::fs::FileTimesExt;
        std::fs::OpenOptions::new().write(true).open(f).unwrap().set_times(std::fs::FileTimes::new().set_modified(old).set_created(old)).unwrap();
    }
    for (src, preset) in [(&film, Preset::Phone), (&film, Preset::Audio), (&pic, Preset::Images), (&pic, Preset::Gif)] {
        for keep in [true, false] {
            let mut s = spec(src, preset, Opts::default());
            s.keep_date = keep;
            let m = std::fs::metadata(ok(&s).0).unwrap();
            assert_eq!((m.modified().unwrap() == old, m.created().unwrap() == old), (keep, keep), "{preset:?}");
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// A film that is already small: "Smaller file" still makes it lighter, and "For Discord" does not blow it up to fill the size.
#[test]
fn e2e_a_light_film_does_not_get_heavier() {
    if !ready() {
        return;
    }
    let d = temp("light");
    let src = d.join("light.mp4");
    // (grain, which is what costs)
    let grain = "testsrc2=s=640x360:r=25:d=6,noise=alls=12:allf=t";
    make(
        &["-f", "lavfi", "-i", grain, "-f", "lavfi", "-i", "sine=d=6", "-c:v", "libx264", "-crf", "36", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "64k"],
        &src,
    );
    let before = std::fs::metadata(&src).unwrap().len();
    let (out, _) = ok(&spec(&src, Preset::Smaller, Opts::default()));
    let smaller = std::fs::metadata(&out).unwrap().len();
    // (with the graphics card too, when this PC has one)
    let mut s = spec(&src, Preset::Smaller, Opts::default());
    s.hw = true;
    let card = std::fs::metadata(ok(&s).0).unwrap().len();
    assert!(card < before, "{before} bytes; with the graphics card {card}");
    let (out, i) = ok(&spec(&src, Preset::Discord, Opts { discord_mb: 50, ..Opts::default() }));
    let discord = std::fs::metadata(&out).unwrap().len();
    assert!(smaller < before && discord < before * 11 / 10, "{before} bytes; smaller {smaller}, for Discord {discord}");
    assert_eq!((i.width, i.height), (640, 360), "its size in pixels is not touched");
    let _ = std::fs::remove_dir_all(&d);
}
