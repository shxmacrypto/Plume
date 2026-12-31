//! The window of Plume Backup: the plans, the editor of a plan, the restore view and the settings. Backups run on
//! their own thread, one at a time, and report here through the window's sender; the schedules are checked every
//! half minute and whenever a drive is plugged in.

mod locked;
mod paint;
mod restore_view;
mod status;

use restore_view::List;
use status::{Info, State};

use crate::{
    engine::{self, Entry, Fail, Mode, Phase, Plan, Progress, Report, Schedule, Snapshot, Target},
    i18n::{self, fill, tr},
    lock::Key,
    settings::{PlanState, Settings, Store, fail_code, past},
    sys,
};
use plume_ui::{Area, Button, Color, Cursor, Cx, Event, Gfx, Handler, Hits, Pt, Rect, Theme, Window, dialogs, parts};
use std::{
    any::Any,
    cell::Cell,
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

/// Emerald, the colour of the icon.
pub const ACCENT: u32 = 0x059669;

/// The backups shown under a plan that is alone.
pub const RECENT: usize = 6;

const TICK: usize = 1;
const SCHED: usize = 2;
/// After a failed attempt, a schedule waits this long before trying again.
const RETRY: u64 = 15 * 60;

/// Nothing is said of a destination that is away before the app has run this long: after a start of the PC, a drive or
/// a share takes its time.
fn settled() -> Duration {
    #[cfg(feature = "test-hook")]
    if std::env::var_os("PLUME_TEST_SETTLED").is_some() {
        return Duration::ZERO;
    }
    Duration::from_secs(10 * 60)
}

/// Choices offered by the steppers of the editor (0: no limit / forever).
pub const KEEP: [u32; 10] = [3, 5, 7, 10, 14, 20, 30, 50, 100, 0];
pub const DAYS: [u32; 8] = [0, 7, 14, 30, 60, 90, 180, 365];
pub const DELETED_DAYS: [u32; 8] = [7, 14, 30, 60, 90, 180, 365, 0];

/// The choices of the Language setting: System, then every language of Plume under its own name (code, label).
pub fn lang_choices() -> Vec<(&'static str, &'static str)> {
    std::iter::once(("system", tr("System"))).chain(plume_ui::lang::ALL.iter().map(|&(_, code, name)| (code, name))).collect()
}

/// Where a stored Language setting is in `lang_choices`; anything that is not a language of Plume is System (0).
pub fn lang_index(code: &str) -> usize {
    let l = plume_ui::lang::Lang::parse(code);
    plume_ui::lang::ALL.iter().position(|a| Some(a.0) == l).map_or(0, |i| i + 1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Plans,
    Edit,
    Restore,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Dest,
    Excludes,
    /// The search of the restore page.
    Find,
    /// The password of a plan to encrypt, twice; the one of the backups shown.
    Pass,
    Again,
    Unlock,
}

impl Field {
    pub fn secret(self) -> bool {
        matches!(self, Field::Pass | Field::Again | Field::Unlock)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
    Min,
    Max,
    Close,
    Nav(View),
    NewPlan,
    Run(usize),
    Stop(usize),
    Edit(usize),
    Open(usize),
    /// The remedies of a plan's problem: edit it, run it again, see the files left out.
    Fix(usize),
    Retry(usize),
    /// A full destination: lets the plan remove its oldest versions, and runs it again.
    Room(usize),
    RoomYes,
    RoomNo,
    Errors(usize),
    ErrorsClose,
    /// One of the last backups of the only plan: opens it in the restore page.
    Recent(usize),
    Field(Field),
    AddSource,
    RemoveSource(usize),
    ChooseDest,
    Sched(Schedule),
    HourDown,
    HourUp,
    SetMode(Mode),
    KeepDown,
    KeepUp,
    DaysDown,
    DaysUp,
    DeletedDown,
    DeletedUp,
    SkipTemp,
    Verify,
    /// "Back up files that are only in the cloud", in the editor; and the two answers to the question of a plan.
    Cloud,
    CloudYes(usize),
    CloudNo(usize),
    MakeRoom,
    /// "Encrypt this backup"; the recovery text of the plan of the editor, on the screen.
    Encrypt,
    Recovery,
    RecoverySave,
    RecoveryClose,
    /// The password of the backups shown was typed.
    Unlock,
    Paused,
    Save,
    Cancel,
    Delete,
    DeleteYes,
    DeleteNo,
    RPlan(usize),
    /// Backups that are no plan's (`App::others`): opens a folder, one of them.
    ROpen,
    ROther(usize),
    /// The drop-down of the plans (when they are many).
    RPlans,
    FindClear,
    /// "Only what changed".
    Changes,
    /// The versions of the selected file: the drop-down, one of them.
    HistOpen,
    Hist(usize),
    Snap(usize),
    Row(usize),
    Crumb(usize),
    Up,
    RestoreHere,
    RestoreTo,
    RestoreStop,
    Autostart,
    Background,
    NotifyOk,
    NotifyFail,
    /// The Language row: opens the list of languages.
    LangOpen,
    /// A click outside the open list: closes it.
    LangShut,
    /// A line of the list of languages (its place in `lang_choices`).
    Lang(u8),
    Theme(u8),
    /// The scroll bar of a zone.
    Bar(Zone),
    /// Under a dialog: takes the clicks, does nothing.
    Inert,
    Toast,
}

/// The plan being edited.
pub struct Draft {
    /// Its place in the list (None: a new plan).
    pub index: Option<usize>,
    pub plan: Plan,
    pub excludes: String,
    /// A new plan to encrypt, and its password typed twice.
    pub encrypt: bool,
    pub pass: Zeroizing<String>,
    pub again: Zeroizing<String>,
}

impl Draft {
    /// The destination was chosen (the same one, after another drive took its place, included): the drive that is
    /// there now is the plan's, its serial number is read when the plan is saved.
    pub fn set_dest(&mut self, p: PathBuf) {
        self.plan.dest = p;
        self.plan.dest_serial = None;
    }

    pub fn set(&mut self, f: Field, text: String) {
        match f {
            Field::Name => self.plan.name = text,
            Field::Dest => {
                let p = PathBuf::from(text.trim());
                if p != self.plan.dest {
                    self.set_dest(p);
                }
            }
            Field::Excludes => self.excludes = text,
            Field::Pass => self.pass = text.into(),
            Field::Again => self.again = text.into(),
            Field::Find | Field::Unlock => {}
        }
    }
}

pub struct Running {
    pub id: u64,
    pub stop: Arc<AtomicBool>,
    pub prog: Progress,
    /// When it began to copy, for the time left.
    copying: Option<Instant>,
}

impl Running {
    /// Seconds still needed, once there is enough to tell.
    pub fn left(&self) -> Option<u64> {
        status::seconds_left(self.prog.bytes_done, self.prog.bytes_total, self.copying?.elapsed().as_secs_f64())
    }
}

pub struct Restoring {
    pub stop: Arc<AtomicBool>,
    pub prog: Progress,
}

/// What an open list chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKind {
    Lang,
    Plans,
    History,
}

/// The open list, under the control `at`. `hot`: the line of the arrow keys.
#[derive(Clone, Copy, Debug)]
pub struct Menu {
    pub kind: MenuKind,
    pub at: Rect,
    pub hot: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Browse {
    Idle,
    Loading,
    /// The destination is not reachable.
    Missing,
    Ready,
}

/// Scrollable zones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Plans,
    Form,
    Snaps,
    Rows,
    Settings,
    Errors,
}
const ZONES: usize = 6;

pub struct App {
    pub win: Window,
    pub gfx: Rc<Gfx>,
    pub theme: Theme,
    pub set: Settings,
    pub store: Store,
    pub view: View,
    pub hits: Hits<Id>,
    pub hover: Option<Id>,
    pressed: Option<Id>,
    // the editor
    pub draft: Option<Draft>,
    /// The plan being saved, while its destination is read on another thread: the number of that save, and the plan
    /// as it is kept if the app is closed before the answer.
    saving: Option<(u64, Plan)>,
    /// The password that plan is to be encrypted with.
    saving_pass: Option<Zeroizing<String>>,
    /// The keys of encrypted backups known now (by their id); what is typed to open others.
    pub keys: HashMap<String, Key>,
    pub typed: Zeroizing<String>,
    pub unlocking: bool,
    /// The recovery text shown.
    pub recovery: Option<locked::Recovery>,
    saves: u64,
    pub field: Option<Field>,
    edit_pending: bool,
    pub confirm_delete: bool,
    /// The question before a plan may remove its oldest versions (its place in the list).
    pub confirm_room: Option<usize>,
    // backups
    pub running: Option<Running>,
    pub queue: Vec<u64>,
    /// The runs a schedule started (the others were asked for).
    scheduled: Vec<u64>,
    born: Instant,
    /// Is each plan's destination reachable (last check)?
    pub present: HashMap<u64, bool>,
    /// What each destination holds and its free space (last check).
    pub info: HashMap<u64, Info>,
    checking: bool,
    /// Asked to read while a look was under way: once more after it.
    look_again: bool,
    /// The window is in use: what the destinations hold is read again at each look, otherwise only at the runs (a disk
    /// or a NAS nobody looks at may rest).
    pub active: bool,
    /// The plan whose left out files are shown.
    pub errors_of: Option<u64>,
    /// What the last restore could not put back (path, reason), shown until it is closed.
    pub not_back: Vec<(String, String)>,
    // restore
    pub rplan: usize,
    /// The backups opened that are no plan's (another PC's, a deleted plan's): name and folder. They leave with the
    /// window.
    pub others: Vec<(String, PathBuf)>,
    /// The one shown, instead of the plan `rplan`.
    pub other: Option<usize>,
    pub browse: Browse,
    pub snaps: Vec<Snapshot>,
    pub snap: usize,
    pub path: Vec<String>,
    pub rows: Vec<Entry>,
    /// The folder `rows` was read from: while another one is on its way, its rows cannot be chosen.
    pub rows_of: PathBuf,
    /// The last request for the backups of a plan: an answer to an older one is dropped.
    asked: u64,
    /// Each folder of a backup and its place on this PC: only the plan's own folders (`engine::origins`), with the
    /// backup they were read from.
    pub origins: (PathBuf, Vec<(String, PathBuf)>),
    pub sel: Option<usize>,
    /// The restore in progress: how far it is, and its stop.
    pub restoring: Option<Restoring>,
    /// The search, or what a backup changed, in the place of the folder.
    pub list: Option<List>,
    pub query: String,
    /// The different contents of the selected file: (snapshot, size, date), newest first.
    pub history: Vec<(usize, u64, u64)>,
    /// The name to select once the folder is read.
    want: Option<String>,
    /// The backup to show once they are read.
    want_snap: Option<PathBuf>,
    /// The file of this PC to look for in them (`show_versions`).
    want_path: Option<PathBuf>,
    // the rest
    pub scroll: [f32; ZONES],
    scroll_max: [f32; ZONES],
    areas: [Rect; ZONES],
    /// While a scrolled list is drawn: its visible rectangle (what is outside is not clickable).
    clip: Option<Rect>,
    pub toast: Option<(String, Instant)>,
    pub autostart: bool,
    /// Read by the window hook: closing the window hides it instead.
    pub keep: Rc<Cell<bool>>,
    pub quitting: bool,
    /// What happened, for the tests.
    pub log: Vec<String>,
    /// Command-line requests waiting for a plan's run to end: (plan id, answer id).
    pub cli_waits: Vec<(u64, String)>,
    tip: String,
    pub menu: Option<Menu>,
    /// The scroll bar being dragged, and where it was taken.
    drag_bar: Option<(Zone, f32)>,
}

pub fn with_app(h: &mut dyn Handler) -> Option<&mut App> {
    h.as_any().downcast_mut::<App>()
}

/// The theme: the setting, otherwise Plume Suite's (Appearance), Plume Web's or Windows'; the accent is the one
/// chosen in Plume Suite, else the emerald of Plume Backup's icon.
pub fn theme(set: &Settings) -> Theme {
    plume_ui::look::theme(&set.theme, Some(Color::hex(ACCENT)))
}

fn new_id() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1)
}

