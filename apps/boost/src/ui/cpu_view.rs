//! Processor: the clocks as Windows reports them, Windows 11's power mode, and the processor settings Windows itself has in each power plan —
//! minimum and maximum state, turbo boost mode, energy performance preference (EPP) and core parking — each with what
//! it does and where it is documented. A choice applies at once to the active plan, after a snapshot, and Changes can
//! undo it. Then why Plume Boost doesn't undervolt or touch clock multipliers.

use super::{
    App, Hit, LIMIT_ROWS, MODE_ROWS, choices_of,
    draw::{self, ic},
    limit_index,
    overview::MINUTE,
    paint::ghz,
    tweaks_view::boost_name,
};
use crate::{
    backend::guids,
    engine::{mode_name, mode_title},
    i18n::{fill, tf, tr},
};
use plume_ui::{Align, Btn, Canvas, Font, Rect, parts::PAGE_PAD, rect};

/// A setting's name and what it does (with its evidence).
fn setting_text(setting: &str) -> (&'static str, &'static str) {
    match setting {
        guids::PROC_MIN => (
            tr("Minimum processor state"),
            tf(
                "How slow the processor may go when idle. Higher wakes faster and uses more power. (PROCTHROTTLEMIN, Microsoft's processor power management options.)",
                "Jusqu'où le processeur peut ralentir au repos. Plus haut, il se réveille plus vite et consomme plus. (PROCTHROTTLEMIN, options de gestion du processeur de Microsoft.)",
            ),
        ),
        guids::PROC_MAX => (
            tr("Maximum processor state"),
            tf(
                "99 % turns turbo boost off on most Intel processors: cooler and quieter, slower under load. (PROCTHROTTLEMAX.)",
                "99 % coupe le turbo sur la plupart des processeurs Intel : plus frais et silencieux, plus lent en charge. (PROCTHROTTLEMAX.)",
            ),
        ),
        guids::BOOST_MODE => (
            tf("Turbo boost mode", "Mode turbo"),
            tf(
                "Lets the processor go above its base clock. Off is cooler and quieter, and clearly slower under load. (PERFBOOSTMODE: on processors that choose their own clocks, Microsoft documents its other modes as the same as On.)",
                "Laisse le processeur dépasser sa fréquence de base. Coupé, il est plus frais et silencieux, et nettement plus lent en charge. (PERFBOOSTMODE : sur les processeurs qui choisissent leurs fréquences, Microsoft indique que les autres modes reviennent à Activé.)",
            ),
        ),
        guids::EPP => (
            tf("Energy performance preference", "Préférence performances / énergie"),
            tf(
                "For processors that choose their own clocks (Intel Speed Shift, AMD CPPC): 0 favours speed, 100 favours saving power. Measurable in clock and battery time. (PERFEPP.)",
                "Pour les processeurs qui choisissent leurs fréquences (Intel Speed Shift, AMD CPPC) : 0 favorise la vitesse, 100 l'économie. Mesurable en fréquence et en autonomie. (PERFEPP.)",
            ),
        ),
        _ => (
            tf("Core parking: minimum cores", "Parcage des cœurs : cœurs minimum"),
            tf(
                "The share of cores Windows keeps awake. 100 % parks none: quicker to respond, more idle power. On Ryzen X3D and Intel hybrid processors leave it to Windows: their scheduling relies on parking. (CPMINCORES.)",
                "La part des cœurs que Windows garde éveillés. 100 % n'en parque aucun : réponse plus rapide, plus de consommation au repos. Sur Ryzen X3D et processeurs hybrides Intel, laissez faire Windows : leur répartition s'appuie sur le parcage. (CPMINCORES.)",
            ),
        ),
    }
}

fn choice_label(setting: &str, v: u32) -> String {
    match setting {
        guids::BOOST_MODE => boost_name(v.min(1)).to_string(),
        guids::PROC_MAX if v == 99 => tr("99 % (no turbo)").to_string(),
        guids::EPP => match v {
            0 => tf("0 speed", "0 vitesse").into(),
            100 => tf("100 saving", "100 économie").into(),
            v => v.to_string(),
        },
        guids::PARK_MIN if v == 100 => tf("100 % (none parked)", "100 % (aucun parqué)").into(),
        _ => format!("{v} %"),
    }
}

