//! The photo viewer and the video player: the stage, the top bar, the arrows, the strip of thumbnails, the player's
//! controls, the subtitles and the info panel. In full screen the bars slide away while the mouse rests.

use super::{App, CONTROLS_H, Drag, Hit, INFO_W, STRIP_H, TOP_H, Thumb, draw, draw::ic};
use crate::{
    files,
    i18n::{date_time, fill, tr},
    library,
    library::clock,
    srt,
};
use plume_ui::{
    Align, Btn, Canvas, Color, Font, PaintCx, Rect, St, icons,
    icons::Icon,
    parts::{BTN_H, CAPTION_W},
    rect,
};
use std::time::Instant;

const WHITE: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
const BLACK: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };

impl App {
    pub fn paint_viewer(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let p = self.pal.clone();
        let (w, h) = (cx.w, cx.h);
        c.clear(p.stage);
        let st = self.stage();
        self.follow_stage(st);
        self.timed = (self.bars_shown(), self.controls_shown());
        let is_video = self.open.as_ref().is_some_and(|o| o.video.is_some());
        // 1: the bars are there; 0: gone (full screen, the mouse at rest)
        let k = c.ease(&"bars", 0, self.bars_shown() as u8 as f32, 0.28);
        if is_video {
            self.paint_video(c, st);
        } else {
            self.paint_photo(c, st);
            if k > 0.5 {
                self.paint_arrows(c, st);
            }
            if self.strip_shown() && k > 0.0 {
                let y = if self.full.is_some() { h - STRIP_H * k } else { h - STRIP_H };
                self.paint_strip(c, rect(st.x, y, st.w, STRIP_H));
            }
        }
        if self.full.is_none() {
            let bar = rect(0.0, 0.0, w, TOP_H);
            c.fill(bar, p.bar);
            c.hline(0.0, TOP_H - 1.0, w, p.line);
            self.paint_topbar(c, w, 0.0, is_video);
            self.paint_caption(c, cx);
        } else if k > 0.0 {
            c.gradient_v(rect(0.0, 0.0, w, TOP_H + 40.0), BLACK.fade(0.7 * k), BLACK.fade(0.0));
            self.paint_topbar(c, w, -(TOP_H + 6.0) * (1.0 - k), is_video);
        }
        if self.set.info_open && self.full.is_none() {
            self.paint_info(c, rect(w - INFO_W, TOP_H, INFO_W, h - TOP_H));
        }
    }

    /// A round button of a bar, `y` its top.
    #[allow(clippy::too_many_arguments)]
    fn tool(&mut self, c: &mut Canvas, x: f32, y: f32, icon: &Icon, name: &str, on: bool, hit: Hit) {
        let r = rect(x, y, BTN_H, BTN_H);
        c.btn(r, &Btn::round(icon, name), self.st(&hit).on(on), &hit);
        self.hits.add(r, hit);
    }

