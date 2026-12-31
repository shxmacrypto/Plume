// Plume Snap — screen captures: a key freezes the screen, an area is chosen and drawn on right there, then copied,
// saved, pinned, read, printed or recorded. It waits near the clock and weighs almost nothing there.
//
//   plume-snap.exe                      the window
//   plume-snap.exe --background         no window, only the icon near the clock (start with Windows)
//   plume-snap.exe --area               freezes the screen (also --window, --screen, --all; --delay 5)
//   plume-snap.exe --again              the area of last time
//   plume-snap.exe --text | --color     reads the text of an area, picks a colour
//   plume-snap.exe --record | --stop    records an area; ends the recording
//   plume-snap.exe --history            the window, on the history (also --settings)
//   plume-snap.exe <picture>            draws on a picture of the disk (also --edit, --pin)
//   plume-snap.exe --unregister         no more start with Windows, Print Screen given back, and it quits (uninstall)
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod area;
mod board;
mod cli;
mod clip;
mod colors;
mod drag;
mod draw;
mod files;
mod history;
mod i18n;
#[rustfmt::skip]
mod i18n_more;
mod keys;
mod light;
mod msg;
mod ocr;
mod pic;
mod print;
mod prtsc;
mod record;
mod redact;
mod screen;
mod settings;
mod share;
mod stage;
mod sys;
#[cfg(feature = "test-hook")]
mod test_hook;
mod ui;

use cli::{Ask, Goal, Pick};
use i18n::tr;
use plume_ui::{
    Gfx,
    launch::{self, Start},
    window,
};
use settings::Settings;
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::LRESULT,
        System::{Ole::OleInitialize, SystemInformation::GetTickCount},
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

/// Marks the window: a second launch finds it.
const MARK: &str = "PlumeSnapWindow";

/// When the message being handled was sent: the time a key waited in the queue counts too.
fn asked_at() -> Instant {
    let waited = unsafe { GetTickCount().wrapping_sub(GetMessageTime() as u32) };
    let now = Instant::now();
    now.checked_sub(Duration::from_millis(waited.min(2000) as u64)).unwrap_or(now)
}

