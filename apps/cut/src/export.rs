//! An export, start to finish, on a worker thread: take a free file name (never an existing file), prepare FFmpeg's
//! folder (graph, texts), encode with the graphics card when asked and fall back to the processor if it cannot start,
//! report the progress, and remove what was made after a cancel or an error. A long edit is made in parts
//! (`render::parts`): their pictures are encoded one by one and joined without being encoded again, their sounds are
//! joined as plain samples and encoded once, so nothing is heard or seen where two parts meet. The PC stays awake
//! meanwhile.

use crate::{
    ffmpeg::{self, Ctl, Hw},
    model::Project,
    render::{self, Codec, Plan, Target},
    source, title,
};
use std::{
    collections::HashMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// The export's choices.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    /// Shorter side: 720, 1080, 2160.
    pub short: u32,
    /// Frame shape; None: the project's.
    pub aspect: Option<[u32; 2]>,
    pub codec: Codec,
    pub hw: bool,
    pub dir: PathBuf,
}

/// The aspect presets: key, frame, label.
pub const ASPECTS: [(&str, Option<[u32; 2]>); 4] = [("project", None), ("16:9", Some([16, 9])), ("9:16", Some([9, 16])), ("1:1", Some([1, 1]))];

pub fn aspect_of(key: &str) -> Option<[u32; 2]> {
    ASPECTS.iter().find(|(k, _)| *k == key).and_then(|(_, a)| *a)
}

/// What the job tells the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    /// 0..1.
    Progress(f64),
    Note(String),
}

/// "Trip.mp4", then "Trip (2).mp4"… taken by creating the file.
pub fn reserve(dir: &Path, name: &str, ext: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let clean: String = name.chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c }).collect();
    let clean = clean.trim().trim_end_matches('.').to_string();
    let base = if clean.is_empty() { "Plume Cut".to_string() } else { clean };
    for k in 1..10_000 {
        let p = if k == 1 { dir.join(format!("{base}.{ext}")) } else { dir.join(format!("{base} ({k}).{ext}")) };
        match fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(_) => return Ok(p),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("no free name"))
}

/// A fresh folder for one FFmpeg run, with the graph and the texts of the plan.
pub fn prepare(plan: &Plan, tag: &str) -> io::Result<PathBuf> {
    let dir = fresh(tag)?;
    let fill = || -> io::Result<()> {
        fs::write(dir.join(render::GRAPH), &plan.graph)?;
        if !plan.titles.is_empty() {
            let painter = title::Painter::new().map_err(io::Error::other)?;
            for t in &plan.titles {
                painter.draw(t, &dir.join(&t.name)).map_err(io::Error::other)?;
            }
        }
        Ok(())
    };
    if let Err(e) = fill() {
        let _ = fs::remove_dir_all(&dir);
        return Err(e);
    }
    Ok(dir)
}

