//! The main window: tabs, the tool bar, find and replace, the status bar, dialogs and the settings page.

pub mod draw;
mod paint;
mod results;
mod settings_view;

use crate::{
    codec::{self, Encoding, Eol},
    editor::Editor,
    i18n::{fill, tr},
    layout::Measure,
    lines::{self, LineCmd},
    model::{self, Shared},
    pads, registry,
    search::{self, Matcher, Query},
    spell::Speller,
    store::{self, Session, TabInfo, There},
    sys,
    text::{Doc, Kind, Pos, Sel, pos},
    wait::Waited,
};
use plume_ui::{Area, Button, Canvas, Cursor, Cx, EditStyle, Event, Handler, Hits, Mods, PaintCx, Pt, Rect, Window, dialogs};
use std::{
    any::Any,
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    time::Instant,
};

pub const TITLE_H: f32 = plume_ui::parts::TITLE_H;
pub const TOOL_H: f32 = 44.0;
pub const FIND_H: f32 = 44.0;
pub const STATUS_H: f32 = 32.0;
pub const TOAST_SECS: f32 = 4.5;

pub const BLINK: usize = 1;
pub const SAVE: usize = 2;
pub const TOAST: usize = 3;
pub const SPELL: usize = 4;

/// Files bigger than this are not opened (they would not fit in memory comfortably).
pub const MAX_FILE: u64 = 512 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    New,
    Open,
    /// The files opened last, beside Open.
    Recent,
    Save,
    Undo,
    Redo,
    Find,
    Replace,
    /// The commands on whole lines.
    Lines,
    Wrap,
    Pad,
    More,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindPart {
    Case,
    Word,
    Regex,
    /// In every open tab.
    Tabs,
    Prev,
    Next,
    Close,
    Mode,
    One,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Find,
    Replace,
    Goto,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Pos,
    Zoom,
    Eol,
    Enc,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Min,
    Max,
    Close,
    Tab(usize),
    TabClose(usize),
    NewTab,
    Tool(Tool),
    Find(FindPart),
    Field(Field),
    Status(Status),
    Dialog(usize),
    Toggle(&'static str),
    Choice(&'static str, usize),
    Button(&'static str),
    Back,
    Toast,
    Editor,
    Scrim,
    /// A line of the open menu, a click beside it.
    Menu(usize),
    MenuShut,
    Scrollbar,
    /// The results in every tab: a row of the list, what is between them, the scroll bar.
    Found(usize),
    Results,
    ResultsBar,
}

/// The open menu of the window.
pub struct Menu {
    /// What opened it (it stays lit).
    pub of: Hit,
    pub at: Pt,
    pub items: Vec<sys::Item>,
    /// The line the pointer or the arrow keys are on.
    pub sel: Option<usize>,
}

/// The commands of the menus: "…" (1 to 13), the lines (`LINE_CMDS`), the encoding (100, 200), the line endings (300), the languages
/// (`settings_view::LANG_MENU`), the recent files.
const RECENT_MENU: u32 = 500;
const REOPEN: u32 = 598;
const FORGET_RECENT: u32 = 599;
/// The menu "Lines": its commands (from `LINES_MENU` on) and their shortcuts, a separator before those marked.
const LINES_MENU: u32 = 40;
const LINE_CMDS: [(LineCmd, &str, &str, bool); 9] = [
    (LineCmd::Duplicate, "Duplicate", "Ctrl+D", false),
    (LineCmd::Delete, "Delete the line", "Ctrl+Shift+K", false),
    (LineCmd::Join, "Join the lines", "Ctrl+J", false),
    (LineCmd::SortUp, "Sort A to Z", "", true),
    (LineCmd::SortDown, "Sort Z to A", "", false),
    (LineCmd::Unique, "Remove repeated lines", "", false),
    (LineCmd::Trim, "Remove spaces at line ends", "", false),
    (LineCmd::Upper, "UPPER CASE", "Ctrl+Shift+U", true),
    (LineCmd::Lower, "lower case", "Ctrl+U", false),
];
/// The menu of a right click in the text: the words that could have been meant, then the commands.
const MEANT: u32 = 80;
const LEARN: u32 = 90;
const IGNORE: u32 = 91;
const CUT: u32 = 92;
const COPY: u32 = 93;
const PASTE: u32 = 94;
const SELECT_ALL: u32 = 95;
/// "Move up" and "Move down", in the same menu.
const MOVE_UP: u32 = 60;
const MOVE_DOWN: u32 = 61;

/// Words are counted up to this many characters, at once up to the second number (else a moment after typing stops).
const WORDS_MAX: usize = 5_000_000;
const WORDS_NOW: usize = 50_000;

#[derive(Clone, Debug, PartialEq)]
pub enum DialogKind {
    /// Close a tab with changes: don't save, cancel, save.
    SaveChanges(u64),
    /// Some characters do not fit ANSI: save anyway, cancel, save as UTF-8. The flag: close the tab after.
    Ansi(u64, bool),
    /// Another program changed the file since the tab read it: save mine, cancel, reload (mine goes to a new
    /// tab). The flag: close the tab after saving.
    Changed(u64, bool),
    /// The file was deleted or moved since the tab read it: cancel, save (it is made again).
    Gone(u64, bool),
    /// The file had bytes not valid in its encoding when read (shown as U+FFFD): save anyway, cancel. The flag:
    /// close the tab after saving.
    Lossy(u64, bool),
    Goto,
    /// Closing, but texts not saved could not be kept on the disk: close anyway, cancel.
    Unkept,
}

pub struct Dialog {
    pub kind: DialogKind,
    pub title: String,
    pub text: String,
    /// Label and kind (0 secondary, 1 primary, 2 red), the primary on the right.
    pub buttons: Vec<(String, u8)>,
}

pub struct Tab {
    pub id: u64,
    pub path: Option<PathBuf>,
    pub enc: Encoding,
    pub eol: Eol,
    pub ed: Editor,
    pub number: u32,
    /// The text version last written to the backup (u64::MAX: none written).
    pub backed: u64,
    /// UTF-16 written with a byte order mark (a file without one is written back without one).
    pub bom: bool,
    /// The file mixed line endings: which line had which, written back as they were.
    pub lines: Option<codec::LineMap>,
    /// The file as this tab last read or wrote it; None: nothing known (a new file, a tab from an old session).
    pub disk: Option<store::Stamp>,
    /// The file had bytes not valid in its encoding when this tab read it: writing the text over it loses them,
    /// so saving asks first.
    pub lossy: bool,
    /// How many words, and the version of the text they were counted in.
    pub words: Option<(u64, usize)>,
    /// The file was not there when the tab was opened with its name: if one is there at the first save, somebody else
    /// made it, and it is not written over without asking.
    pub fresh: bool,
}

impl Tab {
    pub fn name(&self) -> String {
        match &self.path {
            Some(p) => p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string()),
            None if self.number > 1 => fill(tr("Untitled {n}"), &[&self.number.to_string()]),
            None => tr("Untitled").to_string(),
        }
    }
    pub fn dirty(&self) -> bool {
        self.ed.doc.dirty()
    }
    /// An empty new tab nobody typed in: an opened file takes its place.
    pub fn pristine(&self) -> bool {
        self.path.is_none() && self.ed.doc.is_empty() && !self.ed.doc.can_undo()
    }
}

/// Find and replace.
#[derive(Default)]
pub struct Find {
    pub open: bool,
    pub replace: bool,
    pub q: Query,
    pub with: String,
    pub matcher: Option<Result<Matcher, String>>,
    /// (matches, which one is selected), computed for `count_key`.
    pub count: Option<(usize, usize)>,
    pub count_key: (u64, u64, Pos),
    /// Where the search started (typing in the field searches again from there), and in which tab.
    pub origin: Pos,
    pub origin_tab: u64,
    /// In every open tab, with the list of the results.
    pub all: bool,
    pub results: results::Results,
}

impl Find {
    /// Where a search typed now starts in the tab `id`: where it started, or the caret if that was in another tab.
    fn start_in(&mut self, id: u64, doc: &Doc) -> Pos {
        if self.origin_tab != id {
            (self.origin_tab, self.origin) = (id, doc.sel.start());
        }
        doc.clamp(self.origin)
    }
}

/// Whether a file holds sentences (its spelling is worth checking), not code or settings: a note, .txt, .md.
pub fn is_prose(path: Option<&Path>) -> bool {
    let ext = path.map(|p| p.extension().unwrap_or_default().to_string_lossy().to_lowercase());
    ext.is_none_or(|e| matches!(e.as_str(), "" | "txt" | "text" | "md" | "markdown"))
}

/// What "Save as" (or the answer to a question about its file) changed in a tab, put back if nothing was written in the end.
struct Renamed {
    id: u64,
    path: Option<PathBuf>,
    number: u32,
    disk: Option<store::Stamp>,
    lossy: bool,
    fresh: bool,
}

pub struct App {
    pub win: Window,
    pub sh: Rc<RefCell<Shared>>,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub measure: Rc<Measure>,
    pub hits: Hits<Hit>,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub find: Find,
    /// The field being typed in, the one shown, and their rectangles.
    pub field: Option<Field>,
    pub field_shown: Option<Field>,
    pub field_focus: bool,
    pub field_rects: Vec<(Field, Rect)>,
    pub goto_text: String,
    pub dialog: Option<Dialog>,
    pub settings: bool,
    pub settings_scroll: f32,
    pub settings_h: f32,
    /// The height the settings show at once.
    pub settings_view: f32,
    pub toast: Option<(String, Instant)>,
    pub menu: Option<Menu>,
    /// F6 (or Tab out of the search): Tab goes from control to control instead of writing in the text.
    pub on_controls: bool,
    /// The width the number of results takes in the search field.
    pub count_w: f32,
    /// The scroll bar of the settings is dragged: where in its thumb.
    pub drag: Option<f32>,
    /// The files whose tab was closed, the last one at the end.
    pub closed: Vec<PathBuf>,
    /// The recent files changed: the settings are written with the list of tabs.
    settings_dirty: bool,
    /// The widths of the words on the tool bar, measured once.
    pub widths: std::collections::HashMap<&'static str, f32>,
    pub next_id: u64,
    /// Replacing Windows Notepad: on, and waiting for Windows' answer.
    pub default_on: bool,
    /// Windows starts a Plume Notepad from a folder the person can change (versions 1.9.0 and before): the
    /// switch says so, and turning it on puts it in the protected folder.
    pub default_unprotected: bool,
    pub default_busy: bool,
    pub session_saved: Option<Session>,
    pub last_title: String,
    /// Said when the window is first shown (the tabs could not all be brought back as they were).
    pub restore_note: Option<String>,
    /// Unsaved tabs whose backup could not be read at start (held by another program): kept in the session as
    /// they were, so they come back at the next start; their backups are never swept nor written over.
    pub held: Vec<TabInfo>,
    /// "Save all" under way: the tabs already done (a tab that asks a question waits for its answer, then the
    /// next one is saved).
    pub save_all: Option<Vec<u64>>,
    /// "Save as" under way, or a save after a question about the file.
    renamed: Option<Renamed>,
    /// The texts not saved could not be kept on the disk: said once, tried again.
    unkept: bool,
    /// "Close anyway": they are let go.
    let_go: bool,
    /// Windows' dictionaries, opened a moment after the first text is shown.
    pub speller: Option<Rc<RefCell<Speller>>>,
    pub spell_armed: bool,
    /// The wrong word of the menu, where it is, and what could have been meant.
    meant: Option<(Pos, Pos, Vec<String>)>,
    /// The programs that wait for the file of a tab to be closed.
    pub waits: Vec<Waited>,
    /// The drives and servers whose files are being looked at, in the background.
    looking: Vec<PathBuf>,
    /// A big text: its tab, and how long after a change it is written (`model::save_delay`).
    slow: Option<(u64, u32)>,
}

pub fn with_app(h: &mut dyn Handler) -> Option<&mut App> {
    h.as_any().downcast_mut::<App>()
}

/// Reads a file for a tab, and what the file was when read. Err: what went wrong, for the user.
pub fn read_file(path: &Path) -> Result<(codec::Decoded, Option<store::Stamp>), String> {
    let (bytes, stamp) = read_bytes(path)?;
    Ok((codec::decode(&bytes), stamp))
}

/// The bytes of a file for a tab (never more than MAX_FILE), and what the file was when read.
fn read_bytes(path: &Path) -> Result<(Vec<u8>, Option<store::Stamp>), String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.is_dir() {
        return Err(tr("This is a folder").to_string());
    }
    if meta.len() > MAX_FILE {
        return Err(tr("The file is too big (more than 512 MB)").to_string());
    }
    // taken before reading: a change while it is read makes the stamp older, so the next look asks (never the
    // other way round)
    let stamp = store::stamp(path);
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok((bytes, stamp))
}

/// Said when a file is read with bytes not valid in its encoding.
fn lossy_note(enc: Encoding) -> String {
    fill(tr("Some bytes are not valid {enc}: they show as \u{FFFD}"), &[&enc.label()])
}

/// What another program did to a tab's file since the tab read or wrote it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnDisk {
    /// Nothing (or nothing known).
    Same,
    Changed,
    Gone,
}

