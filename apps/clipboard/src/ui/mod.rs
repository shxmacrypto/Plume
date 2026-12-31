//! The main window: the whole history with its filters, the snippets, the settings.

mod draw;
pub mod menu;
mod paint;
pub mod panel;
mod settings_view;

use crate::{
    clip::{self, Ask, Captured, From, Read},
    i18n::{fill, tr},
    image,
    model::{self, CHECK, Model, NotKept, PRUNE, RETRY, REVEAL, SAVE, TOAST},
    ocr::Failure,
    page,
    settings::{self, Limit, Settings},
    store::{self, Filter, Snippet, Source},
};
use plume_ui::{Area, Button, Canvas, Cursor, Cx, Event, Handler, Hits, PaintCx, Pt, Rect, Window};
use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
    time::Instant,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL};

/// The list starts below the title row.
pub const LIST_TOP: f32 = 112.0;
/// How long a message stays at the bottom of the window.
pub const TOAST_SECS: f32 = 4.5;

/// A press on the eye shorter than this is a click: the item stays revealed for `REVEAL_SECS`.
const REVEAL_CLICK: f32 = 0.35;
const REVEAL_SECS: f32 = 5.0;

/// Another program holds the clipboard: how often it is asked again, a little later each time (about 3 seconds in all).
const RETRIES: u32 = 8;
/// How long after the last change a copy made in two steps is read, in milliseconds (`clip::in_two_steps`).
const SETTLE: u32 = 120;

/// A sensitive item shown in clear: while its eye is held down, or for a few seconds after a click on it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reveal {
    pub id: Option<u64>,
    down: Option<Instant>,
    until: Option<Instant>,
}

impl Reveal {
    pub fn shown(&self, id: u64) -> bool {
        self.id == Some(id) && (self.down.is_some() || self.until.is_some_and(|u| Instant::now() < u))
    }
    pub fn held(&self) -> bool {
        self.down.is_some()
    }
    pub fn press(&mut self, id: u64) {
        *self = Reveal { id: Some(id), down: Some(Instant::now()), until: None };
    }
    /// The eye is let go: a click keeps it revealed a moment (true: a timer must end it), a hold hides it now.
    pub fn release(&mut self) -> bool {
        match self.down.take() {
            Some(d) if d.elapsed().as_secs_f32() < REVEAL_CLICK => {
                self.until = Some(Instant::now() + std::time::Duration::from_secs_f32(REVEAL_SECS));
                true
            }
            _ => {
                *self = Reveal::default();
                false
            }
        }
    }
    /// The timer: false once it is hidden again.
    pub fn tick(&mut self) -> bool {
        if self.down.is_none() && self.until.is_none_or(|u| Instant::now() >= u) {
            *self = Reveal::default();
            return false;
        }
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    History(Filter),
    Snippets,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Search,
    Name,
    Trigger,
    Body,
    Ignored,
    /// A site to ignore.
    Site,
    /// The number of one's own of a limit (`App::typing`).
    Number,
}

/// A question asked over the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dialog {
    /// Before a sensitive item is pinned (kept forever): its id.
    Pin(u64),
    /// Before a limit is lowered under what the history holds: how many items would go.
    Lower { limit: Limit, to: u32, gone: usize },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Min,
    Max,
    Close,
    Nav(Page),
    Search,
    ClearSearch,
    Row(u64),
    RowPin(u64),
    RowCopy(u64),
    RowDelete(u64),
    /// Opens the link, or the folder of the files.
    RowOpen(u64),
    /// Reads the text of a picture.
    RowText(u64),
    /// Makes a snippet of a text.
    RowSnippet(u64),
    /// The eye of a sensitive item: held (or clicked) to see it.
    RowReveal(u64),
    ClearSecrets,
    DialogOk,
    DialogCancel,
    /// Behind a dialog: the rest of the window cannot be clicked.
    Scrim,
    RowUp(u64),
    RowDown(u64),
    Clear,
    OpenPanel,
    NewSnippet,
    Snippet(u64),
    Field(Field),
    Save,
    Cancel,
    DeleteSnippet,
    Toggle(&'static str),
    Choice(&'static str, usize),
    /// The Language setting: opens the list of languages.
    LangOpen,
    /// A limit of the history: opens its choices; one of them (0: none); a number of one's own.
    LimitOpen(Limit),
    LimitTo(Limit, u32),
    LimitType(Limit),
    /// The number typed is the limit.
    NumberOk,
    /// A line of the menu that is open.
    Menu(usize),
    /// A click outside the open menu: closes it.
    MenuShut,
    /// Shows only what comes from there; everything again.
    Only(Source),
    OnlyClear,
    /// Nothing copied there is kept any more.
    Ignore(Source),
    /// Plume Clipboard does not start with Windows: it does from now on; not said again.
    StartOn,
    StartNo,
    Hotkey,
    IgnoredRemove(usize),
    IgnoredAdd,
    SiteRemove(usize),
    SiteAdd,
    Toast,
    /// "Undo" in the message after an item was deleted.
    Undo,
    Scrollbar,
}

impl Hit {
    /// The item this place belongs to.
    pub fn item(&self) -> Option<u64> {
        match self {
            Hit::Row(i)
            | Hit::RowPin(i)
            | Hit::RowCopy(i)
            | Hit::RowDelete(i)
            | Hit::RowUp(i)
            | Hit::RowDown(i)
            | Hit::RowReveal(i)
            | Hit::RowOpen(i)
            | Hit::RowText(i)
            | Hit::RowSnippet(i) => Some(*i),
            _ => None,
        }
    }
}

/// The snippet being written or changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub id: Option<u64>,
    pub name: String,
    pub trigger: String,
    pub text: String,
}

pub struct App {
    pub win: Window,
    pub model: Rc<RefCell<Model>>,
    pub page: Page,
    pub query: String,
    /// The items of the page (ids), and what they were computed from.
    pub rows: Vec<u64>,
    rows_from: (u64, Page, String, Option<Source>),
    /// Where each one is, and what that was computed from.
    pub cells: Vec<paint::Cell>,
    pub cells_h: f32,
    cells_from: (u64, Page, String, Option<Source>, u32, u64),
    /// Only what comes from there is listed.
    pub only: Option<Source>,
    /// Where the page starts: lower when something is said above the history.
    pub list_top: f32,
    /// The item the arrow keys are on.
    pub sel: Option<u64>,
    pub hits: Hits<Hit>,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub scroll: f32,
    pub content_h: f32,
    pub view_h: f32,
    pub edit_for: Option<Field>,
    edit_shown: Option<Field>,
    pub field_rects: Vec<(Field, Rect)>,
    pub draft: Option<Draft>,
    pub ignored_text: String,
    pub site_text: String,
    /// The limit whose number is being typed, and what is typed.
    pub typing: Option<Limit>,
    pub number: String,
    pub capturing: bool,
    /// Why the keys just typed cannot be the shortcut.
    pub hotkey_error: Option<String>,
    pub confirm_clear: Option<Instant>,
    pub toast: Option<(String, Instant)>,
    /// The message is about an item deleted: it can be brought back.
    pub toast_undo: bool,
    /// The snippet just deleted and its place, while the message offers to bring it back.
    gone_snippet: Option<(usize, Snippet)>,
    /// The scroll bar is dragged: where in its thumb.
    pub drag: Option<f32>,
    pub reveal: Reveal,
    pub dialog: Option<Dialog>,
    retries: u32,
    /// Who made the last change of the clipboard.
    copied_by: clip::Owner,
    /// Thumbnails kept by the canvas, and the items on the screen (`forget_gone`).
    drawn: HashSet<u64>,
    drawn_from: u64,
    on_screen: Vec<u64>,
    pub quitting: Rc<Cell<bool>>,
    pub menu: Option<menu::Menu>,
}

pub fn with_app(h: &mut dyn Handler) -> Option<&mut App> {
    h.as_any().downcast_mut::<App>()
}

/// Why these keys cannot open the panel, if they cannot. `writes`: what they write on one of the person's keyboards.
fn refused(h: &crate::hotkey::Hotkey, writes: Option<char>) -> Option<String> {
    if let Some(c) = writes {
        Some(fill(tr("These keys write “{c}” on your keyboard: try others."), &[&c.to_string()]))
    } else if h.pastes() {
        Some(tr("Another app uses it: try other keys.").into())
    } else if !h.valid() {
        Some(tr("Use Ctrl or Alt with a letter, a digit or an F key.").into())
    } else {
        None
    }
}

/// The key under which a thumbnail is kept by a window's canvas.
pub fn thumb_key(id: u64) -> u64 {
    id | 1 << 62
}

/// How many thumbnails a window's canvas keeps.
const THUMBS: usize = 200;

/// Forgets the thumbnails of the items that are gone, and beyond `THUMBS` those that are not on the screen now. `from`: the
/// history they were last compared with.
pub fn forget_thumbs(c: &mut Canvas, m: &Model, drawn: &mut HashSet<u64>, from: &mut u64, on_screen: &[u64]) {
    if *from == m.version && drawn.len() <= THUMBS {
        return;
    }
    let there: HashSet<u64> = if drawn.len() > THUMBS { on_screen.iter().copied().collect() } else { m.store.items.iter().map(|i| i.id).collect() };
    drawn.retain(|id| {
        let keep = there.contains(id);
        if !keep {
            c.forget_image(thumb_key(*id));
        }
        keep
    });
    *from = m.version;
}

impl App {
    pub fn new(win: Window, model: Rc<RefCell<Model>>, quitting: Rc<Cell<bool>>) -> App {
        App {
            win,
            model,
            page: Page::History(Filter::All),
            query: String::new(),
            rows: Vec::new(),
            rows_from: (0, Page::Settings, String::new(), None),
            cells: Vec::new(),
            cells_h: 0.0,
            cells_from: (0, Page::Settings, String::new(), None, 0, 0),
            only: None,
            list_top: LIST_TOP,
            sel: None,
            hits: Hits::default(),
            hover: None,
            pressed: None,
            scroll: 0.0,
            content_h: 0.0,
            view_h: 0.0,
            edit_for: None,
            edit_shown: None,
            field_rects: Vec::new(),
            draft: None,
            ignored_text: String::new(),
            site_text: String::new(),
            typing: None,
            number: String::new(),
            capturing: false,
            hotkey_error: None,
            confirm_clear: None,
            toast: None,
            toast_undo: false,
            gone_snippet: None,
            drag: None,
            reveal: Reveal::default(),
            dialog: None,
            retries: 0,
            copied_by: Default::default(),
            drawn: HashSet::new(),
            drawn_from: 0,
            on_screen: Vec::new(),
            quitting,
            menu: None,
        }
    }

