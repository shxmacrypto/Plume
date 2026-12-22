//! The four views: month (a grid of six weeks), week and day (an hour grid with an all-day row and the now line),
//! agenda (what is coming, day by day).

use super::{App, Drag, Id, color, paint::event_colors};
use crate::{
    date::{DAY, Date, Wall},
    i18n::{self, fill, tr},
    model::Occ,
    tz,
};
use plume_ui::{
    Align, Btn, Canvas, Font, PaintCx, Rect, icons,
    parts::{self, BTN_H, Role, ink_on, readable},
    rect,
};

pub const HOUR_H: f32 = 52.0;
pub const GUTTER: f32 = 58.0;
pub const AGENDA_DAYS: i64 = 60;
/// A line of the month's cells, and of the all-day row.
const LINE_H: f32 = 22.0;
/// Lines of the all-day row before "N more".
const ALL_DAY_LINES: usize = 3;

/// Lanes for bars spanning days: each item (first column, last column) gets the first lane free on all its columns.
fn lanes(spans: &[(usize, usize)], cols: usize) -> Vec<usize> {
    let mut used: Vec<Vec<bool>> = Vec::new();
    let mut out = Vec::new();
    for &(a, b) in spans {
        let mut lane = 0;
        loop {
            if lane == used.len() {
                used.push(vec![false; cols]);
            }
            if used[lane][a..=b].iter().all(|u| !u) {
                for u in &mut used[lane][a..=b] {
                    *u = true;
                }
                break;
            }
            lane += 1;
        }
        out.push(lane);
    }
    out
}

/// Side-by-side columns for overlapping timed events: (column, columns in its group) for each.
fn columns(items: &[(i64, i64)]) -> Vec<(usize, usize)> {
    let mut out = vec![(0, 1); items.len()];
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by_key(|&i| (items[i].0, -(items[i].1)));
    let mut group: Vec<usize> = Vec::new();
    let mut ends: Vec<i64> = Vec::new();
    let mut group_end = i64::MIN;
    let flush = |group: &mut Vec<usize>, ends: &mut Vec<i64>, out: &mut Vec<(usize, usize)>| {
        let n = ends.len().max(1);
        for &g in group.iter() {
            out[g].1 = n;
        }
        group.clear();
        ends.clear();
    };
    for i in order {
        let (s, e) = items[i];
        let e = e.max(s + 900);
        if s >= group_end && !group.is_empty() {
            flush(&mut group, &mut ends, &mut out);
        }
        let col = match ends.iter().position(|&end| end <= s) {
            Some(c) => {
                ends[c] = e;
                c
            }
            None => {
                ends.push(e);
                ends.len() - 1
            }
        };
        out[i].0 = col;
        group.push(i);
        group_end = group_end.max(e);
        if group.len() == 1 {
            group_end = e;
        }
    }
    flush(&mut group, &mut ends, &mut out);
    out
}

/// How many columns an event may take: its own, and those to its right that nobody uses while it lasts.
fn spread(items: &[(i64, i64)], cols: &[(usize, usize)]) -> Vec<usize> {
    let meet = |a: (i64, i64), b: (i64, i64)| a.0 < b.1.max(b.0 + 1) && b.0 < a.1.max(a.0 + 1);
    (0..items.len())
        .map(|i| {
            let (col, n) = cols[i];
            let next = (0..items.len()).filter(|&j| j != i && cols[j].0 > col && meet(items[i], items[j])).map(|j| cols[j].0).min();
            next.unwrap_or(n) - col
        })
        .collect()
}

impl App {
    fn occ_is_bar(&self, o: &Occ) -> bool {
        o.all_day || o.end - o.start >= DAY
    }

    /// An event on one line: its color on the left edge, its name, then its time when there is room. Filled for one that
    /// lasts whole days, plain for one that starts at an hour: the same shape everywhere.
    #[allow(clippy::too_many_arguments)]
    fn bar(&mut self, c: &mut Canvas, r: Rect, i: usize, text: &str, time: &str, filled: bool, dim: bool) {
        let t = self.t.clone();
        let o = &self.occs[i];
        let col = color(&self.store.color(o));
        let (fill, ink) = event_colors(&t, col);
        let id = Id::Occ(i);
        let hot = self.hot(&id);
        let selected = self.peek.as_ref().is_some_and(|p| p.occ.is(o));
        let a = if dim { 0.4 } else { 1.0 };
        if filled {
            c.fill_round(r, 5.0, if hot || selected { fill.mix(col, 0.25) } else { fill }.fade(a));
        } else if hot || selected {
            c.fill_round(r, 5.0, t.fill);
        }
        c.fill_round(rect(r.x + 1.0, r.y + 2.0, 3.0, r.h - 4.0), 1.5, col.fade(a));
        let x = r.x + 9.0;
        let room = r.right() - 5.0 - x;
        let font = if filled { Font::SmallBold } else { Font::Small };
        let ink = if filled { ink } else { t.t1 };
        c.secret(|c| {
            let tw = if time.is_empty() { 0.0 } else { c.text_width(time, Font::Small).ceil() + 2.0 };
            // the name comes first: the time only when both fit
            let both = tw > 0.0 && c.text_width(text, font) + tw + 6.0 <= room;
            c.text(text, rect(x, r.y, room - if both { tw + 4.0 } else { 0.0 }, r.h), font, ink.fade(a), Align::Left);
            if both {
                c.text(time, rect(r.right() - 5.0 - tw, r.y, tw, r.h), Font::Small, if filled { ink.fade(0.85 * a) } else { t.t3.fade(a) }, Align::Right);
            }
        });
        let name = if time.is_empty() { text.to_string() } else { format!("{text}, {time}") };
        c.note(r, Role::Item, &name, self.st(&id), &id);
        self.hits.add(r, id);
    }

