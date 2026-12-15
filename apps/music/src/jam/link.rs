//! The WebSocket to the server of Jams (pure Rust; Windows' own TLS). It reconnects by itself, with longer and longer
//! waits, until the Jam is over or it is asked to stop. The code goes in a header, never in the address, and nothing
//! is logged.

use super::{
    Code, Epoch,
    proto::{Server, Why},
    sync::Out,
};
use serde_json::json;
use std::{
    io::ErrorKind,
    net::{TcpStream, ToSocketAddrs},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    time::{Duration, Instant},
};
use tungstenite::{
    Message, WebSocket,
    client::IntoClientRequest,
    handshake::HandshakeError,
    http::{HeaderValue, StatusCode},
    protocol::WebSocketConfig,
    stream::MaybeTlsStream,
};

#[derive(Debug)]
pub enum FromLink {
    Up,
    Down,
    /// A message and the moment it came in (`Epoch` ms).
    Text(String, f64),
    /// It will not work: over, or unreachable for too long.
    Over(Why),
}

enum ToLink {
    Out(Out),
    Stop,
}

/// Sends to the server; closes the link when dropped.
pub struct Link {
    tx: Sender<ToLink>,
    code: Arc<Mutex<Option<Code>>>,
}

impl Link {
    pub fn send(&self, o: Out) {
        let _ = self.tx.send(ToLink::Out(o));
    }
    /// The code of the Jam just started: what to join after a cut.
    pub fn set_code(&self, c: Code) {
        *self.code.lock().unwrap() = Some(c);
    }
}

impl Drop for Link {
    /// What was sent before still goes out.
    fn drop(&mut self) {
        let _ = self.tx.send(ToLink::Stop);
    }
}

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

/// How long reading waits before we look at what must be sent (ms). What comes in is seen at once.
const TURN: u64 = 15;
const KEEPALIVE: Duration = Duration::from_secs(25);
const SILENT: Duration = Duration::from_secs(70);
/// No link for this long: we give up (the Jam is over when everybody is gone for 10 minutes).
const GIVE_UP: Duration = Duration::from_secs(600);

/// `server`: https://… (or http://127.0.0.1:… in tests). `on` is called on the link's thread.
pub fn start(server: &str, code: Option<Code>, epoch: Epoch, on: impl Fn(FromLink) + Send + 'static) -> Link {
    let (tx, rx) = mpsc::channel();
    let code = Arc::new(Mutex::new(code));
    let link = Link { tx, code: code.clone() };
    let server = server.trim_end_matches('/').to_string();
    std::thread::Builder::new().name("jam".into()).spawn(move || run(&server, &code, epoch, rx, on)).expect("jam thread");
    link
}

enum Open {
    Ws(Box<Ws>),
    Status(StatusCode),
    Failed,
}

/// One connection: TCP, TLS, WebSocket, each with a limit of time.
fn open(server: &str, code: Option<&Code>) -> Open {
    let url = format!("{}{}", server.replacen("http", "ws", 1), if code.is_some() { "/ws" } else { "/new" });
    let Ok(mut req) = url.into_client_request() else { return Open::Failed };
    if let Some(c) = code {
        let Ok(mut v) = HeaderValue::from_str(c.text()) else { return Open::Failed };
        v.set_sensitive(true);
        req.headers_mut().insert("x-jam-code", v);
    }
    let Some(host) = req.uri().host().map(String::from) else { return Open::Failed };
    let port = req.uri().port_u16().unwrap_or(if server.starts_with("https") { 443 } else { 80 });
    let Ok(addrs) = (host.as_str(), port).to_socket_addrs() else { return Open::Failed };
    let Some(tcp) = addrs.take(4).find_map(|a| TcpStream::connect_timeout(&a, Duration::from_secs(6)).ok()) else { return Open::Failed };
    let _ = tcp.set_nodelay(true);
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));
    let conf = WebSocketConfig::default().max_message_size(Some(1 << 20)).max_frame_size(Some(1 << 20));
    match tungstenite::client_tls_with_config(req, tcp, Some(conf), None) {
        Ok((ws, _)) => Open::Ws(Box::new(ws)),
        Err(HandshakeError::Failure(tungstenite::Error::Http(r))) => Open::Status(r.status()),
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

/// How long the next attempt waits: longer each time (a short cut is mended quickly, a long one is not insisted on),
/// never exactly the same for everybody.
fn backoff(n: u32) -> Duration {
    let base = match n {
        0..=2 => 500u64 << n,
        3..=12 => 3000,
        13..=20 => 8000,
        _ => 30_000,
    };
    let spread = u64::from(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0)) % (base / 2 + 1);
    Duration::from_millis(base * 3 / 4 + spread)
}

