//! Les applications de la suite, le dossier où elles sont installées, et ce que Windows en sait : raccourcis du menu
//! Démarrer et entrée « Plume Suite » dans Paramètres › Applications.
//!
//! Tout est installé pour l'utilisateur courant, sans droits administrateur, dans %LOCALAPPDATA%\Programs\Plume (le
//! dossier de Plume Web depuis toujours). Les fichiers eux-mêmes sont écrits par PlumeSetup.exe, dont une copie reste
//! dans ce dossier : Plume Suite s'en sert pour installer une application sans rien télécharger.

use crate::i18n::Strings;
use plume_update::place;
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Condvar, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
};
use windows::{
    Win32::{
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile, STGM_READ},
            Registry::{HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RRF_RT_REG_SZ, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW},
        },
        UI::Shell::{FOLDERID_Desktop, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, SHGetPathFromIDListW, ShellLink},
    },
    core::{HSTRING, Interface},
};

/// Une application de la suite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum App {
    Web,
    Fex,
    Mail,
    Viewer,
    Music,
    Drop,
    Launcher,
    Passwords,
    Media,
    Task,
    Clean,
    Backup,
    Clipboard,
    Pdf,
    Calendar,
    Convert,
    Notepad,
    Cut,
    Create,
    Boost,
    Snap,
    Replay,
}

/// Nombre d'applications de la suite.
pub const COUNT: usize = 22;

/// Dans l'ordre des logos et des textes (l'ordre affiché est [`SHOWN`]).
pub const ALL: [App; COUNT] = [
    App::Web,
    App::Fex,
    App::Mail,
    App::Viewer,
    App::Music,
    App::Drop,
    App::Launcher,
    App::Passwords,
    App::Media,
    App::Task,
    App::Clean,
    App::Backup,
    App::Clipboard,
    App::Pdf,
    App::Calendar,
    App::Convert,
    App::Notepad,
    App::Cut,
    App::Create,
    App::Boost,
    App::Snap,
    App::Replay,
];
/// The order of the apps in the window and in its sentences: group after group (`list::GROUPS`), then [`RETIRED`].
pub const SHOWN: [usize; COUNT] = [0, 2, 6, 7, 12, 1, 5, 15, 11, 4, 20, 21, 17, 18, 3, 10, 19, 13, 8, 14, 16, 9];

/// The apps that get no more updates since 2.3.1. The Apps page keeps them in a closed section at its end; whoever
/// has one keeps it, with its data, and can still open, repair, move or remove it. The installer still carries their
/// last version. Never offered with the others ("Install all").
pub const RETIRED: [App; 5] = [App::Pdf, App::Media, App::Calendar, App::Notepad, App::Task];

/// Nom de la ligne de commande, nom affiché, programme, raccourci du menu Démarrer (dans l'ordre de [`ALL`]).
const INFO: [(&str, &str, &str, &str); COUNT] = [
    ("web", "Plume Web", "plume.exe", "Plume Web.lnk"),
    ("fex", "Plume FEx", "plume-fex.exe", "Plume FEx.lnk"),
    ("mail", "Plume Mail", "plume-mail.exe", "Plume Mail.lnk"),
    ("viewer", "Plume Viewer", "plume-viewer.exe", "Plume Viewer.lnk"),
    ("music", "Plume Music", "plume-music.exe", "Plume Music.lnk"),
    ("drop", "Plume Drop", "plume-drop.exe", "Plume Drop.lnk"),
    ("launcher", "Plume Launcher", "plume-launcher.exe", "Plume Launcher.lnk"),
    ("passwords", "Plume Passwords", "plume-passwords.exe", "Plume Passwords.lnk"),
    ("media", "Plume Media", "plume-media.exe", "Plume Media.lnk"),
    ("task", "Plume Task", "plume-task.exe", "Plume Task.lnk"),
    ("clean", "Plume Clean", "plume-clean.exe", "Plume Clean.lnk"),
    ("backup", "Plume Backup", "plume-backup.exe", "Plume Backup.lnk"),
    ("clipboard", "Plume Clipboard", "plume-clipboard.exe", "Plume Clipboard.lnk"),
    ("pdf", "Plume PDF", "plume-pdf.exe", "Plume PDF.lnk"),
    ("calendar", "Plume Calendar", "plume-calendar.exe", "Plume Calendar.lnk"),
    ("convert", "Plume Convert", "plume-convert.exe", "Plume Convert.lnk"),
    ("notepad", "Plume Notepad", "plume-notepad.exe", "Plume Notepad.lnk"),
    ("cut", "Plume Cut", "plume-cut.exe", "Plume Cut.lnk"),
    ("create", "Plume Create", "plume-create.exe", "Plume Create.lnk"),
    ("boost", "Plume Boost", "plume-boost.exe", "Plume Boost.lnk"),
    ("snap", "Plume Snap", "plume-snap.exe", "Plume Snap.lnk"),
    ("replay", "Plume Replay", "plume-replay.exe", "Plume Replay.lnk"),
];

