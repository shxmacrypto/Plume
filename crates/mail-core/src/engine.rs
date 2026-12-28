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
    cell::Cell,
    collections::{HashMap, VecDeque},
    hash::{BuildHasher, Hasher},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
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
    /// List `LIMIT` more messages of this folder: the ones just older than those already listed. They stay listed as long
    /// as this account works.
    Older {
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
        /// How many older ones the server has beyond these.
        older: usize,
    },
    /// These messages have left their folder (moved, or removed for good).
    Left {
        account: String,
        folder: String,
        uids: Vec<u32>,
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
    /// The message left, but no copy of it could be put in "Sent" (it is not sent again for that).
    NoCopy {
        account: String,
        why: Trouble,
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
    /// Une commande n'a pas abouti. `stayed`: the messages it should have taken out of their folder, still there.
    Failed {
        account: String,
        why: Trouble,
        stayed: Option<(String, Vec<u32>)>,
    },
}

/// Le lien de la fenêtre vers le fil d'un compte. Le lâcher ferme ses connexions.
pub struct Engine {
    tx: mpsc::Sender<Command>,
    stop: Arc<AtomicBool>,
    /// The commands that change something on the server and are not finished.
    owed: Arc<AtomicUsize>,
}

/// This command changes something on the server: closing before it is done would lose it.
fn changes(command: &Command) -> bool {
    !matches!(command, Command::Sync { .. } | Command::Older { .. } | Command::Read { .. } | Command::Search { .. })
}

impl Engine {
    /// Met un compte au travail. `push` : guetter aussi le nouveau courrier sur une seconde connexion.
    pub fn start(account: Account, store: Store, push: bool, notify: impl Fn(News) + Send + Sync + 'static) -> Engine {
        let (tx, rx) = mpsc::channel();
        let notify: Notify = Arc::new(notify);
        let stop = Arc::new(AtomicBool::new(false));
        let owed = Arc::new(AtomicUsize::new(0));
        let debt = owed.clone();
        // une fois le compte lâché, rien de ce que son fil apprend encore ne s'écrit
        let store = store.until(stop.clone());
        let keys = Arc::new(Keys { account: account.clone(), store: store.clone(), cache: Default::default(), unsaved: Default::default() });
        // le guet : sur un serveur qui sait prévenir (IDLE), le nouveau courrier arrive sans attendre
        if push {
            let (keys, store, stop, notify) = (keys.clone(), store.clone(), stop.clone(), notify.clone());
            std::thread::spawn(move || watch(keys, store, stop, notify));
        }
        std::thread::spawn(move || {
            let mut worker = Worker {
                account,
                store,
                keys,
                imap: None,
                selected: None,
                notify,
                rx,
                queue: VecDeque::new(),
                limits: HashMap::new(),
                opened: None,
                stamp: (0, 0),
                rebuilt: None,
                owed: debt,
            };
            let gone = worker.keys.store.clone();
            while let Some(command) = worker.next() {
                if gone.is_dead() && !matches!(command, Command::Send { .. } | Command::SaveDraft { .. }) {
                    worker.settle(&command);
                    continue;
                }
                // asked again since: the later one does the same with fresher news
                let again = match &command {
                    Command::Search { .. } => worker.waits(|c| matches!(c, Command::Search { .. })),
                    Command::Sync { folder } => worker.waits(|c| matches!(c, Command::Sync { folder: later } if later == folder)),
                    _ => false,
                };
                if !again {
                    worker.handle(command);
                }
            }
            if let Some(imap) = worker.imap.take() {
                imap.logout();
            }
        });
        Engine { tx, stop, owed }
    }

    pub fn send(&self, command: Command) {
        if changes(&command) {
            self.owed.fetch_add(1, Ordering::Relaxed);
        }
        let _ = self.tx.send(command);
    }

    /// Something asked for is not done on the server yet (a message leaving and its copy, a move, a mark): a window that
    /// closes waits for it. The end of each command is followed by `Working { work: Idle }`.
    pub fn owes(&self) -> bool {
        self.owed.load(Ordering::Relaxed) > 0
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
    let told = Cell::new(std::time::Instant::now() - std::time::Duration::from_secs(5));
    // a change came right after another one: told a moment later
    let late = Cell::new(false);
    // nobody was watching for a while: what came in meanwhile is told once the watch is on again
    let mut missed = false;
    while !stopped() {
        let inbox = store.folders(&account.id).into_iter().find(|f| f.role == Role::Inbox).map_or("INBOX".to_string(), |f| f.raw);
        let mut imap = match keys.imap() {
            Ok(imap) => imap,
            // refusé : insister ferait bloquer le compte par son serveur ; corrigé, le compte repart avec un nouveau guet
            Err(why) if why.needs_the_person() => return,
            Err(_) => {
                // pas de réseau : le fil du compte le dira ; on réessaie plus tard
                missed = true;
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
            missed = true;
            pause(backoff);
            backoff = (backoff * 2).min(300);
            continue;
        }
        let id = account.id.clone();
        let since = std::time::Instant::now();
        // un serveur qui annonce sans arrêt ne submerge pas la fenêtre
        let changed = || {
            let soon = told.get().elapsed() < std::time::Duration::from_millis(500);
            late.set(soon);
            if !soon {
                told.set(std::time::Instant::now());
                notify(News::Changed { account: id.clone(), folder: inbox.clone() });
            }
        };
        // (`idle` asks whether to stop every two seconds without news: the time to say what was held back)
        let quiet = || {
            if late.get() {
                changed();
            }
            stopped()
        };
        // (IDLE only says what comes after it)
        if std::mem::replace(&mut missed, true) && !stopped() {
            changed();
        }
        let result = imap.idle(&quiet, &mut || changed());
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
    /// Un jeton de renouvellement neuf que Windows n'a pas pu garder : c'est lui qui sert (l'ancien ne vaut sans doute
    /// plus), et il est proposé de nouveau au Gestionnaire d'identification à chaque renouvellement.
    unsaved: std::sync::Mutex<Option<String>>,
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
                let mut unsaved = self.unsaved.lock().unwrap_or_else(|e| e.into_inner());
                let refresh = match unsaved.clone() {
                    Some(r) => r,
                    None => self.store.password(id).ok_or_else(|| Trouble::SignInAgain(String::new()))?,
                };
                let tokens = oauth::refresh(&provider, &refresh).map_err(|e| match e {
                    oauth::Failure::Network(_) => Trouble::Unreachable("login.microsoftonline.com".into()),
                    oauth::Failure::Refused(m) => Trouble::SignInAgain(crate::trouble::words(&m)),
                })?;
                // Microsoft donne parfois un nouveau jeton de renouvellement : c'est lui qu'on garde ; s'il n'a pas pu être
                // écrit, il reste ici et l'écriture est retentée la fois suivante
                let newest = if tokens.refresh.is_empty() { refresh } else { tokens.refresh.clone() };
                if unsaved.is_some() || newest != self.store.password(id).unwrap_or_default() {
                    *unsaved = (!self.store.set_password(id, &self.account.user, &newest)).then_some(newest);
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
    rx: mpsc::Receiver<Command>,
    /// The commands already taken from the window, in order.
    queue: VecDeque<Command>,
    /// How many messages of a folder are listed, when more than usual were asked for.
    limits: HashMap<String, usize>,
    /// The message being read: its text stays on this PC even when it is not one of the listed ones.
    opened: Option<(String, u32)>,
    /// What makes the message of this command unique, and its time: the same when the command is tried again.
    stamp: (u64, i64),
    /// The server made this folder anew: its numbers do not mean the same messages any more.
    rebuilt: Option<String>,
    owed: Arc<AtomicUsize>,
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

    /// The next command: one already taken, or the next the window gives. None: the account is over.
    fn next(&mut self) -> Option<Command> {
        self.take_waiting();
        self.queue.pop_front().or_else(|| self.rx.recv().ok())
    }

    fn take_waiting(&mut self) {
        while let Ok(command) = self.rx.try_recv() {
            self.queue.push_back(command);
        }
    }

    /// Such a command waits.
    fn waits(&mut self, like: impl Fn(&Command) -> bool) -> bool {
        self.take_waiting();
        self.queue.iter().any(like)
    }

    fn settle(&self, command: &Command) {
        if changes(command) {
            self.owed.fetch_sub(1, Ordering::Relaxed);
        }
    }

    fn hang_up(&mut self) {
        self.imap = None;
        self.selected = None;
    }

    /// Does something with the server; if the connection had fallen (sleep, change of network), once more on a new one
    /// (`f` is then told that it is a second try).
    fn twice(&mut self, f: impl Fn(&mut Worker, bool) -> Done) -> Done {
        match f(self, false) {
            Err(why) if why.is_network() && self.imap.is_some() => {
                self.hang_up();
                f(self, true)
            }
            other => other,
        }
    }

    fn handle(&mut self, command: Command) {
        self.stamp = (std::collections::hash_map::RandomState::new().build_hasher().finish(), now());
        let result = match &command {
            // a message is never sent twice; what follows its departure has its own second try
            Command::Send { .. } => self.run(&command, false),
            _ => self.twice(|worker, again| worker.run(&command, again)),
        };
        self.settle(&command);
        if let Err(why) = result {
            self.hang_up();
            // un envoi manqué a sa propre nouvelle : la fenêtre garde le message ouvert
            let account = self.account.id.clone();
            self.tell(match command {
                Command::Send { .. } => News::Sent { account, result: Err(why) },
                Command::SaveDraft { .. } => News::DraftSaved { account, result: Err(why) },
                Command::Move { folder, uids, .. } | Command::Remove { folder, uids } => News::Failed { account, why, stayed: Some((folder, uids)) },
                _ => News::Failed { account, why, stayed: None },
            });
        }
        if let Some(folder) = self.rebuilt.take()
            && self.sync(&folder).is_err()
        {
            self.hang_up();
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

    /// Ouvre le dossier sur le serveur s'il ne l'est pas déjà. A folder the server has made anew since it was listed is not
    /// touched: the numbers asked for would be those of other messages.
    fn open(&mut self, folder: &str) -> Done {
        if self.selected.as_deref() != Some(folder) {
            let mailbox = self.ask(|imap| imap.select(folder))?;
            let listed = self.store.listing(&self.account.id, folder).uid_validity;
            if listed != 0 && mailbox.uid_validity != 0 && listed != mailbox.uid_validity {
                self.selected = None;
                self.rebuilt = Some(folder.to_string());
                return Err(Trouble::Gone);
            }
            self.selected = Some(folder.to_string());
        }
        Ok(())
    }

    /// The number of the message that has this Message-ID in a folder.
    fn look_for(&mut self, folder: &str, id: &str) -> Result<Option<u32>, Trouble> {
        if id.is_empty() {
            return Ok(None);
        }
        // (the folder is opened as it is now, not as it was listed: `open` will look at it again)
        self.selected = None;
        self.ask(|imap| imap.select(folder))?;
        Ok(self.ask(|imap| imap.find_message_id(id))?.last().copied())
    }

    /// Change la liste gardée d'un dossier et l'annonce à la fenêtre.
    fn update(&self, folder: &str, change: impl FnOnce(&mut Vec<Summary>)) {
        let id = &self.account.id;
        let mut listing = self.store.listing(id, folder);
        change(&mut listing.messages);
        self.store.save_listing(id, folder, &listing);
        self.tell(News::Messages { account: id.clone(), folder: folder.to_string(), messages: listing.messages, older: listing.older });
    }

    /// Messages have left a folder: the kept list and the window know it.
    fn left(&self, folder: &str, uids: &[u32]) {
        self.update(folder, |list| list.retain(|m| !uids.contains(&m.uid)));
        self.tell(News::Left { account: self.account.id.clone(), folder: folder.to_string(), uids: uids.to_vec() });
    }

    /// `again`: the connection fell the first time, and part of it may have been done.
    fn run(&mut self, command: &Command, again: bool) -> Done {
        match command {
            Command::Sync { folder } => self.sync(folder),
            Command::Older { folder } => {
                if !again {
                    *self.limits.entry(folder.clone()).or_insert(LIMIT) += LIMIT;
                }
                self.sync(folder)
            }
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
                self.left(folder, uids);
                Ok(())
            }
            Command::Remove { folder, uids } => {
                self.open(folder)?;
                self.ask(|imap| imap.remove(uids))?;
                self.left(folder, uids);
                Ok(())
            }
            Command::Send { draft, drop_draft } => {
                self.send(draft)?;
                // it has left: whatever happens now is not a failed send. The connection to the incoming server may have
                // fallen while the message was going (a large file, a slow line): both steps have a second try
                if let Err(why) = self.twice(|worker, again| worker.keep_copy(draft, again)) {
                    if why != Trouble::NoSent {
                        self.hang_up();
                    }
                    self.tell(News::NoCopy { account: self.account.id.clone(), why });
                }
                // le brouillon qu'il remplace n'a plus lieu d'être
                if let Some((folder, uid)) = drop_draft {
                    let _ = self.twice(|worker, _| worker.drop_message(folder, *uid));
                }
                Ok(())
            }
            Command::SaveDraft { draft, replace } => self.save_draft(draft, replace.as_ref(), again),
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

    fn save_draft(&mut self, draft: &Draft, replace: Option<&(String, u32)>, again: bool) -> Done {
        self.working(Work::Sending);
        let id = self.account.id.clone();
        let Some(drafts) = imap::folder_of(&self.store.folders(&id), Role::Drafts).cloned() else {
            return Err(Trouble::NoDrafts);
        };
        let raw = message::build_kept(draft, self.stamp.1, self.stamp.0);
        let name = message::summary(&raw).message_id;
        // the first try may have reached the server, its answer alone being lost: the draft is not left there twice
        let mut uid = if again { self.look_for(&drafts.raw, &name)? } else { None };
        if uid.is_none() {
            uid = self.ask(|imap| imap.append_draft(&drafts.raw, &raw))?;
        }
        // un serveur qui ne donne pas son numéro (sans UIDPLUS) : on le retrouve par son identifiant, pour que la version
        // suivante le remplace et que l'envoi le retire
        if uid.is_none() {
            uid = self.look_for(&drafts.raw, &name)?;
        }
        if let Some((folder, old)) = replace {
            let _ = self.twice(|worker, _| worker.drop_message(folder, *old));
        }
        self.tell(News::DraftSaved { account: id, result: Ok((drafts.raw, uid)) });
        Ok(())
    }

    /// Puts the copy of a message that has just left in "Sent". Gmail files it itself: a second one would show twice.
    fn keep_copy(&mut self, draft: &Draft, again: bool) -> Done {
        if self.account.smtp_host.to_lowercase().contains("gmail") {
            return Ok(());
        }
        let mut folders = self.store.folders(&self.account.id);
        if folders.is_empty() {
            // an account that sends before its first check
            folders = self.ask(|imap| imap.folders())?;
        }
        let sent = imap::folder_of(&folders, Role::Sent).ok_or(Trouble::NoSent)?;
        // (la copie gardée se souvient de la copie cachée)
        let raw = message::build_kept(draft, self.stamp.1, self.stamp.0);
        if again && self.look_for(&sent.raw, &message::summary(&raw).message_id)?.is_some() {
            return Ok(());
        }
        self.ask(|imap| imap.append(&sent.raw, &raw))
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
        let mut found: Vec<u32> = vec![];
        for m in &listing.messages {
            // a message to open does not wait for hundreds of others to be read; a newer search replaces this one
            if self.waits(|c| matches!(c, Command::Read { .. } | Command::Search { .. })) {
                if !self.waits(|c| matches!(c, Command::Search { .. })) {
                    self.queue.push_back(Command::Search { folder: folder.to_string(), text: text.to_string() });
                }
                return Ok(());
            }
            let has = self.store.body(&id, folder, m.uid).is_some_and(|raw| {
                let body = message::fold(&message::parse(&raw).text);
                words.iter().all(|w| body.contains(w.as_str()))
            });
            if has {
                found.push(m.uid);
            }
        }
        found.sort_unstable();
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
            listing = Listing { uid_validity: mailbox.uid_validity, ..Listing::default() };
        }
        let limit = self.limits.get(&folder).copied().unwrap_or(LIMIT);
        let on_server: Vec<(u32, Flags)> = if mailbox.exists == 0 { vec![] } else { self.ask(|imap| imap.recent_flags(mailbox.exists, limit as u32))? };
        let recent = &on_server[on_server.len().saturating_sub(limit)..];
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
        listing.older = (mailbox.exists as usize).saturating_sub(recent.len());
        self.store.save_listing(&id, &folder, &listing);
        let open = self.opened.iter().filter(|(f, _)| *f == folder).map(|(_, uid)| *uid);
        self.store.prune_bodies(&id, &folder, &listing.messages.iter().map(|m| m.uid).chain(open).collect::<Vec<_>>());
        self.tell(News::Messages { account: id, folder, messages: listing.messages, older: listing.older });
        Ok(())
    }

    fn read(&mut self, folder: &str, uid: u32) -> Done {
        let id = self.account.id.clone();
        self.opened = Some((folder.to_string(), uid));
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
        // (one a search found among the oldest is not in the kept list: only the server knows if it was read)
        let listed = self.store.listing(&id, folder).messages.into_iter().find(|m| m.uid == uid).map(|m| m.flags.seen);
        parsed.summary.flags.seen = true;
        self.tell(News::Message { account: id, folder: folder.to_string(), uid, message: Box::new(parsed) });
        if listed != Some(true) {
            // le serveur d'abord : la liste gardée ne dit « lu » que ce qu'il sait (la fenêtre le montre déjà)
            self.open(folder)?;
            self.ask(|imap| imap.set_flag(&[uid], "\\Seen", true))?;
            if listed.is_some() {
                self.update(folder, |list| list.iter_mut().filter(|m| m.uid == uid).for_each(|m| m.flags.seen = true));
            }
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
        let to: Vec<String> = fields.into_iter().flat_map(|field| message::addresses(field)).map(|a| message::on_the_wire(&a)).collect();
        let raw = message::build(draft, self.stamp.1, self.stamp.0);
        let (secret, bearer) = match self.keys.secret()? {
            Secret::Password(p) => (p, false),
            Secret::Bearer(t) => (t, true),
        };
        let a = self.account.clone();
        let server = smtp::Server { endpoint: a.smtp(), user: &a.user, password: &secret, bearer };
        smtp::send(&server, &message::on_the_wire(&a.email), &to, &raw).inspect_err(|_| {
            if bearer {
                self.keys.forget();
            }
        })?;
        self.tell(News::Sent { account: a.id, result: Ok(()) });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        imap::tests::{stage, stages},
        net::Security,
    };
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

    /// Un brouillon que le serveur ne numérote pas (sans UIDPLUS) est retrouvé par son Message-ID.
    #[test]
    fn a_draft_without_appenduid_is_found_again() {
        let port = stage(
            "* OK ready\r\n",
            vec![
                ("CAPABILITY", "* CAPABILITY IMAP4rev1\r\n{tag} OK\r\n".into()),
                ("LOGIN", "{tag} OK\r\n".into()),
                ("CAPABILITY", "* CAPABILITY IMAP4rev1\r\n{tag} OK\r\n".into()),
                ("APPEND \"Drafts\" (\\Draft \\Seen)", "{tag} OK appended\r\n".into()),
                ("SELECT \"Drafts\"", "* 1 EXISTS\r\n{tag} OK\r\n".into()),
                ("UID SEARCH HEADER MESSAGE-ID \"<", "* SEARCH 31\r\n{tag} OK\r\n".into()),
                ("LOGOUT", "* BYE\r\n{tag} OK\r\n".into()),
            ],
        );
        let dir = std::env::temp_dir().join(format!("plume-mail-engine-draft-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::at(dir.clone());
        let mut account = Account::guess("Sam", "sam@example.com");
        (account.id, account.user, account.imap_host, account.imap_port, account.imap_security) =
            ("a1".into(), "sam".into(), "127.0.0.1".into(), port, Security::Plain);
        store.set_password("a1", "sam", "pw");
        let drafts =
            Folder { raw: "Drafts".into(), name: "Drafts".into(), path: "Drafts".into(), role: Role::Drafts, no_select: false, depth: 0, chosen: false };
        store.save_folders("a1", &[drafts]);
        let (tx, rx) = mpsc::channel();
        let engine = Engine::start(account, store, false, move |news| {
            let _ = tx.send(news);
        });
        let draft = Draft { from: "sam@example.com".into(), to: "ann@example.com".into(), subject: "Plan".into(), ..Draft::default() };
        engine.send(Command::SaveDraft { draft: Box::new(draft), replace: None });
        let saved = loop {
            match rx.recv_timeout(Duration::from_secs(10)).expect("news") {
                News::DraftSaved { result, .. } => break result,
                _ => continue,
            }
        };
        assert_eq!(saved, Ok(("Drafts".to_string(), Some(31))));
        drop(engine);
        let _ = std::fs::remove_dir_all(&dir);
    }

    type Script = Vec<(&'static str, String)>;

    /// What a server says until someone is signed in, then `rest`.
    fn signed(rest: Script) -> Script {
        let hello = || ("CAPABILITY", "* CAPABILITY IMAP4rev1 MOVE UIDPLUS\r\n{tag} OK\r\n".to_string());
        [vec![hello(), ("LOGIN \"sam\" \"pw\"", "{tag} OK\r\n".into()), hello()], rest].concat()
    }

    /// An account on servers of this PC, in a folder of its own.
    struct Desk {
        engine: Option<Engine>,
        store: Store,
        news: mpsc::Receiver<News>,
    }

    impl Desk {
        fn new(name: &str, imap: u16, smtp: u16, before: impl Fn(&Store)) -> Desk {
            Desk::open(name, imap, smtp, false, before)
        }

        fn open(name: &str, imap: u16, smtp: u16, push: bool, before: impl Fn(&Store)) -> Desk {
            let dir = std::env::temp_dir().join(format!("plume-mail-engine-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let store = Store::at(dir);
            let mut account = Account::guess("Sam", "sam@example.com");
            (account.id, account.user) = ("a1".into(), "sam".into());
            (account.imap_host, account.imap_port, account.imap_security) = ("127.0.0.1".into(), imap, Security::Plain);
            (account.smtp_host, account.smtp_port, account.smtp_security) = ("127.0.0.1".into(), smtp, Security::Plain);
            store.set_password("a1", "sam", "pw");
            let folder = |raw: &str, role| Folder { raw: raw.into(), name: raw.into(), path: raw.into(), role, no_select: false, depth: 0, chosen: false };
            store.save_folders("a1", &[folder("INBOX", Role::Inbox), folder("Sent", Role::Sent), folder("Drafts", Role::Drafts)]);
            before(&store);
            let (tx, news) = mpsc::channel();
            let engine = Engine::start(account, store.clone(), push, move |news| {
                let _ = tx.send(news);
            });
            Desk { engine: Some(engine), store, news }
        }

        fn ask(&self, command: Command) {
            self.engine.as_ref().unwrap().send(command);
        }

        /// The news until the account has nothing left to do, `Working` aside.
        fn until_idle(&self) -> Vec<News> {
            let mut all = vec![];
            loop {
                match self.news.recv_timeout(Duration::from_secs(20)).expect("news") {
                    News::Working { work: Work::Idle, .. } => return all,
                    News::Working { .. } => {}
                    other => all.push(other),
                }
            }
        }
    }

    impl Drop for Desk {
        fn drop(&mut self) {
            self.engine = None;
            std::thread::sleep(Duration::from_millis(100));
            let _ = std::fs::remove_dir_all(&self.store.dir);
        }
    }

    fn hello() -> Box<Draft> {
        Box::new(Draft { from: "sam@example.com".into(), to: "ann@example.com".into(), subject: "Plan".into(), text: "x".into(), ..Draft::default() })
    }

    /// Two messages that come one right after the other: the second is told too, a moment later, not at the next check.
    #[test]
    fn a_message_right_after_another_one_is_told() {
        let hello = || ("CAPABILITY", "* CAPABILITY IMAP4rev1 IDLE\r\n{tag} OK\r\n".to_string());
        let script = vec![
            hello(),
            ("LOGIN", "{tag} OK\r\n".into()),
            hello(),
            ("SELECT \"INBOX\"", "* 1 EXISTS\r\n{tag} OK\r\n".into()),
            ("IDLE", "+ idling\r\n* 2 EXISTS\r\n* 3 EXISTS\r\n".into()),
            ("DONE", "{tag} OK\r\n".into()),
        ];
        let desk = Desk::open("late", stages("* OK ready\r\n", vec![script]), 1, true, |_| {});
        for _ in 0..2 {
            assert!(matches!(desk.news.recv_timeout(Duration::from_secs(15)), Ok(News::Changed { folder, .. }) if folder == "INBOX"));
        }
        assert!(desk.news.recv_timeout(Duration::from_secs(3)).is_err(), "twice, not more");
    }

    /// The watch fell and is on again: what came in while nobody watched is told, though the server does not announce it.
    #[test]
    fn what_came_while_the_watch_was_down_is_told() {
        let script = |idle: Script| {
            let hello = || ("CAPABILITY", "* CAPABILITY IMAP4rev1 IDLE\r\n{tag} OK\r\n".to_string());
            [vec![hello(), ("LOGIN", "{tag} OK\r\n".into()), hello(), ("SELECT \"INBOX\"", "* 1 EXISTS\r\n{tag} OK\r\n".into())], idle].concat()
        };
        // (the first falls as soon as it waits, the second waits)
        let port = stages(
            "* OK ready\r\n",
            vec![script(vec![("IDLE", "+ idling\r\n".into())]), script(vec![("IDLE", "+ idling\r\n".into()), ("DONE", "{tag} OK\r\n".into())])],
        );
        let desk = Desk::open("watch", port, 1, true, |_| {});
        let changed = |secs| matches!(desk.news.recv_timeout(Duration::from_secs(secs)), Ok(News::Changed { folder, .. }) if folder == "INBOX");
        assert!(changed(10), "it fell");
        assert!(changed(20), "it is on again");
        assert!(desk.news.recv_timeout(Duration::from_secs(3)).is_err(), "twice, not more");
    }

    /// The connection fell while a message already on this PC was opened: the second try tells the server that it is read,
    /// and the kept list says so once the server knows.
    #[test]
    fn a_message_read_as_the_connection_falls_is_read_on_the_server() {
        let select = || ("SELECT \"INBOX\"", "* 1 EXISTS\r\n{tag} OK\r\n".to_string());
        // (the connection has served, then falls instead of answering)
        let first = signed(vec![select(), ("UID STORE 2 +FLAGS", "{tag} OK\r\n".into()), ("UID STORE 1 +FLAGS.SILENT (\\Seen)", String::new())]);
        let second = signed(vec![select(), ("UID STORE 1 +FLAGS.SILENT (\\Seen)", "{tag} OK\r\n".into())]);
        let third = signed(vec![select(), ("UID STORE 3 +FLAGS.SILENT (\\Seen)", "{tag} NO [LIMIT] later\r\n".into())]);
        let desk = Desk::new("seen", stages("* OK hi\r\n", vec![first, second, third]), 1, |store| {
            store.save_listing("a1", "INBOX", &Listing { uid_validity: 0, messages: vec![line(3, false), line(2, true), line(1, false)], older: 0 });
            store.save_body("a1", "INBOX", 1, b"Subject: m\r\n\r\nx\r\n");
            store.save_body("a1", "INBOX", 3, b"Subject: n\r\n\r\ny\r\n");
        });
        let seen = |uid: u32| desk.store.listing("a1", "INBOX").messages.iter().find(|m| m.uid == uid).unwrap().flags.seen;
        desk.ask(Command::Flag { folder: "INBOX".into(), uids: vec![2], flag: "\\Flagged", on: true });
        desk.until_idle();
        desk.ask(Command::Read { folder: "INBOX".into(), uid: 1 });
        let news = desk.until_idle();
        assert!(matches!(news.last(), Some(News::Messages { messages, .. }) if messages.iter().any(|m| m.uid == 1 && m.flags.seen)), "{news:?}");
        assert!(seen(1) && !seen(3));
        // the server does not take it: the message is shown, and the kept list does not pretend
        desk.ask(Command::Read { folder: "INBOX".into(), uid: 3 });
        let news = desk.until_idle();
        assert!(matches!(&news[0], News::Message { uid: 3, .. }) && matches!(news.last(), Some(News::Failed { .. })), "{news:?}");
        assert!(!news.iter().any(|n| matches!(n, News::Messages { .. })) && !seen(3), "{news:?}");
    }

    /// The incoming server hung up while the message was leaving: the copy goes to "Sent" on a new connection, the draft it
    /// replaces goes away, and the message left once.
    #[test]
    fn the_copy_in_sent_survives_a_connection_that_fell() {
        let ok = || "{tag} OK\r\n".to_string();
        let first = signed(vec![("SELECT \"INBOX\"", "* 0 EXISTS\r\n{tag} OK\r\n".into()), ("STORE 1 +FLAGS", ok())]);
        let second = signed(vec![
            ("SELECT \"Sent\"", "* 0 EXISTS\r\n{tag} OK\r\n".into()),
            ("UID SEARCH HEADER MESSAGE-ID", "* SEARCH\r\n{tag} OK\r\n".into()),
            ("APPEND \"Sent\" (\\Seen)", ok()),
            ("SELECT \"Drafts\"", "* 1 EXISTS\r\n{tag} OK\r\n".into()),
            ("UID STORE 9 +FLAGS.SILENT (\\Deleted)", ok()),
            ("UID EXPUNGE 9", ok()),
        ]);
        let (smtp, seen) = crate::smtp::tests::stage("AUTH PLAIN");
        let desk = Desk::new("copy", stages("* OK hi\r\n", vec![first, second]), smtp, |_| {});
        desk.ask(Command::Flag { folder: "INBOX".into(), uids: vec![1], flag: "\\Seen", on: true });
        desk.until_idle();
        desk.ask(Command::Send { draft: hello(), drop_draft: Some(("Drafts".into(), 9)) });
        let news = desk.until_idle();
        assert!(matches!(&news[..], [News::Sent { result: Ok(()), .. }]), "{news:?}");
        assert_eq!(seen.recv().unwrap().iter().filter(|l| *l == "DATA").count(), 1);
        assert!(!desk.engine.as_ref().unwrap().owes());
    }

    /// No copy can be kept: the message is said to have left, and that its copy is missing.
    #[test]
    fn a_missing_copy_is_told_and_nothing_is_sent_again() {
        let (smtp, seen) = crate::smtp::tests::stage("AUTH PLAIN");
        let full = signed(vec![("APPEND \"Sent\"", "{tag} NO [OVERQUOTA] mailbox full\r\n".into())]);
        let desk = Desk::new("nocopy", stage("* OK hi\r\n", full), smtp, |_| {});
        desk.ask(Command::Send { draft: hello(), drop_draft: None });
        let news = desk.until_idle();
        assert!(
            matches!(&news[..], [News::Sent { result: Ok(()), .. }, News::NoCopy { why: Trouble::Refused(m), .. }] if m.contains("mailbox full")),
            "{news:?}"
        );
        assert_eq!(seen.recv().unwrap().iter().filter(|l| *l == "DATA").count(), 1);
    }

    /// No folder is known as the one of sent messages: the message leaves once, its draft goes away, and the missing copy is
    /// told. A folder with the name another language gives it is one, and Gmail files its copies itself.
    #[test]
    fn no_sent_folder_is_told() {
        let folder = |raw: &str, role| Folder { raw: raw.into(), name: raw.into(), path: raw.into(), role, no_select: false, depth: 0, chosen: false };
        let (smtp, seen) = crate::smtp::tests::stage("AUTH PLAIN");
        let script = signed(vec![
            ("SELECT \"Drafts\"", "* 1 EXISTS\r\n{tag} OK\r\n".into()),
            ("UID STORE 9 +FLAGS.SILENT (\\Deleted)", "{tag} OK\r\n".into()),
            ("UID EXPUNGE 9", "{tag} OK\r\n".into()),
        ]);
        let desk = Desk::new("nosent", stage("* OK hi\r\n", script), smtp, |store| {
            store.save_folders("a1", &[folder("INBOX", Role::Inbox), folder("Skickat", Role::Other), folder("Drafts", Role::Drafts)]);
        });
        desk.ask(Command::Send { draft: hello(), drop_draft: Some(("Drafts".into(), 9)) });
        let news = desk.until_idle();
        assert!(matches!(&news[..], [News::Sent { result: Ok(()), .. }, News::NoCopy { why: Trouble::NoSent, .. }]), "{news:?}");
        assert_eq!(seen.recv().unwrap().iter().filter(|l| *l == "DATA").count(), 1);
        drop(desk);
        // (an account that sends before its first check: the server is asked for its folders)
        let (smtp, _seen) = crate::smtp::tests::stage("AUTH PLAIN");
        let script = signed(vec![
            ("LIST", "* LIST () \"/\" INBOX\r\n* LIST () \"/\" Gesendet\r\n{tag} OK\r\n".into()),
            ("APPEND \"Gesendet\" (\\Seen)", "{tag} OK\r\n".into()),
        ]);
        let desk = Desk::new("gesendet", stage("* OK hi\r\n", script), smtp, |store| store.save_folders("a1", &[]));
        desk.ask(Command::Send { draft: hello(), drop_draft: None });
        let news = desk.until_idle();
        assert!(matches!(&news[..], [News::Sent { result: Ok(()), .. }]), "{news:?}");
    }

    /// The server took the draft, then its answer was lost: the second try finds it there instead of leaving it twice.
    #[test]
    fn a_draft_is_not_kept_twice_after_a_cut() {
        let first = signed(vec![("APPEND \"Drafts\"", String::new())]);
        let second =
            signed(vec![("SELECT \"Drafts\"", "* 1 EXISTS\r\n{tag} OK\r\n".into()), ("UID SEARCH HEADER MESSAGE-ID", "* SEARCH 12\r\n{tag} OK\r\n".into())]);
        let desk = Desk::new("draft2", stages("* OK hi\r\n", vec![first, second]), 1, |_| {});
        desk.ask(Command::SaveDraft { draft: hello(), replace: None });
        let news = desk.until_idle();
        assert!(matches!(&news[..], [News::DraftSaved { result: Ok((folder, Some(12))), .. }] if folder == "Drafts"), "{news:?}");
    }

    fn line(uid: u32, seen: bool) -> Summary {
        Summary { uid, date: uid as i64, flags: Flags { seen, ..Flags::default() }, ..Summary::default() }
    }

    /// The folder was made anew by its server while a command waited: the same number is another message, and nothing is
    /// done to it. The list is read again.
    #[test]
    fn a_folder_made_anew_is_not_touched_by_old_numbers() {
        let script = signed(vec![
            ("SELECT \"INBOX\"", "* 1 EXISTS\r\n* OK [UIDVALIDITY 6] ok\r\n{tag} OK\r\n".into()),
            ("LIST", "* LIST () \"/\" INBOX\r\n{tag} OK\r\n".into()),
        ]);
        // (the error closes the first connection; the list is read on the next)
        let again = signed(vec![
            ("LIST", "* LIST () \"/\" INBOX\r\n{tag} OK\r\n".into()),
            ("SELECT \"INBOX\"", "* 1 EXISTS\r\n* OK [UIDVALIDITY 6] ok\r\n{tag} OK\r\n".into()),
            ("FETCH 1:* (UID FLAGS)", "* 1 FETCH (UID 3 FLAGS ())\r\n{tag} OK\r\n".into()),
            ("UID FETCH 3 (UID FLAGS", "* 1 FETCH (UID 3 FLAGS () RFC822.SIZE 9 BODY[HEADER.FIELDS (X)] {14}\r\nSubject: new\r\n)\r\n{tag} OK\r\n".into()),
        ]);
        let desk = Desk::new("rebuilt", stages("* OK hi\r\n", vec![script, again]), 1, |store| {
            store.save_listing("a1", "INBOX", &Listing { uid_validity: 5, messages: vec![line(3, true)], older: 0 });
        });
        desk.ask(Command::Remove { folder: "INBOX".into(), uids: vec![3] });
        let news = desk.until_idle();
        assert!(matches!(&news[0], News::Failed { why: Trouble::Gone, stayed: Some((_, uids)), .. } if uids[..] == [3]), "{news:?}");
        assert!(matches!(news.last(), Some(News::Messages { messages, .. }) if messages.len() == 1 && messages[0].subject == "new"), "{news:?}");
    }

    /// A message older than the listed ones is marked as read on the server too, and `Older` lists the ones before.
    #[test]
    fn older_messages_are_read_and_listed() {
        let flags = |from: usize, to: usize| (from..=to).map(|n| format!("* {n} FETCH (UID {n} FLAGS (\\Seen))\r\n")).collect::<String>() + "{tag} OK\r\n";
        let heads = |from: usize, to: usize| {
            (from..=to)
                .map(|n| format!("* {n} FETCH (UID {n} FLAGS (\\Seen) RFC822.SIZE 9 BODY[HEADER.FIELDS (X)] {{12}}\r\nSubject: m\r\n)\r\n"))
                .collect::<String>()
                + "{tag} OK\r\n"
        };
        let list = || ("LIST", "* LIST () \"/\" INBOX\r\n{tag} OK\r\n".to_string());
        let select = || ("SELECT \"INBOX\"", "* 620 EXISTS\r\n* OK [UIDVALIDITY 5] ok\r\n{tag} OK\r\n".to_string());
        let script = signed(vec![
            list(),
            select(),
            ("FETCH 121:* (UID FLAGS)", flags(121, 620)),
            ("UID FETCH 521:620 (", heads(521, 620)),
            ("UID FETCH 421:520 (", heads(421, 520)),
            ("UID FETCH 321:420 (", heads(321, 420)),
            ("UID FETCH 221:320 (", heads(221, 320)),
            ("UID FETCH 121:220 (", heads(121, 220)),
            ("UID FETCH 7 (BODY.PEEK[])", "* 7 FETCH (UID 7 BODY[] {15}\r\nSubject: m\r\n\r\nx)\r\n{tag} OK\r\n".into()),
            ("UID STORE 7 +FLAGS.SILENT (\\Seen)", "{tag} OK\r\n".into()),
            list(),
            select(),
            ("FETCH 1:* (UID FLAGS)", flags(1, 620)),
            ("UID FETCH 21:120 (", heads(21, 120)),
            ("UID FETCH 1:20 (", heads(1, 20)),
        ]);
        let desk = Desk::new("older", stage("* OK hi\r\n", script), 1, |_| {});
        let last = |news: Vec<News>| match news.into_iter().last() {
            Some(News::Messages { messages, older, .. }) => (messages.len(), older),
            other => panic!("{other:?}"),
        };
        desk.ask(Command::Sync { folder: "INBOX".into() });
        assert_eq!(last(desk.until_idle()), (500, 120));
        desk.ask(Command::Read { folder: "INBOX".into(), uid: 7 });
        let news = desk.until_idle();
        assert!(matches!(&news[..], [News::Message { uid: 7, .. }]), "{news:?}");
        desk.ask(Command::Older { folder: "INBOX".into() });
        assert_eq!(last(desk.until_idle()), (620, 0));
        // the message being read is still there for its attachments; the ones kept by the list also
        assert!(desk.store.body("a1", "INBOX", 7).is_some());
        assert_eq!(desk.store.listing("a1", "INBOX").older, 0);
    }

    /// Letters typed one after the other: only the last search is done, and a message asked for meanwhile comes first.
    #[test]
    fn only_the_last_search_is_done() {
        let script = signed(vec![
            ("SELECT \"INBOX\"", "* 1 EXISTS\r\n{tag} OK\r\n".into()),
            ("UID STORE 1 +FLAGS", "{tag} OK\r\n".into()),
            ("TEXT \"plan\"", "* SEARCH 1\r\n{tag} OK\r\n".into()),
        ]);
        let desk = Desk::new("search", stage("* OK hi\r\n", script), 1, |store| {
            store.save_listing("a1", "INBOX", &Listing { uid_validity: 0, messages: vec![line(1, true)], older: 0 });
            store.save_body("a1", "INBOX", 1, b"Subject: m\r\n\r\nthe plan\r\n");
        });
        desk.ask(Command::Flag { folder: "INBOX".into(), uids: vec![1], flag: "\\Flagged", on: true });
        for text in ["pl", "pla", "plan"] {
            desk.ask(Command::Search { folder: "INBOX".into(), text: text.into() });
        }
        desk.ask(Command::Read { folder: "INBOX".into(), uid: 1 });
        let mut order = vec![];
        while order.len() < 3 {
            for news in desk.until_idle() {
                match news {
                    News::Message { uid, .. } => order.push(format!("read {uid}")),
                    News::Found { text, uids, .. } => order.push(format!("{text} {uids:?}")),
                    _ => {}
                }
            }
        }
        assert_eq!(order, ["read 1", "plan [1]", "plan [1]"]);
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
        // (no incoming server: nothing outside this PC is called)
        (account.imap_host, account.imap_port, account.imap_security) = ("127.0.0.1".into(), 1, Security::Plain);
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
