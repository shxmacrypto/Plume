// PlumeSetup.exe : l'installeur de la suite Plume. Il porte les programmes (Plume Suite, Plume Web et les autres
// applications de la suite, voir `ONES`) et les installe pour l'utilisateur courant, sans droits administrateur, dans
// %LOCALAPPDATA%\Programs\Plume. Une copie de lui-même y reste : Plume Suite s'en sert pour installer une application
// sans rien télécharger. Les mises à jour (de Plume Suite ou de Plume Web) le téléchargent puis le lancent avec --update.
// Les programmes y sont compressés en un seul flux (voir src/payload.rs) : décompressés une fois par lancement, et
// seulement jusqu'au dernier dont l'installation a besoin.
//
//   PlumeSetup.exe                     installe Plume Suite (et met à jour les applications déjà là), puis l'ouvre
//   PlumeSetup.exe --quiet | /s        la même chose, sans rien ouvrir ; --no-desktop : pas de raccourci sur le bureau
//   PlumeSetup.exe --update            met à jour Plume Suite et toutes les applications installées, sans fenêtre
//   PlumeSetup.exe --update <app>…     Plume Suite and these apps only (`--update music cut`), if installed; the
//                                      others keep their programs (Plume Suite's card of an app, Plume Web's update)
//   PlumeSetup.exe --install <app>     installe une application (utilisé par Plume Suite) : web, fex, music…
//   PlumeSetup.exe --uninstall <app>   la retire ; ses données restent
//   PlumeSetup.exe --uninstall-all [--quiet]   retire toute la suite (Paramètres › Applications) ; les données restent
//   PlumeSetup.exe --list              écrit (sortie standard, JSON) sa version et chaque fichier qu'il porte : nom,
//                                      taille, SHA-256, et pour un programme sa version (since 2.0.0 each app has its
//                                      own) ; tout est décompressé et vérifié, rien n'est écrit sur le disque
//   PlumeSetup.exe --repair <quoi>…    réécrit ces fichiers comme une installation (Réglages › Réparer de Plume Suite) :
//                                      `suite` (plume-suite.exe), `font` (la police), ou une application (web, fex…) ;
//                                      puis raccourcis et entrée de Windows comme une mise à jour. Rien d'autre ne change.
//
// Codes de sortie : 0 réussi ; 1 désinstallation refusée par la personne ; 2 application inconnue ou fichiers
// impossibles à écrire ; 3 fichiers écrits mais raccourcis ou entrée de Windows ratés ; 4 une application ouverte
// n'a pas pu être retirée ; 5 cet installeur est abîmé (--list, --repair) ; 6 Plume Notepad gardé, parce que le
// Bloc-notes de Windows est encore remplacé par lui (autorisation d'administrateur refusée) ; 7 another installer was
// still writing after two minutes ; 8 Plume Boost was kept: it could not put back the Windows settings it had changed.
// Avec --quiet (ou /s), aucune fenêtre ne s'ouvre, même en cas d'échec (winget s'en sert).
//
// Whatever interrupts an installation, each program in the folder is the one before or the new one, whole
// (crates/plume-update/src/place.rs), and the next run finishes what a power cut left. An app that cannot be written
// does not stop the others; what happened to each is kept for Plume Suite (src/report.rs).
// (the test program has a console: without one, every console program the tests start opens a window on the screen)
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod desk;
#[cfg(test)]
mod exever;
mod i18n;
mod i18n_more;
#[cfg(test)]
mod pack;
mod payload;
#[path = "../../crates/plume-update/src/place.rs"]
#[allow(dead_code)] // (what only Plume Suite uses)
mod place;
mod report;
mod sha256;

use i18n::Strings;
use payload::Payload;
use place::{Put, write_file};
use report::{Line, Why};
use std::{
    env, fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

// Les programmes, compressés par build.rs : BLOB, DICT_SIZE, et FILES, la table des fichiers (Plume Suite,
// InterVariable.ttf et sa licence, plume.exe, WebView2Loader.dll, puis l'exe de chaque application de `ONES`).
// Plume Mail peut ne pas faire partie de cette version (PLUME_WITH_MAIL=0) : il ne s'installe pas, mais un ancien
// reste se retire quand même.
include!(concat!(env!("OUT_DIR"), "/payload.rs"));

/// Le flux des programmes, décompressé au fil des besoins.
fn unpacker() -> Payload<'static> {
    Payload::new(BLOB, DICT_SIZE, &FILES)
}

/// Ce fichier fait-il partie de cet installeur ?
fn carried(name: &str) -> bool {
    FILES.iter().any(|f| f.name.eq_ignore_ascii_case(name))
}

/// Une application de la suite qui tient en un seul programme.
struct One {
    /// Le nom de la ligne de commande (`--install music`).
    key: &'static str,
    name: &'static str,
    /// Son programme, sous ce nom dans le dossier et dans `FILES`.
    exe: &'static str,
    /// Lancé avant de retirer le programme : il défait ce qu'il a fait dans Windows (démarrage avec Windows, « Ouvrir
    /// avec », dossiers…) et quitte s'il tournait près de l'horloge.
    unregister: &'static str,
    /// Les applications dont elle a besoin : installées avec elle (`--install boost` installe aussi Plume Backup).
    needs: &'static [&'static str],
}

/// Dans l'ordre de Plume Suite (et des mises à jour). Plume Mail en dernier : il peut manquer à cette version.
static ONES: [One; 21] = [
    One { key: "fex", name: "Plume FEx", exe: "plume-fex.exe", unregister: "--unregister", needs: &[] },
    One { key: "viewer", name: "Plume Viewer", exe: "plume-viewer.exe", unregister: "--unregister", needs: &[] },
    One { key: "music", name: "Plume Music", exe: "plume-music.exe", unregister: "", needs: &[] },
    One { key: "drop", name: "Plume Drop", exe: "plume-drop.exe", unregister: "", needs: &[] },
    One { key: "launcher", name: "Plume Launcher", exe: "plume-launcher.exe", unregister: "--unregister", needs: &[] },
    One { key: "passwords", name: "Plume Passwords", exe: "plume-passwords.exe", unregister: "--unregister", needs: &[] },
    One { key: "media", name: "Plume Media", exe: "plume-media.exe", unregister: "--unregister-open-with", needs: &[] },
    One { key: "task", name: "Plume Task", exe: "plume-task.exe", unregister: "", needs: &[] },
    One { key: "clean", name: "Plume Clean", exe: "plume-clean.exe", unregister: "", needs: &[] },
    One { key: "backup", name: "Plume Backup", exe: "plume-backup.exe", unregister: "--unregister", needs: &[] },
    One { key: "clipboard", name: "Plume Clipboard", exe: "plume-clipboard.exe", unregister: "--unregister", needs: &[] },
    One { key: "pdf", name: "Plume PDF", exe: "plume-pdf.exe", unregister: "", needs: &[] },
    One { key: "calendar", name: "Plume Calendar", exe: "plume-calendar.exe", unregister: "--unregister", needs: &[] },
    One { key: "convert", name: "Plume Convert", exe: "plume-convert.exe", unregister: "", needs: &[] },
    // Plume Notepad rend notepad.exe à Windows (et retire son démarrage avec Windows et ses types de fichiers)
    One { key: "notepad", name: "Plume Notepad", exe: "plume-notepad.exe", unregister: "--unregister", needs: &[] },
    One { key: "cut", name: "Plume Cut", exe: "plume-cut.exe", unregister: "", needs: &[] },
    One { key: "create", name: "Plume Create", exe: "plume-create.exe", unregister: "", needs: &[] },
    // Plume Boost remet chaque réglage de Windows qu'il avait changé
    One { key: "boost", name: "Plume Boost", exe: "plume-boost.exe", unregister: "--undo-all", needs: &["backup"] },
    // Plume Snap gives Print Screen back to Windows, and its start with Windows goes
    One { key: "snap", name: "Plume Snap", exe: "plume-snap.exe", unregister: "--unregister", needs: &[] },
    // Plume Replay quits if it waits near the clock, and its start with Windows goes
    One { key: "replay", name: "Plume Replay", exe: "plume-replay.exe", unregister: "--unregister", needs: &[] },
    One { key: "mail", name: "Plume Mail", exe: "plume-mail.exe", unregister: "", needs: &[] },
];
/// Celles que Plume Suite peut faire ouvrir les fichiers à la place des applications de Windows (« Set as default »,
/// crates/plume-defaults) : nom dans RegisteredApplications, clé de leurs Capabilities, leurs ProgID (et, pour Plume Music, ses liens plume-music://). Avant de les
/// retirer, `--unregister-defaults` défait tout ; [`defaults_cleanup`] vérifie ensuite.
const DEFAULTS: [(&str, &str, &str, &[&str]); 6] = [
    ("media", "Plume Media", r"Software\Plume\Media", &["PlumeMedia.Photo", "PlumeMedia.Video"]),
    ("music", "Plume Music", r"Software\Plume\Music", &["PlumeMusic.Audio", "plume-music"]),
    ("pdf", "Plume PDF", r"Software\Plume\PDF", &["PlumePDF.Document"]),
    ("notepad", "Plume Notepad", r"Software\Plume\Notepad", &["PlumeNotepad.txt"]),
    ("cut", "Plume Cut", r"Software\Plume\Cut", &["PlumeCut.Project"]),
    ("create", "Plume Create", r"Software\Plume\Create", &["PlumeCreate.Project"]),
];
/// La version de la suite (build.rs la prend dans le Cargo.toml de l'espace de travail). Each app has its own, in its
/// program's version information ([`pe_version`]).
const VERSION: &str = env!("PLUME_SETUP_VERSION");
const NO_WINDOW: u32 = 0x0800_0000;

#[link(name = "advapi32", kind = "raw-dylib")]
unsafe extern "system" {
    fn RegDeleteTreeW(key: isize, subkey: *const u16) -> i32;
    fn RegDeleteKeyW(key: isize, subkey: *const u16) -> i32;
    fn RegDeleteKeyValueW(key: isize, subkey: *const u16, name: *const u16) -> i32;
    fn RegGetValueW(key: isize, subkey: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u16, bytes: *mut u32) -> i32;
    fn RegOpenKeyExW(key: isize, subkey: *const u16, options: u32, access: u32, out: *mut isize) -> i32;
    fn RegEnumKeyExW(key: isize, index: u32, name: *mut u16, len: *mut u32, reserved: *mut u32, class: *mut u16, class_len: *mut u32, time: *mut u64) -> i32;
    fn RegCloseKey(key: isize) -> i32;
}
#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn SetDefaultDllDirectories(flags: u32) -> i32;
}
#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn FindWindowExW(parent: isize, after: isize, class: *const u16, title: *const u16) -> isize;
    fn PostMessageW(hwnd: isize, msg: u32, wp: usize, lp: isize) -> i32;
    fn IsWindow(hwnd: isize) -> i32;
}
/// HKEY_CURRENT_USER
const HKCU: isize = 0x8000_0001_u32 as i32 as isize;
/// HKEY_LOCAL_MACHINE (only read: Windows Notepad's replacement)
const HKLM: isize = 0x8000_0002_u32 as i32 as isize;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Boîte de message ; rend vrai pour « Oui ».
fn alert(text: &str, kind: u32) -> bool {
    desk::message(text, kind) == 6
}

fn local_appdata() -> PathBuf {
    env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(env::temp_dir)
}

/// La raison d'un échec d'installation, dite simplement quand on la connaît.
fn why(e: &io::Error, t: &Strings) -> String {
    match Why::of(e) {
        Why::Damaged => t.damaged.into(),
        Why::InUse => t.file_in_use.into(),
        Why::DiskFull => t.disk_full.into(),
        Why::Other => e.to_string(),
    }
}

/// Essais : PLUME_SETUP_SANDBOX évite tout ce qui touche Windows au-delà des fichiers (registre, raccourcis).
/// Only in a sandbox, that is with a LOCALAPPDATA that is not this user's own: left set in a person's
/// environment, it would make an uninstall skip every clean-up (dossiers, applications par défaut, Bloc-notes).
fn sandbox() -> bool {
    sandbox_for(env::var_os("PLUME_SETUP_SANDBOX").is_some(), &local_appdata(), real_local_appdata().as_deref())
}

fn sandbox_for(asked: bool, local: &Path, real: Option<&Path>) -> bool {
    asked && real.is_none_or(|real| !same_dir(real, local))
}

/// This user's own %LOCALAPPDATA%, as Windows keeps it (not the environment variable).
fn real_local_appdata() -> Option<PathBuf> {
    let mut buf = vec![0u16; 1024];
    let mut bytes = (buf.len() * 2) as u32;
    // RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ: %USERPROFILE%\AppData\Local, expanded
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders");
    let r = unsafe { RegGetValueW(HKCU, key.as_ptr(), wide("Local AppData").as_ptr(), 0x2 | 0x4, std::ptr::null_mut(), buf.as_mut_ptr(), &mut bytes) };
    (r == 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..(bytes as usize / 2).min(buf.len())]).trim_end_matches('\0')))
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let key = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    key(a) == key(b)
}

