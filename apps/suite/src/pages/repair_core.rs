//! Settings › Repair, without drawing: checking the installed files against the installer Plume keeps, repairing
//! them with it, and the installer of the version before (going back to it).
//!
//! What is compared, and why it does not cry wolf:
//! - The reference is the kept installer itself (`PlumeSetup.exe --list`: every file it carries, decompressed and
//!   checked, with its size and SHA-256). It is run only when its own version information says 1.6.0 or later: an
//!   older installer does not know `--list` and would install itself instead.
//! - When Plume Suite runs from the install folder and the kept installer is of another version than this Plume Suite,
//!   nothing is compared (every file would differ): the page says so and offers that installer's download again.
//! - For each installed app (its program is there, or its Start menu shortcut is: then its program is missing), each
//!   of its files is OK, missing, or different. A different program that is whole (a complete Windows program) and
//!   was written more than two minutes after the kept installer is not damage: someone put another build there on
//!   purpose (a development build, a test). It shows as "replaced by another build", calmly, and "Repair everything"
//!   leaves it alone. A broken file (cut, zeroed) or one that changed without being rewritten is "different".
//! - Since 2.0.0 each app has its own version and can be updated alone, from the kept installer: an app whose
//!   program is whole and older than the one the installer carries (version information, `--list`) is not damage
//!   either. It shows as "update available", calmly, and "Repair everything" leaves it to the Apps tab.
//! - Files of the folder that the installer does not carry (old leftovers, `.old` files, anything else) are never
//!   reported. Nothing is checked while an install, an update or a repair runs.
//! - The Windows parts (the entry in Settings › Apps, the Start menu shortcuts) are not checked in the installer's
//!   test sandbox (`PLUME_SETUP_SANDBOX`), where they are never written.

use crate::{
    apps::{self, ALL, App},
    state::State,
};
use serde_json::{Value, json};
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime},
};

/// The first installer that understands `--list` and `--repair`.
pub const FLAGS_SINCE: &str = "1.6.0";
/// A different program written this long after the kept installer is another build put there, not damage.
const LATER: Duration = Duration::from_secs(120);
const NO_WINDOW: u32 = 0x0800_0000;

fn sandbox() -> bool {
    std::env::var_os("PLUME_SETUP_SANDBOX").is_some()
}

// ───────────────────────── what the installer carries ─────────────────────────

/// A file the installer carries.
#[derive(Clone, Debug, PartialEq)]
pub struct Carried {
    pub name: String,
    pub size: u64,
    /// None: this file is damaged inside the installer.
    pub sha256: Option<String>,
    /// A program's own version (installers of 2.0.0 and later say it).
    pub version: Option<String>,
}

/// What `PlumeSetup.exe --list` says.
#[derive(Clone, Debug, PartialEq)]
pub struct Listing {
    pub version: String,
    pub intact: bool,
    pub files: Vec<Carried>,
}