    // ───────────────────────── month ─────────────────────────

    pub(super) fn paint_month(&mut self, c: &mut Canvas, area: Rect) {
        let t = self.t.clone();
        let ws = self.set.week_start();
        let first = self.range().0;
        let wn = if self.set.week_numbers { 34.0 } else { 0.0 };
        let mut r = area;
        let head = r.cut_top(26.0);
        let cw = (r.w - wn) / 7.0;
        let weeks = self.weeks_shown();
        let ch = r.h / weeks as f32;
        for k in 0..7 {
            let wd = (ws + k) % 7;
            c.text(&i18n::day_short(wd), rect(head.x + wn + k as f32 * cw + 10.0, head.y, cw - 10.0, head.h), Font::SmallBold, t.t3, Align::Left);
        }
        let grid = rect(r.x + wn, r.y, cw * 7.0, ch * weeks as f32);
        self.geo.month = grid;
        self.geo.cell_w = cw;
        self.geo.cell_h = ch;
        self.geo.weeks = weeks;
        self.geo.month_first = Some(first);
        self.geo.days.clear();
        self.geo.grid = Rect::default();
        self.geo.allday = Rect::default();
        c.card(grid);
        let today = self.today();
        let z = self.zone();
        let drag = self.drag_days();
        let dragging = match self.drag {
            Drag::MoveDays { occ, .. } => Some(occ),
            _ => None,
        };
        let h24 = self.h24();
        for row in 0..weeks {
            let y = grid.y + row as f32 * ch;
            if row > 0 {
                c.hline(grid.x, y, grid.w, t.sep);
            }
            let d0 = first.add_days(row as i64 * 7);
            if wn > 0.0 {
                c.text(&d0.add_days(3).iso_week().to_string(), rect(r.x, y + 8.0, wn - 6.0, 18.0), Font::Small, t.t3, Align::Center);
            }
            for col in 0..7 {
                let d = d0.add_days(col);
                let cell = rect(grid.x + col as f32 * cw, y, cw, ch);
                if col > 0 && row == 0 {
                    c.vline(cell.x, grid.y, grid.h, t.sep);
                }
                let id = Id::Cell(d.days());
                if let Some((a, b)) = drag
                    && d >= a
                    && d <= b
                {
                    c.fill(cell.inset(1.0), t.accent.fade(0.2));
                } else if d == today {
                    c.fill(cell.inset(1.0), t.accent.fade(if t.dark { 0.14 } else { 0.09 }));
                } else if self.hot(&id) {
                    c.fill(cell.inset(1.0), t.hover.fade(0.5));
                }
                if d == self.selected {
                    c.stroke_round(cell.inset(2.5), 9.0, t.accent.fade(0.75), 1.5);
                    // (one stop for Tab: the arrows go from day to day)
                    c.note(cell, Role::Item, &i18n::long_date(d), self.st(&id).on(true), &id);
                }
                let label = if d.d == 1 { i18n::first_of_month(d) } else { d.d.to_string() };
                let font = if d == today || d.d == 1 { Font::SmallBold } else { Font::Small };
                let lw = (c.text_width(&label, font).ceil() + 12.0).max(24.0);
                let num = rect(cell.x + 5.0, cell.y + 5.0, lw, 22.0);
                if d == today {
                    c.fill_round(num, 11.0, t.accent);
                }
                let ink = if d == today {
                    ink_on(t.accent)
                } else if d.m != self.anchor.m {
                    t.t4
                } else {
                    t.t1
                };
                c.text(&label, num, font, ink, Align::Center);
                self.hits.add(cell, id);
            }
            // events of the week
            let week_from = tz::day_start(&z, d0);
            let week_to = tz::day_start(&z, d0.add_days(7));
            let col_of = |tt: i64| -> i64 { tz::date_at(&z, tt).days() - d0.days() };
            let mut bars: Vec<(usize, usize, usize)> = Vec::new();
            let mut singles: Vec<Vec<usize>> = vec![Vec::new(); 7];
            for (i, o) in self.occs.iter().enumerate() {
                if o.end <= week_from || o.start >= week_to {
                    continue;
                }
                let a = col_of(o.start).clamp(0, 6) as usize;
                let b = col_of((o.end - 1).max(o.start)).clamp(0, 6) as usize;
                if self.occ_is_bar(o) || a != b {
                    bars.push((i, a, b));
                } else {
                    singles[a].push(i);
                }
            }
            let ln = lanes(&bars.iter().map(|x| (x.1, x.2)).collect::<Vec<_>>(), 7);
            let cap = (((ch - 33.0) / LINE_H).floor() as usize).max(1);
            // lines needed per column
            let mut need = [0usize; 7];
            for (k, (_, a, b)) in bars.iter().enumerate() {
                for n in need.iter_mut().take(*b + 1).skip(*a) {
                    *n = (*n).max(ln[k] + 1);
                }
            }
            let mut total = need;
            for col in 0..7 {
                total[col] = need[col] + singles[col].len();
            }
            let visible: Vec<usize> = (0..7).map(|col| if total[col] > cap { cap - 1 } else { cap }).collect();
            let top = y + 31.0;
            // bars, cut where a column has no room
            for (k, (i, a, b)) in bars.iter().enumerate() {
                let lane = ln[k];
                let mut col = *a;
                while col <= *b {
                    if lane >= visible[col] {
                        col += 1;
                        continue;
                    }
                    let start = col;
                    while col < *b && lane < visible[col + 1] {
                        col += 1;
                    }
                    let o = &self.occs[*i];
                    let ev = self.store.event(o);
                    let title = ev.title.clone();
                    let time = if !o.all_day && start == *a && col_of(o.start) >= 0 { i18n::time(z.to_wall(o.start).secs, h24) } else { String::new() };
                    // one that goes on past the week runs to the edge
                    let left = if start == *a && col_of(o.start) >= 0 { 4.0 } else { 0.0 };
                    let right = if col == *b && col_of((o.end - 1).max(o.start)) <= 6 { 4.0 } else { 0.0 };
                    let x = grid.x + start as f32 * cw + left;
                    let br = rect(x, top + lane as f32 * LINE_H, (col - start + 1) as f32 * cw - left - right, LINE_H - 2.0);
                    self.bar(c, br, *i, &title, &time, true, dragging == Some(*i));
                    col += 1;
                }
            }
            // single-day events
            for col in 0..7 {
                let mut shown = 0;
                for (line, &i) in (need[col]..visible[col].max(need[col])).zip(singles[col].iter()) {
                    let title = self.store.event(&self.occs[i]).title.clone();
                    let time = i18n::time(z.to_wall(self.occs[i].start).secs, h24);
                    let rr = rect(grid.x + col as f32 * cw + 4.0, top + line as f32 * LINE_H, cw - 8.0, LINE_H - 2.0);
                    self.bar(c, rr, i, &title, &time, false, dragging == Some(i));
                    shown += 1;
                }
                let hidden = total[col] - need[col].min(visible[col]) - shown;
                if total[col] > cap && hidden > 0 {
                    let d = d0.add_days(col as i64);
                    let words = fill(tr("{} more"), &[&hidden.to_string()]);
                    let rr = rect(grid.x + col as f32 * cw + 5.0, top + (cap - 1) as f32 * LINE_H + 1.0, cw - 10.0, LINE_H - 3.0);
                    self.more(c, rr, &words, Id::More(d.days()));
                }
            }
        }
    }