/// Plume Mail fait partie de toute version, sauf compilation avec `PLUME_WITH_MAIL=0` (comme pour l'installeur).
pub fn mail_ready() -> bool {
    option_env!("PLUME_WITH_MAIL") != Some("0")
}

/// Ce qui ne marche pas encore, et pourquoi (un texte de [`Strings`], donc dans chaque langue) : la carte porte la
/// pastille « Broken » / « En panne » et cette ligne. L'application reste installable, ouvrable et retirable.
/// Réparée, sa ligne s'enlève d'ici.
pub const BROKEN: &[(App, Why)] = &[(App::Viewer, |s| s.broken_viewer)];

/// Le texte de [`Strings`] qui dit ce qui ne marche pas.
pub type Why = fn(&Strings) -> &'static str;

impl App {
    /// L'application peut être installée par cette version (sinon : « Bientôt »).
    pub fn available(self) -> bool {
        self != App::Mail || mail_ready()
    }
    /// It gets no more updates ([`RETIRED`]).
    pub fn retired(self) -> bool {
        RETIRED.contains(&self)
    }
    /// Ce qui ne marche pas encore dans l'application ([`BROKEN`]).
    pub fn broken(self) -> Option<Why> {
        BROKEN.iter().find(|(a, _)| *a == self).map(|(_, why)| *why)
    }
    /// La ligne montrée sous la carte, dans la langue de `s`.
    pub fn broken_why(self, s: &Strings) -> Option<&'static str> {
        self.broken().map(|why| why(s))
    }
}

impl App {
    /// Nom court, celui de la ligne de commande de PlumeSetup.exe (`--install fex`).
    pub fn key(self) -> &'static str {
        INFO[self as usize].0
    }
    pub fn name(self) -> &'static str {
        INFO[self as usize].1
    }
    pub fn exe_name(self) -> &'static str {
        INFO[self as usize].2
    }
    pub fn exe(self) -> PathBuf {
        install_dir().join(self.exe_name())
    }
    pub fn installed(self) -> bool {
        self.exe().is_file()
    }
    /// Raccourci du menu Démarrer. Celui de Plume Web (« Plume Web.lnk ») est géré par le navigateur lui-même.
    pub fn shortcut(self) -> &'static str {
        INFO[self as usize].3
    }
    /// Les applications dont elle a besoin : PlumeSetup.exe les installe avec elle (Plume Boost garde une copie des
    /// réglages qu'il change avec Plume Backup). Les liens facultatifs (« Ouvrir dans Plume Cut » de Plume Media…)
    /// n'en font pas partie : ils se cachent quand l'autre application manque.
    pub fn needs(self) -> &'static [App] {
        match self {
            App::Boost => &[App::Backup],
            _ => &[],
        }
    }
    /// Les applications installées qui ont besoin de celle-ci.
    pub fn needed_by(self) -> Vec<App> {
        ALL.iter().copied().filter(|a| a.needs().contains(&self) && a.installed()).collect()
    }
    /// Les types de fichiers que l'application peut ouvrir à la place des applications de Windows (« Set as
    /// default »). Plume FEx ouvre les dossiers par son propre moyen (`--make-default`).
    pub fn defaults(self) -> Option<&'static plume_defaults::Spec> {
        match self {
            App::Media => Some(&plume_defaults::MEDIA),
            App::Music => Some(&plume_defaults::MUSIC),
            App::Pdf => Some(&plume_defaults::PDF),
            App::Notepad => Some(&plume_defaults::NOTEPAD),
            App::Cut => Some(&plume_defaults::CUT),
            App::Create => Some(&plume_defaults::CREATE),
            _ => None,
        }
    }
}

