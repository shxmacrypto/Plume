//! Discord Rich Presence: "Listening to <song>" on the person's profile, with a "Join the Jam" button, through the pipe
//! the Discord app opens on this PC (nothing goes to the internet from here). Only when an application ID was given
//! when building (`PLUME_MUSIC_DISCORD_APP_ID`) and only when the person switched it on: otherwise nothing at all, the
//! pipe is not even looked for.

use serde_json::{Value, json};
use std::{
    fs::{File, OpenOptions},
    io::{Error, ErrorKind, Read, Result, Write},
    os::windows::fs::OpenOptionsExt,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};

const APP_ID: Option<&str> = option_env!("PLUME_MUSIC_DISCORD_APP_ID");
const PIPE: &str = r"\\.\pipe\discord-ipc-";
/// Discord takes 5 changes every 20 seconds.
const EVERY: Duration = Duration::from_secs(4);
/// Discord is not running: looked for again after this.
const RETRY: Duration = Duration::from_secs(20);
const MAX_FRAME: u32 = 64 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Activity {
    pub title: String,
    pub artist: String,
    /// When the song started and ends (seconds since 1970), for the progress bar. None: paused.
    pub times: Option<(u64, u64)>,
    /// The https link of the Jam, for the button.
    pub join: Option<String>,
    pub french: bool,
}

pub struct Presence {
    tx: Sender<Option<Activity>>,
}

impl Presence {
    /// Can this build do it at all? (The setting is only shown then.)
    pub fn available() -> bool {
        APP_ID.is_some_and(good_id)
    }

    /// Call only when the person switched it on. None: this build has no application ID. Dropping it takes the
    /// activity away.
    pub fn start() -> Option<Presence> {
        Some(Presence::spawn(APP_ID.filter(|i| good_id(i))?.to_string(), PIPE.to_string()))
    }

    /// The same on another pipe, for the tests: never the person's own Discord.
    #[cfg(any(test, feature = "test-hook"))]
    #[allow(dead_code)]
    pub fn start_on(id: &str, pipe: &str) -> Option<Presence> {
        (good_id(id) && !pipe.contains("discord-ipc")).then(|| Presence::spawn(id.to_string(), pipe.to_string()))
    }

    fn spawn(id: String, pipe: String) -> Presence {
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new().name("discord".into()).spawn(move || run(&id, &pipe, &rx));
        Presence { tx }
    }

    /// What is shown (None: nothing).
    pub fn set(&self, a: Option<Activity>) {
        let _ = self.tx.send(a);
    }
}

fn good_id(s: &str) -> bool {
    (15..=22).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}

/// Discord wants 2 to 128 characters.
fn field(s: &str) -> String {
    let s = super::proto::clean(s, 120);
    if s.chars().count() < 2 { format!("{s} \u{2800}") } else { s }
}

fn activity(a: &Activity) -> Value {
    let mut v = json!({ "type": 2, "details": field(&a.title), "instance": false, "assets": { "large_image": "plume_music", "large_text": "Plume Music" } });
    if !a.artist.trim().is_empty() {
        v["state"] = field(&a.artist).into();
    }
    if let Some((start, end)) = a.times
        && end > start
    {
        v["timestamps"] = json!({ "start": start, "end": end });
    }
    if let Some(u) = a.join.as_deref().filter(|u| super::parse_link(u).is_some() && u.starts_with("https://")) {
        v["buttons"] = json!([{ "label": if a.french { "Rejoindre la Jam" } else { "Join the Jam" }, "url": u }]);
    }
    v
}

fn write_frame(w: &mut impl Write, op: u32, v: &Value) -> Result<()> {
    let body = v.to_string();
    let mut b = Vec::with_capacity(8 + body.len());
    b.extend_from_slice(&op.to_le_bytes());
    b.extend_from_slice(&(body.len() as u32).to_le_bytes());
    b.extend_from_slice(body.as_bytes());
    w.write_all(&b)?;
    w.flush()
}

fn read_frame(r: &mut impl Read) -> Result<(u32, Value)> {
    let mut head = [0u8; 8];
    r.read_exact(&mut head)?;
    let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
    if len > MAX_FRAME {
        return Err(Error::new(ErrorKind::InvalidData, "frame too long"));
    }
    let mut body = vec![0u8; len as usize];
    r.read_exact(&mut body)?;
    Ok((op, serde_json::from_slice(&body).unwrap_or(Value::Null)))
}

/// Sends, and waits for the answer (its pings are answered, what else it says is skipped).
fn call(p: &mut (impl Read + Write), op: u32, v: &Value) -> Result<Value> {
    write_frame(p, op, v)?;
    for _ in 0..20 {
        match read_frame(p)? {
            (1, v) => return Ok(v),
            (3, v) => write_frame(p, 4, &v)?,
            (2, _) => return Err(Error::new(ErrorKind::ConnectionAborted, "closed by Discord")),
            _ => {}
        }
    }
    Err(Error::new(ErrorKind::InvalidData, "no answer"))
}

