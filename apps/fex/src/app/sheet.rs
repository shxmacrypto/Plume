//! La petite boîte de dialogue dessinée dans la fenêtre : le mot de passe d'une archive, à choisir (compresser)
//! ou à donner (extraire) ; l'adresse d'un serveur, son mot de passe, la confirmation d'une suppression.
//! Tant qu'elle est ouverte, le reste de la fenêtre ne réagit pas.

use super::{App, EditKind, Id, i18n::Strings, model::Location, remote::Clash};
use crate::{
    shell::{
        archive::{self, Format},
        sftp::Entry,
    },
    ui::{Align, Canvas, Color, EditStyle, Font, Rect, Theme, m, rect},
};
use std::{path::PathBuf, sync::mpsc};

pub enum SheetKind {
    /// Créer une archive protégée à partir de ces éléments. `rar` : WinRAR est installé, le format RAR est proposé.
    Lock { paths: Vec<PathBuf>, format: Format, rar: bool },
    /// Donner le mot de passe d'une archive à extraire (dans un dossier à son nom, ou sur place).
    Unlock { archive: PathBuf, to_folder: bool },
    /// Donner l'adresse d'un serveur SFTP auquel se connecter.
    Connect,
    /// Une question de `ssh` pendant la connexion à `server` (mot de passe, phrase d'une clé). La réponse part
    /// par `reply` ; fermer la boîte sans répondre, c'est renoncer à se connecter.
    Secret { server: String, prompt: String, secret: bool, reply: mpsc::Sender<Option<String>> },
    /// Confirmer la suppression, pour de bon, de ces éléments (nom, dossier ?) du dossier `dir` d'un serveur.
    Delete { server: String, dir: String, names: Vec<(String, bool)> },
    /// Des fichiers à envoyer dans le dossier `dir` d'un serveur, dont certains noms (`clashes`) y sont déjà
    /// (`there` : ce que le dossier contenait). Rien n'est parti : remplacer, garder les deux, passer, annuler.
    Upload { server: String, dir: String, files: Vec<PathBuf>, there: Vec<Entry>, clashes: Vec<String> },
    /// Ouvrir un fichier d'un serveur qui peut lancer du code : il sera téléchargé (`remote` → `file`) puis ouvert.
    Risky { server: String, name: String, remote: String, folder: PathBuf, file: PathBuf },
    /// Première connexion à un serveur : sa clé (type, empreinte) est montrée ; « Faire confiance » répond oui à
    /// `ssh` par `reply`, qui la retient ; fermer la boîte, c'est refuser (rien n'est retenu, pas de connexion).
    HostKey { server: String, key_type: String, fingerprint: String, reply: mpsc::Sender<Option<String>> },
}

impl SheetKind {
    /// La boîte a-t-elle un champ où taper ?
    fn has_field(&self) -> bool {
        !matches!(self, SheetKind::Delete { .. } | SheetKind::Upload { .. } | SheetKind::Risky { .. } | SheetKind::HostKey { .. })
    }

    /// Ce qu'on y tape est-il un secret (masqué, avec le bouton « Afficher ») ?
    fn is_secret(&self) -> bool {
        matches!(self, SheetKind::Lock { .. } | SheetKind::Unlock { .. } | SheetKind::Secret { secret: true, .. })
    }
}

pub struct Sheet {
    pub kind: SheetKind,
    /// Message sous le champ (« Mot de passe incorrect »).
    pub error: Option<String>,
    /// Le texte tapé s'affiche en clair.
    pub reveal: bool,
}

/// Les rectangles de la boîte, les mêmes pour le dessin et pour le champ de saisie.
#[derive(Clone, Copy)]
pub struct SheetLay {
    pub card: Rect,
    pub zip: Rect,
    pub seven: Rect,
    pub rar: Rect,
    pub field: Rect,
    pub text: Rect,
    pub reveal: Rect,
    pub ok: Rect,
    pub cancel: Rect,
    /// « Remplacer » et « Ignorer », pour un envoi dont des noms sont déjà sur le serveur.
    pub replace: Rect,
    pub skip: Rect,
}

