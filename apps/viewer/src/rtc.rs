//! A session: the direct, encrypted link with one viewer (WebRTC data channels over UDP, DTLS). The screen goes out
//! on "screen", the viewer's mouse and keys come in on "input". At most two frames travel at once: the viewer
//! acknowledges each one, so a slow phone network gets fewer images instead of a growing delay.

use crate::{
    capture::{self, Frame, Geom},
    files::{self, FileEvent, Files, Out},
    input::Injector,
    net,
};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    io::ErrorKind,
    net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use str0m::{
    Candidate, Event, IceConnectionState, Input, Output, Rtc, RtcConfig,
    change::SdpOffer,
    channel::ChannelId,
    net::{Protocol, Receive},
};

const STUN: &str = "stun.cloudflare.com:3478";
const IN_FLIGHT: u32 = 2;
/// The longest text the clipboard carries, in characters; it travels in pieces that every WebRTC stack accepts.
pub const CLIP_MAX: usize = 200_000;
const CLIP_PIECE: usize = 8_000;
/// What the files may have on its way: the rest of the link's room is for the screen.
const FILES_ON_THE_WAY: usize = 64 * 1024;
/// Why a session ends when nobody ended it: its device may come back (`gate::Ticket`).
pub const LOST: &str = "link lost";

#[derive(Debug, Clone, PartialEq)]
pub enum SessionEvent {
    /// The viewer sees the screen.
    Linked,
    /// The viewer asks for the text copied on this PC.
    ClipAsked,
    /// The viewer gives a text for this PC's clipboard, to paste at once or not.
    ClipGiven { text: String, paste: bool },
    /// About the files the two devices exchange.
    Files(FileEvent),
    /// The session is over (the text says why, for the logs).
    Ended(String),
}

/// The STUN servers the relay handed out with the last join (when it has a TURN key): tried before `STUN`.
static GIVEN_STUN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The STUN servers (`host:port`) of an ICE server list as the relay hands it out
/// (`[{urls: ["stun:host:port", "turn:…"], username, credential}]`). TURN entries are for the viewer: one side on
/// TURN is enough, the PC's own checks reach the TURN server's fixed public address.
pub fn stun_of(ice: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for s in ice.as_array().into_iter().flatten() {
        let urls: Vec<&Value> = match &s["urls"] {
            Value::Array(a) => a.iter().collect(),
            v => vec![v],
        };
        for u in urls.into_iter().filter_map(Value::as_str) {
            if let Some(rest) = u.strip_prefix("stun:") {
                let hp = rest.split('?').next().unwrap_or("");
                let hp = if hp.contains(':') { hp.to_string() } else { format!("{hp}:3478") };
                if hp.len() > 3 && !hp.starts_with(':') && !out.contains(&hp) {
                    out.push(hp);
                }
            }
        }
    }
    out
}

/// Remembers the STUN servers of the relay's list (the join of a viewer); an empty list keeps the built-in one only.
pub fn use_ice(ice: &Value) {
    let list = stun_of(ice);
    if let Ok(mut g) = GIVEN_STUN.lock() {
        *g = list;
    }
}

/// The public address of `sock` as the internet sees it: the relay's STUN server first (if it gave one), then ours.
pub fn public_addr(sock: &UdpSocket) -> Option<SocketAddr> {
    stun_servers().iter().find_map(|s| public_addr_via(sock, s))
}

/// The STUN servers asked, in order: the relay's first one, then ours.
fn stun_servers() -> Vec<String> {
    let mut servers: Vec<String> = GIVEN_STUN.lock().map(|g| g.iter().take(1).cloned().collect()).unwrap_or_default();
    if !servers.iter().any(|s| s == STUN) {
        servers.push(STUN.to_string());
    }
    servers
}

