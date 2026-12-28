//! Programs that start with Windows: the Run keys of the registry, the Startup folders and the scheduled tasks that
//! run at logon. Turning one off works the way Windows' own settings do: a "StartupApproved" value next to it (the
//! entry itself stays), or the task's Enabled flag.
//!
//! Tests point Plume Task at a test registry key (PLUME_TASK_STARTUP_KEY, under HKEY_CURRENT_USER) and a temporary
//! folder (PLUME_TASK_STARTUP_DIR): then only those are read and changed, and scheduled tasks are left out.

use crate::i18n::tr;
use windows::{
    Win32::{
        Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS, VARIANT_FALSE, VARIANT_TRUE},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Registry::{
                HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, HKEY_USERS, KEY_READ, KEY_SET_VALUE, KEY_WOW64_64KEY, REG_BINARY, REG_VALUE_TYPE,
                RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW, RegEnumValueW, RegGetValueW, RegOpenKeyExW, RegQueryValueExW,
                RegSetValueExW,
            },
            TaskScheduler::{IExecAction, ITaskFolder, ITaskService, TASK_ACTION_EXEC, TASK_TRIGGER_LOGON, TaskScheduler},
            Variant::{VARIANT, VT_I4},
        },
    },
    core::{BSTR, HSTRING, Interface, PCWSTR, PWSTR},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// HKEY_CURRENT_USER Run key.
    RunUser,
    /// HKEY_LOCAL_MACHINE Run key (64-bit view, then the 32-bit one).
    RunMachine,
    RunMachine32,
    FolderUser,
    FolderCommon,
    Task,
}

impl Kind {
    pub fn place(self) -> &'static str {
        tr(match self {
            Kind::RunUser => "Registry, your account",
            Kind::RunMachine | Kind::RunMachine32 => "Registry, all accounts",
            Kind::FolderUser => "Startup folder",
            Kind::FolderCommon => "Startup folder, all accounts",
            Kind::Task => "Scheduled task at sign-in",
        })
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub kind: Kind,
    /// The registry value, the file in the folder, or the task's full path.
    pub id: String,
    pub name: String,
    pub command: String,
    /// The program it starts (for its icon and publisher).
    pub exe: Option<String>,
    pub publisher: String,
    pub enabled: bool,
}

/// Whose entries "your account" are.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Account {
    /// The account Plume Task runs as.
    Own,
    /// The one that asked for administrator rights, when Windows gave those of another account (its password was typed):
    /// its registry is `HKEY_USERS\<sid>`, and its files are in `profile`.
    Other { sid: String, profile: std::path::PathBuf },
    /// That account can't be read: its entries are left out, never replaced by those of the administrator.
    Unknown,
}

/// Where startup entries are read from.
pub struct Source {
    account: Account,
    test_key: Option<String>,
    test_dir: Option<std::path::PathBuf>,
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn open_key(root: HKEY, path: &str, access: windows::Win32::System::Registry::REG_SAM_FLAGS) -> Option<Key> {
    let mut k = HKEY::default();
    let p = w(path);
    (unsafe { RegOpenKeyExW(root, PCWSTR(p.as_ptr()), None, access | KEY_WOW64_64KEY, &mut k) } == ERROR_SUCCESS).then_some(Key(k))
}

/// A text value of the registry.
pub fn reg_string(root: HKEY, path: &str, name: &str) -> Option<String> {
    let (p, n) = (w(path), w(name));
    let mut buf = vec![0u16; 512];
    let mut size = (buf.len() * 2) as u32;
    let st = unsafe { RegGetValueW(root, PCWSTR(p.as_ptr()), PCWSTR(n.as_ptr()), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size)) };
    if st != ERROR_SUCCESS {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..len.min(buf.len())]))
}

