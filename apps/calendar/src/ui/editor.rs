//! The event card: title, times or all day, repetition, place, notes, calendar, reminder, color.

use super::{App, Field, Id, Menu, MenuAct, OccRef};
use crate::{
    date::{DAY, Date, Wall},
    i18n::{self, fill, tr},
    model::{Event, PALETTE, Store, new_uid},
    quickadd,
    recur::{Freq, RRule, Until},
    tz::{self, Zone},
};
use plume_ui::{
    Align, Btn, Canvas, Color, Font, PaintCx, icons,
    parts::{self, BTN_H, FIELD_H, Tone, readable},
    pt, rect,
};

/// Reminder choices, in seconds before; an event can have several.
pub const REMINDERS: [i64; 10] = [0, 300, 600, 900, 1800, 3600, 7200, 86_400, 2 * 86_400, 7 * 86_400];

pub struct Editor {
    /// The occurrence being changed (None: a new event).
    pub target: Option<OccRef>,
    pub title: String,
    pub location: String,
    pub notes: String,
    pub all_day: bool,
    /// Local wall-clock times; for all-day events the end's date is the last day.
    pub start: Wall,
    pub end: Wall,
    pub cal: usize,
    pub color: Option<String>,
    /// Seconds before the start (negative: after it), the longest before first.
    pub reminders: Vec<i64>,
    /// 0 none, 1 daily, 2 weekly, 3 monthly, 4 yearly.
    pub freq: u8,
    pub interval: u32,
    pub days: Vec<u32>,
    pub month_by_weekday: bool,
    /// 0 never, 1 after a number of times, 2 on a date.
    pub ends: u8,
    pub count: u32,
    pub until: Date,
    /// Text of the date / time / number field being typed.
    pub buf: Option<(Field, String)>,
    pub error: Option<String>,
    /// The original rule, to keep what this card does not show (BYMONTH, BYSETPOS…).
    keep_rule: Option<RRule>,
    /// The start, the whole day or not, and the end of the repetition, as the card was opened.
    was: (Wall, bool, Date),
    /// The person chose the days it repeats on, or the date it ends: they no longer follow the start.
    days_touched: bool,
    until_touched: bool,
}

fn freq_key(f: Freq) -> u8 {
    match f {
        Freq::Daily => 1,
        Freq::Weekly => 2,
        Freq::Monthly => 3,
        Freq::Yearly => 4,
    }
}

/// "second Tuesday": the weekday's rank in its month (-1: the last).
pub fn rank_in_month(d: Date) -> i32 {
    let n = ((d.d - 1) / 7 + 1) as i32;
    if d.d + 7 > crate::date::days_in_month(d.y, d.m) && n >= 4 { -1 } else { n }
}

fn ordinal(n: i32) -> &'static str {
    match n {
        1 => tr("first"),
        2 => tr("second"),
        3 => tr("third"),
        4 => tr("fourth"),
        5 => tr("fifth"),
        _ => tr("last"),
    }
}

/// "Every week on Monday, Wednesday", "Every 2 months", "Monthly on the second Tuesday, 5 times"…
pub fn describe(r: &RRule, start: Date) -> String {
    let n = r.interval.max(1);
    let every = |one: &'static str, many: &'static str| if n == 1 { tr(one).to_string() } else { fill(tr(many), &[&n.to_string()]) };
    let mut s = match r.freq {
        Freq::Daily => every("Every day", "Every {} days"),
        Freq::Weekly => {
            let base = every("Every week", "Every {} weeks");
            let mut days: Vec<u32> = r.by_day.iter().map(|(_, d)| *d).collect();
            if days.is_empty() {
                days.push(start.weekday());
            }
            if n == 1 && days.len() == 5 && (0..5).all(|d| days.contains(&d)) {
                tr("Every weekday").to_string()
            } else {
                let names: Vec<&str> = days.iter().map(|d| i18n::day(*d)).collect();
                format!("{base} {}", fill(tr("on {}"), &[&names.join(", ")]))
            }
        }
        Freq::Monthly => match r.by_day.first() {
            Some(&(k, wd)) if k != 0 && r.by_month_day.is_empty() => {
                let base = every("Every month", "Every {} months");
                format!("{base} {}", fill(tr("on the {}"), &[&format!("{} {}", ordinal(k), i18n::day(wd))]))
            }
            _ => {
                let day = r.by_month_day.first().map(|d| d.to_string()).unwrap_or_else(|| start.d.to_string());
                format!("{} {}", every("Every month", "Every {} months"), fill(tr("on day {}"), &[&day]))
            }
        },
        Freq::Yearly => every("Every year", "Every {} years"),
    };
    if let Some(c) = r.count {
        s = format!("{s}, {}", fill(tr("{} times"), &[&c.to_string()]));
    }
    match r.until {
        Some(Until::Date(d)) => s = format!("{s}, {}", fill(tr("until {}"), &[&i18n::short_date(d)])),
        Some(Until::Utc(t)) => s = format!("{s}, {}", fill(tr("until {}"), &[&i18n::short_date(tz::date_at(&Zone::local(), t))])),
        Some(Until::Local(w)) => s = format!("{s}, {}", fill(tr("until {}"), &[&i18n::short_date(w.date)])),
        None => {}
    }
    s
}

