//! Choosing an area of a picture, drawing in it and saying what to do with it, all in one place. The frozen screen (one
//! window per monitor, `over`) and the window that opens a capture of the history again (`ui::editor`) are the same stage
//! seen through different [`View`]s: this file knows neither.
//!
//! Positions of the stage are pixels of the pictures (of the desktop, for the frozen screen); those of a view are DIP.

pub mod over;

use crate::{
    area::{self, GRIPS, Grip, Px, px},
    board::{
        Board,
        bars::{self, Bars, COLORS, Hit, Pop},
        model::{P, Shape, Tool},
    },
    cli::Goal,
    colors,
    draw::{self, aim_clip},
    i18n::{fill, tr},
    pic::{self, Gpu},
    screen::Win,
};
use plume_ui::{Align, Button, Canvas, Color, Cursor, Hits, Mods, Pt, Rect, Role, St, Theme, pt, rect};

/// Which part of the pictures a window shows, and where.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Which window: each has its own graphics memory.
    pub i: usize,
    /// The pixel shown at `at`.
    pub from: P,
    pub at: Pt,
    /// DIP per pixel.
    pub k: f32,
    /// Where the bars and the labels may go.
    pub room: Rect,
    /// A pixel of the pictures is exactly one of the screen.
    pub exact: bool,
}

impl View {
    pub fn px(&self, p: Pt) -> P {
        let q = ((p.x - self.at.x) / self.k + self.from.0, (p.y - self.at.y) / self.k + self.from.1);
        // (the pointer is on a whole pixel: at 125 or 150 %, the way through DIP gives 1099.9999 for 1100)
        if self.exact { (q.0.round(), q.1.round()) } else { q }
    }
    pub fn dip(&self, p: P) -> Pt {
        pt((p.0 - self.from.0) * self.k + self.at.x, (p.1 - self.from.1) * self.k + self.at.y)
    }
    pub fn rect(&self, r: Px) -> Rect {
        let p = self.dip((r.x as f32, r.y as f32));
        rect(p.x, p.y, r.w as f32 * self.k, r.h as f32 * self.k)
    }
}

/// What a view keeps between two images.
#[derive(Default)]
pub struct Shown {
    pub hits: Hits<Hit>,
    tiles: Vec<Gpu>,
}

/// What the person asks for once the area is chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    Copy,
    Save,
    SaveAs,
    Pin,
    Read,
    Record,
    Share,
    Create,
    Drop,
    Print,
    Drag,
    Color((u8, u8, u8)),
    Close,
}

enum Press {
    /// Choosing the area, from this corner. `was`: the one before, taken again when the pointer did not move.
    New {
        from: (i32, i32),
        moved: bool,
        was: Option<Px>,
    },
    /// The area is moved or resized.
    Pull {
        grip: Grip,
        from: Px,
        at: P,
    },
    /// Something of the board.
    Mark,
    Slider,
    Bar(Hit),
}

pub struct Stage {
    pub board: Board,
    pub goal: Goal,
    /// Only whole windows can be chosen, not an area.
    pub windows_only: bool,
    pub area: Option<Px>,
    /// Where the area may go: all the screens, or the picture.
    pub bounds: Px,
    /// The screens, for Ctrl+A and the bars.
    pub screens: Vec<Px>,
    pub wins: Vec<Win>,
    /// The window chosen with a click (until the area is changed).
    pub picked: Option<usize>,
    /// The options of a recording are shown instead of the tools.
    pub recording: bool,
    /// Sound of the PC, microphone, pointer.
    pub options: [bool; 3],
    /// The buttons of the lying bar.
    pub actions: Vec<Hit>,
    /// "hex", "rgb", "hsl".
    pub form: String,
    /// A line of advice while nothing is chosen.
    pub hint: bool,
    /// Something to say over the picture ("This window does not allow captures").
    pub words: Option<String>,
    pub pop: Option<Pop>,
    pub caret: bool,
    /// Asked by a gesture, not by a button: whoever hosts the stage takes it.
    pub wants: Option<Do>,
    at: P,
    /// The view the pointer is in.
    in_view: usize,
    /// The window under the pointer.
    under: Option<usize>,
    hover: Option<Hit>,
    press: Option<Press>,
}

const DIM: f32 = 0.5;
/// The magnifier: pixels shown on each side of the middle one, and the size of each.
const LENS: (i32, f32) = (8, 7.0);

fn whole(p: P) -> (i32, i32) {
    (p.0.floor() as i32, p.1.floor() as i32)
}

impl Stage {
    pub fn new(board: Board, goal: Goal, bounds: Px, screens: Vec<Px>, wins: Vec<Win>) -> Stage {
        Stage {
            board,
            goal,
            windows_only: false,
            area: None,
            bounds,
            screens,
            wins,
            picked: None,
            recording: goal == Goal::Record,
            options: [false, false, true],
            actions: vec![],
            form: "hex".into(),
            hint: false,
            words: None,
            pop: None,
            caret: true,
            wants: None,
            at: (bounds.x as f32, bounds.y as f32),
            in_view: 0,
            under: None,
            hover: None,
            press: None,
        }
    }

    /// The pointer is there before it moves.
    pub fn point(&mut self, view: usize, p: P) {
        self.at = p;
        self.in_view = view;
        self.look_under();
    }

    pub fn pointer(&self) -> P {
        self.at
    }