    /// "3 more": as wide as its words.
    fn more(&mut self, c: &mut Canvas, r: Rect, words: &str, id: Id) {
        let t = self.t.clone();
        let w = (c.text_width(words, Font::SmallBold).ceil() + 18.0).min(r.w);
        let q = rect(r.x, r.y, w, r.h);
        c.fill_round(q, q.h / 2.0, if self.hot(&id) { t.fill2 } else { t.fill });
        c.secret(|c| c.text(words, q, Font::SmallBold, t.t1, Align::Center));
        c.note(q, Role::Button, words, self.st(&id), &id);
        self.hits.add(q, id);
    }

    // ───────────────────────── week and day ─────────────────────────

    pub(super) fn paint_week(&mut self, c: &mut Canvas, area: Rect, cx: &mut PaintCx) {
        let t = self.t.clone();
        let (a, b) = self.range();
        let days: Vec<Date> = (0..(b.days() - a.days())).map(|k| a.add_days(k)).collect();
        let n = days.len();
        let z = self.zone();
        let h24 = self.h24();
        let today = self.today();
        let now = self.now();
        let r = area;
        c.card(r);
        let inner = r.inset(1.0);
        let col_x = inner.x + GUTTER;
        let col_w = (inner.w - GUTTER - 10.0) / n as f32;
        // head: day names and numbers
        let head = rect(inner.x, inner.y, inner.w, if n == 1 { 0.0 } else { 58.0 });
        // today's column, from its name to the end of the day
        let today_x = days.iter().position(|d| *d == today).filter(|_| n > 1).map(|k| col_x + k as f32 * col_w);
        if let Some(x) = today_x {
            c.fill(rect(x, inner.y, col_w, inner.h), t.accent.fade(if t.dark { 0.13 } else { 0.08 }));
            c.fill(rect(x, inner.y, col_w, 2.0), t.accent);
        }
        if self.set.week_numbers && n > 1 {
            c.text(
                &format!("{} {}", tr("W"), a.add_days(3.min(n as i64 - 1)).iso_week()),
                rect(head.x, head.y, GUTTER, head.h),
                Font::SmallBold,
                t.t3,
                Align::Center,
            );
        }
        // (a single day has its name in the title of the page)
        for (k, d) in days.iter().enumerate().filter(|_| n > 1) {
            let x = col_x + k as f32 * col_w;
            let cell = rect(x, head.y, col_w, head.h);
            let id = Id::DayHead(d.days());
            if self.hot(&id) {
                c.fill_round(cell.inset(4.0), 10.0, t.hover);
            }
            c.text(
                &i18n::day_short(d.weekday()),
                rect(x, head.y + 7.0, col_w, 18.0),
                if *d == today { Font::SmallBold } else { Font::Small },
                if *d == today { readable(t.accent, t.bg) } else { t.t2 },
                Align::Center,
            );
            let num = rect(x + col_w / 2.0 - 15.0, head.y + 26.0, 30.0, 28.0);
            if *d == today {
                c.fill_round(num, 14.0, t.accent);
            }
            c.text(&d.d.to_string(), num, Font::Large, if *d == today { ink_on(t.accent) } else { t.t1 }, Align::Center);
            c.note(cell, Role::Button, &i18n::long_date(*d), self.st(&id), &id);
            self.hits.add(cell, id);
        }
        // all-day row
        let day_from = |d: Date| tz::day_start(&z, d);
        let mut bars: Vec<(usize, usize, usize)> = Vec::new();
        for (i, o) in self.occs.iter().enumerate() {
            if !self.occ_is_bar(o) {
                continue;
            }
            let ca = (tz::date_at(&z, o.start).days() - a.days()).clamp(0, n as i64 - 1) as usize;
            let cb = (tz::date_at(&z, (o.end - 1).max(o.start)).days() - a.days()).clamp(0, n as i64 - 1) as usize;
            bars.push((i, ca, cb));
        }
        let ln = lanes(&bars.iter().map(|x| (x.1, x.2)).collect::<Vec<_>>(), n);
        let lanes_n = ln.iter().map(|l| l + 1).max().unwrap_or(0);
        let most = if self.allday_open { 10 } else { ALL_DAY_LINES };
        let shown_lanes = lanes_n.min(most);
        let more = lanes_n > ALL_DAY_LINES;
        // "All-day" on one line when it fits the gutter, otherwise on two (several languages say it in two words)
        let label = tr("All-day");
        let two_lines = c.text_width(label, Font::Small) > GUTTER - 4.0;
        let ad_h = (shown_lanes.max(1) as f32 * LINE_H + 8.0 + if more { LINE_H } else { 0.0 }).max(if two_lines { 36.0 } else { 30.0 });
        let allday = rect(inner.x, head.bottom(), inner.w, ad_h);
        c.hline(inner.x, allday.y, inner.w, t.sep);
        if two_lines {
            c.text_block(label, rect(allday.x + 4.0, allday.y + 2.0, GUTTER - 4.0, allday.h - 2.0), Font::Small, t.t2);
        } else {
            c.text(label, rect(allday.x + 2.0, allday.y + 5.0, GUTTER - 4.0, 20.0), Font::Small, t.t2, Align::Center);
        }
        let drag_days = self.drag_days();
        for (k, d) in days.iter().enumerate() {
            let cell = rect(col_x + k as f32 * col_w, allday.y, col_w, allday.h);
            if let Some((da, db)) = drag_days
                && *d >= da
                && *d <= db
            {
                c.fill(cell.inset(1.0), t.accent.fade(0.2));
            }
            self.hits.add(cell, Id::AllDay(d.days()));
        }
        let moving = match self.drag {
            Drag::MoveDays { occ, .. } | Drag::Move { occ, .. } | Drag::Resize { occ, .. } => Some(occ),
            _ => None,
        };
        for (k, (i, ca, cb)) in bars.iter().enumerate() {
            if ln[k] >= most {
                continue;
            }
            let o = &self.occs[*i];
            // one that began before or ends after the days shown runs to the edge
            let left = if tz::date_at(&z, o.start) >= a { 3.0 } else { 0.0 };
            let right = if o.end <= day_from(b) { 3.0 } else { 0.0 };
            let x = col_x + *ca as f32 * col_w + left;
            let br = rect(x, allday.y + 4.0 + ln[k] as f32 * LINE_H, (cb - ca + 1) as f32 * col_w - left - right, LINE_H - 2.0);
            let title = self.store.event(o).title.clone();
            self.bar(c, br, *i, &title, "", true, moving == Some(*i));
        }
        if more {
            let words = if self.allday_open { "−".to_string() } else { fill(tr("{} more"), &[&(lanes_n - ALL_DAY_LINES).to_string()]) };
            self.more(c, rect(col_x + 4.0, allday.bottom() - LINE_H, 200.0, LINE_H - 4.0), &words, Id::AllDayMore);
        }
        // the hour grid
        let grid = rect(inner.x, allday.bottom(), inner.w, inner.bottom() - allday.bottom());
        c.hline(inner.x, grid.y, inner.w, t.sep);
        let max = (24.0 * HOUR_H - grid.h).max(0.0);
        if let Some(s) = self.scroll_to.take() {
            self.scroll = s;
        }
        self.scroll = self.scroll.clamp(0.0, max);
        self.geo.grid = grid;
        self.geo.col_x = col_x;
        self.geo.col_w = col_w;
        self.geo.days = days.clone();
        self.geo.hour_h = HOUR_H;
        self.geo.allday = allday;
        self.geo.month_first = None;
        self.geo.month = Rect::default();
        let y0 = grid.y - self.scroll;
        c.clip(grid);
        for (k, d) in days.iter().enumerate() {
            let x = col_x + k as f32 * col_w;
            self.hits.add(rect(x, grid.y, col_w, grid.h), Id::Grid(d.days()));
        }
        // the time it is, in the margin: the hour under it steps aside
        let now_y = days.contains(&today).then(|| y0 + z.to_wall(now).secs as f32 / 3600.0 * HOUR_H);
        for h in 0..24 {
            let y = y0 + h as f32 * HOUR_H;
            if h > 0 {
                c.hline(col_x - 6.0, y, inner.right() - col_x - 4.0, t.sep);
                if y > grid.y + 6.0 && now_y.is_none_or(|ny| (ny - y).abs() > 14.0) {
                    c.text(&i18n::hour_label(h, h24), rect(inner.x, y - 9.0, GUTTER - 12.0, 18.0), Font::Small, t.t2, Align::Right);
                }
            }
            c.hline(col_x, y + HOUR_H / 2.0, inner.right() - col_x - 4.0, t.sep.fade(0.45));
        }
        for k in 0..n {
            c.vline(col_x + k as f32 * col_w, grid.y, grid.h, t.sep);
        }
        // timed events, per day
        let y_of = |w: Wall| y0 + w.secs as f32 / 3600.0 * HOUR_H;
        for (k, d) in days.iter().enumerate() {
            let x = col_x + k as f32 * col_w;
            let ds = day_from(*d);
            let de = day_from(d.add_days(1));
            let items: Vec<usize> = (0..self.occs.len())
                .filter(|&i| !self.occ_is_bar(&self.occs[i]) && self.occs[i].start < de && self.occs[i].end.max(self.occs[i].start + 1) > ds)
                .collect();
            let spans: Vec<(i64, i64)> = items.iter().map(|&i| (self.occs[i].start.max(ds), self.occs[i].end.min(de))).collect();
            let cols = columns(&spans);
            let wide = spread(&spans, &cols);
            for (j, &i) in items.iter().enumerate() {
                let o = self.occs[i].clone();
                let (s, e) = spans[j];
                let top = y_of(z.to_wall(s));
                let bottom = if e >= de { y0 + 24.0 * HOUR_H } else { y_of(z.to_wall(e)) };
                let (cl, cn) = cols[j];
                let w = (col_w - 6.0) / cn as f32;
                let br = rect(x + 3.0 + cl as f32 * w, top + 1.0, w * wide[j] as f32 - 2.0, (bottom - top - 2.0).max(18.0));
                self.block(c, br, i, &o, moving == Some(i), e < de || e == o.end);
            }
            // the now line
            if *d == today && now >= ds && now < de {
                let y = y_of(z.to_wall(now));
                c.fill(rect(x, y - 1.0, col_w, 2.0), t.red);
                c.fill_round(rect(x - 5.0, y - 5.0, 10.0, 10.0), 5.0, t.red);
                cx.animate = false;
            }
        }
        if let Some(y) = now_y {
            // ("10:20 AM" does not fit there; the hours above and below say which half of the day it is)
            let label = i18n::time(z.to_wall(now).secs, h24);
            c.text(label.split(' ').next().unwrap_or(&label), rect(inner.x, y - 9.0, GUTTER - 9.0, 18.0), Font::SmallBold, readable(t.red, t.bg), Align::Right);
        }
        // what a drag is about to make
        let ghost = match self.drag.clone() {
            Drag::Move { occ, start, .. } => self.occs.get(occ).map(|o| (start, start + (o.end - o.start), Some(occ))),
            Drag::Resize { occ, end } => self.occs.get(occ).map(|o| (o.start, end, Some(occ))),
            _ => self.drag_range().map(|(s, e)| (s, e, None)),
        };
        if let Some((s, e, occ)) = ghost {
            let sd = tz::date_at(&z, s);
            if let Some(k) = days.iter().position(|d| *d == sd) {
                let x = col_x + k as f32 * col_w;
                let top = y_of(z.to_wall(s));
                let ew = z.to_wall(e);
                let bottom = if ew.date > sd { y0 + 24.0 * HOUR_H } else { y_of(ew) };
                let br = rect(x + 2.0, top + 1.0, col_w - 6.0, (bottom - top - 2.0).max(18.0));
                let col = occ.and_then(|i| self.occs.get(i)).map(|o| color(&self.store.color(o))).unwrap_or(t.accent);
                let (fill_c, ink) = event_colors(&t, col);
                c.fill_round(br, 7.0, fill_c);
                c.stroke_round(br, 7.0, col, 1.5);
                let title = occ.and_then(|i| self.occs.get(i)).map(|o| self.store.event(o).title.clone()).unwrap_or_else(|| tr("New event").to_string());
                c.text(&title, rect(br.x + 8.0, br.y + 3.0, br.w - 12.0, 18.0), Font::SmallBold, ink, Align::Left);
                let times = format!("{} – {}", i18n::time(z.to_wall(s).secs, h24), i18n::time(ew.secs, h24));
                c.text(&times, rect(br.x + 8.0, br.y + 20.0, br.w - 12.0, 16.0), Font::Small, ink, Align::Left);
            }
        }
        c.unclip();
        self.bar_of(c, grid, 24.0 * HOUR_H, self.scroll, 0);
    }

