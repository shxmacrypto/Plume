//! Smart playlists in the window: the dialog where the rules are chosen (each a line of two lists and a field, with the
//! songs they give shown as they change), and the filling of the playlists as the library changes (`crate::smart`).

use super::{App, Hit, Menu, MenuAct, Modal, View};
use crate::{
    art,
    i18n::{fill, tr},
    library::{clock, now},
    smart::{FIELDS as WHATS, FIRSTS, Field, First, HOLDS, Kind, MOST, Rule, Smart},
    taste::{self, Genres},
};
use plume_ui::{
    Align, Btn, Canvas, Cx, Font, Rect, Role, St, icons,
    parts::{BTN_H, FIELD_H},
    rect,
};

/// The fields, as the text box names them: the name, then the value of each rule.
pub const FIELDS: [&str; MOST + 1] = ["smart_name", "smart_0", "smart_1", "smart_2", "smart_3", "smart_4"];

/// What is asked in the dialog.
#[derive(Clone, Debug)]
pub struct Ask {
    /// The playlist whose rules change (None: a new one).
    id: Option<String>,
    name: String,
    smart: Smart,
    /// The songs the rules give now, and their length.
    songs: Vec<String>,
    long: f64,
}

/// A click in the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    /// "Smart playlist…" of the "New playlist" dialog; "Change the rules" of a playlist's page.
    New,
    Edit,
    Start(u8),
    Text(usize),
    Any(bool),
    What(usize),
    Way(usize),
    Genre(usize),
    Out(usize),
    Add,
    First,
    Hold,
}

/// A choice in one of its lists.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    What(usize, Field),
    Way(usize, bool),
    Genre(usize, String),
    First(First),
    Hold(u32),
}

fn what_name(f: Field) -> &'static str {
    match f {
        Field::Artist => tr("Artist"),
        Field::Title => tr("Title"),
        Field::Album => tr("Album"),
        Field::Genre => tr("Genre"),
        Field::Liked => tr("Liked"),
        Field::Here => tr("On this PC"),
        Field::Plays => tr("Times played"),
        Field::Heard => tr("Last heard"),
        Field::Added => tr("Added on"),
        Field::Year => tr("Year"),
        Field::Length => tr("Duration"),
        Field::Tempo => tr("Tempo"),
    }
}

fn way_name(f: Field, other: bool) -> &'static str {
    match (f, other) {
        (Field::Artist | Field::Title | Field::Album, false) => tr("contains"),
        (Field::Artist | Field::Title | Field::Album, true) => tr("does not contain"),
        (Field::Genre, false) => tr("is"),
        (Field::Genre, true) => tr("is not"),
        (Field::Liked | Field::Here, false) => tr("Yes"),
        (Field::Liked | Field::Here, true) => tr("No"),
        (Field::Heard | Field::Added, false) => tr("in the last"),
        (Field::Heard | Field::Added, true) => tr("not in the last"),
        (_, false) => tr("at least"),
        (_, true) => tr("at most"),
    }
}

fn unit(f: Field) -> &'static str {
    match f {
        Field::Heard | Field::Added => tr("days"),
        Field::Length => tr("minutes"),
        Field::Tempo => "BPM",
        _ => "",
    }
}

fn first_name(f: First) -> &'static str {
    match f {
        First::Added => tr("Recently added"),
        First::Plays => tr("Most played"),
        First::Heard => tr("Heard last"),
        First::Long => tr("Not heard for the longest"),
        First::Artist => tr("Artist and album"),
        First::Tempo => tr("Tempo, slow to fast"),
    }
}

fn hold_name(n: u32) -> String {
    if n == 0 { tr("All of them").into() } else { fill(tr("{n} songs"), &[&n.to_string()]) }
}

