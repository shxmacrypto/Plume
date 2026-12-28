//! La petite boîte de dialogue dessinée dans la fenêtre : le mot de passe d'une archive, à choisir (compresser)
//! ou à donner (extraire) ; l'adresse d'un serveur, son mot de passe, la confirmation d'une suppression.
//! Tant qu'elle est ouverte, le reste de la fenêtre ne réagit pas.

use super::{
    App, EditKind, Id,
    i18n::Strings,
    m,
    model::Location,
    names::{Batch, Problem, Way},
};
use crate::{
    shell::{
        archive::{self, Format},
        ops::Clash,
        sftp::Entry,
    },
    ui::{Align, Btn, Canvas, Color, EditStyle, Font, Rect, St, Theme, Tone, icons, parts, rect},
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
    /// Renommer plusieurs éléments à la fois.
    Names(Box<Batch>),
    /// « Extraire ici » : des noms de l'archive sont déjà pris. Rien n'est encore en place ; fermer la boîte sans
    /// répondre, c'est renoncer à l'extraction.
    Taken { names: Vec<String>, reply: mpsc::Sender<Clash> },
    /// Fermer la fenêtre alors qu'un travail est en cours.
    Closing { label: String },
}

impl SheetKind {
    /// La boîte a-t-elle un champ où taper ?
    fn has_field(&self) -> bool {
        !matches!(
            self,
            SheetKind::Delete { .. }
                | SheetKind::Upload { .. }
                | SheetKind::Risky { .. }
                | SheetKind::HostKey { .. }
                | SheetKind::Taken { .. }
                | SheetKind::Closing { .. }
        )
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
    /// Les choix sous le titre (le format d'une archive, la façon de renommer).
    pub choices: Rect,
    /// Les champs (le deuxième : ce qui remplace un texte, en renommant), et la place du texte dans chacun.
    pub fields: [Rect; 2],
    pub reveal: Rect,
    /// La liste des noms, en renommant.
    pub list: Rect,
}

/// Marge intérieure de la boîte, hauteur d'un nom de la liste.
const SPAD: f32 = 24.0;
const LINE: f32 = 26.0;

impl SheetLay {
    fn text(&self, k: usize) -> Rect {
        let f = self.fields[k.min(1)];
        let keep = if self.reveal.w > 0.0 { self.reveal.w + 10.0 } else { 12.0 };
        rect(f.x + 12.0, f.y, (f.w - 12.0 - keep).max(20.0), f.h)
    }
}

impl App {
    pub(super) fn sheet_lay(&self) -> Option<SheetLay> {
        let sheet = self.sheet.as_ref()?;
        let (w, h) = (self.lay.w, self.lay.status.bottom());
        let (cw, ch): (f32, f32) = match &sheet.kind {
            SheetKind::Names(b) => (640.0, (228.0 + b.items.len() as f32 * LINE).min(h - m::TITLE_H - 40.0).max(290.0)),
            SheetKind::Lock { .. } => (440.0, 288.0),
            // la clé d'un serveur : deux lignes de texte
            SheetKind::HostKey { .. } => (540.0, 230.0),
            SheetKind::Upload { .. } | SheetKind::Risky { .. } | SheetKind::Taken { .. } => (540.0, 184.0),
            SheetKind::Delete { .. } | SheetKind::Closing { .. } => (440.0, 184.0),
            _ => (440.0, 214.0),
        };
        let cw = cw.min(w - 32.0).max(260.0);
        let card = rect(((w - cw) / 2.0).round(), (((h - ch) * 0.4).round()).max(m::TITLE_H + 8.0), cw, ch);
        let inner = cw - 2.0 * SPAD;
        let mut l = SheetLay { card, choices: Rect::default(), fields: [Rect::default(); 2], reveal: Rect::default(), list: Rect::default() };
        let mut y = card.y + 78.0;
        match &sheet.kind {
            SheetKind::Lock { .. } => {
                l.choices = rect(card.x + SPAD, y, inner, parts::BTN_H);
                y += 68.0;
            }
            SheetKind::Names(b) => {
                l.choices = rect(card.x + SPAD, card.y + 62.0, inner, parts::BTN_H);
                y = l.choices.bottom() + 12.0;
                let half = if b.way == Way::Replace { (inner - 12.0) / 2.0 } else { inner };
                l.fields[0] = rect(card.x + SPAD, y, half, parts::FIELD_H);
                if b.way == Way::Replace {
                    l.fields[1] = rect(l.fields[0].right() + 12.0, y, half, parts::FIELD_H);
                }
                let top = y + parts::FIELD_H + 12.0;
                l.list = rect(card.x + 12.0, top, cw - 24.0, (card.bottom() - 24.0 - parts::BTN_H - 16.0 - top).max(0.0));
                return Some(l);
            }
            _ => {}
        }
        if sheet.kind.has_field() {
            l.fields[0] = rect(card.x + SPAD, y, inner, parts::FIELD_H);
        }
        if sheet.kind.is_secret() {
            let f = l.fields[0];
            l.reveal = rect(f.right() - 92.0, f.y + 3.0, 88.0, f.h - 6.0);
        }
        Some(l)
    }

