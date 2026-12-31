//! The PC itself, through Windows' own APIs: the registry (advapi32), power plans (powrprof), services (the Service
//! Control Manager) and System Restore (SRSetRestorePointW). Nothing is run through a command line.
//!
//! In a `test-hook` build and in unit tests every write returns an error before touching Windows: only the
//! imaginary PC of `fake.rs` can be changed while Plume Boost is being developed.

use super::{Backend, Fail, Hive, Plan, Raw, Res, Val};
use crate::gpu::{Card, Driver, StressProgress, StressResult, Telemetry, Tuning, Vendor};
use std::sync::{Mutex, OnceLock, atomic::AtomicBool};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree, WIN32_ERROR},
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::{
            Power::{
                ACCESS_SCHEME, GetSystemPowerStatus, PowerDeleteScheme, PowerDuplicateScheme, PowerEnumerate, PowerGetActiveScheme, PowerReadACValueIndex,
                PowerReadDCValueIndex, PowerReadFriendlyName, PowerSetActiveScheme, PowerWriteACValueIndex, PowerWriteDCValueIndex, SYSTEM_POWER_STATUS,
            },
            Registry::{
                HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ,
                REG_VALUE_TYPE, RRF_RT_ANY, RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegGetValueW, RegSetValueExW,
            },
            Restore::{BEGIN_SYSTEM_CHANGE, END_SYSTEM_CHANGE, MODIFY_SETTINGS, RESTOREPOINTINFOW, SRSetRestorePointW, STATEMGRSTATUS},
            Services::{
                ChangeServiceConfigW, CloseServiceHandle, ENUM_SERVICE_TYPE, OpenSCManagerW, OpenServiceW, SC_MANAGER_CONNECT, SERVICE_CHANGE_CONFIG,
                SERVICE_ERROR, SERVICE_NO_CHANGE, SERVICE_START_TYPE,
            },
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
    },
    core::{GUID, HSTRING, PCWSTR, w},
};

pub struct Real {
    admin: bool,
    gpu: Mutex<Option<Gpus>>,
}

impl Real {
    pub fn new() -> Real {
        Real { admin: elevated(), gpu: Mutex::new(None) }
    }
}

/// Plume Boost runs elevated (administrator rights granted through UAC).
pub fn elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut e = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(token, TokenElevation, Some(&mut e as *mut _ as *mut _), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut len).is_ok();
        let _ = CloseHandle(token);
        ok && e.TokenIsElevated != 0
    }
}

/// Windows 11's calls for the power mode (powrprof.dll; Windows 10 has none of them).
struct ModeCalls {
    get_ac: unsafe extern "system" fn(*mut GUID) -> u32,
    get_dc: unsafe extern "system" fn(*mut GUID) -> u32,
    set_ac: unsafe extern "system" fn(*const GUID) -> u32,
    set_dc: unsafe extern "system" fn(*const GUID) -> u32,
}

fn mode_calls() -> Option<&'static ModeCalls> {
    static CALLS: OnceLock<Option<ModeCalls>> = OnceLock::new();
    CALLS
        .get_or_init(|| unsafe {
            use crate::gpu::{sym, system_dll};
            let dll = system_dll("powrprof.dll")?;
            Some(ModeCalls {
                get_ac: sym(dll, "PowerGetUserConfiguredACPowerMode")?,
                get_dc: sym(dll, "PowerGetUserConfiguredDCPowerMode")?,
                set_ac: sym(dll, "PowerSetUserConfiguredACPowerMode")?,
                set_dc: sym(dll, "PowerSetUserConfiguredDCPowerMode")?,
            })
        })
        .as_ref()
}

/// Writes are refused in test builds: developing Plume Boost never changes the PC it runs on.
fn may_write() -> Res {
    if cfg!(feature = "test-hook") || cfg!(test) { Err(Fail::Other("test build: changes to this PC are switched off".into())) } else { Ok(()) }
}

fn win(e: WIN32_ERROR) -> Res {
    match e {
        ERROR_SUCCESS => Ok(()),
        ERROR_ACCESS_DENIED => Err(Fail::NeedsAdmin),
        ERROR_FILE_NOT_FOUND => Err(Fail::Missing),
        e => Err(Fail::Other(format!("Windows error {}", e.0))),
    }
}

fn hres(e: windows::core::Error) -> Fail {
    if e.code() == ERROR_ACCESS_DENIED.to_hresult() { Fail::NeedsAdmin } else { Fail::Other(e.message()) }
}

/// The registry of the account this run works for, when Plume Boost was started as administrator with another
/// account's password (see [`adopt_user`]): `HKEY_USERS\<SID>`, opened once. Not set: HKEY_CURRENT_USER.
static USER_ROOT: OnceLock<usize> = OnceLock::new();

fn root(h: Hive) -> HKEY {
    match h {
        Hive::User => USER_ROOT.get().map_or(HKEY_CURRENT_USER, |k| HKEY(*k as *mut _)),
        Hive::Machine => HKEY_LOCAL_MACHINE,
    }
}

/// This run works for another account than its own (see [`adopt_user`]).
pub fn for_other_user() -> bool {
    USER_ROOT.get().is_some()
}

/// An account's SID in the strict form Windows writes for user accounts: "S-1-5-" then 1 to 15 numbers of 32 bits,
/// nothing else.
pub fn valid_sid(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("S-1-5-").or_else(|| s.strip_prefix("S-1-12-1-")) else { return false };
    let parts: Vec<&str> = rest.split('-').collect();
    (1..=15).contains(&parts.len()) && parts.iter().all(|p| (1..=10).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u32>().is_ok())
}

