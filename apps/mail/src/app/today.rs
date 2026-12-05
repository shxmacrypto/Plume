//! Plume Mail's line on the Today page of Plume Suite (`plume_ui::today`): how many messages are unread in the
//! inboxes, as Plume Mail already knows it from what it keeps on this PC (nothing is fetched for this). A count
//! only: never a subject, a sender or an address. Written when a count changes (an account starts, a folder's
//! messages come in), only when the total changed.

use super::MailBox;
use mail_core::imap::Role;
use plume_ui::today::{self, Kind, Line};
use std::path::Path;

pub fn publish(dir: &Path, boxes: &[MailBox]) {
    let n: usize = boxes.iter().filter_map(|mb| mb.folders.iter().find(|f| f.role == Role::Inbox).and_then(|inbox| mb.unread.get(&inbox.raw))).sum();
    let lines = if n > 0 { vec![Line::new(Kind::MailUnread).n(n as u64).at(today::now())] } else { Vec::new() };
    today::publish_keyed(dir, &n.to_string(), || lines);
}
