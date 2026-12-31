//! Word times for timed lyrics, from what YouTube's speech recognition heard in an upload of the same recording: the
//! song's own video, its music video once the app placed it in time, or an upload found by name and placed by
//! comparing the two sounds (`align`). Only the times of the words heard that are also in the lyrics are used; the
//! captions are never shown nor kept. What was found is kept per song (times only), and a search in vain waits a week.

use super::{Lyrics, Word, heard, lyrics_dir, record_stem};
use crate::{
    library::{Track, data_dir, now},
    yt,
};
use serde::{Deserialize, Serialize};
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const WEEK: u64 = 7 * 86_400;
const NO_WINDOW: u32 = 0x0800_0000;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    key: String,
    /// The lyrics the times are for (a hash of their lines and times).
    lines: u64,
    /// The upload heard.
    from: String,
    /// Per line, each word's start and end (the lines' clock). Empty: nothing usable was found.
    times: Vec<Vec<(f64, f64)>>,
    /// When it was last searched in vain.
    tried: u64,
}

fn file(key: &str) -> PathBuf {
    lyrics_dir().join(format!("{}.words.json", record_stem(key)))
}

/// What the kept times are for: the lines and their times.
fn lines_hash(l: &Lyrics) -> u64 {
    yt::fnv(&l.lines.iter().map(|(t, s)| format!("{t:.2}{s}\n")).collect::<String>())
}

fn rebuild(l: &Lyrics, times: &[Vec<(f64, f64)>]) -> Option<Vec<Vec<Word>>> {
    if times.len() != l.lines.len() {
        return None;
    }
    let mut out = Vec::with_capacity(times.len());
    for ((_, text), t) in l.lines.iter().zip(times) {
        let parts: Vec<&str> = text.split_whitespace().collect();
        if !t.is_empty() && t.len() != parts.len() {
            return None;
        }
        out.push(t.iter().zip(parts).map(|((s, e), p)| Word { start: *s, end: *e, text: p.to_string() }).collect());
    }
    Some(out)
}

/// The song has another key: its word times follow, unless the new key has some.
pub fn rekey(old: &str, new: &str) {
    let Some(k) = std::fs::read(file(old)).ok().and_then(|b| serde_json::from_slice::<Kept>(&b).ok()).filter(|k| k.key == old) else { return };
    let taken = file(new).exists() || serde_json::to_vec(&Kept { key: new.into(), ..k }).is_ok_and(|b| crate::library::write_atomic(&file(new), &b).is_ok());
    if taken {
        let _ = std::fs::remove_file(file(old));
    }
}

/// The word times kept for these lyrics, without searching (quick: one small file).
pub fn kept(t: &Track, l: &Lyrics) -> Option<Vec<Vec<Word>>> {
    let k: Kept = serde_json::from_slice(&std::fs::read(file(&t.key)).ok()?).ok()?;
    (k.key == t.key && k.lines == lines_hash(l) && !k.times.is_empty()).then(|| rebuild(l, &k.times)).flatten()
}

/// Word times for a song's timed lyrics, found and kept (blocking: network, a few seconds to a minute). None: none
/// found (or searched in vain this week).
pub fn find(t: &Track, l: &Lyrics) -> Option<Vec<Vec<Word>>> {
    if !l.synced || l.lines.is_empty() || !yt::can_ask() {
        return None;
    }
    if let Some(w) = kept(t, l) {
        return Some(w);
    }
    let path = file(&t.key);
    let old: Option<Kept> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok());
    if old.as_ref().is_some_and(|k| k.key == t.key && k.lines == lines_hash(l) && now() < k.tried + WEEK) {
        return None;
    }
    // (the song still downloading: asked again next time)
    let Ok(found) = search(t, l) else { return None };
    let k = match &found {
        Some((from, w)) => Kept {
            key: t.key.clone(),
            lines: lines_hash(l),
            from: from.clone(),
            times: w.iter().map(|line| line.iter().map(|w| (w.start, w.end)).collect()).collect(),
            tried: 0,
        },
        None => Kept { key: t.key.clone(), lines: lines_hash(l), tried: now(), ..Default::default() },
    };
    if let Ok(b) = serde_json::to_vec(&k) {
        let _ = crate::library::write_atomic(&path, &b);
    }
    found.map(|f| f.1)
}

