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
//   PlumeSetup.exe --install <app>     installe une application (utilisé par Plume Suite) : web, fex, music…
//   PlumeSetup.exe --uninstall <app>   la retire ; ses données restent
//   PlumeSetup.exe --uninstall-all [--quiet]   retire toute la suite (Paramètres › Applications) ; les données restent
//   PlumeSetup.exe --list              écrit (sortie standard, JSON) sa version et chaque fichier qu'il porte : nom,
//                                      taille, SHA-256 ; tout est décompressé et vérifié, rien n'est écrit sur le disque
//   PlumeSetup.exe --repair <quoi>…    réécrit ces fichiers comme une installation (Réglages › Réparer de Plume Suite) :
//                                      `suite` (plume-suite.exe), `font` (la police), ou une application (web, fex…) ;
//                                      puis raccourcis et entrée de Windows comme une mise à jour. Rien d'autre ne change.
//
// Codes de sortie : 0 réussi ; 1 désinstallation refusée par la personne ; 2 application inconnue ou fichiers
// impossibles à écrire ; 3 fichiers écrits mais raccourcis ou entrée de Windows ratés ; 4 une application ouverte
// n'a pas pu être retirée ; 5 cet installeur est abîmé (--list, --repair) ; 6 Plume Notepad gardé, parce que le
// Bloc-notes de Windows est encore remplacé par lui (autorisation d'administrateur refusée). Avec --quiet (ou /s), aucune fenêtre ne s'ouvre, même en cas d'échec (winget s'en sert).
#![windows_subsystem = "windows"]

mod i18n;
mod i18n_more;
#[cfg(test)]
mod pack;
mod payload;
mod sha256;

use i18n::Strings;
use payload::Payload;
use std::{
    env, fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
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
static ONES: [One; 19] = [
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
/// La version de la suite (build.rs la prend dans le Cargo.toml de l'espace de travail).
const VERSION: &str = env!("PLUME_SETUP_VERSION");
const NO_WINDOW: u32 = 0x0800_0000;

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn MessageBoxW(hwnd: *mut u8, text: *const u16, caption: *const u16, kind: u32) -> i32;
}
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
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("Plume Suite").as_ptr(), kind) == 6 }
}

fn local_appdata() -> PathBuf {
    env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(env::temp_dir)
}