    /// The area is chosen from outside (the whole screen, the one of last time).
    pub fn choose(&mut self, r: Px) {
        self.area = Some(r.intersect(&self.bounds)).filter(|r| !r.is_empty());
        self.picked = None;
        self.press = None;
    }

    /// An area is there and nothing is being chosen: the bars are shown.
    pub fn ready(&self) -> bool {
        self.area.is_some() && !matches!(self.press, Some(Press::New { .. }))
    }

    fn look_under(&mut self) {
        let (x, y) = whole(self.at);
        self.under = if self.goal == Goal::Color { None } else { self.wins.iter().position(|w| w.rect.contains(x, y)) };
    }

    /// The screen the bars go to: where most of the area is.
    pub fn home(&self) -> usize {
        let Some(a) = self.area else { return self.in_view };
        (0..self.screens.len()).max_by_key(|i| (self.screens[*i].intersect(&a).area(), usize::MAX - i)).unwrap_or(0)
    }

    pub fn color_at_pointer(&self) -> Option<(u8, u8, u8)> {
        let (x, y) = whole(self.at);
        self.board.tiles.iter().rev().filter(|t| t.at.contains(x, y)).find_map(|t| t.pic.at(x - t.at.x, y - t.at.y))
    }

    /// The title and the program of what the area shows.
    pub fn about(&self) -> (String, String) {
        let Some(a) = self.area else { return Default::default() };
        let i = self.picked.or_else(|| {
            let (x, y) = (a.x + a.w / 2, a.y + a.h / 2);
            self.wins.iter().position(|w| w.rect.contains(x, y))
        });
        i.and_then(|i| self.wins.get(i)).map(|w| (w.title.clone(), w.app.clone())).unwrap_or_default()
    }

    // ---- the pointer ----

    pub fn moved(&mut self, v: &View, shown: &Shown, p: Pt, mods: Mods) -> bool {
        self.at = v.px(p);
        self.in_view = v.i;
        let q = self.at;
        if self.press.is_none() {
            if !self.ready() {
                self.look_under();
                return true;
            }
            let h = shown.hits.at(p).copied();
            let changed = h != self.hover;
            self.hover = h;
            return changed;
        }
        match &mut self.press {
            Some(Press::New { from, moved, was }) => {
                let mut to = whole(q);
                let near = (5.0 / v.k) as i32;
                if !*moved && (to.0 - from.0).abs() <= near && (to.1 - from.1).abs() <= near {
                    return false;
                }
                *moved = true;
                *was = None;
                let mut a = *from;
                if mods.shift {
                    to = area::square(a, to);
                } else if !mods.ctrl {
                    let near = (6.0 / v.k) as i32;
                    let all: Vec<Px> = self.wins.iter().map(|w| w.rect).collect();
                    (a, to) = (area::snap(a, &all, near), area::snap(to, &all, near));
                }
                self.area = Some(Px::between(a, to).intersect(&self.bounds));
                true
            }
            Some(Press::Pull { grip, from, at }) => {
                let (dx, dy) = ((q.0 - at.0).round() as i32, (q.1 - at.1).round() as i32);
                let r = area::pull(from, *grip, dx, dy, &self.bounds);
                if self.area != Some(r) {
                    self.area = Some(r);
                    self.picked = None;
                    return true;
                }
                false
            }
            Some(Press::Mark) => {
                self.board.drag(q, mods.shift);
                true
            }
            Some(Press::Slider) => {
                if let Some(s) = shown.hits.rect_of(|h| *h == Hit::Slider) {
                    self.board.set_thick(bars::thick_at(s, p) / v.k);
                }
                true
            }
            // the picture is taken out by its button
            Some(Press::Bar(Hit::Drag)) => {
                if shown.hits.rect_of(|h| *h == Hit::Drag).is_none_or(|r| !r.inset(-6.0).contains(p)) {
                    self.press = None;
                    self.wants = Some(Do::Drag);
                }
                true
            }
            Some(Press::Bar(_)) | None => false,
        }
    }

    pub fn left(&mut self) {
        self.hover = None;
    }

    pub fn down(&mut self, v: &View, shown: &Shown, p: Pt, button: Button, clicks: u8) -> Option<Do> {
        self.at = v.px(p);
        self.in_view = v.i;
        let q = self.at;
        let near = 6.0 / v.k;
        if button == Button::Right {
            return self.back();
        }
        if button != Button::Left || self.press.is_some() {
            return None;
        }
        self.words = None;
        if self.goal == Goal::Color {
            return self.color_at_pointer().map(Do::Color);
        }
        let Some(a) = self.area.filter(|_| self.ready()) else {
            self.start_area(q);
            return None;
        };
        if let Some(h) = shown.hits.at(p).copied() {
            self.press = Some(if h == Hit::Slider {
                self.board.set_thick(bars::thick_at(shown.hits.rect_of(|x| *x == h).unwrap_or(v.room), p) / v.k);
                Press::Slider
            } else {
                Press::Bar(h)
            });
            return None;
        }
        // a click beside an open panel only closes it, one beside a text only ends it
        if self.pop.take().is_some() {
            return None;
        }
        let (x, y) = whole(q);
        if self.board.typing.is_some() {
            self.board.end_typing();
            return None;
        }
        if let Some(g) = area::grip_at(&a, x, y, near as i32).filter(|g| *g != Grip::Move && self.board.handle_at(q, near).is_none()) {
            self.press = Some(Press::Pull { grip: g, from: a, at: q });
            return None;
        }
        let inside = a.contains(x, y);
        if inside && clicks == 2 && !self.board.tool.is_some_and(Tool::clicks) && !self.on_text(q, near) {
            return Some(Do::Copy);
        }
        if (inside || self.board.handle_at(q, near).is_some()) && !self.recording && self.board.press(q, near, clicks) {
            self.caret = true;
            self.press = Some(Press::Mark);
            return None;
        }
        if inside {
            self.press = Some(Press::Pull { grip: Grip::Move, from: a, at: q });
        } else {
            self.start_area(q);
        }
        None
    }

