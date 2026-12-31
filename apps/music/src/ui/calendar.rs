//! The listening calendar of the Recap: a year, a square for each day, the more was heard the stronger its colour. A
//! day chosen shows its songs, in the order they were heard, and plays them again. From the history kept on this PC.

use super::{
    App, Hit, View,
    liquid::Pane,
    recap::{date_text, duration_text, plays_text},
};
use crate::{
    history,
    i18n::{fill, tr},
    recap::{self, YearDays},
};
use plume_ui::{
    Align, Btn, Canvas, Color, Cx, Font, Rect, Role, St, icons,
    parts::{self, BTN_H},
    rect,
};
use std::rc::Rc;

/// The days of a year as the page shows them.
pub struct Shown {
    days: YearDays,
    /// The name of each day ("5 December 2026: 1 h 20 min"), of those with a song.
    names: Vec<String>,
}

#[derive(Default)]
pub struct Calendar {
    /// The year on screen (None: this one).
    year: Option<i64>,
    /// The day chosen (days since 1970).
    pub day: Option<i64>,
    /// Made for which year, length of the history and day.
    made: Option<(i64, usize, i64, Rc<Shown>)>,
}

/// How strong a day is, 0 (nothing) to 4, beside the fullest of its year.
fn step(secs: u32, most: u32) -> usize {
    if secs == 0 { 0 } else { (1 + secs as u64 * 4 / (most as u64 + 1)).min(4) as usize }
}

impl App {
    fn calendar_now(&mut self) -> Rc<Shown> {
        let today = super::recap::local_today();
        let year = self.calendar.year.unwrap_or_else(|| recap::civil_from_days(today).0);
        let len = self.history().plays.len();
        if let Some((y, l, d, s)) = &self.calendar.made
            && (*y, *l, *d) == (year, len, today)
        {
            return s.clone();
        }
        let days = recap::year_days(self.history(), year, &history::local_offset);
        let names = days
            .secs
            .iter()
            .enumerate()
            .map(|(i, s)| if *s == 0 { String::new() } else { format!("{}: {}", date_text(days.start + i as i64, "d MMMM yyyy"), duration_text(*s as u64)) })
            .collect();
        let s = Rc::new(Shown { days, names });
        self.calendar.made = Some((year, len, today, s.clone()));
        s
    }

    /// The songs of the day chosen, in the order they were heard.
    pub(super) fn calendar_keys(&mut self) -> Vec<String> {
        let Some(day) = self.calendar.day.filter(|_| self.set.history) else { return Vec::new() };
        let songs = recap::day_songs(self.history(), day, &history::local_offset);
        for s in &songs {
            self.recap_known(&s.key, &s.title, &s.artist);
        }
        songs.into_iter().map(|s| s.key).collect()
    }

    /// What plays from a row of the Recap: the top songs, or the songs of the day, never one after the other.
    pub(super) fn recap_playing(&mut self, i: usize) -> (Vec<String>, usize) {
        let all = self.page_keys();
        let top = self.recap_now().top_songs.len().min(all.len());
        if i < top { (all[..top].to_vec(), i) } else { (all[top..].to_vec(), i - top) }
    }

    pub(super) fn calendar_day(&mut self, day: i64, cx: &mut Cx) {
        self.calendar.day = if self.calendar.day == Some(day) { None } else { Some(day) };
        self.rows_for = None;
        self.pick_none();
        cx.repaint();
    }

    pub(super) fn calendar_act(&mut self, a: &str, cx: &mut Cx) {
        match a {
            "before" | "after" => {
                let shown = self.calendar_now();
                let to = shown.days.year + if a == "after" { 1 } else { -1 };
                let this = recap::civil_from_days(super::recap::local_today()).0;
                if to <= this && to >= shown.days.oldest {
                    self.calendar.year = (to != this).then_some(to);
                    self.calendar.day = None;
                    self.rows_for = None;
                }
            }
            "play_day" => {
                let keys = self.calendar_keys();
                if let Some(d) = self.calendar.day.filter(|_| !keys.is_empty()) {
                    self.play_list(keys, 0, date_text(d, "d MMMM yyyy"), cx);
                }
            }
            _ => {}
        }
        cx.repaint();
    }