    fn paint_topbar(&mut self, c: &mut Canvas, w: f32, dy: f32, is_video: bool) {
        let p = self.pal.clone();
        let Some(o) = &self.open else { return };
        let name = files::name(o.path());
        let (pos, n) = (o.pos + 1, o.seq.len());
        let fav = self.store.is_favorite(o.path());
        let zoom = o.photo.as_ref().filter(|p| p.dec.is_some()).map(|p| (p.zoom, p.fit));
        let y = dy + (TOP_H - BTN_H) / 2.0;
        self.tool(c, 8.0, y, &icons::BACK, tr("Back"), false, Hit::Back);
        // buttons from the right, before the window's own
        let full = self.full.is_some();
        let mut x = w - if full { 12.0 } else { 3.0 * CAPTION_W + 10.0 };
        let mut list: Vec<(&Icon, &str, bool, Hit)> =
            vec![if full { (&ic::UNFULL, tr("Exit full screen"), false, Hit::Fullscreen) } else { (&ic::FULL, tr("Full screen"), false, Hit::Fullscreen) }];
        if !is_video {
            list.push((&ic::SLIDES, tr("Slideshow"), self.slideshow.is_some(), Hit::Slideshow));
            if n > 1 {
                list.push((&ic::STRIP, tr("Film strip"), false, Hit::StripToggle));
            }
        }
        if !full {
            list.push((&ic::INFO, tr("Info"), self.set.info_open, Hit::Info));
        }
        list.push((&icons::TRASH, tr("Move to the Recycle Bin"), false, Hit::Trash));
        list.push((&icons::STAR, tr(if fav { "Remove from favorites" } else { "Add to favorites" }), false, Hit::Fav));
        if zoom.is_some() {
            list.push((&ic::ROT_R, tr("Rotate right"), false, Hit::RotR));
            list.push((&ic::ROT_L, tr("Rotate left"), false, Hit::RotL));
        }
        for (icon, name, on, hit) in list {
            x -= BTN_H + 4.0;
            if hit == Hit::Fav && fav {
                c.icon_fill(icon, rect(x, y, BTN_H, BTN_H).centered(16.0, 16.0), p.accent);
            }
            self.tool(c, x, y, icon, name, on, hit);
        }
        if let Some((z, fit)) = zoom {
            // − 60 % +, in one pill
            let label = format!("{} %", (z * 100.0).round());
            let lw = 56.0;
            x -= 2.0 * BTN_H + lw + 12.0;
            c.fill_round(rect(x, y, 2.0 * BTN_H + lw, BTN_H), BTN_H / 2.0, p.fill);
            self.tool(c, x, y, &ic::ZOOM_OUT, tr("Zoom out"), false, Hit::ZoomOut);
            let r = rect(x + BTN_H, y, lw, BTN_H);
            c.text(&label, r, Font::SmallBold, if self.hovered(&Hit::ZoomFit) { p.t1 } else { p.t2 }, Align::Center);
            c.note_tip(r, plume_ui::Role::Button, tr(if fit { "Actual size" } else { "Fit" }), self.st(&Hit::ZoomFit), &Hit::ZoomFit);
            self.hits.add(r, Hit::ZoomFit);
            self.tool(c, r.right(), y, &ic::ZOOM_IN, tr("Zoom in"), false, Hit::ZoomIn);
        }
        // the name and where it is in the sequence
        let tx = 50.0;
        let room = (x - tx - 12.0).max(40.0);
        // (in a narrow window the name comes first)
        let of = if n > 1 && room > 200.0 { fill(tr("{a} of {b}"), &[&pos.to_string(), &n.to_string()]) } else { String::new() };
        let ow = c.text_width(&of, Font::Small).ceil();
        let nw = (c.text_width(&name, Font::BodyBold).ceil() + 2.0).min(room - ow - 10.0).max(20.0);
        c.text(&name, rect(tx, dy, nw, TOP_H), Font::BodyBold, p.t1, Align::Left);
        c.text(&of, rect(tx + nw + 10.0, dy + 0.5, ow + 4.0, TOP_H), Font::Small, p.t3, Align::Left);
    }