    pub fn say(&mut self, text: impl Into<String>, cx: &mut Cx) {
        let text = text.into();
        plume_ui::access::say(self.win.hwnd, &text);
        self.toast = Some((text, Instant::now()));
        self.toast_undo = false;
        self.gone_snippet = None;
        cx.timer(TOAST, Some(50));
        cx.repaint();
    }

    /// The page's items, computed again when the history, the page or the search changed.
    pub fn refresh_rows(&mut self) {
        let m = self.model.borrow();
        let key = (m.version, self.page, self.query.clone(), self.only.clone());
        if key == self.rows_from {
            return;
        }
        self.rows = match self.page {
            Page::History(f) => m.store.search(&self.query, f),
            _ => Vec::new(),
        };
        if let Some(from) = &self.only {
            let theirs: HashSet<u64> = m.store.items.iter().filter(|i| from.gave(i)).map(|i| i.id).collect();
            self.rows.retain(|id| theirs.contains(id));
        }
        if self.sel.is_some_and(|s| !self.rows.contains(&s)) {
            self.sel = None;
        }
        self.rows_from = key;
    }

    /// Where the page's items are in a width `w`, computed again when they, the width or the day changed.
    fn place_rows(&mut self, store: &store::Store, w: f32, days: paint::Days) {
        let key = (self.rows_from.0, self.page, self.query.clone(), self.only.clone(), w.to_bits(), days.today);
        if key == self.cells_from && self.cells.len() == self.rows.len() {
            return;
        }
        let at: std::collections::HashMap<u64, u64> = store.items.iter().map(|i| (i.id, i.at)).collect();
        let at: Vec<u64> = self.rows.iter().map(|id| at.get(id).copied().unwrap_or(0)).collect();
        (self.cells, self.cells_h) = paint::cells(&at, w, days, self.page != Page::History(Filter::Pinned), self.grid());
        self.cells_from = key;
    }

