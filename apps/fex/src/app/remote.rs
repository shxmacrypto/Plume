//! Les serveurs SFTP dans la fenêtre (version d'essai) : s'y connecter, les parcourir, ouvrir, télécharger,
//! envoyer, renommer, supprimer. Un fil par serveur garde la session ouverte et fait le travail, l'un après l'autre.

use super::{
    App,
    actions::with_app,
    load::{ListOpts, Listing, LoadError, Loaded},
    model::{Item, Load, Location, Restore, sort_items},
    sheet::{Sheet, SheetKind},
};
use crate::{
    shell::{
        self,
        archive::size_of,
        copies,
        menu::Menu,
        ops::{self, Clash},
        sftp::{self, Ask, Entry, Question, Server, Session},
        tree,
        work::{Going, Left, Work},
    },
    ui::{Cx, Sender},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// Un travail confié au fil d'un serveur, quand son tour vient : il demande la session, ou apprend pourquoi il n'y en a pas.
type Job = Box<dyn FnOnce(&mut Link) + Send>;

/// The connection of a server's thread. It opens for the first job. Cancelling a transfer cuts it (`sftp.exe` has no
/// other way to give up): it opens again for what waits behind.
struct Link {
    open: Box<dyn FnMut() -> Result<Session, String> + Send>,
    session: Option<Session>,
    /// Refused, or lost: what waits learns why, and nothing connects again by itself.
    failed: Option<String>,
}

impl Link {
    fn new(open: impl FnMut() -> Result<Session, String> + Send + 'static) -> Link {
        Link { open: Box::new(open), session: None, failed: None }
    }

    /// No connection is possible.
    fn broken(why: &str) -> Link {
        Link { failed: Some(why.to_string()), ..Link::new(|| Err(sftp::CLOSED.into())) }
    }

    fn session(&mut self) -> Result<&mut Session, String> {
        if self.failed.is_none() && self.session.is_none() {
            match (self.open)() {
                Ok(s) => self.session = Some(s),
                Err(why) => self.failed = Some(why),
            }
        }
        match (&self.failed, &mut self.session) {
            (Some(why), _) => Err(why.clone()),
            (None, Some(s)) => Ok(s),
            (None, None) => Err(sftp::CLOSED.into()),
        }
    }

    /// The turn of the job `going` has come: the session, unless the job was cancelled while it waited.
    fn turn(&mut self, going: &Going) -> Result<&mut Session, String> {
        going.start();
        if going.stopping() {
            return Err(sftp::STOPPED.into());
        }
        let s = self.session()?;
        // (cancelled while the password was asked)
        if going.stopping() { Err(sftp::STOPPED.into()) } else { Ok(s) }
    }

    /// After a job: may the next one have a connection? The same, or a new one when Cancel cut it.
    fn settle(&mut self) -> bool {
        if let Some(s) = &mut self.session
            && !s.alive()
        {
            if !s.stopped {
                self.failed = Some(sftp::CLOSED.into());
            }
            self.session = None;
        }
        self.failed.is_none()
    }
}

/// Les serveurs auxquels la fenêtre est reliée : pour chacun, le numéro de sa liaison et la file de ses travaux.
#[derive(Default)]
pub struct Remotes {
    links: HashMap<String, (u64, mpsc::Sender<Job>)>,
    next: u64,
}

/// Numéros des entrées des menus d'un dossier de serveur.
mod cmd {
    pub const OPEN: u32 = 0x7101;
    pub const OPEN_TAB: u32 = 0x7102;
    pub const DOWNLOAD: u32 = 0x7103;
    pub const DOWNLOAD_TO: u32 = 0x7104;
    pub const RENAME: u32 = 0x7105;
    pub const DELETE: u32 = 0x7106;
    pub const COPY_ADDRESS: u32 = 0x7107;
    pub const PASTE: u32 = 0x7108;
    pub const UPLOAD: u32 = 0x7109;
    pub const NEW_FOLDER: u32 = 0x710A;
    pub const REFRESH: u32 = 0x710B;
}

/// Ce qui vient d'arriver d'un serveur.
enum Done {
    /// Téléchargé dans ce dossier.
    Downloaded(PathBuf),
    /// Un fichier du serveur, dont la copie est arrivée ici : à ouvrir.
    Opened(PathBuf),
}

/// Le dossier `dir` du serveur a changé : le relire, en retrouvant ces éléments.
struct Changed {
    server: String,
    dir: String,
    select: Vec<String>,
    rename: bool,
    message: Option<String>,
}

fn to_app(sender: &Sender, f: impl FnOnce(&mut App, &mut Cx) + Send + 'static) {
    sender.send(move |h, cx| {
        if let Some(app) = h.as_any().downcast_mut::<App>() {
            f(app, cx);
        }
    });
}

/// Ouvre la session. Pendant les essais automatiques, PLUME_FEX_SFTP_DIRECT désigne un programme serveur de ce
/// PC, auquel on parle sans réseau ni mot de passe.
fn open(server: &Server, ask: Ask) -> Result<Session, String> {
    #[cfg(feature = "test-hook")]
    if let Ok(program) = std::env::var("PLUME_FEX_SFTP_DIRECT") {
        return Session::open_direct(&program);
    }
    Session::open(server, ask)
}

/// Où arrive chaque élément téléchargé (chemin du serveur, dossier ?) dans le dossier `to` de ce PC : toujours un nom
/// libre (« rapport (2).docx », « photos (2) »), car `sftp.exe` écrase un fichier du même nom sans demander et
/// mélange un dossier au dossier du même nom. Deux éléments d'un même envoi n'ont jamais le même nom.
fn download_targets(to: &Path, items: &[(String, bool)]) -> Vec<PathBuf> {
    let mut taken: Vec<String> = Vec::new();
    items
        .iter()
        .map(|(p, dir)| {
            let name = ops::windows_name(p.rsplit('/').next().unwrap_or_default());
            let free = (1..)
                .map(|n| ops::numbered(&name, n, *dir))
                .find(|n| !taken.iter().any(|t| t.eq_ignore_ascii_case(n)) && std::fs::symlink_metadata(to.join(n)).is_err())
                .unwrap_or(name);
            taken.push(free.clone());
            to.join(free)
        })
        .collect()
}

/// Où va chaque élément d'un envoi (nom, dossier ?) dans le dossier `dir` du serveur, sachant ce qui s'y trouve :
/// `None` s'il est passé, sinon (le nom qu'il y aura, l'argument à donner à `put`). Un dossier gardé sous son nom
/// part vers `dir` (sftp.exe le crée dedans, ou le complète) ; sous un autre nom, vers ce chemin neuf. On ne remplace
/// jamais un dossier par un fichier ni l'inverse (il faudrait d'abord supprimer) : il reçoit alors un nom libre.
/// Deux éléments d'un même envoi n'ont jamais le même nom.
fn upload_plan(dir: &str, items: &[(String, bool)], there: &[Entry], clash: Clash) -> Vec<Option<(String, String)>> {
    let mut used: Vec<String> = Vec::new();
    items
        .iter()
        .map(|(name, is_dir)| {
            let found = there.iter().find(|e| e.name == *name);
            let twice = used.contains(name);
            let keep = match (twice, found) {
                (true, _) => false,
                (false, None) => true,
                (false, Some(e)) => match clash {
                    Clash::Skip => return None,
                    Clash::Replace => e.dir == *is_dir && !e.link,
                    Clash::KeepBoth => false,
                },
            };
            let final_name = if keep {
                name.clone()
            } else {
                (2..)
                    .map(|n| ops::numbered(name, n, *is_dir))
                    .find(|n| !used.contains(n) && !there.iter().any(|e| e.name == *n))
                    .unwrap_or_else(|| name.clone())
            };
            used.push(final_name.clone());
            let to = if *is_dir && final_name == *name { dir.to_string() } else { sftp::join(dir, &final_name) };
            Some((final_name, to))
        })
        .collect()
}

/// Les éléments d'un envoi : (nom, dossier ?).
fn upload_items(files: &[PathBuf]) -> Vec<(String, bool)> {
    files.iter().map(|f| (f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), f.is_dir())).collect()
}

