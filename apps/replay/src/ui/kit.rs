//! What every page needs: controls that follow the pointer ([`Board`]), an area that scrolls ([`Scroll`]), a popup menu
//! ([`Menu`]). A page keeps them, draws with them, and gives them its events.

use plume_ui::{Btn, Button, Canvas, Cx, Event, Hits, Pt, Rect, St, icons::Icon, parts::MenuItem, rect};
use std::fmt::Debug;

/// The controls of a page: where each was drawn, which one is under the pointer, which one is pressed.
pub struct Board<H> {
    pub hits: Hits<H>,
    pub hover: Option<H>,
    pub pressed: Option<H>,
}

impl<H> Default for Board<H> {
    fn default() -> Self {
        Board { hits: Hits::default(), hover: None, pressed: None }
    }
}

/// What the pointer did on a control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Did<H> {
    Nothing,
    /// The left button went down on it (a slider follows from here: see `Cx::capture`).
    Press(H, Pt),
    /// Pressed, and released on it. The number: 2 for a double click.
    Click(H, u32),
    /// The right button, released on it.
    Right(H, Pt),
}

impl<H: Clone + PartialEq + Debug> Board<H> {
    /// First thing of each image.
    pub fn clear(&mut self) {
        self.hits.clear();
    }

    /// How a control is now, for the methods of `Canvas`.
    pub fn st(&self, h: &H) -> St {
        St::of(h, self.hover.as_ref(), self.pressed.as_ref())
    }

    pub fn put(&mut self, r: Rect, h: H) {
        self.hits.add(r, h);
    }

    /// A control of a scrolled area: nothing to press where it is hidden.
    pub fn put_in(&mut self, r: Rect, h: H, area: Rect) {
        let r = r.intersect(&area);
        if !r.is_empty() {
            self.hits.add(r, h);
        }
    }

    /// Draws a button and registers it.
    pub fn btn(&mut self, c: &mut Canvas, r: Rect, b: &Btn, h: H) {
        c.btn(r, b, self.st(&h), &h);
        self.hits.add(r, h);
    }

    /// Buttons side by side from the left of `r`; returns where the next one would go.
    pub fn btns(&mut self, c: &mut Canvas, r: Rect, gap: f32, list: &[(Btn, H)]) -> f32 {
        let mut x = r.x;
        for (b, h) in list {
            let w = c.btn_w(b);
            self.btn(c, rect(x, r.y, w, r.h), b, h.clone());
            x += w + gap;
        }
        x
    }

    pub fn at(&self, p: Pt) -> Option<&H> {
        self.hits.at(p)
    }

    pub fn rect_of(&self, h: &H) -> Option<Rect> {
        self.hits.rect_of(|x| x == h)
    }

    /// Follows the pointer; what it did.
    pub fn mouse(&mut self, ev: &Event, cx: &mut Cx) -> Did<H> {
        match ev {
            Event::MouseMove { p, .. } => {
                let h = self.hits.at(*p).cloned();
                if h != self.hover {
                    self.hover = h;
                    cx.repaint();
                }
            }
            Event::MouseLeave if self.hover.take().is_some() => cx.repaint(),
            Event::MouseDown { p, button: Button::Left, clicks, .. } => {
                self.pressed = self.hits.at(*p).cloned();
                self.hover = self.pressed.clone();
                cx.repaint();
                if let Some(h) = &self.pressed {
                    // (a double click counts when its second press comes: nothing waits for the first)
                    return if *clicks == 2 { Did::Click(h.clone(), 2) } else { Did::Press(h.clone(), *p) };
                }
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                cx.repaint();
                if let Some(h) = self.pressed.take().filter(|h| self.hits.at(*p) == Some(h)) {
                    return Did::Click(h, 1);
                }
            }
            Event::MouseUp { p, button: Button::Right, .. } => {
                if let Some(h) = self.hits.at(*p) {
                    return Did::Right(h.clone(), *p);
                }
            }
            _ => {}
        }
        Did::Nothing
    }

    #[cfg(feature = "test-hook")]
    pub fn targets(&self) -> Vec<(String, Rect)> {
        self.hits.iter().map(|(r, h)| (format!("{h:?}"), *r)).collect()
    }
}

/// An area whose contents are higher than it.
#[derive(Default)]
pub struct Scroll {
    pub top: f32,
    pub content: f32,
    pub area: Rect,
    bar: Option<Rect>,
    drag: bool,
    hot: bool,
}

