//! Plume Boost's window, drawn by hand (Direct2D): a sidebar with the pages, then the page itself — Overview (live
//! numbers, before/after), Slowdowns (what holds this PC back), Tweaks (switch, then Apply), Processor & graphics (clocks, the plan's processor limits, and
//! where real overclocking is done), Changes (undo), Settings.
//!
//! Applying, undoing and measuring run on other threads; the window only shows their results. Nothing changes the
//! PC without a click on Apply (or on a Processor page choice, or Undo), and anything that needs administrator rights
//! goes through Windows' own UAC prompt.

mod changes_view;
mod cpu_view;
pub mod draw;
pub mod flows;
mod gpu_view;
pub mod monitor;
mod overview;
mod paint;
mod settings_view;
mod slow_view;
mod switches;
mod tweaks_view;

use crate::{
    backend::{Fail, Shared, guids},
    engine::{Engine, Status, UndoLog},
    i18n::{fill, tf, tr},
    live::{self, Live, Wake},
    settings::{self, Settings},
    tweaks::{After, Profile, TWEAKS, by_id},
};
use flows::{Pending, Stress, Trying};
use plume_ui::{Area, Button, Canvas, Color, Cursor, Cx, Event, Gfx, Handler, Hits, PaintCx, Pt, Window};
use std::{
    any::Any,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::{Arc, Mutex, atomic::Ordering},
    time::Instant,
};

pub use plume_ui::parts::SIDEBAR_W;
const TOAST: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Overview,
    /// What slows this PC.
    Slow,
    Tweaks,
    Cpu,
    Gpu,
    Changes,
    Settings,
}

