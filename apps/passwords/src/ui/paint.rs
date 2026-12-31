//! Painting: the title bar, the lock screen, the sidebar, the list, the details, the form, dialogs and messages.

use super::{
    App, Bar, F, Hit, LIST_W, Modal, ROW_H, Screen, View,
    draw::{self, ic},
    form_fields, kind_name, strength_name,
};
use crate::{
    field, generator,
    i18n::{fill, tf, tr},
    totp::{self, Totp},
    vault::{Entry, Kind},
};
use plume_ui::{
    Align, Btn, Canvas, Color, EditStyle, Font, PaintCx, Rect, St, Tone, icons,
    icons::Icon,
    parts::{self, BTN_H, MenuItem, PAGE_PAD, SIDEBAR_W, TITLE_H},
    pt, rect,
};
use windows::{
    Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeMedianCut,
        WICDecodeMetadataCacheOnLoad,
    },
    core::Interface,
};

const LOGO: &[u8] = include_bytes!("../../../../assets/brand/plume-passwords-256.png");
/// A row of the details.
struct DetailRow {
    label: String,
    value: String,
    /// Drawn in fixed width, never given to screen readers.
    secret: bool,
    /// It can be shown and hidden: whether it is shown now.
    show: Option<bool>,
    /// Opens in the browser.
    link: bool,
    /// What its Copy button copies (`Hit::Copy`).
    copy: &'static str,
}
const DOTS: &str = "••••••••••";

fn png(wic: &IWICImagingFactory, bytes: &'static [u8]) -> Option<IWICBitmapSource> {
    unsafe {
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        conv.cast::<IWICBitmapSource>().ok()
    }
}

const EPOCH: [u16; 6] = [1970, 1, 1, 0, 0, 0];

/// yyyy-mm-dd of a Unix time, in the PC's time zone.
pub fn date(secs: u64) -> String {
    let [y, m, d, ..] = crate::copies::local(secs).unwrap_or(EPOCH);
    format!("{y}-{m:02}-{d:02}")
}

/// The same day as it is written in the language in use: "Dec 21, 2026", "21 déc. 2026".
pub fn day(secs: u64) -> String {
    let [y, m, d, ..] = crate::copies::local(secs).unwrap_or(EPOCH);
    plume_ui::dates::date_short(plume_ui::dates::lang(crate::i18n::french()), d.into(), m.into(), y.into())
}

/// A day and a time of it: "Dec 21, 2026, 14:05".
pub fn moment(t: [u16; 6]) -> String {
    let [y, m, d, h, min, _] = t;
    format!("{}, {h:02}:{min:02}", plume_ui::dates::date_short(plume_ui::dates::lang(crate::i18n::french()), d.into(), m.into(), y.into()))
}

/// "4111111111111111" → "4111 1111 1111 1111".
pub fn card_groups(n: &str) -> String {
    let digits: String = n.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    digits.chars().collect::<Vec<_>>().chunks(4).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join(" ")
}

pub fn card_masked(n: &str) -> String {
    let digits: String = n.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 4 { DOTS.to_string() } else { format!("•••• •••• •••• {}", &digits[digits.len() - 4..]) }
}

impl App {
    /// Opaque (the native text field paints over it): the theme's field fill over what is behind the field: the lock
    /// screen's card, a dialog's sheet, or the page.
    pub fn field_bg(&self) -> Color {
        let t = &self.t;
        let under = if self.modal.is_some() {
            Color::hex(if t.dark { 0x2a2a2d } else { 0xfbfbfd })
        } else if self.screen == Screen::Main {
            t.bg
        } else {
            t.card.over(t.bg)
        };
        t.fill.over(under)
    }

    /// How a control is now, for the kit.
    pub fn st(&self, hit: &Hit) -> St {
        St::of(hit, self.hover.as_ref(), self.pressed.as_ref())
    }

    /// Registers a click, cut to the part of the page in sight.
    pub fn hit(&mut self, r: Rect, hit: Hit) {
        let q = self.sight.map_or(r, |s| r.intersect(&s));
        if !q.is_empty() {
            self.hits.add(q, hit);
        } else if cfg!(feature = "test-hook") {
            // (a test script clicks by name, wherever the page is scrolled)
            self.hits.add(r, hit);
        }
    }

    pub fn button(&mut self, c: &mut Canvas, r: Rect, b: &Btn, off: bool, hit: Hit) {
        c.btn(r, b, self.st(&hit).off(off), &hit);
        if !off {
            self.hit(r, hit);
        }
    }

    /// A button from `x`, in the middle of the band `y`, `h`. Returns its right edge.
    #[allow(clippy::too_many_arguments)]
    pub fn button_at(&mut self, c: &mut Canvas, x: f32, y: f32, h: f32, b: &Btn, off: bool, hit: Hit) -> f32 {
        let w = c.btn_w(b);
        self.button(c, rect(x, y + (h - BTN_H) / 2.0, w, BTN_H), b, off, hit);
        x + w
    }

    /// The same ending at `right`. Returns its left edge.
    #[allow(clippy::too_many_arguments)]
    pub fn button_left_of(&mut self, c: &mut Canvas, right: f32, y: f32, h: f32, b: &Btn, off: bool, hit: Hit) -> f32 {
        let w = c.btn_w(b);
        self.button_at(c, right - w, y, h, b, off, hit);
        right - w
    }

    /// A few choices side by side in `r`.
    pub fn choices(&mut self, c: &mut Canvas, r: Rect, labels: &[&str], cur: usize, ids: Vec<Hit>) {
        let hot = ids.iter().position(|h| self.hovered(h));
        for (q, id) in c.choices(r, labels, cur, hot, &ids).into_iter().zip(ids) {
            self.hit(q, id);
        }
    }

    /// The eye of a secret: shows or hides it.
    fn eye(&mut self, c: &mut Canvas, r: Rect, shown: bool, hit: Hit) {
        let b = if shown { Btn::round(&ic::EYE_OFF, tf("Hide", "Masquer")) } else { Btn::round(&ic::EYE, tf("Show", "Afficher")) };
        self.button(c, r, &b, false, hit);
    }

    /// The scroll bar of a list or a page.
    pub fn bar(&mut self, c: &mut Canvas, area: Rect, content: f32, top: f32, bar: Bar) {
        let hit = Hit::Bar(bar);
        let mut st = self.st(&hit);
        st.down |= self.drag_bar.is_some_and(|d| d.0 == bar);
        if let Some(r) = c.scroll_bar(area, content, top, st, &hit) {
            self.bar_k[bar as usize] = content / area.h.max(1.0);
            self.hits.add(r, hit);
        }
    }

    /// The end of a scrolled page: `y` is where its content stops.
    pub fn end_page(&mut self, c: &mut Canvas, area: Rect, y: f32) {
        c.unclip();
        self.sight = None;
        self.page_h = y + self.page_scroll - area.y;
        self.page_scroll = self.page_scroll.min((self.page_h - area.h).max(0.0));
        self.bar(c, area, self.page_h, self.page_scroll, Bar::Page);
    }