    /// The arrow keys: to the item `d` further.
    fn step(&mut self, d: isize, cx: &mut Cx) {
        self.refresh_rows();
        if self.rows.is_empty() {
            return;
        }
        let at = self.sel.and_then(|s| self.rows.iter().position(|r| *r == s));
        let i = match at {
            Some(i) => (i as isize + d).clamp(0, self.rows.len() as isize - 1) as usize,
            None => 0,
        };
        self.sel = Some(self.rows[i]);
        if let Some(k) = self.cells.get(i) {
            let top = if k.day.is_some() || i == 0 { (k.r.y - 34.0).max(0.0) } else { k.r.y - 4.0 };
            if top < self.scroll {
                self.scroll = top;
            } else if k.r.bottom() + 12.0 > self.scroll + self.view_h {
                self.scroll = k.r.bottom() + 12.0 - self.view_h;
            }
        }
        cx.repaint();
    }

    /// Deletes an item; the message can bring it back.
    fn delete(&mut self, id: u64, cx: &mut Cx) {
        // the keyboard goes on with the next one
        if self.sel == Some(id) {
            let i = self.rows.iter().position(|r| *r == id).unwrap_or(0);
            self.sel = self.rows.get(i + 1).or(i.checked_sub(1).and_then(|i| self.rows.get(i))).copied();
        }
        self.model.borrow_mut().remove(id);
        self.say(tr("Deleted"), cx);
        self.toast_undo = self.model.borrow().can_undo();
    }

    fn undo(&mut self, cx: &mut Cx) {
        if let Some((pos, s)) = self.gone_snippet.take() {
            let mut m = self.model.borrow_mut();
            m.store.restore_snippet(pos, s);
            m.changed();
            self.toast = None;
            return cx.repaint();
        }
        let back = self.model.borrow_mut().undo_remove();
        if let Some(id) = back {
            self.sel = Some(id);
            self.toast = None;
            cx.repaint();
        }
    }

    /// No new shortcut is waited for any more: the one of the settings works again.
    pub fn end_capture(&mut self) {
        if self.capturing {
            self.capturing = false;
            self.model.borrow_mut().register_hotkey();
            self.win.repaint();
        }
    }

    /// Whether the open snippet holds something that is not saved: typed, or taken from the history.
    fn draft_unsaved(&self) -> bool {
        let Some(d) = &self.draft else { return false };
        let m = self.model.borrow();
        let saved = d.id.and_then(|id| m.store.snippet(id)).map(|s| [&s.name, &s.trigger, &s.text]);
        saved.map_or(![&d.name, &d.trigger, &d.text].iter().all(|t| t.is_empty()), |s| s != [&d.name, &d.trigger, &d.text])
    }

    pub fn go(&mut self, p: Page, cx: &mut Cx) {
        self.menu = None;
        self.end_capture();
        // (Plume Suite and Windows can switch it too)
        self.model.borrow_mut().autostart = crate::sys::autostart();
        if self.page != p {
            self.typing = None;
            self.page = p;
            self.scroll = 0.0;
            self.sel = None;
            // (what is being written waits for the person on the page of the snippets)
            if !self.draft_unsaved() {
                self.draft = None;
            }
            self.hotkey_error = None;
            if !matches!(p, Page::History(_)) && self.edit_for == Some(Field::Search) {
                self.edit_for = None;
            }
            if self.edit_for.is_some_and(|f| f != Field::Search) {
                self.edit_for = None;
            }
        }
        cx.repaint();
    }

    // ---- the clipboard ----

    /// Windows says the clipboard changed.
    pub fn on_clipboard(&mut self, cx: &mut Cx) {
        self.retries = 0;
        self.copied_by = clip::owner_now();
        cx.timer(RETRY, None);
        if clip::in_two_steps() {
            // (each change starts the wait again)
            cx.timer(RETRY, Some(SETTLE));
        } else {
            self.read_clipboard(cx);
        }
    }

    fn read_clipboard(&mut self, cx: &mut Cx) {
        // (a copy of them: Windows can call the window while it waits for the other program to give what it has)
        let (set, seen) = {
            let m = self.model.borrow();
            (m.set.clone(), m.seen)
        };
        let (n, read) =
            clip::read(self.win.hwnd, &Ask { images: set.images, files: set.files, seen, first: Some(&self.copied_by), refuse: &|from| set.refuse(from) });
        let mut m = self.model.borrow_mut();
        match read {
            // another program holds the clipboard, or has not given yet what it put there: a few tries, a moment apart
            Read::Busy | Read::Late => {
                if self.retries < RETRIES {
                    self.retries += 1;
                    cx.timer(RETRY, Some(80 * self.retries));
                } else {
                    m.note(if read == Read::Busy { "skipped: another program holds the clipboard" } else { "skipped: its program did not give it" });
                }
            }
            Read::Known => m.seen = n,
            Read::Skip(why) => {
                m.seen = n;
                m.note(format!("skipped: {why}"));
            }
            Read::Got(c) => {
                m.seen = n;
                m.seen_app(&c.from.app, &c.from.path);
                drop(m);
                self.ingest(c.what, c.from, cx);
            }
        }
    }

    /// Keeps what was read (or what a test gives). A picture is turned into PNG on another thread.
    pub fn ingest(&mut self, c: Captured, from: From, cx: &mut Cx) {
        match c {
            Captured::Text { text, html, rtf } => {
                self.model.borrow_mut().add_text(text, html, rtf, &from);
            }
            Captured::Files(list) => {
                self.model.borrow_mut().add_files(list, &from);
            }
            Captured::Image { data, png } => {
                let sender = cx.sender();
                std::thread::spawn(move || {
                    image::init_thread();
                    let pixels = if png { image::decode(&data) } else { image::decode_dib(&data) };
                    let Some(b) = pixels else { return };
                    let mut hash_input = Vec::with_capacity(b.px.len() + 8);
                    hash_input.extend_from_slice(&b.w.to_le_bytes());
                    hash_input.extend_from_slice(&b.h.to_le_bytes());
                    hash_input.extend_from_slice(&b.px);
                    let hash = store::hash(store::Kind::Image, &hash_input);
                    let (Some(full), Some(thumb)) = (image::encode_png(&b), image::thumb_png(&b)) else { return };
                    sender.send(move |h, cx| {
                        if let Some(a) = with_app(h) {
                            let r = a.model.borrow_mut().add_image(b.w, b.h, hash, &full, &thumb, &from);
                            if r == Err(NotKept::NotSaved) {
                                a.say(tr("The picture could not be saved: is the disk full?"), cx);
                            }
                        }
                    });
                });
            }
        }
        cx.repaint();
    }

