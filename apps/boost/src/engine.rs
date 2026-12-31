//! Applying and undoing. Before anything changes, the value it had is written to the undo log (undo.json, saved after
//! every change), so every change can be put back: one tweak at a time, or all of them at once in reverse order.
//!
//! The log keeps one entry per change, in order. "Undo everything" walks it backwards, which restores exactly what the
//! PC had before Plume Boost, whatever was applied in between. Undoing a single tweak restores its own entries, unless
//! a later change touched the same setting: then the older value is handed to that later entry instead, so a later
//! "Undo everything" still ends at the original.

use crate::backend::{Fail, Hive, Res, Shared, Val, guids};
use crate::tweaks::{After, Needs, Op, TWEAKS, Tweak, by_id};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::PathBuf};

const DX_PATH: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
const DX_NAME: &str = "DirectXUserGlobalSettings";

/// What a setting was before a change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Before {
    /// `old` None: the value didn't exist (undo deletes it). A value of any other type is kept as [`Val::Raw`] (type
    /// and bytes), so undo writes back exactly what was there.
    Reg {
        hive: Hive,
        path: String,
        name: String,
        old: Option<Val>,
        /// The highest registry key the change had to create (`path` or a key above it), removed again by undo
        /// when it is empty. None: the key was there.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        made: Option<String>,
    },
    DxFlag {
        name: String,
        old: Option<String>,
        /// The whole DirectX settings value before the change, put back exactly when undo brings its names back.
        #[serde(default)]
        whole: Whole,
    },
    /// The plan that was active; `created`: a plan Plume Boost made (deleted again on undo).
    Plan {
        old: String,
        created: Option<String>,
    },
    Power {
        plan: String,
        setting: String,
        ac: bool,
        old: u32,
    },
    /// Windows 11's power mode, plugged in or on battery (one of [`guids::MODES`]).
    Mode {
        ac: bool,
        old: String,
    },
    Service {
        name: String,
        old: u32,
    },
    /// A graphics card's settings (all of them, as read before the change).
    Gpu {
        card: String,
        old: crate::gpu::Tuning,
    },
    /// Whether a power setting is shown in Windows' advanced power options.
    Attrib {
        setting: String,
        old: u32,
    },
}

/// The DirectX settings value (DirectXUserGlobalSettings) as a whole, before a change of one of its names.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Whole {
    /// Not known (a log written before Plume Boost kept it).
    #[default]
    Unknown,
    /// The value did not exist; `made`: the highest key the change had to create (see [`Before::Reg`]).
    Absent { made: Option<String> },
    /// The value exactly as it was: its type and bytes (an empty string, another type…).
    Was(Val),
}

/// The `name=value` pairs of a DirectX settings string, in order (spaces and empty pairs left out).
fn dx_pairs(s: &str) -> Vec<&str> {
    s.split(';').map(str::trim).filter(|p| !p.is_empty()).collect()
}

/// The DirectX settings string a stored value holds, read like [`Engine::dx_string`] reads it ("" when it isn't a
/// string).
fn dx_text(v: &Val) -> String {
    match crate::backend::Raw::from_val("", v).to_val() {
        Some(Val::Sz(s)) => s,
        _ => String::new(),
    }
}

/// `made` is `path` itself or a key above it.
fn key_at_or_above(made: &str, path: &str) -> bool {
    !made.is_empty()
        && path.len() >= made.len()
        && path.is_char_boundary(made.len())
        && path[..made.len()].eq_ignore_ascii_case(made)
        && (path.len() == made.len() || path.as_bytes()[made.len()] == b'\\')
}

/// The key above `path` ("a\b" → "a").
fn parent_key(path: &str) -> Option<&str> {
    path.rsplit_once('\\').map(|(p, _)| p)
}

impl Before {
    /// Two entries about the same setting have the same key.
    pub fn key(&self) -> String {
        match self {
            Before::Reg { hive, path, name, .. } => format!("reg|{}|{}|{}", hive.short(), path.to_lowercase(), name.to_lowercase()),
            Before::DxFlag { name, .. } => format!("dx|{}", name.to_lowercase()),
            Before::Plan { .. } => "plan".into(),
            Before::Power { plan, setting, ac, .. } => format!("power|{plan}|{setting}|{ac}"),
            Before::Mode { ac, .. } => format!("mode|{ac}"),
            Before::Service { name, .. } => format!("svc|{}", name.to_lowercase()),
            Before::Gpu { card, .. } => format!("gpu|{card}"),
            Before::Attrib { setting, .. } => format!("attrib|{setting}"),
        }
    }
    pub fn needs_admin(&self) -> bool {
        matches!(self, Before::Reg { hive: Hive::Machine, .. } | Before::Service { .. } | Before::Attrib { .. })
    }
    /// A short line for the Changes page: the setting and the value it will get back.
    pub fn describe(&self) -> String {
        let none = crate::i18n::tr("(not set)");
        match self {
            Before::Reg { hive, path, name, old, .. } => {
                format!("{}\\{}\\{} ← {}", hive.short(), path, name, old.as_ref().map(Val::show).unwrap_or(none.into()))
            }
            Before::DxFlag { name, old, .. } => format!("DirectX {name} ← {}", old.clone().unwrap_or(none.into())),
            Before::Plan { old, .. } => format!("{} ← {old}", crate::i18n::tr("Power plan")),
            Before::Power { setting, ac, old, .. } => {
                format!("{} ({}) ← {old}", setting_name(setting), supply_name(*ac))
            }
            Before::Mode { ac, old } => format!("{} ({}) ← {}", mode_title(), supply_name(*ac), mode_name(old)),
            Before::Service { name, old } => format!("{} {name} ← {}", crate::i18n::tr("Service"), start_name(*old)),
            Before::Gpu { card, old } => format!("{card} ← {}", old.describe()),
            Before::Attrib { setting, old } => format!(
                "{} ← {}",
                setting_name(setting),
                if *old == 0 {
                    crate::i18n::tf("shown in Windows' power options", "visible dans les options d'alimentation")
                } else {
                    crate::i18n::tf("hidden from Windows' power options", "masqué des options d'alimentation")
                }
            ),
        }
    }
}

// ── what Plume Boost may write back ─────────────────────────────────────────────────────────────────────────────
// undo.json and the snapshots live in the user's own folder, where any program of that user can edit them, and Undo
// runs as administrator. So nothing is written back unless the program itself could have changed it: the lists
// below are compiled in (the tweaks, current and retired, and the snapshot's own lists).

/// A registry value some tweak, the DirectX string or the sign-in value changes.
pub fn managed_reg(hive: Hive, path: &str, name: &str) -> bool {
    crate::tweaks::registry_values().iter().any(|(h, p, n)| *h == hive && p.eq_ignore_ascii_case(path) && n.eq_ignore_ascii_case(name))
}

/// A service some tweak changes.
pub fn managed_service(name: &str) -> bool {
    crate::snapshot::SERVICES.iter().any(|s| s.eq_ignore_ascii_case(name))
        || crate::tweaks::TWEAKS
            .iter()
            .chain(crate::tweaks::RETIRED.iter())
            .flat_map(|t| t.ops)
            .any(|op| matches!(op, Op::Service { name: n, .. } if n.eq_ignore_ascii_case(name)))
}

/// A service start type Plume Boost puts back: automatic, manual or disabled.
pub fn managed_start(start: u32) -> bool {
    (2..=4).contains(&start)
}

/// A name of the DirectX settings string some tweak changes.
fn managed_dx(name: &str) -> bool {
    crate::tweaks::TWEAKS
        .iter()
        .chain(crate::tweaks::RETIRED.iter())
        .flat_map(|t| t.ops)
        .any(|op| matches!(op, Op::DxFlag { name: n, .. } if n.eq_ignore_ascii_case(name)))
}

/// A processor setting Plume Boost changes (its visibility too when `attrib`).
pub fn managed_power(setting: &str, attrib: bool) -> bool {
    let list: &[&str] = if attrib { &crate::snapshot::ATTRIB_SETTINGS } else { &crate::snapshot::POWER_SETTINGS };
    list.iter().any(|s| s.eq_ignore_ascii_case(setting))
}

/// "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx", nothing else (a power plan).
pub fn is_guid(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36 && b.iter().enumerate().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { *c == b'-' } else { c.is_ascii_hexdigit() })
}

/// The words after a refused entry or change.
pub fn refused_text() -> &'static str {
    crate::i18n::tf("not put back: Plume Boost never changes this", "non remis : Plume Boost ne change jamais ceci")
}

impl Before {
    /// Whether Plume Boost itself could have written this entry (see [`managed_reg`]). Anything else found in the
    /// log is refused.
    pub fn trusted(&self) -> bool {
        let builtin = [guids::BALANCED, guids::HIGH, guids::POWER_SAVER, guids::ULTIMATE];
        match self {
            // a raw value only with a registry type Windows defines (REG_NONE 0 … REG_QWORD 11)
            // a key to remove only at or above the value's own key
            Before::Reg { hive, path, name, old, made } => {
                managed_reg(*hive, path, name)
                    && !matches!(old, Some(Val::Raw { ty, .. }) if *ty > 11)
                    && made.as_deref().is_none_or(|m| key_at_or_above(m, path))
            }
            Before::DxFlag { name, old, whole } => {
                managed_dx(name)
                    && old.as_deref().is_none_or(|v| !v.contains([';', '=']))
                    && match whole {
                        Whole::Unknown => true,
                        Whole::Absent { made } => made.as_deref().is_none_or(|m| key_at_or_above(m, DX_PATH)),
                        Whole::Was(v) => !matches!(v, Val::Raw { ty, .. } if *ty > 11),
                    }
            }
            Before::Plan { old, created } => {
                is_guid(old) && created.as_deref().is_none_or(|c| is_guid(c) && !builtin.iter().any(|b| b.eq_ignore_ascii_case(c)))
            }
            Before::Power { plan, setting, .. } => is_guid(plan) && managed_power(setting, false),
            Before::Mode { old, .. } => crate::backend::known_mode(old).is_some(),
            Before::Service { name, old } => managed_service(name) && managed_start(*old),
            // the card's own ranges are applied when it is put back
            Before::Gpu { .. } => true,
            Before::Attrib { setting, old } => managed_power(setting, true) && *old <= 2,
        }
    }
}

impl UndoLog {
    /// Takes out the entries Plume Boost never writes; returns them.
    pub fn take_untrusted(&mut self) -> Vec<Entry> {
        let (ok, bad): (Vec<Entry>, Vec<Entry>) = std::mem::take(&mut self.entries).into_iter().partition(|e| e.before.trusted());
        self.entries = ok;
        bad
    }
}

/// Windows 11's power mode, named so that it is not taken for the power plan.
pub fn mode_title() -> &'static str {
    crate::i18n::tf("Windows 11 power mode", "Mode d'alimentation de Windows 11")
}

/// The words of Windows' own Settings.
pub fn mode_name(guid: &str) -> &'static str {
    use crate::i18n::tf;
    match crate::backend::known_mode(guid) {
        Some(guids::MODE_EFFICIENCY) => tf("Best power efficiency", "Meilleure efficacité énergétique"),
        Some(guids::MODE_PERFORMANCE) => tf("Best performance", "Meilleures performances"),
        Some(_) => tf("Balanced", "Équilibré"),
        None => crate::i18n::tr("unknown"),
    }
}

pub fn supply_name(ac: bool) -> &'static str {
    if ac { crate::i18n::tr("plugged in") } else { crate::i18n::tr("on battery") }
}

pub fn setting_name(guid: &str) -> &'static str {
    use crate::i18n::tr;
    match guid {
        guids::PROC_MIN => tr("Minimum processor state"),
        guids::PROC_MAX => tr("Maximum processor state"),
        guids::BOOST_MODE => tr("Processor boost mode"),
        guids::EPP => crate::i18n::tf("Energy performance preference", "Préférence performances / énergie"),
        guids::PARK_MIN => crate::i18n::tf("Core parking: minimum cores", "Parcage des cœurs : cœurs minimum"),
        guids::PROC_MIN_1 | guids::PROC_MIN_2 => crate::i18n::tf("Minimum processor state (fast cores)", "État minimal du processeur (cœurs rapides)"),
        guids::PROC_MAX_1 | guids::PROC_MAX_2 => crate::i18n::tf("Maximum processor state (fast cores)", "État maximal du processeur (cœurs rapides)"),
        guids::EPP_1 | guids::EPP_2 => crate::i18n::tf("Energy performance preference (fast cores)", "Préférence performances / énergie (cœurs rapides)"),
        guids::PARK_MIN_1 => crate::i18n::tf("Core parking: minimum cores (fast cores)", "Parcage des cœurs : cœurs minimum (cœurs rapides)"),
        _ => tr("Power setting"),
    }
}

