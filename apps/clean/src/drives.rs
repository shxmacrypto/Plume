//! The drives of the PC with their used and free space.

use std::path::PathBuf;
use windows::{
    Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW, GetVolumeInformationW},
    core::PCWSTR,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Drive {
    /// "C:\", or a folder (the sandbox when testing).
    pub root: PathBuf,
    pub label: String,
    pub total: u64,
    pub free: u64,
    pub removable: bool,
}

impl Drive {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.free)
    }
    /// The used part, 0 to 1.
    pub fn used_part(&self) -> f32 {
        if self.total > 0 { self.used() as f32 / self.total as f32 } else { 0.0 }
    }
    /// A drive ("C:\\"), not the test folder.
    pub fn is_drive(&self) -> bool {
        self.root.to_string_lossy().len() <= 3
    }
    /// "Local Disk (C:)", "USB (E:)".
    pub fn title(&self) -> String {
        let letter = self.root.to_string_lossy().trim_end_matches('\\').to_string();
        if letter.len() == 2 {
            let name =
                if self.label.is_empty() { crate::i18n::tr(if self.removable { "USB drive" } else { "Local Disk" }).to_string() } else { self.label.clone() };
            format!("{name} ({letter})")
        } else {
            self.label.clone()
        }
    }
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Test builds: drives of invented names and sizes for the pictures, "Name|C:\\|total GB|free GB;…" in
/// PLUME_CLEAN_FAKE_DRIVES.
#[cfg(feature = "test-hook")]
fn fake() -> Vec<Drive> {
    let gb = |s: Option<&str>| s.and_then(|s| s.parse::<u64>().ok()).unwrap_or(0) * 1_000_000_000;
    let list = std::env::var("PLUME_CLEAN_FAKE_DRIVES").unwrap_or_default();
    list.split(';')
        .filter(|d| !d.is_empty())
        .map(|d| {
            let mut f = d.split('|');
            let (label, root) = (f.next().unwrap_or("").to_string(), PathBuf::from(f.next().unwrap_or("")));
            Drive { root, label, total: gb(f.next()), free: gb(f.next()), removable: false }
        })
        .collect()
}

/// Total and free bytes of the volume holding `path`.
pub fn space(path: &std::path::Path) -> (u64, u64) {
    #[cfg(feature = "test-hook")]
    if let Some(d) = fake().first() {
        return (d.total, d.free);
    }
    let p = w(&path.to_string_lossy());
    let (mut free, mut total) = (0u64, 0u64);
    unsafe {
        let _ = GetDiskFreeSpaceExW(PCWSTR(p.as_ptr()), Some(&mut free), Some(&mut total), None);
    }
    (total, free)
}

pub fn list() -> Vec<Drive> {
    #[cfg(feature = "test-hook")]
    if !fake().is_empty() {
        return fake();
    }
    let mut buf = [0u16; 512];
    let n = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) } as usize;
    let mut out = Vec::new();
    for root in String::from_utf16_lossy(&buf[..n.min(buf.len())]).split('\0').filter(|s| !s.is_empty()) {
        let rw = w(root);
        let kind = unsafe { GetDriveTypeW(PCWSTR(rw.as_ptr())) };
        // 2 removable, 3 fixed (network, optical and RAM drives are left out)
        if kind != 2 && kind != 3 {
            continue;
        }
        let (total, free) = space(std::path::Path::new(root));
        if total == 0 {
            continue;
        }
        let mut label = [0u16; 261];
        unsafe {
            let _ = GetVolumeInformationW(PCWSTR(rw.as_ptr()), Some(&mut label), None, None, None, None);
        }
        let len = label.iter().position(|&c| c == 0).unwrap_or(0);
        out.push(Drive { root: PathBuf::from(root), label: String::from_utf16_lossy(&label[..len]), total, free, removable: kind == 2 });
    }
    if let Some(sb) = std::env::var_os("PLUME_CLEAN_SANDBOX").map(PathBuf::from) {
        let (total, free) = space(&sb);
        out.push(Drive { root: sb, label: crate::i18n::tr("Test folder").to_string(), total, free, removable: false });
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn has_the_system_drive() {
        let d = super::list();
        assert!(d.iter().any(|d| d.root.to_string_lossy().eq_ignore_ascii_case("C:\\") && d.total >= d.free && d.total > 0));
    }
}
