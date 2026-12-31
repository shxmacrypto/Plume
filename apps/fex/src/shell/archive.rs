//! Archives : extraire (zip, 7z, rar, tar, gz, xz, zst, cab, iso…), compresser en zip, protéger par mot de passe.
//!
//! - Sans mot de passe, l'extraction est faite par `tar.exe`, livré avec Windows depuis Windows 10 1803 (c'est bsdtar,
//!   de libarchive) : rien à installer, rien à embarquer. Il ne lit que les noms de la page de codes du PC : un ZIP ou
//!   un 7z dont un nom sort de l'ASCII est lu ici même.
//! - Les ZIP se créent ici même.
//! - Les ZIP et 7z protégés (AES-256) sont lus et écrits ici même : le mot de passe ne passe par aucune ligne de
//!   commande.
//! - Les RAR protégés passent par WinRAR s'il est installé (`Rar.exe`, `UnRAR.exe`) : le format RAR appartient à
//!   son auteur, lui seul sait en créer. Le mot de passe leur est donné sur leur entrée standard.
//!
//! Une extraction ne sort jamais du dossier choisi (chemins « .. » refusés), et un échec ne laisse rien derrière lui.
//! Elle ne commence que si ce que l'archive annonce tient sur le disque (avec une marge), et s'arrête si elle écrit
//! plus que l'annonce ou que la place libre (bombes de décompression).
//!
//! Tout se fait sous un nom provisoire, dans le même dossier ; le résultat ne prend son nom qu'une fois complet.

use super::{
    ops::{self, Clash},
    work::Work,
};
use std::cell::Cell;
use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufReader, BufWriter, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant, SystemTime},
};
use windows::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime, TzSpecificLocalTimeToSystemTime},
};
use zip::{AesMode, CompressionMethod, ZipArchive, ZipWriter, result::ZipError, write::SimpleFileOptions};

/// Pas de fenêtre de console pour les outils.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Centaines de nanosecondes entre 1601 (origine des dates de Windows) et 1970.
const EPOCH_GAP: u64 = 116_444_736_000_000_000;

/// Extensions doubles : « sauvegarde.tar.gz » s'extrait vers « sauvegarde ».
const DOUBLE: [&str; 5] = [".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst", ".tar.lz4"];
const SINGLE: [&str; 18] = ["zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz2", "tbz", "xz", "txz", "zst", "tzst", "cab", "iso", "lzh", "lha", "jar"];

/// Format d'une archive protégée par mot de passe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// ZIP chiffré en AES-256 : s'ouvre dans WinRAR, 7-Zip, WinZip et Windows 11.
    Zip,
    /// 7z chiffré en AES-256, noms de fichiers cachés : s'ouvre dans 7-Zip, WinRAR et NanaZip.
    SevenZ,
    /// RAR, noms de fichiers cachés. Demande WinRAR.
    Rar,
}

/// Pourquoi une extraction n'a pas abouti.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// L'archive est protégée : il faut demander le mot de passe.
    NeedPassword,
    WrongPassword,
    /// L'archive est protégée dans un format que seul WinRAR sait ouvrir, et il n'est pas installé.
    NeedWinRar,
    /// Ce que l'archive annonce (`need` octets) ne tient pas dans la place libre (`free`) : rien n'a été écrit.
    TooBig {
        need: u64,
        free: u64,
    },
    /// L'archive a écrit plus qu'elle n'annonçait : extraction arrêtée, rien n'est gardé.
    Grew,
    /// La place libre allait manquer : extraction arrêtée, rien n'est gardé.
    DiskFull,
    /// L'archive est protégée et compressée d'une façon que ce programme ne sait pas défaire.
    LockedMethod,
    /// L'archive est protégée, dans un genre que ce programme ne sait pas ouvrir.
    Locked,
    /// UnRAR : somme de contrôle fausse (archive abîmée, ou mauvais mot de passe d'un RAR d'ancien format).
    DamagedOrWrong,
    /// UnRAR a échoué avec ce code ; Rar a échoué à créer l'archive avec ce code.
    WinRar(i32),
    RarCreate(i32),
    /// Arrêté par la personne : rien n'est gardé.
    Stopped,
    Message(String),
}

impl From<io::Error> for Failure {
    fn from(e: io::Error) -> Self {
        // 112 : le disque est plein ; 39 : de même, à l'écriture
        if matches!(e.raw_os_error(), Some(112 | 39)) {
            return Failure::DiskFull;
        }
        Failure::Message(e.to_string())
    }
}

/// Ce nom est-il celui d'une archive que l'on sait extraire ?
pub fn is_archive(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    match lower.rsplit_once('.') {
        Some((stem, ext)) => !stem.is_empty() && SINGLE.contains(&ext),
        None => false,
    }
}

/// Nom du dossier d'extraction : le nom de l'archive sans son extension (double comprise).
pub fn stem(name: &str) -> &str {
    let lower = name.to_ascii_lowercase();
    if let Some(d) = DOUBLE.iter().find(|d| lower.ends_with(**d)) {
        return &name[..name.len() - d.len()];
    }
    match name.rfind('.') {
        Some(i) if i > 0 => &name[..i],
        _ => name,
    }
}

// ───────────────────────── outils ─────────────────────────

fn tar() -> Result<PathBuf, String> {
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let exe = root.join("System32").join("tar.exe");
    if exe.is_file() { Ok(exe) } else { Err("tar.exe is missing (it comes with Windows 10 version 1803 and later).".to_string()) }
}

/// Les outils en ligne de commande de WinRAR, s'il est installé : (Rar.exe, UnRAR.exe).
pub fn winrar() -> Option<(PathBuf, PathBuf)> {
    ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"].iter().filter_map(std::env::var_os).map(|p| PathBuf::from(p).join("WinRAR")).find_map(|dir| {
        let (rar, unrar) = (dir.join("Rar.exe"), dir.join("UnRAR.exe"));
        (rar.is_file() && unrar.is_file()).then_some((rar, unrar))
    })
}

/// Ce qu'un outil lit sur son entrée standard.
enum Input<'a> {
    Nothing,
    /// Un mot de passe.
    Text(&'a str),
    File(File),
}

/// Ce qu'un outil a laissé : son code de sortie, ce qu'il a écrit (si demandé) et ce qu'il a dit sur sa sortie d'erreur.
struct Said {
    code: i32,
    out: String,
    err: String,
}

/// Lance un outil sans fenêtre et attend qu'il finisse. `look` est appelé de temps en temps : une erreur de sa part, ou
/// la demande d'arrêt de `work`, arrête l'outil.
fn run(cmd: &mut Command, input: Input, keep_out: bool, work: &Work, mut look: impl FnMut() -> Result<(), Failure>) -> Result<Said, Failure> {
    cmd.creation_flags(CREATE_NO_WINDOW).stdout(if keep_out { Stdio::piped() } else { Stdio::null() }).stderr(Stdio::piped());
    let mut text = None;
    cmd.stdin(match input {
        Input::Nothing => Stdio::null(),
        Input::Text(t) => {
            text = Some(t);
            Stdio::piped()
        }
        Input::File(f) => f.into(),
    });
    let mut child = cmd.spawn()?;
    if let (Some(text), Some(mut stdin)) = (text, child.stdin.take()) {
        let _ = stdin.write_all(text.as_bytes());
        let _ = stdin.write_all(b"\n");
    }
    // ses deux sorties sont lues à côté, pour qu'il ne reste jamais bloqué dessus
    fn reader(from: Option<impl Read + Send + 'static>) -> Option<std::thread::JoinHandle<String>> {
        let mut from = from?;
        Some(std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = from.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        }))
    }
    let (out, err) = (reader(child.stdout.take()), reader(child.stderr.take()));
    let mut wait = Duration::from_millis(10);
    let code = loop {
        if let Some(status) = child.try_wait()? {
            break status.code().unwrap_or(-1);
        }
        let t0 = Instant::now();
        let going = if work.stopping() { Err(Failure::Stopped) } else { look() };
        if let Err(why) = going {
            let _ = child.kill();
            let _ = child.wait();
            return Err(why);
        }
        // regarder un grand dossier prend du temps : quatre fois ce temps au moins entre deux regards
        std::thread::sleep(wait.max(t0.elapsed() * 4));
        wait = (wait * 2).min(Duration::from_millis(100));
    };
    look()?;
    let text = |h: Option<std::thread::JoinHandle<String>>| h.and_then(|h| h.join().ok()).unwrap_or_default();
    Ok(Said { code, out: text(out), err: text(err) })
}

/// Un nom que `tar.exe` lit bien sur tous les PC : il prend les autres dans la page de codes de Windows.
fn plain(text: &std::ffi::OsStr) -> bool {
    text.to_str().is_some_and(str::is_ascii)
}

/// `tar.exe` sur cette archive, et ce qu'il lira : une archive au nom qu'il lirait mal lui est donnée ouverte.
fn tar_on(archive: &Path, action: &str) -> Result<(Command, Input<'static>), Failure> {
    let mut cmd = Command::new(tar().map_err(Failure::Message)?);
    cmd.arg(action);
    Ok(if plain(archive.as_os_str()) {
        cmd.arg(archive);
        (cmd, Input::Nothing)
    } else {
        cmd.arg("-");
        (cmd, Input::File(File::open(archive)?))
    })
}

/// Dernière ligne utile de ce que tar.exe a répondu (« Unrecognized archive format »…).
fn tar_message(stderr: &str) -> String {
    let line = stderr.lines().rev().map(str::trim).find(|l| !l.is_empty() && !l.contains("Error exit delayed")).unwrap_or("tar.exe failed");
    line.trim_start_matches("tar.exe: ").trim_start_matches("tar: ").to_string()
}

fn tar_extract(archive: &Path, dest: &Path, cap: &Cap) -> Result<(), Failure> {
    let (mut cmd, input) = tar_on(archive, "-xf")?;
    if plain(dest.as_os_str()) {
        cmd.arg("-C").arg(dest);
    } else {
        cmd.current_dir(dest);
    }
    let said = run_watched(&mut cmd, input, dest, cap)?;
    if said.code == 0 {
        return Ok(());
    }
    let refused = refused_names(&said.err);
    if refused.is_empty() || refused.iter().any(|(name, _)| name.is_none()) {
        return Err(Failure::Message(tar_message(&said.err)));
    }
    // Windows creates links only for an administrator, or in developer mode. An archive with some is worth its files.
    let (mut cmd, input) = tar_on(archive, "-tvf")?;
    let links = run(&mut cmd, input, true, cap.work, || Ok(())).map(|list| listed_links(&list.out))?;
    match refused.iter().find(|(name, _)| !name.is_some_and(|n| links.iter().any(|l| l == n))) {
        Some((_, line)) => Err(Failure::Message(tar_message(line))),
        None => {
            refused.iter().filter_map(|(name, _)| *name).for_each(|n| cap.work.leave_out(n));
            Ok(())
        }
    }
}

/// What tar.exe complains about, line by line, with the name of the item when it could not create it (« p/link: Can't
/// create '...' »). A name outside ASCII comes back damaged from tar.exe: it is not recognised, and stays an error.
fn refused_names(stderr: &str) -> Vec<(Option<&str>, &str)> {
    stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.contains("Error exit delayed"))
        .map(|l| (l.split_once(": Can't create ").map(|(n, _)| n).filter(|n| n.is_ascii() && !n.contains('?')), l))
        .collect()
}

/// The symbolic links in the list of `tar -tvf`: « lrwxrwxrwx  0 user group  0 Dec 07 10:00 p/link -> a.txt ».
fn listed_links(list: &str) -> Vec<String> {
    list.lines()
        .filter(|l| l.starts_with('l'))
        .filter_map(|l| {
            let words: Vec<&str> = l.split_whitespace().collect();
            let size = size_word(&words)?;
            // the name comes after the size, the month, the day and the hour or year, one space after the last
            let mut rest = l;
            for w in &words[..size + 4] {
                rest = rest.trim_start().strip_prefix(w)?;
            }
            Some(rest.strip_prefix(' ')?.split_once(" -> ")?.0.to_string())
        })
        .collect()
}

// ───────────────────────── place ─────────────────────────

/// La place libre du disque d'un dossier, et ce qu'une extraction a le droit d'y écrire.
#[derive(Clone, Copy, Debug)]
pub struct Room {
    pub free: u64,
}

impl Room {
    /// Ce qui reste libre en tout cas : un quart de la place, 100 Mo au plus (les autres programmes écrivent aussi).
    fn usable(self) -> u64 {
        self.free - (self.free / 4).min(100 << 20)
    }
}

/// La place libre pour l'utilisateur sur le disque de `dir` (ou de son dossier parent s'il n'existe pas encore).
fn room_for(dir: &Path) -> Room {
    use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::PCWSTR};
    let at = if dir.exists() { dir } else { dir.parent().unwrap_or(dir) };
    let w = super::wide(at);
    let mut free = 0u64;
    let ok = unsafe { GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), Some(&mut free), None, None) }.is_ok();
    // sans réponse de Windows, seule l'annonce de l'archive borne l'extraction
    Room { free: if ok { free } else { u64::MAX } }
}