    fn on_text(&self, q: P, near: f32) -> bool {
        self.board.mark_at(q, near).and_then(|id| self.board.doc().get(id)).is_some_and(|n| matches!(n.shape, Shape::Text { .. }))
    }

    fn start_area(&mut self, q: P) {
        self.press = Some(Press::New { from: whole(q), moved: false, was: self.area });
    }

    pub fn up(&mut self, v: &View, shown: &Shown, p: Pt) -> Option<Do> {
        self.at = v.px(p);
        match self.press.take()? {
            Press::New { moved, was, .. } => {
                if moved && !self.windows_only {
                    self.picked = None;
                    self.area = self.area.filter(|r| r.w > 1 && r.h > 1);
                    self.look_under();
                    return self.chosen();
                }
                if was.is_some() {
                    // a click outside the area changes nothing
                    self.area = was;
                    return None;
                }
                self.look_under();
                self.area = None;
                let i = self.under?;
                if self.wins[i].protected {
                    self.words = Some(tr("This window does not allow captures.").into());
                    return None;
                }
                self.area = Some(self.wins[i].rect.intersect(&self.bounds)).filter(|r| !r.is_empty());
                self.picked = Some(i);
                self.chosen()
            }
            Press::Mark => {
                self.board.release();
                None
            }
            Press::Bar(h) if shown.hits.at(p) == Some(&h) => self.act(h),
            _ => None,
        }
    }

    /// An area has just been chosen: a text is read at once, the rest waits for a button.
    fn chosen(&mut self) -> Option<Do> {
        (self.goal == Goal::Text && self.area.is_some()).then_some(Do::Read)
    }

    /// The wheel: the thickness of the tool in hand.
    pub fn wheel(&mut self, v: &View, dy: f32) -> bool {
        if !self.ready() || self.board.tool.is_none() {
            return false;
        }
        let t = (self.board.thick * v.k + dy.signum()).clamp(bars::THICK.0, bars::THICK.1);
        self.board.set_thick(t.round() / v.k);
        true
    }

    /// Right click: one step back. The gesture, then the area, then the whole thing.
    fn back(&mut self) -> Option<Do> {
        if self.press.take().is_some() && self.board.drop_gesture() {
            return None;
        }
        if self.area.is_none() {
            return Some(Do::Close);
        }
        self.area = None;
        self.picked = None;
        self.pop = None;
        self.recording = self.goal == Goal::Record;
        self.board.choose_tool(None);
        self.board.wipe();
        self.look_under();
        None
    }

    fn act(&mut self, h: Hit) -> Option<Do> {
        let had = self.pop.take();
        match h {
            Hit::Tool(t) => self.board.choose_tool((self.board.tool != Some(t)).then_some(t)),
            Hit::Color => self.pop = (had != Some(Pop::Color)).then_some(Pop::Color),
            Hit::Thick => self.pop = (had != Some(Pop::Thick)).then_some(Pop::Thick),
            Hit::Swatch(i) => self.board.set_color(COLORS.get(i)?.0),
            Hit::Undo => {
                self.board.undo();
            }
            Hit::Record => self.recording = true,
            Hit::Sound => self.options[0] ^= true,
            Hit::Mic => self.options[1] ^= true,
            Hit::Pointer => self.options[2] ^= true,
            Hit::Slider | Hit::Bar => self.pop = had,
            Hit::Copy => return Some(Do::Copy),
            Hit::Save => return Some(Do::Save),
            Hit::Pin => return Some(Do::Pin),
            Hit::Read => return Some(Do::Read),
            Hit::Share => return Some(Do::Share),
            Hit::Drop => return Some(Do::Drop),
            Hit::Create => return Some(Do::Create),
            Hit::Print => return Some(Do::Print),
            Hit::Drag => self.words = Some(tr("Hold the button and drag it to the other app.").into()),
            Hit::Start => return Some(Do::Record),
            Hit::Close => return Some(Do::Close),
        }
        None
    }

    // ---- the keyboard ----