impl Item {
    /// Un élément d'un dossier de serveur. Comme sur ces systèmes, un nom qui commence par un point est masqué.
    pub fn remote(e: &Entry) -> Item {
        use fex_core::listing::{ATTR_DIRECTORY, ATTR_HIDDEN, ATTR_REPARSE};
        let mut attrs = if e.dir { ATTR_DIRECTORY } else { 0x20 };
        if e.link {
            attrs |= ATTR_REPARSE;
        }
        if e.name.starts_with('.') {
            attrs |= ATTR_HIDDEN;
        }
        Item {
            name: e.name.clone(),
            attrs,
            size: e.size,
            sized: false,
            mtime: e.mtime,
            ctime: 0,
            sel: false,
            icon: std::cell::Cell::new(-1),
            // pas d'icône à demander à Windows pour un fichier qui n'est pas sur ce PC
            asked: std::cell::Cell::new(true),
            drive: None,
            folder: None,
        }
    }
}

/// Tant que le transfert dure, regarde ce qui est déjà arrivé sur ce PC (un téléchargement s'écrit au fur et à mesure).
/// `arriving` : les noms provisoires, puis les définitifs, de chaque élément.
fn watch_local(t: Arc<Work>, arriving: Vec<(PathBuf, PathBuf)>) {
    std::thread::spawn(move || {
        while t.running.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(250));
            t.done.store(arriving.iter().map(|(part, there)| size_of(part).max(size_of(there))).sum(), Ordering::Relaxed);
        }
    });
}

/// Télécharge un élément sous un nom provisoire, le marque venu d'Internet, puis lui donne son nom : un transfert
/// interrompu ne laisse rien. `place` lui donne ce nom, et rend l'endroit où il est.
fn fetch<T>(s: &mut Session, path: &str, part: &Path, dir: bool, work: &Work, place: impl FnOnce() -> std::io::Result<T>) -> Result<T, String> {
    let got = if dir { tree::get(s, path, part, work) } else { s.get(path, part) }.and_then(|_| {
        ops::mark_from_internet(part);
        place().map_err(|e| e.to_string())
    });
    if got.is_err() {
        let _ = if dir { std::fs::remove_dir_all(part) } else { std::fs::remove_file(part) };
    }
    got
}

/// Downloads several items (path, folder?), each through its temporary name. One that cannot come does not stop the others:
/// it is left out, and said at the end. An error: the connection, a full disk, or nothing arrived.
fn bring(s: &mut Session, items: &[(String, bool)], arriving: &[(PathBuf, PathBuf)], work: &Work) -> Result<(), String> {
    let (mut arrived, mut refused) = (0, None);
    for ((path, dir), (part, target)) in items.iter().zip(arriving) {
        match fetch(s, path, part, *dir, work, || ops::move_new(part, target)) {
            Ok(()) => arrived += 1,
            Err(why) if items.len() == 1 || tree::fatal(s, &why) => return Err(why),
            Err(why) => {
                work.leave_out(path.rsplit('/').next().unwrap_or_default());
                refused.get_or_insert(why);
            }
        }
    }
    match refused {
        Some(why) if arrived == 0 => Err(why),
        _ => Ok(()),
    }
}

/// Renames an item of the folder `dir`. A name already used there is refused, with the sentence `taken`: a server has no
/// Recycle Bin, and the file that has it would be gone. (the window does not show them all: hidden names, new files)
fn rename_there(s: &mut Session, dir: &str, old: &str, new: &str, taken: &str) -> Result<(), String> {
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    let there = s.list(dir)?;
    if there.iter().any(|e| e.name == new) {
        return Err(taken.to_string());
    }
    let (from, to) = (sftp::join(dir, old), sftp::join(dir, new));
    // a change of case only: on a server that ignores case, the new name "exists" already, it is the item itself
    if same(old, new) {
        return s.rename(&from, &to);
    }
    s.rename_new(&from, &to).map_err(|why| if there.iter().any(|e| same(&e.name, new)) { taken.to_string() } else { why })
}

