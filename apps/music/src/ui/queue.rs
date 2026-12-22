//! The queue's order: a song of "Next up" dragged to another place (the same line and scrolling near the edges as a
//! playlist's songs), moved by the keyboard, or by its menu ("Play next", "Remove from the queue"). The song playing
//! stays where it is; what is shown is the order that plays (shuffle on: the mixed order).

use super::{App, Drag, Hit, Menu, MenuAct, Panel, draw};
use crate::{
    i18n::{fill, tr},
    order,
};
use plume_ui::{Align, Canvas, Color, Cx, Mods, Pt, Rect, rect};
use std::time::Instant;

/// From one row of the queue to the next.
pub const QROW: f32 = 58.0;
/// How close to an edge of the list a drag makes it scroll.
const EDGE: f32 = 56.0;

pub struct QueueUi {
    /// How far "Next up" is scrolled, and how far it can be.
    pub scroll: f32,
    pub max: f32,
    /// The song picked by the keyboard (its place in the queue).
    pub sel: Option<usize>,
    /// The row where Tab stops (as drawn last).
    pub stop: Option<usize>,
    /// Where the list is on screen, and the top of its first row (not scrolled).
    pub rect: Rect,
    pub first_top: f32,
    pub tick: Instant,
}

impl Default for QueueUi {
    fn default() -> Self {
        QueueUi { scroll: 0.0, max: 0.0, sel: None, stop: None, rect: Rect::default(), first_top: 0.0, tick: Instant::now() }
    }
}

impl App {
    /// The queue is on screen (the side panel, or "Now playing" with its queue).
    pub fn queue_shown(&self) -> bool {
        if self.now_open { self.now_panel == Some(Panel::Queue) } else { self.panel == Some(Panel::Queue) && self.win_w > 980.0 }
    }

    /// A row of the queue pressed and moved a few pixels: its drag begins (the song playing stays).
    pub fn maybe_drag_queue(&mut self, p: Pt, cx: &mut Cx) -> bool {
        let (Some(from), Some(Hit::QueueRow(i))) = (self.press_at, self.pressed.clone()) else { return false };
        if (p.x - from.x).abs().max((p.y - from.y).abs()) < 6.0 {
            return false;
        }
        self.press_at = None;
        let Some(key) = self.queue.get(i).cloned().filter(|_| i > self.qpos) else {
            self.pressed = None;
            return false;
        };
        self.qs.sel = Some(i);
        self.qs.tick = Instant::now();
        self.drag = Some(Drag::Queue(i, p, key));
        self.hover = None;
        cx.repaint();
        true
    }

    /// Where a song dragged in the queue would land: the place before which it goes (after the song playing).
    pub fn queue_drop_at(&self, p: Pt) -> Option<usize> {
        if self.queue.is_empty() {
            return None;
        }
        let n = self.queue.len().saturating_sub(self.qpos + 1);
        let k = ((p.y + self.qs.scroll - self.qs.first_top) / QROW).round().clamp(0.0, n as f32) as usize;
        Some(self.qpos + 1 + k)
    }

    /// Near the top or the bottom of the list, it scrolls by itself (faster closer to the edge).
    pub fn queue_drag_scroll(&mut self, cx: &mut Cx) {
        let Some(Drag::Queue(_, p, _)) = &self.drag else { return };
        let dt = self.qs.tick.elapsed().as_secs_f32().min(0.05);
        self.qs.tick = Instant::now();
        let r = self.qs.rect;
        let (top, bottom) = (self.qs.first_top + EDGE * 0.5, r.bottom() - EDGE);
        let k = if p.y < top {
            -((top - p.y) / EDGE).min(1.6)
        } else if p.y > bottom {
            ((p.y - bottom) / EDGE).min(1.6)
        } else {
            return;
        };
        let speed = k.signum() * (120.0 + 1200.0 * k * k);
        self.qs.scroll = (self.qs.scroll + speed * dt).clamp(0.0, self.qs.max);
        cx.repaint();
    }

    pub fn drop_queue(&mut self, from: usize, key: &str, p: Pt, cx: &mut Cx) {
        // dropped away from the list: given up
        let r = self.qs.rect;
        if p.x < r.x - 40.0 || p.x > r.right() + 40.0 {
            return;
        }
        // the song taken, wherever it is now (the queue may have changed during the drag); gone: nothing moves
        let Some(from) = find_entry(&self.queue, from, key) else { return };
        if let Some(to) = self.queue_drop_at(p) {
            self.queue_move(from, to, cx);
        }
    }