fn local_appdata() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

pub fn install_dir() -> PathBuf {
    local_appdata().join("Programs").join("Plume")
}

/// The data of every Plume app: %LOCALAPPDATA%\Plume (each app has its folder in it).
pub fn plume_data() -> PathBuf {
    local_appdata().join("Plume")
}

/// Données de la suite (téléchargements de mise à jour) : %LOCALAPPDATA%\Plume\Suite.
pub fn data_dir() -> PathBuf {
    local_appdata().join("Plume").join("Suite")
}

/// Un fichier qu'une mise à jour a mis de côté parce qu'il tournait encore : `nom.old`, `nom.old1`… `nom.old9`
/// (stale.rs finds the apps that still run one).
fn set_aside(name: &Path) -> bool {
    name.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        let e = e.to_ascii_lowercase();
        e == "old" || (e.len() == 4 && e.starts_with("old") && e.as_bytes()[3].is_ascii_digit())
    })
}

/// Ce que les mises à jour laissent derrière elles, dans `programs` (les fichiers mis de côté) et dans `updates`
/// (les installeurs téléchargés, 10 Mo chacun). Un fichier encore ouvert résiste : il partira une autre fois.
/// Rend le nombre de fichiers effacés. An update that was cut half way first: every program goes back in its place, and
/// a file set aside that is the only copy of its program stays.
fn tidy_in(programs: &Path, updates: Option<&Path>) -> usize {
    let exes: Vec<&str> = ALL.iter().map(|a| a.exe_name()).chain(OTHERS).collect();
    place::recover(programs, exes);
    let files = |dir: &Path| fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect::<Vec<_>>();
    let old = files(programs).into_iter().filter(|p| set_aside(p) && !place::needed(p));
    old.chain(updates.map(files).unwrap_or_default()).filter(|p| fs::remove_file(p).is_ok()).count()
}

/// Who tidies: the installed suite, or a test build in its sandbox (stale.rs). A development build touches nothing.
fn may_tidy() -> bool {
    running_installed() || crate::stale::test_sandbox()
}

/// Au démarrage de la suite installée, avant qu'elle ne télécharge quoi que ce soit : voir [`tidy_in`].
pub fn tidy() {
    if may_tidy() && !another_installer() {
        tidy_in(&install_dir(), Some(&data_dir().join("updates")));
    }
}

/// After "Restart them" (stale.rs): the old programs of the apps that were restarted are free now and go, like at
/// start. Only those: an update may be downloading into `updates` meanwhile.
pub fn tidy_old() {
    if may_tidy() && !another_installer() {
        tidy_in(&install_dir(), None);
    }
}

/// The files of the programs folder that are not an app's.
const OTHERS: [&str; 6] = ["plume-suite.exe", "WebView2Loader.dll", "InterVariable.ttf", "InterVariable-OFL.txt", "PlumeSetup.exe", "PlumeSetup.previous.exe"];

/// An installer is writing in the programs folder, whoever started it (it holds a mutex while it works): its files
/// are left alone meanwhile.
pub fn another_installer() -> bool {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE},
    };
    unsafe {
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &HSTRING::from(place::lock_name(&install_dir()))) {
            Ok(h) => {
                let _ = CloseHandle(h);
                true
            }
            Err(_) => false,
        }
    }
}

/// La copie de l'installeur gardée à côté des applications.
pub fn setup() -> PathBuf {
    install_dir().join("PlumeSetup.exe")
}

pub fn suite_exe() -> PathBuf {
    install_dir().join("plume-suite.exe")
}

/// Plume Suite tourne depuis son dossier d'installation (et non depuis un build de développement).
pub fn running_installed() -> bool {
    let key = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    std::env::current_exe().ok().and_then(|e| e.parent().map(key)).is_some_and(|d| d == key(&install_dir()))
}