impl Editor {
    pub fn new_event(cal: usize, start: Wall, end: Wall, all_day: bool, reminder: i64) -> Editor {
        let end = if all_day {
            Wall { date: end.date.max(start.date), secs: 0 }
        } else if end <= start {
            Wall::from_naive(start.naive() + 3600)
        } else {
            end
        };
        Editor {
            target: None,
            title: String::new(),
            location: String::new(),
            notes: String::new(),
            all_day,
            start: if all_day { Wall { date: start.date, secs: 9 * 3600 } } else { start },
            end: if all_day { Wall { date: end.date, secs: 10 * 3600 } } else { end },
            cal,
            color: None,
            reminders: if all_day || reminder < 0 { Vec::new() } else { vec![reminder] },
            freq: 0,
            interval: 1,
            days: vec![start.date.weekday()],
            month_by_weekday: false,
            ends: 0,
            count: 10,
            until: start.date.add_months(3),
            buf: None,
            error: None,
            keep_rule: None,
            was: (start, all_day, start.date),
            days_touched: false,
            until_touched: false,
        }
    }

    pub fn from_event(ev: &Event, r: &OccRef, rule: Option<RRule>) -> Editor {
        let z = Zone::local();
        let (start, end) = if r.all_day {
            let a = tz::date_at(&z, r.start);
            let b = tz::date_at(&z, r.end - 1).max(a);
            (Wall { date: a, secs: 9 * 3600 }, Wall { date: b, secs: 10 * 3600 })
        } else {
            (z.to_wall(r.start), z.to_wall(r.end))
        };
        let mut e = Editor::new_event(r.cal, start, end, r.all_day, -1);
        e.target = Some(r.clone());
        e.title = ev.title.clone();
        e.location = ev.location.clone();
        e.notes = ev.notes.clone();
        e.color = ev.color.clone();
        e.start = start;
        e.end = end;
        e.reminders = ev.alarms.clone();
        if let Some(rule) = rule {
            e.freq = freq_key(rule.freq);
            e.interval = rule.interval.max(1);
            if rule.freq == Freq::Weekly && !rule.by_day.is_empty() {
                e.days = rule.by_day.iter().map(|(_, d)| *d).collect();
            }
            e.month_by_weekday = rule.freq == Freq::Monthly && rule.by_day.iter().any(|(k, _)| *k != 0);
            if let Some(c) = rule.count {
                e.ends = 1;
                e.count = c;
            }
            match rule.until {
                Some(Until::Date(d)) => (e.ends, e.until) = (2, d),
                Some(Until::Utc(t)) => (e.ends, e.until) = (2, tz::date_at(&z, t)),
                Some(Until::Local(w)) => (e.ends, e.until) = (2, w.date),
                None => {}
            }
            e.keep_rule = Some(rule);
        }
        e.was = (start, r.all_day, e.until);
        e
    }

    /// The start changes; the days it repeats on and the date it ends follow, unless the person chose them.
    fn set_start(&mut self, w: Wall) {
        let by = w.date.days() - self.start.date.days();
        self.start = w;
        if by == 0 {
            return;
        }
        if !self.days_touched {
            for d in &mut self.days {
                *d = (*d as i64 + by).rem_euclid(7) as u32;
            }
            self.days.sort_unstable();
        }
        if !self.until_touched {
            self.until = self.until.add_days(by);
        }
    }

    /// The days of the repetition are still those the event came with: they follow its start (`RRule::moved`).
    pub fn days_kept(&self) -> bool {
        !self.days_touched && self.freq != 0 && self.keep_rule.as_ref().is_some_and(|k| freq_key(k.freq) == self.freq)
    }

    /// Adds a reminder, or takes it away; None takes them all away.
    pub fn toggle_reminder(&mut self, r: Option<i64>) {
        match r {
            None => self.reminders.clear(),
            Some(r) if self.reminders.contains(&r) => self.reminders.retain(|x| *x != r),
            Some(r) => {
                self.reminders.push(r);
                self.reminders.sort_unstable_by_key(|x| -x);
            }
        }
    }

    /// A new event like this occurrence: same name, times, place, notes, calendar, color and reminders. It does not repeat.
    pub fn copy_of(ev: &Event, r: &OccRef, cal: usize) -> Editor {
        Editor { target: None, cal, ..Editor::from_event(ev, r, None) }
    }

