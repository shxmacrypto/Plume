//! The controls every Plume app draws the same way: buttons, switches, tick boxes, segmented choices, sidebar entries,
//! cards, rows, fields, sliders, badges, messages, empty pages. An app says what a control is, where, and how it is
//! now ([`St`]); this module draws it, moves it from one state to the next, and remembers it for the image: the window
//! uses that list for the Tab key and its focus ring, the tooltips, and screen readers (`access`). Nothing else is
//! needed from the app, which keeps registering its clicks in its `Hits` as before.
//!
//! Every function is a method of [`Canvas`] and takes the control's id (the one given to `Hits`, anything `Debug`):
//! it tells one control from another between two images. Colours come from the theme given once per image to
//! [`Canvas::skin`], first thing in `paint`.

use super::{
    canvas::{Align, Canvas},
    geom::{Color, Pt, Rect, pt, rect},
    gfx::Font,
    icons::{self, Icon},
    theme::Theme,
};
use std::{collections::HashMap, fmt::Debug, time::Instant};

/// Heights and radii shared by the controls.
pub const BTN_H: f32 = 32.0;
pub const BTN_SMALL_H: f32 = 28.0;
pub const TOGGLE_W: f32 = 42.0;
pub const TOGGLE_H: f32 = 24.0;
pub const NAV_H: f32 = 36.0;
pub const CARD_R: f32 = 14.0;
pub const ROW_R: f32 = 9.0;
pub const FIELD_H: f32 = 34.0;
pub const MENU_ROW: f32 = 32.0;
/// The window: its title bar, its three buttons, its sidebar, the margin of a page.
pub const TITLE_H: f32 = 44.0;
pub const CAPTION_W: f32 = 46.0;
pub const CAPTION_H: f32 = 34.0;
pub const SIDEBAR_W: f32 = 216.0;
pub const PAGE_PAD: f32 = 28.0;
/// Seconds of a change of state (hover, choice).
const QUICK: f32 = 0.13;
const SLIDE: f32 = 0.2;

/// How a control is at this image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct St {
    /// The pointer is over it.
    pub hot: bool,
    /// Pressed, the pointer still over it.
    pub down: bool,
    /// Switched on, ticked, chosen, open.
    pub on: bool,
    /// Cannot be used now.
    pub off: bool,
}

impl St {
    pub fn new(hot: bool, down: bool) -> St {
        St { hot, down, ..St::default() }
    }
    /// The state of the control `id`, from what the app keeps: the control under the pointer, the one pressed.
    pub fn of<T: PartialEq>(id: &T, hover: Option<&T>, pressed: Option<&T>) -> St {
        let hot = hover == Some(id);
        St::new(hot, hot && pressed == Some(id))
    }
    pub fn on(self, on: bool) -> St {
        St { on, ..self }
    }
    pub fn off(self, off: bool) -> St {
        St { off, ..self }
    }
}

/// What a button says of its action.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tone {
    /// The usual one, quiet.
    #[default]
    Plain,
    /// The one main action of the screen.
    Accent,
    /// Deletes, ends, cannot be undone.
    Danger,
    /// No background until the pointer is over it (toolbars, rows).
    Ghost,
    /// Filled with this colour.
    Fill(Color),
}

/// A button: a label, an icon, or both.
#[derive(Clone, Copy, Default)]
pub struct Btn<'a> {
    pub label: &'a str,
    pub icon: Option<&'a Icon>,
    pub tone: Tone,
    /// Said by the tooltip and by screen readers when there is no label (or a better one).
    pub name: &'a str,
}

impl<'a> Btn<'a> {
    pub fn new(label: &'a str) -> Btn<'a> {
        Btn { label, ..Btn::default() }
    }
    /// A round button with only an icon; `name`: what it does, shown as a tooltip.
    pub fn round(icon: &'a Icon, name: &'a str) -> Btn<'a> {
        Btn { icon: Some(icon), name, tone: Tone::Ghost, ..Btn::default() }
    }
    pub fn icon(self, icon: &'a Icon) -> Btn<'a> {
        Btn { icon: Some(icon), ..self }
    }
    pub fn tone(self, tone: Tone) -> Btn<'a> {
        Btn { tone, ..self }
    }
    pub fn primary(self) -> Btn<'a> {
        self.tone(Tone::Accent)
    }
    pub fn named(self, name: &'a str) -> Btn<'a> {
        Btn { name, ..self }
    }
}

/// An entry of a menu; an empty label is a line of separation.
#[derive(Clone, Copy, Default)]
pub struct MenuItem<'a> {
    pub label: &'a str,
    pub icon: Option<&'a Icon>,
    /// The keys that do the same ("Ctrl+C").
    pub keys: &'a str,
    pub ticked: bool,
    pub danger: bool,
    pub off: bool,
}

impl<'a> MenuItem<'a> {
    pub fn new(label: &'a str) -> MenuItem<'a> {
        MenuItem { label, ..MenuItem::default() }
    }
}

/// What a control is, for the keyboard and for screen readers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Button,
    /// A switch or a tick box: `on` says its state.
    Toggle,
    /// One of a few choices shown side by side (arrow keys go from one to the next).
    Choice,
    /// An entry of the sidebar or a tab.
    Tab,
    Slider,
    /// A row of a list, a card to choose.
    Item,
    Field,
    Heading,
    /// Only read, never reached by Tab.
    Text,
}

/// One control of the image, as the window knows it.
#[derive(Clone, Debug)]
pub struct Node {
    pub key: u64,
    pub rect: Rect,
    pub role: Role,
    pub name: String,
    /// The value it shows (a slider's), or more words on it.
    pub value: String,
    pub on: bool,
    pub off: bool,
    /// Where a press lands (its middle, unless something else is drawn there).
    pub at: Pt,
    /// Shown as a tooltip when the pointer stays.
    pub tip: bool,
    /// Controls of the same group: the arrow keys stay among them.
    pub group: u64,
    /// The scrolled area it is drawn in.
    pub clip: Option<Rect>,
    /// 0 to 1, a slider's.
    pub part: f32,
    /// A row of a list that is one stop for Tab: whether it is the row where Tab stops (None: not such a row).
    pub list: Option<bool>,
}

impl Node {
    pub fn focusable(&self) -> bool {
        !self.off && !matches!(self.role, Role::Heading | Role::Text) && !self.rect.is_empty()
    }
}

#[derive(Clone, Copy)]
struct Anim {
    v: f32,
    seen: u64,
}

/// What the controls of a window keep from one image to the next.
pub(crate) struct Parts {
    skin: Theme,
    anims: HashMap<(u64, u8), Anim>,
    frame: u64,
    dt: f32,
    last: Instant,
    /// Something is still moving: another image is needed.
    pub(crate) moving: bool,
    /// Movements are shown (Windows' own setting; never in a test build unless PLUME_UI_MOTION=1).
    pub(crate) motion: bool,
    pub(crate) nodes: Vec<Node>,
    /// The controls before this one are behind a dialog.
    pub(crate) floor: usize,
    /// The control the app itself put the keyboard on, with a mark of its own (the line of a menu, a card of a list).
    pub(crate) here: Option<u64>,
    clips: Vec<Rect>,
    /// Texts drawn by a control are its name, not texts of the page.
    quiet: u32,
    /// Texts are being collected for a screen reader.
    pub(crate) reading: bool,
}

/// Windows' "Show animations in Windows".
pub(crate) fn motion_wanted() -> bool {
    if let Some(v) = std::env::var_os("PLUME_UI_MOTION") {
        return v != "0";
    }
    if cfg!(any(test, feature = "test-hook")) {
        return false;
    }
    use windows::{
        Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW},
        core::BOOL,
    };
    let mut on = BOOL(1);
    let r = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut BOOL as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    r.is_err() || on.as_bool()
}

impl Default for Parts {
    fn default() -> Parts {
        Parts {
            skin: Theme::dark(),
            anims: HashMap::new(),
            frame: 0,
            dt: 0.0,
            last: Instant::now(),
            moving: false,
            motion: motion_wanted(),
            nodes: Vec::new(),
            floor: 0,
            here: None,
            clips: Vec::new(),
            quiet: 0,
            reading: false,
        }
    }
}

