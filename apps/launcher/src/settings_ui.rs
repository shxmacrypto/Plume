//! The small settings window: the shortcut, the sources searched, the web search engine, the look, the start
//! with Windows, the file index and the history.

use crate::{
    i18n::{self, fill, tr},
    settings::{ENGINES, MOST_SEARCHES, Search, Wrong},
    sys::{self, Hotkey},
    ui::{Shared, theme_for},
};
use plume_ui::{
    Align, Area, Btn, Button, Canvas, Cursor, Cx, EditStyle, Event, Font, Gfx, Handler, Hits, PaintCx, Pt, Rect, St, Theme, Tone, Window, icons,
    parts::{self, MenuItem, PAGE_PAD, TITLE_H},
    pt, rect, window,
};
use std::{any::Any, rc::Rc, sync::atomic::Ordering};
use windows::{
    Win32::{
        Graphics::Imaging::{
            GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeMedianCut,
            WICDecodeMetadataCacheOnLoad,
        },
        UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_LWIN, VK_RWIN},
    },
    core::Interface,
};

/// The height of a row of a card.
const ROW: f32 = 60.0;
/// What the two fields of a web shortcut show while they are empty.
const EXAMPLE: [&str; 2] = ["yt", "https://example.com/search?q={q}"];
const TIMER: usize = 1;
const LOGO: &[u8] = include_bytes!("../../../assets/brand/plume-launcher-256.png");