/// The account this process runs as, "S-1-5-…" (None: not readable).
pub fn own_sid() -> Option<String> {
    use windows::Win32::Security::{GetSidIdentifierAuthority, GetSidSubAuthority, GetSidSubAuthorityCount, IsValidSid, TOKEN_USER, TokenUser};
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let mut buf = vec![0u64; 64];
        let mut len = 0u32;
        let ok = GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr() as *mut _), (buf.len() * 8) as u32, &mut len).is_ok();
        let _ = CloseHandle(token);
        if !ok {
            return None;
        }
        let sid = (*(buf.as_ptr() as *const TOKEN_USER)).User.Sid;
        if !IsValidSid(sid).as_bool() {
            return None;
        }
        let auth = (*GetSidIdentifierAuthority(sid)).Value.iter().fold(0u64, |a, b| a << 8 | *b as u64);
        let n = *GetSidSubAuthorityCount(sid) as u32;
        let subs: Vec<String> = (0..n).map(|i| (*GetSidSubAuthority(sid, i)).to_string()).collect();
        Some(format!("S-1-{auth}-{}", subs.join("-")))
    }
}

/// Where another account keeps Plume Boost's data: its profile folder + AppData\Local\Plume\Boost.
pub fn profile_data_dir(profile: &str) -> std::path::PathBuf {
    std::path::Path::new(profile).join("AppData").join("Local").join("Plume").join("Boost")
}

/// Plume Boost started as administrator for the account `sid` (`--user`, given by the copy that asked for the
/// rights). Ok(None): the same account, nothing to do. Ok(Some(folder)): Windows gave another account's rights (its
/// password was typed in the UAC prompt); from now on this account's registry is `HKEY_USERS\<sid>` and its data
/// folder is the one returned, found from its profile in HKLM's ProfileList. Err: the SID is not well formed, or that
/// account's profile or loaded registry can't be found: nothing may be changed.
pub fn adopt_user(sid: &str) -> Result<Option<std::path::PathBuf>, ()> {
    use windows::Win32::System::Registry::{HKEY_USERS, KEY_ALL_ACCESS, RegOpenKeyExW};
    if !valid_sid(sid) {
        return Err(());
    }
    if own_sid().ok_or(())?.eq_ignore_ascii_case(sid) {
        return Ok(None);
    }
    let profile = match read_value(Hive::Machine, &format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\{sid}"), "ProfileImagePath") {
        Some(Val::Sz(p)) if std::path::Path::new(&p).is_absolute() && std::path::Path::new(&p).is_dir() => p,
        _ => return Err(()),
    };
    let mut key = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_USERS, &HSTRING::from(sid), None, KEY_ALL_ACCESS, &mut key) } != ERROR_SUCCESS {
        return Err(());
    }
    if USER_ROOT.set(key.0 as usize).is_err() {
        unsafe {
            let _ = RegCloseKey(key);
        }
        return Err(());
    }
    Ok(Some(profile_data_dir(&profile)))
}

pub fn parse_guid(s: &str) -> Option<GUID> {
    let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 32 {
        return None;
    }
    u128::from_str_radix(&hex, 16).ok().map(GUID::from_u128)
}

pub fn show_guid(g: &GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1, g.data2, g.data3, g.data4[0], g.data4[1], g.data4[2], g.data4[3], g.data4[4], g.data4[5], g.data4[6], g.data4[7]
    )
}

/// Reads a registry value; usable without administrator rights (also by the live view).
pub fn read_value(hive: Hive, path: &str, name: &str) -> Option<Val> {
    let (ty, buf) = unsafe {
        let (p, n) = (HSTRING::from(path), HSTRING::from(name));
        let mut ty = REG_VALUE_TYPE::default();
        let mut got = None;
        // a REG_EXPAND_SZ comes back expanded, which can be longer than the size first given: asked again then
        for _ in 0..4 {
            let mut size = 0u32;
            if RegGetValueW(root(hive), &p, &n, RRF_RT_ANY, Some(&mut ty), None, Some(&mut size)) != ERROR_SUCCESS {
                return None;
            }
            let mut buf = vec![0u8; size as usize + 2];
            let mut size = buf.len() as u32;
            match RegGetValueW(root(hive), &p, &n, RRF_RT_ANY, Some(&mut ty), Some(buf.as_mut_ptr() as *mut _), Some(&mut size)) {
                ERROR_SUCCESS => {
                    buf.truncate(size as usize);
                    got = Some(buf);
                    break;
                }
                ERROR_MORE_DATA => continue,
                _ => return None,
            }
        }
        (ty, got?)
    };
    match ty {
        REG_DWORD if buf.len() >= 4 => Some(Val::Dword(u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]))),
        REG_SZ | REG_EXPAND_SZ => {
            let w: Vec<u16> = buf.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&c| c != 0).collect();
            Some(Val::Sz(String::from_utf16_lossy(&w)))
        }
        REG_BINARY => Some(Val::Bin(buf)),
        _ => None,
    }
}