    /// A text field: its frame, its text (or dots, or the hint) when the native field is not over it. `name`: what a
    /// screen reader calls it (never what it holds); `right` keeps room for buttons inside the frame. Returns the frame.
    pub fn field(&mut self, c: &mut Canvas, r: Rect, f: F, name: &str, hint: &str, right: f32) -> Rect {
        let t = self.t.clone();
        let focused = self.edit_for == Some(f);
        let hit = Hit::Field(f);
        c.field(r, name, focused && self.win.ring().is_none(), self.st(&hit), &hit);
        let lead = if f == F::Search { 34.0 } else { 12.0 };
        if f == F::Search {
            c.icon(&icons::SEARCH, rect(r.x + 12.0, r.y + (r.h - 16.0) / 2.0, 16.0, 16.0), t.t3);
        }
        let inner = if f == F::Notes {
            rect(r.x + 12.0, r.y + 9.0, r.w - 24.0 - right, r.h - 18.0)
        } else {
            rect(r.x + lead, r.y + (r.h - 22.0) / 2.0, r.w - lead - 10.0 - right, 22.0)
        };
        self.hit(r, hit);
        // (scrolled out of sight, or half: Windows' field would show over the title or the buttons)
        let seen = self.sight.map_or(inner, |s| inner.intersect(&s));
        let whole = seen.h >= inner.h - 0.5 || f == F::Notes && seen.h > 30.0;
        self.fields.push((f, if whole { seen } else { rect(inner.x, -400.0, inner.w, inner.h) }));
        if focused {
            self.edit_hint = hint.to_string();
        }
        if self.edit_shown != Some(f) || !focused || !whole {
            let v = Zeroizing(self.value(f));
            if v.0.is_empty() {
                c.text(hint, inner, Font::Body, t.t3, Align::Left);
            } else if self.masked(f) {
                c.text(DOTS, inner, Font::Body, t.t1, Align::Left);
            } else {
                // (a field may hold a password, a key, private notes: never said aloud)
                c.secret(|c| {
                    if f == F::Notes {
                        c.clip(inner);
                        c.text_block(&v.0, inner, Font::Body, t.t1);
                        c.unclip();
                    } else {
                        c.text(&v.0, inner, Font::Body, t.t1, Align::Left);
                    }
                });
            }
        }
        r
    }

    /// The colour of a strength.
    pub fn strength_color(&self, s: generator::Strength) -> Color {
        match s.0 {
            0 => self.t.red,
            1 => self.t.orange,
            2 => Color::hex(0xeab308),
            _ => self.t.green,
        }
    }

    /// A colour as a text on a card.
    pub fn readable(&self, col: Color) -> Color {
        parts::readable(col, self.t.card.over(self.t.bg))
    }

    /// Four bars and a word.
    pub fn strength_bar(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, pw: &str) {
        if pw.is_empty() {
            return;
        }
        let (s, _) = generator::strength(pw);
        let col = self.strength_color(s);
        let label = strength_name(s);
        let lw = c.text_width(label, Font::SmallBold) + 10.0;
        let bw = ((w - lw - 12.0) / 4.0).max(10.0);
        for i in 0..4u8 {
            let on = c.ease(&("strength", i, y as i32), 0, (i < s.0.max(1)) as u8 as f32, 0.25);
            c.fill_round(rect(x + i as f32 * (bw + 4.0), y + 6.0, bw, 5.0), 2.5, self.t.fill2.mix(col, on));
        }
        let ink = self.readable(col);
        c.text(label, rect(x + 4.0 * (bw + 4.0) + 6.0, y, lw, 17.0), Font::SmallBold, ink, Align::Left);
    }

    pub fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let t = self.t.clone();
        c.skin(&t);
        self.paints += 1;
        #[cfg(feature = "test-hook")]
        self.subs_drawn.clear();
        self.hits.clear();
        self.fields.clear();
        self.sight = None;
        self.code_bar = None;
        c.clear(t.bg);
        let (w, h) = (cx.w, cx.h);
        match self.screen {
            Screen::Main => self.paint_main(c, w, h, cx.active),
            _ => self.paint_lock(c, w, h, cx.active),
        }
        if self.screen == Screen::Main {
            let b = Btn::new(tr("Lock")).icon(&ic::LOCK).tone(Tone::Ghost).named(tf("Lock (Ctrl+L)", "Verrouiller (Ctrl+L)"));
            let x = self.button_left_of(c, w - 3.0 * parts::CAPTION_W - 8.0, 0.0, TITLE_H, &b, false, Hit::Lock);
            self.paint_unsaved(c, x - 8.0);
        } else {
            self.paint_unsaved(c, w - 3.0 * parts::CAPTION_W - 8.0);
        }
        let ids = [Hit::Min, Hit::Max, Hit::Close];
        let hot = ids.iter().position(|h| self.hovered(h) || self.pressed.as_ref() == Some(h));
        for (r, id) in c.window_buttons(w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
        self.paint_menus(c, w, h);
        self.paint_modal(c, w, h);
        self.paint_toast(c, w, h);
        self.place_edit();
        self.set_glide();
        #[cfg(feature = "test-hook")]
        crate::test_hook::shoot(c, self.code_bar.map(|b| b.0));
    }

    /// The single native text field of the window goes over the field being edited.
    fn place_edit(&mut self) {
        let want = self.edit_for.and_then(|f| self.fields.iter().find(|(g, _)| *g == f).map(|(_, r)| (f, *r)));
        match want {
            Some((f, r)) => {
                if self.edit_shown != Some(f) {
                    let style = EditStyle {
                        fg: self.t.t1,
                        bg: self.field_bg(),
                        size: 13.0,
                        select: None,
                        placeholder: self.edit_hint.clone(),
                        password: self.masked(f),
                        multiline: f == F::Notes,
                    };
                    let v = Zeroizing(self.value(f));
                    self.win.edit_show(r, &v.0, &style);
                    field::watch(self.win.hwnd, self.secret(f));
                    // (the field of the other kind, just closed)
                    field::empty(self.win.hwnd, false);
                    self.win.edit_focus();
                    self.edit_shown = Some(f);
                } else {
                    self.win.edit_place(r);
                }
            }
            None => {
                // (asked from the field itself: `edit_shown` is also emptied to have its text read again)
                if self.edit_shown.is_some() || self.win.edit_visible() {
                    self.win.edit_set_text("");
                    self.win.edit_hide();
                    self.edit_shown = None;
                }
            }
        }
    }

    /// While the last changes are not in the vault's file: said in the title bar, a press tries again.
    fn paint_unsaved(&mut self, c: &mut Canvas, right: f32) {
        if self.vault.unsaved() {
            let b = Btn::new(tr("Not saved yet")).icon(&ic::WARN).tone(Tone::Danger).named(tr("Not saved yet: try again now"));
            self.button_left_of(c, right, 0.0, TITLE_H, &b, false, Hit::SaveNow);
        }
    }

    fn logo_and_name(&mut self, c: &mut Canvas, active: bool) {
        let wic = self.gfx.wic.clone();
        c.app_name(18.0, SIDEBAR_W - 30.0, "Plume Passwords", active, 1, || png(&wic, LOGO));
    }

    // ───────────────────────── lock screen ─────────────────────────