/// The public address of `sock` as `server` (`host:port`) sees it (STUN binding request).
fn public_addr_via(sock: &UdpSocket, server: &str) -> Option<SocketAddr> {
    let server = server.to_socket_addrs().ok()?.find(|a| a.is_ipv4())?;
    let tid = crate::crypto::random(12);
    let mut req = vec![0x00, 0x01, 0x00, 0x00, 0x21, 0x12, 0xA4, 0x42];
    req.extend_from_slice(&tid);
    let old = sock.read_timeout().ok().flatten();
    let _ = sock.set_read_timeout(Some(Duration::from_millis(250)));
    let mut buf = [0u8; 600];
    let mut found = None;
    'tries: for _ in 0..3 {
        if sock.send_to(&req, server).is_err() {
            break;
        }
        let until = Instant::now() + Duration::from_millis(400);
        while Instant::now() < until {
            let Ok((n, from)) = sock.recv_from(&mut buf) else { continue };
            if from != server || n < 20 || buf[0..2] != [0x01, 0x01] || buf[8..20] != tid[..] {
                continue;
            }
            // attributes: XOR-MAPPED-ADDRESS (0x0020), or MAPPED-ADDRESS (0x0001)
            let mut i = 20;
            while i + 4 <= n {
                let (t, l) = (u16::from_be_bytes([buf[i], buf[i + 1]]), u16::from_be_bytes([buf[i + 2], buf[i + 3]]) as usize);
                let v = &buf[i + 4..(i + 4 + l).min(n)];
                if v.len() >= 8 && v[1] == 0x01 && (t == 0x0020 || t == 0x0001) {
                    let x = t == 0x0020;
                    let port = u16::from_be_bytes([v[2], v[3]]) ^ if x { 0x2112 } else { 0 };
                    let mut ip = [v[4], v[5], v[6], v[7]];
                    if x {
                        for (k, b) in ip.iter_mut().enumerate() {
                            *b ^= [0x21, 0x12, 0xA4, 0x42][k];
                        }
                    }
                    found = Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::from(ip)), port));
                    break 'tries;
                }
                i += 4 + l.div_ceil(4) * 4;
            }
        }
    }
    let _ = sock.set_read_timeout(old);
    found
}

enum ToViewer {
    Say(String),
    Paste,
    /// The person's answer to the files the viewer wants to send.
    TakeFiles(bool),
    /// Files of this PC for the viewer, with their sizes.
    OfferFiles(Vec<(PathBuf, u64)>),
    StopFiles,
}

pub struct Session {
    pub stop: Arc<AtomicBool>,
    /// JSON messages for the viewer, on the "input" channel.
    say: mpsc::Sender<ToViewer>,
    /// Set when the session's thread has said goodbye to the viewer and stopped.
    done: Arc<AtomicBool>,
}

impl Session {
    /// Test builds: a session with nobody at the other end.
    #[cfg(feature = "test-hook")]
    pub fn idle() -> Session {
        Session { stop: Arc::default(), say: mpsc::channel().0, done: Arc::new(AtomicBool::new(true)) }
    }

    /// Says something to the viewer, once linked.
    pub fn say(&self, m: Value) {
        let _ = self.say.send(ToViewer::Say(m.to_string()));
    }

    /// The text copied on this PC, in pieces: `{t:"clip", s, more}`.
    pub fn give_clip(&self, text: &str) {
        let chars: Vec<char> = text.chars().collect();
        let n = chars.len().div_ceil(CLIP_PIECE).max(1);
        for i in 0..n {
            let piece: String = chars[i * CLIP_PIECE..((i + 1) * CLIP_PIECE).min(chars.len())].iter().collect();
            self.say(json!({ "t": "clip", "s": piece, "more": i + 1 < n }));
        }
    }

    /// Presses Ctrl+V here (the text the viewer gave is on the clipboard).
    pub fn paste(&self) {
        let _ = self.say.send(ToViewer::Paste);
    }

    pub fn take_files(&self, yes: bool) {
        let _ = self.say.send(ToViewer::TakeFiles(yes));
    }

    pub fn offer_files(&self, list: Vec<(PathBuf, u64)>) {
        let _ = self.say.send(ToViewer::OfferFiles(list));
    }

    pub fn stop_files(&self) {
        let _ = self.say.send(ToViewer::StopFiles);
    }

