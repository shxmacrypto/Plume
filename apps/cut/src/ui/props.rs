//! The right panel: what the selected clip can change (picture, colour, sound, speed, text, style, motion,
//! transition), or the project's own settings when nothing is selected. Values change with sliders (double-click
//! puts one back), segmented controls, switches and swatches.

use super::{App, Hit, Prop, SWATCHES, Tab, draw, draw::ic, swatch_color};
use crate::{
    i18n::{fill, tr},
    model::{self, Anim, Clip, Id, MediaKind, Motion, Project, TrackKind, clock},
    render::FONTS,
};
use plume_ui::{
    Align, Btn, Canvas, Font, Rect, Role, St, icons,
    icons::Icon,
    parts::{BTN_H, FIELD_H, TOGGLE_W},
    rect,
};

pub const SPEEDS: [f64; 6] = [0.25, 0.5, 1.0, 1.5, 2.0, 3.0];
pub const ASPECTS: [[u32; 2]; 4] = [[16, 9], [9, 16], [1, 1], [4, 5]];
pub const RATES: [u32; 4] = [24, 25, 30, 60];

impl Prop {
    /// (lowest, highest, default)
    pub fn range(self) -> (f64, f64, f64) {
        match self {
            Prop::Scale => (0.1, 4.0, 1.0),
            Prop::X | Prop::Y => (-1.0, 1.0, 0.0),
            Prop::Rotation => (-180.0, 180.0, 0.0),
            Prop::Opacity => (0.0, 1.0, 1.0),
            Prop::CropL | Prop::CropT | Prop::CropR | Prop::CropB => (0.0, 0.9, 0.0),
            Prop::Volume => (0.0, 2.0, 1.0),
            Prop::FadeIn | Prop::FadeOut => (0.0, 5.0, 0.0),
            Prop::Speed => (0.25, 4.0, 1.0),
            Prop::Brightness => (-0.5, 0.5, 0.0),
            Prop::Contrast | Prop::Saturation => (0.0, 2.0, 1.0),
            Prop::TextSize => (0.02, 0.3, 0.08),
            Prop::BgOpacity => (0.0, 1.0, 0.0),
            Prop::AnimLen => (0.1, 2.0, 0.4),
            Prop::TransLen => (0.1, 3.0, 0.5),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Prop::Scale => tr("Size"),
            Prop::X => tr("Left / right"),
            Prop::Y => tr("Up / down"),
            Prop::Rotation => tr("Rotation"),
            Prop::Opacity => tr("Opacity"),
            Prop::CropL => tr("Crop left"),
            Prop::CropT => tr("Crop top"),
            Prop::CropR => tr("Crop right"),
            Prop::CropB => tr("Crop bottom"),
            Prop::Volume => tr("Volume"),
            Prop::FadeIn => tr("Fade in"),
            Prop::FadeOut => tr("Fade out"),
            Prop::Speed => tr("Speed"),
            Prop::Brightness => tr("Brightness"),
            Prop::Contrast => tr("Contrast"),
            Prop::Saturation => tr("Saturation"),
            Prop::TextSize => tr("Size"),
            Prop::BgOpacity => tr("Box opacity"),
            Prop::AnimLen => tr("Animation length"),
            Prop::TransLen => tr("Transition length"),
        }
    }

    pub fn show(self, v: f64) -> String {
        match self {
            Prop::Rotation => format!("{v:.0}°"),
            Prop::FadeIn | Prop::FadeOut | Prop::AnimLen | Prop::TransLen => format!("{v:.1} s"),
            Prop::Speed => format!("{v:.2}×"),
            Prop::Brightness if (v * 200.0).abs() < 0.5 => "0".into(),
            Prop::Brightness => format!("{:+.0}", v * 200.0),
            Prop::TextSize => format!("{:.1} %", v * 100.0),
            _ => format!("{:.0} %", v * 100.0),
        }
    }

    /// A value typed ("12,5", "40 %", "90°"), as the clip keeps it.
    pub fn read(self, typed: &str) -> Option<f64> {
        let t: String = typed.replace(',', ".").replace('\u{2212}', "-").chars().filter(|c| c.is_ascii_digit() || "+-.".contains(*c)).collect();
        let v: f64 = t.parse().ok().filter(|v: &f64| v.is_finite())?;
        Some(match self {
            Prop::Rotation | Prop::FadeIn | Prop::FadeOut | Prop::AnimLen | Prop::TransLen | Prop::Speed => v,
            Prop::Brightness => v / 200.0,
            _ => v / 100.0,
        })
    }
}

