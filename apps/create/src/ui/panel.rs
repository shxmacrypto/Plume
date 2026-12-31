//! The right panel: the selected layer's properties, its adjustments, the looks; below, the layers.

use super::{
    App, Ct, Drag, Field, Hit, PANEL_W, Sg, Sl, Tab, Tg,
    bars::{align_items, shape_index, shape_names},
    draw, icons,
};
use crate::{
    engine::{
        doc::{Blend, Id, Kind, Layer, Look, Paint, Rgba, ShapeKind, TextAlign},
        img::IRect,
    },
    i18n::{fill, tr},
};
use plume_ui::{
    Align, Btn, Canvas, Font, PaintCx, Rect, Role, St, Tone, icons as ui_icons,
    parts::{BTN_H, FIELD_H, TITLE_H},
    rect,
};

pub const ADJ: [(&str, u8); 13] = [
    ("Exposure", 0),
    ("Brightness", 1),
    ("Contrast", 2),
    ("Saturation", 3),
    ("Vibrance", 4),
    ("Temperature", 5),
    ("Tint", 6),
    ("Black point", 7),
    ("White point", 8),
    ("Midtones", 9),
    ("Sharpen", 10),
    ("Blur", 11),
    ("Vignette", 12),
];

const WEIGHTS: [u16; 5] = [300, 400, 600, 700, 900];
const ROW: f32 = 46.0;

impl App {
    // ----- values behind the controls -----

    /// (value as shown, lowest, highest).
    pub fn slider_get(&self, sl: Sl) -> (f32, f32, f32) {
        let l = self.primary();
        let text = l.and_then(|l| if let Kind::Text(t) = &l.kind { Some(t) } else { None });
        let shape = l.and_then(|l| if let Kind::Shape(s) = &l.kind { Some(s) } else { None });
        let adj = l.map(|l| l.adj).unwrap_or_default();
        match sl {
            Sl::BrushSize => (self.set.brush_size, 1.0, 500.0),
            Sl::BrushHard => (self.set.brush_hardness * 100.0, 0.0, 100.0),
            Sl::BrushOpacity => (self.set.brush_opacity * 100.0, 1.0, 100.0),
            Sl::FillTol => (self.fill_tol * 100.0, 0.0, 100.0),
            Sl::CutoutTol => (self.cut_tol * 100.0, 0.0, 100.0),
            Sl::Opacity => (l.map_or(100.0, |l| l.opacity * 100.0), 0.0, 100.0),
            Sl::Rotation => (l.map_or(0.0, |l| l.xf.rot), -180.0, 180.0),
            Sl::Adj(k) => {
                let v = match k {
                    0 => adj.exposure * 100.0,
                    1 => adj.brightness * 100.0,
                    2 => adj.contrast * 100.0,
                    3 => adj.saturation * 100.0,
                    4 => adj.vibrance * 100.0,
                    5 => adj.temperature * 100.0,
                    6 => adj.tint * 100.0,
                    7 => adj.black * 200.0,
                    8 => (adj.white - 0.5) * 200.0,
                    9 => adj.gamma,
                    10 => adj.sharpen * 100.0,
                    11 => adj.blur * 100.0,
                    _ => adj.vignette * 100.0,
                };
                match k {
                    7 | 8 | 10 | 11 => (v, 0.0, 100.0),
                    9 => (v, 0.2, 3.0),
                    _ => (v, -100.0, 100.0),
                }
            }
            Sl::LookAmount => (adj.look_amount * 100.0, 0.0, 100.0),
            Sl::TextSize => (text.map_or(64.0, |t| t.size), 4.0, 800.0),
            Sl::TextSpacing => (text.map_or(0.0, |t| t.spacing), -20.0, 100.0),
            Sl::TextLine => (text.map_or(1.2, |t| t.line), 0.6, 3.0),
            Sl::OutlineW => (text.and_then(|t| t.outline).map_or(0.0, |o| o.1), 0.0, 40.0),
            Sl::ShadowBlur => (text.and_then(|t| t.shadow).map_or(0.0, |s| s.3), 0.0, 60.0),
            Sl::ShadowY => (text.and_then(|t| t.shadow).map_or(0.0, |s| s.2), -60.0, 60.0),
            Sl::StrokeW => (shape.map_or(0.0, |s| s.stroke_w), 0.0, 100.0),
            Sl::Radius => (shape.map_or(0.0, |s| s.radius), 0.0, 500.0),
            Sl::GradAngle => (
                shape.and_then(|s| s.fill).map_or(0.0, |f| match f {
                    Paint::Linear(_, _, a) => a,
                    _ => 0.0,
                }),
                0.0,
                360.0,
            ),
            Sl::Straighten => (self.crop.map_or(0.0, |c| c.angle), -45.0, 45.0),
            Sl::ExportQuality => (
                match &self.dialog {
                    Some(super::Dialog::Export { quality, .. }) => *quality as f32,
                    _ => 90.0,
                },
                1.0,
                100.0,
            ),
        }
    }

    pub fn slider_text(&self, sl: Sl, v: f32) -> String {
        match sl {
            Sl::BrushSize | Sl::TextSize | Sl::OutlineW | Sl::ShadowBlur | Sl::ShadowY | Sl::StrokeW | Sl::Radius | Sl::TextSpacing => {
                format!("{} px", v.round())
            }
            Sl::Rotation | Sl::GradAngle | Sl::Straighten if v.fract() == 0.0 => format!("{v:.0}°"),
            Sl::Rotation | Sl::GradAngle | Sl::Straighten => format!("{v:.1}°"),
            Sl::TextLine => format!("{v:.2}"),
            Sl::Adj(9) => format!("{v:.2}"),
            Sl::Adj(_) => {
                let r = v.round();
                if r > 0.0 && !matches!(sl, Sl::Adj(7 | 8 | 10 | 11)) { format!("+{r}") } else { format!("{r}") }
            }
            _ => format!("{} %", v.round()),
        }
    }

    /// Does the slider change the document (an undo step)?
    pub fn slider_on_doc(sl: Sl) -> bool {
        !matches!(sl, Sl::BrushSize | Sl::BrushHard | Sl::BrushOpacity | Sl::FillTol | Sl::CutoutTol | Sl::Straighten | Sl::ExportQuality)
    }

