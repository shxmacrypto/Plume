//! What Plume Backup keeps between runs, in %LOCALAPPDATA%\Plume\Backup (PLUME_BACKUP_DIR for tests):
//! settings.json (the app's settings) and plans.json (the plans and how their last run went).

use crate::{
    engine::{Fail, Plan, Report},
    sys::data_dir,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{self, Write},
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// "system", or the code of a language of Plume ("en", "fr", "de"…; see `plume_ui::lang::ALL`).
    pub lang: String,
    /// "system", "dark", "light".
    pub theme: String,
    /// Closing the window leaves Plume Backup running near the clock, so the schedules keep working.
    pub background: bool,
    pub notify_ok: bool,
    pub notify_fail: bool,
    /// See `Loaded::Held`.
    #[serde(skip)]
    pub held: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { lang: "system".into(), theme: "system".into(), background: true, notify_ok: true, notify_fail: true, held: false }
    }
}

/// Whole and on the disk before it takes the place of the file that was there: a power cut leaves one or the other.
fn save_json<T: Serialize>(file: &Path, v: &T) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension("tmp");
    let b = serde_json::to_vec_pretty(v)?;
    let write = || {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&b)?;
        f.sync_all()
    };
    write().and_then(|_| std::fs::rename(&tmp, file)).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// What a file of the data folder gives.
enum Loaded<T> {
    Read(T),
    /// There is none, or it did not read as it should and is kept aside.
    None,
    /// It is there and cannot be read now (another program holds it): nothing may be written over it.
    Held,
}

/// Reads a file. One that does not read as it should is kept aside (`<name>.bad`) before the defaults replace it at
/// the next save: the plans in it are never written over.
fn read_once<T: for<'a> Deserialize<'a>>(file: &Path) -> Loaded<T> {
    let b = match std::fs::read(file) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Loaded::None,
        Err(_) => return Loaded::Held,
    };
    match serde_json::from_slice(&b) {
        Ok(v) => Loaded::Read(v),
        Err(_) if set_aside(file) => Loaded::None,
        Err(_) => Loaded::Held,
    }
}

/// The same at the start of the app: a file held by another program is asked for again for a while.
fn load_from<T: for<'a> Deserialize<'a>>(file: &Path, patience: Duration) -> Loaded<T> {
    let start = std::time::Instant::now();
    loop {
        match read_once(file) {
            Loaded::Held if start.elapsed() < patience => std::thread::sleep(Duration::from_millis(100)),
            r => return r,
        }
    }
}
const PATIENCE: Duration = Duration::from_secs(2);

/// Gives a file a name no other one has: `plans.json.bad`, then `plans.json.2.bad`… False: it stays where it is.
fn set_aside(file: &Path) -> bool {
    let name = |n: u32| {
        let mut p = file.as_os_str().to_owned();
        p.push(if n == 1 { ".bad".to_string() } else { format!(".{n}.bad") });
        PathBuf::from(p)
    };
    let Some(free) = (1..1000).map(name).find(|p| !p.exists()) else { return false };
    std::fs::rename(file, free).is_ok()
}

impl Settings {
    pub fn load() -> Settings {
        match load_from(&data_dir().join("settings.json"), PATIENCE) {
            Loaded::Read(s) => s,
            Loaded::None => Settings::default(),
            Loaded::Held => Settings { held: true, ..Default::default() },
        }
    }
    pub fn save(&mut self) {
        let file = data_dir().join("settings.json");
        // (the settings that could not be read are kept aside, not replaced)
        if self.held && file.exists() && !set_aside(&file) {
            return;
        }
        self.held = false;
        let _ = save_json(&file, self);
    }
}

