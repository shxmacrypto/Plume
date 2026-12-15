//! "Now playing": the whole window for the song. The small cover of the player bar grows into it (and goes back), over
//! a living background: the cover itself filling the window, its colors drifting, a GIF, or a picture of the sound. The
//! lyrics or the queue come on the right when wanted; the cover then glides to the left.

use super::{
    App, Hit, PLAYER_H, Panel,
    anim::{lerp, ramp},
    draw::{self, ic},
    liquid::{Pane, scaled_from, squeeze},
    queue::QROW,
    viz::veil,
};
use crate::{art, i18n::tr, library::clock};
use plume_ui::{Align, Canvas, Color, Font, Rect, icons, rect};
use std::time::Instant;

/// Opening and closing, in seconds.
pub const OPEN: f32 = 0.43;
pub const CLOSE: f32 = 0.36;
/// The cover gliding for the panel.
pub const GLIDE: f32 = 0.42;

/// The covers "Now playing" shows: the song's, over the one before while it fades in.
pub struct NowArt {
    shown: Option<String>,
    before: Option<String>,
    at: Instant,
    /// The song whose title is shown, and since when.
    song: Option<String>,
    song_at: Instant,
    /// During a crossfade of the songs: how far the sound has moved to the coming one (the covers follow it, not
    /// a clock of their own).
    crossing: Option<f32>,
}

impl NowArt {
    pub fn new() -> NowArt {
        let now = Instant::now();
        NowArt { shown: None, before: None, at: now, song: None, song_at: now, crossing: None }
    }
    /// How far the cover's crossfade is (1: over).
    fn fade(&self) -> f32 {
        self.crossing.unwrap_or_else(|| ramp(self.at.elapsed().as_secs_f32(), 0.0, 0.45))
    }
    fn title(&self) -> f32 {
        ramp(self.song_at.elapsed().as_secs_f32(), 0.0, 0.30)
    }
    pub fn moving(&self) -> bool {
        // (a crossfade of the songs moves with the sound: it is not a movement of "Now playing" itself)
        self.crossing.is_none() && (self.before.is_some() || self.song_at.elapsed().as_secs_f32() < 0.30)
    }
    /// A crossfade of the songs: the cover of the song going under the coming one's, `k` of the way.
    pub fn cross(&mut self, from: Option<String>, to: Option<String>, k: f32, song: String) {
        self.before = from;
        self.shown = to;
        self.crossing = Some(k);
        self.song_to(Some(song));
    }
    /// The song whose title is on screen, without a fade of its own (it already came with a crossfade).
    pub fn song_to(&mut self, song: Option<String>) {
        if self.song != song {
            self.song = song;
            let now = Instant::now();
            self.song_at = now.checked_sub(std::time::Duration::from_secs(1)).unwrap_or(now);
        }
    }
    /// The crossfade is over (or gone): this cover alone, at once.
    pub fn settle(&mut self, shown: Option<String>) {
        self.crossing = None;
        self.before = None;
        self.shown = shown;
    }
}

/// Where things are.
#[derive(Clone, Copy)]
struct Place {
    /// The part of the window left to the cover, and the panel's width.
    left: f32,
    side: f32,
    cover: Rect,
    radius: f32,
    tx: f32,
    tw: f32,
    ty: f32,
}

/// The window as it was before full screen.
pub struct Full {
    style: isize,
    placement: windows::Win32::UI::WindowsAndMessaging::WINDOWPLACEMENT,
}