    pub fn end(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Ends the session and waits (at most `max`) until the viewer has been told: Plume Viewer is quitting.
    pub fn end_and_wait(&self, max: Duration) {
        self.end();
        let until = Instant::now() + max;
        while !self.done.load(Ordering::SeqCst) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Opens a session from the viewer's offer. `answer` receives the answer to sign and send (or the error);
/// `events` hears how it goes. Everything runs on a thread of its own.
pub fn start(offer: String, answer: impl FnOnce(Result<String, String>) + Send + 'static, events: impl Fn(SessionEvent) + Send + 'static) -> Session {
    let stop = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let (st, dn) = (stop.clone(), done.clone());
    let (say, said) = mpsc::channel();
    std::thread::Builder::new()
        .name("session".into())
        .spawn(move || {
            let why = match run(&offer, answer, &events, &st, said) {
                Ok(()) => "ended".to_string(),
                Err(e) => e,
            };
            dn.store(true, Ordering::SeqCst);
            events(SessionEvent::Ended(why));
        })
        .expect("session thread");
    Session { stop, say, done }
}

/// The sockets of a session, one per address of this PC (so that what comes in is known by the address it came to, and
/// what goes out leaves by the network it was meant for). Each is read by a thread of its own.
struct Sockets {
    list: Vec<(SocketAddr, UdpSocket)>,
    packets: Option<mpsc::Receiver<Packet>>,
    over: Arc<AtomicBool>,
}

struct Packet {
    at: Instant,
    to: SocketAddr,
    from: SocketAddr,
    data: Vec<u8>,
}

impl Sockets {
    fn open() -> Result<Sockets, String> {
        let list: Vec<_> =
            net::addresses().into_iter().filter_map(|ip| UdpSocket::bind((ip, 0)).ok()).filter_map(|s| s.local_addr().ok().map(|a| (a, s))).collect();
        if list.is_empty() {
            return Err("no address to listen on".into());
        }
        Ok(Sockets { list, packets: None, over: Arc::default() })
    }

    /// Starts the reading threads (after the STUN question, which reads its socket itself).
    fn listen(&mut self) {
        // (a queue with an end: what comes in faster than it is read is lost, as on any network)
        let (tx, rx) = mpsc::sync_channel::<Packet>(1024);
        for (to, sock) in &self.list {
            let (to, tx, over) = (*to, tx.clone(), self.over.clone());
            let Ok(sock) = sock.try_clone() else { continue };
            let _ = std::thread::Builder::new().name("udp".into()).spawn(move || {
                let _ = sock.set_read_timeout(Some(Duration::from_millis(250)));
                let mut buf = [0u8; 2000];
                while !over.load(Ordering::SeqCst) {
                    match sock.recv_from(&mut buf) {
                        Ok((n, from)) => {
                            if let Err(mpsc::TrySendError::Disconnected(_)) = tx.try_send(Packet { at: Instant::now(), to, from, data: buf[..n].to_vec() }) {
                                return;
                            }
                        }
                        Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                        // an unreachable port of an earlier packet, a packet too long to be one of ours (anyone on the
                        // network can send one), a network that went away: never the end of the session by itself (ICE
                        // says when the link is lost)
                        Err(_) => std::thread::sleep(Duration::from_millis(2)),
                    }
                }
            });
        }
        self.packets = Some(rx);
    }

    fn send(&self, t: &str0m::net::Transmit) {
        let sock = self.list.iter().find(|(a, _)| *a == t.source).or_else(|| self.list.iter().find(|(a, _)| a.is_ipv4() == t.destination.is_ipv4()));
        if let Some((_, s)) = sock {
            let _ = s.send_to(&t.contents, t.destination);
        }
    }

    /// What comes in within `wait`, for str0m (its clock otherwise).
    fn next(&self, wait: Duration) -> Option<Packet> {
        self.packets.as_ref().and_then(|p| p.recv_timeout(wait).ok())
    }
}

impl Drop for Sockets {
    fn drop(&mut self) {
        self.over.store(true, Ordering::SeqCst);
    }
}

/// Gives str0m a packet, or the time.
fn feed(rtc: &mut Rtc, p: Option<Packet>) {
    let input = match &p {
        Some(p) => match p.data.as_slice().try_into() {
            Ok(contents) => Input::Receive(p.at, Receive { proto: Protocol::Udp, source: p.from, destination: p.to, contents }),
            Err(_) => Input::Timeout(Instant::now()), // not a packet of WebRTC
        },
        None => Input::Timeout(Instant::now()),
    };
    if let Err(e) = rtc.handle_input(input) {
        eprintln!("rtc input: {e}");
    }
}

struct Link<'a> {
    rtc: Rtc,
    net: Sockets,
    stop: &'a AtomicBool,
    events: &'a dyn Fn(SessionEvent),
    geom: Arc<Mutex<Geom>>,
    /// The viewer's "Next screen" taps (the capture shows screen `pick % count`).
    pick: Arc<AtomicUsize>,
    injector: Injector,
    screen: Option<ChannelId>,
    input: Option<ChannelId>,
    capture: Option<(mpsc::Sender<capture::Want>, mpsc::Receiver<Frame>)>,
    /// Frames sent, acknowledged by the viewer, and asked from the capture.
    sent: u32,
    acked: u32,
    asked: u32,
    disconnected_at: Option<Instant>,
    failed: Option<String>,
    /// What waits to be said to the viewer.
    to_say: VecDeque<String>,
    /// The text the viewer is giving, piece by piece (None: too long, the rest is dropped).
    clip: Option<String>,
    /// The files, and their channel (the page opens it).
    files: Files,
    files_on: Option<ChannelId>,
}

impl Link<'_> {
    /// Takes everything str0m has to say, until its next deadline (after every change, as str0m requires).
    fn drain(&mut self) -> Instant {
        loop {
            match self.rtc.poll_output() {
                Ok(Output::Timeout(t)) => return t,
                Ok(Output::Transmit(t)) => {
                    self.net.send(&t);
                }
                Ok(Output::Event(e)) => self.event(e),
                Err(e) => {
                    self.failed = Some(e.to_string());
                    self.stop.store(true, Ordering::SeqCst);
                    return Instant::now();
                }
            }
        }
    }

    fn event(&mut self, e: Event) {
        match e {
            Event::IceConnectionStateChange(IceConnectionState::Disconnected) => {
                self.disconnected_at.get_or_insert_with(Instant::now);
            }
            Event::IceConnectionStateChange(_) => self.disconnected_at = None,
            Event::ChannelOpen(id, label) => match label.as_str() {
                "screen" => self.screen = Some(id),
                "input" => self.input = Some(id),
                "files" if self.files_on.is_none() => {
                    self.files_on = Some(id);
                    (self.events)(SessionEvent::Files(FileEvent::Ready));
                }
                _ => {}
            },
            Event::ChannelData(d) if Some(d.id) == self.files_on => {
                if d.binary {
                    self.files.bytes(d.data);
                } else {
                    self.files.text(&d.data);
                }
            }
            Event::ChannelData(d) if Some(d.id) == self.input => {
                let Ok(m) = serde_json::from_slice::<Value>(&d.data) else { return };
                match m["t"].as_str() {
                    Some("ack") => self.acked = (self.acked + 1).min(self.sent),
                    Some("bye") => self.stop.store(true, Ordering::SeqCst),
                    Some("screen") => {
                        self.pick.fetch_add(1, Ordering::SeqCst);
                    }
                    Some("full") => {
                        if let Some((want, _)) = &self.capture
                            && want.send(true).is_ok()
                        {
                            self.asked += 1;
                        }
                    }
                    Some("cg") => (self.events)(SessionEvent::ClipAsked),
                    Some("cs") => self.clip_piece(&m),
                    _ => {
                        let g = *self.geom.lock().unwrap();
                        self.injector.handle(&g, &m);
                    }
                }
            }
            Event::ChannelClose(id) if Some(id) == self.files_on => {
                self.files_on = None;
                self.files.close();
            }
            // closed without a goodbye: the viewer noticed a cut first, and is about to come back
            Event::ChannelClose(id) if (Some(id) == self.screen || Some(id) == self.input) && !self.stop.load(Ordering::SeqCst) => {
                self.failed = Some(LOST.to_string());
                self.stop.store(true, Ordering::SeqCst);
            }
            _ => {}
        }
    }

    /// A piece of the text the viewer gives: `{t:"cs", s, more, paste}`.
    fn clip_piece(&mut self, m: &Value) {
        let piece = m["s"].as_str().unwrap_or("");
        if let Some(c) = &mut self.clip {
            c.push_str(piece);
            if c.chars().count() > CLIP_MAX {
                self.clip = None;
            }
        }
        if m["more"].as_bool() != Some(true) {
            match self.clip.replace(String::new()) {
                Some(text) => (self.events)(SessionEvent::ClipGiven { text, paste: m["paste"].as_bool() == Some(true) }),
                None => self.to_say.push_back(json!({ "t": "clip", "no": "long" }).to_string()),
            }
        }
    }

    /// Says what waits, as long as the channel takes it.
    fn talk(&mut self) {
        let Some(id) = self.input else { return };
        while let Some(m) = self.to_say.front() {
            let taken = match self.rtc.channel(id) {
                Some(mut ch) => ch.write(false, m.as_bytes()).unwrap_or(true),
                None => return,
            };
            if !taken {
                return;
            }
            self.to_say.pop_front();
            self.drain();
        }
    }

    /// Moves the files on: what the window should know, and what goes to the viewer. The screen goes first.
    fn move_files(&mut self, screen_waits: bool) {
        loop {
            self.files.tick();
            while let Some(e) = self.files.events.pop_front() {
                (self.events)(SessionEvent::Files(e));
            }
            let Some(id) = self.files_on else { return self.files.out.clear() };
            let Some(out) = self.files.out.front() else { return };
            let Some(mut ch) = self.rtc.channel(id) else { return };
            let taken = match out {
                Out::Text(t) => ch.write(false, t.as_bytes()),
                Out::Bytes(_) if screen_waits || ch.buffered_amount() >= FILES_ON_THE_WAY => return,
                Out::Bytes(b) => ch.write(true, b),
            };
            if !taken.unwrap_or(true) {
                return;
            }
            self.files.out.pop_front();
            self.drain();
            if self.stop.load(Ordering::SeqCst) {
                return;
            }
        }
    }

    /// Sends what the capture made, as long as the channel takes it, then gives the capture its credits.
    fn pump(&mut self, queue: &mut VecDeque<Vec<u8>>) {
        let Some(id) = self.screen else { return };
        loop {
            if queue.is_empty() {
                let Some((_, frames)) = &self.capture else { return };
                match frames.try_recv() {
                    Ok(f) => {
                        if f.counted {
                            self.sent += 1;
                            self.asked = self.asked.saturating_sub(1);
                        }
                        queue.extend(f.msgs);
                        continue;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.failed = Some("capture stopped".into());
                        self.stop.store(true, Ordering::SeqCst);
                        return;
                    }
                }
            }
            let Some(m) = queue.front() else { break };
            let written = match self.rtc.channel(id) {
                Some(mut ch) => ch.write(true, m),
                None => return,
            };
            let full = match written {
                Ok(true) => {
                    queue.pop_front();
                    false
                }
                Ok(false) => true,
                Err(e) => {
                    eprintln!("write: {e}");
                    queue.pop_front();
                    false
                }
            };
            self.drain();
            if full || self.stop.load(Ordering::SeqCst) {
                break; // the channel is full: later
            }
        }
        // credits: frames in flight (sent, not acknowledged) and frames asked stay under the limit
        if let Some((want, _)) = &self.capture {
            while self.sent.saturating_sub(self.acked) + self.asked < IN_FLIGHT {
                if want.send(false).is_err() {
                    break;
                }
                self.asked += 1;
            }
        }
    }
}

fn run(
    offer: &str,
    answer: impl FnOnce(Result<String, String>),
    events: &impl Fn(SessionEvent),
    stop: &AtomicBool,
    said: mpsc::Receiver<ToViewer>,
) -> Result<(), String> {
    let mut rtc: Rtc = RtcConfig::new().set_crypto_provider(Arc::new(str0m::crypto::from_feature_flags())).build(Instant::now());
    let offer = match SdpOffer::from_sdp_string(offer) {
        Ok(o) => o,
        Err(e) => {
            answer(Err(e.to_string()));
            return Err("bad offer".into());
        }
    };
    let mut net = match Sockets::open() {
        Ok(n) => n,
        Err(e) => {
            answer(Err(e.clone()));
            return Err(e);
        }
    };
    for (addr, _) in &net.list {
        if let Ok(c) = Candidate::host(*addr, "udp") {
            rtc.add_local_candidate(c);
        }
    }
    // (the first one is the way out to the internet)
    let (host, sock) = &net.list[0];
    if std::env::var_os("PLUME_VIEWER_NO_STUN").is_none()
        && host.is_ipv4()
        && let Some(public) = public_addr(sock)
        && public != *host
        && let Ok(c) = Candidate::server_reflexive(public, *host, "udp")
    {
        rtc.add_local_candidate(c);
    }
    let sdp = match rtc.sdp_api().accept_offer(offer) {
        Ok(a) => a.to_sdp_string(),
        Err(e) => {
            answer(Err(e.to_string()));
            return Err("offer refused".into());
        }
    };
    // (listening before the viewer hears of the answer: its first packets come right after)
    net.listen();
    answer(Ok(sdp));

    let mut l = Link {
        rtc,
        net,
        stop,
        events,
        geom: Arc::new(Mutex::new(Geom::default())),
        pick: Arc::new(AtomicUsize::new(0)),
        injector: Injector::new(),
        screen: None,
        input: None,
        capture: None,
        sent: 0,
        acked: 0,
        asked: 0,
        disconnected_at: None,
        failed: None,
        to_say: VecDeque::new(),
        clip: Some(String::new()),
        files: Files::new(files::downloads()),
        files_on: None,
    };
    let mut queue: VecDeque<Vec<u8>> = VecDeque::new();
    let started = Instant::now();
    let mut linked = false;

    let result = loop {
        let timeout = l.drain();
        if stop.load(Ordering::SeqCst) {
            break l.failed.take().map_or(Ok(()), Err);
        }
        if !l.rtc.is_alive() || l.disconnected_at.is_some_and(|t| t.elapsed() > Duration::from_secs(8)) {
            break Err(LOST.to_string());
        }
        if !linked && started.elapsed() > Duration::from_secs(25) {
            break Err("no link".to_string());
        }
        // both channels open: the screen starts
        if !linked && l.screen.is_some() && l.input.is_some() {
            linked = true;
            let (want_tx, want_rx) = mpsc::channel();
            let (frame_tx, frame_rx) = mpsc::sync_channel(2);
            let (g, pick) = (l.geom.clone(), l.pick.clone());
            std::thread::Builder::new().name("capture".into()).spawn(move || capture::run(want_rx, frame_tx, g, pick)).map_err(|e| e.to_string())?;
            let _ = want_tx.send(true);
            l.asked = 1;
            l.capture = Some((want_tx, frame_rx));
            l.injector.wake();
            events(SessionEvent::Linked);
        }
        while let Ok(m) = said.try_recv() {
            match m {
                ToViewer::Say(m) => l.to_say.push_back(m),
                ToViewer::Paste => l.injector.paste(),
                ToViewer::TakeFiles(yes) => l.files.answer(yes),
                ToViewer::OfferFiles(list) => l.files.offer(list),
                ToViewer::StopFiles => l.files.stop(),
            }
        }
        if linked {
            l.talk();
        }
        l.pump(&mut queue);
        if linked {
            l.move_files(!queue.is_empty());
        }
        // wait for the network (briefly while frames are coming)
        let cap = Duration::from_millis(if linked { 4 } else { 50 });
        let wait = timeout.saturating_duration_since(Instant::now()).clamp(Duration::from_millis(1), cap);
        let p = l.net.next(wait);
        feed(&mut l.rtc, p);
    };
    l.injector.release_all();
    l.capture = None;
    // goodbye on the screen channel, so the viewer knows at once (closing the link alone says nothing to it)
    if let Some(id) = l.screen
        && let Some(mut ch) = l.rtc.channel(id)
        && ch.write(true, &[4]).unwrap_or(false)
    {
        let until = Instant::now() + Duration::from_millis(300);
        while Instant::now() < until {
            let t = l.drain();
            let p = l.net.next(t.saturating_duration_since(Instant::now()).clamp(Duration::from_millis(1), Duration::from_millis(20)));
            feed(&mut l.rtc, p);
        }
    }
    l.rtc.disconnect();
    let _ = l.drain();
    result
}

/// The offers of every browser are accepted: Safari's and Chrome's hide the phone's address behind a `.local` name,
/// add a reflexive address with `raddr 0.0.0.0`, IPv6 or TCP candidates.
#[cfg(test)]
mod offers {
    use std::{sync::Arc, time::Instant};
    use str0m::{RtcConfig, change::SdpOffer};

