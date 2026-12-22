//! What Plume Notepad writes in the registry, as plans of small operations that can be checked before they are
//! applied, and applied on a test root in tests:
//!
//! - replacing Windows Notepad: a `Debugger` value under Image File Execution Options\notepad.exe (HKLM, needs
//!   the administrator's consent), naming the protected copy (see `protect`). Windows then starts Plume Notepad with the path of notepad.exe and its
//!   arguments after ours. Windows 11 keeps filters in subkeys there (the Store Notepad): the ones for
//!   notepad.exe get the same value.
//! - "Open with" and Default apps: a ProgID and the app's capabilities under HKCU\Software\Classes.
//! - the pads at sign-in: a value in HKCU\...\Run.

use crate::print::To;
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR},
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW,
            RegDeleteKeyValueW, RegDeleteKeyW, RegDeleteTreeW, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, RegQueryInfoKeyW, RegSetValueExW,
        },
    },
    core::{HSTRING, PWSTR},
};

pub const IFEO: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\notepad.exe";
pub const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_VALUE: &str = "Plume Notepad";
pub const PROGID: &str = "PlumeNotepad.txt";
const CLASSES: &str = r"Software\Classes";
const CAPS: &str = r"Software\Plume\Notepad\Capabilities";
const REGISTERED: &str = r"Software\RegisteredApplications";
pub const APP_NAME: &str = "Plume Notepad";
/// The kinds of files Plume Notepad offers to open ("Open with", Default apps).
pub const TYPES: [&str; 10] = [".txt", ".log", ".ini", ".md", ".csv", ".json", ".xml", ".cfg", ".conf", ".nfo"];

/// Where the keys go: a real hive, or a key under HKCU for the tests (`prefix`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Root {
    pub machine: bool,
    pub prefix: String,
}