/// A clip's value of a slider.
pub fn get(p: &Project, c: &Clip, prop: Prop) -> f64 {
    let st = c.text.clone().unwrap_or_default();
    match prop {
        Prop::Scale => c.scale,
        Prop::X => c.x,
        Prop::Y => c.y,
        Prop::Rotation => c.rotation,
        Prop::Opacity => c.opacity,
        Prop::CropL => c.crop[0],
        Prop::CropT => c.crop[1],
        Prop::CropR => c.crop[2],
        Prop::CropB => c.crop[3],
        Prop::Volume => c.volume,
        Prop::FadeIn => c.fade_in,
        Prop::FadeOut => c.fade_out,
        Prop::Speed => c.speed,
        Prop::Brightness => c.brightness,
        Prop::Contrast => c.contrast,
        Prop::Saturation => c.saturation,
        Prop::TextSize => st.size,
        Prop::BgOpacity => st.bg_opacity,
        Prop::AnimLen => st.anim_len,
        Prop::TransLen => c.trans.map_or(0.5, |t| t.len as f64 / p.fps()),
    }
}

/// Sets a clip's value (kept in its range).
pub fn set(p: &mut Project, id: Id, prop: Prop, v: f64) {
    let (lo, hi, _) = prop.range();
    let v = v.clamp(lo, hi);
    if prop == Prop::Speed {
        p.set_speed(id, v);
        return;
    }
    if prop == Prop::TransLen {
        let fps = p.fps();
        if let Some(t) = p.clip(id).and_then(|c| c.trans) {
            let _ = p.set_transition(id, Some(model::Transition { kind: t.kind, len: (v * fps).round() as i64 }));
        }
        return;
    }
    let Some(c) = p.clip_mut(id) else { return };
    match prop {
        Prop::Scale => c.scale = v,
        Prop::X => c.x = v,
        Prop::Y => c.y = v,
        Prop::Rotation => c.rotation = v,
        Prop::Opacity => c.opacity = v,
        Prop::CropL => c.crop[0] = v,
        Prop::CropT => c.crop[1] = v,
        Prop::CropR => c.crop[2] = v,
        Prop::CropB => c.crop[3] = v,
        Prop::Volume => c.volume = v,
        Prop::FadeIn => c.fade_in = v,
        Prop::FadeOut => c.fade_out = v,
        Prop::Brightness => c.brightness = v,
        Prop::Contrast => c.contrast = v,
        Prop::Saturation => c.saturation = v,
        Prop::TextSize | Prop::BgOpacity | Prop::AnimLen => {
            if let Some(st) = c.text.as_mut() {
                match prop {
                    Prop::TextSize => st.size = v,
                    Prop::BgOpacity => st.bg_opacity = v,
                    _ => st.anim_len = v,
                }
            }
        }
        Prop::Speed | Prop::TransLen => {}
    }
}

/// The frame showing the same moment at another frame rate (as `Project::set_fps` moves the clips).
pub fn frame_at_rate(frame: i64, old: u32, new: u32) -> i64 {
    (frame as f64 * new.max(1) as f64 / old.max(1) as f64).round() as i64
}

/// The tabs a clip shows.
pub fn tabs_of(p: &Project, c: &Clip) -> Vec<Tab> {
    if c.text.is_some() {
        return vec![Tab::Text, Tab::Style, Tab::Motion];
    }
    match p.media_of(c) {
        Some(m) if m.kind == MediaKind::Audio => vec![Tab::Sound, Tab::Speed],
        Some(m) => {
            let mut v = vec![Tab::Picture, Tab::Colour];
            if m.has_audio {
                v.push(Tab::Sound);
            }
            if m.kind == MediaKind::Video {
                v.push(Tab::Speed);
            }
            v
        }
        None => vec![],
    }
}

fn tab_label(t: Tab) -> &'static str {
    match t {
        Tab::Picture => tr("Picture"),
        Tab::Sound => tr("Sound"),
        Tab::Speed => tr("Speed"),
        Tab::Colour => tr("Colour"),
        Tab::Text => tr("Text"),
        Tab::Style => tr("Style"),
        Tab::Motion => tr("Motion"),
    }
}

