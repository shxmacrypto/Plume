//! What this PC's player must do to hear the same thing as the others. Given the messages of the server, what the
//! player reports and the time; gives the player's orders, the messages to send and the news for the window. Nothing
//! here touches the network, the player or the clock, so everything can be tried in a test.

use super::{
    Code,
    clock::Clock,
    proto::{Cmd, Item, Person, Phase, Play, QueueOp, Rules, Server, VERSION, Whole, Why, clean, parse},
};
use serde_json::json;
use std::collections::{HashSet, VecDeque};

/// What the player can do.
#[derive(Clone, Copy, Debug, Default)]
pub struct Caps {
    /// It can play a little faster or slower (inaudible), to close a small gap without a cut.
    pub rate: bool,
}

/// What the player does, at `at` (this PC's clock, ms).
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// The item loaded.
    pub item: Option<String>,
    /// Heard, in seconds.
    pub pos: f64,
    pub at: f64,
    pub playing: bool,
    /// It should play but waits for sound.
    pub buffering: bool,
}

/// Orders for the player. `at`: a moment of this PC's clock (ms).
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Find this song and get it ready at `pos`, silent. Then `ready`, or `cannot`.
    Load { item: Item, pos: f64 },
    /// The next song: get its sound ahead, play nothing. Then `fetched`, or `cannot`.
    Preload { item: Item },
    /// What is heard at `at` must be `pos` (seek there first if needed, silent until then).
    Play { item: String, pos: f64, at: f64 },
    /// Silence, at `pos`.
    Pause { pos: f64 },
    /// We drifted: jump so that what is heard at `at` (now, or very soon) is `pos`, and go on.
    Seek { pos: f64, at: f64 },
    /// Play this much faster or slower (1: as it is). Only with `Caps::rate`.
    Rate(f64),
    /// Nothing to play.
    Stop,
}

/// News for the window (which then reads the fields).
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Linked to the server, or not (it tries again by itself).
    Link(bool),
    /// We are in; `true`: we were here before.
    Joined(bool),
    People,
    Queue,
    Rules,
    /// Another song, or playing, paused…
    Now,
    /// The server said no: ("host" | "rate" | "full" | "track" | "bad" | "offline", about which command).
    Refused(String, String),
    /// The end.
    Over(Why),
}

/// Under this, two PCs sound together.
const GOOD: f64 = 0.012;
/// Without a variable rate, a gap is left alone under this (a seek would be worse).
const LEAVE: f64 = 0.080;
/// With it, a larger gap is jumped.
const JUMP: f64 = 0.250;
/// The rate changes by this at most (about a seventh of a semitone).
const MAX_RATE: f64 = 0.008;
/// After a start or a seek, the player settles (ms).
const SETTLE: f64 = 700.0;
/// Late for a start: this long to get there (ms).
const CATCH_UP: f64 = 250.0;
const SAMPLES: usize = 9;

pub struct Sync {
    // who we are
    pub me: String,
    pub code: Option<Code>,
    name: String,
    dev: String,
    key: Option<String>,
    caps: Caps,
    // the Jam
    pub host: String,
    pub rules: Rules,
    pub people: Vec<Person>,
    pub queue: Vec<Item>,
    pub play: Play,
    pub linked: bool,
    pub over: Option<Why>,
    joined: bool,
    qv: u64,
    pub clock: Clock,
    // the player
    /// The item given to the player, and whether it said it is ready.
    loaded: Option<String>,
    ready: bool,
    /// Songs whose sound is here, and songs this PC cannot play.
    fetched: HashSet<String>,
    failed: HashSet<String>,
    asked: HashSet<String>,
    /// The state (`Play::rev`) the player follows.
    applied: Option<u64>,
    ended: Option<String>,
    rate: f64,
    settled: f64,
    drifts: Vec<f64>,
    last_report: f64,
    /// How late this player starts and seeks (seconds), learned.
    start_lag: f64,
    seek_lag: f64,
    judged: Judge,
    next_seek: f64,
    seek_gap: f64,
    // out
    out: VecDeque<Out>,
    actions: VecDeque<Action>,
    events: VecDeque<Event>,
}

/// What the next measure tells about.
#[derive(Clone, Copy, PartialEq)]
enum Judge {
    None,
    Start,
    Seek,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Text(String),
    /// A round trip of the clock: the link writes the time at the very moment it sends it.
    Ping,
}

