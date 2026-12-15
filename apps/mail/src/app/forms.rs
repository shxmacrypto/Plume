//! Les boîtes de dialogue dessinées dans la fenêtre : ajouter ou régler un compte, écrire un message, confirmer.
//! Leurs champs partagent le champ de saisie de Windows que prête le kit : il se pose sur celui que l'on édite.

use super::{App, Editing, Id, K_ESCAPE, K_RETURN, K_TAB, TIMER_KEEP, TOP, text_of, words};
use mail_core::{
    check::{self, Checked, Step},
    discover::{self, Published},
    engine::Command,
    message::{self, Draft},
    net::Security,
    oauth,
    providers::{self, Kind},
    store::{Account, SignIn},
    trouble::Trouble,
};
use plume_ui::{Align, Canvas, Color, Cx, EditStyle, Font, Mods, Rect, Theme, m, rect};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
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
/// Pièces jointes d'un message au plus : au-delà, la plupart des serveurs le refusent.
const FILES_MOST: u64 = 25 * 1024 * 1024;
/// Les champs de la boîte « Nouveau message » dans l'ordre de Tab : À, Cc, Cci, objet, texte.
const COMPOSE_ORDER: [usize; 5] = [0, 1, 4, 2, 3];
/// La place du nom « Cci » devant son champ.
const BCC_LABEL: f32 = 44.0;

/// Le champ d'adresses où vont les adresses proposées : celui que l'on remplit (À, Cc ou Cci).
fn address_field(active: usize) -> usize {
    if active == 4 { 4 } else { active.min(1) }
}

pub struct ComposeForm {
    pub account: usize,
    /// À, Cc, objet, texte, Cci (la copie cachée, à côté de Cc).
    pub fields: [String; 5],
    /// Ce que contenait la boîte à l'ouverture (ou au dernier brouillon gardé) : y a-t-il du neuf à garder ?
    pub initial: [String; 5],
    pub initial_files: usize,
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
    pub error: Option<String>,
    /// Le message est en route : la boîte attend la réponse du serveur.
    pub sending: bool,
    pub in_reply_to: String,
    pub references: Vec<String>,
}

pub enum Confirm {
    RemoveAccount(usize),
    DeleteMessage {
        account: usize,
        folder: String,
        uid: u32,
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
    pub ok: Rect,
    pub cancel: Rect,
    /// « Afficher » le mot de passe, ou « Joindre des fichiers ».
    pub extra: Rect,
    /// Le panneau du conseil (compte), vide s'il n'y en a pas ; et son bouton.
    pub notice: Rect,
    pub page: Rect,
    /// Là où se dit ce qui ne va pas, et (compte) d'où viennent les serveurs.
    pub error: Rect,
    pub servers: Rect,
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
            let sender = if sum.from_name.is_empty() { sum.from.clone() } else { format!("{} <{}>", sum.from_name, sum.from) };
            let others = |field: &str| {
                message::addresses(field).into_iter().filter(|a| a.to_lowercase() != me && !a.eq_ignore_ascii_case(&sum.from)).collect::<Vec<_>>().join(", ")
            };
            let who = if sum.from_name.is_empty() { sum.from.as_str() } else { sum.from_name.as_str() };
            // une très longue citation ralentirait l'écriture : ses 60 000 premiers caractères
            let cited: String = msg.text.chars().take(60_000).collect();
            let quoted = message::quote(&s.fill(s.wrote, &[who]), &self.date_text(sum.date, true), &cited);
            match start {
                Start::Reply { all } => {
                    let to = if msg.reply_to.is_empty() { sender } else { msg.reply_to.clone() };
                    let more = if all { others(&sum.to) } else { String::new() };
                    form.fields[0] = if more.is_empty() { to } else { format!("{to}, {more}") };
                    form.fields[1] = if all { others(&msg.cc) } else { String::new() };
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
                    form.files = msg.attachments.iter().filter_map(|a| Some((a.name.clone(), message::attachment(raw.as_deref()?, a.index)?))).collect();
                }
            }
            // la signature sous la réponse, le message cité en dessous
            form.fields[3] = format!("{signature}{quoted}");
        }
        form.initial = form.fields.clone();
        form.initial_files = form.files.len();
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

    /// Change le compte qui écrit : le suivant, sa signature à la place de l'autre.
    fn next_sender(&mut self) {
        let Some(Sheet::Compose(f)) = self.sheet.as_ref() else { return };
        // un brouillon appartient aux Brouillons de son compte ; un envoi en cours ne change plus
        if self.boxes.len() < 2 || f.draft.is_some() || f.sending || f.saving {
            return;
        }
        let (old, new) = (f.account, (f.account + 1) % self.boxes.len());
        let (before, after) = (self.signature_block(old), self.signature_block(new));
        let Some(Sheet::Compose(f)) = self.sheet.as_mut() else { return };
        f.account = new;
        for text in [&mut f.fields[3], &mut f.initial[3]] {
            if before.is_empty() && !text.contains("\n> ") {
                text.push_str(&after);
            } else if !before.is_empty() {
                *text = text.replacen(&before, &after, 1);
            }
        }
        let active = f.active;
        self.contacts = self.boxes.get(new).map(|mb| self.store.contacts(&mb.account.id, &mb.account.email)).unwrap_or_default();
        self.open_field(active, None);
    }

