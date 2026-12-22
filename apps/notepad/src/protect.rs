//! The copy of Plume Notepad that Windows starts in place of notepad.exe. Windows starts it for every account and
//! for elevated programs too, so it lives in a folder only administrators can change:
//! %ProgramFiles%\Plume\Notepad\plume-notepad.exe, written by the administrator's step that turns the replacement
//! on, and removed when it is turned off.
//!
//! Started that way in an ordinary process, the copy hands over to the person's own Plume Notepad (in their
//! %LOCALAPPDATA%\Programs\Plume), so an update of the app is used at once. Elevated (or as a service account), or
//! when that program is not there (another account), it is the editor itself: an elevated process never starts a
//! program from a folder the person can change.
//!
//! A test build (`test-hook`) can name other folders: PLUME_NOTEPAD_TEST_PROGRAMFILES in place of Program Files,
//! PLUME_NOTEPAD_TEST_USERAPP for the person's program.

use std::path::{Path, PathBuf};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree},
        Security::{
            ACCESS_ALLOWED_ACE, ACE_HEADER, ACL,
            Authorization::{ConvertStringSidToSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT, SetNamedSecurityInfoW},
            DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetTokenInformation, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, TOKEN_ELEVATION,
            TOKEN_QUERY, TokenElevation, TokenUser,
        },
        Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
        UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    },
    core::{HSTRING, PCWSTR},
};

/// The program's name, in the protected folder as in the person's.
pub const EXE: &str = "plume-notepad.exe";

#[cfg_attr(feature = "test-hook", allow(dead_code))]
fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

/// Program Files (a test build: the folder PLUME_NOTEPAD_TEST_PROGRAMFILES names), and whether it is a test one.
fn program_files() -> Option<(PathBuf, bool)> {
    // (a test build never uses the real one)
    #[cfg(feature = "test-hook")]
    return std::env::var_os("PLUME_NOTEPAD_TEST_PROGRAMFILES").filter(|d| !d.is_empty()).map(|d| (PathBuf::from(d), true));
    #[cfg(not(feature = "test-hook"))]
    known_folder(&windows::Win32::UI::Shell::FOLDERID_ProgramFiles).map(|d| (d, false))
}

/// Where the protected copy goes.
pub fn protected_exe() -> Option<PathBuf> {
    program_files().map(|(d, _)| d.join("Plume").join("Notepad").join(EXE))
}

/// The person's own Plume Notepad (where Plume Suite installs it), if it is there.
pub fn user_exe() -> Option<PathBuf> {
    #[cfg(feature = "test-hook")]
    return std::env::var_os("PLUME_NOTEPAD_TEST_USERAPP").map(PathBuf::from).filter(|p| p.is_file());
    #[cfg(not(feature = "test-hook"))]
    known_folder(&windows::Win32::UI::Shell::FOLDERID_LocalAppData).map(|d| d.join("Programs").join("Plume").join(EXE)).filter(|p| p.is_file())
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

/// The program a copy started by Windows with `--ifeo` hands over to: the person's own, in an ordinary process,
/// when it is there and is not this one. None: this copy is the editor itself.
pub fn handoff_target(privileged: bool, user: Option<&Path>, me: &Path) -> Option<PathBuf> {
    if privileged {
        return None;
    }
    user.filter(|u| !same_path(u, me)).map(Path::to_path_buf)
}

// ---- the process ----

fn token() -> Option<HANDLE> {
    let mut h = HANDLE::default();
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut h).ok().map(|_| h) }
}

/// The account of this process, as a SID string ("S-1-5-21-…").
fn user_sid_string() -> Option<String> {
    let h = token()?;
    let mut buf = vec![0u8; 256];
    let mut len = 0u32;
    let ok = unsafe { GetTokenInformation(h, TokenUser, Some(buf.as_mut_ptr() as *mut _), buf.len() as u32, &mut len) }.is_ok();
    let sid = ok.then(|| {
        let tu = buf.as_ptr() as *const windows::Win32::Security::TOKEN_USER;
        unsafe { sid_string((*tu).User.Sid) }
    });
    unsafe {
        let _ = CloseHandle(h);
    }
    sid.flatten()
}

