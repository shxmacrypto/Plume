//! The Cleanup page: what is ticked and what the drive gains from it at the top, one compact row per suggestion (what it
//! is, its size, what blocks it), the files of a list to pick one by one, and the space before and after once done.

use super::{App, Bar, Dups, Gain, Hit, blocked_text, paint::ic};
use crate::{
    clean::{Blocked, Kind, human},
    i18n::{ago, count, fill, filled, named, tf, tr},
};
use plume_ui::{
    Align, Btn, Canvas, Color, Font, Rect, Tone, icons,
    icons::Icon,
    parts::{self, PAGE_PAD, TITLE_H},
    rect,
};
use std::{path::Path, sync::atomic::Ordering};

/// A row of the review list.
pub const REVIEW_ROW: f32 = 46.0;

fn icon_of(k: Kind) -> &'static Icon {
    match k {
        Kind::Temp | Kind::SystemTemp => &ic::CLOCK,
        Kind::RecycleBin => &icons::TRASH,
        Kind::Browser(_) => &ic::GLOBE,
        Kind::Thumbnails => &ic::IMAGE,
        Kind::CrashDumps | Kind::SystemDumps => &ic::BUG,
        Kind::UpdateLeftovers => &ic::BOX,
        Kind::OldDownloads => &ic::DOWN,
        Kind::Large => &ic::BIG,
        Kind::Duplicates => &ic::DUP,
        Kind::EmptyFolders => &ic::EMPTY,
    }
}

/// How the page shows its suggestions: what is safe to clean, what is to be looked at first, and what holds nothing
/// (indices of `sugg`).
pub fn groups(sugg: &[crate::clean::Suggestion]) -> (Vec<usize>, Vec<usize>, Vec<usize>) {
    let (mut safe, mut look, mut none) = (vec![], vec![], vec![]);
    for (i, s) in sugg.iter().enumerate() {
        // (duplicates, and what a scan finds, are always offered: their row says what to do; the Recycle Bin is emptied
        // for good)
        if s.kind == Kind::Duplicates || s.blocked == Some(Blocked::NeedScan) || (s.kind.review() || s.kind == Kind::RecycleBin) && s.count > 0 {
            look.push(i);
        } else if s.count > 0 {
            safe.push(i);
        } else {
            none.push(i);
        }
    }
    (safe, look, none)
}

/// The rows "Tick all" ticks: safe, and not blocked.
pub fn safe_rows(sugg: &[crate::clean::Suggestion]) -> Vec<usize> {
    groups(sugg).0.into_iter().filter(|&i| sugg[i].blocked.is_none()).collect()
}

