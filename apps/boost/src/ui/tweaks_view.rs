//! Tweaks: the three profiles, then every tweak by category: a switch that shows the PC as it will be after Apply (as it
//! is now, until something is switched), its name and one line, what it needs (administrator rights, a restart…); a
//! press opens what it does, gains, costs, the evidence and the exact settings it writes. What waits for Apply is
//! marked. The bar at the bottom applies it, drops it, or undoes everything.

use super::{App, Hit, draw::ic, paint::EVERYWHERE};
use crate::{
    backend::guids,
    engine::{Status, setting_name, start_name},
    i18n::{fill, tf, tr},
    tweaks::{After, Cat, Op, TWEAKS, Tweak, V},
};
use plume_ui::{
    Align, Btn, Canvas, Font, Rect, Tone,
    parts::{self, PAGE_PAD},
    rect,
};

const ROW: f32 = 58.0;
pub const BAR: f32 = 68.0;

/// The settings a tweak writes, in plain technical words (shown in its details).
pub fn ops_text(t: &Tweak, plan_name: impl Fn(&str) -> String) -> Vec<String> {
    t.ops
        .iter()
        .map(|op| match *op {
            Op::Reg { hive, path, name, val, .. } => {
                let v = match val {
                    V::D(d) => d.to_string(),
                    V::S(s) => format!("\"{s}\""),
                    V::B(b) => b.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" "),
                };
                format!("{}\\{}\\{} = {}", hive.short(), path, name, v)
            }
            Op::DxFlag { name, val } => format!(r"HKCU\Software\Microsoft\DirectX\UserGpuPreferences\DirectXUserGlobalSettings: {name}={val};"),
            Op::Plan(g) => format!("{}: {}", tr("Active power plan"), plan_name(g)),
            Op::Power { setting, ac, val } => {
                let v = if setting == guids::BOOST_MODE { boost_name(val).to_string() } else { format!("{val} %") };
                format!("{} ({}) = {}", setting_name(setting), if ac { tr("plugged in") } else { tr("on battery") }, v)
            }
            Op::Service { name, start } => format!("{} {name}: {}", tr("Service"), start_name(start)),
        })
        .collect()
}

pub fn boost_name(v: u32) -> &'static str {
    match v {
        0 => tr("Off"),
        1 => tr("On"),
        2 => tr("Aggressive"),
        3 => tr("Efficient"),
        4 => tr("Efficient aggressive"),
        _ => tr("Other"),
    }
}

impl App {
    fn detail_blocks(&self, t: &Tweak) -> Vec<(&'static str, String)> {
        let be = self.be.clone();
        let ops = ops_text(t, |g| be.plan_name(g).unwrap_or_else(|| g.to_string()));
        vec![
            (tr("What it does"), t.what.get().to_string()),
            (tr("What you gain"), t.gain.get().to_string()),
            (tr("What it costs"), t.cost.get().to_string()),
            (tr("Evidence"), t.evidence.get().to_string()),
            (tf("How to check it", "Comment le vérifier"), t.check.get().to_string()),
            (tr("What Plume Boost writes"), ops.join("\n")),
        ]
    }