    // ───────────────────────── un message gardé en attendant ─────────────────────────

    /// Garde sur ce PC le message en cours d'écriture ou d'envoi (la fenêtre se ferme, ou un peu de temps a passé).
    /// Rien à garder : ce qui l'était s'en va.
    pub fn keep_unsent(&mut self) {
        let dir = self.store.dir.join(KEPT);
        let keep = match self.sheet.as_ref() {
            Some(Sheet::Compose(f)) if f.sending || (!f.discard && f.changed()) => Some(f),
            _ => None,
        };
        let Some(f) = keep else {
            if std::mem::take(&mut self.kept).is_some() || dir.exists() {
                let _ = std::fs::remove_dir_all(&dir);
            }
            return;
        };
        let mark = (f.fields.clone(), f.files.len(), f.sending);
        if self.kept.as_ref() == Some(&mark) {
            return;
        }
        let Some(mb) = self.boxes.get(f.account) else { return };
        let _ = std::fs::create_dir_all(&dir);
        for (k, (_, data)) in f.files.iter().enumerate() {
            let _ = std::fs::write(dir.join(format!("{k}.bin")), data);
        }
        let v = serde_json::json!({
            "account": mb.account.id, "fields": f.fields, "sending": f.sending, "in_reply_to": f.in_reply_to, "references": f.references,
            "draft": f.draft.as_ref().map(|(folder, uid)| serde_json::json!([folder, uid])),
            "files": f.files.iter().map(|(name, _)| name).collect::<Vec<_>>(),
        });
        let tmp = dir.join("message.tmp");
        if std::fs::write(&tmp, v.to_string()).is_ok() && std::fs::rename(&tmp, dir.join("message.json")).is_ok() {
            self.kept = Some(mark);
        }
    }