/// Envoie un fichier sous un nom provisoire du serveur, puis lui donne son nom : un envoi interrompu ne laisse jamais un
/// fichier coupé sous le vrai nom, ni à la place de celui qu'il devait remplacer. `taken` : ce nom y est déjà.
fn deliver(s: &mut Session, file: &Path, part: &str, to: &str, taken: bool) -> Result<(), String> {
    if let Err(why) = s.put(file, part, false) {
        if s.alive() {
            let _ = s.remove(part, false);
        }
        return Err(why);
    }
    // (certains serveurs refusent de renommer vers un nom pris : l'ancien fichier part juste avant)
    if s.rename(part, to).is_ok() || (taken && s.alive() && s.remove(to, false).is_ok() && s.rename(part, to).is_ok()) {
        return Ok(());
    }
    if !s.alive() {
        return Err(sftp::CLOSED.into());
    }
    // un serveur où l'on ne peut pas renommer : directement sous son nom
    let _ = s.remove(part, false);
    s.put(file, to, false)
}

impl App {
    /// Le serveur et le dossier de l'onglet actif, s'il montre un serveur.
    fn remote_here(&self) -> Option<(String, String)> {
        match &self.tab().loc {
            Location::Remote { server, path } if !path.is_empty() => Some((server.clone(), path.clone())),
            _ => None,
        }
    }

    /// Confie un travail au fil du serveur. La connexion se fait à la première demande.
    fn remote_job(&mut self, server: &str, job: impl FnOnce(&mut Link) + Send + 'static) {
        let mut job: Job = Box::new(job);
        if let Some((_, link)) = self.remotes.links.get(server) {
            match link.send(job) {
                Ok(()) => return,
                // ce fil s'est arrêté (connexion perdue) : on en lance un autre
                Err(mpsc::SendError(back)) => job = back,
            }
        }
        let Some(target) = Server::parse(server) else { return job(&mut Link::broken(self.s.sftp_bad_address)) };
        if sftp::client().is_none() {
            return job(&mut Link::broken(self.s.sftp_no_client));
        }
        let (tx, rx) = mpsc::channel::<Job>();
        let _ = tx.send(job);
        self.remotes.next += 1;
        let link = self.remotes.next;
        self.remotes.links.insert(server.to_string(), (link, tx));
        let (sender, label) = (self.win.sender(), server.to_string());
        std::thread::spawn(move || {
            // une question de ssh (mot de passe) : la fenêtre la pose, ce fil attend la réponse
            let (asking, about) = (sender, label.clone());
            let mut session = Link::new(move || {
                let about = about.clone();
                let ask: Ask = Box::new(move |q: Question| {
                    let (reply, answer) = mpsc::channel();
                    let about = about.clone();
                    to_app(&asking, move |app, _| app.ask_secret(about, q, reply));
                    answer.recv().ok().flatten()
                });
                open(&target, ask)
            });
            // jusqu'à ce que la fenêtre se détache de ce serveur
            let mut next = rx.recv().ok();
            while let Some(job) = next {
                job(&mut session);
                next = if session.settle() {
                    rx.recv().ok()
                } else {
                    // refused or lost: what waits learns why, then the window lets go of this thread, which ends once
                    // nothing can reach it (not after Cancel: the folder read again just after would connect here, and
                    // that connection would be thrown away with the thread)
                    rx.try_recv().ok().or_else(|| {
                        let label = label.clone();
                        to_app(&sender, move |app, _| {
                            if app.remotes.links.get(&label).is_some_and(|(n, _)| *n == link) {
                                app.remotes.links.remove(&label);
                            }
                        });
                        rx.recv().ok()
                    })
                };
            }
        });
    }

    /// `ssh` pose une question pendant la connexion : la boîte de dialogue la montre, la réponse part par `reply`.
    /// Un serveur jamais vu : sa clé est montrée, et rien n'est retenu sans « Faire confiance ».
    fn ask_secret(&mut self, server: String, q: Question, reply: mpsc::Sender<Option<String>>) {
        self.set_question_aside();
        self.end_edit(true);
        if let Some((key_type, fingerprint)) = sftp::host_key_question(&q.text) {
            self.sheet = Some(Sheet { kind: SheetKind::HostKey { server, key_type, fingerprint, reply }, error: None, reveal: false });
            self.win.repaint();
            self.win.bring_to_front();
            return;
        }
        let error = q.again.then(|| self.s.pw_wrong.to_string());
        self.sheet = Some(Sheet { kind: SheetKind::Secret { server, prompt: q.text.trim().to_string(), secret: q.secret, reply }, error, reveal: !q.secret });
        self.open_sheet_field();
        self.win.bring_to_front();
    }

    /// Ce que dit `sftp.exe` (ou ce module), avec les mots de Plume quand on les a : la clé changée d'un serveur, une
    /// clé refusée, un accès refusé, une connexion perdue.
    pub(super) fn sftp_text(&self, why: &str) -> String {
        let s = self.s;
        let text = match why {
            sftp::KEY_CHANGED => s.sftp_key_changed,
            sftp::CLOSED => s.sftp_closed,
            sftp::STOPPED => s.stopped,
            sftp::SLOW => s.sftp_slow,
            sftp::BAD_NAME => s.sftp_bad_name,
            sftp::TOO_DEEP => s.sftp_too_deep,
            w if w.starts_with("Host key verification failed") => s.sftp_untrusted,
            w if w.starts_with("Permission denied") => s.sftp_denied,
            other => return other.to_string(),
        };
        text.to_string()
    }

    /// Se détache d'un serveur : sa session se ferme.
    pub(super) fn remote_disconnect(&mut self, server: &str) {
        self.remotes.links.remove(server);
    }

    pub(super) fn remote_connected(&self, server: &str) -> bool {
        self.remotes.links.contains_key(server)
    }

    // ───────────────────────── parcourir ─────────────────────────

    /// (Re)lit le dossier de serveur de l'onglet `i`.
    pub(super) fn remote_load(&mut self, i: usize) {
        let opts = self.list_opts(&self.tabs[i]);
        let sender = self.win.sender();
        let tab = &mut self.tabs[i];
        let Location::Remote { server, path } = tab.loc.clone() else { return };
        tab.cancel.store(true, Ordering::Relaxed);
        tab.cancel = Arc::new(AtomicBool::new(false));
        tab.generation += 1;
        tab.checked = Instant::now();
        tab.load = Load::Loading(Instant::now());
        let (id, generation) = (tab.id, tab.generation);
        self.remote_job(&server, move |link| {
            let t0 = Instant::now();
            let result = link.session().and_then(|s| {
                // sans chemin : le dossier où le serveur nous place
                let dir = if path.is_empty() { s.home.clone() } else { path };
                s.list(&dir).map(|entries| (dir, entries))
            });
            let took_ms = t0.elapsed().as_secs_f32() * 1000.0;
            to_app(&sender, move |app, cx| app.on_remote_listed(id, generation, result, opts, took_ms, cx));
        });
        self.win.repaint();
    }