    /// La place du champ de saisie de Windows dans la boîte ouverte.
    pub(super) fn sheet_text(&self) -> Option<Rect> {
        let k = if let Some(EditKind::Names(k)) = self.edit { (k == 2) as usize } else { 0 };
        self.sheet_lay().map(|l| l.text(k))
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
        self.set_question_aside();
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
        if let SheetKind::Names(b) = &sheet.kind {
            let first = if b.way == Way::Number { 0 } else { 1 };
            return self.open_batch_field(first);
        }
        let placeholder = match &sheet.kind {
            SheetKind::Connect => self.s.sftp_placeholder,
            SheetKind::Secret { .. } => "",
            _ => self.s.pw_placeholder,
        };
        let password = sheet.kind.is_secret() && !sheet.reveal;
        self.edit = Some(EditKind::Password);
        self.edit_rect = l.text(0);
        let style = EditStyle {
            fg: self.theme.t1,
            bg: self.sheet_field_bg(),
            size: 13.0,
            select: None,
            placeholder: placeholder.to_string(),
            password,
            multiline: false,
        };
        self.win.edit_show(l.text(0), "", &style);
        self.win.repaint();
    }

    /// La couleur sous un champ d'une boîte (celle des feuilles du kit, et le voile du champ).
    fn sheet_field_bg(&self) -> Color {
        self.theme.fill.over(if self.theme.dark { Color::hex(0x2a2a2d) } else { Color::hex(0xfbfbfd) })
    }

    // ───────────────────────── renommer plusieurs éléments ─────────────────────────

    /// F2 sur une sélection : la boîte qui montre les nouveaux noms avant de les donner.
    pub(super) fn ask_names(&mut self) {
        let tab = self.tab();
        let rows = tab.selected_rows();
        let items: Vec<(PathBuf, bool)> =
            rows.into_iter().filter(|&r| tab.item(r).drive.is_none()).filter_map(|r| Some((tab.path_of(r)?, tab.item(r).is_dir()))).collect();
        if items.is_empty() {
            return;
        }
        self.end_edit(true);
        self.sheet = Some(Sheet { kind: SheetKind::Names(Box::new(Batch::new(items))), error: None, reveal: false });
        self.open_sheet_field();
    }

    /// Le champ `k` (0 : le nom ; 1 : ce qu'on cherche ; 2 : ce qui le remplace) prend le clavier.
    fn open_batch_field(&mut self, k: u8) {
        let Some(l) = self.sheet_lay() else { return };
        let Some(Sheet { kind: SheetKind::Names(b), .. }) = &self.sheet else { return };
        let text = b.text[k as usize].clone();
        let style = EditStyle {
            fg: self.theme.t1,
            bg: self.sheet_field_bg(),
            size: 13.0,
            select: Some((0, text.encode_utf16().count())),
            placeholder: batch_label(self.s, k).to_string(),
            password: false,
            multiline: false,
        };
        self.edit = Some(EditKind::Names(k));
        self.edit_rect = l.text((k == 2) as usize);
        self.win.edit_show(self.edit_rect, &text, &style);
        self.win.edit_focus();
        self.win.repaint();
    }

    /// On tape dans un champ : les nouveaux noms suivent.
    pub(super) fn batch_text(&mut self, k: u8, text: String) {
        if let Some(Sheet { kind: SheetKind::Names(b), .. }) = &mut self.sheet {
            b.text[k.min(2) as usize] = text;
            b.update();
        }
    }

    pub(super) fn sheet_wheel(&mut self, dy: f32) {
        let Some(l) = self.sheet_lay() else { return };
        if let Some(Sheet { kind: SheetKind::Names(b), .. }) = &mut self.sheet {
            let max = (b.items.len() as f32 * LINE - l.list.h).max(0.0);
            b.scroll = (b.scroll - dy * 3.0 * LINE).clamp(0.0, max);
            self.win.repaint();
        }
    }

