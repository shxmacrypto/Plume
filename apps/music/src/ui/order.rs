//! Putting the songs of a playlist in order: the selection, the drag (with its line, and the list that scrolls near its
//! edges), the keyboard, the menu, and Ctrl+Z.

use super::{App, Drag, Hit, Menu, MenuAct, PLAYER_H, ROW_H, TOP_H, View, draw};
use crate::{
    i18n::{fill, tr},
    order::{self, SORTS, Sort},
};
use plume_ui::{Align, Canvas, Color, Cx, Pt, Rect, rect};
use std::time::Instant;

/// What Ctrl+Z (or a message's "Undo") puts back.
pub enum Undo {
    /// The songs of a playlist, put in another order or (`removed`) some of them taken out.
    List { playlist: String, before: Vec<String>, after: Vec<String>, removed: bool },
    /// Songs taken out of the queue.
    Queue { before: Vec<String>, after: Vec<String> },
}

const UNDOS: usize = 30;
/// How close to an edge of the list a drag makes it scroll.
const EDGE: f32 = 70.0;

impl App {
    /// Why the songs of this page cannot be put in order (None: they can).
    pub fn order_block(&self) -> Option<&'static str> {
        match &self.view {
            // (a smart playlist has the order of its rules)
            View::Playlist(id) if self.smart_of(id).is_some() => Some(tr("This list is sorted by itself. Songs can be put in order in a playlist.")),
            View::Playlist(_) if self.arranged() => Some(tr("Songs are moved in the playlist's own order: clear the search and the sorting first.")),
            View::Playlist(_) => None,
            View::Search => Some(tr("Songs can be put in order in a playlist. Add these to one first.")),
            _ => Some(tr("This list is sorted by itself. Songs can be put in order in a playlist.")),
        }
    }

    // ───────────────────────── finding and sorting ─────────────────────────

    /// The name of the list on screen in the settings (`Settings::sorts`); None: a page without a field nor sorting.
    pub fn list_name(&self) -> Option<&str> {
        match &self.view {
            View::Songs => Some("songs"),
            View::Liked => Some("liked"),
            View::Downloads => Some("downloads"),
            View::Playlist(id) => Some(id),
            _ => None,
        }
    }

    pub fn sorting(&self) -> Sort {
        self.list_name().and_then(|n| self.set.sorts.get(n)).map_or(Sort::Own, |s| Sort::parse(s))
    }

    /// The rows are not the whole list in its own order.
    pub fn arranged(&self) -> bool {
        self.list_name().is_some() && (!self.find.trim().is_empty() || self.sorting() != Sort::Own)
    }

    /// Makes the rows shown from all the songs of the page (again only when what is looked for or the sorting changed).
    pub(super) fn arrange_rows(&mut self) {
        let how = if self.list_name().is_some() { (self.find.clone(), self.sorting()) } else { Default::default() };
        if self.rows_how.as_ref() == Some(&how) {
            return;
        }
        self.rows_at = order::arrange(&self.rows_all, &how.0, how.1, |k| self.lib.tracks.get(k));
        self.rows = self.rows_at.iter().map(|i| self.rows_all[*i].clone()).collect();
        self.rows_how = Some(how);
    }

    /// Where a row is in the list itself.
    fn place_of(&self, row: usize) -> usize {
        self.rows_at.get(row).copied().unwrap_or(row)
    }

    /// The songs that play from row `i`: every song of the list, sorted as shown, even those the field hides.
    pub fn rows_playing(&self, i: usize) -> (Vec<String>, usize) {
        if self.find.trim().is_empty() || self.list_name().is_none() {
            return (self.rows.clone(), i);
        }
        let all = order::arrange(&self.rows_all, "", self.sorting(), |k| self.lib.tracks.get(k));
        let at = self.place_of(i);
        let start = all.iter().position(|x| *x == at).unwrap_or(0);
        (all.into_iter().map(|x| self.rows_all[x].clone()).collect(), start)
    }

    pub fn find_typed(&mut self, text: String, cx: &mut Cx) {
        self.find = text;
        self.pick_none();
        cx.repaint();
    }

    /// The cross, or Esc in the field: the whole list again (Esc in an empty field leaves it).
    pub fn find_clear(&mut self, cx: &mut Cx) {
        if self.find.is_empty() && self.edit_for == Some("find") {
            self.edit_for = None;
            cx.after(|w| w.edit_hide());
        }
        self.find.clear();
        if self.edit_for == Some("find") {
            self.win.edit_set_text("");
        }
        self.pick_none();
        cx.repaint();
    }

    pub fn sort_by(&mut self, s: Sort, cx: &mut Cx) {
        let Some(name) = self.list_name().map(String::from) else { return };
        if s == Sort::Own {
            self.set.sorts.remove(&name);
        } else {
            self.set.sorts.insert(name, s.code().into());
        }
        self.set.save();
        self.pick_none();
        cx.repaint();
    }

    /// What a way of sorting is called (the list's own order says what it is).
    pub fn sort_label(&self, s: Sort) -> &'static str {
        match (s, &self.view) {
            (Sort::Own, View::Playlist(_)) => tr("Playlist order"),
            (Sort::Own, View::Songs) => tr("Artist and album"),
            (Sort::Own | Sort::Added, _) => tr("Recently added"),
            (Sort::Title, _) => tr("Title"),
            (Sort::Artist, _) => tr("Artist"),
            (Sort::Album, _) => tr("Album"),
            (Sort::Length, _) => tr("Duration"),
            (Sort::Tempo, _) => tr("Tempo"),
        }
    }

    pub fn sort_menu(&mut self, cx: &mut Cx) {
        let at = self.hits.rect_of(|h| *h == Hit::SortBy).unwrap_or_default();
        let now = self.sorting();
        // (these two lists are already by date)
        let dated = matches!(self.view, View::Liked | View::Downloads);
        let items = SORTS.into_iter().filter(|s| !(dated && *s == Sort::Added)).map(|s| (self.sort_label(s).to_string(), MenuAct::Sort(s, s == now))).collect();
        self.menu = Some(Menu { x: at.x, y: at.bottom() + 4.0, items });
        self.menu_sel = None;
        cx.repaint();
    }

    // ───────────────────────── the selection ─────────────────────────

    /// The keyboard came with Tab on a row (of the page, of the queue): that row is picked, and the keys are for its
    /// list (`Window::ring`).
    pub fn ring_list(&mut self) {
        self.lyr_sel = None;
        let Some(ring) = self.win.ring() else { return };
        let on = |h: &Hit| plume_ui::parts::key_of(h) == ring;
        let lines = self.lyrics.as_ref().and_then(|(_, a)| a.lyrics.as_ref()).map_or(0, |l| l.lines.len());
        self.lyr_sel = (0..lines).find(|i| on(&Hit::LyricLine(*i)));
        if let Some(i) = (self.qpos..self.queue.len()).find(|i| on(&Hit::QueueRow(*i))) {
            self.qs.sel = Some(i);
            return;
        }
        self.qs.sel = None;
        if self.sel.is_some() {
            return;
        }
        let rows = self.row_tops.clone();
        if let Some(i) = rows.iter().flat_map(|(b, n, _)| *b..b + n).find(|i| on(&Hit::Row(*i))) {
            self.pick_one(i);
        }
    }

    /// A click on a row: alone, or with Ctrl (one more, one less) or Shift (up to there).
    pub fn click_row(&mut self, i: usize) {
        let m = self.press_mods;
        match (m.shift, m.ctrl, self.sel) {
            (true, _, Some(from)) => self.picked = (from.min(i)..=from.max(i)).collect(),
            (_, true, _) => {
                if !self.picked.remove(&i) {
                    self.picked.insert(i);
                }
                self.sel = Some(i);
            }
            _ => self.pick_one(i),
        }
    }

    pub fn pick_one(&mut self, i: usize) {
        self.picked = [i].into();
        self.sel = Some(i);
        self.sel_end = i;
    }

    pub fn pick_none(&mut self) {
        self.picked.clear();
        self.sel = None;
    }

    /// Up and down arrows (`extend`: with Shift).
    pub fn pick_step(&mut self, down: bool, extend: bool, cx: &mut Cx) {
        let n = self.page_rows();
        if n == 0 {
            return;
        }
        let step = |i: usize| if down { (i + 1).min(n - 1) } else { i.saturating_sub(1) };
        match (self.sel, extend) {
            (Some(from), true) => {
                if self.picked.len() < 2 {
                    self.sel_end = from;
                }
                self.sel_end = step(self.sel_end);
                self.picked = (from.min(self.sel_end)..=from.max(self.sel_end)).collect();
                self.show_row(self.sel_end);
            }
            (Some(i), false) => {
                let i = step(i);
                self.pick_one(i);
                self.show_row(i);
            }
            (None, _) => {
                self.pick_one(0);
                self.show_row(0);
            }
        }
        cx.repaint();
    }

    pub fn pick_all(&mut self, cx: &mut Cx) {
        let n = self.page_rows();
        self.picked = (0..n).collect();
        self.sel = (n > 0).then_some(0);
        cx.repaint();
    }

    /// How many rows the page has (0: a page without rows).
    fn page_rows(&self) -> usize {
        self.row_tops.iter().map(|(base, n, _)| base + n).max().unwrap_or(0)
    }

    /// Scrolls so that a row is in view.
    fn show_row(&mut self, i: usize) {
        let Some((base, _, y)) = self.row_tops.iter().find(|(b, n, _)| (*b..b + n).contains(&i)).copied() else { return };
        let top = y + (i - base) as f32 * ROW_H;
        let (above, below) = (top - TOP_H - 48.0, top + ROW_H + 12.0 - self.view_h);
        if self.scroll_to > above {
            self.scroll_to = if i == 0 { 0.0 } else { above.max(0.0) };
        } else if self.scroll_to < below {
            self.scroll_to = below;
        }
        if self.reduced() {
            self.scroll = self.scroll_to;
        }
    }

    // ───────────────────────── moving ─────────────────────────

    /// Moves songs of a playlist before position `to`; the queue that plays it follows. False: nothing to move.
    pub fn move_songs(&mut self, id: &str, rows: &[usize], to: usize, cx: &mut Cx) -> bool {
        let Some(before) = self.lib.playlist(id).map(|p| p.tracks.clone()) else { return false };
        let rows: Vec<usize> = rows.iter().copied().filter(|i| *i < before.len()).collect();
        let mut after = before.clone();
        let at = order::move_rows(&mut after, &rows, to);
        if rows.is_empty() || after == before {
            return false;
        }
        self.set_order(id, after.clone());
        self.can_undo(Undo::List { playlist: id.to_string(), before, after, removed: false });
        if self.view == View::Playlist(id.to_string()) {
            self.picked = (at..at + rows.len()).collect();
            self.sel = Some(at);
        }
        cx.repaint();
        true
    }

    pub fn can_undo(&mut self, u: Undo) {
        self.undos.push(u);
        if self.undos.len() > UNDOS {
            self.undos.remove(0);
        }
    }

    fn set_order(&mut self, id: &str, list: Vec<String>) {
        if let Some(p) = self.lib.playlist_mut(id) {
            p.tracks = list.clone();
        }
        self.rows_for = None;
        self.queue_follows(id, &list);
    }

    /// Alt+Up and Alt+Down: the selected songs, one place up or down.
    pub fn nudge(&mut self, down: bool, cx: &mut Cx) {
        if let Some(why) = self.order_block() {
            if !self.row_tops.is_empty() {
                self.say(why, cx);
            }
            return;
        }
        let View::Playlist(id) = self.view.clone() else { return };
        let rows: Vec<usize> = self.picked.iter().copied().collect();
        let (Some(first), Some(last)) = (rows.first().copied(), rows.last().copied()) else { return };
        // before the song above, or after the one below
        let to = if down { last + 2 } else { first.saturating_sub(1) };
        if down && last + 1 >= self.page_rows() && rows.len() == last + 1 - first {
            return;
        }
        if self.move_songs(&id, &rows, to, cx)
            && let Some(i) = if down { self.picked.last() } else { self.picked.first() }.copied()
        {
            self.show_row(i);
        }
    }

    pub fn move_to_end(&mut self, id: &str, rows: &[usize], top: bool, cx: &mut Cx) {
        let n = self.lib.playlist(id).map(|p| p.tracks.len()).unwrap_or(0);
        if self.move_songs(id, rows, if top { 0 } else { n }, cx) {
            self.moved(cx);
        }
    }

    fn moved(&mut self, cx: &mut Cx) {
        self.lib.save();
        self.say_undo(tr("New order saved. Ctrl+Z to undo."), cx);
    }

    /// Ctrl+Z, or "Undo" on a message.
    pub fn undo_last(&mut self, cx: &mut Cx) {
        while let Some(u) = self.undos.pop() {
            match u {
                Undo::List { playlist, before, after, removed } => {
                    let Some((now, name)) = self.lib.playlist(&playlist).map(|p| (p.tracks.clone(), p.name.clone())) else { continue };
                    // songs added, moved or removed since stay as they are
                    let list = match (now == after, removed) {
                        (true, _) => before,
                        (false, true) => order::put_back(&now, &before, &after, 0, 0).0,
                        (false, false) => order::in_order_of(&now, &before),
                    };
                    self.set_order(&playlist, list);
                    self.lib.save();
                    self.pick_none();
                    self.say(fill(if removed { tr("{s}: the songs are back.") } else { tr("{s}: the last move is undone.") }, &[&name]), cx);
                }
                Undo::Queue { before, after } => {
                    if self.in_jam() {
                        continue;
                    }
                    // (never before the song playing: they are back to be heard)
                    let (q, pos) = order::put_back(&self.queue, &before, &after, self.qpos + 1, self.qpos);
                    self.queue = q;
                    self.qpos = pos;
                    self.prepare_next();
                    self.queue_dirty = true;
                    self.say(tr("Back in the queue"), cx);
                }
            }
            return;
        }
        self.say(tr("No move to undo."), cx);
    }

    /// The queue that plays this playlist takes its new order; the song playing stays.
    fn queue_follows(&mut self, id: &str, list: &[String]) {
        if self.queue_from.as_deref() != Some(id) || self.queue.is_empty() {
            return;
        }
        match self.unshuffled.as_mut() {
            // mixed: the order it goes back to when shuffle stops
            Some(u) => *u = order::queue_in_order(u, 0, list).0,
            None => {
                let (q, pos) = order::queue_in_order(&self.queue, self.qpos, list);
                self.queue = q;
                self.qpos = pos;
                self.prepare_next();
            }
        }
        self.save_queue();
    }

    // ───────────────────────── the menu of several songs ─────────────────────────

    pub fn many_menu(&mut self, p: Pt, cx: &mut Cx) {
        let rows: Vec<usize> = self.picked.iter().copied().collect();
        let keys = self.page_keys();
        let songs: Vec<String> = rows.iter().filter_map(|i| keys.get(*i).cloned()).collect();
        let mut items =
            vec![(fill(tr("{n} songs"), &[&songs.len().to_string()]), MenuAct::Header), (tr("Add to queue").into(), MenuAct::QueueMany(songs.clone()))];
        if songs.iter().any(|k| self.lib.tracks.get(k).is_some_and(|t| t.local())) {
            items.push((tr("Edit song info").into(), MenuAct::EditTags(songs.clone())));
        }
        if let View::Playlist(id) = self.view.clone()
            && self.smart_of(&id).is_none()
        {
            if !self.arranged() {
                items.push((tr("Move to top").into(), MenuAct::MoveEnd(id.clone(), rows.clone(), true)));
                items.push((tr("Move to bottom").into(), MenuAct::MoveEnd(id.clone(), rows.clone(), false)));
            }
            items.push((tr("Remove from playlist").into(), MenuAct::RemoveMany(id, rows.iter().map(|i| self.place_of(*i)).collect())));
        }
        self.menu = Some(Menu { x: p.x, y: p.y, items });
        cx.repaint();
    }

    /// Takes songs out of a playlist (`places`: where they are in the playlist itself). It can be undone.
    pub fn remove_rows(&mut self, id: &str, places: &[usize], cx: &mut Cx) {
        if self.smart_refuses(id, cx) {
            return;
        }
        let Some(pl) = self.lib.playlist_mut(id) else { return };
        let (before, name) = (pl.tracks.clone(), pl.name.clone());
        let mut i = 0;
        pl.tracks.retain(|_| {
            i += 1;
            !places.contains(&(i - 1))
        });
        let after = pl.tracks.clone();
        self.pick_none();
        self.rows_for = None;
        let n = before.len() - after.len();
        if n == 0 {
            return;
        }
        self.can_undo(Undo::List { playlist: id.to_string(), before, after, removed: true });
        self.lib.save();
        self.say_undo(fill(tr("Removed from {s}"), &[&name]), cx);
    }

    // ───────────────────────── the drag ─────────────────────────

    /// The mouse moved with the button down on a row: the drag starts after a few pixels.
    pub fn maybe_drag_rows(&mut self, p: Pt, cx: &mut Cx) {
        let (Some(from), Some(Hit::Row(i) | Hit::RowPlay(i))) = (self.press_at, self.pressed.clone()) else { return };
        if (p.x - from.x).abs().max((p.y - from.y).abs()) < 6.0 {
            return;
        }
        self.press_at = None;
        if let Some(why) = self.order_block() {
            self.pressed = None;
            self.say(why, cx);
            return;
        }
        if !self.picked.contains(&i) {
            self.pick_one(i);
        }
        let rows = self.picked.iter().copied().collect();
        self.drag_list = self.rows.clone();
        self.drag_tick = Instant::now();
        self.drag = Some(Drag::Rows(rows, p));
        self.hover = None;
        cx.repaint();
    }

    /// Where the dragged songs would go (the position before which they land).
    pub fn drop_at(&self, p: Pt) -> Option<usize> {
        let (base, n, y) = *self.row_tops.first()?;
        let k = ((p.y + self.scroll - y) / ROW_H).round().max(0.0) as usize;
        Some(base + k.min(n))
    }

    /// Near the top or the bottom of the list, it scrolls by itself (faster closer to the edge).
    pub fn drag_scroll(&mut self, cx: &mut Cx) {
        let Some(Drag::Rows(_, p)) = &self.drag else { return };
        let dt = self.drag_tick.elapsed().as_secs_f32().min(0.05);
        self.drag_tick = Instant::now();
        let (top, bottom) = (TOP_H + EDGE, self.view_h - EDGE);
        let k = if p.y < top {
            -((top - p.y) / EDGE).min(1.6)
        } else if p.y > bottom {
            ((p.y - bottom) / EDGE).min(1.6)
        } else {
            return;
        };
        let max = (self.content_h - self.view_h).max(0.0);
        let speed = k.signum() * (120.0 + 1500.0 * k * k);
        self.scroll_to = (self.scroll + speed * dt).clamp(0.0, max);
        self.scroll = self.scroll_to;
        cx.repaint();
    }

    pub fn cancel_row_drag(&mut self, cx: &mut Cx) -> bool {
        if !matches!(self.drag, Some(Drag::Rows(..))) {
            return false;
        }
        self.drag = None;
        self.pressed = None;
        self.press_at = None;
        cx.capture(false);
        cx.repaint();
        true
    }

    pub fn drop_rows(&mut self, rows: &[usize], p: Pt, cx: &mut Cx) {
        let View::Playlist(id) = self.view.clone() else { return };
        // dropped on the sidebar or under the list: given up. The list changed meanwhile (an import): the same.
        if p.x < self.sidebar_w() || p.y > self.view_h + PLAYER_H || self.lib.playlist(&id).map(|pl| &pl.tracks) != Some(&self.drag_list) {
            return;
        }
        if let Some(to) = self.drop_at(p)
            && self.move_songs(&id, rows, to, cx)
        {
            self.moved(cx);
        }
    }

    /// The line where the songs would land, over the list.
    pub fn paint_drop_line(&mut self, c: &mut Canvas, x: f32, w: f32, page: Rect) {
        let Some(Drag::Rows(_, p)) = &self.drag else { return };
        let Some(at) = self.drop_at(*p) else { return };
        if p.x < self.sidebar_w() {
            return;
        }
        let (base, _, y) = self.row_tops[0];
        let ly = (y + (at - base) as f32 * ROW_H - self.scroll - 1.0).clamp(page.y + TOP_H - 6.0, page.bottom() - 4.0);
        let accent = self.pal.accent;
        c.fill_round(rect(x + 6.0, ly - 1.5, w - 6.0, 3.0), 1.5, accent);
        c.fill_round(rect(x, ly - 5.0, 10.0, 10.0), 5.0, accent);
        c.fill_round(rect(x + 3.0, ly - 2.0, 4.0, 4.0), 2.0, self.pal.bg);
    }

    /// What is dragged, by the pointer.
    pub fn paint_drag_chip(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(Drag::Rows(rows, pt)) = self.drag.clone() else { return };
        let p = self.pal.clone();
        let label = match rows.as_slice() {
            [i] => self.rows.get(*i).and_then(|k| self.lib.tracks.get(k)).map(|t| t.title.clone()).unwrap_or_default(),
            _ => fill(tr("{n} songs"), &[&rows.len().to_string()]),
        };
        let tw = (draw::text_width(c, &label, 13.5, 700) + 32.0).clamp(60.0, 280.0);
        let r = rect((pt.x + 16.0).min(w - tw - 8.0), (pt.y + 12.0).min(h - 44.0), tw, 34.0);
        if rows.len() > 1 {
            c.fill_round(r.offset(4.0, 4.0), 10.0, p.accent.mix(Color::hex(0), 0.35));
        }
        c.fill_round(r, 10.0, p.accent);
        draw::text(c, &label, r.inset_xy(14.0, 0.0), 13.5, 700, p.on_accent, Align::Left);
    }
}
