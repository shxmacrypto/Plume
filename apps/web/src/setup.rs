// Plume installé : raccourcis, entrée dans Paramètres › Applications, désinstallation, ménage après une mise à jour.
// PlumeSetup.exe copie les fichiers dans %LOCALAPPDATA%\Programs\Plume (sans droits administrateur),
// puis lance `plume.exe --register` pour tout le reste.
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};
use windows::{
    Win32::{
        Foundation::CloseHandle,
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile},
            Registry::{HKEY, HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW},
            Threading::{CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE},
        },
        UI::{
            Shell::{FOLDERID_Desktop, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellLink},
            WindowsAndMessaging::{IDYES, MB_DEFBUTTON2, MB_ICONINFORMATION, MB_ICONQUESTION, MB_ICONWARNING, MB_YESNO, MESSAGEBOX_STYLE, MessageBoxW},
        },
    },
    core::{HSTRING, Interface},
};

const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Plume";
/// Présent tant qu'un Plume tourne (PlumeSetup.exe et la désinstallation le vérifient).
pub const MUTEX: &str = r"Local\PlumeBrowser";
const NO_WINDOW: u32 = 0x0800_0000;

fn local_appdata() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

/// Essais de l'installeur : PLUME_SETUP_SANDBOX, la même règle que PlumeSetup.exe (launcher) : rien au-delà des
/// fichiers du bac à sable (pas de registre, pas de raccourci du vrai Bureau). Seulement dans un bac à sable, c'est-à-
/// dire avec un LOCALAPPDATA qui n'est pas celui de cette personne : laissé dans son environnement, il ferait sauter
/// le ménage d'une vraie désinstallation.
pub fn sandbox() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| sandbox_for(std::env::var_os("PLUME_SETUP_SANDBOX").is_some(), &local_appdata(), real_local_appdata().as_deref()))
}

fn sandbox_for(asked: bool, local: &Path, real: Option<&Path>) -> bool {
    asked && real.is_none_or(|real| !same_dir(real, local))
}

/// Tests of downloads: in that same sandbox only, the files go to `<its LOCALAPPDATA>\Downloads`, never to the
/// person's real Downloads folder (WebView2's default, which nothing outside Plume can change). No path is read from
/// outside: the folder is derived from the sandbox, and a Plume started normally never has one.
pub fn sandbox_downloads() -> Option<PathBuf> {
    sandbox().then(|| local_appdata().join("Downloads"))
}

/// `name` in `dir`, or `name (2)`, `name (3)`… if it is taken (as Edge does): a download never replaces a file.
pub fn free_file(dir: &Path, name: &str) -> PathBuf {
    let name = Path::new(name).file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| "download".into());
    let p = Path::new(&name);
    let (stem, ext) = (p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), p.extension().map(|e| e.to_string_lossy().into_owned()));
    let mut f = dir.join(&name);
    let mut n = 2;
    while f.exists() && n < 10_000 {
        f = dir.join(match &ext {
            Some(e) => format!("{stem} ({n}).{e}"),
            None => format!("{stem} ({n})"),
        });
        n += 1;
    }
    f
}

/// This user's own %LOCALAPPDATA%, as Windows keeps it (not the environment variable).
fn real_local_appdata() -> Option<PathBuf> {
    let mut buf = vec![0u16; 1024];
    let mut bytes = (buf.len() * 2) as u32;
    // REG_SZ or REG_EXPAND_SZ (%USERPROFILE%\AppData\Local), expanded by RegGetValueW
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders"),
            &HSTRING::from("Local AppData"),
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
            None,
            Some(buf.as_mut_ptr() as _),
            Some(&mut bytes),
        )
    }
    .is_ok();
    ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..(bytes as usize / 2).min(buf.len())]).trim_end_matches('\0')))
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let key = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    key(a) == key(b)
}

/// Le nom du verrou « un Plume tourne » : dans un bac à sable, le sien (le vrai Plume Web de la personne, ouvert à
/// côté, ne bloque pas la désinstallation de celui du bac à sable).
fn mutex_name() -> String {
    if !sandbox() {
        return MUTEX.to_string();
    }
    let key = local_appdata().to_string_lossy().to_lowercase();
    let h = key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    format!("{MUTEX}-{h:016x}")
}

/// Programme : %LOCALAPPDATA%\Programs\Plume (dossier standard des applications par utilisateur).
pub fn install_dir() -> PathBuf {
    local_appdata().join("Programs").join("Plume")
}