    fn on_remote_listed(&mut self, tab: u64, generation: u64, result: Result<(String, Vec<Entry>), String>, opts: ListOpts, took_ms: f32, cx: &mut Cx) {
        let Some(i) = self.tabs.iter().position(|t| t.id == tab && t.generation == generation) else { return };
        let result = match result {
            Ok((dir, entries)) => {
                if let Location::Remote { server, path } = &mut self.tabs[i].loc {
                    // le dossier d'accueil n'est connu qu'une fois connecté
                    if path.is_empty() {
                        *path = dir;
                    }
                    let server = server.clone();
                    self.remember_server(&server);
                    self.update_title();
                }
                let mut items: Vec<Item> = entries.iter().map(Item::remote).filter(|it| opts.show_hidden || !it.is_hidden()).collect();
                sort_items(&mut items, opts.sort, opts.asc);
                Ok(Listing { items, sig: 0, unchanged: false })
            }
            Err(why) => Err(LoadError::Other(self.sftp_text(&why))),
        };
        self.on_loaded(Loaded { tab, generation, result, took_ms, space: None, silent: false }, cx);
    }

    /// Garde un serveur dans la barre latérale, pour y revenir d'un clic.
    fn remember_server(&mut self, server: &str) {
        if !self.set.servers.iter().any(|s| s == server) {
            self.set.servers.push(server.to_string());
            self.set.save();
            self.rebuild_nav();
        }
    }

    pub(super) fn forget_server(&mut self, server: &str) {
        self.remote_disconnect(server);
        self.set.servers.retain(|s| s != server);
        self.set.save();
        self.rebuild_nav();
        self.win.repaint();
    }

    /// Ouvre un élément d'un serveur : on entre dans un dossier (ou un lien) ; un fichier est téléchargé dans le
    /// dossier temporaire puis ouvert avec son application.
    pub(super) fn remote_open(&mut self, row: usize, new_tab: bool) {
        let Some((server, dir)) = self.remote_here() else { return };
        let tab = self.tab();
        if row >= tab.rows() {
            return;
        }
        let it = tab.item(row);
        let target = sftp::join(&dir, &it.name);
        if it.is_dir() || it.attrs & fex_core::listing::ATTR_REPARSE != 0 {
            let loc = Location::Remote { server, path: target };
            return if new_tab { self.new_tab(loc, false) } else { self.navigate(loc) };
        }
        let folder = copies::folder(&server, &dir);
        let file = folder.join(ops::windows_name(&it.name));
        // un fichier qui lance du code (programme, script, raccourci, document à macros) : on demande d'abord
        if shell::runs_code(&ops::windows_name(&it.name), shell::windows_says_dangerous) {
            let name = it.name.clone();
            self.end_edit(true);
            self.sheet = Some(Sheet { kind: SheetKind::Risky { server, name, remote: target, folder, file }, error: None, reveal: false });
            return self.win.repaint();
        }
        self.remote_download(server, vec![(target, false)], folder, Some(file));
    }

    /// La réponse « Ouvrir » à la question sur un fichier qui lance du code.
    pub(super) fn remote_open_anyway(&mut self, server: String, remote: String, folder: PathBuf, file: PathBuf) {
        self.remote_download(server, vec![(remote, false)], folder, Some(file));
    }

    // ───────────────────────── transferts ─────────────────────────

    /// Télécharge des éléments du serveur (chemin, dossier ?) dans un dossier de ce PC.
    /// `open` : le nom où poser la copie d'un fichier seul, à ouvrir ensuite.
    pub(super) fn remote_download(&mut self, server: String, items: Vec<(String, bool)>, to: PathBuf, open: Option<PathBuf>) {
        let what = match items.as_slice() {
            [(one, _)] => one.rsplit('/').next().unwrap_or_default().to_string(),
            many => self.s.count(many.len() as u64, self.s.item),
        };
        let (id, going) = self.queue(self.s.fill(self.s.sftp_downloading, &[&what]), true);
        // la taille attendue : celle des fichiers de la liste (un dossier : inconnue, on montre ce qui arrive)
        let tab = self.tab();
        let total: Option<u64> =
            items.iter().map(|(p, dir)| if *dir { None } else { tab.row_of(p.rsplit('/').next().unwrap_or_default()).map(|r| tab.item(r).size) }).sum();
        going.total.store(total.unwrap_or(0), Ordering::Relaxed);
        // un fichier comme un dossier arrive dans `to` sous un nom libre ; où va le fichier à ouvrir se décide quand il
        // est là (`copies`)
        let arriving: Vec<(PathBuf, PathBuf)> = match &open {
            Some(file) => vec![(ops::part_name(file), ops::part_name(file))],
            None => download_targets(&to, &items).into_iter().map(|t| (ops::part_name(&t), t)).collect(),
        };
        watch_local(going.0.clone(), arriving.clone());
        let (sender, list) = (self.win.sender(), self.set.dir.join(copies::LIST_FILE));
        self.remote_job(&server, move |link| {
            let result = link.turn(&going).and_then(|s| {
                std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
                let _awake = plume_ui::awake::pc("Plume FEx");
                s.work = Some(going.0.clone());
                let done = match (&open, items.first(), arriving.first()) {
                    (Some(file), Some((path, _)), Some((part, _))) => {
                        fetch(s, path, part, false, &going, || copies::place(&list, part, file, super::undo::filetime_now())).map(Done::Opened)
                    }
                    _ => bring(s, &items, &arriving, &going).map(|_| Done::Downloaded(to)),
                };
                s.work = None;
                done
            });
            let left = going.left_out();
            drop(going);
            to_app(&sender, move |app, cx| app.remote_done(id, result, left, cx));
        });
    }