impl Parts {
    pub(crate) fn begin(&mut self) {
        let now = Instant::now();
        // (after a rest, the first image of a movement counts for one image, not for the whole rest)
        self.dt = if self.moving { (now - self.last).as_secs_f32().min(0.05) } else { 1.0 / 60.0 };
        self.last = now;
        self.moving = false;
        self.frame += 1;
        self.nodes.clear();
        self.clips.clear();
        self.floor = 0;
        self.here = None;
        self.quiet = 0;
    }

    pub(crate) fn end(&mut self) {
        let f = self.frame;
        self.anims.retain(|_, a| a.seen == f);
    }

    fn ease_from(&mut self, key: u64, slot: u8, from: f32, target: f32, secs: f32) -> f32 {
        let (dt, frame, motion) = (self.dt, self.frame, self.motion);
        let a = self.anims.entry((key, slot)).or_insert(Anim { v: from, seen: frame });
        a.seen = frame;
        if !motion || secs <= 0.0 {
            a.v = target;
        } else if a.v != target {
            // 95 % of the way in `secs`
            a.v += (target - a.v) * (1.0 - (-3.0 * dt / secs).exp());
            if (a.v - target).abs() < 0.004 * (1.0 + target.abs() * 0.1) {
                a.v = target;
            } else {
                self.moving = true;
            }
        }
        a.v
    }

    pub(crate) fn clip(&mut self, q: Rect) {
        let q = self.clips.last().map_or(q, |c| c.intersect(&q));
        self.clips.push(q);
    }
    pub(crate) fn unclip(&mut self) {
        self.clips.pop();
    }

    /// A text of the page drawn by the app itself, for screen readers.
    pub(crate) fn heard(&mut self, s: &str, q: Rect) {
        if !self.reading || self.quiet > 0 || s.trim().is_empty() || self.nodes.len() > 4000 {
            return;
        }
        // (its place, not its words: a time that runs would be another text each time, and all would be read again)
        let key = key_of(&("text", q.x as i32, q.y as i32));
        self.note(Node { role: Role::Text, ..blank(key, q, s) });
    }

    fn note(&mut self, mut n: Node) {
        n.clip = self.clips.last().copied();
        self.nodes.push(n);
    }
}

fn blank(key: u64, r: Rect, name: &str) -> Node {
    Node {
        key,
        rect: r,
        role: Role::Button,
        name: name.to_string(),
        value: String::new(),
        on: false,
        off: false,
        at: pt(r.x + r.w / 2.0, r.y + r.h / 2.0),
        tip: false,
        group: 0,
        clip: None,
        part: 0.0,
        list: None,
    }
}

/// A number for an id: the same from one image to the next (FNV-1a over what `Debug` writes; no memory asked for).
pub fn key_of(id: &impl Debug) -> u64 {
    struct Fnv(u64);
    impl std::fmt::Write for Fnv {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            for b in s.bytes() {
                self.0 = (self.0 ^ b as u64).wrapping_mul(0x100_0000_01b3);
            }
            Ok(())
        }
    }
    let mut f = Fnv(0xcbf2_9ce4_8422_2325);
    let _ = std::fmt::Write::write_fmt(&mut f, format_args!("{id:?}"));
    f.0
}

fn luminance(c: Color) -> f32 {
    let l = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * l(c.r) + 0.7152 * l(c.g) + 0.0722 * l(c.b)
}

/// The contrast between two opaque colours (WCAG: 1 to 21).
pub fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The ink that reads on a filled colour: white, or near black when white would not be read (yellow, cyan, light green).
pub fn ink_on(fill: Color) -> Color {
    let white = Color::hex(0xffffff);
    if contrast(white, fill) >= 2.6 { white } else { Color::hex(0x10131a) }
}

/// The colour with which `c` can be read as a text on `bg`: moved toward white or black until its contrast is 4.5.
pub fn readable(c: Color, bg: Color) -> Color {
    let to = if luminance(bg) < 0.2 { Color::hex(0xffffff) } else { Color::hex(0x000000) };
    let mut k = 0.0;
    while k < 1.0 {
        let m = c.mix(to, k);
        if contrast(m, bg) >= 4.5 {
            return m;
        }
        k += 0.08;
    }
    to
}

/// The few words the kit says itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    Minimize,
    Maximize,
    Restore,
    Close,
    Clear,
    Back,
    Forward,
    More,
    Settings,
}

/// A word in the language in use ([`super::lang::current`]).
pub fn word(w: Word) -> &'static str {
    word_in(w, super::lang::current())
}

fn word_in(w: Word, l: super::lang::Lang) -> &'static str {
    use super::lang::Lang::*;
    let row: [&'static str; 9] = match l {
        En => ["Minimize", "Maximize", "Restore", "Close", "Clear", "Back", "Forward", "More", "Settings"],
        Fr => ["Réduire", "Agrandir", "Restaurer", "Fermer", "Effacer", "Précédent", "Suivant", "Plus", "Réglages"],
        Es => ["Minimizar", "Maximizar", "Restaurar", "Cerrar", "Borrar", "Atrás", "Adelante", "Más", "Configuración"],
        De => ["Minimieren", "Maximieren", "Wiederherstellen", "Schließen", "Löschen", "Zurück", "Vorwärts", "Mehr", "Einstellungen"],
        It => ["Riduci a icona", "Ingrandisci", "Ripristina", "Chiudi", "Cancella", "Indietro", "Avanti", "Altro", "Impostazioni"],
        Pt => ["Minimizar", "Maximizar", "Restaurar", "Fechar", "Limpar", "Voltar", "Avançar", "Mais", "Configurações"],
        Nl => ["Minimaliseren", "Maximaliseren", "Herstellen", "Sluiten", "Wissen", "Terug", "Vooruit", "Meer", "Instellingen"],
        Pl => ["Minimalizuj", "Maksymalizuj", "Przywróć", "Zamknij", "Wyczyść", "Wstecz", "Dalej", "Więcej", "Ustawienia"],
        Tr => ["Simge durumuna küçült", "Ekranı kapla", "Önceki boyut", "Kapat", "Temizle", "Geri", "İleri", "Diğer", "Ayarlar"],
        Ja => ["最小化", "最大化", "元に戻す", "閉じる", "消去", "戻る", "進む", "その他", "設定"],
        Zh => ["最小化", "最大化", "还原", "关闭", "清除", "后退", "前进", "更多", "设置"],
    };
    row[w as usize]
}

const WHITE: Color = Color::hex(0xffffff);
const BLACK: Color = Color::hex(0x000000);

impl Canvas {
    /// The theme of this image's controls: first thing in the app's `paint`.
    pub fn skin(&mut self, t: &Theme) {
        self.parts.skin = t.clone();
    }

    /// A value that goes to `target` in about `secs` seconds, image after image (at once on its first image, and when
    /// animations are off). `slot`: several values of one control.
    pub fn ease(&mut self, id: &impl Debug, slot: u8, target: f32, secs: f32) -> f32 {
        self.parts.ease_from(key_of(id), slot, target, target, secs)
    }

    /// The same, starting from `from` when it appears.
    pub fn ease_from(&mut self, id: &impl Debug, slot: u8, from: f32, target: f32, secs: f32) -> f32 {
        self.parts.ease_from(key_of(id), slot, from, target, secs)
    }

    fn quiet(&mut self, f: impl FnOnce(&mut Canvas)) {
        self.parts.quiet += 1;
        f(self);
        self.parts.quiet -= 1;
    }

    /// Declares a control the app draws itself, so that Tab reaches it and screen readers say it.
    pub fn note(&mut self, r: Rect, role: Role, name: &str, st: St, id: &impl Debug) {
        let n = Node { role, on: st.on, off: st.off, ..blank(key_of(id), r, name) };
        self.parts.note(n);
    }

    /// The same with a tooltip (a control that shows no word).
    pub fn note_tip(&mut self, r: Rect, role: Role, name: &str, st: St, id: &impl Debug) {
        let n = Node { role, on: st.on, off: st.off, tip: true, ..blank(key_of(id), r, name) };
        self.parts.note(n);
    }

    /// The keyboard is on this control, and the app shows it by itself: screen readers follow, and Tab goes on from there.
    pub fn here(&mut self, id: &impl Debug) {
        self.parts.here = Some(key_of(id));
    }

