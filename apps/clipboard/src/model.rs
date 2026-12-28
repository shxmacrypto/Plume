//! What both windows share: the history, the settings, the theme, and what goes to the clipboard.

use crate::{
    clip::{self, Put},
    detect,
    hotkey::{self, Hotkey},
    image, input, ocr,
    origin::{self, Origin},
    settings::Settings,
    store::{self, Entry, Item, Kind, Store, Together},
    sys::Open,
    transform::Change,
};
use plume_ui::{Color, Cx, Handler, Sender, Theme, Window};
use std::{
    cell::RefCell,
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use windows::Win32::Foundation::HWND;

/// Timers of the main window.
pub const SAVE: usize = 1;
pub const PRUNE: usize = 2;
pub const RETRY: usize = 3;
pub const TOAST: usize = 4;
pub const REVEAL: usize = 5;
pub const CHECK: usize = 6;

/// Dark or not when the app's own setting says "system": Plume Suite's choice (Settings > Appearance), else
/// Plume Web's, else Windows' (`plume_ui::look`).
pub fn system_dark() -> bool {
    plume_ui::look::dark("system")
}

/// Plume Clipboard's accent: the fuchsia of its icon.
pub const ACCENT: u32 = 0xc026d3;

/// Plume Clipboard's colours: Plume's theme with its fuchsia accent.
pub fn theme_for(set: &Settings) -> Theme {
    let dark = match set.theme.as_str() {
        "dark" => true,
        "light" => false,
        _ => system_dark(),
    };
    Theme::new(dark, plume_ui::look::accent(Some(Color::hex(ACCENT))))
}

/// An item deleted, kept until the next one is, to bring it back.
struct Removed {
    pos: usize,
    item: Item,
    images: Option<(Vec<u8>, Vec<u8>)>,
    at: std::time::Instant,
}

/// Why a picture is not kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotKept {
    /// Larger than the setting allows.
    TooLarge,
    /// It could not be written (a full disk).
    NotSaved,
}

/// How long an item deleted can be brought back.
const UNDO_SECS: u64 = 60;

pub struct Model {
    pub dir: PathBuf,
    pub store: Store,
    pub set: Settings,
    pub theme: Theme,
    pub dirty: bool,
    /// Something could not be written: said in the window and by the icon, and tried again.
    pub unsaved: bool,
    /// Settings not on the disk yet; a history that cannot be written at all this time.
    settings_left: bool,
    refused: bool,
    /// The picture whose text is being read.
    pub reading: Option<u64>,
    /// The item being opened outside (0: none).
    opening: Arc<AtomicU64>,
    /// Writes the history on its own thread.
    pub saver: store::Saver,
    /// Grows at each change of the history: the windows rebuild their lists.
    pub version: u64,
    /// The clipboard's sequence number after Plume's own last write (that change is not a new copy).
    pub own_seq: u32,
    pub autostart: bool,
    /// The shortcut in service, and whether Windows accepted it.
    pub hotkey: Option<Hotkey>,
    pub hotkey_ok: bool,
    pub main: Option<Window>,
    pub panel: Option<Window>,
    /// The programs copied from, as they are shown (by file name).
    origins: RefCell<HashMap<String, Origin>>,
    /// The last item deleted: its place, the item, its picture and thumbnail.
    removed: Option<Removed>,
    /// What happened, for the test socket.
    pub log: Vec<String>,
}

impl Model {
    pub fn load() -> Model {
        let dir = store::dir();
        let set = Settings::load(&dir);
        let mut store = Store::load_from(&dir);
        let removed = store.prune(set.max_items as usize, set.days, set.secret_secs(), store::now());
        for it in &removed {
            store::delete_image(&dir, it.id);
        }
        let theme = theme_for(&set);
        Model {
            dirty: !removed.is_empty(),
            unsaved: false,
            settings_left: false,
            refused: false,
            reading: None,
            opening: Arc::default(),
            saver: store::Saver::start(),
            dir,
            store,
            set,
            theme,
            version: 1,
            own_seq: 0,
            autostart: crate::sys::autostart(),
            hotkey: None,
            hotkey_ok: false,
            main: None,
            panel: None,
            origins: RefCell::default(),
            removed: None,
            log: Vec::new(),
        }
    }

    pub fn note(&mut self, s: impl Into<String>) {
        self.log.push(s.into());
        if self.log.len() > 200 {
            self.log.remove(0);
        }
    }