    /// A timed event in the hour grid.
    fn block(&mut self, c: &mut Canvas, r: Rect, i: usize, o: &Occ, dim: bool, ends_here: bool) {
        let t = self.t.clone();
        let ev = self.store.event(o).clone();
        let col = color(&self.store.color(o));
        let (fill, ink) = event_colors(&t, col);
        let a = if dim { 0.35 } else { 1.0 };
        let hot = self.hot(&Id::Occ(i)) || self.hot(&Id::Resize(i));
        let selected = self.peek.as_ref().is_some_and(|p| p.occ.is(o));
        c.fill_round(r, 7.0, if hot || selected { fill.mix(col, 0.22) } else { fill }.fade(a));
        c.fill_round(rect(r.x, r.y, 3.5, r.h), 1.75, col.fade(a));
        if selected {
            c.stroke_round(r, 7.0, col, 1.5);
        }
        let z = self.zone();
        let h24 = self.h24();
        let times = format!("{} – {}", i18n::time(z.to_wall(o.start).secs, h24), i18n::time(z.to_wall(o.end).secs, h24));
        c.clip(r.inset_xy(0.0, 1.0));
        c.secret(|c| {
            const LINE: f32 = 15.0;
            let (x, w) = (r.x + 9.0, r.w - 13.0);
            // how many lines the block holds; the name takes what it needs, the time and the place what is left
            let lines = (((r.h - 4.0) / LINE).floor() as usize).max(1);
            let start = i18n::time(z.to_wall(o.start).secs, h24);
            if lines == 1 {
                let y = r.y + ((r.h.min(24.0) - LINE) / 2.0).max(0.0);
                let tw = c.text_width(&start, Font::Small).ceil() + 2.0;
                let both = c.text_width(&ev.title, Font::SmallBold) + tw + 8.0 <= w;
                c.text(&ev.title, rect(x, y, w - if both { tw + 6.0 } else { 0.0 }, LINE), Font::SmallBold, ink.fade(a), Align::Left);
                if both {
                    c.text(&start, rect(x + w - tw, y, tw, LINE), Font::Small, ink.fade(0.85 * a), Align::Right);
                }
                return;
            }
            let need = (c.text_height(&ev.title, w, Font::SmallBold) / LINE).round().max(1.0) as usize;
            // (where the block is says its hours: the name may take all the lines)
            let title_lines = need.min(lines);
            let title_h = title_lines as f32 * LINE;
            let mut y = r.y + 3.0;
            if title_lines == 1 {
                c.text(&ev.title, rect(x, y, w, LINE), Font::SmallBold, ink.fade(a), Align::Left);
            } else {
                c.clip(rect(x, y, w, title_h));
                c.text_block(&ev.title, rect(x, y, w, title_h), Font::SmallBold, ink.fade(a));
                c.unclip();
            }
            y += title_h;
            let mut left = lines - title_lines;
            if left > 0 {
                let line = if c.text_width(&times, Font::Small) <= w { &times } else { &start };
                c.text(line, rect(x, y, w, LINE), Font::Small, ink.fade(0.85 * a), Align::Left);
                y += LINE;
                left -= 1;
            }
            if left > 0 && !ev.location.is_empty() {
                c.text(&ev.location, rect(x, y, w, LINE), Font::Small, ink.fade(0.85 * a), Align::Left);
            }
        });
        c.unclip();
        let id = Id::Occ(i);
        c.note(r, Role::Item, &format!("{}, {times}", ev.title), self.st(&id), &id);
        self.hits.add(r, Id::Occ(i));
        if ends_here && !self.store.cals[o.cal].read_only() {
            self.hits.add(rect(r.x, r.bottom() - 6.0, r.w, 7.0), Id::Resize(i));
        }
    }

