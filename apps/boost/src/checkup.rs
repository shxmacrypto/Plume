//! "What slows this PC": what is known to hold a PC back, looked for on this one, each with what it costs (measured by
//! someone, and who) and what to do. Reads only: Plume Boost changes nothing here.
//!
//! [`Facts`] is what was read (`checkup_read.rs` on the PC, a JSON value on the imaginary one); [`judge`] turns it into
//! what is worth saying. A fact that could not be read is said as such, never guessed.

use crate::{
    backend::{Hive, RUN_KEY, Shared, guids},
    slower::{Rates, Screen},
};
use serde::{Deserialize, Serialize};

/// Memory modules in slots (not soldered).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sticks {
    pub used: u32,
    pub slots: u32,
    /// Soldered memory somewhere: the number of sticks then says nothing about the channels.
    pub soldered: bool,
}

/// A program and what it takes of the whole processor, %.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hog {
    pub name: String,
    pub pct: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Facts {
    pub rates: Rates,
    pub sticks: Option<Sticks>,
    /// Memory in use, and memory promised to programs out of what Windows can promise (with the page file), %.
    pub memory: Option<(f32, f32)>,
    /// The dedicated graphics card, when the PC has one next to an integrated one.
    pub card: Option<String>,
    /// Screens whose picture leaves through the integrated graphics: true for the screen of a laptop.
    pub through_igpu: Option<Vec<bool>>,
    /// Dedicated cards made for Resizable BAR: whether the processor sees all their memory.
    pub bar: Option<Vec<(String, bool)>>,
    /// Programs running now (their file names), and those that use the processor most.
    pub recorders: Option<Vec<String>>,
    pub hogs: Option<Vec<Hog>>,
    /// The lowest "% Performance Limit" of the last seconds (100: nothing holds the processor back).
    pub limit: Option<f32>,
    /// How many times in 7 days the PC's firmware slowed the processor (System log, event 37).
    pub firmware_limits: Option<u32>,
    /// The active plan, plugged in: the lowest maximum state of the kinds of cores, and the turbo.
    pub plan_max: Option<u32>,
    pub turbo: Option<bool>,
    /// Windows 11's power mode favours saving, plugged in (None: the plan has no power mode).
    pub saving_mode: Option<bool>,
    /// Windows' energy saver (battery saver before Windows 11 24H2) is on.
    pub energy_saver: Option<bool>,
    pub battery: bool,
    pub plugged: Option<bool>,
    /// Plugged in, and the battery still empties: milliwatts.
    pub drain_mw: Option<u32>,
    /// The disk of Windows: free space %, and whether it is an SSD.
    pub free_pct: Option<f32>,
    pub ssd: Option<bool>,
    /// Active antiviruses, Microsoft Defender included.
    pub antivirus: Option<Vec<String>>,
    /// Network cables that carry 100 Mb/s or less: name and speed.
    pub cables: Option<Vec<(String, u32)>>,
    /// Memory integrity is on.
    pub integrity: Option<bool>,
    /// The disk of Windows is encrypted (BitLocker or device encryption).
    pub encrypted: Option<bool>,
    /// Who made the PC, as its firmware says.
    pub maker: String,
    /// The files of the Startup folders: true for the one of all accounts.
    pub startup_files: Vec<(bool, String)>,
    /// What starts with Windows and is on: the Run keys and the Startup folders (not the Store's apps).
    pub starting: Vec<String>,
}

impl Facts {
    /// An imaginary PC where everything was read and nothing is wrong.
    pub fn good() -> Facts {
        Facts {
            sticks: Some(Sticks { used: 2, slots: 2, soldered: false }),
            memory: Some((40.0, 45.0)),
            bar: Some(vec![]),
            recorders: Some(vec![]),
            hogs: Some(vec![Hog { name: "chrome.exe".into(), pct: 3.0 }]),
            limit: Some(100.0),
            firmware_limits: Some(0),
            energy_saver: Some(false),
            plugged: Some(true),
            free_pct: Some(30.0),
            ssd: Some(true),
            antivirus: Some(vec!["Windows Defender".into()]),
            cables: Some(vec![]),
            integrity: Some(false),
            encrypted: Some(false),
            maker: "Imaginary".into(),
            ..Default::default()
        }
    }

