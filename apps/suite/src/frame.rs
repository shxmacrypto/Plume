//! What surrounds the pages: the sidebar (Apps, Today, the four pages of Settings, then the version and the links),
//! the window's buttons, the list of languages, the dialogs and the short messages. All of it drawn by the shared
//! controls (`plume_ui::parts`).

use crate::{
    apps::ALL,
    i18n::fill,
    pages::tr,
    ui::{Hub, Id, SUITE_LOGO, Tab, Upd, png},
};
use plume_ui::{
    Align, Btn, Canvas, Font, PaintCx, Rect, St, Tone, icons,
    icons::{Icon, Part},
    parts::{self, MenuItem, NAV_H, Role, SIDEBAR_W, TITLE_H, Word, word},
    pt, rect,
};

/// The sidebar of a narrow window: its icons only.
pub const NARROW_W: f32 = 60.0;
/// Below this width, the sidebar keeps only its icons.
const NARROW: f32 = 820.0;

/// The hub's own icons (the others are the kit's).
pub mod ic {
    use super::*;
    use Part::{C, P, R};

    pub const TODAY: Icon = Icon { name: "suite_today", vb: 16.0, parts: &[C(8.0, 8.0, 5.8), P("M8 4.8V8l2.3 1.5")] };
    pub const LOOK: Icon = Icon {
        name: "suite_look",
        vb: 16.0,
        parts: &[
            P("M8 2.2a5.8 5.8 0 1 0 0 11.6c1.3 0 1.6-.9 1.2-1.8-.5-1.1.2-2 1.4-2h1.4c1 0 1.8-.7 1.8-1.9C13.8 4.6 11.2 2.2 8 2.2z"),
            P("M5 7.2h.01M7.3 4.9h.01M10.3 5.6h.01"),
        ],
    };
    pub const START: Icon = Icon { name: "suite_start", vb: 16.0, parts: &[P("M8 2.2v5.6"), P("M4.6 4.4a5.2 5.2 0 1 0 6.8 0")] };
    pub const MOVE: Icon = Icon { name: "suite_move", vb: 16.0, parts: &[P("M2.5 5.5h10M9.8 2.8l2.7 2.7-2.7 2.7M13.5 11h-10M6.2 8.3 3.5 11l2.7 2.7")] };
    pub const REPAIR: Icon = Icon {
        name: "suite_repair",
        vb: 16.0,
        parts: &[P("M13.4 4.7a3.4 3.4 0 0 1-4.6 4.2L5 12.7a1.4 1.4 0 0 1-2-2l3.9-3.8a3.4 3.4 0 0 1 4.2-4.5L9 4.5l.6 1.9 1.9.5z")],
    };
    pub const UPDATE: Icon = Icon { name: "suite_update", vb: 16.0, parts: &[C(8.0, 8.0, 6.0), P("M8 5v5.2M5.8 8.2 8 10.4l2.2-2.2")] };
    pub const DONE: Icon = Icon { name: "suite_done", vb: 16.0, parts: &[C(8.0, 8.0, 6.0), P("m5.3 8.2 1.9 1.9 3.6-3.8")] };
    pub const WARN: Icon = Icon { name: "suite_warn", vb: 16.0, parts: &[P("M8 2.2 14.3 13H1.7z"), P("M8 6.3v3M8 11.2h.01")] };
    pub const DESKTOP: Icon = Icon { name: "suite_desktop", vb: 16.0, parts: &[R(2.0, 3.0, 12.0, 8.5, 1.5), P("M6 14h4M8 11.5V14")] };
}

impl Hub {
    /// How a control is now, for the kit.
    pub fn st(&self, id: &Id) -> St {
        St::of(id, self.hover.as_ref(), self.pressed.as_ref())
    }

    /// Registers a control: the part that shows, when it is drawn in the scrolled area.
    pub fn place(&mut self, r: Rect, id: Id) {
        let r = if self.scrolled { r.intersect(&self.view) } else { r };
        if !r.is_empty() {
            self.hits.add(r, id);
        }
    }

    /// A button of the kit; `id` None: shown, not usable now.
    pub fn btn(&mut self, c: &mut Canvas, r: Rect, b: &Btn, id: Option<Id>) {
        match id {
            Some(id) => {
                c.btn(r, b, self.st(&id), &id);
                self.place(r, id);
            }
            None => c.btn(r, b, St::default().off(true), &("off", b.label, r.x as i32, r.y as i32)),
        }
    }