/// Plume Web (le navigateur, qui a sa propre installation) ou l'une des applications d'un seul programme.
#[derive(Clone, Copy, PartialEq)]
enum App {
    Web,
    One(usize),
}

impl App {
    fn parse(s: &str) -> Option<App> {
        if s == "web" {
            return Some(App::Web);
        }
        let i = ONES.iter().position(|o| o.key == s)?;
        // une application absente de cette version (Plume Mail) ne s'installe pas, mais un ancien reste se retire
        (carried(ONES[i].exe) || std::env::args().any(|a| a.eq_ignore_ascii_case("--uninstall"))).then_some(App::One(i))
    }
    fn key(self) -> &'static str {
        match self {
            App::Web => "web",
            App::One(i) => ONES[i].key,
        }
    }
    fn name(self) -> &'static str {
        match self {
            App::Web => "Plume Web",
            App::One(i) => ONES[i].name,
        }
    }
    fn exe(self, dir: &Path) -> PathBuf {
        dir.join(match self {
            App::Web => "plume.exe",
            App::One(i) => ONES[i].exe,
        })
    }
    /// Les applications à installer avec elle.
    fn needs(self) -> &'static [&'static str] {
        match self {
            App::Web => &[],
            App::One(i) => ONES[i].needs,
        }
    }
    fn installed(self, dir: &Path) -> bool {
        self.exe(dir).is_file()
    }
    /// Écrit les fichiers de l'application. [`Put::Open`] : un ancien fichier tournait encore (redémarrage à faire).
    fn write(self, dir: &Path, files: &mut Payload) -> io::Result<Put> {
        Ok(match self {
            App::Web => put(dir, "WebView2Loader.dll", files)?.max(put(dir, "plume.exe", files)?),
            App::One(i) if !carried(ONES[i].exe) => Put::Same,
            // Plume Music lit les longues playlists dans une page cachée : il lui faut le même chargeur que le navigateur
            App::One(i) if ONES[i].key == "music" => put(dir, "WebView2Loader.dll", files)?.max(put(dir, ONES[i].exe, files)?),
            App::One(i) => put(dir, ONES[i].exe, files)?,
        })
    }
}

/// Toutes les applications : Plume Web, puis celles de `ONES`.
fn apps() -> impl Iterator<Item = App> {
    std::iter::once(App::Web).chain((0..ONES.len()).map(App::One))
}

/// Écrit un fichier même s'il est en cours d'utilisation : un exe ou une DLL chargés ne peuvent pas être
/// remplacés, mais peuvent être renommés. L'ancien est mis de côté (*.old) : Plume Suite l'efface à son démarrage
/// suivant (`tidy`), et la prochaine écriture ici aussi (crates/plume-update/src/place.rs).
fn put(dir: &Path, name: &str, files: &mut Payload) -> io::Result<Put> {
    write_file(&dir.join(name), files.get(name)?)
}

/// Lance un programme du dossier et attend sa fin. Rend son code de sortie (-1 s'il n'a pas pu démarrer).
fn run(exe: &Path, args: &[&str]) -> i32 {
    Command::new(exe).args(args).current_dir(exe.parent().unwrap_or(Path::new("."))).status().map_or(-1, |s| s.code().unwrap_or(-1))
}

/// How long an app's undo switch may take at uninstall: long enough for an administrator's prompt to be answered.
const UNDO_LIMIT: std::time::Duration = std::time::Duration::from_secs(180);

/// [`run`] for an app's undo switch: waits at most `limit`, then goes on (-1) and leaves the program running (its
/// file then cannot be deleted, and the person is told to close it).
fn run_within(exe: &Path, args: &[&str], limit: std::time::Duration) -> i32 {
    let Ok(mut child) = Command::new(exe).args(args).current_dir(exe.parent().unwrap_or(Path::new("."))).spawn() else { return -1 };
    let until = std::time::Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return s.code().unwrap_or(-1),
            Ok(None) if std::time::Instant::now() < until => std::thread::sleep(std::time::Duration::from_millis(100)),
            _ => return -1,
        }
    }
}

/// La copie de cet installeur (pour installer une application plus tard sans télécharger), puis Plume Suite elle-même.
/// In that order: cut after the first, the Plume Suite of before still offers the whole update; cut after the second,
/// the new one finds here the versions of the apps that were not reached.
fn write_suite(dir: &Path, files: &mut Payload) -> io::Result<Put> {
    fs::create_dir_all(dir)?;
    let me = env::current_exe()?;
    let copy = dir.join("PlumeSetup.exe");
    if !same_dir(&me, &copy) {
        // (never stops an installation)
        let _ = keep_before(&copy, &dir.join("PlumeSetup.previous.exe"), &suite_data().join("previous.json"));
        write_file(&copy, &fs::read(&me)?)?;
    }
    let done = put(dir, "plume-suite.exe", files)?;
    // la police : une police ouverte par une appli se remplace comme un exe (renommée, puis effacée plus tard)
    put(dir, "InterVariable.ttf", files)?;
    put(dir, "InterVariable-OFL.txt", files)?;
    Ok(done)
}

/// The installer kept in the folder is about to be replaced by this newer one: it becomes the one of the version before
/// (Plume Suite's Settings › Repair › Go back), whoever started the update. One version back only; not when the same
/// version is installed again, nor when an older one is. `record`: its version and SHA-256, removed first and written
/// last, so that a half-written pair never looks valid (apps/suite/src/pages/repair_core.rs reads it).
fn keep_before(copy: &Path, kept: &Path, record: &Path) -> io::Result<bool> {
    let Some(version) = desk::version_of(copy).filter(|v| desk::newer(VERSION, v)) else { return Ok(false) };
    let bytes = fs::read(copy)?;
    if let Err(e) = fs::remove_file(record)
        && e.kind() != io::ErrorKind::NotFound
    {
        return Err(e);
    }
    write_file(kept, &bytes)?;
    if let Some(d) = record.parent() {
        fs::create_dir_all(d)?;
    }
    write_file(record, format!("{{\"version\":\"{version}\",\"sha256\":\"{}\"}}", sha256::hex(&bytes)).as_bytes())?;
    Ok(true)
}

/// Writes Plume Suite, then the `apps`, and says what happened to each. An app that cannot be written (its file held
/// by another program) keeps its version and does not stop the others; without Plume Suite itself nothing else is
/// touched.
fn write_all(dir: &Path, apps: &[App], files: &mut Payload) -> Vec<Line> {
    let was = desk::version_of(&dir.join("plume-suite.exe"));
    let mut out = vec![Line { key: "suite", name: "Plume Suite", was, now: carried_version("plume-suite.exe"), done: write_suite(dir, files) }];
    if out[0].done.is_err() {
        return out;
    }
    for app in apps {
        let exe = app.exe(dir);
        let name = exe.file_name().unwrap_or_default().to_string_lossy();
        out.push(Line { key: app.key(), name: app.name(), was: desk::version_of(&exe), now: carried_version(&name), done: app.write(dir, files) });
    }
    out
}

/// Plume Suite's data folder (its settings, its updates).
fn suite_data() -> PathBuf {
    local_appdata().join(r"Plume\Suite")
}

/// "Plume Music, Plume Cut": the apps of these programs' files (`plume-music.exe`, `plume-music.old`), each once.
fn names_of(files: impl Iterator<Item = String>) -> String {
    let mut names: Vec<&str> = Vec::new();
    for f in files {
        let stem = f.rsplit_once('.').map_or(f.as_str(), |x| x.0).to_string();
        let is = |exe: &str| exe.strip_suffix(".exe") == Some(stem.as_str());
        let name = if is("plume-suite.exe") { Some("Plume Suite") } else { apps().find(|a| is(&a.exe(Path::new("")).to_string_lossy())).map(App::name) };
        if let Some(n) = name.filter(|n| !names.contains(n)) {
            names.push(n);
        }
    }
    names.join(", ")
}

/// Asks to close the Plume apps that show a window (`wanted`: among those), closes them properly when the person
/// agrees, and asks again about those that stay (an app that has a question of its own). False: the person chose the
/// other button, `keep` ("Leave them open", "Cancel").
fn close_apps(dir: &Path, title: &str, text: &str, keep: &str, t: &Strings, wanted: &dyn Fn(&str) -> bool) -> bool {
    let open = || desk::running(dir).into_iter().filter(|r| wanted(&r.file) && r.windowed()).collect::<Vec<_>>();
    let mut list = open();
    let mut again = false;
    while !list.is_empty() {
        let apps = names_of(list.iter().map(|r| r.file.clone()));
        let (title, text, yes) = if again { (t.still_open_title, t.still_open, t.try_again) } else { (title, text, t.close_them) };
        if desk::ask(title, &text.replace("{apps}", &apps), &[yes, keep], 0, false) != Some(0) {
            return false;
        }
        desk::close(list, Duration::from_secs(8));
        list = open();
        again = true;
    }
    true
}

/// Raccourcis et entrées dans Windows : Plume Web s'occupe des siens (et de ce qui fait de lui un navigateur),
/// Plume Suite des autres et de l'entrée de Paramètres › Applications. Ce dernier passe en second : l'entrée est la sienne.
fn register(dir: &Path, desktop: bool) -> bool {
    if sandbox() {
        return true;
    }
    let mut ok = true;
    if App::Web.installed(dir) {
        ok &= run(&App::Web.exe(dir), &["--register"]) == 0;
    }
    // les invitations à un Jam (plume-music://…) ouvrent Plume Music ; son retrait les défait
    if let Some(music) = apps().find(|a| a.key() == "music").filter(|a| a.installed(dir)) {
        run(&music.exe(dir), &["--register-links"]);
    }
    let suite = dir.join("plume-suite.exe");
    ok &= run(&suite, if desktop { &["--register", "--desktop"] } else { &["--register"] }) == 0;
    ok
}

/// Valeur texte d'une clé de HKCU (`name` vide : la valeur par défaut).
fn reg_text(key: &str, name: &str) -> Option<String> {
    reg_text_in(HKCU, key, name)
}

fn reg_text_in(hive: isize, key: &str, name: &str) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let mut bytes = (buf.len() * 2) as u32;
    // 2 : RRF_RT_REG_SZ
    let r = unsafe { RegGetValueW(hive, wide(key).as_ptr(), wide(name).as_ptr(), 2, std::ptr::null_mut(), buf.as_mut_ptr(), &mut bytes) };
    (r == 0).then(|| String::from_utf16_lossy(&buf[..(bytes as usize / 2).min(buf.len())]).trim_end_matches('\0').to_string())
}

