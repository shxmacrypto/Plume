//! The window's menus: the drop-down lists of the settings, and what can be done with an item (a right click on it, or the
//! Menu key). Each line is something the window already does by a click elsewhere (`Hit`).

use super::{App, Hit, draw::ic, settings_view};
use crate::{
    i18n::{fill, tr},
    model::Model,
    settings::Limit,
    store::{Item, Kind, Source},
};
use plume_ui::{Canvas, Cx, Pt, icons, icons::Icon, parts::MenuItem, pt, rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuOf {
    /// The languages.
    Lang,
    /// The choices of a limit of the history.
    Limit(Limit),
    /// What can be done with an item.
    Row(u64),
}

/// The menu that is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Menu {
    pub of: MenuOf,
    /// The line under the mouse or the arrow keys.
    pub hi: Option<usize>,
    /// Where it was asked (an item's; the others hang from their button).
    at: Pt,
}

/// A line of a menu. Without `hit`: a line of separation.
#[derive(Default)]
pub struct Line {
    pub words: String,
    icon: Option<&'static Icon>,
    keys: &'static str,
    ticked: bool,
    danger: bool,
    pub hit: Option<Hit>,
}

impl Line {
    fn new(words: impl Into<String>, hit: Hit) -> Line {
        Line { words: words.into(), hit: Some(hit), ..Line::default() }
    }

    fn icon(self, icon: &'static Icon, keys: &'static str) -> Line {
        Line { icon: Some(icon), keys, ..self }
    }
}

/// What a source of copies is called.
pub fn source_name(m: &Model, s: &Source) -> String {
    match s {
        Source::App(a) => m.origin(a).name,
        Source::Site(s) => s.clone(),
    }
}

fn item_lines(m: &Model, it: &Item, only: Option<&Source>) -> Vec<Line> {
    let id = it.id;
    let mut v = vec![Line::new(tr("Copy"), Hit::RowCopy(id)).icon(&icons::COPY, "\u{21b5}")];
    if it.can_open() {
        let words = if it.kind == Kind::Link { tr("Open the link") } else { tr("Show in its folder") };
        v.push(Line::new(words, Hit::RowOpen(id)).icon(&ic::OPEN, "Ctrl+\u{21b5}"));
    }
    if it.kind == Kind::Image {
        v.push(Line::new(tr("Copy its text"), Hit::RowText(id)).icon(&ic::READ, ""));
    }
    v.push(Line::new(if it.pin.is_some() { tr("Unpin") } else { tr("Pin") }, Hit::RowPin(id)).icon(&icons::PIN, "Ctrl+P"));
    let sources: Vec<Source> = [(!it.app.is_empty()).then(|| Source::App(it.app.clone())), (!it.site.is_empty()).then(|| Source::Site(it.site.clone()))]
        .into_iter()
        .flatten()
        .collect();
    if !sources.is_empty() {
        v.push(Line::default());
        for s in &sources {
            let on = only == Some(s);
            let line = Line::new(fill(tr("Show only {name}"), &[&source_name(m, s)]), Hit::Only(s.clone())).icon(&icons::SEARCH, "");
            v.push(Line { ticked: on, ..line });
        }
        v.push(Line::default());
        for s in sources.iter().filter(|s| match s {
            Source::App(a) => !m.set.ignores(a),
            Source::Site(s) => !m.set.ignores_site(s),
        }) {
            v.push(Line::new(fill(tr("Never keep copies from {name}"), &[&source_name(m, s)]), Hit::Ignore(s.clone())).icon(&ic::SHIELD, ""));
        }
    }
    if v.last().is_some_and(|l| l.hit.is_some()) {
        v.push(Line::default());
    }
    v.push(Line { danger: true, ..Line::new(tr("Delete"), Hit::RowDelete(id)).icon(&icons::TRASH, tr("Del")) });
    v
}

