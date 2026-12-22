//! The lyrics on screen: the line sung in full light, the source and the timing under them, and the dialog to choose
//! among what was found.

use super::{App, Hit, Menu, MenuAct, Modal, draw, with_app};
use crate::{
    i18n::{fill, tr},
    library::{Track, clock},
    lyrics::{self, Found, Why},
    romanize,
    translate::{self, Outcome},
};
use plume_ui::{
    Align, Btn, Canvas, Color, Cx, Font, Pt, Rect, St, icons,
    parts::{BTN_H, BTN_SMALL_H},
    rect,
};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::Win32::Graphics::{
    Direct2D::{
        Common::{D2D_RECT_F, D2D1_GRADIENT_STOP},
        D2D1_ANTIALIAS_MODE_ALIASED, D2D1_DRAW_TEXT_OPTIONS, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, ID2D1Brush,
    },
    DirectWrite::{DWRITE_HIT_TEST_METRICS, IDWriteTextLayout},
};
use windows_numerics::Vector2;

/// How much one click shifts the timing, in seconds.
const STEP: f64 = 0.25;
const ROW: f32 = 74.0;

/// The heights of the lines, for a song, a size and a width.
pub struct Layout {
    key: (u64, u32, u32),
    ys: Vec<f32>,
    /// Per line, where its reading in Latin letters and its translation start under it (0: none).
    subs: Vec<[f32; 2]>,
    total: f32,
}

/// The lyrics of a song beside the current one (fetched ahead for the next song; during a crossfade, the other song's
/// words on screen with the current one's): the same parts as the current song's in `App`.
#[derive(Default)]
pub struct Side {
    pub lyrics: Option<(String, lyrics::Answer)>,
    pub loading: Option<String>,
    pub layout: Option<Layout>,
    pub y: f32,
    pub at: Option<Instant>,
    pub manual: Option<Instant>,
}

impl Side {
    /// Its words are this song's (there, or on their way).
    pub fn holds(&self, key: &str) -> bool {
        self.lyrics.as_ref().is_some_and(|(k, _)| k == key) || self.loading.as_deref() == Some(key)
    }
}

/// The lyrics of one song translated, or on their way.
pub struct Translated {
    pub key: String,
    /// Which lyrics (`translate::text_key`): others chosen for the song are not these.
    pub text: u64,
    pub lang: &'static str,
    pub state: TrState,
}

#[derive(Debug)]
pub enum TrState {
    Loading,
    Shown(Vec<String>),
    /// Something to say instead (already in the language, the limit, a failure).
    Note(Outcome),
}

/// The line being sung, laid out once (not at every image): its words and where each one sits.
struct SungLine {
    key: (u64, u64, usize, u32, u32),
    layout: IDWriteTextLayout,
    words: Vec<lyrics::Word>,
    /// Per word: left, top, right, bottom in the layout.
    boxes: Vec<[f32; 4]>,
}

/// The readings of some lyrics: which ones (`translate::text_key`), and their lines in Latin letters (None: none).
type Readings = (u64, Option<Rc<Vec<String>>>);

thread_local! {
    /// (the two songs of a crossfade each have theirs)
    static SUNG: RefCell<Vec<SungLine>> = const { RefCell::new(Vec::new()) };
    /// The readings in Latin letters of the last lyrics asked (`translate::text_key`), worked out once (the last two:
    /// a crossfade shows two songs' lyrics).
    static READINGS: RefCell<Vec<Readings>> = const { RefCell::new(Vec::new()) };
}

/// The lines of these lyrics in Latin letters (None: nothing in them to read so).
fn readings_of(l: &lyrics::Lyrics) -> Option<Rc<Vec<String>>> {
    let lines = texts(l);
    let key = translate::text_key(&lines);
    READINGS.with(|r| {
        let mut r = r.borrow_mut();
        if let Some(i) = r.iter().position(|(k, _)| *k == key) {
            return r[i].1.clone();
        }
        let made = romanize::readings(&lines).map(Rc::new);
        r.push((key, made.clone()));
        if r.len() > 2 {
            r.remove(0);
        }
        made
    })
}

/// The (UTF-16) start and length of each word of `text`, as `split_whitespace` cuts them.
pub fn word_ranges(text: &str) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut at = 0u32;
    let mut open: Option<u32> = None;
    for ch in text.chars() {
        let n = ch.len_utf16() as u32;
        if ch.is_whitespace() {
            if let Some(s) = open.take() {
                out.push((s, at - s));
            }
        } else if open.is_none() {
            open = Some(at);
        }
        at += n;
    }
    if let Some(s) = open {
        out.push((s, at - s));
    }
    out
}

/// Where the fill of a line stops on each row of its words: (top, bottom, left, right), the word sung `k` being
/// `frac` filled. A word wrapped alone on its row starts the row.
fn fill_rows(boxes: &[[f32; 4]], k: usize, frac: f32) -> Vec<[f32; 4]> {
    let mut rows: Vec<[f32; 4]> = Vec::new();
    for (j, b) in boxes.iter().enumerate().take(k + 1) {
        let right = if j < k { b[2] } else { b[0] + (b[2] - b[0]) * frac };
        match rows.last_mut() {
            Some(r) if (r[0] - b[1]).abs() < 1.0 => r[3] = right,
            _ => rows.push([b[1], b[3], b[0], right]),
        }
    }
    rows
}