impl App {
    pub fn new(win: Window, sh: Rc<RefCell<Shared>>) -> App {
        let measure = {
            let s = sh.borrow();
            Rc::new(Measure::new(&s.gfx.dw, s.gfx.fonts_for(&Self::family(&s)), &Self::family(&s), 14.0 * s.set.zoom))
        };
        let mut app = App {
            win,
            sh,
            tabs: Vec::new(),
            active: 0,
            measure,
            hits: Hits::default(),
            hover: None,
            pressed: None,
            find: Find::default(),
            field: None,
            field_shown: None,
            field_focus: false,
            field_rects: Vec::new(),
            goto_text: String::new(),
            dialog: None,
            settings: false,
            settings_scroll: 0.0,
            settings_h: 0.0,
            settings_view: 0.0,
            toast: None,
            menu: None,
            on_controls: false,
            count_w: 0.0,
            drag: None,
            closed: Vec::new(),
            settings_dirty: false,
            widths: std::collections::HashMap::new(),
            next_id: 1,
            default_on: false,
            default_unprotected: false,
            default_busy: false,
            session_saved: None,
            last_title: String::new(),
            restore_note: None,
            held: Vec::new(),
            save_all: None,
            renamed: None,
            unkept: false,
            let_go: false,
            speller: None,
            spell_armed: false,
            meant: None,
            waits: Vec::new(),
            looking: Vec::new(),
            slow: None,
        };
        app.restore();
        if app.tabs.is_empty() {
            app.new_tab();
        }
        app.read_default();
        if app.default_unprotected && app.restore_note.is_none() {
            app.restore_note = Some(
                tr("Windows starts Plume Notepad from a folder your account can change. Turn this on to move it to a protected folder (an administrator's permission is asked).")
                    .to_string(),
            );
        }
        app
    }

    /// What Windows starts in place of notepad.exe, for the switch.
    pub fn read_default(&mut self) {
        let r = registry::replacement(&registry::read_ifeo(&model::machine_root()), crate::protect::protected_exe().as_deref());
        self.default_on = r == registry::Replacement::On;
        self.default_unprotected = r == registry::Replacement::Unprotected;
    }

    fn family(s: &Shared) -> String {
        if s.set.font == "sans" { s.gfx.ui_font.to_string() } else { model::mono_font(&s.gfx).to_string() }
    }

