//! Lyrics: a .lrc file next to the song, the song's own tag, then LRCLIB (a free, open lyrics database), YouTube
//! Music's own lyrics and the captions people wrote for the video. What was found (or chosen by the person) is kept per
//! song; a song without lyrics is looked up again after a day, then a week, then every month.

#[cfg(test)]
mod eval;
mod heard;
mod lrclib;
mod names;
#[cfg(test)]
mod sound;
mod tags;
mod timing;
mod youtube;

/// Word times heard by YouTube in the song (see `timing`): kept ones (quick), or searched (blocking).
pub use timing::{find as heard_words, kept as kept_words};

use crate::library::{Track, data_dir, now};
use names::Match;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics {
    /// (time in seconds, line). Times are all 0 when the lyrics are not synced.
    pub lines: Vec<(f64, String)>,
    pub synced: bool,
    pub source: String,
    /// Seconds the person made them come earlier (positive) or later (negative).
    pub shift: f64,
    /// Per line, its words with the time each is sung, when something timed them (word tags in the file, the song's
    /// own sound). No entry, or an empty one: `words_of` spreads the line's words over the time the line lasts.
    pub words: Vec<Vec<Word>>,
    /// Per line, when its singing ends, when the source says it (YouTube Music does, a tag at the end of an LRC line
    /// does). Empty or None: unknown.
    pub ends: Vec<Option<f64>>,
    /// Where the times of `words` come from.
    pub timing: Timing,
}

/// Where the word times come from, from the surest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Timing {
    /// Word tags in the lyrics themselves (written by a person or a tool that heard the song).
    Tags,
    /// YouTube's automatic captions of the same recording: the words it heard that are also in the lyrics, the
    /// others placed between them.
    Captions,
    /// No word times: each line's words spread over the time it lasts, by their length.
    #[default]
    Spread,
}

/// One word of a line and when it is sung (seconds in the song, on the same clock as the lines).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Word {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

impl Lyrics {
    /// Gives the lines word times found for them (YouTube's captions).
    pub fn with_heard(&mut self, words: Vec<Vec<Word>>) {
        if words.len() == self.lines.len() {
            self.words = words;
            self.timing = Timing::Captions;
        }
    }

    /// The line sung at `t` (synced lyrics only).
    pub fn current(&self, t: f64) -> Option<usize> {
        if !self.synced {
            return None;
        }
        let t = t + self.shift;
        let i = self.lines.partition_point(|(at, _)| *at <= t + 0.15);
        i.checked_sub(1)
    }

    /// When line `i` is sung, in the song.
    pub fn time_of(&self, i: usize) -> Option<f64> {
        self.lines.get(i).map(|l| (l.0 - self.shift).max(0.0))
    }

    /// The words of line `i` and when each is sung (the lines' clock: compare with the song's time plus `shift`).
    /// Measured times when the line has them, else its words spread over the time it lasts, longer words longer.
    pub fn words_of(&self, i: usize) -> Vec<Word> {
        if let Some(w) = self.words.get(i).filter(|w| !w.is_empty()) {
            return w.clone();
        }
        let Some((_, text)) = self.lines.get(i) else { return Vec::new() };
        let Some((start, span, total)) = self.spread(i) else {
            return text.split_whitespace().map(|p| Word { start: 0.0, end: 0.0, text: p.to_string() }).collect();
        };
        let mut at = start;
        text.split_whitespace()
            .map(|p| {
                let d = span * weight(p) / total;
                let w = Word { start: at, end: at + d, text: p.to_string() };
                at += d;
                w
            })
            .collect()
    }

    /// How line `i`'s words are spread when nothing timed them: (start, how long, the weight of all its words).
    fn spread(&self, i: usize) -> Option<(f64, f64, f64)> {
        let (start, text) = self.lines.get(i)?;
        let total: f64 = text.split_whitespace().map(weight).sum();
        if total <= 0.0 || !self.synced {
            return None;
        }
        let next = self.lines[i + 1..].iter().map(|l| l.0).find(|t| *t > *start).unwrap_or(start + 8.0);
        let span = match self.ends.get(i).copied().flatten() {
            // the source says when the singing of the line stops
            Some(end) if end > *start => (end.min(next) - start).max(0.3),
            // sung at about 13 letters a second at the slowest: a long silence after the line is not part of it
            _ => (next - start).min(total * 0.115 + 0.6).max(0.3),
        };
        // an estimate ends the last word half a second before the next line when the gap allows: a view that clears
        // the line just before the next one still shows that word
        let room = next - start;
        let span = span.min((room - 0.5).max(room * 0.7)).max(0.3f64.min(room));
        Some((*start, span, total))
    }