/// Playlists to start from: a name and its rules.
fn start(i: u8) -> (&'static str, Smart) {
    let s = |rules: Vec<Rule>, most: u32, first: First| Smart { any: false, rules, most, first: first.code().into() };
    match i {
        0 => (tr("Most played"), s(vec![Rule::new(Field::Plays, false, "2")], 50, First::Plays)),
        1 => (tr("Not heard in a while"), s(vec![Rule::new(Field::Plays, false, "3"), Rule::new(Field::Heard, true, "60")], 50, First::Long)),
        2 => (tr("Added lately"), s(vec![Rule::new(Field::Added, false, "30")], 0, First::Added)),
        _ => (tr("Fast songs"), s(vec![Rule::new(Field::Tempo, false, "140")], 0, First::Tempo)),
    }
}

/// The rules in one line ("Liked: Yes · Tempo at least 120 BPM").
pub fn said(s: &Smart) -> String {
    let one = |r: &Rule| {
        let f = r.field()?;
        let (what, way) = (what_name(f), way_name(f, r.other));
        Some(match f.kind() {
            Kind::None => format!("{what}: {way}"),
            Kind::Genre if r.other => format!("{what} {way} {}", taste::title(&r.value)),
            Kind::Genre => format!("{what}: {}", taste::title(&r.value)),
            _ => format!("{what} {way} {} {}", r.value.trim(), unit(f)).trim_end().to_string(),
        })
    };
    let mut all: Vec<String> = s.rules.iter().filter(|r| r.whole()).filter_map(one).collect();
    if s.any && all.len() > 1 {
        all = vec![all.join(&format!(" {} ", tr("or")))];
    }
    if s.most > 0 {
        let most = tr("At most {n} songs").replace("{n}", &s.most.to_string());
        all.push(format!("{most} ({})", first_name(First::parse(&s.first))));
    }
    all.join(" · ")
}

impl App {
    /// The rules of a playlist (None: an ordinary one).
    pub fn smart_of(&self, id: &str) -> Option<&Smart> {
        self.lib.playlist(id)?.smart.as_ref()
    }

    /// A smart playlist is not changed by hand: said, and true.
    pub(super) fn smart_refuses(&mut self, id: &str, cx: &mut Cx) -> bool {
        let smart = self.smart_of(id).is_some();
        if smart {
            self.say(tr("A smart playlist fills itself: change its rules, or keep it as an ordinary playlist."), cx);
        }
        smart
    }

    /// The genres learned, read from their file when "For you" has not read them.
    fn smart_genres(&mut self) {
        if self.foryou.genres.songs.is_empty() && self.recap.genres.is_none() {
            self.recap.genres = Some(Genres::load());
        }
    }

    /// The smart playlists follow the library: when it is written, when one is opened, and at the start.
    pub fn smart_fill(&mut self) {
        if !self.lib.playlists.iter().any(|p| p.smart.is_some()) {
            return;
        }
        self.smart_genres();
        let genres = if self.foryou.genres.songs.is_empty() { self.recap.genres.as_ref() } else { Some(&self.foryou.genres) };
        let of = |t: &crate::library::Track| genres.and_then(|g| g.songs.get(&taste::ident(t))).map(String::as_str);
        if self.lib.fill_smart(&of, now()) {
            self.rows_for = None;
        }
    }

    fn smart_ask(&mut self) -> Option<&mut Ask> {
        match &mut self.modal {
            Some(Modal::Smart(a)) => Some(a),
            _ => None,
        }
    }

    /// The songs the rules of the dialog give.
    fn smart_try(&mut self) {
        let Some(Modal::Smart(a)) = &self.modal else { return };
        let smart = a.smart.clone();
        self.smart_genres();
        let genres = if self.foryou.genres.songs.is_empty() { self.recap.genres.as_ref() } else { Some(&self.foryou.genres) };
        let songs = smart.pick(self.lib.mine().into_iter(), |t| genres.and_then(|g| g.songs.get(&taste::ident(t))).map(String::as_str), now());
        let long = songs.iter().filter_map(|k| self.lib.tracks.get(k)).map(|t| t.dur).sum();
        if let Some(a) = self.smart_ask() {
            (a.songs, a.long) = (songs, long);
        }
    }

