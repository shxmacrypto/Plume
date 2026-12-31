//! Les boîtes de dialogue dessinées dans la fenêtre : ajouter ou régler un compte, écrire un message, confirmer.
//! Leurs champs partagent le champ de saisie de Windows que prête le kit : il se pose sur celui que l'on édite.

use super::{Action, App, Editing, Id, Item, K_ESCAPE, K_RETURN, K_TAB, Menu, TIMER_KEEP, text_of, view::LINK, words};
use mail_core::{
    check::{self, Checked, Step},
    discover::{self, Published},
    engine::Command,
    message::{self, Draft},
    net::Security,
    oauth,
    providers::{self, Kind},
    store::{self, Account, SignIn},
    trouble::Trouble,
};
use plume_ui::{
    Align, Btn, Canvas, Color, Cx, EditStyle, Font, Mods, Rect, Theme, icons,
    parts::{self, BTN_H, BTN_SMALL_H, FIELD_H, Tone, readable},
    rect,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

/// Où en est la connexion par la page de Microsoft.
pub enum OAuth {
    Idle,
    /// La page est ouverte dans le navigateur ; `cancel` arrête l'attente.
    Waiting {
        /// La page ouverte (les essais automatiques jouent le navigateur avec).
        #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
        url: String,
        cancel: Arc<AtomicBool>,
    },
    /// Connecté : le jeton qui sert à renouveler l'accès.
    Ready(String),
}

/// D'où part un message que l'on écrit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    New,
    Reply { all: bool },
    Forward,
}

pub struct AccountForm {
    /// Nom, adresse, mot de passe, serveur de réception, serveur d'envoi.
    pub fields: [String; 5],
    pub active: usize,
    pub error: Option<String>,
    /// Le compte que l'on règle (None : un nouveau).
    pub editing: Option<usize>,
    pub reveal: bool,
    /// Les serveurs ont été écrits à la main : on ne les devine plus à partir de l'adresse.
    pub own_servers: bool,
    /// Les champs des serveurs sont montrés, même quand le fournisseur est connu.
    pub servers_open: bool,
    /// Un compte Microsoft : la connexion par sa page, à la place du mot de passe.
    pub oauth: OAuth,
    /// Les deux serveurs sont en train d'être essayés (le numéro de cet essai).
    pub checking: Option<u64>,
    /// L'essai n'a pas pu se faire, faute de réseau : le compte peut être ajouté quand même.
    pub anyway: bool,
    /// Qui reçoit le courrier du domaine de l'adresse, d'après son DNS (domaine, fournisseur) ; et le domaine demandé.
    pub hosted: Option<(String, Kind)>,
    pub asked: String,
    /// Les réglages que le domaine publie : en train d'être cherchés ; trouvés, à accepter ; ou pas trouvés.
    pub lookup: LookUp,
}

/// Où en est la recherche des réglages publiés par un domaine.
pub enum LookUp {
    No,
    Waiting(String),
    Found(Published),
    Nothing,
}

impl AccountForm {
    pub fn domain(&self) -> String {
        providers::domain(&self.fields[1])
    }

    /// Le fournisseur du compte : celui de l'adresse, sinon celui des serveurs écrits, sinon celui que le DNS du
    /// domaine désigne (sauf si les serveurs ont été écrits à la main : c'est la personne qui sait).
    pub fn kind(&self) -> Kind {
        let domain = self.domain();
        match providers::of_domain(&domain) {
            Kind::Other => {}
            kind => return kind,
        }
        match self.fields[3].rsplit_once(':').map_or(Kind::Other, |(host, _)| providers::of_server(host)) {
            Kind::Other => {}
            kind => return kind,
        }
        match &self.hosted {
            Some((d, kind)) if *d == domain && !self.own_servers => *kind,
            _ => Kind::Other,
        }
    }

    /// Un compte Microsoft : la connexion se fait par sa page, pas par mot de passe.
    pub fn microsoft(&self) -> bool {
        self.kind() == Kind::Microsoft
    }

    /// Un compte Microsoft, que cette version ne sait pas ouvrir.
    pub fn blocked(&self) -> bool {
        self.microsoft() && oauth::microsoft().is_none()
    }

    /// Les deux champs des serveurs : inutiles tant que le fournisseur les donne, ou que l'adresse n'est pas écrite.
    pub fn shows_servers(&self) -> bool {
        !self.blocked() && (self.servers_open || (self.kind() == Kind::Other && !self.fields[3].is_empty()))
    }

    /// Le conseil du fournisseur, dans cette langue.
    pub fn advice(&self, lang: super::i18n::Lang) -> Option<words::Advice> {
        let kind = self.kind();
        if kind == Kind::Microsoft && !self.blocked() {
            return None;
        }
        let domain = self.domain();
        let elsewhere =
            (providers::of_domain(&domain) == Kind::Other && self.hosted.as_ref().is_some_and(|(d, k)| *d == domain && *k == kind)).then_some(domain);
        words::advice(lang, kind, elsewhere.as_deref())
    }
}

/// Un message gardé sur ce PC, au cas où la fenêtre se ferme avant qu'il parte ou qu'il soit rangé dans les brouillons.
pub const KEPT: &str = "unsent";
/// The name of a kept message that has left, when its file could not be written again to say so.
const LEFT: &str = "message-left.json";
/// Pièces jointes d'un message au plus : au-delà, la plupart des serveurs le refusent.
const FILES_MOST: u64 = 25 * 1024 * 1024;
/// Les champs de la boîte « Nouveau message » dans l'ordre de Tab : À, Cc, Cci, objet, texte.
const COMPOSE_ORDER: [usize; 5] = [0, 1, 4, 2, 3];
/// La place du nom « Cci » devant son champ.
const BCC_LABEL: f32 = 44.0;
/// Le bord des boîtes de dialogue.
const PAD: f32 = 24.0;

/// La couleur d'une boîte de dialogue du kit : celle sous ses champs de saisie.
pub fn sheet_color(t: &Theme) -> Color {
    if t.dark { Color::hex(0x2a2a2d) } else { Color::hex(0xfbfbfd) }
}

/// Le champ d'adresses où vont les adresses proposées : celui que l'on remplit (À, Cc ou Cci).
fn address_field(active: usize) -> usize {
    if active == 4 { 4 } else { active.min(1) }
}

/// What is on the disk of the message being written: its words, its files, "it may have left", its account, its draft, the
/// files it waits for.
pub type Mark = ([String; 5], u64, bool, usize, Option<(String, u32)>, Option<u64>);

/// Why a file was not attached.
enum Unread {
    TooBig,
    Failed,
}

/// A number that no other list of attached files has, in this run or a former one.
pub fn new_rev() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_micros() as u64);
    LAST.fetch_max(now, Ordering::Relaxed);
    LAST.fetch_add(1, Ordering::Relaxed)
}

pub struct ComposeForm {
    pub account: usize,
    /// À, Cc, objet, texte, Cci (la copie cachée, à côté de Cc).
    pub fields: [String; 5],
    /// Ce que contenait la boîte à l'ouverture (ou au dernier brouillon gardé) : y a-t-il du neuf à garder ?
    pub initial: [String; 5],
    pub initial_rev: u64,
    /// Le brouillon gardé sur le serveur que ce message remplacera : (dossier, numéro).
    pub draft: Option<(String, u32)>,
    /// Le brouillon est en route vers le serveur ; `close_after` : la boîte se ferme ensuite.
    pub saving: bool,
    pub close_after: bool,
    /// Le brouillon n'a pas pu être gardé : Annuler ferme maintenant sans le garder.
    pub discard: bool,
    pub active: usize,
    /// Pièces jointes : (nom, contenu).
    pub files: Vec<(String, Vec<u8>)>,
    /// Which files these are: another number each time one is added or taken away ([`new_rev`]).
    pub files_rev: u64,
    /// Files being read on another thread, to be attached: the number of this reading, and their names. The message neither
    /// leaves nor becomes a draft without them.
    pub arriving: Option<(u64, Vec<String>)>,
    pub error: Option<String>,
    /// Le message est en route : la boîte attend la réponse du serveur.
    pub sending: bool,
    /// A former send was cut before its last answer: the message may have arrived. It stays noted with it.
    pub doubt: bool,
    /// The files that could not be read back from the disk.
    pub lost: Vec<String>,
    pub in_reply_to: String,
    pub references: Vec<String>,
}

pub enum Confirm {
    RemoveAccount(usize),
    DeleteMessages {
        account: usize,
        folder: String,
        uids: Vec<u32>,
    },
    /// Une adresse web qui mérite d'être relue avant de l'ouvrir.
    OpenLink(String),
    /// Une pièce jointe qui peut lancer un programme.
    SaveAttachment(usize),
}

pub enum Sheet {
    Account(AccountForm),
    Compose(ComposeForm),
    /// La signature d'un compte, ajoutée sous les messages qu'il écrit.
    Signature {
        account: usize,
        text: String,
    },
    Confirm {
        title: String,
        text: String,
        action: String,
        what: Confirm,
        danger: bool,
    },
}

/// Les rectangles de la boîte ouverte, les mêmes pour le dessin et pour le champ de saisie.
#[derive(Default)]
pub struct SheetLay {
    pub card: Rect,
    pub fields: Vec<Rect>,
    /// La rangée de boutons du bas.
    pub foot: Rect,
    /// « Afficher » le mot de passe.
    pub extra: Rect,
    /// Le panneau du conseil (compte), vide s'il n'y en a pas ; et son bouton.
    pub notice: Rect,
    pub page: Rect,
    /// Là où se dit ce qui ne va pas, et (compte) d'où viennent les serveurs.
    pub error: Rect,
    pub servers: Rect,
    /// La ligne qui dit les serveurs connus, à la place de leurs champs (vide : les champs sont là).
    pub known: Rect,
}

/// « hôte:port » : le serveur et son port.
fn server(text: &str) -> Option<(String, u16)> {
    let (host, port) = text.trim().rsplit_once(':')?;
    let ok = !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    (ok && port.parse::<u16>().is_ok_and(|p| p > 0)).then(|| (host.to_ascii_lowercase(), port.parse().unwrap_or(0)))
}

/// La protection d'une connexion d'après son port : chiffrée dès le début sur le port prévu pour, sinon chiffrée
/// avant de s'identifier. Pendant les essais automatiques, PLUME_MAIL_TEST_SECURITY dit comment parler au serveur
/// d'essai de ce PC, quel que soit son port : « plain » (sans chiffrement) ou « tls ».
fn security(port: u16, encrypted: u16) -> Security {
    #[cfg(feature = "test-hook")]
    if let Ok(forced) = std::env::var("PLUME_MAIL_TEST_SECURITY") {
        return Security::parse(&forced);
    }
    if port == encrypted { Security::Tls } else { Security::StartTls }
}

impl App {
    // ───────────────────────── ouvrir une boîte ─────────────────────────

    /// La boîte « Ajouter un compte », ou les réglages du compte `editing`.
    pub fn ask_account(&mut self, editing: Option<usize>) {
        // the accounts are there, but cannot be read for now: adding one would write over them
        if self.no_accounts {
            return self.toast(words::accounts_unread(self.s).to_string());
        }
        self.end_edit();
        self.menu = None;
        let fields = match editing.and_then(|b| self.boxes.get(b)) {
            Some(mb) => {
                let a = &mb.account;
                [a.name.clone(), a.email.clone(), String::new(), format!("{}:{}", a.imap_host, a.imap_port), format!("{}:{}", a.smtp_host, a.smtp_port)]
            }
            None => Default::default(),
        };
        self.toast = None;
        self.sheet = Some(Sheet::Account(AccountForm {
            fields,
            active: 0,
            error: None,
            editing,
            reveal: false,
            own_servers: editing.is_some(),
            servers_open: false,
            oauth: OAuth::Idle,
            checking: None,
            anyway: false,
            hosted: None,
            asked: String::new(),
            lookup: LookUp::No,
        }));
        self.open_field(0, None);
    }

