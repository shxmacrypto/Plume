//! The seek bar that shows the shape of the song (`crate::wave`): bars as strong as the sound, those already heard in
//! the accent. The shape is made on a thread the first time a song plays; until it is there (and when the switch of the
//! settings is off) the bar is the plain line. The bars are drawn once into a mask for the graphics card, and each image
//! only fills that mask with two or three colours. Under the pointer: the time there, and the line sung at that time.

use super::{App, Drag, Hit, draw, liquid::Pane, with_app};
use crate::{art::key as hash, i18n::tr, library::Track, wave::Shape, yt};
use plume_ui::{Align, Canvas, Color, Font, Rect, rect};
use std::{rc::Rc, time::Instant};
use windows::{
    Win32::Graphics::{
        Direct2D::{
            Common::{D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT},
            D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_PROPERTIES, D2D1_OPACITY_MASK_CONTENT_GRAPHICS, ID2D1Bitmap,
            ID2D1RenderTarget, ID2D1SolidColorBrush,
        },
        Dxgi::Common::DXGI_FORMAT_A8_UNORM,
    },
    core::Interface,
};

/// How high the bars are, and how long they take to rise from the line (seconds).
pub const HIGH: f32 = 26.0;
const RISE: f32 = 0.4;
/// A bar and the space after it.
const BAR: f32 = 2.0;
const STEP: f32 = 3.0;

/// The bars of one song at one size, as the graphics card keeps them.
struct Mask {
    of: (u64, u32, u32),
    bmp: ID2D1Bitmap,
    brush: ID2D1SolidColorBrush,
    rt: ID2D1RenderTarget,
}

/// The masks of one window (a mask belongs to its drawing surface).
#[derive(Default)]
pub struct Masks(Vec<Mask>);

#[derive(Default)]
pub struct Waves {
    /// The song asked for last, whether its whole file was waited for, and its shape once known (None inside: there is
    /// none to show).
    key: String,
    waited: bool,
    shape: Option<Option<Rc<Shape>>>,
    since: Option<Instant>,
    /// The bars are rising: another image is wanted.
    pub rising: bool,
    masks: Masks,
}

/// The colours of the bar: not heard yet, heard, and between the two and the pointer.
pub struct Inks {
    pub rest: Color,
    pub heard: Color,
    pub ahead: Color,
}

