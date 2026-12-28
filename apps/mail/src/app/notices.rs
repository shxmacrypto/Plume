//! New mail, told by a Windows notification while the window is not in front, and the icon near the clock it comes from.
//! The icon is there for as long as a notification is worth a click, and always when Plume Mail keeps running with its
//! window closed (`Settings::tray`).

use super::{App, forms::Start, words};
use crate::sys;
use mail_core::{message::Summary, trouble::Trouble};

/// What a click on the notification opens, besides the window.
pub struct Notice {
    pub account: String,
    /// The folder where mail came, and the message (None: several came). None: a message was not sent, and the window
    /// already has it open.
    folder: Option<(String, Option<u32>)>,
}

impl App {
    /// The words of the icon: how many unread messages the inboxes have.
    fn tip(&self) -> String {
        let n: usize = (0..self.boxes.len()).filter_map(|b| self.boxes[b].unread.get(&self.inbox_of(b))).sum();
        if n == 0 { "Plume Mail".into() } else { format!("Plume Mail  ·  {}", self.s.count(n, self.s.unread)) }
    }

    /// Puts the icon where it should be, with its words of now.
    pub fn place_icon(&mut self) {
        let wanted = self.set.tray || self.notice.is_some();
        if wanted {
            sys::tray_add(self.win.hwnd, &self.tip());
        } else if self.icon {
            sys::tray_remove(self.win.hwnd);
        }
        self.icon = wanted;
    }

    /// The program ends: no icon stays behind.
    pub fn drop_icon(&mut self) {
        if std::mem::take(&mut self.icon) {
            sys::tray_remove(self.win.hwnd);
        }
    }

    /// The window is in front: what the notification had to say is seen.
    pub fn seen_notice(&mut self) {
        if self.notice.take().is_some() {
            self.place_icon();
        }
    }

    /// The inbox of account `b` was just checked: are there messages that were never there, and not read elsewhere?
    pub fn look_for_new(&mut self, b: usize, folder: &str, messages: &[Summary]) {
        if folder != self.inbox_of(b) {
            return;
        }
        let top = messages.iter().map(|m| m.uid).max().unwrap_or(0);
        // (the first time an account is read, everything is new and nothing is news)
        let Some(before) = self.boxes[b].top.replace(top) else { return };
        let me = self.boxes[b].account.email.to_lowercase();
        let new: Vec<&Summary> = messages.iter().filter(|m| m.uid > before && !m.flags.seen && m.from.to_lowercase() != me).collect();
        let Some(first) = new.first() else { return };
        if !self.set.notices || self.in_front() {
            return;
        }
        let who = |m: &Summary| if m.from_name.is_empty() { m.from.clone() } else { m.from_name.clone() };
        let (title, text) = match (new.len(), self.set.notice_names) {
            (1, true) => (who(first), if first.subject.is_empty() { self.s.no_subject.to_string() } else { first.subject.clone() }),
            (1, false) => (words::new_message(self.s).to_string(), self.boxes[b].account.email.clone()),
            (n, names) => {
                let mut people: Vec<String> = vec![];
                for m in new.iter().filter(|_| names) {
                    let name = who(m);
                    if !people.contains(&name) && people.len() < 5 {
                        people.push(name);
                    }
                }
                let text = if people.is_empty() { self.boxes[b].account.email.clone() } else { people.join(", ") };
                (self.s.fill(words::new_messages(self.s), &[&n.to_string()]), text)
            }
        };
        let uid = (new.len() == 1).then_some(first.uid);
        self.tell(Notice { account: self.boxes[b].account.id.clone(), folder: Some((folder.to_string(), uid)) }, title, text);
    }

    /// A message was refused (`why`, in the words of `text`), or may have left: the window has it open again, but the person
    /// may not be looking at it. Told whatever the setting of notices, which is about mail that comes in.
    pub fn tell_not_sent(&mut self, account: &str, why: &Trouble, text: &str) {
        // (closing, the program is about to end, and its icon with it: the message is back at the next start)
        if self.closing || self.in_front() {
            return;
        }
        let notice = Notice { account: account.to_string(), folder: None };
        // (it may be there: "not sent" would have it sent twice. These words name nobody)
        if matches!(why, Trouble::MaybeSent(_)) {
            return self.tell(notice, "Plume Mail".into(), text.to_string());
        }
        // (the words of a server may name who was written to)
        let email = self.boxes.iter().find(|mb| mb.account.id == account).map(|mb| mb.account.email.clone()).unwrap_or_default();
        let text = if self.set.notice_names { text.to_string() } else { email };
        self.tell(notice, words::not_sent(self.s).to_string(), text);
    }

    /// The person has the window in front of them: no notification is needed.
    fn in_front(&self) -> bool {
        self.active && sys::visible(self.win.hwnd)
    }

    fn tell(&mut self, notice: Notice, title: String, text: String) {
        self.notice = Some(notice);
        self.place_icon();
        sys::notify(self.win.hwnd, &self.tip(), &title, &text);
        #[cfg(feature = "test-hook")]
        self.told.push([title, text]);
    }

    /// The notification was clicked: the window comes back, on the message.
    pub fn open_notice(&mut self) {
        self.come_back();
        let Some(n) = self.notice.take() else { return };
        self.place_icon();
        let Some((folder, uid)) = n.folder else { return };
        // a message being written, or a question, is not taken away
        let Some(b) = self.boxes.iter().position(|mb| mb.account.id == n.account).filter(|_| self.sheet.is_none()) else { return };
        self.open_folder(b, folder);
        if let Some(row) = uid.and_then(|uid| self.shown.iter().position(|&i| self.messages[i].uid == uid)) {
            self.select(row);
        }
    }

    /// The menu of the icon: open, write, quit.
    pub fn icon_menu(&self) -> [&'static str; 3] {
        [words::open(self.s), self.s.new_message, words::quit(self.s)]
    }

    pub fn come_back_to_write(&mut self) {
        self.come_back();
        if self.sheet.is_none() {
            self.compose(Start::New);
        }
    }

    /// "Quit": closing ends the program this time.
    pub fn quit(&mut self) {
        self.quitting = true;
        self.win.close();
    }

    /// The window, closed or hidden, is wanted again.
    pub fn come_back(&mut self) {
        self.stay();
        sys::show(self.win.hwnd, true);
        self.win.repaint();
    }
}