/// Every text value of a key: (name, data, its %VARIABLES% replaced by `var`).
fn values(root: HKEY, path: &str, var: &dyn Fn(&str) -> Option<String>) -> Vec<(String, String)> {
    let Some(k) = open_key(root, path, KEY_READ) else { return Vec::new() };
    let mut out = Vec::new();
    let mut i = 0u32;
    let mut room = 8192usize;
    loop {
        let mut name = vec![0u16; 16384];
        let mut nlen = name.len() as u32;
        let mut kind = 0u32;
        let mut data = vec![0u8; room];
        let mut dlen = data.len() as u32;
        let st = unsafe { RegEnumValueW(k.0, i, Some(PWSTR(name.as_mut_ptr())), &mut nlen, None, Some(&mut kind), Some(data.as_mut_ptr()), Some(&mut dlen)) };
        // a value longer than the buffer: the same one again with room for it (a value is at most 1 MB of text here)
        if st == ERROR_MORE_DATA && room < (1 << 20) {
            room = (dlen as usize).max(room * 2).min(1 << 20);
            continue;
        }
        room = 8192;
        if st == ERROR_MORE_DATA {
            i += 1;
            continue;
        }
        if st != ERROR_SUCCESS {
            break;
        }
        i += 1;
        // REG_SZ (1) or REG_EXPAND_SZ (2)
        if kind != 1 && kind != 2 {
            continue;
        }
        let words: Vec<u16> = data[..dlen as usize].chunks(2).map(|c| u16::from_le_bytes([c[0], *c.get(1).unwrap_or(&0)])).collect();
        let text = String::from_utf16_lossy(&words).trim_end_matches('\0').to_string();
        let text = if kind == 2 { expand_with(&text, var) } else { text };
        out.push((String::from_utf16_lossy(&name[..nlen as usize]), text));
    }
    let _ = RRF_RT_REG_EXPAND_SZ;
    out
}

/// "%ProgramFiles%\x" → "C:\Program Files\x".
pub fn expand(s: &str) -> String {
    expand_with(s, &|v| std::env::var(v).ok())
}

fn expand_with(s: &str, value: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('%') {
        let Some(b) = rest[a + 1..].find('%') else { break };
        out.push_str(&rest[..a]);
        let var = &rest[a + 1..a + 1 + b];
        out.push_str(&value(var).unwrap_or_else(|| format!("%{var}%")));
        rest = &rest[a + b + 2..];
    }
    out.push_str(rest);
    out
}

/// Whether the "StartupApproved" value says the entry is on (no value: on). Odd first byte: turned off.
pub fn approved_on(data: Option<&[u8]>) -> bool {
    data.and_then(|d| d.first()).is_none_or(|b| b & 1 == 0)
}

/// The value written to turn an entry on or off (the off value also says when, like Windows writes it).
pub fn approved_value(on: bool, now_filetime: u64) -> [u8; 12] {
    let mut v = [0u8; 12];
    v[0] = if on { 2 } else { 3 };
    if !on {
        v[4..12].copy_from_slice(&now_filetime.to_le_bytes());
    }
    v
}

fn read_binary(root: HKEY, path: &str, name: &str) -> Option<Vec<u8>> {
    let k = open_key(root, path, KEY_READ)?;
    let n = w(name);
    let mut data = vec![0u8; 64];
    let mut len = data.len() as u32;
    let mut kind = REG_VALUE_TYPE::default();
    let st = unsafe { RegQueryValueExW(k.0, PCWSTR(n.as_ptr()), None, Some(&mut kind), Some(data.as_mut_ptr()), Some(&mut len)) };
    (st == ERROR_SUCCESS).then(|| {
        data.truncate(len as usize);
        data
    })
}

/// The program a command starts: `"C:\a b\x.exe" -flag` or `C:\a\x.exe -flag` → the path.
pub fn exe_of(command: &str) -> Option<String> {
    let c = command.trim();
    if let Some(rest) = c.strip_prefix('"') {
        return rest.find('"').map(|e| rest[..e].to_string());
    }
    // ".exe" in any case, found in the text itself: a lower-case copy can be longer or shorter in bytes ("İ")
    if let Some(i) = c.as_bytes().windows(4).position(|w| w.eq_ignore_ascii_case(b".exe")) {
        return Some(c[..i + 4].to_string());
    }
    c.split_whitespace().next().map(str::to_string)
}

