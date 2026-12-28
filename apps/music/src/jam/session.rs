//! A Jam as the window uses it: `Sync` (what to do) over `Link` (the network).
//!
//! The window keeps one `Session`, calls `pump` when told (and at least every 100 ms while a song plays), carries out
//! the actions, reads the events, and tells what its player did through `sync` (`ready`, `cannot`, `ended`…).

use super::{
    Code, Epoch,
    link::{self, FromLink, Link},
    sync::{Action, Caps, Event, Report, Sync},
};
use std::sync::mpsc::{self, Receiver};

pub struct Session {
    pub sync: Sync,
    link: Option<Link>,
    rx: Receiver<FromLink>,
    epoch: Epoch,
    server: String,
    /// The name of this PC in this Jam (the server knows by it who was removed).
    dev: String,
}

impl Session {
    /// Starts a Jam (`code`: None) or joins one. `wake` is called on another thread when there is something to `pump`.
    pub fn start(code: Option<Code>, name: &str, caps: Caps, wake: impl Fn() + Send + 'static) -> Session {
        Session::start_at(&super::server(), code, name, caps, Epoch::start(), wake)
    }

    pub fn start_at(server: &str, code: Option<Code>, name: &str, caps: Caps, epoch: Epoch, wake: impl Fn() + Send + 'static) -> Session {
        let (tx, rx) = mpsc::channel();
        let link = link::start(server, code.clone(), epoch, move |m| {
            if tx.send(m).is_ok() {
                wake();
            }
        });
        let dev = super::name_here(code.as_ref());
        Session { sync: Sync::new(code, name, &dev, caps), link: Some(link), rx, epoch, server: server.into(), dev }
    }

    /// This PC's clock, as used in the actions and the reports.
    pub fn epoch(&self) -> Epoch {
        self.epoch
    }

    /// The link to give to friends (once the Jam is started).
    pub fn link(&self) -> Option<String> {
        self.sync.code.as_ref().map(|c| c.link(&self.server))
    }

    /// Takes what came in, gives what must be done now and what is new.
    pub fn pump(&mut self, report: &Report) -> (Vec<Action>, Vec<Event>) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                FromLink::Up => self.sync.on_up(self.epoch.now()),
                FromLink::Down => self.sync.on_down(),
                FromLink::Text(t, at) => {
                    let known = self.sync.code.is_some();
                    self.sync.on_text(&t, at);
                    if !known && let (Some(c), Some(l)) = (&self.sync.code, &self.link) {
                        l.set_code(c.clone());
                        super::started(c, &self.dev);
                    }
                }
                FromLink::Over(why) => self.sync.on_refused(why),
            }
            self.flush();
        }
        self.sync.tick(self.epoch.now(), report);
        self.flush();
        if self.sync.over.is_some() {
            self.link = None; // closed, after what was to be sent
        }
        (self.sync.take_actions(), self.sync.take_events())
    }

    /// Sends what is waiting (after a command, without waiting for the next `pump`).
    pub fn flush(&mut self) {
        if let Some(l) = &self.link {
            for o in self.sync.take_out() {
                l.send(o);
            }
        }
    }

    /// Leaves for good.
    pub fn leave(&mut self) {
        self.sync.leave();
        self.flush();
        self.link = None;
    }
}
