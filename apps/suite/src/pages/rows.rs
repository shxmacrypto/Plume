//! The cards of rows of the pages: a label (and under it a smaller line, which wraps) on the left, a control on the
//! right, a line between two rows. The control goes under the words when they would be squeezed.

use crate::ui::Hub;
use plume_ui::{Align, Canvas, Color, Font, Rect, rect};

/// The margin inside a card, and the least height of a row.
pub const PAD: f32 = 18.0;
const ROW_H: f32 = 56.0;
/// The place of an app's logo at the start of a row.
const LOGO: f32 = 32.0;
/// The space between two groups of a page.
pub const GROUP: f32 = 24.0;

#[derive(Clone, Default)]
pub struct Row<'a> {
    pub label: &'a str,
    pub sub: &'a str,
    /// The colour of the smaller line (None: the quiet one).
    pub ink: Option<Color>,
    /// The width of the control on the right (0: none).
    pub keep: f32,
    /// An app's logo before the words.
    pub logo: Option<usize>,
    /// A one-line row, lower.
    pub low: bool,
}

/// How a row is laid out in a card `w` wide: its height, the width of its words, the control under them.
fn layout(c: &mut Canvas, r: &Row, w: f32) -> (f32, f32, bool) {
    let left = if r.logo.is_some() { LOGO + 14.0 } else { 0.0 };
    let full = w - 2.0 * PAD - left;
    let beside = full - r.keep - if r.keep > 0.0 { 16.0 } else { 0.0 };
    // (a switch or a small button always stays on the right)
    let under = r.keep > 110.0 && beside < 190.0;
    let words = if under { full } else { beside }.max(60.0);
    let sub = if r.sub.is_empty() { 0.0 } else { 2.0 + c.text_height(r.sub, words, Font::Small) };
    let h = (12.0 + 20.0 + sub + 12.0).max(if r.low { 42.0 } else { ROW_H }) + if under { 42.0 } else { 0.0 };
    (h, words, under)
}

/// A card of these rows; returns, for each, where its control goes, and the bottom of the card. `rect`s of the rows
/// come second, for the rows that are pressed whole.
pub fn card(hub: &mut Hub, c: &mut Canvas, x: f32, y: f32, w: f32, rows: &[Row]) -> (Vec<(Rect, Rect)>, f32) {
    let t = hub.theme.clone();
    let all: Vec<(f32, f32, bool)> = rows.iter().map(|r| layout(c, r, w)).collect();
    let h: f32 = all.iter().map(|l| l.0).sum();
    c.card(rect(x, y, w, h));
    let mut out = Vec::with_capacity(rows.len());
    let mut ry = y;
    for (k, (r, (h, words, under))) in rows.iter().zip(all).enumerate() {
        let left = if r.logo.is_some() { LOGO + 14.0 } else { 0.0 };
        if k > 0 {
            c.hline(x + PAD + left, ry, w - 2.0 * PAD - left, t.sep);
        }
        let top_h = h - if under { 42.0 } else { 0.0 };
        if let Some(k) = r.logo {
            let side = if r.low { 24.0 } else { LOGO };
            hub.logo(c, k, rect(x + PAD + (LOGO - side) / 2.0, ry + (top_h - side) / 2.0, side, side));
        }
        let tx = x + PAD + left;
        let sub = if r.sub.is_empty() { 0.0 } else { c.text_height(r.sub, words, Font::Small) };
        let used = 20.0 + if sub > 0.0 { 2.0 + sub } else { 0.0 };
        let ty = ry + (top_h - used) / 2.0;
        c.text(r.label, rect(tx, ty, words, 20.0), Font::Body, t.t1, Align::Left);
        if sub > 0.0 {
            c.text_block(r.sub, rect(tx, ty + 22.0, words, sub), Font::Small, r.ink.unwrap_or(t.t3));
        }
        let control = if under { rect(tx, ry + top_h - 6.0, r.keep.min(words), 32.0) } else { rect(x + w - PAD - r.keep, ry, r.keep, h) };
        out.push((control, rect(x, ry, w, h)));
        ry += h;
    }
    (out, ry)
}

/// The title of a group and the sentence that explains it (if any). Returns where its card goes.
pub fn group(hub: &Hub, c: &mut Canvas, x: f32, y: f32, w: f32, title: &str, words: &str) -> f32 {
    let y = c.group_title(x, y, w, title);
    if words.is_empty() {
        return y;
    }
    let h = c.text_height(words, w, Font::Small);
    c.text_block(words, rect(x, y - 5.0, w, h), Font::Small, hub.theme.t3);
    y + h + 5.0
}
