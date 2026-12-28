//! Today: one line per installed app that has something to say now (the song playing, the next event, the last
//! backup, the free space…), happening now first, then coming up, then earlier. Nothing goes online: each app writes
//! a small `today.json` in its own folder (`plume_ui::today`), and the hub reads them while this page shows, every
//! few seconds on a thread of its own, and not at all when the page is hidden or the window minimized.
//!
//! The words are the hub's ("Last played", "In 45 min"), in the hub's language; the texts are the apps' (a song's
//! title, an event's name). A click opens the app, with the argument its line gives (never a switch).

use super::today_core::{self as core, Phase, Row, Snapshot, What};
use super::{Page, i18n::fill, rows::GROUP, tr};
use crate::{
    apps::{self, ALL, App},
    ui::{Hub, Id, SUITE_LOGO, Tab, Upd},
};
use plume_ui::{
    Align, Btn, Canvas, Color, Cx, Font, Rect,
    lang::Lang,
    parts, rect,
    today::{Kind, When},
};
use serde_json::{Value, json};
use std::{
    any::Any,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// How often the folders are read again while the page shows.
const POLL: Duration = Duration::from_secs(3);
const ROW_H: f32 = 62.0;
/// The place of the empty day's button (the others are the rows).
const APPS: u16 = 9_000;

/// What a row says, in the hub's language.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Words {
    pub top: String,
    pub sub: String,
    pub when: String,
    /// The warning word, on a small pill ("Low space", "Failed", "Reminder").
    pub badge: Option<&'static str>,
    pub progress: Option<f32>,
}

#[derive(Default)]
pub struct Today {
    snap: Option<Snapshot>,
    rows: Vec<Row>,
    words: Vec<Words>,
    /// The watching thread runs while this is false (Some); it stops when it is set.
    stop: Option<Arc<AtomicBool>>,
    /// The last line clicked: the app and the argument it was opened with (also when the tests open nothing).
    opened: Option<(&'static str, Option<String>)>,
    /// Readings taken so far (the tests check that none is taken while the page is hidden).
    reads: u64,
}

impl Today {
    pub fn new() -> Today {
        Today::default()
    }