unsafe fn sid_string(sid: PSID) -> Option<String> {
    let mut s = windows::core::PWSTR::null();
    unsafe {
        windows::Win32::Security::Authorization::ConvertSidToStringSidW(sid, &mut s).ok()?;
        let out = s.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(s.0 as _)));
        out
    }
}

/// Elevated, or a service account (SYSTEM, LOCAL SERVICE, NETWORK SERVICE): such a process starts nothing from a
/// folder the person can change.
pub fn privileged() -> bool {
    let elevated = token().is_some_and(|h| {
        let mut e = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = unsafe { GetTokenInformation(h, TokenElevation, Some(&mut e as *mut _ as *mut _), size_of::<TOKEN_ELEVATION>() as u32, &mut len) }.is_ok();
        unsafe {
            let _ = CloseHandle(h);
        }
        // (unknown: counted as elevated, the safe side)
        !ok || e.TokenIsElevated != 0
    });
    elevated || user_sid_string().is_none_or(|s| matches!(s.as_str(), "S-1-5-18" | "S-1-5-19" | "S-1-5-20"))
}

// ---- who may write a folder ----

/// Accounts that are "ordinary users": everyone, signed-in users, the Users group, guests, interactive sessions.
const ORDINARY: [&str; 5] = ["S-1-1-0", "S-1-5-11", "S-1-5-32-545", "S-1-5-32-546", "S-1-5-4"];

/// Rights that let one change a folder or a file: write, add, delete, change its permissions or its owner.
const WRITE_RIGHTS: u32 = 0x2 | 0x4 | 0x40 | 0x1_0000 | 0x4_0000 | 0x8_0000 | 0x1000_0000 | 0x4000_0000;
const INHERIT_ONLY: u8 = 0x08;

struct Sid(PSID);
impl Drop for Sid {
    fn drop(&mut self) {
        unsafe {
            let _ = LocalFree(Some(HLOCAL(self.0.0)));
        }
    }
}

fn sid(s: &str) -> Option<Sid> {
    let mut p = PSID::default();
    unsafe { ConvertStringSidToSidW(&HSTRING::from(s), &mut p).ok().map(|_| Sid(p)) }
}

/// Whether ordinary users (or `person`, the account a non-elevated process of this person runs as) can change an
/// object with this owner and these permissions. A missing list of permissions lets everyone in.
///
/// # Safety
/// `owner` and `dacl` come from one valid security descriptor (or are null).
unsafe fn writable_by_users(owner: PSID, dacl: *const ACL, person: Option<&str>) -> bool {
    let mut who: Vec<Sid> = ORDINARY.iter().filter_map(|s| sid(s)).collect();
    if let Some(p) = person.and_then(sid) {
        who.push(p);
    }
    let is_one = |s: PSID| who.iter().any(|w| unsafe { EqualSid(w.0, s) }.is_ok());
    if dacl.is_null() || (!owner.is_invalid() && is_one(owner)) {
        return true;
    }
    unsafe {
        for i in 0..(*dacl).AceCount as u32 {
            let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
            if GetAce(dacl, i, &mut ace).is_err() || ace.is_null() {
                continue;
            }
            let head = &*(ace as *const ACE_HEADER);
            // only "allowed" entries that apply to the object itself
            if head.AceType != 0 || head.AceFlags & INHERIT_ONLY != 0 {
                continue;
            }
            let a = &*(ace as *const ACCESS_ALLOWED_ACE);
            let s = PSID(&a.SidStart as *const u32 as *mut _);
            if a.Mask & WRITE_RIGHTS != 0 && is_one(s) {
                return true;
            }
        }
    }
    false
}

/// Whether ordinary users, or this person outside an elevated process, can change `path` (a folder or a file).
/// Anything that cannot be read is counted as writable.
pub fn path_writable_by_users(path: &Path) -> bool {
    let person = user_sid_string();
    let mut owner = PSID::default();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    let r = unsafe {
        GetNamedSecurityInfoW(
            &HSTRING::from(path),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            Some(&mut dacl),
            None,
            &mut sd,
        )
    };
    if r != ERROR_SUCCESS {
        return true;
    }
    let w = unsafe { writable_by_users(owner, dacl, person.as_deref()) };
    unsafe {
        let _ = LocalFree(Some(HLOCAL(sd.0)));
    }
    w
}