    /// An item clicked in the window: back on the clipboard.
    pub fn copy(&mut self, id: u64, cx: &mut Cx) {
        let ok = self.model.borrow_mut().put(id, false);
        self.say(if ok { tr("Copied") } else { tr("Could not copy") }, cx);
    }

    /// The text of a picture is read: it goes on the clipboard, and the window the person is in says so.
    pub fn text_read(&mut self, id: u64, read: Result<String, Failure>, cx: &mut Cx) {
        let (panel, words, new) = {
            let mut m = self.model.borrow_mut();
            m.reading = None;
            let (words, new) = match read {
                Ok(t) if t.trim().is_empty() => (tr("No text in this picture"), None),
                Ok(t) => match m.take_text(id, t) {
                    (true, new) => (tr("Its text is copied"), new),
                    (false, new) => (tr("Could not copy"), new),
                },
                Err(Failure::NoLanguage) => (tr("Windows has no reader for your languages: add one in its language settings."), None),
                Err(Failure::Failed) => (tr("The text could not be read"), None),
            };
            m.note(format!("text of #{id}: {} (#{})", if new.is_some() { "kept" } else { "not kept" }, new.unwrap_or(0)));
            (m.panel, words, new)
        };
        let told = panel.and_then(|p| p.with(|h, cx| h.as_any().downcast_mut::<panel::Panel>().is_some_and(|p| p.text_read(words, new, cx))));
        if told != Some(true) {
            self.say(words, cx);
        }
    }

    pub fn open_panel(&mut self) {
        let panel = self.model.borrow().panel;
        if let Some(p) = panel {
            let (target, at) = panel::anchor();
            p.with(|h, cx| {
                if let Some(pn) = h.as_any().downcast_mut::<panel::Panel>() {
                    pn.open(target, Some(at), cx);
                }
            });
        }
    }

    // ---- settings ----

    /// A setting changed: everything that depends on it follows.
    pub fn settings_changed(&mut self, old: &Settings, cx: &mut Cx) {
        let mut m = self.model.borrow_mut();
        if m.set.lang != old.lang {
            crate::i18n::set(&m.set.lang);
        }
        if m.set.theme != old.theme {
            m.theme = model::theme_for(&m.set);
            let dark = m.theme.dark;
            self.win.set_dark(dark);
            if let Some(p) = m.panel {
                p.set_dark(dark);
                p.repaint();
            }
        }
        if m.set.encrypt != old.encrypt {
            m.reseal();
        }
        if m.set.hotkey != old.hotkey {
            m.register_hotkey();
        }
        if (m.set.hide_passwords, m.set.hide_ips, m.set.hide_keys) != (old.hide_passwords, old.hide_ips, old.hide_keys) {
            m.reclassify();
        }
        if m.set.never_keep_secrets && !old.never_keep_secrets && m.store.items.iter().any(|i| i.secret.is_some() && i.pin.is_none()) {
            // "never keep" from now on: those already kept go too (pinned ones stay, the user chose them)
            m.store.items.retain(|i| i.secret.is_none() || i.pin.is_some());
            m.changed();
        }
        if m.set.limits() != old.limits() && m.prune_now() {
            m.changed();
        }
        m.save_settings();
        drop(m);
        let tip = self.tray_tip();
        crate::sys::tray_tip(self.win.hwnd, &tip);
        cx.repaint();
    }

    pub fn change_setting(&mut self, f: impl FnOnce(&mut Settings), cx: &mut Cx) {
        let old = self.model.borrow().set.clone();
        f(&mut self.model.borrow_mut().set);
        self.settings_changed(&old, cx);
    }

    pub fn tray_tip(&self) -> String {
        let m = self.model.borrow();
        let mut s = "Plume Clipboard".to_string();
        if m.set.paused {
            s.push_str(" — ");
            s.push_str(tr("Paused"));
        } else if m.unsaved {
            s.push_str(" — ");
            s.push_str(tr("Not saved"));
        } else if let Some(h) = m.hotkey.filter(|_| m.hotkey_ok) {
            s.push_str(" — ");
            s.push_str(&h.label());
        }
        s
    }

    pub fn add_ignored(&mut self, cx: &mut Cx) {
        let Some(app) = settings::clean_app(&self.ignored_text) else { return };
        self.change_setting(
            |s| {
                if !s.ignored.contains(&app) {
                    s.ignored.push(app);
                }
            },
            cx,
        );
        self.ignored_text.clear();
        self.win.edit_set_text("");
    }

    pub fn add_site(&mut self, cx: &mut Cx) {
        let Some(site) = page::clean_site(&self.site_text) else {
            if !self.site_text.trim().is_empty() {
                self.say(tr("Type a site like example.com"), cx);
            }
            return;
        };
        self.ignore(Source::Site(site), cx);
        self.site_text.clear();
        self.win.edit_set_text("");
    }

    /// Nothing copied there is kept from now on. What was kept stays.
    fn ignore(&mut self, from: Source, cx: &mut Cx) {
        self.change_setting(
            |s| match from {
                Source::App(a) if !s.ignores(&a) => s.ignored.push(a),
                Source::Site(a) if !s.ignores_site(&a) => s.ignored_sites.push(a),
                _ => {}
            },
            cx,
        );
    }

    /// A limit of the history chosen or typed. If it is under what the history holds, how many items would go is said first.
    fn limit_to(&mut self, limit: Limit, to: u32, cx: &mut Cx) {
        self.typing = None;
        if self.edit_for == Some(Field::Number) {
            self.edit_for = None;
        }
        let gone = {
            let m = self.model.borrow();
            let mut new = m.set.clone();
            limit.set(&mut new, to);
            let now = store::now();
            m.store.over(&new.limits(), now).saturating_sub(m.store.over(&m.set.limits(), now))
        };
        if gone > 0 {
            self.dialog = Some(Dialog::Lower { limit, to, gone });
            cx.repaint();
        } else {
            self.change_setting(|s| limit.set(s, to), cx);
        }
    }

    fn number_ok(&mut self, cx: &mut Cx) {
        let Some(limit) = self.typing else { return };
        match limit.typed(&self.number) {
            Some(n) => self.limit_to(limit, n, cx),
            None => {
                let (min, max) = limit.range();
                self.say(fill(tr("Type a number from {a} to {b}"), &[&min.to_string(), &max.to_string()]), cx);
            }
        }
    }

