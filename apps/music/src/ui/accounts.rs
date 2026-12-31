//! The page "Accounts": Spotify and ListenBrainz connected, the files of every other service, and the songs being
//! found. What comes in enters the library at once (accounts/take.rs) under a passing key; the finder
//! (accounts/find.rs) gives each song its sound in the background, sooner when it is about to be played. Files,
//! network and searches are on other threads; each answer comes back here with a number (`turn`), and one that is
//! not waited for any more is dropped.

use super::{
    App, Card, CardKind, Hit, View,
    draw::ic,
    settings_view::{Ctl, SetBtn, SetRow},
    with_app,
};
use crate::{
    accounts::{
        Brought, Got, Job, Saved,
        files::{self, Why},
        find::{self, Said, Work},
        listenbrainz as brainz, oauth,
        spotify::{self, Hosts, Session},
        store::{Account, Disk, Store},
        take::{self, Index, Picks},
        web::Fail,
    },
    i18n::{fill, filled, tr},
    library::{Track, now},
    yt,
};
use plume_ui::{Align, Btn, Canvas, Cx, Font, Rect, Role, St, Tone, icons, parts::BTN_H, rect};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// The fields of the page.
pub const FIELDS: [&str; 3] = ["acc_id", "acc_name", "acc_token"];
/// Nothing of the accounts is read or asked before this long after the start.
const REST: Duration = Duration::from_secs(4);
/// The widest the page is.
const WIDE: f32 = 820.0;
const PAD: f32 = 22.0;
/// Playlists of a file shown before "Show all".
const FEW: usize = 8;
/// Songs not found shown at most.
const MOST: usize = 200;

/// What can be pressed on the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum On {
    /// A card's steps, shown or not.
    Open(&'static str),
    Do(&'static str),
    /// A page of the service, in the browser.
    Page(&'static str),
    Field(&'static str),
    /// The preview: a kind of thing, a playlist.
    Tick(&'static str),
    List(usize),
    /// A song not found: look at what is near, take one of those, forget the song.
    Search(String),
    Use(usize),
    Forget(String),
}

struct Busy {
    who: &'static str,
    stop: Arc<AtomicBool>,
    /// The browser is asked, nothing is read yet.
    signing: bool,
    step: u8,
    at: usize,
    all: usize,
    /// Playlists the service lets nobody read.
    closed: usize,
}

struct Preview {
    b: Brought,
    picks: Picks,
    heard: bool,
    lists: bool,
    every: bool,
}

struct Pick {
    key: String,
    asking: bool,
    near: Vec<Track>,
}

/// The cards added to a page, and the numbers of songs and of saved things they were made for.
type Extra = ((usize, usize), Vec<Card>);

/// The state of the page and of the work behind it.
#[derive(Default)]
pub struct Accounts {
    pub store: Option<Store>,
    begun: Option<Instant>,
    open: Option<&'static str>,
    /// The card to bring back in sight.
    show: Option<&'static str>,
    /// "Disconnect" was pressed: what about the songs?
    leaving: Option<&'static str>,
    pub fields: Vec<(&'static str, Rect)>,
    id: String,
    name: String,
    token: String,
    busy: Option<Busy>,
    turn: u64,
    trouble: HashMap<&'static str, String>,
    retry: Option<Instant>,
    index: Option<Index>,
    // the finder
    work: Option<Arc<Work>>,
    hands: usize,
    look_turn: u64,
    /// More songs came, or another one is about to be played.
    pub look: bool,
    look_at: Option<Instant>,
    looked: usize,
    /// Songs that could not be asked for (no network), and how many times in a row nothing could.
    failed: bool,
    in_vain: u32,
    said: Vec<Said>,
    said_at: Option<Instant>,
    flushes: u32,
    // the file
    reading: Option<u64>,
    file: Option<Box<Preview>>,
    file_said: String,
    missing: bool,
    missing_keys: Option<(super::LibStamp, usize, Vec<String>)>,
    pick: Option<Pick>,
    /// The saved albums and followed artists the library has no song of: (what they were made from, their cards).
    extra: [Option<Extra>; 2],
    // ListenBrainz: what was played
    sending: bool,
    send_at: Option<Instant>,
    /// What a test opened or copied (never the browser, never the clipboard).
    #[cfg(feature = "test-hook")]
    pub opened: Vec<String>,
}

/// A service without a connection of its own: what is true today, and the way that works.
struct Service {
    id: &'static str,
    name: &'static str,
    line: &'static str,
    steps: &'static [&'static str],
    page: Option<(&'static str, &'static str)>,
    link: bool,
}

const SPOTIFY_FILE: Service = Service {
    id: "spotify_file",
    name: "Spotify",
    line: "",
    steps: &[
        "On Spotify's page, sign in, open “Account privacy” and go down to “Download your data”.",
        "Tick “Account data” and ask for it. Spotify sends you an e-mail when the file is ready, often after a few days.",
        "Bring the .zip here as it is: liked songs, playlists, albums and followed artists are in it.",
    ],
    page: Some(("Spotify: account privacy", "https://www.spotify.com/account/privacy/")),
    link: false,
};

const SERVICES: [Service; 7] = [
    Service {
        id: "apple",
        name: "Apple Music",
        line: "Apple only lets the members of its paid developer program connect to a library. Your library comes with a file, a shared playlist with its link.",
        steps: &[
            "On a Mac, in the Music app: File > Library > Export Library. With iTunes on Windows: File > Library > Export Library.",
            "Without a Mac or iTunes: on privacy.apple.com, “Request a copy of your data”, then “Apple Media Services information”. Apple prepares it in a few days.",
            "Bring the Library.xml file or the .zip here as it is.",
        ],
        page: Some(("Apple: your data", "https://privacy.apple.com/")),
        link: true,
    },
    Service {
        id: "youtube",
        name: "YouTube Music",
        line: "Google has no open connection for the library of YouTube Music. Google Takeout gives it as a file, and a public playlist comes with its link.",
        steps: &[
            "On Google Takeout, press “Deselect all”, then tick only “YouTube and YouTube Music”.",
            "In “All YouTube data included”, keep the playlists and the music library, then create the export. It is often ready the same day.",
            "Bring the .zip here as it is.",
        ],
        page: Some(("Google Takeout", "https://takeout.google.com/")),
        link: true,
    },
    Service {
        id: "deezer",
        name: "Deezer",
        line: "Deezer does not accept new apps any more. Your favorites come with the file of your data, a public playlist with its link.",
        steps: &["On deezer.com, open the settings of your account and ask for your personal data.", "Bring the Excel file (.xlsx) here as it is."],
        page: Some(("Deezer: your account", "https://www.deezer.com/account")),
        link: true,
    },
    Service {
        id: "soundcloud",
        name: "SoundCloud",
        line: "SoundCloud keeps its connection for paid artist accounts. A public playlist comes with its link.",
        steps: &[],
        page: None,
        link: true,
    },
    Service {
        id: "tidal",
        name: "TIDAL",
        line: "TIDAL opens its accounts to the apps it has approved, and Plume Music is not one of them. A file made by a transfer service works.",
        steps: &TRANSFER,
        page: None,
        link: false,
    },
    Service {
        id: "amazon",
        name: "Amazon Music",
        line: "Amazon opens its accounts to its partners only. A file made by a transfer service works.",
        steps: &TRANSFER,
        page: None,
        link: false,
    },
    Service {
        id: "qobuz",
        name: "Qobuz",
        line: "Qobuz opens its accounts to its partners only. A file made by a transfer service works.",
        steps: &TRANSFER,
        page: None,
        link: false,
    },
];

const TRANSFER: [&str; 3] = [
    "Use a transfer service that can export to a file, such as Soundiiz or TuneMyMusic. They are other companies, with their own terms and prices.",
    "There, connect your account and export your songs or your playlists as CSV.",
    "Bring the .csv file here.",
];

/// A piece of a card. Each is measured, then drawn at the same place.
enum Part {
    Text(String),
    Note(String),
    /// Something the person has to know (a refusal, the end of a sign-in).
    Warn(String),
    /// A numbered step, its number and its words.
    Step(usize, String),
    /// Under a step, in its column, or at the card's edge.
    Buttons(Vec<SetBtn>, bool),
    /// An address to copy.
    Copy(&'static str, On),
    /// A field, what it is for, what is typed.
    Field(&'static str, &'static str, String),
    Switch(&'static str, &'static str, On, bool),
    Tick(String, String, On, bool, bool),
    Progress(f32, String),
    /// A song not found (its key, its name), or one near it.
    Song(String, String, Vec<SetBtn>, bool),
    Line,
}

/// 12345 as "12 345" (French) or "12,345".
pub(super) fn count(n: usize) -> String {
    let s = n.to_string();
    let sep = if crate::i18n::french() { "\u{202f}" } else { "," };
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push_str(sep);
        }
        out.push(c);
    }
    out
}

fn some(n: usize, one: &'static str, many: &'static str) -> String {
    if n == 1 { tr(one).into() } else { fill(tr(many), &[&count(n)]) }
}

/// "today at 14:05", or the day.
pub(super) fn when(at: u64) -> String {
    let day = |t: u64| (t as i64 + crate::history::local_offset(t)).div_euclid(86_400);
    let secs = (at as i64 + crate::history::local_offset(at)).rem_euclid(86_400);
    let time = format!("{:02}:{:02}", secs / 3600, secs / 60 % 60);
    match day(now()) - day(at) {
        0 => fill(tr("today at {time}"), &[&time]),
        1 => fill(tr("yesterday at {time}"), &[&time]),
        n => fill(tr("{n} days ago"), &[&n.to_string()]),
    }
}

/// How long to wait, in words.
fn wait_text(secs: u64) -> String {
    if secs < 5400 { fill(tr("{m} min"), &[&secs.div_ceil(60).max(1).to_string()]) } else { fill(tr("{n} h"), &[&secs.div_ceil(3600).to_string()]) }
}

fn btn(label: &'static str, on: On) -> SetBtn {
    SetBtn::new(tr(label), Hit::Acc(on))
}

fn main_btn(label: &'static str, on: On) -> SetBtn {
    SetBtn { primary: true, ..btn(label, on) }
}

fn acc_of<'a>(d: &'a mut Disk, who: &str) -> &'a mut Account {
    if who == "spotify" { &mut d.spotify } else { &mut d.brainz }
}

fn name_of(who: &str) -> &'static str {
    if who == "spotify" { "Spotify" } else { "ListenBrainz" }
}