/// Données de l'utilisateur (favoris, historique, coffre, extensions) : elles survivent aux mises à jour.
pub fn data_dir() -> PathBuf {
    local_appdata().join("Plume")
}

pub fn exe() -> PathBuf {
    install_dir().join("plume.exe")
}

/// Plume Suite est installée à côté : c'est elle qui tient l'entrée de Paramètres › Applications, et le dossier
/// contient d'autres applications. Plume Web ne s'occupe alors que de ses propres fichiers.
pub fn in_suite() -> bool {
    suite_in(&install_dir())
}

fn suite_in(dir: &Path) -> bool {
    // An update can replace the hub last. Other programs still share this folder and the entry in Settings.
    std::fs::read_dir(dir).into_iter().flatten().flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        (name == "plumesetup.exe" || (name.starts_with("plume-") && name.ends_with(".exe"))) && entry.path().is_file()
    })
}

/// The entry `key` of Settings › Apps is the browser's own. With Plume Suite the same key is the suite's.
fn web_entry(root: HKEY, key: &str) -> bool {
    let mut name = [0u16; 64];
    let mut bytes = std::mem::size_of_val(&name) as u32;
    let ok = unsafe {
        RegGetValueW(root, &HSTRING::from(key), &HSTRING::from("DisplayName"), RRF_RT_REG_SZ, None, Some(name.as_mut_ptr().cast()), Some(&mut bytes))
    }
    .is_ok();
    ok && name.iter().copied().take_while(|&c| c != 0).eq("Plume Web".encode_utf16())
}

/// The browser is gone: its own entry goes, the one of Plume Suite stays.
fn remove_entry(root: HKEY, key: &str) {
    if web_entry(root, key) {
        unsafe {
            let _ = RegDeleteTreeW(root, &HSTRING::from(key));
        }
    }
}

fn start_menu() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(local_appdata).join(r"Microsoft\Windows\Start Menu\Programs")
}

fn desktop() -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

/// Plume tourne depuis son dossier d'installation (et non depuis un build de développement).
pub fn installed() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let key = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
        std::env::current_exe().ok().and_then(|e| e.parent().map(key)).is_some_and(|d| d == key(&install_dir()))
    })
}

pub fn mark_running() {
    // la poignée reste ouverte jusqu'à la fermeture de Plume
    unsafe {
        let _ = CreateMutexW(None, false, &HSTRING::from(mutex_name()));
    }
}

pub fn running() -> bool {
    mutex_exists(&mutex_name())
}

/// A Plume Web whose windows are closed may still be at work (clearing at exit, last save): its end, 15 s at most.
/// To call before `mark_running`.
pub fn wait_for_the_one_closing() {
    let t0 = std::time::Instant::now();
    while running() && t0.elapsed().as_secs() < 15 {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

fn mutex_exists(name: &str) -> bool {
    unsafe {
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &HSTRING::from(name)) {
            Ok(h) => {
                let _ = CloseHandle(h);
                true
            }
            Err(_) => false,
        }
    }
}

fn reg_sz(name: &str, value: &str) -> bool {
    let w: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(UNINSTALL_KEY), &HSTRING::from(name), REG_SZ.0, Some(w.as_ptr() as _), (w.len() * 2) as u32).is_ok()
    }
}

fn reg_dword(name: &str, value: u32) -> bool {
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(UNINSTALL_KEY), &HSTRING::from(name), REG_DWORD.0, Some(&value as *const u32 as _), 4).is_ok() }
}

fn shortcut(lnk: &Path, exe: &Path) -> windows::core::Result<()> {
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
        sl.SetDescription(&HSTRING::from("Plume Web"))?;
        sl.cast::<IPersistFile>()?.Save(&HSTRING::from(lnk), true)
    }
}

fn dir_kb(dir: &Path) -> u32 {
    std::fs::read_dir(dir).map(|r| r.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum::<u64>() / 1024).unwrap_or(0) as u32
}

/// The shortcuts' file name: what Windows shows in the Start menu, its search and on the desktop.
const LNK: &str = "Plume Web.lnk";
const OLD_LNK: &str = "Plume.lnk";

