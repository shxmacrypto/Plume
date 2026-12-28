//! The window of Plume Calendar: its state, what clicks, drags and keys do. Drawing is in `paint` (the frame, the
//! sidebar, the overlays), `views` (month, week, day, agenda), `editor` (the event card), `search` and `settings_view`.

mod editor;
mod paint;
mod search;
mod settings_view;
mod views;

pub use editor::Editor;
pub use paint::{CLOCK, LOGO, png};

use crate::{
    date::{DAY, Date, Wall},
    i18n::{self, fill, tr},
    ics,
    model::{Event, Occ, Store, Undo, hash, new_uid, provider_for},
    popup, quickadd,
    reminders::{self, Due},
    settings::Settings,
    sys,
    tz::{self, Zone},
};
use plume_ui::{
    Area, Button, Canvas, Color, Cursor, Cx, EditStyle, Event as UiEvent, Gfx, Handler, Hits, Mods, PaintCx, Pt, Rect, Theme, Window, dialogs,
    icons::{self, Icon},
    parts::TITLE_H,
    pt,
};
use std::{any::Any, cell::Cell, collections::HashMap, rc::Rc, time::Instant};

/// Timers: the clock (reminders, the now line, subscriptions), the toast.
pub const TICK: usize = 1;
pub const TOAST: usize = 2;
/// How long subscriptions are kept before downloading again.
pub const REFRESH_EVERY: i64 = 3600;

/// Is a subscription last downloaded at `refreshed` to be downloaded again? A time still to come was written while the
/// PC's clock was ahead (a minute off is only the clock being put right).
fn refresh_is_due(refreshed: i64, now: i64) -> bool {
    refreshed > now + 60 || now - refreshed >= REFRESH_EVERY
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Day,
    Week,
    Month,
    Agenda,
}

impl View {
    pub fn key(self) -> &'static str {
        match self {
            View::Day => "day",
            View::Week => "week",
            View::Month => "month",
            View::Agenda => "agenda",
        }
    }
    pub fn from_key(k: &str) -> View {
        match k {
            "day" => View::Day,
            "week" => View::Week,
            "agenda" => View::Agenda,
            _ => View::Month,
        }
    }
}

/// Text fields (the window has one native edit field at a time).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Quick,
    Title,
    Location,
    Notes,
    StartDate,
    StartTime,
    EndDate,
    EndTime,
    Interval,
    Count,
    Until,
    Dialog,
    Search,
}

/// Everything that can be clicked.
#[derive(Clone, Debug, PartialEq)]
pub enum Id {
    Min,
    Max,
    Close,
    Today,
    Prev,
    Next,
    Tab(View),
    Settings,
    /// Opens the search; a line of what it found.
    Search,
    SearchRow(usize),
    NewEvent,
    /// The same button in the empty agenda: two controls of one image never share a name (screen readers).
    NewEventHere,
    Field(Field),
    MiniPrev,
    MiniNext,
    /// A day of the mini month (day number).
    Mini(i64),
    CalToggle(usize),
    CalMore(usize),
    CalAdd,
    /// A day cell of the month grid (day number).
    Cell(i64),
    /// "N more" in a month cell; in the all-day row (shows them all, or not).
    More(i64),
    AllDayMore,
    /// A day's head in the week view (goes to the day).
    DayHead(i64),
    /// The all-day row of a day.
    AllDay(i64),
    /// The hour grid of a day.
    Grid(i64),
    /// An occurrence on screen (index in `occs`), its bottom edge (resize).
    Occ(usize),
    Resize(usize),
    AgendaRow(usize),
    PeekEdit,
    PeekCopy,
    PeekDelete,
    PeekClose,
    /// Editor buttons.
    EdAllDay,
    EdFreq(u8),
    EdDay(u32),
    EdMonthBy(bool),
    EdEnds(u8),
    EdCal,
    EdReminder,
    EdColor(Option<usize>),
    EdStep(Field, i32),
    EdSave,
    EdCancel,
    EdDelete,
    ScopeThis,
    ScopeNext,
    ScopeAll,
    ScopeCancel,
    DlgOk,
    DlgCancel,
    ConfirmOk,
    ConfirmCancel,
    MenuItem(usize),
    MenuColor(usize),
    /// The Language setting: opens the menu of languages.
    LangMenu,
    Undo,
    /// A reminder shown in the window, and in how many minutes it comes back.
    AlertSnooze(usize, u32),
    AlertDismiss(usize),
    AlertOpen(usize),
    /// A setting's choice: (key, value).
    Set(&'static str, &'static str),
    SetBack,
    OpenData,
    /// Behind a modal (clicking it closes light overlays).
    Scrim,
    /// The background of something that floats.
    Scroll,
    /// A scroll bar: 0 the hours, 1 the agenda, 2 the settings, 3 the calendars, 4 what the search found.
    Bar(u8),
    /// The event the quick-add box has understood: add it.
    QuickAdd,
    /// The next event, in the sidebar: shows its day.
    NextEvent,
}

/// An occurrence remembered across recomputations.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OccRef {
    /// The event: its calendar, its UID, the occurrence of a series it replaces; and where that is now (`App::settle`).
    pub cal_id: String,
    pub uid: String,
    pub changed: Option<i64>,
    pub cal: usize,
    pub ev: usize,
    pub rid: Option<i64>,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
}

impl OccRef {
    pub fn of(s: &Store, o: &Occ) -> OccRef {
        let e = s.event(o);
        OccRef {
            cal_id: s.cals[o.cal].id.clone(),
            uid: e.uid.clone(),
            changed: e.recurrence_id,
            cal: o.cal,
            ev: o.ev,
            rid: o.rid,
            start: o.start,
            end: o.end,
            all_day: o.all_day,
        }
    }

    /// Is this occurrence on screen that one?
    pub fn is(&self, o: &Occ) -> bool {
        (self.cal, self.ev, self.rid, self.start) == (o.cal, o.ev, o.rid, o.start)
    }

