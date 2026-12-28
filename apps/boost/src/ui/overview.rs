//! Overview: the last minute of the processor, the memory and the graphics card as graphs, the plan and the timers as
//! they are now, the wake-up delay on demand, the numbers before and after the last batch, and the three profiles to
//! start from, with how much of each is already on. No score: only things Windows can measure.

use super::{
    App, Hit, Page,
    draw::{self, ic},
    paint::{decimal, gb, ghz, ms},
};
use crate::{
    i18n::{fill, tf, tr},
    live::Live,
    tweaks::Profile,
};
use plume_ui::{Align, Btn, Canvas, Color, Font, Rect, icons::Icon, parts::PAGE_PAD, rect};

const GAP: f32 = 12.0;
/// The graphs of the pages show the last minute (the monitor window, the last two).
pub const MINUTE: usize = 60;

pub fn profile_icon(p: Profile) -> &'static Icon {
    match p {
        Profile::Gaming => &ic::GAMEPAD,
        Profile::Balanced => &ic::GAUGE,
        Profile::Battery => &ic::BATTERY,
    }
}

/// A reading: its name, its value now, a line under it, and its last values.
pub struct Tile<'a> {
    pub name: &'a str,
    pub value: String,
    pub sub: String,
    pub hist: &'a [f32],
    /// The top of the graph (a higher value raises it).
    pub max: f32,
    pub color: Color,
}

impl App {
    /// A tile: the value over the graph of the last minute.
    pub fn tile(&mut self, c: &mut Canvas, r: Rect, t: Tile, big: Font) {
        let p = self.pal.clone();
        c.card(r);
        let q = r.inset_xy(18.0, 14.0);
        c.text(t.name, rect(q.x, q.y, q.w, 18.0), Font::Small, p.t2, Align::Left);
        let vh = big.size() * 1.4;
        c.text(&t.value, rect(q.x, q.y + 20.0, q.w, vh), big, p.t1, Align::Left);
        let mut y = q.y + 20.0 + vh;
        if !t.sub.is_empty() {
            c.text(&t.sub, rect(q.x, y + 1.0, q.w, 18.0), Font::Small, p.t3, Align::Left);
        }
        y += 28.0;
        let g = rect(q.x, y, q.w, q.bottom() - y);
        c.hline(g.x, g.bottom(), g.w, p.line);
        if t.hist.iter().any(|v| v.is_finite()) {
            draw::graph(c, g, t.hist, MINUTE, t.max, t.color);
        }
    }

