//! Commands of Windows as results: lock, sleep, restart… Found by their name in the interface's language, in English, and
//! by the words below in every language of the suite. Those that close the session ask first.

use crate::{
    i18n::tr,
    pages::{keyword_score, keyword_total},
    rank::{Item, Kind, fold, score},
};
use plume_ui::icons::{self, Icon, Part};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE, HWND, LPARAM, LUID, WPARAM},
        Security::{
            AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES,
            TOKEN_PRIVILEGES, TOKEN_QUERY,
        },
        System::{
            Power::{GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES, SetSuspendState},
            Shutdown::{
                EWX_HYBRID_SHUTDOWN, EWX_LOGOFF, EWX_POWEROFF, EWX_REBOOT, EWX_SHUTDOWN, EXIT_WINDOWS_FLAGS, ExitWindowsEx, LockWorkStation,
                SHTDN_REASON_FLAG_PLANNED, SHTDN_REASON_MAJOR_OTHER,
            },
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
        UI::{
            Shell::{SHEmptyRecycleBinW, SHQUERYRBINFO, SHQueryRecycleBinW},
            WindowsAndMessaging::{PostMessageW, SC_MONITORPOWER, WM_SYSCOMMAND},
        },
    },
    core::PCWSTR,
};

const LOCK: Icon = Icon { name: "LAUNCHER_LOCK", vb: 16.0, parts: &[Part::R(3.5, 7.0, 9.0, 6.5, 1.6), Part::P("M5.5 7V5a2.5 2.5 0 0 1 5 0v2")] };
const MOON: Icon = Icon { name: "LAUNCHER_MOON", vb: 16.0, parts: &[Part::P("M13 9.6A5.5 5.5 0 1 1 6.4 3a4.4 4.4 0 0 0 6.6 6.6z")] };
const POWER: Icon = Icon { name: "LAUNCHER_POWER", vb: 16.0, parts: &[Part::P("M8 2v5.5"), Part::P("M4.6 4.2a5 5 0 1 0 6.8 0")] };
const OUT: Icon = Icon { name: "LAUNCHER_OUT", vb: 16.0, parts: &[Part::P("M6.5 2.5h-3v11h3"), Part::P("M7 8h6.5"), Part::P("m11 5.5 2.5 2.5-2.5 2.5")] };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Lock,
    Sleep,
    Hibernate,
    ScreenOff,
    SignOut,
    Restart,
    ShutDown,
    EmptyBin,
}
use Command::*;

const ALL: [Command; 8] = [Lock, Sleep, Hibernate, ScreenOff, SignOut, Restart, ShutDown, EmptyBin];