    /// How many controls were declared so far in this image, for [`Canvas::arrange`].
    pub fn noted(&self) -> usize {
        self.parts.nodes.len()
    }

    /// Puts the controls declared since `from` in the order the eyes read them, when they were drawn in another one: Tab
    /// and screen readers go from one to the next.
    pub fn arrange(&mut self, from: usize, f: impl FnOnce(&mut [Node])) {
        f(self.parts.nodes.get_mut(from..).unwrap_or_default());
    }

    /// What the last `n` controls are about, said after their name: a choice alone ("60 fps") does not tell it.
    pub fn about(&mut self, n: usize, words: &str) {
        let from = self.parts.nodes.len().saturating_sub(n);
        self.parts.nodes[from..].iter_mut().for_each(|n| n.value = words.to_string());
    }

    /// A slider the app draws itself, along `r` (`v`: 0 to 1 from its left edge, or from its bottom when it is higher than
    /// wide): the arrows start from its value.
    pub fn note_slider(&mut self, r: Rect, name: &str, value: &str, v: f32, st: St, id: &impl Debug) {
        let v = v.clamp(0.0, 1.0);
        // (pressed where its value is: Enter must not change it)
        let at = if r.h > r.w { pt(r.x + r.w / 2.0, r.bottom() - r.h * v) } else { pt(r.x + r.w * v, r.y + r.h / 2.0) };
        let n = Node { role: Role::Slider, on: st.on, off: st.off, value: value.to_string(), part: v, tip: true, at, ..blank(key_of(id), r, name) };
        self.parts.note(n);
    }

    /// Only a tooltip for something already drawn (a shortened name, a small sign).
    pub fn tip(&mut self, r: Rect, words: &str, id: &impl Debug) {
        let n = Node { role: Role::Text, tip: true, ..blank(key_of(id), r, words) };
        self.parts.note(n);
    }

    /// What `f` draws is not read by screen readers (a password shown, a code).
    pub fn secret(&mut self, f: impl FnOnce(&mut Canvas)) {
        self.quiet(f);
    }

    // ───────────────────────── buttons ─────────────────────────

    /// The width a button wants.
    pub fn btn_w(&mut self, b: &Btn) -> f32 {
        if b.label.is_empty() {
            return BTN_H;
        }
        self.text_width(b.label, Font::BodyBold).ceil() + if b.icon.is_some() { 52.0 } else { 32.0 }
    }

    pub fn btn(&mut self, r: Rect, b: &Btn, st: St, id: &impl Debug) {
        let key = key_of(id);
        let t = self.parts.skin.clone();
        let hot = self.parts.ease_from(key, 0, 0.0, (st.hot && !st.off) as u8 as f32, QUICK);
        let down = self.parts.ease_from(key, 1, 0.0, (st.down && !st.off) as u8 as f32, 0.07);
        let on = self.parts.ease_from(key, 2, st.on as u8 as f32, st.on as u8 as f32, QUICK);
        // (pressed: it gives way a little)
        let q = r.inset(down * 0.8);
        let rad = q.h / 2.0;
        let solid = match b.tone {
            Tone::Accent => Some(t.accent),
            Tone::Danger => Some(t.red),
            Tone::Fill(c) => Some(c),
            Tone::Plain | Tone::Ghost => None,
        };
        let ink = match solid {
            Some(c) if !st.off => {
                self.fill_round(q, rad, c.mix(WHITE, 0.12 * hot).mix(BLACK, 0.14 * down));
                // a thread of light on the upper edge
                self.stroke_round(q, rad, WHITE.fade(0.14), 1.0);
                ink_on(c)
            }
            Some(_) => {
                self.fill_round(q, rad, t.fill);
                t.t4
            }
            None => {
                let base = if b.tone == Tone::Plain { t.fill } else { t.fill.fade(0.0) };
                let mut f = base.mix(if b.tone == Tone::Plain { t.fill2 } else { t.fill }, hot).mix(t.t1.fade(0.2), down * 0.5);
                if on > 0.0 {
                    f = f.mix(t.accent.fade(if t.dark { 0.26 } else { 0.18 }), on);
                }
                if st.off {
                    f = f.fade(0.6);
                }
                self.fill_round(q, rad, f);
                let quiet = if b.tone == Tone::Ghost { t.t2.mix(t.t1, hot) } else { t.t1 };
                if st.off { t.t4 } else { quiet.mix(self.accent_ink(&t), on) }
            }
        };
        self.quiet(|c| match (b.icon, b.label.is_empty()) {
            (Some(ic), true) => {
                let s = (q.h * 0.5).round().clamp(14.0, 20.0);
                c.icon(ic, q.centered(s, s), ink);
            }
            (Some(ic), false) => {
                let tw = c.text_width(b.label, Font::BodyBold).ceil().min(q.w - 40.0);
                let x = q.x + (q.w - tw - 24.0) / 2.0;
                c.icon(ic, rect(x, q.y + (q.h - 16.0) / 2.0, 16.0, 16.0), ink);
                c.text(b.label, rect(x + 24.0, q.y, tw + 2.0, q.h), Font::BodyBold, ink, Align::Left);
            }
            (None, _) => c.text(b.label, q.inset_xy(8.0, 0.0), Font::BodyBold, ink, Align::Center),
        });
        let name = if b.name.is_empty() { b.label } else { b.name };
        let n = Node { on: st.on, off: st.off, tip: b.label.is_empty() && !b.name.is_empty(), ..blank(key, r, name) };
        self.parts.note(n);
    }

    /// The accent as an ink: it can be read on the window's background.
    fn accent_ink(&self, t: &Theme) -> Color {
        readable(t.accent, if t.dark { Color::hex(0x26262a) } else { Color::hex(0xf2f2f7) })
    }

    // ───────────────────────── switches, tick boxes, choices ─────────────────────────

    /// A switch, `TOGGLE_W` x `TOGGLE_H` in the middle of `r`. `name`: the label beside it.
    pub fn toggle(&mut self, r: Rect, name: &str, st: St, id: &impl Debug) {
        let key = key_of(id);
        let t = self.parts.skin.clone();
        let on = self.parts.ease_from(key, 0, st.on as u8 as f32, st.on as u8 as f32, SLIDE);
        let hot = self.parts.ease_from(key, 1, 0.0, (st.hot && !st.off) as u8 as f32, QUICK);
        let q = r.centered(TOGGLE_W, TOGGLE_H);
        let k = if st.off { 0.45 } else { 1.0 };
        let track = t.fill2.mix(t.accent, on);
        self.fill_round(q, q.h / 2.0, track.mix(WHITE, 0.08 * hot).fade(k));
        let d = q.h - 6.0;
        // (the knob stretches a little while pressed)
        let wide = d + if st.down { 4.0 } else { 0.0 };
        let x = q.x + 3.0 + (q.w - 6.0 - wide) * on;
        let knob = rect(x, q.y + 3.0, wide, d);
        self.fill_round(rect(knob.x, knob.y + 1.0, knob.w, knob.h), d / 2.0, BLACK.fade(0.18 * k));
        self.fill_round(knob, d / 2.0, WHITE.fade(if st.off { 0.6 } else { 1.0 }));
        let n = Node { role: Role::Toggle, on: st.on, off: st.off, at: pt(q.x + q.w / 2.0, q.y + q.h / 2.0), ..blank(key, q.inset(-3.0), name) };
        self.parts.note(n);
    }

    /// A tick box of 20 in the middle of `r`.
    pub fn tick(&mut self, r: Rect, name: &str, st: St, id: &impl Debug) {
        let key = key_of(id);
        let t = self.parts.skin.clone();
        let on = self.parts.ease_from(key, 0, st.on as u8 as f32, st.on as u8 as f32, QUICK);
        let hot = self.parts.ease_from(key, 1, 0.0, (st.hot && !st.off) as u8 as f32, QUICK);
        let q = r.centered(20.0, 20.0);
        let k = if st.off { 0.45 } else { 1.0 };
        self.fill_round(q, 6.0, t.fill.mix(t.fill2, hot).fade(k * (1.0 - on)));
        self.stroke_round(q, 6.0, t.t3.fade((0.55 + 0.35 * hot) * (1.0 - on) * k), 1.5);
        if on > 0.0 {
            let f = q.inset((1.0 - on) * 4.0);
            self.fill_round(f, 6.0, t.accent.fade(on * k));
            self.icon_stroke(&icons::CHECK, q.centered(14.0 * on, 14.0 * on), ink_on(t.accent).fade(on), 2.4);
        }
        let n = Node { role: Role::Toggle, on: st.on, off: st.off, ..blank(key, q.inset(-2.0), name) };
        self.parts.note(n);
    }

