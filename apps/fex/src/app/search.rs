//! La recherche instantanée : l'index de tous les disques et les recherches lancées à chaque frappe, hors du fil
//! de l'interface.
//!
//! Un fil de service tient l'index à jour sans droits d'administrateur :
//! 1. au lancement, il relit l'index enregistré la dernière fois (prêt en une fraction de seconde), puis demande
//!    au journal des modifications de NTFS ce qui a changé depuis, et ne relit que ces dossiers-là ;
//! 2. sans index enregistré (premier lancement) ou si le journal ne remonte pas assez loin, il parcourt les disques ;
//! 3. ensuite il suit le journal toutes les secondes et demie, et enregistre l'index de temps en temps ;
//! 4. quand plus personne ne cherche depuis une minute et demie, l'index quitte la mémoire ; il y revient en une
//!    demi-seconde à la recherche suivante (étapes 1 et 2).
//!
//! What has no journal (a USB stick, a network drive, a fixed disk in exFAT) is read in full, at most once every 15 min.

use super::{App, model::Item};
use crate::ui::Sender;
use fex_core::{
    index::{self, DirSync, F_DIR, F_HIDDEN, F_SYSTEM, Index, NO_PARENT, Progress},
    listing::{ATTR_DIRECTORY, ATTR_HIDDEN, ATTR_SYSTEM},
    query::{Clock, Found, Options, Order, Query},
    usn,
};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives},
        System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL},
    },
    core::PCWSTR,
};

/// Nombre de résultats montrés dans la liste (le total, lui, est toujours compté).
pub const LIMIT: usize = 10_000;
/// Intervalle entre deux lectures du journal des modifications.
const WATCH_EVERY: Duration = Duration::from_millis(1500);
/// Dossiers remis à jour par passe (le verrou d'écriture sur l'index reste bref).
const SYNC_BATCH: usize = 256;
/// Sans recherche pendant ce temps, l'index quitte la mémoire.
const IDLE: Duration = Duration::from_secs(90);
/// Intervalle minimal entre deux enregistrements de l'index quand il change.
const SAVE_EVERY: Duration = Duration::from_secs(900);

pub struct SearchIndex {
    pub index: RwLock<Index>,
    /// L'index est prêt à répondre.
    ready: AtomicBool,
    pub progress: Progress,
    cancel: AtomicBool,
    /// Augmente à chaque changement de l'index : des résultats affichés peuvent alors être dépassés.
    pub version: AtomicU64,
    service: Mutex<Option<JoinHandle<()>>>,
    /// Dernière fois qu'une recherche a eu besoin de l'index.
    used: Mutex<Instant>,
    /// L'index a quitté la mémoire faute d'usage ; `wanted` demande son retour.
    asleep: AtomicBool,
    wanted: AtomicBool,
    /// Wakes the service while the index is asleep: nothing runs until somebody searches or the window closes.
    bell: (Mutex<()>, Condvar),
    /// The drives without a journal: only a look at their folders tells what changed there.
    bare: Mutex<Vec<PathBuf>>,
    /// Folders of these drives where something has just changed.
    look: Mutex<HashSet<PathBuf>>,
}