/// The account a launch works for: `sid` is what the copy of Plume Task that asked for administrator rights said it runs as
/// (`--user`). It only chooses whose registry and Startup folder are read, among the accounts that are signed in.
fn account(sid: &str) -> Account {
    if !crate::sys::valid_sid(sid) {
        return Account::Unknown;
    }
    match crate::sys::own_sid() {
        Some(own) if own == sid => return Account::Own,
        Some(_) => {}
        None => return Account::Unknown,
    }
    signed_in(sid).map_or(Account::Unknown, |profile| Account::Other { sid: sid.into(), profile })
}

/// The folder of an account whose registry is loaded (None: it is not signed in, or not on this PC).
fn signed_in(sid: &str) -> Option<std::path::PathBuf> {
    let list = format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\{sid}");
    let profile = std::path::PathBuf::from(reg_string(HKEY_LOCAL_MACHINE, &list, "ProfileImagePath")?);
    (profile.is_absolute() && open_key(HKEY_USERS, sid, KEY_READ).is_some()).then_some(profile)
}

impl Account {
    /// (root, key) of a key of this account.
    fn key(&self, key: &str) -> Option<(HKEY, String)> {
        match self {
            Account::Own => Some((HKEY_CURRENT_USER, key.into())),
            Account::Other { sid, .. } => Some((HKEY_USERS, format!(r"{sid}\{key}"))),
            Account::Unknown => None,
        }
    }

    /// A variable as this account has it: those of its folders are not the administrator's.
    fn var(&self, name: &str) -> Option<String> {
        if let Account::Other { profile, .. } = self {
            let folder = match name.to_ascii_uppercase().as_str() {
                "USERPROFILE" => Some(profile.clone()),
                "APPDATA" => Some(profile.join(r"AppData\Roaming")),
                "LOCALAPPDATA" => Some(profile.join(r"AppData\Local")),
                _ => None,
            };
            if let Some(f) = folder {
                return Some(f.to_string_lossy().into());
            }
        }
        std::env::var(name).ok()
    }
}

impl Source {
    /// For a launch with administrator rights asked by the account `sid` (see [`account`]).
    pub fn for_account(sid: &str) -> Source {
        Source { account: account(sid), ..Source::from_env() }
    }

    pub fn from_env() -> Source {
        Source {
            account: Account::Own,
            test_key: std::env::var("PLUME_TASK_STARTUP_KEY").ok().filter(|s| !s.is_empty()),
            test_dir: std::env::var_os("PLUME_TASK_STARTUP_DIR").map(Into::into),
        }
    }

    pub fn is_test(&self) -> bool {
        self.test_key.is_some()
    }

    /// (root, Run key, approved root, approved key) for a registry kind.
    fn run_place(&self, kind: Kind) -> Option<(HKEY, String, HKEY, String)> {
        let user = |run: &str, approved: &str| {
            let ((root, run), (aroot, approved)) = (self.account.key(run)?, self.account.key(approved)?);
            Some((root, run, aroot, approved))
        };
        if let Some(t) = &self.test_key {
            return if kind == Kind::RunUser { user(&format!(r"{t}\Run"), &format!(r"{t}\StartupApproved\Run")) } else { None };
        }
        match kind {
            Kind::RunUser => user(RUN, &format!(r"{APPROVED}\Run")),
            Kind::RunMachine => Some((HKEY_LOCAL_MACHINE, RUN.into(), HKEY_LOCAL_MACHINE, format!(r"{APPROVED}\Run"))),
            Kind::RunMachine32 => Some((HKEY_LOCAL_MACHINE, RUN32.into(), HKEY_LOCAL_MACHINE, format!(r"{APPROVED}\Run32"))),
            _ => None,
        }
    }

    /// (folder, approved root, approved key) for a folder kind.
    fn folder_place(&self, kind: Kind) -> Option<(std::path::PathBuf, HKEY, String)> {
        if let Some(t) = &self.test_key {
            let dir = self.test_dir.clone().filter(|_| kind == Kind::FolderUser)?;
            let (root, key) = self.account.key(&format!(r"{t}\StartupApproved\StartupFolder"))?;
            return Some((dir, root, key));
        }
        let env = |v: &str| std::env::var_os(v).map(std::path::PathBuf::from);
        match kind {
            Kind::FolderUser => {
                let (root, key) = self.account.key(&format!(r"{APPROVED}\StartupFolder"))?;
                let roaming = std::path::PathBuf::from(self.account.var("APPDATA")?);
                Some((roaming.join(r"Microsoft\Windows\Start Menu\Programs\Startup"), root, key))
            }
            Kind::FolderCommon => {
                env("ProgramData").map(|a| (a.join(r"Microsoft\Windows\Start Menu\Programs\StartUp"), HKEY_LOCAL_MACHINE, format!(r"{APPROVED}\StartupFolder")))
            }
            _ => None,
        }
    }