/// Plume FEx retiré : tout ce qui faisait de lui l'explorateur de Windows s'en va, même si son propre `--unregister`
/// n'a pas pu tourner (programme déjà effacé, réglages perdus). Ses entrées seulement : un autre choix de
/// l'utilisateur reste en place. Les dossiers, les lecteurs et Win+E reviennent à l'Explorateur de Windows.
fn fex_cleanup() {
    const CLASSES: &str = r"Software\Classes";
    unsafe {
        // le veilleur de Win+E s'arrête (il tient le programme ouvert)
        let helper = FindWindowExW(-3, 0, wide("PlumeFExWinE").as_ptr(), std::ptr::null()); // -3 : HWND_MESSAGE
        if helper != 0 {
            PostMessageW(helper, 0x0010, 0, 0); // WM_CLOSE
            for _ in 0..30 {
                if IsWindow(helper) == 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        RegDeleteKeyValueW(HKCU, wide(r"Software\Microsoft\Windows\CurrentVersion\Run").as_ptr(), wide("Plume FEx Win+E").as_ptr());
        for place in ["Directory", "Drive"] {
            let shell = format!(r"{CLASSES}\{place}\shell");
            if reg_text(&shell, "").is_some_and(|v| v.eq_ignore_ascii_case("PlumeFEx")) {
                RegDeleteKeyValueW(HKCU, wide(&shell).as_ptr(), wide("").as_ptr());
            }
        }
        for place in ["Directory", r"Directory\Background", "Drive"] {
            RegDeleteTreeW(HKCU, wide(&format!(r"{CLASSES}\{place}\shell\PlumeFEx")).as_ptr());
            RegDeleteKeyW(HKCU, wide(&format!(r"{CLASSES}\{place}\shell\PlumeFEx")).as_ptr());
        }
        let clsid = format!(r"{CLASSES}\CLSID\{{52205fd8-5dfb-447d-801a-d0b52f2e83e1}}");
        let win_e = format!(r"{clsid}\shell\opennewwindow");
        if reg_text(&format!(r"{win_e}\command"), "").is_some_and(|c| c.to_lowercase().contains("plume-fex.exe")) {
            RegDeleteTreeW(HKCU, wide(&win_e).as_ptr());
            RegDeleteKeyW(HKCU, wide(&win_e).as_ptr());
            // les clés parentes, si elles sont vides (refusé sinon : rien d'autre n'est touché)
            RegDeleteKeyW(HKCU, wide(&format!(r"{clsid}\shell")).as_ptr());
            RegDeleteKeyW(HKCU, wide(&clsid).as_ptr());
        }
    }
}

/// Une application qui ouvrait des fichiers à la place de celles de Windows est retirée : ses types de fichiers, ses
/// Capabilities et son entrée dans RegisteredApplications s'en vont même si son `--unregister-defaults` n'a pas pu
/// tourner. Sans son ProgID, Windows revient de lui-même à ses propres applications pour ces fichiers.
fn defaults_cleanup(name: &str, key: &str, progids: &[&str]) {
    unsafe {
        RegDeleteKeyValueW(HKCU, wide(r"Software\RegisteredApplications").as_ptr(), wide(name).as_ptr());
        let caps = format!(r"{key}\Capabilities");
        RegDeleteTreeW(HKCU, wide(&caps).as_ptr());
        RegDeleteKeyW(HKCU, wide(&caps).as_ptr());
        // (les clés parentes restent : `--unregister-defaults` les retire quand elles sont vides)
        for id in progids {
            let k = format!(r"Software\Classes\{id}");
            RegDeleteTreeW(HKCU, wide(&k).as_ptr());
            RegDeleteKeyW(HKCU, wide(&k).as_ptr());
        }
    }
}

/// Where Plume Notepad replaces Windows Notepad for every account (Image File Execution Options).
const IFEO: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\notepad.exe";
/// Exit code: Plume Notepad was kept, because Windows Notepad is still replaced by it (removing it would leave
/// notepad.exe pointing at a missing file, for every account).
const NOTEPAD_STILL_ON: i32 = 6;

/// A `Debugger` value is Plume Notepad's (`"…\plume-notepad.exe" --ifeo`).
fn notepads(debugger: &str) -> bool {
    debugger.to_ascii_lowercase().contains("plume-notepad")
}

/// Plume Notepad's `Debugger` values on `key` of `hive` and on its filters (Windows 11 keeps them in subkeys): one or
/// more means Windows Notepad is replaced by Plume Notepad. Read only (HKLM in real life; tests read a key of their own).
fn notepad_debuggers(hive: isize, key: &str) -> Vec<String> {
    let text = |k: &str| reg_text_in(hive, k, "Debugger").filter(|d| notepads(d));
    let mut out: Vec<String> = text(key).into_iter().collect();
    let mut h = 0isize;
    // 0x20019: KEY_READ
    if unsafe { RegOpenKeyExW(hive, wide(key).as_ptr(), 0, 0x20019, &mut h) } != 0 {
        return out;
    }
    let mut subs = Vec::new();
    for i in 0.. {
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        let r =
            unsafe { RegEnumKeyExW(h, i, buf.as_mut_ptr(), &mut len, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
        if r != 0 {
            break;
        }
        subs.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
    unsafe { RegCloseKey(h) };
    out.extend(subs.iter().filter_map(|s| text(&format!(r"{key}\{s}"))));
    out
}

/// Windows Notepad is replaced by Plume Notepad: a `Debugger` of Plume Notepad on `key` of `hive` or on one of its filters.
fn notepad_replaced(hive: isize, key: &str) -> bool {
    !notepad_debuggers(hive, key).is_empty()
}

/// Windows Notepad is replaced by Plume Notepad on this PC.
fn notepad_on() -> bool {
    notepad_replaced(HKLM, IFEO)
}

/// Does one of these `Debugger` values start the program in `dir` (the person's folder)? Up to 1.9.0 the replacement
/// pointed there; since 2.0.0 it points at a protected copy of Plume Notepad elsewhere, which works without it. A
/// value whose program cannot be read counts as the person's (the program then stays).
fn notepad_needs_folder(debuggers: &[String], dir: &Path) -> bool {
    let key = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    debuggers.iter().any(|d| {
        let d = d.trim();
        let program = match d.strip_prefix('"') {
            Some(rest) => rest.split('"').next(),
            None => d.split(" --").next(),
        };
        program.map(str::trim).filter(|p| !p.is_empty()).and_then(|p| Path::new(p).parent().map(key)).is_none_or(|parent| parent == key(dir))
    })
}

/// Windows Notepad is replaced by Plume Notepad's program in `dir`: removing it would leave notepad.exe pointing at a
/// missing file.
fn notepad_on_in(dir: &Path) -> bool {
    notepad_needs_folder(&notepad_debuggers(HKLM, IFEO), dir)
}

/// Removes Plume Notepad's program only when Windows Notepad is no longer replaced by it. `unregister` runs Plume
/// Notepad's own `--unregister` (it asks Windows for the administrator's permission); `rewrite` puts its program
/// back first when it is missing (deleted, quarantined) so that it can. Returns true when the replacement is off.
fn notepad_off(present: bool, still_on: &dyn Fn() -> bool, rewrite: &mut dyn FnMut() -> bool, unregister: &mut dyn FnMut()) -> bool {
    if !still_on() {
        return true;
    }
    if !present && !rewrite() {
        return false;
    }
    unregister();
    !still_on()
}

/// Exit code: Plume Boost was kept, because Windows settings it had changed could not be put back (the administrator's
/// permission was refused, or one of them failed). Only Plume Boost can still do it.
const BOOST_STILL_ON: i32 = 8;

/// The answer to "Some Windows settings are still changed".
#[derive(Clone, Copy, PartialEq)]
enum StillChanged {
    TryAgain,
    RemoveAnyway,
    Keep,
}

/// Puts back what Plume Boost had changed in Windows (`undo`: true once nothing is left to put back). When it cannot,
/// the person says what to do (`ask`; None: nobody to ask). True: its program can go.
fn boost_off(undo: &mut dyn FnMut() -> bool, mut ask: Option<&mut dyn FnMut() -> StillChanged>) -> bool {
    loop {
        if undo() {
            return true;
        }
        match ask.as_mut().map_or(StillChanged::Keep, |ask| ask()) {
            StillChanged::TryAgain => {}
            StillChanged::RemoveAnyway => return true,
            StillChanged::Keep => return false,
        }
    }
}

/// Plume Boost's log (`undo.json`) still holds changes to put back.
fn changes_left(log: &str) -> bool {
    let list = log.split_once("\"entries\"").and_then(|(_, rest)| rest.trim_start().strip_prefix(':')).and_then(|v| v.trim_start().strip_prefix('['));
    list.is_some_and(|v| !v.trim_start().starts_with(']') && !v.trim().is_empty())
}

/// [`changes_left`] on this account.
fn boost_changes() -> bool {
    changes_left(&fs::read_to_string(local_appdata().join(r"Plume\Boost\undo.json")).unwrap_or_default())
}

/// Waits until `path` is gone (a program that deletes itself does it a moment after its end), at most `limit`.
fn gone_within(path: &Path, limit: Duration) -> bool {
    let until = std::time::Instant::now() + limit;
    while path.exists() {
        if std::time::Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

/// Le chargeur que Plume Music partageait avec le navigateur part avec le dernier des deux.
fn shared_loader(app: App, dir: &Path) {
    if app.key() == "music" && !App::Web.installed(dir) {
        let _ = fs::remove_file(dir.join("WebView2Loader.dll"));
    }
}

/// The Run key of the person's account, and Windows' on/off marks of its values.
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// An app removed no longer starts with Windows: the value named after it in the Run key (written by its own switch,
/// by Plume Suite or, in 1.9.0, by Plume Task's "Add a Plume app": `crates/plume-update/src/startup.rs`) goes, when it starts
/// that app's program; then Windows' on/off mark of it, once no such value is left. `run` and `approved`: the keys
/// (tests give keys of their own).
fn start_cleanup(run: &str, approved: &str, name: &str, exe: &str) {
    if reg_text(run, name).is_some_and(|c| c.to_lowercase().contains(&exe.to_lowercase())) {
        unsafe { RegDeleteKeyValueW(HKCU, wide(run).as_ptr(), wide(name).as_ptr()) };
    }
    if reg_text(run, name).is_none() {
        unsafe { RegDeleteKeyValueW(HKCU, wide(approved).as_ptr(), wide(name).as_ptr()) };
    }
}

/// What an app left in Windows, removed after its program (and even without it: [`uninstall`]). Plume FEx parti :
/// les dossiers et Win+E reviennent à coup sûr à l'Explorateur de Windows ; de même, les photos, la musique, les PDF
/// reviennent aux applications de Windows ; « Convertir avec Plume » quitte le menu du clic droit.
fn cleanups(app: App) {
    let exe = app.exe(Path::new(""));
    start_cleanup(RUN, RUN_APPROVED, app.name(), &exe.to_string_lossy());
    if app.key() == "fex" {
        fex_cleanup();
    }
    if app.key() == "convert" {
        unsafe { RegDeleteTreeW(HKCU, wide(r"Software\Classes\*\shell\PlumeConvert").as_ptr()) };
    }
    if let Some((_, name, key, progids)) = DEFAULTS.iter().find(|d| d.0 == app.key()) {
        defaults_cleanup(name, key, progids);
    }
}

/// The Start menu's programs folder of this account (the sandbox's when APPDATA is moved, like Plume Web's own).
fn start_menu() -> PathBuf {
    env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(local_appdata).join(r"Microsoft\Windows\Start Menu\Programs")
}

/// This account's desktop folder, as Windows keeps it.
fn desktop() -> Option<PathBuf> {
    let mut buf = vec![0u16; 1024];
    let mut bytes = (buf.len() * 2) as u32;
    // RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ: %USERPROFILE%\Desktop, expanded
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders");
    let r = unsafe { RegGetValueW(HKCU, key.as_ptr(), wide("Desktop").as_ptr(), 0x2 | 0x4, std::ptr::null_mut(), buf.as_mut_ptr(), &mut bytes) };
    (r == 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..(bytes as usize / 2).min(buf.len())]).trim_end_matches('\0')))
}

/// Plume Web's ProgID and the files it is offered for in "Open with" (apps/web/src/defbrowser.rs).
const WEB_PROGID: &str = "PlumeHTML";
const WEB_FILES: [&str; 5] = [".htm", ".html", ".shtml", ".xht", ".xhtml"];

/// Plume Web removed while its program was already gone (deleted, quarantined): what its own `--uninstall` undoes
/// (apps/web/src/setup.rs, defbrowser.rs) goes anyway, so that Windows no longer offers a browser that is not there.
/// Plume Web's entries only: its Start menu and desktop shortcuts, its browser registration, its "Open with" entries,
/// and its own Settings › Apps entry (named "Plume Web": with Plume Suite the same key is the suite's, and stays).
/// `root`: prefix of the keys under HKCU ("" in real life; tests give a key of their own).
fn web_cleanup(root: &str, start_menu: &Path, desktop: Option<&Path>, suite: bool) {
    for name in ["Plume Web.lnk", "Plume.lnk"] {
        let _ = fs::remove_file(start_menu.join(name));
        if let Some(d) = desktop {
            let _ = fs::remove_file(d.join(name));
        }
    }
    let k = |key: &str| wide(&format!("{root}{key}"));
    let client = r"Software\Clients\StartMenuInternet\Plume";
    unsafe {
        for key in [r"Software\Classes\PlumeHTML", client] {
            RegDeleteTreeW(HKCU, k(key).as_ptr());
            RegDeleteKeyW(HKCU, k(key).as_ptr());
        }
        let registered = format!(r"{root}Software\RegisteredApplications");
        if reg_text(&registered, "Plume").is_some_and(|v| v.eq_ignore_ascii_case(&format!(r"{client}\Capabilities"))) {
            RegDeleteKeyValueW(HKCU, wide(&registered).as_ptr(), wide("Plume").as_ptr());
        }
        for f in WEB_FILES {
            RegDeleteKeyValueW(HKCU, k(&format!(r"Software\Classes\{f}\OpenWithProgids")).as_ptr(), wide(WEB_PROGID).as_ptr());
        }
        let entry = format!(r"{root}Software\Microsoft\Windows\CurrentVersion\Uninstall\Plume");
        if !suite && reg_text(&entry, "DisplayName").is_some_and(|n| n == "Plume Web") {
            RegDeleteTreeW(HKCU, wide(&entry).as_ptr());
            RegDeleteKeyW(HKCU, wide(&entry).as_ptr());
        }
    }
}

/// The suite removed while its own program was missing and could not be written back: what `plume-suite.exe
/// --unregister` undoes (apps/suite/src/apps.rs) goes anyway: its entry in Settings › Apps (the one named "Plume
/// Suite"), its start with Windows, and the shortcuts. `root`: as in [`web_cleanup`].
fn suite_cleanup(root: &str, start_menu: &Path, desktop: Option<&Path>) {
    for name in std::iter::once("Plume Suite").chain(apps().map(App::name)) {
        for folder in std::iter::once(start_menu).chain(desktop) {
            let _ = fs::remove_file(folder.join(format!("{name}.lnk")));
        }
    }
    start_cleanup(&format!("{root}{RUN}"), &format!("{root}{RUN_APPROVED}"), "Plume Suite", "plume-suite.exe");
    let entry = format!(r"{root}Software\Microsoft\Windows\CurrentVersion\Uninstall\Plume");
    if reg_text(&entry, "DisplayName").is_some_and(|n| n == "Plume Suite") {
        unsafe {
            RegDeleteTreeW(HKCU, wide(&entry).as_ptr());
            RegDeleteKeyW(HKCU, wide(&entry).as_ptr());
        }
    }
}

/// The files Plume writes in the programs folder: the programs this installer carries or ever carried (Plume Mail
/// included), the font and its licence, the WebView2 loader, the kept installer and the one of the version before
/// (Plume Suite's Settings › Repair).
fn program_names() -> Vec<&'static str> {
    let mut out =
        vec!["plume-suite.exe", "plume.exe", "WebView2Loader.dll", "InterVariable.ttf", "InterVariable-OFL.txt", "PlumeSetup.exe", "PlumeSetup.previous.exe"];
    out.extend(ONES.iter().map(|o| o.exe));
    out
}

/// Is `name` one of Plume's files in the programs folder: one of [`program_names`], or what writing one leaves
/// behind (`.new` while written, `.old`…`.old9` set aside while it ran: [`write_file`]; `.download` while Plume
/// Suite writes an installer: apps/suite/src/pages/repair_core.rs)?
fn plumes(name: &str) -> bool {
    program_names().iter().any(|own| {
        if own.eq_ignore_ascii_case(name) {
            return true;
        }
        let stem = Path::new(own).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        name.len() > stem.len() + 1
            && name.is_char_boundary(stem.len())
            && name[..stem.len()].eq_ignore_ascii_case(&stem)
            && name[stem.len()..].starts_with('.')
            && {
                let ext = name[stem.len() + 1..].to_ascii_lowercase();
                matches!(ext.as_str(), "new" | "old" | "download") || (ext.len() == 4 && ext.starts_with("old") && ext.as_bytes()[3].is_ascii_digit())
            }
    })
}

/// Removes Plume's files from the programs folder `dir`, then the folder if nothing else is in it. Files and
/// folders that are not Plume's stay. Returns the names of Plume's files still there (open: this installer).
fn remove_programs(dir: &Path) -> Vec<String> {
    let mut left = Vec::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !e.file_type().is_ok_and(|t| t.is_file()) || !plumes(&name) {
            continue;
        }
        // a program that just quit may hold its file a moment
        let gone = (0..10).any(|_| {
            if fs::remove_file(e.path()).is_ok() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            false
        });
        if !gone {
            left.push(name);
        }
    }
    let _ = fs::remove_dir(dir);
    left
}

/// What cmd runs from the folder above the programs one, once this installer has exited: deletes `left` (names
/// of [`plumes`] only: letters, digits, dots and dashes, nothing cmd would expand), then removes the folder if it
/// is empty. No path is written in the command: cmd works in the parent folder and names the folder "Plume".
fn leftover_command(left: &[String]) -> String {
    let names: Vec<String> = left.iter().filter(|n| plumes(n)).map(|n| format!("\"Plume\\{n}\"")).collect();
    let del = if names.is_empty() { String::new() } else { format!(" & del /f /q {}", names.join(" ")) };
    format!("/c ping -n 3 127.0.0.1 >nul{del} & rmdir \"Plume\"")
}

/// What updates left of an app that is removed (its versions set aside while it ran, a new one not put in place): gone
/// with it, so that nothing brings it back.
fn clear_asides(app: App, dir: &Path) {
    let exe = app.exe(dir);
    for ext in ["new".to_string(), "old".to_string()].into_iter().chain((1..10).map(|n| format!("old{n}"))) {
        let _ = fs::remove_file(exe.with_extension(ext));
    }
}

/// Retire une application. Rend un code de sortie (0 : retirée). `ask`: the person can answer a question, even when the
/// rest is `quiet` (the whole suite is being removed).
fn uninstall(app: App, dir: &Path, quiet: bool, ask: bool, t: &Strings) -> i32 {
    // Windows Notepad still replaced by Plume Notepad: its program stays until the replacement is off
    if app.key() == "notepad" && !sandbox() {
        let present = app.installed(dir);
        // (since 2.0.0 the replacement starts a protected copy elsewhere, which works without this program)
        let off = notepad_off(present, &|| notepad_on_in(dir), &mut || app.write(dir, &mut unpacker()).is_ok() && app.installed(dir), &mut || {
            run_within(&app.exe(dir), &["--unregister"], UNDO_LIMIT);
        });
        if !off {
            if !quiet {
                alert(t.notepad_still_on, 0x30);
            }
            return NOTEPAD_STILL_ON;
        }
        // (a program written back only for this is removed below like an installed one)
    }
    let mut still_changed = || match desk::ask(t.boost_title, t.boost_text, &[t.try_again, t.boost_anyway, t.cancel], 0, true) {
        Some(0) => StillChanged::TryAgain,
        Some(1) => StillChanged::RemoveAnyway,
        _ => StillChanged::Keep,
    };
    // Plume Boost missing (deleted, quarantined) with Windows settings still to put back: written back first, to do it
    if app.key() == "boost" && !sandbox() && !app.installed(dir) && boost_changes() {
        let mut back = || app.write(dir, &mut unpacker()).is_ok() && app.installed(dir);
        // (nobody to ask: its program is gone already, there is nothing to keep)
        if !boost_off(&mut back, ask.then_some(&mut still_changed)) && ask {
            return BOOST_STILL_ON;
        }
    }
    if !app.installed(dir) {
        // the program is already gone (deleted, quarantined): what it had set up in Windows goes anyway
        clear_asides(app, dir);
        if let App::One(_) = app {
            shared_loader(app, dir);
        }
        if !sandbox() {
            cleanups(app);
            if app == App::Web {
                web_cleanup("", &start_menu(), desktop().as_deref(), dir.join("plume-suite.exe").is_file());
            }
            if app.key() == "notepad" && !quiet && notepad_on() {
                alert(t.notepad_protected, 0x30);
            }
        }
        return 0;
    }
    match app {
        // le navigateur a sa propre désinstallation (navigateur par défaut, raccourci, données à garder ou non)
        App::Web => {
            if sandbox() {
                let _ = fs::remove_file(App::Web.exe(dir));
                // (Plume Music se sert du même chargeur : il reste tant que Music est là)
                if !dir.join("plume-music.exe").is_file() {
                    let _ = fs::remove_file(dir.join("WebView2Loader.dll"));
                }
                return 0;
            }
            let code = run(&App::Web.exe(dir), if quiet { &["--uninstall", "--quiet"] } else { &["--uninstall"] });
            if code != 0 {
                return code;
            }
            // it deletes its files a moment after its end: only then is it removed, for the card of Plume Suite and for
            // whoever installs it again at once
            if !gone_within(&app.exe(dir), Duration::from_secs(6)) && fs::remove_file(app.exe(dir)).is_ok() && !dir.join("plume-music.exe").is_file() {
                let _ = fs::remove_file(dir.join("WebView2Loader.dll"));
            }
            clear_asides(app, dir);
            cleanups(app);
        }
        App::One(i) => {
            // open in a window: asked to close here, rather than sent back to try again
            let exe = ONES[i].exe.trim_end_matches(".exe");
            let its = |f: &str| f.rsplit_once('.').is_some_and(|(stem, _)| stem == exe);
            if !quiet && !close_apps(dir, t.uninstall_open_title, t.uninstall_open, t.cancel, t, &its) {
                return 4;
            }
            // Plume FEx rend les dossiers à l'Explorateur ; celles qui tournent près de l'horloge quittent et ne
            // démarrent plus avec Windows ; Plume Media n'est plus proposé dans « Ouvrir avec »
            // Celles qui ouvraient des fichiers à la place de Windows les lui rendent d'abord.
            let defaults = DEFAULTS.iter().find(|d| d.0 == app.key());
            if defaults.is_some() && !sandbox() {
                run_within(&app.exe(dir), &["--unregister-defaults"], UNDO_LIMIT);
            }
            if app.key() == "boost" && !sandbox() {
                // (-1: it could not run; that keeps it here only if it has something to put back)
                let mut undo = || match run_within(&app.exe(dir), &[ONES[i].unregister], UNDO_LIMIT) {
                    -1 => !boost_changes(),
                    code => code == 0,
                };
                if !boost_off(&mut undo, ask.then_some(&mut still_changed)) {
                    return BOOST_STILL_ON;
                }
            } else if !ONES[i].unregister.is_empty() && !sandbox() {
                run_within(&app.exe(dir), &[ONES[i].unregister], UNDO_LIMIT);
            }
            if app.key() == "fex" && !sandbox() {
                fex_cleanup();
            }
            // « Convertir avec Plume » dans le menu du clic droit de l'Explorateur
            if app.key() == "convert" && !sandbox() {
                unsafe { RegDeleteTreeW(HKCU, wide(r"Software\Classes\*\shell\PlumeConvert").as_ptr()) };
            }
            // le programme qui vient de quitter peut tenir son fichier quelques instants
            let removed = (0..20).any(|_| {
                if fs::remove_file(app.exe(dir)).is_ok() {
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(150));
                false
            });
            if !removed {
                if !quiet {
                    alert(&t.close_app.replace("{app}", app.name()), 0x30);
                }
                return 4;
            }
            clear_asides(app, dir);
            shared_loader(app, dir);
            if !sandbox() {
                cleanups(app);
            }
            // removed, but Windows Notepad still starts Plume Notepad's protected copy (the administrator's
            // permission to switch it off was not given)
            if app.key() == "notepad" && !quiet && !sandbox() && notepad_on() {
                alert(t.notepad_protected, 0x30);
            }
        }
    }
    if dir.join("plume-suite.exe").is_file() && !sandbox() {
        run(&dir.join("plume-suite.exe"), &["--register"]);
    }
    0
}

/// Writes a program of the folder again when it is missing.
fn write_back(dir: &Path, name: &str) -> io::Result<()> {
    if !dir.join(name).is_file() {
        fs::create_dir_all(dir)?;
        put(dir, name, &mut unpacker())?;
    }
    Ok(())
}

/// The apps in the order the suite removes them. Plume Web comes last when Plume Suite's program could be neither found
/// nor written back: its own removal then takes itself for the only one in the folder, and the others must have undone
/// what they set up in Windows by then.
fn removal_order(dir: &Path) -> Vec<App> {
    let mut v: Vec<App> = apps().collect();
    if !dir.join("plume-suite.exe").is_file() {
        v.sort_by_key(|a| *a == App::Web);
    }
    v
}

/// Retire toute la suite (Paramètres › Applications › Plume Suite › Désinstaller). Les données restent.
fn uninstall_all(dir: &Path, quiet: bool, t: &Strings) -> i32 {
    if !quiet && !alert(t.uninstall_ask, 0x24 | 0x100) {
        return 1;
    }
    // Plume Suite's own window holds its program, and could install again meanwhile: it closes first. Its apps too,
    // all at once rather than one failure after the other (without a window to ask in, they are left to say so)
    if !quiet && !close_apps(dir, t.uninstall_open_title, t.uninstall_open, t.cancel, t, &|_| true) {
        return 1;
    }
    let hub = || desk::running(dir).into_iter().filter(|r| r.file.starts_with("plume-suite.")).collect::<Vec<_>>();
    desk::close(hub(), Duration::from_secs(5));
    // its program missing (deleted, quarantined): written back, as only it undoes what it set up in Windows, and as
    // Plume Web's own removal looks for it to know that it is not alone in the folder
    let _ = write_back(dir, "plume-suite.exe");
    for app in removal_order(dir) {
        let code = uninstall(app, dir, true, !quiet, t);
        if code != 0 {
            // (Plume Boost kept: the person has just chosen it)
            if !quiet && code != BOOST_STILL_ON {
                if code == NOTEPAD_STILL_ON {
                    alert(t.notepad_still_on, 0x30);
                } else {
                    alert(&t.close_then_uninstall.replace("{app}", app.name()), 0x30);
                }
            }
            return code;
        }
    }
    if !sandbox() && run(&dir.join("plume-suite.exe"), &["--unregister"]) != 0 {
        suite_cleanup("", &start_menu(), desktop().as_deref());
    }
    // (one that waits, without a window, for the right moment after Windows started)
    desk::end_hidden(&hub());
    // les installeurs téléchargés par les mises à jour ne sont pas des données : ils partent avec les programmes
    let _ = fs::remove_dir_all(local_appdata().join(r"Plume\Suite\updates"));
    // de même pour les outils téléchargés (yt-dlp, FFmpeg) que partageaient Plume Web, Music, Convert et Cut : tant
    // que l'une d'elles restait, Plume Web les laissait (elle part la première)
    let _ = fs::remove_dir_all(local_appdata().join(r"Plume\tools"));
    // Plume's files only, and the folder if nothing else is left in it; what is still open (this installer, which
    // runs from the folder) goes a moment after, through cmd
    let left = remove_programs(dir);
    if !quiet {
        if !sandbox() && notepad_on() {
            alert(t.notepad_protected, 0x30);
        }
        alert(t.uninstalled, 0x40);
    }
    // last: it waits only a moment, and this program must have ended by then (not be showing its last message)
    if !left.is_empty()
        && let Some(parent) = dir.parent()
    {
        let _ = Command::new("cmd").raw_arg(leftover_command(&left)).current_dir(parent).creation_flags(NO_WINDOW).spawn();
    }
    0
}

/// `--list` : la version et chaque fichier de `entries` (nom, taille, SHA-256 du contenu décompressé et vérifié), en
/// JSON. Rend aussi vrai si tout est intact ; un fichier abîmé a `"sha256":null`.
fn listing(entries: &[payload::Entry], files: &mut Payload) -> (String, bool) {
    let mut intact = true;
    let mut lines = Vec::with_capacity(entries.len());
    // dans l'ordre du flux : une seule lecture, du début à la fin
    for e in entries {
        let sha = match files.get(e.name) {
            Ok(bytes) => format!("\"{}\"", sha256::hex(bytes)),
            Err(_) => {
                intact = false;
                "null".to_string()
            }
        };
        // a program's own version (its version information, read by build.rs): "x.y.z", digits and dots only
        let version = carried_version(e.name).map(|v| format!(",\"version\":\"{v}\"")).unwrap_or_default();
        // (des noms de fichiers simples, écrits par build.rs : rien à échapper)
        lines.push(format!("{{\"name\":\"{}\",\"size\":{},\"sha256\":{sha}{version}}}", e.name.replace(['"', '\\'], "_"), e.size));
    }
    (format!("{{\"version\":\"{VERSION}\",\"intact\":{intact},\"files\":[{}]}}\n", lines.join(",")), intact)
}

/// The version of a program this installer carries (build.rs read it from its version information).
fn carried_version(name: &str) -> Option<&'static str> {
    VERSIONS.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| *v)
}

