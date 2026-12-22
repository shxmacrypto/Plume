//! The Performance page: one card per part of the PC (processor, memory, disk, network, graphics) with a live graph
//! of the last minute, and the time since Windows started.

use super::{App, HIST, draw, draw::ic};
use crate::{
    i18n::{fill, tr},
    model,
};
use plume_ui::{Align, Canvas, Color, Font, Rect, icons::Icon, parts::PAGE_PAD, rect};
use std::collections::VecDeque;

struct Card<'a> {
    icon: &'a Icon,
    title: String,
    value: String,
    sub: String,
    color: Color,
    lines: Vec<(&'a VecDeque<f32>, Color)>,
    max: f32,
    stats: Vec<(String, String)>,
}

impl App {
    pub fn paint_perf(&mut self, c: &mut Canvas, page: Rect) {
        let p = self.pal.clone();
        let s = self.sys.clone();
        let sub = fill(
            tr("Windows has been running for {}  ·  {} processes  ·  {} threads"),
            &[&model::uptime(s.uptime_s), &s.procs.to_string(), &group_digits(s.threads as u64)],
        );
        let top = self.page_title(c, page, tr("Performance"), &sub);
        let area = rect(page.x, top, page.w, page.h - top);
        self.view_h = area.h;
        let scroll = self.scroll();
        let net_max = self.hist.net_in.iter().chain(self.hist.net_out.iter()).copied().fold(125_000.0f32, f32::max) * 1.15;
        let h = &self.hist;
        let mut cards = vec![
            Card {
                icon: &ic::CHIP,
                title: tr("Processor").into(),
                value: model::percent(s.cpu),
                sub: s.cpu_name.clone(),
                color: p.accent,
                lines: vec![(&h.cpu, p.accent)],
                max: 100.0,
                stats: vec![
                    (tr("Logical processors").into(), s.ncpu.to_string()),
                    (tr("Handles").into(), group_digits(s.handles as u64)),
                    (tr("Up time").into(), model::uptime(s.uptime_s)),
                ],
            },
            Card {
                icon: &ic::MEMORY,
                title: tr("Memory").into(),
                value: model::percent(s.mem_pct()),
                sub: fill(tr("{} of {} in use"), &[&model::size(s.mem_used), &model::size(s.mem_total)]),
                color: p.teal,
                lines: vec![(&h.mem, p.teal)],
                max: 100.0,
                stats: vec![
                    (tr("Available").into(), model::size(s.mem_total.saturating_sub(s.mem_used))),
                    (tr("Committed").into(), format!("{} / {}", model::size(s.commit), model::size(s.commit_limit))),
                    (tr("Cached").into(), model::size(s.cached)),
                ],
            },
            Card {
                icon: &ic::NET,
                title: tr("Network").into(),
                value: model::bits(s.net_in + s.net_out),
                sub: tr("All connected adapters").into(),
                color: p.orange,
                lines: vec![(&h.net_in, p.orange), (&h.net_out, p.blue)],
                max: net_max,
                stats: vec![(tr("Receive").into(), model::bits(s.net_in)), (tr("Send").into(), model::bits(s.net_out))],
            },
            Card {
                icon: &ic::GPU,
                title: tr("Graphics").into(),
                value: if s.has_gpu { model::percent(s.gpu) } else { "—".into() },
                sub: if s.gpu_name.is_empty() { tr("Graphics card").into() } else { s.gpu_name.clone() },
                color: p.red,
                lines: vec![(&h.gpu, p.red)],
                max: 100.0,
                stats: if s.gpu_mem > 0 { vec![(tr("Dedicated memory").into(), model::size(s.gpu_mem))] } else { vec![] },
            },
        ];
        // a card per disk, after the memory
        let none = VecDeque::new();
        let many = s.disks.len() > 1;
        for (i, d) in s.disks.iter().enumerate() {
            let mut stats = vec![(tr("Read").to_string(), model::rate(d.read)), (tr("Write").to_string(), model::rate(d.write))];
            if d.total > 0 {
                stats.push((tr("Free space").into(), fill(tr("{} of {}"), &[&model::size(d.free), &model::size(d.total)])));
            }
            let card = Card {
                icon: &ic::DISK,
                title: if many { format!("{} {}", tr("Disk"), d.name) } else { tr("Disk").into() },
                value: model::percent(d.active),
                sub: if many { tr("Share of the time this disk is busy") } else { tr("Share of the time the disks are busy") }.into(),
                color: p.green,
                lines: vec![(h.disks.get(&d.name).unwrap_or(&none), p.green)],
                max: 100.0,
                stats,
            };
            cards.insert(2 + i, card);
        }
        let span = span(self.hist_ms);
        // two cards per row when there is room
        let x0 = page.x + PAGE_PAD;
        let w = page.w - 2.0 * PAGE_PAD;
        let gap = 14.0;
        let colw = if w > 760.0 { (w - gap) / 2.0 } else { w };
        let per_row = if colw < w { 2 } else { 1 };
        let card_h = 240.0;
        c.clip(area);
        let mut y = area.y - scroll;
        for (i, card) in cards.iter().enumerate() {
            let col = i % per_row;
            if i > 0 && col == 0 {
                y += card_h + gap;
            }
            let r = rect(x0 + col as f32 * (colw + gap), y, colw, card_h);
            if r.bottom() >= area.y && r.y <= area.bottom() {
                paint_card(c, &p, r, card, span);
            }
        }
        c.unclip();
        self.content_h = y + card_h + 24.0 + scroll - area.y;
        self.scrollbar(c, area);
    }
}

