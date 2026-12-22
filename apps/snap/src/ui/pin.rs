//! A capture pinned on top of the other windows: it is moved by dragging it, resized with the wheel, made see-through
//! with Ctrl and the wheel, closed with Esc.

use crate::{
    area::Px,
    i18n::tr,
    msg::{self, Msg, Shot},
    pic::{self, Gpu},
    screen,
    stage::Do,
    sys,
};
use plume_ui::{
    Area, Button, Canvas, Color, Cursor, Cx, Event, Gfx, Handler, PaintCx, Pt, Role, St, rect,
    window::{self, Popup, Window},
};
use std::{any::Any, rc::Rc};
use windows::Win32::{Foundation::COLORREF, UI::WindowsAndMessaging::*};

pub struct Pin {
    shot: Shot,
    /// Size on the screen, in hundredths of the picture's.
    zoom: i32,
    /// 30 to 100.
    seen: i32,
    gpu: Gpu,
    /// Where the pointer was in the window when it was pressed, in pixels.
    held: Option<(i32, i32)>,
    active: bool,
}

const LEAST: i32 = 48;

/// Pins a picture where it was captured, or in the middle of the screen the pointer is on.
pub fn open(gfx: &Rc<Gfx>, shot: Shot) -> Option<Window> {
    let monitors = screen::monitors();
    let (w, h) = (shot.pic.w as i32, shot.pic.h as i32);
    let at = if shot.area.is_empty() {
        let (x, y) = screen::cursor_pos();
        let m = monitors.iter().find(|m| m.rect.contains(x, y)).or(monitors.first())?;
        let k = (m.work.w as f32 * 0.7 / w as f32).min(m.work.h as f32 * 0.7 / h as f32).min(1.0);
        let (w, h) = ((w as f32 * k) as i32, (h as f32 * k) as i32);
        Px { x: m.work.x + (m.work.w - w) / 2, y: m.work.y + (m.work.h - h) / 2, w, h }
    } else {
        shot.area
    };
    let zoom = (at.w * 100 / w.max(1)).max(1);
    let title = if shot.title.is_empty() { tr("Pinned capture").to_string() } else { format!("{} — {}", tr("Pinned capture"), shot.title) };
    let p = Popup {
        title,
        at: (at.x, at.y, at.w.max(LEAST), at.h.max(LEAST)),
        topmost: true,
        activate: !sys::no_activate(),
        dark: true,
        background: Color::hex(0x202124),
        round: false,
    };
    let win = window::create_popup(gfx, p, move |_| Box::new(Pin { shot, zoom, seen: 100, gpu: Gpu::default(), held: None, active: false })).ok()?;
    sys::appear(win.hwnd, !sys::no_activate());
    Some(win)
}

impl Pin {
    /// Another size, around the same middle.
    fn resize(&mut self, win: &Window, zoom: i32) {
        let (w, h) = (self.shot.pic.w as i64, self.shot.pic.h as i64);
        let least = (LEAST as i64 * 100 / w.min(h).max(1)).clamp(5, 100) as i32;
        self.zoom = zoom.clamp(least, 600);
        let Some(r) = sys::window_rect(win.hwnd) else { return };
        let (w, h) = ((w * self.zoom as i64 / 100) as i32, (h * self.zoom as i64 / 100) as i32);
        sys::place(win.hwnd, Px { x: r.x + (r.w - w) / 2, y: r.y + (r.h - h) / 2, w: w.max(LEAST), h: h.max(LEAST) });
    }

    fn fade(&mut self, win: &Window, seen: i32) {
        self.seen = seen.clamp(30, 100);
        let hwnd = win.hwnd;
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), (self.seen * 255 / 100) as u8, LWA_ALPHA);
        }
    }

    fn ask(&self, d: Do) {
        msg::post(Msg::Did(d, Shot { area: Px::default(), window: None, ..self.shot.clone() }));
    }

    fn chosen(&mut self, win: &Window, cmd: u32) {
        match cmd {
            1 => self.ask(Do::Copy),
            2 => self.ask(Do::Save),
            3 => self.ask(Do::Read),
            4 => self.resize(win, 100),
            5 => self.fade(win, 100),
            6 => self.fade(win, 70),
            7 => self.fade(win, 40),
            8 => win.close(),
            _ => {}
        }
    }

    #[cfg(feature = "test-hook")]
    pub fn state(&self) -> (i32, i32) {
        (self.zoom, self.seen)
    }
}

