//! The history: what was copied (newest first), the pinned items and the snippets. Kept in
//! %LOCALAPPDATA%\Plume\Clipboard (PLUME_CLIPBOARD_DIR for tests): `history.json`, or `history.dat` when the history
//! is encrypted (sealed by Windows for this user, DPAPI), and the pictures in `images\`.

use crate::{clip, crypto, detect::Secret, page};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Text,
    Link,
    Image,
    Files,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: u64,
    pub kind: Kind,
    /// The text, the link, or the files' paths (one per line). Empty for a picture.
    pub text: String,
    /// The same text with its formatting, when the app gave it (pasted unless "plain text" is asked).
    pub html: Option<String>,
    pub rtf: Option<String>,
    pub files: Vec<String>,
    /// A picture's size in pixels, and its PNG's size in bytes.
    pub w: u32,
    pub h: u32,
    pub bytes: u64,
    /// Identifies the content: the same copy twice is one item, moved to the top.
    pub hash: u64,
    /// Last copied (seconds since 1970).
    pub at: u64,
    /// The program it was copied from (its exe name).
    pub app: String,
    /// The site of the web page it was copied from ("github.com"), never the rest of its address.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub site: String,
    /// Pinned: its place among the pins (kept forever).
    pub pin: Option<u32>,
    pub count: u32,
    /// Sensitive (a password, an IP address, a key): shown masked, kept sealed and only for a short time.
    pub secret: Option<Secret>,
    /// When it was found sensitive, if later than its copy (the kinds to hide changed): its short time counts from there.
    #[serde(skip_serializing_if = "is_zero")]
    pub marked: u64,
    /// On disk only: a sensitive item's text, sealed by DPAPI (hex), whatever the encryption setting.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub sealed: String,
    /// On disk only: the site of a sensitive item, sealed the same way.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub sealed_site: String,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// What a sensitive item shows instead of its text (always the same length: it does not tell the real one).
pub const MASK: &str = "••••••••••";

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snippet {
    pub id: u64,
    pub name: String,
    /// Typed in the panel to find it, like ";sig".
    pub trigger: String,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Text,
    Links,
    Images,
    Files,
    Pinned,
}

/// Several lines of the panel as one paste.
#[derive(Debug, PartialEq)]
pub enum Together {
    Files(Vec<String>),
    /// One under the other; `secret`: one of them is sensitive.
    Text {
        text: String,
        secret: bool,
    },
}

/// What is kept, pinned items aside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub items: usize,
    /// 0: no limit.
    pub days: u32,
    /// In bytes, 0: no limit.
    pub room: u64,
    pub secret_secs: u64,
}

/// What the limits count now: items that are not pinned, their room on the disk, when the oldest was copied.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Used {
    pub items: usize,
    pub room: u64,
    pub oldest: Option<u64>,
}

/// Where copies come from: a program, or a site.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    App(String),
    Site(String),
}

impl Source {
    pub fn gave(&self, it: &Item) -> bool {
        match self {
            Source::App(a) => it.app == *a,
            Source::Site(s) => it.site == *s,
        }
    }
}

/// A line of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    Snippet(u64),
    Item(u64),
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub items: Vec<Item>,
    pub snippets: Vec<Snippet>,
    pub next_id: u64,
    /// Where the programs copied from are (by file name): their real name and icon are read there.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub apps: BTreeMap<String, String>,
    /// The history on disk could not be read nor moved aside: it is not written over.
    #[serde(skip)]
    pub hold: bool,
}

/// Reads a file an antivirus or a sync program may hold for a moment: a few tries. NotFound at once.
pub fn read_patiently(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut tries = 0;
    loop {
        match std::fs::read(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound && tries < 5 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            r => return r,
        }
    }
}

/// Writes a file in one step: a temporary file next to it (the full name plus `.tmp`), on the disk before it takes
/// the file's place (a power cut right after must not leave an empty history). False if any step failed.
pub fn write_synced(path: &Path, bytes: &[u8]) -> bool {
    let tmp = beside(path, ".tmp");
    write_flushed(&tmp, bytes) && std::fs::rename(&tmp, path).is_ok()
}

/// The same name with `end` added.
fn beside(path: &Path, end: &str) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(end);
    PathBuf::from(p)
}

/// Writes a file and waits until it is on the disk. False, and no file, if any step failed.
fn write_flushed(path: &Path, bytes: &[u8]) -> bool {
    let write = || -> std::io::Result<()> {
        use std::io::Write;
        let mut f = std::fs::File::create(path)?;
        f.write_all(bytes)?;
        f.sync_all()
    };
    let ok = write().is_ok();
    if !ok {
        let _ = std::fs::remove_file(path);
    }
    ok
}

/// Moves a file that could not be read out of the way (`history.dat.bad`, `history.dat.bad2`…). None if it
/// could not be moved.
fn keep_aside(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_string_lossy().to_string();
    for n in 1..100 {
        let aside = path.with_file_name(if n == 1 { format!("{name}.bad") } else { format!("{name}.bad{n}") });
        if !aside.exists() {
            return std::fs::rename(path, &aside).ok().map(|_| aside);
        }
    }
    None
}

/// FNV-1a: a hash that stays the same from one version of Plume to the next (it is saved).
pub fn hash(kind: Kind, data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ kind as u64;
    for b in data {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PLUME_CLIPBOARD_DIR") {
        return PathBuf::from(d);
    }
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Plume").join("Clipboard")
}

/// Lowercase words of a search.
fn words(q: &str) -> Vec<String> {
    q.split_whitespace().map(str::to_lowercase).collect()
}

impl Item {
    pub fn text(text: &str, kind: Kind) -> Item {
        Item { kind, text: text.to_string(), hash: hash(kind, text.as_bytes()), count: 1, ..Default::default() }
    }

    pub fn files(files: Vec<String>) -> Item {
        let text = files.join("\n");
        Item { kind: Kind::Files, hash: hash(Kind::Files, text.to_lowercase().as_bytes()), text, files, count: 1, ..Default::default() }
    }

    pub fn image(w: u32, h: u32, pixels_hash: u64, bytes: u64) -> Item {
        Item { kind: Kind::Image, w, h, bytes, hash: pixels_hash, count: 1, ..Default::default() }
    }

    /// What is searched instead of the text, for the items that show something else.
    fn label(&self) -> Option<String> {
        Some(match (self.kind, self.secret) {
            // a sensitive item is found by its kind, never by what it hides
            (_, Some(Secret::Password)) => "password mot de passe".to_string(),
            (_, Some(Secret::Ip)) => "ip address adresse".to_string(),
            (_, Some(Secret::Key)) => "key token clé".to_string(),
            (Kind::Image, None) => format!("image picture {}x{} {}×{}", self.w, self.h, self.w, self.h),
            _ => return None,
        })
    }

    /// `words`: lowercase, without spaces (as `words` makes them). Each one is in the text or the app's name.
    pub fn matches(&self, words: &[String]) -> bool {
        if words.is_empty() {
            return true;
        }
        let label = self.label();
        let text = label.as_deref().unwrap_or(&self.text);
        words.iter().all(|w| contains_lower(text, w) || contains_lower(&self.app, w) || contains_lower(&self.site, w))
    }

    /// The room it takes on the disk, near enough: its text and formatting, or its picture with the small one.
    pub fn room(&self) -> u64 {
        const AROUND: u64 = 300;
        let small = if self.kind == Kind::Image { self.bytes.min(12 * 1024) } else { 0 };
        let text = self.text.len() + self.html.as_ref().map_or(0, String::len) + self.rtf.as_ref().map_or(0, String::len);
        // (the paths of files are written twice: in the text too)
        let paths: usize = self.files.iter().map(String::len).sum();
        AROUND + (text + paths) as u64 + self.bytes + small
    }

    /// When the short time of a sensitive item started.
    pub fn secret_from(&self) -> u64 {
        self.at.max(self.marked)
    }

    /// A link, or files: there is something to open.
    pub fn can_open(&self) -> bool {
        self.secret.is_none() && (self.kind == Kind::Files || self.address().is_some())
    }

    /// The address a copied link opens: only what a browser or a mail program takes, so that a copied text never
    /// starts anything else.
    pub fn address(&self) -> Option<String> {
        let t = self.text.trim();
        let low = t.chars().take(8).collect::<String>().to_lowercase();
        if self.kind != Kind::Link {
            None
        } else if low.starts_with("www.") {
            Some(format!("https://{t}"))
        } else {
            ["http://", "https://", "mailto:"].iter().any(|s| low.starts_with(s)).then(|| t.to_string())
        }
    }

    pub fn fits(&self, f: Filter) -> bool {
        match f {
            Filter::All => true,
            Filter::Text => self.kind == Kind::Text,
            Filter::Links => self.kind == Kind::Link,
            Filter::Images => self.kind == Kind::Image,
            Filter::Files => self.kind == Kind::Files,
            Filter::Pinned => self.pin.is_some(),
        }
    }

    /// One line to show: the text with its spaces and lines folded, or the files' names; masked if sensitive.
    pub fn preview(&self, max: usize) -> String {
        if self.secret.is_some() {
            return MASK.to_string();
        }
        self.preview_real(max)
    }

    /// The same line, even for a sensitive item (shown while it is revealed).
    pub fn preview_real(&self, max: usize) -> String {
        // only the start is read: a copy can be megabytes long, and the panel draws this at each paint
        let s = match self.kind {
            Kind::Files => join_start(self.files.iter().map(|f| Path::new(f).file_name().map_or(f.as_str().into(), |n| n.to_string_lossy())), ", ", max + 1),
            Kind::Image => format!("{} × {}", self.w, self.h),
            _ => fold_start(&self.text, max + 1),
        };
        if s.chars().count() > max { s.chars().take(max).collect::<String>() + "…" } else { s }
    }
}