/// The next value of a stepper's list (`up`: towards the end).
pub fn step(list: &[u32], cur: u32, up: bool) -> u32 {
    let i = list.iter().position(|&v| v == cur).unwrap_or(0);
    let j = if up { (i + 1).min(list.len() - 1) } else { i.saturating_sub(1) };
    list[j]
}

impl App {
    pub fn new(win: Window, gfx: Rc<Gfx>, keep: Rc<Cell<bool>>) -> App {
        let set = Settings::load();
        i18n::set(&set.lang);
        let mut app = App {
            win,
            gfx,
            theme: theme(&set),
            store: Store::load(),
            set,
            view: View::Plans,
            hits: Hits::default(),
            hover: None,
            pressed: None,
            draft: None,
            saving: None,
            saving_pass: None,
            keys: HashMap::new(),
            typed: Zeroizing::default(),
            unlocking: false,
            recovery: None,
            saves: 0,
            field: None,
            edit_pending: false,
            confirm_delete: false,
            confirm_room: None,
            running: None,
            queue: Vec::new(),
            scheduled: Vec::new(),
            born: Instant::now(),
            present: HashMap::new(),
            info: HashMap::new(),
            checking: false,
            look_again: false,
            active: false,
            errors_of: None,
            not_back: Vec::new(),
            rplan: 0,
            others: Vec::new(),
            other: None,
            browse: Browse::Idle,
            snaps: Vec::new(),
            snap: 0,
            path: Vec::new(),
            rows: Vec::new(),
            rows_of: PathBuf::new(),
            asked: 0,
            origins: (PathBuf::new(), Vec::new()),
            sel: None,
            restoring: None,
            list: None,
            query: String::new(),
            history: Vec::new(),
            want: None,
            want_snap: None,
            want_path: None,
            scroll: [0.0; ZONES],
            scroll_max: [0.0; ZONES],
            areas: [Rect::default(); ZONES],
            clip: None,
            toast: None,
            autostart: sys::autostart(),
            keep,
            quitting: false,
            log: Vec::new(),
            cli_waits: Vec::new(),
            tip: String::new(),
            menu: None,
            drag_bar: None,
        };
        app.update_keep();
        app
    }

    /// Starts the clock of the schedules (once the window exists).
    pub fn start(&mut self) {
        self.win.timer(SCHED, Some(30_000));
        if self.store.held {
            self.toast = Some((crate::cli::held_text(), Instant::now()));
            self.win.timer(TICK, Some(500));
        }
        self.check_schedules(true);
    }

    /// plans.json could not be read when the app started (`Store::held`): once it can be, the plans come back.
    fn take_back(&mut self) {
        let made = !self.store.plans.is_empty();
        if self.store.held && self.store.take_back(&Store::file()) {
            if made {
                self.store.save();
            }
            self.confirm_room = None;
            self.note(format!("plans read: {}", self.store.plans.len()));
            if self.view == View::Restore {
                self.load_snaps();
            }
        }
    }

    pub fn note(&mut self, what: String) {
        if self.log.len() > 300 {
            self.log.remove(0);
        }
        self.log.push(what);
    }

    fn say(&mut self, text: String, cx: &mut Cx) {
        self.toast = Some((text, Instant::now()));
        cx.timer(TICK, Some(500));
        cx.repaint();
    }

    pub fn update_keep(&mut self) {
        self.keep.set(!self.quitting && self.set.background);
    }

