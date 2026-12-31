//! Encrypted plans in the window: the choice in the editor, the recovery text, the password of backups this PC does not
//! know. The keys known here (`App::keys`) are the ones of this PC's plans, read when their backups are shown, and the
//! ones opened with a password, until the app is closed.

use super::{
    App, Browse, Draft, Field, Id,
    paint::{PAD, ROW},
    with_app,
};
use crate::{
    engine::{Fail, Plan},
    i18n::{fill, tr},
    lock::{self, Key, Lock},
};
use plume_ui::{Align, Btn, Canvas, Color, Cx, Font, PaintCx, Rect, dialogs, parts, parts::Word, parts::word, rect};
use std::path::Path;
use zeroize::Zeroizing;

/// The recovery text on the screen: the plan's name, and the text.
pub struct Recovery {
    pub plan: String,
    pub text: Zeroizing<String>,
}

/// Gives a new plan its key (Argon2: off the window's thread, except when the app closes).
pub fn encrypt(plan: &mut Plan, password: &str) -> Result<(), Fail> {
    let (key, l) = lock::new(password).ok_or(Fail::Locked)?;
    plan.key = key.kept_here().ok_or(Fail::Locked)?;
    plan.lock = Some(l);
    // (what the backups will need is read back before anything is encrypted with it)
    plan.key().map(|_| ())
}

impl Draft {
    /// What is wrong with the password of a plan to encrypt.
    pub fn password_trouble(&self) -> Option<String> {
        if self.pass.chars().count() < lock::SHORTEST {
            return Some(fill(tr("The password needs at least {} characters."), &[&lock::SHORTEST.to_string()]));
        }
        (self.pass != self.again).then(|| tr("The two passwords are not the same.").into())
    }
}

impl App {
    /// The lock of the backups shown, when they are encrypted.
    fn lock_shown(&self) -> Option<Lock> {
        self.from().and_then(|s| s.lock.clone()).or_else(|| self.shown_plan().and_then(|p| p.lock.clone()))
    }

    /// The key of the backups shown.
    pub(super) fn key_shown(&self) -> Option<Key> {
        self.keys.get(&self.lock_shown()?.id).cloned()
    }

    /// The lock to open before anything can be restored.
    pub fn closed(&self) -> Option<Lock> {
        self.lock_shown().filter(|l| self.browse == Browse::Ready && !self.snaps.is_empty() && !self.keys.contains_key(&l.id))
    }

    /// Tries what was typed, the password or the recovery text.
    pub(super) fn unlock(&mut self, cx: &mut Cx) {
        self.close_field(cx);
        let Some(l) = self.closed() else { return };
        if self.unlocking || self.typed.is_empty() {
            return;
        }
        self.unlocking = true;
        let typed = std::mem::take(&mut self.typed);
        self.bg(
            move || l.open(&typed),
            |app, key, cx| {
                app.unlocking = false;
                let Some(key) = key else {
                    app.note("not opened".into());
                    return app.say(tr("This does not open these backups. Check the password, or type the recovery text.").into(), cx);
                };
                app.note("opened".into());
                // a plan of this PC whose key could not be read any more (another Windows account, a new PC): it has it again
                let mut again = false;
                for p in app.store.plans.iter_mut().filter(|p| p.lock.as_ref().is_some_and(|l| l.id == key.id) && p.key().is_err()) {
                    if let Some(k) = key.kept_here() {
                        p.key = k;
                        again = true;
                    }
                }
                if again {
                    app.store.save();
                }
                app.keys.insert(key.id.clone(), key);
            },
        );
    }

    /// Shows the recovery text of a plan.
    pub(super) fn show_recovery(&mut self, id: u64, cx: &mut Cx) {
        let Some(p) = self.store.plan(id) else { return };
        match p.key() {
            Ok(Some(k)) => self.recovery = Some(Recovery { plan: p.name.clone(), text: k.recovery() }),
            Ok(None) => {}
            Err(f) => self.say(Self::fail_text(&f), cx),
        }
    }

    pub(super) fn pick_recovery_file(&mut self, cx: &mut Cx) {
        let Some(r) = &self.recovery else { return };
        let name = format!("{}.txt", crate::engine::safe_name(&format!("Plume Backup - {}", r.plan)));
        cx.after(move |w| {
            if let Some(p) = dialogs::save_as(w.hwnd, tr("Save the recovery text"), &name, "txt", &[(tr("Text"), "*.txt")]) {
                w.with(|h, cx| {
                    if let Some(app) = with_app(h) {
                        app.save_recovery(&p, cx);
                        cx.repaint();
                    }
                });
            }
        });
    }

    fn save_recovery(&mut self, file: &Path, cx: &mut Cx) {
        let Some(r) = &self.recovery else { return };
        let title = fill(tr("Recovery text of “{}”"), &[&r.plan]);
        let how = tr("To use it: Plume Backup, Restore, “Open other backups…”, then the drive. Type this text in the place of the password.");
        // (the mark at the start: any editor then reads the accents)
        let text = Zeroizing::new(format!("\u{FEFF}Plume Backup\r\n{title}\r\n\r\n{}\r\n\r\n{how}\r\n", r.text.as_str()));
        let done = std::fs::write(file, text.as_bytes()).and_then(|_| std::fs::read(file));
        let ok = done.as_ref().is_ok_and(|b| b == text.as_bytes());
        self.note(format!("recovery saved {ok}"));
        let said = match done {
            Err(e) => fill(tr("Error: {}"), &[&e.to_string()]),
            Ok(_) if !ok => fill(tr("Error: {}"), &[""]),
            Ok(_) => fill(tr("Saved: {}"), &[&file.display().to_string()]),
        };
        self.say(said, cx);
    }

    // ───────────────────────── drawing ─────────────────────────

