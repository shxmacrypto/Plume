//! The client against the false server (services/account/test/fake.mjs: the real SQL, the real function). Needs Node and
//! `npm ci` in services/account; without them this test says so and does nothing. Nothing else than 127.0.0.1 is asked.

use plume_account::{
    client::{Client, Fail, Net, Offers, Remote, challenge},
    music::{Song, View},
    store::{State, new_tag},
};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
};

struct Wire;

fn http(method: &str, url: &str, headers: &[String], body: Option<&[u8]>) -> Result<(u16, String, Vec<u8>), String> {
    let rest = url.strip_prefix("http://").ok_or("only the false server")?;
    assert!(rest.starts_with("127.0.0.1:"));
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let mut c = TcpStream::connect(host).map_err(|e| e.to_string())?;
    let more: String = headers.iter().map(|h| format!("{h}\r\n")).collect();
    let body = body.unwrap_or_default();
    write!(c, "{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Length: {}\r\n{more}\r\n", body.len()).map_err(|e| e.to_string())?;
    c.write_all(body).map_err(|e| e.to_string())?;
    let mut all = Vec::new();
    c.read_to_end(&mut all).map_err(|e| e.to_string())?;
    let at = all.windows(4).position(|w| w == b"\r\n\r\n").ok_or("no headers")?;
    let head = String::from_utf8_lossy(&all[..at]).to_string();
    let status = head.split(' ').nth(1).and_then(|s| s.parse().ok()).ok_or("no status")?;
    let mut rest = &all[at + 4..];
    let mut out = Vec::new();
    if head.to_lowercase().contains("transfer-encoding: chunked") {
        while let Some(n) = rest.windows(2).position(|w| w == b"\r\n") {
            let len = usize::from_str_radix(std::str::from_utf8(&rest[..n]).unwrap(), 16).unwrap();
            out.extend(&rest[n + 2..n + 2 + len]);
            rest = &rest[(n + 4 + len).min(rest.len())..];
        }
    } else {
        out = rest.to_vec();
    }
    Ok((status, head, out))
}

impl Net for Wire {
    fn ask(&self, method: &str, url: &str, headers: &[String], body: Option<&[u8]>) -> Result<(u16, Vec<u8>), String> {
        http(method, url, headers, body).map(|(s, _, b)| (s, b))
    }
}

struct Fake(Child, String, String, PathBuf);

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Fake {
    fn start(life: &str) -> Option<Fake> {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../services/account");
        if !dir.join("node_modules").is_dir() {
            eprintln!("skipped: run `npm ci` in services/account");
            return None;
        }
        let mut p =
            Command::new("node").arg("test/fake.mjs").current_dir(&dir).env("FAKE_LIFE", life).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().ok()?;
        let mut line = String::new();
        BufReader::new(p.stdout.take()?).read_line(&mut line).ok()?;
        let v: Value = serde_json::from_str(&line).expect("the address of the false server");
        Some(Fake(p, v["url"].as_str()?.into(), v["key"].as_str()?.into(), dir))
    }

    fn say(&self, path: &str, body: &str) {
        http("POST", &format!("{}{path}", self.1), &[], Some(body.as_bytes())).unwrap();
    }

    /// The browser: goes where it is told, gives the code back.
    fn browser(&self, page: &str) -> Result<String, String> {
        let (_, head, _) = http("GET", page, &[], None).unwrap();
        let at = head.lines().find_map(|l| l.strip_prefix("location: ")).unwrap().to_string();
        assert!(at.starts_with("http://127.0.0.1:7/callback?state=st4te&"), "{at}");
        let get = |k: &str| at.split(['?', '&']).find_map(|x| x.strip_prefix(k)).map(String::from);
        get("code=").ok_or(get("error_code=").unwrap_or_default())
    }

    fn client(&self) -> Client<Wire> {
        Client::new(&self.1, &self.2, "music", Wire, None, Box::new(|_| ()))
    }

    fn sign_in(&self, email: &str) -> Client<Wire> {
        self.say("/fake/person", &format!("{{\"email\":\"{email}\",\"name\":\"Ana Quill\"}}"));
        let mut c = self.client();
        let v = "a-verifier-long-enough-to-be-a-verifier-0123456789";
        let code = self.browser(&c.sign_in_page("http://127.0.0.1:7/callback?state=st4te", &challenge(v))).unwrap();
        c.exchange(&code, v).unwrap();
        c.hello("Desk").unwrap();
        c
    }

    fn peer(&self, args: &[&str]) -> Value {
        let o = Command::new("node").args(["test/peer.mjs", &self.1, &self.2]).args(args).current_dir(&self.3).output().unwrap();
        serde_json::from_slice(&o.stdout).unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&o.stderr)))
    }
}

