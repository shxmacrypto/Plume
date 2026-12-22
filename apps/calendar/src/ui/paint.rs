//! Drawing the frame: sidebar (new event, mini month, calendars, the next event), title bar with the quick-add box,
//! toolbar, and what floats above the views: event details, menus, dialogs, messages and reminders. The controls are
//! those of the kit (`plume_ui::parts`).

use super::{App, ConfirmAct, DlgKind, Drag, Field, Id, OccRef, View, color, editor};
use crate::{
    date::{DAY, Date},
    i18n::{self, fill, tr},
    model::{Occ, PALETTE},
    popup,
    tz::{self},
};
use plume_ui::{
    Align, Btn, Canvas, Color, Font, PaintCx, Rect, St, Theme,
    icons::{self, Icon, Part},
    parts::{self, BTN_H, BTN_SMALL_H, CAPTION_W, FIELD_H, MenuItem, NAV_H, PAGE_PAD, Role, SIDEBAR_W, TITLE_H, Tone, Word, contrast, ink_on, readable, word},
    rect,
};
use windows::{
    Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeMedianCut,
        WICDecodeMetadataCacheOnLoad,
    },
    core::Interface,
};

/// The bar under the title bar: the period shown, how to move in it, the views.
pub const TOOLBAR_H: f32 = 52.0;

pub const BELL: Icon = Icon { name: "BELL", vb: 16.0, parts: &[Part::P("M4 11V7.5a4 4 0 0 1 8 0V11l1.2 1.5H2.8z"), Part::P("M6.6 14h2.8")] };
pub const REPEAT: Icon =
    Icon { name: "REPEAT", vb: 16.0, parts: &[Part::P("M3 7.5V6.5A2 2 0 0 1 5 4.5h8M11 2.5l2 2-2 2"), Part::P("M13 8.5v1a2 2 0 0 1-2 2H3M5 13.5l-2-2 2-2")] };
pub const PLACE: Icon =
    Icon { name: "PLACE", vb: 16.0, parts: &[Part::P("M8 14s4.5-4.2 4.5-7.5a4.5 4.5 0 0 0-9 0C3.5 9.8 8 14 8 14z"), Part::C(8.0, 6.5, 1.6)] };
pub const CLOCK: Icon = Icon { name: "CLOCK", vb: 16.0, parts: &[Part::C(8.0, 8.0, 5.8), Part::P("M8 4.8V8l2.2 1.6")] };
pub const LINK: Icon = Icon {
    name: "LINK",
    vb: 16.0,
    parts: &[Part::P("M6.8 9.2a2.6 2.6 0 0 0 3.7 0l2-2a2.6 2.6 0 0 0-3.7-3.7l-.8.8"), Part::P("M9.2 6.8a2.6 2.6 0 0 0-3.7 0l-2 2a2.6 2.6 0 0 0 3.7 3.7l.8-.8")],
};
pub const CALENDAR: Icon = Icon { name: "CALENDAR", vb: 16.0, parts: &[Part::R(2.5, 3.5, 11.0, 10.0, 2.0), Part::P("M2.5 6.8h11M5.5 2v3M10.5 2v3")] };
pub const NOTE: Icon = Icon { name: "NOTE", vb: 16.0, parts: &[Part::P("M3 4h10M3 8h10M3 12h6")] };

pub const LOGO: &[u8] = include_bytes!("../../../../assets/brand/plume-calendar-256.png");