    /// (true, _): the key was for the stage.
    pub fn key(&mut self, v: &View, vk: u16, m: Mods) -> (bool, Option<Do>) {
        const RETURN: u16 = 0x0D;
        const ESCAPE: u16 = 0x1B;
        const DELETE: u16 = 0x2E;
        self.words = None;
        self.caret = true;
        if self.board.type_key(vk, m.shift, m.ctrl) {
            return (true, None);
        }
        let there = self.ready();
        // what a letter asks for: only once an area is there
        let ask = |d: Do| (true, there.then_some(d));
        let done = (true, None);
        match vk {
            ESCAPE if self.pop.take().is_some() => done,
            ESCAPE => (true, Some(Do::Close)),
            RETURN if self.goal == Goal::Color => (true, self.color_at_pointer().map(Do::Color)),
            RETURN if self.recording => ask(Do::Record),
            RETURN => ask(Do::Copy),
            0x25..=0x28 => {
                self.arrow(v, vk, m);
                done
            }
            DELETE | 0x08 => {
                self.board.delete_chosen();
                done
            }
            _ if m.ctrl && !m.alt => match vk as u8 {
                b'A' => {
                    self.take_all(v.i);
                    (true, self.chosen())
                }
                _ if self.recording => (false, None),
                b'C' => ask(Do::Copy),
                b'S' => ask(if m.shift { Do::SaveAs } else { Do::Save }),
                b'P' => ask(Do::Print),
                b'T' => ask(Do::Pin),
                b'R' => ask(Do::Read),
                b'D' if self.actions.contains(&Hit::Share) => ask(Do::Share),
                b'Z' if m.shift => {
                    self.board.redo();
                    done
                }
                b'Z' => {
                    self.board.undo();
                    done
                }
                b'Y' => {
                    self.board.redo();
                    done
                }
                _ => (false, None),
            },
            _ if there && !m.ctrl && !m.alt && !self.recording && self.board.typing.is_none() => {
                if let Some(t) = Tool::of_key(vk) {
                    self.board.choose_tool((self.board.tool != Some(t)).then_some(t));
                    return done;
                }
                (false, None)
            }
            _ => (false, None),
        }
    }

    /// Ctrl+A: the screen the pointer is on, then all of them.
    fn take_all(&mut self, view: usize) {
        if self.goal == Goal::Color || self.press.is_some() {
            return;
        }
        let one = self.screens.get(view).copied().unwrap_or(self.bounds);
        let next = if self.area == Some(one) { self.bounds } else { one };
        self.choose(next);
    }