    fn try_offer(cands: &str) -> Result<(), String> {
        let sdp = format!(
            "v=0\r\no=- 4155234960385128463 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\na=group:BUNDLE 0\r\na=extmap-allow-mixed\r\na=msid-semantic: WMS\r\n\
m=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\nc=IN IP4 0.0.0.0\r\n{cands}a=ice-ufrag:Zx1y\r\na=ice-pwd:7Hq3sX9bL2mN5pR8tV1wY4zA\r\na=ice-options:trickle\r\n\
a=fingerprint:sha-256 6B:8B:5D:EA:59:04:20:23:29:C8:87:1C:CD:87:32:BE:DD:8C:66:A5:8E:50:55:EA:8C:D3:B6:5C:09:5E:D6:BC\r\na=setup:actpass\r\na=mid:0\r\na=sctp-port:5000\r\na=max-message-size:262144\r\n"
        );
        let offer = SdpOffer::from_sdp_string(&sdp).map_err(|e| format!("parse: {e}"))?;
        let mut rtc = RtcConfig::new().set_crypto_provider(Arc::new(str0m::crypto::from_feature_flags())).build(Instant::now());
        rtc.sdp_api().accept_offer(offer).map(|_| ()).map_err(|e| format!("accept: {e}"))
    }

    #[test]
    fn every_browser_offer_is_accepted() {
        let cases = [
            ("no candidates", ""),
            ("ip host", "a=candidate:1 1 udp 2113937151 192.168.1.20 51234 typ host generation 0 network-cost 999\r\n"),
            ("mdns host", "a=candidate:1 1 udp 2113937151 7b0d1c2e-3f40-4a5b-8c6d-7e8f9a0b1c2d.local 51234 typ host generation 0 network-cost 999\r\n"),
            ("srflx raddr 0", "a=candidate:2 1 udp 1677729535 203.0.113.5 51234 typ srflx raddr 0.0.0.0 rport 0 generation 0 network-cost 999\r\n"),
            ("ipv6 host", "a=candidate:3 1 udp 2122262783 2001:db8::1 51235 typ host generation 0 network-cost 999\r\n"),
            ("tcp host", "a=candidate:4 1 tcp 1518283007 192.168.1.20 9 typ host tcptype active generation 0 network-cost 999\r\n"),
            // a phone on TURN (the relay handed it TURN servers): its relayed address
            ("turn relay", "a=candidate:5 1 udp 41885439 198.51.100.7 61000 typ relay raddr 203.0.113.5 rport 51234 generation 0 network-cost 999\r\n"),
        ];
        for (name, c) in cases {
            assert_eq!(try_offer(c), Ok(()), "{name}");
        }
    }
}

/// What anyone on the same network can send must not end a session.
#[cfg(test)]
mod sockets {
    use super::*;

