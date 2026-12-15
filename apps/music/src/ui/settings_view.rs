//! The settings page.

use super::{App, Hit, draw};
use crate::{
    audio::Cmd,
    cache,
    eq::PRESETS,
    i18n::{fill, tr},
    yt,
};
use plume_ui::{Align, Canvas, Color, Cx, Font, Rect, icons, rect};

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

impl App {
    /// The menu of the languages, under the button of the settings.
    pub fn lang_menu(&mut self, p: plume_ui::Pt, cx: &mut Cx) {
        let cur = plume_ui::lang::Lang::parse(&self.set.lang).map_or("system", |l| l.code());
        let items = lang_choices()
            .into_iter()
            .map(|(code, name)| (if code == cur { format!("{name}  ✓") } else { name.to_string() }, super::MenuAct::Lang(code)))
            .collect();
        self.menu = Some(super::Menu { x: p.x - 120.0, y: p.y + 14.0, items });
        cx.repaint();
    }

    pub(super) fn group(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, title: &str) -> f32 {
        let p = self.pal.clone();
        draw::text(c, title, rect(x, y, w, 30.0), 19.0, 700, p.t1, Align::Left);
        y + 40.0
    }

    /// A row: label (and a line under it) on the left; returns the row's rect for the control on the right.
    pub(super) fn row(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, label: &str, sub: &str) -> Rect {
        let h = if sub.is_empty() { 48.0 } else { 62.0 };
        self.row_in(c, rect(x, y, w, h), label, sub, (w * 0.55, w * 0.6), false)
    }

    /// A row in `r`: its label and its line in these widths, the label at the top when `on_top` (else alone, in the
    /// middle of the row).
    fn row_in(&mut self, c: &mut Canvas, r: Rect, label: &str, sub: &str, widths: (f32, f32), on_top: bool) -> Rect {
        let p = self.pal.clone();
        let (x, y, w, h) = (r.x, r.y, r.w, r.h);
        let lb = if sub.is_empty() && !on_top { rect(x, y, widths.0, h) } else { rect(x, y + 8.0, widths.0, 22.0) };
        c.text(label, lb, Font::Body, p.t1, Align::Left);
        if cfg!(feature = "test-hook") {
            let m = c.text_width(label, Font::Body);
            self.lay("row_label", label, lb, m);
        }
        if !sub.is_empty() {
            let sb = rect(x, y + 32.0, widths.1, 20.0);
            c.text(sub, sb, Font::Small, p.t3, Align::Left);
            if cfg!(feature = "test-hook") {
                let m = c.text_width(sub, Font::Small);
                self.lay("row_sub", sub, sb, m);
            }
        }
        c.hline(x, y + h, w, p.line);
        r
    }

    pub(super) fn toggle(&mut self, c: &mut Canvas, r: Rect, on: bool, name: &'static str) {
        let p = self.pal.clone();
        let sw = rect(r.right() - 48.0, r.y + (r.h - 26.0) / 2.0, 48.0, 26.0);
        c.fill_round(sw, 13.0, if on { p.accent } else { p.fill2 });
        let k = if on { sw.right() - 23.0 } else { sw.x + 3.0 };
        c.fill_round(rect(k, sw.y + 3.0, 20.0, 20.0), 10.0, Color::hex(0xffffff));
        self.hits.add(r, Hit::Toggle(name));
    }

    /// A row with choices at its right: beside its label and its line when they fit there (measured, in this
    /// language), else the label and the line on the whole width and the choices on a line of their own under them
    /// (before: long labels and lines ran under the choices). Returns the row.
    #[allow(clippy::too_many_arguments)]
    fn choice_row(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, label: &str, sub: &str, labels: &[&str], cur: usize, name: &'static str) -> Rect {
        // (the choices' round begins 4 px before them; 16 px between it and the words)
        let room = w - Self::choices_width(c, labels) - 4.0 - 16.0;
        let words = c.text_width(label, Font::Body).max(if sub.is_empty() { 0.0 } else { c.text_width(sub, Font::Small) });
        if words <= room {
            let h = if sub.is_empty() { 48.0 } else { 62.0 };
            let r = self.row_in(c, rect(x, y, w, h), label, sub, (room, room), false);
            self.choices(c, r, labels, cur, name);
            return r;
        }
        let top = if sub.is_empty() { 30.0 } else { 54.0 };
        let r = self.row_in(c, rect(x, y, w, top + 48.0), label, sub, (w, w), true);
        self.choices(c, rect(x, y + top, w, 44.0), labels, cur, name);
        r
    }

