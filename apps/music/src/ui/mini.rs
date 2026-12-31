//! The mini player: a small window over the others with the song, its controls and its place, for when Plume Music itself
//! is out of the way. Three shapes, changed with a button or by pulling an edge: a strip, a card (with the line being
//! sung) and the big cover. It is a second window of the same thread, made when it opens and destroyed when it closes:
//! closed, it costs nothing. The main window tells it what to show (`App::mini_tick`, at the pace of its clock, and only
//! what changed is drawn again); what is pressed here goes back to the main window as a message.

use super::{
    App, Hit, draw,
    draw::ic,
    overlay,
    wave::{Inks, Masks},
    with_app,
};
use crate::{art, i18n::tr, library::clock, wave::Shape};
use plume_ui::{
    Align, Area, Btn, Button, Canvas, Color, Cursor, Cx, Event, Font, Frost, Gfx, Handler, Hits, Look, PaintCx, Pt, Rect, Role, Sender, St, Theme, Window,
    icons::Icon,
    parts, rect,
    window::{self, Popup},
};
use std::{any::Any, rc::Rc, time::Instant};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{
        Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect, MonitorFromWindow},
        Imaging::IWICImagingFactory,
    },
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};
use windows::core::HSTRING;

/// The edge that is pulled to resize (DIP), and the timer that takes a short message away.
const EDGE: f32 = 6.0;
const SAID: usize = 1;
/// The time a cover takes to give way to the next (seconds).
const FADE: f32 = 0.3;

/// The three shapes: the width each starts with, and how high it is for a width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Strip,
    Card,
    Cover,
}

impl Form {
    pub const ALL: [Form; 3] = [Form::Strip, Form::Card, Form::Cover];

    pub fn of(i: u8) -> Form {
        Form::ALL[(i as usize).min(2)]
    }

    fn next(self) -> Form {
        match self {
            Form::Strip => Form::Card,
            Form::Card => Form::Cover,
            Form::Cover => Form::Strip,
        }
    }

    /// The least, usual and greatest widths (DIP).
    fn widths(self) -> (f32, f32, f32) {
        match self {
            Form::Strip => (300.0, 372.0, 640.0),
            Form::Card => (300.0, 356.0, 560.0),
            Form::Cover => (220.0, 288.0, 520.0),
        }
    }

    fn height(self, w: f32) -> f32 {
        match self {
            Form::Strip => 64.0,
            Form::Card => 156.0,
            Form::Cover => (w + 116.0).round(),
        }
    }

    /// The shape meant by a window pulled to this size.
    fn pulled(w: f32, h: f32) -> Form {
        if h < 104.0 {
            Form::Strip
        } else if h < w * 0.5 + 116.0 {
            Form::Card
        } else {
            Form::Cover
        }
    }

    fn fit(self, w: f32) -> f32 {
        let (a, _, b) = self.widths();
        w.clamp(a, b).round()
    }
}

/// What the mini player shows of the main window.
#[derive(Clone)]
pub struct Shown {
    pub title: String,
    pub artist: String,
    pub cover: Option<String>,
    /// The cover is on this PC.
    pub here: bool,
    pub playing: bool,
    pub busy: bool,
    pub any: bool,
    /// None: there is nothing to like.
    pub liked: Option<bool>,
    pub line: Option<String>,
    /// The song has timed lyrics: the card keeps a place for the line being sung.
    pub timed: bool,
    pub pos: f64,
    pub dur: f64,
    pub shape: Option<(u64, Rc<Shape>)>,
    pub skin: Theme,
    pub colors: Vec<Color>,
    pub glass: bool,
    pub reduced: bool,
}

impl Shown {
    /// Nothing to draw again between the two, the place in the song aside.
    fn same(&self, o: &Shown) -> bool {
        (&self.title, &self.artist, &self.cover, self.here, self.playing, self.busy, self.any, self.liked, &self.line)
            == (&o.title, &o.artist, &o.cover, o.here, o.playing, o.busy, o.any, o.liked, &o.line)
            && self.timed == o.timed
            && self.shape.as_ref().map(|s| s.0) == o.shape.as_ref().map(|s| s.0)
            && (self.dur, self.glass, self.reduced) == (o.dur, o.glass, o.reduced)
            && self.colors == o.colors
            && (self.skin.dark, self.skin.accent, self.skin.bg) == (o.skin.dark, o.skin.accent, o.skin.bg)
    }

