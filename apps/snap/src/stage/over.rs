//! The frozen screen: one window without a frame over each monitor, each in the scale of its own, all showing the same
//! [`Stage`]. The picture is taken first; the windows only show it, so nothing moves while one chooses.
//!
//! Speed is the point of this file: what can wait (the list of the windows on the screen) is done once it is shown.

use super::{Do, Shown, Stage, View};
use crate::{
    area::Px,
    board::{Board, bars::Hit},
    cli::{Goal, Pick},
    msg::{self, Msg, Shot},
    pic::Tile,
    screen::{self, Monitor},
    sys,
};
use plume_ui::{
    Area, Button, Canvas, Cursor, Cx, Event, Gfx, Handler, PaintCx, Pt, Theme, pt, rect,
    window::{self, Popup, Window},
};
use std::{any::Any, cell::RefCell, rc::Rc, sync::Arc, time::Instant};
use windows::Win32::{
    Foundation::LRESULT,
    Graphics::{Dwm::DwmFlush, Gdi::UpdateWindow},
    UI::WindowsAndMessaging::{SW_SHOW, SW_SHOWNOACTIVATE, ShowWindow, WM_DISPLAYCHANGE},
};

/// How to open it.
pub struct Open {
    pub goal: Goal,
    pub pick: Pick,
    /// This area, chosen already (the one of last time).
    pub area: Option<Px>,
    /// The pointer is part of the picture.
    pub pointer: bool,
    pub color: u32,
    /// In DIP.
    pub thick: f32,
    pub options: [bool; 3],
    pub actions: Vec<Hit>,
    pub form: String,
    pub hint: bool,
    pub theme: Theme,
    /// When the key was pressed.
    pub since: Instant,
}

struct Live {
    stage: Stage,
    windows: Vec<Window>,
    theme: Theme,
    /// The scale of the main screen: what a thickness in DIP is worth.
    scale: f32,
}

thread_local! {
    static LIVE: RefCell<Option<Rc<RefCell<Live>>>> = const { RefCell::new(None) };
    /// From the key to the frozen screen, last time, in milliseconds: pictures taken, windows made, all shown.
    pub static TIMES: RefCell<[f32; 3]> = const { RefCell::new([0.0; 3]) };
}

const CARET: usize = 1;

pub fn is_open() -> bool {
    LIVE.with(|l| l.borrow().is_some())
}

/// Lets go of the frozen screen.
pub fn close() {
    let Some(live) = LIVE.with(|l| l.borrow_mut().take()) else { return };
    let windows = live.borrow().windows.clone();
    for w in &windows {
        // (out of sight at once; destroying them takes a moment)
        sys::cloak(w.hwnd, true);
    }
    for w in windows {
        w.close();
    }
    let l = live.borrow();
    msg::post(Msg::Ended { ink: l.stage.board.color, thick: l.stage.board.thick / l.scale, options: l.stage.options });
}

/// Runs on the stage that is open.
#[cfg(feature = "test-hook")]
pub fn with<R>(f: impl FnOnce(&mut Stage) -> R) -> Option<R> {
    let live = LIVE.with(|l| l.borrow().clone())?;
    let mut l = live.try_borrow_mut().ok()?;
    Some(f(&mut l.stage))
}

#[cfg(feature = "test-hook")]
pub fn windows() -> Vec<Window> {
    LIVE.with(|l| l.borrow().clone()).map(|l| l.borrow().windows.clone()).unwrap_or_default()
}

