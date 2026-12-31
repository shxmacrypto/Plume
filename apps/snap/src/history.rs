//! The list of the captures: `history.json`, one line per capture, with a thumbnail each. A capture that was not saved
//! by the person lives in `captures\`, and the oldest of those go when they take more than the limit of the settings;
//! what was saved in the person's folder is never touched by the limit.

use crate::files::{self, When};
use plume_ui::lang::Lang;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Picture,
    Video,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Item {
    pub id: u64,
    pub file: PathBuf,
    pub kind: Kind,
    pub w: u32,
    pub h: u32,
    /// The window it shows (title, program), when it is mostly one.
    pub title: String,
    pub app: String,
    /// "2026-12-22 14:03:22".
    pub at: String,
    /// Length of a video, in seconds.
    pub secs: u32,
    /// In a folder of the person: the limit does not count it.
    pub saved: bool,
    pub size: u64,
    /// Shared: its link, when it ends (seconds since 1970), and the key that erases it, encrypted for this account.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub link: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub link_end: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub link_key: String,
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}

#[derive(Serialize, Deserialize)]
struct Disk {
    v: u32,
    /// The number of the next capture (absent in the files of the versions before).
    #[serde(default)]
    next: u64,
    items: Vec<Item>,
}

/// More lines than this are not kept in the list (what is in the person's folder stays there).
const MAX: usize = 3000;

pub struct History {
    dir: PathBuf,
    /// The newest first.
    pub items: Vec<Item>,
    /// The number of the next capture. One that was deleted never gives its number to another: an open editor, a
    /// preview may still speak of it.
    next: u64,
    /// The file could be neither read nor moved aside: it is not written over.
    hold: bool,
}

impl History {
    pub fn load(dir: &Path) -> History {
        let path = dir.join("history.json");
        let mut h = History { dir: dir.into(), items: vec![], next: 1, hold: false };
        match files::read_patiently(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            r => match r.ok().and_then(|b| serde_json::from_slice::<Disk>(&b).ok()) {
                Some(d) => {
                    h.next = d.items.iter().map(|i| i.id.saturating_add(1)).max().unwrap_or(1).max(d.next);
                    h.items = d.items;
                }
                None => h.hold = !files::set_aside(&path),
            },
        }
        // files deleted or moved by hand leave the list
        // (their folder is asked first, once: a disk that does not answer would be waited for at each file)
        let mut there: HashMap<&Path, bool> = HashMap::new();
        let gone: Vec<u64> = h
            .items
            .iter()
            .filter(|i| i.file.parent().is_some_and(|d| *there.entry(d).or_insert_with(|| d.is_dir())) && !i.file.is_file())
            .map(|i| i.id)
            .collect();
        for id in gone {
            // (and their small picture with them)
            h.remove(id);
        }
        h
    }

    pub fn save(&self) -> bool {
        if self.hold {
            return false;
        }
        let _ = std::fs::create_dir_all(&self.dir);
        serde_json::to_vec(&Disk { v: 1, next: self.next, items: self.items.clone() })
            .is_ok_and(|b| files::write_whole(&self.dir.join("history.json"), &b).is_ok())
    }

    /// Where the captures that are not saved elsewhere go.
    pub fn captures(&self) -> PathBuf {
        self.dir.join("captures")
    }

    pub fn thumb(&self, id: u64) -> PathBuf {
        self.dir.join("thumbs").join(format!("{id}.png"))
    }

    /// Adds a capture at the top; returns its number.
    pub fn add(&mut self, mut it: Item) -> u64 {
        let id = self.next;
        self.next = id.saturating_add(1);
        it.id = id;
        self.items.insert(0, it);
        for old in self.items.split_off(self.items.len().min(MAX)) {
            let _ = std::fs::remove_file(self.thumb(old.id));
            // (the app's own copy goes with its line: nobody could find it any more)
            if !old.saved && old.file.starts_with(self.captures()) {
                let _ = std::fs::remove_file(&old.file);
            }
        }
        id
    }

    pub fn get(&self, id: u64) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    pub fn remove(&mut self, id: u64) {
        self.items.retain(|i| i.id != id);
        let _ = std::fs::remove_file(self.thumb(id));
    }

    /// What the captures not saved elsewhere weigh.
    pub fn weight(&self) -> u64 {
        self.items.iter().filter(|i| !i.saved).map(|i| i.size).sum()
    }

    /// The captures that go so that the rest weighs at most `limit_mb` (0: no limit): the oldest ones not saved
    /// elsewhere. The newest always stays.
    pub fn over(&self, limit_mb: u32) -> Vec<u64> {
        if limit_mb == 0 {
            return vec![];
        }
        let limit = limit_mb as u64 * (1 << 20);
        let mut sum = 0;
        let mut out = vec![];
        for (n, i) in self.items.iter().filter(|i| !i.saved).enumerate() {
            sum += i.size;
            if sum > limit && n > 0 {
                out.push(i.id);
            }
        }
        out
    }