    fn paint_lock(&mut self, c: &mut Canvas, w: f32, h: f32, active: bool) {
        let t = self.t.clone();
        self.logo_and_name(c, active);
        let create = self.screen == Screen::Create;
        let cw = 400.0f32.min(w - 40.0);
        let sub =
            if create { tr("Choose a master password. It opens your vault and cannot be recovered: keep it safe.") } else { tr("Enter your master password.") };
        let fw = cw - 56.0;
        let sub_h = c.text_height(sub, fw, Font::Body);
        let hello = self.hello_on && !create;
        let copy = self.offer_copy.clone();
        let copy_text = copy.as_ref().map(|d| fill(tr("There is an automatic copy of a vault, made on {d}."), &[d])).unwrap_or_default();
        let copy_h = if copy.is_some() { c.text_height(&copy_text, fw, Font::Small) + 8.0 + 46.0 } else { 0.0 };
        // (the message under the field: what went wrong, else that the capitals are locked)
        let (note, ink) = if !self.error.is_empty() {
            (self.error.clone(), t.red)
        } else if self.caps {
            (tf("Caps Lock is on", "Verr. Maj est activé").to_string(), t.orange)
        } else {
            (String::new(), t.t3)
        };
        let ch = 28.0
            + 64.0
            + 14.0
            + 32.0
            + 6.0
            + sub_h
            + 18.0
            + 38.0
            + if create { 26.0 + 44.0 } else { 0.0 }
            + 28.0
            + 38.0
            + if hello { 46.0 } else { 0.0 }
            + copy_h
            + 26.0;
        let card = rect(((w - cw) / 2.0).round(), (TITLE_H + (h - TITLE_H - ch - 34.0) / 2.0).max(TITLE_H + 4.0).round(), cw, ch);
        c.card(card);
        let x = card.x + 28.0;
        let mut y = card.y + 28.0;
        let wic = self.gfx.wic.clone();
        c.image(2, rect(card.x + (cw - 64.0) / 2.0, y, 64.0, 64.0), 1.0, || png(&wic, LOGO));
        y += 64.0 + 14.0;
        c.text(if create { tr("Create your vault") } else { tr("Unlock your vault") }, rect(x, y, fw, 32.0), Font::Hero, t.t1, Align::Center);
        y += 38.0;
        if c.text_width(sub, Font::Body) <= fw {
            c.text(sub, rect(x, y, fw, sub_h), Font::Body, t.t2, Align::Center);
        } else {
            c.text_block(sub, rect(x, y, fw, sub_h), Font::Body, t.t2);
        }
        y += sub_h + 18.0;
        let label = tr("Master password");
        let r = self.field(c, rect(x, y, fw, 38.0), F::Master, label, label, 34.0);
        self.eye(c, rect(r.right() - 35.0, r.y + 4.0, 30.0, 30.0), self.reveal_master, Hit::Reveal(F::Master));
        y += 38.0;
        if create {
            let pw = self.pw1.clone();
            self.strength_bar(c, x + 2.0, y + 5.0, fw - 4.0, &pw);
            y += 26.0;
            self.field(c, rect(x, y, fw, 38.0), F::Master2, tr("Type it again"), tr("Type it again"), 0.0);
            y += 44.0;
        }
        c.text(&note, rect(x, y + 3.0, fw, 22.0), Font::Body, self.readable(ink), Align::Center);
        y += 28.0;
        let label = match self.busy {
            Some(b) => b,
            None if create => tr("Create vault"),
            None => tr("Unlock"),
        };
        self.button(c, rect(x, y, fw, 38.0), &Btn::new(label).primary(), self.busy.is_some(), Hit::Submit);
        y += 46.0;
        if hello {
            self.button(c, rect(x, y, fw, 38.0), &Btn::new(tr("Unlock with Windows Hello")).icon(&ic::FINGER), self.busy.is_some(), Hit::HelloUnlock);
            y += 46.0;
        }
        if copy.is_some() {
            let th = copy_h - 46.0;
            c.text_block(&copy_text, rect(x, y, fw, th), Font::Small, t.t2);
            self.button(c, rect(x, y + th, fw, 38.0), &Btn::new(tr("Use this copy")).icon(&icons::RELOAD), self.busy.is_some(), Hit::UseCopy);
        }
        c.text(
            tr("Your vault is encrypted and never leaves this PC."),
            rect(card.x - 40.0, card.bottom() + 12.0, cw + 80.0, 20.0),
            Font::Small,
            t.t3,
            Align::Center,
        );
    }

    // ───────────────────────── the vault ─────────────────────────

    fn paint_main(&mut self, c: &mut Canvas, w: f32, h: f32, active: bool) {
        self.paint_sidebar(c, h, active);
        let rest = rect(SIDEBAR_W, TITLE_H, w - SIDEBAR_W, h - TITLE_H);
        match self.view.clone() {
            View::Generator => self.paint_generator(c, rest),
            View::Report => self.paint_report(c, rest),
            View::Settings => self.paint_settings(c, rest),
            View::Bin => self.paint_bin(c, rest),
            _ => {
                self.paint_list(c, rect(rest.x, rest.y, LIST_W, rest.h));
                c.vline(rest.x + LIST_W, 0.0, h, self.t.sep);
                self.paint_detail_pane(c, rect(rest.x + LIST_W, rest.y, rest.w - LIST_W, rest.h));
            }
        }
    }

    fn nav_row(&mut self, c: &mut Canvas, y: f32, icon: &Icon, label: &str, count: Option<usize>, v: View) {
        let r = rect(10.0, y, SIDEBAR_W - 20.0, parts::NAV_H);
        let on = self.view == v && self.pick.is_none();
        let hit = Hit::Nav(v);
        let badge = count.filter(|n| *n > 0).map(|n| n.to_string()).unwrap_or_default();
        c.nav(r, icon, label, &badge, self.st(&hit).on(on), &hit);
        self.hit(r, hit);
    }

    fn paint_sidebar(&mut self, c: &mut Canvas, h: f32, active: bool) {
        let t = self.t.clone();
        c.sidebar(h);
        self.logo_and_name(c, active);
        const STEP: f32 = parts::NAV_H + 2.0;
        let mut y = TITLE_H + 14.0;
        let rows: [(&Icon, &str, View); 6] = [
            (&ic::GRID, tr("All items"), View::All),
            (&icons::STAR, tr("Favorites"), View::Favorites),
            (&ic::KEY, tr("Logins"), View::Kind(Kind::Login)),
            (&ic::CLOCK, tr("2FA codes"), View::Kind(Kind::Totp)),
            (&ic::NOTE, tr("Secure notes"), View::Kind(Kind::Note)),
            (&ic::CARD, tr("Cards"), View::Kind(Kind::Card)),
        ];
        for (icon, label, v) in rows {
            let n = self.count(&v);
            self.nav_row(c, y, icon, label, Some(n), v);
            y += STEP;
        }
        // (the bin is there when something is in it, or while it is open)
        let binned = self.vault.data.bin.len();
        if binned > 0 || self.view == View::Bin {
            self.nav_row(c, y, &icons::TRASH, tr("Bin"), Some(binned), View::Bin);
            y += STEP;
        }
        y += 14.0;
        c.text(tr("FOLDERS"), rect(24.0, y, SIDEBAR_W - 80.0, 20.0), Font::SmallBold, t.t3, Align::Left);
        self.button(c, rect(SIDEBAR_W - 42.0, y - 4.0, 28.0, 28.0), &Btn::round(&icons::PLUS, tr("New folder")), false, Hit::AddFolder);
        y += 28.0;
        let bottom = h - 3.0 * STEP - 22.0;
        let folders = self.folders();
        if folders.is_empty() {
            c.text(tr("No folders yet"), rect(24.0, y, SIDEBAR_W - 48.0, 24.0), Font::Small, t.t3, Align::Left);
        }
        // (3: room for the ring of the keyboard around the first and the last)
        let area = rect(0.0, y - 3.0, SIDEBAR_W, bottom - y + 3.0);
        let content = folders.len() as f32 * STEP - (STEP - parts::NAV_H) + 6.0;
        if std::mem::take(&mut self.folder_seek)
            && let Some(k) = folders.iter().position(|f| matches!(&self.view, View::Folder(v) if v == f))
        {
            let top = k as f32 * STEP;
            self.folder_scroll = self.folder_scroll.min(top).max(top + parts::NAV_H + 6.0 - area.h);
        }
        self.folder_max = (content - area.h).max(0.0);
        self.folder_scroll = self.folder_scroll.clamp(0.0, self.folder_max);
        self.sight = Some(area);
        c.clip(area);
        // (all of them: Tab and screen readers go to the ones out of sight too)
        for (k, f) in folders.iter().enumerate() {
            let n = self.count(&View::Folder(f.clone()));
            self.nav_row(c, y + k as f32 * STEP - self.folder_scroll, &icons::FOLDER, f, Some(n), View::Folder(f.clone()));
        }
        c.unclip();
        self.sight = None;
        self.bar(c, area, content, self.folder_scroll, Bar::Folders);
        let mut y = h - 3.0 * STEP - 12.0;
        c.hline(24.0, y - 8.0, SIDEBAR_W - 48.0, t.sep);
        for (icon, label, v) in
            [(&ic::DICE, tr("Generator"), View::Generator), (&ic::SHIELD, tr("Security report"), View::Report), (&icons::GEAR, tr("Settings"), View::Settings)]
        {
            self.nav_row(c, y, icon, label, None, v);
            y += STEP;
        }
    }

    fn badge(&mut self, c: &mut Canvas, r: Rect, e: &Entry) {
        let col = draw::badge_color(&e.title);
        c.fill_round(r, r.w * 0.3, col);
        let icon = match e.kind {
            Kind::Totp => Some(&ic::CLOCK),
            Kind::Note => Some(&ic::NOTE),
            Kind::Card => Some(&ic::CARD),
            Kind::Login => None,
        };
        let ink = parts::ink_on(col);
        match icon {
            Some(i) => {
                let s = (r.w * 0.46).round();
                c.icon(i, rect(r.x + (r.w - s) / 2.0, r.y + (r.h - s) / 2.0, s, s), ink);
            }
            None => {
                let letter: String = e.title.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
                draw::text(c, &letter, r, r.w * 0.44, 700, ink, Align::Center, false);
            }
        }
    }

