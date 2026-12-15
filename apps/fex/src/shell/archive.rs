//! Archives : extraire (zip, 7z, rar, tar, gz, xz, zst, cab, iso…), compresser en zip, protéger par mot de passe.
//!
//! - Sans mot de passe, le travail est fait par `tar.exe`, livré avec Windows depuis Windows 10 1803 (c'est bsdtar,
//!   de libarchive) : rien à installer, rien à embarquer.
//! - Les ZIP et 7z protégés (AES-256) sont lus et écrits ici même : le mot de passe ne passe par aucune ligne de
//!   commande.
//! - Les RAR protégés passent par WinRAR s'il est installé (`Rar.exe`, `UnRAR.exe`) : le format RAR appartient à
//!   son auteur, lui seul sait en créer. Le mot de passe leur est donné sur leur entrée standard.
//!
//! Une extraction ne sort jamais du dossier choisi (chemins « .. » refusés), et un échec ne laisse rien derrière lui.
//! Elle ne commence que si ce que l'archive annonce tient sur le disque (avec une marge), et s'arrête si elle écrit
//! plus que l'annonce ou que la place libre (bombes de décompression).

use std::cell::Cell;
use std::{
    fs::File,
    io::{self, BufReader, BufWriter, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, SystemTime},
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
    Message(String),
}

impl From<io::Error> for Failure {
    fn from(e: io::Error) -> Self {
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

/// Lance un outil sans fenêtre et renvoie son code de sortie et ce qu'il a écrit sur sa sortie d'erreur.
/// `input` est écrit sur son entrée standard (un mot de passe).
fn run(cmd: &mut Command, input: Option<&str>) -> io::Result<(i32, String)> {
    cmd.creation_flags(CREATE_NO_WINDOW).stdout(Stdio::null()).stderr(Stdio::piped());
    cmd.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = cmd.spawn()?;
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        let _ = stdin.write_all(text.as_bytes());
        let _ = stdin.write_all(b"\n");
    }
    let out = child.wait_with_output()?;
    Ok((out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stderr).into_owned()))
}

/// Dernière ligne utile de ce que tar.exe a répondu (« Unrecognized archive format »…).
fn tar_message(stderr: &str) -> String {
    let line = stderr.lines().rev().map(str::trim).find(|l| !l.is_empty() && !l.contains("Error exit delayed")).unwrap_or("tar.exe failed");
    line.trim_start_matches("tar.exe: ").trim_start_matches("tar: ").to_string()
}

fn tar_extract(archive: &Path, dest: &Path, cap: &Cap) -> Result<(), Failure> {
    let mut cmd = Command::new(tar().map_err(Failure::Message)?);
    cmd.arg("-xf").arg(archive).arg("-C").arg(dest);
    let (code, stderr) = run_watched(&mut cmd, None, dest, cap)?;
    if code == 0 { Ok(()) } else { Err(Failure::Message(tar_message(&stderr))) }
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
struct Cap {
    announced: Option<u64>,
    usable: u64,
}

impl Cap {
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

/// Octets des fichiers d'un dossier, sous-dossiers compris (les liens ne sont pas suivis).
fn dir_size(p: &Path) -> u64 {
    match std::fs::read_dir(p) {
        Ok(rd) => rd
            .flatten()
            .map(|e| match e.file_type() {
                Ok(t) if t.is_dir() => dir_size(&e.path()),
                Ok(t) if t.is_file() => e.metadata().map(|m| m.len()).unwrap_or(0),
                _ => 0,
            })
            .fold(0u64, u64::saturating_add),
        Err(_) => 0,
    }
}

/// Lance un outil d'extraction comme `run`, en surveillant ce qu'il écrit dans `dest` : au-delà de la borne, il est
/// arrêté.
fn run_watched(cmd: &mut Command, input: Option<&str>, dest: &Path, cap: &Cap) -> Result<(i32, String), Failure> {
    cmd.creation_flags(CREATE_NO_WINDOW).stdout(Stdio::null()).stderr(Stdio::piped());
    cmd.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = cmd.spawn()?;
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        let _ = stdin.write_all(text.as_bytes());
        let _ = stdin.write_all(b"\n");
    }
    // la sortie d'erreur est lue à côté, pour que l'outil ne reste jamais bloqué dessus
    let reader = child.stderr.take().map(|mut e| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = e.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    });
    let limit = cap.limit();
    let code = loop {
        if let Some(status) = child.try_wait()? {
            break status.code().unwrap_or(-1);
        }
        let written = dir_size(dest);
        if written > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(cap.over(written));
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let stderr = reader.and_then(|r| r.join().ok()).unwrap_or_default();
    let written = dir_size(dest);
    if written > limit {
        return Err(cap.over(written));
    }
    Ok((code, stderr))
}

/// Un lecteur qui refuse d'aller au-delà de `left` octets en tout (pour les extractions faites ici même).
struct Capped<'a, R> {
    inner: R,
    left: &'a Cell<u64>,
    hit: &'a Cell<bool>,
}