    /// Runs `work` on another thread, then `done` here with its result.
    fn bg<T: Send + 'static>(&self, work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(&mut App, T, &mut Cx) + Send + 'static) {
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let r = work();
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    done(app, r, cx);
                    cx.repaint();
                }
            });
        });
    }

    // ───────────────────────── texts ─────────────────────────

    pub fn fail_text(f: &Fail) -> String {
        match f {
            Fail::Stopped => tr("Stopped. The next backup carries on from there.").into(),
            Fail::NoSources => tr("Add at least one folder to back up.").into(),
            Fail::NoDest => tr("Choose where to save the backup.").into(),
            Fail::DestMissing => tr("The destination is not available: plug in the drive or check the network share.").into(),
            Fail::SourceMissing(p) => fill(tr("A folder to back up is missing: {}. Nothing was changed."), &[&p.display().to_string()]),
            Fail::Overlap => tr("The backup can't be inside a folder it backs up.").into(),
            Fail::DestFull => tr("The destination is full.").into(),
            Fail::Link(p) => fill(
                tr("The backup folder holds a link that Plume Backup did not make: {}. Nothing was changed. Remove the link, then try again."),
                &[&p.display().to_string()],
            ),
            Fail::OtherPc => fill(tr("Error: {}"), &["other_pc"]),
            Fail::Locked => tr("This Windows account cannot read the key of this encrypted backup. Open Restore and type the password.").into(),
            Fail::Io(e) => fill(tr("Error: {}"), &[e]),
        }
    }

    pub fn tray_text(&self) -> String {
        if let Some(r) = &self.running {
            let name = self.store.plan(r.id).map(|p| p.name.clone()).unwrap_or_default();
            return fill(tr("Plume Backup: backing up {}… {} %"), &[&name, &percent(&r.prog).to_string()]);
        }
        let last = self.store.states.values().map(|s| s.last_ok).max().unwrap_or(0);
        if last == 0 { "Plume Backup".into() } else { fill(tr("Plume Backup: last backup {}"), &[&i18n::when(last, engine::now())]) }
    }

    fn update_tip(&mut self) {
        let tip = self.tray_text();
        if tip != self.tip {
            sys::tray_tip(self.win.hwnd, &tip);
            self.tip = tip;
        }
    }

    // ───────────────────────── schedules and runs ─────────────────────────

    pub fn busy(&self, id: u64) -> bool {
        self.running.as_ref().is_some_and(|r| r.id == id) || self.queue.contains(&id)
    }

    /// Looks at which destinations are there (on another thread: a network share can take a while), then starts
    /// what is due. `read`: also reads what they hold, for the window.
    pub fn check_schedules(&mut self, read: bool) {
        if self.checking {
            self.look_again |= read;
            return;
        }
        let now = engine::now();
        let plans: Vec<(Plan, bool)> = self
            .store
            .plans
            .iter()
            .filter_map(|p| match look(p, &self.store.state(p.id), self.present.get(&p.id).copied(), read, now) {
                Look::Read => Some((p.clone(), true)),
                Look::There => Some((p.clone(), false)),
                Look::No => None,
            })
            .collect();
        if plans.is_empty() {
            return;
        }
        self.checking = true;
        self.bg(
            move || {
                let look = |p: &Plan, read: bool| {
                    let dest = sys::resolve(&p.dest, p.dest_serial)?;
                    if !read {
                        return Some(None);
                    }
                    let root = p.root(&dest);
                    let mut recent = engine::snapshots(&root);
                    recent.truncate(RECENT + 1);
                    Some(Some(Info { held: engine::held(&root), space: sys::space(&dest), recent }))
                };
                plans.iter().map(|(p, read)| (p.id, look(p, *read))).collect::<Vec<_>>()
            },
            |app, res, cx| {
                app.checking = false;
                let here = res.iter().map(|(id, i)| (*id, i.is_some())).collect();
                // (a drive that is away: what it held at the last look still stands)
                app.info.extend(res.into_iter().filter_map(|(id, i)| Some((id, i??))));
                app.on_presence(here, engine::now(), cx);
                if std::mem::take(&mut app.look_again) {
                    app.check_schedules(true);
                }
            },
        );
    }

    /// How plan `i` is doing.
    pub fn plan_state(&self, i: usize, now: u64) -> State {
        let Some(p) = self.store.plans.get(i) else { return State::Never };
        let running = self.running.as_ref().is_some_and(|r| r.id == p.id);
        State::of(p, &self.store.state(p.id), self.present.get(&p.id).copied(), running, self.queue.contains(&p.id), now)
    }

    /// Is a plan due, given whether its destination is there and was there at the last check?
    pub fn due(&self, plan: &Plan, here: bool, was: Option<bool>, now: u64) -> bool {
        is_due(plan, &self.store.state(plan.id), self.busy(plan.id), here, was, now)
    }

    pub fn on_presence(&mut self, res: Vec<(u64, bool)>, now: u64, cx: &mut Cx) {
        for (id, here) in res {
            let was = self.present.insert(id, here);
            let Some(plan) = self.store.plan(id).cloned() else { continue };
            if self.due(&plan, here, was, now) {
                self.note(format!("due {}", plan.name));
                self.scheduled.push(id);
                self.enqueue(id, cx);
            } else if !here && self.born.elapsed() >= settled() {
                self.tell_away(&plan, now);
            }
        }
        cx.repaint();
    }

    /// A plan that waits for its destination says it after a week without a backup: near the clock, nobody would know.
    fn tell_away(&mut self, plan: &Plan, now: u64) {
        let Some(days) = status::days_to_tell(plan, &self.store.state(plan.id), now) else { return };
        if !self.set.notify_fail || self.busy(plan.id) {
            return;
        }
        self.store.states.entry(plan.id).or_default().told = now;
        self.store.save();
        let text = fill(tr("{}: {}"), &[&plan.name, &Self::fail_text(&Fail::DestMissing)]);
        self.balloon(&fill(tr("No backup for {} days"), &[&days.to_string()]), &text, true);
    }

    pub fn enqueue(&mut self, id: u64, cx: &mut Cx) {
        if !self.busy(id) {
            self.queue.push(id);
        }
        self.start_next(cx);
    }

    fn start_next(&mut self, cx: &mut Cx) {
        if self.running.is_some() {
            return;
        }
        while !self.queue.is_empty() {
            let id = self.queue.remove(0);
            let Some(mut plan) = self.store.plan(id).cloned() else { continue };
            let others: Vec<String> = self.store.plans.iter().filter(|p| p.id != id).map(|p| p.folder.clone()).collect();
            let runs = self.store.state(id).runs();
            let stop = Arc::new(AtomicBool::new(false));
            self.running = Some(Running { id, stop: stop.clone(), prog: Progress::default(), copying: None });
            crate::today::running(&self.store, Some(&plan.name));
            self.note(format!("start {}", plan.name));
            let sender = self.win.sender();
            std::thread::spawn(move || {
                let _awake = plume_ui::awake::pc("Plume Backup");
                let now = engine::now();
                let result = if plan.sources.is_empty() {
                    Err(Fail::NoSources)
                } else if plan.dest.as_os_str().is_empty() {
                    Err(Fail::NoDest)
                } else {
                    match sys::resolve(&plan.dest, plan.dest_serial) {
                        None => Err(Fail::DestMissing),
                        Some(dest) => {
                            let mut last = Instant::now() - Duration::from_secs(1);
                            let mut end_shown = None;
                            let s2 = sender;
                            // its folder there is another PC's or a deleted plan's: it takes one of its own, kept in
                            // its plan at once
                            if let Some(folder) = engine::own_folder(&plan, &dest, &engine::machine(), &others, &runs) {
                                plan.folder = folder.clone();
                                s2.send(move |h, _| {
                                    if let Some(app) = with_app(h) {
                                        app.set_folder(id, folder);
                                    }
                                });
                            }
                            engine::run(&plan, &dest, &sys::stamp(now), now, &stop, &mut |p| {
                                if forward(p, last.elapsed(), &mut end_shown) {
                                    last = Instant::now();
                                    let p = p.clone();
                                    s2.send(move |h, cx| {
                                        if let Some(app) = with_app(h) {
                                            app.on_progress(id, p, cx);
                                        }
                                    });
                                }
                            })
                        }
                    }
                };
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h) {
                        app.on_done(id, now, result, cx);
                    }
                });
            });
            cx.timer(TICK, Some(500));
            self.update_tip();
            cx.repaint();
            return;
        }
    }

    /// A run gave its plan a folder of its own at the destination (see `engine::own_folder`).
    fn set_folder(&mut self, id: u64, folder: String) {
        if let Some(p) = self.store.plans.iter_mut().find(|p| p.id == id) {
            let line = format!("own folder {} {folder}", p.name);
            p.folder = folder;
            self.store.save();
            self.note(line);
        }
    }

    fn on_progress(&mut self, id: u64, p: Progress, cx: &mut Cx) {
        if let Some(r) = &mut self.running
            && r.id == id
        {
            if p.phase == Phase::Copying && r.copying.is_none() {
                r.copying = Some(Instant::now());
            }
            r.prog = p;
            crate::today::progress(&self.store, percent(&r.prog));
            cx.repaint();
        }
    }

    /// `start`: when the run began.
    pub fn on_done(&mut self, id: u64, start: u64, result: Result<Report, Fail>, cx: &mut Cx) {
        if self.running.as_ref().is_some_and(|r| r.id == id) {
            self.running = None;
            crate::today::running(&self.store, None);
        }
        // (deleted meanwhile: nothing is kept of it, nor said)
        let plan = self.store.plan(id).cloned();
        let name = plan.as_ref().map(|p| p.name.clone()).unwrap_or_default();
        let before = self.store.state(id);
        let was = before.last.as_ref().map_or(0, |l| l.report.cloud);
        let by_schedule = self.scheduled.iter().position(|s| *s == id).map(|i| self.scheduled.swap_remove(i)).is_some();
        let mut again = false;
        if plan.is_some() {
            let st = self.store.states.entry(id).or_default();
            st.record(start, engine::now(), &result);
            let last = st.last.as_ref().filter(|l| if l.ok { !l.report.errors.is_empty() } else { result != Err(Fail::Stopped) });
            if let Some(last) = last {
                again = by_schedule && !status::to_tell(&before, last);
                if !again {
                    st.told = start;
                }
            }
        }
        match &result {
            Ok(r) => {
                self.note(format!(
                    "done {name} copied={} linked={} unchanged={} removed={} errors={}",
                    r.copied,
                    r.linked,
                    r.unchanged,
                    r.removed,
                    r.errors.len()
                ));
            }
            Err(f) => self.note(format!("failed {name} {}", fail_code(f))),
        }
        self.store.save();
        // a command line waiting for this plan (`--run-plan`) gets its answer
        let waits: Vec<String> = self.cli_waits.iter().filter(|w| w.0 == id).map(|w| w.1.clone()).collect();
        self.cli_waits.retain(|w| w.0 != id);
        let quiet = !waits.is_empty() && result.is_ok();
        for nonce in waits {
            let answer = match &result {
                Ok(r) => crate::cli::Answer { ok: true, message: crate::cli::report_text(r) },
                Err(f) => crate::cli::Answer { ok: false, message: crate::cli::fail_text(f) },
            };
            crate::cli::write_answer(&nonce, &answer);
        }
        // another app asked for it: a success needs no balloon (a failure still shows one)
        if let Some(plan) = plan.filter(|_| !quiet && !again) {
            // (asked in the window at each look, but said once: a plan of every hour would repeat it all day)
            let ask = plan.cloud.is_none() && was == 0;
            self.notify(&name, &result, ask);
        }
        // the restore view shows the new backup
        if self.view == View::Restore && self.shown_plan().is_some_and(|p| p.id == id) {
            self.load_snaps();
        }
        self.start_next(cx);
        // the space left, what the destination holds now
        self.check_schedules(true);
        self.update_tip();
        cx.repaint();
    }

    /// A request of `plume-backup.exe --ensure-plan` / `--run-plan` handed to this window, which owns plans.json.
    pub fn cli_request(&mut self, req: crate::cli::Cli, nonce: String, cx: &mut Cx) {
        use crate::cli::{Answer, Cli};
        self.take_back();
        if self.store.held {
            // (its plan may be among those that cannot be read: a second one would be made)
            return crate::cli::write_answer(&nonce, &Answer { ok: false, message: crate::cli::held_text() });
        }
        match req {
            Cli::Ensure(e) => match crate::cli::ensure_known(&mut self.store, &e) {
                Ok(None) => {
                    // a new plan: its destination is read on another thread (a share can take a while)
                    let taken = crate::cli::folders(&self.store);
                    self.bg(
                        move || (crate::cli::new_plan(&e, new_id(), &taken), e),
                        move |app, (plan, e), cx| {
                            // (the same request twice: the plan is there now)
                            let done = match crate::cli::ensure_known(&mut app.store, &e) {
                                Ok(None) => plan.map(|p| {
                                    app.store.plans.push(p);
                                    true
                                }),
                                known => known.map(|k| k.is_some_and(|k| k.1)),
                            };
                            app.ensured(&e.name, done, &nonce, cx);
                        },
                    );
                }
                known => self.ensured(&e.name, known.map(|k| k.is_some_and(|k| k.1)), &nonce, cx),
            },
            Cli::Run(name) => match crate::cli::runnable(&self.store, &name) {
                Ok(plan) => {
                    self.note(format!("cli run {}", plan.name));
                    self.cli_waits.push((plan.id, nonce));
                    // already running: it runs once more afterwards, so the answer covers files written just now
                    if !self.queue.contains(&plan.id) {
                        self.queue.push(plan.id);
                    }
                    self.start_next(cx);
                }
                Err(m) => crate::cli::write_answer(&nonce, &Answer { ok: false, message: m }),
            },
        }
    }

    /// The answer to `--ensure-plan`: whether the plan changed, or why it could not be made.
    fn ensured(&mut self, name: &str, done: Result<bool, String>, nonce: &str, cx: &mut Cx) {
        let done = done.and_then(|changed| if changed && !self.store.save() { Err(crate::cli::held_text()) } else { Ok(changed) });
        if let Ok(changed) = done {
            self.note(format!("cli ensure {name} changed={changed}"));
        }
        let answer = match done {
            Ok(changed) => crate::cli::Answer { ok: true, message: crate::cli::ensure_text(changed) },
            Err(message) => crate::cli::Answer { ok: false, message },
        };
        crate::cli::write_answer(nonce, &answer);
        cx.repaint();
    }

    /// `ask`: files left in the cloud are told (the person has not chosen yet).
    fn notify(&mut self, name: &str, result: &Result<Report, Fail>, ask: bool) {
        let (title, text, error) = match result {
            Ok(r) if r.errors.is_empty() && r.cloud > 0 && ask => {
                if !self.set.notify_fail {
                    return;
                }
                (tr("Backup done"), fill(tr("{}: {}"), &[name, &status::cloud_text(r.cloud)]), false)
            }
            Ok(r) if r.errors.is_empty() => {
                if !self.set.notify_ok {
                    return;
                }
                let mut text = fill(tr("{}: {} copied, {} in all."), &[name, &i18n::count(r.copied), &i18n::files(r.files)]);
                if r.room > 0 {
                    text = format!("{text} {}", room_text(r.room));
                }
                (tr("Backup done"), text, false)
            }
            Ok(r) => {
                if !self.set.notify_fail {
                    return;
                }
                (tr("Backup done, with problems"), fill(tr("{}: {} files could not be backed up."), &[name, &i18n::count(r.errors.len() as u64)]), true)
            }
            Err(Fail::Stopped) => return,
            Err(f) => {
                if !self.set.notify_fail {
                    return;
                }
                (tr("Backup failed"), fill(tr("{}: {}"), &[name, &Self::fail_text(f)]), true)
            }
        };
        self.balloon(title, &text, error);
    }

    fn balloon(&mut self, title: &str, text: &str, error: bool) {
        self.note(format!("notify {title}: {text}"));
        if !sys::testing() {
            sys::balloon(self.win.hwnd, title, text, error);
        }
    }

    // ───────────────────────── the editor ─────────────────────────

    fn edit_plan(&mut self, index: Option<usize>) {
        let plan = match index.and_then(|i| self.store.plans.get(i)) {
            Some(p) => p.clone(),
            None => Plan { id: new_id(), name: fill(tr("Backup {}"), &[&(self.store.plans.len() + 1).to_string()]), ..Default::default() },
        };
        let excludes = plan.excludes.join(", ");
        self.draft = Some(Draft { index, plan, excludes, encrypt: false, pass: Zeroizing::default(), again: Zeroizing::default() });
        self.confirm_delete = false;
        self.scroll[Zone::Form as usize] = 0.0;
        self.view = View::Edit;
    }

    pub fn field_text(&self, f: Field) -> String {
        if f == Field::Find {
            return self.query.clone();
        }
        if f == Field::Unlock {
            return self.typed.to_string();
        }
        let Some(d) = &self.draft else { return String::new() };
        match f {
            Field::Name => d.plan.name.clone(),
            Field::Dest => d.plan.dest.display().to_string(),
            Field::Excludes => d.excludes.clone(),
            Field::Pass => d.pass.to_string(),
            Field::Again => d.again.to_string(),
            Field::Find | Field::Unlock => String::new(),
        }
    }

    fn set_field(&mut self, f: Field, text: String) {
        if f == Field::Find {
            return self.search(text);
        }
        if f == Field::Unlock {
            self.typed = text.into();
            return;
        }
        if let Some(d) = &mut self.draft {
            d.set(f, text);
        }
    }

    /// Is the plan of the editor being saved?
    fn saving_draft(&self) -> bool {
        matches!((&self.saving, &self.draft), (Some((_, p)), Some(d)) if p.id == d.plan.id)
    }

    fn cancel_draft(&mut self, cx: &mut Cx) {
        if self.saving_draft() {
            self.saving = None;
            self.saving_pass = None;
        }
        self.goto(View::Plans, cx);
    }

    /// Closes the open field (its text is already in the draft).
    fn close_field(&mut self, cx: &mut Cx) {
        if self.field.take().is_some() {
            cx.after(|w| w.edit_hide());
        }
        cx.repaint();
    }

    pub fn add_source(&mut self, p: PathBuf) {
        if let Some(d) = &mut self.draft
            && !d.plan.sources.iter().any(|s| s == &p)
        {
            d.plan.sources.push(p);
        }
    }

    pub fn set_dest(&mut self, p: PathBuf) {
        if let Some(d) = &mut self.draft {
            d.set_dest(p);
        }
    }

    fn save_draft(&mut self, cx: &mut Cx) {
        self.close_field(cx);
        if self.saving.is_some() {
            return;
        }
        let Some(d) = &self.draft else { return };
        let mut plan = d.plan.clone();
        plan.excludes = engine::parse_patterns(&d.excludes);
        plan.name = plan.name.trim().to_string();
        if plan.name.is_empty() {
            plan.name = tr("Backup").into();
        }
        if plan.sources.is_empty() {
            return self.say(tr("Add at least one folder to back up.").into(), cx);
        }
        if plan.dest.as_os_str().is_empty() {
            return self.say(tr("Choose where to save the backup.").into(), cx);
        }
        let pass = (d.encrypt && d.index.is_none()).then(|| d.pass.clone());
        if pass.is_some()
            && let Some(trouble) = d.password_trouble()
        {
            return self.say(trouble, cx);
        }
        // the checks that don't need the drive to be there
        if let Err(f @ Fail::Overlap) = engine::check_paths(&plan, &plan.dest) {
            return self.say(Self::fail_text(&f), cx);
        }
        if !plan.folder.is_empty() && plan.dest_serial.is_some() && pass.is_none() {
            return self.store_plan(plan, cx);
        }
        // what only the destination can tell, asked on another thread: a share that is off takes Windows many seconds
        let taken: Vec<String> = self.store.plans.iter().filter(|p| p.id != plan.id).map(|p| p.folder.clone()).collect();
        let kept = self.store.plan(plan.id).filter(|p| p.dest == plan.dest).and_then(|p| p.dest_serial);
        let mut known = plan.clone();
        if known.folder.is_empty() {
            // (what is there is looked at before the first run: `own_folder`)
            known.folder = engine::numbered(&engine::safe_name(&plan.name), |f| taken.iter().any(|t| t.eq_ignore_ascii_case(f)));
        }
        known.dest_serial = known.dest_serial.or(kept);
        self.saves += 1;
        let save = self.saves;
        self.saving = Some((save, known));
        self.saving_pass = pass.clone();
        self.bg(
            move || {
                #[cfg(feature = "test-hook")]
                crate::test_hook::slow_drive();
                if let Some(p) = &pass {
                    locked::encrypt(&mut plan, p)?;
                }
                if plan.folder.is_empty() {
                    // two plans saving to the same place get their own folders
                    // and a folder another PC or a deleted plan used there is left to it
                    let base = engine::safe_name(&plan.name);
                    plan.folder = engine::free_folder(&plan.dest, &base, plan.lock.as_ref(), &plan.sources, &engine::machine(), |f| {
                        taken.iter().any(|t| t.eq_ignore_ascii_case(f))
                    });
                }
                if plan.dest_serial.is_none() {
                    // (the same place, the drive away: it is still the one that is looked for)
                    plan.dest_serial = sys::serial_of(&plan.dest).or(kept);
                }
                Ok(plan)
            },
            move |app, plan: Result<Plan, Fail>, cx| {
                // (cancelled meanwhile, perhaps saved again since: this one is not wanted any more)
                if app.saving.as_ref().is_some_and(|s| s.0 == save) {
                    app.saving = None;
                    let new_key = app.saving_pass.take().is_some();
                    match plan {
                        Ok(plan) => {
                            let id = plan.id;
                            app.store_plan(plan, cx);
                            // (the plan is kept: its backups need this text the day the password is forgotten)
                            if new_key {
                                app.show_recovery(id, cx);
                            }
                        }
                        // the key could not be made or kept: the editor stays open, nothing is backed up in clear
                        Err(f) => app.say(Self::fail_text(&f), cx),
                    }
                }
            },
        );
    }

    /// The end of `save_draft`: the plan takes its place in the list and in plans.json.
    fn store_plan(&mut self, plan: Plan, cx: &mut Cx) {
        let (id, name) = (plan.id, plan.name.clone());
        let before = self.store.clone();
        if !self.keep_plan(plan) {
            // nothing was kept: the editor stays open, to try again
            self.store = before;
            return self.say(crate::cli::held_text(), cx);
        }
        self.note(format!("saved {name}"));
        // (another page may have been opened meanwhile)
        if self.draft.as_ref().is_some_and(|d| d.plan.id == id) {
            self.draft = None;
            self.view = View::Plans;
        }
        self.say(fill(tr("Plan “{}” saved"), &[&name]), cx);
        self.check_schedules(true);
    }

    /// Puts a plan in the list and in plans.json. False: it could not be written.
    fn keep_plan(&mut self, mut plan: Plan) -> bool {
        match self.store.plans.iter_mut().find(|p| p.id == plan.id) {
            Some(p) => {
                // (a run may have given it a folder of its own since the editor was opened)
                if !p.folder.is_empty() {
                    plan.folder = std::mem::take(&mut p.folder);
                }
                self.store.states.entry(plan.id).or_default().edited(p, &plan);
                *p = plan;
            }
            None => self.store.plans.push(plan),
        }
        self.store.save()
    }

    fn delete_plan(&mut self, cx: &mut Cx) {
        let Some(id) = self.draft.as_ref().map(|d| d.plan.id) else { return };
        let Some(i) = self.store.plans.iter().position(|p| p.id == id) else { return };
        self.saving.take_if(|(_, p)| p.id == id);
        let plan = self.store.plans.remove(i);
        self.store.states.remove(&plan.id);
        self.info.remove(&plan.id);
        self.queue.retain(|&q| q != plan.id);
        if let Some(r) = &self.running
            && r.id == plan.id
        {
            r.stop.store(true, Ordering::Relaxed);
        }
        self.store.save();
        self.note(format!("deleted {}", plan.name));
        self.draft = None;
        self.confirm_delete = false;
        self.view = View::Plans;
        self.rplan = 0;
        self.say(fill(tr("Plan “{}” deleted. Its backups are still on the destination."), &[&plan.name]), cx);
    }

    // ───────────────────────── restore ─────────────────────────

    /// The plan whose backups the restore page shows (None: backups that are no plan's, or none at all).
    pub fn shown_plan(&self) -> Option<&Plan> {
        if self.other.is_some() { None } else { self.store.plans.get(self.rplan) }
    }

    /// The folders of this PC those backups may go back to by themselves: the plan's own (`engine::origins`).
    fn shown_sources(&self) -> Vec<PathBuf> {
        self.shown_plan().map(|p| p.sources.clone()).unwrap_or_default()
    }

    /// Opens the backups found at a place the person chose, a plan's or not.
    fn open_others(&mut self, at: PathBuf) {
        let plans = self.store.plans.clone();
        self.bg(
            move || {
                let found = engine::plan_folders(&at);
                // (those of a plan of this PC are shown as its own)
                let own = found.iter().find_map(|(_, root)| {
                    plans.iter().position(|p| sys::resolve(&p.dest, p.dest_serial).is_some_and(|dest| engine::same_folder(&p.root(&dest), root)))
                });
                let of_plan = |root: &PathBuf| plans.iter().any(|p| engine::same_folder(&p.root(&p.dest), root));
                (found.into_iter().filter(|(_, root)| !of_plan(root)).collect::<Vec<_>>(), own)
            },
            |app, (found, own), cx| {
                app.note(format!("others {}", found.len()));
                let first = found.first().map(|f| f.1.clone());
                for f in found {
                    if !app.others.iter().any(|o| o.1 == f.1) {
                        app.others.push(f);
                    }
                }
                let id = match first {
                    Some(root) => app.others.iter().position(|o| o.1 == root).map(Id::ROther),
                    None => own.map(Id::RPlan),
                };
                match id {
                    Some(id) if app.view == View::Restore => app.act(id, cx),
                    Some(_) => {}
                    None => app.say(tr("There are no backups made by Plume Backup there.").into(), cx),
                }
            },
        );
    }

    /// The restore page shows other backups: a plan's, or one of `others`.
    fn show_backups(&mut self, plan: usize, other: Option<usize>) {
        self.menu = None;
        if (plan, other) == (self.rplan, self.other) {
            return;
        }
        self.typed = Zeroizing::default();
        self.list = None;
        self.query.clear();
        self.history.clear();
        (self.rplan, self.other) = (plan, other);
        self.snaps.clear();
        self.rows.clear();
        self.path.clear();
        self.load_snaps();
    }

    pub fn load_snaps(&mut self) {
        let plan = self.shown_plan().cloned();
        let other = self.other.and_then(|i| self.others.get(i)).map(|o| o.1.clone());
        if plan.is_none() && other.is_none() {
            self.browse = Browse::Idle;
            return;
        }
        self.browse = Browse::Loading;
        self.asked += 1;
        let asked = self.asked;
        let keep = self.want_snap.take().or_else(|| self.snaps.get(self.snap).map(|s| s.path.clone()));
        let wanted = self.want_path.take();
        let asked_for = wanted.is_some();
        let own = self.shown_plan().cloned();
        self.bg(
            move || {
                let root = match (&plan, other) {
                    (_, Some(root)) => root.is_dir().then_some(root)?,
                    (Some(plan), None) => plan.root(&sys::resolve(&plan.dest, plan.dest_serial)?),
                    _ => return None,
                };
                let snaps = engine::snapshots(&root);
                let found = wanted.zip(plan).and_then(|(p, plan)| engine::locate(&snaps, &plan.sources, &p));
                Some((snaps, found, own.and_then(|p| p.key().ok()?)))
            },
            move |app, res, cx| match res {
                // (another plan was chosen since, or the same one asked again: that answer is the one shown)
                _ if app.asked != asked => {}
                None => {
                    app.browse = Browse::Missing;
                    app.snaps.clear();
                    app.rows.clear();
                    app.list = None;
                    app.history.clear();
                }
                Some((snaps, found, key)) => {
                    app.browse = Browse::Ready;
                    app.keys.extend(key.map(|k| (k.id.clone(), k)));
                    if asked_for {
                        app.snaps = snaps;
                        app.show_found(found, cx);
                        return;
                    }
                    let same = keep.as_ref().and_then(|k| snaps.iter().position(|s| &s.path == k));
                    app.snaps = snaps;
                    match same {
                        Some(i) => app.snap = i,
                        None => {
                            app.snap = 0;
                            app.path.clear();
                        }
                    }
                    // (a list open stays: its files are where they were; so does the row chosen in the same backup)
                    match (&app.list, same) {
                        (Some(_), _) => {}
                        (None, Some(_)) => app.read_dir(true),
                        (None, None) => app.list_dir(),
                    }
                }
            },
        );
    }

    /// Opens the backups on a file or a folder of this PC ("Previous versions" of Plume FEx).
    pub fn show_versions(&mut self, path: PathBuf, cx: &mut Cx) {
        let Some(i) = engine::plan_of(&self.store.plans, &path) else {
            return self.say(tr("No plan backs up this folder.").into(), cx);
        };
        self.note(format!("versions {}", path.display()));
        (self.rplan, self.other) = (i, None);
        self.snaps.clear();
        self.rows.clear();
        self.path.clear();
        self.want_path = Some(path);
        self.goto(View::Restore, cx);
    }

    fn show_found(&mut self, found: Option<(usize, PathBuf)>, cx: &mut Cx) {
        self.path.clear();
        self.snap = 0;
        match found {
            None => self.say(tr("The backups do not hold it yet.").into(), cx),
            Some((snap, rel)) => {
                self.snap = snap;
                let dir = self.snaps[snap].path.join(&rel).is_dir();
                self.path = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
                if !dir {
                    self.want = self.path.pop();
                }
            }
        }
        self.list_dir();
    }

    pub fn dir_now(&self) -> Option<PathBuf> {
        let s = self.snaps.get(self.snap)?;
        Some(self.path.iter().fold(s.path.clone(), |p, n| p.join(n)))
    }

    pub fn list_dir(&mut self) {
        self.read_dir(false);
    }

    /// Reads the folder shown. `again`: the same one, a backup has just ended: the row chosen stays chosen, by its name.
    fn read_dir(&mut self, again: bool) {
        let again = again && self.dir_now().is_some_and(|d| d == self.rows_of);
        if !again {
            self.sel = None;
            self.history.clear();
            self.scroll[Zone::Rows as usize] = 0.0;
        }
        let Some(dir) = self.dir_now() else {
            self.rows.clear();
            self.rows_of = PathBuf::new();
            self.origins = (PathBuf::new(), Vec::new());
            return;
        };
        let snap = self.snaps.get(self.snap).map(|s| s.path.clone()).unwrap_or_default();
        let sources = self.shown_sources();
        let locked = self.snaps.get(self.snap).is_some_and(|s| s.lock.is_some());
        self.bg(
            move || (engine::list(&dir, locked), (snap.clone(), engine::origins(&snap, &sources)), dir),
            move |app, (rows, origins, dir), _| {
                // (another folder or another plan was opened since: its own answer is on its way)
                if app.list.is_some() || app.dir_now().as_ref() != Some(&dir) {
                    return;
                }
                let chosen = app.sel.filter(|_| again).and_then(|i| app.rows.get(i)).map(|e| e.name.clone());
                app.rows = rows;
                app.rows_of = dir;
                app.origins = origins;
                app.sel = None;
                if let Some(i) = app.want.take().or(chosen).and_then(|w| app.rows.iter().position(|e| e.name == w)) {
                    app.select_row(i);
                }
            },
        );
    }

    /// What the restore buttons act on: the selected row, otherwise the folder shown (not the top of a backup).
    pub fn restore_rel(&self) -> Option<PathBuf> {
        if let Some(l) = &self.list {
            return l.items.get(self.sel?).map(|f| f.rel.clone());
        }
        let mut rel: PathBuf = self.path.iter().collect();
        if self.dir_now()? != self.rows_of {
            // (its rows are not the ones on the screen yet)
            return None;
        }
        match self.sel.and_then(|i| self.rows.get(i)) {
            Some(e) => rel.push(&e.name),
            None if !self.path.is_empty() => {}
            None => return None,
        }
        Some(rel)
    }

    /// Where "Restore to its place" puts what the buttons act on: shown before anything is restored. None when that
    /// folder is not one of the plan's on this PC (then only "Restore to…" can put it back).
    pub fn restore_place(&self) -> Option<PathBuf> {
        engine::place(&self.origins_now(), &self.restore_rel()?)
    }

    /// The places of the backup shown (none while they are being read for another one).
    fn origins_now(&self) -> Vec<(String, PathBuf)> {
        match self.from() {
            Some(s) if s.path == self.origins.0 => self.origins.1.clone(),
            _ => Vec::new(),
        }
    }

    /// What is chosen now, and the backup it is in: taken before a dialog opens, so that nothing that happens
    /// meanwhile (a backup that ends) changes what is restored.
    fn chosen(&self) -> Option<(PathBuf, Snapshot)> {
        Some((self.restore_rel()?, self.from()?.clone()))
    }

    fn do_restore(&mut self, chosen: Option<(PathBuf, Snapshot)>, to: Target, cx: &mut Cx) {
        let Some((rel, snap)) = chosen else {
            return self.say(tr("Choose a file or a folder first.").into(), cx);
        };
        if self.restoring.is_some() {
            return;
        }
        let Some(dest) = engine::restore_target(&rel, &to) else {
            return self.say(tr("This is not one of the plan's folders on this PC. Use “Restore to…” to choose where it goes.").into(), cx);
        };
        let stop = Arc::new(AtomicBool::new(false));
        self.restoring = Some(Restoring { stop: stop.clone(), prog: Progress::default() });
        self.note(format!("restore {} -> {}", rel.display(), dest.display()));
        let label = sys::stamp(snap.time);
        let key = self.key_shown();
        let sender = self.win.sender();
        self.bg(
            move || {
                let _awake = plume_ui::awake::pc("Plume Backup");
                let mut last = Instant::now() - Duration::from_secs(1);
                engine::restore(&snap.path, &rel, &to, &label, key.as_ref(), &stop, &mut |p| {
                    if last.elapsed() < Duration::from_millis(120) {
                        return;
                    }
                    last = Instant::now();
                    let p = p.clone();
                    sender.send(move |h, cx| {
                        if let Some(r) = with_app(h).and_then(|a| a.restoring.as_mut()) {
                            r.prog = p;
                            cx.repaint();
                        }
                    });
                })
            },
            |app, res, cx| {
                app.restoring = None;
                let text = match res {
                    Ok(r) => {
                        app.note(format!("restored files={} same={} kept={} errors={}", r.files, r.same, r.kept, r.errors.len()));
                        let to = r.to.display().to_string();
                        let mut t = if r.stopped {
                            fill(tr("Stopped. Already restored: {}"), &[&i18n::files(r.files)])
                        } else if r.files == 0 && r.same > 0 && r.errors.is_empty() {
                            tr("Already there and identical: nothing to restore.").to_string()
                        } else if r.files == 1 && r.same == 0 {
                            fill(tr("Restored: {}"), &[&to])
                        } else {
                            fill(tr("Restored {} to {}"), &[&i18n::files(r.files), &to])
                        };
                        if r.kept == 1 {
                            t.push_str(". ");
                            t.push_str(tr("The different file that was there is kept, with “before restore” in its name."));
                        } else if r.kept > 1 {
                            t.push_str(". ");
                            t.push_str(&fill(tr("{} different files that were there are kept, with “before restore” in their name."), &[&i18n::count(r.kept)]));
                        }
                        if !r.errors.is_empty() {
                            t.push_str(". ");
                            t.push_str(&fill(tr("{} could not be restored."), &[&i18n::count(r.errors.len() as u64)]));
                        }
                        // (which ones: this message goes in five seconds, perhaps with nobody in front of the PC)
                        app.not_back = r.errors;
                        t
                    }
                    Err(f) => {
                        app.note(format!("restore failed {}", fail_code(&f)));
                        Self::fail_text(&f)
                    }
                };
                app.say(text, cx);
            },
        );
    }

    // ───────────────────────── actions ─────────────────────────

    pub fn goto(&mut self, v: View, cx: &mut Cx) {
        self.close_field(cx);
        if v != View::Edit {
            self.draft = None;
            self.confirm_delete = false;
        }
        self.view = v;
        self.typed = Zeroizing::default();
        self.menu = None;
        self.list = None;
        self.query.clear();
        if v == View::Settings {
            // (Plume Suite and Windows can switch it too)
            self.autostart = sys::autostart();
        }
        if v == View::Restore {
            if self.rplan >= self.store.plans.len() {
                self.rplan = 0;
            }
            self.load_snaps();
        }
        cx.repaint();
    }

    fn draft_mut(&mut self) -> Option<&mut Plan> {
        self.draft.as_mut().map(|d| &mut d.plan)
    }

    fn pick_folder(&self, title: &'static str, then: impl FnOnce(&mut App, PathBuf) + 'static, cx: &mut Cx) {
        cx.after(move |w| {
            if let Some(p) = dialogs::pick_folder(w.hwnd, title) {
                w.with(|h, cx| {
                    if let Some(app) = with_app(h) {
                        then(app, p);
                        cx.repaint();
                    }
                });
            }
        });
    }

    pub fn act(&mut self, id: Id, cx: &mut Cx) {
        // the plan of this page is being saved: a change made now would not be in it
        if self.saving_draft() && !matches!(id, Id::Min | Id::Max | Id::Close | Id::Nav(_) | Id::Cancel) {
            return;
        }
        match id {
            Id::Min => cx.after(|w| w.minimize()),
            Id::Max => cx.after(|w| w.toggle_maximize()),
            Id::Close => cx.after(|w| w.close()),
            Id::Nav(v) => self.goto(v, cx),
            Id::NewPlan => {
                self.close_field(cx);
                self.edit_plan(None);
            }
            Id::Run(i) => {
                if let Some(p) = self.store.plans.get(i) {
                    let id = p.id;
                    self.enqueue(id, cx);
                }
            }
            Id::Stop(i) => {
                if let Some(p) = self.store.plans.get(i) {
                    let id = p.id;
                    self.queue.retain(|&q| q != id);
                    self.scheduled.retain(|&q| q != id);
                    if let Some(r) = &self.running
                        && r.id == id
                    {
                        r.stop.store(true, Ordering::Relaxed);
                        self.note("stop".into());
                    }
                }
            }
            Id::Retry(i) => return self.act(Id::Run(i), cx),
            Id::Room(i) => self.confirm_room = Some(i),
            Id::RoomNo => self.confirm_room = None,
            Id::RoomYes => {
                let Some(i) = self.confirm_room.take() else { return };
                if let Some(p) = self.store.plans.get_mut(i) {
                    p.make_room = true;
                    self.store.save();
                    return self.act(Id::Run(i), cx);
                }
            }
            Id::Errors(i) => self.errors_of = self.store.plans.get(i).map(|p| p.id),
            Id::ErrorsClose => {
                self.errors_of = None;
                self.not_back.clear();
            }
            Id::CloudYes(i) | Id::CloudNo(i) => {
                let yes = matches!(id, Id::CloudYes(_));
                let Some(p) = self.store.plans.get_mut(i) else { return };
                p.cloud = Some(yes);
                self.store.save();
                if yes {
                    return self.act(Id::Run(i), cx);
                }
            }
            Id::Recent(k) => {
                let path = self.store.plans.first().and_then(|p| self.info.get(&p.id)?.recent.get(k)).map(|s| s.path.clone());
                self.want_snap = path;
                return self.act(Id::Open(0), cx);
            }
            Id::Edit(i) | Id::Fix(i) => {
                self.close_field(cx);
                self.edit_plan(Some(i));
            }
            Id::Open(i) => {
                (self.rplan, self.other) = (i, None);
                self.snaps.clear();
                self.path.clear();
                self.goto(View::Restore, cx);
            }
            Id::Field(f) => {
                if self.field != Some(f) {
                    self.field = Some(f);
                    self.edit_pending = true;
                }
            }
            Id::AddSource => self.pick_folder(tr("Folder to back up"), |app, p| app.add_source(p), cx),
            Id::RemoveSource(k) => {
                if let Some(p) = self.draft_mut()
                    && k < p.sources.len()
                {
                    p.sources.remove(k);
                }
            }
            Id::ChooseDest => self.pick_folder(tr("Where to save the backup"), |app, p| app.set_dest(p), cx),
            Id::Sched(s) => {
                if let Some(p) = self.draft_mut() {
                    p.schedule = s;
                }
            }
            Id::HourDown | Id::HourUp => {
                if let Some(p) = self.draft_mut() {
                    p.hour = if id == Id::HourUp { (p.hour + 1) % 24 } else { (p.hour + 23) % 24 };
                }
            }
            Id::SetMode(md) => {
                if let Some(p) = self.draft_mut() {
                    p.mode = md;
                }
            }
            Id::KeepDown | Id::KeepUp => {
                if let Some(p) = self.draft_mut() {
                    p.keep_versions = step(&KEEP, p.keep_versions, id == Id::KeepUp);
                }
            }
            Id::DaysDown | Id::DaysUp => {
                if let Some(p) = self.draft_mut() {
                    p.keep_days = step(&DAYS, p.keep_days, id == Id::DaysUp);
                }
            }
            Id::DeletedDown | Id::DeletedUp => {
                if let Some(p) = self.draft_mut() {
                    p.deleted_days = step(&DELETED_DAYS, p.deleted_days, id == Id::DeletedUp);
                }
            }
            Id::SkipTemp => {
                if let Some(p) = self.draft_mut() {
                    p.skip_temp = !p.skip_temp;
                }
            }
            Id::Verify => {
                if let Some(p) = self.draft_mut() {
                    p.verify = !p.verify;
                }
            }
            Id::Cloud => {
                if let Some(p) = self.draft_mut() {
                    p.cloud = Some(p.cloud != Some(true));
                }
            }
            Id::MakeRoom => {
                if let Some(p) = self.draft_mut() {
                    p.make_room = !p.make_room;
                }
            }
            Id::Encrypt => {
                self.close_field(cx);
                if let Some(d) = &mut self.draft {
                    d.encrypt = !d.encrypt;
                }
            }
            Id::Recovery => {
                self.close_field(cx);
                if let Some(id) = self.draft.as_ref().map(|d| d.plan.id) {
                    self.show_recovery(id, cx);
                }
            }
            Id::RecoverySave => self.pick_recovery_file(cx),
            Id::RecoveryClose => self.recovery = None,
            Id::Unlock => self.unlock(cx),
            Id::Paused => {
                if let Some(p) = self.draft_mut() {
                    p.paused = !p.paused;
                }
            }
            Id::Save => self.save_draft(cx),
            Id::Cancel => self.cancel_draft(cx),
            Id::Delete => {
                self.close_field(cx);
                self.confirm_delete = true;
            }
            Id::DeleteYes => self.delete_plan(cx),
            Id::DeleteNo => self.confirm_delete = false,
            Id::RPlan(i) => self.show_backups(i, None),
            Id::ROther(k) => self.show_backups(self.rplan, Some(k)),
            Id::ROpen => self.pick_folder(tr("Folder or drive that holds the backups"), |app, p| app.open_others(p), cx),
            Id::Snap(i) => {
                if i != self.snap || self.list.is_some() {
                    self.list = None;
                    self.query.clear();
                    self.snap = i;
                    self.path.clear();
                    self.list_dir();
                }
            }
            Id::Row(i) => self.select_row(i),
            Id::RPlans => self.open_menu(MenuKind::Plans, id),
            Id::FindClear => {
                self.close_field(cx);
                self.close_list();
            }
            Id::Changes => self.toggle_changes(),
            Id::HistOpen => self.open_menu(MenuKind::History, id),
            Id::Hist(k) => {
                self.menu = None;
                self.take_version(k);
            }
            Id::Bar(_) | Id::Inert | Id::Toast => {}
            Id::Crumb(k) => {
                self.path.truncate(k);
                self.list_dir();
            }
            Id::Up => {
                if self.path.pop().is_some() {
                    self.list_dir();
                }
            }
            Id::RestoreHere => self.do_restore(self.chosen(), Target::Original(self.origins_now()), cx),
            Id::RestoreStop => {
                if let Some(r) = &self.restoring {
                    r.stop.store(true, Ordering::Relaxed);
                }
            }
            Id::RestoreTo => {
                let chosen = self.chosen();
                if chosen.is_none() {
                    return self.say(tr("Choose a file or a folder first.").into(), cx);
                }
                self.pick_folder(
                    tr("Restore to this folder"),
                    |app, p| {
                        // the dialog is closed: a fresh context for the restore
                        let w = app.win;
                        w.sender().send(move |h, cx| {
                            if let Some(app) = with_app(h) {
                                app.do_restore(chosen, Target::Folder(p), cx);
                            }
                        });
                    },
                    cx,
                );
            }
            Id::Autostart => {
                let on = !self.autostart;
                if sys::set_autostart(on) {
                    self.autostart = on;
                }
            }
            Id::Background => {
                self.set.background = !self.set.background;
                self.set.save();
                self.update_keep();
            }
            Id::NotifyOk => {
                self.set.notify_ok = !self.set.notify_ok;
                self.set.save();
            }
            Id::NotifyFail => {
                self.set.notify_fail = !self.set.notify_fail;
                self.set.save();
            }
            Id::LangOpen => self.open_menu(MenuKind::Lang, id),
            Id::LangShut => self.menu = None,
            Id::Lang(k) => {
                self.menu = None;
                let choices = lang_choices();
                self.set.lang = choices[(k as usize).min(choices.len() - 1)].0.into();
                i18n::set(&self.set.lang);
                self.set.save();
                self.tip.clear();
                self.update_tip();
            }
            Id::Theme(k) => {
                self.set.theme = ["system", "dark", "light"][k.min(2) as usize].into();
                self.set.save();
                self.apply_theme();
            }
        }
        cx.repaint();
    }

    fn apply_theme(&mut self) {
        self.theme = theme(&self.set);
        self.win.set_dark(self.theme.dark);
    }

    /// The window goes away for good: a backup in progress stops (it carries on next time), the icon goes.
    pub fn shutdown(&mut self) {
        // "Save" was pressed and its destination has not answered yet: the plan is kept all the same
        if let Some((_, mut plan)) = self.saving.take() {
            // (to be encrypted: with its key, or not at all)
            let ready = self.saving_pass.take().is_none_or(|p| locked::encrypt(&mut plan, &p).is_ok());
            if ready {
                self.keep_plan(plan);
            }
        }
        if let Some(r) = &self.running {
            r.stop.store(true, Ordering::Relaxed);
        }
        if let Some(r) = &self.restoring {
            r.stop.store(true, Ordering::Relaxed);
        }
        sys::tray_remove(self.win.hwnd);
    }

    /// The plan, or the other backups, at place `k` of the restore page's choice (the plans first).
    pub fn shown_id(&self, k: usize) -> Id {
        k.checked_sub(self.store.plans.len()).map_or(Id::RPlan(k), Id::ROther)
    }

    /// Opens a list under the control `id`.
    fn open_menu(&mut self, kind: MenuKind, id: Id) {
        let at = self.hits.rect_of(|h| *h == id).unwrap_or_default();
        self.menu = Some(Menu { kind, at, hot: None });
    }

    /// The keys of the open list: arrows, Home, End, Enter, Esc.
    fn menu_key(&mut self, vk: u16, cx: &mut Cx) {
        let Some(m) = self.menu else { return };
        let (n, cur) = match m.kind {
            MenuKind::Lang => (lang_choices().len(), lang_index(&self.set.lang)),
            MenuKind::Plans => (self.store.plans.len() + self.others.len(), self.other.map_or(self.rplan, |k| self.store.plans.len() + k)),
            MenuKind::History => (self.history.len(), 0),
        };
        let Some(last) = n.checked_sub(1) else { return };
        let hot = match vk {
            0x26 => m.hot.map_or(cur, |h| h.saturating_sub(1)),
            0x28 => m.hot.map_or(cur, |h| (h + 1).min(last)),
            0x24 => 0,
            0x23 => last,
            0x0D | 0x20 => {
                let k = m.hot.unwrap_or(cur);
                let id = match m.kind {
                    MenuKind::Lang => Id::Lang(k as u8),
                    MenuKind::Plans => self.shown_id(k),
                    MenuKind::History => Id::Hist(k),
                };
                return self.act(id, cx);
            }
            0x1B => {
                self.menu = None;
                return cx.repaint();
            }
            _ => return,
        };
        self.menu = Some(Menu { hot: Some(hot.min(last)), ..m });
        self.hover = None;
        cx.repaint();
    }

    /// The keys of the restore page's list of files. True: understood.
    fn rows_key(&mut self, vk: u16) -> bool {
        let n = self.row_count();
        match vk {
            0x26 | 0x28 | 0x24 | 0x23 if n > 0 => {
                let cur = self.sel;
                self.select_row(match vk {
                    0x26 => cur.map_or(0, |i| i.saturating_sub(1)),
                    0x28 => cur.map_or(0, |i| (i + 1).min(n - 1)),
                    0x24 => 0,
                    _ => n - 1,
                });
            }
            0x0D => {
                let Some(i) = self.sel else { return false };
                self.open_row(i);
            }
            // back: out of the list, then up one folder
            0x08 | 0x1B if self.list.is_some() => self.close_list(),
            0x08 if self.path.pop().is_some() => self.list_dir(),
            _ => return false,
        }
        true
    }

    /// The scroll bar of zone `z` follows the pointer.
    fn drag_to(&mut self, z: Zone, y: f32) {
        let k = z as usize;
        let (area, max) = (self.areas[k], self.scroll_max[k]);
        let h = (area.h * area.h / (area.h + max)).max(36.0);
        self.scroll[k] = ((y - area.y - h / 2.0) / (area.h - h).max(1.0)).clamp(0.0, 1.0) * max;
    }

    pub fn errors_open(&self) -> bool {
        self.errors_of.is_some() || !self.not_back.is_empty()
    }

    fn zone_at(&self, p: Pt) -> Option<Zone> {
        if self.confirm_delete || self.confirm_room.is_some() || self.recovery.is_some() {
            return None;
        }
        if self.errors_open() {
            return Some(Zone::Errors);
        }
        [Zone::Plans, Zone::Form, Zone::Snaps, Zone::Rows, Zone::Settings].into_iter().find(|z| self.areas[*z as usize].contains(p))
    }
}