/// La borne d'une extraction : l'annonce de l'archive (avec un peu de jeu) et la place utilisable.
struct Cap<'a> {
    announced: Option<u64>,
    usable: u64,
    work: &'a Work,
}

impl Cap<'_> {
    fn limit(&self) -> u64 {
        match self.announced {
            // un peu de jeu : liens durs comptés deux fois, arrondis des listes
            Some(a) => a.saturating_add(a / 64).saturating_add(1 << 20).min(self.usable),
            None => self.usable,
        }
    }

    /// Pourquoi on s'arrête après avoir écrit `written` octets.
    fn over(&self, written: u64) -> Failure {
        match self.announced {
            Some(a) if written > a.saturating_add(a / 64).saturating_add(1 << 20) => Failure::Grew,
            _ => Failure::DiskFull,
        }
    }
}

/// Octets des fichiers d'un dossier, sous-dossiers compris (les liens ne sont pas suivis). La taille d'un fichier encore
/// ouvert n'est pas à jour dans la liste de son dossier : celle du dernier créé, en cours d'écriture, est demandée au
/// fichier lui-même.
fn dir_size(p: &Path) -> u64 {
    fn add(p: &Path, last: &mut Option<(SystemTime, PathBuf, u64)>) -> u64 {
        let mut sum = 0u64;
        for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => sum = sum.saturating_add(add(&e.path(), last)),
                Ok(t) if t.is_file() => {
                    let Ok(m) = e.metadata() else { continue };
                    let made = m.created().unwrap_or(SystemTime::UNIX_EPOCH);
                    if last.as_ref().is_none_or(|l| made >= l.0) {
                        *last = Some((made, e.path(), m.len()));
                    }
                    sum = sum.saturating_add(m.len());
                }
                _ => {}
            }
        }
        sum
    }
    let mut last = None;
    let sum = add(p, &mut last);
    match last {
        Some((_, file, listed)) => sum - listed.min(sum) + std::fs::symlink_metadata(&file).map_or(listed, |m| m.len()),
        None => sum,
    }
}

/// Lance un outil d'extraction comme `run`, en surveillant ce qu'il écrit dans `dest` : au-delà de la borne, il est
/// arrêté.
fn run_watched(cmd: &mut Command, input: Input, dest: &Path, cap: &Cap) -> Result<Said, Failure> {
    let limit = cap.limit();
    run(cmd, input, false, cap.work, || {
        let written = dir_size(dest);
        cap.work.done.store(written, Ordering::Relaxed);
        if written > limit { Err(cap.over(written)) } else { Ok(()) }
    })
}

/// Un lecteur qui refuse d'aller au-delà de `left` octets en tout (pour les extractions faites ici même).
struct Capped<'a, R> {
    inner: R,
    left: &'a Cell<u64>,
    hit: &'a Cell<bool>,
    work: &'a Work,
}

impl<R: Read> Read for Capped<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.work.stopping() {
            return Err(io::Error::other("stopped"));
        }
        let n = self.inner.read(buf)?;
        self.work.add(n as u64);
        if n as u64 > self.left.get() {
            self.hit.set(true);
            return Err(io::Error::other("the archive holds more than it says"));
        }
        self.left.set(self.left.get() - n as u64);
        Ok(n)
    }
}

/// Un lecteur qui compte ce qui passe, et s'arrête quand on le demande (ce qu'on met dans une archive).
struct Counted<'a, R> {
    inner: R,
    work: &'a Work,
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.work.stopping() {
            return Err(io::Error::other("stopped"));
        }
        let n = self.inner.read(buf)?;
        self.work.add(n as u64);
        Ok(n)
    }
}

/// Le mot d'une ligne de `tar -tvf` qui donne la taille. « -rw-r--r--  0 user group  1234 Dec 07 10:00 nom » : elle
/// précède le mois (un nom d'utilisateur peut contenir des espaces, le nom du fichier aussi).
fn size_word(words: &[&str]) -> Option<usize> {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    (2..words.len().saturating_sub(1)).find(|&i| MONTHS.contains(&words[i + 1]) && words[i].parse::<u64>().is_ok())
}

/// Ce que `tar -tvf` dit qu'il écrira : la somme des tailles de sa liste. `None` si une ligne ne se comprend pas.
fn listing_total(text: &str) -> Option<u64> {
    let mut total = 0u64;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let words: Vec<&str> = line.split_whitespace().collect();
        let size: u64 = words[size_word(&words)?].parse().ok()?;
        total = total.saturating_add(size);
    }
    Some(total)
}

/// Ce que l'archive annonce qu'elle écrira, d'après son sommaire (ZIP, 7z) ou la liste de tar.exe.
fn announced(archive: &Path, password: Option<&str>, work: &Work) -> Option<u64> {
    match kind(archive) {
        Kind::Zip => {
            if let Ok(mut zip) = File::open(archive).map(BufReader::new).map_err(|_| ()).and_then(|f| ZipArchive::new(f).map_err(|_| ())) {
                return (0..zip.len()).map(|i| zip.by_index_raw(i).map(|f| f.size()).ok()).try_fold(0u64, |t, s| s.map(|s| t.saturating_add(s)));
            }
        }
        Kind::SevenZ => {
            use sevenz_rust2::{ArchiveReader, Password};
            let pw = password.map(Password::from).unwrap_or_else(Password::empty);
            if let Ok(r) = File::open(archive).map_err(sevenz_rust2::Error::from).and_then(|f| ArchiveReader::new(BufReader::new(f), pw)) {
                return Some(r.archive().files.iter().map(|f| f.size()).fold(0u64, u64::saturating_add));
            }
        }
        _ => {}
    }
    let (mut cmd, input) = tar_on(archive, "-tvf").ok()?;
    let said = run(&mut cmd, input, true, work, || Ok(())).ok()?;
    if said.code == 0 { listing_total(&said.out) } else { None }
}

// ───────────────────────── dates ─────────────────────────

/// Date d'un fichier → date d'une entrée ZIP (heure locale, de 1980 à 2107).
fn zip_time(t: SystemTime) -> Option<zip::DateTime> {
    let ft = t.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_nanos() as u64 / 100 + EPOCH_GAP;
    let f = FILETIME { dwLowDateTime: ft as u32, dwHighDateTime: (ft >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&f, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    zip::DateTime::from_date_and_time(local.wYear, local.wMonth as u8, local.wDay as u8, local.wHour as u8, local.wMinute as u8, local.wSecond as u8).ok()
}

/// Date d'une entrée ZIP → date à donner au fichier extrait.
fn file_time(d: zip::DateTime) -> Option<SystemTime> {
    let local = SYSTEMTIME {
        wYear: d.year(),
        wMonth: d.month() as u16,
        wDay: d.day() as u16,
        wHour: d.hour() as u16,
        wMinute: d.minute() as u16,
        wSecond: d.second() as u16,
        ..Default::default()
    };
    let (mut utc, mut f) = (SYSTEMTIME::default(), FILETIME::default());
    unsafe {
        TzSpecificLocalTimeToSystemTime(None, &local, &mut utc).ok()?;
        SystemTimeToFileTime(&utc, &mut f).ok()?;
    }
    let ft = ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    Some(SystemTime::UNIX_EPOCH + Duration::from_nanos(ft.checked_sub(EPOCH_GAP)? * 100))
}

// ───────────────────────── extraire ─────────────────────────

#[derive(PartialEq)]
enum Kind {
    Zip,
    SevenZ,
    Rar,
    Other,
}

fn kind(archive: &Path) -> Kind {
    let mut head = [0u8; 8];
    let n = File::open(archive).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    match &head[..n] {
        [b'P', b'K', 3, 4, ..] | [b'P', b'K', 5, 6, ..] => Kind::Zip,
        [b'R', b'a', b'r', b'!', 0x1a, 7, ..] => Kind::Rar,
        [b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C, ..] => Kind::SevenZ,
        _ => Kind::Other,
    }
}

/// Où va chaque élément d'une archive lue ici : toujours dans le dossier d'extraction, sous un nom que Windows accepte.
/// Deux éléments dont les noms se confondraient (« Lisez » et « lisez », permis ailleurs) sont gardés tous les deux.
#[derive(Default)]
struct Names {
    taken: HashMap<String, String>,
}

impl Names {
    /// Le chemin d'un élément, depuis le dossier d'extraction ; `None` s'il n'a pas de nom. Une lettre de lecteur ou une
    /// barre au début s'en vont, « .. » ne remonte jamais plus haut que le dossier.
    fn place(&mut self, name: &str, dir: bool) -> Option<PathBuf> {
        let mut parts: Vec<String> = vec![];
        for (i, part) in name.split(['/', '\\']).enumerate() {
            match part {
                "" | "." => {}
                ".." => drop(parts.pop()),
                p if i == 0 && p.len() == 2 && p.ends_with(':') => {}
                p => parts.push(ops::windows_name(p)),
            }
        }
        let last = parts.pop()?;
        let folder: PathBuf = parts.iter().collect();
        if dir {
            return Some(folder.join(last));
        }
        let mut n = 1;
        loop {
            let path = folder.join(ops::numbered(&last, n, false));
            // (le même élément écrit deux fois : le dernier compte, comme partout)
            match self.taken.entry(path.to_string_lossy().to_lowercase()) {
                std::collections::hash_map::Entry::Occupied(e) if e.get() != name => n += 1,
                e => {
                    e.or_insert_with(|| name.to_string());
                    return Some(path);
                }
            }
        }
    }
}

/// Le nom d'une entrée de ZIP : en UTF-8, ou sinon dans la page de codes DOS du PC, celle des ZIP faits par Windows.
fn zip_name(raw: &[u8]) -> String {
    use windows::Win32::Globalization::{CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};
    if let Ok(text) = std::str::from_utf8(raw) {
        return text.to_string();
    }
    let mut wide = vec![0u16; raw.len()];
    let n = unsafe { MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), raw, Some(&mut wide)) };
    String::from_utf16_lossy(&wide[..n.max(0) as usize])
}

/// Une archive sans mot de passe lue ici, qui n'a pas pu l'être jusqu'au bout : `tar.exe` essaie à son tour (il connaît
/// plus de méthodes) et dit ce qu'il en est. Un arrêt, un disque plein, une archive qui ment ne se retentent pas.
fn or_tar(tried: Result<(), Failure>, archive: &Path, dest: &Path, cap: &Cap) -> Result<(), Failure> {
    match tried {
        Err(Failure::Message(_) | Failure::WrongPassword | Failure::LockedMethod) => {
            empty_dir(dest)?;
            cap.work.done.store(0, Ordering::Relaxed);
            tar_extract(archive, dest, cap)
        }
        other => other,
    }
}

/// ZIP : sans chiffrement ni nom hors de l'ASCII, bsdtar s'en charge (il connaît plus de méthodes de compression) ;
/// sinon, on le lit ici.
fn extract_zip(archive: &Path, dest: &Path, password: Option<&str>, cap: &Cap) -> Result<(), Failure> {
    let open = || -> Result<ZipArchive<BufReader<File>>, Failure> {
        ZipArchive::new(BufReader::new(File::open(archive)?)).map_err(|e| Failure::Message(e.to_string()))
    };
    let mut zip = match open() {
        Ok(z) => z,
        // une archive que cette bibliothèque ne comprend pas : bsdtar dira ce qu'il en est
        Err(_) => return tar_extract(archive, dest, cap).map_err(locked_by_tar),
    };
    let encrypted = (0..zip.len()).any(|i| zip.by_index_raw(i).is_ok_and(|f| f.encrypted()));
    let known = |m: CompressionMethod| matches!(m, CompressionMethod::Stored | CompressionMethod::Deflated);
    if !encrypted {
        let simple = (0..zip.len()).all(|i| zip.by_index_raw(i).is_ok_and(|f| f.name_raw().is_ascii()));
        let readable = (0..zip.len()).all(|i| zip.by_index_raw(i).is_ok_and(|f| known(f.compression())));
        return if simple || !readable { tar_extract(archive, dest, cap) } else { or_tar(unzip(&mut zip, dest, None, cap), archive, dest, cap) };
    }
    // protégée, elle s'extrait ici, entrée par entrée : une méthode de compression que cette bibliothèque ne connaît
    // pas se dit tout de suite, plutôt qu'après avoir demandé le mot de passe pour rien
    if (0..zip.len()).any(|i| zip.by_index_raw(i).is_ok_and(|f| !known(f.compression()))) {
        return Err(Failure::LockedMethod);
    }
    let Some(password) = password else { return Err(Failure::NeedPassword) };
    unzip(&mut zip, dest, Some(password), cap)
}