/// Uploads to listen to, in order: (video id, how far ahead of the song it plays when known).
/// And whether the search itself was answered.
fn candidates(t: &Track) -> (Vec<(String, Option<f64>)>, bool) {
    let mut out: Vec<(String, Option<f64>)> = Vec::new();
    if let Some(id) = &t.yt {
        out.push((id.clone(), Some(0.0)));
    }
    // the music video the app already placed in time
    if let Some(name) = yt::cache_name(t)
        && let Ok(s) = std::fs::read_to_string(yt::cache_dir().join(format!("{name}.clip.sync")))
        && let Some((id, o)) = placed(&s)
        && !out.iter().any(|c| c.0 == id)
    {
        out.push((id, Some(o)));
    }
    // uploads found by name (placed by their sound later)
    let q = format!("{} {}", t.artist.split(',').next().unwrap_or("").trim(), t.title.trim());
    // (nothing found directly: yt-dlp may read an answer that changed)
    let direct = crate::direct::search(&q);
    let answered = direct.is_ok() || yt::have_ytdlp();
    let found = direct.ok().filter(|l| !l.is_empty()).or_else(|| ytdlp_search(&q).ok()).unwrap_or_default();
    for (id, d) in found.into_iter().take(4) {
        // the same length, or a little longer (a clip's scenes)
        let fits = t.dur <= 0.0 || d <= 0.0 || (d > t.dur - 25.0 && d < t.dur + 150.0);
        if fits && !out.iter().any(|c| c.0 == id) {
            out.push((id, None));
        }
    }
    (out, answered)
}

/// The first videos of a search, through yt-dlp: (id, length).
fn ytdlp_search(q: &str) -> Result<Vec<(String, f64)>, String> {
    let o = ytdlp()
        .args(["--flat-playlist", "-J", "--", &format!("ytsearch4:{q}")])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).map_err(|e| e.to_string())?;
    let one = |e: &serde_json::Value| Some((e["id"].as_str()?.to_string(), e["duration"].as_f64().unwrap_or(0.0)));
    Ok(v["entries"].as_array().into_iter().flatten().filter_map(one).collect())
}

/// The music video the app placed in time (its ".clip.sync" file, read as yt.rs writes it): its id and how far ahead
/// of the song it plays.
fn placed(s: &str) -> Option<(String, f64)> {
    yt::placed_clip(s)
}

/// The upload heard, and the words' times.
type Found = (String, Vec<Vec<Word>>);

/// Err: not known now (the song's sound is not there yet to compare with, or YouTube did not answer).
fn search(t: &Track, l: &Lyrics) -> Result<Option<Found>, ()> {
    let vocabulary: std::collections::HashSet<String> = l.lines.iter().flat_map(|x| x.1.split_whitespace().map(heard::norm)).filter(|w| w.len() >= 3).collect();
    let mut song: Option<Vec<f32>> = None;
    let (list, mut answered) = candidates(t);
    for (id, offset) in list.into_iter().take(5) {
        let words = match captions(&id) {
            Ok(Some(w)) => w,
            Ok(None) => continue,
            Err(()) => {
                answered = false;
                continue;
            }
        };
        // captions of the lyrics' language and of this song (YouTube sometimes hears another language)
        let known = words.iter().filter(|w| vocabulary.contains(&w.text)).count();
        if known < 15 || (known as f64) < words.len() as f64 * 0.2 {
            continue;
        }
        let offset = match offset {
            Some(o) => o,
            None => {
                if song.is_none() {
                    song = crate::align::mono(&song_file(t).ok_or(())?).ok();
                }
                let Some(s) = song.as_deref() else { return Ok(None) };
                let Some(o) = place(&id, s) else { continue };
                o
            }
        };
        // (on the lines' clock: the person's shift moves the words with the lines)
        if let Some(w) = heard::anchor(l, &words, offset - l.shift) {
            return Ok(Some((id, w)));
        }
    }
    if answered { Ok(None) } else { Err(()) }
}