    fn part(&self) -> f32 {
        if self.dur > 0.0 { (self.pos / self.dur).clamp(0.0, 1.0) as f32 } else { 0.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    PlayPause,
    Prev,
    Next,
    Like,
    Seek,
    /// Another shape.
    Form,
    /// Back to Plume Music.
    Back,
}

/// What the main window is asked.
enum Ask {
    Do(Do),
    SeekTo(f64),
    SeekBy(f64),
    Volume(f32),
    /// The shape and the width (DIP), and where the window is (pixels).
    Placed(Form, f32, (i32, i32)),
    Lines(bool),
    Closed,
}

pub struct Mini {
    form: Form,
    now: Shown,
    /// The song drawn before, while its cover gives way, and since when.
    old: Option<(Option<String>, Instant)>,
    lines: bool,
    main: Sender,
    wic: IWICImagingFactory,
    hits: Hits<Do>,
    hover: Option<Do>,
    pressed: Option<Do>,
    mouse: Option<Pt>,
    /// The place held on the bar (0 to 1).
    held: Option<f32>,
    /// A short message in the artist's place (the volume).
    said: Option<String>,
    masks: Masks,
    images: Vec<u64>,
    w: f32,
    /// Tests: how many images were drawn, and where the next is written.
    paints: u64,
    #[cfg(feature = "test-hook")]
    pub shoot: Option<(std::path::PathBuf, Option<(u32, u32)>)>,
}

fn name_of(d: Do, s: &Shown) -> &'static str {
    match d {
        Do::PlayPause if s.playing => tr("Pause"),
        Do::PlayPause => tr("Play"),
        Do::Prev => tr("Previous"),
        Do::Next => tr("Next"),
        Do::Like => tr("Like"),
        Do::Seek => tr("Place in the song"),
        Do::Form => tr("Change the shape"),
        Do::Back => tr("Back to Plume Music"),
    }
}

fn window_rect(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    r
}

/// Gives the window the size of its shape, its corner nearest to the edge of the screen held still, inside the screen.
fn fit(hwnd: HWND, form: Form, w: f32, show: bool) {
    let r = window_rect(hwnd);
    let scale = Window { hwnd }.scale();
    let w = form.fit(w);
    let (pw, ph) = ((w * scale).round() as i32, (form.height(w) * scale).round() as i32);
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let there = GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool();
        let a = if there { mi.rcWork } else { r };
        // (in the right half of the screen it grows to the left, in the lower half upward)
        let x = if r.left + r.right > a.left + a.right { r.right - pw } else { r.left };
        let y = if r.top + r.bottom > a.top + a.bottom { r.bottom - ph } else { r.top };
        let (x, y) = if there { (x.min(a.right - pw).max(a.left), y.min(a.bottom - ph).max(a.top)) } else { (x, y) };
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | if show { SWP_SHOWWINDOW } else { SET_WINDOW_POS_FLAGS(0) };
        let _ = SetWindowPos(hwnd, None, x, y, pw, ph, flags);
    }
}

/// The edge of the window under a point of the screen, for Windows to pull it.
fn edge(hwnd: HWND, lp: LPARAM) -> Option<u32> {
    let (x, y) = ((lp.0 & 0xffff) as i16 as i32, ((lp.0 >> 16) & 0xffff) as i16 as i32);
    let r = window_rect(hwnd);
    let e = (EDGE * Window { hwnd }.scale()).round() as i32;
    let (l, t) = (x < r.left + e, y < r.top + e);
    let (ri, b) = (x >= r.right - e, y >= r.bottom - e);
    Some(match (l, t, ri, b) {
        (true, true, ..) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, _, true, true) => HTBOTTOMRIGHT,
        (true, ..) => HTLEFT,
        (_, true, ..) => HTTOP,
        (_, _, true, _) => HTRIGHT,
        (.., true) => HTBOTTOM,
        _ => return None,
    })
}

impl Mini {
    fn ask(&self, a: Ask) {
        self.main.send(move |h, cx| {
            if let Some(app) = with_app(h) {
                app.mini_asked(a, cx);
            }
        });
    }

    fn placed(&self, hwnd: HWND) {
        let r = window_rect(hwnd);
        self.ask(Ask::Placed(self.form, self.w, (r.left, r.top)));
    }

    /// News from the main window: drawn again only when something on screen changes.
    fn set(&mut self, s: Shown, cx: &mut Cx) {
        let moved = (s.part() - self.now.part()).abs() * self.w >= 0.75 || clock(s.pos) != clock(self.now.pos);
        if s.same(&self.now) && !moved {
            self.now.pos = s.pos;
            return;
        }
        if s.cover != self.now.cover && !s.reduced {
            self.old = Some((self.now.cover.clone(), Instant::now()));
        }
        self.now = s;
        cx.repaint();
    }

    fn form_to(&mut self, form: Form, w: f32, cx: &mut Cx) {
        self.form = form;
        self.w = form.fit(w);
        let (w, hwnd) = (self.w, cx.window.hwnd);
        cx.after(move |_| {
            fit(hwnd, form, w, false);
            Window { hwnd }.with(|h, _| {
                if let Some(m) = h.as_any().downcast_mut::<Mini>() {
                    m.placed(hwnd);
                }
            });
        });
        cx.repaint();
    }

    fn act(&mut self, d: Do, cx: &mut Cx) {
        match d {
            Do::Form => {
                let f = self.form.next();
                self.form_to(f, f.widths().1, cx);
            }
            Do::Seek => {}
            _ => self.ask(Ask::Do(d)),
        }
    }

    fn st(&self, d: Do) -> St {
        St::of(&d, self.hover.as_ref(), self.pressed.as_ref())
    }

    fn round(&mut self, c: &mut Canvas, icon: &Icon, r: Rect, d: Do) {
        c.btn(r, &Btn::round(icon, name_of(d, &self.now)), self.st(d), &d);
        self.hits.add(r, d);
    }

    fn full(&mut self, c: &mut Canvas, icon: &Icon, r: Rect, d: Do, ink: Color) {
        let st = self.st(d).off(!self.now.any);
        let k = c.ease_from(&d, 0, 0.0, st.hot as u8 as f32, 0.13);
        c.fill_round(r, r.h / 2.0, ink.fade(0.1 * k));
        let s = (r.h * 0.5).round();
        c.icon_fill(icon, r.centered(s, s), ink.fade(if st.off { 0.4 } else { 1.0 }));
        c.note_tip(r, Role::Button, name_of(d, &self.now), st, &d);
        self.hits.add(r, d);
    }