/// How the last run of a plan went.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Last {
    pub time: u64,
    pub ok: bool,
    pub report: Report,
    /// Why it failed (see `fail_code`), empty when it worked.
    pub fail: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PlanState {
    /// Unix time of the last run that worked.
    pub last_ok: u64,
    /// Unix time of the last attempt.
    pub last_try: u64,
    pub last: Option<Last>,
    /// The plan got another destination, or more folders, since its last backup: that backup does not cover them.
    pub changed: bool,
    /// Unix time of the last message about a trouble that lasts: it is not said again at each try.
    pub told: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Store {
    pub plans: Vec<Plan>,
    pub states: BTreeMap<u64, PlanState>,
    /// plans.json is there and could not be read: these are not all the plans (see `take_back`).
    #[serde(skip)]
    pub held: bool,
}

impl PlanState {
    /// How a run that began at `start` and has just ended went. The wait before another try counts from its end: a
    /// backup stopped after an hour does not start again at once.
    pub fn record(&mut self, start: u64, end: u64, result: &Result<Report, Fail>) {
        let (ok, report, fail) = match result {
            Ok(r) => (true, r.clone(), String::new()),
            Err(f) => (false, Report::default(), fail_code(f)),
        };
        self.last_try = if ok { start } else { end };
        if ok {
            self.last_ok = start;
            self.changed = false;
        }
        self.last = Some(Last { time: start, ok, report, fail });
    }

    /// The plan is `new` now. What its last backup does not hold (another destination, a drive that took the place of the
    /// one that had it, a folder added) is due at once, and is not said to be backed up.
    pub fn edited(&mut self, old: &Plan, new: &Plan) {
        let key = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
        let moved = key(&old.dest) != key(&new.dest) || matches!((old.dest_serial, new.dest_serial), (Some(a), Some(b)) if a != b);
        let more = new.sources.iter().any(|s| !old.sources.iter().any(|o| key(o) == key(s)));
        if moved || more {
            self.changed = true;
            // (no wait either: the last try was for the plan as it was)
            self.last_try = 0;
        }
    }

    /// When the plan has run, if it ever worked: its copies have these dates (`engine::own_folder`).
    pub fn runs(&self) -> Vec<u64> {
        if self.last_ok == 0 {
            return Vec::new();
        }
        [self.last_ok, self.last_try].into_iter().chain(self.last.as_ref().map(|l| l.time)).filter(|t| *t > 0).collect()
    }
}

/// A date of `PlanState`, as the schedules count it. One in the future was written while the PC's clock was ahead: it
/// is no reason to wait for that day (a few minutes are only a clock put right).
pub fn past(t: u64, now: u64) -> u64 {
    if t > now + 300 { 0 } else { t }
}

impl Store {
    pub fn file() -> PathBuf {
        data_dir().join("plans.json")
    }
    pub fn load() -> Store {
        Store::load_from(&Store::file(), PATIENCE)
    }
    fn load_from(file: &Path, patience: Duration) -> Store {
        match load_from(file, patience) {
            Loaded::Read(s) => s,
            Loaded::None => Store::default(),
            Loaded::Held => Store { held: true, ..Default::default() },
        }
    }
    /// False: nothing is kept (disk full, or the plans that could not be read are still held by another program).
    pub fn save(&mut self) -> bool {
        let saved = self.save_to(&Store::file());
        crate::today::publish(self);
        saved
    }
    fn save_to(&mut self, file: &Path) -> bool {
        if self.held && !self.take_back(file) && !set_aside(file) {
            return false;
        }
        self.held = false;
        save_json(file, self).is_ok()
    }
    /// The plans that could not be read at the start, once they can be: they come back, with those made meanwhile.
    pub fn take_back(&mut self, file: &Path) -> bool {
        let old = match read_once::<Store>(file) {
            Loaded::Read(s) => s,
            Loaded::None => Store::default(),
            Loaded::Held => return false,
        };
        let new = std::mem::replace(self, old);
        self.plans.retain(|p| !new.plans.iter().any(|n| n.id == p.id));
        self.plans.extend(new.plans);
        self.states.extend(new.states);
        true
    }
    pub fn state(&self, id: u64) -> PlanState {
        self.states.get(&id).cloned().unwrap_or_default()
    }
    pub fn plan(&self, id: u64) -> Option<&Plan> {
        self.plans.iter().find(|p| p.id == id)
    }
}

/// A failure, as kept in plans.json.
pub fn fail_code(f: &Fail) -> String {
    match f {
        Fail::Stopped => "stopped".into(),
        Fail::NoSources => "no_sources".into(),
        Fail::NoDest => "no_dest".into(),
        Fail::DestMissing => "dest_missing".into(),
        Fail::SourceMissing(p) => format!("source_missing:{}", p.display()),
        Fail::Overlap => "overlap".into(),
        Fail::DestFull => "dest_full".into(),
        Fail::Link(p) => format!("link:{}", p.display()),
        Fail::OtherPc => "other_pc".into(),
        Fail::Locked => "locked".into(),
        Fail::Io(e) => format!("io:{e}"),
    }
}

pub fn fail_from(code: &str) -> Fail {
    match code.split_once(':') {
        Some(("source_missing", p)) => Fail::SourceMissing(PathBuf::from(p)),
        Some(("link", p)) => Fail::Link(PathBuf::from(p)),
        Some(("io", e)) => Fail::Io(e.to_string()),
        _ => match code {
            "stopped" => Fail::Stopped,
            "no_sources" => Fail::NoSources,
            "no_dest" => Fail::NoDest,
            "dest_missing" => Fail::DestMissing,
            "overlap" => Fail::Overlap,
            "dest_full" => Fail::DestFull,
            "other_pc" => Fail::OtherPc,
            "locked" => Fail::Locked,
            other => Fail::Io(other.to_string()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_round_trip() {
        for f in [
            Fail::Stopped,
            Fail::DestMissing,
            Fail::SourceMissing(PathBuf::from(r"C:\a:b")),
            Fail::Io("x: y".into()),
            Fail::DestFull,
            Fail::Overlap,
            Fail::OtherPc,
            Fail::Locked,
            Fail::Link(PathBuf::from(r"E:\Plume Backup\Docs\current")),
        ] {
            assert_eq!(fail_from(&fail_code(&f)), f);
        }
    }

    #[test]
    fn a_file_that_does_not_read_is_kept_aside() {
        let d = std::env::temp_dir().join(format!("plume-backup-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("plans.json");
        std::fs::write(&f, b"{\"plans\": [ broken").unwrap();
        let s = Store::load_from(&f, PATIENCE);
        assert!(s.plans.is_empty() && !s.held);
        assert!(!f.exists(), "the next save does not write over it");
        assert_eq!(std::fs::read(d.join("plans.json.bad")).unwrap(), b"{\"plans\": [ broken");
        // what a power cut can leave: zeros. The file kept before stays too
        std::fs::write(&f, [0u8; 64]).unwrap();
        assert!(Store::load_from(&f, PATIENCE).plans.is_empty());
        assert_eq!(std::fs::read(d.join("plans.json.bad")).unwrap(), b"{\"plans\": [ broken");
        assert_eq!(std::fs::read(d.join("plans.json.2.bad")).unwrap(), [0u8; 64]);
        let _ = std::fs::remove_dir_all(&d);
    }

    fn named(id: u64, name: &str) -> Plan {
        Plan { id, name: name.into(), ..Default::default() }
    }

    /// Another program holds plans.json when the app starts: that is not "no plans".
    #[test]
    fn plans_that_cannot_be_read_now_are_never_written_over() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = std::env::temp_dir().join(format!("plume-backup-held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let f = d.join("plans.json");
        // the first start: no file, no wait
        let start = std::time::Instant::now();
        let mut s = Store::load_from(&f, Duration::from_secs(20));
        assert!(!s.held && start.elapsed() < Duration::from_secs(5));
        s.plans = vec![named(1, "Photos"), named(2, "Documents")];
        s.states.insert(1, PlanState { last_ok: 5, last_try: 5, last: None, ..Default::default() });
        assert!(s.save_to(&f));
        let whole = std::fs::read(&f).unwrap();
        let hold = || std::fs::File::options().read(true).share_mode(0).open(&f).unwrap();

        let held = hold();
        let mut s = Store::load_from(&f, Duration::from_millis(200));
        assert!(s.held && s.plans.is_empty());
        s.plans.push(named(3, "Plume Boost settings"));
        assert!(!s.save_to(&f), "still held: it says that nothing is kept");
        drop(held);
        assert_eq!(std::fs::read(&f).unwrap(), whole);
        assert!(s.save_to(&f) && !s.held);
        let back = Store::load_from(&f, PATIENCE);
        assert_eq!(back.plans.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Photos", "Documents", "Plume Boost settings"]);
        assert_eq!(back.state(1).last_ok, 5);
        assert!(!d.join("plans.json.bad").exists());

        // released while the app waits for it
        let held = hold();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            drop(held);
        });
        assert_eq!(Store::load_from(&f, Duration::from_secs(20)).plans.len(), 3);
        t.join().unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_save_that_fails_leaves_the_file_and_says_so() {
        let d = std::env::temp_dir().join(format!("plume-backup-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let f = d.join("plans.json");
        let mut s = Store { plans: vec![named(1, "Photos")], ..Default::default() };
        assert!(s.save_to(&f));
        assert!(!f.with_extension("tmp").exists());
        // (the place of the temporary file is taken by a folder: it cannot be written)
        std::fs::create_dir(f.with_extension("tmp")).unwrap();
        s.plans.clear();
        assert!(!s.save_to(&f));
        assert_eq!(Store::load_from(&f, PATIENCE).plans.len(), 1);
        // on the disk before it takes the place of the one that was there
        let code = include_str!("settings.rs").split("#[cfg(test)]").next().unwrap();
        let body = &code[code.find("fn save_json").unwrap()..];
        assert!(body.find(".sync_all()").unwrap() < body.find("rename(").unwrap());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The wait after a failure counts from its end; a good backup has the date of its start.
    #[test]
    fn a_long_run_that_fails_waits_from_its_end() {
        use crate::{engine::Schedule, ui::is_due};
        let end = 1_800_000_000;
        let start = end - 40 * 60;
        let plan = Plan { schedule: Schedule::Hourly, ..Default::default() };
        let mut st = PlanState { last_ok: start - 7200, last_try: start - 7200, last: None, ..Default::default() };
        let mut good = st.clone();
        st.record(start, end, &Err(Fail::Stopped));
        assert_eq!((st.last_ok, st.last.as_ref().unwrap().time), (start - 7200, start));
        assert!(!is_due(&plan, &st, false, true, Some(true), end), "stopped: it does not start again at once");
        assert!(!is_due(&plan, &st, false, true, Some(true), end + 14 * 60));
        assert!(is_due(&plan, &st, false, true, Some(true), end + 15 * 60));
        good.record(start, end, &Ok(Report::default()));
        assert_eq!((good.last_ok, good.last_try), (start, start));
        assert!(!is_due(&plan, &good, false, true, Some(true), start + 3599));
        assert!(is_due(&plan, &good, false, true, Some(true), start + 3600));
        assert_eq!(good.runs(), [start; 3]);
        assert!(PlanState { last_try: 5, ..Default::default() }.runs().is_empty(), "it never worked");
    }

    #[test]
    fn plans_survive_a_round_trip() {
        let mut s = Store::default();
        s.plans.push(Plan { id: 7, name: "Docs".into(), sources: vec![PathBuf::from(r"C:\x")], ..Default::default() });
        s.states.insert(7, PlanState { last_ok: 5, last_try: 6, last: Some(Last { time: 6, ok: true, ..Default::default() }), ..Default::default() });
        let back: Store = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        // a file from an older version, with missing fields, still loads
        let old: Store = serde_json::from_str(r#"{"plans":[{"id":1,"name":"A"}]}"#).unwrap();
        assert_eq!(old.plans[0].keep_versions, 30);
    }
}