    fn arrow(&mut self, v: &View, vk: u16, m: Mods) {
        let step = if m.ctrl { 10 } else { 1 };
        let (dx, dy) = [(-step, 0), (0, -step), (step, 0), (0, step)][(vk - 0x25) as usize];
        if self.press.is_some() {
            return;
        }
        match self.area {
            Some(a) => {
                if !self.board.nudge(dx as f32, dy as f32) {
                    self.area = Some(area::nudge(&a, dx, dy, m.shift, &self.bounds));
                    self.picked = None;
                }
            }
            // nothing chosen yet: the pointer goes pixel by pixel
            None if v.exact => unsafe {
                let mut p = Default::default();
                if !crate::sys::no_activate() && windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p).is_ok() {
                    let _ = windows::Win32::UI::WindowsAndMessaging::SetCursorPos(p.x + dx, p.y + dy);
                }
            },
            None => {}
        }
    }

    pub fn typed(&mut self, c: char) -> bool {
        if self.board.typing.is_none() || c.is_control() {
            return false;
        }
        self.caret = true;
        self.board.type_text(c.encode_utf8(&mut [0; 4]));
        true
    }

    pub fn cursor(&self, v: &View, shown: &Shown, p: Pt) -> Cursor {
        let of = |g: Grip| match g {
            Grip::N | Grip::S => Cursor::SizeNS,
            Grip::W | Grip::E => Cursor::SizeWE,
            Grip::NW | Grip::SE => Cursor::SizeNWSE,
            Grip::NE | Grip::SW => Cursor::SizeNESW,
            Grip::Move => Cursor::SizeAll,
        };
        match &self.press {
            Some(Press::New { .. }) => return Cursor::Cross,
            Some(Press::Pull { grip, .. }) => return of(*grip),
            Some(Press::Slider | Press::Bar(_)) => return Cursor::Hand,
            _ => {}
        }
        let Some(a) = self.area.filter(|_| self.ready()) else { return Cursor::Cross };
        if let Some(h) = shown.hits.at(p) {
            return if *h == Hit::Bar { Cursor::Arrow } else { Cursor::Hand };
        }
        let q = v.px(p);
        let (x, y) = whole(q);
        let near = 6.0 / v.k;
        if let Some(i) = self.board.handle_at(q, near * 1.6) {
            let eight = self.board.chosen.and_then(|id| self.board.doc().get(id)).is_some_and(|n| n.handles().len() == 8);
            return if eight { of(GRIPS[i.min(7)].0) } else { Cursor::Cross };
        }
        match area::grip_at(&a, x, y, near as i32) {
            Some(Grip::Move) if !self.recording => {
                if self.board.mark_at(q, near).is_some() {
                    return if self.board.tool == Some(Tool::Text) { Cursor::Text } else { Cursor::SizeAll };
                }
                match self.board.tool {
                    Some(Tool::Text) => Cursor::Text,
                    Some(_) => Cursor::Cross,
                    None => Cursor::SizeAll,
                }
            }
            Some(g) => of(g),
            None => Cursor::Cross,
        }
    }

    // ---- the image ----

    pub fn paint(&mut self, c: &mut Canvas, v: &View, shown: &mut Shown, t: &Theme) {
        shown.hits.clear();
        shown.tiles.resize_with(self.board.tiles.len(), Gpu::default);
        let rt = c.target();
        aim_clip(&rt, v, &self.bounds, |rt| {
            for (tile, gpu) in self.board.tiles.iter().zip(&mut shown.tiles) {
                pic::draw_bitmap_as(rt, gpu.get(rt, &tile.pic), tile.at, !v.exact);
            }
            self.board.paint(rt, v.i);
        });
        let all = v.rect(self.bounds);
        let ready = self.ready();
        let bright = match (self.area, self.under) {
            (Some(a), _) => Some(a),
            (None, Some(i)) if self.press.is_none() => Some(self.wins[i].rect),
            _ => None,
        };
        // everything but the area is dimmed (while a colour is picked, nothing is)
        if self.goal != Goal::Color {
            let hole = bright.map(|b| v.rect(b).intersect(&all)).filter(|r| !r.is_empty());
            let h = hole.unwrap_or(rect(all.x, all.y, 0.0, 0.0));
            let ink = Color::hexa(0x000000, DIM);
            c.fill(rect(all.x, all.y, all.w, h.y - all.y), ink);
            c.fill(rect(all.x, h.bottom(), all.w, all.bottom() - h.bottom()), ink);
            c.fill(rect(all.x, h.y, h.x - all.x, h.h), ink);
            c.fill(rect(h.right(), h.y, all.right() - h.right(), h.h), ink);
        }
        if let Some(b) = bright {
            let r = v.rect(b);
            c.stroke_round(r.inset(-0.5), 0.0, Color::hexa(0x000000, 0.55), 1.0);
            c.stroke_round(r.inset(-1.5), 0.0, if self.recording && ready { t.red } else { t.accent }, if ready { 1.5 } else { 2.0 });
            let seen = r.intersect(&v.room);
            if !seen.is_empty() && (self.home() == v.i || !ready) {
                self.size_label(c, v, r, b, ready);
            }
        }
        if ready && let Some(a) = self.area {
            self.paint_ready(c, v, shown, t, a);
        } else if self.in_view == v.i {
            self.paint_choosing(c, v);
        }
        if let Some(w) = self.words.clone().filter(|_| self.in_view == v.i) {
            pill(c, v, &w, v.room.y + v.room.h / 2.0 - 20.0, 14.0);
        }
    }

    fn size_label(&self, c: &mut Canvas, v: &View, r: Rect, b: Px, ready: bool) {
        let mut words = format!("{} × {}", b.w, b.h);
        if !ready && let Some(w) = self.under.filter(|_| self.area.is_none()).and_then(|i| self.wins.get(i)).filter(|w| !w.app.is_empty()) {
            words = format!("{}   {words}", w.app);
        }
        let w = draw::room(&c.gfx.clone(), &words, 12.0, 600, 0.0).0 + 18.0;
        let h = 24.0;
        let x = r.x.clamp(v.room.x + 4.0, (v.room.right() - w - 4.0).max(v.room.x + 4.0));
        let y = if r.y - h - 7.0 >= v.room.y { r.y - h - 7.0 } else { r.y.max(v.room.y) + 7.0 };
        let q = rect(x, y, w, h);
        c.fill_round(q, 7.0, Color::hexa(0x16171b, 0.88));
        draw::text(c, &words, q, 12.0, 600, Color::hex(0xffffff), Align::Center);
        c.note(q, Role::Text, &fill(tr("Size of the area: {}"), &[&words]), St::default(), &"size");
    }

    fn paint_choosing(&mut self, c: &mut Canvas, v: &View) {
        if self.hint && self.press.is_none() && self.words.is_none() {
            let s = match (self.goal, self.windows_only) {
                (Goal::Color, _) => tr("Click to copy the colour   ·   Arrows: one pixel   ·   Esc: close"),
                (_, true) => tr("Click a window to choose it   ·   Esc: close"),
                (Goal::Text, _) => tr("Drag over the text to read it   ·   Esc: close"),
                _ => tr("Drag to choose an area   ·   Click to take a window   ·   Ctrl+A: whole screen   ·   Esc: close"),
            };
            pill(c, v, s, v.room.y + 28.0, 13.0);
        }
        if !self.windows_only || matches!(self.press, Some(Press::New { .. })) {
            self.lens(c, v);
        }
    }

    /// The magnifier, beside the pointer.
    fn lens(&mut self, c: &mut Canvas, v: &View) {
        let (n, side) = LENS;
        let wide = (2 * n + 1) as f32 * side;
        let Some(rgb) = self.color_at_pointer() else { return };
        let (w, h) = (wide, wide + 44.0);
        let p = v.dip(self.at);
        let x = if p.x + 22.0 + w <= v.room.right() - 4.0 { p.x + 22.0 } else { p.x - 22.0 - w };
        let y = if p.y + 22.0 + h <= v.room.bottom() - 4.0 { p.y + 22.0 } else { p.y - 22.0 - h };
        let r = rect(x, y, w, h);
        c.soft_shadow(r, 10.0, 12.0, 0.35);
        c.fill_round(r, 10.0, Color::hex(0x16171b));
        let (cx, cy) = whole(self.at);
        let part = px(cx - n, cy - n, 2 * n + 1, 2 * n + 1);
        if let Some(b) = pic::compose(&self.board.tiles, part) {
            // (few enough pixels to be drawn as squares: no bitmap to make at each move)
            for j in 0..b.h as i32 {
                for i in 0..b.w as i32 {
                    if let Some((r8, g8, b8)) = b.at(i, j) {
                        let q = rect(x + i as f32 * side, y + j as f32 * side, side + 0.4, side + 0.4);
                        c.fill(q.intersect(&rect(x + 1.0, y + 1.0, w - 2.0, wide - 1.0)), Color::hex((r8 as u32) << 16 | (g8 as u32) << 8 | b8 as u32));
                    }
                }
            }
        }
        let mid = rect(x + n as f32 * side, y + n as f32 * side, side, side);
        c.stroke_round(mid.inset(-1.0), 1.0, Color::hexa(0x000000, 0.7), 1.0);
        c.stroke_round(mid, 0.0, Color::hex(0xffffff), 1.0);
        let code = colors::written(rgb, if self.goal == Goal::Color { &self.form } else { "hex" });
        let line = rect(x + 8.0, y + wide + 5.0, w - 16.0, 18.0);
        let dot = rect(line.x, line.y + 3.0, 12.0, 12.0);
        c.fill_round(dot, 3.0, Color::hex((rgb.0 as u32) << 16 | (rgb.1 as u32) << 8 | rgb.2 as u32));
        c.stroke_round(dot, 3.0, Color::hexa(0xffffff, 0.4), 1.0);
        draw::text(c, &code, rect(line.x + 18.0, line.y, line.w - 18.0, 18.0), 12.0, 600, Color::hex(0xffffff), Align::Left);
        draw::text(c, &format!("{cx}, {cy}"), line.offset(0.0, 17.0), 11.0, 450, Color::hexa(0xffffff, 0.66), Align::Left);
        c.stroke_round(r, 10.0, Color::hexa(0xffffff, 0.16), 1.0);
        c.note(r, Role::Text, &code, St::default(), &"lens");
    }

    fn paint_ready(&mut self, c: &mut Canvas, v: &View, shown: &mut Shown, t: &Theme, a: Px) {
        let r = v.rect(a);
        // the eight handles
        if !matches!(self.press, Some(Press::Mark)) {
            for (_, hx, hy) in GRIPS {
                dot(c, pt(r.x + r.w * hx as f32 / 2.0, r.y + r.h * hy as f32 / 2.0), 4.0, t.accent);
            }
        }
        for h in self.board.chosen.and_then(|id| self.board.doc().get(id)).map(|n| n.handles()).unwrap_or_default() {
            dot(c, v.dip(h), 3.5, Color::hex(0x2f7bff));
        }
        if let Some(n) = self.board.typing.as_ref().map(|x| x.id).or(self.board.chosen).and_then(|id| self.board.doc().get(id))
            && matches!(n.shape, Shape::Text { .. } | Shape::Step(_))
        {
            let b = n.bounds();
            let (p, q) = (v.dip((b.x, b.y)), v.dip((b.x + b.w, b.y + b.h)));
            c.stroke_round(rect(p.x, p.y, q.x - p.x, q.y - p.y).inset(-4.0), 4.0, Color::hexa(0x2f7bff, 0.9), 1.0);
        }
        if let Some((x, y, h)) = self.board.caret().filter(|_| self.caret) {
            let p = v.dip((x, y));
            c.fill(rect(p.x - 0.5, p.y, 1.5, h * v.k), Color::hex(0x2f7bff));
        }
        if self.home() != v.i {
            return;
        }
        // while the area is being moved, the bars follow it
        let near = r.intersect(&v.room);
        let near = if near.is_empty() { v.room.centered(1.0, 1.0) } else { near };
        let local = near.offset(-v.room.x, -v.room.y);
        let size = (v.room.w, v.room.h);
        let pressed = match self.press {
            Some(Press::Bar(h)) => Some(h),
            Some(Press::Slider) => Some(Hit::Slider),
            _ => None,
        };
        let mut b = Bars { theme: t, hits: &mut shown.hits, hover: self.hover, pressed, pop: self.pop, unit: 1.0 / v.k };
        if self.recording {
            let s = bars::record_size(c);
            let (_, f) = bars::place(local, size, (0.0, 0.0), s);
            b.draw_record(c, f.offset(v.room.x, v.room.y), self.options);
            return;
        }
        let (up, flat, cols) = bars::sizes(size, self.actions.len());
        let (u, f) = bars::place(local, size, up, flat);
        let (u, f) = (u.offset(v.room.x, v.room.y), f.offset(v.room.x, v.room.y));
        b.draw_tools(c, u, cols, &self.board);
        b.draw_actions(c, f, &self.actions);
        b.draw_pop(c, u, v.room, &self.board);
    }
}

