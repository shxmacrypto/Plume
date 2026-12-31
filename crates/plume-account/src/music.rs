//! The library of Plume Music in the account. The app shows its library as a `View`; `round` compares it with how it was
//! after the last time (`Base`) and with everything known (`Doc`), writes what the person did here since, and answers what
//! has to change in the library. A removal is only what the person did here, never "it is not here".

use crate::{
    merge::{Clock, Doc, Fields, Rec},
    order, random, text,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Info {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Milliseconds.
    pub ms: u64,
    pub year: u32,
    pub no: u32,
    pub explicit: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Song {
    pub info: Info,
    /// The YouTube video of a song named by its tags.
    pub yt: Option<String>,
    pub cover: Option<String>,
    pub liked: bool,
    /// Seconds since 1970.
    pub added: u64,
    /// A file of it is on this device.
    pub here: bool,
    /// A file of it is on another device.
    pub away: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct List {
    /// 16 hexadecimal digits.
    pub id: String,
    pub name: String,
    pub desc: String,
    pub cover: Option<String>,
    pub source: Option<String>,
    pub created: u64,
    pub pinned: bool,
    /// The rules of a smart playlist (then no items).
    pub smart: Option<Value>,
    /// Names of songs.
    pub items: Vec<String>,
}

/// The library as the account sees it: only the songs that are in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    pub songs: BTreeMap<String, Song>,
    pub lists: Vec<List>,
}

/// The library as it was after the last round, and which records its playlists showed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Base {
    pub view: View,
    pub keys: BTreeMap<String, Vec<String>>,
}

/// What the app does to its library, in this order.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// This playlist has this other id from now on.
    ListId(String, String),
    Add(String, Song),
    Liked(String, bool),
    Added(String, u64),
    Away(String, bool),
    Info(String, Info),
    /// The video of a song that was not found here yet.
    Found(String, String),
    /// A playlist, new or as it is now.
    List(List),
    ListGone(String),
    /// Every playlist, in order.
    Order(Vec<String>),
}

/// The flag "a device has the file" of no device in particular.
const NOBODY: &str = "f00000000";

pub struct Round {
    pub changes: Vec<Change>,
    pub base: Base,
    /// The records written here: what to send.
    pub wrote: Vec<Rec>,
}

pub fn video(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A name of ours: what comes from outside may reach an address or a program.
pub fn good_name(n: &str) -> bool {
    if n.chars().any(|c| c.is_control() && c != '\u{1f}') {
        return false;
    }
    match n.split_at_checked(2) {
        Some(("y:", id)) => video(id),
        Some(("s:", u)) => {
            u.len() <= 500
                && u.bytes().all(|b| b.is_ascii_graphic() && !b"\"'`<>\\^{|}".contains(&b))
                && ["https://soundcloud.com/", "https://m.soundcloud.com/", "https://on.soundcloud.com/"].iter().any(|h| u.starts_with(h) && u.len() > h.len())
        }
        Some(("m:", t)) => t.split('\u{1f}').count() == 3,
        _ => false,
    }
}

/// Covers are only loaded from the places the services keep theirs.
pub fn good_cover(u: &str) -> bool {
    const HOSTS: [&str; 10] = [
        "ytimg.com",
        "googleusercontent.com",
        "ggpht.com",
        "sndcdn.com",
        "scdn.co",
        "spotifycdn.com",
        "mzstatic.com",
        "dzcdn.net",
        "coverartarchive.org",
        "archive.org",
    ];
    let Some(host) = u.strip_prefix("https://").and_then(|r| r.split('/').next()) else { return false };
    u.len() <= 600 && u.bytes().all(|b| b.is_ascii_graphic()) && HOSTS.iter().any(|h| host == *h || host.strip_suffix(h).is_some_and(|x| x.ends_with('.')))
}

fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(500).collect()
}

fn link(u: &str) -> bool {
    u.starts_with("https://") && u.len() <= 600 && u.bytes().all(|b| b.is_ascii_graphic())
}