    /// The window says once that Plume Clipboard does not start with Windows.
    pub fn start_banner(&self) -> bool {
        let m = self.model.borrow();
        matches!(self.page, Page::History(_)) && !m.autostart && !m.set.start_told
    }

    pub fn save_draft(&mut self, cx: &mut Cx) {
        let Some(d) = self.draft.take() else { return };
        if d.name.trim().is_empty() && d.text.is_empty() {
            return;
        }
        let name = if d.name.trim().is_empty() { d.text.lines().next().unwrap_or("").chars().take(40).collect() } else { d.name.clone() };
        let mut m = self.model.borrow_mut();
        m.store.save_snippet(d.id, &name, &d.trigger, &d.text);
        m.note(format!("snippet saved {}", d.trigger));
        m.changed();
        drop(m);
        self.edit_for = None;
        self.say(tr("Snippet saved"), cx);
    }

    pub fn quit(&mut self, cx: &mut Cx) {
        self.quitting.set(true);
        let panel = self.model.borrow().panel;
        cx.after(move |w| {
            if let Some(p) = panel {
                p.close();
            }
            w.close();
        });
    }

    // ---- events ----

    pub(super) fn act(&mut self, h: Hit, cx: &mut Cx) {
        match h {
            Hit::Min => self.win.minimize(),
            Hit::Max => self.win.toggle_maximize(),
            Hit::Close => self.win.close(),
            Hit::Nav(p) => self.go(p, cx),
            Hit::Search => {
                self.edit_for = Some(Field::Search);
                cx.repaint();
            }
            Hit::ClearSearch => {
                self.query.clear();
                self.win.edit_set_text("");
                self.edit_for = None;
            }
            Hit::Row(id) | Hit::RowCopy(id) => self.copy(id, cx),
            Hit::RowPin(id) => {
                let (on, secret) = self.model.borrow().store.get(id).map_or((false, false), |i| (i.pin.is_none(), i.secret.is_some()));
                // a sensitive item is kept forever only if the user says so
                if on && secret {
                    self.dialog = Some(Dialog::Pin(id));
                    cx.repaint();
                    return;
                }
                self.model.borrow_mut().set_pin(id, on);
                self.say(if on { tr("Pinned: kept forever") } else { tr("Unpinned") }, cx);
            }
            Hit::RowDelete(id) => self.delete(id, cx),
            Hit::Undo => self.undo(cx),
            // (Ctrl+Enter on a text)
            Hit::RowOpen(id) if !self.model.borrow().store.get(id).is_some_and(|i| i.can_open()) => self.say(tr("Could not open it"), cx),
            Hit::RowOpen(id) => {
                self.model.borrow().open_item(id, cx.sender(), |ok, h, cx| {
                    if let Some(a) = with_app(h).filter(|_| !ok) {
                        a.say(tr("Could not open it"), cx);
                    }
                });
            }
            Hit::RowText(id) => {
                if self.model.borrow_mut().read_picture(id) {
                    self.say(tr("Reading the text…"), cx);
                }
            }
            Hit::RowSnippet(id) => {
                let text = self.model.borrow().store.get(id).map(|i| i.text.clone());
                if let Some(text) = text {
                    // (the one being written gives its place: it is saved, not lost)
                    if self.draft_unsaved() {
                        self.save_draft(cx);
                    }
                    self.go(Page::Snippets, cx);
                    let name = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(40).collect();
                    self.draft = Some(Draft { name, text, ..Draft::default() });
                    self.edit_for = Some(Field::Name);
                    cx.repaint();
                }
            }
            Hit::RowUp(id) | Hit::RowDown(id) => {
                let d = if matches!(h, Hit::RowUp(_)) { -1 } else { 1 };
                let mut m = self.model.borrow_mut();
                m.store.move_pin(id, d);
                m.changed();
            }
            Hit::Clear => {
                if self.confirm_clear.is_some_and(|t| t.elapsed().as_secs_f32() < 4.0) {
                    self.confirm_clear = None;
                    self.model.borrow_mut().clear();
                    self.say(tr("History cleared"), cx);
                } else {
                    self.confirm_clear = Some(Instant::now());
                }
            }
            Hit::OpenPanel => self.open_panel(),
            Hit::NewSnippet => {
                self.draft = Some(Draft::default());
                self.edit_for = Some(Field::Name);
            }
            Hit::Snippet(id) => {
                if let Some(s) = self.model.borrow().store.snippet(id) {
                    self.draft = Some(Draft { id: Some(id), name: s.name.clone(), trigger: s.trigger.clone(), text: s.text.clone() });
                }
                self.edit_for = None;
            }
            Hit::Field(f) => {
                self.edit_for = Some(f);
            }
            Hit::Save => self.save_draft(cx),
            Hit::Cancel => {
                self.draft = None;
                self.edit_for = None;
            }
            Hit::DeleteSnippet => {
                if let Some(id) = self.draft.take().and_then(|d| d.id) {
                    let mut m = self.model.borrow_mut();
                    let gone = m.store.remove_snippet(id);
                    m.changed();
                    drop(m);
                    self.say(tr("Deleted"), cx);
                    self.toast_undo = gone.is_some();
                    self.gone_snippet = gone;
                }
                self.edit_for = None;
            }
            Hit::Toggle(name) => self.toggle(name, cx),
            Hit::Choice(name, i) => self.choose(name, i, cx),
            Hit::LangOpen => self.drop_menu(menu::MenuOf::Lang),
            Hit::LimitOpen(l) => self.drop_menu(menu::MenuOf::Limit(l)),
            Hit::Menu(i) => {
                let hit = self.menu_lines().into_iter().nth(i).and_then(|l| l.hit);
                self.menu = None;
                if let Some(hit) = hit {
                    self.act(hit, cx);
                }
            }
            Hit::MenuShut => self.menu = None,
            Hit::LimitTo(l, n) => self.limit_to(l, n, cx),
            Hit::LimitType(l) => {
                let now = l.get(&self.model.borrow().set);
                self.number = if now > 0 { now.to_string() } else { String::new() };
                self.typing = Some(l);
                self.edit_for = Some(Field::Number);
            }
            Hit::NumberOk => self.number_ok(cx),
            Hit::Only(from) => {
                self.only = if self.only.as_ref() == Some(&from) { None } else { Some(from) };
                self.scroll = 0.0;
            }
            Hit::OnlyClear => {
                self.only = None;
                self.scroll = 0.0;
            }
            Hit::Ignore(from) => {
                let name = menu::source_name(&self.model.borrow(), &from);
                self.ignore(from, cx);
                self.say(fill(tr("Nothing copied in {name} is kept from now on"), &[&name]), cx);
            }
            Hit::StartOn => {
                let on = crate::sys::set_autostart(true);
                self.model.borrow_mut().autostart = crate::sys::autostart();
                self.say(if on { tr("Plume Clipboard starts with Windows from now on") } else { tr("Windows did not allow it") }, cx);
            }
            Hit::StartNo => self.change_setting(|s| s.start_told = true, cx),
            Hit::Hotkey => {
                self.hotkey_error = None;
                if self.capturing {
                    self.end_capture();
                } else {
                    // while a new shortcut is typed, the old one must not open the panel
                    self.capturing = true;
                    crate::hotkey::unregister(self.win.hwnd);
                }
            }
            Hit::IgnoredRemove(i) => self.change_setting(
                |s| {
                    if i < s.ignored.len() {
                        s.ignored.remove(i);
                    }
                },
                cx,
            ),
            Hit::IgnoredAdd => self.add_ignored(cx),
            Hit::SiteRemove(i) => self.change_setting(
                |s| {
                    if i < s.ignored_sites.len() {
                        s.ignored_sites.remove(i);
                    }
                },
                cx,
            ),
            Hit::SiteAdd => self.add_site(cx),
            Hit::Toast => {
                self.toast = None;
                self.gone_snippet = None;
            }
            Hit::RowReveal(_) | Hit::Scrim | Hit::Scrollbar => {}
            Hit::ClearSecrets => {
                let n = self.model.borrow_mut().clear_secrets();
                self.say(fill(tr("{n} sensitive items cleared"), &[&n.to_string()]), cx);
            }
            Hit::DialogOk => match self.dialog.take() {
                Some(Dialog::Pin(id)) => {
                    self.model.borrow_mut().set_pin(id, true);
                    self.say(tr("Pinned: kept forever"), cx);
                }
                Some(Dialog::Lower { limit, to, .. }) => self.change_setting(|s| limit.set(s, to), cx),
                None => {}
            },
            Hit::DialogCancel => self.dialog = None,
        }
        cx.repaint();
    }

