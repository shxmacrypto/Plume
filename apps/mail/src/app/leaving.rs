//! Messages that leave a folder: deleted, archived, moved. They go out of the list at once, and to the server a few
//! seconds later (`Settings::undo_move`): until then "Undo" (or Ctrl+Z) is only a matter of showing them again. Closing the
//! window sends what waits and stays, hidden, until it is done.

use super::{App, TIMER_MOVE, words};
use mail_core::{engine::Command, message::Summary};
use std::time::{Duration, Instant};

/// Messages on their way out of a folder.
pub struct Leave {
    /// The account, by its lasting name: its place may change meanwhile.
    pub account: String,
    pub folder: String,
    pub uids: Vec<u32>,
    /// Where they go (None: nowhere, removed for good).
    to: Option<String>,
    since: Instant,
    /// The server has been asked: too late to undo.
    pub asked: bool,
    /// Those a search had found beyond the listed messages.
    extras: Vec<Summary>,
    /// The message that was open.
    sel: Option<u32>,
    /// What the window says of it.
    pub text: String,
}

impl App {
    /// The account and the folder shown.
    fn place(&self) -> Option<(String, String)> {
        let (b, folder) = self.cur.as_ref()?;
        Some((self.boxes.get(*b)?.account.id.clone(), folder.clone()))
    }

    /// The messages leaving this folder: not shown any more, though the server may still have them.
    pub fn leaving_from(&self, account: &str, folder: &str) -> std::collections::HashSet<u32> {
        self.leaves.iter().filter(|l| l.account == account && l.folder == folder).flat_map(|l| l.uids.iter().copied()).collect()
    }

    /// Takes messages out of the folder shown: to another one, or for good (`to`: None, which cannot be undone).
    pub fn take_out(&mut self, uids: Vec<u32>, to: Option<String>) {
        let Some((account, folder)) = self.place().filter(|(_, f)| to.as_ref() != Some(f)) else { return };
        if uids.is_empty() {
            return;
        }
        // the message after them takes the place of the open one (or the one before, at the end of the list)
        let rows: Vec<usize> = (0..self.shown.len()).filter(|&r| uids.contains(&self.messages[self.shown[r]].uid)).collect();
        let next = rows
            .last()
            .and_then(|r| self.shown.get(r + 1))
            .or_else(|| rows.first().and_then(|r| r.checked_sub(1)).and_then(|r| self.shown.get(r)))
            .map(|&i| self.messages[i].uid);
        let label = to
            .as_ref()
            .and_then(|to| self.boxes.iter().find(|mb| mb.account.id == account)?.folders.iter().find(|f| f.raw == *to))
            .map(|f| self.folder_label(f));
        let mut text = label.map_or(String::new(), |l| self.s.fill(words::moved(self.s), &[&l]));
        if uids.len() > 1 {
            text = format!("{}  ·  {text}", self.s.count(uids.len(), self.s.message));
        }
        let (extras, others) = std::mem::take(&mut self.extras).into_iter().partition(|m| uids.contains(&m.uid));
        self.extras = others;
        let open = self.sel.filter(|uid| uids.contains(uid));
        let now = to.is_none() || self.set.undo_move == 0;
        self.toast = None;
        self.leaves.push(Leave { account, folder, uids, to, since: Instant::now(), asked: false, extras, sel: open, text: text.clone() });
        self.picked.clear();
        self.regroup();
        self.count_unread();
        if open.is_some() {
            self.sel = None;
            self.reading = None;
            if let Some(row) = next.and_then(|next| self.shown.iter().position(|&i| self.messages[i].uid == next)) {
                self.select(row);
            }
        }
        if now {
            self.commit_moves(true);
            if !text.is_empty() {
                self.toast(text);
            }
        } else {
            self.win.timer(TIMER_MOVE, Some(500));
        }
        self.win.repaint();
    }

    /// Asks the servers for the moves that have waited long enough (`all`: for every one, now).
    pub fn commit_moves(&mut self, all: bool) {
        let wait = Duration::from_secs(self.set.undo_move as u64);
        for l in self.leaves.iter_mut().filter(|l| !l.asked && (all || l.since.elapsed() >= wait)) {
            let Some(mb) = self.boxes.iter().find(|mb| mb.account.id == l.account) else { continue };
            l.asked = true;
            let (folder, uids) = (l.folder.clone(), l.uids.clone());
            mb.engine.send(match l.to.clone() {
                Some(to) => Command::Move { folder, uids, to },
                None => Command::Remove { folder, uids },
            });
            self.win.repaint();
        }
        if !self.leaves.iter().any(|l| !l.asked) {
            self.win.timer(TIMER_MOVE, None);
        }
    }

    /// The last messages taken out that can still come back.
    pub fn undoable(&self) -> Option<&Leave> {
        self.leaves.iter().rev().find(|l| !l.asked)
    }

    /// "Undo": they are in the list again, and the server never heard of it.
    pub fn take_back(&mut self) {
        let Some(i) = self.leaves.iter().rposition(|l| !l.asked) else { return };
        let l = self.leaves.remove(i);
        self.show_again(l, true);
    }

    fn show_again(&mut self, l: Leave, open: bool) {
        if self.place().is_some_and(|(a, f)| a == l.account && f == l.folder) {
            for m in l.extras {
                if !self.messages.iter().any(|k| k.uid == m.uid) {
                    self.messages.push(m.clone());
                }
                self.extras.push(m);
            }
            self.sort_messages();
            self.regroup();
            self.count_unread();
            if let Some(row) = l.sel.filter(|_| open).and_then(|uid| self.shown.iter().position(|&i| self.messages[i].uid == uid)) {
                self.select(row);
            }
        }
        self.win.repaint();
    }

    /// The server has done it.
    pub fn left(&mut self, account: &str, folder: &str, uids: &[u32]) {
        self.leaves.retain(|l| !(l.asked && l.account == account && l.folder == folder && l.uids == uids));
        if self.place().is_some_and(|(a, f)| a == account && f == folder) {
            // (those a search had found are not in the list the account gives)
            self.messages.retain(|m| !uids.contains(&m.uid));
            self.regroup();
        }
    }

    /// The server has not done it: the messages are still there, and shown.
    pub fn stayed(&mut self, account: &str, folder: &str, uids: &[u32]) {
        if let Some(i) = self.leaves.iter().position(|l| l.asked && l.account == account && l.folder == folder && l.uids == uids) {
            let l = self.leaves.remove(i);
            self.show_again(l, false);
        }
    }
}
