//! What is selected in the timeline, the keyboard in it, and what is done to files: copied, starred together, moved
//! to the Recycle Bin.

use super::{App, Hit, Row, com_mta, post};
use crate::{
    files,
    i18n::{fill, tr},
};
use plume_ui::{Cx, Mods, parts::key_of};
use std::path::PathBuf;

/// The item above (`d` = -1) or below the item `k`: the nearest across, in the next row of pictures.
pub fn row_step(rows: &[Row], places: &[(f32, f32)], k: usize, d: i32) -> Option<usize> {
    let tiles: Vec<(usize, usize)> = rows.iter().filter_map(|r| if let Row::Tiles { first, count, .. } = r { Some((*first, *count)) } else { None }).collect();
    let at = tiles.iter().position(|(f, n)| k >= *f && k < f + n)?;
    let (f, n) = *tiles.get(at.checked_add_signed(d as isize)?)?;
    let mid = |i: usize| places[i].0 + places[i].1 / 2.0;
    (f..f + n).min_by(|a, b| (mid(*a) - mid(k)).abs().total_cmp(&(mid(*b) - mid(k)).abs()))
}

impl App {
    pub fn open_tile(&mut self, i: usize, cx: &mut Cx) {
        let seq: Vec<PathBuf> = self.list.iter().map(|&k| self.item(k).path.clone()).collect();
        let keys = self.list.iter().map(|&k| self.item(k).key()).collect();
        self.cur = Some(i);
        self.open_seq(seq, i, keys, cx);
    }

    /// Selects an item, or no longer.
    pub fn pick(&mut self, i: usize) {
        let Some(&k) = self.list.get(i) else { return };
        let p = self.item(k).path.clone();
        if !self.sel.remove(&p) {
            self.sel.insert(p);
        }
        self.sel_from = Some(i);
        self.cur = Some(i);
    }

    /// Selects everything from the last item picked to `i`.
    pub fn select_to(&mut self, i: usize) {
        let from = self.sel_from.unwrap_or(i).min(self.list.len().saturating_sub(1));
        for k in from.min(i)..=from.max(i) {
            if let Some(&idx) = self.list.get(k) {
                self.sel.insert(self.item(idx).path.clone());
            }
        }
        self.cur = Some(i);
    }

    /// The files selected, in the page's order.
    pub fn selection(&self) -> Vec<PathBuf> {
        self.list.iter().map(|&k| &self.item(k).path).filter(|p| self.sel.contains(*p)).cloned().collect()
    }

    /// What a menu opened on `p` works on: the whole selection when `p` is part of it.
    pub fn with_selection(&self, p: PathBuf) -> Vec<PathBuf> {
        if self.sel.contains(&p) { self.selection() } else { vec![p] }
    }

    pub fn copy_files(&mut self, list: &[PathBuf], cx: &mut Cx) {
        if files::copy(self.win.hwnd, list) {
            self.say(tr("Copied"), cx);
        }
    }

    /// Stars everything selected; when it all is already, the stars go.
    pub fn favorite_selection(&mut self, cx: &mut Cx) {
        let list = self.selection();
        let all = list.iter().all(|p| self.store.is_favorite(p));
        for p in &list {
            if self.store.is_favorite(p) == all {
                self.store.toggle_favorite(p);
            }
        }
        self.store.save();
        self.sel.clear();
        self.refresh_list();
        self.say(if all { tr("Removed from favorites") } else { tr("Added to favorites") }, cx);
    }

    // ───────────────────────── the Recycle Bin ─────────────────────────

    pub fn ask_delete(&mut self, list: Vec<PathBuf>) {
        if !list.is_empty() {
            self.menu = None;
            self.deleting = Some(list);
        }
    }

    pub fn delete_answer(&mut self, yes: bool, cx: &mut Cx) {
        let Some(list) = self.deleting.take().filter(|_| yes) else { return cx.repaint() };
        // the one on screen: the next one takes its place first (a video open is held by its player)
        if let Some(o) = self.open.as_ref().filter(|o| list.contains(&o.seq[o.pos])) {
            let (mut seq, mut keys, pos) = (o.seq.clone(), o.keys.clone(), o.pos);
            seq.remove(pos);
            if pos < keys.len() {
                keys.remove(pos);
            }
            if seq.is_empty() {
                self.close_viewer(cx);
            } else {
                let pos = pos.min(seq.len() - 1);
                self.open_seq(seq, pos, keys, cx);
            }
        }
        self.decoded.retain(|k| !list.contains(&k.path));
        let s = self.win.sender();
        std::thread::spawn(move || {
            let gone = files::recycle(&list);
            com_mta();
            post(&s, move |app, cx| app.deleted(&gone, list.len(), cx));
        });
        cx.repaint();
    }