    /// A click done from outside the window (the icon's menu).
    pub fn act_public(&mut self, h: Hit, cx: &mut Cx) {
        self.act(h, cx);
    }

    fn toggle(&mut self, name: &str, cx: &mut Cx) {
        if name == "autostart" {
            let on = !self.model.borrow().autostart;
            crate::sys::set_autostart(on);
            self.model.borrow_mut().autostart = crate::sys::autostart();
            // (turned off here on purpose: the window does not ask for it again)
            if !on {
                self.change_setting(|s| s.start_told = true, cx);
            }
            cx.repaint();
            return;
        }
        self.change_setting(
            |s| match name {
                "images" => s.images = !s.images,
                "files" => s.files = !s.files,
                "encrypt" => s.encrypt = !s.encrypt,
                "paste" => s.paste = !s.paste,
                "paused" => s.paused = !s.paused,
                "hide_passwords" => s.hide_passwords = !s.hide_passwords,
                "hide_ips" => s.hide_ips = !s.hide_ips,
                "hide_keys" => s.hide_keys = !s.hide_keys,
                "never_keep_secrets" => s.never_keep_secrets = !s.never_keep_secrets,
                _ => {}
            },
            cx,
        );
    }

    fn choose(&mut self, name: &str, i: usize, cx: &mut Cx) {
        self.change_setting(
            |s| match name {
                "theme" => s.theme = ["system", "dark", "light"][i.min(2)].into(),
                "lang" => {
                    let choices = settings_view::lang_choices();
                    s.lang = choices[i.min(choices.len() - 1)].0.into();
                }
                "image_mb" => s.max_image_mb = settings::IMAGE_MB[i.min(settings::IMAGE_MB.len() - 1)],
                "secret_minutes" => s.secret_minutes = settings::SECRET_MINUTES[i.min(settings::SECRET_MINUTES.len() - 1)],
                _ => {}
            },
            cx,
        );
    }

    fn key(&mut self, vk: u16, mods: plume_ui::Mods, cx: &mut Cx) {
        if self.capturing {
            // the new shortcut: a key with Ctrl or Alt (Escape gives up)
            if vk == 0x1B {
                self.hotkey_error = None;
                self.end_capture();
            } else if !matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5) {
                // (Ctrl+Alt, or AltGr, with a key that writes a character is not told as Ctrl)
                let ctrl = mods.ctrl || mods.alt && unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                let h = crate::hotkey::Hotkey { ctrl, shift: mods.shift, alt: mods.alt, win: false, vk };
                let writes = if ctrl && mods.alt { plume_ui::window::altgr_character(vk, mods.shift) } else { None };
                self.hotkey_error = refused(&h, writes);
                if self.hotkey_error.is_none() {
                    let label = h.label();
                    self.change_setting(|s| s.hotkey = label, cx);
                    self.end_capture();
                    if !self.model.borrow().hotkey_ok {
                        self.hotkey_error = Some(tr("Another app uses it: try other keys.").into());
                    }
                }
            }
            cx.handled();
            cx.repaint();
            return;
        }
        if self.menu.is_some() {
            self.menu_key(vk, cx);
            cx.handled();
            return;
        }
        match vk {
            // Ctrl+F: the search
            0x46 if mods.ctrl && matches!(self.page, Page::History(_)) => {
                self.edit_for = Some(Field::Search);
                cx.handled();
            }
            0x1B if self.dialog.is_some() => {
                self.dialog = None;
                cx.handled();
            }
            0x0D if self.dialog.is_some() => {
                self.act(Hit::DialogOk, cx);
                cx.handled();
            }
            0x1B => {
                if self.page == Page::Snippets && self.draft.is_some() {
                    self.draft = None;
                    self.edit_for = None;
                }
                self.sel = None;
                cx.handled();
            }
            // Ctrl+Z: what was just deleted
            0x5A if mods.ctrl && (self.gone_snippet.is_some() || self.model.borrow().can_undo()) => {
                self.undo(cx);
                cx.handled();
            }
            0x25..=0x28 if self.on_history() && (self.grid() || matches!(vk, 0x26 | 0x28)) => {
                let n = if self.grid() { self.cells.iter().take_while(|k| k.r.y == self.cells[0].r.y).count().max(1) as isize } else { 1 };
                let d = match vk {
                    0x26 => -n,
                    0x28 => n,
                    0x25 => -1,
                    _ => 1,
                };
                self.step(d, cx);
                cx.handled();
            }
            0x0D | 0x20 if self.on_history() && self.sel.is_some() => {
                if let Some(id) = self.sel {
                    self.act(if mods.ctrl { Hit::RowOpen(id) } else { Hit::RowCopy(id) }, cx);
                }
                cx.handled();
            }
            0x2E if self.on_history() && self.sel.is_some() => {
                if let Some(id) = self.sel {
                    self.delete(id, cx);
                }
                cx.handled();
            }
            // Ctrl+P: pin or unpin
            0x50 if mods.ctrl && self.on_history() && self.sel.is_some() => {
                if let Some(id) = self.sel {
                    self.act(Hit::RowPin(id), cx);
                }
                cx.handled();
            }
            // the Menu key, or Shift+F10
            0x5D | 0x79 if (vk == 0x5D || mods.shift) && self.on_history() && self.sel.is_some() => {
                if let Some(id) = self.sel {
                    self.row_menu(id, None, cx);
                }
                cx.handled();
            }
            0x24 => self.scroll = 0.0,
            0x23 => self.scroll = (self.content_h - self.view_h).max(0.0),
            0x21 => self.scroll = (self.scroll - self.view_h * 0.9).max(0.0),
            0x22 => self.scroll = (self.scroll + self.view_h * 0.9).min((self.content_h - self.view_h).max(0.0)),
            _ => return,
        }
        cx.repaint();
    }