/// A PNG of the program, decoded for drawing.
fn png(wic: &IWICImagingFactory, bytes: &'static [u8]) -> Option<IWICBitmapSource> {
    unsafe {
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        conv.cast::<IWICBitmapSource>().ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Min,
    Max,
    Close,
    Hotkey,
    Toggle(&'static str),
    Choice(&'static str, usize),
    /// The language drop-down, a language of its list (an index of `lang_choices`), a click beside the list.
    LangOpen,
    Lang(usize),
    LangClose,
    Rebuild,
    ClearHistory,
    Scrollbar,
    /// The web shortcuts: a new one, one of them changed or removed; in the sheet, a field, its buttons, what is around.
    AddSearch,
    EditSearch(usize),
    RemoveSearch(usize),
    Field(usize),
    Save,
    Cancel,
    Veil,
}

/// The web shortcut being written: its short name, then its address.
pub struct Draft {
    /// Its place in the list (None: a new one).
    at: Option<usize>,
    pub text: [String; 2],
    /// The field that has the keyboard.
    pub field: usize,
    pub wrong: Option<Wrong>,
}

pub struct SettingsApp {
    pub win: Window,
    sh: Rc<Shared>,
    theme: Theme,
    pub hits: Hits<Hit>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    gfx: Rc<Gfx>,
    /// Waiting for the new shortcut to be pressed.
    pub capturing: bool,
    pub note: Option<String>,
    scroll: f32,
    content_h: f32,
    view_h: f32,
    /// The list of languages is open.
    pub lang_open: bool,
    /// The line of that list the arrow keys are on.
    lang_sel: usize,
    pub draft: Option<Draft>,
    /// The field Windows' own is over, and where the two are.
    typed: Option<usize>,
    fields: [Rect; 2],
    /// The scroll bar is dragged: where in its thumb.
    drag: Option<f32>,
    /// The size of the interface it is drawn at.
    zoom: f32,
}

/// The language setting's choices: "system" (Plume's or Windows' language), then every language of Plume under its
/// own name.
pub fn lang_choices() -> Vec<(&'static str, &'static str)> {
    std::iter::once(("system", tr("System"))).chain(plume_ui::lang::ALL.iter().map(|l| (l.1, l.2))).collect()
}

/// Where the setting is in `lang_choices`: a code of Plume's languages, anything else is "system" (0).
pub fn lang_index(setting: &str) -> usize {
    plume_ui::lang::ALL.iter().position(|l| l.1 == setting).map_or(0, |i| i + 1)
}

/// Opens the settings window (or brings it forward).
pub fn open(gfx: &Rc<Gfx>, sh: &Rc<Shared>, activate: bool) {
    sh.found_again();
    sh.follow_suite();
    // (how many files are known, since when)
    sh.files.shown();
    if let Some(w) = sh.settings_win.get() {
        w.bring_to_front();
        return;
    }
    let theme = theme_for(&sh.set.borrow());
    let o = window::Options {
        title: tr("Plume Launcher settings").into(),
        size: (640.0, 760.0),
        min: (520.0, 460.0),
        dark: theme.dark,
        background: theme.bg,
        activate: activate && !sys::test_mode(),
        placement: None,
    };
    let (s, g) = (sh.clone(), gfx.clone());
    if let Ok(w) = window::create(gfx, o, move |win| {
        Box::new(SettingsApp {
            win,
            sh: s,
            theme,
            hits: Hits::default(),
            hover: None,
            pressed: None,
            gfx: g,
            capturing: false,
            note: None,
            scroll: 0.0,
            content_h: 0.0,
            view_h: 0.0,
            lang_open: false,
            lang_sel: 0,
            draft: None,
            typed: None,
            fields: [rect(0.0, 0.0, 0.0, 0.0); 2],
            drag: None,
            zoom: window::zoom(),
        })
    }) {
        sh.settings_win.set(Some(w));
        w.timer(TIMER, Some(1000));
    }
}

impl SettingsApp {
    /// The look, the size and the language chosen in Plume Suite have changed (`Shared::follow_suite`).
    pub fn new_look(&mut self, cx: &mut Cx) {
        self.theme = theme_for(&self.sh.set.borrow());
        self.win.set_dark(self.theme.dark);
        self.win.set_title(tr("Plume Launcher settings"));
        if self.zoom != window::zoom() {
            self.zoom = window::zoom();
            cx.after(|w| w.rezoom());
        }
        cx.repaint();
    }

    /// (the test socket)
    #[cfg(feature = "test-hook")]
    pub fn accent(&self) -> plume_ui::Color {
        self.theme.accent
    }

    fn popup(&self) -> Option<Window> {
        self.sh.popup.get()
    }

    fn st(&self, hit: Hit) -> St {
        St::of(&hit, self.hover.as_ref(), self.pressed.as_ref())
    }

    /// Row `i` of a card with a switch.
    #[allow(clippy::too_many_arguments)]
    fn toggle(&mut self, c: &mut Canvas, card: Rect, i: usize, label: &str, sub: &str, on: bool, name: &'static str) {
        let r = c.setting(card, i, ROW, label, sub, parts::TOGGLE_W);
        let hit = Hit::Toggle(name);
        c.toggle(r, label, self.st(hit).on(on), &hit);
        self.hits.add(r, hit);
    }

    /// Row `i` of a card with a few choices.
    #[allow(clippy::too_many_arguments)]
    fn choices(&mut self, c: &mut Canvas, card: Rect, i: usize, label: &str, labels: &[&str], cur: usize, name: &'static str) {
        let w = c.choices_w(labels);
        let r = c.setting(card, i, ROW, label, "", w).centered(w, parts::BTN_H);
        let ids: Vec<Hit> = (0..labels.len()).map(|k| Hit::Choice(name, k)).collect();
        let hot = ids.iter().position(|h| self.hover == Some(*h));
        for (q, id) in c.choices(r, labels, cur, hot, &ids).into_iter().zip(ids) {
            self.hits.add(q, id);
        }
    }

    /// Row `i` of a card with a button.
    #[allow(clippy::too_many_arguments)]
    fn button(&mut self, c: &mut Canvas, card: Rect, i: usize, (label, sub): (&str, &str), b: &Btn, on: bool, hit: Hit) {
        let w = c.btn_w(b);
        let r = c.setting(card, i, ROW, label, sub, w).centered(w, parts::BTN_H);
        c.btn(r, b, self.st(hit).on(on), &hit);
        self.hits.add(r, hit);
    }

    /// The open list of languages, over everything; a click beside it closes it.
    fn paint_lang_list(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(at) = self.hits.rect_of(|h| *h == Hit::LangOpen) else { return };
        let cur = lang_index(&self.sh.set.borrow().lang);
        let items: Vec<MenuItem> = lang_choices().into_iter().enumerate().map(|(i, l)| MenuItem { ticked: i == cur, ..MenuItem::new(l.1) }).collect();
        let ids: Vec<Hit> = (0..items.len()).map(Hit::Lang).collect();
        self.hits.add(rect(0.0, 0.0, w, h), Hit::LangClose);
        let mw = c.menu_size(&items).0;
        for (r, id) in c.menu(pt(at.right() - mw, at.bottom() + 4.0), (w, h), &items, Some(self.lang_sel), &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    /// The sites searched by a short name, and how to add one.
    fn paint_searches(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let t = self.theme.clone();
        let list = self.sh.set.borrow().searches.clone();
        let y = c.group_title(x, y, w, tr("Web shortcuts"));
        let card = c.rows_card(x, y, w, list.len() + 1, ROW);
        for (i, s) in list.iter().enumerate() {
            let kw = (c.text_width(&s.key, Font::SmallBold).ceil() + 16.0).min(170.0);
            let r = c.setting(card, i, ROW, &s.name, &s.url, kw + 88.0);
            let key = rect(r.x, r.y + r.h / 2.0 - 11.0, kw, 22.0);
            c.fill_round(key, 6.0, t.fill);
            c.stroke_round(key, 6.0, t.ring, 1.0);
            c.text(&s.key, key, Font::SmallBold, t.t2, Align::Center);
            for (k, icon, name, hit) in [(1.0, &icons::PENCIL, tr("Change"), Hit::EditSearch(i)), (0.0, &icons::CLOSE, tr("Remove"), Hit::RemoveSearch(i))] {
                let b = rect(r.right() - 32.0 - k * 38.0, r.y + r.h / 2.0 - 16.0, 32.0, 32.0);
                c.btn(b, &Btn::round(icon, name), self.st(hit), &hit);
                self.hits.add(b, hit);
            }
        }
        let b = Btn::new(tr("Add")).named(tr("Web shortcuts"));
        self.button(c, card, list.len(), (tr("“yt cats” searches YouTube for cats"), ""), &b, false, Hit::AddSearch);
        card.bottom() + 24.0
    }

    /// The sheet where a web shortcut is written.
    fn paint_draft(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(d) = &self.draft else { return };
        let (text, field, wrong) = (d.text.clone(), d.field, d.wrong);
        let t = self.theme.clone();
        self.hits.add(rect(0.0, TITLE_H, w, h - TITLE_H), Hit::Veil);
        let s = c.sheet(w, h, 460.0, 264.0, &Hit::Veil);
        let words = [
            if wrong == Some(Wrong::Key) { tr("Choose another short name: one word, not used yet") } else { tr("Short name") },
            tr("Address, with {q} where the words go"),
        ];
        let paper = if t.dark { plume_ui::Color::hex(0x2a2a2d) } else { plume_ui::Color::hex(0xfbfbfd) };
        for (i, words) in words.into_iter().enumerate() {
            let y = s.y + 22.0 + i as f32 * 80.0;
            let bad = wrong == Some([Wrong::Key, Wrong::Address][i]);
            let ink = if bad { parts::readable(t.orange, paper) } else { t.t2 };
            c.text(words, rect(s.x + 24.0, y, s.w - 48.0, 20.0), if bad { Font::SmallBold } else { Font::Small }, ink, Align::Left);
            let r = rect(s.x + 24.0, y + 24.0, if i == 0 { 160.0 } else { s.w - 48.0 }, 34.0);
            let hit = Hit::Field(i);
            c.field(r, words, field == i, self.st(hit), &hit);
            if field != i {
                let (words, ink) = if text[i].is_empty() { (EXAMPLE[i], t.t3) } else { (text[i].as_str(), t.t1) };
                c.text(words, rect(r.x + 13.0, r.y, r.w - 26.0, r.h), Font::Body, ink, Align::Left);
            }
            self.hits.add(r, hit);
            self.fields[i] = r;
        }
        let mut x = s.right() - 24.0;
        for (b, hit) in [(Btn::new(tr("Save")).primary(), Hit::Save), (Btn::new(tr("Cancel")), Hit::Cancel)] {
            let bw = c.btn_w(&b);
            let r = rect(x - bw, s.bottom() - 24.0 - parts::BTN_H, bw, parts::BTN_H);
            c.btn(r, &b, self.st(hit), &hit);
            self.hits.add(r, hit);
            x -= bw + 10.0;
        }
    }

    /// Windows' text field, over the field that has the keyboard.
    fn place_edit(&mut self) {
        let Some(d) = &self.draft else {
            if self.typed.take().is_some() {
                self.win.edit_hide();
            }
            return;
        };
        let r = self.fields[d.field];
        let inner = rect(r.x + 12.0, r.y + 7.0, r.w - 24.0, r.h - 14.0);
        if self.typed == Some(d.field) {
            return self.win.edit_place(inner);
        }
        let t = &self.theme;
        let paper = if t.dark { plume_ui::Color::hex(0x2a2a2d) } else { plume_ui::Color::hex(0xfbfbfd) };
        let style =
            EditStyle { fg: t.t1, bg: t.fill.over(paper), size: 13.0, select: None, placeholder: EXAMPLE[d.field].into(), password: false, multiline: false };
        self.win.edit_show(inner, &d.text[d.field], &style);
        self.typed = Some(d.field);
    }

    /// Keeps the web shortcut written, or says what is wrong in it.
    fn save_draft(&mut self) {
        let Some(d) = &mut self.draft else { return };
        let mut set = self.sh.set.borrow_mut();
        let same = |s: &Search| crate::rank::fold(&s.key) == crate::rank::fold(d.text[0].trim());
        let used = set.searches.iter().enumerate().any(|(i, s)| Some(i) != d.at && same(s));
        let new = if used { Err(Wrong::Key) } else { Search::new(&d.text[0], &d.text[1]) };
        match new {
            Ok(mut s) => {
                match d.at.and_then(|i| set.searches.get_mut(i)) {
                    Some(old) => {
                        if old.url == s.url {
                            s.name = std::mem::take(&mut old.name);
                        }
                        *old = s;
                    }
                    None => set.searches.push(s),
                }
                set.save();
                self.draft = None;
            }
            Err(wrong) => {
                d.wrong = Some(wrong);
                d.field = wrong as usize;
            }
        }
    }

    fn index_line(&self) -> String {
        let f = &self.sh.files;
        if !self.sh.set.borrow().files {
            return tr("Off: their names are not read nor kept").into();
        }
        if f.building.load(Ordering::Relaxed) {
            return tr("Indexing your folders…").into();
        }
        let n = f.count.load(Ordering::Relaxed);
        let built = f.built.load(Ordering::Relaxed);
        let ago = crate::rank::now().saturating_sub(built) / 60;
        let when = if built == 0 {
            String::new()
        } else if ago < 1 {
            tr("updated just now").into()
        } else if ago < 120 {
            fill(tr("updated {n} min ago"), &[&ago.to_string()])
        } else {
            fill(tr("updated {n} h ago"), &[&(ago / 60).to_string()])
        };
        let count = fill(tr("{n} items"), &[&n.to_string()]);
        if when.is_empty() { count } else { format!("{count}, {when}") }
    }

    fn paint_content(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let t = self.theme.clone();
        let set = self.sh.set.borrow().clone();
        let mut y = c.page_title(x, y, w, tr("Settings"), tr("What the search box looks in, and how it opens"));

        y = c.group_title(x, y, w, tr("Shortcut"));
        let card = c.rows_card(x, y, w, 1, ROW);
        let (sub, warn) = if self.capturing {
            (tr("Press the new shortcut, or Esc to cancel").to_string(), None)
        } else if let Some(n) = &self.note {
            (n.clone(), Some(t.orange))
        } else if !self.sh.hotkey_ok.get() {
            (tr("Another app already uses this shortcut: choose another one").to_string(), Some(t.red))
        } else {
            (tr("Opens the search box from anywhere").to_string(), None)
        };
        let label = if self.capturing { tr("Press keys…").to_string() } else { Hotkey::parse(&set.hotkey).map_or(set.hotkey.clone(), |h| h.shown()) };
        let title = tr("Open Plume Launcher");
        let b = Btn::new(&label).named(title);
        self.button(c, card, 0, (title, if warn.is_some() { "\u{a0}" } else { &sub }), &b, self.capturing, Hit::Hotkey);
        if let Some(col) = warn {
            // (what is wrong, in its colour, where the explanation was)
            let ink = parts::readable(col, t.card.over(t.bg));
            let keep = c.btn_w(&b) + 52.0;
            c.text(&sub, rect(card.x + 18.0, card.y + ROW / 2.0, card.w - keep, 18.0), Font::Small, ink, Align::Left);
        }
        y = card.bottom() + 24.0;

        y = c.group_title(x, y, w, tr("Search in"));
        let card = c.rows_card(x, y, w, 9, ROW);
        self.toggle(c, card, 0, tr("Apps"), tr("Start menu and Store apps"), set.apps, "apps");
        self.toggle(c, card, 1, tr("Open windows"), tr("Enter brings the window forward"), set.windows, "windows");
        let line = self.index_line();
        self.toggle(c, card, 2, tr("Files and folders"), &line, set.files, "files");
        self.toggle(c, card, 3, tr("Windows settings"), "", set.settings, "settings");
        self.toggle(c, card, 4, tr("Commands"), tr("Lock, sleep, restart, empty the Recycle Bin…"), set.commands, "commands");
        self.toggle(c, card, 5, tr("Calculator"), tr("Sums, percentages and units, like 15% of 80 or 5 km in mi"), set.calc, "calc");
        self.toggle(c, card, 6, tr("Web search"), tr("When nothing else matches, search the web"), set.web, "web");
        let engine = ENGINES.iter().position(|e| e.0 == set.engine).unwrap_or(0);
        self.choices(c, card, 7, tr("Search engine"), &ENGINES.map(|e| e.1), engine, "engine");
        let words = (tr("File index"), tr("Desktop, Documents, Downloads, Pictures, Music, Videos, OneDrive"));
        if set.files {
            self.button(c, card, 8, words, &Btn::new(tr("Rebuild")), false, Hit::Rebuild);
        } else {
            c.setting(card, 8, ROW, words.0, words.1, 0.0);
        }
        y = card.bottom() + 24.0;
        if set.web {
            y = self.paint_searches(c, x, y, w);
        }

        y = c.group_title(x, y, w, tr("General"));
        let card = c.rows_card(x, y, w, 4, ROW);
        let theme = ["system", "dark", "light"].iter().position(|t| *t == set.theme).unwrap_or(0);
        self.choices(c, card, 0, tr("Theme"), &[tr("System"), tr("Dark"), tr("Light")], theme, "theme");
        let lang = lang_choices()[lang_index(&set.lang)].1;
        let dw = c.drop_w(lang);
        let r = c.setting(card, 1, ROW, tr("Language"), "", dw).centered(dw, parts::BTN_H);
        c.drop(r, tr("Language"), lang, self.st(Hit::LangOpen).on(self.lang_open), &Hit::LangOpen);
        self.hits.add(r, Hit::LangOpen);
        self.toggle(c, card, 2, tr("Start with Windows"), tr("Runs in the background, with an icon near the clock"), sys::autostart(), "autostart");
        let n = self.sh.history.borrow().picked();
        let line = fill(tr("{n} results remembered, to put your picks first"), &[&n.to_string()]);
        self.button(c, card, 3, (tr("History"), &line), &Btn::new(tr("Clear")).tone(Tone::Plain), false, Hit::ClearHistory);
        y = card.bottom() + 16.0;
        c.text(&format!("Plume Launcher {}", plume_update::VERSION), rect(x, y, w, 20.0), Font::Small, t.t3, Align::Left);
        y + 20.0
    }

    fn start_capture(&mut self, cx: &mut Cx) {
        self.capturing = true;
        self.note = None;
        // the current shortcut must reach this window, not call the box
        if let Some(p) = self.popup() {
            sys::unregister_hotkey(p.hwnd);
        }
        cx.repaint();
    }

    fn end_capture(&mut self, new: Option<Hotkey>, cx: &mut Cx) {
        self.capturing = false;
        if let Some(h) = new {
            self.sh.set.borrow_mut().hotkey = h.label();
            self.sh.set.borrow().save();
        }
        let hk = Hotkey::parse(&self.sh.set.borrow().hotkey);
        if let (Some(p), Some(hk)) = (self.popup(), hk) {
            let ok = sys::test_mode() && std::env::var_os("PLUME_LAUNCHER_HOTKEY").is_none() || sys::register_hotkey(p.hwnd, &hk);
            self.sh.hotkey_ok.set(ok);
        }
        cx.repaint();
    }

    /// A key pressed while waiting for the new shortcut.
    pub fn capture_key(&mut self, vk: u16, ctrl: bool, alt: bool, shift: bool, cx: &mut Cx) {
        // modifiers alone: wait for the key
        if matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5) {
            return;
        }
        if vk == 0x1B {
            self.end_capture(None, cx);
            return;
        }
        let win = unsafe { GetKeyState(VK_LWIN.0 as i32) < 0 || GetKeyState(VK_RWIN.0 as i32) < 0 };
        let h = Hotkey { ctrl, alt, shift, win, vk: vk as u32 };
        // Ctrl+Alt+Q writes "@" on a German keyboard (AltGr+Q): as a shortcut it would take that letter from every program
        // (AltGr itself comes as Alt alone)
        let altgr = alt && !win && (ctrl || unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 });
        let written = if altgr { plume_ui::window::altgr_character(vk, shift) } else { None };
        if let Some(letter) = written {
            self.note = Some(fill(tr("These keys write “{c}” on your keyboard: try others."), &[&letter.to_string()]));
            cx.repaint();
        } else if h.valid() {
            self.end_capture(Some(h), cx);
        } else {
            // (an arrow, Home, the numeric pad: no modifier would help)
            let words = if h.held() { tr("This key cannot be used: try another one.") } else { tr("Add Ctrl, Alt or Win to the key") };
            self.note = Some(words.into());
            cx.repaint();
        }
    }

    pub fn click(&mut self, hit: Hit, cx: &mut Cx) {
        match hit {
            Hit::Close => self.win.close(),
            Hit::Min => self.win.minimize(),
            Hit::Max => self.win.toggle_maximize(),
            Hit::Hotkey => {
                if self.capturing {
                    self.end_capture(None, cx);
                } else {
                    self.start_capture(cx);
                }
            }
            Hit::Toggle("autostart") => {
                sys::set_autostart(!sys::autostart());
            }
            Hit::Toggle(name) => {
                {
                    let mut s = self.sh.set.borrow_mut();
                    let v = match name {
                        "apps" => &mut s.apps,
                        "files" => &mut s.files,
                        "settings" => &mut s.settings,
                        "calc" => &mut s.calc,
                        "windows" => &mut s.windows,
                        "commands" => &mut s.commands,
                        _ => &mut s.web,
                    };
                    *v = !*v;
                    s.save();
                }
                if name == "files" {
                    self.sh.files.set_on(self.sh.set.borrow().files);
                }
            }
            Hit::Choice(name, i) => {
                {
                    let mut s = self.sh.set.borrow_mut();
                    match name {
                        "engine" => s.engine = ENGINES[i.min(ENGINES.len() - 1)].0.into(),
                        _ => s.theme = ["system", "dark", "light"][i.min(2)].into(),
                    }
                    s.save();
                }
                if name == "theme" {
                    self.theme = theme_for(&self.sh.set.borrow());
                    self.win.set_dark(self.theme.dark);
                }
            }
            Hit::Scrollbar => {}
            Hit::Veil => cx.after(|w| w.edit_focus()),
            Hit::AddSearch => {
                if self.sh.set.borrow().searches.len() < MOST_SEARCHES {
                    self.draft = Some(Draft { at: None, text: Default::default(), field: 0, wrong: None });
                }
            }
            Hit::EditSearch(i) => {
                if let Some(s) = self.sh.set.borrow().searches.get(i) {
                    self.draft = Some(Draft { at: Some(i), text: [s.key.clone(), s.url.clone()], field: 0, wrong: None });
                }
            }
            Hit::RemoveSearch(i) => {
                let mut s = self.sh.set.borrow_mut();
                if i < s.searches.len() {
                    s.searches.remove(i);
                    s.save();
                }
            }
            Hit::Field(i) => {
                if let Some(d) = &mut self.draft {
                    d.field = i.min(1);
                }
                cx.after(|w| w.edit_focus());
            }
            Hit::Save => self.save_draft(),
            Hit::Cancel => self.draft = None,
            Hit::LangOpen => {
                self.lang_open = !self.lang_open;
                self.lang_sel = lang_index(&self.sh.set.borrow().lang);
            }
            Hit::LangClose => self.lang_open = false,
            Hit::Lang(i) => {
                self.lang_open = false;
                let list = lang_choices();
                {
                    let mut s = self.sh.set.borrow_mut();
                    s.lang = list[i.min(list.len() - 1)].0.into();
                    s.save();
                }
                i18n::set(&self.sh.set.borrow().lang);
                self.win.set_title(tr("Plume Launcher settings"));
            }
            Hit::Rebuild => self.sh.files.rebuild(),
            Hit::ClearHistory => {
                self.sh.history.borrow_mut().clear();
                self.sh.save_history();
            }
        }
        cx.repaint();
    }
}

impl Handler for SettingsApp {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let t = self.theme.clone();
        c.skin(&t);
        c.clear(t.bg);
        self.hits.clear();
        // the content, under the title bar
        let area = rect(0.0, TITLE_H, cx.w, cx.h - TITLE_H);
        self.view_h = area.h;
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
        c.clip(area);
        let w = (cx.w - 2.0 * PAGE_PAD).min(820.0);
        let x = ((cx.w - w) / 2.0).round();
        let top = area.y - self.scroll;
        let end = self.paint_content(c, x, top, w);
        self.content_h = end - top + 24.0;
        c.unclip();
        let mut st = self.st(Hit::Scrollbar);
        st.down |= self.drag.is_some();
        if let Some(r) = c.scroll_bar(area, self.content_h, self.scroll, st, &Hit::Scrollbar) {
            self.hits.add(r, Hit::Scrollbar);
        }
        if self.scroll > 0.5 {
            c.hline(0.0, TITLE_H, cx.w, t.sep);
        }
        let wic = self.gfx.wic.clone();
        c.app_name(16.0, cx.w - 200.0, "Plume Launcher", cx.active, 1, || png(&wic, LOGO));
        let ids = [Hit::Min, Hit::Max, Hit::Close];
        let hot = ids.iter().position(|h| self.hover == Some(*h) || self.pressed == Some(*h));
        for (r, id) in c.window_buttons(cx.w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
        if self.lang_open {
            self.paint_lang_list(c, cx.w, cx.h);
        }
        self.paint_draft(c, cx.w, cx.h);
        self.place_edit();
        #[cfg(feature = "test-hook")]
        crate::test_hook::shoot(c, true);
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::Key { vk, mods, .. } if self.capturing => {
                self.capture_key(vk, mods.ctrl, mods.alt, mods.shift, cx);
                cx.handled();
            }
            Event::Key { vk, .. } if self.lang_open => {
                let n = lang_choices().len();
                match vk {
                    0x26 => self.lang_sel = (self.lang_sel + n - 1) % n,
                    0x28 => self.lang_sel = (self.lang_sel + 1) % n,
                    0x0D | 0x20 => self.click(Hit::Lang(self.lang_sel), cx),
                    0x1B => self.lang_open = false,
                    _ => return,
                }
                cx.handled();
                cx.repaint();
            }
            Event::EditChanged(text) => {
                if let Some(d) = &mut self.draft {
                    d.text[d.field] = text;
                    d.wrong = None;
                }
                cx.repaint();
            }
            Event::EditKey { vk: vk @ (0x0D | 0x09), .. } if self.draft.as_ref().is_some_and(|d| vk == 0x09 || d.field == 0 && d.text[1].is_empty()) => {
                if let Some(d) = &mut self.draft {
                    d.field = 1 - d.field;
                }
                cx.handled();
                cx.repaint();
            }
            Event::EditKey { vk: 0x0D, .. } => {
                self.click(Hit::Save, cx);
                cx.handled();
            }
            Event::EditKey { vk: 0x1B, .. } | Event::Key { vk: 0x1B, .. } if self.draft.is_some() => {
                self.click(Hit::Cancel, cx);
                cx.handled();
            }
            Event::Key { vk: 0x1B, .. } => self.win.close(),
            Event::MouseMove { p, .. } if self.drag.is_some() => {
                self.drag_to(p.y);
                cx.repaint();
            }
            Event::MouseMove { p, .. } => {
                let h = self.hit_at(p);
                if h != self.hover {
                    if let Some(Hit::Lang(i)) = h {
                        self.lang_sel = i;
                    }
                    self.hover = h;
                    cx.repaint();
                }
            }
            Event::MouseLeave => {
                self.hover = None;
                self.pressed = None;
                cx.repaint();
            }
            Event::MouseDown { p, button: Button::Left, .. } => {
                if let Some(h) = self.hit_at(p) {
                    self.pressed = Some(h);
                    if h == Hit::Scrollbar {
                        let (y, th) = self.thumb();
                        self.drag = Some(if (y..y + th).contains(&p.y) { p.y - y } else { th / 2.0 });
                        self.drag_to(p.y);
                        cx.capture(true);
                    }
                    // the window's buttons act on release, like Windows'; the rest at once
                    if !matches!(h, Hit::Min | Hit::Max | Hit::Close) {
                        self.click(h, cx);
                    }
                    cx.repaint();
                }
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                let was = self.pressed.take();
                if self.drag.take().is_some() {
                    cx.capture(false);
                }
                if let Some(h) = was.filter(|h| matches!(h, Hit::Min | Hit::Max | Hit::Close))
                    && self.hit_at(p) == Some(h)
                {
                    self.click(h, cx);
                }
                cx.repaint();
            }
            Event::Wheel { .. } if self.draft.is_some() => {}
            Event::Wheel { dy, .. } => {
                self.lang_open = false;
                self.scroll -= dy * 60.0;
                cx.repaint();
            }
            Event::Active(on) => {
                if !on && self.capturing {
                    self.end_capture(None, cx);
                }
                cx.repaint();
            }
            Event::Timer(TIMER) | Event::Resized | Event::Scale => cx.repaint(),
            Event::SystemTheme => {
                self.theme = theme_for(&self.sh.set.borrow());
                cx.repaint();
            }
            Event::Close => {
                if self.capturing {
                    self.end_capture(None, cx);
                }
                self.sh.settings_win.set(None);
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
            Some(Hit::Min | Hit::Close) => Area::Control,
            _ => Area::Caption,
        }
    }

    fn cursor(&self, p: Pt) -> Cursor {
        if p.y >= TITLE_H && self.hits.at(p).is_some() { Cursor::Hand } else { Cursor::Arrow }
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

impl SettingsApp {
    fn max_scroll(&self) -> f32 {
        (self.content_h - self.view_h).max(0.0)
    }
    /// The scroll bar's thumb: its top and its height.
    fn thumb(&self) -> (f32, f32) {
        let th = (self.view_h * self.view_h / self.content_h.max(1.0)).max(36.0);
        (TITLE_H + (self.view_h - th) * self.scroll / self.max_scroll().max(1.0), th)
    }
    fn drag_to(&mut self, y: f32) {
        let th = self.thumb().1;
        self.scroll = ((y - TITLE_H - self.drag.unwrap_or(0.0)) / (self.view_h - th).max(1.0) * self.max_scroll()).clamp(0.0, self.max_scroll());
    }

    /// What is under the pointer: in the title bar only the window's buttons, below it the content.
    fn hit_at(&self, p: Pt) -> Option<Hit> {
        let h = self.hits.at(p).copied();
        if p.y < TITLE_H { h.filter(|h| matches!(h, Hit::Min | Hit::Max | Hit::Close)) } else { h }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plume_ui::lang::{ALL, Lang};

    #[test]
    fn every_language_is_offered() {
        let list = lang_choices();
        assert_eq!(list.len(), ALL.len() + 1);
        assert_eq!((list[0].0, lang_index("system")), ("system", 0));
        for (l, code, name) in ALL {
            assert_eq!(list[lang_index(code)], (code, name));
            // the code kept in the settings is the one `i18n::set` turns into that language
            assert_eq!(Lang::parse(list[lang_index(code)].0), Some(l));
        }
        for other in ["", "xx", "english", "auto"] {
            assert_eq!(lang_index(other), 0, "{other}");
        }
    }
}