/// The bars as an alpha picture of `w` by `h` pixels, `scale` pixels a unit: round ends, whole pixels across.
fn picture(shape: &Shape, w: u32, h: u32, scale: f32) -> Vec<u8> {
    let bar = (BAR * scale).round().max(1.0) as usize;
    let step = ((STEP * scale).round() as usize).max(bar + 1);
    let (w, h) = (w as usize, h as usize);
    let mut px = vec![0u8; w * h];
    let n = (w + step - bar) / step;
    let (mid, half) = (h as f32 / 2.0, bar as f32 / 2.0);
    for (i, s) in shape.bars(n).into_iter().enumerate() {
        // (a silence is still a dot: the bar goes on)
        let tall = (h as f32 * s).max(bar as f32);
        let straight = (tall / 2.0 - half).max(0.0);
        for y in 0..h {
            let dy = ((y as f32 + 0.5 - mid).abs() - straight).max(0.0);
            for x in 0..bar {
                let dx = x as f32 + 0.5 - half;
                let a = (half - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
                if let Some(p) = px.get_mut(y * w + i * step + x) {
                    *p = (a * 255.0) as u8;
                }
            }
        }
    }
    px
}

impl Masks {
    fn get(&mut self, c: &mut Canvas, key: u64, shape: &Shape, w: f32, h: f32) -> Option<&Mask> {
        let (rt, scale) = (c.target(), c.scale());
        // (the graphics card started again: its pictures are gone)
        self.0.retain(|m| m.rt.as_raw() == rt.as_raw());
        let of = (key, (w * scale).round() as u32, (h * scale).round() as u32);
        if of.1 == 0 || of.2 == 0 || of.1 > 8192 {
            return None;
        }
        if let Some(i) = self.0.iter().position(|m| m.of == of) {
            return self.0.get(i);
        }
        // two sizes of a song at the most: the player bar's and the one of "Now playing"
        self.0.retain(|m| m.of.0 == key);
        if self.0.len() > 1 {
            self.0.remove(0);
        }
        let px = picture(shape, of.1, of.2, scale);
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        // SAFETY: Direct2D objects of this thread; `px` holds `of.2` rows of `of.1` bytes
        let made = unsafe {
            rt.CreateBitmap(D2D_SIZE_U { width: of.1, height: of.2 }, Some(px.as_ptr() as *const _), of.1, &props)
                .and_then(|bmp| Ok(Mask { of, bmp, brush: rt.CreateSolidColorBrush(&draw::col(Color::hex(0)), None)?, rt: rt.clone() }))
        };
        self.0.push(made.ok()?);
        self.0.last()
    }

    /// Draws the bars of `shape` in `r`: heard up to `v` (0 to 1), and `ahead` up to the pointer. `rise`: 0 the bars lie
    /// flat, 1 they stand.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, c: &mut Canvas, key: u64, shape: &Shape, r: Rect, v: f32, ahead: Option<f32>, rise: f32, inks: &Inks) -> bool {
        let scale = c.scale();
        let r = rect(c.snap(r.x), c.snap(r.y), r.w, r.h);
        let Some(m) = self.get(c, key, shape, r.w, r.h) else { return false };
        let (w, h) = (m.of.1 as f32, m.of.2 as f32);
        let tall = (r.h * rise).max(BAR);
        let (top, bottom) = (r.y + (r.h - tall) / 2.0, r.y + (r.h + tall) / 2.0);
        let v = v.clamp(0.0, 1.0);
        let far = ahead.map_or(v, |a| a.clamp(0.0, 1.0)).max(v);
        let part = |a: f32, b: f32, col: Color| {
            // (whole pixels: the two colours meet without a seam)
            let (a, b) = ((a * w).round(), (b * w).round());
            if b <= a || col.a < 0.004 {
                return;
            }
            let from = D2D_RECT_F { left: a, top: 0.0, right: b, bottom: h };
            let to = D2D_RECT_F { left: r.x + a / scale, top, right: r.x + b / scale, bottom };
            // SAFETY: Direct2D objects of this thread, of the same drawing surface (`get`)
            unsafe {
                m.brush.SetColor(&draw::col(col));
                m.rt.FillOpacityMask(&m.bmp, &m.brush, D2D1_OPACITY_MASK_CONTENT_GRAPHICS, Some(&to), Some(&from));
            }
        };
        // SAFETY: as above; the mode is put back as it was
        unsafe { m.rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED) };
        part(0.0, v, inks.heard);
        part(v, far, inks.ahead);
        part(far, 1.0, inks.rest);
        unsafe { m.rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
        true
    }
}

/// The bars stand for the song on screen: a file cut short, or another version of the song, is not shown.
fn fits(shape: &Shape, dur: f64) -> bool {
    shape.heard() && (dur <= 0.0 || (shape.dur as f64 - dur).abs() <= (dur * 0.03).max(3.0))
}

impl App {
    /// The songs whose sound is worth reading for their shape and their loudness (`wave::want`).
    pub(super) fn waves_wanted(&self) {
        let xf = self.xf.iter().flat_map(|x| [&x.from, &x.to]);
        let songs = [&self.cur, &self.prepared].into_iter().flatten().map(|c| &c.1);
        crate::wave::want(self.current().map(|t| &t.key).into_iter().chain(&self.loading).chain(songs).chain(xf));
    }

    /// The shape of the song on screen, when it is known and wanted. Asked for on a thread otherwise.
    pub fn shape_now(&mut self) -> Option<(u64, Rc<Shape>)> {
        if !self.set.seek_wave {
            return None;
        }
        let t = self.current()?.clone();
        // (nothing is loaded yet, last time's song: only what is already here)
        let wait = self.cur.is_some();
        if self.waves.key != t.key {
            self.waves.key = t.key.clone();
            (self.waves.shape, self.waves.since) = (None, None);
            self.shape_ask(t, wait);
            return None;
        }
        if wait && !self.waves.waited && !matches!(self.waves.shape, Some(Some(_))) {
            self.shape_ask(t, true);
            return None;
        }
        let dur = self.shown_position().1;
        self.waves.shape.clone().flatten().filter(|s| fits(s, dur)).map(|s| (hash(&t.key), s))
    }