const NO_WINDOW: u32 = 0x0800_0000;

/// An installer (or an app's own registration) started by this hub is running. Two at once would write the same
/// programs and the same `.new` files (an app's card while an update installs, F5 during an update, Repair).
static INSTALLER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The turn of one installer: the next can start once it is dropped (at the end of the thread that ran it).
pub struct InstallerTurn(());

impl Drop for InstallerTurn {
    fn drop(&mut self) {
        INSTALLER.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Takes the turn, or None while another installer runs.
pub fn installer_turn() -> Option<InstallerTurn> {
    use std::sync::atomic::Ordering::SeqCst;
    INSTALLER.compare_exchange(false, true, SeqCst, SeqCst).ok().map(|_| InstallerTurn(()))
}

pub fn installer_running() -> bool {
    INSTALLER.load(std::sync::atomic::Ordering::SeqCst)
}

/// Work that reaches its end even when the window closes meanwhile: moving the files of a restore, installing,
/// starting again the apps that were closed. The end of `main` waits for it ([`Finish::end`]): a thread cut there
/// would leave the work half done. Held for the short part only, never during a download; long work that cleans up
/// behind itself when it is cancelled gives its flag ([`finish_or_stop`]).
pub struct Finish {
    /// How much of this work is under way, and whether the program is ending (nothing new starts then).
    state: Mutex<(usize, bool)>,
    /// What stops the long work, raised when the program ends.
    stops: Mutex<Vec<Weak<AtomicBool>>>,
    done: Condvar,
}

/// Dropped when the work is over.
pub struct Hold<'a>(&'a Finish);

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        self.0.state.lock().unwrap_or_else(|e| e.into_inner()).0 -= 1;
        self.0.done.notify_all();
    }
}

impl Finish {
    const fn new() -> Finish {
        Finish { state: Mutex::new((0, false)), stops: Mutex::new(Vec::new()), done: Condvar::new() }
    }

    fn hold(&self) -> Option<Hold<'_>> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.1 {
            return None;
        }
        s.0 += 1;
        Some(Hold(self))
    }

    fn hold_or_stop(&self, stop: &Arc<AtomicBool>) -> Option<Hold<'_>> {
        // (its flag is there before the work counts: an end that waits for the one has raised the other)
        let mut stops = self.stops.lock().unwrap_or_else(|e| e.into_inner());
        stops.retain(|s| s.strong_count() > 0);
        stops.push(Arc::downgrade(stop));
        self.hold()
    }

    /// Waits for the work under way; from here on, none starts.
    fn end(&self) {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).1 = true;
        for stop in self.stops.lock().unwrap_or_else(|e| e.into_inner()).iter().filter_map(Weak::upgrade) {
            stop.store(true, Ordering::Relaxed);
        }
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while s.0 > 0 {
            s = self.done.wait(s).unwrap_or_else(|e| e.into_inner());
        }
    }
}

static FINISH: Finish = Finish::new();

/// To hold during work that must not be cut. None: the program is ending, the caller gives up before touching
/// anything.
pub fn must_finish() -> Option<Hold<'static>> {
    FINISH.hold()
}

/// [`must_finish`] for long work (saving a file, unpacking one): a closed window raises `stop`, and waits only until
/// that work has stopped and deleted what it had half written.
pub fn finish_or_stop(stop: &Arc<AtomicBool>) -> Option<Hold<'static>> {
    FINISH.hold_or_stop(stop)
}

/// At the end of `main`, once the window is gone and before [`relaunch`].
pub fn finish_work() {
    FINISH.end();
}

/// Lance l'installeur gardé dans le dossier avec ces arguments et attend qu'il ait fini. Rend son code de sortie.
pub fn run_setup(args: &[&str]) -> Result<i32, String> {
    let setup = setup();
    if !setup.is_file() {
        return Err("missing-setup".into());
    }
    plume_update::run_installer(&setup, args)
}

/// Lance une application installée avec ces arguments, sans fenêtre de console, et attend sa fin
/// (`--register-defaults`). Rend son code de sortie.
pub fn run_app(app: App, args: &[&str]) -> Result<i32, String> {
    let st = Command::new(app.exe()).args(args).current_dir(install_dir()).creation_flags(NO_WINDOW).status().map_err(|e| e.to_string())?;
    Ok(st.code().unwrap_or(-1))
}

