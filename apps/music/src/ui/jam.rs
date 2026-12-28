//! The Jam in the window: starting and joining, the panel (link, people, rules), and the player that follows it. What
//! must be played and when comes from `crate::jam`; everything the person does (play, skip, queue…) goes to the Jam
//! instead of the player while it lasts. Leaving gives back the person's own queue, where it was.

use super::{
    App, Hit, Menu, MenuAct, Modal, Panel,
    draw::{self, ic},
    with_app,
};
use crate::{
    audio::{Cmd, Growth, Note, Spec},
    i18n::{fill, tr},
    jam::{
        self, Code, bridge,
        discord::{Activity, Presence},
        proto::{self, Item, Phase, Rules, State, Why},
        session::Session,
        sync::{Action, Caps, Event, Report},
    },
    library::Track,
    there, yt,
};
use plume_ui::{
    Align, Btn, Canvas, Color, Cx, Font, Pt, Rect, St, icons,
    parts::{BTN_H, TOGGLE_W},
    rect,
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
};

/// The window's timer while a Jam lasts, in milliseconds.
pub const EVERY: u32 = 50;

/// The dialogs of the Jam.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// The name shown to the others, then a new Jam.
    Start,
    /// The link of a Jam. `true`: what was typed is not one.
    Link(bool),
    /// Join this one? (And the name shown to the others.)
    Join(Code),
    Name,
    End,
}

/// What the person was playing before.
struct Saved {
    queue: Vec<String>,
    qpos: usize,
    unshuffled: Option<Vec<String>>,
    context: String,
    queue_from: Option<String>,
    key: Option<String>,
    pos: f64,
    playing: bool,
}

impl Saved {
    /// As it is kept in queue.json (`App::save_queue`).
    fn json(&self) -> serde_json::Value {
        serde_json::json!({ "queue": self.queue, "pos": self.qpos, "context": self.context, "from": self.queue_from, "at": self.pos, "unshuffled": self.unshuffled })
    }
}

pub struct Live {
    pub s: Session,
    /// None: not in yet (connecting).
    saved: Option<Saved>,
    made: bool,
    /// The library's song for each song of the Jam.
    keys: HashMap<String, String>,
    /// The engine's song, and the song of the Jam it is.
    engine: Option<(u64, String)>,
    /// Sounds fetched ahead.
    fetched: HashMap<String, (PathBuf, Option<Arc<Growth>>)>,
    busy: HashSet<String>,
    /// Where our own song was when we started the Jam (and whether it played).
    resume: Option<(f64, bool)>,
}

impl Live {
    /// Songs whose files were moved have another key.
    pub(super) fn rename(&mut self, one: &impl Fn(&mut String)) {
        self.keys.values_mut().for_each(one);
        if let Some(s) = &mut self.saved {
            s.queue.iter_mut().chain(s.unshuffled.iter_mut().flatten()).chain(&mut s.key).for_each(one);
        }
    }
}

/// Why the last Jam did not go, shown in the panel with a way to try again.
pub struct Trouble {
    pub why: Why,
    again: Option<Code>,
}

fn reason(w: Why) -> &'static str {
    match w {
        Why::Unreachable => tr("The Jam server cannot be reached. Check your connection."),
        Why::Gone => tr("This Jam is over, or the link is wrong."),
        Why::Full => tr("This Jam is full (20 people)."),
        Why::Locked => tr("The host locked this Jam: nobody new can come in."),
        Why::Removed => tr("The host removed you from this Jam."),
        Why::Version => tr("Update Plume Music to join this Jam."),
        Why::Host => tr("The host ended the Jam."),
        Why::Time => tr("The Jam ended: they last 12 hours at most."),
        Why::Empty | Why::Left => tr("The Jam is over."),
    }
}

impl App {
    /// In a Jam (joined): the player follows it.
    pub fn in_jam(&self) -> bool {
        self.jam.as_ref().is_some_and(|j| j.saved.is_some())
    }

    // ───────────────────────── starting, joining, leaving ─────────────────────────

    pub fn jam_name(&self) -> String {
        let n = proto::clean(&self.set.jam_name, proto::MAX_NAME);
        if n.is_empty() { tr("Guest").into() } else { n }
    }

    pub fn jam_ask(&mut self, a: Ask, cx: &mut Cx) {
        self.modal_text = match &a {
            Ask::Start | Ask::Join(_) | Ask::Name => self.jam_name(),
            Ask::Link(true) => self.modal_text.clone(),
            _ => String::new(),
        };
        self.edit_for = if a == Ask::End { None } else { Some("modal") };
        self.edit_shown = None;
        self.modal = Some(Modal::Jam(a));
        cx.repaint();
    }

    /// A link was opened (a page, Discord, the command line): asked first, whatever opened it.
    pub fn jam_opened(&mut self, link: &str, cx: &mut Cx) {
        match jam::parse_link(link) {
            Some(c) if self.jam.as_ref().is_some_and(|j| j.s.sync.code.as_ref() == Some(&c)) => self.jam_show(cx),
            Some(c) => self.jam_ask(Ask::Join(c), cx),
            None => self.say(tr("This is not the link of a Jam."), cx),
        }
    }

    pub fn jam_modal_ok(&mut self, a: Ask, text: &str, cx: &mut Cx) {
        match a {
            Ask::Link(_) => match jam::parse_link(text) {
                Some(c) => self.jam_ask(Ask::Join(c), cx),
                None => {
                    self.modal = Some(Modal::Jam(Ask::Link(true)));
                    self.edit_shown = None;
                }
            },
            Ask::Start | Ask::Join(_) | Ask::Name => {
                let n = proto::clean(text, proto::MAX_NAME);
                if self.set.jam_name != n && n != tr("Guest") {
                    self.set.jam_name = n;
                    self.set.save();
                }
                self.close_modal(cx);
                match a {
                    Ask::Start => self.jam_begin(None, cx),
                    Ask::Join(c) => self.jam_begin(Some(c), cx),
                    _ => {
                        let n = self.jam_name();
                        self.jam_cmd(proto::Cmd::Name(n), cx);
                    }
                }
            }
            Ask::End => {
                self.close_modal(cx);
                self.jam_cmd(proto::Cmd::End, cx);
            }
        }
    }

