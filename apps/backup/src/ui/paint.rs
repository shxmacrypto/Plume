//! Drawing: the frame, the plans, the editor of a plan, the settings, the dialogs, with the shared controls of
//! plume-ui (`parts`). Every clickable element is registered in `hits` with its `Id` as it is drawn. The restore page
//! is in `restore_view`.

use super::{
    App, Field, Id, MenuKind, State, View, ZONES, Zone, lang_choices, lang_index, percent,
    status::{self, Facts},
};
use crate::{
    engine::{self, Fail, Mode, Phase, Plan, Schedule},
    i18n::{self, fill, tr},
    sys::{self, Place},
};
use plume_ui::{
    Align, Btn, Canvas, Color, EditStyle, Font, PaintCx, Rect, Role, St, Tone,
    icons::{self, Icon, Part::P},
    parts::{self, MenuItem, PAGE_PAD, Word, word},
    pt, rect,
};
use std::sync::atomic::Ordering;
use windows::{
    Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeMedianCut,
        WICDecodeMetadataCacheOnLoad,
    },
    core::Interface,
};

const LOGO: &[u8] = include_bytes!("../../../../assets/brand/plume-backup-256.png");
/// Inside a card.
pub const PAD: f32 = 18.0;
/// A row of a settings card.
pub const ROW: f32 = 60.0;
/// The widest a page gets.
const WIDE: f32 = 920.0;

/// A box with an arrow going up into it: backing up.
pub const I_BACKUP: Icon =
    Icon { name: "bk_backup", vb: 16.0, parts: &[P("M8 10V2.8M5.2 5.6 8 2.8l2.8 2.8"), P("M2.5 9v3.2a1.3 1.3 0 0 0 1.3 1.3h8.4a1.3 1.3 0 0 0 1.3-1.3V9")] };
/// A clock going backwards: restoring.
pub const I_HISTORY: Icon = Icon { name: "bk_history", vb: 16.0, parts: &[P("M2.8 8a5.2 5.2 0 1 0 1.6-3.8"), P("M2.6 2.6v2.8h2.8"), P("M8 5.2V8l2 1.3")] };
const I_STOP: Icon = Icon { name: "bk_stop", vb: 16.0, parts: &[P("M4.5 4.5h7v7h-7z")] };
const I_MINUS: Icon = Icon { name: "bk_minus", vb: 16.0, parts: &[P("M3.5 8h9")] };
const I_WARN: Icon = Icon { name: "bk_warn", vb: 16.0, parts: &[P("M8 2.4 14.2 13H1.8z"), P("M8 6.4v3.2M8 11.4v.1")] };
const I_PAUSE: Icon = Icon { name: "bk_pause", vb: 16.0, parts: &[P("M5.5 3.5v9M10.5 3.5v9")] };

/// `text` cut in its middle ("C:\Users\…\Documents\report.txt") until it fits `w`: the end of a path stays seen.
pub fn fit_middle(c: &mut Canvas, text: &str, font: Font, w: f32) -> String {
    if c.text_width(text, font) <= w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut head, mut tail) = (chars.len() / 3, chars.len() - chars.len() / 3);
    loop {
        let s: String = chars[..head].iter().chain(['…'].iter()).chain(chars[tail..].iter()).collect();
        if c.text_width(&s, font) <= w || (head == 0 && tail == chars.len()) {
            return s;
        }
        // the start goes first: the end names the file
        if head > 0 {
            head -= 1;
        } else {
            tail += 1;
        }
    }
}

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

pub fn schedule_text(p: &Plan) -> String {
    match p.schedule {
        Schedule::Manual => tr("Only when you ask").into(),
        Schedule::Hourly => tr("Every hour").into(),
        Schedule::Daily => fill(tr("Every day from {}"), &[&format!("{:02}:00", p.hour)]),
        Schedule::Plug => tr("When the drive is plugged in").into(),
    }
}

pub fn mode_text(p: &Plan) -> String {
    match p.mode {
        Mode::Mirror => tr("Mirror").into(),
        Mode::Versions => {
            let mut s =
                if p.keep_versions == 0 { tr("Versions: all kept").to_string() } else { fill(tr("Versions: {} kept"), &[&p.keep_versions.to_string()]) };
            if p.keep_days > 0 {
                s.push_str(&fill(tr(", {} days at most"), &[&p.keep_days.to_string()]));
            }
            s
        }
    }
}

fn days_text(d: u32, zero: &'static str) -> String {
    if d == 0 { tr(zero).into() } else { fill(tr("{} days"), &[&d.to_string()]) }
}

fn place_icon(p: &Plan) -> &'static Icon {
    match sys::place(&p.dest) {
        Place::Removable => &icons::DRIVE,
        Place::Network => &icons::SERVER,
        _ => &icons::FOLDER,
    }
}

impl App {
    /// Registers a clickable rectangle (only its visible part, inside a scrolled list).
    pub(super) fn hit(&mut self, r: Rect, id: Id) {
        let r = match self.clip {
            Some(cl) => r.intersect(&cl),
            None => r,
        };
        if !r.is_empty() {
            self.hits.add(r, id);
        }
    }

    /// How a control is now, for the kit.
    pub(super) fn st(&self, id: Id) -> St {
        // a stop already asked for: the button is grey until the copy under way lets go
        let asked = |i: usize| self.store.plans.get(i).is_some_and(|p| self.running.as_ref().is_some_and(|r| r.id == p.id && r.stop.load(Ordering::Relaxed)));
        St::of(&id, self.hover.as_ref(), self.pressed.as_ref()).off(matches!(id, Id::Stop(i) if asked(i)))
    }

    pub(super) fn button(&mut self, c: &mut Canvas, r: Rect, b: &Btn, id: Id) {
        self.button_st(c, r, b, self.st(id), id);
    }

    pub(super) fn button_st(&mut self, c: &mut Canvas, r: Rect, b: &Btn, st: St, id: Id) {
        c.btn(r, b, st, &id);
        if !st.off {
            self.hit(r, id);
        }
    }

    /// Buttons set from the right edge `right`, the first given at the edge. Returns the x where they start.
    pub(super) fn buttons_left(&mut self, c: &mut Canvas, right: f32, y: f32, list: &[(Btn, Id)]) -> f32 {
        let mut x = right;
        for (b, id) in list {
            let w = c.btn_w(b);
            x -= w;
            self.button(c, rect(x, y, w, parts::BTN_H), b, *id);
            x -= 8.0;
        }
        x + 8.0
    }