/// Reads a registry value exactly as stored: its type and its bytes, a REG_EXPAND_SZ left unexpanded and a string
/// left as it is (RegQueryValueExW changes nothing, where RegGetValueW would add a missing terminator). Ok(None): the
/// value (or its key) doesn't exist; an error: it could not be read, which is not the same as "not there".
pub fn read_raw(hive: Hive, path: &str, name: &str) -> Res<Option<Raw>> {
    use windows::Win32::System::Registry::{KEY_QUERY_VALUE, RegOpenKeyExW, RegQueryValueExW};
    unsafe {
        let mut key = HKEY::default();
        match RegOpenKeyExW(root(hive), &HSTRING::from(path), None, KEY_QUERY_VALUE, &mut key) {
            ERROR_SUCCESS => {}
            ERROR_FILE_NOT_FOUND => return Ok(None),
            e => return win(e).map(|_| None),
        }
        let n = HSTRING::from(name);
        let mut out = Err(Fail::Other("the value kept changing while it was read".into()));
        // the value can grow between asking its size and reading it: asked again then
        for _ in 0..4 {
            let (mut ty, mut size) = (REG_VALUE_TYPE::default(), 0u32);
            let r = RegQueryValueExW(key, &n, None, Some(&mut ty), None, Some(&mut size));
            if r != ERROR_SUCCESS {
                out = if r == ERROR_FILE_NOT_FOUND { Ok(None) } else { win(r).map(|_| None) };
                break;
            }
            let mut data = vec![0u8; size as usize];
            let mut size = data.len() as u32;
            match RegQueryValueExW(key, &n, None, Some(&mut ty), Some(data.as_mut_ptr()), Some(&mut size)) {
                ERROR_SUCCESS => {
                    data.truncate(size as usize);
                    out = Ok(Some(Raw { name: name.into(), ty: ty.0, data }));
                    break;
                }
                ERROR_MORE_DATA => continue,
                ERROR_FILE_NOT_FOUND => {
                    out = Ok(None);
                    break;
                }
                e => {
                    out = win(e).map(|_| None);
                    break;
                }
            }
        }
        let _ = RegCloseKey(key);
        out
    }
}

impl Backend for Real {
    fn is_test(&self) -> bool {
        false
    }
    fn is_admin(&self) -> bool {
        self.admin
    }
    fn has_battery(&self) -> bool {
        let mut s = SYSTEM_POWER_STATUS::default();
        unsafe { GetSystemPowerStatus(&mut s).is_ok() && s.BatteryFlag != 128 && s.BatteryFlag != 255 }
    }

    fn core_classes(&self) -> usize {
        static CLASSES: OnceLock<usize> = OnceLock::new();
        *CLASSES.get_or_init(core_classes)
    }