impl Root {
    #[cfg_attr(feature = "test-hook", allow(dead_code))]
    pub fn machine() -> Root {
        Root { machine: true, prefix: String::new() }
    }
    #[cfg_attr(feature = "test-hook", allow(dead_code))]
    pub fn user() -> Root {
        Root { machine: false, prefix: String::new() }
    }
    /// HKCU\<prefix>: a test root, never the real keys.
    #[cfg_attr(not(any(test, feature = "test-hook")), allow(dead_code))]
    pub fn test(prefix: &str) -> Root {
        Root { machine: false, prefix: prefix.trim_matches('\\').to_string() }
    }
    fn hive(&self) -> HKEY {
        if self.machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER }
    }
    fn path(&self, key: &str) -> String {
        if self.prefix.is_empty() { key.to_string() } else { format!(r"{}\{}", self.prefix, key) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// A string value ("" is the key's default value).
    Set { key: String, name: String, value: String },
    /// A value removed (nothing if it is not there).
    Delete { key: String, name: String },
    /// The key removed if nothing is left in it.
    DropIfEmpty { key: String },
    /// The key removed with everything under it (only keys that are Plume Notepad's own).
    DropTree { key: String },
}

fn set(key: &str, name: &str, value: &str) -> Op {
    Op::Set { key: key.into(), name: name.into(), value: value.into() }
}

// ---- reading ----

pub fn get(root: &Root, key: &str, name: &str) -> Option<String> {
    let (k, n) = (HSTRING::from(root.path(key)), HSTRING::from(name));
    unsafe {
        let mut size = 0u32;
        if RegGetValueW(root.hive(), &k, &n, RRF_RT_REG_SZ, None, None, Some(&mut size)) != ERROR_SUCCESS {
            return None;
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2) + 1];
        let mut size = (buf.len() * 2) as u32;
        if RegGetValueW(root.hive(), &k, &n, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size)) != ERROR_SUCCESS {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

fn open(root: &Root, key: &str) -> Option<HKEY> {
    let mut h = HKEY::default();
    unsafe { (RegOpenKeyExW(root.hive(), &HSTRING::from(root.path(key)), None, KEY_READ, &mut h) == ERROR_SUCCESS).then_some(h) }
}

pub fn exists(root: &Root, key: &str) -> bool {
    open(root, key).map(|h| unsafe { RegCloseKey(h) }).is_some()
}

/// The names of the subkeys of a key.
pub fn subkeys(root: &Root, key: &str) -> Vec<String> {
    let Some(h) = open(root, key) else { return vec![] };
    let mut out = Vec::new();
    unsafe {
        for i in 0.. {
            let mut buf = [0u16; 256];
            let mut len = buf.len() as u32;
            if RegEnumKeyExW(h, i, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None) != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        let _ = RegCloseKey(h);
    }
    out
}

/// (values, subkeys) of a key.
fn counts(root: &Root, key: &str) -> Option<(u32, u32)> {
    let h = open(root, key)?;
    let (mut keys, mut values) = (0u32, 0u32);
    let r = unsafe { RegQueryInfoKeyW(h, None, None, None, Some(&mut keys), None, None, Some(&mut values), None, None, None, None) };
    unsafe {
        let _ = RegCloseKey(h);
    }
    (r == ERROR_SUCCESS).then_some((values, keys))
}

// ---- applying ----

fn check(r: WIN32_ERROR, what: &str) -> Result<(), String> {
    if r == ERROR_SUCCESS || r == ERROR_FILE_NOT_FOUND { Ok(()) } else { Err(format!("{what}: error {}", r.0)) }
}

pub fn apply(root: &Root, ops: &[Op]) -> Result<(), String> {
    for op in ops {
        unsafe {
            match op {
                Op::Set { key, name, value } => {
                    let mut h = HKEY::default();
                    let r = RegCreateKeyExW(root.hive(), &HSTRING::from(root.path(key)), None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut h, None);
                    if r != ERROR_SUCCESS {
                        return Err(format!("{key}: error {}", r.0));
                    }
                    let wide: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
                    let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                    let r = RegSetValueExW(h, &HSTRING::from(name.as_str()), None, REG_SZ, Some(bytes));
                    let _ = RegCloseKey(h);
                    if r != ERROR_SUCCESS {
                        return Err(format!("{key}\\{name}: error {}", r.0));
                    }
                }
                Op::Delete { key, name } => {
                    check(RegDeleteKeyValueW(root.hive(), &HSTRING::from(root.path(key)), &HSTRING::from(name.as_str())), key)?;
                }
                Op::DropIfEmpty { key } => {
                    if counts(root, key) == Some((0, 0)) {
                        check(RegDeleteKeyW(root.hive(), &HSTRING::from(root.path(key))), key)?;
                    }
                }
                Op::DropTree { key } => {
                    if exists(root, key) {
                        check(RegDeleteTreeW(root.hive(), &HSTRING::from(root.path(key))), key)?;
                        check(RegDeleteKeyW(root.hive(), &HSTRING::from(root.path(key))), key)?;
                    }
                }
            }
        }
    }
    Ok(())
}

// ---- replacing Windows Notepad ----

/// The value Windows runs instead of notepad.exe. It adds the path of notepad.exe and its arguments after it:
/// `--ifeo` tells Plume Notepad to skip that path.
pub fn debugger_cmd(exe: &str) -> String {
    format!("\"{}\" --ifeo", own_name(exe).display())
}

/// The program under its own name. After an update, a Plume Notepad that was open still runs from the file the
/// installer set aside (`plume-notepad.old`, `.old3`), which Plume Suite deletes later: the value Windows runs for
/// every account must never point at that file.
fn own_name(exe: &str) -> std::path::PathBuf {
    let p = std::path::Path::new(exe);
    let set_aside = p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        let e = e.to_ascii_lowercase();
        e == "old" || (e.len() == 4 && e.starts_with("old") && e.as_bytes()[3].is_ascii_digit())
    });
    if set_aside { p.with_extension("exe") } else { p.to_path_buf() }
}

pub fn is_ours(v: &str) -> bool {
    v.to_ascii_lowercase().contains("plume-notepad")
}

/// What the notepad.exe key holds now: its Debugger, and its filters (subkey, path filtered, Debugger).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IfeoNow {
    pub exists: bool,
    pub debugger: Option<String>,
    pub filters: Vec<(String, Option<String>, Option<String>)>,
}