    /// La boîte « Nouveau message » : vide, ou préparée pour répondre au message ouvert ou le transférer.
    pub fn compose(&mut self, start: Start) {
        let s = self.s;
        let Some(account) = self.cur.as_ref().map(|c| c.0).or((!self.boxes.is_empty()).then_some(0)) else { return self.ask_account(None) };
        let mut form = ComposeForm::empty(account);
        let signature = self.signature_block(account);
        form.fields[3] = signature.clone();
        if start != Start::New {
            let Some(msg) = self.reading.as_ref().and_then(|r| r.message.as_ref()) else { return };
            let me = self.boxes[account].account.email.to_lowercase();
            let sum = &msg.summary;
            let who = if sum.from_name.is_empty() { sum.from.as_str() } else { sum.from_name.as_str() };
            // une très longue citation ralentirait l'écriture : ses 60 000 premiers caractères
            let cited: String = msg.text.chars().take(60_000).collect();
            let quoted = message::quote(&s.fill(s.wrote, &[who]), &self.date_text(sum.date, true), &cited);
            match start {
                Start::Reply { all } => {
                    let from = (sum.from_name.as_str(), sum.from.as_str());
                    (form.fields[0], form.fields[1]) = answer_to(&me, from, &msg.reply_to, &sum.to, &msg.cc, all);
                    form.fields[2] = message::subject_with("Re:", &sum.subject);
                    form.in_reply_to = sum.message_id.clone();
                    form.references = sum.references.clone();
                    form.active = 3;
                }
                _ => {
                    form.fields[2] = message::subject_with("Fwd:", &sum.subject);
                    // transférer, c'est aussi transmettre ce qui était joint
                    let r = self.reading.as_ref();
                    let raw = r.and_then(|r| self.store.body(&self.boxes.get(r.account)?.account.id, &r.folder, r.uid));
                    (form.files, form.lost) = files_of(raw.as_deref(), &msg.attachments);
                    form.error = self.what_is_wrong(&form);
                }
            }
            // la signature sous la réponse, le message cité en dessous
            form.fields[3] = format!("{signature}{quoted}");
        }
        form.initial = form.fields.clone();
        form.initial_rev = form.files_rev;
        let first = form.active;
        // pour répondre, on écrit au-dessus de la signature et du message cité ; un nouveau message commence par « À »
        self.open_compose(form, (first == 3).then_some((0, 0)));
    }

    /// Un autre programme (ou un autre lancement) demande d'écrire à quelqu'un : « mailto:ann@example.com?subject=... ».
    pub fn compose_to(&mut self, link: &str) {
        let Some(m) = message::mailto(link) else { return };
        if self.boxes.is_empty() {
            return match self.sheet {
                Some(_) => {}
                None => self.ask_account(None),
            };
        }
        // un message ou un compte en cours n'est jamais remplacé
        if self.sheet.is_some() {
            return self.toast(self.s.busy_writing.to_string());
        }
        let account = self.cur.as_ref().map_or(0, |c| c.0);
        let mut form = ComposeForm::empty(account);
        // la copie cachée d'un lien n'est jamais reprise : quelqu'un d'autre l'aurait choisie à votre place
        form.fields = [m.to, m.cc, m.subject, format!("{}{}", m.body, self.signature_block(account)), String::new()];
        // ce que le lien apporte ne compte pas comme écrit par la personne : fermer tout de suite ne garde rien
        form.initial = form.fields.clone();
        form.active = if form.fields[0].is_empty() { 0 } else { 3 };
        let first = form.active;
        self.open_compose(form, (first == 3).then_some((0, 0)));
    }

    /// Le menu des comptes qui peuvent écrire ce message.
    fn sender_menu(&mut self) {
        let Some(Sheet::Compose(f)) = self.sheet.as_ref() else { return };
        // un brouillon appartient aux Brouillons de son compte ; un envoi en cours ne change plus
        if self.boxes.len() < 2 || f.draft.is_some() || f.sending || f.saving {
            return;
        }
        let account = f.account;
        let items =
            self.boxes.iter().enumerate().map(|(b, mb)| Item { ticked: b == account, ..Item::new(mb.account.email.clone(), Action::Sender(b)) }).collect();
        let at = self.under(Id::From);
        // (le champ de saisie de Windows passerait devant le menu ; il revient quand le menu se ferme)
        self.end_edit();
        self.menu = Some(Menu::new(at, items));
    }

    /// Change le compte qui écrit, sa signature à la place de l'autre.
    pub fn set_sender(&mut self, new: usize) {
        let Some(Sheet::Compose(f)) = self.sheet.as_ref() else { return };
        let old = f.account;
        let (before, after) = (self.signature_block(old), self.signature_block(new));
        let Some(Sheet::Compose(f)) = self.sheet.as_mut() else { return };
        if new != old {
            f.account = new;
            for text in [&mut f.fields[3], &mut f.initial[3]] {
                if before.is_empty() && !text.contains("\n> ") {
                    text.push_str(&after);
                } else if !before.is_empty() {
                    *text = text.replacen(&before, &after, 1);
                }
            }
        }
        let active = f.active;
        self.contacts = self.boxes.get(new).map(|mb| self.store.contacts(&mb.account.id, &mb.account.email)).unwrap_or_default();
        self.open_field(active, None);
    }

    // ───────────────────────── un message gardé en attendant ─────────────────────────

    /// Garde sur ce PC le message en cours d'écriture ou d'envoi (la fenêtre se ferme, ou un peu de temps a passé).
    /// Rien à garder : ce qui l'était s'en va.
    /// False: it could not be written; it is said once, and the next try comes with `TIMER_KEEP`.
    pub fn keep_unsent(&mut self) -> bool {
        // (what was kept has not come back yet)
        if self.no_accounts {
            return true;
        }
        let dir = self.store.dir.join(KEPT);
        let free = self.set_aside();
        let keep = match self.sheet.as_ref() {
            Some(Sheet::Compose(f)) if f.sending || f.changed() => Some(f),
            _ => None,
        };
        let Some(f) = keep else {
            if std::mem::take(&mut self.kept).is_some() || (free && dir.exists()) {
                let _ = std::fs::remove_dir_all(&dir);
            }
            self.forget_behind();
            return true;
        };
        let mark: Mark = (f.fields.clone(), f.files_rev, f.sending || f.doubt, f.account, f.draft.clone(), f.arriving.as_ref().map(|a| a.0));
        if self.kept.as_ref() == Some(&mark) {
            return true;
        }
        let Some(mb) = self.boxes.get(f.account) else { return true };
        let done = free && keep_form(&dir, &mb.account.id, f, mark.2);
        if done {
            self.warned = false;
            self.kept = Some(mark);
            self.forget_behind();
        } else if !self.told_unsaved {
            self.toast(words::not_saved(self.s).to_string());
        }
        self.told_unsaved = !done;
        done
    }

    /// The message being written is kept (or no longer to be): the place it came back from is not needed.
    fn forget_behind(&mut self) {
        if let Some(dir) = self.behind.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// Au lancement : un message gardé la dernière fois revient dans sa boîte.
    pub fn bring_back_unsent(&mut self) {
        let dir = self.store.dir.join(KEPT);
        let kept = kept_form(&dir, |id| self.boxes.iter().position(|mb| mb.account.id == id));
        self.unread = kept.is_err();
        self.set_aside();
        let Ok(Some((mut form, sending))) = kept else { return };
        form.active = 3;
        form.doubt = sending;
        form.error = self.what_is_wrong(&form);
        form.count_as_written();
        let error = form.error.clone();
        self.open_compose(form, Some((0, 0)));
        if error.is_none() {
            self.toast(self.s.unsent_back.to_string());
        }
    }

    /// What the person must know of a message that comes back from the disk: it may have left, a file of it is missing.
    pub fn what_is_wrong(&self, f: &ComposeForm) -> Option<String> {
        let mut text = vec![];
        if f.doubt {
            text.push(self.s.maybe_sent.to_string());
        }
        if !f.lost.is_empty() {
            text.push(self.not_read(&f.lost));
        }
        (!text.is_empty()).then(|| text.join(" "))
    }

    /// These files could not be read.
    fn not_read(&self, names: &[String]) -> String {
        names.iter().map(|name| self.s.fill(self.s.attach_failed, &[name])).collect::<Vec<_>>().join(" ")
    }

    /// Ouvre la page de Microsoft dans le navigateur et attend qu'il revienne (sur un autre fil) ; un second clic
    /// pendant l'attente l'annule.
    fn sign_in(&mut self, cx: &mut Cx) {
        let s = self.s;
        let Some(Sheet::Account(f)) = self.sheet.as_mut() else { return };
        if let OAuth::Waiting { cancel, .. } = &f.oauth {
            cancel.store(true, Ordering::Relaxed);
            f.oauth = OAuth::Idle;
            return;
        }
        let Some(provider) = oauth::microsoft() else { return };
        let email = f.fields[1].trim().to_string();
        if message::addresses(&email).len() != 1 {
            return self.sheet_error(s.account_bad_email);
        }
        let pending = match oauth::begin(&provider, &email) {
            Ok(p) => p,
            Err(e) => return self.sheet_error(&e.to_string()),
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let url = pending.url.clone();
        f.oauth = OAuth::Waiting { url: url.clone(), cancel: cancel.clone() };
        f.error = None;
        self.open_url(url, cx);
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let result = oauth::finish(&provider, pending, Duration::from_secs(600), &cancel);
            sender.send(move |h, cx| {
                if let Some(app) = h.as_any().downcast_mut::<App>() {
                    app.signed_in(result);
                    cx.repaint();
                }
            });
        });
    }

    /// Le navigateur est revenu (ou la connexion a échoué, ou a été annulée).
    fn signed_in(&mut self, result: Result<oauth::Tokens, String>) {
        let Some(Sheet::Account(f)) = self.sheet.as_mut() else { return };
        if !matches!(f.oauth, OAuth::Waiting { .. }) {
            return;
        }
        match result {
            Ok(tokens) if !tokens.refresh.is_empty() => {
                f.oauth = OAuth::Ready(tokens.refresh);
                f.error = None;
            }
            Ok(_) => {
                f.oauth = OAuth::Idle;
                f.error = Some("Microsoft gave no lasting sign-in (offline_access).".into());
            }
            Err(why) if why == "cancelled" => f.oauth = OAuth::Idle,
            Err(why) => {
                f.oauth = OAuth::Idle;
                f.error = Some(why);
            }
        }
        // le navigateur a pris la place : la fenêtre revient au premier plan (pas pendant les essais automatiques)
        if std::env::var_os("PLUME_MAIL_NOACTIVATE").is_none() {
            self.win.bring_to_front();
        }
    }

    /// Ferme la boîte ouverte. Un message commencé n'est pas perdu : il part dans les brouillons du serveur, et la
    /// boîte se ferme quand il y est.
    pub fn close_sheet(&mut self) {
        // files are still being read: this stops waiting for them, and says that they are not there
        if let Some(Sheet::Compose(f)) = self.sheet.as_mut()
            && let Some((_, names)) = f.arriving.take()
        {
            let text = self.not_read(&names);
            return self.sheet_error(&text);
        }
        if let Some(Sheet::Compose(f)) = self.sheet.as_ref()
            && !f.sending
            && !f.discard
            && f.changed()
        {
            if !f.saving {
                self.save_draft(true);
            }
            return self.win.repaint();
        }
        // les serveurs sont en train d'être essayés : on arrête l'essai, la boîte reste
        if let Some(Sheet::Account(f)) = self.sheet.as_mut()
            && f.checking.take().is_some()
        {
            let active = f.active;
            return self.open_field(active, None);
        }
        // un message qui part ne se ferme pas : on ne saurait plus s'il est parti
        if matches!(self.sheet.as_ref(), Some(Sheet::Compose(f)) if f.sending || f.saving) {
            return;
        }
        // une connexion Microsoft en attente s'arrête avec la boîte
        if let Some(Sheet::Account(AccountForm { oauth: OAuth::Waiting { cancel, .. }, .. })) = self.sheet.as_ref() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.sheet = None;
        self.suggest.clear();
        self.end_edit();
        self.keep_unsent();
        self.win.repaint();
    }

    /// Le bloc de signature d'un compte, à mettre sous le texte (vide : pas de signature).
    fn signature_block(&self, account: usize) -> String {
        let sig = self.boxes.get(account).map(|mb| mb.account.signature.trim_end().to_string()).unwrap_or_default();
        if sig.is_empty() { String::new() } else { format!("\n\n-- \n{sig}") }
    }

