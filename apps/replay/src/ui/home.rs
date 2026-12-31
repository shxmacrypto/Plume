//! The library: every clip, by day, with what can be done with one or several of them.
//!
//! What is shown (which clips, in which order, on which lines) is made again only when the clips, the search, the day or
//! what was chosen in the sidebar change; an image only draws the lines in sight.

use super::{
    Core, Do, Page, Pick, State, Then, Where,
    kit::{Board, Did, Menu, MenuLine, Menued, Scroll, item},
};
use crate::{
    draw::{self, ic},
    files::{self, When},
    i18n::{self, fill, french, tr},
    keys::{Held, Hotkey},
    library::{Clip, Refused},
    ops,
};
use plume_ui::{
    Align, Btn, Canvas, Color, Cursor, Cx, Event, Font, PaintCx, Pt, Rect, St,
    dates::{self, cap},
    edit::EditStyle,
    icons::{self, Icon},
    lang::Lang,
    parts::{self, BTN_H, BTN_SMALL_H, CARD_R, FIELD_H, PAGE_PAD, TITLE_H, ink_on},
    pt, rect,
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    time::{Duration, Instant},
};

const WHITE: Color = Color::hex(0xffffff);
const BLACK: Color = Color::hex(0x000000);

/// Between two pictures, and how far a card goes past its picture on every side.
const GAP: f32 = 18.0;
const PAD: f32 = 6.0;
/// Between two lines of cards.
const ROW_GAP: f32 = 10.0;
/// Under a picture: the title, then the time.
const WORDS_H: f32 = 42.0;
/// The title of a day, and what separates it from the day before.
const DAY_H: f32 = 32.0;
const DAY_GAP: f32 = 8.0;
/// The widest and the narrowest picture.
const WIDE: f32 = 300.0;
const NARROW: f32 = 220.0;
const PIC_R: f32 = 8.0;
/// Between the title of the page and the clips.
const HEAD_H: f32 = 50.0;
/// The bar of what is selected, and what it keeps free around it.
const BAR_H: f32 = 52.0;
const BAR_GAP: f32 = 16.0;
/// The pointer goes this far before a card is dragged out.
const DRAG: f32 = 6.0;
/// How long a new clip stays lit.
const LIT: Duration = Duration::from_millis(2500);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Card(u64),
    Tick(u64),
    Star(u64),
    Search,
    Clear,
    /// A clip came while the pointer was over the others: shows it.
    New,
    // the empty page
    Try,
    On,
    // ("Settings" is that of the sidebar)
    ToSettings,
    // the bar at the bottom
    Bar,
    Copy,
    Small,
    Reveal,
    Bin,
    Unselect,
    Stop,
}

/// What a line of the menu does, to the clips it was opened for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    Open,
    Copy,
    Small,
    Star(bool),
    Rename,
    Reveal,
    Cut,
    Bin,
}

/// Which text field is open.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Field {
    #[default]
    No,
    Search,
    Name,
}

/// A clip being renamed.
struct Naming {
    id: u64,
    text: String,
    why: Option<Refused>,
}

/// A clip shown: its number, and where it is in the library's list.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Item {
    id: u64,
    at: usize,
    day: i64,
}

/// A line of the page, from the top of its contents: the title of a day, or cards side by side.
#[derive(Clone, Debug, Default, PartialEq)]
struct Line {
    y: f32,
    h: f32,
    day: String,
    first: usize,
    n: usize,
}

/// What the list was made from.
#[derive(Clone, Debug, Default, PartialEq)]
struct View {
    pick: Pick,
    query: String,
    today: i64,
}

#[derive(Default)]
pub struct Home {
    board: Board<Hit>,
    scroll: Scroll,
    menu: Option<(Menu<Act>, Vec<u64>)>,

    // what is shown
    lib: Option<(u64, PathBuf)>,
    view: View,
    items: Vec<Item>,
    lines: Vec<Line>,
    bytes: u64,
    width: f32,
    /// The clips known at the last look, and since when they are.
    known: HashSet<u64>,
    since: Option<Instant>,
    lit: Vec<(u64, Instant)>,
    /// New clips are there, but showing them would move what is being pointed at.
    waiting: bool,
    /// The folder is being read since then.
    reading: Option<Instant>,

    // what is selected, and where the keyboard is
    sel: HashSet<u64>,
    sel_bytes: u64,
    anchor: Option<u64>,
    cur: Option<u64>,
    /// The keyboard moves among the cards: its ring is drawn.
    keyed: bool,
    /// The card drawn as the stop of Tab.
    stop: Option<u64>,
    /// One of the cards was opened: the page comes back to it.
    opened: bool,

    field: Field,
    field_at: Rect,
    query: String,
    naming: Option<Naming>,
    pointer: Option<Pt>,
    press: Option<(u64, Pt)>,
    bar: bool,
    /// The bar as it was last, while it goes away.
    bar_words: String,
    bar_one: bool,
}

// ---- days, words, places: nothing here depends on the window ----

/// The days from 1970 to a date.
fn day_of(w: &When) -> i64 {
    let (y, m) = if w.mo <= 2 { (w.y - 1, w.mo as i64 + 9) } else { (w.y, w.mo as i64 - 3) };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * m + 2) / 5 + w.d as i64 - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// "Today", "Yesterday", "Monday", then the date, with its year when it is another one.
fn day_title(l: Lang, w: &When, now: &When) -> String {
    let day = day_of(w);
    match day_of(now) - day {
        0 => cap(dates::today(l)),
        1 => cap(dates::yesterday(l)),
        // (1970 began on a Thursday)
        2..=6 => cap(dates::day(l, (day + 3).rem_euclid(7) as u32)),
        _ if w.y == now.y => cap(&dates::day_month(l, w.d, w.mo)),
        _ => cap(&dates::date(l, w.d, w.mo, w.y)),
    }
}

/// Small letters without their accents: "pokemon" finds "Pokémon".
fn plain(s: &str) -> String {
    let bare = |c: char| match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ą' => 'a',
        'ç' | 'ć' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'ę' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ı' => 'i',
        'ł' => 'l',
        'ñ' | 'ń' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
        'ś' | 'ş' => 's',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' => 'z',
        'ğ' => 'g',
        '’' => '\'',
        c => c,
    };
    // (the dot a Turkish İ leaves behind)
    s.to_lowercase().chars().filter(|c| *c != '\u{307}').map(bare).collect()
}

/// Every word of the search (already plain) is in the title or in the name of the game.
fn answers(k: &Clip, words: &[String]) -> bool {
    words.is_empty() || {
        let s = plain(&k.title) + "\n" + &plain(&k.game);
        words.iter().all(|w| s.contains(w))
    }
}

fn words_of(query: &str) -> Vec<String> {
    plain(query).split_whitespace().map(String::from).collect()
}

/// This clip is on the page: it is part of what was chosen in the sidebar, and it answers the search.
fn shows(pick: &Pick, words: &[String], k: &Clip) -> bool {
    let chosen = match pick {
        Pick::All => true,
        Pick::Stars => k.star,
        Pick::Game(g) => k.game == *g,
    };
    chosen && answers(k, words)
}

/// How many cards side by side in a width, and how wide each picture is: as large as they may be.
fn grid(w: f32) -> (usize, f32) {
    let wide = |n: usize| (w - (n - 1) as f32 * GAP) / n as f32;
    let n = ((w + GAP) / (WIDE + GAP)).ceil().max(1.0) as usize;
    let n = if n > 1 && wide(n) < NARROW { n - 1 } else { n };
    (n, wide(n))
}

fn picture_h(cw: f32) -> f32 {
    (cw * 9.0 / 16.0).round()
}

/// The lines of a page `w` wide. `title`: the name of the day of a clip.
fn lay(items: &[Item], w: f32, title: impl Fn(usize) -> String) -> Vec<Line> {
    let (cols, cw) = grid(w);
    let h = PAD + picture_h(cw) + WORDS_H + PAD;
    let (mut out, mut y, mut i) = (vec![], 0.0, 0);
    while i < items.len() {
        let end = i + items[i..].iter().take_while(|k| k.day == items[i].day).count();
        if i > 0 {
            y += DAY_GAP;
        }
        out.push(Line { y, h: DAY_H, day: title(i), first: i, n: 0 });
        y += DAY_H;
        while i < end {
            let n = (end - i).min(cols);
            out.push(Line { y, h, day: String::new(), first: i, n });
            y += h + ROW_GAP;
            i += n;
        }
    }
    out
}