    /// Where the song is in line `i` at `t` (the song's time): the word being sung and how far into it (0 to 1).
    /// None before the line's first word; after its last one, that word, done. Cheap: nothing is copied.
    pub fn word_at(&self, i: usize, t: f64) -> Option<(usize, f32)> {
        let t = t + self.shift;
        if let Some(w) = self.words.get(i).filter(|w| !w.is_empty()) {
            let k = w.iter().rposition(|w| w.start <= t)?;
            return Some((k, Self::fraction(t, w[k].start, w[k].end)));
        }
        let (start, span, total) = self.spread(i)?;
        let mut at = start;
        let mut found = None;
        for (k, p) in self.lines[i].1.split_whitespace().enumerate() {
            if at > t {
                break;
            }
            let d = span * weight(p) / total;
            found = Some((k, Self::fraction(t, at, at + d)));
            at += d;
        }
        found
    }

    fn fraction(t: f64, start: f64, end: f64) -> f32 {
        (((t - start) / (end - start).max(0.01)) as f32).clamp(0.0, 1.0)
    }
}

/// What is known of a song's lyrics.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub lyrics: Option<Lyrics>,
    /// Why there are none.
    pub why: Why,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Why {
    #[default]
    NotFound,
    /// Nobody sings in this song.
    Instrumental,
    /// The person said there are none ("No lyrics").
    Hidden,
    /// The network failed: they may exist.
    Offline,
}

/// Lyrics found somewhere, for one song.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// "LRCLIB", "YouTube Music (…)", "YouTube: English"…
    pub source: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub dur: f64,
    pub synced: bool,
    pub fit: Match,
    pub id: String,
    /// LRC, or plain lines.
    pub text: String,
}

impl Found {
    /// Right for this recording, in time.
    pub fn same(&self) -> bool {
        self.fit == Match::Same
    }
    fn name(&self) -> String {
        format!("{} — {}, {:.0}", self.title, self.artist, self.dur)
    }
    /// What is shown: without its timing when it is another recording's.
    fn shown(&self) -> String {
        if self.synced && self.fit != Match::Same {
            parse(&self.text).lines.iter().map(|l| l.1.as_str()).collect::<Vec<_>>().join("\n")
        } else {
            self.text.clone()
        }
    }
    /// The first words, for the list to choose from.
    pub fn preview(&self) -> String {
        let l = parse(&self.text);
        l.lines.iter().map(|l| l.1.as_str()).filter(|l| !l.is_empty()).take(2).collect::<Vec<_>>().join(" / ")
    }
}

/// Reads LRC text ("[01:02.34]words", with word tags "<01:02.80>" or not); plain text gives unsynced lines.
pub fn parse(text: &str) -> Lyrics {
    let mut lines: Vec<(f64, String)> = Vec::new();
    // per line: its tagged words and end (same order as `lines` until sorted)
    let mut timed: Vec<(Vec<Word>, Option<f64>)> = Vec::new();
    let mut offset = 0.0;
    for raw in text.lines() {
        let mut rest = raw.trim();
        if let Some(o) = rest.strip_prefix("[offset:").and_then(|r| r.strip_suffix(']')) {
            offset = o.trim().parse::<f64>().unwrap_or(0.0) / 1000.0;
            continue;
        }
        let mut times = Vec::new();
        while let Some(r) = rest.strip_prefix('[') {
            let Some(end) = r.find(']') else { break };
            let tag = &r[..end];
            match parse_time(tag) {
                Some(t) => times.push(t),
                None => {
                    // [ar:], [ti:]… : metadata, not a line
                    if tag.contains(':') && tag.chars().next().is_some_and(|c| c.is_alphabetic()) {
                        times.clear();
                        rest = "";
                        break;
                    }
                }
            }
            rest = r[end + 1..].trim_start();
        }
        if times.is_empty() {
            if !raw.trim().starts_with('[') {
                lines.push((f64::NAN, tags::read(raw.trim(), 0.0).text));
                timed.push((Vec::new(), None));
            }
            continue;
        }
        let first = times[0];
        let tagged = tags::read(rest.trim(), first);
        for t in times {
            // word tags are times in the song: a line sung again later moves its words with it
            let d = t - first - offset;
            let words = tagged.words.iter().map(|w| Word { start: w.start + d, end: w.end + d, text: w.text.clone() }).collect();
            lines.push(((t - offset).max(0.0), tagged.text.clone()));
            timed.push((words, tagged.end.map(|e| e + d)));
        }
    }
    let synced = lines.iter().any(|(t, _)| !t.is_nan());
    if !synced {
        for l in lines.iter_mut() {
            l.0 = 0.0;
        }
        while lines.first().is_some_and(|l| l.1.is_empty()) {
            lines.remove(0);
        }
        while lines.last().is_some_and(|l| l.1.is_empty()) {
            lines.pop();
        }
        return Lyrics { lines, synced, ..Default::default() };
    }
    // a stray line without a time among timed ones (a blank line, a credit)
    type Timed = (Vec<Word>, Option<f64>);
    let mut all: Vec<((f64, String), Timed)> = lines.into_iter().zip(timed).filter(|(l, _)| !l.0.is_nan()).collect();
    all.sort_by(|a, b| a.0.0.partial_cmp(&b.0.0).unwrap_or(std::cmp::Ordering::Equal));
    let (lines, timed): (Vec<_>, Vec<_>) = all.into_iter().unzip();
    let (mut words, ends): (Vec<Vec<Word>>, Vec<Option<f64>>) = timed.into_iter().unzip();
    // a last word nothing ends: at a singer's pace, and before the next line
    for (i, ws) in words.iter_mut().enumerate() {
        let next = lines[i + 1..].iter().map(|l| l.0).find(|t| *t > lines[i].0).unwrap_or(f64::INFINITY);
        if let Some(w) = ws.last_mut()
            && w.end.is_nan()
        {
            w.end = (w.start + weight(&w.text) * 0.11 + 0.3).min(next).max(w.start + 0.05);
        }
    }
    let timing = if words.iter().any(|w| !w.is_empty()) { Timing::Tags } else { Timing::Spread };
    if timing == Timing::Spread {
        words = Vec::new();
    }
    let ends = if ends.iter().any(Option::is_some) { ends } else { Vec::new() };
    Lyrics { lines, synced, words, ends, timing, ..Default::default() }
}