/// L'explication de « Set as default » a été montrée une fois : elle ne revient plus.
pub fn defaults_explained() -> bool {
    data_dir().join("defaults-explained").is_file()
}

pub fn set_defaults_explained() {
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(data_dir().join("defaults-explained"), b"1");
}

/// Plume Suite to start again once this window is gone (after an update, or after going back a version), with
/// these arguments. Started by [`relaunch`] when the window's loop has ended: the window is destroyed by then, so the
/// new program (whatever its version) never finds it and hands itself over to it instead of opening.
static RELAUNCH: Mutex<Option<Vec<&'static str>>> = Mutex::new(None);

/// Says to the new window that the person was doing something else: it opens behind it, without the keyboard.
pub const BEHIND: &str = "--behind";

/// Asks for [`relaunch`] (the window is then closed by the caller). `in_front`: this window is the one the person is
/// using, and the new one takes its place there.
pub fn relaunch_after_close(args: &[&'static str], in_front: bool) {
    *RELAUNCH.lock().unwrap_or_else(|e| e.into_inner()) = Some(relaunch_args(args, in_front));
}

/// (a Plume Suite from before 2.4.0 does not look at [`BEHIND`])
fn relaunch_args(args: &[&'static str], in_front: bool) -> Vec<&'static str> {
    args.iter().copied().chain((!in_front).then_some(BEHIND)).collect()
}

/// The command that starts the installed Plume Suite again: the program itself, no shell in between.
fn relaunch_command(args: &[&str]) -> Command {
    let mut c = Command::new(suite_exe());
    c.args(args).current_dir(install_dir());
    c
}

/// At the end of `main`, once the window is destroyed: starts Plume Suite again if it was asked for.
pub fn relaunch() {
    let asked = RELAUNCH.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(args) = asked {
        let _ = relaunch_command(&args).spawn();
    }
}

/// Ouvre une application installée.
pub fn open(app: App) -> bool {
    Command::new(app.exe()).current_dir(install_dir()).spawn().is_ok()
}

// ───────────────────────── Windows : raccourcis et Paramètres › Applications ─────────────────────────

/// Clé de l'entrée dans Paramètres › Applications. Celle de Plume Web depuis toujours : la suite la reprend, pour
/// qu'une seule entrée existe. PLUME_SUITE_TEST_KEY (essais) écrit dans une clé à part.
pub fn uninstall_key() -> String {
    let name = if std::env::var_os("PLUME_SUITE_TEST_KEY").is_some() { "PlumeSuiteTest" } else { "Plume" };
    format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{name}")
}

pub fn start_menu() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(local_appdata).join(r"Microsoft\Windows\Start Menu\Programs")
}

fn desktop() -> Option<PathBuf> {
    // PLUME_SUITE_DESKTOP (essais) : un autre dossier que le vrai bureau
    if let Some(d) = std::env::var_os("PLUME_SUITE_DESKTOP") {
        return Some(PathBuf::from(d));
    }
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

fn shortcut(lnk: &Path, exe: &Path, description: &str) -> windows::core::Result<()> {
    if let Some(d) = lnk.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    unsafe {
        let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        sl.SetPath(&HSTRING::from(exe))?;
        if let Some(d) = exe.parent() {
            sl.SetWorkingDirectory(&HSTRING::from(d))?;
        }
        sl.SetIconLocation(&HSTRING::from(exe), 0)?;
        sl.SetDescription(&HSTRING::from(description))?;
        sl.cast::<IPersistFile>()?.Save(&HSTRING::from(lnk), true)
    }
}

/// Where a shortcut points (None: not a shortcut, or unreadable).
fn link_target(lnk: &Path) -> Option<String> {
    unsafe {
        let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        sl.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(lnk), STGM_READ).ok()?;
        let pidl = sl.GetIDList().ok()?;
        let mut buf = [0u16; 260];
        let ok = SHGetPathFromIDListW(pidl, &mut buf).as_bool();
        CoTaskMemFree(Some(pidl as _));
        ok.then(|| String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())]))
    }
}

