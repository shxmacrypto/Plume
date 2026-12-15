//! The PC's WebSocket to one link room of the relay (the Jam server's `/link/pc`). It reconnects by itself while it is
//! wanted. Only the first messages of a connection pass here (hello, offer, answer); songs never do. The room and
//! its token go in headers.

use serde_json::Value;
use std::{
    io::ErrorKind,
    net::{TcpStream, ToSocketAddrs},
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    time::{Duration, Instant},
};
use tungstenite::{
    Message, WebSocket, client::IntoClientRequest, handshake::HandshakeError, http::HeaderValue, protocol::WebSocketConfig, stream::MaybeTlsStream,
};

#[derive(Debug, Clone, PartialEq)]
pub enum FromRelay {
    Up,
    /// The connection broke or could not be made (it tries again).
    Down,
    /// The relay answered with this HTTP status: 404 = no link rooms there (an older relay), 403 = room not ours.
    Refused(u16),
    /// A phone came in, from this address (as the relay counts it).
    Phone(String),
    Gone,
    /// A message of the phone.
    Msg(Value),
    /// A sealed frame of the relay path (protocol 1.1), as it came.
    Frame(String),
    /// The relay will carry no more sealed frames in this room today (its daily limit).
    Cap,
    /// The relay ended the room (a pairing room's time is over).
    Over,
}

/// Sends to the phone in the room; stops the link when dropped.
pub struct Relay {
    tx: Sender<Option<String>>,
}

/// Sends to the phone in the room, from any thread (a session's answer).
#[derive(Clone)]
pub struct RelayTx(Sender<Option<String>>);

impl RelayTx {
    pub fn send(&self, m: &Value) {
        let _ = self.0.send(Some(m.to_string()));
    }
    /// A sealed frame, as it is.
    pub fn send_text(&self, t: String) {
        let _ = self.0.send(Some(t));
    }
}

impl Relay {
    pub fn send(&self, m: &Value) {
        let _ = self.tx.send(Some(m.to_string()));
    }
    pub fn handle(&self) -> RelayTx {
        RelayTx(self.tx.clone())
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        let _ = self.tx.send(None);
    }
}

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

pub fn start(server: &str, room: &str, token: &str, kind: &'static str, on: impl Fn(FromRelay) + Send + 'static) -> Relay {
    let (tx, rx) = mpsc::channel();
    let (server, room, token) = (server.trim_end_matches('/').to_string(), room.to_string(), token.to_string());
    let _ = std::thread::Builder::new().name("link-relay".into()).spawn(move || run(&server, &room, &token, kind, rx, on));
    Relay { tx }
}

enum Open {
    Ws(Box<Ws>),
    Status(u16),
    Failed,
}

fn open(server: &str, room: &str, token: &str, kind: &str) -> Open {
    let url = format!("{}/link/pc", server.replacen("http", "ws", 1));
    let Ok(mut req) = url.into_client_request() else { return Open::Failed };
    for (k, v) in [("x-link-room", room), ("x-link-token", token), ("x-link-kind", kind)] {
        let Ok(mut v) = HeaderValue::from_str(v) else { return Open::Failed };
        v.set_sensitive(true);
        req.headers_mut().insert(k, v);
    }
    let Some(host) = req.uri().host().map(String::from) else { return Open::Failed };
    let port = req.uri().port_u16().unwrap_or(if server.starts_with("https") { 443 } else { 80 });
    let Ok(addrs) = (host.as_str(), port).to_socket_addrs() else { return Open::Failed };
    let Some(tcp) = addrs.take(4).find_map(|a| TcpStream::connect_timeout(&a, Duration::from_secs(6)).ok()) else { return Open::Failed };
    let _ = tcp.set_nodelay(true);
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));
    let conf = WebSocketConfig::default().max_message_size(Some(64 * 1024)).max_frame_size(Some(64 * 1024));
    match tungstenite::client_tls_with_config(req, tcp, Some(conf), None) {
        Ok((ws, _)) => Open::Ws(Box::new(ws)),
        Err(HandshakeError::Failure(tungstenite::Error::Http(r))) => Open::Status(r.status().as_u16()),
        Err(_) => Open::Failed,
    }
}