    /// Reprend le brouillon ouvert (dans le dossier « Brouillons ») dans la boîte « Nouveau message ».
    pub fn edit_draft(&mut self) {
        let Some(r) = self.reading.as_ref() else { return };
        let Some(msg) = r.message.as_ref() else { return };
        let (account, folder, uid) = (r.account, r.folder.clone(), r.uid);
        let sum = &msg.summary;
        let mut references = sum.references.clone();
        let in_reply_to = references.pop().unwrap_or_default();
        // les pièces jointes du brouillon repartent avec lui
        let raw = self.boxes.get(account).and_then(|mb| self.store.body(&mb.account.id, &folder, uid));
        let (files, missing) = files_of(raw.as_deref(), &msg.attachments);
        if !missing.is_empty() {
            // (kept again, the draft would replace the one on the server, and they would be gone)
            let text = self.not_read(&missing);
            return self.toast(text);
        }
        let fields = [sum.to.clone(), msg.cc.clone(), sum.subject.clone(), msg.text.clone(), msg.bcc.clone()];
        let rev = new_rev();
        let form = ComposeForm {
            initial: fields.clone(),
            initial_rev: rev,
            files_rev: rev,
            fields,
            active: 3,
            files,
            in_reply_to,
            references,
            draft: Some((folder, uid)),
            ..ComposeForm::empty(account)
        };
        self.open_compose(form, Some((0, 0)));
    }

    /// Ouvre la boîte « Nouveau message » préparée, le curseur dans son champ actif.
    pub fn open_compose(&mut self, form: ComposeForm, select: Option<(usize, usize)>) {
        let first = form.active;
        self.contacts = self.boxes.get(form.account).map(|mb| self.store.contacts(&mb.account.id, &mb.account.email)).unwrap_or_default();
        self.suggest.clear();
        self.end_edit();
        self.menu = None;
        self.toast = None;
        self.sheet = Some(Sheet::Compose(form));
        self.win.timer(TIMER_KEEP, Some(15_000));
        self.open_field(first, select);
    }

    /// La boîte de la signature d'un compte.
    pub fn ask_signature(&mut self, account: usize) {
        let Some(mb) = self.boxes.get(account) else { return };
        let text = mb.account.signature.clone();
        self.end_edit();
        self.menu = None;
        self.sheet = Some(Sheet::Signature { account, text });
        self.open_field(0, None);
    }

    /// Garde le message en cours dans les brouillons du serveur. `close` : la boîte se ferme une fois qu'il y est.
    pub fn save_draft(&mut self, close: bool) {
        let Some(Sheet::Compose(f)) = self.sheet.as_ref() else { return };
        if !f.settled() {
            return;
        }
        let Some(mb) = self.boxes.get(f.account) else { return };
        let draft = f.to_send(&mb.account);
        mb.engine.send(Command::SaveDraft { draft: Box::new(draft), replace: f.draft.clone() });
        if let Some(Sheet::Compose(f)) = self.sheet.as_mut() {
            f.saving = true;
            f.close_after = close;
            f.error = None;
        }
        self.suggest.clear();
        self.end_edit();
    }

    /// Le serveur a gardé le brouillon (ou pas).
    pub fn on_draft_saved(&mut self, account: usize, result: Result<(String, Option<u32>), Trouble>) {
        let s = self.s;
        let kind = self.boxes.get(account).map_or(Kind::Other, |mb| mb.account.kind());
        let result = result.map_err(|why| words::trouble(s, &why, kind));
        let Some(Sheet::Compose(f)) = self.sheet.as_mut().filter(|sheet| matches!(sheet, Sheet::Compose(f) if f.saving)) else {
            // la boîte n'est plus là : on dit seulement ce qu'il en est
            match result {
                Ok(_) => self.toast(s.draft_saved.to_string()),
                Err(why) => self.toast(s.fill(s.draft_failed, &[&why])),
            }
            return;
        };
        f.saving = false;
        match result {
            Ok((folder, uid)) => {
                f.draft = uid.map(|u| (folder, u));
                f.initial = f.fields.clone();
                f.initial_rev = f.files_rev;
                if f.close_after {
                    self.sheet = None;
                    self.end_edit();
                } else {
                    let active = f.active;
                    self.open_field(active, None);
                }
                self.keep_unsent();
                self.toast(s.draft_saved.to_string());
            }
            Err(why) => {
                // rien n'est perdu : la boîte reste ouverte ; Annuler une seconde fois ferme sans garder
                f.error = Some(format!("{} {}", s.fill(s.draft_failed, &[&why]), if f.close_after { s.draft_discard } else { "" }).trim().to_string());
                f.discard = f.close_after;
                let active = f.active;
                self.open_field(active, None);
            }
        }
    }

    /// Les adresses connues qui commencent comme ce que l'on tape dans le champ d'adresse `i`.
    fn update_suggestions(&mut self, i: usize) {
        self.suggest.clear();
        self.suggest_at = 0;
        let Some(Sheet::Compose(f)) = self.sheet.as_ref() else { return };
        if !matches!(i, 0 | 1 | 4) {
            return;
        }
        let text = &f.fields[i];
        let typed = text[message::last_person(text)..].trim().trim_start_matches('"');
        if typed.chars().count() < 2 {
            return;
        }
        let already: Vec<String> = message::addresses_lenient(text).into_iter().map(|a| a.to_lowercase()).collect();
        self.suggest = mail_core::store::matching(&self.contacts, typed, 12)
            .into_iter()
            .filter(|c| !already.contains(&c.email.to_lowercase()) || c.email.eq_ignore_ascii_case(typed))
            .filter(|c| !c.email.eq_ignore_ascii_case(typed))
            .take(5)
            .cloned()
            .collect();
    }

    /// Met l'adresse proposée `k` à la place de ce qui était en train d'être tapé.
    fn accept_suggestion(&mut self, k: usize) {
        let Some(c) = self.suggest.get(k).cloned() else { return };
        let Some(Sheet::Compose(f)) = self.sheet.as_mut() else { return };
        let i = address_field(f.active);
        let text = &f.fields[i];
        let before = text[..message::last_person(text)].trim_end();
        let who = message::person(&c.name, &c.email);
        f.fields[i] = if before.is_empty() { format!("{who}, ") } else { format!("{before} {who}, ") };
        self.suggest.clear();
        self.open_field(i, None);
    }

    // ───────────────────────── les champs ─────────────────────────

    pub fn sheet_lay(&self) -> Option<SheetLay> {
        let (w, h) = (self.lay.w, self.lay.h);
        Some(match self.sheet.as_ref()? {
            Sheet::Account(f) => {
                let cw = 540.0f32.min(w - 32.0).max(320.0);
                let inner = cw - 2.0 * PAD;
                let advice = f.advice(self.s.lang);
                let (notice_h, page) = match &advice {
                    Some(a) => {
                        let title = f.error.as_deref().unwrap_or(&a.title);
                        let h = match &self.measured {
                            Some((text, width, h)) if *text == format!("{title}\n{}", a.steps) && *width == inner => *h,
                            // avant d'être mesuré (au premier dessin) : sa hauteur à peu près, d'après ses lignes
                            _ => {
                                let lines = |t: &str, chars: f32| t.lines().map(|l| (l.chars().count() as f32 / chars).ceil().max(1.0)).sum::<f32>();
                                lines(title, (inner - 32.0) / 6.9) * 18.0 + 4.0 + lines(a.steps, (inner - 32.0) / 5.4) * 16.0
                            }
                        };
                        if a.button.is_empty() { (12.0 + h + 14.0, false) } else { (12.0 + h + 10.0 + BTN_H + 14.0, true) }
                    }
                    None => (0.0, false),
                };
                let (blocked, open) = (f.blocked(), f.shows_servers());
                // nom et adresse ; conseil ; mot de passe ; serveurs (ou la ligne qui les dit) ; ce qui ne va pas ; boutons
                let error_h = if f.error.is_some() && advice.is_none() { 42.0 } else { 0.0 };
                let source_h = if open && advice.is_none() { 28.0 } else { 0.0 };
                let known_h = if !blocked && !open && !f.fields[3].is_empty() { 30.0 } else { 0.0 };
                let gap = if notice_h > 0.0 { 14.0 } else { 0.0 };
                let body = 62.0 + notice_h + gap + if blocked { 0.0 } else { 62.0 } + if open { 62.0 } else { known_h } + source_h + error_h;
                let ch = 84.0 + body + 12.0 + BTN_H + PAD;
                let card = rect(((w - cw) / 2.0).round(), ((h - ch) * 0.4).round().max(6.0), cw, ch);
                let x = card.x + PAD;
                let half = ((inner - 12.0) / 2.0).floor();
                let mut y = card.y + 84.0;
                let field = |x: f32, y: f32, w: f32| rect(x, y + 18.0, w, FIELD_H);
                let mut fields = vec![field(x, y, half), field(x + half + 12.0, y, inner - half - 12.0)];
                y += 62.0;
                let notice = rect(x, y, inner, notice_h);
                y += notice_h + gap;
                fields.push(if blocked { Rect::default() } else { field(x, y, inner) });
                y += if blocked { 0.0 } else { 62.0 };
                if open {
                    fields.extend([field(x, y, half), field(x + half + 12.0, y, inner - half - 12.0)]);
                    y += 62.0;
                } else {
                    fields.extend([Rect::default(); 2]);
                }
                let known = rect(x, y - 6.0, inner, known_h);
                y += known_h;
                let servers = rect(x, y - 6.0, inner, source_h);
                y += source_h;
                let error = rect(x, y, inner, error_h);
                let extra = if blocked { Rect::default() } else { rect(fields[2].right() - 95.0, fields[2].y + 3.0, 92.0, BTN_SMALL_H) };
                let page = if page { rect(notice.x + 14.0, notice.bottom() - 14.0 - BTN_H, 10.0, BTN_H) } else { Rect::default() };
                SheetLay { card, fields, foot: foot_of(card), extra, notice, page, error, servers, known }
            }
            Sheet::Compose(f) => {
                let (cw, ch) = ((w - 64.0).clamp(320.0, 760.0), (h - 48.0).clamp(300.0, 680.0));
                let card = rect(((w - cw) / 2.0).round(), ((h - ch) / 2.0).round().max(6.0), cw, ch);
                let label = 70.0;
                let mut fields: Vec<Rect> =
                    (0..3).map(|i| rect(card.x + PAD + label, card.y + 62.0 + i as f32 * 42.0, cw - 2.0 * PAD - label, FIELD_H)).collect();
                // Cc et Cci se partagent leur ligne : Cc à gauche, Cci (son nom devant) à droite
                let cc = fields[1];
                let half = ((cc.w - 12.0 - BCC_LABEL) / 2.0).floor();
                fields[1].w = half;
                let bcc = rect(cc.x + half + 12.0 + BCC_LABEL, cc.y, cc.w - half - 12.0 - BCC_LABEL, cc.h);
                let foot = foot_of(card);
                let top = card.y + 62.0 + 3.0 * 42.0 + 4.0;
                // sous le texte : les fichiers joints et ce qui ne va pas, s'il y en a
                let below = if f.files.is_empty() { 0.0 } else { 36.0 } + if f.error.is_some() { 40.0 } else { 0.0 } + 14.0;
                fields.push(rect(card.x + PAD, top, cw - 2.0 * PAD, (foot.y - below - top).max(40.0)));
                fields.push(bcc);
                SheetLay { card, fields, foot, ..SheetLay::default() }
            }
            Sheet::Signature { .. } => {
                let (cw, ch) = (520.0f32.min(w - 32.0).max(280.0), 320.0);
                let card = rect(((w - cw) / 2.0).round(), ((h - ch) * 0.4).round().max(6.0), cw, ch);
                let foot = foot_of(card);
                let field = rect(card.x + PAD, card.y + 80.0, cw - 2.0 * PAD, (foot.y - 16.0 - card.y - 80.0).max(60.0));
                SheetLay { card, fields: vec![field], foot, ..SheetLay::default() }
            }
            Sheet::Confirm { text, .. } => {
                let cw = 460.0f32.min(w - 32.0).max(260.0);
                let inner = cw - 2.0 * PAD;
                let h_text = match &self.measured {
                    Some((of, width, h)) if of == text && *width == inner => *h,
                    _ => text.lines().map(|l| (l.chars().count() as f32 / (inner / 7.0)).ceil().max(1.0)).sum::<f32>() * 18.0,
                };
                let ch = 60.0 + h_text + 24.0 + BTN_H + PAD;
                let card = rect(((w - cw) / 2.0).round(), ((h - ch) * 0.4).round().max(6.0), cw, ch);
                SheetLay { card, foot: foot_of(card), ..SheetLay::default() }
            }
        })
    }

