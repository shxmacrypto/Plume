//! The window of Plume Passwords: the lock screen, then the vault (sidebar, list, details), the generator, the
//! security report and the settings. Slow work (Argon2, Windows Hello, auto-type) runs on other threads and comes
//! back through the window's sender.

pub mod draw;
mod paint;
mod views;

use crate::{
    autotype::{self, Step},
    clip, copies, csv, field,
    generator::{self, Strength},
    hello,
    i18n::{fill, tf, tr},
    settings::{self, Settings},
    sys,
    totp::Totp,
    vault::{self, Entry, Kind, Vault},
};
use plume_ui::{
    Area, Button, Canvas, Cursor, Cx, Event, Gfx, Handler, Hits, PaintCx, Pt, Rect, Theme, Window, dialogs,
    parts::{SIDEBAR_W, TITLE_H, key_of},
    pt,
};
use serde::{Deserialize, Serialize};
use std::{
    any::Any,
    cell::Cell,
    collections::HashSet,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::Win32::Foundation::HWND;
use zeroize::{Zeroize, Zeroizing};

pub const TICK: usize = 1;
/// The next image of the bar under a 2FA code: runs only while that bar is on the screen.
const GLIDE: usize = 2;
pub const LIST_W: f32 = 320.0;
pub const ROW_H: f32 = 52.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Create,
    Unlock,
    Main,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    All,
    Favorites,
    Kind(Kind),
    Folder(String),
    Bin,
    Generator,
    Report,
    Settings,
}

impl View {
    /// A whole page: no list beside it.
    pub fn page(&self) -> bool {
        matches!(self, View::Bin | View::Generator | View::Report | View::Settings)
    }
}

