//! The window's parts: title bar, start screen, media bin, preview (drawn from the clips' frames, with the handles
//! of the selected picture), the menus, the dialogs (export, shortcuts, settings), the toast.

use super::{
    App, BinTab, Dialog, ExportState, Handle, Hit, Look, Screen, TOP_H, Tools, draw, draw::ic, lang_choices, lang_index, props::ASPECTS, text_presets,
};
use crate::{
    export,
    ffmpeg::fit_box,
    i18n::{fill, tr},
    model::{self, MediaKind, TrackKind, clock, timecode},
    preview::{self, Key, Player},
    render, title,
};
use plume_ui::{
    Align, Btn, Canvas, Color, EditStyle, Font, PaintCx, Rect, Role, St, Tone, icons,
    icons::Icon,
    parts::{self, BTN_H, CAPTION_W, MenuItem, PAGE_PAD},
    pt, rect,
};
use std::path::PathBuf;

pub const PAD: f32 = 12.0;
pub const GAP: f32 = 10.0;
pub const BIN_W: f32 = 300.0;
pub const PROPS_W: f32 = 320.0;
/// Corners of a picture of the bin and of the start screen.
const PIC_R: f32 = 9.0;
const WHITE: Color = Color::hex(0xffffff);
const BLACK: Color = Color::hex(0x000000);

impl App {
    pub fn hovered(&self, h: &Hit) -> bool {
        self.hover.as_ref() == Some(h)
    }

    /// How a control is now, for the kit.
    pub fn st(&self, hit: &Hit) -> St {
        St::of(hit, self.hover.as_ref(), self.pressed.as_ref())
    }

