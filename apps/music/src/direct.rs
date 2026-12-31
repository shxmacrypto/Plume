//! A song's sound asked of YouTube itself, without yt-dlp: one question gives the address of the sound (about 0.2 s
//! against 2 s and more for a run of yt-dlp), another gives how loud the song is. yt-dlp stays behind, for whatever
//! this way cannot do.
//!
//! YouTube gives each anonymous visitor an id. Measured on 2026-12-23: with some of them every song is served, with
//! others every song is refused after its first megabyte (HTTP 403), whatever the song or the age of its address. So
//! an id that was seen to work is kept for a few hours (`KEEP`) and handed to yt-dlp too, which would otherwise draw
//! a new one, good or bad, at each run.

use crate::net;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// A visitor id is not used longer than this (nobody is followed for long under one id either).
const KEEP: u64 = 5 * 3600;
/// New visitors tried for one song before giving up.
const TRIES: usize = 6;
/// After that, the direct way rests (yt-dlp alone), so that no song pays for it again.
const REST: Duration = Duration::from_secs(10 * 60);
/// The visitor asked for the loudness was refused: not asked again before this.
const DEAF: Duration = Duration::from_secs(10 * 60);
/// How long YouTube is not asked for a visitor id after it gave none.
const SILENCE: Duration = Duration::from_secs(2);
/// YouTube refuses from the second megabyte on: a byte asked behind it tells whether a visitor is a good one.
pub const BEHIND: u64 = 1_200_000;
/// An answer that takes longer than this is not worth waiting for: yt-dlp instead.
const PATIENCE: u32 = 6_000;

/// How YouTube is asked: as a headset's player, which gets plain addresses (no script to run), like yt-dlp does.
struct Client {
    number: &'static str,
    version: &'static str,
    agent: &'static str,
    context: fn() -> Value,
}

/// Gives the addresses, says nothing of the loudness.
const VISION: Client = Client {
    number: "101",
    version: "1.02",
    agent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15",
    context: || json!({ "clientName": "VISIONOS", "clientVersion": "1.02", "deviceMake": "Apple", "deviceModel": "RealityDevice17,1", "osName": "visionOS", "osVersion": "26.5.23O471", "hl": "en", "gl": "US" }),
};
/// Says the loudness; its addresses are refused.
const QUEST: Client = Client {
    number: "28",
    version: "1.65.10",
    agent: "com.google.android.apps.youtube.vr.oculus/1.65.10 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip",
    context: || json!({ "clientName": "ANDROID_VR", "clientVersion": "1.65.10", "deviceMake": "Oculus", "deviceModel": "Quest 3", "androidSdkVersion": 32, "osName": "Android", "osVersion": "12L", "hl": "en", "gl": "US" }),
};

/// What is wanted of a video.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Want {
    /// Its sound: AAC, what the player reads as it arrives.
    Sound,
    /// Its picture alone, at this many lines: H.264 in MP4, what Windows always decodes (see `yt::clip_format`).
    Picture(u32),
}

/// Where a file of YouTube is (a song's sound, a video's picture).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    pub url: String,
    pub len: Option<u64>,
    /// When YouTube made this file: with the length, says that two addresses give the same bytes.
    pub made: String,
    /// The visitor it was given to.
    pub visitor: String,
}

impl Sound {
    /// The same file as `o`, byte for byte (a download can go on from one to the other).
    pub fn same_file(&self, o: &Sound) -> bool {
        self.len.is_some() && self.len == o.len && !self.made.is_empty() && self.made == o.made
    }
}