impl App {
    pub fn paint_cleanup(&mut self, c: &mut Canvas, page: Rect) {
        if let Some(i) = self.review
            && i < self.sugg.len()
        {
            self.paint_review(c, page, i);
            return;
        }
        let p = self.pal.clone();
        let x = page.x + PAGE_PAD;
        let w = (page.w - 2.0 * PAGE_PAD).min(1080.0);
        let total: u64 = self.sugg.iter().filter(|s| s.blocked.is_none() && !s.kind.review() && s.kind != Kind::RecycleBin).map(|s| s.size).sum();
        let sub = if self.measuring && self.sugg.is_empty() {
            tr("Looking at temporary files, caches and downloads…").to_string()
        } else if total == 0 {
            tr("Nothing to clean").to_string()
        } else {
            fill(tr("{size} can be freed safely. Nothing is ticked until you choose."), &[&human(total)])
        };
        let label = if self.measuring { tr("Measuring…") } else { tr("Refresh") };
        let b = Btn::new(label).icon(&icons::RELOAD).tone(Tone::Ghost);
        let bx = self.button_left_of(c, x + w, TITLE_H, 32.0, &b, self.measuring, Hit::Refresh);
        let mut y = c.page_title(x, TITLE_H, bx - x - 12.0, tr("Free up space"), &sub);
        y = if self.result.is_some() { self.paint_result(c, x, y, w) } else { self.paint_total(c, x, y, w) } + 20.0;

        // the rows
        let area = rect(page.x, y, page.w, page.bottom() - y);
        self.clean_rect = area;
        self.sight = Some(area);
        c.clip(area);
        let mut ry = y - self.clean_scroll;
        let (safe, look, none) = groups(&self.sugg);
        if !safe.is_empty() {
            c.group_title(x, ry, w, tf("Safe to clean", "Sans risque"));
            let rows = safe_rows(&self.sugg);
            if !rows.is_empty() {
                let all = rows.iter().all(|&i| self.sugg[i].selected);
                let b = Btn::new(if all { tr("Untick all") } else { tr("Tick all") }).tone(Tone::Ghost);
                self.button_left_of(c, x + w, ry - 5.0, parts::BTN_H, &b, false, Hit::TickSafe);
            }
            ry += 30.0;
            ry = self.paint_rows(c, x, ry, w, &safe, true) + 24.0;
        }
        if !look.is_empty() {
            ry = c.group_title(x, ry, w, tf("Look before you clean", "À regarder avant"));
            ry = self.paint_rows(c, x, ry, w, &look, false) + 24.0;
        }
        if !none.is_empty() {
            let names: Vec<&str> = none.iter().map(|&i| tr(self.sugg[i].kind.title())).collect();
            let line = format!("{}: {}", tr("Nothing to clean"), names.join(", "));
            let h = c.text_height(&line, w, Font::Small);
            c.text_block(&line, rect(x, ry - 8.0, w, h), Font::Small, p.t3);
            ry += h + 16.0;
        }
        if self.places.other {
            let line = tr(super::OTHER_ACCOUNT);
            let h = c.text_height(line, w, Font::Body);
            c.text_block(line, rect(x, ry - 8.0, w, h), Font::Body, p.t2);
            ry += h + 16.0;
        }
        c.unclip();
        self.sight = None;
        let content = ry + self.clean_scroll - y;
        self.clean_scroll = self.clean_scroll.min((content - area.h).max(0.0));
        self.bar(c, area, content, self.clean_scroll, Bar::Page);
        if self.sugg.is_empty() && self.measuring {
            self.empty_state(c, area, &ic::SPARKLE, tr("Measuring…"), tr("Looking at temporary files, caches and downloads…"), None);
        }
    }

    /// What is ticked, counted as it grows, what the drive has now and would have after, and the button.
    fn paint_total(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let p = self.pal.clone();
        let card = rect(x, y, w, 108.0);
        c.card(card);
        let sel = self.selected_total();
        let any = crate::clean::ready(&self.sugg);
        let label = if self.cleaning { tr("Cleaning…") } else { tr("Clean selected") };
        let b = Btn::new(label).icon(&ic::SPARKLE).primary();
        let bx = self.button_left_of(c, card.right() - 18.0, y + 12.0, 40.0, &b, !any || self.cleaning, Hit::Clean);
        // empty folders weigh nothing: their number tells what is ticked
        let folders: u64 = crate::clean::to_clean(&self.sugg).iter().filter(|s| s.kind == Kind::EmptyFolders).map(crate::clean::ticked_count).sum();
        let shown = c.ease(&"total", 0, sel as f32, 0.45);
        let big = if sel == 0 && folders > 0 { crate::i18n::folders(folders) } else { human(if shown == sel as f32 { sel } else { shown as u64 }) };
        let tw = bx - x - 36.0;
        c.text(&big, rect(x + 18.0, y + 14.0, tw, 34.0), Font::Hero, if any { p.t1 } else { p.t3 }, Align::Left);
        let bw = c.text_width(&big, Font::Hero) + 12.0;
        let hint = if any { tf("selected", "sélectionnés") } else { tr("Tick what you want to clean.") };
        c.text(hint, rect(x + 18.0 + bw, y + 18.0, (tw - bw).max(0.0), 28.0), Font::Body, p.t2, Align::Left);
        let bar = rect(x + 18.0, y + 58.0, w - 36.0, 8.0);
        if self.cleaning {
            let (done, of) = (self.clean_done.load(Ordering::Relaxed) as f32, self.clean_jobs.max(1) as f32);
            // (a step per suggestion; the one under way counts for a little: the bar is never empty)
            c.progress(bar, ((done + 0.2) / of).min(1.0), &"cleaning");
            return card.bottom();
        }
        // the drive that gains the most, named when it is not the usual one (`sel` counts for what is on it)
        let (drive, sel) = crate::clean::main_drive(&self.sugg, &self.places);
        let (total, free) = self.space_of(&drive);
        if total > 0 {
            let part = |v: u64| v as f32 / total as f32;
            self.space_bar(c, bar, 1.0 - part(free), part(sel), &"gain");
            let line = if sel == 0 {
                filled("{free} free of {total}", &[&human(free), &human(total)])
            } else if self.to_bin() {
                named(
                    "{free} {after}",
                    tf("{free} free now, {after} once the Recycle Bin is emptied", "{free} libres maintenant, {after} une fois la Corbeille vidée"),
                    &[&human(free), &human(free + sel)],
                )
            } else {
                named("{free} {after}", tf("{free} free now, {after} after", "{free} libres maintenant, {after} après"), &[&human(free), &human(free + sel)])
            };
            let line = self.drive_name(&drive) + &line;
            c.text(&line, rect(x + 18.0, y + 74.0, w - 36.0, 20.0), Font::Small, p.t2, Align::Left);
        }
        card.bottom()
    }