    pub fn paint_tweaks(&mut self, c: &mut Canvas, page: Rect) {
        let p = self.pal.clone();
        let sub = tf(
            "The switches show this PC as it is. Change what you want, then press Apply: every change can be undone.",
            "Les interrupteurs montrent ce PC tel qu'il est. Changez ce que vous voulez, puis appuyez sur Appliquer : tout s'annule.",
        );
        let top = self.page_title(c, page, tr("Tweaks"), sub);
        let area = rect(page.x, top, page.w, page.h - top - BAR);
        let mut y = self.begin_scroll(c, area);
        let x = page.x + PAGE_PAD;
        let w = (page.w - 2.0 * PAGE_PAD).min(1080.0);
        y = self.profile_cards(c, x, y, w, true) + 24.0;

        // the tweaks, by category
        for cat in Cat::ALL {
            let items: Vec<usize> = (0..TWEAKS.len()).filter(|&i| TWEAKS[i].cat == cat).collect();
            if items.is_empty() {
                continue;
            }
            c.group_title(x, y, w, cat.title().get());
            c.text(cat.note().get(), rect(x, y + 23.0, w, 18.0), Font::Small, p.t3, Align::Left);
            y += 50.0;
            // heights first (details open or not)
            let inner = w - 36.0;
            let heights: Vec<f32> = items
                .iter()
                .map(|&i| {
                    let t = &TWEAKS[i];
                    if self.expanded.contains(t.id) {
                        ROW + self.detail_blocks(t).iter().map(|(_, s)| 20.0 + c.text_height(s, inner, Font::Body) + 12.0).sum::<f32>() + 6.0
                    } else {
                        ROW
                    }
                })
                .collect();
            let card = rect(x, y, w, heights.iter().sum());
            c.card(card);
            let mut ry = y;
            for (k, (&i, rh)) in items.iter().zip(heights).enumerate() {
                if k > 0 {
                    c.hline(card.x + 18.0, ry, card.w - 36.0, p.line);
                }
                self.tweak_row(c, i, rect(card.x, ry, card.w, rh), inner);
                ry += rh;
            }
            y = card.bottom() + 24.0;
        }

        // what isn't offered, and why
        c.group_title(x, y, w, tf("No measurable effect: not offered", "Aucun effet mesurable : non proposé"));
        let why = tf(
            "Popular \"optimizer\" switches, and why Plume Boost leaves them out. Every tweak above has a documented effect you can check.",
            "Des réglages « d'optimiseur » courants, et pourquoi Plume Boost les laisse de côté. Chaque réglage ci-dessus a un effet documenté et vérifiable.",
        );
        c.text(why, rect(x, y + 23.0, w, 18.0), Font::Small, p.t3, Align::Left);
        y += 50.0;
        let list: Vec<(&'static str, &str, &str)> = crate::tweaks::NO_EFFECT.iter().map(|(t, b)| (t.en, t.get(), b.get())).collect();
        y = self.folds(c, x, y, w, &list) + 24.0;
        self.end_scroll(c, area, y);
        self.paint_apply_bar(c, rect(page.x, page.bottom() - BAR, page.w, BAR));
    }

    fn tweak_row(&mut self, c: &mut Canvas, i: usize, r: Rect, inner: f32) {
        let p = self.pal.clone();
        let t = &TWEAKS[i];
        let now = self.statuses.get(i).copied().unwrap_or(Status::Off);
        let avail = now != Status::Unavailable;
        let will = self.will_be_on(i);
        let waits = avail && will != (now == Status::On);
        let open = self.expanded.contains(t.id);
        let head = rect(r.x + 6.0, r.y + 4.0, r.w - 12.0, ROW - 8.0);
        // what waits for Apply is seen at once: a tinted row
        if waits {
            c.fill_round(head, parts::ROW_R, p.accent.fade(0.12));
        }
        let hit = Hit::Expand(i);
        c.row(head, t.title.get(), self.st(&hit), &hit);
        self.hit(head, hit);
        // on the right: the chevron, the switch, then what is about to change and what it needs
        let mut rx = r.right() - 18.0;
        c.icon(if open { &ic::CHEVRON_UP } else { &ic::CHEVRON }, rect(rx - 16.0, r.y + (ROW - 16.0) / 2.0, 16.0, 16.0), p.t3);
        rx -= 32.0;
        if avail {
            self.toggle(c, rect(rx - parts::TOGGLE_W, r.y, parts::TOGGLE_W, ROW), t.title.get(), will, false, Hit::Tick(i));
            rx -= parts::TOGGLE_W + 14.0;
        }
        let mark = match (waits, will, now) {
            (true, true, _) => Some((tf("Turns on at Apply", "Activé par Appliquer"), p.accent)),
            (true, false, _) => Some((tf("Turns off at Apply", "Désactivé par Appliquer"), p.orange)),
            (_, _, Status::Partly) => Some((tr("Partly"), p.orange)),
            (_, _, Status::Unavailable) => Some((tr("Not on this PC"), p.t3)),
            _ => None,
        };
        if let Some((words, col)) = mark {
            let bw = c.text_width(words, Font::SmallBold).ceil() + 16.0;
            c.badge(rx - bw, r.y + ROW / 2.0, words, col);
            rx -= bw + 14.0;
        }
        match t.after {
            After::Restart => rx = self.need(c, rx, r.y, ROW, &ic::RESTART, tr("Restart"), p.t3),
            After::SignOut => rx = self.need(c, rx, r.y, ROW, &ic::SIGNOUT, tr("Sign out"), p.t3),
            After::Game => rx = self.need(c, rx, r.y, ROW, &ic::GAMEPAD, tr("Restart the game"), p.t3),
            After::Now => {}
        }
        if t.needs_admin() {
            rx = self.need(c, rx, r.y, ROW, &ic::SHIELD, tr("Admin"), p.t3);
        }
        let tx = r.x + 18.0;
        let tw = (rx - tx - 8.0).max(80.0);
        c.text(t.title.get(), rect(tx, r.y + 10.0, tw, 20.0), Font::BodyBold, if avail { p.t1 } else { p.t3 }, Align::Left);
        c.text(t.summary.get(), rect(tx, r.y + 30.0, tw, 18.0), Font::Small, p.t3, Align::Left);
        if open {
            let mut y = r.y + ROW;
            let last = tr("What Plume Boost writes");
            for (label, text) in self.detail_blocks(t) {
                c.text(label, rect(tx, y, inner, 20.0), Font::SmallBold, p.t2, Align::Left);
                y += 20.0;
                let h = c.text_height(&text, inner, Font::Body);
                c.text_block(&text, rect(tx, y, inner, h), if label == last { Font::Small } else { Font::Body }, if label == last { p.t3 } else { p.t1 });
                y += h + 12.0;
            }
        }
    }

    fn paint_apply_bar(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        self.sight = EVERYWHERE;
        c.hline(r.x, r.y, r.w, p.line);
        let (todo, back) = (self.to_apply(), self.to_put_back());
        let n = todo.len() + back.len();
        let of = |f: &dyn Fn(&Tweak) -> bool| todo.iter().chain(&back).filter(|id| crate::tweaks::by_id(id).is_some_and(f)).count();
        let admin = of(&|t| t.needs_admin());
        let restart = of(&|t| matches!(t.after, After::Restart | After::SignOut));
        // the buttons, from the right
        let busy = self.busy.is_some();
        let label = if n > 1 { fill(tr("Apply {}"), &[&n.to_string()]) } else { tr("Apply").to_string() };
        let mut bx = self.button_left_of(c, r.right() - PAGE_PAD, r.y, r.h, &Btn::new(&label).icon(&ic::BOLT).primary(), n == 0 || busy, Hit::Apply);
        if n > 0 {
            bx = self.button_left_of(c, bx - 10.0, r.y, r.h, &Btn::new(tf("Discard", "Annuler les modifications")), busy, Hit::Discard);
        }
        if !self.log.entries.is_empty() {
            let b = Btn::new(tr("Undo everything")).icon(&ic::HISTORY).tone(Tone::Ghost);
            bx = self.button_left_of(c, bx - 10.0, r.y, r.h, &b, busy, Hit::UndoAll);
        }
        // what waits
        let x = r.x + PAGE_PAD;
        let tw = (bx - x - 16.0).max(60.0);
        let title = match n {
            0 => tf("Nothing to apply", "Rien à appliquer").to_string(),
            1 => tr("1 change to apply").to_string(),
            n => fill(tr("{} changes to apply"), &[&n.to_string()]),
        };
        let mut needs: Vec<String> = Vec::new();
        if admin > 0 {
            needs.push(fill(tr("{} need administrator rights"), &[&admin.to_string()]));
        }
        if restart > 0 {
            needs.push(fill(tr("{} need a restart or sign-out"), &[&restart.to_string()]));
        }
        if needs.is_empty() {
            needs.push(tr("The current value of each setting is saved first.").to_string());
        }
        c.text(&title, rect(x, r.y + 13.0, tw, 22.0), Font::BodyBold, if n > 0 { p.t1 } else { p.t2 }, Align::Left);
        c.text(&needs.join(" · "), rect(x, r.y + 35.0, tw, 18.0), Font::Small, p.t3, Align::Left);
    }
}
