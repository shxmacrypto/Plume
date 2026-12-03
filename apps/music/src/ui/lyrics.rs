//! The lyrics on screen: the line sung in full light, the source and the timing under them, and the dialog to choose
//! among what was found.

use super::{App, Hit, Menu, MenuAct, Modal, draw, with_app};
use crate::{
    i18n::{fill, tr},
    library::{Track, clock},
    lyrics::{self, Found, Why},
};
use plume_ui::{Align, Canvas, Color, Cx, Font, Pt, Rect, icons, rect};
use std::time::{Duration, Instant};

/// How much one click shifts the timing, in seconds.
const STEP: f64 = 0.25;
const ROW: f32 = 74.0;

/// The heights of the lines, for a song, a size and a width.
pub struct Layout {
    key: (u64, u32, u32),
    ys: Vec<f32>,
    total: f32,
}

/// The lyrics to choose from.
pub struct Others {
    pub key: String,
    pub list: Vec<Found>,
    pub done: bool,
    pub scroll: f32,
}

impl App {
    // ───────────────────────── finding them ─────────────────────────

    /// Looks for the lyrics of a song (`again`: even if they were searched for recently).
    pub fn load_lyrics(&mut self, t: &Track, again: bool) {
        if !again && (self.lyrics.as_ref().is_some_and(|(k, _)| *k == t.key) || self.lyrics_loading.as_deref() == Some(t.key.as_str())) {
            return;
        }
        self.lyrics = None;
        self.lyrics_loading = Some(t.key.clone());
        let t = t.clone();
        let sender = self.win.sender();
        self.pool.run(move || {
            let l = lyrics::find(&t, again);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h)
                    && app.lyrics_loading.as_deref() == Some(t.key.as_str())
                {
                    app.lyrics_loading = None;
                    app.lyrics = Some((t.key.clone(), l));
                    app.lyr_gen += 1;
                    app.lyr_manual = None;
                    cx.repaint();
                }
            });
        });
    }

    fn reload_lyrics(&mut self, again: bool) {
        if let Some(t) = self.current().cloned() {
            self.lyrics = None;
            self.lyrics_loading = None;
            self.lyric_y = 0.0;
            self.load_lyrics(&t, again);
        }
    }

    /// What the buttons and the menu of the lyrics do.
    pub fn lyrics_act(&mut self, a: &'static str, cx: &mut Cx) {
        if a == "overlay" {
            self.toggle_overlay(cx);
            return;
        }
        let Some(t) = self.current().cloned() else { return };
        match a {
            "again" => {
                lyrics::automatic(&t);
                self.reload_lyrics(true);
            }
            "others" => self.open_others(t),
            "import" => {
                let files = plume_ui::dialogs::pick_files(self.win.hwnd, tr("Import a .lrc file…"));
                if let Some(f) = files.into_iter().next() {
                    if lyrics::import(&t, &f).is_ok() {
                        self.close_modal(cx);
                        self.reload_lyrics(false);
                        self.say(tr("Lyrics imported"), cx);
                    } else {
                        self.say(tr("No lyrics in this file."), cx);
                    }
                }
            }
            "hide" => {
                lyrics::hide(&t);
                self.close_modal(cx);
                self.reload_lyrics(false);
            }
            "auto" => {
                lyrics::automatic(&t);
                self.close_modal(cx);
                self.reload_lyrics(true);
            }
            "earlier" | "later" | "reset" => {
                if let Some((k, ans)) = &mut self.lyrics
                    && *k == t.key
                    && let Some(l) = &mut ans.lyrics
                {
                    l.shift = match a {
                        "earlier" => (l.shift + STEP).min(30.0),
                        "later" => (l.shift - STEP).max(-30.0),
                        _ => 0.0,
                    };
                    lyrics::set_shift(&t, l.shift);
                    self.lyr_manual = None;
                }
            }
            _ => {}
        }
        cx.repaint();
    }

    pub fn lyrics_menu(&mut self, p: Pt, cx: &mut Cx) {
        let Some(t) = self.current() else { return };
        let picked = lyrics::picked(t);
        let shifted = self.lyrics.as_ref().and_then(|(_, a)| a.lyrics.as_ref()).is_some_and(|l| l.shift != 0.0);
        let mut items = vec![
            (tr("Other lyrics…").to_string(), MenuAct::Lyrics("others")),
            (tr("Import a .lrc file…").into(), MenuAct::Lyrics("import")),
            (tr("Search again").into(), MenuAct::Lyrics("again")),
        ];
        if shifted {
            items.push((tr("Reset the timing").into(), MenuAct::Lyrics("reset")));
        }
        if picked {
            items.push((tr("Back to automatic").into(), MenuAct::Lyrics("auto")));
        }
        items.push((tr("No lyrics for this song").into(), MenuAct::Lyrics("hide")));
        let on = self.overlay.as_ref().is_some_and(|o| o.on);
        items.push(((if on { tr("Hide the lyrics over games") } else { tr("Lyrics over games (Ctrl+Shift+L)") }).into(), MenuAct::Lyrics("overlay")));
        self.menu = Some(Menu { x: p.x - 180.0, y: p.y, items });
        cx.repaint();
    }

    fn open_others(&mut self, t: Track) {
        self.modal = Some(Modal::Lyrics);
        self.edit_for = None;
        self.others = Some(Others { key: t.key.clone(), list: Vec::new(), done: false, scroll: 0.0 });
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let key = t.key.clone();
            lyrics::others(&t, |found| {
                let key = key.clone();
                sender.send(move |h, cx| {
                    if let Some(o) = with_app(h).and_then(|app| app.others.as_mut()).filter(|o| o.key == key) {
                        for f in found {
                            if !o.list.iter().any(|x| x.text == f.text) {
                                o.list.push(f);
                            }
                        }
                        // the surest first
                        o.list.sort_by_key(|f| std::cmp::Reverse((f.fit, f.synced)));
                        cx.repaint();
                    }
                });
            });
            sender.send(move |h, cx| {
                if let Some(o) = with_app(h).and_then(|app| app.others.as_mut()).filter(|o| o.key == key) {
                    o.done = true;
                    cx.repaint();
                }
            });
        });
    }

    pub fn choose_lyrics(&mut self, i: usize, cx: &mut Cx) {
        let Some(t) = self.current().cloned() else { return };
        let Some(f) = self.others.as_ref().filter(|o| o.key == t.key).and_then(|o| o.list.get(i)).cloned() else { return };
        lyrics::choose(&t, &f);
        self.others = None;
        self.close_modal(cx);
        self.reload_lyrics(false);
        self.say(fill(tr("Lyrics from {s}"), &[&f.source]), cx);
    }

    /// The wheel over the lyrics.
    pub fn scroll_lyrics(&mut self, dy: f32) {
        let max = self.lyr_layout.as_ref().map(|l| (l.total - self.lyr_rect.h * 0.5).max(0.0)).unwrap_or(0.0);
        self.lyric_y = (self.lyric_y - dy * 90.0).clamp(0.0, max);
        self.lyr_manual = Some(Instant::now());
    }

    // ───────────────────────── on screen ─────────────────────────

    /// "LRCLIB", "a .lrc file next to the song"…
    fn source_label(s: &str) -> String {
        match s {
            "file" => tr("a .lrc file next to the song").into(),
            "tag" => tr("the song's own tag").into(),
            s => s.into(),
        }
    }

    pub fn paint_lyrics(&mut self, c: &mut Canvas, r: Rect, big: bool) {
        let p = self.pal.clone();
        let white = Color::hex(0xffffff);
        let (ink, dim) = if big { (white, white.fade(0.52)) } else { (p.t1, p.t3) };
        let Some(t) = self.current().cloned() else { return };
        let ans = match &self.lyrics {
            Some((k, a)) if *k == t.key => a.clone(),
            _ => {
                let text = if self.lyrics_loading.is_some() { tr("Looking for lyrics…") } else { tr("No lyrics for this song.") };
                c.text(text, rect(r.x + 20.0, r.y + 20.0, r.w - 40.0, 30.0), Font::Body, if big { white.fade(0.7) } else { dim }, Align::Left);
                return;
            }
        };
        let Some(l) = ans.lyrics else {
            let text = match ans.why {
                Why::Instrumental => tr("Nobody sings in this song."),
                Why::Hidden => tr("You chose no lyrics for this song."),
                Why::Offline => tr("Could not look for lyrics. Check your connection."),
                Why::NotFound => tr("No lyrics for this song."),
            };
            c.text(text, rect(r.x + 20.0, r.y + 20.0, r.w - 40.0, 30.0), Font::Body, if big { white.fade(0.8) } else { p.t2 }, Align::Left);
            let mut y = r.y + 64.0;
            for (label, act) in [(tr("Search again"), "again"), (tr("Other lyrics…"), "others"), (tr("Import a .lrc file…"), "import")] {
                let bw = (c.text_width(label, Font::BodyBold) + 36.0).min(r.w - 40.0);
                self.glass(c, rect(r.x + 20.0, y, bw, 36.0), label, Hit::Lyrics(act), big);
                y += 46.0;
            }
            return;
        };
        // the words
        let foot = if big { 48.0 } else { 78.0 };
        let body = rect(r.x, r.y, r.w, r.h - foot);
        self.lyr_rect = body;
        let size = [if big { 26.0 } else { 18.0 }, if big { 32.0 } else { 21.0 }, if big { 40.0 } else { 25.0 }][self.set.lyrics_size.min(2) as usize];
        let x = r.x + 20.0;
        let w = r.w - 40.0;
        let gap = size * 0.55;
        // the heights, measured once
        let key = (self.lyr_gen, (size * 4.0) as u32, w as u32);
        if self.lyr_layout.as_ref().is_none_or(|y| y.key != key) {
            let mut ys = Vec::with_capacity(l.lines.len());
            let mut y = 0.0;
            for (_, line) in &l.lines {
                ys.push(y);
                let text = if line.is_empty() { "♪" } else { line.as_str() };
                y += draw::text_wrap(c, text, rect(x, 0.0, w, 0.0), size, 800, ink, Align::Left, false) + gap;
            }
            self.lyr_layout = Some(Layout { key, ys, total: y });
        }
        let Some(lay) = self.lyr_layout.take() else { return };
        // a little ahead: the line lights up as it is sung
        let current = l.current(self.st.pos + 0.25);
        // the wheel was used: no following for a while
        let manual = self.lyr_manual.is_some_and(|t| !l.synced || t.elapsed() < Duration::from_secs(5));
        if l.synced && !manual {
            let target = current.and_then(|i| lay.ys.get(i)).map(|y| (y - body.h * 0.33).max(0.0)).unwrap_or(0.0);
            let dt = self.lyr_at.elapsed().as_secs_f32().min(0.1);
            let k = if self.reduced() { 1.0 } else { 1.0 - (-dt / 0.11).exp() };
            self.lyric_y += (target - self.lyric_y) * k;
        }
        self.lyr_at = Instant::now();
        // (with the glass: the line sung glows through it)
        let glow = if big { self.cover_colors()[0].mix(white, 0.5) } else { p.accent };
        c.clip(body);
        for (i, (_, line)) in l.lines.iter().enumerate() {
            let Some(top) = lay.ys.get(i).copied() else { break };
            let ly = body.y + 10.0 + top - self.lyric_y;
            let lh = lay.ys.get(i + 1).copied().unwrap_or(lay.total) - top;
            if ly + lh < body.y || ly > body.bottom() {
                continue;
            }
            let active = current == Some(i) || !l.synced;
            let past = current.is_some_and(|c_| i < c_);
            let col = match (active, past) {
                (true, _) if !l.synced && big => white.fade(0.92),
                (true, _) => ink,
                (_, true) => dim.fade(0.85),
                _ => dim,
            };
            let text = if line.is_empty() { "♪" } else { line.as_str() };
            if l.synced && current == Some(i) && self.set.glass {
                self.line_glow(c, i, rect(x, ly, w, lh - gap), glow);
                // and the words themselves shine a little around their edges
                for (dx, dy) in [(-1.5, 0.0), (1.5, 0.0), (0.0, -1.5), (0.0, 1.5)] {
                    draw::text_wrap(c, text, rect(x + dx, ly + dy, w, lh), size, 800, glow.fade(0.22), Align::Left, true);
                }
            }
            draw::text_wrap(c, text, rect(x, ly, w, lh), size, 800, col, Align::Left, true);
            if l.synced {
                self.hits.add(rect(x, ly, w, lh - gap * 0.5).intersect(&body), Hit::LyricLine(i));
            }
        }
        c.unclip();
        self.lyr_layout = Some(lay);
        // where they come from, and their timing
        let soft = if big { white.fade(0.6) } else { p.t3 };
        let mut label = fill(tr("Lyrics from {s}"), &[&Self::source_label(&l.source)]);
        if !l.synced {
            label.push_str(" · ");
            label.push_str(tr("not timed"));
        } else if l.shift != 0.0 {
            let s = format!("{}", l.shift.abs());
            label.push_str(" · ");
            label.push_str(&fill(if l.shift > 0.0 { tr("{n} s earlier") } else { tr("{n} s later") }, &[&s]));
        }
        let more = rect(r.right() - 48.0, r.bottom() - 38.0, 32.0, 32.0);
        self.icon_btn(c, &icons::MORE, more, Hit::LyricsMore, soft);
        let mut right = more.x - 6.0;
        if l.synced {
            for (text, act) in [(tr("Later"), "later"), (tr("Earlier"), "earlier")] {
                let bw = c.text_width(text, Font::Small) + 22.0;
                right -= bw;
                self.glass_small(c, rect(right, r.bottom() - 36.0, bw, 28.0), text, Hit::Lyrics(act), big);
                right -= 6.0;
            }
        }
        let line = if big { rect(x, r.bottom() - 38.0, (right - x - 8.0).max(0.0), 32.0) } else { rect(x, r.bottom() - 72.0, w, 24.0) };
        c.text(&label, line, Font::Small, soft, Align::Left);
    }

    /// A quiet button, on the page or over the background of "Now playing".
    fn glass(&mut self, c: &mut Canvas, r: Rect, label: &str, hit: Hit, big: bool) {
        let ink = if big { Color::hex(0xffffff) } else { self.pal.t1 };
        let hot = self.hovered(&hit);
        c.fill_round(r, r.h / 2.0, ink.fade(if hot { 0.2 } else { 0.1 }));
        c.text(label, r, Font::BodyBold, ink, Align::Center);
        self.hits.add(r, hit);
    }

    fn glass_small(&mut self, c: &mut Canvas, r: Rect, label: &str, hit: Hit, big: bool) {
        let ink = if big { Color::hex(0xffffff) } else { self.pal.t1 };
        let hot = self.hovered(&hit);
        c.fill_round(r, r.h / 2.0, ink.fade(if hot { 0.2 } else { 0.09 }));
        c.text(label, r, Font::Small, ink.fade(0.9), Align::Center);
        self.hits.add(r, hit);
    }

    /// "Other lyrics…": what was found, to choose from.
    pub fn paint_others(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let p = self.pal.clone();
        c.fill(rect(0.0, 0.0, w, h), Color::hex(0).fade(if p.dark { 0.5 } else { 0.28 }));
        self.hits.add(rect(0.0, 0.0, w, h), Hit::Nothing);
        let (mw, mh) = ((w - 80.0).min(740.0), (h - 80.0).min(620.0));
        let b = rect((w - mw) / 2.0, (h - mh) / 2.0, mw, mh);
        c.fill_round(b, 20.0, p.solid);
        c.stroke_round(b, 20.0, p.ring, 1.0);
        self.hits.add(b, Hit::Nothing);
        c.text(tr("Other lyrics"), rect(b.x + 28.0, b.y + 22.0, mw - 56.0, 30.0), Font::Large, p.t1, Align::Left);
        let song = self.current().cloned().unwrap_or_default();
        let sub = format!("{} — {}  ·  {}", song.title, song.artist, clock(song.dur));
        c.text(&sub, rect(b.x + 28.0, b.y + 52.0, mw - 56.0, 22.0), Font::Small, p.t2, Align::Left);
        let area = rect(b.x + 16.0, b.y + 84.0, mw - 32.0, mh - 84.0 - 72.0);
        let Some(o) = &self.others else { return };
        let (list, done, scroll) = (o.list.clone(), o.done, o.scroll);
        let total = list.len() as f32 * (ROW + 6.0) + if done { 0.0 } else { 40.0 };
        let max = (total - area.h).max(0.0);
        let scroll = scroll.min(max);
        if let Some(o) = self.others.as_mut() {
            o.scroll = scroll;
        }
        c.clip(area);
        let mut y = area.y - scroll;
        for (i, f) in list.iter().enumerate() {
            let row = rect(area.x, y, area.w, ROW);
            y += ROW + 6.0;
            if row.bottom() < area.y || row.y > area.bottom() {
                continue;
            }
            let hit = Hit::LyricsPick(i);
            let hot = self.hovered(&hit);
            c.fill_round(row, 12.0, p.t1.fade(if hot { 0.1 } else { 0.045 }));
            let tag = |c: &mut Canvas, right: f32, text: &str, col: Color| -> f32 {
                let tw = c.text_width(text, Font::SmallBold) + 18.0;
                let r = rect(right - tw, row.y + 10.0, tw, 22.0);
                c.fill_round(r, 11.0, col.fade(0.16));
                c.text(text, r, Font::SmallBold, col, Align::Center);
                right - tw - 6.0
            };
            let mut right = row.right() - 12.0;
            right = tag(c, right, if f.synced { tr("Timed") } else { tr("Not timed") }, if f.synced { p.accent } else { p.t2 });
            right = tag(c, right, &f.source, p.t2);
            if f.dur > 0.0 {
                let d = f.dur - song.dur;
                let text = if song.dur > 0.0 && d.abs() >= 1.0 { format!("{} ({:+.0} s)", clock(f.dur), d) } else { clock(f.dur) };
                right = tag(c, right, &text, if f.same() { p.t2 } else { Color::hex(0xf59e0b) });
            }
            c.text(
                &format!("{} — {}", f.title, f.artist),
                rect(row.x + 14.0, row.y + 9.0, (right - row.x - 20.0).max(40.0), 24.0),
                Font::BodyBold,
                p.t1,
                Align::Left,
            );
            let note = if f.album.is_empty() { f.preview() } else { format!("{}  ·  {}", f.album, f.preview()) };
            c.text(&note, rect(row.x + 14.0, row.y + 40.0, row.w - 28.0, 22.0), Font::Small, p.t3, Align::Left);
            self.hits.add(row.intersect(&area), hit);
        }
        if !done {
            c.text(tr("Looking for lyrics…"), rect(area.x + 14.0, y, area.w, 34.0), Font::Body, p.t3, Align::Left);
        } else if list.is_empty() {
            c.text(tr("Nothing else was found."), rect(area.x + 14.0, y, area.w, 34.0), Font::Body, p.t3, Align::Left);
        }
        c.unclip();
        if max > 0.0 {
            let th = (area.h * area.h / total).max(30.0);
            c.fill_round(rect(b.right() - 11.0, area.y + (area.h - th) * scroll / max, 4.0, th), 2.0, p.t1.fade(0.25));
        }
        let by = b.bottom() - 56.0;
        let mut x = b.x + 24.0;
        for (label, act) in [(tr("Import a .lrc file…"), "import"), (tr("No lyrics"), "hide"), (tr("Automatic"), "auto")] {
            let bw = c.text_width(label, Font::BodyBold) + 32.0;
            self.pill(c, rect(x, by, bw, 36.0), label, false, Hit::Lyrics(act));
            x += bw + 8.0;
        }
        let label = tr("Close");
        let bw = c.text_width(label, Font::BodyBold) + 40.0;
        self.pill(c, rect(b.right() - 24.0 - bw, by, bw, 36.0), label, true, Hit::ModalCancel);
    }

    pub fn scroll_others(&mut self, dy: f32) {
        if let Some(o) = self.others.as_mut() {
            o.scroll = (o.scroll - dy * 90.0).max(0.0);
        }
    }
}