    fn shape_ask(&mut self, t: Track, wait: bool) {
        self.waves.waited = wait;
        crate::wave::want_too(&t.key);
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let mut gave_up = false;
            let made = crate::wave::kept(&t).or_else(|| {
                let file = if wait { super::player::whole_file(&t) } else { t.path.clone().filter(|p| t.local() && p.is_file()).or_else(|| yt::cached(&t)) }?;
                let made = crate::wave::of(&t, &file, || crate::wave::wanted(&t.key));
                gave_up = made.as_ref().is_err_and(|e| e == crate::loud::GIVEN_UP);
                made.map_err(|e| crate::clip::log(format!("shape of {}: {e}", t.key))).ok()
            });
            gave_up |= made.is_none() && !crate::wave::wanted(&t.key);
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                if let Some(s) = &made {
                    app.tempo_learned(&t.key, s.bpm, s.key);
                }
                if app.waves.key != t.key || (made.is_none() && app.waves.waited != wait) {
                    return;
                }
                // (left for another song, and back on this one: asked again)
                if gave_up {
                    app.waves.key.clear();
                    return;
                }
                if made.is_some() {
                    app.waves.since = Some(Instant::now());
                    cx.repaint();
                }
                app.note(format!("shape {} {}", t.key, made.is_some()));
                app.waves.shape = Some(made.map(Rc::new));
            });
        });
    }

    /// The song's bar: its shape when it is known, else the plain line. `r`: where the line is (20 high); `heard`: the
    /// colour of what was heard.
    pub fn seek_bar(&mut self, c: &mut Canvas, r: Rect, v: f32, line: Color, heard: Color, value: &str) {
        let shape = self.shape_now();
        self.waves.rising = false;
        let Some((key, shape)) = shape else { return self.slider(c, r, v, Hit::Seek, line, value) };
        let t = self.waves.since.map_or(RISE, |s| s.elapsed().as_secs_f32());
        let k = if self.reduced() || t >= RISE { 1.0 } else { 1.0 - (1.0 - t / RISE).powi(3) };
        self.waves.rising = k < 1.0;
        let ink = if self.over_now { Color::hex(0xffffff) } else { self.pal.t1 };
        let q = rect(r.x, r.y + (r.h - HIGH) / 2.0, r.w, HIGH);
        let held = matches!(self.drag, Some(Drag::Seek(_)));
        let ahead = self.seek_pointer().filter(|_| !held).map(|x| ((x - q.x) / q.w.max(1.0)).clamp(0.0, 1.0));
        let inks = Inks { rest: ink.fade(0.26), heard, ahead: ink.fade(0.5) };
        let mut masks = std::mem::take(&mut self.waves.masks);
        let drawn = masks.draw(c, key, &shape, q, v, ahead, k, &inks);
        self.waves.masks = masks;
        if !drawn {
            return self.slider(c, r, v, Hit::Seek, line, value);
        }
        c.note_slider(q, self.name_of(&Hit::Seek), value, v.clamp(0.0, 1.0), self.st(&Hit::Seek), &Hit::Seek);
        self.quiet_seek(c);
        self.hits.add(q, Hit::Seek);
    }

    /// The bar tells the time under the pointer by itself: no tooltip with its name over it.
    fn quiet_seek(&self, c: &mut Canvas) {
        let last = c.noted().saturating_sub(1);
        c.arrange(last, |n| n.iter_mut().for_each(|n| n.tip = false));
    }

    /// Where the pointer is on the seek bar (its x), when it is on it or holds it.
    fn seek_pointer(&self) -> Option<f32> {
        let on = matches!(self.drag, Some(Drag::Seek(_))) || (self.drag.is_none() && self.hover == Some(Hit::Seek));
        self.artists.mouse.filter(|_| on && self.menu.is_none() && self.modal.is_none()).map(|p| p.x)
    }

    /// The song playing has timed lyrics.
    pub(super) fn timed_lyrics(&self) -> bool {
        let Some(t) = self.current() else { return false };
        self.lyrics.as_ref().filter(|(k, _)| *k == t.key).and_then(|(_, a)| a.lyrics.as_ref()).is_some_and(|l| l.synced)
    }

    /// The line of the lyrics sung at `t` seconds, when they are timed.
    pub(super) fn line_at(&self, t: f64) -> Option<String> {
        let key = &self.current()?.key;
        let l = self.lyrics.as_ref().filter(|(k, _)| k == key)?.1.lyrics.as_ref().filter(|l| l.synced)?;
        l.lines.get(l.current(t + 0.25)?).map(|(_, s)| s.trim().to_string()).filter(|s| !s.is_empty())
    }

    /// Over the seek bar, at the pointer: the time there, and the line sung then.
    pub fn paint_seek_tip(&mut self, c: &mut Canvas, w: f32) {
        let (Some(x), Some(q)) = (self.seek_pointer(), self.hits.rect_of(|h| *h == Hit::Seek)) else { return };
        let dur = self.shown_position().1;
        if dur <= 0.0 || q.w < 1.0 {
            return;
        }
        let x = x.clamp(q.x, q.right());
        let at = ((x - q.x) / q.w) as f64 * dur;
        let time = crate::library::clock(at);
        let words = self.line_at(at);
        let p = self.pal.clone();
        let tw = c.text_width(&time, Font::BodyBold).ceil();
        let lw = words.as_ref().map_or(0.0, |s| c.text_width(s, Font::Small).ceil().min(300.0));
        let (bw, bh) = (tw.max(lw) + 24.0, if words.is_some() { 50.0 } else { 30.0 });
        let b = rect((x - bw / 2.0).clamp(8.0, (w - bw - 8.0).max(8.0)), q.y - bh - 8.0, bw, bh);
        let over = self.now_open;
        let (t1, t2) = if over { (Color::hex(0xffffff), Color::hex(0xffffff).fade(0.74)) } else { (p.t1, p.t2) };
        // (a thin line at the place itself, over the bars)
        c.fill(rect(c.snap(x) - 0.5, q.y - 3.0, 1.0, q.h + 6.0), t1.fade(0.55));
        if self.set.glass {
            self.glass_copy(c, Pane::Menu);
            self.glass_pane(c, b, 11.0, if over { Pane::Over } else { Pane::Menu });
        } else {
            c.soft_shadow(b, 11.0, 10.0, 0.18);
            c.fill_round(b, 11.0, if over { Color::hex(0x26262a) } else { p.solid });
            c.stroke_round(b, 11.0, if over { Color::hex(0xffffff).fade(0.12) } else { p.ring }, 1.0);
        }
        c.text(&time, rect(b.x + 12.0, b.y + 5.0, bw - 24.0, 20.0), Font::BodyBold, t1, Align::Center);
        if let Some(s) = &words {
            c.text(s, rect(b.x + 12.0, b.y + 25.0, bw - 24.0, 18.0), Font::Small, t2, Align::Center);
        }
    }

    /// The row of the settings.
    pub(super) fn wave_words() -> (&'static str, &'static str) {
        (
            tr("Shape of the song in the seek bar"),
            tr("The bar shows where the song is quiet and where it is loud. Worked out on this PC the first time a song plays."),
        )
    }

    /// For the tests: what the bar shows.
    #[cfg(feature = "test-hook")]
    pub fn wave_state(&self) -> serde_json::Value {
        let s = self.waves.shape.as_ref().and_then(|s| s.as_ref());
        serde_json::json!({
            "key": self.waves.key, "known": self.waves.shape.is_some(), "shown": s.is_some_and(|s| fits(s, self.shown_position().1)),
            "dur": s.map(|s| s.dur), "bpm": s.map(|s| s.bpm), "tone": s.and_then(|s| s.key).map(crate::beat::key_name), "masks": self.waves.masks.0.len(),
            "rising": self.waves.rising, "tip": self.seek_pointer(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(bins: Vec<u8>, dur: f32) -> Shape {
        Shape { dur, loud: None, bpm: 0.0, key: None, bins }
    }

    #[test]
    fn the_bars_are_drawn_whole_and_as_tall_as_the_sound() {
        let mut bins = vec![0u8; crate::wave::BINS];
        bins[crate::wave::BINS / 2..].fill(255);
        let s = shape(bins, 100.0);
        for (w, h, scale) in [(300u32, 26u32, 1.0f32), (450, 39, 1.5), (7, 5, 2.0), (1, 1, 1.0)] {
            let px = picture(&s, w, h, scale);
            assert_eq!(px.len(), (w * h) as usize);
        }
        let px = picture(&s, 300, 26, 1.0);
        let tall = |x: usize| (0..26).filter(|y| px[y * 300 + x] > 100).count();
        // quiet: a dot; loud: the whole height; nothing between two bars
        assert!(tall(0) <= 2 && tall(0) > 0 && tall(297) >= 24 && tall(299) == 0, "{} {} {}", tall(0), tall(297), tall(299));
    }

    #[test]
    fn another_song_s_shape_is_not_shown() {
        let s = shape(vec![9; crate::wave::BINS], 200.0);
        assert!(fits(&s, 0.0) && fits(&s, 202.0) && fits(&s, 205.0) && !fits(&s, 240.0) && !fits(&s, 60.0));
        assert!(!fits(&shape(vec![0; crate::wave::BINS], 200.0), 200.0), "a silence has nothing to show");
    }
}
