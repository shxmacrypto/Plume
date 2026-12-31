//! What "Trim" shows of the film: the pictures where the cut starts and ends, and a line of small ones with two handles.
//! FFmpeg reads them one at a time, on threads: nothing is read before "Trim" is chosen, nothing is kept after.

use super::{App, Hit, State, Tools, with_app};
use crate::{
    ffmpeg::{self, Info, Seek},
    i18n::tr,
    opts::{Media, Preset, clock, media},
    queue::{self, Ctl},
    tools,
};
use plume_ui::{Align, Btn, Canvas, Font, Pt, Rect, parts, rect};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};
use windows::Win32::Graphics::Imaging::{GUID_WICPixelFormat32bppBGR, IWICBitmapSource, IWICImagingFactory};
use windows::core::Interface;

/// The small pictures of the line, and the size they are read at (twice the one drawn: sharp on every screen).
const CELLS: usize = 8;
const CELL: (u32, u32) = (84, 88);
/// The pictures of the start and the end hold in this.
const PIC: (u32, u32) = (322, 182);
/// The handles, as wide as they are drawn; the line; above and below it, the way of each handle.
const HANDLE: f32 = 10.0;
const LINE_H: f32 = 44.0;
const WAY_H: f32 = 8.0;
/// The shortest cut the handles make, in seconds.
const LEAST: f64 = 0.1;

/// A picture read, and its name for the canvas.
struct Pic {
    key: u64,
    size: (u32, u32),
    px: Rc<Vec<u8>>,
}

impl Pic {
    fn draw(&self, c: &mut Canvas, wic: &IWICImagingFactory, q: Rect) {
        let ((w, h), px) = (self.size, self.px.clone());
        c.image(self.key, q, 1.0, || -> Option<IWICBitmapSource> {
            // SAFETY: `px` holds w * h * 4 bytes (checked when it was read), which WIC copies
            unsafe { wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGR, w * 4, &px).ok()?.cast().ok() }
        });
    }
}

/// The picture of the start or of the end.
#[derive(Default)]
struct Side {
    /// What it shows: the time in milliseconds and how it was looked for.
    of: Option<(i64, Seek)>,
    pic: Option<Pic>,
}

pub struct Preview {
    id: u64,
    src: PathBuf,
    /// None while the file is read; `nothing` when it has no picture to show.
    info: Option<Info>,
    nothing: bool,
    line: Vec<Option<Pic>>,
    sides: [Side; 2],
    /// A picture of a side is being read: the next one waits, and only the last one asked is read.
    reading: bool,
    /// Stop the two threads: the file and its line, the sides.
    stops: [Arc<Ctl>; 2],
    /// Where the line was drawn: its left and its width.
    at: (f32, f32),
}

/// A handle being moved: the end's or the start's, and how far from it it was taken.
#[derive(Clone, Copy)]
pub struct Grip {
    end: bool,
    off: f32,
}

/// What the file holds, when it has pictures to show and a length.
fn read(src: &Path, ctl: &Ctl) -> Option<Info> {
    use std::os::windows::fs::MetadataExt;
    // (a file that is only online would be downloaded: that is for "Convert" to do)
    const NOT_HERE: u32 = 0x0040_0000 | 0x0004_0000 | 0x1000; // RECALL_ON_DATA_ACCESS | RECALL_ON_OPEN | OFFLINE
    if std::fs::metadata(src).ok()?.file_attributes() & NOT_HERE != 0 {
        return None;
    }
    let mut info = ffmpeg::probe(&tools::ffprobe(), src).ok().filter(|i| i.has_video && i.width > 0 && i.height > 0)?;
    if info.duration <= 0.0 {
        let _ = queue::run_ffmpeg(&ffmpeg::length_args(src, &info), ctl, &mut |t| info.duration = t);
    }
    (info.duration >= 2.0 * LEAST).then_some(info)
}

