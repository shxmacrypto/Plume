//! Three devices, thousands of steps, away from each other for a while, a server that keeps batches: they end the same.

use plume_account::{
    client::{Fail, Part, Read, Remote},
    music::{Info, List, Song, View},
    store::State,
};
use std::collections::BTreeMap;

/// The server as the database does it (services/account/supabase).
#[derive(Default)]
struct Server {
    /// (low, seq, part, body)
    rows: Vec<(u64, u64, u64, Vec<u8>)>,
    packs: usize,
    down: bool,
    /// Falls after having taken a batch, before it answers.
    cut: bool,
}

impl Remote for &mut Server {
    fn read(&mut self, since: u64) -> Result<Read, Fail> {
        if self.down {
            return Err(Fail::Later("down".into()));
        }
        self.rows.sort();
        let len = |f: &dyn Fn(u64) -> bool| self.rows.iter().filter(|r| f(r.0)).map(|r| r.3.len() as u64).sum::<u64>();
        Ok(Read {
            seq: self.rows.iter().map(|r| r.1).max().unwrap_or(0),
            parts: self.rows.iter().filter(|r| r.1 > since).map(|r| Part { seq: r.1, sealed: false, body: r.3.clone() }).collect(),
            rows: self.rows.len() as u64,
            first: (self.rows.iter().map(|r| r.1).min().unwrap_or(0), len(&|l| l == 0)),
            rest: len(&|l| l > 0),
        })
    }

    fn push(&mut self, body: &[u8]) -> Result<(u64, u64), Fail> {
        assert!(body.len() <= 512 * 1024);
        if self.rows.len() >= 400 {
            return Err(Fail::PackFirst);
        }
        let was = self.rows.iter().map(|r| r.1).max().unwrap_or(0);
        self.rows.push((was, was + 1, 0, body.to_vec()));
        if std::mem::take(&mut self.cut) {
            return Err(Fail::Later("cut".into()));
        }
        Ok((was, was + 1))
    }

    fn pack(&mut self, low: u64, high: u64, bodies: &[Vec<u8>]) -> Result<bool, Fail> {
        let inside = |r: &(u64, u64, u64, Vec<u8>)| r.1 > low && r.1 <= high;
        if self.rows.iter().filter(|r| inside(r)).map(|r| r.0).min() != Some(low) || !self.rows.iter().any(|r| r.1 == high) {
            return Ok(false);
        }
        self.rows.retain(|r| !inside(r));
        self.rows.extend(bodies.iter().enumerate().map(|(i, b)| (low, high, i as u64, b.clone())));
        self.packs += 1;
        Ok(true)
    }
}

struct Dice(u64);
impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n.max(1)
    }
}

/// A playlist as it is seen: id, name, songs.
type Shown = (String, String, Vec<String>);

#[derive(Default)]
struct Device {
    lib: View,
    mark: u64,
    state: State,
    /// Its clock is wrong by this many ms.
    off: i64,
    made: u32,
}

impl Device {
    fn new(i: u64) -> Device {
        Device {
            state: State { tag: format!("{:08x}", i + 1), ..Default::default() },
            off: [0, -86_400_000 * 400, 3_600_000][i as usize % 3],
            ..Default::default()
        }
    }

    fn sync(&mut self, server: &mut Server, at: u64, dice: &mut Dice) -> Result<usize, Fail> {
        let mut s = self.state.clone();
        let changes = s.exchange(&mut &mut *server, &self.lib, self.mark, at.saturating_add_signed(self.off))?;
        // (stopped before the library was written, or between the library and the state: it must not matter)
        if dice.below(25) == 0 {
            return Ok(1);
        }
        self.lib.apply(&changes);
        self.mark = s.mark;
        if dice.below(25) == 0 {
            return Ok(1);
        }
        self.state = s;
        Ok(changes.len())
    }