    fn reg_get(&self, hive: Hive, path: &str, name: &str) -> Option<Val> {
        read_value(hive, path, name)
    }
    fn reg_get_raw(&self, hive: Hive, path: &str, name: &str) -> Res<Option<Raw>> {
        read_raw(hive, path, name)
    }
    fn reg_set(&self, hive: Hive, path: &str, name: &str, v: &Val) -> Res {
        may_write()?;
        let (ty, data): (REG_VALUE_TYPE, Vec<u8>) = match v {
            Val::Dword(d) => (REG_DWORD, d.to_le_bytes().to_vec()),
            Val::Sz(s) => (REG_SZ, s.encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()).collect()),
            Val::Bin(b) => (REG_BINARY, b.clone()),
            Val::Raw { ty, data } => (REG_VALUE_TYPE(*ty), data.clone()),
        };
        unsafe {
            let mut key = HKEY::default();
            win(RegCreateKeyExW(root(hive), &HSTRING::from(path), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut key, None))?;
            let r = RegSetValueExW(key, &HSTRING::from(name), None, ty, Some(&data));
            let _ = RegCloseKey(key);
            win(r)
        }
    }
    fn reg_del(&self, hive: Hive, path: &str, name: &str) -> Res {
        may_write()?;
        match win(unsafe { RegDeleteKeyValueW(root(hive), &HSTRING::from(path), &HSTRING::from(name)) }) {
            Err(Fail::Missing) => Ok(()),
            r => r,
        }
    }
    fn reg_key_exists(&self, hive: Hive, path: &str) -> Res<bool> {
        use windows::Win32::System::Registry::{KEY_QUERY_VALUE, RegOpenKeyExW};
        unsafe {
            let mut key = HKEY::default();
            match RegOpenKeyExW(root(hive), &HSTRING::from(path), None, KEY_QUERY_VALUE, &mut key) {
                ERROR_SUCCESS => {
                    let _ = RegCloseKey(key);
                    Ok(true)
                }
                ERROR_FILE_NOT_FOUND => Ok(false),
                // there but not readable (access denied…): it exists
                _ => Ok(true),
            }
        }
    }
    fn reg_del_key_if_empty(&self, hive: Hive, path: &str) -> Res<bool> {
        use windows::Win32::System::Registry::{KEY_QUERY_VALUE, RegDeleteKeyW, RegOpenKeyExW, RegQueryInfoKeyW};
        may_write()?;
        unsafe {
            let mut key = HKEY::default();
            match RegOpenKeyExW(root(hive), &HSTRING::from(path), None, KEY_QUERY_VALUE, &mut key) {
                ERROR_SUCCESS => {}
                ERROR_FILE_NOT_FOUND => return Ok(true),
                e => return win(e).map(|_| false),
            }
            let (mut subkeys, mut values) = (0u32, 0u32);
            let r = RegQueryInfoKeyW(key, None, None, None, Some(&mut subkeys), None, None, Some(&mut values), None, None, None, None);
            let _ = RegCloseKey(key);
            win(r)?;
            if subkeys > 0 || values > 0 {
                return Ok(false);
            }
            match win(RegDeleteKeyW(root(hive), &HSTRING::from(path))) {
                Ok(()) | Err(Fail::Missing) => Ok(true),
                Err(e) => Err(e),
            }
        }
    }

    fn plans(&self) -> Vec<Plan> {
        let mut out = Vec::new();
        for i in 0..64 {
            let mut g = GUID::zeroed();
            let mut size = std::mem::size_of::<GUID>() as u32;
            if unsafe { PowerEnumerate(None, None, None, ACCESS_SCHEME, i, Some(&mut g as *mut GUID as *mut u8), &mut size) } != ERROR_SUCCESS {
                break;
            }
            let guid = show_guid(&g);
            let name = self.plan_name(&guid).unwrap_or_else(|| guid.clone());
            out.push(Plan { guid, name });
        }
        out
    }
    fn active_plan(&self) -> Option<String> {
        unsafe {
            let mut p: *mut GUID = std::ptr::null_mut();
            if PowerGetActiveScheme(None, &mut p) != ERROR_SUCCESS || p.is_null() {
                return None;
            }
            let s = show_guid(&*p);
            let _ = LocalFree(Some(HLOCAL(p as *mut _)));
            Some(s)
        }
    }
    fn set_active_plan(&self, guid: &str) -> Res {
        may_write()?;
        let g = parse_guid(guid).ok_or(Fail::Missing)?;
        win(unsafe { PowerSetActiveScheme(None, Some(&g)) })
    }
    fn plan_name(&self, guid: &str) -> Option<String> {
        let g = parse_guid(guid)?;
        unsafe {
            let mut size = 0u32;
            if PowerReadFriendlyName(None, Some(&g), None, None, None, &mut size) != ERROR_SUCCESS || size < 2 {
                return None;
            }
            let mut buf = vec![0u8; size as usize];
            if PowerReadFriendlyName(None, Some(&g), None, None, Some(buf.as_mut_ptr()), &mut size) != ERROR_SUCCESS {
                return None;
            }
            let w: Vec<u16> = buf.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&c| c != 0).collect();
            Some(String::from_utf16_lossy(&w))
        }
    }
    fn duplicate_plan(&self, source: &str, to: &str) -> Res {
        may_write()?;
        let src = parse_guid(source).ok_or(Fail::Missing)?;
        // (given a GUID, Windows makes the copy with that one and allocates nothing)
        let mut dest = parse_guid(to).ok_or(Fail::Missing)?;
        let mut p: *mut GUID = &mut dest;
        win(unsafe { PowerDuplicateScheme(None, &src, &mut p) })
    }
    fn delete_plan(&self, guid: &str) -> Res {
        may_write()?;
        let g = parse_guid(guid).ok_or(Fail::Missing)?;
        win(unsafe { PowerDeleteScheme(None, &g) })
    }
    fn power_get(&self, plan: &str, sub: &str, setting: &str, ac: bool) -> Option<u32> {
        let (p, su, se) = (parse_guid(plan)?, parse_guid(sub)?, parse_guid(setting)?);
        let mut v = 0u32;
        let r = unsafe {
            if ac {
                PowerReadACValueIndex(None, Some(&p), Some(&su), Some(&se), &mut v)
            } else {
                WIN32_ERROR(PowerReadDCValueIndex(None, Some(&p), Some(&su), Some(&se), &mut v))
            }
        };
        (r == ERROR_SUCCESS).then_some(v)
    }
    fn power_set(&self, plan: &str, sub: &str, setting: &str, ac: bool, v: u32) -> Res {
        may_write()?;
        let (p, su, se) = (parse_guid(plan).ok_or(Fail::Missing)?, parse_guid(sub).ok_or(Fail::Missing)?, parse_guid(setting).ok_or(Fail::Missing)?);
        unsafe {
            win(if ac {
                PowerWriteACValueIndex(None, &p, Some(&su), Some(&se), v)
            } else {
                WIN32_ERROR(PowerWriteDCValueIndex(None, &p, Some(&su), Some(&se), v))
            })?;
            // a plan's values are read again by Windows when the plan is (re)activated
            if self.active_plan().as_deref() == Some(plan) {
                win(PowerSetActiveScheme(None, Some(&p)))?;
            }
        }
        Ok(())
    }

    fn power_mode(&self, ac: bool) -> Option<&'static str> {
        let mut g = GUID::zeroed();
        let get = if ac { mode_calls()?.get_ac } else { mode_calls()?.get_dc };
        if unsafe { get(&mut g) } != 0 {
            return None;
        }
        super::known_mode(&show_guid(&g))
    }
    fn set_power_mode(&self, ac: bool, mode: &str) -> Res {
        may_write()?;
        let g = super::known_mode(mode).and_then(parse_guid).ok_or(Fail::Missing)?;
        let calls = mode_calls().ok_or(Fail::Missing)?;
        win(WIN32_ERROR(unsafe { if ac { (calls.set_ac)(&g) } else { (calls.set_dc)(&g) } }))
    }

    fn service_start(&self, name: &str) -> Option<u32> {
        match read_value(Hive::Machine, &format!(r"SYSTEM\CurrentControlSet\Services\{name}"), "Start")? {
            Val::Dword(d) => Some(d),
            _ => None,
        }
    }
    fn set_service_start(&self, name: &str, start: u32) -> Res {
        may_write()?;
        unsafe {
            let scm = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT).map_err(hres)?;
            let svc = OpenServiceW(scm, &HSTRING::from(name), SERVICE_CHANGE_CONFIG);
            let r = match svc {
                Ok(h) => {
                    let r = ChangeServiceConfigW(
                        h,
                        ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
                        SERVICE_START_TYPE(start),
                        SERVICE_ERROR(SERVICE_NO_CHANGE),
                        PCWSTR::null(),
                        PCWSTR::null(),
                        None,
                        PCWSTR::null(),
                        PCWSTR::null(),
                        PCWSTR::null(),
                        PCWSTR::null(),
                    )
                    .map_err(hres);
                    let _ = CloseServiceHandle(h);
                    r
                }
                Err(e) => Err(hres(e)),
            };
            let _ = CloseServiceHandle(scm);
            r
        }
    }

    fn restore_point(&self, desc: &str) -> Res<bool> {
        may_write()?;
        // (Windows says yes too when it makes none, having one of the last 24 hours: only its list tells)
        let before = last_restore_point();
        let mut info = RESTOREPOINTINFOW { dwEventType: BEGIN_SYSTEM_CHANGE, dwRestorePtType: MODIFY_SETTINGS, llSequenceNumber: 0, szDescription: [0; 256] };
        for (i, c) in desc.encode_utf16().take(255).enumerate() {
            info.szDescription[i] = c;
        }
        let mut st = STATEMGRSTATUS::default();
        unsafe {
            if !SRSetRestorePointW(&info, &mut st).as_bool() {
                let code = st.nStatus;
                return Err(match code.0 {
                    1058 => Fail::Other(crate::i18n::tr("System Restore is turned off on this PC.").into()),
                    5 => Fail::NeedsAdmin,
                    c => Fail::Other(format!("System Restore error {c}")),
                });
            }
            let end = RESTOREPOINTINFOW {
                dwEventType: END_SYSTEM_CHANGE,
                dwRestorePtType: MODIFY_SETTINGS,
                llSequenceNumber: st.llSequenceNumber,
                szDescription: [0; 256],
            };
            let mut st2 = STATEMGRSTATUS::default();
            let _ = SRSetRestorePointW(&end, &mut st2);
        }
        // (the number Windows gave with its answer counts too: its list may be late)
        let given = u32::try_from(st.llSequenceNumber).ok();
        Ok(is_new_point(before, last_restore_point().map(|n| given.map_or(n, |g| g.max(n)))))
    }

    fn reg_values(&self, hive: Hive, path: &str) -> Option<Vec<Raw>> {
        self.reg_values_impl(hive, path)
    }
    fn reg_set_raw(&self, hive: Hive, path: &str, v: &Raw) -> Res {
        may_write()?;
        unsafe {
            let mut key = HKEY::default();
            win(RegCreateKeyExW(root(hive), &HSTRING::from(path), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut key, None))?;
            let r = RegSetValueExW(key, &HSTRING::from(v.name.as_str()), None, REG_VALUE_TYPE(v.ty), Some(&v.data));
            let _ = RegCloseKey(key);
            win(r)
        }
    }
    fn power_export(&self, plan: &str, file: &std::path::Path) -> Res {
        // reads the plan into a file of Plume Boost's: no change to the PC
        powercfg(&["/export".as_ref(), file.as_os_str(), plan.as_ref()])
    }
    fn power_import(&self, plan: &str, file: &std::path::Path) -> Res {
        may_write()?;
        powercfg(&["/import".as_ref(), file.as_os_str(), plan.as_ref()])
    }
    fn power_attrib(&self, sub: &str, setting: &str) -> Option<u32> {
        let (su, se) = (parse_guid(sub)?, parse_guid(setting)?);
        Some(unsafe { windows::Win32::System::Power::PowerReadSettingAttributes(Some(&su), Some(&se)) })
    }
    fn set_power_attrib(&self, sub: &str, setting: &str, attrib: u32) -> Res {
        may_write()?;
        let (su, se) = (parse_guid(sub).ok_or(Fail::Missing)?, parse_guid(setting).ok_or(Fail::Missing)?);
        win(unsafe { windows::Win32::System::Power::PowerWriteSettingAttributes(Some(&su), Some(&se), attrib) })
    }

    fn gpus(&self) -> Vec<Card> {
        self.with_gpus(|g| g.cards.clone())
    }
    fn gpu_telemetry(&self, card: &str) -> Option<Telemetry> {
        self.with_driver(card, |d| d.telemetry(card))
    }
    fn gpu_get(&self, card: &str) -> Option<Tuning> {
        self.with_driver(card, |d| d.get(card))
    }
    fn gpu_set(&self, card: &str, t: &Tuning) -> Res {
        may_write()?;
        self.with_driver(card, |d| Some(d.set(card, t))).unwrap_or(Err(Fail::Missing))
    }
    fn gpu_reset(&self, card: &str) -> Res {
        may_write()?;
        self.with_driver(card, |d| Some(d.reset(card))).unwrap_or(Err(Fail::Missing))
    }
    fn gpu_waiver(&self, card: &str) -> Res {
        may_write()?;
        self.with_driver(card, |d| Some(d.waiver(card))).unwrap_or(Err(Fail::Missing))
    }
    fn gpu_stress(&self, card: &str, secs: f64, stop: &AtomicBool, progress: StressProgress) -> StressResult {
        let Some(c) = self.gpus().into_iter().find(|c| c.id == card) else {
            return StressResult { failed_to_start: Some("no such card".into()), ..Default::default() };
        };
        crate::gpu::stress::run(c.vendor, &c.name, secs, stop, &|| self.gpu_telemetry(card), progress)
    }

    fn boot_time(&self) -> u64 {
        let up = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } / 1000;
        crate::engine::now().saturating_sub(up)
    }
    fn clean_shutdown_time(&self) -> u64 {
        match read_value(Hive::Machine, r"SYSTEM\CurrentControlSet\Control\Windows", "ShutdownTime") {
            Some(Val::Bin(b)) if b.len() >= 8 => filetime_to_unix(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])),
            _ => 0,
        }
    }
    fn rates(&self) -> crate::slower::Rates {
        static MEMORY: std::sync::OnceLock<Option<(u32, u32)>> = std::sync::OnceLock::new();
        crate::slower::read(*MEMORY.get_or_init(crate::slower::memory))
    }
    fn facts(&self) -> crate::checkup::Facts {
        // "The speed of processor … is being limited by system firmware": Windows writes one for each logical
        // processor, so those of the same minute count once
        let q = "*[System[Provider[@Name='Microsoft-Windows-Kernel-Processor-Power'] and (EventID=37) and TimeCreated[timediff(@SystemTime) <= 604800000]]]";
        let mut times = system_events(q, true, 2000);
        times.sort_unstable();
        times.dedup_by(|b, a| *b < *a + 60);
        crate::checkup::Facts { firmware_limits: Some(times.len() as u32), ..crate::checkup_read::read() }
    }
    fn boot_id(&self) -> u32 {
        // KUSER_SHARED_DATA.BootId (ntddk.h): a page every process can read, at the same address in every Windows 10
        // and 11
        unsafe { std::ptr::read_volatile(0x7FFE_02C4 as *const u32) }
    }
    fn uptime(&self) -> u64 {
        unsafe { windows::Win32::System::SystemInformation::GetTickCount64() / 1000 }
    }
    fn last_alive(&self, before: u64) -> u64 {
        // (newest first)
        let q = format!("*[System[TimeCreated[@SystemTime<'{}']]]", iso_utc(before));
        system_events(&q, true, 1).first().copied().unwrap_or(0)
    }
    fn driver_resets(&self, from: u64, to: u64) -> u32 {
        let q = format!(
            "*[System[Provider[@Name='Display'] and (EventID=4101) and TimeCreated[@SystemTime>='{}' and @SystemTime<='{}']]]",
            iso_utc(from),
            iso_utc(to)
        );
        system_events(&q, false, 100).len() as u32
    }
}

