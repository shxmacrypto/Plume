//! The edit as one FFmpeg run: each clip becomes an input (seeked to what it uses), its own chain of filters
//! (speed, crop, size, colour, opacity, rotation, transitions) and is laid over a black frame at its place; texts
//! are laid over it as pictures (`title.rs` draws them); sounds are delayed to their place, faded, mixed, and the music lowered under the
//! voices when asked. The same plan, smaller and without encoding, plays in the preview.
//!
//! The filter graph is written to a file and FFmpeg runs in a folder of its own, where the texts are drawn under
//! plain names: nothing in the graph needs escaping. Its inputs are on the command line, which Windows limits: a long
//! edit is played and exported a part at a time (`parts`, `play_to`).

use crate::{
    ffmpeg::{self, Hw},
    model::{Anim, Clip, MediaKind, Motion, Project, Span, TextStyle, TrackKind},
    source,
    title::Title,
};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    Hevc,
}

impl Codec {
    pub fn key(self) -> &'static str {
        match self {
            Codec::H264 => "h264",
            Codec::Hevc => "hevc",
        }
    }
    pub fn from_key(k: &str) -> Codec {
        if k == "hevc" { Codec::Hevc } else { Codec::H264 }
    }
}

/// What to make.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// An MP4 file.
    File { path: PathBuf, codec: Codec, hw: Option<Hw> },
    /// The same without its sound: a part of a long export.
    Part { path: PathBuf, codec: Codec, hw: Option<Hw> },
    /// One frame, as a PNG.
    Picture { path: PathBuf },
    /// Raw BGRA frames on the standard output (the preview).
    Frames,
    /// Raw 48 kHz stereo 16-bit sound on the standard output (the preview).
    Sound,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// FFmpeg's arguments; the graph is in `graph.txt` next to it (see `files`).
    pub args: Vec<String>,
    pub graph: String,
    /// Texts to draw in the run's folder.
    pub titles: Vec<Title>,
    /// Seconds of output.
    pub duration: f64,
}

pub const GRAPH: &str = "graph.txt";

/// Output sizes: the shorter side is `short`, the frame `aspect` (even sides, as encoders want).
pub fn out_size(aspect: [u32; 2], short: u32) -> (u32, u32) {
    let (a, b) = (aspect[0].max(1) as f64, aspect[1].max(1) as f64);
    let even = |v: f64| ((v / 2.0).round() as u32 * 2).max(2);
    if a >= b { (even(short as f64 * a / b), even(short as f64)) } else { (even(short as f64), even(short as f64 * b / a)) }
}

/// A picture of `sw` × `sh` placed by a clip in a `w` × `h` frame: its size once scaled and cropped, and its centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Size of the whole (uncropped) picture.
    pub full_w: f64,
    pub full_h: f64,
    /// Size of what is left after the crop.
    pub w: f64,
    pub h: f64,
    pub cx: f64,
    pub cy: f64,
}

pub fn place(c: &Clip, sw: f64, sh: f64, w: f64, h: f64) -> Place {
    let (sw, sh) = (sw.max(1.0), sh.max(1.0));
    let fit = (w / sw).min(h / sh) * c.scale.max(0.01);
    let (full_w, full_h) = (sw * fit, sh * fit);
    let [l, t, r, b] = crop_of(c);
    Place { full_w, full_h, w: full_w * (1.0 - l - r), h: full_h * (1.0 - t - b), cx: w / 2.0 + c.x * w, cy: h / 2.0 + c.y * h }
}

/// The crop kept sensible: at least 5 % of the picture stays.
pub fn crop_of(c: &Clip) -> [f64; 4] {
    let [mut l, mut t, mut r, mut b] = c.crop.map(|v| v.clamp(0.0, 0.95));
    if l + r > 0.95 {
        let k = 0.95 / (l + r);
        l *= k;
        r *= k;
    }
    if t + b > 0.95 {
        let k = 0.95 / (t + b);
        t *= k;
        b *= k;
    }
    [l, t, r, b]
}

pub const FONTS: [&str; 8] = ["Segoe UI", "Arial", "Georgia", "Impact", "Consolas", "Comic Sans MS", "Times New Roman", "Verdana"];

/// "1.5" / "2" / "0.033333": short, exact enough, never with a comma.
pub fn n(v: f64) -> String {
    let t = format!("{v:.6}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t == "-0" { "0".into() } else { t.to_string() }
}

/// `atempo` only takes 0.5..2: longer changes are chained.
pub fn atempo(speed: f64) -> Vec<String> {
    let mut s = speed.clamp(0.1, 10.0);
    let mut out = Vec::new();
    while s > 2.0 {
        out.push("atempo=2".to_string());
        s /= 2.0;
    }
    while s < 0.5 {
        out.push("atempo=0.5".to_string());
        s /= 0.5;
    }
    if (s - 1.0).abs() > 1e-6 {
        out.push(format!("atempo={}", n(s)));
    }
    out
}

struct Input {
    args: Vec<String>,
}

/// One clip's use of its media: what to read and how its timeline window maps to it.
struct Use {
    input: usize,
    span: Span,
    /// Seconds of the timeline at the start of the window, and its length.
    at: f64,
    len: f64,
    /// Timeline seconds of the window before the media has anything (a handle before the media's start).
    missing: f64,
    /// Seconds of the file before it.
    from: f64,
    /// Seconds read before it, for its sound (`LEAD`): both its chains drop them.
    lead: f64,
}

fn s(v: &str) -> String {
    v.to_string()
}

/// Which video/overlay tracks have their sound used.
fn sound_on(p: &Project, track: usize) -> bool {
    !p.tracks[track].muted
}

/// A volume that is none.
const SILENT: f64 = 0.001;

/// Fades of a text happen this many seconds later in its own chain: `fade` takes no time before 0, and one may begin there.
const LATER: f64 = 60.0;

/// The fades of a text (its own animations, times the transition into or out of it: `span`), as the preview draws them
/// (`text_motion`, `Layer::alpha` × (1 − `Layer::black`)). The ramps of the transitions are those of `Project::layers`,
/// half a frame ahead.
fn text_fades(st: &TextStyle, span: &Span, a: f64, b: f64, fps: f64) -> Vec<String> {
    let l = st.anim_len.max(0.05);
    let fade = |dir: &str, from: f64, len: f64| format!("fade=t={dir}:st={}:d={}:alpha=1", n(LATER + from), n(len));
    let ramp = |dir: &str, (at, len): (i64, i64)| fade(dir, (at as f64 - 0.5) / fps, len.max(1) as f64 / fps);
    let mut out = Vec::new();
    if st.anim_in != Anim::None {
        out.push(fade("in", a, l));
    }
    if st.anim_out != Anim::None {
        out.push(fade("out", b - l, l));
    }
    out.extend(span.alpha_in.map(|w| ramp("in", w)));
    out.extend(span.black_in.map(|w| ramp("in", w)));
    out.extend(span.black_out.map(|w| ramp("out", w)));
    out
}

/// Puts the pictures of a film at `speed`, each at its time in the file. The first is held from 0, as the paused preview
/// shows it: it comes a moment later when the film begins later than its sound, and up to a frame later wherever the part
/// read begins (as small as that, it is not looked at: `LATE`).
fn paced(speed: f64, fps: &str, lead: f64) -> String {
    if lead > 0.0 {
        let l = n(lead);
        return format!("trim=start={},setpts='(PTS-if(lt(STARTT,{}),STARTPTS,{l}/TB))/{}',fps={fps}:start_time=0", n(lead - 0.001), n(lead + LATE), n(speed));
    }
    format!("setpts='(PTS-if(lt(STARTT,{}),STARTPTS,0))/{}',fps={fps}:start_time=0", n(LATE), n(speed))
}

/// Seconds: a first picture that comes this late is late; before, it is the next one of the film.
const LATE: f64 = 0.05;

/// Puts a sound at its time in the file, silence before it when it begins later than the picture. Where a part begins
/// inside the file (`from`, in seconds), FFmpeg may give the sound a few hundredths of a second late: that hole would be
/// heard at each cut, so the sound comes at once. `lead`: what was read before it, dropped here.
fn heard(from: f64, lead: f64) -> String {
    let late = if from > 0.0 { 2.0 * LATE } else { LATE };
    if lead > 0.0 {
        let l = n(lead);
        return format!("atrim=start={l},asetpts='PTS-if(lt(STARTT,{}),STARTPTS,{l}/TB)',{}", n(lead + late), ffmpeg::ON_TIME);
    }
    format!("asetpts='PTS-if(lt(STARTT,{}),STARTPTS,0)',{}", n(late), ffmpeg::ON_TIME)
}

/// Seconds a sound is read before the part that is used. AAC, MP3 and Opus say how each moment sounds with the help of the
/// one before: begun in the middle, their first hundredths of a second are nearly silent, and that is heard at each cut.
const LEAD: f64 = 0.2;

/// How far a text moves while it comes in or goes out (parts of the frame).
pub const RISE: f64 = 0.04;
pub const SLIDE: f64 = 0.08;

/// The offset of an animated text at `t` seconds (`a`..`b` its time on screen): (dx, dy) as parts of the frame,
/// and its opacity. The preview and the export (`text_fades`, `motion_expr`) follow the same curves.
pub fn text_motion(st: &TextStyle, t: f64, a: f64, b: f64) -> (f64, f64, f64) {
    let l = st.anim_len.max(0.05);
    let kin = ((t - a) / l).clamp(0.0, 1.0);
    let kout = ((b - t) / l).clamp(0.0, 1.0);
    let (mut dx, mut dy, mut alpha) = (0.0, 0.0, 1.0f64);
    match st.anim_in {
        Anim::None => {}
        Anim::Fade => alpha *= kin,
        Anim::Rise => {
            alpha *= kin;
            dy += RISE * (1.0 - kin);
        }
        Anim::Slide => {
            alpha *= kin;
            dx -= SLIDE * (1.0 - kin);
        }
    }
    match st.anim_out {
        Anim::None => {}
        Anim::Fade => alpha *= kout,
        Anim::Rise => {
            alpha *= kout;
            dy -= RISE * (1.0 - kout);
        }
        Anim::Slide => {
            alpha *= kout;
            dx += SLIDE * (1.0 - kout);
        }
    }
    (dx, dy, alpha)
}

fn motion_expr(anim_in: Anim, anim_out: Anim, slide: Anim, amount: f64, a: f64, b: f64, l: f64) -> String {
    let mut e = String::new();
    if anim_in == slide {
        e.push_str(&format!("{}{}*(1-min(1,max(0,(t-{})/{})))", if slide == Anim::Slide { "-" } else { "+" }, n(amount), n(a), n(l)));
    }
    if anim_out == slide {
        e.push_str(&format!("{}{}*(1-min(1,max(0,({}-t)/{})))", if slide == Anim::Slide { "+" } else { "-" }, n(amount), n(b), n(l)));
    }
    e
}

/// Moves a chain by `secs`, onto whole frames: `setpts` drops what follows the point, and 1.333333 s of 30 frames a
/// second is 39.99999 frames. A clip one frame early left its last one black, right before the next.
fn moved(secs: f64) -> String {
    format!("setpts=round(PTS{}/TB)", Num(secs))
}

/// The time from which something is laid over the film from `from` seconds on: half a frame before, for its first frame
/// to be there however the numbers are rounded.
fn since(from: f64, fps: f64) -> String {
    n((from - 0.5 / fps).max(0.0))
}

/// One picture shown for `frames` frames, from 0.
fn still(frames: i64, fps: &str) -> String {
    format!("loop=loop=-1:size=1:start=0,setpts=round(N/({fps}*TB)),trim=end_frame={}", frames.max(1))
}

/// The slow movement of a picture (`Motion::path`) over `window`, for a chain whose first frame is `first`.
fn motion_filter(m: Motion, (a, b): (i64, i64), first: i64) -> String {
    let k = format!("clip((on-1{:+})/{},0,1)", first - a, (b - a - 1).max(1));
    let [x, y, size] = m.path().map(|(a, b)| format!("({}{:+}*{k})", n(a), Num(b)));
    let (r, d) = (format!("({x}+{size})"), format!("({y}+{size})"));
    format!("perspective=x0='W*{x}':y0='H*{y}':x1='W*{r}':y1='H*{y}':x2='W*{x}':y2='H*{d}':x3='W*{r}':y3='H*{d}':interpolation=cubic:eval=frame")
}

/// A number written with its sign (`{:+}`), as `n` writes it.
struct Num(f64);

impl std::fmt::Display for Num {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", if self.0 < 0.0 { "-" } else { "+" }, n(self.0.abs()))
    }
}

