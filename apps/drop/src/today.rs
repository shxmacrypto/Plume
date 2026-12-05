//! Plume Drop's line on the Today page of Plume Suite (`plume_ui::today`): the last file received, from which
//! device, and when (the hub shows it the same day only). Written each time the history is saved, and only when
//! that changed. Texts and links received are never written (they may be private): files only, by their name.

use crate::settings::{Dir, Entry, Kind, State};
use plume_ui::today::{self, Line};

pub fn publish(history: &[Entry]) {
    today::publish(&crate::settings::data_dir(), &lines(history));
}

fn lines(history: &[Entry]) -> Vec<Line> {
    history
        .iter()
        .filter(|e| e.dir == Dir::In && e.kind == Kind::File && e.state == State::Done)
        .max_by_key(|e| e.at)
        .map(|e| Line::new(today::Kind::DropReceived).title(&e.name).text(&e.device).at(e.at as i64))
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_file_only() {
        let e = |name: &str, kind, dir, at| Entry {
            id: at,
            dir,
            kind,
            name: name.into(),
            path: None,
            size: 1,
            done: 1,
            state: State::Done,
            device: "Phone".into(),
            at,
            saves: 0,
        };
        let h = vec![
            e("a secret text", Kind::Text, Dir::In, 30),
            e("sent.pdf", Kind::File, Dir::Out, 20),
            e("photo.jpg", Kind::File, Dir::In, 10),
            e("old.jpg", Kind::File, Dir::In, 5),
        ];
        let l = lines(&h);
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].title.as_str(), l[0].text.as_str(), l[0].at), ("photo.jpg", "Phone", Some(10)));
        assert!(lines(&h[..2]).is_empty());
    }
}
