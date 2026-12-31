//! Painting the main window: sidebar, title row, the history, the snippets and their editor.

use super::{
    App, Dialog, Field, Hit, LIST_TOP, Page,
    draw::{self, ic},
    menu, settings_view, thumb_key,
};
use crate::{
    color,
    detect::Secret,
    i18n::{fill, tr},
    image,
    store::{self, Filter, Item, Kind, MASK},
};
use plume_ui::{
    Align, Btn, Canvas, Color, EditStyle, Font, PaintCx, Rect, Role, St, Theme, Tone, dates, icons,
    icons::Icon,
    parts::{self, PAGE_PAD, SIDEBAR_W},
    rect,
};
use windows::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::{
        SystemInformation::GetLocalTime,
        Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime, TIME_ZONE_INFORMATION, TzSpecificLocalTimeToSystemTime},
    },
};

pub const LOGO: &[u8] = include_bytes!("../../../../assets/brand/plume-clipboard-256.png");
const LOGO_KEY: u64 = 1 << 61;

/// A line of the history, the title of a day above some of them, a picture of the Pictures page.
pub const ROW_H: f32 = 64.0;
const DAY_H: f32 = 34.0;
const CELL_H: f32 = 208.0;
const CELL_W: f32 = 210.0;
const CELL_GAP: f32 = 14.0;

pub fn kind_icon(kind: Kind) -> &'static Icon {
    match kind {
        Kind::Text => &ic::TEXT,
        Kind::Link => &ic::LINK,
        Kind::Image => &ic::IMAGE,
        Kind::Files => &ic::FILES,
    }
}

/// "12 KB", "3.4 MB".
pub fn size_label(bytes: u64) -> String {
    let said = if bytes < 1024 * 1024 { format!("{} KB", bytes.div_ceil(1024)) } else { format!("{:.1} MB", bytes as f64 / 1048576.0) };
    plume_ui::lang::size(plume_ui::dates::lang(crate::i18n::french()), &said)
}

/// What a sensitive item is called.
pub fn secret_label(s: Secret) -> &'static str {
    match s {
        Secret::Password => tr("Password"),
        Secret::Ip => tr("IP address"),
        Secret::Key => tr("Key"),
    }
}

pub fn secret_icon(s: Secret) -> &'static Icon {
    match s {
        Secret::Password => &ic::LOCK,
        Secret::Ip => &ic::GLOBE,
        Secret::Key => &ic::KEY,
    }
}

/// What a copy says first, and the line under it. A sensitive one tells only its kind and when it goes (`secret_secs`:
/// how long such items are kept), never its length; `shown`: its value while the eye is held.
pub fn words(it: &Item, now: u64, secret_secs: u64, shown: bool) -> (String, String) {
    if let Some(sec) = it.secret {
        let value = if shown { it.preview_real(120) } else { MASK.to_string() };
        let left = (it.secret_from() + secret_secs).saturating_sub(now);
        let until = if it.pin.is_some() { tr("hidden").to_string() } else { fill(tr("hidden, removed in {n} min"), &[&left.div_ceil(60).max(1).to_string()]) };
        return (secret_label(sec).to_string(), if shown { value } else { format!("{value}  ·  {until}") });
    }
    match it.kind {
        Kind::Text => {
            let (first, rest) = first_line(&it.text);
            let sub = if rest.is_empty() { fill(tr("{n} characters"), &[&it.text.chars().count().to_string()]) } else { rest };
            (first, sub)
        }
        Kind::Link => {
            let full = it.text.trim();
            let bare = full.split_once("://").map_or(full.strip_prefix("mailto:").unwrap_or(full), |(_, r)| r);
            let bare = bare.strip_prefix("www.").unwrap_or(bare);
            let (host, path) = bare.find(['/', '?', '#']).map_or((bare, ""), |i| bare.split_at(i));
            (host.chars().take(200).collect(), if path.len() > 1 { path.chars().take(300).collect() } else { full.chars().take(300).collect() })
        }
        Kind::Image => (tr("Picture").to_string(), format!("{} × {}  ·  {}", it.w, it.h, size_label(it.bytes))),
        Kind::Files => {
            let folder = it.files.first().and_then(|f| std::path::Path::new(f).parent()).map(|p| p.display().to_string()).unwrap_or_default();
            let sub = if it.files.len() > 1 { format!("{}  ·  {folder}", fill(tr("{n} files"), &[&it.files.len().to_string()])) } else { folder };
            (it.preview(200), sub)
        }
    }
}

/// The first line that says something, and the start of what follows on one line (a copy can be megabytes long).
fn first_line(text: &str) -> (String, String) {
    let fold = |s: &str, n: usize| {
        let mut out = String::new();
        for w in s.split_whitespace() {
            if out.len() > n {
                break;
            }
            if !out.is_empty() {
                out.push(' ');
            }
            out.extend(w.chars().take(n));
        }
        out
    };
    let t = text.trim_start();
    let (first, rest) = t.split_once(['\n', '\r']).unwrap_or((t, ""));
    (fold(first, 200), fold(rest, 300))
}

/// What is known of a copy besides its content: how long, how large, when a sensitive one goes.
pub fn facts(it: &Item, now: u64, secret_secs: u64) -> String {
    if it.secret.is_some() {
        return words(it, now, secret_secs, false).1.trim_start_matches(MASK).trim_start_matches([' ', '·']).to_string();
    }
    match it.kind {
        Kind::Image => format!("{} × {}  ·  {}", it.w, it.h, size_label(it.bytes)),
        Kind::Files => fill(tr("{n} files"), &[&it.files.len().to_string()]),
        _ => fill(tr("{n} characters"), &[&it.text.chars().count().to_string()]),
    }
}

/// When it was copied, and how many times.
pub fn when(it: &Item, now: u64) -> String {
    let ago = ago(it.at, now);
    if it.count > 1 { format!("{}  ·  {ago}", fill(tr("copied {n} times"), &[&it.count.to_string()])) } else { ago }
}

/// "now", "5 min ago", "3 h ago", "yesterday", "4 days ago".
pub fn ago(at: u64, now: u64) -> String {
    let d = now.saturating_sub(at);
    if d < 60 {
        tr("now").to_string()
    } else if d < 3600 {
        fill(tr("{n} min ago"), &[&(d / 60).to_string()])
    } else if d < 86_400 {
        fill(tr("{n} h ago"), &[&(d / 3600).to_string()])
    } else {
        // (days of the calendar, as the titles of the list: 26 hours ago can be two days ago)
        let days = match (midnight(at, None), midnight(now, None)) {
            (Some(then), Some(today)) => (today.0.saturating_sub(then.0) + 43_200) / 86_400,
            _ => d / 86_400,
        };
        if days < 2 { tr("yesterday").to_string() } else { fill(tr("{n} days ago"), &[&days.to_string()]) }
    }
}

