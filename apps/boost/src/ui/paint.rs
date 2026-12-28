//! The frame of the window: sidebar, caption buttons, dialogs, the message at the bottom, and the widgets the pages
//! share (buttons, switches, choices, folded paragraphs, the scrollbar), all drawn by plume-ui's `parts`.

use super::{App, Hit, Modal, Page, SIDEBAR_W, Why, changed_title, draw, draw::ic};
use crate::{
    i18n::{fill, tf, tr},
    tweaks::{After, by_id},
};
use plume_ui::{
    Align, Btn, Canvas, Color, Font, PaintCx, Rect, St, icons,
    icons::Icon,
    parts::{self, PAGE_PAD},
    rect,
};

/// No scrolled area: clicks answer wherever they are drawn.
pub const EVERYWHERE: Rect = Rect { x: -1e6, y: -1e6, w: 2e6, h: 2e6 };

/// One line of a dialog's body.
enum Line {
    Text(String, Color),
    Bullet(String, Color),
    Switch(String, String, bool),
    /// A progress bar (0..1) with a caption.
    Progress(f32, String),
}

impl App {
    pub fn hovered(&self, h: &Hit) -> bool {
        self.hover.as_ref() == Some(h)
    }

    /// How a control is now, for the kit.
    pub fn st(&self, hit: &Hit) -> St {
        St::of(hit, self.hover.as_ref(), self.pressed.as_ref())
    }

    /// Registers a click, cut to the scrolled area in sight (a row under the title or the bar does not answer there).
    pub fn hit(&mut self, r: Rect, hit: Hit) {
        let q = r.intersect(&self.sight);
        if !q.is_empty() {
            self.hits.add(q, hit);
        } else if cfg!(feature = "test-hook") {
            // a test script clicks by name, wherever the page is scrolled
            self.hits.add(r, hit);
        }
    }

    pub fn button(&mut self, c: &mut Canvas, r: Rect, b: &Btn, off: bool, hit: Hit) {
        c.btn(r, b, self.st(&hit).off(off), &hit);
        if !off {
            self.hit(r, hit);
        }
    }

    /// A button that ends at `right`, in the middle of the band `y`, `h`. Returns its left edge.
    #[allow(clippy::too_many_arguments)]
    pub fn button_left_of(&mut self, c: &mut Canvas, right: f32, y: f32, h: f32, b: &Btn, off: bool, hit: Hit) -> f32 {
        let w = c.btn_w(b);
        self.button(c, rect(right - w, y + (h - parts::BTN_H) / 2.0, w, parts::BTN_H), b, off, hit);
        right - w
    }

    pub fn toggle(&mut self, c: &mut Canvas, r: Rect, name: &str, on: bool, off: bool, hit: Hit) {
        c.toggle(r, name, self.st(&hit).on(on).off(off), &hit);
        self.hit(r.centered(parts::TOGGLE_W + 8.0, parts::TOGGLE_H + 12.0), hit);
    }

    /// A few choices against the right edge of `r`. `cur` None: none chosen.
    pub fn choices(&mut self, c: &mut Canvas, r: Rect, labels: &[&str], cur: Option<usize>, key: &'static str) {
        let w = c.choices_w(labels).min(r.w);
        let r = rect(r.right() - w, r.y + (r.h - parts::BTN_H) / 2.0, w, parts::BTN_H);
        let ids: Vec<Hit> = (0..labels.len()).map(|i| Hit::Choice(key, i)).collect();
        self.choices_of(c, r, labels, cur, ids);
    }

    pub fn choices_of(&mut self, c: &mut Canvas, r: Rect, labels: &[&str], cur: Option<usize>, ids: Vec<Hit>) {
        let hot = ids.iter().position(|h| self.hovered(h));
        for (q, id) in c.choices(r, labels, cur.unwrap_or(labels.len()), hot, &ids).into_iter().zip(ids) {
            self.hit(q, id);
        }
    }

    /// What a row needs, said quietly: a small icon and a word. Drawn leftwards from `right`; returns its left edge.
    #[allow(clippy::too_many_arguments)]
    pub fn need(&mut self, c: &mut Canvas, right: f32, y: f32, h: f32, icon: &Icon, label: &str, color: Color) -> f32 {
        let p = self.pal.clone();
        let w = c.text_width(label, Font::Small).ceil() + 20.0;
        c.icon(icon, rect(right - w, y + (h - 14.0) / 2.0, 14.0, 14.0), color);
        c.text(label, rect(right - w + 19.0, y, w - 18.0, h), Font::Small, p.t3, Align::Left);
        right - w - 14.0
    }

