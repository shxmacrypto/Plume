//! The server spoken to in real HTTP, on 127.0.0.1: what a phone does, and what someone else on the network could do.

use super::*;
use crate::util::{random_text, url_encode};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpStream},
};

const TOKEN: &str = "TokenTokenTokenToken22";

struct Rig {
    hub: Arc<Hub>,
    port: u16,
    dir: PathBuf,
    events: Arc<Mutex<Vec<String>>>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn rig_in(dir: PathBuf) -> Rig {
    std::fs::create_dir_all(&dir).unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let ev = events.clone();
    let hub = Hub::new(TOKEN.into(), dir.join("in"), dir.join("devices.json"), move |e| ev.lock().unwrap().push(format!("{e:?}")));
    let port = hub.start(IpAddr::V4(Ipv4Addr::LOCALHOST), 0).unwrap();
    Rig { hub, port, dir, events }
}

fn rig(tag: &str) -> Rig {
    rig_in(std::env::temp_dir().join(format!("plume-drop-wire-{tag}-{}", random_text(8))))
}

struct Answer {
    status: u16,
    body: String,
}

impl Answer {
    fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap_or_default()
    }
}

fn read_answer(s: &mut TcpStream) -> Answer {
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw).to_string();
    let status = text.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    let body = text.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default();
    Answer { status, body }
}

fn connect(port: u16) -> TcpStream {
    let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
    s
}

/// One request; `auth`: (device id, key) sent in headers with the code.
fn call(port: u16, method: &str, path: &str, auth: Option<(&str, &str)>, body: &[u8]) -> Answer {
    let mut s = connect(port);
    let mut head = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n", body.len());
    if let Some((id, key)) = auth {
        head.push_str(&format!("X-Drop-Token: {TOKEN}\r\nX-Drop-Device: {id}\r\n"));
        if !key.is_empty() {
            head.push_str(&format!("X-Drop-Key: {key}\r\n"));
        }
    }
    head.push_str("\r\n");
    s.write_all(head.as_bytes()).unwrap();
    s.write_all(body).unwrap();
    read_answer(&mut s)
}