    /// The width a row of choices wants (each as wide as its label).
    pub fn choices_w(&mut self, labels: &[&str]) -> f32 {
        labels.iter().map(|l| self.text_width(l, Font::BodyBold).ceil() + 26.0).sum::<f32>() + 6.0
    }

    /// A few choices side by side, one chosen; a pill slides under the chosen one. `ids`: one per label; `hot`: the one
    /// under the pointer. Returns the rectangle of each, for `Hits`. Labels too wide for `r` share its width.
    pub fn choices<T: Debug>(&mut self, r: Rect, labels: &[&str], chosen: usize, hot: Option<usize>, ids: &[T]) -> Vec<Rect> {
        let t = self.parts.skin.clone();
        let group = key_of(&("choices", ids.first()));
        self.fill_round(r, r.h / 2.0, t.fill);
        let inner = r.inset(3.0);
        let want: Vec<f32> = labels.iter().map(|l| self.text_width(l, Font::BodyBold).ceil() + 26.0).collect();
        let k = inner.w / want.iter().sum::<f32>().max(1.0);
        let mut x = inner.x;
        let rects: Vec<Rect> = want
            .iter()
            .map(|w| {
                let q = rect(x, inner.y, w * k, inner.h);
                x += w * k;
                q
            })
            .collect();
        if let Some(q) = rects.get(chosen) {
            let px = self.parts.ease_from(group, 0, q.x, q.x, SLIDE);
            let pw = self.parts.ease_from(group, 1, q.w, q.w, SLIDE);
            let p = rect(px, q.y, pw, q.h);
            self.fill_round(rect(p.x, p.y + 1.0, p.w, p.h), p.h / 2.0, BLACK.fade(if t.dark { 0.22 } else { 0.08 }));
            self.fill_round(p, p.h / 2.0, if t.dark { Color::hexa(0xffffff, 0.16) } else { WHITE });
        }
        for (i, q) in rects.iter().enumerate() {
            let key = key_of(&ids[i]);
            let on = self.parts.ease_from(key, 0, (i == chosen) as u8 as f32, (i == chosen) as u8 as f32, QUICK);
            let h = self.parts.ease_from(key, 1, 0.0, (hot == Some(i)) as u8 as f32, QUICK);
            let ink = t.t2.mix(t.t1, on.max(h));
            self.quiet(|c| c.text(labels[i], q.inset_xy(5.0, 0.0), Font::BodyBold, ink, Align::Center));
            let n = Node { role: Role::Choice, on: i == chosen, group, ..blank(key, *q, labels[i]) };
            self.parts.note(n);
        }
        rects
    }

    // ───────────────────────── sidebar, cards, rows ─────────────────────────

    /// An entry of the sidebar (`NAV_H` high). `badge`: a number or a word at its end.
    pub fn nav(&mut self, r: Rect, icon: &Icon, label: &str, badge: &str, st: St, id: &impl Debug) {
        let key = key_of(id);
        let t = self.parts.skin.clone();
        let on = self.parts.ease_from(key, 0, st.on as u8 as f32, st.on as u8 as f32, QUICK);
        let hot = self.parts.ease_from(key, 1, 0.0, st.hot as u8 as f32, QUICK);
        let fill = t.hover.fade(hot * (1.0 - on)).mix(t.accent.fade(if t.dark { 0.2 } else { 0.14 }), on);
        self.fill_round(r, 10.0, fill);
        let accent = self.accent_ink(&t);
        // the chosen page's mark, which grows from its middle
        let bar = (r.h - 16.0) * on;
        self.fill_round(rect(r.x + 3.0, r.y + (r.h - bar) / 2.0, 3.0, bar), 1.5, t.accent.fade(on));
        let ink = t.t2.mix(t.t1, on.max(hot));
        self.quiet(|c| {
            c.icon(icon, rect(r.x + 14.0, r.y + (r.h - 17.0) / 2.0, 17.0, 17.0), t.t2.mix(t.t1, hot).mix(accent, on));
            let mut w = r.w - 42.0 - 12.0;
            if !badge.is_empty() {
                let bw = c.text_width(badge, Font::SmallBold).ceil() + 4.0;
                c.text(badge, rect(r.right() - bw - 12.0, r.y, bw, r.h), Font::SmallBold, t.t3.mix(accent, on), Align::Right);
                w -= bw + 6.0;
            }
            c.text(label, rect(r.x + 42.0, r.y, w, r.h), if st.on { Font::BodyBold } else { Font::Body }, ink, Align::Left);
        });
        let n = Node { role: Role::Tab, on: st.on, value: badge.to_string(), at: pt(r.x + 24.0, r.y + r.h / 2.0), ..blank(key, r, label) };
        self.parts.note(n);
    }

    /// A card of `n` rows of `row` high, with a line between them (settings, lists that do not scroll by themselves).
    pub fn rows_card(&mut self, x: f32, y: f32, w: f32, n: usize, row: f32) -> Rect {
        let t = self.parts.skin.clone();
        let r = rect(x, y, w, n as f32 * row);
        self.card(r);
        for i in 1..n {
            self.hline(x + 18.0, y + i as f32 * row, w - 36.0, t.sep);
        }
        r
    }

    /// The words of row `i` of such a card: a label and, under it, a smaller line. `keep`: the width left on the right for
    /// the control. Returns the rectangle where the control goes, against the right edge.
    pub fn setting(&mut self, card: Rect, i: usize, row: f32, label: &str, sub: &str, keep: f32) -> Rect {
        let t = self.parts.skin.clone();
        let r = rect(card.x + 18.0, card.y + i as f32 * row, card.w - 36.0, row);
        let w = (r.w - keep - 16.0).max(80.0);
        if sub.is_empty() {
            self.text(label, rect(r.x, r.y, w, r.h), Font::Body, t.t1, Align::Left);
        } else {
            self.text(label, rect(r.x, r.y + r.h / 2.0 - 20.0, w, 20.0), Font::Body, t.t1, Align::Left);
            self.text(sub, rect(r.x, r.y + r.h / 2.0, w, 18.0), Font::Small, t.t3, Align::Left);
        }
        rect(r.right() - keep, r.y, keep, r.h)
    }

    /// The width of a drop-down that shows `label`.
    pub fn drop_w(&mut self, label: &str) -> f32 {
        self.text_width(label, Font::BodyBold).ceil() + 52.0
    }

    /// A drop-down closed: what is chosen and a chevron. `name`: what it chooses. A press opens a [`Canvas::menu`].
    pub fn drop(&mut self, r: Rect, name: &str, label: &str, st: St, id: &impl Debug) {
        let key = key_of(id);
        let t = self.parts.skin.clone();
        let hot = self.parts.ease_from(key, 0, 0.0, (st.hot || st.on) as u8 as f32, QUICK);
        self.fill_round(r, r.h / 2.0, t.fill.mix(t.fill2, hot));
        self.quiet(|c| {
            c.text(label, rect(r.x + 16.0, r.y, r.w - 44.0, r.h), Font::BodyBold, t.t1, Align::Left);
            c.icon(&icons::CHEVRON_DOWN, rect(r.right() - 28.0, r.y + (r.h - 14.0) / 2.0, 14.0, 14.0), t.t2);
        });
        let n = Node { on: st.on, off: st.off, value: label.to_string(), ..blank(key, r, name) };
        self.parts.note(n);
    }

    /// The background of a card.
    pub fn card(&mut self, r: Rect) {
        let t = self.parts.skin.clone();
        self.fill_round(r, CARD_R, t.card);
        self.stroke_round(r, CARD_R, t.ring, 1.0);
    }

