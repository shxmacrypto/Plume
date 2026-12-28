//! The app: what each capture becomes, the settings, the history, and the window that shows them. Most of the time this
//! window is hidden and Plume Snap waits near the clock; everything else (the frozen screen, the pins, the recording)
//! tells it what happened with a [`Msg`].

pub mod bar;
pub mod card;
pub mod editor;
mod flow;
mod pages;
pub mod pin;
pub mod read;
mod settings_view;

use crate::{
    cli::{Ask, Goal, Pick},
    history::History,
    i18n::{fill, tr},
    keys::{self, Hotkey},
    msg::Act,
    record, screen,
    settings::{Act as Key, Settings},
    sys,
};
use plume_ui::{Area, Button, Canvas, Cursor, Cx, EditStyle, Event, Gfx, Handler, Hits, Mods, PaintCx, Pt, Rect, Theme, Window, icons::Icon, look};
use std::{
    any::Any,
    cell::Cell,
    collections::HashSet,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, atomic::AtomicBool},
    time::Instant,
};

pub const LOGO: &[u8] = include_bytes!("../../../../assets/brand/plume-snap-256.png");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    History,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Min,
    Max,
    Close,
    Nav(Page),
    Start(Goal, Pick),
    Again,
    Delay(usize),
    Search,
    ClearSearch,
    Item(u64),
    ItemMenu(u64),
    Folder,
    Toggle(&'static str),
    Choice(&'static str, usize),
    Key(usize),
    KeyClear(usize),
    ChooseFolder,
    Lang,
    /// A line of the open menu; beside it.
    Line(usize),
    Shut,
    Scroll,
    Toast,
}

/// What a line of a menu does.
#[derive(Clone, Debug, PartialEq)]
pub enum Pickable {
    Do(Act),
    SaveAs(u64),
    Create(u64),
    Lang(&'static str),
}

pub struct Line {
    pub label: String,
    pub icon: Option<&'static Icon>,
    pub keys: &'static str,
    pub danger: bool,
    pub ticked: bool,
    pub act: Pickable,
}

pub struct Menu {
    pub at: Pt,
    pub lines: Vec<Option<Line>>,
    pub hot: Option<usize>,
}

/// A recording going on.
pub struct Going {
    pub ctl: Arc<record::Ctl>,
    windows: Vec<Window>,
}

#[cfg(feature = "test-hook")]
impl Going {
    pub fn windows(&self) -> &[Window] {
        &self.windows
    }
}

/// A file being sent.
struct Sending {
    id: u64,
    stop: Arc<AtomicBool>,
    asked: Instant,
}

pub struct App {
    pub win: Window,
    pub gfx: Rc<Gfx>,
    pub dir: PathBuf,
    pub set: Settings,
    pub history: History,
    pub theme: Theme,
    pub page: Page,
    pub hits: Hits<Hit>,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub scroll: f32,
    pub content_h: f32,
    pub view_h: f32,
    drag: Option<f32>,
    pub query: String,
    pub searching: bool,
    pub search_at: Rect,
    pub sel: Option<u64>,
    /// Captures per row, last time they were drawn.
    pub columns: usize,
    pub toast: Option<(String, Instant)>,
    pub menu: Option<Menu>,
    /// The shortcut being typed.
    pub typing_key: Option<usize>,
    /// The shortcuts were asked to Windows: not while new ones are typed (the tests look at it).
    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    pub keys_on: bool,
    pub key_ok: [bool; 7],
    pub print_ok: bool,
    pub autostart: bool,
    /// The small window that speaks, if one is there.
    pub card: Option<Window>,
    pub pins: Vec<Window>,
    pub others: Vec<Window>,
    pub going: Option<Going>,
    counting: Option<Window>,
    sending: Option<Sending>,
    /// The window was put away for a capture: it comes back after it.
    away: bool,
    /// The same, for the length of a recording.
    away_for_video: bool,
    pub thumbs: HashSet<u64>,
    quitting: Rc<Cell<bool>>,
}

const TOAST: usize = 1;
const TOAST_SECS: f32 = 4.0;

pub fn with_app(h: &mut dyn Handler) -> Option<&mut App> {
    h.as_any().downcast_mut::<App>()
}

pub fn theme_for(s: &Settings) -> Theme {
    look::theme(&s.theme, Some(plume_ui::Color::hex(0xff6b5c)))
}

impl App {
    pub fn new(win: Window, gfx: Rc<Gfx>, dir: PathBuf, set: Settings, quitting: Rc<Cell<bool>>) -> App {
        let theme = theme_for(&set);
        App {
            win,
            gfx,
            history: History::load(&dir),
            dir,
            set,
            theme,
            page: Page::Home,
            hits: Hits::default(),
            hover: None,
            pressed: None,
            scroll: 0.0,
            content_h: 0.0,
            view_h: 0.0,
            drag: None,
            query: String::new(),
            searching: false,
            search_at: Rect::default(),
            sel: None,
            columns: 1,
            toast: None,
            menu: None,
            typing_key: None,
            keys_on: false,
            key_ok: [true; 7],
            print_ok: true,
            autostart: sys::autostart(),
            card: None,
            pins: vec![],
            others: vec![],
            going: None,
            counting: None,
            sending: None,
            away: false,
            away_for_video: false,
            thumbs: HashSet::new(),
            quitting,
        }
    }

    pub fn save(&self) {
        self.set.save(&self.dir);
    }

    // ---- what is said ----

    /// In the window when it is looked at, else in a small one near the clock.
    pub fn say(&mut self, words: impl Into<String>, cx: &mut Cx) {
        let words = words.into();
        if self.win.is_active() {
            plume_ui::access::say(self.win.hwnd, &words);
            self.toast = Some((words, Instant::now()));
            cx.timer(TOAST, Some(100));
            cx.repaint();
        } else {
            self.show_card(card::Card { title: words, secs: 4, ..Default::default() });
        }
    }

    /// The same for what went wrong: it is always seen.
    pub fn complain(&mut self, title: &str, words: &str) {
        self.show_card(card::Card { title: title.into(), words: words.into(), bad: true, secs: 12, ..Default::default() });
    }

    pub fn show_card(&mut self, c: card::Card) {
        if let Some(w) = self.card.take().filter(alive) {
            w.close();
        }
        let ms = screen::monitors();
        let (x, y) = screen::cursor_pos();
        if let Some(m) = ms.iter().find(|m| m.rect.contains(x, y)).or(ms.first()) {
            self.card = card::open(&self.gfx, &self.theme, m, c);
        }
    }

    // ---- the shortcuts ----

    pub fn register_keys(&mut self) {
        self.keys_on = true;
        if keys::off_for_test() {
            return;
        }
        for (i, k) in Key::ALL.into_iter().enumerate() {
            keys::unregister(self.win.hwnd, i as i32 + 1);
            self.key_ok[i] = Hotkey::parse(self.set.key(k)).is_none_or(|h| h.register(self.win.hwnd, i as i32 + 1));
        }
        keys::unregister(self.win.hwnd, keys::PRINT_ID);
        self.print_ok = !self.set.print_screen || Hotkey { vk: keys::PRINT, ..Default::default() }.register(self.win.hwnd, keys::PRINT_ID);
    }

    fn silence_keys(&mut self) {
        self.keys_on = false;
        for i in 0..Key::ALL.len() as i32 {
            keys::unregister(self.win.hwnd, i + 1);
        }
        keys::unregister(self.win.hwnd, keys::PRINT_ID);
    }

    /// The person went elsewhere while new keys were awaited: the shortcuts answer again.
    pub fn stop_typing(&mut self) {
        if self.typing_key.take().is_some() {
            self.register_keys();
            self.win.repaint();
        }
    }

    pub fn hotkey(&mut self, id: i32, since: Instant, cx: &mut Cx) {
        let k = if id == keys::PRINT_ID { Some(Key::Area) } else { Key::ALL.get((id - 1).max(0) as usize).copied() };
        let ask = |goal, pick| Ask::Capture { goal, pick, delay: Some(0) };
        self.ask(
            match k {
                Some(Key::Area) => ask(Goal::Picture, Pick::Area),
                Some(Key::Window) => ask(Goal::Picture, Pick::Window),
                Some(Key::Screen) => ask(Goal::Picture, Pick::Screen),
                Some(Key::Again) => Ask::Again { delay: Some(0) },
                Some(Key::Text) => ask(Goal::Text, Pick::Area),
                Some(Key::Color) => ask(Goal::Color, Pick::Area),
                Some(Key::Record) => ask(Goal::Record, Pick::Area),
                None => return,
            },
            since,
            cx,
        );
    }

    /// Print Screen for Plume Snap, or given back to Windows. Only ever called because the person chose it.
    pub fn take_print(&mut self, on: bool) {
        if on {
            self.set.print_screen_was = crate::prtsc::take(self.set.print_screen_was);
        } else {
            crate::prtsc::give_back(self.set.print_screen_was.take());
        }
        self.set.print_screen = on;
        self.save();
        self.register_keys();
    }

    /// The question of the first start.
    pub fn first_question(&mut self) {
        let key = Hotkey::parse(&self.set.key_area).map(|h| h.label()).unwrap_or_default();
        self.show_card(card::Card {
            title: tr("Which key should capture the screen?").into(),
            words: format!(
                "{}\n\n{}",
                tr(
                    "Print Screen is the quickest: one key, the screen freezes, you choose an area. Windows 11 may open its own capture tool with that key. If you agree, Plume Snap turns that Windows setting off, and puts it back if you change your mind or uninstall Plume Snap."
                ),
                fill(tr("Otherwise Plume Snap answers to {}, and Print Screen stays as it is. You can change this in the settings."), &[&key])
            ),
            choices: vec![card::choice(&fill(tr("Use {}"), &[&key]), Act::OtherKey), card::main_choice(tr("Use Print Screen"), Act::TakeKey)],
            question: true,
            ..Default::default()
        });
    }

    pub fn tray_tip(&self) -> String {
        let k = if self.set.print_screen { tr("Print Screen").to_string() } else { Hotkey::parse(&self.set.key_area).map(|h| h.label()).unwrap_or_default() };
        if k.is_empty() { "Plume Snap".into() } else { format!("Plume Snap — {k}") }
    }

    // ---- the window ----

    pub fn show(&mut self, page: Option<Page>, cx: &mut Cx) {
        if let Some(p) = page {
            self.go(p, cx);
        }
        (self.away, self.away_for_video) = (false, false);
        cx.after(|w| {
            sys::cloak(w.hwnd, false);
            sys::show(w.hwnd, true);
        });
        cx.repaint();
    }

    pub fn go(&mut self, p: Page, cx: &mut Cx) {
        if self.page != p {
            self.page = p;
            self.scroll = 0.0;
            self.sel = None;
            self.stop_typing();
            self.close_search(cx);
        }
        self.menu = None;
        cx.repaint();
    }

    fn close_search(&mut self, cx: &mut Cx) {
        self.query.clear();
        if self.searching {
            self.searching = false;
            cx.window.edit_hide();
        }
    }

    fn open_search(&mut self, text: &str, cx: &mut Cx) {
        self.go(Page::History, cx);
        self.query = text.into();
        self.searching = true;
        self.place_search(cx, true);
    }

    fn place_search(&self, cx: &mut Cx, new: bool) {
        let r = self.search_at;
        let r = plume_ui::rect(r.x + 32.0, r.y + 2.0, r.w - 62.0, r.h - 4.0);
        if !new {
            cx.window.edit_place(r);
            return;
        }
        let t = &self.theme;
        let st = EditStyle {
            fg: t.t1,
            bg: t.fill.over(t.bg),
            size: 13.0,
            select: None,
            placeholder: tr("Search a title, an app, a date").into(),
            password: false,
            multiline: false,
        };
        cx.window.edit_show(r, &self.query, &st);
        cx.window.edit_focus();
    }

    pub fn quit(&mut self, cx: &mut Cx) {
        self.quitting.set(true);
        crate::stage::over::close();
        let list: Vec<Window> = self.pins.drain(..).chain(self.others.drain(..)).chain(self.card.take()).chain(self.counting.take()).filter(alive).collect();
        // (a recording is finished first: `flow::recorded` closes for good)
        if let Some(g) = &self.going {
            g.ctl.stop();
            for w in list {
                w.close();
            }
            cx.after(|w| sys::show(w.hwnd, false));
            return;
        }
        cx.after(move |w| {
            for w in list {
                w.close();
            }
            w.close();
        });
    }

    // ---- events ----

    fn act(&mut self, h: Hit, cx: &mut Cx) {
        let since = Instant::now();
        match h {
            Hit::Min => self.win.minimize(),
            Hit::Max => self.win.toggle_maximize(),
            Hit::Close => self.win.close(),
            Hit::Nav(p) => self.go(p, cx),
            Hit::Start(goal, pick) => self.ask(Ask::Capture { goal, pick, delay: None }, since, cx),
            Hit::Again => self.ask(Ask::Again { delay: None }, since, cx),
            Hit::Delay(i) => {
                self.set.delay = crate::cli::DELAYS[i.min(3)];
                self.save();
            }
            Hit::Search => self.open_search(&self.query.clone(), cx),
            Hit::ClearSearch => self.close_search(cx),
            Hit::Item(id) => self.open_item(id, cx),
            Hit::ItemMenu(id) => {
                let at = self.hits.rect_of(|x| *x == h).map(|r| plume_ui::pt(r.x, r.bottom() + 4.0)).unwrap_or_default();
                self.item_menu(id, at);
            }
            Hit::Folder => {
                let d = self.set.save_dir();
                let _ = std::fs::create_dir_all(&d);
                self.win.open(&d.display().to_string());
            }
            Hit::Toggle(n) => self.toggle(n, cx),
            Hit::Choice(n, i) => self.choose(n, i, cx),
            Hit::Key(i) => {
                self.typing_key = (self.typing_key != Some(i)).then_some(i);
                // while new keys are typed, the old ones must do nothing
                if self.typing_key.is_some() { self.silence_keys() } else { self.register_keys() }
            }
            Hit::KeyClear(i) => {
                self.typing_key = None;
                self.set.set_key(Key::ALL[i.min(6)], String::new());
                self.keys_changed();
            }
            Hit::ChooseFolder => cx.after(|w| {
                if let Some(d) = plume_ui::dialogs::pick_folder(w.hwnd, tr("Where to save the captures")) {
                    w.with(|h, cx| {
                        if let Some(a) = with_app(h) {
                            a.set.folder = if d == crate::files::default_folder() { String::new() } else { d.display().to_string() };
                            a.save();
                            cx.repaint();
                        }
                    });
                }
            }),
            Hit::Lang => self.lang_menu(),
            Hit::Line(i) => {
                let act = self.menu.take().and_then(|mut m| if i < m.lines.len() { m.lines.swap_remove(i) } else { None }).map(|l| l.act);
                if let Some(a) = act {
                    self.picked(a, cx);
                }
            }
            Hit::Shut => self.menu = None,
            Hit::Toast => self.toast = None,
            Hit::Scroll => {}
        }
        cx.repaint();
    }

    fn keys_changed(&mut self) {
        self.save();
        self.register_keys();
        sys::tray_add(self.win.hwnd, &self.tray_tip());
    }

    fn picked(&mut self, p: Pickable, cx: &mut Cx) {
        match p {
            Pickable::Do(a) => self.press(a, cx),
            Pickable::SaveAs(id) => self.save_item_as(id, cx),
            Pickable::Create(id) => self.open_item_in("plume-create.exe", id, cx),
            Pickable::Lang(code) => {
                self.set.lang = code.into();
                crate::i18n::set(&self.set.lang);
                self.save();
                sys::tray_add(self.win.hwnd, &self.tray_tip());
            }
        }
        cx.repaint();
    }

    /// Print Screen was let go of: Windows never tells a window that it was pressed. For the shortcut being typed, with
    /// Ctrl, Alt or the Windows key: alone, the key has its own switch.
    pub fn print_typed(&mut self, h: Hotkey, cx: &mut Cx) {
        if self.typing_key.is_some() && (h.ctrl || h.alt || h.win) {
            self.typed(Hotkey { vk: keys::PRINT, ..h }, cx);
        }
    }

    /// New keys for the shortcut being typed.
    fn typed(&mut self, h: Hotkey, cx: &mut Cx) {
        if !h.valid() {
            return;
        }
        let Some(i) = self.typing_key.take() else { return };
        // (the same keys twice: the last one wins)
        let code = h.code();
        for k in Key::ALL {
            if self.set.key(k) == code {
                self.set.set_key(k, String::new());
            }
        }
        self.set.set_key(Key::ALL[i.min(6)], code);
        self.keys_changed();
        cx.repaint();
    }

    fn key(&mut self, vk: u16, m: Mods, cx: &mut Cx) {
        if self.typing_key.is_some() {
            cx.handled();
            if vk == 0x1B {
                self.stop_typing();
            } else if !matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5) {
                self.typed(Hotkey { ctrl: m.ctrl, shift: m.shift, alt: m.alt, win: sys::win_down(), vk }, cx);
            }
            cx.repaint();
            return;
        }
        if let Some(menu) = &mut self.menu {
            let real: Vec<usize> = (0..menu.lines.len()).filter(|i| menu.lines[*i].is_some()).collect();
            let at = menu.hot.and_then(|h| real.iter().position(|r| *r == h));
            let n = real.len().max(1);
            match vk {
                0x26 => menu.hot = real.get(at.map_or(n - 1, |a| (a + n - 1) % n)).copied(),
                0x28 => menu.hot = real.get(at.map_or(0, |a| (a + 1) % n)).copied(),
                0x0D | 0x20 => {
                    if let Some(h) = menu.hot {
                        self.act(Hit::Line(h), cx);
                    }
                }
                0x1B => self.menu = None,
                _ => {}
            }
            cx.handled();
            cx.repaint();
            return;
        }
        let page = (self.view_h * 0.9).max(60.0);
        match vk {
            0x46 if m.ctrl => self.open_search("", cx),
            0x31..=0x33 if m.ctrl => self.go([Page::Home, Page::History, Page::Settings][(vk - 0x31) as usize], cx),
            0x25..=0x28 if self.page == Page::History => {
                let n = self.columns.max(1) as isize;
                self.step([-1, -n, 1, n][(vk - 0x25) as usize]);
            }
            0x0D if self.page == Page::History && self.sel.is_some() => {
                if let Some(id) = self.sel {
                    self.open_item(id, cx);
                }
            }
            0x2E if self.page == Page::History => {
                if let Some(id) = self.sel {
                    self.press(Act::Bin(id), cx);
                }
            }
            0x43 if m.ctrl && self.page == Page::History => {
                if let Some(id) = self.sel {
                    self.press(Act::CopyItem(id), cx);
                }
            }
            0x5D if self.sel.is_some() && self.page == Page::History => {
                if let Some(id) = self.sel {
                    let at = self.hits.rect_of(|h| *h == Hit::Item(id)).map(|r| plume_ui::pt(r.x + 20.0, r.y + 20.0)).unwrap_or_default();
                    self.item_menu(id, at);
                }
            }
            0x24 => self.scroll = 0.0,
            0x23 => self.scroll = (self.content_h - self.view_h).max(0.0),
            0x21 => self.scroll = (self.scroll - page).max(0.0),
            0x22 => self.scroll = (self.scroll + page).min((self.content_h - self.view_h).max(0.0)),
            _ => return,
        }
        cx.handled();
        cx.repaint();
    }

    fn step(&mut self, d: isize) {
        let list = self.found();
        if list.is_empty() {
            return;
        }
        let i = match self.sel.and_then(|s| list.iter().position(|x| *x == s)) {
            Some(i) => (i as isize + d).clamp(0, list.len() as isize - 1) as usize,
            None => 0,
        };
        self.sel = Some(list[i]);
        self.reveal(i);
    }

    fn drag_to(&mut self, y: f32, area: Rect) {
        let max = (self.content_h - self.view_h).max(0.0);
        let h = (area.h * area.h / self.content_h.max(1.0)).max(36.0);
        self.scroll = ((y - area.y - h / 2.0) / (area.h - h).max(1.0) * max).clamp(0.0, max);
    }

    fn handle(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::MouseMove { p, .. } => {
                if self.drag.is_some()
                    && let Some(r) = self.hits.rect_of(|h| *h == Hit::Scroll)
                {
                    self.drag_to(p.y, r);
                    cx.repaint();
                    return;
                }
                // a capture is dragged out of the grid
                if let Some(Hit::Item(id)) = self.pressed
                    && self.hits.at(p) != Some(&Hit::Item(id))
                {
                    self.pressed = None;
                    if let Some(f) = self.history.get(id).map(|i| i.file.clone()).filter(|f| f.is_file()) {
                        cx.capture(false);
                        cx.after(move |w| {
                            crate::drag::out(w.hwnd, &f);
                        });
                    }
                    return;
                }
                let h = self.hits.at(p).copied();
                if let (Some(m), Some(Hit::Line(i))) = (&mut self.menu, h) {
                    m.hot = Some(i);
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
                self.pressed = self.hits.at(p).copied();
                if self.pressed == Some(Hit::Scroll) {
                    self.drag = Some(p.y);
                    cx.capture(true);
                    if let Some(r) = self.hits.rect_of(|h| *h == Hit::Scroll) {
                        self.drag_to(p.y, r);
                    }
                }
                if matches!(self.pressed, Some(Hit::Item(_))) {
                    cx.capture(true);
                }
                if self.searching && self.query.is_empty() && self.pressed != Some(Hit::Search) {
                    self.close_search(cx);
                }
                cx.repaint();
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                cx.capture(false);
                self.drag = None;
                if let Some(h) = self.pressed.take().filter(|h| self.hits.at(p) == Some(h)) {
                    self.act(h, cx);
                }
                cx.repaint();
            }
            Event::MouseUp { p, button: Button::Right, .. } => {
                if let Some(Hit::Item(id) | Hit::ItemMenu(id)) = self.hits.at(p).copied() {
                    self.sel = Some(id);
                    self.item_menu(id, p);
                    cx.repaint();
                }
            }
            Event::Wheel { dy, .. } => {
                self.menu = None;
                self.scroll = (self.scroll - dy * 96.0).clamp(0.0, (self.content_h - self.view_h).max(0.0));
                cx.repaint();
            }
            Event::Key { vk, mods, .. } => self.key(vk, mods, cx),
            Event::Char(ch) if self.page == Page::History && !self.searching && self.menu.is_none() && !ch.is_control() && ch != ' ' => {
                self.open_search(&ch.to_string(), cx);
            }
            Event::EditChanged(s) => {
                self.query = s;
                self.scroll = 0.0;
                self.sel = None;
                cx.repaint();
            }
            Event::EditKey { vk: 0x1B, .. } => self.close_search(cx),
            Event::EditKey { vk: 0x28 | 0x0D, .. } => {
                sys::focus(self.win.hwnd);
                self.step(0);
                cx.repaint();
            }
            Event::EditBlur if self.query.is_empty() => self.close_search(cx),
            Event::Timer(TOAST) => {
                if self.toast.as_ref().is_none_or(|t| t.1.elapsed().as_secs_f32() > TOAST_SECS) {
                    self.toast = None;
                    cx.timer(TOAST, None);
                }
                cx.repaint();
            }
            Event::Opened(text) => {
                let args = crate::cli::from_text(&text);
                self.ask(Ask::parse(&args), Instant::now(), cx);
            }
            Event::Close => {
                self.save();
                self.history.save();
                self.silence_keys();
                sys::tray_remove(self.win.hwnd);
            }
            Event::EndSession => {
                self.save();
                self.history.save();
                // (the pieces already on the disk are saved at the next start)
                if let Some(g) = &self.going {
                    g.ctl.stop();
                }
            }
            Event::SystemTheme => self.new_look(cx),
            Event::Resized | Event::Scale => {
                if self.searching {
                    cx.after(|w| {
                        w.with(|h, cx| {
                            if let Some(a) = with_app(h) {
                                a.place_search(cx, false);
                            }
                        });
                    });
                }
                cx.repaint();
            }
            Event::Active(on) => {
                if !on {
                    self.stop_typing();
                }
                cx.repaint();
            }
            _ => {}
        }
    }

    pub fn new_look(&mut self, cx: &mut Cx) {
        look::reload();
        self.theme = theme_for(&self.set);
        self.win.set_dark(self.theme.dark);
        cx.repaint();
    }
}

pub fn alive(w: &Window) -> bool {
    sys::exists(w.hwnd)
}

impl Handler for App {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.paint_all(c, cx);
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
            Some(Hit::Search) => Cursor::Text,
            Some(Hit::Min | Hit::Max | Hit::Close | Hit::Scroll | Hit::Shut) | None => Cursor::Arrow,
            Some(_) => Cursor::Hand,
        }
    }
    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}