impl App {
    /// Full screen: the window covers its whole screen (the taskbar too), without its frame; then back as it was.
    pub fn set_fullscreen(&mut self, on: bool) {
        use windows::Win32::{
            Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
            UI::WindowsAndMessaging::*,
        };
        let hwnd = self.win.hwnd;
        unsafe {
            if on && self.full.is_none() {
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                let _ = GetWindowPlacement(hwnd, &mut placement);
                let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                let _ = GetMonitorInfoW(mon, &mut mi);
                self.full = Some(Full { style, placement });
                // without WS_MAXIMIZE, a maximized window keeps no room for its frame at the top (IsZoomed reads it)
                SetWindowLongPtrW(
                    hwnd,
                    GWL_STYLE,
                    (style & !(WS_OVERLAPPEDWINDOW.0 as isize | WS_MAXIMIZE.0 as isize)) | WS_POPUP.0 as isize | WS_VISIBLE.0 as isize,
                );
                let r = mi.rcMonitor;
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOP),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_FRAMECHANGED | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
                );
            } else if !on && let Some(s) = self.full.take() {
                SetWindowLongPtrW(hwnd, GWL_STYLE, s.style);
                let _ = SetWindowPlacement(hwnd, &s.placement);
                let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOOWNERZORDER | SWP_NOACTIVATE);
            }
        }
    }

    /// Opens or closes "Now playing" (it can turn around at any time).
    pub fn show_now(&mut self, open: bool) {
        if self.now_open == open {
            return;
        }
        self.now_open = open;
        if !open {
            self.set_fullscreen(false);
            if self.stage.on {
                self.toggle_stage();
            }
        }
        self.menu = None;
        self.frames.clear();
        let time = match (self.reduced(), open) {
            (true, _) => 0.16,
            (_, true) => OPEN,
            (_, false) => CLOSE,
        };
        self.now_p.go(if open { 1.0 } else { 0.0 }, time);
    }

    /// The lyrics or the queue of "Now playing", on and off.
    pub fn toggle_now_panel(&mut self, t: Panel) {
        self.now_panel = if self.now_panel == Some(t) { None } else { Some(t) };
        if let Some(t) = self.now_panel {
            self.now_tab = t;
        }
        self.set.now_panel = match self.now_panel {
            Some(Panel::Lyrics) => "lyrics",
            Some(Panel::Queue) => "queue",
            Some(Panel::Jam) | None => "",
        }
        .into();
        self.set.save();
        self.frames.clear();
        let to = if self.now_panel.is_some() { 1.0 } else { 0.0 };
        if self.reduced() {
            self.side_p.jump(to);
        } else {
            self.side_p.go(to, GLIDE);
        }
    }

    /// Something of "Now playing" is on its way: every image of the screen is wanted.
    pub fn now_moving(&self) -> bool {
        self.now_p.moving() || (self.now_shown() && (self.side_p.moving() || self.now_art.moving()))
    }

    /// "Now playing" is at least partly on screen.
    pub fn now_shown(&self) -> bool {
        self.now_open || self.now_p.x > 0.0
    }

    fn place(&self, w: f32, h: f32) -> Place {
        let side = (w * 0.42).clamp(380.0, 560.0);
        let left = w - side * self.side_p.x;
        let mut size = (left * 0.62).min(h - 368.0).clamp(140.0, 560.0);
        let top = (h - size - 208.0).max(70.0) / 2.0 + 30.0;
        let ty = top + size + 28.0;
        let tw = size.max(420.0).min(left - 60.0);
        let mut cover = rect((left - size) / 2.0, top, size, size);
        let mut radius = 14.0;
        if self.viz_style() == Some("circle") {
            // a record, with room for the rays around it
            cover = cover.inset(size * 0.14);
            size = cover.w;
            radius = size / 2.0;
        }
        Place { left, side, cover, radius, tx: (left - tw) / 2.0, tw, ty }
    }

    /// The cover in the player bar.
    pub fn bar_cover(h: f32) -> Rect {
        rect(16.0, h - PLAYER_H + 16.0, 60.0, 60.0)
    }

    /// The song or its cover changed: the new one fades in over the old one, once it is ready.
    fn follow_song(&mut self) {
        // (a crossfade of the songs sets them itself, with the sound: see cross.rs)
        if self.xf.is_some() {
            return;
        }
        let cur = self.current().cloned();
        let key = cur.as_ref().map(|t| t.key.clone());
        if self.now_art.song != key {
            self.now_art.song = key;
            self.now_art.song_at = Instant::now();
        }
        let src = cur.as_ref().and_then(art::source);
        if src != self.now_art.shown {
            let ready = match &src {
                Some(s) => {
                    self.prepare_art(s);
                    self.arts.contains_key(s)
                }
                None => true,
            };
            // closed: nothing to fade
            let fading = self.now_p.x > 0.5 && !self.reduced();
            if ready || !fading {
                let old = std::mem::replace(&mut self.now_art.shown, src);
                self.now_art.before = if fading { old } else { None };
                self.now_art.at = Instant::now();
            }
        }
        if self.now_art.before.is_some() && self.now_art.fade() >= 1.0 {
            self.now_art.before = None;
        }
    }

    /// The cover filling the window like a 16:9 picture: scaled to cover it, cropped, in the middle, softly blurred.
    fn paint_picture(&mut self, c: &mut Canvas, r: Rect, k_all: f32) -> bool {
        let k = self.now_art.fade();
        let list = [(self.now_art.before.clone(), 1.0), (self.now_art.shown.clone(), if self.now_art.before.is_some() { k } else { 1.0 })];
        let mut drawn = false;
        for (src, opacity) in list {
            if let Some(s) = src {
                drawn |= self.paint_cover_bg(c, r, &s, opacity * k_all);
            }
        }
        drawn
    }

    /// One cover filling the window (blurred), at `opacity`. False: it is not ready.
    fn paint_cover_bg(&mut self, c: &mut Canvas, r: Rect, src: &str, opacity: f32) -> bool {
        let Some(a) = self.arts.get(src).cloned() else { return false };
        let side = r.w.max(r.h) * 1.04;
        let q = rect(r.x + (r.w - side) / 2.0, r.y + (r.h - side) / 2.0, side, side);
        let wic = self.wic.clone();
        c.image(a.blur_key, q, opacity, || art::from_pixels(&wic, &a.blur));
        true
    }

    /// One song's background: its music video when there is one, else the chosen background with its cover (`cover`:
    /// None for the covers "Now playing" shows, else that song's). `main`: the current song's video, else the other
    /// one's (a crossfade). Returns how much video is on screen and whether a background was drawn.
    fn paint_scene(&mut self, c: &mut Canvas, r: Rect, k: f32, main: bool, cover: Option<Option<String>>) -> (f32, bool) {
        let a = if self.wants_clip() { self.side_clip(main) } else { None };
        #[cfg(feature = "test-hook")]
        let coming = main == self.xf.as_ref().is_none_or(|x| x.landed);
        if a.is_some_and(|a| a >= 1.0) && self.paint_side_clip(c, r, k, main) {
            #[cfg(feature = "test-hook")]
            if coming {
                self.xf_note(6, 1.0);
                self.xf_note(7, 1.0);
            }
            return (1.0, true);
        }
        let drawn = match self.set.background.clone().as_str() {
            "gif" => self.paint_gif(c, r, k),
            "plain" => true,
            _ => match cover {
                None => self.paint_picture(c, r, k),
                Some(Some(s)) => self.paint_cover_bg(c, r, &s, k),
                Some(None) => false,
            },
        };
        // a music video that came late (a crossfade moved to its song before it was there): it fades in over that
        let mut vid = 0.0;
        if let Some(a) = a.filter(|a| *a < 1.0)
            && self.paint_side_clip(c, r, k * a, main)
        {
            vid = a;
        }
        #[cfg(feature = "test-hook")]
        if coming {
            // (the coming song's video, or the current one's after: its own fade-in and whether it is drawn)
            self.xf_note(6, a.map_or(-1.0, |a| a as f64));
            self.xf_note(7, if vid > 0.0 { 1.0 } else { 0.0 });
        }
        (vid, drawn)
    }

    /// The background of "Now playing", more or less there (`k`).
    fn paint_backdrop(&mut self, c: &mut Canvas, r: Rect, at: &Place, k: f32) {
        // on the stage nothing is written over the picture but the glass words: it stays bright
        let stage = self.staged();
        let side = if stage { 0.0 } else { at.side * self.side_p.x };
        if let Some(style) = self.viz_style() {
            draw::layer(c, r, k, |c| {
                self.paint_viz(c, style, r, at.cover);
                veil(c, r, side, 0.10, 0.52);
                c.gradient_v(rect(r.x, r.bottom() - 260.0, r.w, 260.0), Color::hex(0).fade(0.0), Color::hex(0).fade(0.40));
            });
            return;
        }
        // each part is as transparent as the whole must be: no layer to blend
        c.fill(r, Color::hex(0x0b0b0e).fade(k));
        // the music video when there is one (otherwise: the cover and its colors)
        let own = !matches!(self.set.background.as_str(), "gif" | "plain" | "blur");
        // (how much of its colors' glow a scene wants: none over a video)
        let glow_of = |(vid, drawn): (f32, bool)| (1.0 - vid) * if !drawn || own { if drawn { 0.30 } else { 0.62 } } else { 0.0 };
        let (vid, glow) = match self.cross_picture() {
            // a crossfade of the songs: the one coming over the one going, as much as the sound has moved to it
            Some((kx, main_going)) => {
                let src = |k: Option<&String>| k.and_then(|k| self.lib.tracks.get(k)).and_then(art::source);
                let x = self.xf.as_ref();
                let (from, to) = (src(x.map(|x| &x.from)), src(x.map(|x| &x.to)));
                let a = self.paint_scene(c, r, k, main_going, Some(from));
                let b = self.paint_scene(c, r, k * kx, !main_going, Some(to));
                (lerp(a.0, b.0, kx), lerp(glow_of(a), glow_of(b), kx))
            }
            None => {
                self.warm_clip_other(c);
                let a = self.paint_scene(c, r, k, true, None);
                (a.0, glow_of(a))
            }
        };
        let clip = vid >= 0.999;
        // the cover's colors, drifting slowly over it ("blur": the cover alone)
        if glow > 0.0 {
            let pal = self.backdrop_colors();
            let t = if self.reduced() { 0.0 } else { self.t0.elapsed().as_secs_f32() };
            let (w, h) = (r.w, r.h);
            let size = w.max(h) * 0.75;
            let strong = glow * k;
            for (i, col) in pal.iter().cycle().take(5).enumerate() {
                let f = i as f32;
                let cx = r.x + w * (0.5 + 0.38 * (t * (0.05 + f * 0.013) + f * 1.9).sin());
                let cy = r.y + h * (0.5 + 0.36 * (t * (0.043 + f * 0.017) + f * 2.7).cos());
                let rad = size * (0.75 + 0.18 * (t * 0.07 + f).sin());
                draw::glow(c, cx, cy, rad, col.mix(Color::hex(0), 0.25).fade(strong));
            }
        }
        // darker toward the bottom and under the words: white text stays readable (a GIF can be bright anywhere)
        let all = match self.set.background.as_str() {
            _ if stage => 0.2,
            _ if clip => 0.5,
            "gif" => 0.5,
            "plain" => lerp(0.1, 0.5, vid),
            _ => lerp(0.34, 0.5, vid),
        };
        veil(c, r, side, all * k, if self.set.background == "plain" { 0.0 } else { 0.34 * k });
        let foot = if stage { 0.3 } else { 0.5 };
        c.gradient_v(rect(r.x, r.bottom() - 260.0, r.w, 260.0), Color::hex(0).fade(0.0), Color::hex(0).fade(foot * k));
    }

    /// The cover on its way (or at its place): its shadow, then the pictures. `p`: 0 in the bar, 1 in place.
    fn paint_big_cover(&mut self, c: &mut Canvas, r: Rect, radius: f32, p: f32) {
        // a soft shadow that grows with it
        for i in 0..14 {
            let d = i as f32 * 2.6 * p;
            c.fill_round(r.offset(0.0, 14.0 * p).inset(-d + 10.0 * p), radius + d, Color::hex(0).fade(0.034 * p));
        }
        let fade = self.now_art.fade();
        let (before, shown) = (self.now_art.before.clone(), self.now_art.shown.clone());
        let pal = self.pal.clone();
        let wic = self.wic.clone();
        let arts: Vec<(Option<String>, f32)> = match &before {
            Some(_) => vec![(before, 1.0), (shown, fade)],
            None => vec![(shown, 1.0)],
        };
        draw::rounded(c, r, radius, |c| {
            for (src, opacity) in arts {
                match src {
                    Some(s) => {
                        // the bar's small picture first, then the big one: no jump from blurred to sharp
                        let big = self.arts.get(&s).cloned();
                        let k = big.as_ref().map(|a| ramp(p, 0.04, 0.35) * ramp(a.at.elapsed().as_secs_f32(), 0.0, 0.2)).unwrap_or(0.0);
                        if k < 1.0 {
                            self.cover_plain(c, &s, r, 128, opacity);
                        }
                        if let Some(a) = big
                            && k > 0.0
                        {
                            c.image(a.big_key, r, opacity * k, || art::from_pixels(&wic, &a.big));
                        }
                    }
                    None => {
                        c.fill(r, pal.solid2.fade(opacity));
                        let s = (r.w * 0.4).min(48.0);
                        c.icon(&ic::NOTE, r.centered(s, s), pal.t3.fade(opacity));
                    }
                }
            }
        });
        // Apple Music's motion cover, once everything is in place
        if let Some((_, m)) = &self.motion
            && !self.reduced()
            && !m.frames.is_empty()
            && p >= 1.0
            && !self.now_moving()
        {
            let i = ((self.t0.elapsed().as_secs_f32() * m.fps) as usize) % m.frames.len();
            let key = 0x4d00_0000_0000_0000u64 + i as u64;
            if let Some(old) = self.motion_last
                && old != key
            {
                c.forget_image(old);
            }
            self.motion_last = Some(key);
            let data = m.frames[i].as_slice();
            let k = ramp(self.now_still.elapsed().as_secs_f32(), 0.0, 0.35);
            draw::image_fill(c, key, r, radius, k, || art::decode_bytes(&wic, data, 600));
        }
    }

    /// "Now playing", at the point of its opening where the spring is.
    pub fn paint_now(&mut self, c: &mut Canvas, w: f32, h: f32) {
        self.follow_song();
        if self.now_moving() {
            self.now_still = Instant::now();
        }
        let p = self.now_p.x;
        let full = rect(0.0, 0.0, w, h);
        let at = self.place(w, h);
        let still = self.reduced();
        // reduced motion: a short crossfade, nothing travels
        let (bg, title, controls, extra, travel) =
            if still { (p, p, p, p, 1.0) } else { (ramp(p, 0.0, 0.62), ramp(p, 0.48, 0.90), ramp(p, 0.58, 0.97), ramp(p, 0.62, 1.0), p) };
        self.paint_backdrop(c, full, &at, bg);
        if self.staged() && !self.now_moving() {
            self.paint_stage(c, w, h);
            return;
        }
        let glass = self.set.glass;
        if glass {
            self.glass_copy(c, Pane::Over);
        }
        let white = Color::hex(0xffffff);
        let dim = white.fade(0.66);
        // the cover, from the bar to its place
        let from = Self::bar_cover(h);
        let to = at.cover;
        let cr = rect(lerp(from.x, to.x, travel), lerp(from.y, to.y, travel), lerp(from.w, to.w, travel), lerp(from.h, to.h, travel));
        let radius = lerp(8.0, at.radius, travel);
        let cur = self.current().cloned();
        // the buttons of the top
        draw::layer(c, rect(0.0, 0.0, w - 140.0, 60.0), extra, |c| {
            if glass {
                self.glass_pane(c, rect(12.0, 10.0, 132.0, 44.0), 22.0, Pane::Over);
            }
            self.icon_btn(c, &ic::COLLAPSE, rect(18.0, 14.0, 36.0, 36.0), Hit::NowClose, white);
            self.icon_btn(c, &ic::BARS, rect(60.0, 14.0, 36.0, 36.0), Hit::NowBackground, if self.viz_style().is_some() { white } else { dim });
            let jam = self.now_panel == Some(Panel::Jam) || self.jam.is_some();
            let jr = rect(102.0, 14.0, 36.0, 36.0);
            if self.now_panel == Some(Panel::Jam) {
                c.fill_round(jr, 18.0, white.fade(0.2));
            }
            self.icon_btn(c, &ic::JAM, jr, Hit::JamBtn, if jam { white } else { dim });
            self.paint_jam_badge(c, jr, white, Color::hex(0x111111));
            // on the right when nothing is open, over the panel otherwise
            let tabs = [(Panel::Lyrics, tr("Lyrics")), (Panel::Queue, tr("Queue"))];
            // (with them, the way to the stage: the video and the words alone)
            let stage_w = c.text_width(tr("Stage"), Font::BodyBold) + 52.0;
            let wide: f32 = tabs.iter().map(|t| c.text_width(t.1, Font::BodyBold) + 38.0).sum::<f32>() + stage_w + 8.0;
            // (over a narrow panel, in a long language, they come out to the left rather than under the window's
            // buttons; never on the buttons on the left either)
            let mut x = lerp(w - 156.0 - wide, w - at.side, self.side_p.x).min(w - 156.0 - wide).max(146.0);
            for (tab, label) in tabs {
                let tw = c.text_width(label, Font::BodyBold) + 30.0;
                let r = rect(x, 14.0, tw, 34.0);
                let active = self.now_panel == Some(tab);
                let hot = self.hovered(&Hit::NowTab(tab));
                if glass && !active {
                    self.glass_pane(c, r, 17.0, Pane::Over);
                    c.fill_round(r, 17.0, white.fade(if hot { 0.12 } else { 0.0 }));
                } else {
                    c.fill_round(r, 17.0, if active { white } else { white.fade(if hot { 0.24 } else { 0.14 }) });
                }
                c.text(label, r, Font::BodyBold, if active { Color::hex(0x111111) } else { white }, Align::Center);
                self.hits.add(r, Hit::NowTab(tab));
                x += tw + 8.0;
            }
            let r = rect(x, 14.0, stage_w, 34.0);
            let hot = self.hovered(&Hit::Stage);
            if glass {
                self.glass_pane(c, r, 17.0, Pane::Over);
                c.fill_round(r, 17.0, white.fade(if hot { 0.12 } else { 0.0 }));
            } else {
                c.fill_round(r, 17.0, white.fade(if hot { 0.24 } else { 0.14 }));
            }
            c.icon(&ic::MIC, rect(r.x + 12.0, r.y + 9.0, 16.0, 16.0), white);
            c.text(tr("Stage"), rect(r.x + 32.0, r.y, r.w - 44.0, r.h), Font::BodyBold, white, Align::Center);
            self.hits.add(r, Hit::Stage);
        });
        let Some(t) = cur else {
            draw::text(c, tr("Nothing is playing"), rect(0.0, h / 2.0 - 20.0, w, 40.0), 24.0, 700, white.fade(extra), Align::Center);
            return;
        };
        let slide = |k: f32| if still { 0.0 } else { (1.0 - k) * 22.0 };
        // a music video playing behind: the song's card narrows, the video stays in view
        let vid = self.clip_cover_hide();
        let tw = lerp(at.tw, at.tw.min(400.0), vid);
        let tx = at.tx + (at.tw - tw) / 2.0;
        let mid = tx + tw / 2.0;
        if glass {
            // the song and its controls on a pane of glass: the player bar itself, stretching up into it like a drop
            let card = rect(tx - 28.0, at.ty - 16.0, tw + 56.0, 230.0);
            let from = Self::bar_pane(rect(0.0, h - PLAYER_H, w, PLAYER_H));
            let e = if still { 1.0 } else { travel };
            let r = rect(lerp(from.x, card.x, e), lerp(from.y, card.y, e), lerp(from.w, card.w, e), lerp(from.h, card.h, e));
            let wave = (e * std::f32::consts::PI).sin();
            let r = squeeze(r, (1.0 + 0.07 * wave, 1.0 - 0.06 * wave));
            let op = if still { p } else { 1.0 };
            // (one edge map, the card's, stretched on the way)
            self.glass_pane_with(c, r, lerp(24.0, 28.0, e), Pane::Over, op, Some((card.w, card.h)));
        }
        // title, artist, like
        let ty = at.ty + slide(title);
        let band = rect(tx - 20.0, ty - 10.0, tw + 40.0, 84.0);
        let words = if still { 1.0 } else { self.now_art.title() };
        // a crossfade of the songs: the title going fades out, then the coming one in, with the sound
        let titles = match self.cross_titles() {
            Some((a, b, k)) => vec![(a, 1.0 - ramp(k, 0.0, 0.55)), (b, ramp(k, 0.45, 1.0))],
            None => vec![(t.clone(), words)],
        };
        draw::layer(c, band, title, |c| {
            for (song, words) in &titles {
                if *words > 0.003 {
                    draw::text(c, &song.title, rect(tx, ty, tw - 50.0, 36.0), 26.0, 800, white.fade(*words), Align::Left);
                    if titles.len() > 1 {
                        c.text(&song.artist, rect(tx, ty + 36.0, tw - 50.0, 24.0), Font::Title, dim.fade(*words), Align::Left);
                    }
                }
            }
            self.hits.add(rect(tx, ty, tw - 50.0, 36.0), Hit::NowTitle);
            // each artist a link (while two songs cross, their names are only text)
            if titles.len() == 1 {
                let (song, words) = titles[0].clone();
                self.artist_links(
                    c,
                    &song.artist,
                    &song.key,
                    rect(tx, ty + 36.0, tw - 50.0, 24.0),
                    Font::Title,
                    dim.fade(words),
                    white.fade(words),
                    Align::Left,
                );
            }
            let heart = rect(tx + tw - 40.0, ty + 10.0, 40.0, 40.0);
            if t.liked {
                self.icon_fill_btn(c, &ic::HEART, heart, Hit::LikeNow, white);
            } else {
                self.icon_btn(c, &ic::HEART, heart, Hit::LikeNow, dim);
            }
        });
        // progress, controls, volume
        let py = at.ty + 78.0 + slide(controls);
        let band = rect(tx - 60.0, py - 10.0, tw + 120.0, 168.0);
        draw::layer(c, band, controls, |c| {
            let (pos, dur) = self.shown_position();
            let v = if dur > 0.0 { (pos / dur) as f32 } else { 0.0 };
            self.slider(c, rect(tx, py, tw, 20.0), v, Hit::Seek, white);
            c.text(&clock(pos), rect(tx, py + 18.0, 80.0, 20.0), Font::Small, dim, Align::Left);
            c.text(&format!("-{}", clock((dur - pos).max(0.0))), rect(tx + tw - 80.0, py + 18.0, 80.0, 20.0), Font::Small, dim, Align::Right);
            // compact: the controls take little room over a picture or a video
            let cy = py + 46.0;
            let on = |b: bool| if b { white } else { dim };
            self.icon_btn(c, &ic::SHUFFLE, rect(mid - 130.0, cy + 6.0, 36.0, 36.0), Hit::Shuffle, on(self.set.shuffle));
            self.icon_fill_btn(c, &ic::PREV, rect(mid - 80.0, cy + 2.0, 44.0, 44.0), Hit::Prev, white);
            let pr = rect(mid - 26.0, cy - 2.0, 52.0, 52.0);
            let hot = self.hovered(&Hit::PlayPause);
            let q = squeeze(if hot { pr.inset(-2.0) } else { pr }, self.squish(&Hit::PlayPause));
            c.fill_round(q, q.h.min(q.w) / 2.0, white);
            let icon = if self.st.playing && self.loading.is_none() { &ic::PAUSE } else { &ic::PLAY };
            c.icon_fill(icon, rect(pr.x + 15.0, pr.y + 15.0, 22.0, 22.0), Color::hex(0x111111));
            self.hits.add(pr, Hit::PlayPause);
            self.icon_fill_btn(c, &ic::NEXT, rect(mid + 36.0, cy + 2.0, 44.0, 44.0), Hit::Next, white);
            self.icon_btn(c, &ic::REPEAT, rect(mid + 94.0, cy + 6.0, 36.0, 36.0), Hit::Repeat, on(self.set.repeat > 0));
            if self.set.repeat == 2 {
                c.text("1", rect(mid + 117.0, cy + 6.0, 12.0, 12.0), Font::SmallBold, white, Align::Center);
            }
            let vy = cy + 62.0;
            let vol = self.set.volume;
            c.icon(if vol <= 0.001 { &ic::MUTE } else { &ic::VOLUME }, rect(mid - 96.0, vy + 2.0, 16.0, 16.0), dim);
            self.hits.add(rect(mid - 102.0, vy - 4.0, 28.0, 28.0), Hit::Mute);
            self.slider(c, rect(mid - 70.0, vy, 140.0, 20.0), vol, Hit::Volume, white);
            // "Play on", on the other side of the volume
            let chosen = !self.st.following && self.st.output.is_some();
            let dr = rect(mid + 74.0, vy - 4.0, 28.0, 28.0);
            let hot = self.hovered(&Hit::Outputs);
            c.icon(
                &ic::DEVICES,
                rect(dr.x + 6.0, dr.y + 6.0, 16.0, 16.0),
                if chosen {
                    self.pal.accent
                } else if hot {
                    white
                } else {
                    dim
                },
            );
            self.hits.add(dr, Hit::Outputs);
        });
        // over the words it passes on its way; a music video playing behind: it fades away once out of the bar
        let gone = vid * if still { 1.0 } else { ramp(travel, 0.15, 0.75) };
        let shown = if still { p } else { 1.0 } * (1.0 - gone);
        if shown > 0.003 {
            draw::layer(c, full, shown, |c| self.paint_big_cover(c, cr, radius, travel));
        }
        if gone < 0.5 {
            self.hits.add(cr, Hit::NowCover);
        }
        self.now_cover_rect = Some(cr);
        // lyrics or queue, coming from the right
        let s = self.side_p.x * extra;
        if s > 0.003 {
            let k = ramp(s, 0.15, 1.0);
            let sr = rect(at.left + (1.0 - k) * 30.0, 60.0, at.side - 30.0, h - 76.0);
            if glass {
                // the panel's glass swells in from the right
                let pane = rect(sr.x - 6.0, sr.y - 8.0, sr.w + 12.0, sr.h + 12.0);
                let pane = scaled_from(pane, pane.right(), pane.y + pane.h / 2.0, 0.9 + 0.1 * k, 1.0);
                self.glass_pane_with(c, pane, 24.0, Pane::Over, k, Some((sr.w + 12.0, sr.h + 12.0)));
            }
            draw::layer(c, rect(at.left, 50.0, w - at.left, h - 50.0), k, |c| match self.now_tab {
                Panel::Lyrics => self.paint_lyrics(c, sr, true),
                Panel::Queue => self.paint_queue(c, sr, true),
                Panel::Jam => self.paint_jam(c, sr, true),
            });
        }
    }

    pub fn paint_queue(&mut self, c: &mut Canvas, r: Rect, big: bool) {
        let p = self.pal.clone();
        let (ink, dim) = if big { (Color::hex(0xffffff), Color::hex(0xffffff).fade(0.6)) } else { (p.t1, p.t3) };
        self.qs.rect = r;
        if self.queue.is_empty() {
            c.text(tr("The queue is empty."), rect(r.x + 20.0, r.y + 20.0, r.w - 40.0, 30.0), Font::Body, dim, Align::Left);
            return;
        }
        c.clip(r);
        let mut y = r.y + 4.0;
        // "Clear queue" as wide as its words in this language (before: 96 px, a long one was cut), the title in what is
        // left at its left
        let cw = if self.in_jam() { 0.0 } else { (c.text_width(tr("Clear queue"), Font::Small) + 8.0).max(96.0).min(r.w * 0.5) };
        let title = rect(r.x + 20.0, y, (r.w - 34.0 - cw - 12.0).max(0.0), 24.0);
        c.text(tr("Now playing"), title, Font::SmallBold, dim, Align::Left);
        self.lay("queue_title", tr("Now playing"), title, c.text_width(tr("Now playing"), Font::SmallBold));
        if !self.in_jam() {
            let clear = rect(r.right() - 14.0 - cw, y - 2.0, cw, 26.0);
            c.text(tr("Clear queue"), clear, Font::Small, if self.hovered(&Hit::QueueClear) { ink } else { dim }, Align::Right);
            self.lay("clear_queue", tr("Clear queue"), clear, c.text_width(tr("Clear queue"), Font::Small));
            self.hits.add(clear, Hit::QueueClear);
        }
        y += 30.0;
        let keys = self.queue.clone();
        let start = self.qpos.min(keys.len() - 1);
        // the song playing stays at the top; "Next up" scrolls under it
        self.queue_row(c, r, y, start, &keys[start], big, ink, dim);
        y += QROW + 8.0;
        c.text(tr("Next up"), rect(r.x + 20.0, y, r.w - 40.0, 24.0), Font::SmallBold, dim, Align::Left);
        y += 30.0;
        self.qs.first_top = y;
        let n = keys.len() - start - 1;
        self.qs.max = (n as f32 * QROW - (r.bottom() - y)).max(0.0);
        self.qs.scroll = self.qs.scroll.clamp(0.0, self.qs.max);
        let list = rect(r.x, y, r.w, (r.bottom() - y).max(0.0));
        c.clip(list);
        for (i, k) in keys.iter().enumerate().skip(start + 1) {
            let ry = y + (i - start - 1) as f32 * QROW - self.qs.scroll;
            if ry > r.bottom() {
                break;
            }
            if ry + QROW < y {
                continue;
            }
            self.queue_row(c, r, ry, i, k, big, ink, dim);
        }
        self.paint_queue_waiting(c, r, dim);
        self.paint_queue_drop(c, r.x + 10.0, r.w - 20.0);
        c.unclip();
        c.unclip();
    }

    /// A row of the queue: its cover, title, artists (links), and its remove button under the pointer.
    #[allow(clippy::too_many_arguments)]
    fn queue_row(&mut self, c: &mut Canvas, r: Rect, y: f32, i: usize, k: &str, big: bool, ink: Color, dim: Color) {
        let p = self.pal.clone();
        let Some(t) = self.lib.tracks.get(k).cloned() else { return };
        let row = rect(r.x + 10.0, y, r.w - 20.0, 56.0);
        let hit = Hit::QueueRow(i);
        let current = i == self.qpos;
        let hot = self.hovered(&hit) || self.hovered(&Hit::QueueRemove(i)) || self.link_hovered(k);
        let dragged = matches!(&self.drag, Some(super::Drag::Queue(d, _, dk)) if super::queue::find_entry(&self.queue, *d, dk) == Some(i));
        if self.qs.sel == Some(i) && !current {
            c.fill_round(row, 8.0, ink.fade(0.14));
        } else if hot && self.drag.is_none() {
            c.fill_round(row, 8.0, ink.fade(0.08));
        }
        let src = art::source(&t);
        self.cover(c, src.as_deref(), rect(row.x + 8.0, row.y + 8.0, 40.0, 40.0), 5.0, 96);
        c.text(
            &t.title,
            rect(row.x + 60.0, row.y + 8.0, row.w - 110.0, 22.0),
            Font::BodyBold,
            if current { p.accent.mix(Color::hex(0xffffff), if big { 0.4 } else { 0.0 }) } else { ink },
            Align::Left,
        );
        self.hits.add(row, hit);
        self.artist_links(c, &t.artist, k, rect(row.x + 60.0, row.y + 29.0, row.w - 110.0, 20.0), Font::Small, dim, ink, Align::Left);
        if !current && hot && self.drag.is_none() {
            self.icon_btn(c, &icons::CLOSE, rect(row.right() - 38.0, row.y + 14.0, 28.0, 28.0), Hit::QueueRemove(i), dim);
        }
        if dragged {
            c.fill_round(row, 8.0, (if big { Color::hex(0) } else { p.bg }).fade(0.55));
        }
    }
}
