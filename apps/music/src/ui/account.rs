//! The Plume account in the window: the page of the first start, the page "Plume account" (Settings), the small sign of
//! the sidebar, and when an exchange is made. Everything that waits (browser, server, disk) is on a thread; one thing is
//! asked at a time, and an answer that is not waited for any more is dropped. Without a server address built in nothing
//! of this is shown, and nothing runs.

use super::{
    App, Hit, View,
    accounts::{count, when},
    draw::{self, ic},
    settings_view::{Ctl, SetBtn, SetRow},
    with_app,
};
use crate::{
    account::{self, Done, Door, tie},
    accounts::{oauth, web},
    art,
    i18n::{fill, tr},
    library::now,
};
use plume_account::client::{Device, Fail, challenge};
use plume_ui::{
    Align, Btn, Canvas, Color, Cx, Event, Font, Rect, Role, St,
    icons::{self, Icon, Part::P},
    rect,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// The first exchange after the start; then this long after the last change, and never later than that after the first.
const REST: Duration = Duration::from_secs(4);
const QUIET: Duration = Duration::from_secs(3);
const LATEST: Duration = Duration::from_secs(15);
/// Is there something new? Asked this often while the window is seen or music plays, and when the window comes back in front.
const LOOK: Duration = Duration::from_secs(300);
/// An exchange that takes this many songs or playlists away keeps a copy of the library first.
const MANY: usize = 25;
/// What the server offers is asked again after this long, when the page is open.
const OFFERS: u64 = 86_400;

fn look_every() -> Duration {
    let test = std::env::var("PLUME_ACCOUNT_TEST_EVERY").ok().filter(|_| cfg!(feature = "test-hook")).and_then(|v| v.parse().ok());
    test.map_or(LOOK, Duration::from_secs)
}

/// What can be pressed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum On {
    Page,
    Google,
    Without,
    Cancel,
    Sync,
    History,
    /// Sign this device out (its id).
    Device(String),
    Others,
    Out,
    OutKeep,
    OutRemove,
    Delete,
    DeleteYes,
    Never,
    /// The music here was with another account: it joins this one, or leaves.
    Join,
    Replace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Doing {
    /// The browser is asked.
    Sign,
    Wait,
}

/// A question asked in the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ask {
    Out,
    Delete,
    Other,
}

/// How the last exchange went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum How {
    #[default]
    Fine,
    Offline,
    /// The server answers, and says "later".
    Down,
    Full,
    /// Something of a later version of Plume is in the account.
    Later,
}

#[derive(Default)]
pub struct Me {
    tried: bool,
    pub door: Option<Door>,
    /// The page of the first start is on screen.
    pub first: bool,
    /// The person did something already: no page comes over it.
    touched: bool,
    begun: Option<Instant>,
    busy: Option<(Doing, Arc<AtomicBool>)>,
    turn: u64,
    ask: Option<Ask>,
    trouble: String,
    asked_offers: bool,
    devices: Option<Vec<Device>>,
    // the exchange
    running: bool,
    changed: Option<(Instant, Instant)>,
    looked: Option<Instant>,
    /// What the account and the library agreed on (`tie::stamp`), and up to where the account was read.
    same: u64,
    since: u64,
    how: How,
    vain: u32,
    not_before: Option<Instant>,
    /// What a test would have opened in the browser.
    #[cfg(feature = "test-hook")]
    pub opened: Vec<String>,
}

const G_RED: Icon = Icon {
    name: "G_RED",
    vb: 48.0,
    parts: &[P("M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z")],
};
const G_BLUE: Icon = Icon {
    name: "G_BLUE",
    vb: 48.0,
    parts: &[P("M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z")],
};
const G_YELLOW: Icon = Icon {
    name: "G_YELLOW",
    vb: 48.0,
    parts: &[P("M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z")],
};
const G_GREEN: Icon = Icon {
    name: "G_GREEN",
    vb: 48.0,
    parts: &[P("M24 48c6.48 0 11.93-2.13 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.16 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z")],
};
const PHONE: Icon = Icon { name: "ACCOUNT_PHONE", vb: 16.0, parts: &[icons::Part::R(4.5, 1.8, 7.0, 12.4, 1.8), P("M7.2 11.8h1.6")] };

fn btn(label: &'static str, on: On) -> SetBtn {
    SetBtn::new(tr(label), Hit::Me(on))
}

fn danger(label: &'static str, on: On) -> SetBtn {
    SetBtn { danger: true, ..btn(label, on) }
}

fn main_btn(label: &'static str, on: On) -> SetBtn {
    SetBtn { primary: true, ..btn(label, on) }
}

/// "2026-12-29" as it is written in this language.
fn day(s: &str) -> String {
    let n: Vec<i64> = s.split('-').filter_map(|x| x.parse().ok()).collect();
    match n[..] {
        [y, m @ 1..=12, d @ 1..=31] => plume_ui::dates::date(plume_ui::lang::current(), d as u32, m as u32, y),
        _ => String::new(),
    }
}

/// Why a sign-in did not work, for the person.
fn sign_text(e: &web::Fail) -> String {
    match e {
        web::Fail::Stopped => "",
        web::Fail::Late => tr("Nothing came back from the browser. Try again."),
        web::Fail::Refused => tr("The sign-in was cancelled in the browser."),
        _ => tr("The sign-in did not work. Try again in a moment."),
    }
    .into()
}

fn said(e: Fail) -> web::Fail {
    web::Fail::Net(match e {
        Fail::No(c) | Fail::Later(c) => c,
        other => format!("{other:?}"),
    })
}

impl App {
    /// What is kept of the account is read; the page of the first start shows if it is its time.
    pub(super) fn me_open(&mut self) {
        if std::mem::replace(&mut self.me.tried, true) {
            return;
        }
        self.me.begun = Some(Instant::now());
        self.me.door = Door::open();
        let Some(door) = self.me.door.clone() else { return };
        let k = door.kept().clone();
        if k.asked || k.signed() {
            return;
        }
        self.me.first = self.me_free() && k.offers.google;
        if k.offers_at == 0 || now().saturating_sub(k.offers_at) > 7 * OFFERS {
            self.me_offers();
        }
    }

