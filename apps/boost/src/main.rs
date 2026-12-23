// Plume Boost — Windows' performance settings in one place: each one explained (what it does, what it gains, what it
// costs, where the evidence comes from), applied only when ticked, and all of them reversible.
//
//   plume-boost.exe              the window (a second launch brings the open one forward)
//   plume-boost.exe --elevated   the same, started again as administrator at the user's request
//   plume-boost.exe --undo-all   puts back everything Plume Boost changed, without a window (for the uninstaller);
//                                asks Windows for administrator rights first when a change needs them
//   plume-boost.exe --apply-gpu-profile   applies the graphics profile chosen for sign-in (the Run value), unless the
//                                crash guard blames the last change for a crash or a driver reset
//   --user <SID>                 added to --elevated and --undo-all by the copy that asks for administrator rights: the
//                                account to work for, when Windows gives the rights of another account
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(feature = "test-hook", recursion_limit = "256")]

mod backend;
mod backup_link;
mod checkup;
mod checkup_read;
mod engine;
mod gpu;
mod i18n;
#[rustfmt::skip]
mod i18n_more;
mod live;
mod regfile;
mod settings;
mod slower;
mod snapshot;
#[cfg(feature = "test-hook")]
mod test_hook;
mod tweaks;
mod ui;

use plume_ui::{Gfx, window};
use std::rc::Rc;
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            Ole::OleInitialize,
            Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

pub const LOGO: &[u8] = include_bytes!("../../../assets/brand/plume-boost-256.png");
const MARK: &str = "PlumeBoostWindow";

/// Dark or not when the app's own setting says "system": Plume Suite's choice (Settings > Appearance), else
/// Plume Web's, else Windows' (`plume_ui::look`).
pub fn system_dark() -> bool {
    plume_ui::look::dark("system")
}

/// Starts Plume Boost again as administrator: Windows shows its UAC prompt and the user decides. Never in a test
/// build. `wait`: waits for it and returns its exit code. None when Windows didn't start it (prompt refused).
pub fn run_elevated(owner: Option<HWND>, args: &str, wait: bool) -> Option<u32> {
    if cfg!(feature = "test-hook") {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let args = elevated_args(args, backend::real::own_sid().as_deref());
    let (file, params) = (HSTRING::from(exe.as_os_str()), HSTRING::from(args));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: if wait { SEE_MASK_NOCLOSEPROCESS } else { 0 },
        hwnd: owner.unwrap_or_default(),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut info).ok()?;
        if !wait {
            return Some(0);
        }
        if info.hProcess.is_invalid() {
            return None;
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        Some(code)
    }
}

/// The arguments of the copy started as administrator: `args`, and the account it works for (this one), so that the
/// rights of another account (its password typed in the UAC prompt) still change this account's settings.
fn elevated_args(args: &str, sid: Option<&str>) -> String {
    match sid {
        Some(sid) => format!("{args} --user {sid}"),
        None => args.to_string(),
    }
}

/// The value of `--user`, when given.
fn user_arg(args: &[String]) -> Option<&str> {
    args.iter().position(|a| a == "--user").map(|i| args.get(i + 1).map_or("", String::as_str))
}