    /// The size and the free space of a drive: the profile's, or one of the others ((0, 0): not a drive of this PC).
    fn space_of(&self, drive: &Path) -> (u64, u64) {
        if drive == crate::clean::drive_of(&self.places.local) {
            return self.space;
        }
        let same = |d: &&crate::drives::Drive| d.root.as_os_str().eq_ignore_ascii_case(drive);
        self.drives.iter().find(same).map_or((0, 0), |d| (d.total, d.free))
    }

    /// "D:  ·  " before the space of a drive that is not the profile's.
    fn drive_name(&self, drive: &Path) -> String {
        if drive == crate::clean::drive_of(&self.places.local) {
            return String::new();
        }
        format!("{}  ·  ", drive.to_string_lossy().trim_end_matches('\\'))
    }

    /// The last cleanup: what it gave, and the drive's free space before and after.
    fn paint_result(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let Some(o) = self.result.clone() else { return y };
        let p = self.pal.clone();
        let mut notes: Vec<String> = Vec::new();
        if self.result_in_bin {
            notes.push(tr("Empty the Recycle Bin to get the space back.").into());
        }
        if o.failed > 0 {
            notes.push(fill(tr("{n} in use, left in place."), &[&count(o.failed)]));
        }
        if o.refused > 0 {
            notes.push(fill(tr("{n} not touched: Plume Clean never removes them there."), &[&count(o.refused)]));
        }
        let note = notes.join(" ");
        let nh = if note.is_empty() { 0.0 } else { c.text_height(&note, w - 36.0, Font::Body) + 8.0 };
        let gain = self.gain.clone().filter(|g| g.total > 0);
        let card = rect(x, y, w, 66.0 + nh + if gain.is_some() { 58.0 } else { 0.0 });
        c.card(card);
        c.fill_round(card, parts::CARD_R, p.accent.fade(if p.dark { 0.1 } else { 0.08 }));
        let mut bx = self.button_left_of(c, card.right() - 18.0, y + 14.0, 38.0, &Btn::new(tr("OK")), false, Hit::DismissResult);
        // (once the page is measured again, the bin says what it holds)
        if self.result_in_bin && self.sugg.iter().any(|s| s.kind == Kind::RecycleBin && s.count > 0) {
            let b = Btn::new(tf("Empty the Recycle Bin", "Vider la Corbeille")).icon(&icons::TRASH);
            bx = self.button_left_of(c, bx - 10.0, y + 14.0, 38.0, &b, self.measuring || self.cleaning, Hit::EmptyBin);
        }
        let d = rect(x + 18.0, y + 19.0, 28.0, 28.0);
        c.fill_round(d, 14.0, p.accent);
        c.icon_stroke(&icons::CHECK, d.centered(16.0, 16.0), parts::ink_on(p.accent), 2.2);
        c.text(&fill(tr("{size} freed."), &[&human(o.freed)]), rect(x + 58.0, y + 16.0, bx - x - 70.0, 34.0), Font::Hero, p.t1, Align::Left);
        let mut ny = y + 60.0;
        if nh > 0.0 {
            c.text_block(&note, rect(x + 18.0, ny, w - 36.0, nh), Font::Body, p.t2);
            ny += nh;
        }
        if let Some(Gain { drive, total, before, after }) = gain {
            let name = self.drive_name(&drive);
            for (k, (label, free)) in [(tf("Before", "Avant"), before), (tf("After", "Après"), after)].into_iter().enumerate() {
                let r = rect(x + 18.0, ny + k as f32 * 24.0, w - 36.0, 20.0);
                c.text(label, rect(r.x, r.y, 70.0, r.h), Font::Small, p.t2, Align::Left);
                let words = name.clone() + &fill(tf("{free} free", "{free} libres"), &[&human(free)]);
                c.text(&words, rect(r.right() - 150.0, r.y, 150.0, r.h), Font::SmallBold, p.t1, Align::Right);
                self.space_bar(c, rect(r.x + 74.0, r.y + 7.0, r.w - 74.0 - 160.0, 6.0), 1.0 - free as f32 / total as f32, 0.0, &("gain", k));
            }
        }
        card.bottom()
    }