    /// La zone où se pose le champ de saisie pour le champ `i` de la boîte ouverte, et son style.
    fn field_box(&self, i: usize) -> Option<(Rect, EditStyle, String)> {
        let l = self.sheet_lay()?;
        let s = self.s;
        Some(match self.sheet.as_ref()? {
            Sheet::Account(f) => {
                let secret = i == 2;
                let hint = match i {
                    1 => s.email_placeholder,
                    2 if f.editing.is_some() => s.password_keep,
                    _ => "",
                };
                let mut area = text_of(*l.fields.get(i)?);
                if f.checking.is_some() || l.fields[i].w <= 0.0 {
                    return None;
                }
                if secret {
                    area.w -= l.extra.w + 6.0;
                }
                (area, self.edit_style(hint, secret && !f.reveal, false), f.fields[i].clone())
            }
            Sheet::Compose(f) => {
                let body = i == 3;
                if f.sending || f.saving {
                    return None;
                }
                let area = if body { l.fields.get(i)?.inset(8.0) } else { text_of(*l.fields.get(i)?) };
                (area, self.edit_style(if body { s.body_placeholder } else { "" }, false, body), f.fields.get(i)?.clone())
            }
            Sheet::Signature { text, .. } => (l.fields.first()?.inset(8.0), self.edit_style(s.signature_placeholder, false, true), text.clone()),
            Sheet::Confirm { .. } => return None,
        })
    }

    /// Pose le champ de saisie sur le champ `i`. `select` : où mettre le curseur (None : à la fin).
    pub fn open_field(&mut self, i: usize, select: Option<(usize, usize)>) {
        // un compte Microsoft n'a pas de mot de passe à taper : on passe au champ d'à côté
        // (et un compte Microsoft pas pris en charge n'a que son nom et son adresse)
        if let Some(Sheet::Account(f)) = self.sheet.as_ref() {
            if i >= 2 && f.blocked() {
                return self.open_field(if f.active == 0 { 1 } else { 0 }, None);
            }
            if i == 2 && f.microsoft() {
                let next = if f.active == 3 { 1 } else { 3 };
                return self.open_field(next, None);
            }
            if i >= 3 && !f.shows_servers() {
                // les serveurs étaient seulement dits : leurs champs s'ouvrent
                if let Some(Sheet::Account(f)) = self.sheet.as_mut() {
                    f.servers_open = true;
                }
                return self.open_field(i, select);
            }
            if f.active == 1 && i != 1 {
                self.ask_domain();
            }
        }
        let Some((area, mut style, text)) = self.field_box(i) else { return self.win.repaint() };
        style.select = select;
        self.suggest.clear();
        match self.sheet.as_mut() {
            Some(Sheet::Account(f)) => f.active = i,
            Some(Sheet::Compose(f)) => f.active = i,
            _ => {}
        }
        self.edit = Some(Editing::Field(i));
        self.win.edit_show(area, &text, &style);
        self.win.repaint();
    }

    /// La fenêtre a changé de taille : le champ ouvert suit sa case.
    pub fn place_edit(&mut self) {
        match self.edit {
            Some(Editing::Field(i)) => {
                if let Some((area, ..)) = self.field_box(i) {
                    self.win.edit_place(area);
                }
            }
            Some(Editing::Search) => self.win.edit_place(self.lay.search_text),
            None => {}
        }
    }

    pub fn field_changed(&mut self, i: usize, text: String) {
        match self.sheet.as_mut() {
            Some(Sheet::Account(f)) => {
                (f.error, f.anyway) = (None, false);
                match i {
                    // les serveurs se devinent à partir de l'adresse, tant qu'on ne les a pas écrits soi-même
                    1 if !f.own_servers => {
                        let guess = Account::guess("", &text);
                        let known = text.contains('@') && text.rsplit_once('@').is_some_and(|(_, d)| d.contains('.'));
                        f.fields[3] = if known { format!("{}:{}", guess.imap_host, guess.imap_port) } else { String::new() };
                        f.fields[4] = if known { format!("{}:{}", guess.smtp_host, guess.smtp_port) } else { String::new() };
                    }
                    3 | 4 => f.own_servers = true,
                    _ => {}
                }
                if i == 1 {
                    f.lookup = LookUp::No;
                }
                if let Some(field) = f.fields.get_mut(i) {
                    *field = text;
                }
                // le conseil ou les serveurs apparaissent ou s'en vont : la boîte change de taille sous le champ
                self.place_edit();
            }
            Some(Sheet::Compose(f)) => {
                f.error = None;
                f.discard = false;
                if let Some(field) = f.fields.get_mut(i) {
                    *field = text;
                }
                self.update_suggestions(i);
            }
            Some(Sheet::Signature { text: sig, .. }) => *sig = text,
            _ => {}
        }
    }

    /// Une touche que le champ de saisie laisse à la boîte : Tab, Entrée, Échap.
    pub fn field_key(&mut self, vk: u16, mods: Mods, cx: &mut Cx) {
        // des adresses proposées : les flèches les parcourent, Entrée ou Tab prend celle choisie, Échap les cache
        if !self.suggest.is_empty() && !mods.ctrl {
            let n = self.suggest.len();
            match vk {
                super::K_DOWN => self.suggest_at = (self.suggest_at + 1) % n,
                super::K_UP => self.suggest_at = (self.suggest_at + n - 1) % n,
                K_RETURN | K_TAB => self.accept_suggestion(self.suggest_at),
                K_ESCAPE => self.suggest.clear(),
                _ => {}
            }
            return self.win.repaint();
        }
        // l'ordre des champs à l'écran : celui de la boîte « Nouveau message » n'est pas celui de leurs numéros
        let (order, active): (&[usize], usize) = match self.sheet.as_ref() {
            Some(Sheet::Account(f)) if !f.shows_servers() => (&[0, 1, 2], f.active),
            Some(Sheet::Account(f)) => (&[0, 1, 2, 3, 4], f.active),
            Some(Sheet::Compose(f)) => (&COMPOSE_ORDER, f.active),
            Some(Sheet::Signature { .. }) => (&[0], 0),
            _ => return,
        };
        let (count, at) = (order.len(), order.iter().position(|&i| i == active).unwrap_or(0));
        match vk {
            K_ESCAPE => self.close_sheet(),
            // au bout des champs, Tab passe aux boutons de la boîte (le kit s'en charge) ; aussi avant le premier
            K_TAB if mods.shift && at > 0 => self.open_field(order[at - 1], None),
            K_TAB if !mods.shift && at + 1 < count => self.open_field(order[at + 1], None),
            // Ctrl+Entrée valide de partout ; Entrée passe au champ suivant, et valide sur le dernier
            K_RETURN if mods.ctrl || at + 1 == count || self.enter_is_enough(active) => self.sheet_ok(cx),
            K_RETURN => self.open_field(order[at + 1], None),
            _ => {}
        }
    }

    pub fn sheet_click(&mut self, id: Id, cx: &mut Cx) {
        match id {
            Id::SheetCancel => return self.close_sheet(),
            Id::SheetOk => return self.sheet_ok(cx),
            Id::Field(i) => return self.open_field(i, None),
            Id::SignIn => return self.sign_in(cx),
            Id::From => return self.sender_menu(),
            Id::Servers => return self.open_field(3, None),
            Id::Page => {
                if let Some(Sheet::Account(f)) = self.sheet.as_ref()
                    && let Some(page) = f.kind().page()
                {
                    self.open_url(page.to_string(), cx);
                }
            }
            Id::LookUp => return self.look_up(),
            Id::UseFound => return self.use_found(),
            Id::SheetAnyway => return self.add_anyway(),
            Id::SheetReveal => {
                if let Some(Sheet::Account(f)) = self.sheet.as_mut() {
                    f.reveal = !f.reveal;
                    if f.active == 2 {
                        self.win.edit_mask(!f.reveal);
                    }
                }
            }
            Id::Attach => {
                let (hwnd, title) = (self.win.hwnd, self.s.attach_title);
                cx.after(move |win| {
                    let picked = plume_ui::dialogs::pick_files(hwnd, title);
                    win.with(|h, _| {
                        if let Some(app) = h.as_any().downcast_mut::<App>() {
                            app.attach(picked);
                        }
                    });
                    win.repaint();
                });
            }
            Id::SaveDraft => return self.save_draft(false),
            Id::Suggest(k) => return self.accept_suggestion(k),
            Id::Chip(i) => {
                if let Some(Sheet::Compose(f)) = self.sheet.as_mut()
                    && i < f.files.len()
                    && !f.sending
                    && !f.saving
                {
                    f.files.remove(i);
                    (f.files_rev, f.discard) = (new_rev(), false);
                }
            }
            _ => {}
        }
        self.win.edit_focus();
        self.win.repaint();
    }

    /// Joint des fichiers, lus tout de suite : le message part avec ce qu'ils contiennent maintenant. They are read on another
    /// thread: one can be on a slow network drive, or only online.
    fn attach(&mut self, paths: Vec<PathBuf>) {
        // (the dialog of Windows has taken the keyboard)
        self.win.edit_focus();
        // (or it closed after the message had left)
        let Some(Sheet::Compose(f)) = self.sheet.as_mut().filter(|sheet| matches!(sheet, Sheet::Compose(f) if f.settled())) else { return };
        if paths.is_empty() {
            return;
        }
        let (number, already, sender) = (new_rev(), f.size(), self.win.sender());
        f.arriving = Some((number, paths.iter().map(|p| file_name(p)).collect()));
        std::thread::spawn(move || {
            let read = read_files(&paths, already);
            sender.send(move |h, cx| {
                if let Some(app) = h.as_any().downcast_mut::<App>() {
                    app.attached(number, read);
                    cx.repaint();
                }
            });
        });
        self.win.repaint();
    }

    /// The files asked for are read, or not.
    fn attached(&mut self, number: u64, read: Vec<(String, Result<Vec<u8>, Unread>)>) {
        let s = self.s;
        // (nobody waits for them any more: another message, or "Cancel")
        let Some(Sheet::Compose(f)) =
            self.sheet.as_mut().filter(|sheet| matches!(sheet, Sheet::Compose(f) if f.arriving.as_ref().is_some_and(|a| a.0 == number)))
        else {
            return;
        };
        f.arriving = None;
        for (name, data) in read {
            match data {
                Ok(data) => {
                    f.files.push((name, data));
                    (f.files_rev, f.discard) = (new_rev(), false);
                }
                Err(why) => f.error = Some(s.fill(if matches!(why, Unread::TooBig) { s.attach_big } else { s.attach_failed }, &[&name])),
            }
        }
    }

    /// Entrée sur le mot de passe suffit quand les serveurs sont déjà là.
    fn enter_is_enough(&self, active: usize) -> bool {
        matches!(self.sheet.as_ref(), Some(Sheet::Account(f)) if active == 2 && server(&f.fields[3]).is_some() && server(&f.fields[4]).is_some())
    }

    // ───────────────────────── trouver les serveurs ─────────────────────────

