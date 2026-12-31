// Plume Backup — automatic backups of your folders to a USB drive, another folder or a network share: dated versions
// or a mirror, on a schedule or when the drive is plugged in, and a restore view to put any file back.
//
//   plume-backup.exe                 the window
//   plume-backup.exe --background    no window, only the icon near the clock (start with Windows)
//   plume-backup.exe --run           backs up every plan now (the running Plume Backup does it if there is one)
//   plume-backup.exe --versions "<path>"   the backups of that file or folder ("Previous versions" of Plume FEx)
//   plume-backup.exe --unregister    no more start with Windows, and the running Plume Backup quits (uninstall)
//   plume-backup.exe --ensure-plan "<name>" --source "<dir>" --dest "<dir>" [--keep <n>]
//                                    creates or updates a plan without a window (other Plume apps, see cli.rs)
//   plume-backup.exe --run-plan "<name>"   backs up that plan now and waits: exit code 0 when it worked
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;
mod engine;
mod i18n;
#[rustfmt::skip]
mod i18n_more;
mod lock;
mod settings;
mod sys;
#[cfg(feature = "test-hook")]
mod test_hook;
mod today;
mod ui;

use plume_ui::{
    Gfx,
    launch::{self, Start},
    window,
};
use std::{cell::Cell, rc::Rc};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            Ole::OleInitialize,
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::{PostMessageW, RegisterWindowMessageW, WM_CLOSE, WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP},
        },
    },
    core::w,
};

/// Dark or not when the app's own setting says "system": Plume Suite's choice (Settings > Appearance), else
/// Plume Web's, else Windows' (`plume_ui::look`).
pub fn system_dark() -> bool {
    plume_ui::look::dark("system")
}

fn main() {
    let raw: Vec<String> = launch::args();
    // Marks the window: a second launch finds it and brings it forward (one mark per data folder in tests).
    let mark = cli::mark();
    let mark = mark.as_str();
    if let Some(req) = cli::parse(&raw) {
        let set = settings::Settings::load();
        i18n::set(&set.lang);
        std::process::exit(cli::main(req, window::find(mark)));
    }
    let args: Vec<String> = raw.iter().map(|a| a.to_lowercase()).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    let background = has("--background");
    let versions = raw.iter().position(|a| a.eq_ignore_ascii_case("--versions")).and_then(|i| raw.get(i + 1)).cloned();
    if has("--unregister") {
        sys::set_autostart(false);
        if let Some(w) = window::find(mark) {
            w.send_text("quit");
            for _ in 0..50 {
                if window::find(mark).is_none() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        std::process::exit(0);
    }
    // already running: it comes forward, or backs up (unless this launch only wanted the background)
    let test = std::env::var_os("PLUME_BACKUP_TEST_PORT").is_some();
    let ask = match &versions {
        _ if has("--run") => Some("run".to_string()),
        Some(p) => Some(format!("versions {p}")),
        None => (!background).then(|| "open".to_string()),
    };
    if !test && launch::start(mark, ask.as_deref()) != Start::Open {
        return;
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let gfx = Rc::new(Gfx::new().expect("Direct2D"));
    let set = settings::Settings::load();
    i18n::set(&set.lang);
    let theme = ui::theme(&set);
    let o = window::Options {
        title: "Plume Backup".into(),
        size: (1080.0, 760.0),
        min: (860.0, 600.0),
        dark: theme.dark,
        background: theme.bg,
        activate: !background && std::env::var_os("PLUME_BACKUP_NOACTIVATE").is_none(),
        placement: None,
    };
    let keep = Rc::new(Cell::new(true));
    let k = keep.clone();
    let g = gfx.clone();
    let win = window::create(&gfx, o, move |win| Box::new(ui::App::new(win, g, k))).expect("window");
    win.mark(mark);
    let hwnd = win.hwnd;
    if background {
        sys::show(hwnd, false);
    }
    let tip = win.with(|h, _| ui::with_app(h).map(|a| a.tray_text())).flatten().unwrap_or_default();
    sys::tray_add(hwnd, &tip);
    win.with(|h, cx| {
        if let Some(app) = ui::with_app(h) {
            app.start();
            if let Some(p) = versions {
                app.show_versions(p.into(), cx);
            }
            if has("--run") {
                let ids: Vec<u64> = app.store.plans.iter().filter(|p| !p.paused).map(|p| p.id).collect();
                for id in ids {
                    app.enqueue(id, cx);
                }
            }
        }
    });

    // the window's close button hides it (the schedules keep running); "Quit" in the icon's menu really quits
    let quitting = Rc::new(Cell::new(false));
    let q = quitting.clone();
    let hwnd_v = hwnd.0 as isize;
    // Explorer was started again: its new taskbar has none of the icons
    let taskbar = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    win.set_hook(Some(Rc::new(move |msg, _wp, lp| {
        let hwnd = HWND(hwnd_v as _);
        let quit = |q: &Cell<bool>| {
            q.set(true);
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        };
        match msg {
            WM_CLOSE if keep.get() && !q.get() => {
                sys::show(hwnd, false);
                Some(LRESULT(0))
            }
            sys::WM_TRAY => {
                match lp.0 as u32 {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => sys::show(hwnd, true),
                    WM_RBUTTONUP | WM_CONTEXTMENU => {
                        let (open, run, bye) = (i18n::tr("Open Plume Backup"), i18n::tr("Back up all now"), i18n::tr("Quit"));
                        match sys::tray_menu(hwnd, open, run, bye) {
                            sys::MENU_OPEN => sys::show(hwnd, true),
                            sys::MENU_RUN => {
                                window::Window { hwnd }.sender().send(|h, cx| {
                                    if let Some(app) = ui::with_app(h) {
                                        let ids: Vec<u64> = app.store.plans.iter().filter(|p| !p.paused).map(|p| p.id).collect();
                                        for id in ids {
                                            app.enqueue(id, cx);
                                        }
                                    }
                                });
                            }
                            sys::MENU_QUIT => quit(&q),
                            _ => {}
                        }
                    }
                    _ => {}
                }
                Some(LRESULT(0))
            }
            m if m == taskbar && taskbar != 0 => {
                let tip = window::Window { hwnd }.with(|h, _| ui::with_app(h).map(|a| a.tray_text())).flatten().unwrap_or_default();
                sys::tray_add(hwnd, &tip);
                None
            }
            _ => None,
        }
    })));
    #[cfg(feature = "test-hook")]
    test_hook::start(win, quitting);
    #[cfg(not(feature = "test-hook"))]
    let _ = quitting;
    window::run();
}
