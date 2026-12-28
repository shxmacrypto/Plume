// Plume Mail — le courrier de la suite Plume, pour Windows 10 et 11 : une application native, à l'interface
// dessinée à la main (Win32 + Direct2D + DirectWrite) aux couleurs de Plume. Les messages ne passent jamais
// par un navigateur embarqué : un message en HTML est rendu en texte, sans rien télécharger ni exécuter.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// la prise d’essai décrit tout l’état de la fenêtre dans un seul objet JSON
#![cfg_attr(feature = "test-hook", recursion_limit = "256")]

mod app;
mod sys;
#[cfg(feature = "test-hook")]
mod test_hook;

use app::{App, outbox::Leaving, settings::Settings};
use mail_core::store::Store;
use plume_ui::{Gfx, Theme, window};
use std::{cell::Cell, rc::Rc};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LRESULT, WAIT_ABANDONED, WAIT_OBJECT_0},
        System::{
            Ole::OleInitialize,
            SystemInformation::GetTickCount,
            Threading::{CreateMutexW, WaitForSingleObject},
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::{GetMessageTime, MSG, PM_NOREMOVE, PM_QS_POSTMESSAGE, PeekMessageW, WM_CLOSE, WM_COPYDATA, WM_LBUTTONUP, WM_RBUTTONUP},
        },
    },
    core::HSTRING,
};

/// Une seule fenêtre par dossier de courrier : un second lancement passe la main à la première (avec le lien
/// « mailto: » qu'il a reçu, s'il y en a un). Vrai : c'est fait, ce lancement n'a plus rien à faire.
///
/// A window that is closing refuses (see `main`): this start then waits for the lock of the other one, and opens a window.
fn already_open(mark: &str, link: &str) -> bool {
    // Le verrou dure autant que le programme ; deux lancements au même instant n'en font qu'un.
    let Ok(lock) = (unsafe { CreateMutexW(None, true, &HSTRING::from(format!("Local\\{mark}"))) }) else { return false };
    if unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
        return false;
    }
    for _ in 0..200 {
        if let Some(w) = window::find(mark)
            && w.send_text(if link.is_empty() { "open" } else { link })
        {
            return true;
        }
        // la première fenêtre est en train de s'ouvrir, ou de se fermer : son verrou est à nous une fois qu'elle a fini
        if matches!(unsafe { WaitForSingleObject(lock, 50) }, WAIT_OBJECT_0 | WAIT_ABANDONED) {
            return false;
        }
    }
    false
}

/// The window has been asked to close and has not read it yet.
fn close_waits(hwnd: HWND) -> bool {
    let mut msg = MSG::default();
    unsafe { PeekMessageW(&mut msg, Some(hwnd), WM_CLOSE, WM_CLOSE, PM_NOREMOVE | PM_QS_POSTMESSAGE) }.as_bool()
}

/// Was the message being read asked for before the moment `at`, a few instants ago? The clock moves by steps of about
/// 16 ms: at the same step, it depends on who asks. The person who chose "Quit" is obeyed (`quits`).
fn asked_before(at: u32, quits: bool) -> bool {
    let (asked, now) = unsafe { (GetMessageTime() as u32, GetTickCount()) };
    now.wrapping_sub(at) < 2000 && at.wrapping_sub(asked) as i32 >= i32::from(quits)
}

