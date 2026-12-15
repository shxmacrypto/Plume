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
    assert!(part.exists(), "the transfer's file was removed");
    s.write_all(&[b'b'; 60]).unwrap();
    let a = read_answer(&mut s);
    assert_eq!((a.status, a.json()["name"].as_str()), (200, Some("late.jpg")), "{}", a.body);
    let mut want = vec![b'a'; 40];
    want.extend([b'b'; 60]);
    assert_eq!(std::fs::read(inbox.join("late.jpg")).unwrap(), want);
}