/// Écrit dans `dest` chaque entrée d'un ZIP.
fn unzip(zip: &mut ZipArchive<BufReader<File>>, dest: &Path, password: Option<&str>, cap: &Cap) -> Result<(), Failure> {
    // ce qui peut encore être écrit, toutes entrées comprises
    let (left, hit) = (Cell::new(cap.limit()), Cell::new(false));
    let mut names = Names::default();
    let mut longer = None;
    for i in 0..zip.len() {
        if cap.work.stopping() {
            return Err(Failure::Stopped);
        }
        let entry = match password {
            Some(p) => zip.by_index_decrypt(i, p.as_bytes()),
            None => zip.by_index(i),
        };
        let mut entry = match entry {
            Ok(f) => f,
            Err(ZipError::InvalidPassword) => return Err(Failure::WrongPassword),
            Err(e) => return Err(Failure::Message(e.to_string())),
        };
        let Some(rel) = names.place(&zip_name(entry.name_raw()), entry.is_dir()) else { continue };
        let out = dest.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = File::create(&out)?;
        // le contenu est vérifié à la fin de la lecture : une erreur ici, c'est le plus souvent un mauvais mot de passe
        let copied = io::copy(&mut Capped { inner: &mut entry, left: &left, hit: &hit, work: cap.work }, &mut file);
        if hit.get() {
            return Err(cap.over(cap.limit().saturating_add(1)));
        }
        if copied.is_err() && cap.work.stopping() {
            return Err(Failure::Stopped);
        }
        if let Err(e) = copied {
            let text = e.to_string().to_lowercase();
            if password.is_some() && text.contains("declared uncompressed size") {
                longer = Some((i, entry.encrypted()));
                break;
            }
            return Err(if ["auth", "checksum", "crc", "corrupt", "deflate"].iter().any(|k| text.contains(k)) { Failure::WrongPassword } else { e.into() });
        }
        if let Some(t) = entry.last_modified().and_then(file_time) {
            let _ = file.set_modified(t);
        }
    }
    let Some((i, locked)) = longer else { return Ok(()) };
    // it gave more bytes than it says: it lies, but the old ZIP protection checks one byte of the password only, and a
    // wrong password gives this too
    let aes = zip.get_aes_verification_key_and_salt(i).is_ok_and(|k| k.is_some());
    Err(if locked && !aes { Failure::WrongPassword } else { Failure::Grew })
}

/// 7z : sans chiffrement ni nom hors de l'ASCII, bsdtar s'en charge ; sinon, on le lit ici.
fn extract_7z(archive: &Path, dest: &Path, password: Option<&str>, cap: &Cap) -> Result<(), Failure> {
    use sevenz_rust2::{ArchiveReader, Error as E, Password};
    let open = |pw: Password| -> Result<ArchiveReader<BufReader<File>>, E> { ArchiveReader::new(BufReader::new(File::open(archive)?), pw) };
    let pw = password.map(Password::from).unwrap_or_else(Password::empty);
    let (encrypted, simple) = match open(pw.clone()) {
        Ok(r) => ((0..r.archive().files.len()).any(|i| r.archive().is_file_encrypted(i)), r.archive().files.iter().all(|f| f.name().is_ascii())),
        // les noms eux-mêmes sont chiffrés
        Err(E::PasswordRequired) => return Err(if password.is_some() { Failure::WrongPassword } else { Failure::NeedPassword }),
        // un mot de passe a été donné et l'en-tête ne se lit pas : sans mot de passe, il en demanderait un ?
        Err(_) if password.is_some() && matches!(open(Password::empty()), Err(E::PasswordRequired)) => return Err(Failure::WrongPassword),
        // une archive que cette bibliothèque ne comprend pas : bsdtar dira ce qu'il en est
        Err(_) => return tar_extract(archive, dest, cap).map_err(locked_by_tar),
    };
    if !encrypted {
        return if simple { tar_extract(archive, dest, cap) } else { or_tar(un7z(archive, dest, Password::empty(), cap), archive, dest, cap) };
    }
    if password.is_none() {
        return Err(Failure::NeedPassword);
    }
    un7z(archive, dest, pw, cap)
}

/// Écrit dans `dest` chaque entrée d'un 7z.
fn un7z(archive: &Path, dest: &Path, pw: sevenz_rust2::Password, cap: &Cap) -> Result<(), Failure> {
    let mut sz = sevenz_rust2::ArchiveReader::new(BufReader::new(File::open(archive)?), pw).map_err(seven_failure)?;
    let (left, hit) = (Cell::new(cap.limit()), Cell::new(false));
    let mut names = Names::default();
    let r = sz.for_each_entries(|entry, reader| {
        let Some(rel) = names.place(entry.name(), entry.is_directory()) else { return Ok(true) };
        sevenz_rust2::default_entry_extract_fn(entry, &mut Capped { inner: reader, left: &left, hit: &hit, work: cap.work }, &dest.join(rel))
    });
    if hit.get() {
        return Err(cap.over(cap.limit().saturating_add(1)));
    }
    if r.is_err() && cap.work.stopping() {
        return Err(Failure::Stopped);
    }
    r.map_err(seven_failure)
}

/// Ce que devient une erreur de la bibliothèque 7z pendant l'extraction d'une archive protégée.
fn seven_failure(e: sevenz_rust2::Error) -> Failure {
    use sevenz_rust2::Error as E;
    match e {
        E::MaybeBadPassword(_) | E::ChecksumVerificationFailed | E::PasswordRequired => Failure::WrongPassword,
        // une méthode de compression que cette bibliothèque ne connaît pas (ou qu'elle n'a pas ici)
        E::UnsupportedCompressionMethod(_) | E::ExternalUnsupported => Failure::LockedMethod,
        e => Failure::Message(e.to_string()),
    }
}

/// RAR : bsdtar lit ceux qui ne sont pas protégés ; pour les autres il faut UnRAR, qui reçoit le mot de passe sur
/// son entrée standard (ou en argument s'il contient autre chose que de l'ASCII, que l'entrée standard déforme).
fn extract_rar(archive: &Path, dest: &Path, password: Option<&str>, cap: &Cap) -> Result<(), Failure> {
    let Some(password) = password else {
        return match tar_extract(archive, dest, cap) {
            Err(Failure::Message(msg)) if says_locked(&msg) => Err(if winrar().is_some() { Failure::NeedPassword } else { Failure::NeedWinRar }),
            other => other,
        };
    };
    let Some((_, unrar)) = winrar() else { return Err(Failure::NeedWinRar) };
    let mut target = dest.as_os_str().to_os_string();
    target.push("\\");
    let mut cmd = Command::new(unrar);
    cmd.args(["x", "-idq", "-y", "-o+"]);
    if !password.is_ascii() {
        cmd.arg(format!("-p{password}"));
    }
    cmd.arg(archive).arg(target);
    match run_watched(&mut cmd, if password.is_ascii() { Input::Text(password) } else { Input::Nothing }, dest, cap)?.code {
        0 => Ok(()),
        // 11 : mot de passe incorrect ; 12 : UnRAR l'a redemandé sur son entrée standard, où il n'y avait plus rien
        11 | 12 => Err(Failure::WrongPassword),
        // 3 : somme de contrôle fausse. Archive abîmée, ou mauvais mot de passe sur un RAR d'ancien format :
        // on ne peut pas trancher, et redemander sans fin le mot de passe d'une archive abîmée n'aiderait personne
        3 => Err(Failure::DamagedOrWrong),
        code => Err(Failure::WinRar(code)),
    }
}

/// Ce que tar.exe a répondu dit-il que l'archive est protégée par un mot de passe ?
fn says_locked(msg: &str) -> bool {
    let low = msg.to_lowercase();
    low.contains("ncrypt") || low.contains("passphrase")
}

/// Un échec de tar.exe qui vient d'une protection qu'il ne sait pas ouvrir devient `Locked` (un texte traduit, plutôt
/// que sa phrase en anglais).
fn locked_by_tar(f: Failure) -> Failure {
    match f {
        Failure::Message(msg) if says_locked(&msg) => Failure::Locked,
        other => other,
    }
}

/// Vide un dossier d'extraction neuf (ce qu'une tentative manquée y a laissé), avant une autre tentative.
fn empty_dir(dest: &Path) -> io::Result<()> {
    for entry in std::fs::read_dir(dest)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() { std::fs::remove_dir_all(entry.path())? } else { std::fs::remove_file(entry.path())? }
    }
    Ok(())
}

fn extract_any(archive: &Path, dest: &Path, password: Option<&str>, room: Room, work: &Work) -> Result<(), Failure> {
    // d'abord, ce que l'archive dit qu'elle écrira : si ça ne tient pas, on ne commence pas
    let cap = Cap { announced: announced(archive, password, work), usable: room.usable(), work };
    if work.stopping() {
        return Err(Failure::Stopped);
    }
    work.total.store(cap.announced.unwrap_or(0), Ordering::Relaxed);
    work.done.store(0, Ordering::Relaxed);
    if let Some(need) = cap.announced
        && need > cap.usable
    {
        return Err(Failure::TooBig { need, free: room.free });
    }
    match kind(archive) {
        Kind::Zip => extract_zip(archive, dest, password, &cap),
        Kind::Rar => extract_rar(archive, dest, password, &cap),
        Kind::SevenZ => extract_7z(archive, dest, password, &cap),
        Kind::Other => match tar_extract(archive, dest, &cap).map_err(locked_by_tar) {
            // protégée, sans la signature d'un ZIP au début : un ZIP derrière d'autres données (une archive
            // auto-extractible renommée en .zip) s'ouvre comme un ZIP
            Err(Failure::Locked) if File::open(archive).is_ok_and(|f| ZipArchive::new(BufReader::new(f)).is_ok()) => {
                empty_dir(dest)?;
                extract_zip(archive, dest, password, &cap)
            }
            other => other,
        },
    }
}

/// Le dossier provisoire d'une extraction, dans le dossier où elle ira ; il disparaît avec cette valeur.
struct Draft(PathBuf);

/// Début du nom d'un dossier provisoire ; le numéro du programme qui l'a fait vient après.
const DRAFT: &str = ".plume-extract-";

impl Draft {
    fn new(dir: &Path) -> io::Result<Draft> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let at = dir.join(format!("{DRAFT}{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&at)?;
        Ok(Draft(at))
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        // (un fichier encore ouvert par un antivirus : quelques essais)
        for _ in 0..10 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Les dossiers provisoires de `dir` laissés par un Plume FEx qui n'est plus là (panne, courant coupé).
pub fn abandoned(dir: &Path) -> Vec<PathBuf> {
    let left = |name: &str| {
        let (pid, n) = name.strip_prefix(DRAFT)?.split_once('-')?;
        n.parse::<u32>().ok()?;
        (!super::running(pid.parse().ok()?)).then_some(())
    };
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries.filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && left(&e.file_name().to_string_lossy()).is_some()).map(|e| e.path()).collect()
}

/// Extrait `archive` dans un dossier neuf, `dest`, qui ne doit pas exister et n'apparaît qu'une fois complet.
pub fn extract_new(archive: &Path, dest: &Path, password: Option<&str>, work: &Work) -> Result<(), Failure> {
    extract_new_in(archive, dest, password, room_for(dest), work)
}

/// `extract_new` avec une place libre donnée (les essais en donnent une toute petite).
fn extract_new_in(archive: &Path, dest: &Path, password: Option<&str>, room: Room, work: &Work) -> Result<(), Failure> {
    let draft = drafted(archive, dest.parent().unwrap_or(dest), password, room, work)?;
    Ok(ops::move_new(&draft.0, dest)?)
}

/// Extrait `archive` dans un dossier provisoire de `dir`. Une archive venue d'Internet le dit à tout ce qui en sort,
/// avant que rien ne soit à sa place.
fn drafted(archive: &Path, dir: &Path, password: Option<&str>, room: Room, work: &Work) -> Result<Draft, Failure> {
    let draft = Draft::new(dir)?;
    extract_any(archive, &draft.0, password, room, work)?;
    if let Some(mark) = ops::internet_mark(archive) {
        ops::mark_with(&draft.0, &mark);
    }
    if work.stopping() { Err(Failure::Stopped) } else { Ok(draft) }
}

/// Un élément à mettre là où ce nom est déjà pris ? (deux vrais dossiers ne se gênent pas : leurs contenus se mêlent)
/// Un lien ou une jonction déjà là compte comme un nom pris : on n'y entre jamais (il mènerait hors du dossier choisi).
fn taken(from: &std::fs::DirEntry, target: &Path) -> io::Result<Taken> {
    Ok(match std::fs::symlink_metadata(target) {
        // rien de ce nom, pas même un lien cassé
        Err(_) => Taken::No,
        Ok(m) if m.is_dir() && from.file_type()?.is_dir() => Taken::Folders,
        Ok(m) => Taken::Yes { file: m.is_file() && from.file_type()?.is_file() },
    })
}

enum Taken {
    No,
    Folders,
    /// `file` : un vrai fichier des deux côtés, l'un peut remplacer l'autre.
    Yes {
        file: bool,
    },
}

/// Les chemins (depuis `to`) déjà pris de ce qui est dans `from` ; vrai pour un fichier qui en remplacerait un autre.
fn clashes(from: &Path, to: &Path, rel: &str, out: &mut Vec<(String, bool)>) -> io::Result<()> {
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        let (target, path) = (to.join(&name), format!("{rel}{}", name.to_string_lossy()));
        match taken(&entry, &target)? {
            Taken::No => {}
            Taken::Folders => clashes(&entry.path(), &target, &format!("{path}\\"), out)?,
            Taken::Yes { file } => out.push((path, file)),
        }
    }
    Ok(())
}

/// Range le contenu de `from` dans `to`, en suivant la réponse donnée pour les noms déjà pris. Un élément qui ne peut
/// pas être placé n'arrête pas les autres : la première erreur est rendue à la fin. Seuls les fichiers `asked`, sur
/// lesquels la question a porté, peuvent être remplacés (il a pu en arriver d'autres pendant qu'elle attendait).
fn merge(from: &Path, to: &Path, clash: Clash, asked: &[PathBuf]) -> Result<(), Failure> {
    let mut failed = Ok(());
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let (source, name) = (entry.path(), entry.file_name());
        let target = to.join(&name);
        let one = || -> Result<(), Failure> {
            match taken(&entry, &target)? {
                Taken::No => Ok(ops::move_new(&source, &target)?),
                Taken::Folders => merge(&source, &target, clash, asked),
                Taken::Yes { .. } if clash == Clash::Skip => Ok(()),
                Taken::Yes { file: true } if clash == Clash::Replace && asked.contains(&target) => Ok(std::fs::rename(&source, &target)?),
                Taken::Yes { .. } => {
                    let free = ops::free_beside(to, &name.to_string_lossy(), entry.file_type()?.is_dir());
                    Ok(ops::move_new(&source, &to.join(free))?)
                }
            }
        };
        if let Err(why) = one() {
            failed = failed.and(Err(match why {
                Failure::Message(m) if !m.contains(": ") => Failure::Message(format!("{}: {m}", name.to_string_lossy())),
                other => other,
            }));
        }
    }
    failed
}