    /// Nothing is being done: a page may come.
    fn me_free(&self) -> bool {
        !self.me.touched
            && !self.st.playing
            && self.loading.is_none()
            && self.modal.is_none()
            && !self.now_open
            && self.view == View::Home
            && self.jam.is_none()
    }

    /// A press, a key, a file opened: from now on the page of the first start waits for the next start.
    pub(super) fn me_event(&mut self, ev: &Event) {
        match ev {
            Event::MouseDown { .. } | Event::Key { .. } | Event::Wheel { .. } => self.me.touched = true,
            // back in front: is there something new?
            Event::Active(true) if self.me.looked.is_some_and(|t| t.elapsed() > Duration::from_secs(20)) => self.me.looked = None,
            _ => {}
        }
    }

    /// A song or a Jam was asked when the app was started.
    pub(super) fn me_skip(&mut self) {
        (self.me.touched, self.me.first) = (true, false);
    }

    fn me_kept<T>(&self, f: impl FnOnce(&account::Kept) -> T) -> Option<T> {
        self.me.door.as_ref().map(|d| f(&d.kept()))
    }

    /// The listening history goes in the account too.
    pub(super) fn me_shares(&self) -> bool {
        self.me_kept(|k| k.signed() && k.history) == Some(true)
    }

    /// The history of this PC was erased: it is not shared any more, and what this PC had sent goes.
    pub(super) fn me_erased(&mut self) {
        if self.me_shares() {
            if let Some(d) = &self.me.door {
                d.keep(|k| k.history = false);
            }
            self.me_changed();
        }
    }

    fn me_signed(&self) -> bool {
        self.me_kept(|k| k.signed()).unwrap_or(false)
    }