    /// Renomme, hors du fil de l'interface ; les éléments restent sélectionnés sous leur nouveau nom.
    fn names_go(&mut self, b: &Batch) {
        let moves = b.moves();
        let (id, going) = self.begin(self.s.renaming.to_string(), false);
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let result = super::names::run(&moves);
            drop(going);
            sender.send(move |h, cx| {
                if let Some(app) = h.as_any().downcast_mut::<App>() {
                    app.names_done(id, result);
                    cx.repaint();
                }
            });
        });
    }

    fn names_done(&mut self, id: u64, result: Result<Vec<(PathBuf, String)>, String>) {
        self.end(id);
        match result {
            Ok(done) => {
                let names: Vec<String> = done.iter().map(|(p, _)| super::model::leaf(p)).collect();
                let text = self.s.fill(self.s.renamed, &[&self.s.count(done.len() as u64, self.s.item)]);
                let dir = done.first().and_then(|(p, _)| p.parent().map(PathBuf::from));
                self.remember(super::undo::Undo::Names(done));
                self.toast_undo(text);
                if let Some(i) = self.tabs.iter().position(|t| t.loc.path().is_some() && t.loc.path() == dir.as_deref()) {
                    let tab = &mut self.tabs[i];
                    tab.restore = Some(super::model::Restore { focus: names.first().cloned(), select: names, scroll: Some(tab.target), ..Default::default() });
                    self.load(i);
                }
            }
            Err(name) => self.toast(self.s.fill(self.s.batch_failed, &[&name])),
        }
    }

    /// Ferme la boîte sans rien faire. Une question de `ssh` restée sans réponse : la connexion est abandonnée.
    pub(super) fn close_sheet(&mut self) {
        self.sheet = None;
        if matches!(self.edit, Some(EditKind::Password | EditKind::Names(_))) {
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
                let clash = if id == Id::SheetReplace { Clash::Replace } else { Clash::Skip };
                match self.sheet.take().map(|s| s.kind) {
                    Some(SheetKind::Upload { server, dir, files, there, .. }) => self.remote_upload_go(server, dir, files, there, clash),
                    Some(SheetKind::Taken { reply, .. }) => {
                        let _ = reply.send(clash);
                    }
                    _ => {}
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
            Id::SheetField(k) if matches!(self.sheet, Some(Sheet { kind: SheetKind::Names(_), .. })) => {
                if self.edit != Some(EditKind::Names(k)) {
                    return self.open_batch_field(k);
                }
            }
            Id::BatchWay(k) => {
                if let Some(Sheet { kind: SheetKind::Names(b), .. }) = self.sheet.as_mut() {
                    b.way = if k == 0 { Way::Number } else { Way::Replace };
                    b.scroll = 0.0;
                    b.update();
                }
                return self.open_sheet_field();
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
        // des noms déjà pris, ou aucun qui change : la boîte reste, la liste dit pourquoi
        if matches!(&sheet.kind, SheetKind::Names(b) if !b.ready()) {
            return self.win.edit_focus();
        }
        let text = if sheet.kind.has_field() { self.win.edit_text().unwrap_or_default() } else { String::new() };
        // un champ vide, une adresse qu'on ne comprend pas : la boîte reste ouverte et le dit
        let problem = match &sheet.kind {
            k if !k.has_field() || matches!(k, SheetKind::Names(_)) => None,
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
            SheetKind::Names(b) => self.names_go(&b),
            // garder les deux : rien n'est perdu
            SheetKind::Taken { reply, .. } => {
                let _ = reply.send(Clash::KeepBoth);
            }
            SheetKind::Closing { .. } => self.stop_and_close(),
        }
        self.win.repaint();
    }

    pub(super) fn paint_sheet(&mut self, c: &mut Canvas, t: &Theme) {
        let Some(l) = self.sheet_lay() else { return };
        let s: &Strings = self.s;
        // le reste de la fenêtre s'assombrit et ne réagit plus (la barre de titre reste libre : déplacer, fermer)
        let (w, h) = (self.lay.w, self.lay.status.bottom());
        let veil = c.veil(w, h, &"sheet");
        self.hits.add(rect(0.0, m::TITLE_H, w, (h - m::TITLE_H).max(0.0)), Id::SheetDim);
        let card = c.sheet_at(l.card, veil);
        self.hits.add(card, Id::SheetCard);
        let Some(sheet) = self.sheet.as_ref() else { return };

        let pad = SPAD;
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
            SheetKind::Taken { names, .. } => {
                let what = match names.as_slice() {
                    [one] => s.fill(s.taken_one, &[one]),
                    more => s.fill(s.taken_many, &[&s.num(more.len() as u64)]),
                };
                (s.taken_title.to_string(), what, s.btn_keep_both)
            }
            SheetKind::Closing { label } => (s.closing_title.to_string(), label.clone(), s.btn_stop_close),
            SheetKind::Names(b) => (s.fill(s.batch_title, &[&many(b.items.len())]), String::new(), s.rename),
        };
        let inner = l.card.w - 2.0 * pad;
        c.text(&title, rect(l.card.x + pad, l.card.y + 20.0, inner, 24.0), Font::Large, t.t1, Align::Left);
        c.text(&subtitle, rect(l.card.x + pad, l.card.y + 46.0, inner, 18.0), Font::Small, t.t3, Align::Left);

        let mut hits: Vec<(Rect, Id)> = vec![];
        let hover = self.hover;
        let mut choices = |c: &mut Canvas, labels: &[&str], chosen: usize, ids: &[Id]| {
            let r = rect(l.choices.x, l.choices.y, c.choices_w(labels).min(l.choices.w), l.choices.h);
            let hot = ids.iter().position(|i| hover == Some(*i));
            hits.extend(c.choices(r, labels, chosen, hot, ids).into_iter().zip(ids.iter().copied()));
        };
        if let SheetKind::Lock { format, rar, .. } = &sheet.kind {
            // (RAR : seulement avec WinRAR)
            let n = if *rar { 3 } else { 2 };
            let chosen = [Format::Zip, Format::SevenZ, Format::Rar].iter().position(|f| f == format).unwrap_or(0);
            choices(c, &["ZIP", "7z", "RAR"][..n], chosen, &[Id::SheetZip, Id::Sheet7z, Id::SheetRar][..n]);
            let note = match (format, rar) {
                (Format::Rar, _) => s.pw_note_rar,
                (Format::SevenZ, _) => s.pw_note_7z,
                (Format::Zip, true) => s.pw_note_zip,
                (Format::Zip, false) => s.pw_note_no_rar,
            };
            c.text(note, rect(l.card.x + pad, l.choices.bottom() + 9.0, inner, 18.0), Font::Small, t.t3, Align::Left);
        }

        if let SheetKind::Names(b) = &sheet.kind {
            choices(c, &[s.batch_number, s.batch_replace], (b.way == Way::Replace) as usize, &[Id::BatchWay(0), Id::BatchWay(1)]);
            let fields: &[u8] = if b.way == Way::Number { &[0] } else { &[1, 2] };
            for (i, &k) in fields.iter().enumerate() {
                let (r, id, label) = (l.fields[i], Id::SheetField(k), batch_label(s, k));
                let lit = self.edit == Some(EditKind::Names(k));
                c.field(r, label, lit, St::new(hover == Some(id), false), &id);
                if !lit {
                    let text = &b.text[k as usize];
                    let (words, ink) = if text.is_empty() { (label, t.t3) } else { (text.as_str(), t.t1) };
                    c.text(words, l.text(i), Font::Body, ink, Align::Left);
                }
                hits.push((r, id));
            }
            // l'ancien nom, le nouveau ; en rouge ce qui empêche de renommer
            let list = l.list;
            c.fill_round(list, 10.0, t.fill.fade(0.5));
            c.clip(list.inset(1.0));
            let max = (b.items.len() as f32 * LINE - list.h).max(0.0);
            let scroll = b.scroll.min(max);
            let first = (scroll / LINE) as usize;
            let last = (((scroll + list.h) / LINE).ceil() as usize).min(b.items.len());
            let half = (list.w - 60.0) / 2.0;
            for i in first..last {
                let y = list.y + i as f32 * LINE - scroll;
                let (new, problem) = &b.plan[i];
                let old = b.old(i);
                c.text(&old, rect(list.x + 14.0, y, half, LINE), Font::Small, t.t3, Align::Left);
                let x = list.x + 14.0 + half + 8.0;
                c.icon(&icons::CHEVRON_RIGHT, rect(x, y + (LINE - 10.0) / 2.0, 10.0, 10.0), t.t4);
                let x = x + 20.0;
                let why = match problem {
                    Some(Problem::Taken) => s.batch_taken,
                    Some(Problem::Bad) => s.batch_bad,
                    None => "",
                };
                let ww = if why.is_empty() { 0.0 } else { c.text_width(why, Font::SmallBold) + 8.0 };
                let ink = match problem {
                    Some(_) => t.red,
                    None if *new == old => t.t3,
                    None => t.t1,
                };
                let room = list.right() - 14.0 - x;
                c.text(new, rect(x, y, (room - ww).max(20.0), LINE), Font::Small, ink, Align::Left);
                c.text(why, rect(x, y, room, LINE), Font::SmallBold, t.red, Align::Right);
            }
            c.scroll_bar(list, b.items.len() as f32 * LINE, scroll, St::default(), &"names");
            c.unclip();
            if b.moves().is_empty() {
                c.text(s.batch_none, rect(l.card.x + pad, l.card.bottom() - 24.0 - parts::BTN_H, inner, parts::BTN_H), Font::Small, t.t3, Align::Left);
            }
        } else if sheet.kind.has_field() {
            // le champ : le contrôle de saisie de Windows est posé par-dessus
            let name = if sheet.kind.is_secret() { s.pw_placeholder } else { s.sftp_placeholder };
            c.field(l.fields[0], name, true, St::default(), &Id::SheetField(0));
            hits.push((l.fields[0], Id::SheetField(0)));
            if sheet.kind.is_secret() {
                let label = if sheet.reveal { s.pw_hide } else { s.pw_show };
                c.btn(l.reveal, &Btn::new(label).tone(Tone::Ghost), self.st(Id::SheetReveal), &Id::SheetReveal);
                hits.push((l.reveal, Id::SheetReveal));
            }
            if let Some(error) = &sheet.error {
                c.text(error, rect(l.fields[0].x + 2.0, l.fields[0].bottom() + 6.0, inner, 18.0), Font::Small, t.red, Align::Left);
            }
        } else {
            // pas de champ : une ligne dit ce qui va se passer
            let line = match &sheet.kind {
                SheetKind::Upload { .. } => s.up_text,
                SheetKind::Risky { .. } => s.risky_text,
                SheetKind::HostKey { .. } => s.hostkey_text,
                SheetKind::Taken { .. } => s.taken_text,
                SheetKind::Closing { .. } => s.closing_text,
                _ => s.sftp_delete_text,
            };
            let mut y = l.card.y + 78.0;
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

        // les réponses, de gauche à droite dans l'ordre de Tab ; la principale au bout, rouge quand elle supprime
        let main = Btn::new(action);
        let main = if matches!(sheet.kind, SheetKind::Delete { .. }) { main.tone(Tone::Danger) } else { main.primary() };
        let mut buttons = vec![(Id::SheetCancel, Btn::new(s.btn_cancel), false)];
        if matches!(sheet.kind, SheetKind::Upload { .. } | SheetKind::Taken { .. }) {
            buttons.push((Id::SheetSkip, Btn::new(s.btn_skip), false));
            buttons.push((Id::SheetReplace, Btn::new(s.btn_replace), false));
        }
        let off = matches!(&sheet.kind, SheetKind::Names(b) if !b.ready());
        buttons.push((Id::SheetOk, main, off));
        for (r, id) in hits {
            self.hits.add(r, id);
        }
        let widths: Vec<f32> = buttons.iter().map(|(_, b, _)| c.btn_w(b).max(88.0)).collect();
        let gaps = 10.0 * (buttons.len() - 1) as f32;
        // (fenêtre étroite, langue longue : ils se partagent la place)
        let k = ((inner - gaps) / widths.iter().sum::<f32>()).min(1.0);
        let mut x = l.card.right() - pad - gaps - widths.iter().sum::<f32>() * k;
        let y = l.card.bottom() - 24.0 - parts::BTN_H;
        for ((id, b, off), w) in buttons.into_iter().zip(widths) {
            let st = self.st(id).off(off);
            self.button(c, rect(x, y, w * k, parts::BTN_H), &b, st, id);
            x += w * k + 10.0;
        }
    }
}

/// Le nom d'un champ de la boîte qui renomme plusieurs éléments.
fn batch_label(s: &Strings, k: u8) -> &'static str {
    [s.batch_name, s.batch_find, s.batch_with][k.min(2) as usize]
}

/// L'adresse tapée dans la boîte « Se connecter » : « utilisateur@hôte », avec ou sans « sftp:// » devant.
fn server_address(text: &str) -> Option<Location> {
    let text = text.trim();
    Location::parse_remote(text).or_else(|| Location::parse_remote(&format!("sftp://{text}")))
}
