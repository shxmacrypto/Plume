//! Discord Rich Presence: "Listening to <song>" on the person's profile, with a "Join the Jam" button, through the pipe
//! the Discord app opens on this PC (nothing goes to the internet from here: Discord itself fetches the cover from the
//! address it is given). Only when the person switched it on: otherwise nothing at all, the pipe is not even looked for.

use serde_json::{Value, json};
use std::{
    fs::{File, OpenOptions},
    io::{Error, ErrorKind, Read, Result, Write},
    os::windows::fs::OpenOptionsExt,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};

/// Plume Music's application at Discord (public: it only names the app). Another one can be given when building.
const APP_ID: Option<&str> = Some(match option_env!("PLUME_MUSIC_DISCORD_APP_ID") {
    Some(id) => id,
    None => "1578602200568041634",
});
/// Plume Music's page on Plume's website, for the "Listen on Plume Music" button.
const PAGE: &str = "https://plumeweb.netlify.app/music";
/// Plume Music's own picture, where Discord can fetch it.
const LOGO: &str = "https://raw.githubusercontent.com/shxmacrypto/Plume/main/assets/brand/plume-music-256.png";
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
    pub album: String,
    /// The cover's address on the web (a song from a file has none: Plume Music's picture then).
    pub cover: Option<String>,
    /// When the song started and ends (seconds since 1970), for the progress bar. None: paused.
    pub times: Option<(u64, u64)>,
    /// The https link of the Jam, for the button.
    pub join: Option<String>,
    /// The buttons' words, in the app's language ("Join the Jam", "Listen on Plume Music"; empty: English).
    pub labels: (String, String),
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
        let id = APP_ID.filter(|i| good_id(i))?;
        // (a window driven by a test script never shows anything on the person's own Discord; a test build can talk
        // to a pretended one, on a pipe of the test's)
        if std::env::var_os("PLUME_MUSIC_TEST_PORT").is_some() {
            #[cfg(feature = "test-hook")]
            if let Ok(pipe) = std::env::var("PLUME_MUSIC_DISCORD_PIPE") {
                return Presence::start_on(id, &pipe);
            }
            return None;
        }
        Some(Presence::spawn(id.to_string(), PIPE.to_string()))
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

/// A button's words: Discord takes 32 characters at most (a longer translation is cut), English when there are none.
fn label(s: &str, english: &str) -> String {
    let s = super::proto::clean(s, 32);
    if s.is_empty() { english.to_string() } else { s }
}

/// The Jam's link as Discord can open it: https (in a test build, also the test's own server on this PC).
fn web_link(u: &str) -> bool {
    u.starts_with("https://") || (cfg!(feature = "test-hook") && u.starts_with("http://127.0.0.1:"))
}

fn activity(a: &Activity) -> Value {
    // (Discord takes an https address of at most 256 characters as a picture)
    let assets = match a.cover.as_deref().filter(|u| u.starts_with("https://") && u.len() <= 256 && !u.contains(char::is_whitespace)) {
        Some(cover) => {
            let album = if a.album.trim().is_empty() { "Plume Music".to_string() } else { field(&a.album) };
            json!({ "large_image": cover, "large_text": album, "small_image": LOGO, "small_text": "Plume Music" })
        }
        None => json!({ "large_image": LOGO, "large_text": "Plume Music" }),
    };
    let mut v = json!({ "type": 2, "details": field(&a.title), "instance": false, "assets": assets });
    if !a.artist.trim().is_empty() {
        v["state"] = field(&a.artist).into();
    }
    if let Some((start, end)) = a.times
        && end > start
    {
        v["timestamps"] = json!({ "start": start, "end": end });
    }
    // (Discord shows two buttons at most, to the others: not to the person themself)
    let mut buttons = Vec::new();
    if let Some(u) = a.join.as_deref().filter(|u| super::parse_link(u).is_some() && web_link(u)) {
        buttons.push(json!({ "label": label(&a.labels.0, "Join the Jam"), "url": u }));
    }
    buttons.push(json!({ "label": label(&a.labels.1, "Listen on Plume Music"), "url": PAGE }));
    v["buttons"] = buttons.into();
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

/// Discord already shows this: everything the same, the song's start and end within 2 seconds. (The window says what
/// plays four times a second, its times counted in whole seconds from the song's place: they move by one second back
/// and forth. Told again each time, Discord got a change every 4 seconds of every song, its whole allowance.)
fn same(a: &Option<Activity>, b: &Option<Activity>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            let near = match (a.times, b.times) {
                (Some(x), Some(y)) => x.0.abs_diff(y.0) <= 2 && x.1.abs_diff(y.1) <= 2,
                (x, y) => x == y,
            };
            near && Activity { times: None, ..a.clone() } == Activity { times: None, ..b.clone() }
        }
        (a, b) => a == b,
    }
}

