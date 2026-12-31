//! The imaginary PC: a registry, power plans, services, restore points and graphics cards kept in memory and saved to
//! `<dir>/fake_system.json` after every change, so a test script can read what Plume Boost did.
//!
//! It starts like a fresh Windows 11 laptop: Balanced and High performance plans (Balanced active), Ultimate
//! Performance as a hidden template, SysMain and Windows Search automatic, no tweak applied. Like Windows, it refuses
//! machine-wide writes (HKLM, services, restore points, power setting attributes) without administrator rights.
//!   PLUME_BOOST_FAKE_ADMIN=1        starts with administrator rights
//!   PLUME_BOOST_FAKE_NO_ULTIMATE=1  the PC hides Ultimate Performance (as on some laptops)
//!   PLUME_BOOST_FAKE_NO_BATTERY=1   a desktop PC
//!   PLUME_BOOST_FAKE_GPU=nvidia,iris  its graphics cards: nvidia (RTX 4070), amd (RX 7800 XT), arc (Arc A770),
//!                                   iris (Iris Xe, readings only: the default), none
//!   PLUME_BOOST_STRESS_SECS=3       how long the imaginary stability test lasts (60 s otherwise)
//!
//! Its graphics cards have the ranges such cards really report. Each has limits beyond which it is "unstable": the
//! stability test then ends with a driver reset, counted like Windows would log it.

use super::{Backend, Fail, Hive, Plan, Raw, Res, Val, guids};
use crate::gpu::{Caps, Card, CurveCaps, Fan, Knob, Range, StressProgress, StressResult, Telemetry, Tuning, Vendor};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

/// An imaginary graphics card.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct FakeGpu {
    pub card: Card,
    pub now: Tuning,
    /// Above these values the card is unstable (the stability test fails with a driver reset)…
    pub unstable_above: BTreeMap<Knob, f64>,
    /// …and below these (an undervolt that goes too far).
    pub unstable_below: BTreeMap<Knob, f64>,
    pub waiver: bool,
}

fn card(id: &str, name: &str, vendor: Vendor, integrated: bool, caps: Caps, why_not: Option<&str>, waiver: bool) -> Card {
    Card { id: id.into(), name: name.into(), vendor, integrated, caps, api: "imaginary".into(), why_not: why_not.map(Into::into), needs_waiver: waiver }
}

/// The imaginary cards, with ranges like the real ones report.
pub fn fake_gpu(kind: &str) -> Option<FakeGpu> {
    let r = Range::new;
    let mut g = match kind {
        "nvidia" => FakeGpu {
            card: card(
                "nvidia-1-rtx4070",
                "NVIDIA GeForce RTX 4070 (imaginary)",
                Vendor::Nvidia,
                false,
                Caps {
                    knobs: vec![
                        (Knob::CoreOffset, r(-1000.0, 1000.0, 1.0, 0.0)),
                        (Knob::MemOffset, r(-1000.0, 1500.0, 1.0, 0.0)),
                        (Knob::Power, r(100.0, 220.0, 1.0, 200.0)),
                    ],
                    fan_fixed: Some(r(30.0, 100.0, 1.0, 30.0)),
                    fan_curve: None,
                    power_percent: false,
                },
                None,
                false,
            ),
            now: Tuning::default(),
            unstable_above: [(Knob::CoreOffset, 180.0), (Knob::MemOffset, 1200.0)].into(),
            unstable_below: BTreeMap::new(),
            waiver: false,
        },
        "amd" => FakeGpu {
            card: card(
                "amd-3-rx7800xt",
                "AMD Radeon RX 7800 XT (imaginary)",
                Vendor::Amd,
                false,
                Caps {
                    knobs: vec![
                        (Knob::CoreMax, r(500.0, 2900.0, 1.0, 2565.0)),
                        (Knob::MemMax, r(2400.0, 2700.0, 1.0, 2425.0)),
                        (Knob::Voltage, r(700.0, 1150.0, 1.0, 1150.0)),
                        (Knob::Power, r(-10.0, 15.0, 1.0, 0.0)),
                    ],
                    fan_fixed: Some(r(20.0, 100.0, 1.0, 20.0)),
                    fan_curve: Some(CurveCaps { temp: r(25.0, 100.0, 1.0, 50.0), speed: r(20.0, 100.0, 1.0, 30.0), points: 5 }),
                    power_percent: true,
                },
                None,
                false,
            ),
            now: Tuning { fan: Fan::Curve(vec![(40, 20), (55, 30), (70, 45), (80, 60), (90, 80)]), ..Default::default() },
            unstable_above: [(Knob::CoreMax, 2750.0)].into(),
            unstable_below: [(Knob::Voltage, 1000.0)].into(),
            waiver: false,
        },
        "arc" => FakeGpu {
            card: card(
                "intel-3-arca770",
                "Intel Arc A770 Graphics (imaginary)",
                Vendor::Intel,
                false,
                Caps {
                    knobs: vec![
                        (Knob::CoreOffset, r(0.0, 300.0, 1.0, 0.0)),
                        (Knob::VoltOffset, r(0.0, 250.0, 1.0, 0.0)),
                        (Knob::Power, r(190.0, 228.0, 1.0, 190.0)),
                        (Knob::TempLimit, r(71.0, 100.0, 1.0, 90.0)),
                    ],
                    fan_fixed: Some(r(0.0, 100.0, 1.0, 0.0)),
                    fan_curve: Some(CurveCaps { temp: r(25.0, 100.0, 1.0, 50.0), speed: r(0.0, 100.0, 1.0, 30.0), points: 5 }),
                    power_percent: false,
                },
                None,
                true,
            ),
            now: Tuning::default(),
            unstable_above: [(Knob::CoreOffset, 150.0)].into(),
            unstable_below: BTreeMap::new(),
            waiver: false,
        },
        "iris" => FakeGpu {
            card: card("intel-0-irisxe", "Intel Iris Xe Graphics (imaginary)", Vendor::Intel, true, Caps::default(), Some("integrated"), false),
            now: Tuning::default(),
            unstable_above: BTreeMap::new(),
            unstable_below: BTreeMap::new(),
            waiver: false,
        },
        _ => return None,
    };
    if g.card.caps.tunable() {
        let fan = std::mem::take(&mut g.now.fan);
        g.now = Tuning { fan, ..g.card.caps.stock() };
    }
    Some(g)
}