    pub fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let p = self.pal.clone();
        c.skin(&p.skin);
        self.hits.clear();
        c.clear(p.bg);
        let (w, h) = (cx.w, cx.h);
        cx.animate |= self.advance_play();
        let mut fields: Vec<(&'static str, Rect)> = Vec::new();
        self.paint_top(c, w, cx.active);
        match self.screen {
            Screen::Start => self.paint_start(c, rect(0.0, TOP_H, w, h - TOP_H)),
            Screen::Edit => {
                let mut body = rect(PAD, TOP_H, w - 2.0 * PAD, h - TOP_H - PAD);
                let tl_h = (body.h * 0.45).clamp(260.0, 480.0);
                let tl = body.cut_bottom(tl_h);
                body.h -= GAP;
                let bin = body.cut_left(BIN_W);
                body.cut_left(GAP);
                let props = body.cut_right(PROPS_W);
                body.cut_right(GAP);
                self.paint_bin(c, bin);
                self.paint_preview(c, body);
                self.paint_props(c, props, &mut fields);
                self.paint_timeline(c, tl);
            }
        }
        let ids = [Hit::Min, Hit::Max, Hit::Close];
        let hot = ids.iter().position(|h| self.hovered(h) || self.pressed.as_ref() == Some(h));
        for (r, id) in c.window_buttons(w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
        if let Some(d) = self.dialog {
            self.paint_dialog(c, d, w, h);
        }
        self.paint_menus(c, w, h);
        if let Some((text, _)) = self.toast.clone() {
            if self.toast_file.is_some() {
                let show = Hit::Action("toast_show");
                let (r, q) = c.toast_act(w, h, None, &text, tr("Show in folder"), self.st(&show), &Hit::Toast, &show);
                self.hits.add(r, Hit::Toast);
                self.hits.add(q, show);
            } else {
                let r = c.toast(w, h, None, &text, &Hit::Toast);
                self.hits.add(r, Hit::Toast);
            }
        }
        self.place_edit(&fields);
    }

    /// Moves the playhead while playing or shuttling; `true`: it goes on.
    pub fn advance_play(&mut self) -> bool {
        let mut more = false;
        if let Some(pl) = &mut self.player {
            let (f, ended) = pl.tick();
            self.playhead = f;
            if let Some(v) = &self.voice {
                // the voice goes on over the parts of a long edit, and past its end
                if ended {
                    let (at, next) = (v.at + (v.seconds() * self.project.fps()) as i64, pl.more);
                    pl.stop();
                    let (w, h) = self.play_size();
                    self.player = if next { Player::start(&self.project, at, w, h, true) } else { None };
                    self.playhead = at;
                }
                more = true;
            } else if ended && pl.more {
                // a long edit plays a part at a time
                self.playhead = pl.from + pl.len;
                let (w, h) = self.play_size();
                self.stop_play();
                self.player = Player::start(&self.project, self.playhead, w, h, super::muted());
                more = true;
            } else if ended {
                self.stop_play();
                self.playhead = self.project.duration();
            } else {
                more = true;
            }
        } else if let Some(v) = &self.voice {
            self.playhead = v.at + (v.seconds() * self.project.fps()) as i64;
            more = true;
        } else if self.shuttle != 0.0 {
            let (at, from) = self.shuttle_at;
            let f = from + (at.elapsed().as_secs_f64() * self.shuttle) as i64;
            let end = self.project.duration();
            self.playhead = f.clamp(0, end);
            if f <= 0 || f >= end {
                self.shuttle = 0.0;
            } else {
                more = true;
            }
        }
        more
    }

    // ───────────────────────── controls ─────────────────────────

    /// A button at `r`; nothing to click when it is not `enabled`.
    pub fn button(&mut self, c: &mut Canvas, r: Rect, b: &Btn, hit: Hit, enabled: bool) {
        c.btn(r, b, self.st(&hit).off(!enabled), &hit);
        if enabled {
            self.hits.add(r, hit);
        }
    }

    /// A round button with an icon, `BTN_H` wide, at `x`, `y`; `name`: what it does.
    pub fn tool(&mut self, c: &mut Canvas, (x, y): (f32, f32), icon: &Icon, name: &str, hit: Hit, st: St) {
        let r = rect(x, y, BTN_H, BTN_H);
        c.btn(r, &Btn::round(icon, name), st, &hit);
        if !st.off {
            self.hits.add(r, hit);
        }
    }

    /// Buttons side by side, the last one given against the right edge `right`.
    fn buttons_right(&mut self, c: &mut Canvas, right: f32, y: f32, list: &[(Btn, Hit)]) {
        let mut x = right;
        for (b, hit) in list.iter().rev() {
            let w = c.btn_w(b).max(88.0);
            x -= w;
            self.button(c, rect(x, y, w, BTN_H), b, hit.clone(), true);
            x -= 8.0;
        }
    }

    /// A few choices filling `r`: the chips of `key`.
    pub fn segmented(&mut self, c: &mut Canvas, r: Rect, labels: &[&str], cur: usize, key: &'static str) {
        let ids: Vec<Hit> = (0..labels.len()).map(|i| Hit::Chip(key, i)).collect();
        let hot = ids.iter().position(|h| self.hovered(h));
        for (q, id) in c.choices(r, labels, cur, hot, &ids).into_iter().zip(ids) {
            self.hits.add(q, id);
        }
    }

    pub fn switch(&mut self, c: &mut Canvas, r: Rect, name: &str, on: bool, hit: Hit) {
        c.toggle(r, name, self.st(&hit).on(on), &hit);
        self.hits.add(r.centered(parts::TOGGLE_W + 6.0, parts::TOGGLE_H + 6.0), hit);
    }

    // ───────────────────────── menus ─────────────────────────

    /// The menu open, over everything: a click outside closes it.
    fn paint_menus(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(menu) = self.menu else { return };
        let under = |r: Rect| pt(r.x, r.bottom() + 6.0);
        let words: String;
        let (at, items, ids): (_, Vec<MenuItem>, Vec<Hit>) = match menu {
            super::Menu::Lang(hi) => {
                let cur = lang_index(&self.set.lang);
                let items: Vec<MenuItem> =
                    lang_choices().into_iter().enumerate().map(|(k, (_, name))| MenuItem { ticked: k == cur, ..MenuItem::new(name) }).collect();
                let ids: Vec<Hit> = (0..items.len()).map(|k| Hit::Chip("lang", k)).collect();
                self.hits.add(rect(0.0, 0.0, w, h), Hit::Action("menu_shut"));
                for (r, id) in c.menu(under(self.lang_at), (w, h), &items, Some(hi), &ids).into_iter().zip(ids) {
                    self.hits.add(r, id);
                }
                return;
            }
            super::Menu::Aspect(from) => {
                let names = ["16:9", "9:16", "1:1", "4:5"];
                let items = names.iter().zip(ASPECTS).map(|(n, a)| MenuItem { ticked: a == self.project.aspect, ..MenuItem::new(n) }).collect();
                (under(from), items, (0..4).map(|i| Hit::Chip("v_aspect", i)).collect())
            }
            super::Menu::Track(on, from) => {
                let mut items = vec![MenuItem { off: true, ..MenuItem::new(tr("Add a track")) }];
                let mut ids = vec![Hit::Action("menu_title")];
                for (kind, icon, label) in [
                    (TrackKind::Overlay, &ic::FILM, tr("Video track")),
                    (TrackKind::Text, &ic::TEXT, tr("Text track")),
                    (TrackKind::Audio, &ic::NOTE, tr("Sound track")),
                ] {
                    items.push(MenuItem { icon: Some(icon), ..MenuItem::new(label) });
                    ids.push(Hit::TrackAdd(kind));
                }
                if let Some(t) = on.and_then(|id| self.project.tracks.iter().position(|t| t.id == id)) {
                    items.push(MenuItem::default());
                    ids.push(Hit::Action("menu_line"));
                    if self.project.is_main(t) {
                        items.push(MenuItem { off: true, ..MenuItem::new(tr(model::MAIN_STAYS)) });
                        ids.push(Hit::Action("menu_main"));
                    } else {
                        items.push(MenuItem { icon: Some(&icons::TRASH), danger: true, ..MenuItem::new(tr("Remove this track")) });
                        ids.push(Hit::TrackRemove(self.project.tracks[t].id));
                    }
                }
                (under(from), items, ids)
            }
            super::Menu::Project(from) => {
                let line = || (MenuItem::default(), Hit::Action("menu_line"));
                let entry = |icon, label, keys, id| (MenuItem { icon: Some(icon), keys, ..MenuItem::new(label) }, Hit::ProjectMenu(id));
                let list = vec![
                    entry(&icons::PLUS, tr("New project"), "Ctrl+N", "new"),
                    entry(&icons::FOLDER, tr("Open…"), "Ctrl+O", "open"),
                    entry(&ic::FILM, tr("Save project as…"), "Ctrl+Shift+S", "save_as"),
                    line(),
                    entry(&ic::IMPORT, tr("Import captions (.srt)"), "", "srt_in"),
                    entry(&ic::EXPORT, tr("Export the texts as captions (.srt)"), "", "srt_out"),
                ];
                let (items, ids) = list.into_iter().unzip();
                (under(from), items, ids)
            }
            super::Menu::Media(id, at) => {
                let Some(m) = self.project.media(id) else {
                    self.menu = None;
                    return;
                };
                let n = self.project.clips_of(id).len();
                words = if n == 0 { tr("Remove from the project").to_string() } else { fill(tr("Remove with its clips ({})"), &[&n.to_string()]) };
                let item = |icon, label, what| (MenuItem { icon: Some(icon), ..MenuItem::new(label) }, Hit::MediaMenu(what, id));
                let mut list = vec![];
                if m.missing {
                    list.push(item(&icons::SEARCH, tr("Find…"), "find"));
                } else {
                    list.push(item(&icons::PLUS, tr("Add to the timeline"), "add"));
                    if m.kind == MediaKind::Audio {
                        list.push(item(&ic::NOTE, tr("Add as music at the playhead"), "music"));
                    }
                    list.push(item(&icons::FOLDER, tr("Show in folder"), "show"));
                }
                list.push((MenuItem::default(), Hit::Action("menu_line")));
                let (gone, hit) = item(&icons::TRASH, &words, "remove");
                list.push((MenuItem { danger: true, ..gone }, hit));
                let (items, ids) = list.into_iter().unzip();
                (at, items, ids)
            }
            super::Menu::Clip(at) => {
                let (some, held) = (!self.selected.is_empty(), !self.clipboard.is_empty());
                let mut list: Vec<(MenuItem, &'static str)> = vec![];
                let mut add =
                    |icon, label, keys, id, on: bool| list.push((MenuItem { icon, keys, off: !on, danger: id == "delete", ..MenuItem::new(label) }, id));
                if some {
                    add(Some(&ic::SCISSORS), tr("Split at the playhead"), "S", "split", true);
                    add(None, "", "", "line1", true);
                    add(None, tr("Cut out"), "Ctrl+X", "cut", true);
                    add(Some(&icons::COPY), tr("Copy"), "Ctrl+C", "copy", true);
                }
                add(None, tr("Paste"), "Ctrl+V", "paste", held);
                if some {
                    add(Some(&icons::PLUS), tr("Duplicate"), "Ctrl+D", "duplicate", true);
                    add(None, "", "", "line2", true);
                    if let Some(known) = self.has_silences() {
                        add(Some(&ic::SILENCE), tr("Cut out the silences"), "", "silences", known);
                    }
                    add(Some(&ic::RIPPLE), tr("Delete and close the gap"), "Shift+Del", "ripple", true);
                    add(Some(&icons::TRASH), tr("Delete"), "Del", "delete", true);
                } else {
                    add(Some(&ic::TEXT), tr("Add a text"), "T", "text", true);
                }
                let (items, ids): (Vec<_>, Vec<_>) = list.into_iter().map(|(i, k)| (i, Hit::ClipMenu(k))).unzip();
                (at, items, ids)
            }
        };
        self.hits.add(rect(0.0, 0.0, w, h), Hit::Action("menu_shut"));
        let hot = ids.iter().position(|h| self.hovered(h));
        for ((r, id), it) in c.menu(at, (w, h), &items, hot, &ids).into_iter().zip(ids).zip(&items) {
            if !r.is_empty() {
                self.hits.add(r, if it.off { Hit::DialogCard } else { id });
            }
        }
    }

    /// The keys of the open list of languages: arrows, Home, End, Enter, Esc.
    pub fn lang_key(&mut self, hi: usize, vk: u16, cx: &mut plume_ui::Cx) {
        let last = lang_choices().len() - 1;
        let hi = match vk {
            0x26 => hi.saturating_sub(1),
            0x28 => (hi + 1).min(last),
            0x24 => 0,
            0x23 => last,
            0x0D | 0x20 => {
                self.menu = None;
                self.chip("lang", hi, cx);
                return cx.repaint();
            }
            0x1B => {
                self.menu = None;
                return cx.repaint();
            }
            _ => return,
        };
        self.menu = Some(super::Menu::Lang(hi));
        cx.repaint();
    }

    // ───────────────────────── title bar ─────────────────────────

    fn paint_top(&mut self, c: &mut Canvas, w: f32, active: bool) {
        let p = self.pal.clone();
        let wic = self.wic.clone();
        let nw = c.text_width("Plume Cut", Font::BodyBold).ceil();
        c.app_name(18.0, nw + 34.0, "Plume Cut", active, 7, || crate::logo(&wic));
        let y = (TOP_H - BTN_H) / 2.0;
        let mut x = w - 3.0 * CAPTION_W - 10.0;
        let gear = self.st(&Hit::Gear);
        let help = self.st(&Hit::Help);
        if self.screen == Screen::Edit {
            let lx = 18.0 + 30.0 + nw + 14.0;
            self.tool(c, (lx, y), &icons::HOME, tr("Recent projects"), Hit::Home, self.st(&Hit::Home));
            let name = self.project.name.clone();
            // its name opens the menu of the project
            let room = (w / 2.0 - 48.0 - lx - 40.0).min(360.0);
            let nr = rect(lx + 40.0, y, (c.text_width(&name, Font::Body).ceil() + 40.0).min(room), BTN_H);
            let open = matches!(self.menu, Some(super::Menu::Project(_)));
            if self.hovered(&Hit::Project) || open {
                c.fill_round(nr, BTN_H / 2.0, p.fill);
            }
            c.note(nr, Role::Button, &name, self.st(&Hit::Project), &Hit::Project);
            c.text(&name, rect(nr.x + 12.0, nr.y, nr.w - 36.0, nr.h), Font::Body, p.t2, Align::Left);
            c.icon(&icons::CHEVRON_DOWN, rect(nr.right() - 22.0, nr.y + (nr.h - 12.0) / 2.0, 12.0, 12.0), p.t3);
            self.hits.add(nr, Hit::Project);
            // the undo pair, centred
            let (u, r) = (self.history.can_undo(), self.history.can_redo());
            self.tool(c, (w / 2.0 - 35.0, y), &ic::UNDO, &format!("{} (Ctrl+Z)", tr("Undo")), Hit::Undo, self.st(&Hit::Undo).off(!u));
            self.tool(c, (w / 2.0 + 3.0, y), &ic::REDO, &format!("{} (Ctrl+Y)", tr("Redo")), Hit::Redo, self.st(&Hit::Redo).off(!r));
            let b = Btn::new(tr("Export")).icon(&ic::EXPORT).primary();
            let bw = c.btn_w(&b);
            x -= bw;
            self.button(c, rect(x, y, bw, BTN_H), &b, Hit::Export, true);
            x -= 8.0;
        }
        x -= BTN_H;
        self.tool(c, (x, y), &icons::GEAR, tr("Settings"), Hit::Gear, gear);
        x -= BTN_H + 4.0;
        self.tool(c, (x, y), &ic::KEYBOARD, &format!("{} (F1)", tr("Keyboard shortcuts")), Hit::Help, help);
    }

    // ───────────────────────── start screen ─────────────────────────

    fn paint_start(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        let cw = (r.w - 2.0 * PAGE_PAD).min(1000.0);
        let x = r.x + ((r.w - cw) / 2.0).round();
        let mut y = r.y + (r.h * 0.06).clamp(16.0, 56.0);
        // the name on the left, what one comes for on the right
        let new = Btn::new(tr("New project")).icon(&icons::PLUS).primary();
        let open = Btn::new(tr("Open project")).icon(&icons::FOLDER);
        let bw = c.btn_w(&new) + c.btn_w(&open) + 8.0;
        let head = y;
        let below = c.page_title(x, y, cw - bw - 20.0, "Plume Cut", tr("Cut, arrange and export your videos, on this PC."));
        y = below + 8.0;
        if let Some(b) = self.tools_banner(c, x, y, cw) {
            y = b + 20.0;
        }
        // (the disk is asked on threads: nothing here waits for it)
        self.ask_cards();
        let recent: Vec<(usize, PathBuf, Look)> =
            self.cards.iter().enumerate().filter(|(_, r)| r.card != Look::Gone).map(|(i, r)| (i, r.file.clone(), r.card.clone())).collect();
        if recent.is_empty() {
            let q = rect(x, y, cw, (r.bottom() - y - 40.0).min(360.0));
            c.card(q);
            let by = c.empty(q, &ic::FILM, tr("No projects yet"), tr("Start a new one, or drop videos on this window."));
            self.buttons_right(c, q.x + (q.w + bw) / 2.0, by, &[(open, Hit::OpenProject), (new, Hit::NewProject)]);
            return;
        }
        self.buttons_right(c, x + cw, head + 12.0, &[(open, Hit::OpenProject), (new, Hit::NewProject)]);
        y = c.group_title(x, y, cw, tr("Recent projects")) + 2.0;
        self.ask_covers();
        let cols = ((cw + 16.0) / 236.0).floor().max(2.0) as usize;
        let tw = (cw - 16.0 * (cols as f32 - 1.0)) / cols as f32;
        let th = (tw * 9.0 / 16.0).round();
        let step = th + 58.0 + 16.0;
        for (i, (place, f, card)) in recent.iter().enumerate() {
            let q = rect(x + (i % cols) as f32 * (tw + 16.0), y + (i / cols) as f32 * step, tw, th + 58.0);
            if q.bottom() > r.bottom() - 8.0 {
                break;
            }
            let hit = Hit::Recent(*place);
            let (name, len, date) = match card {
                Look::There(c) => (c.name.clone(), c.length.clone(), c.date),
                _ => (crate::project::stem(f), String::new(), None),
            };
            c.card_pick(q, &name, self.st(&hit), &hit);
            c.tip(q, &f.display().to_string(), &("path", i));
            let pic = rect(q.x + 7.0, q.y + 7.0, q.w - 14.0, th - 7.0);
            c.fill_round(pic, PIC_R, p.fill);
            match self.covers.get(f).cloned().flatten() {
                Some(cover) => {
                    if let Some(b) = self.kept(c, cover_key(f), &cover) {
                        draw::cover(c, &b, pic, PIC_R, 1.0);
                    }
                }
                None => c.icon(&ic::FILM, pic.centered(24.0, 24.0), p.t3),
            }
            if !len.is_empty() {
                pic_badge(c, pic, &len);
            }
            c.text(&name, rect(q.x + 12.0, pic.bottom() + 8.0, q.w - 24.0, 20.0), Font::BodyBold, p.t1, Align::Left);
            if let Some(t) = date {
                c.text(&ago(t), rect(q.x + 12.0, pic.bottom() + 28.0, q.w - 24.0, 18.0), Font::Small, p.t3, Align::Left);
            }
            self.hits.add(q, hit);
        }
    }

    /// FFmpeg missing / downloading / failed. Returns the bottom of the banner.
    fn tools_banner(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> Option<f32> {
        let p = self.pal.clone();
        let (line, button): (String, bool) = match &self.tools {
            Tools::Ready => return None,
            Tools::Missing => (tr("Plume Cut reads and exports videos with FFmpeg (about 100 MB, downloaded once).").to_string(), true),
            Tools::Coming => (tr("FFmpeg is on its way: another Plume app is downloading it.").to_string(), false),
            Tools::Installing(f) => (fill(tr("Downloading FFmpeg… {}%"), &[&format!("{:.0}", f * 100.0)]), false),
            Tools::Failed(e) => (format!("{}: {e}", tr("FFmpeg could not be installed")), true),
        };
        let b = Btn::new(tr("Install FFmpeg")).primary();
        let bw = if button { c.btn_w(&b) } else { 0.0 };
        // the button beside the words when there is room, under them in the bin
        let beside = button && w > 480.0;
        let tw = w - 36.0 - if beside { bw + 16.0 } else { 0.0 };
        let th = c.text_height(&line, tw, Font::Body);
        let bar = if matches!(self.tools, Tools::Installing(_)) { 18.0 } else { 0.0 };
        let h = (th + 32.0 + bar + if button && !beside { BTN_H + 12.0 } else { 0.0 }).max(if beside { 60.0 } else { 0.0 });
        let r = rect(x, y, w, h);
        c.card(r);
        c.text_block(&line, rect(x + 18.0, if beside { y + (h - th) / 2.0 } else { y + 16.0 }, tw, th), Font::Body, p.t2);
        if let Tools::Installing(f) = self.tools {
            c.progress(rect(x + 18.0, y + h - 22.0, w - 36.0, 6.0), f, &"ffmpeg");
        }
        if beside {
            self.button(c, rect(r.right() - 18.0 - bw, y + (h - BTN_H) / 2.0, bw, BTN_H), &b, Hit::InstallTools, true);
        } else if button {
            self.button(c, rect(x + 18.0, r.bottom() - 16.0 - BTN_H, bw, BTN_H), &b, Hit::InstallTools, true);
        }
        Some(y + h)
    }

    // ───────────────────────── media bin ─────────────────────────

    fn paint_bin(&mut self, c: &mut Canvas, r: Rect) {
        c.card(r);
        let inner = r.inset(12.0);
        let tabs = [tr("Media"), tr("Text"), tr("Transitions")];
        let cur = match self.bin_tab {
            BinTab::Media => 0,
            BinTab::Text => 1,
            BinTab::Transitions => 2,
        };
        self.segmented(c, rect(inner.x, inner.y, inner.w, BTN_H), &tabs, cur, "bin");
        let area = rect(inner.x, inner.y + BTN_H + 12.0, inner.w, inner.h - BTN_H - 12.0);
        let view = rect(r.x + 1.0, area.y - 3.0, r.w - 2.0, r.bottom() - area.y + 2.0);
        c.clip(view);
        let mark = self.hits.iter().count();
        let top = area.y - self.bin_scroll;
        let end = match self.bin_tab {
            BinTab::Media => self.paint_media(c, area, top),
            BinTab::Text => self.paint_text_presets(c, area, top),
            BinTab::Transitions => self.paint_trans_presets(c, area, top),
        };
        c.unclip();
        self.clip_hits(mark, view);
        self.bin_h = (end + self.bin_scroll - area.bottom()).max(0.0);
        self.bin_scroll = self.bin_scroll.min(self.bin_h);
        c.scroll_bar(view, view.h + self.bin_h, self.bin_scroll, St::default(), &"bin");
    }

    /// What was added to the hits since `mark` counts only inside `area` (a scrolled panel).
    pub fn clip_hits(&mut self, mark: usize, area: Rect) {
        let all: Vec<(Rect, Hit)> = self.hits.iter().cloned().collect();
        self.hits.clear();
        for (i, (r, h)) in all.into_iter().enumerate() {
            let r = if i >= mark { r.intersect(&area) } else { r };
            if !r.is_empty() {
                self.hits.add(r, h);
            }
        }
    }

    fn paint_media(&mut self, c: &mut Canvas, area: Rect, top: f32) -> f32 {
        let p = self.pal.clone();
        let mut y = top;
        if let Some(b) = self.tools_banner(c, area.x, y, area.w) {
            y = b + 12.0;
        }
        if self.project.media.is_empty() && self.importing == 0 {
            let q = rect(area.x, y, area.w, (area.bottom() - y).max(200.0));
            let by = c.empty(q, &ic::IMPORT, tr("No media yet"), tr("Import videos, pictures and music, or drop them here."));
            let b = Btn::new(tr("Import")).primary();
            let w = c.btn_w(&b);
            self.button(c, rect(q.x + (q.w - w) / 2.0, by, w, BTN_H), &b, Hit::Import, true);
            return by + BTN_H;
        }
        self.button(c, rect(area.x, y, area.w, BTN_H), &Btn::new(tr("Import media")).icon(&ic::IMPORT), Hit::Import, true);
        y += BTN_H + 12.0;
        if self.importing > 0 {
            c.text(&fill(tr("Reading {} file(s)…"), &[&self.importing.to_string()]), rect(area.x, y, area.w, 20.0), Font::Small, p.t3, Align::Left);
            y += 26.0;
        }
        let gap = 10.0;
        let tw = (area.w - gap) / 2.0;
        let th = (tw * 9.0 / 16.0).round();
        let media = self.project.media.clone();
        let used: std::collections::HashSet<model::Id> = self.project.tracks.iter().flat_map(|t| t.clips.iter().filter_map(|c| c.media)).collect();
        for (i, m) in media.iter().enumerate() {
            let tile = rect(area.x + (i % 2) as f32 * (tw + gap), y + (i / 2) as f32 * (th + 32.0), tw, th);
            let hit = Hit::Media(m.id);
            let ids = [Hit::Media(m.id), Hit::MediaAdd(m.id), Hit::MediaMusic(m.id), Hit::MediaFind(m.id)];
            let hot = ids.iter().any(|h| self.hovered(h));
            let name = if m.missing { format!("{} ({})", m.name(), tr("missing")) } else { m.name() };
            c.note(tile, Role::Item, &name, St { on: self.media_sel == Some(m.id), ..self.st(&hit) }, &hit);
            c.fill_round(tile, PIC_R, p.fill);
            match self.thumbs.get(&m.id).cloned().and_then(|f| self.kept(c, thumb_key(self.generation, m.id, THUMB), &f)) {
                Some(b) => draw::cover(c, &b, tile, PIC_R, 1.0),
                None => {
                    let icon = match m.kind {
                        MediaKind::Audio => &ic::NOTE,
                        MediaKind::Image => &ic::IMAGE,
                        MediaKind::Video => &ic::FILM,
                    };
                    let ink = if m.missing { p.red } else { self.kind_color(if m.kind == MediaKind::Audio { TrackKind::Audio } else { TrackKind::Video }) };
                    c.fill_round(tile, PIC_R, ink.fade(0.12));
                    c.icon(icon, tile.centered(22.0, 22.0).offset(0.0, if m.missing { -14.0 } else { 0.0 }), ink);
                }
            }
            if m.missing {
                // where is it now?
                let b = Btn::new(tr("Find…"));
                let bw = c.btn_w(&b).min(tile.w - 12.0);
                let q = rect(tile.x + (tile.w - bw) / 2.0, tile.bottom() - parts::BTN_SMALL_H - 6.0, bw, parts::BTN_SMALL_H);
                self.hits.add(tile, hit.clone());
                self.button(c, q, &b, ids[3].clone(), true);
            } else if m.kind != MediaKind::Image {
                pic_badge(c, tile, &clock(m.duration));
            }
            if used.contains(&m.id) && !m.missing {
                // already on the timeline
                let q = rect(tile.x + 6.0, tile.bottom() - 24.0, 18.0, 18.0);
                c.fill_round(q, 9.0, BLACK.fade(0.6));
                c.icon_stroke(&icons::CHECK, q.centered(10.0, 10.0), WHITE, 2.4);
            }
            if self.media_sel == Some(m.id) || hot {
                c.stroke_round(tile, PIC_R, if hot { p.accent } else { p.accent.fade(0.6) }, 2.0);
            }
            if !m.missing {
                self.hits.add(tile, hit);
            }
            if hot && !m.missing {
                let add = rect(tile.right() - 34.0, tile.y + 6.0, parts::BTN_SMALL_H, parts::BTN_SMALL_H);
                c.btn(add, &Btn::round(&icons::PLUS, tr("Add to the timeline")).primary(), self.st(&ids[1]), &ids[1]);
                self.hits.add(add, ids[1].clone());
                // a sound can also go under everything, as the music
                if m.kind == MediaKind::Audio {
                    let mu = add.offset(-34.0, 0.0);
                    c.btn(mu, &Btn::round(&ic::NOTE, tr("Music")).tone(Tone::Fill(Color::hex(0x3a3a3e))), self.st(&ids[2]), &ids[2]);
                    self.hits.add(mu, ids[2].clone());
                }
            }
            c.text(&name, rect(tile.x + 2.0, tile.bottom() + 4.0, tile.w - 4.0, 20.0), Font::Small, if m.missing { p.red } else { p.t2 }, Align::Left);
        }
        y + media.len().div_ceil(2) as f32 * (th + 32.0)
    }

    fn paint_text_presets(&mut self, c: &mut Canvas, area: Rect, top: f32) -> f32 {
        let p = self.pal.clone();
        let mut y = top;
        let hint = tr("Click to add a text at the playhead.");
        let th = c.text_height(hint, area.w, Font::Small);
        c.text_block(hint, rect(area.x, y, area.w, th), Font::Small, p.t3);
        y += th + 10.0;
        for (i, (name, st)) in text_presets().into_iter().enumerate() {
            let r = rect(area.x, y, area.w, 74.0);
            let hit = Hit::TextPreset(i);
            let hot = self.hovered(&hit);
            // as it looks on a video
            c.fill_round(r, 11.0, Color::hex(0x17171a));
            c.stroke_round(r, 11.0, if hot { p.accent } else { WHITE.fade(0.08) }, if hot { 2.0 } else { 1.0 });
            c.note(r, Role::Button, name, self.st(&hit), &hit);
            let size = (st.size as f32 * 170.0).clamp(13.0, 27.0);
            let weight = if st.bold { 700 } else { 400 };
            let (tw, th) = draw::measure(c, &st.text, &st.font, size, weight);
            let mid = r.y + 30.0;
            if st.bg_opacity > 0.0 {
                let b = rect(r.x + (r.w - tw) / 2.0 - 8.0, mid - th / 2.0 - 3.0, tw + 16.0, th + 6.0);
                c.fill(b, WHITE.fade(0.12));
                c.fill(b, super::swatch_color(&st.bg).fade(st.bg_opacity as f32));
            }
            draw::video_text(c, &st.text, rect(r.x, mid - th / 2.0, r.w, th), &st.font, size, weight, super::swatch_color(&st.color));
            c.text(name, rect(r.x + 12.0, r.bottom() - 22.0, r.w - 24.0, 18.0), Font::Small, WHITE.fade(0.62), Align::Center);
            self.hits.add(r, hit);
            y += 82.0;
        }
        let hint = tr("Captions made elsewhere (.srt) come in as texts; those of the timeline can be saved the same way.");
        let th = c.text_height(hint, area.w, Font::Small);
        c.text_block(hint, rect(area.x, y + 6.0, area.w, th), Font::Small, p.t3);
        y += th + 16.0;
        let any = self.project.tracks.iter().any(|t| t.kind == TrackKind::Text && !t.hidden && !t.clips.is_empty());
        for (label, icon, id, on) in
            [(tr("Import captions (.srt)"), &ic::IMPORT, "srt_in", true), (tr("Export the texts as captions (.srt)"), &ic::EXPORT, "srt_out", any)]
        {
            self.button(c, rect(area.x, y, area.w, BTN_H), &Btn::new(label).icon(icon), Hit::ProjectMenu(id), on);
            y += BTN_H + 8.0;
        }
        y
    }

    fn paint_trans_presets(&mut self, c: &mut Canvas, area: Rect, top: f32) -> f32 {
        let p = self.pal.clone();
        let mut y = top;
        let hint = tr("Select a clip that follows another, then pick how it begins.");
        let th = c.text_height(hint, area.w, Font::Small);
        c.text_block(hint, rect(area.x, y, area.w, th), Font::Small, p.t3);
        y += th + 10.0;
        let cur = self.sel().map(|c| c.trans.map(|t| t.kind));
        let items = [(tr("Cut"), None), (tr("Crossfade"), Some(model::TransKind::Crossfade)), (tr("Dip to black"), Some(model::TransKind::Dip))];
        for (i, (name, kind)) in items.into_iter().enumerate() {
            let r = rect(area.x, y, area.w, 58.0);
            let hit = Hit::TransPreset(i);
            let on = cur == Some(kind);
            c.card_pick(r, name, self.st(&hit).on(on), &hit);
            // a little picture of it: two frames meeting
            let (a, b) = (rect(r.x + 14.0, r.y + 13.0, 30.0, 32.0), rect(r.x + 40.0, r.y + 13.0, 30.0, 32.0));
            c.fill_round(a, 6.0, p.t3.fade(0.6));
            match kind {
                None => c.fill_round(b.offset(6.0, 0.0), 6.0, p.accent.fade(0.9)),
                Some(model::TransKind::Crossfade) => c.fill_round(b.offset(-6.0, 0.0), 6.0, p.accent.fade(0.6)),
                Some(model::TransKind::Dip) => {
                    c.fill_round(b, 6.0, p.accent.fade(0.9));
                    c.fill_round(rect(r.x + 32.0, r.y + 13.0, 20.0, 32.0), 4.0, BLACK);
                }
            }
            c.text(name, rect(r.x + 92.0, r.y, r.w - 100.0, r.h), Font::BodyBold, p.t1, Align::Left);
            self.hits.add(r, hit);
            y += 66.0;
        }
        y
    }

    // ───────────────────────── preview ─────────────────────────

    fn paint_preview(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        c.card(r);
        let mut inner = r.inset(12.0);
        let bar = inner.cut_bottom(40.0);
        inner.h -= 8.0;
        // the frame, letterboxed
        let ratio = self.project.ratio() as f32;
        let (fw, fh) = if inner.w / inner.h > ratio { (inner.h * ratio, inner.h) } else { (inner.w, inner.w / ratio) };
        let fr = rect((inner.x + (inner.w - fw) / 2.0).round(), (inner.y + (inner.h - fh) / 2.0).round(), fw.round(), fh.round());
        self.frame_rect = fr;
        self.hits.add(inner, Hit::PreviewArea);
        c.fill(fr, BLACK);
        let scale = self.win.scale();
        self.max_px = ((fr.w.max(fr.h) * scale / 64.0).ceil() as u32 * 64).clamp(256, 960);
        c.clip(fr);
        let played = self.player.as_ref().and_then(|pl| pl.current.clone());
        match played {
            Some(f) => {
                if let Some(b) = draw::bitmap(c, &f) {
                    draw::draw_bitmap(c, &b, fr, None, 1.0, 0.0);
                }
            }
            None => self.compose(c, fr),
        }
        c.unclip();
        if self.project.duration() == 0 && self.player.is_none() {
            c.text(tr("Add clips to the timeline to see them here"), fr, Font::Body, WHITE.fade(0.6), Align::Center);
        }
        if !self.playing() {
            // the handles may reach past the frame, never past the preview's card
            let card = r.inset(1.0);
            c.clip(card);
            self.paint_handles(c, fr, card);
            c.unclip();
        }
        // controls
        let fps = self.project.fps;
        let now = timecode(self.playhead, fps);
        let nw = c.text_width(&now, Font::BodyBold).ceil() + 2.0;
        c.text(&now, rect(bar.x + 4.0, bar.y, nw, bar.h), Font::BodyBold, p.t1, Align::Left);
        c.text(&format!("/  {}", timecode(self.project.duration(), fps)), rect(bar.x + nw + 12.0, bar.y, 110.0, bar.h), Font::Body, p.t3, Align::Left);
        let cxm = bar.x + bar.w / 2.0;
        let y = bar.y + (bar.h - BTN_H) / 2.0;
        let names = [format!("{} (←)", tr("One frame back")), format!("{} (→)", tr("One frame on"))];
        self.tool(c, (cxm - 60.0, y), &ic::STEP_BACK, &names[0], Hit::StepBack, self.st(&Hit::StepBack));
        let play = rect(cxm - 20.0, bar.y, 40.0, 40.0);
        let icon = if self.playing() { &ic::PAUSE } else { &ic::PLAY };
        c.btn(play, &Btn::round(icon, tr("Play / pause")).primary(), self.st(&Hit::Play), &Hit::Play);
        c.icon_fill(icon, play.centered(20.0, 20.0), parts::ink_on(p.accent));
        self.hits.add(play, Hit::Play);
        self.tool(c, (cxm + 28.0, y), &ic::STEP_FWD, &names[1], Hit::StepFwd, self.st(&Hit::StepFwd));
        let label = format!("{}:{}", self.project.aspect[0], self.project.aspect[1]);
        let aw = c.drop_w(&label);
        let ar = rect(bar.right() - aw, y, aw, BTN_H);
        let picture = format!("{} (P)", tr("Save this frame as a picture"));
        let st = self.st(&Hit::Tool("picture")).off(self.project.duration() == 0);
        self.tool(c, (ar.x - BTN_H - 6.0, y), &ic::CAMERA, &picture, Hit::Tool("picture"), st);
        c.drop(ar, tr("Frame"), &label, self.st(&Hit::Aspect).on(matches!(self.menu, Some(super::Menu::Aspect(_)))), &Hit::Aspect);
        self.hits.add(ar, Hit::Aspect);
    }

    /// The frame at the playhead drawn from each clip's own picture (exact frames come back from FFmpeg; meanwhile
    /// the last one of each media stands in).
    fn compose(&mut self, c: &mut Canvas, fr: Rect) {
        let layers = self.project.layers(self.playhead);
        let fps = self.project.fps();
        self.text_boxes.clear();
        let mut wanted: Vec<(Key, PathBuf)> = Vec::new();
        for l in layers {
            let Some(clip) = self.project.clip(l.clip).cloned() else { continue };
            let track_kind = self.project.tracks[l.track].kind;
            if let Some(st) = &clip.text {
                self.draw_text_layer(c, fr, &clip, st, l.alpha * (1.0 - l.black));
                continue;
            }
            let Some(m) = self.project.media_of(&clip).cloned() else { continue };
            if m.missing {
                continue;
            }
            let (mw, mh) = m.size();
            let (dw, dh) = fit_box(mw, mh, self.max_px);
            let ms = if m.kind == MediaKind::Image { 0 } else { ((l.src * fps).floor() / fps * 1000.0).round() as i64 };
            let key = Key { media: m.id, ms, w: dw, h: dh };
            let frame = match self.cache.get(&key) {
                Some(f) => Some(f),
                None => {
                    wanted.push((key, m.path.clone()));
                    self.cache.last.get(&m.id).cloned().filter(|f| f.w == dw && f.h == dh)
                }
            };
            let Some(frame) = frame else { continue };
            let mut frame =
                if clip.has_color() { std::sync::Arc::new(preview::adjust(&frame, clip.brightness, clip.contrast, clip.saturation)) } else { frame };
            if !frame.opaque() {
                std::sync::Arc::make_mut(&mut frame).multiply();
            }
            let pl = render::place(&clip, mw as f64, mh as f64, fr.w as f64, fr.h as f64);
            let [cl, ct, cr, cb] = render::crop_of(&clip);
            let dst = rect(fr.x + (pl.cx - pl.w / 2.0) as f32, fr.y + (pl.cy - pl.h / 2.0) as f32, pl.w as f32, pl.h as f32);
            let mut src = rect(cl as f32 * dw as f32, ct as f32 * dh as f32, (1.0 - cl - cr) as f32 * dw as f32, (1.0 - ct - cb) as f32 * dh as f32);
            if m.kind == MediaKind::Image && clip.motion != model::Motion::None {
                let [x, y, size] = self.project.motion_at(clip.id, self.playhead).map(|v| v as f32);
                src = rect(src.x + src.w * x, src.y + src.h * y, src.w * size, src.h * size);
            }
            let mut alpha = (clip.opacity * l.alpha) as f32;
            if track_kind != TrackKind::Video {
                alpha *= 1.0 - l.black as f32;
            }
            if let Some(b) = draw::bitmap(c, &frame) {
                draw::draw_bitmap(c, &b, dst, Some(src), alpha, clip.rotation as f32);
            }
            if track_kind == TrackKind::Video && l.black > 0.0 {
                c.fill(fr, Color::hexa(0x000000, l.black as f32));
            }
        }
        self.request_frames(wanted);
    }

    /// Where a text clip sits in the frame: its box (padding included) and its text's size.
    pub fn text_box(&mut self, c: &mut Canvas, fr: Rect, clip: &model::Clip, st: &model::TextStyle) -> (Rect, f32, f32, f32) {
        let fps = self.project.fps();
        let t = self.playhead as f64 / fps;
        let (dx, dy, alpha) = render::text_motion(st, t, clip.start as f64 / fps, clip.end() as f64 / fps);
        let size = title::size(st, fr.h);
        let (tw, th) = draw::measure(c, &st.text, &st.font, size, if st.bold { 700 } else { 400 });
        let cxp = fr.x + fr.w / 2.0 + ((clip.x + dx) as f32) * fr.w;
        let cyp = fr.y + fr.h / 2.0 + ((clip.y + dy) as f32) * fr.h;
        let pad = title::pad(size);
        (rect(cxp - tw / 2.0 - pad, cyp - th / 2.0 - pad, tw + 2.0 * pad, th + 2.0 * pad), tw, th, alpha as f32)
    }

    fn draw_text_layer(&mut self, c: &mut Canvas, fr: Rect, clip: &model::Clip, st: &model::TextStyle, k: f64) {
        if st.text.trim().is_empty() {
            return;
        }
        let (b, tw, th, alpha) = self.text_box(c, fr, clip, st);
        self.text_boxes.push((clip.id, b));
        let a = alpha * k as f32;
        if a <= 0.0 {
            return;
        }
        let size = title::size(st, fr.h);
        if st.bg_opacity > 0.01 {
            c.fill(b, super::swatch_color(&st.bg).fade(st.bg_opacity as f32 * a));
        }
        let tq = rect(b.x + (b.w - tw) / 2.0, b.y + (b.h - th) / 2.0, tw, th);
        draw::video_text(c, &st.text, tq, &st.font, size, if st.bold { 700 } else { 400 }, super::swatch_color(&st.color).fade(a));
    }

    /// Box, corners and the turning knob of the selected picture or text.
    fn paint_handles(&mut self, c: &mut Canvas, fr: Rect, card: Rect) {
        let Some(clip) = self.sel().cloned() else { return };
        let Some((t, _)) = self.project.find(clip.id) else { return };
        if !self.project.tracks[t].kind.visual() || self.playhead < clip.start || self.playhead >= clip.end() {
            return;
        }
        let p = self.pal.clone();
        let (q, deg) = match &clip.text {
            Some(st) => (self.text_box(c, fr, &clip, st).0, 0.0),
            None => {
                let Some(m) = self.project.media_of(&clip) else { return };
                let (mw, mh) = m.size();
                let pl = render::place(&clip, mw as f64, mh as f64, fr.w as f64, fr.h as f64);
                (rect(fr.x + (pl.cx - pl.w / 2.0) as f32, fr.y + (pl.cy - pl.h / 2.0) as f32, pl.w as f32, pl.h as f32), clip.rotation as f32)
            }
        };
        draw::outline_turned(c, q, deg, p.accent, 1.5);
        let (cx0, cy0) = (q.x + q.w / 2.0, q.y + q.h / 2.0);
        // the body: its box without the turn (good enough to grab)
        self.hits.add(q.intersect(&fr.inset(-40.0)).intersect(&card), Hit::Handle(Handle::Body));
        if clip.text.is_none() {
            let corners = [(q.x, q.y), (q.right(), q.y), (q.right(), q.bottom()), (q.x, q.bottom())];
            for (i, (x, y)) in corners.into_iter().enumerate() {
                let (x, y) = draw::turn(x, y, cx0, cy0, deg);
                let h = rect(x - 6.0, y - 6.0, 12.0, 12.0);
                c.fill_round(h, 6.0, Color::hex(0xffffff));
                c.stroke_round(h, 6.0, p.accent, 1.5);
                if card.contains(plume_ui::pt(x, y)) {
                    self.hits.add(h.inset(-4.0), Hit::Handle(Handle::Corner(i as u8)));
                }
            }
            // the turning knob above the picture, or just inside it when there is no room above
            let (mut kx, mut ky) = draw::turn(cx0, q.y - 26.0, cx0, cy0, deg);
            if !card.inset(8.0).contains(plume_ui::pt(kx, ky)) {
                (kx, ky) = draw::turn(cx0, q.y + 26.0, cx0, cy0, deg);
            }
            let (tx, ty) = draw::turn(cx0, q.y, cx0, cy0, deg);
            draw::line(c, tx, ty, kx, ky, p.accent, 1.5);
            let k = rect(kx - 7.0, ky - 7.0, 14.0, 14.0);
            c.fill_round(k, 7.0, p.accent);
            if card.contains(plume_ui::pt(kx, ky)) {
                self.hits.add(k.inset(-4.0), Hit::Handle(Handle::Rotate));
            }
        }
    }

    // ───────────────────────── dialogs ─────────────────────────

    fn paint_dialog(&mut self, c: &mut Canvas, d: Dialog, w: f32, h: f32) {
        let (cw, ch) = match d {
            Dialog::Export => (
                560.0,
                if matches!(self.export, ExportState::Idle) {
                    432.0
                } else if matches!(self.export, ExportState::Failed(_)) {
                    496.0
                } else {
                    184.0
                },
            ),
            Dialog::Help => (720.0, 588.0),
            Dialog::Settings => (580.0, 456.0),
            Dialog::RemoveTrack(_) => (460.0, 180.0),
            Dialog::Unsaved | Dialog::Exporting => (520.0, 180.0),
        };
        let r = c.sheet(w, h, cw, ch, &format!("{d:?}"));
        self.hits.add(rect(0.0, 0.0, w, h), Hit::DialogBg);
        self.hits.add(r, Hit::DialogCard);
        let inner = r.inset(24.0);
        match d {
            Dialog::Export => self.paint_export(c, inner),
            Dialog::Help => self.paint_help(c, inner),
            Dialog::Settings => self.paint_settings(c, inner),
            Dialog::RemoveTrack(id) => self.paint_remove_track(c, inner, id),
            Dialog::Unsaved => self.paint_unsaved(c, inner),
            Dialog::Exporting => self.paint_exporting(c, inner),
        }
    }

    fn dialog_title(&self, c: &mut Canvas, r: Rect, title: &str) {
        c.text(title, rect(r.x, r.y - 2.0, r.w, 26.0), Font::Large, self.pal.t1, Align::Left);
    }

    /// "Remove this track?" for a track holding clips: they go with it (Undo brings them back).
    fn paint_remove_track(&mut self, c: &mut Canvas, r: Rect, id: model::Id) {
        let p = self.pal.clone();
        let n = self.project.tracks.iter().find(|t| t.id == id).map_or(0, |t| t.clips.len());
        self.dialog_title(c, r, tr("Remove this track?"));
        let body = fill(tr("Clips on this track: {}. They go with it; Undo brings them back."), &[&n.to_string()]);
        c.text_block(&body, rect(r.x, r.y + 36.0, r.w, 44.0), Font::Body, p.t2);
        let list = [(Btn::new(tr("Cancel")), Hit::Action("dialog_close")), (Btn::new(tr("Remove")).tone(Tone::Danger), Hit::Action("track_remove"))];
        self.buttons_right(c, r.right(), r.bottom() - BTN_H, &list);
    }

    /// The project could not be written: save it in another place, leave without the changes, or stay.
    fn paint_unsaved(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        self.dialog_title(c, r, tr("Save the changes?"));
        let body = fill(tr("{a} has changes that are not saved yet."), &[&self.project.name]);
        c.text_block(&body, rect(r.x, r.y + 36.0, r.w, 44.0), Font::Body, p.t2);
        let list = [
            (Btn::new(tr("Cancel")), Hit::Action("dialog_close")),
            (Btn::new(tr("Don't save")), Hit::Action("unsaved_discard")),
            (Btn::new(tr("Save project as…")).primary(), Hit::Action("unsaved_save_as")),
        ];
        self.buttons_right(c, r.right(), r.bottom() - BTN_H, &list);
    }

    /// Closing while an export runs: go on with it, or stop it.
    fn paint_exporting(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        self.dialog_title(c, r, tr("A video is being exported"));
        c.text_block(tr("Closing now stops it: the video would not be made."), rect(r.x, r.y + 36.0, r.w, 44.0), Font::Body, p.t2);
        let list = [
            (Btn::new(tr("Stop and close")).tone(Tone::Danger), Hit::Action("exporting_stop")),
            (Btn::new(tr("Keep exporting")).primary(), Hit::Action("exporting_stay")),
        ];
        self.buttons_right(c, r.right(), r.bottom() - BTN_H, &list);
    }

    fn paint_export(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        let mut y = r.y + 36.0;
        match self.export.clone() {
            ExportState::Running { frac, note, started } => {
                self.dialog_title(c, r, tr("Exporting…"));
                c.text(&format!("{:.0} %", frac * 100.0), rect(r.right() - 120.0, r.y - 2.0, 120.0, 26.0), Font::Large, p.t1, Align::Right);
                c.progress(rect(r.x, y + 8.0, r.w, 8.0), frac as f32, &"export");
                let el = started.elapsed().as_secs_f64();
                let left = if frac > 0.02 && el > 1.0 { fill(tr("about {} left"), &[&clock(el * (1.0 - frac) / frac)]) } else { String::new() };
                c.text(&left, rect(r.x, y + 26.0, r.w, 20.0), Font::Body, p.t2, Align::Left);
                c.text(crate::i18n::tr_dyn(&note), rect(r.x, y + 26.0, r.w, 20.0), Font::Small, p.t3, Align::Right);
                self.buttons_right(c, r.right(), r.bottom() - BTN_H, &[(Btn::new(tr("Cancel")), Hit::Action("export_cancel"))]);
                return;
            }
            ExportState::Done { path, size } => {
                self.dialog_title(c, r, tr("Your video is ready"));
                let q = rect(r.x, y + 6.0, 44.0, 44.0);
                c.fill_round(q, 22.0, p.green.fade(0.18));
                c.icon(&icons::CHECK, q.centered(20.0, 20.0), p.green);
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                c.text(&name, rect(r.x + 58.0, y + 7.0, r.w - 58.0, 20.0), Font::BodyBold, p.t1, Align::Left);
                c.text(&export::size_text(size), rect(r.x + 58.0, y + 28.0, r.w - 58.0, 18.0), Font::Small, p.t3, Align::Left);
                let list = [
                    (Btn::new(tr("Show in folder")).icon(&icons::FOLDER), Hit::Action("export_show")),
                    (Btn::new(tr("Done")).primary(), Hit::Action("export_close")),
                ];
                self.buttons_right(c, r.right(), r.bottom() - BTN_H, &list);
                return;
            }
            ExportState::Failed(e) => {
                let words = format!("{}: {}", tr("The export failed"), crate::i18n::tr_dyn(&e));
                c.text_block(&words, rect(r.x, y, r.w, 54.0), Font::Body, p.red);
                y += 64.0;
            }
            ExportState::Idle => {}
        }
        self.dialog_title(c, r, tr("Export"));
        const ROW: f32 = 52.0;
        let card = c.rows_card(r.x, y, r.w, 4, ROW);
        let res = [720, 1080, 2160];
        let cur = res.iter().position(|v| *v == self.set.export_res).unwrap_or(1);
        self.choice_row(c, card, 0, ROW, tr("Resolution"), &["720p", "1080p", "4K"], cur, "res");
        let proj = format!("{} ({}:{})", tr("Project"), self.project.aspect[0], self.project.aspect[1]);
        let cur = export::ASPECTS.iter().position(|(k, _)| *k == self.set.export_aspect).unwrap_or(0);
        self.choice_row(c, card, 1, ROW, tr("Format"), &[proj.as_str(), "16:9", "9:16", "1:1"], cur, "aspect");
        let cur = if self.set.export_codec == "hevc" { 1 } else { 0 };
        self.choice_row(c, card, 2, ROW, tr("Video codec"), &[tr("H.264 (everywhere)"), "H.265"], cur, "codec");
        let label = tr("Use the graphics card");
        let q = c.setting(card, 3, ROW, label, &self.hw_label.clone().unwrap_or_default(), parts::TOGGLE_W);
        self.switch(c, q, label, self.set.hw, Hit::Toggle("hw"));
        y = card.bottom() + 16.0;
        // where it goes, and what it will be
        let spec = self.spec();
        let (ow, oh) = render::out_size(spec.aspect.unwrap_or(self.project.aspect), spec.short);
        let secs = self.project.duration() as f64 / self.project.fps();
        let (bytes, time) = export::guess(&self.project, &spec, &self.set.learned);
        let weigh = match (self.project.duration() > 0, time) {
            (false, _) => tr("The timeline is empty").to_string(),
            (_, Some(t)) => fill(tr("About {a}, made in about {b}"), &[&export::size_text(bytes), &clock(t.max(1.0))]),
            _ => fill(tr("About {a}"), &[&export::size_text(bytes)]),
        };
        c.text(&weigh, rect(r.x + 2.0, y, r.w - 4.0, 20.0), Font::BodyBold, p.t1, Align::Left);
        c.text(&format!("{ow} × {oh} · {} fps · {}", self.project.fps, clock(secs)), rect(r.x + 2.0, y, r.w - 4.0, 20.0), Font::Small, p.t3, Align::Right);
        y += 28.0;
        let b = Btn::new(tr("Change"));
        let bw = c.btn_w(&b);
        c.icon(&icons::FOLDER, rect(r.x + 2.0, y + 8.0, 16.0, 16.0), p.t3);
        c.text(&spec.dir.display().to_string(), rect(r.x + 26.0, y, r.w - bw - 40.0, BTN_H), Font::Small, p.t2, Align::Left);
        self.button(c, rect(r.right() - bw, y, bw, BTN_H), &b, Hit::Action("out_dir"), true);
        // a film would be made without the files that are not there: said before
        let holes = self.project.holes();
        if holes > 0 {
            let words = fill(tr("{} file(s) of this project cannot be found"), &[&holes.to_string()]);
            let w = r.w - 230.0;
            let h = c.text_height(&words, w, Font::Small).min(BTN_H + 8.0);
            c.text_block(&words, rect(r.x + 2.0, r.bottom() - BTN_H + (BTN_H - h) / 2.0, w, h), Font::Small, p.red);
        }
        let list = [(Btn::new(tr("Cancel")), Hit::Action("dialog_close")), (Btn::new(tr("Export")).icon(&ic::EXPORT).primary(), Hit::Action("export_go"))];
        self.buttons_right(c, r.right(), r.bottom() - BTN_H, &list);
    }

    /// Row `i` of a card with a few choices on its right.
    #[allow(clippy::too_many_arguments)]
    fn choice_row(&mut self, c: &mut Canvas, card: Rect, i: usize, row: f32, label: &str, labels: &[&str], cur: usize, key: &'static str) {
        let w = c.choices_w(labels);
        let r = c.setting(card, i, row, label, "", w);
        self.segmented(c, r.centered(w, BTN_H), labels, cur, key);
    }

    fn paint_help(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        self.dialog_title(c, r, tr("Keyboard shortcuts"));
        let keys: [(&str, &str); 29] = [
            ("Space", tr("Play / pause")),
            ("J  K  L", tr("Backwards, stop, forwards (again: faster)")),
            ("←  →", tr("One frame (Shift: one second)")),
            ("↑  ↓", tr("Previous / next cut")),
            ("Home  End", tr("Start / end")),
            ("S", tr("Split at the playhead")),
            ("Delete", tr("Delete the selected clips")),
            ("Shift+Delete", tr("Delete and close the gap")),
            ("Ctrl+click", tr("Select several clips")),
            ("Ctrl+A", tr("Select everything")),
            ("Ctrl+C  X", tr("Copy, cut the selected clips")),
            ("Ctrl+V", tr("Paste at the playhead")),
            ("Ctrl+D", tr("Duplicate")),
            ("Ctrl+Z", tr("Undo")),
            ("Ctrl+Y", tr("Redo")),
            ("T", tr("Add a text")),
            ("R", tr("Record a voice (again: stop)")),
            ("P", tr("Save this frame as a picture")),
            ("N", tr("Snapping on or off")),
            ("+  −", tr("Zoom the timeline")),
            ("Z", tr("Show the whole timeline")),
            ("Ctrl+wheel", tr("Zoom around the mouse")),
            ("Ctrl+I", tr("Import media")),
            ("Ctrl+E", tr("Export")),
            ("Ctrl+S", tr("Save now (saving is automatic)")),
            ("Ctrl+Shift+S", tr("Save project as…")),
            ("Ctrl+N  Ctrl+O", tr("New project / open a project")),
            ("Esc", tr("Clear the selection, close a dialog")),
            ("F1", tr("Keyboard shortcuts")),
        ];
        let col_w = (r.w - 24.0) / 2.0;
        let per = keys.len().div_ceil(2);
        for (i, (k, what)) in keys.iter().enumerate() {
            let x = r.x + (i / per) as f32 * (col_w + 24.0);
            let y = r.y + 34.0 + (i % per) as f32 * 32.0;
            let kw = c.text_width(k, Font::SmallBold).ceil() + 16.0;
            let kr = rect(x, y + 4.0, kw, 24.0);
            c.fill_round(kr, 7.0, p.fill);
            c.text(k, kr, Font::SmallBold, p.t1, Align::Center);
            let tx = x + kw.max(76.0) + 12.0;
            c.text(what, rect(tx, y, x + col_w - tx, 32.0), Font::Small, p.t2, Align::Left);
        }
        self.buttons_right(c, r.right(), r.bottom() - BTN_H, &[(Btn::new(tr("Close")).primary(), Hit::Action("dialog_close"))]);
    }

    fn paint_settings(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        self.dialog_title(c, r, tr("Settings"));
        const ROW: f32 = 60.0;
        let card = c.rows_card(r.x, r.y + 36.0, r.w, 5, ROW);
        // the language: the one in use by its own name; a click opens the list of them all
        let name = lang_choices()[lang_index(&self.set.lang)].1;
        let w = c.drop_w(name);
        let q = c.setting(card, 0, ROW, tr("Language"), "", w).centered(w, BTN_H);
        let hit = Hit::Action("lang_open");
        c.drop(q, tr("Language"), name, self.st(&hit).on(matches!(self.menu, Some(super::Menu::Lang(_)))), &hit);
        self.hits.add(q, hit);
        self.lang_at = q;
        let cur = match self.set.theme.as_str() {
            "dark" => 1,
            "light" => 2,
            _ => 0,
        };
        self.choice_row(c, card, 1, ROW, tr("Appearance"), &[tr("Like Windows"), tr("Dark"), tr("Light")], cur, "theme");
        let label = tr("Export with the graphics card");
        let q = c.setting(card, 2, ROW, label, "", parts::TOGGLE_W);
        self.switch(c, q, label, self.set.hw, Hit::Toggle("hw"));
        let b = Btn::new(tr("Change"));
        let bw = c.btn_w(&b);
        let q = c.setting(card, 3, ROW, tr("Exports go to"), &self.set.out_dir().display().to_string(), bw);
        self.button(c, q.centered(bw, BTN_H), &b, Hit::Action("out_dir"), true);
        let ff = match &self.tools {
            Tools::Ready => crate::tools::tools_dir().display().to_string(),
            Tools::Missing => tr("FFmpeg is not installed yet").to_string(),
            Tools::Coming => tr("FFmpeg is on its way: another Plume app is downloading it.").to_string(),
            Tools::Installing(f) => fill(tr("Downloading FFmpeg… {}%"), &[&format!("{:.0}", f * 100.0)]),
            Tools::Failed(e) => e.clone(),
        };
        let b = Btn::new(tr("Install FFmpeg"));
        let missing = matches!(self.tools, Tools::Missing | Tools::Failed(_));
        let bw = if missing { c.btn_w(&b) } else { 0.0 };
        let q = c.setting(card, 4, ROW, "FFmpeg", &ff, bw);
        if missing {
            self.button(c, q.centered(bw, BTN_H), &b, Hit::InstallTools, true);
        }
        let y = r.bottom() - BTN_H;
        c.text(&format!("Plume Cut {}", plume_update::VERSION), rect(r.x + 2.0, y, 200.0, BTN_H), Font::Small, p.t3, Align::Left);
        self.buttons_right(c, r.right(), y, &[(Btn::new(tr("Close")).primary(), Hit::Action("dialog_close"))]);
    }

    /// The window's single text field, over the field being typed in.
    fn place_edit(&mut self, fields: &[(&'static str, Rect)]) {
        let p = self.pal.clone();
        let want = self.edit_for.and_then(|k| fields.iter().find(|(f, _)| *f == k).map(|(_, r)| (k, *r)));
        match want {
            Some((k, r)) => {
                let multi = k == "text";
                let inner = if multi { r.inset_xy(10.0, 8.0) } else { r.inset_xy(if k == "value" { 6.0 } else { 10.0 }, ((r.h - 20.0) / 2.0).max(1.0)) };
                if self.edit_shown != Some(k) {
                    let text = match k {
                        "text" => self.sel().and_then(|c| c.text.as_ref()).map(|t| t.text.clone()).unwrap_or_default(),
                        "value" => self.value_text(),
                        _ => self.project.name.clone(),
                    };
                    let style = EditStyle {
                        fg: p.t1,
                        bg: p.fill.over(p.card.over(p.bg)),
                        size: 13.0,
                        select: Some((0, text.encode_utf16().count())),
                        placeholder: String::new(),
                        password: false,
                        multiline: multi,
                    };
                    self.win.edit_show(inner, &text, &style);
                    self.win.edit_focus();
                    self.edit_shown = Some(k);
                } else {
                    self.win.edit_place(inner);
                }
            }
            None => {
                if self.edit_shown.is_some() {
                    self.win.edit_hide();
                    self.edit_shown = None;
                }
                self.edit_for = None;
                self.typing = None;
            }
        }
    }

    // ───────────────────────── small pictures ─────────────────────────

    /// A frame as a bitmap of this window, made once.
    pub fn kept(&mut self, c: &mut Canvas, key: u64, f: &crate::ffmpeg::Frame) -> Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap> {
        let id = draw::target_id(c);
        if self.bitmaps.0 != id || self.bitmaps.1.len() > 300 {
            self.bitmaps = (id, Default::default());
        }
        if let Some(b) = self.bitmaps.1.get(&key) {
            return Some(b.clone());
        }
        let b = draw::bitmap(c, f)?;
        self.bitmaps.1.insert(key, b.clone());
        Some(b)
    }

    /// Asks for the pictures of the recent projects not asked for yet, once they are known to be there: a frame of their
    /// first video or photo. One thread at a time.
    fn ask_covers(&mut self) {
        if self.tools != Tools::Ready || self.covers_busy {
            return;
        }
        let there = self.cards.iter().filter(|r| matches!(r.card, Look::There(_)));
        let list: Vec<PathBuf> = there.map(|r| &r.file).filter(|f| !self.covers.contains_key(*f)).cloned().collect();
        if list.is_empty() {
            return;
        }
        for f in &list {
            self.covers.insert(f.clone(), None);
        }
        self.covers_busy = true;
        let s = self.win.sender();
        std::thread::spawn(move || {
            for f in list {
                let Some(frame) = crate::project::load(&f).ok().and_then(|p| preview::cover(&p)) else { continue };
                let frame = std::sync::Arc::new(frame);
                s.send(move |h, cx| {
                    if let Some(app) = super::with_app(h) {
                        // (not the one drawn before the project changed)
                        app.bitmaps.1.remove(&cover_key(&f));
                        app.covers.insert(f, Some(frame));
                        cx.repaint();
                    }
                });
            }
            s.send(|h, cx| {
                if let Some(app) = super::with_app(h) {
                    app.covers_busy = false;
                    cx.repaint();
                }
            });
        });
    }
}

/// A length at the bottom right of a picture.
fn pic_badge(c: &mut Canvas, pic: Rect, words: &str) {
    let w = c.text_width(words, Font::SmallBold).ceil() + 14.0;
    let q = rect(pic.right() - w - 6.0, pic.bottom() - 26.0, w, 20.0);
    c.fill_round(q, 10.0, BLACK.fade(0.62));
    c.text(words, q, Font::SmallBold, WHITE, Align::Center);
}

fn cover_key(f: &std::path::Path) -> u64 {
    parts::key_of(&("cover", f))
}

/// The index of a media's thumbnail in the bin (those of its filmstrip begin at 0).
pub const THUMB: usize = 0xffff;

/// Key of a small picture kept by the canvas: media, index.
pub fn thumb_key(generation: u64, media: u64, i: usize) -> u64 {
    0x1000_0000_0000_0000 | ((generation & 0xfff) << 48) | ((media & 0xffff_ffff) << 16) | (i as u64 & 0xffff)
}

fn ago(t: std::time::SystemTime) -> String {
    let s = t.elapsed().map(|d| d.as_secs()).unwrap_or(0);
    if s < 60 {
        tr("just now").to_string()
    } else if s < 3600 {
        fill(tr("{} min ago"), &[&(s / 60).to_string()])
    } else if s < 86_400 {
        fill(tr("{} h ago"), &[&(s / 3600).to_string()])
    } else {
        fill(tr("{} days ago"), &[&(s / 86_400).to_string()])
    }
}