fn main() {
    let link = plume_ui::launch::args()
        .into_iter()
        .next()
        .filter(|a| a.len() > 7 && a.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("mailto:")))
        .unwrap_or_default();
    let store = Store::open();
    // ce qui désigne la fenêtre : le dossier de courrier (celui d'un essai n'est pas celui de l'utilisateur)
    // (une empreinte qui ne change pas avec la version de Rust : une version plus ancienne déjà ouverte est retrouvée)
    let mark = format!("PlumeMail-{:016x}", mail_core::store::stable_hash(&store.dir.to_string_lossy().to_lowercase()));
    if already_open(&mark, &link) {
        return;
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // OLE (et donc COM) : presse-papiers, boîtes de dialogue de Windows
        let _ = OleInitialize(None);
    }
    // un dossier d'essai ne reprend rien des réglages de l'utilisateur
    let set = Settings::load(store.dir.clone(), std::env::var_os("PLUME_MAIL_PROFILE").is_some());
    let gfx = Rc::new(Gfx::new().expect("Direct2D"));
    let theme = Theme::new(set.dark(), Some(set.accent_color()));
    let o = window::Options {
        title: "Plume Mail".into(),
        size: (1180.0, 760.0),
        min: (780.0, 610.0),
        dark: theme.dark,
        background: theme.bg,
        activate: std::env::var_os("PLUME_MAIL_NOACTIVATE").is_none(),
        placement: set.win,
    };
    let wic = gfx.wic.clone();
    let win = window::create(&gfx, o, move |win| Box::new(App::new(win, set, store, wic))).expect("fenêtre");
    win.mark(&mark);
    // fermer la fenêtre pendant qu'un message part : elle se cache, et se ferme une fois qu'il est parti
    let going = Cell::new(false);
    // when another start was taken over last (the clock of the messages)
    let taken = Cell::new(None::<u32>);
    let sender = win.sender();
    win.set_hook(Some(Rc::new(move |msg, _, lp| match msg {
        // asked before another start was taken over, and only read now: that start wants the window, it stays
        WM_CLOSE
            if taken
                .take()
                .is_some_and(|at| asked_before(at, win.with(|h, _| h.as_any().downcast_mut::<App>().is_some_and(|app| app.quitting)).unwrap_or(false))) =>
        {
            win.with(|h, _| {
                if let Some(app) = h.as_any().downcast_mut::<App>() {
                    app.come_back();
                }
            });
            Some(LRESULT(0))
        }
        WM_CLOSE => {
            // (from now, not once it is decided: another start can come in between)
            going.set(true);
            let what = win.with(|h, _| {
                let app = h.as_any().downcast_mut::<App>()?;
                if app.set.tray && !app.quitting {
                    app.on_close();
                    return Some(Leaving::Later);
                }
                Some(app.leaving())
            });
            match what.flatten().unwrap_or(Leaving::Now) {
                Leaving::Now => return None,
                Leaving::Later => sys::show(win.hwnd, false),
                Leaving::No => {}
            }
            going.set(false);
            Some(LRESULT(0))
        }
        // another start hands its link over: not to a window that goes, or is about to
        WM_COPYDATA if going.get() || close_waits(win.hwnd) => Some(LRESULT(0)),
        WM_COPYDATA => {
            taken.set(Some(unsafe { GetTickCount() }));
            None
        }
        sys::WM_TRAY => {
            let tell = |what: fn(&mut App)| {
                sender.send(move |h, _| {
                    if let Some(app) = h.as_any().downcast_mut::<App>() {
                        what(app);
                    }
                });
            };
            match lp.0 as u32 {
                WM_LBUTTONUP => tell(App::come_back),
                sys::BALLOON_CLICK => tell(App::open_notice),
                WM_RBUTTONUP => {
                    let words = win.with(|h, _| h.as_any().downcast_mut::<App>().map(|app| app.icon_menu())).flatten();
                    let [open, write, quit] = words.unwrap_or(["Plume Mail", "+", "×"]);
                    match sys::tray_menu(win.hwnd, open, write, quit) {
                        sys::MENU_OPEN => tell(App::come_back),
                        sys::MENU_WRITE => tell(App::come_back_to_write),
                        sys::MENU_QUIT => tell(App::quit),
                        _ => {}
                    }
                }
                _ => {}
            }
            Some(LRESULT(0))
        }
        _ => None,
    })));
    win.with(|h, _| {
        if let Some(app) = h.as_any().downcast_mut::<App>() {
            app.ready();
            app.compose_to(&link);
        }
    });
    #[cfg(feature = "test-hook")]
    test_hook::start(win);
    window::run();
}
