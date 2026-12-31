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

/// Until `ok` (a PC that compiles something else at the same time is slow).
fn wait_for(what: &str, ok: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !ok() {
        assert!(Instant::now() < end, "waited in vain: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Until the PC takes a file in.
fn wait_incoming(r: &Rig) {
    wait_for("the upload begins", || count(r, "Incoming") > 0);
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
    call_within(port, method, path, auth, body, Duration::from_secs(8))
}

/// The same, waiting up to `wait` for the answer.
fn call_within(port: u16, method: &str, path: &str, auth: Option<(&str, &str)>, body: &[u8], wait: Duration) -> Answer {
    let mut s = connect(port);
    s.set_read_timeout(Some(wait)).unwrap();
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
    wait_incoming(&r);
    // someone without the code opens 48 connections and sends nothing
    let idle: Vec<TcpStream> = (0..48).map(|_| connect(r.port)).collect();
    std::thread::sleep(Duration::from_millis(300));
    let started = Instant::now();
    let a = call(r.port, "GET", "/api/poll?since=0", Some((&id, &key)), b"");
    assert_eq!((a.status, a.json()["status"].as_str()), (200, Some("allowed")), "{}", a.body);
    // (an idle connection is closed after 10 s: the phone does not wait for that)
    assert!(started.elapsed() < Duration::from_secs(8));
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
    let c = Conn { id: phone_conn, ip: Some(ip(50)), proven: Cell::new(false), stream: None };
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
    // 10 000 names tried one by one can take longer than a usual answer on a busy PC: the answer is waited for (with
    // the usual 8 s, a late answer read as "no answer" passed the next line without checking anything)
    let a = call_within(r.port, "POST", "/api/upload?name=a.txt", Some((&id, &key)), b"replacement", Duration::from_secs(300));
    assert_ne!(a.status, 200, "{}", a.body);
    assert_eq!((a.status, a.json()["status"].as_str()), (500, Some("save")), "{}", a.body);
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

#[test]
fn a_folder_arrives_as_one_zip_with_its_paths() {
    let r = rig("folder");
    let (id, key) = approved_phone(&r);
    let root = r.dir.join("Trip");
    std::fs::create_dir_all(root.join("day 2")).unwrap();
    std::fs::write(root.join("IMG_1.jpg"), b"first day").unwrap();
    std::fs::write(root.join("day 2").join("IMG_1.jpg"), b"second day").unwrap();
    let tree = zip::walk(&root).unwrap();
    let offer = r.hub.offer_folder(&root, &tree);
    let a = call(r.port, "GET", "/api/poll?since=0", Some((&id, &key)), b"");
    let o = &a.json()["offers"][0];
    assert_eq!((o["id"].as_u64(), o["name"].as_str(), o["kind"].as_str()), (Some(offer.id), Some("Trip.zip"), Some("file")), "{}", a.body);
    assert_eq!((o["size"].as_u64(), o["image"].as_bool()), (Some(tree.len()), Some(false)));
    // the Save button's ticket, then the device's key: the same ZIP, its paths kept
    let mut s = connect(r.port);
    s.write_all(format!("GET /api/dl/{} HTTP/1.1\r\n\r\n", o["ticket"].as_str().unwrap()).as_bytes()).unwrap();
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let at = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let head = String::from_utf8_lossy(&raw[..at]).to_string();
    assert!(head.starts_with("HTTP/1.1 200") && head.contains("Content-Type: application/zip"), "{head}");
    assert!(head.contains(&format!("Content-Length: {}\r\n", raw.len() - at)) && head.contains("filename=\"Trip.zip\""), "{head}");
    let items = zip::tests::unzip(&raw[at..]);
    let got: Vec<(&str, &[u8])> = items.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    assert_eq!(got, [("Trip/", &b""[..]), ("Trip/IMG_1.jpg", b"first day"), ("Trip/day 2/", b""), ("Trip/day 2/IMG_1.jpg", b"second day")]);
    let a = call(r.port, "GET", &format!("/api/file/{}", offer.id), Some((&id, &key)), b"");
    assert_eq!(a.status, 200);
    assert!(r.events.lock().unwrap().iter().any(|e| e.starts_with(&format!("Saved {{ offer: {}, ", offer.id)) && e.contains("done: true")));
    // without the key: nothing of it
    let a = call(r.port, "GET", &format!("/api/file/{}", offer.id), Some((&id, "")), b"");
    assert_eq!(a.status, 403);
    // the folder gone: the download says so before sending anything
    std::fs::remove_dir_all(&root).unwrap();
    let a = call(r.port, "GET", &format!("/api/file/{}", offer.id), Some((&id, &key)), b"");
    assert_eq!((a.status, a.json()["status"].as_str()), (404, Some("gone")));
}

#[test]
fn someone_with_the_code_cannot_fill_the_pc_with_requests() {
    let r = rig("asks");
    let (id, key) = approved_phone(&r);
    // the same address, a new device id each time: only the first few are put to the person at the PC
    let mut statuses = Vec::new();
    for _ in 0..40 {
        let a = call(r.port, "POST", "/api/hello", Some((&random_text(24), "")), br#"{"name":"Fake"}"#);
        statuses.push((a.status, a.json()["status"].as_str().unwrap_or("").to_string()));
    }
    let pending = statuses.iter().filter(|s| *s == &(200, "pending".to_string())).count();
    let busy = statuses.iter().filter(|s| *s == &(429, "busy".to_string())).count();
    assert_eq!((pending, busy), (ASKS_PER_ADDRESS, 40 - ASKS_PER_ADDRESS), "{statuses:?}");
    let asks = r.events.lock().unwrap().iter().filter(|e| e.starts_with("Ask {")).count();
    assert_eq!(asks, 1 + ASKS_PER_ADDRESS);
    // the phone let in before still comes in, and works
    let a = call(r.port, "POST", "/api/hello", Some((&id, &key)), br#"{"name":"Pixel 8"}"#);
    assert_eq!((a.status, a.json()["status"].as_str()), (200, Some("allowed")), "{}", a.body);
    // once the PC has answered one of them, a new device may ask again
    let waiting: Vec<String> = r.hub.devices().into_iter().filter(|d| d.state == DevState::Pending).map(|d| d.id).collect();
    assert_eq!(waiting.len(), ASKS_PER_ADDRESS);
    assert!(r.hub.answer(&waiting[0], false));
    let a = call(r.port, "POST", "/api/hello", Some((&random_text(24), "")), br#"{"name":"Mine"}"#);
    assert_eq!((a.status, a.json()["status"].as_str()), (200, Some("pending")), "{}", a.body);
}

#[test]
fn a_file_already_named_like_a_transfer_in_progress_is_left_alone() {
    let r = rig("part");
    let (id, key) = approved_phone(&r);
    let inbox = r.dir.join("in");
    std::fs::create_dir_all(&inbox).unwrap();
    for n in 0..=20 {
        std::fs::write(inbox.join(format!(".plumedrop-{n}.part")), b"mine").unwrap();
    }
    let a = upload(r.port, &id, &key, "photo.jpg", b"new picture");
    assert_eq!((a.status, a.json()["name"].as_str()), (200, Some("photo.jpg")), "{}", a.body);
    assert_eq!(std::fs::read(inbox.join("photo.jpg")).unwrap(), b"new picture");
    for n in 0..=20 {
        assert_eq!(std::fs::read(inbox.join(format!(".plumedrop-{n}.part"))).ok().as_deref(), Some(&b"mine"[..]), "{n}");
    }
    let parts = std::fs::read_dir(&inbox).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".part")).count();
    assert_eq!(parts, 21);
}

/// The ids the phone sees under "From the PC".
fn listed(r: &Rig, id: &str, key: &str) -> Vec<u64> {
    let a = call(r.port, "GET", "/api/poll?since=0", Some((id, key)), b"");
    a.json()["offers"].as_array().map(|l| l.iter().filter_map(|o| o["id"].as_u64()).collect()).unwrap_or_default()
}

#[test]
fn every_file_said_offered_is_on_the_phones_list() {
    let r = rig("many");
    let (id, key) = approved_phone(&r);
    let paths: Vec<PathBuf> = (0..OFFERS_MAX + 10)
        .map(|n| {
            let p = r.dir.join(format!("f{n:03}.txt"));
            std::fs::write(&p, b"x").unwrap();
            p
        })
        .collect();
    // the window writes one line "Offered" for each offer it gets back
    let told = r.hub.offer_files(&paths);
    let on_phone = listed(&r, &id, &key);
    let missing: Vec<&str> = told.iter().filter(|o| !on_phone.contains(&o.id)).map(|o| o.name.as_str()).collect();
    assert!(missing.is_empty(), "said offered, not on the phone: {missing:?}");
    // the first ones of the drop, as many as fit
    let names: Vec<&str> = told.iter().map(|o| o.name.as_str()).collect();
    let want: Vec<String> = (0..OFFERS_MAX).map(|n| format!("f{n:03}.txt")).collect();
    assert_eq!(names, want);
}

/// A transfer's file as a crash leaves it: `age` old.
fn left(inbox: &Path, name: &str, age: Duration) {
    let p = inbox.join(name);
    std::fs::write(&p, b"half a photo").unwrap();
    let f = File::options().write(true).open(&p).unwrap();
    f.set_modified(std::time::SystemTime::now() - age).unwrap();
}

#[test]
fn transfers_left_by_a_crash_are_removed_at_start_and_nothing_else() {
    let dir = std::env::temp_dir().join(format!("plume-drop-wire-stale-{}", random_text(8)));
    let inbox = dir.join("in");
    std::fs::create_dir_all(&inbox).unwrap();
    let days = Duration::from_secs(3 * 24 * 3600);
    let stale = [".plumedrop-1-AbCd1234.part", ".plumedrop-18446744073709551615-zzzzzzzz.part", ".plumedrop-42-00000000.part"];
    for n in stale {
        left(&inbox, n, days);
    }
    // not exactly the name of a transfer: someone else's
    let others = [
        ".plumedrop-7.part",
        ".plumedrop-7-AbC1234.part",
        ".plumedrop-7-AbCd12345.part",
        ".plumedrop--AbCd1234.part",
        ".plumedrop-x-AbCd1234.part",
        ".plumedrop-7-AbCd_234.part",
        ".plumedrop-7-AbCd1234.part.jpg",
        ".plumedrop-7-AbCd1234.PART",
        "plumedrop-7-AbCd1234.part",
        "x.plumedrop-7-AbCd1234.part",
        ".plumedrop-123456789012345678901-AbCd1234.part",
        "photo.jpg",
    ];
    for n in others {
        left(&inbox, n, days);
    }
    // the right name, but recent: perhaps a transfer of a Plume Drop running now
    let recent = [(".plumedrop-2-AbCd1234.part", Duration::ZERO), (".plumedrop-3-AbCd1234.part", Duration::from_secs(3600))];
    for (n, age) in recent {
        left(&inbox, n, age);
    }
    // a folder of that name is not a transfer
    std::fs::create_dir(inbox.join(".plumedrop-4-AbCd1234.part")).unwrap();
    let _r = rig_in(dir);
    let there = |n: &str| inbox.join(n).exists();
    // (the start does not wait for the folder)
    wait_for("the cleaning", || !stale.iter().any(|n| there(n)));
    clean_parts(&inbox);
    let gone: Vec<&str> = stale.iter().copied().filter(|n| there(n)).collect();
    assert!(gone.is_empty(), "left by a crash and still there: {gone:?}");
    for n in others.iter().copied().chain(recent.map(|(n, _)| n)) {
        assert_eq!(std::fs::read(inbox.join(n)).ok().as_deref(), Some(&b"half a photo"[..]), "{n}");
    }
    assert!(inbox.join(".plumedrop-4-AbCd1234.part").is_dir());
}

#[test]
fn a_transfer_in_progress_is_never_removed_even_when_its_file_looks_old() {
    let r = rig("live");
    let (id, key) = approved_phone(&r);
    let inbox = r.dir.join("in");
    let mut s = connect(r.port);
    s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let head = format!(
        "POST /api/upload?name=late.jpg HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 100\r\nX-Drop-Token: {TOKEN}\r\nX-Drop-Device: {id}\r\nX-Drop-Key: {key}\r\n\r\n"
    );
    s.write_all(head.as_bytes()).unwrap();
    s.write_all(&[b'a'; 40]).unwrap();
    let part = (0..200)
        .find_map(|_| {
            std::thread::sleep(Duration::from_millis(25));
            std::fs::read_dir(&inbox).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "part"))
        })
        .expect("the transfer's file");
    // its date says three days (a slow phone, a clock put right)
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_WRITE_ATTRIBUTES only; sharing everything
        let f = File::options().access_mode(0x100).share_mode(7).open(&part).unwrap();
        f.set_modified(std::time::SystemTime::now() - Duration::from_secs(3 * 24 * 3600)).unwrap();
    }
    // a second Plume Drop starts on the same folder (two test builds can run side by side)
    let _other = Hub::new(TOKEN.into(), inbox.clone(), r.dir.join("devices2.json"), |_| {});
    clean_parts(&inbox);
    assert!(part.exists(), "the transfer's file was removed");
    s.write_all(&[b'b'; 60]).unwrap();
    let a = read_answer(&mut s);
    assert_eq!((a.status, a.json()["name"].as_str()), (200, Some("late.jpg")), "{}", a.body);
    let mut want = vec![b'a'; 40];
    want.extend([b'b'; 60]);
    assert_eq!(std::fs::read(inbox.join("late.jpg")).unwrap(), want);
}

/// A received file is written whole to the disk before it takes its name (read from the code: a flush cannot be
/// watched from a test).
#[test]
fn a_received_file_reaches_the_disk_before_it_takes_its_name() {
    let src = include_str!("hub.rs");
    let body = &src[src.find("    fn receive(").unwrap()..];
    let body = &body[..body.find("\n    }\n").unwrap()];
    let sync = body.find(".sync_all()").expect("the file is flushed with sync_all");
    assert!(sync < body.find("claim_name(").unwrap() && sync < body.find("rename(tmp").unwrap());
}

/// A phone's file named like a transfer of this app is saved under another name: the cleaning at start never takes it.
#[test]
fn a_file_named_like_a_transfer_is_saved_under_another_name() {
    let r = rig("partname");
    let (id, key) = approved_phone(&r);
    let a = upload(r.port, &id, &key, ".plumedrop-5-ABCDEFGH.part", b"mine");
    assert_eq!((a.status, a.json()["name"].as_str()), (200, Some("_.plumedrop-5-ABCDEFGH.part")), "{}", a.body);
    let saved = r.dir.join("in").join("_.plumedrop-5-ABCDEFGH.part");
    let f = File::options().write(true).open(&saved).unwrap();
    f.set_modified(std::time::SystemTime::now() - Duration::from_secs(48 * 3600)).unwrap();
    drop(f);
    clean_parts(&r.dir.join("in"));
    assert_eq!(std::fs::read(&saved).unwrap(), b"mine");
}

/// A phone that sends nothing more (its screen went dark) is stopped by Disconnect all the same, not a minute later when
/// its connection gives up.
#[test]
fn disconnect_stops_a_file_that_has_stalled() {
    let r = rig("stall");
    let (id, key) = approved_phone(&r);
    let mut up = connect(r.port);
    write!(up, "POST /api/upload?name=up.bin&up={}&at=0&size=5000000 HTTP/1.1\r\nHost: x\r\nContent-Length: 5000000\r\nX-Drop-Token: {TOKEN}\r\nX-Drop-Device: {id}\r\nX-Drop-Key: {key}\r\n\r\n", "a".repeat(32)).unwrap();
    up.write_all(&vec![1u8; 1 << 20]).unwrap();
    wait_incoming(&r);
    let inbox = r.dir.join("in");
    wait_for("the beginning of the file", || std::fs::read_dir(&inbox).is_ok_and(|d| d.count() == 1));
    r.hub.revoke(&id);
    wait_for("nothing of it stays", || std::fs::read_dir(&inbox).is_ok_and(|d| d.count() == 0));
}

/// Disconnect: the key stops working at once, uploads and downloads in progress with it stop, its Save links die;
/// the same phone can ask again and, let in, gets a new key.
#[test]
fn disconnect_cancels_the_key_and_what_it_was_doing() {
    let r = rig("revoke");
    let (id, key) = approved_phone(&r);
    // a download in progress
    let big = r.dir.join("big.bin");
    let size = 48 * 1024 * 1024;
    std::fs::write(&big, vec![7u8; size]).unwrap();
    let offer = r.hub.offer_files(std::slice::from_ref(&big)).remove(0);
    let mut down = connect(r.port);
    write!(down, "GET /api/file/{} HTTP/1.1\r\nHost: x\r\nX-Drop-Token: {TOKEN}\r\nX-Drop-Device: {id}\r\nX-Drop-Key: {key}\r\n\r\n", offer.id).unwrap();
    let mut first = vec![0u8; 64 * 1024];
    down.read_exact(&mut first).unwrap();
    // an upload in progress
    let mut up = connect(r.port);
    write!(up, "POST /api/upload?name=up.bin HTTP/1.1\r\nHost: x\r\nContent-Length: 50000000\r\nX-Drop-Token: {TOKEN}\r\nX-Drop-Device: {id}\r\nX-Drop-Key: {key}\r\n\r\n").unwrap();
    up.write_all(&vec![1u8; 1 << 20]).unwrap();
    wait_incoming(&r);
    r.hub.revoke(&id);
    std::thread::sleep(Duration::from_millis(300));
    // the upload stops: nothing is saved
    for _ in 0..20 {
        if up.write_all(&vec![1u8; 1 << 20]).is_err() {
            break;
        }
    }
    let a = read_answer(&mut up);
    assert!(a.status == 0 || a.json()["status"] == "cut", "{} {}", a.status, a.body);
    let saved: Vec<_> = std::fs::read_dir(r.dir.join("in")).unwrap().flatten().map(|e| e.file_name()).collect();
    assert!(saved.is_empty(), "{saved:?}");
    // the download stops short
    let mut rest = Vec::new();
    let _ = down.read_to_end(&mut rest);
    assert!(first.len() + rest.len() < size, "the whole file went through");
    // the old key no longer opens anything; the page only hears it was disconnected
    let a = upload(r.port, &id, &key, "x.txt", b"x");
    assert_eq!(a.status, 403, "{}", a.body);
    let a = call(r.port, "GET", "/api/poll?since=0", Some((&id, &key)), b"");
    assert_eq!((a.status, a.json()["status"].as_str()), (200, Some("revoked")), "{}", a.body);
    assert!(a.json()["offers"].as_array().is_none_or(|o| o.is_empty()));
    // asked again (the page dropped its key), let in: a new key, and the old one is refused
    r.hub.lock().devices.get_mut(&id).unwrap().asked -= Duration::from_secs(5);
    let a = call(r.port, "POST", "/api/hello", Some((&id, "")), br#"{"name":"Pixel 8","retry":true}"#);
    assert_eq!((a.status, a.json()["status"].as_str()), (200, Some("pending")), "{}", a.body);
    assert!(r.hub.answer(&id, true));
    let a = call(r.port, "GET", "/api/poll?since=0", Some((&id, "")), b"");
    let new = a.json()["key"].as_str().unwrap_or("").to_string();
    assert!(new.len() == KEY_LEN && new != key, "{}", a.body);
    assert_eq!(upload(r.port, &id, &key, "x.txt", b"x").status, 403);
    assert_eq!(upload(r.port, &id, &new, "x.txt", b"x").status, 200);
}

/// Sends `data` as the bytes from `at` on of the sending `up`, `cut` bytes of it only (then the phone vanishes).
fn send_part(r: &Rig, who: (&str, &str), name: &str, up: &str, at: usize, data: &[u8], cut: Option<usize>) -> Answer {
    let (id, key) = who;
    let rest = &data[at..];
    let mut s = connect(r.port);
    write!(
        s,
        "POST /api/upload?name={name}&up={up}&at={at}&size={} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\nX-Drop-Token: {TOKEN}\r\nX-Drop-Device: {id}\r\nX-Drop-Key: {key}\r\n\r\n",
        data.len(),
        rest.len()
    )
    .unwrap();
    s.write_all(&rest[..cut.unwrap_or(rest.len())]).unwrap();
    if cut.is_some() {
        let _ = s.shutdown(Shutdown::Write);
    }
    read_answer(&mut s)
}

/// Where the PC says the sending `up` stopped.
fn stopped_at(r: &Rig, (id, key): (&str, &str), up: &str) -> serde_json::Value {
    call(r.port, "GET", &format!("/api/upload?up={up}"), Some((id, key)), b"").json()
}

fn inbox(r: &Rig) -> Vec<String> {
    let mut l: Vec<String> =
        std::fs::read_dir(r.dir.join("in")).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default();
    l.sort();
    l
}

fn count(r: &Rig, what: &str) -> usize {
    r.events.lock().unwrap().iter().filter(|e| e.starts_with(what)).count()
}

const UP: &str = "0123456789abcdef0123456789abcdef";

#[test]
fn an_upload_cut_half_way_goes_on_from_there() {
    let r = rig("resume");
    let (id, key) = approved_phone(&r);
    let who = (id.as_str(), key.as_str());
    let data: Vec<u8> = (0..900_000u32).map(|n| (n % 251) as u8).collect();
    assert_eq!(stopped_at(&r, who, UP), json!({ "status": "from", "at": 0 }));
    let a = send_part(&r, who, "film.mp4", UP, 0, &data, Some(400_000));
    assert_eq!((a.status, a.json()["status"].as_str()), (400, Some("cut")), "{}", a.body);
    assert_eq!(stopped_at(&r, who, UP)["at"], 400_000);
    assert_eq!((count(&r, "Incoming"), count(&r, "Waiting"), count(&r, "Failed")), (1, 1, 0));
    // nothing under the file's own name yet, and nobody can remove what came
    let left = inbox(&r);
    assert!(left.len() == 1 && is_part_name(&left[0]), "{left:?}");
    assert!(std::fs::remove_file(r.dir.join("in").join(&left[0])).is_err());
    // the phone is wrong about where it stopped: told, nothing written
    let a = send_part(&r, who, "film.mp4", UP, 300_000, &data, None);
    assert_eq!((a.status, a.json()["at"].as_u64()), (409, Some(400_000)), "{}", a.body);
    // cut a second time, then to the end
    send_part(&r, who, "film.mp4", UP, 400_000, &data, Some(100_000));
    assert_eq!(stopped_at(&r, who, UP)["at"], 500_000);
    let a = send_part(&r, who, "film.mp4", UP, 500_000, &data, None);
    assert_eq!((a.status, a.json()["name"].as_str()), (200, Some("film.mp4")), "{}", a.body);
    assert_eq!(std::fs::read(r.dir.join("in").join("film.mp4")).unwrap(), data);
    assert_eq!(inbox(&r), ["film.mp4"]);
    // one line in the window from beginning to end
    assert_eq!((count(&r, "Incoming"), count(&r, "Received"), count(&r, "Failed")), (1, 1, 0));
    // the answer got lost: the phone asks and learns it is done; sent again, it is not saved twice
    assert_eq!(stopped_at(&r, who, UP), json!({ "status": "ok", "name": "film.mp4" }));
    assert_eq!(send_part(&r, who, "film.mp4", UP, 0, &data, None).status, 200);
    assert_eq!(inbox(&r), ["film.mp4"]);
    assert_eq!(r.hub.lock().incoming, 0);
}

/// The phone changes network: the PC still waits on the old connection when the phone comes back by a new one.
#[test]
fn a_phone_that_comes_back_does_not_wait_for_its_old_connection() {
    let r = rig("takeover");
    let (id, key) = approved_phone(&r);
    let who = (id.as_str(), key.as_str());
    let data = vec![5u8; 300_000];
    let mut old = connect(r.port);
    write!(old, "POST /api/upload?name=a.bin&up={UP}&at=0&size=300000 HTTP/1.1\r\nContent-Length: 300000\r\nX-Drop-Token: {TOKEN}\r\nX-Drop-Device: {id}\r\nX-Drop-Key: {key}\r\n\r\n").unwrap();
    old.write_all(&data[..100_000]).unwrap();
    wait_incoming(&r);
    std::thread::sleep(Duration::from_millis(400));
    // (the old connection still reads: where it stopped is known only once it is closed. Left alone, it waits 60 s)
    let at = stopped_at(&r, who, UP)["at"].as_u64().unwrap() as usize;
    assert!(at > 0 && at <= 100_000, "{at}");
    assert_eq!(send_part(&r, who, "a.bin", UP, at, &data, None).status, 200);
    assert_eq!(std::fs::read(r.dir.join("in").join("a.bin")).unwrap(), data);
}

#[test]
fn what_waits_for_a_phone_is_its_own_and_goes_when_it_is_cancelled_or_forgotten() {
    let r = rig("halves");
    let (id, key) = approved_phone(&r);
    let who = (id.as_str(), key.as_str());
    let data = vec![9u8; 50_000];
    let start = |up: &str| assert_eq!(send_part(&r, who, "a.bin", up, 0, &data, Some(20_000)).status, 400);
    start(UP);
    // another phone let in: that sending is not its own
    let (id2, key2) = approved_phone(&r);
    let other = (id2.as_str(), key2.as_str());
    assert_eq!(stopped_at(&r, other, UP)["at"], 0);
    assert_eq!(send_part(&r, other, "a.bin", UP, 20_000, &data, None).status, 409);
    assert_eq!(call(r.port, "POST", &format!("/api/upload/cancel?up={UP}"), Some(other), b"").status, 200);
    assert_eq!(stopped_at(&r, who, UP)["at"], 20_000);
    // cancelled on the phone
    assert_eq!(call(r.port, "POST", &format!("/api/upload/cancel?up={UP}"), Some(who), b"").status, 200);
    assert_eq!((stopped_at(&r, who, UP)["at"].as_u64(), inbox(&r).len(), count(&r, "Failed")), (Some(0), 0, 1));
    // its phone never came back
    start(UP);
    r.hub.prune();
    assert_eq!(inbox(&r).len(), 1);
    r.hub.lock().halves[0].since -= HALF_FOR;
    r.hub.prune();
    assert_eq!((inbox(&r).len(), count(&r, "Failed")), (0, 2));
    // a phone cannot leave beginnings without end
    for n in 0..HALVES_PER_DEVICE + 3 {
        start(&format!("{n:032}"));
    }
    assert_eq!(inbox(&r).len(), HALVES_PER_DEVICE);
    assert_eq!(stopped_at(&r, who, &format!("{:032}", 0))["at"], 0, "the oldest gave way");
    // disconnected at the PC, or the window closed
    r.hub.revoke(&id);
    assert_eq!(inbox(&r).len(), 0);
    assert_eq!(send_part(&r, other, "b.bin", UP, 0, &data, Some(10)).status, 400);
    assert_eq!(inbox(&r).len(), 1);
    r.hub.close();
    assert_eq!(inbox(&r).len(), 0);
}

#[test]
fn the_pc_says_when_its_folder_cannot_be_opened() {
    let r = rig("nofolder");
    let (id, key) = approved_phone(&r);
    // a file where the folder should be: like a folder on a drive that is gone
    std::fs::write(r.dir.join("in"), b"").unwrap();
    let a = upload(r.port, &id, &key, "photo.jpg", b"x");
    assert_eq!((a.status, a.json()["status"].as_str()), (500, Some("folder")), "{}", a.body);
    assert_eq!(r.events.lock().unwrap().last().map(String::as_str), Some(r#"NoFolder { name: "photo.jpg" }"#));
    assert_eq!(r.hub.lock().incoming, 0);
}

/// One request, its head and its body.
fn get(r: &Rig, path: &str, headers: &str) -> (String, Vec<u8>) {
    let mut s = connect(r.port);
    s.write_all(format!("GET {path} HTTP/1.1\r\nHost: x\r\n{headers}\r\n").as_bytes()).unwrap();
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let at = raw.windows(4).position(|w| w == b"\r\n\r\n").map_or(raw.len(), |p| p + 4);
    (String::from_utf8_lossy(&raw[..at]).to_string(), raw[at..].to_vec())
}

#[test]
fn a_save_cut_half_way_goes_on_from_there() {
    let r = rig("range");
    let (id, key) = approved_phone(&r);
    let file = r.dir.join("film.mp4");
    let data: Vec<u8> = (0..200_000u32).map(|n| (n % 253) as u8).collect();
    std::fs::write(&file, &data).unwrap();
    r.hub.offer_files(std::slice::from_ref(&file));
    let a = call(r.port, "GET", "/api/poll?since=0", Some((&id, &key)), b"");
    let ticket = a.json()["offers"][0]["ticket"].as_str().unwrap().to_string();
    let link = format!("/api/dl/{ticket}");
    // the save starts, and breaks after a while
    let mut s = connect(r.port);
    s.write_all(format!("GET {link} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes()).unwrap();
    let mut first = vec![0u8; 5000];
    s.read_exact(&mut first).unwrap();
    drop(s);
    let head = String::from_utf8_lossy(&first).to_string();
    assert!(head.starts_with("HTTP/1.1 200") && head.contains("Accept-Ranges: bytes\r\n"), "{}", &head[..200]);
    let tag = head.split("ETag: ").nth(1).and_then(|t| t.split("\r\n").next()).unwrap().to_string();
    // the browser asks the same link for the rest
    let (head, rest) = get(&r, &link, &format!("Range: bytes=4000-\r\nIf-Range: {tag}\r\n"));
    assert!(head.starts_with("HTTP/1.1 206") && head.contains("Content-Range: bytes 4000-199999/200000\r\n"), "{head}");
    assert_eq!(rest, data[4000..]);
    let (head, piece) = get(&r, &link, "Range: bytes=10-19\r\n");
    assert!(head.starts_with("HTTP/1.1 206"), "{head}");
    assert_eq!(piece, data[10..20]);
    assert!(get(&r, &link, "Range: bytes=200000-\r\n").0.starts_with("HTTP/1.1 416"));
    // it stays a link for one save: not from the beginning again
    for h in ["", "Range: bytes=0-\r\n", "Range: bytes=-5\r\n"] {
        assert!(get(&r, &link, h).0.starts_with("HTTP/1.1 404"), "{h}");
    }
    // nor from another address
    r.hub.lock().tickets.get_mut(&ticket).unwrap().used = Some(Some("192.168.1.77".parse().unwrap()));
    assert!(get(&r, &link, "Range: bytes=4000-\r\n").0.starts_with("HTTP/1.1 404"));
    r.hub.lock().tickets.get_mut(&ticket).unwrap().used = Some(Some("127.0.0.1".parse().unwrap()));
    // said saved once, however many pieces
    get(&r, &link, "Range: bytes=9000-\r\n");
    let done = r.events.lock().unwrap().iter().filter(|e| e.starts_with("Saved") && e.contains("done: true")).count();
    assert_eq!(done, 1);
    // the file changed on the PC meanwhile: the whole new one, never two halves of different files
    std::fs::write(&file, b"another film").unwrap();
    let (head, all) = get(&r, &link, &format!("Range: bytes=4-\r\nIf-Range: {tag}\r\n"));
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    assert_eq!(all, b"another film");
    // disconnected: the link is dead for the rest too
    r.hub.revoke(&id);
    assert!(get(&r, &link, "Range: bytes=4-\r\n").0.starts_with("HTTP/1.1 404"));
}

/// The PC does not fall asleep under a transfer, and may again once it is over. (Other tests of this program transfer
/// files at the same time: only "held during" can be seen here.)
#[test]
fn the_pc_stays_awake_during_a_transfer() {
    let r = rig("awake");
    let (id, key) = approved_phone(&r);
    let mut s = connect(r.port);
    write!(s, "POST /api/upload?name=a.bin HTTP/1.1\r\nContent-Length: 100\r\nX-Drop-Token: {TOKEN}\r\nX-Drop-Device: {id}\r\nX-Drop-Key: {key}\r\n\r\n")
        .unwrap();
    s.write_all(&[1u8; 50]).unwrap();
    let held = (0..100).any(|_| {
        std::thread::sleep(Duration::from_millis(20));
        plume_ui::awake::held().0 > 0
    });
    assert!(held);
    s.write_all(&[1u8; 50]).unwrap();
    assert_eq!(read_answer(&mut s).status, 200);
}

/// An hour and a second ago (None: this PC started less than an hour ago, Windows' clock does not go back that far).
fn long_ago() -> Option<Instant> {
    Instant::now().checked_sub(Duration::from_secs(3601))
}

/// The head of an upload that can go on, from its beginning; its bytes are for the caller to send.
fn begin_upload(r: &Rig, (id, key): (&str, &str), name: &str, size: usize) -> TcpStream {
    let mut s = connect(r.port);
    s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    write!(
        s,
        "POST /api/upload?name={name}&up={UP}&at=0&size={size} HTTP/1.1\r\nContent-Length: {size}\r\nX-Drop-Token: {TOKEN}\r\nX-Drop-Device: {id}\r\nX-Drop-Key: {key}\r\n\r\n"
    )
    .unwrap();
    s
}

/// The Save link the phone's page shows for the newest offer.
fn save_link(r: &Rig, (id, key): (&str, &str)) -> (String, String) {
    let a = call(r.port, "GET", "/api/poll?since=0", Some((id, key)), b"");
    let ticket = a.json()["offers"][0]["ticket"].as_str().unwrap().to_string();
    (format!("/api/dl/{ticket}"), ticket)
}

/// The phone's page lives longer than a launch and knows an offer by its number.
#[test]
fn two_launches_never_give_the_same_number() {
    let hub = || Hub::new(TOKEN.into(), std::env::temp_dir().join("plume-drop-none"), std::env::temp_dir().join("plume-drop-none.json"), |_| {});
    let first = hub();
    let old: Vec<u64> = (0..3).map(|_| first.offer_text("old").id).collect();
    std::thread::sleep(Duration::from_millis(20));
    let new = hub().offer_text("new").id;
    assert!(old.iter().all(|id| *id < new), "{old:?} {new}");
    // nor the number of a line of the history read from its file; and small enough for the page and the pictures
    let read = crate::settings::OLD_IDS..crate::settings::OLD_IDS + crate::settings::HISTORY_MAX as u64;
    assert!(!read.contains(&old[0]) && !read.contains(&new) && new < 1 << 48, "{new}");
}

/// The folder for received files is on a network that is gone: Windows takes its time to say so.
#[test]
fn a_disk_that_does_not_answer_holds_neither_the_window_nor_the_other_phones() {
    let r = rig("dead");
    let (id, key) = approved_phone(&r);
    let who = (id.as_str(), key.as_str());
    let data = [7u8; 300];
    let mut held = Some(r.hub.disk.lock().unwrap());
    std::thread::scope(|s| {
        // the same sending twice at once: still one file
        let sent: Vec<_> = (0..2).map(|_| s.spawn(|| send_part(&r, who, "a.bin", UP, 0, &data, None).status)).collect();
        wait_for("both ask", || r.hub.doors().proven == 2);
        std::thread::sleep(Duration::from_millis(200));
        // (the window's calls, then a phone's: on a thread, or a lock held would hold this test too)
        let (tx, rx) = mpsc::channel();
        let (hub, port) = (&r.hub, r.port);
        s.spawn(move || {
            let seen = hub.devices().len();
            hub.prune();
            let a = call(port, "GET", "/api/poll?since=0", Some(who), b"");
            let _ = tx.send((seen, a.status));
        });
        let answered = rx.recv_timeout(Duration::from_secs(5));
        drop(held.take());
        assert_eq!(answered, Ok((1, 200)));
        let all: Vec<u16> = sent.into_iter().map(|t| t.join().unwrap()).collect();
        assert!(all.contains(&200) && all.iter().all(|a| [200, 409].contains(a)), "{all:?}");
    });
    assert_eq!((inbox(&r), count(&r, "Incoming"), count(&r, "Failed")), (vec!["a.bin".to_string()], 1, 0));
    assert_eq!(r.hub.lock().incoming, 0);
}

/// The phone's screen is dark: its page sleeps and only the bytes of the transfer still come and go.
#[test]
fn a_transfer_of_more_than_an_hour_keeps_its_phone_and_its_link() {
    let Some(past) = long_ago() else { return };
    let r = rig("hour");
    let (id, key) = approved_phone(&r);
    let who = (id.as_str(), key.as_str());
    let big = r.dir.join("big.bin");
    let size = 48 * 1024 * 1024;
    std::fs::write(&big, vec![7u8; size]).unwrap();
    r.hub.offer_files(std::slice::from_ref(&big));
    let (link, ticket) = save_link(&r, who);
    let back = |hub: &Hub| {
        let mut i = hub.lock();
        i.devices.get_mut(&id).unwrap().seen = past;
        i.tickets.get_mut(&ticket).unwrap().at = past;
    };
    let mut s = connect(r.port);
    s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    s.write_all(format!("GET {link} HTTP/1.1\r\n\r\n").as_bytes()).unwrap();
    let mut buf = vec![0u8; 1 << 20];
    s.read_exact(&mut buf).unwrap();
    back(&r.hub);
    let mut got = buf.len();
    let fresh = |hub: &Hub| hub.lock().devices.get(&id).is_some_and(|d| d.seen.elapsed() < Duration::from_secs(60));
    while !fresh(&r.hub) {
        std::thread::sleep(Duration::from_millis(250));
        s.read_exact(&mut buf).unwrap();
        got += buf.len();
        assert!(got < size / 2, "the bytes that go through are no sign of life");
    }
    assert!(!r.hub.prune(), "the phone was forgotten");
    // cut there: the browser asks the same link for the rest
    drop(s);
    let (head, rest) = get(&r, &link, "Range: bytes=1000-\r\n");
    assert!(head.starts_with("HTTP/1.1 206"), "{head}");
    assert_eq!(rest.len(), size - 1000);
    // an upload keeps its phone too
    let mut up = begin_upload(&r, who, "up.bin", 2000);
    up.write_all(&[1; 500]).unwrap();
    wait_incoming(&r);
    r.hub.lock().devices.get_mut(&id).unwrap().seen = past;
    std::thread::sleep(Duration::from_millis(300));
    up.write_all(&[1; 500]).unwrap();
    wait_for("the bytes are a sign of life", || fresh(&r.hub));
    assert!(!r.hub.prune());
    up.write_all(&[1; 1000]).unwrap();
    assert_eq!(read_answer(&mut up).status, 200);
    // a link nobody used for an hour is dead, and so is one whose save ended long ago
    let (link, ticket) = save_link(&r, who);
    r.hub.lock().tickets.get_mut(&ticket).unwrap().at = past;
    assert!(get(&r, &link, "").0.starts_with("HTTP/1.1 404"));
    // nothing goes on: the phone is forgotten after an hour, as before
    r.hub.lock().devices.get_mut(&id).unwrap().seen = past;
    assert!(r.hub.prune());
}

#[test]
fn closing_the_window_leaves_no_beginning_of_a_file() {
    let r = rig("close");
    let (id, key) = approved_phone(&r);
    let mut s = begin_upload(&r, (&id, &key), "film.mp4", 1000);
    s.write_all(&[1; 400]).unwrap();
    wait_incoming(&r);
    wait_for("its file", || inbox(&r).len() == 1);
    let begun = Instant::now();
    assert!(r.hub.close().is_empty());
    assert!(begun.elapsed() < Duration::from_secs(2), "{:?}", begun.elapsed());
    assert_eq!((inbox(&r).len(), count(&r, "Failed"), count(&r, "Waiting")), (0, 1, 0));
    // nothing new comes in until the program ends
    let a = send_part(&r, (&id, &key), "b.bin", "abcdefabcdefabcdefabcdef", 0, &[1; 10], None);
    assert_eq!((a.status, a.json()["status"].as_str(), inbox(&r).len()), (400, Some("cut"), 0), "{}", a.body);
    // nothing on its way: at once
    let begun = Instant::now();
    r.hub.close();
    assert!(begun.elapsed() < Duration::from_millis(500));
}

/// Its last byte is here when the window closes: the file takes its name, and the window knows it.
#[test]
fn closing_the_window_does_not_lose_a_file_that_has_come() {
    let r = rig("closewhole");
    let (id, key) = approved_phone(&r);
    let mut s = begin_upload(&r, (&id, &key), "photo.jpg", 1000);
    s.write_all(&[1; 999]).unwrap();
    wait_incoming(&r);
    let held = r.hub.disk.lock().unwrap();
    s.write_all(&[1]).unwrap();
    wait_for("the last byte", || r.hub.lock().halves.iter().all(|h| h.live.is_none()));
    // the disk takes longer than Windows would wait: the window closes all the same
    let begun = Instant::now();
    assert!(r.hub.close().is_empty());
    assert!((2..8).contains(&begun.elapsed().as_secs()), "{:?}", begun.elapsed());
    // a little time only
    let done = std::thread::scope(|t| {
        // (asked again: on a PC busy with something else, the disk of the test may really be too slow the first time)
        let closing = t.spawn(|| (0..5).map(|_| r.hub.close()).find(|l| !l.is_empty()).unwrap_or_default());
        std::thread::sleep(Duration::from_millis(300));
        drop(held);
        closing.join().unwrap()
    });
    assert_eq!(done.iter().map(|(_, p)| p.clone()).collect::<Vec<_>>(), [r.dir.join("in").join("photo.jpg")]);
    assert_eq!(inbox(&r), ["photo.jpg"]);
    assert_eq!(std::fs::read(&done[0].1).unwrap(), [1; 1000]);
    // (its connection was left open: the phone has its answer)
    assert_eq!(read_answer(&mut s).status, 200);
}

/// What is written already is no longer free on the disk: it must not be counted a second time.
#[test]
fn only_the_bytes_still_to_come_are_counted_against_the_free_space() {
    let r = rig("due");
    let (id, key) = approved_phone(&r);
    let who = (id.as_str(), key.as_str());
    let mut s = begin_upload(&r, who, "film.mp4", 1_000_000);
    s.write_all(&vec![1; 100_000]).unwrap();
    wait_incoming(&r);
    assert!(r.hub.lock().incoming >= 900_000);
    std::thread::sleep(Duration::from_millis(300));
    s.write_all(&vec![1; 500_000]).unwrap();
    // (a last piece, or what came in the last 200 ms would not be taken off yet)
    std::thread::sleep(Duration::from_millis(500));
    s.write_all(&vec![1; 100_000]).unwrap();
    wait_for("what is written is taken off", || r.hub.lock().incoming <= 400_000);
    assert!(r.hub.lock().incoming >= 300_000);
    // cut, gone on, whole: each byte is given back once
    let at = stopped_at(&r, who, UP)["at"].as_u64().unwrap() as usize;
    wait_for("the cut", || r.hub.lock().incoming == 0);
    assert_eq!(send_part(&r, who, "film.mp4", UP, at, &vec![1; 1_000_000], None).status, 200);
    wait_for("the end", || r.hub.lock().incoming == 0);
}

/// Cancelled on the phone while the PC is still writing the last bytes to its disk.
#[test]
fn a_file_cancelled_at_the_last_moment_is_not_kept() {
    let r = rig("late");
    let (id, key) = approved_phone(&r);
    let who = (id.as_str(), key.as_str());
    let mut s = begin_upload(&r, who, "video.mp4", 1000);
    s.write_all(&[1; 999]).unwrap();
    wait_incoming(&r);
    let held = r.hub.disk.lock().unwrap();
    s.write_all(&[1]).unwrap();
    wait_for("the last byte", || r.hub.lock().halves.iter().all(|h| h.live.is_none()));
    let a = std::thread::scope(|t| {
        let cancel = t.spawn(|| call(r.port, "POST", &format!("/api/upload/cancel?up={UP}"), Some(who), b""));
        wait_for("the cancel", || r.hub.lock().halves.iter().all(|h| h.cancelled));
        drop(held);
        cancel.join().unwrap()
    });
    assert_eq!(a.status, 200);
    assert_eq!(read_answer(&mut s).json()["status"], "cut");
    assert_eq!((inbox(&r).len(), count(&r, "Received"), count(&r, "Failed")), (0, 0, 1));
    let i = r.hub.lock();
    assert!(i.ended.is_empty() && i.halves.is_empty() && i.incoming == 0);
}

/// Cancelled on the phone while the PC still waits for its disk, before the first byte is taken.
#[test]
fn a_file_cancelled_before_it_begins_is_not_kept() {
    let r = rig("early");
    let (id, key) = approved_phone(&r);
    let who = (id.as_str(), key.as_str());
    let held = r.hub.disk.lock().unwrap();
    let a = std::thread::scope(|t| {
        // (a small one: all its bytes are on their way already)
        let sent = t.spawn(|| send_part(&r, who, "a.jpg", UP, 0, &[1; 10], None));
        wait_for("the upload", || r.hub.doors().proven == 1);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(call(r.port, "POST", &format!("/api/upload/cancel?up={UP}"), Some(who), b"").status, 200);
        drop(held);
        sent.join().unwrap()
    });
    assert_eq!((a.status, a.json()["status"].as_str()), (400, Some("cut")), "{}", a.body);
    assert_eq!((inbox(&r).len(), count(&r, "Incoming"), r.hub.lock().incoming), (0, 0, 0));
    // tried again: it comes
    assert_eq!(send_part(&r, who, "a.jpg", UP, 0, &[1; 10], None).status, 200);
    assert_eq!(inbox(&r), ["a.jpg"]);
    assert!(r.hub.lock().asking.is_empty());
}

/// Disconnected from the PC while its file still waits for the disk, before the first byte is taken.
#[test]
fn a_phone_disconnected_before_its_file_begins_leaves_nothing() {
    let r = rig("gone");
    let (id, key) = approved_phone(&r);
    let who = (id.as_str(), key.as_str());
    let held = r.hub.disk.lock().unwrap();
    let a = std::thread::scope(|t| {
        let sent = t.spawn(|| send_part(&r, who, "a.jpg", UP, 0, &[1; 10], None));
        wait_for("the upload", || !r.hub.lock().asking.is_empty());
        r.hub.revoke(&id);
        drop(held);
        sent.join().unwrap()
    });
    assert_eq!((a.status, a.json()["status"].as_str()), (400, Some("cut")), "{}", a.body);
    assert_eq!((inbox(&r).len(), count(&r, "Incoming"), r.hub.lock().incoming), (0, 0, 0));
}

#[test]
fn stopping_an_offer_stops_the_phone_that_is_saving_it() {
    let r = rig("stop");
    let (id, key) = approved_phone(&r);
    let who = (id.as_str(), key.as_str());
    let size = 48 * 1024 * 1024;
    let file = |n: &str| {
        let p = r.dir.join(n);
        std::fs::write(&p, vec![7u8; size]).unwrap();
        p
    };
    // a save that has begun, its link, and its first bytes
    let begin = |p: &Path| {
        let offer = r.hub.offer_files(&[p.to_path_buf()])[0].id;
        let (link, _) = save_link(&r, who);
        let mut s = connect(r.port);
        s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        s.write_all(format!("GET {link} HTTP/1.1\r\n\r\n").as_bytes()).unwrap();
        s.read_exact(&mut vec![0u8; 1 << 20]).unwrap();
        (offer, link, s)
    };
    let (wrong, link, mut first) = begin(&file("wrong.bin"));
    let (kept, _, mut second) = begin(&file("kept.bin"));
    std::thread::sleep(Duration::from_millis(300));
    r.hub.withdraw(wrong);
    // sixty newer offers: the other one is no longer on the list, and is saved to its end
    for n in 0..OFFERS_MAX {
        r.hub.offer_text(&n.to_string());
    }
    assert!(!r.hub.offer_ids().contains(&kept));
    let rest = |s: &mut TcpStream| {
        let mut v = Vec::new();
        let _ = s.read_to_end(&mut v);
        v.len() + (1 << 20)
    };
    let got = rest(&mut first);
    assert!(got < size, "{got}: the whole file went through");
    assert!(rest(&mut second) > size);
    assert!(get(&r, &link, "Range: bytes=5-\r\n").0.starts_with("HTTP/1.1 404"));
    wait_for("the save is said", || r.events.lock().unwrap().iter().any(|e| e.starts_with(&format!("Saved {{ offer: {kept},")) && e.contains("done: true")));
    let events = r.events.lock().unwrap();
    assert!(!events.iter().any(|e| e.starts_with(&format!("Saved {{ offer: {wrong},")) && e.contains("done: true")));
}

/// What was written each time the writer was told to send it.
#[derive(Default)]
struct Sent {
    all: Vec<u8>,
    at: Vec<usize>,
}

impl Write for Sent {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.all.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.at.push(self.all.len());
        Ok(())
    }
}

#[test]
fn a_phone_sees_the_save_of_a_folder_begin_before_its_files_are_read() {
    let r = rig("begins");
    let (id, _) = approved_phone(&r);
    let root = r.dir.join("Films");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("a.txt"), b"small").unwrap();
    std::fs::write(root.join("b.bin"), vec![3u8; 5 << 20]).unwrap();
    let tree = zip::walk(&root).unwrap();
    let offer = r.hub.offer_folder(&root, &tree);
    let req = http::read_head(&mut io::Cursor::new(b"GET /api/file/1 HTTP/1.1\r\n\r\n".to_vec())).unwrap().unwrap();
    let mut w = Sent::default();
    assert!(r.hub.download(&req, &mut w, offer.id, "Pixel", &id, Aim::Save).unwrap());
    let head = w.all.windows(4).position(|x| x == b"\r\n\r\n").unwrap() + 4;
    assert_eq!(w.at[0], head, "the head goes at once");
    // then what comes before the big file, before it is read for its checksum; never once for each small file
    let items = zip::tests::unzip(&w.all[head..]);
    assert_eq!(items.iter().map(|i| i.0.as_str()).collect::<Vec<_>>(), ["Films/", "Films/a.txt", "Films/b.bin"]);
    let small = w.all.windows(5).position(|x| x == b"small").unwrap() + 5;
    assert_eq!(w.at, [head, small, w.all.len()]);
    assert_eq!((w.all.len() - head) as u64, tree.len());
}

/// A phone whose Wi-Fi stalls for longer than a request's head may take: the file goes on by the same connection.
#[test]
fn a_file_may_stall_for_longer_than_a_head() {
    let r = rig("stall");
    let (id, key) = approved_phone(&r);
    let mut s = connect(r.port);
    write!(s, "POST /api/upload?name=a.txt HTTP/1.1\r\nContent-Length: 10\r\nX-Drop-Token: {TOKEN}\r\nX-Drop-Device: {id}\r\nX-Drop-Key: {key}\r\n\r\nhello")
        .unwrap();
    std::thread::sleep(HEAD_TIME + Duration::from_secs(1));
    s.write_all(b"world").unwrap();
    assert_eq!(read_answer(&mut s).status, 200);
    assert_eq!(std::fs::read(r.dir.join("in").join("a.txt")).unwrap(), b"helloworld");
}

/// The list of allowed phones is held by another program when Plume Drop starts.
#[test]
fn a_list_of_phones_that_cannot_be_read_now_is_not_lost() {
    use std::os::windows::fs::OpenOptionsExt;
    let r = rig("held");
    let (id, _) = approved_phone(&r);
    let file = r.dir.join("devices.json");
    let before = std::fs::read(&file).unwrap();
    let held = File::options().read(true).share_mode(6).open(&file).unwrap();
    let next = Hub::new(TOKEN.into(), r.dir.join("in"), file.clone(), |_| {});
    assert!(next.devices().is_empty());
    next.lock().touch("anotherPhone0123456789", Some("Other"), None, false);
    assert!(next.answer("anotherPhone0123456789", true));
    drop(held);
    assert_eq!(std::fs::read(&file).unwrap(), before);
    let later = Hub::new(TOKEN.into(), r.dir.join("in"), file, |_| {});
    assert_eq!(later.devices().iter().map(|d| d.id.clone()).collect::<Vec<_>>(), [id]);
}