fn list_id(s: &str) -> bool {
    s.len() == 16 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn is(f: Option<&Fields>, name: &str) -> bool {
    f.and_then(|f| f.get(name)).is_some_and(|r| r.1 == Value::Bool(true))
}

fn str_of<'a>(f: &'a Fields, name: &str) -> Option<&'a str> {
    f.get(name)?.1.as_str()
}

fn num_of(f: &Fields, name: &str) -> u64 {
    // (a date far away would break a calendar: the year 9999 at most)
    f.get(name).and_then(|r| r.1.as_u64()).filter(|n| *n < 253_402_300_800).unwrap_or(0)
}

fn info_value(i: &Info) -> Value {
    json!([clean(&i.title), clean(&i.artist), clean(&i.album), i.ms, i.year, i.no, i.explicit as u8])
}

fn info_of(f: &Fields) -> Option<Info> {
    let v = &f.get("i")?.1;
    let s = |i: usize| v.get(i).and_then(Value::as_str).map(clean).unwrap_or_default();
    let n = |i: usize, most: u64| v.get(i).and_then(Value::as_u64).filter(|n| *n <= most).unwrap_or(0);
    let i = Info { title: s(0), artist: s(1), album: s(2), ms: n(3, 1 << 40), year: n(4, 9999) as u32, no: n(5, 9999) as u32, explicit: n(6, 1) == 1 };
    (!i.title.is_empty()).then_some(i)
}

/// The songs of `y:` that are one with a song named by its tags.
struct Alias(HashMap<String, String>);

impl Alias {
    fn of(doc: &Doc) -> Alias {
        let mut a: HashMap<String, String> = HashMap::new();
        for (n, f) in doc.all("song").filter(|(n, _)| n.starts_with("m:") && good_name(n)) {
            if let Some(v) = str_of(f, "y").filter(|v| video(v)) {
                let at = a.entry(format!("y:{v}")).or_insert_with(|| n.clone());
                if n < at {
                    at.clone_from(n);
                }
            }
        }
        Alias(a)
    }

    fn real<'a>(&'a self, n: &'a str) -> &'a str {
        self.0.get(n).map_or(n, String::as_str)
    }
}

/// The records of one song: the one it is written on, and that of its video.
fn group(doc: &Doc, alias: &Alias, c: &str) -> Vec<String> {
    let mut v = vec![c.to_string()];
    if let Some(y) = doc.field("song", c, "y").and_then(Value::as_str).map(|y| format!("y:{y}"))
        && alias.real(&y) == c
        && doc.get("song", &y).is_some()
    {
        v.push(y);
    }
    v
}

struct Pen<'a> {
    doc: &'a mut Doc,
    wrote: Doc,
    at: u64,
}

impl Pen<'_> {
    fn set(&mut self, k: &str, n: &str, f: &str, v: Value) {
        if self.doc.field(k, n, f) == Some(&v) {
            return;
        }
        let r = Rec { k: k.into(), n: n.into(), f: [(f.to_string(), (self.at, v))].into() };
        self.wrote.take(r.clone());
        self.doc.take(r);
    }
}

/// The songs of a view, by the name they are written on.
fn by_real<'a>(v: &'a View, alias: &'a Alias) -> BTreeMap<&'a str, Vec<(&'a String, &'a Song)>> {
    let mut m: BTreeMap<&str, Vec<_>> = BTreeMap::new();
    for (n, s) in v.songs.iter().filter(|(n, _)| good_name(n)) {
        m.entry(alias.real(n)).or_default().push((n, s));
    }
    // (the one with a file first: it speaks for the others)
    m.values_mut().for_each(|x| x.sort_by_key(|(_, s)| !s.here));
    m
}

/// Which of these places (in the old order) did not move: the longest run that still goes up.
fn still(old: &[Option<usize>]) -> HashSet<usize> {
    let (mut tails, mut back): (Vec<usize>, Vec<Option<usize>>) = (Vec::new(), vec![None; old.len()]);
    for (i, o) in old.iter().enumerate() {
        let Some(o) = o else { continue };
        let at = tails.partition_point(|t| old[*t].is_some_and(|x| x < *o));
        back[i] = at.checked_sub(1).map(|p| tails[p]);
        if at == tails.len() { tails.push(i) } else { tails[at] = i }
    }
    let mut out = HashSet::new();
    let mut at = tails.last().copied();
    while let Some(i) = at {
        out.insert(i);
        at = back[i];
    }
    out
}

