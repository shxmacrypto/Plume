//! Settings: appearance, library folders, photos, "Open with", thumbnails, shortcuts, about.

use super::{App, Hit, Menu, MenuAct, SIDEBAR_W};
use crate::{
    i18n::{fill, tr},
    library,
    settings::SPEEDS,
};
use plume_ui::{
    Align, Btn, Canvas, Font, PaintCx, Rect, icons,
    parts::{BTN_H, PAGE_PAD, TITLE_H},
    rect,
};

/// The language setting's choices: "system" (Plume's or Windows' language), then every language of Plume under its
/// own name.
pub(crate) fn lang_choices() -> Vec<(&'static str, &'static str)> {
    std::iter::once(("system", tr("System"))).chain(plume_ui::lang::ALL.iter().map(|l| (l.1, l.2))).collect()
}

/// The setting as the list knows it: a code of Plume's languages, anything else is "system".
pub(crate) fn lang_code(setting: &str) -> &'static str {
    plume_ui::lang::ALL.iter().find(|l| l.1 == setting).map_or("system", |l| l.1)
}

/// What the language button shows: the language's own name, or "System".
pub(crate) fn lang_label(setting: &str) -> &'static str {
    let code = lang_code(setting);
    lang_choices().into_iter().find(|c| c.0 == code).map_or("", |c| c.1)
}

const ROW: f32 = 60.0;

