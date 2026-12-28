//! Painting: title bar with tabs, tools, sidebar (thumbnails, outline), the pages and what lies over them,
//! the navigation pill, search, menus, dialogs, messages and the start screen.

use super::{
    App, BAR_H, Drag, EditFor, Fit, HL_COLORS, Hit, INK_COLORS, INK_WIDTHS, Modal, SIDE_W, Status, Step, TEXT_SIZES, THUMB_W, Tab, Tool,
    draw::{self, ic},
};
use crate::{
    edit::{self, Field, FieldKind, FieldValue, Kind},
    i18n::{fill, tr},
    render::Job,
    text,
};
use plume_ui::{
    Align, Btn, Canvas, Color, EditStyle, Font, PaintCx, Rect, Role, St, Tone,
    icons::{self, Icon},
    parts::{self, BTN_H, BTN_SMALL_H, FIELD_H, MENU_ROW, MenuItem, TITLE_H, Word},
    pt, rect,
};
use std::time::Duration;
use windows::{
    Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
        WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnDemand,
    },
    core::Interface,
};

/// The pixels asked for a page that takes `w` × `h` on the screen: as many, but at most 6000 wide and `most` on a side
/// (what the graphics card holds in one picture). A larger page is shown stretched.
fn picture_size(w: f32, h: f32, most: f32) -> (u32, u32) {
    let lim = (most.min(6000.0) / w.max(1.0)).min(most / h.max(1.0)).min(1.0);
    ((w * lim).round().max(1.0) as u32, (h * lim).round().max(1.0) as u32)
}

/// What a selection of text looks like (over white or dark paper).
const SELECTION: Color = Color::hexa(0x3b82f6, 0.32);

/// The logo (PNG in the program), decoded to `px` pixels.
fn logo(wic: &IWICImagingFactory, px: u32) -> Option<IWICBitmapSource> {
    unsafe {
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(crate::LOGO).ok()?;
        let dec = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let s = wic.CreateBitmapScaler().ok()?;
        s.Initialize(&frame, px, px, WICBitmapInterpolationModeFant).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&s, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        let bmp = wic.CreateBitmapFromSource(&conv, windows::Win32::Graphics::Imaging::WICBitmapCacheOnLoad).ok()?;
        bmp.cast().ok()
    }
}

fn col3(c: [f32; 3]) -> Color {
    Color { r: c[0], g: c[1], b: c[2], a: 1.0 }
}

/// The names of the colours offered, in the order of `HL_COLORS` and of `INK_COLORS`.
fn color_names(marker: bool) -> [&'static str; 4] {
    match marker {
        true => [tr("Yellow"), tr("Green"), tr("Blue"), tr("Pink")],
        _ => [tr("Blue"), tr("Black"), tr("Red"), tr("Green")],
    }
}

/// A tool: its sign, its name, what one does with it.
fn tool_words(t: Tool) -> (&'static Icon, &'static str, &'static str) {
    match t {
        Tool::Hand => (&ic::HAND, tr("Move"), tr("Move around the pages")),
        Tool::Select => (&ic::SELECT, tr("Select"), tr("Drag over text to select it, then copy it")),
        Tool::Highlight => (&ic::MARKER, tr("Highlight"), tr("Drag over text to highlight it")),
        Tool::Note => (&ic::NOTE, tr("Note"), tr("Click to add a note")),
        Tool::Ink => (&ic::PEN, tr("Draw"), tr("Draw on the page")),
        Tool::Text => (&ic::TEXT, tr("Text"), tr("Click or drag to add text")),
        Tool::Sign => (&ic::SIGN, tr("Sign"), tr("Click to place your signature")),
    }
}

/// The sign and the keys of a menu's entry.
fn entry_look(id: &str) -> (Option<&'static Icon>, &'static str) {
    match id {
        "merge" => (Some(&ic::PAGES), ""),
        "split" => (Some(&ic::SPLIT), ""),
        "extract" => (Some(&ic::EXTRACT), ""),
        "rotate_l" => (Some(&ic::ROT_L), ""),
        "rotate_r" => (Some(&ic::ROT_R), ""),
        "delete_pages" | "delete_annot" => (Some(&icons::TRASH), ""),
        "save_as" => (Some(&ic::SAVE), "Ctrl+Shift+S"),
        "print" => (Some(&ic::PRINT), "Ctrl+P"),
        "new_signature" => (Some(&ic::SIGN), ""),
        "protect" => (Some(&ic::LOCK), ""),
        "edit_annot" => (Some(&icons::PENCIL), ""),
        "copy_text" => (Some(&icons::COPY), "Ctrl+C"),
        _ => (None, ""),
    }
}

/// "Save (Ctrl+S)".
fn with_keys(name: &str, keys: &str) -> String {
    format!("{} ({keys})", name.trim_end_matches('…'))
}

impl App {
    pub fn hovered(&self, h: &Hit) -> bool {
        self.hover.as_ref() == Some(h)
    }

    /// How a control is now, for the kit.
    pub fn st(&self, hit: &Hit) -> St {
        St::of(hit, self.hover.as_ref(), self.pressed.as_ref())
    }

    /// A button at `r`; nothing to click when it is `off`.
    pub fn button_at(&mut self, c: &mut Canvas, r: Rect, b: &Btn, off: bool, hit: Hit) {
        c.btn(r, b, self.st(&hit).off(off), &hit);
        if !off {
            self.hits.add(r, hit);
        }
    }

    /// A round button without words; `name` says what it does. `active`: what it opens is open, or it is on.
    fn icon_btn(&mut self, c: &mut Canvas, icon: &Icon, name: &str, r: Rect, hit: Hit, (active, enabled): (bool, bool)) {
        c.btn(r, &Btn::round(icon, name), self.st(&hit).on(active).off(!enabled), &hit);
        if enabled {
            self.hits.add(r, hit);
        }
    }