/// The text with its spaces and lines folded into single spaces, up to `limit` characters (what follows is not
/// even looked at).
fn fold_start(text: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut n = 0;
    let mut space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            space = n > 0;
            continue;
        }
        for c in if space { Some(' ') } else { None }.into_iter().chain(Some(c)) {
            if n == limit {
                return out;
            }
            out.push(c);
            n += 1;
        }
        space = false;
    }
    out
}

/// Whether `text`, in lowercase, holds `needle` (already lowercase). The search runs at each key typed through the
/// whole history, and a copy can be megabytes long: the text is lowercased a slice at a time, and the reading
/// stops at the first match, instead of a lowercase copy of every text at each key.
fn contains_lower(text: &str, needle: &str) -> bool {
    // slices of 4 KB growing to 64 KB: a word near the start is found at once
    let mut slice = 4096;
    if needle.is_empty() {
        return true;
    }
    if text.len() <= slice {
        return text.to_lowercase().contains(needle);
    }
    let mut buf = String::new();
    // the end of the slice before, for a match across the cut
    let mut tail = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let mut cut = rest.len().min(slice);
        slice = (slice * 2).min(64 * 1024);
        if cut < rest.len() {
            while !rest.is_char_boundary(cut) {
                cut -= 1;
            }
            // just after a space when there is one near the cut: a letter's lowercase (Σ) can depend on its word
            let mut from = cut.saturating_sub(256);
            while !rest.is_char_boundary(from) {
                from -= 1;
            }
            if let Some((i, c)) = rest[from..cut].char_indices().rev().find(|(_, c)| c.is_whitespace()) {
                cut = from + i + c.len_utf8();
            }
        }
        let (part, next) = rest.split_at(cut);
        let low = if part.is_ascii() {
            buf.clear();
            buf.push_str(part);
            buf.make_ascii_lowercase();
            &buf
        } else {
            buf = part.to_lowercase();
            &buf
        };
        if !tail.is_empty() {
            let mut head = needle.len().min(low.len());
            while !low.is_char_boundary(head) {
                head += 1;
            }
            tail.push_str(&low[..head]);
            if tail.contains(needle) {
                return true;
            }
        }
        if low.contains(needle) {
            return true;
        }
        let mut keep = low.len().saturating_sub(needle.len());
        while !low.is_char_boundary(keep) {
            keep -= 1;
        }
        tail.clear();
        tail.push_str(&low[keep..]);
        rest = next;
    }
    false
}

/// The parts joined by `sep`, up to `limit` characters (what follows is not even looked at).
fn join_start<S: AsRef<str>>(parts: impl Iterator<Item = S>, sep: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut n = 0;
    for (i, part) in parts.enumerate() {
        let sep = if i == 0 { "" } else { sep };
        for c in sep.chars().chain(part.as_ref().chars()) {
            if n == limit {
                return out;
            }
            out.push(c);
            n += 1;
        }
    }
    out
}

impl Snippet {
    fn matches(&self, q: &str) -> bool {
        let q = q.trim().to_lowercase();
        if q.is_empty() {
            return false;
        }
        let t = self.trigger.to_lowercase();
        (!t.is_empty() && t.starts_with(&q)) || self.name.to_lowercase().contains(&q) || (q.len() >= 3 && self.text.to_lowercase().contains(&q))
    }
}

/// A trigger as it is kept: no spaces.
pub fn clean_trigger(t: &str) -> String {
    t.chars().filter(|c| !c.is_whitespace()).collect()
}

impl Store {
    pub fn get(&self, id: u64) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn snippet(&self, id: u64) -> Option<&Snippet> {
        self.snippets.iter().find(|s| s.id == id)
    }

    fn new_id(&mut self) -> u64 {
        self.next_id = self.next_id.max(self.items.iter().map(|i| i.id).chain(self.snippets.iter().map(|s| s.id)).max().unwrap_or(0)) + 1;
        self.next_id
    }

    /// Adds a copy. The same content copied again is moved to the top instead. Returns its id and whether it is new.
    pub fn add(&mut self, mut it: Item, now: u64) -> (u64, bool) {
        if let Some(pos) = self.items.iter().position(|i| i.hash == it.hash && i.kind == it.kind) {
            let mut old = self.items.remove(pos);
            // (some programs give what they copy, then write it for good: two changes for one copy)
            if pos > 0 || now.saturating_sub(old.at) > 1 {
                old.count += 1;
            }
            old.at = now;
            if !it.app.is_empty() {
                old.app = it.app;
                old.site = it.site;
            }
            // the newest formatting wins (the same text copied from another app)
            if it.html.is_some() || it.rtf.is_some() {
                old.html = it.html;
                old.rtf = it.rtf;
            }
            let id = old.id;
            self.items.insert(0, old);
            return (id, false);
        }
        it.id = self.new_id();
        it.at = now;
        it.count = it.count.max(1);
        let id = it.id;
        self.items.insert(0, it);
        (id, true)
    }

    /// Moves an item to the top (picked from the panel: it was just used).
    pub fn touch(&mut self, id: u64, now: u64) {
        if let Some(pos) = self.items.iter().position(|i| i.id == id) {
            let mut it = self.items.remove(pos);
            it.at = now;
            self.items.insert(0, it);
        }
    }

    /// Which items stay under these limits, from the newest: at most `items` that are not pinned, none older than
    /// `days`, no more than `room` (the newest one always stays), and sensitive items for `secret_secs` only.
    fn staying<'a>(items: &'a [Item], l: &'a Limits, now: u64) -> impl Iterator<Item = bool> + 'a {
        let oldest = if l.days == 0 { 0 } else { now.saturating_sub(l.days as u64 * 86_400) };
        let oldest_secret = now.saturating_sub(l.secret_secs);
        let (mut kept, mut room, mut full) = (0usize, 0u64, false);
        items.iter().map(move |it| {
            if it.pin.is_some() {
                return true;
            }
            if full || kept >= l.items || it.at < oldest || it.secret.is_some() && it.secret_from() < oldest_secret {
                return false;
            }
            room += it.room();
            // (once there is no more room, everything older goes: not only what is large)
            full = l.room > 0 && kept > 0 && room > l.room;
            kept += !full as usize;
            !full
        })
    }

    /// Applies the limits. Returns what was removed (their pictures are to be deleted).
    pub fn prune(&mut self, l: &Limits, now: u64) -> Vec<Item> {
        let stay: Vec<bool> = Self::staying(&self.items, l, now).collect();
        if stay.iter().all(|s| *s) {
            return Vec::new();
        }
        let mut stay = stay.into_iter();
        let (keep, gone) = std::mem::take(&mut self.items).into_iter().partition(|_| stay.next().unwrap_or(true));
        self.items = keep;
        gone
    }

    /// How many items these limits would remove.
    pub fn over(&self, l: &Limits, now: u64) -> usize {
        Self::staying(&self.items, l, now).filter(|s| !*s).count()
    }

    pub fn used(&self) -> Used {
        self.items.iter().filter(|i| i.pin.is_none()).fold(Used::default(), |u, i| Used {
            items: u.items + 1,
            room: u.room + i.room(),
            oldest: Some(u.oldest.map_or(i.at, |o| o.min(i.at))),
        })
    }

    pub fn remove(&mut self, id: u64) -> Option<Item> {
        let pos = self.items.iter().position(|i| i.id == id)?;
        Some(self.items.remove(pos))
    }

    /// Puts back an item just removed, at the place it had.
    pub fn restore(&mut self, pos: usize, it: Item) {
        // (copied again meanwhile: that one stays)
        if !self.items.iter().any(|i| i.id == it.id || i.hash == it.hash && i.kind == it.kind) {
            self.items.insert(pos.min(self.items.len()), it);
        }
    }

    /// Empties the history; the pins stay.
    pub fn clear(&mut self) -> Vec<Item> {
        let (pins, rest): (Vec<Item>, Vec<Item>) = std::mem::take(&mut self.items).into_iter().partition(|i| i.pin.is_some());
        self.items = pins;
        rest
    }

    /// Removes every sensitive item, pinned or not.
    pub fn clear_secrets(&mut self) -> Vec<Item> {
        let (gone, keep): (Vec<Item>, Vec<Item>) = std::mem::take(&mut self.items).into_iter().partition(|i| i.secret.is_some());
        self.items = keep;
        gone
    }

    /// Looks again at every text (the kinds to hide changed). Returns whether anything changed. What becomes sensitive
    /// is kept its short time from now on, whenever it was copied.
    pub fn reclassify(&mut self, now: u64, find: impl Fn(&str) -> Option<Secret>) -> bool {
        let mut changed = false;
        for it in self.items.iter_mut().filter(|i| matches!(i.kind, Kind::Text | Kind::Link)) {
            let s = find(&it.text);
            if s != it.secret {
                it.marked = if it.secret.is_none() { now } else { it.marked };
                it.secret = s;
                if s.is_some() {
                    it.html = None;
                    it.rtf = None;
                }
                changed = true;
            }
        }
        changed
    }

    pub fn set_pin(&mut self, id: u64, on: bool) {
        let next = self.items.iter().filter_map(|i| i.pin).max().map_or(0, |m| m + 1);
        if let Some(it) = self.items.iter_mut().find(|i| i.id == id) {
            it.pin = if on { Some(it.pin.unwrap_or(next)) } else { None };
        }
    }

