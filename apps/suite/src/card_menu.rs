//! The menu of an installed app (the three dots of its tile, or a right click on it): its version, its update when one
//! waits, Set as default, the app on the desktop, its start with Windows (for the apps that have one), its data folder,
//! Remove.

use crate::{
    apps::{self, ALL},
    pages::{autostart_core as core, i18n::fill, tr},
    ui::{Hub, Id},
};
use plume_ui::{
    Canvas, Cx, PaintCx, icons,
    parts::{MenuItem, TITLE_H},
    pt, rect,
};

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

    /// The menu, under its button (above it when the room is below), or where the right click was.
    pub fn paint_menu(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let Some(i) = self.menu else { return };
        self.hits.add(rect(0.0, 0.0, cx.w, cx.h), Id::MenuDim);
        let (app, s) = (ALL[i], self.s);
        let head = match &self.versions.installed[i] {
            Some(v) => format!("{} {v}", app.name()),
            None => app.name().to_string(),
        };
        let offer = self.app_offer(i);
        let update = offer.as_ref().map(|o| format!("{} · {}", tr("Update"), o.version));
        // an installer runs, or the app fetches its tools: nothing that touches its program
        let held = self.installing() || self.defaulting.is_some();
        let fetching = self.fetches[i].as_ref().is_some_and(|f| f.running());
        let line = MenuItem::default();
        let mut items = vec![(MenuItem { off: true, ..MenuItem::new(&head) }, Id::DialogDim), (line, Id::DialogDim)];
        if let (Some(label), Some(o)) = (&update, &offer) {
            items.push((MenuItem { icon: Some(&crate::frame::ic::UPDATE), off: !self.offer_ready(o), ..MenuItem::new(label) }, Id::AppUpdate(i)));
        }
        if let Some(state) = self.defaults[i] {
            let done = state == plume_defaults::State::Default;
            items.push((MenuItem { icon: Some(&icons::STAR), ticked: done, off: done || held, ..MenuItem::new(s.set_default) }, Id::SetDefault(i)));
        }
        for (k, l) in self.menu_lines_now.iter().enumerate() {
            let (icon, ticked) = match l {
                Line::Desktop(_) => (&crate::frame::ic::DESKTOP, false),
                Line::Start(on) => (&crate::frame::ic::START, *on),
                Line::Data => (&icons::FOLDER, false),
            };
            items.push((MenuItem { icon: Some(icon), ticked, ..MenuItem::new(l.label()) }, Id::MenuLine(k)));
        }
        items.push((line, Id::DialogDim));
        items.push((MenuItem { icon: Some(&icons::TRASH), danger: true, off: held || fetching, ..MenuItem::new(s.remove) }, Id::Remove(i)));
        let list: Vec<MenuItem> = items.iter().map(|x| x.0).collect();
        let (w, h) = c.menu_size(&list);
        let a = self.menu_anchor;
        let at = match self.menu_at {
            Some(p) => p,
            None if a.bottom() + 4.0 + h <= cx.h - 8.0 => pt(a.right() - w, a.bottom() + 4.0),
            None => pt(a.right() - w, (a.y - 4.0 - h).max(TITLE_H)),
        };
        self.menu_of(c, cx, at, &items);
    }
}