impl SearchIndex {
    fn new() -> SearchIndex {
        // Word, PDF and the like: how to read what is written in them
        let _ = fex_core::query::DOCUMENTS.set(crate::shell::documents::READER);
        SearchIndex {
            index: RwLock::new(Index::default()),
            ready: AtomicBool::new(false),
            progress: Progress::default(),
            cancel: AtomicBool::new(false),
            version: AtomicU64::new(0),
            service: Mutex::new(None),
            used: Mutex::new(Instant::now()),
            asleep: AtomicBool::new(false),
            wanted: AtomicBool::new(false),
            bell: (Mutex::new(()), Condvar::new()),
            bare: Mutex::default(),
            look: Mutex::default(),
        }
    }

    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Relaxed)
    }

    /// L'index a quitté la mémoire faute d'usage (il revient à la première recherche).
    pub fn sleeping(&self) -> bool {
        self.asleep.load(Ordering::Relaxed)
    }

    /// On cherche, ou on s'apprête à chercher : l'index doit être en mémoire, et y rester.
    pub fn touch(&self) {
        *self.used.lock().unwrap() = Instant::now();
        if self.sleeping() {
            self.wanted.store(true, Ordering::Relaxed);
            self.ring();
        }
    }

    /// Is `path` on a drive that nothing follows between two full reads?
    pub fn is_bare(&self, path: &Path) -> bool {
        self.bare.lock().unwrap().iter().any(|root| path.starts_with(root))
    }

    /// Something changed in these folders: the index looks at them now, when no journal will tell it.
    pub fn look_again(&self, dirs: impl IntoIterator<Item = PathBuf>) {
        let dirs: Vec<PathBuf> = dirs.into_iter().filter(|d| self.is_bare(d)).collect();
        self.look.lock().unwrap().extend(dirs);
    }

    fn ring(&self) {
        // (the lock: never between the last look of the service and its wait)
        drop(self.bell.0.lock().unwrap());
        self.bell.1.notify_all();
    }

    /// While the index is asleep: waits until it is wanted, or no longer needed at all.
    fn wait_bell(&self) {
        let quiet = self.bell.0.lock().unwrap();
        drop(self.bell.1.wait_while(quiet, |()| !self.stopping() && !self.wanted.load(Ordering::Relaxed)));
    }

    /// Arrête le fil de service et attend qu'il ait enregistré l'index (fermeture de l'application).
    pub fn shutdown(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.ring();
        if let Some(h) = self.service.lock().unwrap().take() {
            let _ = h.join();
        }
    }

    fn stopping(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// Les disques à indexer : les disques fixes (pas les clés USB, les lecteurs réseau ni les CD).
/// La variable PLUME_FEX_INDEX_ROOTS les remplace par une liste de dossiers séparés par « ; » (essais) ;
/// vide, elle désactive l'index.
fn roots() -> Vec<PathBuf> {
    if let Some(v) = std::env::var_os("PLUME_FEX_INDEX_ROOTS") {
        return std::env::split_paths(&v).filter(|p| p.is_dir()).collect();
    }
    let mask = unsafe { GetLogicalDrives() };
    (0..26u32)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| format!("{}:\\", (b'A' + i as u8) as char))
        .filter(|root| {
            let w: Vec<u16> = root.encode_utf16().chain(Some(0)).collect();
            // 3 = DRIVE_FIXED
            unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) == 3 }
        })
        .map(PathBuf::from)
        .collect()
}

// ───────────────────────── disques sans journal suivi ─────────────────────────

/// Disques qui vont et viennent : clés USB et cartes (DRIVE_REMOVABLE = 2), lecteurs réseau (DRIVE_REMOTE = 4).
/// Ils sont lus quand ils apparaissent, retirés quand ils disparaissent, et relus en entier de temps en temps.
/// PLUME_FEX_EXTRA_ROOTS (essais) : une liste de dossiers à la place ; avec PLUME_FEX_INDEX_ROOTS seul, aucun.
fn extra_roots() -> Vec<PathBuf> {
    if let Some(v) = std::env::var_os("PLUME_FEX_EXTRA_ROOTS") {
        return std::env::split_paths(&v).filter(|p| p.is_dir()).collect();
    }
    if std::env::var_os("PLUME_FEX_INDEX_ROOTS").is_some() {
        return vec![];
    }
    let mask = unsafe { GetLogicalDrives() };
    (0..26u32)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| format!("{}:\\", (b'A' + i as u8) as char))
        .filter(|root| {
            let w: Vec<u16> = root.encode_utf16().chain(Some(0)).collect();
            matches!(unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) }, 2 | 4)
        })
        .map(PathBuf::from)
        // un lecteur de cartes vide, un partage injoignable : rien à lire
        .filter(|p| p.is_dir())
        .collect()
}

fn root_key(p: &Path) -> String {
    p.display().to_string().trim_end_matches('\\').to_lowercase()
}

fn ms_env(name: &str, default: Duration) -> Duration {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).map_or(default, Duration::from_millis)
}

/// Les disques sans journal que l'index contient déjà (ceux de la dernière fois) : (numéro de la racine, dernière lecture).
type Extras = HashMap<String, (u32, Option<Instant>)>;

/// `read_at`: when each drive was last read, for what the index in memory holds of it (None: not known).
fn adopt_extras(s: &SearchIndex, plan: &Plan, read_at: impl Fn(&str) -> Option<Instant>) -> Extras {
    let followed: HashSet<String> = plan.roots.iter().map(|r| root_key(r)).collect();
    let ix = s.index.read().unwrap();
    let extras = ix.roots().into_iter().map(|(id, name)| (id, name.to_lowercase())).filter(|(_, name)| !followed.contains(name));
    extras.map(|(id, name)| (name.clone(), (id, read_at(&name)))).collect()
}