impl Listing {
    pub fn parse(text: &str) -> Option<Listing> {
        let v: Value = serde_json::from_str(text.trim()).ok()?;
        let files = v["files"]
            .as_array()?
            .iter()
            .map(|f| {
                Some(Carried {
                    name: f["name"].as_str()?.to_string(),
                    size: f["size"].as_u64()?,
                    sha256: f["sha256"].as_str().map(str::to_lowercase),
                    version: f["version"].as_str().filter(|v| plume_update::catalog::plain_version(v)).map(String::from),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let intact = v["intact"].as_bool()? && files.iter().all(|f| f.sha256.is_some());
        Some(Listing { version: v["version"].as_str()?.to_string(), intact, files })
    }

    pub fn get(&self, name: &str) -> Option<&Carried> {
        self.files.iter().find(|f| f.name.eq_ignore_ascii_case(name))
    }
}

/// The version in a program's version information (VS_FIXEDFILEINFO: signature 0xFEEF04BD, structure version
/// 1.0, then the file version), read without running it.
/// Looked for in its resources (a program whose code looks for the same signature carries it earlier too:
/// `plume_update::exe_version`).
pub fn pe_version(bytes: &[u8]) -> Option<String> {
    plume_update::exe_version(bytes)
}

/// A whole Windows program: "MZ", the PE signature where the header says, and every section inside the file. A cut
/// or zeroed file is not; a build of the program, whatever its version, is.
pub fn whole_program(b: &[u8]) -> bool {
    let u16_at = |o: usize| b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as usize);
    let u32_at = |o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize);
    let check = || -> Option<bool> {
        if b.get(..2)? != b"MZ" {
            return Some(false);
        }
        let pe = u32_at(0x3c)?;
        if b.get(pe..pe + 4)? != b"PE\0\0" {
            return Some(false);
        }
        let (sections, optional) = (u16_at(pe + 6)?, u16_at(pe + 20)?);
        let table = pe + 24 + optional;
        for k in 0..sections {
            let s = table + k * 40;
            let (size, at) = (u32_at(s + 16)?, u32_at(s + 20)?);
            if size > 0 && at + size > b.len() {
                return Some(false);
            }
        }
        Some(sections > 0)
    };
    check().unwrap_or(false)
}

/// How an installed file compares with the one the installer carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FileState {
    Ok,
    /// A whole program of an older version than the one carried: that app's update is waiting (2.0.0: apps are
    /// updated one by one), not damage.
    Older,
    /// Another whole build of the program, put there after the install: not damage.
    Replaced,
    Different,
    Missing,
}

/// The rule (see the top of this file). `bytes`: the installed file (None: missing); `later`: it was written well
/// after the kept installer.
pub fn classify(expected: &Carried, bytes: Option<&[u8]>, later: bool) -> FileState {
    let Some(b) = bytes else { return FileState::Missing };
    if b.len() as u64 == expected.size && expected.sha256.as_deref() == Some(plume_update::sha256_hex(b).as_str()) {
        return FileState::Ok;
    }
    let program = [".exe", ".dll"].iter().any(|e| expected.name.to_lowercase().ends_with(e));
    let older = || matches!((pe_version(b), &expected.version), (Some(have), Some(carried)) if plume_update::newer(carried, &have));
    if program && whole_program(b) && expected.sha256.is_some() && older() {
        return FileState::Older;
    }
    if program && later && whole_program(b) { FileState::Replaced } else { FileState::Different }
}

/// Compares the files `names` of `dir` with the listing. Returns each file's state, in the order given.
pub fn compare(dir: &Path, names: &[&str], listing: &Listing, setup_written: Option<SystemTime>) -> Vec<(String, FileState)> {
    names
        .iter()
        .filter_map(|name| {
            let expected = listing.get(name)?;
            let path = dir.join(name);
            let bytes = std::fs::read(&path).ok();
            let written = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            let later = match (written, setup_written) {
                (Some(w), Some(s)) => w.duration_since(s).is_ok_and(|d| d > LATER),
                _ => false,
            };
            Some((name.to_string(), classify(expected, bytes.as_deref(), later)))
        })
        .collect()
}

// ───────────────────────── the report ─────────────────────────

/// One line of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    App(App),
    /// plume-suite.exe
    Suite,
    /// The font every app uses, and its licence.
    Font,
    /// The entry in Settings › Apps.
    Entry,
    /// The Start menu shortcuts of the suite and of the installed apps.
    Shortcuts,
}

impl Target {
    /// What `PlumeSetup.exe --repair` is given to repair it (the Windows parts: nothing, they are written again by
    /// the registration that ends every repair).
    pub fn key(self) -> Option<&'static str> {
        match self {
            Target::App(a) => Some(a.key()),
            Target::Suite => Some("suite"),
            Target::Font => Some("font"),
            Target::Entry | Target::Shortcuts => None,
        }
    }

    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))] // read by the test hook only
    pub fn id(self) -> String {
        match self {
            Target::App(a) => a.key().into(),
            Target::Suite => "suite".into(),
            Target::Font => "font".into(),
            Target::Entry => "entry".into(),
            Target::Shortcuts => "shortcuts".into(),
        }
    }

    /// The files of this line in the install folder.
    pub fn files(self) -> Vec<&'static str> {
        match self {
            Target::App(App::Web) => vec!["plume.exe", "WebView2Loader.dll"],
            // (it opens pages with it; there without Plume Web too)
            Target::App(App::Music) => vec!["plume-music.exe", "WebView2Loader.dll"],
            Target::App(a) => vec![a.exe_name()],
            Target::Suite => vec!["plume-suite.exe"],
            Target::Font => vec!["InterVariable.ttf", "InterVariable-OFL.txt"],
            Target::Entry | Target::Shortcuts => Vec::new(),
        }
    }
}

/// The state of a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineState {
    Ok,
    /// An older version of the app than the kept installer's: its update is waiting.
    Older(String),
    Replaced(String),
    Different(String),
    Missing(String),
    /// Not checked: the test sandbox never writes it.
    Skipped,
    /// Cannot be compared: no usable kept installer.
    Unknown,
}

impl LineState {
    pub fn problem(&self) -> bool {
        matches!(self, LineState::Different(_) | LineState::Missing(_))
    }
    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))] // read by the test hook only
    pub fn kind(&self) -> &'static str {
        match self {
            LineState::Ok => "ok",
            LineState::Older(_) => "older",
            LineState::Replaced(_) => "replaced",
            LineState::Different(_) => "different",
            LineState::Missing(_) => "missing",
            LineState::Skipped => "skipped",
            LineState::Unknown => "unknown",
        }
    }
    pub fn file(&self) -> Option<&str> {
        match self {
            LineState::Older(f) | LineState::Replaced(f) | LineState::Different(f) | LineState::Missing(f) => Some(f),
            _ => None,
        }
    }
    /// The worst of the files of a line.
    fn of(files: &[(String, FileState)]) -> LineState {
        match files.iter().max_by_key(|f| f.1) {
            None => LineState::Unknown,
            Some((_, FileState::Ok)) => LineState::Ok,
            Some((f, FileState::Older)) => LineState::Older(f.clone()),
            Some((f, FileState::Replaced)) => LineState::Replaced(f.clone()),
            Some((f, FileState::Different)) => LineState::Different(f.clone()),
            Some((f, FileState::Missing)) => LineState::Missing(f.clone()),
        }
    }
}