    fn jam_begin(&mut self, code: Option<Code>, cx: &mut Cx) {
        self.jam_leave(cx);
        self.jam_trouble = None;
        let sender = self.win.sender();
        let made = code.is_none();
        let name = self.jam_name();
        let s = Session::start(code, &name, Caps { rate: true }, move || {
            sender.send(|h, cx| {
                if let Some(app) = with_app(h) {
                    app.jam_pump(cx);
                    app.kick(cx);
                }
            });
        });
        self.jam = Some(Live { s, saved: None, made, keys: HashMap::new(), engine: None, fetched: HashMap::new(), busy: HashSet::new(), resume: None });
        self.win.timer(super::JAM, Some(EVERY));
        self.jam_scroll = 0.0;
        self.jam_show(cx);
    }

    /// The panel, wherever there is room for it.
    pub fn jam_show(&mut self, cx: &mut Cx) {
        if self.now_open || self.win_w <= 980.0 {
            self.show_now(true);
            if self.now_panel != Some(Panel::Jam) {
                self.toggle_now_panel(Panel::Jam);
            }
        } else if self.panel != Some(Panel::Jam) {
            self.toggle_panel(Panel::Jam, cx);
        }
        cx.repaint();
    }

    pub fn jam_button(&mut self, cx: &mut Cx) {
        if self.now_open {
            self.toggle_now_panel(Panel::Jam);
        } else if self.win_w <= 980.0 {
            self.jam_show(cx);
        } else {
            self.toggle_panel(Panel::Jam, cx);
        }
    }

    pub fn jam_leave(&mut self, cx: &mut Cx) {
        if let Some(j) = &mut self.jam {
            j.s.leave();
            self.jam_over(cx);
        }
    }

    /// Joined: what the person played is put aside.
    fn jam_enter(&mut self) {
        // (a song that waits for the network, or that is ready to go on, keeps its place too)
        let pos = self.song_place();
        let key = self.current().filter(|t| self.queue.get(self.qpos) == Some(&t.key)).map(|t| t.key.clone());
        let playing = self.st.playing;
        let saved = Saved {
            queue: std::mem::take(&mut self.queue),
            qpos: std::mem::take(&mut self.qpos),
            unshuffled: self.unshuffled.take(),
            context: std::mem::replace(&mut self.context, tr("Jam").into()),
            queue_from: self.queue_from.take(),
            pos: if key.is_some() { pos } else { 0.0 },
            key,
            playing,
        };
        self.load_gen += 1;
        self.loading = None;
        self.prepared = None;
        self.cur = None;
        self.resume = None;
        self.queue_over = false;
        self.trouble.wait = None;
        self.engine.send(Cmd::Next(None));
        self.engine.send(Cmd::Pause);
        self.st.playing = false;
        let Some(j) = &mut self.jam else { return };
        // the one who starts it brings the queue, from the song that plays
        if j.made && j.s.sync.queue.is_empty() {
            let at = saved.qpos;
            let mut songs = Vec::new();
            let mut start = 0;
            let mut whole = false;
            for (i, k) in saved.queue.iter().enumerate() {
                if let Some(s) = self.lib.tracks.get(k).and_then(bridge::song) {
                    if i == at {
                        start = songs.len();
                        whole = true;
                    }
                    songs.push(s);
                }
            }
            if whole {
                j.resume = Some((saved.pos, saved.playing));
                j.s.sync.cmd(proto::Cmd::Set(songs, start));
                j.s.flush();
            }
        }
        j.saved = Some(saved);
    }

    /// Out of the Jam: the person's own queue, ready where it was.
    fn jam_over(&mut self, cx: &mut Cx) {
        self.win.timer(super::JAM, None);
        let Some(j) = self.jam.take() else { return };
        if let Some(s) = j.saved {
            self.load_gen += 1;
            self.engine.send(Cmd::Speed(1.0));
            self.engine.send(Cmd::Pause);
            self.st.playing = false;
            self.loading = None;
            self.prepared = None;
            self.cur = None;
            self.queue = s.queue;
            self.qpos = s.qpos;
            self.unshuffled = s.unshuffled;
            self.context = s.context;
            self.queue_from = s.queue_from;
            self.lib.tracks.retain(|k, _| !bridge::only_named(k));
            let song = s.key.or_else(|| self.queue.get(self.qpos).cloned()).and_then(|k| self.lib.tracks.get(&k).cloned());
            if let Some(t) = song {
                let path = t.path.clone().filter(|p| there::file(p)).or_else(|| yt::cached(&t));
                if let Some(path) = path {
                    let id = self.new_id();
                    self.cur = Some((id, t.key.clone()));
                    self.engine.send(Cmd::Load(Spec { id, path, growth: None, gain_db: self.gain(&t), start_at: s.pos }, false));
                    self.st.pos = s.pos;
                    self.prepare_next();
                } else {
                    // (its sound is fetched when Play is pressed)
                    self.resume = Some((t.key.clone(), s.pos));
                }
                self.on_track_change(&t, cx);
            }
            self.rows_for = None;
            self.queue_dirty = true;
            self.update_smtc();
        }
        self.update_presence();
        cx.repaint();
    }

    // ───────────────────────── what the person does ─────────────────────────

    /// Asks the Jam; says why not when it cannot be.
    pub fn jam_cmd(&mut self, c: proto::Cmd, cx: &mut Cx) {
        let Some(j) = &mut self.jam else { return };
        use proto::Cmd as C;
        let free = matches!(c, C::Name(_) | C::Rules(_) | C::Kick(_) | C::Host(_) | C::End);
        if !free && !j.s.sync.can_control() {
            self.say(tr("Only the host controls the music of this Jam."), cx);
            return;
        }
        j.s.sync.cmd(c);
        j.s.flush();
        self.jam_pump(cx);
    }