/// The program in the folder is not this installer's: another version, or not even its size.
fn other_program(dir: &Path, name: &str) -> bool {
    let path = dir.join(name);
    let size = FILES.iter().find(|f| f.name.eq_ignore_ascii_case(name)).map(|f| f.size as u64);
    fs::metadata(&path).ok().map(|m| m.len()) != size || desk::version_of(&path).as_deref() != carried_version(name)
}

/// `--update [app…]`: None, everything installed; else these apps only. Err: a name that is no app of the suite
/// (nothing is written then). An app of the suite this installer does not carry (Plume Mail left out) is skipped.
fn update_keys(args: &[String]) -> Result<Option<Vec<App>>, String> {
    let Some(at) = args.iter().position(|a| a == "--update") else { return Ok(None) };
    let names: Vec<&String> = args[at + 1..].iter().take_while(|a| !a.starts_with('-') && !a.starts_with('/')).collect();
    if names.is_empty() {
        return Ok(None);
    }
    let mut out = Vec::new();
    for n in names {
        match App::parse(n) {
            Some(app) => out.push(app),
            None if ONES.iter().any(|o| o.key == n.as_str()) => {}
            None => return Err(format!("{n} is not an app of Plume Suite")),
        }
    }
    Ok(Some(out))
}

/// Whether this run writes `app`'s files: the app asked for (`--install`) and the ones it needs; on an update or a
/// new install of the suite, the apps installed (all of them, or those of `--update <app>…`). An update never
/// installs an app that is not there.
fn writes(app: App, installed: bool, only: Option<&[App]>, install: Option<App>) -> bool {
    let needed = install.is_some_and(|i| i.needs().contains(&app.key()));
    install == Some(app) || needed || (installed && only.is_none_or(|o| o.contains(&app)))
}