/// The text fields. One native field at a time sits over the one being edited.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum F {
    Master,
    Master2,
    Search,
    Title,
    User,
    Pass,
    Url,
    Totp,
    Notes,
    Folder,
    Tags,
    Holder,
    Number,
    Expiry,
    Cvv,
    ModalA,
    ModalB,
    ModalC,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Min,
    Max,
    Close,
    Lock,
    Field(F),
    Reveal(F),
    Submit,
    HelloUnlock,
    Nav(View),
    AddFolder,
    New,
    NewKind(Kind),
    Row(String),
    /// A row of the security report: shows that entry.
    Open(String),
    Fav,
    Edit,
    Delete,
    /// Copy a field of the selected entry: "username", "password", "url", "code", "number", "cvv", "notes"…
    Copy(&'static str),
    /// Show or hide a secret of the selected entry.
    Show(&'static str),
    OpenUrl,
    AutoType,
    Save,
    Cancel,
    Generate,
    QrImage,
    FolderChip(String),
    Kind(Kind),
    /// Generator: "upper", "lower", "digits", "symbols", "lookalikes", "capitalize", "number",
    /// "new", "copy".
    Gen(&'static str),
    Slider(&'static str),
    Choice(&'static str, usize),
    /// The language drop-down of the settings, and a language of its list (an index of `views::lang_choices`).
    LangMenu,
    Lang(usize),
    Toggle(&'static str),
    Action(&'static str),
    ModalOk,
    ModalCancel,
    CancelPick,
    Backdrop,
    /// An earlier password of the selected entry (its place in the history).
    CopyOld(usize),
    /// An item of the bin: back in the vault, or gone for good.
    PutBack(String),
    Purge(String),
    EmptyBin,
    /// A row of the box of automatic copies.
    PickCopy(usize),
    /// The lock screen: the newest automatic copy instead of a vault that cannot be opened.
    UseCopy,
    /// The vault could not be written: try again now.
    SaveNow,
    Bar(Bar),
}

/// The scroll bars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bar {
    List,
    Page,
    Folders,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Modal {
    Delete(String),
    NewFolder,
    DeleteFolder(String),
    ChangePassword,
    /// The items in clear, for another program: asks for the master password first.
    ExportCsv,
    Restore(PathBuf),
    /// Gone for good: an item of the bin, or all of them.
    Purge(String),
    EmptyBin,
    /// The automatic copies (`App::copies`) and the one chosen.
    Copies(usize),
}

/// What a file box was opened for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Qr,
    Import,
    Export,
    Restore,
    /// Where the CSV file goes.
    Csv,
}

/// Weak passwords (entry, score) and groups of entries sharing a password.
pub type Report = (Vec<(String, u8)>, Vec<Vec<String>>);

pub struct Form {
    pub e: Entry,
    pub new: bool,
    pub tags: String,
    pub error: String,
    pub reveal: bool,
    /// Something was typed or chosen in it: it is not left without a word.
    pub touched: bool,
    /// The person was told, quitting, that it is not saved: the next time it quits.
    warned: bool,
    /// Esc was pressed once and said so: the next one drops what was typed.
    esc: bool,
}

impl Form {
    fn new(e: Entry, new: bool) -> Form {
        let tags = e.tags.join(", ");
        Form { e, new, tags, error: String::new(), reveal: false, touched: false, warned: false, esc: false }
    }

    fn touch(&mut self) {
        self.touched = true;
        self.warned = false;
        self.esc = false;
    }
}

/// The form being filled when the vault was locked: sealed until the vault is open again.
#[derive(Serialize, Deserialize)]
struct Aside {
    e: Entry,
    new: bool,
    tags: String,
}

pub struct Sealed {
    bytes: Vec<u8>,
    /// As `Form::warned`.
    warned: bool,
}

pub struct App {
    pub win: Window,
    pub gfx: Rc<Gfx>,
    pub t: Theme,
    pub set: Settings,
    pub vault: Vault,
    pub screen: Screen,
    pub view: View,
    pub hits: Hits<Hit>,
    pub hover: Option<Hit>,
    pressed: Option<Hit>,
    /// Work in progress on another thread ("Unlocking…").
    pub busy: Option<&'static str>,
    pub error: String,
    pub pw1: Zeroizing<String>,
    pub pw2: Zeroizing<String>,
    pub reveal_master: bool,
    pub query: String,
    pub sel: Option<String>,
    pub form: Option<Form>,
    /// The form being filled when the auto-type shortcut was pressed: it comes back once the shortcut's list is gone.
    pub aside: Option<Form>,
    /// The form being filled when the vault was locked: it comes back at the unlock.
    pub sealed: Option<Sealed>,
    pub modal: Option<Modal>,
    pub modal_a: Zeroizing<String>,
    pub modal_b: Zeroizing<String>,
    pub modal_c: Zeroizing<String>,
    pub modal_error: String,
    pub reveal_modal: bool,
    pub menu_new: bool,
    /// The settings' list of languages is open.
    pub menu_lang: bool,
    pub new_btn: Rect,
    /// Secrets of the selected entry shown in clear.
    pub shown: HashSet<&'static str>,
    pub edit_for: Option<F>,
    pub edit_shown: Option<F>,
    /// The hint of the field being edited, shown while it is empty.
    pub edit_hint: String,
    pub fields: Vec<(F, Rect)>,
    /// The entry of the open menu the arrow keys are on, and the entries as last drawn.
    pub menu_hi: Option<usize>,
    pub menu_ids: Vec<Hit>,
    /// Caps Lock is on (said under the master password).
    pub caps: bool,
    /// What the security report lists: 0 weak, 1 reused, 2 without 2FA.
    pub report_tab: Option<usize>,
    /// The list, or the page, being drawn: clicks are cut to it.
    pub sight: Option<Rect>,
    pub list_rect: Rect,
    /// A scroll bar being dragged: which, the pointer's y and the scroll at the start.
    pub drag_bar: Option<(Bar, f32, f32)>,
    /// Content height over visible height, of each bar (`Bar`).
    pub bar_k: [f32; 3],
    /// The folders of the sidebar: their scroll, and how far it goes (0: they all fit).
    pub folder_scroll: f32,
    pub folder_max: f32,
    /// The folder just opened is brought in sight at the next image.
    pub folder_seek: bool,
    pub list_scroll: f32,
    pub page_scroll: f32,
    pub page_h: f32,
    /// The bar under the 2FA code in the last image, and in how many milliseconds its next image is due.
    pub code_bar: Option<(Rect, u32)>,
    /// The timer GLIDE as it is set.
    pub gliding: Option<u32>,
    pub generated: Zeroizing<String>,
    pub toast: Option<(String, Instant)>,
    /// What we copied (clipboard sequence number) and when to clear it.
    pub clip: Option<(u32, Instant)>,
    pub last_use: Instant,
    /// The window auto-type types into, and its title.
    pub target: Option<(isize, String)>,
    /// Test builds: the window the Auto-type button would type into, instead of the real last one in front.
    #[cfg(feature = "test-hook")]
    pub fake_other: Option<(isize, String)>,
    /// Test builds: the settings rows' lines under their names as last drawn (text, box, height the text needs, the
    /// row's box, the control's left edge).
    #[cfg(feature = "test-hook")]
    pub subs_drawn: Vec<(String, Rect, f32, Rect, f32)>,
    /// The shortcut was pressed: the list shows the logins that fit (best first, or all), to choose from.
    pub pick: Option<(String, Vec<String>)>,
    pub pending_autotype: bool,
    /// A backup is being opened (the "Restore from a backup" box waits for it).
    pub restoring: bool,
    /// The master password is being changed (Argon2 on another thread; the box waits for it).
    pub changing: bool,
    /// Locks asked so far (any reason, also while unlocking): an unlock that was started before the last one is
    /// not used when it ends.
    pub locks: u64,
    pub hello_on: bool,
    pub hello_ok: bool,
    pub autostart: bool,
    pub hotkey_ok: bool,
    pub drag: Option<(&'static str, Rect)>,
    /// Weak and reused passwords, worked out when the report opens.
    pub report: Option<Report>,
    pub log: Vec<String>,
    /// Frames painted (tests wait for the next one).
    pub paints: u64,
    pub keep: Rc<Cell<bool>>,
    pub quitting: bool,
    /// The person was told, quitting, that changes are not saved: the next time it quits.
    warned: bool,
    /// Ticks since the vault was last tried again.
    retries: u32,
    /// The shortcut in use (an index of HOTKEYS), and the character the chosen one writes when it had to be left.
    pub hotkey_used: usize,
    pub hotkey_writes: Option<char>,
    /// The automatic copies listed in their box: file, when it was made, items.
    pub copies: Vec<(PathBuf, String, usize)>,
    /// The vault cannot be opened and there is a copy to use instead: when it was made.
    pub offer_copy: Option<String>,
}

pub fn with_app(h: &mut dyn Handler) -> Option<&mut App> {
    h.as_any().downcast_mut::<App>()
}

impl App {
    pub fn new(win: Window, gfx: Rc<Gfx>, t: Theme, set: Settings, keep: Rc<Cell<bool>>) -> App {
        let vault = Vault::new(settings::vault_path());
        let screen = if vault.exists() { Screen::Unlock } else { Screen::Create };
        let generated = Zeroizing::new(generator::generate(&set.generator));
        let mut app = App {
            win,
            gfx,
            t,
            vault,
            screen,
            view: View::All,
            hits: Hits::default(),
            hover: None,
            pressed: None,
            busy: None,
            error: String::new(),
            pw1: Zeroizing::new(String::new()),
            pw2: Zeroizing::new(String::new()),
            reveal_master: false,
            query: String::new(),
            sel: None,
            form: None,
            aside: None,
            sealed: None,
            modal: None,
            modal_a: Zeroizing::new(String::new()),
            modal_b: Zeroizing::new(String::new()),
            modal_c: Zeroizing::new(String::new()),
            modal_error: String::new(),
            reveal_modal: false,
            menu_new: false,
            menu_lang: false,
            new_btn: Rect::default(),
            shown: HashSet::new(),
            edit_for: Some(F::Master),
            edit_shown: None,
            edit_hint: String::new(),
            fields: Vec::new(),
            menu_hi: None,
            menu_ids: Vec::new(),
            caps: sys::caps_lock(),
            report_tab: None,
            sight: None,
            list_rect: Rect::default(),
            drag_bar: None,
            bar_k: [1.0; 3],
            folder_scroll: 0.0,
            folder_max: 0.0,
            folder_seek: false,
            list_scroll: 0.0,
            page_scroll: 0.0,
            page_h: 0.0,
            code_bar: None,
            gliding: None,
            generated,
            toast: None,
            clip: None,
            last_use: Instant::now(),
            target: None,
            #[cfg(feature = "test-hook")]
            fake_other: None,
            #[cfg(feature = "test-hook")]
            subs_drawn: Vec::new(),
            pick: None,
            pending_autotype: false,
            restoring: false,
            changing: false,
            locks: 0,
            hello_on: settings::hello_path().is_file(),
            hello_ok: false,
            autostart: sys::autostart(),
            hotkey_ok: true,
            drag: None,
            report: None,
            log: Vec::new(),
            paints: 0,
            keep,
            quitting: false,
            warned: false,
            retries: 0,
            hotkey_used: 0,
            hotkey_writes: None,
            copies: Vec::new(),
            offer_copy: None,
            set,
        };
        if app.screen == Screen::Create {
            app.offer_newest_copy();
        }
        app.update_keep();
        // whether Windows Hello is set up takes a moment to ask: off the interface thread
        let sender = app.win.sender();
        std::thread::spawn(move || {
            let ok = hello::available();
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.hello_ok = ok;
                    cx.repaint();
                }
            });
        });
        app
    }

    pub fn note(&mut self, what: impl Into<String>) {
        if self.log.len() > 300 {
            self.log.remove(0);
        }
        self.log.push(what.into());
    }

    pub fn say(&mut self, text: impl Into<String>, cx: &mut Cx) {
        self.toast = Some((text.into(), Instant::now()));
        cx.timer(TICK, Some(1000));
        cx.repaint();
    }

    pub fn update_keep(&mut self) {
        self.keep.set(self.set.keep_running && !self.quitting);
    }

    pub fn hovered(&self, h: &Hit) -> bool {
        self.hover.as_ref() == Some(h)
    }

    // ───────────────────────── the vault's contents ─────────────────────────

    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.vault.data.entries.iter().find(|e| e.id == id)
    }

    pub fn selected(&self) -> Option<&Entry> {
        self.sel.as_deref().and_then(|id| self.entry(id))
    }

    /// Every folder: the ones made, and the ones entries name.
    pub fn folders(&self) -> Vec<String> {
        let mut f: Vec<String> = self.vault.data.folders.clone();
        for e in &self.vault.data.entries {
            if !e.folder.is_empty() && !f.contains(&e.folder) {
                f.push(e.folder.clone());
            }
        }
        f.sort_by_key(|s| s.to_lowercase());
        f
    }

    /// Indices of the entries the list shows, favorites first, then by title.
    pub fn visible(&self) -> Vec<usize> {
        let q = self.query.trim().to_lowercase();
        let es = &self.vault.data.entries;
        if let Some((_, ids)) = &self.pick
            && q.is_empty()
        {
            // the shortcut's list: the logins that fit the window, best first
            return ids.iter().filter_map(|id| es.iter().position(|e| &e.id == id)).collect();
        }
        let mut v: Vec<usize> = (0..es.len())
            .filter(|&i| {
                let e = &es[i];
                // (a search in the shortcut's list looks through every login, not only the ones that fit)
                if self.pick.is_some() && e.kind != Kind::Login {
                    return false;
                }
                let in_view = match &self.view {
                    View::Favorites => e.favorite,
                    View::Kind(Kind::Totp) => e.kind == Kind::Totp || e.has_code(),
                    View::Kind(k) => e.kind == *k,
                    View::Folder(f) => &e.folder == f,
                    _ => true,
                };
                in_view && (q.is_empty() || q.split_whitespace().all(|w| e.haystack().contains(w)))
            })
            .collect();
        // (each title is lowered once: this is done for every image)
        v.sort_by_cached_key(|&i| (!es[i].favorite, es[i].title.to_lowercase()));
        v
    }

    pub fn count(&self, view: &View) -> usize {
        let es = &self.vault.data.entries;
        match view {
            View::All => es.len(),
            View::Favorites => es.iter().filter(|e| e.favorite).count(),
            View::Kind(Kind::Totp) => es.iter().filter(|e| e.kind == Kind::Totp || e.has_code()).count(),
            View::Kind(k) => es.iter().filter(|e| e.kind == *k).count(),
            View::Folder(f) => es.iter().filter(|e| &e.folder == f).count(),
            _ => 0,
        }
    }

    /// Writes the vault after a change. False: it could not be written; that is said, shown until it is, and tried again
    /// every few seconds. Say that something was done only when this is true.
    #[must_use]
    fn changed(&mut self, cx: &mut Cx) -> bool {
        self.report = None;
        cx.repaint();
        match self.vault.save() {
            Ok(()) => true,
            Err(e) => {
                self.note("not saved");
                self.not_saved(&e, cx);
                false
            }
        }
    }

    fn not_saved(&mut self, e: &vault::Error, cx: &mut Cx) {
        self.say(fill(tr("Not saved yet ({e}). Keep Plume Passwords open: it tries again by itself."), &[&e.to_string()]), cx);
    }

    /// Tries again to write what could not be written.
    fn save_again(&mut self, cx: &mut Cx) -> bool {
        self.retries = 0;
        let was = self.vault.unsaved();
        let ok = self.vault.retry();
        if was && ok {
            self.warned = false;
            self.note("saved at last");
            self.say(tr("Everything is saved now."), cx);
        }
        ok
    }

    /// Before quitting: true if it must stay open, because the last changes are nowhere but in memory, or a form is being
    /// filled (said once: quitting again quits).
    pub fn must_stay(&mut self, cx: &mut Cx) -> bool {
        let unsaved = !(self.vault.retry() || self.vault.rescued() || self.warned);
        if !self.told_of_form() {
            if !unsaved {
                return false;
            }
        } else if !unsaved {
            return self.stay(tf("Save or cancel your changes first.", "Enregistrez ou annulez d'abord vos changements."), cx);
        }
        self.warned = true;
        self.stay(tr("Your last changes are not saved yet. Quit again to leave without them."), cx)
    }

    /// Notes that the person is told of the form being filled (open, behind the shortcut's list, or sealed by a lock).
    /// False: there is none, or they were told already.
    fn told_of_form(&mut self) -> bool {
        let open = self.form.iter_mut().chain(&mut self.aside).filter(|f| f.touched).map(|f| &mut f.warned);
        let mut new = false;
        for told in open.chain(self.sealed.iter_mut().map(|s| &mut s.warned)) {
            new |= !std::mem::replace(told, true);
        }
        new
    }

    fn stay(&mut self, why: &str, cx: &mut Cx) -> bool {
        self.quitting = false;
        self.update_keep();
        self.show_window();
        self.note("asked to quit, stayed");
        self.say(why, cx);
        true
    }

    /// The window is hidden: the shortcut's choice does not wait for the next time.
    pub fn hidden(&mut self, cx: &mut Cx) {
        self.end_pick();
        self.pending_autotype = false;
        cx.repaint();
    }

    /// Notes the newest automatic copy, to offer it on the lock screen.
    fn offer_newest_copy(&mut self) {
        self.offer_copy = copies::list(&self.vault.path).first().and_then(|p| copies::made(p)).map(paint::moment);
    }

    fn use_copy(&mut self, cx: &mut Cx) {
        if copies::put_back(&self.vault.path) {
            self.offer_copy = None;
            self.vault = Vault::new(settings::vault_path());
            self.screen = Screen::Unlock;
            self.error.clear();
            self.edit_for = Some(F::Master);
            self.edit_shown = None;
            self.note("copy put back");
        } else {
            self.error = tr("Could not put the copy back.").into();
        }
        cx.repaint();
    }

    pub fn select(&mut self, id: Option<String>) {
        if self.sel != id {
            self.page_scroll = 0.0;
            self.shown.clear();
        }
        self.sel = id;
    }

    pub fn go(&mut self, v: View, cx: &mut Cx) {
        if matches!(v, View::Report) {
            self.compute_report();
        }
        if matches!(v, View::Settings) {
            // (Plume Suite and Windows' own settings change it too)
            self.autostart = sys::autostart();
        }
        self.view = v.clone();
        self.folder_seek = matches!(v, View::Folder(_));
        self.report_tab = None;
        self.end_pick();
        self.form = None;
        self.menu_new = false;
        self.list_scroll = 0.0;
        self.page_scroll = 0.0;
        if self.edit_for != Some(F::Search) || v.page() {
            self.edit_for = None;
        }
        cx.repaint();
    }

    pub fn compute_report(&mut self) {
        let es = &self.vault.data.entries;
        let mut weak: Vec<(String, u8)> = es
            .iter()
            .filter(|e| e.kind == Kind::Login && !e.password.is_empty())
            .filter_map(|e| {
                let s = generator::strength(&e.password).0;
                s.weak().then(|| (e.id.clone(), s.0))
            })
            .collect();
        weak.sort_by_key(|w| w.1);
        let mut groups: Vec<Vec<String>> = Vec::new();
        let mut seen: HashSet<usize> = HashSet::new();
        for i in 0..es.len() {
            if seen.contains(&i) || es[i].kind != Kind::Login || es[i].password.is_empty() {
                continue;
            }
            let same: Vec<usize> = (i..es.len()).filter(|&j| es[j].kind == Kind::Login && es[j].password == es[i].password).collect();
            if same.len() > 1 {
                seen.extend(same.iter().copied());
                groups.push(same.iter().map(|&j| es[j].id.clone()).collect());
            }
        }
        self.report = Some((weak, groups));
    }

    // ───────────────────────── text fields ─────────────────────────

    pub fn value(&self, f: F) -> String {
        let fe = self.form.as_ref();
        let g = |k: fn(&Entry) -> &String| fe.map(|x| k(&x.e).clone()).unwrap_or_default();
        match f {
            F::Master => self.pw1.to_string(),
            F::Master2 => self.pw2.to_string(),
            F::Search => self.query.clone(),
            F::Title => g(|e| &e.title),
            F::User => g(|e| &e.username),
            F::Pass => g(|e| &e.password),
            F::Url => g(|e| &e.url),
            F::Totp => g(|e| &e.totp),
            F::Notes => g(|e| &e.notes),
            F::Folder => g(|e| &e.folder),
            F::Holder => g(|e| &e.card_holder),
            F::Number => g(|e| &e.card_number),
            F::Expiry => g(|e| &e.card_expiry),
            F::Cvv => g(|e| &e.card_cvv),
            F::Tags => fe.map(|x| x.tags.clone()).unwrap_or_default(),
            F::ModalA => self.modal_a.to_string(),
            F::ModalB => self.modal_b.to_string(),
            F::ModalC => self.modal_c.to_string(),
        }
    }

    fn set_value(&mut self, f: F, mut v: String) {
        if f == F::Notes {
            v = v.replace("\r\n", "\n");
        }
        let put = |s: &mut String, v: String| {
            s.zeroize();
            *s = v;
        };
        match f {
            F::Master => put(&mut self.pw1, v),
            F::Master2 => put(&mut self.pw2, v),
            F::ModalA => put(&mut self.modal_a, v),
            F::ModalB => put(&mut self.modal_b, v),
            F::ModalC => put(&mut self.modal_c, v),
            F::Search => {
                self.query = v;
                self.list_scroll = 0.0;
                // the first match is shown right away
                let vis = self.visible();
                if self.sel.as_ref().is_none_or(|s| !vis.iter().any(|&i| &self.vault.data.entries[i].id == s)) {
                    let first = vis.first().map(|&i| self.vault.data.entries[i].id.clone());
                    // (the shortcut's list: nothing found, or nothing searched, chooses nothing: Enter then types nothing)
                    if self.pick.is_some() {
                        self.select(first.filter(|_| !self.query.trim().is_empty()));
                    } else if first.is_some() {
                        self.select(first);
                    }
                }
            }
            _ => {
                if let Some(fm) = &mut self.form {
                    let e = &mut fm.e;
                    let s = match f {
                        F::Title => &mut e.title,
                        F::User => &mut e.username,
                        F::Pass => &mut e.password,
                        F::Url => &mut e.url,
                        F::Totp => &mut e.totp,
                        F::Notes => &mut e.notes,
                        F::Folder => &mut e.folder,
                        F::Holder => &mut e.card_holder,
                        F::Number => &mut e.card_number,
                        F::Expiry => &mut e.card_expiry,
                        F::Cvv => &mut e.card_cvv,
                        _ => &mut fm.tags,
                    };
                    let changed = *s != v;
                    put(s, v);
                    if changed {
                        fm.touch();
                    }
                    fm.error.clear();
                }
            }
        }
    }

    /// Is this field shown as dots?
    pub fn masked(&self, f: F) -> bool {
        match f {
            F::Master | F::Master2 => !self.reveal_master,
            F::Pass | F::Number | F::Cvv => !self.form.as_ref().is_some_and(|fm| fm.reveal),
            F::ModalA | F::ModalB | F::ModalC => self.secret(f) && !self.reveal_modal,
            _ => false,
        }
    }

    /// What is copied from this field is a secret.
    pub fn secret(&self, f: F) -> bool {
        match f {
            F::Master | F::Master2 | F::Pass | F::Totp | F::Notes | F::Number | F::Cvv => true,
            F::ModalA | F::ModalB | F::ModalC => matches!(self.modal, Some(Modal::ChangePassword | Modal::ExportCsv | Modal::Restore(_))),
            _ => false,
        }
    }

    // ───────────────────────── locking ─────────────────────────

    fn create(&mut self, cx: &mut Cx) {
        if self.busy.is_some() {
            return;
        }
        if self.pw1.chars().count() < 8 {
            self.error = tr("Use at least 8 characters.").into();
        } else if *self.pw1 != *self.pw2 {
            self.error = tr("The two passwords are not the same.").into();
        } else {
            self.error.clear();
            self.busy = Some(tr("Creating your vault…"));
            let pw = self.pw1.clone();
            let path = self.vault.path.clone();
            let sender = self.win.sender();
            let locks = self.locks;
            std::thread::spawn(move || {
                let mut v = Vault::new(path);
                // a vault that came meanwhile (restored by another program) is opened, never replaced
                let r = v.create_new(&pw).map(|_| v);
                drop(pw);
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h) {
                        app.unlocked(r, locks, cx);
                    }
                });
            });
        }
        cx.repaint();
    }

    fn unlock(&mut self, cx: &mut Cx) {
        if self.busy.is_some() || self.pw1.is_empty() {
            return;
        }
        self.error.clear();
        self.busy = Some(tr("Unlocking…"));
        let pw = self.pw1.clone();
        let mut v = self.vault.twin();
        let sender = self.win.sender();
        let locks = self.locks;
        std::thread::spawn(move || {
            let r = v.unlock(&pw).map(|_| v);
            drop(pw);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.unlocked(r, locks, cx);
                }
            });
        });
        cx.repaint();
    }

    fn hello_unlock(&mut self, cx: &mut Cx) {
        if self.busy.is_some() || !self.hello_on {
            return;
        }
        self.error.clear();
        self.busy = Some(tr("Waiting for Windows Hello…"));
        let owner = self.win.hwnd.0 as isize;
        let mut v = self.vault.twin();
        let msg = tr("Unlock Plume Passwords");
        let sender = self.win.sender();
        let locks = self.locks;
        std::thread::spawn(move || {
            let r = if hello::verify(HWND(owner as _), msg) {
                match hello::key(&settings::hello_path()) {
                    Some(k) => v.unlock_with_key(&k).map(|_| v),
                    None => Err(vault::Error::Io(tr("Windows Hello's copy of the key cannot be read").into())),
                }
            } else {
                Err(vault::Error::Io("hello".into()))
            };
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.unlocked(r, locks, cx);
                }
            });
        });
        cx.repaint();
    }

    /// The end of an unlock (or of the vault's creation) started when `locks` locks had been asked.
    fn unlocked(&mut self, r: Result<Vault, vault::Error>, locks: u64, cx: &mut Cx) {
        self.busy = None;
        // the master password leaves Windows' field, even in a hidden window (a wrong one stays, to be corrected)
        if matches!(r, Ok(_) | Err(vault::Error::Exists)) || locks != self.locks {
            field::empty(self.win.hwnd, true);
        }
        // locked meanwhile (Windows locked, the shortcut, the icon's menu): the vault stays shut
        if locks != self.locks {
            drop(r);
            self.pw1.zeroize();
            self.pw2.zeroize();
            self.screen = if self.vault.exists() { Screen::Unlock } else { Screen::Create };
            self.edit_for = Some(F::Master);
            self.edit_shown = None;
            self.note("unlock dropped (locked meanwhile)");
            cx.repaint();
            return;
        }
        match r {
            Ok(v) => {
                self.vault = v;
                self.pw1.zeroize();
                self.pw2.zeroize();
                self.reveal_master = false;
                self.screen = Screen::Main;
                self.error.clear();
                self.edit_for = None;
                self.last_use = Instant::now();
                self.offer_copy = None;
                self.note("unlocked");
                cx.timer(TICK, Some(1000));
                // what has been in the bin for a month goes
                if self.vault.data.purge_old(vault::now()) > 0 {
                    let _ = self.changed(cx);
                }
                // a form that was being filled comes back: since a lock, or since Windows closed the session
                let form = settings::form_path();
                let kept = std::fs::read(&form).ok().map(|bytes| Sealed { bytes, warned: false });
                if let Some(s) = self.sealed.take().or(kept)
                    && let Some(a) = self.vault.read_aside(&s.bytes).and_then(|b| serde_json::from_slice::<Aside>(&b).ok())
                {
                    self.page_scroll = 0.0;
                    self.form = Some(Form { tags: a.tags, touched: true, warned: s.warned, ..Form::new(a.e, a.new) });
                    self.note("form back");
                }
                let _ = std::fs::remove_file(form);
                if self.pending_autotype {
                    self.pending_autotype = false;
                    self.autotype_match(cx);
                }
            }
            Err(vault::Error::Wrong) => {
                self.error = tr("Wrong master password.").into();
                self.note("wrong password");
                self.edit_for = Some(F::Master);
                self.edit_shown = None;
            }
            Err(vault::Error::Newer) => {
                self.error = tr("This vault needs a newer Plume Passwords.").into();
                self.note("unlock error newer");
            }
            Err(vault::Error::Exists) => {
                // a vault came meanwhile: it is opened with its own master password
                self.screen = Screen::Unlock;
                self.pw1.zeroize();
                self.pw2.zeroize();
                self.error.clear();
                self.edit_for = Some(F::Master);
                self.edit_shown = None;
                self.note("create: a vault is already there");
            }
            Err(vault::Error::Io(e)) if e == "hello" => {
                self.error = tr("Windows Hello did not confirm. Use your master password.").into();
                self.edit_for = Some(F::Master);
            }
            Err(e) => {
                if e == vault::Error::Corrupt {
                    self.offer_newest_copy();
                }
                self.error = fill(tr("Could not open the vault: {e}"), &[&e.to_string()]);
                self.note(format!("unlock error {e}"));
            }
        }
        cx.repaint();
    }

    /// The form being filled (open, or behind the shortcut's list), sealed.
    fn seal_form(&self) -> Option<Sealed> {
        let f = self.form.iter().chain(&self.aside).find(|f| f.touched)?;
        let aside = Aside { e: f.e.clone(), new: f.new, tags: f.tags.clone() };
        let plain = Zeroizing::new(serde_json::to_vec(&aside).ok()?);
        Some(Sealed { bytes: self.vault.set_aside(&plain)?, warned: f.warned })
    }

    pub fn lock(&mut self, why: &str, cx: &mut Cx) {
        // counted even on the lock screen: an unlock under way is not used when it ends
        self.locks += 1;
        // the window the shortcut was pressed in is forgotten: nothing is typed there after the next unlock
        self.pending_autotype = false;
        self.end_pick();
        if self.screen != Screen::Main {
            return;
        }
        // (what is not saved yet stays, sealed, and is written once it can be)
        self.save_again(cx);
        // so does a form being filled: its password may be in use somewhere already
        self.sealed = self.seal_form();
        self.vault.lock();
        // a copied password does not stay on the clipboard of a locked vault until its timer runs out
        self.clear_clipboard();
        self.screen = Screen::Unlock;
        for mut f in [self.form.take(), self.aside.take()].into_iter().flatten() {
            f.e.wipe();
            f.tags.zeroize();
        }
        self.modal = None;
        for s in [&mut self.modal_a, &mut self.modal_b, &mut self.modal_c, &mut self.pw1, &mut self.pw2] {
            s.zeroize();
        }
        self.query.clear();
        self.shown.clear();
        self.copies.clear();
        self.report = None;
        self.menu_new = false;
        self.menu_lang = false;
        self.view = View::All;
        self.edit_for = Some(F::Master);
        self.edit_shown = None;
        // (now, not at the next image: a hidden window has none)
        field::empty(self.win.hwnd, true);
        self.note(format!("locked ({why})"));
        cx.after(|w| w.edit_hide());
        cx.repaint();
    }

    // ───────────────────────── copying and auto-type ─────────────────────────

    pub fn copy(&mut self, text: &str, what: &str, cx: &mut Cx) {
        if text.is_empty() {
            return;
        }
        let secs = self.set.clear_clipboard_s.max(5);
        #[cfg(feature = "test-hook")]
        if std::env::var_os("PLUME_PASSWORDS_FAKE_CLIPBOARD").is_some() {
            self.note(format!("copy {what} ({} chars)", text.chars().count()));
            self.clip = Some((0, Instant::now() + Duration::from_secs(secs as u64)));
            self.say(fill(tr("Copied. The clipboard clears in {n} s."), &[&secs.to_string()]), cx);
            return;
        }
        match clip::copy_secret(self.win.hwnd, text) {
            Some(seq) => {
                self.note(format!("copy {what}"));
                self.clip = Some((seq, Instant::now() + Duration::from_secs(secs as u64)));
                self.say(fill(tr("Copied. The clipboard clears in {n} s."), &[&secs.to_string()]), cx);
            }
            None => self.say(tr("Windows did not let us copy. Try again."), cx),
        }
    }

    fn clear_clipboard(&mut self) {
        if let Some((seq, at)) = self.clip.take() {
            match self.empty_clipboard(seq) {
                clip::Clear::Done => self.note("clipboard cleared"),
                clip::Clear::NotOurs => {}
                // another program holds it: at the next tick, and until it is done
                clip::Clear::Held => {
                    self.note("clipboard held");
                    self.clip = Some((seq, at.min(Instant::now())));
                }
            }
        }
    }

    fn empty_clipboard(&self, seq: u32) -> clip::Clear {
        // (tests: a number is how many times it is held first)
        #[cfg(feature = "test-hook")]
        if let Some(v) = std::env::var_os("PLUME_PASSWORDS_FAKE_CLIPBOARD") {
            let held = v.to_str().and_then(|s| s.strip_prefix("held:")).and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
            let tried = self.log.iter().filter(|l| *l == "clipboard held").count();
            return if tried < held { clip::Clear::Held } else { clip::Clear::Done };
        }
        clip::clear_if_ours(self.win.hwnd, seq)
    }

    /// The auto-type shortcut was pressed while `target` (titled `title`) was in front.
    pub fn on_hotkey(&mut self, target: isize, title: String, cx: &mut Cx) {
        if target != 0 && target == self.win.hwnd.0 as isize {
            return;
        }
        self.note(format!("hotkey in \"{title}\""));
        self.end_pick();
        self.target = Some((target, title));
        if !self.vault.unlocked() {
            self.pending_autotype = true;
            self.show_window();
            self.say(tr("Enter your master password."), cx);
            return;
        }
        self.autotype_match(cx);
    }

    fn autotype_match(&mut self, cx: &mut Cx) {
        let Some((_, title)) = self.target.clone() else { return };
        let es = &self.vault.data.entries;
        let logins: Vec<(usize, &str, &str, bool)> = es
            .iter()
            .enumerate()
            .filter(|(_, e)| e.kind == Kind::Login && !(e.password.is_empty() && e.username.is_empty()))
            .map(|(i, e)| (i, e.title.as_str(), e.url.as_str(), e.favorite))
            .collect();
        // never typed straight away, even when one login fits best: the title is the page's word, not the
        // address. The person picks (Enter: the best match, chosen already), and sees the window it goes to.
        let found = autotype::rank(&title, &logins);
        let (ids, chosen) = autotype::pick_list(&found, es);
        self.note(format!("autotype pick among {}", ids.len()));
        // whatever was open goes: Enter must be for this list alone, never for a dialog left behind it
        if self.modal.is_some() {
            self.close_modal(cx);
        }
        // (a form being filled is only set aside: what was typed in it comes back after the list)
        if let Some(mut f) = self.form.take() {
            if f.touched {
                self.aside = Some(f);
            } else {
                f.e.wipe();
            }
        }
        self.menu_new = false;
        self.menu_lang = false;
        // what is typed searches through all the logins
        self.query.clear();
        self.edit_for = Some(F::Search);
        self.edit_shown = None;
        self.view = View::All;
        self.list_scroll = 0.0;
        self.select(chosen);
        self.pick = Some((title, ids));
        self.show_window();
        cx.repaint();
    }

    /// Where the Auto-type button types when the shortcut did not choose a window: the last window in front that was
    /// not ours, noted at the moment it came to the front.
    pub fn other_window(&self) -> Option<(isize, String)> {
        #[cfg(feature = "test-hook")]
        if self.fake_other.is_some() {
            return self.fake_other.clone();
        }
        autotype::last_other()
    }

    /// The window auto-type would type into now, and its title (shown before it types).
    pub fn type_target(&self) -> Option<(isize, String)> {
        self.target.clone().or_else(|| self.other_window())
    }

    pub fn autotype(&mut self, id: &str, cx: &mut Cx) {
        let target = self.target.take().or_else(|| self.other_window());
        let Some((h, title)) = target else {
            self.say(tr("Click in the other window's field first, then press the shortcut."), cx);
            return;
        };
        if autotype::out_of_reach(HWND(h as _)) {
            self.end_pick();
            self.note("autotype: more rights");
            self.say(
                tf(
                    "Windows lets no program type into this window: it runs as administrator. Copy the password instead.",
                    "Windows ne laisse aucun programme écrire dans cette fenêtre : elle est ouverte en administrateur. Copiez plutôt le mot de passe.",
                ),
                cx,
            );
            return;
        }
        let Some(e) = self.entry(id) else { return };
        let mut steps = Vec::new();
        if !e.username.is_empty() {
            steps.push(Step::Text(Zeroizing::new(e.username.clone())));
            steps.push(Step::Tab);
        }
        steps.push(Step::Text(Zeroizing::new(e.password.clone())));
        if self.set.autotype_enter {
            steps.push(Step::Enter);
        }
        self.end_pick();
        self.last_use = Instant::now();
        let sender = self.win.sender();
        autotype::type_into(HWND(h as _), title, steps, move |ok| {
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.note(if ok { "autotype done" } else { "autotype failed" });
                    if !ok {
                        app.say(tr("Could not type into that window."), cx);
                    }
                }
            });
        });
        cx.repaint();
    }

    /// The shortcut's list goes, with the window it was for (the next Auto-type names its own), and the form it had set
    /// aside comes back.
    fn end_pick(&mut self) {
        self.target = None;
        if self.pick.take().is_some() {
            self.query.clear();
            self.edit_for = None;
            self.edit_shown = None;
        }
        if let Some(f) = self.aside.take() {
            self.form = Some(f);
            self.edit_for = None;
            self.edit_shown = None;
        }
    }

    /// Leaving a form with something typed in it: it stays, and the person is told. True: stay.
    fn keep_form(&mut self, cx: &mut Cx) -> bool {
        self.end_pick();
        let keep = self.form.as_ref().is_some_and(|f| f.touched);
        if keep {
            self.menu_new = false;
            self.say(tf("Save or cancel your changes first.", "Enregistrez ou annulez d'abord vos changements."), cx);
        }
        keep
    }

    /// The shortcut's list: types the login chosen in it.
    fn type_picked(&mut self, cx: &mut Cx) {
        if let Some(id) = self.sel.clone() {
            self.autotype(&id, cx);
        }
    }

    /// Moves the list's choice as the arrow keys say, and scrolls until the row is seen. False: not one of these keys, or
    /// an empty list.
    fn move_in_list(&mut self, vk: u16) -> bool {
        let vis = self.visible();
        let at = vis.iter().position(|&i| self.sel.as_deref() == Some(self.vault.data.entries[i].id.as_str()));
        let page = ((self.list_rect.h / ROW_H) as usize).saturating_sub(1).max(1);
        let Some(k) = list_step(vk, at, vis.len(), page) else { return false };
        let id = self.vault.data.entries[vis[k]].id.clone();
        self.select(Some(id));
        let top = k as f32 * ROW_H;
        self.list_scroll = self.list_scroll.min(top).max(top + ROW_H - self.list_rect.h).max(0.0);
        true
    }

    fn scroll_of(&mut self, bar: Bar) -> &mut f32 {
        match bar {
            Bar::List => &mut self.list_scroll,
            Bar::Page => &mut self.page_scroll,
            Bar::Folders => &mut self.folder_scroll,
        }
    }

    /// The list of items is on screen, and nothing over it.
    fn list_shown(&self) -> bool {
        self.screen == Screen::Main && self.modal.is_none() && self.form.is_none() && !self.view.page()
    }

    /// Copies the secret an item is kept for: its password, its card number, its 2FA code.
    fn copy_main(&mut self, cx: &mut Cx) {
        let what = match self.selected() {
            Some(e) if e.kind == Kind::Card => "number",
            Some(e) if e.password.is_empty() && e.has_code() => "code",
            Some(_) => "password",
            None => return,
        };
        self.act(Hit::Copy(what), cx);
    }

    /// The keyboard's ring is on a row of the list.
    fn on_row(&self) -> bool {
        let ring = self.win.ring();
        ring.is_some() && self.hits.iter().any(|(_, h)| matches!(h, Hit::Row(_)) && Some(key_of(h)) == ring)
    }

    pub fn show_window(&self) {
        sys::show(self.win.hwnd, true);
    }

    // ───────────────────────── entries ─────────────────────────

    fn new_entry(&mut self, kind: Kind, cx: &mut Cx) {
        if self.keep_form(cx) {
            return;
        }
        let mut e = Entry::new(kind);
        if let View::Folder(f) = &self.view {
            e.folder = f.clone();
        }
        if kind == Kind::Login {
            e.password = generator::generate(&self.set.generator);
        }
        if self.view == View::Favorites {
            e.favorite = true;
        }
        self.page_scroll = 0.0;
        self.form = Some(Form::new(e, true));
        self.menu_new = false;
        if self.view.page() {
            self.view = View::All;
        }
        self.edit_for = Some(F::Title);
        self.edit_shown = None;
        cx.repaint();
    }

    fn edit_selected(&mut self, cx: &mut Cx) {
        if self.keep_form(cx) {
            return;
        }
        let Some(e) = self.selected().cloned() else { return };
        self.page_scroll = 0.0;
        self.form = Some(Form::new(e, false));
        self.edit_for = Some(F::Title);
        self.edit_shown = None;
        cx.repaint();
    }

    fn save_form(&mut self, cx: &mut Cx) {
        let Some(fm) = &mut self.form else { return };
        let e = &mut fm.e;
        e.title = e.title.trim().to_string();
        e.folder = e.folder.trim().to_string();
        e.tags = fm.tags.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
        if e.title.is_empty() {
            e.title = match e.kind {
                Kind::Login => csv::host_of(&e.url),
                Kind::Totp => Totp::parse(&e.totp).map(|t| t.issuer).unwrap_or_default(),
                _ => String::new(),
            };
        }
        if e.title.is_empty() {
            fm.error = tr("Give it a name.").into();
            self.edit_for = Some(F::Title);
            cx.repaint();
            return;
        }
        // (a key that was already there stays: it must not keep the rest from being saved)
        let kept = !fm.new && self.vault.data.entries.iter().any(|x| x.id == e.id && x.totp == e.totp);
        if !e.totp.trim().is_empty() && !e.has_code() && !kept {
            fm.error = tr("This 2FA key is not valid: paste the secret or the otpauth:// address.").into();
            self.edit_for = Some(F::Totp);
            cx.repaint();
            return;
        }
        e.modified = vault::now();
        let e = e.clone();
        let id = e.id.clone();
        match self.vault.data.entries.iter_mut().find(|x| x.id == id) {
            Some(x) => {
                let mut was = std::mem::replace(x, e);
                x.remember(&was.password, x.modified);
                was.wipe();
            }
            None => self.vault.data.entries.push(e),
        }
        if let Some(mut f) = self.form.take() {
            f.e.wipe();
        }
        self.edit_for = None;
        self.page_scroll = 0.0;
        self.select(Some(id));
        if self.changed(cx) {
            self.note("saved");
        }
    }

    fn delete(&mut self, id: &str, cx: &mut Cx) {
        if self.vault.data.throw(id, vault::now()) {
            let vis = self.visible();
            let next = vis.first().map(|&j| self.vault.data.entries[j].id.clone());
            self.select(next);
            if self.changed(cx) {
                self.note("deleted");
                self.say(tr("Moved to the bin."), cx);
            }
        }
    }

    fn put_back(&mut self, id: &str, cx: &mut Cx) {
        if self.vault.data.take_back(id) && self.changed(cx) {
            self.note("put back");
            self.say(tr("Back in the vault."), cx);
        }
    }

    /// Items of the bin gone for good: this one, or all.
    fn purge(&mut self, id: Option<&str>, cx: &mut Cx) {
        if self.vault.data.purge(|e| id.is_none_or(|id| e.id == id)) > 0 && self.changed(cx) {
            self.note("purged");
            self.say(tr("Deleted for good."), cx);
        }
    }

    fn toggle_fav(&mut self, cx: &mut Cx) {
        let Some(id) = self.sel.clone() else { return };
        if let Some(e) = self.vault.data.entries.iter_mut().find(|e| e.id == id) {
            e.favorite = !e.favorite;
            e.modified = vault::now();
        }
        let _ = self.changed(cx);
    }

    /// Asks for a file. The box opens once this event is over: while it is open, the vault still locks on time and a
    /// copied password still leaves the clipboard.
    pub fn ask_file(&mut self, what: Pick, cx: &mut Cx) {
        cx.after(move |w| {
            let path = match what {
                Pick::Qr => dialogs::pick_files(w.hwnd, tr("A picture of the QR code")).into_iter().next(),
                Pick::Import => dialogs::pick_files(w.hwnd, tr("A CSV file of passwords")).into_iter().next(),
                Pick::Restore => dialogs::pick_files(w.hwnd, tr("A Plume Passwords backup")).into_iter().next(),
                Pick::Csv => {
                    let name = format!("Plume Passwords {}.csv", paint::date(vault::now()));
                    let kind = tr("A CSV file of passwords");
                    dialogs::save_as(w.hwnd, kind, &name, "csv", &[(kind, "*.csv")])
                }
                Pick::Export => {
                    let name = format!("Plume Passwords backup {}.ppw", paint::date(vault::now()));
                    dialogs::save_as(w.hwnd, tr("Save the backup"), &name, "ppw", &[(tr("Plume Passwords backup"), "*.ppw")])
                }
            };
            if let Some(path) = path {
                w.with(|h, cx| {
                    if let Some(app) = with_app(h) {
                        app.file_chosen(what, path, cx);
                    }
                });
            }
        });
    }

    fn file_chosen(&mut self, what: Pick, path: PathBuf, cx: &mut Cx) {
        self.last_use = Instant::now();
        if !self.vault.unlocked() {
            return self.say(tr("The vault was locked meanwhile. Unlock it and try again."), cx);
        }
        match what {
            Pick::Qr => self.qr_into_form(&path, cx),
            Pick::Import => self.import_csv(&path, cx),
            Pick::Export => self.export_backup(&path, cx),
            Pick::Csv => self.export_csv(&path, cx),
            Pick::Restore => self.open_modal(Modal::Restore(path), cx),
        }
    }

    fn qr_into_form(&mut self, path: &std::path::Path, cx: &mut Cx) {
        match crate::qr::otpauth_from_file(path) {
            Ok(uri) => {
                let t = Totp::parse(&uri);
                if let Some(fm) = &mut self.form {
                    fm.touch();
                    fm.e.totp.zeroize();
                    fm.e.totp = uri;
                    if let Some(t) = t {
                        if fm.e.title.is_empty() {
                            fm.e.title = t.issuer.clone();
                        }
                        if fm.e.username.is_empty() {
                            fm.e.username = t.account.clone();
                        }
                    }
                    fm.error.clear();
                }
                self.edit_shown = None;
                self.note("qr read");
                self.say(tr("2FA key read from the picture."), cx);
            }
            Err(e) => {
                self.note(format!("qr: {e}"));
                self.say(
                    match e {
                        "no QR code" => tr("No QR code found in that picture."),
                        "not a 2FA code" => tr("That QR code is not a 2FA key."),
                        _ => tr("Could not read that picture."),
                    },
                    cx,
                );
            }
        }
    }

    // ───────────────────────── import, backup ─────────────────────────

    pub fn import_csv(&mut self, path: &std::path::Path, cx: &mut Cx) {
        let text = std::fs::read(path).ok().map(Zeroizing::new).and_then(|b| csv::text_of(&b, 0));
        let mut imp = match text.as_deref().map_or(Err(csv::Refused::Damaged), |t| csv::parse(t)) {
            Ok(imp) => imp,
            Err(csv::Refused::Damaged) => return self.say(tr("Could not read that file."), cx),
            Err(csv::Refused::Columns) => return self.say(tr("This CSV file has no password columns."), cx),
        };
        let (mut added, mut dup) = (0, 0);
        for e in imp.entries.drain(..) {
            if let Some(x) = self.vault.data.entries.iter_mut().find(|x| csv::same_login(x, &e)) {
                dup += 1;
                if csv::complete(x, &e) {
                    x.modified = vault::now();
                }
                let mut e = e;
                e.wipe();
                continue;
            }
            self.vault.data.entries.push(e);
            added += 1;
        }
        for f in imp.folders {
            if !self.vault.data.folders.contains(&f) {
                self.vault.data.folders.push(f);
            }
        }
        self.note(format!("imported {added}, {dup} already there, {} skipped", imp.skipped));
        if !self.changed(cx) {
            return self.say(tr("The imported items are not saved yet. Keep the CSV file, and keep Plume Passwords open: it tries again by itself."), cx);
        }
        let text = if imp.skipped > 0 {
            fill(
                tr("Imported: {n}. Already in the vault: {d}. Left out (no password or notes): {s}. Delete the CSV file: it holds your passwords in clear."),
                &[&added.to_string(), &dup.to_string(), &imp.skipped.to_string()],
            )
        } else {
            fill(
                tr("Imported: {n}. Already in the vault: {d}. Delete the CSV file: it holds your passwords in clear."),
                &[&added.to_string(), &dup.to_string()],
            )
        };
        self.say(text, cx);
    }

    pub fn export_backup(&mut self, path: &std::path::Path, cx: &mut Cx) {
        let r = self.vault.sealed().and_then(|b| vault::write_atomic(path, &b));
        match r {
            Ok(()) => {
                self.note("backup written");
                self.say(tr("Backup saved. It opens with your master password."), cx);
            }
            Err(e) => self.say(fill(tr("Could not save the backup: {e}"), &[&e.to_string()]), cx),
        }
    }

    /// The items in clear, for another program: only after the master password (`Modal::ExportCsv`).
    fn export_csv(&mut self, path: &std::path::Path, cx: &mut Cx) {
        // (never over the vault nor one of its copies, whatever name is typed)
        let own = settings::data_dir().canonicalize();
        if own.is_ok_and(|own| path.parent().and_then(|p| p.canonicalize().ok()).is_some_and(|p| p.starts_with(own))) {
            return self.say(tf("Choose another folder: this one is the vault's own.", "Choisissez un autre dossier : celui-ci est celui du coffre."), cx);
        }
        let es = &self.vault.data.entries;
        match vault::write_atomic(path, csv::write(es).as_bytes()) {
            Ok(()) => {
                let n = es.len().to_string();
                self.note(format!("csv written, {n}"));
                self.say(
                    fill(
                        tf(
                            "Items written: {n}. Delete the file once the other program has read it: it holds your passwords in clear.",
                            "Éléments écrits : {n}. Supprimez le fichier une fois lu par l'autre programme : il contient vos mots de passe en clair.",
                        ),
                        &[&n],
                    ),
                    cx,
                );
            }
            Err(e) => self.say(fill(tf("Could not save the file: {e}", "Impossible d'enregistrer le fichier : {e}"), &[&e.to_string()]), cx),
        }
    }

    /// The master password typed before an export in clear is checked, off the interface thread; then the file is asked.
    fn prove(&mut self, cx: &mut Cx) {
        if self.changing || self.modal_a.is_empty() {
            return;
        }
        self.changing = true;
        self.modal_error.clear();
        let pw = self.modal_a.clone();
        let twin = self.vault.twin();
        let sender = self.win.sender();
        let locks = self.locks;
        std::thread::spawn(move || {
            let ok = twin.check(&pw);
            drop(pw);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.changing = false;
                    if locks == app.locks && app.modal == Some(Modal::ExportCsv) {
                        if ok {
                            app.close_modal(cx);
                            app.ask_file(Pick::Csv, cx);
                        } else {
                            app.modal_error = tr("The current master password is wrong.").into();
                        }
                    }
                    cx.repaint();
                }
            });
        });
        cx.repaint();
    }

    /// Opens the backup off the interface thread (Argon2 takes a moment), as unlocking does.
    fn restore(&mut self, path: PathBuf, cx: &mut Cx) {
        if self.restoring {
            return;
        }
        self.restoring = true;
        self.modal_error.clear();
        let pw = self.modal_a.clone();
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let r = Vault::read_other(&path, &pw);
            drop(pw);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.restored(path, r, cx);
                }
            });
        });
        cx.repaint();
    }

    /// `r`: the backup's items, and how many it holds that a later version made (left out: this one does not know them).
    fn restored(&mut self, path: PathBuf, r: Result<(vault::Data, usize), vault::Error>, cx: &mut Cx) {
        self.restoring = false;
        // locked, or the box closed, while the backup was opening: nothing goes into the vault
        if !self.vault.unlocked() || self.modal != Some(Modal::Restore(path)) {
            if let Ok((mut data, _)) = r {
                data.wipe();
            }
            cx.repaint();
            return;
        }
        match r {
            Ok((data, left_out)) => {
                let n = self.vault.data.merge(data);
                self.modal = None;
                self.modal_a.zeroize();
                self.edit_for = None;
                self.note(format!("restored {n}"));
                if !self.changed(cx) {
                    return;
                }
                if left_out > 0 {
                    self.note(format!("left out {left_out}"));
                    self.say(
                        fill(tr("Restored from the backup: {n}. Left out, made by a newer Plume Passwords: {k}."), &[&n.to_string(), &left_out.to_string()]),
                        cx,
                    );
                } else {
                    self.say(fill(tr("Restored from the backup: {n}."), &[&n.to_string()]), cx);
                }
            }
            Err(vault::Error::Wrong) => self.modal_error = tr("Wrong password for this backup.").into(),
            Err(_) => self.modal_error = tr("This file is not a Plume Passwords backup.").into(),
        }
        cx.repaint();
    }

    /// Checks the current password and seals the vault with the new one. Argon2 runs twice: off the interface
    /// thread, as unlocking does; the box waits, and a second click meanwhile does nothing.
    fn change_password(&mut self, cx: &mut Cx) {
        if self.changing {
            return;
        }
        if self.modal_b.chars().count() < 8 {
            self.modal_error = tr("Use at least 8 characters.").into();
        } else if *self.modal_b != *self.modal_c {
            self.modal_error = tr("The two passwords are not the same.").into();
        } else {
            self.changing = true;
            self.modal_error.clear();
            let (old, new) = (self.modal_a.clone(), self.modal_b.clone());
            let twin = self.vault.twin();
            let sender = self.win.sender();
            let locks = self.locks;
            std::thread::spawn(move || {
                let r = if twin.check(&old) { vault::new_key(&new) } else { Err(vault::Error::Wrong) };
                drop((old, new));
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h) {
                        app.password_changed(r, locks, cx);
                    }
                });
            });
        }
        cx.repaint();
    }

    /// The new key made on the other thread (or why not). Used only if the vault is still open and the box still
    /// asks for it.
    fn password_changed(&mut self, r: Result<vault::NewKey, vault::Error>, locks: u64, cx: &mut Cx) {
        self.changing = false;
        if locks != self.locks || !self.vault.unlocked() || self.modal != Some(Modal::ChangePassword) {
            cx.repaint();
            return;
        }
        match r.and_then(|k| self.vault.set_key(k)) {
            Ok(()) => {
                // Windows Hello's copy follows the new data key
                if self.hello_on
                    && let Some(k) = self.vault.key()
                {
                    self.hello_on = hello::enable(&settings::hello_path(), &k);
                    if !self.hello_on {
                        // (the old copy opens nothing any more)
                        hello::disable(&settings::hello_path());
                    }
                }
                self.modal = None;
                for s in [&mut self.modal_a, &mut self.modal_b, &mut self.modal_c] {
                    s.zeroize();
                }
                self.edit_for = None;
                self.note("master password changed");
                self.say(tr("Master password changed."), cx);
            }
            Err(vault::Error::Wrong) => self.modal_error = tr("The current master password is wrong.").into(),
            Err(e) => {
                self.note("master password not changed");
                self.modal_error = fill(tr("Nothing was changed: the vault could not be saved ({e})."), &[&e.to_string()]);
            }
        }
        cx.repaint();
    }

    fn set_hello(&mut self, on: bool, cx: &mut Cx) {
        if !on {
            hello::disable(&settings::hello_path());
            self.hello_on = false;
            self.note("hello off");
            cx.repaint();
            return;
        }
        if !self.hello_ok {
            return self.say(tr("Windows Hello is not set up on this PC."), cx);
        }
        let owner = self.win.hwnd.0 as isize;
        let sender = self.win.sender();
        let msg = tr("Turn on Windows Hello for Plume Passwords");
        std::thread::spawn(move || {
            let ok = hello::verify(HWND(owner as _), msg);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    if ok && let Some(k) = app.vault.key() {
                        app.hello_on = hello::enable(&settings::hello_path(), &k);
                        app.note(if app.hello_on { "hello on" } else { "hello failed" });
                    } else {
                        app.say(tr("Windows Hello did not confirm."), cx);
                    }
                    cx.repaint();
                }
            });
        });
    }

    pub fn apply_hotkey(&mut self) {
        (self.hotkey_used, self.hotkey_writes) = settings::free_hotkey(self.set.hotkey, |vk| {
            // (tests: the keyboard of the person at the PC does not count)
            #[cfg(feature = "test-hook")]
            if let Some(v) = std::env::var_os("PLUME_PASSWORDS_ALTGR") {
                return v.to_str().and_then(|s| s.split(',').find_map(|p| p.strip_prefix(vk as u8 as char))).and_then(|c| c.chars().next());
            }
            plume_ui::window::altgr_character(vk, false)
        });
        let key = self.set.autotype.then(|| {
            let (_, mods, vk) = settings::HOTKEYS[self.hotkey_used];
            (mods, vk)
        });
        self.hotkey_ok = sys::set_hotkey(self.win.hwnd, key);
    }

    pub fn settings_changed(&mut self, cx: &mut Cx) {
        crate::i18n::set(&self.set.lang);
        self.t = crate::theme(&self.set);
        self.win.set_dark(self.t.dark);
        self.apply_hotkey();
        self.update_keep();
        self.set.save();
        self.edit_shown = None;
        cx.repaint();
    }

    // ───────────────────────── clicks ─────────────────────────

    fn act(&mut self, hit: Hit, cx: &mut Cx) {
        if !matches!(hit, Hit::New | Hit::NewKind(_)) {
            self.menu_new = false;
        }
        if hit != Hit::LangMenu {
            self.menu_lang = false;
        }
        match hit {
            Hit::Min => cx.after(|w| w.minimize()),
            Hit::Max => cx.after(|w| w.toggle_maximize()),
            Hit::Close => cx.after(|w| w.close()),
            Hit::Lock => self.lock("button", cx),
            Hit::Field(f) => {
                self.edit_for = Some(f);
            }
            Hit::Reveal(f) => {
                match f {
                    F::Master | F::Master2 => self.reveal_master = !self.reveal_master,
                    F::ModalA | F::ModalB | F::ModalC => self.reveal_modal = !self.reveal_modal,
                    _ => {
                        if let Some(fm) = &mut self.form {
                            fm.reveal = !fm.reveal;
                            // (a new password that was looked at may be in use somewhere already)
                            if fm.new {
                                fm.touch();
                            }
                        }
                    }
                }
                if let Some(e) = self.edit_for {
                    let masked = self.masked(e);
                    // (pressed with the mouse: the person goes on typing; from the keyboard, the ring stays on the eye)
                    let back = self.win.ring().is_none();
                    cx.after(move |w| {
                        w.edit_mask(masked);
                        if back {
                            w.edit_focus();
                        }
                    });
                }
            }
            Hit::Submit => match self.screen {
                Screen::Create => self.create(cx),
                Screen::Unlock => self.unlock(cx),
                Screen::Main => {}
            },
            Hit::HelloUnlock => self.hello_unlock(cx),
            Hit::Nav(v) => {
                if !self.keep_form(cx) {
                    self.go(v, cx)
                }
            }
            Hit::AddFolder => {
                if !self.keep_form(cx) {
                    self.open_modal(Modal::NewFolder, cx)
                }
            }
            Hit::New => {
                self.menu_new = !self.menu_new;
                self.menu_hi = None;
            }
            Hit::NewKind(k) => self.new_entry(k, cx),
            Hit::Row(id) => {
                if self.form.is_none() {
                    self.select(Some(id));
                } else if !self.keep_form(cx) {
                    self.form = None;
                    self.edit_for = None;
                    self.select(Some(id));
                }
            }
            Hit::Open(id) => {
                self.go(View::All, cx);
                self.select(Some(id));
            }
            Hit::Fav => self.toggle_fav(cx),
            Hit::Edit => self.edit_selected(cx),
            Hit::Delete => {
                if let Some(id) = self.sel.clone() {
                    self.open_modal(Modal::Delete(id), cx);
                }
            }
            Hit::Copy(what) => {
                if let Some(e) = self.selected().cloned() {
                    let mut text = match what {
                        "username" => e.username.clone(),
                        "password" => e.password.clone(),
                        "url" => e.url.clone(),
                        "code" => Totp::parse(&e.totp).map(|t| t.now()).unwrap_or_default(),
                        "number" => e.card_number.chars().filter(|c| !c.is_whitespace()).collect(),
                        "cvv" => e.card_cvv.clone(),
                        "expiry" => e.card_expiry.clone(),
                        "holder" => e.card_holder.clone(),
                        "notes" => e.notes.clone(),
                        _ => String::new(),
                    };
                    self.copy(&text, what, cx);
                    text.zeroize();
                    let mut e = e;
                    e.wipe();
                }
            }
            Hit::Show(what) => {
                if !self.shown.remove(what) {
                    self.shown.insert(what);
                }
            }
            Hit::OpenUrl => {
                if let Some(e) = self.selected() {
                    let u = if e.url.contains("://") { e.url.clone() } else { format!("https://{}", e.url) };
                    if u.starts_with("https://") || u.starts_with("http://") {
                        self.win.open(&u);
                    }
                }
            }
            Hit::AutoType => {
                if let Some(id) = self.sel.clone() {
                    self.autotype(&id, cx);
                }
            }
            Hit::CancelPick => self.end_pick(),
            Hit::Save => self.save_form(cx),
            Hit::Cancel => {
                if let Some(mut f) = self.form.take() {
                    f.e.wipe();
                }
                self.edit_for = None;
            }
            Hit::Generate => {
                let p = generator::generate(&self.set.generator);
                if let Some(fm) = &mut self.form {
                    fm.touch();
                    fm.e.password.zeroize();
                    fm.e.password = p;
                    fm.reveal = true;
                }
                self.edit_shown = None;
            }
            Hit::QrImage => self.ask_file(Pick::Qr, cx),
            Hit::CopyOld(k) => {
                if let Some(mut p) = self.selected().and_then(|e| e.history.get(k)).map(|o| o.password.clone()) {
                    self.copy(&p, "old password", cx);
                    p.zeroize();
                }
            }
            Hit::PutBack(id) => self.put_back(&id, cx),
            Hit::Purge(id) => self.open_modal(Modal::Purge(id), cx),
            Hit::EmptyBin => self.open_modal(Modal::EmptyBin, cx),
            Hit::PickCopy(i) => {
                if matches!(self.modal, Some(Modal::Copies(_))) {
                    self.modal = Some(Modal::Copies(i));
                }
            }
            Hit::UseCopy => self.use_copy(cx),
            Hit::SaveNow => {
                if !self.save_again(cx) {
                    self.say(tr("Still not saved. Is the disk full, or another program using the vault's file?"), cx);
                }
            }
            Hit::FolderChip(name) => {
                if let Some(fm) = &mut self.form {
                    fm.touch();
                    fm.e.folder = if fm.e.folder == name { String::new() } else { name };
                }
                self.edit_shown = None;
            }
            Hit::Kind(k) => {
                if let Some(fm) = &mut self.form
                    && fm.new
                {
                    fm.e.kind = k;
                    if k != Kind::Login {
                        fm.e.password.zeroize();
                        fm.e.password.clear();
                    } else if fm.e.password.is_empty() {
                        fm.e.password = generator::generate(&self.set.generator);
                    }
                }
            }
            Hit::Gen(_) | Hit::Slider(_) | Hit::Choice(..) | Hit::Toggle(_) | Hit::Action(_) | Hit::LangMenu | Hit::Lang(_) => self.views_act(hit, cx),
            Hit::ModalOk => self.modal_ok(cx),
            Hit::ModalCancel => self.close_modal(cx),
            Hit::Backdrop | Hit::Bar(_) => {}
        }
        cx.repaint();
    }

    /// The box of the automatic copies.
    pub fn open_copies(&mut self, cx: &mut Cx) {
        self.copies = self.vault.copies().into_iter().map(|(p, t, n)| (p, paint::moment(t), n)).collect();
        self.open_modal(Modal::Copies(0), cx);
    }

    fn go_back(&mut self, i: usize, cx: &mut Cx) {
        let Some((path, ..)) = self.copies.get(i).cloned() else { return };
        self.report = None;
        match self.vault.go_back(&path) {
            Ok(()) => {
                self.note("went back to a copy");
                self.say(tr("The vault is as it was in that copy. What it held before is now a copy too."), cx);
            }
            Err(e) if self.vault.unsaved() => self.not_saved(&e, cx),
            Err(_) => {
                self.modal_error = tr("Nothing was changed: the copy could not be used.").into();
                return cx.repaint();
            }
        }
        self.select(None);
        self.close_modal(cx);
    }

    pub fn open_modal(&mut self, m: Modal, cx: &mut Cx) {
        // (Enter is for the box alone, never for the shortcut's list behind it)
        self.end_pick();
        for s in [&mut self.modal_a, &mut self.modal_b, &mut self.modal_c] {
            s.zeroize();
        }
        self.modal_error.clear();
        self.reveal_modal = false;
        self.edit_for = match m {
            Modal::NewFolder | Modal::ChangePassword | Modal::ExportCsv | Modal::Restore(_) => Some(F::ModalA),
            _ => None,
        };
        self.edit_shown = None;
        self.menu_new = false;
        self.menu_lang = false;
        self.modal = Some(m);
        cx.repaint();
    }

    fn close_modal(&mut self, cx: &mut Cx) {
        self.modal = None;
        for s in [&mut self.modal_a, &mut self.modal_b, &mut self.modal_c] {
            s.zeroize();
        }
        self.edit_for = None;
        cx.repaint();
    }

    fn modal_ok(&mut self, cx: &mut Cx) {
        let Some(m) = self.modal.clone() else { return };
        match m {
            Modal::Delete(id) => {
                self.close_modal(cx);
                self.delete(&id, cx);
            }
            Modal::NewFolder => {
                let name = self.modal_a.trim().to_string();
                if name.is_empty() {
                    return;
                }
                if !self.vault.data.folders.contains(&name) {
                    self.vault.data.folders.push(name.clone());
                }
                self.close_modal(cx);
                let _ = self.changed(cx);
                self.go(View::Folder(name), cx);
            }
            Modal::DeleteFolder(name) => {
                self.vault.data.folders.retain(|f| f != &name);
                for e in &mut self.vault.data.entries {
                    if e.folder == name {
                        e.folder.clear();
                    }
                }
                self.close_modal(cx);
                let _ = self.changed(cx);
                self.go(View::All, cx);
            }
            Modal::Purge(id) => {
                self.close_modal(cx);
                self.purge(Some(&id), cx);
            }
            Modal::EmptyBin => {
                self.close_modal(cx);
                self.purge(None, cx);
            }
            Modal::Copies(i) => self.go_back(i, cx),
            Modal::ChangePassword => self.change_password(cx),
            Modal::ExportCsv => self.prove(cx),
            Modal::Restore(path) => self.restore(path, cx),
        }
    }

    /// Enter in a field.
    fn submit(&mut self, cx: &mut Cx) {
        if self.modal.is_some() {
            return self.modal_ok(cx);
        }
        match self.screen {
            Screen::Create => {
                if self.edit_for == Some(F::Master) {
                    self.edit_for = Some(F::Master2);
                    cx.repaint();
                } else {
                    self.create(cx);
                }
            }
            Screen::Unlock => self.unlock(cx),
            Screen::Main if self.pick.is_some() => self.type_picked(cx),
            Screen::Main if self.form.is_some() => self.save_form(cx),
            Screen::Main => {
                // Enter in the search: copy the first match's password
                if self.edit_for == Some(F::Search)
                    && let Some(e) = self.selected().cloned()
                    && !e.password.is_empty()
                {
                    let mut p = e.password.clone();
                    self.copy(&p, "password", cx);
                    p.zeroize();
                }
            }
        }
    }

    fn escape(&mut self, cx: &mut Cx) {
        if self.menu_lang {
            self.menu_lang = false;
        } else if self.menu_new {
            self.menu_new = false;
        } else if self.modal.is_some() {
            self.close_modal(cx);
        } else if let Some(fm) = &mut self.form {
            // (a key pressed by reflex must not lose a password that is in use already)
            if fm.touched && !std::mem::replace(&mut fm.esc, true) {
                self.say(
                    tf(
                        "Not saved yet. Press Esc again to drop what you typed.",
                        "Pas encore enregistré. Appuyez encore sur Échap pour abandonner votre saisie.",
                    ),
                    cx,
                );
            } else {
                self.act(Hit::Cancel, cx);
            }
        } else if self.pick.is_some() {
            self.act(Hit::CancelPick, cx);
        } else if self.edit_for == Some(F::Search) && !self.query.is_empty() {
            self.query.clear();
            self.edit_shown = None;
        } else if self.screen == Screen::Main {
            self.edit_for = None;
        }
        cx.repaint();
    }

    fn tick(&mut self, cx: &mut Cx) {
        if self.toast.as_ref().is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(5)) {
            self.toast = None;
        }
        if self.clip.as_ref().is_some_and(|(_, at)| Instant::now() >= *at) {
            self.clear_clipboard();
        }
        // (after the message of what was just saved, which stays its second)
        match self.vault.kept.take() {
            Some(vault::Kept::Copy) => {
                self.note("another state of the vault kept");
                self.say(
                    tf(
                        "Another program had changed the vault's file. That version is kept: Settings, Automatic copies.",
                        "Un autre programme avait changé le fichier du coffre. Cette version est gardée : Réglages, Copies automatiques.",
                    ),
                    cx,
                );
            }
            Some(vault::Kept::Other(file)) => {
                self.note("another vault kept");
                let text = tf(
                    "Another vault had taken the place of this one's file. It is kept as {file}, next to it.",
                    "Un autre coffre avait pris la place du fichier de celui-ci. Il est gardé sous le nom {file}, à côté.",
                );
                self.say(fill(text, &[&file]), cx);
            }
            None => {}
        }
        if self.vault.unsaved() {
            self.retries += 1;
            if self.retries >= 5 {
                self.save_again(cx);
            }
        }
        if self.screen == Screen::Main {
            let mins = self.set.autolock_min;
            if mins > 0 && self.last_use.elapsed() >= Duration::from_secs(mins as u64 * 60) {
                self.lock("idle", cx);
            }
        }
        let busy = self.screen == Screen::Main || self.toast.is_some() || self.clip.is_some() || self.vault.unsaved();
        if !busy {
            cx.timer(TICK, None);
        }
        cx.repaint();
    }

    /// At the end of an image: the timer that asks for the next one of the bar (`code_bar`), or none.
    pub fn set_glide(&mut self) {
        let next = self.code_bar.filter(|(bar, _)| self.in_sight(*bar)).map(|b| b.1);
        if next != self.gliding {
            self.gliding = next;
            self.win.timer(GLIDE, next);
        }
    }

    fn glide(&mut self, cx: &mut Cx) {
        if self.code_bar.is_some_and(|(bar, _)| self.in_sight(bar)) {
            cx.repaint();
        } else if self.gliding.take().is_some() {
            // (hidden, or behind another window: the image of every second, `tick`, starts it again)
            cx.timer(GLIDE, None);
            self.note("glide stopped");
        }
    }

    /// Some of this part of the window is on the screen: not hidden, minimized, on another virtual desktop or behind
    /// another window.
    fn in_sight(&self, r: Rect) -> bool {
        [0.02, 0.5, 0.98].iter().any(|k| sys::seen(self.win.hwnd, self.win.to_screen(pt(r.x + r.w * k, r.y + r.h / 2.0))))
    }

    /// Quitting for good: the clipboard is cleared if it still holds a secret, the shortcut and icon go away.
    pub fn shutdown(&mut self) {
        self.last_minute();
        sys::set_hotkey(self.win.hwnd, None);
        sys::watch_session(self.win.hwnd, false);
        sys::tray_remove(self.win.hwnd);
        self.vault.lock();
    }

    /// The app is about to end (quit, or Windows closing): what is not saved is written, the clipboard cleared.
    fn last_minute(&mut self) {
        self.vault.retry();
        for _ in 0..8 {
            self.clear_clipboard();
            if self.clip.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// The row the arrow keys, Page Up and Down, Home and End lead to from `at` in a list of `n` rows (`page`: how many are
/// seen at once).
pub fn list_step(vk: u16, at: Option<usize>, n: usize, page: usize) -> Option<usize> {
    let last = n.checked_sub(1)?;
    let to = match (vk, at) {
        (0x26, Some(k)) => k.saturating_sub(1),
        (0x28, Some(k)) => k + 1,
        (0x21, Some(k)) => k.saturating_sub(page),
        (0x22, Some(k)) => k + page,
        (0x23, _) => last,
        (0x24, _) | (0x26 | 0x28 | 0x21 | 0x22, None) => 0,
        _ => return None,
    };
    Some(to.min(last))
}

/// The fields of the form for each kind, in the order they are shown.
pub fn form_fields(k: Kind) -> &'static [F] {
    match k {
        Kind::Login => &[F::Title, F::User, F::Pass, F::Url, F::Totp, F::Folder, F::Tags, F::Notes],
        Kind::Totp => &[F::Title, F::User, F::Totp, F::Folder, F::Tags, F::Notes],
        Kind::Note => &[F::Title, F::Folder, F::Tags, F::Notes],
        Kind::Card => &[F::Title, F::Holder, F::Number, F::Expiry, F::Cvv, F::Folder, F::Tags, F::Notes],
    }
}

pub fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Login => tr("Login"),
        Kind::Totp => tr("2FA code"),
        Kind::Note => tr("Secure note"),
        Kind::Card => tr("Card"),
    }
}

