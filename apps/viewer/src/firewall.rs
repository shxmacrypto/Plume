//! Windows Firewall and Plume Viewer. A phone on the same Wi-Fi reaches the PC directly (its browser hides its own
//! address, so the PC can't open the way first): on a network Windows calls "Public", the firewall drops it unless
//! Plume Viewer is allowed. Reading the rules needs no rights; changing them runs `plume-viewer.exe --firewall allow`
//! (or `remove`) as administrator, after the one Windows prompt the person confirms.
//!
//! Test builds never touch the real firewall: PLUME_VIEWER_FAKE_FIREWALL names a file that stands for it.

use windows::{
    Win32::{
        Foundation::{CloseHandle, VARIANT_FALSE, VARIANT_TRUE},
        NetworkManagement::WindowsFirewall::{
            INetFwPolicy2, INetFwRule, NET_FW_ACTION_ALLOW, NET_FW_ACTION_BLOCK, NET_FW_PROFILE_TYPE2, NET_FW_PROFILE2_ALL, NET_FW_RULE_DIR_IN, NetFwPolicy2,
            NetFwRule,
        },
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IDispatch},
            Ole::IEnumVARIANT,
            Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
            Variant::{VARIANT, VariantClear},
        },
        UI::{
            Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::SW_HIDE,
        },
    },
    core::{BSTR, HSTRING, Interface, PCWSTR, w},
};

/// The rule lets in UDP only: the sessions' WebRTC socket is the one thing that listens (the relay link goes out).
const PROTOCOL_UDP: i32 = 17;

/// The name of the rule Plume Viewer adds.
const RULE: &str = "Plume Viewer";

/// What the firewall does with phones reaching Plume Viewer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Allowed (or the firewall is off for this network).
    Open,
    /// Blocked: a phone on this Wi-Fi can't connect.
    Blocked,
}

fn fake() -> Option<std::path::PathBuf> {
    if !cfg!(feature = "test-hook") {
        return None;
    }
    std::env::var_os("PLUME_VIEWER_FAKE_FIREWALL").map(Into::into)
}

fn exe() -> String {
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default()
}

fn same_path(a: &str, b: &str) -> bool {
    let n = |s: &str| s.trim().trim_matches('"').replace('/', "\\").to_lowercase();
    !a.is_empty() && n(a) == n(b)
}

fn policy() -> Option<INetFwPolicy2> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER).ok()
    }
}

/// Every rule of the firewall (name, rule).
fn rules(p: &INetFwPolicy2) -> Vec<INetFwRule> {
    let mut out = Vec::new();
    unsafe {
        let Ok(rules) = p.Rules() else { return out };
        let Ok(en) = rules._NewEnum().and_then(|u| u.cast::<IEnumVARIANT>()) else { return out };
        loop {
            let mut v = [VARIANT::default()];
            let mut got = 0u32;
            if en.Next(&mut v, &mut got).is_err() || got == 0 {
                break;
            }
            let disp: Option<IDispatch> = (*v[0].Anonymous.Anonymous.Anonymous.pdispVal).clone();
            let _ = VariantClear(&mut v[0]);
            if let Some(r) = disp.and_then(|d| d.cast::<INetFwRule>().ok()) {
                out.push(r);
            }
        }
    }
    out
}

/// Inbound rules for this program: (allow covering the current networks, block).
fn app_rules(p: &INetFwPolicy2, current: i32) -> (bool, bool) {
    let me = exe();
    let (mut allow, mut block) = (false, false);
    for r in rules(p) {
        unsafe {
            let app = r.ApplicationName().map(|b| b.to_string()).unwrap_or_default();
            if !same_path(&app, &me) || r.Direction().ok() != Some(NET_FW_RULE_DIR_IN) || r.Enabled().ok() != Some(VARIANT_TRUE) {
                continue;
            }
            let profiles = r.Profiles().unwrap_or(0);
            match r.Action() {
                Ok(a) if a == NET_FW_ACTION_ALLOW && profiles & current == current => allow = true,
                Ok(a) if a == NET_FW_ACTION_BLOCK && profiles & current != 0 => block = true,
                _ => {}
            }
        }
    }
    (allow, block)
}