    /// The dialog, for a new playlist or the rules of one (`id`).
    pub fn smart_open(&mut self, id: Option<String>, cx: &mut Cx) {
        let known = id.as_deref().and_then(|i| self.lib.playlist(i)).and_then(|p| Some((p.name.clone(), p.smart.clone()?)));
        let (name, smart) = match (&id, known) {
            (Some(_), None) => return,
            (_, Some(k)) => k,
            _ => (String::new(), Smart { rules: vec![Rule::new(Field::Liked, false, "")], ..Default::default() }),
        };
        self.edit_for = Some(FIELDS[0]);
        self.edit_shown = None;
        self.modal = Some(Modal::Smart(Ask { id, name, smart, songs: Vec::new(), long: 0.0 }));
        self.smart_try();
        cx.repaint();
    }

    pub fn smart_text(&self, field: &str) -> String {
        match (&self.modal, FIELDS.iter().position(|f| *f == field)) {
            (Some(Modal::Smart(a)), Some(0)) => a.name.clone(),
            (Some(Modal::Smart(a)), Some(i)) => a.smart.rules.get(i - 1).map(|r| r.value.clone()).unwrap_or_default(),
            _ => String::new(),
        }
    }

    pub fn smart_typed(&mut self, text: &str, cx: &mut Cx) {
        let i = FIELDS.iter().position(|f| Some(*f) == self.edit_for);
        let (Some(i), Some(a)) = (i, self.smart_ask()) else { return };
        if i == 0 {
            a.name = text.chars().take(200).collect();
            cx.repaint();
            return;
        }
        let Some(r) = a.smart.rules.get_mut(i - 1) else { return };
        let number = r.field().is_some_and(|f| f.kind() == Kind::Number);
        r.value = if number { text.chars().filter(char::is_ascii_digit).take(5).collect() } else { text.chars().take(100).collect() };
        self.smart_try();
        cx.repaint();
    }

    /// The genres of the person's songs, the most frequent first.
    fn smart_known_genres(&mut self) -> Vec<String> {
        self.smart_genres();
        let genres = if self.foryou.genres.songs.is_empty() { self.recap.genres.as_ref() } else { Some(&self.foryou.genres) };
        let mut n: std::collections::HashMap<&str, usize> = Default::default();
        for t in self.lib.mine() {
            if let Some(g) = genres.and_then(|g| g.songs.get(&taste::ident(t))).filter(|g| !g.is_empty() && *g != taste::OTHER) {
                *n.entry(g.as_str()).or_default() += 1;
            }
        }
        let mut v: Vec<(&str, usize)> = n.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        v.into_iter().take(18).map(|x| x.0.to_string()).collect()
    }

    /// Opens a list under the control `on`.
    fn smart_list(&mut self, on: On, items: Vec<(String, Pick)>, chosen: impl Fn(&Pick) -> bool) {
        let at = self.hits.rect_of(|h| *h == Hit::Smart(on)).unwrap_or_default();
        let items = items.into_iter().map(|(l, p)| (format!("{} {l}", if chosen(&p) { "✓" } else { "    " }), MenuAct::Smart(p))).collect();
        self.menu = Some(Menu { x: at.x, y: at.bottom() + 4.0, items });
        self.menu_sel = None;
    }