/// Lays out line `i` and measures where its words sit (once per line, size and width).
fn sung_line(c: &mut Canvas, l: &lyrics::Lyrics, i: usize, text: &str, size: f32, w: f32, key: (u64, u64, usize, u32, u32)) -> Option<SungLine> {
    let words = l.words_of(i);
    let ranges = word_ranges(text);
    if words.is_empty() || ranges.len() != words.len() {
        return None;
    }
    let f = draw::format(c, size, 800, Align::Left, true)?;
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        let layout = c.gfx.dw.CreateTextLayout(&wide, &f, w.max(1.0), 10_000.0).ok()?;
        let mut boxes = Vec::with_capacity(ranges.len());
        for (start, len) in ranges {
            let mut m = [DWRITE_HIT_TEST_METRICS::default(); 4];
            let mut n = 0u32;
            layout.HitTestTextRange(start, len, 0.0, 0.0, Some(&mut m), &mut n).ok()?;
            // a word longer than the width breaks over rows: its last row
            let r = m[(n.max(1) as usize - 1).min(3)];
            boxes.push([r.left, r.top, r.left + r.width, r.top + r.height]);
        }
        Some(SungLine { key, layout, words, boxes })
    }
}

/// The text of each line, as the translation keys and sends them.
fn texts(l: &lyrics::Lyrics) -> Vec<String> {
    l.lines.iter().map(|x| x.1.clone()).collect()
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

    /// Every tick: when the words of the song are on screen (the lyrics' panel, the overlay over games, the stage) and
    /// nothing timed them yet, their times are looked for, once per song, on a thread of their own (a minute at
    /// most); the words are spread over their line meanwhile. Nothing is fetched for lyrics nobody looks at.
    pub fn words_tick(&mut self) {
        let shown = if self.now_open { self.now_panel } else { self.panel } == Some(super::Panel::Lyrics);
        if self.hidden && !self.overlay.as_ref().is_some_and(|o| o.on) {
            return;
        }
        if !(shown || self.staged() || self.overlay.as_ref().is_some_and(|o| o.on)) {
            return;
        }
        let Some((key, a)) = &self.lyrics else { return };
        let Some(ly) = a.lyrics.as_ref().filter(|ly| ly.synced && ly.words.is_empty()) else { return };
        if self.words_asked.as_deref() == Some(key.as_str()) {
            return;
        }
        let Some(t) = self.lib.tracks.get(key).cloned() else { return };
        self.words_asked = Some(key.clone());
        let (ly, sender) = (ly.clone(), self.win.sender());
        std::thread::spawn(move || {
            let Some(w) = lyrics::heard_words(&t, &ly) else { return };
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h)
                    && let Some((k, a)) = &mut app.lyrics
                    && *k == t.key
                    && let Some(cur) = a.lyrics.as_mut()
                    && cur.lines == ly.lines
                {
                    cur.with_heard(w);
                    app.lyr_gen += 1;
                    cx.repaint();
                }
            });
        });
    }

    /// Looks for the lyrics of a song (`again`: even if they were searched for recently).
    pub fn load_lyrics(&mut self, t: &Track, again: bool) {
        if !again && (self.lyrics.as_ref().is_some_and(|(k, _)| *k == t.key) || self.lyrics_loading.as_deref() == Some(t.key.as_str())) {
            return;
        }
        // fetched ahead (the next song, near the end of this one): there at once, no "Looking for lyrics" between
        if !again && self.xf.is_none() && self.lyr_other.holds(&t.key) {
            self.swap_words();
            self.lyr_other = Default::default();
            self.lyric_y = 0.0;
            self.lyr_gen += 1;
            return;
        }
        self.lyrics = None;
        self.lyrics_loading = Some(t.key.clone());
        self.fetch_words(t, again);
    }

    /// The next song's words, fetched while this one ends (before a crossfade, or to be there at once after it).
    pub fn words_ahead(&mut self) {
        if self.xf.is_some() || self.in_jam() || !self.near_end(20.0) {
            return;
        }
        let Some((_, key)) = self.prepared.clone() else { return };
        if self.lyr_other.holds(&key) || self.lyrics.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        if let Some(t) = self.lib.tracks.get(&key).cloned() {
            self.fetch_other_words(&t);
        }
    }

    /// Fetches a song's words for the other side (the next song, or the coming one of a crossfade).
    pub fn fetch_other_words(&mut self, t: &Track) {
        self.lyr_other = Side { loading: Some(t.key.clone()), ..Default::default() };
        self.fetch_words(t, false);
    }

    /// Looks for a song's words on a thread: they go to whichever side waits for that song when they come.
    fn fetch_words(&mut self, t: &Track, again: bool) {
        let t = t.clone();
        let sender = self.win.sender();
        self.pool.run(move || {
            let mut l = lyrics::find(&t, again);
            // word times kept from an earlier search: at once (one small file). Looking for new ones costs several
            // runs of yt-dlp: only when the words are on screen (`words_tick`)
            if let Some(ly) = l.lyrics.as_mut().filter(|ly| ly.synced && ly.words.is_empty())
                && let Some(w) = lyrics::kept_words(&t, ly)
            {
                ly.with_heard(w);
            }
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                if app.lyrics_loading.as_deref() == Some(t.key.as_str()) {
                    app.lyrics_loading = None;
                    app.lyrics = Some((t.key.clone(), l));
                    app.lyr_gen += 1;
                    app.lyr_manual = None;
                    cx.repaint();
                } else if app.lyr_other.loading.as_deref() == Some(t.key.as_str()) {
                    let o = &mut app.lyr_other;
                    o.loading = None;
                    o.lyrics = Some((t.key.clone(), l));
                    o.layout = None;
                    cx.repaint();
                }
            });
        });
    }

    pub(super) fn reload_lyrics(&mut self, again: bool) {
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
            "translate" => self.translate_lyrics(&t),
            "latin" => {
                self.set.lyrics_latin = !self.set.lyrics_latin;
                self.set.save();
                self.lyr_gen += 1;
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
        if self.lyrics.as_ref().is_some_and(|(_, a)| a.lyrics.is_some()) {
            let label = if self.translation_on() { tr("Hide the translation") } else { tr("Translate the lyrics") };
            items.push((label.into(), MenuAct::Lyrics("translate")));
        }
        if self.readings_offered() {
            let label = if self.set.lyrics_latin { tr("Hide the Latin letters") } else { tr("Show in Latin letters") };
            items.push((label.into(), MenuAct::Lyrics("latin")));
        }
        items.push((tr("No lyrics for this song").into(), MenuAct::Lyrics("hide")));
        let on = self.overlay.as_ref().is_some_and(|o| o.on);
        items.push(((if on { tr("Hide the lyrics over games") } else { tr("Lyrics over games (Ctrl+Shift+L)") }).into(), MenuAct::Lyrics("overlay")));
        self.menu = Some(Menu { x: p.x - 180.0, y: p.y, items });
        cx.repaint();
    }

    // ───────────────────────── in Latin letters ─────────────────────────

    /// The lyrics on screen are in a script read in Latin letters here (the button is offered).
    fn readings_offered(&self) -> bool {
        self.lyrics.as_ref().and_then(|(_, a)| a.lyrics.as_ref()).and_then(readings_of).is_some()
    }

    /// The readings shown under the lines: asked for, and these lyrics have some.
    fn readings_shown(&self, l: &lyrics::Lyrics) -> Option<Rc<Vec<String>>> {
        if self.set.lyrics_latin { readings_of(l).filter(|r| r.len() == l.lines.len()) } else { None }
    }

    /// For the tests: the readings of the lyrics on screen, and how many lines show one (and both sub-lines).
    #[cfg(feature = "test-hook")]
    pub fn latin_state(&self) -> serde_json::Value {
        let l = self.lyrics.as_ref().and_then(|(_, a)| a.lyrics.as_ref());
        let lay = self.lyr_layout.as_ref();
        serde_json::json!({
            "offered": self.readings_offered(),
            "on": self.set.lyrics_latin,
            "lines": l.and_then(readings_of).map(|r| r.as_ref().clone()),
            "subs": lay.map(|l| l.subs.iter().filter(|s| s[0] > 0.0).count()),
            "both": lay.map(|l| l.subs.iter().filter(|s| s[0] > 0.0 && s[1] > s[0]).count()),
        })
    }

    // ───────────────────────── translating them ─────────────────────────

    /// The translation of the lyrics on screen, when it is for them.
    fn translation(&self) -> Option<&Translated> {
        let (k, a) = self.lyrics.as_ref()?;
        let l = a.lyrics.as_ref()?;
        self.translated.as_ref().filter(|x| x.key == *k && x.lang == translate::target() && x.text == translate::text_key(&texts(l)))
    }

    /// The translation is shown or on its way (the button then hides it).
    fn translation_on(&self) -> bool {
        self.translation().is_some_and(|t| !matches!(t.state, TrState::Note(_)))
    }

    /// "Translate": the lines translated under them, from what was kept or asked now on a thread of its own; again:
    /// hidden. Nothing goes online before this click.
    fn translate_lyrics(&mut self, t: &Track) {
        if self.translation_on() {
            self.translated = None;
            self.lyr_gen += 1;
            return;
        }
        let Some(lines) = self.lyrics.as_ref().filter(|(k, _)| *k == t.key).and_then(|(_, a)| a.lyrics.as_ref()).map(texts) else { return };
        let (lang, text) = (translate::target(), translate::text_key(&lines));
        self.translated = Some(Translated { key: t.key.clone(), text, lang, state: TrState::Loading });
        self.lyr_gen += 1;
        let (key, song, sender) = (self.set.deepl_key.clone(), t.key.clone(), self.win.sender());
        std::thread::spawn(move || {
            let out = translate::translate(&lines, lang, &key);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h)
                    && let Some(x) = app.translated.as_mut().filter(|x| x.key == song && x.text == text && matches!(x.state, TrState::Loading))
                {
                    x.state = match out {
                        Outcome::Lines(l) => TrState::Shown(l),
                        o => TrState::Note(o),
                    };
                    app.lyr_gen += 1;
                    cx.repaint();
                }
            });
        });
    }

    /// The sentence under the lyrics instead of their source, when the translation has something to say.
    fn translation_note(&self) -> Option<String> {
        let x = self.translation()?;
        Some(match &x.state {
            TrState::Loading => tr("Translating…").into(),
            TrState::Shown(_) => return None,
            TrState::Note(Outcome::Same) => match x.lang {
                "fr" => tr("These lyrics are already in French.").into(),
                "en" => tr("These lyrics are already in English.").into(),
                "ja" => tr("These lyrics are already in Japanese.").into(),
                "zh" => tr("These lyrics are already in Chinese.").into(),
                _ => tr("These lyrics are already in your language.").into(),
            },
            TrState::Note(Outcome::Limit { daily: true }) => {
                tr("Today's free translations are used up. Try again tomorrow, or add a DeepL key in Settings.").into()
            }
            TrState::Note(Outcome::Limit { daily: false }) => {
                tr("Your DeepL key has no characters left this month. Remove it in Settings to use the free service.").into()
            }
            TrState::Note(Outcome::BadKey) => tr("DeepL refused the key. Check it in Settings.").into(),
            TrState::Note(_) => tr("Could not translate. Check your connection and try again.").into(),
        })
    }

    /// For the tests: the translation of the lyrics on screen, and the sentence shown.
    #[cfg(feature = "test-hook")]
    pub fn translation_state(&self) -> serde_json::Value {
        let x = self.translation();
        serde_json::json!({
            "on": self.translation_on(),
            "lang": x.map(|x| x.lang),
            "state": x.map(|x| match &x.state {
                TrState::Loading => "loading".to_string(),
                TrState::Shown(_) => "shown".to_string(),
                TrState::Note(o) => format!("{o:?}"),
            }),
            "lines": x.and_then(|x| if let TrState::Shown(v) = &x.state { Some(v.clone()) } else { None }),
            "note": self.translation_note(),
            "subs": self.lyr_layout.as_ref().map(|l| l.subs.iter().filter(|s| s[1] > 0.0).count()),
        })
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
        // (the song the list was asked for: another one may play by now)
        let Some((t, f)) = self.others.as_ref().and_then(|o| Some((self.lib.tracks.get(&o.key)?.clone(), o.list.get(i)?.clone()))) else { return };
        lyrics::choose(&t, &f);
        self.others = None;
        self.close_modal(cx);
        if self.current().is_some_and(|c| c.key == t.key) {
            self.reload_lyrics(false);
        }
        self.say(fill(tr("Lyrics from {s}"), &[&f.source]), cx);
    }

    /// The wheel over the lyrics.
    pub fn scroll_lyrics(&mut self, dy: f32) {
        let max = self.lyr_layout.as_ref().map(|l| (l.total - self.lyr_rect.h * 0.5).max(0.0)).unwrap_or(0.0);
        self.lyric_y = (self.lyric_y - dy * 90.0).clamp(0.0, max);
        self.lyr_manual = Some(Instant::now());
    }

    /// The keys on a line of the lyrics (Tab goes there): up and down, the line before and after; Enter plays from it.
    pub fn lyrics_key(&mut self, vk: u16, cx: &mut Cx) -> bool {
        let Some(at) = self.lyr_sel else { return false };
        let Some(l) = self.lyrics.as_ref().and_then(|(_, a)| a.lyrics.as_ref()) else { return false };
        let to = match vk {
            0x0D => {
                self.act(Hit::LyricLine(at), Pt { x: 0.0, y: 0.0 }, cx);
                return true;
            }
            0x28 => (at + 1..l.lines.len()).find(|i| !l.lines[*i].1.is_empty()),
            0x26 => (0..at).rev().find(|i| !l.lines[*i].1.is_empty()),
            _ => return false,
        };
        if let Some(i) = to {
            self.lyr_sel = Some(i);
            // (in view, and not carried away by the song for a while)
            self.lyr_manual = Some(Instant::now());
            if let Some(top) = self.lyr_layout.as_ref().and_then(|y| y.ys.get(i)) {
                self.lyric_y = (top - self.lyr_rect.h * 0.33).max(0.0);
            }
        }
        cx.repaint();
        true
    }

    // ───────────────────────── on screen ─────────────────────────

    /// The song's time now, between two news of the sound (they come in blocks): the fill of the words moves at every
    /// image, not by steps.
    pub fn heard_at(&self) -> f64 {
        if let Some((_, at)) = &self.words_for {
            return *at;
        }
        let s = self.engine.status();
        // (just after a hand-over the engine's report may still be of the song before, for a moment)
        if s.id.is_some() && s.id != self.cur.as_ref().map(|c| c.0) && self.st.at.is_some_and(|at| at.elapsed().as_secs_f64() < 0.5) {
            return self.st.pos + self.st.at.map_or(0.0, |at| if self.st.playing { at.elapsed().as_secs_f64() } else { 0.0 });
        }
        match s.at {
            Some(at) if s.playing && !s.buffering => s.pos + at.elapsed().as_secs_f64().min(0.25),
            _ => s.pos,
        }
    }

    /// The line being sung, filled word by word: the words sung in `lit`, the one being sung filling, the rest in
    /// `unlit`. Its layout and its words are measured once per line.
    #[allow(clippy::too_many_arguments)]
    fn paint_sung(&self, c: &mut Canvas, l: &lyrics::Lyrics, i: usize, q: Rect, size: f32, lit: Color, unlit: Color) {
        let text = l.lines.get(i).map(|x| x.1.as_str()).unwrap_or("");
        let song = self.words_track().map(|t| song_tag(&t.key)).unwrap_or(0);
        let key = (song, self.lyr_gen, i, (size * 4.0) as u32, q.w as u32);
        SUNG.with(|s| {
            let mut s = s.borrow_mut();
            if !s.iter().any(|x| x.key == key) {
                // (this song's line replaces its own older one, the other song's stays)
                s.retain(|x| x.key.0 != song);
                if let Some(made) = sung_line(c, l, i, text, size, q.w, key) {
                    s.push(made);
                }
                if s.len() > 2 {
                    s.remove(0);
                }
            }
            let Some(sl) = s.iter().find(|x| x.key == key) else {
                draw::text_wrap(c, if text.is_empty() { "♪" } else { text }, q, size, 800, lit, Align::Left, true);
                return;
            };
            let t = self.heard_at() + l.shift;
            let at = sl.words.iter().rposition(|w| w.start <= t).map(|k| {
                let w = &sl.words[k];
                (k, (((t - w.start) / (w.end - w.start).max(0.01)) as f32).clamp(0.0, 1.0))
            });
            let rt = c.target();
            let opts = D2D1_DRAW_TEXT_OPTIONS(4);
            let origin = Vector2 { X: q.x, Y: q.y };
            unsafe {
                let Ok(b) = rt.CreateSolidColorBrush(&draw::col(unlit), None) else { return };
                rt.DrawTextLayout(origin, &sl.layout, &b, opts);
                let Some((k, frac)) = at else { return };
                let rows = fill_rows(&sl.boxes, k.min(sl.boxes.len().saturating_sub(1)), frac);
                let last = rows.len().saturating_sub(1);
                let soft = (size * 0.6).max(8.0);
                for (r, row) in rows.iter().enumerate() {
                    let (top, bottom, left, right) = (q.y + row[0], q.y + row[1], q.x + row[2] - 4.0, q.x + row[3]);
                    let feather = if r == last && frac < 1.0 { soft } else { 0.0 };
                    let brush: Option<ID2D1Brush> = if feather > 0.0 {
                        // the word being sung: lit up to where it is, fading over a few pixels
                        let stops = [
                            D2D1_GRADIENT_STOP { position: 0.0, color: draw::col(lit) },
                            D2D1_GRADIENT_STOP { position: 1.0, color: draw::col(lit.fade(0.0)) },
                        ];
                        rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok().and_then(|coll| {
                            let p = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                                startPoint: Vector2 { X: right - feather * 0.5, Y: 0.0 },
                                endPoint: Vector2 { X: right + feather * 0.5, Y: 0.0 },
                            };
                            rt.CreateLinearGradientBrush(&p, None, &coll).ok().map(|g| g.into())
                        })
                    } else {
                        rt.CreateSolidColorBrush(&draw::col(lit), None).ok().map(|b| b.into())
                    };
                    let Some(brush) = brush else { continue };
                    let clip = D2D_RECT_F { left, top, right: right + feather * 0.5, bottom };
                    rt.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
                    rt.DrawTextLayout(origin, &sl.layout, &brush, opts);
                    rt.PopAxisAlignedClip();
                }
            }
        });
    }

    /// "LRCLIB", "a .lrc file next to the song"…
    fn source_label(s: &str) -> String {
        match s {
            "file" => tr("a .lrc file next to the song").into(),
            "tag" => tr("the song's own tag").into(),
            s => s.into(),
        }
    }

    /// The lyrics; during a crossfade, the other song's under or over them, each as much as its sound is heard.
    pub fn paint_lyrics(&mut self, c: &mut Canvas, r: Rect, big: bool) {
        let Some((main, other, key, clock)) = self.cross_words() else {
            #[cfg(feature = "test-hook")]
            self.xf_note(5, if self.words_lines(false) { 1.0 } else { 0.0 });
            self.paint_lyrics_of(c, r, big);
            return;
        };
        #[cfg(feature = "test-hook")]
        self.xf_note(5, main as f64 * self.words_lines(false) as u8 as f64 + other as f64 * self.words_lines(true) as u8 as f64);
        // (the other song's buttons answer nothing: they are not the current song's)
        // (they also pass each other a little, like one list going on: the song going's lines up and away, the
        // coming one's up from below; fewer animations: nothing travels)
        let reach = if self.reduced() { 0.0 } else { r.h * 0.5 };
        let landed = self.xf.as_ref().is_some_and(|x| x.landed);
        let gone = if landed { other } else { main };
        let (dy_main, dy_other) = if landed { (reach * gone, -reach * (1.0 - gone)) } else { (-reach * (1.0 - gone), reach * gone) };
        // (the song going's lines still to come will not be sung: they leave first, room for the coming ones)
        let (rest_main, rest_other) = if landed { (1.0, gone) } else { (gone, 1.0) };
        let hits = std::mem::take(&mut self.hits);
        self.swap_words();
        self.words_for = Some((key, clock));
        (self.lyr_dy, self.lyr_rest) = (dy_other, rest_other);
        draw::layer(c, r, other, |c| self.paint_lyrics_of(c, r, big));
        self.words_for = None;
        self.swap_words();
        self.hits = hits;
        (self.lyr_dy, self.lyr_rest) = (dy_main, rest_main);
        draw::layer(c, r, main, |c| self.paint_lyrics_of(c, r, big));
        (self.lyr_dy, self.lyr_rest) = (0.0, 1.0);
    }

    /// For the tests: the current song's lyrics (or the other's) have lines to show.
    #[cfg(feature = "test-hook")]
    fn words_lines(&self, other: bool) -> bool {
        let l = if other { &self.lyr_other.lyrics } else { &self.lyrics };
        l.as_ref().and_then(|(_, a)| a.lyrics.as_ref()).is_some_and(|l| !l.lines.is_empty())
    }

    /// The two songs' words trade places (the other song's are drawn, or the engine handed over to it).
    pub fn swap_words(&mut self) {
        let o = &mut self.lyr_other;
        std::mem::swap(&mut self.lyrics, &mut o.lyrics);
        std::mem::swap(&mut self.lyrics_loading, &mut o.loading);
        std::mem::swap(&mut self.lyr_layout, &mut o.layout);
        std::mem::swap(&mut self.lyric_y, &mut o.y);
        std::mem::swap(&mut self.lyr_manual, &mut o.manual);
        let at = o.at.replace(self.lyr_at).unwrap_or_else(Instant::now);
        self.lyr_at = at;
    }

    /// The song whose words are drawn: the current one, or the other one of a crossfade.
    pub fn words_track(&self) -> Option<&Track> {
        match &self.words_for {
            Some((k, _)) => self.lib.tracks.get(k),
            None => self.current(),
        }
    }

    /// Where that song is (seconds).
    pub fn words_clock(&self) -> f64 {
        self.words_for.as_ref().map_or(self.st.pos, |w| w.1)
    }

    fn paint_lyrics_of(&mut self, c: &mut Canvas, r: Rect, big: bool) {
        let p = self.pal.clone();
        let white = Color::hex(0xffffff);
        let (ink, dim) = if big { (white, white.fade(0.52)) } else { (p.t1, p.t3) };
        let Some(t) = self.words_track().cloned() else { return };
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
                let bw = c.btn_w(&Btn::new(label)).min(r.w - 40.0);
                self.pill(c, rect(r.x + 20.0, y, bw, BTN_H), label, false, Hit::Lyrics(act));
                y += BTN_H + 8.0;
            }
            return;
        };
        // the words
        let foot = if big { 48.0 } else { 78.0 };
        let body = rect(r.x, r.y, r.w, r.h - foot);
        self.lyr_rect = body;
        // (the side panel is narrow: smaller there, so that most lines hold on one row)
        let size = [if big { 26.0 } else { 16.0 }, if big { 32.0 } else { 18.5 }, if big { 40.0 } else { 23.0 }][self.set.lyrics_size.min(2) as usize];
        let x = r.x + 20.0;
        let w = r.w - 40.0;
        let gap = size * 0.55;
        // the translation, smaller and dimmer under each line
        let subs = match self.translation().map(|x| &x.state) {
            Some(TrState::Shown(v)) if v.len() == l.lines.len() => v.clone(),
            _ => Vec::new(),
        };
        let sub_size = (size * 0.62f32).max(12.0);
        // and before it, the reading in Latin letters
        let reads = self.readings_shown(&l);
        let read = |i: usize| reads.as_ref().and_then(|r| r.get(i)).filter(|s| !s.is_empty());
        // the heights, measured once
        let key = (self.lyr_gen, (size * 4.0) as u32, w as u32);
        if self.lyr_layout.as_ref().is_none_or(|y| y.key != key) {
            let mut ys = Vec::with_capacity(l.lines.len());
            let mut sub_ys = Vec::with_capacity(l.lines.len());
            let mut y = 0.0;
            for (i, (_, line)) in l.lines.iter().enumerate() {
                ys.push(y);
                let text = if line.is_empty() { "♪" } else { line.as_str() };
                let mut at = draw::text_wrap(c, text, rect(x, 0.0, w, 0.0), size, 800, ink, Align::Left, false);
                let mut s = [0.0f32; 2];
                if let Some(rd) = read(i) {
                    at += size * 0.12;
                    s[0] = at;
                    at += draw::text_wrap(c, rd, rect(x, 0.0, w, 0.0), sub_size, 500, ink, Align::Left, false);
                }
                if let Some(sub) = subs.get(i).filter(|s| !s.is_empty()) {
                    at += if s[0] > 0.0 { size * 0.06 } else { size * 0.12 };
                    s[1] = at;
                    at += draw::text_wrap(c, sub, rect(x, 0.0, w, 0.0), sub_size, 500, ink, Align::Left, false);
                }
                sub_ys.push(s);
                y += at + gap;
            }
            self.lyr_layout = Some(Layout { key, ys, subs: sub_ys, total: y });
        }
        let Some(lay) = self.lyr_layout.take() else { return };
        // a little ahead: the line lights up as it is sung
        let current = l.current(self.words_clock() + 0.25);
        // the wheel was used: no following for a while
        let manual = self.lyr_manual.is_some_and(|t| !l.synced || t.elapsed() < Duration::from_secs(5));
        if l.synced && !manual {
            let target = current.and_then(|i| lay.ys.get(i)).map(|y| (y - body.h * 0.33).max(0.0)).unwrap_or(0.0);
            let dt = self.lyr_at.elapsed().as_secs_f32().min(0.1);
            let k = if self.reduced() { 1.0 } else { 1.0 - (-dt / 0.11).exp() };
            self.lyric_y += (target - self.lyric_y) * k;
        }
        self.lyr_at = Instant::now();
        let in_view = |i: usize| lay.ys.get(i).is_some_and(|y| *y >= self.lyric_y - 10.0 && *y < self.lyric_y + body.h - size * 2.0);
        let sung = |i: &usize| in_view(*i) && l.lines.get(*i).is_some_and(|x| !x.1.is_empty());
        let stop = self.lyr_sel.filter(sung).or(current.filter(sung)).or_else(|| (0..l.lines.len()).find(|i| sung(i)));
        // (with the glass: the line sung glows through it)
        let glow = if big { self.cover_colors()[0].mix(white, 0.5) } else { p.accent };
        c.clip(body);
        for (i, (_, line)) in l.lines.iter().enumerate() {
            let Some(top) = lay.ys.get(i).copied() else { break };
            let ly = body.y + 10.0 + top - self.lyric_y + self.lyr_dy;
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
                _ => dim.fade(if l.synced { self.lyr_rest } else { 1.0 }),
            };
            let text = if line.is_empty() { "♪" } else { line.as_str() };
            let sub_at = lay.subs.get(i).copied().unwrap_or([0.0; 2]);
            // the line itself, without what is under it
            let first = if sub_at[0] > 0.0 { sub_at[0] } else { sub_at[1] };
            let own = if first > 0.0 { first - size * 0.12 } else { lh - gap };
            if l.synced && current == Some(i) && self.set.glass && self.words_for.is_none() {
                self.line_glow(c, i, rect(x, ly, w, own), glow);
                // and the words themselves shine a little around their edges
                for (dx, dy) in [(-1.5, 0.0), (1.5, 0.0), (0.0, -1.5), (0.0, 1.5)] {
                    draw::text_wrap(c, text, rect(x + dx, ly + dy, w, lh), size, 800, glow.fade(0.22), Align::Left, true);
                }
            }
            if l.synced && current == Some(i) && !line.is_empty() {
                // word by word, like a karaoke
                let unlit = if big { white.fade(0.6) } else { p.t2.fade(0.8) };
                self.paint_sung(c, &l, i, rect(x, ly, w, lh), size, ink, unlit);
            } else {
                draw::text_wrap(c, text, rect(x, ly, w, lh), size, 800, col, Align::Left, true);
            }
            let sub_col = col.fade(if active { 0.62 } else { 0.7 });
            if sub_at[0] > 0.0
                && let Some(rd) = read(i)
            {
                draw::text_wrap(c, rd, rect(x, ly + sub_at[0], w, lh - sub_at[0]), sub_size, 500, sub_col, Align::Left, true);
            }
            if sub_at[1] > 0.0
                && let Some(sub) = subs.get(i)
            {
                draw::text_wrap(c, sub, rect(x, ly + sub_at[1], w, lh - sub_at[1]), sub_size, 500, sub_col, Align::Left, true);
            }
            if l.synced {
                let hit = Hit::LyricLine(i);
                let row = rect(x, ly, w, lh - gap * 0.5).intersect(&body);
                // (a line pressed plays from there; Tab stops once: on the line picked with the arrows, the one sung, or
                // the first one shown)
                if !line.is_empty() && self.words_for.is_none() && !row.is_empty() {
                    c.list_row(row.inset_xy(-8.0, -2.0), line, self.st(&hit), stop == Some(i), &hit);
                }
                self.hits.add(row, hit);
            }
        }
        c.unclip();
        self.lyr_layout = Some(lay);
        // where they come from, and their timing
        let soft = if big { white.fade(0.6) } else { p.t3 };
        let note = self.translation_note();
        let mut label = fill(tr("Lyrics from {s}"), &[&Self::source_label(&l.source)]);
        if let Some(n) = &note {
            label = n.clone();
        } else if !l.synced {
            label.push_str(" · ");
            label.push_str(tr("not timed"));
        } else if l.shift != 0.0 {
            let s = format!("{}", l.shift.abs());
            label.push_str(" · ");
            label.push_str(&fill(if l.shift > 0.0 { tr("{n} s earlier") } else { tr("{n} s later") }, &[&s]));
        }
        let more = rect(r.right() - 48.0, r.bottom() - 38.0, 32.0, 32.0);
        self.icon_btn(c, &icons::MORE, more, Hit::LyricsMore, false);
        let mut right = more.x - 6.0;
        let translate = if self.translation_on() { tr("Original") } else { tr("Translate") };
        let mut buttons = vec![(translate, "translate")];
        // the reading in Latin letters, only for lyrics in a script read so
        if self.readings_offered() {
            buttons.push((tr("Latin letters"), "latin"));
        }
        if l.synced {
            buttons.splice(0..0, [(tr("Later"), "later"), (tr("Earlier"), "earlier")]);
        }
        for (text, act) in buttons {
            let bw = c.btn_w(&Btn::new(text)) - 8.0;
            // a narrow panel in a long language: what does not fit stays in the "…" menu (translate, Latin letters)
            // rather than going out of the panel
            if right - bw < x.min(r.x + 12.0) && act != "later" && act != "earlier" {
                continue;
            }
            right -= bw;
            let on = act == "latin" && self.set.lyrics_latin;
            c.btn(rect(right, r.bottom() - 36.0, bw, BTN_SMALL_H), &Btn::new(text), self.st(&Hit::Lyrics(act)).on(on), &Hit::Lyrics(act));
            self.hits.add(rect(right, r.bottom() - 36.0, bw, BTN_SMALL_H), Hit::Lyrics(act));
            right -= 6.0;
        }
        let line = if big { rect(x, r.bottom() - 38.0, (right - x - 8.0).max(0.0), 32.0) } else { rect(x, r.bottom() - 72.0, w, 24.0) };
        if note.is_some() {
            // a whole sentence (what to do when the free limit is reached): on two rows if it needs them
            let size = 12.5f32;
            let h = draw::text_wrap(c, &label, rect(line.x, 0.0, line.w, 0.0), size, 400, soft, Align::Left, false);
            let top = if big { line.y + ((line.h - h) / 2.0).max(-6.0) } else { line.y - 4.0 };
            draw::text_wrap(c, &label, rect(line.x, top, line.w, h), size, 400, soft, Align::Left, true);
        } else {
            c.text(&label, line, Font::Small, soft, Align::Left);
        }
    }

    /// "Other lyrics…": what was found, to choose from.
    pub fn paint_others(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let p = self.pal.clone();
        let veil = c.veil(w, h, &"dialog");
        self.hits.add(rect(0.0, 0.0, w, h), Hit::Nothing);
        let (mw, mh) = ((w - 80.0).min(740.0), (h - 80.0).min(620.0));
        let b = self.dialog(c, w, h, mw, mh, veil);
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
            c.card_pick(row, &format!("{} — {}, {}", f.title, f.artist, f.source), self.st(&hit), &hit);
            let tag = |c: &mut Canvas, right: f32, text: &str, col: Color| -> f32 {
                let tw = c.text_width(text, Font::SmallBold).ceil() + 16.0;
                c.badge(right - tw, row.y + 21.0, text, col);
                right - tw - 6.0
            };
            let mut right = row.right() - 12.0;
            right = tag(c, right, if f.synced { tr("Timed") } else { tr("Not timed") }, if f.synced { p.accent } else { p.t2 });
            right = tag(c, right, &f.source, p.t2);
            if f.dur > 0.0 {
                let d = f.dur - song.dur;
                let text = if song.dur > 0.0 && d.abs() >= 1.0 { format!("{} ({:+.0} s)", clock(f.dur), d) } else { clock(f.dur) };
                right = tag(c, right, &text, if f.same() { p.t2 } else { p.skin.orange });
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
        // (the wheel moves it)
        c.scroll_bar(rect(area.x, area.y, area.w + 12.0, area.h), total, scroll, St::default(), &"others bar");
        let by = b.bottom() - 24.0 - BTN_H;
        let mut x = b.x + 24.0;
        for (label, act) in [(tr("Import a .lrc file…"), "import"), (tr("No lyrics"), "hide"), (tr("Automatic"), "auto")] {
            let bw = c.btn_w(&Btn::new(label));
            self.pill(c, rect(x, by, bw, BTN_H), label, false, Hit::Lyrics(act));
            x += bw + 8.0;
        }
        let label = tr("Close");
        let bw = c.btn_w(&Btn::new(label));
        self.pill(c, rect(b.right() - 24.0 - bw, by, bw, BTN_H), label, true, Hit::ModalCancel);
    }

    pub fn scroll_others(&mut self, dy: f32) {
        if let Some(o) = self.others.as_mut() {
            o.scroll = (o.scroll - dy * 90.0).max(0.0);
        }
    }
}

/// A number for a song (its line laid out is kept apart from the other song's).
fn song_tag(key: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_in_utf16() {
        assert_eq!(word_ranges("  Été  au 🎵port "), vec![(2, 3), (7, 2), (10, 6)]);
        assert!(word_ranges("   ").is_empty());
    }

    #[test]
    fn the_fill_follows_the_rows() {
        // two words on a first row, one on the second
        let boxes = [[0.0, 0.0, 50.0, 30.0], [60.0, 0.0, 120.0, 30.0], [0.0, 30.0, 80.0, 60.0]];
        assert_eq!(fill_rows(&boxes, 0, 0.5), vec![[0.0, 30.0, 0.0, 25.0]]);
        assert_eq!(fill_rows(&boxes, 1, 1.0), vec![[0.0, 30.0, 0.0, 120.0]]);
        assert_eq!(fill_rows(&boxes, 2, 0.25), vec![[0.0, 30.0, 0.0, 120.0], [30.0, 60.0, 0.0, 20.0]]);
    }
}
