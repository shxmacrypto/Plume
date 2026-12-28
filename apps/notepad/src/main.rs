// Plume Notepad — a fast plain-text editor with tabs, that can take the place of Windows Notepad, and sticky pads
// that stay over every window.
//
//   plume-notepad.exe [file…]               the window (a running Plume Notepad opens the files in tabs)
//   plume-notepad.exe --pad                 a new sticky pad
//   plume-notepad.exe --background          only the pads and the icon near the clock (sign-in)
//   plume-notepad.exe --ifeo <notepad.exe> [file]
//                                           how Windows starts it in place of notepad.exe (Image File Execution
//                                           Options): the path of notepad.exe is skipped
//   plume-notepad.exe --set-default on|off  (as administrator) Windows Notepad's replacement, on or off
//   plume-notepad.exe --unregister          everything Plume Notepad put in the registry removed (the
//                                           replacement through Windows' administrator prompt if it is on), and
//                                           the running Plume Notepad quits: for the uninstaller
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clip;
mod codec;
mod editor;
mod i18n;
#[rustfmt::skip]
mod i18n_more;
mod layout;
mod lines;
mod model;
mod pads;
mod print;
mod protect;
mod registry;
mod search;
mod spell;
mod store;
mod sys;
#[cfg(feature = "test-hook")]
mod test_hook;
mod text;
mod ui;
mod wait;