/// The installer kept next to the apps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kept {
    Ok(String),
    Missing,
    Damaged,
    /// Older than 1.6.0: it cannot list its files.
    Old(String),
    /// Of another version than this Plume Suite.
    OtherVersion(String),
}

impl Kept {
    pub fn usable(&self) -> bool {
        matches!(self, Kept::Ok(_))
    }
}

/// The installer of the version before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Previous {
    pub version: String,
    /// Its SHA-256 is still the one written when it was kept.
    pub intact: bool,
}

#[derive(Clone, Debug)]
pub struct Report {
    pub kept: Kept,
    pub lines: Vec<(Target, LineState)>,
    pub previous: Option<Previous>,
    pub took: Duration,
}

impl Report {
    pub fn problems(&self) -> usize {
        self.lines.iter().filter(|l| l.1.problem()).count() + usize::from(!self.kept.usable())
    }

    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))] // read by the test hook only
    pub fn json(&self) -> Value {
        let (kept, version) = match &self.kept {
            Kept::Ok(v) => ("ok", Some(v)),
            Kept::Missing => ("missing", None),
            Kept::Damaged => ("damaged", None),
            Kept::Old(v) => ("old", Some(v)),
            Kept::OtherVersion(v) => ("other-version", Some(v)),
        };
        json!({
            "kept": { "state": kept, "version": version },
            "lines": self.lines.iter().map(|(t, s)| json!({ "id": t.id(), "state": s.kind(), "file": s.file() })).collect::<Vec<_>>(),
            "problems": self.problems(),
            "previous": self.previous.as_ref().map(|p| json!({ "version": p.version, "intact": p.intact })),
            "took_ms": self.took.as_millis() as u64,
        })
    }
}

/// The app is installed, or was (its Start menu shortcut is still there while its program is gone).
fn expected(app: App) -> bool {
    app.installed() || (!sandbox() && was_installed(app, &apps::start_menu()))
}

/// Removing an app removes its shortcut (`menu`: the Start menu): one that is still there says the program is lost.
fn was_installed(app: App, menu: &Path) -> bool {
    menu.join(app.shortcut()).is_file()
}

/// Runs the kept installer with `--list` (only an installer that knows it: its version is read first, without
/// running it).
fn list(setup: &Path) -> (Kept, Option<Listing>) {
    let Ok(bytes) = std::fs::read(setup) else { return (Kept::Missing, None) };
    let Some(version) = pe_version(&bytes) else { return (Kept::Damaged, None) };
    if plume_update::newer(FLAGS_SINCE, &version) {
        return (Kept::Old(version), None);
    }
    let out = Command::new(setup).arg("--list").current_dir(apps::install_dir()).creation_flags(NO_WINDOW).output();
    match out.ok().and_then(|o| Listing::parse(&String::from_utf8_lossy(&o.stdout))) {
        Some(l) if l.intact && l.version == version => (Kept::Ok(version), Some(l)),
        _ => (Kept::Damaged, None),
    }
}

/// The whole check (a few seconds at most: the installer decompresses and hashes what it carries, Plume Suite
/// hashes the installed files). Changes nothing.
pub fn check() -> Report {
    let started = std::time::Instant::now();
    let (dir, setup) = (apps::install_dir(), apps::setup());
    let (mut kept, mut listing) = list(&setup);
    // the installed Plume Suite and the kept installer of another version: every file would differ
    if let Kept::Ok(v) = &kept
        && apps::running_installed()
        && v != plume_update::SUITE_VERSION
    {
        kept = Kept::OtherVersion(v.clone());
        listing = None;
    }
    let written = std::fs::metadata(&setup).and_then(|m| m.modified()).ok();
    let mut targets = vec![Target::Suite, Target::Font];
    targets.extend(ALL.iter().copied().filter(|&a| expected(a)).map(Target::App));
    let mut lines: Vec<(Target, LineState)> = targets
        .into_iter()
        .map(|t| {
            let state = match &listing {
                // an app this installer does not carry (Plume Mail left out of a build) is not checked
                Some(l) if t.files().iter().all(|f| l.get(f).is_some()) => LineState::of(&compare(&dir, &t.files(), l, written)),
                _ => LineState::Unknown,
            };
            (t, state)
        })
        .collect();
    lines.push((Target::Entry, if sandbox() { LineState::Skipped } else { entry_state() }));
    lines.push((Target::Shortcuts, if sandbox() { LineState::Skipped } else { shortcuts_state() }));
    Report { kept, lines, previous: previous(), took: started.elapsed() }
}