/// `plume.exe --register [--desktop]` : raccourci du menu Démarrer (+ bureau à la première installation)
/// et entrée « Plume » dans Paramètres › Applications, avec sa version et sa désinstallation.
pub fn register(with_desktop: bool) -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    choose_lang(); // (the descriptions Windows shows in Default apps, written below)
    let (dir, exe) = (install_dir(), exe());
    let mut ok = shortcut(&start_menu().join(LNK), &exe).is_ok();
    // bac à sable : le menu Démarrer suit APPDATA (celui du bac à sable) ; ni Bureau ni registre réels
    if sandbox() {
        return ok;
    }
    // before 1.3.2 the shortcuts were named "Plume": the Start menu one goes, a desktop one is renamed (kept if it was there)
    let _ = std::fs::remove_file(start_menu().join(OLD_LNK));
    let old_desktop = desktop().map(|d| d.join(OLD_LNK)).filter(|p| p.is_file());
    if let Some(d) = desktop()
        && (with_desktop || old_desktop.is_some())
    {
        ok &= shortcut(&d.join(LNK), &exe).is_ok();
    }
    if let Some(p) = old_desktop {
        let _ = std::fs::remove_file(p);
    }
    let q = format!("\"{}\"", exe.display());
    let owner = crate::REPO.split('/').next().unwrap_or("Plume");
    ok &= in_suite()
        || reg_sz("DisplayName", "Plume Web")
            && reg_sz("DisplayVersion", crate::VERSION)
            && reg_sz("Publisher", owner)
            && reg_sz("DisplayIcon", &format!("{},0", exe.display()))
            && reg_sz("InstallLocation", &dir.display().to_string())
            && reg_sz("UninstallString", &format!("{q} --uninstall"))
            && reg_sz("QuietUninstallString", &format!("{q} --uninstall --quiet"))
            && reg_sz("URLInfoAbout", &format!("https://github.com/{}", crate::REPO))
            && reg_sz("URLUpdateInfo", &format!("https://github.com/{}/releases", crate::REPO))
            && reg_sz("HelpLink", &format!("https://github.com/{}/issues", crate::REPO))
            && reg_dword("EstimatedSize", dir_kb(&dir))
            && reg_dword("NoModify", 1)
            && reg_dword("NoRepair", 1);
    // proposé comme navigateur dans Applications par défaut (l'utilisateur choisit lui-même)
    crate::defbrowser::register(&exe);
    ok
}

/// Langue des boîtes de dialogue : celle choisie dans Plume Web, sinon celle de Plume (Plume Suite), sinon Windows.
fn choose_lang() {
    crate::i18n::set_from_file(&data_dir().join("plume.json"));
}

fn dialog(text: &str, style: MESSAGEBOX_STYLE) -> bool {
    unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from("Plume"), style) == IDYES }
}

/// `plume.exe --uninstall [--quiet]` (lancé depuis Paramètres › Applications).
pub fn uninstall(quiet: bool) -> i32 {
    choose_lang();
    let tr = crate::i18n::tr;
    if !quiet
        && !dialog(
            tr("Uninstall Plume Web?\n\nYour favorites, history and passwords are kept unless you choose to delete them in the next step."),
            MB_YESNO | MB_ICONQUESTION,
        )
    {
        return 1;
    }
    if running() {
        if !quiet {
            dialog(tr("Close Plume, then uninstall it again."), MB_ICONWARNING);
        }
        return 2;
    }
    let wipe = !quiet
        && dialog(
            tr(
                "Also delete Plume Web's data (favorites, history, its saved passwords, website sign-ins, extensions, settings)?\n\nThe other Plume apps keep their data. This can't be undone.",
            ),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        );

    // bac à sable : ses fichiers seulement (son menu Démarrer suit APPDATA) ; le vrai Bureau et le vrai registre
    // appartiennent au Plume Web installé de la personne
    let sandbox = sandbox();
    for name in [LNK, OLD_LNK] {
        let _ = std::fs::remove_file(start_menu().join(name));
        if let Some(d) = desktop().filter(|_| !sandbox) {
            let _ = std::fs::remove_file(d.join(name));
        }
    }
    if !sandbox {
        remove_entry(HKEY_CURRENT_USER, UNINSTALL_KEY);
        crate::defbrowser::unregister();
    }
    crate::media::sweep(&data_dir().join(crate::media::PARTS));
    remove_own(&data_dir(), &install_dir(), wipe);
    // Un exe en cours d'exécution ne peut pas s'effacer : cmd le fera une fois Plume fermé. Avec Plume Suite, seuls
    // les fichiers du navigateur partent ; le dossier garde les autres applications.
    let dir = install_dir();
    let mut clean = clean_programs(&dir);
    // (after the message: while it is open this program still runs, and its file cannot go)
    if !quiet {
        dialog(tr("Plume Web has been uninstalled."), MB_ICONINFORMATION);
    }
    let _ = clean.spawn();
    0
}

