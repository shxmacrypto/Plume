//! The Plume account of Plume Music: never needed, and nowhere to be seen while no server address is built in
//! (`PLUME_ACCOUNT_URL` and `PLUME_ACCOUNT_KEY` when the program is built). The protocol, the merge and the calls are in
//! `crates/plume-account`; here is what ties them to the library (`tie`), what is kept on this PC, and the exchange itself,
//! made on a thread.

pub mod tie;

use crate::{accounts::web::AGENT, library::data_dir, link::store as sealed, net};
use plume_account::{
    client::{Client, Fail, Net, Offers, Session},
    music::{self, Change, Heard, View},
    store::{self, Plays, State},
};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
};

/// The answers are small: a page of the library is about 1.4 MB.
const MAX: usize = 4 << 20;

/// Where the account is, and its public key. None: there is no account in this copy of Plume Music.
pub fn server() -> Option<(String, String)> {
    #[cfg(any(test, feature = "test-hook"))]
    {
        // (a test only ever knows the false server of this PC)
        let url = std::env::var("PLUME_ACCOUNT_TEST_URL").ok().filter(|u| u.starts_with("http://127.0.0.1:"))?;
        Some((url, std::env::var("PLUME_ACCOUNT_TEST_KEY").unwrap_or_default()))
    }
    #[cfg(not(any(test, feature = "test-hook")))]
    {
        let (url, key) = (option_env!("PLUME_ACCOUNT_URL")?, option_env!("PLUME_ACCOUNT_KEY")?);
        (url.starts_with("https://") && key.starts_with("sb_publishable_")).then(|| (url.into(), key.into()))
    }
}

pub struct Wire;

impl Net for Wire {
    fn ask(&self, method: &str, url: &str, headers: &[String], body: Option<&[u8]>) -> Result<(u16, Vec<u8>), String> {
        let heads: Vec<&str> = headers.iter().map(String::as_str).collect();
        // (never redirected: a sign-in must not follow to another place)
        net::ask(method, url, AGENT, &heads, body, MAX).map(|(s, _, b)| (s, b))
    }
}

fn dir() -> PathBuf {
    data_dir().join("account")
}

/// What is kept of the account beside the library, and is no secret.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    /// The first page was answered: it does not come back.
    pub asked: bool,
    /// The listening history is shared too.
    pub history: bool,
    pub email: String,
    pub name: String,
    /// The last exchange (seconds since 1970).
    pub last: u64,
    /// Signed out from another device: said until the person signs in again, or not.
    pub ended: bool,
    pub offers: Offers,
    pub offers_at: u64,
    /// The sign-in, sealed by Windows for this person on this PC.
    session: String,
}

impl Kept {
    fn path() -> PathBuf {
        dir().join("account.json")
    }

    pub fn load() -> Kept {
        std::fs::read(Self::path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(dir());
        if let Ok(b) = serde_json::to_vec(self) {
            let _ = crate::library::write_atomic(&Self::path(), &b);
        }
    }

    pub fn signed(&self) -> bool {
        !self.session.is_empty()
    }

    fn session(&self) -> Option<Session> {
        serde_json::from_slice(&sealed::open(&self.session)?).ok()
    }

    /// Keeps a sign-in (None: forgets it). False when Windows could not seal it: then it is not kept.
    pub fn set_session(&mut self, s: Option<&Session>) -> bool {
        self.session = s.and_then(|s| serde_json::to_vec(s).ok()).map(|b| sealed::seal(&b)).unwrap_or_default();
        if let Some(s) = s {
            (self.email, self.name) = (s.email.clone(), s.name.clone());
        }
        self.save();
        s.is_none() || self.signed()
    }
}

pub type Plume = Client<Wire>;

/// The account as the threads use it: one at a time (a refresh token serves once).
#[derive(Clone)]
pub struct Door {
    client: Arc<Mutex<Plume>>,
    pub kept: Arc<Mutex<Kept>>,
}

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Door {
    pub fn open() -> Option<Door> {
        let (url, key) = server()?;
        let kept = Kept::load();
        let session = kept.session();
        let kept = Arc::new(Mutex::new(kept));
        let k = kept.clone();
        let keep = Box::new(move |s: &Session| {
            hold(&k).set_session(Some(s));
        });
        Some(Door { client: Arc::new(Mutex::new(Client::new(&url, &key, "music", Wire, session, keep))), kept })
    }

    pub fn client(&self) -> MutexGuard<'_, Plume> {
        hold(&self.client)
    }

    pub fn kept(&self) -> MutexGuard<'_, Kept> {
        hold(&self.kept)
    }

    /// Changes what is kept, and writes it.
    pub fn keep(&self, f: impl FnOnce(&mut Kept)) {
        let mut k = self.kept();
        f(&mut k);
        k.save();
    }

    /// Forgets the sign-in, here only.
    pub fn forget(&self, ended: bool) {
        match self.client.try_lock() {
            Ok(mut c) => c.session = None,
            // (a question is under way: the window does not wait for its answer)
            Err(_) => {
                let c = self.client.clone();
                std::thread::spawn(move || hold(&c).session = None);
            }
        }
        let mut k = self.kept();
        k.ended = ended;
        k.set_session(None);
    }

    /// Tells the server that this device is signed out, on a thread; without network the sign-in is only forgotten here.
    pub fn leave(&self) {
        let mut c = self.client();
        c.sign_out();
        self.kept().set_session(None);
    }
}