/// Met l'index d'accord avec les disques sans journal présents (`roots`). Vrai si quelque chose a changé.
fn follow_extras(s: &SearchIndex, extras: &mut Extras, roots: Vec<PathBuf>, every: Duration) -> bool {
    let present: HashMap<String, PathBuf> = roots.into_iter().map(|p| (root_key(&p), p)).collect();
    *s.bare.lock().unwrap() = present.values().cloned().collect();
    let mut changed = false;
    let gone: Vec<String> = extras.keys().filter(|k| !present.contains_key(*k)).cloned().collect();
    for k in gone {
        if let Some((id, _)) = extras.remove(&k) {
            s.index.write().unwrap().drop_root(id);
            changed = true;
        }
    }
    for (k, path) in present {
        let due = extras.get(&k).is_none_or(|(_, at)| at.is_none_or(|t| t.elapsed() >= every));
        if !due || s.stopping() {
            continue;
        }
        let id = match extras.get(&k) {
            Some((id, _)) => *id,
            None => {
                changed = true;
                s.index.write().unwrap().add_root(&path)
            }
        };
        let dirs = s.index.read().unwrap().dirs_under(id);
        changed |= index::walk(dirs, &mut |f| f(&mut s.index.write().unwrap()), &|| s.stopping());
        extras.insert(k, (id, Some(Instant::now())));
    }
    if changed {
        s.version.fetch_add(1, Ordering::Relaxed);
    }
    changed
}

/// Racine du volume d'un dossier indexé : « C:\ » pour « C:\Users\… ».
fn volume_of(root: &Path) -> PathBuf {
    let s = root.display().to_string();
    PathBuf::from(format!("{}\\", s.get(..2).unwrap_or("")))
}

/// Démarre le service de l'index. `dir` : dossier des données de Plume FEx (l'index y est enregistré).
/// `App::on_index_ready` est appelé dès qu'on peut chercher.
pub fn start(sender: Sender, dir: PathBuf) -> Arc<SearchIndex> {
    let shared = Arc::new(SearchIndex::new());
    let s = shared.clone();
    let handle = std::thread::spawn(move || {
        let ready = || {
            sender.send(|h, cx| {
                if let Some(app) = h.as_any().downcast_mut::<App>() {
                    app.on_index_ready(cx);
                }
            });
        };
        service(&s, &ready, &dir, &Disks::of_this_pc());
    });
    *shared.service.lock().unwrap() = Some(handle);
    shared
}

fn publish(s: &SearchIndex, ix: Index, ready: &dyn Fn()) {
    *s.index.write().unwrap() = ix;
    s.ready.store(true, Ordering::Relaxed);
    s.version.fetch_add(1, Ordering::Relaxed);
    ready();
}

/// Writes the index to its file; false if that failed.
fn save(s: &SearchIndex, file: &Path, roots: &[PathBuf], positions: &[Option<usn::Position>]) -> bool {
    let volumes: Vec<(String, u64, i64)> =
        roots.iter().zip(positions).map(|(r, p)| (r.display().to_string(), p.map_or(0, |p| p.journal), p.map_or(-1, |p| p.next))).collect();
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let ix = s.index.read().unwrap();
    ix.save(file, &volumes).is_ok()
}

/// Reporte dans l'index ce que le journal du volume signale depuis `from`.
/// `Ok(None)` : la position n'est plus lisible, il faut reparcourir le disque.
fn catch_up(s: &SearchIndex, volume: &Path, from: usn::Position) -> std::io::Result<Option<(usn::Position, bool)>> {
    let mut touched = HashSet::new();
    let to = match usn::read(volume, from, &mut |parent| {
        touched.insert(parent);
    })? {
        usn::Read::Lost => return Ok(None),
        usn::Read::UpTo(p) => p,
    };
    if touched.is_empty() {
        return Ok(Some((to, false)));
    }
    // les dossiers touchés que l'index connaît ; les autres sont des dossiers nouveaux, que la relecture de leur
    // parent fera découvrir
    let mut todo: Vec<(u32, bool)> = {
        let ix = s.index.read().unwrap();
        // (an identifier says something on its own volume only)
        let here = |name: &str| volume_of(Path::new(name)).as_os_str().eq_ignore_ascii_case(volume);
        let roots: Vec<u32> = ix.roots_with_ids().into_iter().filter(|(_, name)| here(name)).map(|(root, _)| root).collect();
        touched.iter().flat_map(|&f| roots.iter().filter_map(|&root| ix.dir_by_id(root, f)).collect::<Vec<_>>()).map(|d| (d, false)).collect()
    };
    Ok(Some((to, sync(s, &mut todo))))
}