pub fn start_name(s: u32) -> &'static str {
    use crate::i18n::tr;
    match s {
        2 => tr("Automatic"),
        3 => tr("Manual"),
        4 => tr("Disabled"),
        _ => tr("Other"),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// The tweak's id, or "cpu" for the Processor page's own choices.
    pub tweak: String,
    /// Seconds since 1970.
    pub when: u64,
    pub before: Before,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UndoLog {
    pub entries: Vec<Entry>,
    /// Restore points Plume Boost created (time, name).
    pub restore_points: Vec<(u64, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    On,
    Off,
    /// Some of its settings are as Plume Boost would set them, not all.
    Partly,
    /// The PC doesn't have what it needs.
    Unavailable,
}

/// What a batch did.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub applied: Vec<&'static str>,
    pub already: Vec<&'static str>,
    pub failed: Vec<(&'static str, Fail)>,
    pub after: Option<After>,
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn now_f64() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// The `name=value;` pairs of the DirectX settings string.
pub fn dx_get(s: &str, name: &str) -> Option<String> {
    s.split(';').filter_map(|p| p.split_once('=')).find(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string())
}

/// The string with `name` set to `val` (or removed when None), other pairs kept in their order.
pub fn dx_put(s: &str, name: &str, val: Option<&str>) -> String {
    let mut out = String::new();
    let mut done = false;
    for p in s.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        match p.split_once('=') {
            Some((k, _)) if k.trim().eq_ignore_ascii_case(name) => {
                if let Some(v) = val
                    && !done
                {
                    out.push_str(&format!("{name}={v};"));
                }
                done = true;
            }
            _ => out.push_str(&format!("{p};")),
        }
    }
    if !done && let Some(v) = val {
        out.push_str(&format!("{name}={v};"));
    }
    out
}

/// A part this tweak got in a later version: missing on a PC where the tweak was applied before, though nothing undid it.
fn added_later(op: &Op) -> bool {
    matches!(op, Op::Reg { name: "WaitForIdleState", .. })
}

/// The key (see [`Before::key`]) of what an operation changes; a processor setting without its plan.
fn op_key(op: &Op) -> String {
    match *op {
        Op::Reg { hive, path, name, .. } => format!("reg|{}|{}|{}", hive.short(), path.to_lowercase(), name.to_lowercase()),
        Op::DxFlag { name, .. } => format!("dx|{}", name.to_lowercase()),
        Op::Plan(_) => "plan".into(),
        Op::Power { setting, ac, .. } => format!("power||{setting}|{ac}"),
        Op::Service { name, .. } => format!("svc|{}", name.to_lowercase()),
    }
}

/// "power|<plan>|<setting>|<ac>" without its plan.
fn power_key(key: &str) -> Option<&str> {
    key.strip_prefix("power|")?.split_once('|').map(|(_, rest)| rest)
}

pub struct Engine {
    pub be: Shared,
    pub log: UndoLog,
    file: Option<PathBuf>,
    /// The user accepted Intel's overclocking waiver (Settings): needed before an Arc card is changed.
    pub waiver_ok: bool,
    /// Entries of the log (or of a snapshot's log) that Plume Boost never writes: left out, never put back.
    pub refused: Vec<Entry>,
    /// The undo.json found unreadable at start, kept aside under this name (a new log was started).
    pub bad_log: Option<PathBuf>,
    /// undo.json is unreadable and could not be kept aside: it is never written, so nothing can change.
    pub locked: bool,
    /// What an undo did differently from the log and the person should know (taken by the window after an undo).
    pub notices: Vec<String>,
}

/// Before a card gets back settings it had, or its stock ones: a program that runs anew may have to tell Intel's driver
/// again that its waiver was accepted (the other makers have none). What the driver then says to the change itself is
/// what counts.
pub fn going_back(be: &Shared, card: &str) {
    if be.gpus().iter().any(|c| c.id == card && c.needs_waiver) {
        let _ = be.gpu_waiver(card);
    }
}

/// The error when an Intel card is changed before its waiver was accepted.
pub const NO_WAIVER: &str = "waiver";

/// The error when the old value could not be saved.
fn save_failed() -> Fail {
    let text = crate::i18n::tf(
        "Plume Boost could not save its undo list, so nothing was changed.",
        "Plume Boost n'a pas pu enregistrer sa liste d'annulation, donc rien n'a été changé.",
    );
    Fail::Other(text.into())
}

/// The error when a change was refused half-way (`why`) and what it had already done could not be put back.
fn half_done(why: &Fail) -> Fail {
    let text = crate::i18n::tf(
        "{} Part of it was already done and could not be put back: undo it from Changes.",
        "{} Une partie était déjà faite et n'a pas pu être remise : annulez-la depuis Changements.",
    );
    Fail::Other(crate::i18n::fill(text, &[&why.text()]))
}

/// A new GUID for a power plan, written to the undo list before the plan is made.
fn new_guid() -> String {
    let g = unsafe { windows::Win32::System::Com::CoCreateGuid() }.unwrap_or_default();
    format!("{g:?}").to_lowercase()
}

/// The maker and the model of a card's id ("nvidia-1-rtx4070" → "nvidia", "rtx4070"): the number between them is the
/// slot, which changes when the card moves.
fn card_model(id: &str) -> Option<(&str, &str)> {
    let (maker, rest) = id.split_once('-')?;
    Some((maker, rest.split_once('-')?.1))
}

/// The names an unreadable file ("undo" for undo.json) is kept under, in the order they are used.
fn aside_names(of: &str) -> impl DoubleEndedIterator<Item = String> {
    (1..100).map(move |n| if n == 1 { format!("{of}.bad.json") } else { format!("{of}.bad ({n}).json") })
}

/// The unreadable undo lists kept aside in `dir` (names).
pub fn kept_aside(dir: &std::path::Path) -> Vec<String> {
    aside_names("undo").filter(|n| dir.join(n).is_file()).collect()
}

/// The last undo list kept aside in `dir` that the person was not told about (`told`: see
/// [`crate::settings::Settings::told_logs`]): a run without a window may have moved it.
pub fn untold_log(dir: &std::path::Path, told: &[String]) -> Option<PathBuf> {
    kept_aside(dir).iter().rev().find(|n| !told.contains(n)).map(|n| dir.join(n))
}

/// Renames `f` (undo.json) to a free "undo.bad.json" ("undo.bad (2).json"…) next to it. None if it couldn't be moved.
pub fn keep_aside(f: &std::path::Path) -> Option<PathBuf> {
    for name in aside_names(&f.file_stem()?.to_string_lossy()) {
        let to = f.with_file_name(name);
        if std::fs::symlink_metadata(&to).is_ok() {
            continue;
        }
        return std::fs::rename(f, &to).ok().map(|_| to);
    }
    None
}

impl Engine {
    /// The engine with the log saved in `dir` (None: kept in memory only, for unit tests).
    pub fn new(be: Shared, dir: Option<PathBuf>) -> Engine {
        let file = dir.map(|d| d.join("undo.json"));
        let (mut log, mut bad_log, mut locked) = (UndoLog::default(), None, false);
        if let Some(f) = &file {
            match std::fs::read(f).map(|b| serde_json::from_slice::<UndoLog>(&b)) {
                Ok(Ok(l)) => log = l,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                // there but unreadable or damaged: never taken for an empty log, never written over
                _ => match keep_aside(f) {
                    Some(p) => bad_log = Some(p),
                    None => locked = true,
                },
            }
        }
        let refused = log.take_untrusted();
        if !refused.is_empty()
            && let Some(f) = &file
        {
            // kept as found, for whoever wants to see what was there
            let _ = std::fs::copy(f, f.with_file_name("undo.refused.json"));
        }
        Engine { be, log, file, waiver_ok: false, refused, bad_log, locked, notices: Vec::new() }
    }

    /// Writes the log: on the disk when this returns (see [`crate::settings::put`]). An error when it could not be
    /// written: callers that are about to change a setting then don't.
    fn save(&self) -> Res {
        let Some(f) = &self.file else { return Ok(()) };
        if self.locked {
            return Err(save_failed());
        }
        let b = serde_json::to_vec_pretty(&self.log).map_err(|_| save_failed())?;
        crate::settings::put(f, &b, true).map_err(|_| save_failed())
    }

    // ── reading ──────────────────────────────────────────────────────────────────────────────────────────────────

    fn dx_string(&self) -> String {
        match self.be.reg_get(Hive::User, DX_PATH, DX_NAME) {
            Some(Val::Sz(s)) => s,
            _ => String::new(),
        }
    }

    /// A registry value as the undo log keeps it: exactly its type and bytes (see [`Val::exact`]), None only when it
    /// doesn't exist. An error when it can't be read: then nothing changes.
    fn old_reg(&self, hive: Hive, path: &str, name: &str) -> Res<Option<Val>> {
        Ok(self.be.reg_get_raw(hive, path, name)?.map(|r| Val::exact(r.ty, &r.data)))
    }

    /// The highest key of `path` that doesn't exist (writing a value there creates it and the keys below), None
    /// when `path` exists. An error when that can't be known: then nothing changes.
    fn missing_key(&self, hive: Hive, path: &str) -> Res<Option<String>> {
        let mut at = 0;
        loop {
            let end = path[at..].find('\\').map_or(path.len(), |i| at + i);
            if !self.be.reg_key_exists(hive, &path[..end])? {
                return Ok(Some(path[..end].to_string()));
            }
            if end == path.len() {
                return Ok(None);
            }
            at = end + 1;
        }
    }

    /// After a value that didn't exist was deleted again: the keys the change made (`made`, the highest), from
    /// `path` up, each one only while it is empty.
    fn remove_made_keys(&self, hive: Hive, path: &str, made: &str) -> Res {
        let mut p = path;
        while self.be.reg_del_key_if_empty(hive, p)? && p.len() > made.len() {
            let Some(up) = parent_key(p) else { break };
            p = up;
        }
        Ok(())
    }

    /// The plan `src` is active (the GUID itself, or Plume Boost's copy of a hidden template, found by name).
    fn plan_is_active(&self, src: &str) -> bool {
        let Some(active) = self.be.active_plan() else { return false };
        if active == src {
            return true;
        }
        // a built-in plan that is in the list is the only one that counts; a hidden one (High performance on many
        // laptops) is used through Plume Boost's copy, found by name like find_plan does
        let builtin = [guids::BALANCED, guids::HIGH, guids::POWER_SAVER].contains(&src);
        let listed = builtin && self.be.plans().iter().any(|p| p.guid == src);
        !listed && self.be.plan_name(src).is_some_and(|n| self.be.plan_name(&active).as_deref() == Some(n.as_str()))
    }

    /// An existing plan that is `src` or a copy of it.
    fn find_plan(&self, src: &str) -> Option<String> {
        let plans = self.be.plans();
        if plans.iter().any(|p| p.guid == src) {
            return Some(src.to_string());
        }
        let name = self.be.plan_name(src)?;
        plans.into_iter().find(|p| p.name == name).map(|p| p.guid)
    }

    pub fn available(&self, t: &Tweak) -> bool {
        match t.needs {
            Needs::Nothing => true,
            Needs::Battery => self.be.has_battery(),
            Needs::Hibernation => self.be.reg_get(Hive::Machine, r"SYSTEM\CurrentControlSet\Control\Power", "HibernateEnabled") != Some(Val::Dword(0)),
            Needs::Plan(g) => self.find_plan(g).is_some() || self.be.plan_name(g).is_some(),
        }
    }

    fn op_done(&self, op: &Op) -> bool {
        match *op {
            Op::Reg { hive, path, name, val, absent } => {
                let cur = self.be.reg_get(hive, path, name).or(absent.map(|a| a.val()));
                cur == Some(val.val())
            }
            Op::DxFlag { name, val } => dx_get(&self.dx_string(), name).as_deref() == Some(val),
            Op::Plan(src) => self.plan_is_active(src),
            Op::Power { setting, ac, val } => self.be.active_plan().and_then(|p| self.be.power_get(&p, guids::SUB_PROCESSOR, setting, ac)) == Some(val),
            Op::Service { name, start } => self.be.service_start(name) == Some(start),
        }
    }

    pub fn status(&self, t: &Tweak) -> Status {
        if !self.available(t) {
            return Status::Unavailable;
        }
        let done = t.ops.iter().filter(|o| self.op_done(o)).count();
        if done == t.ops.len() {
            Status::On
        } else if done == 0 {
            Status::Off
        } else {
            Status::Partly
        }
    }

    // ── changing ─────────────────────────────────────────────────────────────────────────────────────────────────

    /// Logs the value a setting had and saves the log (before the setting changes). False when it was already logged
    /// for this tweak (nothing added). An error, and nothing added, when the log could not be saved.
    fn record(&mut self, tweak: &str, before: Before) -> Res<bool> {
        // the same tweak changing the same setting again (a second click on the Processor page): the first value
        // is the one to restore (a plan about to be made is always written down: only its entry knows it)
        let key = before.key();
        if let Some(last) = self.log.entries.iter().rev().find(|e| e.before.key() == key)
            && last.tweak == tweak
            && !matches!(before, Before::Plan { created: Some(_), .. })
        {
            return Ok(false);
        }
        self.log.entries.push(Entry { tweak: tweak.into(), when: now(), before });
        if let Err(e) = self.save() {
            self.log.entries.pop();
            return Err(e);
        }
        Ok(true)
    }

    /// Saves the old value first (see [`Engine::record`]), then makes the change. Whether an entry was added.
    /// A change that fails may have done a part of its work (a graphics driver takes the clocks, then refuses the
    /// power limit): the old value is put back, and the entry goes only once the setting is as it was.
    fn change_logged(&mut self, tweak: &str, before: Before, change: impl FnOnce(&Shared) -> Res) -> Res<bool> {
        let logged = self.record(tweak, before.clone())?;
        let be = self.be.clone();
        let Err(e) = change(&be) else { return Ok(logged) };
        if !self.is_still(&before) {
            let _ = self.restore(&before);
            if !self.is_still(&before) {
                return Err(half_done(&e));
            }
        }
        if logged {
            self.log.entries.pop();
            let _ = self.save();
        }
        Err(e)
    }

    /// The setting is now what the entry says it was.
    fn is_still(&self, b: &Before) -> bool {
        match b {
            Before::Reg { hive, path, name, old, .. } => self.old_reg(*hive, path, name).as_ref() == Ok(old),
            Before::DxFlag { name, old, whole } => match whole {
                Whole::Unknown => dx_get(&self.dx_string(), name) == *old,
                Whole::Absent { .. } => self.old_reg(Hive::User, DX_PATH, DX_NAME) == Ok(None),
                Whole::Was(v) => self.old_reg(Hive::User, DX_PATH, DX_NAME).as_ref() == Ok(&Some(v.clone())),
            },
            Before::Plan { old, created } => {
                self.be.active_plan().as_ref() == Some(old) && created.as_ref().is_none_or(|c| !self.be.plans().iter().any(|p| &p.guid == c))
            }
            Before::Power { plan, setting, ac, old } => self.be.power_get(plan, guids::SUB_PROCESSOR, setting, *ac) == Some(*old),
            Before::Mode { ac, old } => self.be.power_mode(*ac) == Some(old.as_str()),
            Before::Service { name, old } => self.be.service_start(name) == Some(*old),
            Before::Gpu { card, old } => self.be.gpu_get(card).as_ref() == Some(old),
            Before::Attrib { setting, old } => self.be.power_attrib(guids::SUB_PROCESSOR, setting) == Some(*old),
        }
    }

    /// The card an entry speaks of: itself, or the only one of the same maker and model (it was moved to another slot).
    fn card_now(&self, id: &str) -> Option<crate::gpu::Card> {
        let cards = self.be.gpus();
        if let Some(c) = cards.iter().find(|c| c.id == id) {
            return Some(c.clone());
        }
        let mut same = cards.into_iter().filter(|c| card_model(&c.id).is_some_and(|m| Some(m) == card_model(id)));
        let one = same.next();
        if same.next().is_some() { None } else { one }
    }

    fn apply_op(&mut self, tweak: &str, op: &Op) -> Res {
        let be = self.be.clone();
        match *op {
            Op::Reg { hive, path, name, val, .. } => {
                let old = self.old_reg(hive, path, name)?;
                let new = val.val();
                if old.as_ref() == Some(&new) {
                    return Ok(());
                }
                let made = if old.is_none() { self.missing_key(hive, path)? } else { None };
                self.change_logged(tweak, Before::Reg { hive, path: path.into(), name: name.into(), old, made }, |be| be.reg_set(hive, path, name, &new))?;
            }
            Op::DxFlag { name, val } => {
                let cur = self.dx_string();
                let old = dx_get(&cur, name);
                if old.as_deref() == Some(val) {
                    return Ok(());
                }
                let whole = match self.old_reg(Hive::User, DX_PATH, DX_NAME)? {
                    Some(v) => Whole::Was(v),
                    None => Whole::Absent { made: self.missing_key(Hive::User, DX_PATH)? },
                };
                let new = Val::Sz(dx_put(&cur, name, Some(val)));
                self.change_logged(tweak, Before::DxFlag { name: name.into(), old, whole }, |be| be.reg_set(Hive::User, DX_PATH, DX_NAME, &new))?;
            }
            Op::Plan(src) => {
                if self.plan_is_active(src) {
                    return Ok(());
                }
                let old = be.active_plan().ok_or_else(|| Fail::Other("no active power plan".into()))?;
                // (a copy gets its GUID here: it is in the undo list before the plan exists)
                let (guid, created) = match self.find_plan(src) {
                    Some(g) => (g, None),
                    None => {
                        let g = new_guid();
                        (g.clone(), Some(g))
                    }
                };
                self.change_logged(tweak, Before::Plan { old, created: created.clone() }, |be| {
                    if let Some(c) = &created {
                        be.duplicate_plan(src, c)?;
                    }
                    be.set_active_plan(&guid)
                })?;
            }
            Op::Power { setting, ac, val } => {
                let plan = be.active_plan().ok_or_else(|| Fail::Other("no active power plan".into()))?;
                self.set_power_on(tweak, &plan, setting, ac, val)?;
            }
            Op::Service { name, start } => {
                let old = be.service_start(name).ok_or(Fail::Missing)?;
                if old == start {
                    return Ok(());
                }
                self.change_logged(tweak, Before::Service { name: name.into(), old }, |be| be.set_service_start(name, start))?;
            }
        }
        Ok(())
    }

    fn set_power_on(&mut self, tweak: &str, plan: &str, setting: &str, ac: bool, val: u32) -> Res {
        let old = self.be.power_get(plan, guids::SUB_PROCESSOR, setting, ac).ok_or(Fail::Missing)?;
        if old == val {
            return Ok(());
        }
        self.change_logged(tweak, Before::Power { plan: plan.into(), setting: setting.into(), ac, old }, |be| {
            be.power_set(plan, guids::SUB_PROCESSOR, setting, ac, val)
        })?;
        Ok(())
    }

    /// A processor setting of the active plan, chosen on the Processor page (kept in the log as "cpu").
    /// On a processor with several kinds of cores, for all of them: all or none.
    pub fn set_power(&mut self, setting: &'static str, ac: bool, val: u32) -> Res {
        let plan = self.be.active_plan().ok_or_else(|| Fail::Other("no active power plan".into()))?;
        let mark = self.log.entries.len();
        let mut done: Vec<(&'static str, u32)> = Vec::new();
        for (i, s) in guids::for_classes(setting, self.be.core_classes()).into_iter().enumerate() {
            let Some(cur) = self.be.power_get(&plan, guids::SUB_PROCESSOR, s, ac) else {
                // (an older Windows doesn't know the faster cores' own setting: the first one is then for all)
                if i == 0 { return Err(Fail::Missing) } else { continue }
            };
            if let Err(e) = self.set_power_on("cpu", &plan, s, ac, val) {
                let back = done.iter().all(|(s, v)| self.be.power_set(&plan, guids::SUB_PROCESSOR, s, ac, *v).is_ok());
                if back {
                    self.log.entries.truncate(mark);
                    let _ = self.save();
                }
                return Err(e);
            }
            done.push((s, cur));
        }
        Ok(())
    }

    /// Windows 11's power mode, chosen on the Processor page (kept in the log as "cpu").
    pub fn set_mode(&mut self, ac: bool, mode: &'static str) -> Res {
        let old = self.be.power_mode(ac).ok_or(Fail::Missing)?;
        if old == mode {
            return Ok(());
        }
        self.change_logged("cpu", Before::Mode { ac, old: old.into() }, |be| be.set_power_mode(ac, mode))?;
        Ok(())
    }

    /// The tweaks among `ids` that need administrator rights and are not on yet.
    pub fn admin_needed(&self, ids: &[&str]) -> Vec<&'static str> {
        ids.iter().filter_map(|id| by_id(id)).filter(|t| t.needs_admin() && self.status(t) != Status::On).map(|t| t.id).collect()
    }

    /// Applies the ticked tweaks: power plans first (other power settings then go to the new plan), skipping those
    /// already on or unavailable. A tweak that fails halfway is put back whole; what can't be put back stays in the log.
    pub fn apply(&mut self, ids: &[&str]) -> Report {
        let mut list: Vec<&'static Tweak> = TWEAKS.iter().filter(|t| ids.contains(&t.id)).collect();
        // one plan only: the last ticked of the group wins
        let plans: Vec<&'static str> = list.iter().filter(|t| t.group == Some("plan")).map(|t| t.id).collect();
        if plans.len() > 1 {
            let keep = plans[plans.len() - 1];
            list.retain(|t| t.group != Some("plan") || t.id == keep);
        }
        list.sort_by_key(|t| if t.group == Some("plan") { 0 } else { 1 });
        let mut r = Report::default();
        for t in list {
            match self.status(t) {
                Status::On => {
                    r.already.push(t.id);
                    continue;
                }
                Status::Unavailable => {
                    r.failed.push((t.id, Fail::Missing));
                    continue;
                }
                _ => {}
            }
            let mut err = None;
            let mark = self.log.entries.len();
            for op in t.ops {
                if let Err(e) = self.apply_op(t.id, op) {
                    err = Some(e);
                    break;
                }
            }
            match err {
                Some(e) => {
                    self.put_back_from(mark);
                    r.failed.push((t.id, e));
                }
                None => {
                    r.applied.push(t.id);
                    r.after = r.after.max(Some(t.after));
                }
            }
        }
        if r.after == Some(After::Now) {
            r.after = None;
        }
        r
    }

    /// Puts back the newest entries, down to `mark`.
    fn put_back_from(&mut self, mark: usize) {
        for i in (mark..self.log.entries.len()).rev() {
            let b = self.log.entries[i].before.clone();
            if self.restore(&b).is_ok() {
                self.take_entry(i);
            }
        }
        let _ = self.save();
    }

    /// The tweaks Plume Boost turned on and that are not in place any more: Windows (an update) or another program
    /// changed them. A setting that another tweak took over since is not counted.
    pub fn drifted(&self) -> Vec<&'static str> {
        let last = |key: &str| {
            self.log.entries.iter().rev().find(|e| e.before.key() == key || (key.starts_with("power|") && power_key(&e.before.key()) == power_key(key)))
        };
        TWEAKS
            .iter()
            .filter(|t| self.log.entries.iter().any(|e| e.tweak == t.id) && self.available(t))
            .filter(|t| t.ops.iter().any(|op| !self.op_done(op) && last(&op_key(op)).map_or(!added_later(op), |e| e.tweak == t.id)))
            .map(|t| t.id)
            .collect()
    }

    /// The power plans Plume Boost made (they are deleted when the change that made them is undone).
    pub fn made_plans(&self) -> Vec<String> {
        self.log.entries.iter().filter_map(|e| if let Before::Plan { created, .. } = &e.before { created.clone() } else { None }).collect()
    }

    /// Puts one entry back. Ok(Some(text)): done, but not exactly as the log said (the person is told).
    fn restore(&self, b: &Before) -> Res<Option<String>> {
        let be = &self.be;
        if !b.trusted() {
            return Err(Fail::Other(format!("{}: {}", b.describe(), refused_text())));
        }
        let mut said = None;
        let r = match b {
            Before::Reg { hive, path, name, old, made } => match old {
                Some(v) => be.reg_set(*hive, path, name, v),
                None => be.reg_del(*hive, path, name).and_then(|_| match made {
                    Some(m) => self.remove_made_keys(*hive, path, m),
                    None => Ok(()),
                }),
            },
            Before::DxFlag { name, old, whole } => {
                let s = dx_put(&self.dx_string(), name, old.as_deref());
                match whole {
                    // the names are back as they were before this change: the value exactly as it was then (an empty
                    // string, another type, no value and no key at all)
                    Whole::Absent { made } if s.is_empty() => be.reg_del(Hive::User, DX_PATH, DX_NAME).and_then(|_| match made {
                        Some(m) => self.remove_made_keys(Hive::User, DX_PATH, m),
                        None => Ok(()),
                    }),
                    Whole::Was(v) if dx_pairs(&s) == dx_pairs(&dx_text(v)) => be.reg_set(Hive::User, DX_PATH, DX_NAME, v),
                    _ if s.is_empty() => be.reg_del(Hive::User, DX_PATH, DX_NAME),
                    _ => be.reg_set(Hive::User, DX_PATH, DX_NAME, &Val::Sz(s)),
                }
            }
            Before::Plan { old, created } => {
                if let Err(e) = be.set_active_plan(old) {
                    // the plan used before was deleted since: Balanced (or another plan that is there) instead
                    let plans = be.plans();
                    if plans.iter().any(|p| p.guid.eq_ignore_ascii_case(old)) {
                        return Err(e);
                    }
                    let instead = plans
                        .iter()
                        .find(|p| p.guid == guids::BALANCED)
                        .or_else(|| plans.iter().find(|p| created.as_deref().is_none_or(|c| !p.guid.eq_ignore_ascii_case(c))))
                        .ok_or(e)?;
                    be.set_active_plan(&instead.guid)?;
                    said = Some(crate::i18n::fill(
                        crate::i18n::tf(
                            "The power plan used before no longer exists: {} is active instead.",
                            "Le mode d'alimentation utilisé avant n'existe plus : {} est actif à la place.",
                        ),
                        &[&instead.name],
                    ));
                }
                match created {
                    // (it may never have been made: the PC stopped just after it was written down)
                    Some(c) if be.plans().iter().any(|p| p.guid.eq_ignore_ascii_case(c)) => be.delete_plan(c),
                    _ => Ok(()),
                }
            }
            Before::Power { plan, setting, ac, old } => {
                if !be.plans().iter().any(|p| &p.guid == plan) {
                    return Ok(None); // the plan is gone (deleted with its copy): nothing left to restore
                }
                be.power_set(plan, guids::SUB_PROCESSOR, setting, *ac, *old)
            }
            Before::Mode { ac, old } => be.set_power_mode(*ac, old),
            Before::Service { name, old } => be.set_service_start(name, *old),
            Before::Gpu { card, old } => {
                // never beyond what the card's driver allows, whatever the log says
                let Some(c) = self.card_now(card) else {
                    // another card is in the PC now: its driver knows nothing of the old one's settings
                    return Ok(Some(crate::i18n::fill(
                        crate::i18n::tf(
                            "The graphics card {} is no longer in this PC: there was nothing to put back on it.",
                            "La carte graphique {} n'est plus dans ce PC : il n'y avait rien à y remettre.",
                        ),
                        &[card],
                    )));
                };
                if !c.caps.tunable() {
                    return Err(Fail::Missing); // it is there, its driver is not (being updated…): later
                }
                going_back(be, &c.id);
                be.gpu_set(&c.id, &c.caps.clamp(old))
            }
            Before::Attrib { setting, old } => be.set_power_attrib(guids::SUB_PROCESSOR, setting, *old),
        };
        r.map(|_| said)
    }

    /// Takes entry `i` out of the log. The DirectX value as it was before Plume Boost's first change of it is kept by
    /// the oldest DirectX entry: when that one goes, the next one keeps it.
    fn take_entry(&mut self, i: usize) {
        let e = self.log.entries.remove(i);
        if let Before::DxFlag { whole, .. } = e.before
            && whole != Whole::Unknown
            && !self.log.entries[..i].iter().any(|x| matches!(x.before, Before::DxFlag { .. }))
            && let Some(Before::DxFlag { whole: w, .. }) = self.log.entries[i..].iter_mut().map(|x| &mut x.before).find(|b| matches!(b, Before::DxFlag { .. }))
        {
            *w = whole;
        }
    }

    /// Entry `j` could not be put back, then an older entry of the same setting (`older`) was: the setting is as it
    /// was before Plume Boost, so entry `j` has nothing left to undo, except a plan copy it made: deleted now (it is
    /// no longer the active plan). If that fails, entry `j` stays for it, and the error is returned.
    fn settle(&mut self, j: usize, older: &Before) -> Res {
        if let (Before::Plan { created: Some(c2), .. }, Before::Plan { created: c1, .. }) = (&self.log.entries[j].before, older)
            && c1.as_ref() != Some(c2)
            && self.be.plans().iter().any(|p| &p.guid == c2)
        {
            let c2 = c2.clone();
            if let Err(e) = self.be.delete_plan(&c2) {
                if let Some(active) = self.be.active_plan() {
                    self.log.entries[j].before = Before::Plan { old: active, created: Some(c2) };
                }
                return Err(e);
            }
        }
        Ok(())
    }

    /// Undoes one tweak (or "cpu"). Entries that fail stay in the log.
    pub fn undo(&mut self, tweak: &str) -> Vec<Fail> {
        let mut fails = Vec::new();
        let mut i = self.log.entries.len();
        while i > 0 {
            i -= 1;
            if self.log.entries[i].tweak != tweak {
                continue;
            }
            let key = self.log.entries[i].before.key();
            // a later change of the same setting: it inherits the older value instead
            if let Some(j) = (i + 1..self.log.entries.len()).find(|&j| self.log.entries[j].before.key() == key) {
                let older = self.log.entries[i].before.clone();
                // both changes made a copy of a plan: the later entry can delete only one, so this one's copy (no
                // longer the active plan) goes now; if it can't, the entry stays like any other that failed
                if let (Before::Plan { created: Some(c1), .. }, Before::Plan { created: Some(c2), .. }) = (&older, &self.log.entries[j].before)
                    && c1 != c2
                    && older.trusted()
                    && self.be.plans().iter().any(|p| &p.guid == c1)
                    && let Err(e) = self.be.delete_plan(c1)
                {
                    fails.push(e);
                    continue;
                }
                let later = &mut self.log.entries[j].before;
                *later = match (older, later.clone()) {
                    (Before::Plan { old, created: c1 }, Before::Plan { created: c2, .. }) => Before::Plan { old, created: c2.or(c1) },
                    (o, _) => o,
                };
                self.take_entry(i);
                continue;
            }
            let b = self.log.entries[i].before.clone();
            match self.restore(&b) {
                Ok(said) => {
                    self.notices.extend(said);
                    self.take_entry(i);
                }
                Err(e) => fails.push(e),
            }
        }
        let _ = self.save();
        fails
    }

    /// Undoes every change, newest first. Returns what could not be put back (those entries stay in the log).
    pub fn undo_all(&mut self) -> Vec<(String, Fail)> {
        let n = self.log.entries.len();
        let mut done = vec![false; n];
        // (entry, why), newest first
        let mut failed: Vec<(usize, Fail)> = Vec::new();
        for i in (0..n).rev() {
            let b = self.log.entries[i].before.clone();
            match self.restore(&b) {
                Ok(said) => {
                    done[i] = true;
                    self.notices.extend(said);
                    // a newer change of this setting could not be put back, this older one was: the setting is as it
                    // was before Plume Boost, and the newer entry must not write its in-between value back later
                    let key = b.key();
                    let mut k = 0;
                    while k < failed.len() {
                        let j = failed[k].0;
                        if self.log.entries[j].before.key() != key {
                            k += 1;
                            continue;
                        }
                        match self.settle(j, &b) {
                            Ok(()) => {
                                done[j] = true;
                                failed.remove(k);
                            }
                            Err(e) => {
                                failed[k].1 = e;
                                k += 1;
                            }
                        }
                    }
                }
                Err(e) => failed.push((i, e)),
            }
        }
        let fails = failed.into_iter().map(|(i, e)| (self.log.entries[i].tweak.clone(), e)).collect();
        for i in (0..n).rev() {
            if done[i] {
                self.take_entry(i);
            }
        }
        let _ = self.save();
        fails
    }

    /// The log holds changes that only an administrator can put back.
    pub fn undo_needs_admin(&self) -> bool {
        self.log.entries.iter().any(|e| e.before.needs_admin())
    }

    // ── graphics cards, power setting visibility, the sign-in value ─────────────────────────────────────────────

    /// Sets a graphics card, every value brought inside the ranges its driver reports. Logged as "gpu" (the card's
    /// settings before the first change are the ones Undo puts back). Returns what the card had just before and
    /// whether a log entry was added (for "Revert" after a try).
    pub fn set_gpu(&mut self, card: &str, t: &crate::gpu::Tuning) -> Res<(crate::gpu::Tuning, bool)> {
        let c = self.be.gpus().into_iter().find(|c| c.id == card).ok_or(Fail::Missing)?;
        let want = c.caps.clamp(t);
        let prev = self.be.gpu_get(card).ok_or(Fail::Missing)?;
        if c.needs_waiver {
            if !self.waiver_ok {
                return Err(Fail::Other(NO_WAIVER.into()));
            }
            self.be.gpu_waiver(card)?;
        }
        let logged = self.change_logged("gpu", Before::Gpu { card: card.into(), old: prev.clone() }, |be| be.gpu_set(card, &want))?;
        Ok((prev, logged))
    }

    /// Back to the card's stock settings (logged like any change).
    pub fn reset_gpu(&mut self, card: &str) -> Res<crate::gpu::Tuning> {
        let prev = self.be.gpu_get(card).ok_or(Fail::Missing)?;
        going_back(&self.be, card);
        self.change_logged("gpu", Before::Gpu { card: card.into(), old: prev.clone() }, |be| be.gpu_reset(card))?;
        Ok(prev)
    }

    /// Undoes a try: the card gets `prev` back, and the log entry the try added (if any) goes.
    pub fn revert_gpu(&mut self, card: &str, prev: &crate::gpu::Tuning, logged: bool) -> Res {
        going_back(&self.be, card);
        self.be.gpu_set(card, prev)?;
        if logged {
            let key = format!("gpu|{card}");
            if let Some(i) = self.log.entries.iter().rposition(|e| e.before.key() == key) {
                self.log.entries.remove(i);
                let _ = self.save();
            }
        }
        Ok(())
    }

    /// The crash guard put a card back: when it has the settings of before Plume Boost again, nothing is left to undo.
    pub fn forget_cards_put_back(&mut self) {
        for i in (0..self.log.entries.len()).rev() {
            if matches!(self.log.entries[i].before, Before::Gpu { .. }) && self.is_still(&self.log.entries[i].before) {
                self.log.entries.remove(i);
                let _ = self.save();
            }
        }
    }

    /// Shows (0) or hides (1) a power setting in Windows' advanced power options; logged as "cpu".
    pub fn set_attrib(&mut self, setting: &str, attrib: u32) -> Res {
        let old = self.be.power_attrib(guids::SUB_PROCESSOR, setting).ok_or(Fail::Missing)?;
        if old == attrib {
            return Ok(());
        }
        self.change_logged("cpu", Before::Attrib { setting: setting.into(), old }, |be| be.set_power_attrib(guids::SUB_PROCESSOR, setting, attrib))?;
        Ok(())
    }

    /// Sets (Some) or removes (None) a registry value, logged under `tweak` (the sign-in value of "gpu_signin").
    pub fn set_reg(&mut self, tweak: &str, hive: Hive, path: &str, name: &str, v: Option<Val>) -> Res {
        let old = self.old_reg(hive, path, name)?;
        if old == v {
            return Ok(());
        }
        let made = if old.is_none() { self.missing_key(hive, path)? } else { None };
        self.change_logged(tweak, Before::Reg { hive, path: path.into(), name: name.into(), old, made }, |be| match &v {
            Some(v) => be.reg_set(hive, path, name, v),
            None => be.reg_del(hive, path, name),
        })?;
        Ok(())
    }

    /// The log of a snapshot that was restored completely replaces this one (the PC is as it was then).
    pub fn replace_log(&mut self, mut log: UndoLog) {
        self.refused.extend(log.take_untrusted());
        let gone = std::mem::replace(&mut self.log, log).entries;
        self.clear_made_keys(&gone);
        let _ = self.save();
    }

    /// A snapshot that was restored took away values that were not there then, not the keys Plume Boost had made for
    /// them: only the list of now (`mine`, about to be forgotten) knows those. Each one goes while it is empty.
    fn clear_made_keys(&self, mine: &[Entry]) {
        for b in mine.iter().rev().map(|e| &e.before).filter(|b| b.trusted()) {
            let (hive, path, name, made) = match b {
                Before::Reg { hive, path, name, old: None, made: Some(m) } => (*hive, path.as_str(), name.as_str(), m),
                Before::DxFlag { whole: Whole::Absent { made: Some(m) }, .. } => (Hive::User, DX_PATH, DX_NAME, m),
                _ => continue,
            };
            if self.old_reg(hive, path, name) == Ok(None) {
                // (an empty key does nothing: one that can't be removed is no failure to tell)
                let _ = self.remove_made_keys(hive, path, made);
            }
        }
    }

    /// The log of a snapshot that was restored only in part. Its entries come first (they are the older ones), then those
    /// of this log about settings it says nothing of, and the plans made since that are still there. What is as it was
    /// before Plume Boost has nothing left to undo and goes.
    pub fn merge_log(&mut self, mut log: UndoLog) {
        self.refused.extend(log.take_untrusted());
        let plans = self.be.plans();
        let made = |b: &Before| matches!(b, Before::Plan { created: Some(c), .. } if plans.iter().any(|p| p.guid.eq_ignore_ascii_case(c)));
        let known: HashSet<String> = log.entries.iter().map(|e| e.before.key()).collect();
        let mine = std::mem::replace(&mut self.log.entries, log.entries);
        self.clear_made_keys(&mine);
        self.log.entries.extend(mine.into_iter().filter(|e| !known.contains(&e.before.key()) || made(&e.before)));
        let mut seen = HashSet::new();
        let back: HashSet<String> = self
            .log
            .entries
            .iter()
            .filter(|e| seen.insert(e.before.key()))
            .filter(|e| match &e.before {
                // (its own name: the others of the DirectX value may still be changed)
                Before::DxFlag { name, old, .. } => dx_get(&self.dx_string(), name) == *old,
                Before::Plan { old, .. } => self.be.active_plan().as_ref() == Some(old) && !self.log.entries.iter().any(|e| made(&e.before)),
                Before::Power { plan, .. } if !plans.iter().any(|p| &p.guid == plan) => true,
                b => self.is_still(b),
            })
            .map(|e| e.before.key())
            .collect();
        for i in (0..self.log.entries.len()).rev() {
            if back.contains(&self.log.entries[i].before.key()) {
                self.take_entry(i);
            }
        }
        let _ = self.save();
    }

    /// Asks Windows for a restore point. False: Windows kept the one made in the last 24 hours instead of making another.
    pub fn restore_point(&mut self) -> Res<bool> {
        let name = "Plume Boost";
        let new = self.be.restore_point(name)?;
        if new {
            self.log.restore_points.push((now(), name.into()));
            let _ = self.save();
        }
        Ok(new)
    }
}

impl UndoLog {
    /// The tweaks that have entries in the log, newest first.
    pub fn changed(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for e in self.entries.iter().rev() {
            if !out.contains(&e.tweak) {
                out.push(e.tweak.clone());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{Backend, fake::Fake, fake::State};
    use crate::tweaks::Profile;
    use std::sync::Arc;

    fn engine(admin: bool) -> (Engine, Arc<Fake>) {
        let state = State { admin, ..State::default() };
        let fake = Arc::new(Fake::memory(state));
        (Engine::new(fake.clone(), None), fake)
    }

    #[test]
    fn dx_string_pairs() {
        assert_eq!(dx_put("AutoHDREnable=1;", "SwapEffectUpgradeEnable", Some("1")), "AutoHDREnable=1;SwapEffectUpgradeEnable=1;");
        assert_eq!(dx_put("A=1;VRROptimizeEnable=0;B=2;", "VRROptimizeEnable", Some("1")), "A=1;VRROptimizeEnable=1;B=2;");
        assert_eq!(dx_put("A=1;VRROptimizeEnable=1;", "VRROptimizeEnable", None), "A=1;");
        assert_eq!(dx_get("A=1; SwapEffectUpgradeEnable=1;", "swapeffectupgradeenable").as_deref(), Some("1"));
        assert_eq!(dx_get("", "A"), None);
    }

    /// Every tweak, alone: off → apply → on → undo → exactly the imaginary PC it started from.
    #[test]
    fn each_tweak_applies_and_undoes() {
        for t in TWEAKS {
            let (mut e, fake) = engine(true);
            let start = fake.snapshot();
            assert_ne!(e.status(t), Status::Unavailable, "{} is available on the fake PC", t.id);
            if e.status(t) == Status::On {
                // on by default (Game Mode, Fast Startup): nothing to do, nothing logged
                let r = e.apply(&[t.id]);
                assert_eq!(r.already, vec![t.id]);
                assert!(e.log.entries.is_empty());
                continue;
            }
            let r = e.apply(&[t.id]);
            assert_eq!(r.applied, vec![t.id], "{} applied: {:?}", t.id, r.failed);
            assert_eq!(e.status(t), Status::On, "{} is on after apply", t.id);
            assert!(!e.log.entries.is_empty(), "{} logged its old values", t.id);
            assert!(e.undo(t.id).is_empty(), "{} undone without error", t.id);
            assert!(e.log.entries.is_empty());
            let mut end = fake.snapshot();
            end.writes.clear();
            end.next_id = start.next_id;
            let mut start2 = start.clone();
            start2.writes.clear();
            assert_eq!(end, start2, "{}: the PC is back as it was", t.id);
        }
    }

    #[test]
    fn needs_admin_and_refuses_without() {
        let (mut e, fake) = engine(false);
        assert_eq!(e.admin_needed(&["hags", "game_mode", "sysmain_off"]), vec!["hags", "sysmain_off"]);
        let r = e.apply(&["hags"]);
        assert_eq!(r.failed, vec![("hags", Fail::NeedsAdmin)]);
        assert!(e.log.entries.is_empty(), "nothing logged when nothing changed");
        assert!(fake.snapshot().writes.is_empty());
    }

    #[test]
    fn ultimate_is_created_then_removed() {
        let (mut e, fake) = engine(false);
        let t = by_id("plan_ultimate").unwrap();
        assert_eq!(e.status(t), Status::Off);
        let r = e.apply(&["plan_ultimate"]);
        assert_eq!(r.applied, vec!["plan_ultimate"]);
        let s = fake.snapshot();
        assert_eq!(s.plans.len(), 3, "a copy of the template was made");
        assert!(s.plans.iter().any(|p| p.name == "Ultimate Performance" && p.guid == s.active));
        // applying again finds the copy instead of making another one
        assert_eq!(e.apply(&["plan_ultimate"]).already, vec!["plan_ultimate"]);
        assert!(e.undo_all().is_empty());
        let s = fake.snapshot();
        assert_eq!(s.active, guids::BALANCED);
        assert_eq!(s.plans.len(), 2, "the copy is deleted again");
    }

    /// Windows 11's power mode: the first value is the one Undo puts back, each supply on its own, and only the three
    /// modes Microsoft documents are ever written.
    #[test]
    fn the_power_mode_is_logged_and_put_back() {
        let (mut e, fake) = engine(false);
        fake.set_power_mode(false, guids::MODE_EFFICIENCY).unwrap();
        let start = fake.snapshot().modes;
        e.set_mode(true, guids::MODE_EFFICIENCY).unwrap();
        e.set_mode(true, guids::MODE_PERFORMANCE).unwrap();
        e.set_mode(false, guids::MODE_BALANCED).unwrap();
        e.set_mode(false, guids::MODE_BALANCED).unwrap();
        assert_eq!(fake.snapshot().modes, [guids::MODE_PERFORMANCE, guids::MODE_BALANCED]);
        assert_eq!(
            e.log.entries.iter().map(|e| (e.tweak.as_str(), e.before.key())).collect::<Vec<_>>(),
            [("cpu", "mode|true".into()), ("cpu", "mode|false".into())]
        );
        assert!(!e.undo_needs_admin());
        assert!(e.undo("cpu").is_empty() && e.log.entries.is_empty());
        assert_eq!(fake.snapshot().modes, start);

        // refused by Windows: nothing changed, nothing logged
        fake.poke(|s| s.fail = vec!["mode ac".into()]);
        assert!(e.set_mode(true, guids::MODE_PERFORMANCE).is_err() && e.log.entries.is_empty());
        assert_eq!(fake.snapshot().modes, start);

        // an entry somebody wrote into the log with another scheme
        let odd = Before::Mode { ac: true, old: guids::HIGH.into() };
        assert!(!odd.trusted() && e.restore(&odd).is_err());

        // Windows 10
        fake.test_event("no_modes");
        assert_eq!(e.set_mode(false, guids::MODE_PERFORMANCE), Err(Fail::Missing));
        assert!(e.log.entries.is_empty());
    }

    #[test]
    fn plans_exclude_each_other_and_power_goes_to_the_new_plan() {
        let (mut e, fake) = engine(true);
        // ticked in the "wrong" order: the plan still comes first, and only the last plan ticked is used
        let r = e.apply(&["game_mode", "plan_ultimate", "plan_high"]);
        assert_eq!(r.applied, vec!["plan_high"]);
        e.set_power(guids::BOOST_MODE, false, 3).unwrap();
        let s = fake.snapshot();
        assert_eq!(s.active, guids::HIGH);
        assert_eq!(e.be.power_get(guids::HIGH, guids::SUB_PROCESSOR, guids::BOOST_MODE, false), Some(3));
        assert_eq!(e.be.power_get(guids::BALANCED, guids::SUB_PROCESSOR, guids::BOOST_MODE, false), Some(2), "the old plan untouched");
        e.undo_all();
        assert_eq!(fake.snapshot().active, guids::BALANCED);
        assert_eq!(e.be.power_get(guids::HIGH, guids::SUB_PROCESSOR, guids::BOOST_MODE, false), Some(2));
    }

    #[test]
    fn profiles_apply_and_undo_everything() {
        for p in Profile::ALL {
            let (mut e, fake) = engine(true);
            let start = fake.snapshot();
            let ids = p.ticks(|id| by_id(id).is_some_and(|t| e.available(t)));
            let r = e.apply(&ids);
            assert!(r.failed.is_empty(), "{p:?}: {:?}", r.failed);
            for id in &ids {
                assert_eq!(e.status(by_id(id).unwrap()), Status::On, "{p:?}: {id}");
            }
            assert!(e.undo_all().is_empty());
            assert!(e.log.entries.is_empty());
            let (mut a, mut b) = (fake.snapshot(), start);
            a.writes.clear();
            b.writes.clear();
            a.next_id = b.next_id;
            assert_eq!(a, b, "{p:?}: everything is back");
        }
    }

    #[test]
    fn undo_one_keeps_the_other_and_the_original() {
        let (mut e, fake) = engine(true);
        // two tweaks share the DirectX string; two changes of the same plan setting
        e.apply(&["windowed_opt", "vrr"]);
        assert_eq!(e.dx_string(), "AutoHDREnable=1;SwapEffectUpgradeEnable=1;VRROptimizeEnable=1;");
        e.undo("windowed_opt");
        assert_eq!(e.dx_string(), "AutoHDREnable=1;VRROptimizeEnable=1;");
        assert_eq!(e.status(by_id("vrr").unwrap()), Status::On);
        e.undo_all();
        assert_eq!(e.dx_string(), "AutoHDREnable=1;");

        // a plan changed by one tweak, then by another; undoing the first hands the original to the second
        e.apply(&["plan_high"]);
        e.apply(&["plan_ultimate"]);
        assert!(e.undo("plan_high").is_empty());
        assert!(fake.snapshot().plans.iter().any(|p| p.guid == fake.snapshot().active && p.name == "Ultimate Performance"), "still on Ultimate");
        e.undo_all();
        let s = fake.snapshot();
        assert_eq!((s.active.as_str(), s.plans.len()), (guids::BALANCED, 2), "back to the original plan, copy deleted");
    }

    /// A laptop where High performance is hidden (a template): both plan tweaks make a copy. Undoing the first one
    /// alone, then everything, must leave no copy behind.
    #[test]
    fn two_plan_copies_are_both_deleted() {
        let mut state = State { admin: true, ..State::default() };
        state.plans.retain(|p| p.guid != guids::HIGH);
        state.templates.insert(guids::HIGH.into(), "High performance".into());
        let fake = Arc::new(Fake::memory(state));
        let mut e = Engine::new(fake.clone(), None);
        assert_eq!(e.apply(&["plan_high"]).applied, vec!["plan_high"]);
        assert_eq!(e.apply(&["plan_ultimate"]).applied, vec!["plan_ultimate"]);
        assert_eq!(fake.snapshot().plans.len(), 3, "two copies made");
        assert!(e.undo("plan_high").is_empty());
        assert!(fake.snapshot().plans.iter().any(|p| p.guid == fake.snapshot().active && p.name == "Ultimate Performance"), "still on Ultimate");
        assert!(e.undo_all().is_empty());
        let s = fake.snapshot();
        assert_eq!(s.active, guids::BALANCED);
        assert_eq!(s.plans.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["Balanced"], "no copy left behind");
    }

    /// Same laptop: once the copy of the hidden High performance plan is active, the tweak shows as on.
    #[test]
    fn a_copy_of_a_hidden_built_in_plan_counts_as_on() {
        let mut state = State { admin: true, ..State::default() };
        state.plans.retain(|p| p.guid != guids::HIGH);
        state.templates.insert(guids::HIGH.into(), "High performance".into());
        let fake = Arc::new(Fake::memory(state));
        let mut e = Engine::new(fake.clone(), None);
        let t = by_id("plan_high").unwrap();
        assert_eq!(e.status(t), Status::Off);
        assert_eq!(e.apply(&["plan_high"]).applied, vec!["plan_high"]);
        assert_eq!(e.status(t), Status::On, "the copy is the active plan");
        assert_eq!(e.status(by_id("plan_balanced").unwrap()), Status::Off);
        assert!(e.undo_all().is_empty());
        assert_eq!(e.status(t), Status::Off);
    }

    #[test]
    fn cpu_choices_are_logged_once_per_setting() {
        let (mut e, _fake) = engine(false);
        e.set_power(guids::PROC_MAX, true, 99).unwrap();
        e.set_power(guids::PROC_MAX, true, 80).unwrap();
        assert_eq!(e.log.entries.len(), 2, "one for each kind of core, and the first value is the one kept");
        assert_eq!(e.be.power_get(guids::BALANCED, guids::SUB_PROCESSOR, guids::PROC_MAX, true), Some(80));
        e.undo("cpu");
        assert_eq!(e.be.power_get(guids::BALANCED, guids::SUB_PROCESSOR, guids::PROC_MAX, true), Some(100));
    }

    /// A choice of the Processor page reaches the fast cores too, or no core at all.
    #[test]
    fn a_processor_choice_reaches_every_kind_of_core() {
        let get = |e: &Engine, s: &str| e.be.power_get(guids::BALANCED, guids::SUB_PROCESSOR, s, true).unwrap();
        let (mut e, fake) = engine(true);
        e.set_power(guids::EPP, true, 80).unwrap();
        assert_eq!((get(&e, guids::EPP), get(&e, guids::EPP_1)), (80, 80));
        assert!(e.undo("cpu").is_empty());
        assert_eq!((get(&e, guids::EPP), get(&e, guids::EPP_1)), (25, 25));
        // refused for the fast cores: the others go back, even when an earlier choice is already in the log
        e.set_power(guids::PARK_MIN, true, 50).unwrap();
        fake.poke(|s| s.fail.push(format!("power {}|{}|ac", guids::BALANCED, guids::PARK_MIN_1)));
        let n = e.log.entries.len();
        assert!(e.set_power(guids::PARK_MIN, true, 100).is_err());
        assert_eq!((get(&e, guids::PARK_MIN), get(&e, guids::PARK_MIN_1), e.log.entries.len()), (50, 50, n));
        // one kind of core only: nothing else is written
        let (mut e, fake) = engine(true);
        fake.poke(|s| s.classes = 1);
        e.set_power(guids::PARK_MIN, true, 100).unwrap();
        assert_eq!((get(&e, guids::PARK_MIN), get(&e, guids::PARK_MIN_1)), (100, 0));
    }

    /// The startup delay applied by Plume Boost 2.0 has one value: the second is missing, but nothing undid it.
    #[test]
    fn a_part_added_later_is_not_said_undone() {
        let (mut e, fake) = engine(true);
        e.apply(&["startup_delay_off"]);
        assert!(e.drifted().is_empty());
        e.log.entries.retain(|x| !x.before.key().contains("waitforidlestate"));
        fake.poke(|s| s.reg.retain(|k, _| !k.contains("waitforidlestate")));
        assert_eq!(e.status(by_id("startup_delay_off").unwrap()), Status::Partly);
        assert!(e.drifted().is_empty());
        fake.poke(|s| s.reg.retain(|k, _| !k.contains("startupdelayinmsec")));
        assert_eq!(e.drifted(), ["startup_delay_off"]);
    }

    #[test]
    fn the_log_survives_a_restart() {
        let dir = std::env::temp_dir().join(format!("plume-boost-unit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let fake = Arc::new(Fake::open(dir.join("pc")));
        {
            let mut e = Engine::new(fake.clone(), Some(dir.clone()));
            e.apply(&["transparency_off", "startup_delay_off"]);
            assert_eq!(e.log.entries.len(), 3);
        }
        let fake2 = Arc::new(Fake::open(dir.join("pc")));
        let mut e = Engine::new(fake2.clone(), Some(dir.clone()));
        assert_eq!(e.log.changed(), vec!["startup_delay_off".to_string(), "transparency_off".to_string()]);
        assert!(e.undo_all().is_empty());
        assert_eq!(fake2.reg_get(Hive::User, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "EnableTransparency"), Some(Val::Dword(1)));
        assert_eq!(
            fake2.reg_get(Hive::User, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize", "StartupDelayInMSec"),
            None,
            "a value that didn't exist is deleted again"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// X1: an undo.json that can't be read is kept aside, never written over as if it were empty.
    #[test]
    fn an_unreadable_log_is_kept_aside() {
        let dir = std::env::temp_dir().join(format!("plume-boost-x1-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let garbage = b"{\"entries\": [ {\"tweak\": \"hags\", \"when\": 1, \"before\": tru".to_vec();
        std::fs::write(dir.join("undo.json"), &garbage).unwrap();
        let fake = Arc::new(Fake::memory(State { admin: true, ..State::default() }));
        let mut e = Engine::new(fake.clone(), Some(dir.clone()));
        assert!(e.apply(&["transparency_off"]).failed.is_empty());
        let kept = std::fs::read_dir(&dir).unwrap().flatten().any(|f| std::fs::read(f.path()).is_ok_and(|b| b == garbage));
        assert!(kept, "the old log is still on disk, untouched");
        assert_eq!(e.bad_log.as_deref(), Some(dir.join("undo.bad.json").as_path()));
        assert_eq!(e.log.entries.len(), 1, "a new log was started");
        // a second unreadable log does not replace the first one kept aside
        std::fs::write(dir.join("undo.json"), b"not json").unwrap();
        let e2 = Engine::new(fake.clone(), Some(dir.clone()));
        assert_eq!(e2.bad_log.as_deref(), Some(dir.join("undo.bad (2).json").as_path()));
        assert_eq!(std::fs::read(dir.join("undo.bad.json")).unwrap(), garbage);
        // a run without a window moved it: the next one opens a good list, and can still say what happened, once
        let e2b = Engine::new(fake.clone(), Some(dir.clone()));
        assert!(e2b.bad_log.is_none());
        assert_eq!(untold_log(&dir, &["undo.bad.json".into()]), Some(dir.join("undo.bad (2).json")));
        assert_eq!(untold_log(&dir, &kept_aside(&dir)), None);
        assert_eq!(kept_aside(&dir).len(), 2);
        // held by another program (antivirus, sync): neither read nor moved, so never written and nothing changes
        drop(e2);
        std::fs::write(dir.join("undo.json"), b"{}").unwrap();
        let held = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new().read(true).share_mode(0).open(dir.join("undo.json")).unwrap()
        };
        let fake3 = Arc::new(Fake::memory(State { admin: true, ..State::default() }));
        let mut e3 = Engine::new(fake3.clone(), Some(dir.clone()));
        assert!(e3.bad_log.is_none());
        assert!(e3.apply(&["transparency_off"]).applied.is_empty());
        assert!(fake3.snapshot().writes.is_empty());
        drop(held);
        assert_eq!(std::fs::read(dir.join("undo.json")).unwrap(), b"{}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// O2: the old value is on disk before the setting changes; when it can't be saved, nothing changes.
    #[test]
    fn nothing_changes_when_the_old_value_cannot_be_saved() {
        let dir = std::env::temp_dir().join(format!("plume-boost-o2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // the log can't be written: its temporary file's name is taken by a folder
        std::fs::create_dir_all(dir.join("undo.tmp")).unwrap();
        let fake = Arc::new(Fake::memory(State { admin: true, ..State::default() }));
        let mut e = Engine::new(fake.clone(), Some(dir.clone()));
        let r = e.apply(&["transparency_off", "hags"]);
        assert!(r.applied.is_empty(), "{:?}", r.applied);
        assert_eq!(r.failed.len(), 2);
        assert!(fake.snapshot().writes.is_empty(), "no setting changed: {:?}", fake.snapshot().writes);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_point_needs_admin() {
        let (mut e, fake) = engine(false);
        assert_eq!(e.restore_point(), Err(Fail::NeedsAdmin));
        fake.set_admin(true);
        assert_eq!(e.restore_point(), Ok(true));
        assert_eq!(fake.snapshot().restore_points, vec!["Plume Boost".to_string()]);
        assert_eq!(e.log.restore_points.len(), 1);
        // the same day Windows says yes but keeps the first one: no second line; the day after, a new one
        assert_eq!(e.restore_point(), Ok(false));
        assert_eq!((fake.snapshot().restore_points.len(), e.log.restore_points.len()), (1, 1));
        fake.poke(|s| s.point_at -= 25 * 3600);
        assert_eq!(e.restore_point(), Ok(true));
        assert_eq!((fake.snapshot().restore_points.len(), e.log.restore_points.len()), (2, 2));
    }

    /// The copy of Ultimate Performance was deleted (or renamed) by the person: Apply again makes another one, and undoing
    /// takes away what Plume Boost made, all of it.
    #[test]
    fn a_plan_made_again_is_undone_too() {
        for (renamed, all) in [(false, false), (false, true), (true, false), (true, true)] {
            let (mut e, fake) = engine(false);
            let start = fake.snapshot();
            assert!(e.apply(&["plan_ultimate"]).failed.is_empty());
            let first = fake.snapshot().active;
            e.be.set_active_plan(guids::BALANCED).unwrap();
            if renamed {
                fake.poke(|s| s.plans.iter_mut().find(|p| p.guid == first).unwrap().name = "Mine".into());
            } else {
                e.be.delete_plan(&first).unwrap();
            }
            assert_eq!(e.apply(&["plan_ultimate"]).applied, ["plan_ultimate"]);
            let second = fake.snapshot().active;
            assert!(e.made_plans().contains(&second) && second != first, "the restore of a snapshot knows it too");
            // with the copy there, once more adds nothing
            e.be.set_active_plan(guids::BALANCED).unwrap();
            assert_eq!(e.apply(&["plan_ultimate"]).applied, ["plan_ultimate"]);
            assert_eq!(e.log.entries.len(), 2);
            if all {
                assert_eq!(e.undo_all(), []);
            } else {
                assert_eq!(e.undo("plan_ultimate"), []);
            }
            let end = fake.snapshot();
            assert_eq!((end.plans, end.active), (start.plans, start.active), "renamed {renamed}, everything {all}");
            assert!(e.log.entries.is_empty());
        }
    }

    /// The PC as an Arc card's next program finds it: its driver has forgotten the waiver.
    #[test]
    fn an_arc_card_goes_back_in_a_new_run_too() {
        use crate::{backend::fake::fake_gpu, gpu::Knob};
        let arc = "intel-3-arca770";
        let pc = Arc::new(Fake::memory(State { gpus: vec![fake_gpu("arc").unwrap()], ..State::default() }));
        let mut e = Engine::new(pc.clone(), None);
        let stock = e.be.gpu_get(arc).unwrap();
        let mut t = stock.clone();
        t.knobs.insert(Knob::CoreOffset, 100.0);
        assert_eq!(e.set_gpu(arc, &t), Err(Fail::Other(NO_WAIVER.into())), "never without the person's yes");
        assert!(!pc.snapshot().gpus[0].waiver);
        e.waiver_ok = true;
        e.set_gpu(arc, &t).unwrap();
        let log = e.log.clone();
        let again = || {
            let be = Arc::new(Fake::memory(pc.snapshot()));
            assert!(!be.snapshot().gpus[0].waiver);
            let mut e = Engine::new(be, None);
            e.log = log.clone();
            e
        };
        let mut e = again();
        assert_eq!((e.undo("gpu"), e.be.gpu_get(arc)), (vec![], Some(stock.clone())));
        let mut e = again();
        assert_eq!((e.undo_all(), e.be.gpu_get(arc)), (vec![], Some(stock.clone())));
        let mut e = again();
        assert!(e.reset_gpu(arc).is_ok());
        assert_eq!(e.be.gpu_get(arc), Some(stock.clone()));
        let mut e = again();
        assert_eq!((e.revert_gpu(arc, &stock, true), e.be.gpu_get(arc)), (Ok(()), Some(stock)));
    }

    /// An update of Windows changes a setting back: it is said, "Apply again" puts it in place, and Undo still gives back
    /// what the PC had before Plume Boost.
    #[test]
    fn what_something_else_undid_is_seen() {
        let (mut e, fake) = engine(true);
        let before = fake.snapshot();
        assert_eq!(e.drifted(), Vec::<&str>::new());
        assert!(e.apply(&["gamedvr_off", "plan_high", "transparency_off"]).failed.is_empty());
        assert_eq!(e.drifted(), Vec::<&str>::new());
        assert!(fake.test_event("update"));
        assert_eq!(e.drifted(), ["gamedvr_off"]);
        assert_eq!(e.apply(&["gamedvr_off"]).applied, ["gamedvr_off"]);
        assert_eq!(e.drifted(), Vec::<&str>::new());
        // the plan of one tweak taken over by another tweak, then undone: neither is something else's doing
        e.apply(&["plan_ultimate"]);
        assert_eq!(e.drifted(), Vec::<&str>::new());
        e.undo("plan_ultimate");
        assert_eq!(e.drifted(), Vec::<&str>::new());
        assert_eq!(e.undo_all(), []);
        let after = fake.snapshot();
        assert_eq!((after.reg, after.active), (before.reg, before.active));
    }

    #[test]
    fn unavailable_tweaks_are_not_applied() {
        let mut state = State { admin: true, ..State::default() };
        state.templates.remove(guids::ULTIMATE);
        let fake = Arc::new(Fake::memory(state));
        let mut e = Engine::new(fake.clone(), None);
        let t = by_id("plan_ultimate").unwrap();
        assert_eq!(e.status(t), Status::Unavailable);
        assert_eq!(e.apply(&[t.id]).failed, vec![(t.id, Fail::Missing)]);
        assert!(fake.snapshot().writes.is_empty());
    }
    #[test]
    fn graphics_cards_are_clamped_logged_tried_and_undone() {
        use crate::backend::fake::fake_gpu;
        use crate::gpu::{Fan, Knob};
        let state = State { gpus: ["nvidia", "amd", "arc", "iris"].iter().map(|k| fake_gpu(k).unwrap()).collect(), ..State::default() };
        let fake = Arc::new(Fake::memory(state));
        let mut e = Engine::new(fake.clone(), None);
        let start = fake.snapshot().gpus;
        // NVIDIA: far outside the ranges -> the driver's limits
        let mut t = e.be.gpu_get("nvidia-1-rtx4070").unwrap();
        t.knobs.insert(Knob::CoreOffset, 5000.0);
        t.knobs.insert(Knob::Power, 10.0);
        t.fan = Fan::Fixed(10);
        let (prev, logged) = e.set_gpu("nvidia-1-rtx4070", &t).unwrap();
        assert!(logged && prev == start[0].now);
        let now = e.be.gpu_get("nvidia-1-rtx4070").unwrap();
        assert_eq!((now.get(Knob::CoreOffset), now.get(Knob::Power), now.fan.clone()), (Some(1000.0), Some(100.0), Fan::Fixed(30)));
        // a second try is not logged again; reverting it gives back the first try's values
        let mut t2 = now.clone();
        t2.knobs.insert(Knob::CoreOffset, 100.0);
        let (prev2, logged2) = e.set_gpu("nvidia-1-rtx4070", &t2).unwrap();
        assert!(!logged2);
        e.revert_gpu("nvidia-1-rtx4070", &prev2, logged2).unwrap();
        assert_eq!(e.be.gpu_get("nvidia-1-rtx4070").unwrap(), now);
        assert_eq!(e.log.entries.len(), 1);
        // the crash guard gives back the first try's values: still something to undo; the original ones: nothing left
        e.forget_cards_put_back();
        assert_eq!(e.log.entries.len(), 1);
        e.be.gpu_set("nvidia-1-rtx4070", &start[0].now).unwrap();
        e.forget_cards_put_back();
        assert!(e.log.entries.is_empty());
        e.set_gpu("nvidia-1-rtx4070", &t).unwrap();
        // AMD: a fixed speed becomes a flat curve; Intel Arc: refused until the waiver is accepted
        let mut a = e.be.gpu_get("amd-3-rx7800xt").unwrap();
        a.knobs.insert(Knob::Voltage, 1050.0);
        a.fan = Fan::Fixed(55);
        e.set_gpu("amd-3-rx7800xt", &a).unwrap();
        assert!(matches!(e.be.gpu_get("amd-3-rx7800xt").unwrap().fan, Fan::Curve(ref p) if p.iter().all(|x| x.1 == 55)));
        let mut i = e.be.gpu_get("intel-3-arca770").unwrap();
        i.knobs.insert(Knob::CoreOffset, 100.0);
        assert_eq!(e.set_gpu("intel-3-arca770", &i), Err(Fail::Other(NO_WAIVER.into())));
        e.waiver_ok = true;
        e.set_gpu("intel-3-arca770", &i).unwrap();
        // integrated graphics: nothing to change
        assert!(e.set_gpu("intel-0-irisxe", &crate::gpu::Tuning::default()).is_err());
        // undo everything: every card as it was
        assert!(e.undo_all().is_empty());
        let end = fake.snapshot().gpus;
        for (a, b) in end.iter().zip(&start) {
            assert_eq!(a.now, b.now, "{} back", a.card.id);
        }
    }

    #[test]
    fn processor_visibility_and_the_signin_value_are_undone() {
        let (mut e, fake) = engine(true);
        let start = fake.snapshot();
        e.set_attrib(guids::EPP, 0).unwrap();
        e.set_power(guids::EPP, true, 60).unwrap();
        e.set_power(guids::PARK_MIN, true, 100).unwrap();
        e.set_reg("gpu_signin", Hive::User, crate::backend::RUN_KEY, crate::backend::RUN_NAME, Some(Val::Sz("x --apply-gpu-profile".into()))).unwrap();
        assert!(e.undo_needs_admin(), "showing a hidden setting is machine-wide");
        assert!(e.undo_all().is_empty());
        let end = fake.snapshot();
        assert_eq!((end.attribs, end.power, end.reg), (start.attribs, start.power, start.reg));
    }

    /// O1: undo.json is writable by any program of the user, and Undo runs as administrator. Entries for settings
    /// Plume Boost never changes are refused, whatever the file says.
    #[test]
    fn undo_refuses_entries_plume_boost_never_writes() {
        let dir = std::env::temp_dir().join(format!("plume-boost-o1-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let fake = Arc::new(Fake::memory(State { admin: true, ..State::default() }));
        let be: crate::backend::Shared = fake.clone();
        {
            let mut e = Engine::new(be.clone(), Some(dir.clone()));
            assert!(e.apply(&["hags", "sysmain_off"]).failed.is_empty());
        }
        // another program adds its own entries to the log
        let mut log: UndoLog = serde_json::from_slice(&std::fs::read(dir.join("undo.json")).unwrap()).unwrap();
        let ifeo = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\sethc.exe";
        let evil = [
            Before::Reg { hive: Hive::Machine, path: ifeo.into(), name: "Debugger".into(), old: Some(Val::Sz("cmd.exe".into())), made: None },
            Before::Reg {
                hive: Hive::Machine,
                path: r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers".into(),
                name: "Evil".into(),
                old: Some(Val::Dword(1)),
                made: None,
            },
            Before::Service { name: "WSearch\\..\\Spooler".into(), old: 2 },
            Before::Service { name: "SysMain".into(), old: 0 },
            Before::DxFlag { name: "SwapEffectUpgradeEnable".into(), old: Some("1;Injected=1".into()), whole: Whole::Unknown },
        ];
        for b in evil {
            log.entries.push(Entry { tweak: "hags".into(), when: 1, before: b });
        }
        std::fs::write(dir.join("undo.json"), serde_json::to_vec(&log).unwrap()).unwrap();

        let mut e = Engine::new(be.clone(), Some(dir.clone()));
        let fails = e.undo_all();
        let s = fake.snapshot();
        let bad: Vec<&String> =
            s.writes.iter().filter(|w| ["image file", "evil", "spooler", "injected", "start = 0"].iter().any(|x| w.to_lowercase().contains(x))).collect();
        assert!(bad.is_empty(), "never written: {bad:?}");
        assert!(!s.reg.contains_key(&format!("HKLM\\{}\\debugger", ifeo.to_lowercase())));
        assert_eq!(s.services.get("sysmain"), Some(&2), "SysMain gets its real old value back");
        assert!(e.log.entries.is_empty());
        // reported: left out of the log, kept aside as found, and Undo itself had nothing to refuse
        assert_eq!(e.refused.len(), 5, "{:?}", e.refused);
        assert!(fails.is_empty(), "{fails:?}");
        assert!(dir.join("undo.refused.json").is_file());
        assert!(e.restore(&Before::Reg { hive: Hive::Machine, path: ifeo.into(), name: "Debugger".into(), old: None, made: None }).is_err());
        // a snapshot's log is vetted the same way
        let mut snap_log = UndoLog::default();
        snap_log.entries.push(Entry { tweak: "x".into(), when: 1, before: Before::Service { name: "Spooler".into(), old: 4 } });
        snap_log.entries.push(Entry { tweak: "sysmain_off".into(), when: 1, before: Before::Service { name: "sysmain".into(), old: 2 } });
        e.replace_log(snap_log);
        assert_eq!((e.log.entries.len(), e.refused.len()), (1, 6));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// UTF-16LE bytes of `s` (no terminator added).
    fn utf16(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(|c| c.to_le_bytes()).collect()
    }

    /// O3: values of a type Plume Boost doesn't read as one of its own (REG_QWORD, REG_MULTI_SZ, REG_EXPAND_SZ, a
    /// REG_DWORD of the wrong length) were logged as "did not exist", so Undo deleted them. Undo must put back the
    /// same type and the same bytes; a value that really didn't exist is still deleted.
    #[test]
    fn undo_puts_back_the_exact_type_and_bytes() {
        use crate::backend::fake::rkey;
        let dir = std::env::temp_dir().join(format!("plume-boost-o3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let fake = Arc::new(Fake::memory(State { admin: true, ..State::default() }));
        let odd: Vec<(Hive, &str, &str, Val)> = vec![
            // transparency_off
            (
                Hive::User,
                r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                "EnableTransparency",
                Val::Raw { ty: 11, data: vec![1, 0, 0, 0, 0, 0, 0, 0] },
            ),
            // startup_delay_off
            (
                Hive::User,
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize",
                "StartupDelayInMSec",
                Val::Raw { ty: 7, data: utf16("10\0twenty\0\0") },
            ),
            // visual_fx
            (Hive::User, r"Control Panel\Desktop\WindowMetrics", "MinAnimate", Val::Raw { ty: 2, data: utf16("%MINANIM%\0") }),
            // hags: a REG_DWORD two bytes long
            (Hive::Machine, r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode", Val::Raw { ty: 4, data: vec![1, 0] }),
            // the sign-in value, as REG_EXPAND_SZ (what many Run values are)
            (Hive::User, crate::backend::RUN_KEY, crate::backend::RUN_NAME, Val::Raw { ty: 2, data: utf16("%LOCALAPPDATA%\\x.exe\0") }),
        ];
        fake.poke(|s| {
            s.reg.remove(&rkey(Hive::Machine, r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode"));
            for (h, p, n, v) in &odd {
                s.reg.insert(rkey(*h, p, n), v.clone());
            }
        });
        let start = fake.snapshot().reg;
        // gamedvr_off's HistoricalCaptureEnabled does not exist: it must be deleted again
        let absent = rkey(Hive::User, r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "HistoricalCaptureEnabled");
        assert!(!start.contains_key(&absent));
        let ids = ["transparency_off", "startup_delay_off", "visual_fx", "hags", "gamedvr_off"];
        {
            let mut e = Engine::new(fake.clone(), Some(dir.clone()));
            let r = e.apply(&ids);
            assert!(r.failed.is_empty(), "{:?}", r.failed);
            assert_eq!(r.applied.len(), ids.len(), "{:?}", r.applied);
            e.set_reg("gpu_signin", Hive::User, crate::backend::RUN_KEY, crate::backend::RUN_NAME, Some(Val::Sz("x --apply-gpu-profile".into()))).unwrap();
            assert!(fake.snapshot().reg.contains_key(&absent));
        }
        // through undo.json on disk (a restart in between), one tweak at a time
        let mut e = Engine::new(fake.clone(), Some(dir.clone()));
        assert!(e.refused.is_empty(), "{:?}", e.refused);
        for id in ids.iter().chain(["gpu_signin"].iter()) {
            assert!(e.undo(id).is_empty(), "{id} undone");
        }
        assert!(e.log.entries.is_empty());
        let end = fake.snapshot().reg;
        let wrong: Vec<String> = odd
            .iter()
            .filter(|(h, p, n, v)| end.get(&rkey(*h, p, n)) != Some(v))
            .map(|(h, p, n, v)| format!("{}\\{p}\\{n}: was {v:?}, now {:?}", h.short(), end.get(&rkey(*h, p, n))))
            .collect();
        assert!(wrong.is_empty(), "same type and bytes back:\n{}", wrong.join("\n"));
        assert!(!end.contains_key(&absent), "a value that did not exist is deleted again");
        assert_eq!(end, start, "the whole registry is back as it was");

        // the same with "Undo everything"
        assert!(e.apply(&ids).failed.is_empty());
        assert!(e.undo_all().is_empty());
        assert_eq!(fake.snapshot().reg, start);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// O3 keeps O1: a raw value is written back only to a setting Plume Boost manages, and only with a real
    /// registry type.
    #[test]
    fn raw_values_follow_the_same_allow_list() {
        let (e, fake) = engine(true);
        let ifeo = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\sethc.exe";
        let raw = Val::Raw { ty: 2, data: utf16("cmd.exe\0") };
        assert!(e.restore(&Before::Reg { hive: Hive::Machine, path: ifeo.into(), name: "Debugger".into(), old: Some(raw), made: None }).is_err());
        let hags = r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers";
        let weird =
            Before::Reg { hive: Hive::Machine, path: hags.into(), name: "HwSchMode".into(), old: Some(Val::Raw { ty: 0x1234, data: vec![1] }), made: None };
        assert!(!weird.trusted());
        assert!(e.restore(&weird).is_err());
        assert!(fake.snapshot().writes.is_empty(), "{:?}", fake.snapshot().writes);
    }

    /// An undo.json written by 1.8.0 (plain values, `null` for "did not exist") still loads and undoes as before.
    #[test]
    fn an_undo_log_from_1_8_0_still_undoes() {
        let dir = std::env::temp_dir().join(format!("plume-boost-o3-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let old = r#"{
  "entries": [
    { "tweak": "transparency_off", "when": 1765000000,
      "before": { "Reg": { "hive": "User", "path": "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize", "name": "EnableTransparency", "old": { "Dword": 1 } } } },
    { "tweak": "startup_delay_off", "when": 1765000001,
      "before": { "Reg": { "hive": "User", "path": "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Serialize", "name": "StartupDelayInMSec", "old": null } } },
    { "tweak": "visual_fx", "when": 1765000002,
      "before": { "Reg": { "hive": "User", "path": "Control Panel\\Desktop\\WindowMetrics", "name": "MinAnimate", "old": { "Sz": "1" } } } }
  ],
  "restore_points": []
}"#;
        std::fs::write(dir.join("undo.json"), old).unwrap();
        let fake = Arc::new(Fake::memory(State { admin: true, ..State::default() }));
        assert!(e_apply_plain(&fake, &["transparency_off", "startup_delay_off"]));
        fake.poke(|s| {
            s.reg.insert(crate::backend::fake::rkey(Hive::User, r"Control Panel\Desktop\WindowMetrics", "MinAnimate"), Val::Sz("0".into()));
        });
        let mut e = Engine::new(fake.clone(), Some(dir.clone()));
        assert!(e.bad_log.is_none() && e.refused.is_empty());
        assert_eq!(e.log.entries.len(), 3);
        assert!(e.undo_all().is_empty());
        assert_eq!(fake.reg_get(Hive::User, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "EnableTransparency"), Some(Val::Dword(1)));
        assert_eq!(fake.reg_get(Hive::User, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize", "StartupDelayInMSec"), None);
        assert_eq!(fake.reg_get(Hive::User, r"Control Panel\Desktop\WindowMetrics", "MinAnimate"), Some(Val::Sz("1".into())));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Applies tweaks on the imaginary PC without keeping a log (to set up a PC "as 1.8.0 left it").
    fn e_apply_plain(fake: &Arc<Fake>, ids: &[&str]) -> bool {
        Engine::new(fake.clone(), None).apply(ids).failed.is_empty()
    }

    /// W2a: "Undo everything" where a newer change of a setting can't be put back but an older one can: the setting
    /// ends at its original value, and nothing is left in the log that would later write the in-between value back.
    #[test]
    fn undo_all_leaves_no_stale_newer_entry() {
        let (mut e, fake) = engine(true);
        let (p, n) = (r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "EnableTransparency");
        e.set_reg("a", Hive::User, p, n, Some(Val::Dword(0))).unwrap();
        e.set_reg("b", Hive::User, p, n, Some(Val::Dword(7))).unwrap();
        assert_eq!(e.log.entries.len(), 2);
        // Windows refuses the in-between value once
        fake.poke(|s| s.fail.push("enabletransparency = 0".into()));
        e.undo_all();
        fake.poke(|s| s.fail.clear());
        assert_eq!(fake.reg_get(Hive::User, p, n), Some(Val::Dword(1)), "the older entry put the original back");
        assert!(e.log.entries.is_empty(), "nothing left to undo: {:?}", e.log.entries);
        e.undo_all();
        assert_eq!(fake.reg_get(Hive::User, p, n), Some(Val::Dword(1)), "a later Undo everything changes nothing");

        // the same with two plan copies (a laptop where High performance is hidden): the newer copy goes too
        let mut state = State { admin: true, ..State::default() };
        state.plans.retain(|p| p.guid != guids::HIGH);
        state.templates.insert(guids::HIGH.into(), "High performance".into());
        let fake = Arc::new(Fake::memory(state));
        let mut e = Engine::new(fake.clone(), None);
        assert_eq!(e.apply(&["plan_high"]).applied, vec!["plan_high"]);
        assert_eq!(e.apply(&["plan_ultimate"]).applied, vec!["plan_ultimate"]);
        let high = fake.snapshot().plans.iter().find(|p| p.name == "High performance").map(|p| p.guid.clone()).unwrap();
        fake.poke(|s| s.fail.push(format!("plan active {high}")));
        e.undo_all();
        fake.poke(|s| s.fail.clear());
        let s = fake.snapshot();
        assert_eq!(s.active, guids::BALANCED);
        assert!(e.log.entries.is_empty(), "nothing left to undo: {:?}", e.log.entries);
        assert_eq!(s.plans.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["Balanced"], "no copy left behind");
    }

    /// W2b: the plan that was active before Plume Boost was deleted since: Undo makes Balanced active instead (and
    /// says so), and Plume Boost's copy is deleted.
    #[test]
    fn undo_falls_back_to_balanced_when_the_old_plan_is_gone() {
        const MINE: &str = "11111111-2222-4333-8444-555555555555";
        for all in [true, false] {
            let (mut e, fake) = engine(true);
            fake.poke(|s| {
                s.plans.push(crate::backend::Plan { guid: MINE.into(), name: "My plan".into() });
                s.active = MINE.into();
            });
            assert_eq!(e.apply(&["plan_ultimate"]).applied, vec!["plan_ultimate"]);
            // the person deletes their own plan
            fake.poke(|s| s.plans.retain(|p| p.guid != MINE));
            let failed = if all { e.undo_all().len() } else { e.undo("plan_ultimate").len() };
            let s = fake.snapshot();
            assert_eq!(failed, 0, "undo succeeds (all: {all})");
            assert_eq!(s.active, guids::BALANCED);
            assert_eq!(s.plans.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["Balanced", "High performance"], "the copy is deleted");
            assert!(e.log.entries.is_empty());
            assert_eq!(e.notices, vec!["The power plan used before no longer exists: Balanced is active instead.".to_string()], "and it says so");
        }
        // the plan is still there but Windows refuses it: that is a failure, not a reason to pick another plan
        let (mut e, fake) = engine(true);
        assert_eq!(e.apply(&["plan_ultimate"]).applied, vec!["plan_ultimate"]);
        fake.poke(|s| s.fail.push(format!("plan active {}", guids::BALANCED)));
        assert_eq!(e.undo_all().len(), 1);
        assert!(e.notices.is_empty() && e.log.entries.len() == 1);
        let s = fake.snapshot();
        assert!(s.plans.iter().any(|p| p.guid == s.active && p.name == "Ultimate Performance"), "no other plan picked");
    }

    /// W2c: the DirectX settings value comes back exactly as it was: an empty string stays an empty string, a value
    /// of another type gets its type and bytes back, one that didn't exist is deleted again.
    #[test]
    fn the_directx_value_comes_back_exactly() {
        use crate::backend::fake::rkey;
        let k = rkey(Hive::User, DX_PATH, DX_NAME);
        let cases = [
            Some(Val::Sz(String::new())),
            Some(Val::Raw { ty: 2, data: utf16("AutoHDREnable=1;\0") }),
            Some(Val::Sz("AutoHDREnable=1".into())),
            Some(Val::Dword(3)),
            Some(Val::Bin(vec![1, 2, 3])),
            None,
        ];
        for v in &cases {
            for order in ["all", "first-first", "last-first"] {
                let (mut e, fake) = engine(true);
                fake.poke(|s| match v {
                    Some(v) => {
                        s.reg.insert(k.clone(), v.clone());
                    }
                    None => {
                        s.reg.remove(&k);
                    }
                });
                let r = e.apply(&["windowed_opt", "vrr"]);
                assert_eq!((r.applied.len(), r.failed.len()), (2, 0), "{v:?}");
                let fails = match order {
                    "all" => e.undo_all().len(),
                    "first-first" => e.undo("windowed_opt").len() + e.undo("vrr").len(),
                    _ => e.undo("vrr").len() + e.undo("windowed_opt").len(),
                };
                assert_eq!(fails, 0);
                assert_eq!(fake.snapshot().reg.get(&k), v.as_ref(), "was {v:?}, undone {order}");
            }
        }
        // the whole value is written back only with a type Windows defines, like any other raw value
        let weird = Before::DxFlag { name: "VRROptimizeEnable".into(), old: None, whole: Whole::Was(Val::Raw { ty: 0x1234, data: vec![1] }) };
        assert!(!weird.trusted());
    }

    /// W2d: registry keys that applying had to create are removed again by undo when they are empty; a key that
    /// existed, or that holds something else by then, stays.
    #[test]
    fn keys_that_apply_made_are_removed_by_undo() {
        use crate::backend::fake::{kkey, rkey};
        let serialize = kkey(Hive::User, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize");
        let (dx, dx_user) = (kkey(Hive::User, r"Software\Microsoft\DirectX"), kkey(Hive::User, DX_PATH));
        let ids = ["startup_delay_off", "windowed_opt", "vrr"];
        for order in ["all", "one by one"] {
            let (mut e, fake) = engine(true);
            // no DirectX key at all on this PC: applying makes two levels of keys
            fake.poke(|s| {
                s.reg.remove(&rkey(Hive::User, DX_PATH, DX_NAME));
                s.keys.retain(|k| !k.starts_with(&dx));
            });
            let start = fake.snapshot().keys;
            assert!(!start.contains(&serialize) && !start.contains(&dx));
            assert!(e.apply(&ids).failed.is_empty());
            let now = fake.snapshot().keys;
            assert!(now.contains(&serialize) && now.contains(&dx) && now.contains(&dx_user), "made by apply");
            let fails = if order == "all" { e.undo_all().len() } else { ids.iter().map(|id| e.undo(id).len()).sum() };
            assert_eq!(fails, 0);
            assert_eq!(fake.snapshot().keys, start, "undone {order}: the keys apply made are gone, the others are there");
        }
        // something else wrote into the key meanwhile: it stays
        let (mut e, fake) = engine(true);
        assert!(e.apply(&["startup_delay_off"]).failed.is_empty());
        fake.reg_set(Hive::User, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize", "Other", &Val::Dword(1)).unwrap();
        assert!(e.undo_all().is_empty());
        assert!(fake.snapshot().keys.contains(&serialize), "a key holding another value stays");
        // undo.json can be edited by any program: a key to remove is only ever the value's own key or one above it
        let path = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize";
        let entry = |made: &str| Before::Reg { hive: Hive::User, path: path.into(), name: "StartupDelayInMSec".into(), old: None, made: Some(made.into()) };
        assert!(entry(r"Software\Microsoft\Windows\CurrentVersion\Explorer").trusted());
        assert!(entry(path).trusted());
        for bad in [r"Software\Microsoft\Windows\CurrentVersion\Run", r"Software\Microsoft\Windows\CurrentVersion\Explorer\Serial", r"Software\Policies", ""] {
            assert!(!entry(bad).trusted(), "{bad}");
        }
    }
}