    fn play(&mut self, c: &mut Canvas, r: Rect, ink: Color, sign: Color) {
        let d = Do::PlayPause;
        let st = self.st(d);
        let k = c.ease_from(&d, 0, 0.0, st.hot as u8 as f32, 0.13);
        let q = r.inset(-1.5 * k);
        c.fill_round(q, q.h / 2.0, ink);
        let s = (r.w * 0.44).round();
        // (the song is on its way: the sign waits, half there; nothing turns in this window)
        c.icon_fill(if self.now.playing { &ic::PAUSE } else { &ic::PLAY }, r.centered(s, s), sign.fade(if self.now.busy { 0.45 } else { 1.0 }));
        c.note_tip(r, Role::Button, name_of(d, &self.now), st, &d);
        self.hits.add(r, d);
    }

    fn heart(&mut self, c: &mut Canvas, r: Rect) {
        let Some(on) = self.now.liked else { return };
        let accent = self.now.skin.accent;
        if !on {
            return self.round(c, &ic::HEART, r, Do::Like);
        }
        let st = self.st(Do::Like).on(true);
        let k = c.ease_from(&Do::Like, 0, 0.0, st.hot as u8 as f32, 0.13);
        c.fill_round(r, r.h / 2.0, accent.fade(0.12 * k));
        let s = (r.h * 0.5).round();
        c.icon_fill(&ic::HEART, r.centered(s, s), accent);
        c.note_tip(r, Role::Toggle, name_of(Do::Like, &self.now), st, &Do::Like);
        self.hits.add(r, Do::Like);
    }

    /// The cover (the one before under it while it gives way).
    fn cover(&mut self, c: &mut Canvas, r: Rect, radius: f32, px: u32) -> bool {
        let t = self.old.as_ref().map_or(FADE, |o| o.1.elapsed().as_secs_f32());
        let k = (t / FADE).clamp(0.0, 1.0);
        if k >= 1.0 {
            self.old = None;
        }
        let p = &self.now.skin;
        c.fill_round(r, radius, p.solid2);
        let s = (r.w * 0.36).min(56.0);
        c.icon(&ic::NOTE, r.centered(s, s), p.t3);
        let (old, new) = (self.old.as_ref().and_then(|o| o.0.clone()), self.now.cover.clone());
        for (src, seen) in [(old, 1.0), (new, k)] {
            let Some(path) = src.as_deref().and_then(art::cached) else { continue };
            let key = art::key(src.as_deref().unwrap_or_default()) ^ ((px as u64) << 48);
            if !self.images.contains(&key) {
                self.images.push(key);
                if self.images.len() > 3 {
                    c.forget_image(self.images.remove(0));
                }
            }
            let wic = self.wic.clone();
            draw::image_fill(c, key, r, radius, seen, || art::decode_file(&wic, &path, px));
        }
        k < 1.0
    }