    pub fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let t = self.pal.skin.clone();
        c.skin(&t);
        self.hits.clear();
        self.thumb_rects.clear();
        self.pending_thumbs.clear();
        c.clear(t.bg);
        let (w, h) = (cx.w, cx.h);
        self.paint_title(c, w, cx);
        let body = rect(0.0, TITLE_H, w, h - TITLE_H);
        if self.settings_open {
            self.view = body;
            self.paint_settings(c, body);
        } else if self.tabs.is_empty() {
            self.paint_start(c, body);
        } else {
            let bar = rect(0.0, TITLE_H, w, BAR_H);
            let mut rest = rect(0.0, bar.bottom(), w, h - bar.bottom());
            // (the choices of the tool that did not fit in the bar are drawn over the pages)
            let options_over = self.paint_bar(c, bar);
            if self.set.sidebar && w > 700.0 {
                let side = rest.cut_left(SIDE_W);
                self.view = rest;
                self.relayout();
                self.paint_side(c, side);
            } else {
                self.view = rest;
                self.relayout();
            }
            self.paint_pages(c, rest);
            if options_over {
                self.paint_options_over(c, rest);
            }
            self.paint_nav(c, rest);
            if self.search_open {
                self.paint_search(c, rest);
            }
        }
        self.paint_menu(c, w, h);
        let field = self.paint_modal(c, w, h);
        if let Some((text, _)) = self.toast.clone() {
            // (above the page buttons)
            c.toast(w, h - if self.tabs.is_empty() || self.settings_open { 0.0 } else { 44.0 }, None, &text, &"toast");
        }
        self.place_edit(field);
    }

    // ───────────────────────── title bar ─────────────────────────

    fn paint_title(&mut self, c: &mut Canvas, w: f32, cx: &PaintCx) {
        let t = self.pal.skin.clone();
        let wic = self.wic.clone();
        let px = (20.0 * c.scale()).round() as u32;
        let name_w = c.text_width("Plume PDF", Font::BodyBold).ceil();
        c.app_name(18.0, name_w + 34.0, "Plume PDF", cx.active, 0xF00D_0000 + px as u64, || logo(&wic, px));
        let cap_x = w - 3.0 * parts::CAPTION_W;
        let x0 = 48.0 + name_w + 22.0;
        let n = self.tabs.len();
        let room = (cap_x - x0 - 60.0).max(0.0);
        // tabs get narrower as there are more; past that, the ones around the tab in use are shown
        let tw = if n > 0 { (room / n as f32).clamp(110.0, 220.0) } else { 0.0 };
        let shown = if n > 0 { ((room / tw).floor() as usize).clamp(1, n) } else { 0 };
        let first = (self.cur + 1).saturating_sub(shown).min(n - shown);
        let mut x = x0;
        for i in first..first + shown {
            let r = rect(x, 6.0, tw - 4.0, BTN_H);
            let active = i == self.cur && !self.settings_open;
            let hit = Hit::Tab(i);
            let (name, dirty) = (self.tabs[i].name.clone(), self.tabs[i].dirty);
            let over = self.hovered(&hit) || self.hovered(&Hit::TabClose(i));
            let hot = c.ease(&hit, 9, over as u8 as f32, 0.12);
            c.fill_round(r, 10.0, if active { t.fill2 } else { t.hover.fade(hot) });
            let st = self.st(&hit).on(active);
            // (a shortened name is given whole by the tooltip)
            if c.text_width(&name, Font::BodyBold) > r.w - 58.0 {
                c.note_tip(r, Role::Tab, &name, st, &hit);
            } else {
                c.note(r, Role::Tab, &name, st, &hit);
            }
            self.hits.add(r, hit);
            c.icon(&ic::DOC, rect(r.x + 10.0, r.y + 9.0, 14.0, 14.0), if active { parts::readable(t.accent, t.bg) } else { t.t3 });
            let (font, ink) = if active { (Font::BodyBold, t.t1) } else { (Font::Body, t.t2) };
            c.secret(|c| c.text(&name, rect(r.x + 30.0, r.y, r.w - 58.0, r.h), font, ink, Align::Left));
            let xr = rect(r.right() - 27.0, r.y + 4.0, 24.0, 24.0);
            let xh = Hit::TabClose(i);
            if dirty && !self.hovered(&xh) {
                // changes not saved: a dot, which becomes the cross under the pointer
                c.fill_round(xr.centered(8.0, 8.0), 4.0, t.accent);
                c.note_tip(xr, Role::Button, tr("Close the tab"), St::default(), &xh);
                self.hits.add(xr, xh);
            } else {
                self.button_at(c, xr, &Btn::round(&icons::CLOSE, tr("Close the tab")), false, xh);
            }
            x += tw;
        }
        if n > 0 {
            let r = rect(x + 2.0, 8.0, BTN_SMALL_H, BTN_SMALL_H);
            self.icon_btn(c, &icons::PLUS, &with_keys(tr("Open a PDF"), "Ctrl+O"), r, Hit::NewTab, (false, true));
        }
        let ids = [Hit::Min, Hit::Max, Hit::Close];
        let hot = ids.iter().position(|h| self.hovered(h) || self.pressed.as_ref() == Some(h));
        for (r, id) in c.window_buttons(w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    // ───────────────────────── toolbar ─────────────────────────

    /// The bar: the file, the tools with their names, the choices of the one taken, the view. True when these choices
    /// did not fit in it.
    fn paint_bar(&mut self, c: &mut Canvas, r: Rect) -> bool {
        let t = self.pal.skin.clone();
        c.hline(r.x, r.bottom() - 0.5, r.w, t.sep);
        let editable = self.tab().is_some_and(Tab::editable);
        let (undo, redo) = self.tab().map(|t| (!t.undo.is_empty(), !t.redo.is_empty())).unwrap_or_default();
        let dirty = self.tab().is_some_and(|t| t.dirty);
        let y = r.y + (r.h - 34.0) / 2.0;
        let b = |x: f32| rect(x, y, 34.0, 34.0);
        // the file
        let mut x = r.x + 12.0;
        let file: [(&Icon, String, &'static str, bool); 6] = [
            (&icons::SIDEBAR, tr("Pages and outline").into(), "sidebar", true),
            (&icons::FOLDER, with_keys(tr("Open a PDF"), "Ctrl+O"), "open", true),
            (&ic::SAVE, with_keys(tr("Save"), "Ctrl+S"), "save", editable),
            (&ic::PRINT, with_keys(tr("Print…"), "Ctrl+P"), "print", true),
            (&ic::UNDO, with_keys(tr("Undo"), "Ctrl+Z"), "undo", undo),
            (&ic::REDO, with_keys(tr("Redo"), "Ctrl+Y"), "redo", redo),
        ];
        for (icon, name, id, on) in file {
            if id == "undo" {
                x += 8.0;
            }
            self.icon_btn(c, icon, &name, b(x), Hit::Btn(id), (false, on));
            if id == "save" && dirty {
                c.fill_round(rect(x + 23.0, y + 5.0, 8.0, 8.0), 4.0, t.accent);
            }
            x += 36.0;
        }
        x += 8.0;
        c.vline(x, r.y + 14.0, r.h - 28.0, t.sep);
        x += 9.0;
        let left = x;
        // the view, from the right (drawn last: Tab goes through the bar from left to right)
        let rx = r.right() - 8.0 - 4.0 * 36.0;
        // the tools, named; without their names in a window too narrow for them
        let widths = Tool::ALL.map(|t| (c.text_width(tool_words(t).1, Font::Small).ceil() + 16.0).max(54.0));
        let named = left + widths.iter().map(|w| w + 2.0).sum::<f32>() < rx;
        for (tool, w) in Tool::ALL.into_iter().zip(widths) {
            let q = if named { rect(x, r.y + 5.0, w, r.h - 10.0) } else { b(x) };
            self.paint_tool(c, q, tool, named, !tool.edits() || editable);
            x += if named { w + 2.0 } else { 36.0 };
        }
        // the choices of the tool taken, beside it
        let w = self.options_w(c);
        let fits = x + 19.0 + w < rx - 8.0;
        if w > 0.0 && fits {
            c.vline(x + 6.0, r.y + 14.0, r.h - 28.0, t.sep);
            self.paint_options(c, x + 19.0, r.y + r.h / 2.0);
        }
        let more = self.menu.as_ref().is_some_and(|m| m.more);
        let view: [(&Icon, String, &'static str, bool); 4] = [
            (&icons::SEARCH, with_keys(tr("Find in the document"), "Ctrl+F"), "search", self.search_open),
            (&ic::MOON, tr("Dark pages").into(), "dark_pages", self.set.dark_pages),
            (&icons::MORE, parts::word(Word::More).into(), "more", more),
            (&icons::GEAR, tr("Settings").into(), "settings", false),
        ];
        for (i, (icon, name, id, on)) in view.into_iter().enumerate() {
            self.icon_btn(c, icon, &name, b(rx + i as f32 * 36.0), Hit::Btn(id), (on, true));
        }
        w > 0.0 && !fits
    }

    /// A tool of the bar: its sign over its name.
    fn paint_tool(&mut self, c: &mut Canvas, r: Rect, tool: Tool, named: bool, enabled: bool) {
        let t = self.pal.skin.clone();
        let (icon, name, words) = tool_words(tool);
        let hit = Hit::Tool(tool);
        let on = self.tool == tool;
        let st = self.st(&hit).on(on).off(!enabled);
        let hot = c.ease(&hit, 9, (st.hot && enabled) as u8 as f32, 0.12);
        let k = c.ease(&hit, 8, on as u8 as f32, 0.12);
        let rad = if named { 11.0 } else { r.h / 2.0 };
        c.fill_round(r, rad, t.hover.fade(hot).mix(t.accent.fade(if t.dark { 0.24 } else { 0.15 }), k));
        let ink = if !enabled {
            t.t4
        } else if on {
            parts::readable(t.accent, if t.dark { Color::hex(0x26262a) } else { Color::hex(0xf2f2f7) })
        } else {
            t.t2.mix(t.t1, hot)
        };
        if named {
            c.icon(icon, rect(r.x + (r.w - 18.0) / 2.0, r.y + 7.0, 18.0, 18.0), ink);
            let (font, words_ink) = if on { (Font::SmallBold, t.t1) } else { (Font::Small, ink) };
            c.secret(|c| c.text(name, rect(r.x, r.y + 28.0, r.w, 17.0), font, words_ink, Align::Center));
        } else {
            c.icon(icon, r.centered(18.0, 18.0), ink);
        }
        c.note_tip(r, Role::Button, &format!("{name} ({}) · {words}", tool.key()), st, &hit);
        if enabled {
            self.hits.add(r, hit);
        }
    }

    /// The width the choices of the tool taken need (0: it has none).
    fn options_w(&self, c: &mut Canvas) -> f32 {
        const COLORS: f32 = 4.0 * 30.0;
        if self.tool.edits() && !self.tab().is_some_and(Tab::editable) {
            return 0.0;
        }
        match self.tool {
            Tool::Hand | Tool::Note => 0.0,
            Tool::Select => c.btn_w(&Btn::new(tr("Copy")).icon(&icons::COPY)),
            Tool::Highlight => COLORS + 14.0 + 3.0 * 32.0,
            Tool::Ink => COLORS + 14.0 + 3.0 * 32.0,
            Tool::Text => COLORS + 14.0 + 4.0 * 36.0 + 6.0,
            Tool::Sign => c.btn_w(&Btn::new(tr("New signature…"))),
        }
    }

    /// The choices of the tool taken, from `x`, centred on `cy`.
    fn paint_options(&mut self, c: &mut Canvas, x: f32, cy: f32) {
        let t = self.pal.skin.clone();
        let mut x = x;
        let (b, off, id) = match self.tool {
            Tool::Select => (Btn::new(tr("Copy")).icon(&icons::COPY), self.text_sel.is_none(), "copy_text"),
            Tool::Sign => (Btn::new(tr("New signature…")), false, "new_signature"),
            _ => (Btn::default(), true, ""),
        };
        if !id.is_empty() {
            let w = c.btn_w(&b);
            self.button_at(c, rect(x, cy - BTN_H / 2.0, w, BTN_H), &b, off, Hit::Btn(id));
            return;
        }
        let (cols, cur) = match self.tool {
            Tool::Highlight if self.set.mark == 0 => (HL_COLORS, self.set.hl_color),
            Tool::Highlight | Tool::Ink | Tool::Text => (INK_COLORS, self.set.ink_color),
            _ => return,
        };
        let marker = self.tool == Tool::Highlight && self.set.mark == 0;
        for (i, (col, name)) in cols.into_iter().zip(color_names(marker)).enumerate() {
            let q = rect(x, cy - 15.0, 30.0, 30.0);
            let hit = Hit::Swatch(i);
            let st = self.st(&hit).on(i == cur);
            let k = c.ease(&hit, 8, st.on as u8 as f32, 0.14);
            let d = 21.0 - 3.0 * k + if st.hot && !st.on { 2.0 } else { 0.0 };
            c.fill_round(q.centered(d, d), d / 2.0, col3(col));
            c.stroke_round(q.centered(d, d), d / 2.0, t.t3.fade(0.8), 1.0);
            c.stroke_round(q.centered(26.0, 26.0), 13.0, t.t1.fade(k), 2.0);
            c.note_tip(q, Role::Button, name, st, &hit);
            self.hits.add(q, hit);
            x += 30.0;
        }
        x += 14.0;
        if self.tool == Tool::Highlight {
            // the three marks, drawn on a letter
            for (i, name) in [tr("Highlight"), tr("Underline"), tr("Strike out")].into_iter().enumerate() {
                let q = rect(x, cy - 15.0, 30.0, 30.0);
                let hit = Hit::Mark(i);
                let st = self.st(&hit).on(self.set.mark == i);
                c.fill_round(q, 15.0, if st.on { t.fill2 } else { t.hover.fade(st.hot as u8 as f32) });
                let ink = if st.on { t.t1 } else { t.t2 };
                if i == 0 {
                    c.fill_round(q.centered(18.0, 15.0), 3.0, col3(HL_COLORS[self.set.hl_color]).fade(0.55));
                }
                c.text("A", q, Font::BodyBold, ink, Align::Center);
                if i > 0 {
                    let y = if i == 1 { q.y + 23.0 } else { q.y + 15.0 };
                    c.fill(rect(q.x + 8.0, y, 14.0, 1.5), ink);
                }
                c.note_tip(q, Role::Button, name, st, &hit);
                self.hits.add(q, hit);
                x += 32.0;
            }
        } else if self.tool == Tool::Ink {
            // the three pens, drawn as they write
            for (i, (w, name)) in INK_WIDTHS.into_iter().zip([tr("Thin"), tr("Medium"), tr("Thick")]).enumerate() {
                let q = rect(x, cy - 15.0, 30.0, 30.0);
                let hit = Hit::Width(i);
                let st = self.st(&hit).on((self.set.ink_width - w).abs() < 0.01);
                c.fill_round(q, 15.0, if st.on { t.fill2 } else { t.hover.fade(st.hot as u8 as f32) });
                let h = w * 1.3 + 0.7;
                c.fill_round(q.centered(16.0, h), h / 2.0, if st.on { t.t1 } else { t.t2 });
                c.note_tip(q, Role::Button, name, st, &hit);
                self.hits.add(q, hit);
                x += 32.0;
            }
        } else if self.tool == Tool::Text {
            let labels = TEXT_SIZES.map(|s| s.to_string());
            let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
            let ids: Vec<Hit> = (0..refs.len()).map(Hit::TextSize).collect();
            let cur = TEXT_SIZES.iter().position(|s| (s - self.set.text_size).abs() < 0.01).unwrap_or(usize::MAX);
            let hot = ids.iter().position(|h| self.hovered(h));
            let q = rect(x, cy - BTN_H / 2.0, 4.0 * 36.0 + 6.0, BTN_H);
            for (r, id) in c.choices(q, &refs, cur, hot, &ids).into_iter().zip(ids) {
                self.hits.add(r, id);
            }
            c.tip(q, tr("Text size"), &"text size");
        }
    }

    /// The same choices over the top of the pages, when the bar has no room for them.
    fn paint_options_over(&mut self, c: &mut Canvas, area: Rect) {
        let w = self.options_w(c) + 28.0;
        // (under the search box when it is open)
        let y = area.y + if self.search_open { 68.0 } else { 12.0 };
        let r = rect((area.right() - w - 18.0).max(area.x + 4.0), y, w, 44.0);
        self.floating(c, r);
        self.paint_options(c, r.x + 14.0, r.y + 22.0);
    }

    /// The ground of what floats over the pages (it swallows the clicks around its buttons).
    fn floating(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.pal.skin.clone();
        draw::shadow(c, r, r.h / 2.0, if t.dark { 2.0 } else { 1.0 });
        c.fill_round(r, r.h / 2.0, if t.dark { Color::hex(0x2a2a2d) } else { Color::hex(0xfbfbfd) });
        c.stroke_round(r, r.h / 2.0, t.ring, 1.0);
        self.hits.add(r, Hit::Shade);
    }

    // ───────────────────────── sidebar ─────────────────────────

    fn paint_side(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.pal.skin.clone();
        c.fill(r, t.bg2);
        c.vline(r.right() - 0.5, r.y, r.h, t.sep);
        // Pages | Outline
        let labels = [tr("Pages"), tr("Outline")];
        let ids = [Hit::SideTab(0), Hit::SideTab(1)];
        let hot = ids.iter().position(|h| self.hovered(h));
        let seg = rect(r.x + 14.0, r.y + 12.0, r.w - 28.0, BTN_H);
        for (q, id) in c.choices(seg, &labels, self.side_tab.min(1) as usize, hot, &ids).into_iter().zip(ids) {
            self.hits.add(q, id);
        }
        let sel_n = self.tab().map(|t| t.sel.len()).unwrap_or(0);
        let foot = if self.side_tab == 0 && sel_n > 0 { 52.0 } else { 0.0 };
        let list = rect(r.x, r.y + 54.0, r.w - 1.0, r.h - 54.0 - foot);
        self.side_view = list.h;
        c.clip(list);
        if self.side_tab == 0 {
            self.paint_thumbs(c, list);
        } else {
            self.paint_outline(c, list);
        }
        c.unclip();
        let mut st = self.st(&Hit::SideScroll);
        st.down |= matches!(self.drag, Some(Drag::SideScroll { .. }));
        if let Some(q) = c.scroll_bar(list, self.side_h, self.side_scroll, st, &Hit::SideScroll) {
            self.hits.add(q, Hit::SideScroll);
        }
        if foot > 0.0 {
            // what can be done with the pages chosen
            let f = rect(r.x, r.bottom() - foot, r.w, foot);
            c.hline(f.x, f.y, f.w, t.sep);
            let label = if sel_n == 1 { tr("1 page").to_string() } else { fill(tr("{n} pages"), &[&sel_n.to_string()]) };
            c.text(&label, rect(f.x + 16.0, f.y, 64.0, f.h), Font::SmallBold, t.t1, Align::Left);
            let editable = self.tab().is_some_and(Tab::editable);
            let acts: [(&Icon, &str, &'static str); 4] = [
                (&ic::ROT_L, tr("Rotate left"), "rotate_l"),
                (&ic::ROT_R, tr("Rotate right"), "rotate_r"),
                (&ic::EXTRACT, tr("Save pages as a new file…"), "extract"),
                (&icons::TRASH, tr("Delete pages"), "delete_pages"),
            ];
            let x = f.right() - 8.0 - 4.0 * BTN_H;
            for (i, (icon, name, id)) in acts.into_iter().enumerate() {
                self.icon_btn(c, icon, name, rect(x + i as f32 * BTN_H, f.y + 10.0, BTN_H, BTN_H), Hit::Btn(id), (false, editable));
            }
        }
    }

    fn paint_thumbs(&mut self, c: &mut Canvas, list: Rect) {
        let p = self.pal.clone();
        let t = p.skin.clone();
        let Some(tab) = self.tab() else { return };
        let sizes = tab.sizes();
        let (ver, sel, dark) = (tab.ver, tab.sel.clone(), self.set.dark_pages);
        let cur = self.current_page();
        let scale = c.scale();
        let height = |s: &(f32, f32)| (s.1 * (THUMB_W / s.0.max(1.0)).min(150.0 / s.1.max(1.0))).round() + 38.0;
        self.side_h = sizes.iter().map(height).sum::<f32>() + 12.0;
        // the page being read stays in sight in the column (not while the column is scrolled or a page moved in it)
        let held = matches!(self.drag, Some(Drag::Thumb { .. } | Drag::SideScroll { .. }));
        if self.side_page != cur && !held {
            self.side_page = cur;
            let y: f32 = sizes.iter().take(cur).map(height).sum();
            let h = sizes.get(cur).map(height).unwrap_or(0.0);
            if y < self.side_scroll || y + h > self.side_scroll + list.h {
                self.side_scroll = y - (list.h - h) / 2.0;
            }
        }
        self.side_scroll = self.side_scroll.clamp(0.0, (self.side_h - list.h).max(0.0));
        let mut y = list.y + 2.0 - self.side_scroll;
        let mut wanted = Vec::new();
        let drag_to = match &self.drag {
            Some(Drag::Thumb { active: true, to, .. }) => Some(*to),
            _ => None,
        };
        let accent = parts::readable(t.accent, t.bg2);
        for (i, s) in sizes.iter().enumerate() {
            let k = (THUMB_W / s.0.max(1.0)).min(150.0 / s.1.max(1.0));
            let (tw, th) = ((s.0 * k).round(), (s.1 * k).round());
            let item = rect(list.x + 14.0, y, list.w - 28.0, th + 34.0);
            let page = rect(list.x + ((list.w - tw) / 2.0).round(), y + 8.0, tw, th);
            if item.bottom() >= list.y && item.y <= list.bottom() {
                let hit = Hit::Thumb(i);
                let (here, chosen) = (i == cur, sel.contains(&i));
                let hot = c.ease(&hit, 9, self.hovered(&hit) as u8 as f32, 0.08);
                c.fill_round(item, parts::ROW_R, if chosen { t.fill2 } else { t.hover.fade(hot) });
                c.note(item, Role::Item, &fill(tr("Page {n}"), &[&(i + 1).to_string()]), self.st(&hit).on(chosen), &hit);
                draw::shadow(c, page, 1.0, 0.8);
                c.fill(page, if dark { p.paper_dark } else { Color::hex(0xffffff) });
                let job = Job { ver, page: i, w: (tw * scale).round() as u32, h: (th * scale).round() as u32, dark };
                if let Some(px) = self.pixels(&job) {
                    self.blit(c, &job, &px, page);
                } else if let Some((j, px)) = self.fallback(&job) {
                    self.blit(c, &j, &px, page);
                }
                wanted.push(job);
                // the page being read: a frame, and its number in a pill
                let n = (i + 1).to_string();
                let nr = rect(item.x, page.bottom() + 5.0, item.w, 18.0);
                if here {
                    c.stroke_round(page.inset(-2.5), 3.0, t.accent, 2.0);
                    let w = c.text_width(&n, Font::SmallBold).ceil() + 16.0;
                    c.fill_round(nr.centered(w, 18.0), 9.0, t.accent.fade(if t.dark { 0.24 } else { 0.15 }));
                }
                // chosen: a tick on its corner (the frame says something else, the page being read)
                if chosen {
                    let q = rect(page.right() - 13.0, page.y - 7.0, 20.0, 20.0);
                    c.fill_round(q, 10.0, t.accent);
                    c.icon_stroke(&icons::CHECK, q.centered(11.0, 11.0), parts::ink_on(t.accent), 2.6);
                }
                let (font, ink) = if here { (Font::SmallBold, accent) } else { (Font::Small, t.t2) };
                c.secret(|c| c.text(&n, nr, font, ink, Align::Center));
                self.hits.add(item.intersect(&list), hit);
            }
            self.thumb_rects.push((i, item));
            if drag_to == Some(i) {
                c.fill_round(rect(item.x + 6.0, item.y - 3.0, item.w - 12.0, 3.0), 1.5, t.accent);
            }
            y += th + 38.0;
        }
        if drag_to == Some(sizes.len()) {
            c.fill_round(rect(list.x + 20.0, y - 3.0, list.w - 40.0, 3.0), 1.5, t.accent);
        }
        self.pending_thumbs = wanted;
    }

    fn paint_outline(&mut self, c: &mut Canvas, list: Rect) {
        const ROW: f32 = 34.0;
        let t = self.pal.skin.clone();
        let Some(tab) = self.tab() else { return };
        let items = tab.outline.clone();
        if items.is_empty() {
            c.icon(&ic::OUTLINE, rect(list.x + (list.w - 22.0) / 2.0, list.y + 40.0, 22.0, 22.0), t.t3);
            let (words, q) = (tr("No bookmarks in this file."), rect(list.x + 20.0, list.y + 74.0, list.w - 40.0, 20.0));
            if c.text_width(words, Font::Small) <= q.w {
                c.text(words, q, Font::Small, t.t3, Align::Center);
            } else {
                c.text_block(words, q, Font::Small, t.t3);
            }
            (self.side_h, self.side_scroll) = (0.0, 0.0);
            return;
        }
        // the part being read: the last one that starts at this page or before
        let cur = self.current_page();
        let here = items.iter().rposition(|i| i.page <= cur);
        self.side_h = items.len() as f32 * ROW + 12.0;
        self.side_scroll = self.side_scroll.clamp(0.0, (self.side_h - list.h).max(0.0));
        let mut y = list.y + 2.0 - self.side_scroll;
        for (i, it) in items.iter().enumerate() {
            let row = rect(list.x + 10.0, y, list.w - 20.0, ROW);
            if row.bottom() >= list.y && row.y <= list.bottom() {
                let hit = Hit::Outline(i);
                c.row(row, &it.title, self.st(&hit).on(here == Some(i)), &hit);
                let ind = 10.0 + it.level.min(5) as f32 * 14.0;
                let words = rect(row.x + ind, row.y, row.w - ind - 38.0, row.h);
                let font = if it.level == 0 { Font::BodyBold } else { Font::Body };
                if c.text_width(&it.title, font) > words.w {
                    c.tip(words, &it.title, &("outline", i));
                }
                c.secret(|c| c.text(&it.title, words, font, t.t1, Align::Left));
                c.text(&(it.page + 1).to_string(), rect(row.right() - 38.0, row.y, 28.0, row.h), Font::Small, t.t3, Align::Right);
                self.hits.add(row.intersect(&list), hit);
            }
            y += ROW;
        }
    }

    // ───────────────────────── pages ─────────────────────────

    fn paint_pages(&mut self, c: &mut Canvas, area: Rect) {
        let p = self.pal.clone();
        c.fill(area, p.skin.bg2);
        let Some(t) = self.tab() else { return };
        match &t.status {
            Status::Loading if t.win_sizes.is_empty() && t.geoms.is_empty() => {
                c.text(tr("Opening…"), area, Font::Body, p.skin.t3, Align::Center);
                let thumbs = std::mem::take(&mut self.pending_thumbs);
                self.want(thumbs);
                return;
            }
            Status::Password { .. } => {
                let y = c.empty(area, &ic::LOCK, tr("This file is protected"), tr("It needs a password to open."));
                let b = Btn::new(tr("Enter the password")).primary();
                let bw = c.btn_w(&b);
                self.button_at(c, rect(area.x + (area.w - bw) / 2.0, y, bw, BTN_H), &b, false, Hit::Btn("password"));
                return;
            }
            Status::Failed(e) => {
                let e = e.clone();
                c.empty(area, &ic::DOC, tr("This file could not be opened"), &e);
                return;
            }
            _ => {}
        }
        let k = t.k();
        let (ver, sx, sy, dark) = (t.ver, t.sx, t.sy, self.set.dark_pages);
        let rects = t.rects.clone();
        let scale = c.scale();
        // SAFETY: the target being drawn on, asked for a number.
        let most = unsafe { c.target().GetMaximumBitmapSize() }.clamp(2048, 16384) as f32;
        let settled = self.zoom_changed.elapsed() > Duration::from_millis(160);
        let center = sy + area.h / 2.0;
        let mut wanted: Vec<(f32, Job)> = Vec::new();
        c.clip(area);
        for (i, r) in rects.iter().enumerate() {
            let sr = rect(r.x - sx + area.x, r.y - sy + area.y, r.w, r.h);
            let near = sr.bottom() >= area.y - area.h * 0.6 && sr.y <= area.bottom() + area.h * 0.6;
            if !near {
                continue;
            }
            let (jw, jh) = picture_size(sr.w * scale, sr.h * scale, most);
            let job = Job { ver, page: i, w: jw, h: jh, dark };
            let visible = sr.bottom() >= area.y && sr.y <= area.bottom();
            if !visible {
                // just above or below: asked for ahead of time
                if settled {
                    wanted.push((f32::MAX / 2.0, job));
                }
                continue;
            }
            draw::shadow(c, sr, 2.0, if p.dark { 2.2 } else { 1.0 });
            c.fill(sr, if dark { p.paper_dark } else { Color::hex(0xffffff) });
            let exact = self.pixels(&job);
            match exact {
                Some(px) => self.blit(c, &job, &px, sr),
                None => {
                    let fb = self.fallback(&job);
                    let has = fb.is_some();
                    if let Some((j, px)) = fb {
                        self.blit(c, &j, &px, sr);
                    }
                    if settled || !has {
                        wanted.push(((r.y + r.h / 2.0 - center).abs(), job));
                    }
                }
            }
            self.hits.add(sr.intersect(&area), Hit::Page(i));
            self.paint_overlays(c, i, sr, k);
        }
        self.paint_drag_preview(c, k);
        c.unclip();
        // scrollbar
        if let Some((ch, sy)) = self.tab().map(|t| (t.content.1, t.sy)) {
            let mut st = self.st(&Hit::VScroll);
            st.down |= matches!(self.drag, Some(Drag::VScroll { .. }));
            if let Some(q) = c.scroll_bar(area, ch, sy, st, &Hit::VScroll) {
                self.hits.add(q, Hit::VScroll);
            }
        }
        // the page in the middle first, thumbnails after the pages
        wanted.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut jobs: Vec<Job> = std::mem::take(&mut self.pending_thumbs);
        jobs.extend(wanted.into_iter().map(|w| w.1));
        self.want(jobs);
    }

    /// Search matches, form fields and the annotations being made, over page `i` (screen rect `sr`).
    fn paint_overlays(&mut self, c: &mut Canvas, i: usize, sr: Rect, k: f32) {
        let p = self.pal.clone();
        let Some(t) = self.tab() else { return };
        let g = t.geom(i);
        let to = |v: [f32; 4]| rect(sr.x + v[0] * k, sr.y + v[1] * k, v[2] * k, v[3] * k);
        // search
        if self.search_open && !t.found.is_empty() {
            let cur = t.found.get(t.found_i).copied();
            let boxes: Vec<(bool, Rect)> = t
                .found
                .iter()
                .filter(|f| f.page == i)
                .flat_map(|f| {
                    let is_cur = Some(*f) == cur;
                    t.texts.get(i).map(|pt_| text::line_boxes(pt_, f.start, f.len)).unwrap_or_default().into_iter().map(move |b| (is_cur, b))
                })
                .map(|(cur, b)| (cur, to(g.view_rect(b))))
                .collect();
            for (is_cur, b) in boxes {
                let b = b.inset(-1.5);
                c.fill_round(b, 2.0, if is_cur { Color::hexa(0xff9f0a, 0.5) } else { Color::hexa(0xffd60a, 0.35) });
                if is_cur {
                    c.stroke_round(b, 2.0, Color::hex(0xff9f0a), 1.5);
                }
            }
        }
        // the text selected
        for b in self.sel_boxes(i) {
            c.fill_round(to(b).inset(-1.0), 2.0, SELECTION);
        }
        self.paint_old(c, i, sr, k);
        let Some(t) = self.tab() else { return };
        // form fields (a read-only one, or a box not shown, offers nothing)
        let fields: Vec<(usize, Rect, Field, Option<FieldValue>)> = t
            .fields
            .iter()
            .enumerate()
            .filter(|(_, f)| f.page == i && !f.locked())
            .map(|(j, f)| (j, to(g.view_rect(f.rect)), f.clone(), t.values.get(&f.id).cloned()))
            .collect();
        for (j, fr, f, pending) in fields {
            let hit = Hit::Field(j);
            let editing = self.edit_for == Some(EditFor::Field(j));
            let live = self.hovered(&hit) || editing;
            c.fill_round(fr, 2.0, Color::hexa(0x3b82f6, if live { 0.17 } else { 0.09 }));
            c.stroke_round(fr, 2.0, Color::hexa(0x3b82f6, if live { 0.95 } else { 0.45 }), if editing { 2.0 } else { 1.0 });
            // for the keyboard and screen readers: what it is, its name in the form
            let on = match &pending {
                Some(FieldValue::Check(on)) => *on,
                Some(FieldValue::Radio(v)) => v.as_deref() == Some(f.state.as_slice()),
                _ => f.on,
            };
            let box_ = matches!(f.kind, FieldKind::Check | FieldKind::Radio);
            c.note(fr, if box_ { Role::Toggle } else { Role::Field }, &f.name, self.st(&hit).on(on && box_), &hit);
            let black = Color::hex(0x000000);
            match pending {
                Some(FieldValue::Text(s)) if !editing => {
                    let s = if f.password() { "*".repeat(s.chars().count()) } else { s };
                    c.fill(fr.inset(1.0), Color::hex(0xffffff));
                    let many = f.multiline();
                    field_text(c, &s, fr, k, many, black);
                }
                Some(FieldValue::Radio(chosen)) if f.kind == FieldKind::Radio => {
                    c.fill(fr.inset(1.0), Color::hex(0xffffff));
                    if chosen.as_deref() == Some(f.state.as_slice()) {
                        let d = fr.w.min(fr.h) * 0.5;
                        c.fill_round(fr.centered(d, d), d / 2.0, black);
                    }
                }
                Some(FieldValue::Choice(chosen)) if f.kind == FieldKind::Combo => {
                    c.fill(fr.inset(1.0), Color::hex(0xffffff));
                    let s = chosen.first().and_then(|&o| f.options.get(o)).map(|o| o.1.clone()).unwrap_or_default();
                    field_text(c, &s, fr, k, false, black);
                }
                Some(FieldValue::Choice(chosen)) if f.kind == FieldKind::List => {
                    // the rows as they will be written in the file (`edit::list_look`)
                    c.fill(fr.inset(1.0), Color::hex(0xffffff));
                    let (size, row, rows) = edit::list_rows(f.rect[3] - f.rect[1]);
                    let top = edit::list_top(f.options.len(), &chosen, f.top, rows);
                    for (r, (o, opt)) in f.options.iter().enumerate().skip(top).take(rows).enumerate() {
                        let rr = rect(fr.x + k, fr.y + (1.0 + r as f32 * row) * k, fr.w - 2.0 * k, row * k);
                        if chosen.contains(&o) {
                            c.fill(rr, Color { r: 0.6, g: 0.75, b: 0.85, a: 1.0 });
                        }
                        let top = rr.y + (row - ((row - size) / 2.0 + size * 0.22) - size * crate::fonts::ASCENT) * k;
                        c.clip(rr);
                        draw::text(c, &opt.1, (rr.x + k, top), None, size * k, row * k, black);
                        c.unclip();
                    }
                }
                Some(FieldValue::Check(_) | FieldValue::Radio(_)) if f.kind == FieldKind::Check => {
                    c.fill(fr.inset(1.0), Color::hex(0xffffff));
                    if on {
                        let s = fr.w.min(fr.h);
                        let q = fr.centered(s, s);
                        draw::polyline(
                            c,
                            &[(q.x + s * 0.2, q.y + s * 0.48), (q.x + s * 0.42, q.y + s * 0.72), (q.x + s * 0.8, q.y + s * 0.24)],
                            (s * 0.12).max(1.0),
                            Color::hex(0x000000),
                        );
                    }
                }
                _ => {}
            }
            self.hits.add(fr, hit);
        }
        // annotations being made
        let Some(t) = self.tab() else { return };
        let annots: Vec<(usize, crate::edit::Annot)> = t.annots.iter().enumerate().filter(|(_, a)| a.page == i).map(|(j, a)| (j, a.clone())).collect();
        for (j, a) in annots {
            let r = to(a.rect);
            let selected = self.selected == Some(j);
            match a.kind {
                Kind::Highlight | Kind::Underline | Kind::StrikeOut => {
                    for b in &a.boxes {
                        let br = to(*b);
                        c.fill(to(a.kind.mark_box(*b)), col3(a.color).fade(if a.kind == Kind::Highlight { 0.42 } else { 1.0 }));
                        self.hits.add(br, Hit::Annot(j));
                    }
                }
                Kind::Note => {
                    c.fill_round(r, 3.0 * k.min(2.0), col3(a.color));
                    c.stroke_round(r, 3.0 * k.min(2.0), col3(a.color).mix(Color::hex(0x000000), 0.45), 1.0);
                    for (fy, fw) in [(0.32, 0.56), (0.5, 0.56), (0.68, 0.38)] {
                        c.fill(rect(r.x + r.w * 0.22, r.y + r.h * fy - 0.6, r.w * fw, 1.3), Color::hexa(0x000000, 0.55));
                    }
                    if (selected || self.hovered(&Hit::Annot(j))) && !a.text.is_empty() {
                        note_card(c, r, &a.text, "", self.view);
                    }
                    self.hits.add(r, Hit::Annot(j));
                }
                Kind::Ink | Kind::Signature => {
                    for s in &a.strokes {
                        let pts: Vec<(f32, f32)> = s.iter().map(|q| (r.x + q[0] * r.w, r.y + q[1] * r.h)).collect();
                        draw::polyline(c, &pts, (a.width * k).max(1.0), col3(a.color));
                    }
                    self.hits.add(r.inset(-4.0), Hit::Annot(j));
                }
                Kind::Text => {
                    if a.text.is_empty() {
                        c.stroke_round(r, 2.0, p.skin.accent.fade(0.7), 1.0);
                    }
                    let (size, w) = (a.width * k, edit::text_box_width(a.rect[2], a.width) * k);
                    draw::text(c, &a.text, (r.x + 2.0 * k, r.y + 2.0 * k), Some(w), size, size * 1.2, col3(a.color));
                    self.hits.add(r, Hit::Annot(j));
                }
            }
            if selected {
                let fr = r;
                draw::frame(c, fr, p.skin.accent);
                if matches!(a.kind, Kind::Ink | Kind::Signature | Kind::Text) {
                    let hr = rect(fr.right() - 2.0, fr.bottom() - 2.0, 10.0, 10.0);
                    c.fill_round(hr, 5.0, p.skin.accent);
                    c.stroke_round(hr, 5.0, Color::hex(0xffffff), 1.5);
                    self.hits.add(hr.inset(-4.0), Hit::Handle(j));
                }
            }
        }
    }

    /// The annotations already in the document: the page shows them; here, what they say and which one is selected.
    fn paint_old(&mut self, c: &mut Canvas, i: usize, sr: Rect, k: f32) {
        let Some(t) = self.tab().filter(|t| t.editable()) else { return };
        let to = |v: [f32; 4]| rect(sr.x + v[0] * k, sr.y + v[1] * k, v[2] * k, v[3] * k);
        let all: Vec<(usize, crate::annots::Old)> = t.old.iter().enumerate().filter(|(_, o)| o.page == i).map(|(j, o)| (j, o.clone())).collect();
        let accent = self.pal.skin.accent;
        for (j, o) in all {
            let hit = Hit::Old(j);
            for b in &o.boxes {
                let b = to(*b);
                // (a thin line still has something to click)
                self.hits.add(b.inset_xy(-(8.0 - b.w).max(0.0) / 2.0, -(8.0 - b.h).max(0.0) / 2.0), hit.clone());
            }
            let r = to(o.rect);
            if self.tool == Tool::Hand {
                c.note(r, Role::Button, if o.text.is_empty() { &o.kind } else { &o.text }, self.st(&hit).on(self.selected_old == Some(j)), &hit);
            }
            let selected = self.selected_old == Some(j);
            if selected {
                let by = match self.drag {
                    Some(Drag::MoveOld { i, by, .. }) if i == j => by,
                    _ => (0.0, 0.0),
                };
                let at = r.offset(by.0 * k, by.1 * k);
                if by != (0.0, 0.0) {
                    c.fill_round(at, 2.0, accent.fade(0.14));
                }
                draw::frame(c, at, accent);
            }
            // (a text box already shows its words)
            if (selected || self.tool == Tool::Hand && self.hovered(&hit)) && self.drag.is_none() && !o.text.trim().is_empty() && o.kind != "FreeText" {
                note_card(c, r, &o.text, &o.author, self.view);
            }
        }
    }

    fn paint_drag_preview(&mut self, c: &mut Canvas, k: f32) {
        let p = self.pal.clone();
        match self.drag.clone() {
            Some(Drag::Highlight { page, a, b }) => {
                let s = self.to_screen(page, a.0.min(b.0), a.1.min(b.1));
                let r = rect(s.x, s.y, (a.0 - b.0).abs() * k, (a.1 - b.1).abs() * k);
                c.fill(r, col3(self.marker().1).fade(if self.set.mark == 0 { 0.3 } else { 0.12 }));
            }
            Some(Drag::TextBox { page, a, b }) => {
                let s = self.to_screen(page, a.0.min(b.0), a.1.min(b.1));
                let r = rect(s.x, s.y, (a.0 - b.0).abs() * k, (a.1 - b.1).abs() * k);
                c.stroke_round(r, 2.0, p.skin.accent, 1.5);
            }
            Some(Drag::Ink { page, pts }) => {
                let s: Vec<(f32, f32)> = pts.iter().map(|q| self.to_screen(page, q.0, q.1)).map(|q| (q.x, q.y)).collect();
                draw::polyline(c, &s, self.set.ink_width * k, col3(INK_COLORS[self.set.ink_color]));
            }
            _ => {}
        }
    }

    // ───────────────────────── navigation pill, search ─────────────────────────

    fn paint_nav(&mut self, c: &mut Canvas, area: Rect) {
        let t = self.pal.skin.clone();
        let Some(tab) = self.tab() else { return };
        if tab.status != Status::Ready {
            return;
        }
        let (n, zoom, fit) = (tab.pages(), tab.zoom, tab.fit);
        let cur = self.current_page();
        let w = 420.0;
        let r = rect(area.x + (area.w - w) / 2.0, area.bottom() - 56.0, w, 40.0);
        if r.x < area.x + 4.0 {
            return;
        }
        self.floating(c, r);
        let mut x = r.x + 4.0;
        let b = |x: f32| rect(x, r.y + 4.0, 32.0, 32.0);
        self.icon_btn(c, &icons::BACK, tr("Previous page"), b(x), Hit::Btn("prev_page"), (false, cur > 0));
        x += 34.0;
        let pb = rect(x, r.y + 6.0, 96.0, 28.0);
        let editing = self.edit_for == Some(EditFor::PageBox);
        c.fill_round(pb, 14.0, if editing || self.hovered(&Hit::PageBox) { t.fill2 } else { t.fill });
        c.note_tip(pb, Role::Field, tr("Go to a page"), self.st(&Hit::PageBox).on(editing), &Hit::PageBox);
        if !editing {
            c.text(&format!("{} / {n}", cur + 1), pb, Font::BodyBold, t.t1, Align::Center);
        }
        self.hits.add(pb, Hit::PageBox);
        self.page_box = pb;
        x += 98.0;
        self.icon_btn(c, &icons::FORWARD, tr("Next page"), b(x), Hit::Btn("next_page"), (false, cur + 1 < n));
        x += 38.0;
        c.vline(x, r.y + 11.0, 18.0, t.sep);
        x += 5.0;
        self.icon_btn(c, &ic::MINUS, &with_keys(tr("Zoom out"), "Ctrl −"), b(x), Hit::Btn("zoom_out"), (false, true));
        x += 32.0;
        let zr = rect(x, r.y + 6.0, 58.0, 28.0);
        let zh = Hit::Btn("zoom_100");
        let hot = c.ease(&zh, 9, self.hovered(&zh) as u8 as f32, 0.12);
        c.fill_round(zr, 14.0, t.hover.fade(hot));
        c.note_tip(zr, Role::Button, &with_keys(tr("Actual size"), "Ctrl+0"), self.st(&zh), &zh);
        c.text(&format!("{} %", (zoom * 100.0).round()), zr, Font::SmallBold, t.t1, Align::Center);
        self.hits.add(zr, zh);
        x += 58.0;
        self.icon_btn(c, &icons::PLUS, &with_keys(tr("Zoom in"), "Ctrl +"), b(x), Hit::Btn("zoom_in"), (false, true));
        x += 38.0;
        c.vline(x, r.y + 11.0, 18.0, t.sep);
        x += 5.0;
        self.icon_btn(c, &ic::FIT_W, &with_keys(tr("Fit width"), "Ctrl+2"), b(x), Hit::Btn("fit_width"), (fit == Fit::Width, true));
        x += 34.0;
        self.icon_btn(c, &ic::FIT_P, &with_keys(tr("Whole page"), "Ctrl+1"), b(x), Hit::Btn("fit_page"), (fit == Fit::Page, true));
    }

    fn paint_search(&mut self, c: &mut Canvas, area: Rect) {
        let t = self.pal.skin.clone();
        let w = 440.0f32.min(area.w - 24.0);
        let r = rect(area.right() - w - 18.0, area.y + 12.0, w, 48.0);
        self.floating(c, r);
        let field = rect(r.x + 8.0, r.y + 7.0, w - 206.0, FIELD_H);
        let focused = self.edit_for == Some(EditFor::Search);
        c.field(field, tr("Find in the document"), focused, self.st(&Hit::SearchBox), &Hit::SearchBox);
        c.icon(&icons::SEARCH, rect(field.x + 12.0, field.y + 10.0, 14.0, 14.0), t.t2);
        if !focused {
            let (s, ink) = if self.query.is_empty() { (tr("Find in the document"), t.t3) } else { (self.query.as_str(), t.t1) };
            let s = s.to_string();
            c.text(&s, rect(field.x + 34.0, field.y, field.w - 42.0, field.h), Font::Body, ink, Align::Left);
        }
        self.hits.add(field, Hit::SearchBox);
        self.edit_rect = Some(rect(field.x + 34.0, field.y + 7.0, field.w - 44.0, field.h - 14.0));
        let Some(tab) = self.tab() else { return };
        let none = tab.found.is_empty();
        let label = if self.query.trim().is_empty() {
            String::new()
        } else if !tab.texts_ready {
            tr("Reading…").to_string()
        } else if tab.texts.iter().all(|x| x.chars.is_empty()) {
            tr("No text").to_string()
        } else if none {
            tr("No results").to_string()
        } else {
            fill(tr("{i} of {n}"), &[&(tab.found_i + 1).to_string(), &tab.found.len().to_string()])
        };
        let mut x = r.right() - 106.0;
        c.text(&label, rect(field.right() + 4.0, r.y, x - field.right() - 6.0, r.h), Font::SmallBold, if none { t.t3 } else { t.t1 }, Align::Center);
        let b = |x: f32| rect(x, r.y + 8.0, 32.0, 32.0);
        self.icon_btn(c, &ic::CHEV_UP, &with_keys(parts::word(Word::Back), "Shift+F3"), b(x), Hit::Btn("search_prev"), (false, !none));
        x += 33.0;
        self.icon_btn(c, &icons::CHEVRON_DOWN, &with_keys(parts::word(Word::Forward), "F3"), b(x), Hit::Btn("search_next"), (false, !none));
        x += 33.0;
        self.icon_btn(c, &icons::CLOSE, parts::word(Word::Close), b(x), Hit::Btn("search_close"), (false, true));
    }

    // ───────────────────────── start screen ─────────────────────────

    fn paint_start(&mut self, c: &mut Canvas, body: Rect) {
        const ROW: f32 = 54.0;
        let t = self.pal.skin.clone();
        let w = 560.0f32.min(body.w - 56.0);
        let x = body.x + ((body.w - w) / 2.0).round();
        // as many recent files as the window holds
        let room = ((body.h - 246.0 - 42.0 - 36.0) / ROW).floor().max(0.0) as usize;
        let recent: Vec<std::path::PathBuf> = self.mem.recent.iter().take(room.min(8)).cloned().collect();
        let list_h = if recent.is_empty() { 0.0 } else { 42.0 + recent.len() as f32 * ROW + 12.0 };
        let mut y = (body.y + ((body.h - 236.0 - list_h) / 2.0).max(8.0)).round();
        let wic = self.wic.clone();
        let px = (72.0 * c.scale()).round() as u32;
        c.image(0xF00D_1000 + px as u64, rect(x + (w - 72.0) / 2.0, y, 72.0, 72.0), 1.0, || logo(&wic, px));
        y += 84.0;
        c.text("Plume PDF", rect(x, y, w, 32.0), Font::Hero, t.t1, Align::Center);
        y += 36.0;
        c.text(tr("Read, sign, annotate and merge PDF files."), rect(x, y, w, 20.0), Font::Body, t.t2, Align::Center);
        y += 38.0;
        let (open, merge) = (Btn::new(tr("Open a PDF")).icon(&icons::FOLDER).primary(), Btn::new(tr("Merge PDFs…")));
        let (w1, w2) = (c.btn_w(&open), c.btn_w(&merge));
        let bx = x + (w - w1 - w2 - 10.0) / 2.0;
        self.button_at(c, rect(bx, y, w1, 36.0), &open, false, Hit::Btn("open"));
        self.button_at(c, rect(bx + w1 + 10.0, y, w2, 36.0), &merge, false, Hit::Btn("merge"));
        y += 48.0;
        c.text(tr("Or drop PDF files on this window."), rect(x, y, w, 18.0), Font::Small, t.t3, Align::Center);
        y += 40.0;
        if !recent.is_empty() {
            y = c.group_title(x, y, w, tr("Recent"));
            let card = rect(x, y, w, recent.len() as f32 * ROW + 12.0);
            c.card(card);
            for (i, path) in recent.iter().enumerate() {
                self.paint_recent(c, rect(card.x + 6.0, card.y + 6.0 + i as f32 * ROW, card.w - 12.0, ROW), i, path);
            }
        }
        let gear = rect(body.right() - BTN_H - 12.0, body.bottom() - BTN_H - 12.0, BTN_H, BTN_H);
        self.icon_btn(c, &icons::GEAR, tr("Settings"), gear, Hit::Btn("settings"), (false, true));
    }

    fn paint_recent(&mut self, c: &mut Canvas, row: Rect, i: usize, path: &std::path::Path) {
        let t = self.pal.skin.clone();
        let hit = Hit::Recent(i);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let dir = path.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        let mut st = self.st(&hit);
        st.hot |= self.hovered(&Hit::RecentForget(i));
        c.row(row, &name, st, &hit);
        let disc = rect(row.x + 10.0, row.y + 9.0, 36.0, 36.0);
        c.fill_round(disc, 18.0, t.accent.fade(0.14));
        c.icon(&ic::DOC, disc.centered(18.0, 18.0), parts::readable(t.accent, if t.dark { Color::hex(0x26262a) } else { Color::hex(0xffffff) }));
        self.hits.add(row, hit);
        // where it was left, when it is not at its beginning
        let mut right = row.right() - 46.0;
        if let Some(n) = self.mem.pages.get(&crate::settings::Memory::key(path)).filter(|&&n| n > 0 && self.set.remember_page) {
            let left = fill(tr("Page {n}"), &[&(n + 1).to_string()]);
            let lw = c.text_width(&left, Font::Small).ceil() + 4.0;
            right -= lw;
            c.text(&left, rect(right, row.y, lw, row.h), Font::Small, t.t2, Align::Right);
            right -= 12.0;
        }
        let words = rect(row.x + 58.0, row.y + 8.0, right - row.x - 58.0, 20.0);
        c.secret(|c| c.text(&name, words, Font::BodyBold, t.t1, Align::Left));
        c.text(&dir, words.offset(0.0, 19.0), Font::Small, t.t3, Align::Left);
        let xr = rect(row.right() - 38.0, row.y + (row.h - BTN_SMALL_H) / 2.0, BTN_SMALL_H, BTN_SMALL_H);
        self.icon_btn(c, &icons::CLOSE, tr("Forget"), xr, Hit::RecentForget(i), (false, true));
    }

    // ───────────────────────── menus, dialogs, messages ─────────────────────────

    fn paint_menu(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let t = self.pal.skin.clone();
        let Some(menu) = &self.menu else { return };
        let (items, langs, field, mut at, menu_top, hot) = (menu.items.clone(), menu.langs, menu.field, pt(menu.x, menu.y), menu.top, menu.hot);
        // the options of a form field: the chosen ones are ticked; in the list of languages, the one in use
        let chosen: Vec<usize> = match field.and_then(|f| self.field_value(f)) {
            Some(FieldValue::Choice(v)) => v,
            _ => Vec::new(),
        };
        let lang = super::settings_view::lang_code(&self.set.lang);
        let looks: Vec<MenuItem> = items
            .iter()
            .enumerate()
            .map(|(i, (label, id))| {
                let (icon, keys) = if langs { (None, "") } else { entry_look(id) };
                let ticked = chosen.contains(&i) || langs && *id == lang;
                // (an option without words would be taken for a line of separation)
                let label = if label.is_empty() && field.is_some() { " " } else { label };
                MenuItem { icon, keys, ticked, danger: matches!(*id, "delete_pages" | "delete_annot"), ..MenuItem::new(label) }
            })
            .collect();
        // a form's options: as many rows as the window holds; the wheel and the arrows show the others
        let fit = if field.is_some() { (((h - TITLE_H - 28.0) / MENU_ROW).floor().max(1.0) as usize).min(items.len()) } else { items.len() };
        let mut top = menu_top.min(items.len() - fit);
        if let Some(k) = hot {
            top = top.clamp((k + 1).saturating_sub(fit), k);
        }
        if let Some(m) = self.menu.as_mut() {
            m.top = top;
        }
        let looks = &looks[top..top + fit];
        let ids: Vec<Hit> = (top..top + fit).map(Hit::Menu).collect();
        let over = ids.iter().position(|h| self.hovered(h)).or(hot.and_then(|k| k.checked_sub(top)));
        // (a list too long to fit under its place nor over it: as low as the window allows)
        let (_, mh) = c.menu_size(looks);
        if at.y + mh > h - 8.0 && at.y - mh < TITLE_H {
            at.y = (h - mh - 8.0).max(8.0);
        }
        let rects = c.menu(at, (w, h), looks, over, &ids);
        if fit < items.len()
            && let (Some(a), Some(b)) = (rects.first(), rects.last())
        {
            // where the rows shown are among all of them
            let track = b.bottom() - a.y - 8.0;
            let th = (track * fit as f32 / items.len() as f32).max(16.0);
            let ty = a.y + 4.0 + (track - th) * top as f32 / (items.len() - fit) as f32;
            c.fill_round(rect(a.right() - 1.0, ty, 3.0, th), 1.5, t.t3.fade(0.6));
        }
        for (r, id) in rects.into_iter().zip(ids) {
            if !r.is_empty() {
                self.hits.add(r, id);
            }
        }
    }

    /// The open dialog; returns where its text field goes (if it has one).
    fn paint_modal(&mut self, c: &mut Canvas, w: f32, h: f32) -> Option<Rect> {
        /// Its words, what it does, how it looks.
        type Button = (String, Hit, Tone);
        let t = self.pal.skin.clone();
        let m = self.modal.clone()?;
        let name = self.tab().map(|t| t.name.clone()).unwrap_or_default();
        let ok = |s: &str| -> Button { (s.to_string(), Hit::ModalOk, Tone::Accent) };
        // title, words, the main button, the one apart on the left, the field's height
        let (title, body, main, apart, field_h): (&str, String, Option<Button>, Option<Button>, f32) = match &m {
            Modal::Password { wrong } => (
                tr("Password needed"),
                if *wrong {
                    tr("That password is not right. Try again.").to_string()
                } else {
                    fill(tr("“{name}” is protected. Enter its password to open it."), &[&name])
                },
                Some(ok(tr("Open"))),
                None,
                36.0,
            ),
            Modal::ConfirmSave { changed, signed } => {
                let words = if *changed {
                    tr("“{name}” was changed by another program since you opened it. Replacing it loses those changes. You can save a copy instead.")
                } else {
                    tr("“{name}” will be overwritten with your changes. You can save a copy instead.")
                };
                let mut words = fill(words, &[&name]);
                if *signed {
                    words = format!("{words}\n{}", tr("This file is digitally signed: once it is replaced, its signature will no longer be valid."));
                }
                let copy = (tr("Save a copy…").into(), Hit::ModalAlt, Tone::Plain);
                (tr("Replace the original file?"), words, Some(ok(tr("Replace"))), Some(copy), 0.0)
            }
            Modal::ConfirmClose(i) => {
                let tab = self.tabs.get(*i);
                let n = tab.map(|t| t.name.clone()).unwrap_or_default();
                // (a document made here has no file yet: its place is asked)
                let (words, save) = match tab.and_then(|t| t.path.as_ref()) {
                    Some(_) => (tr("“{name}” has changes that are not saved. Saving writes them in the file itself."), tr("Save")),
                    None => (tr("Changes to “{name}” will be lost."), tr("Save a copy…")),
                };
                let main = tab.is_some_and(Tab::editable).then(|| (save.to_string(), Hit::ModalAlt, Tone::Accent));
                (tr("Save the changes?"), fill(words, &[&n]), main, Some((tr("Close without saving").into(), Hit::ModalOk, Tone::Plain)), 0.0)
            }
            Modal::ConfirmQuit => (
                tr("Quit without saving?"),
                tr("Some files have changes that are not saved.").into(),
                Some((tr("Quit").into(), Hit::ModalOk, Tone::Danger)),
                None,
                0.0,
            ),
            Modal::Split => (
                tr("Split into files"),
                tr("Pages for each new file, separated by commas. Example: 1-3, 4-6, 7").into(),
                Some(ok(tr("Choose a folder…"))),
                None,
                36.0,
            ),
            Modal::NoteText { .. } => (tr("Note"), tr("Ctrl+Enter to finish.").into(), Some(ok(tr("Done"))), None, 120.0),
            Modal::TextBox { .. } => (tr("Text"), tr("Ctrl+Enter to finish.").into(), Some(ok(tr("Done"))), None, 120.0),
            Modal::OldText { i } => {
                let own = self.tab().and_then(|t| t.old.get(*i)).is_some_and(|o| o.kind == "FreeText");
                (if own { tr("Text") } else { tr("Note") }, tr("Ctrl+Enter to finish.").into(), Some(ok(tr("Done"))), None, 120.0)
            }
            Modal::Protect { step, wrong, .. } => {
                let words = match (step, wrong) {
                    (Step::Owner, false) => tr("The author limited what can be done with “{name}”. Enter the author's password to change that."),
                    (Step::Owner, true) => tr("That password is not right. Try again."),
                    (Step::New, true) => tr("The two passwords were not the same. Choose the password again."),
                    (Step::New, false) => {
                        tr("Choose the password asked for each time “{name}” is opened. Nobody can find it again if it is forgotten. It is set when you save.")
                    }
                    (Step::Again, _) => tr("Type the same password again."),
                };
                let main = if *step == Step::Again { tr("Set the password") } else { tr("Continue") };
                let remove = *step == Step::New && self.has_protection();
                (
                    tr("Password of the file"),
                    fill(words, &[&name]),
                    Some(ok(main)),
                    remove.then(|| (tr("Remove the password").into(), Hit::ModalAlt, Tone::Plain)),
                    36.0,
                )
            }
            Modal::Unprotected { .. } => (
                tr("The protection can't be kept"),
                fill(
                    tr(
                        "“{name}” is protected (password, permissions), and Plume PDF can't write that protection again. Save a copy without any protection, or cancel?",
                    ),
                    &[&name],
                ),
                Some(ok(tr("Save without protection"))),
                None,
                0.0,
            ),
            Modal::Signature { .. } => (
                tr("Draw your signature"),
                tr("It is kept on this computer only, ready to place on any page.").into(),
                Some(ok(tr("Save signature"))),
                Some((tr("Clear").into(), Hit::ModalAlt, Tone::Plain)),
                180.0,
            ),
        };
        // the buttons: the one apart, then on the right Cancel and the main one
        let mut buttons: Vec<Button> = vec![(tr("Cancel").into(), Hit::ModalCancel, Tone::Plain)];
        buttons.extend(main);
        let widths: Vec<f32> = buttons.iter().map(|b| c.btn_w(&Btn::new(&b.0))).collect();
        let row = widths.iter().map(|w| w + 8.0).sum::<f32>() - 8.0;
        let aside = apart.as_ref().map_or(0.0, |a| c.btn_w(&Btn::new(&a.0)) + 28.0);
        let least = if matches!(m, Modal::Signature { .. }) { 540.0 } else { 460.0f32 };
        let mw = least.max(row + aside + 48.0).min(w - 32.0);
        let body_h = c.text_height(&body, mw - 48.0, Font::Body);
        let mh = 24.0 + 26.0 + 10.0 + body_h + 18.0 + if field_h > 0.0 { field_h + 20.0 } else { 0.0 } + BTN_H + 22.0;
        let veil = c.veil(w, h, &std::mem::discriminant(&m));
        self.hits.add(rect(0.0, 0.0, w, h), Hit::Shade);
        let r = c.sheet_at(rect(((w - mw) / 2.0).round(), ((h - mh) / 2.0).max(TITLE_H).round(), mw, mh), veil);
        let mut y = r.y + 24.0;
        c.text(title, rect(r.x + 24.0, y, r.w - 48.0, 26.0), Font::Large, t.t1, Align::Left);
        y += 36.0;
        let wrong = matches!(m, Modal::Password { wrong: true } | Modal::Protect { wrong: true, .. });
        let red = parts::readable(t.red, if t.dark { Color::hex(0x2a2a2d) } else { Color::hex(0xfbfbfd) });
        c.text_block(&body, rect(r.x + 24.0, y, r.w - 48.0, body_h), Font::Body, if wrong { red } else { t.t2 });
        y += body_h + 18.0;
        let mut field = None;
        if field_h > 0.0 {
            let f = rect(r.x + 24.0, y, r.w - 48.0, field_h);
            if let Modal::Signature { strokes, .. } = &m {
                c.fill_round(f, 12.0, Color::hex(0xffffff));
                c.stroke_round(f, 12.0, t.sep, 1.0);
                c.hline(f.x + 24.0, f.bottom() - 40.0, f.w - 48.0, Color::hexa(0x000000, 0.18));
                if strokes.iter().all(|s| s.is_empty()) {
                    let q = rect(f.x, f.bottom() - 36.0, f.w, 30.0);
                    c.text(tr("Sign here with the mouse or a pen"), q, Font::Small, Color::hexa(0x000000, 0.55), Align::Center);
                }
                for s in strokes {
                    draw::polyline(c, s, 2.4, Color::hex(0x0f1f6b));
                }
                self.hits.add(f, Hit::Pad);
                if let Some(Modal::Signature { pad, .. }) = self.modal.as_mut() {
                    *pad = f;
                }
            } else {
                c.field(f, title, self.edit_for == Some(EditFor::Modal), self.st(&Hit::ModalField), &Hit::ModalField);
                self.hits.add(f, Hit::ModalField);
                field = Some(f);
            }
            y += field_h + 20.0;
        }
        if let Some((label, hit, tone)) = apart {
            let b = Btn::new(&label).tone(tone);
            let bw = c.btn_w(&b);
            self.button_at(c, rect(r.x + 24.0, y, bw, BTN_H), &b, false, hit);
        }
        let mut bx = r.right() - 24.0 - row;
        for ((label, hit, tone), bw) in buttons.into_iter().zip(widths) {
            self.button_at(c, rect(bx, y, bw, BTN_H), &Btn::new(&label).tone(tone), false, hit);
            bx += bw + 8.0;
        }
        field
    }

    /// The window's single text field: in search, the page box, a dialog or a form field.
    fn place_edit(&mut self, modal_field: Option<Rect>) {
        let t = self.pal.skin.clone();
        // (the grounds the fields are drawn on: a dialog's sheet, what floats over the pages)
        let sheet = if t.dark { Color::hex(0x2a2a2d) } else { Color::hex(0xfbfbfd) };
        let (quiet, lit) = (t.fill.over(sheet), t.fill2.over(sheet));
        let k = self.tab().map(|t| t.k()).unwrap_or(1.0);
        let want: Option<(Rect, String, Color, bool, bool, f32)> = match self.edit_for {
            Some(EditFor::Modal) => modal_field.map(|r| {
                let multi = matches!(self.modal, Some(Modal::NoteText { .. } | Modal::TextBox { .. } | Modal::OldText { .. }));
                let pw = matches!(self.modal, Some(Modal::Password { .. } | Modal::Protect { .. }));
                (r.inset_xy(12.0, if multi { 9.0 } else { 8.0 }), self.modal_text.clone(), quiet, pw, multi, 14.0)
            }),
            Some(EditFor::Search) if self.search_open && self.modal.is_none() && !self.tabs.is_empty() && !self.settings_open => {
                self.edit_rect.map(|r| (r, self.query.clone(), quiet, false, false, 13.0))
            }
            Some(EditFor::PageBox) if self.modal.is_none() => Some((self.page_box.inset_xy(10.0, 5.0), self.page_box_text.clone(), lit, false, false, 13.0)),
            Some(EditFor::Field(i)) if self.modal.is_none() => {
                let t = self.tab();
                let fr = t.and_then(|t| {
                    let f = t.fields.get(i)?;
                    let g = t.geom(f.page);
                    let v = g.view_rect(f.rect);
                    let s = self.view_rect_screen(f.page, v);
                    self.view.contains(plume_ui::pt(s.x + 1.0, s.y + 1.0)).then_some(s)
                });
                let f = t.and_then(|t| t.fields.get(i));
                let text = match self.field_value(i) {
                    Some(FieldValue::Text(s)) => s,
                    // a drop-down list one types in starts from the option chosen
                    Some(FieldValue::Choice(v)) => v.first().and_then(|&o| f.and_then(|f| f.options.get(o))).map(|o| o.1.clone()).unwrap_or_default(),
                    _ => String::new(),
                };
                let multiline = f.is_some_and(Field::multiline);
                let secret = f.is_some_and(Field::password);
                fr.map(|r| (r.inset(1.0), text, Color::hex(0xffffff), secret, multiline, (r.h * 0.6).clamp(9.0, 13.0 * k.max(1.0))))
            }
            _ => None,
        };
        match want {
            Some((r, text, bg, password, multiline, size)) => {
                if self.edit_shown != self.edit_for {
                    let placeholder = if self.edit_for == Some(EditFor::Search) { tr("Find in the document").to_string() } else { String::new() };
                    let fg = if matches!(self.edit_for, Some(EditFor::Field(_))) { Color::hex(0x000000) } else { t.t1 };
                    let style = EditStyle { fg, bg, size, select: Some((0, text.encode_utf16().count())), placeholder, password, multiline };
                    self.win.edit_show(r, &text, &style);
                    self.win.edit_focus();
                    self.edit_shown = self.edit_for;
                } else {
                    self.win.edit_place(r);
                }
            }
            None => {
                if self.edit_shown.is_some() {
                    self.win.edit_hide();
                    self.edit_shown = None;
                }
            }
        }
    }
}

/// The words of a note, on a card beside it (`by`: who wrote them), kept in the pages' area.
fn note_card(c: &mut Canvas, at: Rect, words: &str, by: &str, area: Rect) {
    let w = 240.0f32;
    let head = if by.trim().is_empty() { 0.0 } else { 18.0 };
    // (a very long comment: what fits in the window)
    let h = (c.text_height(words, w - 20.0, Font::Small) + head + 16.0).min((area.h - 24.0).max(40.0));
    let x = if at.right() + 6.0 + w > area.right() - 8.0 { at.x - 6.0 - w } else { at.right() + 6.0 };
    let y = at.y.min(area.bottom() - h - 8.0).max(area.y + 8.0);
    let b = rect(x.max(area.x + 8.0), y, w, h);
    draw::shadow(c, b, 8.0, 1.0);
    c.fill_round(b, 8.0, Color::hex(0xfff8d6));
    if head > 0.0 {
        c.text(by, rect(b.x + 10.0, b.y + 7.0, w - 20.0, 18.0), Font::SmallBold, Color::hex(0x5c5334), Align::Left);
    }
    c.clip(b);
    c.text_block(words, rect(b.x + 10.0, b.y + 8.0 + head, w - 20.0, h - head - 16.0), Font::Small, Color::hex(0x1a1a1a));
    c.unclip();
}

/// The text of a form field on the screen, as it is written in the file (`fr`: the field on the screen).
fn field_text(c: &mut Canvas, s: &str, fr: Rect, k: f32, multiline: bool, ink: Color) {
    let h = fr.h / k;
    let size = edit::field_size(h, multiline) * k;
    c.clip(fr.inset(1.0));
    let one_line = s.replace('\n', " ");
    let s = if multiline { s } else { &one_line };
    draw::text(c, s, (fr.x + 2.0 * k, fr.y + edit::field_top(h, multiline) * k), multiline.then_some(fr.w - 4.0 * k), size, size * 1.15, ink);
    c.unclip();
}

#[cfg(test)]
mod tests {
    use super::picture_size;

    /// A page never asks for a picture the graphics card refuses, keeps its proportions, and an ordinary one its pixels.
    #[test]
    fn page_pictures_stay_within_what_the_card_holds() {
        for (w, h) in [(876.0, 1239.7), (2380.0, 3368.0), (5999.4, 8490.0)] {
            assert_eq!(picture_size(w, h, 16384.0), (w.round() as u32, h.round() as u32));
        }
        // a web page kept as one page of 600 × 14400 points, at 100 to 800 %, and a very wide one
        for k in [1.0f32, 1.46, 2.69, 10.7] {
            for (w, h) in [(600.0 * k, 14400.0 * k), (14400.0 * k, 600.0 * k)] {
                for most in [8192.0, 16384.0] {
                    let (pw, ph) = picture_size(w, h, most);
                    assert!(pw <= 6000 && pw as f32 <= most && ph as f32 <= most, "{pw} × {ph}");
                    assert!((pw as f32 / ph as f32 / (w / h) - 1.0).abs() < 0.01, "{pw} × {ph} for {w} × {h}");
                }
            }
        }
        assert_eq!(picture_size(0.2, 0.0, 16384.0), (1, 1));
    }
}
