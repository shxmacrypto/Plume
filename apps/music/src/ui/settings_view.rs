//! The settings page.

use super::{App, Hit};
use crate::{
    audio::Cmd,
    cache,
    eq::PRESETS,
    i18n::{fill, filled, tr},
    yt,
};
use plume_ui::{
    Align, Btn, Canvas, Color, Cx, Font, Rect, Role, Tone,
    parts::{BTN_H, BTN_SMALL_H, TOGGLE_W},
    rect,
};

/// Room for streamed songs (MB; 0: no limit).
const CACHE_SIZES: [u64; 6] = [500, 1024, 2048, 5120, 10240, 0];
/// Songs heard once go after this many songs (0: kept).
const DROP_AFTER: [u32; 4] = [0, 1, 3, 10];
const KEEP_PLAYS: [u32; 4] = [2, 3, 5, 10];
const CLIP_QUALITY: [&str; 5] = ["auto", "360", "480", "720", "1080"];

/// The backgrounds of "Now playing": the first five stand still, drift or play the clip, the others follow the music.
pub fn backgrounds() -> [(&'static str, &'static str); 14] {
    [
        ("cover", tr("Cover and its colors")),
        ("blur", tr("Cover")),
        ("gif", tr("Animated GIF")),
        ("plain", tr("Plain")),
        ("video", tr("Music video")),
        ("bars", tr("Bars")),
        ("circle", tr("Circle")),
        ("waves", tr("Waves")),
        ("particles", tr("Particles")),
        ("aurora", tr("Aurora")),
        ("fluid", tr("Fluid")),
        ("silk", tr("Silk")),
        ("spectrum", tr("Soft spectrum")),
        ("tide", tr("Tide")),
    ]
}

/// The language setting's choices: "system" (Plume's or Windows' language), then every language of Plume.
pub fn lang_choices() -> Vec<(&'static str, &'static str)> {
    std::iter::once(("system", tr("System"))).chain(plume_ui::lang::ALL.iter().map(|(_, code, name)| (*code, *name))).collect()
}

/// How the language setting reads: "System", or the language by its own name.
fn lang_name(setting: &str) -> &'static str {
    let code = plume_ui::lang::Lang::parse(setting).map_or("system", |l| l.code());
    lang_choices().into_iter().find(|c| c.0 == code).map_or(tr("System"), |c| c.1)
}

/// The groups of the page, in its order (a button for each at its top).
const GROUPS: [&str; 13] = [
    "Appearance",
    "Now playing",
    "Lyrics over games",
    "Playback",
    "Equalizer",
    "Downloads and storage",
    "Cache",
    "Tools",
    "Jam",
    "Phone",
    "Accounts",
    "Lyrics translation",
    "Keyboard shortcuts",
];

const ACCENTS: [&str; 7] = ["cover", "rose", "teal", "blue", "green", "orange", "violet"];

/// From one dot of colour to the next.
const DOT: f32 = 34.0;

fn color_name(c: &str) -> &'static str {
    match c {
        "cover" => tr("From the cover"),
        "teal" => tr("Teal"),
        "blue" => tr("Blue"),
        "green" => tr("Green"),
        "orange" => tr("Orange"),
        "violet" => tr("Violet"),
        "white" => tr("White"),
        _ => tr("Pink"),
    }
}

/// A row of a card of settings: what it is, a line that explains it, and its control.
pub struct SetRow {
    label: String,
    sub: String,
    ctl: Ctl,
}

impl SetRow {
    pub fn new(label: impl Into<String>, sub: impl Into<String>, ctl: Ctl) -> SetRow {
        SetRow { label: label.into(), sub: sub.into(), ctl }
    }
}