    /// Finds its event again after a change of the calendars. False: it is gone.
    fn follow(&mut self, s: &Store) -> bool {
        match s.find(&self.cal_id, &self.uid, self.changed, (self.cal, self.ev)) {
            Some((c, e)) => {
                (self.cal, self.ev) = (c, e);
                true
            }
            None => false,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Drag {
    None,
    /// Pressed on an occurrence; becomes a move when the pointer travels.
    Press {
        occ: usize,
        p0: Pt,
        at0: i64,
    },
    /// New timed event (instants, the second follows the pointer).
    Create {
        a: i64,
        b: i64,
    },
    /// New all-day event (day numbers).
    CreateDays {
        a: i64,
        b: i64,
    },
    Move {
        occ: usize,
        grab: i64,
        start: i64,
    },
    MoveDays {
        occ: usize,
        grab: i64,
        day: i64,
    },
    Resize {
        occ: usize,
        end: i64,
    },
}

/// Layout of the last image, for turning the pointer into a moment.
#[derive(Clone, Debug, Default)]
pub struct Geo {
    /// Week / day grid: the visible grid, the first column's x, a column's width, the days, the hour's height.
    pub grid: Rect,
    pub col_x: f32,
    pub col_w: f32,
    pub days: Vec<Date>,
    pub hour_h: f32,
    pub allday: Rect,
    /// Month: the cells' area, a cell's size, the first day shown.
    pub month: Rect,
    pub cell_w: f32,
    pub cell_h: f32,
    pub weeks: usize,
    pub month_first: Option<Date>,
    pub agenda: Rect,
}

pub struct Peek {
    pub occ: OccRef,
    pub at: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DlgKind {
    NewCalendar,
    Subscribe,
    Rename(usize),
}

pub struct Dialog {
    pub kind: DlgKind,
    pub text: String,
    pub error: Option<String>,
}

pub enum MenuAct {
    NewCalendar,
    Subscribe,
    Import,
    Rename(usize),
    Export(usize),
    Refresh(usize),
    Remove(usize),
    /// A language of the Language setting ("system" or a code of `plume_ui::lang::ALL`).
    Lang(&'static str),
    /// An event: change it, make another like it, delete it.
    EditOcc(OccRef),
    CopyOcc(OccRef),
    DeleteOcc(OccRef),
    /// In the event card: its calendar, one of its reminders (seconds before; None: no reminder at all).
    EdCal(usize),
    EdReminder(Option<i64>),
}

impl MenuAct {
    fn icon(&self) -> Option<&'static Icon> {
        Some(match self {
            MenuAct::NewCalendar => &paint::CALENDAR,
            MenuAct::Subscribe => &paint::LINK,
            MenuAct::Import => &icons::FILE,
            MenuAct::Rename(_) | MenuAct::EditOcc(_) => &icons::PENCIL,
            MenuAct::Export(_) => &icons::FOLDER,
            MenuAct::Refresh(_) => &icons::RELOAD,
            MenuAct::Remove(_) | MenuAct::DeleteOcc(_) => &icons::TRASH,
            MenuAct::CopyOcc(_) => &icons::COPY,
            MenuAct::Lang(_) | MenuAct::EdCal(_) | MenuAct::EdReminder(_) => return None,
        })
    }
    fn danger(&self) -> bool {
        matches!(self, MenuAct::Remove(_) | MenuAct::DeleteOcc(_))
    }
}

pub struct Menu {
    pub items: Vec<(String, MenuAct)>,
    pub at: Pt,
    /// The items ticked (the current choice of a setting, the reminders of an event).
    pub checked: Vec<usize>,
    /// The item under the mouse or the arrow keys.
    pub hi: Option<usize>,
}

/// The choices of the Language setting: System, then every language of Plume under its own name (code, label).
pub fn lang_choices() -> Vec<(&'static str, &'static str)> {
    std::iter::once(("system", tr("System"))).chain(plume_ui::lang::ALL.iter().map(|&(_, code, name)| (code, name))).collect()
}

/// Where a stored Language setting is in `lang_choices`; anything that is not a language of Plume is System (0).
pub fn lang_index(code: &str) -> usize {
    let l = plume_ui::lang::Lang::parse(code);
    plume_ui::lang::ALL.iter().position(|a| Some(a.0) == l).map_or(0, |i| i + 1)
}

/// What waits for "this event / this one and the following / all events".
pub enum ScopeAct {
    /// `keep_days`: the days it repeats on were not chosen anew.
    Save {
        ev: Box<Event>,
        cal: usize,
        keep_days: bool,
    },
    Move {
        start: i64,
        end: i64,
    },
    Delete,
}

/// The occurrences of a series that a change is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    This,
    Following,
    All,
}

pub struct Scope {
    pub occ: OccRef,
    pub act: ScopeAct,
    pub delete: bool,
}

pub enum ConfirmAct {
    RemoveCalendar(usize),
    /// Something could not be written on the disk: quit all the same.
    QuitUnsaved,
}

pub struct Confirm {
    pub text: String,
    pub act: ConfirmAct,
}

pub struct Toast {
    pub text: String,
    pub since: Instant,
    pub undo: bool,
}

pub struct App {
    pub win: Window,
    pub gfx: Rc<Gfx>,
    pub t: Theme,
    pub set: Settings,
    pub store: Store,
    pub view: View,
    pub settings_open: bool,
    /// The date the view shows, the selected day, the mini month's month.
    pub anchor: Date,
    pub selected: Date,
    pub mini: Date,
    pub hits: Hits<Id>,
    pub hover: Option<Id>,
    pub pressed: Option<Id>,
    pub occs: Vec<Occ>,
    occ_key: (i64, i64, u64),
    /// The occurrences of `occs` by name (calendar, UID, start in the series), to know them again in the next list.
    occ_names: Vec<u64>,
    /// The version of the calendars that what is open was last looked up in (`settle`).
    settled: u64,
    pub search: Option<search::Search>,
    pub scroll: f32,
    pub scroll_to: Option<f32>,
    pub agenda_scroll: f32,
    pub agenda_h: f32,
    pub settings_scroll: f32,
    /// The calendars of the sidebar: where they are, how far they are scrolled.
    pub side: Rect,
    pub side_scroll: f32,
    /// The scroll bar being dragged: (which, its area, the height of what scrolls); and where each one is.
    pub drag_bar: Option<(u8, Rect, f32)>,
    pub bars: [(Rect, f32); 5],
    /// All the all-day events of the week are shown.
    pub allday_open: bool,
    /// Where the quick-add box is; the next event, found once a minute: ((minute, version), it).
    pub quick_rect: Rect,
    pub next: ((i64, u64), Option<Occ>),
    pub geo: Geo,
    pub drag: Drag,
    pub pointer: Pt,
    pub peek: Option<Peek>,
    pub editor: Option<Editor>,
    pub dialog: Option<Dialog>,
    /// The color of the calendar being edited in the dialog, before it was changed there: Cancel puts it back.
    pub dialog_color: Option<(usize, String)>,
    pub menu: Option<Menu>,
    pub scope: Option<Scope>,
    pub confirm: Option<Confirm>,
    pub toast: Option<Toast>,
    /// Reminders shown in the window.
    pub alerts: Vec<Due>,
    pub snoozed: Vec<Due>,
    pub last_check: i64,
    /// When `last_check` was last written on the disk.
    checked_saved: i64,
    /// Tests: the clock is moved.
    pub now_override: Option<i64>,
    /// Quick-add text.
    pub quick: String,
    /// The text field that should be open, and the one that is (with where it is drawn).
    pub edit_for: Option<Field>,
    pub edit_shown: Option<Field>,
    pub edit_rect: Option<Rect>,
    pub refreshing: Vec<String>,
    pub log: Vec<String>,
    pub autostart: bool,
    /// Tests: reminders only in the window and in the log, never on the screen outside it (`popups`: except the popup, for
    /// a test that runs on a desktop of its own).
    pub quiet: bool,
    pub popups: bool,
    /// Read by the window hook: closing the window hides it (Plume Calendar stays near the clock).
    pub keep: Rc<Cell<bool>>,
    pub quitting: bool,
    pub popup: Option<Window>,
    /// The reminder last shown as a Windows notification: a click on it opens its day.
    pub toast_due: Option<Due>,
    /// What the last change did (calendars named by id): Undo puts back only that.
    pub undo: Option<Undo>,
    /// Something is not on the disk: said to the person; read by the window hook before it closes for good.
    pub trouble: Rc<Cell<bool>>,
    /// The person said to quit all the same: nothing asks again.
    lose_changes: bool,
    pub tray: bool,
    /// Tests: the window never takes the keyboard (the native field would bring it to the front).
    pub no_focus: bool,
}

pub fn with_app(h: &mut dyn Handler) -> Option<&mut App> {
    h.as_any().downcast_mut::<App>()
}

pub fn theme_for(set: &Settings) -> Theme {
    let dark = match set.theme.as_str() {
        "dark" => true,
        "light" => false,
        _ => crate::system_dark(),
    };
    // the icon's sky; a deeper sky on white so accent text stays readable
    Theme::new(dark, plume_ui::look::accent(Color::parse(if dark { "#0ea5e9" } else { "#0284c7" })))
}

/// A color written "#rrggbb".
pub fn color(s: &str) -> Color {
    Color::parse(s).unwrap_or(Color::hex(0x818cf8))
}

impl App {
    pub fn new(win: Window, gfx: Rc<Gfx>, set: Settings, keep: Rc<Cell<bool>>, quiet: bool) -> App {
        let store = Store::load();
        let t = theme_for(&set);
        let now = tz::now();
        let today = tz::date_at(&Zone::local(), now);
        let (last, mut snoozed) = reminders::load_last();
        let last = last.map(|l| l.max(now - 15 * 60)).unwrap_or(now).min(now);
        // (put off before a long absence: too late to be useful)
        snoozed.retain(|d| d.at > now - DAY);
        let view = View::from_key(&set.view);
        let mut app = App {
            win,
            gfx,
            t,
            store,
            view,
            settings_open: false,
            anchor: today,
            selected: today,
            mini: today.first_of_month(),
            hits: Hits::default(),
            hover: None,
            pressed: None,
            occs: Vec::new(),
            occ_key: (0, 0, u64::MAX),
            occ_names: Vec::new(),
            settled: u64::MAX,
            search: None,
            scroll: 0.0,
            scroll_to: None,
            agenda_scroll: 0.0,
            agenda_h: 0.0,
            settings_scroll: 0.0,
            side: Rect::default(),
            side_scroll: 0.0,
            drag_bar: None,
            bars: Default::default(),
            allday_open: false,
            quick_rect: Rect::default(),
            next: ((0, u64::MAX), None),
            geo: Geo::default(),
            drag: Drag::None,
            pointer: Pt::default(),
            peek: None,
            editor: None,
            dialog: None,
            dialog_color: None,
            menu: None,
            scope: None,
            confirm: None,
            toast: None,
            alerts: Vec::new(),
            snoozed,
            last_check: last,
            checked_saved: 0,
            now_override: None,
            quick: String::new(),
            edit_for: None,
            edit_shown: None,
            edit_rect: None,
            refreshing: Vec::new(),
            log: Vec::new(),
            autostart: sys::autostart(),
            quiet,
            popups: false,
            keep,
            quitting: false,
            popup: None,
            toast_due: None,
            undo: None,
            trouble: Rc::new(Cell::new(false)),
            lose_changes: false,
            tray: false,
            no_focus: std::env::var_os("PLUME_CALENDAR_NOACTIVATE").is_some(),
            set,
        };
        app.scroll_to_hour(app.set.day_start as f32);
        app.update_keep();
        app
    }

    // ───────────────────────── basics ─────────────────────────

    pub fn now(&self) -> i64 {
        self.now_override.unwrap_or_else(tz::now)
    }

    pub fn zone(&self) -> Zone {
        Zone::local()
    }

    pub fn today(&self) -> Date {
        tz::date_at(&self.zone(), self.now())
    }

    pub fn h24(&self) -> bool {
        self.set.h24()
    }

    pub fn note(&mut self, what: impl Into<String>) {
        if self.log.len() > 300 {
            self.log.remove(0);
        }
        self.log.push(what.into());
    }

    pub fn say(&mut self, text: impl Into<String>, undo: bool, cx: &mut Cx) {
        let text = text.into();
        self.note(format!("toast: {text}"));
        self.toast = Some(Toast { text, since: Instant::now(), undo });
        cx.timer(TOAST, Some(500));
        cx.repaint();
    }

    pub fn update_keep(&mut self) {
        self.keep.set(self.set.background && !self.quitting);
    }

    fn scroll_to_hour(&mut self, h: f32) {
        self.scroll_to = Some(h * views::HOUR_H);
    }

    /// The weeks the month needs (4 to 6): each one gets the most room.
    pub fn weeks_shown(&self) -> usize {
        weeks_of(self.anchor, self.set.week_start())
    }

    /// First and last+1 day the view covers.
    pub fn range(&self) -> (Date, Date) {
        let ws = self.set.week_start();
        match self.view {
            View::Month => {
                let first = self.anchor.first_of_month().week_start(ws);
                (first, first.add_days(7 * self.weeks_shown() as i64))
            }
            View::Week => {
                let first = self.anchor.week_start(ws);
                (first, first.add_days(7))
            }
            View::Day => (self.anchor, self.anchor.add_days(1)),
            View::Agenda => (self.anchor, self.anchor.add_days(views::AGENDA_DAYS)),
        }
    }

    /// The calendars changed (a download, an import, a reminder's window): what is open finds its event again, or
    /// closes when it is gone. A card being filled stays: it then makes a new event.
    fn settle(&mut self) {
        if self.settled == self.store.version {
            return;
        }
        self.settled = self.store.version;
        let s = &self.store;
        if self.peek.as_mut().is_some_and(|p| !p.occ.follow(s)) {
            self.peek = None;
        }
        let gone = self.menu.as_mut().is_some_and(|m| {
            m.items.iter_mut().any(|(_, a)| match a {
                MenuAct::EditOcc(r) | MenuAct::CopyOcc(r) | MenuAct::DeleteOcc(r) => !r.follow(s),
                _ => false,
            })
        });
        if gone {
            self.menu = None;
        }
        if self.scope.as_mut().is_some_and(|x| !x.occ.follow(s)) {
            self.scope = None;
        }
        if let Some(e) = self.editor.as_mut()
            && e.target.as_mut().is_some_and(|r| !r.follow(s))
        {
            e.target = None;
        }
        self.search_again();
    }

    /// The same occurrences in the new list: what is pressed, dragged, under the pointer and drawn means the same ones.
    fn follow_occs(&mut self, before: &[u64]) {
        let now: HashMap<u64, usize> = self.occ_names.iter().enumerate().map(|(i, n)| (*n, i)).collect();
        let to = |i: usize| before.get(i).and_then(|n| now.get(n)).copied();
        self.drag = match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Press { occ, p0, at0 } => to(occ).map_or(Drag::None, |occ| Drag::Press { occ, p0, at0 }),
            Drag::Move { occ, grab, start } => to(occ).map_or(Drag::None, |occ| Drag::Move { occ, grab, start }),
            Drag::MoveDays { occ, grab, day } => to(occ).map_or(Drag::None, |occ| Drag::MoveDays { occ, grab, day }),
            Drag::Resize { occ, end } => to(occ).map_or(Drag::None, |occ| Drag::Resize { occ, end }),
            d => d,
        };
        let id = |x: Id| match x {
            Id::Occ(i) => to(i).map(Id::Occ),
            Id::Resize(i) => to(i).map(Id::Resize),
            Id::AgendaRow(i) => to(i).map(Id::AgendaRow),
            x => Some(x),
        };
        self.pressed = self.pressed.take().and_then(id);
        self.hover = self.hover.take().and_then(id);
        let mut hits = Hits::default();
        for (r, x) in self.hits.iter() {
            if let Some(x) = id(x.clone()) {
                hits.add(*r, x);
            }
        }
        self.hits = hits;
    }

    /// Recomputes the occurrences on screen when the range or the data changed.
    pub fn refresh_occs(&mut self) {
        self.settle();
        let (a, b) = self.range();
        let z = self.zone();
        let (from, to) = (tz::day_start(&z, a), tz::day_start(&z, b));
        let key = (from, to, self.store.version);
        if key != self.occ_key {
            self.occs = self.store.occurrences(from, to);
            self.occ_key = key;
            let names = self.occs.iter().map(|o| {
                let (e, c) = (self.store.event(o), &self.store.cals[o.cal]);
                hash(&format!("{}\n{}\n{:?}", c.id, e.uid, o.rid))
            });
            let before = std::mem::replace(&mut self.occ_names, names.collect());
            self.follow_occs(&before);
        }
    }

    pub fn go(&mut self, view: View, date: Date) {
        self.view = view;
        self.anchor = date;
        self.selected = date;
        self.mini = date.first_of_month();
        self.settings_open = false;
        self.peek = None;
        if self.set.view != view.key() {
            self.set.view = view.key().into();
            self.set.save();
        }
    }

    fn step(&mut self, dir: i64) {
        let d = match self.view {
            View::Month => self.anchor.first_of_month().add_months(dir as i32),
            View::Week => self.anchor.add_days(7 * dir),
            View::Day => self.anchor.add_days(dir),
            View::Agenda => self.anchor.add_days(30 * dir),
        };
        self.anchor = d;
        self.selected = if self.view == View::Month && d.first_of_month() == self.today().first_of_month() { self.today() } else { d };
        self.mini = d.first_of_month();
        self.peek = None;
    }

    pub fn close_overlays(&mut self) {
        self.peek = None;
        self.menu = None;
    }

    // ───────────────────────── text fields ─────────────────────────

    /// Opens a text field (closing and keeping the one that was open).
    pub fn open_field(&mut self, f: Field, cx: &mut Cx) {
        if self.edit_for == Some(f) {
            return;
        }
        self.commit_field();
        self.edit_for = Some(f);
        cx.repaint();
    }

    pub fn close_field(&mut self, cx: &mut Cx) {
        self.commit_field();
        self.edit_for = None;
        cx.repaint();
    }

    /// The text a field starts with.
    fn field_text(&self, f: Field) -> String {
        match f {
            Field::Quick => self.quick.clone(),
            Field::Dialog => self.dialog.as_ref().map(|d| d.text.clone()).unwrap_or_default(),
            Field::Search => self.search.as_ref().map(|s| s.text.clone()).unwrap_or_default(),
            _ => self.editor.as_ref().map(|e| e.text_of(f, self.h24())).unwrap_or_default(),
        }
    }

    fn field_changed(&mut self, text: String) {
        match self.edit_for {
            Some(Field::Quick) => self.quick = text,
            Some(Field::Search) => {
                if let Some(s) = self.search.as_mut() {
                    s.text = text;
                }
                self.search_again();
            }
            Some(Field::Dialog) => {
                if let Some(d) = self.dialog.as_mut() {
                    d.text = text;
                    d.error = None;
                }
            }
            Some(f) => {
                if let Some(e) = self.editor.as_mut() {
                    e.set_text(f, text);
                }
            }
            None => {}
        }
    }

    /// A date or time field is read when it is left.
    fn commit_field(&mut self) {
        if let (Some(f), Some(e)) = (self.edit_for, self.editor.as_mut()) {
            let today = tz::date_at(&Zone::local(), self.now_override.unwrap_or_else(tz::now));
            e.commit(f, today);
        }
    }

    /// After painting: the native field follows what the image wants.
    pub fn sync_edit(&mut self) {
        let mut want = self.edit_for.filter(|_| self.edit_rect.is_some());
        if self.no_focus && !self.win.is_active() {
            // the text is drawn by the window and typed by the test socket
            want = None;
        }
        if want != self.edit_shown {
            match (want, self.edit_rect) {
                (Some(f), Some(r)) => {
                    let text = self.field_text(f);
                    let style = EditStyle {
                        fg: self.t.t1,
                        bg: paint::field_bg(&self.t, f),
                        size: if f == Field::Title { 15.0 } else { 13.0 },
                        select: Some((0, text.encode_utf16().count())),
                        placeholder: match f {
                            Field::Quick => tr("Add an event: “Lunch with Max tomorrow 12:30”").into(),
                            Field::Title => tr("Title").into(),
                            Field::Location => tr("Location").into(),
                            Field::Notes => tr("Notes").into(),
                            Field::Search => tr("Title, place or notes").into(),
                            Field::Dialog => match self.dialog.as_ref().map(|d| d.kind) {
                                Some(DlgKind::Subscribe) => "https://… .ics".into(),
                                _ => tr("Calendar name").into(),
                            },
                            _ => String::new(),
                        },
                        password: false,
                        multiline: f == Field::Notes,
                    };
                    self.win.edit_show(r, &text, &style);
                    self.win.edit_focus();
                }
                _ => self.win.edit_hide(),
            }
            self.edit_shown = want;
        } else if let (Some(_), Some(r)) = (want, self.edit_rect) {
            self.win.edit_place(r);
        }
    }

    // ───────────────────────── events: create, change, delete ─────────────────────────

    /// The editor for a new event.
    pub fn new_event(&mut self, start: Wall, end: Wall, all_day: bool, cx: &mut Cx) {
        let Some(cal) = self.store.default_cal() else {
            self.say(tr("No calendar you can write to"), false, cx);
            return;
        };
        let rem = if self.set.default_reminder >= 0 { self.set.default_reminder * 60 } else { -1 };
        self.close_overlays();
        self.editor = Some(Editor::new_event(cal, start, end, all_day, rem));
        self.edit_for = None;
        self.open_field(Field::Title, cx);
        cx.repaint();
    }

    /// The editor for an occurrence on screen.
    pub fn edit_occ(&mut self, r: OccRef, cx: &mut Cx) {
        let ev = self.store.events[r.cal][r.ev].clone();
        let master = if ev.recurrence_id.is_some() { self.store.events[r.cal].iter().position(|e| e.uid == ev.uid && e.recurrence_id.is_none()) } else { None };
        let rule = master.and_then(|m| self.store.events[r.cal][m].rrule.clone()).or(ev.rrule.clone());
        if self.store.cals[r.cal].read_only() {
            // nothing to change: the details are enough
            let at = self.peek.as_ref().map(|p| p.at).unwrap_or_default();
            self.menu = None;
            self.peek = Some(Peek { occ: r, at });
            cx.repaint();
            return;
        }
        self.close_overlays();
        self.editor = Some(Editor::from_event(&ev, &r, rule));
        self.edit_for = None;
        cx.repaint();
    }

    /// The editor for a new event like this occurrence.
    pub fn copy_occ(&mut self, r: OccRef, cx: &mut Cx) {
        let own = (!self.store.cals[r.cal].read_only()).then_some(r.cal);
        let Some(cal) = own.or(self.store.default_cal()) else {
            self.say(tr("No calendar you can write to"), false, cx);
            return;
        };
        let ev = self.store.events[r.cal][r.ev].clone();
        self.close_overlays();
        self.editor = Some(Editor::copy_of(&ev, &r, cal));
        // the date is what changes most often
        self.edit_for = None;
        self.open_field(Field::StartDate, cx);
        cx.repaint();
    }

    /// What was done to calendars since the picture `before` can be undone; says so.
    fn done(&mut self, before: Vec<(String, Vec<Event>)>, text: impl Into<String>, cx: &mut Cx) {
        let c = self.store.changes_since(before);
        if c.cals.is_empty() {
            return;
        }
        self.undo = Some(Undo::Change(c));
        self.say(text, true, cx);
    }

    pub fn undo_last(&mut self) {
        let back = match self.undo.take() {
            Some(Undo::Delete(r)) => self.store.restore(r),
            Some(Undo::Change(c)) => self.store.undo_change(c),
            None => return,
        };
        if back {
            self.note("undo");
        }
        self.toast = None;
    }

    /// The event the editor builds is saved (asking "this one or all" for a series).
    pub fn save_editor(&mut self, cx: &mut Cx) {
        self.commit_field();
        let Some(ed) = self.editor.as_mut() else { return };
        // (said once: the card shows the value it kept, and Save again takes it)
        if let Some(err) = ed.error.take() {
            self.say(err, false, cx);
            return;
        }
        let ev = ed.build(&self.store);
        let keep_days = ed.days_kept();
        match ed.target.clone() {
            None => {
                let cal = ed.cal;
                let title = ev.title.clone();
                let date = tz::date_at(&self.zone(), if ev.all_day { tz::day_start(&self.zone(), tz::floating_date(ev.start)) } else { ev.start });
                let before = self.store.picture(&[cal]);
                self.store.merge(cal, vec![ev]);
                self.note(format!("added: {title}"));
                self.editor = None;
                self.edit_for = None;
                self.selected = date;
                self.done(before, fill(tr("Event added: {}"), &[&title]), cx);
            }
            Some(r) => {
                if self.store.in_series(r.cal, r.ev) && r.rid.is_some() {
                    let act = ScopeAct::Save { ev: Box::new(ev), cal: ed.cal, keep_days };
                    self.scope = Some(Scope { occ: r, act, delete: false });
                    self.edit_for = None;
                } else {
                    let cal = ed.cal;
                    let before = self.store.picture(&[r.cal, cal]);
                    let title = self.store.events[r.cal][r.ev].title.clone();
                    self.store.replace_event(r.cal, r.ev, ev, cal);
                    self.note(format!("saved: {title}"));
                    self.editor = None;
                    self.edit_for = None;
                    self.done(before, tr("Event saved"), cx);
                }
            }
        }
        cx.repaint();
    }

    /// "This event", "this and the following" or "all events" was chosen.
    pub fn apply_scope(&mut self, mut span: Span, cx: &mut Cx) {
        let Some(s) = self.scope.take() else { return };
        let r = s.occ;
        let rid = r.rid.unwrap_or(r.start);
        let to = match &s.act {
            ScopeAct::Save { cal, .. } if !self.store.cals[*cal].read_only() => *cal,
            _ => r.cal,
        };
        let before = self.store.picture(&[r.cal, to]);
        // the series' own event (without it, there is only this one)
        let own = self.store.series_of(r.cal, &self.store.events[r.cal][r.ev].uid);
        if own.is_none() {
            span = Span::This;
        }
        let mut master = own.unwrap_or(r.ev);
        let count = self.store.events[r.cal][master].rrule.as_ref().and_then(|x| x.count);
        if span == Span::Following {
            // (nothing before this one: the following ones are all of them)
            match self.store.split_series(r.cal, master, rid) {
                Some(new) => master = new,
                None => span = Span::All,
            }
        }
        let one = span == Span::This;
        let how = match span {
            Span::This => "one",
            Span::Following => "following",
            Span::All => "all",
        };
        let occ_start = self.store_start_of(&r);
        let what = match s.act {
            ScopeAct::Delete => {
                let gone = if one { self.store.skip_occurrence(r.cal, r.ev, rid) } else { self.store.delete_event(r.cal, master) };
                self.note(format!("deleted ({how})"));
                if span != Span::Following {
                    self.undo = Some(Undo::Delete(gone));
                    self.say(tr("Event deleted"), true, cx);
                    self.peek = None;
                    return cx.repaint();
                }
                tr("Event deleted")
            }
            ScopeAct::Move { start, end } => {
                let (s0, e0) = self.to_store(start, end, r.all_day);
                if one {
                    let base = self.store.events[r.cal][r.ev].clone();
                    self.store.change_occurrence(r.cal, master, rid, Event { start: s0, end: e0, ..base });
                } else {
                    // on the wall clock: the days it repeats on follow, an hour stays that hour all year
                    let z = self.zone();
                    let wall = |t: i64| if r.all_day { t } else { z.to_wall(t).naive() };
                    let was_end = if r.all_day { tz::date_at(&z, r.end - 1).days() * DAY + DAY } else { r.end };
                    let longer = (e0 - s0) - (was_end - occ_start);
                    // (a night that a clock change makes longer is not a longer event)
                    let same = wall(e0) - wall(s0) == wall(was_end) - wall(occ_start);
                    self.store.shift_series(r.cal, master, wall(s0) - wall(occ_start), if same { 0 } else { longer });
                }
                self.note(format!("moved ({how})"));
                tr("Event moved")
            }
            ScopeAct::Save { mut ev, keep_days, .. } => {
                if !one {
                    // (the number of times on the card is that of the whole series)
                    let left = self.store.events[r.cal][master].rrule.as_ref().and_then(|x| x.count);
                    if let Some(rule) = ev.rrule.as_mut()
                        && rule.count.is_some()
                        && rule.count == count
                    {
                        rule.count = left;
                    }
                    let now = self.store.save_series(r.cal, master, *ev, occ_start, keep_days);
                    if to != r.cal {
                        self.store.send_to(r.cal, now, to);
                    }
                } else if to != r.cal {
                    // into another calendar: an event of its own there, one occurrence less here
                    let base = &self.store.events[r.cal][r.ev];
                    ev.extra = base.extra.iter().filter(|l| !ics::names_a_rule(l)).cloned().collect();
                    (ev.uid, ev.rrule) = (new_uid(), None);
                    self.store.merge(to, vec![*ev]);
                    self.store.skip_occurrence(r.cal, r.ev, rid);
                } else {
                    self.store.change_occurrence(r.cal, master, rid, *ev);
                }
                self.editor = None;
                self.note(format!("saved ({how})"));
                tr("Event saved")
            }
        };
        self.peek = None;
        self.done(before, what, cx);
        cx.repaint();
    }

    /// The start, in the store's terms (floating for all-day), of an occurrence on screen.
    fn store_start_of(&self, r: &OccRef) -> i64 {
        if r.all_day { tz::date_at(&self.zone(), r.start).days() * DAY } else { r.start }
    }

    /// Instants on screen to the store's (all-day: floating midnights).
    fn to_store(&self, start: i64, end: i64, all_day: bool) -> (i64, i64) {
        if all_day {
            let z = self.zone();
            let a = tz::date_at(&z, start).days() * DAY;
            let b = tz::date_at(&z, end - 1).days() * DAY + DAY;
            (a, b.max(a + DAY))
        } else {
            (start, end)
        }
    }

    pub fn delete_occ(&mut self, r: OccRef, cx: &mut Cx) {
        if self.store.cals[r.cal].read_only() {
            self.say(tr("This calendar is read-only"), false, cx);
            return;
        }
        let e = &self.store.events[r.cal][r.ev];
        if self.store.in_series(r.cal, r.ev) && r.rid.is_some() {
            self.scope = Some(Scope { occ: r, act: ScopeAct::Delete, delete: true });
        } else {
            let title = e.title.clone();
            self.undo = Some(Undo::Delete(self.store.delete_event(r.cal, r.ev)));
            self.note(format!("deleted: {title}"));
            self.say(tr("Event deleted"), true, cx);
        }
        self.peek = None;
        self.editor = None;
        self.edit_for = None;
        cx.repaint();
    }

    /// A drag ended on new times.
    fn move_occ(&mut self, i: usize, start: i64, end: i64, cx: &mut Cx) {
        let Some(o) = self.occs.get(i).cloned() else { return };
        if o.start == start && o.end == end {
            return;
        }
        let r = OccRef::of(&self.store, &o);
        if self.store.cals[o.cal].read_only() {
            self.say(tr("This calendar is read-only"), false, cx);
            return;
        }
        let e = self.store.event(&o).clone();
        let before = self.store.picture(&[o.cal]);
        if o.rid.is_some() && (e.repeats() || e.recurrence_id.is_some()) {
            if e.recurrence_id.is_some() {
                // already a single changed occurrence: it just moves
                let (s0, e0) = self.to_store(start, end, e.all_day);
                self.store.events[o.cal][o.ev].start = s0;
                self.store.events[o.cal][o.ev].end = e0;
                self.store.events[o.cal][o.ev].stamp = tz::now();
                self.store.save_cal(o.cal);
                self.store.touch();
                self.done(before, tr("Event moved"), cx);
            } else {
                self.scope = Some(Scope { occ: r, act: ScopeAct::Move { start, end }, delete: false });
            }
        } else {
            let (s0, e0) = self.to_store(start, end, e.all_day);
            let ev = &mut self.store.events[o.cal][o.ev];
            ev.start = s0;
            ev.end = e0;
            ev.stamp = tz::now();
            self.store.save_cal(o.cal);
            self.store.touch();
            self.note(format!("moved: {}", e.title));
            self.done(before, tr("Event moved"), cx);
        }
        cx.repaint();
    }

    /// The event a sentence of the quick-add box describes, and the hour it starts at. None: nothing to add.
    pub fn understood(&self, text: &str) -> Option<(Event, quickadd::Quick)> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let q = quickadd::parse(text, self.today(), i18n::day_first());
        let z = self.zone();
        let (start, end, all_day) = match (q.start, q.end) {
            (Some(s), e) => {
                let s0 = z.to_utc(Wall { date: q.date, secs: s });
                let e = e.unwrap_or(s + 3600);
                let e0 = z.to_utc(Wall::from_naive(q.date.days() * DAY + e as i64));
                (s0, e0, false)
            }
            _ => (q.date.days() * DAY, q.date.days() * DAY + DAY, true),
        };
        let ev = Event {
            title: if q.title.is_empty() { tr("Untitled").to_string() } else { q.title.clone() },
            location: q.location.clone(),
            all_day,
            start,
            end,
            tzid: if all_day { String::new() } else { z.tzid() },
            alarms: if self.set.default_reminder >= 0 && !all_day { vec![self.set.default_reminder * 60] } else { vec![] },
            ..Default::default()
        };
        Some((ev, q))
    }

    /// The quick-add box: Enter.
    pub fn quick_add(&mut self, text: &str, cx: &mut Cx) -> bool {
        let Some((ev, q)) = self.understood(text) else { return false };
        let Some(cal) = self.store.default_cal() else {
            self.say(tr("No calendar you can write to"), false, cx);
            return false;
        };
        let ev = Event { uid: new_uid(), stamp: tz::now(), ..ev };
        let title = ev.title.clone();
        let before = self.store.picture(&[cal]);
        self.store.merge(cal, vec![ev]);
        self.note(format!("quick: {title} on {}", q.date.iso()));
        // show it
        if q.date < self.range().0 || q.date >= self.range().1 {
            let v = self.view;
            self.go(v, q.date);
        }
        self.selected = q.date;
        self.mini = q.date.first_of_month();
        if let Some(s) = q.start
            && matches!(self.view, View::Week | View::Day)
        {
            self.scroll_to_hour((s as f32 / 3600.0 - 1.0).max(0.0));
        }
        self.done(before, fill(tr("Event added: {}"), &[&title]), cx);
        true
    }

    // ───────────────────────── calendars ─────────────────────────

    pub fn subscribe(&mut self, url: &str, cx: &mut Cx) {
        let url = url.trim().to_string();
        if url.is_empty() {
            return;
        }
        let host = crate::model::normalize_url(&url).split('/').nth(2).unwrap_or("").to_string();
        let i = self.store.add_calendar(if host.is_empty() { tr("Subscriptions") } else { &host }, Some(url));
        self.refresh_cal(i, true, cx);
    }

    /// Downloads a subscription again (in the background).
    pub fn refresh_cal(&mut self, i: usize, first: bool, cx: &mut Cx) {
        let Some(cal) = self.store.cals.get(i) else { return };
        let Some(p) = provider_for(cal) else { return };
        let id = cal.id.clone();
        if self.refreshing.contains(&id) {
            return;
        }
        self.refreshing.push(id.clone());
        self.note(format!("refresh ({}): {}", p.kind(), cal.url.clone().unwrap_or_default()));
        let sender = cx.sender();
        std::thread::spawn(move || {
            let result = p.pull();
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.refreshed(&id, result, first, cx);
                }
            });
        });
        cx.repaint();
    }

    fn refreshed(&mut self, id: &str, result: Result<ics::Parsed, String>, first: bool, cx: &mut Cx) {
        self.refreshing.retain(|x| x != id);
        let Some(i) = self.store.index(id) else { return };
        match result {
            Ok(p) => {
                let n = p.events.len();
                let c = &mut self.store.cals[i];
                c.refreshed = tz::now();
                c.error = None;
                // (the first one that succeeds, even an hour after the address was given)
                if std::mem::take(&mut c.fresh) {
                    if let Some(name) = p.name.clone() {
                        c.name = name;
                    }
                    if let Some(col) = p.color.clone() {
                        c.color = col;
                    }
                }
                let name = c.name.clone();
                self.store.replace(i, p.events);
                self.store.save_list();
                self.note(format!("subscribed: {name} ({n})"));
                if first {
                    self.say(fill(tr("Subscribed to {} ({} events)"), &[&name, &n.to_string()]), false, cx);
                }
            }
            Err(e) => {
                self.note(format!("subscription error: {e}"));
                self.store.cals[i].error = Some(e.clone());
                self.store.save_list();
                if first {
                    self.say(fill(tr("Could not download: {}"), &[&e]), false, cx);
                }
            }
        }
        cx.repaint();
    }

    /// Subscriptions older than an hour are downloaded again.
    fn refresh_due(&mut self, cx: &mut Cx) {
        let now = tz::now();
        let due: Vec<usize> =
            (0..self.store.cals.len()).filter(|&i| self.store.cals[i].url.is_some() && refresh_is_due(self.store.cals[i].refreshed, now)).collect();
        if due.is_empty() {
            return;
        }
        for &i in &due {
            // a download that fails is tried again five minutes later; a success waits the full hour
            self.store.cals[i].refreshed = now - REFRESH_EVERY + 300;
        }
        // on disk before the download: if reading it ever stopped the program, the next start would not try
        // again at once
        self.store.save_list();
        for i in due {
            self.refresh_cal(i, false, cx);
        }
    }

    /// Imports an .ics file: a few events go to the default calendar, a whole calendar becomes a new one.
    pub fn import_file(&mut self, path: &std::path::Path, cx: &mut Cx) {
        let text = match std::fs::read(path) {
            Ok(b) => String::from_utf8_lossy(&b).into_owned(),
            Err(e) => {
                self.say(e.to_string(), false, cx);
                return;
            }
        };
        let p = ics::parse(&text);
        if p.events.is_empty() {
            self.say(tr("Nothing to import in this file"), false, cx);
            return;
        }
        let n = p.events.len();
        let first = p.events[0].clone();
        let i = match self.store.default_cal() {
            Some(d) if n <= 3 => d,
            _ => {
                let name = p.name.clone().unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
                let i = self.store.add_calendar(&name, None);
                if let Some(c) = p.color.clone() {
                    self.store.cals[i].color = c;
                    self.store.save_list();
                }
                i
            }
        };
        self.store.merge(i, p.events);
        let name = self.store.cals[i].name.clone();
        self.note(format!("imported: {n} into {name}"));
        // show the first one
        let z = self.zone();
        let d = if first.all_day { tz::floating_date(first.start) } else { tz::date_at(&z, first.start) };
        let v = self.view;
        self.go(v, d);
        self.say(fill(tr("{} events imported into {}"), &[&n.to_string(), &name]), false, cx);
    }

    pub fn export_cal(&mut self, i: usize, cx: &mut Cx) {
        let Some(c) = self.store.cals.get(i) else { return };
        let name = format!("{}.ics", c.name.replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_"));
        let text = ics::write(&c.name, Some(&c.color), &self.store.events[i]);
        let title = tr("Export .ics");
        let Some(path) = dialogs::save_as(self.win.hwnd, title, &name, "ics", &[("iCalendar (*.ics)", "*.ics")]) else { return };
        match std::fs::write(&path, text) {
            Ok(()) => {
                self.note(format!("exported: {}", path.display()));
                self.say(fill(tr("Exported to {}"), &[&path.display().to_string()]), false, cx);
            }
            Err(e) => self.say(e.to_string(), false, cx),
        }
    }

    pub fn pick_import(&mut self, cx: &mut Cx) {
        let files = dialogs::pick_files(self.win.hwnd, tr("Import .ics"));
        for f in files {
            self.import_file(&f, cx);
        }
    }

    fn menu_act(&mut self, act: MenuAct, cx: &mut Cx) {
        self.menu = None;
        match act {
            MenuAct::NewCalendar => {
                self.dialog = Some(Dialog { kind: DlgKind::NewCalendar, text: String::new(), error: None });
                self.edit_for = None;
                self.open_field(Field::Dialog, cx);
            }
            MenuAct::Subscribe => {
                self.dialog = Some(Dialog { kind: DlgKind::Subscribe, text: String::new(), error: None });
                self.edit_for = None;
                self.open_field(Field::Dialog, cx);
            }
            MenuAct::Import => self.pick_import(cx),
            MenuAct::Rename(i) => {
                let name = self.store.cals.get(i).map(|c| c.name.clone()).unwrap_or_default();
                self.dialog_color = self.store.cals.get(i).map(|c| (i, c.color.clone()));
                self.dialog = Some(Dialog { kind: DlgKind::Rename(i), text: name, error: None });
                self.edit_for = None;
                self.open_field(Field::Dialog, cx);
            }
            MenuAct::Export(i) => self.export_cal(i, cx),
            MenuAct::Refresh(i) => self.refresh_cal(i, false, cx),
            MenuAct::Lang(code) => self.change_setting("lang", code, cx),
            MenuAct::EditOcc(r) => self.edit_occ(r, cx),
            MenuAct::CopyOcc(r) => self.copy_occ(r, cx),
            MenuAct::DeleteOcc(r) => self.delete_occ(r, cx),
            MenuAct::EdCal(i) => {
                if let Some(e) = self.editor.as_mut() {
                    e.cal = i;
                }
            }
            MenuAct::EdReminder(r) => {
                if let Some(e) = self.editor.as_mut() {
                    e.toggle_reminder(r);
                }
                // several can be chosen: the list stays open
                if r.is_some() {
                    self.editor_menu(&Id::EdReminder);
                }
            }
            MenuAct::Remove(i) => {
                let text = if self.store.cals[i].read_only() { tr("Unsubscribe from this calendar?") } else { tr("Delete this calendar and its events?") };
                self.confirm = Some(Confirm { text: format!("{}\n{}", self.store.cals[i].name, text), act: ConfirmAct::RemoveCalendar(i) });
            }
        }
        cx.repaint();
    }

    /// Gives a calendar this color.
    fn paint_calendar(&mut self, i: usize, color: &str) {
        if let Some(c) = self.store.cals.get_mut(i)
            && c.color != color
        {
            c.color = color.into();
            self.store.save_list();
            self.store.save_cal(i);
            self.store.touch();
        }
    }

    /// Closes the dialog without its changes.
    fn dialog_cancel(&mut self) {
        self.dialog = None;
        self.edit_for = None;
        if let Some((i, color)) = self.dialog_color.take() {
            self.paint_calendar(i, &color);
        }
    }

    fn dialog_ok(&mut self, cx: &mut Cx) {
        self.dialog_color = None;
        let Some(d) = self.dialog.take() else { return };
        let text = self.win.edit_text().unwrap_or(d.text.clone());
        self.edit_for = None;
        match d.kind {
            DlgKind::NewCalendar => {
                if !text.trim().is_empty() {
                    let i = self.store.add_calendar(text.trim(), None);
                    self.note(format!("calendar: {}", self.store.cals[i].name));
                }
            }
            DlgKind::Subscribe => self.subscribe(&text, cx),
            DlgKind::Rename(i) => {
                if let Some(c) = self.store.cals.get_mut(i)
                    && !text.trim().is_empty()
                {
                    c.name = text.trim().to_string();
                    c.fresh = false;
                    self.store.save_list();
                    self.store.save_cal(i);
                }
            }
        }
        cx.repaint();
    }

    // ───────────────────────── reminders ─────────────────────────

    pub fn check_reminders(&mut self, cx: &mut Cx) {
        let now = self.now();
        crate::today::publish(&self.store, now);
        if now <= self.last_check {
            // the PC's clock was set back: reminders go on from there, not after the time it had reached
            if now < self.last_check - 60 {
                self.last_check = now;
                self.save_reminders();
            }
            return;
        }
        let mut due = reminders::due(&self.store, self.last_check, now);
        let (ready, later): (Vec<Due>, Vec<Due>) = std::mem::take(&mut self.snoozed).into_iter().partition(|d| d.at <= now);
        self.snoozed = later;
        // at once when something rang (never twice, even after a power cut), else now and then
        let news = !due.is_empty() || !ready.is_empty();
        due.extend(ready.into_iter().filter_map(|d| reminders::again(&self.store, d)));
        self.last_check = now;
        if reminders::to_write(self.checked_saved, now, news) {
            self.save_reminders();
        }
        self.deliver(due, cx);
    }

    fn save_reminders(&mut self) {
        if self.now_override.is_none() {
            // (not written, the file being held or the disk full: again at the next check)
            self.checked_saved = if reminders::save_last(self.last_check, &self.snoozed) { self.last_check } else { 0 };
        }
    }

    /// What could not be written is tried again; the person is told once, and once more when it is done.
    fn look_after(&mut self, retry: bool, cx: &mut Cx) {
        // (closing without them: `shutdown` makes the last try)
        if self.lose_changes {
            return;
        }
        if retry && self.store.trouble() {
            self.store.retry();
        }
        let now = self.store.trouble();
        if now != self.trouble.replace(now) {
            self.note(if now { "not saved" } else { "saved again" });
            if !now {
                self.say(tr("Everything is saved again"), false, cx);
            }
            cx.repaint();
        }
    }

    /// Asked to quit while something is not on the disk: a last try, then the person decides.
    pub fn quit_unsaved(&mut self, cx: &mut Cx) {
        self.look_after(true, cx);
        if !self.trouble.get() {
            return cx.after(|w| w.close());
        }
        sys::show(self.win.hwnd, true);
        let text = format!("{}\n{}", tr("Not saved"), tr("The last changes could not be written on the disk. Quit and lose them?"));
        self.confirm = Some(Confirm { text, act: ConfirmAct::QuitUnsaved });
        cx.repaint();
    }

    /// Shows the reminders of a check: in the window when it is in front, else outside it.
    fn deliver(&mut self, due: Vec<Due>, cx: &mut Cx) {
        for d in &due {
            self.note(format!("reminder: {} ({}s before)", d.title, d.before));
        }
        let in_window = (self.quiet && !self.popups) || (sys::visible(self.win.hwnd) && self.win.is_active());
        if in_window {
            for d in due {
                if !self.alerts.iter().any(|a| a.key() == d.key()) {
                    self.alerts.push(d);
                }
                cx.repaint();
            }
        } else if self.set.reminder_style == "toast" {
            self.notify_toast(due);
        } else {
            for d in due {
                cx.after(move |main| show_popup(*main, d));
            }
        }
    }

    /// The reminders of a check as one Windows notification (tests: only remembered and logged). A click on it comes
    /// back to `toast_clicked`: Windows does not say which one was clicked, so the first of them is the one it opens.
    pub fn notify_toast(&mut self, due: Vec<Due>) {
        let (title, text) = popup::notice(&due, self.now(), self.h24());
        let Some(d) = due.into_iter().next() else { return };
        self.note(format!("notification: {title}"));
        // (an icon added for the notification is removed when Plume Calendar quits)
        if !self.quiet && sys::notify(self.win.hwnd, &title, &text) {
            self.tray = true;
        }
        self.toast_due = Some(d);
    }

    /// The Windows notification of a reminder was clicked: the window, on that reminder's day.
    pub fn toast_clicked(&mut self, cx: &mut Cx) {
        match self.toast_due.take() {
            Some(d) => self.open_due(&d),
            None => sys::show(self.win.hwnd, true),
        }
        cx.repaint();
    }

    /// From a reminder: again in so many minutes.
    pub fn snooze(&mut self, mut d: Due, mins: u32) {
        d.at = self.now() + mins as i64 * 60;
        self.note(format!("snoozed: {}", d.title));
        self.snoozed.push(d);
        self.save_reminders();
    }

    /// Shows an occurrence: its day, at its hour, and what it is.
    fn show_occ(&mut self, o: &Occ) {
        let z = self.zone();
        let v = if matches!(self.view, View::Month | View::Agenda) { self.view } else { View::Day };
        self.go(v, tz::date_at(&z, o.start));
        self.scroll_to_hour((z.to_wall(o.start).secs as f32 / 3600.0 - 1.0).max(0.0));
        let at = self.hits.rect_of(|h| *h == Id::NextEvent).unwrap_or_default();
        self.peek = Some(Peek { occ: OccRef::of(&self.store, o), at });
    }

    /// From a reminder: show its day.
    pub fn open_due(&mut self, d: &Due) {
        let z = self.zone();
        let date = tz::date_at(&z, d.start);
        let v = if self.view == View::Month || self.view == View::Agenda { View::Day } else { self.view };
        self.go(v, date);
        self.scroll_to_hour((z.to_wall(d.start).secs as f32 / 3600.0 - 1.0).max(0.0));
        sys::show(self.win.hwnd, true);
    }

    /// The question is answered by no. It was to quit: Plume Calendar stays, and closing its window hides it again.
    fn confirm_cancel(&mut self) {
        if let Some(Confirm { act: ConfirmAct::QuitUnsaved, .. }) = self.confirm.take() {
            self.quitting = false;
            self.update_keep();
        }
    }

    // ───────────────────────── clicks ─────────────────────────

    pub fn act(&mut self, id: Id, clicks: u8, cx: &mut Cx) {
        let z = self.zone();
        match id {
            Id::Min => self.win.minimize(),
            Id::Max => self.win.toggle_maximize(),
            Id::Close => self.win.close(),
            Id::Today => {
                let (v, t) = (self.view, self.today());
                self.go(v, t);
                let h = z.to_wall(self.now()).secs as f32 / 3600.0;
                self.scroll_to_hour((h - 2.0).max(0.0));
            }
            Id::Prev => self.step(-1),
            Id::Next => self.step(1),
            Id::Tab(v) => {
                let d = self.selected;
                self.go(v, d);
            }
            Id::Settings => {
                self.settings_open = !self.settings_open;
                // (Windows' own list of startup apps may have changed it meanwhile)
                self.autostart = sys::autostart();
                self.close_overlays();
                if self.edit_for == Some(Field::Quick) {
                    self.edit_for = None;
                }
            }
            Id::Search => self.open_search(cx),
            Id::SearchRow(k) => self.search_pick(k, cx),
            Id::NewEvent | Id::NewEventHere => {
                let d = self.selected;
                let now = z.to_wall(self.now());
                let h = if d == now.date { (now.hour() + 1).min(23) } else { 9 };
                self.new_event(Wall::new(d, h, 0, 0), Wall::new(d, (h + 1).min(23), if h >= 23 { 59 } else { 0 }, 0), false, cx);
            }
            Id::Field(f) => self.open_field(f, cx),
            Id::MiniPrev => self.mini = self.mini.add_months(-1),
            Id::MiniNext => self.mini = self.mini.add_months(1),
            Id::Mini(n) => {
                let d = Date::from_days(n);
                let v = self.view;
                self.go(v, d);
            }
            Id::CalToggle(i) => {
                if let Some(c) = self.store.cals.get_mut(i) {
                    c.visible = !c.visible;
                    self.store.save_list();
                    self.store.touch();
                }
            }
            Id::CalMore(i) => {
                let c = &self.store.cals[i];
                let mut items = vec![(tr("Edit").to_string(), MenuAct::Rename(i)), (tr("Export .ics").to_string(), MenuAct::Export(i))];
                if c.read_only() {
                    items.push((tr("Refresh").to_string(), MenuAct::Refresh(i)));
                }
                items.push((tr("Remove").to_string(), MenuAct::Remove(i)));
                self.menu = Some(Menu { items, at: self.pointer, checked: Vec::new(), hi: None });
            }
            Id::CalAdd => {
                self.menu = Some(Menu {
                    items: vec![
                        (tr("New calendar").to_string(), MenuAct::NewCalendar),
                        (tr("Subscribe to a calendar").to_string(), MenuAct::Subscribe),
                        (tr("Import .ics").to_string(), MenuAct::Import),
                    ],
                    at: self.pointer,
                    checked: Vec::new(),
                    hi: None,
                })
            }
            Id::LangMenu => {
                let b = self.hits.rect_of(|h| *h == Id::LangMenu).unwrap_or_default();
                let cur = lang_index(&self.set.lang);
                let items = lang_choices().into_iter().map(|(code, name)| (name.to_string(), MenuAct::Lang(code))).collect();
                self.menu = Some(Menu { items, at: pt(b.x, b.bottom() + 6.0), checked: vec![cur], hi: Some(cur) });
            }
            Id::MenuItem(k) => {
                if let Some(m) = self.menu.take()
                    && let Some((_, act)) = m.items.into_iter().nth(k)
                {
                    self.menu_act(act, cx);
                }
            }
            Id::MenuColor(k) => {
                if let Some(DlgKind::Rename(i)) = self.dialog.as_ref().map(|d| d.kind) {
                    self.paint_calendar(i, crate::model::PALETTE[k % crate::model::PALETTE.len()]);
                }
            }
            Id::Cell(n) => {
                let d = Date::from_days(n);
                if clicks >= 2 {
                    self.new_event(Wall { date: d, secs: 0 }, Wall { date: d, secs: 0 }, true, cx);
                } else {
                    self.selected = d;
                    self.peek = None;
                }
            }
            Id::AllDayMore => self.allday_open = !self.allday_open,
            Id::QuickAdd => {
                let text = self.quick.clone();
                if self.quick_add(&text, cx) {
                    self.quick.clear();
                    self.win.edit_set_text("");
                }
            }
            Id::NextEvent => {
                if let Some(o) = self.next_event() {
                    self.show_occ(&o);
                }
            }
            Id::More(n) | Id::DayHead(n) => self.go(View::Day, Date::from_days(n)),
            Id::Occ(i) | Id::AgendaRow(i) => {
                let Some(o) = self.occs.get(i) else { return };
                let r = OccRef::of(&self.store, o);
                if clicks >= 2 {
                    self.edit_occ(r, cx);
                } else {
                    let at = self.hits.rect_of(|h| *h == Id::Occ(i) || *h == Id::AgendaRow(i)).unwrap_or_default();
                    self.peek = Some(Peek { occ: r, at });
                }
            }
            Id::PeekClose | Id::Scrim => {
                self.peek = None;
                // (beside the menu of the event card: only the menu closes)
                if self.menu.take().is_none() && self.search.is_some() {
                    self.close_search();
                }
            }
            Id::PeekEdit => {
                if let Some(p) = self.peek.take() {
                    self.edit_occ(p.occ, cx);
                }
            }
            Id::PeekCopy => {
                if let Some(p) = self.peek.take() {
                    self.copy_occ(p.occ, cx);
                }
            }
            Id::PeekDelete => {
                if let Some(p) = self.peek.take() {
                    self.delete_occ(p.occ, cx);
                }
            }
            Id::EdSave => self.save_editor(cx),
            Id::EdCancel => {
                self.editor = None;
                self.edit_for = None;
            }
            Id::EdDelete => {
                if let Some(r) = self.editor.as_ref().and_then(|e| e.target.clone()) {
                    self.delete_occ(r, cx);
                }
            }
            id @ (Id::EdCal | Id::EdReminder) => {
                self.commit_field();
                self.editor_menu(&id);
            }
            id @ (Id::EdAllDay | Id::EdFreq(_) | Id::EdDay(_) | Id::EdMonthBy(_) | Id::EdEnds(_) | Id::EdColor(_) | Id::EdStep(..)) => {
                self.commit_field();
                if let Some(e) = self.editor.as_mut() {
                    e.click(&id);
                    if let Id::EdEnds(k @ 1..=2) = id {
                        let f = if k == 1 { Field::Count } else { Field::Until };
                        self.edit_for = None;
                        self.open_field(f, cx);
                    }
                }
                // a field showing a changed value is opened again with it
                if matches!(id, Id::EdStep(..)) {
                    self.edit_shown = None;
                }
            }
            Id::ScopeThis => self.apply_scope(Span::This, cx),
            Id::ScopeNext => self.apply_scope(Span::Following, cx),
            Id::ScopeAll => self.apply_scope(Span::All, cx),
            Id::ScopeCancel => {
                self.scope = None;
            }
            Id::DlgOk => self.dialog_ok(cx),
            Id::DlgCancel => self.dialog_cancel(),
            Id::ConfirmOk => {
                if let Some(c) = self.confirm.take() {
                    match c.act {
                        ConfirmAct::RemoveCalendar(i) => {
                            self.note(format!("removed calendar: {}", self.store.cals[i].name));
                            self.store.remove_calendar(i);
                            if self.store.cals.is_empty() {
                                self.store.add_calendar(tr("Personal"), None);
                            }
                            self.peek = None;
                        }
                        ConfirmAct::QuitUnsaved => {
                            self.lose_changes = true;
                            self.trouble.set(false);
                            self.quitting = true;
                            self.update_keep();
                            return cx.after(|w| w.close());
                        }
                    }
                }
            }
            Id::ConfirmCancel => self.confirm_cancel(),
            Id::Undo => self.undo_last(),
            Id::AlertSnooze(i, mins) => {
                if i < self.alerts.len() {
                    let d = self.alerts.remove(i);
                    self.snooze(d, mins);
                }
            }
            Id::AlertDismiss(i) => {
                if i < self.alerts.len() {
                    self.alerts.remove(i);
                }
            }
            Id::AlertOpen(i) => {
                if i < self.alerts.len() {
                    let d = self.alerts.remove(i);
                    self.open_due(&d);
                }
            }
            Id::Set(k, v) => self.change_setting(k, v, cx),
            Id::SetBack => self.settings_open = false,
            Id::OpenData => {
                let dir = crate::model::data_dir();
                let _ = std::fs::create_dir_all(&dir);
                self.win.open(&dir.display().to_string());
            }
            Id::AllDay(n) if clicks >= 2 => {
                let d = Date::from_days(n);
                self.new_event(Wall { date: d, secs: 0 }, Wall { date: d, secs: 0 }, true, cx);
            }
            Id::AllDay(n) | Id::Grid(n) => {
                self.selected = Date::from_days(n);
                self.peek = None;
            }
            Id::Resize(_) | Id::Scroll | Id::Bar(_) => {}
        }
        cx.repaint();
    }

    pub fn change_setting(&mut self, k: &str, v: &str, cx: &mut Cx) {
        match k {
            "theme" => {
                self.set.theme = v.into();
                self.t = theme_for(&self.set);
                self.win.set_dark(self.t.dark);
                self.edit_shown = None;
            }
            "lang" => {
                self.set.lang = v.into();
                i18n::set(v);
            }
            "first_day" => self.set.first_day = v.into(),
            "clock" => self.set.clock = v.into(),
            "day_start" => {
                self.set.day_start = v.parse::<u32>().unwrap_or(7).min(23);
                self.scroll_to_hour(self.set.day_start as f32);
            }
            "default_reminder" => self.set.default_reminder = v.parse().unwrap_or(-1),
            "week_numbers" => self.set.week_numbers = v == "on",
            "reminder_style" => self.set.reminder_style = v.into(),
            "background" => {
                self.set.background = v == "on";
                self.update_keep();
                if self.set.background && !self.tray && !self.quiet {
                    sys::tray_add(self.win.hwnd, "Plume Calendar");
                    self.tray = true;
                }
            }
            "autostart" => {
                let on = v == "on";
                if sys::set_autostart(on) {
                    self.autostart = on;
                }
                self.note(format!("autostart: {}", sys::autostart()));
            }
            _ => {}
        }
        self.set.save();
        self.store.touch();
        cx.repaint();
    }

    // ───────────────────────── pointer ─────────────────────────

    /// The instant under the pointer in the week / day grid (snapped to 15 minutes), and its day.
    pub fn grid_instant(&self, p: Pt) -> Option<(Date, i64)> {
        let g = &self.geo;
        if g.days.is_empty() || g.col_w <= 0.0 {
            return None;
        }
        let col = (((p.x - g.col_x) / g.col_w).floor() as i64).clamp(0, g.days.len() as i64 - 1) as usize;
        let d = g.days[col];
        let mins = ((p.y - g.grid.y + self.scroll) / g.hour_h * 60.0).clamp(0.0, 24.0 * 60.0);
        let q = ((mins / 15.0).round() as u32 * 15).min(24 * 60);
        let t = if q >= 24 * 60 { tz::day_start(&self.zone(), d.add_days(1)) } else { self.zone().to_utc(Wall { date: d, secs: q * 60 }) };
        Some((d, t))
    }

    /// The day under the pointer in the month grid or the all-day row.
    pub fn day_at(&self, p: Pt) -> Option<Date> {
        let g = &self.geo;
        if let Some(first) = g.month_first
            && g.month.contains(p)
        {
            let col = ((p.x - g.month.x) / g.cell_w).floor().clamp(0.0, 6.0) as i64;
            let row = ((p.y - g.month.y) / g.cell_h).floor().clamp(0.0, g.weeks.max(1) as f32 - 1.0) as i64;
            return Some(first.add_days(row * 7 + col));
        }
        if !g.days.is_empty() && g.col_w > 0.0 {
            let col = (((p.x - g.col_x) / g.col_w).floor() as i64).clamp(0, g.days.len() as i64 - 1) as usize;
            return Some(g.days[col]);
        }
        None
    }

    fn mouse_down(&mut self, p: Pt, clicks: u8, cx: &mut Cx) {
        let id = self.hits.at(p).cloned();
        self.pressed = id.clone();
        if let Some(Id::Bar(k)) = id {
            let (area, content) = self.bars.get(k as usize).copied().unwrap_or_default();
            self.drag_bar = Some((k, area, content));
            cx.capture(true);
            self.pull(p.y);
            return cx.repaint();
        }
        // clicking elsewhere closes the open text field (its value is kept)
        if let Some(f) = self.edit_for
            && !matches!(&id, Some(Id::Field(g)) if *g == f)
        {
            if f == Field::Quick {
                // (its own button adds what is typed)
                if id != Some(Id::QuickAdd) {
                    self.edit_for = None;
                }
            } else {
                self.commit_field();
            }
        }
        let writable = |app: &App, i: usize| app.occs.get(i).is_some_and(|o| !app.store.cals[o.cal].read_only());
        match id {
            Some(Id::Occ(i)) if clicks == 1 => {
                let at0 = self.grid_instant(p).map(|x| x.1).unwrap_or(0);
                self.drag = Drag::Press { occ: i, p0: p, at0 };
            }
            Some(Id::Resize(i)) if writable(self, i) => {
                let end = self.occs[i].end;
                self.drag = Drag::Resize { occ: i, end };
            }
            Some(Id::Grid(_)) if clicks == 1 => {
                if let Some((_, t)) = self.grid_instant(p) {
                    self.drag = Drag::Create { a: t, b: t };
                }
            }
            Some(Id::Grid(_)) => {
                // double click: a new hour there
                if let Some((d, t)) = self.grid_instant(p) {
                    let w = self.zone().to_wall(t);
                    let start = Wall { date: d, secs: w.secs / 1800 * 1800 };
                    let end = Wall::from_naive(start.naive() + 3600);
                    self.new_event(start, end, false, cx);
                }
                self.pressed = None;
            }
            Some(Id::Cell(n) | Id::AllDay(n)) if clicks == 1 => self.drag = Drag::CreateDays { a: n, b: n },
            _ => {}
        }
        cx.capture(true);
        cx.repaint();
    }

    /// The scroll bar being dragged follows the pointer: its middle comes at the height `y`.
    fn pull(&mut self, y: f32) {
        let Some((k, area, content)) = self.drag_bar else { return };
        let max = (content - area.h).max(0.0);
        let thumb = (area.h * area.h / content.max(1.0)).max(36.0);
        let v = ((y - area.y - thumb / 2.0) / (area.h - thumb).max(1.0)).clamp(0.0, 1.0) * max;
        match k {
            0 => self.scroll = v,
            1 => self.agenda_scroll = v,
            2 => self.settings_scroll = v,
            4 => {
                if let Some(s) = self.search.as_mut() {
                    s.scroll = v;
                }
            }
            _ => self.side_scroll = v,
        }
    }

    fn mouse_move(&mut self, p: Pt, cx: &mut Cx) {
        self.pointer = p;
        if self.drag_bar.is_some() {
            self.pull(p.y);
            return cx.repaint();
        }
        match self.drag.clone() {
            Drag::None => {
                let h = self.hits.at(p).cloned();
                if let (Some(Id::MenuItem(k)), Some(m)) = (&h, self.menu.as_mut()) {
                    m.hi = Some(*k);
                }
                if h != self.hover {
                    self.hover = h;
                    cx.repaint();
                }
            }
            Drag::Press { occ, p0, at0 } => {
                if (p.x - p0.x).abs() + (p.y - p0.y).abs() > 5.0 && self.occs.get(occ).is_some_and(|o| !self.store.cals[o.cal].read_only()) {
                    let o = self.occs[occ].clone();
                    let in_grid = matches!(self.view, View::Week | View::Day) && !o.all_day && (o.end - o.start) < DAY && self.geo.grid.contains(p0);
                    self.drag = if in_grid {
                        Drag::Move { occ, grab: at0 - o.start, start: o.start }
                    } else {
                        let z = self.zone();
                        let grab_day = self.day_at(p0).map(|d| d.days()).unwrap_or(0) - tz::date_at(&z, o.start).days();
                        Drag::MoveDays { occ, grab: grab_day, day: tz::date_at(&z, o.start).days() }
                    };
                    self.peek = None;
                    self.mouse_move(p, cx);
                }
            }
            Drag::Create { a, .. } => {
                if let Some((_, t)) = self.grid_instant(p) {
                    self.drag = Drag::Create { a, b: t };
                    cx.repaint();
                }
            }
            Drag::CreateDays { a, .. } => {
                if let Some(d) = self.day_at(p) {
                    self.drag = Drag::CreateDays { a, b: d.days() };
                    cx.repaint();
                }
            }
            Drag::Move { occ, grab, .. } => {
                if let Some((_, t)) = self.grid_instant(p) {
                    // keep 15-minute steps from the original start
                    let o = &self.occs[occ];
                    let raw = t - grab;
                    let steps = ((raw - o.start) as f64 / 900.0).round() as i64;
                    self.drag = Drag::Move { occ, grab, start: o.start + steps * 900 };
                    cx.repaint();
                }
            }
            Drag::MoveDays { occ, grab, .. } => {
                if let Some(d) = self.day_at(p) {
                    self.drag = Drag::MoveDays { occ, grab, day: d.days() - grab };
                    cx.repaint();
                }
            }
            Drag::Resize { occ, .. } => {
                if let Some((_, t)) = self.grid_instant(p) {
                    let start = self.occs[occ].start;
                    self.drag = Drag::Resize { occ, end: t.max(start + 900) };
                    cx.repaint();
                }
            }
        }
    }

    fn mouse_up(&mut self, p: Pt, cx: &mut Cx) {
        cx.capture(false);
        if self.drag_bar.take().is_some() {
            self.pressed = None;
            return cx.repaint();
        }
        let drag = std::mem::replace(&mut self.drag, Drag::None);
        let up = self.hits.at(p).cloned();
        let pressed = self.pressed.take();
        let z = self.zone();
        match drag {
            Drag::Create { a, b } if a != b => {
                let (s, e) = if a < b { (a, b) } else { (b, a) };
                self.new_event(z.to_wall(s), z.to_wall(e), false, cx);
                return;
            }
            Drag::CreateDays { a, b } if a != b => {
                let (s, e) = if a < b { (a, b) } else { (b, a) };
                self.new_event(Wall { date: Date::from_days(s), secs: 0 }, Wall { date: Date::from_days(e), secs: 0 }, true, cx);
                return;
            }
            Drag::Move { occ, start, .. } => {
                if let Some(o) = self.occs.get(occ).cloned() {
                    self.move_occ(occ, start, start + (o.end - o.start), cx);
                }
                return;
            }
            Drag::MoveDays { occ, day, .. } => {
                if let Some(o) = self.occs.get(occ).cloned() {
                    let from = tz::date_at(&z, o.start);
                    let delta = day - from.days();
                    if delta != 0 {
                        // same wall-clock times, other days
                        let ws = z.to_wall(o.start);
                        let we = z.to_wall(o.end);
                        let s = z.to_utc(Wall { date: ws.date.add_days(delta), secs: ws.secs });
                        let e = z.to_utc(Wall { date: we.date.add_days(delta), secs: we.secs });
                        self.move_occ(occ, s, e, cx);
                    }
                }
                return;
            }
            Drag::Resize { occ, end } => {
                if let Some(o) = self.occs.get(occ).cloned() {
                    self.move_occ(occ, o.start, end, cx);
                }
                return;
            }
            _ => {}
        }
        if let (Some(a), Some(b)) = (pressed, up)
            && a == b
        {
            self.act(a, 1, cx);
        }
        cx.repaint();
    }

    fn wheel(&mut self, p: Pt, dy: f32, cx: &mut Cx) {
        if self.editor.is_some() || self.dialog.is_some() || self.scope.is_some() || self.confirm.is_some() {
            return;
        }
        if let Some(s) = self.search.as_mut() {
            // (held within what there is when it is drawn)
            s.scroll = (s.scroll - dy * 72.0).max(0.0);
            return cx.repaint();
        }
        if self.side.contains(p) {
            self.side_scroll = (self.side_scroll - dy * 60.0).max(0.0);
            return cx.repaint();
        }
        if self.settings_open {
            // the menu of languages would stay behind while its row scrolls away
            self.menu = None;
            self.settings_scroll = (self.settings_scroll - dy * 60.0).max(0.0);
        } else {
            match self.view {
                View::Week | View::Day if self.geo.grid.contains(p) || self.geo.allday.contains(p) => {
                    let max = (24.0 * self.geo.hour_h - self.geo.grid.h).max(0.0);
                    self.scroll = (self.scroll - dy * 72.0).clamp(0.0, max);
                }
                View::Agenda => {
                    let max = (self.agenda_h - self.geo.agenda.h).max(0.0);
                    self.agenda_scroll = (self.agenda_scroll - dy * 72.0).clamp(0.0, max);
                }
                View::Month if self.geo.month.contains(p) => self.step(if dy > 0.0 { -1 } else { 1 }),
                _ => {}
            }
        }
        self.peek = None;
        cx.repaint();
    }

    fn key(&mut self, vk: u16, mods: Mods, cx: &mut Cx) {
        let modal = self.modal();
        let plain = !mods.ctrl && !mods.alt;
        // an open menu: the arrows move in it, Enter chooses (Esc closes it, below)
        if let Some(m) = self.menu.as_mut()
            && matches!(vk, 0x26 | 0x28 | 0x24 | 0x23 | 0x0D)
        {
            let last = m.items.len().saturating_sub(1);
            let hi = m.hi.unwrap_or(if vk == 0x26 { last } else { 0 });
            match vk {
                0x26 => m.hi = Some(if m.hi.is_none() { hi } else { hi.saturating_sub(1) }),
                0x28 => m.hi = Some(if m.hi.is_none() { hi } else { (hi + 1).min(last) }),
                0x24 => m.hi = Some(0),
                0x23 => m.hi = Some(last),
                _ => {
                    if m.hi.is_some() {
                        self.act(Id::MenuItem(hi), 1, cx);
                    }
                }
            }
            cx.repaint();
            return;
        }
        match vk {
            0x1B => {
                if self.menu.is_some() {
                    self.menu = None;
                } else if self.scope.is_some() {
                    self.scope = None;
                } else if self.confirm.is_some() {
                    self.confirm_cancel();
                } else if self.dialog.is_some() {
                    self.dialog_cancel();
                } else if self.search.is_some() {
                    self.close_search();
                } else if self.editor.is_some() {
                    self.editor = None;
                    self.edit_for = None;
                } else if self.menu.is_some() || self.peek.is_some() {
                    self.close_overlays();
                } else if self.settings_open {
                    self.settings_open = false;
                }
            }
            _ if modal => {
                // (Tab, and the arrows in a row of choices: the kit's)
                if vk == 0x0D && self.editor.is_some() {
                    self.save_editor(cx);
                } else if vk == 0x0D && self.dialog.is_some() {
                    self.dialog_ok(cx);
                } else if self.search.is_some() && self.search_key(vk, cx) {
                    cx.handled();
                    cx.repaint();
                }
                return;
            }
            0x25 | 0x21 => self.step(-1),
            0x27 | 0x22 => self.step(1),
            0x26 | 0x28 => {
                let down = vk == 0x28;
                match self.view {
                    View::Month => {
                        let d = self.selected.add_days(if down { 7 } else { -7 });
                        self.selected = d;
                        if d.first_of_month() != self.anchor.first_of_month() {
                            self.anchor = d;
                            self.mini = d.first_of_month();
                        }
                    }
                    View::Agenda => {
                        self.agenda_scroll = (self.agenda_scroll + if down { 72.0 } else { -72.0 }).clamp(0.0, (self.agenda_h - self.geo.agenda.h).max(0.0))
                    }
                    _ => self.scroll = (self.scroll + if down { 48.0 } else { -48.0 }).clamp(0.0, (24.0 * self.geo.hour_h - self.geo.grid.h).max(0.0)),
                }
            }
            0x44 if mods.ctrl => {
                if let Some(p) = self.peek.take() {
                    self.copy_occ(p.occ, cx);
                }
            }
            0x54 if plain => self.act(Id::Today, 1, cx),
            0x4D if plain => self.act(Id::Tab(View::Month), 1, cx),
            0x57 if plain => self.act(Id::Tab(View::Week), 1, cx),
            0x44 if plain => self.act(Id::Tab(View::Day), 1, cx),
            0x41 if plain => self.act(Id::Tab(View::Agenda), 1, cx),
            0x4E if plain => self.act(Id::NewEvent, 1, cx),
            0x2E => {
                if let Some(p) = self.peek.take() {
                    self.delete_occ(p.occ, cx);
                }
            }
            0x0D => {
                if let Some(p) = self.peek.take() {
                    self.edit_occ(p.occ, cx);
                }
            }
            0x5A if mods.ctrl => self.undo_last(),
            0x46 if mods.ctrl => self.open_search(cx),
            0x51 if plain => self.open_field(Field::Quick, cx),
            0xBC if mods.ctrl => self.act(Id::Settings, 1, cx),
            _ => return,
        }
        cx.handled();
        cx.repaint();
    }

    fn edit_key(&mut self, vk: u16, mods: Mods, cx: &mut Cx) {
        match (self.edit_for, vk) {
            (Some(Field::Quick), 0x0D) => {
                let text = self.win.edit_text().unwrap_or_else(|| self.quick.clone());
                if self.quick_add(&text, cx) {
                    self.quick.clear();
                    self.win.edit_set_text("");
                }
            }
            (Some(Field::Quick), 0x1B) => {
                self.quick.clear();
                self.close_field(cx);
            }
            (Some(Field::Search), _) => {
                self.search_key(vk, cx);
            }
            (Some(Field::Dialog), 0x0D) => self.dialog_ok(cx),
            (Some(Field::Dialog), 0x1B) => self.dialog_cancel(),
            (Some(_), 0x0D) if self.editor.is_some() => {
                if mods.ctrl {
                    self.save_editor(cx);
                } else {
                    self.commit_field();
                    let next = self.editor.as_ref().and_then(|e| e.next_field(self.edit_for));
                    match next {
                        Some(f) => {
                            self.edit_for = None;
                            self.open_field(f, cx);
                        }
                        None => self.save_editor(cx),
                    }
                }
            }
            (Some(_), 0x09) if self.editor.is_some() => {
                // after the last field, before the first: the other controls of the card (the kit takes Tab)
                self.commit_field();
                let next = self.editor.as_ref().and_then(|e| if mods.shift { e.field_before(self.edit_for) } else { e.next_field(self.edit_for) });
                if let Some(f) = next {
                    self.edit_for = None;
                    self.open_field(f, cx);
                }
            }
            (Some(_), 0x1B) if self.editor.is_some() => self.close_field(cx),
            _ => {}
        }
        cx.repaint();
    }

    /// Text given on the command line or by another launch: .ics files to import, or "open". An address to subscribe
    /// to is only offered in the Subscribe dialog: a subscription makes this PC contact it every hour, the person
    /// says yes first.
    pub fn open_args(&mut self, line: &str, cx: &mut Cx) {
        for arg in crate::split_args(line) {
            match arg_action(&arg) {
                ArgAction::Import(p) => self.import_file(&p, cx),
                ArgAction::AskSubscribe(url) => {
                    self.dialog = Some(Dialog { kind: DlgKind::Subscribe, text: url, error: None });
                    self.edit_for = None;
                    self.open_field(Field::Dialog, cx);
                }
                ArgAction::Nothing => {}
            }
        }
    }

    pub fn tray_tip(&self) -> String {
        "Plume Calendar".into()
    }

    /// A dialog, a card or the search is open over the views.
    pub fn modal(&self) -> bool {
        self.editor.is_some() || self.dialog.is_some() || self.scope.is_some() || self.confirm.is_some() || self.search.is_some()
    }

    /// Everything on the disk, at once.
    fn save_now(&mut self) {
        self.store.retry();
        self.save_reminders();
        self.set.save();
    }

    pub fn shutdown(&mut self) {
        self.save_now();
        if self.tray {
            sys::tray_remove(self.win.hwnd);
        }
        if let Some(p) = self.popup.take() {
            p.close();
        }
    }
}