    pub fn slider_set(&mut self, sl: Sl, v: f32) {
        let (_, lo, hi) = self.slider_get(sl);
        let v = v.clamp(lo, hi);
        let mut ids = self.sel.clone();
        let mut refit = vec![];
        match sl {
            Sl::BrushSize => self.set.brush_size = v.round().max(1.0),
            Sl::BrushHard => self.set.brush_hardness = v / 100.0,
            Sl::BrushOpacity => self.set.brush_opacity = v / 100.0,
            Sl::FillTol => self.fill_tol = v / 100.0,
            Sl::CutoutTol => self.cut_tol = v / 100.0,
            Sl::Straighten => {
                if let Some(c) = &mut self.crop {
                    c.angle = v;
                    c.settle(self.doc.w as f32, self.doc.h as f32);
                }
            }
            Sl::ExportQuality => {
                if let Some(super::Dialog::Export { quality, .. }) = &mut self.dialog {
                    *quality = v.round() as u32;
                }
            }
            _ => {
                // (a locked layer keeps its place and its turn)
                if sl == Sl::Rotation {
                    ids.retain(|id| self.doc.find(*id).is_some_and(|l| !l.locked));
                }
                if ids.is_empty() {
                    return;
                }
                for id in ids {
                    let Some(l) = self.doc.find_mut(id) else { continue };
                    match sl {
                        Sl::Opacity => l.opacity = v / 100.0,
                        Sl::Rotation => {
                            if l.is_group() {
                                let f = l.frame();
                                let d = v - l.xf.rot;
                                l.rotate_about(f.cx, f.cy, d);
                                l.xf.rot = v;
                            } else {
                                l.xf.rot = v;
                            }
                        }
                        Sl::Adj(k) => {
                            let a = &mut l.adj;
                            match k {
                                0 => a.exposure = v / 100.0,
                                1 => a.brightness = v / 100.0,
                                2 => a.contrast = v / 100.0,
                                3 => a.saturation = v / 100.0,
                                4 => a.vibrance = v / 100.0,
                                5 => a.temperature = v / 100.0,
                                6 => a.tint = v / 100.0,
                                7 => a.black = (v / 200.0).min(a.white - 0.02),
                                8 => a.white = (0.5 + v / 200.0).max(a.black + 0.02),
                                9 => a.gamma = v,
                                10 => a.sharpen = v / 100.0,
                                11 => a.blur = v / 100.0,
                                _ => a.vignette = v / 100.0,
                            }
                        }
                        Sl::LookAmount => l.adj.look_amount = v / 100.0,
                        _ => {}
                    }
                    if let Kind::Text(t) = &mut l.kind {
                        match sl {
                            Sl::TextSize => t.size = v,
                            Sl::TextSpacing => t.spacing = v,
                            Sl::TextLine => t.line = v,
                            Sl::OutlineW => {
                                let c = t.outline.map_or(Rgba::BLACK, |o| o.0);
                                t.outline = (v > 0.0).then_some((c, v));
                            }
                            Sl::ShadowBlur => {
                                if let Some(s) = &mut t.shadow {
                                    s.3 = v;
                                }
                            }
                            Sl::ShadowY => {
                                if let Some(s) = &mut t.shadow {
                                    s.2 = v;
                                }
                            }
                            _ => {}
                        }
                        if matches!(sl, Sl::TextSize | Sl::TextSpacing | Sl::TextLine) {
                            refit.push(l.id);
                        }
                    }
                    if let Kind::Shape(s) = &mut l.kind {
                        match sl {
                            Sl::StrokeW => s.stroke_w = v,
                            Sl::Radius => s.radius = v,
                            Sl::GradAngle => {
                                if let Some(Paint::Linear(_, _, a)) = &mut s.fill {
                                    *a = v;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                self.touch();
            }
        }
        for id in refit {
            self.refit_text(id);
        }
    }

    pub fn colour_get(&self, ct: Ct) -> Rgba {
        let l = self.primary();
        match (ct, l.map(|l| &l.kind)) {
            (Ct::Brush, _) => self.colour,
            (Ct::Text, Some(Kind::Text(t))) => t.color,
            (Ct::Outline, Some(Kind::Text(t))) => t.outline.map_or(Rgba::BLACK, |o| o.0),
            (Ct::Shadow, Some(Kind::Text(t))) => t.shadow.map_or(Rgba([0, 0, 0, 140]), |s| s.0),
            (Ct::Fill, Some(Kind::Shape(s))) => s.fill.map_or(self.colour, |f| f.first()),
            (Ct::Fill2, Some(Kind::Shape(s))) => match s.fill {
                Some(Paint::Linear(_, b, _)) => b,
                _ => Rgba::WHITE,
            },
            (Ct::Stroke, Some(Kind::Shape(s))) => s.stroke.unwrap_or(Rgba::BLACK),
            _ => self.colour,
        }
    }

    pub fn colour_set(&mut self, ct: Ct, c: Rgba) {
        if ct == Ct::Brush {
            self.colour = c;
            return;
        }
        // (one more colour chosen in the picker after an undo is a change of its own)
        if self.field_before.is_none() {
            self.field_before = Some(self.doc.clone());
        }
        let ids = self.sel.clone();
        for id in ids {
            let Some(l) = self.doc.find_mut(id) else { continue };
            match (&mut l.kind, ct) {
                (Kind::Text(t), Ct::Text) => t.color = c,
                (Kind::Text(t), Ct::Outline) => t.outline = Some((c, t.outline.map_or(4.0, |o| o.1))),
                (Kind::Text(t), Ct::Shadow) => {
                    if let Some(s) = &mut t.shadow {
                        s.0 = c;
                    }
                }
                (Kind::Shape(s), Ct::Fill) => {
                    s.fill = Some(match s.fill {
                        Some(Paint::Linear(_, b, a)) => Paint::Linear(c, b, a),
                        _ => Paint::Solid(c),
                    })
                }
                (Kind::Shape(s), Ct::Fill2) => {
                    if let Some(Paint::Linear(a, _, ang)) = s.fill {
                        s.fill = Some(Paint::Linear(a, c, ang));
                    }
                }
                (Kind::Shape(s), Ct::Stroke) => s.stroke = Some(c),
                _ => {}
            }
        }
        self.touch();
    }

    pub fn toggle(&mut self, tg: Tg) {
        match tg {
            Tg::Grid => self.set.grid = !self.set.grid,
            Tg::Rulers => {
                self.set.rulers = !self.set.rulers;
            }
            Tg::Snap => self.set.snap = !self.set.snap,
            Tg::SeeMask => self.see_mask = !self.see_mask,
            _ => {
                let ids = self.sel.clone();
                let mut refit = vec![];
                self.change("toggle", |d| {
                    for id in ids {
                        let Some(l) = d.find_mut(id) else { continue };
                        if tg == Tg::MaskOn {
                            if let Some(m) = &mut l.mask {
                                m.on = !m.on;
                            }
                            continue;
                        }
                        match &mut l.kind {
                            Kind::Text(t) => {
                                match tg {
                                    Tg::Italic => t.italic = !t.italic,
                                    Tg::Outline => t.outline = if t.outline.is_some() { None } else { Some((Rgba::BLACK, (t.size / 16.0).max(1.0).round())) },
                                    Tg::Shadow => {
                                        t.shadow = if t.shadow.is_some() {
                                            None
                                        } else {
                                            Some((Rgba([0, 0, 0, 150]), 0.0, (t.size / 14.0).round().max(2.0), (t.size / 8.0).round().max(2.0)))
                                        }
                                    }
                                    _ => {}
                                }
                                refit.push(l.id);
                            }
                            Kind::Shape(s) => match tg {
                                Tg::FillOn => s.fill = if s.fill.is_some() { None } else { Some(Paint::Solid(Rgba::hex(0xdb2b9a))) },
                                Tg::StrokeOn => {
                                    s.stroke = if s.stroke.is_some() { None } else { Some(Rgba::BLACK) };
                                    if s.stroke_w <= 0.0 {
                                        s.stroke_w = 6.0;
                                    }
                                }
                                Tg::Gradient => {
                                    s.fill = match s.fill {
                                        Some(Paint::Linear(a, _, _)) => Some(Paint::Solid(a)),
                                        Some(Paint::Solid(a)) => Some(Paint::Linear(a, Rgba::hex(0xff8a3d), 90.0)),
                                        None => Some(Paint::Linear(Rgba::hex(0xdb2b9a), Rgba::hex(0xff8a3d), 90.0)),
                                    }
                                }
                                _ => {}
                            },
                            _ => {}
                        }
                    }
                });
                for id in refit {
                    self.refit_text(id);
                }
            }
        }
        if matches!(tg, Tg::Grid | Tg::Rulers | Tg::Snap) {
            self.set.save();
        }
    }

    pub fn segment(&mut self, sg: Sg, i: usize, cx: &mut plume_ui::Cx) {
        match sg {
            Sg::SelMode => self.sel_mode = [super::SelMode::Rect, super::SelMode::Ellipse, super::SelMode::Lasso][i.min(2)],
            Sg::CloneMode => self.heal = i == 1,
            Sg::CutMode => self.cut_restore = i == 1,
            Sg::PaintOn => self.mask_paint = i == 1,
            Sg::NewShape => self.new_shape = [ShapeKind::Rect, ShapeKind::Ellipse, ShapeKind::Line, ShapeKind::Arrow][i.min(3)],
            Sg::Tab => {
                self.tab = [Tab::Layer, Tab::Adjust, Tab::Looks][i.min(2)];
                self.panel_scroll = 0.0;
            }
            Sg::Theme => self.act(super::Act::Theme(["system", "dark", "light"][i.min(2)]), cx),
            Sg::Format => {
                if let Some(super::Dialog::Export { format, .. }) = &mut self.dialog {
                    *format = [crate::wic::Format::Png, crate::wic::Format::Jpeg, crate::wic::Format::Webp][i.min(2)];
                }
            }
            Sg::ExportSize => {
                let k = [0.5, 1.0, 2.0][i.min(2)];
                let (dw, dh) = (self.doc.w, self.doc.h);
                if let Some(super::Dialog::Export { w, h, .. }) = &mut self.dialog {
                    (*w, *h) = crate::engine::project::export_size(dw, dh, (dw as f32 * k).round() as u32, false);
                }
            }
            Sg::CropRatio => {
                if let Some(c) = &mut self.crop {
                    c.ratio = i;
                    c.settle(self.doc.w as f32, self.doc.h as f32);
                }
            }
            Sg::ShapeKind | Sg::Weight | Sg::Align => {
                let ids = self.sel.clone();
                let mut refit = vec![];
                self.change("style", |d| {
                    for id in ids {
                        let Some(l) = d.find_mut(id) else { continue };
                        match (&mut l.kind, sg) {
                            (Kind::Shape(s), Sg::ShapeKind) => {
                                let k = [ShapeKind::Rect, ShapeKind::Ellipse, ShapeKind::Line, ShapeKind::Arrow][i.min(3)];
                                if matches!(k, ShapeKind::Line | ShapeKind::Arrow) && s.stroke.is_none() {
                                    s.stroke = s.fill.map(|f| f.first());
                                }
                                if matches!(k, ShapeKind::Rect | ShapeKind::Ellipse) && s.fill.is_none() && s.stroke.is_none() {
                                    s.fill = Some(Paint::Solid(Rgba::hex(0xdb2b9a)));
                                }
                                s.kind = k;
                            }
                            (Kind::Text(t), Sg::Weight) => {
                                t.weight = WEIGHTS[i.min(4)];
                                refit.push(l.id);
                            }
                            (Kind::Text(t), Sg::Align) => t.align = [TextAlign::Left, TextAlign::Center, TextAlign::Right][i.min(2)],
                            _ => {}
                        }
                    }
                });
                for id in refit {
                    self.refit_text(id);
                }
            }
        }
    }

    // ----- painting -----

    /// How high the layers' part of the panel is.
    fn layers_h(&self) -> f32 {
        ((self.size.1 - TITLE_H) * 0.46).clamp(230.0, 460.0)
    }

    pub fn paint_panel(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let p = self.pal.clone();
        let x0 = cx.w - PANEL_W;
        let top = TITLE_H;
        let full = rect(x0, top, PANEL_W, cx.h - top);
        c.fill(full, p.side);
        c.vline(x0, top, full.h, p.line);
        self.hits.add(full, Hit::PanelArea);
        let pad = 16.0;
        let w = PANEL_W - 2.0 * pad;
        let tabs = rect(x0 + pad, top + 8.0, w, BTN_H);
        let ti = match self.tab {
            Tab::Layer => 0,
            Tab::Adjust => 1,
            Tab::Looks => 2,
        };
        self.segmented(c, tabs, &[tr("Layer"), tr("Adjust"), tr("Looks")], ti, Sg::Tab);
        // properties: the upper part, scrolling
        let ly = cx.h - self.layers_h();
        let props = rect(x0 + 1.0, tabs.bottom() + 8.0, PANEL_W - 1.0, ly - tabs.bottom() - 8.0);
        self.panel_h = props.h;
        c.clip(props);
        let mark = self.hits.iter().count();
        let y0 = props.y + 8.0 - self.panel_scroll;
        let used = match self.tab {
            Tab::Layer => self.paint_props(c, x0 + pad, y0, w),
            Tab::Adjust => self.paint_adjust(c, x0 + pad, y0, w),
            Tab::Looks => self.paint_looks(c, x0 + pad, y0, w),
        };
        c.unclip();
        // what scrolled out of view is not clickable
        let all: Vec<(Rect, Hit)> = self.hits.iter().cloned().collect();
        self.hits.clear();
        for (i, (r, h)) in all.into_iter().enumerate() {
            let r = if i >= mark { r.intersect(&props) } else { r };
            if !r.is_empty() {
                self.hits.add(r, h);
            }
        }
        let content = used - y0 + 16.0;
        self.panel_scroll = self.panel_scroll.min((content - props.h).max(0.0));
        c.scroll_bar(props, content, self.panel_scroll, St::default(), &"panel");
        // the layers
        c.hline(x0, ly, PANEL_W, p.line);
        self.paint_layers(c, rect(x0, ly, PANEL_W, cx.h - ly));
    }

    /// A sentence. Returns the height it took, with the space under it.
    fn words(&self, c: &mut Canvas, x: f32, y: f32, w: f32, s: &str) -> f32 {
        let h = c.text_height(s, w, Font::Small);
        c.text_block(s, rect(x, y, w, h), Font::Small, self.pal.t3);
        h + 12.0
    }

    /// A switch, with a colour beside it while it is on.
    fn switch_colour(&mut self, c: &mut Canvas, (x, y, w): (f32, f32, f32), label: &str, tg: Tg, colour: Option<(Rgba, Ct)>) -> f32 {
        let h = self.switch(c, rect(x, y, w, 28.0), label, colour.is_some(), tg);
        if let Some((col, ct)) = colour {
            self.swatch(c, rect(x + w - 92.0, y + 2.0, 36.0, 24.0), label, col, ct);
        }
        h
    }

    fn paint_props(&mut self, c: &mut Canvas, x: f32, mut y: f32, w: f32) -> f32 {
        let p = self.pal.clone();
        if self.sel.len() > 1 {
            y += self.section(c, x, y, w, &fill(tr("{a} layers"), &[&self.sel.len().to_string()]));
            y = self.paint_align(c, x, y, w);
            let half = (w - 8.0) / 2.0;
            self.pill_icon(c, rect(x, y, half, BTN_H), &icons::GROUP, tr("Group"), false, Hit::Act(super::Act::Group));
            self.pill_icon(c, rect(x + half + 8.0, y, half, BTN_H), &icons::FLIP_H, tr("Flip"), false, Hit::Act(super::Act::FlipH));
            return y + 46.0;
        }
        let Some(l) = self.primary().cloned() else {
            y += self.section(c, x, y, w, tr("Canvas"));
            let size = fill(tr("{a} × {b} pixels"), &[&self.doc.w.to_string(), &self.doc.h.to_string()]);
            c.text(&size, rect(x, y - 4.0, w, 20.0), Font::Body, p.t2, Align::Left);
            y += 28.0;
            self.pill(c, rect(x, y, w, BTN_H), tr("Change the canvas size…"), false, Hit::Act(super::Act::CanvasSize));
            y += BTN_H + 8.0;
            // the two quarter turns side by side, or one under the other where their words are too long for that
            let turns = [(&icons::TURN_LEFT, tr("Turn left"), false), (&icons::TURN_RIGHT, tr("Turn right"), true)];
            let half = (w - 8.0) / 2.0;
            let aside = turns.iter().all(|(icon, name, _)| c.btn_w(&Btn::new(name).icon(icon)) <= half);
            for (icon, name, right) in turns {
                let at = if !aside {
                    rect(x, y, w, BTN_H)
                } else if right {
                    rect(x + half + 8.0, y, half, BTN_H)
                } else {
                    rect(x, y, half, BTN_H)
                };
                self.pill_icon(c, at, icon, name, false, Hit::Act(super::Act::Turn(right)));
                y += if aside || right { 0.0 } else { BTN_H + 8.0 };
            }
            y += BTN_H + 16.0;
            return y + self.words(c, x, y, w, tr("Click a layer on the canvas or in the list below to change it."));
        };
        // name
        let editing_name = self.field == Some(Field::LayerName(l.id));
        self.field_box(c, rect(x, y, w, FIELD_H), tr("Layer"), if editing_name { "" } else { &l.name }, Field::LayerName(l.id));
        y += FIELD_H + 16.0;
        match &l.kind {
            Kind::Text(t) => {
                let tb = rect(x, y, w, 72.0);
                let hit = Hit::Field(Field::LayerText(l.id));
                let editing = self.field == Some(Field::LayerText(l.id));
                c.field(tb, tr("Text"), editing, self.st(&hit), &hit);
                if !editing {
                    c.clip(tb.inset(6.0));
                    c.text_block(&t.text, tb.inset(10.0), Font::Body, p.t1);
                    c.unclip();
                }
                self.hits.add(tb, hit);
                y += 82.0;
                // font and colour
                let fr = rect(x, y, w - 46.0, BTN_H);
                c.drop(fr, tr("Search fonts"), &t.font, self.st(&Hit::FontMenu).on(matches!(self.popup, Some(super::Popup::Fonts { .. }))), &Hit::FontMenu);
                self.hits.add(fr, Hit::FontMenu);
                self.swatch(c, rect(x + w - 36.0, y + 2.0, 36.0, 28.0), tr("Colour"), t.color, Ct::Text);
                y += BTN_H + 10.0;
                let wi = WEIGHTS.iter().position(|v| *v >= t.weight).unwrap_or(4);
                self.segmented(c, rect(x, y, w, BTN_H), &[tr("Thin"), tr("Regular"), tr("Semi"), tr("Bold"), tr("Black")], wi, Sg::Weight);
                y += BTN_H + 10.0;
                let ai = match t.align {
                    TextAlign::Left => 0,
                    TextAlign::Center => 1,
                    TextAlign::Right => 2,
                };
                let items = [(&icons::TA_LEFT, tr("Align left")), (&icons::TA_CENTER, tr("Centre across")), (&icons::TA_RIGHT, tr("Align right"))];
                self.segmented_icons(c, rect(x, y, w - 46.0, BTN_H), &items, ai, Sg::Align);
                self.icon_btn(c, &icons::ITALIC, rect(x + w - 34.0, y, BTN_H, BTN_H), tr("Italic"), Hit::Toggle(Tg::Italic), t.italic);
                y += BTN_H + 14.0;
                y += self.slider(c, x, y, w, tr("Size"), Sl::TextSize);
                y += self.slider(c, x, y, w, tr("Letter spacing"), Sl::TextSpacing);
                y += self.slider(c, x, y, w, tr("Line height"), Sl::TextLine);
                y += self.switch_colour(c, (x, y, w), tr("Outline"), Tg::Outline, t.outline.map(|o| (o.0, Ct::Outline)));
                if t.outline.is_some() {
                    y += self.slider(c, x, y, w, tr("Outline width"), Sl::OutlineW);
                }
                y += self.switch_colour(c, (x, y, w), tr("Shadow"), Tg::Shadow, t.shadow.map(|s| (s.0, Ct::Shadow)));
                if t.shadow.is_some() {
                    y += self.slider(c, x, y, w, tr("Shadow softness"), Sl::ShadowBlur);
                    y += self.slider(c, x, y, w, tr("Shadow distance"), Sl::ShadowY);
                }
            }
            Kind::Shape(s) => {
                self.segmented_icons(c, rect(x, y, w, BTN_H), &shape_names(), shape_index(s.kind), Sg::ShapeKind);
                y += BTN_H + 12.0;
                let lineish = matches!(s.kind, ShapeKind::Line | ShapeKind::Arrow);
                if !lineish {
                    y += self.switch_colour(c, (x, y, w), tr("Fill"), Tg::FillOn, s.fill.map(|f| (f.first(), Ct::Fill)));
                    if let Some(f) = s.fill {
                        let second = if let Paint::Linear(_, b, _) = f { Some((b, Ct::Fill2)) } else { None };
                        y += self.switch_colour(c, (x, y, w), tr("Gradient"), Tg::Gradient, second);
                        if second.is_some() {
                            y += self.slider(c, x, y, w, tr("Gradient angle"), Sl::GradAngle);
                        }
                    }
                }
                let label = if lineish { tr("Colour") } else { tr("Outline") };
                y += self.switch_colour(c, (x, y, w), label, Tg::StrokeOn, s.stroke.map(|sc| (sc, Ct::Stroke)));
                if s.stroke.is_some() || lineish {
                    y += self.slider(c, x, y, w, tr("Thickness"), Sl::StrokeW);
                }
                if s.kind == ShapeKind::Rect {
                    y += self.slider(c, x, y, w, tr("Corner radius"), Sl::Radius);
                }
            }
            Kind::Image(_) => {
                self.pill_icon(c, rect(x, y, w, BTN_H), &icons::WAND, tr("Remove background"), false, Hit::Act(super::Act::RemoveBg));
                y += BTN_H + 10.0;
                y += self.words(c, x, y, w, tr("Works best on a subject in front of a plain background. Not AI: it reads the colours at the edges."));
            }
            Kind::Group(_) => {
                self.pill_icon(c, rect(x, y, w, BTN_H), &icons::GROUP, tr("Ungroup"), false, Hit::Act(super::Act::Ungroup));
                y += BTN_H + 14.0;
            }
        }
        y += self.slider(c, x, y, w, tr("Rotation"), Sl::Rotation);
        // turned over, brought to the front or the back; then lined up
        let b = (w - 3.0 * 6.0) / 4.0;
        let items: [(&plume_ui::icons::Icon, &str, super::Act); 4] = [
            (&icons::FLIP_H, tr("Flip left to right"), super::Act::FlipH),
            (&icons::FLIP_V, tr("Flip upside down"), super::Act::FlipV),
            (&icons::TO_FRONT, tr("Bring to front"), super::Act::ToTop),
            (&icons::TO_BACK, tr("Send to back"), super::Act::ToBottom),
        ];
        for (i, (ic, name, a)) in items.into_iter().enumerate() {
            let hit = Hit::Act(a);
            let r = rect(x + i as f32 * (b + 6.0), y, b, BTN_H);
            c.btn(r, &Btn::round(ic, name).tone(Tone::Plain), self.st(&hit), &hit);
            self.hits.add(r, hit);
        }
        y += BTN_H + 8.0;
        // (the Move tool has the same buttons in its bar)
        if self.tool != super::Tool::Move {
            y = self.paint_align(c, x, y, w);
        }
        if !l.is_group() {
            y += 8.0;
            y += self.section(c, x, y, w, tr("Mask"));
            match &l.mask {
                None => {
                    let label = if self.selection.is_some() { tr("Add a mask from the selection") } else { tr("Add a mask") };
                    self.pill_icon(c, rect(x, y, w, BTN_H), &icons::MASK, label, false, Hit::Act(super::Act::MaskAdd));
                    y += BTN_H + 12.0;
                }
                Some(mk) => {
                    let on = mk.on;
                    if self.on_mask() && matches!(self.tool, super::Tool::Brush | super::Tool::Eraser) {
                        y += self.words(c, x, y, w, tr("The brush (B) shows the layer, the eraser (E) hides it."));
                    } else {
                        self.pill_icon(c, rect(x, y, w, BTN_H), &icons::BRUSH, tr("Paint the mask"), false, Hit::Act(super::Act::MaskPaint));
                        y += BTN_H + 10.0;
                    }
                    y += self.switch(c, rect(x, y, w, 28.0), tr("See the mask"), self.see_mask, Tg::SeeMask);
                    y += self.switch(c, rect(x, y, w, 28.0), tr("Mask on"), on, Tg::MaskOn);
                    let half = (w - 8.0) / 2.0;
                    self.pill_icon(c, rect(x, y, half, BTN_H), &icons::INVERT, tr("Invert"), false, Hit::Act(super::Act::MaskInvert));
                    self.pill_icon(c, rect(x + half + 8.0, y, half, BTN_H), &ui_icons::TRASH, tr("Delete"), false, Hit::Act(super::Act::MaskDelete));
                    y += BTN_H + 12.0;
                }
            }
        }
        y
    }

    fn paint_align(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let n = if self.sel.len() > 2 { 8 } else { 6 };
        let b = (w - (n - 1) as f32 * 4.0) / n as f32;
        for (i, (ic, name, a)) in align_items().into_iter().take(n).enumerate() {
            // (in the Move tool's bar already: these say the same with another id)
            let hit = Hit::Act(a);
            let r = rect(x + i as f32 * (b + 4.0), y, b, BTN_H);
            c.btn(r, &Btn::round(ic, name), self.st(&hit), &("panel", &hit));
            self.hits.add(r, hit);
        }
        y + 42.0
    }

    fn paint_adjust(&mut self, c: &mut Canvas, x: f32, mut y: f32, w: f32) -> f32 {
        let Some(l) = self.primary().cloned() else {
            return y + self.words(
                c,
                x,
                y,
                w,
                tr("Select a layer to adjust it. Adjustments never change the layer itself: change them or reset them at any time."),
            );
        };
        let groups: [(&str, &[usize]); 4] = [("Tone", &[0, 1, 2]), ("Colour", &[3, 4, 5, 6]), ("Levels", &[7, 8, 9]), ("Details", &[10, 11, 12])];
        for (title, ks) in groups {
            y += self.section(c, x, y, w, tr(title));
            for k in ks {
                let (label, id) = ADJ[*k];
                y += self.slider(c, x, y, w, tr(label), Sl::Adj(id));
            }
            y += 6.0;
        }
        if !(crate::engine::doc::Adjust { look: Look::None, ..l.adj }).is_identity() {
            self.pill_icon(c, rect(x, y, w, BTN_H), &icons::UNDO, tr("Reset adjustments"), false, Hit::Act(super::Act::ResetAdjust));
            y += BTN_H + 12.0;
        }
        y
    }

    fn paint_looks(&mut self, c: &mut Canvas, x: f32, mut y: f32, w: f32) -> f32 {
        let p = self.pal.clone();
        let Some(l) = self.primary().cloned() else {
            return y + self.words(c, x, y, w, tr("Select a layer (a photo works best) to give it a look in one click."));
        };
        y += self.slider(c, x, y, w, tr("Strength"), Sl::LookAmount);
        self.ensure_looks(c, &l);
        let cols = 2;
        let tw = (w - 10.0) / cols as f32;
        let th = (tw * 0.68).round();
        let mut all = vec![Look::None];
        all.extend(Look::ALL);
        for (i, look) in all.iter().enumerate() {
            let r = rect(x + (i % cols) as f32 * (tw + 10.0), y + (i / cols) as f32 * (th + 32.0), tw, th);
            let on = l.adj.look == *look;
            let hit = Hit::Look(*look);
            c.fill_round(r, 10.0, p.fill);
            if let Some((_, _, bmps)) = &self.looks
                && let Some((_, b)) = bmps.iter().find(|(lk, _)| lk == look)
            {
                draw::cover(c, &b.clone(), r, 10.0);
            }
            c.note(r, Role::Item, tr(look.label()), self.st(&hit).on(on), &hit);
            if on {
                c.stroke_round(r.inset(-2.0), 12.0, p.accent, 2.5);
            } else if self.hovered(&hit) {
                c.stroke_round(r, 10.0, p.t2, 1.5);
            }
            let ink = if on { p.ink } else { p.t2 };
            c.text(tr(look.label()), rect(r.x, r.bottom() + 4.0, tw, 20.0), if on { Font::SmallBold } else { Font::Small }, ink, Align::Center);
            self.hits.add(rect(r.x, r.y, tw, th + 24.0), hit);
        }
        y + all.len().div_ceil(cols) as f32 * (th + 32.0)
    }

    /// Small previews of the document with each look on the selected layer.
    fn ensure_looks(&mut self, c: &mut Canvas, l: &Layer) {
        if self.drag.is_some() || self.looks.as_ref().is_some_and(|(v, id, _)| *v == self.ver && *id == l.id) {
            return;
        }
        let rt = c.target();
        let px = 150.0 * c.scale();
        let s = px / self.doc.w.max(self.doc.h) as f32;
        let region = IRect::new(0, 0, (self.doc.w as f32 * s).ceil() as i32, (self.doc.h as f32 * s).ceil() as i32);
        let mut out = vec![];
        let mut all = vec![Look::None];
        all.extend(Look::ALL);
        for look in all {
            let mut d = self.doc.clone();
            if let Some(t) = d.find_mut(l.id) {
                t.adj.look = look;
                t.adj.look_amount = 1.0;
            }
            let b = self.renderer.render(&d, s, region);
            // on a neutral board: see-through parts show grey
            let mut bg = b.clone();
            for p in &mut bg.px {
                let k = 1.0 - p[3];
                *p = [p[0] + 0.5 * k, p[1] + 0.5 * k, p[2] + 0.5 * k, 1.0];
            }
            if let Some(bmp) = draw::bitmap(&rt, region.w as u32, region.h as u32, &bg.to_bgra()) {
                out.push((look, bmp));
            }
        }
        self.looks = Some((self.ver, l.id, out));
    }

    // ----- the layers list -----

    /// Rows shown: (layer, depth), top layer first.
    pub fn layer_rows(&self) -> Vec<(Id, usize)> {
        fn go(v: &[Layer], depth: usize, out: &mut Vec<(Id, usize)>) {
            for l in v.iter().rev() {
                out.push((l.id, depth));
                if l.is_group() && l.open {
                    go(l.children(), depth + 1, out);
                }
            }
        }
        let mut out = vec![];
        go(&self.doc.layers, 0, &mut out);
        out
    }

    pub fn layers_list_rect(&self) -> Rect {
        let (w, h) = self.size;
        let layers_h = self.layers_h();
        let y = h - layers_h;
        rect(w - PANEL_W, y + 84.0, PANEL_W, layers_h - 84.0)
    }

    fn paint_layers(&mut self, c: &mut Canvas, area: Rect) {
        let p = self.pal.clone();
        let x = area.x + 16.0;
        let w = area.w - 32.0;
        c.text(tr("Layers"), rect(x, area.y + 8.0, 100.0, 28.0), Font::Title, p.t1, Align::Left);
        let some = !self.sel.is_empty();
        let btns: [(&plume_ui::icons::Icon, String, super::Act, bool); 5] = [
            (&icons::TEXT, tr("Add a text").into(), super::Act::AddText, true),
            (&icons::SHAPES, tr("Add a shape").into(), super::Act::AddShape, true),
            (&icons::IMAGE, tr("Place a photo…").into(), super::Act::Place, true),
            (&ui_icons::COPY, format!("{} (Ctrl+J)", tr("Duplicate")), super::Act::Duplicate, some),
            (&ui_icons::TRASH, format!("{} (Del)", tr("Delete the layer")), super::Act::Delete, some),
        ];
        const S: f32 = 28.0;
        let mut bx = area.right() - 12.0 - 5.0 * (S + 2.0);
        for (ic, name, a, can) in btns {
            let hit = Hit::Act(a);
            let r = rect(bx, area.y + 8.0, S, S);
            c.btn(r, &Btn::round(ic, &name), self.st(&hit).off(!can), &hit);
            if can {
                self.hits.add(r, hit);
            }
            bx += S + 2.0;
        }
        // how the selected layer is laid over the others
        let mid = area.y + 58.0;
        if let Some(l) = self.primary() {
            let label = tr(l.blend.label());
            let bw = 118.0;
            let br = rect(x, mid - 14.0, bw, S);
            c.drop(br, tr("Blend"), label, self.st(&Hit::BlendMenu).on(matches!(self.popup, Some(super::Popup::Blend(_)))), &Hit::BlendMenu);
            self.hits.add(br, Hit::BlendMenu);
            self.mini_slider(c, (x + bw + 8.0, mid, w - bw - 8.0), tr("Opacity"), false, Sl::Opacity);
        } else {
            c.text(tr("No layer selected"), rect(x, mid - 14.0, w, S), Font::Small, p.t3, Align::Left);
        }
        let list = self.layers_list_rect();
        c.hline(area.x, list.y - 4.0, area.w, p.line);
        self.hits.add(list, Hit::LayersArea);
        let rows = self.layer_rows();
        let content = rows.len() as f32 * ROW + 8.0;
        self.layers_scroll = self.layers_scroll.clamp(0.0, (content - list.h).max(0.0));
        c.clip(list);
        let rt = c.target();
        let mut made = 0;
        let mut pending = false;
        let stop = rows.iter().position(|r| self.sel.first() == Some(&r.0)).unwrap_or(0);
        for (i, (id, depth)) in rows.iter().enumerate() {
            let r = rect(list.x + 8.0, list.y + i as f32 * ROW - self.layers_scroll, list.w - 16.0, ROW - 2.0);
            if r.bottom() < list.y || r.y > list.bottom() {
                continue;
            }
            let Some(l) = self.doc.find(*id).cloned() else { continue };
            let on = self.sel.contains(id);
            let ids = [Hit::LayerRow(*id), Hit::LayerEye(*id), Hit::LayerLock(*id), Hit::LayerOpen(*id)];
            let hot = ids.iter().any(|h| self.hovered(h));
            c.list_row(r, &l.name, St { hot, on, ..St::default() }, i == stop, &ids[0]);
            let vis = |q: Rect| q.intersect(&list);
            self.hits.add(vis(r), ids[0].clone());
            let mut cx0 = r.x + 4.0 + *depth as f32 * 14.0;
            let small = |x: f32| rect(x, r.y + (r.h - 26.0) / 2.0, 26.0, 26.0);
            let eye = small(cx0);
            let (icon, name) = if l.visible { (&icons::EYE, tr("Hide")) } else { (&icons::EYE_OFF, tr("Show")) };
            c.btn(eye, &Btn::round(icon, name), self.st(&ids[1]), &ids[1]);
            self.hits.add(vis(eye), ids[1].clone());
            cx0 += 28.0;
            if l.is_group() {
                let chev = small(cx0);
                let (icon, name) = if l.open { (&ui_icons::CHEVRON_DOWN, tr("Close the group")) } else { (&ui_icons::CHEVRON_RIGHT, tr("Open the group")) };
                c.btn(chev, &Btn::round(icon, name), self.st(&ids[3]), &ids[3]);
                self.hits.add(vis(chev), ids[3].clone());
                cx0 += 26.0;
            }
            // the thumbnail
            let tr_ = rect(cx0 + 2.0, r.y + (r.h - 34.0) / 2.0, 34.0, 34.0);
            draw::checker(c, tr_, 5.0, p.dark);
            let fresh = self.thumbs.get(id).is_some_and(|(v, _)| *v == self.ver);
            if !fresh && self.drag.is_none() && made < 8 {
                made += 1;
                if let Some(b) = self.make_thumb(&rt, &l, c.scale()) {
                    self.thumbs.insert(*id, (self.ver, b));
                }
            } else if !fresh {
                pending = true;
            }
            if let Some((_, b)) = self.thumbs.get(id) {
                let b = b.clone();
                let size = unsafe { b.GetSize() };
                let k = (tr_.w / size.width).min(tr_.h / size.height);
                let (iw, ih) = (size.width * k, size.height * k);
                let dim = if l.visible { 1.0 } else { 0.4 };
                draw::bitmap_at(c, &b, rect(tr_.x + (tr_.w - iw) / 2.0, tr_.y + (tr_.h - ih) / 2.0, iw, ih), dim, true, None);
            }
            c.stroke_round(tr_.inset(-1.0), 3.0, if on { p.accent } else { p.t4 }, 1.0);
            cx0 += 46.0;
            // on the right: the mask, the lock (offered under the pointer)
            let mut ix = r.right() - 6.0;
            if l.locked || hot {
                ix -= 26.0;
                let q = small(ix);
                c.btn(q, &Btn::round(&icons::LOCK, if l.locked { tr("Unlock") } else { tr("Lock") }), self.st(&ids[2]).on(l.locked), &ids[2]);
                self.hits.add(vis(q), ids[2].clone());
            }
            if let Some(mk) = &l.mask {
                ix -= 20.0;
                c.icon(&icons::MASK, rect(ix + 2.0, r.y + (r.h - 14.0) / 2.0, 14.0, 14.0), if mk.on { p.t2 } else { p.t4 });
                c.tip(rect(ix, r.y + 8.0, 18.0, r.h - 16.0), tr("Mask"), &("mask", id));
            }
            // its name; under it what it is, or how it is laid over the others
            let tw = (ix - cx0 - 6.0).max(20.0);
            let mut sub: Vec<String> = vec![];
            if l.blend != Blend::default() {
                sub.push(tr(l.blend.label()).into());
            }
            if l.opacity < 0.995 {
                sub.push(format!("{} %", (l.opacity * 100.0).round()));
            }
            if sub.is_empty() {
                sub.push(match &l.kind {
                    Kind::Text(_) => tr("Text").into(),
                    Kind::Shape(_) => tr("Shape").into(),
                    Kind::Image(_) => tr("Photo").into(),
                    Kind::Group(v) => fill(tr("{a} layers"), &[&v.len().to_string()]),
                });
            }
            c.text(&l.name, rect(cx0, r.y + 4.0, tw, 20.0), if on { Font::BodyBold } else { Font::Body }, if l.visible { p.t1 } else { p.t3 }, Align::Left);
            c.text(&sub.join(" · "), rect(cx0, r.y + 22.0, tw, 17.0), Font::Small, p.t3, Align::Left);
        }
        // where a dragged layer would go
        if let Some(Drag::Layer { over: Some((_, _, ly)), moved: true, .. }) = &self.drag {
            c.fill_round(rect(list.x + 12.0, *ly - 1.5, list.w - 24.0, 3.0), 1.5, p.accent);
        }
        if rows.is_empty() {
            c.text(tr("No layers"), rect(list.x, list.y + 10.0, list.w, 30.0), Font::Body, p.t3, Align::Center);
        }
        c.unclip();
        c.scroll_bar(list, content, self.layers_scroll, St::default(), &"layers");
        if pending {
            self.win.repaint();
        }
    }

    // ----- the place and the size of what is selected, typed -----

    /// 0 left, 1 top, 2 width, 3 height, in the document's pixels. None: nothing to show (the height of a text).
    pub fn geo_get(&self, which: u8) -> Option<f32> {
        let f = self.sel_frame()?;
        let text = self.sel.len() == 1 && matches!(self.primary()?.kind, Kind::Text(_));
        // (the corner seen, of a turned layer too)
        let b = f.bounds(0.0);
        match which {
            0 => Some(b.0),
            1 => Some(b.1),
            2 => Some(f.w),
            _ => (!text).then_some(f.h),
        }
    }

    /// Moves or resizes what is selected (its top left corner stays): photos, groups and several layers keep their
    /// proportions, a shape takes the side given, a text the width of its lines.
    pub fn geo_set(&mut self, which: u8, v: f32) {
        let Some(f) = self.sel_frame() else { return };
        let (left, top) = (f.cx - f.w / 2.0, f.cy - f.h / 2.0);
        let b = f.bounds(0.0);
        let ids: Vec<Id> = self.moving_layers().iter().map(|(id, _)| *id).collect();
        if ids.is_empty() || self.geo_get(which).is_none_or(|now| (now - v).abs() < 0.01) {
            return;
        }
        let one = ids.len() == 1 && self.sel.len() == 1;
        let v = if which >= 2 { v.clamp(1.0, 16000.0) } else { v.clamp(-32000.0, 32000.0) };
        let mut refit = None;
        self.change("place", |d| {
            for id in &ids {
                let Some(l) = d.find_mut(*id) else { continue };
                match (which, &l.kind) {
                    (0, _) => l.translate(v - b.0, 0.0),
                    (1, _) => l.translate(0.0, v - b.1),
                    (2, Kind::Text(_)) if one => {
                        l.xf.cx = left + v / 2.0;
                        l.xf.w = v;
                        refit = Some(*id);
                    }
                    (2, Kind::Shape(_)) if one => {
                        l.xf.cx = left + v / 2.0;
                        l.xf.w = v;
                    }
                    (3, Kind::Shape(_)) if one => {
                        l.xf.cy = top + v / 2.0;
                        l.xf.h = v;
                    }
                    _ => {
                        let k = v / if which == 2 { f.w } else { f.h }.max(1e-3);
                        l.scale_about(b.0, b.1, k, k);
                    }
                }
            }
        });
        if let Some(id) = refit {
            self.refit_text(id);
        }
    }

    fn make_thumb(
        &self,
        rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
        l: &Layer,
        scale: f32,
    ) -> Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap> {
        // framed on the layer itself (inside the canvas), so small layers still show
        let (dw, dh) = (self.doc.w as f32, self.doc.h as f32);
        let (x0, y0, x1, y1) = l.bounds().unwrap_or((0.0, 0.0, dw, dh));
        let (x0, y0, x1, y1) = (x0.max(0.0), y0.max(0.0), x1.min(dw), y1.min(dh));
        let (bw, bh) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
        let px = 34.0 * scale;
        let s = px / bw.max(bh);
        let region = IRect::new((x0 * s).floor() as i32, (y0 * s).floor() as i32, (bw * s).ceil().max(1.0) as i32, (bh * s).ceil().max(1.0) as i32);
        let mut solo = l.clone();
        solo.visible = true;
        let b = self.renderer.layer_alone(&solo, s, region);
        draw::bitmap(rt, region.w as u32, region.h as u32, &b.to_bgra())
    }

    /// Where a layer dragged in the list would land: (list it goes in, index, line y).
    pub fn drop_place(&self, y: f32, dragged: Id) -> Option<(Option<Id>, usize, f32)> {
        let list = self.layers_list_rect();
        let rows = self.layer_rows();
        if rows.is_empty() {
            return None;
        }
        let k = (((y - list.y + self.layers_scroll) / ROW).round().max(0.0) as usize).min(rows.len());
        let line_y = list.y + k as f32 * ROW - self.layers_scroll;
        // the row just below the line: the dragged layer goes above it (rows show the top layer first)
        let (target, above) = if k < rows.len() { (rows[k].0, true) } else { (rows[rows.len() - 1].0, false) };
        if target == dragged {
            return None;
        }
        let (parent, i) = self.doc.parent_of(target)?;
        Some((parent, if above { i + 1 } else { i }, line_y))
    }

    pub fn blend_menu_items() -> Vec<Blend> {
        Blend::ALL.to_vec()
    }
}
