//! What is on the screen while it is recorded: the red frame around the area, the small bar with the time and its
//! buttons; and the count before a capture with a delay. None of them is in the picture or the video.

use crate::{
    area::{self, Px},
    draw::{self, ic},
    history,
    i18n::tr,
    msg::{self, Act, Msg},
    record::Ctl,
    screen::{self, Monitor},
    sys,
};
use plume_ui::{
    Align, Area, Btn, Button, Canvas, Color, Cursor, Cx, Event, Gfx, Handler, Hits, PaintCx, Pt, Role, St, Theme, icons, rect,
    window::{self, Popup, Window},
};
use std::{any::Any, rc::Rc, sync::Arc, time::Instant};
use windows::Win32::{Foundation::HWND, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

const TICK: usize = 1;
const EDGE: f32 = 3.0;

// ---- the frame ----

pub struct Frame {
    /// The recorded window: the frame follows it.
    follow: Option<isize>,
    at: Px,
    edge: i32,
    paused: bool,
}

/// A frame around `at` that lets the clicks through.
pub fn frame(gfx: &Rc<Gfx>, at: Px, follow: Option<isize>, scale: f32) -> Option<Window> {
    let edge = (EDGE * scale).round().max(2.0) as i32;
    let r = around(at, edge);
    let p = Popup {
        title: "Plume Snap".into(),
        at: (r.x, r.y, r.w, r.h),
        topmost: true,
        activate: false,
        dark: true,
        background: Color::hex(0xff3b30),
        round: false,
    };
    let win = window::create_popup(gfx, p, move |_| Box::new(Frame { follow, at, edge, paused: false })).ok()?;
    let hwnd = win.hwnd;
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | (WS_EX_LAYERED | WS_EX_TRANSPARENT).0 as isize);
        let _ = SetLayeredWindowAttributes(hwnd, Default::default(), 255, LWA_ALPHA);
    }
    hollow(hwnd, r, edge);
    sys::keep_out_of_captures(hwnd);
    sys::appear(hwnd, false);
    if follow.is_some() {
        win.timer(TICK, Some(60));
    }
    Some(win)
}

/// Outside the area; where the area touches the edge of the screens, Windows cuts it: the frame goes inside there.
fn around(at: Px, edge: i32) -> Px {
    let all = screen::bounds(&screen::monitors());
    Px { x: at.x - edge, y: at.y - edge, w: at.w + 2 * edge, h: at.h + 2 * edge }.intersect(&all)
}

/// Only the edge of the window is left: the middle is not there at all.
fn hollow(hwnd: HWND, r: Px, edge: i32) {
    unsafe {
        let full = CreateRectRgn(0, 0, r.w, r.h);
        let hole = CreateRectRgn(edge, edge, r.w - edge, r.h - edge);
        CombineRgn(Some(full), Some(full), Some(hole), RGN_DIFF);
        let _ = DeleteObject(hole.into());
        // (the window owns the region from then on)
        if SetWindowRgn(hwnd, Some(full), true) == 0 {
            let _ = DeleteObject(full.into());
        }
    }
}

impl Handler for Frame {
    fn paint(&mut self, c: &mut Canvas, _: &mut PaintCx) {
        c.clear(Color::hex(if self.paused { 0xffb340 } else { 0xff3b30 }));
    }
    fn event(&mut self, ev: Event, cx: &mut Cx) {
        if let Event::Timer(TICK) = ev
            && let Some(at) = self.follow.and_then(|h| screen::frame(HWND(h as _)))
            && at != self.at
            && !at.is_empty()
        {
            self.at = at;
            let r = around(at, self.edge);
            sys::place(cx.window.hwnd, r);
            hollow(cx.window.hwnd, r, self.edge);
            cx.repaint();
        }
    }
    fn area(&self, _: Pt) -> Area {
        Area::Control
    }
    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

// ---- the bar ----

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Pause,
    Stop,
    Discard,
}

pub struct Bar {
    ctl: Arc<Ctl>,
    theme: Theme,
    frame: Option<Window>,
    sound: [bool; 2],
    hits: Hits<Hit>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    held: Option<(i32, i32)>,
    /// Throwing it away was asked once: asked again, it goes.
    sure: Option<Instant>,
    shown: (u32, bool, bool),
}

const BAR: (f32, f32) = (268.0, 48.0);

