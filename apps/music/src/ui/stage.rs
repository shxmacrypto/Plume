//! The stage: "Now playing" with nothing but the music video (or the chosen background) and, in the middle, the
//! line being sung, its words arriving one by one as they are sung, each letter a piece of glass that bends and
//! frosts the picture behind it. The player's buttons are gone; the pointer brings back a way out.

use super::{App, Hit, draw, draw::ic, rect};
use crate::i18n::tr;
use plume_ui::{Align, Canvas, Color, Font, Frost, Rect, Shape, ShapeLook};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// How long the way out stays after the pointer moved.
const STIRRED: Duration = Duration::from_millis(2600);
/// A word takes this long to arrive, and the line this long to go.
const ARRIVE: f64 = 0.24;
const LEAVE: f64 = 0.18;

/// The line laid out: the song, the line, the lyrics they are from, the window's size and the style.
type Laid = (String, usize, u64, (u32, u32), bool);

/// A word of the line shown: its glass, and where it rests (the rectangle of its shape, margins included; None
/// while its glass is not made yet).
struct Placed {
    key: (String, u32),
    at: Option<Rect>,
    start: f64,
    end: f64,
    /// Where its text starts across, the top of its row, and the margin around the text in its picture.
    left: f32,
    row_top: f32,
    pad: f32,
}

/// How a line will be shown: the size of its letters, and for each word its text, its times, its width, its row
/// and where it starts in it; then the width of each row.
struct Plan {
    size: f32,
    pad: f32,
    bevel: f32,
    words: Vec<(crate::lyrics::Word, f32, usize, f32)>,
    wide: Vec<f32>,
    until: f64,
}

pub struct Stage {
    pub on: bool,
    /// When it was switched (its parts fade in).
    since: Instant,
    laid: Option<Laid>,
    words: Vec<Placed>,
    /// When the line shown ends (the next one begins), on the lyrics' clock.
    until: f64,
    /// The glass of each word, by its text and its size.
    shapes: HashMap<(String, u32), Shape>,
    /// Where each letter of a word's glass is, across (DIP, in the glass's own picture): to shake them one by one.
    cuts: HashMap<(String, u32), Vec<(f32, f32)>>,
    /// How hard the letters shake now (0 to 1), from the bass of the song.
    pub shake: f32,
    /// For the tests: a shake held, whatever the sound.
    pub shake_held: Option<f32>,
    /// The size, margin and edge of the line's letters (to make what is missing of its glass).
    letters: (f32, f32, f32),
    /// The line after it, planned ahead: its glass is made a word at each image, before it is needed.
    ahead: Option<(usize, Plan)>,
    pub stirred: Instant,
    /// Since when it is not shown, once it was (what it was drawn with is given back a moment later).
    left: Option<Instant>,
    shown: bool,
    /// The line shown still lacks some of its glass: images go on until it has it all, even while the song is paused.
    pub making: bool,
    /// How much the line is there during a crossfade of the songs (1 otherwise).
    pub op: f32,
    /// For the tests: the words on screen at the last image, with how much each is there.
    pub seen: Vec<(String, f32)>,
    /// For the tests: each image drawn (ms since the one before, ms spent here, words whose glass was made).
    #[cfg(feature = "test-hook")]
    pub perf: Vec<(f32, f32, u32)>,
    #[cfg(feature = "test-hook")]
    perf_at: Option<Instant>,
    #[cfg(feature = "test-hook")]
    made: u32,
}

impl Stage {
    pub fn new() -> Stage {
        let long_ago = Instant::now().checked_sub(Duration::from_secs(60)).unwrap_or_else(Instant::now);
        Stage {
            on: false,
            since: long_ago,
            laid: None,
            words: Vec::new(),
            until: 0.0,
            letters: (0.0, 0.0, 0.0),
            shapes: HashMap::new(),
            cuts: HashMap::new(),
            shake: 0.0,
            shake_held: None,
            ahead: None,
            stirred: long_ago,
            left: None,
            shown: false,
            seen: Vec::new(),
            making: false,
            op: 1.0,
            #[cfg(feature = "test-hook")]
            perf: Vec::new(),
            #[cfg(feature = "test-hook")]
            perf_at: None,
            #[cfg(feature = "test-hook")]
            made: 0,
        }
    }

