//! The search (Ctrl+F): a box, and under it the events that hold its words, those to come first. Enter or a click shows
//! the day with the event's details.

use super::{App, Field, Id, OccRef, Peek, color};
use crate::{
    i18n::{self, tr},
    model::Occ,
    tz,
};
use plume_ui::{Align, Canvas, Cx, Font, PaintCx, Rect, icons, parts::FIELD_H, rect};

const ROW: f32 = 52.0;
const HEAD: f32 = 30.0;

#[derive(Default)]
pub struct Search {
    pub text: String,
    /// What was found; the first `ahead` are to come, the others are over.
    pub found: Vec<Occ>,
    pub ahead: usize,
    /// The line Enter opens.
    pub hi: usize,
    pub scroll: f32,
    /// The highlighted line moved with the keys: it is brought into view.
    reveal: bool,
}

impl Search {
    /// Where line `k` starts, from the top of the list (the titles "Upcoming" and "Past" are above their lines).
    fn top(&self, k: usize) -> f32 {
        let heads = (self.ahead > 0) as usize + (k >= self.ahead) as usize;
        k as f32 * ROW + heads as f32 * HEAD
    }

    fn height(&self) -> f32 {
        match self.found.len() {
            0 => 0.0,
            n => self.top(n - 1) + ROW,
        }
    }
}

impl App {
    pub fn open_search(&mut self, cx: &mut Cx) {
        self.close_overlays();
        self.close_field(cx);
        self.settings_open = false;
        self.search = Some(Search::default());
        self.open_field(Field::Search, cx);
    }

    pub(super) fn close_search(&mut self) {
        self.search = None;
        if self.edit_for == Some(Field::Search) {
            self.edit_for = None;
        }
    }

    /// The words or the calendars changed.
    pub(super) fn search_again(&mut self) {
        let now = self.now();
        if let Some(s) = self.search.as_mut() {
            (s.found, s.ahead) = self.store.search(&s.text, now);
            (s.hi, s.scroll) = (0, 0.0);
        }
    }

    /// Enter, Esc and the arrows, from the box or the window. False: not for the search.
    pub(super) fn search_key(&mut self, vk: u16, cx: &mut Cx) -> bool {
        let Some(s) = self.search.as_mut() else { return false };
        let last = s.found.len().saturating_sub(1);
        match vk {
            0x26 => s.hi = s.hi.saturating_sub(1),
            0x28 => s.hi = (s.hi + 1).min(last),
            0x0D => {
                let k = s.hi;
                self.search_pick(k, cx);
                return true;
            }
            0x1B => {
                self.close_search();
                return true;
            }
            _ => return false,
        }
        s.reveal = true;
        true
    }

    /// Shows an event found: its day, and what it is.
    pub(super) fn search_pick(&mut self, k: usize, cx: &mut Cx) {
        let Some(o) = self.search.as_ref().and_then(|s| s.found.get(k)).cloned() else { return };
        self.close_search();
        self.show_occ(&o);
        // (beside the event itself, once it is drawn)
        self.peek = Some(Peek { occ: OccRef::of(&self.store, &o), at: Rect::default() });
        cx.repaint();
    }

    pub(super) fn paint_search(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let Some(s) = self.search.as_ref() else { return };
        let t = self.t.clone();
        let (text, found, ahead, hi) = (s.text.clone(), s.found.clone(), s.ahead, s.hi);
        let (scroll, reveal) = (s.scroll, s.reveal);
        let (total, tops) = (s.height(), (0..found.len()).map(|k| s.top(k)).collect::<Vec<_>>());
        let card = self.sheet(c, cx, 600.0, (cx.h - 60.0).min(620.0));
        self.hits.add(card, Id::Scroll);
        let (x, w) = (card.x + 20.0, card.w - 40.0);
        let field = rect(x, card.y + 20.0, w, FIELD_H + 4.0);
        self.field_box(c, field, Field::Search, &text, tr("Title, place or notes"), Font::Body);
        c.icon(&icons::SEARCH, rect(field.x + 11.0, field.y + 11.0, 16.0, 16.0), t.t3);
        let area = rect(card.x + 10.0, field.bottom() + 10.0, card.w - 20.0, card.bottom() - field.bottom() - 24.0);
        if found.is_empty() {
            let words = if text.trim().is_empty() { tr("Search in the events of the calendars shown.") } else { tr("No event found") };
            c.text(words, rect(area.x, area.y + area.h * 0.36, area.w, 24.0), Font::Body, t.t3, Align::Center);
            return;
        }
        let max = (total - area.h).max(0.0);
        let mut top = scroll;
        if reveal {
            // (with its title above, for the first line)
            let y = tops[hi];
            top = top.min(if hi == 0 { 0.0 } else { y }).max(y + ROW - area.h);
        }
        let top = top.clamp(0.0, max);
        if let Some(s) = self.search.as_mut() {
            (s.scroll, s.reveal) = (top, false);
        }
        c.clip(area);
        for (k, o) in found.iter().enumerate() {
            let y = area.y + tops[k] - top;
            if k == 0 || k == ahead {
                let words = if k < ahead { tr("Upcoming") } else { tr("Past") };
                c.text(words, rect(area.x + 12.0, y - HEAD, area.w - 24.0, HEAD), Font::SmallBold, t.t3, Align::Left);
            }
            let r = rect(area.x, y, area.w - 10.0, ROW - 2.0);
            if r.bottom() < area.y || r.y > area.bottom() {
                continue;
            }
            let id = Id::SearchRow(k);
            let ev = self.store.event(o);
            let (title, place) = (ev.title.clone(), ev.location.clone());
            let col = color(&self.store.color(o));
            let start = tz::date_at(&self.zone(), o.start);
            let mut when = self.when_text(&OccRef::of(&self.store, o));
            if start.y != self.today().y {
                when = format!("{} · {when}", start.y);
            }
            if !place.is_empty() {
                when = format!("{when} · {}", place.replace('\n', " "));
            }
            c.row(r, &format!("{title}, {when}"), self.st(&id).on(k == hi), &id);
            self.hits.add(r.intersect(&area), id);
            c.fill_round(rect(r.x + 12.0, r.y + 10.0, 4.0, r.h - 20.0), 2.0, col);
            c.secret(|c| {
                c.text(&title, rect(r.x + 28.0, r.y + 6.0, r.w - 40.0, 20.0), Font::BodyBold, t.t1, Align::Left);
                c.text(&i18n::cap(&when), rect(r.x + 28.0, r.y + 26.0, r.w - 40.0, 18.0), Font::Small, t.t2, Align::Left);
            });
        }
        c.unclip();
        self.bar_of(c, area, total, top, 4);
    }
}