    /// Moves the song at `from` before place `to` of the queue (both after the song playing). False: nothing moved.
    pub fn queue_move(&mut self, from: usize, to: usize, cx: &mut Cx) -> bool {
        if from <= self.qpos || from >= self.queue.len() || to <= self.qpos || to == from || to == from + 1 {
            return false;
        }
        if self.in_jam() {
            // the Jam's own rules say who may (jam_cmd), and everybody's queue follows
            if let Some(id) = self.jam_item(from) {
                let at = if to > from { to - 1 } else { to };
                self.jam_cmd(crate::jam::proto::Cmd::Move(id, at), cx);
                self.qs.sel = Some(at);
            }
            return true;
        }
        let at = order::move_rows(&mut self.queue, &[from], to);
        self.qs.sel = Some(at);
        // put in order by hand: the queue no longer follows its playlist's order
        self.queue_from = None;
        self.prepare_next();
        self.queue_dirty = true;
        self.save_queue();
        cx.repaint();
        true
    }

    pub fn queue_remove(&mut self, i: usize, cx: &mut Cx) {
        if self.in_jam() {
            if let Some(id) = self.jam_item(i) {
                self.jam_cmd(crate::jam::proto::Cmd::Del(id), cx);
            }
            return;
        }
        if i < self.queue.len() && i != self.qpos {
            let before = self.queue.clone();
            self.queue.remove(i);
            if i < self.qpos {
                self.qpos -= 1;
            }
            self.qs.sel = self.qs.sel.filter(|_| self.queue.len() > self.qpos + 1).map(|s| s.min(self.queue.len() - 1).max(self.qpos + 1));
            self.prepare_next();
            self.queue_dirty = true;
            self.can_undo(super::order::Undo::Queue { before, after: self.queue.clone() });
            self.say_undo(tr("Removed from the queue"), cx);
        }
    }

    /// "Clear queue": only the song playing stays. It can be undone.
    pub fn queue_clear(&mut self, cx: &mut Cx) {
        if self.in_jam() || self.queue.len() <= 1 {
            return;
        }
        // (what was heard before goes too, and "Undo" is for what was still to come)
        let before: Vec<String> = std::mem::take(&mut self.queue).split_off(self.qpos);
        self.queue = before.first().cloned().into_iter().collect();
        self.qpos = 0;
        self.qs.sel = None;
        self.prepare_next();
        self.queue_dirty = true;
        self.can_undo(super::order::Undo::Queue { before, after: self.queue.clone() });
        self.say_undo(tr("Queue cleared"), cx);
    }

    /// The menu of a row of the queue: "Play next" and "Remove from the queue" first, then the song's own.
    pub fn queue_menu(&mut self, i: usize, p: Pt, cx: &mut Cx) {
        let Some(k) = self.queue.get(i).cloned() else { return };
        self.track_menu(&k, None, p, cx);
        if i == self.qpos {
            return;
        }
        self.qs.sel = Some(i);
        if let Some(m) = &mut self.menu {
            m.items.retain(|(_, a)| !matches!(a, MenuAct::PlayNext(_) | MenuAct::AddQueue(_)));
            let mut first = Vec::new();
            if i > self.qpos + 1 {
                first.push((tr("Play next").to_string(), MenuAct::QueueNext(i, k.clone())));
            }
            first.push((tr("Remove from the queue").to_string(), MenuAct::QueueRemove(i, k)));
            m.items.splice(0..0, first);
        }
    }