/// `--undo-all`: 0 when everything was put back (or nothing had been changed), 1 otherwise.
fn undo_all_headless(be: backend::Shared) -> i32 {
    let mut e = engine::Engine::new(be.clone(), Some(settings::data_dir()));
    if e.log.entries.is_empty() {
        gpu::Guard::clear();
        return 0;
    }
    if e.undo_needs_admin() && !be.is_admin() && !be.is_test() {
        let code = match run_elevated(None, "--undo-all", true) {
            Some(code) => code as i32,
            None => 1,
        };
        ui::flows::signin_headless(&be);
        return code;
    }
    // a snapshot first, like Undo everything in the window (kept on this PC: no window to answer about Plume Backup)
    let _ = snapshot::take(&be, snapshot::Why::UndoAll, "--undo-all");
    let fails = e.undo_all();
    // (a card that could not be put back stays watched)
    if !e.log.entries.iter().any(|x| x.tweak == "gpu") {
        gpu::Guard::clear();
    }
    // like the window: a profile no longer applied at sign-in is no longer shown as chosen
    ui::flows::signin_headless(&be);
    if fails.is_empty() { 0 } else { 1 }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (be, fake_dir) = backend::choose();
    let headless = args.iter().any(|a| a == "--undo-all" || a == "--apply-gpu-profile");
    // started as administrator for an account: its registry and its data folder (another account's rights were given)
    let other = match (&fake_dir, user_arg(&args)) {
        (None, Some(sid)) => backend::real::adopt_user(sid),
        _ => Ok(None),
    };
    let Ok(other) = other else {
        // that account's settings can't be reached: nothing is changed, and it is not reported as done
        if !headless {
            i18n::set("system");
            let text =
                HSTRING::from(i18n::tr("Plume Boost could not open the settings of the account that asked for administrator rights. Nothing was changed."));
            unsafe {
                use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MessageBoxW};
                MessageBoxW(None, &text, w!("Plume Boost"), MB_OK | MB_ICONWARNING);
            }
        }
        std::process::exit(1);
    };
    settings::init_dir(fake_dir.or(other));
    if args.iter().any(|a| a == "--undo-all") {
        i18n::set(&settings::Settings::load().lang);
        std::process::exit(undo_all_headless(be));
    }
    if args.iter().any(|a| a == "--apply-gpu-profile") {
        i18n::set(&settings::Settings::load().lang);
        std::process::exit(ui::flows::apply_profile_headless(be));
    }
    let elevated_start = args.iter().any(|a| a == "--elevated");
    // already open: it comes forward (not for the copy started as administrator: the other one is closing; one that
    // doesn't answer is left alone, and this one opens)
    if std::env::var_os("PLUME_BOOST_TEST_PORT").is_none()
        && !elevated_start
        && let Some(w) = window::find(MARK)
        && w.send_text("")
    {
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
        title: "Plume Boost".into(),
        size: (1180.0, 780.0),
        min: (980.0, 620.0),
        dark,
        background: if dark { plume_ui::Color::hex(0x1c1c1e) } else { plume_ui::Color::hex(0xf2f2f7) },
        activate: std::env::var_os("PLUME_BOOST_NOACTIVATE").is_none(),
        placement: None,
    };
    let g = gfx.clone();
    let win = window::create(&gfx, o, move |win| Box::new(ui::App::new(win, g, dark, be))).expect("window");
    win.mark(MARK);
    // a new launch has fewer rights than a window restarted as administrator: it may still ask it to come forward (that
    // message does nothing else: what it holds is not read)
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{ChangeWindowMessageFilterEx, MSGFLT_ALLOW, WM_COPYDATA};
        let _ = ChangeWindowMessageFilterEx(win.hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
    }
    #[cfg(feature = "test-hook")]
    test_hook::start(win);
    window::run();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_elevated_copy_is_told_its_account() {
        assert_eq!(elevated_args("--undo-all", Some("S-1-5-21-1-2-3-1001")), "--undo-all --user S-1-5-21-1-2-3-1001");
        assert_eq!(elevated_args("--elevated", None), "--elevated");
        let a: Vec<String> = ["--elevated", "--user", "S-1-5-21-1-2-3-1001"].iter().map(|s| s.to_string()).collect();
        assert_eq!(user_arg(&a), Some("S-1-5-21-1-2-3-1001"));
        // "--user" without a value is still asked for (and then refused as not an account)
        let b: Vec<String> = ["--undo-all", "--user"].iter().map(|s| s.to_string()).collect();
        assert_eq!(user_arg(&b), Some(""));
        assert!(!backend::real::valid_sid(""));
        assert_eq!(user_arg(&["--undo-all".to_string()]), None);
    }
}