/// Ce que `--repair` sait réécrire : `suite`, `font`, ou la clé d'une application que porte cet installeur.
fn repairable(what: &str) -> bool {
    matches!(what, "suite" | "font") || App::parse(what).is_some()
}

/// `--repair <quoi>…` : réécrit ces fichiers seulement (un fichier identique n'est pas touché), comme une installation.
/// Les autres fichiers du dossier, même différents (un build d'essai mis là exprès), restent tels quels.
fn repair(dir: &Path, what: &[String], files: &mut Payload) -> io::Result<Put> {
    if let Some(bad) = what.iter().find(|w| !repairable(w)) {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("{bad} is not in this installer")));
    }
    fs::create_dir_all(dir)?;
    let mut done = Put::Same;
    for w in what {
        done = done.max(match w.as_str() {
            "suite" => put(dir, "plume-suite.exe", files)?,
            "font" => put(dir, "InterVariable.ttf", files)?.max(put(dir, "InterVariable-OFL.txt", files)?),
            key => match App::parse(key) {
                Some(app) => app.write(dir, files)?,
                None => Put::Same,
            },
        });
    }
    Ok(done)
}

/// The version installed in `dir`, when it is newer than this installer's: Plume Suite's (its kept installer says it),
/// else the one of its own program.
fn newer_installed(dir: &Path) -> Option<String> {
    let suite = desk::version_of(&dir.join("PlumeSetup.exe")).filter(|v| desk::newer(v, VERSION));
    suite.or_else(|| desk::version_of(&dir.join("plume-suite.exe")).filter(|v| carried_version("plume-suite.exe").is_some_and(|c| desk::newer(v, c))))
}

/// This very version is installed already: running the installer again is for repairing it.
fn same_installed(dir: &Path) -> bool {
    desk::version_of(&dir.join("PlumeSetup.exe")).as_deref() == Some(VERSION)
        && desk::version_of(&dir.join("plume-suite.exe")).as_deref() == carried_version("plume-suite.exe")
}

/// The apps to repair: those installed, and those whose program is gone (deleted, put in quarantine) while their
/// shortcut is still in the Start menu (`menu`): removing an app from Plume Suite removes both.
fn to_repair(dir: &Path, menu: &Path) -> Vec<App> {
    apps()
        .filter(|a| a.installed(dir) || menu.join(format!("{}.lnk", a.name())).is_file())
        .filter(|a| carried(&a.exe(Path::new("")).to_string_lossy()))
        .collect()
}

/// What a silent installation answers: 0, everything is done; 2, an app was not written; 3, a shortcut or the entry in
/// Windows' settings was not. A Plume Suite from before 2.0.0 takes anything but 0 for an update that did not happen,
/// and would stay on its old program although the new one is in place: it is told 0, and the new Plume Suite, which
/// opens next, says what is missing (`report.rs`).
fn exit_code(update: bool, before: Option<&str>, written: bool, registered: bool) -> i32 {
    if update && before.is_some_and(|v| desk::newer("2.0.0", v)) {
        return 0;
    }
    match (written, registered) {
        (false, _) => 2,
        (true, false) => 3,
        (true, true) => 0,
    }
}

fn main() {
    // run from Downloads: the DLLs Windows loads later on (for its dialogs…) come from System32 only, never from the
    // folder of this program, where any download could sit
    unsafe { SetDefaultDllDirectories(0x800) }; // LOAD_LIBRARY_SEARCH_SYSTEM32
    let args: Vec<String> = env::args().skip(1).map(|a| a.to_lowercase()).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    let after = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).and_then(|a| App::parse(a));
    let t = i18n::strings(i18n::Lang::system());
    let dir = local_appdata().join(r"Programs\Plume");
    let quiet = has("--quiet") || has("/s");

    // Réglages › Réparer de Plume Suite : jamais de fenêtre, le code de sortie dit tout (5 : cet installeur est abîmé)
    if has("--list") {
        let (json, intact) = listing(&FILES, &mut unpacker());
        let _ = io::Write::write_all(&mut io::stdout(), json.as_bytes());
        std::process::exit(if intact { 0 } else { 5 });
    }
    // everything below writes in the folder: one installer at a time (one more click, an update asked by an app)
    let silent = quiet || ["--update", "--install", "--repair"].iter().any(|f| has(f));
    if !desk::lock(&place::lock_name(&dir), Duration::from_secs(if silent { 120 } else { 10 })) {
        if !silent {
            alert(t.already_running, 0x40);
        }
        std::process::exit(7);
    }
    // what a power cut left half done: every program back in its place first
    place::recover(&dir, program_names());

    if has("--uninstall-all") {
        std::process::exit(uninstall_all(&dir, quiet, t));
    }
    if has("--uninstall") {
        let Some(app) = after("--uninstall") else { std::process::exit(2) };
        std::process::exit(uninstall(app, &dir, quiet, !quiet, t));
    }

    if let Some(at) = args.iter().position(|a| a == "--repair") {
        let what: Vec<String> = args[at + 1..].iter().take_while(|a| !a.starts_with('-') && !a.starts_with('/')).cloned().collect();
        let mut files = unpacker();
        let written = repair(&dir, &what, &mut files);
        drop(files);
        std::process::exit(match written {
            Err(e) if e.kind() == io::ErrorKind::InvalidData => 5,
            Err(_) => 2,
            // raccourcis et entrée de Paramètres › Applications, comme après une mise à jour
            Ok(_) => {
                if register(&dir, false) {
                    0
                } else {
                    3
                }
            }
        });
    }

    let update = has("--update");
    let install = after("--install");
    // une application inconnue, ou qui n'est pas dans cette version
    if has("--install") && install.is_none() {
        std::process::exit(2);
    }
    let Ok(only) = update_keys(&args) else { std::process::exit(2) };
    let first = !dir.join("plume-suite.exe").is_file();
    // started by a person, who can be asked
    let person = !(quiet || update || install.is_some());
    let open_suite = || {
        let _ = Command::new(dir.join("plume-suite.exe")).current_dir(&dir).spawn();
    };
    let mut repairing = false;
    if person && !first {
        if let Some(installed) = newer_installed(&dir) {
            let text = t.older.replace("{installed}", &installed).replace("{version}", VERSION);
            if desk::ask(t.older_title, &text, &[t.older_yes, t.cancel], 1, true) != Some(0) {
                std::process::exit(1);
            }
        } else if same_installed(&dir) {
            match desk::ask(&t.same_title.replace("{version}", VERSION), t.same, &[t.repair, t.open_suite], 1, false) {
                Some(0) => repairing = true,
                Some(_) => return open_suite(),
                None => std::process::exit(1),
            }
        }
        // (the apps already at this installer's version have nothing to close for)
        let old = |f: &str| {
            let exe = format!("{}.exe", f.rsplit_once('.').map_or(f, |x| x.0));
            carried(&exe) && (repairing || !f.ends_with(".exe") || other_program(&dir, &exe))
        };
        close_apps(&dir, t.open_title, t.open, t.leave_open, t, &old);
    }
    // Plume Suite, puis les applications déjà installées (une mise à jour les prend toutes), puis celle demandée et
    // celles dont elle a besoin (Plume Boost garde ses réglages avec Plume Backup)
    let list: Vec<App> =
        if repairing { to_repair(&dir, &start_menu()) } else { apps().filter(|&a| writes(a, a.installed(&dir), only.as_deref(), install)).collect() };
    // (one app installed from its card: Plume Suite sees the result itself)
    let told = install.is_none();
    if told {
        let plan: Vec<&str> = std::iter::once("suite").chain(list.iter().map(|a| a.key())).collect();
        report::write(&suite_data(), VERSION, &plan, &[]);
    }
    let mut files = unpacker();
    let lines = write_all(&dir, &list, &mut files);
    // la mémoire des programmes décompressés est rendue avant d'enregistrer et d'ouvrir les applications
    drop(files);
    if told {
        report::write(&suite_data(), VERSION, &[], &lines);
    }
    let failed: Vec<(&str, &io::Error)> = lines.iter().filter_map(|l| l.done.as_ref().err().map(|e| (l.name, e))).collect();
    // without Plume Suite itself nothing was installed: its shortcuts and the rest stay as they were
    if lines[0].done.is_err() {
        if person {
            alert(&t.install_failed.replace("{error}", &why(failed[0].1, t)), 0x10);
        }
        std::process::exit(2);
    }
    let desktop = first && !update && install.is_none() && !has("--no-desktop");
    let registered = register(&dir, desktop);
    // Plume FEx qu'on vient d'installer ouvre les dossiers et Win+E (son menu, ou son retrait, le défait)
    if let Some(app) = install.filter(|a| a.key() == "fex" && a.installed(&dir) && !sandbox()) {
        run(&app.exe(&dir), &["--make-default"]);
    }
    // sans fenêtre (Plume Suite, winget…), le code de sortie seul dit si tout s'est bien passé : 2, une application n'a
    // pas pu être écrite ; 3, tout est installé mais sans raccourci ou sans entrée de Paramètres › Applications
    if !person {
        std::process::exit(exit_code(update, lines[0].was.as_deref(), failed.is_empty(), registered));
    }
    if let Some((_, e)) = failed.first() {
        let apps = failed.iter().map(|f| f.0).collect::<Vec<_>>().join(", ");
        alert(&t.partly.replace("{apps}", &apps).replace("{error}", &why(e, t)), 0x30);
    } else if repairing {
        let fixed: Vec<&str> = lines.iter().filter(|l| !matches!(l.done, Ok(Put::Same))).map(|l| l.name).collect();
        alert(&if fixed.is_empty() { t.repaired_none.to_string() } else { t.repaired.replace("{apps}", &fixed.join(", ")) }, 0x40);
    } else if lines.iter().any(|l| matches!(l.done, Ok(Put::Open))) {
        alert(&t.installed.replace("{version}", VERSION), 0x40);
    }
    open_suite();
}