impl<R: Read> Read for Capped<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        if n as u64 > self.left.get() {
            self.hit.set(true);
            return Err(io::Error::other("the archive holds more than it says"));
        }
        self.left.set(self.left.get() - n as u64);
        Ok(n)
    }
}

/// Ce que `tar -tvf` dit qu'il écrira : la somme des tailles de sa liste. `None` si une ligne ne se comprend pas.
fn listing_total(text: &str) -> Option<u64> {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mut total = 0u64;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        // « -rw-r--r--  0 user group  1234 Dec 07 10:00 nom » : la taille précède le mois (un nom d'utilisateur
        // peut contenir des espaces, le nom du fichier aussi)
        let words: Vec<&str> = line.split_whitespace().collect();
        let m = words.iter().enumerate().skip(3).position(|(i, w)| MONTHS.contains(w) && words.get(i - 1).is_some_and(|s| s.parse::<u64>().is_ok()))?;
        let size: u64 = words.get(m + 3 - 1)?.parse().ok()?;
        total = total.saturating_add(size);
    }
    Some(total)
}

/// Ce que l'archive annonce qu'elle écrira, d'après son sommaire (ZIP, 7z) ou la liste de tar.exe.
fn announced(archive: &Path, password: Option<&str>) -> Option<u64> {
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
    let mut cmd = Command::new(tar().ok()?);
    cmd.arg("-tvf").arg(archive).creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null()).stderr(Stdio::null());
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    listing_total(&String::from_utf8_lossy(&out.stdout))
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

/// ZIP : sans chiffrement, bsdtar s'en charge (il connaît plus de méthodes de compression) ; chiffré, on le lit ici.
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
    if !encrypted {
        return tar_extract(archive, dest, cap);
    }
    // protégée, elle s'extrait ici, entrée par entrée : une méthode de compression que cette bibliothèque ne connaît
    // pas se dit tout de suite, plutôt qu'après avoir demandé le mot de passe pour rien
    let known = |m: CompressionMethod| matches!(m, CompressionMethod::Stored | CompressionMethod::Deflated);
    if (0..zip.len()).any(|i| zip.by_index_raw(i).is_ok_and(|f| !known(f.compression()))) {
        return Err(Failure::LockedMethod);
    }
    let Some(password) = password else { return Err(Failure::NeedPassword) };
    // ce qui peut encore être écrit, toutes entrées comprises
    let (left, hit) = (Cell::new(cap.limit()), Cell::new(false));
    for i in 0..zip.len() {
        let mut entry = match zip.by_index_decrypt(i, password.as_bytes()) {
            Ok(f) => f,
            Err(ZipError::InvalidPassword) => return Err(Failure::WrongPassword),
            Err(e) => return Err(Failure::Message(e.to_string())),
        };
        // `enclosed_name` refuse les chemins absolus et ceux qui remontent par « .. »
        let Some(rel) = entry.enclosed_name() else { continue };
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
        let copied = io::copy(&mut Capped { inner: &mut entry, left: &left, hit: &hit }, &mut file);
        if hit.get() {
            return Err(cap.over(cap.limit().saturating_add(1)));
        }
        if let Err(e) = copied {
            let text = e.to_string().to_lowercase();
            return Err(if text.contains("auth") || text.contains("checksum") || text.contains("crc") || text.contains("corrupt") {
                Failure::WrongPassword
            } else {
                e.into()
            });
        }
        if let Some(t) = entry.last_modified().and_then(file_time) {
            let _ = file.set_modified(t);
        }
    }
    Ok(())
}

