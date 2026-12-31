//! The bars around the canvas: title bar, the current tool's options, the tool rail, the status bar, rulers;
//! and the toast.

use super::{Act, App, CropState, Ct, Field, Hit, OPTS_H, PANEL_W, RAIL_W, RULER, STATUS_H, SelMode, Sg, Sl, Tg, Tool, draw, icons};
use crate::{
    engine::{doc::ShapeKind, ops::AlignTo},
    i18n::{fill, tr},
};
use plume_ui::{
    Align, Btn, Canvas, Color, Font, PaintCx, Rect, Role, icons as ui_icons,
    icons::Icon,
    parts::{BTN_H, CAPTION_W, TITLE_H},
    rect,
};

impl App {
    pub fn paint_caption(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let p = self.pal.clone();
        let w = cx.w;
        self.hits.add(rect(0.0, 0.0, w, TITLE_H), Hit::Bar);
        let wic = c.gfx.wic.clone();
        let nw = c.text_width("Plume Create", Font::BodyBold).ceil();
        c.app_name(18.0, nw + 34.0, "Plume Create", cx.active, 7, || draw::png(&wic, crate::LOGO));
        let y = (TITLE_H - BTN_H) / 2.0;
        let round = |x: f32| rect(x, y, BTN_H, BTN_H);
        let mut x = w - 3.0 * CAPTION_W - 10.0;
        if self.editing {
            let lx = 48.0 + nw + 14.0;
            self.icon_btn(c, &ui_icons::HOME, round(lx), tr("New design or photo…"), Hit::Act(Act::Home), false);
            let name = if self.dirty { format!("{} •", self.name) } else { self.name.clone() };
            c.text(&name, rect(lx + 40.0, 0.0, (w / 2.0 - 50.0 - lx - 40.0).max(60.0), TITLE_H), Font::Body, p.t2, Align::Left);
            // the undo pair, centred
            let pair = [
                (&icons::UNDO, format!("{} (Ctrl+Z)", tr("Undo")), Act::Undo, self.hist.can_undo(), w / 2.0 - 35.0),
                (&icons::REDO, format!("{} (Ctrl+Y)", tr("Redo")), Act::Redo, self.hist.can_redo(), w / 2.0 + 3.0),
            ];
            for (icon, name, act, can, bx) in pair {
                let hit = Hit::Act(act);
                c.btn(round(bx), &Btn::round(icon, &name), self.st(&hit).off(!can), &hit);
                if can {
                    self.hits.add(round(bx), hit);
                }
            }
            let b = Btn::new(tr("Export")).icon(&icons::EXPORT).primary();
            let bw = c.btn_w(&b);
            x -= bw;
            self.button(c, rect(x, y, bw, BTN_H), &b, Hit::Act(Act::Export));
            x -= 8.0;
        }
        x -= BTN_H;
        self.icon_btn(c, &ui_icons::MORE, round(x), plume_ui::parts::word(plume_ui::parts::Word::More), Hit::AppMenu, false);
        let ids = [Hit::Min, Hit::Max, Hit::Close];
        let hot = ids.iter().position(|h| self.hovered(h));
        for (r, id) in c.window_buttons(w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    pub fn paint_rail(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let p = self.pal.clone();
        let r = rect(0.0, TITLE_H, RAIL_W, cx.h - TITLE_H);
        c.fill(r, p.side);
        c.vline(RAIL_W, r.y, r.h, p.line);
        self.hits.add(r, Hit::Rail);
        // a line between the families of tools: place, paint, add, remove, look around
        let lines = [Tool::Crop, Tool::Picker, Tool::Shape, Tool::Cutout];
        let mut y = r.y + 10.0;
        let gap = ((r.h - 10.0 - 104.0 - 4.0 * 7.0) / Tool::ALL.len() as f32).clamp(30.0, 40.0);
        for t in Tool::ALL {
            let s = gap - 4.0;
            let name = format!("{} ({})", tr(t.label()), t.key());
            self.icon_btn(c, t.icon(), rect((RAIL_W - s) / 2.0, y, s, s), &name, Hit::Tool(t), self.tool == t);
            y += gap;
            if lines.contains(&t) {
                c.hline(16.0, y + 1.0, RAIL_W - 32.0, p.line);
                y += 7.0;
            }
        }
        // the two colours, and the arrow that swaps them
        let y = (cx.h - 88.0).max(y + 6.0);
        let (fg, bg) = (self.colour, self.colour2);
        let back = rect(26.0, y + 18.0, 24.0, 24.0);
        draw::colour(c, back, bg);
        c.stroke_round(back, 8.0, p.t3.fade(0.55), 1.0);
        self.swatch(c, rect(9.0, y, 32.0, 32.0), tr("Colour"), fg, Ct::Brush);
        let name = format!("{} (X)", tr("Swap the two colours"));
        self.icon_btn(c, &icons::SWAP, rect((RAIL_W - 26.0) / 2.0, y + 48.0, 26.0, 26.0), &name, Hit::Act(Act::SwapColours), false);
    }

    /// The least the crop bar takes with all its ratios in full: they, a short slider and the two buttons.
    fn crop_w(&self, c: &mut Canvas, icons: bool) -> f32 {
        let buttons: f32 = crop_buttons(icons).iter().map(|(b, _)| crop_button_w(c, b) + 8.0).sum();
        c.choices_w(&crop_ratios()) + self.mini_w(c, "", 0.0) + 50.0 + 26.0 + buttons - 12.0
    }

    pub fn paint_options(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let p = self.pal.clone();
        let r = rect(RAIL_W, TITLE_H, cx.w - RAIL_W - PANEL_W, OPTS_H);
        c.fill(r, p.bg);
        c.hline(r.x, r.bottom() - 1.0, r.w, p.line);
        self.hits.add(r, Hit::Bar);
        c.clip(r);
        let mut x = r.x + 16.0;
        let y = r.y + (r.h - BTN_H) / 2.0;
        let mid = r.y + r.h / 2.0;
        // the tool's name and its key
        let name = tr(self.tool.label());
        let nw = c.text_width(name, Font::BodyBold).ceil().min(200.0f32.max(r.w * 0.28)) + 2.0;
        let right = r.right() - 14.0;
        // (left out in a small window when it leaves no room for the shapes of the crop frame: the rail shows the tool)
        if self.tool != Tool::Crop || right - x - nw - 54.0 >= self.crop_w(c, false) {
            c.text(name, rect(x, r.y, nw, r.h), Font::BodyBold, p.t1, Align::Left);
            x += nw + 8.0;
            let key = rect(x, mid - 10.0, 20.0, 20.0);
            c.fill_round(key, 6.0, p.fill);
            c.text(self.tool.key(), key, Font::SmallBold, p.t2, Align::Center);
            x += 32.0;
            c.vline(x, mid - 9.0, 18.0, p.line);
            x += 14.0;
        }
        let mut hint: Option<&str> = None;
        match self.tool {
            Tool::Brush | Tool::Eraser | Tool::Clone | Tool::Cutout => {
                if self.tool == Tool::Clone {
                    let items = [tr("Clone"), tr("Heal")];
                    let w = c.choices_w(&items);
                    self.segmented(c, rect(x, y, w, BTN_H), &items, self.heal as usize, Sg::CloneMode);
                    x += w + 14.0;
                    hint =
                        Some(if self.clone_src.is_some() { tr("Paint to copy. Alt+click picks another source.") } else { tr("Alt+click where to copy from.") });
                }
                if self.tool == Tool::Cutout {
                    let b = Btn::new(tr("Remove background")).icon(&icons::WAND).primary();
                    let w = c.btn_w(&b);
                    self.button(c, rect(x, y, w, BTN_H), &b, Hit::Act(Act::RemoveBg));
                    x += w + 10.0;
                    let items = [tr("Erase"), tr("Restore")];
                    let w = c.choices_w(&items);
                    self.segmented(c, rect(x, y, w, BTN_H), &items, self.cut_restore as usize, Sg::CutMode);
                    x += w + 14.0;
                }
                let masked = matches!(self.tool, Tool::Brush | Tool::Eraser) && self.primary().is_some_and(|l| l.mask.is_some());
                // (on a mask the brush shows the layer: it has no colour)
                let mut colour = self.tool == Tool::Brush && !self.on_mask();
                if masked {
                    let names = [tr("Layer"), tr("Mask")];
                    let w = c.choices_w(&names);
                    // a small window: two icons, and the colour is on the left with the tools
                    let sliders = 3.0 * (self.mini_w(c, "", 36.0) + 12.0);
                    let w = if x + w + 14.0 + if colour { 50.0 } else { 0.0 } + sliders <= right {
                        self.segmented(c, rect(x, y, w, BTN_H), &names, self.mask_paint as usize, Sg::PaintOn);
                        w
                    } else {
                        colour = false;
                        let items = [(&icons::IMAGE, names[0]), (&icons::MASK, names[1])];
                        self.segmented_icons(c, rect(x, y, 86.0, BTN_H), &items, self.mask_paint as usize, Sg::PaintOn);
                        86.0
                    };
                    x += w + 14.0;
                }
                if colour {
                    self.swatch(c, rect(x, mid - 13.0, 36.0, 26.0), tr("Colour"), self.colour, Ct::Brush);
                    x += 50.0;
                }
                let last = if self.tool == Tool::Cutout { (tr("Tolerance"), Sl::CutoutTol) } else { (tr("Opacity"), Sl::BrushOpacity) };
                let list = [(tr("Size"), Sl::BrushSize), (tr("Hardness"), Sl::BrushHard), last];
                // the three share what is left
                let bare: f32 = list.iter().map(|(l, _)| self.mini_w(c, l, 0.0) + 16.0).sum();
                let words = right - x - bare >= 3.0 * 44.0;
                let bare = if words { bare } else { 3.0 * (self.mini_w(c, "", 0.0) + 12.0) };
                let track = ((right - x - bare) / 3.0).clamp(36.0, 110.0);
                for (label, sl) in list {
                    let w = self.mini_w(c, if words { label } else { "" }, track);
                    self.mini_slider(c, (x, mid, w), label, words, sl);
                    x += w + if words { 16.0 } else { 12.0 };
                }
            }
            Tool::Fill => {
                self.swatch(c, rect(x, mid - 13.0, 36.0, 26.0), tr("Colour"), self.colour, Ct::Brush);
                x += 50.0;
                let w = self.mini_w(c, tr("Tolerance"), 120.0);
                self.mini_slider(c, (x, mid, w), tr("Tolerance"), true, Sl::FillTol);
                x += w + 18.0;
                hint = Some(tr("Click a photo layer to fill an area, a shape or a text to recolour it."));
            }
            Tool::Select => {
                let si = match self.sel_mode {
                    SelMode::Rect => 0,
                    SelMode::Ellipse => 1,
                    SelMode::Lasso => 2,
                };
                let items = [(&icons::MARQUEE, tr("Rectangle")), (&icons::MARQUEE_OVAL, tr("Ellipse")), (&icons::LASSO, tr("Lasso"))];
                self.segmented_icons(c, rect(x, y, 126.0, BTN_H), &items, si, Sg::SelMode);
                x += 138.0;
                if self.selection.is_some() {
                    let acts: [(&str, Act); 7] = [
                        (tr("Deselect"), Act::Deselect),
                        (tr("Invert"), Act::InvertSel),
                        (tr("Fill"), Act::FillSel),
                        (tr("Clear"), Act::ClearSel),
                        (tr("To layer"), Act::SelToLayer),
                        (tr("To mask"), Act::SelToMask),
                        (tr("Crop"), Act::CropToSel),
                    ];
                    for (label, a) in acts {
                        let bw = c.text_width(label, Font::BodyBold).ceil() + 24.0;
                        if x + bw > right + 6.0 {
                            break;
                        }
                        self.pill(c, rect(x, y, bw, BTN_H), label, false, Hit::Act(a));
                        x += bw + 6.0;
                    }
                } else {
                    hint = Some(tr("Drag on the canvas to select. Shift: square or circle."));
                }
            }
            Tool::Crop => {
                let crop = self.crop.unwrap_or(CropState::whole(1.0, 1.0));
                let items = crop_ratios();
                // the two buttons first (as wide as their words, or an icon each), then the ratios and the slider in what
                // is left
                let icons = right - x < self.crop_w(c, false);
                let mut bx = right + 4.0;
                for (b, act) in crop_buttons(icons).into_iter().rev() {
                    let w = crop_button_w(c, &b);
                    bx -= w;
                    self.button(c, rect(bx, y, w, BTN_H), &b, Hit::Act(act));
                    bx -= 8.0;
                }
                bx += 8.0;
                // the quarter turns, where there is room for them (they are in the menu too)
                if bx - 26.0 - x - c.choices_w(&items) - self.mini_w(c, "", 0.0) - 60.0 >= 2.0 * BTN_H + 12.0 {
                    for (icon, name, right) in turns() {
                        self.icon_btn(c, icon, rect(x, y, BTN_H, BTN_H), &name, Hit::Act(Act::Turn(right)), false);
                        x += BTN_H + 1.0;
                    }
                    x += 10.0;
                }
                let mut sw = self.mini_w(c, tr("Straighten"), 0.0);
                let words = bx - 26.0 - x - c.choices_w(&items) - sw >= 60.0;
                if !words {
                    sw = self.mini_w(c, "", 0.0);
                }
                let w = c.choices_w(&items).min(bx - 26.0 - x - sw - 50.0);
                self.segmented(c, rect(x, y, w, BTN_H), &items, crop.ratio, Sg::CropRatio);
                x += w + 14.0;
                self.mini_slider(c, (x, mid, (bx - 12.0 - x).min(sw + 150.0)), tr("Straighten"), words, Sl::Straighten);
            }
            Tool::Shape => {
                let si = shape_index(self.new_shape);
                self.segmented_icons(c, rect(x, y, 166.0, BTN_H), &shape_names(), si, Sg::NewShape);
                x += 178.0;
                self.swatch(c, rect(x, mid - 13.0, 36.0, 26.0), tr("Colour"), self.colour, Ct::Brush);
                x += 52.0;
                hint = Some(tr("Drag on the canvas. Shift keeps proportions."));
            }
            Tool::Text => {
                self.swatch(c, rect(x, mid - 13.0, 36.0, 26.0), tr("Colour"), self.colour, Ct::Brush);
                x += 52.0;
                hint = Some(tr("Click on the canvas to add text, on a text to change it."));
            }
            Tool::Picker => {
                self.swatch(c, rect(x, mid - 13.0, 36.0, 26.0), tr("Colour"), self.colour, Ct::Brush);
                x += 46.0;
                c.text(&self.colour.to_hex(), rect(x, r.y, 80.0, r.h), Font::BodyBold, p.t1, Align::Left);
                x += 88.0;
                hint = Some(tr("Click on the canvas to take its colour."));
            }
            Tool::Move => match self.sel_frame() {
                None => hint = Some(tr("Click a layer to select it, Shift+click to add. Drag to move; handles scale and turn.")),
                Some(_) => self.paint_place(c, x, y, right),
            },
            Tool::Hand => {
                for (label, a) in [(tr("Fit"), Act::Fit), ("100 %", Act::Actual)] {
                    let b = Btn::new(label);
                    let w = c.btn_w(&b);
                    self.button(c, rect(x, y, w, BTN_H), &b, Hit::Act(a));
                    x += w + 6.0;
                }
                x += 10.0;
                hint = Some(tr("Drag to move around. Space does the same with any tool."));
            }
        }
        if let Some(h) = hint.filter(|_| right - x > 120.0) {
            bar_hint(c, h, rect(x, r.y, right - x, r.h), p.t3);
        }
        c.unclip();
    }

    /// The Move tool on something selected: where it is, how large, and how to line it up.
    fn paint_place(&mut self, c: &mut Canvas, mut x: f32, y: f32, right: f32) {
        let p = self.pal.clone();
        let keys: [&str; 4] = ["X", "Y", tr("W"), tr("H")];
        for (i, k) in keys.into_iter().enumerate() {
            let Some(v) = self.geo_get(i as u8) else { continue };
            let f = Field::Geo(i as u8);
            let hit = Hit::Field(f.clone());
            let q = rect(x, y + 3.0, 76.0, BTN_H - 6.0);
            let editing = self.field == Some(f);
            c.field(q, [tr("Left"), tr("Top"), tr("Width"), tr("Height")][i], editing, self.st(&hit), &hit);
            c.text(k, rect(q.x + 8.0, q.y, 14.0, q.h), Font::Small, p.t3, Align::Left);
            if !editing {
                c.text(&format!("{}", v.round()), rect(q.x + 24.0, q.y, q.w - 30.0, q.h), Font::SmallBold, p.t1, Align::Left);
            }
            self.hits.add(q, hit);
            x += 82.0;
        }
        x += 6.0;
        c.vline(x, y + 7.0, 18.0, p.line);
        x += 10.0;
        let n = if self.sel.len() > 2 { 8 } else { 6 };
        for (icon, name, a) in align_items().into_iter().take(n) {
            if x + BTN_H > right + 4.0 {
                break;
            }
            self.icon_btn(c, icon, rect(x, y, BTN_H, BTN_H), name, Hit::Act(a), false);
            x += BTN_H + 1.0;
        }
        if x + 60.0 < right && self.sel.len() > 1 {
            c.text(&fill(tr("{a} layers"), &[&self.sel.len().to_string()]), rect(x + 10.0, y, right - x - 10.0, BTN_H), Font::Small, p.t3, Align::Left);
        }
    }

    pub fn paint_status(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let p = self.pal.clone();
        let r = rect(RAIL_W, cx.h - STATUS_H, cx.w - RAIL_W - PANEL_W, STATUS_H);
        c.fill(r, p.bg);
        c.hline(r.x, r.y, r.w, p.line);
        self.hits.add(r, Hit::Bar);
        const S: f32 = 26.0;
        let y = r.y + (r.h - S) / 2.0;
        // zoom on the left, what the canvas shows, then the size and the pointer's place
        let mut x = r.x + 10.0;
        self.icon_btn(c, &icons::MINUS, rect(x, y, S, S), &format!("{} (Ctrl+−)", tr("Zoom out")), Hit::Act(Act::ZoomOut), false);
        x += S;
        let z = format!("{} %", (self.view.zoom * 100.0).round());
        let zr = rect(x, y, 56.0, S);
        let hit = Hit::Act(Act::Actual);
        c.text(&z, zr, Font::SmallBold, if self.hovered(&hit) { p.t1 } else { p.t2 }, Align::Center);
        c.note_tip(zr, Role::Button, "100 % (Ctrl+1)", self.st(&hit), &hit);
        self.hits.add(zr, hit);
        x += 56.0;
        self.icon_btn(c, &ui_icons::PLUS, rect(x, y, S, S), &format!("{} (Ctrl+=)", tr("Zoom in")), Hit::Act(Act::ZoomIn), false);
        x += S + 4.0;
        self.icon_btn(c, &icons::FIT, rect(x, y, S, S), &format!("{} (Ctrl+0)", tr("Fit")), Hit::Act(Act::Fit), false);
        x += S + 8.0;
        c.vline(x, y + 4.0, 18.0, p.line);
        x += 8.0;
        let toggles: [(&Icon, &str, Tg, bool); 3] = [
            (&icons::GRID, tr("Grid"), Tg::Grid, self.set.grid),
            (&icons::RULER, tr("Rulers"), Tg::Rulers, self.set.rulers),
            (&icons::MAGNET, tr("Snapping"), Tg::Snap, self.set.snap),
        ];
        for ((icon, name, tg, on), key) in toggles.into_iter().zip(["Ctrl+'", "Ctrl+R", "Ctrl+;"]) {
            self.icon_btn(c, icon, rect(x, y, S, S), &format!("{name} ({key})"), Hit::Toggle(tg), on);
            x += S + 4.0;
        }
        x += 10.0;
        let size = fill(tr("{a} × {b} px"), &[&self.doc.w.to_string(), &self.doc.h.to_string()]);
        c.text(&size, rect(x, r.y, 160.0, r.h), Font::Small, p.t3, Align::Left);
        x += c.text_width(&size, Font::Small).ceil() + 16.0;
        if self.stage().contains(self.mouse) {
            let (dx, dy) = self.to_doc(self.mouse);
            c.text(&format!("{}, {}", dx.floor(), dy.floor()), rect(x, r.y, 100.0, r.h), Font::Small, p.t3, Align::Left);
        }
        self.icon_btn(c, &icons::KEYBOARD, rect(r.right() - S - 10.0, y, S, S), &format!("{} (F1)", tr("Keyboard shortcuts")), Hit::Act(Act::Shortcuts), false);
    }

    pub fn paint_rulers(&mut self, c: &mut Canvas) {
        if !self.set.rulers {
            return;
        }
        let p = self.pal.clone();
        let s = self.stage();
        let top = rect(s.x - RULER, s.y - RULER, s.w + RULER, RULER);
        let left = rect(s.x - RULER, s.y, RULER, s.h);
        c.fill(top, p.bg);
        c.fill(left, p.bg);
        c.hline(top.x, top.bottom() - 1.0, top.w, p.line);
        c.vline(left.right() - 1.0, left.y, left.h, p.line);
        // a step between labels of about 80 DIP, in round numbers
        let z = self.view.zoom;
        let raw = 80.0 / z;
        let mag = 10f32.powf(raw.log10().floor());
        let step = [1.0, 2.0, 5.0, 10.0].iter().map(|k| k * mag).find(|v| *v >= raw).unwrap_or(10.0 * mag);
        let first = ((s.x - self.view.ox) / z / step).floor() as i64;
        let last = ((s.right() - self.view.ox) / z / step).ceil() as i64;
        c.clip(top);
        for k in first..=last {
            let v = k as f32 * step;
            let x = self.view.ox + v * z;
            c.vline(x, top.y + 10.0, 10.0, p.t4);
            for j in 1..5 {
                c.vline(x + j as f32 * step * z / 5.0, top.y + 15.0, 5.0, p.t4.fade(0.6));
            }
            c.text(&format!("{}", v as i64), rect(x + 3.0, top.y, 60.0, 12.0), Font::Small, p.t3, Align::Left);
        }
        c.unclip();
        let first = ((s.y - self.view.oy) / z / step).floor() as i64;
        let last = ((s.bottom() - self.view.oy) / z / step).ceil() as i64;
        c.clip(left);
        for k in first..=last {
            let v = k as f32 * step;
            let y = self.view.oy + v * z;
            c.hline(left.x + 10.0, y, 10.0, p.t4);
            for j in 1..5 {
                c.hline(left.x + 15.0, y + j as f32 * step * z / 5.0, 5.0, p.t4.fade(0.6));
            }
            // a short label, written across the narrow band
            let label = format!("{}", v as i64);
            for (i, ch) in label.chars().take(5).enumerate() {
                c.text(&ch.to_string(), rect(left.x + 1.0, y + 2.0 + i as f32 * 11.0, 10.0, 12.0), Font::Small, p.t3, Align::Center);
            }
        }
        c.unclip();
        // the pointer on both rulers
        if s.contains(self.mouse) {
            c.vline(self.mouse.x, top.y, RULER, p.accent);
            c.hline(left.x, self.mouse.y, RULER, p.accent);
        }
    }

    pub fn paint_toast(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let Some((text, at)) = self.toast.clone() else { return };
        if at.elapsed().as_secs_f32() > 4.5 {
            self.toast = None;
            return;
        }
        cx.animate = true;
        c.toast(cx.w, cx.h - if self.editing { STATUS_H } else { 0.0 }, None, &text, &"toast");
    }
}

pub fn shape_index(k: ShapeKind) -> usize {
    match k {
        ShapeKind::Rect => 0,
        ShapeKind::Ellipse => 1,
        ShapeKind::Line => 2,
        ShapeKind::Arrow => 3,
    }
}

pub fn shape_names() -> [(&'static Icon, &'static str); 4] {
    [(&icons::SH_RECT, tr("Rectangle")), (&icons::SH_ELLIPSE, tr("Ellipse")), (&icons::SH_LINE, tr("Line")), (&icons::SH_ARROW, tr("Arrow"))]
}

/// The shapes of the crop frame, in the order of `CropState::ratio`.
fn crop_ratios() -> [&'static str; 6] {
    [tr("Free"), tr("Original"), "1:1", "4:5", "9:16", "16:9"]
}

/// The two buttons that end a crop; `icons`: without their words.
fn crop_buttons(icons: bool) -> [(Btn<'static>, Act); 2] {
    let (no, yes) = (tr("Cancel"), tr("Apply"));
    if icons {
        return [(Btn::round(&plume_ui::icons::CLOSE, no), Act::CropCancel), (Btn::round(&plume_ui::icons::CHECK, yes).primary(), Act::CropApply)];
    }
    [(Btn::new(no), Act::CropCancel), (Btn::new(yes).primary(), Act::CropApply)]
}

fn crop_button_w(c: &mut Canvas, b: &Btn) -> f32 {
    if b.label.is_empty() { BTN_H } else { c.btn_w(b).max(88.0) }
}

/// The whole picture by a quarter turn: icon, name with its key, to the right or not.
pub fn turns() -> [(&'static Icon, String, bool); 2] {
    [(&icons::TURN_LEFT, format!("{} (Shift+R)", tr("Turn left")), false), (&icons::TURN_RIGHT, format!("{} (R)", tr("Turn right")), true)]
}

/// The buttons that line layers up; the last two need three layers.
pub fn align_items() -> [(&'static Icon, &'static str, Act); 8] {
    [
        (&icons::AL_LEFT, tr("Align left"), Act::Align(AlignTo::Left)),
        (&icons::AL_HCENTER, tr("Centre across"), Act::Align(AlignTo::HCenter)),
        (&icons::AL_RIGHT, tr("Align right"), Act::Align(AlignTo::Right)),
        (&icons::AL_TOP, tr("Align top"), Act::Align(AlignTo::Top)),
        (&icons::AL_VCENTER, tr("Centre down"), Act::Align(AlignTo::VCenter)),
        (&icons::AL_BOTTOM, tr("Align bottom"), Act::Align(AlignTo::Bottom)),
        (&icons::DIST_H, tr("Space out across"), Act::Distribute(true)),
        (&icons::DIST_V, tr("Space out down"), Act::Distribute(false)),
    ]
}

/// A hint in the options bar: on one line when it fits, else on two (the bar is tall enough for two lines of text),
/// so that longer languages are not cut.
fn bar_hint(c: &mut Canvas, s: &str, r: Rect, col: Color) {
    if c.text_width(s, Font::Body) <= r.w {
        c.text(s, r, Font::Body, col, Align::Left);
        return;
    }
    let h = c.text_height(s, r.w, Font::Body);
    if h <= r.h - 4.0 {
        c.text_block(s, rect(r.x, r.y + (r.h - h) / 2.0, r.w, h), Font::Body, col);
    } else {
        c.text(s, r, Font::Body, col, Align::Left);
    }
}
