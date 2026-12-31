//! The panel: a small window over everything, opened by the shortcut near the text cursor (or the mouse). Typing
//! searches, the arrows choose (left and right: the kind), Enter pastes into the window that was in front, Shift+Enter
//! pastes the text without its formatting, Del removes, 1 to 9 paste at once (with Ctrl while searching), Esc closes.
//! Ctrl+Space (or Ctrl+click) marks several lines, which Enter pastes together. Ctrl+T reads the text of a picture.
//! Ctrl+E pastes a text changed (upper case, on one line, a link without its trackers): a small menu asks which.
//! A snippet's trigger (";sig") finds it. On the right, the chosen item whole: the picture, the text, the files.

use super::{Reveal, draw, draw::ic, paint};
use crate::{
    i18n::{fill, tr},
    input,
    model::Model,
    store::{self, Entry, Filter, Kind, MASK},
    transform::{self, Change},
};
use plume_ui::{
    Align, Area, Btn, Button, Canvas, Cursor, Cx, Event, Font, Handler, Hits, Mods, PaintCx, Pt, Rect, Role, St, Theme, Window, icons,
    parts::{self, MenuItem},
    rect,
};
use std::{any::Any, cell::RefCell, collections::HashSet, rc::Rc};
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
    UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
    UI::WindowsAndMessaging::{
        GUITHREADINFO, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetWindowRect, GetWindowThreadProcessId, HWND_TOPMOST, SW_HIDE, SWP_NOACTIVATE,
        SWP_SHOWWINDOW, SetForegroundWindow, SetWindowPos, ShowWindow,
    },
};

pub const PANEL_W: f32 = 680.0;
pub const PANEL_H: f32 = 470.0;
/// The list's width; the chosen item is on the right of it.
const LIST_W: f32 = 372.0;
const BLINK: usize = 10;
const PASTE: usize = 11;
const REVEAL: usize = 12;
const ROW_H: f32 = 48.0;
const LIST_Y: f32 = 106.0;
const FOOT_H: f32 = 40.0;
/// The kinds, in the order of the choices at the top.
const KINDS: [Filter; 6] = [Filter::All, Filter::Text, Filter::Links, Filter::Images, Filter::Files, Filter::Pinned];

#[derive(Clone, Debug, PartialEq)]
pub enum PHit {
    Row(usize),
    Pin(usize),
    /// The eye of a sensitive line.
    Reveal(usize),
    Search,
    /// One of `KINDS`.
    Kind(usize),
    Undo,
    Scrollbar,
    /// One line of the menu of Ctrl+E.
    Change(usize),
}

/// The menu of Ctrl+E: the item, what can be done to its text, the line chosen.
pub struct Changes {
    pub id: u64,
    pub list: Vec<Change>,
    pub sel: usize,
}

pub struct Panel {
    pub win: Window,
    pub model: Rc<RefCell<Model>>,
    pub query: String,
    pub sel: usize,
    pub scroll: f32,
    pub list: Vec<Entry>,
    list_from: (u64, String, usize),
    /// The kind shown (its place in `KINDS`).
    pub kind: usize,
    pub hits: Hits<PHit>,
    pub hover: Option<PHit>,
    pressed: Option<PHit>,
    /// The window that was in front when the panel opened: the paste goes there.
    pub target: isize,
    pub open: bool,
    caret_on: bool,
    pending: Option<String>,
    pub reveal: Reveal,
    /// A short message in the footer instead of the keys (until the next key).
    pub notice: Option<&'static str>,
    /// The lines to be pasted together, in the order they were marked.
    pub marks: Vec<Entry>,
    pub changes: Option<Changes>,
    /// The key just pressed did its work, and Windows also says the sign it writes (Ctrl+Space, a digit in the menu of
    /// Ctrl+E): it is not typed.
    skip_char: bool,
    /// How many times the panel was opened: what was asked before does not come back into another one.
    turn: u32,
    /// What the last pick did (for the test socket).
    pub last: Option<String>,
    drawn: HashSet<u64>,
    drawn_from: u64,
    on_screen: Vec<u64>,
    /// The scroll bar is dragged: where in its thumb.
    drag: Option<f32>,
    /// Where the mouse was when the panel opened, until it moves.
    rest: Option<(i32, i32)>,
    /// Tests: the panel shows without taking the keyboard from the user's window.
    noactivate: bool,
}

/// The window in front, and where its text cursor is (screen pixels), or else the mouse.
pub fn anchor() -> (isize, (i32, i32)) {
    unsafe {
        let fg = GetForegroundWindow();
        let tid = GetWindowThreadProcessId(fg, None);
        let mut gi = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if tid != 0 && GetGUIThreadInfo(tid, &mut gi).is_ok() && !gi.hwndCaret.0.is_null() {
            let mut p = POINT { x: gi.rcCaret.left, y: gi.rcCaret.bottom };
            if ClientToScreen(gi.hwndCaret, &mut p).as_bool() && (p.x != 0 || p.y != 0) {
                return (fg.0 as isize, (p.x, p.y));
            }
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        (fg.0 as isize, (p.x, p.y))
    }
}

fn cursor() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.is_ok().then_some((p.x, p.y))
}

/// Where the panel goes: below the point, inside the screen's work area (above the point if there is no room).
pub fn place(at: (i32, i32), size: (i32, i32), work: RECT) -> (i32, i32) {
    let (pw, ph) = size;
    let x = at.0.min(work.right - pw - 8).max(work.left + 8);
    let mut y = at.1 + 6;
    if y + ph > work.bottom - 8 {
        y = (at.1 - ph - 28).max(work.top + 8);
    }
    (x, y)
}