/// Freezes the screen. False: Windows gave no picture (a secured screen).
pub fn open(gfx: &Rc<Gfx>, o: Open) -> bool {
    if is_open() {
        return true;
    }
    let ms = || o.since.elapsed().as_secs_f32() * 1000.0;
    let monitors = screen::monitors();
    // one thread per screen: reading a large one back takes the most
    let shots: Vec<_> = std::thread::scope(|s| {
        let all: Vec<_> = monitors
            .iter()
            .map(|m| {
                s.spawn(move || {
                    sys::go_first();
                    screen::grab(m, o.pointer)
                })
            })
            .collect();
        all.into_iter().map(|t| t.join().ok().flatten()).collect()
    });
    let grabbed = ms();
    let (screens, tiles): (Vec<Monitor>, Vec<Tile>) =
        monitors.iter().zip(shots).filter_map(|(m, p)| Some((*m, Tile { at: m.rect, pic: Arc::new(p?) }))).unzip();
    if screens.is_empty() {
        return false;
    }
    let scale = screens[0].scale;
    let board = Board::new(gfx.clone(), tiles, o.color, o.thick * scale);
    let mut stage = Stage::new(board, o.goal, screen::bounds(&screens), screens.iter().map(|m| m.rect).collect(), vec![]);
    stage.windows_only = o.pick == Pick::Window;
    stage.options = o.options;
    stage.actions = o.actions;
    stage.form = o.form;
    stage.hint = o.hint;
    let (cx, cy) = screen::cursor_pos();
    let here = screens.iter().position(|m| m.rect.contains(cx, cy)).unwrap_or(0);
    stage.point(here, (cx as f32, cy as f32));
    match o.pick {
        _ if o.area.is_some() => stage.choose(o.area.unwrap_or_default()),
        Pick::Screen => stage.choose(screens[here].rect),
        Pick::All => stage.choose(stage.bounds),
        _ => {}
    }
    let live = Rc::new(RefCell::new(Live { stage, windows: vec![], theme: o.theme, scale }));
    LIVE.with(|l| *l.borrow_mut() = Some(live.clone()));
    let mut made = vec![];
    for (i, m) in screens.iter().enumerate() {
        let p = Popup {
            title: "Plume Snap".into(),
            at: (m.rect.x, m.rect.y, m.rect.w, m.rect.h),
            topmost: true,
            activate: !sys::no_activate(),
            dark: true,
            background: plume_ui::Color::hex(0x000000),
            round: false,
        };
        let (l, rect) = (live.clone(), m.rect);
        if let Ok(w) = window::create_popup(gfx, p, move |_| Box::new(Over { i, rect, live: l, shown: Shown::default() })) {
            w.set_hook(Some(Rc::new(|msg, _, _| {
                // a screen was added, removed or turned: what is shown is no longer where it was
                (msg == WM_DISPLAYCHANGE).then(|| {
                    close();
                    LRESULT(0)
                })
            })));
            made.push(w);
        }
    }
    if made.is_empty() {
        LIVE.with(|l| l.borrow_mut().take());
        return false;
    }
    live.borrow_mut().windows = made.clone();
    // (a screen changed while they were being made: whoever closed the frozen screen then had no window to close, and
    // these would stay over everything)
    if !LIVE.with(|l| l.borrow().as_ref().is_some_and(|l| Rc::ptr_eq(l, &live))) {
        for w in made {
            w.close();
        }
        return true;
    }
    let ready = ms();
    for w in &made {
        unsafe {
            // drawn before it is seen: no black flash
            sys::cloak(w.hwnd, true);
            let _ = ShowWindow(w.hwnd, if sys::no_activate() { SW_SHOWNOACTIVATE } else { SW_SHOW });
            let _ = UpdateWindow(w.hwnd);
        }
    }
    for w in &made {
        sys::cloak(w.hwnd, false);
    }
    if !sys::no_activate()
        && let Some(w) = made.get(here).or(made.first())
    {
        w.bring_to_front();
    }
    unsafe {
        let _ = DwmFlush();
    }
    TIMES.with(|t| *t.borrow_mut() = [grabbed, ready, ms()]);
    // now the windows that can be chosen
    let wins = if o.goal == Goal::Color { vec![] } else { screen::windows() };
    if let Ok(mut l) = live.try_borrow_mut() {
        l.stage.wins = wins;
        let at = l.stage.pointer();
        l.stage.point(here, at);
    }
    for w in made {
        w.repaint();
    }
    true
}

struct Over {
    i: usize,
    rect: Px,
    live: Rc<RefCell<Live>>,
    shown: Shown,
}

impl Over {
    fn view(&self, scale: f32) -> View {
        let k = 1.0 / scale;
        View {
            i: self.i,
            from: (self.rect.x as f32, self.rect.y as f32),
            at: pt(0.0, 0.0),
            k,
            room: rect(0.0, 0.0, self.rect.w as f32 * k, self.rect.h as f32 * k),
            exact: true,
        }
    }
}

/// Every window shows the same stage: a change in one is seen in all.
fn repaint_all(l: &Live) {
    for w in &l.windows {
        w.repaint();
    }
}