/// 7z : sans chiffrement, bsdtar s'en charge ; chiffré (contenu, ou noms aussi), on le lit ici.
fn extract_7z(archive: &Path, dest: &Path, password: Option<&str>, cap: &Cap) -> Result<(), Failure> {
    use sevenz_rust2::{ArchiveReader, Error as E, Password};
    let open = |pw: Password| -> Result<ArchiveReader<BufReader<File>>, E> { ArchiveReader::new(BufReader::new(File::open(archive)?), pw) };
    let pw = password.map(Password::from).unwrap_or_else(Password::empty);
    let encrypted = match open(pw.clone()) {
        Ok(r) => (0..r.archive().files.len()).any(|i| r.archive().is_file_encrypted(i)),
        // les noms eux-mêmes sont chiffrés
        Err(E::PasswordRequired) => return Err(if password.is_some() { Failure::WrongPassword } else { Failure::NeedPassword }),
        // un mot de passe a été donné et l'en-tête ne se lit pas : sans mot de passe, il en demanderait un ?
        Err(_) if password.is_some() && matches!(open(Password::empty()), Err(E::PasswordRequired)) => return Err(Failure::WrongPassword),
        // une archive que cette bibliothèque ne comprend pas : bsdtar dira ce qu'il en est
        Err(_) => return tar_extract(archive, dest, cap).map_err(locked_by_tar),
    };
    if !encrypted {
        return tar_extract(archive, dest, cap);
    }
    if password.is_none() {
        return Err(Failure::NeedPassword);
    }
    // les chemins qui sortiraient du dossier (« .. », absolus) sont refusés par la bibliothèque
    let (left, hit) = (Cell::new(cap.limit()), Cell::new(false));
    let file = File::open(archive)?;
    let r = sevenz_rust2::decompress_with_extract_fn_and_password(BufReader::new(file), dest, pw, |entry, reader, path| {
        sevenz_rust2::default_entry_extract_fn(entry, &mut Capped { inner: reader, left: &left, hit: &hit }, path)
    });
    if hit.get() {
        return Err(cap.over(cap.limit().saturating_add(1)));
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
    match run_watched(&mut cmd, password.is_ascii().then_some(password), dest, cap)? {
        (0, _) => Ok(()),
        // 11 : mot de passe incorrect ; 12 : UnRAR l'a redemandé sur son entrée standard, où il n'y avait plus rien
        (11, _) | (12, _) => Err(Failure::WrongPassword),
        // 3 : somme de contrôle fausse. Archive abîmée, ou mauvais mot de passe sur un RAR d'ancien format :
        // on ne peut pas trancher, et redemander sans fin le mot de passe d'une archive abîmée n'aiderait personne
        (3, _) => Err(Failure::DamagedOrWrong),
        (code, _) => Err(Failure::WinRar(code)),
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

fn extract_any(archive: &Path, dest: &Path, password: Option<&str>, room: Room) -> Result<(), Failure> {
    // d'abord, ce que l'archive dit qu'elle écrira : si ça ne tient pas, on ne commence pas
    let cap = Cap { announced: announced(archive, password), usable: room.usable() };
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

/// Extrait `archive` dans un dossier neuf, `dest`, qui ne doit pas exister. En cas d'échec il est retiré.
pub fn extract_new(archive: &Path, dest: &Path, password: Option<&str>) -> Result<(), Failure> {
    extract_new_in(archive, dest, password, room_for(dest))
}

/// `extract_new` avec une place libre donnée (les essais en donnent une toute petite).
fn extract_new_in(archive: &Path, dest: &Path, password: Option<&str>, room: Room) -> Result<(), Failure> {
    std::fs::create_dir(dest)?;
    let r = extract_any(archive, dest, password, room);
    if r.is_err() {
        // ce dossier vient d'être créé ici : tout ce qu'il contient vient de l'extraction manquée
        let _ = std::fs::remove_dir_all(dest);
    }
    r
}

/// Range le contenu de `from` dans `to` sans rien écraser : ce qui existe déjà reste tel quel. Un lien ou une
/// jonction déjà là compte comme un nom pris : on n'y entre jamais (il mènerait hors du dossier choisi).
fn merge(from: &Path, to: &Path) -> io::Result<()> {
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        match std::fs::symlink_metadata(&target) {
            // rien de ce nom, pas même un lien cassé : l'élément y va
            Err(_) => std::fs::rename(entry.path(), &target)?,
            // un vrai dossier des deux côtés (`is_dir` est faux pour un lien ou une jonction) : leurs contenus se mêlent
            Ok(m) if m.is_dir() && entry.file_type()?.is_dir() => merge(&entry.path(), &target)?,
            Ok(_) => {}
        }
    }
    Ok(())
}

/// Extrait `archive` directement dans le dossier `dir`, sans écraser ce qui s'y trouve. L'extraction se fait
/// d'abord dans un dossier provisoire : si elle échoue (mauvais mot de passe, archive abîmée), rien n'est ajouté.
pub fn extract_here(archive: &Path, dir: &Path, password: Option<&str>) -> Result<(), Failure> {
    extract_here_in(archive, dir, password, room_for(dir))
}

fn extract_here_in(archive: &Path, dir: &Path, password: Option<&str>, room: Room) -> Result<(), Failure> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let tmp = dir.join(format!(".plume-extract-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir(&tmp)?;
    let r = extract_any(archive, &tmp, password, room).and_then(|_| merge(&tmp, dir).map_err(Failure::from));
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

// ───────────────────────── compresser ─────────────────────────

/// Compresse les éléments `names` du dossier `dir` dans `out`, sans mot de passe ; le format suit l'extension
/// (.zip, .7z, .tar.gz).
pub fn compress(out: &Path, dir: &Path, names: &[String]) -> Result<(), String> {
    let mut cmd = Command::new(tar()?);
    cmd.arg("-a").arg("-cf").arg(out).arg("-C").arg(dir).arg("--");
    for n in names {
        // « @fichier » et « -x » auraient un sens particulier pour l'outil
        if n.starts_with('@') || n.starts_with('-') {
            cmd.arg(format!(".\\{n}"))
        } else {
            cmd.arg(n)
        };
    }
    let r = match run(&mut cmd, None) {
        Ok((0, _)) => Ok(()),
        Ok((_, stderr)) => Err(tar_message(&stderr)),
        Err(e) => Err(e.to_string()),
    };
    if r.is_err() {
        let _ = std::fs::remove_file(out);
    }
    r
}

/// Ajoute un fichier ou un dossier (avec tout ce qu'il contient) à un ZIP chiffré. `rel` : son chemin dans l'archive.
fn zip_add(zip: &mut ZipWriter<BufWriter<File>>, path: &Path, rel: &str, password: &str) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    if let Some(t) = meta.modified().ok().and_then(zip_time) {
        options = options.last_modified_time(t);
    }
    if meta.is_dir() {
        zip.add_directory(format!("{rel}/"), options).map_err(|e| e.to_string())?;
        // on ne suit pas les liens et les jonctions : ils pourraient mener n'importe où, voire tourner en rond
        if meta.file_type().is_symlink() {
            return Ok(());
        }
        let mut children: Vec<_> = std::fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))?.filter_map(Result::ok).collect();
        children.sort_by_key(|c| c.file_name());
        for child in children {
            zip_add(zip, &child.path(), &format!("{rel}/{}", child.file_name().to_string_lossy()), password)?;
        }
        return Ok(());
    }
    let options = options.large_file(meta.len() >= u32::MAX as u64).with_aes_encryption(AesMode::Aes256, password);
    zip.start_file(rel, options).map_err(|e| e.to_string())?;
    let mut file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    io::copy(&mut file, zip).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(())
}

fn zip_locked(out: &Path, dir: &Path, names: &[String], password: &str) -> Result<(), String> {
    let mut zip = ZipWriter::new(BufWriter::new(File::create(out).map_err(|e| e.to_string())?));
    for n in names {
        zip_add(&mut zip, &dir.join(n), n, password)?;
    }
    zip.finish().map_err(|e| e.to_string())?.flush().map_err(|e| e.to_string())
}

/// Ajoute un fichier ou un dossier (avec tout ce qu'il contient) à un 7z chiffré. `rel` : son chemin dans l'archive.
fn seven_add<W: Write + io::Seek>(sz: &mut sevenz_rust2::ArchiveWriter<W>, path: &Path, rel: &str) -> Result<(), String> {
    use sevenz_rust2::ArchiveEntry;
    let meta = std::fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.is_dir() {
        sz.push_archive_entry::<File>(ArchiveEntry::from_path(path, rel.to_string()), None).map_err(|e| e.to_string())?;
        // on ne suit pas les liens et les jonctions : ils pourraient mener n'importe où, voire tourner en rond
        if meta.file_type().is_symlink() {
            return Ok(());
        }
        let mut children: Vec<_> = std::fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))?.filter_map(Result::ok).collect();
        children.sort_by_key(|c| c.file_name());
        for child in children {
            seven_add(sz, &child.path(), &format!("{rel}/{}", child.file_name().to_string_lossy()))?;
        }
        return Ok(());
    }
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    sz.push_archive_entry(ArchiveEntry::from_path(path, rel.to_string()), Some(BufReader::new(file))).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(())
}