    /// No longer pinned: it goes back to the top as if it had just been used, so that the limits do not take it away in
    /// the next minute, whatever its age. Nothing changes for an item that was not pinned.
    pub fn unpin(&mut self, id: u64, now: u64) {
        if self.get(id).is_some_and(|i| i.pin.is_some()) {
            self.set_pin(id, false);
            self.touch(id, now);
        }
    }

    /// The pins in their order.
    pub fn pins(&self) -> Vec<u64> {
        let mut p: Vec<(u32, u64)> = self.items.iter().filter_map(|i| i.pin.map(|o| (o, i.id))).collect();
        p.sort();
        p.into_iter().map(|(_, id)| id).collect()
    }

    /// Moves a pin up (`-1`) or down (`+1`) among the pins.
    pub fn move_pin(&mut self, id: u64, delta: i32) {
        let mut order = self.pins();
        let Some(pos) = order.iter().position(|x| *x == id) else { return };
        let to = pos as i32 + delta;
        if to < 0 || to >= order.len() as i32 {
            return;
        }
        order.swap(pos, to as usize);
        for (n, pid) in order.iter().enumerate() {
            if let Some(it) = self.items.iter_mut().find(|i| i.id == *pid) {
                it.pin = Some(n as u32);
            }
        }
    }

    /// The items of a page of the window: newest first, or the pins in their order.
    pub fn search(&self, q: &str, f: Filter) -> Vec<u64> {
        let w = words(q);
        if f == Filter::Pinned {
            return self.pins().into_iter().filter(|id| self.get(*id).is_some_and(|i| i.matches(&w))).collect();
        }
        self.items.iter().filter(|i| i.fits(f) && i.matches(&w)).map(|i| i.id).collect()
    }

    /// The lines of the panel: the snippets whose trigger or name match (an exact trigger first), then the pins,
    /// then the rest of the history.
    pub fn panel(&self, q: &str) -> Vec<Entry> {
        let mut out = Vec::new();
        let ql = q.trim().to_lowercase();
        let mut snips: Vec<&Snippet> = self.snippets.iter().filter(|s| s.matches(q)).collect();
        snips.sort_by_key(|s| (s.trigger.to_lowercase() != ql, s.name.to_lowercase()));
        out.extend(snips.into_iter().map(|s| Entry::Snippet(s.id)));
        // a trigger typed in full: the search is the trigger, not words to find in the history
        if ql.starts_with(';') && out.iter().any(|e| matches!(e, Entry::Snippet(id) if self.snippet(*id).is_some_and(|s| s.trigger.to_lowercase() == ql))) {
            return out;
        }
        let w = words(q);
        for id in self.pins() {
            if self.get(id).is_some_and(|i| i.matches(&w)) {
                out.push(Entry::Item(id));
            }
        }
        out.extend(self.items.iter().filter(|i| i.pin.is_none() && i.matches(&w)).map(|i| Entry::Item(i.id)));
        out
    }

    /// These lines in this order as one paste: files alone stay files, the rest is their texts (a file: its path), each
    /// on its own line. None if one of them has no text (a picture) or is gone.
    pub fn together(&self, lines: &[Entry]) -> Option<Together> {
        let (mut files, mut texts, mut secret) = (vec![], vec![], false);
        for l in lines {
            match l {
                Entry::Snippet(id) => texts.push(clip::crlf(&self.snippet(*id)?.text)),
                Entry::Item(id) => {
                    let it = self.get(*id)?;
                    secret |= it.secret.is_some();
                    match it.kind {
                        Kind::Image => return None,
                        Kind::Files => {
                            files.extend(it.files.iter().cloned());
                            texts.push(it.files.join("\r\n"));
                        }
                        _ => texts.push(it.text.clone()),
                    }
                }
            }
        }
        let only_files = lines.iter().all(|l| matches!(l, Entry::Item(id) if self.get(*id).is_some_and(|i| i.kind == Kind::Files)));
        if lines.is_empty() {
            None
        } else if only_files {
            Some(Together::Files(files))
        } else {
            // (a text copied with its end of line does not leave an empty line)
            let texts: Vec<&str> = texts.iter().map(|t| t.strip_suffix('\n').map_or(t.as_str(), |t| t.strip_suffix('\r').unwrap_or(t))).collect();
            Some(Together::Text { text: texts.join("\r\n"), secret })
        }
    }

    pub fn save_snippet(&mut self, id: Option<u64>, name: &str, trigger: &str, text: &str) -> u64 {
        let trigger = clean_trigger(trigger);
        match id.and_then(|id| self.snippets.iter().position(|s| s.id == id)) {
            Some(pos) => {
                let s = &mut self.snippets[pos];
                s.name = name.trim().to_string();
                s.trigger = trigger;
                s.text = text.to_string();
                s.id
            }
            None => {
                let id = self.new_id();
                self.snippets.push(Snippet { id, name: name.trim().to_string(), trigger, text: text.to_string() });
                id
            }
        }
    }

    /// Its place and the snippet itself, to bring it back.
    pub fn remove_snippet(&mut self, id: u64) -> Option<(usize, Snippet)> {
        let pos = self.snippets.iter().position(|s| s.id == id)?;
        Some((pos, self.snippets.remove(pos)))
    }

    pub fn restore_snippet(&mut self, pos: usize, s: Snippet) {
        self.snippets.insert(pos.min(self.snippets.len()), s);
    }

    pub fn count(&self, f: Filter) -> usize {
        self.items.iter().filter(|i| i.fits(f)).count()
    }

    // ---- on disk ----

    /// The saved history. A file that is there but cannot be read, opened by Windows (sealed for another account
    /// or another PC) or understood is moved aside (`history.dat.bad`…), and the history starts empty in a new
    /// file; if it cannot even be moved, nothing is saved this session (`hold`), so it is never written over.
    pub fn load_from(dir: &Path) -> Store {
        let mut hold = false;
        let mut found = None;
        for (name, sealed) in [("history.dat", true), ("history.json", false)] {
            let path = dir.join(name);
            let bytes = match read_patiently(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => None,
                Ok(b) if sealed => crypto::unprotect(&b),
                Ok(b) => Some(b),
            };
            match bytes.and_then(|b| serde_json::from_slice::<Store>(&b).ok()) {
                Some(st) => {
                    found = Some(st);
                    break;
                }
                None => hold |= keep_aside(&path).is_none(),
            }
        }
        let read = found.is_some();
        let mut st = found.unwrap_or_default();
        st.hold = hold;
        // the pictures already in images\ keep their numbers: those of a history set aside or held would otherwise
        // be written over by the new history's, or deleted with them
        st.next_id = st.next_id.max(last_image_id(dir));
        // sensitive items: their text unsealed (another account cannot: they are dropped)
        st.items.retain_mut(|it| {
            if it.sealed.is_empty() {
                return it.secret.is_none() || !it.text.is_empty();
            }
            let open = |s: &str| unhex(s).and_then(|b| crypto::unprotect(&b)).and_then(|b| String::from_utf8(b).ok());
            match open(&it.sealed) {
                Some(text) => {
                    it.site = open(&std::mem::take(&mut it.sealed_site)).unwrap_or_default();
                    it.hash = hash(it.kind, text.as_bytes());
                    it.text = text;
                    it.sealed.clear();
                    true
                }
                None => false,
            }
        });
        // an older version kept the whole address of the page with the formatting: its site is enough
        for it in &mut st.items {
            if let Some(html) = it.html.take() {
                if it.site.is_empty() {
                    it.site = page::source_in_html(&html).and_then(page::site_of).unwrap_or_default();
                }
                it.html = page::without_address(&html);
            }
        }
        // pictures left by a crash (written at the copy, the history saved a moment later): deleted, but only when
        // the history was read and no other one is kept (set aside or held), whose pictures they may be
        if read && !hold && !set_aside(dir) {
            clean_images(dir, &st);
        }
        st
    }

    /// What goes on disk: sensitive items always sealed (their text by DPAPI, no formatting, no hash of the
    /// text), whether or not the whole history is encrypted.
    fn for_disk(&self) -> Option<Store> {
        let mut items = self.items.clone();
        for it in items.iter_mut().filter(|i| i.secret.is_some()) {
            it.sealed = hex(&crypto::protect(it.text.as_bytes())?);
            it.text.clear();
            it.html = None;
            it.rtf = None;
            it.hash = 0;
            if !it.site.is_empty() {
                it.sealed_site = hex(&crypto::protect(it.site.as_bytes())?);
                it.site.clear();
            }
        }
        // (only the programs an item still comes from)
        let apps = self.apps.iter().filter(|(k, _)| items.iter().any(|i| i.app == **k)).map(|(k, v)| (k.clone(), v.clone())).collect();
        Some(Store { items, snippets: self.snippets.clone(), next_id: self.next_id, apps, hold: false })
    }

    /// The same save as the saver's, done at once (tests).
    #[cfg(test)]
    pub fn save_to(&self, dir: &Path, encrypt: bool) -> bool {
        if self.hold {
            return false;
        }
        self.for_disk().is_some_and(|disk| disk.write_to(dir, encrypt))
    }

    /// Writes this history (already as `for_disk` makes it), sealed or not.
    fn write_to(&self, dir: &Path, encrypt: bool) -> bool {
        let _ = std::fs::create_dir_all(dir);
        let Ok(json) = serde_json::to_vec(self) else { return false };
        let (name, other, bytes) = if encrypt {
            let Some(b) = crypto::protect(&json) else { return false };
            ("history.dat", "history.json", b)
        } else {
            ("history.json", "history.dat", json)
        };
        let ok = write_synced(&dir.join(name), &bytes);
        if ok {
            let _ = std::fs::remove_file(dir.join(other));
        }
        ok
    }
}