    /// The photos around the one shown, under it: a click goes to one.
    fn paint_strip(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        let full = self.full.is_some();
        if full {
            c.gradient_v(rect(r.x, r.y - 30.0, r.w, r.h + 30.0), BLACK.fade(0.0), BLACK.fade(0.75));
        }
        let Some((pos, n)) = self.open.as_ref().map(|o| (o.pos, o.seq.len())) else { return };
        self.hits.add(r, Hit::Panel);
        const W: f32 = 52.0;
        const STEP: f32 = W + 6.0;
        let at = c.ease(&"strip", 0, pos as f32, 0.25);
        let half = (r.w / 2.0 / STEP).ceil() as usize + 1;
        let from = (at.floor() as usize).saturating_sub(half);
        let to = (at.ceil() as usize + half + 1).min(n);
        let list: Vec<(usize, std::path::PathBuf, Option<u64>)> =
            self.open.as_ref().map(|o| (from..to).map(|i| (i, o.seq[i].clone(), o.keys.get(i).copied().filter(|k| *k != 0))).collect()).unwrap_or_default();
        {
            let mut want = self.wanted.lock().unwrap();
            want.clear();
            want.extend(list.iter().filter_map(|e| e.2));
        }
        c.clip(r);
        for (i, path, key) in list {
            let near = 1.0 - (i as f32 - at).abs().min(1.0);
            // the one shown is larger
            let (tw, th) = (W + 14.0 * near, W + 6.0 * near);
            let mid = r.x + r.w / 2.0 + (i as f32 - at) * STEP + (i as f32 - at).clamp(-1.0, 1.0) * 7.0;
            let q = rect(mid - tw / 2.0, r.y + (r.h - th) / 2.0, tw, th);
            let hit = Hit::Strip(i);
            c.list_row(q, &files::name(&path), St::default(), i == pos, &hit);
            match key.and_then(|k| self.thumb_bitmap(c, k)) {
                Some(b) => {
                    let lit = if i == pos || self.hovered(&hit) { 1.0 } else { 0.62 };
                    draw::cover(c, &b, q, self.store.rotation(&path), 7.0, lit);
                }
                None => {
                    c.fill_round(q, 7.0, p.fill);
                    if let Some(k) = key
                        && self.thumbs.get(&k) != Some(&Thumb::Failed)
                    {
                        self.request_thumb_of(k, path.clone(), crate::image::is_video(&path));
                    }
                }
            }
            if crate::image::is_video(&path) {
                c.icon_fill(&ic::PLAY, q.centered(14.0, 14.0), WHITE);
            }
            if i == pos {
                c.stroke_round(q.inset(-2.0), 9.0, p.accent, 2.0);
            }
            let vis = q.inset_xy(-3.0, 0.0).intersect(&r);
            if !vis.is_empty() {
                self.hits.add(vis, hit);
            }
        }
        c.unclip();
    }

    fn paint_photo(&mut self, c: &mut Canvas, st: Rect) {
        let p = self.pal.clone();
        let scale = self.scale;
        let rt = c.target();
        let rt_id = draw::target_id(&rt);
        let path = self.open.as_ref().map(|o| o.path().to_path_buf()).unwrap_or_default();
        self.hits.add(st, Hit::Stage);
        let Some(ph) = self.open.as_mut().and_then(|o| o.photo.as_mut()) else { return };
        if let Some(dec) = ph.dec.clone() {
            if ph.bmp_rt != rt_id {
                ph.bmps.clear();
                ph.bmp_rt = rt_id;
            }
            let n = dec.frames.len();
            if ph.bmps.len() != n {
                ph.bmps = vec![None; n];
            }
            // animated GIF: the next frame when its time has come
            if n > 1 && Instant::now() >= ph.next_frame {
                ph.frame = (ph.frame + 1) % n;
                ph.next_frame = Instant::now() + dec.delays.get(ph.frame).copied().unwrap_or(std::time::Duration::from_millis(100));
            }
            let f = ph.frame.min(n - 1);
            if ph.bmps[f].is_none() {
                ph.bmps[f] = draw::make_bitmap(&rt, &dec.frames[f]);
            }
            let Some((iw, ih)) = ph.dims() else { return };
            let (dw, dh) = (iw * ph.zoom / scale, ih * ph.zoom / scale);
            let (cx, cy) = (st.x + st.w / 2.0 + ph.ox, st.y + st.h / 2.0 + ph.oy);
            let dest = rect(cx - dw / 2.0, cy - dh / 2.0, dw, dh);
            // shrinking: smooth; enlarging past 3× the decoded pixels: sharp pixels
            let shown_w = if ph.turns % 2 == 1 { dec.h() } else { dec.w() };
            let smooth = dw * scale / shown_w.max(1) as f32 * 1.0 < 3.0;
            if let Some(b) = ph.bmps[f].clone() {
                c.clip(st);
                draw::picture(c, &b, dest, None, ph.turns, 1.0, smooth);
                c.unclip();
            }
            return;
        }
        let err = ph.error.clone();
        let (since, turns) = (ph.opened.elapsed(), ph.turns);
        // while it decodes: its thumbnail, if there is one
        let key = self.open.as_ref().and_then(|o| o.keys.get(o.pos).copied()).filter(|k| *k != 0);
        let stand_in = key.and_then(|k| self.bitmaps.get(k));
        let bare = stand_in.is_none();
        if let Some(b) = stand_in {
            let s = unsafe { b.GetPixelSize() };
            // (a turn kept by Plume Media, or being written, is not in the thumbnail)
            let (bw, bh) = if turns % 2 == 1 { (s.height as f32, s.width as f32) } else { (s.width as f32, s.height as f32) };
            let k = ((st.w - 16.0) / bw).min((st.h - 16.0) / bh).min(4.0);
            let r = rect(st.x + (st.w - bw * k) / 2.0, st.y + (st.h - bh * k) / 2.0, bw * k, bh * k);
            draw::picture(c, &b, r, None, turns, 0.9, true);
        }
        if let Some(e) = err {
            let msg = if e == "no codec" {
                tr("Windows has no codec for this format. HEIC and RAW need the free extensions from the Microsoft Store.")
            } else if e == "no file" {
                tr("This file can't be reached right now.")
            } else {
                tr("This picture can't be opened.")
            };
            self.paint_message(c, st, msg, &path);
        } else if since.as_millis() > 300 && bare {
            c.text(tr("Loading…"), rect(st.x, st.y + st.h / 2.0 - 12.0, st.w, 24.0), Font::Body, p.t3.mix(WHITE, 0.4), Align::Center);
        }
    }