/// Whether a restore point was made, from the highest number of Windows' list before and after. A list that can't be read,
/// or that is empty, says nothing: Windows' own yes is then believed.
fn is_new_point(before: Option<u32>, after: Option<u32>) -> bool {
    match (before, after) {
        (Some(b), Some(a)) => a > b,
        _ => true,
    }
}

/// The highest number of System Restore's list of points (WMI: `SystemRestore` in `root\default`, where Windows' own
/// Checkpoint-Computer looks too). None: no point, or the list can't be read (it takes administrator rights).
fn last_restore_point() -> Option<u32> {
    wmi_highest(r"root\default", "SELECT SequenceNumber FROM SystemRestore", w!("SequenceNumber"))
}

/// The highest number `name` has in the answer to a WMI query. None: nothing found, or the answer can't be read to its
/// end. COM must be ready on this thread.
fn wmi_highest(space: &str, query: &str, name: PCWSTR) -> Option<u32> {
    use windows::{
        Win32::Foundation::S_FALSE,
        Win32::System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoSetProxyBlanket, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE},
            Variant::VARIANT,
            Wmi::{IWbemLocator, WBEM_FLAG_CONNECT_USE_MAX_WAIT, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WbemLocator},
        },
        core::BSTR,
    };
    // RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE
    const WINNT: u32 = 10;
    const NONE: u32 = 0;
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let no = BSTR::new();
        // (a service that does not answer is given up after two minutes, not waited for without end)
        let wmi = locator.ConnectServer(&BSTR::from(space), &no, &no, &no, WBEM_FLAG_CONNECT_USE_MAX_WAIT.0, &no, None).ok()?;
        CoSetProxyBlanket(&wmi, WINNT, NONE, PCWSTR::null(), RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE).ok()?;
        let flags = WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY;
        let list = wmi.ExecQuery(&BSTR::from("WQL"), &BSTR::from(query), flags, None).ok()?;
        let mut last = None;
        loop {
            let (mut one, mut n) = ([None], 0u32);
            // (10 s at most for each; a list that stops before its end is not read)
            let r = list.Next(10_000, &mut one, &mut n);
            let Some(row) = one[0].take().filter(|_| r.is_ok() && n == 1) else { return if r == S_FALSE { last } else { None } };
            let mut v = VARIANT::default();
            row.Get(name, 0, &mut v, None, None).ok()?;
            last = last.max(u32::try_from(&v).ok());
        }
    }
}