    /// Which sign-ins the project offers.
    fn me_offers(&mut self) {
        let Some(door) = self.me.door.clone().filter(|_| !self.me.asked_offers) else { return };
        self.me.asked_offers = true;
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let Ok(o) = door.client().offers() else { return };
            door.keep(|k| (k.offers, k.offers_at) = (o, now()));
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                let soon = app.me.begun.is_some_and(|t| t.elapsed() < Duration::from_secs(4));
                if soon && !app.me.first && o.google && app.me_free() && app.me_kept(|k| !k.asked && !k.signed()) == Some(true) {
                    app.me.first = true;
                }
                cx.repaint();
            });
        });
    }

    // ───────────────────────── the exchange ─────────────────────────

    /// The library was written: the account hears of it a little later.
    pub(super) fn me_changed(&mut self) {
        if self.me_signed() {
            let t = Instant::now();
            self.me.changed = Some((self.me.changed.map_or(t, |c| c.0), t));
        }
    }

    pub(super) fn me_tick(&mut self, cx: &mut Cx) {
        self.me_open();
        if self.me.door.is_none() || self.me.running || self.me.busy.is_some() || self.me.ask == Some(Ask::Other) || !self.me_signed() {
            return;
        }
        if self.me.begun.is_some_and(|t| t.elapsed() < REST) || self.me.not_before.is_some_and(|t| Instant::now() < t) || self.now_moving() {
            return;
        }
        let ripe = self.me.changed.is_some_and(|(a, b)| b.elapsed() >= QUIET || a.elapsed() >= LATEST);
        // (nobody looks and nothing plays: nothing is asked)
        let used = !self.hidden || self.st.playing;
        let due = self.me.looked.is_none_or(|t| used && t.elapsed() >= look_every());
        if ripe || due && self.me.since == 0 {
            self.me_sync(cx);
        } else if due {
            self.me_look();
        }
    }

    /// Asks whether another device wrote something.
    fn me_look(&mut self) {
        use plume_account::client::Remote;
        let Some(door) = self.me.door.clone() else { return };
        (self.me.running, self.me.looked) = (true, Some(Instant::now()));
        let (since, sender) = (self.me.since, self.win.sender());
        std::thread::spawn(move || {
            let r = door.client().read(since).map(|r| r.seq != since);
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                app.me.running = false;
                match r {
                    Ok(true) => app.me_sync(cx),
                    Ok(false) => app.me_fine(cx),
                    Err(e) => app.me_failed(e, cx),
                }
            });
        });
    }

    fn me_fine(&mut self, cx: &mut Cx) {
        (self.me.vain, self.me.not_before) = (0, None);
        if self.me.how != How::Fine && self.me.how != How::Later {
            self.me.how = How::Fine;
            cx.repaint();
        }
    }

    /// What was listened to here for a year, as the account names it.
    fn me_heard(&self) -> Vec<plume_account::music::Heard> {
        self.recap.history.as_ref().map(|h| tie::heard(&self.lib, h, now().saturating_sub(366 * 86_400))).unwrap_or_default()
    }

    fn me_sync(&mut self, cx: &mut Cx) {
        let Some(door) = self.me.door.clone().filter(|_| !self.me.running) else { return };
        (self.me.running, self.me.looked, self.me.changed) = (true, Some(Instant::now()), None);
        let view = tie::view(&mut self.lib);
        let shared = self.set.history && self.me_kept(|k| k.history) == Some(true);
        let heard = shared.then(|| {
            self.history();
            self.me_heard()
        });
        let (mark, same, since) = (self.lib.synced, self.me.same, self.me.since);
        let sender = self.win.sender();
        std::thread::spawn(move || {
            use plume_account::client::Remote;
            // (written again for something that is not in the account: a song played, a loudness found)
            let stamp = tie::stamp(&view, heard.as_deref());
            if stamp == same && since > 0 && door.client().read(since).is_ok_and(|r| r.seq == since) {
                sender.send(|h, cx| {
                    if let Some(app) = with_app(h) {
                        app.me.running = false;
                        app.me_fine(cx);
                    }
                });
                return;
            }
            let r = account::exchange(&door, view, mark, heard);
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                app.me.running = false;
                match r {
                    Ok(d) => app.me_done(d, cx),
                    Err(e) => app.me_failed(e, cx),
                }
            });
        });
        cx.repaint();
    }

    /// The library takes what the exchange brought.
    fn me_done(&mut self, d: Done, cx: &mut Cx) {
        let Some(door) = self.me.door.clone().filter(|_| self.me_signed()) else { return };
        if tie::view(&mut self.lib) != d.from {
            // (changed while the server was asked: compared again)
            let t = Instant::now();
            self.me.changed = Some((t, t));
            return;
        }
        if d.removes() >= MANY {
            account::set_aside();
        }
        let left = tie::apply(&mut self.lib, &d.changes);
        if left.look {
            self.accounts.look = true;
        }
        if !left.moved.is_empty() {
            self.acc().moved(&left.moved);
            self.keys_moved(&left.moved);
        }
        if matches!(&self.view, View::Playlist(id) if left.gone.contains(id)) {
            self.go(View::Home, cx);
        }
        if !d.heard.is_empty() {
            let lines = tie::lines(&self.lib, &d.heard);
            if self.history().bring(lines) > 0 {
                self.recap.made = None;
            }
        }
        if !d.changes.is_empty() {
            self.rows_for = None;
            self.smart_fill();
        }
        self.lib.synced = d.mark();
        self.lib.save();
        self.me_fine(cx);
        self.me.how = if d.later { How::Later } else { How::Fine };
        door.keep(|k| k.last = now());
        cx.repaint();
        if self.lib.dirty {
            // (library.json could not be written: the next exchange joins both again)
            return;
        }
        // the state after the library, never before; its file is packed on a thread
        self.me.running = true;
        self.me.since = d.since();
        let now_is = tie::view(&mut self.lib);
        let shared = d.shared;
        let heard = shared.then(|| self.me_heard());
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let stamp = tie::stamp(&now_is, heard.as_deref());
            d.keep(&now_is);
            sender.send(move |h, _| {
                if let Some(app) = with_app(h) {
                    (app.me.running, app.me.same) = (false, stamp);
                }
            });
        });
    }

    fn me_failed(&mut self, e: Fail, cx: &mut Cx) {
        if e == Fail::SignedOut {
            if let Some(d) = &self.me.door {
                d.forget(true);
            }
            self.me_forget();
            self.say(tr("This PC was signed out of your Plume account. Your music is still here."), cx);
            return;
        }
        if e == Fail::No(account::OTHER.into()) {
            self.me.ask = Some(Ask::Other);
            cx.repaint();
            return;
        }
        self.me.how = match e {
            Fail::Full => How::Full,
            Fail::Later(c) if !c.starts_with("HTTP") => How::Offline,
            _ => How::Down,
        };
        // half a minute, then less and less often: an hour at the most (what changed is still to be sent)
        let wait = if self.me.how == How::Full { 3600 } else { (30u64 << self.me.vain.min(7)).min(3600) };
        self.me.vain += 1;
        self.me.not_before = Some(Instant::now() + Duration::from_secs(wait));
        let t = Instant::now();
        self.me.changed.get_or_insert((t, t));
        cx.repaint();
    }

    /// Nothing of the person who was signed in stays in memory.
    fn me_forget(&mut self) {
        let m = &mut self.me;
        (m.devices, m.ask, m.changed, m.looked) = (None, None, None, None);
        (m.same, m.since, m.vain, m.not_before, m.how) = (0, 0, 0, None, How::Fine);
        m.trouble.clear();
    }

    // ───────────────────────── signing in ─────────────────────────

    fn me_begin(&mut self, what: Doing) -> (Arc<AtomicBool>, u64) {
        if let Some((_, stop)) = &self.me.busy {
            stop.store(true, Ordering::Release);
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.me.turn += 1;
        self.me.trouble.clear();
        self.me.busy = Some((what, stop.clone()));
        (stop, self.me.turn)
    }

    fn me_url(&mut self, url: &str) {
        // (a test never opens the browser of this PC)
        #[cfg(feature = "test-hook")]
        if std::env::var_os("PLUME_MUSIC_TEST_PORT").is_some() {
            self.me.opened.push(url.into());
            return;
        }
        self.win.open(url);
    }

    /// The person's own browser is opened on the page of Google; its answer comes back to this PC alone.
    fn me_sign(&mut self, cx: &mut Cx) {
        let Some(door) = self.me.door.clone() else { return };
        let (stop, turn) = self.me_begin(Doing::Sign);
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let r = (|| {
                let ear = oauth::Door::open_any()?;
                let (back, ch) = (ear.redirect_kept(), challenge(&ear.verifier));
                let url = door.client().sign_in_page(&back, &ch);
                sender.send(move |h, _| {
                    if let Some(app) = with_app(h).filter(|a| a.me.turn == turn) {
                        app.me_url(&url);
                    }
                });
                let limit = std::env::var("PLUME_MUSIC_SIGN_LIMIT").ok().filter(|_| cfg!(feature = "test-hook")).and_then(|v| v.parse().ok());
                let (code, _, verifier) = ear.wait(&stop, limit.map_or(oauth::LIMIT, Duration::from_secs))?;
                let mut c = door.client();
                c.exchange(&code, &verifier).map_err(said)?;
                let user = c.session.as_ref().map(|s| s.user.clone()).unwrap_or_default();
                Ok(account::another(&user))
            })();
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.me_in(turn, r, cx);
                }
            });
        });
        cx.repaint();
    }

    fn me_in(&mut self, turn: u64, r: Result<bool, web::Fail>, cx: &mut Cx) {
        if self.me.turn == turn {
            self.me.busy = None;
        } else if r.is_err() {
            return;
        }
        match r {
            Err(e) => self.me.trouble = sign_text(&e),
            Ok(other) => {
                if let Some(d) = &self.me.door {
                    d.keep(|k| {
                        (k.asked, k.ended) = (true, false);
                        // (what the person before had chosen is not this one's choice)
                        k.history &= !other;
                        k.last = 0;
                    });
                }
                self.me.first = false;
                self.me_forget();
                self.win.bring_to_front();
                if other {
                    self.me.ask = Some(Ask::Other);
                    self.go(View::Account, cx);
                } else {
                    let who = self.me_kept(|k| k.email.clone()).unwrap_or_default();
                    if who.is_empty() {
                        self.say(tr("You are signed in"), cx);
                    } else {
                        self.say(fill(tr("Signed in as {who}"), &[&who]), cx);
                    }
                }
                if self.view == View::Account {
                    self.me_page();
                }
            }
        }
        cx.repaint();
    }

    /// The page opens: the devices, or what the server offers.
    pub(super) fn me_page(&mut self) {
        let Some(door) = self.me.door.clone() else { return };
        if !self.me_signed() {
            if self.me_kept(|k| now().saturating_sub(k.offers_at) > OFFERS) == Some(true) {
                self.me_offers();
            }
            return;
        }
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let devices = door.client().devices();
            sender.send(move |h, cx| {
                let Some(app) = with_app(h).filter(|a| a.me_signed()) else { return };
                if devices == Err(Fail::SignedOut) {
                    app.me_failed(Fail::SignedOut, cx);
                    return;
                }
                if let Ok(d) = devices {
                    app.me.devices = Some(d);
                }
                cx.repaint();
            });
        });
        self.me_offers();
    }

    /// Something asked of the server while the page waits, then what follows it.
    fn me_do<T: Send + 'static>(
        &mut self,
        ask: impl FnOnce(&Door) -> Result<T, Fail> + Send + 'static,
        then: impl FnOnce(&mut App, T, &mut Cx) + Send + 'static,
        cx: &mut Cx,
    ) {
        let Some(door) = self.me.door.clone() else { return };
        let (_, turn) = self.me_begin(Doing::Wait);
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let r = ask(&door);
            sender.send(move |h, cx| {
                let Some(app) = with_app(h).filter(|a| a.me.turn == turn) else { return };
                app.me.busy = None;
                match r {
                    Ok(v) => then(app, v, cx),
                    Err(Fail::SignedOut) => app.me_failed(Fail::SignedOut, cx),
                    Err(_) => app.me.trouble = tr("The server did not answer. Nothing was changed. Try again in a moment.").into(),
                }
                cx.repaint();
            });
        });
        cx.repaint();
    }

    pub(super) fn me_act(&mut self, on: On, cx: &mut Cx) {
        match on {
            On::Page => self.go(View::Account, cx),
            On::Google => self.me_sign(cx),
            On::Without => {
                self.me.first = false;
                if let Some(d) = &self.me.door {
                    d.keep(|k| k.asked = true);
                }
            }
            On::Cancel => {
                if let Some((_, stop)) = self.me.busy.take() {
                    stop.store(true, Ordering::Release);
                }
                self.me.turn += 1;
            }
            On::Sync => {
                (self.me.not_before, self.me.vain) = (None, 0);
                // (whatever was agreed on: compared again)
                self.me.same = 0;
                self.me_sync(cx);
            }
            On::History => {
                if let Some(d) = &self.me.door {
                    d.keep(|k| k.history = !k.history);
                }
                self.me_changed();
            }
            On::Device(id) => self.me_do(
                move |d| {
                    let mut c = d.client();
                    c.sign_out_device(&id)?;
                    c.devices()
                },
                |app, v, _| app.me.devices = Some(v),
                cx,
            ),
            On::Others => self.me_do(
                |d| {
                    let mut c = d.client();
                    c.sign_out_others()?;
                    c.devices()
                },
                |app, v, cx| {
                    app.me.devices = Some(v);
                    app.say(tr("Every other device is signed out"), cx);
                },
                cx,
            ),
            On::Out => self.me.ask = Some(Ask::Out),
            On::Delete => self.me.ask = Some(Ask::Delete),
            On::Never => (self.me.ask, self.me.trouble) = (None, String::new()),
            On::OutKeep => self.me_out(false, cx),
            On::OutRemove => self.me_out(true, cx),
            On::DeleteYes => self.me_do(
                |d| d.client().delete(),
                |app, (), cx| {
                    account::drop_state();
                    app.me_left(cx);
                    app.say(tr("Your Plume account is deleted. Your music is still on this PC."), cx);
                },
                cx,
            ),
            On::Join => {
                account::adopt();
                self.me.ask = None;
            }
            On::Replace => {
                account::set_aside();
                account::drop_state();
                self.me_empty();
                self.me.ask = None;
            }
        }
        cx.repaint();
    }

    /// The sign-in is forgotten here.
    fn me_left(&mut self, cx: &mut Cx) {
        if let Some(d) = &self.me.door {
            d.keep(|k| (k.last, k.history) = (0, false));
            d.forget(false);
        }
        self.me_forget();
        cx.repaint();
    }

    fn me_empty(&mut self) {
        tie::empty(&mut self.lib);
        self.lib.save();
        self.rows_for = None;
    }

    /// Signing out: the music stays here, or leaves once its last changes are in the account.
    fn me_out(&mut self, remove: bool, cx: &mut Cx) {
        self.me.ask = None;
        if !remove {
            let door = self.me.door.clone();
            // (the server is told; without network the sign-in is only forgotten here)
            std::thread::spawn(move || {
                if let Some(d) = door {
                    d.leave();
                }
            });
            if let Some(d) = &self.me.door {
                let mut k = d.kept();
                k.last = 0;
                k.set_session(None);
            }
            self.me_forget();
            self.say(tr("You are signed out. Your music is still on this PC."), cx);
            return;
        }
        let (view, mark) = (tie::view(&mut self.lib), self.lib.synced);
        self.me_do(
            move |d| {
                // (nothing leaves this PC that the account does not have)
                account::exchange_keep_plays(d, view, mark)?;
                d.client().sign_out();
                Ok(())
            },
            |app, (), cx| {
                account::set_aside();
                account::drop_state();
                app.me_empty();
                app.me_left(cx);
                app.say(tr("You are signed out. Only your files are left on this PC."), cx);
            },
            cx,
        );
    }

    // ───────────────────────── what is drawn ─────────────────────────

    /// How it goes, in a few words.
    fn me_state(&self) -> String {
        let last = self.me_kept(|k| k.last).unwrap_or(0);
        let ago = if last == 0 { tr("Not synced yet").to_string() } else { fill(tr("Synced {when}"), &[&when(last)]) };
        match self.me.how {
            _ if self.me.running && last == 0 => tr("Syncing…").into(),
            How::Fine => ago,
            How::Offline => fill(tr("Offline. Your changes wait here. {last}"), &[&ago]),
            How::Down => fill(tr("The server does not answer for now. Your changes wait here. {last}"), &[&ago]),
            How::Full => tr("The account is full: new changes stay on this PC.").into(),
            How::Later => tr("The account was changed by a later version of Plume. Update Plume Music to have everything.").into(),
        }
    }

    /// The sign beside "Settings" in the sidebar, when somebody is signed in. Returns the room it takes.
    pub(super) fn me_sign_of(&mut self, c: &mut Canvas, row: Rect) {
        if !self.me_signed() {
            return;
        }
        let p = self.pal.clone();
        let wrong = self.me.how != How::Fine || self.me.ask == Some(Ask::Other);
        let ink = if wrong { p.t3 } else { p.accent };
        if self.set.sidebar_small {
            let d = rect(row.x + row.w / 2.0 + 9.0, row.y + 7.0, 7.0, 7.0);
            c.fill_round(d.inset(-1.5), 5.0, p.side);
            c.fill_round(d, 3.5, ink);
            return;
        }
        let r = rect(row.right() - 38.0, row.y + (row.h - 30.0) / 2.0, 30.0, 30.0);
        let hit = Hit::Me(On::Page);
        let words = format!("{} · {}", tr("Plume account"), self.me_state());
        c.btn(r, &Btn::round(&icons::USER, &words), self.st(&hit).on(self.view == View::Account), &hit);
        let d = rect(r.right() - 10.0, r.bottom() - 11.0, 7.0, 7.0);
        c.fill_round(d.inset(-1.5), 5.0, p.side);
        c.fill_round(d, 3.5, ink);
        self.hits.add(r, hit);
    }

    /// The row of Settings > Accounts (None: no account in this copy).
    pub(super) fn me_row(&self) -> Option<SetRow> {
        let k = self.me.door.as_ref()?.kept();
        let sub = if k.signed() {
            let who = if k.email.is_empty() { k.name.clone() } else { k.email.clone() };
            drop(k);
            format!("{who}  ·  {}", self.me_state())
        } else {
            tr("The same library on your PCs and your phone. Plume Music works just as well without one.").into()
        };
        Some(SetRow::new(tr("Plume account"), sub, Ctl::Buttons(vec![btn("Open", On::Page)])))
    }

    /// A button of a sign-in, as its brand asks for it, or "Go on without an account": all the same size.
    fn sign_btn(&mut self, c: &mut Canvas, r: Rect, on: On) {
        let dark = self.pal.dark;
        let hex = Color::hex;
        let (words, fill, edge, ink) = match on {
            On::Google if dark => (tr("Continue with Google"), hex(0x131314), hex(0x8E918F), hex(0xE3E3E3)),
            On::Google => (tr("Continue with Google"), hex(0xFFFFFF), hex(0x747775), hex(0x1F1F1F)),
            _ => (tr("Go on without an account"), self.pal.fill2.over(self.pal.solid), self.pal.t2.over(self.pal.solid), self.pal.t1),
        };
        let hit = Hit::Me(on.clone());
        let st = self.st(&hit);
        let k = c.ease_from(&hit, 0, 0.0, st.hot as u8 as f32, 0.13);
        c.fill_round(r, r.h / 2.0, fill.mix(ink, 0.07 * k));
        c.stroke_round(r.inset(0.5), r.h / 2.0, edge, 1.0);
        let sign = !matches!(on, On::Without);
        let tw = draw::text_width(c, words, 15.0, 600).ceil() + 2.0;
        let all = tw + if sign { 30.0 } else { 0.0 };
        let x = r.x + (r.w - all) / 2.0;
        let g = rect(x, r.y + (r.h - 20.0) / 2.0, 20.0, 20.0);
        if on == On::Google {
            for (i, col) in [(&G_RED, 0xEA4335), (&G_BLUE, 0x4285F4), (&G_YELLOW, 0xFBBC05), (&G_GREEN, 0x34A853)] {
                c.icon_fill(i, g, hex(col));
            }
        }
        c.secret(|c| draw::text(c, words, rect(x + all - tw, r.y, tw, r.h), 15.0, 600, ink, Align::Left));
        c.note(r, Role::Button, words, st, &hit);
        self.hits.add(r, hit);
    }

    /// The buttons of a sign-in one under the other, or what is waited for. Returns the y under them.
    fn sign_btns(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, without: bool) -> f32 {
        const H: f32 = 46.0;
        let p = self.pal.clone();
        let mut y = y;
        if let Some((what, _)) = &self.me.busy {
            let words = if *what == Doing::Sign { tr("Waiting for your answer in the browser…") } else { tr("One moment…") };
            let h = draw::text_wrap(c, words, rect(x, y, w, 60.0), 15.0, 600, p.t1, Align::Left, true);
            c.note(rect(x, y, w, h), Role::Text, words, St::default(), &"account waits");
            y += h + 14.0;
            if *what == Doing::Sign {
                self.button(c, rect(x, y, w, H), &Btn::new(tr("Cancel")), Hit::Me(On::Cancel));
                y += H + 10.0;
            }
            return y;
        }
        let o = self.me_kept(|k| k.offers).unwrap_or_default();
        for (is, on) in [(o.google, On::Google), (without, On::Without)] {
            if is {
                self.sign_btn(c, rect(x, y, w, H), on);
                y += H + 10.0;
            }
        }
        if !self.me.trouble.is_empty() {
            let words = self.me.trouble.clone();
            let h = c.text_height(&words, w - 28.0, Font::Body).ceil();
            c.icon(&ic::INFO, rect(x, y + 4.0, 17.0, 17.0), p.accent);
            c.text_block(&words, rect(x + 28.0, y + 3.0, w - 28.0, h), Font::Body, p.t1);
            c.note(rect(x, y, w, h + 6.0), Role::Text, &words, St::default(), &("account trouble", &words));
            y += h + 14.0;
        }
        y
    }

    /// The covers of the library shown on the devices of the picture, the latest first.
    fn me_covers(&self) -> Vec<Option<String>> {
        let mut v: Vec<(u64, String)> = Vec::new();
        for t in self.lib.tracks.values().filter(|t| t.added > 0) {
            if let Some(s) = art::source(t).filter(|s| art::cached(s).is_some() && !v.iter().any(|x| x.1 == *s)) {
                v.push((t.added, s));
            }
            if v.len() >= 24 {
                break;
            }
        }
        v.sort_by(|a, b| b.cmp(a));
        (0..6).map(|i| v.get(i).map(|x| x.1.clone())).collect()
    }

    /// The same six covers on a PC and on a phone.
    fn me_picture(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        let covers = self.me_covers.take().unwrap_or_else(|| self.me_covers());
        // (without a cover: a colour of its own, the same on both)
        let tints = [0xE8486B, 0x5B7CFA, 0x2BB8A3, 0xF29F3D, 0x9A6BF0, 0x3FA9F5].map(Color::hex);
        let one = |app: &mut App, c: &mut Canvas, i: usize, q: Rect, radius: f32| match &covers[i] {
            Some(s) => app.cover(c, Some(s), q, radius, 96),
            None => {
                c.fill_round(q, radius, tints[i].fade(if app.pal.dark { 0.75 } else { 0.85 }));
                c.icon(&ic::NOTE, q.centered(q.w * 0.4, q.w * 0.4), Color::hex(0xffffff).fade(0.9));
            }
        };
        let screen = if p.dark { Color::hex(0x1b1b20) } else { Color::hex(0xffffff) };
        // the PC
        let ph = r.h - 16.0;
        let pw = (ph * 1.62).min(r.w * 0.78);
        let pc = rect(r.x + (r.w - pw - ph * 0.26) / 2.0, r.y, pw, ph);
        c.soft_shadow(pc, 12.0, 18.0, 0.22);
        c.fill_round(pc, 12.0, screen);
        c.stroke_round(pc.inset(0.5), 12.0, p.line, 1.0);
        let side = pc.w * 0.2;
        c.fill_round(rect(pc.x + 9.0, pc.y + 10.0, side - 6.0, pc.h - 20.0), 7.0, p.fill);
        for i in 0..5 {
            let on = i == 0;
            c.fill_round(
                rect(pc.x + 16.0, pc.y + 20.0 + i as f32 * 14.0, (side - 20.0) * if i % 2 == 0 { 1.0 } else { 0.75 }, 5.0),
                2.5,
                if on { p.accent } else { p.fill2 },
            );
        }
        let (gx, gw) = (pc.x + side + 12.0, pc.w - side - 24.0);
        let s = ((gw - 16.0) / 3.0).min((pc.h - 48.0) / 2.0);
        let x0 = gx + (gw - 3.0 * s - 16.0) / 2.0;
        for i in 0..6 {
            one(self, c, i, rect(x0 + (i % 3) as f32 * (s + 8.0), pc.y + 14.0 + (i / 3) as f32 * (s + 8.0), s, s), 6.0);
        }
        c.fill_round(rect(gx, pc.bottom() - 16.0, gw, 4.0), 2.0, p.fill2);
        c.fill_round(rect(gx, pc.bottom() - 16.0, gw * 0.4, 4.0), 2.0, p.accent);
        // the phone, over its corner
        let (fh, fw) = (r.h * 0.86, r.h * 0.43);
        let ph = rect(pc.right() - fw * 0.42, r.bottom() - fh, fw, fh);
        c.soft_shadow(ph, 14.0, 18.0, 0.3);
        c.fill_round(ph, 14.0, screen);
        c.stroke_round(ph.inset(0.5), 14.0, p.line, 1.0);
        let s = (fw - 24.0 - 6.0) / 2.0;
        for i in 0..4 {
            one(self, c, i, rect(ph.x + 12.0 + (i % 2) as f32 * (s + 6.0), ph.y + 16.0 + (i / 2) as f32 * (s + 6.0), s, s), 5.0);
        }
        c.fill_round(rect(ph.x + 12.0, ph.bottom() - 18.0, fw - 24.0, 4.0), 2.0, p.fill2);
        c.fill_round(rect(ph.x + 12.0, ph.bottom() - 18.0, (fw - 24.0) * 0.4, 4.0), 2.0, p.accent);
        self.me_covers = Some(covers);
    }

    /// What an account gives, in three points. `draw`: else only its height.
    fn me_points(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, draw: bool) -> f32 {
        let p = self.pal.clone();
        let points: [(&Icon, &str, &str); 3] = [
            (&PHONE, tr("Your library follows you"), tr("Liked songs, playlists and their order: the same on every device where you sign in.")),
            (&icons::PC, tr("Your files stay on this PC"), tr("Of a file, only its title, artist and album are sent. Never its sound, never where it is.")),
            (
                &icons::SERVER,
                tr("What is kept, plainly"),
                tr(
                    "Your library, the names of your devices and what Google sends (e-mail address, name, link to your picture), on a server run for Plume by Supabase. It is not end-to-end encrypted: whoever runs the server could read it. You can delete everything at any time, and an account unused for 24 months is deleted.",
                ),
            ),
        ];
        let mut at = y;
        for (icon, title, words) in points {
            let tw = w - 52.0;
            let h = c.text_height(words, tw, Font::Body).ceil();
            if draw {
                let r = rect(x, at + 2.0, 36.0, 36.0);
                c.fill_round(r, 18.0, p.accent.fade(if p.dark { 0.2 } else { 0.14 }));
                c.icon(icon, r.centered(18.0, 18.0), plume_ui::parts::readable(p.accent, p.bg));
                c.text(title, rect(x + 52.0, at, tw, 21.0), Font::Title, p.t1, Align::Left);
                c.text_block(words, rect(x + 52.0, at + 23.0, tw, h), Font::Body, p.t2);
            }
            at += (h + 23.0).max(40.0) + 16.0;
        }
        at - y - 16.0
    }

    /// The page of the first start, alone in the window.
    pub(super) fn paint_first(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let p = self.pal.clone();
        let k = if self.reduced() { 1.0 } else { c.ease_from(&"account first", 0, 0.0, 1.0, 0.45) };
        draw::fade_v(c, rect(0.0, 0.0, w, h * 0.75), p.accent.fade(if p.dark { 0.34 } else { 0.2 }), p.accent.fade(0.0));
        draw::glow(c, w * 0.78, h * 0.3, h * 0.6, p.accent.fade(if p.dark { 0.22 } else { 0.14 }));
        let all = (w - 80.0).min(1080.0);
        let gap = (w * 0.05).clamp(32.0, 72.0);
        let right = ((all - gap) * 0.46).clamp(330.0, 430.0);
        let left = all - gap - right;
        let x = (w - all) / 2.0;
        let words = tr(
            "A Plume account keeps the same library on this PC, on your other PCs and on the Plume Music page of your phone. It is free, and Plume Music works just as well without one.",
        );
        let big = if left > 440.0 { 40.0 } else { 32.0 };
        let title = tr("Your music, on all your devices");
        let zero = rect(x, 0.0, left, 400.0);
        let th = draw::text_wrap(c, title, zero, big, 800, p.t1, Align::Left, false).ceil();
        let wh = draw::text_wrap(c, words, zero, 15.0, 400, p.t2, Align::Left, false).ceil();
        let points = self.me_points(c, x, 0.0, left, false);
        let lh = th + 14.0 + wh + 28.0 + points;
        // (it rises a little as it comes)
        let rise = (1.0 - k) * 18.0;
        let y0 = ((h - lh) / 2.0).max(48.0) + rise;
        let mut y = y0;
        draw::text_wrap(c, title, rect(x, y, left, th + 4.0), big, 800, p.t1, Align::Left, true);
        c.note(rect(x, y, left, th), Role::Heading, title, St::default(), &"account title");
        y += th + 14.0;
        draw::text_wrap(c, words, rect(x, y, left, wh + 4.0), 15.0, 400, p.t2, Align::Left, true);
        c.note(rect(x, y, left, wh), Role::Text, words, St::default(), &"account words");
        y += wh + 28.0;
        self.me_points(c, x, y, left, true);
        // the other side: the picture, then the two choices, equal
        let rx = x + left + gap;
        let (inner, pad) = (right - 48.0, 24.0);
        let small = tr("Google gives your e-mail address and your name. Plume never sees your password. You can change your mind at any time in Settings.");
        let sh = c.text_height(small, inner, Font::Small).ceil();
        let o = self.me_kept(|k| k.offers).unwrap_or_default();
        let n = if self.me.busy.is_some() { 2.0 } else { 1.0 + o.google as u8 as f32 };
        let trouble =
            if self.me.trouble.is_empty() || self.me.busy.is_some() { 0.0 } else { c.text_height(&self.me.trouble, inner - 28.0, Font::Body).ceil() + 14.0 };
        let under = 22.0 + n * 56.0 + trouble + 4.0 + sh + pad;
        let ph = (h - 96.0 - pad - under).clamp(96.0, 190.0);
        let ch = pad + ph + under;
        let card = rect(rx, ((h - ch) / 2.0).max(48.0) + rise, right, ch);
        c.soft_shadow(card, 22.0, 30.0, 0.16);
        c.fill_round(card, 22.0, p.solid.fade(if p.dark { 0.72 } else { 0.8 }));
        c.stroke_round(card.inset(0.5), 22.0, p.line, 1.0);
        self.me_picture(c, rect(card.x + pad, card.y + pad, inner, ph));
        let y = self.sign_btns(c, card.x + pad, card.y + pad + ph + 22.0, inner, true);
        c.text_block(small, rect(card.x + pad, y + 4.0, inner, sh), Font::Small, p.t2);
        if k < 1.0 {
            self.win.repaint();
        }
    }

    /// Settings > Plume account.
    pub(super) fn paint_account(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        const GAP: f32 = 22.0;
        let p = self.pal.clone();
        let mut y = y;
        self.big_title(c, rect(x, y, w, 44.0), tr("Plume account"));
        y += 54.0;
        let w = w.min(820.0);
        let block = |c: &mut Canvas, y: f32, words: &str, font: Font, ink: Color| {
            let h = c.text_height(words, w, font).ceil();
            c.text_block(words, rect(x, y, w, h), font, ink);
            y + h
        };
        if self.me.door.is_none() {
            return block(c, y, tr("There is no Plume account in this version."), Font::Body, p.t2) + self.scroll;
        }
        if !self.me_signed() {
            if self.me_kept(|k| k.ended) == Some(true) {
                y = block(c, y, tr("This PC was signed out of your Plume account. Your music is still here."), Font::BodyBold, p.t1) + 12.0;
            }
            y = block(
                c,
                y,
                tr(
                    "A Plume account keeps the same library on this PC, on your other PCs and on the Plume Music page of your phone. It is free, and Plume Music works just as well without one.",
                ),
                Font::Body,
                p.t2,
            ) + 20.0;
            let o = self.me_kept(|k| k.offers).unwrap_or_default();
            if o.google {
                y = self.sign_btns(c, x, y, w.min(380.0), false) + 4.0;
                y = block(c, y, tr("Google gives your e-mail address and your name. Plume never sees your password."), Font::Small, p.t2) + GAP + 6.0;
            } else {
                y = block(c, y, tr("The Plume server does not answer for now. Come back in a moment."), Font::BodyBold, p.t1) + GAP;
            }
            y += self.me_points(c, x, y, w, true);
            return y + 30.0 + self.scroll;
        }
        if self.me.ask == Some(Ask::Other) {
            let rows = vec![
                SetRow::new(
                    tr("The music on this PC was with another Plume account"),
                    tr(
                        "Add it to the account you just signed in with, or leave only your files here and take the music of that account. Nothing is sent before you choose.",
                    ),
                    Ctl::None,
                ),
                SetRow::new(
                    "",
                    "",
                    Ctl::Buttons(vec![
                        btn("Cancel", On::OutKeep),
                        btn("Take only the account's music", On::Replace),
                        main_btn("Add it to this account", On::Join),
                    ]),
                ),
            ];
            return self.set_card(c, x, y, w, rows) + GAP + self.scroll;
        }
        let (name, email, history) = self.me_kept(|k| (k.name.clone(), k.email.clone(), k.history)).unwrap_or_default();
        let who = if email.is_empty() { name.clone() } else { email };
        let title = if name.is_empty() { who.clone() } else { fill(tr("Hello {name}"), &[&name]) };
        let sync = if self.me.running { Ctl::Text(tr("Syncing…").into()) } else { Ctl::Buttons(vec![btn("Sync now", On::Sync)]) };
        let songs = self.lib.songs().len();
        let of = fill(tr("{n} songs"), &[&count(songs)]);
        let mut rows = vec![SetRow::new(title, who, Ctl::None), SetRow::new(self.me_state(), of, sync)];
        if self.set.history {
            rows.push(SetRow::new(
                tr("Share what I listen to"),
                tr("The songs you play and when, so that your Recap is the same on every device. Off: nothing of it is sent, and what this PC had sent is removed."),
                Ctl::Toggle(Hit::Me(On::History), history),
            ));
        }
        y = self.set_card(c, x, y, w, rows) + 6.0;
        if self.me.busy.is_some() || !self.me.trouble.is_empty() {
            y = self.sign_btns_state(c, x, y + 10.0, w) + 4.0;
        }
        y += GAP - 6.0;

        // the devices
        y = c.group_title(x, y, w, tr("Devices"));
        let mut rows = Vec::new();
        for d in self.me.devices.clone().unwrap_or_default() {
            let kind = match d.kind.as_str() {
                "pc" => tr("PC"),
                "web" => tr("Web page"),
                _ => tr("Device"),
            };
            let label = if d.label.is_empty() { kind.to_string() } else { d.label.clone() };
            let sub = format!("{kind}  ·  {}", fill(tr("last used {day}"), &[&day(&d.used)]));
            rows.push(SetRow::new(label, sub, if d.here { Ctl::Text(tr("This PC").into()) } else { Ctl::Buttons(vec![btn("Sign out", On::Device(d.id))]) }));
        }
        if rows.is_empty() {
            rows.push(SetRow::new(tr("The list comes from the server…"), "", Ctl::None));
        } else if rows.len() > 1 {
            rows.push(SetRow::new(
                tr("Every other device"),
                tr("Their music stays on them; they do not follow your account any more."),
                Ctl::Buttons(vec![btn("Sign out everywhere else", On::Others)]),
            ));
        }
        y = self.set_card(c, x, y, w, rows) + GAP;

        // leaving
        y = c.group_title(x, y, w, tr("Leave"));
        let mut rows = vec![SetRow::new(
            tr("Sign out on this PC"),
            tr("The account stays as it is, with your other devices."),
            Ctl::Buttons(vec![btn("Sign out", On::Out)]),
        )];
        if self.me.ask == Some(Ask::Out) {
            rows[0] = SetRow::new(
                tr("What about the music on this PC?"),
                tr("Keep it here, or remove the playlists, the liked songs and the online songs once they are in your account. Your files are never deleted."),
                Ctl::None,
            );
            rows.push(SetRow::new(
                "",
                "",
                Ctl::Buttons(vec![btn("Cancel", On::Never), btn("Remove it from this PC", On::OutRemove), main_btn("Keep it here", On::OutKeep)]),
            ));
        }
        if self.me.ask == Some(Ask::Delete) {
            rows.push(SetRow::new(
                tr("Delete the account for good?"),
                tr("Everything the server keeps of you is deleted now, and every device is signed out. The music on your devices stays there. This cannot be undone."),
                Ctl::None,
            ));
            rows.push(SetRow::new("", "", Ctl::Buttons(vec![btn("Cancel", On::Never), danger("Delete the account", On::DeleteYes)])));
        } else {
            rows.push(SetRow::new(
                tr("Delete the account"),
                tr("Everything the server keeps of you, at once."),
                Ctl::Buttons(vec![btn("Delete…", On::Delete)]),
            ));
        }
        y = self.set_card(c, x, y, w, rows) + GAP;
        y += self.me_points(c, x, y + 4.0, w, true);
        y + 34.0 + self.scroll
    }

    /// Under the first card: what is waited for, or what went wrong.
    fn sign_btns_state(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let held = self.me.door.take();
        // (no offers without the door: only the state is drawn)
        let y = self.sign_btns(c, x, y, w.min(380.0), false);
        self.me.door = held;
        y
    }
}

