// Plume Drop — send files, photos, text and links between this PC and a phone on the same Wi-Fi. The phone scans a
// QR code and gets a page served by this PC: no account, nothing to install, nothing goes through the internet.
//
//   plume-drop.exe [files…]     the window (and offers the files given to the phones)
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod http;
mod hub;
mod i18n;
#[rustfmt::skip]
mod i18n_more;
mod net;
mod settings;
#[cfg(feature = "test-hook")]
mod test_hook;
mod thumb;
mod today;
mod ui;
mod util;
mod zip;

use plume_ui::{Color, Gfx, Theme, window};
use std::rc::Rc;
use windows::Win32::{
    Foundation::LRESULT,
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
        Ole::OleInitialize,
    },
    UI::{
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
        Shell::{DragAcceptFiles, DragFinish, HDROP},
        WindowsAndMessaging::WM_DROPFILES,
    },
};

/// Marks the window: a second launch finds it, hands it its files and brings it forward.
const MARK: &str = "PlumeDropWindow";

/// The theme chosen in Plume Suite (Appearance), else Plume Web's, else Windows'; the accent chosen in Plume
/// Suite, else Plume Drop's green.
fn theme() -> Theme {
    let dark = plume_ui::look::dark("system");
    Theme::new(dark, plume_ui::look::accent(Color::parse(if dark { "#22c55e" } else { "#16a34a" })))
}

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let line = raw.iter().map(|a| format!("\"{a}\"")).collect::<Vec<_>>().join(" ");
    // already running: it takes the files and comes forward
    if std::env::var_os("PLUME_DROP_TEST_PORT").is_none()
        && let Some(w) = window::find(MARK)
    {
        w.send_text(&line);
        return;
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let gfx = Rc::new(Gfx::new().expect("Direct2D"));
    let theme = theme();
    let o = window::Options {
        title: "Plume Drop".into(),
        size: (1060.0, 720.0),
        min: (480.0, 520.0),
        dark: theme.dark,
        background: theme.bg,
        activate: std::env::var_os("PLUME_DROP_NOACTIVATE").is_none(),
        placement: None,
    };
    let g = gfx.clone();
    let win = window::create(&gfx, o, move |win| Box::new(ui::App::new(win, g, theme))).expect("window");
    win.mark(MARK);
    // files dropped on the window are offered to the phones
    unsafe { DragAcceptFiles(win.hwnd, true) };
    win.set_hook(Some(Rc::new(move |msg, wp, _lp| {
        if msg != WM_DROPFILES {
            return None;
        }
        let drop = HDROP(wp.0 as _);
        let paths = ui::dropped_files(drop);
        unsafe { DragFinish(drop) };
        win.with(|h, cx| {
            if let Some(app) = ui::with_app(h) {
                app.share(paths, cx);
            }
        });
        Some(LRESULT(0))
    })));
    if !raw.is_empty() {
        let paths = raw.iter().map(std::path::PathBuf::from).collect();
        win.with(|h, cx| {
            if let Some(app) = ui::with_app(h) {
                app.share(paths, cx);
            }
        });
    }
    #[cfg(feature = "test-hook")]
    test_hook::start(win);
    window::run();
}
