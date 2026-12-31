// Plume Cut — a video editor: import clips, pictures and music, arrange them on a timeline (cut, trim, move,
// split, speed, transitions, texts, colour), watch the result and export it, all on this PC (FFmpeg does the
// decoding and the encoding).
//
//   plume-cut.exe                         the start screen (new project, recent projects)
//   plume-cut.exe project.plumecut        opens a project
//   plume-cut.exe --add <files…>          a new project holding these clips (Plume Media's "Open in Plume Cut")
//   plume-cut.exe <files…>                the same as --add
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod captions;
mod export;
mod ffmpeg;
mod i18n;
#[rustfmt::skip]
mod i18n_more;
mod model;
mod preview;
mod project;
mod quiet;
mod render;
mod settings;
mod source;
#[cfg(feature = "test-hook")]
mod test_hook;
mod title;
mod today;
mod tools;
mod ui;
mod voice;

use plume_ui::{
    Gfx, Pt,
    launch::{self, Start},
    window,
};
use std::{path::PathBuf, rc::Rc};
use windows::Win32::{
    Foundation::{LRESULT, POINT},
    Graphics::Imaging::{
        GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeHighQualityCubic,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
    },
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
        Ole::OleInitialize,
    },
    UI::{
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
        Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, DragQueryPoint, HDROP},
        WindowsAndMessaging::{WM_CLOSE, WM_DROPFILES},
    },
};

const MARK: &str = "PlumeCutWindow";
pub const LOGO: &[u8] = include_bytes!("../../../assets/brand/plume-cut-256.png");

/// The logo for the title bar and the start screen (64 px).
pub fn logo(wic: &IWICImagingFactory) -> Option<IWICBitmapSource> {
    unsafe {
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(LOGO).ok()?;
        let dec = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let s = wic.CreateBitmapScaler().ok()?;
        s.Initialize(&frame, 64, 64, WICBitmapInterpolationModeHighQualityCubic).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&s, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        Some(conv.into())
    }
}

/// Dark or not when the app's own setting says "system": Plume Suite's choice (Settings > Appearance), else
/// Plume Web's, else Windows' (`plume_ui::look`).
pub fn system_dark() -> bool {
    plume_ui::look::dark("system")
}

/// The paths of files dropped on the window, and where they fell (pixels in the window).
fn dropped(drop: HDROP) -> (Vec<PathBuf>, POINT) {
    unsafe {
        let mut at = POINT::default();
        let _ = DragQueryPoint(drop, &mut at);
        let n = DragQueryFileW(drop, u32::MAX, None);
        let list = (0..n)
            .map(|i| {
                let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let len = DragQueryFileW(drop, i, Some(&mut name)) as usize;
                PathBuf::from(String::from_utf16_lossy(&name[..len]))
            })
            .collect();
        DragFinish(drop);
        (list, at)
    }
}

fn main() {
    let raw: Vec<String> = launch::args();
    // --register-defaults / --unregister-defaults: Windows default app (run by Plume Suite and the installer)
    if let Some(code) = plume_defaults::switch(&plume_defaults::CUT, &raw) {
        std::process::exit(code);
    }
    // --install-tools: FFmpeg, without a window (run by Plume Suite after it installed the app)
    if let Some(code) = tools::command(&raw) {
        std::process::exit(code);
    }
    let line = raw.iter().map(|a| format!("\"{a}\"")).collect::<Vec<_>>().join(" ");
    // already open: it takes the files (one window per PC, so two never write the same project over each other)
    if std::env::var_os("PLUME_CUT_TEST_PORT").is_none() && launch::start(MARK, Some(&line)) != Start::Open {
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
        title: "Plume Cut".into(),
        size: (1440.0, 900.0),
        min: (1180.0, 720.0),
        dark,
        background: if dark { plume_ui::Color::hex(0x1c1c1e) } else { plume_ui::Color::hex(0xf2f2f7) },
        activate: std::env::var_os("PLUME_CUT_NOACTIVATE").is_none(),
        placement: None,
    };
    let g = gfx.clone();
    let win = window::create(&gfx, o, move |win| Box::new(ui::App::new(win, g, dark))).expect("window");
    win.mark(MARK);
    // files dropped from Explorer or Plume Media: into the bin, and added at the end of their tracks when dropped on
    // the timeline
    unsafe { DragAcceptFiles(win.hwnd, true) };
    let sender = win.sender();
    win.set_hook(Some(Rc::new(move |msg, wp, _lp| {
        // closing when the project could not be saved: the window stays and asks first
        if msg == WM_CLOSE {
            let stay = win.with(|h, cx| ui::with_app(h).is_some_and(|app| app.ask_close(cx))).unwrap_or(false);
            if stay && std::env::var_os("PLUME_CUT_NOACTIVATE").is_none() {
                // (asked from the taskbar, perhaps: the question has to be seen)
                win.bring_to_front();
            }
            return stay.then_some(LRESULT(0));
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