    /// Every startup entry. Slow-ish (the scheduled tasks): call it off the window's thread, COM ready.
    pub fn list(&self) -> Vec<Entry> {
        let mut out = Vec::new();
        for kind in [Kind::RunUser, Kind::RunMachine, Kind::RunMachine32] {
            let Some((root, key, aroot, akey)) = self.run_place(kind) else { continue };
            // (entries of all accounts: the variables are those of the program, as before)
            let var = |v: &str| if kind == Kind::RunUser { self.account.var(v) } else { std::env::var(v).ok() };
            for (name, cmd) in values(root, &key, &var) {
                let exe = exe_of(&cmd);
                let enabled = approved_on(read_binary(aroot, &akey, &name).as_deref());
                out.push(Entry { kind, id: name.clone(), name, command: cmd, exe, publisher: String::new(), enabled });
            }
        }
        for kind in [Kind::FolderUser, Kind::FolderCommon] {
            let Some((dir, aroot, akey)) = self.folder_place(kind) else { continue };
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for f in rd.flatten() {
                let file = f.file_name().to_string_lossy().to_string();
                if file.eq_ignore_ascii_case("desktop.ini") || !f.path().is_file() {
                    continue;
                }
                let name = std::path::Path::new(&file).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or(file.clone());
                let path = f.path().to_string_lossy().to_string();
                let enabled = approved_on(read_binary(aroot, &akey, &file).as_deref());
                out.push(Entry { kind, id: file, name, command: path.clone(), exe: Some(path), publisher: String::new(), enabled });
            }
        }
        if !self.is_test() {
            out.extend(logon_tasks());
        }
        for e in &mut out {
            if let Some(exe) = &e.exe
                && let Some((desc, company)) = crate::sys::file_info(exe)
            {
                if matches!(e.kind, Kind::RunUser | Kind::RunMachine | Kind::RunMachine32) && !desc.is_empty() {
                    e.name = desc;
                }
                e.publisher = company;
            }
        }
        out.sort_by_key(|e| e.name.to_lowercase());
        out
    }

    /// Turns an entry on or off.
    pub fn set_enabled(&self, e: &Entry, on: bool) -> Result<(), Refused> {
        let (aroot, akey) = match e.kind {
            Kind::Task => return set_task(&e.id, on),
            Kind::RunUser | Kind::RunMachine | Kind::RunMachine32 => self.run_place(e.kind).map(|(_, _, r, k)| (r, k)),
            Kind::FolderUser | Kind::FolderCommon => self.folder_place(e.kind).map(|(_, r, k)| (r, k)),
        }
        .ok_or(Refused::NotHere)?;
        let ft = (crate::sys::now_100ns()) as u64;
        let v = approved_value(on, ft);
        let p = w(&akey);
        let mut k = HKEY::default();
        let st = unsafe {
            RegCreateKeyExW(aroot, PCWSTR(p.as_ptr()), None, PCWSTR::null(), Default::default(), KEY_SET_VALUE | KEY_WOW64_64KEY, None, &mut k, None)
        };
        if st != ERROR_SUCCESS {
            return Err(Refused::Rights);
        }
        let k = Key(k);
        let n = w(&e.id);
        let st = unsafe { RegSetValueExW(k.0, PCWSTR(n.as_ptr()), None, REG_BINARY, Some(&v)) };
        if st != ERROR_SUCCESS {
            return Err(Refused::Rights);
        }
        Ok(())
    }
}

/// Why an entry could not be turned on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Windows refused: it needs administrator rights.
    Rights,
    /// Not an entry this page can change.
    NotHere,
}

impl Refused {
    /// A short reason for the person.
    pub fn text(self) -> &'static str {
        tr(match self {
            Refused::Rights => "Windows refused: this one needs administrator rights.",
            Refused::NotHere => "This entry can't be changed here.",
        })
    }
}