impl App {
    pub fn paint_cpu(&mut self, c: &mut Canvas, page: Rect) {
        let p = self.pal.clone();
        let top = self.page_title(
            c,
            page,
            tf("Processor", "Processeur"),
            tf(
                "Clocks as Windows reports them, and the processor settings of your power plan.",
                "Les fréquences données par Windows, et les réglages du processeur de votre mode d'alimentation.",
            ),
        );
        let area = rect(page.x, top, page.w, page.h - top);
        let mut y = self.begin_scroll(c, area);
        let x = page.x + PAGE_PAD;
        let w = (page.w - 2.0 * PAGE_PAD).min(1080.0);
        let l = self.live.clone();

        // the processor: its clocks, and the last minute of its clock and load
        let r = rect(x, y, w, 192.0);
        c.card(r);
        let q = r.inset_xy(18.0, 16.0);
        c.icon(&ic::CHIP, rect(q.x, q.y + 2.0, 18.0, 18.0), p.accent);
        c.text(if l.cpu_name.is_empty() { "…" } else { &l.cpu_name }, rect(q.x + 28.0, q.y, q.w - 28.0, 22.0), Font::Title, p.t1, Align::Left);
        let half = (q.w - 24.0) / 2.0;
        let dots = || "…".to_string();
        let graphs = [
            (
                [(tr("Now (all cores)"), l.cpu_mhz.map(ghz)), (tr("Base clock"), l.base_mhz.map(ghz)), (tf("Highest", "Plus haute"), l.peak_mhz.map(ghz))]
                    .to_vec(),
                &l.hist.cpu_mhz,
                l.base_mhz.unwrap_or(1000.0) * 1.2,
            ),
            ([(tf("Load", "Charge"), l.cpu_pct.map(|v| format!("{v:.0} %")))].to_vec(), &l.hist.cpu_pct, 100.0),
        ];
        for (i, (values, hist, max)) in graphs.into_iter().enumerate() {
            let gx = q.x + i as f32 * (half + 24.0);
            let vw = half / 3.0;
            for (k, (name, v)) in values.into_iter().enumerate() {
                let vx = gx + k as f32 * vw;
                c.text(name, rect(vx, q.y + 34.0, vw - 8.0, 18.0), Font::Small, p.t3, Align::Left);
                c.text(&v.unwrap_or_else(dots), rect(vx, q.y + 52.0, vw - 8.0, 24.0), Font::Large, if k == 0 { p.t1 } else { p.t2 }, Align::Left);
            }
            let g = rect(gx, q.y + 88.0, half, q.bottom() - q.y - 88.0);
            c.hline(g.x, g.bottom(), g.w, p.line);
            draw::graph(c, g, hist, MINUTE, max, p.accent);
        }
        y = r.bottom() + 24.0;

        // the plan's processor settings
        let plan = if l.plan.is_empty() { "…".to_string() } else { l.plan.clone() };
        c.group_title(x, y, w, &fill(tf("Processor settings of the plan \"{}\"", "Réglages du processeur du mode « {} »"), &[&plan]));
        let how = tf(
            "Windows' own power settings. A choice applies at once after a snapshot, and Changes can undo it.",
            "Les réglages d'alimentation de Windows. Un choix s'applique aussitôt après un instantané, et Changements peut l'annuler.",
        );
        c.text(how, rect(x, y + 23.0, w, 18.0), Font::Small, p.t3, Align::Left);
        y += 50.0;
        for ac in [true, false] {
            if !ac && !self.battery {
                continue;
            }
            if self.battery {
                c.text(if ac { tr("Plugged in") } else { tr("On battery") }, rect(x, y, w, 20.0), Font::BodyBold, p.t2, Align::Left);
                y += 26.0;
            }
            let rows: Vec<usize> = (0..LIMIT_ROWS.len()).filter(|&i| LIMIT_ROWS[i].1 == ac).collect();
            // each row as high as its words
            struct Line {
                key: &'static str,
                label: String,
                sub: &'static str,
                labels: Vec<String>,
                sel: Option<usize>,
                cw: f32,
                sh: f32,
            }
            let mut lines: Vec<Line> = Vec::new();
            // Windows 11's own power mode comes first: it counts more than what follows
            if let Some(mode) = self.modes[if ac { 0 } else { 1 }] {
                let labels: Vec<String> = guids::MODES.iter().map(|m| mode_name(m).to_string()).collect();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                let cw = if self.plan_has_modes { c.choices_w(&refs).min(w * 0.6) } else { 0.0 };
                let sub = if self.plan_has_modes {
                    tf(
                        "The choice of Settings › System › Power. Unless it is Balanced, it brings its own EPP and core parking, which replace those below. Windows can set it aside, for example while the energy saver is on.",
                        "Le choix de Paramètres › Système › Alimentation. Sauf Équilibré, il apporte ses propres EPP et parcage des cœurs, qui remplacent ceux d'en dessous. Windows peut l'écarter, par exemple quand l'économiseur d'énergie est actif.",
                    )
                } else {
                    tf(
                        "This power plan does not use it: Windows only looks at it with the Balanced plan. What is set below counts alone.",
                        "Le mode de gestion actif ne s'en sert pas : Windows ne regarde ce choix qu'avec le mode de gestion Équilibré. Seul compte ce qui est réglé en dessous.",
                    )
                };
                let sh = c.text_height(sub, w - 36.0 - cw - 24.0, Font::Small);
                let sel = guids::MODES.iter().position(|m| *m == mode);
                lines.push(Line { key: MODE_ROWS[if ac { 0 } else { 1 }], label: mode_title().into(), sub, labels, sel, cw, sh });
            }
            for &i in &rows {
                let (key, _, setting) = LIMIT_ROWS[i];
                let all = self.limits[if ac { 0 } else { 1 }][limit_index(setting)].clone();
                let cur = all.first().copied();
                // the kinds of cores of a hybrid processor can have different values
                let mixed = all.iter().any(|v| Some(*v) != cur);
                let (label, sub) = setting_text(setting);
                let ch = choices_of(setting);
                let sel = match cur {
                    Some(v) if setting == guids::BOOST_MODE => Some((v != 0) as usize),
                    Some(v) if !mixed => ch.iter().position(|x| *x == v),
                    _ => None,
                };
                // the value is written only when none of the choices says it
                let label = match cur {
                    None => format!("{label}: {}", tr("unknown")),
                    Some(_) if mixed => {
                        let unit = if setting == guids::EPP { "" } else { " %" };
                        let values: Vec<String> = all.iter().map(|v| format!("{v}{unit}")).collect();
                        fill(tf("{}: {} (efficient cores / fast cores)", "{} : {} (cœurs économes / cœurs rapides)"), &[label, &values.join(" / ")])
                    }
                    Some(v) if sel.is_none() && setting == guids::EPP => format!("{label}: {v}"),
                    Some(v) if sel.is_none() => format!("{label}: {v} %"),
                    Some(_) => label.to_string(),
                };
                let labels: Vec<String> = ch.iter().map(|v| choice_label(setting, *v)).collect();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                let cw = if cur.is_some() { c.choices_w(&refs).min(w * 0.6) } else { 0.0 };
                let sh = c.text_height(sub, w - 36.0 - cw - 24.0, Font::Small);
                lines.push(Line { key, label, sub, labels, sel, cw, sh });
            }
            let card = rect(x, y, w, lines.iter().map(|l| l.sh + 44.0).sum());
            c.card(card);
            let mut ry = card.y;
            for (k, l) in lines.iter().enumerate() {
                let r = rect(card.x + 18.0, ry, card.w - 36.0, l.sh + 44.0);
                if k > 0 {
                    c.hline(r.x, r.y, r.w, p.line);
                }
                let tw = r.w - l.cw - 24.0;
                c.text(&l.label, rect(r.x, r.y + 11.0, tw, 20.0), Font::Body, p.t1, Align::Left);
                c.text_block(l.sub, rect(r.x, r.y + 32.0, tw, l.sh), Font::Small, p.t3);
                if l.cw > 0.0 {
                    let refs: Vec<&str> = l.labels.iter().map(String::as_str).collect();
                    self.choices(c, rect(r.right() - l.cw, r.y, l.cw, r.h), &refs, l.sel, l.key);
                }
                ry += r.h;
            }
            y = card.bottom() + 16.0;
        }
        y -= 4.0;

        // shown in Windows' advanced power options
        let (line, sub, bl) = if self.attribs_shown {
            (
                tf("Shown in Windows' advanced power options", "Visibles dans les options d'alimentation avancées de Windows"),
                tf(
                    "Turbo mode, EPP and core parking appear in Control Panel › Power Options › Change advanced settings.",
                    "Mode turbo, EPP et parcage apparaissent dans Panneau de configuration › Options d'alimentation › paramètres avancés.",
                ),
                tf("Hide them again", "Les masquer"),
            )
        } else {
            (
                tf("Hidden in Windows' advanced power options", "Masqués dans les options d'alimentation avancées de Windows"),
                tf(
                    "Windows hides turbo mode, EPP and core parking there. Showing them changes nothing else (administrator).",
                    "Windows y masque le mode turbo, l'EPP et le parcage. Les afficher ne change rien d'autre (administrateur).",
                ),
                tf("Show them", "Les afficher"),
            )
        };
        let card = c.rows_card(x, y, w, 1, 60.0);
        let b = Btn::new(bl);
        let bw = c.btn_w(&b);
        let r = c.setting(card, 0, 60.0, line, sub, bw);
        self.button_left_of(c, r.right(), r.y, r.h, &b, self.busy.is_some(), Hit::CpuAttrib);
        y = card.bottom() + 24.0;

        // what Plume Boost doesn't do, and why
        y = c.group_title(x, y, w, tf("Undervolting and overclocking the processor", "Undervolt et overclocking du processeur"));
        let paras: [(&'static str, &str, &str); 3] = [
            (
                "cpu-why",
                tf("Why Plume Boost doesn't undervolt or change multipliers", "Pourquoi Plume Boost ne fait ni undervolt ni changement de coefficient"),
                tf(
                    "Processor voltage and multipliers are written to model-specific registers (MSRs), which only kernel code can reach. Apps that do it install a driver such as WinRing0, and Windows now blocks those drivers as vulnerable (Microsoft's vulnerable driver blocklist, Defender): any program could use them to take over the PC. Plume Boost installs no driver. Intel has also locked undervolting on many recent laptops (Plundervolt fix), and the 2024 13th/14th-gen instability came from voltages that were too high.",
                    "La tension et les coefficients du processeur s'écrivent dans des registres spécifiques (MSR), que seul du code noyau atteint. Les applis qui le font installent un pilote comme WinRing0, et Windows bloque désormais ces pilotes comme vulnérables (liste de blocage de Microsoft, Defender) : n'importe quel programme pourrait s'en servir pour prendre le contrôle du PC. Plume Boost n'installe aucun pilote. Intel a aussi verrouillé l'undervolt sur beaucoup de portables récents (correctif Plundervolt), et l'instabilité des 13e/14e gén. de 2024 venait de tensions trop hautes.",
                ),
            ),
            (
                "cpu-where",
                tf("Where it is done", "Où cela se fait"),
                tf(
                    "The BIOS/UEFI of your motherboard (Precision Boost Overdrive and Curve Optimizer on AMD, power limits on Intel), AMD Ryzen Master, Intel Extreme Tuning Utility on unlocked chips, or the laptop maker's own app. Change one thing at a time, test for stability, and watch temperatures.",
                    "Le BIOS/UEFI de la carte mère (Precision Boost Overdrive et Curve Optimizer sur AMD, limites de puissance sur Intel), AMD Ryzen Master, Intel Extreme Tuning Utility sur les puces débloquées, ou l'appli du fabricant du portable. Changez une chose à la fois, testez la stabilité, surveillez les températures.",
                ),
            ),
            (
                "cpu-instead",
                tf("What this page does instead", "Ce que fait cette page à la place"),
                tf(
                    "It sets what Windows exposes for every processor, in each power plan: how far it slows down, how high it may go, how eagerly it boosts, how it trades speed for power (EPP), and how many cores stay awake. All of it is measurable on this page and in Overview, and all of it can be undone.",
                    "Elle règle ce que Windows expose pour tout processeur, dans chaque mode : jusqu'où il ralentit, jusqu'où il monte, avec quel empressement il accélère, comment il arbitre vitesse et énergie (EPP), et combien de cœurs restent éveillés. Tout est mesurable ici et dans l'Aperçu, et tout s'annule.",
                ),
            ),
        ];
        y = self.folds(c, x, y, w, &paras) + 24.0;
        self.end_scroll(c, area, y);
    }
}