impl App {
    pub(super) fn sheet_lay(&self) -> Option<SheetLay> {
        let sheet = self.sheet.as_ref()?;
        let (w, h) = (self.lay.w, self.lay.status.bottom());
        let lock = matches!(sheet.kind, SheetKind::Lock { .. });
        let (typed, secret) = (sheet.kind.has_field(), sheet.kind.is_secret());
        let upload = matches!(sheet.kind, SheetKind::Upload { .. });
        let wide = upload || matches!(sheet.kind, SheetKind::Risky { .. } | SheetKind::HostKey { .. });
        let cw = (if wide { 500.0f32 } else { 420.0 }).min(w - 32.0).max(260.0);
        let ch = match (lock, typed) {
            (true, _) => 280.0,
            (false, true) => 212.0,
            // la clé d'un serveur : deux lignes de texte
            (false, false) if matches!(sheet.kind, SheetKind::HostKey { .. }) => 230.0,
            (false, false) => 180.0,
        };
        let card = rect(((w - cw) / 2.0).round(), (((h - ch) * 0.36).round()).max(m::TITLE_H + 8.0), cw, ch);
        let pad = 24.0;
        let mut y = card.y + 76.0;
        // les trois formats : les segments d'un contrôle segmenté (piste de 32 px, segments de 26 px)
        let (mut zip, mut seven, mut rar) = (Rect::default(), Rect::default(), Rect::default());
        if lock {
            zip = rect(card.x + pad + 3.0, y + 3.0, 64.0, 26.0);
            seven = rect(zip.right(), y + 3.0, 64.0, 26.0);
            rar = rect(seven.right(), y + 3.0, 64.0, 26.0);
            y += 68.0;
        }
        let field = if typed { rect(card.x + pad, y, cw - 2.0 * pad, 36.0) } else { Rect::default() };
        let reveal = if secret { rect(field.right() - 82.0, field.y + 4.0, 78.0, 28.0) } else { Rect::default() };
        let text = rect(field.x + 12.0, field.y, (field.w - 12.0 - if secret { 88.0 } else { 12.0 }).max(20.0), field.h);
        let by = card.bottom() - 24.0 - 36.0;
        if upload {
            // quatre boutons : Annuler, Ignorer, Remplacer, Garder les deux (452 px à l'aise, moins si la fenêtre l'est)
            let k = ((cw - 2.0 * pad) / 452.0).min(1.0);
            let ok = rect(card.right() - pad - 128.0 * k, by, 128.0 * k, 36.0);
            let replace = rect(ok.x - 10.0 * k - 108.0 * k, by, 108.0 * k, 36.0);
            let skip = rect(replace.x - 10.0 * k - 92.0 * k, by, 92.0 * k, 36.0);
            let cancel = rect(skip.x - 10.0 * k - 92.0 * k, by, 92.0 * k, 36.0);
            return Some(SheetLay { card, zip, seven, rar, field, text, reveal, ok, cancel, replace, skip });
        }
        let ok = rect(card.right() - pad - 112.0, by, 112.0, 36.0);
        let cancel = rect(ok.x - 12.0 - 100.0, by, 100.0, 36.0);
        Some(SheetLay { card, zip, seven, rar, field, text, reveal, ok, cancel, replace: Rect::default(), skip: Rect::default() })
    }

    /// Demande le mot de passe d'une nouvelle archive pour ces éléments.
    pub(super) fn ask_new_password(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.end_edit(true);
        self.sheet = Some(Sheet { kind: SheetKind::Lock { paths, format: Format::Zip, rar: archive::winrar().is_some() }, error: None, reveal: false });
        self.open_sheet_field();
    }

    /// Demande le mot de passe d'une archive protégée. `wrong` : celui qui vient d'être essayé n'était pas le bon.
    pub(super) fn ask_password(&mut self, archive: PathBuf, to_folder: bool, wrong: bool) {
        self.end_edit(true);
        let error = wrong.then(|| self.s.pw_wrong.to_string());
        self.sheet = Some(Sheet { kind: SheetKind::Unlock { archive, to_folder }, error, reveal: false });
        self.open_sheet_field();
    }