impl App {
    /// The lines of the menu that is open (none: its item is gone).
    pub fn menu_lines(&self) -> Vec<Line> {
        let Some(menu) = &self.menu else { return Vec::new() };
        let m = self.model.borrow();
        match menu.of {
            MenuOf::Lang => {
                let cur = settings_view::lang_index(&m.set.lang);
                let line = |(i, l): (usize, (&str, &str))| Line { ticked: i == cur, ..Line::new(l.1, Hit::Choice("lang", i)) };
                settings_view::lang_choices().into_iter().enumerate().map(line).collect()
            }
            MenuOf::Limit(l) => {
                let cur = l.get(&m.set);
                let line = |n: &u32| Line { ticked: *n == cur, ..Line::new(settings_view::limit_label(l, *n), Hit::LimitTo(l, *n)) };
                let mut v: Vec<Line> = l.choices().iter().map(line).collect();
                v.push(Line::default());
                v.push(Line { ticked: !l.choices().contains(&cur), ..Line::new(tr("Another number…"), Hit::LimitType(l)) });
                v
            }
            MenuOf::Row(id) => m.store.get(id).map(|it| item_lines(&m, it, self.only.as_ref())).unwrap_or_default(),
        }
    }

    /// Opens the menu of an item at `at`, or under its line (the keyboard).
    pub fn row_menu(&mut self, id: u64, at: Option<Pt>, cx: &mut Cx) {
        let Some(r) = self.hits.rect_of(|h| *h == Hit::Row(id)) else { return };
        self.sel = Some(id);
        // (Windows' own field would be over the menu)
        self.edit_for = None;
        self.menu = Some(Menu { of: MenuOf::Row(id), hi: at.is_none().then_some(0), at: at.unwrap_or(pt(r.x + 70.0, r.bottom() - 8.0)) });
        cx.repaint();
    }

    /// Opens the list of a setting, on the line of what is chosen.
    pub fn drop_menu(&mut self, of: MenuOf) {
        self.typing = None;
        self.edit_for = None;
        self.menu = Some(Menu { of, hi: None, at: pt(0.0, 0.0) });
        let lines = self.menu_lines();
        if let Some(menu) = &mut self.menu {
            menu.hi = lines.iter().position(|l| l.ticked).or(Some(0));
        }
    }

    /// The open menu, over everything: a click outside it closes it.
    pub fn paint_menu(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(menu) = self.menu else { return };
        let lines = self.menu_lines();
        let button = match menu.of {
            MenuOf::Lang => Some(Hit::LangOpen),
            MenuOf::Limit(l) => Some(Hit::LimitOpen(l)),
            MenuOf::Row(_) => None,
        };
        let from = button.map(|b| self.hits.rect_of(|h| *h == b));
        if lines.is_empty() || from == Some(None) {
            self.menu = None;
            return;
        }
        let items: Vec<MenuItem> =
            lines.iter().map(|l| MenuItem { icon: l.icon, keys: l.keys, ticked: l.ticked, danger: l.danger, ..MenuItem::new(&l.words) }).collect();
        let ids: Vec<Hit> = (0..items.len()).map(Hit::Menu).collect();
        self.hits.add(rect(0.0, 0.0, w, h), Hit::MenuShut);
        // (a list hangs from the right end of its button)
        let at = match from.flatten() {
            Some(b) => pt(b.right() - c.menu_size(&items).0, b.bottom() + 4.0),
            None => menu.at,
        };
        for ((r, id), l) in c.menu(at, (w, h), &items, menu.hi, &ids).into_iter().zip(ids).zip(&lines) {
            if l.hit.is_some() {
                self.hits.add(r, id);
            }
        }
    }

    /// The keys of the open menu: arrows, Home, End, Enter, Esc.
    pub fn menu_key(&mut self, vk: u16, cx: &mut Cx) {
        let lines = self.menu_lines();
        let Some(menu) = &mut self.menu else { return };
        let real: Vec<usize> = (0..lines.len()).filter(|i| lines[*i].hit.is_some()).collect();
        let Some(last) = real.len().checked_sub(1) else { return };
        let at = menu.hi.and_then(|h| real.iter().position(|i| *i == h));
        let to = match vk {
            0x26 => at.and_then(|a| a.checked_sub(1)).unwrap_or(last),
            0x28 => at.map_or(0, |a| if a == last { 0 } else { a + 1 }),
            0x24 => 0,
            0x23 => last,
            0x0D | 0x20 => {
                if let Some(a) = at {
                    self.act(Hit::Menu(real[a]), cx);
                }
                return;
            }
            0x1B => {
                self.menu = None;
                return cx.repaint();
            }
            _ => return,
        };
        menu.hi = Some(real[to]);
        plume_ui::access::say(self.win.hwnd, &lines[real[to]].words);
        cx.repaint();
    }
}