    fn deleted(&mut self, gone: &[PathBuf], asked: usize, cx: &mut Cx) {
        for scan in [&self.scanning, &self.pin_scanning].into_iter().flatten() {
            scan.deleted.lock().unwrap_or_else(|e| e.into_inner()).extend(gone.iter().cloned());
        }
        self.lib.retain(|i| !gone.contains(&i.path));
        self.extra.retain(|i| !gone.contains(&i.path));
        for items in self.pin_cache.values_mut() {
            items.retain(|i| !gone.contains(&i.path));
        }
        self.words.clear();
        self.sel.retain(|p| !gone.contains(p));
        crate::library::save_index(&self.lib, crate::library::save_number());
        self.refresh_list();
        if gone.len() == asked {
            self.say(tr("Moved to the Recycle Bin"), cx);
        } else {
            self.say(fill(tr("{n} files could not be moved to the Recycle Bin."), &[&(asked - gone.len()).to_string()]), cx);
        }
    }

    // ───────────────────────── the keyboard ─────────────────────────

    /// The tile where Tab stops: the one the keyboard is on when it is in sight, else the first in sight.
    pub fn tab_stop(&self) -> Option<usize> {
        let (top, bottom) = (self.scroll, self.scroll + self.view_h);
        let seen = |r: &&Row| r.bottom() > top + 1.0 && r.y() < bottom - 1.0;
        let tiles = |r: &Row| if let Row::Tiles { first, count, .. } = r { Some((*first, *count)) } else { None };
        let shown: Vec<(usize, usize)> = self.rows.iter().filter(seen).filter_map(tiles).collect();
        self.cur.filter(|k| shown.iter().any(|(f, n)| *k >= *f && *k < f + n)).or(shown.first().map(|s| s.0))
    }

    /// Scrolls so that the item `k` is in sight.
    fn show_tile(&mut self, k: usize) {
        let row = self.rows.iter().find(|r| matches!(r, Row::Tiles { first, count, .. } if k >= *first && k < first + count));
        if let Some((y, b)) = row.map(|r| (r.y(), r.bottom())) {
            self.scroll_to = self.scroll_to.clamp((b + 16.0 - self.view_h).max(0.0), (y - 60.0).max((b + 16.0 - self.view_h).max(0.0)));
            self.scroll = self.scroll_to;
        }
    }

    /// The keys of a grid page. False: not for it.
    pub fn grid_key(&mut self, vk: u16, mods: Mods, cx: &mut Cx) -> bool {
        if self.list.is_empty() || matches!(self.page, super::Page::Settings | super::Page::Folders) {
            return false;
        }
        match vk {
            0x41 if mods.ctrl => self.sel = self.list.iter().map(|&k| self.item(k).path.clone()).collect(),
            0x43 if mods.ctrl && !self.sel.is_empty() => {
                let list = self.selection();
                self.copy_files(&list, cx);
            }
            0x1B if !self.sel.is_empty() => self.sel.clear(),
            0x2E if !self.sel.is_empty() => self.ask_delete(self.selection()),
            _ => {
                // the rest: only while the keyboard is on a picture
                let Some(k) = self.tab_stop().filter(|k| self.win.ring() == Some(key_of(&Hit::Tile(*k)))) else { return false };
                let to = match vk {
                    0x25 => k.checked_sub(1),
                    0x27 => Some(k + 1).filter(|k| *k < self.list.len()),
                    0x26 => row_step(&self.rows, &self.places, k, -1),
                    0x28 => row_step(&self.rows, &self.places, k, 1),
                    0x24 => Some(0),
                    0x23 => Some(self.list.len() - 1),
                    0x0D => {
                        self.open_tile(k, cx);
                        return true;
                    }
                    0x20 => {
                        self.pick(k);
                        return true;
                    }
                    0x2E => {
                        let p = self.item(self.list[k]).path.clone();
                        self.ask_delete(vec![p]);
                        return true;
                    }
                    _ => return false,
                };
                let to = to.unwrap_or(k);
                if mods.shift {
                    self.sel_from = self.sel_from.filter(|_| !self.sel.is_empty()).or(Some(k));
                    self.select_to(to);
                }
                self.cur = Some(to);
                self.show_tile(to);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_and_down_go_to_the_nearest_picture() {
        let tiles = |y, first, count| Row::Tiles { y, first, count, h: 100.0 };
        let head = Row::Head { y: 0.0, title: String::new(), n: 5, ym: (2026, 1) };
        let rows = [head.clone(), tiles(48.0, 0, 3), head, tiles(200.0, 3, 2)];
        let places = [(0.0, 100.0), (106.0, 200.0), (312.0, 90.0), (0.0, 300.0), (306.0, 96.0)];
        assert_eq!(row_step(&rows, &places, 0, 1), Some(3));
        assert_eq!(row_step(&rows, &places, 2, 1), Some(4));
        assert_eq!(row_step(&rows, &places, 3, -1), Some(1));
        assert_eq!(row_step(&rows, &places, 4, 1), None);
        assert_eq!(row_step(&rows, &places, 1, -1), None);
    }
}