#[derive(Debug, PartialEq)]
pub enum Fail {
    /// This song cannot be had this way (withdrawn, not in this country, for signed-in people…).
    Song(String),
    /// The way itself does not work now: the network, or YouTube refuses every visitor.
    Way(String),
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Visitor {
    id: String,
    /// Unix seconds.
    born: u64,
    /// A song was served to it past its first megabyte.
    #[serde(skip)]
    proven: bool,
}

impl Visitor {
    fn fresh(&self, now: u64) -> bool {
        !self.id.is_empty() && self.born <= now && now - self.born < KEEP
    }
}

#[derive(Default)]
struct State {
    visitor: Option<Visitor>,
    /// The file was read.
    read: bool,
    rest_until: Option<Instant>,
    /// YouTube gave no visitor id a moment ago (no network): not asked again before this.
    silent_until: Option<Instant>,
    /// The visitor that asks how loud songs are: never the one songs are served to, which a refusal there would spend.
    ear: Option<Visitor>,
    deaf_until: Option<Instant>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);
/// One visitor is asked for at a time (two songs at once would draw two).
static ASKING: Mutex<()> = Mutex::new(());
static EAR: Mutex<()> = Mutex::new(());

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where the visitor that works is kept between two launches.
fn file() -> PathBuf {
    crate::library::data_dir().join("visitor.json")
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// YouTube's address (a test gives its own server; a test that gives none never reaches the real one).
fn base() -> Option<String> {
    #[cfg(any(test, feature = "test-hook"))]
    {
        if let Ok(b) = std::env::var("PLUME_MUSIC_YOUTUBE") {
            return Some(b);
        }
        if std::env::var_os("PLUME_MUSIC_TEST_PORT").is_some() {
            return None;
        }
    }
    Some("https://www.youtube.com".into())
}

/// The direct way can be tried now.
pub fn open() -> bool {
    base().is_some() && state().rest_until.is_none_or(|t| Instant::now() >= t)
}

/// YouTube refused every new visitor a moment ago: what it gives this way, it gives to nobody now.
pub fn refuses_all() -> bool {
    state().rest_until.is_some_and(|t| Instant::now() < t)
}

/// The visitor id written in YouTube's own start-up data (`/sw.js_data`): "Cgt…" or "Cgs…", base64 with "%3D".
fn visitor_in(text: &str) -> Option<String> {
    let b = text.as_bytes();
    let ok = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'%' | b'=');
    let mut at = 0;
    while let Some(i) = text[at..].find("\"Cg") {
        let from = at + i + 1;
        let len = b[from..].iter().take_while(|c| ok(**c)).count();
        // (a whole string of the JSON, long enough to be an id)
        if len >= 22 && b.get(from + len) == Some(&b'"') {
            return Some(text[from..from + len].replace("%3D", "="));
        }
        at = from + 1;
    }
    None
}

/// The current visitor, or a new one. None: YouTube gave none.
fn visitor() -> Option<Visitor> {
    let current = || {
        let mut s = state();
        if !s.read {
            s.read = true;
            s.visitor = read_from(&file());
        }
        s.visitor.clone().filter(|v| v.fresh(now()))
    };
    if let Some(v) = current() {
        return Some(v);
    }
    let _one = ASKING.lock().unwrap_or_else(|e| e.into_inner());
    // (another song got one meanwhile)
    if let Some(v) = current() {
        return Some(v);
    }
    // (songs that waited here for the same answer do not wait for it again one after the other)
    if state().silent_until.is_some_and(|t| Instant::now() < t) {
        return None;
    }
    let Some(id) = draw() else {
        state().silent_until = Some(Instant::now() + SILENCE);
        return None;
    };
    let v = Visitor { id, born: now(), proven: false };
    state().visitor = Some(v.clone());
    Some(v)
}

/// A new visitor id, as YouTube gives one to anybody.
fn draw() -> Option<String> {
    match net::request_within("GET", &format!("{}/sw.js_data", base()?), net::UA, &["Accept: */*"], None, PATIENCE) {
        Ok((200, data)) => visitor_in(&String::from_utf8_lossy(&data)),
        _ => None,
    }
}

/// The visitor that asks for the loudness (YouTube answers no question without one). None: none now.
fn ear() -> Option<String> {
    let _one = EAR.lock().unwrap_or_else(|e| e.into_inner());
    {
        let s = state();
        if s.deaf_until.is_some_and(|t| Instant::now() < t) {
            return None;
        }
        if let Some(v) = s.ear.as_ref().filter(|v| v.fresh(now())) {
            return Some(v.id.clone());
        }
    }
    let id = draw();
    let mut s = state();
    match &id {
        Some(id) => s.ear = Some(Visitor { id: id.clone(), born: now(), proven: false }),
        None => s.deaf_until = Some(Instant::now() + SILENCE),
    }
    id
}

fn read_from(file: &Path) -> Option<Visitor> {
    let v: Visitor = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    // (only what `visitor_in` could have found: it goes into an argument of yt-dlp)
    let ok = v.id.starts_with("Cg") && v.id.len() < 400 && v.id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'='));
    ok.then_some(v)
}