    pub fn text_of(&self, f: Field, h24: bool) -> String {
        if let Some((g, t)) = &self.buf
            && *g == f
        {
            return t.clone();
        }
        match f {
            Field::Title => self.title.clone(),
            Field::Location => self.location.clone(),
            Field::Notes => self.notes.clone(),
            Field::StartDate => self.start.date.iso(),
            Field::EndDate => self.end.date.iso(),
            Field::StartTime => i18n::time(self.start.secs, h24),
            Field::EndTime => i18n::time(self.end.secs, h24),
            Field::Interval => self.interval.to_string(),
            Field::Count => self.count.to_string(),
            Field::Until => self.until.iso(),
            Field::Quick | Field::Dialog | Field::Search => String::new(),
        }
    }

    pub fn set_text(&mut self, f: Field, text: String) {
        match f {
            Field::Title => self.title = text,
            Field::Location => self.location = text,
            Field::Notes => self.notes = text,
            _ => {
                self.buf = Some((f, text));
                self.error = None;
            }
        }
    }

    /// Reads the typed date, time or number (when the field is left).
    pub fn commit(&mut self, f: Field, today: Date) {
        let Some((g, text)) = self.buf.take() else { return };
        if g != f {
            return;
        }
        let dur = self.end.naive() - self.start.naive();
        match f {
            Field::StartDate | Field::EndDate | Field::Until => match quickadd::parse_date(&text, today, i18n::day_first()) {
                Some(d) => {
                    self.error = None;
                    match f {
                        Field::StartDate => {
                            self.set_start(Wall { date: d, ..self.start });
                            self.end = Wall::from_naive(self.start.naive() + dur);
                        }
                        Field::EndDate => {
                            self.end.date = d;
                            self.fix_end();
                        }
                        _ => {
                            self.until_touched |= d != self.until;
                            self.until = d.max(self.start.date);
                        }
                    }
                }
                None => self.error = Some(tr("Not a date").into()),
            },
            Field::StartTime | Field::EndTime => match quickadd::parse_time(&text) {
                Some(t) => {
                    self.error = None;
                    if f == Field::StartTime {
                        self.start.secs = t;
                        self.end = Wall::from_naive(self.start.naive() + dur);
                    } else {
                        self.end.secs = t;
                        self.fix_end();
                    }
                }
                None => self.error = Some(tr("Not a time").into()),
            },
            Field::Interval => self.interval = text.trim().parse::<u32>().ok().filter(|n| *n >= 1).unwrap_or(self.interval).min(999),
            Field::Count => self.count = text.trim().parse::<u32>().ok().filter(|n| *n >= 1).unwrap_or(self.count).min(9_999),
            _ => {}
        }
    }

    /// An end before the start: an hour after it (or the same day).
    fn fix_end(&mut self) {
        if self.all_day {
            if self.end.date < self.start.date {
                self.end.date = self.start.date;
            }
        } else if self.end <= self.start {
            // "ends at 1:00" after a 23:00 start: the next day
            let next = Wall { date: self.start.date.add_days(1), secs: self.end.secs };
            self.end =
                if self.end.date == self.start.date && next.naive() - self.start.naive() < DAY { next } else { Wall::from_naive(self.start.naive() + 3600) };
        }
    }

