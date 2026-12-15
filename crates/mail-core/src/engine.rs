//! Le travail d'un compte, sur son propre fil : garder la connexion au serveur, relire les dossiers, aller chercher
//! un message, envoyer. La fenêtre lui passe des commandes ; il lui donne des nouvelles. Tout ce qu'il apprend
//! est gardé sur le disque : la fois suivante, la boîte s'affiche avant même d'être connecté.

use crate::{
    imap::{self, Flags, Folder, Imap, Role},
    message::{self, Draft, Parsed, Summary},
    net::Endpoint,
    oauth, smtp,
    store::{Account, Listing, SignIn, Store},
    trouble::Trouble,
};
use std::{
    collections::HashMap,
    hash::{BuildHasher, Hasher},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{SystemTime, UNIX_EPOCH},
};

/// Ce qui porte les nouvelles d'un compte à la fenêtre (depuis son fil et depuis son guet).
type Notify = Arc<dyn Fn(News) + Send + Sync>;

/// Nombre de messages gardés par dossier : les plus récents.
pub const LIMIT: usize = 500;
/// Nombre d'en-têtes demandés au serveur d'un coup.
const BATCH: usize = 100;

#[derive(Debug)]
pub enum Command {
    /// Relire la liste des dossiers, puis les messages de ce dossier.
    Sync {
        folder: String,
    },
    /// Lire un message (du disque s'il y est déjà) ; il devient « lu ».
    Read {
        folder: String,
        uid: u32,
    },
    /// Poser ou retirer un drapeau : « \Seen » (lu), « \Flagged » (suivi).
    Flag {
        folder: String,
        uids: Vec<u32>,
        flag: &'static str,
        on: bool,
    },
    Move {
        folder: String,
        uids: Vec<u32>,
        to: String,
    },
    /// Retirer pour de bon.
    Remove {
        folder: String,
        uids: Vec<u32>,
    },
    /// Envoyer un message. `drop_draft` : le brouillon (dossier, numéro) qu'il remplace, retiré une fois parti.
    Send {
        draft: Box<Draft>,
        drop_draft: Option<(String, u32)>,
    },
    /// Garder un message pas fini dans le dossier « Brouillons » du serveur. `replace` : la version précédente,
    /// retirée une fois la nouvelle déposée.
    SaveDraft {
        draft: Box<Draft>,
        replace: Option<(String, u32)>,
    },
    /// Chercher dans le texte des messages d'un dossier : ceux gardés sur ce PC, puis le serveur.
    Search {
        folder: String,
        text: String,
    },
}

/// Ce que le compte est en train de faire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Idle,
    Connecting,
    Syncing,
    Reading,
    Sending,
    Searching,
}

#[derive(Debug)]
pub enum News {
    Folders {
        account: String,
        folders: Vec<Folder>,
    },
    /// La liste d'un dossier, du plus récent au plus ancien.
    Messages {
        account: String,
        folder: String,
        messages: Vec<Summary>,
    },
    Message {
        account: String,
        folder: String,
        uid: u32,
        message: Box<Parsed>,
    },
    Sent {
        account: String,
        result: Result<(), Trouble>,
    },
    Working {
        account: String,
        work: Work,
    },
    /// Le brouillon est gardé sur le serveur : (son dossier, son numéro s'il est connu), ou pourquoi il ne l'est pas.
    DraftSaved {
        account: String,
        result: Result<(String, Option<u32>), Trouble>,
    },
    /// Les messages du dossier dont le texte contient ce qui est cherché. `extra` : ceux qui ne sont pas parmi les
    /// plus récents gardés dans la liste (le serveur les a trouvés plus loin).
    Found {
        account: String,
        folder: String,
        text: String,
        uids: Vec<u32>,
        extra: Vec<Summary>,
    },
    /// Le serveur annonce du nouveau dans ce dossier (un message arrivé, parti, lu ailleurs).
    Changed {
        account: String,
        folder: String,
    },
    /// Une commande n'a pas abouti.
    Failed {
        account: String,
        why: Trouble,
    },
}

/// Le lien de la fenêtre vers le fil d'un compte. Le lâcher ferme ses connexions.
pub struct Engine {
    tx: mpsc::Sender<Command>,
    stop: Arc<AtomicBool>,
}