    /// A card that is itself pressed or chosen. `name`: what it stands for.
    pub fn card_pick(&mut self, r: Rect, name: &str, st: St, id: &impl Debug) {
        let key = key_of(id);
        let t = self.parts.skin.clone();
        let on = self.parts.ease_from(key, 0, st.on as u8 as f32, st.on as u8 as f32, QUICK);
        let hot = self.parts.ease_from(key, 1, 0.0, (st.hot && !st.off) as u8 as f32, QUICK);
        self.fill_round(r, CARD_R, t.card);
        self.fill_round(r, CARD_R, t.hover.fade(hot * 0.8).mix(t.accent.fade(if t.dark { 0.14 } else { 0.1 }), on));
        self.stroke_round(r, CARD_R, t.ring.mix(t.t3.fade(0.5), hot * 0.6).mix(t.accent.fade(0.9), on), 1.0 + 0.5 * on);
        let n = Node { role: Role::Item, on: st.on, off: st.off, at: pt(r.x + 14.0, r.y + 12.0), ..blank(key, r, name) };
        self.parts.note(n);
    }

    /// The background of a row of a list. `name`: what the row says first.
    pub fn row(&mut self, r: Rect, name: &str, st: St, id: &impl Debug) {
        let key = key_of(id);
        let t = self.parts.skin.clone();
        // (no movement for the choice of a row: a list answers at once)
        let hot = self.parts.ease_from(key, 0, 0.0, st.hot as u8 as f32, 0.08);
        if st.on {
            self.fill_round(r, ROW_R, t.accent.fade(if t.dark { 0.24 } else { 0.16 }));
        }
        if hot > 0.0 {
            self.fill_round(r, ROW_R, t.hover.fade(hot * if st.on { 0.5 } else { 1.0 }));
        }
        let n = Node { role: Role::Item, on: st.on, off: st.off, at: pt(r.x + 10.0, r.y + r.h / 2.0), ..blank(key, r, name) };
        self.parts.note(n);
    }

    /// A row of a list that has its own keys (arrows, Enter, Space, the menu key): the whole list is one stop for Tab,
    /// the row for which `stop` is true (the current one, or the first shown), and the keys go to the app.
    pub fn list_row(&mut self, r: Rect, name: &str, st: St, stop: bool, id: &impl Debug) {
        self.row(r, name, st, id);
        if let Some(n) = self.parts.nodes.last_mut() {
            n.list = Some(stop);
        }
    }

    // ───────────────────────── words ─────────────────────────

    /// The title of a page and the line that explains it. Returns the y where the page goes on.
    pub fn page_title(&mut self, x: f32, y: f32, w: f32, title: &str, sub: &str) -> f32 {
        let t = self.parts.skin.clone();
        let r = rect(x, y, w, 32.0);
        self.quiet(|c| c.text(title, r, Font::Hero, t.t1, Align::Left));
        let n = Node { role: Role::Heading, ..blank(key_of(&("title", title)), r, title) };
        self.parts.note(n);
        let mut y = y + 34.0;
        if !sub.is_empty() {
            let h = self.text_height(sub, w, Font::Body);
            self.text_block(sub, rect(x, y + 2.0, w, h), Font::Body, t.t3);
            y += h + 2.0;
        }
        y + 16.0
    }

    /// The title of a group inside a page. Returns the y where the group starts.
    pub fn group_title(&mut self, x: f32, y: f32, w: f32, title: &str) -> f32 {
        let t = self.parts.skin.clone();
        let r = rect(x, y, w, 22.0);
        self.quiet(|c| c.text(title, r, Font::Title, t.t1, Align::Left));
        let n = Node { role: Role::Heading, ..blank(key_of(&("group", title, y as i32)), r, title) };
        self.parts.note(n);
        y + 30.0
    }

    /// A small pill that says a state ("Installed", "Admin"). Returns its width.
    pub fn badge(&mut self, x: f32, cy: f32, words: &str, col: Color) -> f32 {
        let t = self.parts.skin.clone();
        let w = self.text_width(words, Font::SmallBold).ceil() + 16.0;
        let r = rect(x, cy - 10.0, w, 20.0);
        self.fill_round(r, 10.0, col.fade(if t.dark { 0.18 } else { 0.14 }));
        let bg = if t.dark { col.fade(0.18).over(Color::hex(0x242426)) } else { col.fade(0.14).over(WHITE) };
        self.text(words, r, Font::SmallBold, readable(col, bg), Align::Center);
        w
    }

    /// An empty page or list: an icon in a soft circle, a title, a sentence. Returns the y where a button goes.
    pub fn empty(&mut self, r: Rect, icon: &Icon, title: &str, words: &str) -> f32 {
        let t = self.parts.skin.clone();
        let w = r.w.min(420.0);
        let x = r.x + (r.w - w) / 2.0;
        let h = self.text_height(words, w, Font::Body);
        let mut y = r.y + ((r.h - (72.0 + 16.0 + 24.0 + h + 60.0)) / 2.0).max(12.0);
        let seen = self.parts.ease_from(key_of(&("empty", title)), 0, 0.0, 1.0, 0.35);
        let d = rect(r.x + r.w / 2.0 - 36.0, y + (1.0 - seen) * 8.0, 72.0, 72.0);
        self.fill_round(d, 36.0, t.accent.fade(0.14 * seen));
        self.icon(icon, d.centered(30.0, 30.0), self.accent_ink(&t).fade(seen));
        y += 72.0 + 16.0;
        self.text(title, rect(x, y, w, 24.0), Font::Large, t.t1.fade(seen), Align::Center);
        y += 28.0;
        self.text_center(words, rect(x, y, w, h), Font::Body, t.t3.fade(seen));
        y + h + 18.0
    }

    /// A short message at the bottom of the window (on several lines when it is long). It rises when it appears.
    /// Returns its rectangle.
    pub fn toast(&mut self, w: f32, h: f32, icon: Option<&Icon>, words: &str, id: &impl Debug) -> Rect {
        self.toast_box(w, h, icon, words, 0.0, id).0
    }

    /// The same with one action at its end ("Undo"), whose id is `act` and state `st`. Returns the rectangle of the
    /// message and that of the action.
    #[allow(clippy::too_many_arguments)]
    pub fn toast_act(&mut self, w: f32, h: f32, icon: Option<&Icon>, words: &str, action: &str, st: St, id: &impl Debug, act: &impl Debug) -> (Rect, Rect) {
        let aw = self.text_width(action, Font::BodyBold).ceil() + 28.0;
        let (r, k) = self.toast_box(w, h, icon, words, aw + 4.0, id);
        let q = rect(r.right() - aw - 5.0, r.y + (r.h - 30.0) / 2.0, aw, 30.0);
        let key = key_of(act);
        let hot = self.parts.ease_from(key, 0, 0.0, st.hot as u8 as f32, QUICK);
        self.fill_round(q, q.h / 2.0, WHITE.fade((0.12 + 0.1 * hot + if st.down { 0.08 } else { 0.0 }) * k));
        // (the message is dark in both themes)
        let ink = readable(self.parts.skin.accent, Color::hex(0x4a4a4e)).fade(k);
        self.quiet(|c| c.text(action, q, Font::BodyBold, ink, Align::Center));
        self.parts.note(blank(key, q, action));
        (r, q)
    }

    /// The box and the words of a message, `more` wide at its end left free. Returns how far it has appeared too.
    fn toast_box(&mut self, w: f32, h: f32, icon: Option<&Icon>, words: &str, more: f32, id: &impl Debug) -> (Rect, f32) {
        let t = self.parts.skin.clone();
        let pad = if icon.is_some() { 62.0 } else { 40.0 };
        let one = self.text_width(words, Font::BodyBold).ceil() + pad + more;
        let tw = one.min(w - 48.0).min(560.0_f32.max(more + 200.0));
        let long = one > tw;
        let bh = if long { (self.text_height(words, tw - pad - more, Font::BodyBold) + 20.0).min((h - 80.0).max(40.0)) } else { 40.0 };
        let k = self.parts.ease_from(key_of(&("toast", id, words)), 0, 0.0, 1.0, 0.26);
        let r = rect((w - tw) / 2.0, h - 30.0 - bh + 14.0 * (1.0 - k), tw, bh);
        self.fill_round(rect(r.x, r.y + 4.0, r.w, r.h), 20.0, BLACK.fade(0.22 * k));
        self.fill_round(r, 20.0, (if t.dark { Color::hex(0x3a3a3e) } else { Color::hex(0x2a2a2e) }).fade(k));
        self.stroke_round(r, 20.0, WHITE.fade(0.12 * k), 1.0);
        let ink = WHITE.fade(k);
        let mut q = r.inset_xy(20.0, 0.0);
        q.w -= more;
        if let Some(ic) = icon {
            let i = q.cut_left(22.0);
            self.icon(ic, rect(i.x - 2.0, i.y + (bh - 16.0) / 2.0, 16.0, 16.0), ink);
        }
        if long {
            self.text_block(words, rect(q.x, q.y + 10.0, q.w, q.h - 20.0), Font::BodyBold, ink);
        } else {
            self.text(words, q, Font::BodyBold, ink, Align::Left);
        }
        (r, k)
    }