    fn on_history(&self) -> bool {
        matches!(self.page, Page::History(_)) && self.dialog.is_none()
    }

    fn edit_changed(&mut self, text: String, cx: &mut Cx) {
        match self.edit_for {
            Some(Field::Search) => {
                self.query = text;
                self.scroll = 0.0;
            }
            Some(Field::Name) => {
                if let Some(d) = &mut self.draft {
                    d.name = text;
                }
            }
            Some(Field::Trigger) => {
                if let Some(d) = &mut self.draft {
                    d.trigger = text;
                }
            }
            Some(Field::Body) => {
                if let Some(d) = &mut self.draft {
                    d.text = text;
                }
            }
            Some(Field::Ignored) => self.ignored_text = text,
            Some(Field::Site) => self.site_text = text,
            Some(Field::Number) => self.number = text,
            None => {}
        }
        cx.repaint();
    }

    fn edit_key(&mut self, vk: u16, mods: plume_ui::Mods, cx: &mut Cx) {
        match (self.edit_for, vk) {
            (Some(Field::Search), 0x1B) => {
                cx.handled();
                if self.query.is_empty() {
                    self.edit_for = None;
                } else {
                    self.query.clear();
                    self.win.edit_set_text("");
                }
            }
            // from the search down into the list
            (Some(Field::Search), 0x28 | 0x0D) => {
                self.edit_for = None;
                self.sel = None;
                unsafe {
                    let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(self.win.hwnd));
                }
                self.step(0, cx);
            }
            (Some(Field::Name), 0x0D) => self.edit_for = Some(Field::Trigger),
            (Some(Field::Name), 0x09) if !mods.shift => {
                self.edit_for = Some(Field::Trigger);
                cx.handled();
            }
            (Some(Field::Trigger), 0x0D) => self.edit_for = Some(Field::Body),
            (Some(Field::Trigger), 0x09) => {
                self.edit_for = Some(if mods.shift { Field::Name } else { Field::Body });
                cx.handled();
            }
            (Some(Field::Body), 0x09) if mods.shift => {
                self.edit_for = Some(Field::Trigger);
                cx.handled();
            }
            (Some(Field::Body), 0x0D) if mods.ctrl => self.save_draft(cx),
            (Some(Field::Ignored), 0x0D) => self.add_ignored(cx),
            (Some(Field::Site), 0x0D) => self.add_site(cx),
            (Some(Field::Number), 0x0D) => self.number_ok(cx),
            (Some(Field::Number), 0x1B) => {
                self.edit_for = None;
                self.typing = None;
            }
            (Some(_), 0x1B) => self.edit_for = None,
            _ => {}
        }
        cx.repaint();
    }

    /// The scroll bar's thumb: its top and its height.
    fn thumb(&self) -> (f32, f32) {
        let h = (self.view_h * self.view_h / self.content_h.max(1.0)).max(36.0);
        (self.list_top + (self.view_h - h) * self.scroll / (self.content_h - self.view_h).max(1.0), h)
    }

    fn drag_to(&mut self, y: f32) {
        let max = (self.content_h - self.view_h).max(0.0);
        let h = self.thumb().1;
        self.scroll = ((y - self.list_top - self.drag.unwrap_or(0.0)) / (self.view_h - h).max(1.0) * max).clamp(0.0, max);
    }

    fn wheel(&mut self, dy: f32, cx: &mut Cx) {
        // (the open menu closes: its line moves away from it)
        self.menu = None;
        let max = (self.content_h - self.view_h).max(0.0);
        self.scroll = (self.scroll - dy * 96.0).clamp(0.0, max);
        cx.repaint();
    }

    fn handle(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::MouseMove { p, .. } if self.drag.is_some() => {
                self.drag_to(p.y);
                cx.repaint();
            }
            Event::MouseMove { p, .. } => {
                let h = self.hits.at(p).cloned();
                if let (Some(Hit::Menu(k)), Some(menu)) = (&h, &mut self.menu) {
                    menu.hi = Some(*k);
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
                self.pressed = self.hits.at(p).cloned();
                if self.pressed != Some(Hit::Hotkey) {
                    self.end_capture();
                }
                if let Some(Hit::RowReveal(id)) = self.pressed {
                    self.reveal.press(id);
                }
                if self.pressed == Some(Hit::Scrollbar) {
                    let (y, h) = self.thumb();
                    self.drag = Some(if (y..y + h).contains(&p.y) { p.y - y } else { h / 2.0 });
                    self.drag_to(p.y);
                    cx.capture(true);
                }
                // a click outside the open field closes it (its text stays)
                if self.edit_for.is_some()
                    && !matches!(self.pressed, Some(Hit::Field(_) | Hit::Search | Hit::IgnoredAdd | Hit::SiteAdd | Hit::NumberOk | Hit::Save))
                {
                    self.edit_for = None;
                }
                cx.repaint();
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                if self.reveal.held() && self.reveal.release() {
                    cx.timer(REVEAL, Some(200));
                }
                if self.drag.take().is_some() {
                    cx.capture(false);
                }
                let up = self.hits.at(p).cloned();
                if let (Some(a), Some(b)) = (self.pressed.take(), up)
                    && a == b
                {
                    self.act(a, cx);
                }
                cx.repaint();
            }
            Event::MouseDown { p, button: Button::Right, .. } => {
                // right click on an item: what can be done with it
                let id = self.hits.at(p).and_then(Hit::item);
                self.menu = None;
                if let Some(id) = id.filter(|_| self.dialog.is_none()) {
                    self.row_menu(id, Some(p), cx);
                }
                cx.repaint();
            }
            Event::Wheel { dy, .. } => self.wheel(dy, cx),
            Event::Key { vk, mods, .. } => self.key(vk, mods, cx),
            Event::Char(ch) => {
                // typing anywhere in the history: it goes to the search
                if self.on_history() && self.edit_for.is_none() && !self.capturing && !ch.is_control() && (ch != ' ' || self.sel.is_none()) {
                    self.query.push(ch);
                    self.edit_for = Some(Field::Search);
                    self.edit_shown = None;
                    cx.repaint();
                }
            }
            Event::EditChanged(text) => self.edit_changed(text, cx),
            Event::EditKey { vk, mods } => self.edit_key(vk, mods, cx),
            Event::EditBlur => {
                if self.edit_for.is_some_and(|f| f != Field::Search) || self.query.is_empty() {
                    self.edit_for = None;
                    cx.repaint();
                }
            }
            Event::Timer(SAVE) => {
                cx.timer(SAVE, None);
                self.model.borrow_mut().save();
                cx.timer(CHECK, Some(400));
            }
            Event::Timer(CHECK) => {
                let before = self.model.borrow().unsaved;
                let now = self.model.borrow_mut().check_saved();
                if let Some(now) = now {
                    cx.timer(CHECK, None);
                    if now != before {
                        crate::sys::tray_tip(self.win.hwnd, &self.tray_tip());
                        self.say(if now { tr("The history could not be saved: is the disk full?") } else { tr("Everything is saved now") }, cx);
                    }
                }
            }
            Event::Timer(PRUNE) => {
                let mut m = self.model.borrow_mut();
                if m.prune_now() {
                    m.changed();
                }
            }
            Event::Timer(RETRY) => {
                cx.timer(RETRY, None);
                self.read_clipboard(cx);
            }
            Event::Timer(REVEAL) => {
                if !self.reveal.tick() {
                    cx.timer(REVEAL, None);
                }
                cx.repaint();
            }
            Event::Timer(TOAST) => {
                let done = self.toast.as_ref().is_none_or(|(_, at)| at.elapsed().as_secs_f32() > TOAST_SECS);
                if done {
                    self.toast = None;
                    self.gone_snippet = None;
                    cx.timer(TOAST, None);
                }
                if self.confirm_clear.is_some_and(|t| t.elapsed().as_secs_f32() >= 4.0) {
                    self.confirm_clear = None;
                }
                cx.repaint();
            }
            Event::Opened(text) => match text.as_str() {
                "quit" => self.quit(cx),
                "panel" => self.open_panel(),
                _ => crate::sys::show(self.win.hwnd, true),
            },
            Event::Close => {
                let mut m = self.model.borrow_mut();
                m.save_and_wait();
                m.save_settings();
                let hwnd = self.win.hwnd;
                crate::hotkey::unregister(hwnd);
                unsafe {
                    let _ = windows::Win32::System::DataExchange::RemoveClipboardFormatListener(hwnd);
                }
                crate::sys::tray_remove(hwnd);
            }
            Event::SystemTheme => {
                let mut m = self.model.borrow_mut();
                if m.set.theme == "system" {
                    m.theme = model::theme_for(&m.set);
                    let dark = m.theme.dark;
                    self.win.set_dark(dark);
                    if let Some(p) = m.panel {
                        p.set_dark(dark);
                        p.repaint();
                    }
                }
                cx.repaint();
            }
            // Explorer started again: the icon comes back
            Event::TaskbarCreated => crate::sys::tray_add(self.win.hwnd, &self.tray_tip()),
            Event::Active(on) => {
                if !on {
                    self.end_capture();
                } else {
                    self.model.borrow_mut().autostart = crate::sys::autostart();
                }
                cx.repaint();
            }
            Event::Resized | Event::Scale => cx.repaint(),
            _ => {}
        }
    }

    fn forget_gone(&mut self, c: &mut Canvas) {
        let m = self.model.borrow();
        forget_thumbs(c, &m, &mut self.drawn, &mut self.drawn_from, &self.on_screen);
    }
}