/// 7z chiffré en AES-256, compressé en LZMA2 ; les noms des fichiers sont chiffrés aussi.
fn seven_locked(out: &Path, dir: &Path, names: &[String], password: &str) -> Result<(), String> {
    use sevenz_rust2::{ArchiveWriter, EncoderMethod, Password, encoder_options::AesEncoderOptions};
    let mut sz = ArchiveWriter::new(BufWriter::new(File::create(out).map_err(|e| e.to_string())?)).map_err(|e| e.to_string())?;
    sz.set_content_methods(vec![AesEncoderOptions::new(Password::from(password)).into(), EncoderMethod::LZMA2.into()]);
    sz.set_encrypt_header(true);
    for n in names {
        seven_add(&mut sz, &dir.join(n), n)?;
    }
    sz.finish().map_err(|e| e.to_string())?.flush().map_err(|e| e.to_string())
}

fn rar_locked(out: &Path, dir: &Path, names: &[String], password: &str) -> Result<(), Failure> {
    let Some((rar, _)) = winrar() else { return Err(Failure::NeedWinRar) };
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
    match run(&mut cmd, password.is_ascii().then_some(password)) {
        Ok((0, _)) => Ok(()),
        Ok((code, _)) => Err(Failure::RarCreate(code)),
        Err(e) => Err(e.into()),
    }
}