/// A reminder in the popup: added to the one that is there, else a popup opens with it. Called once the event is over
/// (`Cx::after`): several reminders of one check find the popup that the first one opened.
fn show_popup(main: Window, d: Due) {
    let Some((popup, gfx, t, h24)) = main.with(|h, _| with_app(h).map(|a| (a.popup, a.gfx.clone(), a.t.clone(), a.h24()))).flatten() else { return };
    let mut left = Some(d);
    if let Some(p) = popup {
        p.with(|h, cx| {
            if let Some(pp) = h.as_any().downcast_mut::<popup::Popup>() {
                left = left.take().and_then(|d| pp.add(d, h24, cx));
            }
        });
    }
    // (none, or it was closing)
    if let Some(d) = left
        && let Some(w) = popup::open(main, gfx, t, d, h24)
    {
        main.with(|h, _| {
            if let Some(app) = with_app(h) {
                app.popup = Some(w);
            }
        });
    }
}

/// The weeks of a grid that starts with the week of the 1st and ends with that of the last day.
pub fn weeks_of(month: Date, week_start: u32) -> usize {
    let first = month.first_of_month();
    let last = first.add_months(1).add_days(-1);
    ((last.days() - first.week_start(week_start).days()) / 7 + 1) as usize
}

/// What an argument of the command line or of another launch asks for.
#[derive(Debug, PartialEq)]
pub enum ArgAction {
    /// An .ics file: imported (the person opened it).
    Import(std::path::PathBuf),
    /// A calendar address: the Subscribe dialog, filled in.
    AskSubscribe(String),
    Nothing,
}