/// The kinds of cores of this processor (Windows gives each core an efficiency class; the fastest have the highest).
fn core_classes() -> usize {
    use windows::Win32::System::SystemInformation::{GetLogicalProcessorInformationEx, RelationProcessorCore, SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX};
    let mut len = 0u32;
    unsafe {
        let _ = GetLogicalProcessorInformationEx(RelationProcessorCore, None, &mut len);
        // (8 bytes aligned, as the structure asks)
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        if len == 0 || GetLogicalProcessorInformationEx(RelationProcessorCore, Some(buf.as_mut_ptr() as *mut _), &mut len).is_err() {
            return 1;
        }
        let bytes = std::slice::from_raw_parts(buf.as_ptr() as *const u8, len as usize);
        let mut seen = std::collections::BTreeSet::new();
        let mut at = 0;
        // each record: its relation, its size, then the core (its flags, its efficiency class)
        while at + 10 <= bytes.len() {
            let size = u32::from_le_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]]) as usize;
            if size < 10 || size > size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>().max(4096) {
                break;
            }
            seen.insert(bytes[at + 9]);
            at += size;
        }
        seen.len().max(1)
    }
}

/// When the events of Windows' System log that match were written (seconds since 1970; 0 when Windows doesn't say),
/// `max` at most.
fn system_events(query: &str, newest_first: bool, max: usize) -> Vec<u64> {
    use windows::Win32::System::EventLog::{
        EVT_HANDLE, EVT_VARIANT, EvtClose, EvtCreateRenderContext, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection, EvtRender,
        EvtRenderContextValues, EvtRenderEventValues,
    };
    let mut out = Vec::new();
    unsafe {
        let flags = EvtQueryChannelPath.0 | if newest_first { EvtQueryReverseDirection.0 } else { 0 };
        let Ok(h) = EvtQuery(None, &HSTRING::from("System"), &HSTRING::from(query), flags) else { return out };
        let path = HSTRING::from("Event/System/TimeCreated/@SystemTime");
        let ctx = EvtCreateRenderContext(Some(&[windows::core::PCWSTR(path.as_ptr())]), EvtRenderContextValues.0).ok();
        while out.len() < max {
            let mut evs = [0isize; 1];
            let mut got = 0u32;
            if EvtNext(h, &mut evs, 0, 0, &mut got).is_err() || got == 0 {
                break;
            }
            let e = EVT_HANDLE(evs[0]);
            let mut v = [EVT_VARIANT::default(); 4];
            let (mut used, mut n) = (0u32, 0u32);
            let ok = EvtRender(ctx, e, EvtRenderEventValues.0, size_of_val(&v) as u32, Some(v.as_mut_ptr() as *mut _), &mut used, &mut n).is_ok();
            // (a FILETIME)
            out.push(if ok && n == 1 && v[0].Type == 17 { filetime_to_unix(v[0].Anonymous.FileTimeVal) } else { 0 });
            let _ = EvtClose(e);
        }
        if let Some(c) = ctx {
            let _ = EvtClose(c);
        }
        let _ = EvtClose(h);
    }
    out
}

