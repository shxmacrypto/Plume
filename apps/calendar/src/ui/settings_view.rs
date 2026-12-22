//! The settings page.

use super::{App, Id, MenuAct, lang_choices, lang_index};
use crate::{
    i18n::{self, fill, tr},
    tz::Zone,
};
use plume_ui::{
    Align, Btn, Canvas, Font, Rect, icons,
    parts::{self, BTN_H, PAGE_PAD, Word, word},
    rect,
};

const ROW: f32 = 58.0;

impl App {
    /// Row `i` of a card with a few choices on its right.
    #[allow(clippy::too_many_arguments)]
    fn choice_row(
        &mut self,
        c: &mut Canvas,
        card: Rect,
        i: usize,
        words: (&str, &str),
        key: &'static str,
        opts: &[(&'static str, &str)],
        current: &str,
        area: &Rect,
    ) {
        let labels: Vec<&str> = opts.iter().map(|o| o.1).collect();
        let ids: Vec<Id> = opts.iter().map(|o| Id::Set(key, o.0)).collect();
        let cur = opts.iter().position(|o| o.0 == current).unwrap_or(opts.len());
        let w = c.choices_w(&labels).min(card.w * 0.66);
        let r = c.setting(card, i, ROW, words.0, words.1, w);
        let hot = ids.iter().position(|id| self.hot(id));
        for (q, id) in c.choices(r.centered(w, BTN_H), &labels, cur, hot, &ids).into_iter().zip(ids) {
            self.hits.add(q.intersect(area), id);
        }
    }

    /// Row `i` of a card with a switch.
    #[allow(clippy::too_many_arguments)]
    fn switch_row(&mut self, c: &mut Canvas, card: Rect, i: usize, words: (&str, &str), key: &'static str, on: bool, area: &Rect) {
        let r = c.setting(card, i, ROW, words.0, words.1, parts::TOGGLE_W);
        let id = Id::Set(key, if on { "off" } else { "on" });
        // (one name for its two states: the knob slides from one to the other)
        c.toggle(r, words.0, self.st(&id).on(on), &("switch", key));
        self.hits.add(r.intersect(area), id);
    }

    pub(super) fn paint_settings(&mut self, c: &mut Canvas, page: Rect) {
        let t = self.t.clone();
        let w = (page.w - 2.0 * PAGE_PAD).min(820.0);
        let x = page.x + PAGE_PAD;
        self.button(c, rect(x - 6.0, page.y, BTN_H, BTN_H), &Btn::round(&icons::BACK, word(Word::Back)), Id::SetBack);
        let top = c.page_title(x + 32.0, page.y, w, tr("Settings"), "");
        let area = rect(page.x, top, page.w, page.bottom() - top);
        self.geo.agenda = Rect::default();
        c.clip(area);
        let mut y = area.y - self.settings_scroll;
        let set = self.set.clone();
        y = c.group_title(x, y, w, tr("General"));
        let card = c.rows_card(x, y, w, 6, ROW);
        // the language in use by its own name; a click opens the menu of all of them
        let name = lang_choices()[lang_index(&set.lang)].1;
        let dw = c.drop_w(name);
        let r = c.setting(card, 0, ROW, tr("Language"), "", dw).centered(dw, BTN_H);
        let open = self.menu.as_ref().is_some_and(|m| m.items.iter().any(|i| matches!(i.1, MenuAct::Lang(_))));
        c.drop(r, tr("Language"), name, self.st(&Id::LangMenu).on(open), &Id::LangMenu);
        self.hits.add(r.intersect(&area), Id::LangMenu);
        let themes = [("system", tr("System")), ("dark", tr("Dark")), ("light", tr("Light"))];
        self.choice_row(c, card, 1, (tr("Theme"), ""), "theme", &themes, &set.theme, &area);
        let days = [("auto", tr("Automatic")), ("mon", tr("Monday")), ("sun", tr("Sunday")), ("sat", tr("Saturday"))];
        self.choice_row(c, card, 2, (tr("First day of the week"), ""), "first_day", &days, &set.first_day, &area);
        let clocks = [("auto", tr("Automatic")), ("24", tr("24-hour")), ("12", tr("12-hour"))];
        self.choice_row(c, card, 3, (tr("Time format"), ""), "clock", &clocks, &set.clock, &area);
        // where the hour grid of the week and the day opens
        let h24 = self.h24();
        let hours: Vec<(&'static str, String)> =
            [("0", 0), ("6", 6), ("7", 7), ("8", 8), ("9", 9)].iter().map(|&(v, h)| (v, i18n::time(h * 3600, h24))).collect();
        let hours: Vec<(&'static str, &str)> = hours.iter().map(|(v, l)| (*v, l.as_str())).collect();
        self.choice_row(c, card, 4, (tr("First hour shown"), ""), "day_start", &hours, &set.day_start.to_string(), &area);
        let words = (tr("Week numbers"), tr("Show the week numbers in the month and the week."));
        self.switch_row(c, card, 5, words, "week_numbers", set.week_numbers, &area);
        y = card.bottom() + 24.0;

        y = c.group_title(x, y, w, tr("Reminders"));
        let card = c.rows_card(x, y, w, 4, ROW);
        let befores = [("-1", tr("None")), ("0", "0 min"), ("5", "5 min"), ("10", "10 min"), ("30", "30 min"), ("60", "1 h")];
        let words = (tr("Default reminder"), tr("Given to new events."));
        self.choice_row(c, card, 0, words, "default_reminder", &befores, &set.default_reminder.to_string(), &area);
        let styles = [("popup", tr("Plume popup")), ("toast", tr("Windows notification"))];
        self.choice_row(c, card, 1, (tr("Reminder style"), ""), "reminder_style", &styles, &set.reminder_style, &area);
        let words = (tr("Keep running near the clock"), tr("Closing the window keeps Plume Calendar running for reminders."));
        self.switch_row(c, card, 2, words, "background", set.background, &area);
        let words = (tr("Start with Windows"), tr("Starts in the background, near the clock, for reminders."));
        self.switch_row(c, card, 3, words, "autostart", self.autostart, &area);
        y = card.bottom() + 24.0;

        y = c.group_title(x, y, w, tr("About"));
        let promise = tr("Your agenda, offline. Only the calendars you subscribe to go online, to download them.");
        let ph = c.text_height(promise, w - 36.0, Font::Body);
        let card = rect(x, y, w, 16.0 + 24.0 + ph + 26.0 + 14.0 + BTN_H + 18.0);
        c.card(card);
        let mut cy = card.y + 14.0;
        c.text(&format!("Plume Calendar {}", plume_update::VERSION), rect(x + 18.0, cy, w - 36.0, 22.0), Font::BodyBold, t.t1, Align::Left);
        cy += 26.0;
        c.text_block(promise, rect(x + 18.0, cy, w - 36.0, ph), Font::Body, t.t2);
        cy += ph + 6.0;
        let zone = Zone::local();
        let zname = zone.windows_name().unwrap_or_else(|| zone.tzid());
        let line = fill(tr("Time zone: {}"), &[&format!("{} ({})", zone.tzid(), zname)]);
        c.text(&line, rect(x + 18.0, cy, w - 36.0, 20.0), Font::Small, t.t3, Align::Left);
        let open = Btn::new(tr("Open the data folder")).icon(&icons::FOLDER);
        let r = rect(x + 18.0, card.bottom() - 18.0 - BTN_H, c.btn_w(&open), BTN_H);
        c.btn(r, &open, self.st(&Id::OpenData), &Id::OpenData);
        self.hits.add(r.intersect(&area), Id::OpenData);
        y = card.bottom() + 24.0;
        c.unclip();
        let total = y + self.settings_scroll - area.y;
        self.settings_scroll = self.settings_scroll.min((total - area.h).max(0.0));
        self.bar_of(c, area, total, self.settings_scroll, 2);
    }
}