    pub(super) fn choices(&mut self, c: &mut Canvas, r: Rect, labels: &[&str], chosen: usize, ids: &[Id]) {
        let hot = ids.iter().position(|i| self.hover == Some(*i));
        for (q, id) in c.choices(r, labels, chosen, hot, ids).into_iter().zip(ids) {
            self.hit(q, *id);
        }
    }

    pub(super) fn begin_zone(&mut self, c: &mut Canvas, z: Zone, area: Rect) -> f32 {
        self.areas[z as usize] = area;
        self.clip = Some(area);
        c.clip(area);
        area.y - self.scroll[z as usize]
    }

    /// `end`: where the content stopped (in scrolled coordinates).
    pub(super) fn end_zone(&mut self, c: &mut Canvas, z: Zone, end: f32) {
        let k = z as usize;
        let area = self.areas[k];
        let content = end + self.scroll[k] - area.y;
        self.scroll_max[k] = (content - area.h).max(0.0);
        self.scroll[k] = self.scroll[k].min(self.scroll_max[k]);
        c.unclip();
        self.clip = None;
        let id = Id::Bar(z);
        let mut st = self.st(id);
        st.down |= self.drag_bar.is_some_and(|d| d.0 == z);
        if let Some(strip) = c.scroll_bar(area, content, self.scroll[k], st, &id) {
            self.hits.add(strip, id);
        }
    }

    /// Row `i` of a settings card with a switch.
    pub(super) fn switch_row(&mut self, c: &mut Canvas, card: Rect, (i, row): (usize, f32), (title, sub): (&str, &str), on: bool, id: Id) {
        let r = c.setting(card, i, row, title, sub, parts::TOGGLE_W);
        c.toggle(r, title, self.st(id).on(on), &id);
        // (the whole row answers)
        self.hit(rect(card.x, card.y + i as f32 * row, card.w, row), id);
    }

    /// "Title ........ [−] value [+]" at row `i` of a card.
    fn stepper_row(&mut self, c: &mut Canvas, at: Rect, title: &str, value: &str, (down, up): (Id, Id)) {
        let t = self.theme.clone();
        let y = at.y + (at.h - parts::BTN_H) / 2.0;
        let bx = at.right() - PAD - parts::BTN_H;
        let vw = 110.0;
        c.text(title, rect(at.x + PAD, at.y, bx - vw - 60.0 - at.x - PAD, at.h), Font::Body, t.t1, Align::Left);
        let less = fill(tr("{}: less"), &[title]);
        let more = fill(tr("{}: more"), &[title]);
        self.button(c, rect(bx - vw - 8.0 - parts::BTN_H, y, parts::BTN_H, parts::BTN_H), &Btn::round(&I_MINUS, &less).tone(Tone::Plain), down);
        c.text(value, rect(bx - vw - 4.0, at.y, vw, at.h), Font::BodyBold, t.t1, Align::Center);
        self.button(c, rect(bx, y, parts::BTN_H, parts::BTN_H), &Btn::round(&icons::PLUS, &more).tone(Tone::Plain), up);
    }

    /// A text field; the real edit box opens on it when it is clicked. `on`: the opaque colour under it.
    pub(super) fn field(&mut self, c: &mut Canvas, r: Rect, f: Field, placeholder: &str, on: Color) {
        let t = self.theme.clone();
        let editing = self.field == Some(f);
        let id = Id::Field(f);
        c.field(r, placeholder, editing, self.st(id), &id);
        self.hit(r, id);
        let left = if f == Field::Find { 34.0 } else { 14.0 };
        let right = if f == Field::Find { 32.0 } else { 14.0 };
        let inner = rect(r.x + left, r.y + 6.0, r.w - left - right, r.h - 12.0);
        if f == Field::Find {
            c.icon(&icons::SEARCH, rect(r.x + 12.0, r.y + (r.h - 14.0) / 2.0, 14.0, 14.0), t.t3);
        }
        if editing {
            if self.edit_pending {
                self.edit_pending = false;
                let text = self.field_text(f);
                let select = Some((0, text.encode_utf16().count()));
                let bg = t.fill.over(on);
                let st = EditStyle { fg: t.t1, bg, size: 13.0, select, placeholder: placeholder.to_string(), password: f.secret(), multiline: false };
                self.win.edit_show(inner, &text, &st);
                self.win.edit_focus();
            } else {
                self.win.edit_place(inner);
            }
        } else {
            let mut text = self.field_text(f);
            if f.secret() {
                text = "\u{25CF}".repeat(text.chars().count());
            }
            let (words, ink) = if text.is_empty() { (placeholder, t.t3) } else { (text.as_str(), t.t1) };
            c.text(words, inner, Font::Body, ink, Align::Left);
        }
    }

    // ───────────────────────── frame ─────────────────────────

    pub(super) fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let t = self.theme.clone();
        c.skin(&t);
        self.hits.clear();
        self.clip = None;
        self.areas = [Rect::default(); ZONES];
        c.clear(t.bg);
        let x0 = parts::SIDEBAR_W + PAGE_PAD;
        let cw = (cx.w - x0 - PAGE_PAD).max(320.0);
        self.paint_side(c, cx);
        match self.view {
            View::Plans => self.paint_plans(c, cx, x0, cw.min(WIDE)),
            View::Edit => self.paint_edit(c, cx, x0, cw.min(WIDE)),
            // (two lists side by side: the whole width serves)
            View::Restore => self.paint_restore(c, cx, x0, cw),
            View::Settings => self.paint_settings(c, cx, x0, cw.min(WIDE)),
        }
        let ids = [Id::Min, Id::Max, Id::Close];
        let hot = ids.iter().position(|i| self.hover == Some(*i) || self.pressed == Some(*i));
        for (r, id) in c.window_buttons(cx.w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
        self.paint_menu(c, cx);
        if self.errors_open() {
            self.paint_errors(c, cx);
        }
        if self.recovery.is_some() {
            self.paint_recovery(c, cx);
        }
        if self.confirm_delete {
            let name = self.draft.as_ref().map(|d| d.plan.name.clone()).unwrap_or_default();
            let sub = tr("The plan goes away. Its backups stay on the destination, where you can still open them.");
            self.paint_confirm(c, cx, &fill(tr("Delete the plan “{}”?"), &[&name]), sub, tr("Delete"), (Id::DeleteNo, Id::DeleteYes));
        }
        if self.confirm_room.is_some() {
            let kept = engine::KEPT.to_string();
            let sub = fill(
                tr("They go one at a time, until the backup fits. The last {} always stay. The plan does the same the next time its destination is full."),
                &[&kept],
            );
            self.paint_confirm(c, cx, tr("Remove the oldest versions?"), &sub, tr("Remove"), (Id::RoomNo, Id::RoomYes));
        }
        if let Some((text, _)) = self.toast.clone() {
            self.paint_toast(c, cx, &text);
        }
    }