/// Folders of a drive without a journal that are to be looked at again. One that is gone: the nearest folder that is there.
fn look(s: &SearchIndex) -> bool {
    let dirs = std::mem::take(&mut *s.look.lock().unwrap());
    if dirs.is_empty() {
        return false;
    }
    let there: HashSet<&Path> = dirs.iter().filter_map(|d| d.ancestors().find(|p| p.is_dir())).filter(|p| s.is_bare(p)).collect();
    let mut todo: Vec<(u32, bool)> = {
        let ix = s.index.read().unwrap();
        there.into_iter().filter_map(|p| ix.find(p)).map(|d| (d, false)).collect()
    };
    sync(s, &mut todo)
}

/// Makes these folders of the index match the disk (`true`: one the index has just met), and those found inside them. Did
/// anything change?
fn sync(s: &SearchIndex, todo: &mut Vec<(u32, bool)>) -> bool {
    let mut changed = false;
    while !todo.is_empty() && !s.stopping() {
        let take = todo.len().min(SYNC_BATCH);
        // les dossiers sont lus sur le disque hors de tout verrou
        let paths: Vec<(u32, bool, PathBuf)> = {
            let ix = s.index.read().unwrap();
            todo.drain(..take).map(|(d, fresh)| (d, fresh, ix.path(d))).collect()
        };
        let mut denied = vec![];
        let batch: Vec<DirSync> = paths
            .into_iter()
            .filter_map(|(dir, fresh, path)| match index::list_for_sync(&path) {
                Ok(listing) => Some(DirSync { dir, listing, fresh }),
                Err(e) => {
                    // accès refusé : le dossier existe, mais on ne saura pas ce qu'il contient
                    if e.kind() == std::io::ErrorKind::PermissionDenied {
                        denied.push(dir);
                    }
                    None
                }
            })
            .collect();
        let (new_dirs, c) = {
            let mut ix = s.index.write().unwrap();
            denied.into_iter().for_each(|d| ix.deny(d));
            ix.sync_dirs(&batch)
        };
        changed |= c;
        todo.extend(new_dirs.into_iter().map(|d| (d, true)));
    }
    if changed {
        s.version.fetch_add(1, Ordering::Relaxed);
    }
    changed
}

/// The drives the service looks after, and how often (the tests give folders and short times).
struct Disks {
    fixed: Vec<PathBuf>,
    /// Does this volume (« C:\\ ») keep a journal of its changes? A disk in exFAT or FAT32 does not.
    journal: fn(&Path) -> bool,
    /// Drives that come and go.
    extra: Box<dyn Fn() -> Vec<PathBuf>>,
    /// Without a search for this long, the index leaves memory.
    idle: Duration,
    /// Drives without a journal: how often to look which ones are there, and to read them in full.
    extra_check: Duration,
    extra_every: Duration,
}

impl Disks {
    fn of_this_pc() -> Disks {
        Disks {
            fixed: roots(),
            journal: |volume| usn::position(volume).is_ok(),
            extra: Box::new(extra_roots),
            // PLUME_FEX_INDEX_IDLE_MS : délai de mise en sommeil (essais)
            idle: ms_env("PLUME_FEX_INDEX_IDLE_MS", IDLE),
            // clés USB, cartes, lecteurs réseau : regardés toutes les 10 s, relus en entier toutes les 15 min
            extra_check: ms_env("PLUME_FEX_EXTRA_CHECK_MS", Duration::from_secs(10)),
            extra_every: ms_env("PLUME_FEX_EXTRA_EVERY_MS", Duration::from_secs(15 * 60)),
        }
    }

    /// Every drive without a journal that answers now.
    fn unfollowed(&self, plan: &Plan) -> Vec<PathBuf> {
        (self.extra)().into_iter().chain(plan.unfollowed.iter().filter(|p| p.is_dir()).cloned()).collect()
    }
}

/// Ce qu'il faut pour ouvrir et suivre l'index.
struct Plan {
    file: PathBuf,
    /// Fixed drives the journal follows, their volumes and their names.
    roots: Vec<PathBuf>,
    volumes: Vec<PathBuf>,
    names: Vec<String>,
    /// Fixed drives without a journal: looked after like USB sticks. Among the others, they would have every drive read
    /// again each time the index comes back, since nothing says what changed on them.
    unfollowed: Vec<PathBuf>,
    threads: usize,
}

impl Plan {
    fn new(dir: &Path, disks: &Disks) -> Plan {
        let (roots, unfollowed): (Vec<PathBuf>, Vec<PathBuf>) = disks.fixed.iter().cloned().partition(|r| (disks.journal)(&volume_of(r)));
        Plan {
            file: dir.join("index.bin"),
            volumes: roots.iter().map(|r| volume_of(r)).collect(),
            names: roots.iter().map(|r| r.display().to_string()).collect(),
            unfollowed,
            threads: std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 12),
            roots,
        }
    }
}