impl Page {
    pub fn key(self) -> &'static str {
        match self {
            Page::Overview => "overview",
            Page::Slow => "slow",
            Page::Tweaks => "tweaks",
            Page::Cpu => "cpu",
            Page::Gpu => "gpu",
            Page::Changes => "changes",
            Page::Settings => "settings",
        }
    }
    pub fn from_key(k: &str) -> Page {
        match k {
            "slow" => Page::Slow,
            "tweaks" => Page::Tweaks,
            "cpu" => Page::Cpu,
            "gpu" => Page::Gpu,
            "changes" => Page::Changes,
            "settings" => Page::Settings,
            _ => Page::Overview,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Min,
    Max,
    Close,
    Nav(Page),
    /// A profile card of the Tweaks page.
    Profile(usize),
    /// The switch of TWEAKS[i].
    Tick(usize),
    /// A tweak's row: opens or closes its details.
    Expand(usize),
    /// A paragraph folded under its title (its id).
    Fold(&'static str),
    /// The changes waiting on the Tweaks page are dropped.
    Discard,
    Apply,
    UndoAll,
    /// Undo of the i-th tweak of the Changes page.
    UndoTweak(usize),
    /// Puts in place again what something else undid since.
    ApplyAgain,
    Measure,
    /// Windows' display settings, from the i-th screen of "Slower than it should be".
    DisplaySettings(usize),
    // ── what slows this PC ──
    CheckAgain,
    /// The button of a brake: (one that is only worth knowing, its place).
    BrakeGo(bool, usize),
    /// Where a number comes from: (one that is only worth knowing, its place).
    BrakeSource(bool, usize),
    /// Overview's profile buttons: go to Tweaks with that profile ticked.
    StartProfile(usize),
    Choice(&'static str, usize),
    Toggle(&'static str),
    /// The Language setting: opens the list of languages.
    LangOpen,
    /// A click outside the open list of languages: closes it.
    LangShut,
    /// A line of the list of languages (its place in `settings_view::lang_choices`).
    Lang(usize),
    ModalOk,
    ModalCancel,
    ModalSwitch,
    Toast,
    Scrollbar,
    /// Covers what is under a dialog: clicks there do nothing.
    Inert,
    // ── graphics card page ──
    Card(usize),
    /// One step down (-1) or up (+1) of a knob.
    KnobStep(crate::gpu::Knob, i8),
    /// A slider's track (dragged).
    Slider(crate::gpu::Knob),
    FanMode(usize),
    FanFixed(i8),
    /// A fan curve point: (point, temperature or speed, step).
    FanPoint(usize, bool, i8),
    GpuTry,
    GpuStock,
    GpuDiscard,
    GpuTest,
    ProfileSave,
    ProfileLoad(usize),
    ProfileDelete(usize),
    ProfileSignin(usize),
    Monitor,
    // ── processor page ──
    CpuAttrib,
    // ── snapshots and Plume Backup ──
    SnapRestore(usize),
    SnapOpen(usize),
    BackupInstall,
    BackupWithout,
}

/// Why administrator rights are asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    /// Tweaks that change the whole PC (names).
    Apply(Vec<&'static str>),
    RestorePoint,
    Undo,
    /// A processor setting Windows refused.
    Power,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Modal {
    Confirm {
        ids: Vec<&'static str>,
        /// Tweaks switched off again: put back as before Plume Boost.
        offs: Vec<&'static str>,
        restore: bool,
    },
    Elevate(Why),
    RestoreFailed {
        ids: Vec<&'static str>,
        offs: Vec<&'static str>,
        reason: String,
    },
    UndoAll,
    Done {
        applied: Vec<&'static str>,
        back: Vec<&'static str>,
        failed: Vec<(String, String)>,
        after: Option<After>,
        /// A restore point was asked for, and Windows kept the one of the last 24 hours.
        older_point: bool,
    },
    /// Plume Backup isn't installed: install it, or go on without it.
    BackupMissing {
        pending: Pending,
    },
    /// "Keep these settings?" with its countdown.
    Keep,
    /// The stability test is running.
    Stress,
    StressDone {
        result: crate::gpu::StressResult,
        reverted: bool,
    },
    /// Restore a snapshot: what would change.
    Restore {
        dir: std::path::PathBuf,
        lines: Vec<String>,
        admin: bool,
    },
    /// The crash guard put the previous settings back.
    GpuReverted {
        reason: crate::gpu::Reason,
    },
    /// Intel's overclocking waiver, before an Arc card is changed. `stock`: "Stock settings" was asked for, not a try.
    Waiver {
        stock: bool,
    },
}

/// Numbers taken just before and just after a batch.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snap {
    pub plan: String,
    pub cpu_mhz: Option<f32>,
    pub timer: Option<(f32, f32, f32)>,
    pub mem_used: u64,
    pub wake: Option<Wake>,
}

fn take_snap(be: &Shared) -> Snap {
    let (used, _) = live::memory();
    Snap { plan: live::plan(be).1, cpu_mhz: live::cpu_now(), timer: live::timer_resolution(), mem_used: used, wake: live::measure_wake(250) }
}

/// The colours: plume-ui's theme (the same as every Plume app) with Plume Boost's accent, the cyan of its icon.
#[derive(Clone, Debug)]
pub struct Pal {
    /// The theme they come from: what the kit's controls are drawn with.
    pub skin: plume_ui::Theme,
    pub bg: Color,
    pub fill: Color,
    pub line: Color,
    pub t1: Color,
    pub t2: Color,
    pub t3: Color,
    pub t4: Color,
    pub accent: Color,
    pub red: Color,
    pub orange: Color,
    pub green: Color,
}

/// Plume Boost's icon colour, a little lighter in dark mode and deeper in light mode.
pub const ACCENT_DARK: u32 = 0x22d3ee;
pub const ACCENT_LIGHT: u32 = 0x0891b2;

impl Pal {
    pub fn new(dark: bool) -> Pal {
        // the icon's cyan, unless another colour is chosen in Plume Suite (Appearance)
        let own = Color::hex(if dark { ACCENT_DARK } else { ACCENT_LIGHT });
        let t = plume_ui::Theme::new(dark, plume_ui::look::accent(Some(own)).or(Some(own)));
        Pal {
            bg: t.bg,
            fill: t.fill,
            line: t.sep,
            t1: t.t1,
            t2: t.t2,
            t3: t.t3,
            t4: t.t4,
            accent: t.accent,
            red: t.red,
            orange: t.orange,
            green: t.green,
            skin: t,
        }
    }
}

pub struct App {
    pub win: Window,
    #[allow(dead_code)]
    pub gfx: Rc<Gfx>,
    pub pal: Pal,
    pub set: Settings,
    pub page: Page,
    pub be: Shared,
    pub engine: Arc<Mutex<Engine>>,
    pub live: Live,
    pub live_ctl: Arc<live::Control>,
    /// Status of each tweak, in the order of TWEAKS.
    pub statuses: Vec<Status>,
    /// A copy of the undo log for drawing.
    pub log: UndoLog,
    /// The tweaks Plume Boost made that something else undid since (and that are not being put back).
    pub drifted: Vec<&'static str>,
    /// The active plan's processor settings.
    pub limits: live::Limits,
    /// Windows 11's power mode, plugged in and on battery (None: this Windows has none), and whether the active plan
    /// uses it.
    pub modes: [Option<&'static str>; 2],
    pub plan_has_modes: bool,
    /// Whether the processor settings are shown in Windows' advanced power options (attribute 0).
    pub attribs_shown: bool,
    pub cards: Vec<crate::gpu::Card>,
    /// What the selected card is set to, and the values in the controls (not applied until Try).
    pub gpu_now: Option<crate::gpu::Tuning>,
    pub draft: Option<crate::gpu::Tuning>,
    pub trying: Option<Trying>,
    pub stress: Option<Stress>,
    pub profiles: crate::gpu::Profiles,
    pub snaps_list: Vec<(std::path::PathBuf, crate::snapshot::Manifest)>,
    /// The last word about the snapshot and Plume Backup's copy.
    pub backup_line: String,
    /// That word is a warning.
    pub backup_bad: bool,
    /// The crash guard could not put a card back: when it tries again.
    pub guard_again: Option<Instant>,
    /// Another thread is finding out what to do with the guard.
    pub guard_looking: bool,
    /// "Apply without Plume Backup" was chosen: not asked again until Plume Boost restarts.
    pub backup_skip: bool,
    pub monitor: Option<Window>,
    /// Sliders drawn this frame, and the one being dragged.
    pub sliders: Vec<(crate::gpu::Knob, plume_ui::Rect)>,
    pub drag_knob: Option<crate::gpu::Knob>,
    first_live: bool,
    pub admin: bool,
    pub battery: bool,
    pub ticked: Vec<&'static str>,
    /// Tweaks Plume Boost turned on, switched off again: put back at the next Apply.
    pub offs: Vec<&'static str>,
    /// The scrolled area being drawn (clicks are cut to it).
    pub sight: plume_ui::Rect,
    pub expanded: HashSet<&'static str>,
    pub wake: Option<Wake>,
    pub measuring: bool,
    /// What slows this PC, once looked at; and whether it is being looked at.
    pub report: Option<crate::checkup::Report>,
    pub checking: bool,
    pub busy: Option<&'static str>,
    pub snaps: Option<(Snap, Snap)>,
    pub hits: Hits<Hit>,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub scroll: HashMap<Page, f32>,
    pub content_h: f32,
    pub view_h: f32,
    pub drag_scroll: Option<(f32, f32)>,
    pub modal: Option<Modal>,
    pub toast: Option<(String, Instant)>,
    pub notes: Vec<String>,
    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    pub started: Instant,
    /// The list of languages of the settings, when open: the line under the mouse or the arrow keys.
    pub lang_menu: Option<usize>,
    /// The Language drop-down, as last drawn.
    pub lang_at: plume_ui::Rect,
}

pub fn with_app(h: &mut dyn Handler) -> Option<&mut App> {
    h.as_any().downcast_mut::<App>()
}

impl App {
    pub fn new(win: Window, gfx: Rc<Gfx>, dark_system: bool, be: Shared) -> App {
        let set = Settings::load();
        crate::i18n::set(&set.lang);
        let dark = match set.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => dark_system,
        };
        let sender = win.sender();
        let live_ctl = live::start(be.clone(), move |l| {
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.on_live(l, cx);
                }
            });
        });
        let engine = Arc::new(Mutex::new(Engine::new(be.clone(), Some(settings::data_dir()))));
        let ticked: Vec<&'static str> = set.ticked.iter().filter_map(|id| by_id(id)).map(|t| t.id).collect();
        let offs: Vec<&'static str> = set.offs.iter().filter_map(|id| by_id(id)).map(|t| t.id).collect();
        let mut app = App {
            win,
            gfx,
            pal: Pal::new(dark),
            page: Page::from_key(&set.page),
            be: be.clone(),
            engine,
            live: Live::default(),
            live_ctl,
            statuses: vec![Status::Off; TWEAKS.len()],
            log: UndoLog::default(),
            drifted: Vec::new(),
            limits: Default::default(),
            modes: [None; 2],
            plan_has_modes: false,
            attribs_shown: false,
            cards: Vec::new(),
            gpu_now: None,
            draft: None,
            trying: None,
            stress: None,
            profiles: Default::default(),
            snaps_list: Vec::new(),
            backup_line: String::new(),
            backup_bad: false,
            guard_again: None,
            guard_looking: false,
            backup_skip: false,
            monitor: None,
            sliders: Vec::new(),
            drag_knob: None,
            first_live: true,
            admin: be.is_admin(),
            battery: be.has_battery(),
            ticked,
            offs,
            sight: paint::EVERYWHERE,
            expanded: HashSet::new(),
            wake: None,
            measuring: false,
            report: None,
            checking: false,
            busy: None,
            snaps: None,
            hits: Hits::default(),
            hover: None,
            pressed: None,
            scroll: HashMap::new(),
            content_h: 0.0,
            view_h: 0.0,
            drag_scroll: None,
            modal: None,
            toast: None,
            notes: Vec::new(),
            started: Instant::now(),
            lang_menu: None,
            lang_at: plume_ui::Rect::default(),
            set,
        };
        app.refresh();
        app.reload_gpu();
        app.snaps_list = crate::snapshot::list();
        app
    }

    pub fn note(&mut self, s: impl Into<String>) {
        self.notes.push(s.into());
        if self.notes.len() > 60 {
            self.notes.remove(0);
        }
    }

    pub fn say(&mut self, text: impl Into<String>, cx: &mut Cx) {
        let t = text.into();
        self.note(format!("toast: {t}"));
        self.toast = Some((t, Instant::now()));
        cx.timer(TOAST, Some(4500));
        cx.repaint();
    }

    /// Reads the tweaks' state, the log and the plan's limits again (skipped while a batch holds the engine).
    pub fn refresh(&mut self) {
        let Ok(e) = self.engine.try_lock() else { return };
        self.statuses = TWEAKS.iter().map(|t| e.status(t)).collect();
        self.log = e.log.clone();
        self.drifted = e.drifted();
        drop(e);
        self.drifted.retain(|id| !self.offs.contains(id));
        let plan = self.be.active_plan().unwrap_or_default();
        self.limits = live::limits(&self.be, &plan);
        self.modes = [true, false].map(|ac| self.be.power_mode(ac));
        self.plan_has_modes = crate::backend::plan_has_modes(&self.be, &plan);
        self.attribs_shown = crate::snapshot::ATTRIB_SETTINGS.iter().all(|s| self.be.power_attrib(guids::SUB_PROCESSOR, s) == Some(0));
        self.admin = self.be.is_admin();
    }

    pub fn status_of(&self, id: &str) -> Status {
        TWEAKS.iter().position(|t| t.id == id).map(|i| self.statuses[i]).unwrap_or(Status::Unavailable)
    }

    pub fn available(&self, id: &str) -> bool {
        self.status_of(id) != Status::Unavailable
    }

    /// What the switches of the Tweaks page say now. `ours`: [`App::changed`].
    fn switches<'a>(&'a self, ours: &'a [String]) -> switches::Switches<'a> {
        switches::Switches { statuses: &self.statuses, ticked: self.ticked.clone(), offs: self.offs.clone(), ours }
    }
    pub fn to_apply(&self) -> Vec<&'static str> {
        self.switches(&[]).to_apply()
    }
    pub fn to_put_back(&self) -> Vec<&'static str> {
        self.switches(&self.changed()).to_put_back()
    }
    pub fn will_be_on(&self, i: usize) -> bool {
        self.switches(&self.changed()).will_be_on(i)
    }

    /// How many of a profile's tweaks are on now, and how many it has on this PC.
    pub fn profile_on(&self, p: Profile) -> (usize, usize) {
        let ids = self.profile_ticks(p);
        (ids.iter().filter(|id| self.status_of(id) == Status::On).count(), ids.len())
    }

    /// Tells the thread of the live numbers whether somebody looks at them.
    pub fn watch(&self) {
        // (the first reading always comes: it opens the monitor, and says what the start has to say)
        let used = self.first_live || self.monitor.is_some() || self.trying.is_some() || self.stress.is_some();
        self.live_ctl.watch(used || !self.win.is_minimized());
    }

    /// New live numbers; None: nobody looks at them, and only the crash guard goes on.
    fn on_live(&mut self, l: Option<Live>, cx: &mut Cx) {
        let Some(l) = l else {
            self.check_guard(cx);
            self.watch();
            return;
        };
        let samples = l.samples;
        self.live = l;
        if samples % 3 == 1 && self.busy.is_none() {
            self.refresh();
            if self.trying.is_none() && self.stress.is_none() && !self.draft_changed() {
                self.reload_gpu();
            }
        }
        if self.first_live {
            self.first_live = false;
            // (the page Plume Boost was left on)
            if self.page == Page::Slow {
                self.check_now(cx);
            }
            if self.set.monitor && self.monitor.is_none() {
                self.monitor = monitor::open(&self.gfx, self.pal.clone(), self.live.clone());
            }
            let refused = self.engine.try_lock().map(|e| e.refused.len()).unwrap_or(0);
            if refused > 0 {
                self.say(
                    fill(
                        tf(
                            "{} entries of the undo list were left out: Plume Boost never makes such changes.",
                            "{} entrées de la liste d'annulation ont été écartées : Plume Boost ne fait jamais ces changements.",
                        ),
                        &[&refused.to_string()],
                    ),
                    cx,
                );
            }
            self.restore_again(cx);
            // shown last: it matters more (the toast shows one message)
            // (or moved earlier by a run without a window, at sign-in for example, which could not say it)
            let dir = crate::settings::data_dir();
            // (one that was deleted since: the next damaged list may take its name)
            let kept = crate::engine::kept_aside(&dir);
            if self.set.told_logs.iter().any(|n| !kept.contains(n)) {
                self.set.told_logs.retain(|n| kept.contains(n));
                self.set.save();
            }
            let bad = self.engine.try_lock().ok().and_then(|e| e.bad_log.clone().or_else(|| crate::engine::untold_log(&dir, &self.set.told_logs)));
            if let Some(bad) = bad {
                self.say(
                    fill(
                        tf(
                            "The undo list could not be read. It was kept as {} and a new one was started.",
                            "La liste d'annulation n'a pas pu être lue. Elle a été gardée sous {} et une nouvelle a été commencée.",
                        ),
                        &[&bad.display().to_string()],
                    ),
                    cx,
                );
                self.set.told_logs = kept;
                self.set.save();
            }
        }
        if samples % 5 == 1 {
            self.check_guard(cx);
        }
        // the monitor window: its readings, or forget it once closed
        if let Some(w) = &self.monitor {
            if monitor::alive(w) {
                let (l, pal) = (self.live.clone(), self.pal.clone());
                w.with(move |h, cx| monitor::update(h, l, pal, cx));
            } else {
                self.monitor = None;
                self.set.monitor = false;
                self.set.save();
            }
        }
        self.watch();
        cx.repaint();
    }

    pub fn set_theme(&mut self) {
        let dark = match self.set.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => crate::system_dark(),
        };
        self.pal = Pal::new(dark);
        self.win.set_dark(dark);
    }

    pub fn settings_changed(&mut self, cx: &mut Cx) {
        self.set.ticked = self.ticked.iter().map(|s| s.to_string()).collect();
        self.set.offs = self.offs.iter().map(|s| s.to_string()).collect();
        self.set.save();
        crate::i18n::set(&self.set.lang);
        self.set_theme();
        cx.repaint();
    }

    pub fn go(&mut self, p: Page, cx: &mut Cx) {
        self.lang_menu = None;
        self.page = p;
        self.set.page = p.key().into();
        self.set.save();
        self.refresh();
        if p == Page::Gpu {
            self.reload_gpu();
        }
        if p == Page::Slow && self.report.is_none() {
            self.check_now(cx);
        }
        if p == Page::Changes {
            self.snaps_list = crate::snapshot::list();
        }
        cx.repaint();
    }

    pub fn scroll(&self) -> f32 {
        self.scroll.get(&self.page).copied().unwrap_or(0.0)
    }

    pub fn set_scroll(&mut self, v: f32) {
        let max = (self.content_h - self.view_h).max(0.0);
        self.scroll.insert(self.page, v.clamp(0.0, max));
    }

    // ── ticking ──────────────────────────────────────────────────────────────────────────────────────────────────

    fn profile_ticks(&self, p: Profile) -> Vec<&'static str> {
        p.ticks(|id| self.available(id))
    }

    fn match_profile(&mut self) {
        let mut mine = self.ticked.clone();
        mine.sort();
        self.set.profile = Profile::ALL
            .into_iter()
            .find(|p| {
                let mut t = self.profile_ticks(*p);
                t.sort();
                t == mine
            })
            .map(|p| p.key().to_string())
            .unwrap_or_default();
    }

    pub fn choose_profile(&mut self, p: Profile, cx: &mut Cx) {
        self.ticked = self.profile_ticks(p);
        self.offs.clear();
        self.set.profile = p.key().into();
        self.note(format!("profile {}: {:?}", p.key(), self.ticked));
        self.settings_changed(cx);
    }

    /// The switch of TWEAKS[i]: on or off at the next Apply. Nothing changes before.
    pub fn tick(&mut self, i: usize, cx: &mut Cx) {
        let Some(t) = TWEAKS.get(i) else { return };
        if !self.available(t.id) {
            return;
        }
        let ours = self.changed();
        let mut sw = self.switches(&ours);
        if !sw.press(i) {
            self.say(
                tf("It was already on before Plume Boost: there is nothing to put back.", "C'était déjà actif avant Plume Boost : il n'y a rien à remettre."),
                cx,
            );
            return;
        }
        (self.ticked, self.offs) = (sw.ticked, sw.offs);
        self.match_profile();
        self.settings_changed(cx);
    }

    /// Drops the changes waiting for Apply: every switch shows the PC as it is.
    pub fn discard(&mut self, cx: &mut Cx) {
        let mut sw = self.switches(&[]);
        sw.discard();
        (self.ticked, self.offs) = (sw.ticked, sw.offs);
        self.match_profile();
        self.settings_changed(cx);
    }

    // ── applying ─────────────────────────────────────────────────────────────────────────────────────────────────

    pub fn ask_apply(&mut self, cx: &mut Cx) {
        if self.busy.is_some() {
            return;
        }
        let (ids, offs) = (self.to_apply(), self.to_put_back());
        self.ask(ids, offs, cx);
    }

    /// "Apply again" on what Windows or another program undid.
    fn apply_again(&mut self, cx: &mut Cx) {
        if self.busy.is_none() {
            self.ask(self.drifted.clone(), Vec::new(), cx);
        }
    }

    fn ask(&mut self, ids: Vec<&'static str>, offs: Vec<&'static str>, cx: &mut Cx) {
        if ids.is_empty() && offs.is_empty() {
            self.say(tf("Nothing to apply", "Rien à appliquer"), cx);
            return;
        }
        let mut admin_ids = self.engine.lock().map(|e| e.admin_needed(&ids)).unwrap_or_default();
        admin_ids.extend(offs.iter().copied().filter(|id| self.log.entries.iter().any(|e| e.tweak == **id && e.before.needs_admin())));
        self.modal = Some(if !admin_ids.is_empty() && !self.admin {
            Modal::Elevate(Why::Apply(admin_ids))
        } else {
            Modal::Confirm { ids, offs, restore: self.set.restore_point }
        });
        cx.repaint();
    }

    fn confirm_ok(&mut self, cx: &mut Cx) {
        let Some(Modal::Confirm { ids, offs, restore }) = self.modal.clone() else { return };
        if restore && !self.admin {
            self.modal = Some(Modal::Elevate(Why::RestorePoint));
            cx.repaint();
            return;
        }
        self.modal = None;
        self.guarded(Pending::Apply { ids, offs, restore }, cx);
    }

    pub fn start_apply(&mut self, ids: Vec<&'static str>, offs: Vec<&'static str>, restore: bool, cx: &mut Cx) {
        self.busy = Some(if restore { "Creating a restore point…" } else { "Applying…" });
        self.note(format!("apply {ids:?} put back {offs:?} restore={restore}"));
        cx.repaint();
        let (engine, be, sender) = (self.engine.clone(), self.be.clone(), cx.sender());
        let (pbe, why, detail, backup) = self.protect_args(&Pending::Apply { ids: ids.clone(), offs: offs.clone(), restore });
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let pr = flows::protect(&pbe, why, &detail, backup, None);
            let before = take_snap(&be);
            let mut e = engine.lock().unwrap();
            let point = if restore { e.restore_point() } else { Ok(true) };
            if let Err(f) = point {
                drop(e);
                let reason = f.text();
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h) {
                        app.busy = None;
                        app.on_protected(&pr);
                        app.note(format!("restore point failed: {reason}"));
                        app.modal = Some(Modal::RestoreFailed { ids, offs, reason });
                        app.refresh();
                        cx.repaint();
                    }
                });
                return;
            }
            // what was switched off goes back first: a new power plan then starts from the one before Plume Boost
            let undone: Vec<(&'static str, Option<Fail>)> = offs.iter().map(|id| (*id, e.undo(id).into_iter().next())).collect();
            let r = e.apply(&ids);
            drop(e);
            // let Windows settle (timer, clocks) before reading again
            std::thread::sleep(std::time::Duration::from_millis(600));
            let after = take_snap(&be);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.busy = None;
                    app.on_protected(&pr);
                    app.note(format!("restore point asked {restore}, made {point:?}"));
                    app.note(format!("applied {:?}, already {:?}, failed {:?}, put back {undone:?}", r.applied, r.already, r.failed));
                    app.snaps = Some((before, after));
                    app.refresh();
                    let back: Vec<&'static str> = undone.iter().filter(|u| u.1.is_none()).map(|u| u.0).collect();
                    app.offs.retain(|id| !back.contains(id));
                    app.settings_changed(cx);
                    let mut failed: Vec<(&'static str, Fail)> = r.failed.clone();
                    failed.extend(undone.into_iter().filter_map(|(id, f)| Some((id, f?))));
                    let needs_admin = failed.iter().any(|(_, f)| *f == Fail::NeedsAdmin);
                    app.modal = Some(if needs_admin && !app.admin && r.applied.is_empty() && back.is_empty() {
                        Modal::Elevate(Why::Apply(failed.iter().map(|f| f.0).collect()))
                    } else {
                        // (a setting put back waits for what turning it on waited for)
                        let after = back.iter().filter_map(|id| by_id(id)).map(|t| t.after).chain(r.after).max();
                        Modal::Done {
                            applied: r.applied.clone(),
                            back,
                            failed: failed.iter().map(|(id, f)| (changed_title(id), f.text())).collect(),
                            after,
                            older_point: point == Ok(false),
                        }
                    });
                    cx.repaint();
                }
            });
        });
    }

    // ── undoing ──────────────────────────────────────────────────────────────────────────────────────────────────

    pub fn ask_undo_all(&mut self, cx: &mut Cx) {
        if self.log.entries.is_empty() || self.busy.is_some() {
            return;
        }
        self.modal = Some(Modal::UndoAll);
        cx.repaint();
    }

    fn undo_all_ok(&mut self, cx: &mut Cx) {
        if self.log.entries.iter().any(|e| e.before.needs_admin()) && !self.admin {
            self.modal = Some(Modal::Elevate(Why::Undo));
            cx.repaint();
            return;
        }
        self.modal = None;
        self.guarded(Pending::UndoAll, cx);
    }

    pub fn undo_tweak(&mut self, i: usize, cx: &mut Cx) {
        let changed = self.changed();
        let Some(id) = changed.get(i).cloned() else { return };
        if self.log.entries.iter().any(|e| e.tweak == id && e.before.needs_admin()) && !self.admin {
            self.modal = Some(Modal::Elevate(Why::Undo));
            cx.repaint();
            return;
        }
        self.run_undo(Some(id), cx);
    }

    /// Undoes one tweak, or everything (None: after a snapshot), on another thread.
    pub fn run_undo(&mut self, id: Option<String>, cx: &mut Cx) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some("Undoing…");
        self.note(format!("undo {}", id.as_deref().unwrap_or("everything")));
        cx.repaint();
        let (engine, sender) = (self.engine.clone(), cx.sender());
        let prot = id.is_none().then(|| self.protect_args(&Pending::UndoAll));
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let pr = prot.map(|(be, why, detail, backup)| flows::protect(&be, why, &detail, backup, None));
            // (`gpu`: the graphics cards are as before Plume Boost, so the crash guard has nothing left to watch)
            let (fails, gpu, notices): (Vec<Fail>, bool, Vec<String>) = {
                let mut e = engine.lock().unwrap();
                let (fails, gpu) = match &id {
                    Some(t) => (e.undo(t), t == "gpu"),
                    None => (e.undo_all().into_iter().map(|f| f.1).collect(), true),
                };
                let gpu = gpu && !e.log.entries.iter().any(|x| x.tweak == "gpu");
                (fails, gpu, std::mem::take(&mut e.notices))
            };
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.busy = None;
                    if let Some(pr) = &pr {
                        app.on_protected(pr);
                    }
                    if gpu {
                        crate::gpu::Guard::clear();
                    }
                    app.refresh();
                    app.sync_signin();
                    app.draft = None;
                    app.reload_gpu();
                    let mut msg = match (&id, fails.len()) {
                        (_, n) if n > 0 => fill(tr("{} changes could not be put back: {}"), &[&n.to_string(), &fails[0].text()]),
                        (None, _) => tr("Everything Plume Boost changed is back as it was.").to_string(),
                        (Some(t), _) => fill(tr("{} is back as it was."), &[&changed_title(t)]),
                    };
                    // what was put back differently (the plan used before no longer exists)
                    for n in &notices {
                        msg = format!("{msg} {n}");
                    }
                    app.say(msg, cx);
                    // (a card's driver may refuse for want of rights that nothing announced)
                    if fails.contains(&Fail::NeedsAdmin) && !app.admin {
                        app.modal = Some(Modal::Elevate(Why::Undo));
                    }
                }
            });
        });
    }

    /// The tweaks with changes in the log, newest first.
    pub fn changed(&self) -> Vec<String> {
        self.log.changed()
    }

    // ── the processor page ───────────────────────────────────────────────────────────────────────────────────────

    /// A processor limit chosen on the Processor page: applied at once to the active plan, logged as "cpu".
    pub fn set_limit(&mut self, setting: &'static str, ac: bool, val: u32, cx: &mut Cx) {
        if self.busy.is_some() {
            return;
        }
        let cur = &self.limits[if ac { 0 } else { 1 }][limit_index(setting)];
        // (every way of having the turbo on is "On")
        let same = |v: u32| v == val || (setting == guids::BOOST_MODE && v != 0 && val != 0);
        if !cur.is_empty() && cur.iter().all(|v| same(*v)) {
            return;
        }
        self.note(format!("limit {setting} ac={ac} -> {val}"));
        self.guarded(Pending::Limit { setting, ac, val }, cx);
    }

    /// The power mode chosen on the Processor page: applied at once, logged as "cpu".
    fn set_mode(&mut self, ac: bool, mode: &'static str, cx: &mut Cx) {
        if self.busy.is_some() || !self.plan_has_modes || self.modes[if ac { 0 } else { 1 }] == Some(mode) {
            return;
        }
        self.note(format!("power mode ac={ac} -> {mode}"));
        self.guarded(Pending::Mode { ac, mode }, cx);
    }

    /// A slider dragged to `x`.
    fn slide_to(&mut self, k: crate::gpu::Knob, x: f32) {
        let Some((_, r)) = self.sliders.iter().find(|(n, _)| *n == k).copied() else { return };
        let Some(range) = self.gpu_card().and_then(|c| c.caps.range(k)) else { return };
        let t = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64;
        self.knob_set(k, range.min + t * (range.max - range.min));
    }

    pub fn measure(&mut self, cx: &mut Cx) {
        if self.measuring {
            return;
        }
        self.measuring = true;
        cx.repaint();
        let sender = cx.sender();
        std::thread::spawn(move || {
            let w = live::measure_wake(400);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.measuring = false;
                    app.wake = w;
                    app.note(format!("wake: {w:?}"));
                    cx.repaint();
                }
            });
        });
    }

    // ── administrator rights ─────────────────────────────────────────────────────────────────────────────────────

    /// "Restart as administrator": Windows' UAC prompt, then this window closes and the new one opens on the same
    /// page with the same ticks. On the imaginary PC of the tests, it simply gets the rights.
    pub fn elevate(&mut self, cx: &mut Cx) {
        self.modal = None;
        if self.be.grant_admin_for_test() {
            self.note("elevate: test PC granted administrator rights");
            self.refresh();
            self.say(tr("Test mode: the imaginary PC now has administrator rights."), cx);
            return;
        }
        self.settings_changed(cx);
        match crate::run_elevated(Some(self.win.hwnd), "--elevated", false) {
            Some(_) => {
                self.note("elevate: started as administrator, closing");
                self.live_ctl.stop.store(true, Ordering::Relaxed);
                self.win.close();
            }
            None => self.say(tr("Plume Boost was not started as administrator."), cx),
        }
    }
}

