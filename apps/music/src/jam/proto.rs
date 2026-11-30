//! The messages of a Jam (protocol 1, apps/music/jam-server/README.md). The server checks everything, and this side
//! checks it again: a title or a link here was written by someone else.

use serde_json::{Map, Value, json};

pub const VERSION: u64 = 1;
pub const MAX_QUEUE: usize = 200;
pub const MAX_NAME: usize = 24;
/// Songs per message, and its size: the server refuses 64 KB.
const PER_MESSAGE: usize = 100;
const MESSAGE: usize = 48 * 1024;
const MAX_DUR: f64 = 12.0 * 3600.0;

/// Plain text on one line, at most `max` characters: no control or invisible direction characters, no pile of accents.
pub fn clean(s: &str, max: usize) -> String {
    let mut out = String::new();
    let (mut n, mut marks, mut space) = (0, 0, false);
    for c in s.chars() {
        let u = c as u32;
        if c.is_control() || c.is_whitespace() || matches!(u, 0xE000..=0xF8FF | 0xFFFD | 0xF0000..) {
            space = n > 0;
            continue;
        }
        // invisible, or changing the direction of the text (the joiner of compound emoji stays)
        if matches!(u, 0xAD | 0x61C | 0x180E | 0x200B | 0x200C | 0x200E | 0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB | 0xE0000..=0xE0FFF)
        {
            continue;
        }
        if matches!(u, 0x300..=0x36F | 0x483..=0x489 | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F) {
            marks += 1;
            if marks > 2 || n == 0 {
                continue;
            }
        } else {
            marks = 0;
        }
        if space {
            if n + 1 >= max {
                break;
            }
            out.push(' ');
            n += 1;
            space = false;
        }
        if n >= max {
            break;
        }
        out.push(c);
        n += 1;
    }
    out
}

/// What lets every PC find the song again. Without `yt` nor `sc`, it is a file of one PC: the others look for it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Seconds (0: unknown).
    pub dur: f64,
    /// A YouTube Music video id.
    pub yt: Option<String>,
    /// A SoundCloud song page.
    pub sc: Option<String>,
}