    /// Envoie des fichiers et des dossiers de ce PC dans le dossier de serveur de l'onglet actif.
    /// Rien ne part avant de savoir ce que le dossier du serveur contient déjà : un nom qui y est déjà fait poser
    /// une question (remplacer, garder les deux, passer), car un serveur n'a pas de corbeille.
    pub(crate) fn remote_upload(&mut self, files: Vec<PathBuf>) {
        let Some((server, dir)) = self.remote_here() else { return };
        let files: Vec<PathBuf> = files.into_iter().filter(|f| f.exists()).collect();
        if files.is_empty() {
            return;
        }
        let (id, going) = self.queue(String::new(), false);
        let (sender, at, there) = (self.win.sender(), dir.clone(), server.clone());
        self.remote_job(&server, move |link| {
            let entries = link.turn(&going).and_then(|s| s.list(&at));
            drop(going);
            to_app(&sender, move |app, _| app.remote_upload_checked(id, there, dir, files, entries));
        });
    }

    /// Le dossier du serveur est lu : on envoie, ou on demande d'abord quoi faire des noms déjà là.
    fn remote_upload_checked(&mut self, id: u64, server: String, dir: String, files: Vec<PathBuf>, there: Result<Vec<Entry>, String>) {
        self.end(id);
        let there = match there {
            Ok(there) => there,
            Err(why) => return self.toast(self.sftp_text(&why)),
        };
        let clashes: Vec<String> = upload_items(&files).into_iter().map(|(n, _)| n).filter(|n| there.iter().any(|e| e.name == *n)).collect();
        if clashes.is_empty() {
            return self.remote_upload_go(server, dir, files, there, Clash::KeepBoth);
        }
        self.set_question_aside();
        if self.sheet.is_some() {
            self.close_sheet();
        }
        self.end_edit(true);
        self.sheet = Some(Sheet { kind: SheetKind::Upload { server, dir, files, there, clashes }, error: None, reveal: false });
        self.win.repaint();
    }

    /// Envoie, en suivant la réponse donnée pour les noms déjà sur le serveur.
    pub(super) fn remote_upload_go(&mut self, server: String, dir: String, files: Vec<PathBuf>, there: Vec<Entry>, clash: Clash) {
        let plan = upload_plan(&dir, &upload_items(&files), &there, clash);
        let (files, targets): (Vec<PathBuf>, Vec<(String, String)>) = files.into_iter().zip(plan).filter_map(|(f, p)| p.map(|p| (f, p))).unzip();
        if files.is_empty() {
            return;
        }
        let names: Vec<String> = targets.iter().map(|(name, _)| name.clone()).collect();
        // le nom provisoire de chaque fichier sur le serveur, et si son vrai nom y est déjà
        let on_server = |n: &str| there.iter().any(|e| e.name == n);
        let parts: Vec<(String, bool)> = names
            .iter()
            .map(|name| {
                let part = format!("{name}.part");
                let free = (1..).map(|n| ops::numbered(&part, n, false)).find(|n| !on_server(n) && !names.contains(n)).unwrap_or(part);
                (sftp::join(&dir, &free), on_server(name))
            })
            .collect();
        let what = match names.as_slice() {
            [one] => one.clone(),
            many => self.s.count(many.len() as u64, self.s.item),
        };
        let (id, going) = self.queue(self.s.fill(self.s.sftp_uploading, &[&what]), true);
        let message = Some(self.s.fill(self.s.sftp_uploaded, &[&what]));
        let sender = self.win.sender();
        let on = server.clone();
        self.remote_job(&server, move |link| {
            let result = link.turn(&going).and_then(|s| {
                // (measured here: a big folder, or one of a network, takes a while; no percentage shows until then)
                let sizes: Vec<u64> = files.iter().take_while(|_| !going.stopping()).map(|f| size_of(f)).collect();
                if going.stopping() {
                    return Err(sftp::STOPPED.into());
                }
                going.total.store(sizes.iter().sum(), Ordering::Relaxed);
                let _awake = plume_ui::awake::pc("Plume FEx");
                s.work = Some(going.0.clone());
                let all = files.iter().zip(&sizes).zip(targets.iter().zip(&parts));
                let done = { all }.try_for_each(|((f, size), ((_, to), (part, taken)))| {
                    // un fichier reçoit son chemin ; un dossier part dans `dir` sous son nom, ou vers son nouveau nom
                    if f.is_dir() { s.put(f, to, true) } else { deliver(s, f, part, to, *taken) }?;
                    going.add(*size);
                    Ok(())
                });
                s.work = None;
                done
            });
            drop(going);
            let done = Changed { server: on, dir, select: names, rename: false, message };
            to_app(&sender, move |app, cx| app.remote_changed(id, result, done, cx));
        });
    }

    /// Supprime des éléments du serveur (nom, dossier ?) : appelé une fois la confirmation donnée.
    pub(super) fn remote_delete(&mut self, server: String, dir: String, names: Vec<(String, bool)>) {
        let (id, going) = self.queue(self.s.sftp_deleting.to_string(), false);
        let sender = self.win.sender();
        let (at, on) = (dir.clone(), server.clone());
        self.remote_job(&server, move |link| {
            let result = link.turn(&going).and_then(|s| names.iter().try_for_each(|(name, is_dir)| s.remove(&sftp::join(&at, name), *is_dir)));
            drop(going);
            let done = Changed { server: on, dir, select: vec![], rename: false, message: None };
            to_app(&sender, move |app, cx| app.remote_changed(id, result, done, cx));
        });
    }

    /// Renomme un élément du dossier de serveur de l'onglet `tab`.
    pub(super) fn remote_rename(&mut self, old: &str, new: &str) {
        let Some((server, dir)) = self.remote_here() else { return };
        if new.contains('/') {
            return self.toast(self.s.fill(self.s.invalid_name, &["/"]));
        }
        let (sender, taken) = (self.win.sender(), self.s.fill(self.s.up_one, &[new, &server]));
        let (on, old, new) = (server.clone(), old.to_string(), new.to_string());
        let (id, going) = self.queue(String::new(), false);
        self.remote_job(&server, move |link| {
            let result = link.turn(&going).and_then(|s| rename_there(s, &dir, &old, &new, &taken));
            drop(going);
            // (refused: the item keeps its name, and stays the one selected)
            let select = vec![if result.is_ok() { new } else { old }];
            let done = Changed { server: on, dir, select, rename: false, message: None };
            to_app(&sender, move |app, cx| app.remote_changed(id, result, done, cx));
        });
    }