/// The title of a tweak (or of the Processor / Graphics pages' own changes).
pub fn changed_title(id: &str) -> String {
    match crate::tweaks::any_by_id(id) {
        Some(t) => t.title.get().to_string(),
        None if id == "cpu" => tr("Processor limits").to_string(),
        None if id == "gpu" => crate::i18n::tf("Graphics card", "Carte graphique").to_string(),
        None if id == "gpu_signin" => crate::i18n::tf("Graphics profile at sign-in", "Profil graphique à la connexion").to_string(),
        None => id.to_string(),
    }
}

/// "Plugged in" / "On battery" × the processor settings: the Processor page's choices.
pub const LIMIT_ROWS: [(&str, bool, &str); 10] = [
    ("min_ac", true, guids::PROC_MIN),
    ("max_ac", true, guids::PROC_MAX),
    ("boost_ac", true, guids::BOOST_MODE),
    ("epp_ac", true, guids::EPP),
    ("park_ac", true, guids::PARK_MIN),
    ("min_dc", false, guids::PROC_MIN),
    ("max_dc", false, guids::PROC_MAX),
    ("boost_dc", false, guids::BOOST_MODE),
    ("epp_dc", false, guids::EPP),
    ("park_dc", false, guids::PARK_MIN),
];
/// The power mode's own rows, plugged in and on battery.
pub const MODE_ROWS: [&str; 2] = ["mode_ac", "mode_dc"];
pub const MIN_CHOICES: [u32; 3] = [5, 50, 100];
pub const MAX_CHOICES: [u32; 3] = [100, 99, 80];
/// Off, or on: on processors that choose their own clocks, Microsoft documents the other modes as the same as on.
pub const BOOST_CHOICES: [u32; 2] = [0, 2];
pub const EPP_CHOICES: [u32; 5] = [0, 25, 50, 80, 100];
pub const PARK_CHOICES: [u32; 3] = [10, 50, 100];

