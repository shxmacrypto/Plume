//! Changes: everything Plume Boost changed, newest first, each with the values it will put back and an Undo button;
//! "Undo everything" at the top; the snapshots taken before each change (what they hold, Restore this snapshot) and
//! where Plume Backup keeps their copies; the restore points it made.

use super::{App, Hit, Page, changed_title, draw::ic, paint::ago};
use crate::{
    backup_link,
    i18n::{fill, tf, tr},
};
use plume_ui::{
    Align, Btn, Canvas, Font, Rect, icons,
    parts::{self, PAGE_PAD},
    rect,
};

const ROW: f32 = 58.0;

/// A changed tweak: its title, when (and what undoing needs), the lines it gives back with their heights.
type Row = (String, String, Vec<(String, f32)>);

impl App {
    /// What Windows (an update) or another program undid since, with "Apply again". Nothing to say: nothing drawn.
    /// Returns the y under it.
    pub fn drift_card(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        if self.drifted.is_empty() {
            return y;
        }
        let p = self.pal.clone();
        let names: Vec<String> = self.drifted.iter().map(|id| changed_title(id)).collect();
        let names = names.join(" · ");
        let b = Btn::new(tf("Apply again", "Appliquer de nouveau"));
        let tw = w - 46.0 - c.btn_w(&b) - 18.0 - 16.0;
        let th = c.text_height(&names, tw, Font::Small);
        let r = rect(x, y, w, 16.0 + 22.0 + th + 16.0);
        c.fill_round(r, parts::CARD_R, p.orange.fade(0.14));
        c.icon(&ic::WARN, rect(r.x + 18.0, r.y + 18.0, 18.0, 18.0), p.orange);
        let title = tf("Windows or another program undid these since", "Windows ou un autre programme a annulé ceci depuis");
        c.text(title, rect(r.x + 46.0, r.y + 14.0, tw, 22.0), Font::BodyBold, p.t1, Align::Left);
        c.text_block(&names, rect(r.x + 46.0, r.y + 38.0, tw, th), Font::Small, p.t2);
        self.button_left_of(c, r.right() - 18.0, r.y, r.h, &b, self.busy.is_some(), Hit::ApplyAgain);
        r.bottom() + 16.0
    }