    /// Pose le champ de saisie de Windows sur celui de la boîte (si elle en a un).
    pub(super) fn open_sheet_field(&mut self) {
        let Some(l) = self.sheet_lay() else { return };
        let Some(sheet) = self.sheet.as_ref() else { return };
        if !sheet.kind.has_field() {
            return self.win.repaint();
        }
        let placeholder = match &sheet.kind {
            SheetKind::Connect => self.s.sftp_placeholder,
            SheetKind::Secret { .. } => "",
            _ => self.s.pw_placeholder,
        };
        let password = sheet.kind.is_secret() && !sheet.reveal;
        self.edit = Some(EditKind::Password);
        self.edit_rect = l.text;
        let style = EditStyle {
            fg: self.theme.t1,
            bg: self.theme.fill.over(self.theme.solid),
            size: 13.0,
            select: None,
            placeholder: placeholder.to_string(),
            password,
            multiline: false,
        };
        self.win.edit_show(l.text, "", &style);
        self.win.repaint();
    }

    /// Ferme la boîte sans rien faire. Une question de `ssh` restée sans réponse : la connexion est abandonnée.
    pub(super) fn close_sheet(&mut self) {
        self.sheet = None;
        if self.edit == Some(EditKind::Password) {
            self.end_edit(false);
        }
        self.win.repaint();
    }

    /// Clic dans la boîte.
    pub(super) fn sheet_click(&mut self, id: Id) {
        match id {
            Id::SheetCancel => return self.close_sheet(),
            Id::SheetOk => return self.sheet_ok(),
            Id::SheetReplace | Id::SheetSkip => {
                if let Some(Sheet { kind: SheetKind::Upload { server, dir, files, there, .. }, .. }) = self.sheet.take() {
                    let clash = if id == Id::SheetReplace { Clash::Replace } else { Clash::Skip };
                    self.remote_upload_go(server, dir, files, there, clash);
                }
                return self.win.repaint();
            }
            Id::SheetReveal => {
                if let Some(sheet) = self.sheet.as_mut() {
                    sheet.reveal = !sheet.reveal;
                    self.win.edit_mask(!sheet.reveal);
                }
            }
            Id::SheetZip | Id::Sheet7z | Id::SheetRar => {
                if let Some(Sheet { kind: SheetKind::Lock { format, rar, .. }, .. }) = self.sheet.as_mut() {
                    *format = match id {
                        Id::Sheet7z => Format::SevenZ,
                        Id::SheetRar if *rar => Format::Rar,
                        _ => Format::Zip,
                    };
                }
            }
            _ => {}
        }
        // le clavier reste dans le champ
        self.win.edit_focus();
        self.win.repaint();
    }

    /// Valide la boîte : lance la compression, l'extraction, la connexion, la suppression.
    pub(super) fn sheet_ok(&mut self) {
        let Some(sheet) = self.sheet.as_ref() else { return };
        let text = if sheet.kind.has_field() { self.win.edit_text().unwrap_or_default() } else { String::new() };
        // un champ vide, une adresse qu'on ne comprend pas : la boîte reste ouverte et le dit
        let problem = match &sheet.kind {
            SheetKind::Delete { .. } | SheetKind::Upload { .. } | SheetKind::Risky { .. } | SheetKind::HostKey { .. } => None,
            SheetKind::Connect => server_address(&text).is_none().then_some(self.s.sftp_bad_address),
            _ => text.is_empty().then_some(self.s.pw_empty),
        };
        if let Some(problem) = problem {
            if let Some(sheet) = self.sheet.as_mut() {
                sheet.error = Some(problem.to_string());
            }
            self.win.edit_focus();
            return self.win.repaint();
        }
        let Some(sheet) = self.sheet.take() else { return };
        self.end_edit(false);
        match sheet.kind {
            SheetKind::Lock { paths, format, .. } => self.compress_locked(paths, text, format),
            SheetKind::Unlock { archive, to_folder } => self.extract(archive, to_folder, Some(text)),
            SheetKind::Connect => {
                if let Some(loc) = server_address(&text) {
                    self.navigate(loc);
                }
            }
            SheetKind::Secret { reply, .. } => {
                let _ = reply.send(Some(text));
            }
            SheetKind::Delete { server, dir, names } => self.remote_delete(server, dir, names),
            // Entrée, ou le bouton principal : garder les deux, rien n'est perdu
            SheetKind::Upload { server, dir, files, there, .. } => self.remote_upload_go(server, dir, files, there, Clash::KeepBoth),
            SheetKind::Risky { server, remote, folder, file, .. } => self.remote_open_anyway(server, remote, folder, file),
            SheetKind::HostKey { reply, .. } => {
                let _ = reply.send(Some("yes".to_string()));
            }
        }
        self.win.repaint();
    }