/// The times of the pictures to show for a cut: the first one kept, the last one kept.
fn shown(info: &Info, start: f64, end: f64) -> (f64, f64) {
    let one = 1.0 / if info.fps > 0.0 { info.fps } else { 25.0 };
    let long = if info.pictures > 0.0 { info.pictures.min(info.duration) } else { info.duration };
    let last = (long - one).max(0.0);
    let start = start.clamp(0.0, last);
    let end = if end > 0.0 { (end - one).clamp(start, last.max(start)) } else { last.max(start) };
    (start, end)
}

/// The cut (start, end; 0: up to the end) once a handle was moved to `t` in a film of `long` seconds.
fn moved((start, end): (f64, f64), long: f64, at_end: bool, t: f64) -> (f64, f64) {
    let tenth = |t: f64| (t * 10.0).round() / 10.0;
    let stop = if end > 0.0 { end.min(long) } else { long };
    if at_end {
        let t = tenth(t).max(tenth(start + LEAST));
        (start, if t >= long - LEAST / 2.0 { 0.0 } else { t })
    } else {
        (tenth(t).min(tenth(stop - LEAST)).max(0.0), end)
    }
}

/// The handle a press at `x` takes, the handles being drawn outside `a` and `b`: the one under the mouse, held where it
/// was taken; between them the nearest, which comes under the mouse.
fn taken(x: f32, a: f32, b: f32) -> Grip {
    if x <= a + 3.0 {
        Grip { end: false, off: if x >= a - HANDLE - 2.0 { x - a } else { 0.0 } }
    } else if x >= b - 3.0 {
        Grip { end: true, off: if x <= b + HANDLE + 2.0 { x - b } else { 0.0 } }
    } else {
        Grip { end: b - x < x - a, off: 0.0 }
    }
}

impl App {
    /// The film shown: the first that waits to be cut, else the one shown already while it is in the list.
    fn film(&self) -> Option<PathBuf> {
        let films = || self.items.iter().filter(|i| matches!(media(&i.src), Media::Video | Media::Other));
        let now = self.preview.as_ref().map(|p| &p.src);
        films().find(|i| i.state == State::Ready).or_else(|| films().find(|i| Some(&i.src) == now)).map(|i| i.src.clone())
    }

    /// The pictures are not needed any more: what reads them stops, and they are forgotten.
    pub fn end_preview(&mut self) {
        self.grip = None;
        if let Some(p) = self.preview.take() {
            p.stops.iter().for_each(|s| s.cancel());
            let [a, b] = p.sides;
            self.stale.extend(p.line.into_iter().flatten().chain(a.pic).chain(b.pic).map(|p| p.key));
        }
    }

    /// Begins to read `src`, then its line of pictures.
    fn begin_preview(&mut self, src: PathBuf) {
        self.end_preview();
        self.next_pic += 1;
        let id = self.next_pic;
        let stops = [Arc::new(Ctl::default()), Arc::new(Ctl::default())];
        let (ctl, file, sender) = (stops[0].clone(), src.clone(), self.win.sender());
        self.preview = Some(Preview {
            id,
            src,
            info: None,
            nothing: false,
            line: (0..CELLS).map(|_| None).collect(),
            sides: Default::default(),
            reading: false,
            stops,
            at: (0.0, 0.0),
        });
        std::thread::spawn(move || {
            let info = read(&file, &ctl);
            let known = info.clone();
            sender.send(move |h, cx| {
                if let Some(p) = with_app(h).and_then(|a| a.preview.as_mut()).filter(|p| p.id == id) {
                    p.nothing = known.is_none();
                    p.info = known;
                    cx.repaint();
                }
            });
            let Some(info) = info else { return };
            for i in 0..CELLS {
                let at = info.duration * (i as f64 + 0.5) / CELLS as f64;
                let px = queue::picture(&file, &info, at, Seek::Key, CELL, true, &ctl)
                    // (a film that does not say which are its key pictures)
                    .or_else(|| queue::picture(&file, &info, at, Seek::Before, CELL, true, &ctl));
                if ctl.cancelled() {
                    return;
                }
                let Some(px) = px else { continue };
                sender.send(move |h, cx| {
                    let Some(app) = with_app(h) else { return };
                    app.next_pic += 1;
                    let pic = Pic { key: app.next_pic, size: CELL, px: Rc::new(px) };
                    if let Some(p) = app.preview.as_mut().filter(|p| p.id == id) {
                        p.line[i] = Some(pic);
                        cx.repaint();
                    }
                });
            }
        });
    }