impl Panel {
    pub fn new(win: Window, model: Rc<RefCell<Model>>) -> Panel {
        Panel {
            win,
            model,
            query: String::new(),
            sel: 0,
            scroll: 0.0,
            list: Vec::new(),
            list_from: (0, "\u{1}".into(), 0),
            kind: 0,
            hits: Hits::default(),
            hover: None,
            pressed: None,
            target: 0,
            open: false,
            caret_on: true,
            pending: None,
            reveal: Reveal::default(),
            notice: None,
            marks: Vec::new(),
            changes: None,
            skip_char: false,
            turn: 0,
            last: None,
            drawn: HashSet::new(),
            drawn_from: 0,
            on_screen: Vec::new(),
            drag: None,
            rest: None,
            noactivate: std::env::var_os("PLUME_CLIPBOARD_NOACTIVATE").is_some(),
        }
    }

    /// The lines, made again when the history, the search or the kind changed. When only the history did (a copy arrived,
    /// a line was pinned), the chosen line stays the same item, wherever it is now.
    pub fn refresh(&mut self) {
        let m = self.model.borrow();
        let key = (m.version, self.query.clone(), self.kind);
        let mut moved = false;
        if key != self.list_from {
            let same = (&key.1, key.2) == (&self.list_from.1, self.list_from.2);
            let chosen = self.list.get(self.sel).copied().filter(|_| same);
            self.list = m.store.panel(&self.query);
            let kind = KINDS[self.kind];
            if kind != Filter::All {
                // (a snippet is a text)
                self.list.retain(|e| match e {
                    Entry::Snippet(_) => kind == Filter::Text,
                    Entry::Item(id) => m.store.get(*id).is_some_and(|i| i.fits(kind)),
                });
            }
            self.marks.retain(|e| match e {
                Entry::Snippet(id) => m.store.snippet(*id).is_some(),
                Entry::Item(id) => m.store.get(*id).is_some(),
            });
            self.list_from = key;
            // (gone: the line that took its place is chosen)
            if let Some(i) = chosen.and_then(|e| self.list.iter().position(|l| *l == e)) {
                moved = i != self.sel && self.sel_in_sight();
                self.sel = i;
            }
        }
        drop(m);
        self.sel = self.sel.min(self.list.len().saturating_sub(1));
        if moved {
            self.show_sel();
        }
    }

    pub fn open(&mut self, target: isize, at: Option<(i32, i32)>, cx: &mut Cx) {
        // the shortcut again while it is open: it closes, and the window it was opened over has the keyboard again
        if self.open && target == self.win.hwnd.0 as isize {
            self.hide(cx);
            if self.target != 0 && !self.noactivate {
                let _ = unsafe { SetForegroundWindow(HWND(self.target as _)) };
            }
            return;
        }
        // opened from Plume Clipboard's own window or icon: a pick only goes back on the clipboard
        let main = self.model.borrow().main_hwnd().0 as isize;
        let own = target == main || target == self.win.hwnd.0 as isize;
        self.target = if own { 0 } else { target };
        self.query.clear();
        self.kind = 0;
        self.notice = None;
        self.marks.clear();
        self.changes = None;
        self.skip_char = false;
        self.turn = self.turn.wrapping_add(1);
        self.open = true;
        self.caret_on = true;
        self.refresh();
        // (the first line, not the one that was chosen the last time)
        self.sel = 0;
        self.scroll = 0.0;
        let at = at.unwrap_or_else(|| anchor().1);
        unsafe {
            let mon = MonitorFromPoint(POINT { x: at.0, y: at.1 }, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let work = if GetMonitorInfoW(mon, &mut mi).as_bool() { mi.rcWork } else { RECT { left: 0, top: 0, right: 1920, bottom: 1080 } };
            // (its size there: this screen can have another scale than the one it was last on)
            let (mut dpi, mut dpi_y) = (0, 0);
            let s = match GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y) {
                Ok(()) => dpi as f32 / 96.0 * plume_ui::window::zoom(),
                Err(_) => self.win.scale(),
            };
            let size = ((PANEL_W * s) as i32, (PANEL_H * s) as i32);
            let (x, y) = place(at, size, work);
            let flags = if self.noactivate { SWP_SHOWWINDOW | SWP_NOACTIVATE } else { SWP_SHOWWINDOW };
            let _ = SetWindowPos(self.win.hwnd, Some(HWND_TOPMOST), x, y, size.0, size.1, flags);
            // (when the scale changes on the way, Windows gives it another size: said again)
            let mut now = RECT::default();
            if GetWindowRect(self.win.hwnd, &mut now).is_ok() && (now.left, now.top, now.right - now.left, now.bottom - now.top) != (x, y, size.0, size.1) {
                let _ = SetWindowPos(self.win.hwnd, Some(HWND_TOPMOST), x, y, size.0, size.1, flags);
            }
            if !self.noactivate {
                let _ = SetForegroundWindow(self.win.hwnd);
            }
        }
        self.rest = cursor();
        self.model.borrow_mut().note("panel opened");
        cx.timer(BLINK, Some(530));
        cx.repaint();
    }

    pub fn hide(&mut self, cx: &mut Cx) {
        if !self.open {
            return;
        }
        self.open = false;
        self.changes = None;
        self.reveal = Reveal::default();
        self.notice = None;
        unsafe {
            let _ = ShowWindow(self.win.hwnd, SW_HIDE);
        }
        cx.timer(BLINK, None);
    }