/// Makes the Administrators group the owner (an elevated process may): the person's own account, owner of what
/// it made, could otherwise change its permissions.
fn own_by_administrators(path: &Path) -> Result<(), String> {
    let admins = sid("S-1-5-32-544").ok_or("no Administrators SID")?;
    let r = unsafe { SetNamedSecurityInfoW(&HSTRING::from(path), SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION, Some(admins.0), None, None, None) };
    if r == ERROR_SUCCESS { Ok(()) } else { Err(format!("{}: owner not set ({})", path.display(), r.0)) }
}

fn is_reparse(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & 0x400 != 0
}

/// A folder of the protected path: made now (permissions inherited from its parent), or checked when it is there
/// (a real folder, no link, not writable by ordinary users). `check`: false for a test folder.
fn safe_dir(d: &Path, check: bool) -> Result<(), String> {
    match std::fs::create_dir(d) {
        Ok(()) => {
            if check {
                own_by_administrators(d)?;
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(format!("{}: {e}", d.display())),
    }
    let m = std::fs::symlink_metadata(d).map_err(|e| format!("{}: {e}", d.display()))?;
    if !m.is_dir() || is_reparse(&m) {
        return Err(format!("{}: not a plain folder", d.display()));
    }
    if check && path_writable_by_users(d) {
        return Err(format!("{}: ordinary users can change it", d.display()));
    }
    Ok(())
}

/// A file name beside `p` nobody uses ("plume-notepad.exe.new-1234-0").
fn beside(p: &Path, what: &str) -> PathBuf {
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    (0..1000).map(|n| p.with_file_name(format!("{name}.{what}-{}-{n}", std::process::id()))).find(|q| !q.exists()).unwrap_or_else(|| p.with_extension(what))
}

/// Deletes a file now, or at the next restart when it is in use (a copy that runs).
fn remove_now_or_later(p: &Path) {
    if std::fs::remove_file(p).is_ok() || !p.exists() {
        return;
    }
    // in use: moved aside (a running program can be renamed), deleted at the next restart
    let aside = beside(p, "old");
    let target = if std::fs::rename(p, &aside).is_ok() { aside } else { p.to_path_buf() };
    unsafe {
        let _ = MoveFileExW(&HSTRING::from(target.as_path()), PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT);
    }
}

/// The administrator's step: `src` (the program that runs it) copied into the protected folder, replacing an
/// older copy. Returns the protected program. Nothing is changed when a folder of the way is not safe.
pub fn install(src: &Path) -> Result<PathBuf, String> {
    let (pf, test) = program_files().ok_or("Program Files not found")?;
    install_in(&pf, src, !test)
}

pub fn install_in(pf: &Path, src: &Path, check: bool) -> Result<PathBuf, String> {
    let plume = pf.join("Plume");
    let dir = plume.join("Notepad");
    let exe = dir.join(EXE);
    if same_path(src, &exe) {
        return Ok(exe);
    }
    let bytes = std::fs::read(src).map_err(|e| format!("{}: {e}", src.display()))?;
    safe_dir(&plume, check)?;
    safe_dir(&dir, check)?;
    if let Ok(m) = std::fs::symlink_metadata(&exe) {
        if !m.is_file() || is_reparse(&m) {
            return Err(format!("{}: not a plain file", exe.display()));
        }
        // already this one: nothing to write
        if std::fs::read(&exe).is_ok_and(|b| b == bytes) {
            if check && path_writable_by_users(&exe) {
                return Err(format!("{}: ordinary users can change it", exe.display()));
            }
            return Ok(exe);
        }
    }
    let tmp = beside(&exe, "new");
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut f| std::io::Write::write_all(&mut f, &bytes).and_then(|_| f.sync_all()))
        .map_err(|e| format!("{}: {e}", tmp.display()))
        .and_then(|_| if check { own_by_administrators(&tmp) } else { Ok(()) })
        .and_then(|_| if check && path_writable_by_users(&tmp) { Err(format!("{}: ordinary users can change it", tmp.display())) } else { Ok(()) });
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if exe.exists() {
        // the older copy may be running: set aside, deleted now or at the next restart
        let old = beside(&exe, "old");
        if let Err(e) = std::fs::rename(&exe, &old) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("{}: {e}", exe.display()));
        }
        remove_now_or_later(&old);
    }
    std::fs::rename(&tmp, &exe).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", exe.display())
    })?;
    Ok(exe)
}