    // ───────────────────────── fields, sliders, bars ─────────────────────────

    /// The frame of a text field (the text itself is the app's or Windows' field). `lit`: it has the keyboard.
    pub fn field(&mut self, r: Rect, name: &str, lit: bool, st: St, id: &impl Debug) {
        let key = key_of(id);
        let t = self.parts.skin.clone();
        let on = self.parts.ease_from(key, 0, lit as u8 as f32, lit as u8 as f32, QUICK);
        let hot = self.parts.ease_from(key, 1, 0.0, st.hot as u8 as f32, QUICK);
        let rad = (r.h / 2.0).min(11.0);
        self.fill_round(r, rad, t.fill.mix(t.fill2, hot * 0.5 * (1.0 - on)));
        self.stroke_round(r, rad, t.ring.mix(t.accent, on), 1.0 + 0.6 * on);
        let n = Node { role: Role::Field, on: lit, off: st.off, ..blank(key, r, name) };
        self.parts.note(n);
    }

    /// A slider along `r` (`v`: 0 to 1). `value`: how its value is written, for screen readers.
    pub fn slider(&mut self, r: Rect, name: &str, value: &str, v: f32, st: St, id: &impl Debug) {
        self.slider_from(r, name, value, v, 0.0, st, id);
    }

    /// The same for a value that goes both ways: the filled part goes from `from` (0 to 1: where the value is zero, marked
    /// by a small line) to `v`.
    #[allow(clippy::too_many_arguments)]
    pub fn slider_from(&mut self, r: Rect, name: &str, value: &str, v: f32, from: f32, st: St, id: &impl Debug) {
        let key = key_of(id);
        let t = self.parts.skin.clone();
        let hot = self.parts.ease_from(key, 0, 0.0, (st.hot || st.down) as u8 as f32, QUICK);
        let v = v.clamp(0.0, 1.0);
        let d = 14.0 + 3.0 * hot;
        let (x0, x1, cy) = (r.x + 8.0, r.right() - 8.0, r.y + r.h / 2.0);
        let x = x0 + (x1 - x0) * v;
        self.fill_round(rect(x0, cy - 2.0, x1 - x0, 4.0), 2.0, t.fill2);
        let z = x0 + (x1 - x0) * from.clamp(0.0, 1.0);
        self.fill_round(rect(x.min(z), cy - 2.0, (x - z).abs(), 4.0), 2.0, if st.off { t.t4 } else { t.accent });
        if from > 0.0 && from < 1.0 {
            self.fill_round(rect(z - 1.0, cy - 5.0, 2.0, 10.0), 1.0, t.t3.fade(0.7));
        }
        self.fill_round(rect(x - d / 2.0, cy - d / 2.0 + 1.0, d, d), d / 2.0, BLACK.fade(0.25));
        let knob = rect(x - d / 2.0, cy - d / 2.0, d, d);
        self.fill_round(knob, d / 2.0, WHITE);
        if !t.dark {
            // (white on a white card: a thin ring shows where it is)
            self.stroke_round(knob, d / 2.0, BLACK.fade(0.18), 1.0);
        }
        let n = Node { role: Role::Slider, off: st.off, value: value.to_string(), part: v, at: pt(x, cy), ..blank(key, rect(x0, r.y, x1 - x0, r.h), name) };
        self.parts.note(n);
    }

    /// A progress bar (`v`: 0 to 1), which follows its value smoothly.
    pub fn progress(&mut self, r: Rect, v: f32, id: &impl Debug) {
        let t = self.parts.skin.clone();
        let v = self.parts.ease_from(key_of(id), 0, v.clamp(0.0, 1.0), v.clamp(0.0, 1.0), 0.3);
        self.fill_round(r, r.h / 2.0, t.fill2);
        if v > 0.0 {
            self.fill_round(rect(r.x, r.y, (r.w * v).max(r.h), r.h), r.h / 2.0, t.accent);
        }
    }

    /// The scroll bar of an area whose content is `content` high and scrolled by `top`. Thin, wider under the pointer.
    /// Returns the strip to register in `Hits`, or None when everything fits.
    pub fn scroll_bar(&mut self, area: Rect, content: f32, top: f32, st: St, id: &impl Debug) -> Option<Rect> {
        let max = content - area.h;
        if max <= 0.5 || area.h < 40.0 {
            return None;
        }
        let t = self.parts.skin.clone();
        let hot = self.parts.ease_from(key_of(id), 0, 0.0, (st.hot || st.down) as u8 as f32, QUICK);
        let h = (area.h * area.h / content).max(36.0);
        let y = area.y + (area.h - h) * (top / max).clamp(0.0, 1.0);
        let w = 4.0 + 4.0 * hot;
        self.fill_round(rect(area.right() - w - 3.0, y + 2.0, w, h - 4.0), w / 2.0, t.t3.fade(0.45 + 0.35 * hot));
        Some(rect(area.right() - 14.0, area.y, 14.0, area.h))
    }

    // ───────────────────────── the window's own furniture ─────────────────────────

    /// The three buttons of the window (minimise, maximise or restore, close) at the top right. `hot`: the one under
    /// the pointer (0, 1, 2). Returns their rectangles.
    pub fn window_buttons<T: Debug>(&mut self, w: f32, maximized: bool, active: bool, hot: Option<usize>, ids: &[T; 3]) -> [Rect; 3] {
        let t = self.parts.skin.clone();
        let names = [Word::Minimize, if maximized { Word::Restore } else { Word::Maximize }, Word::Close].map(word);
        let glyphs = ['\u{E921}', if maximized { '\u{E923}' } else { '\u{E922}' }, '\u{E8BB}'];
        std::array::from_fn(|i| {
            let r = rect(w - (3 - i) as f32 * CAPTION_W, 0.0, CAPTION_W, CAPTION_H);
            let key = key_of(&ids[i]);
            let h = self.parts.ease_from(key, 0, 0.0, (hot == Some(i)) as u8 as f32, 0.1);
            self.fill(r, if i == 2 { t.close_hover.fade(h) } else { t.fill.fade(h) });
            let ink = if active { t.t1 } else { t.t3 };
            self.glyph(glyphs[i], r, if i == 2 { ink.mix(WHITE, h) } else { ink });
            // (Tab does not stop there, as in every Windows program: Alt+F4 and Win+arrows do the same)
            let n = Node { role: Role::Text, ..blank(key, r, names[i]) };
            self.parts.note(n);
            r
        })
    }

    /// The logo (drawn by the app under the key `logo`) and the name of the app at the top left of a sidebar or a title bar.
    pub fn app_name(
        &mut self,
        x: f32,
        w: f32,
        name: &str,
        active: bool,
        logo: u64,
        make: impl FnOnce() -> Option<windows::Win32::Graphics::Imaging::IWICBitmapSource>,
    ) {
        let t = self.parts.skin.clone();
        self.image(logo, rect(x, (TITLE_H - 20.0) / 2.0, 20.0, 20.0), if active { 1.0 } else { 0.6 }, make);
        self.text(name, rect(x + 30.0, 0.0, w - 30.0, TITLE_H), Font::BodyBold, if active { t.t1 } else { t.t3 }, Align::Left);
    }

    /// The sidebar's background, with its line on the right.
    pub fn sidebar(&mut self, h: f32) {
        let t = self.parts.skin.clone();
        self.fill(rect(0.0, 0.0, SIDEBAR_W, h), t.bg2);
        self.vline(SIDEBAR_W, 0.0, h, t.sep);
    }