/// Compresse les éléments `names` du dossier `dir` dans `out`, protégé par `password`.
pub fn compress_locked(out: &Path, dir: &Path, names: &[String], password: &str, format: Format) -> Result<(), Failure> {
    let r = match format {
        Format::Zip => zip_locked(out, dir, names, password).map_err(Failure::Message),
        Format::SevenZ => seven_locked(out, dir, names, password).map_err(Failure::Message),
        Format::Rar => rar_locked(out, dir, names, password),
    };
    if r.is_err() {
        let _ = std::fs::remove_file(out);
    }
    r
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
        let r = extract_new(&plain, &dir.join("out-plain"), None);
        assert!(r.is_err(), "the plain ZIP was extracted in full: {r:?}");
        assert!(!dir.join("out-plain").exists());
        let locked = zeros_zip(&dir, "locked.zip", 8 << 20, Some("pw"));
        lie_about_size(&locked, 1000);
        let r = extract_new(&locked, &dir.join("out-locked"), Some("pw"));
        assert!(r.is_err(), "the AES ZIP was extracted in full: {r:?}");
        assert!(!dir.join("out-locked").exists());
        let here = dir.join("here");
        std::fs::create_dir(&here).unwrap();
        assert!(extract_here(&locked, &here, Some("pw")).is_err());
        assert!(list(&here).is_empty());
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
        compress_locked(&seven, &dir.join("src"), &names, "pw", Format::SevenZ).unwrap();
        let tgz = dir.join("zeros.tar.gz");
        compress(&tgz, &dir.join("src"), &names).unwrap();
        for (archive, pw) in [(&plain, None), (&locked, Some("pw")), (&seven, Some("pw")), (&tgz, None)] {
            assert!(std::fs::metadata(archive).unwrap().len() < 1 << 20, "{archive:?} is small");
            let out = dir.join("out");
            assert_eq!(extract_new_in(archive, &out, pw, tiny), Err(Failure::TooBig { need: size, free: tiny.free }), "{archive:?}");
            assert!(!out.exists(), "{archive:?}: nothing left behind");
            let here = dir.join("here");
            std::fs::create_dir(&here).unwrap();
            assert!(matches!(extract_here_in(archive, &here, pw, tiny), Err(Failure::TooBig { .. })), "{archive:?}");
            assert!(list(&here).is_empty(), "{archive:?}: nothing added in place");
            std::fs::remove_dir(&here).unwrap();
            // with room, it extracts as before
            extract_new_in(archive, &out, pw, roomy).unwrap();
            assert_eq!(std::fs::metadata(out.join("zeros.bin")).unwrap().len(), size, "{archive:?}");
            std::fs::remove_dir_all(&out).unwrap();
        }
        // an archive that lies about its size and would fit: stopped once it writes more than it said
        lie_about_size(&locked, 1000);
        assert_eq!(extract_new_in(&locked, &dir.join("out"), Some("pw"), roomy), Err(Failure::Grew));
        assert!(!dir.join("out").exists());
        // the free space is the bound when the archive's own size is not known (the lie is past the free space)
        let cap = Cap { announced: None, usable: 1 << 20 };
        assert_eq!(cap.over(2 << 20), Failure::DiskFull);
        let _ = std::fs::remove_dir_all(&dir);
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
            compress(&archive, &dir, &names).unwrap();
            let dest = dir.join(format!("extracted-{ext}"));
            extract_new(&archive, &dest, None).unwrap();
            assert_eq!(std::fs::read(dest.join("Dossier").join("été.txt")).unwrap(), b"bonjour", "{ext}");
            assert!(dest.join("-odd name.txt").is_file(), "{ext}");
        }
        // un fichier qui n'est pas une archive : une erreur lisible, et pas de dossier laissé derrière
        std::fs::write(dir.join("fake.zip"), b"not a zip at all").unwrap();
        assert!(matches!(extract_new(&dir.join("fake.zip"), &dir.join("nope"), None), Err(Failure::Message(_))));
        assert!(!dir.join("nope").exists());
        // extraire sur place sans écraser : le fichier déjà là garde son contenu, le reste arrive
        let here = dir.join("here");
        std::fs::create_dir_all(here.join("Dossier")).unwrap();
        std::fs::write(here.join("-odd name.txt"), b"mine").unwrap();
        std::fs::write(here.join("Dossier").join("autre.txt"), b"keep").unwrap();
        extract_here(&dir.join("out.zip"), &here, None).unwrap();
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
        compress_locked(&archive, &dir, &names, "s3cret é", Format::Zip).unwrap();
        // le contenu n'est pas lisible dans le fichier
        let raw = std::fs::read(&archive).unwrap();
        assert!(!raw.windows(7).any(|w| w == b"bonjour"));
        // sans mot de passe, avec le mauvais, avec le bon
        assert_eq!(extract_new(&archive, &dir.join("a"), None), Err(Failure::NeedPassword));
        assert_eq!(extract_new(&archive, &dir.join("a"), Some("nope")), Err(Failure::WrongPassword));
        assert!(!dir.join("a").exists());
        extract_new(&archive, &dir.join("a"), Some("s3cret é")).unwrap();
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
        assert_eq!(extract_here(&archive, &here, Some("wrong")), Err(Failure::WrongPassword));
        assert!(list(&here).is_empty());
        extract_here(&archive, &here, Some("s3cret é")).unwrap();
        assert_eq!(list(&here), ["-odd name.txt", "Dossier"]);
        // Windows (bsdtar) ouvre aussi ce ZIP avec le mot de passe : il est au format standard
        let (code, _) = run(Command::new(tar().unwrap()).arg("-tf").arg(&archive), None).unwrap();
        assert_eq!(code, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn seven_z_with_a_password() {
        let dir = scratch("7z");
        let names = ["Dossier".to_string(), "-odd name.txt".to_string()];
        let archive = dir.join("secret.7z");
        compress_locked(&archive, &dir, &names, "s3cret é", Format::SevenZ).unwrap();
        // ni le contenu ni les noms ne sont lisibles
        let raw = std::fs::read(&archive).unwrap();
        assert!(!raw.windows(7).any(|w| w == b"bonjour"));
        let utf16: Vec<u8> = "Dossier".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(!raw.windows(utf16.len()).any(|w| w == utf16.as_slice()));
        // sans mot de passe, avec le mauvais, avec le bon
        assert_eq!(extract_new(&archive, &dir.join("a"), None), Err(Failure::NeedPassword));
        assert_eq!(extract_new(&archive, &dir.join("a"), Some("nope")), Err(Failure::WrongPassword));
        assert!(!dir.join("a").exists());
        extract_new(&archive, &dir.join("a"), Some("s3cret é")).unwrap();
        assert_eq!(std::fs::read(dir.join("a").join("Dossier").join("été.txt")).unwrap(), b"bonjour");
        assert!(dir.join("a").join("Dossier").join("Vide").is_dir());
        assert_eq!(list(&dir.join("a")), ["-odd name.txt", "Dossier"]);
        // un mauvais mot de passe sur place n'ajoute rien au dossier
        let here = dir.join("here");
        std::fs::create_dir(&here).unwrap();
        assert_eq!(extract_here(&archive, &here, Some("wrong")), Err(Failure::WrongPassword));
        assert!(list(&here).is_empty());
        extract_here(&archive, &here, Some("s3cret é")).unwrap();
        assert_eq!(list(&here), ["-odd name.txt", "Dossier"]);
        // un 7z sans mot de passe (fait par Windows) s'extrait toujours sans rien demander
        let plain = dir.join("plain.7z");
        compress(&plain, &dir, &names).unwrap();
        extract_new(&plain, &dir.join("b"), None).unwrap();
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
        seven_add(&mut sz, &dir.join("Dossier"), "Dossier").unwrap();
        sz.finish().unwrap().flush().unwrap();
        assert_eq!(extract_new(&archive, &dir.join("a"), None), Err(Failure::NeedPassword));
        assert_eq!(extract_new(&archive, &dir.join("a"), Some("nope")), Err(Failure::WrongPassword));
        extract_new(&archive, &dir.join("a"), Some("pw")).unwrap();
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
        let (code, err) = run(&mut cmd, None).unwrap();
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
            assert_eq!(extract_new(&z, &out, None), Err(Failure::NeedPassword), "{enc}");
            assert_eq!(extract_new(&z, &out, Some("nope")), Err(Failure::WrongPassword), "{enc}");
            extract_new(&z, &out, Some("pw")).unwrap();
            assert_eq!(std::fs::read(out.join("plain.txt")).unwrap(), b"bonjour", "{enc}");
            std::fs::remove_dir_all(&out).unwrap();
        }
        for method in ["bzip2", "lzma", "xz", "zstd"] {
            let z = bsdtar_zip(&dir, &format!("aes-{method}.zip"), "aes256", method);
            assert_eq!(extract_new(&z, &out, None), Err(Failure::LockedMethod), "{method}");
            assert_eq!(extract_new(&z, &out, Some("pw")), Err(Failure::LockedMethod), "{method}");
            assert!(!out.exists(), "{method}: nothing left behind");
        }
        let z = bsdtar_zip(&dir, "inner.zip", "aes256", "deflate");
        let mut raw = b"MZ".to_vec();
        raw.extend(std::iter::repeat_n(0x90u8, 4000));
        raw.extend(std::fs::read(&z).unwrap());
        let sfx = dir.join("sfx.zip");
        std::fs::write(&sfx, raw).unwrap();
        assert_eq!(extract_new(&sfx, &out, None), Err(Failure::NeedPassword));
        extract_new(&sfx, &out, Some("pw")).unwrap();
        assert_eq!(std::fs::read(out.join("plain.txt")).unwrap(), b"bonjour");
        std::fs::remove_dir_all(&out).unwrap();
        // a protected ZIP that this library cannot read (its table of contents is cut off): tar.exe says it is
        // protected, and that becomes the (translated) answer, not tar.exe's own English sentence
        let raw = std::fs::read(&z).unwrap();
        let cut = raw.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        let broken = dir.join("broken.zip");
        std::fs::write(&broken, &raw[..cut]).unwrap();
        assert_eq!(extract_new(&broken, &out, None), Err(Failure::Locked));
        assert!(!out.exists());
        // a protected 7z behind a self-extractor (names hidden): not a ZIP, a kind that cannot be opened here
        let seven = dir.join("locked.7z");
        compress_locked(&seven, &dir.join("Dossier"), &["plain.txt".to_string()], "pw", Format::SevenZ).unwrap();
        let mut raw = b"MZ".to_vec();
        raw.resize(0x30000, 0);
        raw.extend(std::fs::read(&seven).unwrap());
        let sfx7 = dir.join("sfx7.7z");
        std::fs::write(&sfx7, raw).unwrap();
        assert_eq!(extract_new(&sfx7, &out, None), Err(Failure::Locked));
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
        compress(&archive, &dir, &["Dossier".to_string()]).unwrap();
        let (here, elsewhere) = (dir.join("here"), dir.join("elsewhere"));
        std::fs::create_dir(&here).unwrap();
        std::fs::create_dir(&elsewhere).unwrap();
        // mklink /J needs no administrator rights
        let made = Command::new("cmd").arg("/c").arg("mklink").arg("/J").arg(here.join("Dossier")).arg(&elsewhere).output().unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stdout));
        extract_here(&archive, &here, None).unwrap();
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
            let _ = extract_new(archive, &to, pw);
            untouched(&format!("{what}, new folder"));
            let _ = std::fs::remove_dir_all(&to);
            let here = dir.join("here").join("deeper");
            std::fs::create_dir_all(&here).unwrap();
            let _ = extract_here(archive, &here, pw);
            untouched(&format!("{what}, here"));
            assert!(!dir.join("here").join("escape1.txt").exists(), "{what}: here, escaped one level");
            let _ = std::fs::remove_dir_all(dir.join("here"));
        }
        let _ = std::fs::remove_dir_all(&dir);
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
                Some(pw) => compress_locked(&out, &dir, &names, pw, if name.ends_with("zip") { Format::Zip } else { Format::SevenZ }).unwrap(),
                None => compress(&out, &dir, &names).unwrap(),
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
                let _ = extract_new(file, &out, None);
                let _ = extract_new(file, &out, *pw);
                let _ = std::fs::remove_dir_all(&out);
                tried += 1;
            }
        }
        assert_eq!(tried, 160);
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
            compress_locked(&archive, &dir, &names, password, Format::Rar).unwrap();
            // ni le contenu ni les noms ne sont lisibles
            let raw = std::fs::read(&archive).unwrap();
            assert!(!raw.windows(7).any(|w| w == b"bonjour") && !raw.windows(7).any(|w| w == b"Dossier"));
            let out = dir.join(format!("out{k}"));
            assert_eq!(extract_new(&archive, &out, None), Err(Failure::NeedPassword), "{password}");
            assert_eq!(extract_new(&archive, &out, Some("nope")), Err(Failure::WrongPassword), "{password}");
            assert!(!out.exists());
            extract_new(&archive, &out, Some(password)).unwrap();
            assert_eq!(std::fs::read(out.join("Dossier").join("été.txt")).unwrap(), b"bonjour", "{password}");
            assert_eq!(list(&out), ["-odd name.txt", "Dossier"]);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