impl Sync {
    /// `code`: the Jam to join (None: a new one).
    pub fn new(code: Option<Code>, name: &str, dev: &str, caps: Caps) -> Sync {
        Sync {
            me: String::new(),
            code,
            name: clean(name, super::proto::MAX_NAME),
            dev: dev.into(),
            key: None,
            caps,
            host: String::new(),
            rules: Rules::default(),
            people: Vec::new(),
            queue: Vec::new(),
            play: Play::default(),
            linked: false,
            over: None,
            joined: false,
            qv: 0,
            clock: Clock::default(),
            loaded: None,
            ready: false,
            fetched: HashSet::new(),
            failed: HashSet::new(),
            asked: HashSet::new(),
            applied: None,
            ended: None,
            rate: 1.0,
            settled: 0.0,
            drifts: Vec::new(),
            last_report: -1.0,
            // (a player with a rate also starts on the dot)
            start_lag: if caps.rate { 0.0 } else { 0.03 },
            seek_lag: if caps.rate { 0.0 } else { 0.08 },
            judged: Judge::None,
            next_seek: 0.0,
            seek_gap: 3000.0,
            out: VecDeque::new(),
            actions: VecDeque::new(),
            events: VecDeque::new(),
        }
    }

    // ───────────────────────── for the window ─────────────────────────

    pub fn is_host(&self) -> bool {
        self.joined && self.me == self.host
    }
    pub fn can_control(&self) -> bool {
        self.joined && (!self.rules.host_only || self.is_host())
    }
    pub fn current(&self) -> Option<&Item> {
        self.item(self.play.cur.as_deref()?)
    }
    pub fn item(&self, id: &str) -> Option<&Item> {
        self.queue.iter().find(|i| i.id == id)
    }
    fn index(&self, id: &str) -> Option<usize> {
        self.queue.iter().position(|i| i.id == id)
    }
    /// Where the song should be (seconds), to show it.
    pub fn target(&self, now: f64) -> Option<f64> {
        let t = self.play.target(self.clock.server(now)?);
        let dur = self.current()?.song.dur;
        Some(if dur > 0.0 { t.min(dur) } else { t })
    }
    /// This PC has no safe match for the song playing: it waits for the next one.
    pub fn waiting(&self) -> bool {
        self.play.cur.as_ref().is_some_and(|c| self.failed.contains(c) && !self.ready)
    }
    pub fn cmd(&mut self, c: Cmd) {
        let of = format!("{c:?}").split(['(', ' ']).next().unwrap_or("").to_lowercase();
        if self.over.is_some() || !self.linked || !self.joined {
            self.events.push_back(Event::Refused("offline".into(), of));
            return;
        }
        if let Cmd::Name(n) = &c {
            self.name = clean(n, super::proto::MAX_NAME);
        }
        for m in c.messages(self.play.cur.as_deref()) {
            self.out.push_back(Out::Text(m));
        }
    }
    /// Says goodbye (the next person leads at once); the link can be closed after it is sent.
    pub fn leave(&mut self) {
        if self.linked {
            self.send(json!({ "t": "bye" }));
        }
        self.finish(Why::Left);
    }

    pub fn take_out(&mut self) -> Vec<Out> {
        self.out.drain(..).collect()
    }
    pub fn take_actions(&mut self) -> Vec<Action> {
        self.actions.drain(..).collect()
    }
    pub fn take_events(&mut self) -> Vec<Event> {
        self.events.drain(..).collect()
    }

    fn send(&mut self, v: serde_json::Value) {
        self.out.push_back(Out::Text(v.to_string()));
    }

    // ───────────────────────── the link ─────────────────────────

    /// The socket is open: we say who we are (and who we were).
    pub fn on_up(&mut self, now: f64) {
        self.out.clear();
        self.clock.restart(now);
        let mut h = json!({ "t": "hello", "v": VERSION, "name": self.name, "dev": self.dev });
        if let Some(k) = &self.key {
            h["resume"] = json!({ "id": self.me, "key": k });
        }
        self.send(h);
    }

    /// The socket is gone (it opens again by itself). The music goes on: the last known state still tells where it is.
    pub fn on_down(&mut self) {
        self.out.clear();
        if self.linked {
            self.linked = false;
            self.events.push_back(Event::Link(false));
        }
    }

    /// The link gave up, or was refused.
    pub fn on_refused(&mut self, why: Why) {
        self.finish(why);
    }

    fn finish(&mut self, why: Why) {
        if self.over.is_none() {
            self.over = Some(why);
            self.linked = false;
            self.set_rate(1.0);
            self.events.push_back(Event::Over(why));
        }
    }