    fn paint_side(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let t = self.theme.clone();
        c.sidebar(cx.h);
        let wic = self.gfx.wic.clone();
        c.app_name(18.0, parts::SIDEBAR_W - 30.0, "Plume Backup", cx.active, 1, || png(&wic, LOGO));
        let row = |y: f32| rect(10.0, y, parts::SIDEBAR_W - 20.0, parts::NAV_H);
        let mut y = parts::TITLE_H + 14.0;
        for (v, ic, label) in [(View::Plans, &I_BACKUP, tr("Backups")), (View::Restore, &I_HISTORY, tr("Restore"))] {
            let on = self.view == v || (v == View::Plans && self.view == View::Edit);
            let id = Id::Nav(v);
            c.nav(row(y), ic, label, "", self.st(id).on(on), &id);
            self.hit(row(y), id);
            y += parts::NAV_H + 4.0;
        }
        let id = Id::Nav(View::Settings);
        let r = row(cx.h - parts::NAV_H - 14.0);
        c.nav(r, &icons::GEAR, tr("Settings"), "", self.st(id).on(self.view == View::Settings), &id);
        self.hit(r, id);
        // the backup in progress, from wherever one is (its card shows it on the plans' page)
        if let Some(run) = self.running.as_ref().filter(|_| self.view != View::Plans) {
            let name = self.store.plan(run.id).map(|p| p.name.clone()).unwrap_or_default();
            let pc = percent(&run.prog);
            let r = rect(22.0, cx.h - parts::NAV_H - 14.0 - 74.0, parts::SIDEBAR_W - 44.0, 60.0);
            c.hline(r.x, r.y - 10.0, r.w, t.sep);
            c.text(&fill(tr("Backing up {}"), &[&name]), rect(r.x, r.y, r.w - 44.0, 20.0), Font::Small, t.t2, Align::Left);
            c.text(&format!("{pc} %"), rect(r.right() - 40.0, r.y, 40.0, 20.0), Font::SmallBold, t.t1, Align::Right);
            c.progress(rect(r.x, r.y + 28.0, r.w, 6.0), pc as f32 / 100.0, &"side");
        }
    }

    /// The accent for text and small icons: it can be read on the page in both themes.
    pub(super) fn accent_ink(&self) -> Color {
        parts::readable(self.theme.accent, if self.theme.dark { Color::hex(0x242426) } else { Color::hex(0xffffff) })
    }

    // ───────────────────────── plans ─────────────────────────

    fn paint_plans(&mut self, c: &mut Canvas, cx: &PaintCx, x0: f32, cw: f32) {
        let now = engine::now();
        let states: Vec<State> = (0..self.store.plans.len()).map(|i| self.plan_state(i, now)).collect();
        let sub = if states.is_empty() {
            ""
        } else if states.iter().any(State::troubled) {
            tr("Something needs your attention.")
        } else if states.iter().any(|s| matches!(s, State::Running)) {
            tr("A backup is in progress.")
        } else if states.iter().all(|s| matches!(s, State::Never)) {
            tr("Nothing has been backed up yet.")
        } else {
            tr("Your folders are backed up.")
        };
        let label = Btn::new(tr("New plan")).icon(&icons::PLUS);
        let bw = c.btn_w(&label);
        let top = c.page_title(x0, parts::TITLE_H, cw - bw - 20.0, tr("Backups"), sub);
        if states.is_empty() {
            let area = rect(x0, top, cw, (cx.h - top) * 0.8);
            let words = tr("Your folders, copied automatically to a drive, another folder or a PC on your network.");
            let y = c.empty(area, &I_BACKUP, tr("No backup plan yet"), words);
            let b = Btn::new(tr("Create a plan")).primary();
            let w = c.btn_w(&b);
            self.button(c, rect(x0 + (cw - w) / 2.0, y, w, parts::BTN_H), &b, Id::NewPlan);
            return;
        }
        self.button(c, rect(x0 + cw - bw, parts::TITLE_H + 4.0, bw, parts::BTN_H), &label, Id::NewPlan);
        let area = rect(x0 - 8.0, top, cw + 24.0, cx.h - top);
        let mut y = self.begin_zone(c, Zone::Plans, area);
        for (i, st) in states.iter().enumerate() {
            y += self.paint_plan(c, i, st, rect(x0, y, cw, 0.0), now) + 14.0;
        }
        if states.len() == 1 {
            y = self.paint_recent(c, x0, y + 10.0, cw);
        }
        self.end_zone(c, Zone::Plans, y + 14.0);
    }

    /// Under a plan that is alone: its last backups, each one a click away from its files.
    fn paint_recent(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let t = self.theme.clone();
        let recent = self.store.plans.first().and_then(|p| self.info.get(&p.id)).map(|i| i.recent.clone()).unwrap_or_default();
        if recent.len() < 2 {
            return y;
        }
        let row = 44.0;
        let y = c.group_title(x, y, w, tr("Recent backups"));
        let n = recent.len().min(super::RECENT);
        let card = c.rows_card(x, y, w, n, row);
        for (k, s) in recent.iter().take(n).enumerate() {
            let r = rect(card.x + 6.0, card.y + k as f32 * row + 3.0, card.w - 12.0, row - 6.0);
            let id = Id::Recent(k);
            let title = self.snap_title(s);
            c.row(r, &title, self.st(id), &id);
            let oldest = !recent[k + 1..].iter().any(|o| o.kind == engine::Kind::Version);
            let warn = s.kind == engine::Kind::Deleted;
            c.icon(if warn { &icons::TRASH } else { &I_HISTORY }, rect(r.x + 14.0, r.y + (r.h - 16.0) / 2.0, 16.0, 16.0), t.t2);
            c.text(&title, rect(r.x + 42.0, r.y, 200.0, r.h), Font::BodyBold, t.t1, Align::Left);
            c.text(&super::restore_view::snap_words(s, oldest), rect(r.x + 250.0, r.y, r.w - 290.0, r.h), Font::Body, t.t2, Align::Left);
            c.icon(&icons::CHEVRON_RIGHT, rect(r.right() - 24.0, r.y + (r.h - 12.0) / 2.0, 12.0, 12.0), t.t3);
            self.hit(r, id);
        }
        card.bottom() + 6.0
    }