pub fn read_ifeo(root: &Root) -> IfeoNow {
    if !exists(root, IFEO) {
        return IfeoNow::default();
    }
    let filters = subkeys(root, IFEO)
        .into_iter()
        .map(|k| {
            let sub = format!(r"{IFEO}\{k}");
            let path = get(root, &sub, "FilterFullPath");
            let dbg = get(root, &sub, "Debugger");
            (k, path, dbg)
        })
        .collect();
    IfeoNow { exists: true, debugger: get(root, IFEO, "Debugger"), filters }
}

/// Is Plume Notepad the one Windows starts for notepad.exe?
#[cfg_attr(not(any(test, feature = "test-hook")), allow(dead_code))]
pub fn ifeo_on(now: &IfeoNow) -> bool {
    now.debugger.as_deref().is_some_and(is_ours)
}

/// The program a Debugger value starts: its first word, without its quotes.
pub fn debugger_exe(v: &str) -> String {
    let v = v.trim_start();
    match v.strip_prefix('"') {
        Some(r) => r.split('"').next().unwrap_or("").to_string(),
        None => v.split_whitespace().next().unwrap_or("").to_string(),
    }
}

/// What Windows starts in place of notepad.exe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replacement {
    Off,
    /// Plume Notepad's protected copy (`protected`).
    On,
    /// A Plume Notepad from another folder (one the person can change: versions 1.9.0 and before wrote that).
    Unprotected,
}

pub fn replacement(now: &IfeoNow, protected: Option<&std::path::Path>) -> Replacement {
    match now.debugger.as_deref().filter(|v| is_ours(v)) {
        None => Replacement::Off,
        Some(v) if protected.is_some_and(|p| crate::protect::same_path(std::path::Path::new(&debugger_exe(v)), p)) => Replacement::On,
        Some(_) => Replacement::Unprotected,
    }
}

/// The operations that turn the redirection on (with Plume Notepad's command) or off. Turning off removes only
/// Plume Notepad's own values, and the key only if Plume Notepad left it empty.
pub fn ifeo_plan(on: bool, now: &IfeoNow, cmd: &str) -> Vec<Op> {
    let mut ops = Vec::new();
    let notepad_filter = |p: &Option<String>| p.as_deref().is_some_and(|p| p.to_ascii_lowercase().ends_with("notepad.exe"));
    if on {
        ops.push(set(IFEO, "Debugger", cmd));
        for (k, path, _) in &now.filters {
            if notepad_filter(path) {
                ops.push(set(&format!(r"{IFEO}\{k}"), "Debugger", cmd));
            }
        }
    } else {
        for (k, _, dbg) in &now.filters {
            if dbg.as_deref().is_some_and(is_ours) {
                ops.push(Op::Delete { key: format!(r"{IFEO}\{k}"), name: "Debugger".into() });
            }
        }
        if now.debugger.as_deref().is_some_and(is_ours) {
            ops.push(Op::Delete { key: IFEO.into(), name: "Debugger".into() });
            ops.push(Op::DropIfEmpty { key: IFEO.into() });
        }
    }
    ops
}

/// The rest of the command line Windows gives when it starts Plume Notepad instead of notepad.exe:
/// `<notepad.exe path> [notepad options] [file]`. Returns the file, if any (it may be unquoted, with spaces).
#[cfg(test)]
pub fn ifeo_file(rest: &str) -> Option<String> {
    ifeo_args(rest).0
}

/// As `ifeo_file`, and the printing Windows Notepad's switches ask for (`/p`, `/pt`).
pub fn ifeo_args(rest: &str) -> (Option<String>, Option<To>) {
    let rest = rest.trim_start();
    // the path of notepad.exe (quoted or not)
    let after = if let Some(r) = rest.strip_prefix('"') {
        r.split_once('"').map_or("", |(_, b)| b)
    } else {
        rest.split_once(char::is_whitespace).map_or("", |(_, b)| b)
    };
    notepad_args(after)
}

