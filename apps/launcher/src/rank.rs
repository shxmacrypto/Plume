//! What a result is, how well it matches what is typed, and what was picked before (frecency: often and lately
//! picked results come first, and a query remembers the result picked for it). Pure logic, tested below.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum Kind {
    App,
    File,
    Folder,
    Setting,
    Calc,
    Web,
    /// A window open now (`open_windows`), a command of Windows (`commands`): never written in the history.
    Window,
    Command,
}

/// One line of the results.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Item {
    pub kind: Kind,
    pub title: String,
    /// The line under the title: a folder, a description.
    pub sub: String,
    /// What Enter opens: a shortcut or file path, "shell:AppsFolder\…", an "ms-settings:" address, the value to copy
    /// (calculator), the search address (web), a window's number, a command's name.
    pub target: String,
    /// What the shell draws the icon of (a path or a shell parsing name); empty: one of Plume's own icons.
    pub icon: String,
}

impl Item {
    /// The key of a result in the history.
    pub fn key(&self) -> String {
        format!("{:?}:{}", self.kind, self.target.to_lowercase())
    }
    /// Remembered in the history? (A calculation or a web search is not a place to come back to; "Restart" must not wait
    /// under Enter in the empty box.)
    pub fn remembered(&self) -> bool {
        !matches!(self.kind, Kind::Calc | Kind::Web | Kind::Window | Kind::Command)
    }
}

/// Lower case, no accents: how names and queries are compared (the same folding as Plume FEx's search).
pub fn fold(s: &str) -> String {
    String::from_utf8_lossy(&fex_core::query::plain(s)).into_owned()
}

fn words(name: &str) -> Vec<&str> {
    name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect()
}

/// How well `name` matches `q` (both folded). None: not at all. Higher is better (up to 1000).
pub fn score(q: &str, name: &str) -> Option<i32> {
    let q = q.trim();
    if q.is_empty() {
        return Some(0);
    }
    if name.is_empty() {
        return None;
    }
    let extra = (name.chars().count() as i32 - q.chars().count() as i32).clamp(0, 60);
    if name == q {
        return Some(1000);
    }
    if name.starts_with(q) {
        return Some(900 - extra);
    }
    let ws = words(name);
    let qs = words(q);
    // a word of the name starts with what is typed: "code" → "Visual Studio Code"
    if let Some(i) = ws.iter().position(|w| w.starts_with(q)) {
        return Some(820 - i as i32 * 6 - extra / 2);
    }
    // several words typed, each starting a word of the name, in any order: "studio vis"
    if qs.len() > 1 && qs.iter().all(|q| ws.iter().any(|w| w.starts_with(q))) {
        return Some(780 - extra / 2);
    }
    // initials: "vsc" → "Visual Studio Code"
    let initials: String = ws.iter().filter_map(|w| w.chars().next()).collect();
    if q.chars().count() >= 2 && !q.contains(' ') && initials.starts_with(q) {
        return Some(720 - (initials.len() as i32 - q.len() as i32).clamp(0, 20));
    }
    if let Some(pos) = name.find(q) {
        return Some(600 - (pos as i32).min(80) - extra / 3);
    }
    if qs.len() > 1 && qs.iter().all(|q| name.contains(q)) {
        return Some(520 - extra / 3);
    }
    // the letters, in order, close together, from the start of a word: "ntpd" → "notepad"
    let qc: Vec<char> = q.chars().filter(|c| !c.is_whitespace()).collect();
    if qc.len() < 3 {
        return None;
    }
    let nc: Vec<char> = name.chars().collect();
    let mut best = None;
    for start in 0..nc.len() {
        if nc[start] != qc[0] || (start > 0 && nc[start - 1].is_alphanumeric()) {
            continue;
        }
        let (mut i, mut last, mut runs) = (1usize, start, 0i32);
        for (k, c) in nc.iter().enumerate().skip(start + 1) {
            if i == qc.len() {
                break;
            }
            if *c == qc[i] {
                if last + 1 == k {
                    runs += 1;
                }
                last = k;
                i += 1;
            }
        }
        let span = last - start + 1;
        if i < qc.len() || span > qc.len() * 2 {
            continue;
        }
        best = best.max(Some(300 + runs * 12 - (span - qc.len()) as i32 * 4 - (start as i32).min(40)));
    }
    best
}

