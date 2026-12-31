//! The video of the what's new screen: its first slide, when the version has one (news.rs reads it, video.rs plays
//! it). Until the person clicks, only its poster shows: nothing is downloaded and nothing plays (no surprise data use,
//! no surprise sound). A click downloads it (its progress on the slide), then it plays inside the slide, drawn by the
//! hub itself, with its controls: play and pause (Space, a click on the picture), the seek bar and the time, the
//! sound and its volume, again from the start at the end, and a larger view that fills the window (Esc comes back).
//! It pauses when the slide is left and when the window is minimized or hidden, and stops when the screen closes. A
//! video that does not come or cannot be played leaves its poster and one sentence; the update never waits for it.

use crate::{
    i18n::fill,
    news::{self, VideoError},
    pages::tr,
    screen::rounded,
    ui::{Hub, Id, SUITE_LOGO},
    video::Player,
};
use plume_ui::{Align, Button, Canvas, Color, Cx, Event, Font, PaintCx, Rect, Role, icons, parts::TITLE_H, rect};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Graphics::{
            Direct2D::{
                Common::{D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT},
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, ID2D1Bitmap,
            },
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
        UI::WindowsAndMessaging::IsWindowVisible,
    },
    core::Interface,
};

pub const VIDEO_TIMER: usize = 3;
/// The controls stay this long after the pointer last moved over a playing video (always there when it is paused).
const CONTROLS: Duration = Duration::from_millis(2500);
/// Pictures larger than this are refused, like the screen's pictures: 1080p and 1440p pass, 4K does not.
const MAX_W: u32 = 2560;
const MAX_H: u32 = 1600;
/// The engine has this long to open a checked file.
const OPENING: Duration = Duration::from_secs(15);
/// A step of the keys that move in the video, in seconds; and of the volume.
const STEP: f64 = 5.0;
const VOLUME_STEP: f64 = 0.1;
/// The key of the poster among the screen's pictures (the items use 0 to 11).
const POSTER: u64 = 63;