/// What a look at a plan's destination does. Reading what it holds, or only asking whether it is there, wakes a disk
/// at rest: not at each half minute for a window nobody looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// Is it there, and what does it hold?
    Read,
    /// Is it there?
    There,
    No,
}

pub fn look(plan: &Plan, st: &PlanState, was: Option<bool>, read: bool, now: u64) -> Look {
    if read {
        return Look::Read;
    }
    // (plugged in: only a look can tell; away at the last look: is it back?)
    let wanted = plan.schedule == Schedule::Plug && !plan.paused || was == Some(false) || is_due(plan, st, false, true, was, now);
    if wanted { Look::There } else { Look::No }
}

/// "2 oldest versions removed", after a run that made room.
pub fn room_text(n: u64) -> String {
    fill(tr("The destination was full. Oldest versions removed: {}."), &[&i18n::count(n)])
}

/// The rules of the schedules. `here`: the destination is reachable now; `was`: it was at the previous check.
pub fn is_due(plan: &Plan, st: &PlanState, busy: bool, here: bool, was: Option<bool>, now: u64) -> bool {
    if !here || plan.paused || busy {
        return false;
    }
    // its last backup does not cover what it is now: as if there was none
    let ok = if st.changed { 0 } else { past(st.last_ok, now) };
    let tried = past(st.last_try, now);
    // after a failed (or stopped) attempt, wait a little before trying again
    if tried > ok && now.saturating_sub(tried) < RETRY {
        return false;
    }
    match plan.schedule {
        Schedule::Manual => false,
        Schedule::Hourly => now.saturating_sub(ok) >= 3600,
        Schedule::Daily => ok < sys::day_from(now, plan.hour).0,
        // plugged in now, or there all along and not backed up for half a day; or the last try failed (the cable moved
        // during the backup): it was not seen away after the wait
        Schedule::Plug => {
            let failed = tried > ok && st.last.as_ref().is_some_and(|l| !l.ok && l.fail != fail_code(&Fail::Stopped));
            was == Some(false) || failed || now.saturating_sub(ok) >= 12 * 3600
        }
    }
}