fn liked(title: &str) -> Song {
    let mut s = Song { liked: true, added: 1_700_000_000, ..Default::default() };
    s.info.title = title.into();
    s
}

#[test]
fn the_whole_way() {
    let Some(f) = Fake::start("3600") else { return };
    assert_eq!(f.client().offers().unwrap(), Offers { google: true });
    let mut a = f.sign_in("ana@example.com");
    let s = a.session.clone().unwrap();
    assert_eq!((s.email.as_str(), s.name.as_str()), ("ana@example.com", "Ana"));

    // what Windows writes, a page reads, and the other way round
    let mut view = View::default();
    view.songs.insert("y:aaaaaaaaaaa".into(), liked("Kettle \u{e9}\u{1f3b5}"));
    let mut st = State { tag: new_tag(), ..Default::default() };
    assert!(st.exchange(&mut a, &view, 0, 1_800_000_000_000).unwrap().is_empty());
    let p = f.peer(&["ana@example.com", "list", "From the phone", "y:aaaaaaaaaaa"]);
    assert_eq!(p["liked"], serde_json::json!(["y:aaaaaaaaaaa"]));
    f.peer(&["ana@example.com", "like", "y:bbbbbbbbbbb", "Lamp"]);
    let changes = st.exchange(&mut a, &view, st.mark, 1_800_000_001_000).unwrap();
    view.apply(&changes);
    assert_eq!((view.songs["y:bbbbbbbbbbb"].info.title.as_str(), view.lists[0].name.as_str(), view.lists[0].items.len()), ("Lamp", "From the phone", 1));
    assert_eq!(st.exchange(&mut a, &view, st.mark, 1_800_000_002_000).unwrap(), []);

    // somebody else sees nothing of it
    assert_eq!(f.sign_in("bo@example.com").read(0).unwrap().parts, []);

    // the devices, one signed out from another
    let mut c = f.sign_in("ana@example.com");
    let list = a.devices().unwrap();
    assert!(list.iter().filter(|d| d.here).count() == 1 && list.iter().any(|d| d.kind == "web" && d.label == "Phone"), "{list:?}");
    let other = c.devices().unwrap().into_iter().find(|d| d.here).unwrap();
    a.sign_out_device(&other.id).unwrap();
    assert_eq!(c.read(0), Err(Fail::SignedOut));
    a.sign_out_others().unwrap();
    assert_eq!(a.devices().unwrap().len(), 1);

    // the server down, then too many tries: later, nothing lost
    for (status, n) in [(503, 1), (429, 1)] {
        f.say("/fake/say", &format!("{{\"status\":{status},\"times\":{n},\"path\":\"plume_read\"}}"));
        assert!(matches!(st.exchange(&mut a, &view, st.mark, 1_800_000_003_000), Err(Fail::Later(_))));
    }

    // deleted: everything is gone, and nobody is signed in any more
    let mut d = f.sign_in("ana@example.com");
    a.delete().unwrap();
    assert!(a.session.is_none());
    assert_eq!(d.read(0), Err(Fail::SignedOut));
    assert_eq!(f.sign_in("ana@example.com").read(0).unwrap().parts, []);
}

#[test]
fn a_token_that_ends_is_renewed_and_kept_before_it_is_used() {
    // (one second: every call has to renew first)
    let Some(f) = Fake::start("1") else { return };
    let mut a = f.sign_in("ana@example.com");
    let kept = Arc::new(Mutex::new(Vec::new()));
    let k = kept.clone();
    let mut c = Client::new(&f.1, &f.2, "music", Wire, a.session.take(), Box::new(move |s| k.lock().unwrap().push(s.refresh.clone())));
    for _ in 0..3 {
        c.read(0).unwrap();
    }
    let kept = kept.lock().unwrap();
    assert_eq!(kept.len(), 3);
    assert_eq!(kept.last(), c.session.as_ref().map(|s| &s.refresh));
    assert!(kept[0] != kept[1] && kept[1] != kept[2]);
}