    /// Songs at the end of the Jam's queue, or next.
    pub fn jam_add(&mut self, keys: &[String], next: bool) {
        let songs: Vec<_> = keys.iter().filter_map(|k| self.lib.tracks.get(k)).filter_map(bridge::song).collect();
        let Some(j) = &mut self.jam else { return };
        let no = if songs.is_empty() {
            tr("Your friends could not find this song: it has no artist.")
        } else if !j.s.sync.can_control() {
            tr("Only the host controls the music of this Jam.")
        } else {
            j.s.sync.cmd(proto::Cmd::Add(songs, next));
            j.s.flush();
            return;
        };
        self.jam_said = Some(no);
    }

    /// A whole list, from this song.
    pub fn jam_play_list(&mut self, keys: &[String], start: usize, cx: &mut Cx) {
        let mut songs = Vec::new();
        let mut at = 0;
        for (i, k) in keys.iter().enumerate() {
            if let Some(s) = self.lib.tracks.get(k).and_then(bridge::song) {
                if i == start {
                    at = songs.len();
                }
                songs.push(s);
            }
        }
        if songs.is_empty() {
            self.say(tr("Your friends could not find this song: it has no artist."), cx);
            return;
        }
        self.jam_cmd(proto::Cmd::Set(songs, at), cx);
    }

    pub fn jam_seek(&mut self, t: f64) {
        let Some(j) = &mut self.jam else { return };
        if j.s.sync.can_control() {
            j.s.sync.cmd(proto::Cmd::Seek(t));
            j.s.flush();
        } else {
            self.toast = Some((tr("Only the host controls the music of this Jam.").into(), std::time::Instant::now()));
        }
    }

    /// A song this PC only knows by its name is not one to keep: it says so (true).
    pub(super) fn jam_only(&mut self, key: &str, cx: &mut Cx) -> bool {
        let only = bridge::only_named(key);
        if only {
            self.say(tr("No safe match for this song on this PC: you join in at the next one."), cx);
        }
        only
    }

    /// The person's own queue, while a Jam plays another (as it is kept in queue.json).
    pub fn jam_saved(&self) -> Option<serde_json::Value> {
        Some(self.jam.as_ref()?.saved.as_ref()?.json())
    }

    /// The song of the Jam at this place of the queue.
    pub fn jam_item(&self, i: usize) -> Option<String> {
        self.jam.as_ref()?.s.sync.queue.get(i).map(|q| q.id.clone())
    }

    pub fn jam_go(&mut self, i: usize, cx: &mut Cx) {
        if let Some(id) = self.jam_item(i) {
            self.jam_cmd(proto::Cmd::Go(id), cx);
        }
    }

    pub fn jam_toggle(&mut self, cx: &mut Cx) {
        let on = self.jam.as_ref().is_some_and(|j| matches!(j.s.sync.play.phase, Phase::Playing | Phase::Loading));
        self.jam_cmd(if on { proto::Cmd::Pause } else { proto::Cmd::Play }, cx);
    }

    /// Clicks in the panel.
    pub fn jam_act(&mut self, a: &'static str, cx: &mut Cx) {
        let rules = self.jam.as_ref().map(|j| j.s.sync.rules).unwrap_or_default();
        match a {
            "start" => self.jam_ask(Ask::Start, cx),
            "join" => self.jam_ask(Ask::Link(false), cx),
            "again" => {
                if let Some(t) = self.jam_trouble.take() {
                    self.jam_begin(t.again, cx);
                }
            }
            "dismiss" => self.jam_trouble = None,
            "cancel" | "leave" => self.jam_leave(cx),
            "end" => self.jam_ask(Ask::End, cx),
            "name" => self.jam_ask(Ask::Name, cx),
            "copy" => {
                if let Some(l) = self.jam.as_ref().and_then(|j| j.s.link()) {
                    self.jam_copy(l, cx);
                }
            }
            "discord" => {
                if let Some(l) = self.jam.as_ref().and_then(|j| j.s.link()) {
                    let text = fill(tr("**Listen with me on Plume Music**: the same songs, at the same moment.\n{link}"), &[&l]);
                    self.jam_copy(text, cx);
                }
            }
            "host_only" => self.jam_cmd(proto::Cmd::Rules(Rules { host_only: !rules.host_only, ..rules }), cx),
            "preview" => self.jam_cmd(proto::Cmd::Rules(Rules { preview: !rules.preview, ..rules }), cx),
            "locked" => self.jam_cmd(proto::Cmd::Rules(Rules { locked: !rules.locked, ..rules }), cx),
            _ => {}
        }
        cx.repaint();
    }

    fn jam_copy(&mut self, text: String, cx: &mut Cx) {
        // a test never touches the clipboard
        #[cfg(feature = "test-hook")]
        if std::env::var_os("PLUME_MUSIC_TEST_PORT").is_some() {
            self.jam_copied = text;
            self.say(tr("Copied"), cx);
            return;
        }
        if self.win.copy_text(&text) {
            self.say(tr("Copied"), cx);
        }
    }

    pub fn jam_person_menu(&mut self, i: usize, p: Pt, cx: &mut Cx) {
        let Some(j) = &self.jam else { return };
        let Some(who) = j.s.sync.people.get(i).cloned() else { return };
        if who.id == j.s.sync.me {
            self.jam_ask(Ask::Name, cx);
            return;
        }
        if !j.s.sync.is_host() {
            return;
        }
        let items = vec![
            (who.name.clone(), MenuAct::Header),
            (tr("Make host").into(), MenuAct::JamHost(who.id.clone())),
            (tr("Remove from the Jam").into(), MenuAct::JamKick(who.id)),
        ];
        self.menu = Some(Menu { x: p.x - 150.0, y: p.y + 8.0, items });
        cx.repaint();
    }