    pub fn smart_hit(&mut self, on: On, cx: &mut Cx) {
        match on {
            On::New => return self.smart_open(None, cx),
            On::Edit => {
                if let View::Playlist(id) = self.view.clone() {
                    self.smart_open(Some(id), cx);
                }
                return;
            }
            _ => {}
        }
        let Some(a) = self.smart_ask() else { return };
        let rule = |i: usize| a.smart.rules.get(i).cloned();
        match on {
            On::New | On::Edit => {}
            On::Start(i) => {
                let (name, smart) = start(i);
                (a.name, a.smart) = (name.into(), smart);
                self.edit_for = Some(FIELDS[0]);
                self.edit_shown = None;
                self.smart_try();
            }
            On::Text(i) => self.edit_for = FIELDS.get(i).copied(),
            On::Any(any) => {
                a.smart.any = any;
                self.smart_try();
            }
            On::What(i) => {
                let Some(now) = rule(i) else { return };
                let items = WHATS.into_iter().map(|f| (what_name(f).to_string(), Pick::What(i, f))).collect();
                self.smart_list(on, items, |p| matches!(p, Pick::What(_, f) if Some(*f) == now.field()));
            }
            On::Way(i) => {
                let Some((f, now)) = rule(i).and_then(|r| Some((r.field()?, r.other))) else { return };
                let items = [false, true].map(|o| (way_name(f, o).to_string(), Pick::Way(i, o))).to_vec();
                self.smart_list(on, items, |p| *p == Pick::Way(i, now));
            }
            On::Genre(i) => {
                let Some(now) = rule(i) else { return };
                let known = self.smart_known_genres();
                if known.is_empty() {
                    self.say(tr("Genres show once For you has learned the genres of your songs."), cx);
                    return;
                }
                let items = known.into_iter().map(|g| (taste::title(&g), Pick::Genre(i, g))).collect();
                self.smart_list(on, items, |p| matches!(p, Pick::Genre(_, g) if *g == now.value));
            }
            On::Out(i) => {
                if i < a.smart.rules.len() {
                    a.smart.rules.remove(i);
                }
                self.edit_for = None;
                self.smart_try();
            }
            On::Add => {
                if a.smart.rules.len() < MOST {
                    a.smart.rules.push(Rule::new(Field::Artist, false, ""));
                    let n = a.smart.rules.len();
                    self.edit_for = FIELDS.get(n).copied();
                    self.edit_shown = None;
                    self.smart_try();
                }
            }
            On::First => {
                let now = First::parse(&a.smart.first);
                self.smart_list(on, FIRSTS.map(|f| (first_name(f).to_string(), Pick::First(f))).to_vec(), |p| *p == Pick::First(now));
            }
            On::Hold => {
                let now = a.smart.most;
                self.smart_list(on, HOLDS.map(|n| (hold_name(n), Pick::Hold(n))).to_vec(), |p| *p == Pick::Hold(now));
            }
        }
        cx.repaint();
    }

    pub fn smart_pick(&mut self, p: Pick, cx: &mut Cx) {
        let Some(a) = self.smart_ask() else { return };
        let mut to = None;
        match p {
            Pick::What(i, f) => {
                if let Some(r) = a.smart.rules.get_mut(i).filter(|r| r.field() != Some(f)) {
                    // (the words stay from a field of words to another)
                    let keep = r.field().is_some_and(|o| o.kind() == Kind::Words && f.kind() == Kind::Words);
                    *r = Rule::new(f, false, if keep { &r.value } else { f.first() });
                    to = matches!(f.kind(), Kind::Words | Kind::Number).then(|| FIELDS.get(i + 1).copied()).flatten();
                    self.edit_for = to;
                }
            }
            Pick::Way(i, o) => {
                if let Some(r) = a.smart.rules.get_mut(i) {
                    r.other = o;
                }
            }
            Pick::Genre(i, g) => {
                if let Some(r) = a.smart.rules.get_mut(i) {
                    r.value = g;
                }
            }
            Pick::First(f) => a.smart.first = f.code().into(),
            Pick::Hold(n) => a.smart.most = n,
        }
        if to.is_some() {
            self.edit_shown = None;
        }
        self.smart_try();
        cx.repaint();
    }

    /// "Create", "Save".
    pub fn smart_save(&mut self, cx: &mut Cx) {
        let Some(Modal::Smart(a)) = self.modal.clone() else { return };
        // (a rule left unfinished is not kept: it would say nothing)
        let smart = Smart { rules: a.smart.rules.iter().filter(|r| r.whole()).cloned().collect(), ..a.smart };
        let name = match a.name.trim() {
            "" => tr("Smart playlist"),
            n => n,
        };
        let id = a.id.filter(|i| self.lib.playlist(i).is_some()).unwrap_or_else(|| self.lib.new_playlist(name));
        if let Some(p) = self.lib.playlist_mut(&id) {
            (p.name, p.smart, p.tracks) = (name.into(), Some(smart), a.songs);
        }
        self.smart_fill();
        self.lib.save();
        self.rows_for = None;
        self.close_modal(cx);
        if self.view != View::Playlist(id.clone()) {
            self.go(View::Playlist(id), cx);
        }
    }