    /// The real name and the icon of the program `exe`. The first time they are read on a thread, and both windows are
    /// drawn again when they are there.
    pub fn origin(&self, exe: &str) -> Origin {
        if exe.is_empty() {
            return Origin::default();
        }
        let key = exe.to_lowercase();
        if let Some(o) = self.origins.borrow().get(&key) {
            return o.clone();
        }
        let o = Origin { name: origin::plain_name(exe), icon: None };
        // (the first image is drawn before the windows are known here: nothing is kept then, so that they are read later)
        if self.main.is_none() {
            return o;
        }
        self.origins.borrow_mut().insert(key.clone(), o.clone());
        let path = self.store.apps.get(&key).map(PathBuf::from);
        if let Some(sender) = self.main.map(|m| m.sender()) {
            std::thread::spawn(move || {
                image::init_thread();
                let (name, icon) = origin::read(&key, path);
                sender.send(move |h, cx| {
                    if let Some(a) = crate::ui::with_app(h) {
                        let m = a.model.borrow();
                        m.origins.borrow_mut().insert(key, Origin { name, icon: icon.map(Rc::new) });
                        if let Some(p) = m.panel {
                            p.repaint();
                        }
                        cx.repaint();
                    }
                });
            });
        }
        o
    }

    /// A copy came from the program at `path`: its name and icon are read there.
    pub fn seen_app(&mut self, exe: &str, path: &str) {
        if !exe.is_empty() && !path.is_empty() && self.store.apps.insert(exe.to_string(), path.to_string()).as_deref() != Some(path) {
            self.origins.borrow_mut().remove(exe);
        }
    }

    pub fn main_hwnd(&self) -> HWND {
        self.main.map(|w| w.hwnd).unwrap_or_default()
    }

    /// The history changed: both windows are redrawn, and it is saved a moment later.
    pub fn changed(&mut self) {
        self.dirty = true;
        self.version += 1;
        if let Some(m) = self.main {
            m.timer(SAVE, Some(1200));
            m.repaint();
        }
        if let Some(p) = self.panel {
            p.repaint();
        }
    }

    /// Saves the history if it changed (or if the last write failed), on the saver's thread; the pictures left too.
    pub fn save(&mut self) {
        if self.settings_left {
            self.save_settings();
        }
        if self.dirty || self.saver.failed() {
            self.refused = !self.saver.save(&self.store, &self.dir, self.set.encrypt);
            self.dirty = self.refused;
        }
        if self.saver.pictures_failed() {
            self.seal_pictures();
        }
    }

    /// A moment after a save: whether something is still not on the disk (it is then tried again a little later). None
    /// if that is not known yet.
    pub fn check_saved(&mut self) -> Option<bool> {
        if self.saver.busy() {
            return None;
        }
        self.unsaved = self.refused || self.settings_left || self.saver.failed() || self.saver.pictures_failed();
        if self.unsaved
            && let Some(m) = self.main
        {
            m.timer(SAVE, Some(10_000));
        }
        Some(self.unsaved)
    }

    /// At quit, or when Windows ends the session: saved, and waited for until it is on disk.
    pub fn save_and_wait(&mut self) {
        self.save();
        self.saver.flush();
    }

    pub fn save_settings(&mut self) {
        self.settings_left = !self.set.save(&self.dir);
        if self.settings_left
            && let Some(m) = self.main
        {
            m.timer(SAVE, Some(1200));
        }
    }

    /// Registers the shortcut of the settings (or the test's); false if another app already has it.
    pub fn register_hotkey(&mut self) -> bool {
        let hwnd = self.main_hwnd();
        hotkey::unregister(hwnd);
        self.hotkey = hotkey::wanted(&self.set.hotkey);
        self.hotkey_ok = self.hotkey.is_some_and(|h| h.register(hwnd));
        let msg =
            format!("hotkey {} {}", self.hotkey.map(|h| h.label()).unwrap_or("none".into()), if self.hotkey_ok { "registered" } else { "not registered" });
        self.note(msg);
        self.hotkey_ok
    }