/// The line of cards that holds this clip.
fn line_of(lines: &[Line], i: usize) -> Option<usize> {
    let k = lines.partition_point(|l| l.first <= i).checked_sub(1)?;
    (i < lines[k].first + lines[k].n).then_some(k)
}

/// Where a key takes the ring from the clip `i`. `page`: how much of the contents is in sight.
fn step(lines: &[Line], i: usize, vk: u16, page: f32) -> usize {
    let Some(k) = line_of(lines, i) else { return 0 };
    let last = lines.last().map_or(0, |l| l.first + l.n - 1);
    let col = i - lines[k].first;
    let on = |l: &Line| l.first + col.min(l.n - 1);
    let up = |to: f32| lines[..k].iter().filter(|l| l.n > 0 && l.y >= to).map(&on).next();
    let down = |to: f32| lines[k + 1..].iter().rev().filter(|l| l.n > 0 && l.y <= to).map(&on).next();
    let (next, before) = (lines[k + 1..].iter().find(|l| l.n > 0).map(on), lines[..k].iter().rev().find(|l| l.n > 0).map(on));
    match vk {
        0x25 => i.saturating_sub(1),
        0x27 => (i + 1).min(last),
        0x26 => before.unwrap_or(i),
        0x28 => next.unwrap_or(i),
        0x21 => up(lines[k].y - page).or(before).unwrap_or(0),
        0x22 => down(lines[k].y + page).filter(|n| *n != i).or(next).unwrap_or(last),
        0x24 => 0,
        0x23 => last,
        _ => i,
    }
}

fn why(r: Refused) -> &'static str {
    match r {
        Refused::Empty => tr("Type a name."),
        Refused::Taken => tr("Another clip has this name."),
        Refused::Busy => tr("The file is in use: try again."),
        Refused::Gone => tr("This clip is no longer there."),
    }
}

fn lang() -> Lang {
    dates::lang(french())
}

/// The key that saves, as it is shown (None: there is none).
fn save_key(core: &Core) -> Option<String> {
    Hotkey::parse(&core.set.key_save).map(|k| k.label()).filter(|_| core.live.key != Held::None)
}

impl Home {
    // ---- what is shown ----

