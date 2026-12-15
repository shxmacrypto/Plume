//! A session with the phone: the direct, encrypted link (WebRTC data channel over UDP, DTLS; str0m, as in Plume
//! Viewer). It starts only from an offer whose proof was right (gate.rs); the certificate the phone shows in DTLS
//! must be the one that proof covered. Then the phone asks and this PC answers (serve.rs), files in chunks, never
//! more than about half a megabyte queued.

use super::{
    gate::{Proved, Who},
    seal::{self, Sealer, Side},
    serve::{self, Server, Source, Step, Why},
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    io::{ErrorKind, Read, Seek, SeekFrom},
    net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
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
const CHUNK: usize = 16 * 1024;
const QUEUED: usize = 512 * 1024;
/// No direct path after this long: the networks do not allow one (there is no TURN server).
const NO_LINK: Duration = Duration::from_secs(25);
const ASK_TIME: Duration = Duration::from_secs(120);
/// A phone that can use the relay path tries it after about 12 s: this PC waits a little longer for it.
const NO_LINK_TUNNEL: Duration = Duration::from_secs(40);
/// Through the relay: bytes of a file per frame (a sealed frame stays under the relay's 16 KB), and how many file
/// frames may wait for the phone's acknowledgement. The PC never sends more than that ahead: a slow phone slows the
/// sending, nothing piles up in the relay or here.
const TUNNEL_CHUNK: usize = 11 * 1024;
pub const TUNNEL_WINDOW: u64 = 16;

/// What a session tells the service.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionEvent {
    /// The phone is known (`id`) and talks: `relay` when through the relay (protocol 1.1), else direct.
    Open { id: String, relay: bool },
    /// A phone asks to be linked: ask the person.
    Ask { name: String },
    /// Over: "ended", "nodirect" (no direct path), "lost", "fingerprint", "declined", "removed"…
    Ended(String),
}

/// What the service tells a session.
pub enum ToSession {
    /// The person accepted: the phone's id, key and the home room.
    Paired {
        id: String,
        key: Vec<u8>,
        home: String,
    },
    Declined,
    /// The phone was removed: it is told so (it forgets this PC).
    Stop,
    /// Another session takes its place, or Plume Music stops: over, quietly.
    End,
    /// 1.1: the phone's relay path is proved: from now on, sealed frames through the relay (sent by this function).
    Tunnel(Box<dyn Fn(String) + Send>),
    /// A sealed frame from the phone.
    Frame(String),
    /// The relay carries no more frames in this room today.
    Cap,
}

pub struct Session {
    pub tx: Sender<ToSession>,
}

/// What the session needs from the PC.
pub struct Ctx {
    pub source: Arc<dyn Source>,
    pub salt: Vec<u8>,
    pub pc: String,
}

fn local_ip() -> Option<IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("1.1.1.1:53").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

/// Tests keep everything on 127.0.0.1 (no firewall question, no STUN server).
fn loopback() -> bool {
    #[cfg(feature = "test-hook")]
    if std::env::var_os("PLUME_MUSIC_LINK_LOOPBACK").is_some() {
        return true;
    }
    false
}