    /// Au lancement : un message gardé la dernière fois revient dans sa boîte.
    pub fn bring_back_unsent(&mut self) {
        use serde_json::Value;
        let dir = self.store.dir.join(KEPT);
        let Some(v) = std::fs::read(dir.join("message.json")).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()) else { return };
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let list = |k: &str| v[k].as_array().map(|a| a.iter().map(text).collect::<Vec<_>>()).unwrap_or_default();
        let Some(account) = self.boxes.iter().position(|mb| Some(mb.account.id.as_str()) == v["account"].as_str()) else { return };
        // un message gardé par une version d'avant la copie cachée n'a que quatre champs
        let mut fields = list("fields");
        if fields.len() == 4 {
            fields.push(String::new());
        }
        let Ok(fields) = <[String; 5]>::try_from(fields) else { return };
        let mut form = ComposeForm::empty(account);
        form.fields = fields;
        form.in_reply_to = text(&v["in_reply_to"]);
        form.references = list("references");
        form.draft = v["draft"][0].as_str().zip(v["draft"][1].as_u64()).map(|(folder, uid)| (folder.to_string(), uid as u32));
        form.files = list("files").into_iter().enumerate().filter_map(|(k, name)| Some((name, std::fs::read(dir.join(format!("{k}.bin"))).ok()?))).collect();
        form.active = 3;
        if v["sending"].as_bool().unwrap_or(false) {
            form.error = Some(self.s.maybe_sent.to_string());
        }
        // différent de ce qu'il était « à l'ouverture » : il compte comme écrit
        form.initial_files = usize::MAX;
        let error = form.error.clone();
        self.open_compose(form, Some((0, 0)));
        if error.is_none() {
            self.toast(self.s.unsent_back.to_string());
        }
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
        let files: Vec<(String, Vec<u8>)> =
            msg.attachments.iter().filter_map(|a| Some((a.name.clone(), message::attachment(raw.as_deref()?, a.index)?))).collect();
        let fields = [sum.to.clone(), msg.cc.clone(), sum.subject.clone(), msg.text.clone(), msg.bcc.clone()];
        let form = ComposeForm {
            initial: fields.clone(),
            initial_files: files.len(),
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
    fn open_compose(&mut self, form: ComposeForm, select: Option<(usize, usize)>) {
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
        if f.sending || f.saving {
            return;
        }
        let Some(mb) = self.boxes.get(f.account) else { return };
        let [to, cc, subject, text, bcc] = f.fields.clone();
        let draft = Draft {
            from_name: mb.account.name.clone(),
            from: mb.account.email.clone(),
            to,
            cc,
            bcc,
            subject,
            text,
            in_reply_to: f.in_reply_to.clone(),
            references: f.references.clone(),
            files: f.files.clone(),
        };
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
                f.initial_files = f.files.len();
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
        let typed = text.rsplit([',', ';']).next().unwrap_or_default().trim();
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
        let cut = text.rfind([',', ';']).map_or(0, |p| p + 1);
        let before = text[..cut].trim_end();
        let who = if c.name.is_empty() { c.email.clone() } else { format!("{} <{}>", c.name, c.email) };
        f.fields[i] = if before.is_empty() { format!("{who}, ") } else { format!("{before} {who}, ") };
        self.suggest.clear();
        self.open_field(i, None);
    }

    // ───────────────────────── les champs ─────────────────────────

    pub fn sheet_lay(&self) -> Option<SheetLay> {
        let (w, h) = (self.lay.w, self.lay.h);
        let pad = 24.0;
        Some(match self.sheet.as_ref()? {
            Sheet::Account(f) => {
                let cw = 560.0f32.min(w - 32.0).max(320.0);
                let inner = cw - 2.0 * pad;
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
                        if a.button.is_empty() { (12.0 + h + 14.0, false) } else { (12.0 + h + 10.0 + 30.0 + 12.0, true) }
                    }
                    None => (0.0, false),
                };
                let blocked = f.blocked();
                // nom et adresse ; conseil ; mot de passe ; serveurs ; d'où ils viennent ; ce qui ne va pas ; boutons
                let error_h = if f.error.is_some() && advice.is_none() { 42.0 } else { 0.0 };
                let source_h = if blocked || advice.is_some() { 0.0 } else { 26.0 };
                let gap = if notice_h > 0.0 { 12.0 } else { 0.0 };
                let body = 62.0 + notice_h + gap + if blocked { 0.0 } else { 62.0 + 62.0 } + source_h + error_h;
                let ch = 78.0 + body + 10.0 + 36.0 + 24.0;
                let card = rect(((w - cw) / 2.0).round(), ((h - ch) * 0.4).round().max(m::TITLE_H + 6.0), cw, ch);
                let x = card.x + pad;
                let half = ((inner - 12.0) / 2.0).floor();
                let mut y = card.y + 78.0;
                let field = |x: f32, y: f32, w: f32| rect(x, y + 18.0, w, 34.0);
                let mut fields = vec![field(x, y, half), field(x + half + 12.0, y, inner - half - 12.0)];
                y += 62.0;
                let notice = rect(x, y, inner, notice_h);
                y += notice_h + gap;
                if blocked {
                    fields.extend([Rect::default(); 3]);
                } else {
                    fields.push(field(x, y, inner));
                    y += 62.0;
                    fields.extend([field(x, y, half), field(x + half + 12.0, y, inner - half - 12.0)]);
                    y += 62.0;
                }
                let servers = rect(x, y - 4.0, inner, source_h.min(20.0));
                y += source_h;
                let error = rect(x, y, inner, error_h);
                let by = card.bottom() - 24.0 - 36.0;
                let ok = rect(card.right() - pad - 120.0, by, 120.0, 36.0);
                let extra = if blocked { Rect::default() } else { rect(fields[2].right() - 82.0, fields[2].y + 4.0, 78.0, 26.0) };
                let page = if page { rect(notice.x + 14.0, notice.bottom() - 12.0 - 30.0, 10.0, 30.0) } else { Rect::default() };
                SheetLay { card, fields, ok, cancel: rect(ok.x - 12.0 - 100.0, by, 100.0, 36.0), extra, notice, page, error, servers }
            }
            Sheet::Compose(f) => {
                let (cw, ch) = ((w - 64.0).clamp(320.0, 780.0), (h - m::TITLE_H - 28.0).clamp(300.0, 640.0));
                let card = rect(((w - cw) / 2.0).round(), (m::TITLE_H + ((h - m::TITLE_H - ch) / 2.0)).round().max(m::TITLE_H + 4.0), cw, ch);
                let label = 74.0;
                let mut fields: Vec<Rect> = (0..3).map(|i| rect(card.x + pad + label, card.y + 58.0 + i as f32 * 40.0, cw - 2.0 * pad - label, 32.0)).collect();
                // Cc et Cci se partagent leur ligne : Cc à gauche, Cci (son nom devant) à droite
                let cc = fields[1];
                let half = ((cc.w - 12.0 - BCC_LABEL) / 2.0).floor();
                fields[1].w = half;
                let bcc = rect(cc.x + half + 12.0 + BCC_LABEL, cc.y, cc.w - half - 12.0 - BCC_LABEL, cc.h);
                let by = card.bottom() - 24.0 - 36.0;
                let top = card.y + 58.0 + 3.0 * 40.0 + 6.0;
                // sous le texte : les fichiers joints et ce qui ne va pas, s'il y en a
                let below = if f.files.is_empty() { 0.0 } else { 32.0 } + if f.error.is_some() { 38.0 } else { 0.0 } + 12.0;
                fields.push(rect(card.x + pad, top, cw - 2.0 * pad, (by - below - top).max(40.0)));
                fields.push(bcc);
                let ok = rect(card.right() - pad - 120.0, by, 120.0, 36.0);
                SheetLay {
                    card,
                    fields,
                    ok,
                    cancel: rect(ok.x - 12.0 - 100.0, by, 100.0, 36.0),
                    extra: rect(card.x + pad, by, 168.0, 36.0),
                    ..SheetLay::default()
                }
            }
            Sheet::Signature { .. } => {
                let (cw, ch) = (520.0f32.min(w - 32.0).max(280.0), 330.0);
                let card = rect(((w - cw) / 2.0).round(), ((h - ch) * 0.4).round().max(m::TITLE_H + 6.0), cw, ch);
                let by = card.bottom() - 24.0 - 36.0;
                let field = rect(card.x + pad, card.y + 70.0, cw - 2.0 * pad, (by - 34.0 - card.y - 70.0).max(60.0));
                let ok = rect(card.right() - pad - 120.0, by, 120.0, 36.0);
                SheetLay { card, fields: vec![field], ok, cancel: rect(ok.x - 12.0 - 100.0, by, 100.0, 36.0), ..SheetLay::default() }
            }
            Sheet::Confirm { text, .. } => {
                let cw = 460.0f32.min(w - 32.0).max(260.0);
                // trois lignes au moins, plus si le texte est long (une adresse web entière)
                let lines = text.lines().map(|l| (l.chars().count() as f32 / ((cw - 48.0) / 7.0)).ceil().max(1.0)).sum::<f32>();
                let ch = 52.0 + (lines * 18.0).max(44.0) + 16.0 + 36.0 + 24.0;
                let card = rect(((w - cw) / 2.0).round(), ((h - ch) * 0.38).round().max(TOP), cw, ch);
                let by = card.bottom() - 24.0 - 36.0;
                let ok = rect(card.right() - pad - 120.0, by, 120.0, 36.0);
                SheetLay { card, ok, cancel: rect(ok.x - 12.0 - 100.0, by, 100.0, 36.0), ..SheetLay::default() }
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
                    area.w -= 84.0;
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
                let shape = (f.blocked(), f.kind());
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
                // le conseil apparaît ou s'en va : la boîte change de taille sous le champ
                if shape != (f.blocked(), f.kind()) {
                    self.place_edit();
                }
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
            Some(Sheet::Account(f)) => (&[0, 1, 2, 3, 4], f.active),
            Some(Sheet::Compose(f)) => (&COMPOSE_ORDER, f.active),
            Some(Sheet::Signature { .. }) => (&[0], 0),
            _ => return,
        };
        let (count, at) = (order.len(), order.iter().position(|&i| i == active).unwrap_or(0));
        match vk {
            K_ESCAPE => self.close_sheet(),
            K_TAB => self.open_field(order[if mods.shift { (at + count - 1) % count } else { (at + 1) % count }], None),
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
            Id::From => return self.next_sender(),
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
                            app.attach(&picked);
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
                {
                    f.files.remove(i);
                }
            }
            _ => {}
        }
        self.win.edit_focus();
        self.win.repaint();
    }