fn dot(c: &mut Canvas, p: Pt, r: f32, col: Color) {
    let q = rect(p.x - r, p.y - r, 2.0 * r, 2.0 * r);
    c.fill_round(q.inset(-1.0), r + 1.0, Color::hexa(0x000000, 0.35));
    c.fill_round(q, r, Color::hex(0xffffff));
    c.fill_round(q.inset(1.5), r - 1.5, col);
}

/// Words on a dark pill, in the middle of the view.
fn pill(c: &mut Canvas, v: &View, s: &str, y: f32, size: f32) {
    let gfx = c.gfx.clone();
    let most = (v.room.w - 60.0).max(80.0);
    let w = draw::room(&gfx, s, size, 600, 0.0).0.min(most);
    let h = draw::room(&gfx, s, size, 600, w + 1.0).1;
    let q = rect(v.room.x + (v.room.w - w - 36.0) / 2.0, y, w + 36.0, h + 18.0);
    c.soft_shadow(q, 12.0, 12.0, 0.3);
    c.fill_round(q, 12.0, Color::hexa(0x16171b, 0.92));
    draw::block(c, s, rect(q.x + 17.0, q.y + 9.0, w + 2.0, h + 2.0), size, 600, Color::hex(0xffffff), Align::Center);
    c.note(q, Role::Text, s, St::default(), &"words");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pic::{Bgra, Tile};
    use std::{rc::Rc, sync::Arc};

    const NONE: Mods = Mods { ctrl: false, shift: false, alt: false };
    const CTRL: Mods = Mods { ctrl: true, shift: false, alt: false };

    #[test]
    fn no_pixel_is_lost_at_any_scale() {
        for scale in [1.0f32, 1.25, 1.5, 1.75, 2.25] {
            let v = View { i: 0, from: (-1920.0, -200.0), at: pt(0.0, 0.0), k: 1.0 / scale, room: rect(0.0, 0.0, 9.0, 9.0), exact: true };
            for x in 0..3840 {
                assert_eq!(v.px(pt(x as f32 / scale, 7.0 / scale)), (x as f32 - 1920.0, -193.0), "{x} at {scale}");
            }
        }
    }

    /// Two screens: the main one at 100 %, one on its left at 150 %.
    fn stage() -> (Stage, [View; 2]) {
        pic::init_thread();
        let screens = vec![px(0, 0, 800, 600), px(-600, 100, 600, 400)];
        let tiles = screens.iter().map(|s| Tile { at: *s, pic: Arc::new(Bgra::filled(s.w as u32, s.h as u32, [9, 8, 7])) }).collect();
        let board = Board::new(Rc::new(plume_ui::Gfx::new().unwrap()), tiles, 0xff3b30, 4.0);
        let win = |x, y, w, h, protected| Win { hwnd: 0, rect: px(x, y, w, h), title: "Letter".into(), app: "notes".into(), protected };
        let wins = vec![win(100, 100, 300, 200, false), win(-500, 200, 200, 100, true)];
        let v = |i: usize, s: Px, scale: f32| View {
            i,
            from: (s.x as f32, s.y as f32),
            at: pt(0.0, 0.0),
            k: 1.0 / scale,
            room: rect(0.0, 0.0, s.w as f32 / scale, s.h as f32 / scale),
            exact: true,
        };
        let views = [v(0, screens[0], 1.0), v(1, screens[1], 1.5)];
        (Stage::new(board, Goal::Picture, px(-600, 0, 1400, 600), screens, wins), views)
    }

    fn drag(s: &mut Stage, v: &View, a: Pt, b: Pt, m: Mods) -> Option<Do> {
        let sh = Shown::default();
        let first = s.down(v, &sh, a, Button::Left, 1);
        s.moved(v, &sh, pt((a.x + b.x) / 2.0, (a.y + b.y) / 2.0), m);
        s.moved(v, &sh, b, m);
        first.or(s.up(v, &sh, b))
    }

    #[test]
    fn dragging_an_area_shows_the_bars_at_once() {
        let (mut s, v) = stage();
        assert!(!s.ready());
        assert_eq!(drag(&mut s, &v[0], pt(420.0, 320.0), pt(620.0, 420.0), NONE), None);
        assert_eq!((s.area, s.ready(), s.home()), (Some(px(420, 320, 200, 100)), true, 0));
        // on the other screen, in its own scale
        let (mut s, v) = stage();
        drag(&mut s, &v[1], pt(40.0, 200.0), pt(100.0, 240.0), CTRL);
        assert_eq!((s.area, s.home()), (Some(px(-540, 400, 90, 60)), 1));
        // Shift: a square; near a window: along its edges
        let (mut s, v) = stage();
        drag(&mut s, &v[0], pt(103.0, 98.0), pt(396.0, 303.0), NONE);
        assert_eq!(s.area, Some(px(100, 100, 300, 200)));
        assert_eq!(s.about().0, "Letter");
    }

    #[test]
    fn a_click_takes_the_window_unless_it_refuses() {
        let (mut s, v) = stage();
        assert_eq!(drag(&mut s, &v[0], pt(200.0, 200.0), pt(201.0, 200.0), NONE), None);
        assert_eq!((s.area, s.picked), (Some(px(100, 100, 300, 200)), Some(0)));
        let (mut s, v) = stage();
        drag(&mut s, &v[1], pt(100.0, 100.0), pt(100.0, 100.0), NONE);
        assert!(s.area.is_none() && s.words.is_some(), "that window is respected");
    }

    #[test]
    fn the_area_moves_and_the_marks_stay() {
        let (mut s, v) = stage();
        drag(&mut s, &v[0], pt(420.0, 320.0), pt(620.0, 420.0), NONE);
        s.key(&v[0], b'R' as u16, NONE);
        drag(&mut s, &v[0], pt(440.0, 340.0), pt(500.0, 380.0), NONE);
        let mark = s.board.doc().notes[0].clone();
        assert_eq!(s.area, Some(px(420, 320, 200, 100)), "with a tool a drag inside draws");
        s.key(&v[0], b'R' as u16, NONE);
        assert!(s.board.tool.is_none());
        drag(&mut s, &v[0], pt(600.0, 410.0), pt(610.0, 420.0), NONE);
        assert_eq!(s.area, Some(px(430, 330, 200, 100)));
        // a corner, then the arrows
        drag(&mut s, &v[0], pt(630.0, 430.0), pt(650.0, 440.0), NONE);
        assert_eq!(s.area, Some(px(430, 330, 220, 110)));
        s.board.chosen = None;
        s.key(&v[0], 0x25, NONE);
        s.key(&v[0], 0x28, Mods { ctrl: true, shift: true, alt: false });
        assert_eq!(s.area, Some(px(429, 330, 220, 120)));
        assert_eq!(s.board.doc().notes[0], mark, "the drawing has not moved");
    }

    #[test]
    fn keys_ask_for_what_they_say() {
        let (mut s, v) = stage();
        assert_eq!(s.key(&v[0], b'C' as u16, CTRL), (true, None), "nothing to copy yet");
        s.key(&v[1], b'A' as u16, CTRL);
        assert_eq!(s.area, Some(px(-600, 100, 600, 400)), "the screen the pointer is on");
        s.key(&v[1], b'A' as u16, CTRL);
        assert_eq!(s.area, Some(s.bounds), "then all of them");
        for (k, d) in [(b'C', Do::Copy), (b'S', Do::Save), (b'P', Do::Print), (b'T', Do::Pin), (b'R', Do::Read)] {
            assert_eq!(s.key(&v[0], k as u16, CTRL), (true, Some(d)));
        }
        assert_eq!(s.key(&v[0], b'D' as u16, CTRL).1, None, "no sharing where the button is not shown");
        assert_eq!(s.key(&v[0], 0x0D, NONE), (true, Some(Do::Copy)));
        assert_eq!(s.key(&v[0], 0x1B, NONE), (true, Some(Do::Close)));
    }

    #[test]
    fn double_click_copies_and_right_click_goes_back() {
        let (mut s, v) = stage();
        let sh = Shown::default();
        s.choose(px(50, 50, 400, 300));
        assert_eq!(s.down(&v[0], &sh, pt(200.0, 200.0), Button::Left, 2), Some(Do::Copy));
        s.choose(px(50, 50, 400, 300));
        assert_eq!(s.down(&v[0], &sh, pt(200.0, 200.0), Button::Right, 1), None);
        assert!(s.area.is_none());
        assert_eq!(s.down(&v[0], &sh, pt(200.0, 200.0), Button::Right, 1), Some(Do::Close));
    }

    #[test]
    fn a_click_outside_changes_nothing_but_a_drag_chooses_again() {
        let (mut s, v) = stage();
        s.choose(px(50, 50, 40, 30));
        assert_eq!(drag(&mut s, &v[0], pt(500.0, 500.0), pt(500.0, 501.0), NONE), None);
        assert_eq!(s.area, Some(px(50, 50, 40, 30)));
        drag(&mut s, &v[0], pt(500.0, 500.0), pt(560.0, 560.0), CTRL);
        assert_eq!(s.area, Some(px(500, 500, 60, 60)));
    }

    #[test]
    fn typing_in_the_picture() {
        let (mut s, v) = stage();
        s.choose(px(0, 0, 400, 300));
        s.key(&v[0], b'T' as u16, NONE);
        let sh = Shown::default();
        s.down(&v[0], &sh, pt(50.0, 60.0), Button::Left, 1);
        s.up(&v[0], &sh, pt(50.0, 60.0));
        for c in "Bonjour".chars() {
            s.key(&v[0], c.to_ascii_uppercase() as u16, NONE);
            assert!(s.typed(c));
        }
        assert_eq!(s.board.tool, Some(Tool::Text), "a letter typed is not a tool");
        s.key(&v[0], 0x0D, NONE);
        assert!(s.board.typing.is_none());
        assert!(matches!(&s.board.doc().notes[0].shape, Shape::Text { text, .. } if text == "Bonjour"));
    }

    /// The arrows are the text's while it is typed: the area does not move under it.
    #[test]
    fn the_arrows_stay_in_the_text() {
        let (mut s, v) = stage();
        s.choose(px(100, 100, 400, 300));
        s.key(&v[0], b'T' as u16, NONE);
        let sh = Shown::default();
        s.down(&v[0], &sh, pt(150.0, 160.0), Button::Left, 1);
        s.up(&v[0], &sh, pt(150.0, 160.0));
        let shift = Mods { ctrl: false, shift: true, alt: false };
        for c in "first".chars() {
            s.typed(c);
        }
        s.key(&v[0], 0x0D, shift);
        for c in "ab".chars() {
            s.typed(c);
        }
        for (vk, m) in [(0x26, NONE), (0x28, NONE), (0x26, NONE), (0x25, CTRL), (0x27, CTRL), (0x26, shift)] {
            assert_eq!(s.key(&v[0], vk, m), (true, None));
        }
        assert_eq!(s.area, Some(px(100, 100, 400, 300)));
        // (up from the end of the second line, down, up, one word back, one forward, up again from the first line)
        s.typed('>');
        s.key(&v[0], 0x28, NONE);
        s.typed('!');
        s.key(&v[0], 0x0D, NONE);
        assert!(matches!(&s.board.doc().notes[0].shape, Shape::Text { text, .. } if text == ">first\na!b"), "{:?}", s.board.doc().notes[0].shape);
        s.key(&v[0], 0x26, NONE);
        assert_eq!(s.area, Some(px(100, 99, 400, 300)), "typed: the arrows are the area's again");
    }

    #[test]
    fn a_text_is_read_as_soon_as_its_area_is_chosen() {
        let (mut s, v) = stage();
        s.goal = Goal::Text;
        assert_eq!(drag(&mut s, &v[0], pt(420.0, 320.0), pt(620.0, 420.0), NONE), Some(Do::Read));
        let (mut s, v) = stage();
        s.goal = Goal::Color;
        let sh = Shown::default();
        assert_eq!(s.down(&v[0], &sh, pt(5.0, 5.0), Button::Left, 1), Some(Do::Color((7, 8, 9))));
    }
}