    fn paint_message(&mut self, c: &mut Canvas, st: Rect, msg: &str, path: &std::path::Path) {
        let cy = st.y + st.h / 2.0;
        draw::circle(c, st.x + st.w / 2.0, cy - 40.0, 28.0, WHITE.fade(0.08));
        c.icon(&ic::EMPTY, rect(st.x + st.w / 2.0 - 14.0, cy - 54.0, 28.0, 28.0), WHITE.fade(0.7));
        let w = (st.w - 80.0).min(520.0);
        let x = st.x + (st.w - w) / 2.0;
        draw::text_wrap(c, msg, rect(x, cy, w, 60.0), 15.0, 600, WHITE.fade(0.9), Align::Center);
        let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        c.text(&name, rect(x, cy + 48.0, w, 20.0), Font::Small, WHITE.fade(0.5), Align::Center);
    }

    fn paint_video(&mut self, c: &mut Canvas, st: Rect) {
        let rt = c.target();
        let rt_id = draw::target_id(&rt);
        c.fill(st, BLACK);
        self.hits.add(st, Hit::Stage);
        let path = self.open.as_ref().map(|o| o.path().to_path_buf()).unwrap_or_default();
        let Some(v) = self.open.as_mut().and_then(|o| o.video.as_mut()) else { return };
        if v.bmp_rt != rt_id {
            v.bmp = None;
            v.preview_bmp = None;
            v.bmp_rt = rt_id;
        }
        if let Some(pl) = &mut v.player {
            pl.tick();
            if pl.fresh || (v.bmp.is_none() && pl.w > 0) {
                if v.bmp.is_none() || v.bmp_size != (pl.w, pl.h) {
                    v.bmp = draw::empty_bitmap(&rt, pl.w, pl.h);
                    v.bmp_size = (pl.w, pl.h);
                }
                if let Some(b) = &v.bmp {
                    pl.with_pixels(|_, _, stride, data| unsafe {
                        let _ = b.CopyFromMemory(None, data.as_ptr() as *const _, stride);
                    });
                }
                if pl.fresh {
                    v.frames += 1;
                }
                pl.fresh = false;
            }
        }
        if let Some(b) = v.bmp.clone() {
            let (bw, bh) = (v.bmp_size.0 as f32, v.bmp_size.1 as f32);
            let k = (st.w / bw).min(st.h / bh);
            let r = rect(st.x + (st.w - bw * k) / 2.0, st.y + (st.h - bh * k) / 2.0, bw * k, bh * k);
            draw::picture(c, &b, r, None, 0, 1.0, true);
        }
        let error = v.error.clone();
        if let Some(_e) = error {
            self.paint_message(c, st, tr("This video can't be played."), &path);
            return;
        }
        let k = c.ease(&"controls", 0, self.controls_shown() as u8 as f32, 0.28);
        // subtitles, above the controls when they show
        let t = self.player().map_or(0.0, |p| p.position());
        if let Some(text) = self.video().and_then(|v| srt::at(&v.cues, t - v.sub_delay)) {
            let size = (st.h * 0.045).clamp(17.0, 40.0);
            let maxw = st.w * 0.8;
            let bottom = st.y + st.h - (36.0 + (CONTROLS_H - 28.0) * k);
            let lines: Vec<&str> = text.lines().collect();
            let lw = lines.iter().map(|l| draw::text_width(c, l, size, 600)).fold(0.0f32, f32::max).min(maxw);
            let th = draw::wrap_height(c, &text, maxw, size, 600);
            let r = rect(st.x + (st.w - maxw) / 2.0, bottom - th, maxw, th);
            c.fill_round(rect(st.x + (st.w - lw) / 2.0 - 12.0, r.y - 4.0, lw + 24.0, th + 8.0), 8.0, BLACK.fade(0.55));
            draw::text_wrap(c, &text, r, size, 600, WHITE, Align::Center);
        }
        if k > 0.0 {
            self.paint_controls(c, st, k);
        }
    }

