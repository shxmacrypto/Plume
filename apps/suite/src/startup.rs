//! Le démarrage de Windows : l'entrée « Plume Suite » (HKCU, Run) et ce que fait `plume-suite.exe --startup`.
//!
//! Aucune fenêtre tant qu'il n'y a rien à montrer. Le programme attend un peu, attend poliment qu'aucun programme plein
//! écran ne soit devant (sans occuper le processeur), demande une seule fois à GitHub s'il y a une nouvelle version,
//! puis rend la main : soit il y a une fenêtre à ouvrir (sans prendre le focus), soit il se termine de lui-même.

use crate::{
    apps,
    news::{self, News},
    state::{State, local_now},
};
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, RECT, WAIT_TIMEOUT},
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
        Networking::NetworkListManager::{INetworkCostManager, INetworkListManager, NetworkListManager},
        System::{
            Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
            Registry::{HKEY_CURRENT_USER, RegDeleteKeyValueW},
            Threading::{CreateEventW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForSingleObject},
        },
        UI::{
            Shell::{QUNS_ACCEPTS_NOTIFICATIONS, SHQueryUserNotificationState},
            WindowsAndMessaging::{
                FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, GetClassNameW, GetForegroundWindow, GetWindowRect, SWP_NOACTIVATE, SWP_NOMOVE,
                SWP_NOSIZE, SetWindowPos,
            },
        },
    },
    core::HSTRING,
};

const VALUE: &str = "Plume Suite";

/// Pourquoi `--startup` s'est terminé sans fenêtre (aussi son code de sortie).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quiet {
    NothingNew = 0,
    SwitchedOff = 2,
    Metered = 3,
    /// Un programme plein écran est resté devant jusqu'au bout (ou Internet n'est jamais venu).
    Waited = 4,
    /// Plume Suite est déjà ouverte, ou un autre `--startup` attend.
    AlreadyThere = 5,
    /// Version ignorée ou remise à demain.
    NotNow = 6,
    Offline = 7,
    /// Une installation ou une désinstallation a demandé l'arrêt.
    Stopped = 8,
    /// The new version was installed without a click (auto_update.rs).
    Updated = 9,
}

/// Ce que `--startup` a trouvé à montrer.
pub struct Found {
    /// La nouvelle version publiée (« v1.3.0 »), ou None : celle-ci vient d'être installée.
    pub tag: Option<String>,
    pub news: News,
}

// ───────────────────────── l'entrée de démarrage ─────────────────────────

/// La clé Run. PLUME_SUITE_TEST_KEY (essais) : une clé à part, que Windows ne lit pas.
pub fn run_key() -> &'static str {
    if std::env::var_os("PLUME_SUITE_TEST_KEY").is_some() { r"Software\PlumeSuiteTest\Run" } else { r"Software\Microsoft\Windows\CurrentVersion\Run" }
}

/// Le bac à sable des essais de l'installeur : jamais de registre.
fn sandbox() -> bool {
    std::env::var_os("PLUME_SETUP_SANDBOX").is_some()
}

/// Windows' on/off marks of the Run values (Settings > Apps > Startup, Task Manager, Plume Task). Tests
/// (PLUME_SUITE_TEST_KEY): beside their own Run key, never Windows' own.
pub fn approved_key() -> &'static str {
    if std::env::var_os("PLUME_SUITE_TEST_KEY").is_some() {
        r"Software\PlumeSuiteTest\StartupApproved\Run"
    } else {
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
    }
}

/// A mark whose first byte is odd: Windows does not start that value.
fn off_mark(data: &[u8]) -> bool {
    data.first().is_some_and(|b| b & 1 == 1)
}