use model::Shared;
use plume_ui::{Gfx, window};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use windows::{
    Win32::{
        Foundation::{LRESULT, POINT},
        Graphics::Gdi::ScreenToClient,
        System::Ole::OleInitialize,
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

/// Marks the main window: a second launch finds it.
const MARK: &str = "PlumeNotepadWindow";

/// Quits: everything is written, the pads and the window close.
pub fn quit(sh: &Rc<RefCell<Shared>>) {
    let main = {
        let mut s = sh.borrow_mut();
        s.quitting = true;
        s.main
    };
    if let Some(m) = main {
        sys::tray_remove(m.hwnd);
        m.close();
    }
}

/// The administrator's step for Windows Notepad's replacement. On: this program copied into the protected folder
/// (`protect::install`, refreshed when it is older), then Windows starts that copy; nothing is written when the copy
/// cannot be made. Off: Plume Notepad's values removed, then the copy and its folder.
pub fn set_default_here(on: bool) -> bool {
    let root = model::machine_root();
    let cmd = if on {
        match protect::install(std::path::Path::new(&model::exe())) {
            Ok(p) => registry::debugger_cmd(&p.display().to_string()),
            Err(e) => {
                eprintln!("not changed: {e}");
                return false;
            }
        }
    } else {
        String::new()
    };
    let ok = registry::apply(&root, &registry::ifeo_plan(on, &registry::read_ifeo(&root), &cmd)).is_ok();
    if ok && !on {
        protect::uninstall();
    }
    ok
}

/// Windows Notepad's replacement, from the settings switch: done here when this is the protected copy already
/// running as administrator, else by a copy of itself started through Windows' administrator prompt (a click
/// always comes first).
#[cfg(not(feature = "test-hook"))]
pub fn set_default_elevated(on: bool) -> Option<bool> {
    let me = model::exe();
    if protect::privileged() && protect::protected_exe().is_some_and(|p| protect::same_path(&p, std::path::Path::new(&me))) {
        return Some(set_default_here(on));
    }
    sys::run_elevated(if on { "--set-default on" } else { "--set-default off" })
}

/// `--unregister`: the uninstaller's call.
fn unregister() {
    let exe = model::exe();
    let user = model::user_root();
    registry::set_run(&user, false, &exe);
    let _ = registry::apply(&user, &registry::assoc_plan(false, &exe));
    sys::assoc_changed();
    let machine = model::machine_root();
    let now = registry::read_ifeo(&machine);
    let plan = registry::ifeo_plan(false, &now, "");
    if plan.is_empty() || registry::apply(&machine, &plan).is_ok() {
        // (the protected copy needs an administrator: without one, nothing changes)
        protect::uninstall();
    } else {
        #[cfg(not(feature = "test-hook"))]
        let _ = sys::run_elevated("--set-default off");
    }
    if let Some(w) = window::find(MARK) {
        w.send_text("quit");
        for _ in 0..50 {
            if window::find(MARK).is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
}

/// `/p` and `/pt`: the files printed without a window, as Windows Notepad does. The exit code: 0 printed, 1 not
/// (what went wrong is said in a message box; a test build writes it on the error output instead).
fn print_files(files: &[String], to: &print::To) -> i32 {
    unsafe {
        let _ = OleInitialize(None);
    }
    let set = store::Settings::load(&store::dir());
    i18n::set(&set.lang);
    let family = Gfx::new().map_or_else(|_| "Consolas".to_string(), |g| model::print_font(&g, &set));
    let mut code = 0;
    for f in files {
        match print::print_file(std::path::Path::new(f), to, &family) {
            Ok(n) => eprintln!("printed {n} pages of {f}"),
            Err(p) => {
                code = 1;
                eprintln!("not printed: {f}: {p:?}");
                if p != print::Problem::Cancelled && cfg!(not(feature = "test-hook")) {
                    let text = windows::core::HSTRING::from(print::message(&p));
                    unsafe {
                        MessageBoxW(None, &text, w!("Plume Notepad"), MB_OK | MB_ICONWARNING);
                    }
                }
            }
        }
    }
    code
}

/// What the command line asks for.
#[derive(Debug, Default, PartialEq)]
struct Args {
    files: Vec<String>,
    background: bool,
    pad: bool,
    /// Started by Windows in place of notepad.exe (`--ifeo`, the first argument).
    ifeo: bool,
    /// `/p` or `/pt` (Windows Notepad's switches, "Print" in Explorer): the file printed, no window.
    print: Option<print::To>,
}

fn parse_args(raw: &str, args: &[String]) -> Args {
    let mut a = Args::default();
    // only as the first argument, where Windows puts it (a file named "x--ifeo.txt" is a file)
    let rest = raw.trim_start();
    if args.first().is_some_and(|s| s.eq_ignore_ascii_case("--ifeo")) && rest.get(..6).is_some_and(|w| w.eq_ignore_ascii_case("--ifeo")) {
        let (file, print) = registry::ifeo_args(&rest[6..]);
        a.files.extend(file);
        a.print = print;
        a.ifeo = true;
        return a;
    }
    // Windows Notepad's print switches given to Plume Notepad itself ("Print" on a file it is the default app of)
    if args.first().is_some_and(|s| s.eq_ignore_ascii_case("/p") || s.eq_ignore_ascii_case("/pt")) {
        let (file, print) = registry::notepad_args(raw);
        a.files.extend(file);
        a.print = print;
        return a;
    }
    for s in args {
        match s.to_ascii_lowercase().as_str() {
            "--background" => a.background = true,
            "--pad" | "--new-pad" => a.pad = true,
            s if s.starts_with("--") => {}
            _ => a.files.push(s.clone()),
        }
    }
    a
}

fn main() {
    // (`args` would end the program on a file name that is not valid text)
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    // --register-defaults / --unregister-defaults: Windows default app (run by Plume Suite and the installer)
    if let Some(code) = plume_defaults::switch(&plume_defaults::NOTEPAD, &args) {
        std::process::exit(code);
    }
    match args.first().map(|a| a.to_ascii_lowercase()).as_deref() {
        Some("--set-default") => {
            let on = args.get(1).is_some_and(|a| a.eq_ignore_ascii_case("on"));
            std::process::exit(if set_default_here(on) { 0 } else { 1 });
        }
        Some("--unregister") => {
            unregister();
            std::process::exit(0);
        }
        _ => {}
    }
    let a = parse_args(&sys::raw_args(), &args);
    // started by one that waits until the file is closed (`wait`)
    let waited = wait::asked().filter(|_| a.ifeo);
    // the protected copy started by Windows, in an ordinary process: the person's own Plume Notepad does the work. With a
    // file to edit, another process does it in every case: this one is the one the caller waits for
    if a.ifeo && waited.is_none() {
        let me = std::path::PathBuf::from(model::exe());
        let own = protect::handoff_target(protect::privileged(), protect::user_exe().as_deref(), &me);
        let next = own.or_else(|| (!a.files.is_empty() && a.print.is_none()).then_some(me));
        if let Some(code) = next.and_then(|p| wait::start(&p, &sys::raw_args(), !a.files.is_empty())) {
            std::process::exit(code);
        }
    }
    // the paths as this launch sees them (the running Plume Notepad has another current folder)
    let files: Vec<String> = a.files.iter().map(|f| std::path::absolute(f).map(|p| p.display().to_string()).unwrap_or_else(|_| f.clone())).collect();
    if let Some(to) = &a.print
        && !files.is_empty()
    {
        std::process::exit(print_files(&files, to));
    }
    let testing = std::env::var_os("PLUME_NOTEPAD_TEST_PORT").is_some();
    // the running Plume Notepad would not take the message (it runs as administrator: Windows drops messages
    // sent up to it), or has fewer rights than this one: this launch opens its own window. Its tabs are its own too
    // (`store::hold`), so the two never write over each other
    let hand_over = |w: window::Window| {
        // ("Run as administrator" while an ordinary one runs: the files asked for go to a window that may write them)
        if testing || !(a.pad || a.background || !protect::privileged() || sys::window_elevated(w.hwnd)) {
            return false;
        }
        let msg = if a.pad {
            "pad".to_string()
        } else if a.background {
            String::new()
        } else {
            std::iter::once("open".to_string()).chain(files.iter().cloned()).collect::<Vec<_>>().join("\n")
        };
        let done = msg.is_empty() || w.send_text(&msg);
        if done
            && a.ifeo
            && let Some(f) = files.first()
        {
            wait::until_closed(w, f);
        }
        done
    };
    // the window is looked for again as long as another one has the data folder: several files opened at once start as
    // many Plume Notepads, and the first one takes a moment to show its window
    let main_dir = store::dir();
    let mut asked = None;
    let mut left = 5;
    let held = store::hold(&main_dir, 50, || match window::find(MARK) {
        None => store::Other::Wait,
        // (asked once: it did not take the files, or it is quitting)
        Some(w) if asked == Some(w.hwnd) => {
            left -= 1;
            if left > 0 { store::Other::Wait } else { store::Other::Apart }
        }
        Some(w) => {
            asked = Some(w.hwnd);
            if hand_over(w) { store::Other::Done } else { store::Other::Wait }
        }
    });
    let Some(held) = held else { return };
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
    }
    let gfx = Rc::new(Gfx::new().expect("Direct2D"));
    let set = store::Settings::load(&main_dir);
    let came = if held.dir == main_dir { store::adopt(&main_dir) } else { 0 };
    let dir = held.dir.clone();
    i18n::set(&set.lang);
    let theme = model::theme_for(&set);
    let noactivate = std::env::var_os("PLUME_NOTEPAD_NOACTIVATE").is_some();
    let pad_measure = Rc::new(layout::Measure::new(&gfx.dw, gfx.ui_fonts.as_ref(), gfx.ui_font, 15.0));
    let placement = set.placement.map(|(x, y, w, h, maximized)| window::Placement { x, y, w, h, maximized });
    let sh = Rc::new(RefCell::new(Shared {
        dir,
        gfx: gfx.clone(),
        set,
        theme: theme.clone(),
        pads: store::Pads::default(),
        pads_dirty: false,
        pad_wins: HashMap::new(),
        main: None,
        pad_measure,
        quitting: false,
        save_due: None,
        noactivate,
        log: Vec::new(),
    }));
    {
        let mut s = sh.borrow_mut();
        let dir = s.dir.clone();
        s.pads = store::Pads::load(&dir);
    }
    let o = window::Options {
        title: "Plume Notepad".into(),
        size: (980.0, 680.0),
        min: (520.0, 360.0),
        dark: theme.dark,
        background: theme.bg,
        activate: !a.background && !noactivate,
        placement,
    };
    let s2 = sh.clone();
    let win = window::create(&gfx, o, move |w| Box::new(ui::App::new(w, s2))).expect("window");
    win.mark(MARK);
    sh.borrow_mut().main = Some(win);
    let hwnd = win.hwnd;
    if a.background {
        sys::show(hwnd, false, false);
    }
    sys::accept_files(hwnd);
    if std::env::var("PLUME_NOTEPAD_HOTKEY").as_deref() != Ok("0") && !sys::register_hotkey(hwnd) {
        sh.borrow_mut().note(format!("{} is taken by another app", sys::hotkey_name()));
    }
    if came > 0 {
        win.with(|h, cx| {
            if let Some(app) = ui::with_app(h) {
                app.say(i18n::tr("Texts from another Plume Notepad window are back here"), cx);
            }
        });
    }
    win.with(|h, cx| {
        if let Some(app) = ui::with_app(h) {
            // the list of tabs was lost: a new one names the texts that came back
            if app.session_saved.is_none() {
                app.touch(cx);
            }
            for f in &files {
                app.open_path(std::path::Path::new(f), cx);
                if let Some(name) = &waited {
                    app.wait_for(name, std::path::Path::new(f));
                }
            }
        }
    });
    pads::reopen(&sh);
    if a.pad {
        pads::new_pad(&sh, !noactivate);
    }
    pads::refresh_tray(&sh);

    let s = sh.clone();
    win.set_hook(Some(Rc::new(move |msg, wp, lp| {
        match msg {
            WM_CLOSE => {
                let (quitting, keep) = {
                    let st = s.borrow();
                    (st.quitting, st.keep_alive())
                };
                if !quitting && keep {
                    // the pads go on: the window only hides, its tabs stay as they are
                    win.with(|h, cx| {
                        if let Some(app) = ui::with_app(h) {
                            app.keep_texts(cx);
                            // (closed, for those who wait for a file)
                            app.waits.clear();
                        }
                    });
                    sys::show(hwnd, false, false);
                    pads::refresh_tray(&s);
                    return Some(LRESULT(0));
                }
                // (texts not saved that a full disk would not keep: the person decides)
                if win.with(|h, cx| ui::with_app(h).is_some_and(|a| !a.may_end(cx))).unwrap_or(false) {
                    s.borrow_mut().quitting = false;
                    let noact = s.borrow().noactivate;
                    sys::show(hwnd, true, !noact);
                    pads::refresh_tray(&s);
                    return Some(LRESULT(0));
                }
                None
            }
            sys::WM_TRAY => {
                match lp.0 as u32 & 0xffff {
                    WM_LBUTTONUP => {
                        let noact = s.borrow().noactivate;
                        pads::show_all(&s, !noact);
                    }
                    WM_LBUTTONDBLCLK => sys::show(hwnd, true, true),
                    WM_RBUTTONUP | WM_CONTEXTMENU => {
                        let items = pads::tray_items(&s.borrow());
                        let cmd = sys::popup(hwnd, &items, None, true);
                        pads::tray_command(&s, cmd);
                    }
                    _ => {}
                }
                Some(LRESULT(0))
            }
            sys::WM_HOTKEY if wp.0 as i32 == sys::HOTKEY_ID => {
                let noact = s.borrow().noactivate;
                pads::new_pad(&s, !noact);
                Some(LRESULT(0))
            }
            sys::WM_DROPFILES => {
                let files = sys::dropped(wp);
                win.with(|h, cx| {
                    if let Some(app) = ui::with_app(h) {
                        app.settings = false;
                        for f in &files {
                            app.open_path(std::path::Path::new(f), cx);
                        }
                    }
                });
                Some(LRESULT(0))
            }
            sys::WM_IME_STARTCOMPOSITION | sys::WM_IME_COMPOSITION => {
                let info =
                    win.with(|h, _| ui::with_app(h).and_then(|a| a.tab().ed.caret_rect.map(|r| (r, a.measure.family.clone(), a.measure.size)))).flatten();
                if let Some((r, fam, size)) = info {
                    sys::ime_at(hwnd, r, win.scale(), &fam, size);
                }
                None
            }
            WM_SETCURSOR if (lp.0 & 0xffff) as u32 == HTCLIENT => {
                let mut p = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut p);
                    let _ = ScreenToClient(hwnd, &mut p);
                }
                let sc = win.scale();
                let pt = plume_ui::pt(p.x as f32 / sc, p.y as f32 / sc);
                let ibeam = win.with(|h, _| ui::with_app(h).is_some_and(|a| a.ibeam_at(pt))).unwrap_or(false);
                if ibeam {
                    unsafe {
                        if let Ok(c) = LoadCursorW(None, IDC_IBEAM) {
                            SetCursor(Some(c));
                        }
                    }
                    return Some(LRESULT(1));
                }
                None
            }
            // Windows is shutting down: it is asked to wait only for texts that could not be kept
            WM_QUERYENDSESSION => {
                let kept = win.with(|h, cx| ui::with_app(h).is_none_or(|a| a.may_end(cx))).unwrap_or(true);
                if !kept {
                    sys::block_shutdown(hwnd, Some(i18n::tr("Your unsaved texts couldn't be kept")));
                    sys::show(hwnd, true, false);
                }
                Some(LRESULT(kept as isize))
            }
            WM_ENDSESSION if wp.0 == 0 => {
                sys::block_shutdown(hwnd, None);
                None
            }
            _ => None,
        }
    })));
    #[cfg(feature = "test-hook")]
    test_hook::start(win, sh.clone());
    window::run();
    sys::tray_remove(hwnd);
    // (another one may start now: everything is written)
    drop(held);
    // a print job still being written is not cut off
    print::wait(std::time::Duration::from_secs(120));
    // the graphics objects are not dropped one by one after the loop: quitting at once
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_lines() {
        let a = parse_args(r#""C:\a\plume-notepad.exe" x"#, &["x.txt".into(), "--background".into()]);
        assert_eq!(a, Args { files: vec!["x.txt".into()], background: true, pad: false, ifeo: false, print: None });
        // started by Windows in place of notepad.exe
        let a = parse_args(r#" --ifeo C:\Windows\System32\notepad.exe C:\notes\my list.txt"#, &["--ifeo".into()]);
        assert_eq!(a.files, vec![r"C:\notes\my list.txt".to_string()]);
        let a = parse_args(r#" --IFEO "C:\Windows\notepad.exe""#, &["--IFEO".into()]);
        assert!(a.files.is_empty());
        assert!(parse_args("", &["--pad".into()]).pad);
        // a file whose name holds "--ifeo" is a file, not Windows' redirection
        let a = parse_args(r#" C:\notes\x--ifeo.txt"#, &[r"C:\notes\x--ifeo.txt".into()]);
        assert_eq!((a.files, a.ifeo), (vec![r"C:\notes\x--ifeo.txt".to_string()], false));
        let a = parse_args(r#" "C:\my --ifeo notes\a.txt""#, &[r"C:\my --ifeo notes\a.txt".into()]);
        assert_eq!((a.files, a.ifeo), (vec![r"C:\my --ifeo notes\a.txt".to_string()], false));
    }

    /// Explorer's "Print" on a .txt runs `notepad.exe /p <file>` (and "Print to" `/pt <file> <printer> …`): with the
    /// replacement on, Windows starts Plume Notepad with that command line. It must print, not just open the file.
    #[test]
    fn print_switches_are_not_dropped() {
        let print = parse_args(r#" --ifeo C:\Windows\System32\NOTEPAD.EXE /p C:\notes\my list.txt"#, &["--ifeo".into()]);
        let open = parse_args(r#" --ifeo C:\Windows\System32\NOTEPAD.EXE C:\notes\my list.txt"#, &["--ifeo".into()]);
        assert_ne!(print, open, "/p must print the file, not open it");
        let print_to = parse_args(r#" --ifeo C:\Windows\System32\notepad.exe /pt "C:\notes\my list.txt" "Office Printer" "drv" "port""#, &["--ifeo".into()]);
        assert_ne!(print_to, open, "/pt must print the file, not open it");
        assert_eq!((print.files.as_slice(), print.print), (&[r"C:\notes\my list.txt".to_string()][..], Some(print::To::Default)));
        assert_eq!(print_to.print, Some(print::To::Printer("Office Printer".into())));
        assert_eq!(open.print, None);
        // Plume Notepad's own "Print" verb (it is the default app for text files)
        let own = parse_args(r#" /p "C:\notes\my list.txt""#, &["/p".into(), r"C:\notes\my list.txt".into()]);
        assert_eq!((own.files, own.print), (vec![r"C:\notes\my list.txt".to_string()], Some(print::To::Default)));
        let own = parse_args(r#" /PT "C:\a.txt" "Microsoft Print to PDF" "winspool" "PORTPROMPT:""#, &["/PT".into()]);
        assert_eq!(own.print, Some(print::To::Printer("Microsoft Print to PDF".into())));
    }
}