    fn paint_list(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.t.clone();
        let x = r.x + 14.0;
        let mut y = r.y + 4.0;
        self.field(c, rect(x, y, r.w - 28.0 - 42.0, parts::FIELD_H), F::Search, tr("Search"), tr("Search"), 0.0);
        let nb = rect(r.right() - 14.0 - 34.0, y, 34.0, 34.0);
        let b = Btn { icon: Some(&icons::PLUS), name: tf("New item", "Nouvel élément"), ..Btn::default() }.primary();
        self.button(c, nb, &b, false, Hit::New);
        self.new_btn = nb;
        y += 46.0;
        if let Some((title, _)) = self.pick.clone() {
            let card = rect(x, y, r.w - 28.0, 86.0);
            c.fill_round(card, parts::CARD_R, t.accent.fade(0.16));
            c.stroke_round(card, parts::CARD_R, t.accent.fade(0.5), 1.0);
            c.icon(&ic::KEYBOARD, rect(card.x + 12.0, card.y + 12.0, 16.0, 16.0), self.readable(t.accent));
            c.text(tr("Choose the login to type into:"), rect(card.x + 36.0, card.y + 10.0, card.w - 46.0, 20.0), Font::SmallBold, t.t1, Align::Left);
            c.text(&title, rect(card.x + 36.0, card.y + 30.0, card.w - 46.0, 18.0), Font::Small, t.t2, Align::Left);
            let b = Btn::new(tr("Cancel"));
            let bx = self.button_left_of(c, card.right() - 8.0, card.y + 50.0, 32.0, &b, false, Hit::CancelPick);
            let words = if self.sel.is_some() { tr("Enter types the chosen login.") } else { tr("Search, or choose one.") };
            c.text(words, rect(card.x + 12.0, card.y + 50.0, bx - card.x - 20.0, 32.0), Font::Small, t.t2, Align::Left);
            y += 96.0;
        }
        let area = rect(r.x, y, r.w, r.bottom() - y);
        self.list_rect = area;
        let vis = self.visible();
        let content = vis.len() as f32 * ROW_H + 10.0;
        self.list_scroll = self.list_scroll.min((content - area.h).max(0.0));
        if vis.is_empty() {
            // an empty vault: the details side says what to do
            if !self.vault.data.entries.is_empty() || !self.query.is_empty() {
                let msg = if self.query.is_empty() { tr("Nothing here yet.") } else { tr("Nothing matches your search.") };
                c.text(msg, rect(x, y + 24.0, r.w - 28.0, 22.0), Font::Body, t.t3, Align::Center);
            }
            return;
        }
        let now = crate::vault::now();
        let first = (self.list_scroll / ROW_H) as usize;
        // (Tab stops at the row chosen, or at the first one in sight; the arrows move from there)
        let last = first + (area.h / ROW_H) as usize;
        let at = vis.iter().position(|&i| self.sel.as_deref() == Some(self.vault.data.entries[i].id.as_str()));
        let stop = at.filter(|k| (first..=last).contains(k)).unwrap_or(first);
        self.sight = Some(area);
        c.clip(area);
        for (k, &i) in vis.iter().enumerate().skip(first) {
            let ry = area.y + k as f32 * ROW_H - self.list_scroll;
            if ry > area.bottom() {
                break;
            }
            let mut e = self.vault.data.entries[i].clone();
            let row = rect(r.x + 8.0, ry + 1.0, r.w - 18.0, ROW_H - 2.0);
            let hit = Hit::Row(e.id.clone());
            c.list_row(row, &e.title, self.st(&hit).on(at == Some(k)), k == stop, &hit);
            self.hit(row, hit);
            self.badge(c, rect(row.x + 9.0, row.y + (row.h - 32.0) / 2.0, 32.0, 32.0), &e);
            let tx = row.x + 52.0;
            let star = if e.favorite { 22.0 } else { 0.0 };
            let code = if e.totp.is_empty() { None } else { Totp::parse(&e.totp) };
            let code_w = if code.is_some() { 76.0 } else { 0.0 };
            let tw = row.right() - tx - 10.0 - star - code_w;
            c.text(&e.title, rect(tx, row.y + 6.0, tw, 20.0), Font::BodyBold, t.t1, Align::Left);
            let host = crate::csv::host_of(&e.url);
            let sub = match e.kind {
                // the shortcut's list: the site too, to compare with the address the browser shows
                Kind::Login if self.pick.is_some() && !host.is_empty() && !e.username.is_empty() => format!("{} · {host}", e.username),
                Kind::Login if !e.username.is_empty() => e.username.clone(),
                Kind::Login => host,
                Kind::Totp => {
                    if e.username.is_empty() {
                        kind_name(Kind::Totp).to_string()
                    } else {
                        e.username.clone()
                    }
                }
                Kind::Note => kind_name(Kind::Note).to_string(),
                Kind::Card => card_masked(&e.card_number),
            };
            c.text(&sub, rect(tx, row.y + 26.0, tw, 18.0), Font::Small, t.t3, Align::Left);
            if let Some(code) = code {
                let s = Zeroizing(totp::grouped(&code.code_at(now)));
                let q = rect(row.right() - 10.0 - star - code_w, row.y, code_w, row.h);
                c.secret(|c| draw::text(c, &s.0, q, 14.0, 600, t.t1, Align::Right, true));
            }
            if e.favorite {
                c.icon_fill(&icons::STAR, rect(row.right() - 24.0, row.y + (row.h - 14.0) / 2.0, 14.0, 14.0), Color::hex(0xeab308));
            }
            e.wipe();
        }
        c.unclip();
        self.sight = None;
        self.bar(c, area, content, self.list_scroll, Bar::List);
    }

    fn paint_detail_pane(&mut self, c: &mut Canvas, r: Rect) {
        if self.form.is_some() {
            self.paint_form(c, r);
        } else if let Some(mut e) = self.selected().cloned() {
            self.paint_detail(c, r, &e);
            e.wipe();
        } else {
            let empty = self.vault.data.entries.is_empty();
            let (title, line) = if empty {
                (tr("Your vault is empty"), tr("Add your first login, or import a CSV file in Settings."))
            } else {
                (tr("Nothing selected"), tr("Choose an item in the list, or add a new one."))
            };
            let y = c.empty(rect(r.x + 20.0, r.y, r.w - 40.0, r.h - 60.0), &ic::KEY, title, line);
            let b = Btn::new(tr("New login")).icon(&icons::PLUS).primary();
            let bw = c.btn_w(&b);
            self.button_at(c, r.x + (r.w - bw) / 2.0, y, BTN_H, &b, false, Hit::NewKind(Kind::Login));
        }
    }