fn run(id: &str, pipe: &str, rx: &Receiver<Option<Activity>>) {
    let mut link: Option<File> = None;
    let mut shown: Option<Activity> = None;
    let mut want: Option<Activity> = None;
    let mut next = Instant::now();
    let mut nonce = 0u64;
    loop {
        let idle = if same(&want, &shown) { Duration::from_secs(3600) } else { next.saturating_duration_since(Instant::now()) };
        match rx.recv_timeout(idle) {
            Ok(a) => {
                want = a;
                continue; // the last of several changes is the one shown
            }
            Err(RecvTimeoutError::Timeout) => {}
            // switched off, or Plume Music closes: Discord takes the activity away when the pipe closes
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if same(&want, &shown) || Instant::now() < next {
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
        let a = Activity {
            title: "T\u{202e}\n".into(),
            artist: "A".repeat(300),
            album: "Album".into(),
            cover: Some("https://lh3.googleusercontent.com/abc=w544-h544".into()),
            times: Some((10, 20)),
            join: Some(link.clone()),
            labels: ("Join the Jam".into(), "Listen on Plume Music".into()),
        };
        let v = activity(&a);
        assert_eq!(
            (v["assets"]["large_image"].as_str(), v["assets"]["large_text"].as_str(), v["assets"]["small_image"].as_str()),
            (Some("https://lh3.googleusercontent.com/abc=w544-h544"), Some("Album"), Some(LOGO))
        );
        // a file's cover is on this PC only, and an address Discord would refuse: Plume Music's picture
        for bad in [None, Some("file:C:\\song.mp3".to_string()), Some("http://x/y.jpg".into()), Some(format!("https://x/{}", "a".repeat(260)))] {
            let v = activity(&Activity { title: "Song".into(), cover: bad, ..Default::default() });
            assert_eq!((v["assets"]["large_image"].as_str(), v["assets"].get("small_image")), (Some(LOGO), None));
        }
        assert!(v["details"].as_str().unwrap().chars().count() >= 2 && v["state"].as_str().unwrap().len() == 120);
        assert_eq!(
            (v["timestamps"]["end"].as_u64(), v["buttons"][0]["url"].as_str(), v["buttons"][0]["label"].as_str()),
            (Some(20), Some(link.as_str()), Some("Join the Jam"))
        );
        assert_eq!((v["buttons"][1]["url"].as_str(), v["buttons"][1]["label"].as_str()), (Some(PAGE), Some("Listen on Plume Music")));
        let v = activity(&Activity { title: "Song".into(), join: Some("https://evil.com/j/abcdefgh2345".into()), times: Some((20, 10)), ..Default::default() });
        // no Jam to join (or a link that is not one): only the way to Plume Music
        assert_eq!((v["buttons"].as_array().map(Vec::len), v["buttons"][0]["url"].as_str()), (Some(1), Some(PAGE)));
        assert!(v.get("timestamps").is_none() && v.get("state").is_none());
        let v = activity(&Activity { title: "Song".into(), join: Some("plume-music://jam/abcdefgh2345".into()), ..Default::default() });
        assert_eq!(v["buttons"].as_array().map(Vec::len), Some(1), "an https link only");
        let v = activity(&Activity { title: "Song".into(), labels: ("Rejoindre la Jam".into(), "Écouter sur Plume Music".into()), ..Default::default() });
        let label = v["buttons"][0]["label"].as_str().unwrap();
        assert!(label == "Écouter sur Plume Music" && label.chars().count() <= 32, "Discord takes 32 characters");
    }

    /// A second more or less in the song's times is not news for Discord; a seek, another song, a pause are.
    #[test]
    fn a_second_more_or_less_is_not_news() {
        let a = Activity { title: "Song".into(), times: Some((1000, 1200)), ..Default::default() };
        let with = |times| Some(Activity { times, ..a.clone() });
        assert!(same(&Some(a.clone()), &with(Some((1001, 1199)))));
        assert!(same(&Some(a.clone()), &with(Some((998, 1202)))));
        assert!(!same(&Some(a.clone()), &with(Some((1010, 1210)))), "a seek");
        assert!(!same(&Some(a.clone()), &with(None)), "no times any more");
        assert!(!same(&Some(a.clone()), &Some(Activity { title: "Other".into(), ..a.clone() })), "another song");
        assert!(!same(&Some(a.clone()), &Some(Activity { join: Some("https://x/j/abcdefgh2345".into()), ..a.clone() })), "a Jam to join");
        assert!(!same(&Some(a.clone()), &None) && !same(&None, &Some(a.clone())) && same(&None, &None), "a pause");
    }

    /// The buttons speak the app's language (Discord shows them to the person's friends), within Discord's 32
    /// characters; no words: English.
    #[test]
    fn the_buttons_in_the_apps_language() {
        let link = format!("{}/j/abcdefgh2345", super::super::SERVER);
        let a = |labels: (&str, &str)| {
            activity(&Activity { title: "Song".into(), join: Some(link.clone()), labels: (labels.0.into(), labels.1.into()), ..Default::default() })
        };
        let words = |v: &Value| v["buttons"].as_array().unwrap().iter().map(|b| b["label"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(words(&a(("Der Jam beitreten", "Auf Plume Music anhören"))), ["Der Jam beitreten", "Auf Plume Music anhören"]);
        assert_eq!(words(&a(("Jam に参加", "Plume Music で聴く"))), ["Jam に参加", "Plume Music で聴く"]);
        assert_eq!(words(&a(("", " \u{202e} "))), ["Join the Jam", "Listen on Plume Music"]);
        let long = a(("Une phrase bien trop longue pour un bouton de Discord", "x\ny"));
        assert_eq!(words(&long), ["Une phrase bien trop longue pour", "x y"]);
        assert!(words(&long).iter().all(|l| l.chars().count() <= 32));
        // a link of this PC is a button only in a test build (and only to the test's own server)
        let local = activity(&Activity { title: "Song".into(), join: Some("http://127.0.0.1:9/j/abcdefgh2345".into()), ..Default::default() });
        assert_eq!(local["buttons"].as_array().map(Vec::len), Some(1));
    }

    /// The real Discord on this PC, the way the app opens it (says hello, shows nothing):
    /// `cargo test -p plume-music discord_is_there -- --ignored`.
    #[test]
    #[ignore]
    fn discord_is_there() {
        assert!(connect(APP_ID.unwrap(), PIPE).is_some(), "Discord answers READY to Plume Music's application");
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