/// Songs are refused to this visitor: another one next time.
pub fn refused(id: &str) {
    let mut s = state();
    if s.visitor.as_ref().is_some_and(|v| v.id == id) {
        s.visitor = None;
        drop(s);
        let _ = std::fs::remove_file(file());
    }
}

/// A song was served to this visitor past its first megabyte: kept, for the next launch too.
pub fn served(id: &str) {
    let mut s = state();
    let Some(v) = s.visitor.as_mut().filter(|v| v.id == id && !v.proven) else { return };
    v.proven = true;
    let v = v.clone();
    drop(s);
    if let Ok(b) = serde_json::to_vec(&v) {
        let _ = crate::library::write_atomic(&file(), &b);
    }
}

/// The visitor songs are served to, for yt-dlp (None: none is known, yt-dlp draws its own).
pub fn good_visitor() -> Option<String> {
    let s = state();
    s.visitor.as_ref().filter(|v| v.proven && v.fresh(now())).map(|v| v.id.clone())
}

fn rest(why: &str) {
    state().rest_until = Some(Instant::now() + REST);
    crate::clip::log(format!("direct way: rests ({why})"));
}

fn ask(c: &Client, id: &str, visitor: &str) -> Result<Value, String> {
    let mut client = (c.context)();
    client["visitorData"] = json!(visitor);
    let body = json!({ "context": { "client": client }, "videoId": id, "contentCheckOk": true, "racyCheckOk": true }).to_string();
    let url = format!("{}/youtubei/v1/player?prettyPrint=false", base().ok_or("no YouTube in this test")?);
    let heads = [
        "Content-Type: application/json",
        "Origin: https://www.youtube.com",
        &format!("X-Youtube-Client-Name: {}", c.number),
        &format!("X-Youtube-Client-Version: {}", c.version),
        &format!("X-Goog-Visitor-Id: {visitor}"),
    ];
    match net::request_within("POST", &url, c.agent, &heads, Some(body.as_bytes()), PATIENCE)? {
        (200, b) => serde_json::from_slice(&b).map_err(|e| e.to_string()),
        (s, _) => Err(format!("HTTP {s}")),
    }
}

/// What YouTube says of a song: its sound, "another visitor", or no.
#[derive(Debug, PartialEq)]
enum Answer {
    Sound(Sound),
    Visitor,
    No(String),
}

/// This visitor is taken for a robot ("Sign in to confirm you're not a bot").
fn not_believed(v: &Value) -> bool {
    let reason = v["playabilityStatus"]["reason"].as_str().unwrap_or("");
    v["playabilityStatus"]["status"].as_str() == Some("LOGIN_REQUIRED") && (reason.contains("bot") || reason.is_empty())
}

