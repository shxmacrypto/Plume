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

use plume_ui::{
    Gfx,
    launch::{self, Start},
    window,
};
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
    if cfg!(any(test, feature = "test-hook")) {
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

/// `--undo-all`: 0 when everything was put back (or nothing had been changed), 1 when something is still as Plume Boost
/// set it, or may be: the undo list could not be read.
fn undo_all_headless(be: backend::Shared) -> i32 {
    // (the imaginary PC asks nobody)
    let test = be.is_test();
    undo_all(be, &mut || if test { None } else { run_elevated(None, "--undo-all", true) })
}

/// `ask`: runs a copy as administrator that does the same, and gives its code (None: refused). Asked once at most.
fn undo_all(be: backend::Shared, ask: &mut dyn FnMut() -> Option<u32>) -> i32 {
    let dir = settings::data_dir();
    let open = || engine::Engine::new(be.clone(), Some(dir.clone()));
    let mut e = open();
    // changes this list does not tell: it is damaged (now, or found so by an earlier run and nobody was told), locked, or
    // holds something Plume Boost never writes
    let told = settings::Settings::load().told_logs;
    let unknown = e.locked || e.bad_log.is_some() || !e.refused.is_empty() || engine::untold_log(&dir, &told).is_some();
    if e.log.entries.is_empty() {
        if !unknown {
            gpu::Guard::clear();
        }
        return unknown as i32;
    }
    let mut may_ask = !be.is_admin();
    if may_ask && e.undo_needs_admin() {
        may_ask = false;
        match ask() {
            Some(0) => {
                ui::flows::signin_headless(&be);
                return unknown as i32;
            }
            // (it changed the list)
            Some(_) => e = open(),
            None => {}
        }
        // without those rights: what is this account's own still goes back
        if e.log.entries.iter().all(|x| x.before.needs_admin()) {
            ui::flows::signin_headless(&be);
            return 1;
        }
    }
    // a snapshot first, like Undo everything in the window (kept on this PC: no window to answer about Plume Backup)
    let _ = snapshot::take(&be, snapshot::Why::UndoAll, "--undo-all");
    let fails = e.undo_all();
    let mut left = !fails.is_empty();
    // (a card's driver may refuse for want of rights that nothing announced)
    if may_ask && fails.iter().any(|(_, f)| *f == backend::Fail::NeedsAdmin) && ask() == Some(0) {
        left = false;
        e = open();
    }
    // (a card that could not be put back stays watched, and one that a lost list may have told of)
    if !unknown && !e.log.entries.iter().any(|x| x.tweak == "gpu") {
        gpu::Guard::clear();
    }
    // like the window: a profile no longer applied at sign-in is no longer shown as chosen
    ui::flows::signin_headless(&be);
    (left || unknown) as i32
}

fn main() {
    let args: Vec<String> = launch::args();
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
    if std::env::var_os("PLUME_BOOST_TEST_PORT").is_none() && !elevated_start && launch::start(MARK, Some("")) == Start::Given {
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

    use backend::fake::Fake;
    use std::sync::Arc;

    /// An imaginary PC with one change of the account and one of the whole PC, and its undo list on the disk.
    fn changed_pc() -> (Arc<Fake>, backend::fake::State) {
        let fake = Arc::new(Fake::memory(backend::fake::State { admin: true, ..Default::default() }));
        let start = fake.snapshot();
        let mut e = engine::Engine::new(fake.clone(), Some(settings::data_dir()));
        assert!(e.apply(&["gamedvr_off", "hags"]).failed.is_empty());
        assert!(e.undo_needs_admin() && e.log.entries.iter().any(|x| !x.before.needs_admin()));
        fake.poke(|s| s.admin = false);
        (fake, start)
    }

    /// The uninstaller reads the code: 0 only when nothing is left as Plume Boost set it.
    #[test]
    fn undo_all_says_what_it_could_not_undo() {
        let _one = ui::flows::tests::folder();
        let list = settings::data_dir().join("undo.json");
        let never = &mut || panic!("no rights are needed");
        let (fake, start) = changed_pc();
        let be: backend::Shared = fake.clone();
        let entries = || engine::Engine::new(be.clone(), Some(settings::data_dir())).log.entries;

        // the prompt is refused: this account's change goes back all the same, the other stays in the list
        let mut asked = 0;
        assert_eq!(
            undo_all(be.clone(), &mut || {
                asked += 1;
                None
            }),
            1
        );
        assert_eq!(asked, 1);
        let left = entries();
        assert!(!left.is_empty() && left.iter().all(|x| x.before.needs_admin()));
        // refused again: nothing more to do without rights
        assert_eq!(undo_all(be.clone(), &mut || None), 1);
        assert_eq!(entries(), left);
        // the copy started as administrator could not start its work
        assert_eq!(undo_all(be.clone(), &mut || Some(1)), 1);
        // it does its work (and asks for nothing itself)
        let other = be.clone();
        let code = undo_all(be.clone(), &mut || {
            fake.poke(|s| s.admin = true);
            let code = undo_all(other.clone(), &mut || panic!("it has those rights"));
            fake.poke(|s| s.admin = false);
            Some(code as u32)
        });
        assert_eq!((code, entries()), (0, vec![]));
        assert_eq!(fake.snapshot().reg, start.reg);
        assert_eq!(undo_all(be.clone(), never), 0, "nothing is left");

        // a damaged list: not "nothing had been changed", and not at the second run either, until the window said it
        std::fs::write(&list, b"{ damaged").unwrap();
        assert_eq!(undo_all(be.clone(), never), 1);
        assert_eq!(undo_all(be.clone(), never), 1);
        let set = settings::Settings { told_logs: engine::kept_aside(&settings::data_dir()), ..Default::default() };
        set.save();
        assert_eq!(undo_all(be.clone(), never), 0);
        // the file that was told of is deleted, and the next damaged list takes its name
        std::fs::remove_file(settings::data_dir().join("undo.bad.json")).unwrap();
        std::fs::write(&list, b"{ damaged").unwrap();
        assert_eq!(undo_all(be.clone(), never), 1);
        // one that can't even be moved aside
        std::fs::remove_file(&list).ok();
        std::fs::write(&list, b"{ damaged").unwrap();
        let held = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new().read(true).share_mode(1).open(&list).unwrap()
        };
        assert_eq!(undo_all(be.clone(), never), 1);
        drop(held);
        assert!(list.exists());
        // an entry Plume Boost never writes
        std::fs::remove_file(&list).unwrap();
        let mut log = engine::UndoLog::default();
        let before = engine::Before::Reg { hive: backend::Hive::User, path: "Software\\Other".into(), name: "x".into(), old: None, made: None };
        log.entries.push(engine::Entry { tweak: "gamedvr_off".into(), when: 1, before });
        assert!(settings::save_json(&list, &log));
        assert_eq!(undo_all(be, never), 1);
    }

    /// A card's driver refuses for want of rights: they are asked for then, once.
    #[test]
    fn undo_all_asks_for_the_rights_a_card_wants() {
        let _one = ui::flows::tests::folder();
        let card = "nvidia-1-rtx4070";
        let gpus = vec![backend::fake::fake_gpu("nvidia").unwrap()];
        let fake = Arc::new(Fake::memory(backend::fake::State { gpus, ..Default::default() }));
        let be: backend::Shared = fake.clone();
        let stock = be.gpu_get(card).unwrap();
        let mut t = stock.clone();
        t.knobs.insert(gpu::Knob::Power, 150.0);
        engine::Engine::new(be.clone(), Some(settings::data_dir())).set_gpu(card, &t).unwrap();
        fake.poke(|s| s.gpu_refuses = "power".into());
        let mut asked = 0;
        assert_eq!(
            undo_all(be.clone(), &mut || {
                asked += 1;
                None
            }),
            1
        );
        assert_eq!((asked, be.gpu_get(card)), (1, Some(t)));
        let other = be.clone();
        let code = undo_all(be.clone(), &mut || {
            fake.poke(|s| (s.admin, s.gpu_refuses) = (true, String::new()));
            Some(undo_all(other.clone(), &mut || panic!("it has those rights")) as u32)
        });
        assert_eq!((code, be.gpu_get(card)), (0, Some(stock)));
    }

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