    pub(super) fn paint_sheet(&mut self, c: &mut Canvas, t: &Theme) {
        let Some(l) = self.sheet_lay() else { return };
        let Some(sheet) = self.sheet.as_ref() else { return };
        let s: &Strings = self.s;
        // le reste de la fenêtre s'assombrit et ne réagit plus (la barre de titre reste libre : déplacer, fermer)
        let dim = rect(0.0, m::TITLE_H, self.lay.w, (self.lay.status.bottom() - m::TITLE_H).max(0.0));
        c.fill(dim, Color::hexa(0x000000, if t.dark { 0.5 } else { 0.28 }));
        self.hits.add(dim, Id::SheetDim);
        c.fill_round(l.card, 20.0, t.solid);
        c.stroke_round(l.card, 20.0, t.ring, 1.0);
        self.hits.add(l.card, Id::SheetCard);

        let pad = 24.0;
        let many = |n: usize| s.count(n as u64, s.item);
        let (title, subtitle, action) = match &sheet.kind {
            SheetKind::Lock { paths, .. } => {
                let what = match paths.as_slice() {
                    [one] => super::model::leaf(one),
                    more => many(more.len()),
                };
                (s.pw_title_lock.to_string(), what, s.btn_create)
            }
            SheetKind::Unlock { archive, .. } => (s.pw_title_unlock.to_string(), super::model::leaf(archive), s.btn_extract),
            SheetKind::Connect => (s.sftp_title.to_string(), s.sftp_hint.to_string(), s.btn_connect),
            SheetKind::Secret { server, prompt, .. } => (server.clone(), prompt.clone(), s.btn_ok),
            SheetKind::Delete { names, .. } => {
                let what = match names.as_slice() {
                    [(one, _)] => one.clone(),
                    more => many(more.len()),
                };
                (s.sftp_delete_title.to_string(), what, s.delete)
            }
            SheetKind::Upload { server, clashes, .. } => {
                let what = match clashes.as_slice() {
                    [one] => s.fill(s.up_one, &[one, server]),
                    more => s.fill(s.up_many, &[server, &s.num(more.len() as u64)]),
                };
                (s.up_title.to_string(), what, s.btn_keep_both)
            }
            SheetKind::Risky { server, name, .. } => (s.risky_title.to_string(), s.fill(s.risky_from, &[name, server]), s.open),
            SheetKind::HostKey { server, .. } => (s.hostkey_title.to_string(), s.fill(s.hostkey_first, &[server]), s.btn_trust),
        };
        let inner = l.card.w - 2.0 * pad;
        c.text(&title, rect(l.card.x + pad, l.card.y + 20.0, inner, 24.0), Font::Large, t.t1, Align::Left);
        c.text(&subtitle, rect(l.card.x + pad, l.card.y + 46.0, inner, 18.0), Font::Small, t.t3, Align::Left);

        if let SheetKind::Lock { format, rar, .. } = &sheet.kind {
            let track = rect(l.zip.x - 3.0, l.zip.y - 3.0, l.rar.right() - l.zip.x + 6.0, 32.0);
            c.fill_round(track, 16.0, t.fill);
            for (id, r, label, on, enabled) in [
                (Id::SheetZip, l.zip, "ZIP", *format == Format::Zip, true),
                (Id::Sheet7z, l.seven, "7z", *format == Format::SevenZ, true),
                (Id::SheetRar, l.rar, "RAR", *format == Format::Rar, *rar),
            ] {
                if on {
                    c.fill_round(r, 13.0, if t.dark { t.solid2 } else { t.solid });
                    c.stroke_round(r, 13.0, t.ring, 1.0);
                } else if enabled && self.hover == Some(id) {
                    c.fill_round(r, 13.0, t.hover);
                }
                let ink = match (on, enabled) {
                    (true, _) => t.t1,
                    (false, true) => t.t2,
                    (false, false) => t.t4,
                };
                c.text(label, r, if on { Font::BodyBold } else { Font::Body }, ink, Align::Center);
                if enabled {
                    self.hits.add(r, id);
                }
            }
            let note = match (format, rar) {
                (Format::Rar, _) => s.pw_note_rar,
                (Format::SevenZ, _) => s.pw_note_7z,
                (Format::Zip, true) => s.pw_note_zip,
                (Format::Zip, false) => s.pw_note_no_rar,
            };
            c.text(note, rect(l.card.x + pad, l.zip.bottom() + 11.0, inner, 18.0), Font::Small, t.t3, Align::Left);
        }

        if sheet.kind.has_field() {
            // le champ : le contrôle de saisie de Windows est posé par-dessus
            c.fill_round(l.field, m::FIELD_R, t.fill);
            c.stroke_round(l.field, m::FIELD_R, t.accent, 1.5);
            if sheet.kind.is_secret() {
                let label = if sheet.reveal { s.pw_hide } else { s.pw_show };
                if self.hover == Some(Id::SheetReveal) {
                    c.fill_round(l.reveal, l.reveal.h / 2.0, t.fill2);
                }
                c.text(label, l.reveal, Font::Small, if self.hover == Some(Id::SheetReveal) { t.t1 } else { t.t3 }, Align::Center);
                self.hits.add(l.reveal, Id::SheetReveal);
            }
            if let Some(error) = &sheet.error {
                c.text(error, rect(l.field.x + 2.0, l.field.bottom() + 6.0, inner, 18.0), Font::Small, t.red, Align::Left);
            }
        } else {
            // pas de champ : une ligne dit ce qui va se passer
            let line = match &sheet.kind {
                SheetKind::Upload { .. } => s.up_text,
                SheetKind::Risky { .. } => s.risky_text,
                SheetKind::HostKey { .. } => s.hostkey_text,
                _ => s.sftp_delete_text,
            };
            let mut y = l.card.y + 76.0;
            // la clé du serveur, à comparer avec celle que donne qui le gère
            if let SheetKind::HostKey { key_type, fingerprint, .. } = &sheet.kind {
                c.text(&s.fill(s.hostkey_key, &[key_type]), rect(l.card.x + pad, y, inner, 20.0), Font::Body, t.t2, Align::Left);
                y += 22.0;
                // l'empreinte se compare caractère par caractère : seule sur sa ligne, jamais coupée (plus petite au besoin)
                let font = [Font::BodyBold, Font::SmallBold, Font::Small].into_iter().find(|f| c.text_width(fingerprint, *f) <= inner).unwrap_or(Font::Small);
                c.text(fingerprint, rect(l.card.x + pad, y, inner, 20.0), font, t.t1, Align::Left);
                y += 28.0;
            }
            c.text(line, rect(l.card.x + pad, y, inner, 20.0), Font::Body, t.t2, Align::Left);
        }

        // le bouton d'une suppression est rouge : elle ne se rattrape pas
        let main = if matches!(sheet.kind, SheetKind::Delete { .. }) { t.red } else { t.accent };
        let mut buttons = vec![(Id::SheetCancel, l.cancel, s.btn_cancel, false)];
        if matches!(sheet.kind, SheetKind::Upload { .. }) {
            buttons.push((Id::SheetSkip, l.skip, s.btn_skip, false));
            buttons.push((Id::SheetReplace, l.replace, s.btn_replace, false));
        }
        buttons.push((Id::SheetOk, l.ok, action, true));
        for (id, r, label, primary) in buttons {
            let hot = self.hover == Some(id);
            let down = self.pressed == Some(id) && hot;
            let bg = match (primary, hot, down) {
                (true, _, true) => main.mix(Color::hex(0x000000), 0.18),
                (true, true, _) => main.mix(Color::hex(0xffffff), 0.1),
                (true, false, _) => main,
                (false, _, true) => t.fill2,
                (false, true, _) => t.fill2,
                (false, false, _) => t.fill,
            };
            c.fill_round(r, r.h / 2.0, bg);
            // « Remplacer » en rouge : ce qui est remplacé sur un serveur est perdu
            let ink = match (primary, id) {
                (true, _) => Color::hex(0xffffff),
                (false, Id::SheetReplace) => t.red,
                _ => t.t1,
            };
            c.text(label, r, Font::BodyBold, ink, Align::Center);
            self.hits.add(r, id);
        }
    }
}

/// L'adresse tapée dans la boîte « Se connecter » : « utilisateur@hôte », avec ou sans « sftp:// » devant.
fn server_address(text: &str) -> Option<Location> {
    let text = text.trim();
    Location::parse_remote(text).or_else(|| Location::parse_remote(&format!("sftp://{text}")))
}