/// Writes the history on a thread of its own: a large history (copies of megabytes, thousands of them) is turned
/// into JSON, sealed and written without the window waiting. The window only takes a copy of it. Saves are
/// written in the order they were asked; one asked while another is being written replaces any that still waits
/// (only the newest matters). `flush` waits until the last one is on disk (at quit).
/// Between two saves it also puts the pictures in the form the "encrypt" setting wants (`pictures`), a file at a time.
pub struct Saver {
    shared: Option<std::sync::Arc<(std::sync::Mutex<SaverState>, std::sync::Condvar)>>,
    /// Without a thread (Windows refused one): the saves are written at once.
    failed_here: std::cell::Cell<bool>,
    pictures_failed_here: std::cell::Cell<bool>,
}

#[derive(Default)]
struct SaverState {
    /// The next save: the history as it goes on disk, its folder, sealed or not.
    next: Option<(Store, PathBuf, bool)>,
    writing: bool,
    /// The last write failed (the next save writes again, changed or not).
    failed: bool,
    /// Pictures to put in another form: asked, being done, not all done.
    pictures: Option<Pictures>,
    changing: bool,
    pictures_failed: bool,
}

/// How long `flush` waits for the pictures: the next start goes on with those left.
const PICTURES_PATIENCE: std::time::Duration = std::time::Duration::from_secs(3);

type Shared = (std::sync::Mutex<SaverState>, std::sync::Condvar);

fn lock(s: &Shared) -> std::sync::MutexGuard<'_, SaverState> {
    s.0.lock().unwrap_or_else(|e| e.into_inner())
}

impl Saver {
    pub fn start() -> Saver {
        let shared = std::sync::Arc::new((std::sync::Mutex::new(SaverState::default()), std::sync::Condvar::new()));
        let s = shared.clone();
        let thread = std::thread::Builder::new().name("history saver".into()).spawn(move || {
            let mut pictures: Option<Pictures> = None;
            loop {
                let next = {
                    let mut st = lock(&s);
                    loop {
                        // (the history first, even in the middle of the pictures: what was just copied is not on the disk)
                        if let Some(job) = st.next.take() {
                            st.writing = true;
                            break Some(job);
                        }
                        if let Some(job) = st.pictures.take() {
                            st.changing = true;
                            pictures = Some(job);
                        }
                        if pictures.is_some() {
                            break None;
                        }
                        st = s.1.wait(st).unwrap_or_else(|e| e.into_inner());
                    }
                };
                let Some((disk, dir, encrypt)) = next else {
                    if let Some(all) = pictures.as_mut().and_then(Pictures::step) {
                        pictures = None;
                        let mut st = lock(&s);
                        st.changing = false;
                        st.pictures_failed = !all;
                        s.1.notify_all();
                    }
                    continue;
                };
                let ok = disk.write_to(&dir, encrypt);
                drop(disk);
                let mut st = lock(&s);
                st.writing = false;
                st.failed = !ok;
                s.1.notify_all();
            }
        });
        Saver { shared: thread.ok().map(|_| shared), failed_here: Default::default(), pictures_failed_here: Default::default() }
    }

    /// Asks for the history to be saved. False if it cannot be (held, or its sensitive items could not be sealed).
    pub fn save(&self, store: &Store, dir: &Path, encrypt: bool) -> bool {
        if store.hold {
            return false;
        }
        let Some(disk) = store.for_disk() else { return false };
        let Some(s) = &self.shared else {
            let ok = disk.write_to(dir, encrypt);
            self.failed_here.set(!ok);
            return ok;
        };
        lock(s).next = Some((disk, dir.to_path_buf(), encrypt));
        s.1.notify_all();
        true
    }

    /// Asks for the files of these pictures that do not have the form of the setting to be written again in it. The last
    /// one asked counts.
    pub fn pictures(&self, store: &Store, dir: &Path, encrypt: bool) {
        let ids = store.items.iter().filter(|i| i.kind == Kind::Image).map(|i| i.id).collect();
        let mut job = Pictures { dir: dir.to_path_buf(), ids, encrypt, left: None, all: true };
        let Some(s) = &self.shared else {
            let all = loop {
                if let Some(all) = job.step() {
                    break all;
                }
            };
            return self.pictures_failed_here.set(!all);
        };
        let mut st = lock(s);
        st.pictures = Some(job);
        st.pictures_failed = false;
        s.1.notify_all();
    }

    /// Some pictures still have the other form (a file held by another program, a full disk).
    pub fn pictures_failed(&self) -> bool {
        self.shared.as_ref().map_or(self.pictures_failed_here.get(), |s| lock(s).pictures_failed)
    }

    /// The last write failed.
    pub fn failed(&self) -> bool {
        self.shared.as_ref().map_or(self.failed_here.get(), |s| lock(s).failed)
    }

    /// A save is asked or being written, or pictures are: it is not known yet whether it works.
    pub fn busy(&self) -> bool {
        self.shared.as_ref().is_some_and(|s| {
            let st = lock(s);
            st.next.is_some() || st.writing || st.pictures.is_some() || st.changing
        })
    }