impl App {
    /// What is kept of the accounts (read at the first need).
    pub(super) fn acc(&mut self) -> &mut Store {
        self.accounts.store.get_or_insert_with(Store::load)
    }

    fn acc_url(&mut self, url: &str) {
        // (a test never opens the browser of this PC)
        #[cfg(feature = "test-hook")]
        if std::env::var_os("PLUME_MUSIC_TEST_PORT").is_some() {
            self.accounts.opened.push(url.into());
            return;
        }
        self.win.open(url);
    }

    // ───────────────────────── connections ─────────────────────────

    /// The id used to sign in: Plume Music's own when it has one, else the person's.
    fn acc_client(&mut self) -> String {
        if spotify::SPOTIFY_CLIENT_ID.is_empty() { self.acc().d.spotify_id.clone() } else { spotify::SPOTIFY_CLIENT_ID.into() }
    }

    fn acc_begin(&mut self, who: &'static str, signing: bool) -> (Arc<AtomicBool>, u64) {
        if let Some(b) = &self.accounts.busy {
            b.stop.store(true, Ordering::Release);
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.accounts.turn += 1;
        self.accounts.trouble.remove(who);
        self.accounts.retry = None;
        self.accounts.leaving = None;
        self.accounts.index = None;
        self.accounts.busy = Some(Busy { who, stop: stop.clone(), signing, step: 0, at: 0, all: 0, closed: 0 });
        (stop, self.accounts.turn)
    }

    /// Opens Spotify's page in the browser, waits for its answer, then reads the account.
    fn acc_connect(&mut self, cx: &mut Cx) {
        if spotify::SPOTIFY_CLIENT_ID.is_empty() {
            let id = self.accounts.id.trim().to_string();
            let id = if id.is_empty() { self.acc().d.spotify_id.clone() } else { id };
            if !spotify::id_ok(&id) {
                self.accounts
                    .trouble
                    .insert("spotify", tr("A Client ID is 32 letters and digits. Copy it from the settings of your app on Spotify's page.").into());
                cx.repaint();
                return;
            }
            let id = id.to_ascii_lowercase();
            let st = self.acc();
            if st.d.spotify_id != id {
                st.d.spotify_id = id;
                st.dirty = true;
                st.save();
            }
        }
        let client = self.acc_client();
        let (stop, turn) = self.acc_begin("spotify", true);
        let plan = self.acc().d.spotify.plan();
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let r = (|| {
                let hosts = Hosts::here();
                let door = oauth::Door::open()?;
                let url = Session::page(&hosts, &client, &door);
                sender.send(move |h, _| {
                    if let Some(app) = with_app(h).filter(|a| a.accounts.turn == turn) {
                        app.acc_url(&url);
                    }
                });
                let limit = std::env::var("PLUME_MUSIC_SIGN_LIMIT").ok().filter(|_| cfg!(feature = "test-hook")).and_then(|v| v.parse().ok());
                let (code, redirect, verifier) = door.wait(&stop, limit.map_or(oauth::LIMIT, Duration::from_secs))?;
                let mut s = Session::begin(hosts, &client, &code, &redirect, &verifier, keep(&sender, turn), &stop)?;
                sender.send(move |h, cx| {
                    let Some(app) = with_app(h).filter(|a| a.accounts.turn == turn) else { return };
                    if let Some(b) = &mut app.accounts.busy {
                        b.signing = false;
                    }
                    app.accounts.open = None;
                    app.accounts.id.clear();
                    let a = &mut app.acc().d.spotify;
                    (a.again, a.stopped, a.not_before) = (false, false, 0);
                    a.job.get_or_insert_default();
                    app.acc().dirty = true;
                    app.win.bring_to_front();
                    app.say(tr("Connected to Spotify"), cx);
                });
                s.bring(&plan, &stop, &mut give(&sender, turn, "spotify"))
            })();
            end(&sender, turn, "spotify", r);
        });
        cx.repaint();
    }

    /// ListenBrainz: the name (public), and the token for what is private.
    fn acc_brainz(&mut self, cx: &mut Cx) {
        let (name, token) = (self.accounts.name.trim().to_string(), self.accounts.token.trim().to_ascii_lowercase());
        let wrong = if !token.is_empty() && !brainz::token_ok(&token) {
            tr("This is not a ListenBrainz token. Copy it whole from the settings page of ListenBrainz.")
        } else if token.is_empty() && !brainz::name_ok(&name) {
            tr("Type your ListenBrainz user name.")
        } else {
            ""
        };
        if !wrong.is_empty() {
            self.accounts.trouble.insert("brainz", wrong.into());
            cx.repaint();
            return;
        }
        let (stop, turn) = self.acc_begin("brainz", true);
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let base = brainz::host();
            let r = if token.is_empty() { Ok(name) } else { brainz::whose(&base, &token, &stop) };
            let name = match r {
                Ok(n) => n,
                Err(e) => return end(&sender, turn, "brainz", Err(e)),
            };
            sender.send(move |h, cx| {
                let Some(app) = with_app(h).filter(|a| a.accounts.turn == turn) else { return };
                let st = app.acc();
                // (somebody else's account: nothing of the one before is known of it)
                if !st.d.brainz_name.eq_ignore_ascii_case(&name) {
                    st.d.brainz = Account::default();
                }
                st.d.brainz_name = name;
                st.d.brainz.again = false;
                st.dirty = true;
                st.set_brainz_token(&token);
                app.accounts.open = None;
                app.accounts.name.clear();
                app.accounts.token.clear();
                app.acc_refresh("brainz", cx);
            });
        });
        cx.repaint();
    }

    /// Reads the account from where it was left.
    fn acc_refresh(&mut self, who: &'static str, cx: &mut Cx) {
        let (client, refresh) = (self.acc_client(), self.acc().spotify_token());
        if who == "spotify" && (client.is_empty() || refresh.is_none()) {
            return;
        }
        let (stop, turn) = self.acc_begin(who, false);
        let st = self.acc();
        let (name, token) = (st.d.brainz_name.clone(), st.brainz_token());
        let a = acc_of(&mut st.d, who);
        (a.tried, a.stopped, a.not_before) = (now(), false, 0);
        a.job.get_or_insert_default();
        let plan = a.plan();
        st.dirty = true;
        if let Some(b) = &mut self.accounts.busy {
            (b.step, b.at) = (plan.from.step, plan.from.at);
        }
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let mut give = give(&sender, turn, who);
            let r = if who == "spotify" {
                Session::new(Hosts::here(), &client, refresh.as_deref().unwrap_or(""), keep(&sender, turn)).bring(&plan, &stop, &mut give)
            } else {
                brainz::bring(&brainz::host(), &name, &token, &plan, &stop, &mut give)
            };
            end(&sender, turn, who, r);
        });
        cx.repaint();
    }

    /// A piece of an account, into the library.
    fn acc_got(&mut self, who: &'static str, g: Got) {
        self.acc();
        let mut ix = self.accounts.index.take().unwrap_or_else(|| Index::of(&self.lib));
        let Some(st) = &mut self.accounts.store else { return };
        st.dirty = true;
        let Disk { spotify, brainz, wants, albums, artists, .. } = &mut st.d;
        let acc = if who == "spotify" { spotify } else { brainz };
        let mut shown = (0, 0, 0);
        let mut closed = 0;
        match g {
            Got::Liked { songs, at, all } => {
                take::liked(&mut self.lib, &mut ix, acc, wants, &songs, now());
                let at = acc.job.as_ref().filter(|j| j.step == 0).map_or(at, |j| at.max(j.at));
                acc.job = Some(Job { step: 0, at });
                acc.counts.songs = all.max(at);
                shown = (0, at, all);
            }
            Got::LikedDone => acc.whole = true,
            Got::List { list, stamp, at, all } => {
                let link = if who == "spotify" {
                    format!("https://open.spotify.com/playlist/{}", list.id)
                } else {
                    format!("https://listenbrainz.org/playlist/{}", list.id)
                };
                take::list(&mut self.lib, &mut ix, acc, wants, &list, &stamp, Some(link), now());
                acc.job = Some(Job { step: 1, at });
                acc.counts.lists = all;
                shown = (1, at, all);
            }
            Got::Closed { .. } => closed = 1,
            Got::Albums { albums: new, at, all } => {
                take::saved(albums, new, who);
                acc.job = Some(Job { step: 2, at });
                acc.counts.albums = all.max(at);
                shown = (2, at, all);
            }
            Got::Artists { artists: new, all } => {
                take::saved(artists, new, who);
                acc.counts.artists = all;
                shown = (3, 0, all);
            }
            // (the playlists that could be read, without those of the service itself)
            Got::Step(4..) => (acc.job, acc.last, acc.counts.lists) = (None, now(), acc.lists.len()),
            Got::Step(n) => {
                acc.job = Some(Job { step: n, at: 0 });
                shown = (n, 0, 0);
            }
        }
        self.accounts.index = Some(ix);
        if let Some(b) = &mut self.accounts.busy {
            b.closed += closed;
            if shown != (0, 0, 0) {
                (b.step, b.at, b.all) = shown;
            }
        }
        self.lib.dirty = true;
        self.accounts.look = true;
    }

    fn acc_end(&mut self, who: &'static str, r: Result<(), Fail>, cx: &mut Cx) {
        let busy = self.accounts.busy.take();
        self.accounts.index = None;
        let name = name_of(who);
        let st = self.acc();
        st.dirty = true;
        let a = acc_of(&mut st.d, who);
        let said = match &r {
            Ok(()) => match busy.map_or(0, |b| b.closed) {
                0 => String::new(),
                1 => fill(tr("One playlist belongs to {service} itself and cannot be read by an app. Import it with its link."), &[name]),
                n => filled("{n} playlists belong to {service} itself and cannot be read by an app. Import them with their links.", &[&n.to_string(), name]),
            },
            Err(Fail::Stopped) => String::new(),
            Err(Fail::Again) if who == "brainz" => tr("ListenBrainz does not know this token any more. Copy a new one from its settings page.").into(),
            Err(Fail::Again) => {
                a.again = true;
                tr("Spotify ended the connection (it lasts 180 days at most). Connect again: your songs stay, and only what is new is added.").into()
            }
            Err(Fail::Quota(s)) => {
                a.not_before = now() + s;
                filled("{service} asks to wait {time}. The rest comes by itself after that.", &[name, &wait_text(*s)])
            }
            Err(Fail::Refused) => tr("Nothing was connected: the access was not allowed on Spotify's page.").into(),
            Err(Fail::Premium) => tr(
                "Spotify refused. The account that made the app needs Premium, and another account has to be added to the users of the app on Spotify's page.",
            )
            .into(),
            Err(Fail::Id) => {
                tr("Spotify does not know this Client ID, or the address in step 3 is not in the settings of your app. Check both, then connect again.").into()
            }
            Err(Fail::Gone) => fill(tr("{service} does not find this account."), &[name]),
            Err(Fail::Late) => tr("No answer came from the browser. Press Connect to try again.").into(),
            Err(Fail::Net(_)) => fill(tr("{service} cannot be reached for now. What is already here stays, the rest is asked for again later."), &[name]),
        };
        // (a sign-in that did not come to its end leaves nothing to go on with)
        let goes_on = a.job.is_some() && r.as_ref().is_err_and(Fail::passes);
        if matches!(r, Err(Fail::Stopped)) {
            a.stopped = a.job.is_some();
        }
        self.accounts.retry = goes_on.then(|| Instant::now() + Duration::from_secs(120));
        if said.is_empty() {
            self.accounts.trouble.remove(who);
        } else {
            self.accounts.trouble.insert(who, said);
        }
        self.note(format!("account {who}: {r:?}"));
        self.rows_for = None;
        self.accounts.look = true;
        cx.repaint();
    }

    fn acc_stop(&mut self) {
        if let Some(b) = &self.accounts.busy {
            b.stop.store(true, Ordering::Release);
        }
    }

    /// Disconnected at once: the sign-in is forgotten; the songs stay, or go.
    fn acc_leave(&mut self, who: &'static str, keep: bool, cx: &mut Cx) {
        if self.accounts.busy.as_ref().is_some_and(|b| b.who == who) {
            self.acc_stop();
            self.accounts.turn += 1;
            self.accounts.busy = None;
        }
        (self.accounts.leaving, self.accounts.index, self.accounts.retry) = (None, None, None);
        self.accounts.trouble.remove(who);
        self.acc();
        let Some(st) = &mut self.accounts.store else { return };
        if !keep {
            take::forget(&mut self.lib, st, who);
        }
        *acc_of(&mut st.d, who) = Account::default();
        if who == "spotify" {
            st.set_spotify_token("");
        } else {
            st.d.brainz_name.clear();
            st.d.to_send.clear();
            st.d.send = false;
            st.set_brainz_token("");
        }
        self.lib.save();
        self.rows_for = None;
        self.say(fill(tr("{service} is disconnected"), &[name_of(who)]), cx);
    }

    // ───────────────────────── every tick ─────────────────────────

    pub(super) fn acc_tick(&mut self, cx: &mut Cx) {
        let begun = *self.accounts.begun.get_or_insert_with(Instant::now);
        if begun.elapsed() < REST {
            return;
        }
        if self.accounts.look_at.is_none() && !self.accounts.look {
            // the first time: what was cut goes on, and what is read every day is read
            self.accounts.look = true;
            for who in ["spotify", "brainz"] {
                let st = self.acc();
                let on = if who == "spotify" { st.spotify_token().is_some() } else { !st.d.brainz_name.is_empty() };
                let a = acc_of(&mut st.d, who);
                let day = a.daily && now().saturating_sub(a.tried) > 20 * 3600;
                if on && !a.again && now() >= a.not_before && (day || a.job.is_some() && !a.stopped) {
                    // (one at a time: the other one a little later)
                    if self.accounts.busy.is_none() { self.acc_refresh(who, cx) } else { self.accounts.retry = Some(Instant::now() + REST) }
                }
            }
        }
        if self.accounts.busy.is_none() && self.accounts.retry.is_some_and(|t| Instant::now() >= t) {
            self.accounts.retry = None;
            for who in ["spotify", "brainz"] {
                let st = self.acc();
                let on = if who == "spotify" { st.spotify_token().is_some() } else { !st.d.brainz_name.is_empty() };
                let a = acc_of(&mut st.d, who);
                if !on || a.again || a.stopped || a.job.is_none() && !(a.daily && now().saturating_sub(a.tried) > 20 * 3600) {
                    continue;
                }
                if now() < a.not_before || self.accounts.busy.is_some() {
                    self.accounts.retry = Some(Instant::now() + Duration::from_secs(60));
                } else {
                    self.acc_refresh(who, cx);
                }
            }
        }
        // the answers of the finder, a handful at a time: each writes the history and the names of the words kept
        let every = Duration::from_secs(if self.accounts.flushes < 3 { 2 } else { 15 });
        if !self.accounts.said.is_empty() && self.accounts.said_at.is_none_or(|t| t.elapsed() >= every) && !self.now_moving() {
            self.acc_flush();
            cx.repaint();
        }
        if self.accounts.look_at.is_some_and(|t| Instant::now() >= t) {
            self.accounts.look = true;
        }
        if self.accounts.look && self.accounts.said.is_empty() {
            self.acc_look();
        }
        self.acc_send();
        // (the library first: the accounts never say that a song is here before it is on the disk)
        if !self.lib.dirty {
            self.acc_saved();
        }
    }

    /// The library is on the disk: what is known of the accounts too.
    pub(super) fn acc_saved(&mut self) {
        if let Some(st) = &mut self.accounts.store {
            st.save();
        }
    }

    pub(super) fn acc_close(&mut self) {
        self.acc_stop();
        if let Some(w) = &self.accounts.work {
            w.stop.store(true, Ordering::Release);
        }
        self.acc_flush();
    }

    // ───────────────────────── the finder ─────────────────────────

    /// Looks for the songs without sound, those about to be played first.
    fn acc_look(&mut self) {
        self.accounts.look = false;
        // (nothing before an hour, unless something comes)
        self.accounts.look_at = Some(Instant::now() + Duration::from_secs(3600));
        if self.acc().d.paused {
            return;
        }
        let soon: Vec<String> = self.queue.iter().skip(self.qpos).take(4).cloned().collect();
        let Some(st) = &self.accounts.store else { return };
        let tasks = find::order(&self.lib, &st.d.wants, &soon, now());
        if let Some(w) = self.accounts.work.as_ref().filter(|_| self.accounts.hands > 0) {
            // (paused, then wanted again before the last answers: once those are there)
            if w.stop.load(Ordering::Acquire) {
                self.accounts.look = true
            } else {
                w.set(tasks)
            }
            return;
        }
        if tasks.is_empty() {
            return;
        }
        self.accounts.look_turn += 1;
        (self.accounts.looked, self.accounts.failed, self.accounts.hands, self.accounts.flushes) = (0, false, find::HANDS, 0);
        self.accounts.said_at = Some(Instant::now());
        let (turn, sender) = (self.accounts.look_turn, self.win.sender());
        self.accounts.work = Some(find::start(tasks, self.set.want_explicit(), move |s| {
            sender.send(move |h, cx| {
                let Some(app) = with_app(h).filter(|a| a.accounts.look_turn == turn) else { return };
                match s {
                    Some(s) => {
                        app.accounts.looked += 1;
                        app.accounts.failed |= s.1.is_err();
                        if s.1.is_ok() {
                            app.accounts.in_vain = 0;
                        }
                        app.accounts.said.push(s);
                    }
                    None => app.accounts.hands = app.accounts.hands.saturating_sub(1),
                }
                if app.accounts.hands == 0 {
                    app.acc_flush();
                    app.accounts.work = None;
                    if app.accounts.failed {
                        // (after two minutes, then less and less often)
                        app.accounts.look_at = Some(Instant::now() + Duration::from_secs(120 << app.accounts.in_vain.min(5)));
                        app.accounts.in_vain += 1;
                    }
                }
                if app.view == View::Accounts {
                    cx.repaint();
                }
            });
        }));
    }

    /// The songs found take their real key everywhere.
    fn acc_flush(&mut self) {
        let said = std::mem::take(&mut self.accounts.said);
        if said.is_empty() {
            return;
        }
        self.accounts.said_at = Some(Instant::now());
        self.accounts.flushes += 1;
        let keys: Vec<String> = said.iter().map(|s| s.0.clone()).collect();
        self.acc_put(said);
        if let Some(w) = &self.accounts.work {
            keys.iter().for_each(|k| w.over(k));
        }
    }

    fn acc_put(&mut self, said: Vec<Said>) {
        self.acc();
        let Some(st) = &mut self.accounts.store else { return };
        let mut found = Vec::new();
        for (k, r) in said {
            match r {
                Ok(Some(t)) => found.push((k, t)),
                Ok(None) => {
                    let w = st.d.wants.entry(k).or_default();
                    (w.tries, w.last) = (w.tries + 1, now());
                }
                Err(_) => {}
            }
        }
        st.dirty = true;
        // (a video whose name was missing keeps its key: it is not looked for any more)
        for (k, t) in &found {
            if *k == t.key {
                st.d.wants.remove(k);
            }
        }
        let moved = self.lib.found(found);
        st.moved(&moved);
        self.accounts.index = None;
        self.keys_moved(&moved);
        self.rows_for = None;
    }

    /// This song can be asked to play: it has a sound, or one can be looked for now.
    pub(super) fn startable(&self, key: &str) -> bool {
        self.lib.tracks.get(key).is_some_and(|t| {
            t.playable() || take::waiting(t) && self.accounts.store.as_ref().and_then(|s| s.d.wants.get(key)).is_none_or(|w| w.tries == 0 || w.due(now()))
        })
    }

    /// A song without sound yet is asked to play: it is looked for now, then it plays. False: not one of those.
    pub(super) fn acc_play(&mut self, i: usize, at: f64, cx: &mut Cx) -> bool {
        let Some(t) = self.queue.get(i).and_then(|k| self.lib.tracks.get(k)).filter(|t| take::waiting(t) && !t.playable()).cloned() else { return false };
        self.load_gen += 1;
        let g = self.load_gen;
        self.trouble.wait = None;
        (self.resume, self.queue_over, self.start_pos) = (None, false, at);
        self.st.pos = at;
        self.cross_cancel();
        self.loading = Some(t.key.clone());
        self.prepared = None;
        self.engine.send(crate::audio::Cmd::Next(None));
        self.acc_one(t, move |app, t, r, cx| {
            if app.load_gen != g {
                return;
            }
            match r {
                Ok(true) => app.play_from(app.qpos, at, cx),
                Ok(false) => {
                    app.loading = None;
                    app.say(fill(tr("Not found on YouTube Music: {s}"), &[&t.title]), cx);
                    match (app.qpos + 1..app.queue.len()).find(|j| app.startable(&app.queue[*j])) {
                        Some(j) => app.play_at(j, cx),
                        None => app.update_smtc(),
                    }
                }
                Err((e, online)) => {
                    let key = app.queue.get(app.qpos).cloned().unwrap_or(t.key);
                    app.song_failed(key, at, &e, online, false, cx);
                }
            }
        });
        self.update_smtc();
        cx.repaint();
        true
    }

    /// The next song has no sound yet: looked for before its turn.
    pub(super) fn acc_ahead(&mut self, key: &str) -> bool {
        let Some(t) = self.lib.tracks.get(key).filter(|t| take::waiting(t) && !t.playable()).cloned() else { return false };
        if self.startable(key) && self.resolving.insert(key.into()) {
            self.acc_one(t, |app, t, r, _| {
                app.resolving.remove(&t.key);
                if r == Ok(true) && !app.in_jam() && app.loading.is_none() {
                    app.prepare_next();
                }
            });
        }
        true
    }

    /// Looks for one song now; `then` is told whether it was found (or why it could not be asked, and whether the
    /// network is there).
    fn acc_one(&mut self, t: Track, then: impl FnOnce(&mut App, Track, Result<bool, (String, bool)>, &mut Cx) + Send + 'static) {
        let isrc = self.acc().d.wants.get(&t.key).map(|w| w.isrc.clone()).unwrap_or_default();
        let (sender, prefer) = (self.win.sender(), self.set.want_explicit());
        std::thread::spawn(move || {
            let r = find::ask(&find::Task { song: t.clone(), isrc }, prefer);
            let online = r.is_ok() || yt::reachable(&t);
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                let out = match &r {
                    Ok(f) => Ok(f.is_some()),
                    Err(e) => Err((e.clone(), online)),
                };
                app.acc_put(vec![(t.key.clone(), r)]);
                then(app, t, out, cx);
                cx.repaint();
            });
        });
    }

    fn acc_missing(&mut self) -> Vec<String> {
        let stamp = self.lib_stamp();
        let tries = self.acc().d.wants.values().map(|w| w.tries as usize).sum::<usize>() + self.acc().d.wants.len();
        if let Some((s, t, v)) = &self.accounts.missing_keys
            && (*s, *t) == (stamp, tries)
        {
            return v.clone();
        }
        let Some(st) = &self.accounts.store else { return Vec::new() };
        let v = find::missing(&self.lib, &st.d.wants);
        self.accounts.missing_keys = Some((stamp, tries, v.clone()));
        v
    }

    /// "Search" beside a song not found: what YouTube Music has that looks like it, for the person to choose.
    fn acc_near(&mut self, key: String, cx: &mut Cx) {
        if self.accounts.pick.as_ref().is_some_and(|p| p.key == key) {
            self.accounts.pick = None;
            return;
        }
        let Some(t) = self.lib.tracks.get(&key).cloned() else { return };
        self.accounts.pick = Some(Pick { key: key.clone(), asking: true, near: Vec::new() });
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let r = yt::search(&format!("{} {}", t.title, t.artist));
            sender.send(move |h, cx| {
                if let Some(p) = with_app(h).and_then(|a| a.accounts.pick.as_mut()).filter(|p| p.key == key) {
                    p.asking = false;
                    p.near = r.unwrap_or_default().into_iter().filter(|t| t.yt.is_some()).take(5).collect();
                    cx.repaint();
                }
            });
        });
        cx.repaint();
    }

    /// The albums saved in the accounts, but those already on the page.
    pub(super) fn acc_albums(&mut self, have: &[Card]) -> Vec<Card> {
        let id = |title: &str, artist: &str| take::ident(title, artist);
        self.acc_extra(
            0,
            have,
            |d| &d.albums,
            |c| id(&c.title, &c.sub),
            |s| {
                (
                    id(&s.title, &s.artist),
                    Card { kind: CardKind::Saved(s.title.clone(), s.artist.clone()), title: s.title.clone(), sub: s.artist.clone(), cover: s.cover.clone() },
                )
            },
        )
    }

    /// The artists followed in the accounts, but those already on the page.
    pub(super) fn acc_artists(&mut self, have: &[Card]) -> Vec<Card> {
        self.acc_extra(
            1,
            have,
            |d| &d.artists,
            |c| take::ident(&c.title, ""),
            |s| {
                (
                    take::ident(&s.title, ""),
                    Card { kind: CardKind::Artist(s.title.clone()), title: s.title.clone(), sub: tr("Followed").into(), cover: s.cover.clone() },
                )
            },
        )
    }

    fn acc_extra(
        &mut self,
        i: usize,
        have: &[Card],
        all: fn(&Disk) -> &Vec<Saved>,
        of: impl Fn(&Card) -> u64,
        card: impl Fn(&Saved) -> (u64, Card),
    ) -> Vec<Card> {
        let saved = all(&self.acc().d);
        let stamp = (have.len(), saved.len());
        if saved.is_empty() {
            return Vec::new();
        }
        if let Some((s, v)) = &self.accounts.extra[i]
            && *s == stamp
        {
            return v.clone();
        }
        let have: HashSet<u64> = have.iter().map(of).collect();
        let v: Vec<Card> = all(&self.acc().d).iter().map(card).filter(|(id, _)| !have.contains(id)).map(|c| c.1).collect();
        self.accounts.extra[i] = Some((stamp, v.clone()));
        v
    }

    /// The page of a saved album, once YouTube Music said which one it is; else the search with its name.
    pub(super) fn acc_open_album(&mut self, title: String, artist: String, play: bool, cx: &mut Cx) {
        self.say(tr("Opening the album…"), cx);
        let sender = self.win.sender();
        let from = self.view.clone();
        std::thread::spawn(move || {
            let r = find::album(&title, &artist);
            sender.send(move |h, cx| {
                // (another page was opened meanwhile)
                let Some(app) = with_app(h).filter(|a| a.view == from) else { return };
                app.toast = None;
                match r {
                    Ok(Some(id)) => {
                        app.go(View::Release(id), cx);
                        if play {
                            let keys = app.page_keys();
                            if !keys.is_empty() {
                                app.play_list(keys, 0, title, cx);
                            }
                        }
                    }
                    _ => {
                        app.query = format!("{artist} {title}").trim().into();
                        app.edit_shown = None;
                        app.go(View::Search, cx);
                        app.local_results = app.lib.search(&app.query);
                        app.run_search(cx);
                    }
                }
            });
        });
    }

    // ───────────────────────── files ─────────────────────────

    /// Files dropped on the window or chosen: read on another thread, then shown before anything is done.
    pub fn acc_files(&mut self, paths: Vec<PathBuf>, cx: &mut Cx) {
        if paths.is_empty() {
            return;
        }
        self.accounts.turn_file();
        let n = self.accounts.reading.unwrap_or(0);
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let r = files::read(&paths);
            sender.send(move |h, cx| {
                let Some(app) = with_app(h).filter(|a| a.accounts.reading == Some(n)) else { return };
                app.accounts.reading = None;
                match r {
                    Ok(b) => app.accounts.file = Some(Box::new(Preview::new(b))),
                    Err(Why::Closed) => app.accounts.file_said = tr("This file cannot be opened. It may be in use by another program.").into(),
                    Err(Why::Unknown) => {
                        app.accounts.file_said = tr("There are no songs to read in this file. The services below say which file to bring.").into()
                    }
                }
                cx.repaint();
            });
        });
        self.go(View::Accounts, cx);
    }

    /// Dropped on the window: a playlist file and songs as when they are opened, anything else as an export.
    pub fn dropped(&mut self, paths: Vec<PathBuf>, cx: &mut Cx) {
        if let [one] = &paths[..]
            && crate::m3u::is_list(one)
        {
            return self.import_list(one, cx);
        }
        let known = |p: &PathBuf| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| ["zip", "json", "xml", "csv", "tsv", "txt", "xlsx"].contains(&e.to_ascii_lowercase().as_str()))
        };
        if paths.iter().any(|p| known(p) || p.is_dir()) {
            return self.acc_files(paths, cx);
        }
        let line: Vec<String> = paths.iter().map(|p| format!("\"{}\"", p.display())).collect();
        self.open_args(&line.join(" "), cx);
    }

    fn acc_import(&mut self, cx: &mut Cx) {
        let Some(f) = self.accounts.file.take() else { return };
        self.acc();
        let Some(st) = &mut self.accounts.store else { return };
        let (songs, lists) = take::file(&mut self.lib, &mut st.d, &f.b, &f.picks, now());
        st.dirty = true;
        let mut heard = 0;
        if f.heard {
            let ix = Index::of(&self.lib);
            let list = f.b.heard.iter().map(|h| (h.at, h.secs, ix.key_of(&h.title, &h.artist), h.title.clone(), h.artist.clone())).collect();
            heard = self.history().bring(list);
            (self.recap.made, self.recap.heard) = (None, None);
        }
        self.accounts.index = None;
        self.accounts.look = true;
        self.rows_for = None;
        let mut said = vec![some(songs, "1 song added", "{n} songs added")];
        if lists > 0 {
            said.push(some(lists, "1 playlist", "{n} playlists"));
        }
        if heard > 0 {
            said.push(some(heard, "1 play in the history", "{n} plays in the history"));
        }
        self.accounts.file_said = said.join("  ·  ");
        let said = self.accounts.file_said.clone();
        self.say(said, cx);
    }

    // ───────────────────────── what is played, to ListenBrainz ─────────────────────────

    pub(super) fn acc_sends(&self) -> bool {
        self.accounts.store.as_ref().is_some_and(|s| s.d.send)
    }

    /// A song was heard: sent when it was at least half of it, or four minutes (ListenBrainz's rule).
    pub(super) fn acc_heard(&mut self, at: u64, heard: f64, key: &str, title: &str, artist: &str) {
        if !self.acc_sends() || title.is_empty() || artist.is_empty() {
            return;
        }
        let (dur, album) = self.lib.tracks.get(key).map(|t| (t.dur, t.album.clone())).unwrap_or_default();
        if heard >= 240.0 || dur > 0.0 && heard >= dur / 2.0 {
            self.acc().queue(brainz::Listen { at, title: title.into(), artist: artist.into(), album, dur: dur.round() as u32 });
        }
    }

    fn acc_send(&mut self) {
        if self.accounts.sending || !self.acc_sends() || self.accounts.send_at.is_some_and(|t| Instant::now() < t) {
            return;
        }
        let Some(st) = &self.accounts.store else { return };
        let list: Vec<_> = st.d.to_send.iter().take(50).cloned().collect();
        let token = st.brainz_token();
        if list.is_empty() || token.is_empty() {
            return;
        }
        self.accounts.sending = true;
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let r = brainz::send(&brainz::host(), &token, &list, &AtomicBool::new(false));
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                app.accounts.sending = false;
                app.accounts.send_at = Some(Instant::now() + Duration::from_secs(if r.is_ok() { 5 } else { 300 }));
                app.note(format!("listenbrainz: {} sent, {r:?}", list.len()));
                let st = app.acc();
                st.dirty = true;
                match r {
                    Ok(()) => st.d.to_send.retain(|l| !list.contains(l)),
                    Err(Fail::Again) => {
                        st.d.send = false;
                        app.accounts
                            .trouble
                            .insert("brainz", tr("ListenBrainz does not know this token any more. Copy a new one from its settings page.").into());
                    }
                    // (refused as they are: they would be refused again)
                    Err(e) if !e.passes() => st.d.to_send.retain(|l| !list.contains(l)),
                    Err(_) => {}
                }
                cx.repaint();
            });
        });
    }

    // ───────────────────────── the clicks ─────────────────────────

    pub(super) fn acc_typed(&mut self, text: String, cx: &mut Cx) {
        match self.edit_for {
            Some("acc_id") => self.accounts.id = text,
            Some("acc_name") => self.accounts.name = text,
            Some("acc_token") => self.accounts.token = text,
            _ => {}
        }
        cx.repaint();
    }

    pub(super) fn acc_text(&self, field: &str) -> String {
        match field {
            "acc_id" => self.accounts.id.clone(),
            "acc_name" => self.accounts.name.clone(),
            _ => self.accounts.token.clone(),
        }
    }

    /// Enter in a field.
    pub(super) fn acc_enter(&mut self, cx: &mut Cx) {
        let id = self.edit_for == Some("acc_id");
        self.edit_for = None;
        if id { self.acc_connect(cx) } else { self.acc_brainz(cx) }
    }

    /// Tab in a field: the other field of the card, or out of it.
    pub(super) fn acc_tab(&mut self, cx: &mut Cx) {
        self.edit_for = if self.edit_for == Some("acc_name") { Some("acc_token") } else { None };
        cx.repaint();
    }

    pub(super) fn acc_act(&mut self, on: On, cx: &mut Cx) {
        match on {
            On::Open(id) => {
                self.accounts.open = if self.accounts.open == Some(id) { None } else { Some(id) };
                // (the file of Spotify is explained in its card)
                self.accounts.show = Some(if id == SPOTIFY_FILE.id { "spotify" } else { id });
                self.edit_for = None;
                if id == "spotify" && self.accounts.id.is_empty() {
                    self.accounts.id = self.acc().d.spotify_id.clone();
                }
                if id == "brainz" && self.accounts.name.is_empty() {
                    self.accounts.name = self.acc().d.brainz_name.clone();
                }
            }
            On::Field(f) => {
                if self.edit_for != Some(f) {
                    self.edit_for = Some(f);
                }
            }
            On::Page(url) => self.acc_url(url),
            On::Tick(k) => self.accounts.tick(k),
            On::List(i) => {
                if let Some(b) = self.accounts.file.as_mut().and_then(|f| f.picks.lists.get_mut(i)) {
                    *b = !*b;
                }
            }
            On::Search(k) => self.acc_near(k, cx),
            On::Use(i) => {
                let Some(p) = self.accounts.pick.take() else { return };
                if let Some(t) = p.near.get(i) {
                    self.acc_put(vec![(p.key, Ok(Some(t.clone())))]);
                    self.say(tr("This song plays from now on"), cx);
                }
            }
            On::Forget(k) => {
                self.accounts.pick = None;
                self.lib.playlists.iter_mut().for_each(|p| p.tracks.retain(|t| *t != k));
                if let Some(t) = self.lib.tracks.get_mut(&k) {
                    (t.liked, t.added) = (false, 0);
                }
                self.acc().d.wants.remove(&k);
                self.acc().dirty = true;
                self.lib.dirty = true;
                self.rows_for = None;
            }
            On::Do(what) => match what {
                "connect" => {
                    self.accounts.show = Some("spotify");
                    self.acc_connect(cx);
                }
                "brainz" => {
                    self.accounts.show = Some("brainz");
                    self.acc_brainz(cx);
                }
                "refresh spotify" => self.acc_refresh("spotify", cx),
                "refresh brainz" => self.acc_refresh("brainz", cx),
                "stop" => self.acc_stop(),
                "leave spotify" => self.accounts.leaving = Some("spotify"),
                "leave brainz" => self.accounts.leaving = Some("brainz"),
                "stay" => self.accounts.leaving = None,
                "keep" | "drop" => {
                    if let Some(who) = self.accounts.leaving {
                        self.acc_leave(who, what == "keep", cx);
                    }
                }
                "daily spotify" | "daily brainz" => {
                    let st = self.acc();
                    let a = acc_of(&mut st.d, what.trim_start_matches("daily "));
                    a.daily = !a.daily;
                    st.dirty = true;
                }
                "send" => {
                    let st = self.acc();
                    st.d.send = !st.d.send && st.has_brainz_token();
                    st.d.to_send.clear();
                    st.dirty = true;
                }
                "copy" => self.acc_copy(oauth::REDIRECT, cx),
                "choose" => {
                    let files = plume_ui::dialogs::pick_files(self.win.hwnd, tr("Bring a file"));
                    if !files.is_empty() {
                        self.dropped(files, cx);
                    }
                }
                "link" => {
                    self.open_import(None, cx);
                    self.edit_shown = None;
                }
                "import" => self.acc_import(cx),
                "cancel" => {
                    self.accounts.turn_file();
                    self.accounts.reading = None;
                }
                "every" => {
                    if let Some(f) = &mut self.accounts.file {
                        f.every = !f.every;
                    }
                }
                "pause" => {
                    let st = self.acc();
                    st.d.paused = !st.d.paused;
                    st.dirty = true;
                    if self.acc().d.paused {
                        if let Some(w) = &self.accounts.work {
                            w.stop.store(true, Ordering::Release);
                        }
                    } else {
                        self.accounts.look = true;
                    }
                }
                "missing" => {
                    self.accounts.missing = !self.accounts.missing;
                    self.accounts.pick = None;
                }
                "again" => {
                    for w in self.acc().d.wants.values_mut() {
                        w.last = 0;
                    }
                    self.accounts.look = true;
                }
                _ => {}
            },
        }
        cx.repaint();
    }

    fn acc_copy(&mut self, text: &str, cx: &mut Cx) {
        #[cfg(feature = "test-hook")]
        if std::env::var_os("PLUME_MUSIC_TEST_PORT").is_some() {
            self.accounts.opened.push(format!("copied {text}"));
            self.say(tr("Copied"), cx);
            return;
        }
        if self.win.copy_text(text) {
            self.say(tr("Copied"), cx);
        }
    }

    // ───────────────────────── the page ─────────────────────────

    pub(super) fn paint_accounts(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, _page: Rect) -> f32 {
        let p = self.pal.clone();
        let mut y = y;
        self.accounts.fields.clear();
        self.big_title(c, rect(x, y, w, 44.0), tr("Accounts"));
        y += 50.0;
        let w = w.min(WIDE);
        let words = tr("Bring your songs and playlists from another service. They join your library here and play in Plume Music.");
        let h = c.text_height(words, w, Font::Body);
        c.text_block(words, rect(x, y, w, h), Font::Body, p.t2);
        y += h + 20.0;

        if let Some(parts) = self.finder_parts() {
            y = self.acc_card(c, x, y, w, "", "", parts);
        }
        let parts = self.file_parts();
        y = self.acc_card(c, x, y, w, tr("Bring a file"), "", parts);
        y = self.section(c, x, y + 14.0, w, tr("Connect an account"));
        self.acc_top("spotify", y);
        let (state, parts) = self.spotify_parts();
        y = self.acc_card(c, x, y, w, "Spotify", &state, parts);
        self.acc_top("brainz", y);
        let (state, parts) = self.brainz_parts();
        y = self.acc_card(c, x, y, w, "ListenBrainz", &state, parts);
        y = self.section(c, x, y + 14.0, w, tr("Other services"));
        for s in &SERVICES {
            self.acc_top(s.id, y);
            let parts = self.service_parts(s);
            y = self.acc_card(c, x, y, w, s.name, "", parts);
        }
        let words = tr(
            "Plume Music asks a service for your songs only when you connect it or refresh it. Sign-ins are sealed by Windows for your account on this PC. Files are read on this PC and sent nowhere. Each song is then looked for on YouTube Music by its title and artist.",
        );
        let h = c.text_height(words, w, Font::Small);
        c.text_block(words, rect(x, y + 6.0, w, h), Font::Small, p.t2);
        y + h + 24.0 + self.scroll
    }

    /// A card that was just used is folded, or says something at its top: the page goes there when it is out of sight.
    fn acc_top(&mut self, id: &str, y: f32) {
        if self.accounts.show.take_if(|s| *s == id).is_some() && y < super::TOP_H {
            self.scroll_to = (self.scroll + y - super::TOP_H - 10.0).max(0.0);
        }
    }

    /// The songs being looked for, those found, those not found.
    fn finder_parts(&mut self) -> Option<Vec<Part>> {
        let missing = self.acc_missing();
        let paused = self.acc().d.paused;
        let left = self.accounts.work.as_ref().map_or(0, |w| w.left()) + self.accounts.hands.min(1);
        let (busy, looked) = (self.accounts.hands > 0, self.accounts.looked);
        let waits = paused && self.acc().d.wants.values().any(|w| w.tries == 0);
        if !busy && !waits && missing.is_empty() {
            return None;
        }
        let mut v = Vec::new();
        if busy && !paused {
            let all = looked + left;
            let words = filled("Finding your songs: {n} of {total}", &[&count(looked), &count(all)]);
            v.push(Part::Progress(looked as f32 / all.max(1) as f32, words));
            v.push(Part::Note(
                tr("You can already play them all: the one you start is found first. This goes on after Plume Music is closed and opened again.").into(),
            ));
            v.push(Part::Buttons(vec![btn("Pause", On::Do("pause"))], false));
        } else if waits {
            let n = self.acc().d.wants.values().filter(|w| w.tries == 0).count();
            v.push(Part::Text(some(n, "1 song is still to be found.", "{n} songs are still to be found.")));
            v.push(Part::Buttons(vec![main_btn("Continue", On::Do("pause"))], false));
        }
        if !missing.is_empty() {
            if !v.is_empty() {
                v.push(Part::Line);
            }
            v.push(Part::Text(some(missing.len(), "1 song was not found on YouTube Music.", "{n} songs were not found on YouTube Music.")));
            v.push(Part::Note(tr("They keep their place in your playlists and are looked for again from time to time.").into()));
            let show = if self.accounts.missing { "Hide the list" } else { "Show the list" };
            v.push(Part::Buttons(vec![btn(show, On::Do("missing")), btn("Look again now", On::Do("again"))], false));
            if self.accounts.missing {
                for k in missing.iter().take(MOST) {
                    let Some(t) = self.lib.tracks.get(k) else { continue };
                    let bs = vec![btn("Search", On::Search(k.clone())), btn("Remove", On::Forget(k.clone()))];
                    v.push(Part::Song(t.title.clone(), t.artist.clone(), bs, false));
                    let Some(p) = self.accounts.pick.as_ref().filter(|p| p.key == *k) else { continue };
                    if p.asking {
                        v.push(Part::Note(tr("Searching…").into()));
                    } else if p.near.is_empty() {
                        v.push(Part::Note(tr("Nothing near was found.").into()));
                    }
                    for (i, t) in p.near.iter().enumerate() {
                        let by = format!("{}  ·  {}", t.artist, crate::library::clock(t.dur));
                        v.push(Part::Song(t.title.clone(), by, vec![main_btn("Use this one", On::Use(i))], true));
                    }
                }
                if missing.len() > MOST {
                    v.push(Part::Note(fill(tr("and {n} more"), &[&count(missing.len() - MOST)])));
                }
            }
        }
        Some(v)
    }

    fn file_parts(&mut self) -> Vec<Part> {
        let mut v = Vec::new();
        if self.accounts.reading.is_some() {
            v.push(Part::Progress(-1.0, tr("Reading the file…").into()));
            v.push(Part::Buttons(vec![btn("Cancel", On::Do("cancel"))], false));
            return v;
        }
        let Some(f) = &self.accounts.file else {
            v.push(Part::Text(tr("Works for everybody, without a key: drop here the file a service gives you with your songs, as it is.").into()));
            v.push(Part::Note(
                tr("Spotify, Apple Music and iTunes, YouTube Music (Google Takeout), Deezer, lists in CSV (Exportify, Soundiiz, TuneMyMusic) and M3U.").into(),
            ));
            if !self.accounts.file_said.is_empty() {
                v.push(Part::Warn(self.accounts.file_said.clone()));
            }
            v.push(Part::Buttons(vec![main_btn("Choose a file…", On::Do("choose")), btn("Paste a link…", On::Do("link"))], false));
            return v;
        };
        let b = &f.b;
        v.push(Part::Text(if b.from.is_empty() {
            tr("Here is what the file holds. Untick what you do not want.").into()
        } else {
            fill(tr("Here is what the file from {service} holds. Untick what you do not want."), &[b.from])
        }));
        if b.cut {
            v.push(Part::Warn(tr("A part of this file is damaged or too big, and was left out.").into()));
        }
        let mut row = |n: usize, what: &'static str, sub: &'static str, k: &'static str, on: bool| {
            if n > 0 {
                v.push(Part::Tick(format!("{}  {}", tr(what), count(n)), if sub.is_empty() { String::new() } else { tr(sub).into() }, On::Tick(k), on, false));
            }
        };
        row(b.liked.len(), "Liked songs", "", "liked", f.picks.liked);
        row(b.library.len(), "Other songs of the library", "They come as one playlist.", "library", f.picks.library.is_some());
        row(b.albums.len(), "Albums", "", "albums", f.picks.albums);
        row(b.artists.len(), "Followed artists", "", "artists", f.picks.artists);
        row(b.heard.len(), "Listening history", "For your Recap and For you, kept on this PC.", "heard", f.heard);
        row(b.lists.len(), "Playlists", "", "lists", f.lists);
        if f.lists {
            let n = if f.every { b.lists.len() } else { FEW.min(b.lists.len()) };
            for (i, l) in b.lists.iter().enumerate().take(n) {
                let name = if l.name.is_empty() { "…" } else { &l.name };
                v.push(Part::Tick(name.into(), some(l.songs.len(), "1 song", "{n} songs"), On::List(i), f.picks.lists.get(i) == Some(&true), true));
            }
            if b.lists.len() > FEW {
                v.push(Part::Buttons(vec![btn(if f.every { "Show less" } else { "Show all" }, On::Do("every"))], true));
            }
        }
        v.push(Part::Buttons(vec![main_btn("Import", On::Do("import")), btn("Cancel", On::Do("cancel"))], false));
        v
    }

    /// The reading of an account under way.
    fn busy_parts(&self, who: &str) -> Option<Vec<Part>> {
        let b = self.accounts.busy.as_ref().filter(|b| b.who == who)?;
        if b.signing {
            let words = if who == "spotify" { tr("Waiting for your answer on Spotify's page, in your browser…") } else { tr("Connecting…") };
            return Some(vec![Part::Progress(-1.0, words.into()), Part::Buttons(vec![btn("Cancel", On::Do("stop"))], false)]);
        }
        let what = match b.step {
            0 => tr("Liked songs"),
            1 => tr("Playlists"),
            2 => tr("Albums"),
            _ => tr("Artists"),
        };
        // (a space before it in French)
        let colon = if crate::i18n::french() { "\u{a0}:" } else { ":" };
        let words = if b.all > 0 { format!("{what}{colon} {}", filled("{n} of {total}", &[&count(b.at), &count(b.all)])) } else { format!("{what}…") };
        Some(vec![Part::Progress(if b.all > 0 { b.at as f32 / b.all as f32 } else { -1.0 }, words), Part::Buttons(vec![btn("Stop", On::Do("stop"))], false)])
    }

    fn state_text(&mut self, who: &str) -> String {
        let busy = self.accounts.busy.as_ref().is_some_and(|b| b.who == who && !b.signing);
        let a = acc_of(&mut self.acc().d, who);
        if a.again {
            tr("Sign-in ended").into()
        } else if busy {
            tr("Reading…").into()
        } else if a.job.is_some() {
            tr("Not finished").into()
        } else if a.last > 0 {
            fill(tr("Refreshed {when}"), &[&when(a.last)])
        } else {
            tr("Connected").into()
        }
    }

    fn counts_text(&mut self, who: &str) -> String {
        let n = acc_of(&mut self.acc().d, who).counts;
        let all = [
            (n.songs, "1 liked song", "{n} liked songs"),
            (n.lists, "1 playlist", "{n} playlists"),
            (n.albums, "1 album", "{n} albums"),
            (n.artists, "1 artist", "{n} artists"),
        ];
        all.into_iter().filter(|a| a.0 > 0).map(|(n, one, many)| some(n, one, many)).collect::<Vec<_>>().join("  ·  ")
    }

    /// "Disconnect" was pressed.
    fn leaving_parts(who: &str) -> Vec<Part> {
        vec![
            Part::Text(fill(tr("{service} is forgotten here at once. What about the songs it brought?"), &[name_of(who)])),
            Part::Note(tr("Removing them leaves the songs you had before, those you have played and those you put in other playlists.").into()),
            Part::Buttons(
                vec![main_btn("Keep the songs", On::Do("keep")), SetBtn { danger: true, ..btn("Remove them", On::Do("drop")) }, btn("Cancel", On::Do("stay"))],
                false,
            ),
        ]
    }

    fn spotify_parts(&mut self) -> (String, Vec<Part>) {
        let on = self.acc().spotify_on();
        let mut v = Vec::new();
        if let Some(t) = self.accounts.trouble.get("spotify") {
            v.push(Part::Warn(t.clone()));
        }
        if on && self.accounts.leaving == Some("spotify") {
            return (self.state_text("spotify"), Self::leaving_parts("spotify"));
        }
        if on && self.accounts.open != Some("spotify") {
            if let Some(b) = self.busy_parts("spotify") {
                v.extend(b);
                return (self.state_text("spotify"), v);
            }
            let counts = self.counts_text("spotify");
            if !counts.is_empty() {
                v.push(Part::Text(counts));
            }
            let a = &self.acc().d.spotify;
            let (again, job, daily) = (a.again, a.job.is_some(), a.daily);
            let main = if again {
                main_btn("Connect again", On::Do("connect"))
            } else if job {
                main_btn("Continue", On::Do("refresh spotify"))
            } else {
                main_btn("Refresh", On::Do("refresh spotify"))
            };
            v.push(Part::Switch(
                "Refresh once a day",
                "When Plume Music starts. Adds what is new, and never removes or reorders anything here.",
                On::Do("daily spotify"),
                daily,
            ));
            v.push(Part::Buttons(vec![main, btn("Disconnect", On::Do("leave spotify"))], false));
            return (self.state_text("spotify"), v);
        }
        if let Some(b) = self.busy_parts("spotify") {
            v.extend(b);
            return (String::new(), v);
        }
        v.push(Part::Text(tr("Your liked songs, playlists, albums and followed artists, read from your account and refreshed when you want.").into()));
        if self.accounts.open == Some("spotify") {
            v.push(Part::Text(
                tr("Before you start: this needs a Spotify Premium account, and Spotify asks you to connect again every 180 days. It takes about five minutes, once.").into(),
            ));
            if spotify::SPOTIFY_CLIENT_ID.is_empty() {
                v.push(Part::Step(1, tr("Open Spotify's page for apps and sign in there. If it asks, accept its terms.").into()));
                v.push(Part::Buttons(vec![btn("Open Spotify's page", On::Page(spotify::DASHBOARD))], true));
                v.push(Part::Step(2, tr("Press “Create app”. Type any name and description, for example “My music”.").into()));
                v.push(Part::Step(3, tr("In “Redirect URIs”, paste this address and press “Add”.").into()));
                v.push(Part::Copy(oauth::REDIRECT, On::Do("copy")));
                v.push(Part::Step(4, tr("Tick “Web API”, accept the terms, then press “Save”.").into()));
                v.push(Part::Step(5, tr("In the settings of the app, copy the “Client ID” and paste it here.").into()));
                v.push(Part::Field("acc_id", "Client ID", self.accounts.id.clone()));
                let id = self.accounts.id.trim();
                if !id.is_empty() {
                    let said = if spotify::id_ok(id) { tr("This looks right.") } else { tr("A Client ID is 32 letters and digits.") };
                    v.push(Part::Step(0, said.into()));
                }
                v.push(Part::Step(
                    6,
                    tr("Press “Connect”: Spotify's page opens in your browser and asks for your agreement. Plume Music never sees your password.").into(),
                ));
            }
            v.push(Part::Buttons(vec![main_btn("Connect", On::Do("connect")), btn("Close", On::Open("spotify"))], false));
            return (String::new(), v);
        }
        if self.accounts.open == Some(SPOTIFY_FILE.id) {
            self.steps(&SPOTIFY_FILE, &mut v);
            return (String::new(), v);
        }
        v.push(Part::Note(tr("Connecting asks for a Premium account. Without Premium, bring the file of your data: it works for every account.").into()));
        v.push(Part::Buttons(
            vec![main_btn("Connect Spotify", On::Open("spotify")), btn("How to get my file", On::Open(SPOTIFY_FILE.id)), btn("Paste a link…", On::Do("link"))],
            false,
        ));
        (String::new(), v)
    }

    fn brainz_parts(&mut self) -> (String, Vec<Part>) {
        let on = !self.acc().d.brainz_name.is_empty();
        let mut v = Vec::new();
        if let Some(t) = self.accounts.trouble.get("brainz") {
            v.push(Part::Warn(t.clone()));
        }
        if on && self.accounts.leaving == Some("brainz") {
            return (self.state_text("brainz"), Self::leaving_parts("brainz"));
        }
        let busy = self.busy_parts("brainz");
        if on && self.accounts.open != Some("brainz") {
            let counts = if busy.is_some() { String::new() } else { self.counts_text("brainz") };
            let name = self.acc().d.brainz_name.clone();
            v.push(Part::Text(if counts.is_empty() { name } else { format!("{name}  ·  {counts}") }));
            if let Some(b) = busy {
                v.extend(b);
                return (self.state_text("brainz"), v);
            }
            let st = self.acc();
            let (daily, send, token, job) = (st.d.brainz.daily, st.d.send, st.has_brainz_token(), st.d.brainz.job.is_some());
            v.push(Part::Switch(
                "Refresh once a day",
                "When Plume Music starts. Adds what is new, and never removes or reorders anything here.",
                On::Do("daily brainz"),
                daily,
            ));
            if token {
                v.push(Part::Switch(
                    "Send what I listen to",
                    "The title, artist, album and time of each song you play go to your public ListenBrainz profile. Nothing is sent while this is off.",
                    On::Do("send"),
                    send,
                ));
            } else {
                v.push(Part::Note(tr("With your token, Plume Music can also read your private playlists and send what you listen to.").into()));
            }
            let main = main_btn(if job { "Continue" } else { "Refresh" }, On::Do("refresh brainz"));
            let change = if token { "Change the account" } else { "Add my token" };
            v.push(Part::Buttons(vec![main, btn(change, On::Open("brainz")), btn("Disconnect", On::Do("leave brainz"))], false));
            return (self.state_text("brainz"), v);
        }
        if let Some(b) = busy {
            v.extend(b);
            return (String::new(), v);
        }
        v.push(Part::Text(tr("A free and open listening diary, made by the people behind MusicBrainz. Brings your loved songs and your playlists.").into()));
        if self.accounts.open != Some("brainz") {
            v.push(Part::Buttons(vec![main_btn("Connect ListenBrainz", On::Open("brainz"))], false));
            return (String::new(), v);
        }
        v.push(Part::Field("acc_name", "User name", self.accounts.name.clone()));
        v.push(Part::Note(tr("Optional: your token, from the settings page of ListenBrainz, for private playlists and to send what you listen to.").into()));
        v.push(Part::Field("acc_token", "Token (optional)", "•".repeat(self.accounts.token.chars().count())));
        v.push(Part::Buttons(
            vec![main_btn("Connect", On::Do("brainz")), btn("Open ListenBrainz's settings", On::Page(brainz::SETTINGS)), btn("Close", On::Open("brainz"))],
            false,
        ));
        (String::new(), v)
    }

    fn steps(&self, s: &Service, v: &mut Vec<Part>) {
        for (i, step) in s.steps.iter().enumerate() {
            v.push(Part::Step(i + 1, tr(step).into()));
        }
        let mut bs = vec![main_btn("Choose a file…", On::Do("choose"))];
        if let Some((label, url)) = s.page {
            bs.push(btn(label, On::Page(url)));
        }
        bs.push(btn("Close", On::Open(s.id)));
        v.push(Part::Buttons(bs, false));
    }

    fn service_parts(&self, s: &Service) -> Vec<Part> {
        let mut v = vec![Part::Text(tr(s.line).into())];
        if self.accounts.open == Some(s.id) {
            self.steps(s, &mut v);
            return v;
        }
        let mut bs = Vec::new();
        if !s.steps.is_empty() {
            bs.push(btn("How to get my file", On::Open(s.id)));
        }
        if s.link {
            bs.push(btn("Paste a link…", On::Do("link")));
        }
        v.push(Part::Buttons(bs, false));
        v
    }

    /// A card: its name, its state at the right, its parts. Returns the y under it.
    #[allow(clippy::too_many_arguments)]
    fn acc_card(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, title: &str, state: &str, parts: Vec<Part>) -> f32 {
        let head = if title.is_empty() { 0.0 } else { 34.0 };
        let (ix, iw) = (x + PAD, w - 2.0 * PAD);
        let h: f32 = parts.iter().map(|p| self.acc_part(c, ix, 0.0, iw, p, false)).sum();
        let card = rect(x, y, w, PAD * 2.0 + head + h - 10.0);
        let next = card.bottom() + 14.0;
        if card.bottom() < 0.0 || card.y > self.view_h {
            // (a field out of sight stays known, so that its text stays)
            return next;
        }
        let p = self.pal.clone();
        self.panel_card(c, card);
        let mut y = card.y + PAD;
        if head > 0.0 {
            let sw = if state.is_empty() { 0.0 } else { c.text_width(state, Font::Small).ceil() + 2.0 };
            c.text(title, rect(ix, y - 4.0, iw - sw - 12.0, 28.0), Font::Large, p.t1, Align::Left);
            c.note(rect(ix, y - 4.0, iw - sw - 12.0, 28.0), Role::Heading, title, St::default(), &("account", title));
            if sw > 0.0 {
                c.text(state, rect(ix + iw - sw, y - 4.0, sw, 28.0), Font::Small, p.t2, Align::Right);
            }
            y += head;
        }
        for part in &parts {
            y += self.acc_part(c, ix, y, iw, part, true);
        }
        next
    }

    /// One part: its height with the room under it; drawn when `draw`.
    fn acc_part(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, part: &Part, draw: bool) -> f32 {
        const COL: f32 = 38.0;
        let p = self.pal.clone();
        match part {
            Part::Line => {
                if draw {
                    c.hline(x, y + 4.0, w, p.line);
                }
                18.0
            }
            Part::Text(s) | Part::Note(s) => {
                let (font, ink) = if matches!(part, Part::Text(_)) { (Font::Body, p.t1) } else { (Font::Small, p.t2) };
                let h = c.text_height(s, w, font).ceil();
                if draw {
                    c.text_block(s, rect(x, y, w, h), font, ink);
                }
                h + 10.0
            }
            Part::Warn(s) => {
                let h = c.text_height(s, w - 58.0, Font::Body).ceil();
                if draw {
                    let r = rect(x, y, w, h + 22.0);
                    c.fill_round(r, 12.0, p.accent.fade(if p.dark { 0.16 } else { 0.1 }));
                    c.icon(&ic::INFO, rect(x + 15.0, y + 11.0, 17.0, 17.0), p.accent);
                    c.text_block(s, rect(x + 44.0, y + 11.0, w - 58.0, h), Font::Body, p.t1);
                    c.note(r, Role::Text, s, St::default(), &("said", s.as_str()));
                }
                h + 34.0
            }
            Part::Step(n, s) => {
                let h = c.text_height(s, w - COL, Font::Body).ceil();
                // (the first one stands clear of the words before it)
                let gap = if *n == 1 { 8.0 } else { 0.0 };
                let y = y + gap;
                if draw {
                    if *n > 0 {
                        let r = rect(x, y - 3.0, 24.0, 24.0);
                        c.fill_round(r, 12.0, p.fill2);
                        c.text(&n.to_string(), r, Font::SmallBold, p.t1, Align::Center);
                    }
                    c.text_block(s, rect(x + COL, y, w - COL, h), Font::Body, if *n > 0 { p.t1 } else { p.t2 });
                }
                gap + h.max(20.0) + 10.0
            }
            Part::Buttons(bs, under) => {
                let x0 = x + if *under { COL } else { 0.0 };
                let (mut bx, mut by) = (x0, if *under { y } else { y + 4.0 });
                for b in bs {
                    let made = made(b);
                    let bw = c.btn_w(&made).min(w);
                    if bx > x0 && bx + bw > x + w {
                        (bx, by) = (x0, by + BTN_H + 8.0);
                    }
                    if draw {
                        self.button(c, rect(bx, by, bw, BTN_H), &made, b.hit.clone());
                    }
                    bx += bw + 10.0;
                }
                by - y + BTN_H + 12.0
            }
            Part::Copy(s, on) => {
                let b = Btn::new(tr("Copy")).icon(&icons::COPY);
                let bw = c.btn_w(&b);
                if draw {
                    let tw = c.text_width(s, Font::BodyBold).ceil() + 28.0;
                    let r = rect(x + COL, y, tw.min(w - COL - bw - 10.0), BTN_H);
                    c.fill_round(r, 10.0, p.fill);
                    c.text(s, r.inset_xy(14.0, 0.0), Font::BodyBold, p.t1, Align::Left);
                    c.note(r, Role::Text, s, St::default(), &"redirect");
                    self.button(c, rect(r.right() + 10.0, y, bw, BTN_H), &b, Hit::Acc(on.clone()));
                }
                BTN_H + 14.0
            }
            Part::Field(name, what, text) => {
                // (the one of the steps is under its step)
                let x = if *name == "acc_id" { x + COL } else { x };
                let fw = (w - COL).min(420.0);
                if draw {
                    c.text(tr(what), rect(x, y - 2.0, fw, 18.0), Font::Small, p.t2, Align::Left);
                    let r = rect(x, y + 20.0, fw, 38.0);
                    let hit = Hit::Acc(On::Field(name));
                    let on = self.edit_for == Some(*name);
                    c.field(r, tr(what), on, self.st(&hit), &hit);
                    self.accounts.fields.push((name, r));
                    if !on || self.acc_field_hidden(r) {
                        c.text(text, r.inset_xy(14.0, 0.0), Font::Body, p.t1, Align::Left);
                    }
                    self.hits.add(r, hit);
                }
                70.0
            }
            Part::Switch(label, sub, on, is) => {
                let ww = w - 60.0;
                let h = c.text_height(tr(sub), ww, Font::Small).ceil();
                if draw {
                    c.text(tr(label), rect(x, y, ww, 20.0), Font::Body, p.t1, Align::Left);
                    c.text_block(tr(sub), rect(x, y + 22.0, ww, h), Font::Small, p.t2);
                    let hit = Hit::Acc(on.clone());
                    let r = rect(x + w - plume_ui::parts::TOGGLE_W, y + 4.0, plume_ui::parts::TOGGLE_W, plume_ui::parts::TOGGLE_H);
                    c.toggle(r, tr(label), self.st(&hit).on(*is), &hit);
                    self.hits.add(rect(r.x - 8.0, r.y - 8.0, r.w + 16.0, r.h + 16.0), hit);
                }
                h + 38.0
            }
            Part::Tick(label, sub, on, is, under) => {
                let x0 = x + if *under { COL - 8.0 } else { 0.0 };
                if draw {
                    let hit = Hit::Acc(on.clone());
                    let r = rect(x0, y, w - (x0 - x), 28.0);
                    c.tick(rect(x0, y + 4.0, 20.0, 20.0), label, self.st(&hit).on(*is), &hit);
                    let sw = if sub.is_empty() { 0.0 } else { (c.text_width(sub, Font::Small).ceil() + 4.0).min(r.w * 0.55) };
                    let lw = (c.text_width(label, if *under { Font::Body } else { Font::BodyBold }).ceil() + 2.0).min(r.w - 46.0 - sw);
                    c.text(label, rect(x0 + 32.0, y, lw, 28.0), if *under { Font::Body } else { Font::BodyBold }, p.t1, Align::Left);
                    if sw > 0.0 {
                        c.text(sub, rect(x0 + 32.0 + lw + 12.0, y, r.w - 44.0 - lw, 28.0), Font::Small, p.t2, Align::Left);
                    }
                    self.hits.add(r, hit);
                }
                32.0
            }
            Part::Progress(v, s) => {
                if draw {
                    c.text(s, rect(x, y, w, 20.0), Font::BodyBold, p.t1, Align::Left);
                    let r = rect(x, y + 28.0, w, 6.0);
                    if *v >= 0.0 {
                        c.progress(r, v.clamp(0.0, 1.0), &("accounts", "progress"));
                    } else {
                        c.fill_round(r, 3.0, p.fill2);
                    }
                }
                48.0
            }
            Part::Song(title, by, bs, under) => {
                let x0 = x + if *under { COL } else { 0.0 };
                let bw: f32 = bs.iter().map(|b| c.btn_w(&made(b)) + 8.0).sum();
                if draw && y < self.view_h && y > -60.0 {
                    let tw = w - (x0 - x) - bw - 12.0;
                    c.text(title, rect(x0, y, tw, 20.0), Font::BodyBold, p.t1, Align::Left);
                    c.text(by, rect(x0, y + 19.0, tw, 18.0), Font::Small, p.t2, Align::Left);
                    let mut bx = x + w - bw + 8.0;
                    for b in bs {
                        let made = made(b);
                        let one = c.btn_w(&made);
                        self.button(c, rect(bx, y + 3.0, one, BTN_H), &made, b.hit.clone());
                        bx += one + 8.0;
                    }
                }
                48.0
            }
        }
    }

    /// The text field of Windows is not drawn here: under the bar at the top of the page, or out of the window.
    pub(super) fn acc_field_hidden(&self, r: Rect) -> bool {
        r.y < super::TOP_H || r.bottom() > self.view_h - 4.0 || self.now_open || self.modal.is_some()
    }

    /// The rows of the settings page.
    pub(super) fn accounts_rows(&mut self) -> Vec<SetRow> {
        let st = self.acc();
        let mut on = Vec::new();
        if st.spotify_on() {
            on.push("Spotify");
        }
        if !st.d.brainz_name.is_empty() {
            on.push("ListenBrainz");
        }
        let sub = if on.is_empty() {
            tr("Bring your songs and playlists from Spotify, Apple Music, YouTube Music, Deezer and others.").to_string()
        } else {
            fill(tr("Connected: {services}"), &[&on.join(", ")])
        };
        let other = SetRow::new(tr("Your music from other services"), sub, Ctl::Buttons(vec![SetBtn::new(tr("Open"), Hit::Action("accounts"))]));
        self.me_row().into_iter().chain([other]).collect()
    }
}