    fn detail_rows(&self, e: &Entry) -> Vec<DetailRow> {
        let mut rows: Vec<DetailRow> = Vec::new();
        let mut plain = |label: &str, v: &str, what: &'static str| {
            if !v.is_empty() {
                rows.push(DetailRow { label: label.into(), value: v.to_string(), secret: false, show: None, link: false, copy: what });
            }
        };
        match e.kind {
            Kind::Login => plain(tr("User name"), &e.username, "username"),
            Kind::Totp => plain(tr("Account"), &e.username, "username"),
            Kind::Card => plain(tr("Cardholder"), &e.card_holder, "holder"),
            Kind::Note => {}
        }
        let mut hidden = |label: &str, v: String, dots: String, what: &'static str| {
            let shown = self.shown.contains(what);
            rows.push(DetailRow { label: label.into(), value: if shown { v } else { dots }, secret: true, show: Some(shown), link: false, copy: what });
        };
        if e.kind == Kind::Login && !e.password.is_empty() {
            hidden(tr("Password"), e.password.clone(), DOTS.into(), "password");
        }
        if e.kind == Kind::Card {
            if !e.card_number.is_empty() {
                hidden(tr("Card number"), card_groups(&e.card_number), card_masked(&e.card_number), "number");
            }
            if !e.card_cvv.is_empty() {
                hidden(tr("Security code"), e.card_cvv.clone(), "•••".into(), "cvv");
            }
            if !e.card_expiry.is_empty() {
                let row = DetailRow { label: tr("Expires").into(), value: e.card_expiry.clone(), secret: true, show: None, link: false, copy: "expiry" };
                rows.push(row);
            }
        }
        if e.kind == Kind::Login && !e.url.is_empty() {
            rows.push(DetailRow { label: tr("Website").into(), value: e.url.clone(), secret: false, show: None, link: true, copy: "url" });
        }
        rows
    }

    /// The Copy button of a row, against `right`; its tooltip gives the keys that do the same. Returns its left edge.
    fn copy_button(&mut self, c: &mut Canvas, right: f32, y: f32, h: f32, label: &str, what: &'static str) -> f32 {
        let keys = match what {
            "password" | "number" => " (Ctrl+C)",
            "username" => " (Ctrl+B)",
            "code" => " (Ctrl+T)",
            _ => "",
        };
        let words = tr("Copy");
        let name = format!("{words}: {label}{keys}");
        self.button_left_of(c, right, y, h, &Btn::new(words).icon(&icons::COPY).named(&name), false, Hit::Copy(what))
    }

    fn paint_detail(&mut self, c: &mut Canvas, r: Rect, e: &Entry) {
        let t = self.t.clone();
        let w = (r.w - 2.0 * PAGE_PAD).min(760.0);
        let x = r.x + PAGE_PAD;
        self.sight = Some(r);
        c.clip(r);
        let mut y = r.y + 8.0 - self.page_scroll;
        // header: what it is, and what can be done with it
        self.badge(c, rect(x, y, 52.0, 52.0), e);
        let bin = Btn::round(&icons::TRASH, tr("Delete"));
        let mut bx = self.button_left_of(c, x + w, y, 52.0, &bin, false, Hit::Delete);
        bx = self.button_left_of(c, bx - 6.0, y, 52.0, &Btn::new(tr("Edit")).icon(&icons::PENCIL), false, Hit::Edit);
        let star = rect(bx - 6.0 - BTN_H, y + 10.0, BTN_H, BTN_H);
        let name = if e.favorite { tf("Remove from favorites", "Retirer des favoris") } else { tf("Add to favorites", "Ajouter aux favoris") };
        self.button(c, star, &Btn::round(&icons::STAR, name), false, Hit::Fav);
        if e.favorite {
            c.icon_fill(&icons::STAR, star.centered(16.0, 16.0), Color::hex(0xeab308));
        }
        let tw = star.x - x - 80.0;
        c.text(&e.title, rect(x + 66.0, y + 3.0, tw, 28.0), Font::Large, t.t1, Align::Left);
        let mut sub = kind_name(e.kind).to_string();
        for part in std::iter::once(&e.folder).filter(|f| !f.is_empty()).chain(&e.tags) {
            sub = format!("{sub}  ·  {part}");
        }
        c.text(&sub, rect(x + 66.0, y + 30.0, tw, 18.0), Font::Small, t.t3, Align::Left);
        y += 70.0;

        // the fields
        const H: f32 = 60.0;
        let rows = self.detail_rows(e);
        let code = if e.totp.is_empty() { None } else { Totp::parse(&e.totp) };
        let copy_w = c.btn_w(&Btn::new(tr("Copy")).icon(&icons::COPY));
        let notes_w = w - 36.0 - copy_w - 16.0;
        let notes_h = if e.notes.is_empty() { 0.0 } else { c.text_height(&e.notes, notes_w, Font::Body) + 44.0 };
        let card = rect(x, y, w, rows.len() as f32 * H + if code.is_some() { 88.0 } else { 0.0 } + notes_h);
        if card.h > 0.0 {
            c.card(card);
        }
        let (ix, right) = (x + 18.0, x + w - 18.0);
        let mut ry = y;
        for (k, mut row) in rows.into_iter().enumerate() {
            if k > 0 {
                c.hline(ix, ry, w - 36.0, t.sep);
            }
            let mut bx = self.copy_button(c, right, ry, H, &row.label, row.copy);
            if let Some(shown) = row.show {
                bx -= 6.0 + BTN_H;
                self.eye(c, rect(bx, ry + (H - BTN_H) / 2.0, BTN_H, BTN_H), shown, Hit::Show(row.copy));
            }
            if row.link {
                let b = Btn::round(&ic::LINK, tf("Open the website", "Ouvrir le site"));
                bx = self.button_left_of(c, bx - 6.0, ry, H, &b, false, Hit::OpenUrl);
            }
            c.text(&row.label, rect(ix, ry + 10.0, bx - ix - 12.0, 18.0), Font::Small, t.t3, Align::Left);
            let q = rect(ix, ry + 28.0, bx - ix - 12.0, 24.0);
            if row.secret {
                c.secret(|c| draw::text(c, &row.value, q, 15.0, 400, t.t1, Align::Left, true));
            } else {
                c.text(&row.value, q, Font::Body, t.t1, Align::Left);
            }
            zeroize::Zeroize::zeroize(&mut row.value);
            ry += H;
        }
        if let Some(code) = &code {
            if ry > y {
                c.hline(ix, ry, w - 36.0, t.sep);
            }
            // (one time for the code, the seconds and the bar: they change together)
            let ms = crate::vault::now_ms();
            let now = ms / 1000;
            let left = code.left(now);
            let label = tr("2FA code");
            let bx = self.copy_button(c, right, ry, 88.0, label, "code");
            c.text(label, rect(ix, ry + 10.0, bx - ix - 12.0, 18.0), Font::Small, t.t3, Align::Left);
            let s = Zeroizing(totp::grouped(&code.code_at(now)));
            c.secret(|c| draw::text(c, &s.0, rect(ix, ry + 28.0, bx - ix - 12.0, 34.0), 26.0, 700, t.t1, Align::Left, true));
            let bar = rect(ix, ry + 70.0, 160.0, 4.0);
            let glides = crate::sys::motion();
            let (share, late, next) = time_bar(code, ms, glides, bar.w * c.scale());
            c.fill_round(bar, 2.0, t.fill2);
            c.fill_round(rect(bar.x, bar.y, bar.w * share, 4.0), 2.0, t.accent.mix(t.orange, late));
            // (scrolled away: nothing moves)
            if bar.y < r.bottom() && bar.bottom() > r.y {
                self.code_bar = Some((bar, next));
            }
            c.text(&fill(tr("{n} s"), &[&left.to_string()]), rect(bar.right() + 8.0, ry + 63.0, 60.0, 18.0), Font::Small, t.t3, Align::Left);
            ry += 88.0;
        }
        if notes_h > 0.0 {
            if ry > y {
                c.hline(ix, ry, w - 36.0, t.sep);
            }
            let label = tr("Notes");
            self.copy_button(c, right, ry + 6.0, 44.0, label, "notes");
            c.text(label, rect(ix, ry + 10.0, notes_w, 18.0), Font::Small, t.t3, Align::Left);
            c.secret(|c| c.text_block(&e.notes, rect(ix, ry + 30.0, notes_w, notes_h - 40.0), Font::Body, t.t1));
        }
        y = card.bottom() + if card.h > 0.0 { 12.0 } else { 0.0 };

        if e.kind == Kind::Login && !e.password.is_empty() {
            y = self.paint_health(c, x, y, w, e) + 12.0;
            // auto-type: where it types, named before the click (the window in front before ours, or the shortcut's)
            let hint = match self.type_target() {
                Some((_, w)) => fill(tr("Types into “{w}”."), &[&w]),
                None if self.set.autotype => fill(tr("Or press {key} in the other window."), &[crate::settings::HOTKEYS[self.hotkey_used].0]),
                None => tr("Types the user name, Tab and the password into the window you used last.").to_string(),
            };
            let label = tr("Auto-type");
            let mut b = Btn::new(label).icon(&ic::KEYBOARD);
            if self.pick.is_some() {
                b = b.primary();
            }
            let bw = c.btn_w(&b);
            let card = c.rows_card(x, y, w, 1, H);
            let q = c.setting(card, 0, H, label, &hint, bw);
            self.button_left_of(c, q.right(), q.y, q.h, &b, false, Hit::AutoType);
            y = card.bottom() + 12.0;
        }
        if !e.history.is_empty() {
            y = self.paint_history(c, x, y, w, e) + 12.0;
        }
        c.text(&fill(tr("Edited {d}"), &[&day(e.modified)]), rect(x, y, w, 18.0), Font::Small, t.t3, Align::Left);
        self.end_page(c, r, y + 30.0);
    }

    /// The passwords the item had before: how many, then each with the day it was replaced, once shown.
    fn paint_history(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, e: &Entry) -> f32 {
        let t = self.t.clone();
        const ROW: f32 = 52.0;
        let shown = self.shown.contains("history");
        let card = rect(x, y, w, ROW + if shown { e.history.len() as f32 * ROW } else { 0.0 });
        c.card(card);
        let (ix, right) = (x + 18.0, x + w - 18.0);
        let title = fill(tr("Earlier passwords: {n}"), &[&e.history.len().to_string()]);
        let eye = rect(right - BTN_H, y + (ROW - BTN_H) / 2.0, BTN_H, BTN_H);
        self.eye(c, eye, shown, Hit::Show("history"));
        c.text(&title, rect(ix, y, eye.x - ix - 12.0, ROW), Font::Body, t.t1, Align::Left);
        for (k, o) in e.history.iter().enumerate().take(if shown { usize::MAX } else { 0 }) {
            let ry = y + (k + 1) as f32 * ROW;
            c.hline(ix, ry, w - 36.0, t.sep);
            let until = fill(tr("Until {d}"), &[&day(o.until)]);
            let words = tr("Copy");
            let said = format!("{words}: {until}");
            let b = Btn::new(words).icon(&icons::COPY).named(&said);
            let bx = self.button_left_of(c, right, ry, ROW, &b, false, Hit::CopyOld(k));
            c.text(&until, rect(ix, ry + 6.0, bx - ix - 12.0, 18.0), Font::Small, t.t3, Align::Left);
            c.secret(|c| draw::text(c, &o.password, rect(ix, ry + 23.0, bx - ix - 12.0, 24.0), 15.0, 400, t.t1, Align::Left, true));
        }
        card.bottom()
    }

    /// How good this login's protection is: the strength of its password, whether it is used elsewhere, its 2FA code.
    fn paint_health(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, e: &Entry) -> f32 {
        let t = self.t.clone();
        let card = rect(x, y, w, 96.0);
        c.card(card);
        c.text(tr("Security"), rect(x + 18.0, y + 10.0, w - 36.0, 20.0), Font::Body, t.t1, Align::Left);
        self.strength_bar(c, x + 18.0, y + 36.0, (w - 36.0).min(360.0), &e.password);
        let twins = self.vault.data.entries.iter().filter(|o| o.id != e.id && o.kind == Kind::Login && o.password == e.password).count();
        let reuse = match twins {
            0 => (&icons::CHECK, t.green, tf("Used only here", "Utilisé seulement ici").to_string()),
            1 => (&ic::REPEAT, t.red, tf("Also used for 1 other item", "Aussi utilisé pour 1 autre élément").to_string()),
            n => (&ic::REPEAT, t.red, fill(tf("Also used for {n} other items", "Aussi utilisé pour {n} autres éléments"), &[&n.to_string()])),
        };
        let two = if !e.has_code() {
            (&ic::CLOCK, t.t3, tf("No 2FA key", "Pas de clé 2FA").to_string())
        } else {
            (&icons::CHECK, t.green, tf("With a 2FA code", "Avec un code 2FA").to_string())
        };
        let mut lx = x + 18.0;
        for (icon, col, words) in [reuse, two] {
            c.icon(icon, rect(lx, y + 65.0, 14.0, 14.0), col);
            let lw = c.text_width(&words, Font::Small).ceil() + 2.0;
            let ink = if col == t.red { self.readable(col) } else { t.t2 };
            c.text(&words, rect(lx + 20.0, y + 62.0, lw, 20.0), Font::Small, ink, Align::Left);
            lx += lw + 44.0;
        }
        card.bottom()
    }

    fn paint_form(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.t.clone();
        let Some(fm) = &self.form else { return };
        let (kind, new, error, reveal) = (fm.e.kind, fm.new, fm.error.clone(), fm.reveal);
        let pw = zeroize::Zeroizing::new(fm.e.password.clone());
        let w = (r.w - 2.0 * PAGE_PAD).min(640.0);
        let x = r.x + PAGE_PAD;
        let title = match (new, kind) {
            (false, _) => tr("Edit"),
            (true, Kind::Login) => tr("New login"),
            (true, Kind::Totp) => tr("New 2FA code"),
            (true, Kind::Note) => tr("New secure note"),
            (true, Kind::Card) => tr("New card"),
        };
        // the title and the answers stay in sight; the fields scroll between them
        let top = c.page_title(x, r.y, w, title, "");
        let foot = rect(r.x, r.bottom() - 60.0, r.w, 60.0);
        let area = rect(r.x, top, r.w, foot.y - top);
        self.sight = Some(area);
        c.clip(area);
        let mut y = area.y + 2.0 - self.page_scroll;
        if new {
            const KINDS: [Kind; 4] = [Kind::Login, Kind::Totp, Kind::Note, Kind::Card];
            let labels: Vec<&str> = KINDS.iter().map(|k| kind_name(*k)).collect();
            let cur = KINDS.iter().position(|k| *k == kind).unwrap_or(0);
            let cw = c.choices_w(&labels).min(w);
            self.choices(c, rect(x, y, cw, BTN_H), &labels, cur, KINDS.iter().map(|k| Hit::Kind(*k)).collect());
            y += BTN_H + 16.0;
        }
        const FH: f32 = 36.0;
        const EYE: f32 = 28.0;
        for &f in form_fields(kind) {
            let (label, hint) = match (f, kind) {
                (F::Title, _) => (tr("Name"), tr("Example: Mail")),
                (F::User, Kind::Totp) => (tr("Account"), tr("The account the code is for")),
                (F::User, _) => (tr("User name"), tr("Email or user name")),
                (F::Pass, _) => (tr("Password"), ""),
                (F::Url, _) => (tr("Website"), "https://"),
                (F::Totp, _) => (tr("2FA key"), tr("Secret key or otpauth:// address")),
                (F::Folder, _) => (tr("Folder"), tr("None")),
                (F::Tags, _) => (tr("Tags"), tr("Separated by commas")),
                (F::Notes, _) => (tr("Notes"), ""),
                (F::Holder, _) => (tr("Cardholder"), tr("Name on the card")),
                (F::Number, _) => (tr("Card number"), ""),
                (F::Expiry, _) => (tr("Expires"), "MM/YY"),
                (F::Cvv, _) => (tr("Security code"), "CVV"),
                _ => ("", ""),
            };
            c.text(label, rect(x, y, w, 18.0), Font::SmallBold, t.t2, Align::Left);
            y += 21.0;
            match f {
                F::Pass => {
                    let fr = self.field(c, rect(x, y, w, FH), f, label, "", 70.0);
                    self.eye(c, rect(fr.right() - 64.0, fr.y + 4.0, EYE, EYE), reveal, Hit::Reveal(F::Pass));
                    let b = Btn::round(&ic::DICE, tf("New random password", "Nouveau mot de passe au hasard"));
                    self.button(c, rect(fr.right() - 33.0, fr.y + 4.0, EYE, EYE), &b, false, Hit::Generate);
                    y += FH + 4.0;
                    self.strength_bar(c, x + 2.0, y, w.min(360.0), &pw);
                    y += 24.0;
                }
                F::Number | F::Cvv => {
                    let fr = self.field(c, rect(x, y, if f == F::Cvv { 160.0 } else { w }, FH), f, label, hint, 36.0);
                    self.eye(c, rect(fr.right() - 33.0, fr.y + 4.0, EYE, EYE), reveal, Hit::Reveal(f));
                    y += FH + 12.0;
                }
                F::Totp => {
                    let b = Btn::new(tr("From a QR picture…")).icon(&ic::IMAGE);
                    let bw = c.btn_w(&b);
                    self.field(c, rect(x, y, w - bw - 10.0, FH), f, label, hint, 0.0);
                    self.button_left_of(c, x + w, y, FH, &b, false, Hit::QrImage);
                    y += FH + 12.0;
                }
                F::Folder => {
                    self.field(c, rect(x, y, w, FH), f, label, hint, 0.0);
                    y += FH + 6.0;
                    let cur = self.form.as_ref().map(|fm| fm.e.folder.clone()).unwrap_or_default();
                    let mut lx = x;
                    for name in self.folders().into_iter().take(8) {
                        let b = Btn::new(&name);
                        let bw = c.btn_w(&b) - 8.0;
                        if lx + bw > x + w {
                            break;
                        }
                        let q = rect(lx, y, bw, 26.0);
                        let hit = Hit::FolderChip(name.clone());
                        c.btn(q, &b, self.st(&hit).on(cur == name), &hit);
                        self.hit(q, hit);
                        lx += bw + 6.0;
                    }
                    y += if lx > x { 26.0 + 12.0 } else { 6.0 };
                }
                F::Notes => {
                    self.field(c, rect(x, y, w, 110.0), f, label, hint, 0.0);
                    y += 122.0;
                }
                _ => {
                    self.field(c, rect(x, y, if f == F::Expiry { 160.0 } else { w }, FH), f, label, hint, 0.0);
                    y += FH + 12.0;
                }
            }
        }
        self.end_page(c, area, y + 8.0);
        c.hline(foot.x, foot.y, foot.w, t.sep);
        let bx = self.button_at(c, x, foot.y, foot.h, &Btn::new(tr("Save")).primary(), false, Hit::Save);
        let bx = self.button_at(c, bx + 10.0, foot.y, foot.h, &Btn::new(tr("Cancel")), false, Hit::Cancel);
        c.text(&error, rect(bx + 16.0, foot.y, (x + w - bx - 16.0).max(0.0), foot.h), Font::Body, self.readable(t.red), Align::Left);
    }

    // ───────────────────────── on top ─────────────────────────

    /// The open menu: the kinds of a new item, or the languages of the settings.
    fn paint_menus(&mut self, c: &mut Canvas, w: f32, h: f32) {
        if self.menu_new && self.screen == Screen::Main {
            let nb = self.new_btn;
            let items: Vec<MenuItem> = NEW_KINDS
                .iter()
                .map(|(k, icon)| MenuItem { icon: Some(icon), keys: if *k == Kind::Login { "Ctrl+N" } else { "" }, ..MenuItem::new(kind_name(*k)) })
                .collect();
            let ids: Vec<Hit> = NEW_KINDS.iter().map(|(k, _)| Hit::NewKind(*k)).collect();
            self.menu(c, (w, h), nb, &items, ids);
        } else if self.menu_lang
            && let Some(at) = self.hits.rect_of(|h| *h == Hit::LangMenu)
        {
            let list = super::views::lang_choices();
            let cur = super::views::lang_index(&self.set.lang);
            let items: Vec<MenuItem> = list.iter().enumerate().map(|(i, l)| MenuItem { ticked: i == cur, ..MenuItem::new(l.1) }).collect();
            let ids: Vec<Hit> = (0..items.len()).map(Hit::Lang).collect();
            self.menu(c, (w, h), at, &items, ids);
        }
    }

    /// `items` under `at`, their right edges together.
    fn menu(&mut self, c: &mut Canvas, view: (f32, f32), at: Rect, items: &[MenuItem], ids: Vec<Hit>) {
        let hot = ids.iter().position(|h| self.hovered(h)).or(self.menu_hi);
        let mw = c.menu_size(items).0;
        for (r, id) in c.menu(pt(at.right() - mw, at.bottom() + 4.0), view, items, hot, &ids).into_iter().zip(&ids) {
            self.hits.add(r, id.clone());
        }
        self.menu_ids = ids;
    }

    fn paint_modal(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(modal) = self.modal.clone() else { return };
        let t = self.t.clone();
        let veil = c.veil(w, h, &"modal");
        self.hits.add(rect(0.0, TITLE_H, w, h - TITLE_H), Hit::Backdrop);
        let name_of = |id: &str| self.entry(id).map(|e| e.title.clone()).unwrap_or_default();
        let (title, text, ok, danger, fields): (String, String, &str, bool, Vec<(F, &str)>) = match &modal {
            Modal::Delete(id) => (
                fill(tr("Delete \u{201c}{name}\u{201d}?"), &[&name_of(id)]),
                tr("It goes to the bin and stays there 30 days.").into(),
                tr("Delete"),
                true,
                vec![],
            ),
            Modal::Purge(id) => {
                let name = self.vault.data.bin.iter().find(|e| &e.id == id).map(|e| e.title.clone()).unwrap_or_default();
                (fill(tr("Delete \u{201c}{name}\u{201d} for good?"), &[&name]), tr("It cannot be brought back.").into(), tr("Delete"), true, vec![])
            }
            Modal::EmptyBin => (tr("Empty the bin?").into(), tr("What it holds cannot be brought back.").into(), tr("Empty the bin"), true, vec![]),
            Modal::Copies(_) if self.copies.is_empty() => {
                (tr("Automatic copies").into(), tr("None yet: one is made on the first change of each day.").into(), tr("Go back to this copy"), false, vec![])
            }
            Modal::Copies(_) => (
                tr("Automatic copies").into(),
                tr("The vault becomes what it was in the copy you choose. What it holds now is kept as a copy too, so you can come back.").into(),
                tr("Go back to this copy"),
                false,
                vec![],
            ),
            Modal::NewFolder => (tr("New folder").into(), String::new(), tr("Create"), false, vec![(F::ModalA, tr("Name"))]),
            Modal::DeleteFolder(name) => (
                fill(tr("Remove the folder \u{201c}{name}\u{201d}?"), &[name]),
                tr("Its items stay in the vault, without a folder.").into(),
                tr("Remove"),
                true,
                vec![],
            ),
            Modal::ChangePassword => (
                tr("Change the master password").into(),
                tr("Your vault is sealed again with the new password. Backups keep their old password.").into(),
                tr("Change"),
                false,
                vec![(F::ModalA, tr("Current master password")), (F::ModalB, tr("New master password")), (F::ModalC, tr("Type it again"))],
            ),
            Modal::ExportCsv => (
                tf("Export to a CSV file", "Exporter dans un fichier CSV").into(),
                tf(
                    "The file is not encrypted: anyone who opens it reads all your passwords. Use it to move to another password manager, then delete it. The bin and earlier passwords are not in it.",
                    "Le fichier n'est pas chiffré : quiconque l'ouvre lit tous vos mots de passe. Servez-vous-en pour passer à un autre gestionnaire, puis supprimez-le. La corbeille et les anciens mots de passe n'y sont pas.",
                )
                .into(),
                tr("Export…"),
                true,
                vec![(F::ModalA, tr("Current master password"))],
            ),
            Modal::Restore(path) => (
                tr("Restore from a backup").into(),
                fill(
                    tr("Items of {file} that are not in your vault are added; newer versions replace older ones."),
                    &[&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()],
                ),
                tr("Restore"),
                false,
                vec![(F::ModalA, tr("The backup's master password"))],
            ),
        };
        let mw = 460.0f32.min(w - 40.0);
        let fw = mw - 48.0;
        let title_h = c.text_height(&title, fw, Font::Large).max(26.0);
        let text_h = if text.is_empty() { 0.0 } else { c.text_height(&text, fw, Font::Body) + 14.0 };
        let strength = matches!(modal, Modal::ChangePassword);
        let error = self.modal_error.clone();
        let error_h = if error.is_empty() { 0.0 } else { c.text_height(&error, fw, Font::Body).max(22.0) + 6.0 };
        const COPY_ROW: f32 = 32.0;
        let list = if let Modal::Copies(i) = &modal {
            self.copies.iter().map(|k| (k.1.clone(), k.2)).enumerate().map(|(k, r)| (k == *i, r)).collect()
        } else {
            vec![]
        };
        let mh = 24.0
            + title_h
            + 12.0
            + text_h
            + fields.len() as f32 * 46.0
            + if strength { 22.0 } else { 0.0 }
            + list.len() as f32 * COPY_ROW
            + error_h
            + 10.0
            + BTN_H
            + 24.0;
        let card = c.sheet_at(rect(((w - mw) / 2.0).round(), ((h - mh) / 2.0).round(), mw, mh), veil);
        self.hits.add(card, Hit::Backdrop);
        let x = card.x + 24.0;
        let mut y = card.y + 24.0;
        c.text_block(&title, rect(x, y, fw, title_h), Font::Large, t.t1);
        y += title_h + 12.0;
        if !text.is_empty() {
            c.text_block(&text, rect(x, y, fw, text_h), Font::Body, t.t2);
            y += text_h;
        }
        let secret = matches!(modal, Modal::ChangePassword | Modal::ExportCsv | Modal::Restore(_));
        for (k, (f, hint)) in fields.iter().enumerate() {
            let r = self.field(c, rect(x, y, fw, 36.0), *f, hint, hint, if secret && k == 0 { 34.0 } else { 0.0 });
            if secret && k == 0 {
                self.eye(c, rect(r.right() - 33.0, r.y + 4.0, 28.0, 28.0), self.reveal_modal, Hit::Reveal(*f));
            }
            y += 46.0;
            if strength && *f == F::ModalB {
                let pw = self.modal_b.clone();
                self.strength_bar(c, x + 2.0, y - 6.0, fw, &pw);
                y += 22.0;
            }
        }
        for (k, (on, (when, n))) in list.iter().enumerate() {
            let r = rect(x - 8.0, y + k as f32 * COPY_ROW, fw + 16.0, COPY_ROW - 2.0);
            let hit = Hit::PickCopy(k);
            c.list_row(r, when, self.st(&hit).on(*on), *on, &hit);
            self.hits.add(r, hit);
            c.text(when, rect(r.x + 10.0, r.y, r.w * 0.6, r.h), Font::Body, t.t1, Align::Left);
            let items = if *n == 1 { tr("1 item").to_string() } else { fill(tr("{n} items"), &[&n.to_string()]) };
            c.text(&items, rect(r.x + r.w * 0.6, r.y, r.w * 0.4 - 12.0, r.h), Font::Small, t.t3, Align::Right);
        }
        y += list.len() as f32 * COPY_ROW;
        if !error.is_empty() {
            let ink = parts::readable(t.red, if t.dark { Color::hex(0x2a2a2d) } else { Color::hex(0xfbfbfd) });
            c.text_block(&error, rect(x, y, fw, error_h), Font::Body, ink);
        }
        let by = card.bottom() - 24.0 - BTN_H;
        // a backup being opened, a key being made: the button says so and waits
        let opening = self.restoring && matches!(modal, Modal::Restore(_));
        let waits = opening || self.changing && (strength || modal == Modal::ExportCsv) || matches!(modal, Modal::Copies(_)) && self.copies.is_empty();
        let ok = if opening { tr("Opening the backup…") } else { ok };
        let b = Btn::new(ok).tone(if danger { Tone::Danger } else { Tone::Accent });
        let bx = self.button_left_of(c, card.right() - 24.0, by, BTN_H, &b, waits, Hit::ModalOk);
        self.button_left_of(c, bx - 10.0, by, BTN_H, &Btn::new(tr("Cancel")), false, Hit::ModalCancel);
    }

    fn paint_toast(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some((text, _)) = self.toast.clone() else { return };
        // (a long message is cut in two sentences' worth of width by the kit: this one wraps)
        if c.text_width(&text, Font::BodyBold) + 40.0 <= w - 48.0 {
            c.toast(w, h, None, &text, &"toast");
            return;
        }
        let tw = w - 48.0;
        let th = c.text_height(&text, tw - 40.0, Font::BodyBold);
        let r = rect(24.0, h - th - 20.0 - 30.0, tw, th + 20.0);
        c.fill_round(r, 18.0, if self.t.dark { Color::hex(0x3a3a3e) } else { Color::hex(0x2a2a2e) });
        c.text_block(&text, rect(r.x + 20.0, r.y + 10.0, tw - 40.0, th), Font::BodyBold, Color::hex(0xffffff));
    }
}

