//! The frame of the window: sidebar, caption buttons, menus, dialogs, messages, and the small widgets the pages
//! share (buttons, pills, the scrollbar).

use super::{
    App, Hit, MenuAct, Modal, Page, SIDEBAR_W,
    draw::{self, ic},
};
use crate::{
    i18n::{fill, tr},
    model,
    sys::Why,
};
use plume_ui::{
    Align, Btn, Canvas, Color, EditStyle, Font, PaintCx, Rect, St, Tone, icons,
    icons::Icon,
    parts::{self, MenuItem, PAGE_PAD},
    pt, rect,
};

impl App {
    pub fn hovered(&self, h: &Hit) -> bool {
        self.hover.as_ref() == Some(h)
    }

    /// How a control is now, for the kit.
    pub fn st(&self, hit: &Hit) -> St {
        St::of(hit, self.hover.as_ref(), self.pressed.as_ref())
    }

    /// A button at `r`; nothing to click when it is `off`.
    pub fn button(&mut self, c: &mut Canvas, r: Rect, b: &Btn, off: bool, hit: Hit) {
        c.btn(r, b, self.st(&hit).off(off), &hit);
        if !off {
            self.hits.add(r, hit);
        }
    }

    /// The vertical scrollbar of a scrolled area (`area`: where the content shows).
    pub fn scrollbar(&mut self, c: &mut Canvas, area: Rect) {
        let mut st = self.st(&Hit::Scrollbar);
        st.down |= self.drag_scroll.is_some();
        if let Some(r) = c.scroll_bar(area, self.content_h, self.scroll(), st, &Hit::Scrollbar) {
            self.hits.add(r, Hit::Scrollbar);
        }
    }