    /// Demande au DNS (sur un autre fil) qui reçoit le courrier du domaine de l'adresse, quand on ne le connaît pas :
    /// une entreprise chez Microsoft 365, Google, Apple...
    fn ask_domain(&mut self) {
        let Some(Sheet::Account(f)) = self.sheet.as_mut() else { return };
        let domain = f.domain();
        if domain.is_empty() || f.asked == domain || providers::of_domain(&domain) != Kind::Other || message::addresses(&f.fields[1]).len() != 1 {
            return;
        }
        f.asked = domain.clone();
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let kind = providers::of_mx(&discover::mx(&domain));
            sender.send(move |h, cx| {
                if let Some(app) = h.as_any().downcast_mut::<App>() {
                    app.domain_answered(domain, kind);
                    cx.repaint();
                }
            });
        });
    }

    fn domain_answered(&mut self, domain: String, kind: Kind) {
        let Some(Sheet::Account(f)) = self.sheet.as_mut() else { return };
        // l'adresse a pu changer entre-temps ; des serveurs écrits à la main restent
        if f.domain() != domain || kind == Kind::Other || f.own_servers {
            return;
        }
        f.hosted = Some((domain, kind));
        if let Some(known) = kind.servers() {
            f.fields[3] = format!("{}:{}", known.imap.0, known.imap.1);
            f.fields[4] = format!("{}:{}", known.smtp.0, known.smtp.1);
        }
        self.refresh_fields();
    }

    /// Les champs ont changé d'eux-mêmes, ou la boîte de taille : le champ ouvert suit.
    fn refresh_fields(&mut self) {
        let (active, gone) = match self.sheet.as_ref() {
            Some(Sheet::Account(f)) if f.checking.is_none() => (f.active, f.active >= 2 && (f.blocked() || (f.active == 2 && f.microsoft()))),
            _ => return,
        };
        self.open_field(if gone { 1 } else { active }, None);
    }

    /// Cherche les réglages que le domaine publie à sa propre adresse, en HTTPS (sur un autre fil).
    fn look_up(&mut self) {
        let Some(Sheet::Account(f)) = self.sheet.as_mut() else { return };
        let domain = f.domain();
        if domain.is_empty() || matches!(f.lookup, LookUp::Waiting(_)) {
            return;
        }
        f.lookup = LookUp::Waiting(domain.clone());
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let found = discover::autoconfig(&domain);
            sender.send(move |h, cx| {
                if let Some(app) = h.as_any().downcast_mut::<App>()
                    && let Some(Sheet::Account(f)) = app.sheet.as_mut()
                    && matches!(&f.lookup, LookUp::Waiting(d) if *d == domain)
                    && f.domain() == domain
                {
                    f.lookup = found.map_or(LookUp::Nothing, LookUp::Found);
                    cx.repaint();
                }
            });
        });
        self.win.repaint();
    }

    /// Les réglages trouvés conviennent : ils remplissent les deux champs.
    fn use_found(&mut self) {
        let Some(Sheet::Account(f)) = self.sheet.as_mut() else { return };
        if let LookUp::Found(p) = std::mem::replace(&mut f.lookup, LookUp::No) {
            f.fields[3] = format!("{}:{}", p.imap.0, p.imap.1);
            f.fields[4] = format!("{}:{}", p.smtp.0, p.smtp.1);
            f.own_servers = true;
        }
        self.refresh_fields();
    }

    // ───────────────────────── valider ─────────────────────────

    pub fn sheet_error(&mut self, text: &str) {
        match self.sheet.as_mut() {
            Some(Sheet::Account(f)) => f.error = Some(text.to_string()),
            Some(Sheet::Compose(f)) => f.error = Some(text.to_string()),
            _ => {}
        }
        self.win.edit_focus();
        self.win.repaint();
    }

    /// Les réglages écrits dans la boîte du compte, et son mot de passe (vide : celui déjà gardé). None : il manque
    /// quelque chose, et c'est dit.
    fn account_written(&mut self) -> Option<(Account, String, Option<usize>)> {
        let s = self.s;
        let Some(Sheet::Account(f)) = self.sheet.as_ref() else { return None };
        let [name, email, password, imap, smtp] = f.fields.clone();
        let (kind, editing, microsoft) = (f.kind(), f.editing, f.microsoft());
        let token = match &f.oauth {
            OAuth::Ready(token) => Some(token.clone()),
            _ => None,
        };
        let email = email.trim().to_string();
        if message::addresses(&email).len() != 1 {
            self.sheet_error(s.account_bad_email);
            return None;
        }
        if f.blocked() {
            return None;
        }
        if self.boxes.iter().enumerate().any(|(b, mb)| Some(b) != editing && mb.account.email.eq_ignore_ascii_case(&email)) {
            self.sheet_error(s.account_twice);
            return None;
        }
        let (Some((imap_host, imap_port)), Some((smtp_host, smtp_port))) = (server(&imap), server(&smtp)) else {
            self.sheet_error(s.account_bad_server);
            return None;
        };
        let mut account = Account::guess(&name, &email);
        (account.imap_host, account.imap_port, account.imap_security) = (imap_host, imap_port, security(imap_port, 993));
        (account.smtp_host, account.smtp_port, account.smtp_security) = (smtp_host, smtp_port, security(smtp_port, 465));
        let before = editing.and_then(|b| self.boxes.get(b)).map(|mb| &mb.account);
        // un mot de passe d'application s'affiche par groupes de lettres : les espaces n'en font pas partie
        let password = if kind.app_password() && password.split_whitespace().all(|g| g.chars().all(|c| c.is_ascii_alphanumeric())) {
            password.split_whitespace().collect()
        } else {
            password
        };
        let secret = if microsoft {
            // un compte Microsoft déjà là garde sa connexion ; un nouveau doit d'abord se connecter
            if token.is_none() && !before.is_some_and(|a| a.sign_in == SignIn::Microsoft) {
                self.sheet_error(s.ms_first);
                return None;
            }
            account.sign_in = SignIn::Microsoft;
            token.unwrap_or_default()
        } else {
            // un compte déjà là garde son mot de passe si le champ reste vide
            if password.is_empty() && before.is_none_or(|a| a.sign_in == SignIn::Microsoft) {
                self.sheet_error(s.account_no_password);
                return None;
            }
            password
        };
        match before {
            Some(a) => {
                account.id = a.id.clone();
                account.signature = a.signature.clone();
                // les certificats retenus valent tant que les serveurs sont les mêmes
                if a.imap_host == account.imap_host && a.imap_port == account.imap_port {
                    account.imap_pin = a.imap_pin.clone();
                }
                if a.smtp_host == account.smtp_host && a.smtp_port == account.smtp_port {
                    account.smtp_pin = a.smtp_pin.clone();
                }
            }
            None => account.id = self.store.new_id(&self.boxes.iter().map(|mb| mb.account.clone()).collect::<Vec<_>>()),
        }
        Some((account, secret, editing))
    }

    /// « Ajouter » : les deux serveurs sont essayés (sur un autre fil), et le compte n'est ajouté que s'ils acceptent.
    fn account_ok(&mut self) {
        if matches!(self.sheet.as_ref(), Some(Sheet::Account(f)) if f.checking.is_some()) {
            return;
        }
        let Some((account, secret, editing)) = self.account_written() else { return };
        let before = editing.and_then(|b| self.boxes.get(b));
        // rien de ce qui sert à se connecter n'a changé (le nom seulement) : rien à essayer
        let same = secret.is_empty() && before.is_some_and(|mb| Account { name: account.name.clone(), ..mb.account.clone() } == account && mb.error.is_none());
        if account.sign_in == SignIn::Microsoft || same {
            return self.account_done(account, secret, editing);
        }
        let password = if secret.is_empty() { self.store.password(&account.id).unwrap_or_default() } else { secret.clone() };
        self.tries += 1;
        let (id, sender) = (self.tries, self.win.sender());
        if let Some(Sheet::Account(f)) = self.sheet.as_mut() {
            (f.checking, f.error, f.anyway) = (Some(id), None, false);
        }
        self.end_edit();
        std::thread::spawn(move || {
            let result = check::check(&account, &password);
            sender.send(move |h, cx| {
                if let Some(app) = h.as_any().downcast_mut::<App>() {
                    app.account_checked(id, account, secret, editing, result);
                    cx.repaint();
                }
            });
        });
    }

    fn account_checked(&mut self, id: u64, mut account: Account, secret: String, editing: Option<usize>, result: Result<Checked, (Step, Trouble)>) {
        let s = self.s;
        // l'essai a été arrêté, ou un autre a commencé : sa réponse ne compte plus
        let Some(Sheet::Account(f)) = self.sheet.as_mut().filter(|sheet| matches!(sheet, Sheet::Account(f) if f.checking == Some(id))) else { return };
        f.checking = None;
        match result {
            Ok(seen) => {
                (account.imap_pin, account.smtp_pin) = (seen.imap_pin, seen.smtp_pin);
                self.account_done(account, secret, editing);
            }
            Err((step, why)) => {
                let text = words::trouble(s, &why, account.kind());
                // l'un des deux marche : on dit lequel ne va pas
                f.error = Some(match step {
                    Step::Incoming => text,
                    Step::Outgoing => format!("{} {text}", s.outgoing_failed),
                });
                f.anyway = why.is_network();
                // un mot de passe refusé : on y revient ; sinon au serveur en cause
                let at = match (&why, step) {
                    (Trouble::SignIn(_), _) => 2,
                    (_, Step::Incoming) => 3,
                    (_, Step::Outgoing) => 4,
                };
                self.open_field(at, None);
            }
        }
    }

    /// Sans réseau, le compte s'ajoute sans avoir été essayé.
    fn add_anyway(&mut self) {
        if let Some((account, secret, editing)) = self.account_written() {
            self.account_done(account, secret, editing);
        }
    }

    /// Le compte est bon : son mot de passe va à Windows, et il se met au travail.
    fn account_done(&mut self, account: Account, secret: String, editing: Option<usize>) {
        // le jeton de Microsoft prend la place du mot de passe, au même endroit (chiffré par Windows)
        if !secret.is_empty() && !self.store.set_password(&account.id, &account.user, &secret) {
            return self.sheet_error(self.s.password_not_kept);
        }
        self.sheet = None;
        self.end_edit();
        let b = match editing.filter(|b| *b < self.boxes.len()) {
            // le compte repart avec ses nouveaux réglages : un nouveau fil, une nouvelle connexion
            Some(b) => {
                // (set anew, it is no longer one to remove)
                self.parting.retain(|id| *id != account.id);
                // l'ancien est lâché avant que le nouveau commence : il n'écrit plus rien
                let former = self.boxes.remove(b).account;
                if !same_mailbox(&former, &account) {
                    self.forget_mailbox(&account.id, b);
                }
                let fresh = self.start_box(account);
                let mb = self.boxes.remove(fresh);
                self.boxes.insert(b, mb);
                b
            }
            None => self.start_box(account),
        };
        self.pushed.clear();
        let inbox = self.inbox_of(b);
        self.open_folder(b, inbox);
        self.keep_accounts();
        self.win.repaint();
    }

    pub fn sheet_ok(&mut self, cx: &mut Cx) {
        let s = self.s;
        match self.sheet.as_ref() {
            Some(Sheet::Account(_)) => self.account_ok(),
            Some(Sheet::Signature { account, text }) => {
                let (b, text) = (*account, text.trim_end().to_string());
                if let Some(mb) = self.boxes.get_mut(b) {
                    mb.account.signature = text;
                }
                self.sheet = None;
                self.end_edit();
                if self.keep_accounts() {
                    self.toast(s.signature_saved.to_string());
                }
            }
            Some(Sheet::Compose(f)) => {
                if !f.settled() {
                    return;
                }
                let [to, cc, _, _, bcc] = &f.fields;
                if message::addresses(to).is_empty() {
                    return self.sheet_error(s.recipients_bad);
                }
                if !cc.trim().is_empty() && message::addresses(cc).is_empty() {
                    return self.sheet_error(words::cc_bad(s));
                }
                if !bcc.trim().is_empty() && message::addresses(bcc).is_empty() {
                    return self.sheet_error(words::bcc_bad(s));
                }
                if self.set.undo_send > 0 {
                    // il attend quelques secondes sur ce PC, le temps de changer d'avis (`outbox`)
                    self.suggest.clear();
                    self.end_edit();
                    if let Some(Sheet::Compose(form)) = self.sheet.take() {
                        self.queue(form);
                    }
                    self.keep_unsent();
                    return cx.repaint();
                }
                let Some(mb) = self.boxes.get(f.account) else { return };
                let draft = f.to_send(&mb.account);
                mb.engine.send(Command::Send { draft: Box::new(draft), drop_draft: f.draft.clone() });
                if let Some(Sheet::Compose(f)) = self.sheet.as_mut() {
                    f.sending = true;
                    f.error = None;
                }
                self.suggest.clear();
                // le texte reste affiché sous la boîte, mais on n'y tape plus tant que le serveur n'a pas répondu
                self.end_edit();
            }
            Some(Sheet::Confirm { .. }) => {
                let Some(Sheet::Confirm { what, .. }) = self.sheet.take() else { return };
                match what {
                    Confirm::RemoveAccount(b) => self.remove_account(b),
                    Confirm::DeleteMessages { account, folder, uids } => {
                        if self.cur.as_ref().is_some_and(|(b, f)| *b == account && *f == folder) {
                            self.take_out(uids, None);
                        }
                    }
                    Confirm::OpenLink(url) => self.open_url(url, cx),
                    Confirm::SaveAttachment(i) => self.save_attachment(i, cx),
                }
            }
            None => {}
        }
        cx.repaint();
    }

    /// Le serveur a répondu à l'envoi : la boîte se ferme, ou dit ce qui n'a pas été.
    pub fn on_sent(&mut self, account: usize, result: Result<(), Trouble>) {
        let s = self.s;
        let kind = self.boxes.get(account).map_or(Kind::Other, |mb| mb.account.kind());
        let Some(Sheet::Compose(f)) = self.sheet.as_mut().filter(|sheet| matches!(sheet, Sheet::Compose(f) if f.sending && f.account == account)) else {
            return;
        };
        match result {
            Ok(()) => {
                self.sheet = None;
                self.keep_unsent();
                self.toast(s.sent_ok.to_string());
            }
            Err(why) => {
                f.sending = false;
                f.doubt |= matches!(why, Trouble::MaybeSent(_));
                let text = words::trouble(s, &why, kind);
                f.error = Some(text.clone());
                let active = f.active;
                self.open_field(active, None);
                if let Some(id) = self.boxes.get(account).map(|mb| mb.account.id.clone()) {
                    self.tell_not_sent(&id, &why, &text);
                }
            }
        }
    }

    // ───────────────────────── dessiner ─────────────────────────

    /// Le texte d'une boîte, tel qu'il vient d'être mesuré : elle prend exactement sa place au dessin suivant, et le champ
    /// ouvert suit.
    fn measure(&mut self, text: String, width: f32, height: f32) {
        let seen = (text, width, height);
        if self.measured.as_ref() != Some(&seen) {
            self.measured = Some(seen);
            self.win.sender().send(|h, cx| {
                if let Some(app) = h.as_any().downcast_mut::<App>() {
                    app.place_edit();
                    cx.repaint();
                }
            });
        }
    }

    pub fn paint_sheet(&mut self, c: &mut Canvas, t: &Theme) {
        let Some(l) = self.sheet_lay() else { return };
        let Some(sheet) = self.sheet.take() else { return };
        // le reste de la fenêtre s'assombrit et ne réagit plus
        c.veil(self.lay.w, self.lay.h, &"sheet");
        self.hits.add(rect(0.0, 0.0, self.lay.w, self.lay.h), Id::SheetDim);
        // (sans mouvement : le champ de saisie de Windows ne suivrait pas)
        c.sheet_at(l.card, 1.0);
        self.hits.add(l.card, Id::SheetCard);
        match &sheet {
            Sheet::Account(f) => self.paint_account(c, t, &l, f),
            Sheet::Compose(f) => self.paint_compose(c, t, &l, f),
            Sheet::Signature { account, text } => {
                let s = self.s;
                let email = self.boxes.get(*account).map(|mb| mb.account.email.clone()).unwrap_or_default();
                self.sheet_title(c, t, &l, &icons::PENCIL, s.signature_title, &s.fill(s.signature_hint, &[&email]));
                self.text_box(c, t, 0, l.fields[0], s.signature_title, text, false);
                self.foot(c, &l, &[(Id::SheetCancel, Btn::new(s.cancel), false), (Id::SheetOk, Btn::new(s.save).primary(), false)]);
            }
            Sheet::Confirm { title, text, action, danger, .. } => {
                let s = self.s;
                let inner = l.card.w - 2.0 * PAD;
                c.text(title, rect(l.card.x + PAD, l.card.y + 20.0, inner, 28.0), Font::Large, t.t1, Align::Left);
                let h = c.text_height(text, inner, Font::Body);
                c.text_block(text, rect(l.card.x + PAD, l.card.y + 56.0, inner, h), Font::Body, t.t2);
                self.measure(text.clone(), inner, h);
                let ok = if *danger { Btn::new(action).tone(Tone::Danger) } else { Btn::new(action).primary() };
                self.foot(c, &l, &[(Id::SheetCancel, Btn::new(s.cancel), false), (Id::SheetOk, ok, false)]);
            }
        }
        self.sheet = Some(sheet);
    }

    /// En haut d'une boîte : un dessin dans un rond doux, son titre, une ligne.
    fn sheet_title(&mut self, c: &mut Canvas, t: &Theme, l: &SheetLay, icon: &icons::Icon, title: &str, sub: &str) {
        let r = rect(l.card.x + PAD, l.card.y + 22.0, 40.0, 40.0);
        c.fill_round(r, 20.0, t.accent.fade(0.15));
        c.icon(icon, r.centered(18.0, 18.0), readable(t.accent, sheet_color(t)));
        let w = l.card.w - 2.0 * PAD - 52.0;
        c.text(title, rect(r.right() + 12.0, r.y - 2.0, w, 24.0), Font::Large, t.t1, Align::Left);
        c.text(sub, rect(r.right() + 12.0, r.y + 21.0, w, 18.0), Font::Small, t.t3, Align::Left);
    }

    /// Les boutons en bas d'une boîte, à droite, dans cet ordre ; `true` : éteint. Rend où ils commencent.
    fn foot(&mut self, c: &mut Canvas, l: &SheetLay, buttons: &[(Id, Btn, bool)]) -> f32 {
        let widths: Vec<f32> = buttons.iter().map(|(_, b, _)| c.btn_w(b).max(92.0)).collect();
        let start = l.foot.right() - widths.iter().sum::<f32>() - 10.0 * (buttons.len() - 1) as f32;
        let mut x = start;
        for ((id, b, off), w) in buttons.iter().zip(widths) {
            self.button(c, rect(x, l.foot.y, w, l.foot.h), b, *off, *id);
            x += w + 10.0;
        }
        start
    }

    /// Un champ sur plusieurs lignes : son cadre, et son texte quand on n'y écrit pas.
    #[allow(clippy::too_many_arguments)]
    fn text_box(&mut self, c: &mut Canvas, t: &Theme, i: usize, r: Rect, name: &str, text: &str, dim: bool) {
        let lit = self.edit == Some(Editing::Field(i));
        c.field(r, name, lit, self.st(Id::Field(i)), &Id::Field(i));
        if !lit {
            c.clip(r.inset(8.0));
            c.text_block(text, r.inset(8.0), Font::Body, if dim { t.t3 } else { t.t1 });
            c.unclip();
        }
        self.hits.add(r, Id::Field(i));
    }

    fn paint_account(&mut self, c: &mut Canvas, t: &Theme, l: &SheetLay, f: &AccountForm) {
        let s = self.s;
        let (microsoft, blocked) = (f.microsoft(), f.blocked());
        let title = if f.editing.is_some() { s.account_edit_title } else { s.account_title };
        self.sheet_title(c, t, l, &icons::MAIL, title, if microsoft && !blocked { s.ms_hint } else { s.account_hint });
        let advice = f.advice(s.lang);
        let secret = match &advice {
            _ if microsoft => s.f_microsoft,
            Some(a) if !a.field.is_empty() => a.field,
            _ => s.f_password,
        };
        let hints = ["", s.email_placeholder, if f.editing.is_some() { s.password_keep } else { "" }, "", ""];
        for (i, label) in [s.f_name, s.f_email, secret, s.f_imap, s.f_smtp].into_iter().enumerate() {
            let r = l.fields[i];
            if r.w <= 0.0 {
                continue;
            }
            c.text(label, rect(r.x + 2.0, r.y - 19.0, r.w, 16.0), Font::Small, t.t2, Align::Left);
            if i != 2 {
                self.field(c, i, r, label, &f.fields[i], hints[i], false);
            } else if !microsoft {
                // un mot de passe montré ne se lit pas à voix haute
                c.secret(|c| self.field(c, i, r, label, &f.fields[i], hints[i], !f.reveal));
            }
        }
        // le conseil du fournisseur, et le bouton qui ouvre sa page ; ce qui ne va pas s'y dit aussi
        if let Some(a) = &advice {
            let n = l.notice;
            let alert = f.error.is_some() || blocked;
            c.fill_round(n, parts::CARD_R, if alert { t.orange.fade(0.14) } else { t.fill.fade(0.5) });
            let (tx, tw) = (n.x + 14.0, n.w - 28.0);
            let title = f.error.as_deref().unwrap_or(&a.title);
            let th = c.text_height(title, tw, Font::BodyBold);
            c.text_block(title, rect(tx, n.y + 12.0, tw, th), Font::BodyBold, t.t1);
            let sh = c.text_height(a.steps, tw, Font::Small);
            c.text_block(a.steps, rect(tx, n.y + 12.0 + th + 4.0, tw, sh), Font::Small, t.t2);
            self.measure(format!("{title}\n{}", a.steps), n.w, th + 4.0 + sh);
            if !a.button.is_empty() {
                let b = Btn::new(a.button).icon(&LINK);
                let w = c.btn_w(&b);
                self.button(c, rect(l.page.x, l.page.y, w, l.page.h), &b, false, Id::Page);
            }
        }
        if microsoft && !blocked {
            // à la place du mot de passe : le bouton qui ouvre la page de Microsoft, et où l'on en est
            let r = l.fields[2];
            let known = f.editing.and_then(|b| self.boxes.get(b)).is_some_and(|mb| mb.account.sign_in == SignIn::Microsoft);
            let (label, done) = match &f.oauth {
                OAuth::Waiting { .. } => (s.ms_waiting, false),
                OAuth::Ready(_) => (s.ms_signed_in, true),
                OAuth::Idle if known => (s.ms_signed_in, true),
                OAuth::Idle => (s.ms_sign_in, false),
            };
            let b = if done { Btn::new(label).icon(&icons::CHECK) } else { Btn::new(label) };
            let w = c.btn_w(&b);
            self.button(c, rect(r.x, r.y + 1.0, w, BTN_H), &b, false, Id::SignIn);
        } else if !blocked {
            self.button(c, l.extra, &Btn::new(if f.reveal { s.hide } else { s.show }).tone(Tone::Ghost), false, Id::SheetReveal);
        }
        // les serveurs connus : dits en une ligne, avec de quoi les changer
        if l.known.h > 0.0 {
            let b = Btn::new(words::change(s)).tone(Tone::Ghost);
            let bw = c.btn_w(&b);
            let line = format!("{}  ·  {}", f.fields[3], f.fields[4]);
            let tw = c.text_width(&line, Font::Small).ceil().min(l.known.w - bw - 8.0);
            c.text(&line, rect(l.known.x + 2.0, l.known.y, tw + 2.0, BTN_SMALL_H), Font::Small, t.t3, Align::Left);
            self.button(c, rect(l.known.x + tw + 8.0, l.known.y, bw, BTN_SMALL_H), &b, false, Id::Servers);
        }
        // un domaine inconnu : d'où viennent les serveurs, et de quoi les demander au domaine lui-même
        let domain = f.domain();
        if l.servers.h > 0.0 && !domain.is_empty() && providers::of_domain(&domain) == Kind::Other {
            let (text, link, id) = match &f.lookup {
                LookUp::No if f.own_servers => (String::new(), s.look_up, Id::LookUp),
                LookUp::No => (s.guessed.to_string(), s.look_up, Id::LookUp),
                LookUp::Waiting(d) => (s.fill(s.looking_up, &[d]), "", Id::LookUp),
                LookUp::Nothing => (s.fill(s.look_up_none, &[&domain]), "", Id::LookUp),
                LookUp::Found(p) => (
                    s.fill(s.look_up_found, &[&p.source, &format!("{}:{}", p.imap.0, p.imap.1), &format!("{}:{}", p.smtp.0, p.smtp.1)]),
                    s.use_found,
                    Id::UseFound,
                ),
            };
            let b = if id == Id::UseFound { Btn::new(link) } else { Btn::new(link).tone(Tone::Ghost) };
            let lw = if link.is_empty() { 0.0 } else { c.btn_w(&b) };
            let tw = c.text_width(&text, Font::Small).ceil().min(l.servers.w - lw - 10.0);
            c.text(&text, rect(l.servers.x + 2.0, l.servers.y, tw + 2.0, BTN_SMALL_H), Font::Small, t.t3, Align::Left);
            if !link.is_empty() {
                let x = l.servers.x + if text.is_empty() { 0.0 } else { tw + 8.0 };
                self.button(c, rect(x, l.servers.y, lw, BTN_SMALL_H), &b, false, id);
            }
        }
        if let Some(error) = f.error.as_ref().filter(|_| advice.is_none()) {
            self.sheet_says(c, t, error, l.error);
        }
        let busy = f.checking.is_some();
        // sans réseau : ajouter sans avoir essayé
        if f.anyway && !busy {
            let b = Btn::new(s.add_anyway);
            let w = c.btn_w(&b);
            self.button(c, rect(l.foot.x, l.foot.y, w, l.foot.h), &b, false, Id::SheetAnyway);
        }
        let label = match (busy, f.editing.is_some()) {
            (true, _) => s.checking,
            (false, true) => s.save,
            (false, false) => s.add,
        };
        self.foot(c, l, &[(Id::SheetCancel, Btn::new(s.cancel), false), (Id::SheetOk, Btn::new(label).primary(), busy || blocked)]);
    }

    /// Ce qui ne va pas, en rouge lisible (deux lignes).
    fn sheet_says(&mut self, c: &mut Canvas, t: &Theme, text: &str, r: Rect) {
        c.clip(r);
        c.text_block(text, r, Font::Small, readable(t.red, sheet_color(t)));
        c.unclip();
        if c.text_height(text, r.w, Font::Small) > r.h {
            c.tip(r, text, &"error");
        }
    }

    fn paint_compose(&mut self, c: &mut Canvas, t: &Theme, l: &SheetLay, f: &ComposeForm) {
        let s = self.s;
        let busy = f.sending || f.saving;
        let (x, inner) = (l.card.x + PAD, l.card.w - 2.0 * PAD);
        let title = if f.sending {
            s.sending
        } else if f.saving {
            s.save_draft
        } else {
            s.write_title
        };
        c.text(title, rect(x, l.card.y + 18.0, inner * 0.5, 32.0), Font::Large, t.t1, Align::Left);
        // l'adresse qui écrit ; avec plusieurs comptes, un menu pour en changer
        if let Some(email) = self.boxes.get(f.account).map(|mb| mb.account.email.clone()) {
            if self.boxes.len() > 1 && f.draft.is_none() && !busy {
                let w = c.drop_w(&email).min(inner * 0.6);
                let r = rect(x + inner - w, l.card.y + 18.0, w, BTN_H);
                let label = words::from(s);
                let lw = c.text_width(label, Font::Small).ceil() + 10.0;
                c.text(label, rect(r.x - lw, r.y, lw, r.h), Font::Small, t.t3, Align::Left);
                c.drop(r, label, &email, self.st(Id::From).on(self.menu.is_some()), &Id::From);
                self.hits.add(r, Id::From);
            } else {
                c.text(&email, rect(x + inner * 0.5, l.card.y + 18.0, inner * 0.5, 32.0), Font::Small, t.t3, Align::Right);
            }
        }
        // (dans l'ordre de Tab : À, Cc, Cci, objet, texte)
        for i in COMPOSE_ORDER {
            let r = l.fields[i];
            let label = [s.to, s.cc, s.subject, s.body_placeholder, words::bcc(s)][i];
            if i == 3 {
                self.text_box(c, t, 3, r, label, &f.fields[3], f.sending);
                continue;
            }
            let lx = if i == 4 { r.x - BCC_LABEL } else { x };
            c.text(label, rect(lx, r.y, r.x - lx - 4.0, r.h), Font::Small, t.t2, Align::Left);
            self.field(c, i, r, label, &f.fields[i], "", false);
        }
        // les fichiers joints, au-dessus des boutons, sur une ligne (le reste est compté) : un clic les retire
        let chips = l.foot.y - 14.0 - BTN_SMALL_H;
        let mut fx = x;
        for (i, (name, data)) in f.files.iter().enumerate() {
            let label = format!("{}  ·  {}", short_name(name, 28), size_text(data.len()));
            let w = c.text_width(&label, Font::Small).ceil() + 58.0;
            if fx + w > x + inner - 40.0 && i > 0 {
                c.text(&format!("+{}", f.files.len() - i), rect(fx, chips, 40.0, BTN_SMALL_H), Font::Small, t.t3, Align::Left);
                break;
            }
            let r = rect(fx, chips, w, BTN_SMALL_H);
            let hot = self.hover == Some(Id::Chip(i));
            c.fill_round(r, r.h / 2.0, if hot { t.fill2 } else { t.fill });
            c.icon(&icons::CLIP, rect(r.x + 10.0, r.y + 7.0, 14.0, 14.0), t.t2);
            c.secret(|c| c.text(&label, rect(r.x + 30.0, r.y, w - 54.0, r.h), Font::Small, t.t1, Align::Left));
            c.icon(&icons::CLOSE, rect(r.right() - 20.0, r.y + 10.0, 8.0, 8.0), if hot { t.t1 } else { t.t3 });
            c.note_tip(r, parts::Role::Button, &format!("{} · {name}", s.remove), self.st(Id::Chip(i)), &Id::Chip(i));
            self.hits.add(r, Id::Chip(i));
            fx += w + 8.0;
        }
        if let Some(error) = &f.error {
            let y = if f.files.is_empty() { l.foot.y - 14.0 } else { chips - 8.0 } - 34.0;
            self.sheet_says(c, t, error, rect(x, y, inner, 34.0));
        }
        let wait = f.arriving.is_some();
        let end = self.foot(c, l, &[(Id::SheetCancel, Btn::new(s.cancel), false), (Id::SheetOk, Btn::new(s.send).icon(&icons::SEND).primary(), busy || wait)]);
        // à gauche : joindre des fichiers, garder en brouillon ; leurs mots s'effacent quand la place manque
        let mut fx = x;
        for (id, label, icon) in [(Id::Attach, if wait { s.loading } else { s.attach }, &icons::CLIP), (Id::SaveDraft, s.save_draft, &icons::FILE)] {
            let b = if id == Id::Attach { Btn::new(label).icon(icon) } else { Btn::new(label).icon(icon).tone(Tone::Ghost) };
            let w = c.btn_w(&b);
            let (b, w) = if fx + w + 12.0 <= end { (b, w) } else { (Btn::round(icon, label), BTN_H) };
            self.button(c, rect(fx, l.foot.y, w, l.foot.h), &b, busy || wait, id);
            fx += w + 8.0;
        }
        self.paint_suggestions(c, l, f);
    }

    /// Les adresses proposées, sous le champ que l'on remplit.
    fn paint_suggestions(&mut self, c: &mut Canvas, l: &SheetLay, f: &ComposeForm) {
        if self.suggest.is_empty() || !matches!(self.edit, Some(Editing::Field(0 | 1 | 4))) {
            return;
        }
        let field = l.fields[address_field(f.active)];
        let names: Vec<String> = self.suggest.iter().map(|p| if p.name.is_empty() { p.email.clone() } else { format!("{}  ·  {}", p.name, p.email) }).collect();
        let items: Vec<parts::MenuItem> = names.iter().map(|n| parts::MenuItem { icon: Some(&icons::USER), ..parts::MenuItem::new(n) }).collect();
        let ids: Vec<Id> = (0..items.len()).map(Id::Suggest).collect();
        let hot = ids.iter().position(|id| self.hover == Some(*id)).unwrap_or(self.suggest_at);
        for (r, id) in c.menu(plume_ui::pt(field.x, field.bottom() + 4.0), (self.lay.w, self.lay.h), &items, Some(hot), &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }
}