    fn clip<'a>(&self, core: &'a Core, i: usize) -> Option<&'a Clip> {
        let k = self.items.get(i)?;
        core.library.clips().get(k.at).filter(|c| c.id == k.id).or_else(|| core.library.get(k.id))
    }

    fn place(&self, id: u64) -> Option<usize> {
        self.items.iter().position(|k| k.id == id)
    }

    /// The pointer is among the cards, or something is open over one of them: they stay where they are.
    fn pointed(&self) -> bool {
        !self.items.is_empty() && (self.pointer.is_some_and(|p| self.scroll.area.contains(p)) || self.menu.is_some() || self.naming.is_some())
    }

    /// Makes the list again if what it is made from changed.
    fn refresh(&mut self, core: &mut Core) {
        let now = When::now();
        let today = day_of(&now);
        if self.view.pick != core.pick && self.lib.is_some() {
            // (another choice in the sidebar shows everything it holds)
            self.query.clear();
        }
        let same_view = self.view.pick == core.pick && self.view.query == self.query && self.view.today == today;
        let l = &core.library;
        if l.ready() && self.since.is_none() {
            self.since = Some(Instant::now());
        }
        let same_lib = self.lib.as_ref().is_some_and(|(v, f)| *v == l.version() && f == l.folder());
        if same_lib && same_view {
            if self.waiting && !self.pointed() {
                self.build(core, &now, true);
            }
            return;
        }
        let mut keep = same_view;
        if !same_lib {
            if self.lib.as_ref().is_some_and(|(_, f)| f != l.folder()) {
                self.known.clear();
                self.since = l.ready().then(Instant::now);
                keep = false;
            }
            let ids: HashSet<u64> = l.clips().iter().map(|k| k.id).collect();
            let new: Vec<u64> = ids.difference(&self.known).copied().collect();
            // (a clip that was just made, not a folder that is being read)
            let fresh = self.since.is_some_and(|t| t.elapsed() > Duration::from_secs(1)) && (1..=3).contains(&new.len());
            let gone = self.known.iter().any(|id| !ids.contains(id));
            self.known = ids;
            self.lib = Some((l.version(), l.folder().into()));
            if fresh {
                self.lit.extend(new.iter().map(|id| (*id, Instant::now())));
                // (one that this page does not show changes nothing here)
                let words = words_of(&self.query);
                self.waiting |= l.clips().iter().any(|k| new.contains(&k.id) && shows(&core.pick, &words, k));
            }
            if self.waiting && !gone && same_view && self.pointed() {
                let at: HashMap<u64, usize> = l.clips().iter().enumerate().map(|(i, k)| (k.id, i)).collect();
                for k in &mut self.items {
                    k.at = at.get(&k.id).copied().unwrap_or(k.at);
                }
                return;
            }
        }
        self.build(core, &now, keep);
    }

    /// `keep`: what is in sight stays there.
    fn build(&mut self, core: &mut Core, now: &When, keep: bool) {
        if std::mem::take(&mut self.waiting) {
            // (they are lit from the moment they are seen)
            self.lit.iter_mut().for_each(|l| l.1 = Instant::now());
        }
        let anchor = if keep { self.first_seen() } else { None };
        let l = &core.library;
        if let Pick::Game(g) = &core.pick
            && l.ready()
            && !l.lost()
            && !l.clips().iter().any(|k| k.game == *g)
        {
            // (its last clip is gone: the sidebar no longer has it either)
            core.pick = Pick::All;
        }
        let l = &core.library;
        self.view = View { pick: core.pick.clone(), query: self.query.clone(), today: day_of(now) };
        let words = words_of(&self.query);
        let shown = l.clips().iter().enumerate().filter(|(_, k)| shows(&core.pick, &words, k));
        self.items = shown.map(|(at, k)| Item { id: k.id, at, day: day_of(&k.when) }).collect();
        self.bytes = self.items.iter().map(|k| l.clips()[k.at].size).sum();
        self.arrange(core, now);
        // (what is no longer in sight is not acted on)
        let shown: HashSet<u64> = self.items.iter().map(|k| k.id).collect();
        self.sel.retain(|id| shown.contains(id));
        self.weigh(core);
        self.cur = self.cur.filter(|id| shown.contains(id));
        self.anchor = self.anchor.filter(|id| shown.contains(id));
        if !keep {
            self.scroll.top = 0.0;
        }
        self.back_to(anchor);
    }

    fn arrange(&mut self, core: &Core, now: &When) {
        let l = lang();
        self.lines = lay(&self.items, self.width, |i| self.clip(core, i).map(|k| day_title(l, &k.when, now)).unwrap_or_default());
        self.scroll.content = self.height();
    }

    /// The first clip in sight, and how far its line is from the top.
    fn first_seen(&self) -> Option<(u64, f32)> {
        let l = self.lines.iter().find(|l| l.n > 0 && l.y + l.h > self.scroll.top)?;
        (self.scroll.top > 0.0).then(|| (self.items[l.first].id, l.y - self.scroll.top))
    }

    fn back_to(&mut self, anchor: Option<(u64, f32)>) {
        if let Some((id, off)) = anchor
            && let Some(k) = self.place(id).and_then(|i| line_of(&self.lines, i))
        {
            self.scroll.top = (self.lines[k].y - off).max(0.0);
        }
    }

    /// How high it all is.
    fn height(&self) -> f32 {
        self.lines.last().map_or(0.0, |l| l.y + l.h) + BAR_GAP + if self.bar { BAR_H + BAR_GAP } else { 0.0 }
    }

    /// Where the card of the clip `i` is in the window.
    fn card_at(&self, i: usize) -> Option<Rect> {
        let l = &self.lines[line_of(&self.lines, i)?];
        let (_, cw) = grid(self.width);
        let a = self.scroll.area;
        Some(rect(a.x + PAGE_PAD - PAD + (i - l.first) as f32 * (cw + GAP), a.y - self.scroll.top + l.y, cw + 2.0 * PAD, l.h))
    }

    /// The field of the name of a card.
    fn name_rect(card: Rect) -> Rect {
        rect(card.x + PAD - 2.0, card.bottom() - PAD - WORDS_H + 3.0, card.w - 2.0 * PAD + 4.0, 26.0)
    }

    fn reveal(&mut self, i: usize) {
        let Some(k) = line_of(&self.lines, i) else { return };
        let l = &self.lines[k];
        // (the first line of a day is shown with its title)
        let top = if k > 0 && self.lines[k - 1].n == 0 { self.lines[k - 1].y } else { l.y - 4.0 };
        let end = l.y + l.h + if self.bar || !self.sel.is_empty() { BAR_H + 2.0 * BAR_GAP } else { 8.0 };
        self.scroll.content = self.height();
        self.scroll.reveal(top, end - top);
    }

    // ---- what is selected ----

    fn weigh(&mut self, core: &Core) {
        self.sel_bytes = if self.sel.is_empty() { 0 } else { core.library.clips().iter().filter(|k| self.sel.contains(&k.id)).map(|k| k.size).sum() };
    }

    fn toggle(&mut self, core: &Core, id: u64) {
        if !self.sel.remove(&id) {
            self.sel.insert(id);
        }
        self.anchor = Some(id);
        self.weigh(core);
    }

    /// Selects from the last one selected to this one.
    fn range(&mut self, core: &Core, id: u64) {
        let from = self.anchor.or(self.cur).and_then(|a| self.place(a));
        let Some(to) = self.place(id) else { return };
        let from = from.unwrap_or(to);
        self.anchor = Some(self.items[from].id);
        self.sel.extend(self.items[from.min(to)..=from.max(to)].iter().map(|k| k.id));
        self.weigh(core);
    }

    fn unselect(&mut self) {
        self.sel.clear();
        self.sel_bytes = 0;
    }

    /// The card with the ring. None once the wheel took it out of sight: nothing is done to a clip that is not seen.
    fn ringed(&self) -> Option<u64> {
        self.cur.filter(|id| self.keyed && self.place(*id).is_some_and(|i| self.seen(i)))
    }

    /// What a key acts on: what is selected, in the order shown, else the card with the ring.
    fn chosen(&self) -> Vec<u64> {
        if self.sel.is_empty() {
            return self.ringed().into_iter().collect();
        }
        self.items.iter().map(|k| k.id).filter(|id| self.sel.contains(id)).collect()
    }

    // ---- what is done with them ----

    fn act(&mut self, act: Act, ids: &[u64], core: &mut Core, cx: &mut Cx) {
        let Some(&id) = ids.first() else { return };
        cx.repaint();
        match act {
            Act::Open => self.open(id, core),
            Act::Copy => ops::copy(core, ids),
            Act::Small => core.ask(Do::Small { id, part: None }),
            Act::Star(on) => {
                for id in ids {
                    core.library.star(*id, on);
                }
            }
            Act::Rename => self.rename(id, core, cx),
            Act::Reveal => ops::reveal(core, id),
            Act::Cut => ops::open_in_cut(core, id),
            Act::Bin => {
                // (the ring goes to the next one that stays)
                let stays = |k: &&Item| !ids.contains(&k.id);
                let at = self.cur.filter(|c| ids.contains(c)).and_then(|c| self.place(c));
                let next = at.and_then(|i| self.items[i..].iter().find(stays).or_else(|| self.items[..i].iter().rev().find(stays)).map(|k| k.id));
                ops::bin(core, ids);
                if at.is_some() {
                    self.cur = next;
                }
            }
        }
    }

    /// A star for all of them, or for none when they all have one.
    fn star(&mut self, ids: &[u64], core: &mut Core, cx: &mut Cx) {
        let on = !ids.iter().all(|id| core.library.get(*id).is_some_and(|k| k.star));
        self.act(Act::Star(on), ids, core, cx);
    }

    fn open(&mut self, id: u64, core: &mut Core) {
        self.cur = Some(id);
        self.opened = true;
        core.ask(Do::Go(Where::Clip(id)));
    }

    fn open_menu(&mut self, id: u64, at: Pt, keyed: bool, core: &Core) {
        let ids: Vec<u64> = if self.sel.contains(&id) { self.items.iter().map(|k| k.id).filter(|i| self.sel.contains(i)).collect() } else { vec![id] };
        self.cur = Some(id);
        let star = !ids.iter().all(|id| core.library.get(*id).is_some_and(|k| k.star));
        let star = item(Some(&ic::STAR), if star { tr("Add to favourites") } else { tr("Remove from favourites") }, Act::Star(star)).keys("F");
        let copy = item(Some(&icons::COPY), tr("Copy"), Act::Copy).keys("Ctrl+C");
        let bin = item(Some(&icons::TRASH), tr("Delete"), Act::Bin).keys(tr("Del")).danger();
        let mut lines: Vec<Option<MenuLine<Act>>> = vec![];
        if ids.len() == 1 {
            lines.push(Some(item(Some(&ic::PLAY), tr("Play"), Act::Open).keys(tr("Enter"))));
            lines.push(None);
            lines.push(Some(copy));
            lines.push(Some(item(Some(&ic::SMALLER), small_label(core), Act::Small).off(core.making.is_some())));
            lines.push(None);
            lines.push(Some(star));
            lines.push(Some(item(Some(&icons::PENCIL), tr("Rename"), Act::Rename).keys("F2")));
            lines.push(None);
            lines.push(Some(item(Some(&icons::FOLDER), tr("Show in folder"), Act::Reveal)));
            if ops::cut_is_there() {
                lines.push(Some(item(Some(&ic::SCISSORS), tr("Open in Plume Cut"), Act::Cut)));
            }
        } else {
            lines.extend([Some(copy), Some(star)]);
        }
        lines.extend([None, Some(bin)]);
        self.menu = Some((Menu::new(at, lines).keyed(keyed), ids));
    }

    // ---- the text fields ----

    fn style(core: &Core, text: &str, select: bool) -> EditStyle {
        let t = &core.theme;
        let select = select.then(|| (0, text.encode_utf16().count()));
        EditStyle { fg: t.t1, bg: t.fill.over(t.bg), size: 13.0, select, placeholder: String::new(), password: false, multiline: false }
    }

    fn search(&mut self, core: &Core, cx: &mut Cx) {
        let Some(r) = self.board.rect_of(&Hit::Search) else { return };
        self.close_field(cx);
        self.field = Field::Search;
        self.field_at = search_text(r);
        let style = EditStyle { placeholder: tr("Search").into(), ..Self::style(core, &self.query, true) };
        cx.window.edit_show(self.field_at, &self.query, &style);
        // (Ctrl+F from the list of games: the keyboard is no longer there)
        cx.window.ring_off();
        cx.repaint();
    }

    fn rename(&mut self, id: u64, core: &mut Core, cx: &mut Cx) {
        let (Some(i), Some(title)) = (self.place(id), core.library.get(id).map(|k| k.title.clone())) else { return };
        self.close_field(cx);
        self.reveal(i);
        let Some(card) = self.card_at(i) else { return };
        self.cur = Some(id);
        self.field = Field::Name;
        self.field_at = Self::name_rect(card).inset_xy(8.0, 1.0);
        cx.window.edit_show(self.field_at, &title, &Self::style(core, &title, true));
        self.naming = Some(Naming { id, text: title, why: None });
        cx.repaint();
    }

    fn close_field(&mut self, cx: &mut Cx) {
        if self.field != Field::No {
            self.field = Field::No;
            cx.window.edit_hide();
            cx.repaint();
        }
        self.naming = None;
    }

    /// Keeps the name typed. False: it is refused, the reason is shown and the field stays.
    fn keep_name(&mut self, core: &mut Core, cx: &mut Cx) -> bool {
        let Some(n) = &mut self.naming else { return true };
        let other = core.library.get(n.id).is_some_and(|k| n.text.trim() != k.title);
        if other && let Err(r) = core.library.rename(n.id, n.text.trim()) {
            n.why = Some(r);
            plume_ui::access::say(cx.window.hwnd, why(r));
            cx.repaint();
            return false;
        }
        self.close_field(cx);
        true
    }

    /// The field is a window of its own, over the page: it is only there while its card is whole in sight.
    fn follow_name(&mut self, core: &Core) {
        let Some(id) = self.naming.as_ref().map(|n| n.id) else { return };
        match self.place(id) {
            Some(i) => {
                if self.card_at(i).is_none_or(|r| r.y < self.scroll.area.y || r.bottom() > self.scroll.area.bottom()) {
                    self.reveal(i);
                }
            }
            // (its file was deleted elsewhere)
            None => {
                self.naming = None;
                self.field = Field::No;
                core.win.edit_hide();
            }
        }
    }

    /// A press or a look elsewhere: the name is kept; one that was already refused is dropped, so that nothing is stuck.
    fn settle_name(&mut self, core: &mut Core, cx: &mut Cx) {
        if self.naming.as_ref().is_some_and(|n| n.why.is_some()) {
            self.close_field(cx);
        } else {
            self.keep_name(core, cx);
        }
    }

    // ---- the keyboard ----

    /// The keyboard is among the cards: its ring is on one of them, or on nothing.
    fn among(&self, cx: &Cx) -> bool {
        cx.window.ring().is_none_or(|k| self.stop.is_some_and(|id| k == parts::key_of(&Hit::Card(id))))
    }

    fn key(&mut self, vk: u16, shift: bool, ctrl: bool, core: &mut Core, cx: &mut Cx) -> bool {
        match (vk, ctrl) {
            (0x46, true) => self.search(core, cx),
            (0x41, true) if !self.items.is_empty() => {
                self.sel = self.items.iter().map(|k| k.id).collect();
                self.weigh(core);
            }
            (0x1B, _) => match () {
                _ if self.naming.is_some() => self.close_field(cx),
                _ if !self.sel.is_empty() => self.unselect(),
                _ if !self.query.is_empty() => self.query.clear(),
                _ if self.keyed => self.keyed = false,
                _ => return false,
            },
            // (a name was refused while the person was in another program: the field is still open)
            _ if self.naming.is_some() => {}
            _ => {
                let among = self.among(cx);
                if among && cx.window.ring().is_some() {
                    // (Tab brought the keyboard here)
                    self.cur = self.stop;
                    self.keyed = true;
                }
                return if among || !self.sel.is_empty() { self.card_key(vk, shift, ctrl, among, core, cx) } else { false };
            }
        }
        true
    }

    fn card_key(&mut self, vk: u16, shift: bool, ctrl: bool, among: bool, core: &mut Core, cx: &mut Cx) -> bool {
        let ids = self.chosen();
        let one = ids.first().copied().filter(|_| ids.len() == 1);
        let ring = self.ringed().filter(|_| among);
        match (vk, ctrl) {
            (0x43, true) => self.act(Act::Copy, &ids, core, cx),
            (0x2E, false) => self.act(Act::Bin, &ids, core, cx),
            (0x46, false) if !ids.is_empty() => self.star(&ids, core, cx),
            (0x71, false) => {
                if let Some(id) = one {
                    self.rename(id, core, cx);
                }
            }
            (0x0D, false) if ring.is_some() => {
                if let Some(id) = ring {
                    self.open(id, core);
                }
            }
            (0x20, false) if ring.is_some() => {
                if let Some(id) = ring {
                    self.toggle(core, id);
                }
            }
            (0x5D, _) | (0x79, false) if vk == 0x5D || shift => {
                if let Some(r) = ring.and_then(|id| self.place(id)).and_then(|i| self.card_at(i)) {
                    self.open_menu(ring.unwrap_or_default(), pt(r.x + r.w / 2.0, r.y + r.h / 3.0), true, core);
                }
            }
            (0x21..=0x28, false) if among && !self.items.is_empty() => {
                let from = self.cur.and_then(|id| self.place(id));
                let to = match from {
                    Some(i) if self.seen(i) => step(&self.lines, i, vk, self.scroll.area.h - 60.0),
                    // (the ring starts from what is in sight)
                    _ if vk == 0x23 => self.items.len() - 1,
                    _ if vk == 0x24 => 0,
                    _ => self.first_whole(),
                };
                let id = self.items[to].id;
                if shift {
                    if self.anchor.is_none() || self.sel.is_empty() {
                        self.anchor = from.map(|i| self.items[i].id).or(Some(id));
                    }
                    // (exactly from the first one to the ring: coming back takes off)
                    self.unselect();
                    self.range(core, id);
                }
                self.cur = Some(id);
                self.keyed = true;
                self.reveal(to);
            }
            _ => return false,
        }
        true
    }

    fn seen(&self, i: usize) -> bool {
        self.card_at(i).is_some_and(|r| r.bottom() > self.scroll.area.y && r.y < self.scroll.area.bottom())
    }

    /// The first clip whose card is whole in sight.
    fn first_whole(&self) -> usize {
        self.lines.iter().find(|l| l.n > 0 && l.y >= self.scroll.top - 1.0).map_or(0, |l| l.first)
    }

    // ---- drawing ----

    fn head(&mut self, c: &mut Canvas, x: f32, w: f32, core: &Core) {
        let t = core.theme.clone();
        let l = &core.library;
        let mut right = x + w;
        if !l.clips().is_empty() || !self.query.is_empty() {
            let sw = (w * 0.34).clamp(170.0, 260.0);
            let r = rect(right - sw, TITLE_H, sw, FIELD_H);
            let open = self.field == Field::Search;
            c.field(r, tr("Search"), open, self.board.st(&Hit::Search), &Hit::Search);
            c.icon(&icons::SEARCH, rect(r.x + 12.0, r.y + 9.0, 16.0, 16.0), t.t3);
            self.board.put(r, Hit::Search);
            let q = search_text(r);
            if !open {
                let (words, ink) = if self.query.is_empty() { (tr("Search"), t.t3) } else { (self.query.as_str(), t.t1) };
                c.secret(|c| c.text(words, q, Font::Body, ink, Align::Left));
            } else if self.field_at != q {
                self.field_at = q;
                core.win.edit_place(q);
            }
            if !self.query.is_empty() {
                let r = rect(r.right() - 29.0, r.y + 5.0, 24.0, 24.0);
                self.board.btn(c, r, &Btn::round(&icons::CLOSE, tr("Clear the search")), Hit::Clear);
            }
            right = r.x - 20.0;
        }
        let n = self.items.len();
        let count = match n {
            0 => String::new(),
            1 => format!("{} · {}", tr("1 clip"), files::size_text(self.bytes)),
            n => format!("{} · {}", fill(tr("{} clips"), &[&n.to_string()]), files::size_text(self.bytes)),
        };
        let title = match &core.pick {
            Pick::All => tr("Clips"),
            Pick::Stars => tr("Favourites"),
            Pick::Game(g) => g,
        };
        let cw = c.text_width(&count, Font::Body).ceil() + 2.0;
        let room = right - x;
        let full = c.text_width(title, Font::Hero).ceil() + 2.0;
        let tw = full.min(room - if n > 0 { cw + 12.0 } else { 0.0 });
        c.page_title(x, TITLE_H, tw, title, "");
        if full > tw {
            c.tip(rect(x, TITLE_H, tw, 32.0), title, &"title");
        }
        // (on the same line of writing as the title)
        c.text(&count, rect(x + tw + 12.0, TITLE_H + 4.0, cw, 28.0), Font::Body, t.t3, Align::Left);
    }

    fn cards(&mut self, c: &mut Canvas, area: Rect, core: &mut Core) {
        let t = core.theme.clone();
        let x = area.x + PAGE_PAD;
        let top = self.scroll.begin(area);
        let (from, to) = (self.scroll.top, self.scroll.top + area.h);
        self.lit.retain(|l| self.waiting || l.1.elapsed() < LIT);
        let first = self.lines.partition_point(|l| l.y + l.h < from);
        let last = first + self.lines[first..].iter().take_while(|l| l.y < to).count();
        // one stop for Tab: where the keyboard was, else the first card in sight
        let seen = |l: &Line| (l.first..l.first + l.n).map(|i| self.items[i].id);
        self.stop = self.lines[first..last].iter().flat_map(seen).find(|id| Some(*id) == self.cur).or_else(|| self.items.get(self.first_whole()).map(|k| k.id));
        c.clip(area);
        for k in first..last {
            let l = &self.lines[k];
            if l.n == 0 {
                c.group_title(x, top + l.y, self.width, &l.day);
                continue;
            }
            for i in l.first..l.first + l.n {
                self.card(c, i, core);
            }
        }
        c.unclip();
        // (what goes under the title is cut by a line, not by nothing)
        c.hline(area.x, area.y, area.w, t.sep.fade((from / 16.0).min(1.0)));
        let h = self.height();
        self.scroll.end(c, h, "clips");
    }

    fn card(&mut self, c: &mut Canvas, i: usize, core: &mut Core) {
        let (Some(cell), Some(k)) = (self.card_at(i), self.clip(core, i).cloned()) else { return };
        let (t, area, id) = (core.theme.clone(), self.scroll.area, k.id);
        let hit = Hit::Card(id);
        let (picked, picking) = (self.sel.contains(&id), !self.sel.is_empty());
        // (while a menu is open, the clips it is about are the ones lit)
        let of_menu = self.menu.as_ref().is_some_and(|m| m.1.contains(&id));
        let hot = self.menu.is_none() && [hit, Hit::Tick(id), Hit::Star(id)].iter().any(|h| self.board.hover == Some(*h));
        let time = format!("{:02}:{:02}", k.when.h, k.when.mi);
        let length = if k.secs > 0.0 { draw::clock(k.secs) } else { String::new() };
        let sub = if k.named && !k.game.is_empty() { format!("{time} · {}", k.game) } else { time };

        // what a screen reader says of it
        let day = dates::day_month(lang(), k.when.d, k.when.mo);
        let mut name = format!("{}, {day}, {sub}", k.title);
        for s in [length.as_str(), if k.star { tr("Favourite") } else { "" }] {
            if !s.is_empty() {
                name += ", ";
                name += s;
            }
        }
        c.list_row(cell, &name, St::new((hot || of_menu) && !picked, false).on(picked), self.stop == Some(id), &hit);
        self.board.put_in(cell, hit, area);

        let p = rect(cell.x + PAD, cell.y + PAD, cell.w - 2.0 * PAD, cell.h - 2.0 * PAD - WORDS_H);
        core.thumbs.paint(c, p, &k.path, PIC_R);
        c.stroke_round(p, PIC_R, t.ring, 1.0);
        let lit = self.lit.iter().any(|l| l.0 == id);
        let lit = c.ease_from(&("lit", id), 0, 0.0, lit as u8 as f32, 0.4);
        c.stroke_round(p.inset(-3.0), PIC_R + 3.0, t.accent.fade(lit), 2.0);
        // (nothing opens while clips are being selected)
        let play = c.ease_from(&("play", id), 0, 0.0, (hot && !picking) as u8 as f32, 0.13);
        if play > 0.0 {
            c.fill_round(p, PIC_R, BLACK.fade(0.16 * play));
            let q = p.centered(44.0, 44.0);
            c.fill_round(q, 22.0, BLACK.fade(0.55 * play));
            c.icon_fill(&ic::PLAY, q.centered(20.0, 20.0).offset(0.5, 0.0), WHITE.fade(play));
        }
        if !length.is_empty() {
            let w = c.text_width(&length, Font::SmallBold).ceil() + 14.0;
            let q = rect(p.right() - w - 7.0, p.bottom() - 27.0, w, 20.0);
            // (dark enough to be read over the numbers a game writes in its corners)
            c.fill_round(q, 10.0, BLACK.fade(0.74));
            c.secret(|c| c.text(&length, q, Font::SmallBold, WHITE, Align::Center));
        }
        // the round tick that selects, the star
        if hot || picking {
            let q = rect(p.x + 8.0, p.y + 8.0, 22.0, 22.0);
            let over = self.board.hover == Some(Hit::Tick(id));
            if picked {
                c.fill_round(q, 11.0, t.accent);
                c.icon(&icons::CHECK, q.centered(14.0, 14.0), ink_on(t.accent));
            } else {
                c.fill_round(q, 11.0, BLACK.fade(if over { 0.7 } else { 0.46 }));
            }
            c.stroke_round(q, 11.0, WHITE.fade(if picked || over { 1.0 } else { 0.8 }), 1.5);
            c.tip(q, if picked { tr("Unselect") } else { tr("Select") }, &Hit::Tick(id));
            self.board.put_in(q.inset(-6.0), Hit::Tick(id), area);
        }
        if k.star || hot {
            let q = rect(p.right() - 34.0, p.y + 6.0, 28.0, 28.0);
            let over = self.board.hover == Some(Hit::Star(id));
            c.fill_round(q, 14.0, BLACK.fade(if over { 0.74 } else { 0.56 }));
            let i = q.centered(16.0, 16.0);
            if k.star {
                c.icon_fill(&ic::STAR, i, WHITE)
            } else {
                c.icon(&ic::STAR, i, WHITE)
            }
            c.tip(q, if k.star { tr("Remove from favourites") } else { tr("Add to favourites") }, &Hit::Star(id));
            self.board.put_in(q, Hit::Star(id), area);
        }

        // the title, or the field that changes it
        let mut words = rect(p.x, p.bottom() + 6.0, p.w, 19.0);
        if let Some(n) = self.naming.as_ref().filter(|n| n.id == id) {
            let r = Self::name_rect(cell);
            c.fill_round(r, r.h / 2.0, t.bg);
            c.field(r, tr("Name of the clip"), n.why.is_none(), St::default(), &"name");
            let at = r.inset_xy(8.0, 1.0);
            if self.field_at != at {
                self.field_at = at;
                core.win.edit_place(at);
            }
            words.y += 24.0;
            match n.why {
                Some(e) => {
                    c.stroke_round(r, 11.0, t.orange, 1.6);
                    c.icon(&ic::WARN, rect(words.x - 1.0, words.y + 1.0, 13.0, 13.0), t.orange);
                    c.text(why(e), rect(words.x + 17.0, words.y, words.w - 17.0, 16.0), Font::Small, t.t1, Align::Left);
                }
                None => c.text(&sub, rect(words.x, words.y, words.w, 16.0), Font::Small, t.t3, Align::Left),
            }
        } else {
            c.secret(|c| {
                c.text(&k.title, words, Font::BodyBold, t.t1, Align::Left);
                c.text(&sub, rect(words.x, words.y + 19.0, words.w, 16.0), Font::Small, t.t3, Align::Left);
            });
            if c.text_width(&k.title, Font::BodyBold) > words.w {
                c.tip(words, &k.title, &("title", id));
            }
        }

        // (the kit draws its ring once Tab was pressed; the arrows show the same one at once)
        if self.keyed && self.cur == Some(id) && core.win.ring().is_none() && self.field == Field::No {
            let ink = draw::accent_ink(&t);
            c.stroke_round(cell.inset(-1.0), CARD_R, ink, 2.0);
            c.here(&hit);
        }
    }

    /// What can be done with what is selected, or the file being made, at the bottom of the page.
    fn bar(&mut self, c: &mut Canvas, r: Rect, core: &Core) {
        let t = core.theme.clone();
        let making = core.making.as_ref().map(|m| (m.work.progress().clamp(0.0, 1.0), m.then == Then::Copy));
        let n = self.sel.len();
        let on = n > 0 || making.is_some();
        let k = c.ease(&"bar", 0, on as u8 as f32, 0.2);
        self.bar = on;
        if on {
            self.bar_words = match n {
                0 => String::new(),
                1 => format!("{} · {}", tr("1 selected"), files::size_text(self.sel_bytes)),
                n => format!("{} · {}", fill(tr("{} selected"), &[&n.to_string()]), files::size_text(self.sel_bytes)),
            };
            self.bar_one = n == 1;
        }
        if k < 0.01 {
            return;
        }
        let small = small_label(core);
        let words = self.bar_words.clone();
        let tw = c.text_width(&words, Font::BodyBold).ceil();
        // the progress of a copy, in the place of the button that asked for it: its words, or the number alone
        let doing = making.map(|(v, copy)| (v, format!("{} · {}", if copy { tr("Making the copy") } else { tr("Making the new clip") }, percent(v))));
        // every word when there is room; then, one after the other, the icons alone with their words as tooltips
        let buttons = |tight: usize| -> Vec<(Btn, Hit)> {
            let say = |ic: &'static Icon, label: &'static str, from: usize| if tight >= from { Btn::round(ic, label) } else { Btn::new(label).icon(ic) };
            let mut v = vec![];
            if doing.is_some() {
                v.push((Btn::new(tr("Stop")), Hit::Stop));
            }
            if !words.is_empty() {
                v.push((Btn::new(tr("Copy")).icon(&icons::COPY).primary(), Hit::Copy));
                if self.bar_one && doing.is_none() {
                    v.push((if tight >= 3 { Btn::round(&ic::SMALLER, &small) } else { Btn::new(&small).icon(&ic::SMALLER) }, Hit::Small));
                }
                if self.bar_one {
                    v.push((say(&icons::FOLDER, tr("Show in folder"), 1), Hit::Reveal));
                }
                v.push((say(&icons::TRASH, tr("Delete"), 2), Hit::Bin));
                v.push((Btn::round(&icons::CLOSE, tr("Unselect all")).tone(parts::Tone::Ghost), Hit::Unselect));
            }
            v
        };
        let mut plan = |tight: usize| {
            let list = buttons(tight);
            let said = doing.as_ref().map(|(v, s)| (*v, if tight >= 2 { percent(*v) } else { s.clone() }));
            let dw = said.as_ref().map_or(0.0, |d| c.text_width(&d.1, Font::Small).ceil().max(if tight >= 2 { 64.0 } else { 130.0 }));
            let left = 20.0 + if tw > 0.0 { tw + 20.0 } else { 0.0 } + if dw > 0.0 { dw + 14.0 } else { 0.0 };
            let w = left + list.iter().map(|b| c.btn_w(&b.0) + 8.0).sum::<f32>() + if words.is_empty() { 4.0 } else { 2.0 };
            (list, said, dw, w)
        };
        let most = r.w - 2.0 * BAR_GAP;
        let (list, said, dw, w) = (0..3).map(&mut plan).find(|p| p.3 <= most).unwrap_or_else(|| plan(3));
        let q = rect(r.x + (r.w - w) / 2.0, r.bottom() - BAR_GAP - BAR_H + (1.0 - k) * (BAR_H + 2.0 * BAR_GAP), w, BAR_H);
        c.soft_shadow(q, 17.0, 16.0, 0.2 * k);
        c.fill_round(q, 17.0, if t.dark { Color::hex(0x2e2e32) } else { WHITE });
        c.stroke_round(q, 17.0, t.ring, 1.0);
        self.board.put(q, Hit::Bar);
        let mut x = q.x + 20.0;
        if tw > 0.0 {
            c.text(&words, rect(x, q.y, tw + 1.0, q.h), Font::BodyBold, t.t1, Align::Left);
            x += tw + 20.0;
        }
        if let Some((v, s)) = &said {
            c.text(s, rect(x, q.y + 11.0, dw + 1.0, 16.0), Font::Small, t.t2, Align::Left);
            c.progress(rect(x, q.y + 33.0, dw, 4.0), *v, &"making");
            x += dw + 14.0;
        }
        for (b, h) in &list {
            let bw = c.btn_w(b);
            let r = rect(x, q.y + (q.h - BTN_H) / 2.0, bw, BTN_H);
            c.btn(r, b, self.board.st(h), h);
            if on {
                self.board.put(r, *h);
            }
            x += bw + 8.0;
        }
    }

    /// No clip at all yet: what to do, and a way to see that it works.
    fn first(&mut self, c: &mut Canvas, r: Rect, core: &Core) {
        let t = core.theme.clone();
        let l = &core.live;
        let key = save_key(core);
        let title = match &key {
            Some(k) => fill(tr("Play, then press {}."), &[k]),
            None => tr("Play, then save what just happened.").into(),
        };
        let n = core.set.length;
        let words = match n {
            60 => tr("The last minute of the game is kept while it runs.").to_string(),
            n if n % 60 == 0 => fill(tr("The last {} minutes of the game are kept while it runs."), &[&(n / 60).to_string()]),
            n => fill(tr("The last {} seconds of the game are kept while it runs."), &[&n.to_string()]),
        };
        // what is missing, and what settles it
        let (missing, button, hit) = match () {
            _ if l.state == State::Off => (tr("Plume Replay is turned off: nothing is kept."), tr("Turn on"), Hit::On),
            _ if key.is_none() => (tr("No key is chosen yet."), tr("Choose a key"), Hit::ToSettings),
            _ => ("", tr("Try it now"), Hit::Try),
        };
        let w = r.w.min(460.0);
        let x = r.x + (r.w - w) / 2.0;
        let th = c.text_height(&title, w, Font::Hero);
        let wh = c.text_height(&words, w, Font::Body);
        let more = if missing.is_empty() || l.trying.is_some() { 0.0 } else { 30.0 };
        let all = 52.0 + 26.0 + th + 6.0 + wh + 24.0 + more + BTN_H;
        // (a little above the middle: that is where the middle seems to be)
        let mut y = r.y + ((r.h - all) * 0.44).max(8.0);

        // the last moments, the present being the brightest
        let (n, tile, gap) = (5, (80.0, 45.0), 9.0);
        let sx = r.x + (r.w - n as f32 * (tile.0 + gap) + gap) / 2.0;
        for i in 0..n {
            let q = rect(sx + i as f32 * (tile.0 + gap), y, tile.0, tile.1);
            if i + 1 < n {
                let k = (i + 1) as f32 / n as f32;
                c.fill_round(q, 9.0, t.accent.fade(0.06 + k * k * if t.dark { 0.5 } else { 0.36 }));
            } else {
                c.fill_round(q, 9.0, t.accent);
                c.icon_fill(&ic::PLAY, q.centered(17.0, 17.0).offset(0.5, 0.0), ink_on(t.accent));
            }
        }
        y += 52.0 + 26.0;
        c.text_center(&title, rect(x, y, w, th), Font::Hero, t.t1);
        y += th + 6.0;
        c.text_center(&words, rect(x, y, w, wh), Font::Body, t.t3);
        y += wh + 24.0;
        if let Some(since) = l.trying {
            let secs = since.elapsed().as_secs_f32();
            let s = tr("Capturing five seconds of the screen");
            c.text(&format!("{s} · {}", draw::clock(secs.min(5.0) as f64)), rect(x, y, w, 18.0), Font::Body, t.t2, Align::Center);
            c.progress(rect(r.x + (r.w - 220.0) / 2.0, y + 26.0, 220.0, 4.0), (secs / 6.0).min(0.96), &"trying");
            return;
        }
        if !missing.is_empty() {
            let mw = c.text_width(missing, Font::Body).ceil().min(w - 24.0);
            let q = rect(r.x + (r.w - mw - 24.0) / 2.0, y - 4.0, 16.0, 18.0);
            c.icon(&ic::WARN, rect(q.x, q.y + 1.0, 16.0, 16.0), t.orange);
            c.text(missing, rect(q.x + 24.0, q.y, mw + 1.0, 18.0), Font::Body, t.t1, Align::Left);
            y += more;
        }
        let b = Btn::new(button);
        let bw = c.btn_w(&b) + 12.0;
        self.board.btn(c, rect(r.x + (r.w - bw) / 2.0, y, bw, BTN_H), &b, hit);
    }

    /// The folder cannot be reached. Returns what is left for the clips read before.
    fn lost(&mut self, c: &mut Canvas, r: Rect, core: &Core) -> Rect {
        let t = core.theme.clone();
        let title = tr("The folder of the clips cannot be reached");
        if self.items.is_empty() && self.query.is_empty() {
            let y = c.empty(r, &ic::DISK, title, &format!("{}\n{}", tr("Is its disk plugged in?"), core.library.folder().display()));
            let b = Btn::new(tr("Settings"));
            let w = c.btn_w(&b) + 12.0;
            self.board.btn(c, rect(r.x + (r.w - w) / 2.0, y, w, BTN_H), &b, Hit::ToSettings);
            return Rect::default();
        }
        let q = rect(r.x + PAGE_PAD, r.y, r.w - 2.0 * PAGE_PAD, 44.0);
        c.card(q);
        c.icon(&ic::WARN, rect(q.x + 14.0, q.y + 14.0, 16.0, 16.0), t.orange);
        let b = Btn::new(tr("Settings"));
        let w = c.btn_w(&b);
        self.board.btn(c, rect(q.right() - w - 8.0, q.y + 8.0, w, BTN_SMALL_H), &b, Hit::ToSettings);
        c.text(title, rect(q.x + 40.0, q.y, q.w - w - 60.0, q.h), Font::Body, t.t1, Align::Left);
        rect(r.x, r.y + 56.0, r.w, r.h - 56.0)
    }
}