    /// Crée un dossier sur le serveur, puis ouvre son renommage.
    pub(super) fn remote_new_folder(&mut self) {
        let Some((server, dir)) = self.remote_here() else { return };
        self.end_edit(true);
        // un nom libre parmi ceux du dossier affiché
        let base = self.s.new_folder;
        let taken = |name: &str| self.tab().items.iter().any(|it| it.name == name);
        let name = (1..).map(|n| if n == 1 { base.to_string() } else { format!("{base} ({n})") }).find(|n| !taken(n)).unwrap_or_default();
        let (path, sender, on) = (sftp::join(&dir, &name), self.win.sender(), server.clone());
        let (id, going) = self.queue(String::new(), false);
        self.remote_job(&server, move |link| {
            let result = link.turn(&going).and_then(|s| s.mkdir(&path));
            drop(going);
            let done = Changed { server: on, dir, select: vec![name], rename: true, message: None };
            to_app(&sender, move |app, cx| app.remote_changed(id, result, done, cx));
        });
    }

    /// A download has ended.
    fn remote_done(&mut self, id: u64, result: Result<Done, String>, left: Left, cx: &mut Cx) {
        self.end(id);
        match result {
            Err(why) => self.toast(self.sftp_text(&why)),
            Ok(Done::Opened(file)) => {
                // (said each time: what a person saves there would otherwise seem to reach the server)
                self.toast(self.s.copy_note().to_string());
                let hwnd = self.win.hwnd;
                cx.after(move |_| {
                    shell::open(hwnd, &file);
                });
            }
            Ok(Done::Downloaded(to)) => {
                let text = self.s.fill(self.s.sftp_downloaded, &[&to.display().to_string()]);
                self.toast(match self.s.left_out(&left) {
                    Some(missing) => format!("{text}  ·  {missing}"),
                    None => text,
                });
            }
        }
        cx.repaint();
    }

    /// Something was sent, renamed, made or removed on a server.
    fn remote_changed(&mut self, id: u64, result: Result<(), String>, change: Changed, cx: &mut Cx) {
        self.end(id);
        // même après une erreur, le dossier du serveur a pu changer en partie : on le relit
        let Changed { server, dir, select, rename, message } = change;
        let shown = Location::Remote { server, path: dir };
        for i in (0..self.tabs.len()).filter(|&i| self.tabs[i].loc == shown).collect::<Vec<_>>() {
            let tab = &mut self.tabs[i];
            tab.filter.clear();
            tab.restore = Some(Restore {
                select: select.clone(),
                focus: select.first().cloned(),
                scroll: Some(tab.target),
                rename: rename && result.is_ok(),
                ..Default::default()
            });
            self.remote_load(i);
        }
        match (result, message) {
            (Err(why), _) => self.toast(self.sftp_text(&why)),
            (Ok(()), Some(message)) => self.toast(message),
            (Ok(()), None) => {}
        }
        cx.repaint();
    }

    // ───────────────────────── menus et clavier ─────────────────────────

    /// Les éléments sélectionnés du dossier de serveur : (nom, dossier ?).
    fn remote_selection(&self) -> Vec<(String, bool)> {
        let tab = self.tab();
        tab.selected_rows().into_iter().map(|r| tab.item(r)).map(|it| (it.name.clone(), it.is_dir())).collect()
    }

