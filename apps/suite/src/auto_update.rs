//! Updates installed without a click: off unless the person turned it on (Settings › Startup and shortcuts). Only at
//! Windows start-up (startup.rs), only when no Plume app shows a window, never on a metered connection nor while a
//! game, a film or a presentation is on. The release is the one "Update" would install, downloaded and checked
//! against its SHA-256 by the same code; the next opening of Plume Suite says what changed.
//!
//! Never a version the person skipped (going back to the version before skips the one left), nor twice one whose
//! installation did not work: Plume Suite then offers it in its window, as without this setting.

use crate::{apps, outcome, pages, state::State};

/// The choice, in Plume Suite's settings.
pub const SETTING: &str = "auto_update";

pub fn on() -> bool {
    pages::settings().get(SETTING).and_then(serde_json::Value::as_bool).unwrap_or(false)
}

/// May this version (`2.0.1`) be installed without asking?
pub fn wants(version: &str, on: bool, state: &State) -> bool {
    on && state.skipped != version && state.auto_failed != version
}

/// Installs the release `tag`. `quiet` waits for a moment when nothing of Plume is in use: false when none came (it
/// is asked again after the download, right before anything is replaced). Returns whether the update is in place.
pub fn install(tag: &str, version: &str, mut quiet: impl FnMut() -> bool) -> bool {
    if !quiet() {
        return false;
    }
    let mut ran = false;
    let done = crate::ui::run_update(
        tag,
        plume_update::latest,
        |rel| {
            let asset = rel.asset.as_ref().ok_or("no installer in this release")?;
            plume_update::download(asset, &rel.tag, &apps::data_dir().join("updates"), &mut |_| {})
        },
        |file| {
            if !quiet() {
                return Err("in use".into());
            }
            let _turn = apps::installer_turn().ok_or("busy")?;
            outcome::after(|| {
                let r = plume_update::install(file);
                ran = tried(file, &r);
                r
            })
        },
        std::fs::read(apps::setup()).ok(),
        |before, new_tag| {
            let _ = pages::repair_core::keep_previous(before, new_tag);
        },
    );
    if done.is_err() && ran {
        State::change(|s| s.auto_failed = version.into());
    }
    done.is_ok()
}

/// The installer `file` has really worked on this version: neither gone before it could start (Plume Suite, opened
/// meanwhile, tidies its downloads) nor sent away by another installer (code 7). Those say nothing about the version:
/// it is tried again another day.
fn tried(file: &std::path::Path, r: &Result<(), String>) -> bool {
    file.is_file() && !r.as_ref().is_err_and(|e| e.contains("(code 7)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_when_asked_and_never_a_refused_version() {
        let s = State { skipped: "2.0.1".into(), auto_failed: "2.0.2".into(), later: Some(("2.0.3".into(), 0)), ..State::default() };
        assert!(!wants("2.0.3", false, &s));
        assert!(wants("2.0.3", true, &s)); // "later" is about the window, which does not open here
        assert!(!wants("2.0.1", true, &s) && !wants("2.0.2", true, &s));
    }

    #[test]
    fn a_version_is_given_up_only_when_its_installer_worked_on_it() {
        let there = std::env::current_exe().unwrap();
        let gone = there.with_file_name("PlumeSetup-gone.exe");
        // no such file: the very answer of the code that runs it
        let r = plume_update::install(&gone);
        assert!(r.is_err() && !tried(&gone, &r));
        assert!(!tried(&there, &Err("the installer failed (code 7)".into())));
        assert!(tried(&there, &Err("the installer failed (code 2)".into())) && tried(&there, &Ok(())));
    }
}