    /// How wide a row of choices is.
    fn choices_width(c: &mut Canvas, labels: &[&str]) -> f32 {
        labels.iter().map(|l| c.text_width(l, Font::Small) + 26.0).sum::<f32>() + 8.0
    }

    /// Segmented choice on the right of a row.
    fn choices(&mut self, c: &mut Canvas, r: Rect, labels: &[&str], cur: usize, name: &'static str) {
        let p = self.pal.clone();
        let widths: Vec<f32> = labels.iter().map(|l| c.text_width(l, Font::Small) + 26.0).collect();
        let total: f32 = widths.iter().sum::<f32>() + 8.0;
        let mut x = r.right() - total;
        let bg = rect(x - 4.0, r.y + (r.h - 34.0) / 2.0, total, 34.0);
        c.fill_round(bg, 17.0, p.fill);
        self.lay("choices", name, bg, total);
        for (i, (l, w)) in labels.iter().zip(widths).enumerate() {
            let b = rect(x, bg.y + 3.0, w, 28.0);
            let hit = Hit::Choice(name, i);
            if i == cur {
                c.fill_round(b, 14.0, if p.dark { p.solid2 } else { p.solid });
                c.stroke_round(b, 14.0, p.ring, 1.0);
            } else if self.hovered(&hit) {
                c.fill_round(b, 14.0, p.t1.fade(0.08));
            }
            c.text(l, b, if i == cur { Font::SmallBold } else { Font::Small }, if i == cur { p.t1 } else { p.t2 }, Align::Center);
            self.hits.add(b, hit);
            x += w;
        }
    }