/// Order keys for the records of `seq` (kind `k`) that are new or were moved since `old`; the others keep theirs.
/// `living`: the records shown now.
fn place(pen: &mut Pen, k: &str, seq: &[String], old: &[String], living: &[String]) {
    let was: HashMap<&String, usize> = old.iter().enumerate().map(|(i, n)| (n, i)).collect();
    let key = |pen: &Pen, n: &str| pen.doc.field(k, n, "o").and_then(Value::as_str).filter(|o| order::good(o)).map(String::from);
    let places: Vec<Option<usize>> = seq.iter().map(|n| was.get(n).copied().filter(|_| key(pen, n).is_some())).collect();
    let keep = still(&places);
    let moving: HashSet<&String> = seq.iter().enumerate().filter(|(i, _)| !keep.contains(i)).map(|(_, n)| n).collect();
    let mut taken: BTreeSet<String> = living.iter().filter(|n| !moving.contains(n)).filter_map(|n| key(pen, n)).collect();
    let mut long = false;
    let mut i = 0;
    while i < seq.len() {
        if keep.contains(&i) {
            i += 1;
            continue;
        }
        let end = (i..seq.len()).find(|j| keep.contains(j)).unwrap_or(seq.len());
        let a = i.checked_sub(1).and_then(|p| key(pen, &seq[p])).unwrap_or_default();
        let b = taken.range::<String, _>((std::ops::Bound::Excluded(&a), std::ops::Bound::Unbounded)).next().cloned();
        for (n, o) in seq[i..end].iter().zip(order::run(&a, b.as_deref(), end - i, random())) {
            long |= o.len() > 100;
            taken.insert(o.clone());
            pen.set(k, n, "o", json!(o));
        }
        i = end;
    }
    if long {
        // (thousands of songs put at one place, one by one: new keys for all)
        let mut all: Vec<String> = living.iter().chain(seq).cloned().collect::<BTreeSet<_>>().into_iter().collect();
        all.sort_by_key(|n| (key(pen, n), n.clone()));
        for (n, o) in all.iter().zip(order::run("", None, all.len(), random())) {
            pen.set(k, n, "o", json!(o));
        }
    }
}

type Items = HashMap<String, Vec<String>>;

/// The records of the songs of each playlist, in order (a song this version cannot show is left out).
fn items(doc: &Doc) -> Items {
    let mut m: HashMap<&str, Vec<(&str, &String)>> = HashMap::new();
    for (n, f) in doc.all("item").filter(|(_, f)| !is(Some(f), "x")) {
        if let Some((list, song, _)) = crate::batch::item(n)
            && good_name(song)
            && doc.get("song", song).and_then(info_of).is_some()
        {
            m.entry(list).or_default().push((str_of(f, "o").unwrap_or("~"), n));
        }
    }
    m.into_iter()
        .map(|(l, mut v)| {
            v.sort_unstable();
            (l.to_string(), v.into_iter().map(|x| x.1.clone()).collect())
        })
        .collect()
}

/// The playlists that are not deleted, in order.
fn living(doc: &Doc) -> Vec<String> {
    let mut v: Vec<_> =
        doc.all("list").filter(|(n, f)| list_id(n) && !is(Some(f), "x") && f.contains_key("n")).map(|(n, f)| (str_of(f, "o").unwrap_or("~"), n)).collect();
    v.sort_unstable();
    v.into_iter().map(|x| x.1.clone()).collect()
}

fn song_of(item: &str) -> &str {
    crate::batch::item(item).map_or("", |x| x.1)
}

