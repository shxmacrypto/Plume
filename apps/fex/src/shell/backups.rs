//! "Previous versions" of a file or folder: Plume Backup shows them, when it is installed and one of its plans copies
//! that place. Its plans are only read here (`plans.json`, a list of plans with their `sources`).

use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
};

/// Plume Backup, if it has something to say about `path`.
pub fn for_path(path: &Path) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.with_file_name("plume-backup.exe");
    let dir = std::env::var_os("PLUME_BACKUP_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Plume").join("Backup")))?;
    let plans = std::fs::read(dir.join("plans.json")).ok()?;
    (covers(&plans, path) && exe.is_file()).then_some(exe)
}

/// Whether one of the plans copies `path`: the folder it copies, or something inside.
fn covers(plans: &[u8], path: &Path) -> bool {
    let norm = |s: &str| s.replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let path = norm(&path.to_string_lossy());
    let Ok(all) = serde_json::from_slice::<serde_json::Value>(plans) else { return false };
    let plans = all.get("plans").unwrap_or(&all).as_array();
    plans
        .into_iter()
        .flatten()
        .filter_map(|p| p["sources"].as_array())
        .flatten()
        .filter_map(|s| s.as_str())
        .map(norm)
        .any(|s| !s.is_empty() && (path == s || path.starts_with(&format!("{s}\\"))))
}

/// Opens Plume Backup on what it holds of `path`.
pub fn show(exe: &Path, path: &Path) -> std::io::Result<()> {
    // (a name cannot hold a quote; a drive's root ends with a backslash, which would swallow the closing one)
    let text = path.to_string_lossy();
    let end = if text.ends_with('\\') { "\\" } else { "" };
    std::process::Command::new(exe).raw_arg(format!("--versions \"{text}{end}\"")).spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_a_plan_copies_has_previous_versions() {
        let plans = br#"{"plans":[{"name":"a","sources":["C:\\Users\\a\\Documents","D:\\"]},{"name":"b"}]}"#;
        for (path, yes) in [
            (r"C:\Users\a\Documents", true),
            (r"c:\users\A\documents\x\y.txt", true),
            (r"C:\Users\a\Documents 2\y.txt", false),
            (r"C:\Users\a", false),
            (r"D:\x", true),
            (r"E:\x", false),
        ] {
            assert_eq!(covers(plans, Path::new(path)), yes, "{path}");
        }
        assert!(!covers(b"not json", Path::new(r"C:\x")) && !covers(b"[]", Path::new(r"C:\x")));
    }
}