/// The day copies are listed under.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Day {
    Today,
    Yesterday,
    /// One of the days before, of the last seven (0: Monday).
    Week(u32),
    /// Older: day, month, and the year when it is not this one.
    Date(u32, u32, Option<i64>),
    /// Older, and Windows does not say when.
    Earlier,
}

impl Day {
    pub fn title(self) -> String {
        let l = dates::lang(crate::i18n::french());
        match self {
            Day::Today => tr("Today").into(),
            Day::Yesterday => tr("Yesterday").into(),
            Day::Week(d) => dates::cap(dates::day(l, d)),
            Day::Date(d, m, None) => dates::cap(&dates::day_month(l, d, m)),
            Day::Date(d, m, Some(y)) => dates::cap(&dates::date(l, d, m, y)),
            Day::Earlier => tr("Earlier").into(),
        }
    }
}

/// When this day started, and the one before.
#[derive(Clone, Copy, Debug)]
pub struct Days {
    pub today: u64,
    pub yesterday: u64,
    year: i64,
    /// In place of this PC's (tests).
    zone: Option<TIME_ZONE_INFORMATION>,
}

impl Days {
    fn at(now: u64, zone: Option<TIME_ZONE_INFORMATION>) -> Days {
        let (today, year) = midnight(now, zone.as_ref()).map(|(m, d)| (m, d.wYear)).unwrap_or_else(|| {
            let t = unsafe { GetLocalTime() };
            (now.saturating_sub(t.wHour as u64 * 3600 + t.wMinute as u64 * 60 + t.wSecond as u64), t.wYear)
        });
        // (twelve hours before midnight is the day before, even when it has 23 or 25 hours)
        let yesterday = midnight(today.saturating_sub(43_200), zone.as_ref()).map_or(today.saturating_sub(86_400), |m| m.0);
        Days { today, yesterday, year: year as i64, zone }
    }

    /// The day of a copy, and from when to when it goes: the copies of a day follow each other, and Windows is asked once.
    fn of(&self, at: u64) -> (Day, std::ops::Range<u64>) {
        if at >= self.today {
            return (Day::Today, self.today..u64::MAX);
        }
        if at >= self.yesterday {
            return (Day::Yesterday, self.yesterday..self.today);
        }
        let Some((start, date)) = midnight(at, self.zone.as_ref()) else { return (Day::Earlier, at..at + 1) };
        // (36 hours after midnight is the next day, whatever its length)
        let end = midnight(start + 129_600, self.zone.as_ref()).map_or(at + 1, |m| m.0);
        // (an hour more or less: the clock can have changed since)
        let day = if self.today - start < 6 * 86_400 + 7200 {
            Day::Week((date.wDayOfWeek as u32 + 6) % 7)
        } else {
            Day::Date(date.wDay as u32, date.wMonth as u32, (date.wYear as i64 != self.year).then_some(date.wYear as i64))
        };
        (day, start..end)
    }
}

/// When the day of `at` started, and its date there. The hours shown by the clock do not say it on the days the clock
/// changes.
fn midnight(at: u64, zone: Option<&TIME_ZONE_INFORMATION>) -> Option<(u64, SYSTEMTIME)> {
    // (Windows counts tenths of a microsecond since 1601)
    const SINCE_1601: u64 = 11_644_473_600;
    let zone = zone.map(std::ptr::from_ref);
    let n = (at + SINCE_1601) * 10_000_000;
    let ft = FILETIME { dwLowDateTime: n as u32, dwHighDateTime: (n >> 32) as u32 };
    let (mut utc, mut local, mut out) = (SYSTEMTIME::default(), SYSTEMTIME::default(), FILETIME::default());
    unsafe {
        FileTimeToSystemTime(&ft, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(zone, &utc, &mut local).ok()?;
        (local.wHour, local.wMinute, local.wSecond, local.wMilliseconds) = (0, 0, 0, 0);
        TzSpecificLocalTimeToSystemTime(zone, &local, &mut utc).ok()?;
        SystemTimeToFileTime(&utc, &mut out).ok()?;
    }
    let n = (out.dwHighDateTime as u64) << 32 | out.dwLowDateTime as u64;
    (n / 10_000_000).checked_sub(SINCE_1601).filter(|m| *m <= at).map(|m| (m, local))
}

/// The colour a copied text is, if it is one.
fn swatch(it: &Item) -> Option<Color> {
    let [r, g, b] = color::of(&it.text).filter(|_| it.kind == Kind::Text && it.secret.is_none())?;
    Some(Color::hex((r as u32) << 16 | (g as u32) << 8 | b as u32))
}

/// The icon of an item in its tile: its picture, its colour, or its kind.
pub fn tile(c: &mut Canvas, t: &Theme, it: &Item, r: Rect, dir: &std::path::Path) {
    c.fill_round(r, 10.0, t.fill);
    if it.kind == Kind::Image && it.secret.is_none() {
        picture(c, it, r.inset(2.0), dir);
    } else if let Some(col) = swatch(it) {
        let q = r.inset((r.w * 0.16).round());
        c.fill_round(q, 7.0, col);
        // (a white one is seen on white)
        c.stroke_round(q, 7.0, t.ring, 1.0);
    } else {
        let s = (r.w * 0.42).round();
        c.icon(it.secret.map_or(kind_icon(it.kind), secret_icon), r.centered(s, s), t.t2);
    }
}

/// An item's thumbnail, whole, in the middle of `r`.
pub fn picture(c: &mut Canvas, it: &Item, r: Rect, dir: &std::path::Path) {
    let (tw, th) = image::fit(it.w, it.h, image::THUMB);
    let k = (r.w / tw as f32).min(r.h / th as f32).min(1.0);
    let q = r.centered((tw as f32 * k).max(4.0), (th as f32 * k).max(4.0));
    let (dir, id) = (dir.to_path_buf(), it.id);
    c.image(thumb_key(id), q, 1.0, || store::read_image(&dir, id, true).and_then(|p| image::drawable(&p)));
}

/// Where an item of a page is, and the title of the day above it if it is the first of one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub r: Rect,
    pub day: Option<Day>,
}