/// What cannot be kept in the account is not compared either.
fn tidy(v: &View) -> View {
    let mut v = v.clone();
    v.songs.retain(|n, _| good_name(n));
    for l in &mut v.lists {
        l.cover = l.cover.take().filter(|c| good_cover(c));
        l.source = l.source.take().filter(|u| link(u));
        (l.name, l.desc) = (clean(&l.name), clean(&l.desc));
        if l.smart.is_some() {
            l.items.clear();
        }
        l.items.retain(|n| v.songs.contains_key(n));
    }
    v.lists.retain(|l| list_id(&l.id));
    v
}

/// One round. `base`: None at a first sign-in, or when the library here is not the one of the last round: then both sides
/// are joined and nothing is removed. `tag`: the 8 digits of this device.
pub fn round(doc: &mut Doc, clock: &mut Clock, base: Option<&Base>, now: &View, tag: &str, now_ms: u64) -> Round {
    let (joining, empty) = (base.is_none(), Base::default());
    let base = base.unwrap_or(&empty);
    let mut now = tidy(now);
    let mine = format!("f{tag}");
    let mut pen = Pen { doc, wrote: Doc::default(), at: clock.next(now_ms) };
    let mut changes = Vec::new();

    // ---- the songs: what was done here since the last time
    let mut alias = Alias::of(pen.doc);
    // (its video first: from then on both names are one song)
    for (n, s) in now.songs.iter().filter(|(n, _)| n.starts_with("m:")) {
        if let Some(v) = s.yt.as_ref().filter(|v| video(v))
            && pen.doc.field("song", n, "y").is_none()
        {
            pen.set("song", n, "y", json!(v));
            alias = Alias(std::mem::take(&mut alias.0));
            let at = alias.0.entry(format!("y:{v}")).or_insert_with(|| n.clone());
            if *n < *at {
                at.clone_from(n);
            }
        }
    }
    let (had, has) = (by_real(&base.view, &alias), by_real(&now, &alias));
    for (c, v) in &has {
        let (first, was) = (v[0].1, had.get(c));
        let any = |f: fn(&Song) -> bool, v: &[(&String, &Song)]| v.iter().any(|x| f(x.1));
        let all = group(pen.doc, &alias, c);
        if joining && !all.iter().any(|n| pen.doc.get("song", n).and_then(info_of).is_some()) && any(|s| s.away && !s.here, v) {
            // (its file was on a device of an account that is no more: nothing of this library is lost in the new one)
            pen.set("song", c, NOBODY, json!(true));
        }
        if pen.doc.get("song", c).and_then(info_of).is_none() {
            // (written once; the name a search gives it later is not a change)
            pen.set("song", c, "i", info_value(&first.info));
            if let Some(u) = first.cover.as_ref().filter(|u| !c.starts_with("y:") && good_cover(u)) {
                pen.set("song", c, "c", json!(u));
            }
        } else if let Some(w) = was.map(|w| w[0].1).filter(|w| w.here && first.here && w.info != first.info) {
            debug_assert!(w.here);
            pen.set("song", c, "i", info_value(&first.info));
        }
        let dated = all.iter().any(|n| pen.doc.field("song", n, "a").is_some());
        if first.added > 0 && (!dated || was.is_some_and(|w| w[0].1.added != first.added)) {
            pen.set("song", c, "a", json!(first.added));
        }
        let (liked, was_liked) = (any(|s| s.liked, v), was.is_some_and(|w| any(|s| s.liked, w)));
        if liked && !was_liked && !all.iter().any(|n| is(pen.doc.get("song", n), "l")) {
            pen.set("song", c, "l", json!(true));
        }
        // (written by nobody else: always as it is here)
        if any(|s| s.here, v) && !all.iter().any(|n| is(pen.doc.get("song", n), &mine)) {
            pen.set("song", c, &mine, json!(true));
        }
    }
    for (c, w) in &had {
        let v = has.get(c);
        let lost = |f: fn(&Song) -> bool| w.iter().any(|x| f(x.1)) && !v.is_some_and(|v| v.iter().any(|x| f(x.1)));
        for n in group(pen.doc, &alias, c) {
            for f in [lost(|s| s.liked).then_some("l"), lost(|s| s.here).then_some(mine.as_str())].into_iter().flatten() {
                if is(pen.doc.get("song", &n), f) {
                    pen.set("song", &n, f, json!(false));
                }
            }
        }
    }

    // ---- the playlists
    let mut shown = items(pen.doc);
    let mut alive = living(pen.doc);
    if joining {
        // the same playlist on both sides: the same link, or the same name
        let mut taken: HashSet<String> = now.lists.iter().map(|l| l.id.clone()).collect();
        for l in &mut now.lists {
            if pen.doc.get("list", &l.id).is_some() {
                continue;
            }
            let same = |id: &&String| {
                let Some(f) = pen.doc.get("list", id) else { return false };
                let smart = f.get("s").is_some_and(|r| !r.1.is_null());
                let link = l.source.is_some() && str_of(f, "u") == l.source.as_deref();
                !taken.contains(*id) && smart == l.smart.is_some() && (link || text::fold(str_of(f, "n").unwrap_or("")) == text::fold(&l.name))
            };
            if let Some(id) = alive.iter().find(same).cloned() {
                changes.push(Change::ListId(l.id.clone(), id.clone()));
                taken.insert(id.clone());
                l.id = id;
            }
        }
    }
    let blank_list = List::default();
    for l in &now.lists {
        let was = base.view.lists.iter().find(|b| b.id == l.id);
        let known = pen.doc.get("list", &l.id).is_some_and(|f| f.contains_key("n"));
        if let Some(b) = was.or(if known { None } else { Some(&blank_list) }) {
            let new = was.is_none();
            for (f, differs, v, blank) in [
                ("n", b.name != l.name, json!(l.name), false),
                ("d", b.desc != l.desc, json!(l.desc), l.desc.is_empty()),
                ("c", b.cover != l.cover, json!(l.cover), l.cover.is_none()),
                ("u", b.source != l.source, json!(l.source), l.source.is_none()),
                ("a", b.created != l.created, json!(l.created), l.created == 0),
                ("p", b.pinned != l.pinned, json!(l.pinned), !l.pinned),
                ("s", b.smart != l.smart, json!(l.smart), l.smart.is_none()),
            ] {
                if differs && !(new && blank) || new && f == "n" {
                    pen.set("list", &l.id, f, v);
                }
            }
        }
        if was.is_none() && is(pen.doc.get("list", &l.id), "x") {
            pen.set("list", &l.id, "x", json!(false));
        }
        if l.smart.is_some() {
            continue;
        }
        // each place of a song in it: the record it had, or a new one
        let real = |n: &str| alias.real(n).to_string();
        let there = shown.get(&l.id).cloned().unwrap_or_default();
        let old: Vec<String> = if was.is_some() { base.keys.get(&l.id).cloned().unwrap_or_default() } else { there.clone() };
        let mut free: HashMap<String, std::collections::VecDeque<String>> = HashMap::new();
        for k in &old {
            free.entry(real(song_of(k))).or_default().push_back(k.clone());
        }
        // (put here by another device meanwhile, or by this one just before it was stopped: that one, not a second copy)
        let before: HashSet<&String> = old.iter().collect();
        for k in there.iter().filter(|k| !before.contains(k)) {
            free.entry(real(song_of(k))).or_default().push_back(k.clone());
        }
        let mut used: HashSet<String> = old.iter().cloned().collect();
        let (mut seq, mut fresh) = (Vec::new(), Vec::new());
        for n in &l.items {
            let c = real(n);
            if let Some(k) = free.get_mut(&c).and_then(|q| q.pop_front()) {
                seq.push(k);
                continue;
            }
            let k = (0..).map(|i: u32| format!("{}\n{c}\n{i}", l.id)).find(|k| !used.contains(k) && pen.doc.get("item", k).is_none_or(|f| is(Some(f), "x")));
            let Some(k) = k else { continue };
            used.insert(k.clone());
            fresh.push(k.clone());
            seq.push(k);
        }
        for k in &fresh {
            if pen.doc.get("item", k).is_some() {
                pen.set("item", k, "x", json!(false));
            }
        }
        if was.is_some() {
            for k in free.values().flatten().filter(|k| before.contains(k)) {
                pen.set("item", k, "x", json!(true));
            }
            place(&mut pen, "item", &seq, &old, &there);
        } else {
            // joined: what is missing there goes at the end
            let mut whole = there.clone();
            whole.extend(fresh);
            place(&mut pen, "item", &whole, &there, &there);
        }
    }
    let ids: Vec<String> = now.lists.iter().map(|l| l.id.clone()).collect();
    for b in base.view.lists.iter().filter(|b| !ids.contains(&b.id)) {
        pen.set("list", &b.id, "x", json!(true));
    }
    if joining {
        let mut all = alive.clone();
        all.extend(ids.iter().filter(|i| !alive.contains(i)).cloned());
        place(&mut pen, "list", &all, &alive, &alive);
    } else {
        let old: Vec<String> = base.view.lists.iter().map(|b| b.id.clone()).collect();
        place(&mut pen, "list", &ids, &old, &alive);
    }

    // ---- everything known: what it says of this library
    let doc = &*pen.doc;
    let alias = Alias::of(doc);
    shown = items(doc);
    alive = living(doc);
    let has = by_real(&now, &alias);
    let smart = |id: &str| doc.field("list", id, "s").filter(|s| s.is_array()).cloned();
    let listed: HashSet<&str> = alive.iter().filter(|l| smart(l).is_none()).flat_map(|l| shown.get(l)).flatten().map(|k| alias.real(song_of(k))).collect();
    let mut infos: Vec<(String, Info)> = Vec::new();
    for c in doc.all("song").map(|(n, _)| alias.real(n)).filter(|n| good_name(n)).collect::<BTreeSet<&str>>() {
        let all = group(doc, &alias, c);
        let rec = |f: &str| all.iter().any(|n| is(doc.get("song", n), f));
        let Some(info) = all.iter().find_map(|n| info_of(doc.get("song", n)?)) else { continue };
        let liked = rec("l");
        // (this device's own flag counts when the file is not here any more: its library was lost, or an older copy came back)
        let here = has.get(c).is_some_and(|v| v.iter().any(|(_, s)| s.here));
        let away = all
            .iter()
            .filter_map(|n| doc.get("song", n))
            .flatten()
            .any(|(f, r)| f.len() == 9 && f.starts_with('f') && !(here && *f == mine) && r.1 == Value::Bool(true));
        let added = all.iter().map(|n| doc.get("song", n).map_or(0, |f| num_of(f, "a"))).find(|a| *a > 0).unwrap_or(0);
        let yt = doc.field("song", c, "y").and_then(Value::as_str).filter(|v| video(v)).map(String::from);
        let Some(v) = has.get(c) else {
            if liked || away || listed.contains(c) {
                let cover = doc.field("song", c, "c").and_then(Value::as_str).filter(|u| good_cover(u)).map(String::from);
                infos.push((c.into(), info.clone()));
                changes.push(Change::Add(c.into(), Song { info, yt, cover, liked, added, here: false, away }));
            }
            continue;
        };
        for (n, s) in v {
            if s.liked != liked {
                changes.push(Change::Liked(n.to_string(), liked));
            }
            if s.away != away {
                changes.push(Change::Away(n.to_string(), away));
            }
            if added > 0 && s.added != added {
                changes.push(Change::Added(n.to_string(), added));
            }
            if !s.here {
                if base.view.songs.get(*n).is_some_and(|b| !b.here && b.info != info) {
                    changes.push(Change::Info(n.to_string(), info.clone()));
                }
                if let Some(y) = yt.as_ref().filter(|_| s.yt.is_none() && n.starts_with("m:")) {
                    changes.push(Change::Found(n.to_string(), y.clone()));
                }
                infos.push((n.to_string(), info.clone()));
            }
        }
    }
    let mut keys = BTreeMap::new();
    for id in &alive {
        let Some(f) = doc.get("list", id) else { continue };
        let smart = smart(id);
        let ks = if smart.is_some() { Vec::new() } else { shown.remove(id).unwrap_or_default() };
        let here = now.lists.iter().find(|l| l.id == *id);
        let mut l = List {
            id: id.clone(),
            name: clean(str_of(f, "n").unwrap_or("")),
            desc: clean(str_of(f, "d").unwrap_or("")),
            cover: str_of(f, "c").filter(|u| good_cover(u)).map(String::from),
            source: str_of(f, "u").filter(|u| link(u)).map(String::from),
            created: num_of(f, "a"),
            pinned: is(Some(f), "p"),
            smart,
            items: ks.iter().map(|k| alias.real(song_of(k)).to_string()).collect(),
        };
        // (each song under the name this library has for it)
        let same = here.is_some_and(|h| h.items.iter().map(|n| alias.real(n)).eq(l.items.iter().map(String::as_str)));
        if let Some(h) = here.filter(|_| same) {
            l.items.clone_from(&h.items);
        } else {
            for n in &mut l.items {
                if let Some(v) = has.get(n.as_str()) {
                    n.clone_from(v[0].0);
                }
            }
        }
        if here != Some(&l) {
            changes.push(Change::List(l));
        }
        keys.insert(id.clone(), ks);
    }
    changes.extend(now.lists.iter().filter(|l| !alive.contains(&l.id)).map(|l| Change::ListGone(l.id.clone())));
    let mut after: Vec<&String> = now.lists.iter().map(|l| &l.id).filter(|i| alive.contains(i)).collect();
    after.extend(alive.iter().filter(|i| !ids.contains(i)));
    if after != alive.iter().collect::<Vec<_>>() {
        changes.push(Change::Order(alive.clone()));
    }

    let mut view = now;
    view.apply(&changes);
    for (n, i) in infos {
        if let Some(s) = view.songs.get_mut(&n).filter(|s| !s.here) {
            s.info = i;
        }
    }
    let wrote = pen.wrote.records();
    Round { changes, base: Base { view, keys }, wrote }
}