    /// The calendar, then the day chosen. `base`: the row of the page the songs of the day start at.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_calendar(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, page: Rect, tint: Color, base: usize) -> f32 {
        let p = self.pal.clone();
        let shown = self.calendar_now();
        let d = &shown.days;
        let this = recap::civil_from_days(super::recap::local_today()).0;
        let top = y;
        let mut y = self.section(c, x, y, w, tr("Listening calendar"));
        // the year, and those before
        if d.oldest < this {
            let year = d.year.to_string();
            let r = rect(x + w - 30.0, top + 2.0, 30.0, 30.0);
            let yr = rect(r.x - 56.0, r.y, 56.0, 30.0);
            let l = rect(yr.x - 30.0, r.y, 30.0, 30.0);
            if d.year > d.oldest {
                self.icon_btn(c, &icons::BACK, l, Hit::Recap("before"), false);
            }
            if d.year < this {
                self.icon_btn(c, &icons::FORWARD, r, Hit::Recap("after"), false);
            }
            c.text(&year, yr, Font::BodyBold, p.t1, Align::Center);
            c.note(yr, Role::Text, &year, St::default(), &"calendar year");
        }
        // the squares: a column a week, from Monday
        let lead = recap::weekday(d.start) as usize;
        let weeks = (lead + d.secs.len()).div_ceil(7);
        let inner = w - 36.0;
        let left = 34.0;
        let pitch = ((inner - left) / weeks as f32).min(19.0);
        let gap = if pitch > 14.0 { 3.0 } else { 2.0 };
        let side = pitch - gap;
        let card = rect(x, y, w, 18.0 + 20.0 + 7.0 * pitch + 38.0);
        self.panel_card(c, card);
        let (gx, gy) = (card.x + 18.0 + left, card.y + 38.0);
        let most = d.secs.iter().copied().max().unwrap_or(0);
        let today = super::recap::local_today();
        let ink = |s: usize| if s == 0 { p.fill2 } else { tint.fade([0.0, 0.32, 0.54, 0.78, 1.0][s]) };
        let at = |i: usize| {
            let k = lead + i;
            rect(gx + (k / 7) as f32 * pitch, gy + (k % 7) as f32 * pitch, side, side)
        };
        if card.bottom() > page.y && card.y < page.bottom() {
            let mut month = 0;
            let mut free = 0.0;
            for i in 0..d.secs.len() {
                let (_, m, dd) = recap::civil_from_days(d.start + i as i64);
                if m != month && dd == 1 {
                    month = m;
                    let name = date_text(d.start + i as i64, "MMM");
                    let mx = at(i).x;
                    let nw = c.text_width(&name, Font::Small);
                    if mx >= free && mx + nw < card.right() - 6.0 {
                        c.text(&name, rect(mx, card.y + 14.0, nw + 4.0, 18.0), Font::Small, p.t3, Align::Left);
                        free = mx + nw + 6.0;
                    }
                }
            }
            for k in [0usize, 2, 4] {
                // (2026-11-30 was a Monday)
                let name = date_text(recap::days_from_civil(2026, 11, 30) + k as i64, "ddd");
                c.text(&name, rect(card.x + 14.0, gy + k as f32 * pitch + (side - 16.0) / 2.0, left - 2.0, 16.0), Font::Small, p.t3, Align::Left);
            }
        }
        let hot = match self.hover {
            Some(Hit::Day(day)) => Some(day),
            _ => None,
        };
        let chosen = self.calendar.day;
        let from = c.noted();
        for (i, s) in d.secs.iter().enumerate() {
            let day = d.start + i as i64;
            if day > today {
                break;
            }
            let r = at(i);
            c.fill_round(r, (side * 0.26).min(4.0), ink(step(*s, most)));
            if *s == 0 {
                continue;
            }
            let hit = Hit::Day(day);
            if chosen == Some(day) || hot == Some(day) {
                c.stroke_round(r.inset(-1.5), (side * 0.26).min(4.0) + 1.5, p.t1.fade(if chosen == Some(day) { 1.0 } else { 0.6 }), 1.5);
            }
            c.note(r, Role::Choice, &shown.names[i], St::default().on(chosen == Some(day)), &hit);
            // (the space around a square is part of it)
            self.hits.add(r.inset(-gap / 2.0), hit);
        }
        // (one stop for Tab, then the arrows from a day to the next)
        c.arrange(from, |n| n.iter_mut().for_each(|n| n.group = 0x6361_6c65_6e64_6172));
        // less … more
        let ly = card.bottom() - 26.0;
        let (less, more) = (tr("Less"), tr("More"));
        let mw = c.text_width(more, Font::Small);
        let mut lx = card.right() - 18.0 - mw;
        c.text(more, rect(lx, ly, mw + 2.0, 16.0), Font::Small, p.t3, Align::Left);
        lx -= 8.0;
        for s in (0..5).rev() {
            lx -= 12.0;
            c.fill_round(rect(lx, ly + 2.0, 12.0, 12.0), 3.0, ink(s));
            lx -= 3.0;
        }
        let lw = c.text_width(less, Font::Small);
        c.text(less, rect(lx - 5.0 - lw, ly, lw + 2.0, 16.0), Font::Small, p.t3, Align::Left);
        let days = d.secs.iter().filter(|s| **s > 0).count();
        let sum = if days == 1 { tr("Music on 1 day").to_string() } else { fill(tr("Music on {n} days"), &[&days.to_string()]) };
        c.text(&sum, rect(card.x + 18.0, ly, 260.0, 16.0), Font::Small, p.t2, Align::Left);
        c.note(rect(card.x + 18.0, ly, 260.0, 16.0), Role::Text, &sum, St::default(), &"calendar sum");
        y = card.bottom() + 22.0;
        // the day chosen
        let keys = self.rows.get(base..).map(<[String]>::to_vec).unwrap_or_default();
        if let Some(day) = chosen.filter(|_| !keys.is_empty()) {
            let i = (day - d.start).max(0) as usize;
            let title = date_text(day, "dddd d MMMM yyyy");
            let play = Btn::new(tr("Play this day")).icon(&super::draw::ic::PLAY).primary();
            let bw = c.btn_w(&play);
            let hr = rect(x, y, w - bw - 16.0, 26.0);
            c.text(&title, hr, Font::Large, p.t1, Align::Left);
            c.note(hr, Role::Heading, &title, St::default(), &"calendar day");
            let secs = d.secs.get(i).copied().unwrap_or(0) as u64;
            let plays = d.listens.get(i).copied().unwrap_or(0) as usize;
            c.text(&format!("{} · {}", duration_text(secs), plays_text(plays)), rect(x, y + 27.0, w - bw - 16.0, 20.0), Font::Small, p.t2, Align::Left);
            self.button(c, rect(x + w - bw, y + 8.0, bw, BTN_H), &play, Hit::Recap("play_day"));
            y = self.track_rows(c, x, y + 58.0, w, page, &keys, base, false) + 16.0;
        }
        y
    }

    /// The day under the pointer: its date, the time heard, the song heard most. Over everything of the page.
    pub(super) fn paint_calendar_tip(&mut self, c: &mut Canvas, w: f32) {
        let Some(Hit::Day(day)) = self.hover else { return };
        if self.view != View::Recap || self.now_open || self.modal.is_some() || self.menu.is_some() {
            return;
        }
        let Some(q) = self.hits.rect_of(|h| *h == Hit::Day(day)) else { return };
        let shown = self.calendar_now();
        let Some(i) = usize::try_from(day - shown.days.start).ok().filter(|i| *i < shown.days.secs.len()) else { return };
        let p = self.pal.clone();
        let name = &shown.names[i];
        let song = shown.days.top.get(&(i as u16)).cloned().unwrap_or_default();
        let nw = c.text_width(name, Font::BodyBold).ceil();
        let sw = c.text_width(&song, Font::Small).ceil().min(320.0);
        let (bw, bh) = (nw.max(sw) + 24.0, if song.is_empty() { 30.0 } else { 50.0 });
        let b = rect((q.x + q.w / 2.0 - bw / 2.0).clamp(8.0, (w - bw - 8.0).max(8.0)), q.y - bh - 8.0, bw, bh);
        if self.set.glass {
            self.glass_copy(c, Pane::Menu);
            self.glass_pane(c, b, 11.0, Pane::Menu);
        } else {
            c.soft_shadow(b, 11.0, 10.0, 0.18);
            c.fill_round(b, 11.0, p.solid);
            c.stroke_round(b, 11.0, p.ring, 1.0);
        }
        c.text(name, rect(b.x + 12.0, b.y + 5.0, bw - 24.0, 20.0), Font::BodyBold, p.t1, Align::Center);
        if !song.is_empty() {
            c.text(&song, rect(b.x + 12.0, b.y + 25.0, bw - 24.0, 18.0), Font::Small, parts::readable(p.t2, p.solid), Align::Center);
        }
    }
}

/// For the tests: the calendar as it is.
#[cfg(feature = "test-hook")]
pub fn hook(app: &mut App, cmd: &serde_json::Value, cx: &mut Cx) -> serde_json::Value {
    if let Some(d) = cmd["day"].as_i64() {
        app.calendar.day = None;
        app.calendar_day(d, cx);
    }
    let s = app.calendar_now();
    let keys = app.calendar_keys();
    serde_json::json!({
        "year": s.days.year, "oldest": s.days.oldest, "start": s.days.start, "day": app.calendar.day, "keys": keys,
        "filled": s.days.secs.iter().enumerate().filter(|x| *x.1 > 0).map(|(i, n)| (s.days.start + i as i64, *n, s.names[i].clone())).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_day_is_as_strong_as_it_was_long() {
        assert_eq!([0, 1, 99, 100, 250, 399, 400].map(|s| super::step(s, 399)), [0, 1, 1, 2, 3, 4, 4]);
        assert_eq!(super::step(1, 1), 3);
        assert_eq!(super::step(u32::MAX, u32::MAX), 4);
    }
}