    pub fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let p = self.pal.clone();
        c.skin(&p.skin);
        self.hits.clear();
        c.clear(p.bg);
        let (w, h) = (cx.w, cx.h);
        let page = rect(SIDEBAR_W, 0.0, w - SIDEBAR_W, h);
        self.view_h = h;
        match self.page {
            Page::Apps => self.paint_apps(c, page),
            Page::Perf => self.paint_perf(c, page),
            Page::Startup => self.paint_startup(c, page),
            Page::Settings => self.paint_settings(c, page),
        }
        self.paint_sidebar(c, rect(0.0, 0.0, SIDEBAR_W, h), cx.active);
        self.paint_caption(c, w, cx);
        self.paint_menu(c, w, h);
        self.paint_modal(c, w, h);
        self.paint_toast(c, w, h);
        self.place_edit();
    }

    /// The single text field of the window: the search box of the Apps page, or the one of "Run new task".
    fn place_edit(&mut self) {
        let p = self.pal.clone();
        let want = match (self.edit_for, self.search_rect) {
            (Some("search"), Some(r)) if self.page == super::Page::Apps && self.modal.is_none() => Some((r, 36.0, self.query.clone())),
            (Some("run"), _) => self.run_rect.filter(|_| matches!(self.modal, Some(Modal::Run { .. }))).map(|r| (r, 12.0, self.run_text.clone())),
            _ => None,
        };
        match want {
            Some((r, left, text)) => {
                let search = self.edit_for == Some("search");
                let inner = rect(r.x + left, r.y + 5.0, r.w - left - if search { 30.0 } else { 12.0 }, r.h - 10.0);
                if self.edit_shown != self.edit_for {
                    let style = EditStyle {
                        fg: p.t1,
                        bg: p.fill2.over(p.bg),
                        size: 13.0,
                        select: Some((0, text.encode_utf16().count())),
                        placeholder: if search { tr("Search a program, a process or a PID").to_string() } else { String::new() },
                        password: false,
                        multiline: false,
                    };
                    self.win.edit_show(inner, &text, &style);
                    self.win.edit_focus();
                    self.edit_shown = self.edit_for;
                } else {
                    self.win.edit_place(inner);
                }
            }
            None => {
                if self.edit_shown.is_some() {
                    self.win.edit_hide();
                    self.edit_shown = None;
                }
            }
        }
    }

    fn paint_caption(&mut self, c: &mut Canvas, w: f32, cx: &PaintCx) {
        let ids = [Hit::Min, Hit::Max, Hit::Close];
        let hot = ids.iter().position(|h| self.hovered(h) || self.pressed.as_ref() == Some(h));
        let r = c.window_buttons(w, cx.maximized, cx.active, hot, &ids);
        for (r, id) in r.into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    fn paint_sidebar(&mut self, c: &mut Canvas, r: Rect, active: bool) {
        let p = self.pal.clone();
        c.sidebar(r.h);
        let wic = c.gfx.wic.clone();
        c.app_name(18.0, r.w - 30.0, "Plume Task", active, 7, || draw::png(&wic, crate::LOGO));
        let mut y = parts::TITLE_H + 14.0;
        let navs: [(&Icon, &str, Page); 3] =
            [(&ic::APPS, tr("Apps"), Page::Apps), (&ic::PULSE, tr("Performance"), Page::Perf), (&ic::ROCKET, tr("Startup apps"), Page::Startup)];
        for (icon, label, pg) in navs {
            self.nav_row(c, rect(r.x + 10.0, y, r.w - 20.0, parts::NAV_H), icon, label, pg);
            y += parts::NAV_H + 4.0;
        }
        // live numbers, always in sight
        let s = self.sys.clone();
        y += 12.0;
        c.hline(r.x + 24.0, y, r.w - 48.0, p.line);
        y += 16.0;
        let mem_line = fill(tr("{} of {}"), &[&model::size(s.mem_used), &model::size(s.mem_total)]);
        let procs_line = fill(tr("{} processes"), &[&s.procs.to_string()]);
        let gauges: [(&str, f32, String); 2] = [(tr("Processor"), s.cpu, procs_line), (tr("Memory"), s.mem_pct(), mem_line)];
        for (label, v, value) in gauges {
            c.text(label, rect(r.x + 24.0, y, 120.0, 20.0), Font::Small, p.t2, Align::Left);
            c.text(&model::percent(v), rect(r.right() - 104.0, y, 80.0, 20.0), Font::SmallBold, p.t1, Align::Right);
            let bar = rect(r.x + 24.0, y + 24.0, r.w - 48.0, 6.0);
            c.fill_round(bar, 3.0, p.fill);
            let col = level_color(&p, v);
            let k = c.ease(&("gauge", label), 0, (v / 100.0).clamp(0.0, 1.0), 0.5);
            c.fill_round(rect(bar.x, bar.y, bar.w * k, bar.h), 3.0, col);
            c.text(&value, rect(r.x + 24.0, y + 32.0, r.w - 48.0, 20.0), Font::Small, p.t3, Align::Left);
            y += 64.0;
        }
        // settings at the bottom
        self.nav_row(c, rect(r.x + 10.0, r.bottom() - parts::NAV_H - 14.0, r.w - 20.0, parts::NAV_H), &icons::GEAR, tr("Settings"), Page::Settings);
    }

    fn nav_row(&mut self, c: &mut Canvas, row: Rect, icon: &Icon, label: &str, pg: Page) {
        let hit = Hit::Nav(pg);
        c.nav(row, icon, label, "", self.st(&hit).on(self.page == pg), &hit);
        self.hits.add(row, hit);
    }

    /// The title of a page, at the top left. Returns the y where the page goes on.
    pub fn page_title(&mut self, c: &mut Canvas, page: Rect, title: &str, sub: &str) -> f32 {
        c.page_title(page.x + PAGE_PAD, parts::TITLE_H, page.w - 2.0 * PAGE_PAD - 140.0, title, sub)
    }

    fn paint_menu(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(menu) = &self.menu else { return };
        // "End task" in red; in the list of languages, the one in use ticked
        let lang = super::settings_view::lang_code(&self.set.lang);
        let items: Vec<MenuItem> = menu
            .items
            .iter()
            .map(|(label, act)| MenuItem { danger: matches!(act, MenuAct::End), ticked: matches!(act, MenuAct::Lang(l) if *l == lang), ..MenuItem::new(label) })
            .collect();
        let ids: Vec<Hit> = (0..items.len()).map(Hit::MenuItem).collect();
        let hot = ids.iter().position(|h| self.hovered(h));
        for (r, id) in c.menu(pt(menu.x, menu.y), (w, h), &items, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    fn paint_modal(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(modal) = self.modal.clone() else { return };
        let p = self.pal.clone();
        let veil = c.veil(w, h, &"modal");
        // a dialog swallows clicks around it
        self.hits.add(rect(0.0, 0.0, w, h), Hit::Inert);
        let mw = (w - 80.0).min(560.0);
        let x = (w - mw) / 2.0;
        let inner = mw - 48.0;
        match modal {
            Modal::End { name, targets } => {
                let ok = targets.iter().filter(|t| t.ok.is_ok()).count();
                let blocked: Vec<Why> = targets.iter().filter_map(|t| t.ok.err()).collect();
                // the reason something can be done about first: administrator rights
                let why = blocked.iter().find(|w| **w == Why::Elevated).or(blocked.iter().find(|w| **w != Why::Gone)).or(blocked.first()).copied();
                let restart = why == Some(Why::Elevated) && !self.admin;
                let reason = why.map(|w| {
                    tr(match w {
                        Why::Elevated => "It runs as administrator. To end it, open Plume Task as administrator.",
                        Why::System => "It is part of Windows, which protects it.",
                        Why::Service => "It is a Windows service. Services are stopped from Windows' Services app.",
                        Why::Own => "Close its window instead.",
                        Why::Gone => "It has already closed.",
                    })
                });
                let (title, body) = if ok == 0 {
                    (fill(tr("Plume Task can't end {}"), &[&name]), reason.unwrap_or_default().to_string())
                } else if blocked.is_empty() {
                    let body = if targets.len() > 1 {
                        fill(tr("Its {} processes will close. Anything not saved in it will be lost."), &[&targets.len().to_string()])
                    } else {
                        tr("It will close. Anything not saved in it will be lost.").to_string()
                    };
                    (fill(tr("End {}?"), &[&name]), body)
                } else {
                    let body = fill(
                        tr("{} of its {} processes will close; the others can't be ended. {}"),
                        &[&ok.to_string(), &targets.len().to_string(), reason.unwrap_or("")],
                    );
                    (fill(tr("End {}?"), &[&name]), body)
                };
                let bh = c.text_height(&body, inner, Font::Body);
                let mh = 28.0 + 30.0 + 12.0 + bh + 28.0 + 36.0 + 24.0;
                let y = ((h - mh) / 2.0).max(20.0);
                let b = rect(x, y, mw, mh);
                let b = self.dialog_box(c, b, veil);
                let (x, y) = (b.x, b.y);
                let icon = if ok == 0 { &ic::WARN } else { &ic::END };
                c.icon(icon, rect(x + 24.0, y + 32.0, 22.0, 22.0), if ok == 0 { p.orange } else { p.red });
                c.text(&title, rect(x + 54.0, y + 28.0, inner - 28.0, 30.0), Font::Large, p.t1, Align::Left);
                c.text_block(&body, rect(x + 24.0, y + 70.0, inner, bh), Font::Body, p.t2);
                let by = b.bottom() - 24.0 - parts::BTN_H;
                let label = tr("Restart as administrator");
                if ok == 0 && restart {
                    // what helps first: the restart, then Close
                    let rw = c.btn_w(&Btn::new(label));
                    let cw = c.btn_w(&Btn::new(tr("Close")));
                    self.button(c, rect(b.right() - 24.0 - rw, by, rw, parts::BTN_H), &Btn::new(label).primary(), false, Hit::Elevate);
                    self.button(c, rect(b.right() - 24.0 - rw - 10.0 - cw, by, cw, parts::BTN_H), &Btn::new(tr("Close")), false, Hit::ModalCancel);
                } else if ok == 0 {
                    let cw = c.btn_w(&Btn::new(tr("Close")));
                    self.button(c, rect(b.right() - 24.0 - cw, by, cw, parts::BTN_H), &Btn::new(tr("Close")).primary(), false, Hit::ModalCancel);
                } else {
                    let ew = c.btn_w(&Btn::new(tr("End task")));
                    let cw = c.btn_w(&Btn::new(tr("Cancel")));
                    self.button(c, rect(b.right() - 24.0 - ew, by, ew, parts::BTN_H), &Btn::new(tr("End task")).tone(Tone::Danger), false, Hit::ModalOk);
                    self.button(c, rect(b.right() - 24.0 - ew - 10.0 - cw, by, cw, parts::BTN_H), &Btn::new(tr("Cancel")), false, Hit::ModalCancel);
                    if restart {
                        // the others too, with administrator rights: on the left, apart from the answer
                        let rw = c.btn_w(&Btn::new(label));
                        self.button(c, rect(x + 24.0, by, rw, parts::BTN_H), &Btn::new(label), false, Hit::Elevate);
                    }
                }
            }
            Modal::Explorer(_) => {
                let body = tr(
                    "The taskbar, the desktop and the open folder windows close, then come back after a few seconds. Your other programs stay open; a copy of files in progress stops.",
                );
                let bh = c.text_height(body, inner, Font::Body);
                let mh = 28.0 + 30.0 + 12.0 + bh + 28.0 + 36.0 + 24.0;
                let y = ((h - mh) / 2.0).max(20.0);
                let b = self.dialog_box(c, rect(x, y, mw, mh), veil);
                let (x, y) = (b.x, b.y);
                c.icon(&icons::RELOAD, rect(x + 24.0, y + 32.0, 22.0, 22.0), p.accent);
                c.text(tr("Restart Windows Explorer?"), rect(x + 54.0, y + 28.0, inner - 28.0, 30.0), Font::Large, p.t1, Align::Left);
                c.text_block(body, rect(x + 24.0, y + 70.0, inner, bh), Font::Body, p.t2);
                let by = b.bottom() - 24.0 - parts::BTN_H;
                let (ok, no) = (Btn::new(tr("Restart")).primary(), Btn::new(tr("Cancel")));
                let (ow, nw) = (c.btn_w(&ok), c.btn_w(&no));
                self.button(c, rect(b.right() - 24.0 - ow, by, ow, parts::BTN_H), &ok, false, Hit::ModalOk);
                self.button(c, rect(b.right() - 24.0 - ow - 10.0 - nw, by, nw, parts::BTN_H), &no, false, Hit::ModalCancel);
            }
            Modal::Run { admin } => {
                let body = tr("A program, a folder, a document or an internet address: Windows opens it for you.");
                let bh = c.text_height(body, inner, Font::Body);
                // run as administrator already: everything it starts is too, and it is said
                let rights = if self.admin { tr("It will have administrator rights, like Plume Task now.") } else { "" };
                let rh = if self.admin { c.text_height(rights, inner, Font::Small) } else { 24.0 };
                let mh = 28.0 + 30.0 + 12.0 + bh + 16.0 + parts::FIELD_H + 16.0 + rh + 24.0 + 36.0 + 24.0;
                let y = ((h - mh) / 2.0).max(20.0);
                let b = self.dialog_box(c, rect(x, y, mw, mh), veil);
                let (x, y) = (b.x, b.y);
                c.icon(&icons::PLUS, rect(x + 24.0, y + 33.0, 20.0, 20.0), p.accent);
                c.text(tr("Run new task"), rect(x + 54.0, y + 28.0, inner - 28.0, 30.0), Font::Large, p.t1, Align::Left);
                c.text_block(body, rect(x + 24.0, y + 70.0, inner, bh), Font::Body, p.t2);
                let browse = Btn::new(tr("Browse…"));
                let brw = c.btn_w(&browse);
                let f = rect(x + 24.0, y + 70.0 + bh + 16.0, inner - brw - 10.0, parts::FIELD_H);
                let focused = self.edit_for == Some("run");
                c.field(f, tr("Open"), focused, self.st(&Hit::RunField), &Hit::RunField);
                if !focused {
                    c.text(&self.run_text.clone(), rect(f.x + 12.0, f.y, f.w - 24.0, f.h), Font::Body, p.t1, Align::Left);
                }
                self.run_rect = Some(f);
                self.hits.add(f, Hit::RunField);
                self.button(c, rect(f.right() + 10.0, f.y, brw, f.h), &browse, false, Hit::RunBrowse);
                let ry = f.bottom() + 16.0;
                if self.admin {
                    c.text_block(rights, rect(x + 24.0, ry, inner, rh), Font::Small, p.t3);
                } else {
                    let label = tr("With administrator rights (Windows asks you first)");
                    c.text(label, rect(x + 24.0, ry, inner - parts::TOGGLE_W - 12.0, rh), Font::Body, p.t1, Align::Left);
                    let t = rect(x + 24.0 + inner - parts::TOGGLE_W, ry, parts::TOGGLE_W, rh);
                    c.toggle(t, label, self.st(&Hit::RunAdmin).on(admin), &Hit::RunAdmin);
                    self.hits.add(rect(x + 24.0, ry, inner, rh), Hit::RunAdmin);
                }
                let by = b.bottom() - 24.0 - parts::BTN_H;
                let (ok, no) = (Btn::new(tr("Run")).primary(), Btn::new(tr("Cancel")));
                let (ow, nw) = (c.btn_w(&ok), c.btn_w(&no));
                // nothing to start, or Windows is starting it
                let off = self.run_text.trim().is_empty() || self.run_busy.is_some();
                self.button(c, rect(b.right() - 24.0 - ow, by, ow, parts::BTN_H), &ok, off, Hit::ModalOk);
                self.button(c, rect(b.right() - 24.0 - ow - 10.0 - nw, by, nw, parts::BTN_H), &no, false, Hit::ModalCancel);
            }
            Modal::Admin => {
                let body = tr("Only an administrator can change this one. Plume Task can open again with administrator rights; Windows asks you first.");
                let bh = c.text_height(body, inner, Font::Body);
                let mh = 28.0 + 30.0 + 12.0 + bh + 28.0 + 36.0 + 24.0;
                let y = ((h - mh) / 2.0).max(20.0);
                let b = rect(x, y, mw, mh);
                let b = self.dialog_box(c, b, veil);
                let (x, y) = (b.x, b.y);
                c.icon(&ic::WARN, rect(x + 24.0, y + 32.0, 22.0, 22.0), p.orange);
                c.text(tr("Restart as administrator?"), rect(x + 54.0, y + 28.0, inner - 28.0, 30.0), Font::Large, p.t1, Align::Left);
                c.text_block(body, rect(x + 24.0, y + 70.0, inner, bh), Font::Body, p.t2);
                let by = b.bottom() - 24.0 - parts::BTN_H;
                let label = tr("Restart as administrator");
                let rw = c.btn_w(&Btn::new(label));
                let cw = c.btn_w(&Btn::new(tr("Cancel")));
                self.button(c, rect(b.right() - 24.0 - rw, by, rw, parts::BTN_H), &Btn::new(label).primary(), false, Hit::ModalOk);
                self.button(c, rect(b.right() - 24.0 - rw - 10.0 - cw, by, cw, parts::BTN_H), &Btn::new(tr("Cancel")), false, Hit::ModalCancel);
            }
            Modal::Details { title, fields, path } => {
                let kw = 130.0;
                let vw = inner - kw;
                let heights: Vec<f32> = fields.iter().map(|(_, v)| c.text_height(v, vw, Font::Body).min(110.0)).collect();
                let body_h: f32 = heights.iter().map(|h| h + 10.0).sum();
                let mh = (28.0 + 34.0 + 14.0 + body_h + 24.0 + 36.0 + 24.0).min(h - 40.0);
                let y = ((h - mh) / 2.0).max(20.0);
                let b = rect(x, y, mw, mh);
                let b = self.dialog_box(c, b, veil);
                let (x, y) = (b.x, b.y);
                c.icon(&ic::INFO, rect(x + 24.0, y + 33.0, 22.0, 22.0), p.accent);
                c.text(&title, rect(x + 54.0, y + 28.0, inner - 28.0, 32.0), Font::Large, p.t1, Align::Left);
                let mut fy = y + 76.0;
                let bottom = b.bottom() - 24.0 - 36.0 - 16.0;
                c.clip(rect(x, fy, mw, (bottom - fy).max(0.0)));
                for ((k, v), vh) in fields.iter().zip(heights) {
                    if fy > bottom {
                        break;
                    }
                    c.text(k, rect(x + 24.0, fy, kw - 10.0, 20.0), Font::Small, p.t3, Align::Left);
                    c.clip(rect(x + 24.0 + kw, fy, vw, vh));
                    c.text_block(v, rect(x + 24.0 + kw, fy + 1.0, vw, vh), Font::Body, p.t1);
                    c.unclip();
                    fy += vh + 10.0;
                }
                c.unclip();
                let by = b.bottom() - 24.0 - parts::BTN_H;
                let cw = c.btn_w(&Btn::new(tr("Close")));
                self.button(c, rect(b.right() - 24.0 - cw, by, cw, parts::BTN_H), &Btn::new(tr("Close")).primary(), false, Hit::ModalCancel);
                if path.is_some() {
                    let lw = c.btn_w(&Btn::new(tr("Open file location")).icon(&icons::FOLDER));
                    self.button(
                        c,
                        rect(b.right() - 24.0 - cw - 10.0 - lw, by, lw, parts::BTN_H),
                        &Btn::new(tr("Open file location")).icon(&icons::FOLDER),
                        false,
                        Hit::ModalAlt,
                    );
                }
            }
        }
    }

    fn dialog_box(&mut self, c: &mut Canvas, b: Rect, veil: f32) -> Rect {
        let b = c.sheet_at(b, veil);
        self.hits.add(b, Hit::Inert);
        b
    }

    fn paint_toast(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some((t, _)) = self.toast.clone() else { return };
        let r = c.toast(w, h, None, &t, &Hit::Toast);
        self.hits.add(r, Hit::Toast);
    }
}

impl App {
    /// An empty page or list: an icon, a title, one line, and (when there is something to do) one primary button.
    pub fn empty_state(&mut self, c: &mut Canvas, r: Rect, icon: &Icon, title: &str, line: &str, button: Option<(&str, Hit)>) {
        let y = c.empty(r, icon, title, line);
        if let Some((label, hit)) = button {
            let b = Btn::new(label).primary();
            let bw = c.btn_w(&b);
            self.button(c, rect(r.x + (r.w - bw) / 2.0, y, bw, parts::BTN_H), &b, false, hit);
        }
    }
}

/// Green, orange or red for a load between 0 and 100.
pub fn level_color(p: &super::Pal, v: f32) -> Color {
    if v >= 85.0 {
        p.red
    } else if v >= 60.0 {
        p.orange
    } else {
        p.accent
    }
}
