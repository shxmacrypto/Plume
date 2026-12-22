//! The search of a timeline: words found in the name of a photo or a video, its folders, its date ("2024", "June",
//! "2024-06-15"), its camera and the place written in it. Every word must be found; case and accents do not count.

use super::{App, Hit, Page};
use crate::{
    i18n::tr,
    library::{self, Item},
};
use plume_ui::{Align, Canvas, Color, Cx, EditStyle, Font, Rect, icons, parts::BTN_H, rect};

/// Lowercase, without accents: "Été à Kraków" → "ete a krakow".
pub fn fold(s: &str) -> String {
    use windows::{Win32::Globalization::*, core::HSTRING};
    let lower = s.to_lowercase();
    if lower.is_ascii() {
        return lower;
    }
    let src = HSTRING::from(lower.as_str());
    // each letter and its accent apart (three units at most for one), then the accents left out
    let mut buf = vec![0u16; src.len() * 4 + 8];
    let n = unsafe { NormalizeString(NormalizationKD, &src, Some(&mut buf)) };
    let apart = if n > 0 { String::from_utf16_lossy(&buf[..n as usize]) } else { lower };
    let mut out = String::with_capacity(apart.len());
    for c in apart.trim_end_matches('\0').chars() {
        match c {
            '\u{300}'..='\u{36f}' => {}
            'ł' => out.push('l'),
            'ı' => out.push('i'),
            'ø' => out.push('o'),
            'đ' => out.push('d'),
            'ß' => out.extend(['s', 's']),
            'æ' => out.extend(['a', 'e']),
            'œ' => out.extend(['o', 'e']),
            c => out.push(c),
        }
    }
    out
}

/// Everything a search can find of an item.
pub fn words_of(it: &Item) -> String {
    let (y, m, d, _, _) = library::parts(it.taken);
    let month = |l| plume_ui::dates::month(l, m);
    let here = plume_ui::dates::lang(crate::i18n::french());
    let text = format!(
        "{} {} {} {y}-{m:02}-{d:02} {d:02}/{m:02}/{y} {m:02}/{y} {} {}",
        it.path.display(),
        it.camera,
        it.place,
        month(here),
        month(plume_ui::lang::Lang::En),
    );
    fold(&text)
}

/// Every word of `query` (folded) is in `words`.
pub fn found(words: &str, query: &str) -> bool {
    query.split_whitespace().all(|w| words.contains(w))
}

impl App {
    /// The words searched for in the page shown, if any.
    pub fn searching(&self) -> bool {
        !self.query.trim().is_empty()
    }

    /// Keeps of the page's list what the search finds.
    pub(super) fn filter_list(&mut self) {
        if !self.searching() {
            return;
        }
        let n = self.lib.len() + self.extra.len();
        if self.words.len() != n {
            self.words = self.lib.iter().chain(&self.extra).map(words_of).collect();
        }
        let q = fold(&self.query);
        let both = std::mem::take(&mut self.list).into_iter().zip(std::mem::take(&mut self.list_dates));
        (self.list, self.list_dates) = both.filter(|(i, _)| found(&self.words[*i], &q)).unzip();
    }

    pub fn set_query(&mut self, q: String, cx: &mut Cx) {
        if self.query != q {
            self.query = q;
            self.scroll = 0.0;
            self.scroll_to = 0.0;
            self.refresh_list();
        }
        cx.repaint();
    }

    /// Ctrl+F, or a click on the field.
    pub fn open_search(&mut self, cx: &mut Cx) {
        if self.open.is_some() || matches!(self.page, Page::Folders | Page::Settings) {
            return;
        }
        if self.renaming.is_some() {
            self.end_rename(true, cx);
        }
        self.sel.clear();
        self.search_on = true;
        self.search_shown = false;
        cx.repaint();
    }

    /// The keyboard leaves the field; what was typed stays searched for.
    pub fn leave_search(&mut self, cx: &mut Cx) {
        if self.search_on {
            self.search_on = false;
            if self.search_shown {
                self.search_shown = false;
                self.win.edit_hide();
            }
            cx.repaint();
        }
    }

    pub fn clear_search(&mut self, cx: &mut Cx) {
        self.leave_search(cx);
        self.set_query(String::new(), cx);
    }