    /// An imaginary laptop that has everything against it.
    pub fn bad() -> Facts {
        let card = || "NVIDIA GeForce RTX 4070 Laptop GPU".to_string();
        Facts {
            sticks: Some(Sticks { used: 1, slots: 2, soldered: false }),
            memory: Some((93.0, 88.0)),
            card: Some(card()),
            through_igpu: Some(vec![true, false]),
            bar: Some(vec![(card(), false)]),
            recorders: Some(vec!["OBS Studio".into()]),
            hogs: Some(vec![Hog { name: "encoder.exe".into(), pct: 31.0 }]),
            limit: Some(62.0),
            firmware_limits: Some(9),
            energy_saver: Some(true),
            drain_mw: Some(11_400),
            free_pct: Some(3.0),
            ssd: Some(false),
            antivirus: Some(vec!["Windows Defender".into(), "Antivirus One".into(), "Antivirus Two".into()]),
            cables: Some(vec![("Ethernet".into(), 100)]),
            integrity: Some(true),
            encrypted: Some(true),
            maker: "ASUSTeK COMPUTER INC.".into(),
            startup_files: ["Chat", "Launcher One", "Launcher Two", "Printer", "Updater", "Cloud", "Mouse", "Keyboard", "Notes"]
                .map(|n| (false, format!("{n}.lnk")))
                .into(),
            ..Facts::good()
        }
    }
}