/// The button as it is drawn.
fn made(b: &SetBtn) -> Btn<'_> {
    let made = Btn::new(&b.label);
    match (b.danger, b.primary) {
        (true, _) => made.tone(Tone::Danger),
        (_, true) => made.primary(),
        _ => made,
    }
}

impl Preview {
    fn new(b: Brought) -> Preview {
        let google = b.from == "YouTube Music";
        let name = if b.from.is_empty() { tr("Imported library").to_string() } else { fill(tr("{service} library"), &[b.from]) };
        let picks = Picks {
            liked: true,
            library: Some(name),
            lists: vec![true; b.lists.len()],
            albums: true,
            // (every channel followed on YouTube is in there, music or not)
            artists: !google,
        };
        Preview { lists: true, every: false, heard: false, picks, b }
    }
}

impl Accounts {
    /// Another file: the one before is not waited for any more.
    fn turn_file(&mut self) {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        self.reading = Some(N.fetch_add(1, Ordering::Relaxed));
        self.file = None;
        self.file_said.clear();
    }

    fn tick(&mut self, k: &str) {
        let Some(f) = &mut self.file else { return };
        match k {
            "liked" => f.picks.liked = !f.picks.liked,
            "albums" => f.picks.albums = !f.picks.albums,
            "artists" => f.picks.artists = !f.picks.artists,
            "heard" => f.heard = !f.heard,
            "library" => {
                let name = Preview::new(Brought { from: f.b.from, ..Default::default() }).picks.library;
                f.picks.library = if f.picks.library.is_some() { None } else { name };
            }
            _ => {
                f.lists = !f.lists;
                f.picks.lists.fill(f.lists);
            }
        }
    }
}

