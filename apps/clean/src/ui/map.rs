//! The Map page: where the scan is, a treemap of the folder (each block as big as what it holds, its biggest
//! folders opened one level), and the list of its folders and files, or of the biggest files under it.

use super::{App, Bar, Hit, ListMode, ROW_H, paint::HUES};
use crate::{
    clean::human,
    i18n::{count, decimal, fill, filled, tf, tr},
    scan::{DENIED, Order},
};
use plume_ui::{
    Align, Btn, Canvas, Color, Font, Rect, Tone, icons,
    parts::{self, PAGE_PAD, TITLE_H},
    rect,
};
use std::sync::atomic::Ordering;

fn worst(row: &[f64], sum: f64, side: f64) -> f64 {
    let (mut lo, mut hi) = (f64::MAX, 0.0f64);
    for &v in row {
        lo = lo.min(v);
        hi = hi.max(v);
    }
    if lo <= 0.0 || sum <= 0.0 {
        return f64::MAX;
    }
    let (s2, w2) = (sum * sum, side * side);
    (w2 * hi / s2).max(s2 / (w2 * lo))
}

/// Squarified treemap: rectangles for `values` (biggest first) filling `area`, each as big as its value, as square as
/// possible. A zero value gets an empty rectangle.
pub fn squarify(values: &[f64], area: Rect) -> Vec<Rect> {
    let mut out = vec![Rect::default(); values.len()];
    let total: f64 = values.iter().filter(|v| **v > 0.0).sum();
    if total <= 0.0 || area.is_empty() {
        return out;
    }
    let k = (area.w as f64 * area.h as f64) / total;
    let a: Vec<f64> = values.iter().map(|v| v.max(0.0) * k).collect();
    let (mut x, mut y, mut w, mut h) = (area.x as f64, area.y as f64, area.w as f64, area.h as f64);
    let n = a.iter().rposition(|v| *v > 0.0).map_or(0, |i| i + 1);
    let mut i = 0;
    while i < n {
        let side = w.min(h);
        let mut j = i + 1;
        let mut sum = a[i];
        let mut best = worst(&a[i..j], sum, side);
        while j < n {
            let s = sum + a[j];
            let ws = worst(&a[i..=j], s, side);
            if ws > best {
                break;
            }
            best = ws;
            sum = s;
            j += 1;
        }
        if w >= h {
            let cw = if h > 0.0 { sum / h } else { 0.0 };
            let mut yy = y;
            for k in i..j {
                let bh = if cw > 0.0 { a[k] / cw } else { 0.0 };
                out[k] = rect(x as f32, yy as f32, cw as f32, bh as f32);
                yy += bh;
            }
            x += cw;
            w -= cw;
        } else {
            let rh = if w > 0.0 { sum / w } else { 0.0 };
            let mut xx = x;
            for k in i..j {
                let bw = if rh > 0.0 { a[k] / rh } else { 0.0 };
                out[k] = rect(xx as f32, y as f32, bw as f32, rh as f32);
                xx += bw;
            }
            y += rh;
            h -= rh;
        }
        i = j;
    }
    out
}

/// A piece of the path: the folder's name, the scanned folder's own name (or "C:" for a drive).
fn crumb(t: &crate::scan::Tree, id: u32) -> String {
    if id != 0 {
        return t.name(id).to_string();
    }
    match t.root.file_name() {
        Some(n) => n.to_string_lossy().to_string(),
        None => t.root.to_string_lossy().trim_end_matches('\\').to_string(),
    }
}