#[cfg(test)]
mod tests {
    use super::*;
    use payload::{Entry, crc32};

    /// Des fichiers qui ressemblent aux vrais : du code x86 (appels E8), du texte, du bruit, un fichier vide.
    fn sample() -> Vec<(String, Vec<u8>)> {
        let mut seed = 0x1234_5678_u32;
        let mut noise = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as u8
        };
        let code: Vec<u8> = (0..300_000).map(|i| if i % 7 == 0 { 0xE8 } else { (i * 31 % 251) as u8 }).collect();
        let text = "Plume Suite, Plume Web, Plume FEx. ".repeat(4000).into_bytes();
        let random: Vec<u8> = (0..70_000).map(|_| noise()).collect();
        let mut code2 = code.clone();
        code2[1000] ^= 0xFF;
        vec![("a.exe".into(), code), ("empty.txt".into(), Vec::new()), ("b.txt".into(), text), ("c.bin".into(), random), ("d.exe".into(), code2)]
    }

    fn table(p: &pack::Packed) -> Vec<Entry> {
        p.table
            .iter()
            .map(|(name, offset, size, crc)| Entry { name: Box::leak(name.clone().into_boxed_str()), offset: *offset, size: *size, crc: *crc })
            .collect()
    }

    #[test]
    fn what_a_silent_installation_answers() {
        for update in [true, false] {
            for before in [None, Some("2.0.0"), Some("2.4.0"), Some("10.0.0")] {
                assert_eq!(exit_code(update, before, true, true), 0);
                assert_eq!(exit_code(update, before, false, true), 2);
                assert_eq!(exit_code(update, before, true, false), 3);
            }
        }
        // asked by Plume Suite 1.9.0: Plume Suite itself is in place, it opens the new one
        assert_eq!(exit_code(true, Some("1.9.0"), false, false), 0);
        assert_eq!(exit_code(false, Some("1.9.0"), false, true), 2);
    }

    /// The installer's apps are the suite's: same names and programs as the one table of who starts how (the
    /// values Plume Suite and the apps write in the Run key, Plume Task too in 1.9.0, and the ones [`start_cleanup`]
    /// removes).
    #[test]
    fn the_apps_are_the_ones_of_the_start_table() {
        let table = include_str!("../../crates/plume-update/src/startup.rs");
        for app in apps() {
            let exe = app.exe(Path::new(""));
            let line = format!("s(\"{}\", \"{}\", \"{}\",", app.key(), app.name(), exe.display());
            assert!(table.contains(&line), "{line}");
        }
        // (Plume Suite, plus each app)
        assert_eq!(table.matches("\n    s(\"").count(), ONES.len() + 2);
    }

    /// After an app is removed, no value named after it is left in the Run key, for every app (its own start, or
    /// one added in Plume Suite or, in 1.9.0, Plume Task, turned off or not); the person's other programs, and a value of that name that
    /// starts something else, stay.
    #[test]
    fn a_removed_app_leaves_no_start_with_windows() {
        let root = format!(r"Software\PlumeSetupUnitTestRun{}", std::process::id());
        let (run, approved) = (format!(r"{root}\Run"), format!(r"{root}\Approved"));
        let set = |key: &str, name: &str, data: &[u8], kind: u32| {
            let k = wide(key);
            let mut h = 0isize;
            // RegCreateKeyExW + RegSetValueExW (only this test's key)
            #[link(name = "advapi32", kind = "raw-dylib")]
            unsafe extern "system" {
                fn RegCreateKeyExW(k: isize, s: *const u16, r: u32, c: *const u16, o: u32, a: u32, sa: *const u8, out: *mut isize, d: *mut u32) -> i32;
                fn RegSetValueExW(k: isize, n: *const u16, r: u32, t: u32, d: *const u8, l: u32) -> i32;
            }
            unsafe {
                assert_eq!(RegCreateKeyExW(HKCU, k.as_ptr(), 0, std::ptr::null(), 0, 0x2, std::ptr::null(), &mut h, std::ptr::null_mut()), 0);
                assert_eq!(RegSetValueExW(h, wide(name).as_ptr(), 0, kind, data.as_ptr(), data.len() as u32), 0);
                RegCloseKey(h);
            }
        };
        let sz = |s: &str| wide(s).iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>();
        let dir = r"C:\Users\Ana\AppData\Local\Programs\Plume";
        for (k, app) in apps().enumerate() {
            let exe = app.exe(Path::new(dir)).display().to_string();
            // its own `--background`, or the window added in Plume Suite (or Plume Task in 1.9.0); every other one turned off in Windows
            let cmd = if k % 2 == 0 { format!("\"{exe}\" --background") } else { format!("\"{exe}\"") };
            set(&run, app.name(), &sz(&cmd), 1);
            if k % 3 == 0 {
                set(&approved, app.name(), &[3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8], 3);
            }
        }
        set(&run, "Other program", &sz(r#""C:\Tools\other.exe""#), 1);
        set(&run, "Plume Drop helper", &sz(r#""C:\Tools\plume-drop.exe""#), 1);
        for app in apps() {
            start_cleanup(&run, &approved, app.name(), &app.exe(Path::new("")).to_string_lossy());
        }
        let left = |key: &str, name: &str| {
            reg_text(key, name).is_some() || {
                let mut h = 0isize;
                let opened = unsafe { RegOpenKeyExW(HKCU, wide(key).as_ptr(), 0, 0x20019, &mut h) } == 0;
                #[link(name = "advapi32", kind = "raw-dylib")]
                unsafe extern "system" {
                    fn RegQueryValueExW(k: isize, n: *const u16, r: *mut u32, t: *mut u32, d: *mut u8, l: *mut u32) -> i32;
                }
                let found = opened
                    && unsafe {
                        RegQueryValueExW(h, wide(name).as_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut())
                    } == 0;
                if opened {
                    unsafe { RegCloseKey(h) };
                }
                found
            }
        };
        let mut wrong = Vec::new();
        for app in apps() {
            if left(&run, app.name()) || left(&approved, app.name()) {
                wrong.push(app.name());
            }
        }
        let others = (reg_text(&run, "Other program"), reg_text(&run, "Plume Drop helper"));
        // a value of an app's name that starts something else is the person's own: it stays
        set(&run, "Plume Music", &sz(r#""C:\Tools\my-player.exe""#), 1);
        start_cleanup(&run, &approved, "Plume Music", "plume-music.exe");
        let kept = reg_text(&run, "Plume Music");
        unsafe {
            RegDeleteTreeW(HKCU, wide(&root).as_ptr());
            RegDeleteKeyW(HKCU, wide(&root).as_ptr());
        }
        assert!(wrong.is_empty(), "left: {wrong:?}");
        assert!(others.0.is_some() && others.1.is_some(), "{others:?}");
        assert_eq!(kept.as_deref(), Some(r#""C:\Tools\my-player.exe""#));
    }

    #[test]
    fn crc32_matches_the_standard() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn unpacks_each_file_in_any_order_and_only_as_far_as_needed() {
        let files = sample();
        let packed = pack::pack(&files).unwrap();
        let total: usize = files.iter().map(|f| f.1.len()).sum();
        assert!(packed.blob.len() < total / 3, "{} -> {}", total, packed.blob.len());
        let entries = table(&packed);
        let mut p = Payload::new(&packed.blob, packed.dict_size, &entries);
        assert_eq!(p.unpacked(), 0);
        assert_eq!(p.get("a.exe").unwrap(), &files[0].1[..]);
        assert_eq!(p.unpacked(), files[0].1.len());
        // plus loin dans le flux, puis en arrière (déjà décompressé), sans tenir compte de la casse
        assert_eq!(p.get("C.BIN").unwrap(), &files[3].1[..]);
        assert_eq!(p.get("b.txt").unwrap(), &files[2].1[..]);
        assert_eq!(p.get("empty.txt").unwrap(), b"");
        assert_eq!(p.get("d.exe").unwrap(), &files[4].1[..]);
        assert_eq!(p.unpacked(), total);
        assert_eq!(p.get("a.exe").unwrap(), &files[0].1[..]);
        assert_eq!(p.get("nope.exe").unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_damaged_stream_never_gives_wrong_bytes() {
        let files = sample();
        let packed = pack::pack(&files).unwrap();
        let entries = table(&packed);
        // un octet changé au milieu, ou le flux coupé : une erreur, jamais un fichier faux
        for cut in [false, true] {
            let mut blob = packed.blob.clone();
            if cut {
                blob.truncate(blob.len() / 2);
            } else {
                let mid = blob.len() / 2;
                blob[mid] ^= 0x55;
            }
            let mut p = Payload::new(&blob, packed.dict_size, &entries);
            let mut failed = false;
            for (name, bytes) in &files {
                match p.get(name) {
                    Ok(got) => assert_eq!(got, &bytes[..], "{name}"),
                    Err(e) => {
                        assert_eq!(e.kind(), io::ErrorKind::InvalidData);
                        failed = true;
                    }
                }
            }
            assert!(failed, "cut={cut}");
            assert!(p.get("d.exe").is_err());
        }
        // une table qui ne correspond pas au flux
        let mut wrong = table(&packed);
        wrong[2].crc ^= 1;
        let mut p = Payload::new(&packed.blob, packed.dict_size, &wrong);
        assert_eq!(p.get("b.txt").unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(p.get("c.bin").unwrap(), &files[3].1[..]);
    }

    #[test]
    fn the_installer_carries_every_program() {
        // la table : des fichiers bout à bout, sans trou
        let mut end = 0;
        for f in &FILES {
            assert_eq!(f.offset, end, "{}", f.name);
            end += f.size;
            assert!(f.size > 0, "{}", f.name);
        }
        for name in ["plume-suite.exe", "InterVariable.ttf", "InterVariable-OFL.txt", "plume.exe", "WebView2Loader.dll"] {
            assert!(carried(name), "{name}");
        }
        for one in &ONES {
            assert!(carried(one.exe) || one.key == "mail", "{}", one.exe);
        }
        assert_eq!(FILES.len(), 5 + ONES.len() - usize::from(!carried("plume-mail.exe")));
        // tout se décompresse et se vérifie ; les exe sont des exe
        let mut files = unpacker();
        for f in FILES.iter().rev() {
            let bytes = files.get(f.name).unwrap();
            assert_eq!(bytes.len(), f.size);
            if f.name.ends_with(".exe") || f.name.ends_with(".dll") {
                assert_eq!(&bytes[..2], b"MZ", "{}", f.name);
            }
        }
        assert!(BLOB.len() < end / 2, "{} -> {}", end, BLOB.len());
    }

    #[test]
    fn the_listing_gives_each_file_its_size_and_hash_and_spots_damage() {
        let files = sample();
        let packed = pack::pack(&files).unwrap();
        let entries = table(&packed);
        let (json, intact) = listing(&entries, &mut Payload::new(&packed.blob, packed.dict_size, &entries));
        assert!(intact, "{json}");
        assert!(json.starts_with(&format!("{{\"version\":\"{VERSION}\",\"intact\":true,\"files\":[")), "{json}");
        for (name, bytes) in &files {
            assert!(json.contains(&format!("{{\"name\":\"{name}\",\"size\":{},\"sha256\":\"{}\"}}", bytes.len(), sha256::hex(bytes))), "{name}");
        }
        assert!(json.contains("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")); // le fichier vide
        // un flux abîmé : la liste le dit, et ne donne aucune empreinte fausse
        let mut blob = packed.blob.clone();
        let mid = blob.len() / 2;
        blob[mid] ^= 0x55;
        let (json, intact) = listing(&entries, &mut Payload::new(&blob, packed.dict_size, &entries));
        assert!(!intact && json.contains("\"intact\":false") && json.contains("\"sha256\":null"), "{json}");
        assert!(json.contains(&sha256::hex(&files[0].1)), "the files before the damage are still right");
        // la vraie table : une ligne par fichier porté
        let (json, intact) = listing(&FILES, &mut unpacker());
        assert!(intact);
        assert_eq!(json.matches("\"sha256\":\"").count(), FILES.len());
        assert!(VERSION.split('.').count() == 3 && VERSION != "1.4.1", "the installer has the suite's version, not an old one: {VERSION}");
        // each program says its own version
        let mut files = unpacker();
        for f in FILES.iter().filter(|f| f.name.ends_with(".exe")) {
            let v = exever::exe_version(files.get(f.name).unwrap()).unwrap_or_else(|| panic!("{} has no version information", f.name));
            assert_eq!(carried_version(f.name), Some(v.as_str()), "{}", f.name);
            assert!(
                json.contains(&format!(
                    "\"name\":\"{}\",\"size\":{},\"sha256\":\"{}\",\"version\":\"{v}\"",
                    f.name,
                    f.size,
                    sha256::hex(files.get(f.name).unwrap())
                )),
                "{}",
                f.name
            );
        }
        assert!(json.contains("\"name\":\"InterVariable.ttf\",") && !json.contains("\"name\":\"InterVariable.ttf\",\"size\":0"));
    }

    /// `--update music cut`: Plume Suite and those apps only (if installed); plain `--update`: every app installed;
    /// a name that is no app: refused before anything is written.
    #[test]
    fn an_update_can_name_its_apps() {
        let a = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        let key = |o: &Option<Vec<App>>| o.as_ref().map(|v| v.iter().map(|x| x.key()).collect::<Vec<_>>());
        assert_eq!(key(&update_keys(&a("--update")).unwrap()), None);
        assert_eq!(key(&update_keys(&a("--update --quiet")).unwrap()), None);
        assert_eq!(key(&update_keys(&a("--install fex")).unwrap()), None);
        assert_eq!(key(&update_keys(&a("--update music")).unwrap()), Some(vec!["music"]));
        assert_eq!(key(&update_keys(&a("--update web music cut --quiet")).unwrap()), Some(vec!["web", "music", "cut"]));
        assert!(update_keys(&a("--update music weather")).is_err());
        assert!(update_keys(&a("--update ../x")).is_err());
        let music = App::parse("music").unwrap();
        let backup = App::parse("backup").unwrap();
        let boost = App::parse("boost").unwrap();
        // plain --update: every installed app, never one that is not installed
        assert!(writes(music, true, None, None) && !writes(music, false, None, None));
        // --update music: music, not the other installed apps; not music either if it is not installed
        assert!(writes(music, true, Some(&[music]), None));
        assert!(!writes(App::Web, true, Some(&[music]), None));
        assert!(!writes(music, false, Some(&[music]), None));
        // --install boost brings Plume Backup
        assert!(writes(boost, false, None, Some(boost)) && writes(backup, false, None, Some(boost)));
    }

    #[test]
    fn repair_rewrites_only_what_it_is_asked_for() {
        let dir = env::temp_dir().join(format!("plume-setup-repair-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut files = unpacker();
        let fex = files.get("plume-fex.exe").unwrap().to_vec();
        let font = files.get("InterVariable.ttf").unwrap().to_vec();
        // plume-fex.exe abîmé, la police manque, un build d'essai de Plume Drop et des données à côté
        fs::write(dir.join("plume-fex.exe"), &fex[..fex.len() / 2]).unwrap();
        fs::write(dir.join("plume-drop.exe"), b"MZ test build").unwrap();
        fs::write(dir.join("notes.txt"), b"mine").unwrap();
        // une demande inconnue : rien n'est écrit
        let ask = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(repair(&dir, &ask(&["fex", "nope"]), &mut files).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(fs::read(dir.join("plume-fex.exe")).unwrap().len(), fex.len() / 2);
        assert_eq!(repair(&dir, &ask(&["fex", "font"]), &mut files).unwrap(), Put::New);
        assert_eq!(fs::read(dir.join("plume-fex.exe")).unwrap(), fex);
        assert_eq!(fs::read(dir.join("InterVariable.ttf")).unwrap(), font);
        assert!(dir.join("InterVariable-OFL.txt").is_file());
        // ce qui n'était pas demandé reste tel quel
        assert_eq!(fs::read(dir.join("plume-drop.exe")).unwrap(), b"MZ test build");
        assert_eq!(fs::read(dir.join("notes.txt")).unwrap(), b"mine");
        assert!(!dir.join("plume-suite.exe").exists() && !dir.join("plume.exe").exists());
        // une application absente est écrite si on la demande ; Plume Web vient avec son chargeur WebView2
        repair(&dir, &ask(&["web", "suite"]), &mut files).unwrap();
        assert!(dir.join("plume.exe").is_file() && dir.join("WebView2Loader.dll").is_file() && dir.join("plume-suite.exe").is_file());
        assert!(repairable("suite") && repairable("music") && !repairable("setup") && !repairable(""));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_sandbox_switch_works_only_in_a_sandbox() {
        let real = Path::new(r"C:\Users\x\AppData\Local");
        assert!(sandbox_for(true, Path::new(r"C:\t\suite-test\local"), Some(real)));
        // left set in a person's own environment: ignored, every clean-up runs
        assert!(!sandbox_for(true, Path::new(r"C:\Users\x\AppData\Local\"), Some(real)));
        assert!(!sandbox_for(true, Path::new(r"c:\users\X\appdata\local"), Some(real)));
        assert!(!sandbox_for(false, Path::new(r"C:\t\suite-test\local"), Some(real)));
        // this user's folder as Windows keeps it is read (and it is this process's own LOCALAPPDATA here)
        let mine = real_local_appdata().expect("User Shell Folders");
        assert!(mine.is_absolute() && !mine.to_string_lossy().contains('%'), "{}", mine.display());
    }

    /// A key of its own under HKCU for the tests, removed at the end.
    struct TestKey(String);
    impl TestKey {
        fn new(name: &str) -> TestKey {
            let k = TestKey(format!(r"Software\PlumeSetupUnitTest\{name}-{}", std::process::id()));
            k.drop_all();
            k
        }
        fn set(&self, sub: &str, name: &str, value: &str) {
            let key = if sub.is_empty() { format!(r"HKCU\{}", self.0) } else { format!(r"HKCU\{}\{sub}", self.0) };
            let ok = Command::new("reg").args(["add", &key, "/v", name, "/d", value, "/f"]).output().unwrap().status.success();
            assert!(ok, "{key}");
        }
        fn drop_all(&self) {
            unsafe { RegDeleteTreeW(HKCU, wide(&self.0).as_ptr()) };
            unsafe { RegDeleteKeyW(HKCU, wide(&self.0).as_ptr()) };
            unsafe { RegDeleteKeyW(HKCU, wide(r"Software\PlumeSetupUnitTest").as_ptr()) };
        }
    }
    impl Drop for TestKey {
        fn drop(&mut self) {
            self.drop_all();
        }
    }

    #[test]
    fn notepads_replacement_is_read_where_windows_keeps_it() {
        let k = TestKey::new("ifeo");
        assert!(!notepad_replaced(HKCU, &k.0), "no key");
        // like Windows 11: filters in subkeys, nobody's Debugger
        k.set("", "UseFilter", "1");
        k.set("0", "FilterFullPath", r"C:\Windows\System32\notepad.exe");
        assert!(!notepad_replaced(HKCU, &k.0));
        // someone else's replacement is not Plume Notepad's
        k.set("", "Debugger", r#""C:\Tools\other.exe" -z"#);
        assert!(!notepad_replaced(HKCU, &k.0));
        // Plume Notepad's, on a filter only, then on the key itself
        k.set("1", "Debugger", r#""C:\Users\x\AppData\Local\Programs\Plume\plume-notepad.exe" --ifeo"#);
        assert!(notepad_replaced(HKCU, &k.0));
        k.set("", "Debugger", r#""C:\Users\x\AppData\Local\Programs\Plume\PLUME-NOTEPAD.EXE" --ifeo"#);
        assert!(notepad_replaced(HKCU, &k.0));
    }

    #[test]
    fn plume_notepad_is_removed_only_once_windows_notepad_is_given_back() {
        use std::cell::Cell;
        // what happened, for each case: (replacement off at the end, program written back, --unregister run)
        let case = |on_before: bool, present: bool, rewrite_ok: bool, permission: bool| {
            let on = Cell::new(on_before);
            let (wrote, unreg) = (Cell::new(false), Cell::new(false));
            let off = notepad_off(
                present,
                &|| on.get(),
                &mut || {
                    wrote.set(true);
                    rewrite_ok
                },
                &mut || {
                    unreg.set(true);
                    if permission {
                        on.set(false);
                    }
                },
            );
            (off, wrote.get(), unreg.get())
        };
        // not replaced: nothing to do
        assert_eq!(case(false, true, true, true), (true, false, false));
        assert_eq!(case(false, false, true, true), (true, false, false));
        // replaced, the administrator's permission given: off, the program can go
        assert_eq!(case(true, true, true, true), (true, false, true));
        // permission refused (or a quiet uninstall where nobody answers): the program stays
        assert_eq!(case(true, true, true, false), (false, false, true));
        // the program is missing (quarantined): written back so that it can give Notepad back
        assert_eq!(case(true, false, true, true), (true, true, true));
        assert_eq!(case(true, false, false, true), (false, true, false));
    }

    #[test]
    fn plume_boost_is_removed_only_once_windows_has_its_settings_back() {
        use std::cell::Cell;
        // `works`: the undo that works (0: none does); the answers of the person (None: nobody to ask)
        let case = |works: u32, answers: Option<&[StillChanged]>| {
            let (undone, asked) = (Cell::new(0), Cell::new(0));
            let mut undo = || {
                undone.set(undone.get() + 1);
                undone.get() == works
            };
            let mut ask = || {
                asked.set(asked.get() + 1);
                answers.unwrap()[asked.get() - 1]
            };
            let off = boost_off(&mut undo, answers.is_some().then_some(&mut ask));
            (off, undone.get(), asked.get())
        };
        use StillChanged::{Keep, RemoveAnyway, TryAgain};
        assert_eq!(case(1, None), (true, 1, 0));
        assert_eq!(case(1, Some(&[])), (true, 1, 0));
        // refused: kept, without a window when nobody can answer
        assert_eq!(case(0, None), (false, 1, 0));
        assert_eq!(case(0, Some(&[Keep])), (false, 1, 1));
        assert_eq!(case(2, Some(&[TryAgain])), (true, 2, 1));
        // a setting that can never be put back does not keep Plume Boost there for ever
        assert_eq!(case(0, Some(&[TryAgain, RemoveAnyway])), (true, 2, 2));
        // what its log says
        assert!(changes_left(r#"{"format": 1, "entries": [{"tweak": "gpu"}]}"#) && changes_left("{\n  \"entries\" : [\n    {"));
        for none in ["", "{}", r#"{"entries":[]}"#, "{\n  \"entries\": [\n  ]\n}", r#"{"entries":null}"#, r#"{"entries": ["#] {
            assert!(!changes_left(none), "{none}");
        }
    }

    /// The installer that is replaced becomes the one of the version before, with the record Plume Suite reads.
    #[test]
    fn the_installer_of_the_version_before_is_kept_by_the_one_that_replaces_it() {
        let dir = env::temp_dir().join(format!("plume-setup-before-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (copy, kept, record) = (dir.join("PlumeSetup.exe"), dir.join("PlumeSetup.previous.exe"), dir.join("data").join("previous.json"));
        let mut files = unpacker();
        // no installer yet, or one that is not a program
        assert!(!keep_before(&copy, &kept, &record).unwrap());
        fs::write(&copy, b"no version").unwrap();
        assert!(!keep_before(&copy, &kept, &record).unwrap() && !kept.exists());
        // programs with a version, older than this installer's, of this one, and newer
        let program = files.get("plume-fex.exe").unwrap().to_vec();
        let with = |v: &str| {
            let n: Vec<u32> = v.split('.').map(|x| x.parse().unwrap()).collect();
            let mut b = program.clone();
            let at = b.windows(4).position(|w| w == [0xBD, 0x04, 0xEF, 0xFE]).unwrap();
            b[at + 8..at + 12].copy_from_slice(&(n[0] << 16 | n[1]).to_le_bytes());
            b[at + 12..at + 16].copy_from_slice(&(n[2] << 16).to_le_bytes());
            b
        };
        let old = with("1.2.3");
        fs::write(&copy, &old).unwrap();
        assert!(keep_before(&copy, &kept, &record).unwrap());
        let said = format!("{{\"version\":\"1.2.3\",\"sha256\":\"{}\"}}", sha256::hex(&old));
        assert!(fs::read(&kept).unwrap() == old && fs::read_to_string(&record).unwrap() == said);
        // the update did not reach its end and runs again (this installer is there by now), or an older version is
        // installed over a newer one: what is kept stays
        for v in [VERSION, "99.0.0"] {
            fs::write(&copy, with(v)).unwrap();
            assert!(!keep_before(&copy, &kept, &record).unwrap());
            assert!(fs::read(&kept).unwrap() == old && fs::read_to_string(&record).unwrap() == said);
        }
        // one version back only
        fs::write(&copy, with("1.3.0")).unwrap();
        assert!(keep_before(&copy, &kept, &record).unwrap());
        assert!(fs::read(&kept).unwrap() == with("1.3.0") && fs::read_to_string(&record).unwrap().contains("1.3.0"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_program_that_deletes_itself_is_waited_for() {
        let dir = env::temp_dir().join(format!("plume-setup-gone-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("plume.exe");
        assert!(gone_within(&file, Duration::ZERO));
        fs::write(&file, b"x").unwrap();
        assert!(!gone_within(&file, Duration::from_millis(300)) && file.exists());
        let f = file.clone();
        let later = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(700));
            fs::remove_file(f).unwrap();
        });
        assert!(gone_within(&file, Duration::from_secs(30)));
        later.join().unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Without its program, what Plume Suite had set up in Windows goes too; another program's entry of that key stays.
    #[test]
    fn the_suites_registration_goes_even_without_its_program() {
        let k = TestKey::new("suite");
        let root = format!(r"{}\", k.0);
        let entry = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Plume";
        let run = r"Software\Microsoft\Windows\CurrentVersion\Run";
        k.set(entry, "DisplayName", "Plume Web");
        k.set(run, "Plume Suite", r"C:\Programs\Plume\plume-suite.exe --startup");
        k.set(run, "Other", "other.exe");
        let dir = env::temp_dir().join(format!("plume-setup-suite-{}", std::process::id()));
        let (menu, desk) = (dir.join("menu"), dir.join("desk"));
        for d in [&menu, &desk] {
            fs::create_dir_all(d).unwrap();
            for f in ["Plume Suite.lnk", "Plume Music.lnk", "mine.lnk"] {
                fs::write(d.join(f), b"x").unwrap();
            }
        }
        suite_cleanup(&root, &menu, Some(&desk));
        for d in [&menu, &desk] {
            let left: Vec<_> = fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name()).collect();
            assert_eq!(left, ["mine.lnk"]);
        }
        assert!(reg_text(&format!("{root}{run}"), "Plume Suite").is_none() && reg_text(&format!("{root}{run}"), "Other").is_some());
        assert!(reg_text(&format!("{root}{entry}"), "DisplayName").is_some());
        k.set(entry, "DisplayName", "Plume Suite");
        suite_cleanup(&root, &menu, None);
        assert!(reg_text(&format!("{root}{entry}"), "DisplayName").is_none());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_program_is_written_back_and_one_that_is_there_stays() {
        let dir = env::temp_dir().join(format!("plume-setup-back-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        assert!(removal_order(&dir).last() == Some(&App::Web) && removal_order(&dir).len() == apps().count());
        write_back(&dir, "plume-suite.exe").unwrap();
        assert!(removal_order(&dir).first() == Some(&App::Web));
        assert_eq!(fs::read(dir.join("plume-suite.exe")).unwrap(), unpacker().get("plume-suite.exe").unwrap());
        fs::write(dir.join("plume-suite.exe"), b"another build").unwrap();
        write_back(&dir, "plume-suite.exe").unwrap();
        assert_eq!(fs::read(dir.join("plume-suite.exe")).unwrap(), b"another build");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn put_writes_skips_identical_files_and_replaces_old_ones() {
        let dir = env::temp_dir().join(format!("plume-setup-put-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut files = unpacker();
        let font = files.get("InterVariable.ttf").unwrap().to_vec();
        let path = dir.join("InterVariable.ttf");
        assert_eq!(put(&dir, "InterVariable.ttf", &mut files).unwrap(), Put::New);
        assert_eq!(fs::read(&path).unwrap(), font);
        // identique : rien n'est réécrit
        let when = fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(put(&dir, "InterVariable.ttf", &mut files).unwrap(), Put::Same);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), when);
        // une ancienne version : remplacée, rien ne traîne
        fs::write(&path, b"old").unwrap();
        assert_eq!(put(&dir, "InterVariable.ttf", &mut files).unwrap(), Put::New);
        assert_eq!(fs::read(&path).unwrap(), font);
        let left: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["InterVariable.ttf"]);
        assert!(put(&dir, "nope.exe", &mut files).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// An undo switch that does not end (an administrator's prompt nobody answers) is waited for only so long.
    #[test]
    fn an_undo_switch_is_waited_for_at_most_its_limit() {
        let cmd = PathBuf::from(env::var_os("SystemRoot").unwrap()).join(r"System32\cmd.exe");
        let t = std::time::Instant::now();
        assert_eq!(run_within(&cmd, &["/c", "ping -n 21 127.0.0.1 >nul"], std::time::Duration::from_secs(1)), -1);
        // (a busy PC takes seconds to start a program: far from the limit, and from the end of that one)
        assert!(t.elapsed() < std::time::Duration::from_secs(15), "{:?}", t.elapsed());
        assert_eq!(run_within(&cmd, &["/c", "exit 7"], std::time::Duration::from_secs(30)), 7);
        assert_eq!(run_within(Path::new(r"C:\nowhere\nothing.exe"), &[], std::time::Duration::from_secs(1)), -1);
        assert_eq!(UNDO_LIMIT, std::time::Duration::from_secs(180));
    }

    /// Up to 1.9.0 Windows Notepad was replaced by the program in the person's folder (it must stay while that is
    /// so); since 2.0.0 by a protected copy elsewhere, which works alone (the person's program can go).
    #[test]
    fn notepads_replacement_needs_the_folder_only_when_it_starts_its_program() {
        let dir = Path::new(r"C:\Users\x\AppData\Local\Programs\Plume");
        let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let old = r#""C:\Users\x\AppData\Local\Programs\Plume\plume-notepad.exe" --ifeo"#;
        let new = r#""C:\Program Files\Plume\Notepad\plume-notepad.exe" --ifeo"#;
        assert!(notepad_needs_folder(&v(&[old]), dir));
        assert!(notepad_needs_folder(&v(&[&old.to_uppercase()]), &PathBuf::from(r"c:\users\x\appdata\local\programs\plume\")));
        assert!(!notepad_needs_folder(&v(&[new]), dir));
        assert!(notepad_needs_folder(&v(&[new, old]), dir), "a filter still on the old program");
        assert!(!notepad_needs_folder(&v(&[]), dir));
        // without quotes, and a value whose program cannot be read: kept on the safe side
        assert!(notepad_needs_folder(&v(&[r"C:\Users\x\AppData\Local\Programs\Plume\plume-notepad.exe --ifeo"]), dir));
        assert!(!notepad_needs_folder(&v(&[r"C:\Program Files\Plume\Notepad\plume-notepad.exe --ifeo"]), dir));
        assert!(notepad_needs_folder(&v(&[r#""" plume-notepad"#]), dir));
        // read where Windows keeps them, like `notepad_replaced`
        let k = TestKey::new("ifeo-copy");
        k.set("0", "Debugger", new);
        assert_eq!(notepad_debuggers(HKCU, &k.0), [new]);
        assert!(notepad_replaced(HKCU, &k.0) && !notepad_needs_folder(&notepad_debuggers(HKCU, &k.0), dir));
        k.set("", "Debugger", old);
        assert!(notepad_needs_folder(&notepad_debuggers(HKCU, &k.0), dir));
    }

    /// Plume Web removed while plume.exe is already gone: its shortcuts, browser registration and "Open with"
    /// entries go; another browser's, the person's own files and the suite's Settings › Apps entry stay.
    #[test]
    fn plume_webs_registration_goes_even_without_its_program() {
        let k = TestKey::new("web");
        let root = format!(r"{}\", k.0);
        k.set(r"Software\Classes\PlumeHTML\shell\open\command", "", "plume.exe");
        k.set(r"Software\Clients\StartMenuInternet\Plume\Capabilities", "ApplicationName", "Plume");
        k.set(r"Software\Clients\StartMenuInternet\Other", "", "Other");
        k.set(r"Software\RegisteredApplications", "Plume", r"Software\Clients\StartMenuInternet\Plume\Capabilities");
        k.set(r"Software\RegisteredApplications", "Other", r"Software\Clients\StartMenuInternet\Other\Capabilities");
        k.set(r"Software\Classes\.html\OpenWithProgids", "PlumeHTML", "");
        k.set(r"Software\Classes\.html\OpenWithProgids", "OtherHTML", "");
        k.set(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Plume", "DisplayName", "Plume Web");
        let dir = env::temp_dir().join(format!("plume-setup-web-{}", std::process::id()));
        let (menu, desk) = (dir.join("menu"), dir.join("desk"));
        fs::create_dir_all(&menu).unwrap();
        fs::create_dir_all(&desk).unwrap();
        for f in [menu.join("Plume Web.lnk"), desk.join("Plume Web.lnk"), desk.join("Plume.lnk"), desk.join("mine.lnk")] {
            fs::write(f, b"x").unwrap();
        }
        // with the suite: the Settings › Apps entry named Plume is the suite's
        web_cleanup(&root, &menu, Some(&desk), true);
        let key = |s: &str| format!("{root}{s}");
        assert!(reg_text(&key(r"Software\Classes\PlumeHTML\shell\open\command"), "").is_none());
        assert!(reg_text(&key(r"Software\Clients\StartMenuInternet\Plume\Capabilities"), "ApplicationName").is_none());
        assert_eq!(reg_text(&key(r"Software\Clients\StartMenuInternet\Other"), "").as_deref(), Some("Other"));
        assert!(reg_text(&key(r"Software\RegisteredApplications"), "Plume").is_none());
        assert!(reg_text(&key(r"Software\RegisteredApplications"), "Other").is_some());
        assert!(reg_text(&key(r"Software\Classes\.html\OpenWithProgids"), "PlumeHTML").is_none());
        assert!(reg_text(&key(r"Software\Classes\.html\OpenWithProgids"), "OtherHTML").is_some());
        assert!(reg_text(&key(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Plume"), "DisplayName").is_some());
        assert!(!menu.join("Plume Web.lnk").exists() && !desk.join("Plume Web.lnk").exists() && !desk.join("Plume.lnk").exists());
        assert!(desk.join("mine.lnk").exists());
        // alone: its own entry goes; a suite's entry of the same key never does
        web_cleanup(&root, &menu, None, false);
        assert!(reg_text(&key(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Plume"), "DisplayName").is_none());
        k.set(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Plume", "DisplayName", "Plume Suite");
        web_cleanup(&root, &menu, None, false);
        assert_eq!(reg_text(&key(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Plume"), "DisplayName").as_deref(), Some("Plume Suite"));
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Uninstalling the suite removes Plume's files from the programs folder, never anything else; the folder goes
    /// only once empty.
    #[test]
    fn uninstalling_the_suite_removes_only_plumes_files() {
        let root = env::temp_dir().join(format!("plume-setup-folder-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("Plume");
        fs::create_dir_all(dir.join("mine")).unwrap();
        let ours = [
            "plume-suite.exe",
            "PLUME.EXE",
            "plume-mail.exe",
            "plume-fex.old",
            "plume-fex.old3",
            "plume-suite.new",
            "WebView2Loader.old1",
            "InterVariable.ttf",
            "InterVariable-OFL.txt",
            "PlumeSetup.exe",
            "PlumeSetup.download",
            "PlumeSetup.previous.exe",
            "PlumeSetup.previous.download",
        ];
        let theirs = ["notes.txt", "plume-fex.old12", "plume-fex.exe.bak", "my plume.exe", "plume-suite"];
        for n in ours.iter().chain(&theirs) {
            fs::write(dir.join(n), b"x").unwrap();
        }
        fs::write(dir.join("mine").join("plume.exe"), b"x").unwrap();
        assert!(ours.iter().all(|n| plumes(n)) && theirs.iter().all(|n| !plumes(n)));
        assert!(remove_programs(&dir).is_empty());
        let mut left: Vec<String> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        left.sort();
        let mut want: Vec<String> = theirs.iter().map(|s| s.to_string()).chain(Some("mine".to_string())).collect();
        want.sort();
        assert_eq!(left, want);
        assert!(dir.join("mine").join("plume.exe").is_file());
        // nothing else there: the folder goes too
        for n in theirs {
            fs::remove_file(dir.join(n)).unwrap();
        }
        fs::remove_dir_all(dir.join("mine")).unwrap();
        fs::write(dir.join("plume-drop.exe"), b"x").unwrap();
        assert!(remove_programs(&dir).is_empty());
        assert!(!dir.exists());
        // a file still open is left for cmd, by name, in a command with no path and nothing cmd would expand
        fs::create_dir_all(&dir).unwrap();
        let held = dir.join("PlumeSetup.exe");
        fs::write(&held, b"x").unwrap();
        // (FILE_SHARE_READ only: like a running program, it cannot be deleted)
        let open = {
            use std::os::windows::fs::OpenOptionsExt;
            fs::OpenOptions::new().read(true).share_mode(1).open(&held).unwrap()
        };
        assert_eq!(remove_programs(&dir), ["PlumeSetup.exe"]);
        drop(open);
        let cmd = leftover_command(&["PlumeSetup.exe".into(), "100% evil.exe".into()]);
        assert_eq!(cmd, r#"/c ping -n 3 127.0.0.1 >nul & del /f /q "Plume\PlumeSetup.exe" & rmdir "Plume""#);
        assert!(!cmd.contains("/s") && !cmd.contains(&root.display().to_string()));
        fs::remove_dir_all(&root).unwrap();
    }
}