    /// Reads the picture of the start or of the end when it is not the one to show (one at a time).
    fn read_sides(&mut self) {
        let o = &self.set.opts;
        let (start, end, exact) = (o.trim_start, o.trim_end, o.trim_exact);
        let Some(p) = &mut self.preview else { return };
        let Some(info) = p.info.clone().filter(|_| !p.reading) else { return };
        let (a, b) = shown(&info, start, end);
        // (a copy begins at the key picture before the start: that one is shown)
        let want = [(a, if exact { Seek::Exact } else { Seek::Before }), (b, Seek::Exact)].map(|(t, s)| ((t * 1000.0).round() as i64, s));
        let Some(n) = (0..2).find(|&n| p.sides[n].of != Some(want[n])) else { return };
        let of = want[n];
        p.reading = true;
        let (id, src, ctl, sender) = (p.id, p.src.clone(), p.stops[1].clone(), self.win.sender());
        std::thread::spawn(move || {
            let size = ffmpeg::within(info.width, info.height, PIC);
            let px = queue::picture(&src, &info, of.0 as f64 / 1000.0, of.1, size, false, &ctl);
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                app.next_pic += 1;
                let key = app.next_pic;
                if let Some(p) = app.preview.as_mut().filter(|p| p.id == id) {
                    p.reading = false;
                    let old = std::mem::replace(&mut p.sides[n], Side { of: Some(of), pic: px.map(|px| Pic { key, size, px: Rc::new(px) }) });
                    app.stale.extend(old.pic.map(|p| p.key));
                    cx.repaint();
                }
            });
        });
    }

    /// The film of "Trim", over the two times. Returns the y below it.
    pub fn paint_preview(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let t = self.pal.skin.clone();
        let Some(film) = self.film() else {
            self.end_preview();
            return y;
        };
        if self.tools != Tools::Ready {
            self.end_preview();
            if matches!(self.tools, Tools::Installing(_)) {
                return y;
            }
            // nothing can read the film yet
            let get = Btn::new(tr("Download now"));
            let bw = c.btn_w(&get);
            let words = tr("The film shows here once FFmpeg is there (about 120 MB).");
            let h = c.text_height(words, w - bw - 12.0, Font::Small).max(parts::BTN_H);
            c.text_block(words, rect(x, y, w - bw - 12.0, h), Font::Small, t.t2);
            self.button(c, rect(x + w - bw, y, bw, parts::BTN_H), &get, false, Hit::Action("install"));
            return y + h + 14.0;
        }
        if self.preview.as_ref().is_none_or(|p| p.src != film) {
            self.begin_preview(film);
        }
        self.read_sides();
        let several = self.items.iter().filter(|i| i.state == State::Ready && matches!(media(&i.src), Media::Video | Media::Other)).count() > 1;
        let (start, end) = (self.set.opts.trim_start, self.set.opts.trim_end);
        let wic = self.wic.clone();
        let (hot, held) = (matches!(self.hover, Some(Hit::Cut | Hit::Slide(_))), self.grip);
        let Some(p) = self.preview.as_mut().filter(|p| !p.nothing) else { return y };
        let mut y = y;
        if several {
            // the same times for all of them: which one is seen
            let name = p.src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            c.text(&name, rect(x, y, w, 18.0), Font::Small, t.t2, Align::Left);
            y += 24.0;
        }
        // where the cut starts, where it ends: over the time of each
        let half = (w - 10.0) / 2.0;
        let ph = (half * 9.0 / 16.0).round();
        for (n, side) in p.sides.iter().enumerate() {
            let q = rect(x + n as f32 * (half + 10.0), y, half, ph);
            c.fill(q, t.fill);
            if let Some(pic) = &side.pic {
                let k = (q.w / pic.size.0 as f32).min(q.h / pic.size.1 as f32);
                pic.draw(c, &wic, q.centered(pic.size.0 as f32 * k, pic.size.1 as f32 * k));
            }
        }
        y += ph + 6.0;
        // the whole film, what is left out in the shade
        let line = rect(x + HANDLE, y + WAY_H, w - 2.0 * HANDLE, LINE_H);
        p.at = (line.x, line.w);
        let cw = line.w / CELLS as f32;
        c.fill(line, t.fill);
        for (i, pic) in p.line.iter().enumerate() {
            if let Some(pic) = pic {
                pic.draw(c, &wic, rect(line.x + i as f32 * cw, line.y, cw, line.h));
            }
        }
        let Some(long) = p.info.as_ref().map(|i| i.duration) else { return line.bottom() + WAY_H + 8.0 };
        let (fa, fb) = p.span(start, end);
        let (a, b) = (line.x + line.w * fa, line.x + line.w * fb);
        let shade = t.bg2.fade(0.78);
        c.fill(rect(line.x, line.y, a - line.x, line.h), shade);
        c.fill(rect(b, line.y, line.right() - b, line.h), shade);
        let ink = if hot || held.is_some() { t.accent.mix(t.t1, 0.12) } else { t.accent };
        c.fill(rect(a, line.y, b - a, 2.0), ink);
        c.fill(rect(a, line.bottom() - 2.0, b - a, 2.0), ink);
        for hx in [a - HANDLE, b] {
            c.fill_round(rect(hx, line.y, HANDLE, line.h), 3.0, ink);
            c.fill_round(rect(hx + 4.0, line.y + line.h / 2.0 - 7.0, 2.0, 14.0), 1.0, parts::ink_on(ink));
        }
        self.hits.add(rect(x, line.y, w, line.h), Hit::Cut);
        for (at_end, f, wy) in [(false, fa, y), (true, fb, line.bottom())] {
            // (with the keyboard, each handle has its own way)
            let (hit, r) = (Hit::Slide(at_end), rect(line.x, wy, line.w, WAY_H));
            let name = tr(if at_end { "End" } else { "Start" });
            c.note_slider(r, name, &clock(f as f64 * long, true), f, self.st(&hit), &hit);
            self.hits.add(r, hit);
        }
        line.bottom() + WAY_H + 8.0
    }

    /// A press on the line of pictures: a handle is taken, the edit box gives way.
    pub fn take_handle(&mut self, p: Pt, hit: &Hit) {
        let Some(v) = self.preview.as_ref().filter(|v| v.info.is_some()) else { return };
        let (fa, fb) = v.span(self.set.opts.trim_start, self.set.opts.trim_end);
        let grip = match hit {
            Hit::Slide(end) => Grip { end: *end, off: 0.0 },
            _ => taken(p.x, v.at.0 + v.at.1 * fa, v.at.0 + v.at.1 * fb),
        };
        self.edit_for = None;
        self.grip = Some(grip);
        if grip.off == 0.0 {
            self.move_handle(p.x);
        }
    }

    /// The handle held follows the mouse: the times are written in their fields.
    pub fn move_handle(&mut self, x: f32) {
        let Some(g) = self.grip else { return };
        let Some((v, long)) = self.preview.as_ref().and_then(|v| Some((v, v.info.as_ref()?.duration))) else { return };
        let t = ((x - g.off - v.at.0) / v.at.1.max(1.0)).clamp(0.0, 1.0) as f64 * long;
        let o = &self.set.opts;
        let (start, end) = moved((o.trim_start, o.trim_end), long, g.end, t);
        if g.end {
            self.trim_text.1 = if end > 0.0 { clock(end, true) } else { String::new() };
        } else {
            self.trim_text.0 = clock(start, true);
        }
        self.sync_trim();
    }

    /// Only "Trim" shows a film.
    pub fn keep_preview(&mut self) {
        if self.set.preset != Preset::Trim {
            self.end_preview();
        }
    }

    #[cfg(feature = "test-hook")]
    pub fn preview_state(&self) -> serde_json::Value {
        let Some(p) = &self.preview else { return serde_json::Value::Null };
        // (the colour in the middle of each picture, blue green red)
        let mid = |p: &Option<Pic>| {
            p.as_ref().map(|p| {
                let at = ((p.size.1 / 2 * p.size.0 + p.size.0 / 2) * 4) as usize;
                p.px[at..at + 3].to_vec()
            })
        };
        serde_json::json!({
            "film": p.src, "nothing": p.nothing, "long": p.info.as_ref().map(|i| i.duration), "at": [p.at.0, p.at.1], "reading": p.reading,
            "line": p.line.iter().map(mid).collect::<Vec<_>>(), "sides": p.sides.iter().map(|s| mid(&s.pic)).collect::<Vec<_>>(),
            "of": p.sides.iter().map(|s| s.of.map(|o| o.0)).collect::<Vec<_>>(), "held": self.grip.map(|g| g.end),
        })
    }
}