fn run(server: &str, code: &Mutex<Option<Code>>, epoch: Epoch, rx: Receiver<ToLink>, on: impl Fn(FromLink)) {
    let mut failures = 0;
    let mut lost = Instant::now();
    let mut ever = false;
    loop {
        let target = code.lock().unwrap().clone();
        let mut wait = backoff(failures);
        match open(server, target.as_ref()) {
            Open::Ws(ws) => {
                ever = true;
                on(FromLink::Up);
                let opened = Instant::now();
                match session(*ws, &rx, epoch, code, &on) {
                    End::Stopped => return,
                    End::Over => return,
                    End::Broken => {}
                }
                on(FromLink::Down);
                if target.is_none() && code.lock().unwrap().is_none() {
                    // the new Jam was lost before we learned its code
                    on(FromLink::Over(Why::Unreachable));
                    return;
                }
                lost = Instant::now();
                failures = if opened.elapsed() > Duration::from_secs(20) { 0 } else { failures + 1 };
                wait = backoff(failures);
            }
            Open::Status(s) => match s.as_u16() {
                404 | 400 => return on(FromLink::Over(Why::Gone)),
                429 => {
                    failures += 1;
                    wait = Duration::from_secs(30);
                }
                _ => failures += 1,
            },
            Open::Failed => failures += 1,
        }
        // a first connection that fails is told sooner than a cut one
        let patience = if ever { GIVE_UP } else { Duration::from_secs(12) };
        if lost.elapsed() + wait > patience {
            return on(FromLink::Over(Why::Unreachable));
        }
        // wait before trying again, but stop at once if asked; what was to be sent meanwhile is dropped
        let until = Instant::now() + wait;
        loop {
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(ToLink::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => break,
            }
        }
    }
}

enum End {
    Stopped,
    /// The server said it is over (the message itself tells why).
    Over,
    Broken,
}

