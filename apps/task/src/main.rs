// Plume Task — see what uses your processor, memory, disk, graphics and battery, in plain words, and stop it.
// Programs grouped by executable, live graphs, the programs that start with Windows. Nothing goes online.
//
//   plume-task.exe                         the window (a second launch brings the open one forward)
//   plume-task.exe --end g:<pid>:<start>   the window, on the End dialog of that process's program (p: the process);
//                                          what "Restart as administrator" asks for
//   plume-task.exe --page startup          the window, on that page (apps, perf, startup, settings)
//   ... --user <SID>                       added by "Restart as administrator": the account that asked, whose startup
//                                          entries are "your account" even when another one's password gave the rights
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod i18n;
#[rustfmt::skip]
mod i18n_more;
mod model;
mod pdh;
mod sampler;
mod services;
mod settings;
mod shell;
mod startup;
mod sys;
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

pub const LOGO: &[u8] = include_bytes!("../../../assets/brand/plume-task-256.png");
const MARK: &str = "PlumeTaskWindow";

/// Dark or not when the app's own setting says "system": Plume Suite's choice (Settings > Appearance), else
/// Plume Web's, else Windows' (`plume_ui::look`).
pub fn system_dark() -> bool {
    plume_ui::look::dark("system")
}

fn main() {
    // already open: it comes forward (one that doesn't answer is left alone: this one opens)
    if std::env::var_os("PLUME_TASK_TEST_PORT").is_none() && launch::start(MARK, Some("")) == Start::Given {
        return;
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let gfx = Rc::new(Gfx::new().expect("Direct2D"));
    let dark = system_dark();
    let o = window::Options {
        title: "Plume Task".into(),
        size: (1180.0, 760.0),
        min: (1000.0, 600.0),
        dark,
        background: if dark { plume_ui::Color::hex(0x131416) } else { plume_ui::Color::hex(0xf5f6f7) },
        activate: std::env::var_os("PLUME_TASK_NOACTIVATE").is_none(),
        placement: None,
    };
    let g = gfx.clone();
    let win = window::create(&gfx, o, move |win| Box::new(ui::App::new(win, g, dark))).expect("window");
    win.mark(MARK);
    sys::hear_launches(win.hwnd);
    let args: Vec<String> = launch::args();
    win.with(|h, cx| {
        if let Some(app) = ui::with_app(h) {
            if let Some(sid) = ui::user_arg(&args) {
                app.startup_src = startup::Source::for_account(sid).into();
            }
            // (the page of last time too: a page can have something to read when it opens)
            app.start(ui::Start::parse(&args).unwrap_or(ui::Start::Page(app.page)), cx);
        }
    });
    #[cfg(feature = "test-hook")]
    test_hook::start(win);
    window::run();
}
