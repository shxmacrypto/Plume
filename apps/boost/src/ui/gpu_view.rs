//! Graphics card: the card's readings, then — when its driver allows it — clocks, voltage, power and fans within
//! the ranges the driver reports. Nothing is applied while the controls move: "Try" applies, then a 15-second
//! "Keep these settings?" question goes back by itself unless the user keeps them. Profiles, apply at sign-in, the
//! stability test, the monitor window, and what Plume Boost doesn't do (no frame counter in games).

use super::{App, Hit, draw::ic, overview::Tile};
use crate::{
    gpu::{Card, Fan, Knob, show},
    i18n::{fill, tf},
};
use plume_ui::{
    Align, Btn, Canvas, Font, Rect, Tone, icons,
    parts::{self, PAGE_PAD},
    rect,
};

const ROW: f32 = 72.0;

fn knob_text(k: Knob, percent: bool) -> (&'static str, &'static str) {
    match k {
        Knob::CoreOffset => (
            tf("Core clock offset", "Décalage de fréquence du cœur"),
            tf(
                "Added to every graphics clock the card uses. Faster until it is unstable: go up in small steps and test.",
                "Ajouté à chaque fréquence graphique de la carte. Plus rapide jusqu'à l'instabilité : montez par petits pas et testez.",
            ),
        ),
        Knob::MemOffset => (
            tf("Memory clock offset", "Décalage de fréquence de la mémoire"),
            tf(
                "Faster video memory helps at high resolutions. Too far gives artefacts, or a silent slowdown on cards that correct errors.",
                "Une mémoire vidéo plus rapide aide en haute résolution. Trop loin : artefacts, ou ralentissement discret.",
            ),
        ),
        Knob::CoreMax => (
            tf("Maximum graphics clock", "Fréquence graphique maximale"),
            tf("The highest clock the card may boost to.", "La fréquence la plus haute que la carte peut atteindre."),
        ),
        Knob::MemMax => (tf("Memory clock", "Fréquence de la mémoire"), tf("The video memory's clock.", "La fréquence de la mémoire vidéo.")),
        Knob::Voltage => (
            tf("Graphics voltage", "Tension graphique"),
            tf(
                "Lower is an undervolt: cooler and quieter, often just as fast. Too low crashes under load: test after each step.",
                "Plus bas, c'est un undervolt : plus frais et plus silencieux, souvent aussi rapide. Trop bas, ça plante en charge : testez à chaque pas.",
            ),
        ),
        Knob::VoltOffset => (
            tf("Voltage offset", "Décalage de tension"),
            tf("More voltage lets the clock go higher, with more heat.", "Plus de tension laisse monter la fréquence, avec plus de chaleur."),
        ),
        Knob::Power if percent => (
            tf("Power limit", "Limite de puissance"),
            tf(
                "Around the card's stock power. More lets it hold higher clocks; less is cooler and quieter.",
                "Autour de la puissance d'origine. Plus lui laisse tenir des fréquences plus hautes ; moins est plus frais et silencieux.",
            ),
        ),
        Knob::Power => (
            tf("Power limit", "Limite de puissance"),
            tf(
                "How much power the card may draw. More lets it hold higher clocks; less is cooler and quieter.",
                "La puissance que la carte peut tirer. Plus lui laisse tenir des fréquences plus hautes ; moins est plus frais et silencieux.",
            ),
        ),
        Knob::TempLimit => (
            tf("Temperature limit", "Limite de température"),
            tf("The card slows down to stay under this temperature.", "La carte ralentit pour rester sous cette température."),
        ),
    }
}

fn why_not_text(c: &Card) -> &'static str {
    match c.why_not.as_deref() {
        Some("integrated") => tf(
            "Integrated graphics share the processor's power and cooling: their clocks follow the power plan and the processor settings (Processor page). The maker's driver gives readings for them, not clock or power controls, so Plume Boost shows the readings.",
            "Une puce graphique intégrée partage l'alimentation et le refroidissement du processeur : ses fréquences suivent le mode d'alimentation et les réglages du processeur (page Processeur). Le pilote du fabricant donne ses mesures, pas de commande de fréquence ni de puissance : Plume Boost affiche les mesures.",
        ),
        Some("no-library") => tf(
            "Windows sees this card, but its maker's driver library didn't answer (a driver from Windows Update, or too old). Install the latest driver from NVIDIA, AMD or Intel to tune it here.",
            "Windows voit cette carte, mais la bibliothèque du pilote du fabricant n'a pas répondu (pilote de Windows Update, ou trop ancien). Installez le dernier pilote de NVIDIA, AMD ou Intel pour la régler ici.",
        ),
        _ => tf(
            "The driver answered, but reports nothing that can be changed on this card (some laptop graphics are locked by their maker).",
            "Le pilote a répondu, mais n'indique rien de modifiable sur cette carte (certaines puces de portables sont verrouillées par leur fabricant).",
        ),
    }
}