    #[test]
    fn a_packet_too_long_changes_nothing() {
        let mut n = Sockets::open().unwrap();
        n.listen();
        let (to, _) = n.list[0];
        let other = UdpSocket::bind((to.ip(), 0)).unwrap();
        other.send_to(&[1u8; 5000], to).unwrap();
        other.send_to(b"after", to).unwrap();
        let p = n.next(Duration::from_secs(3)).expect("the socket still listens");
        assert_eq!((p.data.as_slice(), p.to, p.from), (&b"after"[..], to, other.local_addr().unwrap()));
        assert!(n.next(Duration::from_millis(50)).is_none());
    }

    #[test]
    fn a_text_goes_in_pieces() {
        let (tx, rx) = mpsc::channel();
        let s = Session { stop: Arc::default(), say: tx, done: Arc::default() };
        let text = "é\n".repeat(CLIP_PIECE);
        s.give_clip(&text);
        s.give_clip("");
        let said: Vec<Value> = rx
            .try_iter()
            .map(|m| match m {
                ToViewer::Say(m) => serde_json::from_str(&m).unwrap(),
                _ => panic!(),
            })
            .collect();
        assert_eq!(said.iter().map(|m| m["more"].as_bool().unwrap()).collect::<Vec<_>>(), [true, false, false]);
        assert_eq!(said[..2].iter().map(|m| m["s"].as_str().unwrap()).collect::<String>(), text);
        assert_eq!(said[2]["s"], "");
    }
}

/// The ICE servers the relay hands out: the PC asks its STUN server (a fake one on 127.0.0.1 here).
#[cfg(test)]
mod ice {
    use super::*;
    use serde_json::json;