    fn paint_controls(&mut self, c: &mut Canvas, st: Rect, k: f32) {
        let cb = rect(st.x, st.bottom() - CONTROLS_H * k, st.w, CONTROLS_H);
        c.gradient_v(rect(cb.x, st.bottom() - CONTROLS_H, cb.w, CONTROLS_H), BLACK.fade(0.0), BLACK.fade(0.82 * k));
        self.hits.add(rect(cb.x, cb.y + 24.0, cb.w, cb.h - 24.0), Hit::Controls);
        let (pos, dur, paused, muted) = match self.player() {
            Some(pl) => (pl.position(), pl.duration(), pl.paused() || pl.ended(), self.set.muted || !crate::settings::sound_allowed()),
            None => (0.0, 0.0, true, true),
        };
        let seeking = self.video().and_then(|v| v.seeking);
        let shown_pos = seeking.unwrap_or(pos);
        let times = if dur > 0.0 { format!("{} / {}", clock(shown_pos), clock(dur)) } else { clock(shown_pos) };
        // the seek bar
        let bar = rect(cb.x + 12.0, cb.y + 28.0, cb.w - 24.0, 24.0);
        let mut s = self.st(&Hit::Seek);
        s.down |= seeking.is_some();
        let part = if dur > 0.0 { (shown_pos / dur).clamp(0.0, 1.0) as f32 } else { 0.0 };
        c.slider(bar, tr("Duration"), &times, part, s, &Hit::Seek);
        self.hits.add(bar, Hit::Seek);
        // the frame above the bar where the pointer is
        if (s.hot || s.down) && dur > 0.0 {
            let ht = seeking.unwrap_or_else(|| self.seek_time(self.mouse.x));
            self.paint_preview(c, rect(bar.x + 8.0, bar.y + 10.0, bar.w - 16.0, 4.0), ht, dur);
        }
        // the buttons
        let y = cb.y + 58.0;
        let mut x = cb.x + 14.0;
        let play = rect(x, y - 3.0, 38.0, 38.0);
        let (icon, name) = if paused { (&ic::PLAY, tr("Play")) } else { (&ic::PAUSE, tr("Pause")) };
        c.btn(play, &Btn::round(icon, name).primary(), self.st(&Hit::PlayPause), &Hit::PlayPause);
        c.icon_fill(icon, play.centered(19.0, 19.0), plume_ui::parts::ink_on(self.pal.accent));
        self.hits.add(play, Hit::PlayPause);
        x += 46.0;
        if self.open.as_ref().is_some_and(|o| o.seq.len() > 1) {
            self.tool(c, x, y, &icons::BACK, tr("Previous"), false, Hit::Prev);
            self.tool(c, x + 34.0, y, &icons::FORWARD, tr("Next"), false, Hit::Next);
            x += 72.0;
        }
        self.tool(c, x, y, if muted || self.set.volume <= 0.0 { &ic::MUTED } else { &ic::VOLUME }, tr("Mute"), false, Hit::Mute);
        x += 34.0;
        // the volume
        let vr = rect(x, y, 104.0, BTN_H);
        let vol = if muted { 0.0 } else { self.set.volume };
        let mut s = self.st(&Hit::Volume);
        s.down |= matches!(self.drag, Some(Drag::Volume));
        c.slider(vr, tr("Volume"), &format!("{:.0} %", vol * 100.0), vol, s, &Hit::Volume);
        self.hits.add(vr, Hit::Volume);
        x += 116.0;
        c.text(&times, rect(x, y, 200.0, BTN_H), Font::SmallBold, WHITE.fade(0.9), Align::Left);
        // right side
        let mut rx = cb.right() - 14.0 - BTN_H;
        let full = self.full.is_some();
        self.tool(c, rx, y, if full { &ic::UNFULL } else { &ic::FULL }, tr(if full { "Exit full screen" } else { "Full screen" }), false, Hit::Fullscreen);
        let rate: f64 = self.video().map_or(1.0, |v| v.rate);
        let label = format!("{rate}×");
        let b = Btn::new(&label).named(tr("Speed")).tone(plume_ui::Tone::Plain);
        let lw = c.btn_w(&b);
        rx -= lw + 8.0;
        let r = rect(rx, y, lw, BTN_H);
        c.btn(r, &b, self.st(&Hit::Speed).on((rate - 1.0).abs() > 0.01), &Hit::Speed);
        c.tip(r, tr("Speed"), &("tip", Hit::Speed));
        self.hits.add(r, Hit::Speed);
        let (ntracks, nsubs, subs_on) = self.video().map_or((0, 0, false), |v| (v.tracks.len(), v.subs.len(), v.sub.is_some()));
        if ntracks > 1 {
            rx -= BTN_H + 8.0;
            self.tool(c, rx, y, &ic::AUDIO, tr("Audio track"), false, Hit::Audio);
        }
        if nsubs > 0 {
            rx -= BTN_H + 8.0;
            self.tool(c, rx, y, &ic::CC, tr("Subtitles"), subs_on, Hit::Subs);
        }
    }

