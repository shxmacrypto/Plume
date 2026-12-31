//! Lists and cards over the window: the app menu, blend modes, fonts, the colour picker, and the dialogs
//! (export, new size, canvas size, shortcuts, settings).

use super::{Act, App, Ct, Dialog, Field, Hit, Popup, Sg, Sl, draw, icons, lang_choices, lang_index};
use crate::{
    engine::{doc::Rgba, templates::PALETTES},
    i18n::tr,
    wic::Format,
};
use plume_ui::{
    Align, Btn, Canvas, Color, Font, PaintCx, Rect, Role, St, Tone,
    parts::{BTN_H, FIELD_H, MenuItem, TITLE_H},
    pt, rect,
};
use windows::{
    Win32::Graphics::{
        Direct2D::{Common::D2D1_COLOR_F, D2D1_DRAW_TEXT_OPTIONS},
        DirectWrite::{
            DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
        },
    },
    core::{PCWSTR, w},
};

const FONT_ROW: f32 = 32.0;

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h = (h.rem_euclid(1.0)) * 6.0;
    let i = h.floor();
    let f = h - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    match i as i32 {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

fn rgb_to_hsv(c: [f32; 3]) -> (f32, f32, f32) {
    let mx = c[0].max(c[1]).max(c[2]);
    let mn = c[0].min(c[1]).min(c[2]);
    let d = mx - mn;
    let h = if d <= 1e-6 {
        0.0
    } else if mx == c[0] {
        ((c[1] - c[2]) / d).rem_euclid(6.0) / 6.0
    } else if mx == c[1] {
        ((c[2] - c[0]) / d + 2.0) / 6.0
    } else {
        ((c[0] - c[1]) / d + 4.0) / 6.0
    };
    (h, if mx > 0.0 { d / mx } else { 0.0 }, mx)
}

fn to_rgba(h: f32, s: f32, v: f32, a: f32) -> Rgba {
    let c = hsv_to_rgb(h, s, v);
    let q = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgba([q(c[0]), q(c[1]), q(c[2]), q(a)])
}

fn col(c: Rgba) -> Color {
    let f = c.f();
    Color { r: f[0], g: f[1], b: f[2], a: f[3] }
}

impl App {
    pub fn open_colour(&mut self, target: Ct, anchor: Rect) {
        let c = self.colour_get(target);
        let f = c.f();
        let (h, s, v) = rgb_to_hsv([f[0], f[1], f[2]]);
        if target != Ct::Brush && self.field_before.is_none() {
            self.field_before = Some(self.doc.clone());
        }
        self.popup = Some(Popup::Colour { target, anchor, h, s, v, a: f[3] });
    }

    /// Sets the picker's colour (and what it edits).
    pub fn picker_set(&mut self, c: Rgba) {
        let Some(Popup::Colour { target, h, s, v, a, .. }) = &mut self.popup else { return };
        let f = c.f();
        let (nh, ns, nv) = rgb_to_hsv([f[0], f[1], f[2]]);
        // keep the hue when the colour has none (grey)
        if ns > 0.001 && nv > 0.001 {
            *h = nh;
        }
        *s = ns;
        *v = nv;
        *a = f[3];
        let t = *target;
        self.colour_set(t, c);
    }

    pub fn pick_at(&mut self, p: plume_ui::Pt) {
        let drag = match &self.drag {
            Some(super::Drag::PickSv(r)) => (0, *r),
            Some(super::Drag::PickHue(r)) => (1, *r),
            Some(super::Drag::PickAlpha(r)) => (2, *r),
            _ => return,
        };
        let Some(Popup::Colour { target, h, s, v, a, .. }) = &mut self.popup else { return };
        let r = drag.1;
        let tx = ((p.x - r.x) / r.w).clamp(0.0, 1.0);
        let ty = ((p.y - r.y) / r.h).clamp(0.0, 1.0);
        match drag.0 {
            0 => {
                *s = tx;
                *v = 1.0 - ty;
            }
            1 => *h = tx.min(0.999),
            _ => *a = tx,
        }
        let c = to_rgba(*h, *s, *v, *a);
        let t = *target;
        self.colour_set(t, c);
    }

    /// The frame of a list or of the colour picker over the window; what is under it is out of reach.
    fn popup_card(&mut self, c: &mut Canvas, r: Rect) -> Rect {
        let r = c.popover(r, &"popup");
        self.hits.add(r, Hit::Popup);
        r
    }

    /// The entries of a menu, as hits.
    fn menu_hits(&mut self, c: &mut Canvas, at: plume_ui::Pt, cx: &PaintCx, items: &[MenuItem]) {
        let ids: Vec<Hit> = (0..items.len()).map(Hit::MenuItem).collect();
        let hot = ids.iter().position(|h| self.hovered(h));
        for (r, id) in c.menu(at, (cx.w, cx.h), items, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    pub fn paint_popup(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let Some(popup) = self.popup.clone() else { return };
        let p = self.pal.clone();
        let (w, h) = (cx.w, cx.h);
        match popup {
            Popup::Menu(menu) => {
                let items: Vec<MenuItem> = menu
                    .items
                    .iter()
                    .map(|(label, on, act)| {
                        let (icon, keys): (Option<&plume_ui::icons::Icon>, &str) = match act {
                            Act::Home => (Some(&plume_ui::icons::HOME), "Ctrl+N"),
                            Act::Open => (Some(&plume_ui::icons::FOLDER), "Ctrl+O"),
                            Act::Copy => (Some(&plume_ui::icons::COPY), "Ctrl+C"),
                            Act::Paste => (Some(&plume_ui::icons::CLIP), "Ctrl+V"),
                            Act::Save => (Some(&icons::LAYERS), "Ctrl+S"),
                            Act::SaveAs => (None, "Ctrl+Shift+S"),
                            Act::Export => (Some(&icons::EXPORT), "Ctrl+E"),
                            Act::Place => (Some(&icons::IMAGE), ""),
                            Act::CanvasSize => (Some(&icons::CROP), ""),
                            Act::Turn(right) => (Some(if *right { &icons::TURN_RIGHT } else { &icons::TURN_LEFT }), if *right { "R" } else { "Shift+R" }),
                            Act::Shortcuts => (Some(&icons::KEYBOARD), "F1"),
                            Act::Settings => (Some(&plume_ui::icons::GEAR), ""),
                            _ => (None, ""),
                        };
                        MenuItem { icon, keys, ticked: *on, ..MenuItem::new(label) }
                    })
                    .collect();
                let (mw, _) = c.menu_size(&items);
                self.menu_hits(c, pt(menu.anchor.right() - mw, menu.anchor.bottom() + 4.0), cx, &items);
            }
            Popup::Blend(anchor) => {
                let cur = self.primary().map(|l| l.blend);
                let items: Vec<MenuItem> =
                    Self::blend_menu_items().iter().map(|b| MenuItem { ticked: cur == Some(*b), ..MenuItem::new(tr(b.label())) }).collect();
                self.menu_hits(c, pt(anchor.x, anchor.bottom() + 4.0), cx, &items);
            }
            Popup::Fonts { anchor, scroll, .. } => {
                let mw = anchor.w.max(280.0);
                let mh = 440.0f32.min(h - 80.0);
                let x = anchor.x.clamp(12.0, w - mw - 12.0);
                let y = if anchor.bottom() + 4.0 + mh < h - 12.0 { anchor.bottom() + 4.0 } else { (h - mh - 12.0).max(52.0) };
                let r = rect(x, y, mw, mh);
                let r = self.popup_card(c, r);
                let search = rect(r.x + 10.0, r.y + 10.0, r.w - 20.0, FIELD_H);
                let hit = Hit::Field(Field::FontSearch);
                let editing = self.field == Some(Field::FontSearch);
                c.field(search, tr("Search fonts"), editing, self.st(&hit), &hit);
                if !editing {
                    c.icon(&plume_ui::icons::SEARCH, rect(search.x + 10.0, search.y + 9.0, 16.0, 16.0), p.t3);
                    c.text(tr("Search fonts"), rect(search.x + 32.0, search.y, search.w - 40.0, search.h), Font::Body, p.t3, Align::Left);
                }
                self.hits.add(search, hit);
                let list = rect(r.x + 6.0, search.bottom() + 8.0, r.w - 12.0, r.bottom() - search.bottom() - 14.0);
                let fonts = self.font_list();
                let content = fonts.len() as f32 * FONT_ROW;
                let scroll = scroll.min((content - list.h).max(0.0));
                if let Some(Popup::Fonts { scroll: s, .. }) = &mut self.popup {
                    *s = scroll;
                }
                let cur = self.primary().and_then(|l| if let crate::engine::doc::Kind::Text(t) = &l.kind { Some(t.font.clone()) } else { None });
                c.clip(list);
                let first = (scroll / FONT_ROW).floor() as usize;
                let n = (list.h / FONT_ROW).ceil() as usize + 1;
                for (i, name) in fonts.iter().enumerate().skip(first).take(n) {
                    let ir = rect(list.x, list.y + i as f32 * FONT_ROW - scroll, list.w - 8.0, FONT_ROW);
                    let hit = Hit::FontItem(i);
                    let on = cur.as_deref() == Some(name.as_str());
                    c.row(ir, name, self.st(&hit).on(on), &hit);
                    if on {
                        c.icon(&plume_ui::icons::CHECK, rect(ir.x + 8.0, ir.y + 9.0, 14.0, 14.0), p.ink);
                    }
                    self.font_text(c, name, rect(ir.x + 30.0, ir.y, ir.w - 36.0, ir.h), p.t1);
                    self.hits.add(ir.intersect(&list), hit);
                }
                c.unclip();
                c.scroll_bar(list, content, scroll, St::default(), &"fonts");
                if fonts.is_empty() {
                    c.text(tr("No font matches"), rect(list.x, list.y, list.w, 60.0), Font::Body, p.t3, Align::Center);
                }
            }
            Popup::Colour { anchor, h: hue, s, v, a, .. } => {
                let recent: Vec<Rgba> = self.set.colours.iter().filter_map(|h| Rgba::parse(h)).take(12).collect();
                let mw = 276.0;
                let rh = if recent.is_empty() { 0.0 } else { 22.0 + 26.0 * recent.len().div_ceil(6) as f32 + 4.0 };
                let mh = 16.0 + 156.0 + 2.0 * 28.0 + 50.0 + rh + PALETTES.len() as f32 * 24.0 + 10.0;
                let mh = mh.min(h - 64.0);
                let x = if anchor.x - mw - 12.0 > 12.0 { anchor.x - mw - 12.0 } else { (anchor.right() + 12.0).min(w - mw - 12.0) };
                let y = (anchor.y - 20.0).clamp(52.0, (h - mh - 12.0).max(52.0));
                let r = rect(x, y, mw, mh);
                let r = self.popup_card(c, r);
                let inner = r.inset(16.0);
                let dark = Color::hex(0x000000);
                // saturation across, value down
                let sv = rect(inner.x, inner.y, inner.w, 156.0);
                let base = hsv_to_rgb(hue, 1.0, 1.0);
                draw::shade(c, sv, 11.0, (48, 32), |u, t| {
                    let f = |b: f32| (1.0 + (b - 1.0) * u) * (1.0 - t);
                    [f(base[0]), f(base[1]), f(base[2])]
                });
                c.stroke_round(sv, 11.0, p.line, 1.0);
                let (mx, my) = ((sv.x + s * sv.w).clamp(sv.x + 6.0, sv.right() - 6.0), (sv.y + (1.0 - v) * sv.h).clamp(sv.y + 6.0, sv.bottom() - 6.0));
                draw::circle(c, mx, my, 8.0, Some(col(to_rgba(hue, s, v, 1.0))), Some((Color::hex(0xffffff), 2.5)));
                draw::circle(c, mx, my, 9.5, None, Some((dark.fade(0.35), 1.0)));
                self.hits.add(sv, Hit::PickSv);
                // hue, then opacity
                let hb = rect(inner.x, sv.bottom() + 14.0, inner.w, 14.0);
                draw::shade(c, hb, 7.0, (96, 1), |u, _| hsv_to_rgb(u, 1.0, 1.0));
                let knob = |c: &mut Canvas, r: Rect, t: f32, fill: Color| {
                    let x = (r.x + t * r.w).clamp(r.x + 7.0, r.right() - 7.0);
                    draw::circle(c, x, r.y + 7.0, 8.5, Some(fill), Some((Color::hex(0xffffff), 3.0)));
                    draw::circle(c, x, r.y + 7.0, 10.0, None, Some((dark.fade(0.3), 1.0)));
                };
                knob(c, hb, hue, Color { r: base[0], g: base[1], b: base[2], a: 1.0 });
                self.hits.add(hb.inset_xy(0.0, -5.0), Hit::PickHue);
                let ab = rect(inner.x, hb.bottom() + 14.0, inner.w, 14.0);
                let full = to_rgba(hue, s, v, 1.0).f();
                draw::shade(c, ab, 7.0, (122, 7), |u, t| {
                    let square = ((u * 17.4) as i32 + (t * 2.0) as i32) % 2 == 0;
                    let under = if square { 0.98 } else { 0.78 };
                    [0, 1, 2].map(|k| under + (full[k] - under) * u)
                });
                knob(c, ab, a, col(to_rgba(hue, s, v, 1.0)));
                self.hits.add(ab.inset_xy(0.0, -5.0), Hit::PickAlpha);
                // the colour, its code, its opacity, and the pipette
                let hy = ab.bottom() + 16.0;
                let now = to_rgba(hue, s, v, a);
                draw::colour(c, rect(inner.x, hy, FIELD_H, FIELD_H), now);
                c.stroke_round(rect(inner.x, hy, FIELD_H, FIELD_H), 8.0, p.t3.fade(0.5), 1.0);
                let hexr = rect(inner.x + 42.0, hy, 100.0, FIELD_H);
                self.field_box(c, hexr, tr("Colour"), &now.to_hex(), Field::Hex);
                c.text(&format!("{} %", (a * 100.0).round()), rect(hexr.right() + 4.0, hy, 52.0, FIELD_H), Font::Small, p.t2, Align::Center);
                if self.editing {
                    let q = rect(inner.right() - FIELD_H, hy, FIELD_H, FIELD_H);
                    let hit = Hit::Act(Act::Pipette);
                    c.btn(q, &Btn::round(&icons::PICKER, tr("Take a colour from the canvas")).tone(Tone::Plain), self.st(&hit).on(self.pipette), &hit);
                    self.hits.add(q, hit);
                }
                // the colours used lately, then palettes
                let mut py = hy + FIELD_H + 16.0;
                let sw = (inner.w - 5.0 * 6.0) / 6.0;
                let tile = |app: &mut App, c: &mut Canvas, q: Rect, rc: Rgba, at: (usize, usize)| {
                    draw::colour(c, q, rc);
                    let hit = Hit::PaletteColour(rc);
                    c.stroke_round(q, 8.0, if app.hovered(&hit) { p.t1 } else { p.t3.fade(0.35) }, 1.0);
                    c.note(q, Role::Button, &rc.to_hex(), app.st(&hit), &("palette", at));
                    app.hits.add(q, hit);
                };
                if !recent.is_empty() {
                    c.text(tr("Recent"), rect(inner.x, py - 4.0, inner.w, 18.0), Font::Small, p.t3, Align::Left);
                    py += 18.0;
                    for (i, rc) in recent.iter().enumerate() {
                        tile(self, c, rect(inner.x + (i % 6) as f32 * (sw + 6.0), py + (i / 6) as f32 * 26.0, sw, 20.0), *rc, (100, i));
                    }
                    py += 26.0 * recent.len().div_ceil(6) as f32 + 8.0;
                }
                let rows = ((r.bottom() - 10.0 - py) / 24.0).floor().max(0.0) as usize;
                for (k, (_, pal)) in PALETTES.iter().take(rows).enumerate() {
                    for (i, hex) in pal.iter().enumerate() {
                        tile(self, c, rect(inner.x + i as f32 * (sw + 6.0), py, sw, 18.0), Rgba::hex(*hex), (k, i));
                    }
                    py += 24.0;
                }
            }
        }
    }

    /// A font's name written in that font.
    fn font_text(&mut self, c: &mut Canvas, family: &str, r: Rect, color: Color) {
        if !self.font_formats.contains_key(family) {
            let wide: Vec<u16> = family.encode_utf16().chain(Some(0)).collect();
            let f = unsafe {
                c.gfx.dw.CreateTextFormat(
                    PCWSTR(wide.as_ptr()),
                    None,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    15.0,
                    w!("en-us"),
                )
            };
            let Ok(f) = f else {
                c.text(family, r, Font::Body, color, Align::Left);
                return;
            };
            unsafe {
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                if let Ok(sign) = c.gfx.dw.CreateEllipsisTrimmingSign(&f) {
                    let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign);
                }
            }
            if self.font_formats.len() > 400 {
                self.font_formats.clear();
            }
            self.font_formats.insert(family.to_string(), f);
        }
        let f = self.font_formats.get(family).cloned().unwrap();
        let rt = c.target();
        let text: Vec<u16> = family.encode_utf16().collect();
        unsafe {
            if let Ok(b) = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: color.r, g: color.g, b: color.b, a: color.a }, None) {
                rt.DrawText(&text, &f, &draw::rf(r), &b, D2D1_DRAW_TEXT_OPTIONS(2 | 4), DWRITE_MEASURING_MODE_NATURAL);
            }
        }
    }

    pub fn paint_dialog(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let Some(d) = self.dialog.clone() else { return };
        let p = self.pal.clone();
        let (w, h) = (cx.w, cx.h);
        let (dw, dh) = match &d {
            Dialog::Export { format, .. } => (480.0, if *format == Format::Png { 282.0 } else { 346.0 }),
            Dialog::Custom { .. } | Dialog::Canvas { .. } => (420.0, 206.0),
            Dialog::Shortcuts => (720.0, 600.0f32.min(h - 60.0)),
            Dialog::Settings => (520.0, 248.0),
            Dialog::Unsaved(_) => (480.0, 176.0),
            Dialog::Recover(_) => (540.0, 216.0),
        };
        let key = std::mem::discriminant(&d);
        let r = c.sheet(w, h, dw, dh, &key);
        self.hits.add(rect(0.0, TITLE_H, w, h), Hit::Scrim);
        self.hits.add(r, Hit::Dialog);
        let x = r.x + 24.0;
        let iw = r.w - 48.0;
        let mut y = r.y + 22.0;
        let title = match &d {
            Dialog::Export { .. } => tr("Export"),
            Dialog::Custom { .. } => tr("Custom size"),
            Dialog::Canvas { .. } => tr("Canvas size"),
            Dialog::Shortcuts => tr("Keyboard shortcuts"),
            Dialog::Unsaved(_) => tr("Save the changes?"),
            Dialog::Recover(_) => tr("Get your design back?"),
            Dialog::Settings => tr("Settings"),
        };
        c.text(title, rect(x, y, iw, 26.0), Font::Large, p.t1, Align::Left);
        y += 38.0;
        let by = r.bottom() - 22.0 - BTN_H;
        let right = r.right() - 24.0;
        let cancel = || (Btn::new(tr("Cancel")), Hit::Act(Act::CloseDialog));
        match d {
            Dialog::Export { format, w: ew, h: eh, .. } => {
                const ROW: f32 = 52.0;
                let lossy = format != Format::Png;
                let card = c.rows_card(x, y, iw, if lossy { 3 } else { 2 }, ROW);
                let labels = ["PNG", "JPEG", "WebP"];
                let fi = match format {
                    Format::Png => 0,
                    Format::Jpeg => 1,
                    Format::Webp => 2,
                };
                let cw = c.choices_w(&labels);
                let q = c.setting(card, 0, ROW, tr("Format"), "", cw);
                self.segmented(c, q.centered(cw, BTN_H), &labels, fi, Sg::Format);
                // the size: one of the usual ones, or typed
                let sizes = ["50 %", "100 %", "200 %"];
                let sw = c.choices_w(&sizes);
                c.setting(card, 1, ROW, tr("Size"), "", sw + 144.0);
                let fy = card.y + ROW + (ROW - 30.0) / 2.0;
                let si = [1, 2, 4].iter().position(|k| ew * 2 == self.doc.w * k).unwrap_or(usize::MAX);
                self.segmented(c, rect(card.right() - 18.0 - sw, card.y + ROW + (ROW - BTN_H) / 2.0, sw, BTN_H), &sizes, si, Sg::ExportSize);
                let fx = card.right() - 18.0 - sw - 10.0;
                self.field_box(c, rect(fx - 134.0, fy, 58.0, 30.0), tr("Width"), &ew.to_string(), Field::ExportW);
                c.text("×", rect(fx - 76.0, fy, 18.0, 30.0), Font::Body, p.t3, Align::Center);
                self.field_box(c, rect(fx - 58.0, fy, 58.0, 30.0), tr("Height"), &eh.to_string(), Field::ExportH);
                if lossy {
                    let q = c.setting(card, 2, ROW, tr("Quality"), "", 0.0);
                    self.mini_slider(c, (card.x + card.w * 0.42, q.y + ROW / 2.0, card.w * 0.58 - 18.0), tr("Quality"), false, Sl::ExportQuality);
                }
                let note = match format {
                    Format::Png => tr("PNG keeps transparency."),
                    Format::Webp => tr("WebP is written without loss; a lower quality rounds the colours a little for a smaller file."),
                    Format::Jpeg => tr("JPEG has no transparency: see-through parts become white."),
                };
                c.text_block(note, rect(x + 2.0, card.bottom() + 12.0, iw - 4.0, 0.0), Font::Small, p.t3);
                self.buttons_right(c, right, by, &[cancel(), (Btn::new(tr("Export…")).icon(&icons::EXPORT).primary(), Hit::Act(Act::ExportNow))]);
            }
            Dialog::Custom { w: cw, h: ch } | Dialog::Canvas { w: cw, h: ch } => {
                let custom = matches!(self.dialog, Some(Dialog::Custom { .. }));
                let note = if custom { tr("Width and height in pixels.") } else { tr("Layers stay centred; nothing is scaled.") };
                c.text(note, rect(x, y - 8.0, iw, 20.0), Font::Body, p.t3, Align::Left);
                y += 26.0;
                let fw = (iw - 30.0) / 2.0;
                let (fwid, fhei) = if custom { (Field::CustomW, Field::CustomH) } else { (Field::CanvasW, Field::CanvasH) };
                self.field_box(c, rect(x, y, fw, FIELD_H), tr("Width"), &cw.to_string(), fwid);
                c.text("×", rect(x + fw, y, 30.0, FIELD_H), Font::Body, p.t3, Align::Center);
                self.field_box(c, rect(x + fw + 30.0, y, fw, FIELD_H), tr("Height"), &ch.to_string(), fhei);
                self.buttons_right(
                    c,
                    right,
                    by,
                    &[cancel(), (Btn::new(if custom { tr("Create") } else { tr("Apply") }).primary(), Hit::Act(Act::StartCustom))],
                );
            }
            Dialog::Shortcuts => {
                let list: [(&str, &str); 32] = [
                    ("V", "Move and transform"),
                    ("M / L", "Select / Lasso"),
                    ("C", "Crop and straighten"),
                    ("B", "Brush"),
                    ("E", "Eraser"),
                    ("G", "Fill"),
                    ("I", "Eyedropper"),
                    ("T", "Text"),
                    ("U", "Shapes"),
                    ("S", "Clone and heal (Alt+click: source)"),
                    ("K", "Remove background"),
                    ("H / Space", "Hand"),
                    ("[ ]", "Brush smaller / bigger"),
                    ("X", "Swap the two colours"),
                    ("R", "Turn right (Shift: left)"),
                    ("Ctrl+Z", "Undo"),
                    ("Ctrl+Y", "Redo"),
                    ("Ctrl+S", "Save the project"),
                    ("Ctrl+O", "Open"),
                    ("Ctrl+E", "Export"),
                    ("Ctrl+J", "Duplicate"),
                    ("Ctrl+C / X / V", "Copy / cut / paste"),
                    ("Ctrl+G", "Group (Shift: ungroup)"),
                    ("Ctrl+[ ]", "Layer down / up"),
                    ("Ctrl+A / D", "Select all / none"),
                    ("Ctrl+Shift+I", "Invert the selection"),
                    ("Ctrl+0 / 1", "Fit / 100 %"),
                    ("Ctrl+wheel", "Zoom"),
                    ("Arrows", "Nudge (Shift: 10 px)"),
                    ("Delete", "Delete the layer"),
                    ("Ctrl+' / ;", "Grid / snapping"),
                    ("Enter / Esc", "Apply / cancel"),
                ];
                let colw = (iw - 24.0) / 2.0;
                let rows = list.len().div_ceil(2);
                let rh = ((by - 10.0 - y) / rows as f32).min(30.0);
                for (i, (k, what)) in list.iter().enumerate() {
                    let cx0 = x + (i / rows) as f32 * (colw + 24.0);
                    let cy0 = y + (i % rows) as f32 * rh;
                    let kw = c.text_width(k, Font::SmallBold).ceil() + 16.0;
                    let kr = rect(cx0, cy0 + 2.0, kw, rh - 4.0);
                    c.fill_round(kr, 7.0, p.fill);
                    c.text(k, kr, Font::SmallBold, p.t1, Align::Center);
                    let tx = cx0 + kw.max(98.0) + 10.0;
                    c.text(tr(what), rect(tx, cy0, cx0 + colw - tx, rh), Font::Small, p.t2, Align::Left);
                }
                self.buttons_right(c, right, by, &[(Btn::new(tr("Close")).primary(), Hit::Act(Act::CloseDialog))]);
            }
            Dialog::Unsaved(_) => {
                let note = crate::i18n::fill(tr("{a} has changes that are not saved yet."), &[&self.name]);
                c.text_block(&note, rect(x, y, iw, 0.0), Font::Body, p.t2);
                // the three answers: stay, leave them, save (first choice)
                let list = [cancel(), (Btn::new(tr("Don't save")), Hit::Act(Act::Discard)), (Btn::new(tr("Save")).primary(), Hit::Act(Act::SaveAndGo))];
                self.buttons_right(c, right, by, &list);
            }
            Dialog::Recover(i) => {
                let Some(copy) = self.kept.get(i) else { return };
                let name = if copy.note.name.is_empty() { tr("Untitled") } else { &copy.note.name };
                let note = crate::i18n::fill(tr("Plume Create stopped before “{a}” was saved. Here is the copy it kept, as it was then."), &[name]);
                let when = super::home::when(&copy.note.at);
                let th = c.text_height(&note, iw, Font::Body);
                c.text_block(&note, rect(x, y, iw, th), Font::Body, p.t2);
                c.text(&when, rect(x, y + th + 8.0, iw, 20.0), Font::BodyBold, p.t1, Align::Left);
                let list = [
                    (Btn::new(tr("Delete the copy")).tone(plume_ui::parts::Tone::Danger), Hit::Act(Act::CopyDelete)),
                    (Btn::new(tr("Later")), Hit::Act(Act::CloseDialog)),
                    (Btn::new(tr("Open the copy")).primary(), Hit::Act(Act::CopyOpen)),
                ];
                self.buttons_right(c, right, by, &list);
            }
            Dialog::Settings => {
                const ROW: f32 = 56.0;
                let card = c.rows_card(x, y, iw, 2, ROW);
                // the language in use by its own name; a click opens the menu of all of them
                let name = lang_choices()[lang_index(&self.set.lang)].1;
                let lw = c.drop_w(name);
                let q = c.setting(card, 0, ROW, tr("Language"), "", lw).centered(lw, BTN_H);
                let open = matches!(&self.popup, Some(Popup::Menu(m)) if m.items.iter().any(|i| matches!(i.2, Act::Lang(_))));
                c.drop(q, tr("Language"), name, self.st(&Hit::LangMenu).on(open), &Hit::LangMenu);
                self.hits.add(q, Hit::LangMenu);
                let ti = match self.set.theme.as_str() {
                    "dark" => 1,
                    "light" => 2,
                    _ => 0,
                };
                let labels = [tr("System"), tr("Dark"), tr("Light")];
                let tw = c.choices_w(&labels);
                let q = c.setting(card, 1, ROW, tr("Theme"), "", tw);
                self.segmented(c, q.centered(tw, BTN_H), &labels, ti, Sg::Theme);
                c.text(&format!("Plume Create {}", env!("CARGO_PKG_VERSION")), rect(x + 2.0, by, 220.0, BTN_H), Font::Small, p.t3, Align::Left);
                self.buttons_right(c, right, by, &[(Btn::new(tr("Close")).primary(), Hit::Act(Act::CloseDialog))]);
            }
        }
    }
}