pub fn bar(gfx: &Rc<Gfx>, theme: &Theme, ctl: Arc<Ctl>, at: Px, m: &Monitor, frame: Option<Window>, sound: [bool; 2]) -> Option<Window> {
    let k = m.scale * window::zoom();
    let (w, h) = ((BAR.0 * k).round() as i32, (BAR.1 * k).round() as i32);
    let (x, y) = area::beside(&at, w, h, (10.0 * k) as i32, &m.work);
    let p = Popup { title: tr("Recording").into(), at: (x, y, w, h), topmost: true, activate: false, dark: theme.dark, background: theme.solid, round: true };
    let t = theme.clone();
    let win = window::create_popup(gfx, p, move |_| {
        Box::new(Bar { ctl, theme: t, frame, sound, hits: Hits::default(), hover: None, pressed: None, held: None, sure: None, shown: (0, false, false) })
    })
    .ok()?;
    sys::keep_out_of_captures(win.hwnd);
    win.timer(TICK, Some(200));
    sys::appear(win.hwnd, false);
    Some(win)
}

impl Bar {
    fn act(&mut self, h: Hit, cx: &mut Cx) {
        match h {
            Hit::Pause => self.pause(),
            Hit::Stop => msg::post(Msg::Do(Act::Stop)),
            Hit::Discard if self.sure.is_some_and(|t| t.elapsed().as_secs() < 4) => msg::post(Msg::Do(Act::Discard)),
            Hit::Discard => self.sure = Some(Instant::now()),
        }
        cx.repaint();
    }

    pub fn pause(&mut self) {
        let on = !self.ctl.paused();
        self.ctl.pause(on);
        if let Some(f) = self.frame {
            f.with(|h, cx| {
                if let Some(f) = h.as_any().downcast_mut::<Frame>() {
                    f.paused = on;
                    cx.repaint();
                }
            });
        }
    }
}

impl Handler for Bar {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let t = self.theme.clone();
        c.skin(&t);
        c.clear(t.solid);
        self.hits.clear();
        let closing = self.ctl.closing.load(std::sync::atomic::Ordering::Relaxed);
        let paused = self.ctl.paused();
        let dot = rect(16.0, cx.h / 2.0 - 5.0, 10.0, 10.0);
        c.fill_round(dot, 5.0, if paused { t.orange } else { t.red });
        let words = if closing { tr("Finishing…").to_string() } else { history::length(self.ctl.seconds()) };
        draw::text(c, &words, rect(34.0, 0.0, if closing { 220.0 } else { 62.0 }, cx.h), 15.0, 650, t.t1, Align::Left);
        c.note(rect(34.0, 0.0, 62.0, cx.h), Role::Text, &format!("{} {words}", tr("Recording")), St::default(), &"time");
        if closing {
            return;
        }
        let mut x = 98.0;
        for (on, icon, name) in [(self.sound[0], &ic::SOUND, tr("Sound of the PC")), (self.sound[1], &ic::MIC, tr("Microphone"))] {
            if on {
                let r = rect(x, cx.h / 2.0 - 8.0, 16.0, 16.0);
                c.icon(icon, r, t.t2);
                c.note_tip(r, Role::Text, name, St::default(), &name);
                x += 22.0;
            }
        }
        let sure = self.sure.is_some_and(|t| t.elapsed().as_secs() < 4);
        let list = [
            (Hit::Pause, if paused { &ic::PLAY } else { &ic::PAUSE }, if paused { tr("Resume") } else { tr("Pause") }),
            (Hit::Stop, &ic::STOP, tr("Stop and save")),
            (Hit::Discard, &icons::TRASH, if sure { tr("Click again to throw it away") } else { tr("Throw away") }),
        ];
        for (i, (h, icon, name)) in list.into_iter().enumerate() {
            let r = rect(cx.w - 12.0 - (3 - i) as f32 * 38.0 + 4.0, cx.h / 2.0 - 16.0, 32.0, 32.0);
            let st = St::of(&h, self.hover.as_ref(), self.pressed.as_ref()).on(h == Hit::Discard && sure);
            let b = Btn::round(icon, name);
            c.btn(r, &if h == Hit::Stop || (h == Hit::Discard && sure) { b.tone(plume_ui::Tone::Danger) } else { b }, st, &h);
            self.hits.add(r, h);
        }
        c.stroke_round(rect(0.5, 0.5, cx.w - 1.0, cx.h - 1.0), 8.0, t.ring, 1.0);
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        let win = cx.window;
        match ev {
            Event::Timer(TICK) => {
                let closing = self.ctl.closing.load(std::sync::atomic::Ordering::Relaxed);
                let now = (self.ctl.seconds(), self.ctl.paused(), closing);
                if now != self.shown || self.sure.is_some_and(|t| t.elapsed().as_secs() >= 4) {
                    self.shown = now;
                    self.sure = self.sure.filter(|t| t.elapsed().as_secs() < 4);
                    cx.repaint();
                }
            }
            Event::MouseMove { p, .. } => {
                if let (Some((dx, dy)), Some(r)) = (self.held, sys::window_rect(win.hwnd)) {
                    let (x, y) = screen::cursor_pos();
                    sys::place(win.hwnd, Px { x: x - dx, y: y - dy, ..r });
                    return;
                }
                let h = self.hits.at(p).copied();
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
                if self.pressed.is_none() {
                    let (x, y) = screen::cursor_pos();
                    self.held = sys::window_rect(win.hwnd).map(|r| (x - r.x, y - r.y));
                    cx.capture(true);
                }
                cx.repaint();
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                cx.capture(false);
                self.held = None;
                if let Some(h) = self.pressed.take().filter(|h| self.hits.at(p) == Some(h)) {
                    self.act(h, cx);
                }
                cx.repaint();
            }
            _ => {}
        }
    }

    fn area(&self, _: Pt) -> Area {
        Area::Control
    }
    fn cursor(&self, p: Pt) -> Cursor {
        if self.hits.at(p).is_some() { Cursor::Hand } else { Cursor::SizeAll }
    }
    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