impl View {
    /// The songs of the playlists.
    fn listed(&self) -> HashSet<String> {
        self.lists.iter().flat_map(|l| l.items.iter().cloned()).collect()
    }

    pub fn apply(&mut self, changes: &[Change]) {
        for c in changes {
            match c {
                Change::ListId(old, new) => self.lists.iter_mut().filter(|l| l.id == *old).for_each(|l| l.id.clone_from(new)),
                Change::Add(n, s) => {
                    self.songs.insert(n.clone(), s.clone());
                }
                Change::Liked(n, on) => self.song(n, |s| s.liked = *on),
                Change::Added(n, at) => self.song(n, |s| s.added = *at),
                Change::Away(n, on) => self.song(n, |s| s.away = *on),
                Change::Info(n, i) => self.song(n, |s| s.info = i.clone()),
                Change::Found(n, y) => self.song(n, |s| s.yt = Some(y.clone())),
                Change::List(l) => match self.lists.iter_mut().find(|x| x.id == l.id) {
                    Some(x) => *x = l.clone(),
                    None => self.lists.push(l.clone()),
                },
                Change::ListGone(id) => self.lists.retain(|l| l.id != *id),
                Change::Order(ids) => self.lists.sort_by_key(|l| ids.iter().position(|i| *i == l.id)),
            }
        }
        self.settle();
    }