/// The items of a page (`at`: when each was copied) in a width `w`: one under the other, by day (`titles`); or pictures
/// side by side (`grid`). Returns their places and the height.
pub fn cells(at: &[u64], w: f32, days: Days, titles: bool, grid: bool) -> (Vec<Cell>, f32) {
    if grid {
        let n = columns(w);
        let cw = (w - (n - 1) as f32 * CELL_GAP) / n as f32;
        let place = |i: usize| rect((i % n) as f32 * (cw + CELL_GAP), (i / n) as f32 * (CELL_H + CELL_GAP), cw, CELL_H);
        return ((0..at.len()).map(|i| Cell { r: place(i), day: None }).collect(), (at.len().div_ceil(n) as f32 * (CELL_H + CELL_GAP) - CELL_GAP).max(0.0));
    }
    let mut y = 0.0;
    let mut last: Option<(Day, std::ops::Range<u64>)> = None;
    let mut out = Vec::with_capacity(at.len());
    for &t in at {
        let mut head = None;
        if titles && last.as_ref().is_none_or(|(_, when)| !when.contains(&t)) {
            let day = days.of(t);
            // (never twice the same title)
            if last.as_ref().is_none_or(|l| l.0 != day.0) {
                y += if last.is_none() { DAY_H - 6.0 } else { DAY_H };
                head = Some(day.0);
            }
            last = Some(day);
        }
        out.push(Cell { r: rect(0.0, y, w, ROW_H), day: head });
        y += ROW_H;
    }
    (out, y)
}

/// How many pictures side by side.
pub fn columns(w: f32) -> usize {
    ((w + CELL_GAP) / (CELL_W + CELL_GAP)).floor().max(1.0) as usize
}

impl App {
    pub fn theme(&self) -> Theme {
        self.model.borrow().theme.clone()
    }

    /// How a control is now, for the kit.
    pub fn st(&self, hit: &Hit) -> St {
        St::of(hit, self.hover.as_ref(), self.pressed.as_ref())
    }

    pub fn button(&mut self, c: &mut Canvas, r: Rect, b: &Btn, hit: Hit) {
        c.btn(r, b, self.st(&hit), &hit);
        self.hits.add(r, hit);
    }

    pub fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.refresh_rows();
        let t = self.theme();
        c.skin(&t);
        self.hits.clear();
        self.field_rects.clear();
        c.clear(t.bg);
        let (w, h) = (cx.w, cx.h);
        let content = rect(SIDEBAR_W, 0.0, w - SIDEBAR_W, h);
        self.on_screen.clear();
        self.list_top = LIST_TOP;
        self.paint_header(c, content);
        self.paint_notes(c, content);
        self.view_h = (h - self.list_top).max(1.0);
        match self.page {
            Page::History(_) => self.paint_history(c, content),
            Page::Snippets => self.paint_snippets(c, content),
            Page::Settings => self.paint_settings(c, content),
        }
        self.paint_sidebar(c, rect(0.0, 0.0, SIDEBAR_W, h), cx.active);
        let ids = [Hit::Min, Hit::Max, Hit::Close];
        let hot = ids.iter().position(|h| self.hover.as_ref() == Some(h) || self.pressed.as_ref() == Some(h));
        for (r, id) in c.window_buttons(w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
        self.paint_menu(c, w, h);
        self.paint_dialog(c, w, h);
        self.paint_toast(c, w, h);
        self.place_edit();
    }