pub fn good_yt(s: &str) -> bool {
    s.len() == 11 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// `https://soundcloud.com/<someone>/<song>` (and a private song's secret), nothing else: this goes to yt-dlp.
pub fn good_sc(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("https://soundcloud.com/") else { return false };
    let slug =
        |p: &str, max: usize| !p.is_empty() && p.len() <= max && p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    let parts: Vec<&str> = rest.split('/').collect();
    match parts.as_slice() {
        [who, song] => slug(who, 64) && slug(song, 128) && *song != "sets",
        [who, song, secret] => {
            let secret = secret.strip_prefix("s-").unwrap_or("");
            slug(who, 64) && slug(song, 128) && *song != "sets" && (1..=32).contains(&secret.len()) && secret.bytes().all(|b| b.is_ascii_alphanumeric())
        }
        _ => false,
    }
}

impl Song {
    pub fn from_json(v: &Value) -> Option<Song> {
        let o = v.as_object()?;
        let text = |k: &str, max| clean(o.get(k).and_then(Value::as_str).unwrap_or(""), max);
        let mut s = Song { title: text("title", 150), artist: text("artist", 150), album: text("album", 120), ..Default::default() };
        s.dur = o.get("dur").and_then(Value::as_f64).unwrap_or(0.0);
        if s.title.is_empty() || !(0.0..=MAX_DUR).contains(&s.dur) {
            return None;
        }
        if let Some(y) = o.get("yt") {
            s.yt = Some(y.as_str().filter(|y| good_yt(y))?.to_string());
        }
        if let Some(u) = o.get("sc") {
            s.sc = Some(u.as_str().filter(|u| good_sc(u))?.to_string());
        }
        if s.yt.is_none() && s.sc.is_none() && s.artist.is_empty() {
            return None;
        }
        Some(s)
    }

    /// None: not a song others can find (no title, or a file that does not say who plays it).
    pub fn to_json(&self) -> Option<Value> {
        let mut o = Map::new();
        o.insert("title".into(), clean(&self.title, 150).into());
        o.insert("artist".into(), clean(&self.artist, 150).into());
        o.insert("album".into(), clean(&self.album, 120).into());
        let dur = if self.dur.is_finite() && (0.0..=MAX_DUR).contains(&self.dur) { (self.dur * 1000.0).round() / 1000.0 } else { 0.0 };
        o.insert("dur".into(), dur.into());
        if let Some(y) = self.yt.as_deref().filter(|y| good_yt(y)) {
            o.insert("yt".into(), y.into());
        }
        if let Some(u) = self.sc.as_deref().filter(|u| good_sc(u)) {
            o.insert("sc".into(), u.into());
        }
        let v = Value::Object(o);
        Song::from_json(&v).map(|_| v)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    /// Who added it (a person's id).
    pub by: String,
    pub song: Song,
}

/// "s1f", "p3": short and plain.
fn id(v: &Value) -> Option<String> {
    let s = v.as_str()?;
    (!s.is_empty() && s.len() <= 12 && s.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| s.to_string())
}

impl Item {
    fn from_json(v: &Value) -> Option<Item> {
        Some(Item { id: id(&v["id"])?, by: id(&v["by"])?, song: Song::from_json(v)? })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Stopped,
    /// Everybody gets the song; it starts when most are ready.
    Loading,
    Playing,
    Paused,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Play {
    pub cur: Option<String>,
    pub phase: Phase,
    /// Seconds into the song at `at` (the server's clock, ms). While playing and before `at`: not started yet.
    pub pos: f64,
    pub at: f64,
    pub rev: u64,
}

impl Play {
    fn from_json(v: &Value) -> Option<Play> {
        let cur = if v["cur"].is_null() { None } else { Some(id(&v["cur"])?) };
        let phase = match v["phase"].as_str()? {
            "loading" => Phase::Loading,
            "playing" => Phase::Playing,
            "paused" => Phase::Paused,
            _ => Phase::Stopped,
        };
        let pos = v["pos"].as_f64().filter(|p| (0.0..=MAX_DUR).contains(p))?;
        Some(Play { phase: if cur.is_some() { phase } else { Phase::Stopped }, cur, pos, at: v["at"].as_f64()?, rev: v["rev"].as_u64()? })
    }

    /// Where the song must be at `server` (ms), in seconds.
    pub fn target(&self, server: f64) -> f64 {
        if self.phase == Phase::Playing { self.pos + (server - self.at).max(0.0) / 1000.0 } else { self.pos }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Ready,
    Loading,
    /// No safe match on that PC (or the song failed): it waits for the next one.
    Cannot,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub state: State,
}

fn people(v: &Value) -> Vec<Person> {
    let one = |p: &Value| {
        let state = match p["st"].as_str() {
            Some("ok") => State::Ready,
            Some("no") => State::Cannot,
            _ => State::Loading,
        };
        let name = clean(p["name"].as_str().unwrap_or(""), MAX_NAME);
        Some(Person { id: id(&p["id"])?, name: if name.is_empty() { "Guest".into() } else { name }, state })
    };
    v.as_array().map(|a| a.iter().take(40).filter_map(one).collect()).unwrap_or_default()
}

fn items(v: &Value) -> Vec<Item> {
    v.as_array().map(|a| a.iter().take(MAX_QUEUE).filter_map(Item::from_json).collect()).unwrap_or_default()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rules {
    /// Only the host controls what plays (otherwise everyone).
    pub host_only: bool,
    /// The song playing is shown on the link's preview.
    pub preview: bool,
    /// Nobody new comes in.
    pub locked: bool,
}

impl Rules {
    fn from_json(v: &Value) -> Rules {
        Rules { host_only: v["control"] == "host", preview: v["preview"] == true, locked: v["locked"] == true }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Whole {
    pub host: String,
    pub rules: Rules,
    pub people: Vec<Person>,
    pub queue: Vec<Item>,
    pub qv: u64,
    pub play: Play,
}

impl Whole {
    fn from_json(v: &Value) -> Option<Whole> {
        Some(Whole {
            host: id(&v["host"])?,
            rules: Rules::from_json(&v["rules"]),
            people: people(&v["people"]),
            queue: items(&v["queue"]),
            qv: v["qv"].as_u64()?,
            play: Play::from_json(&v["play"])?,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum QueueOp {
    Set(Vec<Item>),
    Add(usize, Vec<Item>),
    Del(String),
    Move(String, usize),
}

/// Why it is over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// The host ended it.
    Host,
    /// 12 hours.
    Time,
    Empty,
    Removed,
    Full,
    Locked,
    /// This Plume Music is too old (or too new) for the server.
    Version,
    /// No such Jam (any more).
    Gone,
    /// The server cannot be reached.
    Unreachable,
    Left,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Server {
    /// (code when we started it, who we are, the key to come back, everything)
    Welcome(Option<super::Code>, String, String, Whole),
    Sync(Whole),
    /// (what we sent, the server's clock)
    Pong(f64, f64),
    People(String, Vec<Person>),
    Queue(u64, QueueOp),
    Play(Play),
    Rules(Rules),
    /// (why, about which command)
    Err(String, String),
    Ended(Why),
}

/// None: not a message we know (a newer server may send more).
pub fn parse(text: &str) -> Option<Server> {
    let v: Value = serde_json::from_str(text).ok()?;
    Some(match v["t"].as_str()? {
        "welcome" => {
            let key = v["key"].as_str().filter(|k| k.len() <= 64 && k.bytes().all(|b| b.is_ascii_hexdigit()))?;
            Server::Welcome(v["code"].as_str().and_then(super::Code::new), id(&v["you"])?, key.into(), Whole::from_json(&v)?)
        }
        "sync" => Server::Sync(Whole::from_json(&v)?),
        "pong" => Server::Pong(v["c"].as_f64()?, v["s"].as_f64()?),
        "people" => Server::People(id(&v["host"])?, people(&v["list"])),
        "queue" => {
            let op = match v["op"].as_str()? {
                "set" => QueueOp::Set(items(&v["items"])),
                "add" => QueueOp::Add(v["at"].as_u64()? as usize, items(&v["items"])),
                "del" => QueueOp::Del(id(&v["id"])?),
                "move" => QueueOp::Move(id(&v["id"])?, v["to"].as_u64()? as usize),
                _ => return None,
            };
            Server::Queue(v["qv"].as_u64()?, op)
        }
        "play" => Server::Play(Play::from_json(&v)?),
        "rules" => Server::Rules(Rules::from_json(&v["rules"])),
        "err" => Server::Err(clean(v["why"].as_str().unwrap_or(""), 16), clean(v["of"].as_str().unwrap_or(""), 16)),
        "ended" => Server::Ended(match v["why"].as_str()? {
            "time" => Why::Time,
            "empty" => Why::Empty,
            "removed" => Why::Removed,
            "full" => Why::Full,
            "locked" => Why::Locked,
            "version" => Why::Version,
            _ => Why::Host,
        }),
        _ => return None,
    })
}

/// What a person asks for.
#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code)] // the window does not move songs nor empty the queue of a Jam (yet): the protocol can
pub enum Cmd {
    /// Songs at the end of the queue, or right after the one playing.
    Add(Vec<Song>, bool),
    /// A whole new queue, from this song.
    Set(Vec<Song>, usize),
    Del(String),
    Move(String, usize),
    Clear,
    Play,
    Pause,
    Seek(f64),
    Go(String),
    Next,
    Prev,
    Name(String),
    Rules(Rules),
    /// The host removes someone, or gives them the role.
    Kick(String),
    Host(String),
    End,
}

/// The songs in as many messages as needed.
fn batches(songs: &[Song]) -> Vec<Vec<Value>> {
    let mut out: Vec<Vec<Value>> = Vec::new();
    let mut size = usize::MAX;
    for v in songs.iter().filter_map(Song::to_json).take(MAX_QUEUE) {
        let n = v.to_string().len() + 1;
        if size.saturating_add(n) > MESSAGE || out.last().is_some_and(|b| b.len() >= PER_MESSAGE) {
            out.push(Vec::new());
            size = 0;
        }
        size += n;
        out.last_mut().unwrap().push(v);
    }
    out
}

impl Cmd {
    /// The messages to send. `cur`: the song this person sees (two people pressing "next" skip one song).
    pub fn messages(&self, cur: Option<&str>) -> Vec<String> {
        let on = |t: &str| vec![json!({ "t": t, "cur": cur }).to_string()];
        match self {
            Cmd::Add(songs, next) => {
                let mut b = batches(songs);
                if *next {
                    b.reverse(); // each batch goes right after the current song: the last one first
                }
                b.into_iter().map(|items| json!({ "t": "add", "items": items, "at": if *next { "next" } else { "end" } }).to_string()).collect()
            }
            Cmd::Set(songs, start) => {
                // the song to start from must be in the first message: what comes before it is left out if it is too far
                let good: Vec<Song> = songs.iter().skip(start.saturating_sub(40)).cloned().collect();
                let wanted = songs.get(*start);
                let mut b = batches(&good).into_iter();
                let Some(first) = b.next() else { return Vec::new() };
                let key = wanted.and_then(Song::to_json);
                let at = key.and_then(|k| first.iter().position(|v| *v == k)).unwrap_or(0);
                let mut out = vec![json!({ "t": "set", "items": first, "start": at }).to_string()];
                out.extend(b.map(|items| json!({ "t": "add", "items": items, "at": "end" }).to_string()));
                out
            }
            Cmd::Del(id) => vec![json!({ "t": "del", "id": id }).to_string()],
            Cmd::Move(id, to) => vec![json!({ "t": "move", "id": id, "to": to }).to_string()],
            Cmd::Clear => vec![json!({ "t": "clear" }).to_string()],
            Cmd::Play => on("play"),
            Cmd::Pause => on("pause"),
            Cmd::Seek(p) => vec![json!({ "t": "seek", "cur": cur, "pos": (p.clamp(0.0, MAX_DUR) * 1000.0).round() / 1000.0 }).to_string()],
            Cmd::Go(id) => vec![json!({ "t": "go", "id": id }).to_string()],
            Cmd::Next => on("next"),
            Cmd::Prev => on("prev"),
            Cmd::Name(n) => vec![json!({ "t": "name", "name": clean(n, MAX_NAME) }).to_string()],
            Cmd::Rules(r) => {
                vec![json!({ "t": "rules", "control": if r.host_only { "host" } else { "all" }, "preview": r.preview, "locked": r.locked }).to_string()]
            }
            Cmd::Kick(id) => vec![json!({ "t": "kick", "id": id }).to_string()],
            Cmd::Host(id) => vec![json!({ "t": "host", "id": id }).to_string()],
            Cmd::End => vec![json!({ "t": "end" }).to_string()],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(n: usize) -> Song {
        Song { title: format!("Song {n}"), artist: "Band".into(), dur: 200.0, yt: Some(format!("abcdefg{n:04}")), ..Default::default() }
    }

    #[test]
    fn text() {
        assert_eq!(clean("  a\u{0}b\n\tc  ", 24), "a b c");
        assert_eq!(clean("\u{202e}evil\u{2066}x\u{200b}", 24), "evilx");
        assert_eq!(clean(&"é".repeat(60), 24).chars().count(), 24);
        assert_eq!(clean("👨\u{200d}👩", 24), "👨\u{200d}👩");
        assert_eq!(clean("a\u{301}\u{301}\u{301}\u{301}b", 24), "a\u{301}\u{301}b");
        assert_eq!(clean("\u{301}\u{feff}", 24), "");
        assert_eq!(clean("a b c d", 4), "a b");
    }

    #[test]
    fn links_for_the_tools() {
        assert!(good_yt("abc-EF_1234") && !good_yt("-abc") && !good_yt("abcdefghij ") && !good_yt("abcdefghi\u{e9}"));
        assert!(good_sc("https://soundcloud.com/some-one/a_song") && good_sc("https://soundcloud.com/a/b/s-AbC1"));
        for bad in [
            "http://soundcloud.com/a/b",
            "https://soundcloud.com.evil.com/a/b",
            "https://soundcloud.com/a",
            "https://soundcloud.com/a/sets/b",
            "https://soundcloud.com/a/sets",
            "https://soundcloud.com/a/b?x",
            "https://soundcloud.com/a/b/c",
            "https://soundcloud.com/a/../b",
            "--exec",
            "file:///c:/x",
        ] {
            assert!(!good_sc(bad), "{bad}");
        }
    }

    #[test]
    fn songs_from_others() {
        let s = Song::from_json(&json!({ "title": "T\u{202e}", "artist": "A", "dur": 3.5, "path": "C:\\x" })).unwrap();
        assert!(s.title == "T" && s.dur == 3.5 && s.yt.is_none());
        for bad in [
            json!(null),
            json!([]),
            json!({}),
            json!({ "title": "T" }),
            json!({ "title": "T", "artist": "A", "yt": "--exec=x" }),
            json!({ "title": "T", "artist": "A", "yt": 3 }),
            json!({ "title": "T", "artist": "A", "sc": "https://evil.com" }),
            json!({ "title": "T", "artist": "A", "dur": -1 }),
            json!({ "title": "T", "artist": "A", "dur": 1e12 }),
        ] {
            assert_eq!(Song::from_json(&bad), None, "{bad}");
        }
        assert_eq!(Song { title: "T".into(), ..Default::default() }.to_json(), None);
        let odd = Song { title: "T".into(), artist: "A".into(), dur: f64::NAN, yt: Some("bad".into()), ..Default::default() };
        assert_eq!(odd.to_json().unwrap(), json!({ "title": "T", "artist": "A", "album": "", "dur": 0.0 }));
    }

    #[test]
    fn messages_of_the_server() {
        for bad in [
            "",
            "{",
            "[]",
            "3",
            r#"{"t":4}"#,
            r#"{"t":"x"}"#,
            r#"{"t":"pong"}"#,
            r#"{"t":"play"}"#,
            r#"{"t":"queue","op":"add"}"#,
            r#"{"t":"welcome","you":"../"}"#,
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        let p = parse(r#"{"t":"play","now":5,"cur":"s1","phase":"playing","pos":2.5,"at":1000,"rev":3}"#);
        let Some(Server::Play(p)) = p else { panic!() };
        assert_eq!((p.target(500.0), p.target(3000.0)), (2.5, 4.5));
        let w = parse(
            r#"{"t":"welcome","v":1,"code":"abcdefgh2345","you":"p1","key":"00ff","now":1,"end":2,"host":"p1","rules":{"control":"host"},
            "people":[{"id":"p1","name":"","st":"ok"},{"id":"<b>","name":"x"}],"queue":[{"id":"s1","by":"p1","title":"T","artist":"A"},{"id":"s2","title":""}],"qv":1,
            "play":{"cur":null,"phase":"playing","pos":0,"at":0,"rev":0}}"#,
        );
        let Some(Server::Welcome(Some(_), me, _, w)) = w else { panic!("{w:?}") };
        assert!(me == "p1" && w.rules.host_only && w.people.len() == 1 && w.people[0].name == "Guest" && w.queue.len() == 1);
        assert_eq!(w.play.phase, Phase::Stopped);
    }

    #[test]
    fn long_lists_are_split() {
        let songs: Vec<Song> = (0..150).map(song).collect();
        let m = Cmd::Set(songs.clone(), 70).messages(None);
        assert!(m.len() >= 2 && m.iter().all(|x| x.len() < 64 * 1024));
        let first: Value = serde_json::from_str(&m[0]).unwrap();
        let start = first["start"].as_u64().unwrap() as usize;
        assert_eq!(first["items"][start]["title"], "Song 70");
        let total: usize = m.iter().map(|x| serde_json::from_str::<Value>(x).unwrap()["items"].as_array().unwrap().len()).sum();
        assert_eq!(total, 120); // the 30 first ones are too far before
        // after the current song, in order: the last batch is sent first
        let n = Cmd::Add(songs, true).messages(None);
        let last: Value = serde_json::from_str(n.last().unwrap()).unwrap();
        assert!(n.len() == 2 && last["items"][0]["title"] == "Song 0" && last["at"] == "next");
        let big = Song {
            title: "\u{1F600}".repeat(150),
            artist: "\u{1F600}".repeat(150),
            album: "\u{1F600}".repeat(120),
            yt: Some("abcdefghijk".into()),
            ..Default::default()
        };
        assert!(Cmd::Add(vec![big; 200], false).messages(None).iter().all(|x| x.len() < 64 * 1024));
        assert!(Cmd::Add(vec![], false).messages(None).is_empty());
    }
}