impl FakeGpu {
    fn unstable(&self) -> bool {
        self.now.knobs.iter().any(|(k, v)| self.unstable_above.get(k).is_some_and(|lim| v > lim) || self.unstable_below.get(k).is_some_and(|lim| v < lim))
    }

    /// Readings that follow the settings: more clock with an offset, more heat and power under load.
    fn telemetry(&self, load: f64, t: f64) -> Telemetry {
        let c = &self.card;
        let wobble = (t * 0.7).sin() * 0.5 + 0.5;
        let k = |n: Knob| self.now.get(n).unwrap_or(0.0);
        let (idle_core, top_core, mem, tdp) = match c.id.as_str() {
            "nvidia-1-rtx4070" => (210.0, 2745.0 + k(Knob::CoreOffset) * 0.9, 10501.0 + k(Knob::MemOffset), k(Knob::Power).max(100.0)),
            "amd-3-rx7800xt" => (35.0, k(Knob::CoreMax).min(2765.0) * 0.98, k(Knob::MemMax), 263.0 * (1.0 + k(Knob::Power) / 100.0)),
            "intel-3-arca770" => (300.0, 2400.0 + k(Knob::CoreOffset), 2187.0, k(Knob::Power).max(190.0)),
            _ => (100.0, 1300.0, 2133.0, 15.0),
        };
        let core = idle_core + (top_core - idle_core) * load - wobble * 15.0 * load;
        let temp = 34.0 + 38.0 * load + wobble * 2.0;
        let power = if c.integrated { 2.0 + 10.0 * load } else { 14.0 + (tdp - 14.0) * load * (0.93 + wobble * 0.05) };
        let fan = match &self.now.fan {
            Fan::Fixed(p) => *p as f64,
            Fan::Auto if load > 0.2 => 35.0 + 30.0 * load,
            Fan::Auto => 0.0,
            Fan::Curve(pts) => pts.iter().rev().find(|(tc, _)| temp >= *tc as f64).or(pts.first()).map(|p| p.1 as f64).unwrap_or(30.0),
        };
        let r1 = |v: f64| (v * 10.0).round() / 10.0;
        Telemetry {
            core_mhz: Some(core.round()),
            mem_mhz: Some(if load > 0.1 { mem } else { mem * 0.1 }.round()),
            temp_c: Some(r1(temp)),
            hotspot_c: (!c.integrated).then(|| r1(temp + 11.0)),
            fan_pct: (!c.integrated).then_some(fan),
            fan_rpm: (!c.integrated).then_some((fan * 32.0).round()),
            power_w: Some(r1(power)),
            power_limit_w: (!c.integrated).then_some(if c.caps.power_percent { r1(tdp) } else { k(Knob::Power) }),
            usage_pct: Some((load * 97.0 + wobble * 3.0).min(100.0).round()),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct State {
    pub admin: bool,
    pub battery: bool,
    /// "HKCU\path\name" (path in lowercase) → value (any registry type: [`Val::Raw`] holds type and bytes).
    pub reg: BTreeMap<String, Val>,
    pub plans: Vec<Plan>,
    /// Hidden templates that can be copied (GUID → name).
    pub templates: BTreeMap<String, String>,
    pub active: String,
    /// "plan|setting|ac" or "plan|setting|dc" → value.
    pub power: BTreeMap<String, u32>,
    pub services: BTreeMap<String, u32>,
    pub restore_points: Vec<String>,
    /// Every change, in order ("set HKCU\…", "plan …", "service …", "gpu …").
    pub writes: Vec<String>,
    pub next_id: u32,
    /// Windows 11's power mode, plugged in and on battery (empty: a Windows that has none).
    pub modes: [String; 2],
    /// Power settings' attributes (setting GUID → 1 hidden, 0 shown).
    pub attribs: BTreeMap<String, u32>,
    pub gpus: Vec<FakeGpu>,
    /// When Windows started, when it last shut down properly, and the driver resets (seconds since 1970).
    pub boot: u64,
    pub clean_shutdown: u64,
    pub resets: Vec<u64>,
    /// The registry keys that exist ("HKCU\path", path in lowercase). Writing a value makes its key and every key
    /// above it; deleting a value leaves its key, like in Windows.
    pub keys: BTreeSet<String>,
    /// Tests: a change whose description (see `writes`) contains one of these fails, as when Windows refuses it.
    pub fail: Vec<String>,
    /// The number of this start of Windows, seconds since it, and the last sign of life before it.
    pub boot_id: u32,
    pub uptime: u64,
    pub alive: u64,
    /// The rates of the imaginary screens and memory.
    pub rates: crate::slower::Rates,
    /// What "What slows this PC" reads of it: nothing wrong by default.
    pub facts: crate::checkup::Facts,
    /// The kinds of cores of the processor (a hybrid one by default).
    pub classes: usize,
    /// Tests: a knob (its key) the graphics driver refuses for want of administrator rights, after it took the ones
    /// before it.
    pub gpu_refuses: String,
    /// Tests: once a driver refused something, it refuses everything ("gpu_stuck").
    pub gpu_stuck: bool,
    /// Tests: the PC stops in the middle of a change of a card.
    pub gpu_stops: bool,
    /// When the last restore point was made (seconds since 1970).
    pub point_at: u64,
    /// Tests: how long Windows takes to make a restore point, and to search its log for driver resets (ms).
    pub slow_point: u64,
    pub slow_log: u64,
}

impl Default for State {
    fn default() -> Self {
        let now = crate::engine::now();
        let mut s = State {
            admin: false,
            battery: true,
            reg: BTreeMap::new(),
            plans: vec![Plan { guid: guids::BALANCED.into(), name: "Balanced".into() }, Plan { guid: guids::HIGH.into(), name: "High performance".into() }],
            templates: BTreeMap::new(),
            active: guids::BALANCED.into(),
            power: BTreeMap::new(),
            services: BTreeMap::new(),
            restore_points: Vec::new(),
            writes: Vec::new(),
            next_id: 1,
            modes: [guids::MODE_BALANCED.into(), guids::MODE_BALANCED.into()],
            attribs: BTreeMap::new(),
            gpus: Vec::new(),
            boot: now.saturating_sub(3600),
            clean_shutdown: now.saturating_sub(3700),
            resets: Vec::new(),
            boot_id: 7,
            uptime: 0,
            alive: 0,
            rates: Default::default(),
            facts: crate::checkup::Facts::good(),
            classes: 2,
            gpu_refuses: String::new(),
            gpu_stuck: false,
            gpu_stops: false,
            point_at: 0,
            slow_point: 0,
            slow_log: 0,
            keys: BTreeSet::new(),
            fail: Vec::new(),
        };
        s.templates.insert(guids::ULTIMATE.into(), "Ultimate Performance".into());
        s.templates.insert(guids::POWER_SAVER.into(), "Power saver".into());
        // processor settings as Windows ships them
        for (plan, min, max, boost, epp, park) in [
            (guids::BALANCED, (5, 5), (100, 100), (2, 2), (25, 50), (10, 10)),
            (guids::HIGH, (100, 5), (100, 100), (2, 2), (0, 25), (100, 100)),
            (guids::ULTIMATE, (100, 100), (100, 100), (2, 2), (0, 0), (100, 100)),
            (guids::POWER_SAVER, (5, 5), (100, 70), (0, 0), (50, 70), (10, 10)),
        ] {
            for (setting, (ac, dc)) in [
                (guids::PROC_MIN, min),
                (guids::PROC_MAX, max),
                (guids::BOOST_MODE, boost),
                (guids::EPP, epp),
                (guids::PARK_MIN, park),
                // the faster cores
                (guids::PROC_MIN_1, min),
                (guids::PROC_MAX_1, max),
                (guids::EPP_1, epp),
                (guids::PARK_MIN_1, (0, 0)),
            ] {
                s.power.insert(pkey(plan, setting, true), ac);
                s.power.insert(pkey(plan, setting, false), dc);
            }
        }
        for (plan, kind) in [(guids::BALANCED, 2), (guids::HIGH, 1), (guids::ULTIMATE, 1), (guids::POWER_SAVER, 0)] {
            for ac in [true, false] {
                s.power.insert(pkey(plan, guids::PERSONALITY, ac), kind);
            }
        }
        // hidden from Windows' advanced power options, as shipped
        for setting in [guids::BOOST_MODE, guids::EPP, guids::PARK_MIN] {
            s.attribs.insert(setting.into(), 1);
        }
        s.services.insert("sysmain".into(), 2);
        s.services.insert("wsearch".into(), 2);
        // a few values a real PC has
        s.reg.insert(rkey(Hive::Machine, r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode"), Val::Dword(1));
        s.reg.insert(rkey(Hive::Machine, r"SYSTEM\CurrentControlSet\Control\Power", "HibernateEnabled"), Val::Dword(1));
        s.reg.insert(rkey(Hive::Machine, r"SYSTEM\CurrentControlSet\Control\Session Manager\Power", "HiberbootEnabled"), Val::Dword(1));
        s.reg.insert(rkey(Hive::User, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "EnableTransparency"), Val::Dword(1));
        s.reg.insert(rkey(Hive::User, r"System\GameConfigStore", "GameDVR_Enabled"), Val::Dword(1));
        s.reg.insert(rkey(Hive::User, r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "AppCaptureEnabled"), Val::Dword(1));
        s.reg.insert(rkey(Hive::User, r"Control Panel\Desktop", "UserPreferencesMask"), Val::Bin(vec![0x9e, 0x1e, 0x07, 0x80, 0x12, 0x00, 0x00, 0x00]));
        s.reg.insert(rkey(Hive::User, r"Control Panel\Desktop", "WallPaper"), Val::Sz(r"C:\Windows\Web\Wallpaper\Windows\img0.jpg".into()));
        s.reg.insert(rkey(Hive::User, r"Software\Microsoft\Windows\CurrentVersion\Explorer\VisualEffects", "VisualFXSetting"), Val::Dword(0));
        s.reg.insert(rkey(Hive::User, r"Software\Microsoft\DirectX\UserGpuPreferences", "DirectXUserGlobalSettings"), Val::Sz("AutoHDREnable=1;".into()));
        // the keys of these values, and keys every Windows 11 has even when they hold none of the values above
        // (Explorer\Serialize is the usual one that doesn't exist)
        let mut keys: Vec<String> = s.reg.keys().filter_map(|k| k.rsplit_once('\\').map(|(p, _)| p.to_string())).collect();
        keys.extend(
            [
                (Hive::User, super::RUN_KEY),
                (Hive::User, r"Control Panel\Desktop\WindowMetrics"),
                (Hive::User, r"Software\Microsoft\GameBar"),
                (Hive::User, r"Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications"),
                (Hive::User, r"Software\Microsoft\Windows\CurrentVersion\Search"),
                (Hive::Machine, r"SOFTWARE\Microsoft\Windows\Dwm"),
            ]
            .iter()
            .map(|(h, p)| kkey(*h, p)),
        );
        for k in keys {
            add_key(&mut s.keys, &k);
        }
        s
    }
}

pub fn rkey(hive: Hive, path: &str, name: &str) -> String {
    format!("{}\\{}\\{}", hive.short(), path.to_lowercase(), name.to_lowercase())
}

/// A registry key as the imaginary PC names it: "HKCU\path" (path in lowercase).
pub fn kkey(hive: Hive, path: &str) -> String {
    format!("{}\\{}", hive.short(), path.to_lowercase())
}

/// The key `k` ("HKCU\a\b") and every key above it ("HKCU\a"), as Windows makes them for a value.
fn add_key(keys: &mut BTreeSet<String>, k: &str) {
    let mut at = 0;
    while let Some(i) = k[at..].find('\\').map(|i| at + i) {
        if at > 0 {
            keys.insert(k[..i].to_string());
        }
        at = i + 1;
    }
    keys.insert(k.to_string());
}

fn pkey(plan: &str, setting: &str, ac: bool) -> String {
    format!("{}|{}|{}", plan.to_lowercase(), setting.to_lowercase(), if ac { "ac" } else { "dc" })
}

/// What the drivers know of a program that has just started: nothing of what an earlier one accepted.
fn new_run(mut s: State) -> State {
    s.gpus.iter_mut().for_each(|g| g.waiver = false);
    s
}

pub struct Fake {
    pub dir: PathBuf,
    state: Mutex<State>,
    /// How many times the readings of a card were taken.
    pub readings: AtomicU64,
}

impl Fake {
    /// The imaginary PC saved in `dir` (a new one when the folder has none).
    pub fn open(dir: PathBuf) -> Fake {
        let file = dir.join("fake_system.json");
        let state = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<State>(&b).ok()).unwrap_or_else(|| {
            let mut s = State::default();
            let on = |k: &str| std::env::var(k).is_ok_and(|v| v == "1");
            s.admin = on("PLUME_BOOST_FAKE_ADMIN");
            s.battery = !on("PLUME_BOOST_FAKE_NO_BATTERY");
            if on("PLUME_BOOST_FAKE_NO_ULTIMATE") {
                s.templates.remove(guids::ULTIMATE);
            }
            let kinds = std::env::var("PLUME_BOOST_FAKE_GPU").unwrap_or_else(|_| "iris".into());
            s.gpus = kinds.split(',').filter_map(|k| fake_gpu(k.trim())).collect();
            s
        });
        let f = Fake { dir, state: Mutex::new(new_run(state)), readings: AtomicU64::new(0) };
        f.save();
        f
    }

    /// An imaginary PC that is never saved (unit tests).
    #[cfg(test)]
    pub fn memory(state: State) -> Fake {
        Fake { dir: PathBuf::new(), state: Mutex::new(new_run(state)), readings: AtomicU64::new(0) }
    }

    #[cfg(test)]
    pub fn snapshot(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    /// Changes the imaginary PC directly (tests: a driver reset, a restart…).
    pub fn poke(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.state.lock().unwrap());
        self.save();
    }

    /// Gives or takes administrator rights (what "Restart as administrator" does in test mode).
    pub fn set_admin(&self, on: bool) {
        self.poke(|s| s.admin = on);
    }

    fn save(&self) {
        if self.dir.as_os_str().is_empty() {
            return;
        }
        let _ = std::fs::create_dir_all(&self.dir);
        if let Ok(b) = serde_json::to_vec_pretty(&*self.state.lock().unwrap()) {
            let file = self.dir.join("fake_system.json");
            let tmp = file.with_extension("tmp");
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(&tmp, &file);
            }
        }
    }

    fn change(&self, needs_admin: bool, what: String, f: impl FnOnce(&mut State) -> Res) -> Res {
        {
            let mut s = self.state.lock().unwrap();
            if needs_admin && !s.admin {
                return Err(Fail::NeedsAdmin);
            }
            if s.fail.iter().any(|x| what.contains(x.as_str())) {
                return Err(Fail::Other(format!("imaginary failure: {what}")));
            }
            // (a refused change may have done a part of its work)
            if let Err(e) = f(&mut s) {
                drop(s);
                self.save();
                return Err(e);
            }
            s.writes.push(what);
        }
        self.save();
        Ok(())
    }

    /// Something of Windows' that takes its time (ms). The rest of the imaginary PC goes on.
    fn wait(&self, ms: impl Fn(&State) -> u64) {
        let ms = ms(&self.state.lock().unwrap());
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }

    fn gpu_index(s: &State, card: &str) -> Option<usize> {
        s.gpus.iter().position(|g| g.card.id == card)
    }
}

impl Backend for Fake {
    fn is_test(&self) -> bool {
        true
    }
    fn is_admin(&self) -> bool {
        self.state.lock().unwrap().admin
    }
    fn has_battery(&self) -> bool {
        self.state.lock().unwrap().battery
    }

    fn reg_get(&self, hive: Hive, path: &str, name: &str) -> Option<Val> {
        // like the real `read_value`: the plain types only (a REG_EXPAND_SZ as a string), anything else unreadable
        match self.state.lock().unwrap().reg.get(&rkey(hive, path, name))? {
            Val::Raw { ty, data } => Raw { name: String::new(), ty: *ty, data: data.clone() }.to_val(),
            v => Some(v.clone()),
        }
    }
    fn reg_get_raw(&self, hive: Hive, path: &str, name: &str) -> Res<Option<Raw>> {
        Ok(self.state.lock().unwrap().reg.get(&rkey(hive, path, name)).map(|v| Raw::from_val(name, v)))
    }
    fn reg_set(&self, hive: Hive, path: &str, name: &str, v: &Val) -> Res {
        let k = rkey(hive, path, name);
        let what = format!("set {k} = {}", v.show());
        let v = v.clone();
        let key = kkey(hive, path);
        self.change(hive == Hive::Machine, what, move |s| {
            add_key(&mut s.keys, &key);
            s.reg.insert(k, v);
            Ok(())
        })
    }
    fn reg_del(&self, hive: Hive, path: &str, name: &str) -> Res {
        let k = rkey(hive, path, name);
        self.change(hive == Hive::Machine, format!("delete {k}"), move |s| {
            s.reg.remove(&k);
            Ok(())
        })
    }
    fn reg_key_exists(&self, hive: Hive, path: &str) -> Res<bool> {
        let k = kkey(hive, path);
        let below = format!("{k}\\");
        let s = self.state.lock().unwrap();
        Ok(s.keys.contains(&k) || s.keys.iter().chain(s.reg.keys()).any(|x| x.starts_with(&below)))
    }
    fn reg_del_key_if_empty(&self, hive: Hive, path: &str) -> Res<bool> {
        let k = kkey(hive, path);
        let below = format!("{k}\\");
        {
            let s = self.state.lock().unwrap();
            if s.keys.iter().chain(s.reg.keys()).any(|x| x.starts_with(&below)) {
                return Ok(false);
            }
            if !s.keys.contains(&k) {
                return Ok(true);
            }
        }
        self.change(hive == Hive::Machine, format!("delete key {k}"), move |s| {
            s.keys.remove(&k);
            Ok(())
        })?;
        Ok(true)
    }

    fn plans(&self) -> Vec<Plan> {
        self.state.lock().unwrap().plans.clone()
    }
    fn active_plan(&self) -> Option<String> {
        Some(self.state.lock().unwrap().active.clone())
    }
    fn set_active_plan(&self, guid: &str) -> Res {
        let g = guid.to_lowercase();
        self.change(false, format!("plan active {g}"), move |s| {
            if !s.plans.iter().any(|p| p.guid == g) {
                return Err(Fail::Missing);
            }
            s.active = g;
            Ok(())
        })
    }
    fn plan_name(&self, guid: &str) -> Option<String> {
        let s = self.state.lock().unwrap();
        let g = guid.to_lowercase();
        s.plans.iter().find(|p| p.guid == g).map(|p| p.name.clone()).or_else(|| s.templates.get(&g).cloned())
    }
    fn duplicate_plan(&self, source: &str, to: &str) -> Res {
        let (src, guid) = (source.to_lowercase(), to.to_lowercase());
        self.change(false, format!("plan copy {src}"), move |s| {
            let name = s.plans.iter().find(|p| p.guid == src).map(|p| p.name.clone()).or_else(|| s.templates.get(&src).cloned()).ok_or(Fail::Missing)?;
            let copies: Vec<(String, u32)> =
                s.power.iter().filter(|(k, _)| k.starts_with(&format!("{src}|"))).map(|(k, v)| (k.replacen(&src, &guid, 1), *v)).collect();
            s.power.extend(copies);
            s.plans.push(Plan { guid: guid.clone(), name });
            Ok(())
        })
    }
    fn delete_plan(&self, guid: &str) -> Res {
        let g = guid.to_lowercase();
        self.change(false, format!("plan delete {g}"), move |s| {
            if s.active == g {
                return Err(Fail::Other("the active plan can't be deleted".into()));
            }
            s.plans.retain(|p| p.guid != g);
            s.power.retain(|k, _| !k.starts_with(&format!("{g}|")));
            Ok(())
        })
    }
    fn power_get(&self, plan: &str, _sub: &str, setting: &str, ac: bool) -> Option<u32> {
        self.state.lock().unwrap().power.get(&pkey(plan, setting, ac)).copied()
    }
    fn power_set(&self, plan: &str, _sub: &str, setting: &str, ac: bool, v: u32) -> Res {
        let k = pkey(plan, setting, ac);
        let plan = plan.to_lowercase();
        self.change(false, format!("power {k} = {v}"), move |s| {
            if !s.plans.iter().any(|p| p.guid == plan) {
                return Err(Fail::Missing);
            }
            s.power.insert(k, v);
            Ok(())
        })
    }

    fn power_mode(&self, ac: bool) -> Option<&'static str> {
        super::known_mode(&self.state.lock().unwrap().modes[if ac { 0 } else { 1 }])
    }
    fn set_power_mode(&self, ac: bool, mode: &str) -> Res {
        let m = mode.to_lowercase();
        self.change(false, format!("mode {} = {m}", if ac { "ac" } else { "dc" }), move |s| {
            let now = &mut s.modes[if ac { 0 } else { 1 }];
            // (like Windows: only its three modes, and none at all on Windows 10)
            if now.is_empty() || super::known_mode(&m).is_none() {
                return Err(Fail::Missing);
            }
            *now = m;
            Ok(())
        })
    }

    fn service_start(&self, name: &str) -> Option<u32> {
        self.state.lock().unwrap().services.get(&name.to_lowercase()).copied()
    }
    fn set_service_start(&self, name: &str, start: u32) -> Res {
        let n = name.to_lowercase();
        self.change(true, format!("service {n} start = {start}"), move |s| {
            if !s.services.contains_key(&n) {
                return Err(Fail::Missing);
            }
            s.services.insert(n, start);
            Ok(())
        })
    }

    fn grant_admin_for_test(&self) -> bool {
        self.set_admin(true);
        true
    }

    fn test_event(&self, what: &str) -> bool {
        let now = crate::engine::now();
        match what {
            "reset" => self.poke(|s| s.resets.push(now)),
            "crash" => self.poke(|s| {
                (s.boot, s.alive, s.uptime) = (now + 120, now + 60, 1);
                s.boot_id += 1;
            }),
            "restart" => self.poke(|s| {
                (s.boot, s.clean_shutdown, s.alive, s.uptime) = (now + 120, now + 100, now + 100, 1);
                s.boot_id += 1;
            }),
            // a screen and memory that could be faster
            "slow" => self.poke(|s| {
                use crate::slower::{Rates, Screen};
                s.rates = Rates { screens: vec![Screen { number: 2, width: 2560, height: 1440, hz: 60, best: 144 }], memory: Some((2666, 3200)) };
            }),
            // everything "What slows this PC" can find, but what excludes the rest (being on battery)
            "brakes" => {
                self.test_event("slow");
                self.poke(|s| {
                    s.facts = crate::checkup::Facts::bad();
                    let plan = s.active.clone();
                    s.power.insert(pkey(&plan, guids::PROC_MAX_1, true), 99);
                    s.power.insert(pkey(&plan, guids::BOOST_MODE, true), 0);
                    s.modes[0] = guids::MODE_EFFICIENCY.into();
                })
            }
            // Windows 10: no power mode
            "no_modes" => self.poke(|s| s.modes = Default::default()),
            // nothing of it can be read
            "blind" => self.poke(|s| s.facts = Default::default()),
            // an update of Windows that turns the captures on again
            "update" => {
                let _ = self.reg_set(Hive::User, r"System\GameConfigStore", "GameDVR_Enabled", &Val::Dword(1));
            }
            _ => return false,
        }
        true
    }

    fn restore_point(&self, desc: &str) -> Res<bool> {
        self.wait(|s| s.slow_point);
        let (d, now, mut new) = (desc.to_string(), crate::engine::now(), true);
        self.change(true, format!("restore point \"{desc}\""), |s| {
            // like Windows: one a day, and no word about it
            new = now >= s.point_at + 24 * 3600;
            if new {
                s.restore_points.push(d);
                s.point_at = now;
            }
            Ok(())
        })?;
        Ok(new)
    }

    // ── snapshots ────────────────────────────────────────────────────────────────────────────────────────────────

    fn reg_values(&self, hive: Hive, path: &str) -> Option<Vec<Raw>> {
        let prefix = format!("{}\\{}\\", hive.short(), path.to_lowercase());
        let s = self.state.lock().unwrap();
        let out: Vec<Raw> = s.reg.iter().filter_map(|(k, v)| k.strip_prefix(&prefix).filter(|n| !n.contains('\\')).map(|n| Raw::from_val(n, v))).collect();
        (!out.is_empty()).then_some(out)
    }
    fn reg_set_raw(&self, hive: Hive, path: &str, v: &Raw) -> Res {
        // kept with its own type and bytes, like Windows does
        self.reg_set(hive, path, &v.name, &Val::exact(v.ty, &v.data))
    }
    fn power_export(&self, plan: &str, file: &Path) -> Res {
        let g = plan.to_lowercase();
        let (name, settings) = {
            let s = self.state.lock().unwrap();
            let name = s.plans.iter().find(|p| p.guid == g).map(|p| p.name.clone()).ok_or(Fail::Missing)?;
            let settings: BTreeMap<String, u32> = s.power.iter().filter(|(k, _)| k.starts_with(&format!("{g}|"))).map(|(k, v)| (k.clone(), *v)).collect();
            (name, settings)
        };
        let body = serde_json::json!({ "imaginary powercfg export": g, "name": name, "settings": settings });
        std::fs::write(file, serde_json::to_vec_pretty(&body).unwrap_or_default()).map_err(|e| Fail::Other(e.to_string()))
    }
    fn power_import(&self, plan: &str, file: &Path) -> Res {
        let g = plan.to_lowercase();
        let body: serde_json::Value = std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or(Fail::Missing)?;
        let name = body["name"].as_str().unwrap_or("Imported plan").to_string();
        let settings: BTreeMap<String, u32> = serde_json::from_value(body["settings"].clone()).unwrap_or_default();
        self.change(false, format!("plan import {g}"), move |s| {
            if !s.plans.iter().any(|p| p.guid == g) {
                s.plans.push(Plan { guid: g.clone(), name });
            }
            s.power.extend(settings);
            Ok(())
        })
    }
    fn power_attrib(&self, _sub: &str, setting: &str) -> Option<u32> {
        Some(self.state.lock().unwrap().attribs.get(&setting.to_lowercase()).copied().unwrap_or(0))
    }
    fn set_power_attrib(&self, _sub: &str, setting: &str, attrib: u32) -> Res {
        let k = setting.to_lowercase();
        self.change(true, format!("attrib {k} = {attrib}"), move |s| {
            s.attribs.insert(k, attrib);
            Ok(())
        })
    }

    // ── graphics cards ───────────────────────────────────────────────────────────────────────────────────────────

    fn gpus(&self) -> Vec<Card> {
        self.state.lock().unwrap().gpus.iter().map(|g| g.card.clone()).collect()
    }
    fn gpu_telemetry(&self, card: &str) -> Option<Telemetry> {
        self.readings.fetch_add(1, Ordering::Relaxed);
        let s = self.state.lock().unwrap();
        let g = &s.gpus[Self::gpu_index(&s, card)?];
        Some(g.telemetry(LOADS.get(card), crate::engine::now_f64()))
    }
    fn gpu_get(&self, card: &str) -> Option<Tuning> {
        let s = self.state.lock().unwrap();
        Some(s.gpus[Self::gpu_index(&s, card)?].now.clone())
    }
    fn gpu_set(&self, card: &str, t: &Tuning) -> Res {
        let id = card.to_string();
        let t = t.clone();
        let what = format!("gpu {id} = {}", t.describe());
        self.change(false, what, move |s| {
            let i = Self::gpu_index(s, &id).ok_or(Fail::Missing)?;
            let g = &mut s.gpus[i];
            if !g.card.caps.tunable() {
                return Err(Fail::Missing);
            }
            if g.card.needs_waiver && !g.waiver {
                return Err(Fail::Other("Intel's overclocking waiver was not accepted".into()));
            }
            // like the drivers: a value outside the range is refused, never stored
            for (k, v) in &t.knobs {
                let r = g.card.caps.range(*k).ok_or(Fail::Other(format!("{k:?} is not on this card")))?;
                if *v < r.min || *v > r.max {
                    return Err(Fail::Other(format!("{k:?} {v} is outside {}..{}", r.min, r.max)));
                }
            }
            // one after the other, as the drivers do: a refusal leaves the ones before it
            for (k, v) in &t.knobs {
                if !s.gpu_refuses.is_empty() && s.gpu_refuses.contains(k.key()) && g.now.knobs.get(k) != Some(v) {
                    if s.gpu_stuck {
                        s.fail.push("gpu ".into());
                    }
                    return Err(Fail::NeedsAdmin);
                }
                g.now.knobs.insert(*k, *v);
                assert!(!s.gpu_stops, "the imaginary PC stops here");
            }
            g.now.fan = match (&t.fan, g.card.vendor) {
                // AMD's driver always has a curve: a fixed speed is a flat one
                (Fan::Fixed(p), Vendor::Amd) => Fan::Curve(vec![(40, *p), (55, *p), (70, *p), (80, *p), (90, *p)]),
                (f, _) => f.clone(),
            };
            Ok(())
        })
    }
    fn gpu_waiver(&self, card: &str) -> Res {
        let id = card.to_string();
        self.change(false, format!("gpu {card} waiver accepted"), move |s| {
            let i = Self::gpu_index(s, &id).ok_or(Fail::Missing)?;
            s.gpus[i].waiver = true;
            Ok(())
        })
    }
    fn gpu_stress(&self, card: &str, secs: f64, stop: &AtomicBool, progress: StressProgress) -> StressResult {
        let secs = std::env::var("PLUME_BOOST_STRESS_SECS").ok().and_then(|v| v.parse::<f64>().ok()).unwrap_or(secs);
        let unstable = {
            let s = self.state.lock().unwrap();
            match Self::gpu_index(&s, card) {
                Some(i) => s.gpus[i].unstable(),
                None => return StressResult { failed_to_start: Some("no such card".into()), ..Default::default() },
            }
        };
        LOADS.set(card, 1.0);
        let start = std::time::Instant::now();
        let mut r = StressResult::default();
        loop {
            let done = start.elapsed().as_secs_f64();
            let tel = self.gpu_telemetry(card);
            if let Some(t) = tel {
                r.max_temp = crate::gpu::max_opt(r.max_temp, t.temp_c);
                r.max_clock = crate::gpu::max_opt(r.max_clock, t.core_mhz);
                r.max_power = crate::gpu::max_opt(r.max_power, t.power_w);
                if done > secs * 0.5 {
                    r.min_clock_late = match (r.min_clock_late, t.core_mhz) {
                        (Some(a), Some(b)) => Some(a.min(b)),
                        (a, b) => a.or(b),
                    };
                }
            }
            progress(done.min(secs), secs, tel);
            if stop.load(Ordering::Relaxed) {
                r.stopped = true;
                break;
            }
            if unstable && done >= secs * 0.4 {
                // what an unstable setting does: the driver stops responding and Windows resets it (and logs it)
                r.device_removed = true;
                let now = crate::engine::now();
                self.poke(|s| s.resets.push(now));
                break;
            }
            if done >= secs {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        r.secs = start.elapsed().as_secs_f64().min(secs);
        LOADS.set(card, 0.0);
        r
    }

    fn boot_time(&self) -> u64 {
        self.state.lock().unwrap().boot
    }
    fn clean_shutdown_time(&self) -> u64 {
        self.state.lock().unwrap().clean_shutdown
    }
    fn boot_id(&self) -> u32 {
        self.state.lock().unwrap().boot_id
    }
    fn uptime(&self) -> u64 {
        // (0: not known; the guard then goes by the clock)
        self.state.lock().unwrap().uptime
    }
    fn last_alive(&self, _before: u64) -> u64 {
        self.state.lock().unwrap().alive
    }
    fn rates(&self) -> crate::slower::Rates {
        self.state.lock().unwrap().rates.clone()
    }
    fn core_classes(&self) -> usize {
        self.state.lock().unwrap().classes
    }
    fn facts(&self) -> crate::checkup::Facts {
        self.state.lock().unwrap().facts.clone()
    }
    fn driver_resets(&self, from: u64, to: u64) -> u32 {
        self.wait(|s| s.slow_log);
        self.state.lock().unwrap().resets.iter().filter(|t| **t >= from && **t <= to).count() as u32
    }
}

/// The load each imaginary card is under (1 during its stability test), shared in this process.
struct Loads(Mutex<BTreeMap<String, f64>>);

impl Loads {
    fn set(&self, card: &str, v: f64) {
        self.0.lock().unwrap().insert(card.to_string(), v);
    }
    fn get(&self, card: &str) -> f64 {
        self.0.lock().unwrap().get(card).copied().unwrap_or(0.04)
    }
}

static LOADS: Loads = Loads(Mutex::new(BTreeMap::new()));