/// Where one types in the search field.
fn search_text(r: Rect) -> Rect {
    rect(r.x + 36.0, r.y + 2.0, r.w - 36.0 - 32.0, r.h - 4.0)
}

fn small_label(core: &Core) -> String {
    fill(tr("Copy under {} MB"), &[&core.set.small_mb.to_string()])
}

fn percent(v: f32) -> String {
    i18n::percent((v * 100.0) as u32)
}

impl Page for Home {
    fn paint(&mut self, c: &mut Canvas, r: Rect, core: &mut Core, _cx: &mut PaintCx) {
        self.board.clear();
        self.stop = None;
        let w = r.w - 2.0 * PAGE_PAD;
        if self.width != w {
            // (another size of the window: the same clips stay in sight)
            let seen = self.first_seen();
            self.width = w;
            self.arrange(core, &When::now());
            self.back_to(seen);
        }
        self.refresh(core);
        self.head(c, r.x + PAGE_PAD, w, core);
        let mut area = rect(r.x, TITLE_H + HEAD_H, r.w, r.h - TITLE_H - HEAD_H);
        self.scroll.area = area;
        self.follow_name(core);
        if !core.library.ready() && core.library.clips().is_empty() {
            // (most folders are read before one could read this)
            if self.reading.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(700) {
                c.text(tr("Reading the folder of the clips"), area.centered(w, 20.0), Font::Body, core.theme.t3, Align::Center);
            }
            return;
        }
        self.reading = None;
        if core.library.lost() {
            area = self.lost(c, area, core);
        }
        if !self.items.is_empty() {
            self.cards(c, area, core);
        } else if !area.is_empty() {
            self.scroll.top = 0.0;
            let mut line = |s: &str| c.text(s, rect(r.x + PAGE_PAD, area.y, w, area.h * 0.8), Font::Body, core.theme.t3, Align::Center);
            match &core.pick {
                _ if !self.query.is_empty() => line(&fill(tr("Nothing found for “{}”."), &[self.query.trim()])),
                Pick::Stars if !core.library.clips().is_empty() => line(tr("No favourite yet: press the star of a clip.")),
                _ => self.first(c, area, core),
            }
        }
        if self.waiting {
            let b = Btn::new(tr("New clip")).icon(&icons::UP).primary();
            let bw = c.btn_w(&b);
            self.board.btn(c, rect(area.x + (area.w - bw) / 2.0, area.y + 10.0, bw, BTN_H), &b, Hit::New);
        }
        self.bar(c, r, core);
        // (the cards moved under a pointer that did not: the wheel, a clip that went)
        if self.menu.is_none() && self.board.pressed.is_none() {
            let under = self.pointer.and_then(|p| self.board.at(p).copied());
            if under != self.board.hover {
                self.board.hover = under;
                core.win.repaint();
            }
        }
    }