fn session(mut ws: Ws, rx: &Receiver<ToLink>, epoch: Epoch, code: &Mutex<Option<Code>>, on: &impl Fn(FromLink)) -> End {
    set_timeout(&ws, Duration::from_millis(TURN));
    let mut sent = Instant::now();
    let mut heard = Instant::now();
    loop {
        loop {
            let text = match rx.try_recv() {
                Ok(ToLink::Out(Out::Text(t))) => t,
                Ok(ToLink::Out(Out::Ping)) => json!({ "t": "ping", "c": epoch.now() }).to_string(),
                Ok(ToLink::Stop) | Err(TryRecvError::Disconnected) => {
                    let _ = ws.close(None);
                    let _ = ws.flush();
                    return End::Stopped;
                }
                Err(TryRecvError::Empty) => break,
            };
            if ws.send(Message::text(text)).is_err() {
                return End::Broken;
            }
            sent = Instant::now();
        }
        if sent.elapsed() > KEEPALIVE {
            if ws.send(Message::text("p")).is_err() {
                return End::Broken;
            }
            sent = Instant::now();
        }
        if heard.elapsed() > SILENT {
            return End::Broken;
        }
        match ws.read() {
            Ok(Message::Text(t)) => {
                let now = epoch.now();
                heard = Instant::now();
                if t.as_str() != "p" {
                    // a new Jam: its code is known here at once, so that a cut before the window reads this message
                    // comes back to the same Jam
                    if let Ok(mut c) = code.lock()
                        && c.is_none()
                        && let Some(Server::Welcome(Some(k), ..)) = super::proto::parse(t.as_str())
                    {
                        *c = Some(k);
                    }
                    on(FromLink::Text(t.as_str().to_string(), now));
                }
            }
            Ok(Message::Close(f)) => {
                // 4001…4012: told on purpose (the reason came in an "ended" message); 4000, 4008 and the rest: a cut
                let over = f.is_some_and(|f| matches!(u16::from(f.code), 4001 | 4003 | 4004 | 4009 | 4012));
                return if over { End::Over } else { End::Broken };
            }
            Ok(_) => heard = Instant::now(),
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return End::Broken,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_grow_and_stop_growing() {
        for (n, lo, hi) in [(0, 375, 630), (2, 1500, 2510), (6, 2250, 3760), (60, 22_000, 37_600)] {
            let w = backoff(n).as_millis();
            assert!((lo..hi).contains(&w), "{n}: {w}");
        }
    }

    #[test]
    fn a_server_that_is_not_there() {
        let (tx, rx) = mpsc::channel();
        // a port nothing listens on: attempts go on until the link is dropped
        let link = start("http://127.0.0.1:9", Code::new("abcdefgh2345"), Epoch::start(), move |m| {
            let _ = tx.send(format!("{m:?}"));
        });
        link.send(Out::Text("lost".into()));
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
        drop(link);
    }

    /// A Jam just started, and the line is cut before the window has read its first message: the link knows the Jam's
    /// code from that message all the same, and comes back to it (never "unreachable", never another Jam).
    #[test]
    #[allow(clippy::result_large_err)] // (tungstenite's own callback type, for the fake server)
    fn a_new_jam_cut_at_once_is_joined_again() {
        use std::net::TcpListener;
        use tungstenite::handshake::server::{Request, Response};
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let (seen_tx, seen_rx) = mpsc::channel();
        std::thread::spawn(move || {
            for (i, s) in l.incoming().take(2).enumerate() {
                let Ok(s) = s else { return };
                let tx = seen_tx.clone();
                let asked = |req: &Request, resp: Response| {
                    let code = req.headers().get("x-jam-code").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                    let _ = tx.send((req.uri().path().to_string(), code));
                    Ok(resp)
                };
                let Ok(mut ws) = tungstenite::accept_hdr(s, asked) else { return };
                if i == 0 {
                    let welcome = r#"{"t":"welcome","v":1,"code":"abcdefgh2345","you":"p1","key":"00ff","now":1,"end":2,"host":"p1","rules":{},
                        "people":[],"queue":[],"qv":0,"play":{"cur":null,"phase":"stopped","pos":0,"at":0,"rev":0}}"#;
                    let _ = ws.send(Message::text(welcome));
                    // then the line is cut (no closing handshake)
                } else {
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
        });
        let (tx, rx) = mpsc::channel();
        // (nobody calls `set_code`: the window has not read the welcome yet)
        let link = start(&format!("http://127.0.0.1:{port}"), None, Epoch::start(), move |m| {
            let _ = tx.send(format!("{m:?}"));
        });
        assert_eq!(seen_rx.recv_timeout(Duration::from_secs(5)).ok(), Some(("/new".to_string(), String::new())));
        let again = seen_rx.recv_timeout(Duration::from_secs(5)).ok();
        let told: Vec<String> = rx.try_iter().collect();
        assert_eq!(again, Some(("/ws".to_string(), "abcdefgh2345".to_string())), "joined again by its code; the link said {told:?}");
        assert!(!told.iter().any(|m| m.starts_with("Over")), "{told:?}");
        drop(link);
    }
}
