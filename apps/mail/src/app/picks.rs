//! Several messages chosen at once: Ctrl+click adds or removes one, Shift+click (or Shift with the arrows) takes all of
//! them from one row to another, Ctrl+A the whole list. What is done then is done to all. One message alone is the usual
//! selection (`App::sel`), and `picked` is empty.

use super::App;
use mail_core::imap::Flags;

impl App {
    /// The messages that a command is for, from the top of the list to its bottom.
    pub fn targets(&self) -> Vec<u32> {
        match self.picked.len() {
            0 => self.selected().map(|m| m.uid).into_iter().collect(),
            _ => self.shown.iter().map(|&i| self.messages[i].uid).filter(|uid| self.picked.contains(uid)).collect(),
        }
    }

    /// The marks these messages share (`seen`, `flagged`: all of them have it). None: no message.
    pub fn flags_of(&self, uids: &[u32]) -> Option<Flags> {
        let flags: Vec<Flags> = self.messages.iter().filter(|m| uids.contains(&m.uid)).map(|m| m.flags).collect();
        let first = *flags.first()?;
        Some(Flags { seen: flags.iter().all(|f| f.seen), flagged: flags.iter().all(|f| f.flagged), ..first })
    }

    fn row_of(&self, uid: u32) -> Option<usize> {
        self.shown.iter().position(|&i| self.messages[i].uid == uid)
    }

    /// Ctrl+click on a row.
    pub fn pick(&mut self, row: usize) {
        let Some(uid) = self.shown.get(row).map(|&i| self.messages[i].uid) else { return };
        if self.picked.is_empty() {
            self.picked.extend(self.sel.filter(|&s| self.row_of(s).is_some()));
        }
        if !self.picked.remove(&uid) {
            self.picked.insert(uid);
        }
        self.anchor = Some(uid);
        self.picks_changed(uid);
    }

    /// Shift+click on a row: all the rows from the last one chosen alone to this one.
    pub fn pick_to(&mut self, row: usize) {
        let row = row.min(self.shown.len().saturating_sub(1));
        let Some(uid) = self.shown.get(row).map(|&i| self.messages[i].uid) else { return };
        let from = self.anchor.or(self.sel).and_then(|a| self.row_of(a)).unwrap_or(row);
        self.anchor = self.shown.get(from).map(|&i| self.messages[i].uid);
        self.picked = self.shown[from.min(row)..=from.max(row)].iter().map(|&i| self.messages[i].uid).collect();
        self.picks_changed(uid);
        self.reveal(row);
    }

    /// Shift with an arrow.
    pub fn pick_step(&mut self, by: i32) {
        let at = self.sel.and_then(|uid| self.row_of(uid)).unwrap_or(0) as i32;
        self.pick_to((at + by).clamp(0, self.shown.len().max(1) as i32 - 1) as usize);
    }

    pub fn pick_all(&mut self) {
        let Some(last) = self.shown.len().checked_sub(1) else { return };
        self.anchor = self.shown.first().map(|&i| self.messages[i].uid);
        let scroll = self.list_scroll;
        self.pick_to(last);
        self.list_scroll = scroll;
    }

    /// `at`: where the arrows go on from.
    fn picks_changed(&mut self, at: u32) {
        match self.picked.len() {
            // one alone is an ordinary choice: it opens
            1 => {
                let only = self.picked.pop_first();
                let anchor = self.anchor;
                if let Some(row) = only.and_then(|uid| self.row_of(uid)) {
                    self.select(row);
                }
                self.anchor = anchor;
            }
            0 => (self.sel, self.reading) = (None, None),
            // several: none is open, so that none is marked as read
            _ => (self.sel, self.reading) = (Some(at), None),
        }
        self.win.repaint();
    }

    /// Back to no choice at all.
    pub fn drop_picks(&mut self) {
        self.picked.clear();
        (self.sel, self.reading, self.anchor) = (None, None, None);
        self.win.repaint();
    }
}