/// Progress of a run, in percent (by bytes, by files when there are no bytes).
pub fn percent(p: &Progress) -> u32 {
    let (a, b) = if p.bytes_total > 0 { (p.bytes_done, p.bytes_total) } else { (p.done, p.total.max(1)) };
    ((a as f64 / b.max(1) as f64) * 100.0).round().clamp(0.0, 100.0) as u32
}

/// Whether a report of a run goes to the window: one per 120 ms, and the end of each step, once (after the last
/// copy the files removed from the sources are kept, one report each, all of them "at the end": those wait their
/// turn like the others instead of filling the window's queue).
fn forward(p: &Progress, since_last: Duration, end_shown: &mut Option<Phase>) -> bool {
    let end = p.done == p.total && *end_shown != Some(p.phase);
    if since_last < Duration::from_millis(120) && !end {
        return false;
    }
    if p.done == p.total {
        *end_shown = Some(p.phase);
    }
    true
}

impl Handler for App {
    fn paint(&mut self, c: &mut plume_ui::Canvas, cx: &mut plume_ui::PaintCx) {
        self.paint_all(c, cx);
        #[cfg(feature = "test-hook")]
        crate::test_hook::shoot(c);
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::MouseMove { p, .. } => {
                if let Some((z, _)) = self.drag_bar {
                    self.drag_to(z, p.y);
                    return cx.repaint();
                }
                let h = self.hits.at(p).copied();
                if h != self.hover {
                    self.hover = h;
                    cx.repaint();
                }
            }
            Event::MouseLeave => {
                self.hover = None;
                cx.repaint();
            }
            Event::MouseDown { p, button: Button::Left, clicks, .. } => {
                self.pressed = self.hits.at(p).copied();
                if let Some(Id::Bar(z)) = self.pressed {
                    self.drag_bar = Some((z, p.y));
                    self.drag_to(z, p.y);
                }
                if clicks == 2
                    && let Some(Id::Row(i)) = self.pressed
                {
                    self.open_row(i);
                }
                cx.repaint();
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                self.drag_bar = None;
                let up = self.hits.at(p).copied();
                if let (Some(a), Some(b)) = (self.pressed.take(), up)
                    && a == b
                {
                    // while the delete question is open, only its answer counts
                    let asking = self.confirm_delete || self.confirm_room.is_some();
                    if !asking || matches!(a, Id::DeleteYes | Id::DeleteNo | Id::RoomYes | Id::RoomNo | Id::Min | Id::Max | Id::Close) {
                        self.act(a, cx);
                    }
                }
                cx.repaint();
            }
            // an open list closes: its control would move away from it
            Event::Wheel { .. } if self.menu.is_some() => {
                self.menu = None;
                cx.repaint();
            }
            Event::Wheel { p, dy, .. } => {
                if let Some(z) = self.zone_at(p) {
                    let k = z as usize;
                    self.scroll[k] = (self.scroll[k] - dy * 60.0).clamp(0.0, self.scroll_max[k]);
                    if z == Zone::Form {
                        self.close_field(cx);
                    }
                    cx.repaint();
                }
            }
            Event::EditChanged(text) => {
                if let Some(f) = self.field {
                    self.set_field(f, text);
                    cx.repaint();
                }
            }
            // the search: Enter or the down arrow goes to its results, Esc clears it
            Event::EditKey { vk: 0x0D | 0x28, .. } if self.field == Some(Field::Find) => {
                self.close_field(cx);
                self.select_row(0);
            }
            Event::EditKey { vk: 0x1B, .. } if self.field == Some(Field::Find) => {
                self.close_field(cx);
                self.close_list();
            }
            // the password typed: Enter opens the backups
            Event::EditKey { vk: 0x0D, .. } if self.field == Some(Field::Unlock) => self.unlock(cx),
            // (Tab: the kit goes to the next control, the field closes as it loses the keyboard)
            Event::EditKey { vk: 0x0D | 0x1B, .. } => self.close_field(cx),
            // (another field is about to open in its place)
            Event::EditBlur if self.edit_pending => {}
            Event::EditBlur => self.close_field(cx),
            Event::Key { vk, .. } if self.menu.is_some() => {
                self.menu_key(vk, cx);
                cx.handled();
            }
            Event::Key { vk: 0x1B, .. } => {
                if self.recovery.take().is_some() {
                } else if self.confirm_delete {
                    self.confirm_delete = false;
                } else if self.confirm_room.take().is_some() || self.errors_of.take().is_some() || !std::mem::take(&mut self.not_back).is_empty() {
                } else if self.view == View::Restore {
                    self.rows_key(0x1B);
                } else if self.view == View::Edit {
                    self.cancel_draft(cx);
                }
                cx.repaint();
            }
            Event::Key { vk, mods, .. } if self.view == View::Restore && !mods.alt => {
                // Ctrl+F: the search
                if mods.ctrl && vk == b'F' as u16 {
                    self.act(Id::Field(Field::Find), cx);
                    cx.handled();
                } else if !mods.ctrl && self.rows_key(vk) {
                    cx.handled();
                    cx.repaint();
                }
            }
            Event::Timer(TICK) => {
                if self.toast.as_ref().is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(5)) {
                    self.toast = None;
                }
                if self.toast.is_none() && self.running.is_none() {
                    cx.timer(TICK, None);
                }
                self.update_tip();
                cx.repaint();
            }
            Event::Timer(SCHED) | Event::Devices => {
                self.take_back();
                self.check_schedules(self.active);
                if self.view == View::Restore && self.browse == Browse::Missing {
                    self.load_snaps();
                }
            }
            Event::Opened(text) if text == "quit" => {
                self.quitting = true;
                self.update_keep();
                cx.after(|w| w.close());
            }
            Event::Opened(text) if crate::cli::read_message(&text).is_some() => {
                if let Some((req, nonce)) = crate::cli::read_message(&text) {
                    self.cli_request(req, nonce, cx);
                }
            }
            Event::Opened(text) if text.starts_with("versions ") => {
                sys::show(self.win.hwnd, true);
                self.win.bring_to_front();
                self.show_versions(PathBuf::from(&text["versions ".len()..]), cx);
            }
            Event::Opened(text) if text == "run" => {
                let ids: Vec<u64> = self.store.plans.iter().filter(|p| !p.paused).map(|p| p.id).collect();
                for id in ids {
                    self.enqueue(id, cx);
                }
            }
            Event::Opened(_) => {
                sys::show(self.win.hwnd, true);
                self.win.bring_to_front();
                cx.repaint();
            }
            Event::SystemTheme => {
                if self.set.theme == "system" {
                    self.apply_theme();
                    cx.repaint();
                }
            }
            Event::Close => self.shutdown(),
            Event::Active(on) => {
                // back in front: what the destinations hold is read at once
                if on && !self.active {
                    self.autostart = sys::autostart();
                    self.check_schedules(true);
                }
                self.active = on;
                cx.repaint();
            }
            Event::Resized | Event::Scale => cx.repaint(),
            _ => {}
        }
    }

    fn area(&self, p: Pt) -> Area {
        match self.hits.at(p) {
            Some(Id::Max) => Area::MaxButton,
            Some(_) if p.y < parts::TITLE_H => Area::Control,
            _ if p.y < parts::TITLE_H => Area::Caption,
            _ => Area::Client,
        }
    }

    fn cursor(&self, p: Pt) -> Cursor {
        match self.hits.at(p) {
            Some(Id::Min | Id::Max | Id::Close | Id::Bar(_) | Id::Inert | Id::LangShut) | None => Cursor::Arrow,
            Some(_) => Cursor::Hand,
        }
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Last;

    /// The drive was formatted, or another one has its letter: choosing the same folder again takes the new one.
    #[test]
    fn a_destination_chosen_again_is_the_drive_there_now() {
        let plan = Plan { id: 1, dest: PathBuf::from(r"E:\Backups"), dest_serial: Some(7), ..Default::default() };
        let mut d = Draft { index: Some(0), plan, excludes: String::new(), encrypt: false, pass: Zeroizing::default(), again: Zeroizing::default() };
        d.set(Field::Name, "Photos".into());
        d.set(Field::Excludes, "*.iso".into());
        d.set(Field::Dest, r"E:\Backups ".into());
        assert_eq!((d.plan.dest_serial, d.plan.name.as_str(), d.excludes.as_str()), (Some(7), "Photos", "*.iso"));
        d.set_dest(PathBuf::from(r"E:\Backups"));
        assert_eq!(d.plan.dest_serial, None);
        d.plan.dest_serial = Some(7);
        d.set(Field::Dest, r"F:\Backups".into());
        assert_eq!((d.plan.dest_serial, d.plan.dest), (None, PathBuf::from(r"F:\Backups")));
    }

    #[test]
    fn the_window_gets_each_end_once_and_the_rest_at_its_pace() {
        let mut end = None;
        let at = |phase, done, total| Progress { phase, done, total, ..Default::default() };
        let soon = Duration::from_millis(10);
        // the start, then copies: one every 120 ms, the last one always
        assert!(forward(&at(Phase::Scanning, 0, 0), soon, &mut end));
        assert!(!forward(&at(Phase::Copying, 1, 3), soon, &mut end));
        assert!(forward(&at(Phase::Copying, 2, 3), Duration::from_millis(130), &mut end));
        assert!(forward(&at(Phase::Copying, 3, 3), soon, &mut end));
        // the files removed from the sources, kept one by one after the last copy: at the same pace
        for _ in 0..1000 {
            assert!(!forward(&at(Phase::Copying, 3, 3), soon, &mut end));
        }
        assert!(forward(&at(Phase::Copying, 3, 3), Duration::from_millis(130), &mut end));
        // then the tidying up, shown at once
        assert!(forward(&at(Phase::Cleaning, 3, 3), soon, &mut end));
    }

    #[test]
    fn every_language_is_offered() {
        let choices = lang_choices();
        assert_eq!(choices.len(), plume_ui::lang::ALL.len() + 1);
        assert_eq!((choices[0].0, lang_index("system")), ("system", 0));
        for (i, (_, code, name)) in plume_ui::lang::ALL.iter().enumerate() {
            assert_eq!(choices[i + 1], (*code, *name));
            // a settings file with that code keeps it, and the list finds it
            let set: Settings = serde_json::from_str(&format!(r#"{{"lang":"{code}"}}"#)).unwrap();
            assert_eq!((set.lang.as_str(), lang_index(&set.lang)), (*code, i + 1));
        }
        // an older file ("en", "fr", "system") still works; an unknown code is System
        assert_eq!((lang_index("en"), lang_index("fr")), (1, 2));
        for unknown in ["", "auto", "xx", "klingon"] {
            assert_eq!(lang_index(unknown), 0, "{unknown}");
        }
    }

    #[test]
    fn steppers() {
        assert_eq!(step(&KEEP, 30, true), 50);
        assert_eq!(step(&KEEP, 3, false), 3);
        assert_eq!(step(&KEEP, 100, true), 0);
        assert_eq!(step(&KEEP, 0, true), 0);
        assert_eq!(step(&DAYS, 0, true), 7);
        // a value not in the list starts from the beginning
        assert_eq!(step(&KEEP, 42, true), 5);
    }

    /// A disk at rest is not woken for a window nobody looks at when nothing is due.
    #[test]
    fn a_drive_with_nothing_to_do_is_left_alone() {
        let now = sys::clock_at(engine::now(), 0, 15);
        let mut plan = Plan { schedule: Schedule::Daily, hour: 12, ..Default::default() };
        let st = PlanState { last_ok: now - 3600, last_try: now - 3600, ..Default::default() };
        let of = |plan: &Plan, st: &PlanState, was, read| look(plan, st, was, read, now);
        assert_eq!(of(&plan, &st, Some(true), false), Look::No);
        assert_eq!(of(&plan, &st, Some(true), true), Look::Read, "the window shows it");
        assert_eq!(of(&plan, &st, Some(false), false), Look::There, "away: is it back?");
        assert_eq!(of(&plan, &PlanState::default(), Some(true), false), Look::There, "due");
        plan.schedule = Schedule::Plug;
        assert_eq!(of(&plan, &st, Some(true), false), Look::There);
        plan.paused = true;
        assert_eq!(of(&plan, &st, Some(true), false), Look::No);
    }

    #[test]
    fn schedules() {
        let now = sys::clock_at(engine::now(), 0, 15); // 15:00 today
        let mut plan = Plan { schedule: Schedule::Hourly, ..Default::default() };
        let mut st = PlanState::default();
        assert!(is_due(&plan, &st, false, true, None, now), "never backed up");
        assert!(!is_due(&plan, &st, false, false, None, now), "destination missing");
        assert!(!is_due(&plan, &st, true, true, None, now), "already running");
        st.last_ok = now - 1800;
        st.last_try = now - 1800;
        assert!(!is_due(&plan, &st, false, true, None, now));
        st.last_ok = now - 3700;
        st.last_try = now - 3700;
        assert!(is_due(&plan, &st, false, true, None, now));
        // a failure five minutes ago: wait
        st.last_try = now - 300;
        assert!(!is_due(&plan, &st, false, true, None, now));
        st.last_try = now - 20 * 60;
        assert!(is_due(&plan, &st, false, true, None, now));
        // daily from 12:00: done at 11:00 today, due now; done at 12:30, not due
        plan.schedule = Schedule::Daily;
        plan.hour = 12;
        st.last_ok = now - 4 * 3600;
        st.last_try = st.last_ok;
        assert!(is_due(&plan, &st, false, true, None, now));
        st.last_ok = now - 2 * 3600 - 1800;
        st.last_try = st.last_ok;
        assert!(!is_due(&plan, &st, false, true, None, now));
        // from 18:00: yesterday's run at 19:00 still counts at 15:00
        plan.hour = 18;
        st.last_ok = now - 20 * 3600;
        st.last_try = st.last_ok;
        assert!(!is_due(&plan, &st, false, true, None, now));
        // plugged in: when the drive appears, not while it stays
        plan.schedule = Schedule::Plug;
        st.last_ok = now - 3600;
        st.last_try = st.last_ok;
        assert!(is_due(&plan, &st, false, true, Some(false), now));
        assert!(!is_due(&plan, &st, false, true, Some(true), now));
        plan.schedule = Schedule::Manual;
        assert!(!is_due(&plan, &st, false, true, Some(false), now));
        plan.schedule = Schedule::Hourly;
        plan.paused = true;
        st.last_ok = 0;
        assert!(!is_due(&plan, &st, false, true, None, now));
    }

    /// A backup made while the PC's date was ahead: the schedules do not wait for that date.
    #[test]
    fn a_date_in_the_future_stops_no_schedule() {
        let now = sys::clock_at(engine::now(), 0, 15);
        let ahead = now + 90 * 86_400;
        let st = PlanState { last_ok: ahead, last_try: ahead, last: Some(Last { time: ahead, ok: true, ..Default::default() }), ..Default::default() };
        let mut failed = st.clone();
        failed.last_try = ahead + 60;
        for schedule in [Schedule::Hourly, Schedule::Daily, Schedule::Plug] {
            let plan = Plan { schedule, sources: vec![PathBuf::from("x")], ..Default::default() };
            assert!(is_due(&plan, &st, false, true, Some(true), now), "{schedule:?}");
            assert!(is_due(&plan, &failed, false, true, Some(true), now), "{schedule:?}");
            assert_ne!(State::of(&plan, &st, Some(true), false, false, now), State::Fresh, "{schedule:?}");
            assert_eq!(crate::today::next_run(&plan, &st, now as i64), None, "in a moment, not in three months");
        }
        // a clock put right by a minute changes nothing
        let st = PlanState { last_ok: now + 60, last_try: now + 60, ..Default::default() };
        for schedule in [Schedule::Hourly, Schedule::Daily, Schedule::Plug] {
            assert!(!is_due(&Plan { schedule, ..Default::default() }, &st, false, true, Some(true), now), "{schedule:?}");
        }
    }

    /// "When the drive is plugged in", the cable moved during the backup: it starts again after the wait.
    #[test]
    fn a_plugged_in_backup_cut_short_is_tried_again() {
        let now = 1_800_000_000;
        let plan = Plan { schedule: Schedule::Plug, ..Default::default() };
        let of = |ago: u64, fail: &str| PlanState {
            last_ok: now - 3600,
            last_try: now - ago,
            last: Some(Last { time: now - ago, ok: false, fail: fail.into(), ..Default::default() }),
            ..Default::default()
        };
        assert!(!is_due(&plan, &of(300, "io:gone"), false, true, Some(false), now), "five minutes ago: it waits");
        assert!(is_due(&plan, &of(960, "io:gone"), false, true, Some(true), now));
        assert!(is_due(&plan, &of(960, "dest_missing"), false, true, Some(true), now));
        assert!(!is_due(&plan, &of(960, "stopped"), false, true, Some(true), now), "the person stopped it");
    }

    #[test]
    fn percents() {
        let p = Progress { bytes_done: 50, bytes_total: 200, ..Default::default() };
        assert_eq!(percent(&p), 25);
        let p = Progress { done: 3, total: 4, ..Default::default() };
        assert_eq!(percent(&p), 75);
        assert_eq!(percent(&Progress::default()), 0);
    }
}