    // ───────────────────────── what the Jam does ─────────────────────────

    /// Called by the timer and when something came in.
    pub fn jam_pump(&mut self, cx: &mut Cx) {
        let st = self.engine.status();
        let Some(j) = &mut self.jam else { return };
        let epoch = j.s.epoch();
        let item = j.engine.as_ref().filter(|e| Some(e.0) == st.id).map(|e| e.1.clone());
        let at = st.at.map(|i| epoch.ms(i)).unwrap_or(0.0);
        let report = Report { item, pos: st.pos, at, playing: st.playing, buffering: st.buffering };
        let (actions, events) = j.s.pump(&report);
        if !events.is_empty() {
            cx.repaint();
        }
        // in: first of all (what comes next is about the Jam's songs)
        if events.iter().any(|e| matches!(e, Event::Joined(false))) && !self.in_jam() {
            self.jam_enter();
        }
        let mut over = None;
        for e in events {
            match e {
                Event::Joined(back) => {
                    self.jam_queue(cx);
                    // (back after a cut: the song that could not be had meanwhile is asked for again)
                    if back {
                        self.jam_retry(cx);
                    }
                }
                Event::Queue => self.jam_queue(cx),
                Event::Now => self.jam_now(cx),
                Event::Refused(why, of) => self.jam_refused(&why, &of, cx),
                Event::Over(why) => over = Some(why),
                Event::Link(_) | Event::People | Event::Rules => {}
            }
        }
        for a in actions {
            self.jam_do(a, cx);
        }
        if let Some(why) = over {
            let was_in = self.in_jam();
            let again = self.jam.as_ref().and_then(|j| j.s.sync.code.clone());
            self.jam_over(cx);
            if why != Why::Left {
                self.jam_trouble = Some(Trouble { why, again });
                if was_in {
                    self.say(reason(why), cx);
                }
            }
        }
    }

    fn jam_refused(&mut self, why: &str, of: &str, cx: &mut Cx) {
        let text = match why {
            "host" => tr("Only the host controls the music of this Jam."),
            "full" => tr("The queue of the Jam is full (200 songs)."),
            "rate" => tr("Too fast: wait a moment."),
            "offline" => tr("Reconnecting to the Jam…"),
            "track" => tr("Your friends could not find this song: it has no artist."),
            _ => return,
        };
        self.note(format!("jam refused {why} {of}"));
        self.say(text, cx);
    }

    /// The Jam's queue, as the window's.
    fn jam_queue(&mut self, cx: &mut Cx) {
        let Some(j) = &mut self.jam else { return };
        if j.saved.is_none() {
            return;
        }
        let mut queue = Vec::new();
        let mut bare = Vec::new();
        for i in &j.s.sync.queue {
            let key = match j.keys.get(&i.id).filter(|k| self.lib.tracks.contains_key(*k)) {
                Some(k) => k.clone(),
                None => {
                    let k = bridge::put(bridge::track(i, &self.lib.tracks), &mut self.lib.tracks);
                    j.keys.insert(i.id.clone(), k.clone());
                    k
                }
            };
            if self.lib.tracks.get(&key).is_some_and(|t| t.cover.is_none() && !t.local() && !bridge::only_named(&key)) {
                bare.push(key.clone());
            }
            queue.push(key);
        }
        let keep: HashSet<&str> = j.s.sync.queue.iter().map(|i| i.id.as_str()).collect();
        j.keys.retain(|id, _| keep.contains(id.as_str()));
        j.fetched.retain(|id, _| keep.contains(id.as_str()));
        self.queue = queue;
        self.jam_place();
        self.jam_covers(bare);
        // our own song goes on where it was
        let first = self.jam.as_mut().and_then(|j| if j.s.sync.play.cur.is_some() { j.resume.take() } else { None });
        if let Some((pos, playing)) = first {
            if pos > 1.0 {
                self.jam_cmd(proto::Cmd::Seek(pos), cx);
            }
            if !playing {
                self.jam_cmd(proto::Cmd::Pause, cx);
            }
        }
        cx.repaint();
    }

    fn jam_place(&mut self) {
        if let Some(j) = &self.jam
            && let Some(i) = j.s.sync.play.cur.as_ref().and_then(|c| j.s.sync.queue.iter().position(|q| q.id == *c))
        {
            self.qpos = i;
        }
        self.qpos = self.qpos.min(self.queue.len().saturating_sub(1));
    }

    fn jam_now(&mut self, cx: &mut Cx) {
        if !self.in_jam() {
            return;
        }
        self.jam_queue(cx);
        if self.jam.as_ref().is_some_and(|j| j.s.sync.waiting()) {
            self.loading = None;
        }
        self.update_smtc();
    }