/// What the Run keys and the Startup folders start at sign-in, without what the person switched off in Windows' Settings
/// or Task Manager (an odd first byte next to it).
fn starting(be: &Shared, files: &[(bool, String)]) -> Vec<String> {
    const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
    let approved = |hive: Hive, list: &str| {
        let off: Vec<String> = be
            .reg_values(hive, &format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\{list}"))
            .unwrap_or_default()
            .into_iter()
            .filter(|v| v.data.first().is_some_and(|b| b & 1 == 1))
            .map(|v| v.name.to_lowercase())
            .collect();
        move |name: &str| !off.contains(&name.to_lowercase())
    };
    let mut out: Vec<String> = Vec::new();
    for (hive, key, list) in [(Hive::User, RUN_KEY, "Run"), (Hive::Machine, RUN_KEY, "Run"), (Hive::Machine, RUN32, "Run32")] {
        let on = approved(hive, list);
        // (a value without a name, or that is no text, starts nothing)
        let run = be.reg_values(hive, key).unwrap_or_default().into_iter().filter(|v| matches!(v.ty, 1 | 2) && !v.name.is_empty() && on(&v.name));
        out.extend(run.map(|v| short_name(&v.name)));
    }
    let (mine, all) = (approved(Hive::User, "StartupFolder"), approved(Hive::Machine, "StartupFolder"));
    out.extend(files.iter().filter(|(common, f)| if *common { all(f) } else { mine(f) }).map(|(_, f)| short_name(f.rsplit_once('.').map_or(f, |n| n.0))));
    out.sort_by_key(|n| n.to_lowercase());
    out.dedup();
    out
}

/// A name of the Run key without the number some programs put after it ("MicrosoftEdgeAutoLaunch_5EFC0E…"), and never long.
fn short_name(name: &str) -> String {
    let plain = match name.rsplit_once('_') {
        Some((n, id)) if id.len() >= 16 && id.bytes().all(|b| b.is_ascii_hexdigit()) && !n.is_empty() => n,
        _ => name,
    };
    if plain.chars().count() > 30 { plain.chars().take(29).chain(['…']).collect() } else { plain.into() }
}

/// Everything the page needs from this PC: what [`Backend::facts`] reads, the rates, and the active plan.
pub fn look(be: &Shared) -> Facts {
    let mut f = be.facts();
    let plan = be.active_plan().unwrap_or_default();
    let get = |s: &str| be.power_get(&plan, guids::SUB_PROCESSOR, s, true);
    f.plan_max = guids::for_classes(guids::PROC_MAX, be.core_classes()).into_iter().filter_map(get).min();
    f.turbo = get(guids::BOOST_MODE).map(|v| v != 0);
    f.saving_mode = be.power_mode(true).filter(|_| crate::backend::plan_has_modes(be, &plan)).map(|m| m == guids::MODE_EFFICIENCY);
    f.starting = starting(be, &f.startup_files);
    (f.rates, f.battery) = (be.rates(), be.has_battery());
    f
}

/// Something that slows the PC, or that is worth knowing.
#[derive(Clone, Debug, PartialEq)]
pub enum Brake {
    ThroughIgpu { laptop: bool, card: String },
    OneStick,
    MemorySpeed(u32, u32),
    MemoryFull(f32),
    SmallBar(String),
    Capped { max: u32 },
    NoTurbo,
    EnergySaver,
    SavingMode,
    Limited { now: Option<f32>, times: u32 },
    WeakCharger(u32),
    OnBattery,
    Recorder(String),
    Hog(Hog),
    TwoAntivirus(Vec<String>),
    Screen(usize, Screen),
    HardDisk,
    DiskFull(f32),
    Cable(String, u32),
    // worth knowing
    Integrity,
    Encrypted,
    Antivirus(String),
    MakerMode(&'static str),
    Startup(Vec<String>),
}

/// What was looked at (one line each when all is well, or when it could not be read).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Screens,
    Path,
    Sticks,
    MemorySpeed,
    MemoryUse,
    Bar,
    Plan,
    Saver,
    Limits,
    Power,
    Recorders,
    Hogs,
    Antivirus,
    Disk,
    Cables,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub found: Vec<Brake>,
    pub know: Vec<Brake>,
    pub fine: Vec<Check>,
    pub unread: Vec<Check>,
}

/// A program that takes this much of the whole processor for some seconds is said.
const HOG_PCT: f32 = 15.0;
const MEMORY_PCT: f32 = 90.0;
const FREE_PCT: f32 = 5.0;
/// Below this "% Performance Limit", or from this many slowdowns by the firmware in a week.
const LIMIT_PCT: f32 = 95.0;
const LIMIT_TIMES: u32 = 3;
/// A battery that gives less than this while plugged in is only being looked after by the PC.
const DRAIN_MW: u32 = 2000;

/// This many programs that start with Windows are worth a look.
const STARTUP_MANY: usize = 8;

const DEFENDER: [&str; 2] = ["Windows Defender", "Microsoft Defender"];

/// The app of the maker of a laptop where its performance mode is chosen.
pub fn maker_app(maker: &str) -> Option<&'static str> {
    let m = maker.to_lowercase();
    [
        ("asus", "MyASUS / Armoury Crate"),
        ("micro-star", "MSI Center"),
        ("msi", "MSI Center"),
        ("lenovo", "Lenovo Vantage"),
        ("dell", "My Dell / Dell Power Manager"),
        ("alienware", "Alienware Command Center"),
        ("hewlett", "myHP / OMEN Gaming Hub"),
        ("hp", "myHP / OMEN Gaming Hub"),
        ("acer", "Acer Care Center / PredatorSense"),
        ("samsung", "Samsung Settings"),
        ("razer", "Razer Synapse"),
        ("gigabyte", "Gigabyte Control Center"),
        ("lg electronics", "LG Smart Assistant"),
        ("huawei", "PC Manager"),
    ]
    .iter()
    .find(|(k, _)| m.starts_with(k))
    .map(|(_, app)| *app)
}