/// A phone scans the code, says hello, the person at the PC lets it in: its id and the key the PC gave it.
fn approved_phone(r: &Rig) -> (String, String) {
    let id = random_text(24);
    let a = call(r.port, "POST", "/api/hello", Some((&id, "")), br#"{"name":"Pixel 8"}"#);
    assert_eq!((a.status, a.json()["status"].as_str()), (200, Some("pending")), "{}", a.body);
    assert!(r.hub.answer(&id, true));
    let a = call(r.port, "GET", "/api/poll?since=0", Some((&id, "")), b"");
    assert_eq!((a.status, a.json()["status"].as_str()), (200, Some("allowed")), "{}", a.body);
    let key = a.json()["key"].as_str().unwrap_or("").to_string();
    (id, key)
}

fn upload(port: u16, id: &str, key: &str, name: &str, data: &[u8]) -> Answer {
    call(port, "POST", &format!("/api/upload?name={}", url_encode(name)), Some((id, key)), data)
}

#[test]
fn a_replayed_device_id_is_not_enough() {
    let r = rig("replay");
    let (id, key) = approved_phone(&r);
    let file = r.dir.join("offered.txt");
    std::fs::write(&file, b"private").unwrap();
    let offer = r.hub.offer_files(std::slice::from_ref(&file))[0].id;
    // someone who overheard a request: the code and the id, without the key
    for (method, path, body) in [
        ("GET", "/api/poll?since=0".to_string(), &b""[..]),
        ("GET", format!("/api/file/{offer}"), b""),
        ("POST", "/api/text".to_string(), br#"{"text":"to your clipboard"}"#),
        ("POST", "/api/upload?name=x.exe".to_string(), b"MZ"),
    ] {
        for wrong in ["", "WrongKeyWrongKeyWrongKeyWrongKeyWrongKey123"] {
            let a = call(r.port, method, &path, Some((&id, wrong)), body);
            assert_eq!(a.status, 403, "{method} {path} with key {wrong:?}: {}", a.body);
            assert!(!a.body.contains("private") && !a.body.contains("offered"), "{}", a.body);
        }
    }
    assert!(!r.events.lock().unwrap().iter().any(|e| e.starts_with("Text") || e.starts_with("Incoming")), "{:?}", r.events.lock().unwrap());
    // the PC gave the phone a long random key, once
    assert!(key.len() >= 40 && key.bytes().all(|b| b.is_ascii_alphanumeric()), "{key:?}");
    let a = call(r.port, "GET", "/api/poll?since=0", Some((&id, &key)), b"");
    assert_eq!(a.json()["status"], "allowed");
    assert!(a.json().get("key").is_none(), "the key is handed out only once: {}", a.body);
    // the phone itself, with its key, still gets the file
    let a = call(r.port, "GET", &format!("/api/file/{offer}"), Some((&id, &key)), b"");
    assert_eq!((a.status, a.body.as_str()), (200, "private"));
}

#[test]
fn the_code_and_the_key_never_ride_in_an_address() {
    let r = rig("query");
    let (id, key) = approved_phone(&r);
    let a = call(r.port, "GET", &format!("/api/poll?since=0&t={TOKEN}&d={id}&k={key}"), None, b"");
    assert_eq!(a.status, 401, "{}", a.body);
    // what the phone's Save button links to: a ticket good for one download, not the code or the key
    let file = r.dir.join("photo.jpg");
    std::fs::write(&file, b"jpeg").unwrap();
    let offer = r.hub.offer_files(std::slice::from_ref(&file))[0].id;
    let a = call(r.port, "GET", "/api/poll?since=0", Some((&id, &key)), b"");
    let o = &a.json()["offers"][0];
    assert_eq!(o["id"], offer);
    let ticket = o["ticket"].as_str().unwrap_or("").to_string();
    assert!(ticket.len() >= 30 && !ticket.contains(&key) && !ticket.contains(TOKEN), "{ticket:?}");
    let a = call(r.port, "GET", &format!("/api/dl/{ticket}"), None, b"");
    assert_eq!((a.status, a.body.as_str()), (200, "jpeg"));
    let a = call(r.port, "GET", &format!("/api/dl/{ticket}"), None, b"");
    assert_eq!(a.status, 404, "a ticket works once");
    let a = call(r.port, "GET", "/api/poll?since=0", Some((&id, &key)), b"");
    let fresh = a.json()["offers"][0]["ticket"].as_str().unwrap_or("").to_string();
    assert!(!fresh.is_empty() && fresh != ticket, "a new ticket for the next save");
}

#[test]
fn a_device_known_only_by_its_id_must_be_let_in_again() {
    let dir = std::env::temp_dir().join(format!("plume-drop-wire-legacy-{}", random_text(8)));
    std::fs::create_dir_all(&dir).unwrap();
    let old = "OldPhoneId0123456789abcd";
    // devices.json as the released versions wrote it: an id, a name, a date
    std::fs::write(dir.join("devices.json"), format!(r#"[{{"id":"{old}","name":"Old phone","added":1}}]"#)).unwrap();
    let (id, key) = {
        let r = rig_in(dir.clone());
        let a = call(r.port, "GET", "/api/poll?since=0", Some((old, "")), b"");
        assert_eq!((a.status, a.json()["status"].as_str()), (200, Some("unknown")), "{}", a.body);
        let a = call(r.port, "POST", "/api/text", Some((old, "")), br#"{"text":"x"}"#);
        assert_eq!(a.status, 403, "{}", a.body);
        // its hello asks the person at the PC again
        let a = call(r.port, "POST", "/api/hello", Some((old, "")), br#"{"name":"Old phone"}"#);
        assert_eq!(a.json()["status"], "pending", "{}", a.body);
        assert!(r.events.lock().unwrap().iter().any(|e| e.starts_with("Ask")));
        let out = approved_phone(&r);
        std::mem::forget(r); // keeps the folder for the next launch
        out
    };
    // the next launch: the phone let in after the change comes straight back, with its key only
    let r = rig_in(dir);
    let a = call(r.port, "GET", "/api/poll?since=0", Some((&id, &key)), b"");
    assert_eq!((a.status, a.json()["status"].as_str()), (200, Some("allowed")), "{}", a.body);
    let a = call(r.port, "POST", "/api/text", Some((&id, &key)), br#"{"text":"hello PC"}"#);
    assert_eq!(a.status, 200, "{}", a.body);
    let a = call(r.port, "POST", "/api/text", Some((&id, "")), br#"{"text":"x"}"#);
    assert_eq!(a.status, 403, "{}", a.body);
}

#[test]
fn idle_connections_do_not_lock_out_the_phone() {
    let r = rig("idle");
    let (id, key) = approved_phone(&r);
    // a transfer starts and is half way through
    let mut up = connect(r.port);
    let data = vec![7u8; 200_000];
    up.write_all(
        format!(
            "POST /api/upload?name=big.bin HTTP/1.1\r\nContent-Length: {}\r\nX-Drop-Token: {TOKEN}\r\nX-Drop-Device: {id}\r\nX-Drop-Key: {key}\r\n\r\n",
            data.len()
        )
        .as_bytes(),
    )
    .unwrap();
    up.write_all(&data[..100_000]).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    // someone without the code opens 48 connections and sends nothing
    let idle: Vec<TcpStream> = (0..48).map(|_| connect(r.port)).collect();
    std::thread::sleep(Duration::from_millis(300));
    let started = Instant::now();
    let a = call(r.port, "GET", "/api/poll?since=0", Some((&id, &key)), b"");
    assert_eq!((a.status, a.json()["status"].as_str()), (200, Some("allowed")), "{}", a.body);
    assert!(started.elapsed() < Duration::from_secs(3));
    // and 100 more: the transfer in progress goes on
    let more: Vec<TcpStream> = (0..100).map(|_| connect(r.port)).collect();
    up.write_all(&data[100_000..]).unwrap();
    let a = read_answer(&mut up);
    assert_eq!((a.status, a.json()["status"].as_str()), (200, Some("ok")), "{}", a.body);
    assert_eq!(std::fs::read(r.dir.join("in").join("big.bin")).unwrap().len(), data.len());
    drop((idle, more));
}

#[test]
fn a_head_sent_a_byte_at_a_time_is_cut_off() {
    let r = rig("slow");
    let mut s = connect(r.port);
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let started = Instant::now();
    let _ = s.write_all(b"GET /api/poll HTTP/1.1\r\n");
    let mut closed = false;
    for _ in 0..8 {
        std::thread::sleep(Duration::from_secs(2));
        if s.write_all(b"X").is_err() {
            closed = true;
            break;
        }
    }
    let mut buf = [0u8; 64];
    closed = closed || matches!(s.read(&mut buf), Ok(0) | Err(_));
    assert!(closed && started.elapsed() < Duration::from_secs(19), "{:?}", started.elapsed());
}

#[test]
fn strangers_make_room_for_a_new_connection() {
    let hub = Hub::new(TOKEN.into(), std::env::temp_dir(), std::env::temp_dir().join(format!("plume-drop-doors-{}.json", random_text(8))), |_| {});
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let mut keep = Vec::new();
    let mut pair = || {
        let c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let (s, _) = l.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
        keep.push(c);
        s
    };
    let alive = |s: &TcpStream| {
        let mut b = [0u8; 1];
        // shut down by the hub: reading ends at once; still open: the read times out
        matches!(Read::read(&mut &*s, &mut b), Err(e) if e.kind() == io::ErrorKind::WouldBlock || e.kind() == io::ErrorKind::TimedOut)
    };
    let ip = |n: u8| IpAddr::V4(Ipv4Addr::new(10, 0, 0, n));
    // one address: its ninth connection closes its first
    let first: Vec<(u64, TcpStream)> = (0..9)
        .map(|_| {
            let s = pair();
            (hub.admit(&s, ip(1)), s)
        })
        .collect();
    assert!(!alive(&first[0].1) && alive(&first[1].1) && alive(&first[8].1));
    // seven more addresses fill the strangers' share (64)
    let mut others = Vec::new();
    for n in 2..=8 {
        for _ in 0..8 {
            let s = pair();
            others.push((hub.admit(&s, ip(n)), s));
        }
    }
    assert_eq!(hub.doors().waiting.len(), 64);
    // a phone from its own address gets in; one stranger's connection gave way
    let phone = pair();
    let phone_conn = hub.admit(&phone, ip(50));
    assert_eq!(hub.doors().waiting.len(), 64);
    assert!(alive(&phone));
    // more strangers from their busy addresses: they close their own, never the phone's
    for n in 2..=8 {
        let s = pair();
        hub.admit(&s, ip(n));
        others.push((0, s));
    }
    assert!(alive(&phone));
    // once the phone showed the code, it leaves the strangers' share for good
    let c = Conn { id: phone_conn, ip: Some(ip(50)), proven: Cell::new(false) };
    assert!(hub.prove(&c));
    {
        let d = hub.doors();
        assert_eq!((d.proven, d.waiting.iter().any(|w| w.conn == phone_conn)), (1, false));
    }
    hub.leave(&c);
    assert_eq!(hub.doors().proven, 0);
}

#[test]
fn a_name_with_a_right_to_left_mark_is_cleaned_and_marked_as_from_elsewhere() {
    let r = rig("bidi");
    let (id, key) = approved_phone(&r);
    let a = upload(r.port, &id, &key, "invoice\u{202E}fdp.exe", b"MZ");
    assert_eq!(a.status, 200, "{}", a.body);
    let saved = a.json()["name"].as_str().unwrap_or("").to_string();
    assert_eq!(saved, "invoicefdp.exe");
    let path = r.dir.join("in").join(&saved);
    assert_eq!(std::fs::read(&path).unwrap(), b"MZ");
    // Windows' "downloaded from the internet" mark: SmartScreen and Office's Protected View see it
    let mut mark = path.into_os_string();
    mark.push(":Zone.Identifier");
    let zone = std::fs::read_to_string(mark).unwrap_or_default();
    assert!(zone.contains("[ZoneTransfer]") && zone.contains("ZoneId=3"), "{zone:?}");
}

#[test]
fn the_ten_thousandth_copy_of_a_name_never_overwrites_the_first() {
    let r = rig("many");
    let (id, key) = approved_phone(&r);
    let dir = r.dir.join("in");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), b"original").unwrap();
    for i in 2..10_000 {
        std::fs::write(dir.join(format!("a ({i}).txt")), b"").unwrap();
    }
    let a = upload(r.port, &id, &key, "a.txt", b"replacement");
    assert_ne!(a.status, 200, "{}", a.body);
    assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"original");
    assert!(!std::fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".part")));
}

#[test]
fn an_upload_bigger_than_the_free_space_is_refused_at_once() {
    let r = rig("space");
    let (id, key) = approved_phone(&r);
    let mut s = connect(r.port);
    // a petabyte announced, ten bytes sent: the answer comes without waiting for the rest
    s.write_all(format!("POST /api/upload?name=huge.bin HTTP/1.1\r\nContent-Length: 1125899906842624\r\nX-Drop-Token: {TOKEN}\r\nX-Drop-Device: {id}\r\nX-Drop-Key: {key}\r\n\r\n0123456789").as_bytes()).unwrap();
    let a = read_answer(&mut s);
    assert_eq!((a.status, a.json()["status"].as_str()), (413, Some("space")), "{}", a.body);
    std::thread::sleep(Duration::from_millis(200));
    let left: Vec<String> =
        std::fs::read_dir(r.dir.join("in")).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default();
    assert!(left.is_empty(), "{left:?}");
}