    /// The place in the song: its shape (`high`), or a line. The time under the pointer is told at `times`.
    fn seek(&mut self, c: &mut Canvas, r: Rect, high: bool) {
        let v = self.held.unwrap_or_else(|| self.now.part());
        let p = self.now.skin.clone();
        let heard = parts::readable(p.accent, p.bg);
        let hot = self.hover == Some(Do::Seek) || self.held.is_some();
        let ahead = self.mouse.filter(|_| hot && self.held.is_none()).map(|m| ((m.x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0));
        let shape = self.now.shape.clone().filter(|_| high);
        let inks = Inks { rest: p.t1.fade(0.24), heard, ahead: p.t1.fade(0.5) };
        let drawn = shape.is_some_and(|(key, s)| self.masks.draw(c, key, &s, r, v, ahead, 1.0, &inks));
        if !drawn {
            let k = c.ease_from(&Do::Seek, 0, 0.0, hot as u8 as f32, 0.13);
            let h = 3.0 + 2.0 * k;
            let y = if high { r.y + (r.h - h) / 2.0 } else { r.bottom() - h };
            let round = if high { h / 2.0 } else { 0.0 };
            c.fill_round(rect(r.x, y, r.w, h), round, p.t1.fade(0.16));
            c.fill_round(rect(r.x, y, r.w * v, h), round, heard);
        }
        let said = format!("{} / {}", clock(self.now.pos), clock(self.now.dur));
        c.note_slider(r, name_of(Do::Seek, &self.now), &said, v, self.st(Do::Seek).off(!self.now.any), &Do::Seek);
        let last = c.noted().saturating_sub(1);
        c.arrange(last, |n| n.iter_mut().for_each(|n| n.tip = false));
        self.hits.add(r, Do::Seek);
    }

    /// The time to tell: the place held or under the pointer, else the song's.
    fn told(&self, r: Rect) -> f64 {
        match (self.held, self.mouse) {
            (Some(v), _) => v as f64 * self.now.dur,
            (None, Some(m)) if self.hover == Some(Do::Seek) => ((m.x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64 * self.now.dur,
            _ => self.now.pos,
        }
    }

    fn words(&self) -> (String, String) {
        let title = if self.now.title.is_empty() { tr("Nothing is playing").to_string() } else { self.now.title.clone() };
        (title, self.said.clone().unwrap_or_else(|| self.now.artist.clone()))
    }

    /// The colours of the cover behind everything, still.
    fn backdrop(&self, c: &mut Canvas, w: f32, h: f32) {
        let p = &self.now.skin;
        c.clear(p.bg);
        let list = &self.now.colors;
        let size = w.max(h);
        let at = [(0.08, 0.1, 0.8), (0.95, 0.0, 0.7), (0.6, 1.1, 0.75)];
        for (col, (x, y, r)) in list.iter().zip(at) {
            let col = if p.dark { col.mix(Color::hex(0), 0.2) } else { col.mix(Color::hex(0xffffff), 0.35) };
            draw::glow(c, w * x, h * y, size * r, col.fade(if p.dark { 0.5 } else { 0.42 }));
        }
    }

    /// Liquid glass on: a clear pane behind the controls, bending the colours (and the cover) under it.
    fn pane(&self, c: &mut Canvas, r: Rect, radius: f32) {
        let p = &self.now.skin;
        c.glass_source(&Frost { blur: 7.0, vibrance: 1.35, lift: if p.dark { 0.02 } else { 0.06 } });
        let tint = if p.dark { Color::hexa(0x101014, 0.16) } else { Color::hexa(0xffffff, 0.2) };
        c.glass(r, radius, &Look { tint, shadow: 0.5, ..Look::default() });
    }

    fn strip(&mut self, c: &mut Canvas, w: f32, h: f32) -> bool {
        let p = self.now.skin.clone();
        if self.now.glass {
            self.pane(c, rect(4.0, 4.0, w - 8.0, h - 8.0), 14.0);
        }
        let moving = self.cover(c, rect(10.0, 10.0, 44.0, 44.0), 8.0, 128);
        let y = (h - 32.0) / 2.0;
        let mut x = w - 12.0;
        for (icon, d) in [(&ic::EXPAND, Do::Back), (&ic::FORMS, Do::Form)] {
            x -= 28.0;
            self.round(c, icon, rect(x, y + 2.0, 28.0, 28.0), d);
        }
        x -= 38.0;
        self.full(c, &ic::NEXT, rect(x, y, 32.0, 32.0), Do::Next, p.t1);
        x -= 40.0;
        self.play(c, rect(x, (h - 36.0) / 2.0, 36.0, 36.0), p.t1, p.bg);
        x -= 36.0;
        self.full(c, &ic::PREV, rect(x, y, 32.0, 32.0), Do::Prev, p.t1);
        if w >= 430.0 && self.now.liked.is_some() {
            x -= 36.0;
            self.heart(c, rect(x, y, 32.0, 32.0));
        }
        let (title, artist) = self.words();
        let tw = (x - 8.0 - 64.0).max(0.0);
        c.text(&title, rect(64.0, 12.0, tw, 20.0), Font::BodyBold, p.t1, Align::Left);
        c.text(&artist, rect(64.0, 32.0, tw, 18.0), Font::Small, p.t2, Align::Left);
        self.seek(c, rect(0.0, h - 9.0, w, 9.0), false);
        moving
    }

    fn card(&mut self, c: &mut Canvas, w: f32, h: f32) -> bool {
        let p = self.now.skin.clone();
        if self.now.glass {
            self.pane(c, rect(5.0, 5.0, w - 10.0, h - 10.0), 16.0);
        }
        // (no line to come: the rest goes to the middle)
        let y = if self.lines && self.now.timed { 0.0 } else { 10.0 };
        let moving = self.cover(c, rect(14.0, y + 14.0, 72.0, 72.0), 10.0, 200);
        let x = 98.0;
        self.round(c, &ic::EXPAND, rect(w - 40.0, 12.0, 28.0, 28.0), Do::Back);
        self.round(c, &ic::FORMS, rect(w - 68.0, 12.0, 28.0, 28.0), Do::Form);
        let (title, artist) = self.words();
        c.text(&title, rect(x, y + 12.0, w - 72.0 - x, 20.0), Font::BodyBold, p.t1, Align::Left);
        c.text(&artist, rect(x, y + 31.0, w - 72.0 - x, 18.0), Font::Small, p.t2, Align::Left);
        self.full(c, &ic::PREV, rect(x - 7.0, y + 55.0, 32.0, 32.0), Do::Prev, p.t1);
        self.play(c, rect(x + 31.0, y + 53.0, 36.0, 36.0), p.t1, p.bg);
        self.full(c, &ic::NEXT, rect(x + 73.0, y + 55.0, 32.0, 32.0), Do::Next, p.t1);
        self.heart(c, rect(x + 111.0, y + 55.0, 32.0, 32.0));
        self.times(c, rect(14.0, y + 95.0, w - 28.0, 26.0));
        if let Some(l) = self.now.line.clone().filter(|_| self.lines) {
            c.text(&l, rect(14.0, 126.0, w - 28.0, 20.0), Font::BodyBold, p.t1, Align::Center);
        }
        moving
    }

    /// The place in the song between its two times.
    fn times(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.now.skin.clone();
        let bar = rect(r.x + 42.0, r.y, r.w - 84.0, r.h);
        let at = self.told(bar);
        c.text(&clock(at), rect(r.x, r.y, 36.0, r.h), Font::Small, p.t2, Align::Left);
        c.text(&clock(self.now.dur), rect(r.right() - 36.0, r.y, 36.0, r.h), Font::Small, p.t2, Align::Right);
        self.seek(c, bar, true);
    }

    fn big(&mut self, c: &mut Canvas, w: f32, h: f32) -> bool {
        let p = self.now.skin.clone();
        let moving = self.cover(c, rect(0.0, 0.0, w, w), 0.0, 720);
        let white = Color::hex(0xffffff);
        let line = self.now.line.clone().filter(|_| self.lines);
        // the two buttons over the cover: under the pointer, or the keyboard, only
        let over = self.mouse.is_some() || matches!(self.hover, Some(Do::Back | Do::Form));
        let k = c.ease_from(&"over", 0, 0.0, over as u8 as f32, 0.15);
        if k > 0.0 {
            c.gradient_v(rect(0.0, 0.0, w, 64.0), Color::hex(0).fade(0.5 * k), Color::hex(0).fade(0.0));
        }
        for (i, (icon, d)) in [(&ic::EXPAND, Do::Back), (&ic::FORMS, Do::Form)].into_iter().enumerate() {
            let r = rect(w - 42.0 - i as f32 * 34.0, 10.0, 32.0, 32.0);
            let st = self.st(d);
            c.fill_round(r, 16.0, white.fade(if st.hot { 0.22 * k } else { 0.0 }));
            c.icon(icon, r.centered(16.0, 16.0), white.fade(k));
            c.note_tip(r, Role::Button, name_of(d, &self.now), st, &d);
            self.hits.add(r, d);
        }
        if let Some(l) = &line {
            c.gradient_v(rect(0.0, w - 84.0, w, 84.0), Color::hex(0).fade(0.0), Color::hex(0).fade(0.66));
            // (two lines at the most, on the lowest)
            let high = c.text_height(l, w - 32.0, Font::BodyBold).min(40.0);
            c.clip(rect(0.0, w - 12.0 - high, w, high + 1.0));
            c.text_center(l, rect(16.0, w - 12.0 - high, w - 32.0, high), Font::BodyBold, white);
            c.unclip();
        }
        if self.now.glass {
            self.pane(c, rect(6.0, w - 4.0, w - 12.0, h - w - 2.0), 16.0);
        }
        let (title, artist) = self.words();
        let y = w + 8.0;
        let room = if self.now.liked.is_some() { 36.0 } else { 0.0 };
        c.text(&title, rect(16.0, y, w - 32.0 - room, 20.0), Font::BodyBold, p.t1, Align::Left);
        c.text(&artist, rect(16.0, y + 19.0, w - 32.0 - room, 18.0), Font::Small, p.t2, Align::Left);
        self.heart(c, rect(w - 46.0, y + 3.0, 32.0, 32.0));
        self.times(c, rect(16.0, y + 38.0, w - 32.0, 26.0));
        let m = w / 2.0;
        self.full(c, &ic::PREV, rect(m - 56.0, y + 67.0, 32.0, 32.0), Do::Prev, p.t1);
        self.play(c, rect(m - 17.0, y + 66.0, 34.0, 34.0), p.t1, p.bg);
        self.full(c, &ic::NEXT, rect(m + 24.0, y + 67.0, 32.0, 32.0), Do::Next, p.t1);
        moving
    }

    fn menu(&self, cx: &mut Cx) {
        let (form, lines, main) = (self.form, self.lines, self.main);
        cx.after(move |w| {
            let hwnd = w.hwnd;
            let Some(cmd) = menu(hwnd, form, lines) else { return };
            match cmd {
                1..=3 => {
                    w.with(|h, cx| {
                        if let Some(m) = h.as_any().downcast_mut::<Mini>() {
                            let f = Form::of(cmd as u8 - 1);
                            m.form_to(f, f.widths().1, cx);
                        }
                    });
                }
                4 => {
                    w.with(|h, cx| {
                        if let Some(m) = h.as_any().downcast_mut::<Mini>() {
                            m.lines = !m.lines;
                            m.ask(Ask::Lines(m.lines));
                            cx.repaint();
                        }
                    });
                }
                5 => {
                    main.send(|h, cx| {
                        if let Some(app) = with_app(h) {
                            app.mini_asked(Ask::Do(Do::Back), cx);
                        }
                    });
                }
                _ => w.close(),
            }
        });
    }

    fn key(&mut self, vk: u16, mods: plume_ui::Mods, cx: &mut Cx) {
        match (vk, mods.ctrl, mods.shift) {
            (0x20, false, _) | (0xB3, ..) => self.ask(Ask::Do(Do::PlayPause)),
            (0x27, true, _) | (0xB0, ..) => self.ask(Ask::Do(Do::Next)),
            (0x25, true, _) | (0xB1, ..) => self.ask(Ask::Do(Do::Prev)),
            (0x27, false, true) => self.ask(Ask::SeekBy(10.0)),
            (0x25, false, true) => self.ask(Ask::SeekBy(-10.0)),
            (0x26, true, _) => self.ask(Ask::Volume(0.05)),
            (0x28, true, _) => self.ask(Ask::Volume(-0.05)),
            (0x4C, false, false) => self.ask(Ask::Do(Do::Like)),
            // Ctrl+M opened it, and closes it; M: another shape
            (0x4D, true, _) | (0x1B, ..) => self.ask(Ask::Do(Do::Back)),
            (0x4D, false, false) => self.act(Do::Form, cx),
            (0x5D, ..) | (0x79, false, true) => self.menu(cx),
            _ => return,
        }
        cx.handled();
    }

    #[cfg(feature = "test-hook")]
    pub fn state(&self, hwnd: HWND) -> serde_json::Value {
        let r = window_rect(hwnd);
        serde_json::json!({
            "form": format!("{:?}", self.form), "w": self.w, "rect": [r.left, r.top, r.right - r.left, r.bottom - r.top], "scale": Window { hwnd }.scale(),
            "title": self.now.title, "artist": self.words().1, "line": self.now.line, "lines": self.lines, "playing": self.now.playing,
            "pos": self.now.pos, "dur": self.now.dur, "liked": self.now.liked, "shape": self.now.shape.is_some(), "here": self.now.here,
            "paints": self.paints, "visible": unsafe { IsWindowVisible(hwnd) }.as_bool(), "glass": self.now.glass, "dark": self.now.skin.dark,
            "topmost": unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } & WS_EX_TOPMOST.0 as isize != 0,
            "hits": self.hits.iter().map(|(r, d)| serde_json::json!([format!("{d:?}"), r.x, r.y, r.w, r.h])).collect::<Vec<_>>(),
            "shot": self.shoot.as_ref().and_then(|s| s.1),
        })
    }

    #[cfg(feature = "test-hook")]
    pub fn target(&self, name: &str) -> Option<Rect> {
        self.hits.rect_of(|d| format!("{d:?}") == name)
    }
}

/// The menu of the right button, drawn by Windows.
fn menu(hwnd: HWND, form: Form, lines: bool) -> Option<u32> {
    // SAFETY: a menu made, shown and destroyed here, on the window's thread
    unsafe {
        let m = CreatePopupMenu().ok()?;
        let tick = |on: bool| if on { MF_STRING | MF_CHECKED } else { MF_STRING };
        for (i, name) in [tr("Strip"), tr("Card"), tr("Big cover")].into_iter().enumerate() {
            let _ = AppendMenuW(m, tick(form as usize == i), i + 1, &HSTRING::from(name));
        }
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(m, tick(lines), 4, &HSTRING::from(tr("Show the line being sung")));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(m, MF_STRING, 5, &HSTRING::from(tr("Back to Plume Music")));
        let _ = AppendMenuW(m, MF_STRING, 6, &HSTRING::from(tr("Close the mini player")));
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // (asked with the keyboard: in the window, not where the pointer happens to be)
        let r = window_rect(hwnd);
        if !(r.left..r.right).contains(&p.x) || !(r.top..r.bottom).contains(&p.y) {
            p = POINT { x: r.left + 20, y: r.top + 20 };
        }
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, Some(0), hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m);
        (cmd.0 > 0).then_some(cmd.0 as u32)
    }
}

impl Handler for Mini {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.paints += 1;
        self.hits.clear();
        let skin = self.now.skin.clone();
        c.skin(&skin);
        let (w, h) = (cx.w, cx.h);
        self.backdrop(c, w, h);
        // (while an edge is pulled, the shape it will have once let go)
        let moving = match self.form {
            Form::Strip => self.strip(c, w, h),
            Form::Card => self.card(c, w, h),
            Form::Cover => self.big(c, w, h),
        };
        cx.animate |= moving;
        #[cfg(feature = "test-hook")]
        if let Some((path, size @ None)) = &mut self.shoot
            && !moving
            && let Some((w, h, px)) = c.picture()
            && std::fs::write(path, &px).is_ok()
        {
            *size = Some((w, h));
        }
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::MouseMove { p, .. } => {
                let entered = self.mouse.replace(p).is_none();
                if self.held.is_some() {
                    if let Some(r) = self.hits.rect_of(|d| *d == Do::Seek) {
                        self.held = Some(((p.x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0));
                    }
                    cx.repaint();
                    return;
                }
                let h = self.hits.at(p).copied();
                if entered || h != self.hover || h == Some(Do::Seek) {
                    self.hover = h;
                    cx.repaint();
                }
            }
            Event::MouseLeave => {
                (self.mouse, self.hover) = (None, None);
                cx.repaint();
            }
            Event::MouseDown { p, button: Button::Left, .. } => {
                self.pressed = self.hits.at(p).copied();
                if self.pressed == Some(Do::Seek)
                    && self.now.any
                    && self.now.dur > 0.0
                    && let Some(r) = self.hits.rect_of(|d| *d == Do::Seek)
                {
                    self.held = Some(((p.x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0));
                }
                cx.capture(true);
                cx.repaint();
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                cx.capture(false);
                let pressed = self.pressed.take();
                if let Some(v) = self.held.take() {
                    let t = v as f64 * self.now.dur;
                    // (there at once, not at the main window's next word)
                    self.now.pos = t;
                    self.ask(Ask::SeekTo(t));
                } else if let Some(d) = pressed
                    && self.hits.at(p) == Some(&d)
                {
                    self.act(d, cx);
                }
                cx.repaint();
            }
            Event::MouseUp { button: Button::Right, .. } => self.menu(cx),
            Event::Wheel { dy, .. } => self.ask(Ask::Volume(dy * 0.05)),
            Event::Key { vk, mods, .. } => self.key(vk, mods, cx),
            Event::Timer(SAID) => {
                cx.timer(SAID, None);
                self.said = None;
                cx.repaint();
            }
            Event::Close => {
                self.placed(cx.window.hwnd);
                self.ask(Ask::Closed);
            }
            Event::Resized | Event::Scale | Event::Active(_) => cx.repaint(),
            _ => {}
        }
    }