/// Where the video of the slide is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    /// Only the poster: nothing downloaded, nothing playing.
    Poster,
    /// Bytes so far, and the size announced.
    Downloading(u64, Option<u64>),
    /// Media Foundation opens the file (until its size and length are known).
    Opening,
    /// Playing, paused or at its end: the player says which.
    Ready,
    Failed(VideoError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drag {
    Seek,
    Volume,
}

/// The video of the screen, from the first click on it until the screen closes.
pub struct VideoSlide {
    pub version: String,
    pub stage: Stage,
    pub player: Option<Player>,
    path: Option<PathBuf>,
    /// Stops its download (the screen closed, another video).
    cancel: Arc<AtomicBool>,
    number: u64,
    opened: Instant,
    /// The frame, on the window's surface (made again when the surface is).
    bmp: Option<ID2D1Bitmap>,
    bmp_size: (u32, u32),
    bmp_rt: usize,
    /// Fills the window.
    pub large: bool,
    drag: Option<Drag>,
    /// Where a drag of the seek bar is, in seconds.
    seeking: Option<f64>,
    /// The pointer moved over it, or a key was used: the controls show.
    moved: Instant,
    /// Something changed what it shows (a seek, a pause): new frames come for a moment.
    kick: Instant,
    /// Frames drawn so far (the tests read it).
    pub frames: u64,
    seek_track: Rect,
    vol_track: Rect,
}

impl Drop for VideoSlide {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// The hub's icons for the video (16 × 16, rounded strokes like plume-ui's; play and pause are filled).
mod ic {
    use plume_ui::icons::{Icon, Part::*};
    pub const PLAY: Icon =
        Icon { name: "suite_video_play", vb: 16.0, parts: &[P("M5 3.3v9.4c0 .7.7 1 1.2.7l7.2-4.7c.5-.3.5-1 0-1.4L6.2 2.6C5.7 2.3 5 2.6 5 3.3z")] };
    pub const PAUSE: Icon = Icon { name: "suite_video_pause", vb: 16.0, parts: &[R(3.8, 2.8, 3.0, 10.4, 1.0), R(9.2, 2.8, 3.0, 10.4, 1.0)] };
    pub const SOUND: Icon = Icon {
        name: "suite_video_sound",
        vb: 16.0,
        parts: &[P("M2.5 6.2h2.4L8.4 3.2v9.6L4.9 9.8H2.5z"), P("M11 5.6a3.4 3.4 0 0 1 0 4.8"), P("M12.9 3.7a6 6 0 0 1 0 8.6")],
    };
    pub const MUTED: Icon =
        Icon { name: "suite_video_muted", vb: 16.0, parts: &[P("M2.5 6.2h2.4L8.4 3.2v9.6L4.9 9.8H2.5z"), P("m11 6.2 3.6 3.6m0-3.6L11 9.8")] };
    pub const LARGE: Icon = Icon { name: "suite_video_large", vb: 16.0, parts: &[P("M2.5 6V2.5H6M10 2.5h3.5V6M13.5 10v3.5H10M6 13.5H2.5V10")] };
    pub const SMALL: Icon = Icon { name: "suite_video_small", vb: 16.0, parts: &[P("M6 2.5V6H2.5M13.5 6H10V2.5M10 13.5V10h3.5M2.5 10H6v3.5")] };
}

/// Test windows are silent: the engine's volume stays at 0 (PLUME_SUITE_SILENT; a test build without
/// PLUME_SUITE_SOUND is silent too).
fn silent() -> bool {
    cfg!(feature = "test-hook") && (std::env::var_os("PLUME_SUITE_SILENT").is_some() || std::env::var_os("PLUME_SUITE_SOUND").is_none())
}

/// The largest video downloaded (tests: a smaller limit, PLUME_SUITE_VIDEO_MAX, never a larger one).
fn video_max() -> u64 {
    let max = plume_update::whatsnew::VIDEO_MAX;
    if !cfg!(feature = "test-hook") {
        return max;
    }
    std::env::var("PLUME_SUITE_VIDEO_MAX").ok().and_then(|v| v.parse::<u64>().ok()).map_or(max, |v| v.min(max))
}

/// « 1:05 », « 1:02:03 ».
pub fn clock(t: f64) -> String {
    let s = if t.is_finite() { t.max(0.0) as u64 } else { 0 };
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

impl VideoSlide {
    fn new(version: String, number: u64, cancel: Arc<AtomicBool>) -> VideoSlide {
        let now = Instant::now();
        VideoSlide {
            version,
            stage: Stage::Downloading(0, None),
            player: None,
            path: None,
            cancel,
            number,
            opened: now,
            bmp: None,
            bmp_size: (0, 0),
            bmp_rt: 0,
            large: false,
            drag: None,
            seeking: None,
            moved: now,
            kick: now,
            frames: 0,
            seek_track: rect(0.0, 0.0, 0.0, 0.0),
            vol_track: rect(0.0, 0.0, 0.0, 0.0),
        }
    }

    /// The engine gave up, or the file is not one this screen plays: back to the poster, with its sentence. The file
    /// goes (it is not kept for nothing).
    fn refuse(&mut self) {
        self.player = None;
        self.bmp = None;
        self.large = false;
        self.drag = None;
        if let Some(path) = self.path.take() {
            news::forget_video(&path);
        }
        self.stage = Stage::Failed(VideoError::Refused);
    }

    fn playing(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.playing())
    }

    fn ready(&self) -> bool {
        self.stage == Stage::Ready && self.player.is_some()
    }

    /// The controls show: paused, at its end, being dragged, or the pointer moved a moment ago.
    pub fn controls(&self) -> bool {
        !self.playing() || self.drag.is_some() || self.moved.elapsed() < CONTROLS
    }
}

impl Hub {
    // ───────────────────────── what it is ─────────────────────────

    /// The version on the screen has a video: it is the first slide.
    pub fn has_video(&self) -> bool {
        self.screen.is_some() && self.news.as_ref().is_some_and(|n| n.video().is_some())
    }

    /// The video's slide shows (or its large view).
    pub fn on_video_slide(&self) -> bool {
        self.has_video() && self.screen.as_ref().is_some_and(|s| s.idx == 0)
    }

    /// The video holds the screen: it downloads, opens or plays (the automatic advance waits).
    pub fn video_busy(&self) -> bool {
        self.video.as_ref().is_some_and(|v| matches!(v.stage, Stage::Downloading(..) | Stage::Opening) || v.playing())
    }

    /// Drawn at the screen's pace: a video playing or opening, or just after a seek or a pause (its frame comes; a late one
    /// is looked for by [`Hub::video_tick`]).
    pub fn video_animating(&self) -> bool {
        self.screen.is_some() && self.video.as_ref().is_some_and(|v| v.playing() || v.stage == Stage::Opening || v.kick.elapsed() < Duration::from_millis(600))
    }

    /// What the slide says over its picture, if anything (also for the tests).
    pub fn video_message(&self) -> Option<String> {
        let s = self.s;
        let v = self.video.as_ref();
        Some(match v.map_or(Stage::Poster, |v| v.stage) {
            Stage::Poster => s.video_play.to_string(),
            Stage::Downloading(got, Some(total)) if total > 0 => fill(s.video_downloading, &[("p", &(got.min(total) * 100 / total).to_string())]),
            Stage::Downloading(got, _) => fill(s.video_downloading_mb, &[("n", &(got >> 20).to_string())]),
            Stage::Opening => s.video_opening.to_string(),
            Stage::Failed(VideoError::Refused) => s.video_broken.to_string(),
            Stage::Failed(_) => s.video_failed.to_string(),
            Stage::Ready if v.and_then(|v| v.player.as_ref()).is_some_and(|p| p.ended()) => s.video_replay.to_string(),
            Stage::Ready => return None,
        })
    }

    /// The volume and the mute the engine must use (always silent in tests).
    fn engine_sound(&self) -> (f64, bool) {
        if silent() { (0.0, true) } else { self.video_sound }
    }

    // ───────────────────────── what it does ─────────────────────────

    /// The click on the video, its button, Space: downloads it and plays it, pauses it, plays it again from the start.
    pub fn video_toggle(&mut self, cx: &mut Cx) {
        self.touched();
        match self.video.as_ref().map(|v| v.stage) {
            None | Some(Stage::Poster | Stage::Failed(VideoError::Download | VideoError::Cancelled)) => self.video_begin(),
            Some(Stage::Ready) => {
                if let Some(v) = &mut self.video
                    && let Some(p) = &v.player
                {
                    if p.ended() {
                        p.seek(0.0);
                        p.play();
                    } else if p.paused() {
                        p.play();
                    } else {
                        p.pause();
                    }
                    (v.kick, v.moved) = (Instant::now(), Instant::now());
                }
            }
            // (downloading, opening, refused: nothing to do)
            Some(_) => {}
        }
        cx.repaint();
    }

    /// Downloads the video (or takes the one kept on this PC), on another thread.
    fn video_begin(&mut self) {
        let Some(news) = &self.news else { return };
        let Some(video) = news.video() else { return };
        let (version, file) = (news.version.clone(), video.file.clone());
        self.video_number += 1;
        let number = self.video_number;
        let cancel = Arc::new(AtomicBool::new(false));
        // (a slide replaced: its own download stops)
        self.video = Some(VideoSlide::new(version.clone(), number, cancel.clone()));
        self.win.timer(VIDEO_TIMER, Some(250));
        let (sender, max) = (self.win.sender(), video_max());
        std::thread::spawn(move || {
            let mut sent: Option<Instant> = None;
            let r = news::fetch_video(&version, &file, max, &mut |got, total| {
                if cancel.load(Ordering::Relaxed) {
                    return false;
                }
                // a few times a second is enough for the progress (nothing yet: the slide already says so)
                if got > 0 && (sent.is_none_or(|t| t.elapsed() >= Duration::from_millis(150)) || total == Some(got)) {
                    sent = Some(Instant::now());
                    sender.send(move |h, cx| {
                        if let Some(hub) = h.as_any().downcast_mut::<Hub>() {
                            hub.video_progress(number, got, total, cx);
                        }
                    });
                }
                true
            });
            sender.send(move |h, cx| {
                if let Some(hub) = h.as_any().downcast_mut::<Hub>() {
                    hub.video_fetched(number, r, cx);
                }
            });
        });
    }

    fn video_progress(&mut self, number: u64, got: u64, total: Option<u64>, cx: &mut Cx) {
        if let Some(v) = self.video.as_mut().filter(|v| v.number == number && matches!(v.stage, Stage::Downloading(..))) {
            v.stage = Stage::Downloading(got, total);
            cx.repaint();
        }
    }

    /// The file is on this PC and its frame was checked: Media Foundation opens it.
    fn video_fetched(&mut self, number: u64, r: Result<PathBuf, VideoError>, cx: &mut Cx) {
        let (volume, muted) = self.engine_sound();
        let Some(v) = self.video.as_mut().filter(|v| v.number == number) else { return };
        match r {
            Ok(path) => match Player::open(&path, volume, muted) {
                Some(p) => {
                    v.player = Some(p);
                    v.path = Some(path);
                    v.stage = Stage::Opening;
                    (v.opened, v.kick) = (Instant::now(), Instant::now());
                }
                // no Media Foundation on this Windows: the file stays, it is fine
                None => v.stage = Stage::Failed(VideoError::Refused),
            },
            Err(VideoError::Cancelled) => v.stage = Stage::Poster,
            Err(e) => v.stage = Stage::Failed(e),
        }
        cx.repaint();
    }

    /// Follows the engine: opened (then it plays, if its slide shows), or given up (then the slide says so). True when
    /// the slide changed. Called by the timer and by each drawing: while the window draws at the screen's pace,
    /// Windows hands out no timer messages (they come after the drawing ones).
    pub fn video_poll(&mut self) -> bool {
        // minimized or hidden: it pauses (a minimized window may still be drawn, and then its timer waits)
        if self.win.is_minimized() || !unsafe { IsWindowVisible(self.win.hwnd) }.as_bool() {
            self.video_pause();
        }
        let shows = self.on_video_slide();
        let Some(v) = &mut self.video else { return false };
        let Some(p) = &v.player else { return false };
        if p.failed() || (v.stage == Stage::Opening && v.opened.elapsed() > OPENING) {
            v.refuse();
            return true;
        }
        if v.stage == Stage::Opening && p.ready() {
            let (w, h) = p.size();
            if !p.has_video() || w == 0 || h == 0 || w > MAX_W || h > MAX_H {
                v.refuse();
            } else {
                v.stage = Stage::Ready;
                v.kick = Instant::now();
                // the person left its slide while it downloaded: it waits for them, silent
                if shows {
                    p.play();
                }
            }
            return true;
        }
        false
    }

    /// Every quarter of a second while the video exists: it pauses when the window is minimized or hidden, and the
    /// picture of a seek that has not come is looked for.
    pub fn video_tick(&mut self, cx: &mut Cx) {
        if self.video.is_none() || self.screen.is_none() {
            cx.timer(VIDEO_TIMER, None);
            return;
        }
        let owing = self.video.as_ref().and_then(|v| v.player.as_ref()).is_some_and(|p| p.owing());
        if self.video_poll() || owing {
            cx.repaint();
        }
    }

    /// Pauses the video if it plays (the slide is left, the window hidden).
    pub fn video_pause(&mut self) {
        if let Some(v) = &mut self.video
            && let Some(p) = v.player.as_ref().filter(|p| p.playing())
        {
            p.pause();
            v.kick = Instant::now();
        }
    }

    /// The screen closes (or shows another version): the video stops, its download too.
    pub fn video_stop(&mut self) {
        self.video = None;
        self.win.timer(VIDEO_TIMER, None);
    }

    fn video_sound_set(&mut self, volume: f64, muted: bool) {
        self.video_sound = (volume.clamp(0.0, 1.0), muted);
        let (volume, muted) = self.engine_sound();
        if let Some(p) = self.video.as_ref().and_then(|v| v.player.as_ref()) {
            p.set_volume(volume, muted);
        }
    }

    fn video_mute(&mut self) {
        let (volume, muted) = self.video_sound;
        // sound on at a volume of nothing would still be silent
        self.video_sound_set(if muted && volume < 0.05 { 0.5 } else { volume }, !muted);
    }

    fn video_seek(&mut self, t: f64) {
        if let Some(v) = &mut self.video
            && let Some(p) = &v.player
        {
            p.seek(t);
            v.kick = Instant::now();
        }
    }

    fn video_seek_by(&mut self, dt: f64) {
        let at = self.video.as_ref().and_then(|v| v.player.as_ref()).map(|p| p.position());
        if let Some(t) = at {
            self.video_seek(t + dt);
        }
    }

    fn video_large(&mut self, on: bool) {
        if let Some(v) = self.video.as_mut().filter(|v| v.ready() || !on) {
            v.large = on;
            v.moved = Instant::now();
        }
        self.hover = None;
    }

    /// A click on one of its buttons.
    pub fn video_act(&mut self, id: Id, cx: &mut Cx) {
        match id {
            Id::VideoPlay | Id::VideoStage => self.video_toggle(cx),
            Id::VideoMute => self.video_mute(),
            Id::VideoLarge => {
                let large = self.video.as_ref().is_some_and(|v| v.large);
                self.video_large(!large);
            }
            _ => {}
        }
        if let Some(v) = &mut self.video {
            v.moved = Instant::now();
        }
        cx.repaint();
    }

    /// Its keys, on its slide or in the large view: Space or K plays and pauses, M the sound, F the large view, J and L
    /// five seconds back and on. In the large view also ← → (five seconds), ↑ ↓ (volume), Home, and Esc comes back;
    /// no other key acts there (the slides do not move under it). True: the key was taken.
    pub fn video_key(&mut self, vk: u16, cx: &mut Cx) -> bool {
        let large = self.video.as_ref().is_some_and(|v| v.large);
        if !large && !self.on_video_slide() {
            return false;
        }
        let ready = self.video.as_ref().is_some_and(|v| v.ready());
        let volume = self.video_sound.0;
        match vk {
            0x20 | 0x4B => self.video_toggle(cx),
            0x4D => self.video_mute(),
            0x46 if ready => self.video_large(!large),
            0x4A if ready => self.video_seek_by(-STEP),
            0x4C if ready => self.video_seek_by(STEP),
            0x1B if large => self.video_large(false),
            0x25 if large => self.video_seek_by(-STEP),
            0x27 if large => self.video_seek_by(STEP),
            0x26 if large => self.video_sound_set(volume + VOLUME_STEP, false),
            0x28 if large => self.video_sound_set(volume - VOLUME_STEP, false),
            0x24 if large => self.video_seek(0.0),
            _ if large => {}
            _ => return false,
        }
        if let Some(v) = &mut self.video {
            v.moved = Instant::now();
        }
        cx.repaint();
        true
    }

    /// Its mouse: the drags of the seek bar and of the volume, the pointer that brings the controls back, and its
    /// timer. True: the event was taken.
    pub fn video_mouse(&mut self, ev: &Event, cx: &mut Cx) -> bool {
        match *ev {
            Event::Timer(VIDEO_TIMER) => self.video_tick(cx),
            Event::MouseDown { p, button: Button::Left, .. } => {
                let drag = match self.hits.at(p) {
                    Some(Id::VideoSeek) => Drag::Seek,
                    Some(Id::VideoVolume) => Drag::Volume,
                    _ => return false,
                };
                if let Some(v) = &mut self.video {
                    v.drag = Some(drag);
                }
                self.video_drag_to(p.x);
                cx.capture(true);
                cx.repaint();
            }
            Event::MouseMove { p, .. } => {
                let over = self.slide_rect.contains(p) || self.video.as_ref().is_some_and(|v| v.large);
                let Some(v) = &mut self.video else { return false };
                if over || v.drag.is_some() {
                    let hidden = !v.controls();
                    v.moved = Instant::now();
                    if hidden {
                        cx.repaint();
                    }
                }
                if v.drag.is_none() {
                    return false;
                }
                self.video_drag_to(p.x);
                cx.repaint();
            }
            Event::MouseUp { button: Button::Left, .. } if self.video.as_ref().is_some_and(|v| v.drag.is_some()) => {
                if let Some(v) = &mut self.video {
                    (v.drag, v.seeking) = (None, None);
                }
                cx.capture(false);
                cx.repaint();
            }
            // another window came in front during a drag: its release will not come
            Event::Active(false) => {
                if let Some(v) = &mut self.video {
                    (v.drag, v.seeking) = (None, None);
                }
                return false;
            }
            _ => return false,
        }
        true
    }

    fn video_drag_to(&mut self, x: f32) {
        let Some(v) = &mut self.video else { return };
        let track = if v.drag == Some(Drag::Volume) { v.vol_track } else { v.seek_track };
        let k = if track.w > 0.0 { ((x - track.x) / track.w).clamp(0.0, 1.0) as f64 } else { 0.0 };
        match v.drag {
            Some(Drag::Volume) => self.video_sound_set(k, false),
            Some(Drag::Seek) => {
                let Some(p) = &v.player else { return };
                let t = k * p.duration();
                v.seeking = Some(t);
                self.video_seek(t);
            }
            None => {}
        }
    }

    // ───────────────────────── drawing ─────────────────────────

    /// The picture of the video's slide: the frame playing, else the poster, else the logo on the accent.
    pub fn paint_video_picture(&mut self, c: &mut Canvas, q: Rect) {
        if self.paint_frame(c, q) {
            return;
        }
        let t = self.theme.clone();
        if let Some(p) = self.news.as_ref().and_then(|n| n.poster.clone()) {
            let s = (q.w / p.w as f32).max(q.h / p.h as f32);
            let (w, h) = (p.w as f32 * s, p.h as f32 * s);
            let r = rect(q.x + (q.w - w) / 2.0, q.y + (q.h - h) / 2.0, w, h);
            let wic = c.gfx.wic.clone();
            return c.image(1_000 + self.news_gen * 64 + POSTER, r, 1.0, || p.source(&wic));
        }
        c.gradient_v(q, t.accent.fade(0.30).over(t.solid), t.accent.fade(0.08).over(t.solid));
        let side = (q.h * 0.36).clamp(56.0, 150.0);
        self.logo(c, SUITE_LOGO, q.centered(side, side));
    }

    /// The newest frame, whole inside `q` (black bands around). False: no frame yet.
    fn paint_frame(&mut self, c: &mut Canvas, q: Rect) -> bool {
        let Some(v) = &mut self.video else { return false };
        let Some(p) = &mut v.player else { return false };
        let rt = c.target();
        let id = rt.as_raw() as usize;
        if v.bmp_rt != id {
            v.bmp = None;
            v.bmp_rt = id;
        }
        p.tick();
        if p.fresh || (v.bmp.is_none() && p.w > 0) {
            if v.bmp.is_none() || v.bmp_size != (p.w, p.h) {
                let props = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                v.bmp = unsafe { rt.CreateBitmap(D2D_SIZE_U { width: p.w, height: p.h }, None, 0, &props) }.ok();
                v.bmp_size = (p.w, p.h);
            }
            if let Some(b) = &v.bmp {
                p.with_pixels(|_, _, stride, data| unsafe {
                    let _ = b.CopyFromMemory(None, data.as_ptr() as *const _, stride);
                });
            }
            if p.fresh {
                v.frames += 1;
            }
            p.fresh = false;
        }
        let Some(b) = v.bmp.clone() else { return false };
        let (bw, bh) = (v.bmp_size.0.max(1) as f32, v.bmp_size.1.max(1) as f32);
        let k = (q.w / bw).min(q.h / bh);
        let (w, h) = (bw * k, bh * k);
        let (x, y) = (q.x + (q.w - w) / 2.0, q.y + (q.h - h) / 2.0);
        c.fill(q, Color::hex(0x000000));
        let dest = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
        unsafe { rt.DrawBitmap(&b, Some(&dest), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
        true
    }

    /// What lies over the video's slide at rest (after its picture's hit): its button, its progress, its sentence, or
    /// its controls. Clipped to the slide's rounded corners.
    pub fn paint_video_overlay(&mut self, c: &mut Canvas, q: Rect) {
        rounded(c, q, 16.0, |c| self.paint_video_over(c, q));
    }

    fn paint_video_over(&mut self, c: &mut Canvas, q: Rect) {
        let message = self.video_message();
        let stage = self.video.as_ref().map_or(Stage::Poster, |v| v.stage);
        match stage {
            Stage::Poster => {
                let r = self.pill(c, q, message.as_deref().unwrap_or_default(), Some(&ic::PLAY), true, None);
                self.hit(r, Id::VideoPlay);
            }
            Stage::Downloading(got, total) => {
                let part = total.filter(|t| *t > 0).map(|t| (got.min(t) as f64 / t as f64) as f32);
                self.pill(c, q, message.as_deref().unwrap_or_default(), None, false, Some(part));
            }
            Stage::Opening => {
                self.pill(c, q, message.as_deref().unwrap_or_default(), None, false, None);
            }
            Stage::Failed(VideoError::Refused) => {
                self.pill(c, q, message.as_deref().unwrap_or_default(), None, false, None);
            }
            Stage::Failed(_) => {
                let r = self.pill(c, q, message.as_deref().unwrap_or_default(), Some(&icons::RELOAD), true, None);
                self.hit(r, Id::VideoPlay);
            }
            Stage::Ready => {
                let (paused, ended) = self.video.as_ref().and_then(|v| v.player.as_ref()).map_or((true, false), |p| (p.paused(), p.ended()));
                let dragging = self.video.as_ref().is_some_and(|v| v.drag.is_some());
                if ended {
                    let r = self.pill(c, q, message.as_deref().unwrap_or_default(), Some(&icons::RELOAD), true, None);
                    self.hit(r, Id::VideoPlay);
                } else if paused && !dragging {
                    let t = self.theme.clone();
                    let side = (q.h * 0.22).clamp(44.0, 64.0);
                    let r = q.centered(side, side).offset(0.0, -10.0);
                    let hot = self.hover == Some(Id::VideoPlay);
                    c.fill_round(r, side / 2.0, if hot { t.accent.mix(Color::hex(0xffffff), 0.12) } else { t.accent });
                    let i = side * 0.4;
                    c.icon_fill(&ic::PLAY, rect(r.x + (side - i) / 2.0 + i * 0.08, r.y + (side - i) / 2.0, i, i), Color::hex(0xffffff));
                    self.hit(r, Id::VideoPlay);
                }
                if self.video.as_ref().is_some_and(|v| v.controls()) {
                    self.paint_controls(c, q);
                }
            }
        }
    }

    /// A rounded label in the middle of `q`, an icon before it (the accent: a button); its text wraps in a narrow
    /// slide; `progress`: a bar under it (Some(None): the size is not known). Gives its rectangle.
    fn pill(&mut self, c: &mut Canvas, q: Rect, text: &str, icon: Option<&icons::Icon>, button: bool, progress: Option<Option<f32>>) -> Rect {
        let t = self.theme.clone();
        let icon_w = if icon.is_some() { 24.0 } else { 0.0 };
        let room = (q.w - 32.0).max(120.0) - 36.0 - icon_w;
        let tw = c.text_width(text, Font::BodyBold);
        let (text_w, text_h) = if tw <= room { (tw, 20.0) } else { (room, c.text_height(text, room, Font::BodyBold)) };
        let bar = if progress.is_some() { 12.0 } else { 0.0 };
        let (w, h) = (text_w + 36.0 + icon_w, (text_h + 20.0).max(40.0) + bar);
        let r = rect((q.x + (q.w - w) / 2.0).round(), (q.y + (q.h - h) / 2.0).round(), w.round(), h.round());
        let hot = button && self.hover == Some(Id::VideoPlay);
        if button {
            c.note(r, Role::Button, text, self.st(&Id::VideoPlay), &Id::VideoPlay);
        }
        let (bg, ink) = match (button, hot) {
            (true, true) => (t.accent.mix(Color::hex(0xffffff), 0.12), Color::hex(0xffffff)),
            (true, false) => (t.accent, Color::hex(0xffffff)),
            _ => (t.solid.fade(0.94), t.t1),
        };
        c.fill_round(r, if text_h > 20.0 { 14.0 } else { h / 2.0 }, bg);
        if !button {
            c.stroke_round(r, if text_h > 20.0 { 14.0 } else { h / 2.0 }, t.ring, 1.0);
        }
        let ty = r.y + (h - bar - text_h) / 2.0;
        if let Some(i) = icon {
            let ir = rect(r.x + 18.0, ty + (text_h.min(20.0) - 16.0) / 2.0 + 2.0, 16.0, 16.0);
            if i.name == ic::PLAY.name {
                c.icon_fill(i, ir, ink);
            } else {
                c.icon(i, ir, ink);
            }
        }
        let tr = rect(r.x + 18.0 + icon_w, ty, text_w + 4.0, text_h);
        if text_h > 20.0 {
            c.text_block(text, tr, Font::BodyBold, ink);
        } else {
            c.text(text, tr, Font::BodyBold, ink, Align::Left);
        }
        if let Some(part) = progress {
            let track = rect(r.x + 18.0, r.bottom() - 16.0, r.w - 36.0, 4.0);
            c.fill_round(track, 2.0, t.fill2);
            // (a size not announced: a bar that fills slowly with each megabyte, never full)
            let k = part.unwrap_or_else(|| {
                let mb = self.video.as_ref().map_or(0, |v| if let Stage::Downloading(got, _) = v.stage { got >> 20 } else { 0 });
                1.0 - 1.0 / (1.0 + mb as f32 / 20.0)
            });
            c.fill_round(rect(track.x, track.y, (track.w * k.clamp(0.0, 1.0)).max(4.0), track.h), 2.0, t.accent);
        }
        r
    }

    /// The controls along the bottom of the picture: play / pause, the time, the seek bar, the sound and its volume,
    /// the large view. Light marks on a shade, as on any video, in both themes.
    fn paint_controls(&mut self, c: &mut Canvas, q: Rect) {
        let white = Color::hex(0xffffff);
        let shade = rect(q.x, q.bottom() - 84.0, q.w, 84.0);
        c.gradient_v(shade, Color::hexa(0x000000, 0.0), Color::hexa(0x000000, 0.72));
        let Some(v) = &self.video else { return };
        let Some(p) = &v.player else { return };
        let (pos, dur, playing, large) = (v.seeking.unwrap_or_else(|| p.position()), p.duration(), p.playing(), v.large);
        let (volume, muted) = self.video_sound;
        let dragging = v.drag;
        let y = q.bottom() - 42.0;
        let s = self.s;
        let button = |hub: &mut Hub, c: &mut Canvas, r: Rect, id: Id, icon: &icons::Icon, fill: bool| {
            let name = match id {
                Id::VideoPlay if playing => tr("Pause"),
                Id::VideoPlay => s.video_play,
                Id::VideoMute => tr("Sound"),
                _ => tr("Large view"),
            };
            c.note_tip(r, Role::Button, name, hub.st(&id), &id);
            if hub.hover == Some(id) {
                c.fill_round(r, r.h / 2.0, white.fade(0.16));
            }
            let ir = r.centered(16.0, 16.0);
            if fill {
                c.icon_fill(icon, ir, white);
            } else {
                c.icon(icon, ir, white);
            }
            hub.hit(r, id);
        };
        let mut x = q.x + 8.0;
        button(self, c, rect(x, y, 32.0, 32.0), Id::VideoPlay, if playing { &ic::PAUSE } else { &ic::PLAY }, true);
        x += 36.0;
        // the time, when there is room
        if q.w >= 380.0 {
            let time = format!("{} / {}", clock(pos), clock(dur));
            let tw = c.text_width(&time, Font::SmallBold);
            c.text(&time, rect(x, y, tw + 4.0, 32.0), Font::SmallBold, white.fade(0.92), Align::Left);
            x += tw + 12.0;
        }
        let mut rx = q.right() - 8.0 - 32.0;
        button(self, c, rect(rx, y, 32.0, 32.0), Id::VideoLarge, if large { &ic::SMALL } else { &ic::LARGE }, false);
        // the volume, when there is room; the sound button always
        let shown_volume = if muted { 0.0 } else { volume as f32 };
        if q.w >= 480.0 {
            rx -= 80.0;
            let area = rect(rx, y, 76.0, 32.0);
            let track = rect(area.x + 6.0, area.y + 14.0, area.w - 12.0, 4.0);
            c.fill_round(track, 2.0, white.fade(0.28));
            c.fill_round(rect(track.x, track.y, track.w * shown_volume, 4.0), 2.0, white);
            if self.hover == Some(Id::VideoVolume) || dragging == Some(Drag::Volume) {
                c.fill_round(rect(track.x + track.w * shown_volume - 6.0, track.y - 4.0, 12.0, 12.0), 6.0, white);
            }
            self.hit(area, Id::VideoVolume);
            if let Some(v) = &mut self.video {
                v.vol_track = track;
            }
        }
        rx -= 36.0;
        button(self, c, rect(rx, y, 32.0, 32.0), Id::VideoMute, if muted || volume <= 0.0 { &ic::MUTED } else { &ic::SOUND }, false);
        // the seek bar, in between
        let bar = rect(x + 4.0, y, (rx - 8.0 - x - 4.0).max(24.0), 32.0);
        let hot = self.hover == Some(Id::VideoSeek) || dragging == Some(Drag::Seek);
        let th = if hot { 6.0 } else { 4.0 };
        let track = rect(bar.x + 6.0, bar.y + (bar.h - th) / 2.0, bar.w - 12.0, th);
        c.fill_round(track, th / 2.0, white.fade(0.28));
        let k = if dur > 0.0 { (pos / dur).clamp(0.0, 1.0) as f32 } else { 0.0 };
        c.fill_round(rect(track.x, track.y, track.w * k, th), th / 2.0, self.theme.accent);
        if hot {
            c.fill_round(rect(track.x + track.w * k - 7.0, track.y + th / 2.0 - 7.0, 14.0, 14.0), 7.0, white);
        }
        self.hit(bar, Id::VideoSeek);
        if let Some(v) = &mut self.video {
            v.seek_track = track;
        }
    }

    /// The large view: the video fills the window under its title bar, on black, with the same controls.
    pub fn paint_video_large(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let q = rect(0.0, TITLE_H, cx.w, (cx.h - TITLE_H).max(1.0));
        self.view = q;
        c.fill(q, Color::hex(0x000000));
        self.paint_video_picture(c, q);
        self.hits.add(q, Id::VideoStage);
        self.paint_video_over(c, q);
    }
}

#[cfg(test)]
mod tests {
    use super::clock;

    #[test]
    fn times() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(65.9), "1:05");
        assert_eq!(clock(3723.0), "1:02:03");
        assert_eq!(clock(-3.0), "0:00");
        assert_eq!(clock(f64::NAN), "0:00");
    }
}