    pub fn paint_settings(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, _page: Rect) -> f32 {
        let p = self.pal.clone();
        let w = w.min(860.0);
        let mut y = y;
        draw::text(c, tr("Settings"), rect(x, y, w, 50.0), 34.0, 800, p.t1, Align::Left);
        y += 72.0;

        // appearance
        y = self.group(c, x, y, w, tr("Appearance"));
        let cur = ["system", "dark", "light"].iter().position(|t| *t == self.set.theme).unwrap_or(0);
        let r = self.choice_row(c, x, y, w, tr("Theme"), "", &[tr("System"), tr("Dark"), tr("Light")], cur, "theme");
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Accent color"), "");
        let accents = ["cover", "rose", "teal", "blue", "green", "orange", "violet"];
        let mut sx = r.right() - accents.len() as f32 * 34.0;
        for (i, a) in accents.iter().enumerate() {
            let s = rect(sx, r.y + 11.0, 26.0, 26.0);
            let col = if *a == "cover" { p.accent } else { super::accent_named(a, p.dark) };
            if *a == "cover" {
                c.fill_round(s, 13.0, Color::hex(0xfb3e6e));
                c.fill_round(rect(s.x + 13.0, s.y, 13.0, 26.0), 6.0, Color::hex(0x8b5cf6));
                c.fill_round(rect(s.x + 6.0, s.y + 6.0, 14.0, 14.0), 7.0, Color::hex(0x14b8a6));
            } else {
                c.fill_round(s, 13.0, col);
            }
            if self.set.accent == *a {
                c.stroke_round(s.inset(-3.0), 16.0, p.t1, 2.0);
            }
            self.hits.add(s, Hit::Choice("accent", i));
            sx += 34.0;
        }
        c.text(tr("From the cover"), rect(r.x + w * 0.3, r.y, 200.0, r.h), Font::Small, p.t3, Align::Left);
        y += r.h + 1.0;
        let sub = if self.reduced() {
            tr("The glass stays still while animations are reduced.")
        } else {
            tr("Glass that bends and frosts the background, with springy movements.")
        };
        let r = self.row(c, x, y, w, tr("Liquid glass (uses more performance)"), sub);
        let on = self.set.glass;
        self.toggle(c, r, on, "glass");
        y += r.h + 1.0;
        if self.set.glass {
            let cur = self.set.glass_strength.min(1) as usize;
            let r = self.choice_row(c, x, y, w, tr("Glass intensity"), "", &[tr("Subtle"), tr("Strong")], cur, "glass_strength");
            y += r.h + 1.0;
        }
        let bgs = backgrounds();
        let cur = bgs.iter().position(|b| b.0 == self.set.background).unwrap_or(0);
        let labels: Vec<&str> = bgs.iter().map(|b| b.1).collect();
        let r = self.choice_row(c, x, y, w, tr("Now playing background"), "", &labels[..4], cur, "background");
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Music video"), tr("The official clip of the song, muted and in time with it. Without one: the cover."));
        let on = self.set.background == "video";
        self.toggle(c, r, on, "video");
        y += r.h + 1.0;
        let cur_q = CLIP_QUALITY.iter().position(|q| *q == self.set.clip_quality).unwrap_or(3);
        let r = self.choice_row(
            c,
            x,
            y,
            w,
            tr("Music video quality (can use more performance)"),
            "",
            &[tr("Auto"), "360p", "480p", "720p", "1080p"],
            cur_q,
            "clip_quality",
        );
        y += r.h + 1.0;
        let sub = if self.reduced() { tr("Still while animations are reduced.") } else { tr("Draws the sound that plays, in the colors of the cover.") };
        let r = self.choice_row(c, x, y, w, tr("Follows the music"), sub, &labels[5..10], cur.wrapping_sub(5), "background_viz");
        y += r.h + 1.0;
        // the soft ones, on a line of their own
        let r = self.choice_row(c, x, y, w, "", "", &labels[10..], cur.wrapping_sub(10), "background_soft");
        y += r.h + 1.0;
        let accent = p.accent;
        for (name, label, v) in [("viz_sensitivity", tr("Sensitivity"), self.set.viz_sensitivity), ("viz_smoothing", tr("Softness"), self.set.viz_smoothing)] {
            let r = self.row(c, x, y, w, label, "");
            c.text(&format!("{:.0} %", v * 100.0), rect(r.right() - 270.0, r.y, 50.0, r.h), Font::Small, p.t2, Align::Right);
            self.slider(c, rect(r.right() - 210.0, r.y + 14.0, 210.0, 20.0), v, Hit::Slider(name), accent);
            y += r.h + 1.0;
        }
        let gif_name =
            self.set.gif.as_ref().and_then(|g| g.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| tr("Choose a GIF…").to_string());
        let r = self.row(c, x, y, w, tr("Animated GIF"), &gif_name);
        let bw = c.text_width(tr("Choose a GIF…"), Font::BodyBold) + 32.0;
        self.pill(c, rect(r.right() - bw, r.y + 13.0, bw, 36.0), tr("Choose a GIF…"), false, Hit::Action("gif"));
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Also behind the whole window"), "");
        let on = self.set.gif_everywhere;
        self.toggle(c, r, on, "gif_everywhere");
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Animated album covers"), tr("When Apple Music has a motion cover for the album (needs FFmpeg)."));
        let on = self.set.animated_covers;
        self.toggle(c, r, on, "animated_covers");
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Reduce motion"), "");
        let on = self.set.reduce_motion;
        self.toggle(c, r, on, "reduce_motion");
        y += r.h + 1.0;
        // the stage: how hard a heavy bass shakes its letters
        let sub = if self.reduced() { tr("Off while animations are reduced.") } else { tr("On the stage, when the bass is heavy.") };
        let cur = self.set.stage_shake.min(3) as usize;
        let r = self.choice_row(c, x, y, w, tr("Letters shake on the bass"), sub, &[tr("Off"), tr("Soft"), tr("Normal"), tr("Strong")], cur, "stage_shake");
        y += r.h + 1.0;
        let cur = self.set.lyrics_size as usize;
        let r = self.choice_row(c, x, y, w, tr("Lyrics size"), "", &[tr("Small"), tr("Medium"), tr("Large")], cur, "lyrics_size");
        y += r.h + 28.0;

        // the lyrics over games
        y = self.group(c, x, y, w, tr("Lyrics over games"));
        let r = self.row(c, x, y, w, tr("Show the lyrics over games"), tr("Ctrl+Shift+L shows or hides them, from any game."));
        let on = self.overlay.as_ref().is_some_and(|o| o.on);
        self.toggle(c, r, on, "overlay_on");
        y += r.h + 1.0;
        let labels = super::overlay::theme_labels();
        let cur = super::overlay::THEMES.iter().position(|t| t.0 == self.set.overlay_theme).unwrap_or(0);
        let r = self.choice_row(c, x, y, w, tr("Theme"), "", &labels[..3], cur, "overlay_theme");
        y += r.h + 1.0;
        let r = self.choice_row(c, x, y, w, "", "", &labels[3..], cur.wrapping_sub(3), "overlay_theme2");
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Color of the line sung"), "");
        let colors = super::overlay::COLORS;
        let mut sx = r.right() - colors.len() as f32 * 34.0;
        for (i, name) in colors.iter().enumerate() {
            let s = rect(sx, r.y + 11.0, 26.0, 26.0);
            match *name {
                "cover" => {
                    c.fill_round(rect(s.x, s.y, 13.0, 26.0), 6.0, super::accent_named("rose", true));
                    c.fill_round(rect(s.x + 13.0, s.y, 13.0, 26.0), 6.0, Color::hex(0x8b5cf6));
                    c.fill_round(rect(s.x + 6.0, s.y + 6.0, 14.0, 14.0), 7.0, Color::hex(0x14b8a6));
                }
                "white" => {
                    c.fill_round(s, 13.0, Color::hex(0xffffff));
                    c.stroke_round(s, 13.0, p.line, 1.0);
                }
                n => c.fill_round(s, 13.0, super::accent_named(n, true)),
            }
            if self.set.overlay_color == *name {
                c.stroke_round(s.inset(-3.0), 16.0, p.t1, 2.0);
            }
            self.hits.add(s, Hit::Choice("overlay_color", i));
            sx += 34.0;
        }
        c.text(tr("From the cover"), rect(r.x + w * 0.3, r.y, 200.0, r.h), Font::Small, p.t3, Align::Left);
        y += r.h + 1.0;
        let cur = self.set.overlay_size as usize;
        let r = self.choice_row(c, x, y, w, tr("Size of the words"), "", &[tr("Small"), tr("Medium"), tr("Large")], cur, "overlay_size");
        y += r.h + 1.0;
        let v = self.set.overlay_bg;
        let r = self.row(c, x, y, w, tr("Dark behind the words"), tr("0 %: only the words over the game."));
        c.text(&format!("{:.0} %", v * 100.0), rect(r.right() - 270.0, r.y, 50.0, r.h), Font::Small, p.t2, Align::Right);
        self.slider(c, rect(r.right() - 210.0, r.y + 21.0, 210.0, 20.0), v, Hit::Slider("overlay_bg"), accent);
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Plume Music goes down to the taskbar"), tr("When the lyrics are shown over games."));
        let on = self.set.overlay_minimize;
        self.toggle(c, r, on, "overlay_minimize");
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Place"), tr("Move it and change its size on the screen."));
        let label = tr("Move and resize");
        let bw = c.text_width(label, Font::BodyBold) + 32.0;
        self.pill(c, rect(r.right() - bw, r.y + 13.0, bw, 36.0), label, false, Hit::Action("overlay_edit"));
        y += r.h + 28.0;

        // playback
        y = self.group(c, x, y, w, tr("Playback"));
        let label = if self.set.crossfade < 0.5 { tr("Off").to_string() } else { format!("{:.0} s", self.set.crossfade) };
        let r = self.row(c, x, y, w, tr("Crossfade"), "");
        c.text(&label, rect(r.right() - 270.0, r.y, 50.0, r.h), Font::Small, p.t2, Align::Right);
        let v = self.set.crossfade / 12.0;
        self.slider(c, rect(r.right() - 210.0, r.y + 14.0, 210.0, 20.0), v, Hit::Slider("crossfade"), accent);
        y += r.h + 1.0;
        for (name, label, sub) in [
            ("gapless", tr("Gapless playback"), tr("Off: 2 seconds of silence between songs (not with a crossfade).")),
            ("normalize", tr("Normalize volume"), tr("Uses the songs' ReplayGain when they have one.")),
            ("autoplay", tr("Autoplay"), tr("When the queue ends, keep playing similar songs.")),
            ("explicit", tr("Allow explicit songs"), ""),
            ("notify", tr("Notifications"), tr("Show the song in Windows' media overlay and use the media keys.")),
        ] {
            let r = self.row(c, x, y, w, label, sub);
            let on = match name {
                "gapless" => self.set.gapless,
                "normalize" => self.set.normalize,
                "autoplay" => self.set.autoplay,
                "explicit" => self.set.explicit,
                _ => self.set.notify,
            };
            self.toggle(c, r, on, name);
            y += r.h + 1.0;
        }
        y = self.foryou_setting(c, x, y, w);
        y = self.history_setting(c, x, y, w);
        // explicit or clean
        let cur = ["", "explicit", "clean"].iter().position(|v| *v == self.set.version).unwrap_or(0);
        let r = self.choice_row(
            c,
            x,
            y,
            w,
            tr("Version to prefer"),
            tr("Searches and imports pick this version when both exist."),
            &[tr("No preference"), tr("Explicit"), tr("Clean")],
            cur,
            "version",
        );
        y += r.h + 1.0;
        let status = match &self.versions {
            Some(v) => fill(tr("Checking {a} of {b}…"), &[&v.done.to_string(), &v.total.to_string()]),
            None => tr("Playlists and liked songs switch to that version; likes and plays follow.").to_string(),
        };
        let r = self.row(c, x, y, w, tr("Replace in my playlists"), &status);
        let label = if self.versions.is_some() { tr("Stop") } else { tr("Replace") };
        let bw = c.text_width(label, Font::BodyBold) + 32.0;
        self.pill(c, rect(r.right() - bw, r.y + 13.0, bw, 36.0), label, false, Hit::Action("versions"));
        if !self.lib.swaps.is_empty() {
            let undo = fill(tr("Undo ({n})"), &[&self.lib.swaps.len().to_string()]);
            let uw = c.text_width(&undo, Font::BodyBold) + 32.0;
            self.pill(c, rect(r.right() - bw - uw - 8.0, r.y + 13.0, uw, 36.0), &undo, false, Hit::Action("versions_undo"));
        }
        y += r.h + 1.0;
        y += 28.0;

        // equalizer
        y = self.group(c, x, y, w, tr("Equalizer"));
        y = self.paint_eq(c, x, y, w);
        y += 28.0;

        // downloads and storage
        y = self.group(c, x, y, w, tr("Downloads and storage"));
        let cur = if self.set.format == "mp3" { 1 } else { 0 };
        let r = self.choice_row(
            c,
            x,
            y,
            w,
            tr("Format"),
            tr("Only download music you have the right to keep."),
            &[tr("M4A (original, no loss)"), tr("MP3 320 kbps (FFmpeg)")],
            cur,
            "format",
        );
        y += r.h + 1.0;
        let folder = self.set.download_dir.display().to_string();
        let r = self.row(c, x, y, w, tr("Download folder"), &folder);
        let bw = c.text_width(tr("Change…"), Font::BodyBold) + 32.0;
        self.pill(c, rect(r.right() - bw, r.y + 13.0, bw, 36.0), tr("Change…"), false, Hit::Action("download_dir"));
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Music folders"), "");
        let bw = c.text_width(tr("Add a folder…"), Font::BodyBold) + 32.0;
        self.pill(c, rect(r.right() - bw, r.y + 6.0, bw, 36.0), tr("Add a folder…"), false, Hit::Action("add_folder"));
        let rw = c.text_width(tr("Rescan"), Font::BodyBold) + 32.0;
        self.pill(
            c,
            rect(r.right() - bw - rw - 8.0, r.y + 6.0, rw, 36.0),
            if self.scanning { tr("Scanning your music…") } else { tr("Rescan") },
            false,
            Hit::Action("rescan"),
        );
        y += r.h + 1.0;
        let folders = self.lib.folders.clone();
        for (i, f) in folders.iter().enumerate() {
            let rr = rect(x + 16.0, y, w - 16.0, 38.0);
            c.icon(&icons::FOLDER, rect(rr.x, rr.y + 11.0, 16.0, 16.0), p.t3);
            c.text(&f.display().to_string(), rect(rr.x + 26.0, rr.y, rr.w - 70.0, rr.h), Font::Small, p.t2, Align::Left);
            self.icon_btn(c, &icons::CLOSE, rect(rr.right() - 34.0, rr.y + 5.0, 28.0, 28.0), Hit::FolderRemove(i), p.t3);
            y += 38.0;
        }
        y += 28.0;

        // the cache of streamed songs
        y = self.group(c, x, y, w, tr("Cache"));
        let used = match cache::report() {
            Some(r) => fill(tr("{size} for {n} songs. Your downloads are never deleted."), &[&cache::size_text(r.bytes), &r.songs.to_string()]),
            None => tr("Measuring…").to_string(),
        };
        // a size set before these choices: the closest one is shown
        let mb = self.set.cache_mb;
        let cur = if mb == 0 { 5 } else { (0..5).min_by_key(|i| CACHE_SIZES[*i].abs_diff(mb)).unwrap_or(2) };
        let sizes = if crate::i18n::french() { ["500 Mo", "1 Go", "2 Go", "5 Go", "10 Go"] } else { ["500 MB", "1 GB", "2 GB", "5 GB", "10 GB"] };
        let r = self.choice_row(
            c,
            x,
            y,
            w,
            tr("Room for streamed songs"),
            &used,
            &[sizes[0], sizes[1], sizes[2], sizes[3], sizes[4], tr("Unlimited")],
            cur,
            "cache_mb",
        );
        y += r.h + 1.0;
        let cur = DROP_AFTER.iter().position(|d| *d == self.set.cache_drop_after).unwrap_or(0);
        let (three, ten) = (fill(tr("After {n} songs"), &["3"]), fill(tr("After {n} songs"), &["10"]));
        let r = self.choice_row(
            c,
            x,
            y,
            w,
            tr("Songs heard once"),
            tr("Deleted a few songs later. Current, next and previous stay."),
            &[tr("Keep"), tr("Right away"), three.as_str(), ten.as_str()],
            cur,
            "cache_drop",
        );
        y += r.h + 1.0;
        let cur = KEEP_PLAYS.iter().position(|d| *d == self.set.cache_keep_plays).unwrap_or(1);
        let labels: Vec<String> = KEEP_PLAYS.iter().map(|n| fill(tr("{n} plays"), &[&n.to_string()])).collect();
        let labels: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
        let r = self.choice_row(
            c,
            x,
            y,
            w,
            tr("Often played from"),
            tr("From this many plays (or liked), a song stays while there is room."),
            &labels,
            cur,
            "cache_keep",
        );
        y += r.h + 1.0;
        let freed = match cache::report() {
            Some(r) if self.cache_cleared => fill(tr("{size} freed"), &[&cache::size_text(r.freed)]),
            _ => tr("Deletes the streamed songs not in use. Downloads stay.").to_string(),
        };
        let r = self.row(c, x, y, w, tr("Clear the cache"), &freed);
        let cw = c.text_width(tr("Clear"), Font::BodyBold) + 32.0;
        self.pill(c, rect(r.right() - cw, r.y + 13.0, cw, 36.0), tr("Clear"), false, Hit::Action("clear_cache"));
        y += r.h + 28.0;

        // tools
        y = self.group(c, x, y, w, tr("Tools"));
        for (name, have, act) in [("yt-dlp", yt::have_ytdlp(), "install_ytdlp"), ("FFmpeg", yt::have_ffmpeg(), "install_ffmpeg")] {
            let r = self.row(c, x, y, w, name, if have { tr("Installed") } else { tr("Not installed") });
            if !have {
                let label = if self.tools_busy {
                    tr("Installing…")
                } else if name == "FFmpeg" {
                    tr("Install FFmpeg")
                } else {
                    tr("Install yt-dlp")
                };
                let bw = c.text_width(label, Font::BodyBold) + 32.0;
                self.pill(c, rect(r.right() - bw, r.y + 13.0, bw, 36.0), label, true, Hit::Action(act));
            }
            y += r.h + 1.0;
        }
        y += 28.0;

        // language
        y = self.group(c, x, y, w, tr("Jam"));
        let name = self.jam_name();
        let r = self.row(c, x, y, w, tr("Your name in a Jam"), &name);
        let bw = c.text_width(tr("Change"), Font::BodyBold) + 32.0;
        self.pill(c, rect(r.right() - bw, r.y + 13.0, bw, 36.0), tr("Change"), false, Hit::Jam("name"));
        y += r.h + 1.0;
        if crate::jam::discord::Presence::available() {
            let r = self.row(
                c,
                x,
                y,
                w,
                tr("Show the song on Discord"),
                tr("On your Discord profile: the song, its artist and its cover, and a button to join while you are in a Jam."),
            );
            self.toggle(c, r, self.set.discord, "discord");
            y += r.h + 1.0;
        }
        y += 28.0;

        // the phone (ui/phone.rs)
        y = self.paint_phone(c, x, y, w);

        // translating lyrics: what goes where, said next to the key
        y = self.group(c, x, y, w, tr("Lyrics translation"));
        let keyed = !self.set.deepl_key.trim().is_empty();
        let r =
            self.row(c, x, y, w, tr("Free translation (MyMemory)"), tr("Only when you click Translate. The song's words are sent, and MyMemory keeps them."));
        let state = if keyed { tr("Not in use") } else { tr("A few songs a day") };
        c.text(state, rect(r.right() - 220.0, r.y, 220.0, r.h), Font::Small, p.t2, Align::Right);
        y += r.h + 1.0;
        let sub = if keyed {
            let k = self.set.deepl_key.trim();
            let tail: String = k.chars().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect();
            format!("…{tail}  ·  {}", tr("The song's words go to DeepL instead."))
        } else {
            tr("Optional. DeepL API Free: 500,000 characters a month. Copy your key, then Paste.").to_string()
        };
        let r = self.row(c, x, y, w, tr("Your DeepL key"), &sub);
        let bw = c.text_width(tr("Paste"), Font::BodyBold) + 32.0;
        self.pill(c, rect(r.right() - bw, r.y + 13.0, bw, 36.0), tr("Paste"), false, Hit::Action("deepl_paste"));
        if keyed {
            let rw = c.text_width(tr("Remove"), Font::BodyBold) + 32.0;
            self.pill(c, rect(r.right() - bw - rw - 8.0, r.y + 13.0, rw, 36.0), tr("Remove"), false, Hit::Action("deepl_remove"));
        }
        y += r.h + 28.0;

        // language
        y = self.group(c, x, y, w, tr("Language"));
        let r = self.row(c, x, y, w, tr("Language"), "");
        // every language of Plume, by its own name: too many for a row of buttons, a menu
        let label = format!("{}  ▾", lang_name(&self.set.lang));
        let bw = c.text_width(&label, Font::BodyBold) + 32.0;
        self.pill(c, rect(r.right() - bw, r.y + 6.0, bw, 36.0), &label, false, Hit::Action("lang"));
        y += r.h + 28.0;

        // shortcuts
        y = self.group(c, x, y, w, tr("Keyboard shortcuts"));
        let keys: [(&str, &str); 17] = [
            ("Space", tr("Play")),
            ("Ctrl + →  /  Ctrl + ←", tr("Next / Previous")),
            ("Shift + →  /  Shift + ←", "+10 s / -10 s"),
            ("Ctrl + ↑  /  Ctrl + ↓", tr("Volume")),
            ("Ctrl + F", tr("Search")),
            ("Ctrl + L", tr("Lyrics")),
            ("Ctrl + S  /  Ctrl + R", tr("Shuffle / Repeat")),
            ("Ctrl + I", tr("Import a playlist")),
            ("Ctrl + N", tr("New playlist")),
            ("Alt + ↑  /  Alt + ↓", tr("Move the selected songs in their playlist")),
            ("Ctrl + Z", tr("Undo the last move")),
            ("Ctrl + A", tr("Select all the songs")),
            ("Enter", tr("Play the selected song")),
            ("Tab", tr("The queue: pick a song (then Alt + ↑ / ↓ to move it, Delete to remove it)")),
            ("Shift + F10", tr("The menu of the selected song (Go to artist…)")),
            ("F11", tr("Full screen")),
            ("K", tr("Stage: the music video and the words alone")),
        ];
        for (k, what) in keys {
            c.text(k, rect(x, y, 260.0, 30.0), Font::SmallBold, p.t2, Align::Left);
            c.text(what, rect(x + 270.0, y, w - 270.0, 30.0), Font::Small, p.t3, Align::Left);
            y += 30.0;
        }
        y += 28.0;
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
                    "gapless" => s.gapless = !s.gapless,
                    "normalize" => s.normalize = !s.normalize,
                    "autoplay" => s.autoplay = !s.autoplay,
                    "explicit" => s.explicit = !s.explicit,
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
                if name == "gapless" {
                    self.send_gap();
                }
                self.settings_changed(cx);
            }
            Hit::Choice(name, i) => {
                match name {
                    "theme" => self.set.theme = ["system", "dark", "light"][i.min(2)].into(),
                    "accent" => self.set.accent = ["cover", "rose", "teal", "blue", "green", "orange", "violet"][i.min(6)].into(),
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
                    self.lib.folders.remove(i);
                    self.lib.dirty = true;
                    self.rescan();
                }
            }
            Hit::Action(a) => match a {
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