    /// Joint des fichiers, lus tout de suite : le message part avec ce qu'ils contiennent maintenant.
    fn attach(&mut self, paths: &[std::path::PathBuf]) {
        let s = self.s;
        let Some(Sheet::Compose(f)) = self.sheet.as_mut() else { return };
        for p in paths {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let already: u64 = f.files.iter().map(|(_, d)| d.len() as u64).sum();
            // la taille d'abord : un fichier énorme ne se lit pas pour rien
            if std::fs::metadata(p).is_ok_and(|m| m.len() + already > FILES_MOST) {
                f.error = Some(s.fill(s.attach_big, &[&name]));
                break;
            }
            match std::fs::read(p) {
                Ok(data) => f.files.push((name, data)),
                Err(_) => f.error = Some(s.fill(s.attach_failed, &[&name])),
            }
        }
        self.win.repaint();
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
                // l'ancien est lâché avant que le nouveau commence : il n'écrit plus rien
                self.boxes.remove(b);
                let fresh = self.start_box(account);
                let mb = self.boxes.remove(fresh);
                self.boxes.insert(b, mb);
                b
            }
            None => self.start_box(account),
        };
        self.pushed.clear();
        let _ = self.store.save_accounts(&self.boxes.iter().map(|mb| mb.account.clone()).collect::<Vec<_>>());
        let inbox = self.inbox_of(b);
        self.open_folder(b, inbox);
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
                let _ = self.store.save_accounts(&self.boxes.iter().map(|mb| mb.account.clone()).collect::<Vec<_>>());
                self.sheet = None;
                self.end_edit();
                self.toast(s.signature_saved.to_string());
            }
            Some(Sheet::Compose(f)) => {
                if f.sending || f.saving {
                    return;
                }
                let [to, cc, subject, text, bcc] = f.fields.clone();
                if message::addresses(&to).is_empty() {
                    return self.sheet_error(s.recipients_bad);
                }
                if !cc.trim().is_empty() && message::addresses(&cc).is_empty() {
                    return self.sheet_error(words::cc_bad(s));
                }
                if !bcc.trim().is_empty() && message::addresses(&bcc).is_empty() {
                    return self.sheet_error(words::bcc_bad(s));
                }
                let Some(mb) = self.boxes.get(f.account) else { return };
                let draft = Draft {
                    from_name: mb.account.name.clone(),
                    from: mb.account.email.clone(),
                    to,
                    cc,
                    bcc,
                    subject,
                    text,
                    in_reply_to: f.in_reply_to.clone(),
                    references: f.references.clone(),
                    files: f.files.clone(),
                };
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
                    Confirm::RemoveAccount(b) if b < self.boxes.len() => {
                        let gone = self.boxes.remove(b).account.id;
                        // son fil est lâché : il n'écrira plus rien après le ménage
                        self.store.remove_account(&gone);
                        self.pushed.clear();
                        let _ = self.store.save_accounts(&self.boxes.iter().map(|mb| mb.account.clone()).collect::<Vec<_>>());
                        (self.cur, self.sel, self.reading) = (None, None, None);
                        self.messages.clear();
                        self.shown.clear();
                        if !self.boxes.is_empty() {
                            let inbox = self.inbox_of(0);
                            self.open_folder(0, inbox);
                        }
                        self.update_title();
                    }
                    Confirm::DeleteMessage { account, folder, uid } => {
                        if let Some(mb) = self.boxes.get(account) {
                            mb.engine.send(Command::Remove { folder, uids: vec![uid] });
                        }
                        (self.sel, self.reading) = (None, None);
                    }
                    Confirm::OpenLink(url) => self.open_url(url, cx),
                    Confirm::SaveAttachment(i) => self.save_attachment(i, cx),
                    Confirm::RemoveAccount(_) => {}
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
                f.error = Some(words::trouble(s, &why, kind));
                let active = f.active;
                self.open_field(active, None);
            }
        }
    }

    // ───────────────────────── dessiner ─────────────────────────

    pub fn paint_sheet(&mut self, c: &mut Canvas, t: &Theme) {
        let Some(l) = self.sheet_lay() else { return };
        let Some(sheet) = self.sheet.as_ref() else { return };
        let s = self.s;
        // le reste de la fenêtre s'assombrit et ne réagit plus (la barre de titre reste libre : déplacer, fermer)
        let dim = rect(0.0, m::TITLE_H, self.lay.w, (self.lay.h - m::TITLE_H).max(0.0));
        c.fill(dim, Color::hexa(0x000000, if t.dark { 0.5 } else { 0.28 }));
        self.hits.add(dim, Id::SheetDim);
        c.fill_round(l.card, 20.0, t.solid);
        c.stroke_round(l.card, 20.0, t.ring, 1.0);
        self.hits.add(l.card, Id::SheetCard);
        let (pad, inner) = (24.0, l.card.w - 48.0);
        let active = match self.edit {
            Some(Editing::Field(i)) => Some(i),
            _ => None,
        };
        // un champ : son cadre, et son texte quand le champ de saisie n'est pas posé dessus
        let field = |c: &mut Canvas, hits: &mut plume_ui::Hits<Id>, i: usize, r: Rect, text: &str, masked: bool| {
            c.fill_round(r, m::FIELD_R, t.fill);
            if active == Some(i) {
                c.stroke_round(r, m::FIELD_R, t.accent, 1.5);
            } else {
                let shown = if masked { "•".repeat(text.chars().count().min(40)) } else { text.to_string() };
                c.text(shown.lines().next().unwrap_or_default(), text_of(r), Font::Body, t.t1, Align::Left);
            }
            hits.add(r, Id::Field(i));
        };
        let (action, error, danger, busy) = match sheet {
            Sheet::Account(f) => {
                let x = l.card.x + pad;
                c.text(
                    if f.editing.is_some() { s.account_edit_title } else { s.account_title },
                    rect(x, l.card.y + 20.0, inner, 24.0),
                    Font::Large,
                    t.t1,
                    Align::Left,
                );
                let microsoft = f.microsoft();
                let blocked = f.blocked();
                let hint = if microsoft && !blocked { s.ms_hint } else { s.account_hint };
                c.text(hint, rect(x, l.card.y + 46.0, inner, 18.0), Font::Small, t.t3, Align::Left);
                let advice = f.advice(s.lang);
                let secret = match &advice {
                    _ if microsoft => s.f_microsoft,
                    Some(a) if !a.field.is_empty() => a.field,
                    _ => s.f_password,
                };
                for (i, label) in [s.f_name, s.f_email, secret, s.f_imap, s.f_smtp].into_iter().enumerate() {
                    let r = l.fields[i];
                    if r.w <= 0.0 {
                        continue;
                    }
                    c.text(label, rect(r.x + 2.0, r.y - 19.0, r.w, 16.0), Font::Small, t.t3, Align::Left);
                    if !(microsoft && i == 2) {
                        field(c, &mut self.hits, i, r, &f.fields[i], i == 2 && !f.reveal);
                    }
                }
                // le conseil du fournisseur, et le bouton qui ouvre sa page ; ce qui ne va pas s'y dit aussi
                if let Some(a) = &advice {
                    let n = l.notice;
                    let alert = f.error.is_some() || blocked;
                    c.fill_round(n, 12.0, if alert { t.orange.fade(if t.dark { 0.14 } else { 0.12 }) } else { t.fill.fade(0.5) });
                    c.stroke_round(n, 12.0, if alert { t.orange.fade(0.4) } else { t.ring }, 1.0);
                    let tx = n.x + 14.0;
                    let tw = n.w - 28.0;
                    let title = f.error.as_deref().unwrap_or(&a.title);
                    let th = c.text_height(title, tw, Font::BodyBold);
                    c.text_block(title, rect(tx, n.y + 12.0, tw, th), Font::BodyBold, t.t1);
                    let sh = c.text_height(a.steps, tw, Font::Small);
                    c.text_block(a.steps, rect(tx, n.y + 12.0 + th + 4.0, tw, sh), Font::Small, t.t2);
                    // la boîte prend exactement la place de ce texte ; le champ ouvert suit
                    let seen = (format!("{title}\n{}", a.steps), n.w, th + 4.0 + sh);
                    if self.measured.as_ref() != Some(&seen) {
                        self.measured = Some(seen);
                        self.win.sender().send(|h, cx| {
                            if let Some(app) = h.as_any().downcast_mut::<App>() {
                                app.place_edit();
                                cx.repaint();
                            }
                        });
                    }
                    if !a.button.is_empty() {
                        let w = c.text_width(a.button, Font::BodyBold) + 32.0;
                        let b = rect(l.page.x, l.page.y, w, l.page.h);
                        let hot = self.hover == Some(Id::Page);
                        c.fill_round(b, b.h / 2.0, if hot { t.accent.mix(Color::hex(0xffffff), 0.1) } else { t.accent });
                        c.text(a.button, b, Font::BodyBold, Color::hex(0xffffff), Align::Center);
                        self.hits.add(b, Id::Page);
                    }
                }
                if microsoft && !blocked {
                    // à la place du mot de passe : le bouton qui ouvre la page de Microsoft, et où l'on en est
                    let r = l.fields[2];
                    let hot = self.hover == Some(Id::SignIn);
                    let known = f.editing.and_then(|b| self.boxes.get(b)).is_some_and(|mb| mb.account.sign_in == SignIn::Microsoft);
                    let (label, done) = match &f.oauth {
                        OAuth::Waiting { .. } => (s.ms_waiting, false),
                        OAuth::Ready(_) => (s.ms_signed_in, true),
                        OAuth::Idle if known => (s.ms_signed_in, true),
                        OAuth::Idle => (s.ms_sign_in, false),
                    };
                    c.fill_round(r, m::FIELD_R, if hot { t.fill2 } else { t.fill });
                    if done {
                        c.fill_round(rect(r.x + 12.0, r.y + r.h / 2.0 - 4.0, 8.0, 8.0), 4.0, t.green);
                    }
                    c.text(
                        label,
                        rect(r.x + if done { 28.0 } else { 12.0 }, r.y, r.w - 40.0, r.h),
                        Font::Body,
                        if done { t.t1 } else { t.accent },
                        Align::Left,
                    );
                    self.hits.add(r, Id::SignIn);
                } else if !blocked {
                    let hot = self.hover == Some(Id::SheetReveal);
                    if hot {
                        c.fill_round(l.extra, l.extra.h / 2.0, t.fill2);
                    }
                    c.text(if f.reveal { s.hide } else { s.show }, l.extra, Font::Small, if hot { t.t1 } else { t.t3 }, Align::Center);
                    self.hits.add(l.extra, Id::SheetReveal);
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
                    let lw = if link.is_empty() { 0.0 } else { c.text_width(link, Font::SmallBold) + 20.0 };
                    let room = l.servers.w - lw - 4.0;
                    let tw = c.text_width(&text, Font::Small).min(room);
                    c.text(&text, rect(l.servers.x + 2.0, l.servers.y, tw + 2.0, l.servers.h), Font::Small, t.t3, Align::Left);
                    if !link.is_empty() {
                        let b = rect(l.servers.x + if text.is_empty() { 0.0 } else { tw + 6.0 }, l.servers.y - 2.0, lw, 24.0);
                        if self.hover == Some(id) {
                            c.fill_round(b, 12.0, t.fill);
                        }
                        c.text(link, b, Font::SmallBold, t.accent, Align::Center);
                        self.hits.add(b, id);
                    }
                }
                // sans réseau : ajouter sans avoir essayé
                if f.anyway && f.checking.is_none() {
                    let w = c.text_width(s.add_anyway, Font::BodyBold) + 28.0;
                    let b = rect(x, l.ok.y, w, l.ok.h);
                    c.fill_round(b, b.h / 2.0, if self.hover == Some(Id::SheetAnyway) { t.fill2 } else { t.fill });
                    c.text(s.add_anyway, b, Font::BodyBold, t.t1, Align::Center);
                    self.hits.add(b, Id::SheetAnyway);
                }
                let label = match (f.checking.is_some(), f.editing.is_some()) {
                    (true, _) => s.checking,
                    (false, true) => s.save,
                    (false, false) => s.add,
                };
                (label, f.error.clone().filter(|_| advice.is_none()), false, f.checking.is_some() || blocked)
            }
            Sheet::Signature { account, text } => {
                c.text(s.signature_title, rect(l.card.x + pad, l.card.y + 20.0, inner, 24.0), Font::Large, t.t1, Align::Left);
                let email = self.boxes.get(*account).map(|mb| mb.account.email.clone()).unwrap_or_default();
                c.text(&s.fill(s.signature_hint, &[&email]), rect(l.card.x + pad, l.card.y + 46.0, inner, 18.0), Font::Small, t.t3, Align::Left);
                let body = l.fields[0];
                c.fill_round(body, m::FIELD_R, t.fill);
                if active == Some(0) {
                    c.stroke_round(body, m::FIELD_R, t.accent, 1.5);
                } else {
                    c.clip(body.inset(8.0));
                    c.text_block(text, body.inset(8.0), Font::Body, t.t1);
                    c.unclip();
                }
                self.hits.add(body, Id::Field(0));
                (s.save, None, false, false)
            }
            Sheet::Compose(f) => {
                let title = if f.sending {
                    s.sending
                } else if f.saving {
                    s.save_draft
                } else {
                    s.write_title
                };
                c.text(title, rect(l.card.x + pad, l.card.y + 20.0, inner, 24.0), Font::Large, t.t1, Align::Left);
                if let Some(mb) = self.boxes.get(f.account) {
                    // l'adresse qui écrit ; avec plusieurs comptes, un clic passe au suivant
                    let w = (c.text_width(&mb.account.email, Font::Small) + 24.0).min(inner * 0.6);
                    let r = rect(l.card.x + pad + inner - w, l.card.y + 19.0, w, 26.0);
                    if self.boxes.len() > 1 && f.draft.is_none() && !f.sending && !f.saving {
                        c.fill_round(r, 13.0, if self.hover == Some(Id::From) { t.fill2 } else { t.fill });
                        self.hits.add(r, Id::From);
                        c.text(&mb.account.email, r.inset_xy(10.0, 0.0), Font::Small, t.t1, Align::Center);
                    } else {
                        c.text(&mb.account.email, r, Font::Small, t.t3, Align::Right);
                    }
                }
                for (i, label) in [s.to, s.cc, s.subject].into_iter().enumerate() {
                    c.text(label, rect(l.card.x + pad, l.fields[i].y, 70.0, l.fields[i].h), Font::Small, t.t3, Align::Left);
                    field(c, &mut self.hits, i, l.fields[i], &f.fields[i], false);
                }
                let bcc = l.fields[4];
                c.text(words::bcc(s), rect(bcc.x - BCC_LABEL, bcc.y, BCC_LABEL - 4.0, bcc.h), Font::Small, t.t3, Align::Left);
                field(c, &mut self.hits, 4, bcc, &f.fields[4], false);
                // le texte : sur plusieurs lignes quand le champ de saisie n'y est pas
                let body = l.fields[3];
                c.fill_round(body, m::FIELD_R, t.fill);
                if active == Some(3) {
                    c.stroke_round(body, m::FIELD_R, t.accent, 1.5);
                } else {
                    c.clip(body.inset(8.0));
                    c.text_block(&f.fields[3], body.inset(8.0), Font::Body, if f.sending { t.t3 } else { t.t1 });
                    c.unclip();
                }
                self.hits.add(body, Id::Field(3));
                // joindre des fichiers, et ceux qui le sont déjà (un clic les retire)
                let hot = self.hover == Some(Id::Attach);
                c.fill_round(l.extra, l.extra.h / 2.0, if hot { t.fill2 } else { t.fill });
                c.text(s.attach, l.extra, Font::BodyBold, t.t1, Align::Center);
                self.hits.add(l.extra, Id::Attach);
                // garder en brouillon, sans fermer
                let label = s.save_draft;
                let dw = c.text_width(label, Font::BodyBold) + 32.0;
                let draft = rect(l.cancel.x - 10.0 - dw, l.extra.y, dw, l.extra.h);
                let hot = self.hover == Some(Id::SaveDraft);
                c.fill_round(draft, draft.h / 2.0, if hot { t.fill2 } else { t.fill });
                c.text(label, draft, Font::BodyBold, if f.saving || f.sending { t.t3 } else { t.t1 }, Align::Center);
                self.hits.add(draft, Id::SaveDraft);
                // les fichiers joints, au-dessus des boutons, sur une ligne (le reste est compté)
                let mut x = l.card.x + pad;
                for (i, (name, data)) in f.files.iter().enumerate() {
                    let label = format!("{} ({})  ×", short_name(name, 28), size_text(data.len()));
                    let w = c.text_width(&label, Font::Small) + 20.0;
                    if x + w > l.card.x + pad + inner - 40.0 && i > 0 {
                        c.text(&format!("+{}", f.files.len() - i), rect(x, l.extra.y - 34.0, 40.0, 26.0), Font::Small, t.t3, Align::Left);
                        break;
                    }
                    let r = rect(x, l.extra.y - 34.0, w, 26.0);
                    c.fill_round(r, 13.0, if self.hover == Some(Id::Chip(i)) { t.fill2 } else { t.fill });
                    c.text(&label, r.inset_xy(10.0, 0.0), Font::Small, t.t2, Align::Left);
                    self.hits.add(r, Id::Chip(i));
                    x += w + 6.0;
                }
                (s.send, f.error.clone(), false, f.sending || f.saving)
            }
            Sheet::Confirm { title, text, action, danger, .. } => {
                c.text(title, rect(l.card.x + pad, l.card.y + 20.0, inner, 24.0), Font::Large, t.t1, Align::Left);
                c.text_block(text, rect(l.card.x + pad, l.card.y + 52.0, inner, l.ok.y - l.card.y - 60.0), Font::Body, t.t2);
                (action.as_str(), None, *danger, false)
            }
        };
        if let Some(error) = error {
            let chips = if matches!(sheet, Sheet::Compose(f) if !f.files.is_empty()) { 32.0 } else { 0.0 };
            let h = c.text_height(&error, inner, Font::Small).min(36.0);
            let r = if l.error.h > 0.0 { l.error } else { rect(l.card.x + pad, l.ok.y - 8.0 - chips - h, inner, h) };
            c.text_block(&error, r, Font::Small, t.red);
        }
        let main = if danger { t.red } else { t.accent };
        for (id, r, label, primary) in [(Id::SheetCancel, l.cancel, s.cancel, false), (Id::SheetOk, l.ok, action, true)] {
            let hot = self.hover == Some(id);
            let down = self.pressed == Some(id) && hot;
            let bg = match (primary, hot, down) {
                (true, _, _) if busy => main.fade(0.45),
                (true, _, true) => main.mix(Color::hex(0x000000), 0.18),
                (true, true, _) => main.mix(Color::hex(0xffffff), 0.1),
                (true, false, _) => main,
                (false, true, _) => t.fill2,
                (false, false, _) => t.fill,
            };
            c.fill_round(r, r.h / 2.0, bg);
            c.text(label, r, Font::BodyBold, if primary { Color::hex(0xffffff) } else { t.t1 }, Align::Center);
            self.hits.add(r, id);
        }
        // les adresses proposées, sous le champ que l'on remplit
        if let Some(Sheet::Compose(f)) = self.sheet.as_ref()
            && !self.suggest.is_empty()
            && active.is_some_and(|i| matches!(i, 0 | 1 | 4))
        {
            let field = l.fields[address_field(f.active)];
            let row_h = 34.0;
            let list = rect(field.x, field.bottom() + 4.0, field.w, self.suggest.len() as f32 * row_h + 8.0);
            c.fill_round(list, 10.0, t.solid2);
            c.stroke_round(list, 10.0, t.ring, 1.0);
            for (k, contact) in self.suggest.iter().enumerate() {
                let r = rect(list.x + 4.0, list.y + 4.0 + k as f32 * row_h, list.w - 8.0, row_h);
                if k == self.suggest_at || self.hover == Some(Id::Suggest(k)) {
                    c.fill_round(r, 7.0, t.fill2);
                }
                let name = if contact.name.is_empty() { contact.email.as_str() } else { contact.name.as_str() };
                let nw = c.text_width(name, Font::Body).min(r.w * 0.55);
                c.text(name, rect(r.x + 10.0, r.y, nw + 2.0, r.h), Font::Body, t.t1, Align::Left);
                if !contact.name.is_empty() {
                    c.text(&contact.email, rect(r.x + 22.0 + nw, r.y, (r.w - nw - 32.0).max(10.0), r.h), Font::Small, t.t3, Align::Left);
                }
                self.hits.add(r, Id::Suggest(k));
            }
        }
    }
}