    pub fn button(&mut self, c: &mut Canvas, r: Rect, label: &str, primary: bool, id: Option<Id>) {
        let b = Btn::new(label);
        self.btn(c, r, &if primary { b.primary() } else { b }, id);
    }

    /// A quiet link: words that light up under the pointer. Returns its width.
    pub fn link(&mut self, c: &mut Canvas, x: f32, y: f32, label: &str, id: Id) -> f32 {
        let t = self.theme.clone();
        let w = c.text_width(label, Font::Small).ceil() + 2.0;
        let r = rect(x, y, w, 22.0);
        let st = self.st(&id);
        let hot = c.ease(&id, 0, st.hot as u8 as f32, 0.13);
        c.note(r.inset_xy(-4.0, 0.0), Role::Button, label, st, &id);
        c.secret(|c| c.text(label, r, Font::Small, t.t2.mix(t.t1, hot), Align::Left));
        if hot > 0.0 {
            c.hline(r.x, r.bottom() - 4.0, w - 2.0, t.t1.fade(0.5 * hot));
        }
        self.place(r, id);
        w
    }

    /// The logo of an app (its place in `ALL`), or Plume Suite's ([`SUITE_LOGO`]).
    pub fn logo(&mut self, c: &mut Canvas, k: usize, r: Rect) {
        let wic = c.gfx.wic.clone();
        c.image(100 + k as u64, r, 1.0, || png(&wic, k));
    }

    /// The width of the sidebar in a window `w` wide.
    pub fn side_w(w: f32) -> f32 {
        if w < NARROW { NARROW_W } else { SIDEBAR_W }
    }

    /// The sidebar: where one goes, and at its foot the version, the check and the links, quietly.
    pub fn paint_side(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let t = self.theme.clone();
        let w = Self::side_w(cx.w);
        let wide = w > NARROW_W;
        if wide {
            c.sidebar(cx.h);
            c.app_name(18.0, w - 30.0, self.s.title, cx.active, 100 + SUITE_LOGO as u64, || png(&self.gfx.wic, SUITE_LOGO));
        } else {
            c.fill(rect(0.0, 0.0, w, cx.h), t.bg2);
            c.vline(w, 0.0, cx.h, t.sep);
            self.logo(c, SUITE_LOGO, rect((w - 22.0) / 2.0, 12.0, 22.0, 22.0));
        }
        let todo = self.notices().len();
        let badge = if todo > 0 && self.tab != Tab::Apps { todo.to_string() } else { String::new() };
        let entries: [(&Icon, &str, Id); 6] = [
            (&icons::VIEW_GRID, tr("Apps"), Id::Tab(0)),
            (&ic::TODAY, tr("Today"), Id::Tab(1)),
            (&ic::LOOK, tr("Appearance"), Id::Sub(0)),
            (&ic::START, tr("Startup and shortcuts"), Id::Sub(1)),
            (&ic::MOVE, tr("Move to another PC"), Id::Sub(2)),
            (&ic::REPAIR, tr("Repair"), Id::Sub(3)),
        ];
        let here = match self.tab {
            Tab::Apps => Id::Tab(0),
            Tab::Today => Id::Tab(1),
            Tab::Settings => Id::Sub(self.sub),
        };
        let mut y = TITLE_H + 14.0;
        for (icon, label, id) in entries {
            if id == Id::Sub(0) {
                y += 10.0;
                if wide {
                    c.text(tr("Settings"), rect(24.0, y, w - 40.0, 20.0), Font::SmallBold, t.t3, Align::Left);
                    y += 26.0;
                } else {
                    c.hline(16.0, y, w - 32.0, t.sep);
                    y += 12.0;
                }
            }
            let st = self.st(&id).on(id == here);
            let r = if wide { rect(10.0, y, w - 20.0, NAV_H) } else { rect((w - 40.0) / 2.0, y, 40.0, NAV_H) };
            if wide {
                c.nav(r, icon, label, if id == Id::Tab(0) { &badge } else { "" }, st, &id);
                // a long name, cut by the sidebar: whole in its tooltip
                if c.text_width(label, Font::BodyBold) > r.w - 54.0 {
                    c.tip(r, label, &("nav", id));
                }
            } else {
                c.btn(r, &Btn::round(icon, label), st, &id);
            }
            self.hits.add(r, id);
            y += NAV_H + 4.0;
        }
        self.paint_foot(c, cx, w, wide, y);
    }