impl App {
    pub fn paint_map(&mut self, c: &mut Canvas, page: Rect) {
        let p = self.pal.clone();
        let x = page.x + PAGE_PAD;
        let w = page.w - 2.0 * PAGE_PAD;
        if let Some(prog) = self.scanning.clone() {
            let target = self.target.as_ref().map(|t| t.to_string_lossy().to_string()).unwrap_or_default();
            let y = c.page_title(x, TITLE_H, w, tr("Scanning…"), &target);
            let r = rect(x, y, w.min(560.0), 116.0);
            c.card(r);
            let q = r.inset(18.0);
            let bx = self.button_left_of(c, q.right(), q.y, 44.0, &Btn::new(tr("Stop")), false, Hit::CancelScan);
            c.text(&human(prog.bytes.load(Ordering::Relaxed)), rect(q.x, q.y - 2.0, bx - q.x - 12.0, 34.0), Font::Hero, p.t1, Align::Left);
            let files = fill(tr("{n} files so far"), &[&count(prog.files.load(Ordering::Relaxed))]);
            c.text(&files, rect(q.x, q.y + 34.0, bx - q.x - 12.0, 20.0), Font::Body, p.t2, Align::Left);
            // a moving stripe: busy
            let t = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() % 1600) as f32 / 1600.0;
            let track = rect(q.x, q.bottom() - 6.0, q.w, 6.0);
            c.fill_round(track, 3.0, p.fill);
            let sw = track.w * 0.3;
            c.clip(track);
            c.fill_round(rect(track.x + (track.w + sw) * t - sw, track.y, sw, track.h), 3.0, p.accent);
            c.unclip();
            return;
        }
        let Some(t) = self.tree.clone() else {
            self.empty_state(
                c,
                page,
                &super::paint::ic::MAP,
                tr("No scan yet"),
                tr("Scan a drive or a folder to see what fills it."),
                Some((tr("Choose a drive"), Hit::GoScan)),
            );
            return;
        };
        // what can be done with the folder shown, on the right
        let top = TITLE_H;
        let again = Btn::round(&icons::RELOAD, tr("Rescan"));
        let mut rx = self.button_left_of(c, x + w, top, 32.0, &again, false, Hit::Rescan);
        rx = self.button_left_of(c, rx - 8.0, top, 32.0, &Btn::new(tr("Plume FEx")), false, Hit::Fex);
        rx = self.button_left_of(c, rx - 8.0, top, 32.0, &Btn::new(tr("Explorer")), false, Hit::Explorer);
        // the way back, then the path, clickable piece by piece: the folder shown is the title
        let up = Btn::round(&icons::UP, tf("Up one folder", "Dossier parent"));
        self.button(c, rect(x - 6.0, top, 32.0, 32.0), &up, self.cur == 0, Hit::Up);
        let mut px = x + 32.0;
        let max_x = rx - 16.0;
        let chain = t.chain(self.cur);
        let (&here, before) = chain.split_last().unwrap_or((&0, &[]));
        let title = crumb(&t, here);
        let title_w = c.text_width(&title, Font::Large).ceil() + 4.0;
        // when too long, only the end of the path
        let widths: Vec<f32> = before.iter().map(|&id| c.btn_w(&Btn::new(&crumb(&t, id))) - 12.0 + 16.0).collect();
        let mut start = 0;
        while start < before.len() && px + widths[start..].iter().sum::<f32>() + title_w > max_x {
            start += 1;
        }
        if start > 0 {
            c.text("…", rect(px, top, 18.0, 32.0), Font::BodyBold, p.t3, Align::Left);
            px += 18.0;
        }
        for (&id, cw) in before[start..].iter().zip(&widths[start..]) {
            let name = crumb(&t, id);
            self.button(c, rect(px, top, cw - 16.0, 32.0), &Btn::new(&name).tone(Tone::Ghost), false, Hit::Crumb(id));
            c.icon(&icons::CHEVRON_RIGHT, rect(px + cw - 15.0, top + 9.0, 14.0, 14.0), p.t3);
            px += cw;
        }
        c.text(&title, rect(px + 4.0, top, (max_x - px - 4.0).max(40.0), 32.0), Font::Large, p.t1, Align::Left);

        let node = *t.node(self.cur);
        let mut sub = format!("{}  ·  {}", filled("{size} in {n} files", &[&human(node.size), &count(node.files)]), t.path(self.cur).display());
        if self.cur == 0 {
            let took = if t.millis < 1000 { format!("{} ms", t.millis) } else { decimal(&format!("{:.1} s", t.millis as f32 / 1000.0)) };
            sub.push_str(&fill(tr(" · read in {t}"), &[&took]));
        }
        if node.flags & DENIED != 0 || t.node(0).flags & crate::scan::UNSURE != 0 && self.cur == 0 {
            sub.push_str(tr(" · some folders could not be read"));
        }
        c.text(&sub, rect(x, top + 36.0, w, 20.0), Font::Small, p.t3, Align::Left);