    /// "Keep as an ordinary playlist": its songs stay as they are now, and it is the person's to change.
    pub fn smart_keep(&mut self, id: &str, cx: &mut Cx) {
        if let Some(p) = self.lib.playlist_mut(id)
            && p.smart.take().is_some()
        {
            self.lib.save();
            self.rows_for = None;
            self.say(tr("It is an ordinary playlist now: its songs stay as they are."), cx);
        }
        cx.repaint();
    }

    /// A list to choose from: its frame, its words, and the click.
    fn smart_drop(&mut self, c: &mut Canvas, r: Rect, name: &str, label: &str, on: On) {
        let hit = Hit::Smart(on);
        c.drop(r, name, label, self.st(&hit), &hit);
        self.hits.add(r, hit);
    }

    /// The dialog; returns where the text box goes.
    pub fn paint_smart(&mut self, c: &mut Canvas, w: f32, h: f32) -> Option<Rect> {
        let Some(Modal::Smart(a)) = self.modal.clone() else { return None };
        let p = self.pal.clone();
        let veil = c.veil(w, h, &"dialog");
        self.hits.add(rect(0.0, 0.0, w, h), Hit::Nothing);
        const ROW: f32 = FIELD_H + 6.0;
        let mw = (w - 80.0).min(660.0);
        let iw = mw - 56.0;
        let rules = &a.smart.rules;
        let starts = a.id.is_none() && rules.len() < 3;
        let more = rules.len() < MOST;
        let words = tr("It fills itself from your library, and follows it: a song comes in or goes out by itself.");
        let words_h = c.text_height(words, iw, Font::Small) + 10.0;
        let mh = 56.0
            + words_h
            + if starts { BTN_H + 12.0 } else { 0.0 }
            + ROW
            + 10.0
            + BTN_H
            + 10.0
            + rules.len() as f32 * ROW
            + if more { BTN_H + 8.0 } else { 0.0 }
            + 10.0
            + BTN_H
            + 14.0
            + 52.0
            + 16.0
            + BTN_H
            + 22.0;
        let b = self.dialog(c, w, h, mw, mh, veil);
        #[cfg(feature = "test-hook")]
        {
            self.modal_texts.1 = b;
        }
        let x = b.x + 28.0;
        let title = if a.id.is_some() { tr("Change the rules") } else { tr("New smart playlist") };
        let head = rect(x, b.y + 20.0, iw, 28.0);
        c.text(title, head, Font::Large, p.t1, Align::Left);
        c.note(head, Role::Heading, title, St::default(), &"dialog title");
        let mut y = b.y + 54.0;
        c.text_block(words, rect(x, y, iw, words_h), Font::Small, p.t2);
        y += words_h;
        if starts {
            // playlists to start from, as many as fit
            let mut sx = x;
            for i in 0..4u8 {
                let btn = Btn::new(start(i).0);
                let bw = c.btn_w(&btn);
                if sx + bw > x + iw {
                    break;
                }
                self.button(c, rect(sx, y, bw, BTN_H), &btn, Hit::Smart(On::Start(i)));
                sx += bw + 8.0;
            }
            y += BTN_H + 12.0;
        }
        // (a list open: Windows' text box would be over it)
        let free = self.menu.is_none();
        let mut place = None;
        let mut field = |app: &mut App, c: &mut Canvas, i: usize, r: Rect, name: &str, text: &str, hint: &str| {
            let on = app.edit_for == Some(FIELDS[i]);
            app.dialog_field(c, r, name, on, Hit::Smart(On::Text(i)));
            if on && free {
                place = Some(r);
                return;
            }
            let (t, ink) = if text.is_empty() { (hint, p.t3) } else { (text, p.t1) };
            c.text(t, rect(r.x + 14.0, r.y, r.w - 26.0, r.h), Font::Body, ink, Align::Left);
        };
        field(self, c, 0, rect(x, y, iw, FIELD_H), tr("Name"), &a.name, tr("Name"));
        y += ROW + 10.0;
        // every rule, or one of them
        let labels = [tr("Every rule"), tr("One rule at least")];
        let ids = [Hit::Smart(On::Any(false)), Hit::Smart(On::Any(true))];
        let cw = c.choices_w(&labels).min(iw);
        let hot = ids.iter().position(|h| self.hovered(h));
        for (q, id) in c.choices(rect(x, y, cw, BTN_H), &labels, a.smart.any as usize, hot, &ids).into_iter().zip(ids) {
            self.hits.add(q, id);
        }
        y += BTN_H + 10.0;
        // the rules: what, how, and how much
        let (ww, hw) = ((iw * 0.27).round(), (iw * 0.27).round());
        for (i, r) in rules.iter().enumerate() {
            let Some(f) = r.field() else {
                c.text(tr("A rule of a later version of Plume Music"), rect(x, y, iw - 44.0, FIELD_H), Font::Body, p.t3, Align::Left);
                y += ROW;
                continue;
            };
            let mid = |h: f32| y + (FIELD_H - h) / 2.0;
            self.smart_drop(c, rect(x, mid(BTN_H), ww, BTN_H), tr("Rule"), what_name(f), On::What(i));
            let x2 = x + ww + 8.0;
            self.smart_drop(c, rect(x2, mid(BTN_H), hw, BTN_H), what_name(f), way_name(f, r.other), On::Way(i));
            let x3 = x2 + hw + 8.0;
            let vw = x + iw - 40.0 - x3;
            match f.kind() {
                Kind::None => {}
                Kind::Genre => {
                    let label = if r.value.is_empty() { tr("Choose…").to_string() } else { taste::title(&r.value) };
                    self.smart_drop(c, rect(x3, mid(BTN_H), vw, BTN_H), tr("Genre"), &label, On::Genre(i));
                }
                Kind::Words => field(self, c, i + 1, rect(x3, y, vw, FIELD_H), what_name(f), &r.value, ""),
                Kind::Number => {
                    field(self, c, i + 1, rect(x3, y, 84.0, FIELD_H), what_name(f), &r.value, "");
                    c.text(unit(f), rect(x3 + 94.0, y, (vw - 94.0).max(0.0), FIELD_H), Font::Body, p.t2, Align::Left);
                }
            }
            self.icon_btn(c, &icons::CLOSE, rect(x + iw - 30.0, mid(30.0), 30.0, 30.0), Hit::Smart(On::Out(i)), false);
            y += ROW;
        }
        if more {
            let btn = Btn::new(tr("Add a rule")).icon(&icons::PLUS);
            let w = c.btn_w(&btn);
            self.button(c, rect(x, y + 2.0, w, BTN_H), &btn, Hit::Smart(On::Add));
            y += BTN_H + 8.0;
        }
        y += 10.0;
        // how many songs, and which come first
        let half = (iw - 8.0) / 2.0;
        for (i, (label, value, on)) in
            [(tr("Sort by"), first_name(First::parse(&a.smart.first)).to_string(), On::First), (tr("Keep"), hold_name(a.smart.most), On::Hold)]
                .into_iter()
                .enumerate()
        {
            let r = rect(x + i as f32 * (half + 8.0), y, half, BTN_H);
            let lw = c.text_width(label, Font::Small).min(half * 0.4) + 10.0;
            c.text(label, rect(r.x, r.y, lw, r.h), Font::Small, p.t2, Align::Left);
            self.smart_drop(c, rect(r.x + lw, r.y, r.w - lw, r.h), label, &value, on);
        }
        y += BTN_H + 14.0;
        // the songs they give now
        let n = a.songs.len();
        let show = rect(x, y, iw, 52.0);
        c.fill_round(show, 12.0, p.fill);
        let mut cx_ = show.x + 8.0;
        let mut seen: Vec<String> = Vec::new();
        for k in a.songs.iter().take(40) {
            let Some(src) = self.lib.tracks.get(k).and_then(art::source).filter(|s| !seen.contains(s)) else { continue };
            self.cover(c, Some(&src), rect(cx_, show.y + 8.0, 36.0, 36.0), 7.0, 96);
            seen.push(src);
            cx_ += 42.0;
            if seen.len() == 5 {
                break;
            }
        }
        let count = match n {
            0 => tr("No song follows these rules yet").to_string(),
            1 => tr("1 song").to_string(),
            _ => fill(tr("{n} songs"), &[&n.to_string()]),
        };
        let count = if a.long > 0.0 { format!("{count} · {}", clock(a.long)) } else { count };
        let tr_ = rect(cx_ + 6.0, show.y, show.right() - cx_ - 18.0, show.h);
        c.text(&count, tr_, Font::BodyBold, if n == 0 { p.t2 } else { p.t1 }, Align::Left);
        c.note(show, Role::Text, &count, St::default(), &"smart songs");
        self.lay("smart_count", &count, tr_, 0.0);
        let by = b.bottom() - 22.0 - BTN_H;
        let ok = Btn::new(if a.id.is_some() { tr("Save") } else { tr("Create") }).primary();
        let bw = c.btn_w(&ok);
        let mut bx = b.right() - 28.0 - bw;
        self.button(c, rect(bx, by, bw, BTN_H), &ok, Hit::ModalOk);
        let cw = c.btn_w(&Btn::new(tr("Cancel")));
        bx -= cw + 10.0;
        self.pill(c, rect(bx, by, cw, BTN_H), tr("Cancel"), false, Hit::ModalCancel);
        place
    }