/// The public address of `sock` as the internet sees it (a STUN binding request; Plume Viewer's way).
fn public_addr(sock: &UdpSocket) -> Option<SocketAddr> {
    let server = STUN.to_socket_addrs().ok()?.find(|a| a.is_ipv4())?;
    let tid = super::proof::random(12)?;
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
            if from != server || n < 20 || buf.get(0..2) != Some(&[0x01, 0x01][..]) || buf.get(8..20) != Some(&tid[..]) {
                continue;
            }
            let mut i = 20;
            while i + 4 <= n {
                let (t, l) = (u16::from_be_bytes([buf[i], buf[i + 1]]), u16::from_be_bytes([buf[i + 2], buf[i + 3]]) as usize);
                let v = buf.get(i + 4..(i + 4 + l).min(n)).unwrap_or_default();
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

/// Starts a session from a proved offer. `relay` sends the signed answer (or a refusal) to the phone.
pub fn start(p: Proved, ctx: Ctx, relay: impl Fn(Value) + Send + 'static, events: impl Fn(SessionEvent) + Send + 'static) -> Session {
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new().name("link-session".into()).spawn(move || {
        let why = run(p, ctx, &relay, &events, rx).unwrap_or_else(|e| e);
        events(SessionEvent::Ended(why));
    });
    Session { tx }
}

enum Work {
    Progress(u32, u64),
    Song(u32, u64, Result<serve::Ready, Why>),
    Cover(u32, Result<(Vec<u8>, &'static str), Why>),
}

enum Body {
    File(File),
    Bytes(Vec<u8>),
}

struct Transfer {
    id: u32,
    kind: &'static str,
    body: Body,
    pos: u64,
    size: u64,
}

struct Link {
    rtc: Rtc,
    sock: UdpSocket,
    host: SocketAddr,
    chan: Option<ChannelId>,
    connected: bool,
    disconnected_at: Option<Instant>,
    closed: bool,
    failed: Option<String>,
    incoming: VecDeque<String>,
}

impl Link {
    fn drain(&mut self) -> Instant {
        loop {
            match self.rtc.poll_output() {
                Ok(Output::Timeout(t)) => return t,
                Ok(Output::Transmit(t)) => {
                    let _ = self.sock.send_to(&t.contents, t.destination);
                }
                Ok(Output::Event(e)) => match e {
                    Event::Connected => self.connected = true,
                    Event::IceConnectionStateChange(IceConnectionState::Disconnected) => {
                        self.disconnected_at.get_or_insert_with(Instant::now);
                    }
                    Event::IceConnectionStateChange(_) => self.disconnected_at = None,
                    Event::ChannelOpen(id, label) if label == "plume-link" => self.chan = Some(id),
                    Event::ChannelData(d) if Some(d.id) == self.chan => {
                        if d.binary || d.data.len() > serve::MAX_TEXT {
                            self.failed = Some("bad message".into());
                            self.closed = true;
                        } else {
                            self.incoming.push_back(String::from_utf8_lossy(&d.data).into_owned());
                        }
                    }
                    Event::ChannelClose(id) if Some(id) == self.chan => self.closed = true,
                    _ => {}
                },
                Err(e) => {
                    self.failed = Some(e.to_string());
                    self.closed = true;
                    return Instant::now();
                }
            }
        }
    }

    fn write(&mut self, binary: bool, data: &[u8]) -> bool {
        let Some(id) = self.chan else { return false };
        let ok = match self.rtc.channel(id) {
            Some(mut ch) => ch.write(binary, data).unwrap_or(false),
            None => false,
        };
        self.drain();
        ok
    }

    fn queued(&mut self) -> usize {
        let Some(id) = self.chan else { return 0 };
        self.rtc.channel(id).map_or(0, |mut c| c.buffered_amount())
    }

    fn input(&mut self, buf: &mut Vec<u8>, wait: Duration) -> Result<(), String> {
        let _ = self.sock.set_read_timeout(Some(wait));
        buf.resize(2048, 0);
        let input = match self.sock.recv_from(buf) {
            Ok((n, source)) => match buf[..n].try_into() {
                Ok(contents) => Input::Receive(Instant::now(), Receive { proto: Protocol::Udp, source, destination: self.host, contents }),
                Err(_) => return Ok(()),
            },
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::ConnectionReset) => Input::Timeout(Instant::now()),
            Err(e) => return Err(e.to_string()),
        };
        let _ = self.rtc.handle_input(input);
        Ok(())
    }
}

fn text(v: Value) -> (bool, Vec<u8>) {
    (false, v.to_string().into_bytes())
}

/// The relay path: sealed frames through the relay's WebSocket, file frames only within the phone's window.
struct Tunnel {
    seal: Sealer,
    send: Box<dyn Fn(String) + Send>,
    /// File frames sent, and acknowledged by the phone.
    chunks: u64,
    acked: u64,
    incoming: VecDeque<String>,
    failed: Option<&'static str>,
}

impl Tunnel {
    fn write(&mut self, binary: bool, data: &[u8]) -> bool {
        if binary && self.chunks - self.acked >= TUNNEL_WINDOW {
            return false;
        }
        match self.seal.seal(if binary { seal::BINARY } else { seal::TEXT }, data) {
            Ok(f) => {
                (self.send)(f);
                if binary {
                    self.chunks += 1;
                }
                true
            }
            Err(_) => {
                self.failed = Some("seal");
                false
            }
        }
    }

    /// A frame from the phone: opened in order, or the session ends (and the address is counted).
    fn frame(&mut self, f: &str) {
        if self.failed.is_some() {
            return;
        }
        match self.seal.open(f) {
            Ok((seal::TEXT, b)) if b.len() <= serve::MAX_TEXT => {
                let t = String::from_utf8_lossy(&b).into_owned();
                // the phone's acknowledgements open the window; never more than what was sent
                if let Ok(v) = serde_json::from_str::<Value>(&t)
                    && v["t"] == "ack"
                {
                    match v["n"].as_u64() {
                        Some(n) if n >= self.acked && n <= self.chunks => self.acked = n,
                        _ => self.failed = Some("bad message"),
                    }
                    return;
                }
                self.incoming.push_back(t);
            }
            Ok(_) => self.failed = Some("bad message"),
            Err(_) => self.failed = Some("seal"),
        }
    }
}

fn run(p: Proved, ctx: Ctx, relay: &dyn Fn(Value), events: &dyn Fn(SessionEvent), rx: Receiver<ToSession>) -> Result<String, String> {
    let lo = loopback();
    let sock = UdpSocket::bind(if lo { "127.0.0.1:0" } else { "0.0.0.0:0" }).map_err(|e| e.to_string())?;
    let port = sock.local_addr().map_err(|e| e.to_string())?.port();
    let ip = if lo { IpAddr::V4(Ipv4Addr::LOCALHOST) } else { local_ip().unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST)) };
    let host = SocketAddr::new(ip, port);
    let mut rtc: Rtc = RtcConfig::new().set_crypto_provider(Arc::new(str0m::crypto::from_feature_flags())).build(Instant::now());
    if !p.offer.is_empty() {
        let offer = SdpOffer::from_sdp_string(&p.offer).map_err(|_| {
            relay(json!({ "t": "refused", "why": "wrong" }));
            "bad offer".to_string()
        })?;
        if let Ok(c) = Candidate::host(host, "udp") {
            rtc.add_local_candidate(c);
        }
        if !lo
            && let Some(public) = public_addr(&sock)
            && public != host
            && let Ok(c) = Candidate::server_reflexive(public, host, "udp")
        {
            rtc.add_local_candidate(c);
        }
        let answer = rtc.sdp_api().accept_offer(offer).map_err(|_| {
            relay(json!({ "t": "refused", "why": "wrong" }));
            "offer refused".to_string()
        })?;
        match p.answer(&answer.to_sdp_string()) {
            Ok(m) => relay(m),
            Err(_) => return Err("no fingerprint in our answer".into()),
        }
    }

    let mut l = Link { rtc, sock, host, chan: None, connected: false, disconnected_at: None, closed: false, failed: None, incoming: VecDeque::new() };
    let mut server = Server::new(ctx.salt.clone());
    let mut linked = matches!(p.who, Who::Phone(_));
    let mut phone_id = match &p.who {
        Who::Phone(id) => Some(id.clone()),
        Who::Pair => None,
    };
    let mut asked: Option<Instant> = None;
    let mut checked = false;
    let (work_tx, work_rx) = mpsc::channel::<Work>();
    let mut stops: HashMap<u32, Arc<AtomicBool>> = HashMap::new();
    let mut out: VecDeque<(bool, Vec<u8>)> = VecDeque::new();
    let mut transfers: VecDeque<Transfer> = VecDeque::new();
    let mut buf = vec![0u8; 2048];
    let started = Instant::now();
    let mut ending: Option<(String, Instant)> = None;
    let mut tun: Option<Tunnel> = None;
    let mut waiting: VecDeque<ToSession> = VecDeque::new();
    let no_link = if p.tunnel { NO_LINK_TUNNEL } else { NO_LINK };

    let result = loop {
        let timeout = if tun.is_none() { l.drain() } else { Instant::now() + Duration::from_millis(40) };
        if let Some(t) = tun.as_ref()
            && let Some(why) = t.failed
        {
            // said in clear (nothing secret in it): the phone stops waiting at once
            (t.send)(json!({ "t": "refused", "why": "tampered" }).to_string());
            break Ok(why.to_string());
        }
        if tun.is_none() {
            if l.closed {
                break l.failed.take().map_or(Ok("ended".to_string()), Err);
            }
            if !l.rtc.is_alive() || l.disconnected_at.is_some_and(|t| t.elapsed() > Duration::from_secs(8)) {
                break Ok("lost".into());
            }
            if l.chan.is_none() && started.elapsed() > no_link {
                break Ok(if l.connected { "lost" } else { "nodirect" }.into());
            }
        }
        // the certificate shown in DTLS is the one the phone's proof covered (str0m checks the description too)
        if tun.is_none() && l.connected && !checked {
            checked = true;
            let got = l.rtc.direct_api().remote_dtls_fingerprint().map(|f| f.to_string());
            let want = format!("sha-256 {}", p.fp_offer);
            if got.as_deref().map(|g| g.eq_ignore_ascii_case(&want)) != Some(true) {
                break Ok("fingerprint".into());
            }
        }
        // what the service says
        waiting.extend(rx.try_iter());
        while let Some(m) = waiting.pop_front() {
            match m {
                ToSession::Tunnel(send) => {
                    // (only before the direct path is open: once it is, it stays)
                    if tun.is_none() && l.chan.is_none() {
                        l.rtc.disconnect();
                        let _ = l.drain();
                        tun = Some(Tunnel {
                            seal: Sealer::new(&p.key, &p.room_id, p.who.text(), &p.np, &p.nc, Side::Pc),
                            send,
                            chunks: 0,
                            acked: 0,
                            incoming: VecDeque::new(),
                            failed: None,
                        });
                    }
                }
                ToSession::Frame(f) => {
                    if let Some(t) = tun.as_mut() {
                        t.frame(&f);
                    }
                }
                ToSession::Cap => {
                    ending.get_or_insert(("cap".into(), Instant::now() - Duration::from_secs(1)));
                }
                ToSession::Stop => {
                    out.push_back(text(json!({ "t": "refused", "why": "unknown" })));
                    ending.get_or_insert(("removed".into(), Instant::now()));
                }
                ToSession::End => {
                    ending.get_or_insert(("ended".into(), Instant::now() - Duration::from_secs(1)));
                }
                ToSession::Declined => {
                    out.push_back(text(json!({ "t": "refused", "why": "declined" })));
                    ending.get_or_insert(("declined".into(), Instant::now()));
                }
                ToSession::Paired { id, key, home } => {
                    asked = None;
                    linked = true;
                    phone_id = Some(id.clone());
                    out.push_back(text(json!({ "t": "paired", "phone": id, "key": super::proof::b64(&key), "home": home, "pc": ctx.pc })));
                    events(SessionEvent::Open { id, relay: tun.is_some() });
                }
            }
        }
        if asked.is_some_and(|t| t.elapsed() > ASK_TIME) {
            asked = None;
            out.push_back(text(json!({ "t": "refused", "why": "declined" })));
            ending.get_or_insert(("declined".into(), Instant::now()));
        }
        // the phone's requests
        while ending.is_none()
            && let Some(m) = (match tun.as_mut() {
                Some(t) => t.incoming.pop_front(),
                None => l.incoming.pop_front(),
            })
        {
            match server.request(&m, linked, ctx.source.as_ref()) {
                Step::Reply(v) => out.push_back(text(v)),
                Step::Hello => {
                    out.push_back(text(json!({ "t": "hello", "v": 1, "pc": ctx.pc, "linked": linked })));
                    if let (true, Some(id)) = (linked, &phone_id) {
                        events(SessionEvent::Open { id: id.clone(), relay: tun.is_some() });
                    }
                }
                Step::Pair(name) => {
                    if p.who == Who::Pair && !linked && asked.is_none() {
                        asked = Some(Instant::now());
                        events(SessionEvent::Ask { name: if name.is_empty() { "?".into() } else { name } });
                    }
                }
                Step::Song { id, track, from } => {
                    let stop = Arc::new(AtomicBool::new(false));
                    stops.insert(id, stop.clone());
                    let (src, types, tx) = (ctx.source.clone(), server.types.clone(), work_tx.clone());
                    let _ = std::thread::Builder::new().name("link-song".into()).spawn(move || {
                        let last = std::sync::Mutex::new(Instant::now() - Duration::from_secs(2));
                        let progress = |b: u64| {
                            let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
                            if l.elapsed() >= Duration::from_millis(900) {
                                *l = Instant::now();
                                let _ = tx.send(Work::Progress(id, b));
                            }
                        };
                        let r = serve::prepare_song(src.as_ref(), &track, &types, &progress, &stop);
                        let _ = tx.send(Work::Song(id, from, r));
                    });
                }
                Step::Cover { id, track } => {
                    let tx = work_tx.clone();
                    let _ = std::thread::Builder::new().name("link-cover".into()).spawn(move || {
                        let _ = tx.send(Work::Cover(id, serve::prepare_cover(&track)));
                    });
                }
                Step::Cancel(id) => {
                    let mut was = false;
                    if let Some(s) = stops.remove(&id) {
                        s.store(true, Ordering::Release);
                        was = true;
                    }
                    let n = transfers.len();
                    transfers.retain(|t| t.id != id);
                    was |= transfers.len() != n;
                    if was {
                        let kind = if server.covers.contains(&id) { "cover" } else { "song" };
                        out.push_back(text(json!({ "t": kind, "id": id, "st": "no", "why": "cancel" })));
                        server.done(id);
                    }
                }
                Step::Bye => {
                    ending.get_or_insert(("ended".into(), Instant::now()));
                }
                // (past the bounds of the protocol: over at once)
                Step::Close(why) => ending = Some((why.to_string(), Instant::now() - Duration::from_secs(1))),
            }
        }
        // what the workers made
        while let Ok(w) = work_rx.try_recv() {
            match w {
                Work::Progress(id, bytes) if stops.contains_key(&id) => out.push_back(text(json!({ "t": "song", "id": id, "st": "fetching", "bytes": bytes }))),
                Work::Progress(..) => {}
                Work::Song(id, from, r) => {
                    if stops.remove(&id).is_none() {
                        continue; // cancelled meanwhile
                    }
                    let opened = r.and_then(|ready| {
                        let mut f = File::open(&ready.path).map_err(|_| Why::Failed)?;
                        let from = from.min(ready.size);
                        f.seek(SeekFrom::Start(from)).map_err(|_| Why::Failed)?;
                        Ok((ready, f, from))
                    });
                    match opened {
                        Ok((ready, f, from)) => {
                            out.push_back(text(
                                json!({ "t": "song", "id": id, "st": "file", "type": ready.mime, "size": ready.size, "sha256": ready.sha256, "from": from }),
                            ));
                            transfers.push_back(Transfer { id, kind: "song", body: Body::File(f), pos: from, size: ready.size });
                        }
                        Err(why) => {
                            out.push_back(text(json!({ "t": "song", "id": id, "st": "no", "why": why.text() })));
                            server.done(id);
                        }
                    }
                }
                Work::Cover(id, r) => match r {
                    Ok((b, mime)) => {
                        let sha = super::proof::sha256_hex(&b);
                        out.push_back(text(json!({ "t": "cover", "id": id, "st": "file", "type": mime, "size": b.len(), "sha256": sha, "from": 0 })));
                        transfers.push_back(Transfer { id, kind: "cover", size: b.len() as u64, body: Body::Bytes(b), pos: 0 });
                    }
                    Err(why) => {
                        out.push_back(text(json!({ "t": "cover", "id": id, "st": "no", "why": why.text() })));
                        server.done(id);
                    }
                },
            }
        }
        // out, as long as the channel takes it: messages first, then the file being sent
        while (tun.is_some() || l.chan.is_some()) && (tun.is_some() || l.queued() < QUEUED) {
            if let Some((bin, m)) = out.front() {
                let sent = match tun.as_mut() {
                    Some(t) => t.write(*bin, m),
                    None => l.write(*bin, m),
                };
                if !sent {
                    break;
                }
                out.pop_front();
                continue;
            }
            let Some(t) = transfers.front_mut() else { break };
            if t.pos >= t.size {
                let (id, kind) = (t.id, t.kind);
                transfers.pop_front();
                server.done(id);
                out.push_back(text(json!({ "t": kind, "id": id, "st": "done" })));
                continue;
            }
            let n = ((t.size - t.pos) as usize).min(if tun.is_some() { TUNNEL_CHUNK } else { CHUNK });
            let data = match &mut t.body {
                Body::File(f) => {
                    let mut b = vec![0u8; n];
                    match f.read_exact(&mut b) {
                        Ok(()) => b,
                        Err(_) => Vec::new(),
                    }
                }
                Body::Bytes(b) => b.get(t.pos as usize..t.pos as usize + n).map(<[u8]>::to_vec).unwrap_or_default(),
            };
            if data.is_empty() {
                // the file changed under us: the phone's check would fail anyway
                let (id, kind) = (t.id, t.kind);
                transfers.pop_front();
                server.done(id);
                out.push_back(text(json!({ "t": kind, "id": id, "st": "no", "why": "failed" })));
                continue;
            }
            let c = serve::chunk(t.id, t.pos, &data);
            let sent = match tun.as_mut() {
                Some(tu) => tu.write(true, &c),
                None => l.write(true, &c),
            };
            if !sent {
                // not taken: read again later from the same place
                if let Body::File(f) = &mut t.body {
                    let _ = f.seek(SeekFrom::Start(t.pos));
                }
                break;
            }
            t.pos += n as u64;
        }
        if let Some((why, at)) = &ending
            && (out.is_empty() || at.elapsed() > Duration::from_millis(800))
        {
            // (the last words had a moment to leave)
            if at.elapsed() > Duration::from_millis(300) {
                break Ok(if why.is_empty() { "ended".to_string() } else { why.clone() });
            }
        }
        let busy = !out.is_empty() || !transfers.is_empty();
        // (at rest the loop wakes only for str0m's own deadlines, at most every 250 ms)
        let cap = Duration::from_millis(if busy { 2 } else { 250 });
        let wait = timeout.saturating_duration_since(Instant::now()).clamp(Duration::from_millis(1), cap);
        if tun.is_some() {
            // through the relay: the frames come from the service; the window waits for the phone's acks
            // (frames and the service's messages wake it at once; at rest, twice a second)
            let w = if transfers.is_empty() && out.is_empty() { Duration::from_millis(500) } else { Duration::from_millis(5) };
            if let Ok(m) = rx.recv_timeout(w) {
                waiting.push_back(m);
            }
        } else if let Err(e) = l.input(&mut buf, wait) {
            break Err(e);
        }
    };
    for s in stops.values() {
        s.store(true, Ordering::Release);
    }
    l.rtc.disconnect();
    let _ = l.drain();
    result
}