    fn paint_preview(&mut self, c: &mut Canvas, track: Rect, t: f64, dur: f64) {
        let rt = c.target();
        let x = track.x + track.w * (t / dur).clamp(0.0, 1.0) as f32;
        let Some(v) = self.open.as_mut().and_then(|o| o.video.as_mut()) else { return };
        if v.preview_bmp.is_none()
            && let Some((pt, px)) = &v.preview
        {
            v.preview_bmp = draw::make_bitmap(&rt, px).map(|b| (*pt, b));
        }
        let label = clock(t);
        let (pw, ph): (f32, f32) = match &v.preview_bmp {
            Some((_, b)) => {
                let s = unsafe { b.GetPixelSize() };
                (184.0, 184.0 * s.height as f32 / s.width.max(1) as f32)
            }
            None => (0.0, 0.0),
        };
        let bx = (x - pw.max(60.0) / 2.0).clamp(track.x, track.right() - pw.max(60.0));
        let r = rect(bx, track.y - 16.0 - ph, pw, ph);
        if let Some((_, b)) = v.preview_bmp.clone() {
            c.fill_round(r.inset(-3.0), 11.0, BLACK.fade(0.55));
            draw::cover(c, &b, r, 0, 8.0, 1.0);
            c.stroke_round(r, 8.0, WHITE.fade(0.35), 1.0);
        }
        let lw = c.text_width(&label, Font::SmallBold) + 16.0;
        let lr = rect(bx + pw.max(60.0) / 2.0 - lw / 2.0, track.y - 44.0, lw, 22.0);
        c.fill_round(lr, 11.0, BLACK.fade(0.7));
        c.text(&label, lr, Font::SmallBold, WHITE, Align::Center);
    }