    /// Why a copy from `app` is not kept now, if it is not.
    pub fn refuse(&self, app: &str) -> Option<&'static str> {
        if self.set.paused {
            Some("paused")
        } else if self.set.ignores(app) {
            Some("ignored app")
        } else {
            None
        }
    }

    /// Applies the limits now (items, days, sensitive items' short life). Returns whether anything went.
    pub fn prune_now(&mut self) -> bool {
        // (something deleted does not stay in memory)
        if !self.can_undo() {
            self.removed = None;
        }
        let removed = self.store.prune(self.set.max_items as usize, self.set.days, self.set.secret_secs(), store::now());
        for it in &removed {
            store::delete_image(&self.dir, it.id);
        }
        !removed.is_empty()
    }

    fn added(&mut self, id: u64, fresh: bool, what: &str) {
        self.prune_now();
        self.note(format!("{} {what} #{id}", if fresh { "added" } else { "moved up" }));
        self.changed();
    }

    /// Keeps a copied text. A sensitive one (password, IP address, key) is marked, loses its formatting, or is
    /// not kept at all if the settings say so (None).
    pub fn add_text(&mut self, text: String, html: Option<String>, rtf: Option<String>, app: &str) -> Option<u64> {
        let secret = detect::detect(&text, self.set.wanted());
        if secret.is_some() && self.set.never_keep_secrets {
            self.note("skipped: sensitive");
            return None;
        }
        let kind = clip::kind_of_text(&text);
        let (html, rtf) = if secret.is_some() { (None, None) } else { (html, rtf) };
        let it = Item { html, rtf, secret, app: app.to_string(), ..Item::text(&text, kind) };
        let (id, fresh) = self.store.add(it, store::now());
        let what = match secret {
            Some(s) => format!("sensitive {s:?}").to_lowercase(),
            None if kind == Kind::Link => "link".into(),
            None => "text".into(),
        };
        self.added(id, fresh, &what);
        Some(id)
    }

    /// Removes every sensitive item ("Clear sensitive items").
    pub fn clear_secrets(&mut self) -> usize {
        self.removed = None;
        let n = self.store.clear_secrets().len();
        self.note(format!("cleared {n} sensitive"));
        self.changed();
        n
    }

    /// The kinds to hide changed: every text is looked at again.
    pub fn reclassify(&mut self) {
        let want = self.set.wanted();
        if self.store.reclassify(store::now(), |t| detect::detect(t, want)) {
            self.changed();
        }
    }

    pub fn add_files(&mut self, files: Vec<String>, app: &str) -> u64 {
        let (id, fresh) = self.store.add(Item { app: app.to_string(), ..Item::files(files) }, store::now());
        self.added(id, fresh, "files");
        id
    }

    /// A picture already turned into PNG (by a worker thread).
    pub fn add_image(&mut self, w: u32, h: u32, hash: u64, png: &[u8], thumb: &[u8], app: &str) -> Result<u64, NotKept> {
        if png.len() as u64 > self.set.max_image_mb as u64 * 1024 * 1024 {
            self.note(format!("skipped picture: {} bytes", png.len()));
            return Err(NotKept::TooLarge);
        }
        let it = Item { app: app.to_string(), ..Item::image(w, h, hash, png.len() as u64) };
        let (id, fresh) = self.store.add(it, store::now());
        if fresh {
            let enc = self.set.encrypt;
            if !store::write_image(&self.dir, id, false, png, enc) || !store::write_image(&self.dir, id, true, thumb, enc) {
                // (a line that could never be pasted is not shown)
                store::delete_image(&self.dir, id);
                self.store.remove(id);
                self.note("picture not saved");
                return Err(NotKept::NotSaved);
            }
        }
        self.added(id, fresh, "image");
        Ok(id)
    }

    pub fn remove(&mut self, id: u64) {
        let pos = self.store.items.iter().position(|i| i.id == id).unwrap_or(0);
        if let Some(item) = self.store.remove(id) {
            let images =
                (item.kind == Kind::Image).then(|| Some((store::read_image(&self.dir, id, false)?, store::read_image(&self.dir, id, true)?))).flatten();
            store::delete_image(&self.dir, id);
            // (a picture that cannot be read again cannot be brought back)
            self.removed = (item.kind != Kind::Image || images.is_some()).then_some(Removed { pos, item, images, at: std::time::Instant::now() });
            self.note(format!("removed #{id}"));
            self.changed();
        }
    }

    /// Something deleted can be brought back.
    pub fn can_undo(&self) -> bool {
        self.removed.as_ref().is_some_and(|r| r.at.elapsed().as_secs() < UNDO_SECS)
    }

    /// Brings back the last item deleted, where it was. Returns its id.
    pub fn undo_remove(&mut self) -> Option<u64> {
        if !self.can_undo() {
            return None;
        }
        let r = self.removed.take()?;
        let id = r.item.id;
        if let Some((full, thumb)) = &r.images {
            let enc = self.set.encrypt;
            if !store::write_image(&self.dir, id, false, full, enc) || !store::write_image(&self.dir, id, true, thumb, enc) {
                return None;
            }
        }
        self.store.restore(r.pos, r.item);
        self.note(format!("brought back #{id}"));
        self.changed();
        self.store.get(id).map(|i| i.id)
    }

    pub fn clear(&mut self) {
        self.removed = None;
        for it in self.store.clear() {
            store::delete_image(&self.dir, it.id);
        }
        self.note("cleared");
        self.changed();
    }

    pub fn set_pin(&mut self, id: u64, on: bool) {
        if on {
            self.store.set_pin(id, true);
        } else {
            self.store.unpin(id, store::now());
        }
        self.changed();
    }

    /// `private`: marked so that Windows' clipboard history and cloud clipboard do not keep it (a sensitive item).
    fn write(&mut self, put: &Put, what: &str, private: bool) -> bool {
        // tests: the user's clipboard stays theirs, the write is only written down
        let line = format!("clipboard <- {what}{}", if private { " (kept out of clipboard history)" } else { "" });
        if input::log_fake(&line) {
            self.note(line);
            return true;
        }
        match clip::write_ex(self.main_hwnd(), put, private) {
            Some(seq) => {
                self.own_seq = seq;
                true
            }
            None => false,
        }
    }

    /// Puts an item back on the clipboard (`plain`: the text without its formatting) and moves it to the top.
    pub fn put(&mut self, id: u64, plain: bool) -> bool {
        let Some(it) = self.store.get(id).cloned() else { return false };
        let ok = self.put_item(&it, plain, false);
        if ok {
            self.store.touch(id, store::now());
            self.changed();
        }
        ok
    }

    /// The write itself; `real`: always on the clipboard even in a test, marked private (the round trip of the
    /// test socket: Windows' clipboard history does not keep it).
    pub fn put_item(&mut self, it: &Item, plain: bool, real: bool) -> bool {
        // the test log never shows a sensitive value: its fingerprint proves which value went
        let mut what = format!("#{} {:?}{} {}", it.id, it.kind, if plain { " plain" } else { "" }, it.preview(40));
        if matches!(it.kind, Kind::Text | Kind::Link) {
            what.push_str(&format!(" [fnv {:016x}]", store::hash(it.kind, it.text.as_bytes())));
        }
        let png;
        let dib;
        let files_text;
        let put = match it.kind {
            Kind::Text | Kind::Link => {
                Put::Text { text: &it.text, html: if plain { None } else { it.html.as_deref() }, rtf: if plain { None } else { it.rtf.as_deref() } }
            }
            Kind::Files if plain => {
                files_text = it.files.join("\r\n");
                Put::Text { text: &files_text, html: None, rtf: None }
            }
            Kind::Files => Put::Files(&it.files),
            Kind::Image => {
                let Some(p) = store::read_image(&self.dir, it.id, false) else { return false };
                let Some(b) = image::decode(&p) else { return false };
                png = p;
                dib = image::to_dib(&b);
                Put::Image { png: &png, dib: &dib }
            }
        };
        if real {
            return match clip::write_ex(self.main_hwnd(), &put, true) {
                Some(seq) => {
                    self.own_seq = seq;
                    true
                }
                None => false,
            };
        }
        // a sensitive item pasted again does not go into Windows' own clipboard history (Win+V) or the cloud
        self.write(&put, &what, it.secret.is_some())
    }

    /// Puts an item on the clipboard in another form. The history keeps it as it was copied.
    pub fn put_changed(&mut self, id: u64, change: Change) -> bool {
        let Some(it) = self.store.get(id) else { return false };
        let Some(text) = change.apply(&it.text, plume_ui::lang::current()) else { return false };
        // (its lines are Plume's own)
        let text = if change == Change::Json { clip::crlf(&text) } else { text };
        let secret = it.secret.is_some();
        let what = format!("#{id} {change:?} [fnv {:016x}]", store::hash(Kind::Text, text.as_bytes()));
        let ok = self.write(&Put::Text { text: &text, html: None, rtf: None }, &what, secret);
        if ok {
            self.store.touch(id, store::now());
            self.changed();
        }
        ok
    }

    /// Opens a link in the browser, or the folder of copied files with the first of them selected. On a thread: a server
    /// can be long to answer. The window `from` is then told whether it could. Nothing more while the same item is still
    /// being opened (the keys held down).
    pub fn open_item(&self, id: u64, from: Sender, told: impl FnOnce(bool, &mut dyn Handler, &mut Cx) + Send + 'static) {
        let Some(it) = self.store.get(id).filter(|i| i.can_open()) else { return };
        if self.opening.swap(id, Ordering::Relaxed) == id {
            return;
        }
        let target = if it.kind == Kind::Files { it.files.first().cloned() } else { it.address() }.unwrap_or_default();
        // (tests: only written down)
        let fake = input::log_fake(&format!("open {target}"));
        let what = if it.kind == Kind::Files { Open::File(target.into()) } else { Open::Address(target) };
        let opening = self.opening.clone();
        std::thread::spawn(move || {
            let ok = if fake { input::open_fake() } else { what.go() };
            let _ = opening.compare_exchange(id, 0, Ordering::Relaxed, Ordering::Relaxed);
            from.send(move |h, cx| told(ok, h, cx));
        });
    }

    pub fn put_snippet(&mut self, id: u64) -> bool {
        let Some(s) = self.store.snippet(id).cloned() else { return false };
        let text = clip::crlf(&s.text);
        let what = format!("snippet {} [fnv {:016x}]", s.trigger, store::hash(Kind::Text, text.as_bytes()));
        self.write(&Put::Text { text: &text, html: None, rtf: None }, &what, false)
    }

    /// Several lines of the panel at once, one under the other.
    pub fn put_together(&mut self, lines: &[Entry]) -> bool {
        let n = lines.len();
        match self.store.together(lines) {
            Some(Together::Files(list)) => self.write(&Put::Files(&list), &format!("{n} together: {} files", list.len()), false),
            Some(Together::Text { text, secret }) => {
                let what = format!("{n} together [fnv {:016x}]", store::hash(Kind::Text, text.as_bytes()));
                self.write(&Put::Text { text: &text, html: None, rtf: None }, &what, secret)
            }
            None => false,
        }
    }

    /// Starts to read the text of a picture, on a thread: the main window gets it (`App::text_read`). False if there is
    /// nothing to read, or one is being read already.
    pub fn read_picture(&mut self, id: u64) -> bool {
        let Some(main) = self.main else { return false };
        if self.reading.is_some() || self.store.get(id).is_none_or(|i| i.kind != Kind::Image) {
            return false;
        }
        self.reading = Some(id);
        let (dir, sender) = (self.dir.clone(), main.sender());
        std::thread::spawn(move || {
            image::init_thread();
            let read = store::read_image(&dir, id, false).and_then(|p| image::decode(&p)).ok_or(ocr::Failure::Failed).and_then(|b| ocr::read(&b));
            sender.send(move |h, cx| {
                if let Some(a) = crate::ui::with_app(h) {
                    a.text_read(id, read, cx);
                }
            });
        });
        true
    }

    /// The text read in the picture `id`, on the clipboard; and in the history, unless nothing is kept now (paused), or
    /// it is sensitive and those are never kept. Whether it is on the clipboard, and its item.
    pub fn take_text(&mut self, id: u64, text: String) -> (bool, Option<u64>) {
        let text = clip::crlf(&text);
        let app = self.store.get(id).map(|i| i.app.clone()).unwrap_or_default();
        let kept = if self.set.paused { None } else { self.add_text(text.clone(), None, None, &app) };
        match kept {
            Some(id) => (self.put(id, true), Some(id)),
            None => (self.write(&Put::Text { text: &text, html: None, rtf: None }, "the text of a picture", true), None),
        }
    }

    /// The encryption setting changed: the history and its pictures are written again the new way.
    pub fn reseal(&mut self) {
        self.dirty = true;
        self.save();
        self.seal_pictures();
    }

    /// The pictures that do not have the form of the setting get it, on the saver's thread: after the setting changed, or
    /// at start for those the last time left. A moment later, whether it worked is looked at as after a save.
    pub fn seal_pictures(&self) {
        self.saver.pictures(&self.store, &self.dir, self.set.encrypt);
        if let Some(m) = self.main {
            m.timer(SAVE, Some(1200));
        }
    }
}