/// The letters of `title` (one flag for each of its characters) that made it match `q` (folded), by the same rules as
/// `score`: what is typed in one piece, else the start of each word, else the initials, else letter after letter.
pub fn marks(q: &str, title: &str) -> Vec<bool> {
    let q = q.trim();
    let mut on = vec![false; title.chars().count()];
    // the folded letters, and the character of the title each comes from
    let fc: Vec<(char, usize)> = title.chars().enumerate().flat_map(|(i, c)| fold(&c.to_string()).chars().map(|f| (f, i)).collect::<Vec<_>>()).collect();
    let starts: Vec<usize> = (0..fc.len()).filter(|&k| fc[k].0.is_alphanumeric() && (k == 0 || !fc[k - 1].0.is_alphanumeric())).collect();
    let at = |k: usize, w: &[char]| fc.len() >= k + w.len() && w.iter().zip(&fc[k..]).all(|(a, b)| *a == b.0);
    let mut light = |k: usize, n: usize| fc[k..k + n].iter().for_each(|f| on[f.1] = true);
    let whole: Vec<char> = q.chars().collect();
    if whole.is_empty() {
        return on;
    }
    if let Some(k) = starts.iter().copied().find(|&k| at(k, &whole)) {
        light(k, whole.len());
        return on;
    }
    let ws: Vec<Vec<char>> = words(q).into_iter().map(|w| w.chars().collect()).collect();
    if ws.len() > 1 && ws.iter().all(|w| starts.iter().any(|&k| at(k, w))) {
        for w in &ws {
            if let Some(k) = starts.iter().copied().find(|&k| at(k, w)) {
                light(k, w.len());
            }
        }
        return on;
    }
    if whole.len() >= 2 && starts.len() >= whole.len() && whole.iter().zip(&starts).all(|(c, &k)| fc[k].0 == *c) {
        starts[..whole.len()].iter().for_each(|&k| light(k, 1));
        return on;
    }
    if let Some(k) = (0..fc.len()).find(|&k| at(k, &whole)) {
        light(k, whole.len());
        return on;
    }
    if ws.len() > 1 {
        for w in &ws {
            if let Some(k) = (0..fc.len()).find(|&k| at(k, w)) {
                light(k, w.len());
            }
        }
        return on;
    }
    // letter after letter, from the first word they all fit in
    for &s in &starts {
        let mut found = vec![];
        for (k, f) in fc.iter().enumerate().skip(s) {
            if found.len() < whole.len() && f.0 == whole[found.len()] {
                found.push(k);
            }
        }
        if found.len() == whole.len() && found[0] == s && found[found.len() - 1] - s < whole.len() * 2 {
            found.into_iter().for_each(|k| light(k, 1));
            break;
        }
    }
    on
}

/// A little preference between kinds when two results match as well.
pub fn kind_bonus(k: Kind) -> i32 {
    match k {
        Kind::App => 60,
        // (the app itself first when only its name is typed)
        Kind::Window => 40,
        Kind::Setting | Kind::Command => 10,
        Kind::Folder => -10,
        Kind::File => -30,
        Kind::Calc | Kind::Web => 0,
    }
}

// ───────────────────────── history ─────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Pick {
    pub count: u32,
    /// Seconds since 1970.
    pub last: u64,
    /// Kept at the top of the empty box, since this moment (0: not).
    #[serde(default)]
    pub pinned: u64,
    pub item: Item,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct History {
    pub picks: HashMap<String, Pick>,
    /// The result picked for a query (folded), the last time it was typed.
    pub queries: HashMap<String, String>,
    /// The short names the person gave, folded.
    pub names: BTreeMap<String, Named>,
}

/// A result with a short name of the person's own: "vs" for Visual Studio Code.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Named {
    /// As it was typed.
    pub name: String,
    pub item: Item,
}

const MAX_PICKS: usize = 400;
const MAX_QUERIES: usize = 600;
/// The longest short name.
const MAX_NAME: usize = 40;