    /// The field, its right edge at `right`; returns where it starts.
    pub(super) fn paint_search(&mut self, c: &mut Canvas, right: f32, y: f32, w: f32) -> f32 {
        let p = self.pal.clone();
        let r = rect(right - w, y, w, BTN_H);
        let id = Hit::Search;
        c.field(r, tr("Search"), self.search_on, self.st(&id), &id);
        self.hits.add(r, id);
        c.icon(&icons::SEARCH, rect(r.x + 11.0, r.y + (r.h - 14.0) / 2.0, 14.0, 14.0), p.t3);
        let clear = !self.query.is_empty();
        let inner = rect(r.x + 32.0, r.y + 6.0, r.w - 32.0 - if clear { 32.0 } else { 12.0 }, r.h - 12.0);
        if self.search_on {
            self.search_rect = Some(inner);
        } else {
            let (words, ink) = if clear { (self.query.as_str(), p.t1) } else { (tr("Search"), p.t3) };
            c.text(words, inner, Font::Body, ink, Align::Left);
        }
        if clear {
            let q = rect(r.right() - 28.0, r.y + (r.h - 22.0) / 2.0, 22.0, 22.0);
            let id = Hit::SearchClear;
            if self.hovered(&id) {
                c.fill_round(q, 11.0, p.hover);
            }
            c.icon(&icons::CLOSE, q.centered(12.0, 12.0), p.t2);
            c.note_tip(q, plume_ui::Role::Button, tr("Clear the search"), self.st(&id), &id);
            self.hits.add(q, id);
        }
        r.x
    }

    /// Opens or moves the real field once its place is drawn; closes it when it is not (another page, the viewer).
    pub(super) fn place_search(&mut self) {
        let at: Option<Rect> = self.search_rect.take();
        let Some(r) = at.filter(|_| self.search_on) else {
            if self.search_on {
                self.search_on = false;
                if self.search_shown {
                    self.search_shown = false;
                    self.win.edit_hide();
                }
            }
            return;
        };
        if self.search_shown {
            return self.win.edit_place(r);
        }
        let p = &self.pal;
        let back: Color = p.fill.over(p.bg);
        let n = self.query.encode_utf16().count();
        let style =
            EditStyle { fg: p.t1, bg: back, size: 13.0, select: Some((0, n)), placeholder: tr("Search").to_string(), password: false, multiline: false };
        self.win.edit_show(r, &self.query, &style);
        self.win.edit_focus();
        self.search_shown = true;
    }

    /// The first item found opens (Enter in the field).
    pub(super) fn search_enter(&mut self, cx: &mut Cx) {
        self.leave_search(cx);
        if self.searching() && !self.list.is_empty() {
            self.open_tile(0, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn photo(path: &str, day: (i64, u32, u32), camera: &str, place: &str) -> Item {
        Item {
            path: PathBuf::from(path),
            video: false,
            taken: library::days_from_civil(day.0, day.1, day.2) * 86400 + 3600,
            mtime: 0,
            size: 1,
            ratio: 1.0,
            camera: camera.into(),
            place: place.into(),
            read: true,
            away: false,
        }
    }

    #[test]
    fn accents_and_case_do_not_count() {
        assert_eq!(fold("Été à KRAKÓW, Łódź, Straße, Œuvre"), "ete a krakow, lodz, strasse, oeuvre");
        assert_eq!(fold("İstanbul"), "istanbul");
        assert_eq!(fold("東京"), "東京");
    }

    #[test]
    fn a_photo_is_found_by_name_folder_date_camera_and_place() {
        let _l = crate::i18n::TEST_LOCK.lock();
        crate::i18n::set("fr");
        let all = [
            photo(r"C:\Photos\Été en Bretagne\IMG_0042.HEIC", (2024, 8, 5), "Apple iPhone 15 Pro", "Saint-Malo, France"),
            photo(r"C:\Photos\Travail\scan.png", (2023, 6, 15), "", ""),
        ];
        let words: Vec<String> = all.iter().map(words_of).collect();
        let hits = |q: &str| words.iter().enumerate().filter(|(_, w)| found(w, &fold(q))).map(|(i, _)| i).collect::<Vec<_>>();
        assert_eq!(hits("img_0042"), [0]);
        assert_eq!(hits("bretagne ete"), [0]);
        assert_eq!(hits("août 2024"), [0]);
        assert_eq!(hits("aout"), [0]);
        assert_eq!(hits("august"), [0]);
        assert_eq!(hits("2023-06"), [1]);
        assert_eq!(hits("15/06/2023"), [1]);
        assert_eq!(hits("iphone"), [0]);
        assert_eq!(hits("saint-malo"), [0]);
        assert_eq!(hits("photos"), [0, 1]);
        assert_eq!(hits("iphone 2023"), [0usize; 0]);
        crate::i18n::set("en");
    }
}