/// What a word weighs in the time of its line: its letters and a little more (the breath between two words).
pub fn weight(p: &str) -> f64 {
    p.chars().filter(|c| c.is_alphanumeric()).count() as f64 + 1.5
}

/// "01:02.50" (minutes, seconds); also "01:02:50" (the hundredths after a colon, as some programs write them) and
/// "00:01:02.50" (hours first, the seconds with their dot).
fn parse_time(tag: &str) -> Option<f64> {
    let parts: Vec<&str> = tag.split(':').map(str::trim).collect();
    let num = |s: &str| s.replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0);
    match parts.as_slice() {
        [m, s] => {
            let m: f64 = m.parse().ok()?;
            let s: f64 = s.replace(',', ".").parse().ok()?;
            Some(m * 60.0 + s)
        }
        [h, m, s] if s.contains(['.', ',']) => {
            let (h, m, s) = (num(h)?, num(m)?, num(s)?);
            (m < 60.0 && s < 60.0).then_some(h * 3600.0 + m * 60.0 + s)
        }
        [m, s, f] if !s.contains(['.', ',']) && !f.is_empty() && f.len() <= 3 && f.bytes().all(|b| b.is_ascii_digit()) => {
            let (m, s) = (num(m)?, num(s)?);
            (s < 60.0).then(|| m * 60.0 + s + num(&format!("0.{f}")).unwrap_or(0.0))
        }
        _ => None,
    }
}

/// LRC text from timed lines.
fn to_lrc(lines: &[(f64, String)]) -> String {
    lines.iter().map(|(t, l)| format!("[{:02}:{:05.2}]{l}\n", (t / 60.0) as u32, t % 60.0)).collect()
}

/// Real lyrics: at least two lines of words.
fn usable(text: &str) -> bool {
    let l = parse(text);
    let words: Vec<&str> = l.lines.iter().map(|l| l.1.trim()).filter(|l| l.chars().any(char::is_alphanumeric)).collect();
    words.len() >= 2 && words.iter().map(|w| w.chars().count()).sum::<usize>() >= 12
}

// ───────────────────────── kept per song ─────────────────────────

const DAY: u64 = 86_400;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Record {
    /// The song's key (the file is named after its hash).
    key: String,
    /// "": found or not by the app; "chosen": by the person; "none": the person wants none.
    pick: String,
    text: String,
    source: String,
    /// The song they were found as ("title — artist, seconds").
    found_as: String,
    instrumental: bool,
    shift: f64,
    /// Searches without timed lyrics so far, and when to search again.
    tries: u32,
    next: u64,
    /// The song's title or artist changed since the search that gave this text: it stays until a search with the new
    /// names answers, whatever that one finds.
    renamed: bool,
}

