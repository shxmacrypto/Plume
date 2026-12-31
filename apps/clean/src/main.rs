// Plume Clean — see what fills your drives and free space safely: a fast scan with a map of the space, and
// cleanup suggestions explained in plain words, never ticked for you, sent to the Recycle Bin.
//
//   plume-clean.exe              the window
//   plume-clean.exe --cleanup    the window, on the Cleanup page
//     --for <profile folder>     added by the copy that asks for administrator rights: whose window it was
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clean;
mod drives;
mod dupes;
mod i18n;
#[rustfmt::skip]
mod i18n_more;
mod scan;
mod settings;
#[cfg(feature = "test-hook")]
mod test_hook;
mod ui;

use plume_ui::{
    Gfx,
    launch::{self, Start},
    window,
};
use std::rc::Rc;
use windows::Win32::{
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
        Ole::OleInitialize,
    },
    UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
};

pub const LOGO: &[u8] = include_bytes!("../../../assets/brand/plume-clean-256.png");
const MARK: &str = "PlumeCleanWindow";

/// Dark or not when the app's own setting says "system": Plume Suite's choice (Settings > Appearance), else
/// Plume Web's, else Windows' (`plume_ui::look`).
pub fn system_dark() -> bool {
    plume_ui::look::dark("system")
}

fn main() {
    let args: Vec<String> = launch::args();
    let line = args.join(" ");
    // already open: it comes forward
    if std::env::var_os("PLUME_CLEAN_TEST_PORT").is_none() && launch::start(MARK, Some(&line)) == Start::Given {
        return;
    }
    // started as administrator for somebody: their profile
    if let Some(home) = args.iter().position(|a| a == "--for").and_then(|i| args.get(i + 1)) {
        clean::asked_by(std::path::Path::new(home));
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let gfx = Rc::new(Gfx::new().expect("Direct2D"));
    let theme = settings::Settings::load().theme;
    let dark = ui::dark_for(&theme);
    let o = window::Options {
        title: "Plume Clean".into(),
        size: (1180.0, 780.0),
        min: (880.0, 600.0),
        dark,
        background: if dark { plume_ui::Color::hex(0x121214) } else { plume_ui::Color::hex(0xf6f6f8) },
        activate: std::env::var_os("PLUME_CLEAN_NOACTIVATE").is_none(),
        placement: None,
    };
    let g = gfx.clone();
    let win = window::create(&gfx, o, move |win| Box::new(ui::App::new(win, g))).expect("window");
    win.mark(MARK);
    // a new launch has fewer rights than a window restarted as administrator: it may still ask it to come forward (that
    // message only shows a page, see `Event::Opened`)
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{ChangeWindowMessageFilterEx, MSGFLT_ALLOW, WM_COPYDATA};
        let _ = ChangeWindowMessageFilterEx(win.hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
    }
    if line.contains("--cleanup") {
        win.with(|h, cx| {
            if let Some(app) = ui::with_app(h) {
                app.go(ui::View::Cleanup, cx);
            }
        });
    }
    #[cfg(feature = "test-hook")]
    test_hook::start(win);
    window::run();
}