/// Removes the update files of the browser from the programs folder, and gives the command that deletes its program two
/// seconds later. Plume Music uses the same loader. The folder itself goes only when nothing else is in it. The path is
/// given in the environment: `cmd` would read a `%` written in the command.
fn clean_programs(dir: &Path) -> Command {
    let music = dir.join("plume-music.exe").is_file();
    for stem in ["plume", "WebView2Loader"] {
        if music && stem == "WebView2Loader" {
            continue;
        }
        let file = dir.join(stem);
        for ext in ["new", "old", "old1", "old2", "old3", "old4", "old5", "old6", "old7", "old8", "old9"] {
            let _ = std::fs::remove_file(file.with_extension(ext));
        }
    }
    let del = if music {
        r#"del /f /q "%PLUME_PROGRAMS%\plume.exe""#
    } else {
        r#"del /f /q "%PLUME_PROGRAMS%\plume.exe" "%PLUME_PROGRAMS%\WebView2Loader.dll" & rmdir "%PLUME_PROGRAMS%""#
    };
    let mut cmd = Command::new("cmd");
    cmd.env("PLUME_PROGRAMS", dir)
        .raw_arg(format!("/d /v:off /c ping -n 3 127.0.0.1 >nul & {del}"))
        .current_dir(std::env::temp_dir())
        .creation_flags(NO_WINDOW);
    cmd
}

/// The browser's own data in the Plume folder (%LOCALAPPDATA%\Plume), which also holds every other Plume app's
/// folder (Passwords, Music, Suite…): only these go when the person asks to delete Plume Web's data. Read from
/// the code that writes them: main.rs (plume.json, stats.json, vault.bin, extensions, the WebView2 profile
/// EBWebView with the containers' profiles), vault.rs (hello.bin), tabs07.rs (archive, sessions, notes),
/// look07.rs (todo, custom, the new tab page's pictures), tools07.rs (the reading list).
const OWN_FILES: &[&str] = &[
    "plume.json",
    "archive.json",
    "sessions.json",
    "todo.json",
    "custom.json",
    "stats.json",
    "reading.json",
    "notes.json",
    "notes.bin",
    "vault.bin",
    "hello.bin",
    "ntp-daily.jpg",
    "ntp-daily.json",
    "ntp-bg.jpg",
    "ntp-bg.jpeg",
    "ntp-bg.png",
    "ntp-bg.webp",
    "ntp-bg.gif",
    // what a save cut short leaves (`save_json`, the vault and notes write `<name>.tmp` first)
    "plume.tmp",
    "archive.tmp",
    "sessions.tmp",
    "todo.tmp",
    "custom.tmp",
    "stats.tmp",
    "reading.tmp",
    "notes.tmp",
    "vault.tmp",
    "hello.tmp",
    "ntp-daily.tmp",
    "clear-pending.json",
    "clear-pending.tmp",
    "clear-sites.json",
    "clear-sites.tmp",
    "media-parts.json",
    "media-parts.tmp",
    // the copies (store.rs, vault.rs) and the mark of a Plume Web that is running (recover.rs)
    "plume.bak",
    "plume.open",
    "vault.bak",
];
const OWN_DIRS: &[&str] = &["EBWebView", "extensions", "reading"];
/// Parts of the program kept next to the data, never data: the copies unpacked by the old standalone Plume.exe
/// (≤ 0.5) and the downloaded installers. They always go.
const PROGRAM_DIRS: &[&str] = &["app", "updates"];
/// The downloaded tools (yt-dlp, FFmpeg) are shared: Plume Music, Plume Convert and Plume Cut use them too.
const TOOLS: &str = "tools";
const TOOLS_USERS: &[&str] = &["plume-music.exe", "plume-convert.exe", "plume-cut.exe"];