    /// "Encryption", in the editor of a plan. Returns where the next group starts.
    pub(super) fn paint_encryption(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, under: Color) -> f32 {
        let t = self.theme.clone();
        let Some(d) = &self.draft else { return y };
        let (is_new, locked, on) = (d.index.is_none(), d.plan.lock.is_some(), d.encrypt);
        let (ix, iw) = (x + PAD, w - 2.0 * PAD);
        let y = c.group_title(x, y, w, tr("Encryption"));
        if locked {
            let card = c.rows_card(x, y, w, 1, ROW);
            let b = Btn::new(tr("Recovery text…"));
            let bw = c.btn_w(&b);
            let sub = tr("Another PC asks for the password to restore. The password cannot be changed.");
            let r = c.setting(card, 0, ROW, tr("This backup is encrypted"), sub, bw);
            self.button(c, rect(r.x, r.y + (r.h - parts::BTN_H) / 2.0, bw, parts::BTN_H), &b, Id::Recovery);
            return y + ROW + 24.0;
        }
        if !is_new {
            let words = tr("Encryption is chosen when a plan is made. To encrypt these folders, make a new plan.");
            let h = c.text_height(words, iw, Font::Small);
            c.card(rect(x, y, w, h + 32.0));
            c.text_block(words, rect(ix, y + 16.0, iw, h), Font::Small, t.t3);
            return y + h + 32.0 + 24.0;
        }
        let words = tr(
            "On this PC, your Windows account restores the files without asking. If the password is forgotten and the recovery text is lost, nobody can open these backups any more. The password cannot be changed later.",
        );
        let th = c.text_height(words, iw, Font::Small);
        let h = ROW + if on { parts::FIELD_H + 12.0 + th + 18.0 } else { 0.0 };
        let card = rect(x, y, w, h);
        c.card(card);
        let sub = tr("Only the password or the recovery text opens the files. Their names, sizes and dates stay visible.");
        self.switch_row(c, card, (0, ROW), (tr("Encrypt this backup"), sub), on, Id::Encrypt);
        if on {
            let fw = (iw - 10.0) / 2.0;
            self.field(c, rect(ix, y + ROW, fw, parts::FIELD_H), Field::Pass, tr("Password"), under);
            self.field(c, rect(ix + fw + 10.0, y + ROW, fw, parts::FIELD_H), Field::Again, tr("The same password again"), under);
            c.text_block(words, rect(ix, y + ROW + parts::FIELD_H + 12.0, iw, th), Font::Small, t.t2);
        }
        y + h + 24.0
    }

    /// In the place of the restore buttons: the password of these backups.
    pub(super) fn paint_unlock(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.theme.clone();
        c.text(tr("These backups are encrypted."), rect(r.x + 6.0, r.y + 8.0, r.w - 12.0, 20.0), Font::BodyBold, t.t1, Align::Left);
        let words = tr("Type their password, or the recovery text, to restore the files.");
        c.text(words, rect(r.x + 6.0, r.y + 27.0, r.w - 12.0, 20.0), Font::Small, t.t2, Align::Left);
        let b = Btn::new(tr("Open")).primary();
        let bw = c.btn_w(&b).max(96.0);
        let st = self.st(Id::Unlock).off(self.unlocking || self.typed.is_empty());
        self.button_st(c, rect(r.right() - bw, r.y + 54.0, bw, parts::BTN_H), &b, st, Id::Unlock);
        let under = t.card.over(t.bg);
        self.field(c, rect(r.x, r.y + 53.0, r.w - bw - 10.0, parts::FIELD_H), Field::Unlock, tr("Password or recovery text"), under);
    }

    pub(super) fn paint_recovery(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let t = self.theme.clone();
        let Some((plan, text)) = self.recovery.as_ref().map(|r| (r.plan.clone(), r.text.clone())) else { return };
        let veil = c.veil(cx.w, cx.h, &"recovery");
        self.hits.clear();
        self.hits.add(rect(0.0, 0.0, cx.w, cx.h), Id::Inert);
        let w = (cx.w - 80.0).min(560.0);
        let iw = w - 48.0;
        let title = fill(tr("Recovery text of “{}”"), &[&plan]);
        let sub = tr(
            "It opens the backup if the password is forgotten. Print it, or save it away from the backup drive: whoever has it can read the files. It can be shown again in the plan, on this PC.",
        );
        let (th, sh) = (c.text_height(&title, iw, Font::Large).min(52.0), c.text_height(sub, iw, Font::Body));
        let code_h = 84.0;
        let h = 24.0 + th + 10.0 + sh + 16.0 + code_h + 24.0 + parts::BTN_H + 24.0;
        let b = c.sheet_at(rect(((cx.w - w) / 2.0).round(), ((cx.h - h) / 2.0).round(), w, h), veil);
        let (x, mut y) = (b.x + 24.0, b.y + 24.0);
        c.text_block(&title, rect(x, y, iw, th), Font::Large, t.t1);
        y += th + 10.0;
        c.text_block(sub, rect(x, y, iw, sh), Font::Body, t.t2);
        y += sh + 16.0;
        c.fill_round(rect(x, y, iw, code_h), 12.0, t.fill);
        // seven groups a line
        let half = text.len() / 2;
        for (k, line) in [&text[..half], &text[half + 1..]].into_iter().enumerate() {
            c.text(line, rect(x, y + 12.0 + k as f32 * 30.0, iw, 30.0), Font::Title, t.t1, Align::Center);
        }
        y += code_h + 24.0;
        let list = [(Btn::new(tr("Save as a file…")).primary(), Id::RecoverySave), (Btn::new(word(Word::Close)), Id::RecoveryClose)];
        self.buttons_left(c, b.right() - 24.0, y, &list);
        self.caption_hits(cx);
    }
}