/// The index just put in memory.
struct Opened {
    /// Position du journal de chaque volume.
    positions: Vec<Option<usn::Position>>,
    /// L'index diffère de celui du fichier.
    dirty: bool,
    /// Every fixed drive has just been read, those without a journal included.
    built: bool,
}

/// Met l'index en mémoire : celui de la dernière fois, rattrapé par le journal, sinon un parcours complet.
/// None : arrêt demandé en cours de route.
fn open(s: &SearchIndex, plan: &Plan, ready: &dyn Fn()) -> Option<Opened> {
    let mut positions: Vec<Option<usn::Position>> = vec![None; plan.roots.len()];
    let mut dirty = false;
    // 1. l'index de la dernière fois, s'il porte sur les mêmes disques et n'est pas encombré d'éléments supprimés
    let mut current = false;
    if let Ok((ix, saved)) = Index::load(&plan.file)
        && saved.iter().map(|v| &v.0).eq(plan.names.iter())
        && ix.deleted() * 5 < ix.len().max(1)
    {
        positions = saved.iter().map(|(_, journal, next)| (*next >= 0).then_some(usn::Position { journal: *journal, next: *next })).collect();
        publish(s, ix, ready);
        current = true;
        for (position, volume) in positions.iter_mut().zip(&plan.volumes) {
            let caught = position.and_then(|from| catch_up(s, volume, from).ok().flatten());
            match caught {
                Some((to, changed)) => {
                    *position = Some(to);
                    dirty |= changed;
                }
                // pas de journal, ou il ne remonte plus jusqu'à notre dernière lecture : on ne sait pas ce qui a changé
                None => current = false,
            }
        }
    }
    // 2. sinon, parcours complet des disques ; la position du journal est notée avant, pour rattraper ensuite
    //    ce qui aura changé pendant le parcours
    if !current && !s.stopping() {
        let before: Vec<Option<usn::Position>> = plan.volumes.iter().map(|v| usn::position(v).ok()).collect();
        let all: Vec<PathBuf> = plan.roots.iter().chain(&plan.unfollowed).cloned().collect();
        let mut ix = index::build(&all, plan.threads, &s.progress, &s.cancel);
        if s.stopping() {
            return None;
        }
        ix.compute_rank(plan.threads);
        publish(s, ix, ready);
        positions = before;
        for (position, volume) in positions.iter_mut().zip(&plan.volumes) {
            *position = position.and_then(|from| catch_up(s, volume, from).ok().flatten()).map(|(to, _)| to);
        }
        save(s, &plan.file, &plan.roots, &positions);
        dirty = false;
    }
    (!s.stopping()).then_some(Opened { positions, dirty, built: !current })
}

