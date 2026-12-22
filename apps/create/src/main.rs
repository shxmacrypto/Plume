// Plume Create — photo editing and graphic design in one native app.
//
//   plume-create.exe [file]   the window; a photo opens to edit, a .plumecreate project opens as it was saved
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clip;
mod engine;
mod i18n;
#[rustfmt::skip]
mod i18n_more;
mod recovery;
mod settings;
#[cfg(feature = "test-hook")]
mod test_hook;
mod text;
mod ui;
mod wic;

use plume_ui::{Gfx, Pt, window};
use std::{path::PathBuf, rc::Rc};
use windows::Win32::{
    Foundation::{LRESULT, POINT},
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
        Ole::OleInitialize,
    },
    UI::{
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
        Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, DragQueryPoint, HDROP},
        WindowsAndMessaging::{WM_CLOSE, WM_DROPFILES, WM_QUERYENDSESSION},
    },
};

const MARK: &str = "PlumeCreateWindow";
pub const LOGO: &[u8] = include_bytes!("../../../assets/brand/plume-create-256.png");

/// Dark or not when the app's own setting says "system": Plume Suite's choice (Settings > Appearance), else
/// Plume Web's, else Windows' (`plume_ui::look`).
pub fn system_dark() -> bool {
    plume_ui::look::dark("system")
}

/// The paths of files dropped on the window, and where they fell (pixels of the window's client area).
fn dropped(drop: HDROP) -> (Vec<PathBuf>, POINT) {
    unsafe {
        let mut at = POINT::default();
        let _ = DragQueryPoint(drop, &mut at);
        let n = DragQueryFileW(drop, u32::MAX, None);
        let list = (0..n)
            .filter_map(|i| {
                let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let len = (DragQueryFileW(drop, i, Some(&mut name)) as usize).min(name.len());
                (len > 0).then(|| PathBuf::from(String::from_utf16_lossy(&name[..len])))
            })
            .collect();
        DragFinish(drop);
        (list, at)
    }
}

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    // --register-defaults / --unregister-defaults: Windows default app (run by Plume Suite and the installer)
    if let Some(code) = plume_defaults::switch(&plume_defaults::CREATE, &raw) {
        std::process::exit(code);
    }
    let file = raw.iter().map(PathBuf::from).find(|p| p.is_file());
    let testing = std::env::var_os("PLUME_CREATE_TEST_PORT").is_some();
    // already open: it takes the file and comes forward
    if !testing && let Some(w) = window::find(MARK) {
        if let Some(f) = &file {
            w.send_text(&format!("\"{}\"", f.display()));
        } else {
            w.send_text("");
        }
        return;
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let set = settings::Settings::load();
    i18n::set(&set.lang);
    let gfx = Rc::new(Gfx::new().expect("Direct2D"));
    let dark = ui::theme_dark(&set);
    let o = window::Options {
        title: "Plume Create".into(),
        size: (1360.0, 860.0),
        min: (980.0, 620.0),
        dark,
        background: if dark { plume_ui::Color::hex(0x1c1c1e) } else { plume_ui::Color::hex(0xf2f2f7) },
        activate: std::env::var_os("PLUME_CREATE_NOACTIVATE").is_none(),
        placement: None,
    };
    let win = window::create(&gfx, o, move |win| Box::new(ui::App::new(win, set))).expect("window");
    win.mark(MARK);
    // pictures and projects dragged from File Explorer: put in where they fall
    unsafe { DragAcceptFiles(win.hwnd, true) };
    let sender = win.sender();
    win.set_hook(Some(Rc::new(move |msg, wp, _lp| {
        // Windows signs out or restarts, or an update closes the app: the same question, and Windows says why it waits
        if msg == WM_QUERYENDSESSION {
            let keep = win.with(|h, cx| ui::with_app(h).is_some_and(|app| app.ask_end_session(cx))).unwrap_or(false);
            return keep.then_some(LRESULT(0));
        }
        // closing with changes not saved: the window stays and asks first
        if msg == WM_CLOSE {
            let keep = win.with(|h, cx| ui::with_app(h).is_some_and(|app| app.ask_close(cx))).unwrap_or(false);
            return keep.then_some(LRESULT(0));
        }
        if msg != WM_DROPFILES {
            return None;
        }
        let (files, at) = dropped(HDROP(wp.0 as _));
        sender.send(move |h, cx| {
            if let Some(app) = ui::with_app(h) {
                let s = cx.scale;
                app.dropped(files, Some(Pt { x: at.x as f32 / s, y: at.y as f32 / s }), cx);
            }
        });
        Some(LRESULT(0))
    })));
    if let Some(f) = file {
        win.with(|h, cx| {
            if let Some(app) = ui::with_app(h) {
                app.open_path(&f, cx);
            }
        });
    }
    #[cfg(feature = "test-hook")]
    test_hook::start(win);
    window::run();
}
