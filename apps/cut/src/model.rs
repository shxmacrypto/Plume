//! The edit itself: the media of a project, its tracks and their clips, and every change made to them (add, move,
//! trim, split, delete, ripple delete, speed, transitions). Timeline positions are whole frames at the project's
//! frame rate, so a cut always falls on a frame; source positions are seconds in the media file.
//!
//! Nothing here touches the screen or FFmpeg: the window, the preview and the export all read the same model.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub type Id = u64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    #[default]
    Video,
    Image,
    Audio,
}

/// A file imported into the project.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Media {
    pub id: Id,
    /// Where the file is (absolute, resolved when the project is opened).
    #[serde(skip)]
    pub path: PathBuf,
    /// Saved: the path relative to the project file, and the absolute one as a fallback.
    pub rel: String,
    pub abs: String,
    pub kind: MediaKind,
    /// Seconds (0 for a still image: it lasts as long as its clip).
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub has_audio: bool,
    /// The file could not be found when the project was opened.
    #[serde(skip)]
    pub missing: bool,
}

impl Media {
    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.abs.clone())
    }
    pub fn visual(&self) -> bool {
        self.kind != MediaKind::Audio
    }
    /// `now`, just read from the same place, says the same of the file.
    pub fn same_file(&self, now: &Media) -> bool {
        (self.kind, self.width, self.height, self.has_audio) == (now.kind, now.width, now.height, now.has_audio)
            && (self.duration - now.duration).abs() < 0.05
            && (self.fps - now.fps).abs() < 0.01
    }
    /// The size of its picture as FFmpeg gets it (upright; a project of before may hold a turned photo's other size).
    pub fn size(&self) -> (u32, u32) {
        crate::source::of(&self.path).and_then(|s| s.size).unwrap_or((self.width, self.height))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrackKind {
    /// The main track: the pictures everything else sits on.
    #[default]
    Video,
    /// Pictures over the main track (picture in picture, logos, B-roll).
    Overlay,
    Text,
    /// Voices, sounds.
    Audio,
    /// The music bed (can be lowered under the other sounds).
    Music,
}

impl TrackKind {
    pub fn visual(self) -> bool {
        matches!(self, TrackKind::Video | TrackKind::Overlay | TrackKind::Text)
    }
    pub fn sound(self) -> bool {
        matches!(self, TrackKind::Audio | TrackKind::Music)
    }
    /// Can a clip of this media (None: a text) sit on this track?
    pub fn accepts(self, media: Option<MediaKind>) -> bool {
        matches!(
            (self, media),
            (TrackKind::Text, None)
                | (TrackKind::Video | TrackKind::Overlay, Some(MediaKind::Video | MediaKind::Image))
                | (TrackKind::Audio | TrackKind::Music, Some(MediaKind::Audio))
        )
    }
    /// Tracks a clip may be dragged between.
    pub fn family(self) -> u8 {
        match self {
            TrackKind::Video | TrackKind::Overlay => 0,
            TrackKind::Text => 1,
            TrackKind::Audio | TrackKind::Music => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Anim {
    #[default]
    None,
    Fade,
    /// Fades while moving up a little.
    Rise,
    /// Fades while sliding in from the left (out: to the right).
    Slide,
}

impl Anim {
    pub const ALL: [Anim; 4] = [Anim::None, Anim::Fade, Anim::Rise, Anim::Slide];
}

/// What a text clip shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextStyle {
    pub text: String,
    pub font: String,
    pub bold: bool,
    /// Height of the letters as a part of the frame's height.
    pub size: f64,
    /// "#rrggbb".
    pub color: String,
    pub bg: String,
    /// 0: no box behind the text.
    pub bg_opacity: f64,
    pub anim_in: Anim,
    pub anim_out: Anim,
    /// Seconds each animation lasts.
    pub anim_len: f64,
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            text: "Title".into(),
            font: "Segoe UI".into(),
            bold: true,
            size: 0.08,
            color: "#ffffff".into(),
            bg: "#000000".into(),
            bg_opacity: 0.0,
            anim_in: Anim::Fade,
            anim_out: Anim::Fade,
            anim_len: 0.4,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransKind {
    #[default]
    Crossfade,
    /// To black, then from black.
    Dip,
}

/// A slow movement over a picture while it is on screen (its clip keeps the same place and size).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    #[default]
    None,
    /// Towards the middle, or back from it.
    In,
    Out,
    /// The view goes to the left, to the right, up, down.
    Left,
    Right,
    Up,
    Down,
}

/// What of the picture is left out at the closest.
const MOTION: f64 = 0.18;

impl Motion {
    pub const ALL: [Motion; 7] = [Motion::None, Motion::In, Motion::Out, Motion::Left, Motion::Right, Motion::Up, Motion::Down];

    /// The part of the picture seen when `k` (0 to 1) of the time has gone: `[x, y, size]`, each as `a + b * k` (a, b),
    /// in parts of the picture's width and height.
    pub fn path(self) -> [(f64, f64); 3] {
        let (m, still) = (MOTION, (MOTION / 2.0, 0.0));
        match self {
            Motion::None => [(0.0, 0.0), (0.0, 0.0), (1.0, 0.0)],
            Motion::In => [(0.0, m / 2.0), (0.0, m / 2.0), (1.0, -m)],
            Motion::Out => [(m / 2.0, -m / 2.0), (m / 2.0, -m / 2.0), (1.0 - m, m)],
            Motion::Left => [(m, -m), still, (1.0 - m, 0.0)],
            Motion::Right => [(0.0, m), still, (1.0 - m, 0.0)],
            Motion::Up => [still, (m, -m), (1.0 - m, 0.0)],
            Motion::Down => [still, (0.0, m), (1.0 - m, 0.0)],
        }
    }

    /// `path` at `k`.
    pub fn at(self, k: f64) -> [f64; 3] {
        self.path().map(|(a, b)| a + b * k.clamp(0.0, 1.0))
    }
}

/// The way into a clip from the one just before it on the same track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transition {
    pub kind: TransKind,
    /// Frames.
    pub len: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Clip {
    pub id: Id,
    /// The media shown or heard; None for a text.
    pub media: Option<Id>,
    /// Timeline frames.
    pub start: i64,
    pub len: i64,
    /// Seconds into the media where the clip begins.
    pub src_in: f64,
    /// 2.0 plays twice as fast.
    pub speed: f64,
    /// 1.0 as recorded, up to 2.0.
    pub volume: f64,
    /// Sound fades, seconds.
    pub fade_in: f64,
    pub fade_out: f64,
    pub opacity: f64,
    /// Centre offset from the frame's centre, as parts of the frame's width and height.
    pub x: f64,
    pub y: f64,
    /// 1.0: the picture fits the frame.
    pub scale: f64,
    /// Degrees, clockwise.
    pub rotation: f64,
    /// Parts cut from the left, top, right and bottom of the picture.
    pub crop: [f64; 4],
    /// -1..1, 0 unchanged.
    pub brightness: f64,
    /// 0..2, 1 unchanged.
    pub contrast: f64,
    /// 0..2, 1 unchanged.
    pub saturation: f64,
    pub text: Option<TextStyle>,
    pub trans: Option<Transition>,
    /// The slow movement of a still picture.
    pub motion: Motion,
    /// The frames that movement takes, when the clip is a part cut by `Project::sub_range` (else its span).
    #[serde(skip)]
    pub window: Option<(i64, i64)>,
}

impl Default for Clip {
    fn default() -> Self {
        Clip {
            id: 0,
            media: None,
            start: 0,
            len: 1,
            src_in: 0.0,
            speed: 1.0,
            volume: 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
            opacity: 1.0,
            x: 0.0,
            y: 0.0,
            scale: 1.0,
            rotation: 0.0,
            crop: [0.0; 4],
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            text: None,
            trans: None,
            motion: Motion::None,
            window: None,
        }
    }
}

impl Clip {
    pub fn end(&self) -> i64 {
        self.start + self.len
    }
    /// Seconds of media the clip uses.
    pub fn src_len(&self, fps: f64) -> f64 {
        self.len as f64 / fps * self.speed
    }
    /// Seconds into the media at a timeline frame.
    pub fn src_at(&self, frame: i64, fps: f64) -> f64 {
        self.src_in + (frame - self.start) as f64 / fps * self.speed
    }
    pub fn has_color(&self) -> bool {
        self.brightness.abs() > 1e-4 || (self.contrast - 1.0).abs() > 1e-4 || (self.saturation - 1.0).abs() > 1e-4
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub id: Id,
    pub kind: TrackKind,
    /// Sound off (audio tracks and the sound of video clips).
    pub muted: bool,
    /// Pictures off.
    pub hidden: bool,
    /// Sorted by start, never overlapping.
    pub clips: Vec<Clip>,
}

impl Track {
    pub fn end(&self) -> i64 {
        self.clips.iter().map(Clip::end).max().unwrap_or(0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub version: u32,
    pub name: String,
    pub fps: u32,
    /// Width : height of the frame.
    pub aspect: [u32; 2],
    pub media: Vec<Media>,
    /// Top to bottom as the timeline shows them; pictures stack from the bottom up.
    pub tracks: Vec<Track>,
    pub next_id: Id,
    /// Lower the music while other sounds play.
    pub duck: bool,
}

impl Default for Project {
    fn default() -> Self {
        let kinds = [TrackKind::Text, TrackKind::Overlay, TrackKind::Video, TrackKind::Audio, TrackKind::Music];
        Project {
            version: 1,
            name: "Untitled".into(),
            fps: 30,
            aspect: [16, 9],
            media: Vec::new(),
            tracks: kinds.iter().enumerate().map(|(i, k)| Track { id: i as Id + 1, kind: *k, ..Track::default() }).collect(),
            next_id: kinds.len() as Id + 1,
            duck: false,
        }
    }
}

/// Why an edit was refused (shown to the user).
pub type Refused = &'static str;
pub const NO_ROOM: Refused = "No room there";
pub const MAIN_STAYS: Refused = "The main track cannot be removed";
pub const ONE_MAIN: Refused = "There is only one main track";

/// Where a clip of a visual track can be seen, transitions included.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Span {
    /// Frames it is on screen (or heard), handles included.
    pub from: i64,
    pub to: i64,
    /// Crossfade into this clip: (start, frames) of its fade from transparent.
    pub alpha_in: Option<(i64, i64)>,
    /// Crossfade out of this clip (the next one fades in over it): (start, frames), for its sound.
    pub xfade_out: Option<(i64, i64)>,
    /// Dip: from black at its start, to black at its end.
    pub black_in: Option<(i64, i64)>,
    pub black_out: Option<(i64, i64)>,
}

/// One picture to draw at a frame, bottom first.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub track: usize,
    pub clip: Id,
    /// Seconds into the media (clamped to it).
    pub src: f64,
    /// 0..1 from the transitions (times the clip's own opacity when drawn).
    pub alpha: f64,
    /// 0..1 of black over it (dip).
    pub black: f64,
}

/// The nearest point within `thr` frames of `v`.
pub fn snap(v: i64, points: &[i64], thr: i64) -> Option<i64> {
    points.iter().copied().filter(|p| (p - v).abs() <= thr).min_by_key(|p| (p - v).abs())
}

fn halves(len: i64) -> (i64, i64) {
    let a = len / 2;
    (a, len - a)
}

/// The whole frames in a time worked out in seconds: 99.9999999 are 100 (else a clip cut in two loses its last frame when
/// that edge is held, and a black one shows before the next clip).
fn whole(frames: f64) -> i64 {
    (frames + 1e-6).floor() as i64
}

impl Project {
    pub fn fps(&self) -> f64 {
        self.fps.max(1) as f64
    }

    pub fn new_id(&mut self) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn media(&self, id: Id) -> Option<&Media> {
        self.media.iter().find(|m| m.id == id)
    }

    pub fn media_of(&self, clip: &Clip) -> Option<&Media> {
        clip.media.and_then(|m| self.media(m))
    }

    /// (track, index) of a clip.
    pub fn find(&self, id: Id) -> Option<(usize, usize)> {
        self.tracks.iter().enumerate().find_map(|(t, tr)| tr.clips.iter().position(|c| c.id == id).map(|i| (t, i)))
    }

    pub fn clip(&self, id: Id) -> Option<&Clip> {
        self.find(id).map(|(t, i)| &self.tracks[t].clips[i])
    }

    pub fn clip_mut(&mut self, id: Id) -> Option<&mut Clip> {
        self.find(id).map(|(t, i)| &mut self.tracks[t].clips[i])
    }

    pub fn track_of(&self, id: Id) -> Option<&Track> {
        self.find(id).map(|(t, _)| &self.tracks[t])
    }

    /// Frames from the start to the end of the last clip.
    pub fn duration(&self) -> i64 {
        self.tracks.iter().map(Track::end).max().unwrap_or(0)
    }

    pub fn first_track(&self, kind: TrackKind) -> Option<usize> {
        self.tracks.iter().position(|t| t.kind == kind)
    }

    pub fn all_ids(&self) -> Vec<Id> {
        self.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id)).collect()
    }

    fn sort(&mut self) {
        for t in &mut self.tracks {
            t.clips.sort_by_key(|c| c.start);
        }
    }

    /// No clip of the track (other than `ignore`) overlaps [start, start + len).
    pub fn fits(&self, track: usize, start: i64, len: i64, ignore: &[Id]) -> bool {
        start >= 0
            && len > 0
            && self.tracks.get(track).is_some_and(|t| t.clips.iter().all(|c| ignore.contains(&c.id) || c.end() <= start || c.start >= start + len))
    }

    /// Frames a clip of this media lasts when it is first placed.
    pub fn natural_len(&self, media: &Media) -> i64 {
        match media.kind {
            MediaKind::Image => 3 * self.fps as i64,
            _ => whole(media.duration * self.fps()).max(1),
        }
    }

    /// A clip of `media` on `track` at `start`.
    pub fn add_media(&mut self, media: Id, track: usize, start: i64) -> Result<Id, Refused> {
        let m = self.media(media).ok_or("Unknown media")?.clone();
        let tk = self.tracks.get(track).ok_or("Unknown track")?.kind;
        if !tk.accepts(Some(m.kind)) {
            return Err("That track does not take this kind of file");
        }
        let len = self.natural_len(&m);
        if !self.fits(track, start, len, &[]) {
            return Err(NO_ROOM);
        }
        let id = self.new_id();
        self.tracks[track].clips.push(Clip { id, media: Some(media), start, len, ..Clip::default() });
        self.sort();
        Ok(id)
    }

    /// The track a media goes on by default: the main track, or the first sound track.
    pub fn home_track(&self, kind: MediaKind) -> Option<usize> {
        match kind {
            MediaKind::Audio => self.first_track(TrackKind::Audio).or_else(|| self.first_track(TrackKind::Music)),
            _ => self.first_track(TrackKind::Video),
        }
    }

    /// The home track of a media; a new one when there is none (every sound track removed by hand).
    pub fn home_or_new(&mut self, kind: MediaKind) -> Result<usize, Refused> {
        match self.home_track(kind) {
            Some(t) => Ok(t),
            None => self.add_track(if kind == MediaKind::Audio { TrackKind::Audio } else { TrackKind::Video }),
        }
    }

    /// At the end of its home track.
    pub fn append(&mut self, media: Id) -> Result<Id, Refused> {
        let kind = self.media(media).ok_or("Unknown media")?.kind;
        let track = self.home_or_new(kind)?;
        let at = self.tracks[track].end();
        self.add_media(media, track, at)
    }

    /// Inserts a track of `kind` at `index` (top to bottom order).
    pub fn insert_track(&mut self, index: usize, kind: TrackKind) -> usize {
        let id = self.new_id();
        let i = index.min(self.tracks.len());
        self.tracks.insert(i, Track { id, kind, ..Track::default() });
        i
    }

    /// The main track: the first video track, the pictures everything else sits on. It is never removed.
    pub fn is_main(&self, track: usize) -> bool {
        self.first_track(TrackKind::Video) == Some(track)
    }

    /// An empty track of `kind` added by hand, where its kind belongs (top to bottom: texts, pictures, the main
    /// track, sounds, music): a text track on top, a picture track over the other pictures, a sound track under the
    /// other sounds. Returns its index.
    pub fn add_track(&mut self, kind: TrackKind) -> Result<usize, Refused> {
        let last = |k: TrackKind| self.tracks.iter().rposition(|t| t.kind == k);
        let at = match kind {
            TrackKind::Video if self.first_track(TrackKind::Video).is_some() => return Err(ONE_MAIN),
            TrackKind::Video => self.tracks.iter().position(|t| t.kind.sound()).unwrap_or(self.tracks.len()),
            TrackKind::Text => 0,
            TrackKind::Overlay => self
                .tracks
                .iter()
                .position(|t| matches!(t.kind, TrackKind::Overlay | TrackKind::Video))
                .unwrap_or_else(|| last(TrackKind::Text).map_or(0, |i| i + 1)),
            TrackKind::Audio => last(TrackKind::Audio).map(|i| i + 1).or_else(|| self.first_track(TrackKind::Music)).unwrap_or(self.tracks.len()),
            TrackKind::Music => self.tracks.len(),
        };
        Ok(self.insert_track(at, kind))
    }

    /// Removes a track with its clips (never the main one). Returns how many clips went with it.
    pub fn remove_track(&mut self, track: usize) -> Result<usize, Refused> {
        if track >= self.tracks.len() {
            return Err("Unknown track");
        }
        if self.is_main(track) {
            return Err(MAIN_STAYS);
        }
        Ok(self.tracks.remove(track).clips.len())
    }

    /// A text clip at `at`: on a text track with room, or on a new one above the others.
    pub fn add_text(&mut self, at: i64, style: TextStyle) -> Id {
        let len = 3 * self.fps as i64;
        let track = (0..self.tracks.len()).find(|&t| self.tracks[t].kind == TrackKind::Text && self.fits(t, at, len, &[]));
        let track = match track {
            Some(t) => t,
            None => self.insert_track(0, TrackKind::Text),
        };
        let id = self.new_id();
        self.tracks[track].clips.push(Clip { id, start: at.max(0), len, text: Some(style), ..Clip::default() });
        self.sort();
        id
    }

    /// A music file on the music track (a new one when the existing are busy there).
    pub fn add_music(&mut self, media: Id, at: i64) -> Result<Id, Refused> {
        let m = self.media(media).ok_or("Unknown media")?.clone();
        if m.kind != MediaKind::Audio {
            return Err("That is not a sound file");
        }
        let len = self.natural_len(&m);
        let track = (0..self.tracks.len()).find(|&t| self.tracks[t].kind == TrackKind::Music && self.fits(t, at, len, &[]));
        let track = match track {
            Some(t) => t,
            None => self.insert_track(self.tracks.len(), TrackKind::Music),
        };
        self.add_media(media, track, at)
    }

    /// A voice just recorded, `len` frames from `at` once its first `lead` seconds are left out: on a sound track with room there, else on a new one. Returns its
    /// media and its clip.
    pub fn add_voice(&mut self, media: Media, lead: f64, at: i64, len: i64) -> (Id, Id) {
        let m = self.new_id();
        self.media.push(Media { id: m, ..media });
        let track = (0..self.tracks.len()).find(|&t| self.tracks[t].kind == TrackKind::Audio && !self.tracks[t].muted && self.fits(t, at, len, &[]));
        let track = track.unwrap_or_else(|| {
            let after = self.tracks.iter().rposition(|t| t.kind == TrackKind::Audio).map(|i| i + 1);
            self.insert_track(after.or_else(|| self.first_track(TrackKind::Music)).unwrap_or(self.tracks.len()), TrackKind::Audio)
        });
        let id = self.new_id();
        self.tracks[track].clips.push(Clip { id, media: Some(m), start: at, len, src_in: lead, ..Clip::default() });
        self.sort();
        (m, id)
    }

    /// Cuts the clips under `at` in two (only `among` when given). Returns the ids of the new right halves.
    pub fn split(&mut self, at: i64, among: Option<&[Id]>) -> Vec<Id> {
        let fps = self.fps();
        let mut cuts = Vec::new();
        for t in 0..self.tracks.len() {
            for i in 0..self.tracks[t].clips.len() {
                let c = &self.tracks[t].clips[i];
                if c.start < at && at < c.end() && among.is_none_or(|ids| ids.contains(&c.id)) {
                    cuts.push((t, c.id));
                }
            }
        }
        let mut made = Vec::new();
        for (t, id) in cuts {
            let new_id = self.new_id();
            let tr = &mut self.tracks[t];
            let Some(i) = tr.clips.iter().position(|c| c.id == id) else { continue };
            let left = &mut tr.clips[i];
            let mut right = left.clone();
            let cut = at - left.start;
            right.id = new_id;
            right.start = at;
            right.len = left.len - cut;
            right.src_in = left.src_in + cut as f64 / fps * left.speed;
            right.trans = None;
            right.fade_in = 0.0;
            left.len = cut;
            left.fade_out = 0.0;
            tr.clips.insert(i + 1, right);
            made.push(new_id);
        }
        self.check_transitions();
        made
    }

    /// How far the media allows a clip to reach: (earliest start, latest end) in frames, from its source alone.
    fn source_bounds(&self, c: &Clip) -> (i64, i64) {
        let fps = self.fps();
        match self.media_of(c) {
            Some(m) if m.kind != MediaKind::Image && m.duration > 0.0 => {
                let before = whole(c.src_in / c.speed * fps);
                let after = whole((m.duration - c.src_in) / c.speed * fps);
                (c.start - before, c.start + after.max(1))
            }
            _ => (i64::MIN / 4, i64::MAX / 4),
        }
    }

    /// Neighbours on its track: (end of the one before, start of the one after).
    fn room(&self, id: Id) -> Option<(i64, i64)> {
        let (t, i) = self.find(id)?;
        let tr = &self.tracks[t];
        let before = if i > 0 { tr.clips[i - 1].end() } else { 0 };
        let after = tr.clips.get(i + 1).map_or(i64::MAX / 4, |c| c.start);
        Some((before, after))
    }

    /// Moves the left edge of a clip to `new_start` (as near as its neighbours and its media allow). Returns where
    /// it went.
    pub fn trim_start(&mut self, id: Id, new_start: i64) -> Option<i64> {
        let (before, _) = self.room(id)?;
        let c = self.clip(id)?.clone();
        let (src_min, _) = self.source_bounds(&c);
        let s = new_start.max(before).max(src_min).max(0).min(c.end() - 1);
        let fps = self.fps();
        let c = self.clip_mut(id)?;
        c.src_in = (c.src_in + (s - c.start) as f64 / fps * c.speed).max(0.0);
        c.len = c.end() - s;
        c.start = s;
        self.check_transitions();
        Some(s)
    }

    /// Moves the right edge of a clip to `new_end`. Returns where it went.
    pub fn trim_end(&mut self, id: Id, new_end: i64) -> Option<i64> {
        let (_, after) = self.room(id)?;
        let c = self.clip(id)?.clone();
        let (_, src_max) = self.source_bounds(&c);
        let e = new_end.min(after).min(src_max).max(c.start + 1);
        self.clip_mut(id)?.len = e - c.start;
        self.check_transitions();
        Some(e)
    }

    /// Moves clips by `delta` frames and `shift` tracks (all or nothing). Clips keep their spacing; a clip only
    /// goes to a track of its family.
    pub fn move_clips(&mut self, ids: &[Id], delta: i64, shift: i32) -> Result<(), Refused> {
        let moving: Vec<(usize, Clip)> = ids.iter().filter_map(|id| self.find(*id)).map(|(t, i)| (t, self.tracks[t].clips[i].clone())).collect();
        if moving.is_empty() {
            return Ok(());
        }
        let min_start = moving.iter().map(|(_, c)| c.start).min().unwrap_or(0);
        let delta = delta.max(-min_start);
        let mut placed: Vec<(usize, Clip)> = Vec::new();
        for (t, c) in &moving {
            let nt = *t as i64 + shift as i64;
            if nt < 0 || nt >= self.tracks.len() as i64 {
                return Err(NO_ROOM);
            }
            let nt = nt as usize;
            let kind = self.tracks[nt].kind;
            if kind.family() != self.tracks[*t].kind.family() || !kind.accepts(self.media_of(c).map(|m| m.kind)) {
                return Err("That track does not take this kind of clip");
            }
            let mut c = c.clone();
            c.start += delta;
            if !self.fits(nt, c.start, c.len, ids) || placed.iter().any(|(pt, p)| *pt == nt && p.start < c.end() && c.start < p.end()) {
                return Err(NO_ROOM);
            }
            placed.push((nt, c));
        }
        for tr in &mut self.tracks {
            tr.clips.retain(|c| !ids.contains(&c.id));
        }
        for (t, c) in placed {
            self.tracks[t].clips.push(c);
        }
        self.sort();
        self.check_transitions();
        Ok(())
    }

    pub fn delete(&mut self, ids: &[Id]) {
        for tr in &mut self.tracks {
            tr.clips.retain(|c| !ids.contains(&c.id));
        }
        self.check_transitions();
    }

    /// Takes a media out of the project, with its clips. Returns how many clips went with it.
    pub fn remove_media(&mut self, media: Id) -> usize {
        let ids = self.clips_of(media);
        self.delete(&ids);
        self.media.retain(|m| m.id != media);
        ids.len()
    }

    /// The clips that show or play a media.
    pub fn clips_of(&self, media: Id) -> Vec<Id> {
        self.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.media == Some(media)).map(|c| c.id).collect()
    }

    /// The media used by a clip whose file was not found: a film would be made without them.
    pub fn holes(&self) -> usize {
        self.media.iter().filter(|m| m.missing && self.tracks.iter().any(|t| t.clips.iter().any(|c| c.media == Some(m.id)))).count()
    }

    /// Deletes the clips and closes the gaps they leave on their tracks.
    pub fn ripple_delete(&mut self, ids: &[Id]) {
        for tr in &mut self.tracks {
            let gone: Vec<(i64, i64)> = tr.clips.iter().filter(|c| ids.contains(&c.id)).map(|c| (c.start, c.len)).collect();
            if gone.is_empty() {
                continue;
            }
            tr.clips.retain(|c| !ids.contains(&c.id));
            for c in &mut tr.clips {
                let shift: i64 = gone.iter().filter(|(s, _)| *s < c.start).map(|(_, l)| l).sum();
                c.start -= shift;
            }
        }
        self.check_transitions();
    }

    /// Takes pieces out of a clip (`gaps`: from, to, in frames after its start, in order) and closes the holes: what
    /// follows on its track comes nearer. Returns the clips that are left of it.
    pub fn cut_out(&mut self, id: Id, gaps: &[(i64, i64)]) -> Vec<Id> {
        let Some(start) = self.clip(id).map(|c| c.start) else { return Vec::new() };
        let (mut left, mut gone, mut rest) = (Vec::new(), Vec::new(), Some(id));
        for (from, to) in gaps {
            let Some(cur) = rest else { break };
            let cur = match self.split(start + from, Some(&[cur])).first() {
                Some(right) => {
                    left.push(cur);
                    *right
                }
                // (it begins there)
                None => cur,
            };
            rest = self.split(start + to, Some(&[cur])).first().copied();
            gone.push(cur);
        }
        left.extend(rest);
        self.ripple_delete(&gone);
        left
    }

    /// Copies of clips (each with the track it came from) put back with the first at `at`, spaced as they were: on
    /// their own track where there is room, else on another of the same kind, else on a new one. Returns their ids.
    pub fn paste(&mut self, clips: &[(Id, TrackKind, Clip)], at: i64) -> Vec<Id> {
        let first = clips.iter().map(|(_, _, c)| c.start).min().unwrap_or(0);
        let mut made = Vec::new();
        for (from, kind, c) in clips {
            let start = (at + c.start - first).max(0);
            // (a picture of the main track may go over it, and the other way round)
            let takes = |k: TrackKind| k == *kind || (k.visual() && kind.visual() && k != TrackKind::Text && *kind != TrackKind::Text);
            let mut tracks: Vec<usize> = (0..self.tracks.len()).filter(|&t| takes(self.tracks[t].kind)).collect();
            tracks.sort_by_key(|&t| (self.tracks[t].id != *from, self.tracks[t].kind != *kind));
            let track = match tracks.into_iter().find(|&t| self.fits(t, start, c.len, &[])) {
                Some(t) => t,
                None => match self.add_track(if *kind == TrackKind::Video { TrackKind::Overlay } else { *kind }) {
                    Ok(t) => t,
                    Err(_) => continue,
                },
            };
            let id = self.new_id();
            self.tracks[track].clips.push(Clip { id, start, ..c.clone() });
            made.push(id);
        }
        self.sort();
        self.check_transitions();
        made
    }

    /// A second copy of clips right after them, on their tracks; what follows moves on when there is no room.
    pub fn duplicate(&mut self, ids: &[Id]) -> Vec<Id> {
        let mut made = Vec::new();
        for t in 0..self.tracks.len() {
            let block: Vec<Clip> = self.tracks[t].clips.iter().filter(|c| ids.contains(&c.id)).cloned().collect();
            let (Some(from), Some(to)) = (block.iter().map(|c| c.start).min(), block.iter().map(Clip::end).max()) else { continue };
            let len = to - from;
            let next = self.tracks[t].clips.iter().filter(|c| c.start >= to).map(|c| c.start).min();
            let push = next.map_or(0, |n| (to + len - n).max(0));
            for c in self.tracks[t].clips.iter_mut().filter(|c| c.start >= to) {
                c.start += push;
            }
            for c in block {
                let id = self.new_id();
                self.tracks[t].clips.push(Clip { id, start: c.start + len, trans: None, ..c });
                made.push(id);
            }
        }
        self.sort();
        self.check_transitions();
        made
    }

    /// Closes the empty space under `at` on a track (the gap the clip after it leaves).
    pub fn close_gap(&mut self, track: usize, at: i64) -> bool {
        let Some(tr) = self.tracks.get_mut(track) else { return false };
        let before = tr.clips.iter().filter(|c| c.end() <= at).map(Clip::end).max().unwrap_or(0);
        let Some(next) = tr.clips.iter().filter(|c| c.start >= at).map(|c| c.start).min() else { return false };
        let gap = next - before;
        if gap <= 0 {
            return false;
        }
        for c in &mut tr.clips {
            if c.start >= next {
                c.start -= gap;
            }
        }
        true
    }

    /// New speed for a clip: it keeps the same stretch of media, so it gets shorter or longer (up to the next clip).
    pub fn set_speed(&mut self, id: Id, speed: f64) -> Option<()> {
        let speed = speed.clamp(0.1, 10.0);
        let (_, after) = self.room(id)?;
        let fps = self.fps();
        let c = self.clip_mut(id)?;
        let src = c.src_len(fps);
        c.speed = speed;
        c.len = ((src / speed * fps).round() as i64).clamp(1, (after - c.start).max(1));
        self.check_transitions();
        Some(())
    }

    /// The clip right before this one on its track, touching it (a transition needs one).
    pub fn prev_adjacent(&self, id: Id) -> Option<Id> {
        let (t, i) = self.find(id)?;
        let c = &self.tracks[t].clips[i];
        (i > 0).then(|| &self.tracks[t].clips[i - 1]).filter(|p| p.end() == c.start).map(|p| p.id)
    }

    /// Sets (or removes) the transition into a clip. Its length is kept to what both clips can give.
    pub fn set_transition(&mut self, id: Id, t: Option<Transition>) -> Result<(), Refused> {
        let Some(mut t) = t else {
            if let Some(c) = self.clip_mut(id) {
                c.trans = None;
            }
            return Ok(());
        };
        let prev = self.prev_adjacent(id).ok_or("A transition needs a clip right before this one")?;
        let a = self.clip(prev).map_or(1, |c| c.len);
        let b = self.clip(id).map_or(1, |c| c.len);
        t.len = t.len.clamp(2, a.min(b).max(2));
        if let Some(c) = self.clip_mut(id) {
            c.trans = Some(t);
        }
        Ok(())
    }

    /// A transition stays only while its clip still touches the one before, and never lasts longer than either.
    fn check_transitions(&mut self) {
        for t in &mut self.tracks {
            for i in 0..t.clips.len() {
                let before = i.checked_sub(1).map(|b| &t.clips[b]).filter(|b| b.end() == t.clips[i].start).map(|b| b.len);
                let c = &mut t.clips[i];
                c.trans = match (c.trans, before) {
                    (Some(tx), Some(len)) => Some(Transition { len: tx.len.min(len.min(c.len).max(2)), ..tx }),
                    _ => None,
                };
            }
        }
    }

    /// Frames that clip edges stick to: 0, the playhead and the edges of the other clips.
    pub fn snap_points(&self, exclude: &[Id], playhead: i64) -> Vec<i64> {
        let mut v = vec![0, playhead];
        for t in &self.tracks {
            for c in t.clips.iter().filter(|c| !exclude.contains(&c.id)) {
                v.push(c.start);
                v.push(c.end());
            }
        }
        v.sort_unstable();
        v.dedup();
        v
    }

    /// Where a clip shows, with its transitions (handles before and after included).
    pub fn span(&self, track: usize, index: usize) -> Span {
        let tr = &self.tracks[track];
        let c = &tr.clips[index];
        let mut s = Span { from: c.start, to: c.end(), ..Span::default() };
        if let Some(t) = c.trans.filter(|_| index > 0 && tr.clips[index - 1].end() == c.start) {
            let (h1, h2) = halves(t.len);
            match t.kind {
                TransKind::Crossfade => {
                    s.from = c.start - h1;
                    s.alpha_in = Some((c.start - h1, t.len));
                }
                TransKind::Dip => s.black_in = Some((c.start, h2)),
            }
        }
        if let Some(n) = tr.clips.get(index + 1).filter(|n| n.start == c.end())
            && let Some(t) = n.trans
        {
            let (h1, h2) = halves(t.len);
            match t.kind {
                TransKind::Crossfade => {
                    s.to = c.end() + h2;
                    s.xfade_out = Some((c.end() - h1, t.len));
                }
                TransKind::Dip => s.black_out = Some((c.end() - h1, h1)),
            }
        }
        s
    }

    /// The frames the movement of a clip takes (from, to).
    pub fn motion_window(&self, track: usize, index: usize) -> (i64, i64) {
        self.tracks[track].clips[index].window.unwrap_or_else(|| {
            let s = self.span(track, index);
            (s.from, s.to)
        })
    }

    /// The part of a still picture its movement shows at a frame: `Motion::at`.
    pub fn motion_at(&self, id: Id, frame: i64) -> [f64; 3] {
        let Some((t, i)) = self.find(id) else { return Motion::None.at(0.0) };
        let (a, b) = self.motion_window(t, i);
        self.tracks[t].clips[i].motion.at((frame - a) as f64 / (b - a - 1).max(1) as f64)
    }

    /// The pictures at a frame, bottom first (texts included, with no source time).
    pub fn layers(&self, frame: i64) -> Vec<Layer> {
        let fps = self.fps();
        let mut out = Vec::new();
        for t in (0..self.tracks.len()).rev() {
            let tr = &self.tracks[t];
            if !tr.kind.visual() || tr.hidden {
                continue;
            }
            for i in 0..tr.clips.len() {
                let s = self.span(t, i);
                if frame < s.from || frame >= s.to {
                    continue;
                }
                let c = &tr.clips[i];
                // 0 → 1 across a window of frames
                let ramp = |(a, n): (i64, i64)| (((frame - a) as f64 + 0.5) / n.max(1) as f64).clamp(0.0, 1.0);
                let alpha = s.alpha_in.map_or(1.0, ramp);
                let black_in = s.black_in.map_or(0.0, |w| 1.0 - ramp(w));
                let black_out = s.black_out.map_or(0.0, ramp);
                let mut src = c.src_at(frame, fps);
                if let Some(m) = self.media_of(c) {
                    if m.kind == MediaKind::Image {
                        src = 0.0;
                    } else if m.duration > 0.0 {
                        src = src.clamp(0.0, (m.duration - 1.0 / fps.max(m.fps)).max(0.0));
                    }
                }
                out.push(Layer { track: t, clip: c.id, src, alpha, black: black_in.max(black_out) });
            }
        }
        out
    }

    /// The project between two frames, as if it started at `from` (for playing the sound from the playhead).
    pub fn sub_range(&self, from: i64, to: i64) -> Project {
        let fps = self.fps();
        let mut p = self.clone();
        for (t, tr) in p.tracks.iter_mut().enumerate() {
            for (i, c) in tr.clips.iter_mut().enumerate().filter(|(_, c)| c.motion != Motion::None) {
                // the movement goes on as if nothing was cut
                let s = self.motion_window(t, i);
                c.window = Some((s.0 - from, s.1 - from));
            }
            tr.clips.retain(|c| c.end() > from && c.start < to);
            for c in &mut tr.clips {
                if c.start < from {
                    let cut = from - c.start;
                    c.src_in += cut as f64 / fps * c.speed;
                    c.len -= cut;
                    c.start = from;
                    c.trans = None;
                    c.fade_in = 0.0;
                    // a text already on screen does not come in again
                    if let Some(st) = &mut c.text {
                        st.anim_in = Anim::None;
                    }
                }
                if c.end() > to {
                    c.len = to - c.start;
                    c.fade_out = 0.0;
                    // nor does one that stays go out
                    if let Some(st) = &mut c.text {
                        st.anim_out = Anim::None;
                    }
                }
                c.start -= from;
            }
        }
        p.tracks.iter_mut().for_each(|t| t.clips.retain(|c| c.len > 0));
        p
    }

    /// A new frame rate: every position and length is converted (clips keep their times, to the nearest frame).
    pub fn set_fps(&mut self, fps: u32) {
        let (old, new) = (self.fps.max(1) as f64, fps.max(1) as f64);
        if self.fps == fps {
            return;
        }
        for t in &mut self.tracks {
            for c in &mut t.clips {
                let end = (c.end() as f64 * new / old).round() as i64;
                c.start = (c.start as f64 * new / old).round() as i64;
                c.len = (end - c.start).max(1);
                if let Some(tx) = &mut c.trans {
                    tx.len = ((tx.len as f64 * new / old).round() as i64).max(2);
                }
            }
            // clips shorter than a frame of the new rate last one: what follows them gives way, never an overlap
            t.clips.sort_by_key(|c| c.start);
            for i in 1..t.clips.len() {
                let prev_end = t.clips[i - 1].end();
                let c = &mut t.clips[i];
                if c.start < prev_end {
                    c.len = (c.end() - prev_end).max(1);
                    c.start = prev_end;
                }
            }
        }
        self.fps = fps;
        self.check_transitions();
    }

    pub fn ratio(&self) -> f64 {
        self.aspect[0].max(1) as f64 / self.aspect[1].max(1) as f64
    }
}

/// Every change, kept to go back and forth (whole copies: a project is small).
#[derive(Default)]
pub struct History {
    past: Vec<Project>,
    future: Vec<Project>,
}

const HISTORY: usize = 200;

impl History {
    /// Call before a change, with the project as it was.
    pub fn push(&mut self, before: &Project) {
        if self.past.last() == Some(before) {
            return;
        }
        self.past.push(before.clone());
        if self.past.len() > HISTORY {
            self.past.remove(0);
        }
        self.future.clear();
    }
    pub fn undo(&mut self, now: &mut Project) -> bool {
        match self.past.pop() {
            Some(p) => {
                let next = now.next_id;
                self.future.push(std::mem::replace(now, p));
                // an id once given stays given (the window keeps pictures by media id)
                now.next_id = now.next_id.max(next);
                true
            }
            None => false,
        }
    }
    pub fn redo(&mut self, now: &mut Project) -> bool {
        match self.future.pop() {
            Some(p) => {
                let next = now.next_id;
                self.past.push(std::mem::replace(now, p));
                now.next_id = now.next_id.max(next);
                true
            }
            None => false,
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }
    pub fn clear(&mut self) {
        self.past.clear();
        self.future.clear();
    }
}

/// "00:01:05:12" (hours, minutes, seconds, frames).
pub fn timecode(frame: i64, fps: u32) -> String {
    let fps = fps.max(1) as i64;
    let f = frame.max(0);
    let (s, ff) = (f / fps, f % fps);
    format!("{:02}:{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60, ff)
}

/// "1:05" or "1:02:05" for a length in seconds.
pub fn clock(secs: f64) -> String {
    let s = secs.max(0.0).round() as i64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// The length of a clip: "4.2 s" under a minute, then "1:05".
pub fn length(secs: f64) -> String {
    if secs < 59.95 { format!("{:.1} s", secs.max(0.0)) } else { clock(secs) }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A project with a 10 s video (id 100), a picture (101) and a 20 s song (102).
    pub fn sample() -> Project {
        let mut p = Project::default();
        p.media.push(Media { id: 100, kind: MediaKind::Video, duration: 10.0, width: 1920, height: 1080, fps: 30.0, has_audio: true, ..Media::default() });
        p.media.push(Media { id: 101, kind: MediaKind::Image, width: 800, height: 800, ..Media::default() });
        p.media.push(Media { id: 102, kind: MediaKind::Audio, duration: 20.0, has_audio: true, ..Media::default() });
        p.next_id = 200;
        p
    }

    fn main(p: &Project) -> usize {
        p.first_track(TrackKind::Video).unwrap()
    }

    #[test]
    fn append_and_place() {
        let mut p = sample();
        let a = p.append(100).unwrap();
        let b = p.append(101).unwrap();
        assert_eq!(p.clip(a).unwrap().len, 300);
        assert_eq!(p.clip(b).unwrap().start, 300);
        assert_eq!(p.clip(b).unwrap().len, 90);
        let s = p.append(102).unwrap();
        assert_eq!(p.track_of(s).unwrap().kind, TrackKind::Audio);
        assert_eq!(p.duration(), 600);
        // overlap refused, wrong kind refused
        assert_eq!(p.add_media(100, main(&p), 100), Err(NO_ROOM));
        assert!(p.add_media(102, main(&p), 1000).is_err());
    }

    /// A file taken out of the project takes its clips, and the transitions that led to them, wherever they are; and a
    /// file that is not found counts only when a clip uses it.
    #[test]
    fn a_file_leaves_with_its_clips() {
        let mut p = sample();
        let (a, b, c) = (p.append(100).unwrap(), p.append(101).unwrap(), p.append(100).unwrap());
        p.set_transition(c, Some(Transition { kind: TransKind::Crossfade, len: 10 })).unwrap();
        let over = p.first_track(TrackKind::Overlay).unwrap();
        let d = p.add_media(100, over, 30).unwrap();
        for m in &mut p.media {
            m.missing = m.id != 101;
        }
        assert_eq!(p.holes(), 1, "the song is on no track");
        assert_eq!(p.clips_of(100).len(), 3);
        assert_eq!(p.remove_media(100), 3);
        assert!(p.media(100).is_none() && [a, c, d].iter().all(|id| p.clip(*id).is_none()));
        assert_eq!((p.clip(b).unwrap().start, p.holes()), (300, 0), "the others stay where they are");
        assert_eq!(p.remove_media(102), 0);
        assert_eq!(p.media.len(), 1);
    }

    /// The silences taken out of a clip: what is left keeps its pictures and its sound, the next clip follows, its
    /// transition too, and the other tracks do not move.
    #[test]
    fn pieces_are_taken_out_of_a_clip() {
        let mut p = sample();
        let (a, b) = (p.append(100).unwrap(), p.append(101).unwrap());
        p.set_transition(b, Some(Transition { kind: TransKind::Crossfade, len: 10 })).unwrap();
        let text = p.add_text(200, TextStyle::default());
        let c = p.clip_mut(a).unwrap();
        (c.fade_in, c.fade_out, c.speed) = (0.5, 0.7, 2.0);
        let (len, next) = (c.len, p.clip(b).unwrap().len);
        // at its start, in the middle, and up to its end
        let left = p.cut_out(a, &[(0, 20), (50, 80), (len - 40, len)]);
        assert_eq!(left.len(), 2);
        let of = |id: Id| p.clip(id).map(|c| (c.start, c.len, (c.src_in * 30.0).round() as i64)).unwrap();
        assert_eq!(of(left[0]), (0, 30, 40), "20 frames at twice the speed are 40 of the file");
        assert_eq!(of(left[1]), (30, len - 120, 160));
        assert_eq!(of(b), (len - 90, next, 0));
        assert!(p.clip(b).unwrap().trans.is_some(), "it still touches the one before");
        assert_eq!(p.clip(text).unwrap().start, 200);
        let mut p = sample();
        let a = p.append(100).unwrap();
        assert_eq!(p.cut_out(a, &[]), [a]);
        assert!(p.cut_out(999, &[(0, 5)]).is_empty());
    }

    /// Thousands of edits in any order leave an edit that holds together: nothing overlaps, nothing is read outside its
    /// file, transitions fit; and a clip that reaches the end of its file still does after a cut.
    #[test]
    fn any_order_of_edits_holds_together() {
        for seed in 1..=300u64 {
            let mut r = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let mut dice = move |n: i64| {
                r ^= r << 13;
                r ^= r >> 7;
                r ^= r << 17;
                (r >> 11) as i64 % n.max(1)
            };
            let mut p = sample();
            let mut done = Vec::new();
            for _ in 0..80 {
                let ids = p.all_ids();
                let id = ids.get(dice(ids.len() as i64) as usize).copied().unwrap_or(0);
                let (at, what) = (dice(p.duration() + 60), dice(17));
                done.push((what, id, at));
                match what {
                    0 | 1 => drop(p.append(100 + dice(3) as u64)),
                    2 => drop(p.add_music(102, at)),
                    3 => drop(p.add_text(at, TextStyle::default())),
                    4 | 5 => drop(p.split(at, None)),
                    6 => drop(p.trim_start(id, at)),
                    7 => drop(p.trim_end(id, at)),
                    8 => drop(p.move_clips(&[id], at - dice(200), dice(3) as i32 - 1)),
                    9 => p.ripple_delete(&[id]),
                    10 => drop(p.duplicate(&[id, ids.first().copied().unwrap_or(0)])),
                    11 => drop(p.set_speed(id, [0.1, 0.5, 0.73, 1.0, 1.5, 3.0, 10.0][dice(7) as usize])),
                    12 => {
                        let kind = if dice(2) == 0 { TransKind::Crossfade } else { TransKind::Dip };
                        let _ = p.set_transition(id, Some(Transition { kind, len: 2 + dice(60) }));
                    }
                    13 => p.set_fps([24, 25, 30, 60][dice(4) as usize]),
                    14 => {
                        let len = p.clip(id).map_or(0, |c| c.len);
                        let a = dice(len);
                        let b = (a + 1 + dice(20)).min(len);
                        let c = (b + 1 + dice(20)).min(len);
                        let gaps: Vec<_> = [(a, b), (c, len)].into_iter().filter(|(x, y)| x < y).collect();
                        let left = p.cut_out(id, &gaps);
                        assert!(left.iter().all(|id| p.clip(*id).is_some()));
                    }
                    15 => {
                        let list: Vec<_> =
                            ids.iter().take(3).filter_map(|id| Some((p.track_of(*id)?.id, p.track_of(*id)?.kind, p.clip(*id)?.clone()))).collect();
                        p.paste(&list, at);
                    }
                    _ => {
                        // cut in two, its end pulled as far as it goes: it was already there
                        let Some(c) = p.clip(id).cloned() else { continue };
                        let far = c.end() + 700;
                        let end = p.trim_end(id, far).unwrap();
                        let mid = c.start + 1 + dice(end - c.start - 1);
                        if let Some(right) = p.split(mid, Some(&[id])).first() {
                            assert_eq!(p.trim_end(*right, far), Some(end), "seed {seed}: {done:?}");
                        }
                    }
                }
                let mut seen = p.all_ids();
                seen.sort_unstable();
                seen.dedup();
                assert_eq!(seen.len(), p.all_ids().len(), "seed {seed}: {done:?}");
                for t in &p.tracks {
                    for (i, c) in t.clips.iter().enumerate() {
                        let before = i.checked_sub(1).map(|b| &t.clips[b]);
                        assert!(c.start >= 0 && c.len > 0 && before.is_none_or(|b| b.end() <= c.start), "seed {seed}: overlap at {}: {done:?}", c.start);
                        assert!(c.src_in >= 0.0, "seed {seed}: {done:?}");
                        if let Some(m) = p.media_of(c).filter(|m| m.kind != MediaKind::Image) {
                            // (each change of frame rate rounds to the nearest frame; the last picture is held 2 s)
                            let over = (c.src_in + c.src_len(p.fps()) - m.duration) / c.speed;
                            assert!(over <= 0.25, "seed {seed}: {over} s after the end of its file: {done:?}");
                        }
                        if let Some(tx) = c.trans {
                            let b = before.filter(|b| b.end() == c.start).unwrap_or_else(|| panic!("seed {seed}: no clip before: {done:?}"));
                            assert!(tx.len <= b.len.min(c.len).max(2), "seed {seed}: a transition of {} for {} and {}: {done:?}", tx.len, b.len, c.len);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn copies_find_room() {
        let mut p = sample();
        let (a, b) = (p.append(100).unwrap(), p.append(101).unwrap());
        let song = p.append(102).unwrap();
        let held: Vec<(Id, TrackKind, Clip)> =
            [a, song].iter().map(|id| (p.track_of(*id).unwrap().id, p.track_of(*id).unwrap().kind, p.clip(*id).unwrap().clone())).collect();
        // over the clips already there: the picture goes over the main track, the sound on a new sound track
        let tracks = p.tracks.len();
        let made = p.paste(&held, 60);
        assert_eq!(made.len(), 2);
        assert_eq!((p.track_of(made[0]).unwrap().kind, p.clip(made[0]).unwrap().start), (TrackKind::Overlay, 60));
        assert_eq!((p.track_of(made[1]).unwrap().kind, p.clip(made[1]).unwrap().start), (TrackKind::Audio, 60));
        assert_eq!(p.tracks.len(), tracks + 1);
        // where there is room: on their own tracks
        let made = p.paste(&held, 5000);
        assert_eq!(p.track_of(made[0]).unwrap().id, held[0].0);
        assert_eq!(p.track_of(made[1]).unwrap().id, held[1].0);
        // a second copy right after: the photo moves on by its length
        let twin = p.duplicate(&[a]);
        assert_eq!((p.clip(twin[0]).unwrap().start, p.clip(twin[0]).unwrap().len, p.clip(b).unwrap().start), (300, 300, 600));
        assert!(p.tracks.iter().all(|t| t.clips.windows(2).all(|w| w[0].end() <= w[1].start)), "no overlap");
        assert!(p.duplicate(&[]).is_empty());
    }

    #[test]
    fn split_keeps_the_picture_in_place() {
        let mut p = sample();
        let a = p.append(100).unwrap();
        p.clip_mut(a).unwrap().speed = 2.0;
        p.clip_mut(a).unwrap().len = 150;
        p.clip_mut(a).unwrap().fade_out = 1.0;
        let made = p.split(60, None);
        assert_eq!(made.len(), 1);
        let (l, r) = (p.clip(a).unwrap().clone(), p.clip(made[0]).unwrap().clone());
        assert_eq!((l.start, l.len, r.start, r.len), (0, 60, 60, 90));
        // 60 frames at 2x = 4 s of media
        assert!((r.src_in - 4.0).abs() < 1e-9);
        assert_eq!((l.fade_out, r.fade_out), (0.0, 1.0));
        // the same picture before and after the cut
        assert!((l.src_at(59, 30.0) + 2.0 / 30.0 - r.src_at(60, 30.0)).abs() < 1e-9);
        // nothing to cut on an edge
        assert!(p.split(60, None).is_empty());
        assert!(p.split(10, Some(&[made[0]])).is_empty());
    }

    #[test]
    fn trims_stop_at_neighbours_and_media() {
        let mut p = sample();
        let a = p.append(100).unwrap();
        let b = p.append(100).unwrap();
        // the end cannot pass the media's 10 s nor the next clip
        assert_eq!(p.trim_end(a, 400), Some(300));
        assert_eq!(p.trim_end(a, 200), Some(200));
        assert_eq!(p.trim_end(a, 500), Some(300));
        // the start of b: forward takes media away, back cannot go before the media's start nor before a's end
        assert_eq!(p.trim_start(b, 330), Some(330));
        assert!((p.clip(b).unwrap().src_in - 1.0).abs() < 1e-9);
        assert_eq!(p.trim_start(b, 250), Some(300));
        assert_eq!(p.clip(b).unwrap().src_in, 0.0);
        // a clip is never less than a frame
        assert_eq!(p.trim_end(a, -5), Some(1));
        // a picture stretches as far as wanted
        let i = p.add_media(101, main(&p), 1000).unwrap();
        assert_eq!(p.trim_end(i, 5000), Some(5000));
        assert_eq!(p.trim_start(i, 700), Some(700));
    }

    #[test]
    fn ripple_delete_closes_gaps() {
        let mut p = sample();
        let a = p.append(101).unwrap();
        let b = p.append(101).unwrap();
        let c = p.append(101).unwrap();
        p.ripple_delete(&[a]);
        assert_eq!(p.clip(b).unwrap().start, 0);
        assert_eq!(p.clip(c).unwrap().start, 90);
        p.delete(&[b]);
        assert_eq!(p.clip(c).unwrap().start, 90);
        assert!(p.close_gap(main(&p), 10));
        assert_eq!(p.clip(c).unwrap().start, 0);
        // several at once
        let d = p.append(101).unwrap();
        let e = p.append(101).unwrap();
        p.ripple_delete(&[c, d]);
        assert_eq!(p.clip(e).unwrap().start, 0);
    }

    #[test]
    fn moving_clips() {
        let mut p = sample();
        let a = p.append(101).unwrap();
        let b = p.append(101).unwrap();
        assert_eq!(p.move_clips(&[a], 30, 0), Err(NO_ROOM));
        // both together keep their spacing; never before 0
        p.move_clips(&[a, b], -50, 0).unwrap();
        assert_eq!(p.clip(a).unwrap().start, 0);
        p.move_clips(&[a, b], 10, 0).unwrap();
        assert_eq!((p.clip(a).unwrap().start, p.clip(b).unwrap().start), (10, 100));
        // up to the overlay track; not onto text or sound
        p.move_clips(&[b], 0, -1).unwrap();
        assert_eq!(p.track_of(b).unwrap().kind, TrackKind::Overlay);
        assert!(p.move_clips(&[b], 0, -1).is_err());
        assert!(p.move_clips(&[a], 0, 1).is_err());
    }

    #[test]
    fn snapping() {
        let mut p = sample();
        let a = p.append(101).unwrap();
        let _b = p.add_media(101, main(&p), 200).unwrap();
        let pts = p.snap_points(&[a], 150);
        assert_eq!(pts, vec![0, 150, 200, 290]);
        assert_eq!(snap(196, &pts, 5), Some(200));
        assert_eq!(snap(146, &pts, 5), Some(150));
        assert_eq!(snap(175, &pts, 5), None);
        // nearest wins
        assert_eq!(snap(203, &[200, 205], 10), Some(205));
    }

    #[test]
    fn undo_redo() {
        let mut p = sample();
        let mut h = History::default();
        h.push(&p);
        let a = p.append(100).unwrap();
        h.push(&p);
        p.split(100, None);
        assert_eq!(p.tracks[main(&p)].clips.len(), 2);
        assert!(h.undo(&mut p));
        assert_eq!(p.tracks[main(&p)].clips.len(), 1);
        assert!(h.undo(&mut p));
        assert!(p.clip(a).is_none());
        assert!(!h.undo(&mut p));
        assert!(h.redo(&mut p) && h.redo(&mut p));
        assert_eq!(p.tracks[main(&p)].clips.len(), 2);
        assert!(!h.redo(&mut p));
        // a new change forgets what could be redone
        h.undo(&mut p);
        h.push(&p);
        p.delete(&[a]);
        assert!(!h.can_redo());
    }

    /// G: an id given before an undo is never given again (the window keeps thumbnails and frames by media id: a new
    /// file under an old id would show the old file's pictures).
    #[test]
    fn undone_ids_are_never_given_again() {
        let mut p = sample();
        let mut h = History::default();
        h.push(&p);
        let id = p.new_id();
        p.media.push(Media { id, kind: MediaKind::Image, ..Media::default() });
        assert!(h.undo(&mut p));
        assert!(p.media(id).is_none());
        let next = p.new_id();
        assert!(next > id, "id {id} given again after an undo");
        // and after a redo of an older state
        assert!(h.redo(&mut p));
        assert!(p.new_id() > next);
    }

    #[test]
    fn speed_changes_length() {
        let mut p = sample();
        let a = p.append(100).unwrap();
        p.set_speed(a, 2.0);
        assert_eq!(p.clip(a).unwrap().len, 150);
        p.set_speed(a, 1.0);
        assert_eq!(p.clip(a).unwrap().len, 300);
        // up to the next clip only
        let _b = p.add_media(101, main(&p), 400).unwrap();
        p.set_speed(a, 0.5);
        assert_eq!(p.clip(a).unwrap().len, 400);
    }

    #[test]
    fn transitions_and_layers() {
        let mut p = sample();
        let a = p.append(100).unwrap();
        let b = p.append(100).unwrap();
        assert!(p.set_transition(a, Some(Transition { kind: TransKind::Crossfade, len: 10 })).is_err());
        p.set_transition(b, Some(Transition { kind: TransKind::Crossfade, len: 10 })).unwrap();
        let t = main(&p);
        assert_eq!(p.span(t, 0), Span { from: 0, to: 305, xfade_out: Some((295, 10)), ..Span::default() });
        assert_eq!(p.span(t, 1), Span { from: 295, to: 600, alpha_in: Some((295, 10)), ..Span::default() });
        // in the middle of the crossfade: both, the new one half see-through
        let l = p.layers(300);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].clip, a);
        assert!((l[1].alpha - 0.55).abs() < 1e-9);
        // the handle of b reads before its in point, clamped to the media
        assert_eq!(l[1].src, 0.0);
        // dip: black at the cut
        p.set_transition(b, Some(Transition { kind: TransKind::Dip, len: 10 })).unwrap();
        let l = p.layers(299);
        assert_eq!(l.len(), 1);
        assert!(l[0].black > 0.8);
        // a moved clip loses its transition
        p.move_clips(&[b], 30, 0).unwrap();
        assert!(p.clip(b).unwrap().trans.is_none());
    }

    #[test]
    fn texts_find_room() {
        let mut p = sample();
        let a = p.add_text(0, TextStyle::default());
        let b = p.add_text(30, TextStyle::default());
        assert_ne!(p.find(a).unwrap().0, p.find(b).unwrap().0);
        assert_eq!(p.tracks.iter().filter(|t| t.kind == TrackKind::Text).count(), 2);
        let layers = p.layers(40);
        assert_eq!(layers.len(), 2);
    }

    /// A transition never lasts longer than the clips it joins, and goes when they no longer touch, whatever made them
    /// shorter: an edge moved, a cut, a new speed.
    #[test]
    fn a_transition_fits_the_clips_it_joins() {
        let mut p = sample();
        let a = p.append(100).unwrap();
        let b = p.append(100).unwrap();
        let len = |p: &Project| p.clip(b).unwrap().trans.map(|t| t.len);
        p.set_transition(b, Some(Transition { kind: TransKind::Crossfade, len: 60 })).unwrap();
        // the cut leaves 20 frames before it
        let start = p.clip(b).unwrap().start;
        p.split(start - 20, Some(&[a]));
        assert_eq!(len(&p), Some(20));
        p.set_speed(b, 10.0);
        let mut q = p.clone();
        let mut c = p.clip(b).unwrap().clone();
        assert_eq!(len(&p), Some(20.min(c.len)));
        q.trim_end(b, start + 6);
        assert_eq!(len(&q), Some(6));
        c.start += 1;
        q.trim_start(b, c.start);
        assert_eq!(len(&q), None, "they no longer touch");
    }

    /// A voice goes on a sound track that is free there, else on a new one; its media comes with it.
    #[test]
    fn a_voice_finds_its_place() {
        let mut p = sample();
        let voice = || Media { kind: MediaKind::Audio, duration: 2.0, has_audio: true, ..Media::default() };
        let n = p.tracks.len();
        let (m, a) = p.add_voice(voice(), 0.1, 30, 57);
        let (_, b) = p.add_voice(voice(), 0.0, 60, 60);
        assert_eq!(p.media(m).unwrap().duration, 2.0);
        assert_eq!((p.clip(a).unwrap().start, p.clip(b).unwrap().start, p.tracks.len()), (30, 60, n + 1));
        let (ta, tb) = (p.find(a).unwrap().0, p.find(b).unwrap().0);
        assert!(tb == ta + 1 && p.tracks[tb].kind == TrackKind::Audio);
    }

    /// The movement of a photo goes on as if nothing was cut when a part of the edit is played.
    #[test]
    fn a_movement_is_the_same_in_a_part_of_the_edit() {
        let mut p = sample();
        let a = p.append(101).unwrap();
        p.clip_mut(a).unwrap().motion = Motion::In;
        assert_eq!(p.motion_at(a, 0), [0.0, 0.0, 1.0]);
        let s = p.sub_range(40, 70);
        for f in [0, 12, 29] {
            assert_eq!(s.motion_at(a, f), p.motion_at(a, f + 40));
        }
        // it never shows anything outside the picture
        for m in Motion::ALL {
            for k in [0.0, 0.3, 1.0] {
                let [x, y, size] = m.at(k);
                assert!(x >= -1e-9 && y >= -1e-9 && x + size <= 1.0 + 1e-9 && y + size <= 1.0 + 1e-9, "{m:?} {k}");
            }
        }
    }

    #[test]
    fn sub_range_starts_at_zero() {
        let mut p = sample();
        let a = p.append(100).unwrap();
        let _b = p.append(100).unwrap();
        let s = p.sub_range(150, 450);
        let t = main(&s);
        assert_eq!(s.tracks[t].clips.len(), 2);
        let c = s.clip(a).unwrap();
        assert_eq!((c.start, c.len), (0, 150));
        assert!((c.src_in - 5.0).abs() < 1e-9);
        assert_eq!(s.tracks[t].clips[1].len, 150);
        assert_eq!(s.duration(), 300);
    }

    #[test]
    fn frame_rate_change_keeps_times() {
        let mut p = sample();
        let a = p.append(100).unwrap();
        let b = p.append(101).unwrap();
        p.set_fps(60);
        assert_eq!((p.clip(a).unwrap().len, p.clip(b).unwrap().start, p.clip(b).unwrap().len), (600, 600, 180));
        p.set_fps(25);
        assert_eq!((p.clip(a).unwrap().len, p.clip(b).unwrap().start), (250, 250));
        // clips of one frame, and a transition as long as its clip
        p.set_fps(60);
        p.trim_end(a, 12);
        p.move_clips(&[b], 12 - 600, 0).unwrap();
        p.trim_end(b, 31);
        p.set_transition(b, Some(Transition { kind: TransKind::Crossfade, len: 12 })).unwrap();
        p.split(2, None);
        p.split(1, None);
        p.set_fps(24);
        let main = &p.tracks[main(&p)].clips;
        assert!(main.windows(2).all(|c| c[0].end() == c[1].start), "{main:?}");
        assert!(main.iter().all(|c| c.trans.is_none_or(|t| t.len <= c.len.max(2))));
    }

    /// A clip cut anywhere, at any rate, still reaches the end of its file, and each half finds its other end again.
    #[test]
    fn a_cut_loses_no_frame() {
        for fps in [24, 25, 30, 60] {
            for cut in 1..10 * fps as i64 {
                let mut p = sample();
                p.set_fps(fps);
                let a = p.append(100).unwrap();
                let end = p.clip(a).unwrap().end();
                let b = p.split(cut, None)[0];
                assert_eq!(p.trim_end(b, end + 50), Some(end), "cut at {cut}, {fps} a second");
                p.delete(&[a]);
                assert_eq!(p.trim_start(b, 0), Some(0), "cut at {cut}, {fps} a second");
            }
        }
    }

    fn kinds(p: &Project) -> Vec<TrackKind> {
        p.tracks.iter().map(|t| t.kind).collect()
    }

    /// K2: tracks added by hand go where their kind belongs, empty, with an id never given before.
    #[test]
    fn tracks_added_by_hand() {
        use TrackKind::*;
        let mut p = sample();
        assert_eq!(kinds(&p), [Text, Overlay, Video, Audio, Music]);
        // pictures: over the other pictures, under the texts
        let t = p.add_track(Overlay).unwrap();
        assert_eq!((t, kinds(&p)), (1, vec![Text, Overlay, Overlay, Video, Audio, Music]));
        assert!(p.tracks[t].clips.is_empty() && p.tracks[t].id >= 200);
        // texts: on top
        assert_eq!(p.add_track(Text), Ok(0));
        // sounds: under the other sounds, over the music
        let s = p.add_track(Audio).unwrap();
        assert_eq!((s, kinds(&p)), (6, vec![Text, Text, Overlay, Overlay, Video, Audio, Audio, Music]));
        assert_eq!(p.add_track(Music), Ok(8));
        // there is one main track
        assert!(p.add_track(Video).is_err());
        assert_eq!(p.tracks.iter().filter(|t| t.kind == Video).count(), 1);
        let mut ids: Vec<Id> = p.tracks.iter().map(|t| t.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), p.tracks.len(), "two tracks with one id");
        // a picture of the main track can be moved up onto the new track
        let a = p.add_media(101, 4, 0).unwrap();
        p.move_clips(&[a], 0, -2).unwrap();
        assert_eq!(p.find(a).unwrap().0, 2);
        // with no sound track left, a new one takes them; with no picture track but the main one, a new one goes over it
        let mut q = sample();
        q.tracks.retain(|t| !t.kind.sound() && t.kind != Overlay);
        assert_eq!(q.add_track(Audio), Ok(2));
        assert_eq!(q.add_track(Overlay), Ok(1));
        assert_eq!(kinds(&q), [Text, Overlay, Video, Audio]);
        let mut r = Project { tracks: Vec::new(), ..sample() };
        assert_eq!(r.add_track(Overlay), Ok(0));
        assert_eq!(r.add_track(Text), Ok(0));
        assert_eq!(r.add_track(Audio), Ok(2));
    }

    /// K2: a track is removed with its clips (the main one never); the edit's length follows.
    #[test]
    fn tracks_removed_by_hand() {
        let mut p = sample();
        let main = main(&p);
        let a = p.append(100).unwrap();
        let ov = p.first_track(TrackKind::Overlay).unwrap();
        let b = p.add_media(101, ov, 300).unwrap();
        assert_eq!(p.duration(), 390);
        assert!(p.is_main(main) && !p.is_main(ov));
        assert_eq!(p.remove_track(main), Err(MAIN_STAYS));
        assert_eq!(p.remove_track(99), Err("Unknown track"));
        assert_eq!(p.remove_track(ov), Ok(1));
        assert!(p.clip(b).is_none() && p.clip(a).is_some());
        assert_eq!(p.duration(), 300);
        assert_eq!(p.first_track(TrackKind::Overlay), None);
        // an empty one goes with nothing else
        let text = p.first_track(TrackKind::Text).unwrap();
        assert_eq!(p.remove_track(text), Ok(0));
        // every track but the main one can go; the main one stays
        while let Some(t) = (0..p.tracks.len()).find(|t| !p.is_main(*t)) {
            p.remove_track(t).unwrap();
        }
        assert_eq!(p.tracks.len(), 1);
        assert_eq!(p.remove_track(0), Err(MAIN_STAYS));
        // a sound added with no sound track left makes one for itself
        let s = p.append(102).unwrap();
        assert_eq!(p.track_of(s).unwrap().kind, TrackKind::Audio);
        assert_eq!(p.add_text(0, TextStyle::default()), p.tracks[0].clips[0].id);
    }

    /// K2: undo and redo bring a removed track back with its clips, and take an added one away.
    #[test]
    fn tracks_undo_redo() {
        let mut p = sample();
        let mut h = History::default();
        let ov = p.first_track(TrackKind::Overlay).unwrap();
        let b = p.add_media(101, ov, 0).unwrap();
        let before = p.clone();
        h.push(&p);
        p.remove_track(ov).unwrap();
        assert!(h.undo(&mut p));
        assert_eq!(p.tracks, before.tracks);
        assert!(p.clip(b).is_some());
        assert!(h.redo(&mut p));
        assert!(p.clip(b).is_none());
        h.push(&p);
        let n = p.tracks.len();
        let t = p.add_track(TrackKind::Text).unwrap();
        let id = p.tracks[t].id;
        assert!(h.undo(&mut p));
        assert_eq!(p.tracks.len(), n);
        assert!(h.redo(&mut p));
        assert_eq!(p.tracks[t].id, id);
        // an undone track's id is not given again
        assert!(h.undo(&mut p));
        assert!(p.add_track(TrackKind::Text).is_ok_and(|t| p.tracks[t].id > id));
    }

    #[test]
    fn times() {
        assert_eq!((length(4.24), length(59.96), length(65.0)), ("4.2 s".to_string(), "1:00".to_string(), "1:05".to_string()));
        assert_eq!(timecode(30 * 65 + 12, 30), "00:01:05:12");
        assert_eq!(clock(65.4), "1:05");
        assert_eq!(clock(3725.0), "1:02:05");
    }
}