impl Handler for App {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.paint_all(c, cx);
        self.forget_gone(c);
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
            None if p.y < 44.0 => Area::Caption,
            None => Area::Client,
        }
    }

    fn cursor(&self, p: Pt) -> Cursor {
        match self.hits.at(p) {
            Some(Hit::Min | Hit::Max | Hit::Close | Hit::Search | Hit::Field(_)) | None => Cursor::Arrow,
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
    use crate::hotkey::Hotkey;

    #[test]
    fn keys_that_cannot_be_the_shortcut() {
        crate::i18n::set("en");
        let keys = |s: &str| Hotkey::parse(s).unwrap();
        assert_eq!(refused(&keys("Ctrl+Shift+V"), None), None);
        assert_eq!(refused(&keys("Ctrl+Alt+K"), None), None);
        // the keys Plume presses to paste
        assert!(refused(&keys("Ctrl+V"), None).is_some());
        for free in ["Ctrl+Alt+V", "Alt+V", "Ctrl+F9"] {
            assert_eq!(refused(&keys(free), None), None, "{free}");
        }
        // a letter that Ctrl+Alt writes would be taken from every program
        assert!(refused(&keys("Ctrl+Alt+E"), Some('€')).is_some_and(|w| w.contains("“€”")));
        assert!(refused(&Hotkey { vk: 0x41, ..Default::default() }, None).is_some());
    }
}