    pub fn paint_overview(&mut self, c: &mut Canvas, page: Rect) {
        let p = self.pal.clone();
        let sub = tf(
            "Real numbers from this PC, read every second. Nothing changes until you press Apply.",
            "Les vrais chiffres de ce PC, lus chaque seconde. Rien ne change avant que vous n'appuyiez sur Appliquer.",
        );
        let top = self.page_title(c, page, tr("Overview"), sub);
        let area = rect(page.x, top, page.w, page.h - top);
        let mut y = self.begin_scroll(c, area);
        let x = page.x + PAGE_PAD;
        let w = (page.w - 2.0 * PAGE_PAD).min(1080.0);
        let l: Live = self.live.clone();
        let dots = || "…".to_string();

        y = self.drift_card(c, x, y, w);
        y = self.slower_card(c, x, y, w);

        // the last minute
        y = c.group_title(x, y, w, tf("The last minute", "La dernière minute"));
        let tw = (w - 2.0 * GAP) / 3.0;
        let th = 158.0;
        let clock_sub = match (l.cpu_pct, l.base_mhz) {
            (Some(pc), Some(b)) => fill(tf("load {} % · base {}", "charge {} % · base {}"), &[&format!("{pc:.0}"), &ghz(b)]),
            (None, Some(b)) => fill(tr("base {}"), &[&ghz(b)]),
            _ => tr("average of all cores").into(),
        };
        let cpu = Tile {
            name: tr("Processor clock"),
            value: l.cpu_mhz.map(ghz).unwrap_or_else(dots),
            sub: clock_sub,
            hist: &l.hist.cpu_mhz,
            max: l.base_mhz.unwrap_or(1000.0) * 1.2,
            color: p.accent,
        };
        self.tile(c, rect(x, y, tw, th), cpu, Font::Hero);
        let mem = Tile {
            name: tr("Memory in use"),
            value: if l.mem_total > 0 { gb(l.mem_used) } else { dots() },
            sub: if l.mem_total > 0 { fill(tr("of {} · {} %"), &[&gb(l.mem_total), &format!("{:.0}", l.mem_pct())]) } else { String::new() },
            hist: &l.hist.mem_pct,
            max: 100.0,
            color: p.accent,
        };
        self.tile(c, rect(x + tw + GAP, y, tw, th), mem, Font::Hero);
        let t = l.tel.unwrap_or_default();
        let gpu_sub: Vec<String> = [t.core_mhz.map(|v| format!("{v:.0} MHz")), t.temp_c.map(|v| format!("{v:.0} °C"))].into_iter().flatten().collect();
        let gpu = Tile {
            name: tf("Graphics load", "Charge graphique"),
            value: t.usage_pct.map(|v| format!("{v:.0} %")).unwrap_or("—".into()),
            sub: if gpu_sub.is_empty() { tf("not reported by the driver", "non fourni par le pilote").into() } else { gpu_sub.join(" · ") },
            hist: &l.hist.gpu_pct,
            max: 100.0,
            color: p.accent,
        };
        self.tile(c, rect(x + 2.0 * (tw + GAP), y, tw, th), gpu, Font::Hero);
        y += th + 24.0;

        // start from a profile
        y = c.group_title(x, y, w, tr("Start from a profile"));
        y = self.profile_cards(c, x, y, w, false) + 24.0;

        // how fast Windows answers
        y = c.group_title(x, y, w, tf("How fast Windows answers", "La vitesse de réponse de Windows"));
        const ROW: f32 = 60.0;
        let card = c.rows_card(x, y, w, 3, ROW);
        let value = |c: &mut Canvas, r: Rect, v: &str| c.text(v, r, Font::Title, p.t1, Align::Right);
        let label = tf("Change", "Changer");
        let bw = c.btn_w(&Btn::new(label));
        let r = c.setting(card, 0, ROW, tr("Power plan"), tr("Windows' active plan"), 260.0 + bw);
        value(c, rect(r.x, r.y, 244.0, r.h), if l.plan.is_empty() { "…" } else { &l.plan });
        self.button_left_of(c, r.right(), r.y, r.h, &Btn::new(label), false, Hit::Nav(Page::Tweaks));
        let sub = l.timer.map(|t| fill(tr("finest {} · coarsest {}"), &[&ms(t.1), &ms(t.2)])).unwrap_or_default();
        let r = c.setting(card, 1, ROW, tr("Timer resolution"), &sub, 200.0);
        value(c, r, &l.timer.map(|t| ms(t.0)).unwrap_or_else(dots));
        let label = if self.measuring { tr("Measuring…") } else { tr("Measure") };
        let b = Btn::new(label);
        let bw = c.btn_w(&b);
        let keep = bw + if self.wake.is_some() { 236.0 } else { 0.0 };
        let sub = tf(
            "How late a program that sleeps 1 ms really wakes. Lower is smoother in games and sound.",
            "Le retard d'un programme qui dort 1 ms. Plus bas, c'est plus fluide en jeu et pour le son.",
        );
        let r = c.setting(card, 2, ROW, tr("Wake-up delay"), sub, keep);
        self.button_left_of(c, r.right(), r.y, r.h, &b, self.measuring, Hit::Measure);
        if let Some(wk) = self.wake {
            let q = rect(r.x, r.y, r.w - bw - 16.0, r.h);
            c.text(&us(wk.median_us), rect(q.x, q.y + 9.0, q.w, 22.0), Font::Title, p.t1, Align::Right);
            let worst = fill(tf("{} at worst, 1 time in 100", "{} au pire, 1 fois sur 100"), &[&us(wk.p99_us)]);
            c.text(&worst, rect(q.x, q.y + 31.0, q.w, 18.0), Font::Small, p.t3, Align::Right);
        }
        y = card.bottom() + 24.0;

        // before and after the last batch
        if let Some((a, b)) = self.snaps.clone() {
            y = c.group_title(x, y, w, tr("Before and after the last Apply"));
            let none = || "—".to_string();
            let wake = |v: Option<crate::live::Wake>| v.map(|v| us(v.median_us)).unwrap_or_else(none);
            let rows: [(&str, String, String); 5] = [
                (tr("Power plan"), a.plan.clone(), b.plan.clone()),
                (tr("Processor clock"), a.cpu_mhz.map(ghz).unwrap_or_else(none), b.cpu_mhz.map(ghz).unwrap_or_else(none)),
                (tr("Timer resolution"), a.timer.map(|t| ms(t.0)).unwrap_or_else(none), b.timer.map(|t| ms(t.0)).unwrap_or_else(none)),
                (tr("Memory in use"), gb(a.mem_used), gb(b.mem_used)),
                (tr("Wake-up delay (typical)"), wake(a.wake), wake(b.wake)),
            ];
            let note = if self.be.is_test() {
                tr(
                    "Test mode: the plan comes from the imaginary PC; clocks, timer, memory and delay are this PC's real numbers, which Plume Boost did not change.",
                )
            } else {
                tr("Measured just before and just after. Clocks and memory move on their own; the wake-up delay shows what a power plan changes.")
            };
            let nh = c.text_height(note, w - 36.0, Font::Small);
            let rh = 36.0;
            let r = rect(x, y, w, 36.0 + rows.len() as f32 * rh + nh + 24.0);
            c.card(r);
            let (c1, c2, c3) = (r.x + 18.0, r.x + r.w * 0.42, r.x + r.w * 0.71);
            c.text(tr("Before"), rect(c2, r.y + 8.0, 200.0, 24.0), Font::SmallBold, p.t3, Align::Left);
            c.text(tr("After"), rect(c3, r.y + 8.0, 200.0, 24.0), Font::SmallBold, p.t3, Align::Left);
            let mut ry = r.y + 36.0;
            for (k, before, after) in rows {
                c.hline(c1, ry, r.w - 36.0, p.line);
                c.text(k, rect(c1, ry, c2 - c1 - 10.0, rh), Font::Body, p.t2, Align::Left);
                c.text(&before, rect(c2, ry, c3 - c2 - 10.0, rh), Font::Body, p.t2, Align::Left);
                c.text(&after, rect(c3, ry, r.right() - c3 - 18.0, rh), if after != before { Font::BodyBold } else { Font::Body }, p.t1, Align::Left);
                ry += rh;
            }
            c.hline(c1, ry, r.w - 36.0, p.line);
            c.text_block(note, rect(c1, ry + 12.0, r.w - 36.0, nh), Font::Small, p.t3);
            y = r.bottom() + 24.0;
        }
        self.end_scroll(c, area, y);
    }