/// Said by an exchange when the library here belongs to somebody else's account.
pub const OTHER: &str = "another_account";

fn state_path() -> PathBuf {
    dir().join("music.bin")
}

/// What an exchange brought: to be done to the library on the window's thread, then `Done::keep`.
pub struct Done {
    /// The library as it was compared: if it is another one now, nothing is done and the exchange is made again.
    pub from: View,
    pub changes: Vec<Change>,
    /// Songs heard on the other devices.
    pub heard: Vec<Heard>,
    /// The account holds things of a later version of Plume.
    pub later: bool,
    /// The listening history was shared.
    pub shared: bool,
    state: State,
}

impl Done {
    /// How many songs and playlists it takes away here.
    pub fn removes(&self) -> usize {
        let was = |id: &str| self.from.lists.iter().find(|l| l.id == id).map_or(0, |l| l.items.len());
        let lost = |c: &Change| match c {
            Change::Liked(_, false) | Change::Away(_, false) | Change::ListGone(_) => 1,
            Change::List(l) => was(&l.id).saturating_sub(l.items.len()),
            _ => 0,
        };
        self.changes.iter().map(lost).sum()
    }

    /// The number the library is saved with, before the state is.
    pub fn mark(&self) -> u64 {
        self.state.mark
    }

    /// Up to where the account was read.
    pub fn since(&self) -> u64 {
        self.state.since
    }

    /// The library is done and saved: `now` is what it became.
    pub fn keep(mut self, now: &View) {
        if let Some(b) = &mut self.state.base {
            b.meet(now);
        }
        let _ = self.state.save(&state_path());
    }
}

/// The library on this PC belongs to somebody else's account (their exchanges left a state here).
pub fn another(user: &str) -> bool {
    State::load(&state_path()).is_some_and(|s| !s.user.is_empty() && s.user != user)
}

/// The person agreed: the library here goes with the new account, joined as at a first sign-in.
pub fn adopt() {
    let tag = State::load(&state_path()).map(|s| s.tag).unwrap_or_else(store::new_tag);
    let _ = State { tag, ..Default::default() }.save(&state_path());
}

/// What was kept of the exchanges goes: the next sign-in is a first one.
pub fn drop_state() {
    let _ = std::fs::remove_file(state_path());
}

/// The library as it is on the disk, copied beside what is kept of the account before much of it changes. The last five stay.
pub fn set_aside() {
    let _ = std::fs::create_dir_all(dir());
    let copy = |n: &str| n.starts_with("library before ") && n.ends_with(".json");
    let mut old: Vec<_> =
        std::fs::read_dir(dir()).into_iter().flatten().flatten().filter(|e| e.file_name().to_str().is_some_and(copy)).map(|e| e.path()).collect();
    old.sort();
    for p in old.iter().rev().skip(4) {
        let _ = std::fs::remove_file(p);
    }
    let _ = std::fs::copy(data_dir().join("library.json"), dir().join(format!("library before {}.json", crate::library::now())));
}

/// The device's name in the list: the PC's own.
fn label() -> String {
    std::env::var("COMPUTERNAME").ok().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "PC".into())
}

/// The last exchange before the music leaves this PC: what was listened to here stays in the account as it is.
pub fn exchange_keep_plays(door: &Door, now: View, mark: u64) -> Result<(), Fail> {
    exchange_with(door, now, mark, None, true).map(|_| ())
}

/// One exchange, on a thread. `heard`: what was listened to here, when it is shared.
pub fn exchange(door: &Door, now: View, mark: u64, heard: Option<Vec<Heard>>) -> Result<Done, Fail> {
    exchange_with(door, now, mark, heard, false)
}

fn exchange_with(door: &Door, now: View, mark: u64, heard: Option<Vec<Heard>>, as_is: bool) -> Result<Done, Fail> {
    let mut c = door.client();
    let user = c.session.as_ref().map(|s| s.user.clone()).ok_or(Fail::SignedOut)?;
    let mut state = State::load(&state_path()).unwrap_or_default();
    if state.tag.is_empty() {
        state.tag = store::new_tag();
    }
    if state.user != user {
        // (the person is asked first, also when the app was closed on the question)
        if !state.user.is_empty() {
            return Err(Fail::No(OTHER.into()));
        }
        state = State { user, tag: state.tag, ..Default::default() };
    }
    if state.base.is_none() {
        // a first sign-in: the library as it was, beside it
        set_aside();
    }
    let day = crate::library::now() / 86_400;
    if door.kept().last / 86_400 != day {
        c.hello(&label())?;
    }
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let plays = if as_is { Plays::AsTheyAre } else { heard.as_deref().map_or(Plays::Off, Plays::Mine) };
    let changes = state.exchange_with(&mut *c, &now, mark, ms, plays)?;
    let shared = heard.is_some();
    let heard = if shared { music::heard_elsewhere(&state.doc, &state.tag) } else { Vec::new() };
    Ok(Done { from: now, changes, heard, later: state.later, shared, state })
}
