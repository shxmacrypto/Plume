//! What a device keeps between two exchanges: everything known (`Doc`), what is still to be sent, how far it read. One
//! file, written whole; read when there is something to do, not kept in memory.

use crate::{
    batch,
    client::{Fail, Remote},
    merge::{Clock, Doc, Rec},
    music::{Base, Change, Heard, View, plays, round},
};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Head {
    /// Whose library it is.
    user: String,
    /// This installation, 8 digits, for good.
    tag: String,
    since: u64,
    clock: u64,
    /// How many times the library was changed or compared (the same number is kept with the library: an older copy of
    /// it, or none, is seen).
    mark: u64,
    base: Option<Base>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub user: String,
    pub tag: String,
    pub since: u64,
    pub clock: Clock,
    pub mark: u64,
    pub base: Option<Base>,
    pub doc: Doc,
    pub pending: Doc,
    /// The account holds things of a later version: they are left as they are.
    pub later: bool,
}

const MAGIC: &[u8; 4] = b"PLA1";

pub fn new_tag() -> String {
    crate::hex(&crate::random::<4>())
}

impl State {
    pub fn load(path: &Path) -> Option<State> {
        let b = std::fs::read(path).ok()?;
        let mut b = b.strip_prefix(MAGIC)?;
        let mut next = || {
            let n = u32::from_le_bytes(b.get(..4)?.try_into().ok()?) as usize;
            let x = b.get(4..4 + n)?;
            b = &b[4 + n..];
            Some(x.to_vec())
        };
        let head: Head = serde_json::from_slice(&miniz_oxide::inflate::decompress_to_vec(&next()?).ok()?).ok()?;
        let mut s =
            State { user: head.user, tag: head.tag, since: head.since, clock: Clock(head.clock), mark: head.mark, base: head.base, ..Default::default() };
        for doc in [&mut s.doc, &mut s.pending] {
            for _ in 0..u32::from_le_bytes(next()?.try_into().ok()?) {
                batch::unpack(&next()?).ok()?.into_iter().for_each(|r| {
                    doc.take(r);
                });
            }
        }
        Some(s)
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let head = Head { user: self.user.clone(), tag: self.tag.clone(), since: self.since, clock: self.clock.0, mark: self.mark, base: self.base.clone() };
        let mut out = MAGIC.to_vec();
        let mut put = |b: &[u8]| {
            out.extend((b.len() as u32).to_le_bytes());
            out.extend(b);
        };
        put(&miniz_oxide::deflate::compress_to_vec(&serde_json::to_vec(&head)?, 3));
        for doc in [&self.doc, &self.pending] {
            let v = batch::pack(&doc.records());
            put(&(v.len() as u32).to_le_bytes());
            v.iter().for_each(|b| put(b));
        }
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = path.with_extension("new");
        std::fs::write(&tmp, out)?;
        std::fs::rename(tmp, path)
    }

    /// Takes what the other devices sent.
    pub fn pull(&mut self, remote: &mut impl Remote) -> Result<Weight, Fail> {
        let r = remote.read(self.since)?;
        // (a server that forgot everything, or came back from an old copy: all that is known here goes there again)
        if r.seq < self.since {
            self.since = 0;
            self.pending = self.doc.clone();
            return self.pull(remote);
        }
        let mut upto = r.seq;
        self.later = false;
        for p in &r.parts {
            match batch::unpack(&p.body) {
                Err(batch::Bad::Later) => (self.later, upto) = (true, upto.min(p.seq.saturating_sub(1)).max(self.since)),
                _ if p.sealed => (self.later, upto) = (true, upto.min(p.seq.saturating_sub(1)).max(self.since)),
                Err(batch::Bad::Broken) => {}
                Ok(v) => {
                    for x in v {
                        x.f.values().for_each(|f| self.clock.see(f.0));
                        self.doc.take(x);
                    }
                }
            }
        }
        self.since = upto;
        Ok(Weight { rows: r.rows, first: r.first, rest: r.rest })
    }

    fn write(&mut self, v: Vec<Rec>) {
        v.into_iter().for_each(|r| {
            self.pending.take(r);
        });
    }

    /// Sends what is waiting, and packs when there is much of it.
    pub fn push(&mut self, remote: &mut impl Remote, mut w: Weight) -> Result<(), Fail> {
        if self.pending.is_empty() {
            return Ok(());
        }
        for b in batch::pack(&self.pending.records()) {
            let (was, seq) = match remote.push(&b) {
                Err(Fail::PackFirst) if !self.later => {
                    self.pull(remote)?;
                    remote.pack(0, self.since, &batch::pack(&self.doc.records()))?;
                    remote.push(&b)?
                }
                r => r?,
            };
            (w.rows, w.rest) = (w.rows + 1, w.rest + b.len() as u64);
            if was == self.since {
                self.since = seq;
            } else {
                // (another device wrote meanwhile: taken now, so that nothing below forgets it)
                w = self.pull(remote)?;
            }
        }
        self.pending = Doc::default();
        // everything up to `since` is known here: the same things, in fewer pieces
        if self.later || w.rows <= 24 && w.rest <= 20_000 + w.first.1 / 2 {
            return Ok(());
        }
        if w.rest > w.first.1 / 2 {
            remote.pack(0, self.since, &batch::pack(&self.doc.records()))?;
        } else {
            let mut some = State { since: w.first.0, ..Default::default() };
            some.pull(remote)?;
            if !some.later && some.since == self.since {
                remote.pack(w.first.0, some.since, &batch::pack(&some.doc.records()))?;
            }
        }
        Ok(())
    }

    /// One exchange: takes, compares with the library (`now`; `mark`: the number kept with it), sends. The changes are for
    /// the library; once they are done and saved there with the new `mark`, this state is saved.
    pub fn exchange(&mut self, remote: &mut impl Remote, now: &View, mark: u64, now_ms: u64) -> Result<Vec<Change>, Fail> {
        self.exchange_with(remote, now, mark, now_ms, Plays::AsTheyAre)
    }

    /// The same, with what was listened to on this device.
    pub fn exchange_with(&mut self, remote: &mut impl Remote, now: &View, mark: u64, now_ms: u64, heard: Plays) -> Result<Vec<Change>, Fail> {
        let w = self.pull(remote)?;
        if mark < self.mark {
            self.base = None;
        }
        let r = round(&mut self.doc, &mut self.clock, self.base.as_ref(), now, &self.tag, now_ms);
        self.write(r.wrote);
        let mine = match heard {
            Plays::Mine(v) => Some(Some(v)),
            Plays::Off => Some(None),
            Plays::AsTheyAre => None,
        };
        if let Some(m) = mine {
            let p = plays(&mut self.doc, &mut self.clock, m, &self.tag, now_ms);
            self.write(p);
        }
        self.push(remote, w)?;
        self.base = Some(r.base);
        self.mark = self.mark.max(mark) + 1;
        Ok(r.changes)
    }
}

/// What an exchange does with the listening history of this device.
#[derive(Clone, Copy, Debug)]
pub enum Plays<'a> {
    /// These songs, oldest first.
    Mine(&'a [Heard]),
    /// It is not shared (any more): what was sent goes.
    Off,
    AsTheyAre,
}

/// How the batches lie on the server.
#[derive(Clone, Copy, Debug, Default)]
pub struct Weight {
    pub rows: u64,
    pub first: (u64, u64),
    pub rest: u64,
}