/// Extrait `archive` directement dans le dossier `dir`. L'extraction se fait d'abord dans un dossier provisoire : si
/// elle échoue (mauvais mot de passe, archive abîmée), rien n'est ajouté. Des noms déjà pris : `ask` dit quoi en faire,
/// et rien n'est ajouté s'il renonce. Les fichiers remplacés passent par la Corbeille, là où il y en a une.
pub fn extract_here(archive: &Path, dir: &Path, password: Option<&str>, work: &Work, ask: impl FnOnce(Vec<String>) -> Option<Clash>) -> Result<(), Failure> {
    extract_here_in(archive, dir, password, room_for(dir), work, ask)
}

fn extract_here_in(
    archive: &Path,
    dir: &Path,
    password: Option<&str>,
    room: Room,
    work: &Work,
    ask: impl FnOnce(Vec<String>) -> Option<Clash>,
) -> Result<(), Failure> {
    let draft = drafted(archive, dir, password, room, work)?;
    let mut names = vec![];
    clashes(&draft.0, dir, "", &mut names)?;
    let (mut clash, mut old) = (Clash::KeepBoth, vec![]);
    if !names.is_empty() {
        clash = ask(names.iter().map(|(n, _)| n.clone()).collect()).ok_or(Failure::Stopped)?;
        if clash == Clash::Replace {
            old = names.iter().filter(|(_, file)| *file).map(|(n, _)| dir.join(n)).collect();
            super::undo::quietly_to_bin(&old);
        }
    }
    merge(&draft.0, dir, clash, &old)
}

// ───────────────────────── compresser ─────────────────────────

/// Octets d'un fichier, ou de tout ce que contient un dossier.
pub fn size_of(p: &Path) -> u64 {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => std::fs::read_dir(p).map(|r| r.flatten().map(|e| size_of(&e.path())).sum()).unwrap_or(0),
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

/// Fait une archive sous un nom provisoire, et ne lui donne le sien (libre) qu'une fois complète.
fn made(out: &Path, dir: &Path, names: &[String], work: &Work, make: impl FnOnce(&Path) -> Result<(), Failure>) -> Result<(), Failure> {
    work.total.store(names.iter().map(|n| size_of(&dir.join(n))).sum(), Ordering::Relaxed);
    let draft = ops::part_name(out);
    let r = make(&draft).and_then(|_| if work.stopping() { Err(Failure::Stopped) } else { Ok(ops::move_new(&draft, out)?) });
    if r.is_err() {
        let _ = std::fs::remove_file(&draft);
    }
    r.map_err(|e| if work.stopping() { Failure::Stopped } else { e })
}

/// Compresse les éléments `names` du dossier `dir` dans le ZIP `out`, sans mot de passe.
pub fn compress(out: &Path, dir: &Path, names: &[String], work: &Work) -> Result<(), Failure> {
    made(out, dir, names, work, |draft| zip_make(draft, dir, names, None, work))
}

/// Une erreur sur un fichier : elle dit lequel.
fn about(path: &Path, e: io::Error) -> Failure {
    match Failure::from(e) {
        Failure::Message(m) => Failure::Message(format!("{}: {m}", path.display())),
        other => other,
    }
}

fn zip_error(e: ZipError) -> Failure {
    match e {
        ZipError::Io(e) => e.into(),
        e => Failure::Message(e.to_string()),
    }
}

/// Les éléments d'un dossier, dans l'ordre de leurs noms.
fn children(path: &Path) -> Result<Vec<std::fs::DirEntry>, Failure> {
    let mut v: Vec<_> = std::fs::read_dir(path).and_then(Iterator::collect).map_err(|e: io::Error| about(path, e))?;
    v.sort_by_key(|c: &std::fs::DirEntry| c.file_name());
    Ok(v)
}

/// Un lien (ou une jonction) qui mène à un dossier : il devient un dossier vide, on ne le suit pas (il pourrait mener
/// n'importe où, voire tourner en rond).
fn folder_link(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_type().is_symlink() && meta.file_attributes() & 0x10 != 0
}

/// Ajoute un fichier ou un dossier (avec tout ce qu'il contient) à un ZIP. `rel` : son chemin dans l'archive.
fn zip_add(zip: &mut ZipWriter<BufWriter<File>>, path: &Path, rel: &str, password: Option<&str>, work: &Work) -> Result<(), Failure> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| about(path, e))?;
    let mut options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    if let Some(t) = meta.modified().ok().and_then(zip_time) {
        options = options.last_modified_time(t);
    }
    let link = folder_link(&meta);
    if meta.is_dir() || link {
        zip.add_directory(format!("{rel}/"), options).map_err(zip_error)?;
        for child in if link { vec![] } else { children(path)? } {
            zip_add(zip, &child.path(), &format!("{rel}/{}", child.file_name().to_string_lossy()), password, work)?;
        }
        return Ok(());
    }
    let file = File::open(path).map_err(|e| about(path, e))?;
    let options = options.large_file(file.metadata().map_or(meta.len(), |m| m.len()) >= u32::MAX as u64);
    match password {
        Some(p) => zip.start_file(rel, options.with_aes_encryption(AesMode::Aes256, p)),
        None => zip.start_file(rel, options),
    }
    .map_err(zip_error)?;
    io::copy(&mut Counted { inner: file, work }, zip).map_err(|e| about(path, e))?;
    Ok(())
}

fn zip_make(out: &Path, dir: &Path, names: &[String], password: Option<&str>, work: &Work) -> Result<(), Failure> {
    let mut zip = ZipWriter::new(BufWriter::with_capacity(1 << 18, File::create_new(out)?));
    for n in names {
        zip_add(&mut zip, &dir.join(n), n, password, work)?;
    }
    Ok(zip.finish().map_err(zip_error)?.flush()?)
}

fn seven_error(e: sevenz_rust2::Error) -> Failure {
    match e {
        sevenz_rust2::Error::Io(e, _) => e.into(),
        e => Failure::Message(e.to_string()),
    }
}

/// Ajoute un fichier ou un dossier (avec tout ce qu'il contient) à un 7z chiffré. `rel` : son chemin dans l'archive.
fn seven_add<W: Write + io::Seek>(sz: &mut sevenz_rust2::ArchiveWriter<W>, path: &Path, rel: &str, work: &Work) -> Result<(), Failure> {
    use sevenz_rust2::ArchiveEntry;
    let meta = std::fs::symlink_metadata(path).map_err(|e| about(path, e))?;
    let link = folder_link(&meta);
    if meta.is_dir() || link {
        sz.push_archive_entry::<File>(ArchiveEntry::from_path(path, rel.to_string()), None).map_err(seven_error)?;
        for child in if link { vec![] } else { children(path)? } {
            seven_add(sz, &child.path(), &format!("{rel}/{}", child.file_name().to_string_lossy()), work)?;
        }
        return Ok(());
    }
    let file = Counted { inner: BufReader::new(File::open(path).map_err(|e| about(path, e))?), work };
    sz.push_archive_entry(ArchiveEntry::from_path(path, rel.to_string()), Some(file)).map_err(seven_error)?;
    Ok(())
}

/// 7z chiffré en AES-256, compressé en LZMA2 ; les noms des fichiers sont chiffrés aussi.
fn seven_locked(out: &Path, dir: &Path, names: &[String], password: &str, work: &Work) -> Result<(), Failure> {
    use sevenz_rust2::{ArchiveWriter, EncoderMethod, Password, encoder_options::AesEncoderOptions};
    let mut sz = ArchiveWriter::new(BufWriter::new(File::create_new(out)?)).map_err(seven_error)?;
    sz.set_content_methods(vec![AesEncoderOptions::new(Password::from(password)).into(), EncoderMethod::LZMA2.into()]);
    sz.set_encrypt_header(true);
    for n in names {
        seven_add(&mut sz, &dir.join(n), n, work)?;
    }
    Ok(sz.finish()?.flush()?)
}

fn rar_locked(out: &Path, dir: &Path, names: &[String], password: &str, work: &Work) -> Result<(), Failure> {
    let Some((rar, _)) = winrar() else { return Err(Failure::NeedWinRar) };
    // (Rar.exe ne dit pas où il en est)
    work.total.store(0, Ordering::Relaxed);
    let mut cmd = Command::new(rar);
    // a : ajouter (un dossier vient avec tout son contenu) ; -hp : contenu et noms de fichiers chiffrés.
    // Pas de -r : il ferait aussi chercher chaque nom de fichier dans tous les sous-dossiers.
    cmd.current_dir(dir).args(["a", "-idq", "-y"]);
    cmd.arg(if password.is_ascii() { "-hp".to_string() } else { format!("-hp{password}") });
    cmd.arg("--").arg(out);
    for n in names {
        if n.starts_with('@') {
            cmd.arg(format!(".\\{n}"))
        } else {
            cmd.arg(n)
        };
    }
    match run(&mut cmd, if password.is_ascii() { Input::Text(password) } else { Input::Nothing }, false, work, || Ok(()))?.code {
        0 => Ok(()),
        code => Err(Failure::RarCreate(code)),
    }
}

