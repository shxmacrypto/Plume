//! Plume Music on the person's own phone, fed by this PC (PlumeSite/tools/LINK-PROTOCOL.md). The phone's web app asks,
//! this PC answers with its own songs (its library, its cache), straight between the two devices over WebRTC. A small
//! relay (the Jam server's link rooms) only passes the first messages.
//!
//! - `proof`: keys, HMACs over both DTLS fingerprints. `store`: link.json (keys protected by Windows).
//! - `gate`: the first messages (hello, offer) and the wrong-proof counts. `relay`: the WebSocket to a room.
//! - `rtc`: one session with the phone (str0m). `serve`: its requests and limits, on top of the app's fetch and cache.
//!
//! It runs while Plume Music is open and Settings > Phone is on (off by default). Nothing starts with Windows.

pub mod gate;
pub mod proof;
pub mod relay;
pub mod rtc;
pub mod seal;
pub mod serve;
pub mod store;

use gate::{Act, Gate, Room, Who};
use relay::{FromRelay, Relay};
use rtc::{SessionEvent, ToSession};
use serde_json::Value;
use serve::{Snapshot, Source, Why};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};
use store::Store;

/// The phone's web app: the QR code opens it with the pairing in its fragment.
pub const PHONE_APP: &str = "https://plumeweb.netlify.app/musique";

pub fn phone_app() -> String {
    #[cfg(feature = "test-hook")]
    if let Ok(s) = std::env::var("PLUME_MUSIC_PHONE_APP") {
        return s;
    }
    PHONE_APP.into()
}

/// The relay: the Jam server (a test build can use one on this PC, as the Jam does).
pub fn relay_server() -> String {
    crate::jam::server()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Starting,
    /// The relay knows this PC: the phone can come.
    Waiting,
    /// No relay (no internet, or it is down): trying again.
    Offline,
    /// The relay has no link rooms (not updated yet).
    NoRelay,
    Connected(String),
}

/// What the window shows.
#[derive(Clone, Debug)]
pub struct View {
    pub status: Status,
    /// (id, name, added)
    pub phones: Vec<(String, String, u64)>,
    /// The QR code's address, and until when it works.
    pub qr: Option<(String, Instant)>,
    /// A phone asks to be linked (its name).
    pub ask: Option<String>,
    /// How the last session ended ("nodirect": the two could not reach each other; "cap": the relay's daily limit).
    pub last_end: Option<String>,
    /// The connected phone talks through the relay (true) or directly (false).
    pub via_relay: Option<bool>,
    pub wrong: u32,
}

/// What the window is told (on the link's thread: it posts to the window).
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Changed,
    Ask(String),
    Linked(String),
    Connected(String),
}

enum Msg {
    Relay(Room, u64, FromRelay),
    Session(u64, SessionEvent),
    Pair,
    ClosePair,
    Answer(bool),
    Remove(String),
    Stop,
}

pub struct Service {
    tx: Sender<Msg>,
    pub view: Arc<Mutex<View>>,
}

impl Service {
    pub fn pair(&self) {
        let _ = self.tx.send(Msg::Pair);
    }
    pub fn close_pair(&self) {
        let _ = self.tx.send(Msg::ClosePair);
    }
    pub fn answer(&self, yes: bool) {
        let _ = self.tx.send(Msg::Answer(yes));
    }
    pub fn remove(&self, id: &str) {
        let _ = self.tx.send(Msg::Remove(id.to_string()));
    }
    pub fn view(&self) -> View {
        self.view.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Stop);
    }
}

/// The name of this PC, as the phone shows it.
pub fn pc_name() -> String {
    let n = std::env::var("COMPUTERNAME").unwrap_or_default();
    let n = serve::clean(&n, 40);
    if n.is_empty() { "PC".into() } else { n }
}

/// The app's own pipeline behind the link: the library (asked from the window), the fetch and cache of `yt`, FFmpeg
/// as the app finds it (never downloaded from here).
pub struct AppSource {
    pub snapshot: Box<dyn Fn() -> Option<Snapshot> + Send + Sync>,
}