impl History {
    /// How often and how lately a result was picked (0: never).
    pub fn frecency(&self, key: &str, now: u64) -> f32 {
        let Some(p) = self.picks.get(key) else { return 0.0 };
        let days = now.saturating_sub(p.last) / 86_400;
        let weight = match days {
            0 => 1.0,
            1..=3 => 0.8,
            4..=13 => 0.6,
            14..=30 => 0.4,
            31..=90 => 0.2,
            _ => 0.1,
        };
        p.count.min(40) as f32 * weight
    }

    /// What the history adds to a result's score for the query `q` (folded).
    pub fn boost(&self, q: &str, key: &str, now: u64) -> i32 {
        let mut b = (self.frecency(key, now) * 18.0).min(320.0) as i32;
        let q = q.trim();
        if !q.is_empty() {
            if self.queries.get(q).is_some_and(|k| k == key) {
                b += 450;
            } else if q.len() >= 2 && self.queries.iter().any(|(typed, k)| k == key && typed.starts_with(q)) {
                b += 180;
            }
        }
        b
    }

    /// The result was opened after typing `q`.
    pub fn record(&mut self, q: &str, item: &Item, now: u64) {
        if !item.remembered() {
            return;
        }
        let key = item.key();
        let p = self.picks.entry(key.clone()).or_insert(Pick { count: 0, last: now, pinned: 0, item: item.clone() });
        p.count = p.count.saturating_add(1);
        p.last = now;
        p.item = item.clone();
        let q = fold(q.trim());
        if !q.is_empty() {
            self.queries.insert(q, key);
        }
        if self.picks.len() > MAX_PICKS {
            // the weakest leave first
            let mut keys: Vec<(f32, u64, String)> =
                self.picks.iter().filter(|(_, p)| p.pinned == 0).map(|(k, p)| (self.frecency(k, now), p.last, k.clone())).collect();
            keys.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            for (_, _, k) in keys.into_iter().take(self.picks.len() - MAX_PICKS) {
                self.picks.remove(&k);
            }
            self.queries.retain(|_, k| self.picks.contains_key(k));
        }
        if self.queries.len() > MAX_QUERIES {
            let picks = &self.picks;
            let mut qs: Vec<(u64, String)> = self.queries.iter().map(|(q, k)| (picks.get(k).map_or(0, |p| p.last), q.clone())).collect();
            qs.sort();
            for (_, q) in qs.into_iter().take(self.queries.len() - MAX_QUERIES) {
                self.queries.remove(&q);
            }
        }
    }

    /// The result known as `old` (its key) is `item` from now on, with what was learnt of it.
    pub fn rename(&mut self, old: &str, item: &Item) {
        let Some(was) = self.picks.remove(old) else { return };
        let key = item.key();
        let p = self.picks.entry(key.clone()).or_insert(Pick { count: 0, last: was.last, pinned: 0, item: item.clone() });
        p.count = p.count.saturating_add(was.count);
        p.last = p.last.max(was.last);
        p.pinned = p.pinned.max(was.pinned);
        for k in self.queries.values_mut().filter(|k| *k == old) {
            *k = key.clone();
        }
        for n in self.names.values_mut().filter(|n| n.item.key() == old) {
            n.item = item.clone();
        }
    }

    /// No longer among the recent picks. Its short name stays: it was given.
    pub fn forget(&mut self, key: &str) {
        self.picks.remove(key);
        self.queries.retain(|_, k| k != key);
    }

    /// Forgets a result that no longer exists, with its short name.
    pub fn gone(&mut self, key: &str) {
        self.forget(key);
        self.names.retain(|_, n| n.item.key() != key);
    }

    /// Gives a result its short name, in place of the one it had; a name given twice is the last one's. An empty one: none.
    pub fn name(&mut self, item: &Item, name: &str) {
        let key = item.key();
        self.names.retain(|_, n| n.item.key() != key);
        let name: String = name.trim().chars().take(MAX_NAME).collect();
        if !name.is_empty() {
            self.names.insert(fold(&name), Named { name, item: item.clone() });
        }
    }