    fn song(&mut self, n: &str, f: impl FnOnce(&mut Song)) {
        if let Some(s) = self.songs.get_mut(n) {
            f(s);
        }
    }

    /// Only the songs that are in the library.
    pub fn settle(&mut self) {
        let listed = self.listed();
        self.songs.retain(|n, s| s.liked || s.here || s.away || listed.contains(n));
    }
}

impl Base {
    /// The library became `real`: what could not be done there (a song it cannot hold) is not known as being there, so
    /// that its absence is never read as a removal.
    pub fn meet(&mut self, real: &View) {
        self.view.songs.retain(|n, _| real.songs.contains_key(n));
        let lists: HashMap<&String, &List> = real.lists.iter().map(|l| (&l.id, l)).collect();
        self.view.lists.retain(|l| lists.contains_key(&l.id));
        self.keys.retain(|id, _| lists.contains_key(id));
        for l in &mut self.view.lists {
            let mut left: HashMap<&String, usize> = HashMap::new();
            lists[&l.id].items.iter().for_each(|n| *left.entry(n).or_default() += 1);
            let stay: Vec<bool> = l.items.iter().map(|n| left.get_mut(n).filter(|c| **c > 0).map(|c| *c -= 1).is_some()).collect();
            let mut i = stay.iter();
            l.items.retain(|_| *i.next().unwrap_or(&false));
            if let Some(k) = self.keys.get_mut(&l.id) {
                let mut i = stay.iter();
                k.retain(|_| *i.next().unwrap_or(&false));
            }
        }
    }
}