fn connect(id: &str, pipe: &str) -> Option<File> {
    for n in 0..10 {
        // anonymous: whoever owns that pipe cannot act in this person's name
        let Ok(mut f) = OpenOptions::new().read(true).write(true).security_qos_flags(0).open(format!("{pipe}{n}")) else { continue };
        if call(&mut f, 0, &json!({ "v": 1, "client_id": id })).is_ok_and(|v| v["evt"] == "READY") {
            return Some(f);
        }
    }
    None
}

fn run(id: &str, pipe: &str, rx: &Receiver<Option<Activity>>) {
    let mut link: Option<File> = None;
    let mut shown: Option<Activity> = None;
    let mut want: Option<Activity> = None;
    let mut next = Instant::now();
    let mut nonce = 0u64;
    loop {
        let idle = if want == shown { Duration::from_secs(3600) } else { next.saturating_duration_since(Instant::now()) };
        match rx.recv_timeout(idle) {
            Ok(a) => {
                want = a;
                continue; // the last of several changes is the one shown
            }
            Err(RecvTimeoutError::Timeout) => {}
            // switched off, or Plume Music closes: Discord takes the activity away when the pipe closes
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if want == shown || Instant::now() < next {
            continue;
        }
        if link.is_none() {
            link = connect(id, pipe);
            if link.is_none() {
                next = Instant::now() + RETRY;
                continue;
            }
        }
        nonce += 1;
        let a = want.as_ref().map(activity).unwrap_or(Value::Null);
        let m = json!({ "cmd": "SET_ACTIVITY", "args": { "pid": std::process::id(), "activity": a }, "nonce": nonce.to_string() });
        match link.as_mut().map(|f| call(f, 1, &m)) {
            Some(Ok(_)) => {
                shown = want.clone();
                next = Instant::now() + EVERY;
            }
            _ => {
                link = None;
                shown = None;
                next = Instant::now() + RETRY;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pipe that answers what it was given.
    struct Fake {
        input: std::io::Cursor<Vec<u8>>,
        out: Vec<u8>,
    }
    impl Read for Fake {
        fn read(&mut self, b: &mut [u8]) -> Result<usize> {
            self.input.read(b)
        }
    }
    impl Write for Fake {
        fn write(&mut self, b: &[u8]) -> Result<usize> {
            self.out.extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> Result<()> {
            Ok(())
        }
    }
    fn fake(frames: &[(u32, Value)]) -> Fake {
        let mut b = Vec::new();
        for (op, v) in frames {
            write_frame(&mut b, *op, v).unwrap();
        }
        Fake { input: std::io::Cursor::new(b), out: Vec::new() }
    }

    #[test]
    fn frames() {
        let mut f = fake(&[(3, json!({ "x": 1 })), (1, json!({ "evt": "READY" }))]);
        assert_eq!(call(&mut f, 0, &json!({ "v": 1 })).unwrap()["evt"], "READY");
        let mut sent = std::io::Cursor::new(f.out);
        assert_eq!(read_frame(&mut sent).unwrap(), (0, json!({ "v": 1 })));
        assert_eq!(read_frame(&mut sent).unwrap(), (4, json!({ "x": 1 })), "a ping is answered");
        assert!(call(&mut fake(&[(2, json!({}))]), 0, &json!({})).is_err());
        assert!(call(&mut fake(&[]), 0, &json!({})).is_err());
        let mut long = std::io::Cursor::new([1u32.to_le_bytes(), u32::MAX.to_le_bytes()].concat());
        assert!(read_frame(&mut long).is_err());
    }

    #[test]
    fn what_is_shown() {
        let link = format!("{}/j/abcdefgh2345", super::super::SERVER);
        let a = Activity { title: "T\u{202e}\n".into(), artist: "A".repeat(300), times: Some((10, 20)), join: Some(link.clone()), french: false };
        let v = activity(&a);
        assert!(v["details"].as_str().unwrap().chars().count() >= 2 && v["state"].as_str().unwrap().len() == 120);
        assert_eq!(
            (v["timestamps"]["end"].as_u64(), v["buttons"][0]["url"].as_str(), v["buttons"][0]["label"].as_str()),
            (Some(20), Some(link.as_str()), Some("Join the Jam"))
        );
        let v = activity(&Activity { title: "Song".into(), join: Some("https://evil.com/j/abcdefgh2345".into()), times: Some((20, 10)), ..Default::default() });
        assert!(v.get("buttons").is_none() && v.get("timestamps").is_none() && v.get("state").is_none());
        let v = activity(&Activity { title: "Song".into(), join: Some("plume-music://jam/abcdefgh2345".into()), ..Default::default() });
        assert!(v.get("buttons").is_none(), "an https link only");
    }

    #[test]
    fn ids() {
        assert!(good_id("123456789012345678"));
        for bad in ["", "abc", "12345", "1234567890123456x8", "12345678901234567890123"] {
            assert!(!good_id(bad));
        }
        if APP_ID.is_none() {
            assert!(!Presence::available() && Presence::start().is_none(), "no ID: nothing at all");
        }
        assert!(Presence::start_on("123456789012345678", r"\\.\pipe\discord-ipc-").is_none(), "never the real pipe in a test");
    }
}