/// La rangée de boutons en bas d'une boîte.
fn foot_of(card: Rect) -> Rect {
    rect(card.x + PAD, card.bottom() - PAD - BTN_H, card.w - 2.0 * PAD, BTN_H)
}

/// The same mailbox, whatever its other settings: what this PC keeps of it is still right.
fn same_mailbox(a: &Account, b: &Account) -> bool {
    a.email.eq_ignore_ascii_case(&b.email) && a.user.eq_ignore_ascii_case(&b.user) && a.imap_host.eq_ignore_ascii_case(&b.imap_host)
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Reads files to attach, each with its name. `already`: the size of those the message has.
fn read_files(paths: &[PathBuf], already: u64) -> Vec<(String, Result<Vec<u8>, Unread>)> {
    // (tests: a file that takes its time)
    #[cfg(feature = "test-hook")]
    if let Some(ms) = std::env::var("PLUME_MAIL_TEST_SLOW_READ").ok().and_then(|ms| ms.parse().ok()) {
        std::thread::sleep(Duration::from_millis(ms));
    }
    let (mut total, mut out) = (already, vec![]);
    for p in paths {
        // la taille d'abord : un fichier énorme ne se lit pas pour rien
        if std::fs::metadata(p).is_ok_and(|m| m.len() + total > FILES_MOST) {
            out.push((file_name(p), Err(Unread::TooBig)));
            break;
        }
        let data = std::fs::read(p).map_err(|_| Unread::Failed);
        total += data.as_ref().map_or(0, |d| d.len() as u64);
        out.push((file_name(p), data));
    }
    out
}

/// The To and Cc an answer starts with. `me`: the address of the account, in small letters. `from`: the name and the
/// address of who wrote the message.
fn answer_to(me: &str, from: (&str, &str), reply_to: &str, to: &str, cc: &str, all: bool) -> (String, String) {
    // (my own message, read in Sent: the answer goes on to who it was written to, with their names, not back to me)
    let written_to = if from.1.eq_ignore_ascii_case(me) {
        let others = message::people_in(to).into_iter().filter(|(_, a)| a.to_lowercase() != me);
        others.map(|(name, a)| message::person(&name, &a)).collect::<Vec<_>>().join(", ")
    } else {
        String::new()
    };
    let mine = !written_to.is_empty();
    let first = match () {
        _ if mine => written_to,
        _ if reply_to.is_empty() => message::person(from.0, from.1),
        _ => reply_to.to_string(),
    };
    if !all {
        return (first, String::new());
    }
    // (nobody twice: a mailing list is both where to answer and one of the recipients. A recipient without an address,
    // as a list may have, does not take the others away)
    let others = |field: &str, there: &str| {
        let there = message::addresses_lenient(there);
        let new = |a: &String| a.to_lowercase() != me && !a.eq_ignore_ascii_case(from.1) && !there.iter().any(|t| t.eq_ignore_ascii_case(a));
        message::addresses_lenient(field).into_iter().filter(new).collect::<Vec<_>>().join(", ")
    };
    let more = if mine { String::new() } else { others(to, &first) };
    let first = if more.is_empty() { first } else { format!("{first}, {more}") };
    let cc = others(cc, &first);
    (first, cc)
}

/// The files of a message kept on this PC, and the names of those that cannot be read (all of them, when its text was not
/// kept: `raw` is None).
fn files_of(raw: Option<&[u8]>, list: &[message::Attachment]) -> (Vec<(String, Vec<u8>)>, Vec<String>) {
    let (mut files, mut missing) = (vec![], vec![]);
    for a in list {
        match raw.and_then(|raw| message::attachment(raw, a.index)) {
            Some(data) => files.push((a.name.clone(), data)),
            None => missing.push(a.name.clone()),
        }
    }
    (files, missing)
}

impl ComposeForm {
    /// Un message vide, écrit par ce compte.
    pub fn empty(account: usize) -> ComposeForm {
        ComposeForm {
            account,
            fields: Default::default(),
            initial: Default::default(),
            initial_rev: 0,
            draft: None,
            saving: false,
            close_after: false,
            discard: false,
            active: 0,
            files: vec![],
            files_rev: 0,
            arriving: None,
            error: None,
            sending: false,
            doubt: false,
            lost: vec![],
            in_reply_to: String::new(),
            references: vec![],
        }
    }

    /// Le message tel qu'il part, écrit par ce compte.
    pub fn to_send(&self, account: &Account) -> Draft {
        let [to, cc, subject, text, bcc] = self.fields.clone();
        Draft {
            from_name: account.name.clone(),
            from: account.email.clone(),
            to,
            cc,
            bcc,
            subject,
            text,
            in_reply_to: self.in_reply_to.clone(),
            references: self.references.clone(),
            files: self.files.clone(),
        }
    }

    /// Il y a du neuf à garder depuis l'ouverture (ou le dernier brouillon gardé).
    pub fn changed(&self) -> bool {
        self.fields != self.initial || self.files_rev != self.initial_rev || self.arriving.is_some()
    }

    /// Whatever it was when it was opened, it is worth keeping: the person has already sent it, or left it unfinished.
    pub fn count_as_written(&mut self) {
        // (no list of files has this number)
        self.initial_rev = u64::MAX;
    }

    /// Nothing is under way with it: it can leave, be kept as a draft, take files.
    fn settled(&self) -> bool {
        !self.sending && !self.saving && self.arriving.is_none()
    }

    /// The size of its files.
    fn size(&self) -> u64 {
        self.files.iter().map(|(_, d)| d.len() as u64).sum()
    }
}

/// Garde un message dans ce dossier du disque. `sending` : le serveur l'a peut-être déjà. Vrai : c'est fait, pièces jointes
/// comprises ; faux : ce qui y était gardé avant y est toujours.
pub fn keep_form(dir: &Path, account: &str, f: &ComposeForm, sending: bool) -> bool {
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        // each list of files has its own names: the former ones stay whole until the message that names them is replaced
        // (those still being read are named, without a file: they are missed, and told, if the message comes back from here)
        let waited = f.arriving.iter().flat_map(|a| &a.1);
        let files: Vec<&String> = f.files.iter().map(|(name, _)| name).chain(waited).collect();
        let names: Vec<String> = (0..files.len()).map(|k| format!("{}-{k}.bin", f.files_rev)).collect();
        for ((_, data), name) in f.files.iter().zip(&names) {
            let at = dir.join(name);
            if std::fs::metadata(&at).map(|m| m.len()).ok() != Some(data.len() as u64) {
                store::write_sure(&at, data)?;
            }
        }
        let v = serde_json::json!({
            "account": account, "fields": f.fields, "sending": sending, "in_reply_to": f.in_reply_to, "references": f.references,
            "draft": f.draft.as_ref().map(|(folder, uid)| serde_json::json!([folder, uid])),
            "files": files, "bins": names,
        });
        store::write_sure(&dir.join("message.json"), v.to_string().as_bytes())?;
        let _ = std::fs::remove_file(dir.join(LEFT));
        for e in std::fs::read_dir(dir)?.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.ends_with(".bin") && !names.contains(&name) {
                let _ = std::fs::remove_file(e.path());
            }
        }
        Ok(())
    };
    let done = write().is_ok();
    if !done && sending {
        // a full disk still lets a file change its name: that it may have left is noted all the same
        let _ = std::fs::rename(dir.join("message.json"), dir.join(LEFT));
    }
    done
}

