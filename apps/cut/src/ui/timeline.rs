//! The timeline: its tool row, the ruler, the tracks and their clips (filmstrips, sound outlines, texts,
//! transitions), the playhead; and everything the mouse does in the window after a press — scrub, move and trim
//! clips (with snapping), drop media from the bin, drag sliders and the handles of the preview.

use super::{App, Dialog, Drag, ExportState, Handle, Hit, Tab, draw, draw::ic, panels::thumb_key, props, text_presets, track_label};
use crate::{
    i18n::tr,
    model::{self, Id, MediaKind, TrackKind, snap},
};
use plume_ui::{Align, Btn, Canvas, Color, Cx, Font, Mods, Pt, Rect, Role, St, icons, icons::Icon, parts::BTN_H, rect};

pub const HEAD_W: f32 = 140.0;
const TOOL_H: f32 = 44.0;
const RULER_H: f32 = 26.0;
const ZOOM_MIN: f32 = 0.02;
const ZOOM_MAX: f32 = 40.0;

/// Where a clip at `cr` on a track of `kind` draws the outline of its media's sound: the band, the height of its
/// middle line and how far a full peak reaches from it. None: no sound to show.
pub fn wave_band(kind: TrackKind, m: &model::Media, cr: Rect) -> Option<(Rect, f32, f32)> {
    if !m.has_audio {
        return None;
    }
    if kind.sound() || !m.visual() {
        return Some((cr, cr.y + cr.h * 0.6, cr.h * 0.35));
    }
    // a picture's clip: a strip at the bottom, under its filmstrip
    let h = wave_h(m).min(cr.h - 18.0).max(0.0);
    (h > 0.0).then(|| (rect(cr.x, cr.bottom() - h, cr.w, h), cr.bottom() - h / 2.0, h * 0.42))
}

/// The band of a clip's name, at its top, in the colour of its track: the name is never over a picture.
const NAME_H: f32 = 17.0;

/// The strip of a picture's sound, under its filmstrip.
fn wave_h(m: &model::Media) -> f32 {
    if m.has_audio { 12.0 } else { 0.0 }
}

pub fn row_h(k: TrackKind) -> f32 {
    match k {
        TrackKind::Video => 70.0,
        TrackKind::Overlay => 52.0,
        TrackKind::Text => 34.0,
        TrackKind::Audio | TrackKind::Music => 42.0,
    }
}

impl App {
    pub fn kind_color(&self, k: TrackKind) -> Color {
        let p = &self.pal;
        match k {
            TrackKind::Video => p.accent,
            TrackKind::Overlay => p.accent.mix(p.orange, 0.5),
            TrackKind::Text => p.orange,
            TrackKind::Audio => p.green,
            TrackKind::Music => p.green.mix(p.accent, 0.35),
        }
    }

    pub fn frame_at(&self, x: f32) -> i64 {
        ((x - self.tl_x0 + self.tl_scroll) / self.zoom).round().max(0.0) as i64
    }

    pub fn x_of(&self, f: i64) -> f32 {
        self.tl_x0 + f as f32 * self.zoom - self.tl_scroll
    }

    /// The row (index in `tl_rows`) under a height; above the first: the first, below the last: the last.
    fn row_at(&self, y: f32) -> Option<usize> {
        if self.tl_rows.is_empty() {
            return None;
        }
        let i = self.tl_rows.iter().position(|(_, ry, rh)| y >= *ry && y < ry + rh);
        Some(i.unwrap_or(if y < self.tl_rows[0].1 { 0 } else { self.tl_rows.len() - 1 }))
    }