    /// Waits until every save asked is written, and a moment for the pictures. Returns whether the last save was.
    pub fn flush(&self) -> bool {
        let Some(s) = &self.shared else { return !self.failed_here.get() };
        let mut st = lock(s);
        while st.next.is_some() || st.writing {
            st = s.1.wait(st).unwrap_or_else(|e| e.into_inner());
        }
        let end = std::time::Instant::now() + PICTURES_PATIENCE;
        while st.pictures.is_some() || st.changing {
            let left = end.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                break;
            }
            st = s.1.wait_timeout(st, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        !st.failed
    }
}

/// A picture's files: the full one and its thumbnail, PNG (`.png`) or PNG sealed by DPAPI (`.dat`).
pub fn image_file(dir: &Path, id: u64, thumb: bool, encrypt: bool) -> PathBuf {
    let ext = if encrypt { "dat" } else { "png" };
    dir.join("images").join(if thumb { format!("{id}-t.{ext}") } else { format!("{id}.{ext}") })
}

/// A history set aside because it could not be read (`history.dat.bad`, `history.json.bad2`…) is in the folder.
fn set_aside(dir: &Path) -> bool {
    let Ok(list) = std::fs::read_dir(dir) else { return true };
    list.flatten().any(|e| {
        let name = e.file_name().to_string_lossy().to_lowercase();
        name.starts_with("history.") && name.contains(".bad")
    })
}

/// The number of a picture file of `images\` (`12.png`, `12-t.dat`…), None for any other file.
fn image_id(name: &str) -> Option<u64> {
    let (stem, ext) = name.split_once('.')?;
    if ext != "png" && ext != "dat" {
        return None;
    }
    let digits = stem.strip_suffix("-t").unwrap_or(stem);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Deletes the picture files of `images\` that no item of the history refers to, and those that were being written when
/// the program ended (`12.png.new`, `12.dat.tmp`: the file they were to replace is still there, if there was one).
fn clean_images(dir: &Path, st: &Store) {
    let Ok(list) = std::fs::read_dir(dir.join("images")) else { return };
    let ids: std::collections::HashSet<u64> = st.items.iter().map(|i| i.id).collect();
    for e in list.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let unfinished = name.strip_suffix(".new").or(name.strip_suffix(".tmp"));
        if image_id(unfinished.unwrap_or(&name)).is_some_and(|id| unfinished.is_some() || !ids.contains(&id)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// The highest number of a picture file in `images\` (`12.png`, `12-t.dat`…), 0 if none.
fn last_image_id(dir: &Path) -> u64 {
    let Ok(list) = std::fs::read_dir(dir.join("images")) else { return 0 };
    list.flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let stem = name.split('.').next()?;
            stem.strip_suffix("-t").unwrap_or(stem).parse::<u64>().ok()
        })
        // (a stray file with an absurd number would leave no number free)
        .filter(|n| *n < 1 << 48)
        .max()
        .unwrap_or(0)
}

pub fn write_image(dir: &Path, id: u64, thumb: bool, png: &[u8], encrypt: bool) -> bool {
    let _ = std::fs::create_dir_all(dir.join("images"));
    let data = if encrypt {
        match crypto::protect(png) {
            Some(d) => d,
            None => return false,
        }
    } else {
        png.to_vec()
    };
    let ok = write_synced(&image_file(dir, id, thumb, encrypt), &data);
    if ok {
        let _ = std::fs::remove_file(image_file(dir, id, thumb, !encrypt));
    }
    ok
}

/// A picture's PNG, whichever way it is kept.
pub fn read_image(dir: &Path, id: u64, thumb: bool) -> Option<Vec<u8>> {
    let read = || match std::fs::read(image_file(dir, id, thumb, true)) {
        Ok(b) => crypto::unprotect(&b),
        Err(_) => std::fs::read(image_file(dir, id, thumb, false)).ok(),
    };
    // (again: the saver may have put it in the other form between the two)
    read().or_else(read)
}

/// One at a time: a picture being deleted, or its new form taking the place of the other one.
static FILES: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn delete_image(dir: &Path, id: u64) {
    let _turn = FILES.lock().unwrap_or_else(|e| e.into_inner());
    for thumb in [false, true] {
        for enc in [false, true] {
            let _ = std::fs::remove_file(image_file(dir, id, thumb, enc));
        }
    }
}

/// The pictures to seal or unseal (the "encrypt" setting changed, or some were left the last time): the work of the saver.
struct Pictures {
    dir: PathBuf,
    ids: HashSet<u64>,
    encrypt: bool,
    /// The files that have the other form, once the folder was read.
    left: Option<Vec<(u64, bool)>>,
    /// None failed so far.
    all: bool,
}

/// Why a picture keeps its form for now.
#[derive(Debug, PartialEq)]
enum Kept {
    /// Another program holds one of its files.
    Held,
    /// Nothing can be written (a full disk).
    NotWritten,
}

impl Pictures {
    /// Does one file. Some once there is nothing left to do now: whether every file has the right form.
    fn step(&mut self) -> Option<bool> {
        let left = self.left.get_or_insert_with(|| in_form(&self.dir, &self.ids, !self.encrypt));
        let Some((id, thumb)) = left.pop() else { return Some(self.all) };
        match reseal_image(&self.dir, id, thumb, self.encrypt) {
            Ok(()) => None,
            Err(Kept::Held) => {
                self.all = false;
                None
            }
            Err(Kept::NotWritten) => Some(false),
        }
    }
}

/// The files of these pictures (number, thumbnail or not) that are sealed, or that are not.
fn in_form(dir: &Path, ids: &HashSet<u64>, sealed: bool) -> Vec<(u64, bool)> {
    let Ok(list) = std::fs::read_dir(dir.join("images")) else { return Vec::new() };
    let end = if sealed { ".dat" } else { ".png" };
    let names = list.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(end));
    names.filter_map(|n| Some((image_id(&n).filter(|id| ids.contains(id))?, n.contains("-t.")))).collect()
}

/// Puts one file of a picture in the other form. Done only when the first form is gone; a picture deleted meanwhile does
/// not come back.
fn reseal_image(dir: &Path, id: u64, thumb: bool, encrypt: bool) -> Result<(), Kept> {
    let (from, to) = (image_file(dir, id, thumb, !encrypt), image_file(dir, id, thumb, encrypt));
    let data = match std::fs::read(&from) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(Kept::Held),
        Ok(b) if encrypt => crypto::protect(&b).ok_or(Kept::NotWritten)?,
        Ok(b) => match crypto::unprotect(&b) {
            Some(b) => b,
            // (sealed for another account: nobody can open it here, it stays as it is)
            None => return Ok(()),
        },
    };
    // (not the `.tmp` of `write_image`, which the window can be writing: a deleted picture brought back)
    let new = beside(&to, ".new");
    if !write_flushed(&new, &data) {
        return Err(Kept::NotWritten);
    }
    let _turn = FILES.lock().unwrap_or_else(|e| e.into_inner());
    if !from.exists() || std::fs::rename(&new, &to).is_err() {
        let _ = std::fs::remove_file(&new);
        return if from.exists() { Err(Kept::Held) } else { Ok(()) };
    }
    match std::fs::remove_file(&from) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Kept::Held),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits(items: usize, days: u32, secret_secs: u64) -> Limits {
        Limits { items, days, room: 0, secret_secs }
    }

    fn store_with(texts: &[&str]) -> Store {
        let mut s = Store::default();
        for (n, t) in texts.iter().enumerate() {
            s.add(Item::text(t, Kind::Text), 1000 + n as u64);
        }
        s
    }

    /// The history, the settings and the pictures are all written through `write_synced`: the file is replaced
    /// whole, nothing is left beside it.
    #[test]
    fn files_are_replaced_whole() {
        let dir = std::env::temp_dir().join(format!("plume-clipboard-test-synced-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("history.json");
        std::fs::write(&f, b"old, longer content").unwrap();
        let ok = write_synced(&f, b"new");
        let got = std::fs::read(&f).unwrap();
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        let missing = write_synced(&dir.join("no-such-folder").join("x"), b"x");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(ok && got == b"new");
        assert_eq!(left.len(), 1, "{left:?}");
        assert!(!missing);
    }

    #[test]
    fn dedupe_moves_to_top() {
        let mut s = store_with(&["a", "b", "c"]);
        assert_eq!(s.items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(), ["c", "b", "a"]);
        let (id, fresh) = s.add(Item { app: "notepad.exe".into(), ..Item::text("a", Kind::Text) }, 2000);
        assert!(!fresh);
        assert_eq!(s.items.len(), 3);
        assert_eq!(s.items[0].id, id);
        assert_eq!(s.items[0].text, "a");
        assert_eq!(s.items[0].count, 2);
        assert_eq!(s.items[0].at, 2000);
        assert_eq!(s.items[0].app, "notepad.exe");
        // same text but a link is another item
        let (_, fresh) = s.add(Item::text("a", Kind::Link), 2001);
        assert!(fresh);
    }

    #[test]
    fn limits_keep_pins() {
        let mut s = store_with(&["1", "2", "3", "4", "5"]);
        let oldest = s.items.last().unwrap().id;
        s.set_pin(oldest, true);
        let removed = s.prune(&limits(2, 0, u64::MAX), 5000);
        assert_eq!(removed.len(), 2);
        assert_eq!(s.items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(), ["5", "4", "1"]);
        // days: all of them are old, only the pin stays
        let removed = s.prune(&limits(100, 1, u64::MAX), 1000 + 2 * 86_400);
        assert_eq!(removed.len(), 2);
        assert_eq!(s.items.len(), 1);
        assert!(s.items[0].pin.is_some());
        // clear keeps the pins too
        s.add(Item::text("x", Kind::Text), 1);
        assert_eq!(s.clear().len(), 1);
        assert_eq!(s.items.len(), 1);
    }

    /// The room on the disk: the oldest go first, the newest always stays, pins never count.
    #[test]
    fn a_limit_of_room() {
        let mut s = Store::default();
        for n in 0..5u64 {
            s.add(Item::image(10, 10, n + 1, 1 << 20), 1000 + n);
        }
        let pinned = s.items[4].id;
        s.set_pin(pinned, true);
        let used = s.used();
        assert_eq!((used.items, used.oldest), (4, Some(1001)));
        assert!((4 << 20..(4 << 20) + 100_000).contains(&used.room), "{}", used.room);
        let room = |mb: u64| Limits { items: 100, days: 0, room: mb << 20, secret_secs: 3600 };
        assert_eq!((s.over(&room(0), 2000), s.over(&room(5), 2000), s.over(&room(3), 2000)), (0, 0, 2));
        // what was said is what goes, and it is the oldest
        let gone = s.prune(&room(3), 2000);
        assert_eq!(gone.iter().map(|i| i.at).collect::<Vec<_>>(), [1002, 1001]);
        assert_eq!(s.items.iter().map(|i| i.at).collect::<Vec<_>>(), [1004, 1003, 1000]);
        // one copy larger than the limit is still kept while it is the newest
        s.add(Item::image(10, 10, 99, 50 << 20), 3000);
        s.prune(&room(3), 3000);
        assert_eq!(s.items.iter().map(|i| i.at).collect::<Vec<_>>(), [3000, 1000]);
        assert_eq!(Store::default().used(), Used::default());
    }

    /// Where a copy comes from is kept and found, and the site of a sensitive one is never written in clear.
    #[test]
    fn sites_are_kept_and_sealed() {
        let dir = std::env::temp_dir().join(format!("plume-clipboard-test-sites-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = Store::default();
        let from = |site: &str, it: Item| Item { app: "chrome.exe".into(), site: site.into(), ..it };
        s.add(from("github.com", Item::text("npm install", Kind::Text)), 1000);
        s.add(from("bank.example", Item { secret: Some(Secret::Password), ..Item::text("Gx7#kLm2pQ!v", Kind::Text) }), 1001);
        assert_eq!(s.search("github", Filter::All).len(), 1);
        assert_eq!(s.search("chrome npm github.com", Filter::All).len(), 1);
        assert!(Source::Site("github.com".into()).gave(&s.items[1]) && !Source::Site("github.com".into()).gave(&s.items[0]));
        assert!(s.save_to(&dir, false));
        let disk = std::fs::read_to_string(dir.join("history.json")).unwrap();
        assert!(disk.contains("github.com") && !disk.contains("bank.example") && !disk.contains("Gx7#"), "{disk}");
        let back = Store::load_from(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(back.items.iter().map(|i| (i.site.as_str(), i.sealed_site.as_str())).collect::<Vec<_>>(), [("bank.example", ""), ("github.com", "")]);
    }

    /// A history of an older version: it is read, its items have the site of the address that was kept with their
    /// formatting, and that address is gone from the next save.
    #[test]
    fn old_addresses_are_forgotten() {
        let dir = std::env::temp_dir().join(format!("plume-clipboard-test-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let head = |a: usize, b: usize| {
            format!(
                "Version:0.9\r\nStartHTML:{a:010}\r\nEndHTML:{b:010}\r\nStartFragment:{a:010}\r\nEndFragment:{b:010}\r\nSourceURL:https://www.shop.example/a?token=SECRETQUERY\r\n"
            )
        };
        let n = head(0, 0).len();
        let html = head(n, n + 8) + "<b>x</b>";
        let old = serde_json::json!({ "items": [{ "id": 1, "kind": "text", "text": "x", "html": html, "at": 5, "app": "chrome.exe" }], "next_id": 1 });
        std::fs::write(dir.join("history.json"), old.to_string()).unwrap();
        let s = Store::load_from(&dir);
        assert_eq!((s.items.len(), s.items[0].site.as_str()), (1, "shop.example"));
        let html = s.items[0].html.clone().expect("the formatting stays");
        assert!(html.ends_with("<b>x</b>") && !html.contains("SECRETQUERY"), "{html}");
        assert!(s.save_to(&dir, false));
        let disk = std::fs::read_to_string(dir.join("history.json")).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!disk.contains("SECRETQUERY"));
    }

    /// "Hide passwords" is switched on: what was copied hours ago is hidden, not deleted within the minute.
    #[test]
    fn hiding_an_old_copy_does_not_delete_it() {
        let hour = 3600;
        let mut s = store_with(&["Gx7#kLm2pQ!v", "plain words"]);
        let now = 1000 + 10 * hour;
        assert!(s.reclassify(now, |t| (!t.contains(' ')).then_some(Secret::Password)));
        assert!(s.prune(&limits(100, 30, hour), now + 60).is_empty(), "an older copy was deleted when it was hidden");
        assert_eq!(s.prune(&limits(100, 30, hour), now + hour + 1).len(), 1, "it goes once its short time is over");
        assert_eq!(s.items[0].text, "plain words");
    }

    /// Pinned two months ago and unpinned by one click: it is there as long as something just copied, not gone within the
    /// minute.
    #[test]
    fn an_old_item_unpinned_is_not_deleted() {
        let day = 86_400;
        let mut s = store_with(&["address", "Gx7#kLm2pQ!v", "newer"]);
        let ids: Vec<u64> = s.items.iter().rev().map(|i| i.id).collect();
        s.items[1].secret = Some(Secret::Password);
        s.set_pin(ids[0], true);
        s.set_pin(ids[1], true);
        let now = 1000 + 60 * day;
        s.items[0].at = now;
        // not pinned: nothing moves
        s.unpin(ids[2], now + 5);
        assert_eq!((s.items[0].id, s.items[0].at), (ids[2], now));
        s.unpin(ids[1], now);
        s.unpin(ids[0], now);
        assert!(s.prune(&limits(500, 30, 3600), now + 60).is_empty(), "gone in the next minute");
        assert_eq!(s.items.iter().map(|i| i.id).collect::<Vec<_>>(), [ids[0], ids[1], ids[2]]);
        // the sensitive one has its short time again, and the number of items does not count against it either
        assert_eq!(s.prune(&limits(500, 30, 3600), now + 3601).iter().map(|i| i.id).collect::<Vec<_>>(), [ids[1]]);
        assert_eq!(s.prune(&limits(1, 30, 3600), now + 3601).iter().map(|i| i.id).collect::<Vec<_>>(), [ids[2]]);
        assert_eq!(s.prune(&limits(1, 30, 3600), now + 31 * day).len(), 1, "then it goes as any other");
    }

    /// "Encrypt the history" switched on: every picture is sealed by the saver, and none is said to be while a clear file
    /// is still there.
    #[test]
    fn pictures_take_the_form_of_the_setting() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("plume-clipboard-test-reseal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = Store::default();
        let ids: Vec<u64> = (0..6).map(|n| s.add(Item::image(10, 10, n, 9), n).0).collect();
        for id in &ids {
            assert!(write_image(&dir, *id, false, format!("picture {id}").as_bytes(), false));
            assert!(write_image(&dir, *id, true, format!("thumb {id}").as_bytes(), false));
        }
        let files = |ext: &str| {
            let list = std::fs::read_dir(dir.join("images")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
            list.filter(|n| n.ends_with(ext)).count()
        };
        let whole = || ids.iter().all(|id| read_image(&dir, *id, false).unwrap() == format!("picture {id}").as_bytes());
        // another program holds one of them: that is told, the others are done
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(image_file(&dir, ids[2], false, false)).unwrap();
        let saver = Saver::start();
        let change = |on| {
            saver.pictures(&s, &dir, on);
            while saver.busy() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        change(true);
        assert!(saver.pictures_failed() && !saver.failed(), "a clear picture was left and nothing said so");
        assert_eq!((files(".png"), files(".dat")), (1, 11));
        drop(held);
        // the next try: all are sealed, with nothing left beside them
        change(true);
        assert!(!saver.pictures_failed() && whole());
        assert_eq!((files(".png"), files(".dat"), files("")), (0, 12, 12));
        // sealed already but the clear one still there (the PC stopped between the two): it goes
        std::fs::write(image_file(&dir, ids[1], true, false), format!("thumb {}", ids[1])).unwrap();
        change(true);
        assert_eq!((files(".png"), files(".dat")), (0, 12));
        // switched several times in a row: the last one counts
        saver.pictures(&s, &dir, false);
        saver.pictures(&s, &dir, true);
        assert!(saver.save(&s, &dir, false));
        change(false);
        assert_eq!((files(".png"), files(".dat")), (12, 0));
        assert!(whole());
        // deleted: not brought back; a picture of no item is left alone
        delete_image(&dir, ids[0]);
        assert_eq!(reseal_image(&dir, ids[0], false, true), Ok(()));
        assert!(write_image(&dir, 99, false, b"of a history set aside", false));
        change(true);
        assert!(read_image(&dir, ids[0], false).is_none());
        assert_eq!((files(".png"), files(".dat")), (1, 10));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_link_with_an_accent_opens() {
        for (t, want) in [
            ("http://évry.fr/a", Some("http://évry.fr/a")),
            ("https://é.fr", Some("https://é.fr")),
            ("www.été.fr", Some("https://www.été.fr")),
            ("mailto:zoé@a.fr", Some("mailto:zoé@a.fr")),
            ("file:///C:/é", None),
        ] {
            assert_eq!(Item::text(t, Kind::Link).address().as_deref(), want, "{t}");
        }
    }

    #[test]
    fn several_as_one() {
        let mut s = store_with(&["one", "two\r\n", "Gx7#kLm2pQ!v"]);
        let ids: Vec<u64> = s.items.iter().map(|i| i.id).collect(); // the password, two, one
        s.items[0].secret = Some(Secret::Password);
        let sig = s.save_snippet(None, "Signature", ";sig", "Best,\nMe");
        let (a, _) = s.add(Item::files(vec![r"C:\a.txt".into(), r"C:\b.txt".into()]), 1);
        let (b, _) = s.add(Item::files(vec![r"C:\c.txt".into()]), 1);
        let (pic, _) = s.add(Item::image(1, 1, 1, 1), 1);
        let it = Entry::Item;
        let text = |text: &str, secret| Some(Together::Text { text: text.into(), secret });
        assert_eq!(s.together(&[it(ids[1]), it(ids[2]), Entry::Snippet(sig)]), text("two\r\none\r\nBest,\r\nMe", false));
        assert_eq!(s.together(&[it(ids[2]), it(ids[0])]), text("one\r\nGx7#kLm2pQ!v", true));
        assert_eq!(s.together(&[it(b), it(a)]), Some(Together::Files(vec![r"C:\c.txt".into(), r"C:\a.txt".into(), r"C:\b.txt".into()])));
        assert_eq!(s.together(&[it(ids[2]), it(b)]), text("one\r\nC:\\c.txt", false));
        assert_eq!((s.together(&[it(pic), it(b)]), s.together(&[]), s.together(&[it(999)])), (None, None, None));
    }

    #[test]
    fn pins_reorder() {
        let mut s = store_with(&["a", "b", "c"]);
        let ids: Vec<u64> = s.items.iter().map(|i| i.id).collect(); // c, b, a
        for id in &ids {
            s.set_pin(*id, true);
        }
        assert_eq!(s.pins(), ids);
        s.move_pin(ids[2], -1);
        assert_eq!(s.pins(), vec![ids[0], ids[2], ids[1]]);
        s.move_pin(ids[0], -1); // already first
        assert_eq!(s.pins()[0], ids[0]);
        s.set_pin(ids[2], false);
        assert_eq!(s.pins(), vec![ids[0], ids[1]]);
        assert_eq!(s.search("", Filter::Pinned), vec![ids[0], ids[1]]);
    }

    #[test]
    fn search_words_and_filters() {
        let mut s = Store::default();
        s.add(Item { app: "code.exe".into(), ..Item::text("fn main() { println!(\"Hello\") }", Kind::Text) }, 1);
        s.add(Item::text("https://plume.example/docs", Kind::Link), 2);
        s.add(Item::files(vec![r"C:\Users\me\Report 2026.pdf".into()]), 3);
        s.add(Item::image(1920, 1080, 42, 1000), 4);
        assert_eq!(s.search("", Filter::All).len(), 4);
        assert_eq!(s.search("HELLO main", Filter::All).len(), 1);
        assert_eq!(s.search("hello docs", Filter::All).len(), 0);
        assert_eq!(s.search("code.exe", Filter::Text).len(), 1);
        assert_eq!(s.search("plume", Filter::Links).len(), 1);
        assert_eq!(s.search("plume", Filter::Text).len(), 0);
        assert_eq!(s.search("report", Filter::Files).len(), 1);
        assert_eq!(s.search("1920", Filter::Images).len(), 1);
        assert_eq!(s.count(Filter::Images), 1);
        assert_eq!(s.get(s.search("report", Filter::All)[0]).unwrap().preview(50), "Report 2026.pdf");
    }

    #[test]
    fn snippets_in_the_panel() {
        let mut s = store_with(&["old copy", "signature draft"]);
        let sig = s.save_snippet(None, "Signature", " ;sig ", "Best,\nSam");
        let addr = s.save_snippet(None, "Address", ";addr", "1 Main St");
        assert_eq!(s.snippet(sig).unwrap().trigger, ";sig");
        // empty search: no snippets, the history
        assert!(s.panel("").iter().all(|e| matches!(e, Entry::Item(_))));
        // the trigger typed in full: only the snippet
        assert_eq!(s.panel(";sig"), vec![Entry::Snippet(sig)]);
        // the start of a trigger: both, the history is searched too
        let p = s.panel(";");
        assert!(p.contains(&Entry::Snippet(sig)) && p.contains(&Entry::Snippet(addr)));
        // a word: the snippet by name, then the history
        let p = s.panel("signature");
        assert_eq!(p[0], Entry::Snippet(sig));
        assert_eq!(p.len(), 2);
        // edit and remove
        s.save_snippet(Some(sig), "Sig", ";s", "x");
        assert_eq!(s.snippet(sig).unwrap().name, "Sig");
        let (pos, gone) = s.remove_snippet(addr).unwrap();
        assert!(s.snippet(addr).is_none() && s.remove_snippet(addr).is_none());
        s.restore_snippet(pos, gone);
        assert_eq!(s.snippets.iter().position(|s| s.id == addr), Some(pos), "back in its place");
        s.remove_snippet(addr);
        assert!(s.snippet(addr).is_none());
    }

    #[test]
    fn panel_pins_first() {
        let mut s = store_with(&["a", "b", "c"]);
        let a = s.items[2].id;
        s.set_pin(a, true);
        let p = s.panel("");
        assert_eq!(p[0], Entry::Item(a));
        assert_eq!(p.len(), 3);
        s.touch(a, 9999);
        assert_eq!(s.items[0].id, a);
    }

    /// X1/B1: a history Windows cannot open any more (password reset, profile moved to another PC) or a damaged
    /// one is never written over: it is kept aside and the app starts a new, empty history beside it.
    #[test]
    fn unreadable_history_is_kept() {
        let dir = std::env::temp_dir().join(format!("plume-clipboard-test-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sealed_elsewhere = b"\x01\x00\x00\x00 sealed on another PC, pins and snippets inside".to_vec();
        std::fs::write(dir.join("history.dat"), &sealed_elsewhere).unwrap();
        let s = Store::load_from(&dir);
        assert!(s.items.is_empty());
        // the next capture saves: the old file must still be there, whole
        let mut s = s;
        s.add(Item::text("new copy", Kind::Text), 1);
        assert!(s.save_to(&dir, true));
        let kept: Vec<Vec<u8>> = std::fs::read_dir(&dir).unwrap().flatten().filter_map(|e| std::fs::read(e.path()).ok()).collect();
        assert!(kept.contains(&sealed_elsewhere), "the unreadable history was written over");
        assert_eq!(Store::load_from(&dir).items.len(), 1);
        // a damaged plain history: same
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("history.json"), b"{\"items\": [{\"id\": 1, \"te").unwrap();
        let mut s = Store::load_from(&dir);
        s.add(Item::text("other", Kind::Text), 2);
        assert!(s.save_to(&dir, false));
        assert_eq!(std::fs::read(dir.join("history.json.bad")).unwrap(), b"{\"items\": [{\"id\": 1, \"te");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A history set aside (damaged) or held (could not even be moved) keeps its pictures: the new history's
    /// pictures never take the numbers of the files already in `images\` (they would be written over, or deleted
    /// when the new history drops its oldest items).
    #[test]
    fn kept_history_keeps_its_pictures() {
        let dir = std::env::temp_dir().join(format!("plume-clipboard-test-pics-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // the old history's pictures #1 and #2, and the history itself damaged
        for id in [1u64, 2] {
            assert!(write_image(&dir, id, false, format!("old picture {id}").as_bytes(), false));
            assert!(write_image(&dir, id, true, format!("old thumb {id}").as_bytes(), false));
        }
        std::fs::write(dir.join("history.json"), b"{\"items\": [{\"id\": 2, \"kind\": \"ima").unwrap();
        let mut s = Store::load_from(&dir);
        assert!(s.items.is_empty());
        for n in 0..3u64 {
            let (id, fresh) = s.add(Item::image(10, 10, 100 + n, 9), 10 + n);
            assert!(fresh);
            assert!(id > 2, "the new picture took the number {id} of a picture already on disk");
            assert!(write_image(&dir, id, false, b"new", false));
        }
        // the new history drops everything: only its own pictures go
        for it in s.prune(&limits(0, 0, u64::MAX), 100) {
            delete_image(&dir, it.id);
        }
        for id in [1u64, 2] {
            assert_eq!(read_image(&dir, id, false).unwrap(), format!("old picture {id}").as_bytes());
            assert_eq!(read_image(&dir, id, true).unwrap(), format!("old thumb {id}").as_bytes());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_plain_and_sealed() {
        let dir = std::env::temp_dir().join(format!("plume-clipboard-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = store_with(&["secret-ish"]);
        s.save_snippet(None, "n", ";t", "body");
        assert!(s.save_to(&dir, true));
        assert!(dir.join("history.dat").exists() && !dir.join("history.json").exists());
        let raw = std::fs::read(dir.join("history.dat")).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("secret-ish"));
        let back = Store::load_from(&dir);
        assert_eq!(back.items.len(), 1);
        assert_eq!(back.snippets[0].trigger, ";t");
        assert!(s.save_to(&dir, false));
        assert!(dir.join("history.json").exists() && !dir.join("history.dat").exists());
        assert_eq!(Store::load_from(&dir).items[0].text, "secret-ish");
        // pictures
        assert!(write_image(&dir, 7, false, b"png bytes", true));
        assert_eq!(read_image(&dir, 7, false).unwrap(), b"png bytes");
        assert!(write_image(&dir, 7, false, b"png bytes", false));
        assert!(!image_file(&dir, 7, false, true).exists());
        delete_image(&dir, 7);
        assert!(read_image(&dir, 7, false).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn secret_item(text: &str, kind: Secret) -> Item {
        Item { secret: Some(kind), ..Item::text(text, Kind::Text) }
    }

    #[test]
    fn secrets_are_masked_and_not_searched() {
        let mut s = Store::default();
        s.add(Item { app: "keepass.exe".into(), ..secret_item("x7$Kp!2qLm", Secret::Password) }, 1);
        s.add(secret_item("192.168.1.20", Secret::Ip), 2);
        s.add(Item::text("my router is at home", Kind::Text), 3);
        let pw = s.items.iter().find(|i| i.secret == Some(Secret::Password)).unwrap();
        assert_eq!(pw.preview(60), MASK);
        assert_eq!(pw.preview_real(60), "x7$Kp!2qLm");
        // the content is never found, the kind is
        assert!(s.search("x7$", Filter::All).is_empty());
        assert!(s.search("192.168", Filter::All).is_empty());
        assert_eq!(s.search("password", Filter::All).len(), 1);
        assert_eq!(s.search("ip address", Filter::All).len(), 1);
        assert_eq!(s.panel("router").len(), 1);
        assert!(s.panel("Kp!2").is_empty());
    }

    #[test]
    fn secrets_expire_sooner() {
        let mut s = Store::default();
        s.add(secret_item("x7$Kp!2qLm", Secret::Password), 1000);
        s.add(Item::text("plain", Kind::Text), 1000);
        s.add(secret_item("10.0.0.1", Secret::Ip), 1000);
        let ip = s.items[0].id;
        s.set_pin(ip, true);
        // an hour later, with a one-hour limit: the password goes, the text and the pinned IP stay
        let removed = s.prune(&limits(500, 30, 3600), 1000 + 3601);
        assert_eq!(removed.len(), 1);
        assert_eq!(removed[0].secret, Some(Secret::Password));
        assert_eq!(s.items.len(), 2);
        // "clear sensitive": the pinned one too
        assert_eq!(s.clear_secrets().len(), 1);
        assert_eq!(s.items.len(), 1);
        assert!(s.items[0].secret.is_none());
    }

    #[test]
    fn secrets_sealed_on_disk_even_without_encryption() {
        let dir = std::env::temp_dir().join(format!("plume-clipboard-secret-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = Store::default();
        s.add(Item { html: Some("<b>x</b>".into()), ..secret_item("Tr0ub4dor&3", Secret::Password) }, 5);
        s.add(Item::text("visible text", Kind::Text), 6);
        assert!(s.save_to(&dir, false));
        let raw = std::fs::read_to_string(dir.join("history.json")).unwrap();
        assert!(!raw.contains("Tr0ub4dor"), "the password is not in the plain file");
        assert!(!raw.contains("<b>x</b>"), "nor its formatting");
        assert!(raw.contains("visible text"));
        let back = Store::load_from(&dir);
        let pw = back.items.iter().find(|i| i.secret.is_some()).unwrap();
        assert_eq!(pw.text, "Tr0ub4dor&3");
        assert_eq!(pw.hash, hash(Kind::Text, b"Tr0ub4dor&3"));
        assert!(pw.sealed.is_empty());
        // and the same with the whole history encrypted
        assert!(s.save_to(&dir, true));
        assert_eq!(Store::load_from(&dir).items.iter().filter(|i| i.secret.is_some()).count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reclassify_follows_the_settings() {
        let mut s = Store::default();
        s.add(Item::text("192.168.1.20", Kind::Text), 1);
        assert!(s.reclassify(5000, |t| crate::detect::detect(t, crate::detect::Wanted::ALL)));
        assert_eq!(s.items[0].secret, Some(Secret::Ip));
        assert!(s.reclassify(5000, |_| None));
        assert_eq!(s.items[0].secret, None);
        assert!(!s.reclassify(5000, |_| None));
    }

    /// A very large copy (texts are kept up to 4 MB, file lists up to 16 MB) is shown in the panel by its first
    /// words: each paint must not go through all of it.
    #[test]
    fn large_items_preview_reads_only_their_start() {
        let big = Item::text(&"word ".repeat(800_000), Kind::Text);
        let files = Item::files((0..200_000).map(|n| format!(r"C:\Users\me\Pictures\photo {n}.jpg")).collect());
        let start = std::time::Instant::now();
        for _ in 0..40 {
            assert_eq!(big.preview(20), "word word word word …");
            assert_eq!(files.preview(30), "photo 0.jpg, photo 1.jpg, phot…");
        }
        let took = start.elapsed();
        assert!(took < std::time::Duration::from_millis(400), "40 previews of two large items took {took:?}");
        // short ones as before
        assert_eq!(Item::text("  a \n b\tc  ", Kind::Text).preview(10), "a b c");
        assert_eq!(Item::text("abcdef", Kind::Text).preview(6), "abcdef");
        assert_eq!(Item::text("abcdefg", Kind::Text).preview(6), "abcdef…");
        assert_eq!(Item::files(vec![r"C:\a\x.txt".into(), "y".into()]).preview(50), "x.txt, y");
    }

    /// The search runs at each key typed, through the whole history: it must not make a lowercase copy of every
    /// large item (texts are kept up to 4 MB), and it stops reading an item once its words are found.
    #[test]
    fn search_of_large_items_reads_only_what_it_needs() {
        let mut s = Store::default();
        for n in 0..30u64 {
            s.add(Item::text(&format!("Plume note {n} {}", "Word ".repeat(400_000)), Kind::Text), n);
        }
        // ten keys typed; the best of a few tries: a PC busy with something else is not what is measured
        let try_it = || {
            let start = std::time::Instant::now();
            for _ in 0..5 {
                assert_eq!(s.search("plume", Filter::All).len(), 30);
                assert_eq!(s.panel("PLUME Note").len(), 30);
            }
            start.elapsed()
        };
        let took = (0..5).map(|_| try_it()).min().unwrap();
        assert!(took < std::time::Duration::from_millis(100), "ten searches through 30 copies of 2 MB took {took:?}");
    }

    /// The same search, on what it finds: any case, accents, a word cut between two slices of a large text, the
    /// app it was copied from, and nothing found inside what a sensitive item hides.
    #[test]
    fn search_finds_words_in_any_case() {
        let mut s = Store::default();
        let far = format!("{}École NEEDLE", "a".repeat(64 * 1024 - 3));
        s.add(Item { app: "WinWord.exe".into(), ..Item::text(&far, Kind::Text) }, 1);
        s.add(Item::text("ΟΔΟΣ Σοφία straße", Kind::Text), 2);
        s.add(Item::text("plain words", Kind::Text), 3);
        assert_eq!(s.search("needle", Filter::All).len(), 1);
        assert_eq!(s.search("école needle", Filter::All).len(), 1);
        assert_eq!(s.search("winword", Filter::All).len(), 1);
        assert_eq!(s.search("ecole", Filter::All).len(), 0);
        assert_eq!(s.search("needles", Filter::All).len(), 0);
        assert_eq!(s.search("οδος σοφία STRASSE", Filter::All).len(), 0);
        assert_eq!(s.search("οδος σοφία STRAßE", Filter::All).len(), 1);
        assert_eq!(s.search("words plain", Filter::All).len(), 1);
        // around the cuts between slices (4 KB, then 8, 16, 32 and 64 KB)
        for cut in [4096usize, 12_288, 61_440, 126_976].into_iter().flat_map(|c| [c - 4, c - 2, c, c + 1]) {
            let t = format!("{}MiddleWord tail", "b".repeat(cut));
            assert!(Item::text(&t, Kind::Text).matches(&words("middleword")), "a word at {cut} was not found");
            let t = format!("{}é MiddleWord tail", "b c ".repeat(cut / 4));
            assert!(Item::text(&t, Kind::Text).matches(&words("MIDDLEWORD TAIL é")), "a word near {cut} was not found");
        }
    }

    /// Pictures that no history refers to (left by a crash between a copy and the save that follows it) are
    /// deleted when the history is read; never while a history set aside or held may still own some.
    #[test]
    fn pictures_no_history_refers_to_are_cleaned() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("plume-clipboard-test-orphans-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("images")).unwrap();
        let mut s = Store::default();
        let (kept, _) = s.add(Item::image(10, 10, 7, 3), 1);
        assert!(write_image(&dir, kept, false, b"kept", true));
        assert!(write_image(&dir, kept, true, b"kept thumb", true));
        assert!(s.save_to(&dir, false));
        let orphans = |dir: &Path| {
            assert!(write_image(dir, 50, false, b"orphan", false));
            assert!(write_image(dir, 50, true, b"orphan thumb", false));
            assert!(write_image(dir, 51, false, b"orphan sealed", true));
        };
        orphans(&dir);
        std::fs::write(dir.join("images").join("notes.txt"), b"not a picture").unwrap();
        let unfinished = [format!("{kept}.png.new"), format!("{kept}-t.dat.tmp"), "50.png.new".into()];
        for name in &unfinished {
            std::fs::write(dir.join("images").join(name), b"half of a pict").unwrap();
        }
        let back = Store::load_from(&dir);
        assert_eq!(back.items.len(), 1);
        assert_eq!(read_image(&dir, kept, false).unwrap(), b"kept");
        assert_eq!(read_image(&dir, kept, true).unwrap(), b"kept thumb");
        assert!(read_image(&dir, 50, false).is_none() && read_image(&dir, 50, true).is_none(), "picture #50 belongs to no item");
        assert!(read_image(&dir, 51, false).is_none(), "picture #51 belongs to no item");
        assert!(dir.join("images").join("notes.txt").exists(), "a file that is not a picture of Plume is left alone");
        assert!(unfinished.iter().all(|n| !dir.join("images").join(n).exists()), "what was being written when the PC stopped");
        // a history set aside: its pictures stay as long as it is there
        orphans(&dir);
        std::fs::write(dir.join("history.dat.bad"), b"sealed elsewhere").unwrap();
        Store::load_from(&dir);
        assert!(read_image(&dir, 50, false).is_some() && read_image(&dir, 51, false).is_some());
        std::fs::remove_file(dir.join("history.dat.bad")).unwrap();
        // a history held (it could be neither read nor moved): nothing is deleted
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(dir.join("history.json")).unwrap();
        assert!(Store::load_from(&dir).hold);
        drop(lock);
        assert!(read_image(&dir, 50, false).is_some() && read_image(&dir, 51, false).is_some());
        // no history at all (never saved, or deleted by hand): nothing is deleted either
        std::fs::remove_file(dir.join("history.json")).unwrap();
        Store::load_from(&dir);
        assert!(read_image(&dir, kept, false).is_some() && read_image(&dir, 50, false).is_some());
        let _ = std::fs::remove_dir_all(&dir);
        // only Plume's own picture names count
        assert_eq!(image_id("12.png"), Some(12));
        assert_eq!(image_id("12-t.dat"), Some(12));
        for other in ["12.png.tmp", "12.jpg", "-t.png", "a12.png", "12-t-t.png", "+12.png", "desktop.ini"] {
            assert_eq!(image_id(other), None, "{other}");
        }
    }

    /// The history is written on the saver's thread: the caller (the window) only takes a copy of it. Saves land in
    /// the order they were asked, the newest one last, and `flush` waits for it.
    #[test]
    fn saver_writes_on_its_own_thread_in_order() {
        let dir = std::env::temp_dir().join(format!("plume-clipboard-test-saver-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = Store::default();
        for n in 0..20u64 {
            s.add(Item::text(&format!("copy {n} {}", "sample words ".repeat(160_000)), Kind::Text), n);
        }
        let saver = Saver::start();
        let t = std::time::Instant::now();
        assert!(saver.save(&s, &dir, true));
        let handed = t.elapsed();
        // more changes while it writes: only the newest matters, and it comes last
        for n in 0..5u64 {
            s.add(Item::text(&format!("small {n}"), Kind::Text), 100 + n);
            assert!(saver.save(&s, &dir, n % 2 == 0));
        }
        assert!(saver.flush());
        assert!(!saver.failed());
        let back = Store::load_from(&dir);
        assert_eq!(back.items.len(), 25);
        assert_eq!(back.items[0].text, "small 4");
        assert!(dir.join("history.dat").exists() && !dir.join("history.json").exists(), "the last save asked was sealed");
        // what the window waited for, against the whole save done on the window's thread as before
        let t = std::time::Instant::now();
        assert!(s.save_to(&dir, true));
        let whole = t.elapsed();
        assert!(handed * 3 < whole, "handing the save over took {handed:?}, the whole save {whole:?}");
        // a write that fails is told, and a held history is not written at all
        let file = dir.join("not a folder");
        std::fs::write(&file, b"x").unwrap();
        assert!(saver.save(&s, &file, false));
        assert!(!saver.flush());
        assert!(saver.failed());
        assert!(saver.save(&s, &dir, false));
        assert!(saver.flush() && !saver.failed());
        s.hold = true;
        assert!(!saver.save(&s, &dir, true));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stable_hash() {
        assert_eq!(hash(Kind::Text, b"abc"), hash(Kind::Text, b"abc"));
        assert_ne!(hash(Kind::Text, b"abc"), hash(Kind::Link, b"abc"));
        assert_eq!(hash(Kind::Text, b""), 0xcbf2_9ce4_8422_2325);
    }
}