fn service(s: &SearchIndex, ready: &dyn Fn(), dir: &Path, disks: &Disks) {
    if disks.fixed.is_empty() {
        return;
    }
    // en retrait : l'indexation ne doit pas gêner ce que l'utilisateur fait pendant ce temps
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    let mut plan = Plan::new(dir, disks);
    let Some(Opened { mut positions, mut dirty, built }) = open(s, &plan, ready) else { return };
    s.touch();
    let (mut last_save, mut last_watch) = (Instant::now(), Instant::now());
    let mut extras = adopt_extras(s, &plan, |_| built.then(Instant::now));
    // what the drives without a journal brought since the index was last saved: nothing else would give it back
    let mut extras_unsaved = follow_extras(s, &mut extras, disks.unfollowed(&plan), disks.extra_every);
    dirty |= extras_unsaved;
    let mut last_extra = Instant::now();
    while !s.stopping() {
        // en sommeil : l'index n'est plus en mémoire ; il y revient (en une demi-seconde) dès qu'on veut chercher
        if s.sleeping() {
            s.wait_bell();
            if s.wanted.swap(false, Ordering::Relaxed) {
                // (a disk may have lost its journal, or received one)
                plan = Plan::new(dir, disks);
                let Some(o) = open(s, &plan, ready) else { return };
                (positions, dirty) = (o.positions, o.dirty);
                extras = adopt_extras(s, &plan, |name| if o.built { Some(Instant::now()) } else { extras.get(name).and_then(|e| e.1) });
                extras_unsaved = follow_extras(s, &mut extras, disks.unfollowed(&plan), disks.extra_every);
                dirty |= extras_unsaved;
                last_extra = Instant::now();
                s.asleep.store(false, Ordering::Relaxed);
                s.touch();
                last_watch = Instant::now();
            }
            continue;
        }
        std::thread::sleep(Duration::from_millis(100));
        if last_extra.elapsed() >= disks.extra_check {
            last_extra = Instant::now();
            extras_unsaved |= follow_extras(s, &mut extras, disks.unfollowed(&plan), disks.extra_every);
            dirty |= extras_unsaved;
        }
        if look(s) {
            // (no journal will tell it again: saved like a full read)
            (dirty, extras_unsaved) = (true, true);
        }
        // veille : le journal dit quels dossiers ont changé
        if last_watch.elapsed() >= WATCH_EVERY {
            last_watch = Instant::now();
            for (position, volume) in positions.iter_mut().zip(&plan.volumes) {
                if let Some(from) = *position
                    && !s.stopping()
                {
                    match catch_up(s, volume, from) {
                        Ok(Some((to, changed))) => {
                            *position = Some(to);
                            dirty |= changed;
                        }
                        // position perdue en cours de route (journal recréé) : ce volume ne sera plus suivi d'ici
                        // la prochaine ouverture de l'index, qui reparcourra le disque
                        Ok(None) => *position = None,
                        Err(_) => {}
                    }
                }
            }
        }
        // L'enregistrement (des dizaines de mégaoctets) n'a pas lieu à chaque changement : le fichier peut avoir
        // un peu de retard, le journal le rattrape à la prochaine ouverture.
        let stale = dirty && last_save.elapsed() > SAVE_EVERY;
        let unused = || s.used.lock().unwrap().elapsed() > disks.idle;
        if stale || (extras_unsaved && unused()) {
            if save(s, &plan.file, &plan.roots, &positions) {
                extras_unsaved = false;
            }
            dirty = false;
            last_save = Instant::now();
        }
        // personne ne cherche plus depuis un moment : l'index quitte la mémoire
        // (asked again: saving takes a moment, somebody may have come to search)
        if unused() && !s.stopping() {
            if extras_unsaved {
                // the file does not have what was read last: those drives are to be read again
                extras.values_mut().for_each(|e| e.1 = None);
            }
            // (somebody who asked while the index was coming back has had it)
            s.wanted.store(false, Ordering::Relaxed);
            s.ready.store(false, Ordering::Relaxed);
            s.asleep.store(true, Ordering::Relaxed);
            *s.index.write().unwrap() = Index::default();
            // (somebody came between the last look and the sleep, too early to ring)
            if !unused() {
                s.wanted.store(true, Ordering::Relaxed);
            }
        }
    }
    if dirty && !s.sleeping() && last_save.elapsed() > Duration::from_secs(120) {
        save(s, &plan.file, &plan.roots, &positions);
    }
}

pub struct Request {
    pub tab: u64,
    pub generation: u64,
    pub query: String,
    /// The date and size filters chosen in the interface, in the syntax of the search; read apart from `query`.
    pub extra: String,
    /// Dossier où chercher (None : partout).
    pub scope: Option<PathBuf>,
    pub order: Order,
    pub descending: bool,
    pub cancel: Arc<AtomicBool>,
    /// Réglages choisis dans le bandeau de recherche (type d'éléments, façon de comparer).
    pub options: Options,
}

pub struct Results {
    pub tab: u64,
    pub generation: u64,
    pub items: Vec<Item>,
    pub total: usize,
    pub took_ms: f32,
    /// Version de l'index au moment de la recherche.
    pub version: u64,
    /// The search read the contents of files: it is not run again by itself.
    pub in_contents: bool,
}

fn query_of(req: &Request) -> Query {
    let clock = Clock::system();
    Query::parse_with(&req.query, &clock, &req.options).and(Query::parse(&req.extra, &clock))
}

/// Les numéros des éléments trouvés dans l'index (déjà prêt), `limit` au plus, et leur nombre total.
fn find(ix: &Index, req: &Request, limit: usize) -> Found {
    let query = query_of(req);
    // un dossier de départ que l'index ne connaît pas (lecteur non indexé) : aucun résultat plutôt que tout le disque
    let scope = match &req.scope {
        Some(p) => match ix.find(p) {
            Some(id) => Some(id),
            None => return Found::default(),
        },
        None => None,
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 16);
    ix.search(&query, scope, req.order, req.descending, limit, threads, &req.cancel)
}