    pub fn paint_timeline(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        self.tl_rect = r;
        for id in std::mem::take(&mut self.redrawn) {
            for i in 0..super::STRIP {
                c.forget_image(thumb_key(self.generation, id, i));
            }
        }
        c.card(r);
        let inner = r.inset_xy(12.0, 8.0);
        // ── tools ──
        let ty = inner.y + 4.0;
        let mut x = inner.x;
        let has_sel = !self.selected.is_empty();
        let tools: [(&Icon, String, &'static str, bool); 6] = [
            (&ic::SCISSORS, format!("{} (S)", tr("Split at the playhead")), "split", self.project.duration() > 0),
            (&icons::TRASH, format!("{} (Del)", tr("Delete")), "delete", has_sel),
            (&ic::RIPPLE, format!("{} (Shift+Del)", tr("Delete and close the gap")), "ripple", has_sel),
            (&ic::TEXT, format!("{} (T)", tr("Add a text")), "text", true),
            (
                if self.voice.is_some() { &ic::STOP } else { &ic::MIC },
                format!("{} (R)", if self.voice.is_some() { tr("Stop recording") } else { tr("Record a voice at the playhead") }),
                "voice",
                true,
            ),
            (&ic::MAGNET, format!("{} (N)", tr("Snapping on or off")), "snap", true),
        ];
        for (i, (icon, name, tool, enabled)) in tools.into_iter().enumerate() {
            if i == 3 {
                c.vline(x + 4.0, ty + 7.0, 18.0, p.line);
                x += 12.0;
            }
            let hit = Hit::Tool(tool);
            let st = self.st(&hit).off(!enabled).on(tool == "snap" && self.set.snap);
            self.tool(c, (x, ty), icon, &name, hit, st);
            x += BTN_H + 4.0;
            if let Some(v) = self.voice.as_ref().filter(|_| tool == "voice") {
                // how long, and how loud the microphone hears
                let (secs, level) = (v.seconds(), v.rec.level());
                let q = rect(x, ty, 104.0, BTN_H);
                c.fill_round(q, BTN_H / 2.0, p.red.fade(0.14));
                c.fill_round(rect(q.x + 12.0, q.y + (q.h - 8.0) / 2.0, 8.0, 8.0), 4.0, p.red);
                c.text(&model::length(secs), rect(q.x + 27.0, q.y - 3.0, q.w - 34.0, q.h), Font::SmallBold, p.t1, Align::Left);
                let bar = rect(q.x + 27.0, q.bottom() - 9.0, q.w - 41.0, 3.0);
                c.fill_round(bar, 1.5, p.fill);
                c.fill_round(rect(bar.x, bar.y, bar.w * level.sqrt().clamp(0.0, 1.0), bar.h), 1.5, p.red);
                x += q.w + 6.0;
            }
        }
        c.vline(x + 4.0, ty + 7.0, 18.0, p.line);
        x += 14.0;
        // the menu of tracks: add a video, text or sound track
        let b = Btn::new(tr("Add a track")).icon(&icons::PLUS);
        let bw = c.btn_w(&b);
        self.button(c, rect(x, ty, bw, BTN_H), &b, Hit::TrackMenu(None), true);
        // zoom on the right
        let mut zx = inner.right() - BTN_H;
        self.tool(c, (zx, ty), &ic::FIT, &format!("{} (Z)", tr("Show the whole timeline")), Hit::Tool("fit"), self.st(&Hit::Tool("fit")));
        zx -= BTN_H + 4.0;
        let names = [format!("{} (+)", tr("Zoom the timeline")), format!("{} (−)", tr("Zoom the timeline"))];
        self.tool(c, (zx, ty), &ic::ZOOM_IN, &names[0], Hit::Tool("zoom_in"), self.st(&Hit::Tool("zoom_in")));
        let bar = rect(zx - 136.0, ty, 132.0, BTN_H);
        let k = ((self.zoom / ZOOM_MIN).ln() / (ZOOM_MAX / ZOOM_MIN).ln()).clamp(0.0, 1.0);
        let mut st = self.st(&Hit::ZoomBar);
        st.down |= matches!(self.drag, Drag::ZoomBar { .. });
        c.slider(bar, tr("Zoom the timeline"), &format!("{:.0} %", k * 100.0), k, st, &Hit::ZoomBar);
        self.hits.add(bar, Hit::ZoomBar);
        self.tool(c, (bar.x - BTN_H - 4.0, ty), &ic::ZOOM_OUT, &names[1], Hit::Tool("zoom_out"), self.st(&Hit::Tool("zoom_out")));
        // ── ruler and tracks ──
        let area = rect(inner.x, inner.y + TOOL_H, inner.w, inner.h - TOOL_H);
        let lanes_x = area.x + HEAD_W;
        let lanes_w = area.w - HEAD_W;
        self.tl_x0 = lanes_x + 4.0;
        let ruler = rect(lanes_x, area.y, lanes_w, RULER_H);
        let rows_area = rect(area.x, area.y + RULER_H + 4.0, area.w, area.h - RULER_H - 4.0);
        let total_h: f32 = self.project.tracks.iter().map(|t| row_h(t.kind) + 6.0).sum();
        self.tl_rows_h = rows_area.h;
        self.tl_vscroll = self.tl_vscroll.clamp(0.0, (total_h - rows_area.h).max(0.0));
        if matches!(self.drag, Drag::None) {
            // the playhead that plays out of sight is followed (not when the person looks elsewhere)
            let seen = |x: f32| (0.0..=area.right() - self.tl_x0).contains(&(x - self.tl_x0));
            if self.playing() && seen(self.x_of(self.head_drawn)) && !seen(self.x_of(self.playhead)) {
                self.show_playhead();
            }
            self.tl_scroll = self.tl_scroll.min(self.scroll_end());
        }
        self.head_drawn = self.playhead;
        self.paint_ruler(c, ruler);
        self.hits.add(rows_area, Hit::TrackArea);
        c.clip(rows_area);
        let mut y = rows_area.y - self.tl_vscroll;
        self.tl_rows.clear();
        // (`tr` is a track below)
        let on_words = (tr("Sound on"), tr("Sound off"), tr("Show the pictures"), tr("Hide the pictures"));
        let empty = self.project.tracks.iter().all(|t| t.clips.is_empty());
        for t in 0..self.project.tracks.len() {
            let tr = self.project.tracks[t].clone();
            let h = row_h(tr.kind);
            self.tl_rows.push((t, y, h));
            // header
            let head = rect(area.x, y, HEAD_W - 8.0, h);
            c.fill_round(head, 10.0, p.fill.fade(0.6));
            let kc = self.kind_color(tr.kind);
            c.fill_round(rect(head.x + 8.0, head.y + (h - 20.0) / 2.0, 4.0, 20.0), 2.0, kc);
            // its name opens the menu of tracks (add one, remove this one)
            let name = rect(head.x + 4.0, head.y + 3.0, head.w - 66.0, h - 6.0);
            let menu = Hit::TrackMenu(Some(tr.id));
            if self.hovered(&menu) || matches!(self.menu, Some(super::Menu::Track(Some(id), _)) if id == tr.id) {
                c.fill_round(name, 8.0, p.fill);
            }
            let seen = name.intersect(&rows_area);
            c.note(name, Role::Button, track_label(tr.kind), self.st(&menu), &menu);
            if !seen.is_empty() {
                self.hits.add(seen, menu);
            }
            c.text(
                track_label(tr.kind),
                rect(head.x + 18.0, head.y, head.w - 80.0, h),
                Font::SmallBold,
                if tr.hidden || tr.muted { p.t3 } else { p.t1 },
                Align::Left,
            );
            let mut bx = head.right() - 31.0;
            let round = |bx: f32| rect(bx, head.y + (h - 28.0) / 2.0, 28.0, 28.0);
            if tr.kind != TrackKind::Text {
                let (icon, hit) = (if tr.muted { &ic::MUTE } else { &ic::SPEAKER }, Hit::TrackMute(t));
                c.btn(round(bx), &Btn::round(icon, if tr.muted { on_words.0 } else { on_words.1 }), self.st(&hit).on(tr.muted), &hit);
                self.hits.add(round(bx).intersect(&rows_area), hit);
                bx -= 28.0;
            }
            if tr.kind.visual() {
                let (icon, hit) = (if tr.hidden { &ic::EYE_OFF } else { &ic::EYE }, Hit::TrackHide(t));
                c.btn(round(bx), &Btn::round(icon, if tr.hidden { on_words.2 } else { on_words.3 }), self.st(&hit).on(tr.hidden), &hit);
                self.hits.add(round(bx).intersect(&rows_area), hit);
            }
            // lane
            let lane = rect(lanes_x, y, lanes_w, h);
            c.fill_round(lane, 10.0, p.fill.fade(if empty { 0.2 } else { 0.35 }));
            c.clip(lane);
            // what is out of the lane, or of the rows shown, cannot be clicked
            let sight = lane.intersect(&rows_area);
            for (i, clip) in tr.clips.iter().enumerate() {
                let x0 = self.x_of(clip.start);
                let x1 = self.x_of(clip.end());
                if x1 < lane.x || x0 > lane.right() {
                    continue;
                }
                let cr = rect(x0 + 1.0, y + 3.0, (x1 - x0 - 2.0).max(3.0), h - 6.0);
                let hit = Hit::Clip(clip.id);
                let st = St { on: self.selected.contains(&clip.id), ..self.st(&hit) };
                c.note(cr.intersect(&lane), Role::Item, &self.clip_name(clip), st, &hit);
                self.paint_clip(c, cr, clip, tr.kind, tr.muted || tr.hidden, tr.muted);
                self.hit_in(sight, cr, hit);
                if cr.w > 18.0 {
                    self.hit_in(sight, rect(cr.x - 2.0, cr.y, 8.0, cr.h), Hit::TrimL(clip.id));
                    self.hit_in(sight, rect(cr.right() - 6.0, cr.y, 8.0, cr.h), Hit::TrimR(clip.id));
                }
                if clip.trans.is_some() && i > 0 {
                    let mark = rect(x0 - 9.0, y + h / 2.0 - 9.0, 18.0, 18.0);
                    c.fill_round(mark, 6.0, p.solid2);
                    c.stroke_round(mark, 6.0, kc, 1.5);
                    c.icon(&ic::TRANSITION, mark.centered(12.0, 12.0), p.t1);
                    self.hit_in(sight, mark, Hit::TransMark(clip.id));
                }
            }
            c.unclip();
            y += h + 6.0;
        }
        // the bin's media on its way
        if let Drag::FromBin { media, on: true, .. } = self.drag
            && rows_area.contains(self.mouse)
            && let Some(m) = self.project.media(media).cloned()
            && let Some((t, ry, rh)) = self.drop_target(&m, self.mouse)
        {
            let at = self.drop_frame(&m, self.mouse.x);
            let len = self.project.natural_len(&m);
            let g = rect(self.x_of(at), ry + 3.0, len as f32 * self.zoom, rh - 6.0);
            let kc = self.kind_color(self.project.tracks[t].kind);
            c.fill_round(g, 8.0, kc.fade(0.35));
            c.stroke_round(g, 8.0, kc, 1.5);
        }
        c.unclip();
        // playhead and snap line, with their times while something moves
        let px = self.x_of(self.playhead);
        let bottom = area.bottom();
        if px >= lanes_x - 1.0 && px <= lanes_x + lanes_w {
            c.fill(rect(px - 0.75, ruler.y + 14.0, 1.5, bottom - ruler.y - 14.0), p.accent);
            c.fill_round(rect(px - 5.0, ruler.y + 4.0, 10.0, 14.0), 4.0, p.accent);
            if matches!(self.drag, Drag::Scrub) {
                self.time_pill(c, px, ruler, self.playhead, p.accent);
            }
        }
        if let Some(s) = self.snap_line {
            let sx = self.x_of(s);
            c.fill(rect(sx - 0.75, ruler.y + 14.0, 1.5, bottom - ruler.y - 14.0), p.orange);
            self.time_pill(c, sx, ruler, s, p.orange);
        }
        // the new length beside the edge being dragged
        if let Drag::TrimL { id, before, .. } | Drag::TrimR { id, before, .. } = &self.drag
            && let (Some(now), Some(old)) = (self.project.clip(*id), before.clip(*id))
        {
            let fps = self.project.fps();
            let words = format!("{}  ({:+.1} s)", model::length(now.len as f64 / fps), (now.len - old.len) as f64 / fps);
            let w = c.text_width(&words, Font::SmallBold).ceil() + 18.0;
            let q = rect((self.mouse.x + 14.0).min(r.right() - w - 8.0), (self.mouse.y - 34.0).max(ruler.bottom()), w, 24.0);
            c.fill_round(q, 12.0, p.solid2);
            c.stroke_round(q, 12.0, p.ring, 1.0);
            c.text(&words, q, Font::SmallBold, p.t1, Align::Center);
        }
        if empty && !matches!(self.drag, Drag::FromBin { on: true, .. }) {
            // nothing yet: what to do, on the main track
            let main = self.tl_rows.iter().find(|(t, _, _)| self.project.tracks[*t].kind == TrackKind::Video).map_or(rows_area.y, |r| r.1 + r.2 / 2.0);
            let words = tr("Drag media here, or click + on a clip of the bin");
            let b = Btn::new(tr("Import")).icon(&ic::IMPORT);
            let bw = c.btn_w(&b);
            let tw = c.text_width(words, Font::Body).ceil() + 2.0;
            let x = lanes_x + (lanes_w - tw - bw - 14.0) / 2.0;
            c.text(words, rect(x, main - 16.0, tw, 32.0), Font::Body, p.t2, Align::Left);
            self.button(c, rect(x + tw + 14.0, main - 16.0, bw, BTN_H), &b, Hit::Action("import"), true);
        }
    }

    /// `r` can be clicked where it is inside `sight`.
    fn hit_in(&mut self, sight: Rect, r: Rect, hit: Hit) {
        let r = r.intersect(&sight);
        if !r.is_empty() {
            self.hits.add(r, hit);
        }
    }

    /// A time in a pill on the ruler, over `x`.
    fn time_pill(&self, c: &mut Canvas, x: f32, ruler: Rect, frame: i64, col: Color) {
        let words = &model::timecode(frame, self.project.fps)[3..];
        let w = c.text_width(words, Font::SmallBold).ceil() + 16.0;
        let q = rect((x - w / 2.0).clamp(ruler.x, (ruler.right() - w).max(ruler.x)), ruler.y - 1.0, w, 20.0);
        c.fill_round(q, 10.0, col);
        c.text(words, q, Font::SmallBold, plume_ui::parts::ink_on(col), Align::Center);
    }

    fn paint_ruler(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        let fps = self.project.fps.max(1) as i64;
        let steps_s = [0.0, 0.0, 0.0, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0];
        let mut step = fps * 3600;
        for (i, s) in steps_s.iter().enumerate() {
            let f = match i {
                0 => 1,
                1 => 5,
                2 => 10,
                _ => (*s * fps as f64).round() as i64,
            };
            if f as f32 * self.zoom >= 90.0 {
                step = f.max(1);
                break;
            }
        }
        let first = self.frame_at(r.x) / step * step;
        let mut f = first;
        c.clip(r);
        while self.x_of(f) < r.right() {
            let x = self.x_of(f);
            c.vline(x, r.y + 12.0, r.h - 12.0, p.t4);
            for k in 1..5 {
                let xm = self.x_of(f) + k as f32 * step as f32 * self.zoom / 5.0;
                c.vline(xm, r.y + 19.0, r.h - 19.0, p.t4.fade(0.6));
            }
            let s = f / fps;
            let label = if step < fps { format!("{}:{:02}:{:02}", s / 60, s % 60, f % fps) } else { format!("{}:{:02}", s / 60, s % 60) };
            c.text(&label, rect(x + 4.0, r.y, 80.0, 16.0), Font::Small, p.t3, Align::Left);
            f += step;
        }
        c.unclip();
        self.hits.add(r, Hit::Ruler);
    }

    /// What a clip is called: its text, or its file.
    fn clip_name(&self, clip: &model::Clip) -> String {
        match &clip.text {
            Some(st) => st.text.lines().next().unwrap_or("").to_string(),
            None => self.project.media_of(clip).map(model::Media::name).unwrap_or_default(),
        }
    }

    /// `off`: its track hidden or silent; `muted`: its sound off.
    fn paint_clip(&mut self, c: &mut Canvas, cr: Rect, clip: &model::Clip, kind: TrackKind, off: bool, muted: bool) {
        let p = self.pal.clone();
        let kc = self.kind_color(kind);
        let selected = self.selected.contains(&clip.id);
        let base = kc
            .fade(if off {
                0.15
            } else if selected {
                0.5
            } else {
                0.34
            })
            .over(p.card.over(p.bg));
        let whole = cr;
        c.fill_round(cr, 8.0, base);
        c.clip(cr.inset(1.0));
        let fps = self.project.fps();
        let media = self.project.media_of(clip).cloned();
        let name = self.clip_name(clip);
        if let Some(m) = &media {
            // filmstrip
            if m.visual()
                && let Some(strip) = self.strips.get(&m.id).cloned()
                && !strip.is_empty()
            {
                // under the band of the name
                let th = (cr.h - NAME_H - wave_h(m) - 2.0).max(8.0);
                let tw = th * 16.0 / 9.0;
                let mut x = cr.x.max(self.tl_rect.x + HEAD_W - tw);
                x = cr.x + ((x - cr.x) / tw).floor() * tw;
                let wic = self.wic.clone();
                while x < cr.right() && x < self.tl_rect.right() {
                    let mid = self.frame_at(x + tw / 2.0);
                    let idx = if m.kind == MediaKind::Image || m.duration <= 0.0 {
                        0
                    } else {
                        ((clip.src_at(mid, fps) / m.duration * strip.len() as f64).floor().max(0.0) as usize).min(strip.len() - 1)
                    };
                    let f = strip[idx].clone();
                    c.image(thumb_key(self.generation, m.id, idx), rect(x, cr.y + NAME_H, tw, th), if off { 0.35 } else { 0.85 }, || {
                        draw::wic_source(&wic, &f)
                    });
                    x += tw;
                }
            }
            // sound outline (a picture's clip: on a dark strip under its filmstrip, in the colour of sounds)
            if let Some((band, mid, amp)) = wave_band(kind, m, cr)
                && let Some(wave) = self.waves.get(&m.id)
                && !wave.is_empty()
            {
                let ink = if kind.sound() { kc } else { self.kind_color(TrackKind::Audio) };
                let amp = amp * clip.volume.min(2.0) as f32;
                let room = (mid - band.y).min(band.bottom() - mid);
                let mut x = cr.x.max(self.tl_rect.x);
                let mut bars = vec![];
                while x < cr.right().min(self.tl_rect.right()) {
                    // (the loudest of what the bar stands for: zoomed out, that is many)
                    let i = |x: f32| (clip.src_at(self.frame_at(x), fps).max(0.0) * crate::quiet::RATE as f64).floor() as usize;
                    let (a, b) = (i(x).min(wave.len()), i(x + 3.0).min(wave.len()));
                    let v = wave[a..b.max((a + 1).min(wave.len()))].iter().copied().fold(0.0, f32::max);
                    let hh = (v * amp).clamp(0.5, room.max(0.5));
                    bars.push(rect(x, mid - hh, 1.5, hh * 2.0));
                    x += 3.0;
                }
                draw::bars(c, &bars, ink.fade(if off || muted { 0.4 } else { 0.9 }));
            }
        }
        // the name (it stays in sight while the start of a long clip is out of it)
        let cr = {
            let x = cr.x.max(self.tl_x0 - 4.0).min((cr.right() - 60.0).max(cr.x));
            rect(x, cr.y, cr.right() - x, cr.h)
        };
        if cr.w > 30.0 {
            let ink = if off { p.t3 } else { p.t1 };
            let mut label = name;
            if (clip.speed - 1.0).abs() > 1e-3 {
                label = format!("{:.2}×  {label}", clip.speed);
            }
            if clip.text.is_some() {
                let r2 = rect(cr.x + 8.0, cr.y, cr.w - 12.0, cr.h);
                c.icon(&ic::TEXT, rect(r2.x, r2.y + (r2.h - 12.0) / 2.0, 12.0, 12.0), ink);
                c.text(&label, rect(r2.x + 18.0, r2.y, r2.w - 18.0, r2.h), Font::SmallBold, ink, Align::Left);
            } else {
                c.text(&label, rect(cr.x + 8.0, cr.y, cr.w - 12.0, 18.0), Font::SmallBold, ink, Align::Left);
            }
        }
        c.unclip();
        let cr = whole;
        if selected {
            c.stroke_round(cr.inset(-1.0), 9.0, p.t1, 2.5);
            // trim grips
            if cr.w > 18.0 {
                c.fill_round(rect(cr.x + 2.0, cr.y + cr.h / 2.0 - 8.0, 3.0, 16.0), 1.5, p.t1);
                c.fill_round(rect(cr.right() - 5.0, cr.y + cr.h / 2.0 - 8.0, 3.0, 16.0), 1.5, p.t1);
            }
        } else if self.hovered(&Hit::Clip(clip.id)) {
            c.stroke_round(cr, 8.0, kc, 1.5);
        }
    }

    // ───────────────────────── dropping media ─────────────────────────

    /// The track a media would land on at `p`: the row under the mouse when it takes it, else its home track.
    fn drop_target(&self, m: &model::Media, p: Pt) -> Option<(usize, f32, f32)> {
        let row = self.row_at(p.y)?;
        let (t, y, h) = self.tl_rows[row];
        if self.project.tracks[t].kind.accepts(Some(m.kind)) {
            return Some((t, y, h));
        }
        let home = self.project.home_track(m.kind)?;
        self.tl_rows.iter().find(|r| r.0 == home).copied()
    }

    fn drop_frame(&self, m: &model::Media, x: f32) -> i64 {
        let f = self.frame_at(x);
        if !self.set.snap {
            return f;
        }
        let len = self.project.natural_len(m);
        let pts = self.project.snap_points(&[], self.playhead);
        let thr = (10.0 / self.zoom).ceil() as i64;
        match (snap(f, &pts, thr), snap(f + len, &pts, thr)) {
            (Some(a), _) => a,
            (None, Some(b)) => b - len,
            _ => f,
        }
    }

    // ───────────────────────── the mouse ─────────────────────────

    /// The right button on the timeline: the menu of the clip under it (selected first), or of the empty place.
    pub fn clip_menu(&mut self, p: Pt) {
        if self.dialog.is_some() || self.edit_for.is_some() {
            return;
        }
        match self.hits.at(p).cloned() {
            Some(Hit::Media(id) | Hit::MediaAdd(id) | Hit::MediaMusic(id) | Hit::MediaFind(id)) => {
                self.media_sel = Some(id);
                self.menu = Some(super::Menu::Media(id, p));
                return;
            }
            Some(Hit::Clip(id) | Hit::TrimL(id) | Hit::TrimR(id)) if !self.selected.contains(&id) => self.selected = vec![id],
            Some(Hit::Clip(_) | Hit::TrimL(_) | Hit::TrimR(_)) => {}
            Some(Hit::TrackArea) => self.selected.clear(),
            _ => return,
        }
        self.menu = Some(super::Menu::Clip(p));
    }

    pub fn press(&mut self, h: Hit, p: Pt, clicks: u8, mods: Mods, cx: &mut Cx) {
        if self.edit_for.is_some() && !matches!(h, Hit::Field(_)) {
            self.end_edit(true);
        }
        match h {
            Hit::Ruler | Hit::TrackArea => {
                if matches!(h, Hit::TrackArea) && !mods.ctrl {
                    self.selected.clear();
                }
                self.drag = Drag::Scrub;
                let f = self.frame_at(p.x);
                self.seek_scrub(f, cx);
            }
            Hit::Clip(id) => {
                if mods.ctrl {
                    if let Some(i) = self.selected.iter().position(|s| *s == id) {
                        self.selected.remove(i);
                        return;
                    }
                    self.selected.push(id);
                } else if !self.selected.contains(&id) {
                    self.selected = vec![id];
                }
                if clicks == 2 && self.project.clip(id).is_some_and(|c| c.text.is_some()) {
                    self.selected = vec![id];
                    self.tab = Tab::Text;
                    self.edit_for = Some("text");
                    self.edit_shown = None;
                    return;
                }
                let grab = self.frame_at(p.x);
                let grab_track = self.row_at(p.y).unwrap_or(0);
                let ids = self.selected.clone();
                self.drag = Drag::Move { ids, grab, grab_track, before: Box::new(self.project.clone()), moved: false, start: p };
            }
            Hit::TrimL(id) | Hit::TrimR(id) => {
                self.selected = vec![id];
                let before = Box::new(self.project.clone());
                self.trim_left = matches!(h, Hit::TrimL(_));
                // (the edge keeps its distance to the mouse, which is rarely right on it)
                let edge = before.clip(id).map_or(0, |c| if self.trim_left { c.start } else { c.end() });
                let off = edge - self.frame_at(p.x);
                self.drag = if self.trim_left { Drag::TrimL { id, off, start: p, before } } else { Drag::TrimR { id, off, start: p, before } };
            }
            Hit::TransMark(id) => {
                self.selected = vec![id];
                self.tab = if self.project.clip(id).is_some_and(|c| c.text.is_some()) { Tab::Motion } else { Tab::Picture };
            }
            Hit::Media(id) => {
                self.media_sel = Some(id);
                self.drag = Drag::FromBin { media: id, start: p, on: false };
            }
            Hit::Slider(prop) => {
                let Some(id) = self.selected.first().copied() else { return };
                let Some(track) = self.slider_rects.get(&prop).copied() else { return };
                let before = Box::new(self.project.clone());
                if clicks == 2 {
                    let def = prop.range().2;
                    self.edit(|pr| props::set(pr, id, prop, def));
                    return;
                }
                self.drag = Drag::Slider { prop, track, before };
                self.drag_to(p, mods, cx);
            }
            Hit::Handle(handle) => {
                let Some(clip) = self.sel().cloned() else { return };
                self.drag = Drag::Handle { handle, id: clip.id, start: p, orig: Box::new(clip), before: Box::new(self.project.clone()) };
            }
            Hit::PreviewArea => {
                // a click on a picture of the preview selects its clip
                if let Some(id) = self.clip_at_preview(p) {
                    self.selected = vec![id];
                    if let Some(clip) = self.sel().cloned() {
                        self.drag = Drag::Handle { handle: Handle::Body, id, start: p, orig: Box::new(clip), before: Box::new(self.project.clone()) };
                    }
                } else {
                    self.selected.clear();
                }
            }
            Hit::ZoomBar => {
                let Some(r) = self.hits.rect_of(|h| *h == Hit::ZoomBar) else { return };
                self.drag = Drag::ZoomBar { track: r.inset_xy(8.0, 0.0) };
                self.drag_to(p, mods, cx);
            }
            _ => {}
        }
    }

    /// The topmost picture of the preview under `p` (by its box, not turned).
    fn clip_at_preview(&self, p: Pt) -> Option<Id> {
        let fr = self.frame_rect;
        let layers = self.project.layers(self.playhead);
        for l in layers.iter().rev() {
            let Some(clip) = self.project.clip(l.clip) else { continue };
            let q = match &clip.text {
                Some(_) => {
                    // as it was last drawn
                    let Some((_, b)) = self.text_boxes.iter().find(|(id, _)| *id == clip.id) else { continue };
                    *b
                }
                None => {
                    // (nothing is drawn of a file that is not there)
                    let Some(m) = self.project.media_of(clip).filter(|m| !m.missing) else { continue };
                    let pl = crate::render::place(clip, m.size().0 as f64, m.size().1 as f64, fr.w as f64, fr.h as f64);
                    rect(fr.x + (pl.cx - pl.w / 2.0) as f32, fr.y + (pl.cy - pl.h / 2.0) as f32, pl.w as f32, pl.h as f32)
                }
            };
            if q.contains(p) && fr.contains(p) {
                return Some(clip.id);
            }
        }
        None
    }

    /// Moves the playhead while scrubbing (the preview follows with exact frames).
    fn seek_scrub(&mut self, f: i64, cx: &mut Cx) {
        self.stop_play();
        self.playhead = f.clamp(0, self.project.duration().max(0));
        cx.repaint();
    }

    pub fn drag_to(&mut self, p: Pt, mods: Mods, cx: &mut Cx) {
        let mut drag = std::mem::replace(&mut self.drag, Drag::None);
        self.drag_step(&mut drag, p, mods, cx);
        self.drag = drag;
    }

    /// How far the timeline goes at each step while the mouse holds something past one of its ends (pixels; 0: it does not).
    fn edge(&self) -> f32 {
        let held = match self.drag {
            Drag::Scrub | Drag::TrimL { .. } | Drag::TrimR { .. } => true,
            Drag::Move { moved, .. } => moved,
            Drag::FromBin { on, .. } => on && self.tl_rect.contains(self.mouse),
            _ => false,
        };
        let (left, right) = (self.tl_x0 - 4.0, self.tl_rect.right() - 14.0);
        let past = if self.mouse.x < left { self.mouse.x - left } else { (self.mouse.x - right).max(0.0) };
        // (at the start there is nothing more; past the end, only what a clip held there makes longer)
        let more = if past < 0.0 { self.tl_scroll > 0.0 } else { self.tl_scroll < self.scroll_end() };
        if held && more && past != 0.0 { past.signum() * (3.0 + past.abs() * 0.3).min(22.0) } else { 0.0 }
    }

    /// The mouse moved with something held: the timeline goes on by itself while it stays past an end.
    pub fn edge_watch(&mut self) {
        let on = self.edge() != 0.0;
        if on != self.edge_on {
            self.edge_on = on;
            self.win.timer(super::EDGE, on.then_some(16));
        }
    }

    pub fn edge_step(&mut self, cx: &mut Cx) {
        let by = self.edge();
        if by != 0.0 {
            self.tl_scroll = (self.tl_scroll + by).clamp(0.0, self.scroll_end());
            let (p, mods) = (self.mouse, self.held);
            self.drag_to(p, mods, cx);
        }
        self.edge_watch();
    }

    /// A press that only trembles is a click: nothing moves before the mouse has gone a little way.
    fn still(&self, start: Pt, p: Pt, before: &model::Project) -> bool {
        (p.x - start.x).abs() < 3.0 && (p.y - start.y).abs() < 3.0 && self.project == *before
    }

    fn drag_step(&mut self, drag: &mut Drag, p: Pt, mods: Mods, cx: &mut Cx) {
        let thr = (8.0 / self.zoom).ceil() as i64;
        let snapping = self.set.snap && !mods.alt;
        let playhead = self.playhead;
        match drag {
            Drag::None => {}
            Drag::Scrub => {
                let f = self.frame_at(p.x.clamp(self.tl_x0, self.tl_x0 + self.lanes_w()));
                self.seek_scrub(f, cx);
            }
            Drag::Move { ids, grab, grab_track, before, moved, start } => {
                if (p.x - start.x).abs() < 3.0 && (p.y - start.y).abs() < 3.0 && !*moved {
                    return;
                }
                *moved = true;
                let mut delta = self.frame_at(p.x) - *grab;
                let row = self.row_at(p.y).unwrap_or(*grab_track);
                let shift = row as i32 - *grab_track as i32;
                self.snap_line = None;
                if snapping {
                    let clips: Vec<&model::Clip> = ids.iter().filter_map(|id| before.clip(*id)).collect();
                    let s0 = clips.iter().map(|c| c.start).min().unwrap_or(0);
                    let e0 = clips.iter().map(|c| c.end()).max().unwrap_or(0);
                    let pts = before.snap_points(ids, playhead);
                    let a = snap(s0 + delta, &pts, thr).map(|v| (v - (s0 + delta), v));
                    let b = snap(e0 + delta, &pts, thr).map(|v| (v - (e0 + delta), v));
                    let best = match (a, b) {
                        (Some(x), Some(y)) => Some(if x.0.abs() <= y.0.abs() { x } else { y }),
                        (x, y) => x.or(y),
                    };
                    if let Some((adj, at)) = best {
                        delta += adj;
                        self.snap_line = Some(at);
                    }
                }
                let mut next = (**before).clone();
                if next.move_clips(ids, delta, shift).is_ok() {
                    self.project = next;
                } else {
                    let mut flat = (**before).clone();
                    self.project = if flat.move_clips(ids, delta, 0).is_ok() { flat } else { (**before).clone() };
                }
                cx.repaint();
            }
            Drag::TrimL { id, off, start, before } | Drag::TrimR { id, off, start, before } => {
                if self.still(*start, p, before) {
                    return;
                }
                let left = self.trim_left;
                let mut f = self.frame_at(p.x) + *off;
                self.snap_line = None;
                if snapping && let Some(s) = snap(f, &before.snap_points(&[*id], playhead), thr) {
                    f = s;
                    self.snap_line = Some(s);
                }
                let mut next = (**before).clone();
                if left {
                    next.trim_start(*id, f);
                } else {
                    next.trim_end(*id, f);
                }
                self.project = next;
                cx.repaint();
            }
            Drag::FromBin { start, on, .. } => {
                if !*on && ((p.x - start.x).abs() > 4.0 || (p.y - start.y).abs() > 4.0) {
                    *on = true;
                }
                cx.repaint();
            }
            Drag::Slider { prop, track, before } => {
                let Some(id) = self.selected.first().copied() else { return };
                let (lo, hi, def) = prop.range();
                let mut v = lo + ((p.x - track.x) / track.w).clamp(0.0, 1.0) as f64 * (hi - lo);
                // a little pull towards the default value
                if (v - def).abs() < (hi - lo) * 0.015 {
                    v = def;
                }
                let mut next = (**before).clone();
                props::set(&mut next, id, *prop, v);
                self.project = next;
                cx.repaint();
            }
            Drag::Handle { handle, id, start, orig, before } => {
                if self.still(*start, p, before) {
                    return;
                }
                let fr = self.frame_rect;
                let (cx0, cy0) = (fr.x + fr.w / 2.0 + orig.x as f32 * fr.w, fr.y + fr.h / 2.0 + orig.y as f32 * fr.h);
                let mut next = (**before).clone();
                if let Some(c) = next.clip_mut(*id) {
                    match handle {
                        Handle::Body => {
                            let mut nx = orig.x + ((p.x - start.x) / fr.w) as f64;
                            let mut ny = orig.y + ((p.y - start.y) / fr.h) as f64;
                            // the centre lines hold the picture a little
                            if snapping && nx.abs() < 0.012 {
                                nx = 0.0;
                            }
                            if snapping && ny.abs() < 0.012 {
                                ny = 0.0;
                            }
                            c.x = nx.clamp(-1.0, 1.0);
                            c.y = ny.clamp(-1.0, 1.0);
                        }
                        Handle::Corner(_) => {
                            let d0 = ((start.x - cx0).powi(2) + (start.y - cy0).powi(2)).sqrt().max(1.0);
                            let d1 = ((p.x - cx0).powi(2) + (p.y - cy0).powi(2)).sqrt();
                            c.scale = (orig.scale * (d1 / d0) as f64).clamp(0.1, 4.0);
                        }
                        Handle::Rotate => {
                            let a0 = (start.y - cy0).atan2(start.x - cx0);
                            let a1 = (p.y - cy0).atan2(p.x - cx0);
                            let mut deg = orig.rotation + (a1 - a0).to_degrees() as f64;
                            deg = (deg + 180.0).rem_euclid(360.0) - 180.0;
                            if mods.shift {
                                deg = (deg / 15.0).round() * 15.0;
                            } else if snapping && (deg / 90.0 - (deg / 90.0).round()).abs() < 0.03 {
                                deg = (deg / 90.0).round() * 90.0;
                            }
                            c.rotation = deg;
                        }
                    }
                }
                self.project = next;
                cx.repaint();
            }
            Drag::ZoomBar { track } => {
                let k = ((p.x - track.x) / track.w).clamp(0.0, 1.0);
                let z = ZOOM_MIN * (ZOOM_MAX / ZOOM_MIN).powf(k);
                self.zoom_by(z / self.zoom, None);
                cx.repaint();
            }
        }
    }

    /// Esc while the mouse holds something: everything is again as before the press.
    pub fn cancel_drag(&mut self, cx: &mut Cx) {
        self.snap_line = None;
        self.pressed = None;
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Move { before, .. } | Drag::TrimL { before, .. } | Drag::TrimR { before, .. } | Drag::Slider { before, .. } | Drag::Handle { before, .. } => {
                self.project = *before
            }
            _ => {}
        }
        self.do_later(cx);
        cx.repaint();
    }