    // ───────────────────────── agenda ─────────────────────────

    /// What is coming, day by day: the date on the left, its events on the right. An event of several days is said once.
    pub(super) fn paint_agenda(&mut self, c: &mut Canvas, area: Rect) {
        let t = self.t.clone();
        let z = self.zone();
        let h24 = self.h24();
        let (today, now) = (self.today(), self.now());
        let (a, _) = self.range();
        let r = area;
        self.geo.agenda = r;
        self.geo.days.clear();
        self.geo.month_first = None;
        self.geo.grid = Rect::default();
        self.geo.month = Rect::default();
        if self.occs.is_empty() {
            (self.agenda_h, self.agenda_scroll) = (0.0, 0.0);
            let y = c.empty(r, &super::paint::CALENDAR, tr("Nothing planned"), &fill(tr("Nothing in the next {} days."), &[&AGENDA_DAYS.to_string()]));
            let b = Btn::new(tr("New event")).icon(&icons::PLUS).primary();
            let bw = c.btn_w(&b);
            self.button(c, rect(r.x + ((r.w - bw) / 2.0).round(), y, bw, BTN_H), &b, Id::NewEventHere);
            return;
        }
        const TIME_W: f32 = 104.0;
        // the dates' column holds the widest name shown under a number ("Aujourd'hui")
        let day_name = |d: Date| if d == today { tr("Today").to_string() } else { format!("{} {}", i18n::day_short(d.weekday()), i18n::month_short(d.m)) };
        let mut date_w = 76.0f32;
        for k in 0..AGENDA_DAYS {
            let d = a.add_days(k);
            let font = if d == today { Font::SmallBold } else { Font::Small };
            date_w = date_w.max(c.text_width(&day_name(d), font).ceil() + 16.0);
        }
        let w = r.w.min(860.0);
        // the calendar's name only says something when there are several
        let several = self.store.cals.iter().filter(|c| c.visible).count() > 1;
        let mut y = r.y - self.agenda_scroll;
        c.clip(r);
        for k in 0..AGENDA_DAYS {
            let d = a.add_days(k);
            let (ds, de) = (tz::day_start(&z, d), tz::day_start(&z, d.add_days(1)));
            // an event already told on an earlier day is not told again
            let items: Vec<usize> = (0..self.occs.len())
                .filter(|&i| self.occs[i].start < de && self.occs[i].end.max(self.occs[i].start + 1) > ds && (k == 0 || self.occs[i].start >= ds))
                .collect();
            if items.is_empty() && d != today {
                continue;
            }
            // one line for a whole day with nothing more to say, two for the others
            let short = |i: usize| self.occs[i].all_day && self.occs[i].end <= de && self.agenda_sub(i).is_empty();
            let rows: Vec<f32> = items.iter().map(|&i| if short(i) { 40.0 } else { 50.0 }).collect();
            let card = rect(r.x + date_w, y, w - date_w, rows.iter().sum::<f32>().max(44.0) + 8.0);
            let seen = card.bottom() > r.y && card.y < r.bottom();
            if seen {
                // the date: its number, its day, its month when it changes
                let on = d == today;
                let ink = if on { readable(t.accent, t.bg) } else { t.t1 };
                c.text(&d.d.to_string(), rect(r.x, y + 2.0, date_w - 12.0, 30.0), Font::Hero, ink, Align::Center);
                c.text(
                    &day_name(d),
                    rect(r.x, y + 30.0, date_w - 12.0, 18.0),
                    if on { Font::SmallBold } else { Font::Small },
                    if on { ink } else { t.t2 },
                    Align::Center,
                );
                c.card(card);
            }
            if items.is_empty() {
                c.text(tr("Nothing planned"), rect(card.x + 18.0, card.y, card.w - 36.0, card.h), Font::Body, t.t3, Align::Left);
            }
            let mut ry = card.y + 4.0;
            for (j, (&i, rh)) in items.iter().zip(rows).enumerate() {
                let row = rect(card.x + 4.0, ry, card.w - 8.0, rh);
                ry += rh;
                if row.bottom() <= r.y || row.y >= r.bottom() {
                    continue;
                }
                let o = self.occs[i].clone();
                let title = self.store.event(&o).title.clone();
                let col = color(&self.store.color(&o));
                let id = Id::AgendaRow(i);
                if j > 0 {
                    c.hline(row.x + 14.0, row.y, row.w - 28.0, t.sep);
                }
                let last = tz::date_at(&z, (o.end - 1).max(o.start));
                let whole = o.all_day || (o.start <= ds && o.end >= de);
                let (first_line, second) = if whole && last > d {
                    // several days: until when
                    (tr("All day").to_string(), fill(tr("until {}"), &[&i18n::short_date(last)]))
                } else if whole {
                    (tr("All day").to_string(), String::new())
                } else {
                    let from = if o.start < ds { "…".to_string() } else { i18n::time(z.to_wall(o.start).secs, h24) };
                    let to = if o.end > de { "…".to_string() } else { i18n::time(z.to_wall(o.end).secs, h24) };
                    (from, to)
                };
                c.row(row, &format!("{title}, {first_line}"), self.st(&id).on(self.peek.as_ref().is_some_and(|p| p.occ.is(&o))), &id);
                self.hits.add(row.intersect(&r), id);
                c.fill_round(rect(row.x + 10.0, row.y + 8.0, 4.0, rh - 16.0), 2.0, col);
                let sub = self.agenda_sub(i);
                let running = !whole && o.start <= now && o.end > now;
                let cal = if several { self.store.cals[o.cal].name.clone() } else { String::new() };
                c.secret(|c| {
                    // the hours, one under the other when the row has two lines
                    let tx = row.x + 26.0;
                    if !second.is_empty() {
                        let top = row.y + (rh - 36.0) / 2.0;
                        c.text(&first_line, rect(tx, top, TIME_W, 18.0), Font::Body, t.t1, Align::Left);
                        c.text(&second, rect(tx, top + 18.0, TIME_W, 18.0), Font::Small, t.t3, Align::Left);
                    } else {
                        c.text(&first_line, rect(tx, row.y, TIME_W, rh), Font::Body, t.t1, Align::Left);
                    }
                    let mut end = row.right() - 14.0;
                    if running {
                        let bw = c.text_width(tr("Now"), Font::SmallBold).ceil() + 16.0;
                        c.badge(end - bw, row.y + rh / 2.0, tr("Now"), t.accent);
                        end -= bw + 12.0;
                    }
                    if !cal.is_empty() {
                        let cw = c.text_width(&cal, Font::Small).ceil().min(150.0) + 2.0;
                        c.text(&cal, rect(end - cw, row.y, cw, rh), Font::Small, t.t3, Align::Right);
                        end -= cw + 12.0;
                    }
                    let x = tx + TIME_W + 8.0;
                    let top = row.y + if sub.is_empty() { (rh - 20.0) / 2.0 } else { (rh - 38.0) / 2.0 };
                    c.text(&title, rect(x, top, (end - x).max(20.0), 20.0), Font::BodyBold, t.t1, Align::Left);
                    c.text(&sub, rect(x, top + 20.0, (end - x).max(20.0), 18.0), Font::Small, t.t2, Align::Left);
                });
            }
            y = card.bottom() + 12.0;
        }
        c.unclip();
        self.agenda_h = y + self.agenda_scroll - r.y;
        self.agenda_scroll = self.agenda_scroll.min((self.agenda_h - r.h).max(0.0));
        self.bar_of(c, rect(r.x, r.y, r.w + parts::PAGE_PAD - 6.0, r.h), self.agenda_h, self.agenda_scroll, 1);
    }