impl ComposeForm {
    /// Un message vide, écrit par ce compte.
    pub fn empty(account: usize) -> ComposeForm {
        ComposeForm {
            account,
            fields: Default::default(),
            initial: Default::default(),
            initial_files: 0,
            draft: None,
            saving: false,
            close_after: false,
            discard: false,
            active: 0,
            files: vec![],
            error: None,
            sending: false,
            in_reply_to: String::new(),
            references: vec![],
        }
    }

    /// Il y a du neuf à garder depuis l'ouverture (ou le dernier brouillon gardé).
    pub fn changed(&self) -> bool {
        self.fields != self.initial || self.files.len() != self.initial_files
    }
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

/// Une taille lisible : « 12 Ko » en français se dit comme en anglais ici (« KB »), les unités sont celles de Windows.
pub fn size_text(bytes: usize) -> String {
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
    fn servers_and_sizes() {
        assert_eq!(server(" imap.Example.com:993 "), Some(("imap.example.com".into(), 993)));
        assert_eq!(server("127.0.0.1:1143"), Some(("127.0.0.1".into(), 1143)));
        for bad in ["", "imap.example.com", "imap.example.com:", ":993", "imap.example.com:0", "imap example.com:993", "a/b:993", "x:70000"] {
            assert_eq!(server(bad), None, "{bad}");
        }
        assert_eq!(short_name("plan.pdf", 20), "plan.pdf");
        assert_eq!(short_name("a very long name of an invoice.pdf.exe", 20), "a very lo…ce.pdf.exe");
        assert_eq!((size_text(900), size_text(2048), size_text(3 * 1024 * 1024 / 2)), ("900 B".to_string(), "2 KB".to_string(), "1.5 MB".to_string()));
    }
}