impl Scroll {
    /// Before the contents: how high they were last time bounds where it is. Returns the y of their top.
    pub fn begin(&mut self, area: Rect) -> f32 {
        self.area = area;
        self.top = self.top.clamp(0.0, (self.content - area.h).max(0.0));
        area.y - self.top
    }

    /// After the contents (their height), outside of their clip: draws the bar.
    pub fn end(&mut self, c: &mut Canvas, content: f32, id: &'static str) {
        self.content = content;
        self.bar = c.scroll_bar(self.area, content, self.top, St::new(self.hot, self.drag), &("scroll", id));
    }

    fn to(&mut self, y: f32) {
        let max = (self.content - self.area.h).max(0.0);
        let h = (self.area.h * self.area.h / self.content.max(1.0)).max(36.0);
        self.top = ((y - self.area.y - h / 2.0) / (self.area.h - h).max(1.0) * max).clamp(0.0, max);
    }

    /// Shows a part of the contents (`y` from their top) whole.
    pub fn reveal(&mut self, y: f32, h: f32) {
        self.top = self.top.min(y).max(y + h - self.area.h).max(0.0);
    }

    /// The wheel, Page Up and Down, Home and End, the bar. True: it was for it.
    pub fn event(&mut self, ev: &Event, cx: &mut Cx) -> bool {
        let max = (self.content - self.area.h).max(0.0);
        let page = (self.area.h * 0.9).max(60.0);
        let old = self.top;
        match ev {
            Event::Wheel { dy, p, .. } if self.area.contains(*p) => self.top = (self.top - dy * 96.0).clamp(0.0, max),
            Event::Key { vk: 0x21, .. } => self.top = (self.top - page).max(0.0),
            Event::Key { vk: 0x22, .. } => self.top = (self.top + page).min(max),
            Event::Key { vk: 0x24, .. } => self.top = 0.0,
            Event::Key { vk: 0x23, .. } => self.top = max,
            Event::MouseDown { p, button: Button::Left, .. } if self.bar.is_some_and(|b| b.contains(*p)) => {
                self.drag = true;
                self.to(p.y);
                cx.repaint();
                return true;
            }
            Event::MouseMove { p, .. } if self.drag => {
                self.to(p.y);
                cx.repaint();
                return true;
            }
            Event::MouseMove { p, .. } => {
                let hot = self.bar.is_some_and(|b| b.contains(*p));
                if hot != self.hot {
                    self.hot = hot;
                    cx.repaint();
                }
                return hot;
            }
            Event::MouseUp { .. } if self.drag => {
                self.drag = false;
                cx.repaint();
                return true;
            }
            // (Alt+Tab while it is held: its release never comes here)
            Event::Active(false) => {
                self.drag = false;
                return false;
            }
            _ => return false,
        }
        if self.top != old {
            cx.repaint();
        }
        matches!(ev, Event::Wheel { .. }) || self.top != old
    }

    /// The bar is under the pointer (the window is not moved from there).
    pub fn over(&self, p: Pt) -> bool {
        self.drag || self.bar.is_some_and(|b| b.contains(p))
    }
}

/// A popup menu. The page keeps it while it is open, draws it in `Page::above`, and gives it every event first.
pub struct Menu<A> {
    at: Pt,
    lines: Vec<Option<MenuLine<A>>>,
    hot: Option<usize>,
    rects: Vec<Rect>,
}

pub struct MenuLine<A> {
    pub icon: Option<&'static Icon>,
    pub label: String,
    pub keys: &'static str,
    pub ticked: bool,
    pub danger: bool,
    pub off: bool,
    pub act: A,
}

pub fn item<A>(icon: Option<&'static Icon>, label: impl Into<String>, act: A) -> MenuLine<A> {
    MenuLine { icon, label: label.into(), keys: "", ticked: false, danger: false, off: false, act }
}

impl<A> MenuLine<A> {
    pub fn keys(self, keys: &'static str) -> Self {
        MenuLine { keys, ..self }
    }
    pub fn ticked(self, ticked: bool) -> Self {
        MenuLine { ticked, ..self }
    }
    pub fn danger(self) -> Self {
        MenuLine { danger: true, ..self }
    }
    pub fn off(self, off: bool) -> Self {
        MenuLine { off, ..self }
    }
}