/// The file wanted in a player's answer.
fn answer(v: &Value, want: Want, visitor: &str) -> Answer {
    let status = v["playabilityStatus"]["status"].as_str().unwrap_or("");
    let reason = v["playabilityStatus"]["reason"].as_str().unwrap_or("");
    match status {
        "OK" => {}
        // ("Sign in to confirm you're not a bot": the visitor; the others are about the song: its age limit…)
        _ if not_believed(v) => return Answer::Visitor,
        "" => return Answer::No("no answer".into()),
        s => return Answer::No(if reason.is_empty() { s.into() } else { reason.into() }),
    }
    let kind = match want {
        Want::Sound => ("audio/mp4", "mp4a"),
        Want::Picture(_) => ("video/mp4", "avc1"),
    };
    let mut found: Vec<&Value> = v["streamingData"]["adaptiveFormats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["mimeType"].as_str().is_some_and(|m| m.starts_with(kind.0) && m.contains(kind.1)) && f["url"].as_str().is_some())
        // (a voice dubbed in another language is not the song, nor is the sound flattened for small speakers)
        .filter(|f| f["audioTrack"]["audioIsDefault"].as_bool().unwrap_or(true) && !f["isDrc"].as_bool().unwrap_or(false))
        .collect();
    let best = |f: &Value| std::cmp::Reverse(f["bitrate"].as_u64().unwrap_or(0));
    match want {
        // 140 (128 kb/s) first, like yt-dlp's choice; else the best there is
        Want::Sound => found.sort_by_key(|f| (f["itag"].as_u64() != Some(140), best(f))),
        // the height closest to it without going over, else the smallest above
        Want::Picture(h) => found.sort_by_key(|f| {
            let lines = f["height"].as_u64().unwrap_or(0) as u32;
            (lines > h, lines.abs_diff(h), best(f))
        }),
    }
    let Some(f) = found.first() else { return Answer::No("no plain address".into()) };
    Answer::Sound(Sound {
        url: f["url"].as_str().unwrap_or("").to_string(),
        len: f["contentLength"].as_str().and_then(|n| n.parse().ok()),
        made: f["lastModified"].as_str().unwrap_or("").to_string(),
        visitor: visitor.to_string(),
    })
}

/// Whether the bytes behind the first megabyte are served at this address (None: the network did not say).
fn serves(s: &Sound) -> Option<bool> {
    let at = s.len.map_or(BEHIND, |l| l.saturating_sub(1).min(BEHIND));
    match net::request_within("GET", &s.url, net::UA, &["Accept: */*", &format!("Range: bytes={at}-{at}")], None, PATIENCE) {
        Ok((200 | 206, _)) => Some(true),
        Ok((403 | 429, _)) => Some(false),
        _ => None,
    }
}

/// Where the sound (or the picture) of the YouTube video `id` is, at an address seen to be served whole. Blocking:
/// usually 0.2 s, up to a few seconds when visitors have to be tried.
pub fn find(id: &str, want: Want) -> Result<Sound, Fail> {
    if !open() {
        return Err(Fail::Way("resting".into()));
    }
    // the visitor other songs were served to, if there is one
    let mut known = None;
    for _ in 0..TRIES {
        let Some(v) = visitor() else {
            // (no network, most often: nothing to rest from)
            return Err(Fail::Way("no visitor id".into()));
        };
        if v.proven {
            known = Some(v.clone());
        }
        let a = ask(&VISION, id, &v.id).map_err(Fail::Way)?;
        match answer(&a, want, &v.id) {
            Answer::Visitor => refused(&v.id),
            Answer::No(why) => return Err(Fail::Song(why)),
            Answer::Sound(s) => {
                if v.proven {
                    return Ok(s);
                }
                match serves(&s) {
                    Some(true) => {
                        // (a song shorter than that proves nothing of the others)
                        if s.len.is_some_and(|l| l > BEHIND) {
                            served(&v.id);
                        }
                        return Ok(s);
                    }
                    Some(false) => refused(&v.id),
                    // (a slow line, not a refusal: the download itself will tell, and goes on as another visitor)
                    None => return Ok(s),
                }
            }
        }
    }
    if let Some(v) = known {
        // refused to everyone, though others were served: this song. (Not sure of it any more: were it the way itself,
        // the next song would say so.)
        state().visitor = Some(Visitor { proven: false, ..v });
        return Err(Fail::Song("refused to every visitor".into()));
    }
    rest("every visitor refused");
    Err(Fail::Way("every visitor refused".into()))
}

// ───────────────────────── captions, search ─────────────────────────

/// One of the captions of a video.
#[derive(Clone, Debug, PartialEq)]
pub struct Caption {
    /// "en", "pt-BR"…
    pub lang: String,
    pub name: String,
    /// Heard by YouTube's speech recognition (else written by people).
    pub heard: bool,
    url: String,
}

impl Caption {
    /// Its text ("vtt", or "json3" with a time per word).
    pub fn text(&self, format: &str) -> Option<String> {
        let sep = if self.url.contains('?') { '&' } else { '?' };
        match net::request_within("GET", &format!("{}{sep}fmt={format}", self.url), VISION.agent, &["Accept: */*"], None, PATIENCE) {
            Ok((200, b)) if !b.is_empty() => String::from_utf8(b).ok(),
            _ => None,
        }
    }
}

fn captions_in(v: &Value) -> Vec<Caption> {
    let list = v.pointer("/captions/playerCaptionsTracklistRenderer/captionTracks").and_then(|c| c.as_array());
    let one = |c: &Value| {
        let name = &c["name"];
        let runs = || name["runs"].as_array().map(|r| r.iter().filter_map(|x| x["text"].as_str()).collect::<String>());
        Some(Caption {
            lang: c["languageCode"].as_str()?.to_string(),
            name: name["simpleText"].as_str().map(String::from).or_else(runs).unwrap_or_default(),
            heard: c["kind"].as_str() == Some("asr"),
            url: c["baseUrl"].as_str().map(|u| if u.starts_with('/') { format!("https://www.youtube.com{u}") } else { u.to_string() })?,
        })
    };
    list.into_iter().flatten().filter_map(one).collect()
}

/// The captions of a video (none is an answer too). Err: this way cannot tell.
pub fn captions(id: &str) -> Result<Vec<Caption>, String> {
    if !open() {
        return Err("resting".into());
    }
    let v = ask(&VISION, id, &visitor().ok_or("no visitor id")?.id)?;
    match v["playabilityStatus"]["status"].as_str() {
        Some("OK") => Ok(captions_in(&v)),
        s => Err(s.unwrap_or("no answer").into()),
    }
}

/// The first videos YouTube finds for `q`: (id, length in seconds, 0 when it is not said).
pub fn search(q: &str) -> Result<Vec<(String, f64)>, String> {
    let client = json!({ "clientName": "WEB", "clientVersion": "2.20241023.01.00", "hl": "en", "gl": "US" });
    // (params: videos only)
    let body = json!({ "context": { "client": client }, "query": q, "params": "EgIQAQ%3D%3D" }).to_string();
    let url = format!("{}/youtubei/v1/search?prettyPrint=false", base().ok_or("no YouTube in this test")?);
    match net::request_within("POST", &url, net::UA, &["Content-Type: application/json", "Origin: https://www.youtube.com"], Some(body.as_bytes()), PATIENCE)? {
        (200, b) => {
            let mut out = Vec::new();
            videos_in(&serde_json::from_slice(&b).map_err(|e| e.to_string())?, &mut out);
            Ok(out)
        }
        (s, _) => Err(format!("HTTP {s}")),
    }
}

/// The videos of a search's answer, in order.
fn videos_in(v: &Value, out: &mut Vec<(String, f64)>) {
    match v {
        Value::Object(o) => {
            if let Some(r) = o.get("videoRenderer") {
                // (an id goes into file names and arguments)
                if let Some(id) = r["videoId"].as_str().filter(|id| id.len() == 11 && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')) {
                    out.push((id.to_string(), r["lengthText"]["simpleText"].as_str().and_then(crate::yt::parse_clock).unwrap_or(0.0)));
                }
                return;
            }
            // (serde_json keeps an object's keys sorted: the list of results is one array, in its order)
            o.values().for_each(|x| videos_in(x, out));
        }
        Value::Array(a) => a.iter().for_each(|x| videos_in(x, out)),
        _ => {}
    }
}

// ───────────────────────── loudness ─────────────────────────

/// Loudness already asked (dB above YouTube's level; None: YouTube does not say), by video.
static LOUD: LazyLock<Mutex<HashMap<String, Option<f32>>>> = LazyLock::new(Default::default);

fn loud_in(v: &Value) -> Option<f32> {
    let l = v["playerConfig"]["audioConfig"]["loudnessDb"].as_f64()? as f32;
    (l.is_finite() && l.abs() < 60.0).then_some(l)
}

/// `loudness`, when it was asked already.
pub fn known_loudness(id: &str) -> Option<f32> {
    LOUD.lock().unwrap_or_else(|e| e.into_inner()).get(id).copied().flatten()
}

/// How much louder (or, below 0, quieter) than its own level (-14 LUFS) YouTube finds this song. Blocking, about
/// 0.25 s the first time. None: not known.
pub fn loudness(id: &str) -> Option<f32> {
    if let Some(l) = LOUD.lock().unwrap_or_else(|e| e.into_inner()).get(id) {
        return *l;
    }
    if !open() {
        return None;
    }
    let a = ask(&QUEST, id, &ear()?).ok()?;
    if not_believed(&a) {
        // (another visitor, later: until then songs are measured)
        let mut s = state();
        (s.ear, s.deaf_until) = (None, Some(Instant::now() + DEAF));
    }
    if a["playabilityStatus"]["status"].as_str() != Some("OK") {
        return None;
    }
    let l = loud_in(&a);
    let mut m = LOUD.lock().unwrap_or_else(|e| e.into_inner());
    if m.len() > 2000 {
        m.clear();
    }
    m.insert(id.to_string(), l);
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(status: &str, reason: &str, formats: Value) -> Value {
        json!({ "playabilityStatus": { "status": status, "reason": reason }, "streamingData": { "adaptiveFormats": formats } })
    }

    #[test]
    fn the_visitor_in_youtubes_data() {
        let id = "Cgt4eHh4eHh4eHh4eCiAwKrKBjIKCgJDQRIEGgAgNg";
        let text = format!(")]}}'\n[[\"yt.sw.adr\",null,[[[\"en\",\"CA\",\"Cg\",\"{id}%3D%3D\",null]]]]]");
        assert_eq!(visitor_in(&text), Some(format!("{id}==")));
        assert_eq!(visitor_in("[\"Cgshort\"]"), None);
        assert_eq!(visitor_in("[\"Cgt4eHh4eHh4eHh4eCiAwKrKBjI cut"), None);
        assert_eq!(visitor_in(""), None);
    }

    #[test]
    fn the_songs_own_sound_is_chosen() {
        let f = |itag: u64, mime: &str, more: Value| {
            let mut v = json!({ "itag": itag, "mimeType": mime, "url": format!("https://x/{itag}"), "bitrate": itag * 1000, "contentLength": "5000000", "lastModified": "17" });
            for (k, x) in more.as_object().unwrap() {
                v[k] = x.clone();
            }
            v
        };
        let aac = "audio/mp4; codecs=\"mp4a.40.2\"";
        let v = player(
            "OK",
            "",
            json!([
                f(251, "audio/webm; codecs=\"opus\"", json!({})),
                f(141, aac, json!({})),
                f(140, aac, json!({ "audioTrack": { "audioIsDefault": false } })),
                f(140, aac, json!({ "isDrc": true })),
                f(140, aac, json!({ "url": "https://x/right" })),
            ]),
        );
        let Answer::Sound(s) = answer(&v, Want::Sound, "me") else { panic!() };
        assert_eq!((s.url.as_str(), s.len, s.made.as_str(), s.visitor.as_str()), ("https://x/right", Some(5_000_000), "17", "me"));
        // no 140: the best AAC
        let v = player("OK", "", json!([f(139, aac, json!({})), f(141, aac, json!({}))]));
        let Answer::Sound(s) = answer(&v, Want::Sound, "me") else { panic!() };
        assert_eq!(s.url, "https://x/141");
        // addresses that need a script are of no use
        assert!(matches!(answer(&player("OK", "", json!([{ "itag": 140, "mimeType": aac, "signatureCipher": "s=1" }])), Want::Sound, "me"), Answer::No(_)));
    }

    #[test]
    fn the_picture_closest_to_the_height_wanted() {
        let f = |h: u64, codec: &str| json!({ "itag": h, "mimeType": format!("video/mp4; codecs=\"{codec}\""), "height": h, "url": format!("https://x/{h}{codec}"), "bitrate": h });
        let v = player("OK", "", json!([f(1080, "avc1.6"), f(720, "av01.0"), f(720, "avc1.4"), f(360, "avc1.4")]));
        let at = |h: u32| match answer(&v, Want::Picture(h), "me") {
            Answer::Sound(s) => s.url,
            a => panic!("{a:?}"),
        };
        assert_eq!(
            [at(1080), at(1000), at(720), at(144), at(2160)],
            ["https://x/1080avc1.6", "https://x/720avc1.4", "https://x/720avc1.4", "https://x/360avc1.4", "https://x/1080avc1.6"]
        );
    }

    #[test]
    fn captions_and_videos_are_read() {
        let v = json!({ "captions": { "playerCaptionsTracklistRenderer": { "captionTracks": [
            { "baseUrl": "https://y/api/timedtext?v=1", "languageCode": "en", "name": { "simpleText": "English" } },
            { "baseUrl": "/api/timedtext?v=2", "languageCode": "en", "kind": "asr", "name": { "runs": [{ "text": "English " }, { "text": "(auto)" }] } },
            { "languageCode": "fr" }
        ] } } });
        let c = captions_in(&v);
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].name.as_str(), c[0].heard, c[1].name.as_str(), c[1].heard), ("English", false, "English (auto)", true));
        assert_eq!(c[1].url, "https://www.youtube.com/api/timedtext?v=2");
        let v = json!({ "contents": [{ "videoRenderer": { "videoId": "abcdefghij1", "lengthText": { "simpleText": "3:22" } } }, { "x": { "videoRenderer": { "videoId": "abcdefghij2" } } }, { "videoRenderer": { "videoId": "../evil" } }] });
        let mut out = Vec::new();
        videos_in(&v, &mut out);
        assert_eq!(out, vec![("abcdefghij1".into(), 202.0), ("abcdefghij2".into(), 0.0)]);
    }

    #[test]
    fn a_refusal_is_about_the_visitor_or_the_song() {
        assert_eq!(answer(&player("LOGIN_REQUIRED", "Sign in to confirm you’re not a bot", json!([])), Want::Sound, "me"), Answer::Visitor);
        assert!(matches!(answer(&player("LOGIN_REQUIRED", "Sign in to confirm your age", json!([])), Want::Sound, "me"), Answer::No(_)));
        assert!(matches!(answer(&player("UNPLAYABLE", "Not available in your country", json!([])), Want::Sound, "me"), Answer::No(_)));
        assert!(matches!(answer(&json!({}), Want::Sound, "me"), Answer::No(_)));
    }

    #[test]
    fn a_download_goes_on_only_in_the_same_file() {
        let s = |len, made: &str| Sound { url: "u".into(), len, made: made.into(), visitor: "v".into() };
        assert!(s(Some(5), "1").same_file(&s(Some(5), "1")));
        assert!(!s(Some(5), "1").same_file(&s(Some(6), "1")));
        assert!(!s(Some(5), "1").same_file(&s(Some(5), "2")));
        assert!(!s(None, "1").same_file(&s(None, "1")));
        assert!(!s(Some(5), "").same_file(&s(Some(5), "")));
    }

    #[test]
    fn a_visitor_is_kept_a_few_hours_and_read_back_clean() {
        let v = Visitor { id: "Cgt4".into(), born: 1000, proven: true };
        assert!(v.fresh(1000) && v.fresh(1000 + KEEP - 1));
        assert!(!v.fresh(1000 + KEEP) && !v.fresh(999));
        let f = std::env::temp_dir().join(format!("plume-music-visitor-{}.json", std::process::id()));
        std::fs::write(&f, serde_json::to_vec(&v).unwrap()).unwrap();
        // (worked last time: tried again before it is trusted)
        assert_eq!(read_from(&f), Some(Visitor { proven: false, ..v }));
        for bad in [r#"{"id":"Cgt4;player_client=x","born":1}"#, r#"{"id":"","born":1}"#, "nothing"] {
            std::fs::write(&f, bad).unwrap();
            assert_eq!(read_from(&f), None, "{bad}");
        }
        let _ = std::fs::remove_file(&f);
    }

    #[test]
    fn the_loudness_youtube_states() {
        assert_eq!(loud_in(&json!({ "playerConfig": { "audioConfig": { "loudnessDb": 7.25 } } })), Some(7.25));
        assert_eq!(loud_in(&json!({ "playerConfig": {} })), None);
    }

    /// The real thing: `cargo test -p plume-music direct_way -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn direct_way_on_youtube() {
        let ids = ["wU26xVT_vBU", "J7p4bzqLvCw", "SXoQHp2cQQc", "9rD3zdscDRQ", "ZD6rXLXZOEI", "JtWaCViY_tc"];
        for id in ids {
            let t = Instant::now();
            let s = find(id, Want::Sound);
            let took = t.elapsed();
            let ok = s.as_ref().ok().map(serves);
            let t = Instant::now();
            println!("{id}: {took:?} served {ok:?} len {:?}; loudness {:?} in {:?}", s.as_ref().ok().and_then(|s| s.len), loudness(id), t.elapsed());
            assert_eq!(ok, Some(Some(true)), "{s:?}");
        }
    }
}