    fn act(&mut self, d: &mut Dice, id: u64) {
        let videos: Vec<String> = (0..24).map(|i| format!("y:video{i:06}")).collect();
        let tags: Vec<String> = (0..12).map(|i| format!("m:song {i}\u{1f}nova\u{1f}")).collect();
        let any = |d: &mut Dice| if d.below(3) > 0 { videos[d.below(videos.len())].clone() } else { tags[d.below(tags.len())].clone() };
        let n = any(d);
        let song = |n: &str, added: u64| Song {
            info: Info { title: n.to_uppercase().replace('\u{1f}', " "), artist: "Nova".into(), ms: 1000, ..Default::default() },
            added,
            ..Default::default()
        };
        let l = d.below(self.lib.lists.len());
        match d.below(20) {
            0..=3 => {
                let s = self.lib.songs.entry(n.clone()).or_insert_with(|| song(&n, 1000 + d.below(9999) as u64));
                s.liked = !s.liked;
            }
            4 => {
                let s = self.lib.songs.entry(n.clone()).or_insert_with(|| song(&n, 5));
                s.here = !s.here;
            }
            5 => {
                // a song named by its tags is found
                if let Some(s) = self.lib.songs.get_mut(&n).filter(|s| n.starts_with("m:") && s.yt.is_none()) {
                    s.yt = Some(videos[d.below(videos.len())][2..].into());
                }
            }
            6 if self.lib.lists.len() < 6 => {
                self.made += 1;
                self.lib.lists.push(List { id: format!("{id:08x}{:08x}", self.made), name: format!("List {}", d.below(5)), created: 7, ..Default::default() });
            }
            7 if d.below(3) == 0 && !self.lib.lists.is_empty() => {
                self.lib.lists.remove(l);
            }
            8 if !self.lib.lists.is_empty() => self.lib.lists[l].name = format!("Name {}", d.below(50)),
            9 if self.lib.lists.len() > 1 => {
                let x = self.lib.lists.remove(l);
                self.lib.lists.insert(d.below(self.lib.lists.len() + 1), x);
            }
            10..=14 if !self.lib.lists.is_empty() => {
                self.lib.songs.entry(n.clone()).or_insert_with(|| song(&n, 9));
                let at = d.below(self.lib.lists[l].items.len() + 1);
                self.lib.lists[l].items.insert(at, n);
            }
            15..=16 if !self.lib.lists.is_empty() && !self.lib.lists[l].items.is_empty() => {
                let i = d.below(self.lib.lists[l].items.len());
                self.lib.lists[l].items.remove(i);
            }
            17..=19 if !self.lib.lists.is_empty() && !self.lib.lists[l].items.is_empty() => {
                let i = d.below(self.lib.lists[l].items.len());
                let x = self.lib.lists[l].items.remove(i);
                let at = d.below(self.lib.lists[l].items.len() + 1);
                self.lib.lists[l].items.insert(at, x);
            }
            _ => {}
        }
        self.lib.settle();
    }

    /// The library as a person sees it: a song named by its tags and its video are one.
    fn seen(&self) -> (BTreeMap<String, bool>, Vec<Shown>) {
        let mut one: BTreeMap<String, String> = BTreeMap::new();
        for (n, y) in self.state.doc.all("song").filter(|(n, _)| n.starts_with("m:")).filter_map(|(n, f)| Some((n, f.get("y")?.1.as_str()?))) {
            let e = one.entry(format!("y:{y}")).or_insert_with(|| n.clone());
            if n < e {
                e.clone_from(n);
            }
        }
        let real = |n: &String| one.get(n).unwrap_or(n).clone();
        let mut songs = BTreeMap::new();
        for (n, s) in &self.lib.songs {
            *songs.entry(real(n)).or_insert(false) |= s.liked;
        }
        (songs, self.lib.lists.iter().map(|l| (l.id.clone(), l.name.clone(), l.items.iter().map(real).collect())).collect())
    }
}