    /// What it made for its words is dropped (made again by the next image that shows it).
    pub fn rest(&mut self) {
        (self.laid, self.ahead) = (None, None);
        (self.words, self.shapes, self.cuts) = (Vec::new(), HashMap::new(), HashMap::new());
    }

    /// The way out is on screen (the pointer moved a moment ago).
    pub fn stirring(&self) -> bool {
        self.stirred.elapsed() < STIRRED + Duration::from_millis(400)
    }
}

/// A word arriving: from 0 (not there) to 1 (in place), a little too far first, like a drop landing.
fn land(a: f32) -> f32 {
    let (c1, c3) = (1.70158f32, 2.70158f32);
    let x = a.clamp(0.0, 1.0) - 1.0;
    1.0 + c3 * x * x * x + c1 * x * x
}

/// Where a word's glass of `size` (DIP) rests: the picture is its text and `pad` around it, placed by its text,
/// in the middle of its row.
fn stage_at(p: &Placed, size: (f32, f32), row_h: f32) -> Rect {
    let (sw, sh) = size;
    let y = p.row_top + (row_h - (sh - 2.0 * p.pad)) / 2.0;
    rect((p.left - p.pad).round(), (y - p.pad).round(), sw, sh)
}

/// Where the letters of a word are in its picture (`alpha`: how much ink at each of its `w` × `h` pixels): for each
/// letter, the columns it owns, from the middle of the gap before it to the middle of the gap after it, the whole
/// picture shared out. Letters that touch count as one.
pub fn letters(w: usize, h: usize, alpha: &[u8]) -> Vec<(usize, usize)> {
    let inked: Vec<bool> = (0..w).map(|x| (0..h).any(|y| alpha.get(y * w + x).is_some_and(|a| *a > 24))).collect();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut x = 0;
    while x < w {
        if inked[x] {
            let start = x;
            while x < w && inked[x] {
                x += 1;
            }
            runs.push((start, x));
        } else {
            x += 1;
        }
    }
    let mut out = Vec::with_capacity(runs.len().max(1));
    let mut left = 0;
    for (i, run) in runs.iter().enumerate() {
        let right = match runs.get(i + 1) {
            Some(next) => (run.1 + next.0) / 2,
            None => w,
        };
        out.push((left, right));
        left = right;
    }
    if out.is_empty() {
        out.push((0, w));
    }
    out
}