impl Engine {
    /// Met un compte au travail. `push` : guetter aussi le nouveau courrier sur une seconde connexion.
    pub fn start(account: Account, store: Store, push: bool, notify: impl Fn(News) + Send + Sync + 'static) -> Engine {
        let (tx, rx) = mpsc::channel();
        let notify: Notify = Arc::new(notify);
        let stop = Arc::new(AtomicBool::new(false));
        // une fois le compte lâché, rien de ce que son fil apprend encore ne s'écrit
        let store = store.until(stop.clone());
        let keys = Arc::new(Keys { account: account.clone(), store: store.clone(), cache: Default::default() });
        // le guet : sur un serveur qui sait prévenir (IDLE), le nouveau courrier arrive sans attendre
        if push {
            let (keys, store, stop, notify) = (keys.clone(), store.clone(), stop.clone(), notify.clone());
            std::thread::spawn(move || watch(keys, store, stop, notify));
        }
        std::thread::spawn(move || {
            let mut worker = Worker { account, store, keys, imap: None, selected: None, notify };
            let gone = worker.keys.store.clone();
            for command in rx {
                if gone.is_dead() && !matches!(command, Command::Send { .. } | Command::SaveDraft { .. }) {
                    continue;
                }
                worker.handle(command);
            }
            if let Some(imap) = worker.imap.take() {
                imap.logout();
            }
        });
        Engine { tx, stop }
    }