/// The entry in Settings › Apps: there, with this version, and its Uninstall runs the kept installer.
fn entry_state() -> LineState {
    let key = apps::uninstall_key();
    let what = "Settings › Apps".to_string();
    match (apps::reg_text(&key, "DisplayVersion"), apps::reg_text(&key, "UninstallString")) {
        (None, _) | (_, None) => LineState::Missing(what),
        (Some(v), Some(u)) if v == plume_update::SUITE_VERSION && u.to_lowercase().contains(&apps::setup().display().to_string().to_lowercase()) => {
            LineState::Ok
        }
        _ => LineState::Different(what),
    }
}

/// The Start menu shortcuts of the suite and of each installed app (Plume Web makes its own).
fn shortcuts_state() -> LineState {
    let menu = apps::start_menu();
    let mut names = vec!["Plume Suite.lnk"];
    names.extend(ALL.iter().filter(|a| **a != App::Web && a.installed()).map(|a| a.shortcut()));
    match names.into_iter().find(|n| !menu.join(n).is_file()) {
        Some(n) => LineState::Missing(n.to_string()),
        None => LineState::Ok,
    }
}

// ───────────────────────── repairing ─────────────────────────

/// The app's program is held by a running one (an open app cannot have its program checked out from under it). Only
/// the program: the WebView2 loader is Plume Web's and Plume Music's, and the installer sets it aside if it is held.
pub fn in_use(app: App) -> bool {
    let p = app.exe();
    p.is_file() && std::fs::OpenOptions::new().write(true).open(&p).is_err()
}

/// Why a repair did not work.
#[derive(Debug, PartialEq, Eq)]
pub enum RepairError {
    /// The kept installer is missing, damaged or cannot repair: it must be downloaded again.
    Setup,
    Failed(String),
}

/// `PlumeSetup.exe --repair <what>…` with the kept installer: writes these files again as an install does, then the
/// shortcuts and the entry in Settings › Apps as an update does. Nothing else in the folder changes.
pub fn repair(what: &[&str]) -> Result<(), RepairError> {
    if !matches!(list_version(&apps::setup()), Some(v) if !plume_update::newer(FLAGS_SINCE, &v)) {
        return Err(RepairError::Setup);
    }
    let mut args = vec!["--repair"];
    args.extend_from_slice(what);
    let _hold = apps::must_finish().ok_or(RepairError::Failed("closing".into()))?;
    match apps::run_setup(&args) {
        Ok(0 | plume_update::EXIT_REGISTRATION) => Ok(()),
        Ok(5) => Err(RepairError::Setup),
        Ok(code) => Err(RepairError::Failed(code.to_string())),
        Err(e) if e == "missing-setup" => Err(RepairError::Setup),
        Err(e) => Err(RepairError::Failed(e)),
    }
}

fn list_version(setup: &Path) -> Option<String> {
    pe_version(&std::fs::read(setup).ok()?)
}

/// Downloads the installer of this version again (the published one, checked with its published SHA-256, as an
/// update is) and keeps it in place of the missing or damaged copy.
pub fn download_setup(progress: &mut dyn FnMut(u32)) -> Result<(), String> {
    let v = plume_update::SUITE_VERSION;
    let asset = plume_update::release_asset(v).ok_or("no version")?;
    let file = plume_update::download(&asset, &format!("v{v}"), &apps::data_dir().join("updates"), progress)?;
    let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&file);
    if pe_version(&bytes).as_deref() != Some(v) {
        return Err(format!("the installer downloaded is not version {v}"));
    }
    write_atomic(&apps::setup(), &bytes)
}

/// Whole or not at all: written next to it, flushed to the disk, then put in its place.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?;
    plume_update::place::write_file(path, bytes).map(|_| ()).map_err(|e| e.to_string())
}

// ───────────────────────── the version before ─────────────────────────

/// Where the installer of the version before is kept (next to the kept one), and its record (version and SHA-256
/// written when it was kept, in the suite's data folder).
pub fn previous_exe() -> PathBuf {
    apps::install_dir().join("PlumeSetup.previous.exe")
}

fn previous_record() -> PathBuf {
    apps::data_dir().join("previous.json")
}

fn read_record(record: &Path) -> Option<(String, String)> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(record).ok()?).ok()?;
    Some((v["version"].as_str()?.to_string(), v["sha256"].as_str()?.to_lowercase()))
}

/// The installer of the version before, when one is kept and its record is there.
pub fn previous() -> Option<Previous> {
    previous_in(&previous_exe(), &previous_record())
}

pub fn previous_in(exe: &Path, record: &Path) -> Option<Previous> {
    let (version, sha) = read_record(record)?;
    let bytes = std::fs::read(exe).ok()?;
    Some(Previous { version, intact: plume_update::sha256_hex(&bytes) == sha })
}

/// The update to `new_tag` has worked: `bytes`, the installer kept until it ran (read before), becomes the one of the
/// version before (one version back only). Not when it is already of that version or newer (the same version
/// installed again). Never stops an update: the caller ignores a failure.
pub fn keep_previous(bytes: &[u8], new_tag: &str) -> Result<bool, String> {
    keep_previous_bytes(bytes, &previous_exe(), &previous_record(), new_tag)
}