/// Compresse les éléments `names` du dossier `dir` dans `out`, protégé par `password`.
pub fn compress_locked(out: &Path, dir: &Path, names: &[String], password: &str, format: Format, work: &Work) -> Result<(), Failure> {
    made(out, dir, names, work, |draft| match format {
        Format::Zip => zip_make(draft, dir, names, Some(password), work),
        Format::SevenZ => seven_locked(draft, dir, names, password, work),
        Format::Rar => rar_locked(draft, dir, names, password, work),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fex-archive-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Dossier").join("Vide")).unwrap();
        std::fs::write(dir.join("Dossier").join("été.txt"), b"bonjour").unwrap();
        std::fs::write(dir.join("-odd name.txt"), b"x").unwrap();
        dir
    }

    /// "Skip", to the question on the names already taken.
    fn skip(_: Vec<String>) -> Option<Clash> {
        Some(Clash::Skip)
    }

    /// A tool run to its end: its code and what it said.
    fn tool(cmd: &mut Command) -> (i32, String) {
        let said = run(cmd, Input::Nothing, false, &Work::default(), || Ok(())).unwrap();
        (said.code, said.err)
    }

    /// An archive of another kind than ZIP (plain 7z, .tar.gz), by Windows' own tar.exe.
    fn tar_make(out: &Path, dir: &Path, names: &[String]) {
        let mut cmd = Command::new(tar().unwrap());
        cmd.arg("-a").arg("-cf").arg(out).arg("-C").arg(dir).arg("--").args(names);
        let (code, err) = tool(&mut cmd);
        assert_eq!(code, 0, "{err}");
    }

    fn list(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    /// A ZIP holding one file of `size` zeros (a few KB once compressed), with or without a password.
    fn zeros_zip(dir: &Path, name: &str, size: usize, password: Option<&str>) -> PathBuf {
        let out = dir.join(name);
        let mut zip = ZipWriter::new(BufWriter::new(File::create(&out).unwrap()));
        let mut options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        if let Some(pw) = password {
            options = options.with_aes_encryption(AesMode::Aes256, pw);
        }
        zip.start_file("zeros.bin", options).unwrap();
        zip.write_all(&vec![0u8; size]).unwrap();
        zip.finish().unwrap().flush().unwrap();
        out
    }

    /// Makes a ZIP lie: every entry says it expands to `size` bytes (local header and central directory).
    fn lie_about_size(zip: &Path, size: u32) {
        let mut raw = std::fs::read(zip).unwrap();
        let mut i = 0;
        while i + 30 <= raw.len() {
            let at = match &raw[i..i + 4] {
                [b'P', b'K', 3, 4] => Some(i + 22),
                [b'P', b'K', 1, 2] => Some(i + 24),
                _ => None,
            };
            if let Some(at) = at {
                raw[at..at + 4].copy_from_slice(&size.to_le_bytes());
            }
            i += 1;
        }
        std::fs::write(zip, raw).unwrap();
    }

    /// F7: an archive that expands to more than it says is stopped, and leaves nothing behind (plain ZIP through
    /// tar.exe, and the AES ZIP that this code copies itself).
    #[test]
    fn an_archive_that_lies_about_its_size_is_stopped() {
        let dir = scratch("lies");
        let plain = zeros_zip(&dir, "plain.zip", 8 << 20, None);
        lie_about_size(&plain, 1000);
        let r = extract_new(&plain, &dir.join("out-plain"), None, &Work::default());
        assert!(r.is_err(), "the plain ZIP was extracted in full: {r:?}");
        assert!(!dir.join("out-plain").exists());
        let locked = zeros_zip(&dir, "locked.zip", 8 << 20, Some("pw"));
        lie_about_size(&locked, 1000);
        let r = extract_new(&locked, &dir.join("out-locked"), Some("pw"), &Work::default());
        assert!(r.is_err(), "the AES ZIP was extracted in full: {r:?}");
        assert!(!dir.join("out-locked").exists());
        let here = dir.join("here");
        std::fs::create_dir(&here).unwrap();
        assert!(extract_here(&locked, &here, Some("pw"), &Work::default(), skip).is_err());
        assert!(list(&here).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A protected 7z asks as much work of its password as 7-Zip's own (2^19 rounds, written next to the method's number).
    #[test]
    fn a_locked_7z_is_as_strong_as_7_zips() {
        let dir = scratch("strong");
        let file = dir.join("a.7z");
        compress_locked(&file, &dir, &["Dossier".to_string()], "pw", Format::SevenZ, &Work::default()).unwrap();
        let raw = std::fs::read(&file).unwrap();
        let aes = raw.windows(4).rposition(|w| w == [0x06, 0xF1, 0x07, 0x01]).unwrap();
        assert!(raw[aes + 5] & 0x3F >= 19, "{}", raw[aes + 5] & 0x3F);
        extract_new(&file, &dir.join("out"), Some("pw"), &Work::default()).unwrap();
        assert_eq!(std::fs::read(dir.join("out").join("Dossier").join("été.txt")).unwrap(), "bonjour".as_bytes());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The old ZIP protection lets one wrong password in 256 through to the content: it is still told as wrong.
    #[test]
    fn a_wrong_password_of_an_old_zip_is_told_as_wrong() {
        use zip::unstable::write::FileOptionsExt;
        let dir = scratch("old-lock");
        let file = dir.join("old.zip");
        let mut zip = ZipWriter::new(BufWriter::new(File::create(&file).unwrap()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file("a.txt", options.with_deprecated_encryption(b"pw").unwrap()).unwrap();
        zip.write_all("one line, then another\n".repeat(9).as_bytes()).unwrap();
        zip.finish().unwrap().flush().unwrap();
        extract_new(&file, &dir.join("good"), Some("pw"), &Work::default()).unwrap();
        let mut told = std::collections::BTreeMap::new();
        for i in 0..2000 {
            let r = extract_new(&file, &dir.join("out"), Some(&format!("no{i}")), &Work::default());
            *told.entry(format!("{r:?}")).or_insert(0) += 1;
        }
        assert_eq!(told.keys().collect::<Vec<_>>(), ["Err(WrongPassword)"], "{told:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A protected entry that says it is longer than the file: its data ends before the code that proves nobody changed
    /// it, so it is refused, not given unproven.
    #[test]
    fn a_locked_entry_cut_before_its_proof_is_refused() {
        let dir = scratch("unproven");
        for method in [CompressionMethod::Deflated, CompressionMethod::Stored] {
            let file = dir.join("cut.zip");
            let mut zip = ZipWriter::new(BufWriter::new(File::create(&file).unwrap()));
            let options = SimpleFileOptions::default().compression_method(method).with_aes_encryption(AesMode::Aes256, "pw");
            zip.start_file("sum.txt", options).unwrap();
            zip.write_all(b"pay 100").unwrap();
            zip.finish().unwrap().flush().unwrap();
            extract_new(&file, &dir.join("good"), Some("pw"), &Work::default()).unwrap();
            assert_eq!(std::fs::read(dir.join("good").join("sum.txt")).unwrap(), b"pay 100");
            std::fs::remove_dir_all(dir.join("good")).unwrap();
            // (the packed size, in the entry's own header and in the table of contents)
            let mut raw = std::fs::read(&file).unwrap();
            let table = raw.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
            for at in [18, table + 20] {
                raw[at..at + 4].copy_from_slice(&5000u32.to_le_bytes());
            }
            std::fs::write(&file, raw).unwrap();
            let r = extract_new(&file, &dir.join("out"), Some("pw"), &Work::default());
            assert!(r.is_err(), "{method:?}: given without its proof");
            assert!(!dir.join("out").exists(), "{method:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F7: what an archive announces is compared with a (tiny, given) free space before anything is written; the
    /// same archive goes through when there is room. Every path: ZIP (tar.exe), AES ZIP, AES 7z, .tar.gz (listing).
    #[test]
    fn an_archive_bigger_than_the_free_space_is_refused() {
        let dir = scratch("quota");
        let tiny = Room { free: 4 << 20 };
        let roomy = Room { free: 1 << 30 };
        let size: u64 = 8 << 20;
        std::fs::create_dir(dir.join("src")).unwrap();
        std::fs::write(dir.join("src").join("zeros.bin"), vec![0u8; size as usize]).unwrap();
        let names = ["zeros.bin".to_string()];
        let plain = zeros_zip(&dir, "plain.zip", size as usize, None);
        let locked = zeros_zip(&dir, "locked.zip", size as usize, Some("pw"));
        let seven = dir.join("locked.7z");
        compress_locked(&seven, &dir.join("src"), &names, "pw", Format::SevenZ, &Work::default()).unwrap();
        let tgz = dir.join("zeros.tar.gz");
        tar_make(&tgz, &dir.join("src"), &names);
        for (archive, pw) in [(&plain, None), (&locked, Some("pw")), (&seven, Some("pw")), (&tgz, None)] {
            assert!(std::fs::metadata(archive).unwrap().len() < 1 << 20, "{archive:?} is small");
            let out = dir.join("out");
            assert_eq!(extract_new_in(archive, &out, pw, tiny, &Work::default()), Err(Failure::TooBig { need: size, free: tiny.free }), "{archive:?}");
            assert!(!out.exists(), "{archive:?}: nothing left behind");
            let here = dir.join("here");
            std::fs::create_dir(&here).unwrap();
            assert!(matches!(extract_here_in(archive, &here, pw, tiny, &Work::default(), skip), Err(Failure::TooBig { .. })), "{archive:?}");
            assert!(list(&here).is_empty(), "{archive:?}: nothing added in place");
            std::fs::remove_dir(&here).unwrap();
            // with room, it extracts as before
            extract_new_in(archive, &out, pw, roomy, &Work::default()).unwrap();
            assert_eq!(std::fs::metadata(out.join("zeros.bin")).unwrap().len(), size, "{archive:?}");
            std::fs::remove_dir_all(&out).unwrap();
        }
        // an archive that lies about its size and would fit: stopped once it writes more than it said
        lie_about_size(&locked, 1000);
        assert_eq!(extract_new_in(&locked, &dir.join("out"), Some("pw"), roomy, &Work::default()), Err(Failure::Grew));
        assert!(!dir.join("out").exists());
        // the free space is the bound when the archive's own size is not known (the lie is past the free space)
        let work = Work::default();
        let cap = Cap { announced: None, usable: 1 << 20, work: &work };
        assert_eq!(cap.over(2 << 20), Failure::DiskFull);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Un fichier en cours d'écriture compte pour ce qu'il a déjà, pas pour ce que la liste du dossier en dit.
    #[test]
    fn a_file_being_written_counts() {
        let dir = scratch("growing");
        std::fs::create_dir(dir.join("in")).unwrap();
        std::fs::write(dir.join("first.bin"), [1u8; 1000]).unwrap();
        let before = dir_size(&dir);
        std::thread::sleep(Duration::from_millis(30));
        let mut f = File::create(dir.join("in").join("big.bin")).unwrap();
        for k in 1..4u64 {
            f.write_all(&[2u8; 50_000]).unwrap();
            assert_eq!(dir_size(&dir), before + k * 50_000);
        }
        drop(f);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn tar_listing_sizes() {
        let text = "-rw-rw-rw-  0 0      0          12 Dec 07 10:00 a.txt\n\
                    drwxr-xr-x  0 Some User  staff  0 Jan 01  2020 dir/\n\
                    -rw-r--r--  0 0      0     1048576 May 31 23:59 dir/Dec 07 file.bin\n";
        assert_eq!(listing_total(text), Some(12 + 1048576));
        assert_eq!(listing_total("garbage line\n"), None);
        assert_eq!(listing_total(""), Some(0));
    }

    #[test]
    fn names() {
        for a in ["a.zip", "B.RAR", "x.7z", "backup.tar.gz", "disk.iso", "lib.tgz"] {
            assert!(is_archive(a), "{a}");
        }
        for a in ["a.txt", "zip", ".zip", "photo.png", "archive.zip.part"] {
            assert!(!is_archive(a), "{a}");
        }
        assert_eq!(stem("Photos 2026.zip"), "Photos 2026");
        assert_eq!(stem("backup.TAR.GZ"), "backup");
        assert_eq!(stem("v1.2.7z"), "v1.2");
        assert_eq!(stem("noext"), "noext");
    }

    #[test]
    fn compress_then_extract() {
        let dir = scratch("plain");
        let names = ["Dossier".to_string(), "-odd name.txt".to_string()];
        for ext in ["zip", "7z", "tar.gz"] {
            let archive = dir.join(format!("out.{ext}"));
            if ext == "zip" {
                compress(&archive, &dir, &names, &Work::default()).unwrap()
            } else {
                tar_make(&archive, &dir, &names)
            }
            let dest = dir.join(format!("extracted-{ext}"));
            extract_new(&archive, &dest, None, &Work::default()).unwrap();
            assert_eq!(std::fs::read(dest.join("Dossier").join("été.txt")).unwrap(), b"bonjour", "{ext}");
            assert!(dest.join("-odd name.txt").is_file(), "{ext}");
        }
        // un fichier qui n'est pas une archive : une erreur lisible, et pas de dossier laissé derrière
        std::fs::write(dir.join("fake.zip"), b"not a zip at all").unwrap();
        assert!(matches!(extract_new(&dir.join("fake.zip"), &dir.join("nope"), None, &Work::default()), Err(Failure::Message(_))));
        assert!(!dir.join("nope").exists());
        // extraire sur place sans écraser : le fichier déjà là garde son contenu, le reste arrive
        let here = dir.join("here");
        std::fs::create_dir_all(here.join("Dossier")).unwrap();
        std::fs::write(here.join("-odd name.txt"), b"mine").unwrap();
        std::fs::write(here.join("Dossier").join("autre.txt"), b"keep").unwrap();
        extract_here(&dir.join("out.zip"), &here, None, &Work::default(), skip).unwrap();
        assert_eq!(std::fs::read(here.join("-odd name.txt")).unwrap(), b"mine");
        assert_eq!(std::fs::read(here.join("Dossier").join("été.txt")).unwrap(), b"bonjour");
        assert_eq!(list(&here), ["-odd name.txt", "Dossier"]);
        assert_eq!(list(&here.join("Dossier")), ["Vide", "autre.txt", "été.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn zip_with_a_password() {
        let dir = scratch("locked");
        let names = ["Dossier".to_string(), "-odd name.txt".to_string()];
        let archive = dir.join("secret.zip");
        compress_locked(&archive, &dir, &names, "s3cret é", Format::Zip, &Work::default()).unwrap();
        // le contenu n'est pas lisible dans le fichier
        let raw = std::fs::read(&archive).unwrap();
        assert!(!raw.windows(7).any(|w| w == b"bonjour"));
        // sans mot de passe, avec le mauvais, avec le bon
        assert_eq!(extract_new(&archive, &dir.join("a"), None, &Work::default()), Err(Failure::NeedPassword));
        assert_eq!(extract_new(&archive, &dir.join("a"), Some("nope"), &Work::default()), Err(Failure::WrongPassword));
        assert!(!dir.join("a").exists());
        extract_new(&archive, &dir.join("a"), Some("s3cret é"), &Work::default()).unwrap();
        assert_eq!(std::fs::read(dir.join("a").join("Dossier").join("été.txt")).unwrap(), b"bonjour");
        assert!(dir.join("a").join("Dossier").join("Vide").is_dir());
        assert_eq!(list(&dir.join("a")), ["-odd name.txt", "Dossier"]);
        // la date du fichier est conservée (à deux secondes près, précision du format ZIP)
        let (was, now) = (
            std::fs::metadata(dir.join("Dossier").join("été.txt")).unwrap().modified().unwrap(),
            std::fs::metadata(dir.join("a").join("Dossier").join("été.txt")).unwrap().modified().unwrap(),
        );
        let gap = was.duration_since(now).or_else(|_| now.duration_since(was)).unwrap();
        assert!(gap < Duration::from_secs(3), "{gap:?}");
        // un mauvais mot de passe sur place n'ajoute rien au dossier
        let here = dir.join("here");
        std::fs::create_dir(&here).unwrap();
        assert_eq!(extract_here(&archive, &here, Some("wrong"), &Work::default(), skip), Err(Failure::WrongPassword));
        assert!(list(&here).is_empty());
        extract_here(&archive, &here, Some("s3cret é"), &Work::default(), skip).unwrap();
        assert_eq!(list(&here), ["-odd name.txt", "Dossier"]);
        // Windows (bsdtar) ouvre aussi ce ZIP avec le mot de passe : il est au format standard
        let (code, _) = tool(Command::new(tar().unwrap()).arg("-tf").arg(&archive));
        assert_eq!(code, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn seven_z_with_a_password() {
        let dir = scratch("7z");
        let names = ["Dossier".to_string(), "-odd name.txt".to_string()];
        let archive = dir.join("secret.7z");
        compress_locked(&archive, &dir, &names, "s3cret é", Format::SevenZ, &Work::default()).unwrap();
        // ni le contenu ni les noms ne sont lisibles
        let raw = std::fs::read(&archive).unwrap();
        assert!(!raw.windows(7).any(|w| w == b"bonjour"));
        let utf16: Vec<u8> = "Dossier".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(!raw.windows(utf16.len()).any(|w| w == utf16.as_slice()));
        // sans mot de passe, avec le mauvais, avec le bon
        assert_eq!(extract_new(&archive, &dir.join("a"), None, &Work::default()), Err(Failure::NeedPassword));
        assert_eq!(extract_new(&archive, &dir.join("a"), Some("nope"), &Work::default()), Err(Failure::WrongPassword));
        assert!(!dir.join("a").exists());
        extract_new(&archive, &dir.join("a"), Some("s3cret é"), &Work::default()).unwrap();
        assert_eq!(std::fs::read(dir.join("a").join("Dossier").join("été.txt")).unwrap(), b"bonjour");
        assert!(dir.join("a").join("Dossier").join("Vide").is_dir());
        assert_eq!(list(&dir.join("a")), ["-odd name.txt", "Dossier"]);
        // un mauvais mot de passe sur place n'ajoute rien au dossier
        let here = dir.join("here");
        std::fs::create_dir(&here).unwrap();
        assert_eq!(extract_here(&archive, &here, Some("wrong"), &Work::default(), skip), Err(Failure::WrongPassword));
        assert!(list(&here).is_empty());
        extract_here(&archive, &here, Some("s3cret é"), &Work::default(), skip).unwrap();
        assert_eq!(list(&here), ["-odd name.txt", "Dossier"]);
        // un 7z sans mot de passe (fait par Windows) s'extrait toujours sans rien demander
        let plain = dir.join("plain.7z");
        tar_make(&plain, &dir, &names);
        extract_new(&plain, &dir.join("b"), None, &Work::default()).unwrap();
        assert_eq!(std::fs::read(dir.join("b").join("Dossier").join("été.txt")).unwrap(), b"bonjour");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Un 7z dont seul le contenu est chiffré (les noms restent lisibles), comme en fait 7-Zip sans « -mhe ».
    #[test]
    fn seven_z_with_visible_names() {
        use sevenz_rust2::{ArchiveWriter, EncoderMethod, Password, encoder_options::AesEncoderOptions};
        let dir = scratch("7z-names");
        let archive = dir.join("names.7z");
        let mut sz = ArchiveWriter::new(BufWriter::new(File::create(&archive).unwrap())).unwrap();
        sz.set_content_methods(vec![AesEncoderOptions::new(Password::from("pw")).into(), EncoderMethod::LZMA2.into()]);
        sz.set_encrypt_header(false);
        seven_add(&mut sz, &dir.join("Dossier"), "Dossier", &Work::default()).unwrap();
        sz.finish().unwrap().flush().unwrap();
        assert_eq!(extract_new(&archive, &dir.join("a"), None, &Work::default()), Err(Failure::NeedPassword));
        assert_eq!(extract_new(&archive, &dir.join("a"), Some("nope"), &Work::default()), Err(Failure::WrongPassword));
        extract_new(&archive, &dir.join("a"), Some("pw"), &Work::default()).unwrap();
        assert_eq!(std::fs::read(dir.join("a").join("Dossier").join("été.txt")).unwrap(), b"bonjour");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A ZIP of `Dossier\plain.txt` written by Windows' own tar.exe (bsdtar), protected with `encryption`
    /// (`zipcrypt`: the old ZIP protection, `aes256`) and compressed with `method` (deflate, bzip2, lzma, xz, zstd).
    fn bsdtar_zip(dir: &Path, name: &str, encryption: &str, method: &str) -> PathBuf {
        let out = dir.join(name);
        let mut cmd = Command::new(tar().unwrap());
        cmd.args(["--format", "zip", "--options"]).arg(format!("zip:encryption={encryption},zip:compression={method}"));
        cmd.args(["--passphrase", "pw", "-cf"]).arg(&out).arg("-C").arg(dir.join("Dossier")).arg("plain.txt");
        let (code, err) = tool(&mut cmd);
        assert_eq!(code, 0, "{err}");
        out
    }

    /// Night item 3: what a password-protected archive gets, kind by kind. A ZIP (old protection or AES, as other
    /// programs write it) asks for its password and opens with it; a protected ZIP whose compression this program
    /// cannot unpack says so at once (no password asked for nothing); a protected ZIP behind other data (a
    /// self-extracting archive renamed .zip) is still a ZIP. And what tar.exe says of the protected archives it
    /// cannot open (RAR without WinRAR, a 7z it does not know) is recognised word for word.
    #[test]
    fn every_kind_of_locked_archive_gets_the_right_answer() {
        let dir = scratch("kinds");
        std::fs::write(dir.join("Dossier").join("plain.txt"), b"bonjour").unwrap();
        let out = dir.join("o");
        for enc in ["zipcrypt", "aes256"] {
            let z = bsdtar_zip(&dir, &format!("{enc}.zip"), enc, "deflate");
            assert_eq!(extract_new(&z, &out, None, &Work::default()), Err(Failure::NeedPassword), "{enc}");
            assert_eq!(extract_new(&z, &out, Some("nope"), &Work::default()), Err(Failure::WrongPassword), "{enc}");
            extract_new(&z, &out, Some("pw"), &Work::default()).unwrap();
            assert_eq!(std::fs::read(out.join("plain.txt")).unwrap(), b"bonjour", "{enc}");
            std::fs::remove_dir_all(&out).unwrap();
        }
        for method in ["bzip2", "lzma", "xz", "zstd"] {
            let z = bsdtar_zip(&dir, &format!("aes-{method}.zip"), "aes256", method);
            assert_eq!(extract_new(&z, &out, None, &Work::default()), Err(Failure::LockedMethod), "{method}");
            assert_eq!(extract_new(&z, &out, Some("pw"), &Work::default()), Err(Failure::LockedMethod), "{method}");
            assert!(!out.exists(), "{method}: nothing left behind");
        }
        let z = bsdtar_zip(&dir, "inner.zip", "aes256", "deflate");
        let mut raw = b"MZ".to_vec();
        raw.extend(std::iter::repeat_n(0x90u8, 4000));
        raw.extend(std::fs::read(&z).unwrap());
        let sfx = dir.join("sfx.zip");
        std::fs::write(&sfx, raw).unwrap();
        assert_eq!(extract_new(&sfx, &out, None, &Work::default()), Err(Failure::NeedPassword));
        extract_new(&sfx, &out, Some("pw"), &Work::default()).unwrap();
        assert_eq!(std::fs::read(out.join("plain.txt")).unwrap(), b"bonjour");
        std::fs::remove_dir_all(&out).unwrap();
        // a protected ZIP that this library cannot read (its table of contents is cut off): tar.exe says it is
        // protected, and that becomes the (translated) answer, not tar.exe's own English sentence
        let raw = std::fs::read(&z).unwrap();
        let cut = raw.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        let broken = dir.join("broken.zip");
        std::fs::write(&broken, &raw[..cut]).unwrap();
        assert_eq!(extract_new(&broken, &out, None, &Work::default()), Err(Failure::Locked));
        assert!(!out.exists());
        // a protected 7z behind a self-extractor (names hidden): not a ZIP, a kind that cannot be opened here
        let seven = dir.join("locked.7z");
        compress_locked(&seven, &dir.join("Dossier"), &["plain.txt".to_string()], "pw", Format::SevenZ, &Work::default()).unwrap();
        let mut raw = b"MZ".to_vec();
        raw.resize(0x30000, 0);
        raw.extend(std::fs::read(&seven).unwrap());
        let sfx7 = dir.join("sfx7.7z");
        std::fs::write(&sfx7, raw).unwrap();
        assert_eq!(extract_new(&sfx7, &out, None, &Work::default()), Err(Failure::Locked));
        assert!(!out.exists());
        // the 7z library's errors, once the password is given
        assert_eq!(seven_failure(sevenz_rust2::Error::UnsupportedCompressionMethod("ZSTD".into())), Failure::LockedMethod);
        assert_eq!(seven_failure(sevenz_rust2::Error::ChecksumVerificationFailed), Failure::WrongPassword);
        for said in [
            "src/a.txt: Reading encrypted data is not currently supported: Illegal byte sequence",
            "Encryption is not supported",
            "Couldn't read passphrase: No such file or directory",
            "Passphrase required for this entry",
            "The archive header is encrypted, but currently not supported",
        ] {
            assert!(says_locked(said), "{said}");
        }
        for said in ["Unrecognized archive format", "Truncated input file (needed 512 bytes, only 0 available)", "Damaged tar archive"] {
            assert!(!says_locked(said), "{said}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// "Extract here" never writes through a junction (or a link) already in the folder: the files would land in
    /// the folder it leads to, outside the one chosen.
    #[test]
    fn extract_here_never_goes_through_a_junction() {
        let dir = scratch("junction");
        let archive = dir.join("a.zip");
        compress(&archive, &dir, &["Dossier".to_string()], &Work::default()).unwrap();
        let (here, elsewhere) = (dir.join("here"), dir.join("elsewhere"));
        std::fs::create_dir(&here).unwrap();
        std::fs::create_dir(&elsewhere).unwrap();
        // mklink /J needs no administrator rights
        let made = Command::new("cmd").arg("/c").arg("mklink").arg("/J").arg(here.join("Dossier")).arg(&elsewhere).output().unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stdout));
        extract_here(&archive, &here, None, &Work::default(), skip).unwrap();
        assert!(list(&elsewhere).is_empty(), "written through the junction: {:?}", list(&elsewhere));
        assert_eq!(list(&here), ["Dossier"]);
        std::fs::remove_dir(here.join("Dossier")).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// One entry of a tar archive (ustar), written by hand so that it can hold what no honest tool writes.
    fn tar_entry(out: &mut Vec<u8>, name: &str, kind: u8, link: &str, data: &[u8]) {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[100..107].copy_from_slice(b"0000644");
        h[108..115].copy_from_slice(b"0000000");
        h[116..123].copy_from_slice(b"0000000");
        h[124..135].copy_from_slice(format!("{:011o}", data.len()).as_bytes());
        h[136..147].copy_from_slice(b"14720000000");
        h[156] = kind;
        h[157..157 + link.len()].copy_from_slice(link.as_bytes());
        h[257..263].copy_from_slice(b"ustar\0");
        h[263..265].copy_from_slice(b"00");
        h[148..156].copy_from_slice(b"        ");
        let sum: u32 = h.iter().map(|&b| b as u32).sum();
        h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        out.extend_from_slice(&h);
        out.extend_from_slice(data);
        out.resize(out.len().div_ceil(512) * 512, 0);
    }

    /// Archives made to write outside the folder they are extracted to: `..`, absolute paths, a hard link to a file
    /// outside then that name written again, a link to a folder outside then a file through it; as a tar (tar.exe)
    /// and as ZIP files (tar.exe, and this program's own reader for a protected one). Nothing lands outside, nothing
    /// outside changes, whether extracted to a new folder or "here".
    #[test]
    fn nothing_escapes_the_folder_it_is_extracted_to() {
        let dir = scratch("escape");
        let victim = dir.join("victim.txt");
        std::fs::write(&victim, b"precious").unwrap();
        let outside = dir.join("outside");
        std::fs::create_dir(&outside).unwrap();
        let abs = |p: &Path| p.display().to_string().replace('\\', "/");
        let mut t = Vec::new();
        tar_entry(&mut t, "../escape1.txt", b'0', "", b"x");
        tar_entry(&mut t, "../../escape2.txt", b'0', "", b"x");
        tar_entry(&mut t, &abs(&dir.join("escape3.txt")), b'0', "", b"x");
        tar_entry(&mut t, "hard.txt", b'1', &abs(&victim), b"");
        tar_entry(&mut t, "hard.txt", b'0', "", b"pwned");
        tar_entry(&mut t, "hard2.txt", b'1', "../victim.txt", b"");
        tar_entry(&mut t, "hard2.txt", b'0', "", b"pwned");
        tar_entry(&mut t, "link", b'2', &abs(&outside), b"");
        tar_entry(&mut t, "link/through.txt", b'0', "", b"x");
        tar_entry(&mut t, "fine.txt", b'0', "", b"ok");
        t.extend_from_slice(&[0u8; 1024]);
        let tar_file = dir.join("evil.tar");
        std::fs::write(&tar_file, &t).unwrap();
        let zip_file = |name: &str, pw: Option<&str>| {
            let out = dir.join(name);
            let mut zip = ZipWriter::new(BufWriter::new(File::create(&out).unwrap()));
            for entry in ["../escape1.txt", "../../escape2.txt", "fine.txt"] {
                let mut o = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
                if let Some(pw) = pw {
                    o = o.with_aes_encryption(AesMode::Aes256, pw);
                }
                zip.start_file(entry, o).unwrap();
                zip.write_all(b"x").unwrap();
            }
            zip.finish().unwrap().flush().unwrap();
            out
        };
        let plain = zip_file("evil.zip", None);
        let locked = zip_file("evil-locked.zip", Some("pw"));
        let untouched = |what: &str| {
            for name in ["escape1.txt", "escape2.txt", "escape3.txt"] {
                assert!(!dir.join(name).exists() && !dir.parent().unwrap().join(name).exists(), "{what}: {name} escaped");
            }
            assert_eq!(std::fs::read(&victim).unwrap(), b"precious", "{what}: the file outside was changed");
            assert!(list(&outside).is_empty(), "{what}: written through a link");
        };
        for (archive, pw) in [(&tar_file, None), (&plain, None), (&locked, Some("pw"))] {
            let what = archive.file_name().unwrap().to_string_lossy().into_owned();
            let to = dir.join("new");
            let _ = extract_new(archive, &to, pw, &Work::default());
            untouched(&format!("{what}, new folder"));
            let _ = std::fs::remove_dir_all(&to);
            let here = dir.join("here").join("deeper");
            std::fs::create_dir_all(&here).unwrap();
            let _ = extract_here(archive, &here, pw, &Work::default(), skip);
            untouched(&format!("{what}, here"));
            assert!(!dir.join("here").join("escape1.txt").exists(), "{what}: here, escaped one level");
            let _ = std::fs::remove_dir_all(dir.join("here"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Windows lets few people create symbolic links: an archive that holds some gives its files all the same, and says
    /// what it left out. Only that is forgiven: a hard link refused, or an archive cut short, is still an error.
    #[test]
    fn a_link_that_cannot_be_made_does_not_lose_the_files() {
        let dir = scratch("links");
        let mut t = Vec::new();
        tar_entry(&mut t, "p/a.txt", b'0', "", b"a");
        tar_entry(&mut t, "p/my link", b'2', "a.txt", b"");
        tar_entry(&mut t, "p/z.txt", b'0', "", b"z");
        let end = [0u8; 1024];
        let good = dir.join("good.tar");
        std::fs::write(&good, [&t[..], &end].concat()).unwrap();
        let zip_file = dir.join("good.zip");
        let mut zip = ZipWriter::new(BufWriter::new(File::create(&zip_file).unwrap()));
        let options = SimpleFileOptions::default();
        zip.start_file("p/a.txt", options).unwrap();
        zip.write_all(b"a").unwrap();
        zip.add_symlink("p/my link", "a.txt", options).unwrap();
        zip.start_file("p/z.txt", options).unwrap();
        zip.write_all(b"z").unwrap();
        zip.finish().unwrap().flush().unwrap();
        let mut can_link = false;
        for archive in [&good, &zip_file] {
            let (out, work) = (dir.join("out"), Work::default());
            extract_new(archive, &out, None, &work).unwrap();
            let read = |n: &str| std::fs::read_to_string(out.join("p").join(n)).unwrap();
            assert_eq!((read("a.txt"), read("z.txt")), ("a".into(), "z".into()));
            // (in developer mode, or as an administrator, the link is made)
            can_link = std::fs::symlink_metadata(out.join("p").join("my link")).is_ok();
            let left = work.left_out();
            assert_eq!((left.count, left.names.first().map(String::as_str)), if can_link { (0, None) } else { (1, Some("p/my link")) });
            std::fs::remove_dir_all(&out).unwrap();
        }
        let bad = dir.join("bad.tar");
        let mut hard = t.clone();
        tar_entry(&mut hard, "p/hard", b'1', "p/nowhere.txt", b"");
        let mut cut = t.clone();
        tar_entry(&mut cut, "p/long.txt", b'0', "", &[b'x'; 5000]);
        cut.truncate(cut.len() - 3000);
        for (what, bytes) in [("a hard link", [&hard[..], &end].concat()), ("cut short", cut)] {
            std::fs::write(&bad, bytes).unwrap();
            assert!(extract_new(&bad, &dir.join("out"), None, &Work::default()).is_err(), "{what} (links can be made: {can_link})");
            assert!(!dir.join("out").exists(), "{what}: something was left");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_tar_refused() {
        let said = "p/my link: Can't create '\\\\?\\C:\\o\\p\\my link': Invalid argument\r\ntar.exe: Error exit delayed from previous errors\r\n";
        assert_eq!(refused_names(said).iter().map(|(n, _)| *n).collect::<Vec<_>>(), [Some("p/my link")]);
        for other in ["p/caf\u{fffd}: Can't create 'x': Invalid argument", "p/a: Hard-link target 'b' does not exist.", "tar.exe: Truncated input file"] {
            assert_eq!(refused_names(other), [(None, other)]);
        }
        let text = "-rw-r--r--  0 a b    0           1 Dec 31  1969 p/a.txt\r\nlrw-r--r--  0 a b    0           0 Dec 31 10:00 p/my link -> a.txt\r\nhrw-r--r--  0 0      0           0 Dec 31  1969 p/hard link to p/a.txt\r\n";
        assert_eq!(listed_links(text), ["p/my link"]);
    }

    /// Damaged archives (cut short, bytes changed) are read by this program itself for ZIP and 7z (their table of
    /// contents always, their content when protected): whatever the damage, an error comes back, never a crash
    /// (the release build stops the whole program on a panic).
    #[test]
    fn damaged_archives_never_crash() {
        let dir = scratch("damaged");
        let names = ["Dossier".to_string(), "-odd name.txt".to_string()];
        let mut samples = vec![];
        for (name, pw) in [("plain.zip", None), ("locked.zip", Some("pw")), ("plain.7z", None), ("locked.7z", Some("pw"))] {
            let out = dir.join(name);
            match pw {
                Some(pw) => {
                    compress_locked(&out, &dir, &names, pw, if name.ends_with("zip") { Format::Zip } else { Format::SevenZ }, &Work::default()).unwrap()
                }
                None => tar_make(&out, &dir, &names),
            }
            samples.push((std::fs::read(&out).unwrap(), pw));
        }
        // a small deterministic generator: the same damage at each run
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let bad = dir.join("bad.zip");
        let bad7 = dir.join("bad.7z");
        let mut tried = 0;
        for (raw, pw) in &samples {
            for k in 0..40 {
                let mut b = raw.clone();
                if k % 4 == 0 {
                    b.truncate((next() as usize) % b.len());
                } else {
                    for _ in 0..1 + k % 5 {
                        let at = (next() as usize) % b.len();
                        b[at] = next() as u8;
                    }
                }
                let file = if raw.starts_with(b"PK") { &bad } else { &bad7 };
                std::fs::write(file, &b).unwrap();
                let out = dir.join("out");
                let _ = extract_new(file, &out, None, &Work::default());
                let _ = extract_new(file, &out, *pw, &Work::default());
                let _ = std::fs::remove_dir_all(&out);
                tried += 1;
            }
        }
        assert_eq!(tried, 160);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn bits(dir: &Path, size: usize) -> PathBuf {
        // bytes that do not shrink: a small deterministic generator
        let mut x = 0x2545_F491_4F6C_DD1Du64;
        let file = dir.join("big.bin");
        let data: Vec<u8> = (0..size / 8)
            .flat_map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x.to_le_bytes()
            })
            .collect();
        std::fs::write(&file, data).unwrap();
        file
    }

    /// What came from the Internet says so once extracted, with the date it had; what did not says nothing.
    #[test]
    fn the_mark_of_a_downloaded_archive_goes_to_what_comes_out_of_it() {
        let dir = scratch("mark");
        let names = ["Dossier".to_string(), "-odd name.txt".to_string()];
        let mark = b"[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://example.com/a.zip\r\n";
        let (zip, locked, seven) = (dir.join("a.zip"), dir.join("b.zip"), dir.join("c.7z"));
        compress(&zip, &dir, &names, &Work::default()).unwrap();
        compress_locked(&locked, &dir, &names, "pw", Format::Zip, &Work::default()).unwrap();
        tar_make(&seven, &dir, &names);
        for (k, (archive, pw)) in [(&zip, None), (&locked, Some("pw")), (&seven, None)].into_iter().enumerate() {
            for from_internet in [false, true] {
                if from_internet {
                    ops::mark_with(archive, mark);
                }
                let (new, here) = (dir.join(format!("new{k}{from_internet}")), dir.join(format!("here{k}{from_internet}")));
                std::fs::create_dir(&here).unwrap();
                extract_new(archive, &new, pw, &Work::default()).unwrap();
                extract_here(archive, &here, pw, &Work::default(), skip).unwrap();
                for out in [&new, &here] {
                    for f in ["Dossier/été.txt", "-odd name.txt"] {
                        let got = ops::internet_mark(&out.join(f));
                        assert_eq!(got.as_deref(), from_internet.then_some(&mark[..]), "{f} of {archive:?}");
                    }
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Names outside the PC's code page: of the folder, of the archive, of what it holds. Each kind of archive, with and
    /// without a password.
    #[test]
    fn names_in_any_script_go_in_and_come_out() {
        let dir = scratch("scripts").join("日本 📁 папка");
        let inner = dir.join("写真 Łódź").join("空");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(dir.join("写真 Łódź").join("ğ 猫.txt"), "にゃ").unwrap();
        std::fs::write(dir.join("plain.txt"), b"x").unwrap();
        let names = ["写真 Łódź".to_string(), "plain.txt".to_string()];
        let work = Work::default();
        compress(&dir.join("アーカイブ.zip"), &dir, &names, &work).unwrap();
        compress_locked(&dir.join("鍵.zip"), &dir, &names, "pw", Format::Zip, &work).unwrap();
        compress_locked(&dir.join("鍵.7z"), &dir, &names, "pw", Format::SevenZ, &work).unwrap();
        // a 7z without a password with such names, as 7-Zip makes them
        let mut sz = sevenz_rust2::ArchiveWriter::new(BufWriter::new(File::create(dir.join("開.7z")).unwrap())).unwrap();
        for n in &names {
            seven_add(&mut sz, &dir.join(n), n, &work).unwrap();
        }
        sz.finish().unwrap().flush().unwrap();
        for (k, (a, pw)) in [("アーカイブ.zip", None), ("鍵.zip", Some("pw")), ("鍵.7z", Some("pw")), ("開.7z", None)].into_iter().enumerate() {
            let out = dir.join(format!("出 {k}"));
            extract_new(&dir.join(a), &out, pw, &work).unwrap_or_else(|e| panic!("{a}: {e:?}"));
            assert_eq!(std::fs::read_to_string(out.join("写真 Łódź").join("ğ 猫.txt")).unwrap(), "にゃ", "{a}");
            assert!(out.join("写真 Łódź").join("空").is_dir() && out.join("plain.txt").is_file(), "{a}");
        }
        // the kinds only tar.exe knows, from and to such a folder
        std::fs::create_dir(dir.parent().unwrap().join("ascii")).unwrap();
        std::fs::write(dir.parent().unwrap().join("ascii").join("p.txt"), b"y").unwrap();
        let tgz = dir.parent().unwrap().join("t.tar.gz");
        tar_make(&tgz, dir.parent().unwrap(), &["ascii".to_string()]);
        std::fs::rename(&tgz, dir.join("圧縮.tar.gz")).unwrap();
        extract_new(&dir.join("圧縮.tar.gz"), &dir.join("出 t"), None, &work).unwrap();
        assert_eq!(std::fs::read(dir.join("出 t").join("ascii").join("p.txt")).unwrap(), b"y");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    /// Names that another system allows and Windows does not, or that Windows takes for the same one.
    #[test]
    fn every_entry_gets_a_name_windows_accepts() {
        let mut names = Names::default();
        let mut at = |n: &str| names.place(n, false).map(|p| p.to_string_lossy().into_owned());
        assert_eq!(at("a/b.txt").as_deref(), Some(r"a\b.txt"));
        assert_eq!(at("../../up.txt").as_deref(), Some("up.txt"));
        assert_eq!(at("/abs/x.txt").as_deref(), Some(r"abs\x.txt"));
        assert_eq!(at(r"C:\Windows\y.txt").as_deref(), Some(r"Windows\y.txt"));
        assert_eq!(at("what?/a:b.txt").as_deref(), Some(r"what_\a_b.txt"));
        assert_eq!(at("README").as_deref(), Some("README"));
        assert_eq!(at("readme").as_deref(), Some("readme (2)"));
        assert_eq!(at("README").as_deref(), Some("README"), "the same entry again");
        assert_eq!(at("..").as_deref(), None);
        // an old ZIP of this PC: its code page of DOS (0x82 is é in both Western ones)
        assert_eq!(zip_name("日本.txt".as_bytes()), "日本.txt");
        assert!(!zip_name(&[b'a', 0x82, b'.', b't']).contains('\u{FFFD}'));
    }

    /// "Extract here" on names already taken: the question tells them, and each answer does what it says.
    #[test]
    fn names_already_taken_are_asked_about() {
        let dir = scratch("clash");
        std::fs::create_dir(dir.join("Both")).unwrap();
        std::fs::write(dir.join("Both").join("in.txt"), b"new").unwrap();
        let names = ["Dossier".to_string(), "-odd name.txt".to_string(), "Both".to_string()];
        let zip = dir.join("a.zip");
        compress(&zip, &dir, &names, &Work::default()).unwrap();
        let here = dir.join("here");
        let fresh = || {
            let _ = std::fs::remove_dir_all(&here);
            std::fs::create_dir_all(here.join("Dossier")).unwrap();
            std::fs::write(here.join("Dossier").join("ÉTÉ.txt"), b"mine").unwrap();
            // a file where the archive has a folder
            std::fs::write(here.join("Both"), b"mine too").unwrap();
        };
        let asked = Cell::new(vec![]);
        let answer = |clash: Option<Clash>| {
            fresh();
            let r = extract_here(&zip, &here, None, &Work::default(), |names| {
                asked.set(names);
                clash
            });
            let mut told = asked.take();
            told.sort();
            assert_eq!(told, ["Both", r"Dossier\été.txt"]);
            assert!(!list(&here).iter().any(|n| n.starts_with(DRAFT)));
            r
        };
        let read = |p: &str| std::fs::read_to_string(here.join(p)).unwrap();
        // no answer: nothing is added
        assert_eq!(answer(None), Err(Failure::Stopped));
        assert_eq!((list(&here), list(&here.join("Dossier"))), (vec!["Both".into(), "Dossier".into()], vec!["ÉTÉ.txt".into()]));
        answer(Some(Clash::Skip)).unwrap();
        assert_eq!(
            (read("Dossier/été.txt"), read("Both"), list(&here)),
            ("mine".into(), "mine too".into(), vec!["-odd name.txt".into(), "Both".into(), "Dossier".into()])
        );
        answer(Some(Clash::KeepBoth)).unwrap();
        assert_eq!(
            (read("Dossier/été.txt"), read("Dossier/été (2).txt"), read("Both"), read("Both (2)/in.txt")),
            ("mine".into(), "bonjour".into(), "mine too".into(), "new".into())
        );
        // a folder never replaces a file: it is kept beside
        answer(Some(Clash::Replace)).unwrap();
        assert_eq!((read("Dossier/été.txt"), read("Both"), read("Both (2)/in.txt")), ("bonjour".into(), "mine too".into(), "new".into()));
        // a file that comes while the question waits was not asked about: it stays
        let r = extract_here(&zip, &here, None, &Work::default(), |_| {
            std::fs::write(here.join("-odd name.txt"), b"just now").unwrap();
            std::fs::remove_file(here.join("Both")).unwrap();
            Some(Clash::Replace)
        });
        assert!(r.is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// One file that cannot be replaced (open in another program) does not cost the others, and is told by its name.
    #[test]
    fn a_locked_file_does_not_stop_the_others() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = scratch("held");
        let zip = dir.join("a.zip");
        compress(&zip, &dir, &["-odd name.txt".to_string(), "Dossier".to_string()], &Work::default()).unwrap();
        let here = dir.join("here");
        std::fs::create_dir(&here).unwrap();
        std::fs::write(here.join("-odd name.txt"), b"mine").unwrap();
        let held = File::options().read(true).share_mode(1).open(here.join("-odd name.txt")).unwrap();
        let r = extract_here(&zip, &here, None, &Work::default(), |_| Some(Clash::Replace));
        assert!(matches!(&r, Err(Failure::Message(m)) if m.starts_with("-odd name.txt: ")), "{r:?}");
        drop(held);
        assert_eq!(std::fs::read(here.join("-odd name.txt")).unwrap(), b"mine");
        assert_eq!(std::fs::read(here.join("Dossier").join("été.txt")).unwrap(), b"bonjour");
        // and a file in use while compressing: no archive at all rather than one without it
        let held = File::options().read(true).write(true).share_mode(0).open(dir.join("-odd name.txt")).unwrap();
        let out = dir.join("b.zip");
        let r = compress(&out, &dir, &["Dossier".to_string(), "-odd name.txt".to_string()], &Work::default());
        assert!(matches!(&r, Err(Failure::Message(m)) if m.contains("-odd name.txt")), "{r:?}");
        drop(held);
        assert!(!out.exists() && !list(&dir).iter().any(|n| n.ends_with(".part")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Cancel, half way, in every direction: nothing stays, neither under the final name nor under a temporary one.
    #[test]
    fn a_job_stopped_half_way_leaves_nothing() {
        let dir = scratch("stop");
        let src = dir.join("src");
        std::fs::create_dir(&src).unwrap();
        bits(&src, 8 << 20);
        let names = ["big.bin".to_string()];
        let (zip, seven) = (dir.join("a.zip"), dir.join("l.7z"));
        compress(&zip, &src, &names, &Work::default()).unwrap();
        compress_locked(&seven, &src, &names, "pw", Format::SevenZ, &Work::default()).unwrap();
        let locked = dir.join("l.zip");
        compress_locked(&locked, &src, &names, "pw", Format::Zip, &Work::default()).unwrap();
        let before = list(&dir);
        // stopped as soon as something has gone through
        let stopped = |job: &(dyn Fn(&Work) -> Result<(), Failure> + Sync)| {
            let work = Work::default();
            let r = std::thread::scope(|s| {
                let t = s.spawn(|| job(&work));
                while work.done.load(Ordering::Relaxed) == 0 && !t.is_finished() {
                    std::thread::sleep(Duration::from_millis(1));
                }
                work.stop.store(true, Ordering::Relaxed);
                t.join().unwrap()
            });
            assert_eq!(r, Err(Failure::Stopped));
            let (done, total) = (work.done.load(Ordering::Relaxed), work.total.load(Ordering::Relaxed));
            assert!(done > 0 && done <= total, "{done} of {total}");
            assert_eq!(list(&dir), before);
        };
        let out = dir.join("out");
        stopped(&|w| compress(&dir.join("new.zip"), &src, &names, w));
        stopped(&|w| compress_locked(&dir.join("new.zip"), &src, &names, "pw", Format::Zip, w));
        stopped(&|w| compress_locked(&dir.join("new.7z"), &src, &names, "pw", Format::SevenZ, w));
        stopped(&|w| extract_new(&locked, &out, Some("pw"), w));
        stopped(&|w| extract_new(&seven, &out, Some("pw"), w));
        stopped(&|w| extract_here(&locked, &dir, Some("pw"), w, skip));
        // tar.exe is ended too (it may have finished between two looks: then the draft is thrown away)
        let work = Work::default();
        work.stop.store(true, Ordering::Relaxed);
        assert_eq!(extract_new(&zip, &out, None, &work), Err(Failure::Stopped));
        assert_eq!(list(&dir), before);
        // left alone, it goes to its end, and the progress with it
        let work = Work::default();
        compress(&dir.join("new.zip"), &src, &names, &work).unwrap();
        assert_eq!((work.done.load(Ordering::Relaxed), work.total.load(Ordering::Relaxed)), (8 << 20, 8 << 20));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The drive fills up while the archive is written: the job says so, and leaves nothing.
    #[test]
    fn a_full_drive_while_compressing_leaves_nothing() {
        let dir = scratch("full");
        let out = dir.join("a.zip");
        let r = made(&out, &dir, &["Dossier".to_string()], &Work::default(), |draft| {
            std::fs::write(draft, b"half").unwrap();
            Err(io::Error::from_raw_os_error(112).into())
        });
        assert_eq!(r, Err(Failure::DiskFull));
        assert_eq!(list(&dir), ["-odd name.txt", "Dossier"]);
        // a file took the name meanwhile: it is not written over
        let r = made(&out, &dir, &["Dossier".to_string()], &Work::default(), |draft| {
            std::fs::write(draft, b"whole").unwrap();
            std::fs::write(&out, b"mine").unwrap();
            Ok(())
        });
        assert!(r.is_err());
        assert_eq!((std::fs::read(&out).unwrap(), list(&dir)), (b"mine".to_vec(), vec!["-odd name.txt".into(), "Dossier".into(), "a.zip".into()]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Links in a folder to compress: one to a folder is not followed (it may turn in circles), and stops nothing.
    #[test]
    fn a_junction_does_not_stop_a_compression() {
        let dir = scratch("loop");
        let made = Command::new("cmd").arg("/c").arg("mklink").arg("/J").arg(dir.join("Dossier").join("loop")).arg(&dir).output().unwrap();
        assert!(made.status.success());
        for (k, pw) in [None, Some("pw")].into_iter().enumerate() {
            let (zip, out) = (dir.join(format!("{k}.zip")), dir.join(format!("out{k}")));
            zip_make(&zip, &dir, &["Dossier".to_string()], pw, &Work::default()).unwrap();
            extract_new(&zip, &out, pw, &Work::default()).unwrap();
            assert!(list(&out.join("Dossier").join("loop")).is_empty());
        }
        std::fs::remove_dir(dir.join("Dossier").join("loop")).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Temporary folders left by a program that is no longer there are found; the ones in use, and a folder that only
    /// looks like one, are not.
    #[test]
    fn only_abandoned_drafts_are_cleaned() {
        let dir = scratch("left");
        let mut gone = Command::new("cmd").args(["/c", "exit"]).spawn().unwrap();
        gone.wait().unwrap();
        let dead = format!("{DRAFT}{}-0", gone.id());
        drop(gone);
        for n in [dead.as_str(), &format!("{DRAFT}{}-7", std::process::id()), ".plume-extract-mine", ".plume-extract-12-x"] {
            std::fs::create_dir(dir.join(n)).unwrap();
        }
        assert_eq!(abandoned(&dir), [dir.join(&dead)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rar_with_a_password_when_winrar_is_installed() {
        if winrar().is_none() {
            return;
        }
        let dir = scratch("rar");
        let names = ["Dossier".to_string(), "-odd name.txt".to_string()];
        for (k, password) in ["s3cret pass", "mot de passe été €"].into_iter().enumerate() {
            let archive = dir.join(format!("secret{k}.rar"));
            compress_locked(&archive, &dir, &names, password, Format::Rar, &Work::default()).unwrap();
            // ni le contenu ni les noms ne sont lisibles
            let raw = std::fs::read(&archive).unwrap();
            assert!(!raw.windows(7).any(|w| w == b"bonjour") && !raw.windows(7).any(|w| w == b"Dossier"));
            let out = dir.join(format!("out{k}"));
            assert_eq!(extract_new(&archive, &out, None, &Work::default()), Err(Failure::NeedPassword), "{password}");
            assert_eq!(extract_new(&archive, &out, Some("nope"), &Work::default()), Err(Failure::WrongPassword), "{password}");
            assert!(!out.exists());
            extract_new(&archive, &out, Some(password), &Work::default()).unwrap();
            assert_eq!(std::fs::read(out.join("Dossier").join("été.txt")).unwrap(), b"bonjour", "{password}");
            assert_eq!(list(&out), ["-odd name.txt", "Dossier"]);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