/// Relit un message gardé (et s'il était en train de partir). `find` : la place du compte qui l'écrit. None : rien ici,
/// ou son compte n'est plus là. An error: there is one, and it cannot be read for now.
pub fn kept_form(dir: &Path, find: impl Fn(&str) -> Option<usize>) -> std::io::Result<Option<(ComposeForm, bool)>> {
    let (data, left) = match store::read_sure(&dir.join("message.json"))? {
        Some(data) => (Some(data), false),
        None => (store::read_sure(&dir.join(LEFT))?, true),
    };
    Ok(data.and_then(|data| form_kept(dir, &data, left, find)))
}

fn form_kept(dir: &Path, data: &[u8], left: bool, find: impl Fn(&str) -> Option<usize>) -> Option<(ComposeForm, bool)> {
    use serde_json::Value;
    let read = |name: &str| store::read_sure(&dir.join(name)).ok().flatten();
    let v = serde_json::from_slice::<Value>(data).ok()?;
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let list = |k: &str| v[k].as_array().map(|a| a.iter().map(text).collect::<Vec<_>>()).unwrap_or_default();
    // un message gardé par une version d'avant la copie cachée n'a que quatre champs
    let mut fields = list("fields");
    if fields.len() == 4 {
        fields.push(String::new());
    }
    let (mut files, mut lost) = (vec![], vec![]);
    let bins = list("bins");
    for (k, name) in list("files").into_iter().enumerate() {
        // (a version before 2.0 named them after their place alone)
        match read(bins.get(k).unwrap_or(&format!("{k}.bin"))) {
            Some(data) => files.push((name, data)),
            None => lost.push(name),
        }
    }
    let form = ComposeForm {
        fields: <[String; 5]>::try_from(fields).ok()?,
        in_reply_to: text(&v["in_reply_to"]),
        references: list("references"),
        draft: v["draft"][0].as_str().zip(v["draft"][1].as_u64()).map(|(folder, uid)| (folder.to_string(), uid as u32)),
        files,
        files_rev: new_rev(),
        lost,
        ..ComposeForm::empty(find(v["account"].as_str()?)?)
    };
    Some((form, left || v["sending"].as_bool().unwrap_or(false)))
}