    /// One plan: its name and state, its folders, what to do; the problem and its remedy if there is one; then four
    /// facts, or the backup in progress. Returns its height.
    fn paint_plan(&mut self, c: &mut Canvas, i: usize, state: &State, at: Rect, now: u64) -> f32 {
        let t = self.theme.clone();
        let plan = self.store.plans[i].clone();
        let st = self.store.state(plan.id);
        let (x, w) = (at.x + PAD, at.w - 2.0 * PAD);
        // the problem in words
        let trouble = state.words();
        let mut help: Vec<(Btn, Id)> = Vec::new();
        match state {
            State::Skipped(_) => help.push((Btn::new(tr("See them")), Id::Errors(i))),
            State::Cloud(_) => {
                help.push((Btn::new(tr("Download and back up")), Id::CloudYes(i)));
                help.push((Btn::new(tr("Leave them out")), Id::CloudNo(i)));
            }
            State::Failed(f) => {
                if *f == Fail::Locked {
                    help.push((Btn::new(tr("Type the password")), Id::Open(i)));
                } else if !matches!(f, Fail::DestMissing | Fail::Io(_) | Fail::OtherPc) {
                    help.push((Btn::new(tr("Edit the plan")), Id::Fix(i)));
                }
                // (the buttons go from right to left: the remedy comes first)
                let held = self.info.get(&plan.id).map_or(0, |i| i.held.versions);
                if *f == Fail::DestFull && plan.mode == Mode::Versions && !plan.make_room && held > engine::KEPT as u64 {
                    help.push((Btn::new(tr("Remove the oldest versions")), Id::Room(i)));
                } else {
                    help.push((Btn::new(tr("Try again")), Id::Retry(i)));
                }
            }
            State::Away => help.push((Btn::new(tr("Try again")), Id::Retry(i))),
            _ => {}
        }
        let help_w: f32 = help.iter().map(|(b, _)| c.btn_w(b) + 8.0).sum();
        let words_w = w - 28.0 - 30.0 - help_w - 8.0;
        let th = trouble.as_ref().map_or(0.0, |s| (c.text_height(s, words_w, Font::Body) + 22.0).max(48.0));
        let head = PAD + 44.0 + 14.0;
        let body = 74.0;
        let h = head + if th > 0.0 { th + 14.0 } else { 0.0 } + body + PAD - 4.0;
        let card = rect(at.x, at.y, at.w, h);
        if let Some(cl) = self.clip
            && (card.bottom() < cl.y || card.y > cl.bottom())
        {
            return h;
        }
        c.card(card);

        // ── who it is
        let col = match state {
            State::Running | State::Fresh => t.accent,
            State::Failed(_) => t.red,
            State::Changed | State::Skipped(_) | State::Cloud(_) | State::Away | State::Old(_) => t.orange,
            _ => t.t3,
        };
        let disc = rect(x, card.y + PAD, 44.0, 44.0);
        c.fill_round(disc, 22.0, col.fade(0.16));
        let ic = match state {
            State::Running => &I_BACKUP,
            State::Fresh => &icons::CHECK,
            State::Paused => &I_PAUSE,
            s if s.troubled() => &I_WARN,
            _ => place_icon(&plan),
        };
        let ink = if col == t.t3 { t.t2 } else { parts::readable(col, if t.dark { Color::hex(0x26282a) } else { Color::hex(0xf0f2f2) }) };
        c.icon(ic, disc.centered(20.0, 20.0), ink);

        // ── what to do: back up now (or stop), then the rest
        let restore = Btn::new(tr("Restore"));
        let main = if matches!(state, State::Running | State::Queued) {
            (Btn::new(tr("Stop")).icon(&I_STOP), Id::Stop(i))
        } else {
            (Btn::new(tr("Back up now")).primary(), Id::Run(i))
        };
        let by = disc.y + (disc.h - parts::BTN_H) / 2.0;
        let edit = rect(x + w - parts::BTN_H, by, parts::BTN_H, parts::BTN_H);
        let bx = self.buttons_left(c, edit.x - 8.0, by, &[main, (restore, Id::Open(i))]);
        self.button(c, edit, &Btn::round(&icons::PENCIL, tr("Edit the plan")), Id::Edit(i));

        // ── its name, its state, from where to where
        let tx = disc.right() + 14.0;
        let tw = bx - tx - 14.0;
        let label = state.label();
        let bw = c.text_width(&label, Font::SmallBold).ceil() + 16.0;
        let nw = c.text_width(&plan.name, Font::Title).min(tw - bw - 10.0);
        c.text(&plan.name, rect(tx, disc.y, nw + 2.0, 24.0), Font::Title, t.t1, Align::Left);
        c.badge(tx + nw + 10.0, disc.y + 12.0, &label, if col == t.t3 { t.t2 } else { col });
        let names: Vec<String> =
            plan.sources.iter().map(|s| s.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| s.display().to_string())).collect();
        let (from, to) = (names.join(", "), plan.dest.display().to_string());
        let fw = c.text_width(&from, Font::Body).min(tw * 0.55);
        let ly = disc.y + 24.0;
        c.text(&from, rect(tx, ly, fw + 2.0, 20.0), Font::Body, t.t2, Align::Left);
        c.icon(&icons::FORWARD, rect(tx + fw + 8.0, ly + 5.0, 10.0, 10.0), t.t3);
        let room = tw - fw - 26.0;
        let shown = fit_middle(c, &to, Font::Body, room);
        c.text(&shown, rect(tx + fw + 26.0, ly, room, 20.0), Font::Body, t.t2, Align::Left);
        if shown != to {
            c.tip(rect(tx + fw + 26.0, ly, room, 20.0), &to, &("dest", plan.id));
        }

        // ── the problem and its remedy
        let mut y = card.y + head;
        if let Some(words) = &trouble {
            let r = rect(x, y, w, th);
            c.fill_round(r, 12.0, col.fade(if t.dark { 0.13 } else { 0.1 }));
            c.icon(&I_WARN, rect(r.x + 14.0, r.y + (th - 16.0) / 2.0, 16.0, 16.0), ink);
            let wh = c.text_height(words, words_w, Font::Body);
            c.text_block(words, rect(r.x + 42.0, r.y + (th - wh) / 2.0, words_w, wh), Font::Body, t.t1);
            self.buttons_left(c, r.right() - 10.0, r.y + (th - parts::BTN_H) / 2.0, &help);
            y += th + 14.0;
        }
        c.hline(x, y - 1.0, w, t.sep);