/// The control of a row.
pub enum Ctl {
    None,
    Toggle(Hit, bool),
    /// A few choices, on one line or more.
    Choices(Vec<Choices>),
    /// `Hit::Slider`'s name, its value (0 to 1) and how it is written.
    Slider(&'static str, f32, String),
    Buttons(Vec<SetBtn>),
    /// Opens a menu: what is chosen, and whether it is open.
    Drop(Hit, String, bool),
    /// Colours to choose from (`Hit::Choice`'s name), and the one in use.
    Dots(&'static str, &'static [&'static str], String),
    Text(String),
}

/// A line of choices: `Hit::Choice(name, i)`; `cur` out of range: none of them.
pub struct Choices {
    labels: Vec<String>,
    cur: usize,
    name: &'static str,
}

impl Choices {
    fn new(labels: &[&str], cur: usize, name: &'static str) -> Choices {
        Choices { labels: labels.iter().map(|l| l.to_string()).collect(), cur, name }
    }
}

pub struct SetBtn {
    pub label: String,
    pub hit: Hit,
    pub primary: bool,
    pub danger: bool,
}

impl SetBtn {
    pub fn new(label: impl Into<String>, hit: Hit) -> SetBtn {
        SetBtn { label: label.into(), hit, primary: false, danger: false }
    }
    fn btn(&self) -> Btn<'_> {
        let b = Btn::new(&self.label);
        match (self.danger, self.primary) {
            (true, _) => b.tone(Tone::Danger),
            (_, true) => b.primary(),
            _ => b,
        }
    }
}

impl Ctl {
    fn one(labels: &[&str], cur: usize, name: &'static str) -> Ctl {
        Ctl::Choices(vec![Choices::new(labels, cur, name)])
    }

    /// The width it wants.
    fn width(&self, c: &mut Canvas) -> f32 {
        match self {
            Ctl::None => 0.0,
            Ctl::Toggle(..) => TOGGLE_W,
            Ctl::Choices(lines) => {
                let wide = |c: &mut Canvas, l: &Choices| c.choices_w(&l.labels.iter().map(String::as_str).collect::<Vec<_>>());
                lines.iter().map(|l| wide(c, l)).fold(0.0, f32::max)
            }
            Ctl::Slider(..) => 280.0,
            Ctl::Buttons(l) => l.iter().map(|b| c.btn_w(&b.btn()) + 8.0).sum::<f32>() - 8.0,
            Ctl::Drop(_, label, _) => c.drop_w(label),
            Ctl::Dots(_, l, _) => l.len() as f32 * DOT,
            Ctl::Text(t) => c.text_width(t, Font::Small).ceil() + 2.0,
        }
    }
}

impl App {
    /// The menu of the languages, under the button of the settings.
    pub fn lang_menu(&mut self, p: plume_ui::Pt, cx: &mut Cx) {
        let cur = plume_ui::lang::Lang::parse(&self.set.lang).map_or("system", |l| l.code());
        let items = lang_choices()
            .into_iter()
            .map(|(code, name)| (if code == cur { format!("{name}  ✓") } else { name.to_string() }, super::MenuAct::Lang(code)))
            .collect();
        let at = self.hits.rect_of(|h| *h == Hit::Action("lang"));
        let (x, y) = at.map_or((p.x - 120.0, p.y + 14.0), |r| (r.x, r.bottom() + 4.0));
        self.menu = Some(super::Menu { x, y, items });
        cx.repaint();
    }

    /// The title of a group, remembered for the buttons at the top of the page. Returns where the group begins.
    pub(super) fn group(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, title: &'static str) -> f32 {
        self.groups.push((title, y + self.scroll));
        c.group_title(x, y, w, title)
    }

    /// The page goes to its group `i`.
    pub fn go_group(&mut self, i: usize) {
        if let Some((_, top)) = self.groups.get(i) {
            let max = (self.content_h - self.view_h).max(0.0);
            self.scroll_to = (top - super::TOP_H - 12.0).clamp(0.0, max);
            if self.reduced() || self.win.ring().is_some() {
                self.scroll = self.scroll_to;
            }
        }
    }

    /// A card of settings, each as high as its words need in this language. Returns the y under it.
    pub(super) fn set_card(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, rows: Vec<SetRow>) -> f32 {
        const PAD: f32 = 18.0;
        let inner = w - 2.0 * PAD;
        // (each row: its height, its control under its words, how wide the words are, how high the line under the label is)
        let laid: Vec<(f32, bool, f32, f32)> = rows
            .iter()
            .map(|r| {
                let cw = r.ctl.width(c);
                let lines = if let Ctl::Choices(l) = &r.ctl { l.len() } else { 1 };
                let beside = inner - cw - if cw > 0.0 { 20.0 } else { 0.0 };
                let under = lines > 1 || beside < 170.0 || c.text_width(&r.label, Font::Body) > beside;
                let ww = if under { inner } else { beside };
                let sh = if r.sub.is_empty() { 0.0 } else { c.text_height(&r.sub, ww, Font::Small).ceil() };
                let words = 20.0 + if sh > 0.0 { sh + 2.0 } else { 0.0 };
                let h = if under { 14.0 + words + 10.0 + lines as f32 * (BTN_H + 8.0) + 6.0 } else { (words + 24.0).max(52.0) };
                (h, under, ww, sh)
            })
            .collect();
        let card = rect(x, y, w, laid.iter().map(|l| l.0).sum());
        if card.bottom() > 0.0 && card.y < self.view_h {
            self.panel_card(c, card);
        }
        let p = self.pal.clone();
        let mut y = y;
        for (i, (row, (h, under, ww, sh))) in rows.into_iter().zip(laid).enumerate() {
            if i > 0 {
                c.hline(x + PAD, y, inner, p.line);
            }
            let r = rect(x + PAD, y, inner, h);
            let words = 20.0 + if sh > 0.0 { sh + 2.0 } else { 0.0 };
            let ty = if under { y + 14.0 } else { y + (h - words) / 2.0 };
            let lb = rect(r.x, ty, ww, 20.0);
            c.text(&row.label, lb, Font::Body, p.t1, Align::Left);
            let sb = rect(r.x, ty + 21.0, ww, sh);
            if sh > 0.0 {
                c.text_block(&row.sub, sb, Font::Small, p.t3);
            }
            if cfg!(feature = "test-hook") {
                let m = c.text_width(&row.label, Font::Body);
                self.lay("row_label", &row.label, lb, m);
                self.lay("setting_row", "", r, h);
                if sh > 0.0 {
                    self.lay("setting_block", &row.sub, sb, sh);
                }
            }
            let at = if under { rect(r.x, ty + words + 10.0, inner, BTN_H) } else { r };
            self.set_ctl(c, r, at, under, row);
            y += h;
        }
        y
    }

    /// The control of a row: at the right of `at` (at its left when it is under the words). `row`: the whole row.
    fn set_ctl(&mut self, c: &mut Canvas, row: Rect, at: Rect, under: bool, set: SetRow) {
        let p = self.pal.clone();
        let w = set.ctl.width(c).min(at.w);
        let q = rect(if under { at.x } else { at.right() - w }, at.y + (at.h - BTN_H) / 2.0, w, BTN_H);
        match set.ctl {
            Ctl::None => {}
            Ctl::Toggle(hit, on) => {
                let st = self.st(&hit).on(on);
                c.toggle(q, &set.label, st, &hit);
                // (the whole row answers)
                self.hits.add(row, hit);
            }
            Ctl::Choices(lines) => {
                for (k, l) in lines.into_iter().enumerate() {
                    let labels: Vec<&str> = l.labels.iter().map(String::as_str).collect();
                    let lw = c.choices_w(&labels).min(at.w);
                    let r = rect(if under { at.x } else { at.right() - lw }, q.y + k as f32 * (BTN_H + 8.0), lw, BTN_H);
                    self.lay("choices", l.name, r, lw);
                    let ids: Vec<Hit> = (0..labels.len()).map(|i| Hit::Choice(l.name, i)).collect();
                    let hot = ids.iter().position(|h| self.hovered(h));
                    for (b, id) in c.choices(r, &labels, l.cur, hot, &ids).into_iter().zip(ids) {
                        self.hits.add(b, id);
                    }
                }
            }
            Ctl::Slider(name, v, value) => {
                let hit = Hit::Slider(name);
                c.text(&value, rect(q.x, q.y, 56.0, q.h), Font::Small, p.t2, Align::Right);
                let r = rect(q.x + 64.0, q.y, q.w - 64.0, q.h);
                let mut st = self.st(&hit);
                st.down |= matches!(self.drag, Some(super::Drag::Slider(n)) if n == name);
                c.slider(r, &set.label, &value, v, st, &hit);
                // (from the middle of its knob at one end to its middle at the other)
                self.hits.add(r.inset_xy(8.0, 0.0), hit);
            }
            Ctl::Buttons(list) => {
                let mut x = q.right();
                for b in list.into_iter().rev() {
                    let bw = c.btn_w(&b.btn()).min(at.w);
                    x -= bw;
                    self.button(c, rect(x, q.y, bw, BTN_H), &b.btn(), b.hit.clone());
                    x -= 8.0;
                }
            }
            Ctl::Drop(hit, label, open) => {
                c.drop(q, &set.label, &label, self.st(&hit).on(open), &hit);
                self.hits.add(q, hit);
            }
            Ctl::Dots(name, colors, cur) => {
                let mut x = q.x + 4.0;
                for (i, col) in colors.iter().enumerate() {
                    let s = rect(x, q.y + 4.0, 24.0, 24.0);
                    let hit = Hit::Choice(name, i);
                    let on = cur == *col;
                    match *col {
                        "cover" => {
                            c.fill_round(s, 12.0, super::accent_named("rose", true));
                            c.fill_round(rect(s.x + 12.0, s.y, 12.0, 24.0), 6.0, Color::hex(0x8b5cf6));
                            c.fill_round(rect(s.x + 6.0, s.y + 6.0, 12.0, 12.0), 6.0, Color::hex(0x14b8a6));
                        }
                        "white" => {
                            c.fill_round(s, 12.0, Color::hex(0xffffff));
                            c.stroke_round(s, 12.0, p.t1.fade(0.25), 1.0);
                        }
                        n => c.fill_round(s, 12.0, super::accent_named(n, name != "accent" || p.dark)),
                    }
                    let k = if on {
                        1.0
                    } else if self.hovered(&hit) {
                        0.4
                    } else {
                        0.0
                    };
                    let k = c.ease(&hit, 0, k, 0.13);
                    c.stroke_round(s.inset(-3.5), 15.5, p.t1.fade(k), 2.0);
                    c.note_tip(s, Role::Button, color_name(col), self.st(&hit).on(on), &hit);
                    self.hits.add(s.inset(-4.0), hit);
                    x += DOT;
                }
            }
            Ctl::Text(t) => c.text(&t, q, Font::Small, p.t2, Align::Right),
        }
    }

    pub fn paint_settings(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, _page: Rect) -> f32 {
        let p = self.pal.clone();
        let w = w.min(860.0);
        let mut y = y;
        self.big_title(c, rect(x, y, w, 44.0), tr("Settings"));
        y += 58.0;
        // the groups: a long page, each one a press away (their places are found again by this image)
        self.groups.clear();
        let mut bx = x;
        for (i, name) in GROUPS.into_iter().enumerate() {
            let b = Btn::new(tr(name));
            let bw = c.btn_w(&b) - 6.0;
            if bx + bw > x + w {
                bx = x;
                y += BTN_SMALL_H + 6.0;
            }
            self.button(c, rect(bx, y, bw, BTN_SMALL_H), &b, Hit::Group(i));
            bx += bw + 6.0;
        }
        y += BTN_SMALL_H + 26.0;
        const GAP: f32 = 24.0;
        let still = self.reduced();

        // appearance
        y = self.group(c, x, y, w, tr(GROUPS[0]));
        let theme = ["system", "dark", "light"].iter().position(|t| *t == self.set.theme).unwrap_or(0);
        let lang = matches!(&self.menu, Some(m) if m.items.iter().any(|i| matches!(i.1, super::MenuAct::Lang(_))));
        let mut rows = vec![
            SetRow::new(tr("Language"), "", Ctl::Drop(Hit::Action("lang"), lang_name(&self.set.lang).into(), lang)),
            SetRow::new(tr("Theme"), "", Ctl::one(&[tr("System"), tr("Dark"), tr("Light")], theme, "theme")),
            SetRow::new(tr("Accent color"), "", Ctl::Dots("accent", &ACCENTS, self.set.accent.clone())),
            SetRow::new(
                tr("Liquid glass (uses more performance)"),
                if still {
                    tr("The glass stays still while animations are reduced.")
                } else {
                    tr("Glass that bends and frosts the background, with springy movements.")
                },
                Ctl::Toggle(Hit::Toggle("glass"), self.set.glass),
            ),
        ];
        if self.set.glass {
            let cur = self.set.glass_strength.min(1) as usize;
            rows.push(SetRow::new(tr("Glass intensity"), "", Ctl::one(&[tr("Subtle"), tr("Strong")], cur, "glass_strength")));
        }
        let (label, line) = Self::wave_words();
        rows.push(SetRow::new(label, line, Ctl::Toggle(Hit::Toggle("seek_wave"), self.set.seek_wave)));
        rows.push(SetRow::new(tr("Reduce motion"), "", Ctl::Toggle(Hit::Toggle("reduce_motion"), self.set.reduce_motion)));
        y = self.set_card(c, x, y, w, rows) + GAP;

        // "Now playing"
        y = self.group(c, x, y, w, tr(GROUPS[1]));
        let bgs = backgrounds();
        let cur = bgs.iter().position(|b| b.0 == self.set.background).unwrap_or(0);
        let names = bgs.map(|b| b.1);
        let quality = CLIP_QUALITY.iter().position(|q| *q == self.set.clip_quality).unwrap_or(3);
        let gif = self.set.gif.as_ref().and_then(|g| g.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let shake = self.set.stage_shake.min(3) as usize;
        let mut rows = vec![
            SetRow::new(tr("Background"), "", Ctl::one(&names[..4], cur, "background")),
            SetRow::new(
                tr("Follows the music"),
                if still { tr("Still while animations are reduced.") } else { tr("Draws the sound that plays, in the colors of the cover.") },
                Ctl::Choices(vec![
                    Choices::new(&names[5..10], cur.wrapping_sub(5), "background_viz"),
                    Choices::new(&names[10..], cur.wrapping_sub(10), "background_soft"),
                ]),
            ),
        ];
        for (name, label, v) in [("viz_sensitivity", tr("Sensitivity"), self.set.viz_sensitivity), ("viz_smoothing", tr("Softness"), self.set.viz_smoothing)] {
            rows.push(SetRow::new(label, "", Ctl::Slider(name, v, format!("{:.0} %", v * 100.0))));
        }
        rows.extend([
            SetRow::new(
                tr("Music video"),
                tr("The official clip of the song, muted and in time with it. Without one: the cover."),
                Ctl::Toggle(Hit::Toggle("video"), self.set.background == "video"),
            ),
            SetRow::new(
                tr("Music video quality (can use more performance)"),
                "",
                Ctl::one(&[tr("Auto"), "360p", "480p", "720p", "1080p"], quality, "clip_quality"),
            ),
            SetRow::new(tr("Animated GIF"), gif, Ctl::Buttons(vec![SetBtn::new(tr("Choose a GIF…"), Hit::Action("gif"))])),
            SetRow::new(tr("Also behind the whole window"), "", Ctl::Toggle(Hit::Toggle("gif_everywhere"), self.set.gif_everywhere)),
            SetRow::new(
                tr("Animated album covers"),
                tr("When Apple Music has a motion cover for the album (needs FFmpeg)."),
                Ctl::Toggle(Hit::Toggle("animated_covers"), self.set.animated_covers),
            ),
            // the stage: how hard a heavy bass shakes its letters
            SetRow::new(
                tr("Letters shake on the bass"),
                if still { tr("Off while animations are reduced.") } else { tr("On the stage, when the bass is heavy.") },
                Ctl::one(&[tr("Off"), tr("Soft"), tr("Normal"), tr("Strong")], shake, "stage_shake"),
            ),
            SetRow::new(tr("Lyrics size"), "", Ctl::one(&[tr("Small"), tr("Medium"), tr("Large")], self.set.lyrics_size as usize, "lyrics_size")),
        ]);
        y = self.set_card(c, x, y, w, rows) + GAP;

        // the lyrics over games
        y = self.group(c, x, y, w, tr(GROUPS[2]));
        let labels = super::overlay::theme_labels();
        let cur = super::overlay::THEMES.iter().position(|t| t.0 == self.set.overlay_theme).unwrap_or(0);
        let dark = self.set.overlay_bg;
        let rows = vec![
            SetRow::new(
                tr("Show the lyrics over games"),
                super::overlay::keys_line(self.overlay.as_ref().and_then(|o| o.keys)),
                Ctl::Toggle(Hit::Toggle("overlay_on"), self.overlay.as_ref().is_some_and(|o| o.on)),
            ),
            SetRow::new(
                tr("Theme"),
                "",
                Ctl::Choices(vec![Choices::new(&labels[..3], cur, "overlay_theme"), Choices::new(&labels[3..], cur.wrapping_sub(3), "overlay_theme2")]),
            ),
            SetRow::new(tr("Color of the line sung"), "", Ctl::Dots("overlay_color", &super::overlay::COLORS, self.set.overlay_color.clone())),
            SetRow::new(tr("Size of the words"), "", Ctl::one(&[tr("Small"), tr("Medium"), tr("Large")], self.set.overlay_size as usize, "overlay_size")),
            SetRow::new(
                tr("Dark behind the words"),
                tr("0 %: only the words over the game."),
                Ctl::Slider("overlay_bg", dark, format!("{:.0} %", dark * 100.0)),
            ),
            SetRow::new(
                tr("Plume Music goes down to the taskbar"),
                tr("When the lyrics are shown over games."),
                Ctl::Toggle(Hit::Toggle("overlay_minimize"), self.set.overlay_minimize),
            ),
            SetRow::new(
                tr("Place"),
                tr("Move it and change its size on the screen."),
                Ctl::Buttons(vec![SetBtn::new(tr("Move and resize"), Hit::Action("overlay_edit"))]),
            ),
        ];
        y = self.set_card(c, x, y, w, rows) + GAP;

        // playback
        y = self.group(c, x, y, w, tr(GROUPS[3]));
        let fade = self.set.crossfade;
        let mut rows = vec![SetRow::new(
            tr("Crossfade"),
            "",
            Ctl::Slider("crossfade", fade / 12.0, if fade < 0.5 { tr("Off").to_string() } else { format!("{fade:.0} s") }),
        )];
        for (name, label, sub, on) in [
            ("gapless", tr("Gapless playback"), tr("Off: 2 seconds of silence between songs (not with a crossfade)."), self.set.gapless),
            (
                "normalize",
                tr("Normalize volume"),
                tr("Every song plays at the same level, whether it comes from YouTube, SoundCloud or your files."),
                self.set.normalize,
            ),
            ("autoplay", tr("Autoplay"), tr("When the queue ends, keep playing similar songs."), self.set.autoplay),
            ("explicit", tr("Allow explicit songs"), "", self.set.explicit),
            ("notify", tr("Notifications"), tr("Show the song in Windows' media overlay and use the media keys."), self.set.notify),
        ] {
            rows.push(SetRow::new(label, sub, Ctl::Toggle(Hit::Toggle(name), on)));
        }
        rows.push(self.foryou_setting());
        rows.extend(self.history_settings());
        // explicit or clean
        let cur = ["", "explicit", "clean"].iter().position(|v| *v == self.set.version).unwrap_or(0);
        rows.push(SetRow::new(
            tr("Version to prefer"),
            tr("Searches and imports pick this version when both exist."),
            Ctl::one(&[tr("No preference"), tr("Explicit"), tr("Clean")], cur, "version"),
        ));
        let status = match &self.versions {
            Some(v) => filled("Checking {a} of {b}…", &[&v.done.to_string(), &v.total.to_string()]),
            None => tr("Playlists and liked songs switch to that version; likes and plays follow.").to_string(),
        };
        let mut btns = vec![SetBtn::new(if self.versions.is_some() { tr("Stop") } else { tr("Replace") }, Hit::Action("versions"))];
        if !self.lib.swaps.is_empty() {
            btns.insert(0, SetBtn::new(fill(tr("Undo ({n})"), &[&self.lib.swaps.len().to_string()]), Hit::Action("versions_undo")));
        }
        rows.push(SetRow::new(tr("Replace in my playlists"), status, Ctl::Buttons(btns)));
        y = self.set_card(c, x, y, w, rows) + GAP;

        // equalizer
        y = self.group(c, x, y, w, tr(GROUPS[4]));
        y = self.paint_eq(c, x, y, w) + GAP;

        // downloads and storage
        y = self.group(c, x, y, w, tr(GROUPS[5]));
        let mut rows = vec![
            SetRow::new(
                tr("Format"),
                tr("Only download music you have the right to keep."),
                Ctl::one(&[tr("M4A (original, no loss)"), tr("MP3 320 kbps (FFmpeg)")], (self.set.format == "mp3") as usize, "format"),
            ),
            SetRow::new(
                tr("Download folder"),
                self.set.download_dir.display().to_string(),
                Ctl::Buttons(vec![SetBtn::new(tr("Change…"), Hit::Action("download_dir"))]),
            ),
            SetRow::new(
                tr("Music folders"),
                tr("Songs added, renamed or deleted there show here by themselves."),
                Ctl::Buttons(vec![
                    SetBtn::new(if self.scanning { tr("Scanning your music…") } else { tr("Rescan") }, Hit::Action("rescan")),
                    SetBtn::new(tr("Add a folder…"), Hit::Action("add_folder")),
                ]),
            ),
        ];
        for (i, f) in self.lib.folders.iter().enumerate() {
            rows.push(SetRow::new(f.display().to_string(), "", Ctl::Buttons(vec![SetBtn::new(tr("Remove"), Hit::FolderRemove(i))])));
        }
        y = self.set_card(c, x, y, w, rows) + GAP;

        // the cache of streamed songs
        y = self.group(c, x, y, w, tr(GROUPS[6]));
        let used = match cache::report() {
            Some(r) => filled("{size} for {n} songs. Your downloads are never deleted.", &[&cache::size_text(r.bytes), &r.songs.to_string()]),
            None => tr("Measuring…").to_string(),
        };
        // a size set before these choices: the closest one is shown
        let mb = self.set.cache_mb;
        let size = if mb == 0 { 5 } else { (0..5).min_by_key(|i| CACHE_SIZES[*i].abs_diff(mb)).unwrap_or(2) };
        let sizes = if crate::i18n::french() { ["500 Mo", "1 Go", "2 Go", "5 Go", "10 Go"] } else { ["500 MB", "1 GB", "2 GB", "5 GB", "10 GB"] };
        let drop = DROP_AFTER.iter().position(|d| *d == self.set.cache_drop_after).unwrap_or(0);
        let (three, ten) = (fill(tr("After {n} songs"), &["3"]), fill(tr("After {n} songs"), &["10"]));
        let keep = KEEP_PLAYS.iter().position(|d| *d == self.set.cache_keep_plays).unwrap_or(1);
        let plays = KEEP_PLAYS.map(|n| fill(tr("{n} plays"), &[&n.to_string()]));
        let freed = match cache::report() {
            Some(r) if self.cache_cleared => fill(tr("{size} freed"), &[&cache::size_text(r.freed)]),
            _ => tr("Deletes the streamed songs not in use. Downloads stay.").to_string(),
        };
        let rows = vec![
            SetRow::new(tr("Room for streamed songs"), used, Ctl::one(&[sizes[0], sizes[1], sizes[2], sizes[3], sizes[4], tr("Unlimited")], size, "cache_mb")),
            SetRow::new(
                tr("Songs heard once"),
                tr("Deleted a few songs later. Current, next and previous stay."),
                Ctl::one(&[tr("Keep"), tr("Right away"), three.as_str(), ten.as_str()], drop, "cache_drop"),
            ),
            SetRow::new(
                tr("Often played from"),
                tr("From this many plays (or liked), a song stays while there is room."),
                Ctl::one(&plays.each_ref().map(String::as_str), keep, "cache_keep"),
            ),
            SetRow::new(tr("Clear the cache"), freed, Ctl::Buttons(vec![SetBtn::new(tr("Clear"), Hit::Action("clear_cache"))])),
        ];
        y = self.set_card(c, x, y, w, rows) + GAP;

        // tools
        y = self.group(c, x, y, w, tr(GROUPS[7]));
        let mut rows = Vec::new();
        for (name, have, act) in [("yt-dlp", yt::have_ytdlp(), "install_ytdlp"), ("FFmpeg", yt::have_ffmpeg(), "install_ffmpeg")] {
            let install = if self.tools_busy {
                tr("Installing…")
            } else if name == "FFmpeg" {
                tr("Install FFmpeg")
            } else {
                tr("Install yt-dlp")
            };
            rows.push(if have {
                SetRow::new(name, "", Ctl::Text(tr("Installed").into()))
            } else {
                SetRow::new(name, tr("Not installed"), Ctl::Buttons(vec![SetBtn { primary: true, ..SetBtn::new(install, Hit::Action(act)) }]))
            });
        }
        y = self.set_card(c, x, y, w, rows) + GAP;

        // the Jam and Discord
        y = self.group(c, x, y, w, tr(GROUPS[8]));
        let mut rows = vec![SetRow::new(tr("Your name in a Jam"), self.jam_name(), Ctl::Buttons(vec![SetBtn::new(tr("Change"), Hit::Jam("name"))]))];
        if crate::jam::discord::Presence::available() {
            rows.push(SetRow::new(
                tr("Show the song on Discord"),
                tr("On your Discord profile: the song, its artist and its cover, and a button to join while you are in a Jam."),
                Ctl::Toggle(Hit::Toggle("discord"), self.set.discord),
            ));
        }
        y = self.set_card(c, x, y, w, rows) + GAP;

        // the phone (ui/phone.rs)
        y = self.paint_phone(c, x, y, w) + GAP;

        // the accounts of other services (their page: ui/accounts.rs)
        y = self.group(c, x, y, w, tr(GROUPS[10]));
        let rows = self.accounts_rows();
        y = self.set_card(c, x, y, w, rows) + GAP;

        // translating lyrics: what goes where, said next to the key
        y = self.group(c, x, y, w, tr(GROUPS[11]));
        let keyed = !self.set.deepl_key.trim().is_empty();
        let sub = if keyed {
            let k = self.set.deepl_key.trim();
            let tail: String = k.chars().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect();
            format!("…{tail}  ·  {}", tr("The song's words go to DeepL instead."))
        } else {
            tr("Optional. DeepL API Free: 500,000 characters a month. Copy your key, then Paste.").to_string()
        };
        let mut btns = vec![SetBtn::new(tr("Paste"), Hit::Action("deepl_paste"))];
        if keyed {
            btns.insert(0, SetBtn::new(tr("Remove"), Hit::Action("deepl_remove")));
        }
        let rows = vec![
            SetRow::new(
                tr("Free translation (MyMemory)"),
                tr("Only when you click Translate. The song's words are sent, and MyMemory keeps them."),
                Ctl::Text(if keyed { tr("Not in use") } else { tr("A few songs a day") }.into()),
            ),
            SetRow::new(tr("Your DeepL key"), sub, Ctl::Buttons(btns)),
        ];
        y = self.set_card(c, x, y, w, rows) + GAP;

        // shortcuts
        y = self.group(c, x, y, w, tr(GROUPS[12]));
        let keys: [(&str, &str); 20] = [
            ("Space", tr("Play")),
            ("Ctrl + →  /  Ctrl + ←", tr("Next / Previous")),
            ("Shift + →  /  Shift + ←", "+10 s / -10 s"),
            ("Ctrl + ↑  /  Ctrl + ↓", tr("Volume")),
            ("Ctrl + F", tr("Search")),
            ("Ctrl + Shift + F", tr("Find in this list")),
            ("Ctrl + L", tr("Lyrics")),
            ("Ctrl + M", tr("Mini player")),
            ("Alt + Enter", tr("Song details")),
            ("Ctrl + S  /  Ctrl + R", tr("Shuffle / Repeat")),
            ("Ctrl + I", tr("Import a playlist")),
            ("Ctrl + N", tr("New playlist")),
            ("Alt + ↑  /  Alt + ↓", tr("Move the selected songs in their playlist")),
            ("Ctrl + Z", tr("Undo a move, or put back songs taken out")),
            ("Ctrl + A", tr("Select all the songs")),
            ("Enter", tr("Play the selected song")),
            ("Tab", tr("The queue: pick a song (then Alt + ↑ / ↓ to move it, Delete to remove it)")),
            ("Shift + F10", tr("The menu of the selected song (Go to artist…)")),
            ("F11", tr("Full screen")),
            ("K", tr("Stage: the music video and the words alone")),
        ];
        let card = rect(x, y, w, keys.len() as f32 * 28.0 + 20.0);
        self.panel_card(c, card);
        y += 10.0;
        for (k, what) in keys {
            c.text(k, rect(x + 18.0, y, 200.0, 28.0), Font::SmallBold, p.t1, Align::Left);
            c.text(what, rect(x + 226.0, y, w - 244.0, 28.0), Font::Small, p.t2, Align::Left);
            y += 28.0;
        }
        y = card.bottom() + 20.0;
        c.text(&format!("Plume Music {}", plume_update::VERSION), rect(x, y, w, 24.0), Font::Small, p.t3, Align::Left);
        y + 40.0 + self.scroll
    }

    pub fn set_slider(&mut self, name: &'static str, v: f32) {
        match name {
            "crossfade" => {
                self.set.crossfade = (v * 12.0).round();
                self.engine.send(Cmd::Crossfade(self.set.crossfade));
            }
            "viz_sensitivity" | "viz_smoothing" => {
                let v = (v * 20.0).round() / 20.0;
                if name == "viz_sensitivity" {
                    self.set.viz_sensitivity = v;
                } else {
                    self.set.viz_smoothing = v;
                }
                self.viz.tune(self.set.viz_sensitivity, self.set.viz_smoothing);
            }
            "overlay_bg" => self.set.overlay_bg = (v * 20.0).round() / 20.0,
            _ => {}
        }
    }

    pub fn settings_act(&mut self, hit: Hit, cx: &mut Cx) {
        if self.phone_act(&hit, cx) {
            return;
        }
        match hit {
            Hit::Toggle(name) => {
                let s = &mut self.set;
                match name {
                    "gif_everywhere" => s.gif_everywhere = !s.gif_everywhere,
                    "animated_covers" => s.animated_covers = !s.animated_covers,
                    "reduce_motion" => s.reduce_motion = !s.reduce_motion,
                    "glass" => s.choose_glass(!s.glass),
                    "seek_wave" => s.seek_wave = !s.seek_wave,
                    "gapless" => s.gapless = !s.gapless,
                    "normalize" => s.normalize = !s.normalize,
                    "autoplay" => s.autoplay = !s.autoplay,
                    "explicit" => {
                        s.explicit = !s.explicit;
                        // (the songs of a mix's page)
                        self.rows_for = None;
                    }
                    "notify" => {
                        s.notify = !s.notify;
                        if !s.notify {
                            // out of Windows' media overlay now, not at the next launch
                            self.smtc = None;
                        } else if self.smtc.is_none() {
                            self.smtc = crate::smtc::Smtc::new(&self.win);
                            self.update_smtc();
                        }
                    }
                    "eq_on" => s.eq_on = !s.eq_on,
                    "eq_auto" => s.eq_auto = !s.eq_auto,
                    "video" => s.background = if s.background == "video" { "cover" } else { "video" }.into(),
                    "overlay_minimize" => s.overlay_minimize = !s.overlay_minimize,
                    "overlay_on" => {
                        let on = !self.overlay.as_ref().is_some_and(|o| o.on);
                        // from the settings: Plume Music stays (the person is choosing)
                        let keep = std::mem::replace(&mut self.set.overlay_minimize, false);
                        self.set_overlay(on, cx);
                        self.set.overlay_minimize = keep;
                    }
                    "discord" => s.discord = !s.discord,
                    _ => {}
                }
                if name == "animated_covers" && self.set.animated_covers && !yt::have_ffmpeg() {
                    self.install_tools(true, cx);
                }
                if name == "discord" {
                    self.update_presence();
                }
                if name == "normalize" {
                    self.level_changed();
                }
                if name == "gapless" {
                    self.send_gap();
                }
                self.settings_changed(cx);
            }
            Hit::Choice(name, i) => {
                match name {
                    "theme" => self.set.theme = ["system", "dark", "light"][i.min(2)].into(),
                    "accent" => self.set.accent = ACCENTS[i.min(6)].into(),
                    "background_viz" => self.set.background = backgrounds()[(i + 5).min(9)].0.into(),
                    "background_soft" => self.set.background = backgrounds()[(i + 10).min(13)].0.into(),
                    "clip_quality" => self.set.clip_quality = CLIP_QUALITY[i.min(4)].into(),
                    "glass_strength" => self.set.glass_strength = i.min(1) as u8,
                    "cache_mb" => {
                        self.set.cache_mb = CACHE_SIZES[i.min(5)];
                        self.cache_refresh(Some(cache::Job::Trim));
                    }
                    "cache_drop" => self.set.cache_drop_after = DROP_AFTER[i.min(3)],
                    "cache_keep" => self.set.cache_keep_plays = KEEP_PLAYS[i.min(3)],
                    "version" => {
                        let v = ["", "explicit", "clean"][i.min(2)];
                        if self.set.version != v {
                            self.versions_stop();
                        }
                        self.set.version = v.into();
                    }
                    "overlay_theme" | "overlay_theme2" => {
                        let i = if name == "overlay_theme2" { i + 3 } else { i };
                        self.set.overlay_theme = super::overlay::THEMES[i.min(super::overlay::THEMES.len() - 1)].0.into();
                        self.overlay_theme_changed();
                    }
                    "overlay_color" => self.set.overlay_color = super::overlay::COLORS[i.min(6)].into(),
                    "overlay_size" => self.set.overlay_size = i.min(2) as u8,
                    "background" => {
                        self.set.background = backgrounds()[i.min(3)].0.into();
                        if self.set.background == "gif" && self.set.gif.is_none() {
                            self.pick_gif();
                        }
                    }
                    "lyrics_size" => self.set.lyrics_size = i.min(2) as u8,
                    "format" => {
                        self.set.format = if i == 1 { "mp3" } else { "m4a" }.into();
                        if i == 1 && !yt::have_ffmpeg() {
                            self.install_tools(true, cx);
                        }
                    }
                    "stage_shake" => self.set.stage_shake = i.min(3) as u8,
                    _ => {}
                }
                self.settings_changed(cx);
            }
            Hit::Preset(i) => {
                if let Some((name, bands)) = PRESETS.get(i) {
                    self.set.preset = name.to_string();
                    self.set.preamp = 0.0;
                    self.set.eq = *bands;
                    self.set.eq_on = true;
                    self.settings_changed(cx);
                }
            }
            Hit::FolderRemove(i) => {
                if i < self.lib.folders.len() {
                    self.folder_dropped(i);
                    self.rescan();
                }
            }
            Hit::Action(a) => match a {
                // (the same as the sidebar's entries, under ids of their own: two controls with one id would be one for Tab)
                "start_search" => self.go(super::View::Search, cx),
                "accounts" | "start_import" => self.go(super::View::Accounts, cx),
                "import" => {
                    self.open_import(None, cx);
                    self.edit_shown = None;
                }
                "overlay_edit" => self.overlay_edit(true, cx),
                "gif" => {
                    self.pick_gif();
                    self.settings_changed(cx);
                }
                "download_dir" => {
                    if let Some(d) = plume_ui::dialogs::pick_folder(self.win.hwnd, tr("Download folder")) {
                        self.set.download_dir = d;
                        self.settings_changed(cx);
                    }
                }
                "add_folder" => {
                    if let Some(d) = plume_ui::dialogs::pick_folder(self.win.hwnd, tr("Music folders"))
                        && !self.lib.folders.contains(&d)
                    {
                        self.lib.folders.push(d);
                        self.lib.dirty = true;
                        self.rescan();
                    }
                }
                "rescan" => self.rescan(),
                "clear_cache" => self.cache_clear(cx),
                "eq_reset" => {
                    self.set.eq = [0.0; 10];
                    self.set.preamp = 0.0;
                    self.set.preset = "Flat".into();
                    self.settings_changed(cx);
                }
                "versions" => {
                    if self.versions.is_some() {
                        self.versions_stop();
                    } else {
                        self.versions_start(cx);
                    }
                }
                "versions_undo" => self.versions_undo(cx),
                "install_ytdlp" => self.install_tools(false, cx),
                "install_ffmpeg" => self.install_tools(true, cx),
                "paste_songs" => self.import_clipboard(cx),
                "pick_list" => self.pick_list(cx),
                "deepl_paste" => {
                    // pasted, not typed: the key is long and never shown whole
                    let k = super::clipboard_text(self.win.hwnd).unwrap_or_default().trim().to_string();
                    if crate::translate::looks_like_key(&k) {
                        self.set.deepl_key = k;
                        self.translated = None;
                        self.lyr_gen += 1;
                        self.settings_changed(cx);
                        self.say(tr("DeepL key saved"), cx);
                    } else {
                        self.say(tr("Copy your DeepL key first, then click Paste."), cx);
                    }
                }
                "deepl_remove" => {
                    self.set.deepl_key.clear();
                    self.translated = None;
                    self.lyr_gen += 1;
                    self.settings_changed(cx);
                }
                _ => {}
            },
            _ => {}
        }
        let _ = fill;
        cx.repaint();
    }

    pub fn pick_gif(&mut self) {
        let files = plume_ui::dialogs::pick_files(self.win.hwnd, tr("Choose a GIF…"));
        if let Some(f) = files.into_iter().find(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"))) {
            self.set.gif = Some(f);
            self.gif = None;
            self.gif_failed = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_is_offered_by_its_code_and_name() {
        let all = plume_ui::lang::ALL;
        let ch = lang_choices();
        // "System", then each language of Plume once, in the list's order
        assert_eq!(ch.len(), all.len() + 1);
        assert_eq!(ch[0].0, "system");
        for ((code, name), (l, c, n)) in ch[1..].iter().zip(all.iter()) {
            assert_eq!((*code, *name), (*c, *n));
            // the code kept is one the interface understands
            assert_eq!(plume_ui::lang::Lang::parse(code), Some(*l));
        }
        let mut codes: Vec<&str> = ch.iter().map(|c| c.0).collect();
        codes.sort();
        codes.dedup();
        assert_eq!(codes.len(), ch.len());
        // the button says the language chosen, by its own name
        assert_eq!(lang_name("de"), "Deutsch");
        assert_eq!(lang_name("ja"), "日本語");
        assert_eq!(lang_name("zh"), "简体中文");
        assert_eq!(lang_name("pt-BR"), "Português");
        for s in ["system", "", "auto", "xx"] {
            assert_eq!(lang_name(s), tr("System"), "{s}");
        }
    }
}