    /// What could be faster and that Plume Boost does not change itself, with the way to do it. Nothing: nothing drawn.
    /// Returns the y under it.
    fn slower_card(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let rates = self.live.rates.clone();
        if !rates.any() {
            return y;
        }
        const ROW: f32 = 60.0;
        let y = c.group_title(x, y, w, tf("Slower than it should be", "Plus lent que prévu"));
        let screens: Vec<_> = rates.slow_screens().cloned().collect();
        let card = c.rows_card(x, y, w, screens.len() + rates.slow_memory().is_some() as usize, ROW);
        let b = Btn::new(tf("Display settings", "Paramètres d'affichage"));
        let bw = c.btn_w(&b);
        for (i, s) in screens.iter().enumerate() {
            let name = fill(tf("Screen {}: {} Hz", "Écran {} : {} Hz"), &[&s.number.to_string(), &s.hz.to_string()]);
            let sub = fill(tf("It can do {} Hz at this size.", "Il peut faire {} Hz à cette taille."), &[&s.best.to_string()]);
            let r = c.setting(card, i, ROW, &name, &sub, bw);
            self.button_left_of(c, r.right(), r.y, r.h, &b, false, Hit::DisplaySettings(i));
        }
        if let Some((now, best)) = rates.slow_memory() {
            let name = fill(tf("Memory: {} MT/s", "Mémoire : {} MT/s"), &[&now.to_string()]);
            let sub = fill(
                tf(
                    "It is made for {} MT/s. If the processor allows it, this is set in the PC's BIOS.",
                    "Elle est faite pour {} MT/s. Si le processeur le permet, cela se règle dans le BIOS du PC.",
                ),
                &[&best.to_string()],
            );
            c.setting(card, screens.len(), ROW, &name, &sub, 0.0);
        }
        card.bottom() + 24.0
    }

    /// The three profiles side by side: what each is for, and how many of its tweaks are on now. `chosen`: the one whose
    /// switches are set is marked (the Tweaks page). Returns the y under them.
    pub fn profile_cards(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, chosen: bool) -> f32 {
        let p = self.pal.clone();
        let pw = (w - 2.0 * GAP) / 3.0;
        const H: f32 = 98.0;
        for (i, prof) in Profile::ALL.into_iter().enumerate() {
            let r = rect(x + i as f32 * (pw + GAP), y, pw, H);
            let hit = if chosen { Hit::Profile(i) } else { Hit::StartProfile(i) };
            let on = chosen && self.set.profile == prof.key();
            c.card_pick(r, prof.title().get(), self.st(&hit).on(on), &hit);
            self.hit(r, hit);
            let q = r.inset_xy(18.0, 14.0);
            c.icon(profile_icon(prof), rect(q.x, q.y + 2.0, 18.0, 18.0), p.accent);
            c.text(prof.title().get(), rect(q.x + 28.0, q.y, q.w - 28.0, 22.0), Font::Title, p.t1, Align::Left);
            c.text(prof.line().get(), rect(q.x, q.y + 26.0, q.w, 18.0), Font::Small, p.t2, Align::Left);
            // how much of it is on already
            let (n, of) = self.profile_on(prof);
            let words = if of > 0 && n == of {
                tf("All on", "Tout est actif").to_string()
            } else {
                fill(tf("{} of {} on", "{} sur {} actifs"), &[&n.to_string(), &of.to_string()])
            };
            let tw = c.text_width(&words, Font::Small).ceil() + 2.0;
            c.text(&words, rect(q.right() - tw, q.y + 50.0, tw, 18.0), Font::Small, p.t3, Align::Right);
            let bar = rect(q.x, q.y + 57.0, q.w - tw - 12.0, 4.0);
            c.progress(bar, if of > 0 { n as f32 / of as f32 } else { 0.0 }, &("profile", i));
        }
        y + H
    }
}

/// Microseconds as milliseconds: "0.56 ms".
pub fn us(v: f32) -> String {
    decimal(&format!("{:.2} ms", v / 1000.0))
}