/// Turning the replacement off: the protected copy goes (at the next restart if it runs), then its folders if
/// they are empty.
pub fn uninstall() {
    if let Some((pf, _)) = program_files() {
        uninstall_in(&pf);
    }
}

pub fn uninstall_in(pf: &Path) {
    let plume = pf.join("Plume");
    let dir = plume.join("Notepad");
    let Ok(m) = std::fs::symlink_metadata(&dir) else { return };
    if !m.is_dir() || is_reparse(&m) {
        return;
    }
    let mut later = false;
    if let Ok(list) = std::fs::read_dir(&dir) {
        for e in list.flatten() {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            // only Plume Notepad's own files: the program and its set-aside copies
            if name == EXE || name.starts_with(&format!("{EXE}.new-")) || name.starts_with(&format!("{EXE}.old-")) {
                remove_now_or_later(&e.path());
                later |= e.path().exists()
                    || std::fs::read_dir(&dir).is_ok_and(|mut l| l.any(|f| f.is_ok_and(|f| f.file_name().to_string_lossy().contains(".old-"))));
            }
        }
    }
    if std::fs::remove_dir(&dir).is_err() && later {
        // emptied at the next restart: the folder goes then too
        unsafe {
            let _ = MoveFileExW(&HSTRING::from(dir.as_path()), PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT);
        }
    }
    let _ = std::fs::remove_dir(&plume);
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
    use windows::Win32::Security::{GetSecurityDescriptorDacl, GetSecurityDescriptorOwner};

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-notepad-protect-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// What `writable_by_users` says of a security descriptor written in SDDL.
    fn sddl_writable(sddl: &str, person: Option<&str>) -> bool {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(&HSTRING::from(sddl), 1, &mut sd, None).unwrap();
            let (mut present, mut defaulted) = (windows::core::BOOL(0), windows::core::BOOL(0));
            let mut dacl: *mut ACL = std::ptr::null_mut();
            GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted).unwrap();
            let mut owner = PSID::default();
            GetSecurityDescriptorOwner(sd, &mut owner, &mut defaulted).unwrap();
            let w = writable_by_users(owner, if present.as_bool() { dacl } else { std::ptr::null() }, person);
            let _ = LocalFree(Some(HLOCAL(sd.0)));
            w
        }
    }

    const ME: &str = "S-1-5-21-1111111111-2222222222-3333333333-1001";

    #[test]
    fn permissions_of_program_files_are_safe_others_are_not() {
        // Program Files as Windows sets it: TrustedInstaller and Administrators change it, Users only read and run;
        // CREATOR OWNER's full rights are only inherited (they apply to what an administrator makes inside)
        let pf = "O:S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464G:S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464D:PAI(A;;FA;;;S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464)(A;OICIIO;GA;;;CO)(A;;FA;;;SY)(A;OICIIO;GA;;;SY)(A;;FA;;;BA)(A;OICIIO;GA;;;BA)(A;;0x1200a9;;;BU)(A;OICIIO;GXGR;;;BU)";
        assert!(!sddl_writable(pf, Some(ME)));
        // Users may add files
        assert!(sddl_writable("O:BAD:(A;;FA;;;BA)(A;;0x1200af;;;BU)", Some(ME)));
        // everyone may change it, signed-in users may delete it, interactive users may change its permissions
        assert!(sddl_writable("O:BAD:(A;;FA;;;BA)(A;;GW;;;WD)", None));
        assert!(sddl_writable("O:BAD:(A;;FA;;;BA)(A;;SD;;;AU)", None));
        assert!(sddl_writable("O:BAD:(A;;FA;;;BA)(A;;WD;;;IU)", None));
        // the person's own account (outside an elevated process it is not an administrator)
        assert!(sddl_writable(&format!("O:BAD:(A;;FA;;;BA)(A;;FA;;;{ME})"), Some(ME)));
        // owned by the person: they could change the permissions
        assert!(sddl_writable(&format!("O:{ME}D:(A;;FA;;;BA)(A;;0x1200a9;;;BU)"), Some(ME)));
        // no permissions at all: everyone
        assert!(sddl_writable("O:BAD:NO_ACCESS_CONTROL", None));
        // an inherit-only entry for Users does not apply to the folder itself
        assert!(!sddl_writable("O:BAD:(A;;FA;;;BA)(A;OICIIO;GA;;;BU)", Some(ME)));
    }

    #[test]
    fn a_folder_ordinary_users_can_write_is_refused() {
        // the temp folder is the person's own: Windows' check refuses it
        let d = tmp("acl");
        assert!(path_writable_by_users(&d));
        let src = d.join("src.exe");
        std::fs::write(&src, b"MZ program").unwrap();
        let pf = d.join("pf");
        std::fs::create_dir_all(&pf).unwrap();
        let r = install_in(&pf, &src, true);
        assert!(r.is_err(), "{r:?}");
        assert!(!pf.join("Plume").join("Notepad").join(EXE).exists(), "a copy was written in a folder the person can change");
        // Windows' own folder, readable by all and changed by administrators only, passes
        let win = known_folder(&windows::Win32::UI::Shell::FOLDERID_Windows).unwrap();
        assert!(!path_writable_by_users(&win.join("System32")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_copy_is_made_refreshed_and_removed() {
        let d = tmp("copy");
        let pf = d.join("pf");
        std::fs::create_dir_all(&pf).unwrap();
        let src = d.join("plume-notepad.exe");
        std::fs::write(&src, b"MZ version 1").unwrap();
        let exe = install_in(&pf, &src, false).unwrap();
        assert_eq!(exe, pf.join("Plume").join("Notepad").join(EXE));
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ version 1");
        // a newer app: the copy is replaced, nothing else is left beside it
        std::fs::write(&src, b"MZ version 2").unwrap();
        install_in(&pf, &src, false).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ version 2");
        assert_eq!(std::fs::read_dir(exe.parent().unwrap()).unwrap().count(), 1);
        // the copy itself running the step: nothing to copy
        assert_eq!(install_in(&pf, &exe, false).unwrap(), exe);
        // a link in the way is refused
        uninstall_in(&pf);
        assert!(!pf.join("Plume").exists(), "the empty folders stay");
        std::fs::create_dir_all(pf.join("Plume")).unwrap();
        let target = d.join("elsewhere");
        std::fs::create_dir_all(&target).unwrap();
        let link = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(pf.join("Plume").join("Notepad")).arg(&target).output().unwrap();
        assert!(link.status.success());
        assert!(install_in(&pf, &src, false).is_err(), "a junction was followed");
        assert!(!target.join(EXE).exists());
        let _ = std::fs::remove_dir(pf.join("Plume").join("Notepad"));
        // something else in the folder stays, with the folder
        std::fs::create_dir_all(pf.join("Plume").join("Notepad")).unwrap();
        std::fs::write(pf.join("Plume").join("Notepad").join("readme.txt"), b"x").unwrap();
        install_in(&pf, &src, false).unwrap();
        uninstall_in(&pf);
        assert!(!exe.exists() && pf.join("Plume").join("Notepad").join("readme.txt").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn who_is_started() {
        let me = Path::new(r"C:\Program Files\Plume\Notepad\plume-notepad.exe");
        let user = Path::new(r"C:\Users\x\AppData\Local\Programs\Plume\plume-notepad.exe");
        // an ordinary process: the person's own program (an update is used at once)
        assert_eq!(handoff_target(false, Some(user), me).as_deref(), Some(user));
        // elevated or a service: never a program from the person's folder
        assert_eq!(handoff_target(true, Some(user), me), None);
        // another account (no program of its own), or the person's program itself: the editor
        assert_eq!(handoff_target(false, None, me), None);
        assert_eq!(handoff_target(false, Some(user), Path::new(&user.to_string_lossy().to_uppercase())), None);
    }

    #[test]
    fn this_test_is_not_elevated() {
        // (the tests run as the person: a run as administrator would say so here)
        println!("privileged: {}", privileged());
        assert!(user_sid_string().is_some_and(|s| s.starts_with("S-1-5-")));
    }
}