fn unregister() {
    sys::set_autostart(false);
    if let Some(w) = window::find(MARK) {
        w.send_text("--quit");
        for _ in 0..50 {
            if window::find(MARK).is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    // Windows has its key back (the settings are read once the running Plume Snap no longer writes them)
    let dir = files::dir();
    if dir.join("settings.json").is_file() {
        let mut s = Settings::load(&dir);
        if s.print_screen || s.print_screen_was.is_some() {
            prtsc::give_back(s.print_screen_was.take());
            s.print_screen = false;
            // (installed again one day, it asks again)
            s.asked = false;
            s.save(&dir);
        }
    }
}

/// The menu of the icon near the clock.
fn tray_menu(win: window::Window) -> Option<Ask> {
    let going = win.with(|h, _| ui::with_app(h).map(|a| a.going.is_some())).flatten().unwrap_or(false);
    let lines = [
        sys::line(1, tr("Capture an area")),
        sys::line(2, tr("Capture a window")),
        sys::line(3, tr("Capture the whole screen")),
        sys::SEPARATOR,
        sys::line(4, if going { tr("Stop the recording") } else { tr("Record the screen") }),
        sys::line(5, tr("Pick a colour")),
        sys::line(6, tr("Read text")),
        sys::SEPARATOR,
        sys::line(7, tr("History")),
        sys::line(8, tr("Settings")),
        sys::SEPARATOR,
        sys::line(9, tr("Quit")),
    ];
    let at_once = |goal, pick| Ask::Capture { goal, pick, delay: Some(0) };
    Some(match sys::popup_menu(win.hwnd, &lines, 1) {
        1 => at_once(Goal::Picture, Pick::Area),
        2 => at_once(Goal::Picture, Pick::Window),
        3 => at_once(Goal::Picture, Pick::Screen),
        4 if going => Ask::Stop,
        4 => at_once(Goal::Record, Pick::Area),
        5 => at_once(Goal::Color, Pick::Area),
        6 => at_once(Goal::Text, Pick::Area),
        7 => Ask::Page("history".into()),
        8 => Ask::Page("settings".into()),
        9 => Ask::Quit,
        _ => return None,
    })
}

fn main() {
    let args: Vec<String> = launch::args();
    if args.iter().any(|a| a.eq_ignore_ascii_case("--unregister")) {
        unregister();
        return;
    }
    let ask = Ask::parse(&args);
    // already running: it does what was asked
    let line = cli::to_text(&args);
    if std::env::var_os("PLUME_SNAP_TEST_PORT").is_none() && launch::start(MARK, (ask != Ask::Background).then_some(&line)) != Start::Open {
        return;
    }
    if matches!(ask, Ask::Quit | Ask::Stop) {
        return;
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
    }
    sys::keep_parts();
    sys::go_first();
    let Ok(gfx) = Gfx::new().map(Rc::new) else { return };
    let dir = files::dir();
    let set = Settings::load(&dir);
    i18n::set(&set.lang);
    let theme = ui::theme_for(&set);
    let quitting = Rc::new(Cell::new(false));
    let shown = matches!(ask, Ask::Open | Ask::Page(_));

    let o = window::Options {
        title: "Plume Snap".into(),
        size: (1020.0, 720.0),
        min: (780.0, 540.0),
        dark: theme.dark,
        background: theme.bg,
        activate: shown && !sys::no_activate(),
        placement: None,
    };
    let (g, d, q) = (gfx.clone(), dir.clone(), quitting.clone());
    let Ok(win) = window::create(&gfx, o, move |win| {
        // (the window is drawn once, out of sight: the graphics card is ready for the first capture)
        sys::cloak(win.hwnd, !shown);
        Box::new(ui::App::new(win, g, d, set, q))
    }) else {
        return;
    };
    win.mark(MARK);
    let hwnd = win.hwnd;
    if !shown {
        sys::show(hwnd, false);
        sys::cloak(hwnd, false);
    }
    msg::listen(win.sender());
    let tip = win.with(|h, _| {
        ui::with_app(h).map(|a| {
            a.register_keys();
            a.tray_tip()
        })
    });
    sys::tray_add(hwnd, &tip.flatten().unwrap_or_default());

    let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    let q = quitting.clone();
    win.set_hook(Some(Rc::new(move |msg, wp, lp| {
        match msg {
            WM_HOTKEY => {
                let since = asked_at();
                win.with(|h, cx| {
                    if let Some(a) = ui::with_app(h) {
                        a.hotkey(wp.0 as i32, since, cx);
                    }
                });
                Some(LRESULT(0))
            }
            // (Print Screen for the shortcut being typed)
            WM_KEYUP | WM_SYSKEYUP if wp.0 == keys::PRINT as usize => {
                win.with(|h, cx| {
                    if let Some(a) = ui::with_app(h) {
                        a.print_typed(keys::Hotkey::held(), cx);
                    }
                });
                None
            }
            WM_CLOSE if !q.get() => {
                win.with(|h, _| {
                    if let Some(a) = ui::with_app(h) {
                        a.stop_typing();
                    }
                });
                sys::show(hwnd, false);
                Some(LRESULT(0))
            }
            sys::WM_TRAY => {
                let since = asked_at();
                let ask = match lp.0 as u32 & 0xffff {
                    WM_LBUTTONUP => Some(Ask::Capture { goal: Goal::Picture, pick: Pick::Area, delay: Some(0) }),
                    WM_RBUTTONUP | WM_CONTEXTMENU => tray_menu(win),
                    _ => None,
                };
                if let Some(ask) = ask {
                    win.with(|h, cx| {
                        if let Some(a) = ui::with_app(h) {
                            a.ask(ask, since, cx);
                        }
                    });
                }
                Some(LRESULT(0))
            }
            _ if msg == taskbar_created => {
                // Explorer started again: the icon comes back
                let tip = win.with(|h, _| ui::with_app(h).map(|a| a.tray_tip())).flatten().unwrap_or_default();
                sys::tray_add(hwnd, &tip);
                None
            }
            _ => None,
        }
    })));

    // recordings that a PC which stopped had left
    let work = dir.join("recording");
    let folder = Settings::load(&dir).save_dir();
    if work.is_dir() {
        std::thread::spawn(move || {
            pic::init_thread();
            let list = record::rescue(&work, &folder);
            if !list.is_empty() {
                msg::post(msg::Msg::Rescued(list));
            }
        });
    }
    if ask != Ask::Background {
        msg::post(msg::Msg::Ask(ask));
    }
    #[cfg(feature = "test-hook")]
    test_hook::start(win);
    window::run();
}