/// Un nom de fichier qui tient en `most` caractères : c'est le milieu qui disparaît, jamais l'extension.
pub fn short_name(name: &str, most: usize) -> String {
    let n = name.chars().count();
    if n <= most {
        return name.to_string();
    }
    let tail = (most / 2).max(8).min(n);
    let head: String = name.chars().take(most.saturating_sub(tail + 1)).collect();
    let end: String = name.chars().skip(n - tail).collect();
    format!("{head}…{end}")
}

/// Une taille lisible : « 12 KB » en anglais, « 12 Ko » en français.
pub fn size_text(bytes: usize) -> String {
    plume_ui::lang::size(plume_ui::lang::current(), &size_english(bytes))
}

fn size_english(bytes: usize) -> String {
    match bytes {
        b if b < 1024 => format!("{b} B"),
        b if b < 1024 * 1024 => format!("{:.0} KB", b as f64 / 1024.0),
        b => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_that_comes_back_counts_as_written() {
        // sent as a link had filled it in, without a letter typed
        let mut form = ComposeForm::empty(0);
        form.fields[0] = "ann@example.com".into();
        form.initial = form.fields.clone();
        assert!(!form.changed());
        form.count_as_written();
        assert!(form.changed());
        // kept as a draft, there is nothing new in it any more
        (form.initial, form.initial_rev) = (form.fields.clone(), form.files_rev);
        assert!(!form.changed());
    }

    #[test]
    fn a_file_that_cannot_be_read_is_told() {
        let raw = b"MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\n\r\ntext\r\n--b\r\nContent-Disposition: attachment; filename=\"a.txt\"\r\n\r\nabc\r\n--b--\r\n";
        let list = message::parse(raw).attachments;
        assert_eq!(files_of(Some(raw), &list), (vec![("a.txt".to_string(), b"abc".to_vec())], vec![]));
        assert_eq!(files_of(None, &list), (vec![], vec!["a.txt".to_string()]));
        assert_eq!(files_of(None, &[]), (vec![], vec![]));
    }

    #[test]
    fn files_are_read_for_a_message() {
        let dir = std::env::temp_dir().join(format!("plume-mail-attach-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (small, large) = (dir.join("small.txt"), dir.join("large.bin"));
        std::fs::write(&small, b"abc").unwrap();
        std::fs::File::create(&large).unwrap().set_len(FILES_MOST).unwrap();
        let seen = |paths: &[PathBuf], already| {
            let what = |r: Result<Vec<u8>, Unread>| {
                r.map_or_else(|why| if matches!(why, Unread::TooBig) { "big" } else { "failed" }.to_string(), |d| d.len().to_string())
            };
            read_files(paths, already).into_iter().map(|(name, r)| format!("{name} {}", what(r))).collect::<Vec<_>>()
        };
        assert_eq!(seen(&[small.clone(), dir.join("gone.txt"), small.clone()], 0), ["small.txt 3", "gone.txt failed", "small.txt 3"]);
        // 25 MB in all, with what the message already has; what comes after is not read
        assert_eq!(seen(&[small.clone(), large, small.clone()], 0), ["small.txt 3", "large.bin big"]);
        assert_eq!(seen(std::slice::from_ref(&small), FILES_MOST - 2), ["small.txt big"]);
        // the window closed before they were read: they are named, and missed when the message comes back
        let mut form = ComposeForm::empty(0);
        form.files = vec![("a.txt".into(), b"a".to_vec())];
        form.arriving = Some((1, vec!["slow.txt".into()]));
        assert!(form.changed() && !form.settled() && keep_form(&dir.join("unsent"), "a1", &form, false));
        let back = kept_form(&dir.join("unsent"), |_| Some(0)).unwrap().unwrap().0;
        assert_eq!((back.files, back.lost), (form.files, vec!["slow.txt".to_string()]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn another_mailbox_is_told_from_other_settings() {
        let a = Account::guess("Sam", "sam@example.com");
        let same = Account { name: "S.".into(), email: "Sam@example.com".into(), imap_port: 1143, smtp_host: "x".into(), signature: "S".into(), ..a.clone() };
        assert!(same_mailbox(&a, &same));
        let others = [
            Account::guess("Sam", "sam@example.org"),
            Account { imap_host: "imap.other.com".into(), ..a.clone() },
            Account { user: "joe".into(), ..a.clone() },
        ];
        assert!(others.iter().all(|b| !same_mailbox(&a, b)));
    }

    #[test]
    fn who_an_answer_goes_to() {
        let (me, bob) = ("sam@x.com", ("Bob", "bob@y.com"));
        let pair = |to: &str, cc: &str| (to.to_string(), cc.to_string());
        let to = "Sam <Sam@x.com>, carl@y.com";
        assert_eq!(answer_to(me, bob, "", to, "dana@y.com", false), pair("Bob <bob@y.com>", ""));
        assert_eq!(answer_to(me, bob, "", to, "dana@y.com", true), pair("Bob <bob@y.com>, carl@y.com", "dana@y.com"));
        // a mailing list: where to answer is also a recipient, and is written once
        let list = "The list <list@y.org>";
        assert_eq!(answer_to(me, bob, list, "list@y.org, carl@y.com", "LIST@y.org, carl@y.com", true), pair("The list <list@y.org>, carl@y.com", ""));
        // my own message goes on to who it was written to, with their names
        let (mine, written) = (("Sam", "Sam@x.com"), "\"Dupont, Jean\" <jean@y.com>, sam@x.com, bob@y.com");
        let theirs = "\"Dupont, Jean\" <jean@y.com>, bob@y.com";
        assert_eq!(answer_to(me, mine, "", written, "dana@y.com", false), pair(theirs, ""));
        assert_eq!(answer_to(me, mine, "", written, "dana@y.com, bob@y.com", true), pair(theirs, "dana@y.com"));
        // a note to oneself: the answer comes back to oneself
        assert_eq!(answer_to(me, mine, "", "sam@x.com", "", true), pair("Sam <Sam@x.com>", ""));
    }

    #[test]
    fn servers_and_sizes() {
        assert_eq!(server(" imap.Example.com:993 "), Some(("imap.example.com".into(), 993)));
        assert_eq!(server("127.0.0.1:1143"), Some(("127.0.0.1".into(), 1143)));
        for bad in ["", "imap.example.com", "imap.example.com:", ":993", "imap.example.com:0", "imap example.com:993", "a/b:993", "x:70000"] {
            assert_eq!(server(bad), None, "{bad}");
        }
        assert_eq!(short_name("plan.pdf", 20), "plan.pdf");
        assert_eq!(short_name("a very long name of an invoice.pdf.exe", 20), "a very lo…ce.pdf.exe");
        assert_eq!((size_english(900), size_english(2048), size_english(3 * 1024 * 1024 / 2)), ("900 B".to_string(), "2 KB".to_string(), "1.5 MB".to_string()));
    }
}