/// An empty folder of our own in the temporary files.
fn fresh(tag: &str) -> io::Result<PathBuf> {
    let dir = std::env::temp_dir().join("plume-cut").join(format!("{tag}-{}-{}", std::process::id(), ffmpeg_seq()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn ffmpeg_seq() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    N.fetch_add(1, Ordering::Relaxed)
}

/// Exports the project. Returns the file and its size.
pub fn run(p: &Project, spec: &Spec, ctl: &Ctl, report: &mut dyn FnMut(Msg)) -> Result<(PathBuf, u64), String> {
    if p.duration() <= 0 {
        return Err("The timeline is empty".into());
    }
    let aspect = spec.aspect.unwrap_or(p.aspect);
    let (w, h) = render::out_size(aspect, spec.short);
    let out = reserve(&spec.dir, &p.name, "mp4").map_err(|e| e.to_string())?;
    *ctl.out.lock().unwrap_or_else(|e| e.into_inner()) = Some(out.clone());
    let _awake = plume_ui::awake::pc("Plume Cut");
    for m in &p.media {
        // (known already, unless the export starts right after the project was opened)
        if !m.missing {
            let _ = source::look(&m.path);
        }
    }
    let mut hw: Option<Hw> = if spec.hw { ffmpeg::hw_cached() } else { None };
    if let Some(h) = hw {
        report(Msg::Note(h.label().to_string()));
    }
    let result = loop {
        let mut far = 0.0f64;
        let r = make(p, (w, h), &out, (spec.codec, hw), ctl, &mut |f| {
            far = far.max(f);
            report(Msg::Progress(f));
        });
        match r {
            Err(_) if ctl.cancelled() => break Err(ffmpeg::CANCELLED.into()),
            // the card refused: nothing was made. Stopped on the way (disk full, a file gone), the processor would
            // stop there too.
            Err(_) if hw.is_some() && far <= 0.0 => {
                hw = None;
                report(Msg::Note("Graphics card encoder failed: using the processor".into()));
            }
            r => break r,
        }
    };
    let mut writing = ctl.out.lock().unwrap_or_else(|e| e.into_inner());
    if writing.is_none() {
        // abandoned while the window closed: the file is already gone
        return Err(ffmpeg::CANCELLED.into());
    }
    *writing = None;
    drop(writing);
    match result {
        Ok(()) => {
            report(Msg::Progress(1.0));
            let size = fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
            Ok((out, size))
        }
        Err(e) => {
            let _ = fs::remove_file(&out);
            Err(e)
        }
    }
}

/// One frame of the project as a picture beside the videos exported, as large as they are. Returns its file.
pub fn picture(p: &Project, spec: &Spec, frame: i64) -> Result<PathBuf, String> {
    let (w, h) = render::out_size(spec.aspect.unwrap_or(p.aspect), spec.short);
    let out = reserve(&spec.dir, &p.name, "png").map_err(|e| e.to_string())?;
    for m in p.media.iter().filter(|m| !m.missing) {
        let _ = source::look(&m.path);
    }
    let plan = render::plan_range(p, frame, frame + 1, w, h, &Target::Picture { path: out.clone() });
    let made = go(&plan, &Ctl::default(), &mut |_| {}).and_then(|_| match fs::metadata(&out) {
        Ok(m) if m.len() > 0 => Ok(()),
        _ => Err("FFmpeg stopped with an error".into()),
    });
    match made {
        Ok(()) => Ok(out),
        Err(e) => {
            let _ = fs::remove_file(&out);
            Err(e)
        }
    }
}

/// Makes the whole film into `out`, with one encoder. `at` gets the part done, 0..1.
fn make(p: &Project, (w, h): (u32, u32), out: &Path, (codec, hw): (Codec, Option<Hw>), ctl: &Ctl, at: &mut dyn FnMut(f64)) -> Result<(), String> {
    let parts = render::parts(p);
    if parts.len() == 1 {
        let plan = render::plan(p, w, h, &Target::File { path: out.to_path_buf(), codec, hw });
        let total = plan.duration.max(0.01);
        return go(&plan, ctl, &mut |t| at((t / total).clamp(0.0, 1.0)));
    }
    let dir = fresh("parts").map_err(|e| e.to_string())?;
    let r = joined(p, &parts, (w, h), out, (codec, hw), &dir, ctl, at);
    let _ = fs::remove_dir_all(&dir);
    r
}

/// Runs a plan that writes a file.
fn go(plan: &Plan, ctl: &Ctl, at: &mut dyn FnMut(f64)) -> Result<(), String> {
    let dir = prepare(plan, "export").map_err(|e| e.to_string())?;
    let r = ffmpeg::run(&plan.args, &dir, ctl, at);
    let _ = fs::remove_dir_all(&dir);
    r
}

/// Bytes of a second of sound between FFmpeg's runs: 48 kHz, stereo, 16 bits.
const PCM: f64 = 48_000.0 * 4.0;

/// The parts made one by one in `dir`, then put together in `out`.
#[allow(clippy::too_many_arguments)]
fn joined(
    p: &Project,
    parts: &[(i64, i64)],
    (w, h): (u32, u32),
    out: &Path,
    (codec, hw): (Codec, Option<Hw>),
    dir: &Path,
    ctl: &Ctl,
    at: &mut dyn FnMut(f64),
) -> Result<(), String> {
    let io = |e: io::Error| e.to_string();
    let total = p.duration().max(1) as f64;
    let mut list = String::from("ffconcat version 1.0\n");
    let mut sound = io::BufWriter::new(fs::File::create(dir.join("sound.pcm")).map_err(io)?);
    for (i, &(from, to)) in parts.iter().enumerate() {
        let name = format!("{i}.mp4");
        let plan = render::plan_range(p, from, to, w, h, &Target::Part { path: dir.join(&name), codec, hw });
        go(&plan, ctl, &mut |t| at(((from as f64 + t * p.fps()) / total).clamp(0.0, 1.0) * 0.97))?;
        list.push_str(&format!("file {name}\nduration {}\n", render::n((to - from) as f64 / p.fps())));
        // exactly as many samples as the pictures last: the next part begins on time
        let plan = render::plan_range(p, from, to, 16, 16, &Target::Sound);
        let mut pcm = samples(&plan, ctl)?;
        let end = |f: i64| (f as f64 / p.fps() * PCM / 4.0).round() as usize * 4;
        pcm.resize(end(to) - end(from), 0);
        sound.write_all(&pcm).map_err(io)?;
    }
    sound.into_inner().map_err(|e| e.to_string())?.sync_all().map_err(io)?;
    fs::write(dir.join("list.txt"), list).map_err(io)?;
    let mut args: Vec<String> =
        ["-hide_banner", "-nostdin", "-v", "error", "-y", "-progress", "pipe:1", "-nostats", "-f", "concat", "-i", "list.txt"].map(String::from).to_vec();
    args.extend(["-f", "s16le", "-ar", "48000", "-ac", "2", "-i", "sound.pcm", "-map", "0:v", "-map", "1:a", "-c:v", "copy"].map(String::from));
    if codec == Codec::Hevc {
        args.extend(["-tag:v", "hvc1"].map(String::from));
    }
    args.extend(["-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-movflags", "+faststart"].map(String::from));
    args.push(out.to_string_lossy().into_owned());
    ffmpeg::run(&args, dir, ctl, &mut |t| at((0.97 + 0.03 * t * p.fps() / total).clamp(0.97, 1.0)))
}

/// The sound of a plan, as samples.
fn samples(plan: &Plan, ctl: &Ctl) -> Result<Vec<u8>, String> {
    let dir = prepare(plan, "sound").map_err(|e| e.to_string())?;
    let r = ffmpeg::output(&plan.args, &dir, ctl);
    let _ = fs::remove_dir_all(&dir);
    r
}

/// What the exports of this PC taught about one encoder: bits for a pixel of a frame, pixels of frames a second (0:
/// not known yet).
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Learned {
    pub bits: f64,
    pub speed: f64,
}

/// The sound of an export, bits a second.
const SOUND: f64 = 192_000.0;

/// The name an encoder is remembered by.
fn encoder(spec: &Spec) -> String {
    format!("{}{}", spec.codec.key(), if spec.hw { " card" } else { "" })
}

/// Pixels of all the frames of an export, and its seconds.
fn work(p: &Project, spec: &Spec) -> (f64, f64) {
    let (w, h) = render::out_size(spec.aspect.unwrap_or(p.aspect), spec.short);
    (w as f64 * h as f64 * p.duration().max(0) as f64, p.duration().max(0) as f64 / p.fps())
}

/// About how many bytes an export will be, and how many seconds it will take once this PC has made one like it.
pub fn guess(p: &Project, spec: &Spec, learned: &HashMap<String, Learned>) -> (u64, Option<f64>) {
    let (pixels, secs) = work(p, spec);
    let l = learned.get(&encoder(spec)).copied().unwrap_or_default();
    let bits = if l.bits > 0.0 {
        l.bits
    } else if spec.codec == Codec::Hevc {
        0.06
    } else {
        0.1
    };
    (((pixels * bits + secs * SOUND) / 8.0) as u64, (l.speed > 0.0).then(|| pixels / l.speed))
}

/// Remembers what an export weighed and took, for the next guesses.
pub fn learn(p: &Project, spec: &Spec, bytes: u64, took: f64, learned: &mut HashMap<String, Learned>) {
    let (pixels, secs) = work(p, spec);
    if pixels < 1.0 || took < 0.05 || bytes == 0 {
        return;
    }
    let bits = ((bytes as f64 * 8.0 - secs * SOUND) / pixels).clamp(0.002, 2.0);
    let l = learned.entry(encoder(spec)).or_default();
    // (half of what was known: films differ)
    let half = |old: f64, new: f64| if old > 0.0 { (old + new) / 2.0 } else { new };
    *l = Learned { bits: half(l.bits, bits), speed: half(l.speed, pixels / took) };
}

/// "12.4 MB".
pub fn size_text(b: u64) -> String {
    plume_ui::lang::size(plume_ui::dates::lang(crate::i18n::french()), &size_english(b))
}

fn size_english(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 {
        format!("{:.2} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else {
        format!("{:.0} KB", (b / 1e3).max(1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses_come_from_what_was_exported() {
        let mut p = crate::model::tests::sample();
        p.append(100).unwrap();
        let spec = Spec { short: 1080, aspect: None, codec: Codec::H264, hw: false, dir: PathBuf::new() };
        let mut learned = HashMap::new();
        let (first, time) = guess(&p, &spec, &learned);
        assert!((5_000_000..12_000_000).contains(&first), "{first}");
        assert_eq!(time, None, "no time before a first export");
        learn(&p, &spec, 20_000_000, 5.0, &mut learned);
        let (bytes, time) = guess(&p, &spec, &learned);
        assert!((bytes as i64 - 20_000_000).abs() < 10, "{bytes}");
        assert!((time.unwrap() - 5.0).abs() < 1e-6);
        // four times the pixels: four times longer; another encoder: still unknown
        assert!((guess(&p, &Spec { short: 2160, ..spec.clone() }, &learned).1.unwrap() - 20.0).abs() < 1e-6);
        assert_eq!(guess(&p, &Spec { hw: true, ..spec.clone() }, &learned).1, None);
        // an empty edit teaches nothing
        learn(&Project::default(), &spec, 100, 1.0, &mut learned);
        assert!((guess(&p, &spec, &learned).1.unwrap() - 5.0).abs() < 1e-6);
    }

    #[test]
    fn never_overwrites() {
        let d = std::env::temp_dir().join(format!("plume-cut-names-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let a = reserve(&d, "Trip: day 1?", "mp4").unwrap();
        let b = reserve(&d, "Trip: day 1?", "mp4").unwrap();
        assert_eq!(a.file_name().unwrap(), "Trip_ day 1_.mp4");
        assert_eq!(b.file_name().unwrap(), "Trip_ day 1_ (2).mp4");
        assert_eq!(reserve(&d, "  ", "mp4").unwrap().file_name().unwrap(), "Plume Cut.mp4");
        let _ = fs::remove_dir_all(&d);
        assert_eq!(aspect_of("9:16"), Some([9, 16]));
        assert_eq!(aspect_of("project"), None);
        assert_eq!(size_english(12_400_000), "12.4 MB");
    }
}