    /// A message. `now`: the moment it came in.
    pub fn on_text(&mut self, text: &str, now: f64) {
        if self.over.is_some() {
            return;
        }
        match parse(text) {
            None => {}
            Some(Server::Welcome(code, me, key, w)) => {
                let back = self.joined;
                if self.code.is_none() {
                    self.code = code;
                }
                self.me = me;
                self.key = Some(key);
                self.joined = true;
                self.linked = true;
                self.whole(w);
                self.events.push_back(Event::Link(true));
                self.events.push_back(Event::Joined(back));
                // what the server forgot of us
                let mut known: Vec<String> = self.queue.iter().map(|i| i.id.clone()).filter(|i| self.fetched.contains(i)).collect();
                if self.ready
                    && let Some(l) = self.loaded.clone()
                    && !known.contains(&l)
                {
                    known.push(l);
                }
                let at = self.play.cur.as_deref().and_then(|c| self.index(c)).unwrap_or(0);
                known.retain(|id| self.index(id).is_some_and(|i| i == at || i == at + 1));
                let lost = self.queue.iter().skip(at).take(2).map(|i| i.id.clone()).filter(|i| self.failed.contains(i));
                let lost: Vec<String> = lost.collect();
                for id in known {
                    self.send(json!({ "t": "ready", "id": id }));
                }
                for id in lost {
                    self.send(json!({ "t": "cannot", "id": id }));
                }
            }
            Some(Server::Sync(w)) => self.whole(w),
            Some(Server::Pong(c, s)) => self.clock.trip(c, now, s),
            Some(Server::People(host, list)) => {
                self.host = host;
                self.people = list;
                self.events.push_back(Event::People);
            }
            Some(Server::Queue(qv, op)) => {
                if qv != self.qv + 1 {
                    // something is missing: the whole again
                    self.send(json!({ "t": "sync" }));
                    return;
                }
                self.qv = qv;
                self.on_queue(op);
                self.events.push_back(Event::Queue);
            }
            Some(Server::Play(p)) => {
                if p.rev > self.play.rev {
                    self.on_play(p);
                }
            }
            Some(Server::Rules(r)) => {
                self.rules = r;
                self.events.push_back(Event::Rules);
            }
            Some(Server::Err(why, of)) => self.events.push_back(Event::Refused(why, of)),
            Some(Server::Ended(why)) => self.finish(why),
        }
    }

    fn whole(&mut self, w: Whole) {
        self.host = w.host;
        self.rules = w.rules;
        self.people = w.people;
        self.queue = w.queue;
        self.qv = w.qv;
        self.prune();
        for e in [Event::People, Event::Queue, Event::Rules] {
            self.events.push_back(e);
        }
        if w.play != self.play || self.loaded != w.play.cur {
            self.on_play(w.play);
        }
    }

    fn on_queue(&mut self, op: QueueOp) {
        match op {
            QueueOp::Set(v) => self.queue = v,
            QueueOp::Add(at, v) => {
                let at = at.min(self.queue.len());
                self.queue.splice(at..at, v);
                self.queue.truncate(super::proto::MAX_QUEUE * 2);
            }
            QueueOp::Del(id) => self.queue.retain(|i| i.id != id),
            QueueOp::Move(id, to) => {
                if let Some(i) = self.index(&id) {
                    let it = self.queue.remove(i);
                    self.queue.insert(to.min(self.queue.len()), it);
                }
            }
        }
        self.prune();
    }

    /// Songs no longer in the queue are forgotten.
    fn prune(&mut self) {
        let keep: HashSet<&str> = self.queue.iter().map(|i| i.id.as_str()).collect();
        for set in [&mut self.fetched, &mut self.failed, &mut self.asked] {
            set.retain(|i| keep.contains(i.as_str()));
        }
    }

    // ───────────────────────── the player's side ─────────────────────────

    /// The sound of a song asked by `Preload` is here.
    pub fn fetched(&mut self, id: &str) {
        self.failed.remove(id);
        if self.item(id).is_some() && self.fetched.insert(id.into()) {
            self.send(json!({ "t": "ready", "id": id }));
        }
    }

    /// The song asked by `Load` can start at once.
    pub fn ready(&mut self, id: &str) {
        if self.loaded.as_deref() == Some(id) {
            self.ready = true;
        }
        self.fetched.remove(id); // said again: the server may have been told "cannot" meanwhile
        self.fetched(id);
    }

    /// No safe match on this PC, or its sound cannot be had: we wait for the next song, never a wrong one.
    pub fn cannot(&mut self, id: &str) {
        if self.loaded.as_deref() == Some(id) {
            self.ready = false;
        }
        self.fetched.remove(id);
        if self.item(id).is_some() {
            self.send(json!({ "t": "cannot", "id": id }));
            if self.failed.insert(id.into()) {
                self.events.push_back(Event::Now);
            }
        }
    }

    /// The song was heard to its end.
    pub fn ended(&mut self, id: &str) {
        if self.play.cur.as_deref() == Some(id) && self.play.phase == Phase::Playing && self.ended.as_deref() != Some(id) {
            self.ended = Some(id.into());
            if self.linked {
                self.send(json!({ "t": "ended", "id": id }));
            }
        }
    }