    /// The version and where the updates are, in words.
    fn status_line(&self) -> String {
        let v = plume_update::SUITE_VERSION;
        let s = self.s;
        match &self.upd {
            Upd::Dev => fill(s.dev_build, &[("v", v)]),
            Upd::Checking => s.checking.to_string(),
            Upd::Offline => fill(s.offline, &[("v", v)]),
            Upd::UpToDate => fill(s.up_to_date, &[("v", v)]),
            _ => format!("Plume Suite {v}"),
        }
    }

    fn can_check(&self) -> bool {
        matches!(self.upd, Upd::UpToDate | Upd::Offline)
    }

    /// The foot of the sidebar, from the bottom up, as far as `free` (where the entries end).
    fn paint_foot(&mut self, c: &mut Canvas, cx: &PaintCx, w: f32, wide: bool, free: f32) {
        let t = self.theme.clone();
        let s = self.s;
        if !wide {
            let r = rect((w - 40.0) / 2.0, cx.h - NAV_H - 14.0, 40.0, NAV_H);
            c.btn(r, &Btn::round(&icons::MORE, word(Word::More)), self.st(&Id::Foot).on(self.foot_open), &Id::Foot);
            self.hits.add(r, Id::Foot);
            return;
        }
        let (x, iw) = (24.0, w - 40.0);
        let links = [(s.whats_new, Id::WhatsNew), (s.notes, Id::Notes), (s.website, Id::Site), (plume_ui::lang::current().name(), Id::Language)];
        // the links side by side, on as many lines as it takes
        let (mut lx, mut row, mut at) = (0.0, 0, Vec::new());
        for (label, _) in &links {
            let lw = c.text_width(label, Font::Small).ceil() + 2.0;
            if lx > 0.0 && lx + lw > iw {
                lx = 0.0;
                row += 1;
            }
            at.push((lx, row));
            lx += lw + 14.0;
        }
        let status = self.status_line();
        let sh = c.text_height(&status, iw, Font::Small);
        let check = self.can_check();
        let links_h = (row + 1) as f32 * 22.0;
        let h = 14.0 + sh + if check { 24.0 } else { 0.0 } + 8.0 + links_h;
        // (a low window: the links stay, the version gives way)
        let y = cx.h - 14.0 - links_h;
        if cx.h - 14.0 - h >= free + 8.0 {
            let mut sy = cx.h - 14.0 - h;
            c.hline(x, sy, iw, t.sep);
            sy += 14.0;
            c.text_block(&status, rect(x, sy, iw, sh), Font::Small, t.t3);
            if check {
                self.link(c, x, sy + sh + 2.0, s.check_now, Id::Check);
            }
        }
        for ((label, id), (lx, row)) in links.into_iter().zip(at) {
            self.link(c, x + lx, y + row as f32 * 22.0, label, id);
        }
    }

