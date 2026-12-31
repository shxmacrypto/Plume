//! Looking on YouTube Music for the songs that were brought, behind the window: a few at a time, the first of each
//! list first, again later for those not found. Nothing is lost when the app closes: what is still to be found is
//! what the library says it is (`take::waiting`).

use super::{
    store::Want,
    take::{UNNAMED, waiting},
};
use crate::{
    artist::norm,
    library::{Library, Track},
    yt,
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// Questions at the same time.
pub const HANDS: usize = 4;
/// The first songs of every list come before the rest of any.
const FIRST: usize = 15;

/// One song to look for.
#[derive(Clone, Debug)]
pub struct Task {
    pub song: Track,
    pub isrc: String,
}

/// The songs to look for now, in order: `soon` (what is about to be played), then the first of the liked songs and
/// of each playlist, then the rest of each.
pub fn order(lib: &Library, wants: &HashMap<String, Want>, soon: &[String], now: u64) -> VecDeque<Task> {
    let mut left: HashSet<&str> =
        lib.tracks.values().filter(|t| t.added != 0 && waiting(t) && wants.get(&t.key).is_none_or(|w| w.due(now))).map(|t| t.key.as_str()).collect();
    let mut out = VecDeque::with_capacity(left.len());
    if left.is_empty() {
        return out;
    }
    let liked = lib.liked();
    let lists: Vec<&Vec<String>> = std::iter::once(&liked).chain(lib.playlists.iter().map(|p| &p.tracks)).collect();
    let mut rest: Vec<&str> = Vec::new();
    {
        let all = soon.iter().chain(lists.iter().flat_map(|l| l.iter().take(FIRST))).chain(lists.iter().flat_map(|l| l.iter().skip(FIRST)));
        for k in all {
            if let Some(k) = left.take(k.as_str()) {
                rest.push(k);
            }
        }
    }
    let mut others: Vec<&str> = left.into_iter().collect();
    others.sort_unstable();
    for k in rest.into_iter().chain(others) {
        out.push_back(Task { song: lib.tracks[k].clone(), isrc: wants.get(k).map(|w| w.isrc.clone()).unwrap_or_default() });
    }
    out
}

/// The songs looked for and not found, by their names.
pub fn missing(lib: &Library, wants: &HashMap<String, Want>) -> Vec<String> {
    let mut v: Vec<&Track> = wants.iter().filter(|(_, w)| w.tries > 0).filter_map(|(k, _)| lib.tracks.get(k)).filter(|t| t.added != 0 && waiting(t)).collect();
    v.sort_by_cached_key(|t| (t.artist.to_lowercase(), t.title.to_lowercase(), t.key.clone()));
    v.into_iter().map(|t| t.key.clone()).collect()
}

/// Asks for one song. Err: could not ask (nothing is known). Ok(None): nothing close.
pub fn ask(t: &Task, explicit: Option<bool>) -> Result<Option<Track>, String> {
    if let Some(id) = t.song.yt.as_deref().filter(|_| t.song.title.starts_with(UNNAMED)) {
        return name(&t.song, id);
    }
    if let Some(f) = yt::ask_match(&t.song, explicit)? {
        return Ok(Some(f));
    }
    // (its international code finds the very recording when its title is written otherwise there)
    if t.isrc.is_empty() {
        return Ok(None);
    }
    Ok(yt::best_of(&t.song, yt::search(&t.isrc)?, explicit).filter(|(s, _)| *s >= 0.55).map(|(_, f)| f))
}

/// The page of an album on YouTube Music, by its title and artist.
pub fn album(title: &str, artist: &str) -> Result<Option<String>, String> {
    const ALBUMS: &str = "EgWKAQIYAWoKEAkQBRAKEAMQBA%3D%3D";
    Ok(album_in(&yt::innertube("search", json!({ "query": format!("{title} {artist}"), "params": ALBUMS }))?, title, artist))
}

fn album_in(v: &Value, title: &str, artist: &str) -> Option<String> {
    fn rows<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
        match v {
            Value::Object(m) => m.iter().for_each(|(k, v)| if k == "musicResponsiveListItemRenderer" { out.push(v) } else { rows(v, out) }),
            Value::Array(l) => l.iter().for_each(|v| rows(v, out)),
            _ => {}
        }
    }
    let mut all = Vec::new();
    rows(v, &mut all);
    let (title, artist) = (norm(title), norm(artist.split([',', '&']).next().unwrap_or("")));
    let line = |r: &Value, i: usize| {
        let runs = r["flexColumns"][i]["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"].as_array();
        norm(&runs.map(|l| l.iter().filter_map(|x| x["text"].as_str()).collect::<String>()).unwrap_or_default())
    };
    // (the very title first, then one that begins like it: "(Deluxe Edition)")
    let near = |whole: bool| {
        all.iter().find_map(|r| {
            let id = r["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str().filter(|b| b.starts_with("MPREb"))?;
            let t = line(r, 0);
            let same = if whole { t == title } else { !title.is_empty() && !t.is_empty() && (t.starts_with(&title) || title.starts_with(&t)) };
            (same && line(r, 1).contains(&artist)).then(|| id.to_string())
        })
    };
    near(true).or_else(|| near(false))
}

/// The name of a video known only by its number (Google's export says nothing else).
fn name(t: &Track, id: &str) -> Result<Option<Track>, String> {
    Ok(named(&yt::innertube("player", json!({ "videoId": id }))?).map(|(title, artist, dur)| Track {
        key: t.key.clone(),
        title,
        artist,
        dur,
        yt: t.yt.clone(),
        cover: Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")),
        ..Default::default()
    }))
}

fn named(v: &Value) -> Option<(String, String, f64)> {
    let d = &v["videoDetails"];
    let title = super::clean(d["title"].as_str()?);
    let by = super::clean(d["author"].as_str().unwrap_or("").trim_end_matches(" - Topic"));
    let dur = d["lengthSeconds"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    if title.is_empty() {
        return None;
    }
    // (a song of YouTube Music has its own title; a video often says "Artist - Title")
    match title.split_once(" - ").filter(|_| d["musicVideoType"].as_str() != Some("MUSIC_VIDEO_TYPE_ATV")) {
        Some((a, t)) if !a.trim().is_empty() && !t.trim().is_empty() => Some((t.trim().into(), a.trim().into(), dur)),
        _ => Some((title, by, dur)),
    }
}

/// The search at work: the songs left, those taken and not put in the library yet, and how to stop it.
#[derive(Default)]
pub struct Work {
    left: Mutex<(VecDeque<Task>, HashSet<String>)>,
    pub stop: AtomicBool,
}

impl Work {
    fn lock(&self) -> std::sync::MutexGuard<'_, (VecDeque<Task>, HashSet<String>)> {
        self.left.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn next(&self) -> Option<Task> {
        let mut l = self.lock();
        let t = l.0.pop_front()?;
        l.1.insert(t.song.key.clone());
        Some(t)
    }
    /// Another list (more songs came, another one is about to be played), without those already taken.
    pub fn set(&self, mut tasks: VecDeque<Task>) {
        let mut l = self.lock();
        tasks.retain(|t| !l.1.contains(&t.song.key));
        l.0 = tasks;
    }
    /// This one's answer is in the library.
    pub fn over(&self, key: &str) {
        self.lock().1.remove(key);
    }
    /// How many are not answered yet.
    pub fn left(&self) -> usize {
        self.lock().0.len()
    }
}

/// An answer: the song's key, and what was found.
pub type Said = (String, Result<Option<Track>, String>);

/// Starts looking for `tasks`; `said` gets each answer (from other threads), then None when a hand has nothing left.
/// Too many questions refused in a row (no network): each hand stops, the songs are asked for another time.
pub fn start(tasks: VecDeque<Task>, explicit: Option<bool>, said: impl Fn(Option<Said>) + Send + Sync + 'static) -> Arc<Work> {
    let w = Arc::new(Work { left: Mutex::new((tasks, HashSet::new())), stop: AtomicBool::new(false) });
    let said = Arc::new(said);
    for _ in 0..HANDS {
        let (w, said) = (w.clone(), said.clone());
        std::thread::spawn(move || {
            yt::be_patient();
            let mut bad = 0;
            while !w.stop.load(Ordering::Acquire) && bad < 3 {
                let Some(t) = w.next() else { break };
                let r = ask(&t, explicit);
                bad = if r.is_err() { bad + 1 } else { 0 };
                said(Some((t.song.key, r)));
            }
            said(None);
        });
    }
    w
}

#[cfg(test)]
mod tests {
    use super::{
        super::{Song, store::Account, take},
        *,
    };

    #[test]
    fn the_first_of_each_list_first() {
        let mut lib = Library::default();
        let (mut acc, mut wants) = (Account::default(), HashMap::new());
        let songs = |p: &str, n: usize| (0..n).map(|i| Song { title: format!("{p}{i}"), artist: "A".into(), ..Default::default() }).collect::<Vec<_>>();
        let mut ix = take::Index::of(&lib);
        take::liked(&mut lib, &mut ix, &mut acc, &mut wants, &songs("L", 40), 1000);
        let l = super::super::List { id: "a".into(), name: "P".into(), songs: songs("P", 40), ..Default::default() };
        take::list(&mut lib, &mut ix, &mut acc, &mut wants, &l, "", None, 1000);
        let soon = vec![lib.playlists[0].tracks[39].clone()];
        let got: Vec<String> = order(&lib, &wants, &soon, 2000).into_iter().map(|t| t.song.title).collect();
        assert_eq!(got.len(), 80);
        assert_eq!((got[0].as_str(), got[1].as_str(), got[16].as_str(), got[31].as_str()), ("P39", "L0", "P0", "L15"));
        // looked for a moment ago and not found: later, and listed
        let k = lib.liked()[0].clone();
        wants.insert(k.clone(), Want { tries: 1, last: 1990, ..Default::default() });
        assert_eq!(order(&lib, &wants, &[], 2000).len(), 79);
        assert_eq!(missing(&lib, &wants), [k]);
    }

    #[test]
    fn a_video_gets_its_name() {
        let v = |t: &str, a: &str, k: &str| json!({ "videoDetails": { "title": t, "author": a, "lengthSeconds": "201", "musicVideoType": k } });
        assert_eq!(named(&v("Ana - Sea", "AnaVEVO", "MUSIC_VIDEO_TYPE_OMV")), Some(("Sea".into(), "Ana".into(), 201.0)));
        assert_eq!(named(&v("Sea - live", "Ana - Topic", "MUSIC_VIDEO_TYPE_ATV")), Some(("Sea - live".into(), "Ana".into(), 201.0)));
        assert_eq!(named(&json!({ "playabilityStatus": { "status": "ERROR" } })), None);
    }

    #[test]
    fn the_album_asked_for() {
        let row = |id: &str, title: &str, by: &str| {
            let col = |t: &str| json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": t }] } } });
            json!({ "musicResponsiveListItemRenderer": { "flexColumns": [col(title), col(by)], "navigationEndpoint": { "browseEndpoint": { "browseId": id } } } })
        };
        let v = json!({ "contents": [row("UCana", "Tide", "Artist"), row("MPREb_1", "Tide (Deluxe Edition)", "Album • Ana • 2020"), row("MPREb_2", "Tide", "Album • Ben • 2021"), row("MPREb_3", "TIDE", "Album • Ana • 2019")] });
        assert_eq!(album_in(&v, "Tide", "Ana, Ben").as_deref(), Some("MPREb_3"));
        assert_eq!(album_in(&v, "Tide (Deluxe", "Ana").as_deref(), Some("MPREb_1"));
        assert_eq!(album_in(&v, "Other", "Ana"), None);
    }

    #[test]
    fn a_song_taken_is_not_taken_twice() {
        let t = |k: &str| Task { song: Track { key: k.into(), ..Default::default() }, isrc: String::new() };
        let w = Work::default();
        w.set([t("in:1"), t("in:2")].into());
        assert_eq!(w.next().map(|t| t.song.key).as_deref(), Some("in:1"));
        // (the list is made again while the first one is being asked)
        w.set([t("in:1"), t("in:3"), t("in:2")].into());
        assert_eq!((w.left(), w.next().map(|t| t.song.key).as_deref()), (2, Some("in:3")));
        // its answer is in the library: if it is wanted again, it is asked again
        w.over("in:1");
        w.set([t("in:1")].into());
        assert_eq!(w.left(), 1);
    }
}