    /// Keys while the queue is chosen (Tab, or "Now playing" with its queue): up and down pick a song, Alt + up and
    /// down move it, Enter plays it, Delete removes it, the menu key opens its menu. True: the key was the queue's.
    pub fn queue_key(&mut self, vk: u16, mods: Mods, cx: &mut Cx) -> bool {
        if !self.queue_shown() || self.queue.len() <= self.qpos + 1 {
            return false;
        }
        // (in the window, the queue answers once Tab chose it; in "Now playing" it is the only list)
        if self.qs.sel.is_none() && !self.now_open {
            return false;
        }
        let first = self.qpos + 1;
        let last = self.queue.len() - 1;
        let sel = self.qs.sel.unwrap_or(first).clamp(first, last);
        match vk {
            0x26 | 0x28 if mods.alt => {
                let down = vk == 0x28;
                let to = if down { sel + 2 } else { sel.saturating_sub(1) };
                if (down && sel < last) || (!down && sel > first) {
                    self.queue_move(sel, to, cx);
                }
            }
            0x26 | 0x28 if !mods.ctrl => {
                let s = if vk == 0x28 { (sel + 1).min(last) } else { sel.saturating_sub(1).max(first) };
                self.qs.sel = Some(s);
            }
            0x0D if !mods.ctrl && !mods.alt => {
                self.qs.sel = None;
                self.play_at(sel, cx);
            }
            0x2E => self.queue_remove(sel, cx),
            0x5D | 0x79 => {
                // the menu key, Shift+F10
                if vk == 0x79 && !mods.shift {
                    return false;
                }
                let y = self.qs.first_top + (sel - first) as f32 * QROW - self.qs.scroll + 28.0;
                self.queue_menu(sel, Pt { x: self.qs.rect.x + 60.0, y }, cx);
                self.menu_sel = self.menu.as_ref().and_then(first_item);
            }
            _ => return false,
        }
        self.queue_show_sel();
        cx.repaint();
        true
    }

    /// Scrolls so that the picked song of the queue is in view.
    fn queue_show_sel(&mut self) {
        let Some(s) = self.qs.sel else { return };
        if s <= self.qpos {
            return;
        }
        let top = (s - self.qpos - 1) as f32 * QROW;
        let view = self.qs.rect.bottom() - self.qs.first_top;
        if top < self.qs.scroll {
            self.qs.scroll = top;
        } else if top + QROW > self.qs.scroll + view {
            self.qs.scroll = (top + QROW - view).min(self.qs.max);
        }
    }

    /// The wheel over the queue.
    pub fn queue_wheel(&mut self, dy: f32) {
        self.qs.scroll = (self.qs.scroll - dy * 120.0).clamp(0.0, self.qs.max);
    }

    /// The line where the dragged song would land.
    pub fn paint_queue_drop(&mut self, c: &mut Canvas, x: f32, w: f32) {
        let Some(Drag::Queue(_, p, _)) = &self.drag else { return };
        let Some(at) = self.queue_drop_at(*p) else { return };
        let r = self.qs.rect;
        let ly = (self.qs.first_top + (at - self.qpos - 1) as f32 * QROW - self.qs.scroll - 1.0).clamp(self.qs.first_top - 4.0, r.bottom() - 4.0);
        let accent = self.pal.accent;
        c.fill_round(rect(x + 6.0, ly - 1.5, w - 6.0, 3.0), 1.5, accent);
        c.fill_round(rect(x, ly - 5.0, 10.0, 10.0), 5.0, accent);
        c.fill_round(rect(x + 3.0, ly - 2.0, 4.0, 4.0), 2.0, self.pal.bg);
    }

    /// What is dragged in the queue, by the pointer.
    pub fn paint_queue_chip(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(Drag::Queue(_, pt, k)) = self.drag.clone() else { return };
        let p = self.pal.clone();
        let label = self.lib.tracks.get(&k).map(|t| t.title.clone()).unwrap_or_default();
        let tw = (draw::text_width(c, &label, 13.5, 700) + 32.0).clamp(60.0, 280.0);
        let r = rect((pt.x + 16.0).min(w - tw - 8.0), (pt.y + 12.0).min(h - 44.0), tw, 34.0);
        c.fill_round(r, 10.0, p.accent);
        draw::text(c, &label, r.inset_xy(14.0, 0.0), 13.5, 700, p.on_accent, Align::Left);
    }

    /// "Next up" is empty while the songs like the one asked for are on their way.
    pub fn paint_queue_waiting(&mut self, c: &mut Canvas, r: Rect, dim: Color) {
        if self.radio_wait.is_some() && self.queue.len() <= self.qpos + 1 {
            c.text(tr("Finding songs like this one…"), rect(r.x + 20.0, self.qs.first_top + 8.0, r.w - 40.0, 24.0), plume_ui::Font::Small, dim, Align::Left);
        }
    }

    /// The toast after a song was moved to play next.
    pub fn queue_next(&mut self, i: usize, cx: &mut Cx) {
        let to = self.qpos + 1;
        if self.queue_move(i, to, cx) {
            let title = self.queue.get(to).and_then(|k| self.lib.tracks.get(k)).map(|t| t.title.clone()).unwrap_or_default();
            self.say(fill(tr("Next: {s}"), &[&title]), cx);
        }
    }