pub fn png(wic: &IWICImagingFactory, bytes: &'static [u8]) -> Option<IWICBitmapSource> {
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

/// The color of the kit's dialogs, menus and details: the one under their text fields.
fn sheet_color(t: &Theme) -> Color {
    if t.dark { Color::hex(0x2a2a2d) } else { Color::hex(0xfbfbfd) }
}

/// The opaque color under a text field (the native field paints it).
pub fn field_bg(t: &Theme, f: Field) -> Color {
    t.fill.over(if f == Field::Quick { t.bg } else { sheet_color(t) })
}

/// Soft fill and readable text for an event of color `c`.
pub fn event_colors(t: &Theme, c: Color) -> (Color, Color) {
    let under = if t.dark { Color::hex(0x242426) } else { Color::hex(0xffffff) };
    let fill = c.fade(if t.dark { 0.30 } else { 0.18 }).over(under);
    let ink = c.mix(if t.dark { Color::hex(0xffffff) } else { Color::hex(0x000000) }, if t.dark { 0.62 } else { 0.5 });
    (fill, if contrast(ink, fill) >= 4.5 { ink } else { t.t1 })
}

impl App {
    // ───────────────────────── small pieces ─────────────────────────

    pub(super) fn hot(&self, id: &Id) -> bool {
        self.hover.as_ref() == Some(id)
    }

    /// How a control is now, for the kit.
    pub(super) fn st(&self, id: &Id) -> St {
        St::of(id, self.hover.as_ref(), self.pressed.as_ref())
    }

    /// A button of the kit.
    pub(super) fn button(&mut self, c: &mut Canvas, r: Rect, b: &Btn, id: Id) {
        c.btn(r, b, self.st(&id), &id);
        self.hits.add(r, id);
    }

    /// A few choices side by side from `x`, one chosen; returns their width.
    pub(super) fn choices(&mut self, c: &mut Canvas, x: f32, y: f32, labels: &[&str], ids: Vec<Id>, cur: usize) -> f32 {
        let w = c.choices_w(labels);
        self.choices_in(c, rect(x, y, w, BTN_H), labels, ids, cur);
        w
    }

    /// The same in a rectangle given.
    pub(super) fn choices_in(&mut self, c: &mut Canvas, r: Rect, labels: &[&str], ids: Vec<Id>, cur: usize) {
        let hot = ids.iter().position(|id| self.hot(id));
        for (q, id) in c.choices(r, labels, cur, hot, &ids).into_iter().zip(ids) {
            self.hits.add(q, id);
        }
    }

    /// A text field; the native field covers it while it is being typed in.
    pub(super) fn field_box(&mut self, c: &mut Canvas, r: Rect, f: Field, shown: &str, placeholder: &str, font: Font) {
        let t = self.t.clone();
        // (a menu opened over the card: Windows' field would be drawn in front of it)
        let open = self.edit_for == Some(f) && self.menu.is_none();
        let many = f == Field::Notes;
        c.field(r, placeholder, open, self.st(&Id::Field(f)), &Id::Field(f));
        let left = if matches!(f, Field::Quick | Field::Search) { 34.0 } else { 12.0 };
        let inner =
            if many { rect(r.x + 10.0, r.y + 8.0, r.w - 20.0, r.h - 14.0) } else { rect(r.x + left - 2.0, r.y + (r.h - 20.0) / 2.0, r.w - left - 8.0, 20.0) };
        if open {
            self.edit_rect = Some(inner);
        }
        if !open || self.edit_shown != Some(f) {
            let line = rect(r.x + left, r.y, r.w - left - 10.0, r.h);
            match (shown.is_empty(), many) {
                (true, true) => c.text(placeholder, rect(line.x, r.y + 7.0, line.w, 20.0), font, t.t4, Align::Left),
                (true, false) => c.text(placeholder, line, font, t.t4, Align::Left),
                (false, true) => {
                    c.clip(r.inset(4.0));
                    c.text_block(shown, rect(line.x, r.y + 8.0, line.w, r.h), font, t.t1);
                    c.unclip();
                }
                (false, false) => c.text(shown, line, font, t.t1, Align::Left),
            }
        }
        self.hits.add(r, Id::Field(f));
    }

    /// − and + beside a date, a time or a number.
    pub(super) fn stepper(&mut self, c: &mut Canvas, x: f32, y: f32, f: Field) {
        let t = self.t.clone();
        for (k, (dir, glyph)) in [(-1, "−"), (1, "+")].into_iter().enumerate() {
            let r = rect(x + k as f32 * 26.0, y + 4.0, 26.0, 26.0);
            let id = Id::EdStep(f, dir);
            c.fill_round(r, 13.0, if self.hot(&id) { t.fill } else { Color::TRANSPARENT });
            c.secret(|c| c.text(glyph, r, Font::Title, t.t2, Align::Center));
            c.note(r, Role::Button, glyph, self.st(&id), &id);
            self.hits.add(r, id);
        }
    }

    /// A dialog of the kit, in the middle of the window over its veil; returns where its contents go.
    pub(super) fn sheet(&mut self, c: &mut Canvas, cx: &PaintCx, w: f32, h: f32) -> Rect {
        let w = w.min(cx.w - 40.0);
        c.veil(cx.w, cx.h, &"sheet");
        self.hits.add(rect(0.0, 0.0, cx.w, cx.h), Id::Scrim);
        // (no movement: Windows' text field would not follow)
        c.sheet_at(rect(((cx.w - w) / 2.0).round(), ((cx.h - h) / 2.0).max(8.0).round(), w, h), 1.0)
    }

    /// The buttons of a dialog at its bottom right, the main one last. Returns where they start.
    pub(super) fn foot(&mut self, c: &mut Canvas, card: Rect, buttons: Vec<(Btn, Id)>) -> f32 {
        let widths: Vec<f32> = buttons.iter().map(|(b, _)| c.btn_w(b).max(92.0)).collect();
        let start = card.right() - 24.0 - widths.iter().sum::<f32>() - 10.0 * (buttons.len() - 1) as f32;
        let mut x = start;
        for ((b, id), w) in buttons.into_iter().zip(widths) {
            self.button(c, rect(x, card.bottom() - 24.0 - BTN_H, w, BTN_H), &b, id);
            x += w + 10.0;
        }
        start
    }

    /// The scroll bar of an area; it can be dragged. `k`: which one (see `Id::Bar`).
    pub(super) fn bar_of(&mut self, c: &mut Canvas, area: Rect, content: f32, top: f32, k: u8) {
        let id = Id::Bar(k);
        let mut st = self.st(&id);
        st.down |= self.drag_bar.is_some_and(|b| b.0 == k);
        if let Some(r) = c.scroll_bar(area, content, top, st, &id) {
            if let Some(b) = self.drag_bar.as_mut().filter(|b| b.0 == k) {
                (b.1, b.2) = (area, content);
            }
            self.bars[k as usize] = (area, content);
            self.hits.add(r, id);
        }
    }

    // ───────────────────────── frame ─────────────────────────

    pub(super) fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.hits.clear();
        self.edit_rect = None;
        self.refresh_occs();
        let t = self.t.clone();
        c.skin(&t);
        c.clear(t.bg);
        self.paint_sidebar(c, cx);
        let mut body = rect(SIDEBAR_W, TITLE_H, cx.w - SIDEBAR_W, cx.h - TITLE_H);
        self.paint_quick(c, cx);
        if self.settings_open {
            self.paint_settings(c, body);
        } else {
            let bar = body.cut_top(TOOLBAR_H);
            self.paint_toolbar(c, bar);
            let mut page = body.inset_xy(PAGE_PAD, 0.0);
            page.h -= 20.0;
            match self.view {
                View::Month => self.paint_month(c, page),
                View::Week | View::Day => self.paint_week(c, page, cx),
                View::Agenda => self.paint_agenda(c, page),
            }
        }
        self.paint_understood(c, cx);
        let ids = [Id::Min, Id::Max, Id::Close];
        let hot = ids.iter().position(|id| self.hot(id) || self.pressed.as_ref() == Some(id));
        let caption: Vec<(Rect, Id)> = c.window_buttons(cx.w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids).collect();
        let modal = self.modal();
        if !modal && (self.peek.is_some() || self.menu.is_some()) {
            // a click elsewhere closes the details or the menu
            self.hits.add(rect(0.0, 0.0, cx.w, cx.h), Id::Scrim);
        }
        if !modal {
            self.paint_peek(c, cx);
        }
        self.paint_search(c, cx);
        self.paint_editor(c, cx);
        self.paint_dialog(c, cx);
        self.paint_scope(c, cx);
        self.paint_confirm(c, cx);
        self.paint_menu(c, cx, modal);
        self.paint_alerts(c, cx);
        self.paint_toast(c, cx);
        // (above everything: the window can always be moved to the taskbar or closed)
        for (r, id) in caption {
            self.hits.add(r, id);
        }
    }

    /// The quick-add box, in the title bar.
    fn paint_quick(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let t = self.t.clone();
        let x = SIDEBAR_W + PAGE_PAD;
        let r = rect(x, 6.0, (cx.w - 3.0 * CAPTION_W - 20.0 - x).clamp(160.0, 560.0), FIELD_H);
        let quick = self.quick.clone();
        self.field_box(c, r, Field::Quick, &quick, tr("Add an event: “Lunch with Max tomorrow 12:30”"), Font::Body);
        c.icon(&icons::PLUS, rect(r.x + 11.0, r.y + 9.0, 16.0, 16.0), if self.edit_for == Some(Field::Quick) { readable(t.accent, t.bg) } else { t.t3 });
        self.quick_rect = r;
    }

    /// While typing in the quick-add box: the event it will make, read again at each letter.
    fn paint_understood(&mut self, c: &mut Canvas, cx: &PaintCx) {
        if self.edit_for != Some(Field::Quick) || self.editor.is_some() || self.dialog.is_some() {
            return;
        }
        let Some((ev, _)) = self.understood(&self.quick) else { return };
        let t = self.t.clone();
        let z = self.zone();
        let (start, end) =
            if ev.all_day { (tz::day_start(&z, tz::floating_date(ev.start)), tz::day_start(&z, tz::floating_date(ev.end))) } else { (ev.start, ev.end) };
        let mut when = self.when_text(&OccRef { start, end, all_day: ev.all_day, ..OccRef::default() });
        let day = tz::date_at(&z, start);
        if day == self.today() {
            when = format!("{} · {when}", tr("Today"));
        }
        if !ev.location.is_empty() {
            when = format!("{when} · {}", ev.location);
        }
        let add = Btn::new(tr("Add")).primary();
        let bw = c.btn_w(&add);
        let q = self.quick_rect;
        let want = c.text_width(&when, Font::Small).max(c.text_width(&ev.title, Font::BodyBold)).ceil() + bw + 92.0;
        let r = c.sheet_at(rect(q.x, q.bottom() + 6.0, want.max(q.w.min(360.0)).min((cx.w - q.x - 16.0).max(1.0)), 60.0), 1.0);
        self.hits.add(r, Id::Scroll);
        let col = self.store.default_cal().map_or(t.accent, |i| color(&self.store.cals[i].color));
        c.fill_round(rect(r.x + 16.0, r.y + 14.0, 32.0, 32.0), 16.0, col.fade(0.22));
        c.icon(&CALENDAR, rect(r.x + 24.0, r.y + 22.0, 16.0, 16.0), readable(col, sheet_color(&t)));
        let tw = r.w - bw - 92.0;
        c.text(&ev.title, rect(r.x + 60.0, r.y + 10.0, tw, 20.0), Font::BodyBold, t.t1, Align::Left);
        c.text(&when, rect(r.x + 60.0, r.y + 30.0, tw, 18.0), Font::Small, t.t2, Align::Left);
        self.button(c, rect(r.right() - 14.0 - bw, r.y + 14.0, bw, BTN_H), &add, Id::QuickAdd);
    }

    /// "November 2026", "Nov 9 – 15, 2026"…
    pub fn period_title(&self) -> String {
        let (a, b) = self.range();
        match self.view {
            View::Month => i18n::month_year(self.anchor),
            View::Day => i18n::cap(&i18n::long_date_year(self.anchor)),
            View::Week | View::Agenda => i18n::span(a, b.add_days(-1)),
        }
    }

    fn paint_toolbar(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.t.clone();
        let y = r.y + 2.0;
        // on the right: the views, and before them how to move
        let labels = [tr("Day"), tr("Week"), tr("Month"), tr("Agenda")];
        let views = [View::Day, View::Week, View::Month, View::Agenda];
        let cur = views.iter().position(|v| *v == self.view).unwrap_or(0);
        let sw = c.choices_w(&labels);
        let sx = r.right() - PAGE_PAD - sw;
        let today = Btn::new(tr("Today"));
        let tw = c.btn_w(&today);
        let mut x = sx - 16.0 - 3.0 * 34.0 - 6.0 - tw;
        let title = self.period_title();
        let room = (x - 12.0 - (r.x + PAGE_PAD)).max(0.0);
        let font = [Font::Hero, Font::Large].into_iter().find(|f| c.text_width(&title, *f) <= room).unwrap_or(Font::Title);
        c.text(&title, rect(r.x + PAGE_PAD, y, room, BTN_H), font, t.t1, Align::Left);
        self.button(c, rect(x, y, BTN_H, BTN_H), &Btn::round(&icons::SEARCH, tr("Search")), Id::Search);
        x += 40.0;
        self.button(c, rect(x, y, BTN_H, BTN_H), &Btn::round(&icons::BACK, word(Word::Back)), Id::Prev);
        x += 34.0;
        self.button(c, rect(x, y, tw, BTN_H), &today, Id::Today);
        x += tw + 2.0;
        self.button(c, rect(x, y, BTN_H, BTN_H), &Btn::round(&icons::FORWARD, word(Word::Forward)), Id::Next);
        self.choices(c, sx, y, &labels, views.map(Id::Tab).to_vec(), cur);
    }

    fn paint_sidebar(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let t = self.t.clone();
        c.sidebar(cx.h);
        let wic = self.gfx.wic.clone();
        c.app_name(18.0, SIDEBAR_W - 30.0, "Plume Calendar", cx.active, 1, || png(&wic, LOGO));
        let (x, w) = (12.0, SIDEBAR_W - 24.0);
        self.button(c, rect(x, TITLE_H + 8.0, w, 36.0), &Btn::new(tr("New event")).icon(&icons::PLUS).primary(), Id::NewEvent);
        let y = self.paint_mini(c, rect(x, TITLE_H + 58.0, w, 0.0)) + 14.0;
        // at the bottom: the settings, and what comes next
        let gear = rect(10.0, cx.h - NAV_H - 14.0, SIDEBAR_W - 20.0, NAV_H);
        c.nav(gear, &icons::GEAR, tr("Settings"), "", self.st(&Id::Settings).on(self.settings_open), &Id::Settings);
        self.hits.add(gear, Id::Settings);
        let bottom = self.paint_next(c, rect(x, gear.y - 10.0, w, 0.0));
        // between them, the calendars: they scroll when there are too many
        c.text(tr("Calendars"), rect(x + 6.0, y, w - 40.0, 28.0), Font::SmallBold, t.t3, Align::Left);
        self.button(c, rect(x + w - 28.0, y, BTN_SMALL_H, BTN_SMALL_H), &Btn::round(&icons::PLUS, tr("New calendar")), Id::CalAdd);
        const ROW: f32 = 34.0;
        let area = rect(0.0, y + 32.0, SIDEBAR_W - 1.0, (bottom - 8.0 - y - 32.0).max(0.0));
        let total = self.store.cals.len() as f32 * ROW;
        self.side = area;
        self.side_scroll = self.side_scroll.clamp(0.0, (total - area.h).max(0.0));
        c.clip(area);
        for i in 0..self.store.cals.len() {
            let row = rect(10.0, area.y + i as f32 * ROW - self.side_scroll, SIDEBAR_W - 20.0, ROW);
            if row.bottom() > area.y && row.y < area.bottom() {
                self.paint_cal(c, row, i, &area);
            }
        }
        c.unclip();
        self.bar_of(c, area, total, self.side_scroll, 3);
    }

    /// A calendar of the sidebar: its color, ticked when it is shown, its name, what is wrong with it.
    fn paint_cal(&mut self, c: &mut Canvas, row: Rect, i: usize, area: &Rect) {
        let t = self.t.clone();
        let cal = self.store.cals[i].clone();
        let id = Id::CalToggle(i);
        let hot = self.hot(&id) || self.hot(&Id::CalMore(i));
        if hot {
            c.fill_round(row, parts::ROW_R, t.hover);
        }
        let col = color(&cal.color);
        let d = rect(row.x + 10.0, row.y + 8.0, 18.0, 18.0);
        if cal.visible {
            c.fill_round(d, 9.0, col);
            c.icon_stroke(&icons::CHECK, d.centered(11.0, 11.0), ink_on(col), 2.4);
        } else {
            c.stroke_round(d.inset(1.0), 8.0, col, 1.8);
        }
        c.note(row, Role::Toggle, &cal.name, self.st(&id).on(cal.visible), &id);
        self.hits.add(row.intersect(area), id);
        let end = rect(row.right() - 32.0, row.y + 3.0, BTN_SMALL_H, BTN_SMALL_H);
        let sign = cal.read_only() && !hot;
        let room = end.x - row.x - 38.0 + if hot || sign { 0.0 } else { 26.0 };
        c.secret(|c| c.text(&cal.name, rect(row.x + 38.0, row.y, room, row.h), Font::Body, if cal.visible { t.t1 } else { t.t3 }, Align::Left));
        if hot {
            let more = Id::CalMore(i);
            c.btn(end, &Btn::round(&icons::MORE, word(Word::More)), self.st(&more), &more);
        } else if sign {
            // a subscribed calendar: read-only, refreshing, or the reason it could not be
            let busy = self.refreshing.contains(&cal.id);
            let (ink, tip) = match &cal.error {
                Some(e) => (t.red, fill(tr("Could not download: {}"), &[e])),
                None if busy => (t.accent, tr("Downloading…").to_string()),
                None => (t.t3, tr("Read-only").to_string()),
            };
            c.icon(&LINK, end.centered(14.0, 14.0), ink);
            c.tip(end, &tip, &("sign", i));
        }
        self.hits.add(end.intersect(area), Id::CalMore(i));
    }

    /// What comes next, at the bottom of the sidebar (`r`: its place, from its bottom edge). Returns where it starts.
    fn paint_next(&mut self, c: &mut Canvas, r: Rect) -> f32 {
        let Some(o) = self.next_event() else { return r.y };
        let t = self.t.clone();
        let (title, when) = (self.store.event(&o).title.clone(), self.soon(&o));
        let card = rect(r.x, r.y - 54.0, r.w, 54.0);
        let id = Id::NextEvent;
        c.fill_round(card, 12.0, if self.hot(&id) { t.fill2 } else { t.fill });
        c.fill_round(rect(card.x + 10.0, card.y + 11.0, 3.0, 32.0), 1.5, color(&self.store.color(&o)));
        c.secret(|c| {
            c.text(&title, rect(card.x + 22.0, card.y + 8.0, card.w - 32.0, 20.0), Font::BodyBold, t.t1, Align::Left);
            c.text(&when, rect(card.x + 22.0, card.y + 27.0, card.w - 32.0, 18.0), Font::Small, t.t2, Align::Left);
        });
        c.note(card, Role::Button, &format!("{title}, {when}"), self.st(&id), &id);
        self.hits.add(card, id);
        card.y
    }

    /// The timed event running now, otherwise the next one of the week to come.
    pub fn next_event(&mut self) -> Option<Occ> {
        let now = self.now();
        let key = (now / 60, self.store.version);
        if self.next.0 != key {
            let mut list = self.store.occurrences(now, now + 7 * DAY);
            list.retain(|o| !o.all_day && o.end > now && o.end - o.start < DAY);
            // one that starts soon matters more than one that has been running for a while
            list.sort_by_key(|o| if o.start + 900 < now { (1, o.start) } else { (0, o.start) });
            let soon = list.iter().find(|o| o.start < now + 2 * 3600 && o.start + 900 >= now).or(list.iter().find(|o| o.start <= now)).or(list.first());
            self.next = (key, soon.cloned());
        }
        self.next.1.clone()
    }

    /// "In 40 min · 11:00", "Now · 11:00 – 11:45", "Today · 18:00", "Dec 24 · 16:00".
    fn soon(&self, o: &Occ) -> String {
        let z = self.zone();
        let (now, h24) = (self.now(), self.h24());
        let (a, b) = (z.to_wall(o.start), z.to_wall(o.end));
        let time = i18n::time(a.secs, h24);
        let mins = (o.start - now + 59) / 60;
        if o.start <= now {
            format!("{} · {time} – {}", tr("Now"), i18n::time(b.secs, h24))
        } else if mins < 120 {
            format!("{} · {time}", fill(tr("In {} min"), &[&mins.to_string()]))
        } else if a.date == self.today() {
            format!("{} · {time}", tr("Today"))
        } else {
            format!("{} {} · {time}", i18n::day_short(a.date.weekday()), i18n::short_date(a.date))
        }
    }

    /// The small month in the sidebar; returns where it ends.
    fn paint_mini(&mut self, c: &mut Canvas, r: Rect) -> f32 {
        let t = self.t.clone();
        let mut y = r.y;
        c.text(&i18n::month_year(self.mini), rect(r.x + 6.0, y, r.w - 64.0, 28.0), Font::BodyBold, t.t1, Align::Left);
        self.button(c, rect(r.right() - 56.0, y, BTN_SMALL_H, BTN_SMALL_H), &Btn::round(&icons::BACK, word(Word::Back)), Id::MiniPrev);
        self.button(c, rect(r.right() - 28.0, y, BTN_SMALL_H, BTN_SMALL_H), &Btn::round(&icons::FORWARD, word(Word::Forward)), Id::MiniNext);
        y += 30.0;
        let ws = self.set.week_start();
        let cw = r.w / 7.0;
        for k in 0..7 {
            let wd = (ws + k) % 7;
            c.text(&i18n::day_letter(wd), rect(r.x + k as f32 * cw, y, cw, 20.0), Font::Small, t.t3, Align::Center);
        }
        y += 22.0;
        const H: f32 = 26.0;
        let first = self.mini.week_start(ws);
        let today = self.today();
        let (va, vb) = self.range();
        let in_view = |d: Date| d >= va && d < vb && matches!(self.view, View::Week | View::Day) && !self.settings_open;
        for row in 0..6 {
            // the week shown in the view: one soft band
            let d0 = first.add_days(row * 7);
            let cols: Vec<i64> = (0..7).filter(|k| in_view(d0.add_days(*k))).collect();
            if let (Some(a), Some(b)) = (cols.first(), cols.last()) {
                let band = rect(r.x + *a as f32 * cw + 1.0, y + row as f32 * H + 1.0, (b - a + 1) as f32 * cw - 2.0, H - 2.0);
                c.fill_round(band, 12.0, t.accent.fade(0.16));
            }
            for col in 0..7 {
                let d = d0.add_days(col);
                let cell = rect(r.x + col as f32 * cw, y + row as f32 * H, cw, H);
                let dot = cell.centered(24.0, 24.0);
                let id = Id::Mini(d.days());
                if d == today {
                    c.fill_round(dot, 12.0, t.accent);
                } else if d == self.selected {
                    c.stroke_round(dot.inset(0.5), 11.5, t.accent, 1.5);
                } else if self.hot(&id) {
                    c.fill_round(dot, 12.0, t.fill);
                }
                let ink = if d == today {
                    ink_on(t.accent)
                } else if d.m != self.mini.m {
                    t.t4
                } else {
                    t.t1
                };
                c.text(&d.d.to_string(), cell, if d == today { Font::SmallBold } else { Font::Small }, ink, Align::Center);
                self.hits.add(cell, id);
            }
        }
        y + 6.0 * H
    }

    // ───────────────────────── floating ─────────────────────────

    /// "Wednesday, November 11 · 12:30 – 13:30".
    pub(super) fn when_text(&self, r: &OccRef) -> String {
        let z = self.zone();
        let h24 = self.h24();
        let a = z.to_wall(r.start);
        if r.all_day {
            let last = tz::date_at(&z, r.end - 1);
            if last == a.date {
                format!("{} · {}", i18n::long_date(a.date), tr("All day"))
            } else {
                format!("{} – {}", i18n::long_date(a.date), i18n::long_date(last))
            }
        } else {
            let b = z.to_wall(r.end);
            if b.date == a.date || (b.date == a.date.add_days(1) && b.secs == 0) {
                format!("{} · {} – {}", i18n::long_date(a.date), i18n::time(a.secs, h24), i18n::time(b.secs, h24))
            } else {
                format!("{} {} – {} {}", i18n::short_date(a.date), i18n::time(a.secs, h24), i18n::short_date(b.date), i18n::time(b.secs, h24))
            }
        }
    }

    fn paint_peek(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let Some(p) = self.peek.as_ref() else { return };
        let (r, mut at) = (p.occ.clone(), p.at);
        if at.w == 0.0 {
            // opened from elsewhere (the search): beside the event, now that it is drawn
            let i = self.occs.iter().position(|o| r.is(o));
            let shown = self.hits.rect_of(|h| matches!(h, Id::Occ(k) | Id::AgendaRow(k) if Some(*k) == i));
            at = shown.unwrap_or(rect(cx.w / 2.0, cx.h / 3.0, 1.0, 1.0));
        }
        let Some(ev) = self.store.events.get(r.cal).and_then(|l| l.get(r.ev)).cloned() else {
            self.peek = None;
            return;
        };
        let t = self.t.clone();
        let cal = self.store.cals[r.cal].clone();
        let col = color(ev.color.as_deref().unwrap_or(&cal.color));
        let w = 340.0;
        let inner = w - 40.0;
        let title_h = c.text_height(&ev.title, inner - 46.0, Font::Large).min(66.0);
        let master_rule = if ev.recurrence_id.is_some() {
            self.store.events[r.cal].iter().find(|e| e.uid == ev.uid && e.recurrence_id.is_none()).and_then(|m| m.rrule.clone())
        } else {
            ev.rrule.clone()
        };
        // (the hours under the date when they do not fit beside it)
        let mut when = self.when_text(&r);
        if c.text_width(&when, Font::Body) > inner - 26.0 {
            when = when.replacen(" · ", "\n", 1);
        }
        let mut lines: Vec<(&Icon, String)> = vec![(&CLOCK, when)];
        if let Some(rule) = &master_rule {
            lines.push((&REPEAT, editor::describe(rule, tz::date_at(&self.zone(), r.start))));
        }
        if !ev.location.is_empty() {
            lines.push((&PLACE, ev.location.clone()));
        }
        if !ev.alarms.is_empty() {
            lines.push((&BELL, ev.alarms.iter().map(|a| i18n::reminder(*a)).collect::<Vec<_>>().join(", ")));
        }
        // (a long line goes on a second one)
        let heights: Vec<f32> = lines.iter().map(|(_, s)| c.text_height(s, inner - 26.0, Font::Body).clamp(18.0, 40.0) + 8.0).collect();
        let notes_h = if ev.notes.is_empty() { 0.0 } else { c.text_height(&ev.notes, inner - 26.0, Font::Body).min(120.0) + 10.0 };
        let writable = !cal.read_only();
        let h = 20.0 + title_h + 12.0 + heights.iter().sum::<f32>() + 26.0 + notes_h + if writable { 20.0 + BTN_H + 16.0 } else { 14.0 };
        let mut x = if at.right() + 10.0 + w < cx.w - 10.0 { at.right() + 10.0 } else { at.x - 10.0 - w };
        if x < SIDEBAR_W {
            x = (at.x + at.w / 2.0 - w / 2.0).clamp(SIDEBAR_W + 8.0, (cx.w - w - 10.0).max(SIDEBAR_W + 8.0));
        }
        let y = at.y.clamp(TITLE_H + 8.0, (cx.h - h - 10.0).max(TITLE_H + 8.0));
        let card = c.sheet_at(rect(x.round(), y.round(), w, h), 1.0);
        self.hits.add(card, Id::Scroll);
        c.fill_round(rect(card.x + 23.0, card.y + 22.0, 4.0, title_h - 4.0), 2.0, col);
        c.clip(rect(card.x + 46.0, card.y + 19.0, inner - 46.0, title_h));
        c.text_block(&ev.title, rect(card.x + 46.0, card.y + 19.0, inner - 46.0, title_h), Font::Large, t.t1);
        c.unclip();
        self.button(c, rect(card.right() - 42.0, card.y + 14.0, BTN_SMALL_H, BTN_SMALL_H), &Btn::round(&icons::CLOSE, word(Word::Close)), Id::PeekClose);
        let mut yy = card.y + 20.0 + title_h + 12.0;
        for ((ic, text), lh) in lines.into_iter().zip(heights) {
            c.icon(ic, rect(card.x + 18.0, yy + 1.0, 16.0, 16.0), t.t3);
            c.clip(rect(card.x + 46.0, yy, inner - 26.0, lh - 4.0));
            c.text_block(&text, rect(card.x + 46.0, yy, inner - 26.0, lh), Font::Body, t.t1);
            c.unclip();
            yy += lh;
        }
        c.fill_round(rect(card.x + 21.0, yy + 4.0, 10.0, 10.0), 5.0, color(&cal.color));
        let cal_line = if cal.read_only() { format!("{} · {}", cal.name, tr("Read-only")) } else { cal.name.clone() };
        c.text(&cal_line, rect(card.x + 46.0, yy, inner - 26.0, 18.0), Font::Body, t.t2, Align::Left);
        yy += 26.0;
        if !ev.notes.is_empty() {
            c.icon(&NOTE, rect(card.x + 18.0, yy + 1.0, 16.0, 16.0), t.t3);
            c.clip(rect(card.x + 46.0, yy, inner - 26.0, notes_h - 4.0));
            c.text_block(&ev.notes, rect(card.x + 46.0, yy, inner - 26.0, notes_h), Font::Body, t.t2);
            c.unclip();
        }
        if writable {
            // what is rarely wanted on the left, as signs; the main one on the right
            let by = card.bottom() - 16.0 - BTN_H;
            self.button(c, rect(card.x + 12.0, by, BTN_H, BTN_H), &Btn::round(&icons::TRASH, tr("Delete")), Id::PeekDelete);
            let edit = Btn::new(tr("Edit")).icon(&icons::PENCIL).primary();
            let copy = Btn::new(tr("Duplicate")).icon(&icons::COPY);
            let (ew, dw) = (c.btn_w(&edit), c.btn_w(&copy));
            self.button(c, rect(card.right() - 16.0 - ew, by, ew, BTN_H), &edit, Id::PeekEdit);
            self.button(c, rect(card.right() - 16.0 - ew - 8.0 - dw, by, dw, BTN_H), &copy, Id::PeekCopy);
        }
    }

    fn paint_menu(&mut self, c: &mut Canvas, cx: &PaintCx, modal: bool) {
        let Some(menu) = self.menu.as_ref() else { return };
        if modal {
            self.hits.add(rect(0.0, 0.0, cx.w, cx.h), Id::Scrim);
        }
        let items: Vec<MenuItem> = menu
            .items
            .iter()
            .enumerate()
            .map(|(k, (label, act))| MenuItem { icon: act.icon(), ticked: menu.checked.contains(&k), danger: act.danger(), ..MenuItem::new(label) })
            .collect();
        let ids: Vec<Id> = (0..items.len()).map(Id::MenuItem).collect();
        for (r, id) in c.menu(menu.at, (cx.w, cx.h), &items, menu.hi, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    /// The colors of an event or a calendar, on one line from `x`: (color, name, id, chosen).
    pub(super) fn swatches(&mut self, c: &mut Canvas, x: f32, y: f32, list: &[(Color, Id, bool)]) {
        let t = self.t.clone();
        for (k, (col, id, on)) in list.iter().enumerate() {
            let r = rect(x + k as f32 * 34.0, y, 24.0, 24.0);
            c.fill_round(r, 12.0, *col);
            if *on {
                c.icon_stroke(&icons::CHECK, r.centered(13.0, 13.0), ink_on(*col), 2.4);
                c.stroke_round(r.inset(-3.0), 15.0, t.t1, 1.8);
            } else if self.hot(id) {
                c.stroke_round(r.inset(-3.0), 15.0, t.t3, 1.5);
            }
            c.note(r, Role::Toggle, &format!("{} {}", tr("Color"), k + 1), self.st(id).on(*on), id);
            self.hits.add(r.inset(-4.0), id.clone());
        }
    }

    fn paint_dialog(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let Some(d) = self.dialog.as_ref() else { return };
        let t = self.t.clone();
        let (kind, text, error) = (d.kind, d.text.clone(), d.error.clone());
        let (title, desc, ok) = match kind {
            DlgKind::NewCalendar => (tr("New calendar"), None, tr("Add")),
            DlgKind::Subscribe => (
                tr("Subscribe to a calendar"),
                Some(tr("Paste the address of a calendar (.ics or webcal://): school, sports, public holidays… It stays read-only and refreshes every hour.")),
                tr("Subscribe"),
            ),
            DlgKind::Rename(_) => (tr("Calendar"), None, tr("Save")),
        };
        let w = 480.0f32.min(cx.w - 40.0);
        let desc_h = desc.map(|s| c.text_height(s, w - 48.0, Font::Body) + 14.0).unwrap_or(0.0);
        let colors_h = if matches!(kind, DlgKind::Rename(_)) { 44.0 } else { 0.0 };
        let h = 24.0 + 40.0 + desc_h + FIELD_H + colors_h + if error.is_some() { 26.0 } else { 0.0 } + 22.0 + BTN_H + 24.0;
        let card = self.sheet(c, cx, w, h);
        let x = card.x + 24.0;
        let mut y = card.y + 22.0;
        c.text(title, rect(x, y, w - 48.0, 26.0), Font::Large, t.t1, Align::Left);
        y += 40.0;
        if let Some(s) = desc {
            c.text_block(s, rect(x, y, w - 48.0, desc_h), Font::Body, t.t2);
            y += desc_h;
        }
        let ph = if kind == DlgKind::Subscribe { "https://… .ics" } else { tr("Calendar name") };
        self.field_box(c, rect(x, y, w - 48.0, FIELD_H), Field::Dialog, &text, ph, Font::Body);
        y += FIELD_H + 16.0;
        if let DlgKind::Rename(i) = kind {
            let cur = self.store.cals.get(i).map(|c| c.color.clone()).unwrap_or_default();
            let list: Vec<(Color, Id, bool)> = PALETTE.iter().enumerate().map(|(k, p)| (color(p), Id::MenuColor(k), *p == cur)).collect();
            self.swatches(c, x + 3.0, y, &list);
        }
        if let Some(e) = error {
            c.text(&e, rect(x, y - 8.0, w - 48.0, 18.0), Font::Small, readable(t.red, sheet_color(&t)), Align::Left);
        }
        self.foot(c, card, vec![(Btn::new(tr("Cancel")), Id::DlgCancel), (Btn::new(ok).primary(), Id::DlgOk)]);
    }

    fn paint_scope(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let Some(s) = self.scope.as_ref() else { return };
        let t = self.t.clone();
        let delete = s.delete;
        let text = if delete { tr("Which events of the series should be deleted?") } else { tr("Which events of the series should change?") };
        let tone = if delete { Tone::Danger } else { Tone::Accent };
        let buttons = vec![
            (Btn::new(tr("Cancel")).tone(Tone::Ghost), Id::ScopeCancel),
            (Btn::new(tr("All events")), Id::ScopeAll),
            (Btn::new(tr("This and following")), Id::ScopeNext),
            (Btn::new(tr("This event")).tone(tone), Id::ScopeThis),
        ];
        // as wide as its buttons ask in this language
        let want: f32 = buttons.iter().map(|(b, _)| c.btn_w(b).max(92.0)).sum::<f32>() + 30.0 + 48.0;
        let w = want.max(440.0).min(cx.w - 40.0);
        let th = c.text_height(text, w - 48.0, Font::Body);
        let card = self.sheet(c, cx, w, 24.0 + 36.0 + th + 24.0 + BTN_H + 24.0);
        c.text(tr("Repeating event"), rect(card.x + 24.0, card.y + 20.0, w - 48.0, 28.0), Font::Large, t.t1, Align::Left);
        c.text_block(text, rect(card.x + 24.0, card.y + 58.0, w - 48.0, th), Font::Body, t.t2);
        self.foot(c, card, buttons);
    }

    fn paint_confirm(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let Some(k) = self.confirm.as_ref() else { return };
        let t = self.t.clone();
        let text = k.text.clone();
        let label = match k.act {
            ConfirmAct::RemoveCalendar(i) if self.store.cals.get(i).is_some_and(|c| c.read_only()) => tr("Remove"),
            ConfirmAct::RemoveCalendar(_) => tr("Delete"),
            ConfirmAct::QuitUnsaved => tr("Quit"),
        };
        // the calendar's name, then the question
        let (name, question) = text.split_once('\n').unwrap_or(("", &text));
        let w = 440.0f32.min(cx.w - 40.0);
        let th = c.text_height(question, w - 48.0, Font::Body);
        let card = self.sheet(c, cx, w, 24.0 + 36.0 + th + 24.0 + BTN_H + 24.0);
        c.text(name, rect(card.x + 24.0, card.y + 20.0, w - 48.0, 28.0), Font::Large, t.t1, Align::Left);
        c.text_block(question, rect(card.x + 24.0, card.y + 58.0, w - 48.0, th), Font::Body, t.t2);
        self.foot(c, card, vec![(Btn::new(tr("Cancel")), Id::ConfirmCancel), (Btn::new(label).tone(Tone::Danger), Id::ConfirmOk)]);
    }

    fn paint_toast(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let Some(toast) = self.toast.as_ref() else {
            // stays until it is no longer true
            if self.trouble.get() && self.confirm.is_none() {
                c.toast(cx.w, cx.h, None, tr("Not saved: the disk is full, or the file is held by another program. Trying again…"), &"trouble");
            }
            return;
        };
        if toast.undo && self.undo.is_some() {
            let (_, act) = c.toast_act(cx.w, cx.h, None, &toast.text, tr("Undo"), self.st(&Id::Undo), &"toast", &Id::Undo);
            self.hits.add(act, Id::Undo);
        } else {
            c.toast(cx.w, cx.h, None, &toast.text, &"toast");
        }
    }

    /// Reminders shown in the window (bottom right).
    fn paint_alerts(&mut self, c: &mut Canvas, cx: &PaintCx) {
        if self.alerts.is_empty() {
            return;
        }
        let t = self.t.clone();
        // as wide as its buttons need in this language
        let dismiss = Btn::new(tr("Dismiss")).primary();
        let dw = c.btn_w(&dismiss);
        let later: f32 = popup::SNOOZES.iter().map(|(_, words)| c.btn_w(&Btn::new(words).tone(Tone::Ghost))).sum();
        let w = (52.0 + later + 4.0 + dw + 16.0).max(340.0);
        let n = self.alerts.len().min(4) as f32;
        let mut y = cx.h - 16.0 - n * 124.0 + 12.0;
        let now = self.now();
        let h24 = self.h24();
        for (i, d) in self.alerts.clone().iter().enumerate().take(4) {
            let card = c.sheet_at(rect(cx.w - w - 16.0, y, w, 112.0), 1.0);
            self.hits.add(card, Id::AlertOpen(i));
            c.note(card, Role::Item, &d.title, self.st(&Id::AlertOpen(i)), &Id::AlertOpen(i));
            c.fill_round(rect(card.x + 16.0, card.y + 17.0, 4.0, 40.0), 2.0, color(&d.color));
            c.icon(&BELL, rect(card.right() - 34.0, card.y + 18.0, 16.0, 16.0), readable(t.accent, sheet_color(&t)));
            c.text(&d.title, rect(card.x + 30.0, card.y + 14.0, w - 74.0, 22.0), Font::Title, t.t1, Align::Left);
            let mut sub = popup::when(d, now, h24);
            if !d.location.is_empty() {
                sub = format!("{sub} · {}", d.location);
            }
            c.text(&sub, rect(card.x + 30.0, card.y + 38.0, w - 50.0, 20.0), Font::Body, t.t2, Align::Left);
            let by = card.bottom() - 14.0 - BTN_H;
            self.button(c, rect(card.right() - 16.0 - dw, by, dw, BTN_H), &dismiss, Id::AlertDismiss(i));
            c.icon(&CLOCK, rect(card.x + 30.0, by + 7.0, 16.0, 16.0), t.t3);
            let mut x = card.x + 52.0;
            for (mins, words) in popup::SNOOZES {
                let name = fill(tr("Snooze {}"), &[words]);
                let b = Btn::new(words).tone(Tone::Ghost).named(&name);
                let w = c.btn_w(&b);
                self.button(c, rect(x, by, w, BTN_H), &b, Id::AlertSnooze(i, mins));
                x += w;
            }
            y += 124.0;
        }
    }

    /// While dragging a new event: its outline.
    pub(super) fn drag_range(&self) -> Option<(i64, i64)> {
        match self.drag {
            Drag::Create { a, b } if a != b => Some(if a < b { (a, b) } else { (b, a) }),
            _ => None,
        }
    }

    /// Days covered while creating or moving in the month grid.
    pub(super) fn drag_days(&self) -> Option<(Date, Date)> {
        match &self.drag {
            Drag::CreateDays { a, b } if a != b => Some((Date::from_days(*a.min(b)), Date::from_days(*a.max(b)))),
            Drag::MoveDays { occ, day, .. } => {
                let o = self.occs.get(*occ)?;
                let z = self.zone();
                let len = tz::date_at(&z, (o.end - 1).max(o.start)).days() - tz::date_at(&z, o.start).days();
                Some((Date::from_days(*day), Date::from_days(*day + len)))
            }
            _ => None,
        }
    }
}