    /// The short name of a result.
    pub fn name_of(&self, key: &str) -> Option<&str> {
        self.names.values().find(|n| n.item.key() == key).map(|n| n.name.as_str())
    }

    /// Everything known of: picked, pinned or named.
    pub fn items(&self) -> Vec<Item> {
        self.picks.values().map(|p| &p.item).chain(self.names.values().map(|n| &n.item)).cloned().collect()
    }

    /// Adds what was learnt apart, while the file could not be read.
    pub fn join(&mut self, other: History) {
        for (key, new) in other.picks {
            let p = self.picks.entry(key).or_insert(Pick { count: 0, ..new.clone() });
            p.count = p.count.saturating_add(new.count);
            p.last = p.last.max(new.last);
            p.pinned = p.pinned.max(new.pinned);
        }
        self.queries.extend(other.queries);
        self.names.extend(other.names);
    }

    pub fn is_pinned(&self, key: &str) -> bool {
        self.picks.get(key).is_some_and(|p| p.pinned > 0)
    }

    /// Keeps a result at the top of the empty box, or no longer.
    pub fn pin(&mut self, item: &Item, on: bool, now: u64) {
        let key = item.key();
        if on {
            // (one after the other, also when two are pinned in the same second)
            let at = self.picks.values().map(|p| p.pinned).max().unwrap_or(0).max(now) + 1;
            self.picks.entry(key).or_insert(Pick { count: 0, last: now, pinned: 0, item: item.clone() }).pinned = at;
        } else if let Some(p) = self.picks.get_mut(&key) {
            p.pinned = 0;
            if p.count == 0 {
                self.picks.remove(&key);
            }
        }
    }

    /// Forgets what was picked and typed. What was pinned or named stays: it was put there.
    pub fn clear(&mut self) {
        self.queries.clear();
        self.picks.retain(|_, p| p.pinned > 0);
        self.picks.values_mut().for_each(|p| p.count = 0);
    }

    /// How many results are remembered because they were picked.
    pub fn picked(&self) -> usize {
        self.picks.values().filter(|p| p.count > 0).count()
    }