    fn on_play(&mut self, p: Play) {
        let same = self.loaded == p.cur;
        self.play = p;
        self.applied = None;
        self.ended = None;
        self.set_rate(1.0);
        self.drifts.clear();
        self.judged = Judge::None;
        match self.play.cur.clone() {
            None => {
                if self.loaded.take().is_some() {
                    self.actions.push_back(Action::Stop);
                }
                self.ready = false;
            }
            Some(id) if !same => {
                self.ready = false;
                self.loaded = None;
                if let Some(item) = self.item(&id).cloned() {
                    self.loaded = Some(id);
                    self.actions.push_back(Action::Load { item, pos: self.play.pos });
                } else {
                    // a song this version cannot read: it waits
                    self.actions.push_back(Action::Stop);
                    self.send(json!({ "t": "cannot", "id": id }));
                }
            }
            Some(_) => {
                if matches!(self.play.phase, Phase::Paused | Phase::Loading) {
                    self.actions.push_back(Action::Pause { pos: self.play.pos });
                }
            }
        }
        self.events.push_back(Event::Now);
    }

    fn set_rate(&mut self, r: f64) {
        if (r - self.rate).abs() > 1e-9 {
            self.rate = r;
            self.actions.push_back(Action::Rate(r));
        }
    }

    /// Called often (every 20 to 100 ms): the pings, the start of the song, the corrections.
    pub fn tick(&mut self, now: f64, report: &Report) {
        if self.over.is_some() {
            return;
        }
        let busy = matches!(self.play.phase, Phase::Playing | Phase::Loading);
        if self.joined && self.linked && self.clock.due(now, busy || !self.clock.known()) {
            self.out.push_back(Out::Ping);
        }
        self.preload();
        if self.play.phase != Phase::Playing || !self.ready {
            return;
        }
        let Some(server) = self.clock.server(now) else { return };
        let Some(item) = self.loaded.clone() else { return };
        let dur = self.item(&item).map(|i| i.song.dur).unwrap_or(0.0);
        let target = self.play.target(server);
        if dur > 0.0 && target >= dur - 0.3 {
            return; // about to end, or over: the next song comes
        }
        if self.applied != Some(self.play.rev) {
            // the moment is still ahead: everybody starts together; or it is past (a slow PC, a late joiner): we get there
            let start = self.clock.local(self.play.at).unwrap_or(now);
            let at = if start - now >= 60.0 { start } else { now + CATCH_UP };
            let pos = self.play.target(self.clock.server(at).unwrap_or(server));
            self.actions.push_back(Action::Play { item, pos, at: at - self.start_lag * 1000.0 });
            self.applied = Some(self.play.rev);
            self.settle(at, Judge::Start);
            return;
        }
        if now < self.settled || report.item.as_deref() != Some(item.as_str()) || report.buffering || self.ended.is_some() {
            return;
        }
        if !report.playing {
            // it stopped by itself (the sound card went away, an error): started again
            if now - self.settled > 2000.0 {
                self.applied = None;
            }
            return;
        }
        if report.at <= self.last_report {
            return; // nothing new
        }
        self.last_report = report.at;
        let Some(then) = self.clock.server(report.at) else { return };
        self.drifts.push(report.pos - self.play.target(then));
        if self.drifts.len() >= SAMPLES {
            let mut v = std::mem::take(&mut self.drifts);
            v.sort_by(f64::total_cmp);
            self.correct(now, v[v.len() / 2]);
        }
    }

    fn settle(&mut self, at: f64, j: Judge) {
        self.settled = at + SETTLE;
        self.judged = j;
        self.drifts.clear();
        self.next_seek = self.next_seek.max(at + SETTLE);
    }

    /// `d`: seconds ahead of the others (below 0: behind).
    fn correct(&mut self, now: f64, d: f64) {
        // what this start or seek teaches for the next ones
        match std::mem::replace(&mut self.judged, Judge::None) {
            Judge::Start if d.abs() < 1.0 => self.start_lag = (self.start_lag - d * 0.7).clamp(-0.1, 0.5),
            Judge::Seek if d.abs() < 1.0 => self.seek_lag = (self.seek_lag - d * 0.7).clamp(-0.1, 0.8),
            _ => {}
        }
        let limit = if self.caps.rate { JUMP } else { LEAVE };
        if d.abs() > limit {
            self.set_rate(1.0);
            if now < self.next_seek {
                return;
            }
            // what is heard once the seek is done
            let heard = now + self.seek_lag * 1000.0;
            if let Some(s) = self.clock.server(heard) {
                self.actions.push_back(Action::Seek { pos: self.play.target(s), at: now });
                // a PC that cannot follow is not made to jump all the time
                let again = now - self.next_seek < 20_000.0;
                self.seek_gap = if again { (self.seek_gap * 2.0).min(60_000.0) } else { 3000.0 };
                self.next_seek = now + self.seek_gap;
                self.settle(now, Judge::Seek);
            }
            return;
        }
        if !self.caps.rate {
            return;
        }
        if d.abs() < if self.rate == 1.0 { GOOD } else { GOOD / 3.0 } {
            self.set_rate(1.0);
        } else {
            // closes the gap in about 5 seconds
            let r = 1.0 - (d / 5.0).clamp(-MAX_RATE, MAX_RATE);
            self.set_rate((r * 2000.0).round() / 2000.0);
        }
    }