    fn above(&mut self, c: &mut Canvas, w: f32, h: f32, _core: &mut Core) {
        if let Some((m, _)) = &mut self.menu {
            m.paint(c, w, h);
        }
    }

    fn modal(&self) -> bool {
        self.menu.is_some()
    }

    fn foot(&self) -> f32 {
        if self.bar { BAR_H + BAR_GAP - 18.0 } else { 0.0 }
    }

    fn event(&mut self, ev: &Event, core: &mut Core, cx: &mut Cx) {
        match ev {
            Event::MouseMove { p, .. } => self.pointer = Some(*p),
            Event::MouseLeave => self.pointer = None,
            _ => {}
        }
        if let Some((m, _)) = &mut self.menu {
            let done = m.event(ev, cx);
            if matches!(done, Menued::Open) {
                return;
            }
            let ids = self.menu.take().map(|m| m.1).unwrap_or_default();
            if let Menued::Chosen(a) = done {
                self.act(a, &ids, core, cx);
            }
            return;
        }
        match ev {
            Event::MouseMove { p, .. } => {
                if let Some((id, from)) = self.press
                    && (p.x - from.x).hypot(p.y - from.y) > DRAG
                {
                    // (the drag takes the pointer: its release does not come here)
                    self.press = None;
                    self.board.pressed = None;
                    self.board.hover = None;
                    let ids = if self.sel.contains(&id) { self.items.iter().map(|k| k.id).filter(|i| self.sel.contains(i)).collect() } else { vec![id] };
                    ops::drag(core, &ids, cx);
                    cx.repaint();
                    return;
                }
            }
            Event::MouseLeave if self.waiting => cx.repaint(),
            Event::MouseDown { p, .. } => {
                self.keyed = false;
                self.press = None;
                cx.repaint();
                if self.naming.is_some() {
                    if !self.field_at.inset_xy(-8.0, -1.0).contains(*p) {
                        self.settle_name(core, cx);
                    }
                    return;
                }
            }
            Event::MouseUp { .. } => {
                self.press = None;
                // (a press in the sidebar too: the mouse takes over from the keyboard)
                if std::mem::take(&mut self.keyed) {
                    cx.repaint();
                }
            }
            Event::Wheel { .. } if self.naming.is_some() => {
                self.settle_name(core, cx);
                if self.naming.is_some() {
                    // (the field stays under its reason)
                    return;
                }
            }
            Event::Key { vk, mods, repeat } => {
                // (a key held down moves the ring, and nothing else: Del would bin one clip after the other)
                if *repeat && !matches!(vk, 0x21..=0x28) {
                    return;
                }
                self.refresh(core);
                if !mods.alt && self.key(*vk, mods.shift, mods.ctrl, core, cx) {
                    cx.handled();
                    cx.repaint();
                }
                return;
            }
            Event::EditChanged(s) => {
                match self.field {
                    Field::Search => self.query = s.clone(),
                    Field::Name => {
                        if let Some(n) = &mut self.naming {
                            (n.text, n.why) = (s.clone(), None);
                        }
                    }
                    Field::No => {}
                }
                cx.repaint();
                return;
            }
            Event::EditKey { vk, .. } => {
                match (self.field, vk) {
                    (Field::Search, 0x1B) => {
                        self.query.clear();
                        self.close_field(cx);
                    }
                    (Field::Search, 0x0D | 0x28) => {
                        self.refresh(core);
                        self.close_field(cx);
                        self.cur = self.items.first().map(|k| k.id);
                        self.keyed = self.cur.is_some();
                        self.reveal(0);
                    }
                    (Field::Name, 0x1B) => self.close_field(cx),
                    (Field::Name, 0x0D) => {
                        self.keep_name(core, cx);
                    }
                    _ => return,
                }
                self.keyed |= self.field == Field::No && self.cur.is_some();
                cx.handled();
                cx.repaint();
                return;
            }
            Event::EditBlur => {
                match self.field {
                    Field::Search => self.close_field(cx),
                    Field::Name if self.naming.as_ref().is_some_and(|n| n.why.is_none()) => {
                        self.keep_name(core, cx);
                    }
                    _ => {}
                }
                return;
            }
            Event::Active(false) => {
                self.press = None;
                self.board.pressed = None;
            }
            _ => {}
        }
        if self.scroll.event(ev, cx) && !matches!(ev, Event::MouseMove { .. }) {
            return;
        }
        let mods = if let Event::MouseUp { mods, .. } = ev { *mods } else { Default::default() };
        match self.board.mouse(ev, cx) {
            Did::Press(Hit::Card(id), p) => self.press = Some((id, p)),
            // (Ctrl+click, then dragged at once)
            Did::Click(Hit::Card(id), 2) => self.press = self.pointer.map(|p| (id, p)),
            Did::Right(Hit::Card(id) | Hit::Tick(id) | Hit::Star(id), p) => {
                self.open_menu(id, p, false, core);
                cx.repaint();
            }
            Did::Click(h, 1) => self.click(h, mods.ctrl, mods.shift, core, cx),
            _ => {}
        }
    }

