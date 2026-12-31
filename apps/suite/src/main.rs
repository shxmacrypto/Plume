// Plume Suite — installe, ouvre, retire et met à jour les applications Plume.
// Fenêtre native dessinée à la main (Win32 + Direct2D + DirectWrite), comme les autres applications de la suite.
//
//   plume-suite.exe                    la fenêtre
//   plume-suite.exe --update-now       la fenêtre, qui lance aussitôt la mise à jour (bouton d'une autre application)
//   plume-suite.exe --startup          au démarrage de Windows : une fenêtre seulement s'il y a du nouveau (startup.rs)
//   plume-suite.exe --register [--desktop]   raccourcis + entrée de Paramètres › Applications (lancé par PlumeSetup.exe)
//   plume-suite.exe --unregister       les retire (désinstallation de toute la suite)
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod apps;
mod auto_update;
mod card_menu;
mod frame;
mod i18n;
#[rustfmt::skip]
mod i18n_more;
mod list;
mod news;
mod outcome;
mod pages;
mod report;
mod screen;
mod splash;
mod stale;
mod startup;
mod state;
#[cfg(feature = "test-hook")]
mod test_hook;
mod tools;
mod ui;
mod versions;
mod video;
mod video_slide;
mod weekly;
mod welcome;

use plume_ui::{
    Gfx, Theme,
    launch::{self, Start},
    window,
};
use std::rc::Rc;
use windows::Win32::{
    Foundation::RECT,
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
        Ole::OleInitialize,
    },
    UI::{
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext},
        WindowsAndMessaging::{SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW},
    },
};

/// Taille de la fenêtre des nouveautés au démarrage.
const NEWS_SIZE: (f32, f32) = (1000.0, 760.0);
/// Nom qui marque la fenêtre : un second lancement la retrouve et lui passe sa ligne de commande.
const MARK: &str = "PlumeSuiteWindow";

/// La marque de cette fenêtre (les essais ont la leur, par port).
fn mark() -> String {
    std::env::var("PLUME_SUITE_TEST_PORT").map(|p| format!("{MARK}-{p}")).unwrap_or(MARK.into())
}

/// La fenêtre ouverte au démarrage : au milieu de l'écran, et jamais plus grande que lui.
fn centered(size: (f32, f32)) -> Option<window::Placement> {
    let mut r = RECT::default();
    unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut RECT as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?;
        let s = GetDpiForSystem() as f32 / 96.0 * window::zoom();
        let (w, h) = ((size.0 * s) as i32, (size.1 * s) as i32);
        let (w, h) = (w.min(r.right - r.left - 32), h.min(r.bottom - r.top - 32));
        // (coordonnées de l'espace de travail : son coin est à zéro)
        Some(window::Placement { x: (r.right - r.left - w) / 2, y: (r.bottom - r.top - h) / 2, w, h, maximized: false })
    }
}

/// Le thème de la suite : le choix de Réglages › Apparence (`plume_ui::look`), sinon le thème et l'accent de Plume
/// Web, sinon ceux de Windows. Relu par la page Apparence à chaque choix.
pub(crate) fn theme() -> Theme {
    plume_ui::look::theme("system", plume_ui::look::web().accent)
}

/// The command line is one the hub gives to its apps (`--install-tools`, with or without `--check`).
fn not_for_the_hub(args: &[String]) -> bool {
    args.iter().any(|a| a == "--install-tools")
}

fn main() {
    let args: Vec<String> = launch::args().iter().map(|a| a.to_lowercase()).collect();
    // an app's command, not the hub's: a hub that opened for it would ask its apps in turn, without end when one of
    // them is a copy of the hub
    if not_for_the_hub(&args) {
        eprintln!("unknown argument");
        std::process::exit(plume_update::tools::EXIT_OTHER);
    }
    let has = |f: &str| args.iter().any(|a| a == f);
    if has("--register") || has("--unregister") {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        if has("--unregister") {
            apps::unregister();
            std::process::exit(0);
        }
        std::process::exit(if apps::register(has("--desktop")) { 0 } else { 1 });
    }
    let mut start = ui::Start { updated: has("--updated"), update_now: has("--update-now"), found: None };
    let theme = theme();
    if has("--startup") {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        match startup::run(theme.dark) {
            Ok(found) => start.found = Some(found),
            Err(why) => {
                // the feather of this start (if any) ends first
                splash::wait();
                std::process::exit(why as i32)
            }
        }
    }
    let at_startup = start.found.is_some();
    let behind = at_startup || has(apps::BEHIND);
    // déjà ouverte : elle reçoit la demande et passe au premier plan
    let line = args.join(" ");
    if std::env::var_os("PLUME_SUITE_TEST_PORT").is_none() && launch::start(MARK, (!at_startup).then_some(&line)) != Start::Open {
        // (the feather of `--startup`, if any, ends first)
        splash::wait();
        return;
    }
    // the feather of the start, on its own thread, while the window is created (the one of `--startup` came earlier)
    if !at_startup {
        splash::open(if start.updated || start.update_now || behind { splash::Launch::AfterUpdate } else { splash::Launch::Open });
    }
    // les restes des mises à jour passées, avant que cette fenêtre ne puisse en télécharger une
    apps::tidy();
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
    }
    let gfx = Rc::new(Gfx::new().expect("Direct2D"));
    let s = i18n::strings(i18n::french());
    let o = window::Options {
        title: "Plume Suite".into(),
        size: if at_startup { NEWS_SIZE } else { (1160.0, 800.0) },
        min: (560.0, 560.0),
        dark: theme.dark,
        background: theme.bg,
        activate: !behind && std::env::var_os("PLUME_SUITE_NOACTIVATE").is_none(),
        placement: at_startup.then(|| centered(NEWS_SIZE)).flatten(),
    };
    let g = gfx.clone();
    let win = window::create(&gfx, o, move |win| {
        // hidden while the feather is there
        splash::hold(win.hwnd);
        // au démarrage, la fenêtre se range derrière ce que la personne est en train de faire (after an update too, when
        // the window before it was not the one in front)
        if behind {
            startup::behind_current(win.hwnd);
        }
        Box::new(ui::Hub::new(win, g, theme, s, start))
    })
    .expect("fenêtre");
    splash::ready();
    win.mark(&mark());
    if at_startup {
        startup::flash(win.hwnd);
    }
    #[cfg(feature = "test-hook")]
    test_hook::start(win);
    // what a restore that was cut left, then the weekly copy of the settings, out of the way of the opening
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(4));
        pages::moving_core::tidy(&pages::moving_core::root());
        weekly::run();
    });
    window::run();
    // closed while files were being moved or installed: that work ends first
    apps::finish_work();
    // after an update or going back: the new program, now that this window is gone
    apps::relaunch();
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_apps_own_command_never_opens_the_hub() {
        let args = |l: &[&str]| l.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        assert!(super::not_for_the_hub(&args(&["--install-tools"])));
        assert!(super::not_for_the_hub(&args(&["--install-tools", "--check"])));
        for own in [&[][..], &["--update-now"], &["--startup"], &["--updated", crate::apps::BEHIND], &["--register", "--desktop"], &["--unregister"]] {
            assert!(!super::not_for_the_hub(&args(own)), "{own:?}");
        }
    }
}