/// For the tests: what is known, never a token.
#[cfg(feature = "test-hook")]
pub fn hook(app: &mut App, cmd: &serde_json::Value, cx: &mut Cx) -> serde_json::Value {
    use serde_json::json;
    match cmd["do"].as_str() {
        Some("open") => app.go(View::Account, cx),
        Some("sync") => app.me_act(On::Sync, cx),
        Some("google") => app.me_act(On::Google, cx),
        Some("without") => app.me_act(On::Without, cx),
        Some("cancel") => app.me_act(On::Cancel, cx),
        Some("history") => app.me_act(On::History, cx),
        Some("others") => app.me_act(On::Others, cx),
        Some("out") => app.me_act(On::Out, cx),
        Some("out_keep") => app.me_act(On::OutKeep, cx),
        Some("out_remove") => app.me_act(On::OutRemove, cx),
        Some("delete") => app.me_act(On::Delete, cx),
        Some("delete_yes") => app.me_act(On::DeleteYes, cx),
        Some("join") => app.me_act(On::Join, cx),
        Some("replace") => app.me_act(On::Replace, cx),
        Some("no") => app.me_act(On::Never, cx),
        _ => {}
    }
    let v = tie::view(&mut app.lib);
    let k = app.me.door.as_ref().map(|d| d.kept().clone()).unwrap_or_default();
    json!({
        "there": app.me.door.is_some(), "first": app.me.first, "signed": k.signed(), "email": k.email, "name": k.name, "asked": k.asked, "ended": k.ended,
        "history": k.history, "last": k.last, "running": app.me.running, "busy": app.me.busy.is_some(), "trouble": app.me.trouble, "how": format!("{:?}", app.me.how),
        "ask": app.me.ask.map(|a| format!("{a:?}")), "opened": app.me.opened, "since": app.me.since, "synced": app.lib.synced,
        "devices": app.me.devices.as_ref().map(|d| d.iter().map(|d| json!([d.label, d.kind, d.here])).collect::<Vec<_>>()),
        "changed": app.me.changed.is_some(),
        "view": serde_json::to_value(&v).unwrap_or_default(),
        "plays": app.history().plays.len(),
    })
}