    fn over(&self, p: Pt) -> Option<Cursor> {
        if self.scroll.over(p) {
            return Some(Cursor::Arrow);
        }
        self.board.at(p).map(|h| if matches!(h, Hit::Bar | Hit::Search) { Cursor::Arrow } else { Cursor::Hand })
    }

    fn enter(&mut self, _at: Where, core: &mut Core, _cx: &mut Cx) {
        self.refresh(core);
        // (back from a clip, its card is in sight; from elsewhere, the page is as it was left)
        if std::mem::take(&mut self.opened)
            && let Some(i) = self.cur.and_then(|id| self.place(id)).filter(|_| self.scroll.area.h > 0.0)
        {
            self.reveal(i);
        }
    }

    fn leave(&mut self, core: &mut Core, cx: &mut Cx) {
        if self.naming.is_some() {
            self.keep_name(core, cx);
        }
        self.close_field(cx);
        self.menu = None;
        self.unselect();
        self.bar = false;
        self.anchor = None;
        self.press = None;
        self.pointer = None;
        self.board.hover = None;
        self.board.pressed = None;
    }

    #[cfg(feature = "test-hook")]
    fn targets(&self) -> Vec<(String, Rect)> {
        let mut v = self.board.targets();
        if let Some((m, _)) = &self.menu {
            v.extend(m.targets());
        }
        v
    }

