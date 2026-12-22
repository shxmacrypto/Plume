//! The link to the relay: a WebSocket kept open while Plume Viewer runs, so that viewers can find this PC by its ID.
//! It reconnects by itself (network change, sleep). Only small JSON messages go through it: the screen does not.

use serde_json::{Value, json};
use std::{
    cell::RefCell,
    io::{self, ErrorKind, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    rc::Rc,
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    time::{Duration, Instant},
};
use tungstenite::{HandshakeError, Message, WebSocket, client::IntoClientRequest};

/// What the relay says when an ID is held with another key (worker.js). A 403 without these words comes from
/// something in between (a hotel's sign-in page, a company's filter): this PC keeps its ID and tries again.
const TAKEN: &str = "this ID belongs to another PC";
/// Reaching the relay, then each step of the greeting: past this, it is another try.
const CONNECT: Duration = Duration::from_secs(8);
const GREETING: Duration = Duration::from_secs(15);

#[derive(Debug, Clone)]
pub enum FromRelay {
    Online,
    /// Not linked (no internet, relay down…). The text says why, for the logs.
    Offline(String),
    /// Another PC owns this ID (the relay refused our token): we need a new ID.
    Taken,
    Join(String),
    Gone(String),
    /// A viewer's message: its tag on the relay, where it comes from (its address as the relay counts it, "" if
    /// the relay does not say), the message.
    Msg(String, String, Value),
}

/// Sends to the relay; cloneable, usable from any thread.
#[derive(Clone)]
pub struct Relay {
    tx: Sender<String>,
}

impl Relay {
    pub fn send(&self, to: &str, m: Value, close: bool) {
        let _ = self.tx.send(json!({ "to": to, "m": m, "close": close }).to_string());
    }
    /// Sends to a viewer that proved its secret, and asks the relay to give it its TURN servers first (when it has
    /// a TURN key).
    pub fn send_ice(&self, to: &str, m: Value) {
        let _ = self.tx.send(json!({ "to": to, "m": m, "close": false, "ice": true }).to_string());
    }
    /// Stops the link (the thread ends at its next turn).
    pub fn stop(&self) {
        let _ = self.tx.send(String::new());
    }
}

/// The connection to the relay. Shared, to read the rest of a refusal after the WebSocket greeting gave up on it.
#[derive(Clone)]
struct Wire(Rc<RefCell<Stream>>);

enum Stream {
    Plain(TcpStream),
    Tls(Box<native_tls::TlsStream<TcpStream>>),
}

impl Wire {
    fn set_read_timeout(&self, d: Duration) {
        let _ = match &*self.0.borrow() {
            Stream::Plain(s) => s.set_read_timeout(Some(d)),
            Stream::Tls(s) => s.get_ref().set_read_timeout(Some(d)),
        };
    }
}

impl Read for Wire {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match &mut *self.0.borrow_mut() {
            Stream::Plain(s) => s.read(buf),
            Stream::Tls(s) => s.read(buf),
        }
    }
}