/// What the facts say: the brakes by order of what they usually cost.
pub fn judge(f: &Facts) -> Report {
    let mut r = Report::default();
    // each check: not here (None), or what it found (nothing: fine)
    let mut check = |c: Check, read: bool, found: Vec<Brake>| {
        if !found.is_empty() {
            r.found.extend(found);
        } else if read {
            r.fine.push(c);
        } else {
            r.unread.push(c);
        }
    };

    if let Some(card) = &f.card {
        let screens = f.through_igpu.clone().unwrap_or_default();
        // (one word is enough for several screens of the same kind)
        let found = [true, false].into_iter().filter(|k| screens.contains(k)).map(|laptop| Brake::ThroughIgpu { laptop, card: card.clone() }).collect();
        check(Check::Path, f.through_igpu.is_some(), found);
    }
    let one = f.sticks.as_ref().is_some_and(|s| s.used == 1 && s.slots > 1 && !s.soldered);
    check(Check::Sticks, f.sticks.is_some(), one.then_some(Brake::OneStick).into_iter().collect());
    let slow = f.rates.slow_memory().map(|(now, best)| Brake::MemorySpeed(now, best));
    check(Check::MemorySpeed, f.rates.memory.is_some(), slow.into_iter().collect());
    if let Some(bars) = f.bar.as_ref().filter(|b| !b.is_empty()) {
        check(Check::Bar, true, bars.iter().filter(|b| !b.1).map(|b| Brake::SmallBar(b.0.clone())).collect());
    }

    // the plan only counts plugged in: on battery, saving is what it is for
    let on_battery = f.battery && f.plugged == Some(false);
    let capped = f.plan_max.filter(|m| *m < 100);
    if !on_battery {
        let mut found: Vec<Brake> = capped.map(|max| Brake::Capped { max }).into_iter().collect();
        if f.turbo == Some(false) {
            found.push(Brake::NoTurbo);
        }
        check(Check::Plan, f.plan_max.is_some(), found);
        let mut saving = Vec::new();
        if f.energy_saver == Some(true) {
            saving.push(Brake::EnergySaver);
        }
        if f.saving_mode == Some(true) {
            saving.push(Brake::SavingMode);
        }
        check(Check::Saver, f.energy_saver.is_some(), saving);
    }
    // (a limit asked for by the plan is already said, and normal on battery)
    let now = f.limit.filter(|l| *l < LIMIT_PCT && capped.is_none() && !on_battery);
    let times = f.firmware_limits.unwrap_or(0);
    let limited = now.is_some() || times >= LIMIT_TIMES;
    check(Check::Limits, f.limit.is_some(), limited.then_some(Brake::Limited { now, times }).into_iter().collect());
    if f.battery {
        let found = match f.plugged {
            Some(false) => Some(Brake::OnBattery),
            _ => f.drain_mw.filter(|d| *d >= DRAIN_MW).map(Brake::WeakCharger),
        };
        check(Check::Power, f.plugged.is_some(), found.into_iter().collect());
    }

    check(Check::Recorders, f.recorders.is_some(), f.recorders.iter().flatten().map(|n| Brake::Recorder(n.clone())).collect());
    let hogs = f.hogs.iter().flatten().filter(|h| h.pct >= HOG_PCT).take(3).map(|h| Brake::Hog(h.clone())).collect();
    check(Check::Hogs, f.hogs.is_some(), hogs);
    let full = f.memory.map(|(used, promised)| used.max(promised)).filter(|p| *p >= MEMORY_PCT);
    check(Check::MemoryUse, f.memory.is_some(), full.map(Brake::MemoryFull).into_iter().collect());

    let others: Vec<String> = f.antivirus.iter().flatten().filter(|n| !DEFENDER.iter().any(|d| n.contains(d))).cloned().collect();
    // (Defender steps aside by itself for another one: two of the others is the trouble)
    let two = (others.len() > 1).then(|| Brake::TwoAntivirus(others.clone()));
    check(Check::Antivirus, f.antivirus.is_some(), two.into_iter().collect());

    let mut disk = Vec::new();
    if f.ssd == Some(false) {
        disk.push(Brake::HardDisk);
    }
    disk.extend(f.free_pct.filter(|p| *p < FREE_PCT).map(Brake::DiskFull));
    check(Check::Disk, f.free_pct.is_some() && f.ssd.is_some(), disk);
    let screens = f.rates.slow_screens().cloned().enumerate().map(|(i, s)| Brake::Screen(i, s)).collect();
    check(Check::Screens, !f.rates.screens.is_empty(), screens);
    check(Check::Cables, f.cables.is_some(), f.cables.iter().flatten().map(|(n, s)| Brake::Cable(n.clone(), *s)).collect());

    if let (true, Some(app)) = (f.battery, maker_app(&f.maker)) {
        r.know.push(Brake::MakerMode(app));
    }
    if f.starting.len() >= STARTUP_MANY {
        r.know.push(Brake::Startup(f.starting.clone()));
    }
    if let [one] = others.as_slice() {
        r.know.push(Brake::Antivirus(one.clone()));
    }
    if f.encrypted == Some(true) && f.ssd != Some(false) {
        r.know.push(Brake::Encrypted);
    }
    if f.integrity == Some(true) {
        r.know.push(Brake::Integrity);
    }
    r
}

