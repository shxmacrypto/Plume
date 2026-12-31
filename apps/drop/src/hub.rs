//! The server on the local network. Phones open its page (from the QR code), then talk to it with small JSON
//! requests: who they are, what the PC offers, and the files and texts they send. Every API request carries the
//! code from the QR code; a phone seen for the first time waits until the person at the PC lets it in. Once let in,
//! the PC hands that phone a long random key, once, and every later request of that phone must carry it: knowing a
//! phone's id is not enough. Code, id and key travel in headers, never in an address.
//!
//! What this does not change: the page is plain HTTP on the Wi-Fi. Someone who can read the traffic (an open
//! Wi-Fi, a network they control) sees the code and the key go by, and can replay them until "New code" or
//! "Disconnect". The key stops replays of an id alone, and of anything captured before the phone was let in again.
//!
//! One thread per connection, one request per connection. Files are streamed to and from the disk in 64 KB pieces,
//! never held whole in memory. A file cut half way (the phone's screen went dark, the Wi-Fi dropped) is kept a while and
//! goes on from there, both ways: `halves` for what phones send, byte ranges for what they save. Connections that have
//! not shown the code yet have their own small budget (and the oldest of the busiest address gives way to a new one):
//! strangers cannot take the places of the phones.

use crate::{
    http::{self, Request},
    settings::{Kind, load_json, write_json},
    util::{claim_name, free_space, human_size, is_image, mime, now, random_text, safe_name, same_secret, url_encode},
    zip,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    cell::Cell,
    collections::{HashMap, HashSet, VecDeque},
    fs::File,
    io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    net::{IpAddr, Ipv4Addr, Shutdown, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const PAGE: &str = include_str!("web/index.html");
const SCRIPT: &str = include_str!("web/app.js");
const STYLE: &str = include_str!("web/app.css");
const ICON: &[u8] = include_bytes!("../../../assets/brand/plume-drop.svg");

/// A phone polls at least this often while its page is open.
const POLL_WAIT: Duration = Duration::from_secs(20);
/// Seen this recently: connected.
pub const CONNECTED_FOR: Duration = Duration::from_secs(45);
/// A phone waiting for an answer that has gone away for this long is forgotten.
const PENDING_FOR: Duration = Duration::from_secs(90);
/// Devices waiting for the PC's answer: at most this many in all, and this many per address. Anyone with the code
/// could otherwise ask with a new id again and again, each ask bringing the window to the front.
const ASKS_MAX: usize = 16;
const ASKS_PER_ADDRESS: usize = 4;
/// Connections that have not shown the code yet: at most this many in all, and this many per address. A new one
/// always gets in: the oldest of the same address (or of the busiest one) is closed to make room.
const WAITING_MAX: usize = 64;
const WAITING_PER_ADDRESS: usize = 8;
/// Connections that showed the code (the phones' requests, transfers in progress).
const PROVEN_MAX: usize = 64;
/// The request line and headers must all arrive within this time.
const HEAD_TIME: Duration = Duration::from_secs(10);
/// The key the PC gives a phone it let in: 43 letters and digits, about 256 bits.
const KEY_LEN: usize = 43;
/// A ticket of the Save button: good for one download, for this long at most.
const TICKET_FOR: Duration = Duration::from_secs(3600);
/// A received file is refused when the disk would keep less than this free.
pub const FREE_RESERVE: u64 = 2 * 1024 * 1024 * 1024;
/// Wrong codes from one address before it is refused for a while.
const MAX_FAILS: u32 = 30;
const FAIL_WINDOW: Duration = Duration::from_secs(600);
const CHUNK: usize = 64 * 1024;
const TEXT_MAX: u64 = 1024 * 1024;
/// Offers the phones see at most: the newest ones (an older one gives way to a new one), and at most this many files
/// of one drop (the first ones; the window says the rest are left out).
pub const OFFERS_MAX: usize = 60;
/// A transfer's file left in the inbox by a crash is removed at start once it is this old. A transfer in progress
/// keeps its file open, and then no one can remove it (see `receive`): the age is a second guard.
const STALE_PART: Duration = Duration::from_secs(24 * 3600);
/// A file cut on its way waits this long for its phone to come back and send the rest.
const HALF_FOR: Duration = Duration::from_secs(15 * 60);
/// Files cut on their way kept for one phone (the oldest gives way), and uploads finished whose name is remembered (a
/// phone that lost the answer asks for it).
const HALVES_PER_DEVICE: usize = 8;
const ENDED_MAX: usize = 200;
/// When the window closes, how long it waits at most for the uploads to stop, and for a file whose last byte is here to
/// take its name (Windows gives a program about 5 s when the session ends).
const CLOSE_WAIT: Duration = Duration::from_secs(3);
/// How long the window waits for the disk to remove the beginnings of files (it goes on by itself after that).
const REMOVE_WAIT: Duration = Duration::from_secs(1);
/// Why Windows keeps the PC awake during a transfer.
const APP: &str = "Plume Drop";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevState {
    /// Waits for the person at the PC.
    Pending,
    Allowed,
    /// Refused this time; the phone may ask again.
    Refused,
    /// Disconnected from the PC; the phone may ask again.
    Revoked,
}

impl DevState {
    pub fn word(self) -> &'static str {
        match self {
            DevState::Pending => "pending",
            DevState::Allowed => "allowed",
            DevState::Refused => "refused",
            DevState::Revoked => "revoked",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub state: DevState,
    pub seen: Instant,
    pub ip: Option<IpAddr>,
    asked: Instant,
    /// The key the PC gave it when it was let in (None: never let in).
    key: Option<String>,
    /// Its key waits to be handed out (once, in the next answer to that device).
    fresh: bool,
}

/// A device let in once: it comes back without asking, with the key it was given.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Known {
    pub id: String,
    pub name: String,
    pub added: u64,
    /// Empty in the files of versions before keys: such a device is asked about again.
    #[serde(default)]
    pub key: String,
}

/// How a request's device proves itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Proof {
    /// With the key the PC gave it.
    Key,
    /// Without a key, and none is due yet: a device not let in, or let in a moment ago (its key is on its way).
    NoKey,
    /// A wrong key, a key where none was given, or none where one was: the page starts again as a new device.
    Wrong,
}

/// One download of one offer, by one device: what the Save button links to (a browser's link carries no header).
struct Ticket {
    device: String,
    offer: u64,
    at: Instant,
    /// The download it was good for has started, from this address: it only opens the rest of the same file now.
    used: Option<Option<IpAddr>>,
    /// The whole file went through once: said once to the window.
    saved: bool,
}

/// A file a phone began to send: `id` is the phone's name for this sending, the same when it goes on after a cut.
struct Half {
    device: String,
    id: String,
    /// The line of the window.
    line: u64,
    name: String,
    folder: PathBuf,
    size: u64,
    got: u64,
    tmp: PathBuf,
    /// Open while it waits: nobody else can remove it or put another in its place. None while bytes arrive.
    file: Option<File>,
    /// The connection that brings the bytes now, to close it when the phone comes back by another one (None once the
    /// last byte is here: only the disk is waited for then).
    live: Option<TcpStream>,
    since: Instant,
    /// The phone cancelled: the bytes go.
    cancelled: bool,
}

/// What `begin` found for an upload.
enum Begin {
    Go(Box<Half>),
    /// The phone and the PC do not agree on where the file stopped: it goes on from here.
    From(u64),
    /// This sending is over: the name the file has here.
    Ended(String),
    Space,
    /// The window is closing, or the phone cancelled this sending, or was disconnected, before its first byte was taken.
    Cut,
    /// The inbox cannot be made, or the file cannot be written there.
    Folder,
}

/// What a download is for.
#[derive(Clone, Copy)]
enum Aim<'a> {
    /// The small picture on the phone's page: not a save.
    Preview,
    Save,
    /// A save by the link of the Save button: its ticket.
    Ticket(&'a str),
}

/// What the PC offers to the phones.
#[derive(Clone, Debug)]
pub struct Offer {
    pub id: u64,
    pub kind: Kind,
    pub name: String,
    pub path: Option<PathBuf>,
    pub size: u64,
    pub at: u64,
    /// A folder, sent as one ZIP made while it is sent (`path` is the folder, `name` "Holiday.zip").
    pub folder: bool,
}

/// What the window hears from the server (from its threads).
#[derive(Debug)]
pub enum HubEvent {
    /// A new device asks to connect.
    Ask {
        device: String,
        name: String,
    },
    /// The device list changed.
    Devices,
    Incoming {
        id: u64,
        name: String,
        size: u64,
        device: String,
    },
    Progress {
        id: u64,
        done: u64,
    },
    Received {
        id: u64,
        path: PathBuf,
    },
    Failed {
        id: u64,
    },
    /// The phone left before the end: what came is kept a while, and the rest may follow.
    Waiting {
        id: u64,
    },
    /// A file refused before it came: the disk would be (nearly) full.
    NoSpace {
        name: String,
        size: u64,
    },
    /// A file refused before it came: the folder for received files cannot be opened (an unplugged drive…).
    NoFolder {
        name: String,
    },
    Text {
        id: u64,
        text: String,
        device: String,
    },
    /// A phone saved something the PC offered (`done`: the whole file went through).
    Saved {
        offer: u64,
        device: String,
        done: bool,
    },
}

/// A device as the window lists it.
#[derive(Clone, Debug)]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub state: DevState,
    pub connected: bool,
    pub known: bool,
}