pub fn choices_of(setting: &str) -> &'static [u32] {
    match setting {
        guids::PROC_MIN => &MIN_CHOICES,
        guids::PROC_MAX => &MAX_CHOICES,
        guids::EPP => &EPP_CHOICES,
        guids::PARK_MIN => &PARK_CHOICES,
        _ => &BOOST_CHOICES,
    }
}

/// The index of a setting in `limits`.
pub fn limit_index(setting: &str) -> usize {
    match setting {
        guids::PROC_MIN => 0,
        guids::PROC_MAX => 1,
        guids::BOOST_MODE => 2,
        guids::EPP => 3,
        _ => 4,
    }
}

impl Handler for App {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.paint_all(c, cx);
        #[cfg(feature = "test-hook")]
        crate::test_hook::shoot(c);
    }
    fn event(&mut self, ev: Event, cx: &mut Cx) {
        self.handle(ev, cx);
    }
    fn area(&self, p: Pt) -> Area {
        match self.hits.at(p) {
            Some(Hit::Max) => Area::MaxButton,
            Some(Hit::Min | Hit::Close) => Area::Control,
            Some(_) => Area::Client,
            None if p.y < plume_ui::parts::TITLE_H && self.modal.is_none() => Area::Caption,
            None => Area::Client,
        }
    }
    fn cursor(&self, p: Pt) -> Cursor {
        match self.hits.at(p) {
            Some(Hit::Min | Hit::Max | Hit::Close | Hit::Inert | Hit::Toast) | None => Cursor::Arrow,
            Some(_) => Cursor::Hand,
        }
    }
    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