// ── snapshots, graphics cards and the crash guard's sensors ──────────────────────────────────────────────────────

/// The graphics drivers, loaded the first time a card is asked about, and the cards found.
pub struct Gpus {
    drivers: Vec<Box<dyn Driver>>,
    cards: Vec<Card>,
}

fn load_gpus() -> Gpus {
    let mut drivers: Vec<Box<dyn Driver>> = Vec::new();
    if let Some(d) = crate::gpu::nvidia::Nvidia::load() {
        drivers.push(Box::new(d));
    }
    if let Some(d) = crate::gpu::amd::Amd::load() {
        drivers.push(Box::new(d));
    }
    if let Some(d) = crate::gpu::intel::Intel::load() {
        drivers.push(Box::new(d));
    }
    let mut cards: Vec<Card> = drivers.iter().flat_map(|d| d.cards()).collect();
    // cards Windows sees but no maker's library answered for: shown, with why
    for (name, vendor, integrated) in dxgi_cards() {
        if !cards.iter().any(|c| c.vendor == vendor) {
            cards.push(Card {
                id: format!("{}-x-{}", vendor.name().to_lowercase(), crate::gpu::slug(&name)),
                name,
                vendor,
                integrated,
                caps: Default::default(),
                api: "DXGI".into(),
                why_not: Some(if integrated { "integrated".into() } else { "no-library".into() }),
                needs_waiver: false,
            });
        }
    }
    Gpus { drivers, cards }
}

/// The graphics cards Windows lists (DXGI): name, maker, integrated (little dedicated memory).
fn dxgi_cards() -> Vec<(String, Vendor, bool)> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
    let mut out = Vec::new();
    unsafe {
        let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else { return out };
        for i in 0..8 {
            let Ok(a) = f.EnumAdapters1(i) else { break };
            let Ok(d) = a.GetDesc1() else { continue };
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let vendor = match d.VendorId {
                0x10DE => Vendor::Nvidia,
                0x1002 => Vendor::Amd,
                0x8086 => Vendor::Intel,
                _ => continue,
            };
            let name = String::from_utf16_lossy(&d.Description).trim_end_matches('\0').trim().to_string();
            if !out.iter().any(|(n, _, _)| *n == name) {
                out.push((name, vendor, d.DedicatedVideoMemory < 512 * 1024 * 1024));
            }
        }
    }
    out
}

impl Real {
    fn with_gpus<R>(&self, f: impl FnOnce(&Gpus) -> R) -> R {
        let mut g = self.gpu.lock().unwrap_or_else(|e| e.into_inner());
        let gpus = g.get_or_insert_with(load_gpus);
        f(gpus)
    }

    fn with_driver<R>(&self, card: &str, f: impl FnOnce(&dyn Driver) -> Option<R>) -> Option<R> {
        self.with_gpus(|g| g.drivers.iter().find(|d| d.cards().iter().any(|c| c.id == card)).and_then(|d| f(d.as_ref())))
    }

    fn reg_values_impl(&self, hive: Hive, path: &str) -> Option<Vec<Raw>> {
        use windows::Win32::System::Registry::{KEY_READ, RegEnumValueW, RegOpenKeyExW, RegQueryInfoKeyW};
        unsafe {
            let mut key = HKEY::default();
            if RegOpenKeyExW(root(hive), &HSTRING::from(path), None, KEY_READ, &mut key) != ERROR_SUCCESS {
                return None;
            }
            let (mut count, mut max_name, mut max_data) = (0u32, 0u32, 0u32);
            let _ = RegQueryInfoKeyW(key, None, None, None, None, None, None, Some(&mut count), Some(&mut max_name), Some(&mut max_data), None, None);
            let mut out = Vec::new();
            for i in 0..count {
                let mut name = vec![0u16; max_name as usize + 2];
                let mut name_len = name.len() as u32;
                let mut data = vec![0u8; max_data as usize + 2];
                let mut data_len = data.len() as u32;
                let mut ty = 0u32;
                let r = RegEnumValueW(
                    key,
                    i,
                    Some(windows::core::PWSTR(name.as_mut_ptr())),
                    &mut name_len,
                    None,
                    Some(&mut ty),
                    Some(data.as_mut_ptr()),
                    Some(&mut data_len),
                );
                if r != ERROR_SUCCESS {
                    continue;
                }
                data.truncate(data_len as usize);
                out.push(Raw { name: String::from_utf16_lossy(&name[..name_len as usize]), ty, data });
            }
            let _ = RegCloseKey(key);
            Some(out)
        }
    }
}