struct Inner {
    token: String,
    folder: PathBuf,
    devices: HashMap<String, Device>,
    known: Vec<Known>,
    known_file: PathBuf,
    /// The file of the known devices could not be read: nothing is written over it.
    known_hold: bool,
    offers: Vec<Offer>,
    /// Grows at each change the phones must hear about; starts at the clock so it keeps growing across launches.
    rev: u64,
    /// The last number given to an offer or to something received. It starts at the clock too: a phone's page left open
    /// lives longer than a launch, and tells one offer from another by this number alone.
    next: u64,
    fails: HashMap<IpAddr, (u32, Instant)>,
    pc: String,
    tickets: HashMap<String, Ticket>,
    /// Bytes the uploads in progress still have to bring (counted against the free space; what is written already is no
    /// longer free).
    incoming: u64,
    /// Uploads that can go on after a cut: those running and those waiting for their phone.
    halves: Vec<Half>,
    /// Uploads finished lately: (device, the phone's name for the sending, the file's name here).
    ended: VecDeque<(String, String, String)>,
    /// Uploads that wait for the disk before they are in `halves`, by connection: (device, the phone's name for the
    /// sending, cancelled meanwhile).
    asking: HashMap<u64, (String, String, bool)>,
    /// Offers the person stopped: the phones that are saving them stop too. (Those that only gave way to newer ones are
    /// saved to their end.)
    stopped: HashSet<u64>,
    /// The window is closing: nothing new comes in, and what is cut is not kept. The files that became whole since then.
    closing: bool,
    whole: Vec<(u64, PathBuf)>,
}

/// A connection that has not shown the code yet.
struct Door {
    conn: u64,
    ip: IpAddr,
    stream: TcpStream,
}

#[derive(Default)]
struct Doors {
    waiting: Vec<Door>,
    proven: usize,
}

/// One connection, as its thread knows it.
struct Conn {
    id: u64,
    ip: Option<IpAddr>,
    proven: Cell<bool>,
    stream: Option<TcpStream>,
}

pub struct Hub {
    inner: Mutex<Inner>,
    cv: Condvar,
    notify: Box<dyn Fn(HubEvent) + Send + Sync>,
    doors: Mutex<Doors>,
    next_conn: AtomicU64,
    /// Held by a test: a disk that does not answer.
    #[cfg(test)]
    disk: Mutex<()>,
}

/// The socket, with a time limit for the whole head of the request: a stranger who sends nothing, or a byte now and
/// then, does not keep the connection for long.
struct Timed {
    s: TcpStream,
    until: Option<Instant>,
}

impl Read for Timed {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let Some(until) = self.until {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.s.set_read_timeout(Some(left))?;
        }
        self.s.read(buf)
    }
}

/// Closes a connection another thread may be reading: `shutdown` alone does not wake a read that waits already.
fn close_now(s: &TcpStream) {
    use std::os::windows::io::AsRawSocket;
    use windows::Win32::{Foundation::HANDLE, System::IO::CancelIoEx};
    let _ = s.shutdown(Shutdown::Both);
    // SAFETY: the socket is open for as long as `s` is borrowed; without a structure, every read of it is cancelled.
    let _ = unsafe { CancelIoEx(HANDLE(s.as_raw_socket() as *mut _), None) };
}