impl Handler for Pin {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let rt = c.target();
        let (w, h) = (cx.w, cx.h);
        let k = c.scale();
        let old = crate::board::render::aim(&rt, 0.0, 0.0, 1.0 / k);
        let all = Px { x: 0, y: 0, w: (w * k).round() as i32, h: (h * k).round() as i32 };
        pic::draw_bitmap_as(&rt, self.gpu.get(&rt, &self.shot.pic), all, all.w != self.shot.pic.w as i32);
        unsafe { rt.SetTransform(&old) };
        let r = rect(0.0, 0.0, w, h);
        let ink = if self.active { Color::hex(0xff6b5c) } else { Color::hexa(0x808080, 0.6) };
        c.stroke_round(r.inset(0.5), 0.0, ink, 1.0);
        c.note(r, Role::Text, tr("Pinned capture"), St::default(), &"pin");
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        let win = cx.window;
        match ev {
            Event::MouseDown { button: Button::Left, clicks: 2, .. } => self.resize(&win, 100),
            Event::MouseDown { button: Button::Left, .. } => {
                let (x, y) = screen::cursor_pos();
                self.held = sys::window_rect(win.hwnd).map(|r| (x - r.x, y - r.y));
                cx.capture(true);
            }
            Event::MouseMove { .. } => {
                if let (Some((dx, dy)), Some(r)) = (self.held, sys::window_rect(win.hwnd)) {
                    let (x, y) = screen::cursor_pos();
                    sys::place(win.hwnd, Px { x: x - dx, y: y - dy, ..r });
                }
            }
            Event::MouseUp { button: Button::Left, .. } => {
                self.held = None;
                cx.capture(false);
            }
            Event::MouseUp { button: Button::Right, .. } => {
                let zoomed = self.zoom != 100;
                let seen = self.seen;
                cx.after(move |w| {
                    let ticked = |id, label, on| sys::Line { ticked: on, ..sys::line(id, label) };
                    let see = |n: i32| crate::i18n::fill(tr("Opacity {} %"), &[&n.to_string()]);
                    let (a, b, c) = (see(100), see(70), see(40));
                    let lines = [
                        sys::line(1, tr("Copy")),
                        sys::line(2, tr("Save")),
                        sys::line(3, tr("Read the text")),
                        sys::SEPARATOR,
                        ticked(4, tr("Actual size"), !zoomed),
                        ticked(5, &a, seen == 100),
                        ticked(6, &b, seen == 70),
                        ticked(7, &c, seen == 40),
                        sys::SEPARATOR,
                        sys::line(8, tr("Close")),
                    ];
                    let cmd = sys::popup_menu(w.hwnd, &lines, 0);
                    let w = *w;
                    w.with(|h, _| {
                        if let Some(p) = h.as_any().downcast_mut::<Pin>() {
                            p.chosen(&w, cmd);
                        }
                    });
                });
            }
            Event::Wheel { dy, mods, .. } => {
                if mods.ctrl {
                    self.fade(&win, self.seen + if dy > 0.0 { 10 } else { -10 });
                } else {
                    let z = self.zoom;
                    self.resize(&win, if dy > 0.0 { z + (z / 10).max(1) } else { z - (z / 11).max(1) });
                }
                cx.repaint();
            }
            Event::Key { vk, mods, .. } => {
                match vk {
                    0x1B => cx.after(|w| w.close()),
                    0x43 if mods.ctrl => self.ask(Do::Copy),
                    0x53 if mods.ctrl => self.ask(Do::Save),
                    0x25..=0x28 => {
                        let n = if mods.ctrl { 10 } else { 1 };
                        let (dx, dy) = [(-n, 0), (0, -n), (n, 0), (0, n)][(vk - 0x25) as usize];
                        if let Some(r) = sys::window_rect(win.hwnd) {
                            sys::place(win.hwnd, r.offset(dx, dy));
                        }
                    }
                    0x6B | 0xBB => self.resize(&win, self.zoom + 10),
                    0x6D | 0xBD => self.resize(&win, self.zoom - 10),
                    0x30 | 0x60 => self.resize(&win, 100),
                    _ => return,
                }
                cx.handled();
            }
            Event::Active(on) => {
                self.active = on;
                cx.repaint();
            }
            _ => {}
        }
    }

    fn area(&self, _: Pt) -> Area {
        Area::Control
    }
    fn cursor(&self, _: Pt) -> Cursor {
        Cursor::SizeAll
    }
    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}