/// The next word of a command line, in quotes or not, and what follows it.
fn word(s: &str) -> (Option<String>, &str) {
    let s = s.trim_start();
    let (w, rest) = if let Some(r) = s.strip_prefix('"') { r.split_once('"').unwrap_or((r, "")) } else { s.split_once(char::is_whitespace).unwrap_or((s, "")) };
    ((!w.is_empty()).then(|| w.to_string()), rest)
}

/// Windows Notepad's arguments: `[/A | /W] [/P] [file]`, or `/PT <file> <printer> <driver> <port>` ("Print to").
/// Returns the file (unquoted, it may hold spaces) and the printing asked for: `/p` the default printer, `/pt` the
/// printer named.
pub fn notepad_args(s: &str) -> (Option<String>, Option<To>) {
    let mut s = s.trim();
    let mut print = None;
    loop {
        let lower = s.to_ascii_lowercase();
        let switch = |sw: &str| lower == sw || (lower.starts_with(sw) && lower[sw.len()..].starts_with(char::is_whitespace));
        if switch("/pt") {
            // the file, then the printer (the driver and the port after it are not needed)
            let (file, rest) = word(&s[3..]);
            let (printer, _) = word(rest);
            return (file, Some(printer.map_or(To::Default, To::Printer)));
        }
        if let Some(sw) = ["/a", "/w", "/p", "/.setup"].into_iter().find(|sw| switch(sw)) {
            if sw == "/p" {
                print = Some(To::Default);
            }
            s = s[sw.len()..].trim_start();
        } else {
            break;
        }
    }
    let s = s.trim().trim_matches('"').trim();
    ((!s.is_empty()).then(|| s.to_string()), print)
}

// ---- Open with, Default apps ----

/// The ProgID, "Open with" entries and the capabilities Default apps lists, for `exe`.
pub fn assoc_plan(on: bool, exe: &str) -> Vec<Op> {
    let progid = format!(r"{CLASSES}\{PROGID}");
    let app = format!(r"{CLASSES}\Applications\plume-notepad.exe");
    let open = format!("\"{exe}\" \"%1\"");
    if !on {
        let mut ops = vec![Op::DropTree { key: progid }, Op::DropTree { key: app }, Op::Delete { key: REGISTERED.into(), name: APP_NAME.into() }];
        ops.push(Op::DropTree { key: r"Software\Plume\Notepad".into() });
        ops.push(Op::DropIfEmpty { key: r"Software\Plume".into() });
        for t in TYPES {
            let key = format!(r"{CLASSES}\{t}\OpenWithProgids");
            ops.push(Op::Delete { key: key.clone(), name: PROGID.into() });
            ops.push(Op::DropIfEmpty { key });
            ops.push(Op::DropIfEmpty { key: format!(r"{CLASSES}\{t}") });
        }
        return ops;
    }
    let mut ops = vec![
        set(&progid, "", "Text document"),
        set(&format!(r"{progid}\DefaultIcon"), "", &format!("\"{exe}\",0")),
        set(&format!(r"{progid}\shell\open\command"), "", &open),
        // "Print" and "Print to" in Explorer, with Windows Notepad's switches
        set(&format!(r"{progid}\shell\print\command"), "", &format!("\"{exe}\" /p \"%1\"")),
        set(&format!(r"{progid}\shell\printto\command"), "", &format!("\"{exe}\" /pt \"%1\" \"%2\" \"%3\" \"%4\"")),
        set(&app, "FriendlyAppName", APP_NAME),
        set(&format!(r"{app}\shell\open\command"), "", &open),
        set(CAPS, "ApplicationName", APP_NAME),
        set(CAPS, "ApplicationDescription", "A fast plain-text editor, with sticky pads."),
        set(REGISTERED, APP_NAME, CAPS),
    ];
    for t in TYPES {
        ops.push(set(&format!(r"{CLASSES}\{t}\OpenWithProgids"), PROGID, ""));
        ops.push(set(&format!(r"{app}\SupportedTypes"), t, ""));
        ops.push(set(&format!(r"{CAPS}\FileAssociations"), t, PROGID));
    }
    ops
}