#[cfg(test)]
thread_local! {
    /// A test's own folder for the records (never the person's).
    static TEST_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn lyrics_dir() -> PathBuf {
    #[cfg(test)]
    if let Some(d) = TEST_DIR.with(|d| d.borrow().clone()) {
        return d;
    }
    data_dir().join("lyrics")
}

/// The name (without its extensions) of a song's lyrics files: its record and its word times.
pub fn record_stem(key: &str) -> String {
    format!("{:016x}", crate::yt::fnv(key))
}

/// A record the person made (lyrics chosen, imported or hidden, the timing moved): never deleted to make room.
pub fn made_by_person(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Record>(bytes).is_ok_and(|r| !r.pick.is_empty() || r.shift != 0.0)
}

fn record_file(key: &str) -> PathBuf {
    lyrics_dir().join(format!("{:016x}.json", crate::yt::fnv(key)))
}

impl Record {
    fn load(key: &str) -> Option<Record> {
        let r: Record = serde_json::from_slice(&std::fs::read(record_file(key)).ok()?).ok()?;
        (r.key == key).then_some(r)
    }
    fn load_or_new(key: &str) -> Record {
        Record::load(key).unwrap_or_else(|| Record { key: key.into(), ..Default::default() })
    }
    fn save(&self) {
        let f = record_file(&self.key);
        let _ = f.parent().map(std::fs::create_dir_all);
        let tmp = f.with_extension("tmp");
        if let Ok(b) = serde_json::to_vec(self)
            && std::fs::write(&tmp, b).is_ok()
        {
            let _ = std::fs::rename(&tmp, f);
        }
    }
    fn answer(&self) -> Answer {
        if self.pick == "none" {
            return Answer { lyrics: None, why: Why::Hidden };
        }
        if self.text.is_empty() {
            return Answer { lyrics: None, why: if self.instrumental { Why::Instrumental } else { Why::NotFound } };
        }
        let mut l = parse(&self.text);
        l.source = self.source.clone();
        l.shift = self.shift;
        Answer { lyrics: Some(l), why: Why::NotFound }
    }
}

/// A song's file was moved, so it has another key: its lyrics and their word times follow (a few small files). What the
/// person chose is never replaced by what a search found.
pub fn rekey(old: &str, new: &str) {
    timing::rekey(old, new);
    let Some(was) = Record::load(old) else { return };
    let person = |r: &Record| !r.pick.is_empty() || r.shift != 0.0;
    if Record::load(new).is_none_or(|n| person(&was) && !person(&n)) {
        Record { key: new.into(), ..was }.save();
        // (not written: the old one stays)
        if Record::load(new).is_none() {
            return;
        }
    }
    let _ = std::fs::remove_file(record_file(old));
}

/// The title or artist of a song was changed by the person: its lyrics are searched for again with the new names at the
/// next play. What the person chose stays.
pub fn renamed(key: &str) {
    if let Some(r) = Record::load(key).filter(|r| r.pick.is_empty()) {
        Record { renamed: true, tries: 0, next: 0, ..r }.save();
    }
}

/// When to look again after `tries` searches in vain: a day, a week, then every four weeks.
fn wait(tries: u32) -> u64 {
    match tries {
        0 | 1 => DAY,
        2 => 7 * DAY,
        _ => 28 * DAY,
    }
}

/// How versions before 1.3 kept them: by artist and title, "[none]" for good when nothing was found.
fn old_file(t: &Track) -> PathBuf {
    lyrics_dir().join(format!("{:016x}.lrc", crate::yt::fnv(&format!("{}\u{1}{}", t.artist.to_lowercase(), t.title.to_lowercase()))))
}

/// The lyrics of a song (blocking: files and network). `again`: search now, even if nothing was found recently.
pub fn find(t: &Track, again: bool) -> Answer {
    let rec = Record::load_or_new(&t.key);
    // 1. what the person chose
    if !rec.pick.is_empty() {
        return rec.answer();
    }
    // 2. a .lrc next to the file, or the file's own tag
    if let Some(mut l) = t.path.as_deref().and_then(beside) {
        l.shift = rec.shift;
        return Answer { lyrics: Some(l), why: Why::NotFound };
    }
    // 3. found before (or recently searched in vain)
    if !again && rec.tries > 0 && now() < rec.next {
        return rec.answer();
    }
    // 4. online
    search_online(t, rec)
}

fn search_online(t: &Track, rec: Record) -> Answer {
    keep_found(t, rec, best_online(t))
}

/// What a search found, kept with the record it began with.
fn keep_found(t: &Track, mut rec: Record, s: Search) -> Answer {
    let better = s.best.filter(|f| rec.text.is_empty() || rec.renamed || f.synced && f.same());
    match better {
        Some(f) => {
            rec.text = f.shown();
            rec.source = f.source.clone();
            rec.found_as = f.name();
            rec.instrumental = false;
            // timed lyrics stay; for the others, timed ones may come (at the next play when a source did not answer:
            // it may have them)
            if parse(&rec.text).synced {
                rec.tries += 1;
                rec.next = u64::MAX;
            } else if s.error {
                rec.next = 0;
            } else {
                rec.tries += 1;
                rec.next = now() + wait(rec.tries + 1);
            }
            store(rec).answer()
        }
        None if s.error => {
            // not a miss: asked again at the next play
            if rec.text.is_empty()
                && let Ok(old) = std::fs::read_to_string(old_file(t))
                && usable(&old)
            {
                let mut l = parse(&old);
                l.source = "LRCLIB".into();
                l.shift = rec.shift;
                return Answer { lyrics: Some(l), why: Why::NotFound };
            }
            let a = rec.answer();
            Answer { why: if a.lyrics.is_none() && !rec.instrumental { Why::Offline } else { a.why }, ..a }
        }
        None => {
            if rec.renamed {
                (rec.text, rec.source, rec.found_as) = Default::default();
            }
            rec.instrumental = s.instrumental;
            rec.tries += 1;
            rec.next = now() + wait(rec.tries);
            store(rec).answer()
        }
    }
}

/// Keeps what a search found, unless the person chose meanwhile (a search takes seconds: lyrics imported or chosen,
/// "No lyrics", during it win); the timing they set meanwhile stays. What is kept is returned.
fn store(mut rec: Record) -> Record {
    let now_kept = Record::load_or_new(&rec.key);
    // (nor what was found under a name the song had when the search began)
    if !now_kept.pick.is_empty() || now_kept.renamed && !rec.renamed {
        return now_kept;
    }
    rec.renamed = false;
    rec.shift = now_kept.shift;
    rec.save();
    rec
}

struct Search {
    best: Option<Found>,
    instrumental: bool,
    error: bool,
}

/// The first sure lyrics: timed ones of this recording from LRCLIB, then from YouTube Music, then untimed ones, then
/// the captions of the video.
fn best_online(t: &Track) -> Search {
    match &t.upload {
        // somebody's upload of a song that never came out: looked for as what it is (a demo is not the song), and only
        // the words of this very recording (another song often has its name)
        Some(u) => best_at_least(&Track { title: u.whole_title(&t.title), ..t.clone() }, Match::Same),
        None => best_at_least(t, Match::Words),
    }
}

fn best_at_least(t: &Track, least: Match) -> Search {
    let mut l = lrclib::search(t, false);
    let mut error = l.error.is_some();
    l.found.retain(|f| f.fit >= least);
    let timed = |f: &Found| f.synced && f.same();
    if let Some(f) = l.found.iter().find(|f| timed(f)) {
        return Search { best: Some(f.clone()), instrumental: false, error };
    }
    let mut y = youtube::music(t, false).unwrap_or_else(|_| {
        error = true;
        Vec::new()
    });
    y.retain(|f| f.fit >= least);
    if let Some(f) = y.iter().find(|f| timed(f)) {
        return Search { best: Some(f.clone()), instrumental: false, error };
    }
    // untimed: of this recording first
    let mut rest: Vec<Found> = l.found.into_iter().chain(y).collect();
    rest.sort_by_key(|f| std::cmp::Reverse(f.fit));
    if let Some(f) = rest.into_iter().next() {
        return Search { best: Some(f), instrumental: false, error };
    }
    if l.instrumental {
        return Search { best: None, instrumental: true, error: false };
    }
    match youtube::captions(t, false) {
        Ok(c) => Search { best: c.into_iter().find(timed), instrumental: false, error },
        // a video without captions, or no yt-dlp: not a failure of the search
        Err(_) => Search { best: None, instrumental: false, error },
    }
}

/// Everything that could be the lyrics of this song, given source by source (blocking).
pub fn others(t: &Track, mut each: impl FnMut(Vec<Found>)) {
    let l = lrclib::search(t, true);
    each(l.found.into_iter().take(12).collect());
    each(youtube::music(t, true).unwrap_or_default());
    each(youtube::captions(t, true).unwrap_or_default());
}

/// The person chose these lyrics: never replaced by a search.
pub fn choose(t: &Track, f: &Found) {
    let mut r = Record::load_or_new(&t.key);
    r.pick = "chosen".into();
    // chosen with its timing, even from another recording: the timing can be shifted
    r.text = f.text.clone();
    r.source = f.source.clone();
    r.found_as = f.name();
    r.save();
}

/// The person wants no lyrics for this song.
pub fn hide(t: &Track) {
    let mut r = Record::load_or_new(&t.key);
    r.pick = "none".into();
    r.save();
}

/// Forgets the person's choice: the app searches by itself again.
pub fn automatic(t: &Track) {
    let r = Record::load_or_new(&t.key);
    Record { key: r.key, shift: r.shift, ..Default::default() }.save();
}

/// True: the person chose these lyrics (or chose to have none).
pub fn picked(t: &Track) -> bool {
    Record::load(&t.key).is_some_and(|r| !r.pick.is_empty())
}

/// The timing of a song's lyrics, kept.
pub fn set_shift(t: &Track, shift: f64) {
    let mut r = Record::load_or_new(&t.key);
    r.shift = shift;
    r.save();
}

/// A .lrc (or .txt) file the person gives for this song. Err: no lyrics in it.
pub fn import(t: &Track, file: &Path) -> Result<(), ()> {
    let text = std::fs::metadata(file).ok().filter(|m| m.len() < 2_000_000).and_then(|_| std::fs::read(file).ok()).map(|b| decode(&b)).ok_or(())?;
    if parse(&text).lines.iter().all(|l| l.1.is_empty()) {
        return Err(());
    }
    let mut r = Record::load_or_new(&t.key);
    r.pick = "chosen".into();
    r.text = text;
    r.source = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    r.shift = 0.0;
    r.save();
    Ok(())
}

/// UTF-8, UTF-16 (with its mark), or Windows' western letters.
fn decode(b: &[u8]) -> String {
    match b {
        [0xff, 0xfe, rest @ ..] => String::from_utf16_lossy(&rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()),
        [0xfe, 0xff, rest @ ..] => String::from_utf16_lossy(&rest.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>()),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8(b.to_vec()).unwrap_or_else(|_| b.iter().map(|c| *c as char).collect()),
    }
}

fn beside(p: &Path) -> Option<Lyrics> {
    let file = std::fs::read(p.with_extension("lrc")).ok().map(|b| (decode(&b), "file"));
    let (text, source) = file.or_else(|| embedded(p).map(|s| (s, "tag")))?;
    let mut l = parse(&text);
    l.source = source.into();
    (!l.lines.is_empty()).then_some(l)
}

fn embedded(p: &Path) -> Option<String> {
    use lofty::{file::TaggedFileExt, tag::ItemKey};
    let f = lofty::read_from_path(p).ok()?;
    let tag = f.primary_tag().or_else(|| f.first_tag())?;
    tag.get_string(&ItemKey::Lyrics).map(String::from).filter(|s| !s.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc() {
        let l = parse("[ar:Someone]\n[00:12.50]Hello\n[00:15.00][01:15.00]Again\n[00:20]Bye");
        assert!(l.synced);
        assert_eq!(l.lines, vec![(12.5, "Hello".into()), (15.0, "Again".into()), (20.0, "Bye".into()), (75.0, "Again".into())]);
        assert_eq!(l.current(14.0), Some(0));
        assert_eq!(l.current(5.0), None);
        assert_eq!(l.current(100.0), Some(3));
        let p = parse("\nJust words\nand more\n");
        assert!(!p.synced);
        assert_eq!(p.lines.len(), 2);
        // a line without a time among timed ones does not make them untimed
        let m = parse("[00:01.00]One\nstray\n[00:02.00]Two");
        assert!(m.synced && m.lines.len() == 2);
        assert_eq!(parse(&to_lrc(&l.lines)).lines, l.lines);
        assert!(!usable("♪\n♪\n") && usable("the kettle hums\nthe lamp agrees"));
    }

    /// Some programs write the hundredths after a colon ("[01:02:50]"), and a few put the hours first
    /// ("[00:01:02.50]"): those files are timed lyrics too, not lines to drop.
    #[test]
    fn lrc_times_written_with_a_colon() {
        let l = parse("[ti:Paper Kettle]\n[00:12:50]the kettle hums\n[00:15:05]the lamp agrees\n[01:02:00]good night");
        assert!(l.synced, "{l:?}");
        assert_eq!(l.lines, vec![(12.5, "the kettle hums".into()), (15.05, "the lamp agrees".into()), (62.0, "good night".into())]);
        // hours first, with the hundredths after a dot
        let l = parse("[00:01:02.50]one\n[01:00:00.00]two");
        assert_eq!(l.lines, vec![(62.5, "one".into()), (3600.0, "two".into())]);
        // word tags written the same way
        let l = parse("[00:10:00]<00:10:00>Paper <00:10:50>lanterns <00:11:20>");
        assert_eq!(l.words[0].iter().map(|w| (w.start, w.end)).collect::<Vec<_>>(), vec![(10.0, 10.5), (10.5, 11.2)]);
        // such a file is accepted when the person gives it
        assert!(usable("[00:01:00]the kettle hums\n[00:03:00]the lamp agrees"));
        // what is not a time stays out
        assert_eq!(parse_time("1:2:3:4"), None);
        assert_eq!(parse_time("ab:cd"), None);
        assert_eq!(parse_time("00:61:00"), None);
    }

    #[test]
    fn shifting() {
        let mut l = parse("[00:10.00]One\n[00:20.00]Two");
        assert_eq!(l.current(19.0), Some(0));
        l.shift = 1.5; // earlier
        assert_eq!(l.current(19.0), Some(1));
        assert_eq!(l.time_of(1), Some(18.5));
        l.shift = -1.5; // later
        assert_eq!(l.current(20.5), Some(0));
        assert_eq!(l.time_of(1), Some(21.5));
    }

    #[test]
    fn word_tags_in_lrc() {
        let l = parse(
            "[offset:500]
[00:10.50]<00:10.50>Paper <00:11.00>lanterns <00:12.00>
[00:20.00][00:40.00]<00:20.00>glow <00:20.80>on
[00:30.00]plain line",
        );
        assert_eq!(l.timing, Timing::Tags);
        assert_eq!(l.lines[0], (10.0, "Paper lanterns".to_string()));
        assert_eq!(l.words[0].iter().map(|w| (w.start, w.end)).collect::<Vec<_>>(), vec![(10.0, 10.5), (10.5, 11.5)]);
        // the line sung again: its words move with it; its last word ends at a singer's pace, before the next line
        assert_eq!(l.words[3][1].start, 39.5 + 0.8);
        assert!(l.words[3][1].end > 40.3 && l.words[3][1].end < 41.0);
        // an untagged line: spread
        assert!(l.words[2].is_empty());
        assert_eq!(l.words_of(2).len(), 2);
        assert_eq!(l.word_at(0, 10.75), Some((1, 0.25)));
        assert_eq!(l.word_at(0, 9.0), None);
    }

    #[test]
    fn spread_words() {
        let mut l = parse(
            "[00:10.00]one two three four five six seven eight nine ten
[00:13.00]next",
        );
        let w = l.words_of(0);
        assert_eq!(w.len(), 10);
        assert!(w.windows(2).all(|p| (p[0].end - p[1].start).abs() < 1e-9));
        // the last word ends half a second before the next line
        assert!((w[9].end - 12.5).abs() < 1e-9, "{}", w[9].end);
        assert_eq!(l.word_at(0, 10.0).map(|x| x.0), Some(0));
        assert_eq!(l.word_at(0, 12.9), Some((9, 1.0)));
        // a known end (YouTube Music's) is used
        l.ends = vec![Some(11.0), None];
        assert!((l.words_of(0)[9].end - 11.0).abs() < 1e-9);
        // and the person's shift
        l.shift = 1.0;
        assert_eq!(l.word_at(0, 9.0).map(|x| x.0), Some(0));
    }

    /// A search takes seconds (LRCLIB, YouTube Music, the captions): what the person does meanwhile for that song (an
    /// imported .lrc, "No lyrics", the timing moved) is not undone when the search ends and keeps what it found.
    #[test]
    fn a_choice_made_during_a_search_is_kept() {
        let d = std::env::temp_dir().join(format!("plume-music-test-lyrics-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        TEST_DIR.with(|x| *x.borrow_mut() = Some(d.clone()));
        let t = Track { key: "yt:race0000001".into(), title: "Paper Kettle".into(), artist: "The Tin Boats".into(), ..Default::default() };
        let found = |mut r: Record| {
            r.text = "[00:01.00]the kettle hums\n[00:03.00]the lamp agrees".into();
            r.source = "LRCLIB".into();
            r.tries += 1;
            r.next = u64::MAX;
            r
        };
        // "No lyrics" while the search runs
        let searching = Record::load_or_new(&t.key);
        hide(&t);
        let a = store(found(searching)).answer();
        assert_eq!((a.lyrics.is_none(), a.why), (true, Why::Hidden));
        assert_eq!(Record::load(&t.key).unwrap().pick, "none");
        // a .lrc imported while the search runs
        automatic(&t);
        let searching = Record::load_or_new(&t.key);
        let lrc = d.join("mine.lrc");
        std::fs::write(&lrc, "[00:02.00]my own first line\n[00:04.00]and my own second line").unwrap();
        import(&t, &lrc).unwrap();
        let a = store(found(searching)).answer();
        assert_eq!(a.lyrics.map(|l| l.lines[0].1.clone()).as_deref(), Some("my own first line"));
        assert_eq!(Record::load(&t.key).unwrap().source, "mine.lrc");
        // the timing moved while the search runs: kept with what was found
        automatic(&t);
        let searching = Record::load_or_new(&t.key);
        set_shift(&t, 0.75);
        let a = store(found(searching)).answer();
        assert_eq!(a.lyrics.map(|l| l.shift), Some(0.75));
        let kept = Record::load(&t.key).unwrap();
        assert_eq!((kept.shift, kept.source.as_str()), (0.75, "LRCLIB"));
        TEST_DIR.with(|x| *x.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The title or artist corrected: what was found under the old names is searched for again at the next play, and gives
    /// way to whatever the new names give. What the person chose stays.
    #[test]
    fn a_song_renamed_is_searched_for_again() {
        let d = std::env::temp_dir().join(format!("plume-music-test-lyrics-renamed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        TEST_DIR.with(|x| *x.borrow_mut() = Some(d.clone()));
        let t = Track { key: "yt:renamed0001".into(), title: "Paper Kettle".into(), artist: "The Tin Boats".into(), ..Default::default() };
        let old = || Record {
            key: t.key.clone(),
            text: "[00:01.00]the wrong song\n[00:03.00]sings".into(),
            source: "LRCLIB".into(),
            tries: 1,
            next: u64::MAX,
            shift: 0.5,
            ..Default::default()
        };
        let first = |a: Answer| a.lyrics.map(|l| (l.lines[0].1.clone(), l.shift));
        let wrong = Some(("the wrong song".to_string(), 0.5));
        let to_search = || Record::load(&t.key).is_some_and(|r| r.tries == 0 && now() >= r.next);
        let nothing = |error| Search { best: None, instrumental: false, error };
        let plain = Found {
            text: "the kettle hums\nthe lamp agrees".into(),
            source: "LRCLIB".into(),
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: String::new(),
            dur: 200.0,
            synced: false,
            fit: Match::Same,
            id: String::new(),
        };
        old().save();
        assert!(!to_search());
        renamed(&t.key);
        assert!(to_search());
        // no network: what was there is still shown, and searched for again
        assert_eq!(first(keep_found(&t, Record::load(&t.key).unwrap(), nothing(true))), wrong);
        assert!(to_search());
        // the search begun under the old names ends now: not kept
        assert_eq!(first(keep_found(&t, old(), nothing(false))), wrong);
        assert!(to_search());
        // untimed lyrics of the right song replace the timed ones of the wrong one
        assert_eq!(first(keep_found(&t, Record::load(&t.key).unwrap(), Search { best: Some(plain), ..nothing(false) })), Some(("the kettle hums".into(), 0.5)));
        assert!(!to_search() && !Record::load(&t.key).unwrap().renamed);
        // nothing under the new names: nothing is shown
        old().save();
        renamed(&t.key);
        assert_eq!(first(keep_found(&t, Record::load(&t.key).unwrap(), nothing(false))), None);
        assert!(!to_search());
        // chosen by the person, or none wanted: as it was
        for pick in ["chosen", "none"] {
            Record { pick: pick.into(), ..old() }.save();
            renamed(&t.key);
            assert!(!to_search());
        }
        // never searched for: nothing to forget
        renamed("yt:neverheard1");
        assert!(Record::load("yt:neverheard1").is_none());
        TEST_DIR.with(|x| *x.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A file moved: the lyrics the person chose for the song are still there, under its new key.
    #[test]
    fn lyrics_follow_a_file_that_moves() {
        let d = std::env::temp_dir().join(format!("plume-music-test-lyrics-rekey-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        TEST_DIR.with(|x| *x.borrow_mut() = Some(d.clone()));
        let rec = |key: &str, pick: &str, text: &str| Record { key: key.into(), pick: pick.into(), text: text.into(), ..Default::default() }.save();
        let kept = |key: &str| Record::load(key).map(|r| (r.pick, r.text));
        let words = |key: &str| d.join(format!("{}.words.json", record_stem(key)));
        rec("f:a", "chosen", "mine");
        std::fs::write(words("f:a"), br#"{"key":"f:a","from":"x"}"#).unwrap();
        rekey("f:a", "f:b");
        assert_eq!((kept("f:a"), kept("f:b")), (None, Some(("chosen".into(), "mine".into()))));
        assert!(!words("f:a").exists() && std::fs::read_to_string(words("f:b")).unwrap().contains(r#""key":"f:b""#));
        // found by a search under the new key meanwhile: the person's choice wins, and never the other way
        rec("f:c", "", "found");
        rekey("f:b", "f:c");
        assert_eq!(kept("f:c"), Some(("chosen".into(), "mine".into())));
        rec("f:d", "", "found again");
        rekey("f:d", "f:c");
        assert_eq!((kept("f:c"), kept("f:d")), (Some(("chosen".into(), "mine".into())), None));
        rekey("f:none", "f:c");
        TEST_DIR.with(|x| *x.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn retries() {
        assert_eq!((wait(1), wait(2), wait(3), wait(9)), (DAY, 7 * DAY, 28 * DAY, 28 * DAY));
    }

    #[test]
    fn files_in_any_encoding() {
        let s = "[00:01.00]Été\n";
        let utf16: Vec<u8> = [0xff, 0xfe].into_iter().chain(s.encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
        assert_eq!(decode(&utf16), s);
        assert_eq!(decode(s.as_bytes()), s);
        assert_eq!(decode(&[0xef, 0xbb, 0xbf, b'a']), "a");
        assert_eq!(decode(&[0xc9, b't', 0xe9]), "Été");
    }

    /// Counts (never the words) over a list of songs: PLUME_LYRICS_LIST, a JSON array of songs.
    #[test]
    #[ignore] // network
    fn measure() {
        let list: Vec<Track> = serde_json::from_slice(&std::fs::read(std::env::var("PLUME_LYRICS_LIST").unwrap()).unwrap()).unwrap();
        let (mut synced, mut plain, mut none, mut offline) = (0, 0, 0, 0);
        let mut by: std::collections::BTreeMap<String, usize> = Default::default();
        for t in &list {
            let start = std::time::Instant::now();
            let a = find(t, true);
            let kind = match &a.lyrics {
                Some(l) if l.synced => "synced",
                Some(_) => "plain",
                None if a.why == Why::Offline => "offline",
                None => "none",
            };
            match kind {
                "synced" => synced += 1,
                "plain" => plain += 1,
                "offline" => offline += 1,
                _ => none += 1,
            }
            if let Some(l) = &a.lyrics {
                *by.entry(l.source.clone()).or_default() += 1;
            }
            println!("{kind:8} {:5.1} s  {}", start.elapsed().as_secs_f32(), t.title);
        }
        println!("songs {} synced {synced} plain {plain} none {none} offline {offline}\n{by:?}", list.len());
    }
}