fn powercfg(args: &[&std::ffi::OsStr]) -> Res {
    use std::os::windows::process::CommandExt;
    let exe = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("System32").join("powercfg.exe");
    let out = std::process::Command::new(exe).args(args).creation_flags(0x0800_0000).output().map_err(|e| Fail::Other(e.to_string()))?;
    if out.status.success() {
        Ok(())
    } else {
        let msg = String::from_utf8_lossy(&out.stdout).trim().to_string() + String::from_utf8_lossy(&out.stderr).trim();
        let low = msg.to_lowercase();
        if low.contains("access") || low.contains("administrat") { Err(Fail::NeedsAdmin) } else { Err(Fail::Other(msg)) }
    }
}

/// Seconds since 1970 as "2026-11-11T10:00:00.000Z" (the event log's time format).
pub fn iso_utc(t: u64) -> String {
    let days = (t / 86_400) as i64;
    let rem = t % 86_400;
    // civil date from a day count (Howard Hinnant's public-domain algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

pub fn filetime_to_unix(ft: u64) -> u64 {
    (ft / 10_000_000).saturating_sub(11_644_473_600)
}

#[cfg(test)]
mod tests {
    #[test]
    fn account_sids_are_strict() {
        for ok in ["S-1-5-18", "S-1-5-21-1004336348-1177238915-682003330-1001"] {
            assert!(super::valid_sid(ok), "{ok}");
        }
        // a work or school account (Entra ID)
        assert!(super::valid_sid("S-1-12-1-1234567890-1234567890-1234567890-1234567890") && !super::valid_sid("S-1-12-1-"));
        for bad in ["", "S-1-5-", "S-1-1-0", "S-1-5-21-", "S-1-5--1", "S-1-5-21-x", "S-1-5-21-4294967296", "S-1-5-21-1\\..\\x", "s-1-5-21-1", "S-1-5-21-1 "] {
            assert!(!super::valid_sid(bad), "{bad}");
        }
        assert!(!super::valid_sid(&format!("S-1-5{}", "-1".repeat(16))));
        let me = super::own_sid().expect("this account's SID");
        assert!(super::valid_sid(&me), "{me}");
        assert_eq!(super::profile_data_dir(r"C:\Users\someone"), std::path::PathBuf::from(r"C:\Users\someone\AppData\Local\Plume\Boost"));
    }

    /// Read only: Windows 11's power mode, and the kind of the built-in plans. A test build never writes it.
    #[test]
    fn the_power_mode_is_read() {
        use crate::backend::{Fail, Shared, guids, plan_has_modes};
        let r: Shared = std::sync::Arc::new(super::Real::new());
        let (ac, dc) = (r.power_mode(true), r.power_mode(false));
        println!("plugged in {ac:?}, on battery {dc:?}, used by the plan: {}", plan_has_modes(&r, &r.active_plan().unwrap_or_default()));
        assert_eq!(ac.is_some(), dc.is_some());
        assert_eq!(super::mode_calls().is_some(), ac.is_some(), "a Windows that has the calls has one of the three modes");
        assert!(plan_has_modes(&r, guids::BALANCED));
        if r.power_get(guids::HIGH, guids::NO_SUBGROUP, guids::PERSONALITY, true).is_some() {
            assert!(!plan_has_modes(&r, guids::HIGH));
        }
        assert!(matches!(r.set_power_mode(true, guids::MODE_BALANCED), Err(Fail::Other(_))));
        assert_eq!((r.power_mode(true), r.power_mode(false)), (ac, dc));
    }

    /// Read only: what the crash guard looks at, on this PC.
    #[test]
    fn the_guards_sensors() {
        use crate::backend::Backend;
        let r = super::Real::new();
        let now = crate::engine::now();
        assert!(r.uptime() > 0 && r.boot_id() == r.boot_id());
        let alive = r.last_alive(now + 60);
        assert!(alive == 0 || (alive <= now + 60 && alive > now - 30 * 86_400), "{alive}");
        assert_eq!(r.driver_resets(now + 1000, now + 2000), 0);
    }

    /// Read only: Windows' list of restore points is read the way this list of processes is.
    #[test]
    fn a_restore_point_counts_only_when_it_is_new() {
        use super::{is_new_point, last_restore_point, wmi_highest};
        use windows::core::w;
        assert!(is_new_point(Some(7), Some(8)));
        assert!(!is_new_point(Some(7), Some(7)));
        for (before, after) in [(None, None), (None, Some(1)), (Some(7), None)] {
            assert!(is_new_point(before, after), "Windows' own yes counts when its list can't be read, or was empty");
        }
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let id = |s| wmi_highest(r"root\cimv2", s, w!("ProcessId"));
        assert_eq!(id("SELECT ProcessId FROM Win32_Process WHERE ProcessId = 4"), Some(4));
        assert!(id("SELECT ProcessId FROM Win32_Process") >= Some(std::process::id()));
        assert_eq!(id("SELECT ProcessId FROM Win32_Process WHERE ProcessId = 1"), None);
        assert_eq!(id("SELECT ProcessId FROM Plume_Nothing"), None);
        println!("last restore point: {:?}", last_restore_point());
    }

    #[test]
    fn event_log_times() {
        assert_eq!(super::iso_utc(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(super::iso_utc(1_762_855_200), "2025-11-11T10:00:00.000Z");
        assert_eq!(super::filetime_to_unix(116_444_736_000_000_000), 0);
    }
}
