//! "All tabs" in the find bar: the matches of every open tab, listed under the text (tab, line, the words around). F3
//! goes on from one tab to the next; "Replace all" replaces in all of them, one undo step in each.

use super::{App, Hit, paint::thousands};
use crate::{
    i18n::{fill, tr},
    layout,
    search::{self, Matcher},
    text::{Doc, Pos, Sel},
};
use plume_ui::{Align, Canvas, Cx, Font, Rect, St, parts, rect};

/// The matches listed for one tab; more are not (a file of a million commas).
const PER_TAB: usize = 100_000;
const ROW: f32 = 28.0;
const HEAD: f32 = 34.0;
/// What is shown of a line around a match, in characters: before it, and from it on.
const BEFORE: usize = 40;
const AFTER: usize = 200;

/// The matches of one tab, and the version of the text they were found in.
struct Found {
    tab: u64,
    version: u64,
    list: Vec<(Pos, Pos)>,
}

#[derive(Default)]
pub struct Results {
    /// In the order of the tabs.
    tabs: Vec<Found>,
    pub scroll: f32,
    /// The scroll bar is dragged: where it was taken, and the scroll then.
    pub drag: Option<(f32, f32)>,
    /// The list on screen.
    view: Rect,
}

impl Results {
    /// What is looked for changed: everything is found again.
    pub fn clear(&mut self) {
        self.tabs.clear();
        self.scroll = 0.0;
    }

    /// The matches as the texts are now: only the tabs that changed are read again.
    fn update<'a>(&mut self, m: &Matcher, docs: impl Iterator<Item = (u64, &'a Doc)>) {
        let mut old = std::mem::take(&mut self.tabs);
        for (tab, doc) in docs {
            let kept = old.iter().position(|f| f.tab == tab && f.version == doc.version).map(|i| old.swap_remove(i));
            self.tabs.push(kept.unwrap_or_else(|| Found { tab, version: doc.version, list: m.all(doc, PER_TAB, true) }));
        }
    }

    pub fn total(&self) -> usize {
        self.tabs.iter().map(|f| f.list.len()).sum()
    }

    /// Some matches are not listed.
    fn more(&self) -> bool {
        self.tabs.iter().any(|f| f.list.len() >= PER_TAB)
    }

    /// The `i`-th match: its tab, where it is.
    pub fn get(&self, mut i: usize) -> Option<(u64, Pos, Pos)> {
        for f in &self.tabs {
            if let Some(&(a, b)) = f.list.get(i) {
                return Some((f.tab, a, b));
            }
            i -= f.list.len();
        }
        None
    }

    /// The number of the match at `a` in the tab.
    fn index(&self, tab: u64, a: Pos) -> Option<usize> {
        let mut before = 0;
        for f in &self.tabs {
            if f.tab == tab {
                return f.list.binary_search_by(|m| m.0.cmp(&a)).ok().map(|i| before + i);
            }
            before += f.list.len();
        }
        None
    }

    fn max_scroll(&self) -> f32 {
        (self.total() as f32 * ROW - self.view.h).max(0.0)
    }

    pub fn grab(&mut self, y: f32) {
        self.drag = Some((y, self.scroll));
    }

    pub fn drag_to(&mut self, y: f32) {
        let Some((y0, s0)) = self.drag else { return };
        let content = self.total() as f32 * ROW;
        let thumb = (self.view.h * self.view.h / content.max(1.0)).max(36.0);
        self.scroll = (s0 + (y - y0) * self.max_scroll() / (self.view.h - thumb).max(1.0)).clamp(0.0, self.max_scroll());
    }
}

/// A line around its match `a..b` (bytes), for a row of the list: the words before, the match, the words after.
fn around(line: &str, a: usize, b: usize) -> (String, String, String) {
    let shown = |s: &str| s.chars().map(|c| if c == '\t' { ' ' } else { layout::shown(c) }).collect::<String>();
    let from = line[..a].char_indices().rev().nth(BEFORE - 1).map_or(0, |(i, _)| i);
    let before = shown(&line[from..a]);
    let hit: String = line[a..b].chars().take(AFTER).collect();
    let after: String = line[b..].chars().take(AFTER).collect();
    (if from == 0 { before.trim_start().to_string() } else { format!("…{before}") }, shown(&hit), shown(&after))
}

impl App {
    /// The matches in every tab, as the texts are now. False: nothing to look for.
    pub fn update_results(&mut self) -> bool {
        let App { find, tabs, .. } = self;
        let Some(Ok(m)) = &find.matcher else { return false };
        find.results.update(m, tabs.iter().map(|t| (t.id, &t.ed.doc)));
        true
    }