impl Handler for Over {
    fn paint(&mut self, c: &mut Canvas, _cx: &mut PaintCx) {
        let v = self.view(c.scale());
        let Ok(mut l) = self.live.try_borrow_mut() else { return };
        let theme = l.theme.clone();
        c.skin(&theme);
        l.stage.paint(c, &v, &mut self.shown, &theme);
        if l.stage.recording {
            crate::record::get_ready();
        }
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        let v = self.view(cx.scale);
        let live = self.live.clone();
        let Ok(mut l) = live.try_borrow_mut() else { return };
        let s = &mut l.stage;
        let typing = s.board.typing.is_some();
        let mut changed = true;
        let mut ask = None;
        match ev {
            Event::MouseMove { p, mods } => changed = s.moved(&v, &self.shown, p, mods),
            Event::MouseDown { p, button, clicks, .. } => {
                ask = s.down(&v, &self.shown, p, button, clicks);
                cx.capture(button == Button::Left && ask.is_none());
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                cx.capture(false);
                ask = s.up(&v, &self.shown, p);
            }
            Event::MouseLeave => s.left(),
            Event::Wheel { dy, .. } => changed = s.wheel(&v, dy),
            Event::Key { vk, mods, .. } => {
                let (mine, a) = s.key(&v, vk, mods);
                ask = a;
                changed = mine;
                if mine {
                    cx.handled();
                }
            }
            Event::Char(ch) => changed = s.typed(ch),
            Event::Timer(CARET) => s.caret = !s.caret,
            Event::Close => ask = Some(Do::Close),
            _ => changed = false,
        }
        ask = ask.or(s.wants.take());
        if s.board.typing.is_some() != typing {
            s.caret = true;
            cx.timer(CARET, (!typing).then_some(530));
        }
        if changed {
            repaint_all(&l);
        }
        drop(l);
        if let Some(d) = ask {
            // (after the event: closing the windows destroys the one that is handling it)
            cx.after(move |_| perform(d));
        }
    }

    /// The whole window is the app's: no title bar, no border to pull.
    fn area(&self, _: Pt) -> Area {
        Area::Control
    }

    fn cursor(&self, p: Pt) -> Cursor {
        let Ok(l) = self.live.try_borrow() else { return Cursor::Cross };
        let scale = l.windows.get(self.i).map_or(1.0, |w| w.scale());
        l.stage.cursor(&self.view(scale), &self.shown, p)
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

/// The screen is let go, then the picture goes where it was asked.
pub fn perform(d: Do) {
    let Some(live) = LIVE.with(|l| l.borrow().clone()) else { return };
    if let Do::Color(rgb) = d {
        close();
        msg::post(Msg::Color(rgb));
        return;
    }
    let windows = live.borrow().windows.clone();
    for w in &windows {
        sys::cloak(w.hwnd, true);
    }
    {
        let mut l = live.borrow_mut();
        l.stage.board.end_typing();
        if let Some(area) = l.stage.area.filter(|_| d != Do::Close) {
            let (title, app) = l.stage.about();
            let window = l.stage.picked.and_then(|i| l.stage.wins.get(i)).map(|w| w.hwnd);
            // (what is recorded is the screen itself, not its frozen picture)
            let pic = if d == Do::Record { Default::default() } else { l.stage.board.export(area).map(Arc::new) };
            msg::post(match pic {
                None if d != Do::Record => Msg::Failed(msg::Fail::Picture),
                pic => Msg::Did(d, Shot { pic: pic.unwrap_or_default(), area, title, app, window, editor: None }),
            });
        }
    }
    close();
}

/// Tests: the buttons of the bars drawn in a window, and the middle of one of them.
#[cfg(feature = "test-hook")]
pub fn buttons(h: &mut dyn Handler) -> Vec<String> {
    h.as_any().downcast_mut::<Over>().map(|o| o.shown.hits.iter().map(|(_, id)| format!("{id:?}")).collect()).unwrap_or_default()
}
#[cfg(feature = "test-hook")]
pub fn button(h: &mut dyn Handler, want: &str) -> Option<Pt> {
    let o = h.as_any().downcast_mut::<Over>()?;
    let r = o.shown.hits.rect_of(|id| format!("{id:?}") == want)?;
    Some(pt(r.x + r.w / 2.0, r.y + r.h / 2.0))
}