impl App {
    fn handle(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::MouseMove { p, .. } => {
                if let Some(k) = self.drag_knob {
                    self.slide_to(k, p.x);
                    cx.repaint();
                    return;
                }
                if let Some((y0, s0)) = self.drag_scroll {
                    let k = self.content_h / self.view_h.max(1.0);
                    self.set_scroll(s0 + (p.y - y0) * k);
                    cx.repaint();
                    return;
                }
                let h = self.hits.at(p).cloned();
                if let Some(Hit::Lang(k)) = h
                    && self.lang_menu.is_some()
                {
                    self.lang_menu = Some(k);
                }
                if h != self.hover {
                    self.hover = h;
                    cx.repaint();
                }
            }
            Event::MouseLeave => {
                self.hover = None;
                cx.repaint();
            }
            Event::MouseDown { p, button: Button::Left, .. } => {
                let h = self.hits.at(p).cloned();
                if h == Some(Hit::Scrollbar) {
                    self.drag_scroll = Some((p.y, self.scroll()));
                    cx.capture(true);
                    return;
                }
                if let Some(Hit::Slider(k)) = h {
                    self.drag_knob = Some(k);
                    self.slide_to(k, p.x);
                    cx.capture(true);
                    cx.repaint();
                    return;
                }
                self.pressed = h;
                cx.capture(true);
                cx.repaint();
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                cx.capture(false);
                if self.drag_scroll.take().is_some() || self.drag_knob.take().is_some() {
                    cx.repaint();
                    return;
                }
                let up = self.hits.at(p).cloned();
                if let (Some(a), Some(b)) = (self.pressed.take(), up)
                    && a == b
                {
                    self.act(a, cx);
                }
                cx.repaint();
            }
            Event::Wheel { dy, .. } => {
                // (an open list closes: its row moves away from it)
                self.lang_menu = None;
                if self.modal.is_none() {
                    let s = self.scroll();
                    self.set_scroll(s - dy * 56.0);
                    cx.repaint();
                }
            }
            Event::Key { vk, .. } if self.lang_menu.is_some() && self.modal.is_none() => {
                self.lang_key(vk, cx);
                cx.handled();
            }
            Event::Key { vk, .. } => match vk {
                0x1b if self.modal.is_some() => {
                    self.act(Hit::ModalCancel, cx);
                    cx.handled();
                    cx.repaint();
                }
                0x0d if self.modal.is_some() => {
                    self.act(Hit::ModalOk, cx);
                    cx.handled();
                }
                _ => {}
            },
            Event::Timer(flows::KEEP_TIMER) => self.keep_tick(cx),
            Event::Timer(TOAST) => {
                if self.toast.as_ref().is_some_and(|(_, t)| t.elapsed().as_millis() >= 4400) {
                    self.toast = None;
                    cx.timer(TOAST, None);
                    cx.repaint();
                }
            }
            Event::SystemTheme => {
                if self.set.theme == "system" {
                    self.set_theme();
                    cx.repaint();
                }
            }
            Event::Opened(_) => self.win.bring_to_front(),
            Event::Resized => {
                self.watch();
                cx.repaint();
            }
            Event::Scale | Event::Active(_) => cx.repaint(),
            Event::Close | Event::EndSession => {
                self.live_ctl.stop.store(true, Ordering::Relaxed);
                self.stress_stop();
                if let Some(w) = self.monitor.take() {
                    w.close();
                }
                // a try still open when the window closes, or Windows with it, is not kept
                if self.trying.is_some() {
                    self.revert("window closed", cx);
                }
                self.set.save();
            }
            _ => {}
        }
    }

    pub fn act(&mut self, h: Hit, cx: &mut Cx) {
        match h {
            Hit::Min => self.win.minimize(),
            Hit::Max => self.win.toggle_maximize(),
            Hit::Close => self.win.close(),
            Hit::Nav(p) => self.go(p, cx),
            Hit::Profile(i) | Hit::StartProfile(i) => {
                if let Some(p) = Profile::ALL.get(i) {
                    self.choose_profile(*p, cx);
                    if self.page != Page::Tweaks {
                        self.go(Page::Tweaks, cx);
                    }
                }
            }
            Hit::Tick(i) => self.tick(i, cx),
            Hit::Expand(i) => {
                if let Some(t) = TWEAKS.get(i)
                    && !self.expanded.remove(t.id)
                {
                    self.expanded.insert(t.id);
                }
                cx.repaint();
            }
            Hit::Fold(id) => {
                if !self.expanded.remove(id) {
                    self.expanded.insert(id);
                }
                cx.repaint();
            }
            Hit::Discard => self.discard(cx),
            Hit::ApplyAgain => self.apply_again(cx),
            Hit::Apply => self.ask_apply(cx),
            Hit::UndoAll => self.ask_undo_all(cx),
            Hit::UndoTweak(i) => self.undo_tweak(i, cx),
            Hit::Measure => self.measure(cx),
            Hit::CheckAgain => self.check_now(cx),
            Hit::BrakeGo(..) | Hit::BrakeSource(..) => self.slow_act(&h, cx),
            Hit::DisplaySettings(_) => {
                if !self.be.is_test() {
                    self.win.open("ms-settings:display-advanced");
                }
                self.note("display settings");
            }
            Hit::Choice(key, i) if ["min_", "max_", "boost_", "epp_", "park_"].iter().any(|p| key.starts_with(p)) => {
                if let Some((_, ac, setting)) = LIMIT_ROWS.iter().find(|r| r.0 == key)
                    && let Some(v) = choices_of(setting).get(i)
                {
                    self.set_limit(setting, *ac, *v, cx);
                }
            }
            Hit::Choice(key, i) if MODE_ROWS.contains(&key) => {
                if let Some(m) = guids::MODES.get(i) {
                    self.set_mode(key == MODE_ROWS[0], m, cx);
                }
            }
            Hit::Choice(..) | Hit::Toggle(_) | Hit::LangOpen | Hit::LangShut | Hit::Lang(_) => self.settings_act(h, cx),
            Hit::ModalSwitch => {
                if let Some(Modal::Confirm { restore, .. }) = &mut self.modal {
                    *restore = !*restore;
                    self.set.restore_point = *restore;
                    self.set.save();
                }
                cx.repaint();
            }
            Hit::Card(i) => self.select_card(i, cx),
            Hit::KnobStep(k, d) => self.knob_step(k, d, cx),
            Hit::Slider(_) => {}
            Hit::FanMode(i) => self.fan_mode(i, cx),
            Hit::FanFixed(d) => self.fan_fixed_step(d, cx),
            Hit::FanPoint(i, t, d) => self.fan_point(i, t, d, cx),
            Hit::GpuTry => self.gpu_try(cx),
            Hit::GpuStock => self.gpu_stock(cx),
            Hit::GpuDiscard => {
                self.draft = self.gpu_now.clone();
                cx.repaint();
            }
            Hit::GpuTest => self.stress_start(cx),
            Hit::ProfileSave => self.profile_save(cx),
            Hit::ProfileLoad(i) => self.profile_load(i, cx),
            Hit::ProfileDelete(i) => self.profile_delete(i, cx),
            Hit::ProfileSignin(i) => {
                let name = self.profiles.list.get(i).map(|p| p.name.clone());
                let off = name.is_some() && self.profiles.signin == name && !self.set.gpu_signin_blocked;
                self.set_signin(if off { None } else { name }, cx);
            }
            Hit::Monitor => self.toggle_monitor(cx),
            Hit::CpuAttrib => {
                let val = if self.attribs_shown { 1 } else { 0 };
                if !self.admin {
                    self.modal = Some(Modal::Elevate(Why::Power));
                    cx.repaint();
                } else {
                    self.guarded(Pending::Attrib { setting: guids::EPP, val }, cx);
                }
            }
            Hit::SnapRestore(i) => self.ask_restore(i, cx),
            Hit::SnapOpen(i) => {
                if let Some((d, _)) = self.snaps_list.get(i) {
                    if !self.be.is_test() {
                        self.win.open(&d.display().to_string());
                    }
                    self.note(format!("open {}", d.display()));
                }
            }
            Hit::BackupInstall => self.backup_install(cx),
            Hit::BackupWithout => self.backup_without(cx),
            Hit::ModalOk => match self.modal.clone() {
                Some(Modal::Confirm { .. }) => self.confirm_ok(cx),
                Some(Modal::BackupMissing { .. }) => self.backup_install(cx),
                Some(Modal::Keep) => self.keep(cx),
                Some(Modal::Stress) => self.stress_stop(),
                Some(Modal::Restore { .. }) => self.restore_ok(cx),
                Some(Modal::Waiver { .. }) => self.accept_waiver(cx),
                Some(Modal::StressDone { .. }) | Some(Modal::GpuReverted { .. }) => {
                    self.modal = None;
                    cx.repaint();
                }
                Some(Modal::Elevate(_)) => self.elevate(cx),
                Some(Modal::RestoreFailed { ids, offs, .. }) => {
                    self.modal = None;
                    self.start_apply(ids, offs, false, cx);
                }
                Some(Modal::UndoAll) => self.undo_all_ok(cx),
                Some(Modal::Done { .. }) | None => {
                    self.modal = None;
                    cx.repaint();
                }
            },
            Hit::ModalCancel => match self.modal {
                Some(Modal::Keep) => self.revert("user", cx),
                Some(Modal::Stress) => self.stress_stop(),
                _ => {
                    self.modal = None;
                    cx.repaint();
                }
            },
            Hit::Toast => {
                self.toast = None;
                cx.repaint();
            }
            Hit::Scrollbar | Hit::Inert => {}
        }
    }
}