impl App {
    pub fn paint_gpu(&mut self, c: &mut Canvas, page: Rect) {
        let p = self.pal.clone();
        self.sliders.clear();
        let top = self.page_title(
            c,
            page,
            tf("Graphics card", "Carte graphique"),
            tf(
                "Clocks, power and fans through the card's own driver, within the limits it reports. Tried first, kept only if you say so.",
                "Fréquences, puissance et ventilateurs via le pilote de la carte, dans les limites qu'il donne. Essayé d'abord, gardé seulement si vous le dites.",
            ),
        );
        let area = rect(page.x, top, page.w, page.h - top);
        let Some(card) = self.gpu_card().cloned() else {
            self.content_h = 0.0;
            c.empty(
                area,
                &ic::GPU,
                tf("No graphics card found", "Aucune carte graphique trouvée"),
                tf("Windows lists no graphics card Plume Boost can read.", "Windows n'indique aucune carte que Plume Boost peut lire."),
            );
            return;
        };
        let mut y = self.begin_scroll(c, area);
        let x = page.x + PAGE_PAD;
        let w = (page.w - 2.0 * PAGE_PAD).min(1080.0);
        let gap = 12.0;

        // which card, when there are several
        if self.cards.len() > 1 {
            let names: Vec<String> = self.cards.iter().map(|c| c.name.replace(" (imaginary)", "")).collect();
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            let sel = self.cards.iter().position(|c| c.id == card.id);
            let cw = c.choices_w(&refs).min(w);
            let ids = (0..names.len()).map(Hit::Card).collect();
            self.choices_of(c, rect(x, y, cw, parts::BTN_H), &refs, sel, ids);
            y += parts::BTN_H + gap;
        }

        // the card and the monitor button
        let ml = if self.monitor.is_some() { tf("Close the monitor", "Fermer le moniteur") } else { tf("Open the monitor", "Ouvrir le moniteur") };
        let b = Btn::new(ml).icon(&ic::GAUGE);
        let bw = c.btn_w(&b);
        let kind = if card.integrated { tf("integrated", "intégrée") } else { tf("dedicated", "dédiée") };
        c.text(&card.name, rect(x, y, w - bw - 16.0, 22.0), Font::Title, p.t1, Align::Left);
        let line = format!("{} · {kind} · {} {}", card.vendor.name(), tf("driver interface:", "interface du pilote :"), card.api);
        c.text(&line, rect(x, y + 22.0, w - bw - 16.0, 18.0), Font::Small, p.t3, Align::Left);
        self.button_left_of(c, x + w, y, 40.0, &b, false, Hit::Monitor);
        y += 40.0 + gap;

        // readings, with the last minute of each
        let l = self.live.clone();
        let t = if l.card == card.id { l.tel.unwrap_or_default() } else { Default::default() };
        let none = crate::live::History::default();
        let h = if l.card == card.id { &l.hist } else { &none };
        let show_ = |v: Option<f64>, unit: &str| v.map(|v| format!("{v:.0} {unit}")).unwrap_or("—".into());
        let tiles = [
            Tile { name: tf("Load", "Charge"), value: show_(t.usage_pct, "%"), sub: String::new(), hist: &h.gpu_pct, max: 100.0, color: p.accent },
            Tile {
                name: tf("Graphics clock", "Fréquence graphique"),
                value: show_(t.core_mhz, "MHz"),
                sub: String::new(),
                hist: &h.gpu_mhz,
                max: 500.0,
                color: p.accent,
            },
            Tile { name: tf("Memory clock", "Fréquence mémoire"), value: show_(t.mem_mhz, "MHz"), sub: String::new(), hist: &[], max: 1.0, color: p.accent },
            Tile {
                name: tf("Temperature", "Température"),
                value: show_(t.temp_c, "°C"),
                sub: t.hotspot_c.map(|v| fill(tf("hotspot {} °C", "point chaud {} °C"), &[&format!("{v:.0}")])).unwrap_or_default(),
                hist: &h.gpu_temp,
                max: 90.0,
                color: p.orange,
            },
            Tile {
                // (the watts it draws; "Power" is also the name of a group of tweaks)
                name: crate::i18n::each("Power", "Puissance", ["Potencia", "Leistung", "Potenza", "Potência", "Vermogen", "Moc", "Güç", "電力", "功率"]),
                value: show_(t.power_w, "W"),
                sub: t.power_limit_w.map(|v| fill(tf("limit {} W", "limite {} W"), &[&format!("{v:.0}")])).unwrap_or_default(),
                hist: &h.gpu_w,
                max: 20.0,
                color: p.orange,
            },
            Tile {
                name: tf("Fan", "Ventilateur"),
                value: if t.fan_pct.is_some() { show_(t.fan_pct, "%") } else { show_(t.fan_rpm, "rpm") },
                sub: t.fan_rpm.filter(|_| t.fan_pct.is_some()).map(|v| format!("{v:.0} rpm")).unwrap_or_default(),
                hist: &h.gpu_fan,
                max: 100.0,
                color: p.green,
            },
        ];
        let cols = if w > 1000.0 { 6 } else { 3 };
        let tw = (w - gap * (cols as f32 - 1.0)) / cols as f32;
        const H: f32 = 128.0;
        for (i, tile) in tiles.into_iter().enumerate() {
            let r = rect(x + (i % cols) as f32 * (tw + gap), y + (i / cols) as f32 * (H + gap), tw, H);
            self.tile(c, r, tile, Font::Large);
        }
        y += (6 / cols) as f32 * (H + gap) + 12.0;

        if !card.caps.tunable() {
            let text = why_not_text(&card);
            let h = c.text_height(text, w - 66.0, Font::Body) + 36.0;
            let r = rect(x, y, w, h);
            c.card(r);
            c.icon(&ic::CHIP, rect(r.x + 18.0, r.y + 18.0, 18.0, 18.0), p.t3);
            c.text_block(text, rect(r.x + 48.0, r.y + 18.0, w - 66.0, h - 30.0), Font::Body, p.t2);
            y = r.bottom() + 24.0;
        } else {
            y = self.paint_tuning(c, &card, x, y, w);
        }

        // how it stays safe, and what isn't done
        y = c.group_title(x, y, w, tf("Safety, and what Plume Boost doesn't do", "Sécurité, et ce que Plume Boost ne fait pas"));
        let paras: [(&'static str, &str, &str); 4] = [
            (
                "gpu-limits",
                tf("Inside the driver's limits", "Dans les limites du pilote"),
                tf(
                    "Every value stays within the range the card's driver reports. Each Try takes a snapshot first (kept with Plume Backup), and Changes can undo it.",
                    "Chaque valeur reste dans la plage donnée par le pilote. Chaque essai prend d'abord un instantané (copié par Plume Backup), et Changements peut l'annuler.",
                ),
            ),
            (
                "gpu-kept",
                tf("Kept only if you say so", "Gardé seulement si vous le dites"),
                tf(
                    "After Try, the settings go back by themselves after 15 seconds unless you press Keep, like Windows' display settings. For 10 minutes after a change, a driver reset or a restart without a clean shutdown puts the previous settings back at the next start, and pauses \"apply at sign-in\".",
                    "Après Essayer, les réglages reviennent d'eux-mêmes au bout de 15 secondes sauf si vous appuyez sur Garder, comme les paramètres d'affichage de Windows. Pendant 10 minutes après un changement, une réinitialisation du pilote ou un redémarrage sans arrêt correct remet les réglages précédents au démarrage suivant, et suspend « appliquer à la connexion ».",
                ),
            ),
            (
                "gpu-fps",
                tf("No frame counter inside games", "Pas de compteur d'images dans les jeux"),
                tf(
                    "Plume Boost has no FPS counter. Some load code into the game, and anti-cheat systems can flag that; others, like PresentMon, only read what Windows measures. The monitor injects nothing: it is its own window. To see your FPS, use the game's own counter, or the Game Bar's performance widget (Win+G).",
                    "Plume Boost n'a pas de compteur d'images par seconde. Certains chargent du code dans le jeu, et les anti-triche peuvent le signaler ; d'autres, comme PresentMon, lisent seulement ce que Windows mesure. Le moniteur n'injecte rien : c'est sa propre fenêtre. Pour voir vos FPS, utilisez le compteur du jeu, ou le widget Performances de la Game Bar (Win+G).",
                ),
            ),
            (
                "gpu-fan",
                tf("No fan curve on NVIDIA cards", "Pas de courbe de ventilateur sur les cartes NVIDIA"),
                tf(
                    "NVIDIA's driver keeps no curve of its own: a curve would need a program running all the time. Plume Boost offers a fixed speed or automatic there; AMD and Intel Arc keep the curve in their driver.",
                    "Le pilote NVIDIA ne garde pas de courbe : il faudrait un programme qui tourne en permanence. Plume Boost y propose une vitesse fixe ou l'automatique ; AMD et Intel Arc gardent la courbe dans leur pilote.",
                ),
            ),
        ];
        y = self.folds(c, x, y, w, &paras) + 24.0;
        self.end_scroll(c, area, y);
    }

    fn paint_tuning(&mut self, c: &mut Canvas, card: &Card, x: f32, mut y: f32, w: f32) -> f32 {
        let p = self.pal.clone();
        let draft = self.draft.clone().unwrap_or_default();
        let now = self.gpu_now.clone().unwrap_or_default();
        y = c.group_title(x, y, w, tf("Tuning", "Réglages"));
        let knobs = card.caps.knobs.clone();
        let fan_rows =
            if card.caps.fan_fixed.is_some() || card.caps.fan_curve.is_some() { 1.0 + if matches!(draft.fan, Fan::Curve(_)) { 1.6 } else { 0.0 } } else { 0.0 };
        let r = rect(x, y, w, (knobs.len() as f32 + fan_rows) * ROW);
        c.card(r);
        let mut ry = r.y;
        for (i, (k, range)) in knobs.iter().enumerate() {
            if i > 0 {
                c.hline(r.x + 18.0, ry, r.w - 36.0, p.line);
            }
            let (label, sub) = knob_text(*k, card.caps.power_percent);
            let v = draft.get(*k).unwrap_or(range.default);
            let tx = r.x + 18.0;
            let left = r.w * 0.5 - 34.0;
            c.text(label, rect(tx, ry + 11.0, left, 20.0), Font::Body, p.t1, Align::Left);
            c.clip(rect(tx, ry + 31.0, left, 33.0));
            c.text_block(sub, rect(tx, ry + 31.0, left, 33.0), Font::Small, p.t3);
            c.unclip();
            // value, then − slider +
            let sx = r.x + r.w * 0.5;
            let right = r.right() - 18.0;
            let say = |v: f64| show(*k, v, card.caps.power_percent);
            let val = say(v);
            let changed = now.get(*k).is_some_and(|n| (n - v).abs() > 0.01);
            let ink = if changed { parts::readable(p.accent, p.skin.card.over(p.bg)) } else { p.t1 };
            c.text(&val, rect(sx, ry + 9.0, 120.0, 20.0), Font::BodyBold, ink, Align::Left);
            let range_txt = format!("{} … {} · {} {}", say(range.min), say(range.max), tf("stock", "origine"), say(range.default));
            c.text(&range_txt, rect(sx + 120.0, ry + 9.0, right - sx - 120.0, 20.0), Font::Small, p.t3, Align::Right);
            let line_y = ry + 34.0;
            const B: f32 = parts::BTN_SMALL_H;
            self.button(c, rect(sx, line_y, B, B), &Btn::new("−").named(&format!("{label} −")), false, Hit::KnobStep(*k, -1));
            let track = rect(sx + B + 8.0, line_y, right - sx - 2.0 * (B + 8.0), B);
            let f = |v: f64| ((v - range.min) / (range.max - range.min)).clamp(0.0, 1.0) as f32;
            // a mark where the card's own value is
            let run = track.inset_xy(8.0, 0.0);
            c.fill_round(rect(run.x + run.w * f(range.default) - 1.0, track.y + 4.0, 2.0, B - 8.0), 1.0, p.t3);
            let hit = Hit::Slider(*k);
            let mut st = self.st(&hit);
            st.down |= self.drag_knob == Some(*k);
            c.slider(track, label, &val, f(v), st, &hit);
            self.hit(track, hit);
            self.sliders.push((*k, run));
            self.button(c, rect(right - B, line_y, B, B), &Btn::new("+").named(&format!("{label} +")), false, Hit::KnobStep(*k, 1));
            ry += ROW;
        }
        if fan_rows > 0.0 {
            if !knobs.is_empty() {
                c.hline(r.x + 18.0, ry, r.w - 36.0, p.line);
            }
            let tx = r.x + 18.0;
            c.text(tf("Fans", "Ventilateurs"), rect(tx, ry + 15.0, 300.0, 20.0), Font::Body, p.t1, Align::Left);
            let sub = match &draft.fan {
                Fan::Auto => tf("The card's own automatic curve.", "La courbe automatique de la carte."),
                Fan::Fixed(_) => tf("The same speed whatever the temperature.", "La même vitesse quelle que soit la température."),
                Fan::Curve(_) => tf("Speed by temperature, kept by the driver itself.", "La vitesse selon la température, gardée par le pilote lui-même."),
            };
            c.text(sub, rect(tx, ry + 35.0, r.w * 0.5 - 34.0, 20.0), Font::Small, p.t3, Align::Left);
            let mut modes: Vec<(&str, usize)> = Vec::new();
            if card.vendor != crate::gpu::Vendor::Amd {
                modes.push((tf("Automatic", "Automatique"), 0));
            }
            if card.caps.fan_fixed.is_some() {
                modes.push((tf("Fixed", "Fixe"), 1));
            }
            if card.caps.fan_curve.is_some() {
                modes.push((tf("Curve", "Courbe"), 2));
            }
            let cur = match draft.fan {
                Fan::Auto => 0,
                Fan::Fixed(_) => 1,
                Fan::Curve(_) => 2,
            };
            let labels: Vec<&str> = modes.iter().map(|m| m.0).collect();
            let cw = c.choices_w(&labels);
            let place = rect(r.right() - 18.0 - cw, ry + (ROW - parts::BTN_H) / 2.0, cw, parts::BTN_H);
            let ids = modes.iter().map(|m| Hit::FanMode(m.1)).collect();
            self.choices_of(c, place, &labels, modes.iter().position(|m| m.1 == cur), ids);
            if let Fan::Fixed(pct) = draft.fan {
                self.stepper(
                    c,
                    rect(r.x + r.w * 0.5, place.y, 130.0, parts::BTN_H),
                    &format!("{pct} %"),
                    tf("Fans", "Ventilateurs"),
                    Hit::FanFixed(-1),
                    Hit::FanFixed(1),
                );
            }
            if let Fan::Curve(pts) = &draft.fan {
                let cy = ry + ROW;
                let n = pts.len().max(1) as f32;
                let cw = (r.w - 28.0) / n;
                for (i, (tc, sp)) in pts.iter().enumerate() {
                    let cx_ = r.x + 14.0 + i as f32 * cw;
                    let b = rect(cx_ + 4.0, cy, cw - 8.0, ROW * 1.6 - 12.0);
                    c.fill_round(b, 12.0, p.fill);
                    c.text(&fill(tf("Point {}", "Point {}"), &[&(i + 1).to_string()]), rect(b.x, b.y + 6.0, b.w, 18.0), Font::Small, p.t3, Align::Center);
                    let point = fill(tf("Point {}", "Point {}"), &[&(i + 1).to_string()]);
                    for (row, (txt, temp)) in [(format!("{tc} °C"), true), (format!("{sp} %"), false)].into_iter().enumerate() {
                        let q = rect(b.x + 6.0, b.y + 28.0 + row as f32 * 36.0, b.w - 12.0, parts::BTN_SMALL_H);
                        self.stepper(c, q, &txt, &point, Hit::FanPoint(i, temp, -1), Hit::FanPoint(i, temp, 1));
                    }
                }
            }
        }
        y = r.bottom() + 12.0;

        // the buttons
        let changed = self.draft_changed();
        let busy = self.busy.is_some() || self.trying.is_some();
        let mut bx = self.button_left_of(c, x + w, y, 32.0, &Btn::new(tf("Try", "Essayer")).icon(&ic::BOLT).primary(), !changed || busy, Hit::GpuTry);
        if changed {
            bx = self.button_left_of(c, bx - 10.0, y, 32.0, &Btn::new(tf("Discard", "Annuler les modifications")), false, Hit::GpuDiscard);
        }
        for (label, hit, off) in [
            (tf("Stock settings", "Réglages d'origine"), Hit::GpuStock, busy),
            (tf("Stability test", "Test de stabilité"), Hit::GpuTest, busy || self.stress.is_some()),
        ] {
            bx = self.button_left_of(c, bx - 10.0, y, 32.0, &Btn::new(label).tone(Tone::Ghost), off, hit);
        }
        let hint = if changed {
            tf("Not applied yet: press Try.", "Pas encore appliqué : appuyez sur Essayer.")
        } else {
            tf("These are the card's settings now.", "Ce sont les réglages actuels de la carte.")
        };
        c.text(hint, rect(x, y, (bx - x - 12.0).max(60.0), 32.0), Font::Small, if changed { p.t1 } else { p.t3 }, Align::Left);
        y += 32.0 + 24.0;

        // profiles and sign-in
        y = c.group_title(x, y, w, tf("Profiles", "Profils"));
        let n = self.profiles.list.len();
        let notice = self.set.gpu_signin_blocked && !self.set.gpu_notice.is_empty();
        let sw = {
            let b = Btn::new(tf("Save as a profile", "Enregistrer comme profil"));
            self.button_left_of(c, x + w, y - 34.0, 32.0, &b, false, Hit::ProfileSave)
        };
        let how = tf(
            "Saves every card's settings as they are now. Load puts them in the controls; Try applies them.",
            "Enregistre les réglages actuels de chaque carte. Charger les met dans les commandes ; Essayer les applique.",
        );
        let hh = c.text_height(how, sw - x - 16.0, Font::Small);
        c.text_block(how, rect(x, y - 6.0, sw - x - 16.0, hh), Font::Small, p.t3);
        y += hh + 6.0;
        if notice {
            let words = fill(tf("Paused at sign-in: {}", "Suspendu à la connexion : {}"), &[&crate::gpu::Reason::notice_text(&self.set.gpu_notice)]);
            let th = c.text_height(&words, w - 64.0, Font::Body);
            let b = rect(x, y, w, (th + 24.0).max(44.0));
            c.fill_round(b, parts::CARD_R, p.orange.fade(0.14));
            c.icon(&ic::WARN, rect(b.x + 18.0, b.y + 13.0, 18.0, 18.0), p.orange);
            c.text_block(&words, rect(b.x + 46.0, b.y + (b.h - th) / 2.0, b.w - 64.0, th), Font::Body, p.t1);
            y += b.h + 12.0;
        }
        if n == 0 {
            return y + 12.0;
        }
        const LINE: f32 = 58.0;
        let r = c.rows_card(x, y, w, n, LINE);
        let signin = self.profiles.signin.clone();
        // (both wait for the change under way)
        let busy = self.busy.is_some();
        for i in 0..n {
            let prof = self.profiles.list[i].clone();
            let what = prof.cards.get(&card.id).map(|t| t.describe()).unwrap_or_else(|| tf("nothing for this card", "rien pour cette carte").into());
            let on = signin.as_deref() == Some(prof.name.as_str()) && !self.set.gpu_signin_blocked;
            // (loads the profile; "Load" is also the reading of how busy the card is)
            let load = crate::i18n::each("Load", "Charger", ["Cargar", "Laden", "Carica", "Carregar", "Laden", "Wczytaj", "Yükle", "読み込む", "加载"]);
            let at = tf("At sign-in", "À la connexion");
            let aw = c.text_width(at, Font::Small).ceil() + 2.0;
            let bin = Btn::round(&icons::TRASH, tf("Delete", "Supprimer"));
            let keep = c.btn_w(&Btn::new(load)) + 10.0 + parts::BTN_H + 18.0 + parts::TOGGLE_W + 8.0 + aw;
            let q = c.setting(r, i, LINE, &prof.name, &what, keep);
            let mut bx = self.button_left_of(c, q.right(), q.y, q.h, &bin, busy, Hit::ProfileDelete(i));
            bx = self.button_left_of(c, bx - 10.0, q.y, q.h, &Btn::new(load), false, Hit::ProfileLoad(i));
            let t = rect(bx - 18.0 - parts::TOGGLE_W, q.y, parts::TOGGLE_W, q.h);
            self.toggle(c, t, &format!("{at}: {}", prof.name), on, busy, Hit::ProfileSignin(i));
            c.text(at, rect(t.x - 8.0 - aw, q.y, aw, q.h), Font::Small, p.t2, Align::Right);
        }
        r.bottom() + 24.0
    }

    /// − value +
    fn stepper(&mut self, c: &mut Canvas, r: Rect, value: &str, name: &str, less: Hit, more: Hit) {
        self.button(c, rect(r.x, r.y, r.h, r.h), &Btn::new("−").named(&format!("{name}: {value} −")), false, less);
        c.text(value, rect(r.x + r.h, r.y, r.w - 2.0 * r.h, r.h), Font::BodyBold, self.pal.t1, Align::Center);
        self.button(c, rect(r.right() - r.h, r.y, r.h, r.h), &Btn::new("+").named(&format!("{name}: {value} +")), false, more);
    }
}
