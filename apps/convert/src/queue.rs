//! One conversion, start to finish, on a worker thread: read what the file holds, take a free output name, run
//! FFmpeg (or WIC for pictures) while reporting the progress, fall back to software when the graphics card's
//! encoder fails, try again a little smaller when a size target was missed, and clean up after a cancel or an error.

use crate::{
    ffmpeg::{self, Ctx, Hw, Info, Progress},
    image, naming,
    opts::{Opts, Preset},
    tools,
};
use std::{
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

/// What a job tells the window.
#[derive(Debug, Clone, PartialEq)]
pub enum Msg {
    /// 0..1.
    Progress(f64),
    /// A short line under the file's name ("Pass 1 of 2", "Graphics card failed: software"…).
    Note(String),
}

#[derive(Clone, Debug)]
pub struct Spec {
    pub src: PathBuf,
    pub preset: Preset,
    pub opts: Opts,
    pub out_dir: Option<PathBuf>,
    /// The folders the file came with, made again in `out_dir` (empty: none).
    pub sub: PathBuf,
    pub keep_meta: bool,
    /// The file made has the dates of the original.
    pub keep_date: bool,
    pub hw: bool,
    /// GIF from photos: the other photos of the slideshow (empty: `src` alone).
    pub extra: Vec<PathBuf>,
}

/// Cancels a running job: the flag, and FFmpeg killed.
#[derive(Default)]
pub struct Ctl {
    cancel: AtomicBool,
    child: Mutex<Option<Child>>,
    /// The job has returned (what it made on a cancel or a failure is already removed).
    done: AtomicBool,
}

impl Ctl {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        if let Some(c) = self.child.lock().unwrap().as_mut() {
            let _ = c.kill();
        }
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
    /// Said by the worker once `run` has returned.
    pub fn set_done(&self) {
        self.done.store(true, Ordering::SeqCst);
    }
    /// Waits, at most `limit`, for the job to be over (true when it is). The window waits for it when it closes:
    /// otherwise the process ends before the half-written file is removed.
    pub fn wait_done(&self, limit: std::time::Duration) -> bool {
        let start = std::time::Instant::now();
        while !self.done.load(Ordering::SeqCst) {
            if start.elapsed() >= limit {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        true
    }
}

pub const CANCELLED: &str = "cancelled";
/// Windows cannot read this picture and FFmpeg, which may, is not there yet: the window fetches it and starts again.
pub const NEEDS_FFMPEG: &str = "FFmpeg is needed for this picture";

/// The finished file (or folder) and its size.
pub fn run(spec: &Spec, ctl: &Ctl, report: &mut dyn FnMut(Msg)) -> Result<(PathBuf, u64), String> {
    // (a slideshow goes beside its first photo)
    let first = spec.extra.iter().chain([&spec.src]).min_by(|a, b| naming::by_name(a, b)).unwrap_or(&spec.src);
    let (dir, made) = naming::out_dir(first, spec.out_dir.as_deref(), &spec.sub).map_err(|e| e.to_string())?;
    let r = run_in(spec, dir, ctl, report);
    match &r {
        Ok((out, _)) if spec.keep_date => same_dates(first, out),
        Ok(_) => {}
        Err(_) => naming::unmake(&made),
    }
    r
}

/// `to` (a file) gets the dates of `from`: when it was made, when it was last written.
fn same_dates(from: &Path, to: &Path) {
    use std::os::windows::fs::FileTimesExt;
    let Ok(m) = std::fs::metadata(from) else { return };
    let mut times = std::fs::FileTimes::new();
    if let Ok(t) = m.modified() {
        times = times.set_modified(t);
    }
    if let Ok(t) = m.created() {
        times = times.set_created(t);
    }
    if to.is_file()
        && let Ok(f) = std::fs::OpenOptions::new().write(true).open(to)
    {
        let _ = f.set_times(times);
    }
}

fn run_in(spec: &Spec, dir: PathBuf, ctl: &Ctl, report: &mut dyn FnMut(Msg)) -> Result<(PathBuf, u64), String> {
    if spec.preset.is_image() {
        return run_picture(spec, &dir, ctl, report);
    }
    if ffmpeg::is_picture(&spec.src) {
        if spec.preset == Preset::Gif {
            return run_photo_gif(spec, &dir, ctl, report);
        }
        return Err("This is a picture: use the Images or GIF preset".into());
    }
    let mut info = ffmpeg::probe(&tools::ffprobe(), &spec.src)?;
    if info.duration <= 0.0 {
        // (when that fails too, the presets that need it say so)
        let _ = run_ffmpeg(&ffmpeg::length_args(&spec.src, &info), ctl, &mut |t| info.duration = t);
    }
    if ctl.cancelled() {
        return Err(CANCELLED.into());
    }
    let (output, folder) = match ffmpeg::out_ext(spec.preset, &spec.opts, &spec.src, Some(&info)) {
        Some(ext) => (naming::reserve_file(&spec.src, &dir, &ext).map_err(|e| e.to_string())?, false),
        None => (naming::reserve_folder(&spec.src, &dir, "frames").map_err(|e| e.to_string())?, true),
    };
    let passlog = passlog_path();
    let r = encode(spec, ctl, report, &info, &output, &passlog);
    clean_passlog(&passlog);
    let _ = std::fs::remove_file(ffmpeg::palette(&passlog));
    match r {
        // (FFmpeg can end well without having had a picture to write)
        Ok(()) if folder && count_files(&output) == 0 => {
            remove_made(&output, true);
            Err(last_error(""))
        }
        Ok(()) => {
            let size = if folder { folder_size(&output) } else { std::fs::metadata(&output).map(|m| m.len()).unwrap_or(0) };
            Ok((output, size))
        }
        Err(e) => {
            // only what this job created
            remove_made(&output, folder);
            Err(e)
        }
    }
}

fn encode(spec: &Spec, ctl: &Ctl, report: &mut dyn FnMut(Msg), info: &Info, output: &Path, passlog: &Path) -> Result<(), String> {
    let mut hw: Option<Hw> = None;
    if spec.hw && ffmpeg::uses_hw(spec.preset, &spec.opts, info) {
        hw = ffmpeg::hw_cached(&tools::ffmpeg());
        if let Some(h) = hw {
            report(Msg::Note(h.label().to_string()));
        }
    }
    let mut squeeze = 1.0;
    let mut tries = 0;
    loop {
        let c = Ctx { input: &spec.src, output, info, hw, keep_meta: spec.keep_meta, passlog, squeeze };
        let passes = ffmpeg::plan(spec.preset, &spec.opts, &c)?;
        match run_passes(&passes, ctl, report) {
            Ok(()) => {}
            Err(_) if ctl.cancelled() => return Err(CANCELLED.into()),
            Err(_) if hw.is_some() => {
                hw = None;
                report(Msg::Note("Graphics card encoder failed: using the processor".into()));
                report(Msg::Progress(0.0));
                continue;
            }
            Err(e) => return Err(e),
        }
        if spec.preset == Preset::Discord {
            let size = std::fs::metadata(output).map(|m| m.len()).unwrap_or(0);
            let target = ffmpeg::target_bytes(spec.opts.discord_mb);
            if size > target {
                tries += 1;
                if tries > 2 {
                    return Err("Still too big after 3 tries".into());
                }
                squeeze *= 0.85 * target as f64 / size as f64;
                report(Msg::Note("A little too big: trying again smaller".into()));
                report(Msg::Progress(0.0));
                continue;
            }
        }
        // (the card works by quality alone, and a film that is already light comes out heavier: the processor has a ceiling)
        if spec.preset == Preset::Smaller && hw.is_some() && std::fs::metadata(output).is_ok_and(|m| info.size > 0 && m.len() >= info.size) {
            hw = None;
            report(Msg::Note("A little too big: trying again smaller".into()));
            report(Msg::Progress(0.0));
            continue;
        }
        report(Msg::Progress(1.0));
        return Ok(());
    }
}

fn run_passes(passes: &[ffmpeg::Pass], ctl: &Ctl, report: &mut dyn FnMut(Msg)) -> Result<(), String> {
    let shares: Vec<(f64, f64)> = passes.iter().map(|p| (p.weight, p.span)).collect();
    for (i, pass) in passes.iter().enumerate() {
        if passes.len() > 1 {
            report(Msg::Note(format!("Pass {} of {}", i + 1, passes.len())));
        }
        run_ffmpeg(&pass.args, ctl, &mut |t| report(Msg::Progress(ffmpeg::fraction(&shares, i, t))))?;
    }
    Ok(())
}

/// Runs FFmpeg hidden, at low priority; `at`: seconds of output written so far.
pub fn run_ffmpeg(args: &[String], ctl: &Ctl, at: &mut dyn FnMut(f64)) -> Result<(), String> {
    if ctl.cancelled() {
        return Err(CANCELLED.into());
    }
    let mut child = ffmpeg::command(&tools::ffmpeg()).args(args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let out = child.stdout.take();
    let err = child.stderr.take();
    let errors = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut e) = err {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    *ctl.child.lock().unwrap() = Some(child);
    if ctl.cancelled() {
        ctl.cancel();
    }
    if let Some(out) = out {
        let mut p = Progress::default();
        for line in BufReader::new(out).lines() {
            let Ok(line) = line else { break };
            if ffmpeg::progress_line(&line, &mut p) {
                at(p.time);
            }
        }
    }
    let status = ctl.child.lock().unwrap().take().map(|mut c| c.wait());
    let stderr = errors.join().unwrap_or_default();
    if ctl.cancelled() {
        return Err(CANCELLED.into());
    }
    match status {
        Some(Ok(s)) if s.success() => Ok(()),
        _ => Err(last_error(&stderr)),
    }
}

/// One picture of a film (see `ffmpeg::frame_args`), or a little before when nothing is shown at that time (the sound of a
/// film often lasts longer than its pictures). None: it cannot be read, or `ctl` said to stop.
pub fn picture(src: &Path, info: &Info, at: f64, seek: ffmpeg::Seek, size: (u32, u32), fill: bool, ctl: &Ctl) -> Option<Vec<u8>> {
    let need = (size.0 * size.1 * 4) as usize;
    for back in [0.0, 0.5, 1.0, 2.0, 4.0, 8.0] {
        let px = first_bytes(&ffmpeg::frame_args(src, info, at - back, seek, size, fill), need, ctl)?;
        if px.len() == need {
            return Some(px);
        }
        if at <= back {
            break;
        }
    }
    None
}

/// The first `need` bytes FFmpeg writes on its standard output (fewer when it has not as many).
fn first_bytes(args: &[String], need: usize, ctl: &Ctl) -> Option<Vec<u8>> {
    if ctl.cancelled() {
        return None;
    }
    let mut child = ffmpeg::command(&tools::ffmpeg()).args(args).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let out = child.stdout.take();
    *ctl.child.lock().unwrap() = Some(child);
    if ctl.cancelled() {
        ctl.cancel();
    }
    let mut px = Vec::with_capacity(need);
    if let Some(out) = out {
        let _ = out.take(need as u64).read_to_end(&mut px);
    }
    if let Some(mut c) = ctl.child.lock().unwrap().take() {
        let _ = c.kill();
        let _ = c.wait();
    }
    (!ctl.cancelled()).then_some(px)
}

/// The last meaningful line FFmpeg wrote, without the part of FFmpeg that speaks ("[out#0/mp4 @ 000001d1]").
pub fn last_error(stderr: &str) -> String {
    // (said in many ways by many parts: the reason in plain words)
    if stderr.contains("No space left on device") {
        return "The disk is full".into();
    }
    let mut line = stderr.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("FFmpeg stopped with an error");
    while line.starts_with('[')
        && let Some((who, said)) = line.split_once("] ")
        && who.contains(['@', '#'])
    {
        line = said;
    }
    line.chars().take(200).collect()
}

fn run_picture(spec: &Spec, dir: &Path, ctl: &Ctl, report: &mut dyn FnMut(Msg)) -> Result<(PathBuf, u64), String> {
    let o = &spec.opts;
    let fmt = image::Fmt::from_name(&o.img_fmt);
    let ext = ffmpeg::out_ext(Preset::Images, o, &spec.src, None).unwrap_or_else(|| "webp".into());
    if fmt == image::Fmt::Webp && !tools::ready() {
        return Err("FFmpeg is needed for WebP".into());
    }
    let output = naming::reserve_file(&spec.src, dir, &ext).map_err(|e| e.to_string())?;
    report(Msg::Progress(0.3));
    let webp = |png: &Path, dst: &Path, q: u32| -> Result<(), String> { run_ffmpeg(&ffmpeg::webp_args(png, dst, q), ctl, &mut |_| {}) };
    let png = |src: &Path, to: &Path| to_png(src, to, ctl);
    let made = image::convert(&spec.src, &output, (fmt, o.img_quality, o.img_max), &png, &webp).and_then(|()| {
        // an empty file is not a picture: it was only the name kept for it
        let size = std::fs::metadata(&output).map(|m| m.len()).unwrap_or(0);
        if size > 0 { Ok(size) } else { Err(last_error("")) }
    });
    match made {
        Ok(size) => {
            report(Msg::Progress(1.0));
            Ok((output, size))
        }
        Err(e) => {
            remove_made(&output, false);
            Err(if ctl.cancelled() { CANCELLED.into() } else { e })
        }
    }
}

/// A PNG of a picture Windows cannot read.
pub fn to_png(src: &Path, to: &Path, ctl: &Ctl) -> Result<(), String> {
    if !tools::ready() {
        // (of the others, what Windows says of them is the whole truth)
        return Err(if ffmpeg::may_need_codec(src) { NEEDS_FFMPEG.into() } else { String::new() });
    }
    run_ffmpeg(&ffmpeg::png_args(src, to), ctl, &mut |_| {})
}

/// Photos → GIF: one photo makes a still GIF, several make a slideshow in name order. WIC reads the photos (turned
/// upright, any format Windows reads) into same-size PNG frames in a temporary folder; FFmpeg makes the GIF.
fn run_photo_gif(spec: &Spec, dir: &Path, ctl: &Ctl, report: &mut dyn FnMut(Msg)) -> Result<(PathBuf, u64), String> {
    let o = &spec.opts;
    let mut srcs: Vec<PathBuf> = std::iter::once(spec.src.clone()).chain(spec.extra.iter().cloned()).collect();
    srcs.sort_by(|a, b| naming::by_name(a, b));
    let n = srcs.len();
    let output = naming::reserve_file(&srcs[0], dir, "gif").map_err(|e| e.to_string())?;
    let frames = passlog_path().with_extension("frames");
    let r = std::fs::create_dir_all(&frames).map_err(|e| e.to_string()).and_then(|_| {
        image::gif_frames(&srcs, o.gif_width.max(16), &frames, &|src, to| to_png(src, to, ctl), &mut |i| {
            report(Msg::Progress(0.5 * (i + 1) as f64 / n as f64));
            !ctl.cancelled()
        })?;
        let total = n as f64 * o.gif_secs.max(0.02);
        let args = ffmpeg::photo_gif_args(&frames, n, o.gif_secs, o.gif_loop, &output);
        run_ffmpeg(&args, ctl, &mut |t| report(Msg::Progress(0.5 + 0.5 * (t / total).min(1.0))))
    });
    // the temporary frames are this job's own folder
    let _ = std::fs::remove_dir_all(&frames);
    match r {
        Ok(()) => {
            report(Msg::Progress(1.0));
            let size = std::fs::metadata(&output).map(|m| m.len()).unwrap_or(0);
            Ok((output, size))
        }
        Err(e) => {
            remove_made(&output, false);
            Err(if ctl.cancelled() { CANCELLED.into() } else { e })
        }
    }
}

/// Removes what a job that failed or was cancelled had started to write. Another program can hold a file that was
/// just written for a moment (an antivirus, the search indexer): a few tries, two seconds at most, so that a
/// half-made file is not left looking like a result.
fn remove_made(output: &Path, folder: bool) {
    for _ in 0..20 {
        let r = if folder { std::fs::remove_dir_all(output) } else { std::fs::remove_file(output) };
        match r {
            Ok(()) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    }
}

fn passlog_path() -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    std::env::temp_dir().join(format!("plume-convert-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)))
}

/// x264 writes "<log>-0.log" and "<log>-0.log.mbtree".
fn clean_passlog(log: &Path) {
    let (Some(dir), Some(name)) = (log.parent(), log.file_name().map(|n| n.to_string_lossy().into_owned())) else { return };
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.starts_with(&format!("{name}-")) && n.contains(".log") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

fn folder_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir).map(|rd| rd.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()).unwrap_or(0)
}

/// How many files a frames folder holds.
pub fn count_files(dir: &Path) -> usize {
    std::fs::read_dir(dir).map(|rd| rd.flatten().count()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_lines() {
        assert_eq!(last_error("a\nUnknown encoder 'h264_nvenc'\n\n"), "Unknown encoder 'h264_nvenc'");
        assert_eq!(last_error(""), "FFmpeg stopped with an error");
        assert_eq!(last_error("x\n[vost#0:0/libx264 @ 00a1] [enc:libx264 @ 00b2] Could not open encoder\n"), "Could not open encoder");
        assert_eq!(last_error("[1] of [2] x"), "[1] of [2] x");
        assert_eq!(last_error("[out#0/mp4 @ 00a1] Error writing trailer: No space left on device\nConversion failed!"), "The disk is full");
    }

    #[test]
    fn passlog_cleanup_only_takes_its_own() {
        let log = passlog_path();
        let dir = log.parent().unwrap();
        let name = log.file_name().unwrap().to_string_lossy().into_owned();
        let mine = dir.join(format!("{name}-0.log"));
        let other = dir.join(format!("{name}x-keep.log"));
        std::fs::write(&mine, b"x").unwrap();
        std::fs::write(&other, b"x").unwrap();
        clean_passlog(&log);
        assert!(!mine.exists() && other.exists());
        let _ = std::fs::remove_file(other);
    }

    #[test]
    fn waits_for_the_job_to_be_over() {
        let ctl = std::sync::Arc::new(Ctl::default());
        assert!(!ctl.wait_done(std::time::Duration::from_millis(50)), "never said: gives up");
        let c2 = ctl.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            c2.set_done();
        });
        assert!(ctl.wait_done(std::time::Duration::from_secs(5)));
        t.join().unwrap();
    }

    /// A half-made file that another program holds for a moment (an antivirus) is still removed.
    #[test]
    fn a_file_held_for_a_moment_is_still_removed() {
        use std::os::windows::fs::OpenOptionsExt;
        let f = std::env::temp_dir().join(format!("plume-convert-held-{}.mp4", std::process::id()));
        std::fs::write(&f, b"half").unwrap();
        // no sharing at all: it cannot be deleted while this handle is open
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&f).unwrap();
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(400));
            drop(held);
        });
        assert!(std::fs::remove_file(&f).is_err(), "held: one try is not enough");
        remove_made(&f, false);
        t.join().unwrap();
        assert!(!f.exists(), "removed once it was let go");
        // nothing there: no wait
        let start = std::time::Instant::now();
        remove_made(&f, false);
        assert!(start.elapsed() < std::time::Duration::from_millis(50));
    }

    #[test]
    fn cancel_before_start() {
        let ctl = Ctl::default();
        ctl.cancel();
        assert!(ctl.cancelled());
        assert_eq!(run_ffmpeg(&[], &ctl, &mut |_| {}), Err(CANCELLED.to_string()));
    }
}