/// Memory modules, from the firmware's tables.
pub fn sticks_of(tables: &[u8]) -> Option<Sticks> {
    let mut out = Sticks::default();
    for s in crate::slower::structures(tables).into_iter().filter(|s| s[0] == 17 && s.len() > 0x12) {
        let (size, form, kind) = (u16::from_le_bytes([s[0x0c], s[0x0d]]), s[0x0e], s[0x12]);
        // in a slot: DIMM, SODIMM, CAMM. The LPDDR kinds are soldered, whatever form the firmware gives them.
        let slot = matches!(form, 0x09 | 0x0d);
        let low_power = matches!(kind, 0x1b..=0x1e | 0x23);
        match (size, slot && !low_power) {
            (0, _) => out.slots += 1,
            (_, true) => (out.slots, out.used) = (out.slots + 1, out.used + 1),
            (_, false) => out.soldered = true,
        }
    }
    (out.used > 0 || out.soldered).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fine() -> Facts {
        Facts {
            battery: true,
            card: Some("GeForce RTX 4070".into()),
            through_igpu: Some(vec![]),
            bar: Some(vec![("GeForce RTX 4070".into(), true)]),
            rates: Rates { screens: vec![Screen { number: 1, width: 1920, height: 1080, hz: 144, best: 144 }], memory: Some((3200, 3200)) },
            plan_max: Some(100),
            turbo: Some(true),
            ..Facts::good()
        }
    }

    #[test]
    fn a_good_pc_is_said_good_and_an_unread_one_unread() {
        let r = judge(&fine());
        assert_eq!((r.found.len(), r.know.len(), r.fine.len(), r.unread.len()), (0, 0, 15, 0), "{r:?}");
        // nothing read: nothing is found, and nothing is called fine
        let r = judge(&Facts::default());
        assert!(r.found.is_empty() && r.know.is_empty() && r.fine.is_empty(), "{r:?}");
        assert!(r.unread.contains(&Check::Limits) && !r.unread.contains(&Check::Bar), "no card made for it: not said");
    }

    #[test]
    fn each_brake_is_found_alone() {
        let one = |change: &dyn Fn(&mut Facts)| {
            let mut f = fine();
            change(&mut f);
            judge(&f).found
        };
        let card = || "GeForce RTX 4070".to_string();
        assert_eq!(one(&|f| f.through_igpu = Some(vec![true, true])), [Brake::ThroughIgpu { laptop: true, card: card() }]);
        assert_eq!(one(&|f| f.sticks = Some(Sticks { used: 1, slots: 2, soldered: false })), [Brake::OneStick]);
        assert_eq!(one(&|f| f.rates.memory = Some((2666, 3200))), [Brake::MemorySpeed(2666, 3200)]);
        assert_eq!(one(&|f| f.bar = Some(vec![(card(), false)])), [Brake::SmallBar(card())]);
        assert_eq!(one(&|f| f.plan_max = Some(99)), [Brake::Capped { max: 99 }]);
        assert_eq!(one(&|f| f.turbo = Some(false)), [Brake::NoTurbo]);
        assert_eq!(one(&|f| f.energy_saver = Some(true)), [Brake::EnergySaver]);
        assert_eq!(one(&|f| f.saving_mode = Some(true)), [Brake::SavingMode]);
        assert_eq!(one(&|f| f.limit = Some(70.0)), [Brake::Limited { now: Some(70.0), times: 0 }]);
        assert_eq!(one(&|f| f.firmware_limits = Some(5)), [Brake::Limited { now: None, times: 5 }]);
        assert_eq!(one(&|f| f.drain_mw = Some(9000)), [Brake::WeakCharger(9000)]);
        assert_eq!(one(&|f| f.plugged = Some(false)), [Brake::OnBattery]);
        assert_eq!(one(&|f| f.recorders = Some(vec!["OBS Studio".into()])), [Brake::Recorder("OBS Studio".into())]);
        assert_eq!(one(&|f| f.memory = Some((60.0, 95.0))), [Brake::MemoryFull(95.0)]);
        assert_eq!(one(&|f| f.ssd = Some(false)), [Brake::HardDisk]);
        assert_eq!(one(&|f| f.free_pct = Some(2.0)), [Brake::DiskFull(2.0)]);
        assert_eq!(one(&|f| f.cables = Some(vec![("Ethernet".into(), 100)])), [Brake::Cable("Ethernet".into(), 100)]);
    }

    #[test]
    fn the_plan_counts_for_every_kind_of_core() {
        use crate::backend::{Backend, fake::Fake};
        let fake = std::sync::Arc::new(Fake::memory(Default::default()));
        let be: Shared = fake.clone();
        let f = look(&be);
        assert_eq!((f.plan_max, f.turbo, f.battery), (Some(100), Some(true), true));
        assert_eq!(judge(&f).found, []);
        // the fast cores alone held at 99 %
        fake.test_event("brakes");
        let r = judge(&look(&be));
        assert!(r.found.contains(&Brake::Capped { max: 99 }) && r.found.contains(&Brake::NoTurbo), "{r:?}");
        assert_eq!((r.found.len(), r.know.len(), r.unread.len()), (19, 3, 0), "{r:?}");
        fake.test_event("blind");
        // (the plan and the power mode are still read: what they hold back is said)
        assert_eq!(judge(&look(&be)).unread.len(), 9);
    }

    /// The power mode counts only with a plan Windows uses it with, and only plugged in.
    #[test]
    fn the_power_mode_counts_where_windows_uses_it() {
        use crate::backend::{Backend, fake::Fake};
        let fake = std::sync::Arc::new(Fake::memory(Default::default()));
        let be: Shared = fake.clone();
        fake.set_power_mode(false, guids::MODE_EFFICIENCY).unwrap();
        assert_eq!((look(&be).saving_mode, judge(&look(&be)).found), (Some(false), vec![]), "on battery, saving is right");
        fake.set_power_mode(true, guids::MODE_EFFICIENCY).unwrap();
        assert_eq!(judge(&look(&be)).found, [Brake::SavingMode]);
        // High performance: the mode is still written down, Windows does not look at it
        fake.set_active_plan(guids::HIGH).unwrap();
        assert_eq!((look(&be).saving_mode, judge(&look(&be)).found), (None, vec![]));
        // a copy of Balanced has it, a Windows 10 has none
        fake.duplicate_plan(guids::BALANCED, "11111111-2222-3333-4444-555555555555").unwrap();
        fake.set_active_plan("11111111-2222-3333-4444-555555555555").unwrap();
        assert_eq!(look(&be).saving_mode, Some(true));
        fake.test_event("no_modes");
        assert_eq!(look(&be).saving_mode, None);
    }

    /// What starts with Windows: from each place, without what was switched off, and said only when there is a lot of it.
    #[test]
    fn what_starts_with_windows() {
        use crate::backend::{Backend, Val, fake::Fake, fake::State};
        let fake = std::sync::Arc::new(Fake::memory(State { admin: true, ..Default::default() }));
        let be: Shared = fake.clone();
        let approved = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
        let run = |hive, name: &str| fake.reg_set(hive, RUN_KEY, name, &Val::Sz("x.exe".into())).unwrap();
        let mark = |hive, list: &str, name: &str, b: u8| fake.reg_set(hive, &format!(r"{approved}\{list}"), name, &Val::Bin(vec![b; 12])).unwrap();
        for n in ["Chat", "Game Store", "Off by hand", "MicrosoftEdgeAutoLaunch_5EFC0ECB77A7585FE9DCDD0B2E946A2B"] {
            run(Hive::User, n);
        }
        run(Hive::Machine, "Sound");
        fake.reg_set(Hive::User, RUN_KEY, "NotText", &Val::Dword(1)).unwrap();
        mark(Hive::User, "Run", "off by hand", 3);
        mark(Hive::User, "Run", "Chat", 2);
        // (a mark of another list says nothing of this one)
        mark(Hive::Machine, "Run32", "Sound", 3);
        mark(Hive::Machine, "StartupFolder", "Old.lnk", 7);
        let files = [(false, "Notes.lnk".to_string()), (true, "Old.lnk".to_string())];
        // (the imaginary registry keeps its names in lowercase)
        assert_eq!(starting(&be, &files), ["chat", "game store", "microsoftedgeautolaunch", "Notes", "sound"]);
        assert!(judge(&look(&be)).know.is_empty(), "a few: normal");
        for n in 0..4 {
            run(Hive::User, &format!("Program {n}"));
        }
        assert!(matches!(judge(&look(&be)).know.as_slice(), [Brake::Startup(names)] if names.len() == 8));
        assert_eq!(short_name(&"é".repeat(40)).chars().count(), 30);
        assert_eq!(short_name("my_app"), "my_app");
    }

    #[test]
    fn what_is_normal_is_not_said() {
        let quiet = |change: &dyn Fn(&mut Facts)| {
            let mut f = fine();
            change(&mut f);
            assert_eq!(judge(&f).found, []);
        };
        // one stick next to soldered memory, or in a PC with one slot
        quiet(&|f| f.sticks = Some(Sticks { used: 1, slots: 2, soldered: true }));
        quiet(&|f| f.sticks = Some(Sticks { used: 1, slots: 1, soldered: false }));
        // a battery the PC only looks after, a slowdown or two in a week
        quiet(&|f| f.drain_mw = Some(400));
        quiet(&|f| f.firmware_limits = Some(2));
        // Defender next to another one, a desktop that says it is not plugged in
        quiet(&|f| f.antivirus = Some(vec!["Windows Defender".into(), "ESET Security".into()]));
        quiet(&|f| (f.battery, f.plugged) = (false, Some(false)));
        // on battery, the plan and the limits are what saving looks like: only the battery is said
        let f = Facts { plugged: Some(false), plan_max: Some(70), limit: Some(50.0), energy_saver: Some(true), saving_mode: Some(true), ..fine() };
        assert_eq!(judge(&f).found, [Brake::OnBattery]);
        // a limit the plan asks for is said once
        let f = Facts { plan_max: Some(80), limit: Some(80.0), ..fine() };
        assert_eq!(judge(&f).found, [Brake::Capped { max: 80 }]);
    }

    #[test]
    fn worth_knowing() {
        let f = Facts {
            integrity: Some(true),
            encrypted: Some(true),
            maker: "Micro-Star International Co., Ltd.".into(),
            antivirus: Some(vec!["Windows Defender".into(), "ESET Security".into()]),
            ..fine()
        };
        assert_eq!(judge(&f).know, [Brake::MakerMode("MSI Center"), Brake::Antivirus("ESET Security".into()), Brake::Encrypted, Brake::Integrity]);
        // a desktop has no such mode
        assert!(!judge(&Facts { battery: false, ..f }).know.contains(&Brake::MakerMode("MSI Center")));
    }

    #[test]
    fn sticks_from_the_firmware() {
        let module = |size: u16, form: u8, kind: u8| {
            let mut m = vec![0u8; 0x28];
            (m[0], m[1], m[0x0e], m[0x12]) = (17, 0x28, form, kind);
            m[0x0c..0x0e].copy_from_slice(&size.to_le_bytes());
            m.extend(b"A\0\0");
            m
        };
        let of = |l: &[Vec<u8>]| sticks_of(&l.concat());
        assert_eq!(of(&[module(16384, 0x0d, 26), module(0, 0x0d, 2)]), Some(Sticks { used: 1, slots: 2, soldered: false }));
        assert_eq!(of(&[module(8192, 0x0b, 35), module(8192, 0x0b, 35)]), Some(Sticks { used: 0, slots: 0, soldered: true }));
        assert_eq!(of(&[module(8192, 0x0d, 30)]), Some(Sticks { used: 0, slots: 0, soldered: true }));
        assert_eq!((of(&[]), of(&[module(0, 0x09, 2)])), (None, None));
    }
}