    /// Covers of songs this PC did not know (Apple's public search; from the video otherwise). No address ever comes
    /// from the others.
    fn jam_covers(&mut self, keys: Vec<String>) {
        for k in keys.into_iter().take(40) {
            if !self.resolving.insert(format!("cover:{k}")) {
                continue;
            }
            let Some(t) = self.lib.tracks.get(&k).cloned() else { continue };
            let sender = self.win.sender();
            self.pool.run(move || {
                let cover =
                    if offline() { None } else { yt::itunes_cover(&t) }.or_else(|| t.yt.as_ref().map(|y| format!("https://i.ytimg.com/vi/{y}/hqdefault.jpg")));
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h)
                        && let Some(t) = app.lib.tracks.get_mut(&k)
                    {
                        t.cover = cover;
                        if let Some(src) = app.current().and_then(crate::art::source) {
                            app.prepare_art(&src);
                        }
                        cx.repaint();
                    }
                });
            });
        }
    }

    /// An order of the Jam for the player.
    fn jam_do(&mut self, a: Action, cx: &mut Cx) {
        let Some(epoch) = self.jam.as_ref().map(|j| j.s.epoch()) else { return };
        match a {
            Action::Load { item, pos } => self.jam_load(item, Some(pos), cx),
            Action::Preload { item } => self.jam_load(item, None, cx),
            Action::Play { pos, at, .. } | Action::Seek { pos, at } => {
                self.engine.send(Cmd::PlayAt(pos, epoch.instant(at)));
                self.st.playing = true;
                self.update_smtc();
            }
            Action::Pause { pos } => {
                self.engine.send(Cmd::Pause);
                if (self.engine.status().pos - pos).abs() > 0.3 {
                    self.engine.send(Cmd::Seek(pos));
                    self.st.pos = pos;
                }
                self.st.playing = false;
                self.update_smtc();
            }
            Action::Rate(r) => self.engine.send(Cmd::Speed(r)),
            Action::Stop => {
                self.load_gen += 1;
                self.engine.send(Cmd::Pause);
                self.st.playing = false;
                self.loading = None;
                self.cur = None;
                if let Some(j) = &mut self.jam {
                    j.engine = None;
                }
                self.update_smtc();
            }
        }
        cx.repaint();
    }

    /// Finds a song's sound. `load`: to play it, from there; otherwise fetched ahead.
    fn jam_load(&mut self, item: Item, load: Option<f64>, cx: &mut Cx) {
        let Some(j) = &mut self.jam else { return };
        let Some(key) = j.keys.get(&item.id).cloned() else {
            j.s.sync.cannot(&item.id);
            j.s.flush();
            return;
        };
        let Some(t) = self.lib.tracks.get(&key).cloned() else { return };
        if load.is_some() {
            self.load_gen += 1;
            self.engine.send(Cmd::Pause);
            self.engine.send(Cmd::Speed(1.0));
            self.st.playing = false;
            self.cur = None;
            self.loading = Some(key.clone());
            j.engine = None;
            self.jam_place();
            self.on_track_change(&t, cx);
        }
        let ahead = self.jam.as_ref().and_then(|j| j.fetched.get(&item.id).cloned());
        if let Some((path, growth)) = ahead.or_else(|| t.path.clone().filter(|p| there::file(p)).map(|p| (p, None))) {
            let failed = growth.as_ref().is_some_and(|g| g.failed.load(Ordering::Acquire));
            if !failed {
                self.jam_loaded(&item.id, &key, path, growth, load, cx);
                return;
            }
        }
        let named = bridge::only_named(&key);
        if !named && !yt::can_fetch(&t) {
            if load.is_some() && self.modal.is_none() {
                self.modal = Some(Modal::Tools);
            }
            self.jam_cannot(&item.id, load.is_some().then_some(key), cx);
            return;
        }
        let Some(j) = &mut self.jam else { return };
        // already on its way: the same answer serves both
        if !j.busy.insert(item.id.clone()) {
            return;
        }
        if !named {
            self.level_early(&t);
        }
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let found = if named { if offline() { None } else { yt::find_match(&t, None).filter(|g| bridge::safe(&t, g)) } } else { Some(t) };
            let got = found.as_ref().filter(|t| t.playable()).map(|t| if yt::can_fetch(t) || t.local() { yt::fetch(t) } else { Err(yt::NO_YTDLP.into()) });
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                let Some(j) = &mut app.jam else { return };
                j.busy.remove(&item.id);
                if j.s.sync.item(&item.id).is_none_or(|i| *i != item) {
                    return; // removed, or another Jam
                }
                let playing = j.s.sync.play.cur.as_deref() == Some(item.id.as_str());
                if let (true, Some(t)) = (named, &found) {
                    // the safe match takes its place
                    j.keys.insert(item.id.clone(), t.key.clone());
                    app.lib.tracks.entry(t.key.clone()).or_insert_with(|| Track { added: 0, ..t.clone() });
                    app.jam_queue(cx);
                }
                match (found, got) {
                    (Some(t), Some(Ok((path, growth)))) => {
                        let done = growth.done.load(Ordering::Acquire);
                        let pos = app.jam.as_ref().map(|j| j.s.sync.play.pos).unwrap_or(0.0);
                        app.jam_loaded(&item.id, &t.key, path, (!done).then_some(growth), playing.then_some(pos), cx);
                    }
                    (_, Some(Err(e))) => {
                        app.note(format!("jam fetch failed: {e}"));
                        if playing && e == yt::NO_YTDLP {
                            if app.modal.is_none() {
                                app.modal = Some(Modal::Tools);
                            }
                        } else if playing {
                            app.say(fill(tr("Could not play this song: {s}"), &[&e]), cx);
                        }
                        app.jam_cannot(&item.id, playing.then_some(key), cx);
                    }
                    _ => app.jam_cannot(&item.id, playing.then_some(key), cx),
                }
            });
        });
        cx.repaint();
    }

    fn jam_loaded(&mut self, item: &str, key: &str, path: PathBuf, growth: Option<Arc<Growth>>, load: Option<f64>, cx: &mut Cx) {
        let id = self.new_id();
        let Some(j) = &mut self.jam else { return };
        j.fetched.insert(item.to_string(), (path.clone(), growth.clone()));
        match load {
            Some(pos) => {
                let Some(t) = self.lib.tracks.get(key).cloned() else { return };
                let growth = growth.filter(|g| !g.done.load(Ordering::Acquire));
                j.engine = Some((id, item.to_string()));
                self.cur = Some((id, key.to_string()));
                self.loading = Some(key.to_string());
                let spec = Spec { id, path, growth, gain_db: self.gain(&t), start_at: pos };
                self.engine.send(Cmd::Load(spec, false));
                self.after_start(cx);
            }
            None => {
                j.s.sync.fetched(item);
                j.s.flush();
            }
        }
    }

    /// `shown`: the song that should play (it stays shown, silent).
    fn jam_cannot(&mut self, item: &str, shown: Option<String>, cx: &mut Cx) {
        if let Some(j) = &mut self.jam {
            j.s.sync.cannot(item);
            j.s.flush();
        }
        if let Some(k) = shown {
            self.loading = None;
            self.cur = Some((0, k));
        }
        cx.repaint();
    }

    /// yt-dlp was just installed: the song that could not play is tried again.
    pub fn jam_retry(&mut self, cx: &mut Cx) {
        let item = self.jam.as_ref().filter(|j| j.s.sync.waiting()).and_then(|j| j.s.sync.current().cloned());
        if let Some(i) = item {
            let pos = self.jam.as_ref().map(|j| j.s.sync.play.pos).unwrap_or(0.0);
            self.jam_load(i, Some(pos), cx);
        }
    }

    /// News from the engine, in a Jam.
    pub fn jam_note(&mut self, n: Note, cx: &mut Cx) {
        let Some(j) = &mut self.jam else { return };
        let Some((id, item)) = j.engine.clone() else { return };
        match n {
            Note::Ready(x) if x == id => {
                j.s.sync.ready(&item);
                j.s.flush();
                self.loading = None;
            }
            Note::Ended(x) if x == id => {
                j.s.sync.ended(&item);
                j.s.flush();
                if std::mem::take(&mut self.sleep_end_of_song) {
                    self.jam_leave(cx);
                }
            }
            Note::Failed(x, e) if x == id => {
                j.fetched.remove(&item);
                j.engine = None;
                self.note(format!("engine failed: {e}"));
                let key = self.cur.as_ref().map(|c| c.1.clone());
                if let Some(t) = self.current().cloned()
                    && let Some(p) = yt::cached(&t)
                {
                    let _ = std::fs::remove_file(p);
                }
                self.say(fill(tr("Could not play this song: {s}"), &[&e]), cx);
                self.jam_cannot(&item, key, cx);
            }
            _ => {}
        }
        cx.repaint();
    }

    // ───────────────────────── Discord ─────────────────────────

    /// What Discord shows (only when the person wants it, and this build can).
    pub fn update_presence(&mut self) {
        if !self.set.discord {
            self.presence = None;
            return;
        }
        if self.presence.is_none() {
            self.presence = Presence::start();
        }
        let Some(p) = &self.presence else { return };
        let join = self.jam.as_ref().filter(|j| j.saved.is_some() && !j.s.sync.rules.locked).and_then(|j| j.s.link());
        let playing = self.st.playing;
        p.set(self.current().filter(|_| playing).map(|t| {
            let now = crate::library::now();
            let times = (t.dur > 1.0).then(|| (now.saturating_sub(self.st.pos as u64), now + (t.dur - self.st.pos).max(0.0) as u64));
            // (the buttons are shown to the person's friends: in the app's language)
            let labels = (tr("Join the Jam").to_string(), tr("Listen on Plume Music").to_string());
            Activity { title: t.title.clone(), artist: t.artist.clone(), album: t.album.clone(), cover: t.cover.clone(), times, join, labels }
        }));
    }

    // ───────────────────────── the panel ─────────────────────────

    pub fn paint_jam(&mut self, c: &mut Canvas, r: Rect, big: bool) {
        self.jam_rect = r;
        let p = self.pal.clone();
        let white = Color::hex(0xffffff);
        let (ink, soft, dim) = if big { (white, white.fade(0.8), white.fade(0.66)) } else { (p.t1, p.t2, p.t3) };
        let accent = if big { p.accent.mix(white, 0.4) } else { p.accent };
        let box_fill = if big { white.fade(0.1) } else { p.fill };
        let x = r.x + 20.0;
        let w = r.w - 40.0;
        c.clip(r);
        let mut y = r.y + 6.0 - self.jam_scroll;
        match &self.jam {
            None => {
                // nothing yet
                draw::text(c, tr("Listen together"), rect(x, y, w, 34.0), 24.0, 800, ink, Align::Left);
                y += 42.0;
                let text =
                    tr("Start a Jam and send the link to your friends: everyone hears the same songs at the same moment, each from their own Plume Music.");
                y += draw::text_wrap(c, text, rect(x, y, w, 0.0), 14.0, 400, soft, Align::Left, true) + 20.0;
                if let Some(t) = &self.jam_trouble {
                    let (why, again) = (t.why, t.why == Why::Unreachable || t.again.is_some() && matches!(t.why, Why::Locked | Why::Full));
                    let text = reason(why);
                    let th = draw::text_wrap(c, text, rect(x + 42.0, 0.0, w - 80.0, 0.0), 13.5, 500, ink, Align::Left, false);
                    let bh = th + 28.0 + if again { 44.0 } else { 0.0 };
                    let b = rect(x, y, w, bh);
                    let red = Color::hex(if p.dark || big { 0xff6b6b } else { 0xc81e1e });
                    c.fill_round(b, 14.0, red.fade(0.14));
                    c.icon(&ic::INFO, rect(b.x + 14.0, b.y + 14.0, 18.0, 18.0), red);
                    draw::text_wrap(c, text, rect(x + 42.0, y + 13.0, w - 80.0, 0.0), 13.5, 500, ink, Align::Left, true);
                    self.icon_btn(c, &icons::CLOSE, rect(b.right() - 34.0, b.y + 8.0, 26.0, 26.0), Hit::Jam("dismiss"), false);
                    if again {
                        let l = tr("Try again");
                        let bw = c.btn_w(&Btn::new(l));
                        self.pill(c, rect(b.x + 42.0, b.bottom() - 46.0, bw, BTN_H), l, false, Hit::Jam("again"));
                    }
                    y += bh + 18.0;
                }
                self.pill(c, rect(x, y, w, 36.0), tr("Start a Jam"), true, Hit::Jam("start"));
                y += 44.0;
                self.pill(c, rect(x, y, w, 36.0), tr("Join with a link"), false, Hit::Jam("join"));
                y += 62.0;
                let text =
                    tr("No sound goes from one PC to another: each one plays the song itself. A Jam ends by itself after 12 hours, and nothing of it is kept.");
                y += draw::text_wrap(c, text, rect(x, y, w, 0.0), 12.0, 400, dim, Align::Left, true) + 20.0;
            }
            Some(j) if j.saved.is_none() => {
                draw::text(c, tr("Connecting…"), rect(x, y, w, 34.0), 24.0, 800, ink, Align::Left);
                y += 42.0;
                let text = if j.made { tr("Your Jam is starting.") } else { tr("Joining the Jam.") };
                c.text(text, rect(x, y, w, 22.0), Font::Body, soft, Align::Left);
                y += 40.0;
                self.pill(c, rect(x, y, w, 36.0), tr("Cancel"), false, Hit::Jam("cancel"));
                y += 60.0;
            }
            Some(j) => {
                let s = &j.s.sync;
                let (linked, is_host, rules, me, host, waiting) = (s.linked, s.is_host(), s.rules, s.me.clone(), s.host.clone(), s.waiting());
                let people = s.people.clone();
                let link = j.s.link().unwrap_or_default();
                // the state
                draw::text(c, tr("Jam"), rect(x, y, w, 34.0), 24.0, 800, ink, Align::Left);
                let (dot, label) = if linked { (Color::hex(0x22c55e), tr("In sync")) } else { (Color::hex(0xf59e0b), tr("Reconnecting…")) };
                let lw = c.text_width(label, Font::SmallBold) + 34.0;
                let chip = rect(x + w - lw, y + 5.0, lw, 24.0);
                c.fill_round(chip, 12.0, dot.fade(0.18));
                c.fill_round(rect(chip.x + 11.0, chip.y + 8.0, 8.0, 8.0), 4.0, dot);
                c.text(label, rect(chip.x + 24.0, chip.y, lw - 28.0, 24.0), Font::SmallBold, ink, Align::Left);
                y += 46.0;
                if waiting {
                    let text = tr("No safe match for this song on this PC: you join in at the next one.");
                    let th = draw::text_wrap(c, text, rect(x + 42.0, 0.0, w - 56.0, 0.0), 13.0, 500, ink, Align::Left, false);
                    let b = rect(x, y, w, th + 26.0);
                    c.fill_round(b, 14.0, Color::hex(0xf59e0b).fade(0.16));
                    c.icon(&ic::INFO, rect(b.x + 14.0, b.y + 13.0, 18.0, 18.0), Color::hex(0xf59e0b));
                    draw::text_wrap(c, text, rect(x + 42.0, y + 12.0, w - 56.0, 0.0), 13.0, 500, ink, Align::Left, true);
                    y += b.h + 16.0;
                }
                // the link
                let b = rect(x, y, w, 96.0);
                c.fill_round(b, 14.0, box_fill);
                c.icon(&ic::LINK, rect(b.x + 14.0, b.y + 14.0, 17.0, 17.0), dim);
                let shown = link.trim_start_matches("https://").trim_start_matches("http://");
                c.text(shown, rect(b.x + 40.0, b.y + 8.0, w - 54.0, 28.0), Font::Small, soft, Align::Left);
                let half = (w - 28.0 - 8.0) / 2.0;
                self.pill(c, rect(b.x + 14.0, b.y + 48.0, half, BTN_H), tr("Copy link"), true, Hit::Jam("copy"));
                self.pill(c, rect(b.x + 22.0 + half, b.y + 48.0, half, BTN_H), tr("Copy for Discord"), false, Hit::Jam("discord"));
                y += b.h + 20.0;
                // the people
                let n = if people.len() == 1 { tr("1 person").to_string() } else { fill(tr("{n} people"), &[&people.len().to_string()]) };
                c.text(&n, rect(x, y, w, 24.0), Font::SmallBold, dim, Align::Left);
                y += 28.0;
                for (i, who) in people.iter().enumerate() {
                    let row = rect(r.x + 10.0, y, r.w - 20.0, 46.0);
                    let hit = Hit::JamPerson(i);
                    let mine = who.id == me;
                    let can = mine || is_host;
                    if can {
                        c.row(row, &who.name, self.st(&hit), &hit);
                    }
                    let face = rect(row.x + 10.0, row.y + 6.0, 34.0, 34.0);
                    let hue = [0xfb3e6e, 0x8b5cf6, 0x14b8a6, 0x3b82f6, 0xf97316, 0x22a55e][who.id.bytes().map(usize::from).sum::<usize>() % 6];
                    c.fill_round(face, 17.0, Color::hex(hue));
                    let initial: String = who.name.chars().find(|ch| !ch.is_whitespace()).map(|ch| ch.to_uppercase().collect()).unwrap_or_default();
                    draw::text(c, &initial, face, 15.0, 700, white, Align::Center);
                    let mut name = who.name.clone();
                    if mine {
                        name.push_str(&format!(" ({})", tr("you")));
                    }
                    let badge = if who.id == host { c.text_width(tr("Host"), Font::SmallBold) + 18.0 } else { 0.0 };
                    let nx = face.right() + 12.0;
                    let room = row.right() - nx - badge - 14.0;
                    let nw = (c.text_width(&name, Font::BodyBold) + 4.0).min(room);
                    c.text(&name, rect(nx, row.y + 5.0, nw, 20.0), Font::BodyBold, ink, Align::Left);
                    if badge > 0.0 {
                        let t = rect(nx + nw + 6.0, row.y + 6.0, badge, 18.0);
                        c.fill_round(t, 9.0, accent.fade(0.2));
                        c.text(tr("Host"), t, Font::SmallBold, accent, Align::Center);
                    }
                    let (text, col) = match who.state {
                        State::Ready => (tr("Listening"), dim),
                        State::Loading => (tr("Getting the song…"), dim),
                        State::Cannot => (tr("No safe match, waiting"), Color::hex(0xf59e0b)),
                    };
                    let text = if j_idle(self) { "" } else { text };
                    c.text(text, rect(nx, row.y + 23.0, row.right() - nx - 14.0, 18.0), Font::Small, col, Align::Left);
                    if can {
                        self.hits.add(row, hit);
                    }
                    y += 48.0;
                }
                y += 12.0;
                // the rules
                if is_host {
                    let rows = [
                        ("host_only", tr("Only I control the music"), rules.host_only),
                        ("preview", tr("Show the song on the link"), rules.preview),
                        ("locked", tr("Nobody new can come in"), rules.locked),
                    ];
                    for (name, label, on) in rows {
                        let row = rect(x, y, w, 40.0);
                        c.text(label, rect(x, y, w - 56.0, 40.0), Font::Body, ink, Align::Left);
                        let hit = Hit::Jam(name);
                        c.toggle(rect(row.right() - TOGGLE_W, row.y, TOGGLE_W, row.h), label, self.st(&hit).on(on), &hit);
                        self.hits.add(row, Hit::Jam(name));
                        y += 42.0;
                    }
                } else {
                    let text = if rules.host_only { tr("The host controls the music.") } else { tr("Everyone controls the music and the queue.") };
                    c.text(text, rect(x, y, w, 24.0), Font::Small, dim, Align::Left);
                    y += 32.0;
                }
                y += 12.0;
                if is_host {
                    self.pill(c, rect(x, y, half + 14.0, 38.0), tr("Leave"), false, Hit::Jam("leave"));
                    self.pill(c, rect(x + half + 22.0, y, half + 14.0, 38.0), tr("End for everyone"), false, Hit::Jam("end"));
                } else {
                    self.pill(c, rect(x, y, w, 38.0), tr("Leave the Jam"), false, Hit::Jam("leave"));
                }
                y += 52.0;
            }
        }
        c.unclip();
        let full = y + self.jam_scroll - r.y;
        self.jam_h = full;
        let max = (full - r.h).max(0.0);
        if self.jam_scroll > max {
            self.jam_scroll = max;
        }
        c.scroll_bar(r, full, self.jam_scroll, St::default(), &"jam bar");
    }

    /// Where the Jam is, while this PC does not play it.
    pub fn jam_position(&self) -> Option<f64> {
        let j = self.jam.as_ref().filter(|j| j.saved.is_some())?;
        let silent = self.loading.is_some() || self.cur.as_ref().is_some_and(|c| c.0 == 0);
        if !silent {
            return None;
        }
        j.s.sync.target(j.s.epoch().now())
    }

    pub fn jam_wheel(&mut self, dy: f32) {
        let max = (self.jam_h - self.jam_rect.h).max(0.0);
        self.jam_scroll = (self.jam_scroll - dy * 80.0).clamp(0.0, max);
    }
}