/// Cherche dans l'index (déjà prêt) et fabrique les lignes à afficher.
pub fn search(ix: &Index, req: &Request) -> (Vec<Item>, usize) {
    let found = find(ix, req, LIMIT);
    let mut folders: HashMap<u32, Arc<Path>> = HashMap::new();
    let items = found
        .ids
        .iter()
        .filter(|&&i| ix.parent[i as usize] != NO_PARENT)
        .map(|&i| {
            let f = ix.flags[i as usize];
            let parent = ix.parent[i as usize];
            let folder = folders.entry(parent).or_insert_with(|| Arc::from(ix.path(parent))).clone();
            let mut attrs = if f & F_DIR != 0 { ATTR_DIRECTORY } else { 0x20 };
            if f & F_HIDDEN != 0 {
                attrs |= ATTR_HIDDEN;
            }
            if f & F_SYSTEM != 0 {
                attrs |= ATTR_SYSTEM;
            }
            Item {
                name: ix.name(i).to_string(),
                attrs,
                size: ix.size_of(i),
                sized: false,
                mtime: ix.mtime_of(i),
                ctime: 0,
                sel: false,
                icon: Cell::new(-1),
                asked: Cell::new(false),
                drive: None,
                folder: Some(folder),
            }
        })
        .collect();
    (items, found.total)
}

/// La taille de chaque sous-dossier de `dir`, d'après l'index : (nom, octets). None : ce dossier n'est pas dans
/// l'index. `wake` : réveiller l'index s'il dort (sinon, on ne répond que s'il est déjà en mémoire).
pub fn folder_sizes(shared: &SearchIndex, dir: &Path, wake_up: bool) -> Option<Vec<(String, u64)>> {
    if wake_up {
        if roots().is_empty() {
            return None;
        }
        wake(shared, &shared.cancel);
    }
    if !shared.is_ready() {
        return None;
    }
    let ix = shared.index.read().unwrap();
    let id = ix.find(dir)?;
    Some(ix.folder_sizes(id).into_iter().map(|(i, size)| (ix.name(i).to_string(), size)).collect())
}