/// Can a phone on this network reach Plume Viewer? None when the firewall can't be read.
pub fn state() -> Option<State> {
    if let Some(f) = fake() {
        return Some(if std::fs::read_to_string(f).is_ok_and(|s| s.trim() == "allow") { State::Open } else { State::Blocked });
    }
    let p = policy()?;
    unsafe {
        let current = p.CurrentProfileTypes().ok()?;
        // the firewall is off for every network this PC is on: nothing to allow
        let on = [1, 2, 4].iter().filter(|b| current & **b != 0).any(|b| p.get_FirewallEnabled(NET_FW_PROFILE_TYPE2(*b)).ok() != Some(VARIANT_FALSE));
        if !on {
            return Some(State::Open);
        }
        let (allow, block) = app_rules(&p, current);
        Some(if allow && !block { State::Open } else { State::Blocked })
    }
}

/// Is there any rule for this program (so the uninstaller must ask to remove it)?
pub fn has_rules() -> bool {
    if let Some(f) = fake() {
        return f.is_file();
    }
    let Some(p) = policy() else { return false };
    let me = exe();
    rules(&p).iter().any(|r| unsafe { same_path(&r.ApplicationName().map(|b| b.to_string()).unwrap_or_default(), &me) })
}

/// `--firewall allow|remove`, run as administrator: removes every rule for this program (a "Block" left by a refused
/// Windows prompt would win over any "Allow"), then adds Plume Viewer's own when allowing. 0 when it worked.
pub fn apply(allow: bool) -> i32 {
    if let Some(f) = fake() {
        return if allow { std::fs::write(f, "allow").map_or(1, |_| 0) } else { std::fs::remove_file(f).map_or(0, |_| 0) };
    }
    let Some(p) = policy() else { return 1 };
    let me = exe();
    unsafe {
        let Ok(all) = p.Rules() else { return 1 };
        // the names of this program's rules (a name can be shared by several rules: remove until none is left)
        let names: Vec<BSTR> = rules(&p)
            .iter()
            .filter(|r| same_path(&r.ApplicationName().map(|b| b.to_string()).unwrap_or_default(), &me))
            .filter_map(|r| r.Name().ok())
            .collect();
        for n in &names {
            let _ = all.Remove(n);
        }
        if !allow {
            return 0;
        }
        let Ok(rule) = CoCreateInstance::<_, INetFwRule>(&NetFwRule, None, CLSCTX_INPROC_SERVER) else { return 1 };
        let ok = rule.SetName(&BSTR::from(RULE)).is_ok()
            && rule.SetDescription(&BSTR::from("Lets phones on your network reach Plume Viewer directly (added by Plume Viewer, removed with it).")).is_ok()
            && rule.SetApplicationName(&BSTR::from(me.as_str())).is_ok()
            && rule.SetProtocol(PROTOCOL_UDP).is_ok()
            && rule.SetDirection(NET_FW_RULE_DIR_IN).is_ok()
            && rule.SetAction(NET_FW_ACTION_ALLOW).is_ok()
            && rule.SetProfiles(NET_FW_PROFILE2_ALL.0).is_ok()
            && rule.SetEnabled(VARIANT_TRUE).is_ok()
            && all.Add(&rule).is_ok();
        if ok { 0 } else { 1 }
    }
}

/// Runs `plume-viewer.exe --firewall <what>` as administrator (Windows asks first) and waits. True when it worked;
/// false when the person said no or it failed.
pub fn elevate(what: &str) -> bool {
    if fake().is_some() {
        return apply(what == "allow") == 0;
    }
    let file = HSTRING::from(exe());
    let params = HSTRING::from(format!("--firewall {what}"));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut info).is_err() || info.hProcess.is_invalid() {
            return false;
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        code == 0
    }
}

#[cfg(test)]
mod tests {
    use super::same_path;

    /// Reads the real firewall (nothing is changed): `cargo test -p plume-viewer -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn read_this_pc() {
        println!("state {:?}, rules for this exe: {}", super::state(), super::has_rules());
    }

    #[test]
    fn paths_compare_like_windows() {
        assert!(same_path(r"C:\Users\A\AppData\Local\Programs\Plume\plume-viewer.exe", r"c:\users\a\appdata\local\programs\plume\PLUME-VIEWER.EXE"));
        assert!(same_path(r#""C:/x/plume-viewer.exe""#, r"C:\x\plume-viewer.exe"));
        assert!(!same_path("", r"C:\x\plume-viewer.exe"));
        assert!(!same_path(r"C:\x\plume-drop.exe", r"C:\x\plume-viewer.exe"));
    }
}