/// The song's own file, waiting a little for its download to end.
fn song_file(t: &Track) -> Option<PathBuf> {
    if let Some(p) = t.path.clone().filter(|p| p.is_file()) {
        return Some(p);
    }
    for _ in 0..240 {
        if let Some(p) = yt::cached(t) {
            return Some(p);
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    None
}

fn ytdlp() -> Command {
    let mut c = Command::new(yt::ytdlp());
    c.creation_flags(NO_WINDOW).stdin(Stdio::null()).args(["--encoding", "utf-8", "--no-warnings", "--no-playlist"]);
    c
}

/// The words YouTube heard in a video (its automatic captions in the language it heard), or None.
/// Err: nobody answered (without yt-dlp behind, a failure is not an answer).
fn captions(id: &str) -> Result<Option<Vec<heard::Heard>>, ()> {
    if let Ok(list) = crate::direct::captions(id) {
        // (none heard: a sure answer, no need for yt-dlp to say it again)
        let Some(c) = list.iter().find(|c| c.heard) else { return Ok(None) };
        let words = heard::json3(&c.text("json3").unwrap_or_default());
        if !words.is_empty() {
            return Ok(Some(words));
        }
    }
    if yt::have_ytdlp() { Ok(ytdlp_captions(id)) } else { Err(()) }
}

/// The same through yt-dlp.
fn ytdlp_captions(id: &str) -> Option<Vec<heard::Heard>> {
    let v = yt::video_info(id).ok()?;
    let lang = v["automatic_captions"].as_object()?.keys().find(|k| k.ends_with("-orig") && yt::lang_code_ok(k))?.clone();
    let dir = data_dir().join("captions");
    std::fs::create_dir_all(&dir).ok()?;
    let name = format!("auto-{}", crate::library::safe_name(id));
    let _ = ytdlp()
        .args(["--skip-download", "--write-auto-subs", "--sub-langs", &lang, "--sub-format", "json3", "-o"])
        .arg(dir.join(format!("{name}.%(ext)s")))
        .args(["--", &format!("https://www.youtube.com/watch?v={id}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let f = dir.join(format!("{name}.{lang}.json3"));
    let text = std::fs::read_to_string(&f).ok();
    let _ = std::fs::remove_file(&f);
    let words = heard::json3(&text?);
    (!words.is_empty()).then_some(words)
}

/// How far ahead of the song the upload plays, by comparing their sounds (its sound fetched, then deleted). None:
/// another recording.
fn place(id: &str, song: &[f32]) -> Option<f64> {
    let tmp: PathBuf = std::env::temp_dir().join(format!("plume-music-words-{}.m4a", crate::library::safe_name(id)));
    let ok = yt::to_file(id, crate::direct::Want::Sound, &tmp).is_ok();
    let r = if ok { other(&tmp).and_then(|o| crate::align::offset(song, &o)) } else { None };
    let _ = std::fs::remove_file(&tmp);
    r
}

fn other(p: &Path) -> Option<Vec<f32>> {
    crate::align::mono(p).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::parse;

    #[test]
    fn kept_times_follow_their_lyrics() {
        let l = parse("[00:01.00]Paper lanterns\n[00:04.00]over the harbour");
        let times = vec![vec![(1.0, 1.6), (1.6, 2.4)], vec![(4.0, 4.3), (4.3, 4.5), (4.5, 5.2)]];
        let w = rebuild(&l, &times).unwrap();
        assert_eq!(w[1][2], Word { start: 4.5, end: 5.2, text: "harbour".into() });
        // other lyrics (another count of words): not theirs
        assert!(rebuild(&l, &times[..1]).is_none());
        assert!(rebuild(&l, &[vec![(1.0, 2.0)], vec![]]).is_none());
        // a line without times stays to the spread
        assert!(rebuild(&l, &[vec![], times[1].clone()]).unwrap()[0].is_empty());
        assert_ne!(lines_hash(&l), lines_hash(&parse("[00:01.10]Paper lanterns\n[00:04.00]over the harbour")));
    }

    /// The music video the app already placed in time is the first upload listened to: its ".clip.sync" file, as
    /// yt.rs writes it ("c3 <clip id> <song time>:<offset> …"), gives its id and offset.
    #[test]
    fn the_music_video_placed_in_time_is_heard() {
        assert_eq!(placed("c3 abcDEF12-_x 0.00:1.2500"), Some(("abcDEF12-_x".to_string(), 1.25)));
        // the same offset all along, in pieces
        assert_eq!(placed("c3 abcDEF12-_x 0.00:1.2500 80.00:1.2700"), Some(("abcDEF12-_x".to_string(), 1.25)));
        // a clip whose scenes cut the song (the offset changes): no one offset for all the words
        assert_eq!(placed("c3 abcDEF12-_x 0.00:1.2500 60.00:9.0000"), None);
        // a clip found not to follow the song, a file of an older version, rubbish: none
        assert_eq!(placed("c3 abcDEF12-_x none"), None);
        assert_eq!(placed("abcDEF12-_x 1.25"), None);
        assert_eq!(placed("c3 ../../x 0.00:1.0"), None);
        assert_eq!(placed(""), None);
    }
}