    /// The size a menu wants.
    pub fn menu_size(&mut self, items: &[MenuItem]) -> (f32, f32) {
        let mut w = 176.0f32;
        let mut h = 12.0;
        for i in items {
            let keys = if i.keys.is_empty() { 0.0 } else { self.text_width(i.keys, Font::Small) + 28.0 };
            w = w.max(self.text_width(i.label, Font::Body) + 44.0 + 14.0 + keys);
            h += if i.label.is_empty() { 9.0 } else { MENU_ROW };
        }
        (w.ceil(), h)
    }

    /// The frame of a small window opened over the page (a colour, a date, a list of fonts), like a menu's, for contents
    /// the app draws itself in the rectangle returned. What is under it is no longer reached by Tab.
    pub fn popover(&mut self, r: Rect, id: &impl Debug) -> Rect {
        self.pop_frame(r, -6.0, key_of(&("popover", id)))
    }

    /// `from`: how far it comes from when it opens.
    fn pop_frame(&mut self, r: Rect, from: f32, key: u64) -> Rect {
        let t = self.parts.skin.clone();
        let k = self.parts.ease_from(key, 0, 0.0, 1.0, 0.12);
        self.parts.floor = self.parts.nodes.len();
        self.parts.here = None;
        let b = r.offset(0.0, (1.0 - k) * from);
        self.soft_shadow(b, 13.0, 14.0, 0.2 * k);
        self.fill_round(b, 13.0, (if t.dark { Color::hex(0x2e2e32) } else { WHITE }).fade(0.4 + 0.6 * k));
        self.stroke_round(b, 13.0, t.ring, 1.0);
        b
    }

    /// A menu opened at `at`, kept inside the window (`view`: its width and height). What is under it is no longer reached by Tab. Returns the
    /// rectangle of each entry (empty for a line of separation).
    pub fn menu<T: Debug>(&mut self, at: Pt, view: (f32, f32), items: &[MenuItem], hot: Option<usize>, ids: &[T]) -> Vec<Rect> {
        let ((x, y), (w, h)) = ((at.x, at.y), view);
        let t = self.parts.skin.clone();
        let (mw, mh) = self.menu_size(items);
        let mw = mw.min(w - 16.0);
        let x = x.min(w - mw - 8.0).max(8.0);
        let up = y + mh > h - 8.0;
        // (above its button when there is room, else as low as the window allows)
        let y = match (up, y - mh >= 8.0) {
            (false, _) => y,
            (true, true) => y - mh,
            (true, false) => (h - 8.0 - mh).max(8.0),
        };
        let b = self.pop_frame(rect(x, y, mw, mh), if up { 6.0 } else { -6.0 }, key_of(&("menu", x as i32, y as i32)));
        let mut yy = b.y + 6.0;
        let mut out = Vec::with_capacity(items.len());
        for (i, it) in items.iter().enumerate() {
            if it.label.is_empty() {
                self.hline(b.x + 12.0, yy + 4.0, b.w - 24.0, t.sep);
                yy += 9.0;
                out.push(Rect::default());
                continue;
            }
            let r = rect(b.x + 6.0, yy, b.w - 12.0, MENU_ROW);
            yy += MENU_ROW;
            let on = hot == Some(i) && !it.off;
            let red = it.danger && !it.off;
            if on {
                self.fill_round(r, 8.0, if red { t.red.fade(0.2) } else { t.fill });
            }
            let ink = if it.off {
                t.t4
            } else if red {
                readable(t.red, if t.dark { Color::hex(0x2e2e32) } else { WHITE })
            } else {
                t.t1
            };
            self.quiet(|c| {
                if it.ticked {
                    c.icon(&icons::CHECK, rect(r.x + 9.0, r.y + 9.0, 14.0, 14.0), c.accent_ink(&t));
                } else if let Some(ic) = it.icon {
                    c.icon(ic, rect(r.x + 9.0, r.y + 8.0, 16.0, 16.0), if red { ink } else { t.t2 });
                }
                c.text(it.label, rect(r.x + 34.0, r.y, r.w - 44.0, r.h), Font::Body, ink, Align::Left);
                c.text(it.keys, rect(r.x + 34.0, r.y, r.w - 44.0, r.h), Font::Small, t.t3, Align::Right);
            });
            let n = Node { on: it.ticked, off: it.off, value: it.keys.to_string(), ..blank(key_of(&ids[i]), r, it.label) };
            self.parts.note(n);
            if on {
                self.here(&ids[i]);
            }
            out.push(r);
        }
        out
    }

    // ───────────────────────── dialogs ─────────────────────────

    /// The veil under a dialog. What was drawn before it is no longer reached by Tab nor read.
    pub fn veil(&mut self, w: f32, h: f32, id: &impl Debug) -> f32 {
        let k = self.parts.ease_from(key_of(&("veil", id)), 0, 0.0, 1.0, 0.18);
        self.fill(rect(0.0, 0.0, w, h), BLACK.fade((if self.parts.skin.dark { 0.55 } else { 0.32 }) * k));
        self.parts.floor = self.parts.nodes.len();
        self.parts.here = None;
        k
    }

    /// A dialog's sheet in the middle of the window, over the veil. It rises by a few pixels when it opens; its
    /// contents are placed in the rectangle returned.
    pub fn sheet(&mut self, w: f32, h: f32, sw: f32, sh: f32, id: &impl Debug) -> Rect {
        let k = self.veil(w, h, id);
        self.sheet_at(rect(((w - sw) / 2.0).round(), ((h - sh) / 2.0).round(), sw, sh), k)
    }

    /// The same sheet at a place chosen by the app, after [`Canvas::veil`] (`k`: what it returned).
    pub fn sheet_at(&mut self, r: Rect, k: f32) -> Rect {
        let t = self.parts.skin.clone();
        let r = r.offset(0.0, ((1.0 - k) * 10.0).round());
        self.soft_shadow(r, 18.0, 20.0, 0.26 * k);
        self.fill_round(r, 18.0, if t.dark { Color::hex(0x2a2a2d) } else { Color::hex(0xfbfbfd) });
        self.stroke_round(r, 18.0, t.ring, 1.0);
        r
    }

    // ───────────────────────── what the window draws over the app ─────────────────────────

    /// The ring around the control the keyboard is on.
    pub(crate) fn focus_ring(&mut self, n: &Node) {
        let t = self.parts.skin.clone();
        let q = n.rect.inset(-3.0);
        let rad = match n.role {
            Role::Button | Role::Toggle | Role::Choice if q.h <= 46.0 => q.h / 2.0,
            Role::Item => CARD_R.min(q.h / 2.0),
            _ => 11.0f32.min(q.h / 2.0),
        };
        if let Some(c) = n.clip {
            self.clip(c.inset(-3.0));
        }
        self.stroke_round(q.inset(-1.0), rad + 1.0, if t.dark { BLACK.fade(0.6) } else { WHITE.fade(0.9) }, 1.0);
        self.stroke_round(q, rad, self.accent_ink(&t), 2.0);
        if n.clip.is_some() {
            self.unclip();
        }
    }

    /// A tooltip under (or over) the control it explains.
    pub(crate) fn tooltip(&mut self, n: &Node, w: f32, h: f32) {
        let t = self.parts.skin.clone();
        let tw = (self.text_width(&n.name, Font::Small).ceil() + 20.0).min(w - 16.0);
        let x = (n.rect.x + (n.rect.w - tw) / 2.0).clamp(8.0, (w - tw - 8.0).max(8.0));
        let below = n.rect.bottom() + 8.0;
        let y = if below + 28.0 > h - 4.0 { n.rect.y - 36.0 } else { below };
        let r = rect(x, y, tw, 28.0);
        self.fill_round(rect(r.x, r.y + 3.0, r.w, r.h), 8.0, BLACK.fade(0.2));
        self.fill_round(r, 8.0, if t.dark { Color::hex(0x3c3c41) } else { Color::hex(0x2a2a2e) });
        self.stroke_round(r, 8.0, WHITE.fade(0.12), 1.0);
        let name = n.name.clone();
        self.quiet(|c| c.text(&name, r.inset_xy(10.0, 0.0), Font::Small, WHITE, Align::Left));
    }
}

