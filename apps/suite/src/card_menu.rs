//! The "more" button of an installed app's card (three dots) and its little menu: the app on the desktop, its start
//! with Windows (for the apps that have one), its data folder. Drawn and closed like the list of languages.

use crate::{
    apps::{self, ALL},
    pages::{autostart_core as core, i18n::fill, tr},
    ui::{Hub, Id},
};
use plume_ui::{Align, Canvas, Color, Cx, Font, PaintCx, Rect, m, rect};

/// A line of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// The shortcut on the desktop: there now (true) or not.
    Desktop(bool),
    /// The start with Windows: on now or not.
    Start(bool),
    Data,
}

/// The test builds driven by the test hook do not open File Explorer or the apps: they note what would open.
pub fn testing() -> bool {
    cfg!(feature = "test-hook") && std::env::var_os("PLUME_SUITE_TEST_PORT").is_some()
}

impl Line {
    fn label(self) -> &'static str {
        match self {
            Line::Desktop(false) => tr("Add to desktop"),
            Line::Desktop(true) => tr("Remove from desktop"),
            Line::Start(_) => tr("Start with Windows"),
            Line::Data => tr("Open its data folder"),
        }
    }
}

impl Hub {
    /// The lines of the menu of the app `i`.
    pub fn menu_lines(&self, i: usize) -> Vec<Line> {
        let app = ALL[i];
        let mut v = vec![Line::Desktop(apps::on_desktop(app))];
        if core::switchable(app) {
            v.push(Line::Start(core::starts(app)));
        }
        v.push(Line::Data);
        v
    }

    /// Opens (or closes, when it is already open) the menu of the app `i`.
    pub fn toggle_menu(&mut self, i: usize) {
        self.menu = if self.menu == Some(i) { None } else { Some(i) };
        self.menu_lines_now = self.menu.map(|i| self.menu_lines(i)).unwrap_or_default();
    }

    /// The line `k` of the open menu: does it, says it, closes the menu.
    pub fn menu_act(&mut self, k: usize, cx: &mut Cx) {
        let Some(i) = self.menu.take() else { return };
        let app = ALL[i];
        let Some(line) = self.menu_lines(i).get(k).copied() else { return };
        let name = &[("app", app.name())];
        let text = match line {
            Line::Desktop(there) => match (apps::set_on_desktop(app, !there), there) {
                (true, false) => fill(tr("{app} is on the desktop."), name),
                (true, true) => fill(tr("{app} is no longer on the desktop."), name),
                (false, _) => tr("Couldn't change the desktop shortcut.").to_string(),
            },
            Line::Start(on) => match (core::set_start(app, !on), on) {
                (true, false) => fill(tr("{app} now starts with Windows."), name),
                (true, true) => fill(tr("{app} no longer starts with Windows."), name),
                (false, _) => tr("Couldn't change it.").to_string(),
            },
            Line::Data => {
                let dir = core::data_folder(app);
                if !dir.is_dir() {
                    fill(tr("{app} has not saved anything yet."), name)
                } else {
                    let path = dir.display().to_string();
                    if !testing() {
                        self.win.open(&path);
                    }
                    self.opened = Some(path);
                    fill(tr("The data folder of {app} is open."), name)
                }
            }
        };
        self.menu_lines_now.clear();
        self.say(text, cx);
    }

    /// The menu, under its button (above it when the room is below the list).
    pub fn paint_menu(&mut self, c: &mut Canvas, cx: &PaintCx) {
        if self.menu.is_none() {
            return;
        }
        let t = self.theme.clone();
        let lines = self.menu_lines_now.clone();
        let all = rect(0.0, m::TITLE_H, cx.w, (cx.h - m::TITLE_H).max(0.0));
        self.hits.add(all, Id::MenuDim);
        let line_h = 36.0;
        let switch_w = 36.0 + 16.0;
        let text_w = lines.iter().map(|l| c.text_width(l.label(), Font::Body)).fold(0.0, f32::max);
        let has_switch = lines.iter().any(|l| matches!(l, Line::Start(_)));
        let w = (text_w + 24.0 + 12.0 + if has_switch { switch_w } else { 0.0 }).max(200.0).min(cx.w - 16.0);
        let h = line_h * lines.len() as f32 + 12.0;
        let a = self.menu_anchor;
        let below = a.bottom() + 6.0 + h <= self.view.bottom() || a.y - 6.0 - h < self.view.y;
        let y = if below { a.bottom() + 6.0 } else { a.y - 6.0 - h };
        let x = (a.right() - w).clamp(8.0, (cx.w - 8.0 - w).max(8.0));
        let card = rect(x, y, w, h);
        c.fill_round(card, 14.0, t.solid);
        c.stroke_round(card, 14.0, t.ring, 1.0);
        self.hits.add(card, Id::DialogDim);
        for (k, line) in lines.iter().enumerate() {
            let r = rect(card.x + 6.0, card.y + 6.0 + k as f32 * line_h, w - 12.0, line_h);
            if self.hover == Some(Id::MenuLine(k)) {
                c.fill_round(r, 8.0, t.fill2);
            }
            let tr_w = r.w - 24.0 - if matches!(line, Line::Start(_)) { switch_w } else { 0.0 };
            c.text(line.label(), rect(r.x + 12.0, r.y, tr_w, r.h), Font::Body, t.t1, Align::Left);
            if let Line::Start(on) = line {
                // a small switch on the right, as in the apps
                let pill = rect(r.right() - 12.0 - 36.0, r.y + (r.h - 20.0) / 2.0, 36.0, 20.0);
                c.fill_round(pill, 10.0, if *on { t.accent } else { t.solid2.mix(t.t1, 0.18) });
                c.fill_round(rect(if *on { pill.right() - 18.0 } else { pill.x + 2.0 }, pill.y + 2.0, 16.0, 16.0), 8.0, Color::hex(0xffffff));
            }
            self.hits.add(r, Id::MenuLine(k));
        }
    }

    /// The three dots of the card of the app `i` (32 px high, like the other buttons); notes where the menu goes.
    pub fn paint_more(&mut self, c: &mut Canvas, i: usize, r: Rect) {
        let t = self.theme.clone();
        let id = Id::More(i);
        let (hot, open) = (self.hover == Some(id), self.menu == Some(i));
        c.fill_round(r, r.h / 2.0, if hot || open { t.fill2 } else { t.fill });
        c.glyph('\u{E712}', r, t.t1);
        if r.y >= self.view.y && r.bottom() <= self.view.bottom() {
            self.hits.add(r, id);
        }
        if open {
            self.menu_anchor = r;
        }
    }
}