/// The colours of the films made: those of every HD film (BT.709), and said in the file. Without it FFmpeg takes those of
/// the first film it reads, or old television's when there are only photos and texts: players then show other colours, and
/// the parts of a long film would not agree.
const BT709: &str = "format=yuv420p:color_spaces=bt709:color_ranges=tv,setparams=color_primaries=bt709:color_trc=bt709";

/// The end of the sound: a loud music over a loud film adds up to more than a file holds, and what is over would be cut
/// off flat (it crackles). Those moments only are turned down; the rest comes out as it was, sample for sample.
const CEILING: &str = "alimiter=limit=1:level=false:latency=true:attack=5:release=50";

/// The plan of a whole project (or of `sub_range` of it) for `w` × `h` at the project's frame rate.
pub fn plan(p: &Project, w: u32, h: u32, target: &Target) -> Plan {
    let fps = p.fps();
    let fps_s = p.fps.max(1).to_string();
    let total_frames = p.duration().max(1);
    let total = total_frames as f64 / fps;
    let (fw, fh) = (w as f64, h as f64);
    let want_video = !matches!(target, Target::Sound);
    let want_sound = !matches!(target, Target::Frames | Target::Part { .. } | Target::Picture { .. });

    let mut inputs: Vec<Input> = Vec::new();
    let mut graph: Vec<String> = Vec::new();
    let mut titles: Vec<Title> = Vec::new();
    // (clip id) → its input and window, so the sound of a video clip reads the same input
    let mut uses: Vec<(u64, Use)> = Vec::new();

    let media = ffmpeg::MEDIA.map(s);
    let use_of = |p: &Project, t: usize, i: usize, inputs: &mut Vec<Input>| -> Option<Use> {
        let c = &p.tracks[t].clips[i];
        let m = p.media_of(c)?;
        if m.missing || m.path.as_os_str().is_empty() {
            return None;
        }
        let span = p.span(t, i);
        let at = span.from as f64 / fps;
        let len = (span.to - span.from) as f64 / fps;
        let path = source::input(&m.path).to_string_lossy().into_owned();
        if m.kind == MediaKind::Image {
            // read once: the graph repeats it
            inputs.push(Input { args: vec![s("-framerate"), fps_s.clone(), media[0].clone(), media[1].clone(), s("-i"), path] });
            return Some(Use { input: inputs.len() - 1, span, at, len, missing: 0.0, from: 0.0, lead: 0.0 });
        }
        let pre = (c.start - span.from) as f64 / fps * c.speed;
        let src0 = c.src_in - pre;
        let missing_src = (-src0).max(0.0);
        let s0 = src0.max(0.0);
        let need = len * c.speed - missing_src + 0.5;
        let lead = if want_sound && m.has_audio && sound_on(p, t) && c.volume > SILENT { s0.min(LEAD) } else { 0.0 };
        inputs.push(Input { args: vec![s("-ss"), n(s0 - lead), s("-t"), n(need.max(0.1) + lead), media[0].clone(), media[1].clone(), s("-i"), path] });
        Some(Use { input: inputs.len() - 1, span, at, len, missing: missing_src / c.speed, from: s0, lead })
    };

    // ── pictures, bottom track first ──
    let mut cur = s("base");
    if want_video {
        graph.push(format!("color=c=black:s={w}x{h}:r={fps_s}:d={},format=rgba[base]", n(total)));
        let mut k = 0usize;
        for t in (0..p.tracks.len()).rev() {
            let tr = &p.tracks[t];
            if !tr.kind.visual() || tr.hidden {
                continue;
            }
            for i in 0..tr.clips.len() {
                let c = &tr.clips[i];
                k += 1;
                if let Some(st) = &c.text {
                    if st.text.trim().is_empty() {
                        continue;
                    }
                    let (a, b) = (c.start as f64 / fps, c.end() as f64 / fps);
                    // on screen over its span: a crossfade's handles included, as `Project::layers` shows it
                    let span = p.span(t, i);
                    let name = format!("t{k}.png");
                    inputs.push(Input { args: vec![s("-framerate"), fps_s.clone(), s("-i"), name.clone()] });
                    titles.push(Title { name, style: st.clone(), frame: (w, h) });
                    let l = st.anim_len.max(0.05);
                    let mx = motion_expr(st.anim_in, st.anim_out, Anim::Slide, SLIDE * fw, a, b, l);
                    let my = motion_expr(st.anim_in, st.anim_out, Anim::Rise, RISE * fh, a, b, l);
                    let from = span.from as f64 / fps;
                    let mut f = vec![s("format=rgba"), still(span.to - span.from, &fps_s), moved(LATER + from)];
                    f.extend(text_fades(st, &span, a, b, fps));
                    f.push(moved(-LATER));
                    graph.push(format!("[{}:v]{}[v{k}]", inputs.len() - 1, f.join(",")));
                    graph.push(format!(
                        "[{cur}][v{k}]overlay=x='{}-overlay_w/2{mx}':y='{}-overlay_h/2{my}':eof_action=pass:enable='between(t,{},{})'[o{k}]",
                        n(fw / 2.0 + (c.x * fw).round()),
                        n(fh / 2.0 + (c.y * fh).round()),
                        since(from, fps),
                        n((span.to as f64 - 0.5) / fps)
                    ));
                    cur = format!("o{k}");
                    continue;
                }
                let Some(m) = p.media_of(c).cloned() else { continue };
                let Some(u) = use_of(p, t, i, &mut inputs) else { continue };
                let frames = u.span.to - u.span.from;
                let mut f: Vec<String> = Vec::new();
                let picture = m.kind == MediaKind::Image;
                if !picture {
                    f.push(format!("{}{}", source::colours(&m.path), paced(c.speed, &fps_s, u.lead)));
                    if u.missing > 0.0 {
                        f.push(format!("tpad=start_duration={}:start_mode=clone", n(u.missing)));
                    }
                    f.push(s("tpad=stop_mode=clone:stop_duration=2"));
                    f.push(format!("trim=end_frame={frames}"));
                }
                let (mw, mh) = m.size();
                let pl = place(c, mw as f64, mh as f64, fw, fh);
                let [l, tp, r, b] = crop_of(c);
                if l + tp + r + b > 1e-4 {
                    f.push(format!("crop=w=iw*{}:h=ih*{}:x=iw*{}:y=ih*{}", n(1.0 - l - r), n(1.0 - tp - b), n(l), n(tp)));
                }
                let moves = picture && c.motion != Motion::None;
                let hdr = if picture { None } else { source::hdr(&m.path) };
                // (even sides for the filters that work on half-size colours)
                let even = |v: f64| ((v / 2.0).round() as i64 * 2).max(2);
                let (pw, ph) = if moves || hdr.is_some() { (even(pl.w), even(pl.h)) } else { ((pl.w.round() as i64).max(2), (pl.h.round() as i64).max(2)) };
                if moves {
                    // a part of it fills its place: more pixels than its place has, for that part to stay sharp
                    f.push(format!("scale={}:{}:flags=bicubic", even(pw as f64 * 1.25), even(ph as f64 * 1.25)));
                } else {
                    f.push(format!("scale={pw}:{ph}:flags=bicubic"));
                }
                if let Some(h) = hdr {
                    f.push(h.filter());
                }
                let mut from = format!("[{}:v]", u.input);
                if c.has_color() {
                    let eq = format!(
                        "eq=brightness={}:contrast={}:saturation={}",
                        n(c.brightness.clamp(-1.0, 1.0)),
                        n(c.contrast.clamp(0.0, 2.0)),
                        n(c.saturation.clamp(0.0, 3.0))
                    );
                    if picture || source::clear(&m.path) {
                        // `eq` knows no transparency: that of the picture goes beside it
                        f.push(format!("format=rgba,split[c{k}][m{k}]"));
                        graph.push(format!("{from}{}", f.join(",")));
                        graph.push(format!("[m{k}]alphaextract[n{k}]"));
                        graph.push(format!("[c{k}]{eq}[e{k}]"));
                        from = format!("[e{k}][n{k}]");
                        f = vec![s("alphamerge")];
                    } else {
                        f.push(eq);
                    }
                }
                if moves {
                    f.push(s("format=yuva444p"));
                    f.push(still(frames, &fps_s));
                    f.push(motion_filter(c.motion, p.motion_window(t, i), u.span.from));
                    f.push(format!("scale={pw}:{ph}:flags=bicubic"));
                }
                f.push(s("format=rgba"));
                if c.opacity < 0.999 {
                    f.push(format!("colorchannelmixer=aa={}", n(c.opacity.clamp(0.0, 1.0))));
                }
                if c.rotation.rem_euclid(360.0).abs() > 0.01 {
                    let a = n(c.rotation.to_radians());
                    f.push(format!("rotate={a}:c=none:ow=rotw({a}):oh=roth({a})"));
                }
                if picture && !moves {
                    f.push(still(frames, &fps_s));
                }
                f.push(moved(u.at));
                let sec = |fr: i64| n(fr as f64 / fps);
                if let Some((a, len)) = u.span.alpha_in {
                    f.push(format!("fade=t=in:st={}:d={}:alpha=1", sec(a), sec(len)));
                }
                // on the main track, a dip goes through black; above it, the picture fades out instead
                let alpha = if tr.kind == TrackKind::Video { "" } else { ":alpha=1" };
                if let Some((a, len)) = u.span.black_in {
                    f.push(format!("fade=t=in:st={}:d={}{alpha}", sec(a), sec(len)));
                }
                if let Some((a, len)) = u.span.black_out {
                    f.push(format!("fade=t=out:st={}:d={}{alpha}", sec(a), sec(len)));
                }
                graph.push(format!("{from}{}[v{k}]", f.join(",")));
                let to = u.at + u.len;
                graph.push(format!(
                    "[{cur}][v{k}]overlay=x={}-overlay_w/2:y={}-overlay_h/2:eof_action=pass:enable='between(t,{},{})'[o{k}]",
                    n(pl.cx),
                    n(pl.cy),
                    since(u.at, fps),
                    n(to - 0.5 / fps)
                ));
                cur = format!("o{k}");
                uses.push((c.id, u));
            }
        }
        let last = match target {
            Target::Frames => "format=bgra",
            Target::Picture { .. } => "format=rgb24",
            _ => BT709,
        };
        graph.push(format!("[{cur}]{last}[vout]"));
    }

    // ── sounds ──
    let mut voices: Vec<String> = Vec::new();
    let mut music: Vec<String> = Vec::new();
    if want_sound {
        let mut k = 0usize;
        for t in 0..p.tracks.len() {
            let tr = &p.tracks[t];
            if tr.kind == TrackKind::Text || !sound_on(p, t) {
                continue;
            }
            for i in 0..tr.clips.len() {
                let c = &tr.clips[i];
                k += 1;
                let Some(m) = p.media_of(c) else { continue };
                if !m.has_audio || m.kind == MediaKind::Image || c.volume <= SILENT {
                    continue;
                }
                // a video clip's sound reads the input its picture opened (when its track is shown)
                let u = match uses.iter().position(|(id, _)| *id == c.id) {
                    Some(at) => uses.remove(at).1,
                    None => match use_of(p, t, i, &mut inputs) {
                        Some(u) => u,
                        None => continue,
                    },
                };
                let mut f = vec![s("aformat=sample_rates=48000:channel_layouts=stereo"), heard(u.from, u.lead)];
                f.extend(atempo(c.speed));
                let start = u.at + u.missing;
                f.push(format!("atrim=end={}", n((u.len - u.missing).max(0.01))));
                f.push(format!("adelay={}:all=1", ((start * 1000.0).round() as i64).max(0)));
                if (c.volume - 1.0).abs() > 1e-3 {
                    f.push(format!("volume={}", n(c.volume.clamp(0.0, 4.0))));
                }
                let sec = |fr: i64| fr as f64 / fps;
                let (cs, ce) = (sec(c.start), sec(c.end()));
                if c.fade_in > 0.0 {
                    f.push(format!("afade=t=in:st={}:d={}", n(cs), n(c.fade_in.min(ce - cs))));
                }
                if c.fade_out > 0.0 {
                    let d = c.fade_out.min(ce - cs);
                    f.push(format!("afade=t=out:st={}:d={}", n(ce - d), n(d)));
                }
                for (win, dir) in [(u.span.alpha_in, "in"), (u.span.black_in, "in"), (u.span.xfade_out, "out"), (u.span.black_out, "out")] {
                    if let Some((a, len)) = win {
                        f.push(format!("afade=t={dir}:st={}:d={}", n(sec(a)), n(sec(len))));
                    }
                }
                let label = format!("a{k}");
                graph.push(format!("[{}:a]{}[{label}]", u.input, f.join(",")));
                if tr.kind == TrackKind::Music { music.push(label) } else { voices.push(label) }
            }
        }
        let mix = |graph: &mut Vec<String>, list: &[String], out: &str| {
            if list.len() == 1 {
                graph.push(format!("[{}]anull[{out}]", list[0]));
            } else {
                graph.push(format!(
                    "{}amix=inputs={}:normalize=0:dropout_transition=0[{out}]",
                    list.iter().map(|l| format!("[{l}]")).collect::<String>(),
                    list.len()
                ));
            }
        };
        graph.push(format!("anullsrc=r=48000:cl=stereo,atrim=duration={}[sil]", n(total)));
        let mut parts = vec![s("sil")];
        if !voices.is_empty() && !music.is_empty() && p.duck {
            mix(&mut graph, &voices, "voice");
            mix(&mut graph, &music, "music");
            graph.push(s("[voice]asplit=2[vk][vs]"));
            graph.push(s("[music][vs]sidechaincompress=threshold=0.02:ratio=8:attack=20:release=400[duck]"));
            parts.push(s("vk"));
            parts.push(s("duck"));
        } else {
            if !voices.is_empty() {
                mix(&mut graph, &voices, "voice");
                parts.push(s("voice"));
            }
            if !music.is_empty() {
                mix(&mut graph, &music, "music");
                parts.push(s("music"));
            }
        }
        graph.push(format!(
            "{}amix=inputs={}:duration=first:normalize=0:dropout_transition=0,{CEILING},aformat=sample_rates=48000:channel_layouts=stereo[aout]",
            parts.iter().map(|l| format!("[{l}]")).collect::<String>(),
            parts.len()
        ));
    }

    // ── the command line ──
    let mut args = vec![s("-hide_banner"), s("-nostdin"), s("-v"), s("error")];
    if matches!(target, Target::File { .. } | Target::Part { .. }) {
        args.extend([s("-y"), s("-progress"), s("pipe:1"), s("-nostats")]);
    }
    for i in &inputs {
        args.extend(i.args.iter().cloned());
    }
    args.extend([s("-/filter_complex"), s(GRAPH)]);
    match target {
        Target::File { path, codec, hw } => {
            args.extend([s("-map"), s("[vout]"), s("-map"), s("[aout]")]);
            venc(&mut args, *codec, *hw);
            args.extend([s("-c:a"), s("aac"), s("-b:a"), s("192k"), s("-ar"), s("48000")]);
            args.extend([s("-r"), fps_s.clone(), s("-t"), n(total), s("-movflags"), s("+faststart")]);
            args.push(path.to_string_lossy().into_owned());
        }
        Target::Part { path, codec, hw } => {
            args.extend([s("-map"), s("[vout]")]);
            venc(&mut args, *codec, *hw);
            args.extend([s("-r"), fps_s.clone(), s("-t"), n(total)]);
            args.push(path.to_string_lossy().into_owned());
        }
        Target::Picture { path } => {
            // (`-update`: its name is taken as it is, a "%" in it too)
            args.extend([s("-y"), s("-map"), s("[vout]"), s("-t"), n(total), s("-frames:v"), s("1"), s("-f"), s("image2"), s("-update"), s("1")]);
            args.push(path.to_string_lossy().into_owned());
        }
        Target::Frames => {
            args.extend([s("-map"), s("[vout]"), s("-t"), n(total), s("-f"), s("rawvideo"), s("-pix_fmt"), s("bgra"), s("pipe:1")]);
        }
        Target::Sound => {
            args.extend([s("-map"), s("[aout]"), s("-t"), n(total), s("-f"), s("s16le"), s("-ar"), s("48000"), s("-ac"), s("2"), s("pipe:1")]);
        }
    }
    Plan { args, graph: graph.join(";\n"), titles, duration: total }
}