/// The app's shortcut on the desktop (the card's "Add to desktop"), named like its Start menu one.
pub fn desktop_link(app: App) -> Option<PathBuf> {
    desktop().map(|d| link_in(&d, app))
}

/// The app's shortcut in a folder: "Plume Clipboard.lnk".
pub fn link_in(dir: &Path, app: App) -> PathBuf {
    dir.join(app.shortcut())
}

pub fn on_desktop(app: App) -> bool {
    desktop_link(app).is_some_and(|l| l.is_file())
}

/// Adds or removes the app's desktop shortcut (the same kind of shortcut as the Start menu's).
pub fn set_on_desktop(app: App, on: bool) -> bool {
    let Some(lnk) = desktop_link(app) else { return false };
    if on {
        shortcut(&lnk, &app.exe(), app.name()).is_ok() && lnk.is_file()
    } else {
        let _ = std::fs::remove_file(&lnk);
        !lnk.exists()
    }
}

/// Desktop shortcuts to apps that are gone (`all`: to every app) are removed; only those that point to the app
/// in the install folder (a shortcut of the person's own, to something else, stays).
fn clean_desktop(all: bool) {
    for app in ALL.into_iter().filter(|a| all || !a.installed()) {
        if let Some(lnk) = desktop_link(app).filter(|l| l.is_file())
            && link_target(&lnk).is_some_and(|t| t.eq_ignore_ascii_case(&app.exe().to_string_lossy()))
        {
            let _ = std::fs::remove_file(lnk);
        }
    }
}

pub fn reg_sz(key: &str, name: &str, value: &str) -> bool {
    let w: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), REG_SZ.0, Some(w.as_ptr() as _), (w.len() * 2) as u32).is_ok() }
}

/// Une valeur texte de HKCU.
pub fn reg_text(key: &str, name: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut bytes = size_of_val(&buf) as u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut bytes))
    };
    r.is_ok().then(|| String::from_utf16_lossy(&buf[..(bytes as usize / 2).min(buf.len())]).trim_end_matches('\0').to_string())
}

fn reg_dword(key: &str, name: &str, value: u32) -> bool {
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), REG_DWORD.0, Some(&value as *const u32 as _), 4).is_ok() }
}

fn dir_kb(dir: &Path) -> u32 {
    std::fs::read_dir(dir).map(|r| r.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum::<u64>() / 1024).unwrap_or(0) as u32
}

/// `plume-suite.exe --register [--desktop]` (lancé par PlumeSetup.exe après chaque installation) : raccourcis de la
/// suite et des applications installées (ceux des applications retirées disparaissent), et l'entrée de la suite dans
/// Paramètres › Applications. Plume Web crée le sien, et ce qui fait de lui un navigateur, avec `plume.exe --register`.
pub fn register(with_desktop: bool) -> bool {
    let (dir, exe) = (install_dir(), suite_exe());
    let menu = start_menu();
    let mut ok = shortcut(&menu.join("Plume Suite.lnk"), &exe, "Plume Suite").is_ok();
    for app in ALL.into_iter().filter(|&a| a != App::Web) {
        let lnk = menu.join(app.shortcut());
        if app.installed() {
            ok &= shortcut(&lnk, &app.exe(), app.name()).is_ok();
        } else {
            let _ = std::fs::remove_file(lnk);
        }
    }
    if with_desktop && let Some(d) = desktop() {
        ok &= shortcut(&d.join("Plume Suite.lnk"), &exe, "Plume Suite").is_ok();
    }
    // an app removed takes its desktop shortcut (added from its card) with it
    clean_desktop(false);
    let key = uninstall_key();
    // la version que cette installation remplace (None : première installation), avant que l'entrée ne change
    let before = reg_text(&key, "DisplayVersion");
    crate::startup::registered(before.as_deref());
    let setup = format!("\"{}\"", setup().display());
    let repo = plume_update::REPO;
    ok &= reg_sz(&key, "DisplayName", "Plume Suite")
        && reg_sz(&key, "DisplayVersion", plume_update::SUITE_VERSION)
        && reg_sz(&key, "Publisher", repo.split('/').next().unwrap_or("Plume"))
        && reg_sz(&key, "DisplayIcon", &format!("{},0", exe.display()))
        && reg_sz(&key, "InstallLocation", &dir.display().to_string())
        && reg_sz(&key, "UninstallString", &format!("{setup} --uninstall-all"))
        && reg_sz(&key, "QuietUninstallString", &format!("{setup} --uninstall-all --quiet"))
        && reg_sz(&key, "URLInfoAbout", &format!("https://github.com/{repo}"))
        && reg_sz(&key, "URLUpdateInfo", &format!("https://github.com/{repo}/releases"))
        && reg_sz(&key, "HelpLink", &format!("https://github.com/{repo}/issues"))
        && reg_dword(&key, "EstimatedSize", dir_kb(&dir))
        && reg_dword(&key, "NoModify", 1)
        && reg_dword(&key, "NoRepair", 1);
    ok
}