        let y = top + 66.0;
        let list_w = (w * 0.4).clamp(300.0, 440.0);
        let area = rect(x, y, w - list_w - 12.0, page.bottom() - y - 20.0);
        self.paint_treemap(c, area);
        let list = rect(area.right() + 12.0, y, list_w, area.h);
        self.paint_list(c, list);
    }

    /// The color of block `k`: soft enough for the names written on it to read, in dark as in light.
    fn block_color(&self, k: usize) -> Color {
        let base = Color::hex(HUES[k % HUES.len()]);
        if self.pal.dark { base.fade(0.42).over(Color::hex(0x202024)) } else { base.fade(0.42).over(Color::hex(0xffffff)) }
    }

    fn paint_treemap(&mut self, c: &mut Canvas, area: Rect) {
        let p = self.pal.clone();
        let Some(t) = self.tree.clone() else { return };
        c.card(area);
        let inner = area.inset(8.0);
        let mut kids = t.sorted_children(self.cur, Order::Size, true);
        kids.retain(|&k| t.node(k).size > 0);
        kids.truncate(400);
        if kids.is_empty() {
            self.empty_state(c, inner, &icons::FOLDER, tr("Empty folder"), tr("This folder holds nothing that takes space."), None);
            return;
        }
        let vals: Vec<f64> = kids.iter().map(|&k| t.node(k).size as f64).collect();
        let rects = squarify(&vals, inner);
        let sel = self.sel;
        let hover_id = match &self.hover {
            Some(Hit::Block(id)) => Some(*id),
            Some(Hit::Row(i)) => self.rows.get(*i).copied(),
            _ => None,
        };
        for (k, (&id, r)) in kids.iter().zip(rects.iter()).enumerate() {
            let b = r.inset(1.5);
            if b.w < 2.0 || b.h < 2.0 {
                continue;
            }
            let col = self.block_color(k);
            let n = *t.node(id);
            let rad = 6.0f32.min(b.w / 3.0).min(b.h / 3.0);
            c.fill_round(b, rad, if n.is_dir() { col } else { col.mix(p.card, 0.35) });
            self.hits.add(b, Hit::Block(id));
            // the name, and the size beside it or under it: whatever does not fit is in the tooltip
            let name = t.name(id);
            let size = human(n.size);
            c.tip(b, &format!("{name} · {size}"), &("block", id));
            let sw = c.text_width(&size, Font::SmallBold).ceil() + 4.0;
            let nw = c.text_width(name, Font::BodyBold).ceil() + 2.0;
            let beside = nw + sw + 24.0 <= b.w;
            let label_h = if beside || b.h < 52.0 || b.w < 44.0 { 24.0 } else { 42.0 };
            if b.w > 44.0 && b.h > 26.0 {
                let room = b.w - 14.0 - if beside { sw } else { 0.0 };
                c.text(name, rect(b.x + 8.0, b.y + 2.0, room, 22.0), Font::BodyBold, p.t1, Align::Left);
                if beside {
                    c.text(&size, rect(b.right() - sw - 6.0, b.y + 2.0, sw, 22.0), Font::SmallBold, p.t1.fade(0.75), Align::Right);
                } else if label_h > 30.0 {
                    c.text(&size, rect(b.x + 8.0, b.y + 21.0, b.w - 12.0, 18.0), Font::Small, p.t1.fade(0.75), Align::Left);
                }
            }
            // one level deeper inside big folders
            if n.is_dir() && b.w > 60.0 && b.h > label_h + 30.0 {
                let room = rect(b.x + 4.0, b.y + label_h + 2.0, b.w - 8.0, b.h - label_h - 6.0);
                let mut sub = t.sorted_children(id, Order::Size, true);
                sub.retain(|&s| t.node(s).size > 0);
                sub.truncate(120);
                let sv: Vec<f64> = sub.iter().map(|&s| t.node(s).size as f64).collect();
                let srects = squarify(&sv, room);
                for (&sid, sr) in sub.iter().zip(srects.iter()) {
                    let sb = sr.inset(1.0);
                    if sb.w < 3.0 || sb.h < 3.0 {
                        continue;
                    }
                    let sn = t.node(sid);
                    let shade = if sn.is_dir() {
                        Color::hex(0x000000).fade(if p.dark { 0.22 } else { 0.1 })
                    } else {
                        Color::hex(0xffffff).fade(if p.dark { 0.08 } else { 0.25 })
                    };
                    c.fill_round(sb, 3.0f32.min(sb.w / 3.0), shade.over(col));
                    let sub_name = t.name(sid);
                    c.tip(sb, &format!("{sub_name} · {}", human(sn.size)), &("block", sid));
                    // (a name cut after three letters says nothing: the tooltip has it)
                    if sb.h > 22.0 && sb.w > 34.0 && (c.text_width(sub_name, Font::Small) + 12.0 <= sb.w || sb.w > 74.0) {
                        c.text(sub_name, rect(sb.x + 6.0, sb.y + 2.0, sb.w - 10.0, 18.0), Font::Small, p.t1.fade(0.9), Align::Left);
                    }
                    if hover_id == Some(sid) || sel == Some(sid) {
                        c.stroke_round(sb, 3.0, p.t1, 2.0);
                    }
                    self.hits.add(sb, Hit::Block(sid));
                }
            }
            if hover_id == Some(id) || sel == Some(id) {
                c.stroke_round(b, rad, p.t1, 2.0);
            }
        }
    }

    fn paint_list(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        let Some(t) = self.tree.clone() else { return };
        c.card(r);
        // contents or biggest files, across the card
        let seg = rect(r.x + 12.0, r.y + 12.0, r.w - 24.0, parts::BTN_H);
        let ids = [Hit::Mode(ListMode::Contents), Hit::Mode(ListMode::Files)];
        let hot = ids.iter().position(|h| self.hovered(h));
        let labels = [tr("In this folder"), tr("Biggest files")];
        for (q, id) in c.choices(seg, &labels, (self.mode == ListMode::Files) as usize, hot, &ids).into_iter().zip(ids) {
            self.hits.add(q, id);
        }
        // column titles: a press sorts, a second one turns the order over
        let head = rect(r.x + 14.0, seg.bottom() + 6.0, r.w - 28.0, 28.0);
        let cols = [
            (tr("Name"), Order::Name, rect(head.x + 30.0, head.y, 110.0, head.h), Align::Left),
            (tr("Changed"), Order::Date, rect(head.right() - 186.0, head.y, 96.0, head.h), Align::Right),
            (tr("Size"), Order::Size, rect(head.right() - 88.0, head.y, 88.0, head.h), Align::Right),
        ];
        for (label, order, q, align) in cols {
            let on = self.order == order;
            let words = format!("{label}{}", if on { if self.desc { " ↓" } else { " ↑" } } else { "" });
            let hit = Hit::Sort(order);
            let ink = if on || self.hovered(&hit) { p.t1 } else { p.t3 };
            c.text(&words, q, Font::SmallBold, ink, align);
            c.note(q, parts::Role::Button, label, self.st(&hit).on(on), &hit);
            self.hits.add(q, hit);
        }
        c.hline(head.x, head.bottom(), head.w, p.line);
        // rows
        let rows_r = rect(r.x + 6.0, head.bottom() + 4.0, r.w - 12.0, r.bottom() - head.bottom() - 10.0);
        self.list_rect = rows_r;
        let content = self.rows.len() as f32 * ROW_H;
        self.list_scroll = self.list_scroll.min((content - rows_r.h).max(0.0));
        if self.rows.is_empty() {
            self.empty_state(c, rows_r, &icons::FOLDER, tr("Empty folder"), tr("Nothing here."), None);
            return;
        }
        // color of each child as in the map
        let order_by_size: Vec<u32> = {
            let mut v = t.sorted_children(self.cur, Order::Size, true);
            v.retain(|&k| t.node(k).size > 0);
            v
        };
        let parent_size = t.node(self.cur).size.max(1);
        let first = (self.list_scroll / ROW_H).floor() as usize;
        let now = crate::clean::now_filetime();
        // (Tab stops at the row chosen, or at the first one in sight)
        let last = first + (rows_r.h / ROW_H) as usize;
        let at = self.sel.and_then(|id| self.rows.iter().position(|r| *r == id));
        let stop = at.filter(|k| (first..=last).contains(k)).unwrap_or(first);
        self.sight = Some(rows_r);
        c.clip(rows_r);
        for i in first..self.rows.len() {
            let y = rows_r.y + i as f32 * ROW_H - self.list_scroll;
            if y > rows_r.bottom() {
                break;
            }
            let id = self.rows[i];
            let n = *t.node(id);
            let row = rect(rows_r.x, y + 1.0, rows_r.w - 6.0, ROW_H - 2.0);
            let hit = Hit::Row(i);
            let selected = self.sel == Some(id);
            let mut st = self.st(&hit).on(selected);
            st.hot |= matches!(self.hover, Some(Hit::Block(b)) if b == id);
            c.list_row(row, &format!("{}, {}", t.name(id), human(n.size)), st, i == stop, &hit);
            if let Some(k) = order_by_size.iter().position(|&x| x == id) {
                c.fill_round(rect(row.x + 8.0, row.y + 15.0, 8.0, 8.0), 2.5, Color::hex(HUES[k % HUES.len()]));
            }
            c.icon(if n.is_dir() { &icons::FOLDER } else { &icons::FILE }, rect(row.x + 24.0, row.y + 11.0, 16.0, 16.0), if selected { p.ink } else { p.t2 });
            let name_w = row.w - 48.0 - 190.0;
            let name = if self.mode == ListMode::Files {
                t.name(id).to_string()
            } else if n.flags & DENIED != 0 {
                format!("{}  ⚠", t.name(id))
            } else {
                t.name(id).to_string()
            };
            c.text(&name, rect(row.x + 48.0, row.y, name_w, row.h), Font::Body, p.t1, Align::Left);
            // a bar: share of the folder
            let k = n.size as f32 / parent_size as f32;
            let track = rect(row.x + 48.0, row.bottom() - 5.0, name_w, 3.0);
            c.fill_round(track, 1.5, p.fill);
            c.fill_round(rect(track.x, track.y, (name_w * k).max(2.0), 3.0), 1.5, p.accent.fade(0.7));
            c.text(&crate::i18n::ago(n.mtime, now), rect(row.right() - 196.0, row.y, 90.0, row.h), Font::Small, p.t3, Align::Right);
            c.text(&human(n.size), rect(row.right() - 96.0, row.y, 88.0, row.h), Font::BodyBold, p.t1, Align::Right);
            self.hit(row, hit);
        }
        c.unclip();
        self.sight = None;
        self.bar(c, rows_r, content, self.list_scroll, Bar::Map);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn treemap_fills_the_area() {
        let area = rect(10.0, 20.0, 400.0, 300.0);
        let vals = [500.0, 250.0, 120.0, 80.0, 40.0, 10.0, 0.0];
        let rs = squarify(&vals, area);
        let total: f64 = vals.iter().sum();
        for (v, r) in vals.iter().zip(rs.iter()) {
            let want = v / total * 120_000.0;
            let got = r.w as f64 * r.h as f64;
            assert!((want - got).abs() < 1.0, "{v}: {got} vs {want}");
            if *v > 0.0 {
                assert!(r.x >= 9.99 && r.y >= 19.99 && r.right() <= 410.01 && r.bottom() <= 320.01, "{r:?}");
            }
        }
        // no overlap between the two biggest
        let (a, b) = (rs[0], rs[1]);
        assert!(a.intersect(&b).w * a.intersect(&b).h < 0.01);
        // squarish: the biggest block is not a sliver
        assert!(a.w.min(a.h) / a.w.max(a.h) > 0.4);
        assert!(squarify(&[], area).is_empty());
        assert!(squarify(&[0.0, 0.0], area).iter().all(|r| r.is_empty()));
    }
}