/// The frames from `from` to `to` of the edit, `w` × `h`, exactly as they are in the whole of it. When a transition, a
/// sound fade or a text's animation is under way at either end, more is made (cut there, it would be lost or begin
/// again) and what is too much is dropped.
pub fn plan_range(p: &Project, from: i64, to: i64, w: u32, h: u32, target: &Target) -> Plan {
    let fps = p.fps();
    let frames = |secs: f64| (secs.max(0.0) * fps).ceil() as i64;
    let (mut start, mut end) = (from, to);
    let mut keep = |a: i64, b: i64| {
        if a < from && from < b {
            start = start.min(a.max(0));
        }
        if a < to && to < b {
            end = end.max(b.min(p.duration()));
        }
    };
    for c in p.tracks.iter().flat_map(|t| &t.clips) {
        let tl = c.trans.map_or(0, |x| x.len.max(0));
        let anim =
            |out: bool| c.text.as_ref().filter(|st| if out { st.anim_out } else { st.anim_in } != Anim::None).map_or(0, |st| frames(st.anim_len.max(0.05)));
        keep(c.start - tl, c.start + tl.max(frames(c.fade_in)).max(anim(false)));
        keep(c.end() - frames(c.fade_out).max(anim(true)), c.end());
    }
    if p.duck && *target == Target::Sound {
        // the music is already lowered when voices are heard: what lowers it listens a moment before
        start = start.min((from - 2 * p.fps as i64).max(0));
    }
    let mut plan = plan(&p.sub_range(start, end), w, h, target);
    let secs = |f: i64| f as f64 / fps;
    plan.duration = secs((to - from).max(1)).min(plan.duration - secs(from - start)).max(0.0);
    if let Some(i) = plan.args.iter().rposition(|a| a == "-t") {
        plan.args[i + 1] = n(plan.duration);
        if start < from {
            plan.args.splice(i..i, [s("-ss"), n(secs(from - start))]);
        }
    }
    plan
}

/// What the preview plays from `from` (a frame of the timeline) to `play_to`: frames or sound.
pub fn plan_play(p: &Project, from: i64, w: u32, h: u32, target: &Target) -> Plan {
    plan_range(p, from, play_to(p, from), w, h, target)
}

/// The clips one run of FFmpeg takes. More, and its command line may be longer than Windows allows (32 767 characters)
/// and hundreds of files are open at once.
const CLIPS: usize = 48;

/// Where playing from `from` stops: the end, or where too many clips would have begun (it goes on from there).
pub fn play_to(p: &Project, from: i64) -> i64 {
    let mut starts: Vec<i64> = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.end() > from).map(|c| c.start.max(from)).collect();
    starts.sort_unstable();
    // (those already there cannot be left for later)
    starts.into_iter().skip(CLIPS).find(|s| *s > from).unwrap_or_else(|| p.duration())
}

/// The parts a long edit is exported in, one after the other: from, to. One when it fits in one run.
pub fn parts(p: &Project) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    let (mut at, end) = (0, p.duration());
    while at < end {
        let to = play_to(p, at).clamp(at + 1, end);
        out.push((at, to));
        at = to;
    }
    out
}