/// `plume-suite.exe --unregister` (désinstallation de toute la suite) : raccourcis et entrée de Paramètres › Applications.
pub fn unregister() {
    let menu = start_menu();
    let _ = std::fs::remove_file(menu.join("Plume Suite.lnk"));
    for app in ALL.into_iter().filter(|&a| a != App::Web) {
        let _ = std::fs::remove_file(menu.join(app.shortcut()));
    }
    if let Some(d) = desktop() {
        let _ = std::fs::remove_file(d.join("Plume Suite.lnk"));
    }
    clean_desktop(true);
    crate::startup::unregistered();
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(uninstall_key()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_updates_leave_behind_goes() {
        assert!(set_aside(Path::new("plume-suite.old")) && set_aside(Path::new("plume-fex.OLD3")));
        for keep in ["plume-suite.exe", "plume-suite.new", "old", "notes.older", "a.old10", "PlumeSetup.previous.exe"] {
            assert!(!set_aside(Path::new(keep)), "{keep}");
        }
        let dir = std::env::temp_dir().join(format!("plume-suite-tidy-{}", std::process::id()));
        let (programs, updates) = (dir.join("programs"), dir.join("updates"));
        fs::create_dir_all(&programs).unwrap();
        fs::create_dir_all(updates.join("kept-folder")).unwrap();
        for f in ["plume-suite.exe", "plume-suite.old", "plume-launcher.old1", "PlumeSetup.previous.exe", "InterVariable.ttf"] {
            fs::write(programs.join(f), b"x").unwrap();
        }
        fs::write(updates.join("PlumeSetup-1.6.0.exe"), b"x").unwrap();
        fs::write(programs.join("plume-music.old2"), b"x").unwrap();
        // the programs only (after "Restart them"): what is being downloaded stays
        assert_eq!(tidy_in(&programs, None), 3);
        assert!(updates.join("PlumeSetup-1.6.0.exe").is_file());
        assert_eq!(tidy_in(&programs, Some(&updates)), 1);
        let mut left: Vec<String> = fs::read_dir(&programs).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["InterVariable.ttf", "PlumeSetup.previous.exe", "plume-suite.exe"]);
        // the folder itself stays (it also says an update was made here), and so does anything that is not a file
        assert!(updates.join("kept-folder").is_dir());
        assert_eq!(tidy_in(&programs, Some(&dir.join("missing"))), 0);
        // an update cut between "the old program aside" and "the new one in": the new one was not whole, so the old
        // program comes back instead of being deleted with the rest
        let whole = fs::read(std::env::current_exe().unwrap()).unwrap();
        fs::write(programs.join("plume-music.old"), &whole).unwrap();
        fs::write(programs.join("plume-music.new"), &whole[..whole.len() / 2]).unwrap();
        tidy_in(&programs, None);
        assert_eq!(fs::read(programs.join("plume-music.exe")).unwrap().len(), whole.len());
        assert!(!programs.join("plume-music.new").exists() && !programs.join("plume-music.old").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    /// The end of the program waits for the work under way, and lets none start after it.
    #[test]
    fn the_end_waits_for_the_work_under_way() {
        let f: &'static Finish = Box::leak(Box::new(Finish::new()));
        drop(f.hold().unwrap());
        let (one, two) = (f.hold().unwrap(), f.hold().unwrap());
        let end = std::thread::spawn(|| f.end());
        // it is waiting once nothing new may start
        while f.hold().is_some() {
            std::thread::yield_now();
        }
        drop(one);
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(!end.is_finished());
        drop(two);
        end.join().unwrap();
        assert!(f.hold().is_none());
    }

    /// Long work is told to stop when the window closes, and the end waits until it has cleaned up.
    #[test]
    fn long_work_is_stopped_at_the_end_and_waited_for() {
        let f: &'static Finish = Box::leak(Box::new(Finish::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let work = f.hold_or_stop(&stop).unwrap();
        let end = std::thread::spawn(|| f.end());
        while !stop.load(Ordering::Relaxed) {
            std::thread::yield_now();
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(!end.is_finished());
        drop(work);
        end.join().unwrap();
        assert!(f.hold_or_stop(&stop).is_none());
    }

    /// Starting again after an update runs the installed program itself with its arguments (no shell that would read
    /// `%` or `&` in the folder's name), and only when asked.
    #[test]
    fn starting_again_runs_the_program_itself() {
        let c = relaunch_command(&["--updated"]);
        assert_eq!(Path::new(c.get_program()), suite_exe());
        assert_eq!(c.get_args().collect::<Vec<_>>(), ["--updated"]);
        assert_eq!(c.get_current_dir(), Some(install_dir().as_path()));
        assert!(relaunch_command(&[]).get_args().next().is_none());
        assert_eq!(relaunch_args(&["--updated"], true), ["--updated"]);
        assert_eq!(relaunch_args(&["--updated"], false), ["--updated", BEHIND]);
        // nothing asked: nothing started
        assert!(RELAUNCH.lock().unwrap().is_none());
        relaunch();
    }

    #[test]
    fn layout() {
        assert!(install_dir().ends_with(r"Programs\Plume"));
        assert_eq!(App::Fex.exe().file_name().unwrap(), "plume-fex.exe");
        assert!(setup().ends_with(r"Programs\Plume\PlumeSetup.exe"));
        assert_eq!(ALL.iter().take(5).map(|a| a.key()).collect::<Vec<_>>(), ["web", "fex", "mail", "viewer", "music"]);
        // la table suit l'ordre de l'énumération, et chaque carte est montrée une fois
        for (i, app) in ALL.iter().enumerate() {
            assert_eq!(*app as usize, i);
            assert!(app.exe_name().starts_with("plume"), "{}", app.key());
        }
        let mut shown = SHOWN.to_vec();
        shown.sort();
        assert_eq!(shown, (0..COUNT).collect::<Vec<_>>());
        assert_eq!(App::Pdf.exe().file_name().unwrap(), "plume-pdf.exe");
        // no app that goes on needs one that gets no more updates, and these come last
        assert!(ALL.iter().filter(|a| !a.retired()).all(|a| a.needs().iter().all(|n| !n.retired())));
        assert_eq!(SHOWN[COUNT - RETIRED.len()..], RETIRED.map(|a| a as usize));
        // l'application qui s'enregistre est bien celle que la carte installe
        for app in ALL {
            if let Some(spec) = app.defaults() {
                assert_eq!(spec.exe, app.exe_name());
                assert_eq!(spec.app, app.name());
            }
        }
        // Plume Mail est dans toute version normale, et n'est pas reléguée au bout de la liste
        assert_eq!(App::Mail.available(), option_env!("PLUME_WITH_MAIL") != Some("0"));
        assert!(SHOWN.iter().position(|&i| i == App::Mail as usize).unwrap() < 8);
        for (app, why) in BROKEN {
            assert!([false, true].iter().all(|&fr| !why(crate::i18n::strings(fr)).is_empty()) && app.broken().is_some());
        }
        assert!(App::Fex.broken().is_none());
        assert!(App::Fex.defaults().is_none() && App::Web.defaults().is_none());
        assert!(!running_installed()); // les essais tournent depuis target\
        assert!(uninstall_key().ends_with(r"\Uninstall\Plume") || std::env::var_os("PLUME_SUITE_TEST_KEY").is_some());
    }
}