    /// The page of a smart playlist no song follows.
    pub(super) fn paint_smart_empty(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let p = self.pal.clone();
        let words = tr("Songs come in by themselves as soon as they follow the rules.");
        let bw = w.min(620.0);
        let th = c.text_height(words, bw - 48.0, Font::Body);
        let b = rect(x, y, bw, 58.0 + th + 18.0 + BTN_H + 24.0);
        self.panel_card(c, b);
        c.text(tr("No song follows these rules yet"), rect(b.x + 24.0, b.y + 20.0, b.w - 48.0, 28.0), Font::Large, p.t1, Align::Left);
        c.text_block(words, rect(b.x + 24.0, b.y + 56.0, b.w - 48.0, th), Font::Body, p.t2);
        let btn = Btn::new(tr("Change the rules")).primary();
        let w = c.btn_w(&btn);
        self.button(c, rect(b.x + 24.0, b.bottom() - 24.0 - BTN_H, w, BTN_H), &btn, Hit::Smart(On::Edit));
        b.bottom() + 24.0
    }

    /// The menu of a smart playlist: its own lines first.
    pub(super) fn smart_menu(&self, id: &str) -> Vec<(String, MenuAct)> {
        if self.smart_of(id).is_none() {
            return Vec::new();
        }
        vec![(tr("Change the rules").into(), MenuAct::SmartEdit(id.into())), (tr("Keep as an ordinary playlist").into(), MenuAct::SmartKeep(id.into()))]
    }
}

