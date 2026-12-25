// Plume Replay — keeps the last moments of the game being played, in memory, and saves them as a clip when a key is
// pressed. The clips are watched, cut and copied in its window. Nothing is sent anywhere.
//
//   plume-replay.exe                      the window
//   plume-replay.exe --background         no window, only the icon near the clock (start with Windows)
//   plume-replay.exe --save               saves a clip now, as the key does (for a Stream Deck, a script)
//   plume-replay.exe --pause | --resume   keeps nothing until it is told to go on; goes on
//   plume-replay.exe --settings           the window, on the settings
//   plume-replay.exe --quit               ends the one that runs
//   plume-replay.exe --unregister         no more start with Windows, and it quits (uninstall)
#![cfg_attr(all(not(debug_assertions), not(feature = "test-hook")), windows_subsystem = "windows")]

#[cfg(feature = "test-hook")]
mod bench;
mod chime;
mod cost;
mod draw;
mod engine;
mod export;
mod files;
mod games;
mod i18n;
#[rustfmt::skip]
mod i18n_more;
mod keys;
mod library;
#[cfg(feature = "test-hook")]
mod load;
mod mp4read;
mod msg;
mod ops;
mod pix;
mod settings;
mod stores;
mod sys;
#[cfg(feature = "test-hook")]
mod test_hook;
mod thumbs;
mod toast;
mod tray;
mod ui;
mod video;

use engine::clock;
use plume_ui::{Gfx, Handler, Window, window};
use settings::Settings;
use std::{cell::Cell, rc::Rc, time::Duration};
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
const MARK: &str = "PlumeReplayWindow";

/// The first copy of the program opens the window; one started at nearly the same time waits for it, and hands it what it
/// was asked.
fn alone() -> bool {
    use windows::Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError},
        System::Threading::CreateMutexW,
    };
    // (never closed by the first: it is there as long as that copy lives)
    let m = unsafe { CreateMutexW(None, false, w!("PlumeReplayWindowStarting")) };
    let first = unsafe { GetLastError() } != ERROR_ALREADY_EXISTS;
    if !first && let Ok(m) = m {
        let _ = unsafe { CloseHandle(m) };
    }
    first
}