    /// The panel of facts: the name, when, the camera and its settings, the file.
    fn paint_info(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        c.fill(r, p.bg);
        c.vline(r.x, r.y, r.h, p.line);
        self.hits.add(r, Hit::Panel);
        let Some(o) = &self.open else { return };
        let path = o.path().to_path_buf();
        let vsize = o.video.as_ref().map(|v| v.bmp_size).filter(|s| s.0 > 0);
        let vtracks = o.video.as_ref().map_or((0, 0), |v| (v.tracks.len(), v.subs.len()));
        let (x, w) = (r.x + 20.0, r.w - 40.0);
        let mut y = r.y + 18.0;
        let name = files::name(&path);
        let h = c.text_height(&name, w, Font::Title).min(64.0);
        c.clip(rect(x, y, w, h));
        c.text_block(&name, rect(x, y, w, h), Font::Title, p.t1);
        c.unclip();
        y += h + 14.0;
        let Some(info) = self.info.as_ref().filter(|i| i.path == path) else {
            c.text(tr("Loading…"), rect(x, y, w, 20.0), Font::Small, p.t3, Align::Left);
            return;
        };
        let e = &info.exif;
        let mut facts: Vec<(&Icon, String, String)> = vec![];
        let when = |t: i64| {
            let (y, mo, d, h, mi) = library::parts(t);
            date_time(y, mo, d, h, mi)
        };
        facts.push(match e.taken {
            Some(t) => (&ic::CALENDAR, when(t), tr("Taken").into()),
            None => (&ic::CALENDAR, when(info.modified), tr("Modified").into()),
        });
        let ext = path.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
        let mut second = vec![ext, library::bytes(info.size)];
        if info.duration > 0.0 {
            second.insert(1, clock(info.duration));
        }
        let first = match info.dims.or(vsize) {
            Some((w, h)) => {
                let mp = w as f64 * h as f64 / 1e6;
                if info.duration <= 0.0 && mp >= 1.0 {
                    second.insert(1, format!("{mp:.1} MP"));
                }
                format!("{w} × {h}")
            }
            None => second.remove(0),
        };
        facts.push((if info.duration > 0.0 { &ic::VIDEO } else { &ic::PHOTOS }, first, second.join(" · ")));
        let folder = path.parent().map(super::library_view::folder_name).unwrap_or_default();
        facts.push((&icons::FOLDER, folder, tr("Folder").into()));
        match (&e.place, e.gps) {
            (Some(p), at) => facts.push((&ic::PLACE, p.clone(), at.map_or(tr("Location").into(), |(lat, lon)| format!("{lat:.5}, {lon:.5}")))),
            (None, Some((lat, lon))) => facts.push((&ic::PLACE, format!("{lat:.5}, {lon:.5}"), tr("Location").into())),
            _ => {}
        }
        if vtracks.0 > 1 {
            facts.push((&ic::AUDIO, vtracks.0.to_string(), tr("Audio tracks").into()));
        }
        if vtracks.1 > 0 {
            facts.push((&ic::CC, vtracks.1.to_string(), tr("Subtitles").into()));
        }
        let expo: Vec<String> = [&e.aperture, &e.exposure, &e.iso, &e.focal].into_iter().flatten().cloned().collect();
        let (camera, lens, flash) = (e.camera.clone(), e.lens.clone(), e.flash.clone());
        for (icon, value, label) in facts {
            c.fill_round(rect(x, y, 34.0, 34.0), 10.0, p.fill);
            c.icon(icon, rect(x, y, 34.0, 34.0).centered(16.0, 16.0), p.t2);
            c.text(&value, rect(x + 46.0, y - 1.0, w - 46.0, 19.0), Font::BodyBold, p.t1, Align::Left);
            c.text(&label, rect(x + 46.0, y + 17.0, w - 46.0, 18.0), Font::Small, p.t3, Align::Left);
            if icon.name == icons::FOLDER.name {
                let q = rect(x - 6.0, y - 5.0, w + 12.0, 44.0);
                c.tip(rect(q.x, q.y, q.w - 40.0, q.h), &path.parent().map(|d| d.display().to_string()).unwrap_or_default(), &"folder path");
                let b = rect(q.right() - 38.0, q.y + 6.0, BTN_H, BTN_H);
                c.btn(b, &Btn::round(&icons::FORWARD, tr("Show in File Explorer")), self.st(&Hit::InfoFolder), &Hit::InfoFolder);
                self.hits.add(b, Hit::InfoFolder);
            }
            y += 48.0;
        }
        // the camera, with its settings side by side
        if camera.is_none() && expo.is_empty() {
            return;
        }
        let ch = 58.0 + if expo.is_empty() { 0.0 } else { 46.0 } + if flash.is_some() { 22.0 } else { 0.0 };
        let card = rect(x - 6.0, y + 4.0, w + 12.0, ch);
        c.card(card);
        c.icon(&ic::CAMERA, rect(card.x + 16.0, card.y + 20.0, 18.0, 18.0), p.t2);
        let tx = card.x + 46.0;
        let tw = card.w - 58.0;
        let cam = camera.unwrap_or_else(|| tr("Camera").into());
        c.text(&cam, rect(tx, card.y + if lens.is_some() { 10.0 } else { 18.0 }, tw, 20.0), Font::BodyBold, p.t1, Align::Left);
        c.text(&lens.unwrap_or_default(), rect(tx, card.y + 29.0, tw, 18.0), Font::Small, p.t3, Align::Left);
        let mut cy = card.y + 58.0;
        if !expo.is_empty() {
            let cw = (card.w - 24.0) / expo.len() as f32;
            for (i, v) in expo.iter().enumerate() {
                let q = rect(card.x + 12.0 + i as f32 * cw + 2.0, cy, cw - 4.0, 32.0);
                c.fill_round(q, 9.0, p.fill);
                c.text(v, q, Font::SmallBold, p.t1, Align::Center);
            }
            cy += 40.0;
        }
        if let Some(f) = flash {
            c.text(&f, rect(card.x + 16.0, cy, card.w - 32.0, 18.0), Font::Small, p.t3, Align::Left);
        }
    }