    /// Applies the limit: these captures are deleted (they are the app's own copies).
    pub fn trim(&mut self, limit_mb: u32) -> usize {
        let gone = self.over(limit_mb);
        let own = self.captures();
        for id in &gone {
            // only what is in the app's folder, whatever the list says
            if let Some(f) = self.get(*id).map(|i| i.file.clone()).filter(|f| f.starts_with(&own)) {
                let _ = std::fs::remove_file(f);
            }
            self.remove(*id);
        }
        gone.len()
    }

    /// The captures that answer a search: every word is in the title, the program, the file name or the date (as it is
    /// written in the language in use, or "2026-12").
    pub fn find(&self, query: &str, l: Lang) -> Vec<u64> {
        let words: Vec<String> = query.split_whitespace().map(plain).collect();
        self.items.iter().filter(|i| words.is_empty() || matches(i, &words, l)).map(|i| i.id).collect()
    }
}

fn matches(i: &Item, words: &[String], l: Lang) -> bool {
    let mut hay = format!("{} {} {} {}", i.title, i.app, i.file.file_name().map(|f| f.to_string_lossy()).unwrap_or_default(), i.at);
    if let Some(t) = When::parse(&i.at) {
        hay.push_str(&format!(" {} {} ", plume_ui::dates::date(l, t.d, t.mo, t.y), plume_ui::dates::month_short(l, t.mo)));
        let now = When::now();
        let ago = days(now) - days(t);
        if ago == 0 {
            hay.push_str(plume_ui::dates::today(l));
        } else if ago == 1 {
            hay.push_str(plume_ui::dates::yesterday(l));
        }
    }
    let hay = plain(&hay);
    words.iter().all(|w| hay.contains(w))
}

/// Lower case, without accents: "décembre" is found with "decembre".
fn plain(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' | 'ą' => 'a',
            'ç' | 'ć' => 'c',
            'è' | 'é' | 'ê' | 'ë' | 'ę' => 'e',
            'ì' | 'í' | 'î' | 'ï' | 'ı' => 'i',
            'ł' => 'l',
            'ñ' | 'ń' => 'n',
            'ò' | 'ó' | 'ô' | 'ö' | 'õ' => 'o',
            'ś' | 'ş' => 's',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ź' | 'ż' => 'z',
            'ğ' => 'g',
            c => c,
        })
        .collect()
}

/// Days since 1970-01-01.
pub fn days(t: When) -> i64 {
    let (y, m) = if t.mo <= 2 { (t.y - 1, t.mo as i64 + 9) } else { (t.y, t.mo as i64 - 3) };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * m + 2) / 5 + t.d as i64 - 1 - 719_468
}

/// "Today 14:03", "Yesterday 9:20", "3 December 2026".
pub fn when_text(at: &str, l: Lang) -> String {
    let Some(t) = When::parse(at) else { return String::new() };
    let ago = days(When::now()) - days(t);
    let day = match ago {
        0 => plume_ui::dates::cap(plume_ui::dates::today(l)),
        1 => plume_ui::dates::cap(plume_ui::dates::yesterday(l)),
        _ => return plume_ui::dates::date_short(l, t.d, t.mo, t.y),
    };
    format!("{day} {:02}:{:02}", t.h, t.mi)
}