impl Preview {
    /// Where the two handles are along the line, 0 to 1.
    fn span(&self, start: f64, end: f64) -> (f32, f32) {
        let long = self.info.as_ref().map_or(1.0, |i| i.duration.max(LEAST));
        let a = (start / long).clamp(0.0, 1.0) as f32;
        let b = if end > 0.0 { (end / long).clamp(0.0, 1.0) as f32 } else { 1.0 };
        (a, b.max(a))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_handles_of_a_cut() {
        // whatever way it is pushed, there is always something left to keep
        assert_eq!(moved((0.0, 0.0), 10.0, false, 3.13), (3.1, 0.0));
        assert_eq!(moved((3.0, 5.0), 10.0, false, 7.0), (4.9, 5.0));
        assert_eq!(moved((3.0, 5.0), 10.0, true, 1.0), (3.0, 3.1));
        assert_eq!(moved((0.0, 0.0), 10.0, false, 10.0), (9.9, 0.0));
        // at the right edge: "The end", which is not a time
        assert_eq!(moved((3.0, 5.0), 10.02, true, 10.02), (3.0, 0.0));
        // times left from a longer film, or an end before the start
        assert_eq!(moved((3.0, 60.0), 10.0, false, 20.0), (9.9, 60.0));
        assert_eq!(moved((5.0, 2.0), 10.0, false, 6.0), (1.9, 2.0));
        assert_eq!(moved((0.0, 0.0), 0.2, false, 0.2), (0.1, 0.0));
    }

    #[test]
    fn the_pictures_of_a_cut() {
        let info = Info { duration: 10.0, fps: 25.0, ..Info::default() };
        // the last picture kept is the one before the end
        assert_eq!(shown(&info, 2.0, 5.0), (2.0, 4.96));
        assert_eq!(shown(&info, 0.0, 0.0), (0.0, 9.96));
        assert_eq!(shown(&info, 60.0, 70.0), (9.96, 9.96));
        assert_eq!(shown(&info, 5.0, 2.0), (5.0, 5.0));
        // a sound that goes on after the pictures
        assert_eq!(shown(&Info { pictures: 6.0, ..info.clone() }, 1.0, 8.0), (1.0, 5.96));
        assert_eq!(shown(&Info { duration: 0.01, ..info }, 0.0, 0.0), (0.0, 0.0));
    }

    #[test]
    fn the_handle_under_the_mouse() {
        let got = |x| {
            let g = taken(x, 100.0, 200.0);
            (g.end, g.off)
        };
        // on a handle (drawn outside the kept part): held where it was taken
        assert_eq!((got(95.0), got(206.0)), ((false, -5.0), (true, 6.0)));
        // elsewhere the nearest comes
        assert_eq!((got(40.0), got(120.0), got(180.0), got(290.0)), ((false, 0.0), (false, 0.0), (true, 0.0), (true, 0.0)));
        // the two against each other: each can still be taken
        assert!(!taken(95.0, 100.0, 100.0).end && taken(105.0, 100.0, 100.0).end);
    }
}