    /// The button of a row: what to do about it before it can be ticked, or its list.
    fn row_action(&self, i: usize) -> Option<(&'static str, Hit)> {
        let s = &self.sugg[i];
        match (s.kind, &s.blocked, self.dups) {
            (_, Some(Blocked::NeedScan), _) => Some((tr("Scan"), Hit::GoScan)),
            (Kind::Duplicates, None, Dups::Running) => Some((tr("Stop"), Hit::CancelDupes)),
            (Kind::Duplicates, None, Dups::NotYet) => Some((tr("Find duplicates"), Hit::FindDupes)),
            (k, None, _) if k.review() && s.count > 0 => Some((tr("Review"), Hit::Review(i))),
            _ => None,
        }
    }

    /// One card of rows. `safe`: the group whose last row offers the administrator rights when some need them.
    fn paint_rows(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, rows: &[usize], safe: bool) -> f32 {
        let p = self.pal.clone();
        const RIGHT: f32 = 128.0;
        // the buttons of the group, in one column
        let labels: Vec<&str> = rows.iter().filter_map(|&i| self.row_action(i)).map(|a| a.0).collect();
        let aw = labels.iter().map(|l| c.btn_w(&Btn::new(l)) + 14.0).fold(0.0, f32::max);
        let tx = x + 86.0;
        let tw = w - 86.0 - 18.0 - RIGHT - aw - 16.0;
        let hs: Vec<f32> = rows.iter().map(|&i| c.text_height(tr(self.sugg[i].kind.explain()), tw, Font::Small).min(33.0) + 40.0).collect();
        let admin = safe && self.sugg.iter().any(|s| s.blocked == Some(Blocked::Admin));
        let card = rect(x, y, w, hs.iter().sum::<f32>() + if admin { 52.0 } else { 0.0 });
        c.card(card);
        let mut ry = y;
        for (k, (&i, h)) in rows.iter().zip(hs).enumerate() {
            let s = self.sugg[i].clone();
            let usable = s.blocked.is_none() && s.count > 0;
            let on = s.selected && usable;
            let r = rect(x, ry, w, h);
            ry += h;
            if k > 0 {
                c.hline(x + 18.0, r.y, w - 36.0, p.line);
            }
            let hit = Hit::Tick(i);
            let back = rect(r.x + 5.0, r.y + 4.0, r.w - 10.0, r.h - 8.0);
            if on {
                c.fill_round(back, parts::ROW_R, p.accent.fade(if p.dark { 0.12 } else { 0.1 }));
            } else if usable && self.hovered(&hit) {
                c.fill_round(back, parts::ROW_R, p.hover);
            }
            let title = tr(s.kind.title());
            c.tick(rect(x + 18.0, r.y, 20.0, h), title, self.st(&hit).on(on).off(!usable), &hit);
            if usable {
                // (the whole row ticks)
                self.hit(r, hit);
            }
            c.icon(icon_of(s.kind), rect(x + 54.0, r.y + (h - 18.0) / 2.0, 18.0, 18.0), if on { p.ink } else { p.t2 });
            c.text(title, rect(tx, r.y + 9.0, tw, 20.0), Font::BodyBold, p.t1, Align::Left);
            let words = rect(tx, r.y + 29.0, tw, h - 38.0);
            c.clip(words);
            c.text_block(tr(s.kind.explain()), words, Font::Small, p.t3);
            c.unclip();
            // what to do about it, then its size
            if let Some((label, hit)) = self.row_action(i) {
                self.button_left_of(c, r.right() - 18.0, r.y, h, &Btn::new(label).named(&format!("{label}: {title}")), false, hit);
            }
            let right = r.right() - 18.0 - aw;
            let cy = r.y + h / 2.0;
            let line = |c: &mut Canvas, y: f32, words: &str, ink: Color| {
                c.text(words, rect(right - RIGHT - 60.0, y, RIGHT + 60.0, 18.0), Font::Small, ink, Align::Right);
            };
            if s.blocked == Some(Blocked::NeedScan) {
                line(c, cy - 9.0, tr("Scan a drive first"), p.t3);
                continue;
            }
            if s.kind == Kind::Duplicates && self.dups != Dups::Done {
                if self.dups == Dups::Running {
                    let read = self.dup_progress.as_ref().map(|p| p.read.load(Ordering::Relaxed)).unwrap_or(0);
                    line(c, cy - 9.0, &fill(tr("Comparing files… {size} read"), &[&human(read)]), p.t3);
                }
                continue;
            }
            if s.count == 0 {
                line(c, cy - 9.0, tr("Nothing to clean"), p.t3);
                continue;
            }
            let picked: Vec<u64> = s.items.iter().filter(|x| x.selected).map(|x| x.size).collect();
            let size = match s.kind {
                Kind::EmptyFolders => crate::i18n::folders(s.count),
                k if k.review() && !picked.is_empty() => human(picked.iter().sum()),
                _ => human(s.size),
            };
            c.text(&size, rect(right - RIGHT, cy - 20.0, RIGHT, 22.0), Font::Title, if usable { p.t1 } else { p.t2 }, Align::Right);
            match &s.blocked {
                Some(b) => line(c, cy + 2.0, &blocked_text(b), parts::readable(p.warn, p.skin.card.over(p.bg))),
                None if s.kind.review() => line(c, cy + 2.0, &filled("{a} of {b} ticked", &[&count(picked.len() as u64), &count(s.count)]), p.t3),
                None => line(c, cy + 2.0, &crate::i18n::items(s.count), p.t3),
            }
        }
        if admin {
            c.hline(x + 18.0, ry, w - 36.0, p.line);
            c.icon(&ic::SHIELD, rect(x + 54.0, ry + 17.0, 18.0, 18.0), p.warn);
            let bx = self.button_left_of(c, x + w - 18.0, ry, 52.0, &Btn::new(tr("Restart as administrator")), self.cleaning, Hit::Elevate);
            c.text(tr("Some of Windows' own files need administrator rights."), rect(tx, ry, bx - tx - 12.0, 52.0), Font::Body, p.t2, Align::Left);
        }
        card.bottom()
    }