    pub fn send(&self, command: Command) {
        let _ = self.tx.send(command);
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Le guet d'un compte : une seconde connexion, ouverte sur la boîte de réception, qui attend que le serveur
/// annonce du nouveau (IDLE) et le dit aussitôt. Un serveur qui ne sait pas le faire est relevé à intervalles,
/// comme avant. Le guet s'arrête quand le compte est lâché.
fn watch(keys: Arc<Keys>, store: Store, stop: Arc<AtomicBool>, notify: Notify) {
    let account = keys.account.clone();
    let stopped = || stop.load(Ordering::Relaxed);
    // attend `secs` secondes, ou moins si l'on demande d'arrêter
    let pause = |secs: u64| {
        for _ in 0..secs * 4 {
            if stopped() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    };
    let mut backoff = 5;
    let mut told = std::time::Instant::now() - std::time::Duration::from_secs(5);
    while !stopped() {
        let inbox = store.folders(&account.id).into_iter().find(|f| f.role == Role::Inbox).map_or("INBOX".to_string(), |f| f.raw);
        let mut imap = match keys.imap() {
            Ok(imap) => imap,
            // refusé : insister ferait bloquer le compte par son serveur ; corrigé, le compte repart avec un nouveau guet
            Err(why) if why.needs_the_person() => return,
            Err(_) => {
                // pas de réseau : le fil du compte le dira ; on réessaie plus tard
                pause(backoff);
                backoff = (backoff * 2).min(300);
                continue;
            }
        };
        if !imap.can("IDLE") {
            imap.logout();
            return;
        }
        if imap.select(&inbox).is_err() {
            pause(backoff);
            backoff = (backoff * 2).min(300);
            continue;
        }
        let id = account.id.clone();
        let since = std::time::Instant::now();
        let result = imap.idle(&stopped, &mut || {
            // un serveur qui annonce sans arrêt ne submerge pas la fenêtre
            if told.elapsed() >= std::time::Duration::from_millis(500) {
                told = std::time::Instant::now();
                notify(News::Changed { account: id.clone(), folder: inbox.clone() });
            }
        });
        if result.is_ok() {
            imap.logout();
            return;
        }
        // la connexion est tombée (veille, réseau) : on se reconnecte, et ce qui a pu arriver entre-temps se relève
        if stopped() {
            return;
        }
        notify(News::Changed { account: account.id.clone(), folder: inbox });
        // un serveur qui coupe aussitôt n'est pas rappelé toutes les deux secondes
        backoff = if since.elapsed().as_secs() > 60 { 2 } else { (backoff * 2).min(300) };
        pause(backoff);
    }
}

/// De quoi s'identifier, partagé par le fil du compte et son guet.
enum Secret {
    Password(String),
    /// Un jeton du fournisseur (connexion Microsoft).
    Bearer(String),
}

struct Keys {
    account: Account,
    store: Store,
    /// Le jeton d'accès en cours et l'instant où le renouveler.
    cache: std::sync::Mutex<Option<(String, std::time::Instant)>>,
}

impl Keys {
    fn secret(&self) -> Result<Secret, Trouble> {
        let id = &self.account.id;
        match self.account.sign_in {
            SignIn::Password => self.store.password(id).map(Secret::Password).ok_or(Trouble::MissingPassword),
            SignIn::Microsoft => {
                let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
                if let Some((token, until)) = cache.as_ref()
                    && std::time::Instant::now() < *until
                {
                    return Ok(Secret::Bearer(token.clone()));
                }
                let provider = oauth::microsoft().ok_or(Trouble::Microsoft)?;
                let refresh = self.store.password(id).ok_or_else(|| Trouble::SignInAgain(String::new()))?;
                let tokens = oauth::refresh(&provider, &refresh).map_err(|e| match e {
                    oauth::Failure::Network(_) => Trouble::Unreachable("login.microsoftonline.com".into()),
                    oauth::Failure::Refused(m) => Trouble::SignInAgain(crate::trouble::words(&m)),
                })?;
                // Microsoft donne parfois un nouveau jeton de renouvellement : c'est lui qu'on garde
                if !tokens.refresh.is_empty() && tokens.refresh != refresh {
                    self.store.set_password(id, &self.account.user, &tokens.refresh);
                }
                let until = std::time::Instant::now() + tokens.expires.saturating_sub(std::time::Duration::from_secs(120));
                *cache = Some((tokens.access.clone(), until));
                Ok(Secret::Bearer(tokens.access))
            }
        }
    }

    /// Le jeton a été refusé : le prochain essai en demandera un neuf.
    fn forget(&self) {
        *self.cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Une connexion au serveur de réception, identifiée.
    fn imap(&self) -> Result<Imap, Trouble> {
        let a = &self.account;
        match self.secret()? {
            Secret::Password(p) => sign_in(a, &a.imap(), &p),
            Secret::Bearer(t) => {
                let trouble = |e: imap::Error| e.trouble(&a.imap_host);
                let mut imap = Imap::connect(&a.imap()).map_err(trouble)?;
                imap.login_token(&a.user, &t).map_err(|e| {
                    self.forget();
                    match e.trouble(&a.imap_host) {
                        Trouble::Refused(m) => Trouble::SignInAgain(m),
                        other => other,
                    }
                })?;
                Ok(imap)
            }
        }
    }
}

/// Une connexion au serveur de réception `server`, identifiée par mot de passe.
pub(crate) fn sign_in(a: &Account, server: &Endpoint, password: &str) -> Result<Imap, Trouble> {
    let trouble = |e: imap::Error| e.trouble(server.host);
    let mut refused = None;
    for user in a.imap_users() {
        let mut imap = Imap::connect(server).map_err(trouble)?;
        match imap.login(user, password) {
            Ok(()) => return Ok(imap),
            // l'autre façon d'écrire le nom, s'il y en a une
            Err(e @ imap::Error::SignIn(_)) => refused = Some(trouble(e)),
            Err(e) => return Err(trouble(e)),
        }
    }
    Err(refused.unwrap_or(Trouble::MissingPassword))
}

type Done = Result<(), Trouble>;

struct Worker {
    account: Account,
    store: Store,
    keys: Arc<Keys>,
    imap: Option<Imap>,
    /// Le dossier ouvert sur le serveur.
    selected: Option<String>,
    notify: Notify,
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl Worker {
    fn tell(&self, news: News) {
        (self.notify)(news);
    }

    fn working(&self, work: Work) {
        self.tell(News::Working { account: self.account.id.clone(), work });
    }

    fn handle(&mut self, command: Command) {
        let mut result = self.run(&command);
        // la connexion était tombée (veille, changement de réseau) : une nouvelle, et on recommence une fois
        if matches!(&result, Err(why) if why.is_network()) && self.imap.is_some() && !matches!(command, Command::Send { .. }) {
            self.imap = None;
            self.selected = None;
            result = self.run(&command);
        }
        if let Err(why) = result {
            self.imap = None;
            self.selected = None;
            // un envoi manqué a sa propre nouvelle : la fenêtre garde le message ouvert
            let account = self.account.id.clone();
            self.tell(match command {
                Command::Send { .. } => News::Sent { account, result: Err(why) },
                Command::SaveDraft { .. } => News::DraftSaved { account, result: Err(why) },
                _ => News::Failed { account, why },
            });
        }
        self.working(Work::Idle);
    }

    /// La connexion au serveur, ouverte et identifiée au besoin.
    fn imap(&mut self) -> Result<&mut Imap, Trouble> {
        if self.imap.is_none() {
            self.working(Work::Connecting);
            self.imap = Some(self.keys.imap()?);
            self.selected = None;
        }
        Ok(self.imap.as_mut().expect("just connected"))
    }

    /// Demande quelque chose au serveur de réception.
    fn ask<T>(&mut self, f: impl FnOnce(&mut Imap) -> imap::Result<T>) -> Result<T, Trouble> {
        let host = self.account.imap_host.clone();
        f(self.imap()?).map_err(|e| e.trouble(&host))
    }

    /// Ouvre le dossier sur le serveur s'il ne l'est pas déjà.
    fn open(&mut self, folder: &str) -> Done {
        if self.selected.as_deref() != Some(folder) {
            self.ask(|imap| imap.select(folder))?;
            self.selected = Some(folder.to_string());
        }
        Ok(())
    }

    /// Change la liste gardée d'un dossier et l'annonce à la fenêtre.
    fn update(&self, folder: &str, change: impl FnOnce(&mut Vec<Summary>)) {
        let id = &self.account.id;
        let mut listing = self.store.listing(id, folder);
        change(&mut listing.messages);
        self.store.save_listing(id, folder, &listing);
        self.tell(News::Messages { account: id.clone(), folder: folder.to_string(), messages: listing.messages });
    }

    fn run(&mut self, command: &Command) -> Done {
        match command {
            Command::Sync { folder } => self.sync(folder),
            Command::Read { folder, uid } => self.read(folder, *uid),
            Command::Flag { folder, uids, flag, on } => {
                self.open(folder)?;
                self.ask(|imap| imap.set_flag(uids, flag, *on))?;
                self.update(folder, |list| {
                    for m in list.iter_mut().filter(|m| uids.contains(&m.uid)) {
                        match *flag {
                            "\\Seen" => m.flags.seen = *on,
                            "\\Flagged" => m.flags.flagged = *on,
                            _ => {}
                        }
                    }
                });
                Ok(())
            }
            Command::Move { folder, uids, to } => {
                self.open(folder)?;
                self.ask(|imap| imap.move_to(uids, to))?;
                self.update(folder, |list| list.retain(|m| !uids.contains(&m.uid)));
                Ok(())
            }
            Command::Remove { folder, uids } => {
                self.open(folder)?;
                self.ask(|imap| imap.remove(uids))?;
                self.update(folder, |list| list.retain(|m| !uids.contains(&m.uid)));
                Ok(())
            }
            Command::Send { draft, drop_draft } => {
                self.send(draft)?;
                // le brouillon qu'il remplace n'a plus lieu d'être ; s'il reste, ce n'est pas un envoi manqué
                if let Some((folder, uid)) = drop_draft {
                    let _ = self.drop_message(folder, *uid);
                }
                Ok(())
            }
            Command::SaveDraft { draft, replace } => self.save_draft(draft, replace.as_ref()),
            Command::Search { folder, text } => self.search(folder, text),
        }
    }

    /// Retire un message d'un dossier sur le serveur et de la liste gardée.
    fn drop_message(&mut self, folder: &str, uid: u32) -> Done {
        self.open(folder)?;
        self.ask(|imap| imap.remove(&[uid]))?;
        if !self.store.listing(&self.account.id, folder).messages.is_empty() {
            self.update(folder, |list| list.retain(|m| m.uid != uid));
        }
        Ok(())
    }

    fn save_draft(&mut self, draft: &Draft, replace: Option<&(String, u32)>) -> Done {
        self.working(Work::Sending);
        let id = self.account.id.clone();
        let Some(drafts) = self.store.folders(&id).into_iter().find(|f| f.role == Role::Drafts) else {
            return Err(Trouble::NoDrafts);
        };
        let unique = std::collections::hash_map::RandomState::new().build_hasher().finish();
        let raw = message::build_kept(draft, now(), unique);
        let uid = self.ask(|imap| imap.append_draft(&drafts.raw, &raw))?;
        if let Some((folder, old)) = replace {
            let _ = self.drop_message(folder, *old);
        }
        self.tell(News::DraftSaved { account: id, result: Ok((drafts.raw, uid)) });
        Ok(())
    }

    /// Cherche dans le texte des messages : d'abord ceux gardés sur ce PC (la réponse vient tout de suite, même
    /// sans connexion), puis le serveur, qui connaît aussi les plus anciens.
    fn search(&mut self, folder: &str, text: &str) -> Done {
        let words: Vec<String> = message::fold(text).split_whitespace().map(str::to_string).collect();
        if words.is_empty() {
            return Ok(());
        }
        let id = self.account.id.clone();
        let listing = self.store.listing(&id, folder);
        let mut found: Vec<u32> = listing
            .messages
            .iter()
            .filter(|m| {
                self.store.body(&id, folder, m.uid).is_some_and(|raw| {
                    let body = message::fold(&message::parse(&raw).text);
                    words.iter().all(|w| body.contains(w.as_str()))
                })
            })
            .map(|m| m.uid)
            .collect();
        let tell = |worker: &Worker, uids: &[u32], extra: Vec<Summary>| {
            worker.tell(News::Found { account: id.clone(), folder: folder.to_string(), text: text.to_string(), uids: uids.to_vec(), extra });
        };
        tell(self, &found, vec![]);
        self.working(Work::Searching);
        // le serveur cherche avec les mots tels qu'ils ont été tapés (il ignore souvent la casse, pas les accents)
        let typed: Vec<String> = text.split_whitespace().map(str::to_string).collect();
        self.open(folder)?;
        let on_server = self.ask(|imap| imap.search_text(&typed))?;
        let known: std::collections::HashSet<u32> = listing.messages.iter().map(|m| m.uid).collect();
        // trouvés plus loin que les messages gardés : leurs lignes de liste (les plus récents, cinquante au plus)
        let mut farther: Vec<u32> = on_server.iter().copied().filter(|u| !known.contains(u)).collect();
        farther.sort_unstable_by(|a, b| b.cmp(a));
        farther.truncate(50);
        let mut extra = if farther.is_empty() { vec![] } else { self.ask(|imap| imap.summaries(&farther))? };
        extra.sort_by(|a, b| b.date.cmp(&a.date).then(b.uid.cmp(&a.uid)));
        found.extend(on_server);
        found.sort_unstable();
        found.dedup();
        tell(self, &found, extra);
        Ok(())
    }

    fn sync(&mut self, wanted: &str) -> Done {
        self.working(Work::Syncing);
        let id = self.account.id.clone();
        let folders = self.ask(|imap| imap.folders())?;
        self.store.save_folders(&id, &folders);
        self.tell(News::Folders { account: id.clone(), folders: folders.clone() });
        // le dossier demandé n'existe plus : la boîte de réception
        let usable = |raw: &str| folders.iter().any(|f| f.raw == raw && !f.no_select);
        let folder = if usable(wanted) {
            wanted.to_string()
        } else {
            match folders.iter().find(|f| f.role == Role::Inbox) {
                Some(inbox) => inbox.raw.clone(),
                None => return Ok(()),
            }
        };
        // toujours rouvrir : c'est ce qui donne le nombre de messages du moment
        let mailbox = self.ask(|imap| imap.select(&folder))?;
        self.selected = Some(folder.clone());
        let mut listing = self.store.listing(&id, &folder);
        if listing.uid_validity != mailbox.uid_validity {
            // le serveur a refait le dossier : les numéros qu'on gardait ne désignent plus les mêmes messages
            self.store.clear_folder(&id, &folder);
            listing = Listing { uid_validity: mailbox.uid_validity, messages: vec![] };
        }
        let on_server: Vec<(u32, Flags)> = if mailbox.exists == 0 { vec![] } else { self.ask(|imap| imap.recent_flags(mailbox.exists, LIMIT as u32))? };
        let recent = &on_server[on_server.len().saturating_sub(LIMIT)..];
        let mut known: HashMap<u32, Summary> = listing.messages.drain(..).map(|m| (m.uid, m)).collect();
        let missing: Vec<u32> = recent.iter().map(|(uid, _)| *uid).filter(|uid| !known.contains_key(uid)).collect();
        // les plus récents d'abord
        for batch in missing.rchunks(BATCH) {
            for summary in self.ask(|imap| imap.summaries(batch))? {
                known.insert(summary.uid, summary);
            }
        }
        let mut messages: Vec<Summary> = recent
            .iter()
            .filter_map(|(uid, flags)| {
                let mut m = known.remove(uid)?;
                m.flags = *flags;
                Some(m)
            })
            .collect();
        messages.sort_by(|a, b| b.date.cmp(&a.date).then(b.uid.cmp(&a.uid)));
        listing.messages = messages;
        self.store.save_listing(&id, &folder, &listing);
        self.store.prune_bodies(&id, &folder, &listing.messages.iter().map(|m| m.uid).collect::<Vec<_>>());
        self.tell(News::Messages { account: id, folder, messages: listing.messages });
        Ok(())
    }

    fn read(&mut self, folder: &str, uid: u32) -> Done {
        let id = self.account.id.clone();
        let raw = match self.store.body(&id, folder, uid) {
            Some(raw) => raw,
            None => {
                self.working(Work::Reading);
                self.open(folder)?;
                let raw = self.ask(|imap| imap.body(uid))?;
                self.store.save_body(&id, folder, uid, &raw);
                raw
            }
        };
        let mut parsed = message::parse(&raw);
        parsed.summary.uid = uid;
        let unread = self.store.listing(&id, folder).messages.iter().any(|m| m.uid == uid && !m.flags.seen);
        parsed.summary.flags.seen = true;
        self.tell(News::Message { account: id, folder: folder.to_string(), uid, message: Box::new(parsed) });
        if unread {
            // la liste change tout de suite ; le serveur l'apprend ensuite
            self.update(folder, |list| list.iter_mut().filter(|m| m.uid == uid).for_each(|m| m.flags.seen = true));
            self.open(folder)?;
            self.ask(|imap| imap.set_flag(&[uid], "\\Seen", true))?;
        }
        Ok(())
    }

    fn send(&mut self, draft: &Draft) -> Done {
        self.working(Work::Sending);
        // une adresse mal écrite dans un champ (une copie cachée surtout) ne doit pas être oubliée sans rien dire
        let fields = [&draft.to, &draft.cc, &draft.bcc];
        if message::addresses(&draft.to).is_empty() || fields.iter().any(|f| !f.trim().is_empty() && message::addresses(f).is_empty()) {
            return Err(Trouble::Recipients);
        }
        let to: Vec<String> = fields.into_iter().flat_map(|field| message::addresses(field)).collect();
        let (unique, at) = (std::collections::hash_map::RandomState::new().build_hasher().finish(), now());
        let raw = message::build(draft, at, unique);
        let (secret, bearer) = match self.keys.secret()? {
            Secret::Password(p) => (p, false),
            Secret::Bearer(t) => (t, true),
        };
        let a = self.account.clone();
        let server = smtp::Server { endpoint: a.smtp(), user: &a.user, password: &secret, bearer };
        smtp::send(&server, &a.email, &to, &raw).inspect_err(|_| {
            if bearer {
                self.keys.forget();
            }
        })?;
        self.tell(News::Sent { account: a.id.clone(), result: Ok(()) });
        // La copie dans « Envoyés ». Gmail la range lui-même : l'y déposer la mettrait en double. Si elle échoue,
        // le message est parti quand même : on ne le signale pas comme un envoi manqué.
        if !a.smtp_host.to_lowercase().contains("gmail")
            && let Some(sent) = self.store.folders(&a.id).into_iter().find(|f| f.role == Role::Sent)
            && let Ok(imap) = self.imap()
        {
            // la copie gardée se souvient de la copie cachée
            let _ = imap.append(&sent.raw, &message::build_kept(draft, at, unique));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{imap::tests::stage, net::Security};
    use std::time::Duration;

    #[test]
    fn syncs_and_reads_through_a_scripted_server() {
        let header = "Subject: Bonjour\r\nFrom: Ann <ann@example.com>\r\nTo: sam@example.com\r\nDate: Tue, 10 Nov 2026 12:00:00 +0000\r\nMessage-ID: <m1@example.com>\r\n\r\n";
        let old = "Subject: Plus ancien\r\nFrom: bob@example.com\r\nDate: Mon, 09 Nov 2026 12:00:00 +0000\r\n\r\n";
        let body = "Subject: Bonjour\r\nFrom: Ann <ann@example.com>\r\n\r\nLe texte.\r\n";
        let port = stage(
            "* OK ready\r\n",
            vec![
                ("CAPABILITY", "* CAPABILITY IMAP4rev1 MOVE\r\n{tag} OK\r\n".into()),
                ("LOGIN \"sam\" \"pw\"", "{tag} OK\r\n".into()),
                ("CAPABILITY", "* CAPABILITY IMAP4rev1 MOVE\r\n{tag} OK\r\n".into()),
                ("LIST", "* LIST () \"/\" INBOX\r\n* LIST (\\Trash) \"/\" Trash\r\n{tag} OK\r\n".into()),
                ("SELECT \"INBOX\"", "* 2 EXISTS\r\n* OK [UIDVALIDITY 5] ok\r\n{tag} OK\r\n".into()),
                ("FETCH 1:* (UID FLAGS)", "* 1 FETCH (UID 3 FLAGS (\\Seen))\r\n* 2 FETCH (UID 4 FLAGS ())\r\n{tag} OK\r\n".into()),
                (
                    "UID FETCH 3:4 (UID FLAGS RFC822.SIZE",
                    format!(
                        "* 1 FETCH (UID 3 RFC822.SIZE 50 BODY[HEADER.FIELDS (X)] {{{}}}\r\n{old})\r\n* 2 FETCH (UID 4 RFC822.SIZE 99 BODY[HEADER.FIELDS (X)] {{{}}}\r\n{header})\r\n{{tag}} OK\r\n",
                        old.len(),
                        header.len()
                    ),
                ),
                ("UID FETCH 4 (BODY.PEEK[])", format!("* 2 FETCH (UID 4 BODY[] {{{}}}\r\n{body})\r\n{{tag}} OK\r\n", body.len())),
                ("UID STORE 4 +FLAGS.SILENT (\\Seen)", "{tag} OK\r\n".into()),
                ("UID MOVE 3 \"Trash\"", "{tag} OK\r\n".into()),
                ("LOGOUT", "* BYE\r\n{tag} OK\r\n".into()),
            ],
        );
        let dir = std::env::temp_dir().join(format!("plume-mail-engine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::at(dir.clone());
        let mut account = Account::guess("Sam", "sam@example.com");
        (account.id, account.user, account.imap_host, account.imap_port, account.imap_security) =
            ("a1".into(), "sam".into(), "127.0.0.1".into(), port, Security::Plain);
        store.set_password("a1", "sam", "pw");
        let (tx, rx) = mpsc::channel();
        let engine = Engine::start(account, store.clone(), false, move |news| {
            let _ = tx.send(news);
        });
        // attend la prochaine nouvelle qui n'est pas « en train de... »
        let next = || loop {
            match rx.recv_timeout(Duration::from_secs(10)).expect("news") {
                News::Working { .. } => continue,
                other => return other,
            }
        };
        engine.send(Command::Sync { folder: "INBOX".into() });
        match next() {
            News::Folders { folders, .. } => {
                assert_eq!(folders.iter().map(|f| (f.name.as_str(), f.role)).collect::<Vec<_>>(), [("INBOX", Role::Inbox), ("Trash", Role::Trash)])
            }
            other => panic!("{other:?}"),
        }
        match next() {
            // du plus récent au plus ancien ; les drapeaux sont ceux du serveur
            News::Messages { folder, messages, .. } => {
                assert_eq!(folder, "INBOX");
                assert_eq!(
                    messages.iter().map(|m| (m.uid, m.subject.as_str(), m.flags.seen)).collect::<Vec<_>>(),
                    [(4, "Bonjour", false), (3, "Plus ancien", true)]
                );
            }
            other => panic!("{other:?}"),
        }
        engine.send(Command::Read { folder: "INBOX".into(), uid: 4 });
        match next() {
            News::Message { uid, message, .. } => assert_eq!((uid, message.text.as_str(), message.summary.from_name.as_str()), (4, "Le texte.", "Ann")),
            other => panic!("{other:?}"),
        }
        match next() {
            News::Messages { messages, .. } => assert!(messages[0].flags.seen),
            other => panic!("{other:?}"),
        }
        engine.send(Command::Move { folder: "INBOX".into(), uids: vec![3], to: "Trash".into() });
        match next() {
            News::Messages { messages, .. } => assert_eq!(messages.iter().map(|m| m.uid).collect::<Vec<_>>(), [4]),
            other => panic!("{other:?}"),
        }
        // tout cela est sur le disque : la boîte se rouvre sans serveur
        assert_eq!(store.listing("a1", "INBOX").messages.len(), 1);
        assert_eq!(store.body("a1", "INBOX", 4).as_deref(), Some(body.as_bytes()));
        assert_eq!(store.folders("a1").len(), 2);
        drop(engine);
        std::thread::sleep(Duration::from_millis(150));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// La copie cachée : ses destinataires reçoivent le message (RCPT TO), mais n'apparaissent nulle part dans ce
    /// qui part ; une adresse mal écrite dans n'importe quel champ arrête l'envoi au lieu d'être oubliée.
    #[test]
    fn bcc_reaches_its_people_and_stays_hidden() {
        let dir = std::env::temp_dir().join(format!("plume-mail-bcc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::at(dir.clone());
        let mut account = Account::guess("Sam", "sam@example.com");
        let (port, seen) = crate::smtp::tests::stage("AUTH PLAIN LOGIN");
        (account.id, account.user, account.smtp_host, account.smtp_port, account.smtp_security) =
            ("a1".into(), "sam".into(), "127.0.0.1".into(), port, Security::Plain);
        store.set_password("a1", "sam", "pw");
        let (tx, rx) = mpsc::channel();
        let engine = Engine::start(account, store.clone(), false, move |news| {
            let _ = tx.send(news);
        });
        let next = || loop {
            match rx.recv_timeout(Duration::from_secs(10)).expect("news") {
                News::Sent { result, .. } => return result,
                _ => continue,
            }
        };
        let draft = |bcc: &str, cc: &str| Draft {
            from: "sam@example.com".into(),
            to: "ann@example.com".into(),
            cc: cc.into(),
            bcc: bcc.into(),
            subject: "Hi".into(),
            text: "Hello".into(),
            ..Draft::default()
        };
        // mal écrites : rien ne part (le serveur de théâtre n'est pas appelé)
        for (bcc, cc) in [("oops", ""), ("secret@example.com, oops", ""), ("", "carl@example.com, oops")] {
            engine.send(Command::Send { draft: Box::new(draft(bcc, cc)), drop_draft: None });
            assert_eq!(next(), Err(Trouble::Recipients), "{bcc} / {cc}");
        }
        engine.send(Command::Send { draft: Box::new(draft("secret@example.com; Hidden Person <hidden@example.org>", "carl@example.com")), drop_draft: None });
        assert_eq!(next(), Ok(()));
        let seen = seen.recv_timeout(Duration::from_secs(10)).expect("the fake server saw the message");
        let rcpt: Vec<&str> = seen.iter().filter(|l| l.starts_with("RCPT TO:")).map(String::as_str).collect();
        assert_eq!(rcpt, ["RCPT TO:<ann@example.com>", "RCPT TO:<carl@example.com>", "RCPT TO:<secret@example.com>", "RCPT TO:<hidden@example.org>"]);
        let data = seen.iter().skip_while(|l| *l != "DATA").cloned().collect::<Vec<_>>().join("\n");
        assert!(data.contains("To: ann@example.com") && data.contains("Cc: carl@example.com"), "{data}");
        assert!(!data.contains("secret@") && !data.contains("hidden@") && !data.contains("Hidden") && !data.to_lowercase().contains("bcc"), "{data}");
        drop(engine);
        std::thread::sleep(Duration::from_millis(150));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