    /// The window's three buttons.
    pub fn paint_caption(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let ids = [Id::Min, Id::Max, Id::Close];
        let hot = ids.iter().position(|h| self.hover == Some(*h) || self.pressed == Some(*h));
        for (r, id) in c.window_buttons(cx.w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    /// The title bar of the screens without a sidebar (what's new, the first launch).
    pub fn paint_head(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let t = self.theme.clone();
        c.gradient_v(rect(0.0, 0.0, cx.w, TITLE_H), t.hdr1, t.hdr2);
        c.app_name(18.0, 240.0, self.s.title, cx.active, 100 + SUITE_LOGO as u64, || png(&self.gfx.wic, SUITE_LOGO));
        self.paint_caption(c, cx);
    }

    /// The scroll bar of the page that shows.
    pub fn paint_scrollbar(&mut self, c: &mut Canvas) {
        let mut st = self.st(&Id::Scroll);
        st.down |= self.drag_scroll.is_some();
        if let Some(r) = c.scroll_bar(self.view, self.content_h, self.scroll, st, &Id::Scroll) {
            self.hits.add(r, Id::Scroll);
        }
    }

    /// The menu of the narrow sidebar's foot: the version, the check, the links.
    pub fn paint_foot_menu(&mut self, c: &mut Canvas, cx: &PaintCx) {
        if !self.foot_open {
            return;
        }
        self.hits.add(rect(0.0, 0.0, cx.w, cx.h), Id::LangDim);
        let s = self.s;
        let status = self.status_line();
        let mut items = vec![(MenuItem { off: true, ..MenuItem::new(&status) }, Id::DialogDim)];
        if self.can_check() {
            items.push((MenuItem::new(s.check_now), Id::Check));
        }
        items.push((MenuItem::default(), Id::DialogDim));
        items.extend([(s.whats_new, Id::WhatsNew), (s.notes, Id::Notes), (s.website, Id::Site)].map(|(l, id)| (MenuItem::new(l), id)));
        items.push((MenuItem::default(), Id::DialogDim));
        items.push((MenuItem::new(plume_ui::lang::current().name()), Id::Language));
        self.menu_of(c, cx, pt(NARROW_W - 4.0, cx.h - 14.0), &items);
    }

    /// A menu of the kit and its places.
    pub fn menu_of(&mut self, c: &mut Canvas, cx: &PaintCx, at: plume_ui::Pt, items: &[(MenuItem, Id)]) {
        let (list, ids): (Vec<MenuItem>, Vec<Id>) = items.iter().copied().unzip();
        let hot = ids.iter().position(|id| self.hover == Some(*id));
        for (k, r) in c.menu(at, (cx.w, cx.h), &list, hot, &ids).into_iter().enumerate() {
            if !r.is_empty() {
                self.hits.add(r, if list[k].off { Id::DialogDim } else { ids[k] });
            }
        }
    }

    /// The list of languages, next to the link that opens it: Windows' language, then each language by its own name.
    pub fn paint_languages(&mut self, c: &mut Canvas, cx: &PaintCx) {
        if !self.lang_open {
            return;
        }
        self.hits.add(rect(0.0, 0.0, cx.w, cx.h), Id::LangDim);
        let chosen = self.lang_choice.map_or(0, |l| l as usize + 1);
        let names = std::iter::once(self.s.lang_auto).chain(plume_ui::lang::ALL.iter().map(|l| l.2));
        let items: Vec<(MenuItem, Id)> = names.enumerate().map(|(i, n)| (MenuItem { ticked: i == chosen, ..MenuItem::new(n) }, Id::Lang(i))).collect();
        self.menu_of(c, cx, self.lang_at, &items);
    }

    /// Removing an application, what Windows will ask before "Set as default", or a page's question: a dialog of the
    /// kit, Cancel then the answer (red when it takes something away) on the right.
    pub fn paint_confirm(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let s = self.s;
        let (text, ok, danger) = match (&self.asking, self.confirm, self.explain) {
            (Some(a), ..) => (a.text.clone(), a.ok.clone(), a.danger),
            (None, Some(i), _) => {
                let users: Vec<&str> = ALL[i].needed_by().iter().map(|a| a.name()).collect();
                let text = if users.is_empty() {
                    fill(s.confirm_remove, &[("app", ALL[i].name())])
                } else {
                    fill(s.confirm_remove_needed, &[("app", ALL[i].name()), ("users", &users.join(", "))])
                };
                (text, s.remove.to_string(), true)
            }
            (None, None, Some(i)) => (fill(s.default_explain, &[("app", ALL[i].name())]), s.continue_.to_string(), false),
            _ => return,
        };
        let t = self.theme.clone();
        let (title, body) = text.split_once("\n\n").unwrap_or((text.as_str(), ""));
        let w = (cx.w - 48.0).min(460.0);
        let iw = w - 48.0;
        let th = c.text_height(title, iw, Font::Large);
        let bh = if body.is_empty() { 0.0 } else { c.text_height(body, iw, Font::Body) + 10.0 };
        let r = c.sheet(cx.w, cx.h, w, 24.0 + th + bh + 24.0 + parts::BTN_H + 24.0, &"confirm");
        self.hits.add(rect(0.0, 0.0, cx.w, cx.h), Id::DialogDim);
        c.text_block(title, rect(r.x + 24.0, r.y + 24.0, iw, th), Font::Large, t.t1);
        if !body.is_empty() {
            c.text_block(body, rect(r.x + 24.0, r.y + 24.0 + th + 10.0, iw, bh - 10.0), Font::Body, t.t2);
        }
        let by = r.bottom() - 24.0 - parts::BTN_H;
        let yes = Btn::new(&ok).tone(if danger { Tone::Danger } else { Tone::Accent });
        let no = Btn::new(s.cancel);
        let (ow, cw) = (c.btn_w(&yes), c.btn_w(&no));
        self.btn(c, rect(r.right() - 24.0 - ow - 10.0 - cw, by, cw, parts::BTN_H), &no, Some(Id::DialogCancel));
        self.btn(c, rect(r.right() - 24.0 - ow, by, ow, parts::BTN_H), &yes, Some(Id::DialogOk));
    }

    pub fn paint_toast(&mut self, c: &mut Canvas, cx: &PaintCx) {
        if let Some((text, _)) = &self.toast {
            c.toast(cx.w, cx.h, None, text, &"toast");
        }
    }
}