/// "1:05", "1:02:09".
pub fn length(secs: u32) -> String {
    if secs >= 3600 { format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60) } else { format!("{}:{:02}", secs / 60, secs % 60) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-snap-test-hist-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("captures")).unwrap();
        d
    }

    fn item(dir: &Path, name: &str, size: u64, saved: bool) -> Item {
        let file = dir.join(if saved { "." } else { "captures" }).join(name);
        std::fs::write(&file, b"x").unwrap();
        Item { file, size, saved, at: "2026-12-03 04:05:06".into(), title: "Réunion - Notes".into(), app: "notes".into(), ..Default::default() }
    }

    #[test]
    fn list_and_limit() {
        let d = folder("limit");
        let mut h = History::load(&d);
        let mb = 1 << 20;
        let ids: Vec<u64> =
            [("a.png", false), ("b.png", true), ("c.png", false), ("d.png", false)].iter().map(|(n, s)| h.add(item(&d, n, 80 * mb, *s))).collect();
        assert_eq!(ids, [1, 2, 3, 4]);
        assert_eq!(h.items[0].id, 4, "the newest first");
        assert_eq!(h.weight(), 240 * mb, "what is saved elsewhere does not count");
        assert!(h.over(0).is_empty() && h.over(500).is_empty());
        assert_eq!(h.over(200), [1]);
        assert_eq!(h.trim(10), 2, "all but the newest and the saved one");
        assert_eq!(h.items.iter().map(|i| i.id).collect::<Vec<_>>(), [4, 2]);
        assert!(!d.join("captures").join("a.png").exists() && d.join("b.png").exists());
        assert!(h.save());
        assert_eq!(History::load(&d).items, h.items);
        // a file deleted by hand leaves the list
        std::fs::remove_file(d.join("b.png")).unwrap();
        assert_eq!(History::load(&d).items.len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A capture deleted by hand takes its small picture with it; one whose folder does not answer (a disk unplugged)
    /// keeps both.
    #[test]
    fn nothing_is_left_of_a_capture_deleted_by_hand() {
        let d = folder("byhand");
        let mut h = History::load(&d);
        let (gone, here) = (h.add(item(&d, "gone.png", 1, false)), h.add(item(&d, "here.png", 1, false)));
        let away = h.add(Item { file: d.join("no such disk").join("away.png"), saved: true, ..Default::default() });
        for id in [gone, here, away] {
            files::write_whole(&h.thumb(id), b"x").unwrap();
        }
        assert!(h.save());
        std::fs::remove_file(d.join("captures").join("gone.png")).unwrap();
        let h = History::load(&d);
        assert_eq!(h.items.iter().map(|i| i.id).collect::<Vec<_>>(), [away, here]);
        assert_eq!([gone, here, away].map(|id| h.thumb(id).exists()), [false, true, true]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The limit deletes only in the app's own folder, even with a list edited by hand.
    #[test]
    fn the_limit_never_deletes_elsewhere() {
        let d = folder("outside");
        let mut h = History::load(&d);
        std::fs::write(d.join("mine.png"), b"x").unwrap();
        h.add(Item { file: d.join("mine.png"), size: 1 << 40, ..Default::default() });
        h.add(item(&d, "new.png", 1, false));
        h.trim(1);
        assert_eq!(h.items.len(), 1);
        assert!(d.join("mine.png").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_number_is_given_once() {
        let d = folder("numbers");
        let mut h = History::load(&d);
        h.add(item(&d, "a.png", 1, false));
        let b = h.add(item(&d, "b.png", 1, false));
        h.remove(b);
        assert_eq!(h.add(item(&d, "c.png", 1, false)), 3);
        h.remove(3);
        assert!(h.save());
        let mut h = History::load(&d);
        assert_eq!(h.add(item(&d, "d.png", 1, false)), 4, "after another start too");
        // a file of a version that did not keep it
        let old = serde_json::to_vec(&serde_json::json!({ "v": 1, "items": h.items })).unwrap();
        std::fs::write(d.join("history.json"), old).unwrap();
        let mut h = History::load(&d);
        assert_eq!((h.items.len(), h.add(item(&d, "e.png", 1, false))), (2, 5));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Past the longest list, the app's own copies go with their line; no file of the person does.
    #[test]
    fn a_full_list_leaves_nothing_behind() {
        let d = folder("full");
        let mut h = History::load(&d);
        let own = item(&d, "own.png", 1, false);
        let saved = item(&d, "saved.png", 1, true);
        std::fs::write(d.join("mine.png"), b"x").unwrap();
        let mine = Item { file: d.join("mine.png"), ..Default::default() };
        let files = [own.file.clone(), saved.file.clone(), mine.file.clone()];
        for i in [own, saved, mine] {
            h.add(i);
        }
        for _ in 0..MAX - 3 {
            h.add(Item { saved: true, ..Default::default() });
        }
        assert!(h.items.len() == MAX && files.iter().all(|f| f.exists()));
        for _ in 0..3 {
            h.add(Item { saved: true, ..Default::default() });
        }
        assert_eq!((h.items.len(), files.map(|f| f.exists())), (MAX, [false, true, true]));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn search_by_title_and_date() {
        let d = folder("find");
        let mut h = History::load(&d);
        h.add(item(&d, "Plume Snap 1.png", 1, false));
        for (q, found) in [("", 1), ("reunion", 1), ("RÉUNION notes", 1), ("2026-12", 1), ("decembre 2026", 1), ("janvier", 0), ("reunion xyz", 0)] {
            assert_eq!(h.find(q, Lang::Fr).len(), found, "{q}");
        }
        assert_eq!(h.find("december", Lang::En).len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_damaged_list_is_kept_aside() {
        let d = folder("bad");
        std::fs::write(d.join("history.json"), b"{\"v\":1,\"items\":[{").unwrap();
        let h = History::load(&d);
        assert!(h.items.is_empty() && h.save());
        assert!(d.join("history.json.bad").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn days_and_lengths() {
        assert_eq!(days(When { y: 1970, mo: 1, d: 1, ..Default::default() }), 0);
        assert_eq!(days(When { y: 2024, mo: 3, d: 1, ..Default::default() }) - days(When { y: 2024, mo: 2, d: 28, ..Default::default() }), 2);
        assert_eq!((length(65).as_str(), length(3729).as_str(), length(4).as_str()), ("1:05", "1:02:09", "0:04"));
    }
}