/// A number from 0 to 1 that looks drawn at random, the same for the same `n`.
fn dice(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// The setting "Letters shake on the bass" (0 off, 1 soft, 2 normal, 3 strong): from which bass the shake starts,
/// at which it is full, and how far the letters go (normal: 1). None: off.
pub fn shake_level(level: u8) -> Option<(f32, f32, f32)> {
    match level {
        0 => None,
        1 => Some((0.76, 0.98, 0.55)),
        3 => Some((0.56, 0.84, 1.6)),
        _ => Some((0.66, 0.92, 1.0)),
    }
}

/// How hard the letters shake (0 to 1) for this much bass (0 to 1) and this beat (1 on a beat, then fading), at this
/// level of the setting: nothing below a heavy bass, then harder with it, in bursts on the beats.
pub fn shake_of(bass: f32, beat: f32, level: u8) -> f32 {
    let Some((from, full, _)) = shake_level(level) else { return 0.0 };
    let heavy = ((bass - from) / (full - from)).clamp(0.0, 1.0);
    let heavy = heavy * heavy * (3.0 - 2.0 * heavy);
    heavy * (0.3 + 0.7 * beat.clamp(0.0, 1.0))
}

/// The words of a line cut into rows no wider than `max`: for each word, its row and where it starts in it; then the
/// width of each row. `widths`: of each word; `space`: between two words.
pub fn rows(widths: &[f32], space: f32, max: f32) -> (Vec<(usize, f32)>, Vec<f32>) {
    let (mut at, mut wide) = (Vec::with_capacity(widths.len()), vec![0.0f32]);
    for w in widths {
        let row = wide.len() - 1;
        let x = if wide[row] > 0.0 { wide[row] + space } else { 0.0 };
        if x > 0.0 && x + w > max {
            wide.push(*w);
            at.push((row + 1, 0.0));
        } else {
            wide[row] = x + w;
            at.push((row, x));
        }
    }
    (at, wide)
}

impl App {
    /// The music video is wanted: it is the chosen background, or the stage is on (which is made for it).
    pub fn wants_clip(&self) -> bool {
        self.set.background == "video" || self.staged()
    }

    /// The stage shows now: "Now playing" is open and it is switched on.
    pub fn staged(&self) -> bool {
        self.stage.on && self.now_open
    }

    /// Every tick: a few seconds after the stage was left, its words and the glass's own pictures are given back.
    pub(super) fn stage_tick(&mut self) {
        if self.staged() {
            (self.stage.shown, self.stage.left) = (true, None);
        } else if self.stage.shown && self.stage.left.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(5) {
            (self.stage.shown, self.stage.left) = (false, None);
            self.stage.rest();
            // (liquid glass: the window itself goes on using it)
            if !self.set.glass {
                self.win.glass_rest();
            }
        }
    }

    pub fn toggle_stage(&mut self) {
        self.stage.on = !self.stage.on;
        self.stage.since = Instant::now();
        self.stage.stirred = Instant::now();
        self.stage.laid = None;
        self.menu = None;
        self.stage.ahead = None;
        if !self.stage.on {
            self.stage.rest();
        }
    }

    /// Where the song is now (seconds), between two reports of the engine.
    fn stage_clock(&self) -> f64 {
        if let Some((_, at)) = &self.words_for {
            return *at;
        }
        let extra = match self.st.at {
            Some(at) if self.st.playing => at.elapsed().as_secs_f64().min(0.5),
            _ => 0.0,
        };
        self.st.pos + extra
    }

    /// The glass of a word, made once (None: this text gives no picture).
    fn stage_shape(&mut self, c: &mut Canvas, text: &str, size: f32, pad: f32, bevel: f32) -> bool {
        let key = (text.to_string(), (size * 4.0) as u32);
        if self.stage.shapes.contains_key(&key) {
            return true;
        }
        let Some((w, h, alpha)) = draw::text_alpha(c, text, size, 800, pad) else { return false };
        let Some(shape) = c.glass_shape_new(w, h, &alpha, bevel) else { return false };
        let scale = c.scale();
        self.stage.cuts.insert(key.clone(), letters(w as usize, h as usize, &alpha).into_iter().map(|(a, b)| (a as f32 / scale, b as f32 / scale)).collect());
        self.stage.shapes.insert(key, shape);
        #[cfg(feature = "test-hook")]
        {
            self.stage.made += 1;
        }
        true
    }

    /// How line `i` will be shown in a window of this size (None: no such line, or an empty one).
    fn stage_plan(&mut self, c: &mut Canvas, w: f32, h: f32, i: usize) -> Option<Plan> {
        let l = self.lyrics.as_ref().and_then(|(_, a)| a.lyrics.as_ref())?;
        let start = l.lines.get(i)?.0;
        let words = l.words_of(i);
        let until = l.lines[i + 1..].iter().map(|x| x.0).find(|t| *t > start).unwrap_or(f64::MAX);
        if words.is_empty() {
            return None;
        }
        let one = self.set.stage_one;
        // big letters, smaller when the line would not fit in three rows
        let mut size = if one { (w / 8.0).min(h / 4.0).clamp(54.0, 190.0) } else { (w / 13.0).min(h / 6.0).clamp(38.0, 132.0) };
        let widths = |c: &mut Canvas, size: f32| words.iter().map(|x| draw::text_width(c, &x.text, size, 800)).collect::<Vec<f32>>();
        let max = w * 0.82;
        let mut ww = widths(c, size);
        for _ in 0..4 {
            let widest = ww.iter().cloned().fold(0.0f32, f32::max);
            let fits = widest <= max && (one || rows(&ww, size * 0.27, max).1.len() <= 3);
            if fits {
                break;
            }
            size = (size * 0.84).max(26.0);
            ww = widths(c, size);
        }
        let bevel = (size * 0.1).clamp(3.0, 12.0);
        let (at, wide) = if one { (vec![(0usize, 0.0f32); ww.len()], Vec::new()) } else { rows(&ww, size * 0.27, max) };
        let words = words.into_iter().zip(ww).zip(at).map(|((word, width), (row, x))| (word, width, row, x)).collect();
        Some(Plan { size, pad: (bevel * 3.0).ceil(), bevel, words, wide, until })
    }

    /// Lays out line `i`: where each word goes. Its glass was made ahead, or is made by `stage_make`.
    fn stage_lay(&mut self, c: &mut Canvas, w: f32, h: f32, i: usize) {
        self.stage.words.clear();
        self.stage.until = f64::MAX;
        let plan = match self.stage.ahead.take() {
            Some((n, plan)) if n == i => Some(plan),
            _ => self.stage_plan(c, w, h, i),
        };
        let Some(plan) = plan else { return };
        self.stage.until = plan.until;
        let one = self.set.stage_one;
        let row_h = (plan.size * 1.2).ceil();
        let top = if one { (h - row_h) / 2.0 } else { (h - row_h * plan.wide.len() as f32) / 2.0 };
        self.stage.letters = (plan.size, plan.pad, plan.bevel);
        for (word, width, row, x) in &plan.words {
            let key = (word.text.clone(), (plan.size * 4.0) as u32);
            let left = if one { (w - width) / 2.0 } else { (w - plan.wide[*row]) / 2.0 + x };
            let mut p = Placed { key, at: None, start: word.start, end: word.end, left, row_top: top + *row as f32 * row_h, pad: plan.pad };
            p.at = self.stage.shapes.get(&p.key).map(|s| stage_at(&p, s.size(), row_h));
            self.stage.words.push(p);
        }
        // only this line's glass is kept (the next line's comes after)
        let used: Vec<(String, u32)> = self.stage.words.iter().map(|p| p.key.clone()).collect();
        self.stage.shapes.retain(|k, _| used.contains(k));
    }

    /// The glass the line shown still lacks (the first line, or after a seek: nothing was made ahead), in the order
    /// the words come, one new glass at each image: a line of big words made at once would stop the picture for a
    /// long moment. True when the line has all its glass.
    fn stage_make(&mut self, c: &mut Canvas) -> bool {
        let (size, pad, bevel) = self.stage.letters;
        let row_h = (size * 1.2).ceil();
        let mut made = false;
        for k in 0..self.stage.words.len() {
            if self.stage.words[k].at.is_some() {
                continue;
            }
            let fresh = !self.stage.shapes.contains_key(&self.stage.words[k].key);
            if fresh && made {
                return false;
            }
            made |= fresh;
            let text = self.stage.words[k].key.0.clone();
            if self.stage_shape(c, &text, size, pad, bevel) {
                let p = &self.stage.words[k];
                let at = self.stage.shapes.get(&p.key).map(|s| stage_at(p, s.size(), row_h));
                self.stage.words[k].at = at;
            } else {
                // no picture for this text: left out
                self.stage.words[k].at = Some(Rect::default());
            }
        }
        true
    }

    /// Once the line is on screen: the glass of the next one, a word at each image, so that nothing waits when it
    /// comes.
    fn stage_ahead(&mut self, c: &mut Canvas, w: f32, h: f32, i: usize) {
        if self.stage.ahead.as_ref().is_none_or(|(n, _)| *n != i + 1) {
            self.stage.ahead = self.stage_plan(c, w, h, i + 1).map(|p| (i + 1, p));
        }
        let Some((_, plan)) = &self.stage.ahead else { return };
        let (size, pad, bevel) = (plan.size, plan.pad, plan.bevel);
        let missing = plan.words.iter().map(|x| x.0.text.clone()).find(|t| !self.stage.shapes.contains_key(&(t.clone(), (size * 4.0) as u32)));
        if let Some(text) = missing {
            self.stage_shape(c, &text, size, pad, bevel);
        }
    }

    /// The stage, over the background already drawn.
    pub fn paint_stage(&mut self, c: &mut Canvas, w: f32, h: f32) {
        #[cfg(feature = "test-hook")]
        let t0 = Instant::now();
        // a crossfade of the songs: one line at a time, the song going's while it sings and the coming one is not
        // singing yet, then the coming one's; each as much as its sound is heard
        match self.stage_side() {
            Some((true, op, key, clock)) => {
                self.swap_words();
                self.words_for = Some((key, clock));
                self.stage.op = op;
                self.paint_stage_all(c, w, h);
                self.words_for = None;
                self.swap_words();
            }
            Some((false, op, _, _)) => {
                self.stage.op = op;
                self.paint_stage_all(c, w, h);
            }
            None => {
                self.stage.op = 1.0;
                self.paint_stage_all(c, w, h);
            }
        }
        #[cfg(feature = "test-hook")]
        if self.stage.perf.len() < 4000 {
            let ms = |d: Duration| d.as_secs_f32() * 1000.0;
            let since = self.stage.perf_at.map(|a| ms(t0 - a)).unwrap_or(0.0);
            self.stage.perf.push((since, ms(t0.elapsed()), std::mem::take(&mut self.stage.made)));
            self.stage.perf_at = Some(t0);
        }
    }

    /// During a crossfade: whose line the stage shows (true: the other song's, with its key and clock) and how much.
    fn stage_side(&self) -> Option<(bool, f32, String, f64)> {
        let (_, _, okey, oclock) = self.cross_words()?;
        let x = self.xf.as_ref()?;
        let sings = |l: &Option<(String, crate::lyrics::Answer)>, at: f64| {
            l.as_ref().and_then(|(_, a)| a.lyrics.as_ref()).filter(|l| l.synced).and_then(|l| l.current(at)).is_some()
        };
        let (main, other) = (sings(&self.lyrics, self.stage_clock()), sings(&self.lyr_other.lyrics, oclock));
        // (the coming song: the other one until the hand-over, then the current one)
        let (coming, going) = if x.landed { (main, other) } else { (other, main) };
        let show_coming = coming && (!going || x.kl >= 0.5) || !going;
        let op = if show_coming { if coming { x.kl } else { 1.0 } } else { 1.0 - x.kl };
        Some((show_coming != x.landed, op, okey, oclock))
    }

    fn paint_stage_all(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let still = self.reduced();
        let fade = if still { 1.0 } else { (self.stage.since.elapsed().as_secs_f32() / 0.35).min(1.0) };
        let white = Color::hex(0xffffff);
        let key = self.words_track().map(|t| t.key.clone());
        let synced = match (&self.lyrics, &key) {
            (Some((k, a)), Some(key)) if k == key => a.lyrics.as_ref().filter(|l| l.synced).map(|l| (l.shift, l.current(self.stage_clock()))),
            _ => None,
        };
        self.stage.seen.clear();
        match synced {
            Some((shift, Some(i))) => {
                let now = self.stage_clock() + shift;
                let mark = (key.clone().unwrap_or_default(), i, self.lyr_gen, (w as u32, h as u32), self.set.stage_one);
                if self.stage.laid.as_ref() != Some(&mark) {
                    if self.stage.laid.as_ref().is_some_and(|m| (&m.0, m.2, m.3, m.4) != (&mark.0, mark.2, mark.3, mark.4)) {
                        // another song, other lyrics, another size: what was planned ahead is of no use
                        self.stage.ahead = None;
                    }
                    self.stage_lay(c, w, h, i);
                    self.stage.laid = Some(mark);
                    self.stage.making = !self.stage_make(c);
                } else if self.stage_make(c) {
                    self.stage.making = false;
                    self.stage_ahead(c, w, h, i);
                } else {
                    self.stage.making = true;
                }
                self.paint_stage_words(c, now, fade * self.stage.op, still);
            }
            Some((_, None)) => {}
            None => {
                // no words to show: said once, quietly, then only the picture
                let k = (1.0 - (self.stage.since.elapsed().as_secs_f32() - 4.0).max(0.0) / 0.6).clamp(0.0, 1.0) * fade;
                if k > 0.0 && key.is_some() && self.lyrics_loading.is_none() {
                    let r = rect(0.0, h / 2.0 - 20.0, w, 40.0);
                    draw::text(c, tr("No timed lyrics for this song"), r, 20.0, 600, white.fade(0.8 * k), Align::Center);
                }
            }
        }
        // the way out, and what plays: there while the pointer moves
        let idle = self.stage.stirred.elapsed();
        let hover = matches!(self.hover, Some(Hit::Stage | Hit::StageStyle));
        let k = if hover || idle < STIRRED { 1.0 } else { (1.0 - (idle - STIRRED).as_secs_f32() / 0.4).clamp(0.0, 1.0) } * fade;
        if k > 0.0 {
            draw::layer(c, rect(0.0, 0.0, 200.0, 64.0), k, |c| {
                c.fill_round(rect(12.0, 10.0, 90.0, 44.0), 22.0, Color::hex(0).fade(0.42));
                self.icon_btn(c, &ic::COLLAPSE, rect(18.0, 14.0, 36.0, 36.0), Hit::Stage, false);
                self.icon_btn(c, &ic::LYRICS, rect(60.0, 14.0, 36.0, 36.0), Hit::StageStyle, self.set.stage_one);
            });
            if let Some(t) = self.current().cloned() {
                if t.artist.is_empty() {
                    c.text(&t.title, rect(24.0, h - 48.0, w - 48.0, 24.0), Font::BodyBold, white.fade(0.82 * k), Align::Center);
                } else {
                    // the title, then its artists (links), centred together
                    let head = format!("{}  ·  ", t.title);
                    let (hw, aw) = (c.text_width(&head, Font::BodyBold), c.text_width(&t.artist, Font::BodyBold));
                    let x0 = (24.0 + ((w - 48.0) - hw - aw) / 2.0).max(24.0);
                    c.text(&head, rect(x0, h - 48.0, hw + 2.0, 24.0), Font::BodyBold, white.fade(0.82 * k), Align::Left);
                    let ax = x0 + hw;
                    self.artist_links(
                        c,
                        &t.artist,
                        &t.key,
                        rect(ax, h - 48.0, (w - 24.0 - ax).max(0.0), 24.0),
                        Font::BodyBold,
                        white.fade(0.82 * k),
                        white.fade(k),
                        Align::Left,
                    );
                }
            }
        }
    }

    fn paint_stage_words(&mut self, c: &mut Canvas, now: f64, fade: f32, still: bool) {
        if self.stage.words.is_empty() {
            return;
        }
        // the line goes just before the next one comes, or a moment after its last word when nothing follows soon
        let last = self.stage.words.iter().map(|p| p.end).fold(0.0f64, f64::max);
        let gone = (((now - (self.stage.until - 0.15 - LEAVE)) / LEAVE).max((now - last - 1.6) / 0.45)).clamp(0.0, 1.0) as f32;
        if gone >= 1.0 {
            return;
        }
        let one = self.set.stage_one;
        // a heavy bass shakes the letters, each on its own, as much as the setting says (never with fewer animations
        // asked for)
        let level = if still { 0 } else { self.set.stage_shake };
        let reach = shake_level(level).map_or(0.0, |l| l.2);
        let heard = self.viz.frame();
        let want = if !self.st.playing { 0.0 } else { shake_of(heard.bass, heard.beat, level) };
        let want = if reach > 0.0 { self.stage.shake_held.unwrap_or(want) } else { 0.0 };
        // (it comes at once and goes in a moment: a shake that stops dead looks like a fault)
        self.stage.shake = if want > self.stage.shake { want } else { self.stage.shake * 0.82 + want * 0.18 };
        let shake = if self.stage.shake < 0.02 { 0.0 } else { self.stage.shake };
        // (a new throw of the dice 28 times a second: faster is a blur, slower a wobble)
        let tick = (self.t0.elapsed().as_secs_f32() * 28.0) as u32;
        if self.stage.cuts.len() > self.stage.shapes.len() + 8 {
            let shapes = &self.stage.shapes;
            self.stage.cuts.retain(|k, _| shapes.contains_key(k));
        }
        // the picture behind, frosted once for all the letters (it moves at every image)
        c.glass_source(&Frost { blur: 2.0, vibrance: 1.1, lift: 0.0 });
        let n = self.stage.words.len();
        let mut lost = false;
        for k in 0..n {
            let p = &self.stage.words[k];
            let since = now - p.start;
            // (its glass not made yet, or no picture for it)
            let Some(at) = p.at.filter(|r| r.w >= 1.0) else { continue };
            if since < 0.0 {
                continue;
            }
            let a = (since / ARRIVE).min(1.0) as f32;
            // being sung: a little bigger and brighter, settling when the next word takes over
            let sung = if now < p.end { 1.0 } else { (1.0 - (now - p.end) / 0.28).clamp(0.0, 1.0) as f32 };
            let mut op = (a * 2.4).min(1.0) * (1.0 - gone) * fade;
            if one {
                // one word at a time: it leaves when the next one comes
                let next = self.stage.words.get(k + 1).map(|q| q.start).unwrap_or(f64::MAX);
                op *= (1.0 - (now - next + 0.04) / 0.12).clamp(0.0, 1.0) as f32;
            }
            if op <= 0.003 {
                continue;
            }
            let grow = if still { 1.0 } else { (0.7 + 0.3 * land(a)) * (1.0 + 0.045 * sung) };
            let rise = if still { 0.0 } else { -9.0 * gone };
            let (cx, cy) = (at.x + at.w / 2.0, at.y + at.h / 2.0 + rise);
            let q = rect(cx - at.w * grow / 2.0, cy - at.h * grow / 2.0, at.w * grow, at.h * grow);
            let look = ShapeLook {
                // clear glass: the video is seen sharp through the letters, bent at their edges, with a thin
                // bright rim and a hint of a prism's colors; the word being sung mists over a little
                refract: (at.h * 0.1).clamp(8.0, 26.0),
                tint: Color::hexa(0xffffff, 0.07 + 0.13 * sung),
                light: 0.92 + 0.08 * sung,
                shadow: 0.72,
                drop: (at.h * 0.02).clamp(1.5, 4.0),
                opacity: op,
                chroma: 0.4,
                clear: true,
                ..Default::default()
            };
            let Some(shape) = self.stage.shapes.get(&p.key) else { continue };
            match self.stage.cuts.get(&p.key).filter(|_| shake > 0.0) {
                Some(cuts) => {
                    // each letter thrown a little off its place, further when the bass is heavier
                    let far = (at.h * 0.03).clamp(2.0, 7.0) * shake * reach;
                    let (_, sh) = shape.size();
                    // (one shadow for the word, in its place: cut with the letters, it would show their seams)
                    lost |= !c.glass_shape(shape, q, &ShapeLook { body: false, ..look });
                    let look = ShapeLook { shadow: 0.0, ..look };
                    for (j, (x0, x1)) in cuts.iter().enumerate() {
                        let n = (k as u32) << 20 ^ (j as u32) << 10 ^ tick.wrapping_mul(2);
                        let (dx, dy) = ((dice(n) - 0.5) * 2.0 * far, (dice(n + 1) - 0.5) * 2.0 * far);
                        let moved = rect(q.x + dx, q.y + dy, q.w, q.h);
                        let part = ShapeLook { part: Some(rect(*x0, 0.0, x1 - x0, sh)), ..look };
                        lost |= !c.glass_shape(shape, moved, &part);
                    }
                }
                None => lost |= !c.glass_shape(shape, q, &look),
            }
            self.stage.seen.push((p.key.0.clone(), op));
        }
        if lost {
            // the graphics card was lost and found again: the glass is made again at the next image
            self.stage.shapes.clear();
            self.stage.ahead = None;
            self.stage.laid = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_of_a_word() {
        // three letters: columns 2..5, 8..10 and 14..18 of 20, the gaps shared out
        let (w, h) = (20usize, 4usize);
        let mut a = vec![0u8; w * h];
        for x in (2..5).chain(8..10).chain(14..18) {
            a[w + x] = 255;
        }
        assert_eq!(letters(w, h, &a), [(0, 6), (6, 12), (12, 20)]);
        // faint ink (the soft edge of a neighbour) is not a letter; nothing at all is one piece
        a[2 * w + 11] = 10;
        assert_eq!(letters(w, h, &a).len(), 3);
        assert_eq!(letters(w, h, &vec![0u8; w * h]), [(0, 20)]);
    }

    #[test]
    fn the_bass_shakes() {
        // (normal: the level of before)
        let shake = |b, beat| shake_of(b, beat, 2);
        // nothing for a quiet or an ordinary bass, whatever the beat
        assert_eq!(shake(0.3, 1.0), 0.0);
        assert_eq!(shake(0.66, 1.0), 0.0);
        // heavier: more; on the beat: more than between two beats
        assert!(shake(0.8, 1.0) > 0.3 && shake(0.95, 1.0) > shake(0.8, 1.0));
        assert!(shake(0.95, 1.0) > 0.95 && shake(0.95, 0.0) < 0.35 && shake(0.95, 0.0) > 0.2);
        // the dice: between 0 and 1, the same for the same number, not the same for its neighbours
        let d: Vec<f32> = (0..200).map(dice).collect();
        assert!(d.iter().all(|v| (0.0..1.0).contains(v)) && dice(7) == dice(7));
        let mean = d.iter().sum::<f32>() / 200.0;
        assert!((0.4..0.6).contains(&mean) && d.windows(2).filter(|p| (p[0] - p[1]).abs() > 0.05).count() > 150);
    }

    #[test]
    fn the_shake_follows_its_setting() {
        // off: never, whatever the bass
        for b in [0.0, 0.5, 0.8, 0.95, 1.0] {
            assert_eq!(shake_of(b, 1.0, 0), 0.0);
        }
        assert!(shake_level(0).is_none());
        // a level from before this setting (or out of range): normal
        assert_eq!(shake_level(7), shake_level(2));
        // from soft to strong: it starts with less bass, it is never weaker, and the letters go further
        let (soft, normal, strong) = (shake_level(1).unwrap(), shake_level(2).unwrap(), shake_level(3).unwrap());
        assert!(soft.0 > normal.0 && normal.0 > strong.0);
        assert!(soft.2 < normal.2 && normal.2 < strong.2);
        for i in 0..=100 {
            let b = i as f32 / 100.0;
            for beat in [0.0, 0.5, 1.0] {
                let (s, n, t) = (shake_of(b, beat, 1), shake_of(b, beat, 2), shake_of(b, beat, 3));
                assert!((0.0..=1.0).contains(&s) && s <= n && n <= t, "{b} {beat}: {s} {n} {t}");
            }
        }
        // a bass a little heavy: only strong; a very heavy one: every level, soft the least
        assert!(shake_of(0.62, 1.0, 3) > 0.0 && shake_of(0.62, 1.0, 2) == 0.0 && shake_of(0.62, 1.0, 1) == 0.0);
        assert!(shake_of(0.7, 1.0, 2) > 0.0 && shake_of(0.7, 1.0, 1) == 0.0);
        assert!(shake_of(0.9, 1.0, 1) > 0.0 && shake_of(0.9, 1.0, 1) < shake_of(0.9, 1.0, 2));
        // full on a full bass and a beat, at every level that shakes
        for l in 1..=3 {
            assert!((shake_of(1.0, 1.0, l) - 1.0).abs() < 1e-6, "{l}");
        }
    }

    #[test]
    fn a_word_lands() {
        assert!(land(0.0).abs() < 1e-6 && (land(1.0) - 1.0).abs() < 1e-6);
        // a little too far on the way, never backwards at the start
        assert!((0..=100).map(|i| land(i as f32 / 100.0)).fold(0.0f32, f32::max) > 1.05);
        assert!(land(0.1) > 0.0 && land(2.0) == 1.0 && land(-1.0).abs() < 1e-6);
    }

    #[test]
    fn rows_of_words() {
        // three words of 100 with 20 between: two fit in 230, the third goes down
        let (at, wide) = rows(&[100.0, 100.0, 100.0], 20.0, 230.0);
        assert_eq!(at, [(0, 0.0), (0, 120.0), (1, 0.0)]);
        assert_eq!(wide, [220.0, 100.0]);
        // a word wider than the row still gets one, alone
        let (at, wide) = rows(&[300.0, 50.0], 20.0, 230.0);
        assert_eq!((at, wide), (vec![(0, 0.0), (1, 0.0)], vec![300.0, 50.0]));
        assert_eq!(rows(&[], 20.0, 230.0), (vec![], vec![0.0]));
    }
}