/// A binary value of HKCU (a StartupApproved mark: 12 bytes).
fn read_binary(key: &str, name: &str) -> Option<Vec<u8>> {
    use windows::Win32::System::Registry::{RRF_RT_REG_BINARY, RegGetValueW};
    let mut buf = [0u8; 64];
    let mut len = buf.len() as u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr() as _), Some(&mut len))
    };
    r.is_ok().then(|| buf[..(len as usize).min(buf.len())].to_vec())
}

/// The value starts with Windows: it is in the Run key and Windows has no off mark for it.
fn start_on_in(run: &str, approved: &str, name: &str) -> bool {
    apps::reg_text(run, name).is_some() && !read_binary(approved, name).is_some_and(|d| off_mark(&d))
}

/// Writes the value (`Some`) or removes it (`None`), and removes Windows' mark of it either way: switched on, no mark
/// means on (as Windows' own "on"); switched off, no stale mark is left. True when the keys now say so.
fn set_start_in(run: &str, approved: &str, name: &str, command: Option<&str>) -> bool {
    let written = match command {
        Some(c) => apps::reg_sz(run, name, c),
        None => {
            unsafe {
                let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(run), &HSTRING::from(name));
            }
            apps::reg_text(run, name).is_none()
        }
    };
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(approved), &HSTRING::from(name));
    }
    written && read_binary(approved, name).is_none()
}

/// A value of the Run key starts with Windows now (Windows' off mark counts).
pub fn start_on(name: &str) -> bool {
    start_on_in(run_key(), approved_key(), name)
}

/// Writes or removes a value of the Run key, Windows' mark of it gone (see [`set_start_in`]).
pub fn set_start_value(name: &str, command: Option<&str>) -> bool {
    set_start_in(run_key(), approved_key(), name, command)
}

/// Plume Suite starts with Windows (an off mark put there by the person means off).
fn present() -> bool {
    start_on(VALUE)
}

/// Seule la suite installée s'inscrit au démarrage (les essais : sous leur clé).
pub fn can_register() -> bool {
    apps::running_installed() || std::env::var_os("PLUME_SUITE_TEST_KEY").is_some()
}

fn write(on: bool) {
    if sandbox() || !can_register() {
        return;
    }
    set_start_value(VALUE, on.then(|| format!("\"{}\" --startup", apps::suite_exe().display())).as_deref());
}

/// The registry is the truth: the value written from elsewhere (Plume Task's "Add a Plume app" in 1.9.0) is the
/// person's choice to start, and a value Plume Suite wrote that is gone (removed elsewhere) the choice not to.
fn reconcile(present: bool, s: &mut State) {
    if present {
        s.startup_off = false;
        s.startup_written = true;
    } else if s.startup_written {
        s.startup_off = true;
        s.startup_written = false;
    }
}

/// Brings the kept choice in line with the Run key (installed suite or tests only), and says whether Plume Suite
/// starts with Windows.
pub fn sync() -> bool {
    if sandbox() || !can_register() {
        return !State::load().startup_off;
    }
    let present = present();
    !State::change(|s| reconcile(present, s)).startup_off
}

/// Le choix de la personne (interrupteur de Plume Suite).
pub fn set(on: bool) {
    State::change(|s| {
        s.startup_off = !on;
        s.startup_written = on;
    });
    write(on);
}

/// Après une installation ou une mise à jour (`--register`). `before` : la version remplacée, None la première fois.
pub fn registered(before: Option<&str>) {
    stop_waiting();
    // an update never shows the first-launch screen
    if before.is_some() {
        crate::welcome::after_update();
    }
    let s = State::change(|s| {
        // une première installation n'a pas de « nouveautés » ; une mise à jour les montrera une fois
        match before {
            None => s.seen = plume_update::SUITE_VERSION.into(),
            Some(v) if s.seen.is_empty() => s.seen = v.into(),
            Some(_) => {}
        }
        // l'entrée a disparu sans passer par l'interrupteur : quelqu'un l'a retirée, elle ne revient pas
        if s.startup_written && !sandbox() && !present() {
            s.startup_off = true;
        }
        s.startup_written = !s.startup_off;
    });
    write(!s.startup_off);
}