    pub fn theme(&self) -> plume_ui::Theme {
        self.sh.borrow().theme.clone()
    }

    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active.min(self.tabs.len() - 1)]
    }
    pub fn tab_mut(&mut self) -> &mut Tab {
        let i = self.active.min(self.tabs.len() - 1);
        &mut self.tabs[i]
    }
    pub fn ed(&mut self) -> &mut Editor {
        &mut self.tab_mut().ed
    }

    pub fn say(&mut self, text: impl Into<String>, cx: &mut Cx) {
        let text = text.into();
        plume_ui::access::say(self.win.hwnd, &text);
        self.sh.borrow_mut().note(format!("toast: {text}"));
        self.toast = Some((text, Instant::now()));
        cx.timer(TOAST, Some(50));
        cx.repaint();
    }

    fn make_editor(&self, doc: Doc) -> Editor {
        let s = self.sh.borrow();
        let mut ed = Editor::new(doc, self.measure.clone());
        ed.wrap = s.set.wrap;
        ed.numbers = s.set.numbers;
        ed
    }

    // ---- tabs and files ----

    fn restore(&mut self) {
        let dir = self.sh.borrow().dir.clone();
        let restored = store::open_session(&dir);
        let session = restored.session.clone();
        let mut keep = Vec::new();
        // the drives and servers that do not answer: asked once
        let mut dead: Vec<PathBuf> = Vec::new();
        let mut away = 0;
        for info in &session.tabs {
            let there = info.path.as_deref().map_or(There::No, |p| {
                let root = p.ancestors().last().unwrap_or(p);
                if dead.iter().any(|d| d == root) {
                    return There::Unknown;
                }
                let t = store::there_within(p, 3000);
                if t == There::Unknown && store::there_within(root, 1000) != There::Yes {
                    dead.push(root.to_path_buf());
                }
                t
            });
            // the file as it is now: its text (a saved tab), its line endings and its stamp
            let mut file = info.path.as_ref().filter(|_| there == There::Yes).and_then(|p| read_file(p).ok());
            // a saved tab is its file: read the way the tab read it ("Reopen as") while the file is still as it was
            // then, else as it is found now (another program may have rewritten it while Plume Notepad was closed)
            if !info.unsaved
                && let (Some(p), Some((d, now))) = (&info.path, &mut file)
                && d.enc != info.enc
                && now.is_some()
                && *now == info.disk
                && let Ok(bytes) = std::fs::read(p)
            {
                *d = codec::decode_as(&bytes, info.enc);
            }
            // and saved as it is: its encoding and line endings, not the ones the session remembered
            let (enc, eol, bom) = match &file {
                Some((d, _)) if !info.unsaved => (d.enc, d.eol, d.bom),
                _ => (info.enc, info.eol, !info.no_bom),
            };
            // the file has bytes not valid in the encoding the tab saves in: saving asks first, as after an open. (A text
            // not saved remembers it: the file may have been read, or be written, in another encoding than the one guessed)
            let lossy = info.unsaved && info.lossy || file.as_ref().is_some_and(|(d, _)| d.lossy && d.enc == enc);
            let (lines, now) = file.as_ref().map_or((None, None), |(d, s)| (d.lines.clone(), *s));
            // a tab not saved yet keeps the stamp of the file it was compared with: a change made while Plume
            // Notepad was closed is asked about at the next save (an old session has none: the file as it is now)
            let disk = if info.fresh && info.unsaved {
                None
            } else if info.unsaved {
                info.disk.or(now)
            } else {
                now
            };
            let backup = if info.unsaved { store::read_backup(&dir, info.id) } else { None };
            if info.unsaved && backup.is_none() && store::backup_path(&dir, info.id).exists() {
                // a backup there but unreadable right now: never swept, never replaced by the file's text, its id
                // never given to another tab; the tab stays listed and comes back at the next start
                keep.push(info.id);
                self.held.push(info.clone());
                self.next_id = self.next_id.max(info.id.saturating_add(1));
                self.sh.borrow_mut().note(format!("backup {} held by another program: kept for the next start", info.id));
                continue;
            }
            let text = if info.unsaved { backup.or_else(|| file.map(|(d, _)| d.text)) } else { file.map(|(d, _)| d.text) };
            let Some(text) = text else {
                // a file that is gone: its tab goes too. One that cannot be read now (its drive is not there): the tab
                // stays in the list and comes back with it
                if there != There::No && info.away < store::AWAY_MAX {
                    keep.push(info.id);
                    self.held.push(TabInfo { away: info.away + 1, ..info.clone() });
                    self.next_id = self.next_id.max(info.id.saturating_add(1));
                    self.sh.borrow_mut().note(format!("not reached, kept for the next start: tab {}", info.id));
                    away += 1;
                }
                continue;
            };
            let mut doc = Doc::new(&text);
            if info.unsaved {
                doc.mark_unsaved();
            }
            doc.sel = Sel::at(doc.clamp(pos(info.caret.0, info.caret.1)));
            let mut ed = self.make_editor(doc);
            ed.top = info.top;
            keep.push(info.id);
            self.tabs.push(Tab {
                id: info.id,
                path: info.path.clone(),
                enc,
                eol,
                ed,
                number: info.number,
                backed: u64::MAX,
                bom,
                lines,
                disk,
                lossy,
                words: None,
                fresh: info.fresh && info.unsaved,
            });
            self.next_id = self.next_id.max(info.id + 1);
        }
        // the list of tabs was lost: every backup comes back as an unsaved tab
        for &id in &restored.orphans {
            self.next_id = self.next_id.max(id.saturating_add(1));
            if keep.contains(&id) {
                continue;
            }
            let Some(text) = store::read_backup(&dir, id) else {
                // (held by another program: it stays listed and comes back at the next start)
                keep.push(id);
                self.held.push(TabInfo { id, unsaved: true, ..Default::default() });
                continue;
            };
            let mut doc = Doc::new(&text);
            doc.mark_unsaved();
            let ed = self.make_editor(doc);
            let used: Vec<u32> = self.tabs.iter().filter(|t| t.path.is_none()).map(|t| t.number).collect();
            let number = (1..).find(|n| !used.contains(n)).unwrap_or(1);
            keep.push(id);
            self.tabs.push(Tab {
                id,
                path: None,
                enc: Encoding::Utf8,
                eol: Eol::Crlf,
                ed,
                number,
                backed: u64::MAX,
                bom: true,
                lines: None,
                disk: None,
                lossy: false,
                words: None,
                fresh: false,
            });
        }
        if away > 0 {
            self.restore_note = Some(tr("Files on a drive or a server that isn't there now: their tabs come back when it is.").to_string());
        }
        if restored.lost {
            let n = restored.orphans.len();
            self.sh.borrow_mut().note(format!("session.json lost (unreadable or not there): {n} backups reopened"));
            self.restore_note = Some(tr("Your list of open tabs couldn't be read. Unsaved texts were reopened.").to_string());
        }
        store::end_restore(&dir, &keep, &restored);
        // (some tabs may not be back: the one that was in front, by its number)
        let front = session.tabs.get(session.active).and_then(|a| self.tabs.iter().position(|t| t.id == a.id));
        self.active = front.unwrap_or(session.active.min(self.tabs.len().saturating_sub(1)));
        // lost: the new list is written at the first save, beside the copy kept aside
        self.session_saved = if restored.lost { None } else { Some(session) };
    }

    pub fn new_tab(&mut self) {
        let used: Vec<u32> = self.tabs.iter().filter(|t| t.path.is_none()).map(|t| t.number).collect();
        let number = (1..).find(|n| !used.contains(n)).unwrap_or(1);
        let ed = self.make_editor(Doc::default());
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(Tab {
            id,
            path: None,
            enc: Encoding::Utf8,
            eol: Eol::Crlf,
            ed,
            number,
            backed: u64::MAX,
            bom: true,
            lines: None,
            disk: None,
            lossy: false,
            words: None,
            fresh: false,
        });
        self.active = self.tabs.len() - 1;
    }

    /// The tab that shows this file.
    fn tab_of(&self, path: &Path) -> Option<usize> {
        self.tabs.iter().position(|t| t.path.as_deref().is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(path.as_os_str())))
    }

    /// A program waits until this file, just opened, is closed (`name`: of `wait::Waited`).
    pub fn wait_for(&mut self, name: &str, path: &Path) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let tab = self.tab_of(&path).map(|i| self.tabs[i].id);
        // (it could not be opened: closed at once)
        if let (Some(w), Some(_)) = (Waited::new(name, tab.unwrap_or(0)), tab) {
            self.waits.push(w);
        }
    }

    /// Opens a file in a tab (or goes to its tab). A file that does not exist yet opens empty: it is created when
    /// saved, like Windows Notepad does from the command line.
    pub fn open_path(&mut self, path: &Path, cx: &mut Cx) -> bool {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        if let Some(i) = self.tab_of(&path) {
            self.active = i;
            cx.repaint();
            return true;
        }
        // (only a file Windows says is not there is new: a drive or a server that does not answer is an error)
        let fresh = store::there(&path) == There::No;
        let (doc, enc, eol, bom, lines, disk, lossy) = if fresh {
            self.say(fill(tr("{name} will be created when you save"), &[&path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()]), cx);
            (Doc::default(), Encoding::Utf8, Eol::Crlf, true, None, None, false)
        } else {
            match read_file(&path) {
                Ok((d, stamp)) => {
                    if d.lossy {
                        self.say(lossy_note(d.enc), cx);
                    }
                    (Doc::new(&d.text), d.enc, d.eol, d.bom, d.lines, stamp, d.lossy)
                }
                Err(e) => {
                    self.say(fill(tr("Couldn't open the file: {e}"), &[&e]), cx);
                    return false;
                }
            }
        };
        let ed = self.make_editor(doc);
        let id = self.next_id;
        self.next_id += 1;
        let tab = Tab { id, path: Some(path), enc, eol, ed, number: 0, backed: u64::MAX, bom, lines, disk, lossy, words: None, fresh };
        if self.tabs.get(self.active).is_some_and(|t| t.pristine()) {
            self.tabs[self.active] = tab;
        } else {
            self.tabs.push(tab);
            self.active = self.tabs.len() - 1;
        }
        self.sh.borrow_mut().note(format!("opened {}", self.tab().name()));
        self.used();
        self.touch(cx);
        true
    }

    /// The file of the active tab is the last one used.
    fn used(&mut self) {
        let Some(path) = self.tab().path.clone() else { return };
        let mut s = self.sh.borrow_mut();
        // (written a moment later, with the list of tabs: opening a file waits for nothing)
        if path.exists() && s.set.used(&path) {
            self.settings_dirty = true;
        }
    }

    /// The list of the files opened last, under the arrow beside Open.
    pub fn recent_items(&self) -> Vec<sys::Item> {
        let s = self.sh.borrow();
        let open = |p: &Path| self.tabs.iter().any(|t| t.path.as_deref().is_some_and(|q| q.as_os_str().eq_ignore_ascii_case(p.as_os_str())));
        let mut items: Vec<sys::Item> = s
            .set
            .recent
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let name = p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().to_string());
                // its folder, by its last name: enough to tell two files of the same name apart
                let folder = p.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let short = |s: &str, n: usize| if s.chars().count() > n { s.chars().take(n).collect::<String>() + "…" } else { s.to_string() };
                let mut it = sys::item(RECENT_MENU + i as u32, format!("{}\t{}", short(&name, 48), short(&folder, 24)));
                it.checked = open(p);
                it
            })
            .collect();
        if items.is_empty() {
            let mut none = sys::item(RECENT_MENU + 90, tr("No recent files"));
            none.disabled = true;
            items.push(none);
        }
        items.push(sys::sep());
        let mut back = sys::item(REOPEN, format!("{}\tCtrl+Shift+T", tr("Reopen the closed tab")));
        back.disabled = self.closed.is_empty();
        items.push(back);
        if !s.set.recent.is_empty() {
            items.push(sys::item(FORGET_RECENT, tr("Clear this list")));
        }
        items
    }

    /// Ctrl+Shift+T: the file of the tab closed last, opened again.
    pub fn reopen_closed(&mut self, cx: &mut Cx) {
        while let Some(p) = self.closed.pop() {
            if p.exists() {
                self.open_path(&p, cx);
                return;
            }
        }
    }

    fn open_recent(&mut self, i: usize, cx: &mut Cx) {
        let Some(p) = self.sh.borrow().set.recent.get(i).cloned() else { return };
        if p.exists() {
            self.open_path(&p, cx);
        } else {
            self.change_setting(|s| s.recent.retain(|q| *q != p), cx);
            self.say(tr("The file is gone"), cx);
        }
    }

    /// Counts the words of the tab again if its text changed: at once in a short one, else only when `rest` says that
    /// typing stopped.
    pub fn count_words(&mut self, rest: bool) {
        let t = self.tab_mut();
        let v = t.ed.doc.version;
        if t.words.is_none_or(|w| w.0 != v) && (rest || t.ed.doc.chars() <= WORDS_NOW) {
            t.words = t.ed.doc.words(WORDS_MAX).map(|n| (v, n));
        }
    }

    pub fn open_dialog(&mut self, cx: &mut Cx) {
        cx.after(move |w| {
            let files = dialogs::pick_files(w.hwnd, tr("Open"));
            if files.is_empty() {
                return;
            }
            w.with(|h, cx| {
                if let Some(a) = with_app(h) {
                    for f in files {
                        a.open_path(&f, cx);
                    }
                }
            });
        });
    }

    /// Writes the tab to its file. False if it needs a name, or the user must choose (ANSI), or it failed.
    pub fn save_tab(&mut self, i: usize, force_ansi: bool, then_close: bool, cx: &mut Cx) -> bool {
        let Some(tab) = self.tabs.get(i) else { return false };
        let Some(path) = tab.path.clone() else {
            self.save_as(i, then_close, cx);
            return false;
        };
        // another program changed or removed the file since this tab read it: never written over without asking
        let on_disk = Self::on_disk(&path, tab.disk, tab.fresh);
        if on_disk != OnDisk::Same {
            let (id, name) = (tab.id, tab.name());
            self.active = i;
            self.dialog = Some(if on_disk == OnDisk::Changed {
                Dialog {
                    kind: DialogKind::Changed(id, then_close),
                    title: tr("The file was changed").into(),
                    text: fill(
                        tr(
                            "Another program changed {name} after you opened it. Save mine: your text replaces the file. Reload: the file's text comes back here, and yours moves to a new tab.",
                        ),
                        &[&name],
                    ),
                    buttons: vec![(tr("Save mine").into(), 2), (tr("Cancel").into(), 0), (tr("Reload").into(), 1)],
                }
            } else {
                Dialog {
                    kind: DialogKind::Gone(id, then_close),
                    title: tr("The file is gone").into(),
                    text: fill(tr("{name} was deleted or moved by another program. Save it to create it again with your text."), &[&name]),
                    buttons: vec![(tr("Cancel").into(), 0), (tr("Save").into(), 1)],
                }
            });
            self.sh.borrow_mut().note(format!("on disk: {on_disk:?} {}", path.display()));
            cx.repaint();
            return false;
        }
        let (bytes, lossy) = codec::encode_with(&tab.ed.doc.text(), tab.enc, tab.eol, tab.bom, tab.lines.as_ref());
        if lossy && !force_ansi {
            let id = tab.id;
            self.dialog = Some(Dialog {
                kind: DialogKind::Ansi(id, then_close),
                title: tr("Some characters can't be saved in ANSI").into(),
                text: tr("They would become \"?\". Save in UTF-8 instead?").into(),
                buttons: vec![(tr("Save anyway").into(), 0), (tr("Cancel").into(), 0), (tr("Save as UTF-8").into(), 1)],
            });
            cx.repaint();
            return false;
        }
        // the file had bytes not valid in its encoding (shown as U+FFFD, or a lone last byte of UTF-16): written
        // over, they are gone for good, so asked first as above (an ANSI file already asked: "?" in their place)
        if tab.lossy && !force_ansi {
            let (id, enc) = (tab.id, tab.enc);
            self.active = i;
            self.dialog = Some(Dialog {
                kind: DialogKind::Lossy(id, then_close),
                title: tr("Some bytes would be lost").into(),
                text: format!("{} {}", lossy_note(enc), tr("Saving loses them for good. Save anyway?")),
                buttons: vec![(tr("Save anyway").into(), 2), (tr("Cancel").into(), 1)],
            });
            cx.repaint();
            return false;
        }
        if let Err(e) = store::save_file(&path, &bytes) {
            self.say(fill(tr("Couldn't save: {e}"), &[&e.to_string()]), cx);
            return false;
        }
        let dir = self.sh.borrow().dir.clone();
        let tab = &mut self.tabs[i];
        tab.ed.doc.mark_saved();
        tab.disk = store::stamp(&path);
        tab.fresh = false;
        self.renamed = None;
        // the file now holds exactly what the text gives
        tab.lossy = false;
        store::drop_backup(&dir, tab.id);
        tab.backed = u64::MAX;
        let note = format!("saved {} ({}, {})", path.display(), tab.enc.key(), tab.eol.key());
        self.sh.borrow_mut().note(note);
        self.active = i;
        self.used();
        self.touch(cx);
        if then_close {
            self.remove_tab(i, cx);
        }
        true
    }

    pub fn save_as(&mut self, i: usize, then_close: bool, cx: &mut Cx) {
        let name = self.tabs[i].path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Untitled.txt".into());
        let id = self.tabs[i].id;
        cx.after(move |w| {
            let kinds = [(tr("Text files"), "*.txt"), (tr("All files"), "*.*")];
            let Some(path) = dialogs::save_as(w.hwnd, tr("Save as"), &name, "txt", &kinds) else { return };
            w.with(|h, cx| {
                if let Some(a) = with_app(h)
                    && let Some(i) = a.tabs.iter().position(|t| t.id == id)
                {
                    a.save_to(i, path, then_close, cx);
                }
            });
        });
    }

    /// Save as: the tab takes the new path and is written there. If it is not in the end (a full disk, "Cancel" in a
    /// question), the tab keeps the name it had.
    pub fn save_to(&mut self, i: usize, path: PathBuf, then_close: bool, cx: &mut Cx) -> bool {
        self.renamed = None;
        self.remember(i);
        // another file: the one read (with its bytes not valid) stays as it is, nothing is lost by saving
        if !self.tabs[i].path.as_deref().is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(path.as_os_str())) {
            self.tabs[i].lossy = false;
        }
        self.tabs[i].path = Some(path);
        self.tabs[i].number = 0;
        // the place was just chosen (Windows asked before replacing a file there): nothing to compare with
        self.tabs[i].disk = None;
        self.tabs[i].fresh = false;
        let saved = self.save_tab(i, false, then_close, cx);
        self.settle_name();
        saved
    }

    /// What tab `i` is before a save changes it (the first time: a save may ask several questions).
    fn remember(&mut self, i: usize) {
        let t = &self.tabs[i];
        if self.renamed.is_none() {
            self.renamed = Some(Renamed { id: t.id, path: t.path.clone(), number: t.number, disk: t.disk, lossy: t.lossy, fresh: t.fresh });
        }
    }

    /// The save ended (no question is left to answer): not written, the tab is again the file it was.
    fn settle_name(&mut self) {
        if self.dialog.is_some() {
            return;
        }
        if let Some(r) = self.renamed.take()
            && let Some(t) = self.tabs.iter_mut().find(|t| t.id == r.id)
        {
            (t.path, t.number, t.disk, t.lossy, t.fresh) = (r.path, r.number, r.disk, r.lossy, r.fresh);
        }
    }

    /// The program ends on a question nobody answered: nothing was written, so the tab is remembered as it was before.
    fn leave_question(&mut self) {
        self.dialog = None;
        self.settle_name();
    }

    /// What became of a tab's file since the tab read or wrote it (`was`, `fresh`: the tab's own).
    fn on_disk(path: &Path, was: Option<store::Stamp>, fresh: bool) -> OnDisk {
        if fresh {
            return if path.exists() { OnDisk::Changed } else { OnDisk::Same };
        }
        let Some(was) = was else { return OnDisk::Same };
        match store::stamp(path) {
            Some(now) if now == was => OnDisk::Same,
            Some(_) => OnDisk::Changed,
            None if !path.exists() => OnDisk::Gone,
            // there but its date cannot be read: the save itself will say what is wrong
            None => OnDisk::Same,
        }
    }

    /// The tab shows its file as it is on disk now. Its text before stays in the undo history (Ctrl+Z).
    /// Ok(true): the file has bytes not valid in its encoding (shown as U+FFFD).
    fn reload(&mut self, i: usize) -> Result<bool, String> {
        let Some(path) = self.tabs.get(i).and_then(|t| t.path.clone()) else { return Ok(false) };
        let (d, stamp) = read_file(&path)?;
        let t = &mut self.tabs[i];
        t.ed.doc.set_text(&d.text);
        t.ed.doc.mark_saved();
        t.enc = d.enc;
        t.eol = d.eol;
        t.bom = d.bom;
        t.lines = d.lines;
        t.disk = stamp;
        t.fresh = false;
        t.lossy = d.lossy;
        t.ed.ensure_visible();
        // (read again after a save that asked several questions: nothing of before is put back)
        self.renamed = self.renamed.take().filter(|r| r.id != self.tabs[i].id);
        let note = format!("reloaded {}", path.display());
        self.sh.borrow_mut().note(note);
        Ok(d.lossy)
    }

    /// "Reload" in the question about a changed file: the person's text goes to a new tab (not saved yet, kept
    /// like any unsaved tab), then the file's tab is read again.
    fn reload_keep_mine(&mut self, i: usize, cx: &mut Cx) {
        let Some(name) = self.keep_mine(i) else { return };
        if let Err(e) = self.reload(i) {
            self.say(fill(tr("Couldn't open the file: {e}"), &[&e]), cx);
        } else {
            self.active = i;
            self.say(fill(tr("Your text is kept in a new tab: {name}"), &[&name]), cx);
        }
        self.touch(cx);
    }

    /// The text of tab `i` copied to a new tab just after it (not saved yet, kept like any unsaved tab), before
    /// tab `i` is read again from its file. The new tab's name.
    fn keep_mine(&mut self, i: usize) -> Option<String> {
        let t = self.tabs.get(i)?;
        let mut doc = Doc::new(&t.ed.doc.text());
        doc.mark_unsaved();
        doc.sel = Sel::at(doc.clamp(t.ed.doc.sel.caret));
        let (enc, eol) = (t.enc, t.eol);
        let used: Vec<u32> = self.tabs.iter().filter(|t| t.path.is_none()).map(|t| t.number).collect();
        let number = (1..).find(|n| !used.contains(n)).unwrap_or(1);
        let mut ed = self.make_editor(doc);
        ed.top = self.tabs[i].ed.top;
        let id = self.next_id;
        self.next_id += 1;
        let mine = Tab { id, path: None, enc, eol, ed, number, backed: u64::MAX, bom: true, lines: None, disk: None, lossy: false, words: None, fresh: false };
        let name = mine.name();
        self.tabs.insert(i + 1, mine);
        Some(name)
    }

    /// The window is back in front: a tab without changes whose file another program changed shows the new
    /// text (as other editors do). A tab with changes is left alone: saving it asks first.
    ///
    /// The files are looked at in the background, each drive or server by itself: one that no longer answers takes most of a
    /// minute to say so.
    pub fn check_disk(&mut self, cx: &mut Cx) {
        type Asked = (u64, PathBuf, Option<store::Stamp>, bool);
        let mut roots: Vec<(PathBuf, Vec<Asked>)> = Vec::new();
        for t in self.tabs.iter().filter(|t| !t.dirty()) {
            let Some(path) = &t.path else { continue };
            let root = path.ancestors().last().unwrap_or(path);
            // (asked already, and not answered yet)
            if self.looking.iter().any(|r| r == root) {
                continue;
            }
            let asked = (t.id, path.clone(), t.disk, t.fresh);
            match roots.iter_mut().find(|(r, _)| r == root) {
                Some((_, l)) => l.push(asked),
                None => roots.push((root.to_path_buf(), vec![asked])),
            }
        }
        for (root, mut asked) in roots {
            self.looking.push(root.clone());
            let sender = cx.sender();
            std::thread::spawn(move || {
                test_slow_disk();
                asked.retain(|(_, path, was, fresh)| Self::on_disk(path, *was, *fresh) == OnDisk::Changed);
                sender.send(move |h, cx| {
                    if let Some(a) = with_app(h) {
                        a.looking.retain(|r| *r != root);
                        a.reload_changed(&asked, cx);
                    }
                });
            });
        }
    }

    /// The files of these tabs were changed by another program: read again, unless the tab changed meanwhile.
    fn reload_changed(&mut self, changed: &[(u64, PathBuf, Option<store::Stamp>, bool)], cx: &mut Cx) {
        let mut any = false;
        let mut warn = None;
        for (id, path, was, fresh) in changed {
            let same = |t: &Tab| t.id == *id && t.path.as_ref() == Some(path) && t.disk == *was && t.fresh == *fresh && !t.dirty();
            let Some(i) = self.tabs.iter().position(same) else { continue };
            // (a file being written right now may not read: tried again next time)
            if let Ok(lossy) = self.reload(i) {
                any = true;
                // said as when the file is opened
                if lossy {
                    warn = Some(self.tabs[i].enc);
                }
            }
        }
        if let Some(enc) = warn {
            self.say(lossy_note(enc), cx);
        }
        if any {
            self.touch(cx);
        }
    }

    pub fn close_tab(&mut self, i: usize, cx: &mut Cx) {
        let Some(tab) = self.tabs.get(i) else { return };
        // (an empty tab without a file has nothing to lose; a file emptied has)
        if tab.dirty() && (tab.path.is_some() || !tab.ed.doc.is_empty()) {
            self.active = i;
            self.dialog = Some(Dialog {
                kind: DialogKind::SaveChanges(tab.id),
                title: fill(tr("Save changes to {name}?"), &[&tab.name()]),
                text: tr("Your changes will be lost if you don't save them.").into(),
                buttons: vec![(tr("Don't save").into(), 0), (tr("Cancel").into(), 0), (tr("Save").into(), 1)],
            });
            cx.repaint();
            return;
        }
        self.remove_tab(i, cx);
    }

    fn remove_tab(&mut self, i: usize, cx: &mut Cx) {
        if i >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(i);
        self.waits.retain(|w| w.tab != tab.id);
        if let Some(p) = &tab.path {
            self.closed.retain(|c| c != p);
            self.closed.push(p.clone());
        }
        let dir = self.sh.borrow().dir.clone();
        store::drop_backup(&dir, tab.id);
        if self.tabs.is_empty() {
            self.new_tab();
        }
        if self.active > i || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1).min(self.tabs.len() - 1);
        }
        self.touch(cx);
    }

    /// Something changed: the session is written soon, the window redrawn.
    pub fn touch(&mut self, cx: &mut Cx) {
        let waiting = self.tabs.iter().filter(|t| t.dirty() && t.backed != t.ed.doc.version).map(|t| t.id);
        let ms = model::save_in(self.slow, self.tab().id, waiting);
        self.sh.borrow_mut().arm_save_in(ms);
        cx.repaint();
    }

    /// [`flush`](App::flush), and what could not be written is said once, then tried again.
    pub fn keep_texts(&mut self, cx: &mut Cx) {
        if self.flush() {
            self.unkept = false;
            return;
        }
        if !std::mem::replace(&mut self.unkept, true) {
            self.say(tr("Your unsaved texts couldn't be kept on the disk. Is it full? Plume Notepad keeps trying."), cx);
        }
        // (no sooner, whatever is typed meanwhile)
        self.sh.borrow_mut().save_due = Some(Instant::now());
        cx.timer(SAVE, Some(5000));
    }

    /// The program is about to end. False: texts not saved could not be kept, and the person is asked first.
    pub fn may_end(&mut self, cx: &mut Cx) -> bool {
        if self.flush() || self.let_go {
            return true;
        }
        self.settings = false;
        self.menu = None;
        self.dialog = Some(Dialog {
            kind: DialogKind::Unkept,
            title: tr("Your unsaved texts couldn't be kept").into(),
            text: tr("Plume Notepad couldn't write them on the disk: it may be full. Make some room or save them in files, then close again. If you close now, they are lost.")
                .into(),
            buttons: vec![(tr("Close anyway").into(), 2), (tr("Cancel").into(), 1)],
        });
        self.sh.borrow_mut().note("not closed: texts not kept");
        cx.repaint();
        false
    }

    /// Writes the text of tabs not saved yet, and the list of tabs. Called a moment after changes and on close. False:
    /// a text that is only here could not be written (a full disk).
    pub fn flush(&mut self) -> bool {
        let mut kept = true;
        let dir = self.sh.borrow().dir.clone();
        for t in &mut self.tabs {
            let keep = t.dirty() || (t.path.is_none() && !t.ed.doc.is_empty());
            if keep {
                if t.backed != t.ed.doc.version {
                    let start = Instant::now();
                    let text = t.ed.doc.text();
                    if store::write_backup(&dir, t.id, &text) {
                        t.backed = t.ed.doc.version;
                        let ms = model::save_delay(text.len(), start.elapsed());
                        if ms > model::SAVE_MS {
                            self.slow = Some((t.id, ms));
                        } else if self.slow.is_some_and(|s| s.0 == t.id) {
                            self.slow = None;
                        }
                    } else {
                        kept = false;
                    }
                }
            } else if t.backed != u64::MAX {
                store::drop_backup(&dir, t.id);
                t.backed = u64::MAX;
            }
        }
        let listed = |t: &&Tab| t.path.is_some() || !t.ed.doc.is_empty() || t.dirty();
        let front = self.tab().id;
        // (a file opened again meanwhile is no longer waited for)
        let tabs = &self.tabs;
        self.held.retain(|h| h.unsaved || tabs.iter().all(|t| t.path != h.path));
        let session = Session {
            tabs: self
                .tabs
                .iter()
                .filter(listed)
                .map(|t| TabInfo {
                    id: t.id,
                    path: t.path.clone(),
                    enc: t.enc,
                    eol: t.eol,
                    caret: (t.ed.doc.sel.caret.line, t.ed.doc.sel.caret.col),
                    top: t.ed.top,
                    unsaved: t.dirty() || t.path.is_none(),
                    number: t.number,
                    no_bom: !t.bom,
                    disk: t.disk,
                    fresh: t.fresh,
                    lossy: t.lossy && t.dirty(),
                    away: 0,
                })
                .chain(self.held.iter().cloned())
                .collect(),
            active: self.tabs.iter().filter(listed).position(|t| t.id == front).unwrap_or(0),
        };
        if self.session_saved.as_ref() == Some(&session) {
            // (nothing new)
        } else if !session.save(&dir) {
            // a backup the list on the disk does not name would be removed at the next start
            let known = |id: u64| self.session_saved.as_ref().is_some_and(|s| s.tabs.iter().any(|t| t.id == id && t.unsaved));
            kept &= session.tabs.iter().all(|t| !t.unsaved || known(t.id));
        } else {
            // Plume Suite's Today page: how many tabs are not saved in a file yet (a count only, never their text)
            let n = session.tabs.iter().filter(|t| t.unsaved).count() as u64;
            let line = plume_ui::today::Line::new(plume_ui::today::Kind::NotepadUnsaved).n(n);
            plume_ui::today::publish(&dir, if n > 0 { std::slice::from_ref(&line) } else { &[] });
            self.session_saved = Some(session);
        }
        if std::mem::take(&mut self.settings_dirty) {
            self.sh.borrow().set.save(&dir);
        }
        // the window's place
        if let Some(p) = self.win.placement() {
            let mut s = self.sh.borrow_mut();
            let place = Some((p.x, p.y, p.w, p.h, p.maximized));
            if s.set.placement != place && sys::visible(self.win.hwnd) && !self.win.is_minimized() {
                s.set.placement = place;
                s.set.save(&dir);
            }
        }
        pads::flush(&self.sh) && kept
    }

    /// Changes the encoding the tab is saved in.
    pub fn set_encoding(&mut self, enc: Encoding, cx: &mut Cx) {
        let t = self.tab_mut();
        if t.enc != enc {
            t.enc = enc;
            // UTF-16 chosen here is written with its byte order mark, as other programs expect
            t.bom = true;
            // the file on disk is no longer what saving would write
            if t.path.is_some() {
                t.ed.doc.mark_unsaved();
            }
        }
        self.touch(cx);
    }

    pub fn set_eol(&mut self, eol: Eol, cx: &mut Cx) {
        let t = self.tab_mut();
        // one kind chosen for the whole file: the endings it mixed are no longer kept
        if t.eol != eol || t.lines.is_some() {
            t.eol = eol;
            t.lines = None;
            if t.path.is_some() {
                t.ed.doc.mark_unsaved();
            }
        }
        self.touch(cx);
    }

    /// Reads the file again as another encoding (when it was guessed wrong).
    pub fn reopen_as(&mut self, enc: Encoding, cx: &mut Cx) {
        let Some(path) = self.tab().path.clone() else { return };
        // (no bigger than a file opened: it may have grown since)
        match read_bytes(&path) {
            Ok((bytes, stamp)) => {
                let d = codec::decode_as(&bytes, enc);
                // changes not saved are not dropped with the text read again: they go to a new tab
                let i = self.active.min(self.tabs.len() - 1);
                let kept = if self.tabs[i].dirty() { self.keep_mine(i) } else { None };
                if let Some(name) = kept {
                    self.say(fill(tr("Your text is kept in a new tab: {name}"), &[&name]), cx);
                }
                let t = &mut self.tabs[i];
                t.ed.doc.set_text(&d.text);
                t.ed.doc.mark_saved();
                t.enc = d.enc;
                t.eol = d.eol;
                t.bom = d.bom;
                t.lines = d.lines;
                t.disk = stamp;
                t.fresh = false;
                t.lossy = d.lossy;
                t.ed.ensure_visible();
                self.touch(cx);
            }
            Err(e) => self.say(fill(tr("Couldn't open the file: {e}"), &[&e]), cx),
        }
    }

    // ---- the view ----

    pub fn zoom(&self) -> f32 {
        self.sh.borrow().set.zoom
    }

    pub fn set_zoom(&mut self, z: f32, cx: &mut Cx) {
        let z = (z * 10.0).round() / 10.0;
        let z = z.clamp(0.5, 4.0);
        {
            let mut s = self.sh.borrow_mut();
            if (s.set.zoom - z).abs() < 0.001 {
                return;
            }
            s.set.zoom = z;
            s.set.save(&s.dir.clone());
        }
        self.rebuild_font();
        cx.repaint();
    }

    pub fn rebuild_font(&mut self) {
        let m = {
            let s = self.sh.borrow();
            Rc::new(Measure::new(&s.gfx.dw, s.gfx.fonts_for(&Self::family(&s)), &Self::family(&s), 14.0 * s.set.zoom))
        };
        self.measure = m.clone();
        for t in &mut self.tabs {
            t.ed.m = m.clone();
            t.ed.ensure_visible();
        }
    }

    /// Word wrap, line numbers and the status bar follow the settings.
    pub fn apply_view(&mut self) {
        let (wrap, numbers) = {
            let s = self.sh.borrow();
            (s.set.wrap, s.set.numbers)
        };
        for t in &mut self.tabs {
            t.ed.wrap = wrap;
            t.ed.numbers = numbers;
            if wrap {
                t.ed.sx = 0.0;
            }
            t.ed.ensure_visible();
        }
    }

    pub fn change_setting(&mut self, f: impl FnOnce(&mut store::Settings), cx: &mut Cx) {
        let (old, new) = {
            let mut s = self.sh.borrow_mut();
            let old = s.set.clone();
            f(&mut s.set);
            let dir = s.dir.clone();
            s.set.save(&dir);
            (old, s.set.clone())
        };
        if old.theme != new.theme {
            let t = model::theme_for(&new);
            let dark = t.dark;
            self.sh.borrow_mut().theme = t;
            self.win.set_dark(dark);
            pads::retheme(&self.sh);
        }
        if old.lang != new.lang {
            crate::i18n::set(&new.lang);
            // (its dictionary comes first)
            self.speller = None;
            pads::retheme(&self.sh);
        }
        if old.font != new.font || old.zoom != new.zoom {
            self.rebuild_font();
        }
        self.apply_view();
        cx.repaint();
    }

    // ---- find and replace ----

    pub fn open_find(&mut self, replace: bool, cx: &mut Cx) {
        let sel = self.tab().ed.doc.sel;
        // a selection on one line is what to look for
        if !sel.is_empty() && sel.start().line == sel.end().line {
            let s = self.tab().ed.doc.selected();
            if s.len() < 200 {
                self.find.q.text = s;
                self.field_shown = None;
            }
        }
        self.find.open = true;
        self.find.replace = replace;
        (self.find.origin_tab, self.find.origin) = (self.tab().id, sel.start());
        self.compile();
        self.field = Some(if replace && !self.find.q.text.is_empty() { Field::Replace } else { Field::Find });
        self.field_focus = true;
        self.field_shown = None;
        cx.repaint();
    }

    pub fn close_find(&mut self, cx: &mut Cx) {
        self.find.open = false;
        if matches!(self.field, Some(Field::Find | Field::Replace)) {
            self.field = None;
            self.field_focus = false;
        }
        self.ed().focused = true;
        cx.repaint();
    }

    pub fn compile(&mut self) {
        self.find.matcher = if self.find.q.text.is_empty() { None } else { Some(self.find.q.compile()) };
        self.find.count = None;
        self.find.results.clear();
    }

    pub fn matcher(&self) -> Option<&Matcher> {
        self.find.matcher.as_ref().and_then(|m| m.as_ref().ok())
    }

    /// Selects the next (or previous) match. From the caret, or from `from`.
    pub fn find_step(&mut self, back: bool, from: Option<Pos>, cx: &mut Cx) -> bool {
        if self.find.all && from.is_none() && self.tabs.len() > 1 {
            return self.step_all(back, cx);
        }
        let Some(Ok(m)) = self.find.matcher.take() else {
            cx.repaint();
            return false;
        };
        let i = self.active;
        let ed = &mut self.tabs[i].ed;
        let sel = ed.doc.sel;
        let found = if back { m.prev(&ed.doc, from.unwrap_or(sel.start()), true) } else { m.next(&ed.doc, from.unwrap_or(sel.end()), true) };
        if let Some((a, b)) = found {
            ed.doc.sel = Sel { anchor: a, caret: b };
            ed.doc.seal();
            ed.ensure_visible();
        }
        self.find.matcher = Some(Ok(m));
        if found.is_none() {
            self.say(fill(tr("\"{q}\" not found"), &[&self.find.q.text]), cx);
        }
        cx.repaint();
        found.is_some()
    }

    pub fn replace_one(&mut self, cx: &mut Cx) {
        let Some(Ok(m)) = self.find.matcher.take() else { return };
        let with = self.find.with.clone();
        let i = self.active;
        let ed = &mut self.tabs[i].ed;
        let sel = ed.doc.sel;
        if !sel.is_empty() && m.is_match(&ed.doc, sel.start(), sel.end()) {
            let r = m.replacement(ed.doc.line(sel.start().line), sel.start().col, &with);
            ed.doc.seal();
            ed.doc.replace(sel.start(), sel.end(), &r, Kind::Other);
        }
        self.find.matcher = Some(Ok(m));
        self.find_step(false, None, cx);
        self.touch(cx);
    }

    pub fn replace_all(&mut self, cx: &mut Cx) {
        if self.find.all && self.tabs.len() > 1 {
            return self.replace_in_all(cx);
        }
        let Some(Ok(m)) = self.find.matcher.take() else { return };
        let with = self.find.with.clone();
        let n = search::replace_all(&mut self.tab_mut().ed.doc, &m, &with);
        self.find.matcher = Some(Ok(m));
        self.ed().ensure_visible();
        self.say(if n == 1 { tr("1 replacement").to_string() } else { fill(tr("{n} replacements"), &[&n.to_string()]) }, cx);
        self.touch(cx);
    }

    /// "3 of 12", computed again when the text, the search or the selection changed.
    pub fn match_count(&mut self) -> Option<(usize, usize)> {
        let m = self.find.matcher.as_ref()?.as_ref().ok()?;
        let t = self.tab();
        if t.ed.doc.chars() > 40_000_000 {
            return None;
        }
        let key = (
            t.ed.doc.version ^ (t.id << 40),
            self.find.q.text.len() as u64 ^ ((self.find.q.case as u64) << 1 | (self.find.q.word as u64) << 2 | (self.find.q.regex as u64) << 3) << 32,
            t.ed.doc.sel.start(),
        );
        if self.find.count.is_none() || self.find.count_key != key {
            self.find.count = Some(m.count(&t.ed.doc, t.ed.doc.sel.start()));
            self.find.count_key = key;
        }
        self.find.count
    }

    /// The text of a field changed (typing in the native field).
    pub fn field_changed(&mut self, f: Field, s: String, cx: &mut Cx) {
        match f {
            Field::Find => {
                self.find.q.text = s;
                self.compile();
                if self.matcher().is_some() {
                    let t = &mut self.tabs[self.active];
                    let origin = self.find.start_in(t.id, &t.ed.doc);
                    t.ed.doc.sel = Sel::at(origin);
                    // typing a search does not say "not found" at every letter: the count says it
                    let toast = self.toast.take();
                    self.find_step(false, Some(origin), cx);
                    self.toast = toast;
                }
            }
            Field::Replace => self.find.with = s,
            Field::Goto => self.goto_text = s,
        }
        cx.repaint();
    }

    pub fn open_goto(&mut self, cx: &mut Cx) {
        let c = self.tab().ed.doc.sel.caret;
        self.goto_text = (c.line + 1).to_string();
        self.dialog = Some(Dialog {
            kind: DialogKind::Goto,
            title: tr("Go to line").into(),
            text: fill(tr("Line number (1 to {n})"), &[&self.tab().ed.doc.line_count().to_string()]),
            buttons: vec![(tr("Cancel").into(), 0), (tr("Go").into(), 1)],
        });
        self.field = Some(Field::Goto);
        self.field_focus = true;
        self.field_shown = None;
        cx.repaint();
    }

    /// "12" or "12:5" (line, column).
    pub fn goto(&mut self, text: &str, cx: &mut Cx) -> bool {
        let mut parts = text.trim().split([':', ',']);
        let Some(line) = parts.next().and_then(|l| l.trim().parse::<usize>().ok()).filter(|&l| l >= 1) else {
            self.say(tr("Type a line number"), cx);
            return false;
        };
        let col = parts.next().and_then(|c| c.trim().parse::<usize>().ok()).unwrap_or(1).max(1);
        let ed = self.ed();
        let line = (line - 1).min(ed.doc.line_count() - 1);
        let s = ed.doc.line(line);
        let byte = s.char_indices().nth(col - 1).map_or(s.len(), |(i, _)| i);
        ed.doc.sel = Sel::at(pos(line, byte));
        ed.doc.seal();
        // the line in the middle of the screen
        let vis = ed.visible_rows() as isize;
        ed.top = ed.offset_rows(ed.vpos(ed.doc.sel.caret), -(vis / 3));
        ed.ensure_visible();
        self.close_dialog(cx);
        true
    }

    pub fn close_dialog(&mut self, cx: &mut Cx) {
        if self.dialog.as_ref().is_some_and(|d| d.kind == DialogKind::Goto) && self.field == Some(Field::Goto) {
            self.field = if self.find.open { Some(Field::Find) } else { None };
            self.field_focus = false;
            self.field_shown = None;
            // (no field follows it: Windows' own would stay on the window)
            if self.field.is_none() {
                self.win.edit_hide();
            }
        }
        self.dialog = None;
        cx.repaint();
    }

    pub fn dialog_choose(&mut self, i: usize, cx: &mut Cx) {
        self.choose(i, cx);
        self.settle_name();
        self.go_on_saving_all(cx);
    }

    fn choose(&mut self, i: usize, cx: &mut Cx) {
        let Some(d) = self.dialog.take() else { return };
        let tab = |a: &App, id: u64| a.tabs.iter().position(|t| t.id == id);
        match d.kind {
            DialogKind::SaveChanges(id) => match i {
                0 => {
                    if let Some(t) = tab(self, id) {
                        self.remove_tab(t, cx);
                    }
                }
                2 => {
                    if let Some(t) = tab(self, id) {
                        self.save_tab(t, false, true, cx);
                    }
                }
                _ => {}
            },
            DialogKind::Ansi(id, close) => match i {
                0 => {
                    if let Some(t) = tab(self, id) {
                        self.save_tab(t, true, close, cx);
                    }
                }
                2 => {
                    if let Some(t) = tab(self, id) {
                        self.tabs[t].enc = Encoding::Utf8;
                        self.save_tab(t, false, close, cx);
                    }
                }
                _ => {}
            },
            DialogKind::Changed(id, close) => match i {
                // save mine: the file as it is now is the one written over (asked again if it changes once more)
                0 => {
                    if let Some(t) = tab(self, id) {
                        self.remember(t);
                        let path = self.tabs[t].path.clone();
                        self.tabs[t].disk = path.as_deref().and_then(store::stamp);
                        self.tabs[t].fresh = false;
                        self.save_tab(t, false, close, cx);
                    }
                }
                2 => {
                    if let Some(t) = tab(self, id) {
                        self.reload_keep_mine(t, cx);
                    }
                }
                _ => {}
            },
            DialogKind::Gone(id, close) => {
                if i == 1
                    && let Some(t) = tab(self, id)
                {
                    // (made again: nothing to compare with, for this save only)
                    self.remember(t);
                    self.tabs[t].disk = None;
                    self.save_tab(t, false, close, cx);
                }
            }
            // save anyway: the bytes not valid are let go (not asked again for this reading of the file)
            DialogKind::Lossy(id, close) => {
                if i == 0
                    && let Some(t) = tab(self, id)
                {
                    self.remember(t);
                    self.tabs[t].lossy = false;
                    self.save_tab(t, false, close, cx);
                }
            }
            DialogKind::Unkept => {
                if i == 0 {
                    self.let_go = true;
                    crate::quit(&self.sh);
                }
            }
            DialogKind::Goto => {
                if i == 1 {
                    self.dialog = Some(d);
                    let text = self.win.edit_text().unwrap_or_else(|| self.goto_text.clone());
                    self.goto(&text, cx);
                    return;
                }
                self.dialog = Some(d);
                self.close_dialog(cx);
                return;
            }
        }
        cx.repaint();
    }

    // ---- commands ----

    pub fn tool(&mut self, t: Tool, cx: &mut Cx) {
        match t {
            Tool::New => {
                self.new_tab();
                self.touch(cx);
            }
            Tool::Open => self.open_dialog(cx),
            Tool::Recent => {
                let items = self.recent_items();
                self.open_menu(Hit::Tool(Tool::Recent), items, cx);
            }
            Tool::Save => {
                let i = self.active;
                self.save_tab(i, false, false, cx);
            }
            Tool::Undo => {
                self.ed().doc.undo();
                self.ed().ensure_visible();
                self.touch(cx);
            }
            Tool::Redo => {
                self.ed().doc.redo();
                self.ed().ensure_visible();
                self.touch(cx);
            }
            Tool::Find => {
                if self.find.open && !self.find.replace {
                    self.close_find(cx);
                } else {
                    self.open_find(false, cx);
                }
            }
            Tool::Replace => {
                if self.find.open && self.find.replace {
                    self.close_find(cx);
                } else {
                    self.open_find(true, cx);
                }
            }
            Tool::Lines => self.lines_menu(cx),
            Tool::Wrap => self.change_setting(|s| s.wrap = !s.wrap, cx),
            Tool::Pad => self.new_pad(cx),
            Tool::More => self.more_menu(cx),
            Tool::Settings => self.open_settings(!self.settings, cx),
        }
    }

    pub fn new_pad(&mut self, cx: &mut Cx) {
        let sh = self.sh.clone();
        let activate = !sh.borrow().noactivate;
        cx.after(move |_| {
            pads::new_pad(&sh, activate);
        });
        self.touch(cx);
    }

    pub fn open_settings(&mut self, on: bool, cx: &mut Cx) {
        self.settings = on;
        self.on_controls = false;
        self.settings_scroll = 0.0;
        if on {
            self.read_default();
            if matches!(self.field, Some(Field::Find | Field::Replace)) {
                self.field = None;
            }
        }
        cx.repaint();
    }

    /// The menu of the commands on whole lines.
    fn lines_menu(&mut self, cx: &mut Cx) {
        let mut items = vec![];
        for (i, &(_, name, keys, apart)) in LINE_CMDS.iter().enumerate() {
            if apart {
                items.push(sys::sep());
            }
            items.push(sys::item(LINES_MENU + i as u32, format!("{}\t{keys}", tr(name))));
            if i == 2 {
                items.push(sys::item(MOVE_UP, format!("{}\tAlt+↑", tr("Move up"))));
                items.push(sys::item(MOVE_DOWN, format!("{}\tAlt+↓", tr("Move down"))));
            }
        }
        self.open_menu(Hit::Tool(Tool::Lines), items, cx);
    }

    /// A command on the lines selected (or the caret's, or all): one undo step.
    pub fn line_cmd(&mut self, cmd: LineCmd, cx: &mut Cx) {
        let n = lines::run(&mut self.ed().doc, cmd);
        self.ed().ensure_visible();
        // (what cannot be seen at a glance is said)
        match cmd {
            LineCmd::Unique => self.say(fill(tr("Repeated lines removed: {n}"), &[&n.to_string()]), cx),
            LineCmd::Trim => self.say(fill(tr("Lines cleaned: {n}"), &[&n.to_string()]), cx),
            LineCmd::SortUp | LineCmd::SortDown if n == 0 => self.say(tr("The lines are already in this order"), cx),
            _ => {}
        }
        self.touch(cx);
    }

    /// The menu of the text, at a point of it: the spelling of the word there, cut, copy, paste.
    fn text_menu(&mut self, at: Pt, cx: &mut Cx) {
        let ed = &self.tabs[self.active].ed;
        let sel = ed.doc.sel;
        self.meant = ed.wrong_at(sel.caret).filter(|w| sel.is_empty() || (sel.start(), sel.end()) == *w).map(|(a, b)| {
            let list = ed.speller.as_ref().map(|s| s.borrow().suggest(&ed.doc.line(a.line)[a.col..b.col])).unwrap_or_default();
            (a, b, list)
        });
        let mut items = vec![];
        if let Some((_, _, list)) = &self.meant {
            items.extend(list.iter().enumerate().map(|(i, w)| sys::item(MEANT + i as u32, w.clone())));
            if list.is_empty() {
                items.push(sys::Item { disabled: true, ..sys::item(MEANT, tr("No suggestion")) });
            }
            items.extend([sys::sep(), sys::item(LEARN, tr("Add to the dictionary")), sys::item(IGNORE, tr("Ignore this word")), sys::sep()]);
        }
        let off = |on: bool, it: sys::Item| sys::Item { disabled: !on, ..it };
        items.extend([
            off(!sel.is_empty(), sys::item(CUT, format!("{}\tCtrl+X", tr("Cut")))),
            off(!sel.is_empty(), sys::item(COPY, format!("{}\tCtrl+C", tr("Copy")))),
            sys::item(PASTE, format!("{}\tCtrl+V", tr("Paste"))),
            sys::sep(),
            sys::item(SELECT_ALL, format!("{}\tCtrl+A", tr("Select all"))),
        ]);
        self.menu = Some(Menu { of: Hit::Editor, at, items, sel: None });
        cx.repaint();
    }

    /// The menu key, Shift+F10: the menu of the text at the caret.
    fn text_menu_at_caret(&mut self, cx: &mut Cx) {
        self.ed().ensure_visible();
        let ed = &self.tab().ed;
        let at = ed.caret_rect.map_or(Pt { x: ed.area.x + 40.0, y: ed.area.y + 20.0 }, |r| Pt { x: r.x, y: r.bottom() + 2.0 });
        self.text_menu(at, cx);
    }

    fn text_menu_command(&mut self, cmd: u32, cx: &mut Cx) {
        let win = self.win;
        match cmd {
            CUT | COPY | PASTE | SELECT_ALL => {
                let vk = match cmd {
                    CUT => 0x58,
                    COPY => 0x43,
                    PASTE => 0x56,
                    _ => 0x41,
                };
                self.ed().key(vk, Mods { ctrl: true, shift: false, alt: false }, win);
            }
            _ => {
                let Some((a, b, list)) = self.meant.take() else { return };
                let ed = self.ed();
                if ed.doc.clamp(b) != b || a.line != b.line {
                    return;
                }
                if let Some(w) = cmd.checked_sub(MEANT).and_then(|i| list.get(i as usize)) {
                    ed.doc.seal();
                    ed.doc.replace(a, b, w, Kind::Other);
                    ed.ensure_visible();
                } else if let (LEARN | IGNORE, Some(sp)) = (cmd, &ed.speller) {
                    sp.borrow_mut().accept(&ed.doc.line(a.line)[a.col..b.col], cmd == LEARN);
                }
            }
        }
        self.touch(cx);
    }

    /// The "…" menu of the tool bar.
    fn more_menu(&mut self, cx: &mut Cx) {
        let (wrap, numbers, status) = {
            let s = self.sh.borrow();
            (s.set.wrap, s.set.numbers, s.set.status)
        };
        let check = |mut i: sys::Item, on: bool| {
            i.checked = on;
            i
        };
        let items = vec![
            sys::item(1, format!("{}\tCtrl+Shift+S", tr("Save as…"))),
            sys::item(2, tr("Save all")),
            sys::item(13, format!("{}\tCtrl+P", tr("Print…"))),
            sys::sep(),
            sys::item(3, format!("{}\tCtrl+G", tr("Go to line…"))),
            sys::item(4, format!("{}\tF5", tr("Insert time and date"))),
            sys::sep(),
            check(sys::item(5, format!("{}\tAlt+Z", tr("Word wrap"))), wrap),
            check(sys::item(6, tr("Line numbers")), numbers),
            check(sys::item(7, tr("Status bar")), status),
            sys::sep(),
            sys::item(8, format!("{}\tCtrl++", tr("Zoom in"))),
            sys::item(9, format!("{}\tCtrl+-", tr("Zoom out"))),
            sys::item(10, format!("{}\tCtrl+0", tr("Reset zoom"))),
            sys::sep(),
            sys::item(11, format!("{}\t{}", tr("New sticky pad"), sys::hotkey_name())),
            sys::item(12, tr("Settings")),
        ];
        self.open_menu(Hit::Tool(Tool::More), items, cx);
    }

    pub fn menu_command(&mut self, cmd: u32, cx: &mut Cx) {
        match cmd {
            1 => {
                let i = self.active;
                self.save_as(i, false, cx);
            }
            2 => {
                self.save_all = Some(Vec::new());
                self.go_on_saving_all(cx);
            }
            3 => self.open_goto(cx),
            4 => self.insert_date(),
            5 => self.change_setting(|s| s.wrap = !s.wrap, cx),
            6 => self.change_setting(|s| s.numbers = !s.numbers, cx),
            7 => self.change_setting(|s| s.status = !s.status, cx),
            8 => self.set_zoom(self.zoom() + 0.1, cx),
            9 => self.set_zoom(self.zoom() - 0.1, cx),
            10 => self.set_zoom(1.0, cx),
            11 => self.new_pad(cx),
            12 => self.open_settings(true, cx),
            13 => self.print(cx),
            MEANT..=SELECT_ALL => self.text_menu_command(cmd, cx),
            MOVE_UP | MOVE_DOWN => {
                self.ed().doc.move_lines(cmd == MOVE_DOWN);
                self.ed().ensure_visible();
                self.touch(cx);
            }
            _ => {
                if let Some(c) = cmd.checked_sub(LINES_MENU).and_then(|i| LINE_CMDS.get(i as usize)) {
                    self.line_cmd(c.0, cx);
                }
            }
        }
        cx.repaint();
    }

    // ---- the menus ----

    /// Opens a menu under what was pressed (above it when there is no room, as for the status bar).
    pub fn open_menu(&mut self, of: Hit, items: Vec<sys::Item>, cx: &mut Cx) {
        if self.menu.as_ref().is_some_and(|m| m.of == of) {
            self.menu = None;
            return cx.repaint();
        }
        let r = self.hits.rect_of(|h| *h == of).unwrap_or_default();
        let at = if matches!(of, Hit::Status(_)) { Pt { x: r.x, y: r.y - 4.0 } } else { Pt { x: r.x, y: r.bottom() + 4.0 } };
        self.menu = Some(Menu { of, at, items, sel: None });
        cx.repaint();
    }

    /// The keys of the open menu: arrows, Home, End, Enter, Esc.
    fn menu_key(&mut self, vk: u16, cx: &mut Cx) {
        let Some(m) = &mut self.menu else { return };
        let can: Vec<usize> = (0..m.items.len()).filter(|&i| m.items[i].id != 0 && !m.items[i].disabled).collect();
        let at = m.sel.and_then(|s| can.iter().position(|&i| i == s));
        let n = can.len().max(1);
        match vk {
            0x28 => m.sel = can.get(at.map_or(0, |a| (a + 1) % n)).copied(),
            0x26 => m.sel = can.get(at.map_or(n - 1, |a| (a + n - 1) % n)).copied(),
            0x24 => m.sel = can.first().copied(),
            0x23 => m.sel = can.last().copied(),
            0x0D | 0x20 => {
                if let Some(i) = m.sel {
                    self.menu_pick(i, cx);
                }
            }
            0x1B | 0x09 => self.menu = None,
            _ => {}
        }
        if let Some(m) = &self.menu
            && let Some(i) = m.sel
        {
            plume_ui::access::say(self.win.hwnd, m.items[i].label.split('\t').next().unwrap_or(""));
        }
        cx.repaint();
    }

    fn menu_pick(&mut self, i: usize, cx: &mut Cx) {
        let Some(m) = self.menu.take() else { return };
        if let Some(it) = m.items.get(i).filter(|it| it.id != 0 && !it.disabled) {
            self.command(it.id, cx);
        }
        cx.repaint();
    }

    /// A line of any menu of the window.
    fn command(&mut self, cmd: u32, cx: &mut Cx) {
        match cmd {
            100..=104 => self.set_encoding(codec::ENCODINGS[(cmd - 100) as usize], cx),
            200..=204 => self.reopen_as(codec::ENCODINGS[(cmd - 200) as usize], cx),
            300..=302 => self.set_eol(codec::EOLS[(cmd - 300) as usize], cx),
            settings_view::LANG_MENU..RECENT_MENU => self.lang_command(cmd, cx),
            REOPEN => self.reopen_closed(cx),
            FORGET_RECENT => self.change_setting(|s| s.recent.clear(), cx),
            RECENT_MENU..REOPEN => self.open_recent((cmd - RECENT_MENU) as usize, cx),
            _ => self.menu_command(cmd, cx),
        }
    }

    /// The scroll bar of the settings: its thumb's top and height.
    fn thumb(&self) -> (f32, f32) {
        let (v, content) = (self.settings_view, self.settings_view + self.settings_h);
        let h = (v * v / content.max(1.0)).max(36.0);
        (TITLE_H + (v - h) * self.settings_scroll / self.settings_h.max(1.0), h)
    }

    fn drag_to(&mut self, y: f32) {
        let h = self.thumb().1;
        self.settings_scroll = ((y - TITLE_H - self.drag.unwrap_or(0.0)) / (self.settings_view - h).max(1.0)).clamp(0.0, 1.0) * self.settings_h;
    }

    /// "Save all": every tab with changes and a file is saved, one after the other; one that asks a question (changed
    /// on disk, ANSI…) is answered first, then the next ones follow.
    pub fn go_on_saving_all(&mut self, cx: &mut Cx) {
        while self.dialog.is_none() {
            let Some(done) = self.save_all.as_mut() else { return };
            let Some(i) = self.tabs.iter().position(|t| t.dirty() && t.path.is_some() && !done.contains(&t.id)) else {
                self.save_all = None;
                return;
            };
            done.push(self.tabs[i].id);
            self.save_tab(i, false, false, cx);
        }
    }

    /// Ctrl+P: Windows' print dialog, then the tab (or its selection) printed in the background.
    pub fn print(&mut self, cx: &mut Cx) {
        let id = self.tab().id;
        let has_selection = !self.tab().ed.doc.sel.is_empty();
        #[cfg(not(feature = "test-hook"))]
        cx.after(move |w| {
            let Some(choice) = crate::print::ask(w.hwnd, has_selection) else { return };
            w.with(|h, cx| match with_app(h) {
                Some(a) => a.print_with(id, choice, cx),
                None => crate::print::discard(choice),
            });
        });
        // a test build has no dialog: the whole tab, to the test printer's file
        #[cfg(feature = "test-hook")]
        {
            let _ = has_selection;
            match crate::print::test_choice(false, Vec::new()) {
                Ok(choice) => self.print_with(id, choice, cx),
                Err(p) => self.printed(Err(p), cx),
            }
        }
    }

    /// Prints the tab `id` (or its selection) as the dialog said, in the background; a toast tells how it went.
    pub fn print_with(&mut self, id: u64, choice: crate::print::Choice, cx: &mut Cx) {
        let Some(t) = self.tabs.iter().find(|t| t.id == id) else {
            crate::print::discard(choice);
            return;
        };
        let text = if choice.selection && !t.ed.doc.sel.is_empty() { t.ed.doc.selected() } else { t.ed.doc.text() };
        let family = {
            let s = self.sh.borrow();
            model::print_font(&s.gfx, &s.set)
        };
        let job = crate::print::Job { title: t.name(), text, family };
        let note = format!("print {} (selection {}, pages {:?}, font {})", job.title, choice.selection, choice.ranges, job.family);
        self.sh.borrow_mut().note(note);
        let sender = cx.sender();
        crate::print::spawn(choice, job, move |r| {
            sender.send(move |h, cx| {
                if let Some(a) = with_app(h) {
                    a.printed(r, cx);
                }
            });
        });
    }

    /// How a print job went.
    fn printed(&mut self, r: Result<usize, crate::print::Problem>, cx: &mut Cx) {
        match r {
            Ok(n) => {
                self.sh.borrow_mut().note(format!("printed {n} pages"));
                self.say(fill(tr("Pages sent to the printer: {n}"), &[&n.to_string()]), cx);
            }
            Err(crate::print::Problem::Cancelled) => self.sh.borrow_mut().note("print cancelled"),
            Err(p) => {
                self.sh.borrow_mut().note(format!("print failed: {p:?}"));
                self.say(crate::print::message(&p), cx);
            }
        }
    }

    /// F5: the time and date, like Windows Notepad.
    pub fn insert_date(&mut self) {
        use windows::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};
        let t: SYSTEMTIME = unsafe { GetLocalTime() };
        let s = if crate::i18n::french() {
            format!("{:02}:{:02} {:02}/{:02}/{}", t.wHour, t.wMinute, t.wDay, t.wMonth, t.wYear)
        } else if let Some(s) = regional_stamp(&t, test_region().as_deref()) {
            // the time and the short date as this PC's Windows writes them (its region), as Windows Notepad does:
            // 14:05 06.12.2026 in Germany, 2:05 PM 12/6/2026 in the United States
            s
        } else {
            let h = if t.wHour.is_multiple_of(12) { 12 } else { t.wHour % 12 };
            format!("{}:{:02} {} {}/{}/{}", h, t.wMinute, if t.wHour < 12 { "AM" } else { "PM" }, t.wMonth, t.wDay, t.wYear)
        };
        self.ed().type_text(&s, Kind::Other);
    }

    /// The encoding menu of the status bar.
    fn enc_menu(&mut self, cx: &mut Cx) {
        let (cur, has_path) = (self.tab().enc, self.tab().path.is_some());
        let mut items = vec![];
        for (k, e) in codec::ENCODINGS.iter().enumerate() {
            let mut it = sys::item(100 + k as u32, fill(tr("Save as {enc}"), &[&e.label()]));
            it.checked = *e == cur;
            items.push(it);
        }
        items.push(sys::sep());
        for (k, e) in codec::ENCODINGS.iter().enumerate() {
            let mut it = sys::item(200 + k as u32, fill(tr("Reopen as {enc}"), &[&e.label()]));
            it.disabled = !has_path;
            items.push(it);
        }
        self.open_menu(Hit::Status(Status::Enc), items, cx);
    }

    fn eol_menu(&mut self, cx: &mut Cx) {
        let cur = self.tab().eol;
        let items: Vec<sys::Item> = codec::EOLS
            .iter()
            .enumerate()
            .map(|(k, e)| {
                let mut it = sys::item(300 + k as u32, e.label());
                it.checked = *e == cur;
                it
            })
            .collect();
        self.open_menu(Hit::Status(Status::Eol), items, cx);
    }

    /// The switch "Open Plume Notepad instead of Windows Notepad". Windows asks the administrator (a test build
    /// writes on its test root instead, without asking).
    pub fn set_default(&mut self, on: bool, cx: &mut Cx) {
        if self.default_busy {
            return;
        }
        #[cfg(feature = "test-hook")]
        {
            // the administrator's step, on the test roots (registry and Program Files)
            let ok = crate::set_default_here(on);
            self.sh.borrow_mut().note(format!("ifeo {} ok={ok}", if on { "on" } else { "off" }));
            self.default_done(ok, on, cx);
        }
        #[cfg(not(feature = "test-hook"))]
        {
            self.default_busy = true;
            let sender = cx.sender();
            std::thread::spawn(move || {
                let r = crate::set_default_elevated(on);
                sender.send(move |h, cx| {
                    if let Some(a) = with_app(h) {
                        a.default_busy = false;
                        match r {
                            Some(ok) => a.default_done(ok, on, cx),
                            None => a.say(tr("Windows did not allow it"), cx),
                        }
                    }
                });
            });
            cx.repaint();
        }
    }

    fn default_done(&mut self, ok: bool, on: bool, cx: &mut Cx) {
        self.read_default();
        let msg = match (ok, on) {
            (true, true) => tr("Windows now opens Plume Notepad instead of Notepad"),
            (true, false) => tr("Windows Notepad is back"),
            (false, _) => tr("Couldn't change it"),
        };
        self.say(msg, cx);
    }

    /// "Choose for text files": Plume Notepad is listed for .txt and the like, then Windows' Default apps opens
    /// (Windows lets only the user pick the default).
    pub fn default_apps(&mut self, cx: &mut Cx) {
        let ok = registry::apply(&model::user_root(), &registry::assoc_plan(true, &model::exe())).is_ok();
        sys::assoc_changed();
        #[cfg(not(feature = "test-hook"))]
        {
            if !self.win.open("ms-settings:defaultapps?registeredAppUser=Plume%20Notepad") {
                self.win.open("ms-settings:defaultapps");
            }
        }
        self.sh.borrow_mut().note(format!("assoc registered ok={ok}"));
        self.say(tr("Choose Plume Notepad for .txt in Windows Settings"), cx);
    }

    pub fn set_autostart(&mut self, on: bool, cx: &mut Cx) {
        if !registry::set_run(&model::user_root(), on, &model::exe()) {
            self.say(tr("Couldn't change it"), cx);
        }
        pads::refresh_tray(&self.sh);
        cx.repaint();
    }

    // ---- keys ----

    pub fn key(&mut self, vk: u16, m: Mods, cx: &mut Cx) {
        let ctrl = m.ctrl && !m.alt;
        if self.menu.is_some() {
            self.menu_key(vk, cx);
            cx.handled();
            return;
        }
        // (Tab goes from one answer to the next)
        if self.dialog.is_some() && vk == 0x09 {
            return;
        }
        if self.dialog.is_some() {
            match vk {
                0x1B => {
                    let goto = self.dialog.as_ref().is_some_and(|d| d.kind == DialogKind::Goto);
                    if goto {
                        self.close_dialog(cx);
                    } else {
                        self.dialog = None;
                        self.settle_name();
                        self.go_on_saving_all(cx);
                    }
                }
                0x0D => {
                    let n = self.dialog.as_ref().map_or(0, |d| d.buttons.len());
                    self.dialog_choose(n.saturating_sub(1), cx);
                }
                _ => {}
            }
            cx.handled();
            cx.repaint();
            return;
        }
        let before = self.tab().ed.doc.version;
        let mut done = true;
        match vk {
            0x4E if ctrl && m.shift => self.new_pad(cx),
            0x54 if ctrl && m.shift => self.reopen_closed(cx),
            // F6: the keyboard goes to the controls (Tab from one to the next, Esc back to the text)
            0x75 => {
                self.on_controls = true;
                sys::press_tab(self.win.hwnd);
            }
            0x4E if ctrl => self.tool(Tool::New, cx),
            0x4F if ctrl => self.tool(Tool::Open, cx),
            0x53 if ctrl && m.shift => {
                let i = self.active;
                self.save_as(i, false, cx);
            }
            0x53 if ctrl => self.tool(Tool::Save, cx),
            0x57 if ctrl => {
                let i = self.active;
                self.close_tab(i, cx);
            }
            0x50 if ctrl => self.print(cx),
            // (the results in every tab: again shows them no more)
            0x46 if ctrl && m.shift => {
                let on = !(self.find.open && self.find.all);
                self.open_find(self.find.open && self.find.replace, cx);
                self.find.all = on;
            }
            0x46 if ctrl => self.open_find(false, cx),
            0x48 if ctrl => self.open_find(true, cx),
            0x47 if ctrl => self.open_goto(cx),
            0x72 => {
                if self.find.q.text.is_empty() {
                    self.open_find(false, cx);
                } else {
                    self.find_step(m.shift, None, cx);
                }
            }
            0x4C if ctrl && m.shift && !self.settings => self.lines_menu(cx),
            0x44 if ctrl && !m.shift && !self.settings => self.line_cmd(LineCmd::Duplicate, cx),
            0x4B if ctrl && m.shift && !self.settings => self.line_cmd(LineCmd::Delete, cx),
            0x4A if ctrl && !m.shift && !self.settings => self.line_cmd(LineCmd::Join, cx),
            0x55 if ctrl && !self.settings => self.line_cmd(if m.shift { LineCmd::Upper } else { LineCmd::Lower }, cx),
            0x5D if !self.settings => self.text_menu_at_caret(cx),
            0x79 if m.shift && !self.settings => self.text_menu_at_caret(cx),
            0x74 if !self.settings => self.insert_date(),
            0x5A if m.alt && !m.ctrl => self.change_setting(|s| s.wrap = !s.wrap, cx),
            0x09 if ctrl => {
                let n = self.tabs.len();
                self.active = if m.shift { (self.active + n - 1) % n } else { (self.active + 1) % n };
            }
            0xBB | 0x6B if ctrl => self.set_zoom(self.zoom() + 0.1, cx),
            0xBD | 0x6D if ctrl => self.set_zoom(self.zoom() - 0.1, cx),
            0x30 | 0x60 if ctrl => self.set_zoom(1.0, cx),
            0xBC if ctrl => self.open_settings(!self.settings, cx),
            0x1B if self.settings => self.open_settings(false, cx),
            0x1B if self.on_controls => self.on_controls = false,
            0x1B if self.find.open => self.close_find(cx),
            // (the window moves the ring)
            0x09 if self.on_controls && !m.ctrl && !m.alt => return,
            _ => done = false,
        }
        if !done && !self.settings && !self.on_controls {
            let win = self.win;
            done = self.ed().key(vk, m, win);
        }
        if done {
            cx.handled();
            cx.timer(BLINK, Some(530));
            if self.tab().ed.doc.version != before {
                self.touch(cx);
            }
            cx.repaint();
        }
    }

    pub fn char(&mut self, ch: char, cx: &mut Cx) {
        if self.dialog.is_some() || self.settings || self.menu.is_some() {
            return;
        }
        // (Space and Enter pressed the control the ring is on: anything else is for the text)
        if self.on_controls && matches!(ch, ' ' | '\r' | '\t') {
            return;
        }
        self.on_controls = false;
        self.ed().char(ch);
        cx.timer(BLINK, Some(530));
        self.touch(cx);
    }

    /// The window's one native text field, on the field being typed in.
    fn place_field(&mut self) {
        let t = self.theme();
        let want = self.field.and_then(|f| self.field_rects.iter().find(|(g, _)| *g == f).map(|(_, r)| (f, *r)));
        match want {
            Some((f, r)) => {
                let end = if f == Field::Find { self.count_w } else { 0.0 };
                let inner = Rect { x: r.x + 12.0, y: r.y + 6.0, w: r.w - 24.0 - end, h: r.h - 12.0 };
                if self.field_shown != Some(f) {
                    let text = match f {
                        Field::Find => self.find.q.text.clone(),
                        Field::Replace => self.find.with.clone(),
                        Field::Goto => self.goto_text.clone(),
                    };
                    let len = text.encode_utf16().count();
                    let style = EditStyle {
                        fg: t.t1,
                        bg: t.fill.over(if f == Field::Goto { t.solid } else { t.bg }),
                        size: 13.0,
                        select: Some((0, len)),
                        placeholder: match f {
                            Field::Find => tr("Find").to_string(),
                            Field::Replace => tr("Replace with").to_string(),
                            Field::Goto => String::new(),
                        },
                        password: false,
                        multiline: false,
                    };
                    self.win.edit_show(inner, &text, &style);
                    if self.field_focus {
                        self.win.edit_focus();
                    } else {
                        unsafe {
                            let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(self.win.hwnd));
                        }
                    }
                    self.field_shown = Some(f);
                } else {
                    self.win.edit_place(inner);
                }
            }
            None => {
                if self.field_shown.is_some() {
                    self.win.edit_hide();
                    self.field_shown = None;
                }
            }
        }
    }

    fn click(&mut self, hit: Hit, p: Pt, clicks: u8, m: Mods, cx: &mut Cx) {
        match hit {
            Hit::Min => self.win.minimize(),
            Hit::Max => self.win.toggle_maximize(),
            Hit::Close => self.win.close(),
            Hit::Tab(i) => {
                self.active = i;
                self.settings = false;
                self.touch(cx);
            }
            Hit::TabClose(i) => self.close_tab(i, cx),
            Hit::NewTab => {
                self.new_tab();
                self.settings = false;
                self.touch(cx);
            }
            Hit::Tool(t) => self.tool(t, cx),
            Hit::Find(part) => match part {
                FindPart::Case => {
                    self.find.q.case = !self.find.q.case;
                    self.compile();
                }
                FindPart::Word => {
                    self.find.q.word = !self.find.q.word;
                    self.compile();
                }
                FindPart::Regex => {
                    self.find.q.regex = !self.find.q.regex;
                    self.compile();
                }
                FindPart::Tabs => self.find.all = !self.find.all,
                FindPart::Prev => {
                    self.find_step(true, None, cx);
                }
                FindPart::Next => {
                    self.find_step(false, None, cx);
                }
                FindPart::Close => self.close_find(cx),
                FindPart::Mode => {
                    self.find.replace = !self.find.replace;
                    if !self.find.replace && self.field == Some(Field::Replace) {
                        self.field = Some(Field::Find);
                    }
                }
                FindPart::One => self.replace_one(cx),
                FindPart::All => self.replace_all(cx),
            },
            Hit::Field(f) => {
                self.field = Some(f);
                self.field_focus = true;
                if self.field_shown == Some(f) {
                    self.win.edit_focus();
                }
                self.ed().focused = false;
            }
            Hit::Status(s) => match s {
                Status::Pos => self.open_goto(cx),
                Status::Zoom => self.set_zoom(1.0, cx),
                Status::Eol => self.eol_menu(cx),
                Status::Enc => self.enc_menu(cx),
            },
            Hit::Dialog(i) => self.dialog_choose(i, cx),
            Hit::Scrim | Hit::Scrollbar | Hit::Results | Hit::ResultsBar => {}
            Hit::Found(i) => self.go_to_result(i, cx),
            Hit::Menu(i) => self.menu_pick(i, cx),
            Hit::MenuShut => self.menu = None,
            Hit::Toggle(name) => self.toggle(name, cx),
            Hit::Choice(name, i) => self.choice(name, i, cx),
            Hit::Button(name) => self.button(name, cx),
            Hit::Back => self.open_settings(false, cx),
            Hit::Toast => self.toast = None,
            Hit::Editor => {
                self.field_focus = false;
                self.on_controls = false;
                let win = self.win;
                let ed = self.ed();
                ed.focused = true;
                if ed.mouse_down(p, clicks, m) {
                    cx.capture(true);
                }
                let _ = win;
                cx.timer(BLINK, Some(530));
            }
        }
        cx.repaint();
    }
}