    fn drag_lost(&mut self, cx: &mut Cx) {
        (self.held, self.pressed) = (None, None);
        cx.repaint();
    }

    /// Everywhere but on the controls, the window is moved.
    fn area(&self, p: Pt) -> Area {
        if self.hits.at(p).is_some() { Area::Client } else { Area::Caption }
    }

    fn cursor(&self, p: Pt) -> Cursor {
        if self.hits.at(p).is_some() { Cursor::Hand } else { Cursor::Arrow }
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

/// The window's messages the kit leaves: the edges to pull, the shape they give, the end of a move, a double click.
fn hook(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    let mini = |f: &mut dyn FnMut(&mut Mini, &mut Cx)| {
        Window { hwnd }.with(|h, cx| {
            if let Some(m) = h.as_any().downcast_mut::<Mini>() {
                f(m, cx);
            }
        });
    };
    match msg {
        WM_NCHITTEST => edge(hwnd, lp).map(|e| LRESULT(e as isize)),
        WM_GETMINMAXINFO => {
            let s = Window { hwnd }.scale();
            // SAFETY: Windows gives a MINMAXINFO with this message
            let info = unsafe { &mut *(lp.0 as *mut MINMAXINFO) };
            let px = |w: f32, h: f32| POINT { x: (w * s).round() as i32, y: (h * s).round() as i32 };
            info.ptMinTrackSize = px(Form::Cover.widths().0, Form::Strip.height(0.0));
            let most = Form::Cover.widths().2;
            info.ptMaxTrackSize = px(Form::Strip.widths().2, Form::Cover.height(most));
            Some(LRESULT(0))
        }
        // an edge is pulled: the shape follows the size
        WM_SIZING => {
            // SAFETY: Windows gives the rectangle with this message
            let r = unsafe { *(lp.0 as *const RECT) };
            let s = Window { hwnd }.scale().max(0.1);
            let (w, h) = ((r.right - r.left) as f32 / s, (r.bottom - r.top) as f32 / s);
            mini(&mut |m, _| (m.form, m.w) = (Form::pulled(w, h), w));
            None
        }
        WM_EXITSIZEMOVE => {
            mini(&mut |m, cx| {
                let (f, w) = (m.form, m.w);
                m.form_to(f, w, cx);
            });
            None
        }
        WM_NCLBUTTONDBLCLK if wp.0 == HTCAPTION as usize => {
            mini(&mut |m, _| m.ask(Ask::Do(Do::Back)));
            Some(LRESULT(0))
        }
        WM_NCRBUTTONUP => {
            mini(&mut |m, cx| m.menu(cx));
            Some(LRESULT(0))
        }
        // (over the part that moves the window, the pointer is on the window all the same: the buttons of the big cover show)
        WM_NCMOUSEMOVE => {
            mini(&mut |m, cx| {
                if m.mouse.is_none() || m.hover.is_some() {
                    m.mouse = Some(Pt { x: -1.0, y: -1.0 });
                    m.hover = None;
                    cx.repaint();
                }
            });
            None
        }
        _ => None,
    }
}

impl App {
    /// The mini player is open.
    pub fn mini_on(&self) -> bool {
        self.mini.is_some()
    }

    /// The button, Ctrl+M: opened (Plume Music goes down to the taskbar), or closed.
    pub fn mini_toggle(&mut self, cx: &mut Cx) {
        match self.mini {
            Some(_) => self.mini_close(cx),
            None => self.mini_open(cx),
        }
    }

    pub fn mini_open(&mut self, cx: &mut Cx) {
        if self.mini.is_some() {
            return;
        }
        if self.full.is_some() {
            self.set_fullscreen(false);
        }
        let form = Form::of(self.set.mini_form);
        let w = form.fit(if self.set.mini_w > 0.0 { self.set.mini_w } else { form.widths().1 });
        let quiet = std::env::var_os("PLUME_MUSIC_NOACTIVATE").is_some();
        let (at, kept) = self.mini_place(form, w);
        let p = Popup { title: tr("Mini player").to_string(), at, topmost: true, activate: !quiet, dark: self.pal.dark, background: self.pal.bg, round: true };
        let now = self.mini_shown();
        let (main, wic, lines) = (self.win.sender(), self.wic.clone(), self.set.mini_lines);
        let gfx: Rc<Gfx> = self.gfx.clone();
        let made = window::create_popup(&gfx, p, move |_| {
            Box::new(Mini {
                form,
                now,
                old: None,
                lines,
                main,
                wic,
                hits: Hits::default(),
                hover: None,
                pressed: None,
                mouse: None,
                held: None,
                said: None,
                masks: Masks::default(),
                images: Vec::new(),
                w,
                paints: 0,
                #[cfg(feature = "test-hook")]
                shoot: None,
            })
        });
        let Ok(win) = made else { return };
        let hwnd = win.hwnd;
        win.set_hook(Some(Rc::new(move |m, wp, lp| hook(hwnd, m, wp, lp))));
        self.mini = Some(win);
        self.note(format!("mini open {form:?} kept {kept}"));
        let main = self.win;
        // (out of this event: showing a window sends messages to this one)
        cx.after(move |_| {
            // (its size again: made on another screen than the main window's, its scale is that screen's)
            fit(hwnd, form, w, false);
            unsafe {
                let _ = ShowWindow(hwnd, if quiet { SW_SHOWNOACTIVATE } else { SW_SHOWNORMAL });
            }
            // (near the clock, serving the phone, it stays out of sight)
            if unsafe { IsWindowVisible(main.hwnd) }.as_bool() {
                main.minimize();
            }
            if !quiet {
                unsafe {
                    let _ = SetForegroundWindow(hwnd);
                }
            }
        });
        self.hover = None;
        cx.repaint();
    }

    pub fn mini_close(&mut self, cx: &mut Cx) {
        if let Some(w) = self.mini.take() {
            w.close();
        }
        cx.repaint();
    }

    /// Where it goes, in pixels: where it was left, when a screen still shows it there; else the lower right corner of the
    /// screen Plume Music is on.
    fn mini_place(&self, form: Form, w: f32) -> ((i32, i32, i32, i32), bool) {
        // SAFETY: only questions to Windows about this window's screen
        let (scale, area) = unsafe {
            let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let there = GetMonitorInfoW(MonitorFromWindow(self.win.hwnd, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool();
            let area = if there { mi.rcWork } else { RECT { left: 0, top: 0, right: 1280, bottom: 720 } };
            (GetDpiForWindow(self.win.hwnd).max(96) as f32 / 96.0 * window::zoom(), area)
        };
        let (pw, ph) = ((w * scale).round() as i32, (form.height(w) * scale).round() as i32);
        match self.set.mini_at.filter(|a| overlay::on_a_screen([a[0], a[1], pw, ph])) {
            Some([x, y]) => ((x, y, pw, ph), true),
            None => {
                let gap = (18.0 * scale) as i32;
                ((area.right - pw - gap, area.bottom - ph - gap, pw, ph), false)
            }
        }
    }

    /// Its button in the player bar and in "Now playing".
    pub fn mini_btn(&mut self, c: &mut Canvas, r: Rect) {
        let on = self.mini_on();
        self.icon_btn(c, &ic::MINI, r, Hit::Mini, on);
    }

    /// What the mini player shows now.
    fn mini_shown(&mut self) -> Shown {
        let t = self.current().cloned();
        let cover = t.as_ref().and_then(art::source);
        let here = cover.as_deref().is_some_and(|s| art::cached(s).is_some());
        if let Some(s) = &cover {
            if here {
                self.ensure_palette(s);
            } else {
                self.request_cover(s);
            }
        }
        let (pos, dur) = self.shown_position();
        let mut colors = cover.as_deref().and_then(|s| self.palette_of(s)).unwrap_or_default();
        colors.truncate(3);
        if colors.is_empty() {
            colors.push(self.pal.accent);
        }
        Shown {
            title: t.as_ref().map(|t| t.title.clone()).unwrap_or_default(),
            artist: t.as_ref().map(|t| t.artist.clone()).unwrap_or_default(),
            liked: t.as_ref().filter(|t| !crate::jam::bridge::only_named(&t.key)).map(|t| t.liked),
            cover,
            here,
            playing: self.st.playing,
            busy: self.loading.is_some() || self.st.buffering,
            any: !self.queue.is_empty(),
            line: self.line_at(pos),
            timed: self.timed_lyrics(),
            pos,
            dur,
            shape: self.shape_now(),
            skin: self.pal.skin.clone(),
            colors,
            glass: self.set.glass,
            reduced: self.reduced(),
        }
    }

    /// The main window's clock: the mini player is told what changed.
    pub fn mini_tick(&mut self) {
        let Some(win) = self.mini else { return };
        let s = self.mini_shown();
        let dark = s.skin.dark;
        win.with(|h, cx| {
            if let Some(m) = h.as_any().downcast_mut::<Mini>() {
                if m.now.skin.dark != dark {
                    cx.after(move |w| w.set_dark(dark));
                }
                m.set(s, cx);
            }
        });
    }

    fn mini_asked(&mut self, a: Ask, cx: &mut Cx) {
        match a {
            Ask::Do(Do::PlayPause) => self.toggle_play(cx),
            Ask::Do(Do::Prev) => self.skip(-1, cx),
            Ask::Do(Do::Next) => self.skip(1, cx),
            Ask::Do(Do::Like) => {
                if let Some(k) = self.current().map(|t| t.key.clone()) {
                    self.toggle_like(&k, cx);
                }
            }
            Ask::Do(Do::Back) => {
                self.mini_close(cx);
                let (sender, quiet) = (self.win.sender(), std::env::var_os("PLUME_MUSIC_NOACTIVATE").is_some());
                cx.after(move |w| {
                    if super::phone_tray::IN_TRAY.load(std::sync::atomic::Ordering::SeqCst) {
                        super::phone_tray::act(w.hwnd, super::phone_tray::MENU_OPEN, &sender);
                    } else if quiet {
                        unsafe {
                            let _ = ShowWindow(w.hwnd, SW_SHOWNOACTIVATE);
                        }
                    } else {
                        w.bring_to_front();
                    }
                });
            }
            Ask::Do(Do::Seek | Do::Form) => {}
            Ask::SeekTo(t) => self.seek_to(t),
            Ask::SeekBy(d) => self.seek_by(d),
            Ask::Volume(d) => {
                self.change_volume(d);
                let said = format!("{} {:.0} %", tr("Volume"), self.set.volume * 100.0);
                if let Some(w) = self.mini {
                    w.with(|h, cx| {
                        if let Some(m) = h.as_any().downcast_mut::<Mini>() {
                            m.said = Some(said);
                            cx.timer(SAID, Some(1200));
                            cx.repaint();
                        }
                    });
                }
            }
            Ask::Placed(form, w, (x, y)) => {
                (self.set.mini_form, self.set.mini_w, self.set.mini_at) = (form as u8, w, Some([x, y]));
                self.set.save();
            }
            Ask::Lines(on) => {
                self.set.mini_lines = on;
                self.set.save();
            }
            Ask::Closed => {
                self.mini = None;
                // (near the clock, serving the phone: next to no work again)
                if super::phone_tray::IN_TRAY.load(std::sync::atomic::Ordering::SeqCst) {
                    if self.st.playing {
                        self.toggle_play(cx);
                    }
                    self.win.timer(super::TICK, Some(2000));
                }
                cx.repaint();
            }
        }
        self.mini_tick();
        cx.repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_pulled_gives_the_shape_meant() {
        for f in Form::ALL {
            let (a, b, c) = f.widths();
            // each shape at its own sizes is itself, so that letting go changes nothing
            for w in [a, b, c] {
                assert_eq!(Form::pulled(w, f.height(w)), f, "{f:?} {w}");
                assert_eq!(f.fit(w), w);
            }
            assert_eq!((f.fit(1.0), f.fit(5000.0)), (a, c));
            assert_eq!(Form::of(f as u8), f);
        }
        assert_eq!(Form::of(200), Form::Cover, "a settings file changed by hand");
        assert_eq!(Form::ALL.map(Form::next), [Form::Card, Form::Cover, Form::Strip]);
    }
}