impl Command {
    pub fn title(self) -> &'static str {
        match self {
            Lock => tr("Lock"),
            Sleep => tr("Sleep"),
            Hibernate => tr("Hibernate"),
            ScreenOff => tr("Turn off the screen"),
            SignOut => tr("Sign out"),
            Restart => tr("Restart"),
            ShutDown => tr("Shut down"),
            EmptyBin => tr("Empty the Recycle Bin"),
        }
    }

    /// What the button that confirms says; none: it runs at once.
    pub fn confirm(self) -> Option<&'static str> {
        match self {
            SignOut => Some(tr("Sign out now")),
            Restart => Some(tr("Restart now")),
            ShutDown => Some(tr("Shut down now")),
            // (Windows asks for the bin itself)
            _ => None,
        }
    }

    /// Words people type for it: English first, then the ten other languages.
    fn words(self) -> &'static str {
        match self {
            Lock => {
                "lock, lock screen, verrouiller, verrouillage, bloquear, sperren, bildschirm sperren, blocca, bloccare, vergrendelen, zablokuj, blokada, \
                 kilitle, ロック, 锁定, 锁屏"
            }
            Sleep => {
                "sleep, standby, suspend, veille, mettre en veille, suspender, energie sparen, standby-modus, sospendi, sospensione, sospendere, slaapstand, \
                 uśpij, uśpienie, uyku, uyut, スリープ, 睡眠"
            }
            Hibernate => {
                "hibernate, veille prolongée, hiberner, hibernar, ruhezustand, iberna, ibernazione, sluimerstand, hibernacja, hibernuj, hazırda beklet, 休止状態, 休眠"
            }
            ScreenOff => {
                "screen off, turn off screen, monitor off, éteindre l'écran, apagar la pantalla, apagar pantalla, bildschirm aus, bildschirm ausschalten, \
                 spegni schermo, desligar a tela, desligar o ecrã, scherm uit, wyłącz ekran, ekranı kapat, 画面を消す, 关闭屏幕"
            }
            SignOut => {
                "sign out, log out, log off, logout, déconnexion, se déconnecter, fermer la session, cerrar sesión, abmelden, disconnetti, esci, \
                 terminar sessão, sair, encerrar sessão, afmelden, uitloggen, wyloguj, oturumu kapat, çıkış yap, サインアウト, ログアウト, 注销"
            }
            Restart => {
                "restart, reboot, redémarrer, reiniciar, neu starten, neustart, riavvia, riavviare, opnieuw opstarten, herstarten, uruchom ponownie, restartuj, \
                 yeniden başlat, 再起動, 重启, 重新启动"
            }
            ShutDown => {
                "shut down, shutdown, power off, turn off, éteindre, arrêter, arrêter le pc, apagar, herunterfahren, ausschalten, arresta il sistema, spegni, \
                 desligar, encerrar, afsluiten, uitschakelen, zamknij system, wyłącz komputer, bilgisayarı kapat, kapat, シャットダウン, 关机"
            }
            EmptyBin => {
                "empty recycle bin, empty trash, vider la corbeille, corbeille, vaciar la papelera, papelera, papierkorb leeren, svuota cestino, \
                 esvaziar a lixeira, esvaziar a reciclagem, lixeira, prullenbak legen, opróżnij kosz, geri dönüşüm kutusunu boşalt, ごみ箱を空にする, 清空回收站"
            }
        }
    }

    pub fn icon(self) -> &'static Icon {
        match self {
            Lock => &LOCK,
            Sleep | Hibernate => &MOON,
            ScreenOff => &icons::PC,
            SignOut => &OUT,
            Restart => &icons::RELOAD,
            ShutDown => &POWER,
            EmptyBin => &icons::TRASH,
        }
    }

    pub fn item(self) -> Item {
        Item { kind: Kind::Command, title: self.title().into(), sub: String::new(), target: format!("{self:?}").to_lowercase(), icon: String::new() }
    }

    /// The command of an item (its target).
    pub fn of(target: &str) -> Option<Command> {
        ALL.into_iter().find(|c| format!("{c:?}").eq_ignore_ascii_case(target))
    }
}

/// The commands for `q` (folded) and how well each matches. One letter finds none: nothing here should run by accident.
pub fn search(q: &str) -> Vec<(Command, i32)> {
    if q.chars().filter(|c| !c.is_whitespace()).count() < 2 && q.is_ascii() {
        return vec![];
    }
    ALL.into_iter()
        .filter(|c| *c != Hibernate || can_hibernate())
        .filter_map(|c| {
            let title = score(q, &fold(c.title())).filter(|s| *s >= 700);
            let word = c.words().split(',').filter_map(|w| keyword_score(q, &fold(w.trim()))).max().map(|s| keyword_total(s, true));
            title.max(word).map(|s| (c, s))
        })
        .collect()
}

/// Hibernation is on (most PCs do not have it, and Windows then shows no such button).
fn can_hibernate() -> bool {
    static CAN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CAN.get_or_init(|| {
        let mut c = SYSTEM_POWER_CAPABILITIES::default();
        unsafe { GetPwrCapabilities(&mut c) && c.HiberFilePresent && c.SystemS4 }
    })
}

/// Runs a command (once confirmed). In tests it is only written down. Apps are asked to close as when it is chosen in the
/// Start menu: one with a file not saved can still stop it. `win`: the box, already hidden.
pub fn run(c: Command, win: HWND) -> bool {
    if crate::sys::test_mode() {
        crate::sys::test_note(&format!("command {c:?}"));
        return true;
    }
    unsafe {
        match c {
            Lock => LockWorkStation().is_ok(),
            // (a PC that only knows the modern standby enters it when its screen goes off)
            Sleep => may_stop() && SetSuspendState(false, false, false) || screen_off(win),
            Hibernate => may_stop() && SetSuspendState(true, false, false),
            ScreenOff => screen_off(win),
            SignOut => leave(EWX_LOGOFF),
            Restart => may_stop() && leave(EWX_REBOOT),
            ShutDown => may_stop() && leave(EWX_SHUTDOWN | EWX_POWEROFF | EWX_HYBRID_SHUTDOWN),
            EmptyBin => empty_bin(in_bin(), || SHEmptyRecycleBinW(None::<HWND>, PCWSTR::null(), 0)),
        }
    }
}