/// The control Tab goes to from `from` (its key), `back`ward or not, among those from `floor` on: in the order they were
/// drawn; a group of choices counts for one (its chosen one).
pub(crate) fn next_focus(nodes: &[Node], floor: usize, from: Option<u64>, back: bool) -> Option<u64> {
    let mut list: Vec<&Node> = nodes
        .get(floor..)
        .unwrap_or_default()
        .iter()
        .filter(|n| n.focusable())
        // (a group of choices is one stop: its chosen one, else its first)
        .filter(|n| {
            n.group == 0
                || nodes.iter().find(|o| o.group == n.group && o.on).or_else(|| nodes.iter().find(|o| o.group == n.group)).is_some_and(|o| o.key == n.key)
        })
        .filter(|n| n.list != Some(false))
        .collect();
    // (the sidebar first, whatever the order of drawing)
    list.sort_by_key(|n| n.role != Role::Tab);
    // (the same button drawn twice is one stop: from the second, Tab would go back to what follows the first)
    let mut seen = std::collections::HashSet::new();
    list.retain(|n| seen.insert(n.key));
    if list.is_empty() {
        return None;
    }
    let group = from.and_then(|k| nodes.iter().find(|n| n.key == k)).map_or(0, |n| n.group);
    let at = list.iter().position(|n| Some(n.key) == from || (group != 0 && n.group == group));
    let i = match (at, back) {
        (None, false) => 0,
        (None, true) => list.len() - 1,
        (Some(i), false) => (i + 1) % list.len(),
        (Some(i), true) => (i + list.len() - 1) % list.len(),
    };
    Some(list[i].key)
}

/// The choice beside `from` in its group (arrow keys).
pub(crate) fn next_choice(nodes: &[Node], from: u64, back: bool) -> Option<u64> {
    let n = nodes.iter().find(|n| n.key == from)?;
    let list: Vec<&Node> = nodes.iter().filter(|o| o.group == n.group && !o.off).collect();
    let i = list.iter().position(|o| o.key == from)? as isize + if back { -1 } else { 1 };
    list.get(usize::try_from(i).ok()?).map(|o| o.key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(key: u64, role: Role, group: u64, on: bool) -> Node {
        Node { role, group, on, ..blank(key, rect(0.0, 0.0, 10.0, 10.0), "x") }
    }

    #[test]
    fn the_same_button_twice_never_makes_a_loop() {
        let v = [n(1, Role::Button, 0, false), n(2, Role::Button, 0, false), n(1, Role::Button, 0, false), n(3, Role::Button, 0, false)];
        let mut at = None;
        let went: Vec<u64> = (0..4)
            .map(|_| {
                at = next_focus(&v, 0, at, false);
                at.unwrap()
            })
            .collect();
        assert_eq!(went, [1, 2, 3, 1]);
        // and a screen reader is told of it once
        assert_eq!(crate::access::told(&v, 0).iter().map(|n| n.key).collect::<Vec<_>>(), [1, 2, 3]);
    }

    #[test]
    fn a_name_cut_short_is_read_once() {
        let words = |key, role, tip, s: &str| Node { role, tip, ..blank(key, rect(0.0, 0.0, 10.0, 10.0), s) };
        let v = [words(1, Role::Item, false, "A long name, Monday"), words(2, Role::Text, true, "A long name"), words(3, Role::Text, true, "Rename")];
        assert_eq!(crate::access::told(&v, 0).iter().map(|n| n.key).collect::<Vec<_>>(), [1, 3]);
    }

    #[test]
    fn ids_keep_their_number() {
        #[derive(Debug)]
        #[allow(dead_code)] // (read by Debug only)
        enum Hit {
            A(usize),
            B,
        }
        assert_eq!(key_of(&Hit::A(3)), key_of(&Hit::A(3)));
        assert_ne!(key_of(&Hit::A(3)), key_of(&Hit::A(4)));
        assert_ne!(key_of(&Hit::A(3)), key_of(&Hit::B));
    }

    #[test]
    fn tab_goes_round_and_stays_in_the_dialog() {
        let mut v = vec![n(1, Role::Button, 0, false), n(2, Role::Text, 0, false), n(3, Role::Toggle, 0, true)];
        // three choices: one stop, the chosen one
        v.extend([n(4, Role::Choice, 9, false), n(5, Role::Choice, 9, true), n(6, Role::Choice, 9, false)]);
        assert_eq!(next_focus(&v, 0, None, false), Some(1));
        assert_eq!(next_focus(&v, 0, Some(1), false), Some(3));
        assert_eq!(next_focus(&v, 0, Some(3), false), Some(5));
        assert_eq!(next_focus(&v, 0, Some(6), false), Some(1), "from another choice of the group");
        assert_eq!(next_focus(&v, 0, Some(1), true), Some(5));
        assert_eq!(next_choice(&v, 5, false), Some(6));
        assert_eq!(next_choice(&v, 6, false), None);
        assert_eq!(next_choice(&v, 5, true), Some(4));
        // a dialog opens over them: only its controls
        let floor = v.len();
        v.extend([n(7, Role::Button, 0, false), n(8, Role::Button, 0, false)]);
        assert_eq!(next_focus(&v, floor, Some(1), false), Some(7));
        assert_eq!(next_focus(&v, floor, Some(8), false), Some(7));
        v[floor].off = true;
        assert_eq!(next_focus(&v, floor, None, false), Some(8), "a control that cannot be used is passed over");
        assert_eq!(next_focus(&[], 0, None, false), None);
        // choices with none chosen: one stop too, and Tab goes on after it
        let v = vec![n(1, Role::Choice, 9, false), n(2, Role::Choice, 9, false), n(3, Role::Button, 0, false)];
        assert_eq!(next_focus(&v, 0, None, false), Some(1));
        assert_eq!(next_focus(&v, 0, Some(1), false), Some(3));
        assert_eq!(next_focus(&v, 0, Some(2), false), Some(3));
        // a list with its own keys: one stop, its current row
        let mut v = vec![n(1, Role::Button, 0, false), n(2, Role::Item, 0, false), n(3, Role::Item, 0, false), n(4, Role::Button, 0, false)];
        (v[1].list, v[2].list) = (Some(false), Some(true));
        assert_eq!(next_focus(&v, 0, Some(1), false), Some(3));
        assert_eq!(next_focus(&v, 0, Some(3), false), Some(4));
        // the sidebar comes first even when it is drawn last
        let v = vec![n(1, Role::Button, 0, false), n(2, Role::Tab, 0, true)];
        assert_eq!(next_focus(&v, 0, None, false), Some(2));
        assert_eq!(next_focus(&v, 0, Some(2), false), Some(1));
    }

    #[test]
    fn words_can_be_read_on_every_colour() {
        for hex in [0x0a84ff, 0x30d158, 0xff453a, 0xff9f0a, 0x22d3ee, 0xf59e0b, 0xfacc15, 0x8184f8, 0xec4899, 0x2dd4bf, 0xffffff, 0x000000] {
            let c = Color::hex(hex);
            assert!(contrast(ink_on(c), c) >= 2.6, "{hex:06x}");
            for bg in [0x1c1c1e, 0x2a2a2d, 0xf2f2f7, 0xffffff] {
                assert!(contrast(readable(c, Color::hex(bg)), Color::hex(bg)) >= 4.5, "{hex:06x} on {bg:06x}");
            }
        }
        assert_eq!(ink_on(Color::hex(0xfacc15)), Color::hex(0x10131a));
        assert_eq!(ink_on(Color::hex(0x0a84ff)), Color::hex(0xffffff));
    }

    #[test]
    fn a_movement_arrives_and_stops() {
        let mut p = Parts { motion: true, ..Parts::default() };
        p.begin();
        assert_eq!(p.ease_from(1, 0, 0.0, 0.0, 0.2), 0.0);
        p.end();
        let mut images = 0;
        loop {
            p.begin();
            p.dt = 1.0 / 60.0;
            let v = p.ease_from(1, 0, 0.0, 1.0, 0.2);
            p.end();
            images += 1;
            assert!((0.0..=1.0).contains(&v) && images < 60);
            if !p.moving {
                assert_eq!(v, 1.0);
                break;
            }
        }
        assert!(images > 8, "it is seen: {images} images");
        // no movement wanted: at once
        p.motion = false;
        p.begin();
        assert_eq!(p.ease_from(1, 0, 0.0, 0.0, 0.2), 0.0);
        assert!(!p.moving);
        // a control not drawn is forgotten
        p.end();
        p.begin();
        p.end();
        assert!(p.anims.is_empty());
    }
}
