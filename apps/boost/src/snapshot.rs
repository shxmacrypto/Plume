//! Snapshots: before every Apply, every processor or graphics card change, Undo everything and every restore, Plume
//! Boost writes what the settings it manages are at that moment into
//! `%LOCALAPPDATA%\Plume\Boost\Snapshots\<yyyy-mm-dd hh-mm-ss>\`:
//!
//! - `registry.reg`: every registry value Plume Boost can change, under its key ("Name"=- when it didn't exist),
//!   readable by regedit (a double click restores it);
//! - `power-<GUID>.pow`: each power plan, exported by Windows itself (`powercfg /export`), and `power.json`: the
//!   active plan and the processor settings Plume Boost manages in every plan;
//! - `services.json`: the start type of the services Plume Boost manages;
//! - `gpu.json`: each graphics card's settings;
//! - `undo.json`: a copy of Plume Boost's undo log;
//! - `snapshot.json`: when and why, and what it holds; `README.txt`: how to restore it (English and French).
//!
//! All of it goes through the backend, so in tests the imaginary PC writes imaginary exports. Restoring compares each
//! saved value with the PC and changes only what differs, after taking a snapshot of its own.

use crate::{
    backend::{Fail, Hive, Raw, Shared, guids},
    gpu::Tuning,
    regfile::{self, Key, Line},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

/// The processor settings saved for every plan.
pub const POWER_SETTINGS: [&str; 12] = [
    guids::PROC_MIN,
    guids::PROC_MAX,
    guids::BOOST_MODE,
    guids::EPP,
    guids::PARK_MIN,
    // the faster cores of a hybrid processor
    guids::PROC_MIN_1,
    guids::PROC_MIN_2,
    guids::PROC_MAX_1,
    guids::PROC_MAX_2,
    guids::EPP_1,
    guids::EPP_2,
    guids::PARK_MIN_1,
];
/// The power settings whose visibility Plume Boost can change.
pub const ATTRIB_SETTINGS: [&str; 3] = [guids::BOOST_MODE, guids::EPP, guids::PARK_MIN];
pub const SERVICES: [&str; 2] = ["SysMain", "WSearch"];
/// Snapshots kept on this PC (Plume Backup keeps its own copies).
pub const KEEP: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Why {
    Apply,
    Processor,
    Gpu,
    UndoAll,
    Restore,
}

impl Why {
    pub fn text(self) -> &'static str {
        use crate::i18n::tf;
        match self {
            Why::Apply => tf("Before applying tweaks", "Avant d'appliquer des réglages"),
            Why::Processor => tf("Before a processor change", "Avant un changement du processeur"),
            Why::Gpu => tf("Before a graphics card change", "Avant un changement de la carte graphique"),
            Why::UndoAll => tf("Before Undo everything", "Avant Tout annuler"),
            Why::Restore => tf("Before restoring a snapshot", "Avant de restaurer un instantané"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub time: u64,
    pub why: Why,
    /// A few words on what was about to change ("3 tweaks", "Maximum processor state"…).
    pub detail: String,
    pub reg_values: usize,
    pub plans: usize,
    pub services: usize,
    pub gpus: usize,
    /// Plans Windows couldn't export (still in power.json).
    pub export_failures: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlanSave {
    pub guid: String,
    pub name: String,
    /// setting GUID → (plugged in, on battery)
    pub settings: BTreeMap<String, (Option<u32>, Option<u32>)>,
    /// The .pow file, when Windows exported it.
    pub file: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PowerSave {
    pub active: String,
    pub plans: Vec<PlanSave>,
    pub attribs: BTreeMap<String, u32>,
    /// Windows 11's power mode, plugged in and on battery (None: this Windows has none, or an older snapshot).
    #[serde(default)]
    pub modes: [Option<String>; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GpuSave {
    pub card: String,
    pub name: String,
    pub tuning: Tuning,
}

pub fn root() -> PathBuf {
    crate::settings::data_dir().join("Snapshots")
}

/// "2026-11-11 14-30-05" in local time.
pub fn stamp() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Every registry value Plume Boost can change, grouped by key.
pub fn managed_values() -> Vec<(Hive, String, Vec<String>)> {
    let mut out: Vec<(Hive, String, Vec<String>)> = Vec::new();
    for (hive, path, name) in crate::tweaks::registry_values() {
        match out.iter_mut().find(|(h, p, _)| *h == hive && p.eq_ignore_ascii_case(&path)) {
            Some(k) => {
                if !k.2.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                    k.2.push(name);
                }
            }
            None => out.push((hive, path, vec![name])),
        }
    }
    out
}

fn write_json<T: Serialize>(p: &Path, v: &T) -> std::io::Result<()> {
    std::fs::write(p, serde_json::to_vec_pretty(v).unwrap_or_default())
}

fn read_json<T: for<'a> Deserialize<'a>>(p: &Path) -> Option<T> {
    std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

/// A file of a snapshot: None when that snapshot has none (made by an older version). There but unreadable is an error: what
/// it held is never taken for "nothing to put back".
fn part<T: for<'a> Deserialize<'a>>(dir: &Path, name: &str) -> Result<Option<T>, String> {
    match std::fs::read(dir.join(name)) {
        Ok(b) => serde_json::from_slice(&b).map(Some).map_err(|e| format!("{name}: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{name}: {e}")),
    }
}

/// The words when a snapshot is gone or damaged.
pub fn unreadable_text() -> &'static str {
    crate::i18n::tf("Nothing was restored: this snapshot can no longer be read.", "Rien n'a été restauré : cet instantané n'est plus lisible.")
}

/// Takes a snapshot now. Returns its folder.
pub fn take(be: &Shared, why: Why, detail: &str) -> std::io::Result<PathBuf> {
    take_in(be, &root(), why, detail)
}

/// The snapshot before snapshot `dir` is restored: `dir` stays, however old it is.
pub fn take_before_restoring(be: &Shared, detail: &str, dir: &Path) -> std::io::Result<PathBuf> {
    let root = root();
    let new = write_in(be, &root, Why::Restore, detail)?;
    prune(&root, &new, Some(dir));
    Ok(new)
}

pub fn take_in(be: &Shared, root: &Path, why: Why, detail: &str) -> std::io::Result<PathBuf> {
    let new = write_in(be, root, why, detail)?;
    prune(root, &new, None);
    Ok(new)
}

fn write_in(be: &Shared, root: &Path, why: Why, detail: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(root)?;
    let base = stamp();
    let mut dir = root.join(&base);
    let mut n = 2;
    while dir.exists() {
        dir = root.join(format!("{base} ({n})"));
        n += 1;
    }
    let tmp = root.join(format!(".{}.partial", dir.file_name().unwrap_or_default().to_string_lossy()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;

    // registry
    let mut keys = Vec::new();
    let mut reg_values = 0;
    for (hive, path, names) in managed_values() {
        let lines: Vec<Line> = names
            .iter()
            .map(|n| match be.reg_values(hive, &path).and_then(|vs| vs.into_iter().find(|v| v.name.eq_ignore_ascii_case(n))) {
                Some(raw) => Line::Set(Raw { name: n.clone(), ..raw }),
                None => Line::Delete(n.clone()),
            })
            .collect();
        reg_values += lines.len();
        keys.push(Key { hive, path, lines });
    }
    std::fs::write(tmp.join("registry.reg"), regfile::bytes(&keys))?;

    // power plans
    let mut power = PowerSave { active: be.active_plan().unwrap_or_default(), ..Default::default() };
    let mut export_failures = 0;
    for p in be.plans() {
        let file = format!("power-{}.pow", p.guid);
        let exported = be.power_export(&p.guid, &tmp.join(&file)).is_ok();
        if !exported {
            export_failures += 1;
        }
        let settings = POWER_SETTINGS
            .iter()
            .map(|s| (s.to_string(), (be.power_get(&p.guid, guids::SUB_PROCESSOR, s, true), be.power_get(&p.guid, guids::SUB_PROCESSOR, s, false))))
            .collect();
        power.plans.push(PlanSave { guid: p.guid, name: p.name, settings, file: exported.then_some(file) });
    }
    for s in ATTRIB_SETTINGS {
        if let Some(a) = be.power_attrib(guids::SUB_PROCESSOR, s) {
            power.attribs.insert(s.to_string(), a);
        }
    }
    power.modes = [true, false].map(|ac| be.power_mode(ac).map(String::from));
    write_json(&tmp.join("power.json"), &power)?;

    // services
    let services: BTreeMap<String, u32> = SERVICES.iter().filter_map(|s| be.service_start(s).map(|v| (s.to_string(), v))).collect();
    write_json(&tmp.join("services.json"), &services)?;

    // graphics cards
    let gpus: Vec<GpuSave> =
        be.gpus().into_iter().filter(|c| c.caps.tunable()).filter_map(|c| be.gpu_get(&c.id).map(|t| GpuSave { card: c.id, name: c.name, tuning: t })).collect();
    write_json(&tmp.join("gpu.json"), &gpus)?;

    let undo = crate::settings::data_dir().join("undo.json");
    if undo.is_file() {
        std::fs::copy(&undo, tmp.join("undo.json"))?;
    }
    let m = Manifest {
        time: crate::engine::now(),
        why,
        detail: detail.to_string(),
        reg_values,
        plans: power.plans.len(),
        services: services.len(),
        gpus: gpus.len(),
        export_failures,
    };
    write_json(&tmp.join("snapshot.json"), &m)?;
    std::fs::write(tmp.join("README.txt"), readme(&m, dir.file_name().unwrap_or_default().to_string_lossy().as_ref()))?;
    std::fs::rename(&tmp, &dir)?;
    Ok(dir)
}

fn readme(m: &Manifest, name: &str) -> String {
    format!(
        "Plume Boost snapshot {name}\r\n\
         {why_en}{detail}\r\n\
         \r\n\
         What it holds: {r} registry values (registry.reg), {p} power plans (power-*.pow and power.json),\r\n\
         {s} service start types (services.json), {g} graphics card settings (gpu.json), and Plume Boost's undo log\r\n\
         (undo.json).\r\n\
         \r\n\
         How to restore it:\r\n\
         - Easiest: Plume Boost > Changes > Snapshots > Restore this snapshot. It takes a snapshot of the current\r\n\
           settings first and changes only what differs.\r\n\
         - By hand: double-click registry.reg (values marked =- are removed); for a power plan,\r\n\
           powercfg /import \"power-<GUID>.pow\" <GUID> in a command prompt run as administrator; services in\r\n\
           services.msc (2 = Automatic, 3 = Manual, 4 = Disabled); graphics card values from gpu.json in Plume Boost\r\n\
           or the maker's app.\r\n\
         \r\n\
         ----\r\n\
         \r\n\
         Instantané de Plume Boost {name}\r\n\
         {why_fr}{detail}\r\n\
         \r\n\
         Contenu : {r} valeurs du Registre (registry.reg), {p} modes d'alimentation (power-*.pow et power.json),\r\n\
         {s} types de démarrage de services (services.json), {g} réglages de carte graphique (gpu.json) et le journal\r\n\
         d'annulation de Plume Boost (undo.json).\r\n\
         \r\n\
         Pour le restaurer :\r\n\
         - Le plus simple : Plume Boost > Changements > Instantanés > Restaurer cet instantané. Un instantané des\r\n\
           réglages actuels est pris d'abord, et seul ce qui diffère est changé.\r\n\
         - À la main : double-cliquez sur registry.reg (les valeurs marquées =- sont supprimées) ; pour un mode\r\n\
           d'alimentation, powercfg /import \"power-<GUID>.pow\" <GUID> dans une invite de commandes en administrateur ;\r\n\
           les services dans services.msc (2 = Automatique, 3 = Manuel, 4 = Désactivé) ; les valeurs de la carte\r\n\
           graphique de gpu.json dans Plume Boost ou l'application du fabricant.\r\n",
        why_en = match m.why {
            Why::Apply => "Taken before applying tweaks",
            Why::Processor => "Taken before a processor change",
            Why::Gpu => "Taken before a graphics card change",
            Why::UndoAll => "Taken before Undo everything",
            Why::Restore => "Taken before restoring another snapshot",
        },
        why_fr = match m.why {
            Why::Apply => "Pris avant d'appliquer des réglages",
            Why::Processor => "Pris avant un changement du processeur",
            Why::Gpu => "Pris avant un changement de la carte graphique",
            Why::UndoAll => "Pris avant Tout annuler",
            Why::Restore => "Pris avant de restaurer un autre instantané",
        },
        detail = if m.detail.is_empty() { String::new() } else { format!(": {}", m.detail) },
        r = m.reg_values,
        p = m.plans,
        s = m.services,
        g = m.gpus,
    )
}

/// Only the newest KEEP snapshots stay on this PC, and always the one just made (`new`: the clock may have been set back
/// since the others) and the one about to be restored (`keep`).
fn prune(root: &Path, new: &Path, keep: Option<&Path>) {
    let others = list_in(root).into_iter().filter(|(d, _)| d != new);
    for (dir, _) in others.skip(KEEP - 1).filter(|(d, _)| Some(d.as_path()) != keep) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The snapshots, newest first.
pub fn list() -> Vec<(PathBuf, Manifest)> {
    list_in(&root())
}

pub fn list_in(root: &Path) -> Vec<(PathBuf, Manifest)> {
    let mut v: Vec<(PathBuf, Manifest)> = std::fs::read_dir(root)
        .map(|rd| {
            rd.flatten().filter(|e| e.path().is_dir()).filter_map(|e| read_json::<Manifest>(&e.path().join("snapshot.json")).map(|m| (e.path(), m))).collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.1.time.cmp(&a.1.time).then(b.0.cmp(&a.0)));
    v
}

// ───────────────────────── restoring ─────────────────────────

/// One difference between a snapshot and the PC now.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// `raw` None: remove the value.
    Reg {
        hive: Hive,
        path: String,
        name: String,
        raw: Option<Raw>,
    },
    /// A plan that no longer exists, imported back from its .pow file.
    Import {
        plan: String,
        name: String,
        file: PathBuf,
    },
    Power {
        plan: String,
        setting: String,
        ac: bool,
        val: u32,
    },
    Active(String),
    /// A power plan Plume Boost made since: it was not there.
    Remove {
        plan: String,
        name: String,
    },
    Attrib {
        setting: String,
        val: u32,
    },
    /// Windows 11's power mode.
    Mode {
        ac: bool,
        mode: String,
    },
    Service {
        name: String,
        start: u32,
    },
    Gpu {
        card: String,
        name: String,
        tuning: Tuning,
    },
    /// Something in the snapshot Plume Boost never changes (the folder was edited by another program): shown, never
    /// made.
    Refused(String),
}

impl Change {
    pub fn needs_admin(&self) -> bool {
        matches!(self, Change::Reg { hive: Hive::Machine, .. } | Change::Service { .. } | Change::Attrib { .. } | Change::Import { .. })
    }
    pub fn describe(&self) -> String {
        use crate::i18n::tf;
        match self {
            Change::Reg { hive, path, name, raw } => match raw.as_ref().and_then(Raw::to_val) {
                Some(v) => format!("{}\\{path}\\{name} = {}", hive.short(), v.show()),
                None if raw.is_some() => format!("{}\\{path}\\{name}", hive.short()),
                None => format!("{}\\{path}\\{name} {}", hive.short(), tf("removed", "supprimée")),
            },
            Change::Import { name, .. } => format!("{} \"{name}\"", tf("Power plan brought back:", "Mode d'alimentation recréé :")),
            Change::Power { setting, ac, val, .. } => format!("{} ({}) = {val}", crate::engine::setting_name(setting), crate::engine::supply_name(*ac)),
            Change::Mode { ac, mode } => {
                format!("{} ({}) = {}", crate::engine::mode_title(), crate::engine::supply_name(*ac), crate::engine::mode_name(mode))
            }
            Change::Active(g) => format!("{}: {g}", crate::i18n::tr("Active power plan")),
            Change::Remove { name, .. } => {
                format!("{} \"{name}\"", tf("Power plan made by Plume Boost, removed:", "Mode d'alimentation créé par Plume Boost, supprimé :"))
            }
            Change::Attrib { setting, val } => format!(
                "{}: {}",
                crate::engine::setting_name(setting),
                if *val == 0 { tf("shown in Windows' power options", "visible dans les options d'alimentation") } else { tf("hidden", "masqué") }
            ),
            Change::Service { name, start } => format!("{} {name}: {}", crate::i18n::tr("Service"), crate::engine::start_name(*start)),
            Change::Gpu { name, tuning, .. } => format!("{name}: {}", tuning.describe()),
            Change::Refused(what) => format!("{what}: {}", crate::engine::refused_text()),
        }
    }
}

fn same_value(now: Option<&Raw>, want: &Raw) -> bool {
    match now {
        Some(n) => n.ty == want.ty && n.data == want.data || (n.to_val().is_some() && n.to_val() == want.to_val()),
        None => false,
    }
}

/// What restoring this snapshot would change on the PC now (nothing is changed). `made`: the power plans Plume Boost
/// made that are still there (see [`crate::engine::Engine::made_plans`]). An error when a file of it can't be read.
pub fn plan(be: &Shared, dir: &Path, made: &[String]) -> Result<Vec<Change>, String> {
    let mut out = Vec::new();
    let reg = std::fs::read(dir.join("registry.reg")).map_err(|e| format!("registry.reg: {e}"))?;
    let keys = regfile::parse_bytes(&reg);
    // (each snapshot has some: every value Plume Boost can change is there, or its absence)
    if keys.is_empty() {
        return Err("registry.reg: empty".into());
    }
    for k in keys {
        let now = be.reg_values(k.hive, &k.path).unwrap_or_default();
        for l in k.lines {
            let cur = now.iter().find(|v| v.name.eq_ignore_ascii_case(l.name()));
            match l {
                Line::Set(raw) if !same_value(cur, &raw) => {
                    out.push(Change::Reg { hive: k.hive, path: k.path.clone(), name: raw.name.clone(), raw: Some(raw) })
                }
                Line::Delete(name) if cur.is_some() => out.push(Change::Reg { hive: k.hive, path: k.path.clone(), name, raw: None }),
                _ => {}
            }
        }
    }
    if let Some(p) = part::<PowerSave>(dir, "power.json")? {
        let plans_now = be.plans();
        for ps in &p.plans {
            let exists = plans_now.iter().any(|x| x.guid == ps.guid);
            if !exists {
                match &ps.file {
                    Some(f) => out.push(Change::Import { plan: ps.guid.clone(), name: ps.name.clone(), file: dir.join(f) }),
                    None => continue,
                }
            }
            for (setting, (ac, dc)) in &ps.settings {
                for (is_ac, want) in [(true, ac), (false, dc)] {
                    if let Some(v) = want
                        && (!exists || be.power_get(&ps.guid, guids::SUB_PROCESSOR, setting, is_ac) != Some(*v))
                    {
                        out.push(Change::Power { plan: ps.guid.clone(), setting: setting.clone(), ac: is_ac, val: *v });
                    }
                }
            }
        }
        if !p.active.is_empty() && be.active_plan().as_deref() != Some(p.active.as_str()) {
            out.push(Change::Active(p.active.clone()));
        }
        if !p.plans.is_empty() {
            for x in plans_now.iter().filter(|x| made.contains(&x.guid) && !p.plans.iter().any(|ps| ps.guid == x.guid)) {
                out.push(Change::Remove { plan: x.guid.clone(), name: x.name.clone() });
            }
        }
        for (s, a) in &p.attribs {
            if be.power_attrib(guids::SUB_PROCESSOR, s) != Some(*a) {
                out.push(Change::Attrib { setting: s.clone(), val: *a });
            }
        }
        for (ac, want) in [true, false].into_iter().zip(&p.modes) {
            // (a snapshot of another Windows: this one may have no power mode)
            if let (Some(want), Some(now)) = (want, be.power_mode(ac))
                && !want.eq_ignore_ascii_case(now)
            {
                out.push(Change::Mode { ac, mode: want.clone() });
            }
        }
    }
    if let Some(sv) = part::<BTreeMap<String, u32>>(dir, "services.json")? {
        for (n, v) in sv {
            if be.service_start(&n) != Some(v) {
                out.push(Change::Service { name: n, start: v });
            }
        }
    }
    if let Some(gs) = part::<Vec<GpuSave>>(dir, "gpu.json")? {
        let cards = be.gpus();
        for g in gs {
            if let Some(c) = cards.iter().find(|c| c.id == g.card) {
                let want = c.caps.clamp(&g.tuning);
                if be.gpu_get(&g.card).is_some_and(|now| now != want) {
                    out.push(Change::Gpu { card: g.card, name: g.name, tuning: want });
                }
            }
        }
    }
    Ok(out.into_iter().map(vet).collect())
}

/// The change itself when Plume Boost could have saved it, [`Change::Refused`] otherwise (see
/// [`crate::engine::managed_reg`]).
fn vet(c: Change) -> Change {
    use crate::engine::{is_guid, managed_power, managed_reg, managed_service, managed_start};
    let ok = match &c {
        // a value only with a registry type Windows defines (REG_NONE 0 … REG_QWORD 11), like the undo log
        Change::Reg { hive, path, name, raw } => managed_reg(*hive, path, name) && raw.as_ref().is_none_or(|r| r.ty <= 11),
        // only the plan's own export, in the snapshot folder itself
        Change::Import { plan, file, .. } => {
            is_guid(plan)
                && file.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&format!("power-{plan}.pow")))
                && file.parent().and_then(|d| d.file_name()).is_some()
                && !file.components().any(|x| matches!(x, std::path::Component::ParentDir))
        }
        Change::Power { plan, setting, .. } => is_guid(plan) && managed_power(setting, false),
        Change::Active(g) => is_guid(g),
        Change::Remove { plan, .. } => is_guid(plan) && ![guids::BALANCED, guids::HIGH, guids::POWER_SAVER, guids::ULTIMATE].contains(&plan.as_str()),
        Change::Attrib { setting, val } => managed_power(setting, true) && *val <= 2,
        Change::Mode { mode, .. } => crate::backend::known_mode(mode).is_some(),
        Change::Service { name, start } => managed_service(name) && managed_start(*start),
        Change::Gpu { .. } | Change::Refused(_) => true,
    };
    if ok {
        return c;
    }
    let what = match &c {
        Change::Reg { hive, path, name, .. } => format!("{}\\{path}\\{name}", hive.short()),
        Change::Import { name, file, .. } => format!("{name} ({})", file.display()),
        Change::Service { name, start } => format!("{} {name} = {start}", crate::i18n::tr("Service")),
        other => other.describe(),
    };
    Change::Refused(what)
}

/// Makes the changes; returns those that failed. A plan is imported before its settings, the active plan is set
/// after them, and the plans to remove go last. A graphics card that refuses a part of its settings gets back what it had.
pub fn apply(be: &Shared, changes: &[Change]) -> Vec<(Change, Fail)> {
    let mut fails = Vec::new();
    let mut order: Vec<&Change> = changes.iter().collect();
    order.sort_by_key(|c| match c {
        Change::Import { .. } => 0,
        Change::Active(_) => 2,
        Change::Remove { .. } => 3,
        _ => 1,
    });
    for c in order {
        let r = match c {
            Change::Reg { hive, path, name, raw: Some(raw) } => be.reg_set_raw(*hive, path, &Raw { name: name.clone(), ..raw.clone() }),
            Change::Reg { hive, path, name, raw: None } => be.reg_del(*hive, path, name),
            Change::Import { plan, file, .. } => be.power_import(plan, file),
            Change::Power { plan, setting, ac, val } => be.power_set(plan, guids::SUB_PROCESSOR, setting, *ac, *val),
            Change::Active(g) => be.set_active_plan(g),
            Change::Attrib { setting, val } => be.set_power_attrib(guids::SUB_PROCESSOR, setting, *val),
            Change::Mode { ac, mode } => be.set_power_mode(*ac, mode),
            Change::Service { name, start } => be.set_service_start(name, *start),
            Change::Remove { plan, .. } => be.delete_plan(plan),
            Change::Gpu { card, tuning, .. } => {
                let before = be.gpu_get(card);
                crate::engine::going_back(be, card);
                be.gpu_set(card, tuning).inspect_err(|_| {
                    if let Some(b) = before.filter(|b| be.gpu_get(card).as_ref() != Some(b)) {
                        let _ = be.gpu_set(card, &b);
                    }
                })
            }
            Change::Refused(_) => Err(Fail::Other(crate::engine::refused_text().to_string())),
        };
        if let Err(f) = r {
            fails.push((c.clone(), f));
        }
    }
    fails
}

/// The undo log saved in a snapshot: an empty one when there was none then, an error when it can't be read.
pub fn saved_log(dir: &Path) -> Result<crate::engine::UndoLog, String> {
    part(dir, "undo.json").map(Option::unwrap_or_default)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{Backend, fake::Fake, fake::State, fake::fake_gpu};
    use crate::engine::Engine;
    use std::sync::Arc;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-boost-snap-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_snapshot_holds_everything_and_restores_it() {
        let state = State { admin: true, gpus: vec![fake_gpu("nvidia").unwrap(), fake_gpu("iris").unwrap()], ..State::default() };
        let fake = Arc::new(Fake::memory(state));
        let be: Shared = fake.clone();
        let root = dir("restore");
        let snap = take_in(&be, &root, Why::Apply, "test").unwrap();
        for f in ["registry.reg", "power.json", "services.json", "gpu.json", "snapshot.json", "README.txt"] {
            assert!(snap.join(f).is_file(), "{f} written");
        }
        assert!(snap.join(format!("power-{}.pow", guids::BALANCED)).is_file(), "each plan exported");
        let m = &list_in(&root)[0].1;
        assert_eq!((m.why, m.plans, m.services, m.gpus), (Why::Apply, 2, 2, 1), "the integrated card has nothing to save");
        let reg = String::from_utf16_lossy(
            &std::fs::read(snap.join("registry.reg")).unwrap()[2..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>(),
        );
        assert!(reg.contains("[HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows\\Dwm]") && reg.contains("=-"), "absent values are written as removals");
        assert!(plan(&be, &snap, &[]).unwrap().is_empty(), "nothing differs right after");

        // change things through the engine (tweaks, processor, card), then restore
        let mut e = Engine::new(be.clone(), None);
        let start = fake.snapshot();
        assert!(e.apply(&["plan_ultimate", "hags", "mpo_off", "sysmain_off", "visual_fx"]).failed.is_empty());
        e.set_power(guids::EPP, true, 80).unwrap();
        let mut t = be.gpu_get("nvidia-1-rtx4070").unwrap();
        t.knobs.insert(crate::gpu::Knob::CoreOffset, 150.0);
        t.fan = crate::gpu::Fan::Fixed(60);
        e.set_gpu("nvidia-1-rtx4070", &t).unwrap();
        be.set_power_attrib(guids::SUB_PROCESSOR, guids::EPP, 0).unwrap();
        let changes = plan(&be, &snap, &[]).unwrap();
        assert!(changes.iter().any(|c| matches!(c, Change::Active(_))));
        assert!(changes.iter().any(|c| matches!(c, Change::Gpu { .. })));
        assert!(changes.iter().any(|c| matches!(c, Change::Service { .. })));
        assert!(changes.iter().any(|c| c.needs_admin()));
        assert!(apply(&be, &changes).is_empty());
        assert!(plan(&be, &snap, &[]).unwrap().is_empty(), "everything is as in the snapshot");
        let end = fake.snapshot();
        assert_eq!((end.active.clone(), end.reg.clone(), end.services.clone(), end.attribs.clone()), (start.active, start.reg, start.services, start.attribs));
        assert_eq!(end.gpus[0].now, start.gpus[0].now);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The power mode goes with the rest; a snapshot made before Plume Boost knew it says nothing of it, and one that
    /// was edited cannot bring in another scheme.
    #[test]
    fn the_power_mode_is_restored() {
        let fake = Arc::new(Fake::memory(State::default()));
        let be: Shared = fake.clone();
        let root = dir("modes");
        be.set_power_mode(true, guids::MODE_PERFORMANCE).unwrap();
        let snap = take_in(&be, &root, Why::Processor, "").unwrap();
        be.set_power_mode(true, guids::MODE_EFFICIENCY).unwrap();
        let changes = plan(&be, &snap, &[]).unwrap();
        assert_eq!(changes, [Change::Mode { ac: true, mode: guids::MODE_PERFORMANCE.into() }]);
        assert!(!changes[0].needs_admin() && changes[0].describe().contains("Best performance"));
        assert_eq!(apply(&be, &changes), []);
        assert_eq!(be.power_mode(true), Some(guids::MODE_PERFORMANCE));

        let file = snap.join("power.json");
        let mut power: serde_json::Value = read_json(&file).unwrap();
        power["modes"][0] = guids::HIGH.into();
        write_json(&file, &power).unwrap();
        assert!(matches!(plan(&be, &snap, &[]).unwrap().as_slice(), [Change::Refused(_)]));
        power.as_object_mut().unwrap().remove("modes");
        write_json(&file, &power).unwrap();
        assert_eq!(plan(&be, &snap, &[]).unwrap(), [], "a snapshot of before");
        // a Windows without power modes has nothing to restore
        fake.test_event("no_modes");
        assert_eq!(plan(&be, &root.join(snap.file_name().unwrap()), &[]).unwrap(), []);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_deleted_plan_is_imported_back() {
        let fake = Arc::new(Fake::memory(State { admin: true, ..State::default() }));
        let be: Shared = fake.clone();
        let root = dir("import");
        // a plan that exists at snapshot time, then is deleted
        let g = "00000000-0000-4000-8000-00000000000a".to_string();
        be.duplicate_plan(guids::HIGH, &g).unwrap();
        be.power_set(&g, guids::SUB_PROCESSOR, guids::PROC_MAX, true, 90).unwrap();
        let snap = take_in(&be, &root, Why::Processor, "").unwrap();
        be.delete_plan(&g).unwrap();
        let changes = plan(&be, &snap, &[]).unwrap();
        assert!(matches!(changes[0], Change::Import { .. }) || changes.iter().any(|c| matches!(c, Change::Import { .. })));
        assert!(apply(&be, &changes).is_empty());
        assert_eq!(be.power_get(&g, guids::SUB_PROCESSOR, guids::PROC_MAX, true), Some(90));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Restoring the oldest snapshot when all the places are taken: the one taken just before doesn't push it out.
    #[test]
    fn the_snapshot_being_restored_stays() {
        let root = dir("oldest");
        let be: Shared = std::sync::Arc::new(crate::backend::fake::Fake::memory(Default::default()));
        let first = take_in(&be, &root, Why::Apply, "").unwrap();
        while list_in(&root).len() < KEEP {
            take_in(&be, &root, Why::Apply, "").unwrap();
        }
        let oldest = list_in(&root).pop().unwrap().0;
        assert_eq!(oldest, first);
        let new = write_in(&be, &root, Why::Restore, "").unwrap();
        prune(&root, &new, Some(&oldest));
        assert!(oldest.is_dir() && plan(&be, &oldest, &[]).is_ok());
        assert!(new.is_dir());
        // the next change makes room as before
        take_in(&be, &root, Why::Apply, "").unwrap();
        assert!(!oldest.exists() && list_in(&root).len() == KEEP);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// O1: a snapshot folder is writable by any program of the user; restoring it (as administrator) must only
    /// touch what Plume Boost itself saves there.
    #[test]
    fn a_tampered_snapshot_changes_only_managed_settings() {
        let fake = Arc::new(Fake::memory(State { admin: true, ..State::default() }));
        let be: Shared = fake.clone();
        let root = dir("tampered");
        let snap = take_in(&be, &root, Why::Apply, "").unwrap();
        let mut keys = regfile::parse_bytes(&std::fs::read(snap.join("registry.reg")).unwrap());
        let ifeo = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\sethc.exe";
        keys.push(Key {
            hive: Hive::Machine,
            path: ifeo.into(),
            lines: vec![Line::Set(Raw::from_val("Debugger", &crate::backend::Val::Sz("cmd.exe".into())))],
        });
        keys[0].lines.push(Line::Set(Raw::from_val("NotPlumes", &crate::backend::Val::Dword(1))));
        std::fs::write(snap.join("registry.reg"), regfile::bytes(&keys)).unwrap();
        let mut services: BTreeMap<String, u32> = read_json(&snap.join("services.json")).unwrap();
        services.insert("Spooler".into(), 4);
        write_json(&snap.join("services.json"), &services).unwrap();
        let mut power: PowerSave = read_json(&snap.join("power.json")).unwrap();
        power.plans.push(PlanSave {
            guid: "11111111-2222-3333-4444-555555555555".into(),
            name: "x".into(),
            settings: BTreeMap::new(),
            file: Some(r"..\..\elsewhere.pow".into()),
        });
        power.attribs.insert("00000000-0000-0000-0000-000000000000".into(), 0);
        write_json(&snap.join("power.json"), &power).unwrap();

        let changes = plan(&be, &snap, &[]).unwrap();
        let fails = apply(&be, &changes);
        let s = fake.snapshot();
        let bad: Vec<&String> = s
            .writes
            .iter()
            .filter(|w| ["image file", "notplumes", "spooler", "plan import", "00000000-"].iter().any(|x| w.to_lowercase().contains(x)))
            .collect();
        assert!(bad.is_empty(), "never written: {bad:?}");
        // shown before restoring, and reported as not put back
        let refused: Vec<&Change> = changes.iter().filter(|c| matches!(c, Change::Refused(_))).collect();
        assert_eq!(refused.len(), 4, "{changes:?}");
        assert!(refused.iter().any(|c| c.describe().contains("sethc.exe")));
        assert_eq!(fails.len(), 4, "{fails:?}");
        // what Plume Boost saves itself still restores
        be.set_service_start("SysMain", 4).unwrap();
        assert!(plan(&be, &snap, &[]).unwrap().iter().any(|c| matches!(c, Change::Service { name, start: 2 } if name == "SysMain")));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A managed value saved with a type Windows doesn't define is refused, as the undo log refuses it.
    #[test]
    fn a_value_of_an_unknown_type_is_refused() {
        let fake = Arc::new(Fake::memory(State { admin: true, ..State::default() }));
        let be: Shared = fake.clone();
        let root = dir("rawtype");
        let snap = take_in(&be, &root, Why::Apply, "").unwrap();
        let mut keys = regfile::parse_bytes(&std::fs::read(snap.join("registry.reg")).unwrap());
        let k = keys.iter_mut().find(|k| k.path.eq_ignore_ascii_case(r"SOFTWARE\Microsoft\Windows\Dwm")).unwrap();
        k.lines = vec![Line::Set(Raw { name: "OverlayTestMode".into(), ty: 0x20, data: vec![5, 0, 0, 0] })];
        std::fs::write(snap.join("registry.reg"), regfile::bytes(&keys)).unwrap();
        let changes = plan(&be, &snap, &[]).unwrap();
        assert!(changes.iter().any(|c| matches!(c, Change::Refused(w) if w.contains("OverlayTestMode"))), "{changes:?}");
        assert!(!changes.iter().any(|c| matches!(c, Change::Reg { name, .. } if name == "OverlayTestMode")));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A value that was not there when the snapshot was taken goes with the keys Plume Boost made for it, whether the
    /// whole snapshot came back (its list replaces the one of now) or a part of it (the two are joined).
    #[test]
    fn the_keys_made_since_go() {
        use crate::backend::fake::kkey;
        use crate::backend::{Hive, Val};
        let root = dir("made-keys");
        let path = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize";
        for (whole, other) in [(true, false), (false, false), (true, true)] {
            let fake = Arc::new(Fake::memory(State { admin: true, ..State::default() }));
            let be: Shared = fake.clone();
            let mut e = Engine::new(be.clone(), None);
            let start = fake.snapshot().keys;
            let snap = take_in(&be, &root, Why::Apply, "test").unwrap();
            assert!(e.apply(&["startup_delay_off", "windowed_opt"]).failed.is_empty());
            assert!(fake.snapshot().keys.contains(&kkey(Hive::User, path)));
            if other {
                be.reg_set(Hive::User, path, "Other", &Val::Dword(1)).unwrap();
            }
            assert!(apply(&be, &plan(&be, &snap, &[]).unwrap()).is_empty());
            // (nothing was changed when it was taken: its list is empty)
            let then = crate::engine::UndoLog::default();
            if whole {
                e.replace_log(then)
            } else {
                e.merge_log(then)
            }
            assert!(e.log.entries.is_empty(), "nothing left to undo");
            let now = fake.snapshot().keys;
            if other {
                assert!(now.contains(&kkey(Hive::User, path)), "a key holding something else stays");
            } else {
                assert_eq!(now, start, "whole: {whole}");
            }
        }
        let _ = std::fs::remove_dir_all(root);
    }

    /// Plume Boost made a copy of a hidden plan after the snapshot: restoring the snapshot takes it away, and only it.
    #[test]
    fn the_plan_copies_made_since_go() {
        let fake = Arc::new(Fake::memory(State { admin: true, ..State::default() }));
        let be: Shared = fake.clone();
        let root = dir("copies");
        let snap = take_in(&be, &root, Why::Apply, "").unwrap();
        let mut e = Engine::new(be.clone(), None);
        assert!(e.apply(&["plan_ultimate"]).failed.is_empty());
        let theirs = "11111111-2222-3333-4444-555555555555";
        be.duplicate_plan(guids::HIGH, theirs).unwrap();
        assert_eq!(be.plans().len(), 4);
        let changes = plan(&be, &snap, &e.made_plans()).unwrap();
        assert!(changes.iter().any(|c| matches!(c, Change::Remove { name, .. } if name == "Ultimate Performance")), "{changes:?}");
        assert_eq!(apply(&be, &changes), []);
        assert_eq!(be.active_plan().as_deref(), Some(guids::BALANCED));
        assert!(be.plans().iter().any(|p| p.guid == theirs), "a plan the person made stays");
        assert_eq!(be.plans().len(), 3);
        // the undo list still says a copy was made: nothing more to delete
        assert_eq!(e.undo_all(), []);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The clock is set back a year when 60 snapshots are there: the one just made is not the one thrown away.
    #[test]
    fn a_clock_set_back_does_not_lose_the_new_snapshot() {
        let be: Shared = Arc::new(Fake::memory(State::default()));
        let root = dir("clock");
        for _ in 0..KEEP {
            let d = take_in(&be, &root, Why::Gpu, "").unwrap();
            let mut m: Manifest = read_json(&d.join("snapshot.json")).unwrap();
            m.time += 365 * 86_400;
            write_json(&d.join("snapshot.json"), &m).unwrap();
        }
        let new = take_in(&be, &root, Why::Apply, "").unwrap();
        assert!(new.join("registry.reg").is_file());
        assert_eq!(list_in(&root).len(), KEEP);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn only_the_newest_are_kept() {
        let fake = Arc::new(Fake::memory(State::default()));
        let be: Shared = fake;
        let root = dir("prune");
        for _ in 0..KEEP + 3 {
            take_in(&be, &root, Why::Gpu, "").unwrap();
        }
        assert_eq!(list_in(&root).len(), KEEP);
        let _ = std::fs::remove_dir_all(&root);
    }
}