    pub fn paint_changes(&mut self, c: &mut Canvas, page: Rect) {
        let p = self.pal.clone();
        let top = self.page_title(c, page, tr("Changes"), tr("Everything Plume Boost changed, and the value each setting gets back on Undo."));
        let changed = self.changed();
        if changed.is_empty() && self.snaps_list.is_empty() {
            let r = rect(page.x, top, page.w, page.h - top);
            self.content_h = 0.0;
            let y = c.empty(r, &ic::HISTORY, tr("Nothing changed yet"), tr("Applied tweaks show up here, ready to undo."));
            let b = Btn::new(tr("Choose tweaks")).primary();
            let bw = c.btn_w(&b);
            self.button(c, rect(r.x + (r.w - bw) / 2.0, y, bw, parts::BTN_H), &b, false, Hit::Nav(Page::Tweaks));
            return;
        }
        let x = page.x + PAGE_PAD;
        let w = (page.w - 2.0 * PAGE_PAD).min(1080.0);
        let busy = self.busy.is_some();
        if !changed.is_empty() {
            // at the top right, beside the title
            let b = Btn::new(tr("Undo everything")).icon(&ic::HISTORY);
            self.button_left_of(c, x + w, parts::TITLE_H, 32.0, &b, busy, Hit::UndoAll);
        }
        let area = rect(page.x, top, page.w, page.h - top);
        let mut y = self.begin_scroll(c, area);
        y = self.drift_card(c, x, y, w);
        if !changed.is_empty() {
            // one card, one row per tweak: its name, what each setting gets back, Undo
            let label = tr("Undo");
            let keep = c.btn_w(&Btn::new(label)) + 24.0;
            let inner = w - 36.0 - keep;
            // (a plan is said by its name)
            let plans: Vec<(String, String)> = self.be.plans().into_iter().map(|p| (p.guid, p.name)).collect();
            let say = |l: String| plans.iter().fold(l, |l, (g, n)| l.replace(g.as_str(), n));
            let rows: Vec<Row> = changed
                .iter()
                .map(|id| {
                    let entries: Vec<_> = self.log.entries.iter().filter(|e| &e.tweak == id).collect();
                    let when = ago(entries.iter().map(|e| e.when).max().unwrap_or(0));
                    let admin = entries.iter().any(|e| e.before.needs_admin());
                    let meta = if admin { format!("{when} · {}", tr("needs administrator rights to undo")) } else { when };
                    let lines = entries.iter().map(|e| say(e.before.describe())).map(|l| (c.text_height(&l, inner, Font::Small) + 3.0, l)).map(|(h, l)| (l, h));
                    (changed_title(id), meta, lines.collect())
                })
                .collect();
            let hs: Vec<f32> = rows.iter().map(|r| 14.0 + 22.0 + r.2.iter().map(|l| l.1).sum::<f32>() + 12.0).collect();
            let card = rect(x, y, w, hs.iter().sum());
            c.card(card);
            for (i, ((title, meta, lines), h)) in rows.iter().zip(hs).enumerate() {
                if i > 0 {
                    c.hline(x + 18.0, y, w - 36.0, p.line);
                }
                let tw = (c.text_width(title, Font::BodyBold) + 2.0).min(inner);
                c.text(title, rect(x + 18.0, y + 12.0, tw, 22.0), Font::BodyBold, p.t1, Align::Left);
                c.text(meta, rect(x + 18.0 + tw + 10.0, y + 12.0, (inner - tw - 10.0).max(0.0), 22.0), Font::Small, p.t3, Align::Left);
                let mut ly = y + 35.0;
                for (l, lh) in lines {
                    c.text_block(l, rect(x + 18.0, ly, inner, *lh), Font::Small, p.t2);
                    ly += lh;
                }
                self.button_left_of(c, card.right() - 18.0, y, h, &Btn::new(label).named(&format!("{label}: {title}")), busy, Hit::UndoTweak(i));
                y += h;
            }
            let all = fill(tr("{} settings changed in all. Removing Plume Boost puts them back too."), &[&self.log.entries.len().to_string()]);
            c.text(&all, rect(x, y + 8.0, w, 20.0), Font::Small, p.t3, Align::Left);
            y += 28.0 + 24.0;
        }

        // snapshots
        c.group_title(x, y, w, tf("Snapshots", "Instantanés"));
        let installed = backup_link::exe().is_some();
        let status = if !self.set.backup {
            tf(
                "Kept on this PC only: copies with Plume Backup are off in Settings.",
                "Gardés sur ce PC seulement : les copies Plume Backup sont coupées dans Paramètres.",
            )
            .to_string()
        } else if installed {
            fill(
                tf(
                    "Taken before every change. Plume Backup keeps dated copies (plan \"{}\", in {} unless you moved it).",
                    "Pris avant chaque changement. Plume Backup en garde des copies datées (plan « {} », dans {} sauf si vous l'avez déplacé).",
                ),
                &[backup_link::PLAN, &backup_link::default_dest().display().to_string()],
            )
        } else {
            tf(
                "Taken before every change, kept on this PC. Plume Backup isn't installed, so there is no second copy.",
                "Pris avant chaque changement, gardés sur ce PC. Plume Backup n'est pas installé : pas de seconde copie.",
            )
            .to_string()
        };
        let sh = c.text_height(&status, w, Font::Small);
        c.text_block(&status, rect(x, y + 24.0, w, sh), Font::Small, p.t3);
        y += 24.0 + sh + 10.0;
        if !self.backup_line.is_empty() {
            let h = c.text_height(&self.backup_line, w, Font::Small).max(18.0);
            c.text_block(&self.backup_line, rect(x, y - 6.0, w, h), Font::Small, if self.backup_bad { p.orange } else { p.t2 });
            y += h;
        }
        if self.set.backup && !installed {
            let b = Btn::new(tf("Install Plume Backup", "Installer Plume Backup"));
            let bw = c.btn_w(&b);
            self.button(c, rect(x, y, bw, parts::BTN_H), &b, busy, Hit::BackupInstall);
            y += parts::BTN_H + 12.0;
        }
        let n = self.snaps_list.len().min(12);
        let card = c.rows_card(x, y, w, n.max(1), ROW);
        if n == 0 {
            c.text(tf("None yet.", "Aucun pour l'instant."), rect(card.x + 18.0, card.y, w - 36.0, ROW), Font::Body, p.t3, Align::Left);
        }
        let list = self.snaps_list.clone();
        for (i, (dir, m)) in list.iter().take(12).enumerate() {
            let name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let holds = fill(
                tf(
                    "{} · {} registry values · {} plans · {} services · {} graphics cards",
                    "{} · {} valeurs du Registre · {} modes · {} services · {} cartes graphiques",
                ),
                &[m.why.text(), &m.reg_values.to_string(), &m.plans.to_string(), &m.services.to_string(), &m.gpus.to_string()],
            );
            let restore = Btn::new(tf("Restore", "Restaurer")).named(tf("Restore this snapshot", "Restaurer cet instantané"));
            let open = Btn::round(&icons::FOLDER, tf("Open", "Ouvrir"));
            let keep = c.btn_w(&restore) + 10.0 + parts::BTN_H;
            let r = c.setting(card, i, ROW, &format!("{} · {name}", ago(m.time)), &holds, keep);
            let bx = self.button_left_of(c, r.right(), r.y, r.h, &restore, busy, Hit::SnapRestore(i));
            self.button_left_of(c, bx - 10.0, r.y, r.h, &open, busy, Hit::SnapOpen(i));
        }
        y = card.bottom() + 8.0;
        if self.snaps_list.len() > 12 {
            let more = fill(
                tf("{} older ones in the Snapshots folder.", "{} plus anciens dans le dossier des instantanés."),
                &[&(self.snaps_list.len() - 12).to_string()],
            );
            c.text(&more, rect(x, y, w, 20.0), Font::Small, p.t3, Align::Left);
            y += 20.0;
        }
        y += 16.0;

        // restore points
        if !self.log.restore_points.is_empty() {
            c.group_title(x, y, w, tr("Restore points made by Plume Boost"));
            let how = tr("Windows restores them from System › System protection › System Restore.");
            c.text(how, rect(x, y + 23.0, w, 18.0), Font::Small, p.t3, Align::Left);
            y += 50.0;
            let n = self.log.restore_points.len().min(6);
            let card = c.rows_card(x, y, w, n, 40.0);
            for (i, (when, name)) in self.log.restore_points.iter().rev().take(6).enumerate() {
                let r = rect(card.x + 18.0, card.y + i as f32 * 40.0, card.w - 36.0, 40.0);
                c.text(name, rect(r.x, r.y, r.w - 160.0, r.h), Font::Body, p.t1, Align::Left);
                c.text(&ago(*when), rect(r.right() - 150.0, r.y, 150.0, r.h), Font::Small, p.t3, Align::Right);
            }
            y = card.bottom() + 24.0;
        }
        self.end_scroll(c, area, y);
    }
}