/// When the key of the message being handled was pressed: the time it waited in the queue counts too.
fn pressed_at() -> i64 {
    let waited = unsafe { GetTickCount().wrapping_sub(GetMessageTime() as u32) };
    clock::now() - waited.min(2000) as i64 * 10_000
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
    // (the pictures and the copies of clips are no use without the program, and nothing would take them away later)
    for d in ["thumbs", "copies"] {
        let _ = std::fs::remove_dir_all(files::dir().join(d));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |n: &str| args.iter().any(|a| a.eq_ignore_ascii_case(n));
    #[cfg(feature = "test-hook")]
    {
        bench::tell_crashes();
        if ["--bench", "--many", "--load", "--memory", "--shaders", "--mics", "--game", "--make", "--codecs"].iter().any(|n| has(n)) {
            return bench::main();
        }
    }
    if has("--unregister") {
        return unregister();
    }
    // already running: it does what was asked
    let order = ["--quit", "--save", "--pause", "--resume"].iter().any(|n| has(n));
    let mut there = None;
    if !cfg!(feature = "test-hook") || std::env::var_os("PLUME_REPLAY_TEST_PORT").is_none() {
        there = window::find(MARK);
        if there.is_none() && !order && !alone() {
            for _ in 0..100 {
                std::thread::sleep(Duration::from_millis(100));
                there = window::find(MARK);
                // (the other copy was closing, and finished a clip: this one opens the window)
                if there.is_some() || alone() {
                    break;
                }
            }
        }
    }
    if let Some(w) = there {
        if !has("--background") {
            // (what it opens may come in front: this launch has the right to it, and gives it)
            unsafe {
                let mut pid = 0;
                GetWindowThreadProcessId(w.hwnd, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
            }
            w.send_text(&args.join("\n"));
        }
        return;
    }
    if order {
        return;
    }
    // (the tests' program never opens its window in front of the person)
    #[cfg(feature = "test-hook")]
    if !test_hook::unseen() && std::env::var_os("PLUME_REPLAY_HERE").is_none() {
        eprintln!("this is the program of the tests: tests/e2e.py starts it, on a desktop nobody sees (docs/ai/apps/replay/tests.md)");
        std::process::exit(9);
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
    }
    sys::keep_parts();
    let Ok(gfx) = Gfx::new().map(Rc::new) else { return };
    let dir = files::dir();
    let set = Settings::load(&dir);
    i18n::set(&set.lang);
    let theme = ui::theme_for(&set);
    let quitting = Rc::new(Cell::new(false));
    let shown = !has("--background");

    let o = window::Options {
        title: "Plume Replay".into(),
        size: (1080.0, 740.0),
        min: (820.0, 560.0),
        dark: theme.dark,
        background: theme.bg,
        activate: shown && !sys::no_activate(),
        placement: set.win.map(|(x, y, w, h, maximized)| window::Placement { x, y, w, h, maximized }),
    };
    let (g, d, q) = (gfx.clone(), dir.clone(), quitting.clone());
    let make = move |win: Window| -> Box<dyn Handler> {
        // (first of all: what the threads of the app tell from now on waits for the window)
        msg::listen(win.sender());
        Box::new(ui::App::new(win, g, d, set, q))
    };
    let Ok(win) = (if shown { window::create(&gfx, o, make) } else { window::create_hidden(&gfx, o, make) }) else { return };
    win.mark(MARK);
    let hwnd = win.hwnd;
    win.with(|h, cx| {
        if let Some(a) = ui::with_app(h) {
            a.begin(cx);
        }
    });

    let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    let q = quitting.clone();
    win.set_hook(Some(Rc::new(move |msg, wp, lp| {
        match msg {
            // (while the window draws at the pace of the screen, an image always waits, and Windows hands out no timer: one
            // passes before each image, or nothing timed happens for as long as a clip plays; of any window of this thread:
            // the word over the game has a timer of its own)
            WM_PAINT => unsafe {
                let mut m = MSG::default();
                if PeekMessageW(&mut m, None, WM_TIMER, WM_TIMER, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
                (!sys::exists(hwnd)).then_some(LRESULT(0))
            },
            WM_HOTKEY if keys::IDS.contains(&(wp.0 as i32)) => {
                // (through the messages: they wait while the app is in the middle of something)
                msg::post(msg::Msg::Key(pressed_at()));
                Some(LRESULT(0))
            }
            WM_CLOSE if !q.get() => {
                win.with(|h, cx| {
                    if let Some(a) = ui::with_app(h) {
                        a.put_away(cx);
                    }
                });
                Some(LRESULT(0))
            }
            tray::WM_TRAY => {
                let chosen = match lp.0 as u32 & 0xffff {
                    WM_LBUTTONUP => 4,
                    WM_RBUTTONUP | WM_CONTEXTMENU => {
                        let lines = win.with(|h, _| ui::with_app(h).map(|a| a.tray_menu())).flatten().unwrap_or_default();
                        sys::popup_menu(hwnd, &lines, 4)
                    }
                    _ => 0,
                };
                if chosen != 0 {
                    msg::post(msg::Msg::Tray(chosen));
                }
                Some(LRESULT(0))
            }
            _ if msg == taskbar_created => {
                // Explorer started again: the icon comes back
                win.with(|h, _| {
                    if let Some(a) = ui::with_app(h) {
                        a.flow.tray.back();
                    }
                });
                None
            }
            _ => None,
        }
    })));
    if shown {
        msg::post(msg::Msg::Ask(args));
    }
    #[cfg(feature = "test-hook")]
    test_hook::start(win);
    window::run();
    ui::flow::finish(std::time::Duration::from_secs(60));
    sys::leave()
}