pub fn arg_action(arg: &str) -> ArgAction {
    let p = std::path::PathBuf::from(arg);
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ics")) && p.is_file() {
        ArgAction::Import(p)
    } else if arg.starts_with("webcal://") || (arg.starts_with("http") && arg.ends_with(".ics")) {
        ArgAction::AskSubscribe(arg.to_string())
    } else {
        ArgAction::Nothing
    }
}

impl App {
    fn on_event(&mut self, ev: UiEvent, cx: &mut Cx) {
        match ev {
            UiEvent::MouseMove { p, .. } => self.mouse_move(p, cx),
            UiEvent::MouseLeave => {
                if matches!(self.drag, Drag::None) {
                    self.hover = None;
                    cx.repaint();
                }
            }
            UiEvent::MouseDown { p, button: Button::Left, clicks, .. } => {
                self.pointer = p;
                self.mouse_down(p, clicks, cx);
                if clicks >= 2
                    && let Some(id) = self.hits.at(p).cloned()
                    && matches!(id, Id::Occ(_) | Id::AgendaRow(_) | Id::Cell(_) | Id::AllDay(_))
                {
                    self.drag = Drag::None;
                    self.pressed = None;
                    self.act(id, 2, cx);
                }
            }
            UiEvent::MouseUp { p, button: Button::Left, .. } => self.mouse_up(p, cx),
            UiEvent::MouseDown { p, button: Button::Right, .. } => {
                self.pointer = p;
                match self.hits.at(p).cloned() {
                    Some(Id::CalToggle(i) | Id::CalMore(i)) => self.act(Id::CalMore(i), 1, cx),
                    Some(Id::Occ(i) | Id::AgendaRow(i) | Id::Resize(i)) => {
                        // what can be done with an event, without opening it
                        if let Some(o) = self.occs.get(i) {
                            let (r, own) = (OccRef::of(&self.store, o), !self.store.cals[o.cal].read_only());
                            let mut items = vec![(tr("Duplicate").to_string(), MenuAct::CopyOcc(r.clone()))];
                            if own {
                                items.insert(0, (tr("Edit").to_string(), MenuAct::EditOcc(r.clone())));
                                items.push((tr("Delete").to_string(), MenuAct::DeleteOcc(r)));
                            }
                            self.peek = None;
                            self.menu = Some(Menu { items, at: p, checked: Vec::new(), hi: None });
                        }
                        cx.repaint();
                    }
                    _ => {}
                }
            }
            UiEvent::MouseDown { button: Button::Back, .. } => {
                self.step(-1);
                cx.repaint();
            }
            UiEvent::MouseDown { button: Button::Forward, .. } => {
                self.step(1);
                cx.repaint();
            }
            UiEvent::Wheel { p, dy, .. } => self.wheel(p, dy, cx),
            UiEvent::Key { vk, mods, .. } => self.key(vk, mods, cx),
            UiEvent::EditChanged(text) => {
                self.field_changed(text);
                cx.repaint();
            }
            UiEvent::EditKey { vk, mods } => self.edit_key(vk, mods, cx),
            UiEvent::EditBlur => {
                if self.edit_for == Some(Field::Quick) && self.quick.is_empty() {
                    self.edit_for = None;
                    cx.repaint();
                }
            }
            UiEvent::Timer(TICK) => {
                self.check_reminders(cx);
                self.refresh_due(cx);
                cx.repaint();
            }
            UiEvent::Timer(TOAST) => {
                if self.toast.as_ref().is_none_or(|t| t.since.elapsed().as_secs() >= if t.undo { 6 } else { 4 }) {
                    self.toast = None;
                    cx.timer(TOAST, None);
                }
                cx.repaint();
            }
            UiEvent::Opened(text) if text == "quit" => {
                self.quitting = true;
                self.update_keep();
                cx.after(|w| w.close());
            }
            UiEvent::Opened(text) => {
                if text != "--background" {
                    sys::show(self.win.hwnd, true);
                    self.win.bring_to_front();
                }
                self.open_args(&text, cx);
                cx.repaint();
            }
            UiEvent::Close => self.shutdown(),
            UiEvent::EndSession => self.save_now(),
            UiEvent::TaskbarCreated if self.tray => sys::tray_add(self.win.hwnd, &self.tray_tip()),
            UiEvent::SystemTheme => {
                if self.set.theme == "system" {
                    let t = theme_for(&self.set);
                    if t.dark != self.t.dark {
                        self.t = t;
                        self.win.set_dark(self.t.dark);
                        self.edit_shown = None;
                    }
                }
                cx.repaint();
            }
            UiEvent::Resized | UiEvent::Scale | UiEvent::Active(_) => cx.repaint(),
            _ => {}
        }
    }
}