    /// For the empty box: all that is pinned, in the order it was, then the results picked most often and lately (`n`
    /// lines in all, more if more are pinned). `keep`: the kinds searched now; the others take no place.
    pub fn recent(&self, n: usize, now: u64, keep: impl Fn(Kind) -> bool) -> Vec<Item> {
        let mut v: Vec<(&String, &Pick)> = self.picks.iter().filter(|(_, p)| keep(p.item.kind)).collect();
        v.sort_by(|a, b| {
            let pins = (a.1.pinned == 0).cmp(&(b.1.pinned == 0)).then(a.1.pinned.cmp(&b.1.pinned));
            pins.then(self.frecency(b.0, now).total_cmp(&self.frecency(a.0, now))).then(b.1.last.cmp(&a.1.last))
        });
        let pinned = v.iter().filter(|(_, p)| p.pinned > 0).count();
        v.into_iter().take(n.max(pinned)).map(|(_, p)| p.item.clone()).collect()
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(q: &str, name: &str) -> Option<i32> {
        score(&fold(q), &fold(name))
    }

    fn item(kind: Kind, title: &str, target: &str) -> Item {
        Item { kind, title: title.into(), sub: String::new(), target: target.into(), icon: String::new() }
    }

    /// The letters shown in colour are those that made the name match.
    #[test]
    fn letters_that_match() {
        let m = |q: &str, t: &str| t.chars().zip(marks(&fold(q), t)).map(|(c, on)| if on { c } else { '.' }).collect::<String>();
        assert_eq!(m("note", "Notepad"), "Note...");
        assert_eq!(m("code", "Visual Studio Code"), "..............Code");
        assert_eq!(m("studio vis", "Visual Studio Code"), "Vis....Studio.....");
        assert_eq!(m("vsc", "Visual Studio Code"), "V......S......C...");
        assert_eq!(m("pad", "Notepad"), "....pad");
        assert_eq!(m("ntpd", "Notepad"), "N.t.p.d");
        // accents and capitals of the name, those typed or not
        assert_eq!(m("resume", "Mon Résumé.pdf"), "....Résumé....");
        assert_eq!(m("zzz", "Notepad"), ".......");
        assert_eq!(m("", "Notepad"), ".......");
        // every name that matches has letters lit
        for (q, t) in [("budget 20", "Budget 2027.xlsx"), ("ç", "Ça va"), ("2027", "Budget 2027.xlsx"), ("k-1", "Track-1")] {
            assert!(score(&fold(q), &fold(t)).is_some() && marks(&fold(q), t).contains(&true), "{q} in {t}");
        }
    }

    #[test]
    fn match_order() {
        let exact = s("code", "code").unwrap();
        let prefix = s("note", "Notepad").unwrap();
        let word = s("code", "Visual Studio Code").unwrap();
        let initials = s("vsc", "Visual Studio Code").unwrap();
        let inside = s("pad", "Notepad").unwrap();
        let fuzzy = s("ntpd", "Notepad").unwrap();
        assert!(
            exact > prefix && prefix > word && word > initials && initials > inside && inside > fuzzy,
            "{exact} {prefix} {word} {initials} {inside} {fuzzy}"
        );
        // a shorter name wins among prefixes
        assert!(s("pho", "Photos").unwrap() > s("pho", "Photoshop Elements Organizer").unwrap());
    }

    #[test]
    fn accents_and_case() {
        assert!(s("parametres", "Paramètres").is_some());
        assert!(s("ÉCRAN", "ecran").is_some());
        assert_eq!(s("", "anything"), Some(0));
    }

    #[test]
    fn no_match() {
        assert_eq!(s("xyz", "Notepad"), None);
        assert_eq!(s("zz", "Zoom Zone"), Some(720));
        // letters in order and close together match; too far apart, they do not
        assert!(s("ntpd", "Notepad").is_some());
        assert_eq!(s("nad", "Notepad and something else entirely"), None);
        // from the start of a word only: "bud" is not in "OBS Studio", "calc" not in "Minecraft Launcher"
        assert_eq!(s("bud", "OBS Studio"), None);
        assert_eq!(s("calc", "Minecraft Launcher"), None);
        assert_eq!(s("note", "Quelles sont les nouveautés"), None);
        assert_eq!(s("ntd", "nxxxxxxxxxxxxxxxxxxxxxxtxxxxxxxxxxxxxd"), None);
    }

    #[test]
    fn several_words() {
        assert!(s("studio vis", "Visual Studio Code").is_some());
        assert!(s("visual code", "Visual Studio Code").unwrap() > s("isu tud", "Visual Studio Code").unwrap_or(0));
    }

    #[test]
    fn frecency_and_queries() {
        let mut h = History::default();
        let now = 1_000_000_000;
        let a = item(Kind::App, "Firefox", "c:\\firefox.lnk");
        let b = item(Kind::App, "File Explorer", "shell:appsfolder\\explorer");
        assert_eq!(h.boost("f", &a.key(), now), 0);
        h.record("f", &a, now);
        h.record("fi", &a, now);
        h.record("fil", &b, now);
        // picked twice beats picked once
        assert!(h.frecency(&a.key(), now) > h.frecency(&b.key(), now));
        // the query remembers its pick
        assert!(h.boost("fil", &b.key(), now) > h.boost("fil", &a.key(), now));
        // and a shorter query typed on the way finds it too
        assert!(h.boost("fi", &a.key(), now) >= 450);
        // old picks weigh less
        assert!(h.frecency(&a.key(), now + 100 * 86_400) < h.frecency(&a.key(), now));
        assert_eq!(h.recent(5, now, |_| true).first().map(|i| i.title.as_str()), Some("Firefox"));
        // calculations are not remembered
        h.record("2+2", &item(Kind::Calc, "4", "4"), now);
        assert_eq!(h.picks.len(), 2);
        h.forget(&a.key());
        assert_eq!(h.recent(5, now, |_| true).len(), 1);
        assert!(!h.queries.values().any(|k| *k == a.key()));
    }

    #[test]
    fn pinned_stay_first() {
        let mut h = History::default();
        let (a, b, c) = (item(Kind::App, "A", "a"), item(Kind::File, "B", "b"), item(Kind::Setting, "C", "c"));
        for _ in 0..5 {
            h.record("", &a, 1000);
        }
        h.pin(&c, true, 1000);
        h.pin(&b, true, 1000);
        let names = |h: &History, n| h.recent(n, 1000, |_| true).into_iter().map(|i| i.title).collect::<String>();
        assert_eq!(names(&h, 8), "CBA", "in the order they were pinned, then the picks");
        assert_eq!(names(&h, 1), "CB", "never hidden for want of room");
        assert_eq!(h.picked(), 1, "pinned is not picked");
        // clearing the history leaves them, and nothing of what was picked
        h.record("bee", &b, 1000);
        h.clear();
        assert_eq!((names(&h, 8), h.picked(), h.queries.len()), ("CB".into(), 0, 0));
        h.pin(&c, false, 1000);
        assert_eq!(h.picks.len(), 1, "nothing left of one that was only pinned");
        // a history written before there were pins
        let old = r#"{"picks":{"App:a":{"count":2,"last":9,"item":{"kind":"App","title":"A","sub":"","target":"a","icon":""}}},"queries":{}}"#;
        assert!(serde_json::from_str::<History>(old).is_ok_and(|h| h.picks.len() == 1 && !h.is_pinned("App:a")));
    }

    /// A short name belongs to one result, a result has one; it outlives the recent picks, not the result itself.
    #[test]
    fn short_names() {
        let (code, paint) = (item(Kind::App, "Visual Studio Code", "c"), item(Kind::App, "Paint", "p"));
        let mut h = History::default();
        h.name(&code, " Vé ");
        h.name(&paint, "p");
        assert_eq!((h.name_of(&code.key()), h.names.contains_key("ve")), (Some("Vé"), true));
        h.name(&code, "vs");
        assert_eq!((h.name_of(&code.key()), h.names.len()), (Some("vs"), 2));
        h.name(&paint, "VS");
        assert_eq!((h.name_of(&code.key()), h.name_of(&paint.key())), (None, Some("VS")));
        h.record("", &paint, 100);
        h.forget(&paint.key());
        h.clear();
        assert_eq!(h.name_of(&paint.key()), Some("VS"));
        // kept in the file; a file from before has none
        let back: History = serde_json::from_slice(&serde_json::to_vec(&h).unwrap()).unwrap();
        assert_eq!(back, h);
        assert!(serde_json::from_str::<History>(r#"{"picks":{},"queries":{}}"#).unwrap().names.is_empty());
        // the same app under another address, then gone
        let moved = item(Kind::App, "Paint", "elsewhere");
        h.record("", &paint, 100);
        h.rename(&paint.key(), &moved);
        assert_eq!(h.name_of(&moved.key()), Some("VS"));
        h.gone(&moved.key());
        assert_eq!((h.names.len(), h.picks.len()), (0, 0));
        h.name(&code, "  ");
        assert!(h.names.is_empty());
    }

    /// What was learnt while the file was held joins what it holds.
    #[test]
    fn two_histories_joined() {
        let (a, b) = (item(Kind::App, "A", "a"), item(Kind::App, "B", "b"));
        let (mut old, mut new) = (History::default(), History::default());
        old.record("x", &a, 100);
        old.pin(&a, true, 100);
        new.record("x", &b, 200);
        new.record("", &a, 300);
        new.name(&b, "bee");
        old.join(new);
        let p = &old.picks[&a.key()];
        assert_eq!((p.count, p.last, p.pinned > 0), (2, 300, true));
        assert_eq!((old.picks[&b.key()].count, old.queries["x"].as_str(), old.name_of(&b.key())), (1, b.key().as_str(), Some("bee")));
    }

    #[test]
    fn history_stays_small() {
        let mut h = History::default();
        for i in 0..(MAX_PICKS + 20) {
            h.record(&format!("q{i}"), &item(Kind::File, "f", &format!("c:\\f{i}")), 1000 + i as u64);
        }
        assert_eq!(h.picks.len(), MAX_PICKS);
        assert!(h.queries.len() <= MAX_PICKS);
        // the oldest left
        assert!(!h.picks.contains_key("File:c:\\f0"));
    }
}
