// Plume Convert — drop a file, get it in the format you need: videos and sounds through FFmpeg (downloaded the first
// time it is needed), pictures through Windows' own imaging. Everything happens on this PC.
//
//   plume-convert.exe [files…]     the window, with the files in the queue
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(test)]
mod e2e_tests;
mod ffmpeg;
mod i18n;
#[rustfmt::skip]
mod i18n_more;
mod image;
mod naming;
mod opts;
mod queue;
mod settings;
mod shell;
#[cfg(feature = "test-hook")]
mod test_hook;
mod today;
mod tools;
mod ui;

use plume_ui::{Gfx, window};
use std::{path::PathBuf, rc::Rc};
use windows::{
    Win32::{
        Foundation::LRESULT,
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            Ole::OleInitialize,
            Threading::CreateMutexW,
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP},
            WindowsAndMessaging::{WM_CLOSE, WM_DROPFILES},
        },
    },
    core::w,
};

pub const LOGO: &[u8] = include_bytes!("../../../assets/brand/plume-convert-256.png");
const MARK: &str = "PlumeConvertWindow";

/// Dark or not when the app's own setting says "system": Plume Suite's choice (Settings > Appearance), else
/// Plume Web's, else Windows' (`plume_ui::look`).
pub fn system_dark() -> bool {
    plume_ui::look::dark("system")
}

/// The paths of a list of files as Windows gives it (dropped on the window, or copied in Explorer).
fn names_in(drop: HDROP) -> Vec<PathBuf> {
    unsafe {
        (0..DragQueryFileW(drop, u32::MAX, None))
            .map(|i| {
                let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let len = DragQueryFileW(drop, i, Some(&mut name)) as usize;
                PathBuf::from(String::from_utf16_lossy(&name[..len]))
            })
            .collect()
    }
}

/// The paths of files dropped on the window.
fn dropped(drop: HDROP) -> Vec<PathBuf> {
    let list = names_in(drop);
    unsafe { DragFinish(drop) };
    list
}

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    // --install-tools: FFmpeg, without a window (run by Plume Suite after it installed the app)
    if let Some(code) = tools::command(&raw) {
        std::process::exit(code);
    }
    let line = raw.iter().map(|a| format!("\"{a}\"")).collect::<Vec<_>>().join(" ");
    let testing = std::env::var_os("PLUME_CONVERT_TEST_PORT").is_some();
    if !testing {
        // Explorer starts one copy per selected file: the first opens the window, the others hand it their file
        let first = unsafe { CreateMutexW(None, true, w!("PlumeConvertStarting")) }.ok();
        let already = unsafe { windows::Win32::Foundation::GetLastError() } == windows::Win32::Foundation::ERROR_ALREADY_EXISTS;
        let tries = if already { 30 } else { 1 };
        for _ in 0..tries {
            if let Some(w) = window::find(MARK) {
                w.send_text(&line);
                return;
            }
            if already {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        // the mutex stays held until this copy has its window
        let _ = first;
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let gfx = Rc::new(Gfx::new().expect("Direct2D"));
    let dark = system_dark();
    let o = window::Options {
        title: "Plume Convert".into(),
        size: (1120.0, 760.0),
        min: (900.0, 620.0),
        dark,
        background: if dark { plume_ui::Color::hex(0x141416) } else { plume_ui::Color::hex(0xf6f6f8) },
        activate: std::env::var_os("PLUME_CONVERT_NOACTIVATE").is_none(),
        placement: None,
    };
    let g = gfx.clone();
    let win = window::create(&gfx, o, move |win| Box::new(ui::App::new(win, g, dark))).expect("window");
    win.mark(MARK);
    // files dropped on the window join the queue
    unsafe { DragAcceptFiles(win.hwnd, true) };
    let sender = win.sender();
    win.set_hook(Some(Rc::new(move |msg, wp, _lp| {
        // closing while files are converted: the window stays and asks first
        if msg == WM_CLOSE {
            let stay = win.with(|h, cx| ui::with_app(h).is_some_and(|app| app.ask_close(cx))).unwrap_or(false);
            if stay && std::env::var_os("PLUME_CONVERT_NOACTIVATE").is_none() {
                // (asked from the taskbar, perhaps: the question has to be seen)
                win.bring_to_front();
            }
            return stay.then_some(LRESULT(0));
        }
        if msg != WM_DROPFILES {
            return None;
        }
        let files = dropped(HDROP(wp.0 as _));
        sender.send(move |h, cx| {
            if let Some(app) = ui::with_app(h) {
                app.add_paths(files, cx);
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