pub fn strength_name(s: Strength) -> &'static str {
    match s.0 {
        0 => tr("Very weak"),
        1 => tr("Weak"),
        2 => tr("Fair"),
        3 => tr("Strong"),
        _ => tr("Very strong"),
    }
}

impl Handler for App {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.paint_all(c, cx);
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        if matches!(ev, Event::MouseDown { .. } | Event::Key { .. } | Event::Wheel { .. } | Event::EditChanged(_) | Event::EditKey { .. }) {
            self.last_use = Instant::now();
        }
        match ev {
            Event::MouseMove { p, .. } => {
                if let Some((name, r)) = self.drag {
                    let v = ((p.x - r.x) / r.w).clamp(0.0, 1.0);
                    self.set_slider(name, v);
                    cx.repaint();
                    return;
                }
                let h = self.hits.at(p).cloned();
                if let Some((bar, y0, s0)) = self.drag_bar {
                    *self.scroll_of(bar) = (s0 + (p.y - y0) * self.bar_k[bar as usize]).max(0.0);
                    cx.repaint();
                    return;
                }
                if (self.menu_new || self.menu_lang)
                    && let Some(k) = h.as_ref().and_then(|h| self.menu_ids.iter().position(|i| i == h))
                {
                    self.menu_hi = Some(k);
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
                // an open menu: a click beside it only closes it
                if (self.menu_new || self.menu_lang) && !h.as_ref().is_some_and(|h| self.menu_ids.contains(h)) {
                    self.menu_new = false;
                    self.menu_lang = false;
                    self.pressed = None;
                    cx.repaint();
                    return;
                }
                if let Some(Hit::Bar(bar)) = h {
                    self.drag_bar = Some((bar, p.y, *self.scroll_of(bar)));
                    cx.capture(true);
                    return;
                }
                if let Some(Hit::Slider(name)) = &h
                    && let Some(r) = self.hits.rect_of(|x| x == &Hit::Slider(name))
                {
                    self.drag = Some((name, r));
                    self.set_slider(name, ((p.x - r.x) / r.w).clamp(0.0, 1.0));
                }
                if !matches!(h, Some(Hit::Field(_) | Hit::Reveal(_) | Hit::Generate | Hit::QrImage | Hit::FolderChip(_))) {
                    // a click outside the fields closes the open one (its text stays)
                    if self.edit_for.is_some() && self.screen == Screen::Main && self.modal.is_none() {
                        self.edit_for = None;
                    }
                }
                self.pressed = h;
                cx.capture(true);
                cx.repaint();
            }
            Event::MouseDown { p, button: Button::Right, .. } => {
                if let Some(Hit::Nav(View::Folder(name))) = self.hits.at(p).cloned()
                    && !self.keep_form(cx)
                {
                    self.open_modal(Modal::DeleteFolder(name), cx);
                }
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                cx.capture(false);
                if self.drag_bar.take().is_some() {
                    cx.repaint();
                    return;
                }
                if self.drag.take().is_some() {
                    self.set.save();
                    self.pressed = None;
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
            Event::Wheel { p, dy, .. } => {
                self.menu_lang = false;
                self.menu_new = false;
                let step = dy * 60.0;
                if self.modal.is_none() && self.screen == Screen::Main {
                    let bar = if p.x < SIDEBAR_W && self.folder_max > 0.0 {
                        Bar::Folders
                    } else if !self.view.page() && p.x < SIDEBAR_W + LIST_W {
                        Bar::List
                    } else {
                        Bar::Page
                    };
                    let s = self.scroll_of(bar);
                    *s = (*s - step).max(0.0);
                }
                cx.repaint();
            }
            Event::EditChanged(text) => {
                if let Some(f) = self.edit_shown {
                    self.set_value(f, text);
                    if matches!(f, F::Master | F::Master2) {
                        self.caps = sys::caps_lock();
                    }
                    if matches!(f, F::Master | F::Master2 | F::Pass | F::Search | F::ModalB) {
                        cx.repaint();
                    }
                }
            }
            Event::EditKey { vk: 0x0D, .. } => self.submit(cx),
            Event::EditKey { vk: 0x1B, .. } => self.escape(cx),
            // from the search, the arrows choose in the list under it
            Event::EditKey { vk: vk @ (0x26 | 0x28), .. } if self.edit_for == Some(F::Search) && self.list_shown() => {
                self.move_in_list(vk);
                cx.repaint();
            }
            Event::EditKey { .. } | Event::EditBlur => {}
            Event::Key { vk, mods, .. } => {
                if (self.menu_new || self.menu_lang) && vk != 0x1B {
                    // an open menu: the arrows move in it, Enter chooses
                    match list_step(vk, self.menu_hi, self.menu_ids.len(), 4) {
                        Some(k) => self.menu_hi = Some(k),
                        None if matches!(vk, 0x0D | 0x20) => {
                            if let Some(h) = self.menu_hi.and_then(|k| self.menu_ids.get(k)).cloned() {
                                self.act(h, cx);
                            }
                        }
                        None => return,
                    }
                    cx.handled();
                    cx.repaint();
                    return;
                }
                if vk == 0x14 {
                    self.caps = sys::caps_lock();
                    cx.repaint();
                }
                match (vk, mods.ctrl) {
                    (0x1B, _) => self.escape(cx),
                    // the automatic copies: the arrows choose
                    (0x21..=0x28, _) if matches!(self.modal, Some(Modal::Copies(_))) => {
                        let Some(Modal::Copies(i)) = self.modal else { return };
                        let Some(k) = list_step(vk, Some(i), self.copies.len(), 4) else { return };
                        self.modal = Some(Modal::Copies(k));
                    }
                    (0x0D, _) if self.modal.is_some() => self.modal_ok(cx),
                    // the shortcut's list: Enter types the chosen login
                    (0x0D, _) if self.pick.is_some() && self.screen == Screen::Main => self.type_picked(cx),
                    (0x21..=0x24 | 0x26 | 0x28, false) if self.list_shown() => {
                        if !self.move_in_list(vk) {
                            return;
                        }
                    }
                    // on a row of the list: Enter copies what it is kept for
                    (0x0D, false) if self.list_shown() && self.on_row() => self.copy_main(cx),
                    (0x43, true) if self.list_shown() => self.copy_main(cx),
                    (0x42, true) if self.list_shown() => self.act(Hit::Copy("username"), cx),
                    (0x54, true) if self.list_shown() => self.act(Hit::Copy("code"), cx),
                    (0x46, true) if self.screen == Screen::Main => {
                        if !self.keep_form(cx) {
                            self.edit_for = Some(F::Search);
                            self.form = None;
                            if self.view.page() {
                                self.view = View::All;
                            }
                        }
                    }
                    (0x4E, true) if self.screen == Screen::Main => self.new_entry(Kind::Login, cx),
                    (0x4C, true) => self.lock("keyboard", cx),
                    _ => return,
                }
                cx.handled();
                cx.repaint();
            }
            Event::Timer(TICK) => self.tick(cx),
            Event::Timer(GLIDE) => self.glide(cx),
            Event::Opened(text) if text == "quit" => {
                // (the program is being removed: nothing to ask)
                self.told_of_form();
                self.quitting = true;
                self.update_keep();
                cx.after(|w| w.close());
            }
            Event::Opened(_) => {
                self.show_window();
                cx.repaint();
            }
            Event::SystemTheme => {
                self.t = crate::theme(&self.set);
                self.win.set_dark(self.t.dark);
                self.edit_shown = None;
                cx.repaint();
            }
            Event::Close => self.shutdown(),
            Event::EndSession => {
                self.note("windows is closing");
                self.last_minute();
                if let Some(s) = self.sealed.take().or_else(|| self.seal_form()) {
                    let kept = vault::write_atomic(&settings::form_path(), &s.bytes).is_ok();
                    self.note(if kept { "form kept" } else { "form not kept" });
                    self.sealed = (!self.vault.unlocked()).then_some(s);
                }
            }
            Event::TaskbarCreated => sys::tray_add(self.win.hwnd, "Plume Passwords"),
            Event::Active(on) => {
                if on && self.view == View::Settings {
                    self.autostart = sys::autostart();
                }
                cx.repaint();
            }
            Event::Resized | Event::Scale => cx.repaint(),
            _ => {}
        }
    }

    fn area(&self, p: Pt) -> Area {
        match self.hits.at(p) {
            Some(Hit::Max) => Area::MaxButton,
            Some(Hit::Min | Hit::Close) => Area::Control,
            Some(_) if p.y < TITLE_H => Area::Control,
            _ if p.y < TITLE_H => Area::Caption,
            _ => Area::Client,
        }
    }

    fn cursor(&self, p: Pt) -> Cursor {
        match self.hits.at(p) {
            Some(Hit::Min | Hit::Max | Hit::Close | Hit::Backdrop | Hit::Bar(_)) | None => Cursor::Arrow,
            Some(Hit::Field(_)) => Cursor::Arrow,
            Some(_) => Cursor::Hand,
        }
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::list_step;

    #[test]
    fn the_arrow_keys_go_through_the_list() {
        assert_eq!(list_step(0x28, None, 5, 3), Some(0));
        assert_eq!(list_step(0x28, Some(0), 5, 3), Some(1));
        assert_eq!(list_step(0x28, Some(4), 5, 3), Some(4));
        assert_eq!(list_step(0x26, Some(0), 5, 3), Some(0));
        assert_eq!(list_step(0x22, Some(0), 5, 3), Some(3));
        assert_eq!(list_step(0x21, Some(4), 5, 3), Some(1));
        assert_eq!((list_step(0x24, Some(4), 5, 3), list_step(0x23, Some(0), 5, 3)), (Some(0), Some(4)));
        assert_eq!((list_step(0x28, None, 0, 3), list_step(0x41, Some(1), 5, 3)), (None, None));
    }
}