    /// Escape, or the window left: the drag of the queue is given up.
    pub fn cancel_queue_drag(&mut self, cx: &mut Cx) -> bool {
        if !matches!(self.drag, Some(Drag::Queue(..))) {
            return false;
        }
        self.drag = None;
        self.pressed = None;
        self.press_at = None;
        cx.capture(false);
        cx.repaint();
        true
    }

    /// The menu open (if any) is driven by the keyboard: up, down, Enter, Escape. True: the key was the menu's.
    pub fn menu_key(&mut self, vk: u16, cx: &mut Cx) -> bool {
        let Some(m) = &self.menu else {
            self.menu_sel = None;
            return false;
        };
        let live: Vec<usize> = m.items.iter().enumerate().filter(|(_, (_, a))| !matches!(a, MenuAct::Header)).map(|(i, _)| i).collect();
        if live.is_empty() {
            return false;
        }
        match vk {
            0x26 | 0x28 => {
                let at = self.menu_sel.and_then(|s| live.iter().position(|i| *i == s));
                let next = match (at, vk == 0x28) {
                    (None, true) => 0,
                    (None, false) => live.len() - 1,
                    (Some(a), true) => (a + 1) % live.len(),
                    (Some(a), false) => (a + live.len() - 1) % live.len(),
                };
                self.menu_sel = Some(live[next]);
            }
            0x0D => {
                if let Some(i) = self.menu_sel.take()
                    && let Some(m) = self.menu.take()
                    && let Some((_, a)) = m.items.get(i).cloned()
                {
                    self.menu_act(a, cx);
                }
            }
            _ => return false,
        }
        cx.repaint();
        true
    }

    /// The menu of the song picked on the page (or of the song playing): the menu key, Shift+F10.
    pub fn menu_for_selection(&mut self, cx: &mut Cx) {
        if let Some(i) = self.sel {
            let y = self
                .row_tops
                .iter()
                .find(|(b, n, _)| (*b..b + n).contains(&i))
                .map(|(b, _, y)| y + (i - b) as f32 * super::ROW_H - self.scroll + 40.0)
                .unwrap_or(200.0);
            self.row_menu(i, Pt { x: self.sidebar_w() + 120.0, y }, cx);
        } else if let Some(k) = self.current().map(|t| t.key.clone()) {
            let y = self.view_h - 10.0;
            self.track_menu(&k, None, Pt { x: 100.0, y }, cx);
        }
        self.menu_sel = self.menu.as_ref().and_then(first_item);
    }
}

/// Where a song of the queue is now: `at` was its place and `key` its key when a menu or a drag took it. Its own
/// place when it is still there; else the nearest place that holds the same song (a song before it left, or came);
/// None when the song is no longer in the queue.
pub fn find_entry(queue: &[String], at: usize, key: &str) -> Option<usize> {
    if queue.get(at).is_some_and(|k| k == key) {
        return Some(at);
    }
    queue.iter().enumerate().filter(|(_, k)| *k == key).map(|(i, _)| i).min_by_key(|i| i.abs_diff(at))
}

/// A menu given to the keyboard starts at its first item.
pub fn first_item(m: &Menu) -> Option<usize> {
    m.items.iter().position(|(_, a)| !matches!(a, MenuAct::Header))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_queue_entry_is_found_where_it_went() {
        let q = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let now = q(&["f:a", "f:b", "f:c", "f:d", "f:e"]);
        assert_eq!(find_entry(&now, 3, "f:d"), Some(3), "unchanged");
        // a song before it left the queue: it is one place up
        assert_eq!(find_entry(&q(&["f:a", "f:c", "f:d", "f:e"]), 3, "f:d"), Some(2));
        // songs added at the end, or before it
        assert_eq!(find_entry(&q(&["f:a", "f:x", "f:b", "f:c", "f:d", "f:e"]), 3, "f:d"), Some(4));
        // gone: nothing (never the song now at its old place)
        assert_eq!(find_entry(&q(&["f:a", "f:b", "f:c", "f:e"]), 3, "f:d"), None);
        assert_eq!(find_entry(&[], 0, "f:d"), None);
        // the same song twice: the copy nearest to where it was
        assert_eq!(find_entry(&q(&["f:d", "f:a", "f:b", "f:c", "f:e", "f:d"]), 4, "f:d"), Some(5));
    }
}