impl App {
    pub fn paint_props(&mut self, c: &mut Canvas, r: Rect, fields: &mut Vec<(&'static str, Rect)>) {
        c.card(r);
        self.slider_rects.clear();
        let inner = r.inset(16.0);
        let view = r.inset(1.0);
        c.clip(view);
        let mark = self.hits.iter().count();
        let top = inner.y - self.props_scroll;
        let end = match (self.sel().cloned(), self.selected.len()) {
            (Some(clip), _) => self.paint_clip_props(c, inner, top, &clip, fields),
            (None, 0) => self.paint_project_props(c, inner, top, fields),
            (None, n) => {
                let sub = tr("Drag them together on the timeline, or delete them.");
                let y = self.header(c, rect(inner.x, top, inner.w, 0.0), &ic::FILM, &fill(tr("{} clips selected"), &[&n.to_string()]), "");
                let h = c.text_height(sub, inner.w, Font::Body);
                c.text_block(sub, rect(inner.x, y, inner.w, h), Font::Body, self.pal.t3);
                let y = y + h + 14.0;
                self.button(c, rect(inner.x, y, inner.w, BTN_H), &Btn::new(tr("Delete")).icon(&icons::TRASH), Hit::Action("sel_delete"), true);
                let b = Btn::new(tr("Delete and close the gaps")).icon(&ic::RIPPLE);
                self.button(c, rect(inner.x, y + BTN_H + 8.0, inner.w, BTN_H), &b, Hit::Action("sel_ripple"), true);
                y + 2.0 * BTN_H + 8.0
            }
        };
        c.unclip();
        self.clip_hits(mark, view);
        self.props_h = (end + self.props_scroll - inner.bottom()).max(0.0);
        self.props_scroll = self.props_scroll.min(self.props_h);
        c.scroll_bar(view, view.h + self.props_h, self.props_scroll, St::default(), &"props");
    }

    /// The panel's title row at the top of `r` (only its x, y and width count).
    fn header(&mut self, c: &mut Canvas, r: Rect, icon: &Icon, title: &str, sub: &str) -> f32 {
        let (x, y, w) = (r.x, r.y, r.w);
        let p = self.pal.clone();
        c.fill_round(rect(x, y, 36.0, 36.0), 11.0, p.accent.fade(0.16));
        c.icon(icon, rect(x + 9.0, y + 9.0, 18.0, 18.0), p.accent);
        let ty = if sub.is_empty() { y + 8.0 } else { y - 1.0 };
        c.text(title, rect(x + 48.0, ty, w - 48.0, 20.0), Font::Title, p.t1, Align::Left);
        c.text(sub, rect(x + 48.0, y + 19.0, w - 48.0, 18.0), Font::Small, p.t3, Align::Left);
        y + 50.0
    }

    /// A small heading over a control. Returns the y under it.
    fn label(&self, c: &mut Canvas, x: f32, y: f32, w: f32, words: &str) -> f32 {
        c.text(words, rect(x, y, w, 18.0), Font::SmallBold, self.pal.t2, Align::Left);
        y + 24.0
    }

    /// A grey sentence. Returns the y under it.
    fn words(&self, c: &mut Canvas, x: f32, y: f32, w: f32, words: &str) -> f32 {
        let h = c.text_height(words, w, Font::Small);
        c.text_block(words, rect(x, y, w, h), Font::Small, self.pal.t3);
        y + h + 12.0
    }

    /// A slider: its name, its value (a click types another), an arrow back to the usual value when it is not it.
    /// Returns the y under it.
    #[allow(clippy::too_many_arguments)]
    fn slider(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, prop: Prop, v: f64, fields: &mut Vec<(&'static str, Rect)>) -> f32 {
        let p = self.pal.clone();
        let (lo, hi, def) = prop.range();
        let shown = prop.show(v);
        let vw = (c.text_width(&shown, Font::SmallBold).ceil() + 16.0).max(48.0);
        let q = rect(x + w - vw, y - 2.0, vw, 22.0);
        let typing = self.edit_for == Some("value") && self.value_prop == Some(prop);
        let hit = Hit::Value(prop);
        c.field(q, prop.label(), typing, self.st(&hit), &hit);
        if typing {
            fields.push(("value", q));
        } else {
            c.text(&shown, q, Font::SmallBold, p.t1, Align::Center);
        }
        self.hits.add(q, hit);
        let changed = (v - def).abs() > (hi - lo) * 0.002;
        let mut lw = w - vw - 8.0;
        if changed {
            let back = Hit::Reset(prop);
            let b = rect(q.x - 26.0, y - 2.0, 22.0, 22.0);
            c.btn(b, &Btn::round(&ic::UNDO, tr("Reset")), self.st(&back), &back);
            self.hits.add(b, back);
            lw -= 26.0;
        }
        c.text(prop.label(), rect(x, y, lw, 18.0), Font::Small, p.t2, Align::Left);
        let s = rect(x, y + 20.0, w, 24.0);
        let track = rect(x + 8.0, y + 30.0, w - 16.0, 4.0);
        // (a value that goes both ways is filled from its usual value, one that only grows from the left)
        let kd = ((def - lo) / (hi - lo)).clamp(0.0, 1.0) as f32;
        let from = if matches!(prop, Prop::X | Prop::Y | Prop::Rotation | Prop::Brightness | Prop::Contrast | Prop::Saturation) { kd } else { 0.0 };
        let hit = Hit::Slider(prop);
        let mut st = self.st(&hit);
        st.down |= matches!(self.drag, super::Drag::Slider { prop: q, .. } if q == prop);
        let v = ((v - lo) / (hi - lo)) as f32;
        if from > 0.0 {
            c.slider_from(s, prop.label(), &shown, v, from, st, &hit);
        } else {
            c.slider(s, prop.label(), &shown, v, st, &hit);
        }
        self.hits.add(s, hit);
        self.slider_rects.insert(prop, track);
        y + 52.0
    }

    #[allow(clippy::too_many_arguments)]
    fn sliders(&mut self, c: &mut Canvas, x: f32, mut y: f32, w: f32, clip: &Clip, props: &[Prop], fields: &mut Vec<(&'static str, Rect)>) -> f32 {
        for pr in props {
            let v = get(&self.project, clip, *pr);
            y = self.slider(c, x, y, w, *pr, v, fields);
        }
        y
    }

    fn section(&self, c: &mut Canvas, x: f32, y: f32, w: f32, title: &str) -> f32 {
        c.hline(x, y + 2.0, w, self.pal.line);
        c.text(title, rect(x, y + 14.0, w, 20.0), Font::BodyBold, self.pal.t1, Align::Left);
        y + 46.0
    }

    /// A switch with its label on the left. Returns the y under it.
    #[allow(clippy::too_many_arguments)]
    fn switch_row(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, label: &str, on: bool, hit: Hit) -> f32 {
        c.text(label, rect(x, y, w - 56.0, 28.0), Font::Body, self.pal.t1, Align::Left);
        self.switch(c, rect(x + w - TOGGLE_W, y, TOGGLE_W, 28.0), label, on, hit);
        y + 38.0
    }

    fn paint_clip_props(&mut self, c: &mut Canvas, r: Rect, top: f32, clip: &Clip, fields: &mut Vec<(&'static str, Rect)>) -> f32 {
        let p = self.pal.clone();
        let (x, w) = (r.x, r.w);
        let fps = self.project.fps();
        let media = self.project.media_of(clip).cloned();
        let track = self.project.track_of(clip.id).map(|t| t.kind).unwrap_or_default();
        let (icon, title) = match (&clip.text, &media) {
            (Some(_), _) => (&ic::TEXT, tr("Text").to_string()),
            (None, Some(m)) => (
                match m.kind {
                    MediaKind::Audio => &ic::NOTE,
                    MediaKind::Image => &ic::IMAGE,
                    MediaKind::Video => &ic::FILM,
                },
                m.name(),
            ),
            _ => (&ic::FILM, String::new()),
        };
        let sub = format!("{} · {}", super::track_label(track), model::length(clip.len as f64 / fps));
        let mut y = self.header(c, rect(x, top, w, 0.0), icon, &title, &sub);
        let tabs = tabs_of(&self.project, clip);
        if !tabs.contains(&self.tab) {
            self.tab = tabs.first().copied().unwrap_or(Tab::Picture);
        }
        let labels: Vec<&str> = tabs.iter().map(|t| tab_label(*t)).collect();
        let cur = tabs.iter().position(|t| *t == self.tab).unwrap_or(0);
        if tabs.is_empty() {
            // (its media is not in the project: a file written by hand)
            return y;
        }
        self.segmented(c, rect(x, y, w, BTN_H), &labels, cur, "tab");
        y += BTN_H + 18.0;
        let st = clip.text.clone().unwrap_or_default();
        match self.tab {
            Tab::Picture => {
                let bw = (w - 16.0) / 3.0;
                for (i, (label, act)) in [(tr("Fit"), "fit"), (tr("Fill"), "fill"), (tr("Reset"), "reset_pos")].into_iter().enumerate() {
                    self.button(c, rect(x + i as f32 * (bw + 8.0), y, bw, BTN_H), &Btn::new(label), Hit::Action(act), true);
                }
                y += BTN_H + 16.0;
                y = self.sliders(c, x, y, w, clip, &[Prop::Scale, Prop::X, Prop::Y, Prop::Rotation, Prop::Opacity], fields);
                if media.as_ref().is_some_and(|m| m.kind == MediaKind::Image) {
                    // a photo comes alive: closer, or along it
                    y = self.section(c, x, y, w, tr("Movement"));
                    let cur = Motion::ALL.iter().position(|m| *m == clip.motion).unwrap_or(0);
                    let none = usize::MAX;
                    let names = [tr("Still"), tr("Closer"), tr("Farther")];
                    self.segmented(c, rect(x, y, w, BTN_H), &names, if cur < 3 { cur } else { none }, "move0");
                    y += BTN_H + 8.0;
                    let names = [tr("Left"), tr("Right"), tr("Up"), tr("Down")];
                    self.segmented(c, rect(x, y, w, BTN_H), &names, if cur < 3 { none } else { cur - 3 }, "move1");
                    y += BTN_H + 12.0;
                    y = self.words(c, x, y, w, tr("The view moves slowly over the photo while it is shown."));
                }
                y = self.section(c, x, y, w, tr("Crop"));
                y = self.sliders(c, x, y, w, clip, &[Prop::CropL, Prop::CropR, Prop::CropT, Prop::CropB], fields);
                if matches!(track, TrackKind::Video | TrackKind::Overlay) {
                    y = self.trans_section(c, x, y, w, clip, fields);
                }
            }
            Tab::Colour => {
                y = self.sliders(c, x, y, w, clip, &[Prop::Brightness, Prop::Contrast, Prop::Saturation], fields);
                let b = Btn::new(tr("Reset")).icon(&ic::UNDO);
                let bw = c.btn_w(&b);
                self.button(c, rect(x, y, bw, BTN_H), &b, Hit::Action("reset_color"), clip.has_color());
                y += BTN_H + 16.0;
            }
            Tab::Sound => {
                y = self.sliders(c, x, y, w, clip, &[Prop::Volume, Prop::FadeIn, Prop::FadeOut], fields);
                if track == TrackKind::Music {
                    y = self.switch_row(c, x, y, w, tr("Lower the music under voices"), self.project.duck, Hit::Toggle("duck"));
                    y = self.words(c, x, y, w, tr("While other sounds play, the music gets quieter by itself."));
                }
            }
            Tab::Speed => {
                y = self.sliders(c, x, y, w, clip, &[Prop::Speed], fields);
                let labels: Vec<String> = SPEEDS.iter().map(|s| format!("{s}×")).collect();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                let cur = SPEEDS.iter().position(|s| (s - clip.speed).abs() < 1e-3).unwrap_or(usize::MAX);
                self.segmented(c, rect(x, y, w, BTN_H), &refs, cur, "speed");
                y += BTN_H + 14.0;
                y = self.words(c, x, y, w, tr("The clip keeps the same moment of the video: faster makes it shorter."));
            }
            Tab::Text => {
                let field = rect(x, y, w, 76.0);
                let hit = Hit::Field("text");
                let lit = self.edit_for == Some("text");
                c.field(field, tr("Text"), lit, self.st(&hit), &hit);
                if !lit {
                    c.text_block(&st.text, field.inset_xy(10.0, 8.0), Font::Body, p.t1);
                }
                self.hits.add(field, hit);
                fields.push(("text", field));
                y += 92.0;
                y = self.sliders(c, x, y, w, clip, &[Prop::TextSize], fields);
                y = self.switch_row(c, x, y - 4.0, w, tr("Bold"), st.bold, Hit::Toggle("bold")) + 6.0;
                // each font written in itself
                y = self.label(c, x, y, w, tr("Font"));
                let cw = (w - 8.0) / 2.0;
                for (i, f) in FONTS.iter().enumerate() {
                    let q = rect(x + (i % 2) as f32 * (cw + 8.0), y + (i / 2) as f32 * 42.0, cw, 36.0);
                    let hit = if i < 4 { Hit::Chip("font0", i) } else { Hit::Chip("font1", i - 4) };
                    let on = *f == st.font;
                    c.fill_round(q, 10.0, if on { p.accent.fade(0.18) } else { p.fill });
                    c.row(q, f, self.st(&hit), &hit);
                    if on {
                        c.stroke_round(q, 10.0, p.accent, 1.5);
                    }
                    let (_, th) = draw::measure(c, f, f, 14.0, 400);
                    draw::video_text(c, f, rect(q.x, q.y + (q.h - th) / 2.0, q.w, th), f, 14.0, 400, p.t1);
                    self.hits.add(q, hit);
                }
                y += FONTS.len().div_ceil(2) as f32 * 42.0;
            }
            Tab::Style => {
                y = self.swatches(c, rect(x, y, w, 0.0), tr("Colour"), "color", &st.color);
                y = self.swatches(c, rect(x, y, w, 0.0), tr("Box behind the text"), "bg", &st.bg);
                y = self.sliders(c, x, y, w, clip, &[Prop::BgOpacity], fields);
                y = self.section(c, x, y, w, tr("Position"));
                y = self.sliders(c, x, y, w, clip, &[Prop::X, Prop::Y], fields);
                let b = Btn::new(tr("Centre"));
                let bw = c.btn_w(&b);
                self.button(c, rect(x, y, bw, BTN_H), &b, Hit::Action("reset_pos"), clip.x != 0.0 || clip.y != 0.0);
                y += BTN_H + 16.0;
            }
            Tab::Motion => {
                let names = [tr("None"), tr("Fade"), tr("Rise"), tr("Slide")];
                y = self.label(c, x, y, w, tr("Coming in"));
                let cur = Anim::ALL.iter().position(|a| *a == st.anim_in).unwrap_or(0);
                self.segmented(c, rect(x, y, w, BTN_H), &names, cur, "anim_in");
                y += BTN_H + 16.0;
                y = self.label(c, x, y, w, tr("Going out"));
                let cur = Anim::ALL.iter().position(|a| *a == st.anim_out).unwrap_or(0);
                self.segmented(c, rect(x, y, w, BTN_H), &names, cur, "anim_out");
                y += BTN_H + 18.0;
                y = self.sliders(c, x, y, w, clip, &[Prop::AnimLen], fields);
                y = self.trans_section(c, x, y, w, clip, fields);
            }
        }
        y + 4.0
    }

    fn trans_section(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, clip: &Clip, fields: &mut Vec<(&'static str, Rect)>) -> f32 {
        let mut y = self.section(c, x, y, w, tr("Transition in"));
        if self.project.prev_adjacent(clip.id).is_none() {
            return self.words(c, x, y, w, tr("Place this clip right after another one to add a transition."));
        }
        let cur = match clip.trans.map(|t| t.kind) {
            None => 0,
            Some(model::TransKind::Crossfade) => 1,
            Some(model::TransKind::Dip) => 2,
        };
        self.segmented(c, rect(x, y, w, BTN_H), &[tr("Cut"), tr("Crossfade"), tr("Dip to black")], cur, "trans");
        y += BTN_H + 16.0;
        if clip.trans.is_some() {
            y = self.sliders(c, x, y, w, clip, &[Prop::TransLen], fields);
        }
        y
    }

    /// A row of colours under a label, at the top of `r` (only its x, y and width count).
    fn swatches(&mut self, c: &mut Canvas, r: Rect, label: &str, key: &'static str, cur: &str) -> f32 {
        let (x, w) = (r.x, r.w);
        let p = self.pal.clone();
        let y = self.label(c, x, r.y, w, label);
        let size = 22.0;
        let step = (w - size) / (SWATCHES.len() as f32 - 1.0);
        for (i, s) in SWATCHES.iter().enumerate() {
            let q = rect(x + i as f32 * step, y + 2.0, size, size);
            let hit = Hit::Swatch(key, i);
            let on = s.eq_ignore_ascii_case(cur);
            if on {
                c.stroke_round(q.inset(-3.0), size / 2.0 + 3.0, p.accent, 2.0);
            }
            c.fill_round(q, size / 2.0, swatch_color(s));
            c.stroke_round(q, size / 2.0, p.t3.fade(if self.hovered(&hit) { 1.0 } else { 0.5 }), 1.0);
            c.note(q, Role::Toggle, s, self.st(&hit).on(on), &hit);
            self.hits.add(q.inset(-2.0), hit);
        }
        y + size + 18.0
    }

    fn paint_project_props(&mut self, c: &mut Canvas, r: Rect, top: f32, fields: &mut Vec<(&'static str, Rect)>) -> f32 {
        let p = self.pal.clone();
        let (x, w) = (r.x, r.w);
        let fps = self.project.fps();
        let clips: usize = self.project.tracks.iter().map(|t| t.clips.len()).sum();
        let sub = format!("{} · {}", clock(self.project.duration() as f64 / fps), fill(tr("{} clips"), &[&clips.to_string()]));
        let mut y = self.header(c, rect(x, top, w, 0.0), &ic::FILM, tr("Project"), &sub);
        y = self.label(c, x, y, w, tr("Name"));
        let field = rect(x, y, w, FIELD_H);
        let hit = Hit::Field("name");
        let lit = self.edit_for == Some("name");
        c.field(field, tr("Name"), lit, self.st(&hit), &hit);
        if !lit {
            let name = self.project.name.clone();
            c.text(&name, field.inset_xy(10.0, 0.0), Font::Body, p.t1, Align::Left);
        }
        self.hits.add(field, hit);
        fields.push(("name", field));
        y += FIELD_H + 16.0;
        y = self.label(c, x, y, w, tr("Frame"));
        let cur = ASPECTS.iter().position(|a| *a == self.project.aspect).unwrap_or(usize::MAX);
        self.segmented(c, rect(x, y, w, BTN_H), &["16:9", "9:16", "1:1", "4:5"], cur, "p_aspect");
        y += BTN_H + 16.0;
        y = self.label(c, x, y, w, tr("Frames per second"));
        let cur = RATES.iter().position(|f| *f == self.project.fps).unwrap_or(usize::MAX);
        self.segmented(c, rect(x, y, w, BTN_H), &["24", "25", "30", "60"], cur, "fps");
        y += BTN_H + 16.0;
        y = self.switch_row(c, x, y, w, tr("Lower the music under voices"), self.project.duck, Hit::Toggle("duck"));
        self.words(c, x, y + 4.0, w, tr("Select a clip on the timeline to change it. Projects save by themselves."))
    }

    // ───────────────────────── values typed ─────────────────────────

    /// The value being typed, as shown but without its unit.
    pub fn value_text(&self) -> String {
        let (Some(prop), Some(clip)) = (self.value_prop, self.sel()) else { return String::new() };
        let shown = prop.show(get(&self.project, clip, prop));
        shown.trim_end_matches(|ch: char| !ch.is_ascii_digit()).to_string()
    }

    /// The typing ends: a number typed for a slider is taken (`keep`) or not.
    pub fn end_edit(&mut self, keep: bool) {
        if self.edit_for == Some("value")
            && keep
            && let (Some(prop), Some(id)) = (self.value_prop, self.sel().map(|c| c.id))
            && let Some(v) = self.win.edit_text().and_then(|t| prop.read(&t))
        {
            self.edit(|p| set(p, id, prop, v));
        }
        self.edit_for = None;
    }

    /// A choice of a segmented control.
    pub fn chip(&mut self, key: &str, i: usize, cx: &mut plume_ui::Cx) {
        let id = self.selected.first().copied();
        match key {
            "bin" => {
                self.bin_tab = [super::BinTab::Media, super::BinTab::Text, super::BinTab::Transitions][i.min(2)];
                self.bin_scroll = 0.0;
            }
            "tab" => {
                if let Some(c) = self.sel() {
                    let tabs = tabs_of(&self.project, c);
                    if let Some(t) = tabs.get(i) {
                        self.tab = *t;
                        self.props_scroll = 0.0;
                    }
                }
            }
            "speed" => {
                if let Some(id) = id {
                    self.edit(|p| p.set_speed(id, SPEEDS[i.min(SPEEDS.len() - 1)]));
                }
            }
            "move0" | "move1" => {
                let m = Motion::ALL[(if key == "move1" { 3 } else { 0 } + i).min(Motion::ALL.len() - 1)];
                if let Some(id) = id {
                    self.edit(|p| {
                        if let Some(c) = p.clip_mut(id) {
                            c.motion = m;
                        }
                    });
                }
            }
            "font0" | "font1" => {
                let f = FONTS[(if key == "font1" { 4 } else { 0 } + i).min(FONTS.len() - 1)];
                self.edit_text_style(|st| st.font = f.to_string());
            }
            "anim_in" => self.edit_text_style(|st| st.anim_in = Anim::ALL[i.min(3)]),
            "anim_out" => self.edit_text_style(|st| st.anim_out = Anim::ALL[i.min(3)]),
            "trans" => {
                let kind = [None, Some(model::TransKind::Crossfade), Some(model::TransKind::Dip)][i.min(2)];
                self.set_transition(kind, cx);
            }
            "p_aspect" | "v_aspect" => {
                self.menu = None;
                let a = ASPECTS[i.min(ASPECTS.len() - 1)];
                self.edit(|p| p.aspect = a);
                self.cache.clear();
            }
            "fps" => {
                let f = RATES[i.min(RATES.len() - 1)];
                let old = self.project.fps;
                self.edit(|p| p.set_fps(f));
                self.playhead = frame_at_rate(self.playhead, old, f).min(self.project.duration()).max(0);
                self.fit_zoom();
            }
            "res" => {
                self.set.export_res = [720, 1080, 2160][i.min(2)];
                self.set.save();
            }
            "aspect" => {
                self.set.export_aspect = crate::export::ASPECTS[i.min(3)].0.to_string();
                self.set.save();
            }
            "codec" => {
                self.set.export_codec = if i == 1 { "hevc".into() } else { "h264".into() };
                self.set.save();
            }
            "theme" => {
                self.set.theme = ["system", "dark", "light"][i.min(2)].into();
                self.settings_changed(cx);
            }
            "lang" => {
                self.menu = None;
                let choices = super::lang_choices();
                self.set.lang = choices[i.min(choices.len() - 1)].0.into();
                self.settings_changed(cx);
            }
            _ => {}
        }
    }

    pub fn edit_text_style(&mut self, f: impl FnOnce(&mut model::TextStyle)) {
        let Some(id) = self.selected.first().copied() else { return };
        self.edit(|p| {
            if let Some(st) = p.clip_mut(id).and_then(|c| c.text.as_mut()) {
                f(st);
            }
        });
    }

    pub fn swatch(&mut self, key: &str, i: usize) {
        let s = SWATCHES[i.min(SWATCHES.len() - 1)].to_string();
        match key {
            "color" => self.edit_text_style(|st| st.color = s),
            "bg" => self.edit_text_style(|st| {
                st.bg = s;
                if st.bg_opacity < 0.05 {
                    st.bg_opacity = 0.6;
                }
            }),
            _ => {}
        }
    }

    /// The buttons of the panel: fit, fill, reset.
    pub fn clip_action(&mut self, what: &str) {
        let Some(id) = self.selected.first().copied() else { return };
        let ratio = self.project.ratio();
        self.edit(|p| {
            let m = p.clip(id).and_then(|c| p.media_of(c)).map(|m| m.size()).map(|(w, h)| (w.max(1) as f64, h.max(1) as f64));
            let Some(c) = p.clip_mut(id) else { return };
            match what {
                "fit" => {
                    c.scale = 1.0;
                    c.x = 0.0;
                    c.y = 0.0;
                }
                "fill" => {
                    if let Some((w, h)) = m {
                        let r = w / h;
                        c.scale = if r > ratio { r / ratio } else { ratio / r };
                        c.x = 0.0;
                        c.y = 0.0;
                    }
                }
                "reset_pos" => {
                    c.x = 0.0;
                    c.y = if c.text.is_some() { c.y.clamp(-0.0, 0.0) } else { 0.0 };
                    if c.text.is_none() {
                        c.scale = 1.0;
                        c.rotation = 0.0;
                        c.opacity = 1.0;
                        c.crop = [0.0; 4];
                    }
                }
                "reset_color" => {
                    c.brightness = 0.0;
                    c.contrast = 1.0;
                    c.saturation = 1.0;
                }
                _ => {}
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is shown can be typed back, and other ways to write it too.
    #[test]
    fn values_typed_are_read_as_they_are_shown() {
        for (p, v) in [
            (Prop::Scale, 1.25),
            (Prop::X, -0.4),
            (Prop::Rotation, -90.0),
            (Prop::FadeIn, 1.5),
            (Prop::Speed, 0.25),
            (Prop::Brightness, -0.1),
            (Prop::TextSize, 0.085),
        ] {
            assert!((p.read(&p.show(v)).unwrap() - v).abs() < 1e-9, "{p:?} {}", p.show(v));
        }
        assert_eq!(Prop::Opacity.read("40"), Some(0.4));
        assert_eq!(Prop::FadeOut.read(" 1,5 s"), Some(1.5));
        assert_eq!(Prop::Opacity.read("a lot"), None);
        assert_eq!(Prop::Opacity.read(""), None);
    }

    /// J: changing the frame rate keeps the playhead on the same moment (not on a whole second).
    #[test]
    fn the_playhead_keeps_its_time_when_the_rate_changes() {
        assert_eq!(frame_at_rate(45, 30, 60), 90);
        assert_eq!(frame_at_rate(45, 30, 25), 38);
        assert_eq!(frame_at_rate(90, 30, 24), 72);
        assert_eq!(frame_at_rate(0, 30, 60), 0);
        assert_eq!(frame_at_rate(7, 0, 30), 210, "a rate of 0 read from a damaged file counts as 1");
    }
}