fn valid_device_id(id: &str) -> bool {
    (16..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn clean_device_name(name: &str) -> String {
    let n: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
    let n = n.trim().to_string();
    if n.is_empty() { "Device".into() } else { n }
}

impl Inner {
    fn bump(&mut self) {
        self.rev += 1;
    }

    fn save_known(&self) {
        if !self.known_hold {
            write_json(&self.known_file, &self.known);
        }
    }

    /// A request from device `id`: its state now, and whether the PC must be asked.
    fn touch(&mut self, id: &str, name: Option<&str>, ip: Option<IpAddr>, retry: bool) -> (DevState, bool) {
        let now = Instant::now();
        let known = self.known.iter().find(|k| k.id == id).cloned();
        let mut ask = false;
        let mut changed = false;
        let dev = self.devices.entry(id.to_string()).or_insert_with(|| {
            changed = true;
            let (state, label, key) = match &known {
                Some(k) => (DevState::Allowed, k.name.clone(), Some(k.key.clone())),
                None => {
                    ask = true;
                    (DevState::Pending, clean_device_name(name.unwrap_or("")), None)
                }
            };
            Device { id: id.to_string(), name: label, state, seen: now, ip, asked: now, key, fresh: false }
        });
        dev.seen = now;
        dev.ip = ip;
        if let Some(n) = name {
            let n = clean_device_name(n);
            if n != dev.name {
                dev.name = n;
                changed = true;
            }
        }
        if retry && matches!(dev.state, DevState::Refused | DevState::Revoked) && now.duration_since(dev.asked) > Duration::from_secs(3) {
            dev.state = DevState::Pending;
            dev.asked = now;
            ask = true;
            changed = true;
        }
        let state = dev.state;
        let label = dev.name.clone();
        if let Some(k) = self.known.iter_mut().find(|k| k.id == id)
            && k.name != label
        {
            k.name = label;
            self.save_known();
        }
        if changed {
            self.bump();
        }
        (state, ask)
    }

    /// The hello of device `id` would ask the PC, and too many devices (in all, or from its address) already wait for
    /// an answer: it is told to come back later.
    fn too_many_asks(&self, id: &str, ip: Option<IpAddr>, retry: bool) -> bool {
        let would_ask = match self.devices.get(id) {
            Some(d) => retry && matches!(d.state, DevState::Refused | DevState::Revoked),
            None => !self.known.iter().any(|k| k.id == id),
        };
        if !would_ask {
            return false;
        }
        let waiting: Vec<&Device> = self.devices.values().filter(|d| d.state == DevState::Pending && d.seen.elapsed() < PENDING_FOR).collect();
        waiting.len() >= ASKS_MAX || waiting.iter().filter(|d| d.ip == ip).count() >= ASKS_PER_ADDRESS
    }

    /// Any other request from device `id`: its state, if it said hello before (or was let in on an earlier launch).
    /// Never asks the PC.
    fn seen(&mut self, id: &str, ip: Option<IpAddr>) -> Option<DevState> {
        if let Some(d) = self.devices.get_mut(id) {
            d.seen = Instant::now();
            d.ip = ip;
            return Some(d.state);
        }
        let k = self.known.iter().find(|k| k.id == id)?.clone();
        let now = Instant::now();
        self.devices
            .insert(id.to_string(), Device { id: k.id, name: k.name, state: DevState::Allowed, seen: now, ip, asked: now, key: Some(k.key), fresh: false });
        self.bump();
        Some(DevState::Allowed)
    }

    /// Does the request's key fit the device it names? (Compared in a time that tells nothing about the key.)
    fn proof(&self, id: &str, key: &str) -> Proof {
        let dev = self.devices.get(id);
        // disconnected: its key no longer counts, whatever it sends; it hears it was disconnected and may ask again
        if dev.is_some_and(|d| d.state == DevState::Revoked) {
            return Proof::NoKey;
        }
        let expected = dev.and_then(|d| d.key.as_deref()).or_else(|| self.known.iter().find(|k| k.id == id).map(|k| k.key.as_str()));
        match expected {
            Some(k) if !key.is_empty() => {
                if same_secret(key, k) {
                    Proof::Key
                } else {
                    Proof::Wrong
                }
            }
            Some(_) if dev.is_some_and(|d| d.fresh) => Proof::NoKey,
            Some(_) => Proof::Wrong,
            None if key.is_empty() => Proof::NoKey,
            None => Proof::Wrong,
        }
    }

    /// The key of a device let in a moment ago, for the answer that hands it out (once).
    fn take_key(&mut self, id: &str) -> Option<String> {
        let d = self.devices.get_mut(id)?;
        if !d.fresh || d.state != DevState::Allowed {
            return None;
        }
        d.fresh = false;
        d.key.clone()
    }

    /// The answer carrying the key did not leave: the next one carries it.
    fn give_back(&mut self, id: &str) {
        if let Some(d) = self.devices.get_mut(id) {
            d.fresh = true;
        }
    }

    fn answer(&mut self, id: &str, allow: bool) -> bool {
        let Some(d) = self.devices.get_mut(id) else { return false };
        if d.state != DevState::Pending {
            return false;
        }
        d.state = if allow { DevState::Allowed } else { DevState::Refused };
        d.asked = Instant::now();
        if allow {
            // a device let in again after a Disconnect keeps the key it holds; a new one gets its own
            if d.key.is_none() {
                d.key = Some(random_text(KEY_LEN));
                d.fresh = true;
            }
            let (name, key) = (d.name.clone(), d.key.clone().unwrap_or_default());
            self.known.retain(|k| k.id != id);
            self.known.push(Known { id: id.to_string(), name, added: now(), key });
            self.save_known();
        }
        self.bump();
        true
    }

    /// The ticket of device `device` for offer `offer` (the same until it is used).
    fn ticket(&mut self, device: &str, offer: u64) -> String {
        if let Some((t, _)) = self.tickets.iter().find(|(_, t)| t.used.is_none() && t.device == device && t.offer == offer && t.at.elapsed() < TICKET_FOR) {
            return t.clone();
        }
        let t = random_text(32);
        self.tickets.insert(t.clone(), Ticket { device: device.to_string(), offer, at: Instant::now(), used: None, saved: false });
        t
    }

    /// Tickets of offers withdrawn, of devices no longer let in, or too old, are gone.
    fn tidy_tickets(&mut self) {
        let (offers, devices) = (&self.offers, &self.devices);
        self.tickets.retain(|_, t| {
            t.at.elapsed() < TICKET_FOR && offers.iter().any(|o| o.id == t.offer) && devices.get(&t.device).is_some_and(|d| d.state == DevState::Allowed)
        });
    }

    fn revoke(&mut self, id: &str) {
        let before = self.known.len();
        self.known.retain(|k| k.id != id);
        if self.known.len() != before {
            self.save_known();
        }
        if let Some(d) = self.devices.get_mut(id) {
            d.state = DevState::Revoked;
            d.asked = Instant::now();
            // its key is cancelled: let in again, it gets a new one
            d.key = None;
            d.fresh = false;
        }
        self.tickets.retain(|_, t| t.device != id);
        // (a file that waits for its next byte would not notice for a minute: its connection is closed)
        self.halves.iter().filter(|h| h.device == id).filter_map(|h| h.live.as_ref()).for_each(close_now);
        // (its files that still wait for the disk do not begin)
        self.asking.values_mut().filter(|(d, _, _)| d == id).for_each(|(_, _, cancelled)| *cancelled = true);
        self.bump();
    }

    /// Is the device still let in, with the key it had when a transfer started?
    fn still_in(&self, id: &str, key: Option<&str>) -> bool {
        self.devices.get(id).is_some_and(|d| d.state == DevState::Allowed && d.key.as_deref() == key)
    }

    /// The same, asked again and again while the bytes go through: they are a sign of life (a phone's page sleeps when its
    /// screen is dark, and its download goes on).
    fn goes_on(&mut self, id: &str, key: Option<&str>) -> bool {
        let ok = self.still_in(id, key);
        if ok && let Some(d) = self.devices.get_mut(id) {
            d.seen = Instant::now();
        }
        ok
    }

    /// Where the sending `up` of a device, that would go on from byte `at`, is in `halves` (None: it is new). Err: what the
    /// phone is told instead.
    fn half_at(&self, device: &str, up: &str, at: u64, size: u64) -> Result<Option<usize>, Begin> {
        if self.closing {
            return Err(Begin::Cut);
        }
        if up.is_empty() {
            return if at > 0 { Err(Begin::From(0)) } else { Ok(None) };
        }
        if let Some((_, _, name)) = self.ended.iter().find(|(d, u, _)| d == device && u == up) {
            return Err(Begin::Ended(name.clone()));
        }
        match self.halves.iter().position(|h| h.device == device && h.id == up) {
            Some(k) => {
                let h = &self.halves[k];
                if h.file.is_none() || h.size != size || h.got != at { Err(Begin::From(h.got)) } else { Ok(Some(k)) }
            }
            None if at > 0 => Err(Begin::From(0)),
            None => Ok(None),
        }
    }

    fn views(&self) -> Vec<DeviceView> {
        let mut out: Vec<DeviceView> = self
            .devices
            .values()
            .filter(|d| matches!(d.state, DevState::Allowed | DevState::Pending))
            .map(|d| DeviceView {
                id: d.id.clone(),
                name: d.name.clone(),
                state: d.state,
                connected: d.seen.elapsed() < CONNECTED_FOR,
                known: self.known.iter().any(|k| k.id == d.id),
            })
            .collect();
        for k in &self.known {
            if !self.devices.contains_key(&k.id) {
                out.push(DeviceView { id: k.id.clone(), name: k.name.clone(), state: DevState::Allowed, connected: false, known: true });
            }
        }
        out.sort_by(|a, b| b.connected.cmp(&a.connected).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        out
    }

    /// Too many wrong codes from this address lately.
    fn blocked(&mut self, ip: Option<IpAddr>) -> bool {
        let Some(ip) = ip else { return false };
        match self.fails.get(&ip) {
            Some((n, since)) if since.elapsed() < FAIL_WINDOW => *n >= MAX_FAILS,
            Some(_) => {
                self.fails.remove(&ip);
                false
            }
            None => false,
        }
    }

    fn failed(&mut self, ip: Option<IpAddr>) {
        if let Some(ip) = ip {
            let e = self.fails.entry(ip).or_insert((0, Instant::now()));
            if e.1.elapsed() >= FAIL_WINDOW {
                *e = (0, Instant::now());
            }
            e.0 += 1;
        }
        if self.fails.len() > 1000 {
            self.fails.clear();
        }
    }
}

impl Hub {
    pub fn new(token: String, folder: PathBuf, known_file: PathBuf, notify: impl Fn(HubEvent) + Send + Sync + 'static) -> Arc<Hub> {
        // (on a thread of its own: the folder may be on a disk that sleeps, or on a network that is gone)
        let inbox = folder.clone();
        let _ = std::thread::Builder::new().spawn(move || clean_parts(&inbox));
        let (mut known, known_hold): (Vec<Known>, bool) = load_json(&known_file);
        // a device let in by a version before keys proved itself with its id alone: it is asked about again
        let before = known.len();
        known.retain(|k| k.key.len() == KEY_LEN);
        if known.len() != before && !known_hold {
            write_json(&known_file, &known);
        }
        let pc = std::env::var("COMPUTERNAME").ok().filter(|n| !n.is_empty()).unwrap_or_else(|| "PC".into());
        let rev = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(1);
        Arc::new(Hub {
            inner: Mutex::new(Inner {
                token,
                folder,
                devices: HashMap::new(),
                known,
                known_file,
                known_hold,
                offers: Vec::new(),
                rev,
                next: rev,
                fails: HashMap::new(),
                pc,
                tickets: HashMap::new(),
                incoming: 0,
                halves: Vec::new(),
                ended: VecDeque::new(),
                asking: HashMap::new(),
                stopped: HashSet::new(),
                closing: false,
                whole: Vec::new(),
            }),
            cv: Condvar::new(),
            notify: Box::new(notify),
            doors: Mutex::new(Doors::default()),
            next_conn: AtomicU64::new(1),
            #[cfg(test)]
            disk: Mutex::new(()),
        })
    }

    fn doors(&self) -> MutexGuard<'_, Doors> {
        self.doors.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A new connection gets in, always: if its address (or all strangers together) already hold their share, the
    /// oldest connection of that address (or of the busiest one) that has not shown the code is closed.
    fn admit(&self, stream: &TcpStream, ip: IpAddr) -> u64 {
        let conn = self.next_conn.fetch_add(1, Ordering::Relaxed);
        let mut d = self.doors();
        let same = d.waiting.iter().filter(|w| w.ip == ip).count();
        let victim = if same >= WAITING_PER_ADDRESS {
            d.waiting.iter().position(|w| w.ip == ip)
        } else if d.waiting.len() >= WAITING_MAX {
            let mut count: HashMap<IpAddr, usize> = HashMap::new();
            for w in &d.waiting {
                *count.entry(w.ip).or_default() += 1;
            }
            let most = count.values().copied().max().unwrap_or(0);
            d.waiting.iter().position(|w| count[&w.ip] == most)
        } else {
            None
        };
        if let Some(i) = victim {
            let w = d.waiting.remove(i);
            close_now(&w.stream);
        }
        if let Ok(s) = stream.try_clone() {
            d.waiting.push(Door { conn, ip, stream: s });
        }
        conn
    }

    /// The request showed the code: it no longer counts among the strangers' connections, and is never closed to
    /// make room. False if it was closed already, or if too many such requests are running.
    fn prove(&self, c: &Conn) -> bool {
        if c.proven.get() {
            return true;
        }
        let mut d = self.doors();
        let Some(i) = d.waiting.iter().position(|w| w.conn == c.id) else { return false };
        if d.proven >= PROVEN_MAX {
            return false;
        }
        d.waiting.remove(i);
        d.proven += 1;
        c.proven.set(true);
        true
    }

    fn leave(&self, c: &Conn) {
        let mut d = self.doors();
        d.waiting.retain(|w| w.conn != c.id);
        if c.proven.get() {
            d.proven = d.proven.saturating_sub(1);
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // a thread that panicked holding the lock leaves the data usable
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// After a change the phones must see: wake their waiting requests.
    fn changed(&self) {
        self.cv.notify_all();
    }

    /// Starts listening: `port` if free, else one of the next ten, else any. Returns the port.
    pub fn start(self: &Arc<Self>, ip: IpAddr, port: u16) -> io::Result<u16> {
        let listener = (0..10u16)
            .filter_map(|k| port.checked_add(k))
            .chain(Some(0))
            .find_map(|p| TcpListener::bind((ip, p)).ok())
            .ok_or_else(|| io::Error::other("no port"))?;
        let port = listener.local_addr()?.port();
        let hub = self.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let ip = stream.peer_addr().map(|a| a.ip()).unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
                let conn = Conn { id: hub.admit(&stream, ip), ip: Some(ip), proven: Cell::new(false), stream: stream.try_clone().ok() };
                let h = hub.clone();
                let id = conn.id;
                let started = std::thread::Builder::new().spawn(move || {
                    let _ = h.serve(stream, &conn);
                    h.leave(&conn);
                });
                if started.is_err() {
                    hub.leave(&Conn { id, ip: None, proven: Cell::new(false), stream: None });
                }
            }
        });
        Ok(port)
    }

    pub fn next_id(&self) -> u64 {
        let mut i = self.lock();
        i.next += 1;
        i.next
    }

    pub fn set_token(&self, token: &str) {
        self.lock().token = token.to_string();
        self.changed();
    }

    pub fn set_folder(&self, folder: &Path) {
        self.lock().folder = folder.to_path_buf();
    }

    pub fn answer(&self, id: &str, allow: bool) -> bool {
        let ok = self.lock().answer(id, allow);
        self.changed();
        ok
    }

    pub fn revoke(&self, id: &str) {
        self.lock().revoke(id);
        self.changed();
        self.drop_halves(|h| h.device == id);
        (self.notify)(HubEvent::Devices);
    }

    pub fn devices(&self) -> Vec<DeviceView> {
        self.lock().views()
    }

    pub fn device_name(&self, id: &str) -> Option<String> {
        self.lock().devices.get(id).map(|d| d.name.clone())
    }

    /// Phones that wait for an answer and have gone away are forgotten (true if some were), and the beginnings of files
    /// whose phone did not come back.
    pub fn prune(&self) -> bool {
        self.drop_halves(|h| h.since.elapsed() >= HALF_FOR);
        let mut i = self.lock();
        let before = i.devices.len();
        i.devices.retain(|_, d| match d.state {
            DevState::Pending => d.seen.elapsed() < PENDING_FOR,
            _ => d.seen.elapsed() < Duration::from_secs(3600),
        });
        let changed = i.devices.len() != before;
        if changed {
            i.bump();
        }
        changed
    }

    /// Offers files to the phones: the first OFFERS_MAX of `paths` that are files (the rest are left out, the caller
    /// says so). Returns the offers made.
    pub fn offer_files(&self, paths: &[PathBuf]) -> Vec<Offer> {
        // (read before the lock: a slow disk does not hold the phones)
        let files: Vec<(&PathBuf, std::fs::Metadata)> =
            paths.iter().filter_map(|p| Some((p, std::fs::metadata(p).ok()?))).filter(|(_, m)| m.is_file()).take(OFFERS_MAX).collect();
        let mut out = Vec::new();
        {
            let mut i = self.lock();
            for (p, meta) in files {
                i.next += 1;
                let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
                let o = Offer { id: i.next, kind: Kind::File, name, path: Some(p.clone()), size: meta.len(), at: now(), folder: false };
                i.offers.push(o.clone());
                out.push(o);
            }
            let extra = i.offers.len().saturating_sub(OFFERS_MAX);
            i.offers.drain(..extra);
            i.bump();
        }
        self.changed();
        out
    }

    /// Offers a folder to the phones, as one ZIP (`walked`: the folder as it was read, for its name and size; each
    /// download reads it again).
    pub fn offer_folder(&self, path: &Path, walked: &zip::Tree) -> Offer {
        let o = {
            let mut i = self.lock();
            i.next += 1;
            let o =
                Offer { id: i.next, kind: Kind::File, name: walked.zip_name(), path: Some(path.to_path_buf()), size: walked.len(), at: now(), folder: true };
            i.offers.push(o.clone());
            let extra = i.offers.len().saturating_sub(OFFERS_MAX);
            i.offers.drain(..extra);
            i.bump();
            o
        };
        self.changed();
        o
    }

    pub fn offer_text(&self, text: &str) -> Offer {
        let o = {
            let mut i = self.lock();
            i.next += 1;
            let kind = if crate::util::is_link(text) { Kind::Link } else { Kind::Text };
            let o = Offer { id: i.next, kind, name: text.trim().to_string(), path: None, size: text.len() as u64, at: now(), folder: false };
            i.offers.push(o.clone());
            let extra = i.offers.len().saturating_sub(OFFERS_MAX);
            i.offers.drain(..extra);
            i.bump();
            o
        };
        self.changed();
        o
    }

    /// What the phones are offered now (older offers give way to new ones past OFFERS_MAX).
    pub fn offer_ids(&self) -> Vec<u64> {
        self.lock().offers.iter().map(|o| o.id).collect()
    }

    /// No longer offered, and no longer saved by a phone that has begun to.
    pub fn withdraw(&self, id: u64) {
        let mut i = self.lock();
        i.offers.retain(|o| o.id != id);
        i.stopped.insert(id);
        i.bump();
        drop(i);
        self.changed();
    }

    // ───────────────────────── requests ─────────────────────────

    fn serve(&self, stream: TcpStream, conn: &Conn) -> io::Result<()> {
        stream.set_write_timeout(Some(Duration::from_secs(60)))?;
        let _ = stream.set_nodelay(true);
        let raw = stream.try_clone()?;
        let mut reader = BufReader::with_capacity(CHUNK, Timed { s: stream.try_clone()?, until: Some(Instant::now() + HEAD_TIME) });
        let mut out = BufWriter::with_capacity(CHUNK, stream);
        let Some(req) = http::read_head(&mut reader)? else { return Ok(()) };
        // the body (a file) may take its time: the usual limit between two pieces
        reader.get_mut().until = None;
        // (on the socket that is read: Windows keeps the limit of each copy apart)
        reader.get_ref().s.set_read_timeout(Some(Duration::from_secs(60)))?;
        let r = self.route(&req, &mut reader, &mut out, conn);
        let _ = out.flush();
        drop(out);
        // An answer sent before the body was read (wrong code, refused device): closing with unread data would reset
        // the connection, and the phone could lose the answer. Say we are done, then read what is left (a little).
        let _ = raw.shutdown(std::net::Shutdown::Write);
        let _ = reader.get_ref().s.set_read_timeout(Some(Duration::from_secs(2)));
        let mut buf = [0u8; 16 * 1024];
        let mut left: usize = 4 * 1024 * 1024;
        while left > 0 {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => left = left.saturating_sub(n),
            }
        }
        r
    }

    fn route(&self, req: &Request, body: &mut impl Read, w: &mut impl Write, conn: &Conn) -> io::Result<()> {
        let ip = conn.ip;
        let page_headers = [(
            "Content-Security-Policy",
            "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'".to_string(),
        )];
        match (req.method.as_str(), req.path.as_str()) {
            // the page itself holds nothing secret: the code stays after # in the address, which browsers never send
            ("GET", "/" | "/index.html") => return http::respond(w, 200, "text/html; charset=utf-8", PAGE.as_bytes(), &page_headers),
            ("GET", "/app.js") => return http::respond(w, 200, "text/javascript; charset=utf-8", SCRIPT.as_bytes(), &[]),
            ("GET", "/app.css") => return http::respond(w, 200, "text/css; charset=utf-8", STYLE.as_bytes(), &[]),
            ("GET", "/icon.svg") => return http::respond(w, 200, "image/svg+xml", ICON, &[]),
            (_, p) if !p.starts_with("/api/") => return http::respond(w, 404, "text/plain", b"Not found", &[]),
            ("GET", p) if p.starts_with("/api/dl/") => return self.ticket_download(req, w, p, conn),
            _ => {}
        }
        // every API request: the code, then the device and its key, in headers only (an address is kept in the
        // browser's history and download list, a header is not)
        let token = req.header("x-drop-token").unwrap_or("");
        let good = {
            let mut i = self.lock();
            if i.blocked(ip) {
                drop(i);
                return http::json(w, 429, &json!({ "status": "busy" }));
            }
            let good = same_secret(token, &i.token);
            if !good {
                i.failed(ip);
            }
            good
        };
        if !good {
            // slows down guessing (the code has 131 bits anyway)
            std::thread::sleep(Duration::from_millis(300));
            return http::json(w, 401, &json!({ "status": "badcode" }));
        }
        let device = req.header("x-drop-device").unwrap_or("").to_string();
        if !valid_device_id(&device) {
            return http::json(w, 400, &json!({ "status": "nodevice" }));
        }
        let proof = {
            let mut i = self.lock();
            let proof = i.proof(&device, req.header("x-drop-key").unwrap_or(""));
            if proof == Proof::Wrong {
                i.failed(ip);
            }
            proof
        };
        if proof == Proof::Wrong {
            // the page forgets this id and its key, and asks again as a new device
            return http::json(w, 403, &json!({ "status": "rekey" }));
        }
        if !self.prove(conn) {
            return http::json(w, 503, &json!({ "status": "busy" }));
        }
        match (req.method.as_str(), req.path.as_str()) {
            ("POST", "/api/hello") => self.hello(req, body, w, &device, ip),
            ("GET", "/api/poll") => self.poll(req, w, &device, ip),
            (method, path) => {
                let state = self.lock().seen(&device, ip);
                // sending, receiving and saving: only with the key
                if state != Some(DevState::Allowed) || proof != Proof::Key {
                    return http::json(w, 403, &json!({ "status": state.map_or("unknown", DevState::word) }));
                }
                let name = self.device_name(&device).unwrap_or_default();
                match (method, path) {
                    ("POST", "/api/upload") => self.upload(req, body, w, &name, &device, conn),
                    ("GET", "/api/upload") => self.upload_at(req, w, &device),
                    ("POST", "/api/upload/cancel") => self.upload_cancel(req, w, &device),
                    ("POST", "/api/text") => self.text(req, body, w, &name),
                    ("GET", p) if p.starts_with("/api/file/") => {
                        let id: u64 = p.trim_start_matches("/api/file/").parse().unwrap_or(0);
                        let aim = if req.param("inline") == Some("1") { Aim::Preview } else { Aim::Save };
                        if self.download(req, w, id, &name, &device, aim)? {
                            (self.notify)(HubEvent::Saved { offer: id, device: name, done: true });
                        }
                        Ok(())
                    }
                    _ => http::json(w, 404, &json!({ "status": "notfound" })),
                }
            }
        }
    }

    /// The Save button's link: a ticket, good once, for one offer and the device it was given to. A browser whose
    /// download was cut asks the same link for the rest: from the same address, and only past the beginning.
    fn ticket_download(&self, req: &Request, w: &mut impl Write, path: &str, conn: &Conn) -> io::Result<()> {
        let ticket = path.trim_start_matches("/api/dl/");
        let rest = req.header("range").and_then(first_byte).is_some_and(|b| b > 0);
        let found = {
            let mut i = self.lock();
            if i.blocked(conn.ip) {
                drop(i);
                return http::json(w, 429, &json!({ "status": "busy" }));
            }
            i.tidy_tickets();
            let ok = match i.tickets.get_mut(ticket) {
                Some(t) if t.used.is_none() => {
                    t.used = Some(conn.ip);
                    Some((t.offer, t.device.clone(), true))
                }
                Some(t) if rest && t.used == Some(conn.ip) => Some((t.offer, t.device.clone(), false)),
                _ => None,
            };
            match ok {
                Some((offer, device, first)) => {
                    if first {
                        // the device's page hears of it at once, with a new ticket for the next save
                        i.bump();
                    }
                    Some((offer, i.devices.get(&device).map(|d| d.name.clone()).unwrap_or_default(), device, first))
                }
                None => {
                    i.failed(conn.ip);
                    None
                }
            }
        };
        let Some((offer, name, device, first)) = found else { return http::json(w, 404, &json!({ "status": "gone" })) };
        if first {
            self.changed();
        }
        if !self.prove(conn) {
            return http::json(w, 503, &json!({ "status": "busy" }));
        }
        let to_the_end = self.download(req, w, offer, &name, &device, Aim::Ticket(ticket))?;
        // (a browser may fetch one file in several pieces: it is one save)
        if to_the_end && self.lock().tickets.get_mut(ticket).is_none_or(|t| !std::mem::replace(&mut t.saved, true)) {
            (self.notify)(HubEvent::Saved { offer, device: name, done: true });
        }
        Ok(())
    }

    fn after_touch(&self, device: &str, ask: bool) {
        if ask {
            let name = self.device_name(device).unwrap_or_default();
            (self.notify)(HubEvent::Ask { device: device.to_string(), name });
            (self.notify)(HubEvent::Devices);
            self.changed();
        }
    }

    fn hello(&self, req: &Request, body: &mut impl Read, w: &mut impl Write, device: &str, ip: Option<IpAddr>) -> io::Result<()> {
        let v: serde_json::Value = http::read_body(body, req, 4096).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let name = v["name"].as_str();
        let retry = v["retry"].as_bool().unwrap_or(false);
        let touched = {
            let mut i = self.lock();
            if i.too_many_asks(device, ip, retry) { None } else { Some(i.touch(device, name, ip, retry)) }
        };
        // the page shows "busy" and says hello again a little later
        let Some((state, ask)) = touched else { return http::json(w, 429, &json!({ "status": "busy" })) };
        self.after_touch(device, ask);
        if !ask {
            (self.notify)(HubEvent::Devices);
        }
        let (pc, key) = {
            let mut i = self.lock();
            (i.pc.clone(), i.take_key(device))
        };
        let mut v = json!({ "status": state.word(), "pc": pc });
        if let Some(k) = &key {
            v["key"] = json!(k);
        }
        self.send_with_key(w, &v, device, key.is_some())
    }

    /// An answer that may hand out the device's key: if it could not be sent, the next answer carries the key.
    fn send_with_key(&self, w: &mut impl Write, v: &serde_json::Value, device: &str, has_key: bool) -> io::Result<()> {
        let r = http::json(w, 200, v).and_then(|_| w.flush());
        if r.is_err() && has_key {
            self.lock().give_back(device);
        }
        r
    }

    /// Waits (up to 20 s) for something newer than `since`, then tells the device where it stands and what is offered.
    fn poll(&self, req: &Request, w: &mut impl Write, device: &str, ip: Option<IpAddr>) -> io::Result<()> {
        let since: u64 = req.param("since").and_then(|s| s.parse().ok()).unwrap_or(0);
        if self.lock().seen(device, ip).is_none() {
            // only the page's hello asks the PC: the page says hello again
            return http::json(w, 200, &json!({ "status": "unknown", "rev": 0 }));
        }
        let guard = self.lock();
        let (mut i, _) =
            self.cv.wait_timeout_while(guard, POLL_WAIT, |i| since != 0 && since >= i.rev && since <= i.rev + 1_000_000).unwrap_or_else(|e| e.into_inner());
        let state = i.devices.get(device).map_or(DevState::Pending, |d| d.state);
        if let Some(d) = i.devices.get_mut(device) {
            d.seen = Instant::now();
        }
        let key = i.take_key(device);
        // what is offered, only to a device that holds its key (or receives it in this very answer)
        let holds_key = state == DevState::Allowed && i.devices.get(device).is_some_and(|d| !d.fresh);
        let offers: Vec<serde_json::Value> = if holds_key {
            i.tidy_tickets();
            let list: Vec<Offer> = i.offers.iter().rev().cloned().collect();
            list.iter()
                .map(|o| {
                    let mut v = json!({
                        "id": o.id,
                        "kind": match o.kind { Kind::File => "file", Kind::Text => "text", Kind::Link => "link" },
                        "name": o.name,
                        "size": o.size,
                        "sizeText": human_size(o.size),
                        "image": o.kind == Kind::File && is_image(&o.name),
                        "at": o.at,
                    });
                    if o.kind == Kind::File {
                        v["ticket"] = json!(i.ticket(device, o.id));
                    }
                    v
                })
                .collect()
        } else {
            Vec::new()
        };
        let mut v = json!({ "status": state.word(), "rev": i.rev, "pc": i.pc, "offers": offers });
        if let Some(k) = &key {
            v["key"] = json!(k);
        }
        drop(i);
        self.send_with_key(w, &v, device, key.is_some())
    }

    /// A file from a phone. With `up` (the phone's name for this sending) and `size`, the body is the file from byte
    /// `at` on, and a cut leaves what came waiting for the rest; without, the body is the whole file.
    fn upload(&self, req: &Request, body: &mut impl Read, w: &mut impl Write, device: &str, dev_id: &str, conn: &Conn) -> io::Result<()> {
        let Some(len) = req.content_length() else { return http::json(w, 411, &json!({ "status": "length" })) };
        let name = safe_name(req.param("name").unwrap_or("file"));
        // a name like this app's own transfer files would be taken for a leftover and cleaned at start
        let name = if is_part_name(&name) { format!("_{name}") } else { name };
        let up = req.param("up").filter(|u| valid_device_id(u)).unwrap_or("").to_string();
        let number = |k: &str| req.param(k).and_then(|v| v.parse::<u64>().ok());
        let (at, size) = if up.is_empty() { (0, len) } else { (number("at").unwrap_or(0), number("size").unwrap_or(len)) };
        if at.checked_add(len) != Some(size) {
            return http::json(w, 400, &json!({ "status": "length" }));
        }
        let begun = self.begin(dev_id, &up, &name, at, size, conn);
        let half = match begun {
            Begin::Go(h) => h,
            Begin::From(at) => return http::json(w, 409, &json!({ "status": "from", "at": at })),
            Begin::Ended(name) => return http::json(w, 200, &json!({ "status": "ok", "name": name })),
            Begin::Space => {
                (self.notify)(HubEvent::NoSpace { name, size });
                return http::json(w, 413, &json!({ "status": "space" }));
            }
            Begin::Folder => {
                (self.notify)(HubEvent::NoFolder { name });
                return http::json(w, 500, &json!({ "status": "folder" }));
            }
            // (closing: the page asks again once the PC answers)
            Begin::Cut => return http::json(w, 400, &json!({ "status": "cut" })),
        };
        let _awake = plume_ui::awake::pc(APP);
        if at == 0 {
            (self.notify)(HubEvent::Incoming { id: half.line, name, size, device: device.to_string() });
        } else {
            (self.notify)(HubEvent::Progress { id: half.line, done: at });
        }
        // (`receive` gives back what it writes; whatever happens there, the rest is given back here)
        let mut due = len;
        let r = self.receive(body, w, *half, &mut due);
        let mut i = self.lock();
        i.incoming = i.incoming.saturating_sub(due);
        r
    }

    /// Makes room for an upload, or finds the one that goes on: its bytes are then counted in `incoming`.
    /// One that can go on is listed from here on (`file`: None), so the phone may come back before the PC notices it left.
    fn begin(&self, device: &str, up: &str, name: &str, at: u64, size: u64, conn: &Conn) -> Begin {
        if !up.is_empty() {
            self.stop_running(device, up);
        }
        // The disk is asked between two looks at the lists, never under their lock: a folder on a network that is gone makes
        // Windows wait for many seconds, and the window and the other phones would wait with it.
        let (folder, new) = {
            let mut i = self.lock();
            let found = match i.half_at(device, up, at, size) {
                Ok(Some(k)) => (i.halves[k].folder.clone(), false),
                Ok(None) => (i.folder.clone(), true),
                Err(answer) => return answer,
            };
            i.asking.insert(conn.id, (device.to_string(), up.to_string(), false));
            found
        };
        #[cfg(test)]
        drop(self.disk.lock());
        let there = !new || std::fs::create_dir_all(&folder).is_ok();
        let free = if there { free_space(&folder) } else { None };
        let len = size - at;
        let mut half = {
            let mut i = self.lock();
            if i.asking.remove(&conn.id).is_some_and(|(_, _, cancelled)| cancelled) {
                return Begin::Cut;
            }
            if !there {
                return Begin::Folder;
            }
            let known = match i.half_at(device, up, at, size) {
                Ok(k) => k,
                Err(answer) => return answer,
            };
            // the disk keeps FREE_RESERVE free, counting the files on their way: refused before a byte is written
            if !free.is_none_or(|free| len.saturating_add(i.incoming).saturating_add(FREE_RESERVE) <= free) {
                return Begin::Space;
            }
            i.incoming += len;
            let half = match known {
                Some(k) => i.halves.swap_remove(k),
                None => {
                    i.next += 1;
                    let line = i.next;
                    Half {
                        device: device.to_string(),
                        id: up.to_string(),
                        line,
                        name: name.to_string(),
                        tmp: folder.join(format!(".plumedrop-{line}-{}.part", random_text(8))),
                        folder,
                        size,
                        got: 0,
                        file: None,
                        live: None,
                        since: Instant::now(),
                        cancelled: false,
                    }
                }
            };
            if !up.is_empty() {
                let listed = Half {
                    device: half.device.clone(),
                    id: half.id.clone(),
                    name: half.name.clone(),
                    folder: half.folder.clone(),
                    tmp: half.tmp.clone(),
                    file: None,
                    live: conn.stream.as_ref().and_then(|s| s.try_clone().ok()),
                    ..half
                };
                i.halves.push(listed);
            }
            half
        };
        if half.file.is_none() {
            use std::os::windows::fs::OpenOptionsExt;
            use windows::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
            // a name of its own, created only if free: a file already there is never written over, nor removed when this
            // transfer fails. Open, it can be read but not removed by anyone else (no FILE_SHARE_DELETE): the cleaning at
            // start of another Plume Drop never takes it.
            let created = File::options().read(true).write(true).create_new(true).share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0).open(&half.tmp);
            let Ok(file) = created else {
                self.unlist(&half);
                let mut i = self.lock();
                i.incoming = i.incoming.saturating_sub(len);
                return Begin::Folder;
            };
            half.file = Some(file);
        }
        Begin::Go(Box::new(half))
    }

    /// The phone comes back while the PC still waits for bytes on the connection it lost: that one is closed, and what
    /// came by it is put away first.
    fn stop_running(&self, device: &str, up: &str) {
        for _ in 0..200 {
            {
                let i = self.lock();
                let Some(h) = i.halves.iter().find(|h| h.device == device && h.id == up && h.file.is_none()) else { return };
                if let Some(s) = &h.live {
                    close_now(s);
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    /// Where an upload stopped: the phone sends the rest from there.
    fn upload_at(&self, req: &Request, w: &mut impl Write, device: &str) -> io::Result<()> {
        let up = req.param("up").unwrap_or("");
        self.stop_running(device, up);
        let v = {
            let i = self.lock();
            match i.ended.iter().find(|(d, u, _)| d == device && u == up) {
                Some((_, _, name)) => json!({ "status": "ok", "name": name }),
                None => json!({ "status": "from", "at": i.halves.iter().find(|h| h.device == device && h.id == up).map_or(0, |h| h.got) }),
            }
        };
        http::json(w, 200, &v)
    }

    /// The person cancelled on the phone: nothing is kept.
    fn upload_cancel(&self, req: &Request, w: &mut impl Write, device: &str) -> io::Result<()> {
        let up = req.param("up").unwrap_or("");
        if !up.is_empty() {
            {
                let mut i = self.lock();
                if let Some(h) = i.halves.iter_mut().find(|h| h.device == device && h.id == up) {
                    h.cancelled = true;
                }
                for (_, _, cancelled) in i.asking.values_mut().filter(|(d, u, _)| d == device && u == up) {
                    *cancelled = true;
                }
            }
            self.stop_running(device, up);
            self.drop_halves(|h| h.device == device && h.id == up);
        }
        http::json(w, 200, &json!({ "status": "ok" }))
    }

    /// The beginnings of files that wait for their phone and answer `which` are removed (never one that arrives now).
    fn drop_halves(&self, which: impl Fn(&Half) -> bool) {
        let gone: Vec<Half> = {
            let mut i = self.lock();
            i.halves.extract_if(.., |h| h.file.is_some() && which(h)).collect()
        };
        if gone.is_empty() {
            return;
        }
        let lines: Vec<u64> = gone.iter().map(|h| h.line).collect();
        // (the window's own thread comes here: a disk that no longer answers does not hold it)
        let (over, wait) = mpsc::channel::<()>();
        let _ = std::thread::Builder::new().spawn(move || {
            gone.into_iter().for_each(remove);
            drop(over);
        });
        let _ = wait.recv_timeout(REMOVE_WAIT);
        for id in lines {
            (self.notify)(HubEvent::Failed { id });
        }
    }

    fn discard(&self, h: Half) {
        let id = h.line;
        remove(h);
        (self.notify)(HubEvent::Failed { id });
    }

    /// The window closes: no beginning of a file stays in the inbox, and no new one comes. A file whose last byte is here is
    /// not cut: it takes its name, unless the disk is too slow for it. The lines of such files are returned, since the
    /// window will not hear of them any more.
    pub fn close(&self) -> Vec<(u64, PathBuf)> {
        let end = Instant::now() + CLOSE_WAIT;
        loop {
            {
                let mut i = self.lock();
                i.closing = true;
                let mut running = false;
                for h in i.halves.iter().filter(|h| h.file.is_none()) {
                    running = true;
                    if let Some(s) = &h.live {
                        close_now(s);
                    }
                }
                if !running || Instant::now() >= end {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.drop_halves(|_| true);
        std::mem::take(&mut self.lock().whole)
    }

    /// The body of an upload, to its temporary file, then under its own name (never over another file). `due`: its bytes
    /// still counted in `incoming`.
    fn receive(&self, body: &mut impl Read, w: &mut impl Write, mut half: Half, due: &mut u64) -> io::Result<()> {
        let (line, len, at) = (half.line, half.size, half.got);
        let resumes = !half.id.is_empty();
        let key = self.lock().devices.get(&half.device).and_then(|d| d.key.clone());
        let Some(file) = half.file.take() else { return Ok(()) };
        let mut out = BufWriter::with_capacity(256 * 1024, file);
        // Ok(true): whole; Ok(false): the phone left, or the PC disconnected it; Err: the disk refused
        let result = (|| -> io::Result<bool> {
            out.seek(SeekFrom::Start(at))?;
            let mut buf = vec![0u8; CHUNK];
            let mut last = Instant::now();
            let mut src = body.take(len - at);
            loop {
                let Ok(n) = src.read(&mut buf) else { return Ok(false) };
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?;
                half.got += n as u64;
                if last.elapsed() > Duration::from_millis(200) {
                    last = Instant::now();
                    let mut i = self.lock();
                    // (what is written takes its place on the disk: it is no longer to come)
                    let left = len - half.got;
                    i.incoming = i.incoming.saturating_sub(due.saturating_sub(left));
                    *due = left;
                    // disconnected meanwhile: the transfer stops
                    if !i.goes_on(&half.device, key.as_deref()) {
                        return Ok(false);
                    }
                    drop(i);
                    (self.notify)(HubEvent::Progress { id: line, done: half.got });
                }
            }
            Ok(half.got == len)
        })();
        if matches!(result, Ok(true))
            && let Some(h) = self.lock().halves.iter_mut().find(|h| h.device == half.device && h.id == half.id)
        {
            // the last byte is here: closing its connection would only lose the answer
            h.live = None;
        }
        #[cfg(test)]
        drop(self.disk.lock());
        // on the disk before it takes its name: after a power cut, never an empty or partial file under it
        let written = out.into_inner().map_err(|e| e.into_error()).and_then(|f| if matches!(result, Ok(true)) { f.sync_all().map(|_| f) } else { Ok(f) });
        let (whole, file) = match (result, written) {
            (Ok(whole), Ok(file)) => (whole, file),
            (_, file) => {
                half.file = file.ok();
                self.unlist(&half);
                self.discard(half);
                return http::json(w, 500, &json!({ "status": "save" }));
            }
        };
        // (cancelled while the disk was still writing: the phone was told that nothing is kept)
        let cancelled = self.lock().halves.iter().any(|h| h.device == half.device && h.id == half.id && h.cancelled);
        if !whole || cancelled {
            let got = half.got;
            let kept = {
                let mut i = self.lock();
                let cancelled = i.halves.iter().any(|h| h.device == half.device && h.id == half.id && h.cancelled);
                let keep = resumes && !cancelled && !i.closing && half.got > 0 && i.still_in(&half.device, key.as_deref());
                i.halves.retain(|h| !(h.device == half.device && h.id == half.id));
                half.file = Some(file);
                half.since = Instant::now();
                if keep {
                    let mine: Vec<Instant> = i.halves.iter().filter(|h| h.device == half.device && h.file.is_some()).map(|h| h.since).collect();
                    let oldest = if mine.len() >= HALVES_PER_DEVICE { mine.iter().min().copied() } else { None };
                    let old = oldest.and_then(|o| i.halves.iter().position(|h| h.device == half.device && h.file.is_some() && h.since == o));
                    let old = old.map(|k| i.halves.swap_remove(k));
                    i.halves.push(half);
                    Ok(old)
                } else {
                    Err(half)
                }
            };
            match kept {
                Ok(old) => {
                    (self.notify)(HubEvent::Progress { id: line, done: got });
                    (self.notify)(HubEvent::Waiting { id: line });
                    if let Some(old) = old {
                        self.discard(old);
                    }
                }
                Err(half) => self.discard(half),
            }
            // the phone may be gone already: the answer is best effort
            return http::json(w, 400, &json!({ "status": "cut" }));
        }
        drop(file);
        let tmp = &half.tmp;
        // the final name is claimed on the disk (created empty, only if free), then the file takes its place:
        // two uploads of "IMG_1.jpg" at once get two names, and no file already there is ever replaced
        let path = claim_name(&half.folder, &half.name).and_then(|path| match std::fs::rename(tmp, &path) {
            Ok(()) => Ok(path),
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                Err(e)
            }
        });
        match path {
            Ok(path) => {
                // Windows' mark of a file from elsewhere ("from the internet"): opening a program received this
                // way shows Windows' warning first, and Office opens documents in Protected View
                let mut mark = path.clone().into_os_string();
                mark.push(":Zone.Identifier");
                let _ = std::fs::write(mark, "[ZoneTransfer]\r\nZoneId=3\r\n");
                let saved = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                if resumes {
                    let mut i = self.lock();
                    i.ended.push_back((half.device.clone(), half.id.clone(), saved.clone()));
                    if i.ended.len() > ENDED_MAX {
                        i.ended.pop_front();
                    }
                    if i.closing {
                        i.whole.push((line, path.clone()));
                    }
                }
                self.unlist(&half);
                (self.notify)(HubEvent::Received { id: line, path });
                http::json(w, 200, &json!({ "status": "ok", "name": saved }))
            }
            Err(_) => {
                self.unlist(&half);
                self.discard(half);
                http::json(w, 500, &json!({ "status": "save" }))
            }
        }
    }

    /// An upload that is over leaves the list of those that can go on.
    fn unlist(&self, half: &Half) {
        if !half.id.is_empty() {
            self.lock().halves.retain(|h| !(h.device == half.device && h.id == half.id));
        }
    }

    fn text(&self, req: &Request, body: &mut impl Read, w: &mut impl Write, device: &str) -> io::Result<()> {
        let Some(b) = http::read_body(body, req, TEXT_MAX) else { return http::json(w, 413, &json!({ "status": "toolong" })) };
        let v: serde_json::Value = serde_json::from_slice(&b).unwrap_or_default();
        let text = v["text"].as_str().unwrap_or("").to_string();
        if text.trim().is_empty() {
            return http::json(w, 400, &json!({ "status": "empty" }));
        }
        let id = self.next_id();
        (self.notify)(HubEvent::Text { id, text, device: device.to_string() });
        http::json(w, 200, &json!({ "status": "ok" }))
    }

    /// Something offered, whole or from the byte the browser asks for. True when its last byte went through: the caller
    /// tells the window. (A preview of a picture is not a save: false.)
    fn download(&self, req: &Request, w: &mut impl Write, id: u64, device: &str, dev_id: &str, aim: Aim) -> io::Result<bool> {
        // disconnected, or no longer offered, meanwhile: the transfer stops
        let key = self.lock().devices.get(dev_id).and_then(|d| d.key.clone());
        let ticket = if let Aim::Ticket(t) = aim { Some(t) } else { None };
        let w = &mut Guarded { w, hub: self, id: dev_id, key, offer: id, ticket, last: Instant::now() };
        let offer = self.lock().offers.iter().find(|o| o.id == id).cloned();
        let Some(Offer { name, path: Some(file_path), folder, .. }) = offer else { return http::json(w, 404, &json!({ "status": "gone" })).map(|_| false) };
        if folder {
            return self.download_folder(w, id, device, &name, &file_path);
        }
        let Ok(mut file) = File::open(&file_path) else { return http::json(w, 404, &json!({ "status": "gone" })).map(|_| false) };
        let meta = file.metadata()?;
        let len = meta.len();
        // which version of the file this is: a download cut half way never goes on with another one
        let when = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
        let tag = format!("\"{len:x}-{when:x}\"");
        // a preview of a picture is not a save
        let inline = matches!(aim, Aim::Preview) && is_image(&name);
        let part = match req.header("range").filter(|_| req.header("if-range").is_none_or(|t| t == tag)).map(|r| http::range(r, len)) {
            Some(http::Part::Of(from, to)) => Some((from, to)),
            Some(http::Part::Outside) => {
                return http::respond(w, 416, "text/plain", b"", &[("Content-Range", format!("bytes */{len}"))]).map(|_| false);
            }
            Some(http::Part::Whole) | None => None,
        };
        let (from, to) = part.unwrap_or((0, len));
        let mut extra = vec![("Content-Disposition", disposition(&name, inline)), ("Accept-Ranges", "bytes".to_string()), ("ETag", tag)];
        if part.is_some() {
            extra.push(("Content-Range", format!("bytes {from}-{}/{len}", to - 1)));
        }
        let _awake = (!inline).then(|| plume_ui::awake::pc(APP));
        http::write_head(w, if part.is_some() { 206 } else { 200 }, mime(&name), to - from, &extra)?;
        if !inline && from == 0 {
            (self.notify)(HubEvent::Saved { offer: id, device: device.to_string(), done: false });
        }
        file.seek(SeekFrom::Start(from))?;
        let mut file = file.take(to - from);
        let mut buf = vec![0u8; CHUNK];
        let mut sent = from;
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            w.write_all(&buf[..n])?;
            sent += n as u64;
        }
        w.flush()?;
        Ok(!inline && sent == len)
    }

    /// A folder, as one ZIP made while it is sent: the folder as it is now, its exact size announced first. A file
    /// that cannot be read any more, or changed on the way, cuts the transfer short: the phone sees it failed.
    fn download_folder(&self, w: &mut impl Write, id: u64, device: &str, name: &str, dir: &Path) -> io::Result<bool> {
        let _awake = plume_ui::awake::pc(APP);
        let Ok(tree) = zip::walk(dir) else { return http::json(w, 404, &json!({ "status": "gone" })).map(|_| false) };
        let len = tree.len();
        http::write_head(w, 200, "application/zip", len, &[("Content-Disposition", disposition(name, false))])?;
        // (the phone sees its download begin now, not once the first file has been read whole for its checksum)
        w.flush()?;
        (self.notify)(HubEvent::Saved { offer: id, device: device.to_string(), done: false });
        let sent = tree.write(w)?;
        w.flush()?;
        Ok(sent == len)
    }
}

/// The first byte a "Range" header asks for ("bytes=1000-").
fn first_byte(range: &str) -> Option<u64> {
    range.trim().strip_prefix("bytes=")?.split_once('-')?.0.trim().parse().ok()
}

/// The beginning of a file goes. (Open, it could not be removed.)
fn remove(h: Half) {
    let Half { file, tmp, .. } = h;
    drop(file);
    let _ = std::fs::remove_file(tmp);
}

/// A download's writer that stops once its device is disconnected or its offer stopped (checked every 200 ms), and until
/// then keeps both the device and the Save link from being forgotten.
struct Guarded<'a, W: Write> {
    w: &'a mut W,
    hub: &'a Hub,
    id: &'a str,
    key: Option<String>,
    offer: u64,
    ticket: Option<&'a str>,
    last: Instant,
}

impl<W: Write> Write for Guarded<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.last.elapsed() > Duration::from_millis(200) {
            self.last = Instant::now();
            let mut i = self.hub.lock();
            if i.stopped.contains(&self.offer) || !i.goes_on(self.id, self.key.as_deref()) {
                return Err(io::ErrorKind::ConnectionAborted.into());
            }
            if let Some(t) = self.ticket.and_then(|t| i.tickets.get_mut(t)) {
                t.at = Instant::now();
            }
        }
        self.w.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.w.flush()
    }
}

/// Exactly the name `begin` gives a transfer's file: ".plumedrop-<id>-<8 letters or digits>.part".
fn is_part_name(name: &str) -> bool {
    let Some((id, tail)) = name.strip_prefix(".plumedrop-").and_then(|r| r.strip_suffix(".part")).and_then(|r| r.split_once('-')) else {
        return false;
    };
    (1..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit()) && tail.len() == 8 && tail.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// At start: transfers' files a crash left in the inbox are removed. Only files (not links, not folders) of exactly
/// that name, unchanged for STALE_PART; one still open in a transfer cannot be removed anyway.
fn clean_parts(folder: &Path) {
    let Ok(list) = std::fs::read_dir(folder) else { return };
    for e in list.flatten() {
        if !e.file_name().to_str().is_some_and(is_part_name) {
            continue;
        }
        let path = e.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        let old = meta.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age >= STALE_PART);
        if meta.is_file() && old {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// How a download is named for the phone's browser: plain letters for old ones, the exact name in UTF-8 for the
/// others; a picture's preview is shown, not saved.
fn disposition(name: &str, inline: bool) -> String {
    let ascii: String = name.chars().map(|c| if c.is_ascii() && c != '"' && c != '\\' && !c.is_ascii_control() { c } else { '_' }).collect();
    format!("{}; filename=\"{ascii}\"; filename*=UTF-8''{}", if inline { "inline" } else { "attachment" }, url_encode(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inner() -> Inner {
        let file = std::env::temp_dir().join(format!("plume-drop-known-{}.json", crate::util::random_text(8)));
        Inner {
            token: "t".repeat(22),
            folder: std::env::temp_dir(),
            devices: HashMap::new(),
            known: Vec::new(),
            known_file: file,
            known_hold: false,
            offers: Vec::new(),
            rev: 100,
            next: 1,
            fails: HashMap::new(),
            pc: "PC".into(),
            tickets: HashMap::new(),
            incoming: 0,
            halves: Vec::new(),
            ended: VecDeque::new(),
            asking: HashMap::new(),
            stopped: HashSet::new(),
            closing: false,
            whole: Vec::new(),
        }
    }

    const PHONE: &str = "abcdefghijklmnop0123";

    #[test]
    fn the_key_is_given_once_and_then_needed() {
        let mut i = inner();
        i.touch(PHONE, Some("Phone"), None, false);
        assert_eq!(i.proof(PHONE, ""), Proof::NoKey);
        assert_eq!(i.take_key(PHONE), None, "no key before the person at the PC says yes");
        assert!(i.answer(PHONE, true));
        assert_eq!(i.proof(PHONE, ""), Proof::NoKey, "its key is on its way");
        let key = i.take_key(PHONE).unwrap();
        assert_eq!(key.len(), KEY_LEN);
        assert_eq!(i.take_key(PHONE), None, "once");
        assert_eq!(i.proof(PHONE, ""), Proof::Wrong);
        assert_eq!(i.proof(PHONE, &key), Proof::Key);
        assert_eq!(i.proof(PHONE, &key[1..]), Proof::Wrong);
        assert_eq!(i.known[0].key, key);
        // an answer that could not leave: the next one carries the key again
        i.give_back(PHONE);
        assert_eq!(i.take_key(PHONE).as_deref(), Some(key.as_str()));
        // after a restart: the key from the file
        i.devices.clear();
        assert_eq!((i.proof(PHONE, &key), i.proof(PHONE, "")), (Proof::Key, Proof::Wrong));
        assert_eq!(i.seen(PHONE, None), Some(DevState::Allowed));
        assert_eq!(i.take_key(PHONE), None);
        // a key for a device the PC does not know
        assert_eq!(i.proof("zzzzzzzzzzzzzzzzzzzz", &key), Proof::Wrong);
        // Disconnect cancels the key: the device only hears it was disconnected; let in again, it gets a new key
        assert!(i.still_in(PHONE, Some(&key)));
        i.revoke(PHONE);
        assert_eq!(i.proof(PHONE, &key), Proof::NoKey);
        assert!(!i.still_in(PHONE, Some(&key)));
        i.devices.get_mut(PHONE).unwrap().asked -= Duration::from_secs(5);
        assert_eq!(i.touch(PHONE, None, None, true), (DevState::Pending, true));
        assert!(i.answer(PHONE, true));
        let new = i.take_key(PHONE).unwrap();
        assert_ne!(new, key);
        assert_eq!(i.known[0].key, new);
        assert_eq!((i.proof(PHONE, &key), i.proof(PHONE, &new)), (Proof::Wrong, Proof::Key));
        let _ = std::fs::remove_file(&i.known_file);
    }

    #[test]
    fn first_time_asks_then_remembers() {
        let mut i = inner();
        let (s, ask) = i.touch(PHONE, Some("Pixel 8"), None, false);
        assert_eq!((s, ask), (DevState::Pending, true));
        // asking again does not ask twice
        let (s, ask) = i.touch(PHONE, None, None, true);
        assert_eq!((s, ask), (DevState::Pending, false));
        assert!(i.answer(PHONE, true));
        assert_eq!(i.touch(PHONE, None, None, false).0, DevState::Allowed);
        assert_eq!(i.known.len(), 1);
        assert_eq!(i.known[0].name, "Pixel 8");
        // after a restart (a new list of devices), the known phone comes straight in
        i.devices.clear();
        assert_eq!(i.touch(PHONE, None, None, false), (DevState::Allowed, false));
        let _ = std::fs::remove_file(&i.known_file);
    }

    #[test]
    fn only_hello_asks() {
        let mut i = inner();
        assert_eq!(i.seen(PHONE, None), None);
        assert!(i.devices.is_empty());
        i.known.push(Known { id: PHONE.into(), name: "Old phone".into(), added: 0, key: "k".repeat(KEY_LEN) });
        assert_eq!(i.seen(PHONE, None), Some(DevState::Allowed));
        assert_eq!(i.devices[PHONE].name, "Old phone");
    }

    #[test]
    fn refused_can_ask_again_later() {
        let mut i = inner();
        i.touch(PHONE, Some("Phone"), None, false);
        assert!(i.answer(PHONE, false));
        assert_eq!(i.touch(PHONE, None, None, true), (DevState::Refused, false));
        i.devices.get_mut(PHONE).unwrap().asked -= Duration::from_secs(5);
        assert_eq!(i.touch(PHONE, None, None, false), (DevState::Refused, false));
        assert_eq!(i.touch(PHONE, None, None, true), (DevState::Pending, true));
        assert!(i.known.is_empty());
    }

    #[test]
    fn disconnect_forgets() {
        let mut i = inner();
        i.touch(PHONE, Some("Phone"), None, false);
        i.answer(PHONE, true);
        i.revoke(PHONE);
        assert!(i.known.is_empty());
        assert_eq!(i.touch(PHONE, None, None, false).0, DevState::Revoked);
        assert!(i.views().is_empty());
        let _ = std::fs::remove_file(&i.known_file);
    }

    #[test]
    fn changes_move_the_revision() {
        let mut i = inner();
        let r = i.rev;
        i.touch(PHONE, Some("A"), None, false);
        assert!(i.rev > r);
        let r = i.rev;
        i.touch(PHONE, None, None, false);
        assert_eq!(i.rev, r);
        i.touch(PHONE, Some("B"), None, false);
        assert!(i.rev > r);
    }

    #[test]
    fn wrong_codes_lock_an_address() {
        let mut i = inner();
        let ip: IpAddr = "192.168.1.9".parse().unwrap();
        for _ in 0..MAX_FAILS {
            assert!(!i.blocked(Some(ip)));
            i.failed(Some(ip));
        }
        assert!(i.blocked(Some(ip)));
        assert!(!i.blocked(Some("192.168.1.10".parse().unwrap())));
    }

    #[test]
    fn device_ids_and_names() {
        assert!(valid_device_id(PHONE));
        assert!(!valid_device_id("short"));
        assert!(!valid_device_id("abcdefghijklmnop/../x"));
        assert_eq!(clean_device_name("  \u{7}  "), "Device");
        assert_eq!(clean_device_name(&"x".repeat(80)).len(), 40);
    }
}

#[cfg(test)]
#[path = "hub_wire_tests.rs"]
mod wire;