    fn paint_review(&mut self, c: &mut Canvas, page: Rect, i: usize) {
        let p = self.pal.clone();
        let s = self.sugg[i].clone();
        let x = page.x + PAGE_PAD;
        let w = (page.w - 2.0 * PAGE_PAD).min(1100.0);
        let bx = self.button_left_of(c, x + w, TITLE_H, 32.0, &Btn::new(tr("Done")).primary(), false, Hit::ReviewDone);
        let picked: Vec<&crate::clean::Item> = s.items.iter().filter(|x| x.selected).collect();
        let sub = filled("{a} of {b} ticked, {size}", &[&count(picked.len() as u64), &count(s.count), &human(picked.iter().map(|x| x.size).sum())]);
        let y = c.page_title(x, TITLE_H, bx - x - 16.0, tr(s.kind.title()), &sub);
        let mut buttons = vec![(tr("Tick all"), Hit::ReviewAll(true)), (tr("Untick all"), Hit::ReviewAll(false))];
        if s.kind == Kind::Duplicates {
            buttons.insert(0, (tr("Tick all copies but the oldest"), Hit::KeepOldest));
        }
        let mut lx = x;
        for (label, hit) in buttons {
            let b = Btn::new(label);
            let bw = c.btn_w(&b);
            self.button(c, rect(lx, y, bw, parts::BTN_H), &b, s.items.is_empty(), hit);
            lx += bw + 8.0;
        }
        let top = y + parts::BTN_H + 12.0;
        let list = rect(x, top, w, page.bottom() - top - 20.0);
        c.card(list);
        let rows = list.inset(6.0);
        self.review_rect = rows;
        if s.items.is_empty() {
            self.empty_state(c, rows, icon_of(s.kind), tr("Nothing here."), tr(s.kind.explain()), None);
            return;
        }
        let content = s.items.len() as f32 * REVIEW_ROW;
        self.review_scroll = self.review_scroll.min((content - rows.h).max(0.0));
        self.review_cur = self.review_cur.min(s.items.len() - 1);
        let first = (self.review_scroll / REVIEW_ROW).floor() as usize;
        let now = crate::clean::now_filetime();
        // (Tab stops at the current row, or at the first one in sight)
        let last = first + (rows.h / REVIEW_ROW) as usize;
        let stop = if (first..=last).contains(&self.review_cur) { self.review_cur } else { first };
        self.sight = Some(rows);
        c.clip(rows);
        for (k, it) in s.items.iter().enumerate().skip(first) {
            let ry = rows.y + k as f32 * REVIEW_ROW - self.review_scroll;
            if ry > rows.bottom() {
                break;
            }
            let row = rect(rows.x, ry + 1.0, rows.w - 8.0, REVIEW_ROW - 2.0);
            let hit = Hit::ReviewRow(k);
            let name = it.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            // the copies of one file: a tint on every other group, a line between them
            if s.kind == Kind::Duplicates && it.group % 2 == 1 {
                c.fill_round(row, parts::ROW_R, p.hover.fade(0.5));
            }
            if s.kind == Kind::Duplicates && k > 0 && s.items[k - 1].group != it.group {
                c.hline(row.x + 12.0, row.y - 1.0, row.w - 24.0, p.line);
            }
            c.list_row(row, &name, self.st(&hit).on(it.selected), k == stop, &hit);
            self.hit(row, hit);
            // (the row itself is pressed: its tick is only drawn)
            let q = rect(row.x + 12.0, row.y, 20.0, row.h).centered(20.0, 20.0);
            if it.selected {
                c.fill_round(q, 6.0, p.accent);
                c.icon_stroke(&icons::CHECK, q.centered(14.0, 14.0), parts::ink_on(p.accent), 2.4);
            } else {
                c.stroke_round(q, 6.0, p.t3.fade(0.6), 1.5);
            }
            c.icon(if it.dir { &icons::FOLDER } else { &icons::FILE }, rect(row.x + 44.0, row.y + (row.h - 16.0) / 2.0, 16.0, 16.0), p.t2);
            let folder = it.path.parent().map(|d| d.to_string_lossy().to_string()).unwrap_or_default();
            let tw = row.w - 72.0 - 220.0;
            c.text(&name, rect(row.x + 72.0, row.y + 3.0, tw, 20.0), Font::Body, p.t1, Align::Left);
            c.text(&folder, rect(row.x + 72.0, row.y + 22.0, tw, 18.0), Font::Small, p.t3, Align::Left);
            c.text(&ago(it.mtime, now), rect(row.right() - 216.0, row.y, 116.0, row.h), Font::Small, p.t3, Align::Right);
            let size = if it.dir && it.size == 0 { tr("empty").to_string() } else { human(it.size) };
            c.text(&size, rect(row.right() - 100.0, row.y, 88.0, row.h), Font::BodyBold, p.t1, Align::Right);
        }
        c.unclip();
        self.sight = None;
        self.bar(c, rows, content, self.review_scroll, Bar::Review);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clean::{Browser, Suggestion};

    fn s(kind: Kind, count: u64, blocked: Option<Blocked>) -> Suggestion {
        Suggestion { kind, items: vec![], size: count * 10, count, blocked, selected: false }
    }

    #[test]
    fn every_suggestion_is_in_one_group_and_the_safe_ones_can_be_ticked_together() {
        let list = [
            s(Kind::Temp, 3, None),
            s(Kind::RecycleBin, 0, None),
            s(Kind::Browser(Browser::Edge), 2, Some(Blocked::Close("Edge"))),
            s(Kind::SystemTemp, 1, Some(Blocked::Admin)),
            s(Kind::OldDownloads, 4, None),
            s(Kind::Large, 0, Some(Blocked::NeedScan)),
            s(Kind::Duplicates, 0, None),
            s(Kind::EmptyFolders, 0, None),
            s(Kind::Thumbnails, 5, None),
        ];
        assert_eq!(groups(&list), (vec![0, 2, 3, 8], vec![4, 5, 6], vec![1, 7]));
        assert_eq!(safe_rows(&list), [0, 8]);
        // a bin that holds something is never ticked with the others: it is emptied for good
        let bin = [s(Kind::RecycleBin, 9, None), s(Kind::Temp, 1, None)];
        assert_eq!((groups(&bin), safe_rows(&bin)), ((vec![1], vec![0], vec![]), vec![1]));
    }
}