// ---- the count ----

pub struct Count {
    until: Instant,
    left: u32,
    end: Option<Box<dyn FnOnce(bool)>>,
}

/// Counts `secs` seconds in the middle of a screen, then says so (false: given up).
pub fn count(gfx: &Rc<Gfx>, m: &Monitor, secs: u32, end: impl FnOnce(bool) + 'static) -> Option<Window> {
    let side = (132.0 * m.scale * window::zoom()) as i32;
    let p = Popup {
        title: "Plume Snap".into(),
        at: (m.work.x + (m.work.w - side) / 2, m.work.y + (m.work.h - side) / 2, side, side),
        topmost: true,
        activate: false,
        dark: true,
        background: Color::hex(0x16171b),
        round: true,
    };
    let until = Instant::now() + std::time::Duration::from_secs(secs as u64);
    let win = window::create_popup(gfx, p, move |_| Box::new(Count { until, left: secs, end: Some(Box::new(end)) })).ok()?;
    win.timer(TICK, Some(50));
    sys::appear(win.hwnd, false);
    Some(win)
}

impl Handler for Count {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        c.clear(Color::hex(0x16171b));
        let r = rect(0.0, 0.0, cx.w, cx.h);
        draw::text(c, &self.left.to_string(), rect(0.0, 8.0, cx.w, cx.h - 34.0), 56.0, 700, Color::hex(0xffffff), Align::Center);
        draw::text(c, tr("Click to cancel"), rect(6.0, cx.h - 32.0, cx.w - 12.0, 18.0), 11.0, 500, Color::hexa(0xffffff, 0.7), Align::Center);
        c.note(r, Role::Button, &format!("{} — {}", self.left, tr("Click to cancel")), St::default(), &"count");
    }
    fn event(&mut self, ev: Event, cx: &mut Cx) {
        let done = match ev {
            Event::Timer(TICK) => {
                let left = self.until.saturating_duration_since(Instant::now());
                let n = left.as_secs_f32().ceil() as u32;
                if n != self.left && n > 0 {
                    self.left = n;
                    cx.repaint();
                }
                left.is_zero().then_some(true)
            }
            Event::MouseDown { .. } | Event::Key { vk: 0x1B, .. } => Some(false),
            _ => None,
        };
        if let Some(ok) = done
            && let Some(end) = self.end.take()
        {
            cx.timer(TICK, None);
            cx.after(move |w| {
                // (it leaves the screen before the picture is taken)
                sys::cloak(w.hwnd, true);
                w.close();
                end(ok);
            });
        }
    }
    fn area(&self, _: Pt) -> Area {
        Area::Control
    }
    fn cursor(&self, _: Pt) -> Cursor {
        Cursor::Hand
    }
    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}