    /// Pastes the line `i` (`plain`: the text without its formatting), as the lines were last drawn: what the person sees.
    pub fn pick(&mut self, i: usize, plain: bool, cx: &mut Cx) {
        let Some(e) = self.list.get(i).copied() else { return };
        let mut m = self.model.borrow_mut();
        let (ok, what) = match e {
            Entry::Item(id) => (m.put(id, plain), format!("item #{id}{}", if plain { " plain" } else { "" })),
            Entry::Snippet(id) => (m.put_snippet(id), format!("snippet #{id}")),
        };
        drop(m);
        self.paste(ok, what, cx);
    }

    /// Pastes the marked lines, one under the other.
    fn pick_marks(&mut self, cx: &mut Cx) {
        let marks = self.marks.clone();
        let ok = self.model.borrow_mut().put_together(&marks);
        self.paste(ok, format!("{} together", marks.len()), cx);
    }

    /// Marks the line `i` to be pasted with others, or no longer.
    fn mark(&mut self, i: usize) {
        let Some(e) = self.list.get(i).copied() else { return };
        if let Some(at) = self.marks.iter().position(|m| *m == e) {
            self.marks.remove(at);
        } else if matches!(e, Entry::Item(id) if self.model.borrow().store.get(id).is_some_and(|i| i.kind == Kind::Image)) {
            self.notice = Some(tr("Pictures are pasted one at a time"));
        } else {
            self.marks.push(e);
        }
    }

    /// Opens the menu of what can be done to the chosen text before it is pasted.
    fn ask_change(&mut self) {
        let Some(Entry::Item(id)) = self.list.get(self.sel).copied() else { return };
        let list = match self.model.borrow().store.get(id) {
            // (a password or a key is pasted as it is, or not at all)
            Some(it) if matches!(it.kind, Kind::Text | Kind::Link) && it.secret.is_none() => transform::changes(&it.text, plume_ui::lang::current()),
            _ => Vec::new(),
        };
        if list.is_empty() {
            self.notice = Some(tr("Nothing to change in it"));
        } else {
            self.changes = Some(Changes { id, list, sel: 0 });
            // (a mouse at rest under the menu chooses nothing in it)
            self.rest = cursor();
        }
    }

    fn pick_change(&mut self, k: usize, cx: &mut Cx) {
        let Some(ch) = self.changes.take() else { return };
        let Some(change) = ch.list.get(k).copied() else { return };
        let ok = self.model.borrow_mut().put_changed(ch.id, change);
        self.paste(ok, format!("item #{} {change:?}", ch.id), cx);
    }

    /// A key while that menu is open: the arrows and Enter are its own, any other key closes it.
    fn change_key(&mut self, vk: u16, cx: &mut Cx) {
        let Some(ch) = &mut self.changes else { return };
        let n = ch.list.len();
        match vk {
            0x26 => ch.sel = (ch.sel + n - 1) % n,
            0x28 => ch.sel = (ch.sel + 1) % n,
            0x0D => {
                let k = ch.sel;
                self.pick_change(k, cx);
            }
            // (the key, not the sign: a French keyboard writes "&" on its 1)
            0x31..=0x39 | 0x61..=0x69 => {
                let k = (vk & 0xf) as usize - 1;
                if k < n {
                    self.skip_char = true;
                    self.pick_change(k, cx);
                }
            }
            _ => self.changes = None,
        }
        if let Some(ch) = &self.changes {
            plume_ui::access::say(self.win.hwnd, ch.list[ch.sel].label());
        }
        cx.handled();
        cx.repaint();
    }

    /// Reads the text of the picture chosen.
    fn read_sel(&mut self) {
        if let Some(Entry::Item(id)) = self.list.get(self.sel).copied()
            && self.model.borrow_mut().read_picture(id)
        {
            self.notice = Some(tr("Reading the text…"));
        }
    }

    /// What reading a picture gave: said here if the panel is open. `new`: the text, the line then chosen.
    pub fn text_read(&mut self, words: &'static str, new: Option<u64>, cx: &mut Cx) -> bool {
        if !self.open {
            return false;
        }
        if let Some(id) = new {
            self.query.clear();
            self.kind = 0;
            self.typed();
            self.sel = self.list.iter().position(|e| *e == Entry::Item(id)).unwrap_or(0);
            self.show_sel();
        }
        self.notice = Some(words);
        plume_ui::access::say(self.win.hwnd, words);
        cx.repaint();
        true
    }

    /// What was picked is on the clipboard (`ok`): the panel closes, and it is pasted.
    fn paste(&mut self, ok: bool, what: String, cx: &mut Cx) {
        if !ok {
            // (another program holds the clipboard, or the picture's file is gone)
            self.notice = Some(tr("Could not copy"));
            cx.repaint();
            return;
        }
        let paste = self.model.borrow().set.paste;
        self.model.borrow_mut().note(format!("picked {what}"));
        self.last = Some(what.clone());
        self.hide(cx);
        if paste && self.target != 0 {
            let target = HWND(self.target as _);
            if input::fake().is_some() {
                input::paste(target, &what);
            } else {
                // the window in front gets the keyboard back first, then the keys
                unsafe {
                    let _ = SetForegroundWindow(target);
                }
                self.pending = Some(what);
                cx.timer(PASTE, Some(60));
            }
        }
    }

    fn remove(&mut self, i: usize) {
        if let Some(Entry::Item(id)) = self.list.get(i).copied() {
            self.model.borrow_mut().remove(id);
            self.notice = Some(tr("Deleted"));
            self.refresh();
        }
    }

    /// Brings back what was just deleted, and goes to it.
    fn undo(&mut self) {
        let back = self.model.borrow_mut().undo_remove();
        if let Some(id) = back {
            self.notice = None;
            self.refresh();
            self.sel = self.list.iter().position(|e| *e == Entry::Item(id)).unwrap_or(self.sel);
            self.show_sel();
        }
    }