#[cfg(test)]
pub fn keep_previous_in(setup: &Path, exe: &Path, record: &Path, new_tag: &str) -> Result<bool, String> {
    let Ok(bytes) = std::fs::read(setup) else { return Ok(false) };
    keep_previous_bytes(&bytes, exe, record, new_tag)
}

fn keep_previous_bytes(bytes: &[u8], exe: &Path, record: &Path, new_tag: &str) -> Result<bool, String> {
    let Some(version) = pe_version(bytes) else { return Ok(false) };
    if !plume_update::newer(new_tag, &version) {
        return Ok(false);
    }
    // the record goes first and comes back last: a half-written pair never looks valid
    let _ = std::fs::remove_file(record);
    write_atomic(exe, bytes)?;
    let _ = std::fs::create_dir_all(record.parent().unwrap_or(Path::new(".")));
    let text = json!({ "version": version, "sha256": plume_update::sha256_hex(bytes) }).to_string();
    std::fs::write(record, text).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Why going back did not happen.
#[derive(Debug, PartialEq, Eq)]
pub enum BackError {
    None,
    /// The installer changed since it was kept: it is not run.
    Tampered,
    Failed(String),
}

/// Checks the installer of the version before against its record and copies the bytes that were checked to `work`
/// (what is run is exactly what was verified). Returns that copy and its version.
pub fn verified_previous(exe: &Path, record: &Path, work: &Path) -> Result<(PathBuf, String), BackError> {
    let (version, sha) = read_record(record).ok_or(BackError::None)?;
    let bytes = std::fs::read(exe).map_err(|_| BackError::None)?;
    if plume_update::sha256_hex(&bytes) != sha || pe_version(&bytes).as_deref() != Some(version.as_str()) {
        return Err(BackError::Tampered);
    }
    let copy = work.join(format!("PlumeSetup-{version}.exe"));
    write_atomic(&copy, &bytes).map_err(BackError::Failed)?;
    Ok((copy, version))
}

/// "Go back": after it, the version gone back from is skipped (as "Skip this version" of the what's new screen
/// does), so Plume Suite does not offer it again at once: neither its window at Windows start-up nor the what's new
/// screen. The update card of the list still shows it, and any newer version is offered as usual.
pub fn mark_gone_back(state: &mut State, from: &str) {
    let from = plume_update::whatsnew::clean_version(from).unwrap_or_else(|| from.to_string());
    if state.later.as_ref().is_some_and(|(v, _)| *v == from) {
        state.later = None;
    }
    state.skipped = from;
}

/// Goes back to the version before: verified, run as an update runs (all installed apps, same choices), then the
/// record of the version before goes (there is no version before any more). Returns the version now installed, and the
/// apps that could not go back, in words ("": none).
pub fn go_back() -> Result<(String, String), BackError> {
    let (copy, version) = verified_previous(&previous_exe(), &previous_record(), &apps::data_dir().join("updates"))?;
    let _hold = apps::must_finish().ok_or(BackError::Failed("closing".into()))?;
    let r = crate::outcome::after(|| plume_update::install(&copy));
    let _ = std::fs::remove_file(&copy);
    gone_back(r, &previous_exe(), &previous_record(), |from| {
        State::change(|s| mark_gone_back(s, from));
    })?;
    Ok((version, crate::outcome::load().map(|o| o.failed_line()).unwrap_or_default()))
}

/// The end of [`go_back`]: `r` is Ok when Plume Suite itself went back (an app may not have).
fn gone_back(r: Result<(), String>, exe: &Path, record: &Path, mark: impl FnOnce(&str)) -> Result<(), BackError> {
    r.map_err(BackError::Failed)?;
    let _ = std::fs::remove_file(record);
    let _ = std::fs::remove_file(exe);
    mark(plume_update::SUITE_VERSION);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-repair-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A tiny whole program: MZ, PE, one section that ends inside the file, and a version information block.
    fn program(version: (u16, u16, u16), filler: u8) -> Vec<u8> {
        let mut b = vec![filler; 2048];
        b[..2].copy_from_slice(b"MZ");
        b[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b[0x86..0x88].copy_from_slice(&1u16.to_le_bytes()); // one section
        b[0x94..0x96].copy_from_slice(&0xf0u16.to_le_bytes()); // optional header size
        let s = 0x80 + 24 + 0xf0;
        b[s + 16..s + 20].copy_from_slice(&0x200u32.to_le_bytes()); // raw size
        b[s + 20..s + 24].copy_from_slice(&0x400u32.to_le_bytes()); // raw data at
        let v = 0x700;
        b[v..v + 8].copy_from_slice(&[0xBD, 0x04, 0xEF, 0xFE, 0x00, 0x00, 0x01, 0x00]);
        b[v + 8..v + 12].copy_from_slice(&(((version.0 as u32) << 16) | version.1 as u32).to_le_bytes());
        b[v + 12..v + 16].copy_from_slice(&((version.2 as u32) << 16).to_le_bytes());
        b
    }

    fn carried(name: &str, bytes: &[u8]) -> Carried {
        Carried { name: name.into(), size: bytes.len() as u64, sha256: Some(plume_update::sha256_hex(bytes)), version: pe_version(bytes) }
    }

    #[test]
    fn the_listing_is_read_and_damage_is_seen() {
        let text = r#"{"version":"1.6.0","intact":true,"files":[{"name":"plume-suite.exe","size":3,"sha256":"ABCD"},{"name":"a.ttf","size":0,"sha256":"00"}]}"#;
        let l = Listing::parse(text).unwrap();
        assert_eq!(l.version, "1.6.0");
        assert!(l.intact);
        assert_eq!(l.get("PLUME-SUITE.EXE").unwrap().sha256.as_deref(), Some("abcd"));
        assert!(l.get("nope").is_none());
        let broken = r#"{"version":"1.6.0","intact":true,"files":[{"name":"x","size":3,"sha256":null}]}"#;
        assert!(!Listing::parse(broken).unwrap().intact, "a file without hash means a damaged installer");
        assert!(Listing::parse("").is_none() && Listing::parse("{}").is_none() && Listing::parse("Plume Suite").is_none());
    }

    #[test]
    fn versions_and_whole_programs() {
        let p = program((1, 6, 12), 0x11);
        assert_eq!(pe_version(&p).as_deref(), Some("1.6.12"));
        assert!(whole_program(&p));
        assert!(!whole_program(&p[..0x500]), "cut inside its section");
        assert!(!whole_program(&vec![0u8; 4096]) && !whole_program(b"MZ") && !whole_program(b""));
        let mut no_pe = p.clone();
        no_pe[0x80] = b'X';
        assert!(!whole_program(&no_pe));
        assert_eq!(pe_version(b"no version here"), None);
        // the test program itself is a whole program
        assert!(whole_program(&std::fs::read(std::env::current_exe().unwrap()).unwrap()));
    }

    #[test]
    fn comparison_rules() {
        let good = program((1, 6, 0), 0x22);
        let c = carried("plume-fex.exe", &good);
        assert_eq!(classify(&c, Some(&good), false), FileState::Ok);
        assert_eq!(classify(&c, Some(&good), true), FileState::Ok, "rewritten later, same bytes: fine");
        assert_eq!(classify(&c, None, false), FileState::Missing);
        // damage: cut, zeroed, or changed in place
        assert_eq!(classify(&c, Some(&good[..1000]), true), FileState::Different);
        assert_eq!(classify(&c, Some(&vec![0u8; good.len()]), true), FileState::Different);
        let mut flipped = good.clone();
        flipped[0x450] ^= 0xff;
        assert_eq!(classify(&c, Some(&flipped), false), FileState::Different, "a whole program changed without being rewritten");
        // a development build put there after the install: not damage
        let dev = program((1, 7, 0), 0x33);
        assert_eq!(classify(&c, Some(&dev), true), FileState::Replaced);
        assert_eq!(classify(&c, Some(&dev), false), FileState::Different);
        // the font is not a program: any change is damage
        let font = carried("InterVariable.ttf", b"font");
        assert_eq!(classify(&font, Some(&dev), true), FileState::Different);
        // a damaged installer (no hash) never says OK
        let unknown = Carried { sha256: None, ..c.clone() };
        assert_eq!(classify(&unknown, Some(&good), false), FileState::Different);
    }

    /// 2.0.0: apps are updated one by one, so the kept installer can carry a newer version of an app than the one
    /// installed. That is an update waiting, not damage; a damaged or newer program still is what it was.
    #[test]
    fn an_app_older_than_the_kept_installer_is_an_update_not_damage() {
        let carried_one = program((1, 10, 0), 0x22);
        let c = carried("plume.exe", &carried_one);
        assert_eq!(c.version.as_deref(), Some("1.10.0"));
        let old = program((1, 9, 0), 0x44);
        assert_eq!(classify(&c, Some(&old), false), FileState::Older);
        assert_eq!(classify(&c, Some(&old), true), FileState::Older);
        // cut or zeroed: damage, whatever its version said
        assert_eq!(classify(&c, Some(&old[..0x500]), false), FileState::Different);
        // the same version but other bytes: damage (or another build put there later)
        let same_version = program((1, 10, 0), 0x55);
        assert_eq!(classify(&c, Some(&same_version), false), FileState::Different);
        assert_eq!(classify(&c, Some(&same_version), true), FileState::Replaced);
        // newer than the installer's (a development build): as before
        let newer = program((1, 11, 0), 0x66);
        assert_eq!(classify(&c, Some(&newer), false), FileState::Different);
        // an installer that does not say its programs' versions (before 2.0.0): as before
        let silent = Carried { version: None, ..c.clone() };
        assert_eq!(classify(&silent, Some(&old), false), FileState::Different);
        // a damaged installer never says anything is fine
        let damaged = Carried { sha256: None, ..c.clone() };
        assert_eq!(classify(&damaged, Some(&old), false), FileState::Different);
        // the line: not a problem, and Repair everything leaves it alone
        let l = LineState::of(&[("plume.exe".into(), FileState::Older), ("WebView2Loader.dll".into(), FileState::Ok)]);
        assert_eq!(l, LineState::Older("plume.exe".into()));
        assert!(!l.problem());
        assert_eq!(l.kind(), "older");
        // a missing file still wins over it
        assert!(LineState::of(&[("plume.exe".into(), FileState::Older), ("WebView2Loader.dll".into(), FileState::Missing)]).problem());
        // the listing says each program's version; anything but a plain version is ignored
        let text = r#"{"version":"2.0.0","intact":true,"files":[{"name":"plume.exe","size":3,"sha256":"ab","version":"1.10.0"},{"name":"plume-fex.exe","size":3,"sha256":"ab","version":"<b>"},{"name":"a.ttf","size":3,"sha256":"ab"}]}"#;
        let l = Listing::parse(text).unwrap();
        assert_eq!(l.get("plume.exe").unwrap().version.as_deref(), Some("1.10.0"));
        assert_eq!((l.get("plume-fex.exe").unwrap().version.clone(), l.get("a.ttf").unwrap().version.clone()), (None, None));
    }

    #[test]
    fn comparing_a_folder_ignores_extra_files_and_reports_the_worst() {
        let dir = temp("compare");
        let (suite, fex, web, dll) = (program((1, 6, 0), 1), program((1, 6, 0), 2), program((1, 6, 0), 3), program((1, 6, 0), 4));
        let listing = Listing {
            version: "1.6.0".into(),
            intact: true,
            files: vec![carried("plume-suite.exe", &suite), carried("plume-fex.exe", &fex), carried("plume.exe", &web), carried("WebView2Loader.dll", &dll)],
        };
        std::fs::write(dir.join("plume-suite.exe"), &suite).unwrap();
        std::fs::write(dir.join("plume-fex.exe"), &fex[..100]).unwrap();
        std::fs::write(dir.join("plume.exe"), &web).unwrap();
        // extra files: never reported
        std::fs::write(dir.join("plume-fex.old"), b"old").unwrap();
        std::fs::write(dir.join("notes.txt"), b"mine").unwrap();
        let all = ["plume-suite.exe", "plume-fex.exe", "plume.exe", "WebView2Loader.dll", "notes.txt"];
        let got = compare(&dir, &all, &listing, None);
        assert_eq!(
            got,
            vec![
                ("plume-suite.exe".into(), FileState::Ok),
                ("plume-fex.exe".into(), FileState::Different),
                ("plume.exe".into(), FileState::Ok),
                ("WebView2Loader.dll".into(), FileState::Missing),
            ]
        );
        assert_eq!(LineState::of(&got[2..]), LineState::Missing("WebView2Loader.dll".into()));
        assert_eq!(LineState::of(&got[..1]), LineState::Ok);
        assert!(LineState::of(&got[..2]).problem());
        // a whole other build written after the kept installer: replaced, not a problem
        std::fs::write(dir.join("plume-fex.exe"), program((1, 7, 0), 9)).unwrap();
        let long_ago = SystemTime::now() - Duration::from_secs(3600);
        let got = compare(&dir, &["plume-fex.exe"], &listing, Some(long_ago));
        assert_eq!(got[0].1, FileState::Replaced);
        assert!(!LineState::of(&got).problem());
        // the same file, when the installer was written just now (an update a second ago): it is not a build put
        // there afterwards, so it is different
        assert_eq!(compare(&dir, &["plume-fex.exe"], &listing, Some(SystemTime::now()))[0].1, FileState::Different);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_previous_installer_is_kept_once_per_version_and_checked_before_it_runs() {
        let dir = temp("previous");
        let (setup, exe, record, work) =
            (dir.join("PlumeSetup.exe"), dir.join("PlumeSetup.previous.exe"), dir.join("data").join("previous.json"), dir.join("work"));
        // nothing kept yet: nothing to go back to
        assert_eq!(keep_previous_in(&setup, &exe, &record, "v1.6.1"), Ok(false));
        assert!(previous_in(&exe, &record).is_none());
        assert_eq!(verified_previous(&exe, &record, &work).unwrap_err(), BackError::None);
        let old = program((1, 6, 0), 5);
        std::fs::write(&setup, &old).unwrap();
        // the same version installed again, or an older one: the version before stays as it is
        assert_eq!(keep_previous_in(&setup, &exe, &record, "v1.6.0"), Ok(false));
        assert_eq!(keep_previous_in(&setup, &exe, &record, "1.5.9"), Ok(false));
        assert!(!exe.exists());
        // an update to 1.6.1: the 1.6.0 installer becomes the version before
        assert_eq!(keep_previous_in(&setup, &exe, &record, "v1.6.1"), Ok(true));
        assert_eq!(std::fs::read(&exe).unwrap(), old);
        assert_eq!(previous_in(&exe, &record), Some(Previous { version: "1.6.0".into(), intact: true }));
        let (copy, version) = verified_previous(&exe, &record, &work).unwrap();
        assert_eq!((std::fs::read(&copy).unwrap(), version.as_str()), (old.clone(), "1.6.0"));
        // one version back only: the next update keeps 1.6.1 in its place
        std::fs::write(&setup, program((1, 6, 1), 6)).unwrap();
        assert_eq!(keep_previous_in(&setup, &exe, &record, "v1.6.2"), Ok(true));
        assert_eq!(previous_in(&exe, &record).unwrap().version, "1.6.1");
        // changed since it was kept: never run
        let mut bad = std::fs::read(&exe).unwrap();
        bad[0x500] ^= 1;
        std::fs::write(&exe, &bad).unwrap();
        assert!(!previous_in(&exe, &record).unwrap().intact);
        assert_eq!(verified_previous(&exe, &record, &work).unwrap_err(), BackError::Tampered);
        // a record that lies about the version (another installer, hash rewritten): not run either
        let other = program((1, 4, 0), 7);
        std::fs::write(&exe, &other).unwrap();
        std::fs::write(&record, json!({ "version": "1.6.1", "sha256": plume_update::sha256_hex(&other) }).to_string()).unwrap();
        assert_eq!(verified_previous(&exe, &record, &work).unwrap_err(), BackError::Tampered);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn going_back_skips_the_newer_version() {
        let mut s = State { skipped: "1.5.5".into(), later: Some(("1.6.1".into(), 42)), seen: "1.6.1".into(), ..State::default() };
        mark_gone_back(&mut s, "1.6.1");
        assert_eq!(s.skipped, "1.6.1");
        assert_eq!(s.later, None);
        // the update found at start-up is not offered again, a newer one is
        assert!(!s.offers("1.6.1", 1_000_000) && s.offers("1.6.2", 1_000_000));
        // "v" or not, the same version
        let mut s = State { later: Some(("1.7.0".into(), 42)), ..State::default() };
        mark_gone_back(&mut s, "v1.6.1");
        assert_eq!((s.skipped.as_str(), s.later.is_some()), ("1.6.1", true));
        // once back, there is nothing new to show for the version installed
        assert!(!State { seen: "1.6.1".into(), ..State::default() }.unseen("1.6.0"));
    }

    /// Plume Suite went back, one app did not (its file was held): it worked. Plume Suite itself was not written:
    /// nothing is forgotten, and nothing is skipped.
    #[test]
    fn going_back_with_one_app_left_is_done_and_a_failed_one_changes_nothing() {
        let dir = temp("gone-back");
        let (exe, record, last) = (dir.join("PlumeSetup.previous.exe"), dir.join("previous.json"), dir.join("last-update.json"));
        let run = |suite: &str| {
            std::fs::write(&exe, b"kept").unwrap();
            std::fs::write(&record, b"{}").unwrap();
            // what the installer writes, then its code
            let text = json!({"format": 1, "version": "2.2.0", "finished": true, "time": 5, "apps": [
                {"key": "suite", "state": suite, "was": "2.3.0", "now": "2.2.0", "why": "in_use"},
                {"key": "cut", "state": "failed", "was": "2.3.0", "now": "2.2.0", "why": "in_use"}]});
            let r = crate::outcome::after_in(&last, || {
                std::fs::write(&last, text.to_string()).unwrap();
                Err("the installer failed (code 2)".into())
            });
            let mut marked = String::new();
            let r = gone_back(r, &exe, &record, |v| marked = v.into());
            (r.is_ok(), marked, exe.exists() || record.exists())
        };
        assert_eq!(run("updated"), (true, plume_update::SUITE_VERSION.to_string(), false));
        assert_eq!(run("failed"), (false, String::new(), true));
        assert!(exe.exists() && record.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Plume Web's program is gone and its shortcut is there: it has its line, as every other app.
    #[test]
    fn an_app_whose_shortcut_is_left_is_expected() {
        let menu = temp("menu");
        for app in ALL {
            assert!(!was_installed(app, &menu), "{}", app.name());
            std::fs::write(menu.join(app.shortcut()), b"x").unwrap();
            assert!(was_installed(app, &menu), "{}", app.name());
        }
        let _ = std::fs::remove_dir_all(&menu);
    }

    #[test]
    fn targets_name_their_files() {
        assert_eq!(Target::App(App::Web).files(), ["plume.exe", "WebView2Loader.dll"]);
        assert_eq!(Target::App(App::Music).files(), ["plume-music.exe", "WebView2Loader.dll"]);
        assert_eq!(Target::App(App::Fex).files(), ["plume-fex.exe"]);
        assert_eq!(Target::App(App::Boost).files(), ["plume-boost.exe"]);
        assert_eq!(Target::Suite.key(), Some("suite"));
        assert_eq!(Target::Entry.key(), None);
        assert!(Target::Shortcuts.files().is_empty());
        for app in ALL {
            assert_eq!(Target::App(app).key(), Some(app.key()));
        }
    }
}
