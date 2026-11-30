// Plume Mail — le courrier de la suite Plume, pour Windows 10 et 11 : une application native, à l'interface
// dessinée à la main (Win32 + Direct2D + DirectWrite) aux couleurs de Plume. Les messages ne passent jamais
// par un navigateur embarqué : un message en HTML est rendu en texte, sans rien télécharger ni exécuter.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// la prise d’essai décrit tout l’état de la fenêtre dans un seul objet JSON
#![cfg_attr(feature = "test-hook", recursion_limit = "256")]

mod app;
#[cfg(feature = "test-hook")]
mod test_hook;

use app::{App, settings::Settings};
use mail_core::store::Store;
use plume_ui::{Gfx, Theme, window};
use std::rc::Rc;
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
        System::{Ole::OleInitialize, Threading::CreateMutexW},
        UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
    },
    core::HSTRING,
};

/// Une seule fenêtre par dossier de courrier : un second lancement passe la main à la première (avec le lien
/// « mailto: » qu'il a reçu, s'il y en a un). Vrai : c'est fait, ce lancement n'a plus rien à faire.
fn already_open(mark: &str, link: &str) -> bool {
    // Le verrou dure autant que le programme ; deux lancements au même instant n'en font qu'un.
    let first = unsafe { CreateMutexW(None, false, &HSTRING::from(format!("Local\\{mark}"))).is_ok() && GetLastError() != ERROR_ALREADY_EXISTS };
    if first {
        return false;
    }
    for _ in 0..50 {
        if let Some(w) = window::find(mark) {
            return w.send_text(if link.is_empty() { "open" } else { link });
        }
        // la première fenêtre est en train de s'ouvrir, ou de se fermer
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

fn main() {
    let link = std::env::args().nth(1).filter(|a| a.len() > 7 && a.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("mailto:"))).unwrap_or_default();
    let store = Store::open();
    // ce qui désigne la fenêtre : le dossier de courrier (celui d'un essai n'est pas celui de l'utilisateur)
    let mark = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        store.dir.to_string_lossy().to_lowercase().hash(&mut h);
        format!("PlumeMail-{:016x}", h.finish())
    };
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