    /// Télécharge la sélection : dans le dossier Téléchargements, ou dans un dossier à choisir.
    fn remote_download_selection(&mut self, choose: bool, cx: &mut Cx) {
        let Some((server, dir)) = self.remote_here() else { return };
        let items: Vec<(String, bool)> = self.remote_selection().into_iter().map(|(name, is_dir)| (sftp::join(&dir, &name), is_dir)).collect();
        if items.is_empty() {
            return;
        }
        if !choose {
            let to = shell::places::personal()
                .into_iter()
                .map(|p| p.path)
                .find(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Downloads")))
                .unwrap_or_else(std::env::temp_dir);
            return self.remote_download(server, items, to, None);
        }
        let (hwnd, title) = (self.win.hwnd, self.s.sftp_download_to);
        cx.after(move |win| {
            if let Some(to) = shell::dialogs::pick_folder(hwnd, title.trim_end_matches('…')) {
                with_app(win, |app, _| app.remote_download(server, items, to, None));
            }
        });
    }

    /// Demande confirmation avant de supprimer la sélection : sur un serveur, rien ne va à la corbeille.
    pub(super) fn remote_ask_delete(&mut self) {
        let Some((server, dir)) = self.remote_here() else { return };
        let names = self.remote_selection();
        if names.is_empty() {
            return;
        }
        self.end_edit(true);
        self.sheet = Some(Sheet { kind: SheetKind::Delete { server, dir, names }, error: None, reveal: false });
        self.win.repaint();
    }

    /// Envoie sur le serveur les fichiers copiés dans le presse-papiers.
    pub(super) fn remote_paste(&mut self) {
        let files = ops::clipboard_files(self.win.hwnd);
        if files.is_empty() {
            return self.toast(self.s.sftp_nothing_to_paste.to_string());
        }
        self.remote_upload(files);
    }

    fn remote_command(&mut self, id: u32, row: Option<usize>, cx: &mut Cx) {
        match (id, row) {
            (cmd::OPEN, Some(r)) => self.remote_open(r, false),
            (cmd::OPEN_TAB, Some(r)) => self.remote_open(r, true),
            (cmd::DOWNLOAD, _) => self.remote_download_selection(false, cx),
            (cmd::DOWNLOAD_TO, _) => self.remote_download_selection(true, cx),
            (cmd::RENAME, _) => self.start_rename(),
            (cmd::DELETE, _) => self.remote_ask_delete(),
            (cmd::COPY_ADDRESS, _) => {
                if let Some((server, dir)) = self.remote_here() {
                    let text =
                        self.remote_selection().iter().map(|(name, _)| Location::remote_url(&server, &sftp::join(&dir, name))).collect::<Vec<_>>().join("\r\n");
                    // rien de sélectionné : l'adresse du dossier lui-même
                    let text = if text.is_empty() { Location::remote_url(&server, &dir) } else { text };
                    if ops::copy_text(self.win.hwnd, &text) {
                        self.toast(self.s.copied_path.to_string());
                    }
                }
            }
            (cmd::PASTE, _) => self.remote_paste(),
            (cmd::UPLOAD, _) => {
                let (hwnd, title) = (self.win.hwnd, self.s.sftp_upload);
                cx.after(move |win| {
                    let files = shell::dialogs::pick_files(hwnd, title.trim_end_matches('…'));
                    with_app(win, |app, _| app.remote_upload(files));
                });
            }
            (cmd::NEW_FOLDER, _) => self.remote_new_folder(),
            (cmd::REFRESH, _) => self.refresh(),
            _ => {}
        }
    }

    /// Menu d'un élément d'un dossier de serveur.
    pub(super) fn remote_row_menu(&mut self, row: usize, at: (i32, i32), cx: &mut Cx) {
        let s = self.s;
        let tab = self.tab();
        if row >= tab.rows() || !matches!(tab.load, Load::Ready) {
            return;
        }
        let (count, folder) = (tab.sel_count, tab.item(row).is_dir());
        let mut m = Menu::new();
        if count <= 1 {
            m.item(cmd::OPEN, s.open);
            if folder {
                m.item(cmd::OPEN_TAB, s.open_new_tab);
            }
            m.sep();
        }
        m.item(cmd::DOWNLOAD, s.sftp_download).item(cmd::DOWNLOAD_TO, s.sftp_download_to).sep();
        if count <= 1 {
            m.item(cmd::RENAME, s.rename);
        }
        m.item(cmd::DELETE, s.delete).sep().item(cmd::COPY_ADDRESS, s.copy_address);
        cx.after(move |win| {
            if let Some(id) = m.show(win, at, false) {
                with_app(win, |app, cx| app.remote_command(id, Some(row), cx));
            }
        });
    }

    /// Menu du fond d'un dossier de serveur.
    pub(super) fn remote_background_menu(&mut self, at: (i32, i32), cx: &mut Cx) {
        let s = self.s;
        if self.remote_here().is_none() {
            return;
        }
        let mut m = Menu::new();
        m.item(cmd::PASTE, s.paste)
            .item(cmd::UPLOAD, s.sftp_upload)
            .sep()
            .item(cmd::NEW_FOLDER, s.new_folder)
            .sep()
            .item(cmd::REFRESH, s.refresh)
            .item(cmd::COPY_ADDRESS, s.copy_address);
        cx.after(move |win| {
            if let Some(id) = m.show(win, at, false) {
                with_app(win, |app, cx| {
                    // « Copier l'adresse » sur le fond : celle du dossier, pas celle de la sélection
                    if id == cmd::COPY_ADDRESS {
                        app.tab_mut().clear_sel();
                    }
                    app.remote_command(id, None, cx)
                });
            }
        });
    }

    /// Un glisser-déposer au-dessus de la fenêtre. Sans fichiers : dit seulement si un dépôt irait vers un serveur
    /// (l'onglet affiché en montre un). Avec : les y envoie. Faux : le dépôt suit son cours habituel.
    pub(crate) fn remote_drop(&mut self, files: Option<&[PathBuf]>) -> bool {
        if self.remote_here().is_none() || self.sheet.is_some() {
            return false;
        }
        if let Some(files) = files {
            self.remote_upload(files.to_vec());
        }
        true
    }

    /// Clic dans la barre latérale ou le menu : la boîte « Se connecter à un serveur ».
    pub(super) fn ask_server(&mut self) {
        self.end_edit(true);
        self.sheet = Some(Sheet { kind: SheetKind::Connect, error: None, reveal: true });
        self.open_sheet_field();
    }

    /// Zone de la fenêtre touchée par un clic droit sur un serveur de la barre latérale : son menu.
    pub(super) fn remote_nav_menu(&mut self, server: String, at: (i32, i32), cx: &mut Cx) {
        let s = self.s;
        let loc = Location::Remote { server: server.clone(), path: String::new() };
        let mut m = Menu::new();
        m.item(cmd::OPEN, s.open).item(cmd::OPEN_TAB, s.open_new_tab).sep();
        if self.remote_connected(&server) {
            m.item(cmd::REFRESH, s.sftp_disconnect);
        }
        m.item(cmd::DELETE, s.sftp_forget);
        cx.after(move |win| {
            let picked = m.show(win, at, false);
            with_app(win, |app, _| match picked {
                Some(cmd::OPEN) => app.navigate(loc),
                Some(cmd::OPEN_TAB) => app.new_tab(loc, false),
                Some(cmd::REFRESH) => app.remote_disconnect(&server),
                Some(cmd::DELETE) => app.forget_server(&server),
                _ => {}
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F3: what an upload does with the names already in the server folder, for each answer.
    #[test]
    fn upload_plan_follows_the_answer() {
        let e = |name: &str, dir: bool, link: bool| Entry { name: name.into(), dir, link, size: 0, mtime: 0 };
        let there = vec![e("notes.md", false, false), e("notes (2).md", false, false), e("Alpha", true, false), e("Gamma", true, false), e("ln", false, true)];
        let items: Vec<(String, bool)> = [("notes.md", false), ("Alpha", true), ("fresh.txt", false), ("Gamma", false), ("ln", false), ("Beta", true)]
            .iter()
            .map(|(n, d)| (n.to_string(), *d))
            .collect();
        let plan = |clash| upload_plan("/srv", &items, &there, clash);
        let s = |n: &str, to: &str| Some((n.to_string(), to.to_string()));
        assert_eq!(
            plan(Clash::Replace),
            [
                s("notes.md", "/srv/notes.md"),
                s("Alpha", "/srv"),
                s("fresh.txt", "/srv/fresh.txt"),
                s("Gamma (2)", "/srv/Gamma (2)"),
                s("ln (2)", "/srv/ln (2)"),
                s("Beta", "/srv")
            ]
        );
        assert_eq!(
            plan(Clash::KeepBoth),
            [
                s("notes (3).md", "/srv/notes (3).md"),
                s("Alpha (2)", "/srv/Alpha (2)"),
                s("fresh.txt", "/srv/fresh.txt"),
                s("Gamma (2)", "/srv/Gamma (2)"),
                s("ln (2)", "/srv/ln (2)"),
                s("Beta", "/srv")
            ]
        );
        assert_eq!(plan(Clash::Skip), [None, None, s("fresh.txt", "/srv/fresh.txt"), None, None, s("Beta", "/srv")]);
        // two items of one upload with the same name (from two local folders): the second never replaces the first
        let twice = vec![("a.txt".to_string(), false), ("a.txt".to_string(), false)];
        assert_eq!(upload_plan("/", &twice, &[], Clash::Replace), [s("a.txt", "/a.txt"), s("a (2).txt", "/a (2).txt")]);
    }

    /// F2: a download never lands on a file or a folder that is already there (sftp.exe would overwrite or merge),
    /// and two items of one download never share a name.
    #[test]
    fn downloads_get_free_names() {
        let to = std::env::temp_dir().join(format!("fex-sftp-dl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&to);
        std::fs::create_dir_all(to.join("photos")).unwrap();
        std::fs::write(to.join("report.docx"), b"mine").unwrap();
        std::fs::write(to.join(".bashrc"), b"mine").unwrap();
        let items = vec![
            ("/srv/report.docx".to_string(), false),
            ("/srv/photos".to_string(), true),
            ("/srv/.bashrc".to_string(), false),
            ("/srv/new.txt".to_string(), false),
            ("/other/new.txt".to_string(), false),
            ("/srv/a:b".to_string(), false),
        ];
        let got: Vec<String> = download_targets(&to, &items).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(got, ["report (2).docx", "photos (2)", ".bashrc (2)", "new.txt", "new (2).txt", "a_b"]);
        assert_eq!(std::fs::read(to.join("report.docx")).unwrap(), b"mine");
        let _ = std::fs::remove_dir_all(&to);
    }

    /// The files of a server folder of this PC, through the server program of Git (None: it is not there).
    fn bench(tag: &str, files: &[&str]) -> Option<(String, PathBuf, String)> {
        let server = sftp::tests::test_server()?;
        let (dir, seen) = sftp::tests::scratch(tag);
        std::fs::create_dir_all(dir.join("there")).unwrap();
        for f in files {
            std::fs::write(dir.join("there").join(f), f).unwrap();
        }
        Some((server, dir, format!("{seen}/there")))
    }

    /// Renaming onto a name already used leaves both files as they are, hidden ones too.
    #[test]
    fn a_rename_never_takes_the_place_of_another_file() {
        let Some((server, dir, there)) = bench("rename", &["a.txt", "b.txt", ".hidden"]) else { return };
        let mut s = Session::open_direct(&server).unwrap();
        let text = |n: &str| std::fs::read_to_string(dir.join("there").join(n)).unwrap_or_default();
        for taken in ["b.txt", ".hidden", "B.TXT"] {
            assert_eq!(rename_there(&mut s, &there, "a.txt", taken, "taken"), Err("taken".to_string()), "{taken}");
        }
        assert_eq!((text("a.txt").as_str(), text("b.txt").as_str(), text(".hidden").as_str()), ("a.txt", "b.txt", ".hidden"));
        rename_there(&mut s, &there, "a.txt", "c.txt", "taken").unwrap();
        rename_there(&mut s, &there, "c.txt", "C.txt", "taken").unwrap();
        let mut names: Vec<String> = s.list(&there).unwrap().into_iter().map(|e| e.name).collect();
        names.sort();
        assert_eq!(names, [".hidden", "C.txt", "b.txt"]);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// One item of several that cannot come: the others arrive, it is named. Alone: it fails, and leaves nothing.
    #[test]
    fn one_refused_item_does_not_stop_the_others() {
        let Some((server, dir, there)) = bench("bring", &["a.txt", "z.txt"]) else { return };
        let mut s = Session::open_direct(&server).unwrap();
        let to = dir.join("here");
        std::fs::create_dir_all(&to).unwrap();
        let get = |s: &mut Session, names: &[&str], work: &Work| {
            let items: Vec<(String, bool)> = names.iter().map(|n| (format!("{there}/{n}"), false)).collect();
            let arriving: Vec<(PathBuf, PathBuf)> = download_targets(&to, &items).into_iter().map(|t| (ops::part_name(&t), t)).collect();
            bring(s, &items, &arriving, work)
        };
        let work = Work::default();
        get(&mut s, &["a.txt", "gone.txt", "z.txt"], &work).unwrap();
        assert_eq!((work.left_out().count, work.left_out().names), (1, vec!["gone.txt".to_string()]));
        assert!(get(&mut s, &["gone.txt"], &work).is_err());
        assert!(get(&mut s, &["gone.txt", "gone too.txt"], &work).is_err(), "nothing arrived");
        let mut here: Vec<String> = std::fs::read_dir(&to).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        here.sort();
        assert_eq!(here, ["a.txt", "z.txt"]);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two transfers asked of one server. The one that waits is cancelled: the connection stays. The one under way is: it
    /// takes the connection with it, and what waits behind gets a new one. Lost by itself, it does not come back.
    #[test]
    fn a_cancelled_transfer_costs_nothing_to_the_others() {
        use std::sync::atomic::AtomicUsize;
        let Some((server, dir, there)) = bench("queue", &["a.txt"]) else { return };
        let opened = Arc::new(AtomicUsize::new(0));
        let count = opened.clone();
        let mut link = Link::new(move || {
            count.fetch_add(1, Ordering::Relaxed);
            Session::open_direct(&server)
        });
        let going = || Going(Arc::new(Work::default()));
        assert!(link.turn(&going()).unwrap().list(&there).is_ok() && link.settle());
        let waiting = going();
        waiting.stop.store(true, Ordering::Relaxed);
        assert_eq!(link.turn(&waiting).err().as_deref(), Some(sftp::STOPPED));
        assert!(link.settle());
        assert_eq!(opened.load(Ordering::Relaxed), 1);
        // cancelled in the middle
        let running = going();
        let s = link.turn(&running).unwrap();
        s.work = Some(running.0.clone());
        running.stop.store(true, Ordering::Relaxed);
        assert_eq!(s.list(&there), Err(sftp::STOPPED.to_string()));
        assert!(link.settle() && link.session.is_none(), "the thread stays, for the folder that is read again");
        assert!(link.turn(&going()).unwrap().list(&there).is_ok() && link.settle());
        assert_eq!(opened.load(Ordering::Relaxed), 2);
        // lost
        link.session().unwrap().kill();
        assert!(!link.settle());
        assert_eq!(link.turn(&going()).err().as_deref(), Some(sftp::CLOSED));
        assert_eq!(opened.load(Ordering::Relaxed), 2, "nothing connects again by itself");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