/// What an event did to an open menu.
pub enum Menued<A> {
    Open,
    /// Closed without a choice.
    Shut,
    Chosen(A),
}

impl<A: Clone> Menu<A> {
    /// `None`: a line of separation.
    pub fn new(at: Pt, lines: Vec<Option<MenuLine<A>>>) -> Menu<A> {
        Menu { at, lines, hot: None, rects: vec![] }
    }

    /// Opened with the keyboard: it is on a line from the start, the one in use when there is one.
    pub fn keyed(self, yes: bool) -> Menu<A> {
        let can = |i: &usize| self.lines[*i].as_ref().is_some_and(|l| !l.off);
        let ticked = |i: &usize| self.lines[*i].as_ref().is_some_and(|l| l.ticked && !l.off);
        let all = 0..self.lines.len();
        let hot = if yes { all.clone().find(ticked).or_else(|| all.clone().find(can)) } else { None };
        Menu { hot, ..self }
    }

    pub fn paint(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let items: Vec<MenuItem> = self
            .lines
            .iter()
            .map(|l| match l {
                Some(l) => MenuItem { label: &l.label, icon: l.icon, keys: l.keys, ticked: l.ticked, danger: l.danger, off: l.off },
                None => MenuItem::new(""),
            })
            .collect();
        let ids: Vec<(&str, usize)> = (0..items.len()).map(|i| ("menu", i)).collect();
        self.rects = c.menu(self.at, (w, h), &items, self.hot, &ids);
    }

    fn line_at(&self, p: Pt) -> Option<usize> {
        self.rects.iter().position(|r| r.contains(p)).filter(|i| self.lines[*i].as_ref().is_some_and(|l| !l.off))
    }

    pub fn event(&mut self, ev: &Event, cx: &mut Cx) -> Menued<A> {
        let real: Vec<usize> = (0..self.lines.len()).filter(|i| self.lines[*i].as_ref().is_some_and(|l| !l.off)).collect();
        let act = |i: usize| self.lines[i].as_ref().map(|l| l.act.clone());
        match ev {
            Event::MouseMove { p, .. } => {
                let hot = self.line_at(*p);
                if hot.is_some() && hot != self.hot {
                    self.hot = hot;
                    cx.repaint();
                }
            }
            Event::MouseDown { p, .. } if !self.rects.iter().any(|r| r.contains(*p)) => {
                cx.repaint();
                return Menued::Shut;
            }
            Event::MouseUp { p, .. } => {
                if let Some(a) = self.line_at(*p).and_then(act) {
                    cx.repaint();
                    return Menued::Chosen(a);
                }
            }
            Event::Key { vk, repeat, .. } => {
                cx.handled();
                cx.repaint();
                let at = self.hot.and_then(|h| real.iter().position(|r| *r == h));
                let n = real.len().max(1);
                match vk {
                    0x26 => self.hot = real.get(at.map_or(n - 1, |a| (a + n - 1) % n)).copied(),
                    0x28 => self.hot = real.get(at.map_or(0, |a| (a + 1) % n)).copied(),
                    // (not the press that opened it, still held)
                    0x0D | 0x20 if !repeat => {
                        if let Some(a) = self.hot.and_then(act) {
                            return Menued::Chosen(a);
                        }
                    }
                    0x1B | 0x12 => return Menued::Shut,
                    _ => {}
                }
            }
            Event::Wheel { .. } | Event::Active(false) | Event::Resized | Event::Close => {
                cx.repaint();
                return Menued::Shut;
            }
            _ => {}
        }
        Menued::Open
    }

    #[cfg(feature = "test-hook")]
    pub fn targets(&self) -> Vec<(String, Rect)> {
        self.lines.iter().zip(&self.rects).filter_map(|(l, r)| l.as_ref().map(|l| (format!("Menu:{}", l.label), *r))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_opened_with_the_keyboard_is_on_a_line() {
        let menu = |ticked: bool| {
            Menu::new(plume_ui::pt(0.0, 0.0), vec![Some(item(None, "a", 1).off(true)), None, Some(item(None, "b", 2)), Some(item(None, "c", 3).ticked(ticked))])
        };
        assert_eq!((menu(false).keyed(true).hot, menu(true).keyed(true).hot, menu(true).keyed(false).hot), (Some(2), Some(3), None));
    }
}