/// What Plume Web's uninstall removes from `data` (the Plume folder), `programs` being the folder of the programs:
/// the program's parts, the shared tools when no other app that uses them is installed, and with `wipe` the
/// browser's own data. Never another app's folder, whether Plume Web was installed alone or with the suite.
fn own_paths(data: &Path, programs: &Path, wipe: bool) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = PROGRAM_DIRS.iter().map(|d| data.join(d)).collect();
    if !TOOLS_USERS.iter().any(|exe| programs.join(exe).is_file()) {
        out.push(data.join(TOOLS));
    }
    if wipe {
        // files set aside because they were damaged (store.rs)
        for f in OWN_FILES {
            out.extend((1..=crate::store::ASIDE).map(|n| crate::store::aside(&data.join(f), n)));
        }
        out.extend(OWN_DIRS.iter().chain(OWN_FILES).map(|n| data.join(n)));
    }
    out
}

/// Removes what [`own_paths`] lists; the Plume folder itself only if nothing else is left in it.
fn remove_own(data: &Path, programs: &Path, wipe: bool) {
    for p in own_paths(data, programs, wipe) {
        if p.is_dir() {
            let _ = std::fs::remove_dir_all(&p);
        } else {
            let _ = std::fs::remove_file(&p);
        }
    }
    let _ = std::fs::remove_dir(data); // (refused while another app's folder is there)
}

/// Au démarrage de la version installée : efface les fichiers mis de côté par la mise à jour précédente,
/// les copies décompressées par l'ancien Plume.exe autonome (≤ 0.5) et les installeurs téléchargés.
pub fn cleanup() {
    let start = std::time::SystemTime::now();
    // après un redémarrage, l'ancienne version met un instant à se fermer
    std::thread::sleep(std::time::Duration::from_secs(5));
    if !installing(&install_dir()) {
        remove_replaced(&install_dir());
    }
    let _ = std::fs::remove_dir_all(data_dir().join("app"));
    remove_older(&data_dir().join("updates"), start);
}

/// An installer is writing in the programs folder `dir` (it holds a mutex while it works).
fn installing(dir: &Path) -> bool {
    mutex_exists(&plume_update::place::lock_name(dir))
}

/// Removes from the programs folder `dir` the browser's own files that an update set aside while they ran. The files of
/// the other apps are Plume Suite's to tidy, and what an update cut half way still needs stays (plume_update::place).
fn remove_replaced(dir: &Path) {
    for p in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
        let part = |x: Option<&std::ffi::OsStr>| x.and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
        let own = matches!(part(p.file_stem()).as_str(), "plume" | "webview2loader");
        if own && part(p.extension()).starts_with("old") && !plume_update::place::needed(&p) {
            let _ = std::fs::remove_file(&p);
        }
    }
}

/// Removes what was in `dir` before `start` (an update may be downloading there already), then `dir` if it is empty.
fn remove_older(dir: &Path, start: std::time::SystemTime) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t >= start) {
            continue;
        }
        let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
    }
    let _ = std::fs::remove_dir(dir);
}

#[cfg(test)]
mod tests {
    /// The real command, in folders of a test whose names hold what `cmd` could read as its own.
    #[test]
    fn uninstalling_leaves_every_file_that_is_not_the_browsers() {
        let root = std::env::temp_dir().join(format!("plume-web-programs-{} 100%TEMP% & (é) !x! ^", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let files = ["plume.exe", "plume.new", "plume.old3", "plume.older", "WebView2Loader.dll", "WebView2Loader.old"];
        let left = |d: &Path| {
            let mut l: Vec<String> = fs::read_dir(d).into_iter().flatten().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            l.sort();
            l
        };
        // what else is in the folder, is that the suite, what stays
        type Case = (&'static [&'static str], bool, &'static [&'static str]);
        let cases: [Case; 6] = [
            (&[], false, &["plume.older"]),
            (&["notes.txt", r"mine\a.txt"], false, &["mine", "notes.txt", "plume.older"]),
            (&["plume-suite.exe"], true, &["plume-suite.exe", "plume.older"]),
            (&["PlumeSetup.exe"], true, &["PlumeSetup.exe", "plume.older"]),
            (&["plume-boost.exe", "plume-boost.old"], true, &["plume-boost.exe", "plume-boost.old", "plume.older"]),
            (&["plume-music.exe"], true, &["WebView2Loader.dll", "WebView2Loader.old", "plume-music.exe", "plume.older"]),
        ];
        let mut started = vec![];
        for (i, (others, suite, _)) in cases.iter().enumerate() {
            let dir = root.join(i.to_string());
            files.iter().chain(*others).for_each(|f| put(&dir.join(f)));
            assert_eq!(super::suite_in(&dir), *suite, "{others:?}");
            started.push(super::clean_programs(&dir).spawn().unwrap());
        }
        // Plume Web alone: the folder goes too
        let alone = root.join("alone");
        files.iter().filter(|f| **f != "plume.older").for_each(|f| put(&alone.join(f)));
        started.push(super::clean_programs(&alone).spawn().unwrap());
        started.iter_mut().for_each(|c| assert!(c.wait().is_ok()));
        for (i, (others, _, stays)) in cases.iter().enumerate() {
            assert_eq!(left(&root.join(i.to_string())), *stays, "{others:?}");
        }
        assert!(!alone.exists());
        fs::remove_dir_all(&root).unwrap();
    }