impl Write for Wire {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match &mut *self.0.borrow_mut() {
            Stream::Plain(s) => s.write(buf),
            Stream::Tls(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match &mut *self.0.borrow_mut() {
            Stream::Plain(s) => s.flush(),
            Stream::Tls(s) => s.flush(),
        }
    }
}

type Ws = WebSocket<Wire>;

enum Refusal {
    Taken,
    Other(String),
}

impl<E: std::fmt::Display> From<E> for Refusal {
    fn from(e: E) -> Refusal {
        Refusal::Other(e.to_string())
    }
}

/// Opens the WebSocket. Every step has a limit: a network that accepts the connection and then says nothing (a hotel's
/// page, a cut right after waking up) must not hold this thread, or the PC could not be reached until the next start.
fn open(url: &str) -> Result<Ws, Refusal> {
    let req = url.into_client_request()?;
    let tls = req.uri().scheme_str() == Some("wss");
    let host = req.uri().host().unwrap_or("").trim_matches(['[', ']']).to_string();
    let port = req.uri().port_u16().unwrap_or(if tls { 443 } else { 80 });
    let mut last = Refusal::Other("no address".into());
    let mut tcp = None;
    for a in (host.as_str(), port).to_socket_addrs()?.take(4) {
        match TcpStream::connect_timeout(&a, CONNECT) {
            Ok(s) => {
                tcp = Some(s);
                break;
            }
            Err(e) => last = e.into(),
        }
    }
    let Some(tcp) = tcp else { return Err(last) };
    let _ = tcp.set_nodelay(true);
    tcp.set_read_timeout(Some(GREETING))?;
    tcp.set_write_timeout(Some(GREETING))?;
    let stream = if tls {
        match native_tls::TlsConnector::new()?.connect(&host, tcp) {
            Ok(s) => Stream::Tls(Box::new(s)),
            Err(native_tls::HandshakeError::Failure(e)) => return Err(e.into()),
            Err(native_tls::HandshakeError::WouldBlock(_)) => return Err("no answer from the relay".into()),
        }
    } else {
        Stream::Plain(tcp)
    };
    let wire = Wire(Rc::new(RefCell::new(stream)));
    match tungstenite::client(req, wire.clone()) {
        Ok((ws, _)) => Ok(ws),
        Err(HandshakeError::Interrupted(_)) => Err("no answer from the relay".into()),
        Err(HandshakeError::Failure(tungstenite::Error::Http(r))) if r.status() == 403 => {
            let mut body = r.into_body().unwrap_or_default();
            if is_taken(wire, &mut body) { Err(Refusal::Taken) } else { Err("refused on the way (403)".into()) }
        }
        Err(HandshakeError::Failure(e)) => Err(e.into()),
    }
}

/// Whether a 403 is the relay's own: `body` is what came with its header, the rest is still in the connection.
fn is_taken(mut wire: Wire, body: &mut Vec<u8>) -> bool {
    wire.set_read_timeout(Duration::from_secs(2));
    let has = |b: &[u8]| b.windows(TAKEN.len()).any(|w| w == TAKEN.as_bytes());
    let mut buf = [0u8; 1024];
    while !has(body) && body.len() < 4096 {
        match wire.read(&mut buf) {
            Ok(n) if n > 0 => body.extend_from_slice(&buf[..n]),
            _ => break,
        }
    }
    has(body)
}

/// `base`: https://… or http://… (local tests). `after`: how long to wait before the first try. `on` is called on the
/// relay thread.
pub fn start(base: &str, id: &str, token: &str, after: Duration, on: impl Fn(FromRelay) + Send + 'static) -> Relay {
    let url = format!("{}/ws/host?id={id}&token={token}", base.replacen("https://", "wss://", 1).replacen("http://", "ws://", 1));
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::Builder::new().name("relay".into()).spawn(move || run(url, rx, after, on)).expect("relay thread");
    Relay { tx }
}

fn run(url: String, rx: Receiver<String>, after: Duration, on: impl Fn(FromRelay)) {
    let mut wait = after;
    loop {
        // wait before trying (again), but stop at once if asked
        if !wait.is_zero() {
            match rx.recv_timeout(wait) {
                Ok(s) if s.is_empty() => return,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                _ => {}
            }
        }
        wait = (wait * 2).clamp(Duration::from_secs(1), Duration::from_secs(30));
        // drop what was queued while offline (those viewers are gone), and stop if asked
        loop {
            match rx.try_recv() {
                Ok(s) if s.is_empty() => return,
                Ok(_) => {}
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        match open(&url) {
            Ok(ws) => {
                on(FromRelay::Online);
                let since = Instant::now();
                match session(ws, &rx, &on) {
                    Ok(()) => return,
                    Err(e) => on(FromRelay::Offline(e)),
                }
                // (a link that breaks as soon as it is made is not tried again every second)
                if since.elapsed() > Duration::from_secs(30) {
                    wait = Duration::from_secs(1);
                }
            }
            Err(Refusal::Taken) => {
                on(FromRelay::Taken);
                return;
            }
            Err(Refusal::Other(e)) => on(FromRelay::Offline(e)),
        }
    }
}

/// One connection. Ok: asked to stop. Err: the link broke.
fn session(mut ws: Ws, rx: &Receiver<String>, on: &impl Fn(FromRelay)) -> Result<(), String> {
    ws.get_ref().set_read_timeout(Duration::from_millis(150));
    let mut last_ping = Instant::now();
    let mut last_heard = Instant::now();
    loop {
        // what the app wants to send
        loop {
            match rx.try_recv() {
                Ok(s) if s.is_empty() => {
                    let _ = ws.close(None);
                    let _ = ws.flush();
                    return Ok(());
                }
                Ok(s) => ws.send(Message::text(s)).map_err(|e| e.to_string())?,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        if last_ping.elapsed() > Duration::from_secs(30) {
            ws.send(Message::text(r#"{"t":"ping"}"#)).map_err(|e| e.to_string())?;
            last_ping = Instant::now();
        }
        if last_heard.elapsed() > Duration::from_secs(75) {
            return Err("no answer from the relay".into());
        }
        match ws.read() {
            Ok(Message::Text(t)) => {
                last_heard = Instant::now();
                let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else { continue };
                match v["t"].as_str() {
                    Some("pong") => {}
                    Some("join") => {
                        // the relay's ICE servers, when it has a TURN key (none: our own STUN server)
                        crate::rtc::use_ice(&v["ice"]);
                        on(FromRelay::Join(v["from"].as_str().unwrap_or("").into()))
                    }
                    Some("gone") => on(FromRelay::Gone(v["from"].as_str().unwrap_or("").into())),
                    _ => {
                        if let Some(from) = v["from"].as_str() {
                            on(FromRelay::Msg(from.into(), v["src"].as_str().unwrap_or("").into(), v["m"].clone()));
                        }
                    }
                }
            }
            Ok(Message::Close(_)) => return Err("closed by the relay".into()),
            Ok(_) => last_heard = Instant::now(),
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, thread};

    /// A relay played by the test: what it answers to each connection, in turn (None: it stays silent).
    fn fake(answers: Vec<Option<Vec<&'static str>>>) -> (String, thread::JoinHandle<usize>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let t = thread::spawn(move || {
            let mut open = Vec::new();
            for a in answers {
                let (mut s, _) = l.accept().unwrap();
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                for part in a.into_iter().flatten() {
                    let _ = s.write_all(part.as_bytes());
                    let _ = s.flush();
                    // (the words of a refusal may come after its header)
                    thread::sleep(Duration::from_millis(120));
                }
                open.push(s);
            }
            open.len()
        });
        (base, t)
    }

    fn heard(base: &str) -> (Relay, Receiver<FromRelay>) {
        let (tx, rx) = mpsc::channel();
        let r = start(base, "123456789", &"a".repeat(48), Duration::ZERO, move |e| {
            let _ = tx.send(e);
        });
        (r, rx)
    }

    #[test]
    fn a_403_from_something_in_between_keeps_the_id() {
        let page = "HTTP/1.1 403 Forbidden\r\nContent-Type: text/html\r\nContent-Length: 26\r\n\r\n<h1>Sign in to go on</h1>\n";
        let (base, t) = fake(vec![Some(vec![page]), Some(vec![page])]);
        let (relay, rx) = heard(&base);
        for _ in 0..2 {
            let e = rx.recv_timeout(Duration::from_secs(10)).unwrap();
            assert!(matches!(&e, FromRelay::Offline(w) if w.contains("403")), "{e:?}");
        }
        relay.stop();
        assert_eq!(t.join().unwrap(), 2, "and it tries again");
    }

    #[test]
    fn the_relays_own_403_asks_for_a_new_id() {
        let head = "HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain\r\nContent-Length: 29\r\n\r\n";
        for parts in [vec![head, TAKEN], vec!["HTTP/1.1 403 Forbidden\r\nContent-Length: 29\r\n\r\nthis ID belongs to another PC"]] {
            let (base, t) = fake(vec![Some(parts)]);
            let (_relay, rx) = heard(&base);
            assert!(matches!(rx.recv_timeout(Duration::from_secs(10)), Ok(FromRelay::Taken)));
            t.join().unwrap();
        }
    }

    #[test]
    fn a_silent_network_is_given_up_and_tried_again() {
        let (base, t) = fake(vec![None, None]);
        let begin = Instant::now();
        let (relay, rx) = heard(&base);
        let e = rx.recv_timeout(Duration::from_secs(25)).expect("it does not wait for ever");
        assert!(matches!(e, FromRelay::Offline(_)), "{e:?}");
        assert!(begin.elapsed() < Duration::from_secs(20));
        assert_eq!(t.join().unwrap(), 2, "and it tries again");
        relay.stop();
    }
}