    /// The next (or previous) match in every tab: in this one, else in the next one that has some, then around.
    pub fn step_all(&mut self, back: bool, cx: &mut Cx) -> bool {
        let Some(Ok(m)) = self.find.matcher.take() else {
            cx.repaint();
            return false;
        };
        let n = self.tabs.len();
        let mut found = None;
        for k in 0..=n {
            let i = if back { (self.active + n - k % n) % n } else { (self.active + k) % n };
            let d = &self.tabs[i].ed.doc;
            // (0: from the selection on; the last one: this tab again, from its other end)
            let hit = match (back, k) {
                (false, 0) => m.next(d, d.sel.end(), false),
                (false, _) => m.next(d, Pos::default(), false),
                (true, 0) => m.prev(d, d.sel.start(), false),
                (true, _) => m.all(d, usize::MAX, true).pop(),
            };
            if let Some((a, b)) = hit {
                found = Some((i, a, b));
                break;
            }
        }
        self.find.matcher = Some(Ok(m));
        match found {
            Some((i, a, b)) => self.show_match(i, a, b, cx),
            None => self.say(fill(tr("\"{q}\" not found"), &[&self.find.q.text]), cx),
        }
        cx.repaint();
        found.is_some()
    }

    fn show_match(&mut self, i: usize, a: Pos, b: Pos, cx: &mut Cx) {
        if self.active != i {
            self.active = i;
            // (typing in the field goes on from here)
            (self.find.origin_tab, self.find.origin) = (self.tab().id, a);
        }
        let ed = self.ed();
        ed.doc.sel = Sel { anchor: ed.doc.clamp(a), caret: ed.doc.clamp(b) };
        ed.doc.seal();
        ed.ensure_visible();
        if self.update_results() {
            let id = self.tab().id;
            let r = &mut self.find.results;
            if let Some(n) = r.index(id, a)
                && r.view.h >= ROW
            {
                let y = n as f32 * ROW;
                r.scroll = r.scroll.clamp((y + ROW - r.view.h).min(y), y);
            }
        }
        self.touch(cx);
    }

    /// A row of the list chosen: its tab, its match selected, ready to type there.
    pub fn go_to_result(&mut self, i: usize, cx: &mut Cx) {
        let Some((tab, a, b)) = self.find.results.get(i) else { return };
        if let Some(t) = self.tabs.iter().position(|t| t.id == tab) {
            self.show_match(t, a, b, cx);
            self.field_focus = false;
            self.field_shown = None;
        }
    }

    /// "Replace all" in every tab, one undo step in each.
    pub fn replace_in_all(&mut self, cx: &mut Cx) {
        let Some(Ok(m)) = self.find.matcher.take() else { return };
        let with = self.find.with.clone();
        let (mut n, mut tabs) = (0, 0);
        for t in &mut self.tabs {
            let k = search::replace_all(&mut t.ed.doc, &m, &with);
            t.ed.ensure_visible();
            n += k;
            tabs += (k > 0) as usize;
        }
        self.find.matcher = Some(Ok(m));
        self.say(fill(tr("Replacements: {n}. Tabs: {t}"), &[&n.to_string(), &tabs.to_string()]), cx);
        self.touch(cx);
    }

    /// "3 of 12" for every tab together, and whether there are more than are listed.
    pub fn count_all(&mut self) -> Option<(usize, usize, bool)> {
        if !self.update_results() {
            return None;
        }
        let (t, r) = (self.tab(), &self.find.results);
        let s = t.ed.doc.sel;
        let at = if s.is_empty() { None } else { r.index(t.id, s.start()) };
        Some((r.total(), at.map_or(0, |i| i + 1), r.more()))
    }

    /// How high the list is over the bottom of a text area `h` high.
    pub fn results_h(&self, h: f32) -> f32 {
        if !self.find.open || !self.find.all || self.find.q.text.is_empty() { 0.0 } else { (h * 0.42).clamp(0.0, HEAD + 8.0 * ROW + 8.0).floor() }
    }