/// Désinstallation de toute la suite (`--unregister`). Le choix de la personne, lui, reste.
pub fn unregistered() {
    stop_waiting();
    write(false);
    State::change(|s| s.startup_written = false);
    // les images gardées s'en vont avec la suite (les choix restent)
    let _ = std::fs::remove_dir_all(apps::data_dir().join("whatsnew"));
}

/// Le nom (propre aux essais, le cas échéant) de l'événement qui dit qu'un `--startup` attend, et qui l'arrête.
fn event_name() -> HSTRING {
    let test = std::env::var("PLUME_SUITE_TEST_PORT").or(std::env::var("PLUME_SUITE_TEST_KEY")).unwrap_or_default();
    HSTRING::from(format!("Local\\PlumeSuiteStartup{test}"))
}

/// Un `--startup` en attente se termine : ses fichiers vont être remplacés ou retirés.
fn stop_waiting() {
    unsafe {
        if let Ok(h) = OpenEventW(EVENT_MODIFY_STATE, false, &event_name()) {
            let _ = SetEvent(h);
            let _ = windows::Win32::Foundation::CloseHandle(h);
        }
    }
}

// ───────────────────────── l'attente polie ─────────────────────────

/// Un réglage d'essai (compilation `test-hook` seulement).
fn test_env(name: &str) -> Option<String> {
    if cfg!(feature = "test-hook") { std::env::var(name).ok() } else { None }
}

fn test_ms(name: &str, normal: u64) -> Duration {
    Duration::from_millis(test_env(name).and_then(|v| v.parse().ok()).unwrap_or(normal))
}

/// Before [`metered`] on a thread of its own: without it Windows refuses the question, and unknown reads as "no".
pub(crate) fn use_com() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

fn cost_manager() -> windows::core::Result<INetworkCostManager> {
    unsafe { CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL) }
}

/// Une connexion facturée à la donnée, en itinérance ou à court de forfait. Coût inconnu : non. Sur un autre fil que
/// celui de la fenêtre : [`use_com`] d'abord.
pub(crate) fn metered() -> bool {
    if let Some(v) = test_env("PLUME_SUITE_FAKE_METERED") {
        return v == "1";
    }
    unsafe {
        let Ok(m) = cost_manager() else { return false };
        let mut cost = 0u32;
        m.GetCost(&mut cost, std::ptr::null()).is_ok() && is_metered(cost)
    }
}

/// Fixe (2), variable (4), forfait dépassé (0x10000), itinérance (0x40000).
fn is_metered(cost: u32) -> bool {
    cost & (0x2 | 0x4 | 0x1_0000 | 0x4_0000) != 0
}

fn connected() -> bool {
    if plume_update::whatsnew::test_feed() {
        return true;
    }
    unsafe {
        match CoCreateInstance::<_, INetworkListManager>(&NetworkListManager, None, CLSCTX_ALL) {
            Ok(m) => m.IsConnectedToInternet().is_ok_and(|b| b.as_bool()),
            Err(_) => true,
        }
    }
}