    #[cfg(feature = "test-hook")]
    fn describe(&self) -> serde_json::Value {
        let sel: Vec<u64> = self.items.iter().map(|k| k.id).filter(|id| self.sel.contains(id)).collect();
        serde_json::json!({
            "shown": self.items.iter().map(|k| k.id).collect::<Vec<_>>(), "days": self.lines.iter().filter(|l| l.n == 0).map(|l| l.day.clone()).collect::<Vec<_>>(),
            "bytes": self.bytes, "columns": grid(self.width).0, "scroll": self.scroll.top, "content": self.scroll.content, "selected": sel,
            "selected_bytes": self.sel_bytes, "ring": self.cur.filter(|_| self.keyed), "search": self.query, "field": format!("{:?}", self.field),
            "naming": self.naming.as_ref().map(|n| serde_json::json!({ "id": n.id, "text": n.text, "why": n.why.map(|r| format!("{r:?}")) })),
            "menu": self.menu.is_some(), "waiting": self.waiting, "lit": self.lit.iter().filter(|l| l.1.elapsed() < LIT).map(|l| l.0).collect::<Vec<_>>(),
            "bar": self.bar, "pick": format!("{:?}", self.view.pick),
        })
    }
}

impl Home {
    fn click(&mut self, h: Hit, ctrl: bool, shift: bool, core: &mut Core, cx: &mut Cx) {
        cx.repaint();
        match h {
            Hit::Card(id) | Hit::Tick(id) if shift => self.range(core, id),
            Hit::Card(id) if !ctrl && self.sel.is_empty() => self.open(id, core),
            Hit::Card(id) | Hit::Tick(id) => self.toggle(core, id),
            Hit::Star(id) => self.star(&[id], core, cx),
            Hit::Search => self.search(core, cx),
            Hit::Clear => {
                self.query.clear();
                self.close_field(cx);
            }
            Hit::New => {
                self.build(core, &When::now(), false);
            }
            Hit::Try => core.ask(Do::Try),
            Hit::On => core.ask(Do::On(true)),
            Hit::ToSettings => core.ask(Do::Go(Where::Settings)),
            Hit::Bar => {}
            Hit::Copy => self.act(Act::Copy, &self.chosen(), core, cx),
            Hit::Small => self.act(Act::Small, &self.chosen(), core, cx),
            Hit::Reveal => self.act(Act::Reveal, &self.chosen(), core, cx),
            Hit::Bin => self.act(Act::Bin, &self.chosen(), core, cx),
            Hit::Unselect => self.unselect(),
            Hit::Stop => core.ask(Do::StopMaking),
        }
        if let Hit::Card(id) | Hit::Tick(id) = h {
            // (the arrows go on from there)
            self.cur = Some(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn when(y: i64, mo: u32, d: u32) -> When {
        When { y, mo, d, h: 21, mi: 14, s: 5 }
    }

    #[test]
    fn days_are_called_by_their_name_then_by_their_date() {
        let now = when(2027, 1, 3); // a Sunday
        let say = |l, y, mo, d| day_title(l, &when(y, mo, d), &now);
        assert_eq!(say(Lang::En, 2027, 1, 3), "Today");
        assert_eq!(say(Lang::Fr, 2027, 1, 2), "Hier");
        assert_eq!(say(Lang::En, 2027, 1, 1), "Friday");
        // (another year, but only six days ago)
        assert_eq!([say(Lang::En, 2026, 12, 28), say(Lang::Fr, 2026, 12, 28), say(Lang::Ja, 2026, 12, 28)], ["Monday", "Lundi", "月曜日"]);
        assert_eq!(say(Lang::En, 2026, 12, 27), "December 27, 2026");
        assert_eq!(say(Lang::Fr, 2026, 12, 1), "1er décembre 2026");
        assert_eq!(day_title(Lang::Fr, &when(2026, 12, 1), &when(2026, 12, 24)), "1er décembre");
        // a clock that was wrong: never "in two days"
        assert_eq!(say(Lang::En, 2027, 1, 5), "January 5");
        // a leap day, and the days that follow each other over it
        assert_eq!(day_of(&when(2028, 3, 1)) - day_of(&when(2028, 2, 28)), 2);
        assert_eq!(day_of(&When { y: 1970, mo: 1, d: 1, ..When::default() }), 0);
    }

    #[test]
    fn the_search_forgives_capitals_accents_and_order() {
        let k = Clip { title: "Évolution ratée".into(), game: "Pokémon Écarlate".into(), ..Clip::default() };
        let ok = |q: &str| answers(&k, &words_of(q));
        assert!(ok("") && ok("  ") && ok("pokemon") && ok("RATEE") && ok("ecar evol") && ok("Pokémon ratée"));
        assert!(!ok("pokemon violet"));
    }

    #[test]
    fn cards_fill_every_width() {
        for w in 548..3700 {
            let w = w as f32;
            let (n, cw) = grid(w);
            assert!((n as f32 * (cw + GAP) - GAP - w).abs() < 0.1, "{w}");
            // (between two and three cards there is a step where neither fits: they are a little wider)
            assert!(cw >= NARROW && cw <= if n > 2 { WIDE + 0.1 } else { 340.0 }, "{w}: {n} of {cw}");
        }
    }

    fn page(days: &[usize], w: f32) -> (Vec<Item>, Vec<Line>) {
        let mut items = vec![];
        for (d, n) in days.iter().enumerate() {
            items.extend((0..*n).map(|_| Item { id: 0, at: 0, day: -(d as i64) }));
        }
        let lines = lay(&items, w, |i| format!("day {i}"));
        (items, lines)
    }

    #[test]
    fn every_clip_has_one_place_under_its_day() {
        let (items, lines) = page(&[7, 1, 4], 808.0);
        assert_eq!(grid(808.0).0, 3);
        assert_eq!(lines.iter().map(|l| l.n).collect::<Vec<_>>(), [0, 3, 3, 1, 0, 1, 0, 3, 1]);
        for p in lines.windows(2) {
            assert!(p[1].y >= p[0].y + p[0].h, "no line over another");
        }
        for i in 0..items.len() {
            let l = &lines[line_of(&lines, i).unwrap()];
            assert!(l.n > 0 && (l.first..l.first + l.n).contains(&i));
        }
        assert_eq!(line_of(&lines, items.len()), None);
        assert!(page(&[], 808.0).1.is_empty());
    }

    #[test]
    fn arrows_move_among_the_cards_of_every_day() {
        // 0 1 2 / 3 4 5 / 6 // 7 // 8 9 10 / 11
        let (_, l) = page(&[7, 1, 4], 808.0);
        let go = |i, vk| step(&l, i, vk, 500.0);
        let (left, up, right, down) = (0x25, 0x26, 0x27, 0x28);
        assert_eq!([go(0, left), go(2, right), go(11, right)], [0, 3, 11]);
        assert_eq!([go(1, down), go(4, down), go(6, down), go(7, down), go(8, down)], [4, 6, 7, 8, 11], "a short line takes its last one");
        assert_eq!([go(11, down), go(8, up), go(7, up), go(5, up), go(2, up)], [11, 7, 6, 2, 2]);
        assert_eq!([go(5, 0x24), go(5, 0x23)], [0, 11]);
        // a page: at least one line, never past the ends
        assert!(go(1, 0x22) > 4 && go(11, 0x21) < 8);
        assert_eq!([go(11, 0x22), go(1, 0x21), step(&l, 1, 0x22, 10.0), step(&l, 4, 0x21, 10.0)], [11, 0, 4, 1]);
    }

    #[test]
    fn keys_do_nothing_to_a_clip_that_is_not_seen() {
        let mut h = Home { width: 808.0, ..Home::default() };
        h.items = (0..30).map(|i| Item { id: i + 1, at: i as usize, day: 0 }).collect();
        h.lines = lay(&h.items, h.width, |_| "Today".into());
        h.scroll.area = rect(0.0, 0.0, 864.0, 500.0);
        (h.cur, h.keyed) = (Some(2), true);
        assert_eq!(h.chosen(), [2]);
        // (the wheel: Del would bin a clip that nobody looks at)
        h.scroll.top = 1200.0;
        assert!(h.chosen().is_empty());
        // what is selected is said at the bottom of the page, wherever it is; always in the order shown
        h.sel = [9, 2, 5].into();
        assert_eq!(h.chosen(), [2, 5, 9]);
    }
}