/// For the tests: the dialog as it is.
#[cfg(feature = "test-hook")]
pub fn hook(app: &App) -> serde_json::Value {
    match &app.modal {
        Some(Modal::Smart(a)) => serde_json::json!({ "id": a.id, "name": a.name, "smart": a.smart, "songs": a.songs, "field": app.edit_for }),
        _ => serde_json::Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rules_in_words() {
        crate::i18n::set("en");
        assert_eq!(FIELDS.len(), MOST + 1);
        let s = Smart {
            rules: vec![Rule::new(Field::Liked, false, ""), Rule::new(Field::Tempo, false, "120"), Rule::new(Field::Artist, false, " ")],
            most: 25,
            ..Default::default()
        };
        assert_eq!(said(&s), "Liked: Yes · Tempo at least 120 BPM · At most 25 songs (Recently added)");
        assert_eq!(said(&Smart { any: true, most: 0, ..s }), "Liked: Yes or Tempo at least 120 BPM");
        let not = Rule { field: "genre".into(), other: true, value: "electronic".into() };
        assert_eq!(said(&Smart { rules: vec![not], ..Smart::default() }), "Genre is not Electronic");
        assert_eq!(said(&Smart::default()), "");
        for i in 0..4 {
            assert!(start(i).1.rules.iter().all(Rule::whole));
        }
    }
}
