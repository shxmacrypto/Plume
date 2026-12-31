// Plume Music — your music, YouTube Music's catalog and the playlists you import from Spotify, Apple Music and
// SoundCloud, with synced lyrics, animated covers and backgrounds, in one light native player.
//
//   plume-music.exe [files…]     the window (and plays the files given)
//   plume-music.exe plume-music://jam/<code>     the same, and asks to join that Jam
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod account;
mod accounts;
mod align;
mod art;
mod artist;
mod audio;
mod beat;
mod cache;
mod clip;
mod community;
mod devices;
mod direct;
mod eq;
mod facts;
mod files;
mod header;
mod history;
mod homemix;
mod i18n;
#[rustfmt::skip]
mod i18n_more;
mod import;
mod jam;
mod library;
mod link;
mod loud;
mod lyrics;
mod m3u;
mod mp4;
mod net;
mod nocase;
mod opus;
mod order;
mod recap;
mod romanize;
mod settings;
mod smart;
mod smtc;
mod tags;
mod taskbar;
mod taste;
#[cfg(feature = "test-hook")]
mod test_hook;
mod there;
mod today;
mod translate;
mod ui;
mod uploads;
mod viz;
mod wasapi;
mod watch;
mod wave;
mod webpage;
mod yt;
mod zip;

use plume_ui::{Gfx, launch, window};
use std::rc::Rc;
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, LRESULT},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            Ole::OleInitialize,
            Threading::{CreateMutexW, GetCurrentProcess, GetProcessTimes},
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP},
            WindowsAndMessaging::{WM_DPICHANGED, WM_DROPFILES, WM_SETTINGCHANGE},
        },
    },
    core::HSTRING,
};

pub const LOGO: &[u8] = include_bytes!("../../../assets/brand/plume-music-256.png");
const MARK: &str = "PlumeMusicWindow";

/// The mark of the window, by which the next start finds it. A test has its own, never the person's.
fn mark() -> String {
    #[cfg(feature = "test-hook")]
    if let Ok(m) = std::env::var("PLUME_MUSIC_MARK") {
        return m;
    }
    MARK.into()
}

/// One window for everything that is opened (tests open as many as they want).
fn alone() -> bool {
    #[cfg(feature = "test-hook")]
    if std::env::var_os("PLUME_MUSIC_MARK").is_some() {
        return true;
    }
    std::env::var_os("PLUME_MUSIC_TEST_PORT").is_none()
}

/// Dark or not when the app's own setting says "system": Plume Suite's choice (Settings > Appearance), else
/// Plume Web's, else Windows' (`plume_ui::look`).
pub fn system_dark() -> bool {
    plume_ui::look::dark("system")
}

/// The paths of files dropped on the window.
fn dropped(drop: HDROP) -> Vec<std::path::PathBuf> {
    unsafe {
        let list = (0..DragQueryFileW(drop, u32::MAX, None))
            .map(|i| {
                let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let len = DragQueryFileW(drop, i, Some(&mut name)) as usize;
                String::from_utf16_lossy(&name[..len]).into()
            })
            .collect();
        DragFinish(drop);
        list
    }
}

/// When this copy of the program was started (milliseconds, Windows' clock).
fn started() -> u64 {
    let [mut made, mut a, mut b, mut c] = [windows::Win32::Foundation::FILETIME::default(); 4];
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), &mut made, &mut a, &mut b, &mut c) };
    ((made.dwHighDateTime as u64) << 32 | made.dwLowDateTime as u64) / 10_000
}

fn main() {
    let raw: Vec<String> = launch::args();
    // --register-defaults / --unregister-defaults: Windows default app (run by Plume Suite and the installer)
    if let Some(code) = plume_defaults::switch(&plume_defaults::MUSIC, &raw) {
        std::process::exit(code);
    }
    // --install-tools: yt-dlp and FFmpeg, without a window (run by Plume Suite after it installed the app)
    if let Some(code) = yt::command(&raw) {
        std::process::exit(code);
    }
    let line = raw.iter().map(|a| format!("\"{a}\"")).chain([format!("{}{}", ui::STARTED, started())]).collect::<Vec<_>>().join(" ");
    let mark = mark();
    // already open: it takes the files and comes forward. Explorer starts one copy per selected file, all at once: the
    // first opens the window, the others wait for it and hand it their file
    if alone() {
        // (never closed: it is there as long as this copy lives)
        let _ = unsafe { CreateMutexW(None, true, &HSTRING::from(format!("{mark}Starting"))) };
        let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        for _ in 0..if already { 100 } else { 1 } {
            if let Some(w) = window::find(&mark) {
                // (a window that is busy for seconds may not have had it: said again, a song is never there twice)
                for _ in 0..4 {
                    if w.send_text(&line) {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
                return;
            }
            if already {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    // (Plume Music draws its own Liquid glass, which follows Plume Suite's Glass switch: never the shared glass too)
    plume_ui::look::own_glass();
    let gfx = Rc::new(Gfx::new().expect("Direct2D"));
    let dark = system_dark();
    let o = window::Options {
        title: "Plume Music".into(),
        size: (1240.0, 760.0),
        min: (860.0, 600.0),
        dark,
        background: plume_ui::Theme::new(dark, None).bg,
        activate: std::env::var_os("PLUME_MUSIC_NOACTIVATE").is_none(),
        placement: None,
    };
    let g = gfx.clone();
    let win = window::create(&gfx, o, move |win| Box::new(ui::App::new(win, g, dark))).expect("window");
    win.mark(&mark);
    unsafe { DragAcceptFiles(win.hwnd, true) };
    // the buttons under the window's preview in the taskbar: given when the taskbar says its button is there,
    // redrawn with Windows' colors, and their clicks
    let (created, sender) = (taskbar::created_msg(), win.sender());
    // (Settings > Phone: the close button may leave Plume Music near the clock, ui/phone_tray.rs)
    let (tray_sender, hwnd_v) = (win.sender(), win.hwnd.0 as isize);
    win.set_hook(Some(Rc::new(move |msg, wp, lp| {
        if let Some(r) = ui::phone_tray::hook(windows::Win32::Foundation::HWND(hwnd_v as _), msg, lp, &tray_sender) {
            return Some(r);
        }
        if msg == created || msg == WM_SETTINGCHANGE || msg == WM_DPICHANGED {
            sender.send(move |h, _| {
                if let Some(t) = ui::with_app(h).and_then(|app| app.thumb.as_mut()) {
                    if msg == created { t.created() } else { t.look_changed() }
                }
            });
            return None;
        }
        // files dropped on the window: songs to play, a list, or what another service exported (ui/accounts.rs)
        if msg == WM_DROPFILES {
            let files = dropped(HDROP(wp.0 as _));
            sender.send(move |h, cx| {
                if let Some(app) = ui::with_app(h) {
                    app.dropped(files, cx);
                }
            });
            return Some(LRESULT(0));
        }
        let button = taskbar::clicked(msg, wp)?;
        sender.send(move |h, cx| {
            if let Some(app) = ui::with_app(h) {
                app.thumb_click(button, cx);
            }
        });
        Some(LRESULT(0))
    })));
    if !raw.is_empty() {
        win.with(|h, cx| {
            if let Some(app) = ui::with_app(h) {
                app.open_args(&line, cx);
            }
        });
    }
    #[cfg(feature = "test-hook")]
    test_hook::start(win);
    window::run();
}