/// The video encoder: the PC's hardware one, or x264 / x265.
pub fn venc(a: &mut Vec<String>, codec: Codec, hw: Option<Hw>) {
    let push = |a: &mut Vec<String>, items: &[&str]| a.extend(items.iter().map(|x| x.to_string()));
    match hw {
        Some(h) => {
            push(a, &["-c:v", &format!("{}_{}", codec.key(), h.suffix())]);
            match h {
                Hw::Nvenc => push(a, &["-preset", "p5", "-rc", "vbr", "-cq", if codec == Codec::H264 { "21" } else { "24" }, "-b:v", "0"]),
                Hw::Qsv => push(a, &["-preset", "medium", "-global_quality", if codec == Codec::H264 { "22" } else { "25" }]),
                Hw::Amf => push(a, &["-quality", "balanced", "-rc", "cqp", "-qp_i", "21", "-qp_p", "23", "-qp_b", "25"]),
            }
            push(a, &["-pix_fmt", if h == Hw::Nvenc { "yuv420p" } else { "nv12" }]);
        }
        None => match codec {
            Codec::H264 => push(a, &["-c:v", "libx264", "-preset", "medium", "-crf", "20", "-pix_fmt", "yuv420p"]),
            Codec::Hevc => push(a, &["-c:v", "libx265", "-preset", "medium", "-crf", "23", "-x265-params", "log-level=error", "-pix_fmt", "yuv420p"]),
        },
    }
    if codec == Codec::Hevc {
        push(a, &["-tag:v", "hvc1"]);
    }
    if codec == Codec::H264 {
        push(a, &["-profile:v", "high"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Media, TransKind, Transition, tests::sample};

    fn with_paths(mut p: Project) -> Project {
        for m in &mut p.media {
            m.path = PathBuf::from(format!(r"C:\m\{}.bin", m.id));
        }
        p
    }

    fn file(codec: Codec, hw: Option<Hw>) -> Target {
        Target::File { path: PathBuf::from(r"C:\out\a.mp4"), codec, hw }
    }

    #[test]
    fn sizes() {
        assert_eq!(out_size([16, 9], 1080), (1920, 1080));
        assert_eq!(out_size([9, 16], 1080), (1080, 1920));
        assert_eq!(out_size([1, 1], 720), (720, 720));
        assert_eq!(out_size([16, 9], 2160), (3840, 2160));
        assert_eq!(out_size([4, 5], 1080), (1080, 1350));
    }

    #[test]
    fn placing() {
        let mut c = Clip::default();
        // 16:9 in 9:16: fits the width
        let pl = place(&c, 1920.0, 1080.0, 1080.0, 1920.0);
        assert_eq!((pl.w, pl.h.round(), pl.cx, pl.cy), (1080.0, 608.0, 540.0, 960.0));
        c.scale = 2.0;
        c.x = 0.25;
        c.crop = [0.25, 0.0, 0.25, 0.5];
        let pl = place(&c, 1920.0, 1080.0, 1920.0, 1080.0);
        assert_eq!((pl.full_w, pl.w, pl.h, pl.cx), (3840.0, 1920.0, 1080.0, 1440.0));
        c.crop = [0.9, 0.0, 0.9, 0.0];
        let [l, _, r, _] = crop_of(&c);
        assert!((l + r - 0.95).abs() < 1e-9);
    }

    #[test]
    fn numbers_and_tempo() {
        assert_eq!((format!("{:+}", Num(0.18)), format!("{:+}", Num(-0.09)), format!("{:+}", Num(0.0))), ("+0.18".into(), "-0.09".into(), "+0".into()));
        assert_eq!(n(1.0), "1");
        assert_eq!(n(2.5), "2.5");
        assert_eq!(n(1.0 / 30.0), "0.033333");
        assert_eq!(n(-0.0000001), "0");
        assert_eq!(atempo(1.0), Vec::<String>::new());
        assert_eq!(atempo(4.0), vec!["atempo=2", "atempo=2"]);
        assert_eq!(atempo(0.25), vec!["atempo=0.5", "atempo=0.5"]);
        assert_eq!(atempo(3.0), vec!["atempo=2", "atempo=1.5"]);
    }

    #[test]
    fn three_clips_text_crossfade_music() {
        let mut p = sample();
        let a = p.append(100).unwrap();
        let b = p.append(100).unwrap();
        let _i = p.append(101).unwrap();
        p.clip_mut(a).unwrap().src_in = 2.0;
        p.trim_end(a, 150);
        p.move_clips(&[b, _i], -150, 0).unwrap();
        // b at twice the speed: 150 frames long, the picture moved back against it
        p.set_speed(b, 2.0);
        p.move_clips(&[_i], -150, 0).unwrap();
        p.set_transition(b, Some(Transition { kind: TransKind::Crossfade, len: 20 })).unwrap();
        p.clip_mut(b).unwrap().brightness = 0.1;
        p.clip_mut(b).unwrap().rotation = 90.0;
        p.clip_mut(b).unwrap().opacity = 0.5;
        let t = p.add_text(30, TextStyle { text: "Hello, world: 100%".into(), bg_opacity: 0.5, anim_in: Anim::Rise, ..TextStyle::default() });
        p.clip_mut(t).unwrap().y = 0.3;
        let song = p.add_music(102, 0).unwrap();
        p.trim_end(song, 390);
        p.duck = true;
        let p = with_paths(p);
        let plan = plan(&p, 1080, 1920, &file(Codec::H264, None));
        let g = &plan.graph;
        // inputs: a (seeked to its in point, a little before it for its sound: `LEAD`), b (reads 10 frames early for the crossfade), the picture, the music
        let joined = plan.args.join(" ");
        let as_media = format!(" {} -i", ffmpeg::MEDIA.join(" "));
        assert_eq!(joined.matches(&as_media).count(), 4, "each file of the person is read as a media: {joined}");
        let joined = joined.replace(&as_media, " -i");
        assert!(joined.contains(r"-ss 1.8 -t 6.033333 -i C:\m\100.bin"), "{joined}");
        assert!(g.contains("[0:v]trim=start=0.199,setpts='(PTS-if(lt(STARTT,0.25),STARTPTS,0.2/TB))/1'"), "{g}");
        assert!(g.contains("atrim=start=0.2,asetpts='PTS-if(lt(STARTT,0.3),STARTPTS,0.2/TB)'"), "{g}");
        assert!(joined.contains(r"-ss 0 -t 10.5 -i C:\m\100.bin"), "{joined}");
        assert!(joined.contains(r"-framerate 30 -i C:\m\101.bin"), "{joined}");
        assert!(g.contains("loop=loop=-1:size=1:start=0,setpts=round(N/(30*TB)),trim=end_frame=90"), "{g}");
        assert!(joined.contains(r"-i C:\m\102.bin"));
        assert!(joined.ends_with(r"-r 30 -t 13 -movflags +faststart C:\out\a.mp4"), "{joined}");
        assert!(joined.contains("-c:v libx264") && joined.contains("-c:a aac"));
        assert!(joined.contains("-/filter_complex graph.txt"));
        // b: handle before its start, missing media padded, speed, colour, opacity, rotation, crossfade
        assert!(g.contains("color=c=black:s=1080x1920:r=30:d=13"), "{g}");
        assert!(g.contains("setpts='(PTS-if(lt(STARTT,0.05),STARTPTS,0))/2',fps=30:start_time=0"), "{g}");
        assert!(g.contains("tpad=start_duration=0.333333:start_mode=clone"), "{g}");
        assert!(g.contains("eq=brightness=0.1:contrast=1:saturation=1"));
        assert!(g.contains("colorchannelmixer=aa=0.5"));
        assert!(g.contains("rotate=1.570796:c=none:ow=rotw(1.570796):oh=roth(1.570796)"));
        assert!(g.contains("setpts=round(PTS+4.666667/TB),fade=t=in:st=4.666667:d=0.666667:alpha=1"), "{g}");
        // the 16:9 clip fits the width of the 9:16 frame
        assert!(g.contains("scale=1080:608"));
        assert!(g.contains("overlay=x=540-overlay_w/2:y=960-overlay_h/2:eof_action=pass"));
        // the text: a picture drawn in the run's folder, faded and risen in, at its time
        assert!(joined.contains("-framerate 30 -i t4.png"), "{joined}");
        assert!(
            g.contains("trim=end_frame=90,setpts=round(PTS+61/TB),fade=t=in:st=61:d=0.4:alpha=1,fade=t=out:st=63.6:d=0.4:alpha=1,setpts=round(PTS-60/TB)"),
            "{g}"
        );
        assert!(g.contains("y='1536-overlay_h/2+76.8*(1-min(1,max(0,(t-1)/0.4)))'"), "{g}");
        assert!(g.contains("enable='between(t,0.983333,3.983333)'"), "{g}");
        assert_eq!(plan.titles.len(), 1);
        assert_eq!((plan.titles[0].style.text.as_str(), plan.titles[0].frame), ("Hello, world: 100%", (1080, 1920)));
        // sounds: a and b fade across the cut, the music is lowered under them
        assert!(g.contains("atempo=2"));
        assert!(g.contains("afade=t=out:st=4.666667:d=0.666667"), "{g}");
        assert!(g.contains("sidechaincompress"));
        assert!(g.contains("[sil][vk][duck]amix=inputs=3:duration=first"));
        assert!((plan.duration - 13.0).abs() < 1e-9);
    }

    #[test]
    fn hardware_and_hevc() {
        let mut p = sample();
        p.append(100).unwrap();
        let p = with_paths(p);
        let j = plan(&p, 1920, 1080, &file(Codec::Hevc, Some(Hw::Nvenc))).args.join(" ");
        assert!(j.contains("-c:v hevc_nvenc") && j.contains("-tag:v hvc1"));
        let j = plan(&p, 1920, 1080, &file(Codec::Hevc, None)).args.join(" ");
        assert!(j.contains("-c:v libx265") && j.contains("-crf 23"));
        let j = plan(&p, 1920, 1080, &file(Codec::H264, Some(Hw::Qsv))).args.join(" ");
        assert!(j.contains("-c:v h264_qsv") && j.contains("-pix_fmt nv12"));
    }

    #[test]
    fn preview_plans_and_muted_or_hidden_tracks() {
        let mut p = sample();
        p.append(100).unwrap();
        p.append(102).unwrap();
        let p = with_paths(p);
        let v = plan(&p, 640, 360, &Target::Frames);
        assert!(v.args.join(" ").ends_with("-f rawvideo -pix_fmt bgra pipe:1"));
        assert!(!v.graph.contains("[aout]"));
        assert!(v.graph.contains("format=bgra[vout]"));
        let a = plan(&p, 640, 360, &Target::Sound);
        assert!(!a.graph.contains("[vout]"));
        assert!(a.args.join(" ").contains("-f s16le -ar 48000 -ac 2 pipe:1"));
        // the video clip's sound and the song
        assert_eq!(a.graph.matches("[1:a]").count() + a.graph.matches("[0:a]").count(), 2, "{}", a.graph);
        let mut q = p.clone();
        let main = q.first_track(TrackKind::Video).unwrap();
        q.tracks[main].muted = true;
        q.tracks[main].hidden = true;
        let g = plan(&q, 640, 360, &file(Codec::H264, None)).graph;
        assert!(!g.contains("overlay=") && g.matches(":a]").count() == 1, "{g}");
        // a missing file is left out instead of failing the whole export
        let mut r = p.clone();
        r.media[0] = Media { missing: true, ..r.media[0].clone() };
        assert!(!plan(&r, 640, 360, &Target::Frames).args.join(" ").contains("100.bin"));
    }

    /// K2: the export and the preview follow tracks added and removed by hand: a picture on a new track is laid over
    /// the main one, a sound on a new track is heard, the clips of a removed track are gone and the length follows.
    #[test]
    fn export_follows_tracks_added_and_removed() {
        let mut p = sample();
        p.append(100).unwrap();
        let ov = p.add_track(TrackKind::Overlay).unwrap();
        p.add_media(101, ov, 270).unwrap();
        let snd = p.add_track(TrackKind::Audio).unwrap();
        p.add_media(102, snd, 0).unwrap();
        let p = with_paths(p);
        let full = plan(&p, 640, 360, &file(Codec::H264, None));
        let j = full.args.join(" ");
        assert!(j.contains(r"101.bin") && j.contains(r"102.bin"), "{j}");
        assert_eq!(full.graph.matches("overlay=").count(), 2, "{}", full.graph);
        assert!((full.duration - 20.0).abs() < 1e-9);
        // the preview's frames read the same layers
        assert_eq!(p.layers(280).len(), 2);
        let mut q = p.clone();
        q.remove_track(q.tracks.iter().position(|t| t.clips.iter().any(|c| c.media == Some(102))).unwrap()).unwrap();
        q.remove_track(ov).unwrap();
        let less = plan(&q, 640, 360, &file(Codec::H264, None));
        let j = less.args.join(" ");
        assert!(!j.contains(r"101.bin") && !j.contains(r"102.bin"), "{j}");
        assert_eq!(less.graph.matches("overlay=").count(), 1, "{}", less.graph);
        assert!((less.duration - 10.0).abs() < 1e-9);
        assert_eq!(q.layers(280).len(), 1);
    }

    #[test]
    fn dip_on_main_track_goes_through_black() {
        let mut p = sample();
        let _a = p.append(101).unwrap();
        let b = p.append(101).unwrap();
        p.set_transition(b, Some(Transition { kind: TransKind::Dip, len: 30 })).unwrap();
        let g = plan(&with_paths(p), 640, 360, &Target::Frames).graph;
        assert!(g.contains("fade=t=out:st=2.5:d=0.5[v1]") || g.contains("fade=t=out:st=2.5:d=0.5"), "{g}");
        assert!(g.contains("fade=t=in:st=3:d=0.5"), "{g}");
        assert!(!g.contains("alpha=1"));
    }

    /// FFmpeg itself, when the tests are given a copy of it (PLUME_TOOLS_DIR): the tests that run it say so and
    /// pass without it.
    fn ffmpeg_here() -> bool {
        let here = std::env::var_os("PLUME_TOOLS_DIR").is_some() && crate::tools::ready();
        if !here {
            eprintln!("FFmpeg not given (PLUME_TOOLS_DIR): this part is not run");
        }
        here
    }

    /// Runs a plan in a folder of its own: what it writes on its standard output.
    fn run(plan: &Plan) -> Result<Vec<u8>, String> {
        let dir = crate::export::prepare(plan, "test").map_err(|e| e.to_string())?;
        let out = crate::ffmpeg::command(&crate::tools::ffmpeg())
            .args(&plan.args)
            .current_dir(&dir)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .output();
        let _ = std::fs::remove_dir_all(&dir);
        let out = out.map_err(|e| e.to_string())?;
        if out.status.success() { Ok(out.stdout) } else { Err(String::from_utf8_lossy(&out.stderr).into_owned()) }
    }

    /// The BGRA frames of a `Target::Frames` run, `w` × `h`.
    fn frames(plan: &Plan, w: u32, h: u32) -> Vec<Vec<u8>> {
        let out = run(plan).unwrap_or_else(|e| panic!("FFmpeg: {e}\n{}", plan.graph));
        out.chunks_exact((w * h * 4) as usize).map(<[u8]>::to_vec).collect()
    }

    /// The brightest blue value in the rows `y0..y1` of a BGRA frame `w` wide (white texts on black).
    fn brightest(f: &[u8], w: u32, y0: u32, y1: u32) -> u8 {
        f[(y0 * w * 4) as usize..(y1 * w * 4) as usize].iter().step_by(4).copied().max().unwrap_or(0)
    }

    /// A media file made by FFmpeg's test sources in `dir`.
    fn make(dir: &std::path::Path, name: &str, args: &[&str]) -> PathBuf {
        let path = dir.join(name);
        let ok = crate::ffmpeg::command(&crate::tools::ffmpeg())
            .args(["-hide_banner", "-v", "error", "-y"])
            .args(args)
            .arg(&path)
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok, "FFmpeg made {name}");
        path
    }

    /// C: a text is drawn as written ("%" and "\" included: FFmpeg's own `%{…}` expansion is off), its lines centred
    /// one by one as the preview draws them.
    #[test]
    fn texts_are_drawn_as_written() {
        let mut p = Project::default();
        let written = "50% off \\ C:\\new and more\nshort";
        let st = TextStyle { text: written.into(), anim_in: Anim::None, anim_out: Anim::None, size: 0.1, ..TextStyle::default() };
        p.add_text(0, st);
        let (w, h) = (320, 180);
        let plan = plan(&p, w, h, &Target::Frames);
        assert_eq!(plan.titles[0].style.text, written);
        if !ffmpeg_here() {
            return;
        }
        let all = frames(&plan, w, h);
        assert_eq!(all.len(), 90);
        let f = &all[45];
        // the rows holding text, in two lines; the second line's middle is the frame's middle
        let lit: Vec<u32> = (0..h).filter(|y| brightest(f, w, *y, y + 1) > 128).collect();
        assert!(!lit.is_empty(), "nothing drawn");
        let gap = lit.windows(2).position(|p| p[1] > p[0] + 1).expect("two lines");
        let second = &lit[gap + 1..];
        let xs: Vec<u32> = second.iter().flat_map(|y| (0..w).filter(move |x| f[((y * w + x) * 4) as usize] > 128)).collect();
        let mid = (xs.iter().min().unwrap() + xs.iter().max().unwrap()) as f64 / 2.0;
        assert!((mid - w as f64 / 2.0).abs() < 4.0, "the short line is centred: its middle at {mid}");
    }

    /// E: a transition into a text (crossfade, dip) is in the export as the preview shows it (`Project::layers`).
    #[test]
    fn text_transitions_are_exported() {
        let mut p = Project::default();
        let plain = TextStyle { text: "AAAA".into(), anim_in: Anim::None, anim_out: Anim::None, size: 0.2, ..TextStyle::default() };
        let a = p.add_text(0, plain.clone());
        let b = p.add_text(90, TextStyle { text: "BBBB".into(), ..plain });
        assert_eq!(p.find(a).unwrap().0, p.find(b).unwrap().0, "one text track");
        p.clip_mut(a).unwrap().y = -0.25;
        p.clip_mut(b).unwrap().y = 0.25;
        let (w, h) = (320, 180);
        for (kind, at) in [(TransKind::Crossfade, [82, 85, 95, 99, 105]), (TransKind::Dip, [82, 88, 92, 98, 105])] {
            p.set_transition(b, Some(Transition { kind, len: 20 })).unwrap();
            let plan = plan(&p, w, h, &Target::Frames);
            if kind == TransKind::Crossfade {
                // on from its handle, fading in with the transition
                assert!(plan.graph.contains("between(t,2.65,"), "{}", plan.graph);
                assert!(plan.graph.contains("fade=t=in:st=62.65:d=0.666667:alpha=1"), "{}", plan.graph);
            }
            if !ffmpeg_here() {
                return;
            }
            let all = frames(&plan, w, h);
            for f in at {
                let seen = |id| p.layers(f).iter().find(|l| l.clip == id).map_or(0.0, |l| l.alpha * (1.0 - l.black));
                let (top, bottom) = (brightest(&all[f as usize], w, 0, h / 2), brightest(&all[f as usize], w, h / 2, h));
                for (id, got) in [(a, top), (b, bottom)] {
                    let want = seen(id);
                    assert!((got as f64 / 255.0 - want).abs() < 0.06, "{kind:?} frame {f}: clip {id} {got} drawn, {want:.3} in the preview");
                }
            }
        }
    }

    /// F: what plays from a frame is the export from that frame, also inside a sound fade, a transition or a
    /// text's animation that began before it.
    #[test]
    fn playing_from_a_frame_is_the_export_from_there() {
        if !ffmpeg_here() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("plume-cut-play-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let red = make(&dir, "red.png", &["-f", "lavfi", "-i", "color=c=red:s=320x180", "-frames:v", "1"]);
        let blue = make(&dir, "blue.png", &["-f", "lavfi", "-i", "testsrc2=s=320x180", "-frames:v", "1"]);
        let tone = make(&dir, "tone.wav", &["-f", "lavfi", "-i", "sine=f=440:d=4:sample_rate=48000", "-ac", "2"]);
        let mut p = Project::default();
        let pic = |id, path: &PathBuf| Media { id, kind: MediaKind::Image, width: 320, height: 180, path: path.clone(), ..Media::default() };
        p.media.push(pic(1, &red));
        p.media.push(pic(2, &blue));
        p.media.push(Media { id: 3, kind: MediaKind::Audio, duration: 4.0, has_audio: true, path: tone, ..Media::default() });
        p.next_id = 10;
        let main = p.first_track(TrackKind::Video).unwrap();
        let sound = p.first_track(TrackKind::Audio).unwrap();
        let a = p.add_media(1, main, 0).unwrap();
        p.trim_end(a, 60);
        let b = p.add_media(2, main, 60).unwrap();
        p.trim_end(b, 120);
        // a crossfade over 50..70, a text fading in over 40..70, a sound fading in over 30..90
        p.set_transition(b, Some(Transition { kind: TransKind::Crossfade, len: 20 })).unwrap();
        let t = p.add_text(40, TextStyle { text: "Hi".into(), anim_in: Anim::Fade, anim_out: Anim::None, anim_len: 1.0, ..TextStyle::default() });
        p.clip_mut(t).unwrap().y = -0.3;
        let s = p.add_media(3, sound, 30).unwrap();
        p.trim_end(s, 120);
        p.clip_mut(s).unwrap().fade_in = 2.0;
        let (w, h) = (160, 90);
        let all = frames(&plan(&p, w, h, &Target::Frames), w, h);
        let sound_all = run(&plan(&p, 16, 16, &Target::Sound)).unwrap();
        let fps = 30;
        // 100: after every fade, the text cut there (its fade-in must not begin again)
        for from in [65i64, 75, 100] {
            let play = frames(&plan_play(&p, from, w, h, &Target::Frames), w, h);
            assert_eq!(play.len() as i64, all.len() as i64 - from, "frames from {from}");
            for k in [0usize, 1, 5] {
                let (x, y) = (&all[from as usize + k], &play[k]);
                let diff = x.iter().zip(y).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                assert!(diff <= 3, "playing from {from}: frame {} differs from the export by {diff}", from as usize + k);
            }
            // the sound: 48 kHz stereo 16-bit, a tenth of a second from there
            let at = (from as usize * 48_000 / fps) * 4;
            let played = run(&plan_play(&p, from, 16, 16, &Target::Sound)).unwrap();
            let n = 4_800 * 4;
            let sample = |d: &[u8], i: usize| i16::from_le_bytes([d[i], d[i + 1]]) as i32;
            let diff = (0..n).step_by(2).map(|i| (sample(&sound_all, at + i) - sample(&played, i)).abs()).max().unwrap();
            assert!(diff <= 64, "playing from {from}: the sound differs from the export by {diff}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder of its own for a test's files.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("plume-cut-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The colour (red, green, blue) at a point of a BGRA frame `w` wide.
    fn at(f: &[u8], w: u32, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * w + x) * 4) as usize;
        [f[i + 2], f[i + 1], f[i]]
    }

    fn near(got: [u8; 3], want: [u8; 3], by: u8) -> bool {
        got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= by)
    }

    /// A project with one picture of `file` on its main track, as the window imports it.
    fn one(file: &std::path::Path) -> (Project, u64) {
        let mut p = Project::default();
        let m = Media { id: 50, ..crate::ffmpeg::probe(file).unwrap() };
        p.media.push(m);
        p.next_id = 60;
        let c = p.append(50).unwrap();
        (p, c)
    }

    /// K3, K4: an AVIF picture, and a photo that says it was taken upright (EXIF orientation 6), are exported: whole, in
    /// their proportions, the right way up.
    #[test]
    fn modern_and_turned_photos_are_exported_upright_and_whole() {
        if !ffmpeg_here() {
            return;
        }
        let dir = folder("photos");
        // red on the left, blue on the right, 400 × 300
        let two = "color=c=red:s=200x300[a];color=c=blue:s=200x300[b];[a][b]hstack";
        let jpg = make(&dir, "a.jpg", &["-filter_complex", two, "-frames:v", "1", "-q:v", "2"]);
        let avif = make(&dir, "a.avif", &["-filter_complex", two, "-frames:v", "1"]);
        // EXIF: one entry, orientation 6 (turn it a quarter clockwise to see it upright)
        let raw = std::fs::read(&jpg).unwrap();
        let exif: &[u8] = b"\xff\xe1\x00\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        let turned = dir.join("turned.jpg");
        std::fs::write(&turned, [&raw[..2], exif, &raw[2..]].concat()).unwrap();
        let (w, h) = (320, 180);
        for (file, size, left, right) in [(&jpg, (400, 300), [254, 0, 0], [0, 0, 254]), (&avif, (400, 300), [254, 0, 0], [0, 0, 254])] {
            let (p, _) = one(file);
            assert_eq!(p.media[0].size(), size, "{}", file.display());
            let all = frames(&plan(&p, w, h, &Target::Frames), w, h);
            assert_eq!(all.len(), 90, "{}", file.display());
            // 240 wide in the middle: black, red, blue, black
            let f = &all[60];
            assert!(near(at(f, w, 20, 90), [0; 3], 3) && near(at(f, w, 300, 90), [0; 3], 3));
            assert!(
                near(at(f, w, 60, 90), left, 12) && near(at(f, w, 250, 90), right, 12),
                "{}: {:?} {:?}",
                file.display(),
                at(f, w, 60, 90),
                at(f, w, 250, 90)
            );
        }
        // turned: 300 × 400, red on top, blue below; 135 wide in the frame
        let (p, _) = one(&turned);
        assert_eq!(p.media[0].size(), (300, 400));
        let f = &frames(&plan(&p, w, h, &Target::Frames), w, h)[60];
        assert!(near(at(f, w, 160, 40), [254, 0, 0], 12) && near(at(f, w, 160, 140), [0, 0, 254], 12), "{:?} {:?}", at(f, w, 160, 40), at(f, w, 160, 140));
        assert!(near(at(f, w, 85, 90), [0; 3], 3) && near(at(f, w, 235, 90), [0; 3], 3), "not stretched");
        assert!(at(f, w, 97, 40)[0] > 200 && at(f, w, 222, 40)[0] > 200, "whole");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// K2: a text is exported as the preview draws it: emoji in their colours, other scripts, on its box.
    #[test]
    fn texts_keep_their_emoji_and_scripts() {
        if !ffmpeg_here() {
            return;
        }
        let mut p = Project::default();
        let plain = TextStyle { anim_in: Anim::None, anim_out: Anim::None, size: 0.3, ..TextStyle::default() };
        let id = p.add_text(0, TextStyle { text: "\u{2764}\u{fe0f}\u{1f34e}".into(), ..plain.clone() });
        let (w, h) = (640, 360);
        let count = |f: &[u8], pick: fn([u8; 3]) -> bool| (0..w * h).filter(|i| pick(at(f, w, i % w, i / w))).count();
        let red = |c: [u8; 3]| c[0] > 180 && c[1] < 90 && c[2] < 110;
        let f = &frames(&plan(&p, w, h, &Target::Frames), w, h)[10];
        assert!(count(f, red) > 500, "a red heart and a red apple: {} red pixels", count(f, red));
        // Japanese and Arabic have letters (Segoe UI alone has no Japanese), white on a blue box
        for text in ["日本語", "مرحبا"] {
            p.clip_mut(id).unwrap().text = Some(TextStyle { text: text.into(), bg: "#0000ff".into(), bg_opacity: 1.0, ..plain.clone() });
            let f = &frames(&plan(&p, w, h, &Target::Frames), w, h)[10];
            let (white, blue) = (count(f, |c| c.iter().all(|v| *v > 200)), count(f, |c| c[2] > 200 && c[0] < 40 && c[1] < 40));
            assert!(white > 800 && blue > 5000, "{text}: {white} white, {blue} blue");
        }
    }

    /// V2: an HDR film is exported in ordinary colours: what is as bright as white paper is bright, not grey.
    #[test]
    fn hdr_films_are_not_washed_out() {
        if !ffmpeg_here() {
            return;
        }
        let dir = folder("hdr");
        // white paper (203 cd/m²): 58 % of the scale of PQ, three quarters of HLG's; read as it is written, a grey of 150
        for (transfer, level) in [("smpte2084", 581), ("arib-std-b67", 721)] {
            let src = format!("color=c=black:s=320x180:r=30:d=0.5,format=yuv420p10le,geq=lum={level}:cb=512:cr=512");
            let x265 = format!("log-level=error:colorprim=bt2020:transfer={transfer}:colormatrix=bt2020nc");
            let film =
                make(&dir, &format!("{transfer}.mp4"), &["-f", "lavfi", "-i", &src, "-c:v", "libx265", "-x265-params", &x265, "-pix_fmt", "yuv420p10le"]);
            let (p, _) = one(&film);
            assert!(crate::source::hdr(&film).is_some(), "{transfer} is found");
            let f = &frames(&plan(&p, 320, 180, &Target::Frames), 320, 180)[5];
            let [r, g, b] = at(f, 320, 160, 90);
            assert!(r.abs_diff(g) < 4 && g.abs_diff(b) < 4, "{transfer}: still grey: {r} {g} {b}");
            assert!(r > 185, "{transfer}: white paper is {r}");
            // the paused preview shows the same
            let grabbed = crate::ffmpeg::grab(&film, 0.1, 320, 180).unwrap();
            assert!(near(at(&grabbed.data, 320, 160, 90), [r, g, b], 4), "{:?}", at(&grabbed.data, 320, 160, 90));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The slow movement of a photo: what is seen at each moment is what the preview shows (`Project::motion_at`), also
    /// when playing begins in the middle.
    #[test]
    fn photos_move_as_the_preview_shows() {
        if !ffmpeg_here() {
            return;
        }
        let dir = folder("motion");
        // red, then blue from the middle on
        let pic = make(&dir, "a.png", &["-filter_complex", "color=c=red:s=640x720[a];color=c=blue:s=640x720[b];[a][b]hstack", "-frames:v", "1"]);
        let (mut p, id) = one(&pic);
        let (w, h) = (640, 360);
        // where red ends in the middle row
        let edge = |f: &[u8]| (0..w).filter(|x| at(f, w, *x, h / 2)[0] > 128).count() as f64;
        for m in [Motion::Right, Motion::Left, Motion::In] {
            p.clip_mut(id).unwrap().motion = m;
            let all = frames(&plan(&p, w, h, &Target::Frames), w, h);
            assert_eq!(all.len(), 90);
            for k in [0usize, 20, 45, 89] {
                let [x, _, size] = p.motion_at(id, k as i64);
                let want = ((0.5 - x) / size * w as f64).round();
                assert!((edge(&all[k]) - want).abs() <= 1.5, "{m:?} at {k}: {} drawn, {want} in the preview", edge(&all[k]));
                assert!(at(&all[k], w, 0, 0)[0] > 200 && at(&all[k], w, w - 1, h - 1)[2] > 200, "{m:?} at {k}: it fills the frame");
            }
            let play = frames(&plan_play(&p, 50, w, h, &Target::Frames), w, h);
            assert_eq!(play.len(), 40);
            assert!((edge(&play[0]) - edge(&all[50])).abs() <= 1.0 && (edge(&play[39]) - edge(&all[89])).abs() <= 1.0, "{m:?}: played from the middle");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The characters of a plan's command line, a space after each argument, and quotes when it has spaces.
    fn line_len(plan: &Plan) -> usize {
        plan.args.iter().map(|a| a.encode_utf16().count() + if a.contains(' ') { 3 } else { 1 }).sum()
    }

    /// K5: a film of hundreds of clips is made in parts, each with a command line Windows takes.
    #[test]
    fn hundreds_of_clips_make_short_command_lines() {
        let mut p = sample();
        // (as long as Windows' own programs take)
        let long = format!(r"C:\Users\someone\Videos\{}\clip.mp4", "a folder with a long name ".repeat(9).trim_end());
        assert!(long.len() > 255);
        p.media[0].path = PathBuf::from(&long);
        for _ in 0..400 {
            let c = p.append(100).unwrap();
            let start = p.clip(c).unwrap().start;
            p.trim_end(c, start + 40);
        }
        // each clip of a run names a file (texts are short: they would hide a line that is too long)
        for (from, to) in parts(&p) {
            let len = line_len(&plan_range(&p, from, to, 1920, 1080, &Target::Part { path: PathBuf::from("0.mp4"), codec: Codec::H264, hw: None }));
            assert!(len < 32_000, "{len} characters without captions from {from} to {to}");
        }
        // captions over them, at other times
        for i in 0..300 {
            let t = p.add_text(i * 50 + 7, TextStyle::default());
            p.trim_end(t, i * 50 + 47);
        }
        let list = parts(&p);
        assert_eq!((list[0].0, list.last().unwrap().1), (0, p.duration()));
        assert!(list.windows(2).all(|w| w[0].1 == w[1].0) && list.iter().all(|(a, b)| a < b));
        for (from, to) in &list {
            for target in [Target::Part { path: PathBuf::from("0.mp4"), codec: Codec::H264, hw: None }, Target::Sound] {
                let plan = plan_range(&p, *from, *to, 1920, 1080, &target);
                let len = line_len(&plan);
                assert!(len < 32_000, "{len} characters from {from} to {to}");
                assert!((plan.duration - (to - from) as f64 / 30.0).abs() < 1e-6);
            }
        }
        // playing: the same
        let j = line_len(&plan_play(&p, 5_000, 640, 360, &Target::Frames));
        assert!(j < 32_000 && play_to(&p, 5_000) < p.duration() && play_to(&p, 15_900) == p.duration());
        // a short edit is made at once, as before
        let mut q = sample();
        q.append(100).unwrap();
        assert_eq!(parts(&q).len(), 1);
    }

    /// K5: a film made in parts is the same as one made at once: each of its frames, their number, and its sound from
    /// one end to the other.
    #[test]
    fn a_film_made_in_parts_is_whole() {
        if !ffmpeg_here() {
            return;
        }
        let dir = folder("parts");
        // the light of its two halves says which frame it is (15 levels apart); a steady note
        let film = make(
            &dir,
            "a.mp4",
            &[
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=160x90:r=30:d=7,geq=lum='if(lt(X,80),30+15*mod(N,14),30+13*floor(N/14))':cb=128:cr=128",
                "-f",
                "lavfi",
                "-i",
                "sine=f=440:r=48000:d=7",
                "-c:v",
                "libx264",
                "-g",
                "1",
                "-crf",
                "4",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
            ],
        );
        let mut p = Project::default();
        let m = p.new_id();
        p.media.push(Media { id: m, ..crate::ffmpeg::probe(&film).unwrap() });
        for i in 0..110i64 {
            let c = p.append(m).unwrap();
            let c = p.clip_mut(c).unwrap();
            c.start = i * 4;
            c.len = 4;
            c.src_in = ((i * 37) % 200) as f64 / 30.0;
        }
        assert!(parts(&p).len() >= 3, "{:?}", parts(&p));
        let spec = crate::export::Spec { short: 90, aspect: None, codec: Codec::H264, hw: false, dir: dir.clone() };
        let mut last = 0.0;
        let (out, _) = crate::export::run(&p, &spec, &crate::ffmpeg::Ctl::default(), &mut |m| {
            if let crate::export::Msg::Progress(f) = m {
                assert!(f >= last - 1e-9, "the progress never goes back: {last} then {f}");
                last = f;
            }
        })
        .unwrap();
        let decode = |args: &[&str]| {
            let o = crate::ffmpeg::command(&crate::tools::ffmpeg()).args(["-v", "error", "-i"]).arg(&out).args(args).arg("-").output().unwrap();
            assert!(o.status.success() && o.stderr.is_empty(), "{}", String::from_utf8_lossy(&o.stderr));
            o.stdout
        };
        let (w, h) = out_size([16, 9], 90);
        let gray = decode(&["-map", "0:v", "-fps_mode", "passthrough", "-pix_fmt", "gray", "-f", "rawvideo"]);
        let n = (w * h) as usize;
        assert_eq!(gray.len() / n, 440, "as many frames as the edit");
        for (k, f) in gray.chunks_exact(n).enumerate() {
            let (i, j) = (k as i64 / 4, k as i64 % 4);
            let frame = (i * 37) % 200 + j;
            let full = |luma: i64| ((luma - 16) as f64 * 255.0 / 219.0).min(255.0);
            let want = [full(30 + 15 * (frame % 14)), full(30 + 13 * (frame / 14))];
            let row = n / 2;
            let got = [f[row + w as usize / 4] as f64, f[row + w as usize * 3 / 4] as f64];
            assert!((got[0] - want[0]).abs() < 6.0 && (got[1] - want[1]).abs() < 6.0, "frame {k}: {got:?}, not {want:?}");
        }
        let pcm = decode(&["-map", "0:a", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
        let secs = pcm.len() as f64 / 96_000.0;
        assert!((secs - 440.0 / 30.0).abs() < 0.03, "{secs} s of sound");
        // the note is never missing, at the joints neither
        for (k, b) in pcm.as_chunks::<960>().0.iter().enumerate().skip(2).take((secs * 100.0) as usize - 6) {
            let top = b.as_chunks::<2>().0.iter().map(|s| i16::from_le_bytes(*s).unsigned_abs()).max().unwrap();
            assert!(top > 1500, "silent at {} s", k as f64 / 100.0);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A picture keeps its transparency when its colours are adjusted, still, moving, or fading in; and the paused preview
    /// (`preview::adjust`, then `Frame::multiply`) shows the same.
    #[test]
    fn a_transparent_picture_stays_so_when_its_colours_change() {
        if !ffmpeg_here() {
            return;
        }
        let dir = folder("clear");
        // a half-clear orange square in the middle of clear white
        let vf = "format=rgba,geq=r='if(between(X,80,239)*between(Y,45,134),200,255)':g='if(between(X,80,239)*between(Y,45,134),100,255)':b='if(between(X,80,239)*between(Y,45,134),50,255)':a='if(between(X,80,239)*between(Y,45,134),128,0)'";
        let logo = make(&dir, "logo.png", &["-f", "lavfi", "-i", "color=c=white:s=320x180", "-vf", vf, "-frames:v", "1"]);
        let under = make(&dir, "under.png", &["-f", "lavfi", "-i", "color=c=0x204080:s=320x180", "-frames:v", "1"]);
        let (mut p, first) = one(&under);
        p.media.push(Media { id: 51, ..ffmpeg::probe(&logo).unwrap() });
        let over = p.first_track(TrackKind::Overlay).unwrap();
        let a = p.add_media(51, over, 0).unwrap();
        let b = p.add_media(51, over, 90).unwrap();
        let more = p.append(50).unwrap();
        assert_eq!((p.clip(first).unwrap().len, p.clip(more).unwrap().start), (90, 90));
        p.set_transition(b, Some(Transition { kind: TransKind::Crossfade, len: 20 })).unwrap();
        for id in [a, b] {
            let c = p.clip_mut(id).unwrap();
            (c.saturation, c.brightness) = (1.2, 0.1);
        }
        let (w, h) = (320, 180);
        for motion in [Motion::None, Motion::In] {
            p.clip_mut(b).unwrap().motion = motion;
            let all = frames(&plan(&p, w, h, &Target::Frames), w, h);
            // as the window draws it when paused
            let mut f = crate::preview::adjust(&ffmpeg::grab(&logo, 0.0, w, h).unwrap(), 0.1, 1.0, 1.2);
            f.multiply();
            let i = ((90 * w + 160) * 4) as usize;
            let below = at(&all[45], w, 5, 5);
            assert!(near(below, [0x20, 0x40, 0x80], 3), "the corner shows what is under it: {below:?}");
            let left = 1.0 - f.data[i + 3] as f64 / 255.0;
            let want: Vec<u8> = (0..3).map(|k| (f.data[i + 2 - k] as f64 + below[k] as f64 * left).round() as u8).collect();
            assert_eq!(f.data[..4], [0; 4], "clear white draws nothing");
            for k in [45usize, 150] {
                let (corner, middle) = (at(&all[k], w, 5, 5), at(&all[k], w, 160, 90));
                assert!(near(corner, below, 3), "{motion:?} {k}: {corner:?}");
                assert!(near(middle, want.clone().try_into().unwrap(), 4), "{motion:?} {k}: {middle:?} exported, {want:?} paused");
            }
            // under way: the corner never lights up
            assert!((78..112).all(|k| near(at(&all[k], w, 5, 5), below, 3)), "{motion:?}: the crossfade");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The same for a film with transparent parts (ProRes 4444).
    #[test]
    fn a_transparent_film_stays_so_when_its_colours_change() {
        if !ffmpeg_here() {
            return;
        }
        let dir = folder("clearfilm");
        let vf = "format=rgba,geq=r=200:g=100:b=50:a='if(lt(X,160),255,0)'";
        let film =
            make(&dir, "logo.mov", &["-f", "lavfi", "-i", "color=c=white:s=320x180:r=30:d=1", "-vf", vf, "-c:v", "prores_ks", "-pix_fmt", "yuva444p10le"]);
        let under = make(&dir, "under.png", &["-f", "lavfi", "-i", "color=c=0x204080:s=320x180", "-frames:v", "1"]);
        let (mut p, _) = one(&under);
        p.media.push(Media { id: 51, ..ffmpeg::probe(&film).unwrap() });
        let c = p.add_media(51, p.first_track(TrackKind::Overlay).unwrap(), 0).unwrap();
        for saturation in [1.0, 0.0] {
            p.clip_mut(c).unwrap().saturation = saturation;
            let f = &frames(&plan(&p, 320, 180, &Target::Frames), 320, 180)[15];
            let (film, clear) = (at(f, 320, 60, 90), at(f, 320, 260, 90));
            assert!(near(clear, [0x20, 0x40, 0x80], 4), "saturation {saturation}: what is under it shows: {clear:?}");
            let grey = film[0].abs_diff(film[2]) < 8;
            assert_eq!(grey, saturation == 0.0, "{film:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Photos alone, a film of old television's colours, and a part of a long film all come out in the colours of HD films,
    /// and say so: a player shows the ones that were in the file.
    #[test]
    fn films_have_the_colours_of_their_photos_and_say_which() {
        if !ffmpeg_here() {
            return;
        }
        let dir = folder("colours");
        let red = make(&dir, "red.png", &["-f", "lavfi", "-i", "color=c=0xC82828:s=320x180", "-frames:v", "1"]);
        let old = make(
            &dir,
            "old.mp4",
            &[
                "-f",
                "lavfi",
                "-i",
                "color=c=0xC82828:s=320x180:r=30:d=1,scale=out_color_matrix=smpte170m,format=yuv420p,setparams=colorspace=smpte170m",
                "-c:v",
                "libx264",
                "-crf",
                "4",
            ],
        );
        // as many screen recorders do: HD, and nothing about its colours
        let untold = make(
            &dir,
            "untold.mp4",
            &[
                "-f",
                "lavfi",
                "-i",
                "color=c=0xC82828:s=1280x720:r=30:d=1,scale=out_color_matrix=bt709,format=yuv420p,setparams=colorspace=unknown:range=unknown",
                "-c:v",
                "libx264",
                "-crf",
                "4",
            ],
        );
        // red 200, green 40, blue 40, as BT.709 writes it (BT.601 would say 91, 104, 198)
        let want = [80.0, 112.0, 198.0];
        for (name, file) in [("photo", &red), ("old film", &old), ("film that says nothing", &untold)] {
            let (p, _) = one(file);
            for (kind, target) in [
                ("whole", Target::File { path: dir.join("whole.mp4"), codec: Codec::H264, hw: None }),
                ("part", Target::Part { path: dir.join("part.mp4"), codec: Codec::Hevc, hw: None }),
            ] {
                run(&plan(&p, 320, 180, &target)).unwrap();
                let (Target::File { path, .. } | Target::Part { path, .. }) = &target else { unreachable!() };
                let o = ffmpeg::command(&crate::tools::ffprobe())
                    .args([
                        "-v",
                        "error",
                        "-select_streams",
                        "v",
                        "-show_entries",
                        "stream=color_range,color_space,color_transfer,color_primaries",
                        "-of",
                        "csv=p=0",
                    ])
                    .arg(path)
                    .output()
                    .unwrap();
                assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "tv,bt709,bt709,bt709", "{name}, {kind}");
                let o = ffmpeg::command(&crate::tools::ffmpeg())
                    .args(["-v", "error", "-i"])
                    .arg(path)
                    .args(["-frames:v", "1", "-pix_fmt", "yuv444p", "-f", "rawvideo", "-"])
                    .output()
                    .unwrap();
                let n = 320 * 180;
                let got = [0, 1, 2].map(|k| o.stdout[k * n + n / 2 + 160] as f64);
                assert!((0..3).all(|k| (got[k] - want[k]).abs() <= 4.0), "{name}, {kind}: {got:?}, not {want:?}");
            }
            // the paused preview shows them too
            let px = &ffmpeg::grab(file, 0.0, 640, 360).unwrap().data[..3];
            assert!([40, 40, 200].iter().zip(px).all(|(a, b)| (a - *b as i32).abs() <= 6), "{name}: shown as {px:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The frame shown saved as a picture: the one of the film at that moment, during a crossfade too, as large as the
    /// videos, under a name that is free.
    #[test]
    fn a_frame_saved_is_the_one_of_the_film() {
        if !ffmpeg_here() {
            return;
        }
        let dir = folder("frame");
        let a = make(&dir, "a.mp4", &["-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=3", "-c:v", "libx264", "-crf", "4", "-pix_fmt", "yuv420p"]);
        let b = make(&dir, "b.png", &["-f", "lavfi", "-i", "mandelbrot=s=640x360", "-frames:v", "1"]);
        let (mut p, _) = one(&a);
        p.name = "50% off %d".into();
        p.media.push(Media { id: 51, ..ffmpeg::probe(&b).unwrap() });
        let next = p.append(51).unwrap();
        p.set_transition(next, Some(Transition { kind: TransKind::Crossfade, len: 20 })).unwrap();
        let (w, h) = (640u32, 360u32);
        let all = frames(&plan(&p, w, h, &Target::Frames), w, h);
        let spec = crate::export::Spec { short: 360, aspect: None, codec: Codec::H264, hw: false, dir: dir.join("out") };
        for (k, at) in [0i64, 40, 92, p.duration() - 1].into_iter().enumerate() {
            let file = crate::export::picture(&p, &spec, at).unwrap();
            let name = if k == 0 { "50% off %d.png".to_string() } else { format!("50% off %d ({}).png", k + 1) };
            assert_eq!(file.file_name().unwrap().to_string_lossy(), name);
            let got = ffmpeg::grab(&file, 0.0, w, h).unwrap();
            let want = &all[at as usize];
            let far = got.data.iter().zip(want.iter()).map(|(a, b)| (*a as i32 - *b as i32).unsigned_abs() as u64).sum::<u64>() as f64 / want.len() as f64;
            assert!(far < 1.0, "frame {at}: {far} levels away");
        }
        p.media[0].path = dir.join("gone.mp4");
        assert!(crate::export::picture(&p, &spec, 5).is_err());
        assert_eq!(std::fs::read_dir(&spec.dir).unwrap().count(), 4, "nothing is left of a failure");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two loud sounds at once are more than a file holds: they are turned down together, not cut off flat (that
    /// crackles). What is not too loud is left exactly as it is.
    #[test]
    fn loud_sounds_together_do_not_crackle() {
        if !ffmpeg_here() {
            return;
        }
        let dir = folder("loud");
        let tone = |name: &str, hz: u32, vol: f64| {
            let src = format!("aevalsrc='{vol}*sin(2*PI*{hz}*t)|{vol}*sin(2*PI*{hz}*t)':s=48000:d=2");
            make(&dir, name, &["-f", "lavfi", "-i", &src, "-c:a", "pcm_s16le"])
        };
        let (a, b) = (tone("a.wav", 440, 0.8), tone("b.wav", 660, 0.8));
        let mut p = Project { duck: false, ..Project::default() };
        for (id, f) in [(50, &a), (51, &b)] {
            p.media.push(Media { id, ..ffmpeg::probe(f).unwrap() });
        }
        p.next_id = 200;
        let first = p.add_media(50, p.first_track(TrackKind::Audio).unwrap(), 0).unwrap();
        let second = p.add_media(51, p.first_track(TrackKind::Music).unwrap(), 0).unwrap();
        let heard = |p: &Project| -> Vec<f64> {
            let pcm = run(&plan(p, 16, 16, &Target::Sound)).unwrap();
            pcm.as_chunks::<4>().0.iter().map(|s| i16::from_le_bytes([s[0], s[1]]) as f64 / 32768.0).collect()
        };
        let at = |k: usize, hz: f64| 0.8 * (2.0 * std::f64::consts::PI * hz * k as f64 / 48000.0).sin();
        let loud = heard(&p);
        let flat = loud.windows(2).filter(|w| w[0].abs() > 0.9999 && w[1].abs() > 0.9999).count();
        assert!(flat < 20, "{flat} samples cut off flat of {}", loud.len());
        assert!(loud.iter().fold(0.0f64, |m, v| m.max(v.abs())) > 0.9, "still loud");
        for id in [first, second] {
            p.clip_mut(id).unwrap().volume = 0.5;
        }
        let soft = heard(&p);
        assert!(soft.len() >= 95_000);
        for (k, v) in soft.iter().enumerate().take(95_000).skip(100) {
            let want = 0.5 * (at(k, 440.0) + at(k, 660.0));
            assert!((v - want).abs() < 2e-4, "sample {k}: {v}, not {want}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A film whose sound begins later than its pictures, or before them: both are at their time in the file, from its
    /// start, after a cut, at another speed, and through a crossfade.
    #[test]
    fn sound_and_picture_that_do_not_begin_together_stay_together() {
        if !ffmpeg_here() {
            return;
        }
        let dir = folder("late");
        // a white picture and a beep, both at 1 s
        let flash = |t: f64, d: f64| format!("color=c=black:s=160x90:r=30:d={d},geq=lum='if(between(T,{},{}),235,16)':cb=128:cr=128", t - 0.01, t + 0.09);
        let beep = |t: f64, d: f64| format!("aevalsrc='if(between(t,{t},{}),0.8*sin(2*PI*1000*t),0)':s=48000:d={d}", t + 0.1);
        for (name, picture, sound) in [("sound.mkv", 0.0, 0.5), ("picture.mkv", 0.5, 0.0)] {
            let film = make(
                &dir,
                name,
                &["-itsoffset", &n(picture), "-f", "lavfi", "-i", &flash(1.0 - picture, 3.0 - picture), "-itsoffset", &n(sound), "-f", "lavfi", "-i"]
                    .into_iter()
                    .chain([beep(1.0 - sound, 3.0 - sound).as_str(), "-c:v", "libx264", "-g", "30", "-pix_fmt", "yuv420p", "-c:a", "aac"])
                    .collect::<Vec<_>>(),
            );
            let (p, c) = one(&film);
            // seconds of the first white picture and of the first loud sample, from frame `from` on
            let when = |p: &Project, from: usize| {
                let all = frames(&plan(p, 160, 90, &Target::Frames), 160, 90);
                assert_eq!(all.len() as i64, p.duration());
                let f = all.iter().skip(from).position(|f| at(f, 160, 80, 45)[0] > 150).expect("the flash");
                let pcm = run(&plan(p, 16, 16, &Target::Sound)).unwrap();
                let s = pcm.as_chunks::<4>().0.iter().skip(from * 1600).position(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() > 3000).expect("the beep");
                ((from + f) as f64 / 30.0, (from * 1600 + s) as f64 / 48_000.0)
            };
            let together = |(f, s): (f64, f64), want: f64, what: &str| {
                assert!((f - want).abs() < 0.034 && (s - want).abs() < 0.03, "{name}, {what}: seen at {f}, heard at {s}, not {want}");
            };
            together(when(&p, 0), 1.0, "whole");
            let mut q = p.clone();
            q.split(20, None);
            together(when(&q, 0), 1.0, "cut in two");
            q.delete(&[c]);
            together(when(&q, 0), 1.0, "its second half");
            let mut q = p.clone();
            q.set_speed(c, 2.0);
            together(when(&q, 0), 0.5, "twice as fast");
            // the same film again after itself, crossfaded: its second flash
            let mut q = p.clone();
            let b = q.append(50).unwrap();
            q.set_transition(b, Some(Transition { kind: TransKind::Crossfade, len: 20 })).unwrap();
            let start = q.clip(b).unwrap().start;
            together(when(&q, start as usize - 5), start as f64 / 30.0 + 1.0, "after a crossfade");
            // the outline drawn on the timeline: as it is heard
            let wave = ffmpeg::waveform(&film, 20, &ffmpeg::Ctl::default());
            let first = wave.iter().position(|v| *v > 0.2).unwrap();
            assert!((19..=21).contains(&first), "{name}: the outline shows it at {}", first as f64 / 20.0);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A project may list a playlist: what it names, elsewhere on the PC, is not opened, in any of the ways a file is
    /// read. The files that can be imported still are.
    #[test]
    fn only_media_are_read() {
        if !ffmpeg_here() {
            return;
        }
        let (dir, other) = (folder("lists"), folder("lists-other"));
        let ts =
            make(&other, "seg.ts", &["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=2", "-f", "lavfi", "-i", "sine=d=2", "-c:v", "libx264", "-c:a", "aac"]);
        let there = ts.display().to_string().replace('\\', "/");
        let m3u8 = format!("#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXTINF:2,\nfile:{there}\n#EXT-X-ENDLIST\n");
        let concat = format!("ffconcat version 1.0\nfile 'file:{there}'\n");
        let sdp = "v=0\no=- 0 0 IN IP4 127.0.0.1\ns=x\nc=IN IP4 127.0.0.1\nt=0 0\nm=audio 1 RTP/AVP 0\n".to_string();
        let ctl = ffmpeg::Ctl::default();
        for (name, text) in [("a.m3u8", &m3u8), ("a.mp4", &m3u8), ("a.png", &m3u8), ("b.ffconcat", &concat), ("b.mp4", &concat), ("c.sdp", &sdp)] {
            let f = dir.join(name);
            std::fs::write(&f, text).unwrap();
            assert!(ffmpeg::probe(&f).is_err(), "{name} is imported");
            let _ = source::look(&f);
            assert_eq!(ffmpeg::grab(&f, 0.0, 32, 18), None, "{name}");
            assert!(ffmpeg::filmstrip(&f, 2.0, false, 4, (32, 18), &ctl).is_empty() && ffmpeg::waveform(&f, 20, &ctl).is_empty(), "{name}");
            // listed by a project as a film
            let mut p = Project::default();
            p.media.push(Media { id: 50, kind: MediaKind::Video, duration: 2.0, width: 320, height: 180, has_audio: true, path: f, ..Media::default() });
            p.next_id = 60;
            p.append(50).unwrap();
            for target in [Target::Frames, Target::Sound] {
                assert!(run(&plan(&p, 32, 18, &target)).is_err(), "{name} is played");
            }
        }
        assert_eq!(ffmpeg::probe(&dir.join("a.m3u8")).unwrap_err(), "Not a video, picture or sound");
        // what people import
        let film = ["-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=0.5", "-f", "lavfi", "-i", "sine=d=0.5:sample_rate=48000"];
        let v = |more: &[&'static str]| [&film[..], more].concat();
        let picture = ["-f", "lavfi", "-i", "testsrc2=s=160x90", "-frames:v", "1"].to_vec();
        let sound = ["-f", "lavfi", "-i", "sine=d=0.5"].to_vec();
        let x264 = v(&["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"]);
        let list: Vec<(&str, Vec<&str>)> = vec![
            ("v.mp4", x264.clone()),
            ("v.mov", x264.clone()),
            ("v.m4v", v(&["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-f", "mp4"])),
            ("v.mkv", x264.clone()),
            ("v.ts", x264.clone()),
            ("v.m2ts", x264.clone()),
            ("v.flv", x264.clone()),
            ("v.webm", v(&["-c:v", "libvpx-vp9", "-c:a", "libopus"])),
            ("v.avi", v(&["-c:v", "mpeg4", "-c:a", "mp3"])),
            ("v.wmv", v(&["-c:v", "wmv2", "-c:a", "wmav2"])),
            ("v.mpg", v(&["-c:v", "mpeg2video", "-c:a", "mp2"])),
            ("v.vob", v(&["-c:v", "mpeg2video", "-c:a", "mp2"])),
            ("v.gif", vec!["-f", "lavfi", "-i", "testsrc2=s=160x90:r=10:d=0.5"]),
            ("p.png", picture.clone()),
            ("p.jpg", picture.clone()),
            ("p.bmp", picture.clone()),
            ("p.tif", picture.clone()),
            ("p.webp", picture.clone()),
            ("p.avif", picture.clone()),
            ("s.mp3", sound.clone()),
            ("s.wav", sound.clone()),
            ("s.m4a", sound.clone()),
            ("s.flac", sound.clone()),
            ("s.ogg", sound.clone()),
            ("s.opus", ["-f", "lavfi", "-i", "sine=d=0.5:sample_rate=48000"].to_vec()),
            ("s.aac", sound.clone()),
            ("s.aiff", sound.clone()),
            ("s.wma", sound),
        ];
        for (name, how) in list {
            let f = make(&dir, name, &how);
            let m = ffmpeg::probe(&f).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(m.kind, [MediaKind::Video, MediaKind::Image, MediaKind::Audio]["vps".find(&name[..1]).unwrap()], "{name}");
            if name == "v.flv" {
                // (FFmpeg cannot go to the first picture of so short an FLV: that it is read is enough)
                continue;
            }
            let (p, _) = one(&f);
            if m.visual() {
                assert!(ffmpeg::grab(&f, 0.0, 32, 18).is_some(), "{name}");
                assert!(!ffmpeg::filmstrip(&f, m.duration, m.kind == MediaKind::Image, 2, (32, 18), &ctl).is_empty(), "{name}");
                let all = frames(&plan(&p, 32, 18, &Target::Frames), 32, 18);
                assert_eq!(all.len() as i64, p.duration(), "{name}");
                assert!(brightest(&all[0], 32, 0, 18) > 100, "{name} is seen");
            }
            if m.has_audio {
                assert!(ffmpeg::waveform(&f, 20, &ctl).iter().any(|v| *v > 0.05), "{name} has an outline");
                let pcm = run(&plan(&p, 16, 16, &Target::Sound)).unwrap();
                assert!(pcm.as_chunks::<2>().0.iter().any(|s| i16::from_le_bytes(*s).unsigned_abs() > 1000), "{name} is heard");
            }
        }
        for d in [dir, other] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn text_motion_matches() {
        let st = TextStyle { anim_in: Anim::Slide, anim_out: Anim::Rise, anim_len: 0.5, ..TextStyle::default() };
        let (dx, dy, a) = text_motion(&st, 1.0, 1.0, 4.0);
        assert!((dx + SLIDE).abs() < 1e-9 && dy == 0.0 && a == 0.0);
        let (dx, dy, a) = text_motion(&st, 2.0, 1.0, 4.0);
        assert!(dx == 0.0 && dy == 0.0 && a == 1.0);
        let (_, dy, a) = text_motion(&st, 3.75, 1.0, 4.0);
        assert!((dy + RISE * 0.5).abs() < 1e-9 && (a - 0.5).abs() < 1e-9);
    }
}
