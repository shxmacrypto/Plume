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
    Spec { src: src.to_path_buf(), preset, opts: o, out_dir: None, keep_meta: true, hw: false, extra: Vec::new() }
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