#[cfg_attr(not(any(test, feature = "test-hook")), allow(dead_code))]
pub fn assoc_on(root: &Root) -> bool {
    get(root, REGISTERED, APP_NAME).is_some()
}

// ---- pads at sign-in ----

/// The Run key of the person (in a test's own key for a test).
fn run_key(root: &Root) -> String {
    if root.prefix.is_empty() { RUN.into() } else { format!("{}\\{RUN}", root.prefix) }
}

pub fn set_run(root: &Root, on: bool, exe: &str) -> bool {
    plume_ui::startup::set(&run_key(root), RUN_VALUE, on.then(|| format!("\"{exe}\" --background")).as_deref())
}

/// Does Windows really start it (its own list of startup apps can say no)?
pub fn run_on(root: &Root) -> bool {
    plume_ui::startup::on(&run_key(root), RUN_VALUE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::REG_BINARY;

    /// A fresh test root under HKCU, removed at the end.
    struct TestRoot(Root);
    impl TestRoot {
        fn new(name: &str) -> TestRoot {
            let r = Root::test(&format!(r"Software\PlumeNotepadUnitTest\{name}-{}", std::process::id()));
            let _ = apply(&Root::user(), &[Op::DropTree { key: r.prefix.clone() }]);
            TestRoot(r)
        }
    }
    impl Drop for TestRoot {
        fn drop(&mut self) {
            let _ = apply(&Root::user(), &[Op::DropTree { key: self.0.prefix.clone() }, Op::DropIfEmpty { key: r"Software\PlumeNotepadUnitTest".into() }]);
        }
    }

    const EXE: &str = r"C:\Users\x\AppData\Local\Plume\plume-notepad.exe";

    #[test]
    fn ifeo_on_and_off_on_an_empty_key() {
        let t = TestRoot::new("ifeo1");
        let root = &t.0;
        let now = read_ifeo(root);
        assert!(!now.exists && !ifeo_on(&now));
        let plan = ifeo_plan(true, &now, &debugger_cmd(EXE));
        assert_eq!(plan, vec![set(IFEO, "Debugger", &format!("\"{EXE}\" --ifeo"))]);
        apply(root, &plan).unwrap();
        let now = read_ifeo(root);
        assert!(ifeo_on(&now));
        apply(root, &ifeo_plan(false, &now, "")).unwrap();
        // the key was Plume Notepad's alone: it is gone
        assert!(!exists(root, IFEO));
        assert!(!ifeo_on(&read_ifeo(root)));
    }

    #[test]
    fn ifeo_keeps_what_windows_put_there() {
        let t = TestRoot::new("ifeo2");
        let root = &t.0;
        // like Windows 11: a filter for the Store Notepad, and another value
        apply(
            root,
            &[
                set(IFEO, "UseFilter", "1"),
                set(&format!(r"{IFEO}\0"), "FilterFullPath", r"C:\Windows\System32\notepad.exe"),
                set(&format!(r"{IFEO}\0"), "AppExecutionAliasRedirect", "1"),
                set(&format!(r"{IFEO}\1"), "FilterFullPath", r"C:\Other\tool.exe"),
            ],
        )
        .unwrap();
        let now = read_ifeo(root);
        let plan = ifeo_plan(true, &now, &debugger_cmd(EXE));
        assert_eq!(plan.len(), 2, "{plan:?}");
        apply(root, &plan).unwrap();
        assert!(get(root, &format!(r"{IFEO}\0"), "Debugger").is_some_and(|v| is_ours(&v)));
        assert_eq!(get(root, &format!(r"{IFEO}\1"), "Debugger"), None);
        apply(root, &ifeo_plan(false, &read_ifeo(root), "")).unwrap();
        let now = read_ifeo(root);
        assert!(now.exists && now.debugger.is_none());
        assert_eq!(get(root, IFEO, "UseFilter").as_deref(), Some("1"));
        assert_eq!(get(root, &format!(r"{IFEO}\0"), "AppExecutionAliasRedirect").as_deref(), Some("1"));
        assert_eq!(get(root, &format!(r"{IFEO}\0"), "Debugger"), None);
    }

    /// A Debugger written by 1.9.0 and before names the person's own folder: seen as "not protected", to repair.
    #[test]
    fn an_older_replacement_is_told_apart() {
        let protected = std::path::Path::new(r"C:\Program Files\Plume\Notepad\plume-notepad.exe");
        let now = |d: Option<&str>| IfeoNow { exists: true, debugger: d.map(str::to_string), filters: vec![] };
        assert_eq!(replacement(&now(None), Some(protected)), Replacement::Off);
        assert_eq!(replacement(&now(Some(r#""C:\Tools\other.exe" -z"#)), Some(protected)), Replacement::Off);
        assert_eq!(replacement(&now(Some(&debugger_cmd(EXE))), Some(protected)), Replacement::Unprotected);
        let ours = debugger_cmd(r"C:\PROGRAM FILES\Plume\Notepad\plume-notepad.exe");
        assert_eq!(replacement(&now(Some(&ours)), Some(protected)), Replacement::On);
        // no protected folder known (a test build without one): never "on"
        assert_eq!(replacement(&now(Some(&ours)), None), Replacement::Unprotected);
        assert_eq!(debugger_exe(r#""C:\a b\plume-notepad.exe" --ifeo"#), r"C:\a b\plume-notepad.exe");
        assert_eq!(debugger_exe(r"C:\x\plume-notepad.exe --ifeo"), r"C:\x\plume-notepad.exe");
    }

    #[test]
    fn someone_elses_debugger_is_not_removed() {
        let t = TestRoot::new("ifeo3");
        let root = &t.0;
        apply(root, &[set(IFEO, "Debugger", r#""C:\Tools\other.exe" -z"#)]).unwrap();
        let plan = ifeo_plan(false, &read_ifeo(root), "");
        assert!(plan.is_empty());
    }

    #[test]
    fn the_replacement_never_points_at_the_program_an_update_set_aside() {
        let dir = r"C:\Users\x\AppData\Local\Programs\Plume";
        for running in ["plume-notepad.exe", "plume-notepad.old", "plume-notepad.OLD", "plume-notepad.old3"] {
            assert_eq!(debugger_cmd(&format!(r"{dir}\{running}")), format!(r#""{dir}\plume-notepad.exe" --ifeo"#), "{running}");
        }
        // a test build keeps its own name
        assert_eq!(debugger_cmd(r"C:\t\fast\plume-notepad-test.exe"), r#""C:\t\fast\plume-notepad-test.exe" --ifeo"#);
    }

    #[test]
    fn command_lines_from_windows() {
        assert_eq!(ifeo_file(r#""C:\Windows\System32\notepad.exe" C:\Users\me\my notes.txt"#).as_deref(), Some(r"C:\Users\me\my notes.txt"));
        assert_eq!(ifeo_file(r#"C:\Windows\notepad.exe "D:\a b\c.log""#).as_deref(), Some(r"D:\a b\c.log"));
        assert_eq!(ifeo_file(r#"notepad.exe"#), None);
        assert_eq!(ifeo_file(r#""C:\Windows\System32\notepad.exe""#), None);
        assert_eq!(ifeo_file(r#"notepad /A file.txt"#).as_deref(), Some("file.txt"));
        assert_eq!(ifeo_file(r#"notepad /p "x y.txt""#).as_deref(), Some("x y.txt"));
        assert_eq!(ifeo_file(r#"notepad /pt "x y.txt" printer driver port"#).as_deref(), Some("x y.txt"));
    }

    #[test]
    fn print_switches_from_windows() {
        let file = |f: &str| Some(f.to_string());
        let printer = |p: &str| Some(To::Printer(p.into()));
        // Explorer's "Print" on a .txt: `notepad.exe /p <file>`, the file unquoted
        assert_eq!(ifeo_args(r#"C:\Windows\System32\NOTEPAD.EXE /p C:\Users\me\my notes.txt"#), (file(r"C:\Users\me\my notes.txt"), Some(To::Default)));
        // "Print to": `/pt "<file>" "<printer>" "<driver>" "<port>"`
        let pt = r#""C:\Windows\system32\notepad.exe" /pt "D:\a b\c.log" "Office Printer" "HP Universal" "IP_10.0.0.5""#;
        assert_eq!(ifeo_args(pt), (file(r"D:\a b\c.log"), printer("Office Printer")));
        assert_eq!(ifeo_args(r#"notepad /PT x.txt Printer"#), (file("x.txt"), printer("Printer")));
        // no printer named: the default one
        assert_eq!(ifeo_args(r#"notepad /pt "x.txt""#), (file("x.txt"), Some(To::Default)));
        // the encoding switches before /p, any case
        assert_eq!(ifeo_args(r#"notepad /A /P file.txt"#), (file("file.txt"), Some(To::Default)));
        // a plain file is opened, not printed; "/p" alone has nothing to print
        assert_eq!(ifeo_args(r#"notepad C:\p\file.txt"#), (file(r"C:\p\file.txt"), None));
        assert_eq!(ifeo_args(r#"notepad /p"#), (None, Some(To::Default)));
        // a file whose name starts like a switch is still a file
        assert_eq!(ifeo_args(r#"notepad /photos.txt"#), (file("/photos.txt"), None));
        // Plume Notepad's own "Print" and "Print to" (it is the default app for text files)
        assert_eq!(notepad_args(r#"/p "C:\x y.txt""#), (file(r"C:\x y.txt"), Some(To::Default)));
        let pt = r#"/pt "C:\x y.txt" "Microsoft Print to PDF" "winspool" "PORTPROMPT:""#;
        assert_eq!(notepad_args(pt), (file(r"C:\x y.txt"), printer("Microsoft Print to PDF")));
        let plan = assoc_plan(true, EXE);
        assert!(plan.contains(&set(r"Software\Classes\PlumeNotepad.txt\shell\print\command", "", &format!("\"{EXE}\" /p \"%1\""))), "{plan:?}");
        let printto = format!("\"{EXE}\" /pt \"%1\" \"%2\" \"%3\" \"%4\"");
        assert!(plan.contains(&set(r"Software\Classes\PlumeNotepad.txt\shell\printto\command", "", &printto)), "{plan:?}");
    }

    fn turn_off_in_windows(run: &str) {
        let mut key = HKEY::default();
        unsafe {
            let path = HSTRING::from(format!("{run}Approved"));
            assert!(RegCreateKeyExW(HKEY_CURRENT_USER, &path, None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None) == ERROR_SUCCESS);
            assert!(RegSetValueExW(key, &HSTRING::from(RUN_VALUE), None, REG_BINARY, Some(&[3u8; 12])) == ERROR_SUCCESS);
            let _ = RegCloseKey(key);
        }
    }

    #[test]
    fn run_key_and_associations() {
        let t = TestRoot::new("user");
        let root = &t.0;
        assert!(!run_on(root));
        assert!(set_run(root, true, EXE) && run_on(root));
        assert_eq!(get(root, RUN, RUN_VALUE), Some(format!("\"{EXE}\" --background")));
        // turned off in Windows' own list: the switch says so, and turning it on again works
        turn_off_in_windows(&run_key(root));
        assert!(!run_on(root));
        assert!(set_run(root, true, EXE) && run_on(root));
        assert!(set_run(root, false, EXE) && !run_on(root));
        // something else already in .txt stays
        apply(root, &[set(r"Software\Classes\.txt", "", "txtfile")]).unwrap();
        apply(root, &assoc_plan(true, EXE)).unwrap();
        assert!(assoc_on(root));
        assert_eq!(get(root, r"Software\Classes\PlumeNotepad.txt\shell\open\command", ""), Some(format!("\"{EXE}\" \"%1\"")));
        assert_eq!(get(root, r"Software\Classes\.md\OpenWithProgids", PROGID).as_deref(), Some(""));
        apply(root, &assoc_plan(false, EXE)).unwrap();
        assert!(!assoc_on(root));
        assert!(!exists(root, r"Software\Classes\PlumeNotepad.txt"));
        assert!(!exists(root, r"Software\Classes\.md"));
        assert_eq!(get(root, r"Software\Classes\.txt", "").as_deref(), Some("txtfile"));
    }
}