impl Handler for App {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.paint_all(c, cx);
        self.sync_edit();
    }

    fn event(&mut self, ev: UiEvent, cx: &mut Cx) {
        // what the pointer and the keys act on are the events of now, not those of the last image
        self.refresh_occs();
        let tick = matches!(ev, UiEvent::Timer(TICK));
        self.on_event(ev, cx);
        self.look_after(tick, cx);
    }

    fn area(&self, p: Pt) -> Area {
        match self.hits.at(p) {
            Some(Id::Max) => Area::MaxButton,
            Some(Id::Min | Id::Close) => Area::Control,
            // (over the veil of a dialog too, the window can be moved)
            Some(Id::Scrim) if p.y < TITLE_H => Area::Caption,
            Some(_) => Area::Client,
            _ if p.y < TITLE_H => Area::Caption,
            _ => Area::Client,
        }
    }

    fn cursor(&self, p: Pt) -> Cursor {
        match (&self.drag, self.hits.at(p)) {
            (Drag::Resize { .. }, _) | (_, Some(Id::Resize(_))) => Cursor::SizeNS,
            (_, Some(Id::Min | Id::Max | Id::Close | Id::Grid(_) | Id::Cell(_) | Id::AllDay(_) | Id::Scrim | Id::Scroll | Id::Bar(_))) | (_, None) => {
                Cursor::Arrow
            }
            (_, Some(Id::Field(_))) => Cursor::Arrow,
            _ => Cursor::Hand,
        }
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod lang_tests {
    use super::*;

    /// An address from another program is never subscribed to without the person: it is only offered.
    #[test]
    fn addresses_from_outside_are_only_offered() {
        assert_eq!(arg_action("webcal://example.com/club.ics"), ArgAction::AskSubscribe("webcal://example.com/club.ics".into()));
        assert_eq!(arg_action("https://example.com/c.ics"), ArgAction::AskSubscribe("https://example.com/c.ics".into()));
        assert_eq!(arg_action("--background"), ArgAction::Nothing);
        let f = std::env::temp_dir().join(format!("plume-calendar-arg-{}.ics", std::process::id()));
        std::fs::write(&f, "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n").unwrap();
        assert_eq!(arg_action(&f.display().to_string()), ArgAction::Import(f.clone()));
        let _ = std::fs::remove_file(&f);
    }

    /// An open card or its details follow their event when the calendars change under them, and never act on another.
    #[test]
    fn what_is_open_follows_its_event() {
        let one = |uid: &str| Event { uid: uid.into(), start: 0, end: 60, ..Default::default() };
        let dir = std::env::temp_dir().join(format!("plume-calendar-test-follow-{}", std::process::id()));
        let mut s = Store { dir: Some(dir.clone()), ..Default::default() };
        let c = s.add_calendar("A", Some("https://example.com/x.ics".into()));
        s.replace(c, vec![one("a"), one("b")]);
        let mut r = OccRef::of(&s, &Occ { cal: c, ev: 1, start: 0, end: 60, all_day: false, rid: None });
        // the download has one more event before it, then no longer has it
        s.replace(c, vec![one("z"), one("a"), one("b")]);
        assert!(r.follow(&s) && r.ev == 2);
        s.replace(c, vec![one("z"), one("a")]);
        assert!(!r.follow(&s));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A subscription refreshed while the clock was ahead is not stuck until that date.
    #[test]
    fn a_time_to_come_does_not_stop_the_refresh() {
        let now = 1_800_000_000;
        assert!(refresh_is_due(now + 366 * DAY, now) && refresh_is_due(now + 7200, now));
        assert!(refresh_is_due(0, now) && refresh_is_due(now - REFRESH_EVERY, now));
        assert!(!refresh_is_due(now, now) && !refresh_is_due(now + 5, now) && !refresh_is_due(now - 600, now));
        // (what `refresh_due` writes before the download: again in five minutes if it fails)
        let tried = now - REFRESH_EVERY + 300;
        assert!(!refresh_is_due(tried, now + 299) && refresh_is_due(tried, now + 300));
    }

    #[test]
    fn a_month_has_the_weeks_it_needs() {
        let w = |y, m, ws| weeks_of(Date::new(y, m, 15), ws);
        // February 2027 starts on a Monday; November 2026 on a Sunday; August 2026 on a Saturday
        assert_eq!((w(2027, 2, 0), w(2027, 2, 6)), (4, 5));
        assert_eq!((w(2026, 11, 6), w(2026, 11, 0)), (5, 6));
        assert_eq!((w(2026, 8, 6), w(2026, 12, 6)), (6, 5));
    }

    #[test]
    fn every_language_is_offered() {
        let choices = lang_choices();
        assert_eq!(choices.len(), plume_ui::lang::ALL.len() + 1);
        assert_eq!((choices[0].0, lang_index("system")), ("system", 0));
        for (i, (_, code, name)) in plume_ui::lang::ALL.iter().enumerate() {
            assert_eq!(choices[i + 1], (*code, *name));
            // a settings file with that code keeps it, and the list finds it
            let set: crate::settings::Settings = serde_json::from_str(&format!(r#"{{"lang":"{code}"}}"#)).unwrap();
            assert_eq!((set.lang.as_str(), lang_index(&set.lang)), (*code, i + 1));
        }
        // an older file ("en", "fr", "system") still works; an unknown code is System
        assert_eq!((lang_index("en"), lang_index("fr")), (1, 2));
        for unknown in ["", "auto", "xx", "klingon"] {
            assert_eq!(lang_index(unknown), 0, "{unknown}");
        }
    }
}