fn class_of(h: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Le bureau ou la barre des tâches : rien n'est en cours devant.
fn is_shell(h: HWND) -> bool {
    h.is_invalid() || matches!(class_of(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// Un jeu, une présentation, une vidéo en plein écran, l'écran verrouillé : Windows le dit, et une fenêtre qui couvre
/// tout son écran (barre des tâches comprise) compte aussi.
pub(crate) fn busy() -> bool {
    if let Some(flag) = test_env("PLUME_SUITE_FAKE_BUSY") {
        return std::path::Path::new(&flag).exists();
    }
    unsafe {
        if SHQueryUserNotificationState().is_ok_and(|s| s != QUNS_ACCEPTS_NOTIFICATIONS) {
            return true;
        }
        let h = GetForegroundWindow();
        if is_shell(h) {
            return false;
        }
        let mut r = RECT::default();
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetWindowRect(h, &mut r).is_err() || !GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            return false;
        }
        covers(r, mi.rcMonitor)
    }
}

/// Exactement l'écran : une fenêtre agrandie déborde de quelques pixels et laisse la barre des tâches, elle ne compte pas.
fn covers(r: RECT, screen: RECT) -> bool {
    r == screen
}

/// L'attente : un événement que personne ne signale, donc aucun processeur. Faux : l'arrêt a été demandé.
struct Wait {
    stop: HANDLE,
    end: Instant,
}

impl Wait {
    fn sleep(&self, d: Duration) -> bool {
        unsafe { WaitForSingleObject(self.stop, d.as_millis() as u32) == WAIT_TIMEOUT }
    }

    /// The files of this program were replaced or removed meanwhile (the event stays set).
    fn stopped(&self) -> bool {
        !self.sleep(Duration::ZERO)
    }

    /// Attend que le moment convienne : personne en plein écran, une connexion, pas au compteur.
    fn good_moment(&self, network: bool) -> Result<(), Quiet> {
        loop {
            if self.stopped() {
                return Err(Quiet::Stopped);
            }
            if plume_ui::window::find(&crate::mark()).is_some() {
                return Err(Quiet::AlreadyThere);
            }
            if State::load().startup_off {
                return Err(Quiet::SwitchedOff);
            }
            if network && metered() {
                return Err(Quiet::Metered);
            }
            if !busy() && (!network || connected()) {
                return Ok(());
            }
            if Instant::now() >= self.end {
                return Err(Quiet::Waited);
            }
            if !self.sleep(test_ms("PLUME_SUITE_STARTUP_POLL", 60_000)) {
                return Err(Quiet::Stopped);
            }
        }
    }
}

impl Wait {
    /// A good moment, and no Plume app shows a window.
    fn unused(&self) -> bool {
        loop {
            if self.good_moment(true).is_err() {
                return false;
            }
            if !crate::stale::app_in_use() {
                return true;
            }
            if Instant::now() >= self.end || !self.sleep(test_ms("PLUME_SUITE_STARTUP_POLL", 60_000)) {
                return false;
            }
        }
    }
}

/// `plume-suite.exe --startup` : ce qu'il y a à montrer, ou pourquoi il n'y a rien.
pub fn run(dark: bool) -> Result<Found, Quiet> {
    // started by a value written from elsewhere (Plume Task in 1.9.0): that is the person's choice now
    if !sync() {
        return Err(Quiet::SwitchedOff);
    }
    // the feather of the start, early, without waiting for anything (not when Plume Suite is already open)
    if plume_ui::window::find(&crate::mark()).is_none() {
        crate::splash::open(crate::splash::Launch::Startup);
    }
    if !crate::ui::checks_updates() {
        return Err(Quiet::NothingNew);
    }
    // un seul à la fois : l'événement existe déjà quand un autre attend (ou montre sa fenêtre)
    let Ok(stop) = (unsafe { CreateEventW(None, true, false, &event_name()) }) else { return Err(Quiet::AlreadyThere) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return Err(Quiet::AlreadyThere);
    }
    let delay = test_ms("PLUME_SUITE_STARTUP_DELAY", 40_000);
    let wait = Wait { stop, end: Instant::now() + delay + test_ms("PLUME_SUITE_STARTUP_LIMIT", 3 * 3_600_000) };
    if !wait.sleep(delay) {
        return Err(Quiet::Stopped);
    }
    crate::weekly::run();
    wait.good_moment(true)?;
    // la seule question posée : une requête légère
    let found = plume_update::latest_tag().map(|(tag, _)| tag);
    let state = State::load();
    let newer = found.as_ref().ok().filter(|t| plume_update::newer(t, plume_update::SUITE_VERSION));
    let version = newer.and_then(|t| plume_update::whatsnew::clean_version(t));
    if let (Some(tag), Some(v)) = (newer, &version)
        && crate::auto_update::wants(v, crate::auto_update::on(), &state)
        && crate::auto_update::install(tag, v, || wait.unused())
    {
        return Err(Quiet::Updated);
    }
    // (the wait of an automatic update ends the same way for every reason: the version may just have been installed)
    if wait.stopped() {
        return Err(Quiet::Stopped);
    }
    let offered = version.filter(|v| state.offers(v, local_now()));
    let unseen = state.unseen(plume_update::SUITE_VERSION);
    let (tag, version) = match offered {
        Some(v) => (newer.cloned(), v),
        // rien à proposer, mais une mise à jour installée n'a pas encore montré ses nouveautés
        None if unseen => (None, plume_update::SUITE_VERSION.to_string()),
        None if found.is_err() => return Err(Quiet::Offline),
        None if newer.is_some() => return Err(Quiet::NotNow),
        None => return Err(Quiet::NothingNew),
    };
    let mut news = News::new(&version);
    let since = news::since(&state.seen, plume_update::SUITE_VERSION, &version);
    news::load(&version, since.as_deref(), dark, &mut |part| news.add(part));
    if tag.is_none() && !news.has_content() {
        return Err(Quiet::Offline);
    }
    // les images ont pris quelques secondes : le moment convient-il toujours ?
    wait.good_moment(false)?;
    // `stop` reste ouvert tant que le programme vit : un second `--startup` s'en va
    Ok(Found { tag, news })
}

// ───────────────────────── la fenêtre, sans déranger ─────────────────────────

/// This window is the one the person is using.
pub fn in_front(hwnd: HWND) -> bool {
    unsafe { GetForegroundWindow() == hwnd }
}

/// Avant que la fenêtre ne se montre : derrière ce que la personne est en train de faire, s'il y a quelque chose.
pub fn behind_current(hwnd: HWND) {
    unsafe {
        let front = GetForegroundWindow();
        if !is_shell(front) {
            let _ = SetWindowPos(hwnd, Some(front), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

/// Le bouton de la barre des tâches clignote (jusqu'à ce que la fenêtre passe devant).
pub fn flash(hwnd: HWND) {
    let info = FLASHWINFO { cbSize: size_of::<FLASHWINFO>() as u32, hwnd, dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG, uCount: 3, dwTimeout: 0 };
    unsafe {
        let _ = FlashWindowEx(&info);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn costs() {
        assert!(!is_metered(0) && !is_metered(1)); // inconnu, sans limite
        for c in [2, 4, 0x1_0000, 0x4_0000, 0x4_0001] {
            assert!(is_metered(c), "{c:x}");
        }
        assert!(!is_metered(0x2_0001)); // réseau chargé, mais sans limite
    }

    /// On a thread of its own, as the one that fetches the tools of an app just installed: Windows answers.
    #[test]
    fn the_cost_of_the_connection_can_be_asked_on_another_thread() {
        let asked = std::thread::spawn(|| {
            use_com();
            cost_manager().map(|_| ()).map_err(|e| e.code())
        });
        assert_eq!(asked.join().unwrap(), Ok(()));
    }

    #[test]
    fn a_wait_told_to_stop_shows_nothing() {
        let stop = unsafe { CreateEventW(None, true, false, None) }.unwrap();
        let wait = Wait { stop, end: Instant::now() };
        assert!(!wait.stopped());
        unsafe { SetEvent(stop) }.unwrap();
        // told once, it stays told: the look before the window is the one that counts
        assert!(wait.stopped() && wait.stopped());
        assert!(matches!(wait.good_moment(false), Err(Quiet::Stopped)) && matches!(wait.good_moment(true), Err(Quiet::Stopped)));
        assert!(!wait.unused());
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(stop);
        }
    }

    #[test]
    fn whole_screen() {
        let screen = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert!(covers(screen, screen));
        assert!(!covers(RECT { left: -8, top: -8, right: 1928, bottom: 1040 }, screen)); // agrandie
        assert!(!covers(RECT { left: 100, top: 100, right: 900, bottom: 700 }, screen));
    }

    /// A start added elsewhere (Plume Task in 1.9.0) after it was switched off here turns it on; removed there, off.
    #[test]
    fn the_run_key_is_the_truth() {
        let off = State { startup_off: true, startup_written: false, seen: "1.9.0".into(), ..State::default() };
        let mut s = off.clone();
        reconcile(true, &mut s);
        assert!(!s.startup_off && s.startup_written && s.seen == "1.9.0");
        // written by Plume Suite, then removed elsewhere: off, and it stays off at the next update (`registered`)
        let mut s = State { startup_written: true, ..State::default() };
        reconcile(false, &mut s);
        assert!(s.startup_off && !s.startup_written);
        // never written (a development build, a first run): nothing decided here
        for st in [State::default(), off] {
            let mut s = st.clone();
            reconcile(false, &mut s);
            assert_eq!(s, st);
        }
    }

    /// Windows' off mark (StartupApproved, odd first byte: Windows' settings, Task Manager, Plume Task) means off;
    /// switching on writes the value and drops the mark, switching off leaves neither (keys of this test only).
    #[test]
    fn windows_off_mark_counts() {
        use windows::Win32::System::Registry::{REG_BINARY, RegDeleteTreeW, RegSetKeyValueW};
        let root = format!(r"Software\PlumeSuiteUnitTestApproved{}", std::process::id());
        let (run, approved) = (format!(r"{root}\Run"), format!(r"{root}\StartupApproved\Run"));
        let put = |data: &[u8]| unsafe {
            let _ = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(approved.as_str()),
                &HSTRING::from("Plume Music"),
                REG_BINARY.0,
                Some(data.as_ptr() as _),
                data.len() as u32,
            );
        };
        let (off, on) = ([3u8, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8], [2u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let cmd = r#""C:\x\plume-music.exe""#;
        let on_now = || start_on_in(&run, &approved, "Plume Music");
        let mark = || read_binary(&approved, "Plume Music");
        assert!(!on_now());
        assert!(set_start_in(&run, &approved, "Plume Music", Some(cmd)) && on_now());
        // turned off in Windows' settings: off, though the value is there
        put(&off);
        assert!(!on_now() && apps::reg_text(&run, "Plume Music").as_deref() == Some(cmd));
        // turned on again there (even first byte): on
        put(&on);
        assert!(on_now());
        // switched on here while marked off: on, the mark gone
        put(&off);
        assert!(set_start_in(&run, &approved, "Plume Music", Some(cmd)) && on_now() && mark().is_none());
        // switched off here while marked off: no value, no stale mark
        put(&off);
        assert!(set_start_in(&run, &approved, "Plume Music", None) && !on_now() && mark().is_none());
        assert!(apps::reg_text(&run, "Plume Music").is_none());
        // off twice: fine
        assert!(set_start_in(&run, &approved, "Plume Music", None));
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(root.as_str()));
            let _ = windows::Win32::System::Registry::RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(root.as_str()));
        }
        assert!(!off_mark(&[]) && off_mark(&off) && !off_mark(&on));
        assert!(approved_key().ends_with(r"StartupApproved\Run"));
        if std::env::var_os("PLUME_SUITE_TEST_KEY").is_some() {
            assert!(!approved_key().contains("CurrentVersion"));
        }
    }

    #[test]
    fn test_key_is_never_windows_own() {
        // ces essais n'écrivent rien ; la clé d'essai n'est pas celle que Windows lit
        if std::env::var_os("PLUME_SUITE_TEST_KEY").is_some() {
            assert!(!run_key().contains("CurrentVersion"));
        }
    }
}