fn variant_i4(v: i32) -> VARIANT {
    let mut x = VARIANT::default();
    unsafe {
        let inner = &mut *x.Anonymous.Anonymous;
        inner.vt = VT_I4;
        inner.Anonymous.lVal = v;
    }
    x
}

fn service() -> Option<ITaskService> {
    unsafe {
        let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER).ok()?;
        let e = VARIANT::default();
        s.Connect(&e, &e, &e, &e).ok()?;
        Some(s)
    }
}

/// The scheduled tasks that start a program when someone signs in (Windows' own tasks, under \Microsoft, left out).
fn logon_tasks() -> Vec<Entry> {
    let mut out = Vec::new();
    let Some(s) = service() else { return out };
    let Ok(root) = (unsafe { s.GetFolder(&BSTR::from("\\")) }) else { return out };
    walk(&root, &mut out, 0);
    out
}

fn walk(folder: &ITaskFolder, out: &mut Vec<Entry>, depth: u32) {
    unsafe {
        // 1: hidden tasks too
        if let Ok(tasks) = folder.GetTasks(1) {
            for i in 1..=tasks.Count().unwrap_or(0) {
                let Ok(t) = tasks.get_Item(&variant_i4(i)) else { continue };
                let Ok(def) = t.Definition() else { continue };
                let Ok(triggers) = def.Triggers() else { continue };
                let mut n = 0;
                let _ = triggers.Count(&mut n);
                let logon = (1..=n).any(|j| {
                    triggers.get_Item(j).is_ok_and(|tr| {
                        let mut ty = Default::default();
                        tr.Type(&mut ty).is_ok() && ty == TASK_TRIGGER_LOGON
                    })
                });
                if !logon {
                    continue;
                }
                let mut command = String::new();
                let mut exe = None;
                if let Ok(actions) = def.Actions() {
                    let mut an = 0;
                    let _ = actions.Count(&mut an);
                    if an >= 1
                        && let Ok(a) = actions.get_Item(1)
                    {
                        let mut ty = Default::default();
                        if a.Type(&mut ty).is_ok()
                            && ty == TASK_ACTION_EXEC
                            && let Ok(x) = a.cast::<IExecAction>()
                        {
                            let (mut p, mut args) = (BSTR::new(), BSTR::new());
                            let _ = x.Path(&mut p);
                            let _ = x.Arguments(&mut args);
                            let p = expand(p.to_string().trim_matches('"'));
                            command = format!("\"{p}\" {args}").trim().to_string();
                            exe = Some(p);
                        }
                    }
                }
                let name = t.Name().map(|b| b.to_string()).unwrap_or_default();
                let path = t.Path().map(|b| b.to_string()).unwrap_or_default();
                let enabled = t.Enabled().is_ok_and(|v| v.as_bool());
                out.push(Entry { kind: Kind::Task, id: path, name, command, exe, publisher: String::new(), enabled });
            }
        }
        if depth > 6 {
            return;
        }
        if let Ok(sub) = folder.GetFolders(0) {
            for i in 1..=sub.Count().unwrap_or(0) {
                let Ok(f) = sub.get_Item(&variant_i4(i)) else { continue };
                if f.Path().is_ok_and(|p| p.to_string().eq_ignore_ascii_case(r"\Microsoft")) {
                    continue;
                }
                walk(&f, out, depth + 1);
            }
        }
    }
}

fn set_task(path: &str, on: bool) -> Result<(), Refused> {
    let s = service().ok_or(Refused::Rights)?;
    unsafe {
        let root = s.GetFolder(&BSTR::from("\\")).map_err(|_| Refused::Rights)?;
        let t = root.GetTask(&BSTR::from(path)).map_err(|_| Refused::Rights)?;
        t.SetEnabled(if on { VARIANT_TRUE } else { VARIANT_FALSE }).map_err(|_| Refused::Rights)
    }
}