    /// Starts the watching thread, unless it runs.
    fn watch(&mut self, hub: &Hub) {
        if self.stop.as_ref().is_some_and(|s| !s.load(Ordering::Relaxed)) {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = Some(stop.clone());
        let sender = hub.win.sender();
        std::thread::spawn(move || {
            loop {
                let snap = core::gather();
                let flag = stop.clone();
                let sent = sender.send(move |h, cx| {
                    let Some(hub) = h.as_any().downcast_mut::<Hub>() else { return };
                    // hidden, or minimized: no more reading until the page comes back (`shown`)
                    if hub.page_now() != Some(super::TODAY) || hub.win.is_minimized() {
                        flag.store(true, Ordering::Relaxed);
                        return;
                    }
                    let changed = hub.with_page(super::TODAY, cx, |page, hub, _| page.as_any().downcast_mut::<Today>().is_some_and(|t| t.take(snap, hub)));
                    if changed == Some(true) {
                        cx.repaint();
                    }
                });
                if !sent {
                    return;
                }
                std::thread::sleep(POLL);
                if stop.load(Ordering::Relaxed) {
                    return;
                }
            }
        });
    }

    /// A new reading: the rows again. True when what the page says changed.
    fn take(&mut self, snap: Snapshot, hub: &Hub) -> bool {
        self.snap = Some(snap);
        self.reads += 1;
        self.judge(hub)
    }

    fn judge(&mut self, hub: &Hub) -> bool {
        let Some(snap) = &self.snap else { return false };
        let update = match &hub.upd {
            Upd::Available(v) => Some(What::Update(v.clone(), None)),
            Upd::Downloading(v, p) => Some(What::Update(v.clone(), Some(*p))),
            Upd::Installing => Some(What::Update(String::new(), Some(100))),
            Upd::UpToDate | Upd::Done => Some(What::UpToDate),
            _ => None,
        };
        let rows = core::rows(snap, &hub.installed, update);
        let words: Vec<Words> = rows.iter().map(|r| words(r, snap.now, snap.offset)).collect();
        let changed = rows != self.rows || words != self.words;
        self.rows = rows;
        self.words = words;
        changed
    }

    fn open(&mut self, app: App, arg: Option<String>, hub: &mut Hub, cx: &mut Cx) {
        self.opened = Some((app.key(), arg.clone()));
        // the tests see what would open, and nothing starts
        if cfg!(feature = "test-hook") && std::env::var_os("PLUME_SUITE_NO_LAUNCH").is_some() {
            return;
        }
        let mut cmd = std::process::Command::new(app.exe());
        if let Some(a) = &arg {
            cmd.arg(a);
        }
        if let Err(e) = cmd.current_dir(apps::install_dir()).spawn() {
            let s = hub.s;
            hub.say(crate::i18n::fill(s.failed, &[("e", &e.to_string())]), cx);
        }
    }
}

// ───────────────────────── words ─────────────────────────

/// "14:30", or "2:30 PM" in English.
fn clock(h: u32, m: u32) -> String {
    if plume_ui::lang::current() == Lang::En {
        format!("{}:{m:02} {}", if h.is_multiple_of(12) { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
    } else {
        format!("{h}:{m:02}")
    }
}

/// A moment said relative to now: "5 min ago", "In 2 h", "Tomorrow at 9:00".
pub fn moment(at: i64, now: i64, offset: i64) -> String {
    let n = |k: u32| k.to_string();
    match plume_ui::today::when(at, now, offset) {
        When::Now if at <= now => tr("Just now").to_string(),
        When::Now => tr("Now").to_string(),
        When::MinAgo(k) => fill(tr("{n} min ago"), &[("n", &n(k))]),
        When::HoursAgo(k) => fill(tr("{n} h ago"), &[("n", &n(k))]),
        When::Yesterday(h, m) => fill(tr("Yesterday at {t}"), &[("t", &clock(h, m))]),
        When::DaysAgo(k) => fill(tr("{n} days ago"), &[("n", &n(k))]),
        When::InMin(k) => fill(tr("In {n} min"), &[("n", &n(k))]),
        When::InHours(k) => fill(tr("In {n} h"), &[("n", &n(k))]),
        When::TodayAt(h, m) => fill(tr("Today at {t}"), &[("t", &clock(h, m))]),
        When::TomorrowAt(h, m) => fill(tr("Tomorrow at {t}"), &[("t", &clock(h, m))]),
        When::InDays(k) => fill(tr("In {n} days"), &[("n", &n(k))]),
    }
}

/// "38 GB", "7.5 GB" ("7,5 Go" in French, "7,5 GB" in German).
fn size(bytes: u64) -> String {
    let gb = bytes as f64 / (1u64 << 30) as f64;
    let s = if gb >= 10.0 {
        format!("{gb:.0} GB")
    } else if gb >= 1.0 {
        format!("{gb:.1} GB")
    } else {
        format!("{:.0} MB", bytes as f64 / (1u64 << 20) as f64)
    };
    plume_ui::lang::size(plume_ui::lang::current(), &s)
}

/// "Tomorrow at 9:00" in the middle of a sentence.
fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_lowercase().chain(c).collect()).unwrap_or_default()
}

/// "word · data" (only the word when there is no data).
fn with(word: &str, data: &str) -> String {
    if data.is_empty() { word.to_string() } else { format!("{word} · {data}") }
}

fn percent(p: Option<f32>) -> String {
    format!("{}%", (p.unwrap_or(0.0) * 100.0).round() as u32)
}

/// What a row says (the hub's words around the app's data).
pub fn words(row: &Row, now: i64, offset: i64) -> Words {
    let at = |t: Option<i64>| t.map(|t| moment(t, now, offset)).unwrap_or_default();
    let mut w = Words::default();
    match &row.what {
        What::App(l) => {
            w.top = l.title.clone();
            w.progress = l.progress;
            match l.kind {
                Kind::MusicPlaying => w.sub = with(tr("Playing now"), &l.text),
                Kind::MusicPaused => {
                    w.sub = with(tr("Paused"), &l.text);
                    w.when = at(l.at);
                }
                Kind::MusicPlayed => {
                    w.sub = with(tr("Last played"), &l.text);
                    w.when = at(l.at);
                }
                Kind::CalendarEvent => {
                    let start = l.at.unwrap_or(now);
                    let today = (start + offset).div_euclid(86_400) == (now + offset).div_euclid(86_400);
                    if start <= now {
                        // the end's time of day, when it is today
                        let day = |t: i64| (t + offset).div_euclid(86_400);
                        let end = l.until.filter(|e| day(*e) == day(now)).map(|e| (e + offset).rem_euclid(86_400));
                        w.sub = match end {
                            Some(s) if !l.all_day => fill(tr("Happening now, until {t}"), &[("t", &clock((s / 3600) as u32, (s % 3600 / 60) as u32))]),
                            _ if l.all_day => tr("Today, all day").to_string(),
                            _ => tr("Happening now").to_string(),
                        };
                    } else if l.all_day {
                        w.sub = (if today { tr("Today, all day") } else { tr("Tomorrow, all day") }).to_string();
                    } else {
                        w.sub = tr("Next event").to_string();
                        w.when = at(Some(start));
                    }
                    if row.warn {
                        w.badge = Some(tr("Reminder"));
                    }
                }
                Kind::BackupRunning => w.sub = fill(tr("Backing up… {p}"), &[("p", &percent(l.progress))]),
                Kind::BackupDone => {
                    let word = if l.ok == Some(false) { tr("Last backup failed") } else { tr("Last backup") };
                    w.sub = match l.next.filter(|n| *n > now) {
                        Some(n) => format!("{word} · {}", fill(tr("next: {when}"), &[("when", &lower_first(&moment(n, now, offset)))])),
                        None => word.to_string(),
                    };
                    w.when = at(l.at);
                    if l.ok == Some(false) {
                        w.badge = Some(tr("Failed"));
                    }
                }
                Kind::MailUnread => {
                    let n = l.n.unwrap_or(0);
                    w.top = if n == 1 { tr("1 unread message").to_string() } else { fill(tr("{n} unread messages"), &[("n", &n.to_string())]) };
                    w.sub = tr("In your inboxes").to_string();
                }
                Kind::DropReceived => {
                    w.sub = if l.text.is_empty() { tr("Received").to_string() } else { fill(tr("Received from {device}"), &[("device", &l.text)]) };
                    w.when = at(l.at);
                }
                Kind::ViewerConnected => {
                    if w.top.is_empty() {
                        w.top = tr("A device").to_string();
                    }
                    w.sub = tr("Connected to this PC").to_string();
                    w.when = at(l.at);
                }
                Kind::NotepadUnsaved => {
                    let n = l.n.unwrap_or(0);
                    w.top = if n == 1 { tr("1 note not saved yet").to_string() } else { fill(tr("{n} notes not saved yet"), &[("n", &n.to_string())]) };
                    w.sub = tr("Kept safe until you save them").to_string();
                }
                Kind::CutExporting => w.sub = fill(tr("Exporting… {p}"), &[("p", &percent(l.progress))]),
                Kind::CutExported => {
                    w.sub = (if l.ok == Some(false) { tr("Export failed") } else { tr("Exported") }).to_string();
                    w.when = at(l.at);
                    if l.ok == Some(false) {
                        w.badge = Some(tr("Failed"));
                    }
                }
                Kind::ConvertRunning => {
                    let p = fill(tr("Converting… {p}"), &[("p", &percent(l.progress))]);
                    w.sub = match l.n.unwrap_or(0) {
                        0 => p,
                        n => format!("{p} · {}", fill(tr("{n} waiting"), &[("n", &n.to_string())])),
                    };
                }
                Kind::ConvertDone => {
                    w.sub = (if l.ok == Some(false) { tr("Conversion failed") } else { tr("Converted") }).to_string();
                    w.when = at(l.at);
                    if l.ok == Some(false) {
                        w.badge = Some(tr("Failed"));
                    }
                }
            }
        }
        What::Disk { free, total, drive, low } => {
            w.top = fill(tr("{size} free on {drive}"), &[("size", &size(*free)), ("drive", drive)]);
            w.sub = if *low { tr("Your system disk is almost full: Plume Clean can free space") } else { tr("Free space on the system disk") }.to_string();
            w.progress = Some((1.0 - *free as f64 / (*total).max(1) as f64) as f32);
            if *low {
                w.badge = Some(tr("Low space"));
            }
        }
        What::Update(v, p) => {
            let v = v.trim_start_matches('v');
            w.top = if v.is_empty() { tr("Updating Plume Suite").to_string() } else { fill(tr("Plume Suite {v} is available"), &[("v", v)]) };
            w.sub = match p {
                None => tr("Open Apps to update everything at once").to_string(),
                Some(p) => fill(tr("Downloading… {p}"), &[("p", &format!("{p}%"))]),
            };
            w.progress = p.map(|p| p as f32 / 100.0);
        }
        What::UpToDate => {
            w.top = tr("Everything is up to date").to_string();
            w.sub = format!("Plume Suite {}", plume_update::SUITE_VERSION);
        }
    }
    w
}

/// `s` cut with "…" to fit `w`.
fn fit(c: &mut Canvas, s: &str, font: Font, w: f32) -> String {
    if c.text_width(s, font) <= w {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let t: String = chars[..mid].iter().collect::<String>() + "…";
        if c.text_width(&t, font) <= w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>().trim_end().to_string() + "…"
}

impl Today {
    /// One row: the app's logo, its two lines, the moment on the right (under the lines when narrow), a progress bar.
    fn paint_row(&mut self, hub: &mut Hub, c: &mut Canvas, i: usize, r: Rect) {
        let t = hub.theme.clone();
        let row = &self.rows[i];
        let w = self.words[i].clone();
        let n = i as u16;
        if !matches!(row.what, What::UpToDate) {
            c.row(r, &format!("{}, {}", w.top, w.sub), hub.page_st(n), &Id::Page(n));
            hub.page_hit(r, n);
        }
        let logo = row.app.unwrap_or(SUITE_LOGO);
        hub.logo(c, logo, rect(r.x + 10.0, r.y + (r.h - 36.0) / 2.0, 36.0, 36.0));
        let x = r.x + 10.0 + 36.0 + 14.0;
        let right = r.right() - 12.0;
        // the moment on the right when there is room for it and the lines, else at the end of the second line
        let when_w = if w.when.is_empty() { 0.0 } else { c.text_width(&w.when, Font::Small).ceil() + 4.0 };
        let side = when_w > 0.0 && right - x - when_w - 16.0 >= 180.0;
        let text_w = (right - x - if side { when_w + 16.0 } else { 0.0 }).max(40.0);
        let warn = if matches!(&row.what, What::App(l) if l.ok == Some(false)) { t.red } else { t.orange };
        let ink = parts::readable(warn, if t.dark { Color::hex(0x242426) } else { Color::hex(0xffffff) });
        // first line, and the warning word after it when it fits
        let badge_w = w.badge.map_or(0.0, |b| c.text_width(b, Font::SmallBold).ceil() + 16.0);
        let top_room = if badge_w > 0.0 && text_w - badge_w - 8.0 >= 80.0 { text_w - badge_w - 8.0 } else { text_w };
        let top = fit(c, &w.top, Font::BodyBold, top_room);
        let ty = r.y + (r.h - if w.progress.is_some() { 49.0 } else { 40.0 }) / 2.0;
        c.text(&top, rect(x, ty, top_room + 2.0, 20.0), Font::BodyBold, t.t1, Align::Left);
        if let Some(b) = w.badge
            && top_room < text_w
        {
            let bx = x + c.text_width(&top, Font::BodyBold) + 8.0;
            c.badge(bx, ty + 10.0, b, warn);
        }
        let sub = if side || w.when.is_empty() { w.sub.clone() } else { with(&w.sub, &w.when) };
        let sub = fit(c, &sub, Font::Small, text_w);
        c.text(&sub, rect(x, ty + 22.0, text_w + 2.0, 18.0), Font::Small, if row.warn { ink } else { t.t2 }, Align::Left);
        if side {
            c.text(&w.when, rect(right - when_w, ty + 1.0, when_w, 18.0), Font::Small, t.t3, Align::Right);
        }
        if let Some(p) = w.progress {
            let bar = rect(x, ty + 45.0, (right - x).max(20.0), 4.0);
            if row.warn {
                c.fill_round(bar, 2.0, t.fill2);
                c.fill_round(rect(bar.x, bar.y, bar.w * p.clamp(0.0, 1.0), bar.h), 2.0, warn);
            } else {
                c.progress(bar, p, &("today", i));
            }
        }
    }
}

impl Page for Today {
    fn shown(&mut self, hub: &mut Hub, _cx: &mut Cx) {
        // what is installed or the update may have changed since the last reading
        self.judge(hub);
        self.watch(hub);
    }

    fn paint(&mut self, hub: &mut Hub, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let t = hub.theme.clone();
        // the words again: the language may have changed since the last reading
        if let Some(s) = &self.snap {
            let (now, offset) = (s.now, s.offset);
            self.words = self.rows.iter().map(|r| words(r, now, offset)).collect();
        }
        let mut cy = y;
        let news = self.rows.iter().any(|r| r.phase != Phase::Info);
        if self.snap.is_some() && !news {
            // nothing to say: a calm page, and the way to the apps
            let area = rect(x, cy, w, 300.0);
            let by = c.empty(area, &crate::frame::ic::TODAY, tr("A quiet day"), tr("Songs, events and backups show here as they come."));
            let b = Btn::new(hub.s.news_back);
            let bw = c.btn_w(&b);
            hub.btn(c, rect(x + (w - bw) / 2.0, by, bw, 32.0), &b, Some(Id::Page(APPS)));
            cy += 300.0 + 16.0;
        }
        for (phase, title) in [(Phase::Now, tr("Now")), (Phase::Soon, tr("Coming up")), (Phase::Past, tr("Earlier")), (Phase::Info, tr("Good to know"))] {
            let idx: Vec<usize> = (0..self.rows.len()).filter(|&i| self.rows[i].phase == phase).collect();
            if idx.is_empty() {
                continue;
            }
            cy = c.group_title(x, cy, w, title);
            let card = rect(x, cy, w, idx.len() as f32 * ROW_H + 12.0);
            c.card(card);
            for (k, &i) in idx.iter().enumerate() {
                let r = rect(x + 6.0, cy + 6.0 + k as f32 * ROW_H, w - 12.0, ROW_H);
                if k > 0 {
                    c.hline(r.x + 60.0, r.y, r.w - 72.0, t.sep);
                }
                self.paint_row(hub, c, i, r.inset_xy(0.0, 1.0));
            }
            cy = card.bottom() + GROUP;
        }
        if self.snap.is_some() {
            let note = tr("Read on this PC only. Each app shows here what it is doing; no account, nothing goes online.");
            let nh = c.text_height(note, w, Font::Small);
            c.text_block(note, rect(x, cy - 6.0, w, nh), Font::Small, t.t3);
            cy += nh;
        }
        cy - y
    }

    fn act(&mut self, n: u16, hub: &mut Hub, cx: &mut Cx) {
        if n == APPS {
            return hub.show_tab(Tab::Apps, hub.sub, cx);
        }
        let Some(row) = self.rows.get(n as usize).cloned() else { return };
        match (&row.what, row.app) {
            (What::Update(..), _) => hub.show_tab(Tab::Apps, hub.sub, cx),
            (What::UpToDate, _) => {}
            (_, Some(i)) if hub.installed[i] => self.open(ALL[i], row.arg().map(str::to_string), hub, cx),
            _ => {}
        }
    }

    fn state(&self) -> Value {
        json!({
            "loaded": self.snap.is_some(),
            "reads": self.reads,
            "watching": self.stop.as_ref().is_some_and(|s| !s.load(Ordering::Relaxed)),
            "empty": self.snap.is_some() && !self.rows.iter().any(|r| r.phase != Phase::Info),
            "opened": self.opened.as_ref().map(|(app, arg)| json!({ "app": app, "arg": arg })),
            "rows": self.rows.iter().zip(&self.words).enumerate().map(|(n, (r, w))| json!({
                "n": n,
                "app": r.app.map_or("suite", |a| ALL[a].key()),
                "kind": match &r.what {
                    What::App(l) => l.kind.name(),
                    What::Disk { .. } => "disk",
                    What::Update(..) => "update",
                    What::UpToDate => "up-to-date",
                },
                "phase": r.phase.name(),
                "warn": r.warn,
                "top": w.top, "sub": w.sub, "when": w.when, "badge": w.badge,
                "progress": w.progress,
                "arg": r.arg(),
            })).collect::<Vec<_>>(),
        })
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plume_ui::today::Line;

    const NOW: i64 = 1_796_475_600;

    #[test]
    fn words_are_the_hubs() {
        // (in whatever language the tests run: the words come from `tr`, the data stays as it is)
        let row = |l: Line, phase| Row { app: Some(App::Music as usize), what: What::App(l), phase, at: 0, warn: false };
        let w = words(&row(Line::new(Kind::MusicPlayed).title("Song").text("Band").at(NOW - 300), Phase::Past), NOW, 3600);
        assert_eq!(w.top, "Song");
        assert_eq!(w.sub, with(tr("Last played"), "Band"));
        assert_eq!(w.when, fill(tr("{n} min ago"), &[("n", "5")]));
        let w = words(&row(Line::new(Kind::CalendarEvent).title("Gym").at(NOW + 19 * 3600).until(NOW + 20 * 3600), Phase::Soon), NOW, 3600);
        assert_eq!((w.sub.as_str(), w.when.clone()), (tr("Next event"), fill(tr("Tomorrow at {t}"), &[("t", &clock(9, 0))])));
        let w = words(&row(Line::new(Kind::CalendarEvent).title("Gym").at(NOW - 600).until(NOW + 3000), Phase::Now), NOW, 3600);
        assert_eq!(w.sub, fill(tr("Happening now, until {t}"), &[("t", &clock(14, 50))]));
        assert_eq!(words(&row(Line::new(Kind::MailUnread).n(1), Phase::Now), NOW, 0).top, tr("1 unread message"));
        assert_eq!(words(&row(Line::new(Kind::MailUnread).n(4), Phase::Now), NOW, 0).top, fill(tr("{n} unread messages"), &[("n", "4")]));
        let w = words(&row(Line::new(Kind::BackupDone).title("Docs").at(NOW - 7200).ok(false), Phase::Past), NOW, 0);
        assert_eq!((w.sub.as_str(), w.badge), (tr("Last backup failed"), Some(tr("Failed"))));
        let disk = Row {
            app: Some(App::Clean as usize),
            what: What::Disk { free: 5 << 30, total: 100 << 30, drive: "C:".into(), low: true },
            phase: Phase::Now,
            at: 0,
            warn: true,
        };
        let w = words(&disk, NOW, 0);
        assert!(w.top.contains("C:") && w.top.starts_with('5'));
        assert_eq!(w.badge, Some(tr("Low space")));
        assert!((w.progress.unwrap() - 0.95).abs() < 0.001);
        assert_eq!(clock(0, 5).replace(" AM", ""), if plume_ui::lang::current() == Lang::En { "12:05" } else { "0:05" });
    }
}