    #[test]
    fn stun_servers_are_read_from_the_relays_list() {
        let ice = json!([
            { "urls": ["stun:stun.example.test:3478", "turn:turn.example.test:3478?transport=udp", "turns:turn.example.test:443"], "username": "u", "credential": "c" },
            { "urls": "stun:other.example.test" },
            { "urls": ["stun:stun.example.test:3478"] },
            { "urls": 5 },
            "junk"
        ]);
        assert_eq!(stun_of(&ice), vec!["stun.example.test:3478".to_string(), "other.example.test:3478".to_string()]);
        assert!(stun_of(&Value::Null).is_empty());
        assert!(stun_of(&json!({ "urls": "stun:x.test:1" })).is_empty(), "a list, not one object");
        assert!(stun_of(&json!([{ "urls": ["stun::3478", "stun:"] }])).is_empty(), "no host");
    }

    #[test]
    fn the_relays_stun_server_is_asked_first_then_ours() {
        use_ice(&json!([{ "urls": ["stun:127.0.0.1:48921", "stun:second.test:3478", "turn:t.test:3478"] }]));
        assert_eq!(stun_servers(), vec!["127.0.0.1:48921".to_string(), STUN.to_string()]);
        use_ice(&json!([{ "urls": ["stun:stun.cloudflare.com:3478"] }]));
        assert_eq!(stun_servers(), vec![STUN.to_string()], "ours given again: asked once");
        use_ice(&Value::Null);
        assert_eq!(stun_servers(), vec![STUN.to_string()], "a join without servers: ours only");
    }