fn play(seed: u64, steps: usize) -> usize {
    let (mut server, mut dice) = (Server::default(), Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1));
    let mut all: Vec<Device> = (0..3).map(Device::new).collect();
    let mut at = 1_800_000_000_000u64;
    for step in 0..steps {
        at += dice.below(200_000) as u64;
        let i = dice.below(3);
        // (the third device is away most of the time)
        match dice.below(10) {
            0 | 1 if i != 2 || dice.below(8) == 0 => {
                server.down = dice.below(12) == 0;
                server.cut = dice.below(15) == 0;
                let _ = all[i].sync(&mut server, at, &mut dice);
                (server.down, server.cut) = (false, false);
            }
            2 if step % 900 == 899 => {
                // an older copy of its library came back
                all[i].lib = View::default();
                all[i].mark = 0;
            }
            _ => all[i].act(&mut dice, i as u64),
        }
    }
    let mut quiet = 0;
    for turn in 0..60 {
        at += 1000;
        let rows = server.rows.len();
        let did = all[turn % 3].sync(&mut server, at, &mut dice).unwrap();
        quiet = if did == 0 && server.rows.len() == rows { quiet + 1 } else { 0 };
        if quiet == 4 {
            break;
        }
    }
    assert_eq!(quiet, 4, "seed {seed}: they never stop writing");
    let a = all[0].seen();
    assert!(!a.0.is_empty() && !a.1.is_empty());
    for (i, d) in all.iter().enumerate().skip(1) {
        let b = d.seen();
        if a != b {
            let one = |x: &BTreeMap<String, bool>, y: &BTreeMap<String, bool>| {
                x.iter().filter(|(n, l)| y.get(*n) != Some(l)).map(|(n, l)| (n.clone(), *l)).collect::<Vec<_>>()
            };
            let songs = (one(&a.0, &b.0), one(&b.0, &a.0));
            for n in songs.0.iter().chain(&songs.1).map(|x| &x.0) {
                eprintln!("{n:?}: {:?}\n  {:?}\n  {:?}", d.state.doc.get("song", n), all[0].lib.songs.get(n), d.lib.songs.get(n));
            }
            let lists: Vec<_> = a.1.iter().filter(|l| !b.1.contains(l)).chain(b.1.iter().filter(|l| !a.1.contains(l))).collect();
            panic!(
                "seed {seed}: device {i} differs from the first, documents the same: {}, songs {songs:?}, playlists {lists:?}",
                all[0].state.doc == d.state.doc
            );
        }
        assert_eq!(all[0].state.doc, d.state.doc, "seed {seed}");
    }
    server.packs
}