/// How long the graphs go back, for points `ms` apart.
fn span(ms: u32) -> &'static str {
    tr(match ms {
        ..=500 => "30 seconds",
        501..=1000 => "60 seconds",
        _ => "2 minutes",
    })
}

fn paint_card(c: &mut Canvas, p: &super::Pal, r: Rect, k: &Card, span: &str) {
    c.fill_round(r, 18.0, p.card);
    c.stroke_round(r, 18.0, p.line, 1.0);
    let pad = 20.0;
    let ir = rect(r.x + pad, r.y + pad, 32.0, 32.0);
    c.fill_round(ir, 10.0, k.color.fade(0.16));
    c.icon(k.icon, ir.centered(18.0, 18.0), k.color);
    c.text(&k.title, rect(ir.right() + 12.0, r.y + 16.0, r.w - 200.0, 22.0), Font::Title, p.t1, Align::Left);
    c.text(&k.sub, rect(ir.right() + 12.0, r.y + 38.0, r.w - 196.0, 18.0), Font::Small, p.t3, Align::Left);
    draw::text(c, &k.value, rect(r.right() - 172.0, r.y + 16.0, 172.0 - pad, 36.0), 22.0, 700, p.t1, Align::Right);
    // the graph, on a faint grid
    let g = rect(r.x + pad, r.y + 68.0, r.w - 2.0 * pad, 100.0);
    c.fill_round(g.inset(-1.0), 10.0, p.hover);
    for k in 1..4 {
        c.hline(g.x, g.y + g.h * k as f32 / 4.0, g.w, p.line);
    }
    for k in 1..6 {
        c.vline(g.x + g.w * k as f32 / 6.0, g.y, g.h, p.line.fade(0.6));
    }
    for (vals, col) in &k.lines {
        draw::graph(c, g, vals, HIST, k.max, *col, k.lines.len() == 1);
    }
    c.text(span, rect(g.x, g.bottom() + 4.0, 120.0, 18.0), Font::Small, p.t3, Align::Left);
    c.text("0", rect(g.right() - 40.0, g.bottom() + 4.0, 40.0, 18.0), Font::Small, p.t3, Align::Right);
    // the numbers below
    let (n, whole) = (k.stats.len().max(1) as f32, r.w - 2.0 * pad);
    let mut widths = vec![whole / n; k.stats.len()];
    // equal columns, unless a word is too long for its own (German, French…): then each gets what it needs
    let need: Vec<f32> = k.stats.iter().map(|(l, v)| (c.text_width(l, Font::Small) + 20.0).max(c.text_width(v, Font::BodyBold) + 8.0)).collect();
    let spare = whole - need.iter().sum::<f32>();
    if k.lines.len() == 1 && spare >= 0.0 && need.iter().any(|w| *w > whole / n) {
        widths = need.iter().map(|w| w + spare / n).collect();
    }
    let mut left = r.x + pad;
    for (i, (label, value)) in k.stats.iter().enumerate() {
        let (sx, sw) = (left, widths[i]);
        left += sw;
        let dot = k.lines.len() > 1 && i < k.lines.len();
        let lx = if dot {
            c.fill_round(rect(sx, r.bottom() - 46.0, 8.0, 8.0), 4.0, k.lines[i].1);
            sx + 14.0
        } else {
            sx
        };
        c.text(label, rect(lx, r.bottom() - 52.0, sw - 18.0, 18.0), Font::Small, p.t3, Align::Left);
        c.text(value, rect(sx, r.bottom() - 34.0, sw - 6.0, 20.0), Font::BodyBold, p.t1, Align::Left);
    }
}

/// 123456 → "123,456" (French: "123 456", German: "123.456").
pub fn group_digits(n: u64) -> String {
    let s = n.to_string();
    let sep = crate::i18n::thousands();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    /// Sixty points: half a minute, a minute or two, by the speed chosen in the settings.
    #[test]
    fn the_graphs_say_how_far_back_they_go() {
        let _lang = crate::i18n::test_lang();
        for (ms, s) in [(500, 30), (1000, 60), (2000, 120)] {
            assert_eq!(super::HIST as u32 * ms / 1000, s);
        }
        assert_eq!([500, 1000, 2000].map(super::span), ["30 seconds", "60 seconds", "2 minutes"]);
    }

    #[test]
    fn digits() {
        let _lang = crate::i18n::test_lang();
        assert_eq!(super::group_digits(1234567), "1,234,567");
        assert_eq!(super::group_digits(12), "12");
    }

    /// Thousands as each language groups them ("1,234,567" reads as one point two in German).
    #[test]
    fn digits_in_every_language() {
        let _lang = crate::i18n::test_lang();
        let mut wrong = Vec::new();
        for (lang, want) in [
            ("en", "1,234,567"),
            ("fr", "1\u{202f}234\u{202f}567"),
            ("de", "1.234.567"),
            ("es", "1.234.567"),
            ("it", "1.234.567"),
            ("pt", "1.234.567"),
            ("nl", "1.234.567"),
            ("pl", "1\u{a0}234\u{a0}567"),
            ("tr", "1.234.567"),
            ("ja", "1,234,567"),
            ("zh", "1,234,567"),
        ] {
            crate::i18n::set(lang);
            let got = super::group_digits(1234567);
            if got != want {
                wrong.push(format!("{lang}: {got}"));
            }
        }
        crate::i18n::set("en");
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