#[allow(dead_code)]
const _H: Option<HSTRING> = None;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands() {
        assert_eq!(exe_of(r#""C:\Program Files\App\app.exe" --min"#).as_deref(), Some(r"C:\Program Files\App\app.exe"));
        assert_eq!(exe_of(r"C:\Tools\x.EXE /background").as_deref(), Some(r"C:\Tools\x.EXE"));
        assert_eq!(exe_of("rundll32 thing").as_deref(), Some("rundll32"));
        assert!(expand("%NO_SUCH_VAR_PT%\\a").starts_with("%NO_SUCH_VAR_PT%"));
    }

    /// A Run value is written by any program: a letter whose lower case is longer or shorter in bytes ("İ", 2 bytes,
    /// is "i̇", 3 bytes; the Kelvin sign, 3 bytes, is "k", 1 byte) must neither cut the path wrong nor end the app.
    #[test]
    fn commands_with_letters_that_change_size_in_lower_case() {
        assert_eq!(exe_of(r"C:\Users\İsmail\AppData\Local\app.exe").as_deref(), Some(r"C:\Users\İsmail\AppData\Local\app.exe"));
        assert_eq!(exe_of(r"C:\Users\İsmail\app.exe --min").as_deref(), Some(r"C:\Users\İsmail\app.exe"));
        assert_eq!(exe_of("C:\\\u{212a}\\été.EXE -x").as_deref(), Some("C:\\\u{212a}\\été.EXE"));
        assert_eq!(exe_of("C:\\Ⱥ\\x.exe").as_deref(), Some("C:\\Ⱥ\\x.exe"));
    }

    #[test]
    fn approved_bytes() {
        assert!(approved_on(None));
        assert!(approved_on(Some(&[2, 0, 0, 0])));
        assert!(approved_on(Some(&[6, 0])));
        assert!(!approved_on(Some(&[3, 0, 0, 0])));
        assert!(!approved_on(Some(&[7])));
        let off = approved_value(false, 0x0102_0304_0506_0708);
        assert_eq!(off[0], 3);
        assert_eq!(&off[4..], &0x0102_0304_0506_0708u64.to_le_bytes());
        assert_eq!(approved_value(true, 99), [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn test_key_round_trip() {
        // only a test key of this test, removed at the end
        let key = format!(r"Software\PlumeTaskUnitTest{}", std::process::id());
        let p = w(&format!(r"{key}\Run"));
        let mut k = HKEY::default();
        unsafe {
            RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(p.as_ptr()), None, PCWSTR::null(), Default::default(), KEY_SET_VALUE, None, &mut k, None).ok().unwrap();
            let data: Vec<u8> = w(r#""C:\Nowhere\dummy.exe" -x"#).iter().flat_map(|c| c.to_le_bytes()).collect();
            let n = w("Dummy");
            RegSetValueExW(k, PCWSTR(n.as_ptr()), None, windows::Win32::System::Registry::REG_SZ, Some(&data)).ok().unwrap();
            let _ = RegCloseKey(k);
        }
        let own = crate::sys::own_sid().expect("this account");
        // as the person's own registry, then as an administrator of another account reaches it
        for account in [Account::Own, Account::Other { sid: own, profile: std::env::temp_dir() }] {
            let src = Source { account, test_key: Some(key.clone()), test_dir: None };
            let list = src.list();
            assert_eq!(list.len(), 1);
            assert!(list[0].enabled && list[0].exe.as_deref() == Some(r"C:\Nowhere\dummy.exe"));
            src.set_enabled(&list[0], false).unwrap();
            assert!(!src.list()[0].enabled);
            src.set_enabled(&list[0], true).unwrap();
            assert!(src.list()[0].enabled);
        }
        let kp = w(&key);
        unsafe {
            let _ = windows::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(kp.as_ptr()));
        }
    }

    /// Administrator rights given by another account: "your account" stays the one of the person, read through `HKEY_USERS`,
    /// and nothing of the administrator's is ever shown or changed in its place.
    #[test]
    fn the_account_that_asked() {
        let own = crate::sys::own_sid().expect("this account");
        assert_eq!(account(&own), Account::Own);
        for bad in ["", "S-1-5-21-x", r"S-1-5-21-1\Software"] {
            assert_eq!(account(bad), Account::Unknown, "{bad}");
        }
        // (what another account goes through, on the only one that is surely signed in)
        let folder = signed_in(&own).expect("this account is signed in").to_string_lossy().to_lowercase();
        assert_eq!(folder, std::env::var("USERPROFILE").unwrap().to_lowercase());
        assert_eq!(account("S-1-5-21-1-2-3-4294967295"), Account::Unknown, "an account that is not on this PC");

        let source = |account| Source { account, test_key: None, test_dir: None };
        let kinds = [Kind::RunUser, Kind::FolderUser];
        // not readable: left out
        let s = source(Account::Unknown);
        assert!(s.run_place(Kind::RunUser).is_none() && s.folder_place(Kind::FolderUser).is_none());
        assert!(s.run_place(Kind::RunMachine).is_some() && s.folder_place(Kind::FolderCommon).is_some());
        let e = |kind| Entry { kind, id: "x".into(), name: "x".into(), command: String::new(), exe: None, publisher: String::new(), enabled: true };
        assert!(kinds.iter().all(|k| s.set_enabled(&e(*k), false) == Err(Refused::NotHere)));
        // another account: its registry, its folder, its variables (nothing is read here)
        let s = source(Account::Other { sid: "S-1-5-21-1-2-3-1001".into(), profile: r"D:\Users\Ana".into() });
        let (root, run, aroot, approved) = s.run_place(Kind::RunUser).unwrap();
        assert_eq!((root, aroot), (HKEY_USERS, HKEY_USERS));
        assert_eq!((run, approved), (format!(r"S-1-5-21-1-2-3-1001\{RUN}"), format!(r"S-1-5-21-1-2-3-1001\{APPROVED}\Run")));
        let (dir, root, key) = s.folder_place(Kind::FolderUser).unwrap();
        assert_eq!(dir, std::path::Path::new(r"D:\Users\Ana\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup"));
        assert_eq!((root, key), (HKEY_USERS, format!(r"S-1-5-21-1-2-3-1001\{APPROVED}\StartupFolder")));
        assert_eq!(expand_with(r"%LocalAppData%\a.exe %NO_SUCH_VAR_PT%", &|v| s.account.var(v)), r"D:\Users\Ana\AppData\Local\a.exe %NO_SUCH_VAR_PT%");
        assert_eq!(s.run_place(Kind::RunMachine).unwrap().0, HKEY_LOCAL_MACHINE);
        // the same account: as always
        let s = source(Account::Own);
        assert_eq!(s.run_place(Kind::RunUser).unwrap(), (HKEY_CURRENT_USER, RUN.into(), HKEY_CURRENT_USER, format!(r"{APPROVED}\Run")));
    }

    /// T1: a Run value longer than the read buffer neither hides the entries after it nor is left out itself.
    #[test]
    fn a_long_run_value_hides_nothing() {
        // only a test key of this test, removed at the end
        let key = format!(r"Software\PlumeTaskUnitTestLong{}", std::process::id());
        let p = w(&format!(r"{key}\Run"));
        let long = format!(r#""C:\Nowhere\long.exe" {}"#, "x".repeat(20_000));
        let mut k = HKEY::default();
        unsafe {
            RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(p.as_ptr()), None, PCWSTR::null(), Default::default(), KEY_SET_VALUE, None, &mut k, None).ok().unwrap();
            for (name, cmd) in [("First", r#""C:\Nowhere\a.exe""#), ("Long", long.as_str()), ("Last", r#""C:\Nowhere\z.exe""#)] {
                let data: Vec<u8> = w(cmd).iter().flat_map(|c| c.to_le_bytes()).collect();
                let n = w(name);
                RegSetValueExW(k, PCWSTR(n.as_ptr()), None, windows::Win32::System::Registry::REG_SZ, Some(&data)).ok().unwrap();
            }
            let _ = RegCloseKey(k);
        }
        let src = Source { account: Account::Own, test_key: Some(key.clone()), test_dir: None };
        let mut names: Vec<(String, usize)> = src.list().into_iter().map(|e| (e.name, e.command.len())).collect();
        let kp = w(&key);
        unsafe {
            let _ = windows::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(kp.as_ptr()));
        }
        names.sort();
        assert_eq!(names, [("First".to_string(), 18), ("Last".to_string(), 18), ("Long".to_string(), long.len())]);
    }
}