/// Nothing plays: nobody is getting a song.
fn j_idle(app: &App) -> bool {
    app.jam.as_ref().is_none_or(|j| j.s.sync.play.cur.is_none())
}

/// A test never looks for songs or covers online.
fn offline() -> bool {
    cfg!(feature = "test-hook") && std::env::var_os("PLUME_MUSIC_TEST_PORT").is_some()
}

/// The state of the Jam, for the test socket.
#[cfg(feature = "test-hook")]
pub fn state(app: &App) -> serde_json::Value {
    use serde_json::json;
    let st = app.engine.status();
    let Some(j) = &app.jam else {
        return json!({ "jam": null, "trouble": app.jam_trouble.as_ref().map(|t| format!("{:?}", t.why)), "copied": app.jam_copied, "queue": app.queue, "qpos": app.qpos });
    };
    let s = &j.s.sync;
    let now = j.s.epoch().now();
    let target = s.target(now);
    // what is heard now, a moment after it was measured
    let heard = st.at.map(|at| st.pos + if st.playing && !st.buffering { at.elapsed().as_secs_f64() } else { 0.0 });
    json!({
        "jam": { "in": j.saved.is_some(), "link": j.s.link(), "me": s.me, "host": s.host, "linked": s.linked, "waiting": s.waiting(),
            "phase": format!("{:?}", s.play.phase), "cur": s.play.cur, "pos": s.play.pos, "rev": s.play.rev,
            "people": s.people.iter().map(|p| json!({ "id": p.id, "name": p.name, "state": format!("{:?}", p.state) })).collect::<Vec<_>>(),
            "queue": s.queue.iter().map(|i| json!({ "id": i.id, "title": i.song.title })).collect::<Vec<_>>(),
            "rules": { "host_only": s.rules.host_only, "preview": s.rules.preview, "locked": s.rules.locked },
            "target": target, "lags": s.lags(), "rtt": s.clock.rtt() },
        "heard": heard, "drift": match (heard, target) { (Some(h), Some(t)) => Some(h - t), _ => None },
        "copied": app.jam_copied, "queue": app.queue, "qpos": app.qpos, "playing": st.playing, "buffering": st.buffering, "engine_item": j.engine.as_ref().map(|e| e.1.clone()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The app closed during a Jam: the person's own queue is kept whole, with the order before Shuffle.
    #[test]
    fn the_own_queue_is_kept_whole() {
        let keys = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        let mut s = Saved {
            queue: keys("c a b"),
            qpos: 1,
            unshuffled: Some(keys("a b c")),
            context: "Mix".into(),
            queue_from: Some("p1".into()),
            key: Some("a".into()),
            pos: 12.5,
            playing: true,
        };
        let whole = serde_json::json!({ "queue": ["c", "a", "b"], "pos": 1, "context": "Mix", "from": "p1", "at": 12.5, "unshuffled": ["a", "b", "c"] });
        assert_eq!(s.json(), whole);
        s.unshuffled = None;
        assert!(s.json()["unshuffled"].is_null());
    }
}