    /// The arrows on the sides of the stage (photos), shown when the pointer comes near.
    pub fn paint_arrows(&mut self, c: &mut Canvas, st: Rect) {
        let n = self.open.as_ref().map_or(0, |o| o.seq.len());
        if n < 2 || self.slideshow.is_some() {
            return;
        }
        let near_left = self.mouse.x >= st.x && self.mouse.x < st.x + 140.0 && st.contains(self.mouse);
        let near_right = self.mouse.x > st.right() - 140.0 && st.contains(self.mouse);
        let cy = st.y + st.h / 2.0;
        let list = [(near_left, Hit::Prev, &icons::BACK, tr("Previous"), st.x + 16.0), (near_right, Hit::Next, &icons::FORWARD, tr("Next"), st.right() - 60.0)];
        for (near, hit, icon, name, x) in list {
            let r = rect(x, cy - 22.0, 44.0, 44.0);
            let k = c.ease(&("arrow", &hit), 0, near as u8 as f32, 0.18);
            if k > 0.0 {
                c.fill_round(r, 22.0, BLACK.fade(k * if self.hovered(&hit) { 0.75 } else { 0.5 }));
                c.icon(icon, r.centered(18.0, 18.0), WHITE.fade(k));
            }
            c.note(r, plume_ui::Role::Button, name, self.st(&hit), &hit);
            self.hits.add(r, hit);
        }
    }
}
