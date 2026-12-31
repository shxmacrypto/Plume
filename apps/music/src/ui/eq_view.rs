//! The equalizer in the settings: its switch, the headroom switch, the presets, and a panel with the real curve of
//! the ten bands (the one heard), a slider per band and the preamp.

use super::{
    App, Hit, draw,
    settings_view::{Ctl, SetRow},
};
use crate::{
    eq::{self, FREQS, PRESETS, RANGE},
    i18n::{fill, tr},
};
use plume_ui::{Align, Btn, Canvas, Color, Font, Tone, parts::BTN_SMALL_H, rect};
use windows::Win32::Graphics::Direct2D::{
    Common::{D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN},
    ID2D1PathGeometry,
};
use windows_numerics::Vector2;

/// Height of the sliders in the panel.
const BH: f32 = 168.0;
const RATE: f32 = 48_000.0;

/// A line through points (closed down to `floor` to be filled).
fn path(c: &Canvas, pts: &[(f32, f32)], floor: Option<f32>) -> Option<ID2D1PathGeometry> {
    if pts.len() < 2 {
        return None;
    }
    let v = |x: f32, y: f32| Vector2 { X: x, Y: y };
    unsafe {
        let g = c.gfx.d2d.CreatePathGeometry().ok()?;
        let s = g.Open().ok()?;
        s.BeginFigure(v(pts[0].0, pts[0].1), if floor.is_some() { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
        let rest: Vec<Vector2> = pts[1..].iter().map(|p| v(p.0, p.1)).collect();
        s.AddLines(&rest);
        if let Some(y) = floor {
            s.AddLine(v(pts[pts.len() - 1].0, y));
            s.AddLine(v(pts[0].0, y));
        }
        s.EndFigure(if floor.is_some() { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
        s.Close().ok()?;
        Some(g)
    }
}

impl App {
    pub fn paint_eq(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let p = self.pal.clone();
        let rows = vec![
            SetRow::new(tr("Equalizer"), "", Ctl::Toggle(Hit::Toggle("eq_on"), self.set.eq_on)),
            SetRow::new(
                tr("Prevent clipping"),
                tr("Lowers the volume by as much as the curve rises: no distortion."),
                Ctl::Toggle(Hit::Toggle("eq_auto"), self.set.eq_auto),
            ),
        ];
        let mut y = self.set_card(c, x, y, w, rows) + 14.0;

        // presets, then "Reset"
        let mut px = x;
        for i in 0..=PRESETS.len() {
            let (label, hit, active) = match PRESETS.get(i) {
                Some(p) => (tr(p.0), Hit::Preset(i), self.set.preset == p.0),
                None => (tr("Reset"), Hit::Action("eq_reset"), false),
            };
            let b = Btn::new(label);
            let tw = c.btn_w(&b) - 6.0;
            if px + tw > x + w {
                px = x;
                y += BTN_SMALL_H + 6.0;
            }
            // (the last one is an action, not a sound: quieter)
            let b = match (active, i == PRESETS.len()) {
                (true, _) => b.primary(),
                (_, true) => b.tone(Tone::Ghost),
                _ => b,
            };
            self.button(c, rect(px, y, tw, BTN_SMALL_H), &b, hit);
            px += tw + 6.0;
        }
        y += BTN_SMALL_H + 14.0;

        // the panel: scale, curve, sliders, preamp
        let card = rect(x, y, w, BH + 92.0);
        self.panel_card(c, card);
        let top = y + 40.0;
        let ydb = |db: f32| top + (RANGE - db.clamp(-RANGE, RANGE)) / (2.0 * RANGE) * BH;
        let pre_w = 86.0;
        let x0 = x + 46.0;
        let x1 = x + w - pre_w - 14.0;
        let col = (x1 - x0) / 10.0;
        // the bands are an octave apart: the frequency axis is even across the columns
        let fx = |f: f32| x0 + ((f / 31.25).log2() + 0.5) * col;
        for db in [12.0, 6.0, 0.0, -6.0, -12.0] {
            let yy = ydb(db);
            c.hline(x0, yy, x1 - x0, if db == 0.0 { p.t1.fade(0.22) } else { p.t1.fade(0.07) });
            let label = if db > 0.0 { format!("+{db:.0}") } else { format!("{db:.0}") };
            c.text(&label, rect(x + 8.0, yy - 9.0, 32.0, 18.0), Font::Small, p.t3, Align::Right);
        }
        let ink = if self.set.eq_on { p.accent } else { p.t3 };
        // the real curve of the bands (fitted: it passes through the sliders)
        let fitted = eq::fit(&self.set.eq, RATE);
        let (flo, fhi) = (31.25 * 2f32.powf(-0.5), 31.25 * 2f32.powf(9.5));
        let pts: Vec<(f32, f32)> = (0..=140)
            .map(|i| flo * (fhi / flo).powf(i as f32 / 140.0))
            .map(|f| (fx(f).clamp(x0, x1.max(x0)), ydb(eq::response(&fitted, f.min(RATE * 0.48), RATE))))
            .collect();
        let rt = c.target();
        unsafe {
            if let Some(g) = path(c, &pts, Some(ydb(0.0)))
                && let Ok(b) = rt.CreateSolidColorBrush(&draw::col(ink.fade(0.16)), None)
            {
                rt.FillGeometry(&g, &b, None);
            }
            if let Some(g) = path(c, &pts, None)
                && let Ok(b) = rt.CreateSolidColorBrush(&draw::col(ink.fade(0.9)), None)
            {
                rt.DrawGeometry(&g, &b, 2.0, None);
            }
        }
        // a slider per band, and the preamp on the right
        let dragging = |i: usize| matches!(self.drag, Some(super::Drag::EqBand(j)) if j == i);
        #[allow(clippy::needless_range_loop)] // 10 bands and the preamp, side by side
        for i in 0..11 {
            let (cx, db, label) = if i < 10 {
                let f = FREQS[i];
                (fx(f), self.set.eq[i], if f >= 1000.0 { format!("{}k", f / 1000.0) } else { format!("{f}") })
            } else {
                (x1 + 14.0 + pre_w / 2.0, self.set.preamp, tr("Preamp").to_string())
            };
            if i == 10 {
                c.vline(x1 + 8.0, top - 16.0, BH + 32.0, p.line);
                c.fill_round(rect(cx - 2.0, top, 4.0, BH), 2.0, p.t1.fade(0.12));
                let z = ydb(0.0);
                let ky = ydb(db);
                let (t0, h) = if ky < z { (ky, z - ky) } else { (z, ky - z) };
                c.fill_round(rect(cx - 2.0, t0, 4.0, h.max(1.0)), 2.0, ink);
            }
            let hit = Hit::EqBand(i);
            let hot = self.hovered(&hit) || dragging(i);
            let ky = ydb(db);
            let rad = if hot { 9.0 } else { 7.0 };
            c.fill_round(rect(cx - rad - 2.0, ky - rad - 2.0, (rad + 2.0) * 2.0, (rad + 2.0) * 2.0), rad + 2.0, ink.fade(if hot { 0.35 } else { 0.2 }));
            c.fill_round(rect(cx - rad, ky - rad, rad * 2.0, rad * 2.0), rad, if self.set.eq_on { Color::hex(0xffffff) } else { p.t2.over(p.bg) });
            // the whole column is the slider (its height is the scale)
            let bar = rect(cx - col.min(pre_w) / 2.0, top, col.min(pre_w), BH);
            let value = if db == 0.0 { "0".to_string() } else { format!("{db:+.1}").replace(".0", "") };
            let name = if i < 10 { format!("{label} Hz").replace("k Hz", " kHz") } else { label.clone() };
            c.note_slider(bar, &name, &format!("{value} dB"), (db + RANGE) / (2.0 * RANGE), self.st(&hit), &hit);
            self.hits.add(bar, hit);
            c.text(
                &value,
                rect(cx - 30.0, y + 10.0, 60.0, 18.0),
                if hot { Font::SmallBold } else { Font::Small },
                if hot { p.t1 } else { p.t2 },
                Align::Center,
            );
            // ("Preamp" is a long word in some languages, and has the room)
            let half = if i < 10 { 34.0 } else { pre_w / 2.0 };
            c.text(&label, rect(cx - half, top + BH + 14.0, half * 2.0, 18.0), Font::Small, p.t3, Align::Center);
        }
        y += card.h + 10.0;
        // how much the automatic headroom lowers it
        let lowered = -eq::applied_preamp(&self.set.eq_cmd(), &fitted, RATE) + if self.set.eq_auto { self.set.preamp } else { 0.0 };
        if self.set.eq_on && self.set.eq_auto && lowered > 0.05 {
            let n = format!("{lowered:.1}");
            c.text(&fill(tr("Lowered by {n} dB so it never clips."), &[&n]), rect(x + 4.0, y, w, 20.0), Font::Small, p.t3, Align::Left);
            y += 24.0;
        }
        y
    }

    /// A band (or the preamp, 10) dragged to `v` (0 bottom, 1 top): half-decibel steps.
    pub fn set_band(&mut self, i: usize, v: f32) {
        let db = ((v.clamp(0.0, 1.0) * 2.0 * RANGE - RANGE) * 2.0).round() / 2.0;
        if i == 10 {
            self.set.preamp = db;
        } else if i < 10 {
            self.set.eq[i] = db;
        }
        self.set.preset = PRESETS.iter().find(|p| p.1 == self.set.eq && self.set.preamp == 0.0).map(|p| p.0).unwrap_or("Custom").into();
        self.set.eq_on = true;
        self.engine.send(crate::audio::Cmd::Eq(self.set.eq_cmd()));
    }
}