/// La raison d'un échec d'installation, dite simplement quand on la connaît.
fn why(e: &io::Error, t: &Strings) -> String {
    match e.kind() {
        io::ErrorKind::InvalidData => t.damaged.into(),
        io::ErrorKind::ResourceBusy => t.file_in_use.into(),
        _ => e.to_string(),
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
    /// Écrit les fichiers de l'application. Vrai si un ancien fichier tournait encore (redémarrage à faire).
    fn write(self, dir: &Path, files: &mut Payload) -> io::Result<bool> {
        Ok(match self {
            App::Web => put(dir, "WebView2Loader.dll", files)? | put(dir, "plume.exe", files)?,
            App::One(i) if !carried(ONES[i].exe) => false,
            // Plume Music lit les longues playlists dans une page cachée : il lui faut le même chargeur que le navigateur
            App::One(i) if ONES[i].key == "music" => put(dir, "WebView2Loader.dll", files)? | put(dir, ONES[i].exe, files)?,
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
/// suivant (`tidy`), et la prochaine écriture ici aussi.
/// Renvoie vrai si l'ancien fichier était encore utilisé (programme ouvert).
fn put(dir: &Path, name: &str, files: &mut Payload) -> io::Result<bool> {
    write_file(&dir.join(name), files.get(name)?)
}

/// [`put`] pour des octets déjà là.
fn write_file(path: &Path, bytes: &[u8]) -> io::Result<bool> {
    if fs::metadata(path).is_ok_and(|m| m.len() == bytes.len() as u64) && fs::read(path).is_ok_and(|b| b == bytes) {
        return Ok(false);
    }
    let new = path.with_extension("new");
    // flushed to the disk before it takes the old one's place: after a power cut, never an empty or zeroed program;
    // a write that fails partway (disk full) leaves no partial file in the folder
    let written = fs::File::create(&new).and_then(|mut f| io::Write::write_all(&mut f, bytes).and_then(|_| f.sync_all()));
    if let Err(e) = written {
        let _ = fs::remove_file(&new);
        return Err(e);
    }
    let mut aside = None;
    if path.exists() {
        aside = (0..10).find_map(|n| {
            let old = path.with_extension(if n == 0 { "old".into() } else { format!("old{n}") });
            let _ = fs::remove_file(&old);
            fs::rename(path, &old).is_ok().then_some(old)
        });
        if aside.is_none() {
            let _ = fs::remove_file(&new);
            return Err(io::Error::new(io::ErrorKind::ResourceBusy, "file in use"));
        }
    }
    // the old one is only set aside until the new one is in place: if the new one cannot take its place (held by
    // another program), the old one comes back, never a folder without the program
    if let Err(e) = fs::rename(&new, path) {
        if let Some(old) = &aside {
            let _ = fs::rename(old, path);
        }
        let _ = fs::remove_file(&new);
        return Err(io::Error::new(io::ErrorKind::ResourceBusy, e));
    }
    // impossible à effacer : il tourne encore
    Ok(aside.is_some_and(|old| fs::remove_file(old).is_err()))
}

/// Lance un programme du dossier et attend sa fin. Rend son code de sortie (-1 s'il n'a pas pu démarrer).
fn run(exe: &Path, args: &[&str]) -> i32 {
    Command::new(exe).args(args).current_dir(exe.parent().unwrap_or(Path::new("."))).status().map_or(-1, |s| s.code().unwrap_or(-1))
}

/// Plume Suite elle-même, et la copie de cet installeur (pour installer une application plus tard sans télécharger).
fn write_suite(dir: &Path, files: &mut Payload) -> io::Result<bool> {
    fs::create_dir_all(dir)?;
    let running = put(dir, "plume-suite.exe", files)?;
    // la police : une police ouverte par une appli se remplace comme un exe (renommée, puis effacée plus tard)
    put(dir, "InterVariable.ttf", files)?;
    put(dir, "InterVariable-OFL.txt", files)?;
    let me = env::current_exe()?;
    let copy = dir.join("PlumeSetup.exe");
    let same = |a: &Path, b: &Path| a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy());
    if !same(&me, &copy) {
        write_file(&copy, &fs::read(&me)?)?;
    }
    Ok(running)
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

/// Windows Notepad is replaced by Plume Notepad: a `Debugger` of Plume Notepad on `key` of `hive`, or on one of its
/// filters (Windows 11 keeps them in subkeys). Read only (HKLM in real life; tests read a key of their own).
fn notepad_replaced(hive: isize, key: &str) -> bool {
    let text = |k: &str| reg_text_in(hive, k, "Debugger");
    if text(key).is_some_and(|d| notepads(&d)) {
        return true;
    }
    let mut h = 0isize;
    // 0x20019: KEY_READ
    if unsafe { RegOpenKeyExW(hive, wide(key).as_ptr(), 0, 0x20019, &mut h) } != 0 {
        return false;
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
    subs.iter().any(|s| text(&format!(r"{key}\{s}")).is_some_and(|d| notepads(&d)))
}

/// Windows Notepad is replaced by Plume Notepad on this PC.
fn notepad_on() -> bool {
    notepad_replaced(HKLM, IFEO)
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
/// by Plume Suite or by Plume Task's "Add a Plume app": `crates/plume-update/src/startup.rs`) goes, when it starts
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

/// Retire une application. Rend un code de sortie (0 : retirée).
fn uninstall(app: App, dir: &Path, quiet: bool, t: &Strings) -> i32 {
    // Windows Notepad still replaced by Plume Notepad: its program stays until the replacement is off
    if app.key() == "notepad" && !sandbox() {
        let present = app.installed(dir);
        let off = notepad_off(present, &notepad_on, &mut || app.write(dir, &mut unpacker()).is_ok() && app.installed(dir), &mut || {
            run(&app.exe(dir), &["--unregister"]);
        });
        if !off {
            if !quiet {
                alert(t.notepad_still_on, 0x30);
            }
            return NOTEPAD_STILL_ON;
        }
        // (a program written back only for this is removed below like an installed one)
    }
    if !app.installed(dir) {
        // the program is already gone (deleted, quarantined): what it had set up in Windows goes anyway
        if let App::One(_) = app {
            shared_loader(app, dir);
        }
        if !sandbox() {
            cleanups(app);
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
            cleanups(app);
        }
        App::One(i) => {
            // Plume FEx rend les dossiers à l'Explorateur ; celles qui tournent près de l'horloge quittent et ne
            // démarrent plus avec Windows ; Plume Media n'est plus proposé dans « Ouvrir avec »
            // Celles qui ouvraient des fichiers à la place de Windows les lui rendent d'abord.
            let defaults = DEFAULTS.iter().find(|d| d.0 == app.key());
            if defaults.is_some() && !sandbox() {
                run(&app.exe(dir), &["--unregister-defaults"]);
            }
            if !ONES[i].unregister.is_empty() && !sandbox() {
                run(&app.exe(dir), &[ONES[i].unregister]);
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
            shared_loader(app, dir);
            if !sandbox() {
                cleanups(app);
            }
        }
    }
    if dir.join("plume-suite.exe").is_file() && !sandbox() {
        run(&dir.join("plume-suite.exe"), &["--register"]);
    }
    0
}

/// Retire toute la suite (Paramètres › Applications › Plume Suite › Désinstaller). Les données restent.
fn uninstall_all(dir: &Path, quiet: bool, t: &Strings) -> i32 {
    if !quiet && !alert(t.uninstall_ask, 0x24 | 0x100) {
        return 1;
    }
    for app in apps() {
        let code = uninstall(app, dir, true, t);
        if code != 0 {
            if !quiet {
                if code == NOTEPAD_STILL_ON {
                    alert(t.notepad_still_on, 0x30);
                } else {
                    alert(&t.close_then_uninstall.replace("{app}", app.name()), 0x30);
                }
            }
            return code;
        }
    }
    if !sandbox() {
        run(&dir.join("plume-suite.exe"), &["--unregister"]);
    }
    // les installeurs téléchargés par les mises à jour ne sont pas des données : ils partent avec les programmes
    let _ = fs::remove_dir_all(local_appdata().join(r"Plume\Suite\updates"));
    // de même pour les outils téléchargés (yt-dlp, FFmpeg) que partageaient Plume Web, Music, Convert et Cut : tant
    // que l'une d'elles restait, Plume Web les laissait (elle part la première)
    let _ = fs::remove_dir_all(local_appdata().join(r"Plume\tools"));
    // cet installeur tourne depuis le dossier : cmd l'efface une fois fermé
    let _ = Command::new("cmd")
        .raw_arg(format!("/c ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\"", dir.display()))
        .current_dir(env::temp_dir())
        .creation_flags(NO_WINDOW)
        .spawn();
    if !quiet {
        alert(t.uninstalled, 0x40);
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
        // (des noms de fichiers simples, écrits par build.rs : rien à échapper)
        lines.push(format!("{{\"name\":\"{}\",\"size\":{},\"sha256\":{sha}}}", e.name.replace(['"', '\\'], "_"), e.size));
    }
    (format!("{{\"version\":\"{VERSION}\",\"intact\":{intact},\"files\":[{}]}}\n", lines.join(",")), intact)
}

/// Ce que `--repair` sait réécrire : `suite`, `font`, ou la clé d'une application que porte cet installeur.
fn repairable(what: &str) -> bool {
    matches!(what, "suite" | "font") || App::parse(what).is_some()
}

/// `--repair <quoi>…` : réécrit ces fichiers seulement (un fichier identique n'est pas touché), comme une installation.
/// Les autres fichiers du dossier, même différents (un build d'essai mis là exprès), restent tels quels. Rend vrai si
/// un ancien fichier tournait encore.
fn repair(dir: &Path, what: &[String], files: &mut Payload) -> io::Result<bool> {
    if let Some(bad) = what.iter().find(|w| !repairable(w)) {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("{bad} is not in this installer")));
    }
    fs::create_dir_all(dir)?;
    let mut running = false;
    for w in what {
        match w.as_str() {
            "suite" => running |= put(dir, "plume-suite.exe", files)?,
            "font" => {
                running |= put(dir, "InterVariable.ttf", files)?;
                put(dir, "InterVariable-OFL.txt", files)?;
            }
            key => {
                if let Some(app) = App::parse(key) {
                    running |= app.write(dir, files)?;
                }
            }
        }
    }
    Ok(running)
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

    if has("--uninstall-all") {
        std::process::exit(uninstall_all(&dir, quiet, t));
    }
    if has("--uninstall") {
        let Some(app) = after("--uninstall") else { std::process::exit(2) };
        std::process::exit(uninstall(app, &dir, quiet, t));
    }

    // Réglages › Réparer de Plume Suite : jamais de fenêtre, le code de sortie dit tout (5 : cet installeur est abîmé)
    if has("--list") {
        let (json, intact) = listing(&FILES, &mut unpacker());
        let _ = io::Write::write_all(&mut io::stdout(), json.as_bytes());
        std::process::exit(if intact { 0 } else { 5 });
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
    let first = !dir.join("plume-suite.exe").is_file();
    // Plume Suite, puis les applications déjà installées (une mise à jour les prend toutes), puis celle demandée
    let mut running = false;
    let mut files = unpacker();
    let written = write_suite(&dir, &mut files).and_then(|r| {
        running |= r;
        for app in apps() {
            // celle demandée, et celles dont elle a besoin (Plume Boost garde ses réglages avec Plume Backup)
            let needed = install.is_some_and(|i| i.needs().contains(&app.key()));
            if app.installed(&dir) || install == Some(app) || needed {
                running |= app.write(&dir, &mut files)?;
            }
        }
        Ok(())
    });
    // la mémoire des programmes décompressés est rendue avant d'enregistrer et d'ouvrir les applications
    drop(files);
    if let Err(e) = written {
        if !(quiet || update || install.is_some()) {
            alert(&t.install_failed.replace("{error}", &why(&e, t)), 0x10);
        }
        std::process::exit(2);
    }
    let desktop = first && !update && install.is_none() && !has("--no-desktop");
    let registered = register(&dir, desktop);
    // Plume FEx qu'on vient d'installer ouvre les dossiers et Win+E (son menu, ou son retrait, le défait)
    if let Some(app) = install.filter(|a| a.key() == "fex" && !sandbox()) {
        run(&app.exe(&dir), &["--make-default"]);
    }
    if update || install.is_some() {
        std::process::exit(if registered { 0 } else { 3 });
    }
    // sans fenêtre (winget…), le code de sortie seul dit si tout s'est bien passé : 3, installée mais sans ses
    // raccourcis ni son entrée de Paramètres › Applications
    if quiet {
        std::process::exit(if registered { 0 } else { 3 });
    }
    if running {
        alert(&t.installed.replace("{version}", VERSION), 0x40);
    }
    let _ = Command::new(dir.join("plume-suite.exe")).current_dir(&dir).spawn();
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

    /// The installer's apps are the suite's: same names and programs as the one table of who starts how (the
    /// values Plume Suite, Plume Task and the apps write in the Run key, and the ones [`start_cleanup`] removes).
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
    /// one added in Plume Task, turned off or not); the person's other programs, and a value of that name that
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
            // its own `--background`, or the window added in Plume Task; every other one turned off in Windows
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
        assert!(!repair(&dir, &ask(&["fex", "font"]), &mut files).unwrap());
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
    fn put_writes_skips_identical_files_and_replaces_old_ones() {
        let dir = env::temp_dir().join(format!("plume-setup-put-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut files = unpacker();
        let font = files.get("InterVariable.ttf").unwrap().to_vec();
        let path = dir.join("InterVariable.ttf");
        assert!(!put(&dir, "InterVariable.ttf", &mut files).unwrap());
        assert_eq!(fs::read(&path).unwrap(), font);
        // identique : rien n'est réécrit
        let when = fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(!put(&dir, "InterVariable.ttf", &mut files).unwrap());
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), when);
        // une ancienne version : remplacée, rien ne traîne
        fs::write(&path, b"old").unwrap();
        assert!(!put(&dir, "InterVariable.ttf", &mut files).unwrap());
        assert_eq!(fs::read(&path).unwrap(), font);
        let left: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["InterVariable.ttf"]);
        assert!(put(&dir, "nope.exe", &mut files).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// The new file cannot take the place of the old one (another program, an antivirus, holds it without letting
    /// it be renamed): the old program stays where it was, never a folder without it.
    #[test]
    fn a_new_file_that_cannot_be_moved_in_leaves_the_old_one_in_place() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = env::temp_dir().join(format!("plume-setup-held-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("plume-fex.exe");
        fs::write(&path, b"MZ old version").unwrap();
        // FILE_SHARE_READ | FILE_SHARE_WRITE, no FILE_SHARE_DELETE: it can be written, not renamed
        let held = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(1 | 2).open(dir.join("plume-fex.new")).unwrap();
        assert!(write_file(&path, b"MZ new version").is_err());
        assert_eq!(fs::read(&path).ok().as_deref(), Some(&b"MZ old version"[..]), "the installed program must still be there");
        drop(held);
        // once let go, the update goes through and nothing is left aside
        assert!(!write_file(&path, b"MZ new version").unwrap());
        assert_eq!(fs::read(&path).unwrap(), b"MZ new version");
        let left: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["plume-fex.exe"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Writing the new file fails partway (a full disk; here another program locks a range of it): the error comes
    /// back, the installed program is untouched, and no partial *.new is left in the programs folder.
    #[test]
    fn a_new_file_that_cannot_be_written_whole_leaves_nothing_behind() {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        #[link(name = "kernel32", kind = "raw-dylib")]
        unsafe extern "system" {
            fn LockFile(file: *mut std::ffi::c_void, offset_low: u32, offset_high: u32, len_low: u32, len_high: u32) -> i32;
        }
        let dir = env::temp_dir().join(format!("plume-setup-partial-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("plume-fex.exe");
        fs::write(&path, b"MZ old version").unwrap();
        // shared for everything (it can be opened, written and deleted), but bytes 1000..2000 are locked: a write
        // that reaches them fails
        let held = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(1 | 2 | 4).open(dir.join("plume-fex.new")).unwrap();
        assert_ne!(unsafe { LockFile(held.as_raw_handle(), 1000, 0, 1000, 0) }, 0);
        let new: Vec<u8> = (0..5000u32).map(|i| i as u8).collect();
        assert!(write_file(&path, &new).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"MZ old version", "the installed program must still be there");
        drop(held);
        let left: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["plume-fex.exe"], "no partial new file left behind");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// The new file is flushed to the disk before it takes the old one's place: after a power cut, the program is
    /// the old one or the whole new one, never an empty or zeroed file. (A flush cannot be watched from a test: this
    /// reads the code path of `write_file`.)
    #[test]
    fn the_new_file_reaches_the_disk_before_it_takes_the_old_ones_place() {
        let src = include_str!("main.rs");
        let start = src.find("\nfn write_file(").expect("write_file");
        let body = &src[start..start + src[start..].find("\n}").expect("end of write_file")];
        let flush = body.find(".sync_all()").expect("the new file is flushed with sync_all");
        let swap = body.find("fs::rename(&new, path)").expect("the new file is renamed in");
        assert!(flush < swap, "flushed before it is renamed in");
        assert!(!body.contains("fs::write("), "fs::write does not flush");
    }
}