impl Handler for App {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.paint_all(c, cx);
        self.place_field();
        let title = format!("{}{} - Plume Notepad", if self.tab().dirty() { "• " } else { "" }, self.tab().name());
        if title != self.last_title {
            self.win.set_title(&title);
            self.last_title = title;
        }
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::MouseMove { p, .. } => {
                if self.tab().ed.dragging() {
                    if self.ed().mouse_move(p) {
                        cx.repaint();
                    }
                    return;
                }
                if self.find.results.drag.is_some() {
                    self.find.results.drag_to(p.y);
                    return cx.repaint();
                }
                if self.drag.is_some() {
                    self.drag_to(p.y);
                    return cx.repaint();
                }
                let h = self.hits.at(p).cloned();
                let on_bar = self.ed().mouse_move(p);
                if h != self.hover || on_bar {
                    if let (Some(m), Some(Hit::Menu(i))) = (&mut self.menu, &h) {
                        m.sel = Some(*i);
                    }
                    self.hover = h;
                    cx.repaint();
                }
            }
            Event::MouseLeave => {
                self.hover = None;
                cx.repaint();
            }
            Event::MouseDown { p, button, clicks, mods } => {
                let h = self.hits.at(p).cloned();
                if button == Button::Middle {
                    if let Some(Hit::Tab(i)) = h {
                        self.close_tab(i, cx);
                    }
                    return;
                }
                if button == Button::Right && h == Some(Hit::Editor) && !self.tab().ed.on_bar(p) {
                    // (in the selection, it stays; elsewhere the caret goes there)
                    let ed = self.ed();
                    let (at, sel) = (ed.hit(p), ed.doc.sel);
                    if sel.is_empty() || at < sel.start() || at > sel.end() {
                        ed.doc.sel = Sel::at(at);
                        ed.doc.seal();
                    }
                    ed.focused = true;
                    self.field = None;
                    self.field_focus = false;
                    self.text_menu(p, cx);
                    return;
                }
                if button == Button::Right && h == Some(Hit::MenuShut) {
                    self.menu = None;
                    return cx.repaint();
                }
                if button != Button::Left {
                    return;
                }
                self.pressed = h.clone();
                if h == Some(Hit::Scrollbar) {
                    let (y, th) = self.thumb();
                    self.drag = Some(if (y..y + th).contains(&p.y) { p.y - y } else { th / 2.0 });
                    self.drag_to(p.y);
                    cx.capture(true);
                }
                if h == Some(Hit::ResultsBar) {
                    self.find.results.grab(p.y);
                    cx.capture(true);
                }
                if let Some(h) = h {
                    match h {
                        // the editor reacts at once, the others on release
                        Hit::Editor | Hit::Field(_) => self.click(h, p, clicks, mods, cx),
                        Hit::Tab(i) => self.click(Hit::Tab(i), p, clicks, mods, cx),
                        _ => {}
                    }
                }
                cx.repaint();
            }
            Event::MouseUp { p, button, mods } => {
                // (of every tab: Ctrl+Tab may have changed the one in front while the button was down)
                if self.tabs.iter_mut().fold(false, |was, t| t.ed.mouse_up() | was) {
                    cx.capture(false);
                    self.pressed = None;
                    cx.repaint();
                    return;
                }
                if button != Button::Left {
                    return;
                }
                if self.drag.take().is_some() | self.find.results.drag.take().is_some() {
                    cx.capture(false);
                }
                let h = self.hits.at(p).cloned();
                let pressed = self.pressed.take();
                if let Some(h) = h
                    && Some(&h) == pressed.as_ref()
                    && !matches!(h, Hit::Editor | Hit::Field(_) | Hit::Tab(_))
                {
                    self.click(h, p, 1, mods, cx);
                }
                cx.repaint();
            }
            Event::Wheel { p, dx, dy, mods } => {
                self.menu = None;
                if self.settings {
                    self.settings_scroll = (self.settings_scroll - dy * 60.0).clamp(0.0, self.settings_h.max(0.0));
                } else if mods.ctrl {
                    let z = self.sh.borrow().set.zoom + if dy > 0.0 { 0.1 } else { -0.1 };
                    self.set_zoom(z, cx);
                } else if matches!(self.hits.at(p), Some(Hit::Found(_) | Hit::Results | Hit::ResultsBar)) {
                    self.find.results.scroll -= dy * 60.0;
                } else if self.tab().ed.area.contains(p) || self.dialog.is_none() {
                    self.ed().wheel(dx, dy, mods.shift);
                }
                cx.repaint();
            }
            Event::Key { vk, mods, .. } => self.key(vk, mods, cx),
            Event::Char(ch) => self.char(ch, cx),
            Event::EditChanged(s) => {
                if let Some(f) = self.field {
                    self.field_changed(f, s, cx);
                }
            }
            Event::EditKey { vk, .. } if self.menu.is_some() => {
                self.menu_key(vk, cx);
                cx.handled();
            }
            Event::EditKey { vk, mods } => match (vk, self.field) {
                (0x0D, Some(Field::Goto)) => {
                    let text = self.win.edit_text().unwrap_or_default();
                    self.goto(&text, cx);
                }
                (0x1B, Some(Field::Goto)) => self.close_dialog(cx),
                (0x0D, Some(Field::Find)) => {
                    self.find_step(mods.shift, None, cx);
                }
                (0x0D, Some(Field::Replace)) => {
                    if mods.ctrl {
                        self.replace_all(cx);
                    } else {
                        self.replace_one(cx);
                    }
                }
                (0x26, Some(Field::Find)) => {
                    self.find_step(true, None, cx);
                }
                (0x28, Some(Field::Find)) => {
                    self.find_step(false, None, cx);
                }
                (0x09, Some(Field::Find)) if self.find.replace && !mods.shift => {
                    cx.handled();
                    self.field = Some(Field::Replace);
                    self.field_shown = None;
                    cx.repaint();
                }
                (0x09, Some(Field::Replace)) if mods.shift => {
                    cx.handled();
                    self.field = Some(Field::Find);
                    self.field_shown = None;
                    cx.repaint();
                }
                // (the window goes on with the control after the field; Esc goes back to the text)
                (0x09, _) => self.on_controls = !matches!(self.field, Some(Field::Goto)),
                (0x1B, _) => self.close_find(cx),
                _ => {}
            },
            Event::EditBlur => {
                self.field_focus = false;
                self.ed().focused = true;
                cx.repaint();
            }
            Event::Timer(BLINK) => {
                let e = self.ed();
                e.blink_on = !e.blink_on;
                self.count_words(true);
                cx.repaint();
            }
            Event::Timer(SAVE) => {
                cx.timer(SAVE, None);
                self.sh.borrow_mut().save_due = None;
                self.keep_texts(cx);
            }
            Event::Timer(SPELL) => {
                cx.timer(SPELL, None);
                self.spell_armed = false;
                let sp = self.speller.get_or_insert_with(|| Rc::new(RefCell::new(Speller::new()))).clone();
                let ed = self.ed();
                ed.speller = Some(sp);
                ed.check_words();
                cx.repaint();
            }
            Event::Timer(TOAST) => {
                if self.toast.as_ref().is_none_or(|(_, at)| at.elapsed().as_secs_f32() > TOAST_SECS) {
                    self.toast = None;
                    cx.timer(TOAST, None);
                }
                cx.repaint();
            }
            Event::Active(on) => {
                self.ed().focused = on && !self.field_focus;
                if on {
                    cx.timer(BLINK, Some(530));
                    self.check_disk(cx);
                    if let Some(note) = self.restore_note.take() {
                        self.say(note, cx);
                    }
                } else {
                    self.menu = None;
                    cx.timer(BLINK, None);
                    self.keep_texts(cx);
                }
                cx.repaint();
            }
            Event::Resized | Event::Scale => {
                self.ed().ensure_visible();
                cx.repaint();
            }
            Event::SystemTheme => {
                let t = model::theme_for(&self.sh.borrow().set);
                if t != self.sh.borrow().theme {
                    let dark = t.dark;
                    self.sh.borrow_mut().theme = t;
                    self.win.set_dark(dark);
                    pads::retheme(&self.sh);
                    cx.repaint();
                }
            }
            Event::Opened(msg) => self.opened(&msg, cx),
            // (Windows ends the program right after)
            Event::EndSession => {
                self.leave_question();
                self.flush();
            }
            // Explorer restarted: the icon near the clock is put back
            Event::TaskbarCreated => pads::refresh_tray(&self.sh),
            Event::Close => {
                self.leave_question();
                self.flush();
                self.waits.clear();
                pads::close_all_windows(&self.sh);
            }
            _ => {}
        }
    }

    fn area(&self, p: Pt) -> Area {
        if p.y >= TITLE_H {
            return Area::Client;
        }
        match self.hits.at(p) {
            Some(Hit::Max) => Area::MaxButton,
            Some(_) => Area::Control,
            None => Area::Caption,
        }
    }

    fn cursor(&self, p: Pt) -> Cursor {
        if matches!(self.hits.at(p), Some(Hit::Tab(_) | Hit::Toggle(_) | Hit::Choice(..) | Hit::Status(_) | Hit::Menu(_) | Hit::Found(_))) {
            Cursor::Hand
        } else {
            Cursor::Arrow
        }
    }

    fn field_back(&mut self, cx: &mut Cx) {
        self.field_focus = self.field.is_some();
        self.ed().focused = !self.field_focus;
        cx.repaint();
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

impl App {
    /// The text cursor goes over the text (plume-ui has no I-beam: the window's hook sets it).
    pub fn ibeam_at(&self, p: Pt) -> bool {
        let t = self.tab();
        self.dialog.is_none()
            && self.menu.is_none()
            && !self.settings
            && t.ed.area.contains(p)
            && !t.ed.on_bar(p)
            && matches!(self.hits.at(p), Some(Hit::Editor))
    }

    /// A message from another launch: "open\n<file>\n<file>", "wait\n<name>\n<file>", "show", "pad", "pads", "quit".
    pub fn opened(&mut self, msg: &str, cx: &mut Cx) {
        let mut lines = msg.lines();
        let noact = self.sh.borrow().noactivate;
        match lines.next().unwrap_or("") {
            "open" => {
                let files: Vec<String> = lines.map(str::to_string).filter(|l| !l.is_empty()).collect();
                if files.is_empty() && !self.tab().pristine() {
                    self.new_tab();
                }
                for f in files {
                    self.open_path(Path::new(&f), cx);
                }
                self.settings = false;
                sys::show(self.win.hwnd, true, !noact);
            }
            "new" => {
                self.new_tab();
                sys::show(self.win.hwnd, true, !noact);
            }
            "wait" => {
                if let (Some(name), Some(file)) = (lines.next(), lines.next()) {
                    self.wait_for(name, Path::new(file));
                }
            }
            "show" => sys::show(self.win.hwnd, true, !noact),
            "pad" => self.new_pad(cx),
            "pads" => {
                let sh = self.sh.clone();
                cx.after(move |_| pads::show_all(&sh, true));
            }
            "quit" => crate::quit(&self.sh),
            _ => {}
        }
        self.touch(cx);
    }
}

/// A test build can have a disk that takes its time (PLUME_NOTEPAD_TEST_SLOW_DISK, in ms).
fn test_slow_disk() {
    if cfg!(feature = "test-hook")
        && let Some(ms) = std::env::var("PLUME_NOTEPAD_TEST_SLOW_DISK").ok().and_then(|v| v.parse().ok())
    {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

/// A test build can ask for the form of another region than this PC's ("de-DE", "ja-JP"), to see it on screen.
fn test_region() -> Option<String> {
    if cfg!(feature = "test-hook") { std::env::var("PLUME_NOTEPAD_REGION").ok().filter(|r| !r.is_empty()) } else { None }
}

/// "<time without seconds> <short date>" in the formats of Windows' region on this PC (or of the region named, for
/// the tests); None if Windows gives none.
fn regional_stamp(t: &windows::Win32::Foundation::SYSTEMTIME, region: Option<&str>) -> Option<String> {
    use windows::Win32::Globalization::{DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS};
    use windows::core::PCWSTR;
    let name: Option<Vec<u16>> = region.map(|r| r.encode_utf16().chain(Some(0)).collect());
    let locale = name.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
    let (mut time, mut date) = ([0u16; 64], [0u16; 64]);
    let (nt, nd) = unsafe {
        (
            GetTimeFormatEx(locale, TIME_NOSECONDS, Some(t), PCWSTR::null(), Some(&mut time)),
            GetDateFormatEx(locale, DATE_SHORTDATE, Some(t), PCWSTR::null(), Some(&mut date), PCWSTR::null()),
        )
    };
    if nt <= 1 || nd <= 1 {
        return None;
    }
    // (recent versions of Windows put a narrow no-break space before AM and PM: a plain space in a text file)
    let clean =
        |b: &[u16], n: i32| String::from_utf16_lossy(&b[..n as usize - 1]).replace([char::from_u32(0x202f).unwrap(), char::from_u32(0xa0).unwrap()], " ");
    Some(format!("{} {}", clean(&time, nt), clean(&date, nd)))
}

#[cfg(test)]
mod find_tests {
    use super::*;

    /// NOTE-2: a search begun at line 200 of a tab, gone on in a tab of 3 lines, put the caret on a line that was not
    /// there, and the window closed at the next image.
    #[test]
    fn a_search_begun_in_another_tab_starts_at_the_caret() {
        let mut f = Find { origin: pos(200, 10), origin_tab: 1, ..Default::default() };
        let mut d = Doc::new("a\nbb\nccc");
        d.sel = Sel::at(pos(1, 1));
        assert_eq!(f.start_in(2, &d), pos(1, 1));
        // the caret moved with the search: it still starts from the same place
        d.sel = Sel::at(pos(2, 0));
        assert_eq!(f.start_in(2, &d), pos(1, 1));
        // the same tab, shorter now
        let mut f = Find { origin: pos(200, 10), origin_tab: 1, ..Default::default() };
        assert_eq!(f.start_in(1, &d), pos(2, 3));
    }
}

#[cfg(test)]
mod stamp_tests {
    /// Windows gives a time and a date for this PC's region, without seconds and without odd spaces.
    #[test]
    fn the_stamp_of_this_region() {
        let t = windows::Win32::Foundation::SYSTEMTIME { wYear: 2026, wMonth: 12, wDay: 6, wHour: 14, wMinute: 5, wSecond: 59, ..Default::default() };
        let s = super::regional_stamp(&t, None).expect("a time and a date");
        assert!(s.contains("05") && s.contains("2026") && !s.contains("59"), "{s}");
        assert!(s.is_ascii() || !s.contains(char::from_u32(0x202f).unwrap()), "{s}");
        assert!(s.starts_with("14:05") || s.starts_with("2:05") || s.starts_with("02:05"), "{s}");
    }

    /// Each region its own form: the hour clock, the order of day, month and year, and the sign between them.
    #[test]
    fn the_stamp_of_other_regions() {
        let t = windows::Win32::Foundation::SYSTEMTIME { wYear: 2026, wMonth: 12, wDay: 6, wHour: 14, wMinute: 5, wSecond: 59, ..Default::default() };
        let of = |region: &str| super::regional_stamp(&t, Some(region)).expect(region);
        assert_eq!(of("en-US"), "2:05 PM 12/6/2026");
        assert_eq!(of("en-GB"), "14:05 06/12/2026");
        assert_eq!(of("de-DE"), "14:05 06.12.2026");
        assert_eq!(of("fr-FR"), "14:05 06/12/2026");
        assert_eq!(of("ja-JP"), "14:05 2026/12/06");
        assert_eq!(of("it-IT"), "14:05 06/12/2026");
        assert_eq!(of("pt-BR"), "14:05 06/12/2026");
        // every language of the suite, and a few regions that write otherwise: a time, a date, no seconds, plain spaces
        for region in ["es-ES", "nl-NL", "pl-PL", "tr-TR", "zh-CN", "ko-KR", "sv-SE", "en-CA", "fr-CA", "hu-HU", "ru-RU", "ar-SA", "th-TH"] {
            let s = of(region);
            assert!(s.contains(' ') && !s.contains("59"), "{region}: {s}");
            assert!(!s.contains(char::from_u32(0x202f).unwrap()) && !s.contains(char::from_u32(0xa0).unwrap()), "{region}: {s}");
            println!("{region}: {s}");
        }
        // a region Windows does not know gives nothing (the app then writes its own plain form)
        assert_eq!(super::regional_stamp(&t, Some("xx-not-a-region-ZZ")), None);
    }
}