    /// The window's one text field, on the field being typed in.
    fn place_edit(&mut self) {
        let t = self.theme();
        let want = self.edit_for.and_then(|f| self.field_rects.iter().find(|(g, _)| *g == f).map(|(_, r)| (f, *r))).filter(|_| self.dialog.is_none());
        match want {
            Some((f, r)) => {
                let inner = match f {
                    Field::Search => rect(r.x + 36.0, r.y + 7.0, r.w - 46.0, r.h - 14.0),
                    Field::Body => rect(r.x + 12.0, r.y + 9.0, r.w - 20.0, r.h - 18.0),
                    _ => rect(r.x + 12.0, r.y + 7.0, r.w - 24.0, r.h - 14.0),
                };
                if self.edit_shown != Some(f) {
                    let d = self.draft.clone().unwrap_or_default();
                    let text = match f {
                        Field::Search => self.query.clone(),
                        Field::Name => d.name,
                        Field::Trigger => d.trigger,
                        Field::Body => d.text,
                        Field::Ignored => self.ignored_text.clone(),
                        Field::Site => self.site_text.clone(),
                        Field::Number => self.number.clone(),
                    };
                    let style = EditStyle {
                        fg: t.t1,
                        bg: t.fill.over(t.bg),
                        size: 13.0,
                        select: None,
                        placeholder: match f {
                            Field::Search => tr("Search the history").to_string(),
                            Field::Name => tr("Signature").to_string(),
                            Field::Trigger => ";sig".to_string(),
                            Field::Ignored => "app.exe".to_string(),
                            Field::Site => "example.com".to_string(),
                            Field::Body | Field::Number => String::new(),
                        },
                        password: false,
                        multiline: f == Field::Body,
                    };
                    self.win.edit_show(inner, &text, &style);
                    self.win.edit_focus();
                    self.edit_shown = Some(f);
                } else {
                    self.win.edit_place(inner);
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

    fn paint_sidebar(&mut self, c: &mut Canvas, r: Rect, active: bool) {
        let t = self.theme();
        c.sidebar(r.h);
        c.app_name(18.0, r.w - 30.0, "Plume Clipboard", active, LOGO_KEY, || image::drawable(LOGO));
        let counts = {
            let m = self.model.borrow();
            [Filter::All, Filter::Text, Filter::Links, Filter::Images, Filter::Files, Filter::Pinned].map(|f| m.store.count(f))
        };
        let snippets = self.model.borrow().store.snippets.len();
        let nav: [(Page, &Icon, &str, usize); 7] = [
            (Page::History(Filter::All), &ic::ALL, tr("All"), counts[0]),
            (Page::History(Filter::Text), &ic::TEXT, tr("Text"), counts[1]),
            (Page::History(Filter::Links), &ic::LINK, tr("Links"), counts[2]),
            (Page::History(Filter::Images), &ic::IMAGE, tr("Pictures"), counts[3]),
            (Page::History(Filter::Files), &ic::FILES, tr("Files"), counts[4]),
            (Page::History(Filter::Pinned), &icons::PIN, tr("Pinned"), counts[5]),
            (Page::Snippets, &ic::SNIPPET, tr("Snippets"), snippets),
        ];
        let mut y = parts::TITLE_H + 14.0;
        for (i, (page, icon, label, n)) in nav.into_iter().enumerate() {
            if i == 6 {
                c.hline(24.0, y + 5.0, r.w - 48.0, t.sep);
                y += 14.0;
            }
            self.nav_row(c, rect(10.0, y, r.w - 20.0, parts::NAV_H), icon, label, n, page);
            y += parts::NAV_H + 4.0;
        }
        let bottom = r.bottom() - parts::NAV_H - 14.0;
        self.nav_row(c, rect(10.0, bottom, r.w - 20.0, parts::NAV_H), &icons::GEAR, tr("Settings"), 0, Page::Settings);
        // the shortcut, and what is going on
        let (label, ok, paused, unsaved) = {
            let m = self.model.borrow();
            // (while new keys are typed the shortcut is off, on purpose)
            let ok = m.hotkey_ok || self.capturing || crate::hotkey::off_for_test();
            (m.hotkey.map(|h| h.label()).unwrap_or_else(|| m.set.hotkey.clone()), ok, m.set.paused, m.unsaved)
        };
        let (line, color) = if unsaved {
            (tr("Not saved: is the disk full? It tries again by itself."), t.red)
        } else if paused {
            (tr("Paused: nothing new is kept"), t.orange)
        } else if !ok {
            (tr("Shortcut unavailable: pick another one in Settings"), t.red)
        } else {
            (tr("Opens the panel in any app"), t.t2)
        };
        let (cw, tw) = (r.w - 28.0, r.w - 28.0 - 28.0);
        let lh = c.text_height(line, tw, Font::Small);
        let ch = 14.0 + 22.0 + 4.0 + lh + 12.0;
        let card = rect(14.0, bottom - 12.0 - ch, cw, ch);
        let hit = Hit::OpenPanel;
        c.card_pick(card, tr("Open the panel"), self.st(&hit), &hit);
        self.hits.add(card, hit);
        let icon_r = rect(card.x + 14.0, card.y + 17.0, 16.0, 16.0);
        if paused {
            c.icon_fill(&ic::PAUSE, icon_r, t.orange);
        } else {
            c.icon(&ic::KEYBOARD, icon_r, draw::accent_ink(&t));
        }
        c.text(&label, rect(card.x + 38.0, card.y + 14.0, card.w - 50.0, 22.0), Font::BodyBold, t.t1, Align::Left);
        let ink = if color == t.t2 { color } else { parts::readable(color, t.bg2) };
        c.text_block(line, rect(card.x + 14.0, card.y + 40.0, tw, lh), Font::Small, ink);
    }

    fn nav_row(&mut self, c: &mut Canvas, row: Rect, icon: &Icon, label: &str, n: usize, page: Page) {
        let hit = Hit::Nav(page);
        let badge = if n > 0 { n.to_string() } else { String::new() };
        c.nav(row, icon, label, &badge, self.st(&hit).on(self.page == page), &hit);
        self.hits.add(row, hit);
    }

    fn paint_header(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.theme();
        let title = match self.page {
            Page::History(Filter::All) => tr("History"),
            Page::History(Filter::Text) => tr("Text"),
            Page::History(Filter::Links) => tr("Links"),
            Page::History(Filter::Images) => tr("Pictures"),
            Page::History(Filter::Files) => tr("Files"),
            Page::History(Filter::Pinned) => tr("Pinned"),
            Page::Snippets => tr("Snippets"),
            Page::Settings => tr("Settings"),
        };
        let x = r.x + PAGE_PAD;
        let w = r.w - 2.0 * PAGE_PAD;
        let n = self.rows.len().to_string();
        let sub = match self.page {
            Page::History(Filter::Pinned) => tr("Kept forever. The arrows change their order.").to_string(),
            Page::History(_) if !self.query.is_empty() => fill(tr("{n} found"), &[&n]),
            Page::History(_) if self.rows.len() == 1 => tr("1 item").to_string(),
            Page::History(_) => fill(tr("{n} items, newest first"), &[&n]),
            Page::Snippets => tr("Texts you type often. Type their trigger in the panel.").to_string(),
            Page::Settings => tr("Everything stays on this PC.").to_string(),
        };
        c.page_title(x, parts::TITLE_H, w, title, &sub);
        let mut right = r.right() - PAGE_PAD;
        match self.page {
            Page::History(f) => {
                if f == Filter::All {
                    let confirm = self.confirm_clear.is_some();
                    let b = Btn::new(if confirm { tr("Click again to clear") } else { tr("Clear") }).tone(if confirm { Tone::Danger } else { Tone::Plain });
                    let bw = c.btn_w(&b);
                    self.button(c, rect(right - bw, parts::TITLE_H + 1.0, bw, parts::BTN_H), &b, Hit::Clear);
                    right -= bw + 10.0;
                }
                let sw = (r.w - 430.0).clamp(170.0, 300.0);
                let sr = rect(right - sw, parts::TITLE_H, sw, parts::FIELD_H);
                let editing = self.edit_for == Some(Field::Search);
                c.field(sr, tr("Search the history"), editing, self.st(&Hit::Search), &Hit::Search);
                c.icon(&icons::SEARCH, rect(sr.x + 13.0, sr.y + 9.0, 16.0, 16.0), t.t3);
                if !editing {
                    let (s, col) = if self.query.is_empty() { (tr("Search the history"), t.t3) } else { (self.query.as_str(), t.t1) };
                    c.text(s, rect(sr.x + 37.0, sr.y, sr.w - 47.0, sr.h), Font::Body, col, Align::Left);
                }
                self.hits.add(sr, Hit::Search);
                self.field_rects.push((Field::Search, sr));
            }
            Page::Snippets if self.draft.is_none() && !self.model.borrow().store.snippets.is_empty() => {
                let b = Btn::new(tr("New snippet")).icon(&icons::PLUS).primary();
                let bw = c.btn_w(&b);
                self.button(c, rect(right - bw, parts::TITLE_H + 1.0, bw, parts::BTN_H), &b, Hit::NewSnippet);
            }
            _ => {}
        }
    }

    /// An empty page: its icon, a title, one line, and the one button that helps.
    fn empty(&mut self, c: &mut Canvas, r: Rect, icon: &Icon, title: &str, sub: &str, button: (&str, Hit)) {
        let y = c.empty(rect(r.x, r.y, r.w, r.h * 0.86), icon, title, sub);
        let b = Btn::new(button.0).primary();
        let bw = c.btn_w(&b);
        self.button(c, rect(r.x + (r.w - bw) / 2.0, y, bw, parts::BTN_H), &b, button.1);
    }

    /// The pictures side by side (the Pictures page), or lines.
    pub fn grid(&self) -> bool {
        self.page == Page::History(Filter::Images)
    }

    /// What is said above the history: that Plume Clipboard does not start with Windows, and that only the copies of one
    /// program or site are listed.
    fn paint_notes(&mut self, c: &mut Canvas, content: Rect) {
        let t = self.theme();
        if !matches!(self.page, Page::History(_)) {
            return;
        }
        let (x, w) = (content.x + PAGE_PAD, content.w - 2.0 * PAGE_PAD);
        if self.start_banner() {
            let on = Btn::new(tr("Start with Windows")).primary();
            let bw = c.btn_w(&on);
            let words = tr("Plume Clipboard does not start with Windows: what you copy before you open it is not kept.");
            let tw = w - 48.0 - bw - 10.0 - 30.0 - 26.0;
            let th = c.text_height(words, tw, Font::Body);
            let card = rect(x, self.list_top - 4.0, w, (th + 24.0).max(56.0));
            c.card(card);
            let cy = card.y + card.h / 2.0;
            c.icon(&ic::BOARD, rect(card.x + 16.0, cy - 9.0, 18.0, 18.0), draw::accent_ink(&t));
            c.text_block(words, rect(card.x + 48.0, cy - th / 2.0, tw, th), Font::Body, t.t1);
            let no = rect(card.right() - 40.0, cy - 15.0, 30.0, 30.0);
            self.button(c, rect(no.x - 10.0 - bw, cy - parts::BTN_H / 2.0, bw, parts::BTN_H), &on, Hit::StartOn);
            self.button(c, no, &Btn::round(&icons::CLOSE, tr("Do not say it again")), Hit::StartNo);
            self.list_top = card.bottom() + 12.0;
        }
        if let Some(from) = self.only.clone() {
            let words = fill(tr("Only {name}"), &[&menu::source_name(&self.model.borrow(), &from)]);
            self.chip(c, x, self.list_top - 4.0, &words, tr("Show all"), Hit::OnlyClear);
            self.list_top += 36.0;
        }
    }

    fn paint_history(&mut self, c: &mut Canvas, content: Rect) {
        let t = self.theme();
        let area = rect(content.x, self.list_top, content.w, (content.h - self.list_top).max(1.0));
        let pinned_page = self.page == Page::History(Filter::Pinned);
        if self.rows.is_empty() {
            self.content_h = 0.0;
            let hk = self.model.borrow().hotkey.map(|h| h.label()).unwrap_or_else(|| self.model.borrow().set.hotkey.clone());
            if !self.query.is_empty() {
                self.empty(c, area, &icons::SEARCH, tr("Nothing found"), tr("Try other words."), (tr("Clear the search"), Hit::ClearSearch));
            } else if self.only.is_some() {
                self.empty(c, area, &icons::SEARCH, tr("Nothing found"), "", (tr("Show all"), Hit::OnlyClear));
            } else if pinned_page {
                self.empty(
                    c,
                    area,
                    &icons::PIN,
                    tr("No pins yet"),
                    tr("Pin an item to keep it forever: right-click it, or its pin button."),
                    (tr("Show all"), Hit::Nav(Page::History(Filter::All))),
                );
            } else {
                let sub = fill(tr("Copy something, then press {k} to paste it again."), &[&hk]);
                self.empty(c, area, &ic::BOARD, tr("Nothing copied yet"), &sub, (tr("Open the panel"), Hit::OpenPanel));
            }
            return;
        }
        let model = self.model.clone();
        let m = model.borrow();
        let now = store::now();
        // (the lines go a little past the margin: their words are under the title)
        let grid = self.grid();
        let (x, w) = if grid { (area.x + PAGE_PAD, area.w - 2.0 * PAGE_PAD) } else { (area.x + PAGE_PAD - 12.0, area.w - 2.0 * PAGE_PAD + 24.0) };
        self.place_rows(&m.store, w, Days::at(now, None));
        self.content_h = self.cells_h + 24.0;
        self.scroll = self.scroll.clamp(0.0, (self.content_h - area.h).max(0.0));
        let top = self.scroll;
        c.clip(area);
        let first = self.cells.partition_point(|k| k.r.bottom() < top);
        for i in first..self.cells.len() {
            let k = self.cells[i];
            if k.r.y - DAY_H > top + area.h {
                break;
            }
            let Some(it) = m.store.get(self.rows[i]) else { continue };
            let r = k.r.offset(x, area.y - top);
            if let Some(d) = k.day {
                c.text(&d.title(), rect(r.x + 12.0, r.y - 26.0, r.w - 24.0, 20.0), Font::SmallBold, t.t3, Align::Left);
            }
            if grid {
                self.paint_cell(c, it, r, &t, now, area, &m);
            } else {
                // (their order is changed in the whole list)
                let moves = pinned_page && self.only.is_none();
                self.paint_row(c, it, r, &t, now, (moves && i > 0, moves && i + 1 < self.rows.len()), area, &m);
            }
        }
        c.unclip();
        self.scrollbar(c, area);
    }

    pub fn scrollbar(&mut self, c: &mut Canvas, area: Rect) {
        let mut st = self.st(&Hit::Scrollbar);
        st.down |= self.drag.is_some();
        if let Some(r) = c.scroll_bar(area, self.content_h, self.scroll, st, &Hit::Scrollbar) {
            self.hits.add(r, Hit::Scrollbar);
        }
    }

    /// The buttons of an item, from the right edge at `x`; returns where they start.
    #[allow(clippy::too_many_arguments)]
    fn paint_buttons(&mut self, c: &mut Canvas, it: &Item, mut x: f32, cy: f32, all: bool, (up, down): (bool, bool), area: Rect) -> f32 {
        let id = it.id;
        let shown = self.reveal.shown(id);
        let mut list: Vec<(&Icon, &str, Hit, bool)> = vec![];
        if all {
            list.push((&icons::TRASH, tr("Delete"), Hit::RowDelete(id), false));
            list.push((&icons::COPY, tr("Copy"), Hit::RowCopy(id), false));
            list.push((&icons::PIN, if it.pin.is_some() { tr("Unpin") } else { tr("Pin") }, Hit::RowPin(id), it.pin.is_some()));
            if it.can_open() {
                let words = if it.kind == Kind::Link { tr("Open the link") } else { tr("Show in its folder") };
                list.push((&ic::OPEN, words, Hit::RowOpen(id), false));
            }
            if it.kind == Kind::Image {
                list.push((&ic::READ, tr("Copy its text"), Hit::RowText(id), false));
            }
            if it.kind == Kind::Text && it.secret.is_none() && it.text.len() <= 100_000 {
                list.push((&ic::SNIPPET, tr("Make a snippet of it"), Hit::RowSnippet(id), false));
            }
        }
        if down {
            list.push((&ic::ARROW_DOWN, tr("Move down"), Hit::RowDown(id), false));
        }
        if up {
            list.push((&ic::ARROW_UP, tr("Move up"), Hit::RowUp(id), false));
        }
        if it.secret.is_some() {
            let icon = if shown { &ic::EYE_OFF } else { &ic::EYE };
            list.push((icon, tr("Hold to show it"), Hit::RowReveal(id), shown));
        }
        for (icon, name, hit, on) in list {
            x -= 32.0;
            let r = rect(x, cy - 15.0, 30.0, 30.0);
            c.btn(r, &Btn::round(icon, name), self.st(&hit).on(on), &hit);
            if !r.intersect(&area).is_empty() {
                self.hits.add(r.intersect(&area), hit);
            }
        }
        x
    }

    /// The pointer or the arrow keys are on this item.
    fn lit(&self, id: u64) -> (bool, bool) {
        (self.hover.as_ref().and_then(Hit::item) == Some(id), self.sel == Some(id))
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_row(&mut self, c: &mut Canvas, it: &Item, r: Rect, t: &Theme, now: u64, moves: (bool, bool), area: Rect, m: &crate::model::Model) {
        let (hot, sel) = self.lit(it.id);
        let shown = self.reveal.shown(it.id);
        let (title, sub) = words(it, now, m.set.secret_secs(), shown);
        let hit = Hit::Row(it.id);
        let mut st = self.st(&hit).on(sel);
        st.hot = hot;
        let stop = self.sel.map_or(self.rows.first() == Some(&it.id), |s| s == it.id);
        c.list_row(rect(r.x, r.y + 1.0, r.w, r.h - 2.0), &title, st, stop, &hit);
        self.hits.add(r.intersect(&area), hit);
        let cy = r.y + r.h / 2.0;
        let til = rect(r.x + 12.0, cy - 22.0, 44.0, 44.0);
        tile(c, t, it, til, &m.dir);
        self.drawn.insert(it.id);
        self.on_screen.push(it.id);
        // on the right: where it comes from and when; its buttons under the pointer
        let right = if hot || sel {
            self.paint_buttons(c, it, r.right() - 10.0, cy, true, moves, area)
        } else {
            let mut edge = r.right() - 12.0;
            if it.secret.is_some() || moves.0 || moves.1 {
                edge = self.paint_buttons(c, it, r.right() - 10.0, cy, false, moves, area) - 6.0;
            }
            let o = m.origin(&it.app);
            let from = draw::origin_words(&o, &it.site);
            let nw = (c.text_width(&from, Font::Small).ceil() + 24.0).min(if it.site.is_empty() { 200.0 } else { (r.w * 0.42).min(300.0) });
            draw::origin(c, &o, &from, rect(edge - nw + if o.icon.is_none() { 22.0 } else { 0.0 }, cy - 20.0, nw, 20.0), t.t2);
            let time = when(it, now);
            let tw = c.text_width(&time, Font::Small).ceil() + 2.0;
            c.text(&time, rect(edge - tw, cy, tw, 20.0), Font::Small, t.t3, Align::Right);
            let mut left = edge - nw.max(tw);
            if it.pin.is_some() {
                c.icon(&icons::PIN, rect(left - 28.0, cy - 7.0, 14.0, 14.0), draw::accent_ink(t));
                left -= 30.0;
            }
            left
        };
        let tx = til.right() + 14.0;
        let tw = (right - tx - 16.0).max(40.0);
        let ink = if it.kind == Kind::Link && it.secret.is_none() { draw::accent_ink(t) } else { t.t1 };
        c.text(&title, rect(tx, cy - 20.0, tw, 20.0), Font::BodyBold, ink, Align::Left);
        let draw_sub = |c: &mut Canvas| c.text(&sub, rect(tx, cy, tw, 20.0), Font::Small, if shown { t.t1 } else { t.t2 }, Align::Left);
        // (a value shown for a moment is not read aloud)
        if shown { c.secret(draw_sub) } else { draw_sub(c) }
    }

    /// A picture of the Pictures page.
    #[allow(clippy::too_many_arguments)]
    fn paint_cell(&mut self, c: &mut Canvas, it: &Item, r: Rect, t: &Theme, now: u64, area: Rect, m: &crate::model::Model) {
        let (hot, sel) = self.lit(it.id);
        let hit = Hit::Row(it.id);
        let mut st = self.st(&hit).on(sel);
        st.hot = hot;
        let (title, sub) = words(it, now, 0, false);
        let stop = self.sel.map_or(self.rows.first() == Some(&it.id), |s| s == it.id);
        c.card(r);
        c.list_row(r, &format!("{title} {sub}"), st, stop, &hit);
        self.hits.add(r.intersect(&area), hit);
        let frame = rect(r.x + 8.0, r.y + 8.0, r.w - 16.0, r.h - 64.0);
        c.fill_round(frame, 9.0, t.fill);
        picture(c, it, frame.inset(4.0), &m.dir);
        self.drawn.insert(it.id);
        self.on_screen.push(it.id);
        let y = frame.bottom() + 8.0;
        c.text(&sub, rect(r.x + 12.0, y, r.w - 24.0, 18.0), Font::SmallBold, t.t1, Align::Left);
        if hot || sel {
            self.paint_buttons(c, it, r.right() - 8.0, r.bottom() - 19.0, true, (false, false), area);
        }
        let o = m.origin(&it.app);
        let time = ago(it.at, now);
        let keep = if hot || sel { 132.0 } else { 0.0 };
        let used = draw::origin(c, &o, if it.site.is_empty() { &o.name } else { &it.site }, rect(r.x + 12.0, y + 20.0, (r.w - 24.0 - keep) * 0.6, 20.0), t.t2);
        if keep == 0.0 {
            c.text(&time, rect(r.x + 12.0 + used + 8.0, y + 20.0, (r.w - 32.0 - used).max(0.0), 20.0), Font::Small, t.t3, Align::Right);
        }
    }

    fn paint_snippets(&mut self, c: &mut Canvas, content: Rect) {
        let t = self.theme();
        let area = rect(content.x, LIST_TOP, content.w, content.h - LIST_TOP);
        if self.draft.is_some() {
            self.paint_editor(c, area);
            return;
        }
        let snippets = self.model.borrow().store.snippets.clone();
        if snippets.is_empty() {
            self.content_h = 0.0;
            self.empty(
                c,
                area,
                &ic::SNIPPET,
                tr("No snippets yet"),
                tr("Save a text you type often, with a trigger like ;sig."),
                (tr("New snippet"), Hit::NewSnippet),
            );
            return;
        }
        let (x, w) = (area.x + PAGE_PAD - 12.0, area.w - 2.0 * PAGE_PAD + 24.0);
        let mut y = area.y - self.scroll;
        c.clip(area);
        for s in &snippets {
            let r = rect(x, y, w, ROW_H);
            y += ROW_H;
            if r.bottom() < area.y || r.y > area.bottom() {
                continue;
            }
            let hit = Hit::Snippet(s.id);
            c.row(rect(r.x, r.y + 1.0, r.w, r.h - 2.0), &s.name, self.st(&hit), &hit);
            self.hits.add(r.intersect(&area), hit);
            let cy = r.y + r.h / 2.0;
            let til = rect(r.x + 12.0, cy - 22.0, 44.0, 44.0);
            c.fill_round(til, 10.0, t.fill);
            c.icon(&ic::SNIPPET, til.centered(18.0, 18.0), t.t2);
            let x0 = til.right() + 14.0;
            let nw = c.text_width(&s.name, Font::BodyBold).ceil().min(w * 0.5) + 2.0;
            c.text(&s.name, rect(x0, cy - 20.0, nw, 20.0), Font::BodyBold, t.t1, Align::Left);
            if !s.trigger.is_empty() {
                c.badge(x0 + nw + 10.0, cy - 10.0, &s.trigger, t.accent);
            }
            let (first, rest) = first_line(&s.text);
            c.text(format!("{first} {rest}").trim(), rect(x0, cy, r.right() - x0 - 16.0, 20.0), Font::Small, t.t2, Align::Left);
        }
        c.unclip();
        self.content_h = y + self.scroll - area.y + 24.0;
        self.scrollbar(c, area);
    }

    /// A field of the window, drawn (Windows' own sits on it while it is typed in).
    pub fn field(&mut self, c: &mut Canvas, f: Field, r: Rect, name: &str, value: &str, placeholder: &str) {
        let t = self.theme();
        let on = self.edit_for == Some(f);
        let hit = Hit::Field(f);
        c.field(r, name, on, self.st(&hit), &hit);
        if !on {
            let (s, col) = if value.is_empty() { (placeholder, t.t3) } else { (value, t.t1) };
            if f == Field::Body {
                let q = rect(r.x + 13.0, r.y + 9.0, r.w - 26.0, r.h - 18.0);
                c.clip(q);
                c.text_block(s, q, Font::Body, col);
                c.unclip();
            } else {
                c.text(s, rect(r.x + 13.0, r.y, r.w - 26.0, r.h), Font::Body, col, Align::Left);
            }
        }
        self.hits.add(r, hit);
        self.field_rects.push((f, r));
    }

    fn paint_editor(&mut self, c: &mut Canvas, area: Rect) {
        let t = self.theme();
        let d = self.draft.clone().unwrap_or_default();
        let x = area.x + PAGE_PAD;
        let w = (area.w - 2.0 * PAGE_PAD).min(720.0);
        let mut y = area.y + 2.0;
        let label = |c: &mut Canvas, s: &str, y: f32| c.text(s, rect(x, y, w, 18.0), Font::SmallBold, t.t2, Align::Left);
        label(c, tr("Name"), y);
        self.field(c, Field::Name, rect(x, y + 22.0, w, parts::FIELD_H), tr("Name"), &d.name, tr("Signature"));
        y += 72.0;
        label(c, tr("Trigger"), y);
        self.field(c, Field::Trigger, rect(x, y + 22.0, 200.0, parts::FIELD_H), tr("Trigger"), &d.trigger, ";sig");
        c.text(tr("Type it in the panel to find this snippet."), rect(x + 214.0, y + 22.0, w - 214.0, parts::FIELD_H), Font::Small, t.t3, Align::Left);
        y += 72.0;
        label(c, tr("Text"), y);
        let body_h = (area.bottom() - y - 104.0).clamp(120.0, 340.0);
        self.field(c, Field::Body, rect(x, y + 22.0, w, body_h), tr("Text"), &d.text, tr("What the snippet pastes"));
        y += body_h + 40.0;
        let save = Btn::new(tr("Save")).primary();
        let bw = c.btn_w(&save);
        self.button(c, rect(x, y, bw, parts::BTN_H), &save, Hit::Save);
        let cancel = Btn::new(tr("Cancel"));
        let cw = c.btn_w(&cancel);
        self.button(c, rect(x + bw + 10.0, y, cw, parts::BTN_H), &cancel, Hit::Cancel);
        if d.id.is_some() {
            let del = Btn::new(tr("Delete")).icon(&icons::TRASH);
            let dw = c.btn_w(&del);
            self.button(c, rect(x + w - dw, y, dw, parts::BTN_H), &del, Hit::DeleteSnippet);
        }
        c.text(tr("Ctrl+Enter saves."), rect(x + bw + cw + 24.0, y, 200.0, parts::BTN_H), Font::Small, t.t3, Align::Left);
        self.content_h = 0.0;
    }

    /// The question asked: before a sensitive item is pinned, before a limit takes items away.
    fn paint_dialog(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(dialog) = self.dialog else { return };
        let t = self.theme();
        let (icon, title, body, ok) = match dialog {
            Dialog::Pin(id) => {
                let kind = self.model.borrow().store.get(id).and_then(|i| i.secret);
                let Some(kind) = kind else {
                    self.dialog = None;
                    return;
                };
                let body = fill(tr("This item ({kind}) will be kept forever instead of a short time. It stays hidden and sealed."), &[secret_label(kind)]);
                (secret_icon(kind), tr("Pin this sensitive item?"), body, Btn::new(tr("Pin it")).primary())
            }
            Dialog::Lower { limit, to, gone } => {
                let args = [gone.to_string(), settings_view::limit_label(limit, to)];
                let body = fill(
                    tr("Items removed now: {n}, the oldest ones, and they cannot come back. New limit: {limit}. Pinned items and snippets stay."),
                    &[&args[0], &args[1]],
                );
                (&icons::TRASH, tr("Remove what is over this limit?"), body, Btn::new(tr("Remove them")).tone(Tone::Danger))
            }
        };
        let (dw, inner) = (440.0, 440.0 - 48.0);
        let bh = c.text_height(&body, inner, Font::Body);
        self.hits.add(rect(0.0, 0.0, w, h), Hit::Scrim);
        let b = c.sheet(w, h, dw, 28.0 + 30.0 + 12.0 + bh + 26.0 + parts::BTN_H + 24.0, &"question");
        let x = b.x + 24.0;
        c.icon(icon, rect(x, b.y + 33.0, 20.0, 20.0), t.t2);
        c.text(title, rect(x + 32.0, b.y + 28.0, inner - 32.0, 30.0), Font::Large, t.t1, Align::Left);
        c.text_block(&body, rect(x, b.y + 70.0, inner, bh), Font::Body, t.t2);
        let by = b.bottom() - 24.0 - parts::BTN_H;
        let cancel = Btn::new(tr("Cancel"));
        let (ow, cw) = (c.btn_w(&ok), c.btn_w(&cancel));
        self.button(c, rect(b.right() - 24.0 - ow - 10.0 - cw, by, cw, parts::BTN_H), &cancel, Hit::DialogCancel);
        self.button(c, rect(b.right() - 24.0 - ow, by, ow, parts::BTN_H), &ok, Hit::DialogOk);
    }

    fn paint_toast(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some((text, _)) = self.toast.clone() else { return };
        if self.toast_undo {
            let st = self.st(&Hit::Undo);
            let (r, u) = c.toast_act(w, h, None, &text, tr("Undo"), st, &Hit::Toast, &Hit::Undo);
            self.hits.add(r, Hit::Toast);
            self.hits.add(u, Hit::Undo);
        } else {
            let r = c.toast(w, h, None, &text, &Hit::Toast);
            self.hits.add(r, Hit::Toast);
        }
    }

    /// A chip of a list, with the cross that takes it out (`tip`: what the cross does).
    pub fn chip(&mut self, c: &mut Canvas, x: f32, y: f32, words: &str, tip: &str, hit: Hit) {
        let t = self.theme();
        let r = rect(x, y, Self::chip_w(c, words), 30.0);
        c.fill_round(r, 15.0, t.fill);
        c.text(words, rect(r.x + 13.0, r.y, r.w - 42.0, r.h), Font::Small, t.t1, Align::Left);
        let q = rect(r.right() - 27.0, r.y + 3.0, 24.0, 24.0);
        let st = self.st(&hit);
        if st.hot {
            c.fill_round(q, 12.0, t.fill2);
        }
        c.icon(&icons::CLOSE, q.centered(10.0, 10.0), if st.hot { t.t1 } else { t.t2 });
        c.note_tip(q, Role::Button, tip, st, &hit);
        self.hits.add(q, hit);
    }

    pub fn chip_w(c: &mut Canvas, words: &str) -> f32 {
        c.text_width(words, Font::Small).ceil() + 44.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_copy_says() {
        crate::i18n::set("en");
        let w = |it: &Item| words(it, 1000, 3600, false);
        let s = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(w(&Item::text("\n  Hello   there \r\n\tsecond line\nthird", Kind::Text)), s("Hello there", "second line third"));
        assert_eq!(w(&Item::text("one line", Kind::Text)), s("one line", "8 characters"));
        assert_eq!(w(&Item::text("https://www.example.com/a/b?c=1", Kind::Link)), s("example.com", "/a/b?c=1"));
        assert_eq!(w(&Item::text("https://example.com/", Kind::Link)), s("example.com", "https://example.com/"));
        assert_eq!(w(&Item::files(vec![r"C:\a\x.txt".into(), r"C:\a\y.txt".into()])), s("x.txt, y.txt", "2 files  ·  C:\\a"));
        // a sensitive copy says neither its text nor its length
        let mut it = Item { secret: Some(Secret::Password), at: 1000, ..Item::text("Gx7#kLm2pQ", Kind::Text) };
        let (title, sub) = w(&it);
        assert!(title == "Password" && !sub.contains("Gx7") && sub.contains("60 min"), "{title} {sub}");
        assert_eq!(words(&it, 1000, 3600, true).1, "Gx7#kLm2pQ");
        it.pin = Some(0);
        assert!(w(&it).1.ends_with("hidden"));
        // a huge copy is not read whole
        let huge = Item::text(&"word ".repeat(1_000_000), Kind::Text);
        assert!(w(&huge).0.len() < 300);
    }

    #[test]
    fn places_by_day_and_side_by_side() {
        // Monday 12 January 1970 at 0:00, in the time of London
        let today = 11 * 86_400;
        let at = [today + 50, today + 10, today - 100, today - 86_401, today - 900_000];
        let days = Days { today, yesterday: today - 86_400, year: 1970, zone: Some(TIME_ZONE_INFORMATION::default()) };
        let (v, h) = cells(&at, 500.0, days, true, false);
        let want = [Some(Day::Today), None, Some(Day::Yesterday), Some(Day::Week(5)), Some(Day::Date(1, 1, None))];
        assert_eq!(v.iter().map(|k| k.day).collect::<Vec<_>>(), want);
        assert!(v.windows(2).all(|k| k[0].r.bottom() <= k[1].r.y) && h == v[4].r.bottom());
        // the pins have no day
        assert!(cells(&at, 500.0, days, false, false).0.iter().all(|k| k.day.is_none()));
        // side by side: three in a row, inside the width
        let (v, h) = cells(&at, 660.0, days, true, true);
        assert_eq!(columns(660.0), 3);
        assert!(v[0].r.y == v[2].r.y && v[3].r.y > v[0].r.bottom() && (v[2].r.right() - 660.0).abs() < 0.01 && h == v[4].r.bottom());
        assert_eq!(columns(50.0), 1);
        assert_eq!(cells(&[], 660.0, days, true, true).1, 0.0);
    }

    /// The days start at midnight, the two days of the year the clock changes too (they have 23 and 25 hours), and so do
    /// the days after them.
    #[test]
    fn days_start_at_midnight() {
        let on = |month, hour| SYSTEMTIME { wMonth: month, wDayOfWeek: 0, wDay: 5, wHour: hour, ..Default::default() };
        // Paris: one hour more from the last Sunday of March at 2:00 to the last one of October at 3:00
        let paris = TIME_ZONE_INFORMATION { Bias: -60, StandardDate: on(10, 3), DaylightDate: on(3, 2), DaylightBias: -60, ..Default::default() };
        let hour = 3600;
        let both = |d: Days| (d.today, d.yesterday);
        // 2026-03-28, 03-29 and 03-30 at 0:00 in Paris, then 10-24, 10-25 and 10-26
        let spring = [1_774_652_400, 1_774_738_800, 1_774_738_800 + 23 * hour];
        let autumn = [1_792_792_800, 1_792_879_200, 1_792_879_200 + 25 * hour];
        for [before, change, after] in [spring, autumn] {
            let long = after - change;
            for past in [0, hour / 2, 3 * hour + hour / 2, 10 * hour, long - hour / 2, long - 1] {
                assert_eq!(both(Days::at(change + past, Some(paris))), (change, before), "{past} s after midnight");
            }
            for past in [0, hour / 2, 23 * hour + hour / 2] {
                assert_eq!(both(Days::at(after + past, Some(paris))), (after, change));
            }
        }
        // the days before, across the change of the clock: each its name, then its date, and its year if it is another one
        crate::i18n::set("en");
        let now = Days::at(autumn[2] + 12 * hour, Some(paris));
        let title = |at: u64| now.of(at).0.title();
        assert_eq!((title(autumn[2] + 1), title(autumn[1]), title(autumn[0])), ("Today".into(), "Yesterday".into(), "Saturday".into()));
        assert_eq!((title(autumn[2] - 6 * 24 * hour), title(autumn[2] - 7 * 24 * hour)), ("Tuesday".into(), "October 19".into()));
        assert_eq!(title(autumn[2] - 365 * 24 * hour), "October 26, 2025");
        let (day, range) = now.of(autumn[0] + 5 * hour);
        assert_eq!((day, range), (Day::Week(5), autumn[0]..autumn[1]));
        // this PC's own time zone
        let now = store::now();
        let d = Days::at(now, None);
        assert!(d.today <= now && now - d.today < 25 * hour && (23 * hour..=25 * hour).contains(&(d.today - d.yesterday)));
    }
}