    /// Opens a link, or the folder of copied files.
    fn open_sel(&mut self, cx: &mut Cx) {
        let Some(Entry::Item(id)) = self.list.get(self.sel).copied() else { return };
        let turn = self.turn;
        self.model.borrow().open_item(id, cx.sender(), move |ok, h, cx| {
            let Some(p) = h.as_any().downcast_mut::<Panel>().filter(|p| p.open && p.turn == turn) else { return };
            if ok {
                return p.hide(cx);
            }
            let words = tr("Could not open it");
            p.notice = Some(words);
            plume_ui::access::say(p.win.hwnd, words);
            cx.repaint();
        });
    }

    fn toggle_pin(&mut self, i: usize) {
        if let Some(Entry::Item(id)) = self.list.get(i).copied() {
            let (on, secret) = self.model.borrow().store.get(id).map_or((false, false), |it| (it.pin.is_none(), it.secret.is_some()));
            // a sensitive item is kept forever only after a question, asked in the main window
            if on && secret {
                self.notice = Some(tr("Sensitive items are pinned from the main window."));
                return;
            }
            self.model.borrow_mut().set_pin(id, on);
            self.refresh();
        }
    }

    fn view_h(&self) -> f32 {
        PANEL_H - LIST_Y - FOOT_H
    }

    /// The chosen line is on the screen, at least in part (the wheel can have taken it away).
    fn sel_in_sight(&self) -> bool {
        let top = self.sel as f32 * ROW_H - self.scroll;
        top + ROW_H > 0.0 && top < self.view_h()
    }

    fn show_sel(&mut self) {
        let top = self.sel as f32 * ROW_H;
        if top < self.scroll {
            self.scroll = top;
        } else if top + ROW_H > self.scroll + self.view_h() {
            self.scroll = top + ROW_H - self.view_h();
        }
    }

    fn set_kind(&mut self, k: usize) {
        self.kind = k;
        self.typed();
    }

    fn typed(&mut self) {
        self.notice = None;
        self.caret_on = true;
        self.refresh();
        self.sel = 0;
        self.scroll = 0.0;
    }

    pub fn key(&mut self, vk: u16, mods: Mods, cx: &mut Cx) {
        // (a key held alone is not an answer to the message)
        if matches!(vk, 0x10..=0x12) {
            return;
        }
        // (AltGr writes: it is no shortcut, whichever way it is told)
        let ctrl = mods.ctrl && !mods.alt;
        self.notice = None;
        self.skip_char = false;
        if self.changes.is_some() {
            return self.change_key(vk, cx);
        }
        let n = self.list.len();
        match vk {
            // Ctrl+1 to Ctrl+9: that line, whatever is typed
            0x31..=0x39 if ctrl => return self.pick(vk as usize - 0x31, mods.shift, cx),
            0x25 => self.set_kind((self.kind + KINDS.len() - 1) % KINDS.len()),
            0x27 => self.set_kind((self.kind + 1) % KINDS.len()),
            0x5A if ctrl => self.undo(),
            0x0D if ctrl => {
                self.open_sel(cx);
                cx.handled();
                return cx.repaint();
            }
            // Ctrl+Space: with others
            0x20 if ctrl => {
                self.skip_char = true;
                let before = self.marks.len();
                self.mark(self.sel);
                if self.marks.len() > before {
                    self.sel = (self.sel + 1).min(n.saturating_sub(1));
                }
            }
            0x54 if ctrl => self.read_sel(),
            0x45 if ctrl => {
                self.ask_change();
                if let Some(ch) = &self.changes {
                    plume_ui::access::say(self.win.hwnd, ch.list[0].label());
                    cx.handled();
                    cx.repaint();
                    return;
                }
            }
            0x1B if !self.marks.is_empty() => self.marks.clear(),
            0x1B => self.hide(cx),
            0x26 => self.sel = self.sel.saturating_sub(1),
            0x28 => self.sel = (self.sel + 1).min(n.saturating_sub(1)),
            0x21 => self.sel = self.sel.saturating_sub(7),
            0x22 => self.sel = (self.sel + 7).min(n.saturating_sub(1)),
            0x24 => self.sel = 0,
            0x23 => self.sel = n.saturating_sub(1),
            0x0D if !self.marks.is_empty() => self.pick_marks(cx),
            0x0D => self.pick(self.sel, mods.shift, cx),
            0x2E => self.remove(self.sel),
            0x08 => {
                if ctrl {
                    self.query.clear();
                } else {
                    self.query.pop();
                }
                self.typed();
            }
            // Ctrl+P: pin or unpin
            0x50 if ctrl => self.toggle_pin(self.sel),
            _ => return,
        }
        self.show_sel();
        // (the keyboard is on the panel itself: a screen reader hears the line chosen)
        if self.open && self.sel < self.list.len() {
            let words = self.name_of(self.sel);
            plume_ui::access::say(self.win.hwnd, &words);
        }
        cx.handled();
        cx.repaint();
    }

    pub fn char(&mut self, ch: char, cx: &mut Cx) {
        if std::mem::take(&mut self.skip_char) || !self.open {
            return;
        }
        if let Some(menu) = &self.changes {
            // its lines are numbered too
            if let Some(d) = ch.to_digit(10).filter(|d| (1..=menu.list.len() as u32).contains(d)) {
                self.pick_change(d as usize - 1, cx);
            }
            return;
        }
        // 1 to 9 with nothing typed: that line at once
        if self.query.is_empty()
            && let Some(d) = ch.to_digit(10).filter(|d| *d >= 1)
        {
            self.pick(d as usize - 1, false, cx);
            return;
        }
        if ch.is_control() {
            return;
        }
        self.query.push(ch);
        self.typed();
        cx.repaint();
    }