/// L'index dormait peut-être : on le réveille et on l'attend (une demi-seconde, en général).
fn wake(shared: &SearchIndex, cancel: &AtomicBool) {
    shared.touch();
    let waited = Instant::now();
    while !shared.is_ready() && !cancel.load(Ordering::Relaxed) && waited.elapsed() < Duration::from_secs(120) {
        shared.touch();
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// Écrit tous les résultats d'une recherche (pas seulement ceux que la liste affiche) dans un fichier CSV, avec
/// les colonnes d'Everything : nom, dossier, taille, date de modification. Renvoie le nombre de lignes écrites.
pub fn export(shared: &SearchIndex, req: &Request, file: &Path) -> io::Result<usize> {
    wake(shared, &req.cancel);
    let ix = shared.index.read().unwrap();
    let found = find(&ix, req, usize::MAX);
    let mut out = io::BufWriter::new(std::fs::File::create(file)?);
    // la marque en tête dit aux tableurs que le fichier est en UTF-8
    out.write_all("\u{feff}Name,Path,Size,Date Modified\r\n".as_bytes())?;
    let quoted = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let mut folders: HashMap<u32, String> = HashMap::new();
    let mut rows = 0;
    for &i in found.ids.iter().filter(|&&i| ix.parent[i as usize] != NO_PARENT) {
        let parent = ix.parent[i as usize];
        let folder = folders.entry(parent).or_insert_with(|| quoted(&ix.path(parent).display().to_string()));
        let size = if ix.is_dir(i) { String::new() } else { ix.size_of(i).to_string() };
        write!(out, "{},{},{},{}\r\n", quoted(ix.name(i)), folder, size, super::format::iso(ix.mtime_of(i)))?;
        rows += 1;
    }
    out.flush()?;
    Ok(rows)
}

/// Lance une recherche sur un autre fil ; `App::on_search` reçoit les résultats.
pub fn spawn(shared: Arc<SearchIndex>, sender: Sender, req: Request) {
    std::thread::spawn(move || {
        wake(&shared, &req.cancel);
        let t0 = Instant::now();
        let version = shared.version.load(Ordering::Relaxed);
        let in_contents = query_of(&req).reads_content();
        let (items, total) = {
            let ix = shared.index.read().unwrap();
            search(&ix, &req)
        };
        if req.cancel.load(Ordering::Relaxed) {
            return;
        }
        let results = Results { tab: req.tab, generation: req.generation, items, total, took_ms: t0.elapsed().as_secs_f32() * 1000.0, version, in_contents };
        sender.send(move |h, cx| {
            if let Some(app) = h.as_any().downcast_mut::<App>() {
                app.on_search(results, cx);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_become_rows_with_their_folder() {
        let mut ix = Index::default();
        let c = ix.push("C:", NO_PARENT, 0, 0, F_DIR);
        // 2026-11-10 12:00 UTC en FILETIME
        const T: u64 = 134_387_856_000_000_000;
        let docs = ix.push("Docs", c, 0, T, F_DIR);
        ix.push("plan.txt", docs, 120, T, 0);
        ix.push("Plans", docs, 0, T, F_DIR | F_HIDDEN);
        ix.push("other.md", c, 1, 1, 0);
        ix.compute_rank(2);
        let req = |q: &str, scope: Option<&str>| Request {
            tab: 1,
            generation: 1,
            query: q.into(),
            extra: String::new(),
            scope: scope.map(PathBuf::from),
            order: Order::Name,
            descending: false,
            cancel: Arc::new(AtomicBool::new(false)),
            options: Options::default(),
        };
        let (items, total) = search(&ix, &req("plan", None));
        assert_eq!(total, 2);
        assert_eq!(items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["plan.txt", "Plans"]);
        assert_eq!(items[0].folder.as_deref(), Some(Path::new(r"C:\Docs")));
        assert_eq!((items[0].size, items[0].mtime, items[0].is_dir()), (120, T, false));
        assert!(items[1].is_dir() && items[1].is_hidden());
        // dans un dossier ; dans un dossier inconnu de l'index ; la racine elle-même n'est jamais un résultat
        assert_eq!(search(&ix, &req("o", Some(r"C:\Docs"))).1, 0);
        assert_eq!(search(&ix, &req("md", Some(r"C:\"))).1, 1);
        assert_eq!(search(&ix, &req("plan", Some(r"D:\Nope"))).1, 0);
        assert!(search(&ix, &req("c:", None)).0.is_empty());
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> TempDir {
            let d = std::env::temp_dir().join(format!("fex-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            TempDir(d)
        }

        fn sub(&self, name: &str, files: &[&str]) -> PathBuf {
            let d = self.0.join(name);
            std::fs::create_dir_all(&d).unwrap();
            files.iter().for_each(|f| std::fs::write(d.join(f), b"x").unwrap());
            d
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn wait(what: &str, ok: impl Fn() -> bool) {
        let t0 = Instant::now();
        while !ok() {
            assert!(t0.elapsed() < Duration::from_secs(20), "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Two disks without a journal, one fixed and one that comes and goes: the index falls asleep and comes back without
    /// reading them again before their time, and it never comes back unasked.
    #[test]
    fn drives_without_a_journal_are_not_read_at_each_wake() {
        let d = TempDir::new("index-wake");
        let (fixed, usb) = (d.sub("fixed", &["first.txt"]), d.sub("usb", &["stick.txt"]));
        let has = |s: &SearchIndex, p: PathBuf| s.index.read().unwrap().find(&p).is_some();
        let run = |every: Duration, test: &dyn Fn(&SearchIndex)| {
            let s = SearchIndex::new();
            let (fixed, usb) = (fixed.clone(), usb.clone());
            std::thread::scope(|t| {
                t.spawn(|| {
                    let disks = Disks {
                        fixed: vec![fixed],
                        journal: |_| false,
                        extra: Box::new(move || vec![usb.clone()]),
                        idle: Duration::from_millis(300),
                        extra_check: Duration::from_secs(60),
                        extra_every: every,
                    };
                    service(&s, &|| {}, &d.0.join("data"), &disks)
                });
                let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| test(&s)));
                s.shutdown();
                out.unwrap();
            });
        };
        let long = Duration::from_secs(600);
        run(long, &|s| {
            wait("both are read", || has(s, fixed.join("first.txt")) && has(s, usb.join("stick.txt")));
            wait("asleep", || s.sleeping());
            std::fs::write(fixed.join("second.txt"), b"x").unwrap();
            std::fs::write(usb.join("other.txt"), b"x").unwrap();
            wake(s, &s.cancel);
            wait("awake", || !s.sleeping());
            // what was known is back at once, and nothing was read again
            assert!(has(s, fixed.join("first.txt")) && has(s, usb.join("stick.txt")));
            assert!(!has(s, fixed.join("second.txt")) && !has(s, usb.join("other.txt")));
            wait("asleep again", || s.sleeping());
            std::thread::sleep(Duration::from_millis(500));
            assert!(s.sleeping() && !s.is_ready(), "it came back although nobody searched");
        });
        // their time has come: they are read again, from the saved index
        run(Duration::from_millis(1), &|s| {
            wait("the new files are found", || has(s, fixed.join("second.txt")) && has(s, usb.join("other.txt")));
            assert!(has(s, usb.join("stick.txt")));
        });
    }

    #[test]
    fn volumes() {
        assert_eq!(volume_of(Path::new(r"C:\")), PathBuf::from(r"C:\"));
        assert_eq!(volume_of(Path::new(r"d:\Temp\fixture")), PathBuf::from(r"d:\"));
    }
}
