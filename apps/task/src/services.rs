//! The services running now, by process: Windows hosts most of its own in `svchost.exe` processes that say nothing of
//! what they do.

use std::collections::HashMap;
use windows::Win32::System::Services::{
    CloseServiceHandle, ENUM_SERVICE_STATUS_PROCESSW, EnumServicesStatusExW, OpenSCManagerW, SC_ENUM_PROCESS_INFO, SC_MANAGER_ENUMERATE_SERVICE,
    SERVICE_ACTIVE, SERVICE_WIN32,
};

/// PID → the names people see ("Windows Update"), in alphabetical order. Empty when Windows doesn't answer.
pub fn running() -> HashMap<u32, Vec<String>> {
    let mut out: HashMap<u32, Vec<String>> = HashMap::new();
    unsafe {
        let Ok(scm) = OpenSCManagerW(None, None, SC_MANAGER_ENUMERATE_SERVICE) else { return out };
        // (u64: the list starts with structures that hold pointers)
        let mut buf = vec![0u64; 32 * 1024];
        let mut at = 0u32;
        // Windows gives it in parts of 256 KB at most; twenty are far more than any PC has
        for _ in 0..20 {
            let (mut need, mut count) = (0u32, 0u32);
            let bytes = std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, buf.len() * 8);
            let r = EnumServicesStatusExW(scm, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_ACTIVE, Some(bytes), &mut need, &mut count, Some(&mut at), None);
            // SAFETY: Windows wrote `count` entries at the start of the buffer, their texts further in it
            for e in std::slice::from_raw_parts(buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW, count as usize) {
                let pid = e.ServiceStatusProcess.dwProcessId;
                let name = [e.lpDisplayName, e.lpServiceName].iter().filter(|p| !p.is_null()).filter_map(|p| p.to_string().ok()).find(|n| !n.is_empty());
                if let (true, Some(n)) = (pid != 0, name) {
                    out.entry(pid).or_default().push(n);
                }
            }
            if r.is_ok() || count == 0 {
                break;
            }
        }
        let _ = CloseServiceHandle(scm);
    }
    for v in out.values_mut() {
        v.sort_by_key(|n| n.to_lowercase());
    }
    out
}

#[cfg(test)]
mod tests {
    /// Reads the real list (nothing is changed): the service manager always hosts some.
    #[test]
    fn some_services_run() {
        let list = super::running();
        assert!(list.len() > 3, "{list:?}");
        assert!(list.iter().all(|(pid, names)| *pid > 0 && !names.is_empty() && names.iter().all(|n| !n.is_empty())));
    }
}