        // ── the backup in progress, or the facts
        if let Some(run) = self.running.as_ref().filter(|r| r.id == plan.id) {
            let (p, left) = (run.prog.clone(), run.left());
            self.paint_progress(c, rect(x, y, w, body), &p, left);
            return h;
        }
        let facts = Facts::of(&plan, &st, self.present.get(&plan.id).copied(), self.info.get(&plan.id), now);
        let cell = w / 4.0;
        for (k, f) in facts.iter().enumerate() {
            let r = rect(x + k as f32 * cell, y + 12.0, cell - 14.0, body - 12.0);
            c.text(f.label, rect(r.x, r.y, r.w, 18.0), Font::Small, t.t3, Align::Left);
            c.text(&f.value, rect(r.x, r.y + 18.0, r.w, 22.0), Font::BodyBold, t.t1, Align::Left);
            let ink = if f.low { parts::readable(t.orange, if t.dark { Color::hex(0x242426) } else { Color::hex(0xffffff) }) } else { t.t3 };
            let sr = rect(r.x, r.y + 40.0, r.w, 18.0);
            c.text(&f.sub, sr, Font::Small, ink, Align::Left);
            if !f.tip.is_empty() {
                c.tip(r, &f.tip, &("fact", plan.id, k));
            } else if c.text_width(&f.sub, Font::Small) > sr.w {
                c.tip(sr, &f.sub, &("fact", plan.id, k));
            }
        }
        h
    }

    /// The backup in progress: how far, how long still, the file being copied.
    fn paint_progress(&mut self, c: &mut Canvas, r: Rect, p: &engine::Progress, left: Option<u64>) {
        let t = self.theme.clone();
        let pc = percent(p);
        let (what, detail) = match p.phase {
            Phase::Scanning => (tr("Looking at the files…").to_string(), String::new()),
            Phase::Cleaning => (tr("Tidying up old versions…").to_string(), String::new()),
            Phase::Copying => (
                fill(tr("{} of {} files"), &[&i18n::count(p.done), &i18n::count(p.total)]),
                fill(tr("{} of {}"), &[&i18n::size(p.bytes_done), &i18n::size(p.bytes_total)]),
            ),
        };
        let y = r.y + 12.0;
        let pct = if p.phase == Phase::Scanning { String::new() } else { format!("{pc} %") };
        let pw = c.text_width(&pct, Font::Large) + 12.0;
        c.text(&pct, rect(r.x, y, pw, 24.0), Font::Large, t.t1, Align::Left);
        let x = r.x + if pct.is_empty() { 0.0 } else { pw };
        let line = if detail.is_empty() { what } else { format!("{what}  ·  {detail}") };
        c.text(&line, rect(x, y + 1.0, r.w * 0.6, 24.0), Font::Body, t.t2, Align::Left);
        if let Some(s) = left {
            c.text(&status::left_text(s), rect(r.right() - r.w * 0.35, y + 1.0, r.w * 0.35, 24.0), Font::Body, t.t2, Align::Right);
        }
        c.progress(rect(r.x, y + 30.0, r.w, 6.0), pc as f32 / 100.0, &"run");
        let file = fit_middle(c, &p.current, Font::Small, r.w);
        c.text(&file, rect(r.x, y + 40.0, r.w, 18.0), Font::Small, t.t3, Align::Left);
    }

    // ───────────────────────── the editor ─────────────────────────

    fn paint_edit(&mut self, c: &mut Canvas, cx: &PaintCx, x0: f32, cw: f32) {
        let t = self.theme.clone();
        let Some(d) = &self.draft else { return };
        let (is_new, plan) = (d.index.is_none(), d.plan.clone());
        let top = c.page_title(x0, parts::TITLE_H, cw - 140.0, if is_new { tr("New plan") } else { tr("Edit the plan") }, "");
        let bar_h = 64.0;
        let area = rect(x0 - 8.0, top, cw + 24.0, cx.h - top - bar_h);
        let mut y = self.begin_zone(c, Zone::Form, area);
        let (x, w) = (x0, cw);
        let (ix, iw) = (x + PAD, w - 2.0 * PAD);
        let under = t.card.over(t.bg);

        // name
        y = c.group_title(x, y, w, tr("Name"));
        c.card(rect(x, y, w, 66.0));
        self.field(c, rect(ix, y + 16.0, iw, parts::FIELD_H), Field::Name, tr("Name of the plan"), under);
        y += 66.0 + 24.0;

        // sources
        y = c.group_title(x, y, w, tr("Folders to back up"));
        let n = plan.sources.len();
        let h = 8.0 + n.max(1) as f32 * 40.0 + 8.0 + parts::BTN_H + 16.0;
        c.card(rect(x, y, w, h));
        let mut ry = y + 8.0;
        if n == 0 {
            c.text(tr("No folder yet."), rect(ix, ry, iw, 40.0), Font::Body, t.t3, Align::Left);
            ry += 40.0;
        }
        for (k, s) in plan.sources.iter().enumerate() {
            c.icon(&icons::FOLDER, rect(ix, ry + 12.0, 16.0, 16.0), self.accent_ink());
            let path = s.display().to_string();
            let shown = fit_middle(c, &path, Font::Body, iw - 26.0 - 44.0);
            c.text(&shown, rect(ix + 26.0, ry, iw - 26.0 - 44.0, 40.0), Font::Body, t.t1, Align::Left);
            let name = fill(tr("Leave out {}"), &[&path]);
            self.button(c, rect(ix + iw - parts::BTN_H, ry + 4.0, parts::BTN_H, parts::BTN_H), &Btn::round(&icons::CLOSE, &name), Id::RemoveSource(k));
            if k + 1 < n {
                c.hline(ix + 26.0, ry + 40.0, iw - 26.0, t.sep);
            }
            ry += 40.0;
        }
        let add = Btn::new(tr("Add a folder…")).icon(&icons::PLUS);
        let bw = c.btn_w(&add);
        self.button(c, rect(ix, ry + 8.0, bw, parts::BTN_H), &add, Id::AddSource);
        y += h + 24.0;

        // destination
        y = c.group_title(x, y, w, tr("Save to"));
        let hint = tr(
            "A USB drive, another disk or folder, or a network share such as \\\\PC\\Backups. A USB drive is found again even if Windows gives it another letter.",
        );
        let hint_h = c.text_height(hint, iw, Font::Small);
        let place = match sys::place(&plan.dest) {
            _ if plan.dest.as_os_str().is_empty() => "",
            Place::Removable => tr("Removable drive"),
            Place::Network => tr("Network share"),
            Place::Fixed => tr("Disk of this PC"),
            Place::Unknown => "",
        };
        let h = 16.0 + parts::FIELD_H + 10.0 + hint_h + 16.0;
        c.card(rect(x, y, w, h));
        let choose = Btn::new(tr("Choose…"));
        let bw = c.btn_w(&choose);
        self.button(c, rect(ix + iw - bw, y + 17.0, bw, parts::BTN_H), &choose, Id::ChooseDest);
        let mut fw = iw - bw - 10.0;
        if !place.is_empty() {
            let pw = c.text_width(place, Font::SmallBold).ceil() + 16.0;
            fw -= pw + 10.0;
            c.badge(ix + fw + 10.0, y + 16.0 + parts::FIELD_H / 2.0, place, t.accent);
        }
        self.field(c, rect(ix, y + 16.0, fw, parts::FIELD_H), Field::Dest, r"E:\Backups", under);
        c.text_block(hint, rect(ix, y + 16.0 + parts::FIELD_H + 10.0, iw, hint_h), Font::Small, t.t3);
        y += h + 24.0;

        // when
        y = c.group_title(x, y, w, tr("When"));
        let daily = plan.schedule == Schedule::Daily;
        let h = 16.0 + parts::BTN_H + if daily { 8.0 + 46.0 + 4.0 } else { 16.0 };
        c.card(rect(x, y, w, h));
        let kinds = [Schedule::Hourly, Schedule::Daily, Schedule::Plug, Schedule::Manual];
        let labels = [tr("Every hour"), tr("Every day"), tr("When the drive is plugged in"), tr("Only when I ask")];
        let r = rect(ix, y + 16.0, c.choices_w(&labels).min(iw), parts::BTN_H);
        self.choices(c, r, &labels, kinds.iter().position(|s| *s == plan.schedule).unwrap_or(1), &kinds.map(Id::Sched));
        if daily {
            let at = rect(x, y + 16.0 + parts::BTN_H + 8.0, w, 46.0);
            self.stepper_row(c, at, tr("From"), &format!("{:02}:00", plan.hour), (Id::HourDown, Id::HourUp));
        }
        y += h + 24.0;

        // how
        y = c.group_title(x, y, w, tr("How"));
        let explain = match plan.mode {
            Mode::Versions => {
                tr("Each backup is a complete dated copy you can go back to. Files that did not change are shared between copies, so they take no extra space.")
            }
            Mode::Mirror => {
                tr("One copy, kept identical to your folders. Files you delete are moved to a dated “deleted” folder at the destination, never simply erased.")
            }
        };
        let eh = c.text_height(explain, iw, Font::Small);
        let versions = plan.mode == Mode::Versions;
        let rows = if versions { 3.0 * 46.0 + ROW } else { 46.0 };
        let h = 16.0 + parts::BTN_H + 10.0 + eh + 8.0 + rows + 6.0;
        c.card(rect(x, y, w, h));
        let labels = [tr("Versions"), tr("Mirror")];
        let r = rect(ix, y + 16.0, c.choices_w(&labels).min(iw), parts::BTN_H);
        self.choices(c, r, &labels, (plan.mode == Mode::Mirror) as usize, &[Id::SetMode(Mode::Versions), Id::SetMode(Mode::Mirror)]);
        c.text_block(explain, rect(ix, y + 16.0 + parts::BTN_H + 10.0, iw, eh), Font::Small, t.t3);
        let mut at = rect(x, y + 16.0 + parts::BTN_H + 10.0 + eh + 8.0, w, 46.0);
        if plan.mode == Mode::Versions {
            let keep = if plan.keep_versions == 0 { tr("All").to_string() } else { plan.keep_versions.to_string() };
            self.stepper_row(c, at, tr("Versions kept"), &keep, (Id::KeepDown, Id::KeepUp));
            at.y += 46.0;
            self.stepper_row(c, at, tr("Oldest version kept"), &days_text(plan.keep_days, "No limit"), (Id::DaysDown, Id::DaysUp));
            at.y += 46.0;
        }
        self.stepper_row(c, at, tr("Removed files kept"), &days_text(plan.deleted_days, "Forever"), (Id::DeletedDown, Id::DeletedUp));
        if versions {
            let row = rect(x, at.y + 46.0, w, ROW);
            let keep = fill(tr("The oldest versions go, one at a time, never the last {}."), &[&engine::KEPT.to_string()]);
            self.switch_row(c, row, (0, ROW), (tr("Make room when the destination is full"), &keep), plan.make_room, Id::MakeRoom);
        }
        y += h + 24.0;

        y = self.paint_encryption(c, x, y, w, under);

        // leave out
        y = c.group_title(x, y, w, tr("Leave out"));
        let fh = 16.0 + parts::FIELD_H + 4.0;
        c.card(rect(x, y, w, fh + 3.0 * ROW));
        self.field(c, rect(ix, y + 16.0, iw, parts::FIELD_H), Field::Excludes, tr("Patterns, for example *.iso, node_modules, Videos/Raw"), under);
        let rows = rect(x, y + fh, w, 3.0 * ROW);
        let temp = (tr("Skip temporary files"), tr("*.tmp, ~$ files of Office, Thumbs.db, unfinished downloads…"));
        self.switch_row(c, rows, (0, ROW), temp, plan.skip_temp, Id::SkipTemp);
        c.hline(ix, rows.y + ROW, iw, t.sep);
        let cloud =
            (tr("Back up files that are only in the cloud"), tr("OneDrive and others can keep a file online only. Backing it up downloads it to this PC."));
        self.switch_row(c, rows, (1, ROW), cloud, plan.cloud == Some(true), Id::Cloud);
        c.hline(ix, rows.y + 2.0 * ROW, iw, t.sep);
        let check = (tr("Check each copy"), tr("Reads every copied file back and compares it with the original. Slower."));
        self.switch_row(c, rows, (2, ROW), check, plan.verify, Id::Verify);
        y += fh + 3.0 * ROW + 24.0;

        // pause
        let card = c.rows_card(x, y, w, 1, ROW);
        let pause = (tr("Paused"), tr("While paused, the schedule does not start this backup."));
        self.switch_row(c, card, (0, ROW), pause, plan.paused, Id::Paused);
        self.end_zone(c, Zone::Form, y + ROW + 20.0);

        // the bar at the bottom
        let by = cx.h - bar_h;
        c.hline(parts::SIDEBAR_W, by, cx.w - parts::SIDEBAR_W, t.sep);
        let by = by + (bar_h - parts::BTN_H) / 2.0;
        if !is_new {
            let b = Btn::new(tr("Delete the plan")).icon(&icons::TRASH).tone(Tone::Ghost);
            let bw = c.btn_w(&b);
            self.button(c, rect(x0, by, bw, parts::BTN_H), &b, Id::Delete);
        }
        let (save, cancel) = (Btn::new(tr("Save")).primary(), Btn::new(tr("Cancel")));
        let (sw, kw) = (c.btn_w(&save).max(96.0), c.btn_w(&cancel).max(96.0));
        self.button(c, rect(x0 + cw - sw - 10.0 - kw, by, kw, parts::BTN_H), &cancel, Id::Cancel);
        let st = self.st(Id::Save).off(self.saving.is_some());
        self.button_st(c, rect(x0 + cw - sw, by, sw, parts::BTN_H), &save, st, Id::Save);
    }

    // ───────────────────────── settings ─────────────────────────

    fn paint_settings(&mut self, c: &mut Canvas, cx: &PaintCx, x: f32, w: f32) {
        let t = self.theme.clone();
        let top = c.page_title(x, parts::TITLE_H, w - 140.0, tr("Settings"), "");
        let area = rect(x - 8.0, top, w + 24.0, cx.h - top);
        let mut y = self.begin_zone(c, Zone::Settings, area);

        y = c.group_title(x, y, w, tr("In the background"));
        let card = c.rows_card(x, y, w, 2, ROW);
        let start = (tr("Start with Windows"), tr("In the background, so scheduled backups run without opening the window."));
        self.switch_row(c, card, (0, ROW), start, self.autostart, Id::Autostart);
        let keep = (tr("Keep running near the clock"), tr("When the window is closed, backups keep their schedule."));
        self.switch_row(c, card, (1, ROW), keep, self.set.background, Id::Background);
        y = card.bottom() + 24.0;

        y = c.group_title(x, y, w, tr("Notifications"));
        let card = c.rows_card(x, y, w, 2, 48.0);
        self.switch_row(c, card, (0, 48.0), (tr("When a backup is done"), ""), self.set.notify_ok, Id::NotifyOk);
        self.switch_row(c, card, (1, 48.0), (tr("When a backup fails or skips files"), ""), self.set.notify_fail, Id::NotifyFail);
        y = card.bottom() + 24.0;

        y = c.group_title(x, y, w, tr("Appearance"));
        let card = c.rows_card(x, y, w, 2, 54.0);
        let name = lang_choices()[lang_index(&self.set.lang)].1;
        let dw = c.drop_w(name);
        let r = c.setting(card, 0, 54.0, tr("Language"), "", dw).centered(dw, parts::BTN_H);
        let open = self.menu.as_ref().is_some_and(|m| m.kind == MenuKind::Lang);
        c.drop(r, tr("Language"), name, self.st(Id::LangOpen).on(open), &Id::LangOpen);
        self.hit(r, Id::LangOpen);
        let labels = [tr("System"), tr("Dark"), tr("Light")];
        let cw = c.choices_w(&labels);
        let r = c.setting(card, 1, 54.0, tr("Theme"), "", cw).centered(cw, parts::BTN_H);
        let th = ["system", "dark", "light"].iter().position(|l| *l == self.set.theme).unwrap_or(0);
        self.choices(c, r, &labels, th, &[Id::Theme(0), Id::Theme(1), Id::Theme(2)]);
        y = card.bottom() + 24.0;

        y = c.group_title(x, y, w, tr("About"));
        let about = tr(
            "Your backups go only where you choose: a drive, a folder, or a share on your network. Plume Backup never sends anything online, and it never changes or deletes anything in the folders it backs up.",
        );
        let ah = c.text_height(about, w - 2.0 * PAD, Font::Body);
        let h = 16.0 + 22.0 + 6.0 + ah + 18.0;
        c.card(rect(x, y, w, h));
        c.text(&format!("Plume Backup {}", plume_update::VERSION), rect(x + PAD, y + 16.0, w - 2.0 * PAD, 22.0), Font::BodyBold, t.t1, Align::Left);
        c.text_block(about, rect(x + PAD, y + 44.0, w - 2.0 * PAD, ah), Font::Body, t.t2);
        self.end_zone(c, Zone::Settings, y + h + 24.0);
    }

    // ───────────────────────── over everything ─────────────────────────

    /// The open list: the languages, the plans of the restore page, the versions of a file.
    fn paint_menu(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let Some(menu) = self.menu else { return };
        let now = engine::now();
        let (labels, ticked): (Vec<String>, usize) = match menu.kind {
            MenuKind::Lang => (lang_choices().iter().map(|l| l.1.to_string()).collect(), lang_index(&self.set.lang)),
            MenuKind::Plans => (self.shown_names(), self.other.map_or(self.rplan, |k| self.store.plans.len() + k)),
            MenuKind::History => {
                let cur = self.selected_version().and_then(|v| self.history.iter().position(|h| h == v));
                (self.history.iter().map(|h| format!("{}  ·  {}", i18n::when(h.2, now), i18n::size(h.1))).collect(), cur.unwrap_or(usize::MAX))
            }
        };
        let items: Vec<MenuItem> = labels.iter().enumerate().map(|(k, l)| MenuItem { ticked: k == ticked, ..MenuItem::new(l) }).collect();
        let ids: Vec<Id> = (0..items.len())
            .map(|k| match menu.kind {
                MenuKind::Lang => Id::Lang(k as u8),
                MenuKind::Plans => self.shown_id(k),
                MenuKind::History => Id::Hist(k),
            })
            .collect();
        // a click outside closes it
        self.hits.add(rect(0.0, 0.0, cx.w, cx.h), Id::LangShut);
        let hot = ids.iter().position(|i| self.hover == Some(*i)).or(menu.hot);
        for (r, id) in c.menu(pt(menu.at.x, menu.at.bottom() + 4.0), (cx.w, cx.h), &items, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    /// The files the last backup of a plan had to leave out, and why; or those a restore could not put back.
    fn paint_errors(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let t = self.theme.clone();
        let (list, title, sub) = match self.errors_of {
            Some(id) => (
                self.store.state(id).last.map(|l| l.report.errors).unwrap_or_default(),
                tr("Files left out of the last backup"),
                tr("They were open in another program, or could not be read. Their previous copy, if there was one, is kept."),
            ),
            None => (
                self.not_back.clone(),
                tr("Files that could not be restored"),
                tr("They could not be read from the backup, or written where they go. The backup still holds what it held."),
            ),
        };
        let veil = c.veil(cx.w, cx.h, &"errors");
        self.hits.clear();
        self.hits.add(rect(0.0, 0.0, cx.w, cx.h), Id::Inert);
        let w = (cx.w - 80.0).min(680.0);
        let row = 46.0;
        let sh = c.text_height(sub, w - 48.0, Font::Body);
        let top = 24.0 + 26.0 + 6.0 + sh + 16.0;
        let foot = 16.0 + parts::BTN_H + 24.0;
        let h = (top + list.len() as f32 * row + foot).min(cx.h - 80.0);
        let b = c.sheet_at(rect(((cx.w - w) / 2.0).round(), ((cx.h - h) / 2.0).round(), w, h), veil);
        c.text(title, rect(b.x + 24.0, b.y + 24.0, w - 48.0, 26.0), Font::Large, t.t1, Align::Left);
        c.text_block(sub, rect(b.x + 24.0, b.y + 56.0, w - 48.0, sh), Font::Body, t.t2);
        let area = rect(b.x + 12.0, b.y + top, w - 24.0, h - top - foot);
        let mut y = self.begin_zone(c, Zone::Errors, area);
        for (path, why) in &list {
            if y + row > area.y && y < area.bottom() {
                let path = fit_middle(c, &engine::shown(path), Font::Body, area.w - 40.0);
                c.text(&path, rect(area.x + 12.0, y + 4.0, area.w - 30.0, 20.0), Font::Body, t.t1, Align::Left);
                let why = engine::REASONS.iter().find(|r| *r == why).map_or_else(|| engine::shown(why), |r| tr(r).into());
                c.text(&why, rect(area.x + 12.0, y + 23.0, area.w - 30.0, 18.0), Font::Small, t.t3, Align::Left);
            }
            y += row;
        }
        self.end_zone(c, Zone::Errors, y);
        let close = Btn::new(word(Word::Close)).primary();
        let bw = c.btn_w(&close).max(96.0);
        self.button(c, rect(b.right() - 24.0 - bw, b.bottom() - 24.0 - parts::BTN_H, bw, parts::BTN_H), &close, Id::ErrorsClose);
        self.caption_hits(cx);
    }

    /// Over a dialog the window's own buttons stay.
    pub(super) fn caption_hits(&mut self, cx: &PaintCx) {
        for (k, id) in [Id::Min, Id::Max, Id::Close].into_iter().enumerate() {
            self.hits.add(rect(cx.w - (3 - k) as f32 * parts::CAPTION_W, 0.0, parts::CAPTION_W, parts::CAPTION_H), id);
        }
    }

    fn paint_toast(&mut self, c: &mut Canvas, cx: &PaintCx, text: &str) {
        // (a long one, where a restore went for example, is read on several lines)
        let max = cx.w - parts::SIDEBAR_W - 60.0;
        if c.text_width(text, Font::BodyBold) + 40.0 <= cx.w - 48.0 {
            c.toast(cx.w, cx.h, None, text, &Id::Toast);
            return;
        }
        let th = c.text_height(text, max - 40.0, Font::BodyBold);
        let r = rect((cx.w - max) / 2.0, cx.h - th - 20.0 - 30.0, max, th + 20.0);
        c.fill_round(r, 18.0, if self.theme.dark { Color::hex(0x3a3a3e) } else { Color::hex(0x2a2a2e) });
        c.text_block(text, r.inset_xy(20.0, 10.0), Font::BodyBold, Color::hex(0xffffff));
        c.note(r, Role::Text, text, St::default(), &Id::Toast);
    }

    /// A question before something goes for good: `ids` are Cancel and `yes`.
    fn paint_confirm(&mut self, c: &mut Canvas, cx: &PaintCx, title: &str, sub: &str, yes: &str, ids: (Id, Id)) {
        let t = self.theme.clone();
        let veil = c.veil(cx.w, cx.h, &"confirm");
        // the question covers the window: nothing behind it is clickable
        self.hits.clear();
        self.hits.add(rect(0.0, 0.0, cx.w, cx.h), Id::Inert);
        let w = (cx.w - 80.0).min(460.0);
        let (th, sh) = (c.text_height(title, w - 48.0, Font::Large).min(52.0), c.text_height(sub, w - 48.0, Font::Body));
        let h = 24.0 + th + 10.0 + sh + 24.0 + parts::BTN_H + 24.0;
        let b = c.sheet_at(rect(((cx.w - w) / 2.0).round(), ((cx.h - h) / 2.0).round(), w, h), veil);
        c.text_block(title, rect(b.x + 24.0, b.y + 24.0, w - 48.0, th), Font::Large, t.t1);
        c.text_block(sub, rect(b.x + 24.0, b.y + 24.0 + th + 10.0, w - 48.0, sh), Font::Body, t.t2);
        let by = b.bottom() - 24.0 - parts::BTN_H;
        let (no, yes) = (Btn::new(tr("Cancel")), Btn::new(yes).tone(Tone::Danger));
        let (nw, yw) = (c.btn_w(&no).max(96.0), c.btn_w(&yes).max(96.0));
        self.button(c, rect(b.right() - 24.0 - yw - 10.0 - nw, by, nw, parts::BTN_H), &no, ids.0);
        self.button(c, rect(b.right() - 24.0 - yw, by, yw, parts::BTN_H), &yes, ids.1);
        self.caption_hits(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_texts() {
        crate::i18n::set("en");
        let mut p = Plan { schedule: Schedule::Daily, hour: 9, keep_versions: 30, ..Default::default() };
        assert_eq!(schedule_text(&p), "Every day from 09:00");
        assert_eq!(mode_text(&p), "Versions: 30 kept");
        p.keep_days = 60;
        p.keep_versions = 0;
        assert_eq!(mode_text(&p), "Versions: all kept, 60 days at most");
        assert_eq!(days_text(0, "Forever"), "Forever");
    }
}