/// The bar of the time a 2FA code has left, `width` pixels long when full: the part of it that is left, how orange it is
/// (0 to 1: it turns during the sixth second before the end), and in how many milliseconds to draw it again. It glides,
/// by steps of about a third of a pixel, or goes down once a second when Windows shows no animations.
fn time_bar(code: &Totp, ms: u64, glides: bool, width: f32) -> (f32, f32, u32) {
    if !glides {
        let left = code.left(ms / 1000);
        // (5: Windows may count a little short)
        return (left as f32 / code.period as f32, if left <= 5 { 1.0 } else { 0.0 }, 1005 - (ms % 1000) as u32);
    }
    let left = code.left_ms(ms) as f32;
    let (share, late) = (left / (code.period * 1000) as f32, ((6000.0 - left) / 1000.0).clamp(0.0, 1.0));
    let third = 1000.0 * code.period as f32 / width.max(1.0) / 3.0;
    (share, late, third.clamp(31.0, 62.0) as u32)
}

/// The kinds of the "New item" menu.
pub const NEW_KINDS: [(Kind, Icon); 4] = [(Kind::Login, ic::KEY), (Kind::Totp, ic::CLOCK), (Kind::Note, ic::NOTE), (Kind::Card, ic::CARD)];

/// A string wiped when dropped.
struct Zeroizing(String);