type Sender = plume_ui::Sender;

/// Keeps the sign-in that replaces the one before.
fn keep(sender: &Sender, turn: u64) -> spotify::Keep {
    let sender = *sender;
    Box::new(move |t: &str| {
        let t = t.to_string();
        sender.send(move |h, _| {
            // (disconnected meanwhile: nothing comes back)
            if let Some(app) = with_app(h).filter(|a| a.accounts.turn == turn) {
                app.acc().set_spotify_token(&t);
            }
        });
    })
}

fn give(sender: &Sender, turn: u64, who: &'static str) -> impl FnMut(Got) -> bool + use<> {
    let sender = *sender;
    move |g: Got| {
        sender.send(move |h, cx| {
            let Some(app) = with_app(h).filter(|a| a.accounts.turn == turn) else { return };
            app.acc_got(who, g);
            if app.view == View::Accounts {
                cx.repaint();
            }
        });
        true
    }
}

fn end(sender: &Sender, turn: u64, who: &'static str, r: Result<(), Fail>) {
    sender.send(move |h, cx| {
        if let Some(app) = with_app(h).filter(|a| a.accounts.turn == turn) {
            app.acc_end(who, r, cx);
        }
    });
}

/// For the tests: what the page knows (no sign-in, no token), files brought as if dropped.
#[cfg(feature = "test-hook")]
pub fn hook(app: &mut App, cmd: &serde_json::Value, cx: &mut Cx) -> serde_json::Value {
    use serde_json::json;
    if let Some(l) = cmd["drop"].as_array() {
        app.dropped(l.iter().filter_map(|p| p.as_str()).map(PathBuf::from).collect(), cx);
    }
    if cmd["open_page"].as_bool() == Some(true) {
        app.go(View::Accounts, cx);
    }
    if cmd["forget_opened"].as_bool() == Some(true) {
        app.accounts.opened.clear();
    }
    let missing = app.acc_missing().len();
    let st = app.acc();
    let one = |a: &Account| {
        json!({ "last": a.last, "again": a.again, "stopped": a.stopped, "daily": a.daily, "whole": a.whole, "not_before": a.not_before,
            "job": a.job.as_ref().map(|j| (j.step, j.at)), "lists": a.lists.len(), "liked": a.liked.len(), "seen": a.seen.len(),
            "counts": [a.counts.songs, a.counts.lists, a.counts.albums, a.counts.artists] })
    };
    let out = json!({
        "spotify": one(&st.d.spotify), "brainz": one(&st.d.brainz), "spotify_on": st.spotify_on(), "signed": st.spotify_token().is_some(),
        "brainz_name": st.d.brainz_name, "send": st.d.send, "to_send": st.d.to_send.len(), "wants": st.d.wants.len(), "paused": st.d.paused,
        "albums": st.d.albums.len(), "artists": st.d.artists.len(), "missing": missing,
    });
    let mut out = out;
    let a = &app.accounts;
    out["busy"] = json!(a.busy.as_ref().map(|b| json!({ "who": b.who, "signing": b.signing, "step": b.step, "at": b.at, "all": b.all })));
    out["trouble"] = json!(a.trouble);
    out["opened"] = json!(a.opened);
    out["finding"] = json!({ "hands": a.hands, "looked": a.looked, "left": a.work.as_ref().map(|w| w.left()), "buffer": a.said.len() });
    out["reading"] = json!(a.reading.is_some());
    out["file_said"] = json!(a.file_said);
    out["near"] = json!(a.pick.as_ref().map(|p| p.near.len()));
    out["preview"] =
        json!(a.file.as_ref().map(|f| json!({ "from": f.b.from, "liked": f.b.liked.len(), "library": f.b.library.len(), "lists": f.b.lists.len(),
        "albums": f.b.albums.len(), "artists": f.b.artists.len(), "heard": f.b.heard.len() })));
    out["passing"] = json!(app.lib.tracks.keys().filter(|k| k.starts_with(take::PASSING)).count());
    out["liked_songs"] = json!(app.lib.tracks.values().filter(|t| t.liked).count());
    out["playlists"] = json!(app.lib.playlists.iter().map(|p| json!({ "name": p.name, "id": p.id, "n": p.tracks.len() })).collect::<Vec<_>>());
    out
}