/// A song heard.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    /// When it began (seconds since 1970).
    pub at: u64,
    pub secs: u32,
    pub name: String,
    pub title: String,
    pub artist: String,
}

/// Songs heard in one record.
const PART: usize = 150;
/// Songs heard that a device shares: the last year, and no more than this.
const SHARED: usize = 12_000;
const YEAR: u64 = 366 * 86_400;

/// "20261229" of a number of days since 1970.
fn day(days: u64) -> String {
    let z = days as i64 + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}{m:02}{d:02}", yoe + era * 400 + (m <= 2) as i64)
}

/// What was listened to on this device (`mine`: oldest first; None: the person does not share it, or not any more).
/// Songs that came from the other devices are left out.
pub fn plays(doc: &mut Doc, clock: &mut Clock, mine: Option<&[Heard]>, tag: &str, now_ms: u64) -> Vec<Rec> {
    let start = format!("{tag}\n");
    let mut want: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    if let Some(mine) = mine {
        let theirs: HashSet<(u64, String)> = heard_elsewhere(doc, tag).into_iter().map(|h| (h.at, h.name)).collect();
        let since = (now_ms / 1000).saturating_sub(YEAR);
        let own: Vec<&Heard> = mine.iter().filter(|h| h.at >= since && good_name(&h.name) && !theirs.contains(&(h.at, h.name.clone()))).collect();
        let mut n: HashMap<u64, usize> = HashMap::new();
        for h in &own[own.len().saturating_sub(SHARED)..] {
            let i = n.entry(h.at / 86_400).or_default();
            let name = format!("{start}{}\n{}", day(h.at / 86_400), *i / PART);
            *i += 1;
            want.entry(name).or_default().push(json!([h.at, h.secs, h.name, clean(&h.title), clean(&h.artist)]));
        }
    }
    let old: Vec<String> = doc
        .all("plays")
        .filter(|(n, f)| n.starts_with(&start) && f.get("p").is_some_and(|r| !r.1.is_null()) && !want.contains_key(*n))
        .map(|(n, _)| n.clone())
        .collect();
    let mut pen = Pen { doc, wrote: Doc::default(), at: clock.next(now_ms) };
    for (n, v) in want {
        pen.set("plays", &n, "p", Value::Array(v));
    }
    for n in old {
        pen.set("plays", &n, "p", Value::Null);
    }
    pen.wrote.records()
}

/// What was listened to on the other devices, oldest first.
pub fn heard_elsewhere(doc: &Doc, tag: &str) -> Vec<Heard> {
    let start = format!("{tag}\n");
    let mut v: Vec<Heard> = doc
        .all("plays")
        .filter(|(n, _)| !n.starts_with(&start))
        .filter_map(|(_, f)| f.get("p")?.1.as_array())
        .flatten()
        .filter_map(|p| {
            let h = Heard {
                at: p[0].as_u64()?,
                secs: u32::try_from(p[1].as_u64()?).ok().filter(|s| *s <= 86_400)?,
                name: p[2].as_str()?.into(),
                title: clean(p[3].as_str()?),
                artist: clean(p[4].as_str()?),
            };
            ((1_000_000_000..253_402_300_800).contains(&h.at) && good_name(&h.name)).then_some(h)
        })
        .collect();
    v.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.name.cmp(&b.name)));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days() {
        assert_eq!((day(0), day(11_016), day(20_816)), ("19700101".into(), "20000229".into(), "20261229".into()));
    }
}