impl Source for AppSource {
    fn snapshot(&self) -> Option<Snapshot> {
        (self.snapshot)()
    }
    fn has(&self, t: &crate::library::Track) -> bool {
        t.local() || crate::yt::cached(t).is_some()
    }
    fn fetch(&self, t: &crate::library::Track, progress: &dyn Fn(u64), stop: &AtomicBool) -> Result<PathBuf, Why> {
        if let Some(p) = crate::yt::cached(t) {
            return Ok(p);
        }
        if t.yt.is_none() && t.url.is_none() {
            return Err(Why::Unknown);
        }
        if !crate::yt::can_fetch(t) {
            return Err(Why::Tools);
        }
        // the same fetch as a song played here: same cache, same one-fetch-per-song, same trimming afterwards
        let (path, g) = crate::yt::fetch(t).map_err(|e| if e == crate::yt::NO_YTDLP { Why::Tools } else { Why::Failed })?;
        let start = Instant::now();
        loop {
            if g.done.load(Ordering::Acquire) {
                return Ok(path);
            }
            if g.failed.load(Ordering::Acquire) {
                return Err(Why::Failed);
            }
            if stop.load(Ordering::Acquire) {
                return Err(Why::Cancel);
            }
            if start.elapsed() > Duration::from_secs(600) {
                return Err(Why::Failed);
            }
            progress(std::fs::metadata(&path).map_or(0, |m| m.len()));
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    fn ffmpeg(&self) -> Option<PathBuf> {
        crate::yt::have_ffmpeg().then(crate::yt::ffmpeg)
    }
    fn work_dir(&self) -> PathBuf {
        crate::yt::cache_dir().join("phone")
    }
}

/// Turns the link on: the home room at the relay, and everything after. `notify` runs on the link's thread.
pub fn start(source: Arc<dyn Source>, notify: impl Fn(Note) + Send + Sync + 'static) -> Service {
    let store = Store::load();
    let view = Arc::new(Mutex::new(View {
        status: Status::Starting,
        phones: store.phones.iter().map(|p| (p.id.clone(), p.name.clone(), p.added)).collect(),
        qr: None,
        ask: None,
        last_end: None,
        via_relay: None,
        wrong: 0,
    }));
    let (tx, rx) = mpsc::channel();
    let s = Service { tx: tx.clone(), view: view.clone() };
    let _ = std::thread::Builder::new().name("link".into()).spawn(move || run(store, source, view, tx, rx, notify));
    s
}

/// Saves the switch (the link itself starts or stops with the window).
pub fn set_on(on: bool) {
    let mut s = Store::load();
    s.on = on;
    s.save_switches();
}

/// "Keep serving my phone when I close Plume Music".
pub fn set_keep(keep: bool) {
    let mut s = Store::load();
    s.keep = keep;
    s.save_switches();
}

pub fn keeps() -> bool {
    Store::load().keep
}

pub fn is_on() -> bool {
    Store::load_from(&Store::file()).on
}

struct Live {
    turn: u64,
    who: Who,
    tx: Sender<ToSession>,
    room: Room,
    np: String,
    src: String,
    /// Through the relay (protocol 1.1).
    relay: bool,
}

#[allow(clippy::too_many_arguments)]
fn run(mut store: Store, source: Arc<dyn Source>, view: Arc<Mutex<View>>, tx: Sender<Msg>, rx: Receiver<Msg>, notify: impl Fn(Note)) {
    let server = relay_server();
    let relay_for = |room: Room, turn: u64, id: &str, token: &str, kind: &'static str| -> Relay {
        let tx = tx.clone();
        relay::start(&server, id, token, kind, move |ev| {
            let _ = tx.send(Msg::Relay(room, turn, ev));
        })
    };
    let home = relay_for(Room::Home, 0, &store.home, &store.token, "home");
    // (the pairing room's relay, its turn, its room, when its code's time is over, and the QR code's address)
    let mut pair: Option<(Relay, u64, String, Instant, String)> = None;
    let mut src = [String::new(), String::new()];
    let mut gate = Gate::default();
    let mut live: Option<Live> = None;
    let mut turn = 0u64;
    let mut pair_name: Option<String> = None;
    let set = |f: &dyn Fn(&mut View)| {
        f(&mut view.lock().unwrap_or_else(|e| e.into_inner()));
        notify(Note::Changed);
    };
    loop {
        let m = match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(m) => m,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // the QR code's time is over, or a phone used it: no code on the screen any more. Its room stays
                // until the code's own time is over, and for as long as a phone is being linked through it: with
                // no direct path (mobile data, away from home) the whole pairing travels through that room, and
                // closing it at the first proof, or at "yes", left the phone alone with "nopc".
                if pair.is_some() && pair_name.is_none() {
                    if !gate.pair_live() && view.lock().map(|v| v.qr.is_some()).unwrap_or(false) {
                        gate.pair = None;
                        set(&|v| v.qr = None);
                    }
                    let through = live.as_ref().is_some_and(|l| l.room == Room::Pair && l.relay);
                    if !through && pair.as_ref().is_some_and(|p| Instant::now() >= p.3) {
                        pair = None;
                        gate.pair = None;
                    }
                }
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        match m {
            Msg::Stop => break,
            Msg::Pair => {
                let Some(code) = gate.new_pair() else { continue };
                let url = format!("{}#link=1.{}.{}", phone_app(), code.room, proof::b64(&code.secret));
                let (room, until) = (code.room.clone(), code.until);
                turn += 1;
                let token = proof::random(32).map(|t| proof::hex(&t)).unwrap_or_default();
                // the code goes on the screen once this PC is in its room at the relay (FromRelay::Up below): a phone
                // that scans it at once would otherwise reach an empty room and be told "nopc"
                pair = Some((relay_for(Room::Pair, turn, &room, &token, "pair"), turn, room, until, url));
            }
            Msg::ClosePair => {
                pair = None;
                gate.pair = None;
                if pair_name.take().is_some()
                    && let Some(l) = live.as_ref().filter(|l| l.who == Who::Pair)
                {
                    let _ = l.tx.send(ToSession::Declined);
                }
                set(&|v| {
                    v.qr = None;
                    v.ask = None;
                });
            }
            Msg::Answer(yes) => {
                let Some(name) = pair_name.take() else { continue };
                let Some(l) = live.as_ref().filter(|l| l.who == Who::Pair) else { continue };
                if !yes {
                    let _ = l.tx.send(ToSession::Declined);
                    set(&|v| v.ask = None);
                    continue;
                }
                match store.add(&name) {
                    Some(p) => {
                        let _ = l.tx.send(ToSession::Paired { id: p.id.clone(), key: p.key.clone(), home: store.home.clone() });
                        // (the pairing room is not closed here: through the relay, "paired" still has to travel)
                        let phones: Vec<_> = store.phones.iter().map(|p| (p.id.clone(), p.name.clone(), p.added)).collect();
                        set(&|v| {
                            v.ask = None;
                            v.qr = None;
                            v.phones = phones.clone();
                        });
                        notify(Note::Linked(name));
                    }
                    None => {
                        let _ = l.tx.send(ToSession::Declined);
                    }
                }
            }
            Msg::Remove(id) => {
                if store.remove(&id) {
                    if let Some(l) = live.as_ref().filter(|l| l.who == Who::Phone(id.clone())) {
                        let _ = l.tx.send(ToSession::Stop);
                    }
                    let phones: Vec<_> = store.phones.iter().map(|p| (p.id.clone(), p.name.clone(), p.added)).collect();
                    set(&|v| v.phones = phones.clone());
                }
            }
            Msg::Relay(room, g, ev) => {
                // (a pairing room's messages after it was closed are for nobody)
                if room == Room::Pair && pair.as_ref().is_none_or(|p| p.1 != g) {
                    continue;
                }
                let slot = if room == Room::Home { 0 } else { 1 };
                match ev {
                    FromRelay::Up if room == Room::Home => set(&|v| {
                        if !matches!(v.status, Status::Connected(_)) {
                            v.status = Status::Waiting;
                        }
                    }),
                    FromRelay::Down if room == Room::Home => set(&|v| {
                        if !matches!(v.status, Status::Connected(_)) {
                            v.status = Status::Offline;
                        }
                    }),
                    FromRelay::Refused(code) if room == Room::Home => set(&|v| v.status = if code == 404 { Status::NoRelay } else { Status::Offline }),
                    // in the pairing room: now the code can be shown (not again once a phone used it)
                    FromRelay::Up => {
                        if room == Room::Pair
                            && gate.pair_live()
                            && let Some(p) = &pair
                        {
                            let qr = Some((p.4.clone(), p.3));
                            set(&|v| v.qr = qr.clone());
                        }
                    }
                    FromRelay::Refused(_) | FromRelay::Over => {
                        if room == Room::Pair {
                            pair = None;
                            gate.pair = None;
                            set(&|v| v.qr = None);
                        }
                    }
                    FromRelay::Phone(s) => src[slot] = s,
                    FromRelay::Msg(m) => {
                        let room_id = match room {
                            Room::Home => store.home.clone(),
                            Room::Pair => pair.as_ref().map(|p| p.2.clone()).unwrap_or_default(),
                        };
                        let acts = gate.on_message(room, &room_id, &src[slot], &m, &|id| store.key_of(id));
                        let wrong = gate.wrong;
                        if view.lock().map(|v| v.wrong != wrong).unwrap_or(false) {
                            set(&|v| v.wrong = wrong);
                        }
                        for a in acts {
                            match a {
                                Act::Send(Room::Home, m) => home.send(&m),
                                Act::Send(Room::Pair, m) => {
                                    if let Some(p) = &pair {
                                        p.0.send(&m);
                                    }
                                }
                                Act::Start(proved) => {
                                    // one phone at a time: the newest proved one (often the same phone, back)
                                    if let Some(old) = live.take() {
                                        let _ = old.tx.send(ToSession::End);
                                    }
                                    pair_name = None;
                                    turn += 1;
                                    live = Some(start_session(proved, room, turn, &source, &store, &home, pair.as_ref().map(|p| &p.0), &tx));
                                }
                                Act::Tunnel(proved) => {
                                    // the session of the same hello goes on through the relay; otherwise a new one
                                    let same = live.as_ref().is_some_and(|l| l.room == room && l.who == proved.who && l.np == proved.np);
                                    if !same {
                                        if let Some(old) = live.take() {
                                            let _ = old.tx.send(ToSession::End);
                                        }
                                        pair_name = None;
                                        turn += 1;
                                        live = Some(start_session(proved, room, turn, &source, &store, &home, pair.as_ref().map(|p| &p.0), &tx));
                                    }
                                    let out = match room {
                                        Room::Home => Some(home.handle()),
                                        Room::Pair => pair.as_ref().map(|p| p.0.handle()),
                                    };
                                    if let (Some(l), Some(out)) = (live.as_mut(), out) {
                                        l.relay = true;
                                        let _ = l.tx.send(ToSession::Tunnel(Box::new(move |f| out.send_text(f))));
                                    }
                                }
                            }
                        }
                    }
                    FromRelay::Frame(f) => {
                        if let Some(l) = live.as_ref().filter(|l| l.room == room && l.relay) {
                            let _ = l.tx.send(ToSession::Frame(f));
                        }
                    }
                    FromRelay::Cap => {
                        if let Some(l) = live.as_ref().filter(|l| l.room == room && l.relay) {
                            let _ = l.tx.send(ToSession::Cap);
                        }
                    }
                    FromRelay::Gone => {
                        // through the relay, the phone's WebSocket is the session: gone, over
                        if let Some(l) = live.as_ref().filter(|l| l.room == room && l.relay) {
                            let _ = l.tx.send(ToSession::End);
                        }
                    }
                    _ => {}
                }
            }
            Msg::Session(g, e) => {
                if live.as_ref().is_none_or(|l| l.turn != g) {
                    continue;
                }
                match e {
                    SessionEvent::Open { id, relay } => {
                        store.seen(&id);
                        let name = store.phones.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_default();
                        set(&|v| {
                            v.status = Status::Connected(name.clone());
                            v.via_relay = Some(relay);
                            v.last_end = None;
                        });
                        notify(Note::Connected(name));
                    }
                    SessionEvent::Ask { name } => {
                        pair_name = Some(name.clone());
                        set(&|v| v.ask = Some(name.clone()));
                        notify(Note::Ask(name));
                    }
                    SessionEvent::Ended(why) => {
                        // a frame of the relay path that did not open counts as a wrong proof, at that address
                        if why == "seal"
                            && let Some(l) = &live
                        {
                            gate.strike(&l.src);
                            let wrong = gate.wrong;
                            set(&|v| v.wrong = wrong);
                        }
                        live = None;
                        pair_name = None;
                        set(&|v| {
                            v.status = Status::Waiting;
                            v.ask = None;
                            v.via_relay = None;
                            v.last_end = Some(why.clone());
                        });
                    }
                }
            }
        }
    }
    if let Some(l) = live {
        let _ = l.tx.send(ToSession::End);
    }
    drop(home);
}

/// Starts a session for a proved phone (an offer, or the relay path at once when `offer` is empty).
#[allow(clippy::too_many_arguments)]
fn start_session(
    proved: gate::Proved,
    room: Room,
    turn: u64,
    source: &Arc<dyn Source>,
    store: &Store,
    home: &Relay,
    pair: Option<&Relay>,
    tx: &Sender<Msg>,
) -> Live {
    let who = proved.who.clone();
    let (np, src) = (proved.np.clone(), proved.src.clone());
    let ctx = rtc::Ctx { source: source.clone(), salt: store.salt.clone(), pc: pc_name() };
    let out = match room {
        Room::Home => Some(home.handle()),
        Room::Pair => pair.map(|p| p.handle()),
    };
    let send = move |m: Value| {
        if let Some(o) = &out {
            o.send(&m);
        }
    };
    let events_tx = tx.clone();
    let s = rtc::start(proved, ctx, send, move |e| {
        let _ = events_tx.send(Msg::Session(turn, e));
    });
    Live { turn, who, tx: s.tx, room, np, src, relay: false }
}