/// How many things are in the Recycle Bin, all disks together (None: Windows does not say).
fn in_bin() -> Option<i64> {
    let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.ok().map(|_| info.i64NumItems)
}

/// Empties the bin with `empty` when there is something in it (Windows answers an error for one that is empty). False:
/// Windows refused; the person who answered "No" to its question was not refused anything.
fn empty_bin(inside: Option<i64>, empty: impl FnOnce() -> windows::core::Result<()>) -> bool {
    inside == Some(0) || empty().map_or_else(|e| e.code() == ERROR_CANCELLED.to_hresult(), |_| true)
}

/// Takes up the right every person at the PC has to stop it: Windows wants a program to ask.
fn may_stop() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut luid = LUID::default();
        let mut ok = LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut luid).is_ok();
        if ok {
            let p = TOKEN_PRIVILEGES { PrivilegeCount: 1, Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }] };
            ok = AdjustTokenPrivileges(token, false, Some(&p), 0, None, None).is_ok();
        }
        let _ = CloseHandle(token);
        ok
    }
}

fn leave(how: EXIT_WINDOWS_FLAGS) -> bool {
    unsafe { ExitWindowsEx(how, SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_FLAG_PLANNED).is_ok() }
}

/// A moment later: the release of the key that chose it would light the screen again at once.
fn screen_off(win: HWND) -> bool {
    let win = win.0 as isize;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(700));
        unsafe {
            let _ = PostMessageW(Some(HWND(win as _)), WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2));
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(q: &str) -> Vec<Command> {
        let mut v = search(&fold(q));
        v.sort_by_key(|c| std::cmp::Reverse(c.1));
        v.into_iter().map(|c| c.0).collect()
    }

    /// In every language of the suite, whatever the interface's.
    #[test]
    fn found_in_every_language() {
        for q in ["restart", "redémarrer", "reiniciar", "neu starten", "riavvia", "herstarten", "uruchom ponownie", "yeniden başlat", "再起動", "重启"] {
            assert_eq!(found(q).first(), Some(&Restart), "{q}");
        }
        for q in ["lock", "verrou", "sperren", "blocca", "vergrendelen", "zablokuj", "kilitle", "ロック", "锁定"] {
            assert_eq!(found(q).first(), Some(&Lock), "{q}");
        }
        assert_eq!(found("éteindre").first(), Some(&ShutDown));
        assert_eq!(found("vider la corbeille"), [EmptyBin]);
    }

    /// Nothing is offered for one letter, nor for a word that has nothing to do with them.
    #[test]
    fn not_by_accident() {
        for q in ["r", "s", "l", "notes", "slack", "restaurant", "photo"] {
            assert!(found(q).is_empty(), "{q}: {:?}", found(q));
        }
    }

    /// Nothing to empty is not a refusal, nor is the person's own "No".
    #[test]
    fn a_bin_already_empty_is_no_error() {
        let error = |code: u32| windows::core::Error::from_hresult(windows::core::HRESULT(code as i32));
        assert!(empty_bin(Some(0), || panic!("nothing to ask Windows")));
        assert!(empty_bin(Some(3), || Ok(())) && empty_bin(None, || Ok(())));
        assert!(empty_bin(Some(3), || Err(error(0x8007_04C7))), "No");
        assert!(!empty_bin(Some(3), || Err(error(0x8007_0005))) && !empty_bin(None, || Err(error(0x8000_FFFF))));
    }

    /// What closes everything asks first; the rest has nothing to lose.
    #[test]
    fn those_that_close_everything_ask() {
        for c in ALL {
            assert_eq!(c.confirm().is_some(), matches!(c, SignOut | Restart | ShutDown), "{c:?}");
            assert_eq!(Command::of(&c.item().target), Some(c));
        }
        assert_eq!(Command::of("format"), None);
    }
}