    pub fn paint_results(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.theme();
        c.fill(r, t.bg);
        c.hline(0.0, r.y, r.w, t.sep);
        self.hits.add(r, Hit::Results);
        let (total, at, more) = self.count_all().unwrap_or_default();
        let tabs = self.find.results.tabs.iter().filter(|f| !f.list.is_empty()).count();
        let head = if total == 0 {
            tr("No results in the open tabs").to_string()
        } else {
            let n = format!("{}{}", thousands(total), if more { "+" } else { "" });
            fill(tr("Results: {n}. Tabs: {t}"), &[&n, &tabs.to_string()])
        };
        c.text(&head, rect(16.0, r.y, r.w - 32.0, HEAD), Font::SmallBold, t.t2, Align::Left);
        let view = rect(r.x, r.y + HEAD, r.w, (r.h - HEAD - 6.0).max(0.0));
        let res = &mut self.find.results;
        res.view = view;
        res.scroll = res.scroll.clamp(0.0, res.max_scroll());
        let scroll = res.scroll;
        // where the line numbers and the words start, the same on every row
        let names: Vec<(u64, String)> = self.tabs.iter().map(|t| (t.id, t.name())).collect();
        let widest = names.iter().map(|n| c.text_width(&n.1, Font::Small).ceil()).fold(0.0, f32::max).min(r.w * 0.24).min(200.0);
        let (x_line, x_words) = (28.0 + widest, 28.0 + widest + 72.0);
        c.clip(view);
        let first = (scroll / ROW) as usize;
        for i in first..total.min(first + (view.h / ROW) as usize + 2) {
            let Some((tab, a, b)) = self.find.results.get(i) else { break };
            let row = rect(8.0, view.y + i as f32 * ROW - scroll, r.w - 28.0, ROW);
            let hit = Hit::Found(i);
            let name = names.iter().find(|n| n.0 == tab).map_or("", |n| &n.1);
            let line = thousands(a.line + 1);
            let (before, word, after) = {
                let Some(t) = self.tabs.iter().find(|t| t.id == tab) else { continue };
                let l = t.ed.doc.line(a.line);
                around(l, a.col, if b.line == a.line { b.col } else { l.len() })
            };
            let st: St = self.st(&hit).on(i + 1 == at);
            c.row(row, &format!("{name}, {line}: {before}{word}{after}"), st, &hit);
            c.secret(|c| {
                c.text(name, rect(18.0, row.y, widest, ROW), Font::Small, t.t2, Align::Left);
                c.text(&line, rect(x_line, row.y, 58.0, ROW), Font::Small, t.t3, Align::Right);
                let mut x = x_words;
                let end = row.right() - 10.0;
                for (s, font, ink) in [(&before, Font::Small, t.t2), (&word, Font::SmallBold, parts::readable(t.accent, t.bg)), (&after, Font::Small, t.t2)] {
                    if x < end && !s.is_empty() {
                        c.text(s, rect(x, row.y, end - x, ROW), font, ink, Align::Left);
                        x += c.text_width(s, font);
                    }
                }
            });
            let seen = rect(row.x, row.y.max(view.y), row.w, row.bottom().min(view.bottom()) - row.y.max(view.y));
            if seen.h > 4.0 {
                self.hits.add(seen, hit);
            }
        }
        c.unclip();
        let bar = self.st(&Hit::ResultsBar);
        if let Some(b) = c.scroll_bar(view, total as f32 * ROW, scroll, bar, &Hit::ResultsBar) {
            self.hits.add(b, Hit::ResultsBar);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{search::Query, text::pos};

    #[test]
    fn matches_of_every_tab_in_order() {
        let m = Query { text: "a".into(), ..Default::default() }.compile().unwrap();
        let (mut one, two, three) = (Doc::new("a\nxa a"), Doc::new("none"), Doc::new("bab"));
        let mut r = Results::default();
        r.update(&m, [(7, &one), (8, &two), (9, &three)].into_iter());
        assert_eq!(r.total(), 4);
        assert_eq!(r.get(1), Some((7, pos(1, 1), pos(1, 2))));
        assert_eq!(r.get(3), Some((9, pos(0, 1), pos(0, 2))));
        assert_eq!(r.get(4), None);
        assert_eq!((r.index(7, pos(1, 3)), r.index(9, pos(0, 1)), r.index(9, pos(0, 0)), r.index(8, pos(0, 0))), (Some(2), Some(3), None, None));
        // a text that changed is read again, a closed tab is no longer there
        one.insert("a", crate::text::Kind::Other);
        r.update(&m, [(9, &three), (7, &one)].into_iter());
        assert_eq!((r.total(), r.get(0).map(|g| g.0)), (5, Some(9)));
    }

    #[test]
    fn the_words_around_a_match() {
        assert_eq!(around("\tlet x = 1;", 5, 6), ("let ".into(), "x".into(), " = 1;".into()));
        let long = format!("{}é{}", "é".repeat(500), "b".repeat(500));
        let (a, w, b) = around(&long, 1000, 1002);
        assert_eq!((a.chars().count(), w.as_str(), b.len()), (BEFORE + 1, "é", AFTER));
        assert!(a.starts_with('…'));
    }
}