    /// The end of a press. True when it was a drag (not a click).
    pub fn end_drag(&mut self, p: Pt, cx: &mut Cx) -> bool {
        let dragged = self.let_go(p, cx);
        self.do_later(cx);
        dragged
    }

    /// The mouse holds nothing any more: what came meanwhile for the project (files read…) joins it.
    fn do_later(&mut self, cx: &mut Cx) {
        for f in std::mem::take(&mut self.later) {
            f(self, cx);
        }
    }

    fn let_go(&mut self, p: Pt, cx: &mut Cx) -> bool {
        self.snap_line = None;
        let drag = std::mem::replace(&mut self.drag, Drag::None);
        match drag {
            Drag::None => false,
            Drag::Scrub | Drag::ZoomBar { .. } => true,
            Drag::Move { before, moved, ids, .. } => {
                if moved {
                    let ok = ids.iter().all(|id| self.project.find(*id).is_some());
                    if !ok {
                        self.project = *before;
                    } else if self.project == *before {
                        self.say(tr(model::NO_ROOM), cx);
                    } else {
                        self.commit(*before);
                    }
                }
                true
            }
            Drag::TrimL { before, .. } | Drag::TrimR { before, .. } | Drag::Slider { before, .. } | Drag::Handle { before, .. } => {
                self.commit(*before);
                true
            }
            Drag::FromBin { media, on, .. } => {
                if !on {
                    return false;
                }
                let inside =
                    self.tl_rows.iter().any(|(_, y, h)| p.y >= *y - 20.0 && p.y < y + h + 20.0) && p.x >= self.tl_x0 - 20.0 && self.tl_rect.contains(p);
                if !inside {
                    return true;
                }
                let Some(m) = self.project.media(media).cloned() else { return true };
                let Some((t, _, _)) = self.drop_target(&m, p) else { return true };
                let at = self.drop_frame(&m, p.x);
                let r = self.edit(|pr| pr.add_media(media, t, at));
                match r {
                    Ok(id) => self.selected = vec![id],
                    Err(e) => self.say(tr(e), cx),
                }
                true
            }
        }
    }