    /// The second line of an event in the agenda: where, and that it comes back.
    fn agenda_sub(&self, i: usize) -> String {
        let o = &self.occs[i];
        let place = &self.store.event(o).location;
        match (o.rid.is_some() || self.store.event(o).rrule.is_some(), place.is_empty()) {
            (false, _) => place.clone(),
            (true, true) => tr("Repeating event").to_string(),
            (true, false) => format!("{place} · {}", tr("Repeating event")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lanes_and_columns() {
        assert_eq!(lanes(&[(0, 2), (1, 3), (3, 4), (0, 0)], 7), vec![0, 1, 0, 1]);
        // three overlapping, then a lone one
        let c = columns(&[(0, 3600), (1800, 5400), (3000, 4000), (7200, 9000)]);
        assert_eq!(c, vec![(0, 3), (1, 3), (2, 3), (0, 1)]);
        // an event takes the columns that nobody uses beside it: the third one meets only the first two
        let items = [(0, 3600), (0, 1800), (1800, 3600), (0, 600)];
        let c = columns(&items);
        assert_eq!((spread(&items, &c), c), (vec![1, 1, 2, 1], vec![(0, 3), (1, 3), (1, 3), (2, 3)]));
        // back to back: same column
        let c = columns(&[(0, 3600), (3600, 7200)]);
        assert_eq!(c, vec![(0, 1), (0, 1)]);
    }
}