fn set_timeout(ws: &Ws, d: Duration) {
    match ws.get_ref() {
        MaybeTlsStream::Plain(s) => {
            let _ = s.set_read_timeout(Some(d));
        }
        MaybeTlsStream::NativeTls(t) => {
            let _ = t.get_ref().set_read_timeout(Some(d));
        }
        _ => {}
    }
}

fn run(server: &str, room: &str, token: &str, kind: &str, rx: Receiver<Option<String>>, on: impl Fn(FromRelay)) {
    let mut wait = Duration::from_secs(1);
    loop {
        // what was queued while offline is for a phone that is gone
        loop {
            match rx.try_recv() {
                Ok(None) | Err(TryRecvError::Disconnected) => return,
                Ok(Some(_)) => {}
                Err(TryRecvError::Empty) => break,
            }
        }
        match open(server, room, token, kind) {
            Open::Ws(ws) => {
                wait = Duration::from_secs(1);
                on(FromRelay::Up);
                match session(*ws, &rx, &on) {
                    End::Stopped => return,
                    End::Over => return on(FromRelay::Over),
                    End::Broken => on(FromRelay::Down),
                }
            }
            Open::Status(s) => {
                on(FromRelay::Refused(s));
                // 403/404/400 will not change by trying again soon
                wait = if s == 429 { Duration::from_secs(60) } else { Duration::from_secs(300) };
            }
            Open::Failed => on(FromRelay::Down),
        }
        let until = Instant::now() + wait;
        loop {
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Ok(Some(_)) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => break,
            }
        }
        wait = (wait * 2).min(Duration::from_secs(30));
    }
}

enum End {
    Stopped,
    Over,
    Broken,
}

fn session(mut ws: Ws, rx: &Receiver<Option<String>>, on: &impl Fn(FromRelay)) -> End {
    let mut sent = Instant::now();
    let mut heard = Instant::now();
    // what was last sent or heard (not counting keepalives): quick turns while something travels, slow ones at rest
    // (a PC waiting for its phone wakes twice a second, not thirty times)
    let mut busy = Instant::now();
    let mut quick = None;
    loop {
        let q = busy.elapsed() < Duration::from_secs(2);
        if quick != Some(q) {
            quick = Some(q);
            set_timeout(&ws, Duration::from_millis(if q { 3 } else { 500 }));
        }
        loop {
            match rx.try_recv() {
                Ok(Some(t)) => {
                    if ws.send(Message::text(t)).is_err() {
                        return End::Broken;
                    }
                    sent = Instant::now();
                    busy = sent;
                }
                Ok(None) | Err(TryRecvError::Disconnected) => {
                    let _ = ws.close(None);
                    let _ = ws.flush();
                    return End::Stopped;
                }
                Err(TryRecvError::Empty) => break,
            }
        }
        if sent.elapsed() > Duration::from_secs(25) {
            if ws.send(Message::text("p")).is_err() {
                return End::Broken;
            }
            sent = Instant::now();
        }
        if heard.elapsed() > Duration::from_secs(70) {
            return End::Broken;
        }
        match ws.read() {
            Ok(Message::Text(t)) => {
                heard = Instant::now();
                if t.as_str() == "p" {
                    continue;
                }
                busy = heard;
                if t.as_str().starts_with('~') {
                    on(FromRelay::Frame(t.as_str().to_string()));
                    continue;
                }
                let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else { continue };
                match v["relay"].as_str() {
                    Some("phone") => on(FromRelay::Phone(v["src"].as_str().unwrap_or("").chars().take(64).collect())),
                    Some("gone") => on(FromRelay::Gone),
                    Some("cap") => on(FromRelay::Cap),
                    Some("closed") => {
                        return if v["code"].as_u64() == Some(4001) { End::Over } else { End::Broken };
                    }
                    Some(_) => {}
                    None => on(FromRelay::Msg(v)),
                }
            }
            Ok(Message::Close(f)) => return if f.is_some_and(|f| u16::from(f.code) == 4001) { End::Over } else { End::Broken },
            Ok(_) => heard = Instant::now(),
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return End::Broken,
        }
    }
}