    #[test]
    fn public_address_from_a_given_stun_server() {
        // the fake STUN server says the PC is seen as 203.0.113.7:4242
        let server = UdpSocket::bind("127.0.0.1:48920").unwrap();
        let t = std::thread::spawn(move || {
            let mut buf = [0u8; 600];
            let (n, from) = server.recv_from(&mut buf).unwrap();
            assert!(n >= 20 && buf[0..2] == [0x00, 0x01], "a binding request");
            let mut r = vec![0x01, 0x01, 0x00, 12];
            r.extend_from_slice(&buf[4..20]); // magic cookie and transaction ID
            let port = 4242u16 ^ 0x2112;
            let ip = [203u8 ^ 0x21, 0x12, 113 ^ 0xA4, 7 ^ 0x42]; // 203.0.113.7 xor the cookie (0 ^ 0x12 = 0x12)
            r.extend_from_slice(&[0x00, 0x20, 0x00, 0x08, 0x00, 0x01]);
            r.extend_from_slice(&port.to_be_bytes());
            r.extend_from_slice(&ip);
            server.send_to(&r, from).unwrap();
        });
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        assert_eq!(public_addr_via(&sock, "127.0.0.1:48920"), Some("203.0.113.7:4242".parse().unwrap()));
        t.join().unwrap();
        // nobody there: no address, quickly
        let start = Instant::now();
        assert_eq!(public_addr_via(&sock, "127.0.0.1:48922"), None);
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}