impl Drop for Zeroizing {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.0);
    }
}

#[cfg(test)]
mod bar_tests {
    use super::{Totp, time_bar};

    /// From one image to the next the bar moves by less than a pixel, on every screen and for every usual period; it
    /// is full when a code comes and empty when it goes; it is never drawn more than about 30 times a second.
    #[test]
    fn the_time_bar_glides() {
        for (period, scale) in [(30, 1.0), (30, 1.5), (30, 3.0), (60, 1.0), (60, 2.0)] {
            let code = Totp::parse(&format!("otpauth://totp/a?secret=GEZDGNBVGY3TQOJQ&period={period}")).unwrap();
            let start = 1_796_644_800_000;
            let width = 160.0 * scale;
            let (first, plain, _) = time_bar(&code, start, true, width);
            assert_eq!((first, plain), (1.0, 0.0));
            let (mut ms, mut was, mut red) = (start, first, plain);
            loop {
                let next = time_bar(&code, ms, true, width).2;
                assert!((31..=62).contains(&next));
                // (Windows' timers go by steps of 16 ms)
                ms += next as u64 + 16;
                if ms >= start + period * 1000 {
                    break;
                }
                let (share, late, _) = time_bar(&code, ms, true, width);
                assert!(share < was && (was - share) * width < 1.0, "{period} s at {scale}: a step of {} px", (was - share) * width);
                assert!(late >= red && late - red < 0.1);
                assert_eq!(late == 1.0, ms >= start + (period - 5) * 1000);
                (was, red) = (share, late);
            }
            assert!(was * width < 1.0 && red == 1.0);
        }
    }

    #[test]
    fn without_animations_it_goes_down_once_a_second() {
        let code = Totp::parse("GEZDGNBVGY3TQOJQ").unwrap();
        let start = 1_796_644_800_000;
        assert_eq!(time_bar(&code, start, false, 160.0), (1.0, 0.0, 1005));
        assert_eq!(time_bar(&code, start + 999, false, 160.0), (1.0, 0.0, 6));
        assert_eq!(time_bar(&code, start + 15_400, false, 160.0), (0.5, 0.0, 605));
        assert_eq!(time_bar(&code, start + 25_000, false, 160.0).1, 1.0);
    }
}

#[cfg(test)]
mod date_tests {
    #[test]
    fn dates_follow_the_pc() {
        // (around noon UTC: the same day in nearly every time zone)
        assert_eq!(super::date(951_825_600), "2000-02-29");
        assert_eq!(super::date(1_796_644_800), "2026-12-07");
    }
}