/// A key and what it does, for the card of shortcuts.
fn shortcuts() -> [Vec<(&'static str, String)>; 2] {
    let two = |a: &str, b: &str| format!("{a} / {b}");
    [
        vec![
            ("← →", two(tr("Previous"), tr("Next"))),
            ("+ −", two(tr("Zoom in"), tr("Zoom out"))),
            ("0", tr("Fit").into()),
            ("1", tr("Actual size").into()),
            ("R", tr("Rotate right").into()),
            ("S", tr("Slideshow").into()),
            ("T", tr("Film strip").into()),
            ("Ctrl+D", tr("Favorite").into()),
        ],
        vec![
            ("Space", two(tr("Play"), tr("Pause"))),
            ("← →", "± 5 s".into()),
            ("↑ ↓", tr("Volume").into()),
            ("M", tr("Mute").into()),
            ("C", tr("Subtitles").into()),
            ("G  H", two(tr("Subtitles sooner"), tr("Subtitles later"))),
            ("[ ]", tr("Speed").into()),
            ("I", tr("Info").into()),
            ("F", tr("Full screen").into()),
        ],
    ]
}

impl App {
    /// The list of languages, opened under the language button.
    pub(super) fn lang_menu(&mut self) {
        let cur = self.set.lang.clone();
        let items = lang_choices().into_iter().map(|(k, l)| (l.to_string(), k == lang_code(&cur), MenuAct::Lang(k))).collect();
        let anchor = self.hits.rect_of(|h| *h == Hit::LangMenu).unwrap_or(Rect { x: self.mouse.x, y: self.mouse.y, w: 1.0, h: 1.0 });
        self.menu = Some(Menu { items, anchor, up: false });
    }

    /// Row `i` of a card with a few choices on its right.
    fn choice_row(&mut self, c: &mut Canvas, card: Rect, i: usize, label: &str, sub: &str, opts: &[(&str, Hit, bool)]) {
        let w = c.choices_w(&opts.iter().map(|o| o.0).collect::<Vec<_>>());
        let r = c.setting(card, i, ROW, label, sub, w);
        self.choices(c, r.x, r.y + (r.h - BTN_H) / 2.0, opts);
    }

    /// Row `i` of a card with one button on its right.
    #[allow(clippy::too_many_arguments)]
    fn button_row(&mut self, c: &mut Canvas, card: Rect, i: usize, label: &str, sub: &str, b: &Btn, hit: Hit) {
        let w = c.btn_w(b);
        let r = c.setting(card, i, ROW, label, sub, w);
        self.button(c, r.centered(w, BTN_H), b, hit);
    }

    pub fn paint_settings(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let p = self.pal.clone();
        let x = SIDEBAR_W + PAGE_PAD;
        let w = (cx.w - x - PAGE_PAD).clamp(300.0, 820.0);
        let top = c.page_title(x, TITLE_H, w, tr("Settings"), "");
        self.view_h = cx.h - top;
        self.scroll_step();
        let area = rect(SIDEBAR_W, top, cx.w - SIDEBAR_W, self.view_h);
        c.clip(area);
        let mark = self.hits.iter().count();
        let mut y = top - self.scroll;
        let start = y;

        y = c.group_title(x, y, w, tr("Appearance"));
        let card = c.rows_card(x, y, w, 2, ROW);
        let label = lang_label(&self.set.lang);
        let lw = c.drop_w(label);
        let r = c.setting(card, 0, ROW, tr("Language"), "", lw).centered(lw, BTN_H);
        let open = self.menu.as_ref().is_some_and(|m| m.items.iter().any(|i| matches!(i.2, MenuAct::Lang(_))));
        c.drop(r, tr("Language"), label, self.st(&Hit::LangMenu).on(open), &Hit::LangMenu);
        self.hits.add(r, Hit::LangMenu);
        let theme = self.set.theme.clone();
        let opts = [("system", tr("System")), ("dark", tr("Dark")), ("light", tr("Light"))].map(|(k, l)| (l, Hit::Theme(k), theme == k));
        self.choice_row(c, card, 1, tr("Theme"), "", &opts);
        y = card.bottom() + 24.0;

        // library folders
        y = c.group_title(x, y, w, tr("Library folders"));
        let folders = self.set.folders.clone();
        let card = c.rows_card(x, y, w, folders.len() + 1, ROW);
        for (i, f) in folders.iter().enumerate() {
            let sub = f.parent().map(|d| d.display().to_string()).unwrap_or_default();
            self.button_row(c, card, i, &super::library_view::folder_name(f), &sub, &Btn::new(tr("Remove")), Hit::RemoveFolder(i));
        }
        let list = [(Btn::new(tr("Rescan")).icon(&icons::RELOAD), Hit::Rescan), (Btn::new(tr("Add a folder")).icon(&icons::PLUS).primary(), Hit::AddFolder)];
        let keep = list.iter().map(|(b, _)| c.btn_w(b)).sum::<f32>() + 8.0;
        let label = if folders.is_empty() { tr("No library folder yet") } else { tr("Their subfolders are included.") };
        let r = c.setting(card, folders.len(), ROW, "", "", keep);
        c.text(label, rect(card.x + 18.0, r.y, w - keep - 52.0, r.h), Font::Body, p.t3, Align::Left);
        self.buttons_right(c, r.right(), r.y + (r.h - BTN_H) / 2.0, &list);
        y = card.bottom() + 24.0;

        // photos
        y = c.group_title(x, y, w, tr("Photos"));
        let card = c.rows_card(x, y, w, 3, ROW);
        let z = self.set.zoom.clone();
        let opts = [("fit", tr("Fit")), ("fill", tr("Fill")), ("actual", tr("Actual size"))].map(|(k, l)| (l, Hit::Zoom(k), z == k));
        self.choice_row(c, card, 0, tr("Opening zoom"), tr("Fill also enlarges small pictures."), &opts);
        let sp = self.set.slideshow;
        let secs = SPEEDS.map(|s| format!("{s} s"));
        let opts: Vec<(&str, Hit, bool)> = SPEEDS.iter().zip(&secs).map(|(&s, l)| (l.as_str(), Hit::SlideSpeed(s), sp == s)).collect();
        self.choice_row(c, card, 1, tr("Slideshow speed"), "", &opts);
        let t = self.set.tiles;
        let opts = [(0u8, tr("Small")), (1, tr("Medium")), (2, tr("Large"))].map(|(k, l)| (l, Hit::Tiles(k), t == k));
        self.choice_row(c, card, 2, tr("Thumbnail size"), "", &opts);
        y = card.bottom() + 24.0;

        // Windows
        y = c.group_title(x, y, w, "Windows");
        let card = c.rows_card(x, y, w, 2, ROW);
        let sub = tr("Offer Plume Media in Windows' \"Open with\" menu for photos and videos.");
        let r = c.setting(card, 0, ROW, tr("Open with"), sub, 42.0);
        c.toggle(r, tr("Open with"), self.st(&Hit::OpenWith).on(self.openwith), &Hit::OpenWith);
        self.hits.add(r, Hit::OpenWith);
        let size = self.cache_bytes.map(library::bytes).unwrap_or_else(|| "…".into());
        self.button_row(c, card, 1, tr("Thumbnails"), &fill(tr("{n} on disk"), &[&size]), &Btn::new(tr("Clear")), Hit::ClearCache);
        y = card.bottom() + 24.0;

        // shortcuts
        y = c.group_title(x, y, w, tr("Keyboard shortcuts"));
        let lists = shortcuts();
        let rows = lists[0].len().max(lists[1].len()) as f32;
        let card = rect(x, y, w, 18.0 + 26.0 + rows * 30.0 + 12.0);
        c.card(card);
        let cw = (w - 36.0) / 2.0;
        for (i, (title, list)) in [tr("Photos"), tr("Videos")].into_iter().zip(&lists).enumerate() {
            let cx = card.x + 18.0 + i as f32 * cw;
            c.text(title, rect(cx, card.y + 14.0, cw, 20.0), Font::SmallBold, p.t3, Align::Left);
            for (k, (key, what)) in list.iter().enumerate() {
                let ky = card.y + 42.0 + k as f32 * 30.0;
                let kw = c.text_width(key, Font::SmallBold).ceil() + 16.0;
                c.fill_round(rect(cx, ky + 3.0, kw, 24.0), 7.0, p.fill);
                c.text(key, rect(cx, ky + 3.0, kw, 24.0), Font::SmallBold, p.t1, Align::Center);
                c.text(what, rect(cx + 70.0, ky, cw - 80.0, 30.0), Font::Body, p.t2, Align::Left);
            }
        }
        y = card.bottom() + 24.0;

        // about
        y = c.group_title(x, y, w, tr("About"));
        let card = c.rows_card(x, y, w, 1, ROW);
        let what = format!("Plume Media {}", plume_update::VERSION);
        c.setting(card, 0, ROW, &what, tr("Nothing goes online: your photos and videos stay on this PC."), 0.0);
        y = card.bottom() + 24.0;

        c.unclip();
        self.content_h = y - start;
        // what the sections drew outside the visible area must not be clickable
        let all: Vec<(Rect, Hit)> = self.hits.iter().cloned().collect();
        self.hits.clear();
        for (i, (r, h)) in all.into_iter().enumerate() {
            let r = if i >= mark { r.intersect(&area) } else { r };
            if !r.is_empty() {
                self.hits.add(r, h);
            }
        }
        self.paint_scrollbar(c, area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plume_ui::lang::{ALL, current};

    #[test]
    fn every_language_is_offered() {
        let _l = crate::i18n::TEST_LOCK.lock();
        crate::i18n::set("en");
        let list = lang_choices();
        assert_eq!(list.len(), ALL.len() + 1);
        assert_eq!(list[0], ("system", "System"));
        for (l, code, name) in ALL {
            assert!(list.contains(&(code, name)), "{code}");
            assert_eq!((lang_code(code), lang_label(code)), (code, name));
            // chosen, it is the language of the interface
            crate::i18n::set(code);
            assert_eq!(current(), l);
        }
        crate::i18n::set("en");
        for other in ["system", "", "xx", "english"] {
            assert_eq!((lang_code(other), lang_label(other)), ("system", "System"));
        }
    }
}