    /// In a registry of the test's own (a file it loads), never the person's.
    #[test]
    fn only_the_entry_of_the_browser_alone_is_removed() {
        use windows::Win32::System::Registry::{HKEY, KEY_ALL_ACCESS, REG_SZ, RegCloseKey, RegLoadAppKeyW, RegSetKeyValueW};
        let dir = std::env::temp_dir().join(format!("plume-web-entry-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut root = HKEY::default();
        unsafe { RegLoadAppKeyW(&windows::core::HSTRING::from(dir.join("test.hiv").as_path()), &mut root, KEY_ALL_ACCESS.0, 0, None) }.ok().unwrap();
        let named = |name: &str| {
            let w: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
            let (key, value) = (windows::core::HSTRING::from(super::UNINSTALL_KEY), windows::core::HSTRING::from("DisplayName"));
            unsafe { RegSetKeyValueW(root, &key, &value, REG_SZ.0, Some(w.as_ptr() as _), (w.len() * 2) as u32) }.ok().unwrap();
        };
        assert!(!super::web_entry(root, super::UNINSTALL_KEY), "no entry at all");
        named("Plume Web");
        assert!(super::web_entry(root, super::UNINSTALL_KEY));
        super::remove_entry(root, super::UNINSTALL_KEY);
        assert!(!super::web_entry(root, super::UNINSTALL_KEY));
        // the suite's, one that only begins the same, one that is longer than what is read: they stay
        for name in ["Plume Suite", "Plume Web Beta", &"Plume Web".repeat(20)] {
            named(name);
            super::remove_entry(root, super::UNINSTALL_KEY);
            let mut bytes = 0u32;
            let (key, value) = (windows::core::HSTRING::from(super::UNINSTALL_KEY), windows::core::HSTRING::from("DisplayName"));
            let there = unsafe { super::RegGetValueW(root, &key, &value, super::RRF_RT_REG_SZ, None, None, Some(&mut bytes)) };
            assert!(there.is_ok() && bytes as usize >= name.len() * 2, "{name}");
        }
        unsafe {
            let _ = RegCloseKey(root);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_update_being_downloaded_is_kept() {
        let d = std::env::temp_dir().join(format!("plume-updates-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("old.exe"), "x").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(60));
        let start = std::time::SystemTime::now();
        std::thread::sleep(std::time::Duration::from_millis(60));
        std::fs::write(d.join("new.part"), "x").unwrap();
        super::remove_older(&d, start);
        assert!(!d.join("old.exe").exists() && d.join("new.part").exists());
        super::remove_older(&d, std::time::SystemTime::now() + std::time::Duration::from_secs(5));
        assert!(!d.exists());
    }

    #[test]
    fn only_the_browsers_replaced_files_are_removed() {
        let d = std::env::temp_dir().join(format!("plume-replaced-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let all = [
            "plume.exe",
            "plume.old",
            "plume.old3",
            "plume.new",
            "WebView2Loader.dll",
            "WebView2Loader.old",
            "plume-cut.new",
            "plume-cut.old",
            "plume-fex.exe",
            "plume-fex.old",
        ];
        all.iter().for_each(|f| fs::write(d.join(f), "x").unwrap());
        let left = || {
            let mut l: Vec<String> = fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            l.sort();
            l
        };
        super::remove_replaced(&d);
        assert_eq!(left(), ["WebView2Loader.dll", "plume-cut.new", "plume-cut.old", "plume-fex.exe", "plume-fex.old", "plume.exe", "plume.new"]);
        // cut between its two renames: the only copies of the program
        fs::rename(d.join("plume.exe"), d.join("plume.old")).unwrap();
        super::remove_replaced(&d);
        assert!(d.join("plume.old").is_file() && d.join("plume.new").is_file());
        // an installer at work holds the mutex of the folder
        assert!(!super::installing(&d));
        let name = windows::core::HSTRING::from(plume_update::place::lock_name(&d));
        let held = unsafe { windows::Win32::System::Threading::CreateMutexW(None, true, &name) }.unwrap();
        assert!(super::installing(&d));
        unsafe { windows::Win32::Foundation::CloseHandle(held) }.unwrap();
        assert!(!super::installing(&d));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_sandbox_switch_works_only_in_a_sandbox() {
        let real = std::path::Path::new(r"C:\Users\x\AppData\Local");
        assert!(super::sandbox_for(true, std::path::Path::new(r"C:\t\suite-test\local"), Some(real)));
        // left set in a person's own environment: ignored, the real clean-up runs
        assert!(!super::sandbox_for(true, std::path::Path::new(r"C:\Users\x\AppData\Local\"), Some(real)));
        assert!(!super::sandbox_for(true, std::path::Path::new(r"c:\users\X\appdata\local"), Some(real)));
        assert!(!super::sandbox_for(false, std::path::Path::new(r"C:\t\suite-test\local"), Some(real)));
        // this user's folder as Windows keeps it is read, expanded
        let mine = super::real_local_appdata().expect("User Shell Folders");
        assert!(mine.is_absolute() && !mine.to_string_lossy().contains('%'), "{}", mine.display());
        // this test process is not in a sandbox: the lock keeps the name every Plume Web looks for
        assert!(!super::sandbox() && super::mutex_name() == super::MUTEX);
    }

    #[test]
    fn downloads_go_to_the_sandbox_only_in_a_sandbox() {
        // this test process is not in a sandbox: WebView2's own folder (the person's Downloads) is left alone
        assert_eq!(super::sandbox_downloads(), None);
        let d = std::env::temp_dir().join(format!("plume-free-file-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        assert_eq!(super::free_file(&d, "a.txt"), d.join("a.txt"));
        fs::write(d.join("a.txt"), b"x").unwrap();
        fs::write(d.join("a (2).txt"), b"x").unwrap();
        assert_eq!(super::free_file(&d, "a.txt"), d.join("a (3).txt"));
        fs::write(d.join("noext"), b"x").unwrap();
        assert_eq!(super::free_file(&d, "noext"), d.join("noext (2)"));
        // only a name is kept: a path given by WebView2 (its folder, or "..") never leaves `dir`
        assert_eq!(super::free_file(&d, r"C:\Users\x\Downloads\b.zip"), d.join("b.zip"));
        assert_eq!(super::free_file(&d, r"..\..\c.txt"), d.join("c.txt"));
        assert_eq!(super::free_file(&d, ".."), d.join("download"));
        assert_eq!(super::free_file(&d, ""), d.join("download"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn folders() {
        assert!(super::install_dir().ends_with(r"Programs\Plume"));
        assert!(super::desktop().is_some_and(|d| d.is_dir()));
        assert!(!super::installed()); // les tests tournent depuis target\
    }

    use std::{fs, path::Path};

    fn put(p: &Path) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, b"x").unwrap();
    }

    /// A Plume folder as a suite leaves it: the browser's files next to the other apps' folders and the shared tools.
    fn plume_folder(root: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
        let _ = fs::remove_dir_all(root);
        let (data, programs) = (root.join(r"local\Plume"), root.join(r"local\Programs\Plume"));
        for f in [
            r"Passwords\vault.bin",
            r"Passwords\settings.json",
            r"Music\library.json",
            r"Music\cache\a.m4a",
            r"Mail\accounts.json",
            r"Notepad\tabs.json",
            r"Calendar\calendars.json",
            r"Backup\plans.json",
            r"Suite\settings.json",
            r"Suite\moving\last-restore.json",
            r"Music (before restore 2026-12-05 14-30-05)\library.json",
            r"tools\yt-dlp.exe",
            r"tools\ffmpeg.exe",
            // the browser's own
            "plume.json",
            "vault.bin",
            "hello.bin",
            "sessions.json",
            "notes.bin",
            "ntp-bg.png",
            "plume.tmp",
            r"EBWebView\Default\Network\Cookies",
            r"EBWebView\WV2Profile_plume-c1\Preferences",
            r"extensions\abc\manifest.json",
            r"reading\1.html",
            // the program's parts
            r"app\0123\plume.exe",
            r"updates\PlumeSetup-1.7.0.exe",
        ] {
            put(&data.join(f));
        }
        put(&programs.join("plume.exe"));
        (data, programs)
    }

    const OTHERS: [&str; 9] = [
        r"Passwords\vault.bin",
        r"Passwords\settings.json",
        r"Music\library.json",
        r"Music\cache\a.m4a",
        r"Mail\accounts.json",
        r"Notepad\tabs.json",
        r"Calendar\calendars.json",
        r"Backup\plans.json",
        r"Suite\moving\last-restore.json",
    ];
    const OWN: [&str; 10] = [
        "plume.json",
        "vault.bin",
        "hello.bin",
        "sessions.json",
        "notes.bin",
        "ntp-bg.png",
        "plume.tmp",
        r"EBWebView\Default\Network\Cookies",
        r"extensions\abc\manifest.json",
        r"reading\1.html",
    ];

    #[test]
    fn deleting_the_browsers_data_never_touches_another_apps_data() {
        let root = std::env::temp_dir().join(format!("plume-web-uninstall-{}", std::process::id()));
        // "Yes, delete my data", Plume Music installed (it uses the tools)
        let (data, programs) = plume_folder(&root);
        put(&programs.join("plume-music.exe"));
        super::remove_own(&data, &programs, true);
        for f in OTHERS.iter().chain(&[r"Music (before restore 2026-12-05 14-30-05)\library.json", r"Suite\settings.json"]) {
            assert!(data.join(f).is_file(), "another app's file was deleted: {f}");
        }
        assert!(data.join(r"tools\yt-dlp.exe").is_file(), "the tools stay while Plume Music is installed");
        for f in OWN {
            assert!(!data.join(f).exists(), "the browser's own file is left: {f}");
        }
        assert!(!data.join("EBWebView").exists() && !data.join("app").exists() && !data.join("updates").exists());

        // "No": the browser's data stays too; the tools stay for Plume Convert or Plume Cut as well
        for (exe, tools_stay) in [("plume-convert.exe", true), ("plume-cut.exe", true), ("", false)] {
            let (data, programs) = plume_folder(&root);
            if !exe.is_empty() {
                put(&programs.join(exe));
            }
            super::remove_own(&data, &programs, false);
            for f in OTHERS.iter().chain(&OWN) {
                assert!(data.join(f).is_file(), "{f} was deleted although the person said No");
            }
            assert_eq!(data.join(r"tools\ffmpeg.exe").is_file(), tools_stay, "{exe}");
            assert!(!data.join("app").exists() && !data.join("updates").exists());
        }

        // Plume Web alone, nothing else in the folder: the folder itself goes
        let (data, programs) = (root.join(r"alone\Plume"), root.join(r"alone\Programs\Plume"));
        let _ = fs::remove_dir_all(root.join("alone"));
        for f in OWN {
            put(&data.join(f));
        }
        super::remove_own(&data, &programs, true);
        assert!(!data.exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn every_file_the_browser_keeps_in_the_plume_folder_is_on_its_list() {
        // the names given to `save_json` / `load_json` / `data_file`, and those joined to the data folder
        let sources = [
            include_str!("main.rs"),
            include_str!("tabs07.rs"),
            include_str!("look07.rs"),
            include_str!("tools07.rs"),
            include_str!("vault.rs"),
            include_str!("priv07.rs"),
        ];
        let mut names = Vec::new();
        for src in sources {
            for open in ["save_json(\"", "load_json(\"", "data_file(\"", "data_dir().join(\"", "dir.join(\"", "with_file_name(\""] {
                for part in src.split(open).skip(1) {
                    names.push(part.split('"').next().unwrap().to_string());
                }
            }
        }
        assert!(names.len() > 20, "{names:?}");
        for n in names {
            // (the Plume folder's other users: none of these files is in another app's folder)
            let listed = super::OWN_FILES.contains(&n.as_str()) || super::OWN_DIRS.contains(&n.as_str()) || super::PROGRAM_DIRS.contains(&n.as_str());
            assert!(listed || matches!(n.as_str(), "meta.json" | "manifest.json" | "Local State"), "{n} is not on the uninstall's list");
        }
    }
}