    /// The fields one types in, in their order on the card.
    fn fields(&self) -> &'static [Field] {
        if self.all_day {
            &[Field::Title, Field::StartDate, Field::EndDate, Field::Location, Field::Notes]
        } else {
            &[Field::Title, Field::StartDate, Field::StartTime, Field::EndDate, Field::EndTime, Field::Location, Field::Notes]
        }
    }

    /// The field after `f` (Enter, Tab), and the one before it (Shift+Tab).
    pub fn next_field(&self, f: Option<Field>) -> Option<Field> {
        let i = self.fields().iter().position(|x| Some(*x) == f)?;
        self.fields().get(i + 1).copied()
    }

    pub fn field_before(&self, f: Option<Field>) -> Option<Field> {
        let i = self.fields().iter().position(|x| Some(*x) == f)?;
        self.fields().get(i.checked_sub(1)?).copied()
    }

    pub fn click(&mut self, id: &Id) {
        match id {
            Id::EdAllDay => {
                self.all_day = !self.all_day;
                if !self.all_day && self.end <= self.start {
                    self.end = Wall::from_naive(self.start.naive() + 3600);
                }
                if self.all_day && self.end.date < self.start.date {
                    self.end.date = self.start.date;
                }
            }
            Id::EdFreq(k) => {
                self.freq = *k;
                if self.days.is_empty() {
                    self.days.push(self.start.date.weekday());
                }
            }
            Id::EdDay(d) => {
                self.days_touched = true;
                if self.days.contains(d) {
                    if self.days.len() > 1 {
                        self.days.retain(|x| x != d);
                    }
                } else {
                    self.days.push(*d);
                    self.days.sort();
                }
            }
            Id::EdMonthBy(b) => {
                self.days_touched |= self.month_by_weekday != *b;
                self.month_by_weekday = *b;
            }
            Id::EdEnds(k) => self.ends = *k,
            Id::EdColor(c) => self.color = c.map(|k| PALETTE[k % PALETTE.len()].to_string()),
            Id::EdStep(f, dir) => {
                self.buf = None;
                self.error = None;
                let dir = *dir as i64;
                let dur = self.end.naive() - self.start.naive();
                match f {
                    Field::StartDate => {
                        self.set_start(Wall { date: self.start.date.add_days(dir), ..self.start });
                        self.end = Wall::from_naive(self.start.naive() + dur);
                    }
                    Field::StartTime => {
                        self.set_start(Wall::from_naive(self.start.naive() + dir * 900));
                        self.end = Wall::from_naive(self.start.naive() + dur);
                    }
                    Field::EndDate => {
                        self.end.date = self.end.date.add_days(dir);
                        self.fix_end();
                    }
                    Field::EndTime => {
                        self.end = Wall::from_naive(self.end.naive() + dir * 900);
                        self.fix_end();
                    }
                    Field::Interval => self.interval = (self.interval as i64 + dir).clamp(1, 999) as u32,
                    Field::Count => self.count = (self.count as i64 + dir).clamp(1, 9_999) as u32,
                    Field::Until => {
                        self.until_touched = true;
                        self.until = self.until.add_days(dir).max(self.start.date);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    pub fn rule(&self) -> Option<RRule> {
        let freq = match self.freq {
            1 => Freq::Daily,
            2 => Freq::Weekly,
            3 => Freq::Monthly,
            4 => Freq::Yearly,
            _ => return None,
        };
        let kept = self.days_kept();
        let mut r = match &self.keep_rule {
            Some(k) if kept => RRule { count: None, until: None, ..k.moved(self.was.0.date, self.start.date) },
            Some(k) if k.freq == freq => RRule { count: None, until: None, ..k.clone() },
            _ => RRule::new(freq),
        };
        r.interval = self.interval.max(1);
        match freq {
            // (what the file said, whatever this card can show of it)
            _ if kept => {}
            Freq::Weekly => {
                r.by_day = self.days.iter().map(|d| (0, *d)).collect();
                if r.by_day == [(0, self.start.date.weekday())] {
                    r.by_day.clear();
                }
            }
            Freq::Monthly => {
                r.by_month_day.clear();
                r.by_set_pos.clear();
                r.by_day = if self.month_by_weekday { vec![(rank_in_month(self.start.date), self.start.date.weekday())] } else { Vec::new() };
            }
            _ => {}
        }
        match self.ends {
            1 => r.count = Some(self.count.max(1)),
            // nothing changed of what it depends on: the very end the file gave
            2 if (self.start, self.all_day, self.until) == self.was && self.keep_rule.as_ref().is_some_and(|k| k.until.is_some()) => {
                r.until = self.keep_rule.as_ref().and_then(|k| k.until);
            }
            2 => r.until = Some(if self.all_day { Until::Date(self.until) } else { Until::Utc(Zone::local().to_utc(Wall { date: self.until, secs: 86_399 })) }),
            _ => {}
        }
        Some(r)
    }

    pub fn build(&self, _store: &Store) -> Event {
        let z = Zone::local();
        let (start, end) = if self.all_day {
            (self.start.date.days() * DAY, (self.end.date.max(self.start.date).days() + 1) * DAY)
        } else {
            let s = z.to_utc(self.start);
            (s, z.to_utc(self.end).max(s))
        };
        Event {
            uid: new_uid(),
            title: if self.title.trim().is_empty() { tr("Untitled").to_string() } else { self.title.trim().to_string() },
            location: self.location.trim().to_string(),
            notes: self.notes.trim().to_string(),
            color: self.color.clone(),
            all_day: self.all_day,
            start,
            end,
            tzid: if self.all_day { String::new() } else { z.tzid() },
            rrule: self.rule(),
            exdates: Vec::new(),
            rdates: Vec::new(),
            recurrence_id: None,
            alarms: self.reminders.clone(),
            stamp: tz::now(),
            extra: Vec::new(),
        }
    }
}

impl App {
    /// The calendars an event can go to, or the reminders it can have: the menu under its drop-down.
    pub(super) fn editor_menu(&mut self, id: &Id) {
        let Some(e) = self.editor.as_ref() else { return };
        let at = self.hits.rect_of(|h| h == id).unwrap_or_default();
        let items: Vec<(String, MenuAct)> = if *id == Id::EdCal {
            self.store.cals.iter().enumerate().filter(|(_, c)| !c.read_only()).map(|(i, c)| (c.name.clone(), MenuAct::EdCal(i))).collect()
        } else {
            // several can be ticked; those of a file that are not in the list are there too
            let mut all: Vec<i64> = REMINDERS.iter().chain(&e.reminders).copied().collect();
            all.sort_unstable();
            all.dedup();
            let none = (tr("None").to_string(), MenuAct::EdReminder(None));
            std::iter::once(none).chain(all.into_iter().map(|r| (i18n::reminder(r), MenuAct::EdReminder(Some(r))))).collect()
        };
        let ticked = |a: &MenuAct| match a {
            MenuAct::EdCal(i) => *i == e.cal,
            MenuAct::EdReminder(Some(r)) => e.reminders.contains(r),
            MenuAct::EdReminder(None) => e.reminders.is_empty(),
            _ => false,
        };
        let checked: Vec<usize> = items.iter().enumerate().filter(|(_, (_, a))| ticked(a)).map(|(k, _)| k).collect();
        let hi = checked.first().copied();
        self.menu = Some(Menu { items, at: pt(at.x, at.bottom() + 6.0), checked, hi });
    }

    /// The editor card.
    pub(super) fn paint_editor(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let Some(e) = self.editor.as_ref() else { return };
        let t = self.t.clone();
        let h24 = self.h24();
        let new = e.target.is_none();
        let (title, loc, notes) = (e.title.clone(), e.location.clone(), e.notes.clone());
        let (all_day, start, end, freq) = (e.all_day, e.start, e.end, e.freq);
        const ROW: f32 = 42.0;
        let extra = match freq {
            0 => 0.0,
            2 | 3 => 2.0 * ROW,
            _ => ROW,
        };
        let h = 62.0 + 52.0 + 2.0 * ROW + 6.0 + ROW + extra + 6.0 + ROW + 72.0 + ROW + 40.0 + 16.0 + BTN_H + 24.0;
        let card = self.sheet(c, cx, 600.0, h);
        let (x, iw) = (card.x + 24.0, card.w - 48.0);
        // the names of the lines on the left, as wide as the longest in this language; what they hold on the right
        let names = [tr("Starts"), tr("Ends"), tr("Repeat"), tr("Location"), tr("Notes"), tr("Calendar"), tr("Color")];
        let lw = names.iter().map(|n| c.text_width(n, Font::Body).ceil() + 18.0).fold(92.0, f32::max).min(140.0);
        let (vx, vw) = (x + lw, iw - lw);
        let label = |c: &mut Canvas, y: f32, words: &str| c.text(words, rect(x, y, lw - 8.0, FIELD_H), Font::Body, t.t2, Align::Left);
        // what it is, and whether it lasts the whole day
        let mut y = card.y + 18.0;
        c.text(if new { tr("New event") } else { tr("Edit event") }, rect(x, y, iw * 0.5, 32.0), Font::Large, t.t1, Align::Left);
        let sw = rect(card.right() - 24.0 - parts::TOGGLE_W, y, parts::TOGGLE_W, 32.0);
        let words = tr("All day");
        let tw = c.text_width(words, Font::Body).ceil() + 2.0;
        c.text(words, rect(sw.x - 10.0 - tw, y, tw, 32.0), Font::Body, t.t1, Align::Left);
        c.toggle(sw, words, self.st(&Id::EdAllDay).on(all_day), &Id::EdAllDay);
        self.hits.add(rect(sw.x - 12.0 - tw, y, tw + 12.0 + sw.w, 32.0), Id::EdAllDay);
        y += 44.0;
        self.field_box(c, rect(x, y, iw, 40.0), Field::Title, &title, tr("Title"), Font::Title);
        y += 52.0;
        // when: the dates and the hours, each in its column
        for (w, df, tf, words) in [(start, Field::StartDate, Field::StartTime, tr("Starts")), (end, Field::EndDate, Field::EndTime, tr("Ends"))] {
            label(c, y, words);
            let day = format!("{} {}", i18n::day_short(w.date.weekday()), i18n::short_date(w.date));
            let day = if w.date.y == self.today().y { day } else { format!("{day} {}", w.date.y) };
            self.field_box(c, rect(vx, y, 166.0, FIELD_H), df, &day, "", Font::Body);
            self.stepper(c, vx + 170.0, y, df);
            if !all_day {
                self.field_box(c, rect(vx + 238.0, y, 96.0, FIELD_H), tf, &i18n::time(w.secs, h24), "", Font::Body);
                self.stepper(c, vx + 338.0, y, tf);
            }
            y += ROW;
        }
        y += 6.0;
        label(c, y, tr("Repeat"));
        let names = [tr("None"), tr("Day"), tr("Week"), tr("Month"), tr("Year")];
        let cw = c.choices_w(&names).min(vw);
        self.choices_in(c, rect(vx, y + 1.0, cw, BTN_H), &names, (0..5).map(Id::EdFreq).collect(), freq as usize);
        y += ROW;
        y = self.paint_repeat(c, vx, y, vw, ROW);
        y += 6.0;
        label(c, y, tr("Location"));
        self.field_box(c, rect(vx, y, vw, FIELD_H), Field::Location, &loc, tr("Location"), Font::Body);
        y += ROW;
        label(c, y, tr("Notes"));
        self.field_box(c, rect(vx, y, vw, 64.0), Field::Notes, &notes, tr("Notes"), Font::Body);
        y += 72.0;
        // whose, and when it is recalled
        let Some(e) = self.editor.as_ref() else { return };
        let (cal, own, error) = (e.cal, e.color.clone(), e.error.clone());
        let words = match e.reminders.as_slice() {
            [] => tr("None").to_string(),
            [one] => i18n::reminder(*one),
            [first, rest @ ..] => format!("{} +{}", i18n::reminder(*first), rest.len()),
        };
        let (cal_name, cal_col) = self.store.cals.get(cal).map(|c| (c.name.clone(), super::color(&c.color))).unwrap_or((String::new(), t.accent));
        label(c, y, tr("Calendar"));
        let half = (vw - 12.0) / 2.0;
        let d = rect(vx, y + 1.0, c.drop_w(&cal_name).max(150.0).min(half), BTN_H);
        c.drop(d, tr("Calendar"), &cal_name, self.st(&Id::EdCal), &Id::EdCal);
        self.hits.add(d, Id::EdCal);
        let rw = tr("Reminder");
        let dw = c.drop_w(&words).min(half);
        let d = rect(vx + vw - dw, y + 1.0, dw, BTN_H);
        let lw = c.text_width(rw, Font::Body).ceil() + 10.0;
        c.text(rw, rect(d.x - lw, y, lw, FIELD_H), Font::Body, t.t2, Align::Left);
        c.drop(d, rw, &words, self.st(&Id::EdReminder), &Id::EdReminder);
        self.hits.add(d, Id::EdReminder);
        y += ROW;
        // the calendar's own color first, then the others
        label(c, y - 3.0, tr("Color"));
        let mut list: Vec<(Color, Id, bool)> = vec![(cal_col, Id::EdColor(None), own.is_none())];
        list.extend(PALETTE.iter().enumerate().map(|(k, p)| (super::color(p), Id::EdColor(Some(k)), own.as_deref() == Some(*p))));
        self.swatches(c, vx + 3.0, y + 2.0, &list);
        // the buttons
        let by = card.bottom() - 24.0 - BTN_H;
        let start = self.foot(c, card, vec![(Btn::new(tr("Cancel")), Id::EdCancel), (Btn::new(tr("Save")).primary(), Id::EdSave)]);
        let mut left = x;
        if !new {
            let b = Btn::new(tr("Delete")).icon(&icons::TRASH).tone(Tone::Ghost);
            let w = c.btn_w(&b);
            self.button(c, rect(x - 8.0, by, w, BTN_H), &b, Id::EdDelete);
            left += w;
        }
        if let Some(err) = error {
            let ink = readable(t.red, if t.dark { Color::hex(0x2a2a2d) } else { Color::hex(0xfbfbfd) });
            c.text(&err, rect(left, by, (start - left - 12.0).max(0.0), BTN_H), Font::Small, ink, Align::Left);
        }
    }

    /// How an event repeats: on which days, how often, until when. Returns the y after it.
    fn paint_repeat(&mut self, c: &mut Canvas, x: f32, mut y: f32, w: f32, row: f32) -> f32 {
        let Some(e) = self.editor.as_ref() else { return y };
        let (freq, days, by_wd, ends, interval, count, until, sd) =
            (e.freq, e.days.clone(), e.month_by_weekday, e.ends, e.interval, e.count, e.until, e.start.date);
        let t = self.t.clone();
        if freq == 0 {
            return y;
        }
        if freq == 2 {
            // the days of the week: round, side by side
            let ws = self.set.week_start();
            let step = ((w + 6.0) / 7.0).min(56.0);
            for k in 0..7 {
                let d = (ws + k) % 7;
                let id = Id::EdDay(d);
                let b = Btn::new("").named(i18n::day(d));
                let r = rect(x + k as f32 * step, y + 1.0, step - 6.0, BTN_H);
                c.btn(r, &b, self.st(&id).on(days.contains(&d)), &id);
                let on = days.contains(&d);
                let ink = if on { readable(t.accent, if t.dark { Color::hex(0x2a2a2d) } else { Color::hex(0xfbfbfd) }) } else { t.t1 };
                c.secret(|c| c.text(&i18n::day_short(d), r, if on { Font::SmallBold } else { Font::Small }, ink, Align::Center));
                self.hits.add(r, id);
            }
            y += row;
        } else if freq == 3 {
            let a = fill(tr("on day {}"), &[&sd.d.to_string()]);
            let b = fill(tr("on the {}"), &[&format!("{} {}", ordinal(rank_in_month(sd)), i18n::day(sd.weekday()))]);
            let names = [a.as_str(), b.as_str()];
            let cw = c.choices_w(&names).min(w);
            self.choices_in(c, rect(x, y + 1.0, cw, BTN_H), &names, vec![Id::EdMonthBy(false), Id::EdMonthBy(true)], by_wd as usize);
            y += row;
        }
        let every = tr("Every");
        let ew = c.text_width(every, Font::Body).ceil() + 10.0;
        c.text(every, rect(x, y, ew, FIELD_H), Font::Body, t.t2, Align::Left);
        self.field_box(c, rect(x + ew, y, 48.0, FIELD_H), Field::Interval, &interval.to_string(), "", Font::Body);
        let mut xx = x + ew + 62.0;
        let names = [tr("Never"), tr("After"), tr("Until")];
        // (long words in some languages: the choices share what is left once the field beside them has its place)
        let keep = if ends == 0 { 0.0 } else { 104.0 };
        let cw = c.choices_w(&names).min(x + w - xx - keep);
        self.choices_in(c, rect(xx, y + 1.0, cw, BTN_H), &names, (0..3).map(Id::EdEnds).collect(), ends as usize);
        xx += cw + 8.0;
        let left = x + w - xx;
        match ends {
            1 => {
                self.field_box(c, rect(xx, y, 52.0, FIELD_H), Field::Count, &count.to_string(), "", Font::Body);
                c.text(tr("times"), rect(xx + 58.0, y, left - 58.0, FIELD_H), Font::Body, t.t2, Align::Left);
            }
            2 => self.field_box(c, rect(xx, y, left.min(130.0), FIELD_H), Field::Until, &i18n::short_date(until), "", Font::Body),
            _ => {}
        }
        y + row
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_from_the_card() {
        let start = Wall::new(Date::new(2026, 11, 10), 18, 0, 0); // Tuesday
        let mut e = Editor::new_event(0, start, Wall::new(Date::new(2026, 11, 10), 19, 0, 0), false, 600);
        assert_eq!(e.rule(), None);
        e.click(&Id::EdFreq(2));
        assert_eq!(e.rule().unwrap().to_ics(), "FREQ=WEEKLY");
        e.click(&Id::EdDay(3));
        assert_eq!(e.rule().unwrap().to_ics(), "FREQ=WEEKLY;BYDAY=TU,TH");
        e.click(&Id::EdFreq(3));
        e.click(&Id::EdMonthBy(true));
        assert_eq!(e.rule().unwrap().to_ics(), "FREQ=MONTHLY;BYDAY=2TU");
        e.ends = 1;
        e.count = 4;
        assert_eq!(e.rule().unwrap().to_ics(), "FREQ=MONTHLY;COUNT=4;BYDAY=2TU");
        assert_eq!(rank_in_month(Date::new(2026, 11, 24)), -1);
        assert_eq!(rank_in_month(Date::new(2026, 11, 17)), 3);
        // moving the start keeps the length
        e.set_text(Field::StartTime, "20:30".into());
        e.commit(Field::StartTime, Date::new(2026, 11, 11));
        assert_eq!((e.start.secs, e.end.secs), (20 * 3600 + 1800, 21 * 3600 + 1800));
        e.set_text(Field::EndTime, "1:00".into());
        e.commit(Field::EndTime, Date::new(2026, 11, 11));
        assert_eq!(e.end, Wall::new(Date::new(2026, 11, 11), 1, 0, 0));
        e.set_text(Field::StartDate, "nope".into());
        e.commit(Field::StartDate, Date::new(2026, 11, 11));
        assert!(e.error.is_some());
    }

    /// "Duplicate": the same event, new, that does not repeat.
    #[test]
    fn a_copy_is_a_new_event() {
        crate::tz::set_local_for_test(Zone::find("Europe/Paris").unwrap());
        let ev = Event {
            uid: "a".into(),
            title: "Lunch".into(),
            location: "Bakery".into(),
            notes: "Table for four\nby the window".into(),
            color: Some("#22c55e".into()),
            start: 1_794_312_000,
            end: 1_794_315_600,
            rrule: RRule::parse("FREQ=WEEKLY"),
            alarms: vec![600, 3600],
            ..Default::default()
        };
        let r = OccRef { cal: 1, rid: Some(ev.start), start: ev.start + 7 * DAY, end: ev.end + 7 * DAY, ..OccRef::default() };
        let e = Editor::copy_of(&ev, &r, 2);
        assert!(e.target.is_none() && e.rule().is_none() && e.cal == 2);
        let new = e.build(&Store::default());
        assert_ne!(new.uid, ev.uid);
        assert_eq!((new.start, new.end, new.alarms.clone()), (r.start, r.end, ev.alarms.clone()));
        assert_eq!((new.title, new.location, new.notes, new.color), (ev.title, ev.location, ev.notes, ev.color));
    }

    fn card(rule: &str, start: Wall) -> Editor {
        let z = Zone::local();
        let (s, e) = (z.to_utc(start), z.to_utc(start) + 3600);
        let ev = Event { uid: "a".into(), title: "x".into(), start: s, end: e, tzid: z.tzid(), rrule: RRule::parse(rule), ..Default::default() };
        let r = OccRef { rid: Some(s), start: s, end: e, ..OccRef::default() };
        Editor::from_event(&ev, &r, ev.rrule.clone())
    }

    /// Opening the card of a series and saving it without touching its repetition leaves its rule as it was, even
    /// what the card cannot show.
    #[test]
    fn the_card_gives_back_the_rule_it_was_given() {
        crate::tz::set_local_for_test(Zone::find("Europe/Paris").unwrap());
        let start = Wall::new(Date::new(2026, 11, 10), 18, 0, 0); // the second Tuesday
        for rule in [
            "FREQ=DAILY;INTERVAL=3",
            "FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR",
            "FREQ=WEEKLY",
            "FREQ=WEEKLY;BYDAY=TU",
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,FR;WKST=SU",
            "FREQ=WEEKLY;UNTIL=20261201T170000Z",
            "FREQ=WEEKLY;UNTIL=20261201T180000",
            "FREQ=MONTHLY;COUNT=4",
            "FREQ=MONTHLY;BYMONTHDAY=10,25",
            "FREQ=MONTHLY;BYMONTHDAY=-1",
            "FREQ=MONTHLY;BYDAY=2TU",
            "FREQ=MONTHLY;BYDAY=2TU,4TU",
            "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
            "FREQ=YEARLY;BYMONTH=11;BYDAY=2TU",
            "FREQ=YEARLY;UNTIL=20301110",
        ] {
            let mut e = card(rule, start);
            assert_eq!(e.rule(), RRule::parse(rule), "{rule}");
            // another title, a look at the lists: still the same
            e.set_text(Field::Title, "y".into());
            e.click(&Id::EdFreq(e.freq));
            e.click(&Id::EdMonthBy(e.month_by_weekday));
            assert_eq!(e.rule(), RRule::parse(rule), "{rule}");
        }
    }

    /// The days of a repetition follow the start of the event, until the person chooses them.
    #[test]
    fn the_days_follow_the_start() {
        crate::tz::set_local_for_test(Zone::find("Europe/Paris").unwrap());
        let start = Wall::new(Date::new(2026, 11, 10), 18, 0, 0);
        let today = Date::new(2026, 11, 1);
        let to = |e: &mut Editor, d: &str| {
            e.set_text(Field::StartDate, d.into());
            e.commit(Field::StartDate, today);
        };
        // a new event: every week, then its date changed to a Thursday
        let mut e = Editor::new_event(0, start, Wall::new(start.date, 19, 0, 0), false, 600);
        e.click(&Id::EdFreq(2));
        to(&mut e, "2026-11-12");
        assert_eq!((e.days.clone(), e.rule().unwrap().to_ics().as_str()), (vec![3], "FREQ=WEEKLY"));
        // an existing one: its days, and its last date, go with it
        let mut e = card("FREQ=WEEKLY;BYDAY=TU,FR;UNTIL=20261201", start);
        to(&mut e, "2026-11-11");
        assert_eq!(e.rule().unwrap().by_day, vec![(0, 2), (0, 5)]);
        assert_eq!((e.days.clone(), e.until), (vec![2, 5], Date::new(2026, 12, 2)));
        // chosen by the person: they stay
        let mut e = card("FREQ=WEEKLY;BYDAY=TU,FR", start);
        e.click(&Id::EdDay(4));
        to(&mut e, "2026-11-11");
        assert_eq!(e.rule().unwrap().by_day, vec![(0, 1)]);
        let mut e = card("FREQ=MONTHLY;BYDAY=2TU", start);
        to(&mut e, "2026-11-18");
        assert_eq!(e.rule().unwrap().to_ics(), "FREQ=MONTHLY;BYDAY=3WE");
    }

    /// An event has as many reminders as wanted; those of a file, after the start too, stay.
    #[test]
    fn several_reminders() {
        crate::tz::set_local_for_test(Zone::find("Europe/Paris").unwrap());
        let mut e = card("FREQ=WEEKLY", Wall::new(Date::new(2026, 11, 10), 18, 0, 0));
        assert!(e.build(&Store::default()).alarms.is_empty());
        for r in [600, 86_400, 0] {
            e.toggle_reminder(Some(r));
        }
        assert_eq!(e.build(&Store::default()).alarms, [86_400, 600, 0]);
        e.toggle_reminder(Some(600));
        assert_eq!(e.reminders, [86_400, 0]);
        e.toggle_reminder(None);
        assert!(e.reminders.is_empty());
        let ev = Event { start: 1_794_312_000, end: 1_794_315_600, alarms: vec![-300, 600], ..Default::default() };
        let r = OccRef { start: ev.start, end: ev.end, ..OccRef::default() };
        assert_eq!(Editor::from_event(&ev, &r, None).build(&Store::default()).alarms, [-300, 600]);
    }

    #[test]
    fn describes() {
        i18n::set("en");
        let d = Date::new(2026, 11, 10);
        assert_eq!(describe(&RRule::parse("FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR").unwrap(), d), "Every weekday");
        assert_eq!(describe(&RRule::parse("FREQ=WEEKLY;INTERVAL=2").unwrap(), d), "Every 2 weeks on Tuesday");
        assert_eq!(describe(&RRule::parse("FREQ=MONTHLY;BYDAY=-1FR;COUNT=3").unwrap(), d), "Every month on the last Friday, 3 times");
        assert_eq!(describe(&RRule::parse("FREQ=YEARLY;UNTIL=20301231").unwrap(), d), "Every year, until Dec 31");
    }
}