    /// The next song, once this one is ready: fetched ahead, so that it starts at once for everybody.
    fn preload(&mut self) {
        let Some(cur) = self.play.cur.as_deref() else { return };
        if !self.ready && !self.failed.contains(cur) {
            return;
        }
        let Some(next) = self.index(cur).and_then(|i| self.queue.get(i + 1)) else { return };
        if self.fetched.contains(&next.id) || self.failed.contains(&next.id) || self.asked.contains(&next.id) {
            return;
        }
        let item = next.clone();
        self.asked.insert(item.id.clone());
        self.actions.push_back(Action::Preload { item });
    }

    /// (How late this player starts, and seeks, in seconds; for the test socket.)
    #[allow(dead_code)]
    pub fn lags(&self) -> (f64, f64) {
        (self.start_lag, self.seek_lag)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The server's clock is this far from ours.
    const OFF: f64 = 1_000_000.0;

    fn item(n: u32) -> serde_json::Value {
        json!({ "id": format!("s{n}"), "by": "p1", "title": format!("T{n}"), "artist": "A", "album": "", "dur": 200.0, "yt": format!("abcdefg{n:04}") })
    }

    fn play(cur: &str, phase: &str, pos: f64, at: f64, rev: u64) -> String {
        json!({ "t": "play", "now": 0, "cur": cur, "phase": phase, "pos": pos, "at": at, "rev": rev }).to_string()
    }

    fn welcome(me: &str, play: serde_json::Value) -> String {
        json!({ "t": "welcome", "v": 1, "you": me, "key": "00ff", "now": 0, "end": 1, "host": "p1", "rules": { "control": "all" },
            "people": [{ "id": "p1", "name": "Ana", "st": "ok" }, { "id": "p2", "name": "Ben", "st": "ok" }],
            "queue": [item(1), item(2), item(3)], "qv": 5, "play": play })
        .to_string()
    }

    fn stopped() -> serde_json::Value {
        json!({ "cur": null, "phase": "stopped", "pos": 0, "at": 0, "rev": 0 })
    }

    /// Joined, with a known clock.
    fn joined(caps: Caps, p: serde_json::Value) -> Sync {
        let mut s = Sync::new(Code::new("abcdefgh2345"), "Ben", &"0".repeat(32), caps);
        s.on_up(0.0);
        assert!(matches!(&s.take_out()[..], [Out::Text(h)] if h.contains("\"hello\"") && h.contains("Ben") && !h.contains("abcdefgh2345")));
        s.on_text(&welcome("p2", p), 1.0);
        for t in [0.0, 10.0, 20.0, 30.0] {
            s.on_text(&json!({ "t": "pong", "c": t, "s": t + 20.0 + OFF }).to_string(), t + 40.0);
        }
        s.take_out();
        s.take_events();
        s
    }

    fn texts(s: &mut Sync) -> Vec<String> {
        s.take_out().into_iter().filter_map(|o| if let Out::Text(t) = o { Some(t) } else { None }).collect()
    }

    /// A player `drift` seconds ahead of what the state asks, told every 100 ms.
    fn run(s: &mut Sync, from: f64, ticks: u32, drift: f64) -> Vec<Action> {
        let mut out = Vec::new();
        for i in 0..ticks {
            let now = from + i as f64 * 100.0;
            let pos = s.target(now).unwrap() + drift;
            let r = Report { item: s.loaded.clone(), pos, at: now, playing: true, buffering: false };
            s.tick(now, &r);
            out.extend(s.take_actions());
        }
        out
    }

    #[test]
    fn a_song_from_loading_to_playing_together() {
        let mut s = joined(Caps::default(), stopped());
        s.on_text(&play("s1", "loading", 0.0, OFF, 1), 100.0);
        let a = s.take_actions();
        assert!(matches!(&a[..], [Action::Load { item, pos }] if item.id == "s1" && *pos == 0.0 && item.song.yt.is_some()), "{a:?}");
        s.tick(200.0, &Report::default());
        assert!(s.take_actions().is_empty()); // nothing until it is ready
        s.ready("s1");
        assert_eq!(texts(&mut s), vec![json!({ "t": "ready", "id": "s1" }).to_string()]);
        s.on_text(&play("s1", "playing", 0.0, OFF + 1500.0, 2), 800.0);
        s.tick(810.0, &Report::default());
        let a = s.take_actions();
        assert!(matches!(&a[0], Action::Preload { item } if item.id == "s2"));
        // the start at the same moment as the others, less what this player needs to start
        assert!(matches!(&a[1], Action::Play { item, pos, at } if item == "s1" && *pos == 0.0 && (*at - (1500.0 - 30.0)).abs() < 1.0), "{a:?}");
        assert!(run(&mut s, 900.0, 5, 0.0).is_empty());
        s.fetched("s2");
        assert!(texts(&mut s)[0].contains("s2"));
    }

    #[test]
    fn a_late_joiner_lands_in_the_right_place() {
        // started 60 s ago at 5 s: 65 s now
        let mut s = joined(Caps::default(), json!({ "cur": "s1", "phase": "playing", "pos": 5.0, "at": OFF - 60_000.0, "rev": 9 }));
        assert!(matches!(&s.take_actions()[..], [Action::Load { pos, .. }] if *pos == 5.0));
        s.ready("s1");
        s.tick(1000.0, &Report::default());
        let a = s.take_actions();
        let Some(Action::Play { pos, at, .. }) = a.iter().find(|a| matches!(a, Action::Play { .. })) else { panic!("{a:?}") };
        assert!((pos - 66.25).abs() < 0.001 && (*at - 1220.0).abs() < 0.001, "{pos} {at}");
        assert!((s.target(1250.0).unwrap() - 66.25).abs() < 0.001);
    }

    #[test]
    fn small_gaps_are_left_alone_and_large_ones_jumped() {
        let mut s = joined(Caps::default(), json!({ "cur": "s1", "phase": "playing", "pos": 0.0, "at": OFF - 10_000.0, "rev": 1 }));
        s.ready("s1");
        s.tick(100.0, &Report::default());
        s.take_actions();
        assert!(run(&mut s, 2000.0, 40, 0.06).is_empty(), "60 ms: nothing");
        let a = run(&mut s, 6000.0, 12, -0.2);
        assert!(matches!(&a[..], [Action::Seek { pos, at }] if *at > 6000.0 && *pos > 16.0), "{a:?}");
        // it is learned that a seek lands late
        let before = s.lags().1;
        let _ = run(&mut s, 8000.0, 9, -0.05);
        assert!(s.lags().1 > before + 0.03);
        // a PC that cannot follow: fewer and fewer jumps
        let n = run(&mut s, 9000.0, 600, -0.5).iter().filter(|a| matches!(a, Action::Seek { .. })).count();
        assert!((2..=6).contains(&n), "{n} seeks in a minute");
        // one measure out of line does not count
        let mut s = joined(Caps::default(), json!({ "cur": "s1", "phase": "playing", "pos": 0.0, "at": OFF - 10_000.0, "rev": 1 }));
        s.ready("s1");
        s.tick(100.0, &Report::default());
        s.take_actions();
        for i in 0..90 {
            assert!(run(&mut s, 2000.0 + i as f64 * 100.0, 1, if i % 5 == 0 { 2.0 } else { 0.0 }).is_empty());
        }
    }

    #[test]
    fn a_player_with_a_rate_closes_gaps_gently() {
        let mut s = joined(Caps { rate: true }, json!({ "cur": "s1", "phase": "playing", "pos": 0.0, "at": OFF - 10_000.0, "rev": 1 }));
        s.ready("s1");
        s.tick(100.0, &Report::default());
        s.take_actions();
        assert!(run(&mut s, 2000.0, 20, 0.008).is_empty(), "8 ms: good");
        let a = run(&mut s, 4000.0, 18, 0.03);
        assert!(matches!(&a[..], [Action::Rate(r)] if (*r - 0.994).abs() < 1e-9), "{a:?}");
        assert!(run(&mut s, 6000.0, 18, 0.006).iter().any(|a| matches!(a, Action::Rate(r) if *r < 1.0)));
        assert!(matches!(run(&mut s, 8000.0, 18, 0.0)[..], [Action::Rate(r)] if r == 1.0));
        let a = run(&mut s, 10_000.0, 18, -0.2);
        assert!(matches!(&a[..], [Action::Rate(r)] if (*r - 1.008).abs() < 1e-9), "never more than 0.8 %: {a:?}");
        let a = run(&mut s, 12_000.0, 18, -2.0);
        assert!(matches!(a[..], [Action::Rate(r), Action::Seek { .. }] if r == 1.0), "{a:?}");
        // another song: as it is
        run(&mut s, 14_000.0, 18, 0.1);
        s.on_text(&play("s2", "loading", 0.0, OFF, 2), 16_000.0);
        assert!(s.take_actions().contains(&Action::Rate(1.0)));
    }

    #[test]
    fn pause_seek_and_stop() {
        let mut s = joined(Caps::default(), json!({ "cur": "s1", "phase": "playing", "pos": 0.0, "at": OFF - 10_000.0, "rev": 1 }));
        s.ready("s1");
        s.tick(100.0, &Report::default());
        s.take_actions();
        s.on_text(&play("s1", "paused", 12.5, OFF, 2), 3000.0);
        assert_eq!(s.take_actions(), vec![Action::Pause { pos: 12.5 }]);
        assert!(run(&mut s, 3100.0, 30, 3.0).is_empty(), "no correction while paused");
        s.on_text(&play("s1", "paused", 99.0, OFF, 2), 3000.0); // an old state, again
        assert!(s.take_actions().is_empty());
        s.on_text(&play("s1", "paused", 100.0, OFF, 3), 6000.0);
        assert_eq!(s.take_actions(), vec![Action::Pause { pos: 100.0 }]);
        s.on_text(&play("s1", "loading", 100.0, OFF, 4), 7000.0);
        s.on_text(&play("s1", "playing", 100.0, OFF + 7700.0, 5), 7010.0);
        s.tick(7020.0, &Report::default());
        let a = s.take_actions();
        assert!(a.iter().any(|a| matches!(a, Action::Play { pos, at, .. } if *pos == 100.0 && *at > 7600.0)), "{a:?}");
        s.on_text(&json!({ "t": "play", "now": 0, "cur": null, "phase": "stopped", "pos": 0, "at": 0, "rev": 6 }).to_string(), 8000.0);
        assert_eq!(s.take_actions(), vec![Action::Stop]);
        assert!(s.current().is_none() && s.target(9000.0).is_none());
    }

    #[test]
    fn no_safe_match_waits_for_the_next_song() {
        let mut s = joined(Caps::default(), stopped());
        s.on_text(&play("s1", "loading", 0.0, OFF, 1), 100.0);
        s.take_actions();
        s.cannot("s1");
        assert_eq!(texts(&mut s), vec![json!({ "t": "cannot", "id": "s1" }).to_string()]);
        assert!(s.waiting());
        s.on_text(&play("s1", "playing", 0.0, OFF + 900.0, 2), 200.0);
        for t in 0..50 {
            s.tick(300.0 + t as f64 * 100.0, &Report::default());
        }
        let a = s.take_actions();
        assert!(a.iter().all(|a| matches!(a, Action::Preload { item } if item.id == "s2")), "never plays it: {a:?}");
        s.on_text(&play("s2", "loading", 0.0, OFF, 3), 9000.0);
        assert!(!s.waiting() && matches!(&s.take_actions()[..], [Action::Load { item, .. }] if item.id == "s2"));
        // an unknown item (a song we refuse to read)
        s.on_text(&play("s99", "loading", 0.0, OFF, 4), 9000.0);
        assert_eq!(s.take_actions(), vec![Action::Stop]);
        assert!(texts(&mut s).last().unwrap().contains("cannot"));
    }

    #[test]
    fn back_after_a_cut() {
        let mut s = joined(Caps::default(), json!({ "cur": "s1", "phase": "playing", "pos": 0.0, "at": OFF - 10_000.0, "rev": 4 }));
        s.ready("s1");
        s.tick(100.0, &Report::default());
        s.take_actions();
        s.take_out();
        s.on_down();
        assert_eq!(s.take_events().last(), Some(&Event::Link(false)));
        s.cmd(Cmd::Pause);
        assert_eq!(s.take_events(), vec![Event::Refused("offline".into(), "pause".into())]);
        assert!(run(&mut s, 2000.0, 20, 0.0).is_empty() && s.take_out().is_empty(), "the music goes on");
        s.on_up(30_000.0);
        let hello = texts(&mut s);
        assert!(hello[0].contains("\"resume\"") && hello[0].contains("\"p2\"") && hello[0].contains("00ff"));
        s.on_text(&welcome("p2", json!({ "cur": "s1", "phase": "playing", "pos": 0.0, "at": OFF - 10_000.0, "rev": 4 })), 30_050.0);
        assert!(s.take_actions().is_empty(), "the same song, the same state: nothing restarts");
        assert!(texts(&mut s).iter().any(|t| t.contains("\"ready\"") && t.contains("s1")), "ready is said again");
        assert!(s.take_events().contains(&Event::Joined(true)));
        s.cannot("s2");
        s.on_down();
        s.on_up(35_000.0);
        s.on_text(&welcome("p2", json!({ "cur": "s1", "phase": "playing", "pos": 0.0, "at": OFF - 10_000.0, "rev": 4 })), 35_050.0);
        assert!(texts(&mut s).iter().any(|t| t.contains("\"cannot\"") && t.contains("s2")), "and cannot too");
        // the song changed meanwhile
        s.on_down();
        s.on_up(40_000.0);
        s.on_text(&welcome("p2", json!({ "cur": "s3", "phase": "loading", "pos": 0.0, "at": OFF, "rev": 7 })), 40_050.0);
        assert!(matches!(&s.take_actions()[..], [Action::Load { item, .. }] if item.id == "s3"));
    }

    #[test]
    fn queue_changes_and_a_missing_one() {
        let mut s = joined(Caps::default(), stopped());
        let ids = |s: &Sync| s.queue.iter().map(|i| i.id.clone()).collect::<Vec<_>>().join(",");
        s.on_text(&json!({ "t": "queue", "qv": 6, "op": "add", "at": 1, "items": [item(8), { "id": "s9", "title": "" }] }).to_string(), 0.0);
        assert_eq!(ids(&s), "s1,s8,s2,s3");
        s.on_text(&json!({ "t": "queue", "qv": 7, "op": "move", "id": "s8", "to": 3 }).to_string(), 0.0);
        s.on_text(&json!({ "t": "queue", "qv": 8, "op": "del", "id": "s2" }).to_string(), 0.0);
        assert_eq!(ids(&s), "s1,s3,s8");
        s.on_text(&json!({ "t": "queue", "qv": 10, "op": "set", "items": [] }).to_string(), 0.0);
        assert_eq!((ids(&s).as_str(), texts(&mut s)), ("s1,s3,s8", vec![json!({ "t": "sync" }).to_string()]));
        s.on_text(&json!({ "t": "queue", "qv": 9, "op": "add", "at": 9999, "items": [] }).to_string(), 0.0);
        s.on_text("garbage", 0.0);
        s.on_text(&json!({ "t": "new-thing" }).to_string(), 0.0);
        assert!(s.over.is_none());
    }

    #[test]
    fn who_controls_and_the_end() {
        let mut s = joined(Caps::default(), stopped());
        assert!(s.can_control() && !s.is_host());
        s.on_text(&json!({ "t": "rules", "rules": { "control": "host" } }).to_string(), 0.0);
        assert!(!s.can_control());
        s.on_text(&json!({ "t": "people", "host": "p2", "list": [{ "id": "p2", "name": "Ben", "st": "ok" }] }).to_string(), 0.0);
        assert!(s.is_host() && s.can_control() && s.people.len() == 1);
        s.cmd(Cmd::Next);
        assert_eq!(texts(&mut s), vec![json!({ "t": "next", "cur": null }).to_string()]);
        s.on_text(&json!({ "t": "err", "why": "full", "of": "add" }).to_string(), 0.0);
        assert!(s.take_events().contains(&Event::Refused("full".into(), "add".into())));
        s.leave();
        assert_eq!(texts(&mut s), vec![json!({ "t": "bye" }).to_string()]);
        assert_eq!((s.over, s.take_events().last().cloned()), (Some(Why::Left), Some(Event::Over(Why::Left))));
        s.on_text(&play("s1", "loading", 0.0, OFF, 1), 0.0);
        s.tick(0.0, &Report::default());
        assert!(s.take_actions().is_empty(), "nothing after the end");
    }

    #[test]
    fn a_player_that_stopped_is_started_again_but_not_at_the_end() {
        let mut s = joined(Caps::default(), json!({ "cur": "s1", "phase": "playing", "pos": 0.0, "at": OFF - 10_000.0, "rev": 1 }));
        s.ready("s1");
        s.tick(100.0, &Report::default());
        s.take_actions();
        let quiet = |t: f64| Report { item: Some("s1".into()), pos: 20.0, at: t, playing: false, buffering: false };
        for i in 0..30 {
            s.tick(1000.0 + i as f64 * 100.0, &quiet(1000.0 + i as f64 * 100.0));
        }
        assert_eq!(s.take_actions().iter().filter(|a| matches!(a, Action::Play { .. })).count(), 1);
        s.ended("s1");
        s.ended("s1");
        assert_eq!(texts(&mut s).iter().filter(|t| t.contains("ended")).count(), 1);
        for i in 0..100 {
            s.tick(10_000.0 + i as f64 * 100.0, &quiet(10_000.0 + i as f64 * 100.0));
        }
        assert!(!s.take_actions().iter().any(|a| matches!(a, Action::Play { .. })));
        // buffering: left alone (a seek would only make it longer)
        let mut s = joined(Caps::default(), json!({ "cur": "s1", "phase": "playing", "pos": 0.0, "at": OFF - 10_000.0, "rev": 1 }));
        s.ready("s1");
        s.tick(100.0, &Report::default());
        s.take_actions();
        for i in 0..100 {
            let t = 2000.0 + i as f64 * 100.0;
            s.tick(t, &Report { item: Some("s1".into()), pos: 12.0, at: t, playing: true, buffering: true });
        }
        assert!(s.take_actions().is_empty());
    }
}