    /// The scrolled part of a page: clips what is drawn, returns where its content starts. Ends with
    /// [`App::end_scroll`].
    pub fn begin_scroll(&mut self, c: &mut Canvas, area: Rect) -> f32 {
        self.view_h = area.h;
        self.sight = area;
        c.clip(area);
        area.y - self.scroll()
    }

    pub fn end_scroll(&mut self, c: &mut Canvas, area: Rect, y: f32) {
        c.unclip();
        self.sight = EVERYWHERE;
        self.content_h = y + self.scroll() - area.y;
        let mut st = self.st(&Hit::Scrollbar);
        st.down |= self.drag_scroll.is_some();
        if let Some(r) = c.scroll_bar(area, self.content_h, self.scroll(), st, &Hit::Scrollbar) {
            self.hits.add(r, Hit::Scrollbar);
        }
    }

    /// The title of a page, at the top left; returns where the content starts.
    pub fn page_title(&mut self, c: &mut Canvas, page: Rect, title: &str, sub: &str) -> f32 {
        c.page_title(page.x + PAGE_PAD, parts::TITLE_H, page.w - 2.0 * PAGE_PAD, title, sub)
    }

    /// Paragraphs folded under their titles, in one card: a press on a title opens its text. Each: id, title, text.
    pub fn folds(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, paras: &[(&'static str, &str, &str)]) -> f32 {
        let p = self.pal.clone();
        const ROW: f32 = 44.0;
        let inner = w - 36.0;
        let hs: Vec<f32> =
            paras.iter().map(|(id, _, b)| ROW + if self.expanded.contains(id) { c.text_height(b, inner - 24.0, Font::Body) + 14.0 } else { 0.0 }).collect();
        let card = rect(x, y, w, hs.iter().sum());
        c.card(card);
        let mut py = y;
        for (i, ((id, title, body), h)) in paras.iter().zip(hs).enumerate() {
            let open = self.expanded.contains(id);
            if i > 0 {
                c.hline(x + 18.0, py, inner, p.line);
            }
            let head = rect(x + 6.0, py + 4.0, w - 12.0, ROW - 8.0);
            let hit = Hit::Fold(id);
            c.row(head, title, self.st(&hit), &hit);
            self.hit(head, hit);
            c.text(title, rect(x + 18.0, py, inner - 30.0, ROW), Font::BodyBold, p.t1, Align::Left);
            c.icon(if open { &ic::CHEVRON_UP } else { &ic::CHEVRON }, rect(x + w - 34.0, py + 14.0, 16.0, 16.0), p.t3);
            if open {
                let bh = c.text_height(body, inner - 24.0, Font::Body);
                c.text_block(body, rect(x + 18.0, py + ROW - 2.0, inner - 24.0, bh), Font::Body, p.t2);
            }
            py += h;
        }
        card.bottom()
    }

    pub fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let p = self.pal.clone();
        c.skin(&p.skin);
        self.hits.clear();
        self.sight = EVERYWHERE;
        c.clear(p.bg);
        let (w, h) = (cx.w, cx.h);
        let page = rect(SIDEBAR_W, 0.0, w - SIDEBAR_W, h);
        self.view_h = h;
        match self.page {
            Page::Overview => self.paint_overview(c, page),
            Page::Slow => self.paint_slow(c, page),
            Page::Tweaks => self.paint_tweaks(c, page),
            Page::Cpu => self.paint_cpu(c, page),
            Page::Gpu => self.paint_gpu(c, page),
            Page::Changes => self.paint_changes(c, page),
            Page::Settings => self.paint_settings(c, page),
        }
        self.paint_sidebar(c, rect(0.0, 0.0, SIDEBAR_W, h), cx.active);
        let ids = [Hit::Min, Hit::Max, Hit::Close];
        let hot = ids.iter().position(|h| self.hovered(h) || self.pressed.as_ref() == Some(h));
        for (r, id) in c.window_buttons(w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
        self.paint_lang_menu(c, w, h);
        self.paint_modal(c, w, h);
        self.paint_toast(c, w, h);
    }

    fn paint_sidebar(&mut self, c: &mut Canvas, r: Rect, active: bool) {
        let p = self.pal.clone();
        c.sidebar(r.h);
        let wic = c.gfx.wic.clone();
        c.app_name(18.0, r.w - 30.0, "Plume Boost", active, 7, || draw::png(&wic, crate::LOGO));
        let mut y = parts::TITLE_H + 14.0;
        let changes = self.changed().len();
        let found = self.report.as_ref().map_or(0, |r| r.found.len());
        let navs: [(&Icon, &str, Page); 6] = [
            (&ic::GAUGE, tr("Overview"), Page::Overview),
            (&ic::MAGNIFIER, tf("Slowdowns", "Ce qui freine"), Page::Slow),
            (&ic::SLIDERS, tr("Tweaks"), Page::Tweaks),
            (&ic::CHIP, tf("Processor", "Processeur"), Page::Cpu),
            (&ic::GPU, tf("Graphics card", "Carte graphique"), Page::Gpu),
            (&ic::HISTORY, tr("Changes"), Page::Changes),
        ];
        for (icon, label, pg) in navs {
            let count = match pg {
                Page::Changes => changes,
                Page::Slow => found,
                _ => 0,
            };
            let count = if count > 0 { count.to_string() } else { String::new() };
            self.nav_row(c, rect(r.x + 10.0, y, r.w - 20.0, parts::NAV_H), icon, label, &count, pg);
            y += parts::NAV_H + 4.0;
        }
        // the numbers that matter most, always in sight
        y += 12.0;
        c.hline(r.x + 24.0, y, r.w - 48.0, p.line);
        y += 14.0;
        let l = self.live.clone();
        let rows: [(&str, String); 3] = [
            (tr("Power plan"), if l.plan.is_empty() { "…".into() } else { l.plan.clone() }),
            (tr("Processor"), l.cpu_mhz.map(ghz).unwrap_or_else(|| "…".into())),
            (tr("Timer"), l.timer.map(|t| ms(t.0)).unwrap_or_else(|| "…".into())),
        ];
        for (k, v) in rows {
            c.text(k, rect(r.x + 24.0, y, r.w - 48.0, 18.0), Font::Small, p.t3, Align::Left);
            c.text(&v, rect(r.x + 24.0, y + 18.0, r.w - 48.0, 20.0), Font::BodyBold, p.t1, Align::Left);
            y += 46.0;
        }
        // where Plume Boost stands: administrator or not, test mode
        let nav = rect(r.x + 10.0, r.bottom() - parts::NAV_H - 14.0, r.w - 20.0, parts::NAV_H);
        let mut by = nav.y - 34.0;
        let mut line = |c: &mut Canvas, icon: &Icon, ink: Color, label: &str, tip: &str| {
            let b = rect(r.x + 24.0, by, r.w - 48.0, 24.0);
            c.icon(icon, rect(b.x, b.y + 4.0, 16.0, 16.0), ink);
            c.text(label, rect(b.x + 24.0, b.y, b.w - 24.0, b.h), Font::Small, p.t2, Align::Left);
            if !tip.is_empty() {
                c.tip(b, tip, &"rights");
            }
            by -= 26.0;
        };
        if self.admin {
            line(c, &ic::SHIELD, p.accent, tr("Administrator"), tr("Changes to the whole PC can be applied directly."));
        } else {
            let tip = tr("Changes to the whole PC (marked Admin) will ask Windows for administrator rights first.");
            line(c, &ic::SHIELD, p.t3, tr("Standard rights"), tip);
        }
        if self.be.is_test() {
            line(c, &ic::FLASK, p.orange, tr("Test mode: imaginary PC"), "");
        }
        self.nav_row(c, nav, &icons::GEAR, tr("Settings"), "", Page::Settings);
    }

    fn nav_row(&mut self, c: &mut Canvas, row: Rect, icon: &Icon, label: &str, badge: &str, pg: Page) {
        let hit = Hit::Nav(pg);
        c.nav(row, icon, label, badge, self.st(&hit).on(self.page == pg), &hit);
        self.hits.add(row, hit);
    }

    fn paint_modal(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(modal) = self.modal.clone() else { return };
        let p = self.pal.clone();
        let veil = c.veil(w, h, &"modal");
        self.hits.add(rect(0.0, 0.0, w, h), Hit::Inert);
        let mut lines: Vec<Line> = Vec::new();
        // buttons between OK and Cancel
        let mut mid: Vec<(String, Hit)> = Vec::new();
        let (icon, icol, title, ok, cancel): (&Icon, Color, String, String, Option<&str>) = match &modal {
            Modal::BackupMissing { .. } => {
                lines.push(Line::Text(
                    tf(
                        "Plume Boost keeps a copy of your settings with Plume Backup: before each change it saves them, and Plume Backup keeps dated copies elsewhere on your disk.",
                        "Plume Boost garde une copie de vos réglages avec Plume Backup : avant chaque changement il les enregistre, et Plume Backup en garde des copies datées ailleurs sur le disque.",
                    )
                    .into(),
                    p.t2,
                ));
                lines.push(Line::Text(
                    tf(
                        "Plume Backup isn't installed. Install it now (from the Plume Suite installer next to Plume Boost), or go on: the snapshot is still saved on this PC.",
                        "Plume Backup n'est pas installé. Installez-le maintenant (avec l'installateur de Plume Suite à côté de Plume Boost), ou continuez : l'instantané est quand même enregistré sur ce PC.",
                    )
                    .into(),
                    p.t3,
                ));
                mid.push((tf("Apply without Plume Backup", "Appliquer sans Plume Backup").into(), Hit::BackupWithout));
                (
                    &ic::SHIELD,
                    p.accent,
                    tf("Keep a copy with Plume Backup?", "Garder une copie avec Plume Backup ?").into(),
                    tf("Install Plume Backup", "Installer Plume Backup").into(),
                    Some(tr("Cancel")),
                )
            }
            Modal::Keep => {
                let secs = self.keep_secs_left().unwrap_or(0);
                lines.push(Line::Text(
                    tf(
                        "The graphics card uses the new settings now. If the screen or a game misbehaves, do nothing: they go back by themselves.",
                        "La carte graphique utilise les nouveaux réglages. Si l'écran ou un jeu se comporte mal, ne faites rien : ils reviennent d'eux-mêmes.",
                    )
                    .into(),
                    p.t2,
                ));
                if let Some(r) = self.trying.as_ref().and_then(|t| t.result.clone()) {
                    lines.push(Line::Bullet(stress_line(&r), if r.calm() { p.green } else { p.orange }));
                }
                lines.push(Line::Progress(
                    secs as f32 / super::flows::KEEP_SECS as f32,
                    fill(tf("Going back in {} s", "Retour dans {} s"), &[&secs.to_string()]),
                ));
                mid.push((tf("Stability test", "Test de stabilité").into(), Hit::GpuTest));
                (&ic::GPU, p.accent, tf("Keep these settings?", "Garder ces réglages ?").into(), tf("Keep", "Garder").into(), Some(tf("Revert", "Revenir")))
            }
            Modal::Stress => {
                let (done, total, tel) = self.stress.as_ref().map(|s| (s.done, s.total, s.tel)).unwrap_or((0.0, 60.0, None));
                lines.push(Line::Text(
                    tf(
                        "A compute load on the graphics card, checked against the processor's own answers. Wrong results or a driver reset mean the settings are not stable.",
                        "Une charge de calcul sur la carte graphique, vérifiée par les réponses du processeur. Des résultats faux ou une réinitialisation du pilote signifient que les réglages ne sont pas stables.",
                    )
                    .into(),
                    p.t2,
                ));
                lines.push(Line::Progress(
                    (done / total.max(1.0)) as f32,
                    fill(tf("{} s of {} s", "{} s sur {} s"), &[&format!("{done:.0}"), &format!("{total:.0}")]),
                ));
                if let Some(t) = tel {
                    let v = |x: Option<f64>, u: &str| x.map(|x| format!("{x:.0} {u}")).unwrap_or("—".into());
                    lines.push(Line::Text(format!("{} · {} · {} · {}", v(t.core_mhz, "MHz"), v(t.temp_c, "°C"), v(t.power_w, "W"), v(t.usage_pct, "%")), p.t1));
                }
                (&ic::FLASK, p.accent, tf("Stability test", "Test de stabilité").into(), tf("Stop", "Arrêter").into(), None)
            }
            Modal::StressDone { result, reverted } => {
                lines.push(Line::Bullet(stress_line(result), if result.calm() { p.green } else { p.orange }));
                if *reverted {
                    lines.push(Line::Text(tf("The card is back on its previous settings.", "La carte est revenue à ses réglages précédents.").into(), p.t2));
                }
                let (icon, ink) = match (result.passed(), result.unstable()) {
                    (true, _) => (&ic::OK, p.green),
                    (_, true) => (&ic::WARN, p.orange),
                    _ => (&ic::FLASK, p.accent),
                };
                (icon, ink, stress_title(result).into(), tr("OK").into(), None)
            }
            Modal::Restore { lines: ls, admin, .. } => {
                if ls.is_empty() {
                    lines.push(Line::Text(
                        tf("Nothing differs: the PC is already as in this snapshot.", "Rien ne diffère : le PC est déjà comme dans cet instantané.").into(),
                        p.t2,
                    ));
                } else {
                    lines.push(Line::Text(
                        fill(
                            tf("{} settings go back to their value in this snapshot:", "{} réglages reprennent leur valeur de cet instantané :"),
                            &[&ls.len().to_string()],
                        ),
                        p.t2,
                    ));
                    for l in ls.iter().take(10) {
                        lines.push(Line::Bullet(l.clone(), p.t1));
                    }
                    if ls.len() > 10 {
                        lines.push(Line::Text(fill(tf("…and {} more.", "…et {} de plus."), &[&(ls.len() - 10).to_string()]), p.t3));
                    }
                }
                lines.push(Line::Text(
                    tf("A snapshot of the settings as they are now is taken first.", "Un instantané des réglages actuels est pris d'abord.").into(),
                    p.t3,
                ));
                if *admin {
                    lines.push(Line::Text(tr("Needs administrator rights: Plume Boost will ask Windows first.").into(), p.t3));
                }
                (
                    &ic::HISTORY,
                    p.accent,
                    tf("Restore this snapshot?", "Restaurer cet instantané ?").into(),
                    tf("Restore", "Restaurer").into(),
                    Some(tr("Cancel")),
                )
            }
            Modal::GpuReverted { reason } => {
                lines.push(Line::Text(reason.text().into(), p.t1));
                lines.push(Line::Text(
                    tf(
                        "Plume Boost put the graphics card back on the settings it had before, and paused applying a profile at sign-in. Change the settings on the Graphics card page, then choose a profile for sign-in again.",
                        "Plume Boost a remis la carte graphique sur ses réglages précédents et suspendu l'application d'un profil à la connexion. Modifiez les réglages dans la page Carte graphique, puis rechoisissez un profil pour la connexion.",
                    )
                    .into(),
                    p.t3,
                ));
                (&ic::WARN, p.orange, tf("Graphics settings put back", "Réglages graphiques remis").into(), tr("OK").into(), None)
            }
            Modal::Waiver { .. } => {
                lines.push(Line::Text(
                    tf(
                        "Intel asks you to accept this before its driver lets an app change clocks, voltage or power: overclocking can shorten the card's life, may void its warranty, and Intel isn't responsible for damage it causes.",
                        "Intel demande d'accepter ceci avant que son pilote laisse une appli changer fréquences, tension ou puissance : l'overclocking peut réduire la durée de vie de la carte, peut annuler sa garantie, et Intel n'est pas responsable des dommages causés.",
                    )
                    .into(),
                    p.t1,
                ));
                lines.push(Line::Text(
                    tf(
                        "Plume Boost still keeps every value inside the card's limits, tries before keeping, and can undo everything.",
                        "Plume Boost garde toutes les valeurs dans les limites de la carte, essaie avant de garder, et peut tout annuler.",
                    )
                    .into(),
                    p.t3,
                ));
                (
                    &ic::WARN,
                    p.orange,
                    tf("Intel's overclocking waiver", "Décharge d'overclocking d'Intel").into(),
                    tf("I accept", "J'accepte").into(),
                    Some(tr("Cancel")),
                )
            }
            Modal::Confirm { ids, offs, restore } => {
                for id in ids {
                    if let Some(t) = by_id(id) {
                        let tail = match t.after {
                            After::Restart => format!(" — {}", tr("after a restart")),
                            After::SignOut => format!(" — {}", tr("after signing out")),
                            After::Game => format!(" — {}", tr("when games start again")),
                            After::Now => String::new(),
                        };
                        lines.push(Line::Bullet(format!("{}{tail}", t.title.get()), p.t1));
                    }
                }
                for id in offs {
                    lines.push(Line::Bullet(fill(tf("{}: put back as before", "{} : remis comme avant"), &[&changed_title(id)]), p.t1));
                }
                lines.push(Line::Text(tr("The value each setting has now is saved first: Changes can put it back at any time.").into(), p.t3));
                let sub = if self.admin {
                    tr("Windows keeps it in System › System protection. Takes up to a minute.")
                } else {
                    tr("Needs administrator rights: Plume Boost will ask Windows first.")
                };
                lines.push(Line::Switch(tr("Create a System Restore point first").into(), sub.into(), *restore));
                let n = ids.len() + offs.len();
                (
                    &ic::BOLT,
                    p.accent,
                    if n == 1 { tr("Apply 1 change?").to_string() } else { fill(tr("Apply {} changes?"), &[&n.to_string()]) },
                    tr("Apply").into(),
                    Some(tr("Cancel")),
                )
            }
            Modal::Elevate(why) => {
                match why {
                    Why::Apply(ids) => {
                        lines.push(Line::Text(tr("These change the whole PC, so Windows asks for administrator rights:").into(), p.t2));
                        for id in ids {
                            lines.push(Line::Bullet(changed_title(id), p.t1));
                        }
                        lines.push(Line::Text(
                            tf(
                                "Plume Boost opens again as administrator with the same choices. Press Apply there.",
                                "Plume Boost se rouvre en administrateur avec les mêmes choix. Appuyez sur Appliquer là-bas.",
                            )
                            .into(),
                            p.t3,
                        ));
                    }
                    Why::RestorePoint => {
                        lines.push(Line::Text(tr("Creating a System Restore point needs administrator rights.").into(), p.t2));
                        lines.push(Line::Text(
                            tr("Restart Plume Boost as administrator, or turn off the restore point switch: every change can be undone from Changes anyway.")
                                .into(),
                            p.t3,
                        ));
                    }
                    Why::Undo => {
                        lines.push(Line::Text(
                            tr("Some of the settings to put back belong to the whole PC, so Windows asks for administrator rights.").into(),
                            p.t2,
                        ));
                        lines.push(Line::Text(tr("Plume Boost opens again as administrator. Undo from there.").into(), p.t3));
                    }
                    Why::Power => {
                        lines.push(Line::Text(tr("Windows refused to change this power setting without administrator rights.").into(), p.t2));
                    }
                }
                (&ic::SHIELD, p.accent, tr("Administrator rights needed").into(), tr("Restart as administrator").into(), Some(tr("Cancel")))
            }
            Modal::RestoreFailed { reason, .. } => {
                lines.push(Line::Text(reason.clone(), p.t1));
                lines.push(Line::Text(tr("Windows also skips a new point when one was made in the last 24 hours. Apply without one? Every change can still be undone from Changes.").into(), p.t3));
                (&ic::WARN, p.orange, tr("No restore point was created").into(), tr("Apply anyway").into(), Some(tr("Cancel")))
            }
            Modal::UndoAll => {
                let n = self.log.entries.len();
                lines.push(Line::Text(
                    fill(tr("Plume Boost puts back the {} settings it changed, newest first, to the values they had before."), &[&n.to_string()]),
                    p.t2,
                ));
                for id in self.changed().iter().take(8) {
                    lines.push(Line::Bullet(changed_title(id), p.t1));
                }
                lines.push(Line::Text(tr("Some may need a restart or a sign-out to be fully back.").into(), p.t3));
                (&ic::HISTORY, p.accent, tr("Undo everything?").into(), tr("Undo everything").into(), Some(tr("Cancel")))
            }
            Modal::Done { applied, back, failed, after, older_point } => {
                for id in applied {
                    if let Some(t) = by_id(id) {
                        lines.push(Line::Bullet(t.title.get().into(), p.t1));
                    }
                }
                for id in back {
                    lines.push(Line::Bullet(fill(tr("{} is back as it was."), &[&changed_title(id)]), p.t1));
                }
                for (t, why) in failed {
                    lines.push(Line::Bullet(format!("{t}: {why}"), p.red));
                }
                let next = match after {
                    Some(After::Restart) => tr("Restart Windows to finish: some changes are used only after a restart."),
                    Some(After::SignOut) => tr("Sign out and back in to finish."),
                    Some(After::Game) => tr("Start your games again to use the new settings."),
                    _ => tr("Everything is in use already."),
                };
                lines.push(Line::Text(next.into(), p.t2));
                if *older_point {
                    let kept = tf(
                        "Windows kept the restore point made in the last 24 hours instead of making another one.",
                        "Windows a gardé le point de restauration fait dans les dernières 24 heures au lieu d'en faire un autre.",
                    );
                    lines.push(Line::Text(kept.into(), p.t2));
                }
                lines.push(Line::Text(tr("Overview shows the numbers before and after. Changes lists every change, ready to undo.").into(), p.t3));
                let n = applied.len() + back.len();
                let title = if n == 0 && !failed.is_empty() {
                    tr("Nothing was changed").to_string()
                } else if n == 1 {
                    tr("1 change applied").to_string()
                } else {
                    fill(tr("{} changes applied"), &[&n.to_string()])
                };
                (if failed.is_empty() { &ic::OK } else { &ic::WARN }, if failed.is_empty() { p.green } else { p.orange }, title, tr("OK").into(), None)
            }
        };
        // measure
        let mw = (w - 80.0).min(560.0);
        let x = (w - mw) / 2.0;
        let inner = mw - 48.0;
        let heights: Vec<f32> = lines
            .iter()
            .map(|l| match l {
                Line::Text(s, _) => c.text_height(s, inner, Font::Body) + 10.0,
                Line::Bullet(s, _) => c.text_height(s, inner - 18.0, Font::Body) + 6.0,
                Line::Switch(..) => 64.0,
                Line::Progress(..) => 44.0,
            })
            .collect();
        let body: f32 = heights.iter().sum();
        let mh = (24.0 + 32.0 + 12.0 + body + 16.0 + parts::BTN_H + 24.0).min(h - 40.0);
        let y = ((h - mh) / 2.0).max(20.0);
        let b = c.sheet_at(rect(x, y, mw, mh), veil);
        let y = b.y;
        self.hits.add(b, Hit::Inert);
        c.icon(icon, rect(x + 24.0, y + 29.0, 22.0, 22.0), icol);
        c.text(&title, rect(x + 56.0, y + 24.0, inner - 32.0, 32.0), Font::Large, p.t1, Align::Left);
        let mut ly = y + 68.0;
        let bottom = b.bottom() - 24.0 - parts::BTN_H - 12.0;
        c.clip(rect(x, ly, mw, (bottom - ly).max(0.0)));
        for (l, lh) in lines.iter().zip(heights) {
            match l {
                Line::Text(s, col) => c.text_block(s, rect(x + 24.0, ly, inner, lh), Font::Body, *col),
                Line::Bullet(s, col) => {
                    c.fill_round(rect(x + 28.0, ly + 7.0, 5.0, 5.0), 2.5, *col);
                    c.text_block(s, rect(x + 42.0, ly, inner - 18.0, lh), Font::Body, *col);
                }
                Line::Switch(label, sub, on) => {
                    let r = rect(x + 24.0, ly + 6.0, inner, 52.0);
                    c.fill_round(r, 12.0, p.fill);
                    c.text(label, rect(r.x + 16.0, r.y + 7.0, r.w - 90.0, 20.0), Font::Body, p.t1, Align::Left);
                    c.text(sub, rect(r.x + 16.0, r.y + 26.0, r.w - 90.0, 18.0), Font::Small, p.t3, Align::Left);
                    self.toggle(c, rect(r.right() - 16.0 - parts::TOGGLE_W, r.y, parts::TOGGLE_W, r.h), label, *on, false, Hit::ModalSwitch);
                }
                Line::Progress(k, caption) => {
                    c.progress(rect(x + 24.0, ly + 8.0, inner, 6.0), *k, &"modal-progress");
                    c.text(caption, rect(x + 24.0, ly + 20.0, inner, 20.0), Font::Small, p.t3, Align::Left);
                }
            }
            ly += lh;
        }
        c.unclip();
        // the answers, from the right: what the title asks, the other way to do it, Cancel
        let by = b.bottom() - 24.0 - parts::BTN_H;
        let mut bx = self.button_left_of(c, b.right() - 24.0, by, parts::BTN_H, &Btn::new(&ok).primary(), false, Hit::ModalOk);
        for (label, hit) in mid {
            bx = self.button_left_of(c, bx - 10.0, by, parts::BTN_H, &Btn::new(&label), false, hit);
        }
        if let Some(cl) = cancel {
            self.button_left_of(c, bx - 10.0, by, parts::BTN_H, &Btn::new(cl), false, Hit::ModalCancel);
        }
    }

    fn paint_toast(&mut self, c: &mut Canvas, w: f32, h: f32) {
        // (above the bar of the Tweaks page, whose buttons stay in reach)
        let h = if self.page == Page::Tweaks { h - super::tweaks_view::BAR + 16.0 } else { h };
        if let Some(b) = self.busy {
            c.toast(w, h, Some(&ic::BOLT), tr(b), &"busy");
        } else if let Some((t, _)) = self.toast.clone() {
            let r = c.toast(w, h, None, &t, &Hit::Toast);
            self.hits.add(r, Hit::Toast);
        }
    }
}

/// How a stability test ended. One that was stopped, or could not start, says nothing of the settings.
pub fn stress_title(r: &crate::gpu::StressResult) -> &'static str {
    if r.passed() {
        tf("Stable for the whole test", "Stable pendant tout le test")
    } else if r.unstable() {
        tf("Not stable", "Pas stable")
    } else {
        tf("Stability test", "Test de stabilité")
    }
}

/// One line about a stability test.
pub fn stress_line(r: &crate::gpu::StressResult) -> String {
    let v = |x: Option<f64>, u: &str| x.map(|x| format!("{x:.0} {u}")).unwrap_or("—".into());
    if let Some(e) = &r.failed_to_start {
        return fill(tf("The test couldn't start: {}", "Le test n'a pas pu démarrer : {}"), &[e]);
    }
    if r.device_removed {
        return fill(
            tf("The driver stopped responding after {} s (reset by Windows).", "Le pilote a cessé de répondre après {} s (réinitialisé par Windows)."),
            &[&format!("{:.0}", r.secs)],
        );
    }
    if r.errors > 0 {
        return fill(
            tf("{} wrong results in {} s: not stable.", "{} résultats faux en {} s : pas stable."),
            &[&r.errors.to_string(), &format!("{:.0}", r.secs)],
        );
    }
    if r.stopped {
        return fill(tf("Stopped after {} s, no error so far.", "Arrêté après {} s, aucune erreur jusque-là."), &[&format!("{:.0}", r.secs)]);
    }
    let mut s = fill(
        tf("{} s without error · up to {} · {} · {}", "{} s sans erreur · jusqu'à {} · {} · {}"),
        &[&format!("{:.0}", r.secs), &v(r.max_clock, "MHz"), &v(r.max_temp, "°C"), &v(r.max_power, "W")],
    );
    if r.throttled() {
        s.push_str(tf(" · the clock dropped under load (heat or power limit)", " · la fréquence a baissé en charge (chaleur ou limite de puissance)"));
    }
    s
}

/// A number to be shown, with the decimal mark of the language ("16.0" is "16,0" in French).
pub fn decimal(english: &str) -> String {
    plume_ui::lang::decimal(plume_ui::dates::lang(crate::i18n::french()), english)
}

pub fn ghz(mhz: f32) -> String {
    decimal(&format!("{:.2} GHz", mhz / 1000.0))
}

pub fn ms(v: f32) -> String {
    decimal(&if v < 1.0 { format!("{v:.2} ms") } else { format!("{v:.1} ms") })
}

pub fn gb(b: u64) -> String {
    plume_ui::lang::size(plume_ui::dates::lang(crate::i18n::french()), &format!("{:.1} GB", b as f64 / 1_073_741_824.0))
}

/// "just now", "5 min ago"…
pub fn ago(secs: u64) -> String {
    let d = crate::engine::now().saturating_sub(secs);
    if d < 60 {
        tr("just now").into()
    } else if d < 3600 {
        fill(tr("{} min ago"), &[&(d / 60).to_string()])
    } else if d < 86_400 {
        fill(tr("{} h ago"), &[&(d / 3600).to_string()])
    } else {
        fill(tr("{} days ago"), &[&(d / 86_400).to_string()])
    }
}