    /// A click (press and release on the same thing).
    pub fn act(&mut self, hit: Hit, cx: &mut Cx) {
        match hit {
            Hit::Min => cx.after(|w| w.minimize()),
            Hit::Max => cx.after(|w| w.toggle_maximize()),
            Hit::Close => cx.after(|w| w.close()),
            Hit::Home => self.go_home(cx),
            Hit::Help => self.dialog = Some(Dialog::Help),
            Hit::Gear => {
                self.dialog = Some(Dialog::Settings);
            }
            Hit::Export => {
                if !matches!(self.export, ExportState::Running { .. }) {
                    self.export = ExportState::Idle;
                }
                self.dialog = Some(Dialog::Export);
                self.check_hw(cx);
            }
            Hit::Undo => self.undo(cx),
            Hit::Redo => self.redo(cx),
            Hit::NewProject => {
                self.new_project(cx);
            }
            Hit::OpenProject => self.pick_project(cx),
            Hit::Recent(i) => {
                if let Some(f) = self.cards.get(i).map(|r| r.file.clone()) {
                    self.open_project(&f, cx);
                }
            }
            Hit::Import => self.pick_media(cx),
            Hit::MediaAdd(id) => self.append_media(id, cx),
            Hit::MediaMusic(id) => {
                let at = self.playhead;
                match self.edit(|p| p.add_music(id, at)) {
                    Ok(c) => self.selected = vec![c],
                    Err(e) => self.say(tr(e), cx),
                }
            }
            Hit::TextPreset(i) => {
                if let Some((_, st)) = text_presets().into_iter().nth(i) {
                    self.add_text(st, cx);
                }
            }
            Hit::TransPreset(i) => {
                let kind = [None, Some(model::TransKind::Crossfade), Some(model::TransKind::Dip)][i.min(2)];
                self.set_transition(kind, cx);
            }
            Hit::InstallTools => self.install_tools(cx),
            Hit::Play => self.toggle_play(cx),
            Hit::StepBack => self.seek(self.playhead - 1, cx),
            Hit::StepFwd => self.seek(self.playhead + 1, cx),
            Hit::Aspect => {
                let at = self.hits.rect_of(|x| *x == Hit::Aspect).unwrap_or_default();
                self.menu = Some(super::Menu::Aspect(at));
            }
            Hit::Value(prop) => {
                self.value_prop = Some(prop);
                self.edit_for = Some("value");
                self.edit_shown = None;
            }
            Hit::Reset(prop) => {
                if let Some(id) = self.sel().map(|c| c.id) {
                    self.edit(|p| props::set(p, id, prop, prop.range().2));
                }
            }
            Hit::Project => {
                let at = self.hits.rect_of(|x| *x == Hit::Project).unwrap_or_default();
                self.menu = Some(super::Menu::Project(at));
            }
            Hit::ProjectMenu(what) => self.project_menu(what, cx),
            Hit::MediaFind(id) => self.find_media(id, cx),
            Hit::MediaMenu(what, id) => {
                self.menu = None;
                match what {
                    "add" => self.act(Hit::MediaAdd(id), cx),
                    "music" => self.act(Hit::MediaMusic(id), cx),
                    "find" => self.find_media(id, cx),
                    "show" => {
                        if let Some(m) = self.project.media(id) {
                            self.show_in_folder(&m.path.clone());
                        }
                    }
                    _ => self.remove_media(id, cx),
                }
            }
            Hit::ClipMenu(what) => {
                self.menu = None;
                match what {
                    "split" => self.split(cx),
                    "copy" => self.copy_clips(),
                    "cut" => {
                        self.copy_clips();
                        self.delete(false, cx);
                    }
                    "paste" => self.paste_clips(cx),
                    "duplicate" => self.duplicate_clips(),
                    "silences" => self.cut_silences(cx),
                    "delete" => self.delete(false, cx),
                    "ripple" => self.delete(true, cx),
                    _ => {
                        self.add_text(model::TextStyle { text: tr("Your text").into(), ..model::TextStyle::default() }, cx);
                    }
                }
            }
            Hit::Chip(key, i) => self.chip(key, i, cx),
            Hit::Toggle(name) => match name {
                "hw" => {
                    self.set.hw = !self.set.hw;
                    self.set.save();
                    if self.set.hw {
                        self.check_hw(cx);
                    }
                }
                "duck" => {
                    self.edit(|p| p.duck = !p.duck);
                }
                "bold" => self.edit_text_style(|st| st.bold = !st.bold),
                _ => {}
            },
            Hit::Swatch(key, i) => self.swatch(key, i),
            Hit::Field(name) => {
                self.edit_for = Some(name);
                self.edit_shown = None;
                self.typing = None;
            }
            Hit::Action(a) => match a {
                "fit" | "fill" | "reset_pos" | "reset_color" => self.clip_action(a),
                "export_go" => self.start_export(cx),
                "lang_open" => self.menu = Some(super::Menu::Lang(super::lang_index(&self.set.lang))),
                "menu_shut" => self.menu = None,
                "import" => self.pick_media(cx),
                "sel_delete" => self.delete(false, cx),
                "sel_ripple" => self.delete(true, cx),
                "export_cancel" => self.cancel_export(),
                "exporting_stop" => self.exporting_answer(true, cx),
                "exporting_stay" => self.exporting_answer(false, cx),
                "unsaved_save_as" => self.unsaved_answer(true, cx),
                "unsaved_discard" => self.unsaved_answer(false, cx),
                "track_remove" => {
                    if let Some(Dialog::RemoveTrack(id)) = self.dialog {
                        self.dialog = None;
                        self.remove_track(id, cx);
                    }
                }
                "export_close" | "dialog_close" => {
                    if !matches!(self.export, ExportState::Running { .. }) {
                        self.export = ExportState::Idle;
                    }
                    self.dialog = None;
                }
                "export_show" => {
                    if let ExportState::Done { path, .. } = &self.export {
                        self.show_in_folder(&path.clone());
                    }
                }
                "toast_show" => {
                    self.toast = None;
                    if let Some(f) = self.toast_file.take() {
                        self.show_in_folder(&f);
                    }
                }
                "out_dir" => {
                    if let Some(d) = plume_ui::dialogs::pick_folder(self.win.hwnd, tr("Save exports in")) {
                        self.set.out_dir = Some(d);
                        self.set.save();
                    }
                }
                _ => {}
            },
            Hit::Tool(t) => match t {
                "split" => self.split(cx),
                "delete" => self.delete(false, cx),
                "ripple" => self.delete(true, cx),
                "text" => {
                    self.add_text(model::TextStyle { text: tr("Your text").into(), ..model::TextStyle::default() }, cx);
                }
                "snap" => {
                    self.set.snap = !self.set.snap;
                    self.set.save();
                }
                "voice" => self.toggle_voice(cx),
                "picture" => self.save_picture(cx),
                "zoom_in" => self.zoom_by(1.4, None),
                "zoom_out" => self.zoom_by(1.0 / 1.4, None),
                "fit" => self.fit_zoom(),
                _ => {}
            },
            Hit::TrackMute(t) => {
                self.edit(|p| {
                    if let Some(tr) = p.tracks.get_mut(t) {
                        tr.muted = !tr.muted;
                    }
                });
            }
            Hit::TrackMenu(t) => {
                let at = self.hits.rect_of(|x| *x == Hit::TrackMenu(t)).unwrap_or_default();
                self.menu = Some(super::Menu::Track(t, at));
            }
            Hit::TrackAdd(kind) => self.add_track(kind, cx),
            Hit::TrackRemove(id) => self.ask_remove_track(id, cx),
            Hit::TrackHide(t) => {
                self.edit(|p| {
                    if let Some(tr) = p.tracks.get_mut(t) {
                        tr.hidden = !tr.hidden;
                    }
                });
            }
            Hit::Toast => self.toast = None,
            Hit::DialogBg if self.dialog == Some(Dialog::Exporting) => self.exporting_answer(false, cx),
            Hit::DialogBg if !matches!(self.export, ExportState::Running { .. }) => {
                if self.dialog == Some(Dialog::Export) {
                    self.export = ExportState::Idle;
                }
                self.dialog = None;
            }
            _ => {}
        }
        cx.repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Media;

    /// K1: a clip of a video that has sound shows the outline of its sound too, under its filmstrip, on the main
    /// track and on an overlay; sound clips keep the whole clip; nothing without sound.
    #[test]
    fn video_clips_with_sound_show_their_sound() {
        let cr = rect(100.0, 10.0, 300.0, 54.0);
        let video = Media { kind: MediaKind::Video, has_audio: true, width: 1920, height: 1080, duration: 5.0, ..Media::default() };
        for kind in [TrackKind::Video, TrackKind::Overlay] {
            let (band, mid, amp) = wave_band(kind, &video, cr).expect("a video with sound shows its sound");
            // inside the clip, under its name band, in its lower part
            assert!(band.x >= cr.x && band.right() <= cr.right() + 0.01 && band.bottom() <= cr.bottom() + 0.01, "{band:?}");
            assert!(band.y >= cr.y + 18.0 && band.y > cr.y + cr.h / 2.0, "{band:?}");
            assert!(mid - amp >= band.y - 0.01 && mid + amp <= band.bottom() + 0.01, "{band:?} {mid} {amp}");
        }
        // a silent video, a picture: nothing
        let silent = Media { has_audio: false, ..video.clone() };
        assert!(wave_band(TrackKind::Video, &silent, cr).is_none());
        let pic = Media { kind: MediaKind::Image, has_audio: false, ..Media::default() };
        assert!(wave_band(TrackKind::Overlay, &pic, cr).is_none());
        // a sound on a sound track: the whole clip, as before
        let song = Media { kind: MediaKind::Audio, has_audio: true, duration: 20.0, ..Media::default() };
        for kind in [TrackKind::Audio, TrackKind::Music] {
            let (band, mid, amp) = wave_band(kind, &song, cr).unwrap();
            assert_eq!(band, cr);
            assert!((mid - (cr.y + cr.h * 0.6)).abs() < 1e-4 && (amp - cr.h * 0.35).abs() < 1e-4);
        }
    }
}