    /// The person moved the mouse since the panel opened (Windows also says "moved" when a window appears under it).
    fn moved(&mut self) -> bool {
        if self.rest.is_some() && self.rest == cursor() {
            return false;
        }
        self.rest = None;
        true
    }

    fn st(&self, h: &PHit) -> St {
        St::of(h, self.hover.as_ref(), self.pressed.as_ref())
    }

    /// What a line says first.
    fn name_of(&self, i: usize) -> String {
        let m = self.model.borrow();
        match self.list.get(i) {
            Some(Entry::Snippet(id)) => m.store.snippet(*id).map(|s| s.name.clone()),
            Some(Entry::Item(id)) => m.store.get(*id).map(|it| paint::words(it, store::now(), 0, false).0),
            None => None,
        }
        .unwrap_or_default()
    }

    fn paint_all(&mut self, c: &mut Canvas, cx: &PaintCx) {
        self.refresh();
        let model = self.model.clone();
        let m = model.borrow();
        let t = m.theme.clone();
        c.skin(&t);
        let (w, h) = (cx.w, cx.h);
        self.hits.clear();
        self.on_screen.clear();
        c.clear(t.bg);
        c.stroke_round(rect(0.5, 0.5, w - 1.0, h - 1.0), 8.0, t.ring, 1.0);
        // the search
        let sr = rect(14.0, 14.0, w - 28.0, 38.0);
        c.field(sr, tr("Search, or type a snippet's ;trigger"), true, St::default(), &PHit::Search);
        c.icon(&icons::SEARCH, rect(sr.x + 13.0, sr.y + 11.0, 16.0, 16.0), t.t3);
        let tx = sr.x + 39.0;
        let room = sr.w - 52.0;
        let mut at = tx;
        if self.query.is_empty() {
            c.text(tr("Search, or type a snippet's ;trigger"), rect(tx + 4.0, sr.y, room, sr.h), Font::Body, t.t3, Align::Left);
        } else {
            // (the end of what is typed stays in sight)
            let qw = c.text_width(&self.query, Font::Title).ceil() + 1.0;
            c.clip(rect(tx, sr.y, room, sr.h));
            c.text(&self.query, rect(tx - (qw - room + 4.0).max(0.0), sr.y, qw + 2.0, sr.h), Font::Title, t.t1, Align::Left);
            c.unclip();
            at = tx + qw.min(room - 4.0);
        }
        if self.caret_on && self.open {
            c.fill(rect(at + 1.0, sr.y + 10.0, 1.5, 18.0), t.accent);
        }
        self.hits.add(sr, PHit::Search);
        // the kinds
        let labels = [tr("All"), tr("Text"), tr("Links"), tr("Pictures"), tr("Files"), tr("Pinned")];
        let ids: Vec<PHit> = (0..labels.len()).map(PHit::Kind).collect();
        let hot = ids.iter().position(|h| self.hover.as_ref() == Some(h));
        let kw = c.choices_w(&labels).min(w - 28.0);
        for (r, id) in c.choices(rect(14.0, 62.0, kw, parts::BTN_H), &labels, self.kind, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
        // the lines
        let area = rect(0.0, LIST_Y, LIST_W, h - LIST_Y - FOOT_H);
        let content = self.list.len() as f32 * ROW_H;
        self.scroll = self.scroll.clamp(0.0, (content - area.h).max(0.0));
        let now = store::now();
        let secs = m.set.secret_secs();
        if self.list.is_empty() {
            let (msg, icon) =
                if self.query.is_empty() && self.kind == 0 { (tr("Nothing copied yet"), &ic::BOARD) } else { (tr("Nothing found"), &icons::SEARCH) };
            c.empty(rect(0.0, LIST_Y, w, area.h), icon, msg, "");
        } else {
            c.vline(LIST_W, LIST_Y, area.h, t.sep);
        }
        c.clip(area);
        let first = (self.scroll / ROW_H) as usize;
        let last = (((self.scroll + area.h) / ROW_H).ceil() as usize).min(self.list.len());
        let list = self.list.clone();
        for (i, e) in list.iter().enumerate().take(last).skip(first) {
            let r = rect(8.0, area.y + i as f32 * ROW_H - self.scroll, LIST_W - 16.0, ROW_H - 2.0);
            let hit = PHit::Row(i);
            let on = i == self.sel;
            let name = match e {
                Entry::Snippet(id) => m.store.snippet(*id).map(|s| s.name.clone()),
                Entry::Item(id) => m.store.get(*id).map(|it| paint::words(it, now, secs, false).0),
            };
            c.list_row(r, &name.unwrap_or_default(), self.st(&hit).on(on), on, &hit);
            self.hits.add(r.intersect(&area), hit);
            if let Some(k) = self.marks.iter().position(|m| m == e) {
                // marked: its place in what will be pasted
                let b = rect(r.x + 4.0, r.y + (r.h - 20.0) / 2.0, 20.0, 20.0);
                c.fill_round(b, 10.0, t.accent);
                c.text(&(k + 1).to_string(), b, Font::SmallBold, parts::ink_on(t.accent), Align::Center);
            } else if i < 9 {
                c.text(&(i + 1).to_string(), rect(r.x + 6.0, r.y, 16.0, r.h), Font::SmallBold, if on { t.t1 } else { t.t3 }, Align::Center);
            }
            let tile = rect(r.x + 28.0, r.y + (r.h - 34.0) / 2.0, 34.0, 34.0);
            let tx = tile.right() + 10.0;
            let mut right = r.right() - 10.0;
            match e {
                Entry::Snippet(id) => {
                    let Some(s) = m.store.snippet(*id) else { continue };
                    c.fill_round(tile, 9.0, t.fill);
                    c.icon(&ic::SNIPPET, tile.centered(16.0, 16.0), t.t2);
                    let nw = c.text_width(&s.name, Font::BodyBold).ceil().min((right - tx) * 0.6) + 2.0;
                    c.text(&s.name, rect(tx, r.y + 4.0, nw, 20.0), Font::BodyBold, t.t1, Align::Left);
                    c.text(&s.trigger, rect(tx + nw + 8.0, r.y + 4.0, right - tx - nw - 8.0, 20.0), Font::SmallBold, draw::accent_ink(&t), Align::Left);
                    let preview = s.text.split_whitespace().take(40).collect::<Vec<_>>().join(" ");
                    c.text(&preview, rect(tx, r.y + 23.0, right - tx, 18.0), Font::Small, t.t3, Align::Left);
                }
                Entry::Item(id) => {
                    let Some(it) = m.store.get(*id) else { continue };
                    paint::tile(c, &t, it, tile, &m.dir);
                    self.drawn.insert(*id);
                    self.on_screen.push(*id);
                    if it.pin.is_some() {
                        c.icon(&icons::PIN, rect(right - 14.0, r.y + (r.h - 14.0) / 2.0, 14.0, 14.0), draw::accent_ink(&t));
                        right -= 22.0;
                    }
                    let (title, sub) = paint::words(it, now, secs, false);
                    let ink = if it.kind == Kind::Link && it.secret.is_none() { draw::accent_ink(&t) } else { t.t1 };
                    c.text(&title, rect(tx, r.y + 4.0, right - tx, 20.0), Font::BodyBold, ink, Align::Left);
                    // a text that is only one line: where it comes from says more than its length
                    let o = m.origin(&it.app);
                    // (the site alone: the whole is on the right)
                    let place = if it.site.is_empty() { &o.name } else { &it.site };
                    let from = if place.is_empty() { paint::when(it, now) } else { format!("{place}  ·  {}", paint::when(it, now)) };
                    let sub = if it.secret.is_some() || it.kind == Kind::Image { sub } else { from };
                    c.text(&sub, rect(tx, r.y + 23.0, right - tx, 18.0), Font::Small, t.t3, Align::Left);
                }
            }
        }
        c.unclip();
        let mut st = self.st(&PHit::Scrollbar);
        st.down |= self.drag.is_some();
        if let Some(r) = c.scroll_bar(area, content, self.scroll, st, &PHit::Scrollbar) {
            self.hits.add(r, PHit::Scrollbar);
        }
        if let Some(e) = list.get(self.sel) {
            self.paint_whole(c, &t, *e, rect(LIST_W, LIST_Y, w - LIST_W, area.h), &m, now);
        }
        self.paint_foot(c, &t, w, h, &m);
        if let Some(ch) = &self.changes {
            let nums: Vec<String> = (1..=ch.list.len()).map(|n| n.to_string()).collect();
            let items: Vec<MenuItem> = ch.list.iter().zip(&nums).map(|(l, n)| MenuItem { keys: n, ..MenuItem::new(l.label()) }).collect();
            let ids: Vec<PHit> = (0..items.len()).map(PHit::Change).collect();
            let y = (area.y + (self.sel + 1) as f32 * ROW_H - self.scroll).clamp(area.y, area.bottom());
            for (r, id) in c.menu(Pt { x: 62.0, y }, (w, h), &items, Some(ch.sel), &ids).into_iter().zip(ids) {
                self.hits.add(r, id);
            }
        }
        drop(m);
        // thumbnails of removed items
        let m = model.borrow();
        super::forget_thumbs(c, &m, &mut self.drawn, &mut self.drawn_from, &self.on_screen);
    }

    /// The chosen item, whole, and what is known of it.
    fn paint_whole(&mut self, c: &mut Canvas, t: &Theme, e: Entry, r: Rect, m: &Model, now: u64) {
        let q = rect(r.x + 16.0, r.y + 2.0, r.w - 30.0, r.h - 12.0);
        let body = rect(q.x, q.y, q.w, q.h - 52.0);
        c.card(body);
        let inner = body.inset(12.0);
        // (a long text is cut where the card ends: only its start is laid out)
        let block = |c: &mut Canvas, s: &str, ink| {
            let s: String = s.chars().take(2400).collect::<String>().replace('\t', "    ");
            c.clip(inner);
            c.text_block(s.trim_matches(['\n', '\r']), rect(inner.x, inner.y, inner.w, 4000.0), Font::Body, ink);
            c.unclip();
        };
        let y = body.bottom() + 8.0;
        let Entry::Item(id) = e else {
            if let Entry::Snippet(id) = e
                && let Some(s) = m.store.snippet(id)
            {
                block(c, &s.text, t.t1);
                c.text(&s.name, rect(q.x, y, q.w, 20.0), Font::SmallBold, t.t1, Align::Left);
                c.text(&s.trigger, rect(q.x, y + 20.0, q.w, 20.0), Font::Small, t.t2, Align::Left);
            }
            return;
        };
        let Some(it) = m.store.get(id) else { return };
        let mut right = q.right();
        if let Some(sec) = it.secret {
            // sensitive: its kind and dots; the eye shows it while held (or a moment after a click)
            let shown = self.reveal.shown(id);
            let k = inner.centered(40.0, 40.0).offset(0.0, -46.0);
            c.icon(paint::secret_icon(sec), k.centered(28.0, 28.0), t.t2);
            c.text(paint::secret_label(sec), rect(inner.x, k.bottom() + 2.0, inner.w, 22.0), Font::Title, t.t1, Align::Center);
            let value = if shown { it.preview_real(120) } else { MASK.to_string() };
            c.secret(|c| c.text(&value, rect(inner.x, k.bottom() + 26.0, inner.w, 22.0), Font::Body, if shown { t.t1 } else { t.t2 }, Align::Center));
            let hit = PHit::Reveal(self.sel);
            let b = rect(inner.x + (inner.w - 32.0) / 2.0, k.bottom() + 54.0, 32.0, 32.0);
            c.btn(b, &Btn::round(if shown { &ic::EYE_OFF } else { &ic::EYE }, tr("Hold to show it")), self.st(&hit).on(shown), &hit);
            self.hits.add(b, hit);
        } else {
            match it.kind {
                Kind::Image => {
                    paint::picture(c, it, inner, &m.dir);
                    c.note(inner, Role::Text, tr("Picture"), St::default(), &("whole", id));
                }
                Kind::Files => {
                    let list: Vec<&str> = it.files.iter().take(40).map(String::as_str).collect();
                    block(c, &list.join("\n"), t.t1);
                }
                _ => block(c, &it.text, t.t1),
            }
        }
        // its pin, on the right of what is known of it
        let hit = PHit::Pin(self.sel);
        let b = rect(right - 32.0, y + 4.0, 32.0, 32.0);
        let on = it.pin.is_some();
        c.btn(b, &Btn::round(&icons::PIN, if on { tr("Unpin") } else { tr("Pin") }), self.st(&hit).on(on), &hit);
        self.hits.add(b, hit);
        right -= 40.0;
        let o = m.origin(&it.app);
        let (when, facts) = (paint::when(it, now), paint::facts(it, now, m.set.secret_secs()));
        let mut x = q.x;
        let from = draw::origin_words(&o, &it.site);
        if !from.is_empty() {
            x += draw::origin(c, &o, &from, rect(x, y, right - x, 20.0), t.t1) + 8.0;
        }
        // (a program and its site take the whole line)
        let under = if it.site.is_empty() {
            c.text(&when, rect(x, y, (right - x).max(0.0), 20.0), Font::Small, t.t3, Align::Left);
            facts
        } else {
            format!("{when}  ·  {facts}")
        };
        c.text(&under, rect(q.x, y + 20.0, right - q.x, 20.0), Font::Small, t.t2, Align::Left);
    }

    /// What the keys do, or a short message.
    fn paint_foot(&mut self, c: &mut Canvas, t: &Theme, w: f32, h: f32, m: &Model) {
        let fy = h - FOOT_H;
        let cy = fy + FOOT_H / 2.0;
        c.hline(0.0, fy, w, t.sep);
        if let Some(words) = self.notice {
            let tw = c.text_width(words, Font::BodyBold).ceil() + 2.0;
            c.text(words, rect(16.0, fy, tw, FOOT_H), Font::BodyBold, t.t1, Align::Left);
            if m.can_undo() && words == tr("Deleted") {
                let hit = PHit::Undo;
                let b = Btn::new(tr("Undo"));
                let r = rect(16.0 + tw + 12.0, cy - 14.0, c.btn_w(&b), parts::BTN_SMALL_H);
                c.btn(r, &b, self.st(&hit), &hit);
                self.hits.add(r, hit);
                draw::cap(c, t, r.right() + 12.0, cy, "Ctrl+Z", "");
            }
            return;
        }
        let it = match self.list.get(self.sel) {
            Some(Entry::Item(id)) => m.store.get(*id),
            _ => None,
        };
        let mut x = 14.0;
        let mut keys: Vec<(&str, &str)> = vec![];
        if !self.marks.is_empty() {
            let words = fill(tr("{n} chosen"), &[&self.marks.len().to_string()]);
            let tw = c.text_width(&words, Font::BodyBold).ceil() + 2.0;
            c.text(&words, rect(16.0, fy, tw, FOOT_H), Font::BodyBold, t.t1, Align::Left);
            x = 16.0 + tw + 16.0;
            keys.push(("\u{21b5}", if m.set.paste { tr("Paste together") } else { tr("Copy together") }));
            keys.push((tr("Ctrl+Space"), tr("Choose")));
            keys.push((tr("Esc"), tr("Choose none")));
        } else if !self.list.is_empty() {
            keys.push(("\u{21b5}", if m.set.paste { tr("Paste") } else { tr("Copy") }));
            if it.is_some_and(|i| i.html.is_some() || i.rtf.is_some() || i.kind == Kind::Files) {
                keys.push(("Shift+\u{21b5}", tr("Plain text")));
            }
            if let Some(i) = it.filter(|i| i.can_open()) {
                keys.push(("Ctrl+\u{21b5}", if i.kind == Kind::Link { tr("Open the link") } else { tr("Show in its folder") }));
            }
            if it.is_some_and(|i| i.kind == Kind::Image) {
                keys.push(("Ctrl+T", tr("Copy its text")));
            } else {
                keys.push((tr("Ctrl+Space"), tr("Choose several")));
                if it.is_some_and(|i| matches!(i.kind, Kind::Text | Kind::Link) && i.secret.is_none()) {
                    keys.push(("Ctrl+E", tr("Paste changed")));
                }
            }
        }
        if self.marks.is_empty() {
            keys.push(("\u{2190} \u{2192}", tr("Kind")));
        }
        if !self.list.is_empty() && self.marks.is_empty() {
            keys.push((if self.query.is_empty() { "1-9" } else { "Ctrl+1-9" }, tr("Paste that line")));
            if it.is_some() {
                keys.push((tr("Del"), tr("Delete")));
            }
        }
        for (k, label) in keys {
            if x + draw::cap_w(c, k, label) > w - 10.0 {
                break;
            }
            x = draw::cap(c, t, x, cy, k, label);
        }
    }

    /// The scroll bar's thumb: its top and its height.
    fn thumb(&self) -> (f32, f32) {
        let (v, content) = (self.view_h(), self.list.len() as f32 * ROW_H);
        let h = (v * v / content.max(1.0)).max(36.0);
        (LIST_Y + (v - h) * self.scroll / (content - v).max(1.0), h)
    }

    fn drag_to(&mut self, y: f32) {
        let (v, content) = (self.view_h(), self.list.len() as f32 * ROW_H);
        let h = self.thumb().1;
        self.scroll = ((y - LIST_Y - self.drag.unwrap_or(0.0)) / (v - h).max(1.0)).clamp(0.0, 1.0) * (content - v).max(0.0);
    }
}

impl Handler for Panel {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.paint_all(c, cx);
        #[cfg(feature = "test-hook")]
        crate::test_hook::shoot(c);
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::MouseMove { p, .. } if self.drag.is_some() => {
                self.drag_to(p.y);
                cx.repaint();
            }
            Event::MouseMove { p, .. } => {
                let h = self.hits.at(p).cloned();
                if h != self.hover {
                    // (not when the panel opens under a mouse at rest: the first line stays chosen)
                    if self.changes.is_some() {
                        if let Some(PHit::Change(i)) = h
                            && self.moved()
                            && let Some(ch) = &mut self.changes
                        {
                            ch.sel = i;
                        }
                    } else if let Some(PHit::Row(i)) = h
                        && self.moved()
                    {
                        self.sel = i;
                    }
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
                if self.changes.is_some() && !matches!(self.pressed, Some(PHit::Change(_))) {
                    // (a click beside the menu only closes it)
                    self.changes = None;
                    self.pressed = None;
                    cx.repaint();
                }
                if let Some(PHit::Reveal(i)) = self.pressed
                    && let Some(Entry::Item(id)) = self.list.get(i).copied()
                {
                    self.reveal.press(id);
                    cx.repaint();
                }
                if self.pressed == Some(PHit::Scrollbar) {
                    let (y, h) = self.thumb();
                    self.drag = Some(if (y..y + h).contains(&p.y) { p.y - y } else { h / 2.0 });
                    self.drag_to(p.y);
                    cx.capture(true);
                    cx.repaint();
                }
            }
            Event::MouseUp { p, button: Button::Left, mods } => {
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
                    match a {
                        // with Ctrl, or once others are marked: with them
                        PHit::Row(i) if mods.ctrl || !self.marks.is_empty() => {
                            self.notice = None;
                            self.sel = i;
                            self.mark(i);
                        }
                        PHit::Row(i) => self.pick(i, mods.shift, cx),
                        PHit::Pin(i) => self.toggle_pin(i),
                        PHit::Kind(k) => self.set_kind(k),
                        PHit::Undo => self.undo(),
                        PHit::Change(k) => self.pick_change(k, cx),
                        PHit::Reveal(_) | PHit::Search | PHit::Scrollbar => {}
                    }
                }
                cx.repaint();
            }
            Event::MouseDown { p, button: Button::Right, .. } => {
                self.changes = None;
                if let Some(PHit::Row(i)) = self.hits.at(p).cloned() {
                    self.toggle_pin(i);
                    cx.repaint();
                }
            }
            Event::Wheel { dy, .. } => {
                self.scroll -= dy * ROW_H * 2.0;
                cx.repaint();
            }
            Event::Key { vk, mods, .. } => self.key(vk, mods, cx),
            Event::Char(ch) => self.char(ch, cx),
            Event::Active(false) if self.open && !self.noactivate => self.hide(cx),
            Event::Timer(BLINK) => {
                self.caret_on = !self.caret_on;
                cx.repaint();
            }
            Event::Timer(REVEAL) => {
                if !self.reveal.tick() {
                    cx.timer(REVEAL, None);
                }
                cx.repaint();
            }
            Event::Timer(PASTE) => {
                cx.timer(PASTE, None);
                if let Some(what) = self.pending.take() {
                    // only into the window the panel was opened over: if another one came in front meanwhile, the
                    // item stays on the clipboard and nothing is pasted
                    if unsafe { GetForegroundWindow() }.0 as isize == self.target {
                        input::paste(HWND(self.target as _), &what);
                    } else {
                        self.model.borrow_mut().note(format!("paste skipped: another window in front ({what})"));
                    }
                }
            }
            Event::Resized | Event::Scale | Event::SystemTheme => cx.repaint(),
            _ => {}
        }
    }

    fn area(&self, _p: Pt) -> Area {
        // no caption, no resizing: the whole panel is content
        Area::Control
    }

    fn cursor(&self, p: Pt) -> Cursor {
        match self.hits.at(p) {
            Some(PHit::Search | PHit::Scrollbar) | None => Cursor::Arrow,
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

    #[test]
    fn placed_on_screen() {
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        assert_eq!(place((100, 200), (400, 480), work), (100, 206));
        // near the right edge: moved left
        assert_eq!(place((1900, 200), (400, 480), work), (1512, 206));
        // near the bottom: above the point
        assert_eq!(place((100, 900), (400, 480), work), (100, 392));
        // second monitor on the left
        let left = RECT { left: -1920, top: 0, right: 0, bottom: 1040 };
        assert_eq!(place((-1910, 10), (400, 480), left), (-1910, 16));
    }
}