#[test]
fn three_devices_end_the_same() {
    // (other games: PLUME_ACCOUNT_SEEDS=8, 16...)
    let first = std::env::var("PLUME_ACCOUNT_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(0u64);
    let games = if first > 0 { 25 } else { 5 };
    let packs: usize = std::thread::scope(|s| {
        (first..first + 8)
            .map(|t| s.spawn(move || (0..games).map(|i| play(1 + t * 100 + i, 3000)).sum::<usize>()))
            .collect::<Vec<_>>()
            .into_iter()
            .map(|h| h.join().unwrap())
            .sum()
    });
    assert!(packs > 20, "the batches were packed: {packs}");
}

fn two() -> (Server, Device, Device, Dice) {
    (Server::default(), Device::new(0), Device::new(2), Dice(0x1234_5678_9ABC_DEF1))
}

fn settle(s: &mut Server, v: &mut [&mut Device]) {
    let mut never = Dice(1);
    for t in 0..6u64 {
        for d in v.iter_mut() {
            while never.below(25) == 0 {}
            let mut st = d.state.clone();
            let c = st.exchange(&mut &mut *s, &d.lib, d.mark, 1_800_000_000_000 + t).unwrap();
            d.lib.apply(&c);
            (d.mark, d.state) = (st.mark, st);
        }
    }
}

fn liked(n: &str) -> (String, Song) {
    (n.into(), Song { info: Info { title: n.into(), ..Default::default() }, liked: true, added: 5, ..Default::default() })
}

fn list(id: u8, name: &str, items: &[&str]) -> List {
    List { id: format!("{id:016x}"), name: name.into(), items: items.iter().map(|s| s.to_string()).collect(), ..Default::default() }
}

#[test]
fn songs_on_both_sides_are_joined() {
    let (mut s, mut a, mut b, _) = two();
    a.lib.songs.extend([liked("y:aaaaaaaaaaa"), liked("y:bbbbbbbbbbb")]);
    a.lib.lists = vec![list(1, "Evening", &["y:aaaaaaaaaaa", "y:bbbbbbbbbbb"]), list(2, "Only A", &["y:aaaaaaaaaaa"])];
    b.lib.songs.extend([liked("y:bbbbbbbbbbb"), liked("y:ccccccccccc")]);
    b.lib.songs.get_mut("y:bbbbbbbbbbb").unwrap().liked = false;
    b.lib.lists = vec![list(9, " EVENING ", &["y:ccccccccccc", "y:bbbbbbbbbbb"]), list(8, "Only B", &["y:ccccccccccc"])];
    settle(&mut s, &mut [&mut a, &mut b]);
    for d in [&a, &b] {
        assert!(["y:aaaaaaaaaaa", "y:bbbbbbbbbbb", "y:ccccccccccc"].iter().all(|n| d.lib.songs[*n].liked));
        let names: Vec<_> = d.lib.lists.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Evening", "Only A", "Only B"]);
        assert_eq!(d.lib.lists[0].items, ["y:aaaaaaaaaaa", "y:bbbbbbbbbbb", "y:ccccccccccc"]);
    }
}

#[test]
fn additions_and_removals_in_a_playlist_are_all_kept() {
    let (mut s, mut a, mut b, _) = two();
    a.lib.songs.extend(["y:aaaaaaaaaaa", "y:bbbbbbbbbbb", "y:ccccccccccc", "y:ddddddddddd"].map(liked));
    a.lib.lists = vec![list(1, "L", &["y:aaaaaaaaaaa", "y:bbbbbbbbbbb", "y:ccccccccccc"])];
    settle(&mut s, &mut [&mut a, &mut b]);
    // away from each other: one takes out B and adds D, the other moves C first, adds A again, renames
    a.lib.lists[0].items = ["y:aaaaaaaaaaa", "y:ccccccccccc", "y:ddddddddddd"].map(String::from).into();
    b.lib.lists[0].items = ["y:ccccccccccc", "y:aaaaaaaaaaa", "y:bbbbbbbbbbb", "y:aaaaaaaaaaa"].map(String::from).into();
    b.lib.lists[0].name = "M".into();
    settle(&mut s, &mut [&mut a, &mut b]);
    assert_eq!(a.lib, b.lib);
    let l = &a.lib.lists[0];
    assert_eq!(l.name, "M");
    let count = |n: &str| l.items.iter().filter(|x| *x == n).count();
    assert_eq!((count("y:aaaaaaaaaaa"), count("y:bbbbbbbbbbb"), count("y:ccccccccccc"), count("y:ddddddddddd")), (2, 0, 1, 1));
    assert_eq!(l.items[0], "y:ccccccccccc");
}

#[test]
fn a_file_of_a_pc_is_found_on_the_other_device() {
    let (mut s, mut a, mut b, _) = two();
    let tags = "m:lamp\u{1f}nova\u{1f}boats";
    a.lib.songs.insert(
        tags.into(),
        Song {
            info: Info { title: "Lamp".into(), artist: "Nova".into(), album: "Boats".into(), ..Default::default() },
            here: true,
            added: 9,
            ..Default::default()
        },
    );
    settle(&mut s, &mut [&mut a, &mut b]);
    assert!(b.lib.songs[tags].away && !b.lib.songs[tags].here && !a.lib.songs[tags].away);
    // found there, liked there under its video's name
    b.lib.songs.get_mut(tags).unwrap().yt = Some("lamplamplam".into());
    settle(&mut s, &mut [&mut a, &mut b]);
    b.lib.songs.get_mut(tags).unwrap().liked = true;
    settle(&mut s, &mut [&mut a, &mut b]);
    assert!(a.lib.songs[tags].liked && a.lib.songs.len() == 1 && b.lib.songs.len() == 1);
    // the page only knows the video: unliked there, it is here too
    a.lib.songs.get_mut(tags).unwrap().liked = false;
    settle(&mut s, &mut [&mut a, &mut b]);
    assert!(!b.lib.songs[tags].liked && b.lib.songs[tags].away);
    // the file is deleted: the song leaves both
    a.lib.songs.clear();
    settle(&mut s, &mut [&mut a, &mut b]);
    assert!(b.lib.songs.is_empty());
}

#[test]
fn nothing_strange_reaches_the_library() {
    use plume_account::{
        batch,
        merge::Rec,
        music::{good_cover, good_name},
    };
    use serde_json::json;
    let (mut s, mut a, _, _) = two();
    let rec = |k: &str, n: &str, f: serde_json::Value| Rec {
        k: k.into(),
        n: n.into(),
        f: f.as_object().unwrap().iter().map(|(k, v)| (k.clone(), (9, v.clone()))).collect(),
    };
    let i = json!(["T\u{7}itle", 5, null, -3, 99999, 1, 1]);
    let bad = [
        "y:../../../x",
        "y:short",
        "s:https://evil.example/x",
        "s:https://soundcloud.com/a\" --exec x",
        "s:https://soundcloud.com/",
        "z:x",
        "m:only",
        "m:a\nb\u{1f}\u{1f}",
    ];
    let mut v: Vec<Rec> = bad.iter().map(|n| rec("song", n, json!({"i": i, "l": true}))).collect();
    v.push(rec("song", "y:aaaaaaaaaaa", json!({"i": i, "l": true, "a": 9_000_000_000_000_000u64})));
    v.push(rec("song", "m:x\u{1f}\u{1f}", json!({"i": i, "l": true, "y": "../../..", "c": "https://evil.example/pixel.png"})));
    v.push(rec("list", "../../../../etc/", json!({"n": "x"})));
    v.push(rec("list", "00000000000000aa", json!({"n": 5, "u": "javascript:alert(1)", "c": "file:///c:/x", "o": "0", "s": 7})));
    (&mut s).push(&batch::pack(&v)[0]).unwrap();
    (&mut s).push(&[1, 2, 3, 4]).unwrap();
    settle(&mut s, &mut [&mut a]);
    assert_eq!(a.lib.songs.keys().collect::<Vec<_>>(), ["m:x\u{1f}\u{1f}", "y:aaaaaaaaaaa"]);
    let x = &a.lib.songs["m:x\u{1f}\u{1f}"];
    assert_eq!((x.info.title.as_str(), x.info.year, x.yt.is_none(), x.cover.is_none(), a.lib.songs["y:aaaaaaaaaaa"].added), ("Title", 0, true, true, 0));
    assert_eq!((a.lib.lists.len(), a.lib.lists[0].source.is_none(), a.lib.lists[0].cover.is_none(), a.lib.lists[0].smart.is_none()), (1, true, true, true));
    assert!(
        good_name("s:https://soundcloud.com/nova/lamp?in=a/b")
            && good_cover("https://i.ytimg.com/vi/x/hq.jpg")
            && good_cover("https://lh3.googleusercontent.com/a")
    );
    assert!(!good_cover("https://evilytimg.com/x") && !good_cover("https://ytimg.com.evil.example/x") && !good_cover("https://evil.example/@i.ytimg.com"));
}

#[test]
fn what_was_heard_is_shared_only_when_wanted() {
    use plume_account::{
        music::{Heard, heard_elsewhere},
        store::Plays,
    };
    let (mut s, mut a, mut b, _) = two();
    let h = |at: u64| Heard { at, secs: 60, name: "y:aaaaaaaaaaa".into(), title: "A".into(), artist: "N".into() };
    let ms = 1_800_000_000_000;
    let mine: Vec<Heard> = (0..400).map(|i| h(1_799_990_000 + i * 20)).collect();
    a.state.exchange_with(&mut &mut s, &View::default(), 0, ms, Plays::Mine(&mine)).unwrap();
    b.state.exchange_with(&mut &mut s, &View::default(), 0, ms, Plays::Mine(&[h(1_799_999_000)])).unwrap();
    let got = heard_elsewhere(&b.state.doc, &b.state.tag);
    assert_eq!(got, mine);
    // brought in the history of the other one, they are not sent as its own
    let mut all = got;
    all.push(h(1_799_999_000));
    b.state.exchange_with(&mut &mut s, &View::default(), 9, ms, Plays::Mine(&all)).unwrap();
    a.state.exchange_with(&mut &mut s, &View::default(), 9, ms, Plays::Off).unwrap();
    assert_eq!(heard_elsewhere(&a.state.doc, &a.state.tag).len(), 1);
    // switched off on the first one: its songs leave the account
    b.state.exchange_with(&mut &mut s, &View::default(), 9, ms, Plays::Off).unwrap();
    assert!(heard_elsewhere(&b.state.doc, &b.state.tag).is_empty());
}

#[test]
fn a_song_the_library_cannot_hold_is_not_a_removal() {
    let (mut s, mut a, mut b, _) = two();
    a.lib.songs.extend(["y:aaaaaaaaaaa", "y:bbbbbbbbbbb"].map(liked));
    a.lib.lists = vec![list(1, "L", &["y:aaaaaaaaaaa", "y:bbbbbbbbbbb"])];
    settle(&mut s, &mut [&mut a]);
    for i in 0..4 {
        let changes = b.state.exchange(&mut &mut s, &b.lib, b.mark, 1_800_000_000_000 + i * 99).unwrap();
        b.lib.apply(&changes);
        b.lib.songs.remove("y:bbbbbbbbbbb");
        b.lib.lists[0].items.retain(|n| n != "y:bbbbbbbbbbb");
        b.mark = b.state.mark;
        b.state.base.as_mut().unwrap().meet(&b.lib);
    }
    settle(&mut s, &mut [&mut a]);
    assert!(a.lib.songs["y:bbbbbbbbbbb"].liked && a.lib.lists[0].items.len() == 2);
}

#[test]
fn a_later_version_is_left_alone() {
    let (mut s, mut a, mut b, _) = two();
    a.lib.songs.extend([liked("y:aaaaaaaaaaa")]);
    settle(&mut s, &mut [&mut a]);
    (&mut s).push(&[7, 7, 7]).unwrap();
    for i in 0..60 {
        a.lib.songs.extend([liked(&format!("y:a{i:010}"))]);
        settle(&mut s, &mut [&mut a]);
    }
    assert!(a.state.later && s.packs == 0 && s.rows.iter().any(|r| r.3 == [7, 7, 7]), "never packed over");
    settle(&mut s, &mut [&mut b]);
    assert_eq!(b.lib.songs.len(), 61, "the rest is read all the same");
}

#[test]
fn the_state_is_kept_whole() {
    let (mut s, mut a, _, _) = two();
    a.lib.songs.extend((0..3000).map(|i| liked(&format!("y:a{i:010}"))));
    a.lib.lists = vec![list(1, "L", &["y:a0000000001"])];
    settle(&mut s, &mut [&mut a]);
    let path = std::env::temp_dir().join(format!("plume-account-test-{}.bin", std::process::id()));
    a.state.save(&path).unwrap();
    let back = State::load(&path).unwrap();
    assert!(back == a.state);
    let b = std::fs::read(&path).unwrap();
    std::fs::write(&path, &b[..b.len() / 2]).unwrap();
    assert!(State::load(&path).is_none(), "cut short: a first sign-in again, nothing lost");
    let _ = std::fs::remove_file(&path);
}
