//! ListenBrainz (MetaBrainz), an open service: the loved songs and the public playlists of a name need no sign-in;
//! the person's own token (copied from their settings page there) adds the private playlists, and sends what is
//! played here when they switched that on. One question a second at most, as they ask.

use super::{
    Got, List, MAX_LIST, MAX_LISTS, MAX_SONGS, Plan, Song, clean, date, take,
    web::{self, Fail, ask, rest},
};
use crate::net::enc;
use serde_json::{Value, json};
use std::{
    sync::{Mutex, atomic::AtomicBool},
    time::{Duration, Instant},
};

/// Where the person finds their token.
pub const SETTINGS: &str = "https://listenbrainz.org/settings/";
/// Between two questions.
const PACE: Duration = Duration::from_millis(1050);

pub fn host() -> String {
    web::host("PLUME_MUSIC_LISTENBRAINZ", "https://api.listenbrainz.org")
}

/// A name there: letters, digits and a few signs, never an address.
pub fn name_ok(s: &str) -> bool {
    !s.is_empty() && s.chars().count() <= 64 && !s.contains(['/', '\\', '?', '#', ':']) && !s.chars().any(char::is_control)
}

/// A token is written as 8-4-4-4-12 letters and digits.
pub fn token_ok(s: &str) -> bool {
    s.len() == 36 && s.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
}

fn call(method: &str, base: &str, path: &str, token: &str, body: Option<&Value>, stop: &AtomicBool) -> Result<Value, Fail> {
    // (shared by all: a refresh and a song sent at the same moment)
    static NEXT: Mutex<Option<Instant>> = Mutex::new(None);
    let wait = {
        let mut next = NEXT.lock().unwrap_or_else(|e| e.into_inner());
        let at = next.unwrap_or_else(Instant::now).max(Instant::now());
        *next = Some(at + PACE);
        at.saturating_duration_since(Instant::now())
    };
    rest(wait.as_millis() as u64, stop)?;
    let auth = format!("Authorization: Token {token}");
    let mut heads = vec!["Accept: application/json"];
    if !token.is_empty() {
        heads.push(&auth);
    }
    let text = body.map(|b| b.to_string());
    if text.is_some() {
        heads.push("Content-Type: application/json");
    }
    let a = ask(method, &format!("{base}/1/{path}"), &heads, text.as_ref().map(|t| t.as_bytes()), stop)?;
    // (nothing left for now: the next question waits until it starts again)
    if a.head("x-ratelimit-remaining") == "0"
        && let Ok(s) = a.head("x-ratelimit-reset-in").parse::<f64>()
    {
        *NEXT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now() + Duration::from_secs_f64(s.clamp(1.0, 60.0)));
    }
    match a.status {
        200 => a.json(),
        401 | 403 => Err(Fail::Again),
        400 | 404 => Err(Fail::Gone),
        s => Err(Fail::Net(format!("HTTP {s}"))),
    }
}

/// Whose token this is.
pub fn whose(base: &str, token: &str, stop: &AtomicBool) -> Result<String, Fail> {
    let v = call("GET", base, "validate-token", token, None, stop)?;
    v["user_name"].as_str().filter(|n| v["valid"].as_bool().unwrap_or(false) && name_ok(n)).map(String::from).ok_or(Fail::Again)
}

fn liked(v: &Value) -> Option<Song> {
    let m = &v["track_metadata"];
    let s = Song {
        title: clean(m["track_name"].as_str()?),
        artist: clean(m["artist_name"].as_str()?),
        album: clean(m["release_name"].as_str().unwrap_or("")),
        added: v["created"].as_u64().unwrap_or(0),
        ..Default::default()
    };
    s.good().then_some(s)
}

/// A song of a playlist (the open JSPF shape).
fn listed(v: &Value) -> Option<Song> {
    let s = Song {
        title: clean(v["title"].as_str()?),
        artist: clean(v["creator"].as_str()?),
        album: clean(v["album"].as_str().unwrap_or("")),
        dur: v["duration"].as_f64().filter(|d| (0.0..1e9).contains(d)).unwrap_or(0.0) / 1000.0,
        added: date(v.pointer("/extension/https:~1~1musicbrainz.org~1doc~1jspf#track/added_at").and_then(Value::as_str).unwrap_or("")),
        ..Default::default()
    };
    s.good().then_some(s)
}

/// Reads the loved songs and the playlists of `name`; each piece goes to `give` (false: stop there).
pub fn bring(base: &str, name: &str, token: &str, plan: &Plan, stop: &AtomicBool, give: &mut dyn FnMut(Got) -> bool) -> Result<(), Fail> {
    let mut give = |g: Got| if give(g) { Ok(()) } else { Err(Fail::Stopped) };
    if plan.from.step == 0 {
        let mut at = plan.from.at;
        loop {
            let v = call("GET", base, &format!("feedback/user/{}/get-feedback?score=1&metadata=true&count=100&offset={at}", enc(name)), token, None, stop)?;
            let page = v["feedback"].as_array().cloned().unwrap_or_default();
            at += page.len();
            let all = (v["total_count"].as_u64().unwrap_or(0) as usize).clamp(at, at.max(1_000_000));
            let songs: Vec<Song> = page.iter().filter_map(liked).collect();
            let known = plan.whole && !songs.is_empty() && songs.iter().all(|s| plan.seen.contains(&take::ident(&s.title, &s.artist)));
            give(Got::Liked { songs, at, all })?;
            if page.is_empty() || at >= all || at >= MAX_SONGS || known {
                break;
            }
        }
        give(Got::LikedDone)?;
        give(Got::Step(1))?;
    }
    let (mut at, mut n) = (0, 0);
    loop {
        let v = call("GET", base, &format!("user/{}/playlists?count=50&offset={at}", enc(name)), token, None, stop)?;
        let page = v["playlists"].as_array().cloned().unwrap_or_default();
        at += page.len();
        let all = (v["playlist_count"].as_u64().unwrap_or(0) as usize).clamp(at, at.max(100_000));
        for p in &page {
            n += 1;
            let p = &p["playlist"];
            let id = p["identifier"].as_str().unwrap_or("").trim_end_matches('/').rsplit('/').next().unwrap_or("");
            if !token_ok(id) {
                continue; // (they are written the same way)
            }
            let stamp =
                p.pointer("/extension/https:~1~1musicbrainz.org~1doc~1jspf#playlist/last_modified_at").and_then(Value::as_str).unwrap_or("").to_string();
            if !stamp.is_empty() && plan.stamps.get(id) == Some(&stamp) {
                continue;
            }
            let v = match call("GET", base, &format!("playlist/{id}"), token, None, stop) {
                Ok(v) => v,
                Err(Fail::Gone) => continue,
                Err(e) => return Err(e),
            };
            let songs = v["playlist"]["track"].as_array().map_or(&[][..], |a| a).iter().take(MAX_LIST).filter_map(listed).collect();
            let list = List {
                id: id.into(),
                name: clean(p["title"].as_str().unwrap_or("")),
                desc: clean(&super::plain_html(p["annotation"].as_str().unwrap_or(""))),
                cover: None,
                songs,
            };
            give(Got::List { list, stamp, at: n, all })?;
        }
        if page.is_empty() || at >= all || at >= MAX_LISTS {
            break;
        }
    }
    give(Got::Step(4))
}

/// One song heard here, waiting to be sent.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Listen {
    pub at: u64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub dur: u32,
}

/// Sends what was played (up to a hundred at once).
pub fn send(base: &str, token: &str, songs: &[Listen], stop: &AtomicBool) -> Result<(), Fail> {
    let one = |l: &Listen| {
        let mut m = json!({ "track_name": l.title, "artist_name": l.artist, "additional_info": { "media_player": "Plume Music", "submission_client": "Plume Music", "submission_client_version": env!("CARGO_PKG_VERSION") } });
        if !l.album.is_empty() {
            m["release_name"] = json!(l.album);
        }
        if l.dur > 0 {
            m["additional_info"]["duration"] = json!(l.dur);
        }
        json!({ "listened_at": l.at, "track_metadata": m })
    };
    let kind = if songs.len() == 1 { "single" } else { "import" };
    call("POST", base, "submit-listens", token, Some(&json!({ "listen_type": kind, "payload": songs.iter().map(one).collect::<Vec<_>>() })), stop).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::{super::web::tests::serve, *};

    const LIST: &str = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";

    #[test]
    fn loved_songs_and_playlists() {
        let (at, seen) = serve(|line, heads, _| {
            let ok = |s: &str| (200, vec![], s.to_string());
            if line.contains("/get-feedback") {
                if line.contains("offset=0") {
                    ok(
                        r#"{"feedback":[{"created":1709209845,"track_metadata":{"track_name":"Sea","artist_name":"Ana","release_name":"Shore"}},{"created":5,"track_metadata":null}],"total_count":3}"#,
                    )
                } else {
                    ok(r#"{"feedback":[{"created":6,"track_metadata":{"track_name":"Tide","artist_name":"Ben"}}],"total_count":3}"#)
                }
            } else if line.contains("/user/an%20a/playlists") {
                let more = if heads.contains("Authorization: Token") { 1 } else { 0 };
                ok(&format!(
                    r#"{{"playlists":[{{"playlist":{{"identifier":"https://listenbrainz.org/playlist/{LIST}","title":"Mix {more}"}}}},{{"playlist":{{"identifier":"../../x"}}}}],"playlist_count":2}}"#
                ))
            } else if line == format!("GET /1/playlist/{LIST}") {
                ok(
                    r#"{"playlist":{"track":[{"title":"Rock","creator":"Cy","duration":201500,"extension":{"https://musicbrainz.org/doc/jspf#track":{"added_at":"2024-02-29T12:30:45+00:00"}}},{"title":"x"}]}}"#,
                )
            } else {
                (404, vec![], "{}".into())
            }
        });
        let go = AtomicBool::new(false);
        let mut got = Vec::new();
        let t = Instant::now();
        assert_eq!(
            bring(&at, "an a", "", &Plan::default(), &go, &mut |g| {
                got.push(g);
                true
            }),
            Ok(())
        );
        assert!(t.elapsed() >= PACE * 3, "one question a second");
        let liked: Vec<&Song> = got.iter().filter_map(|g| if let Got::Liked { songs, .. } = g { Some(songs) } else { None }).flatten().collect();
        assert_eq!(liked.iter().map(|s| (s.title.as_str(), s.added)).collect::<Vec<_>>(), [("Sea", 1_709_209_845), ("Tide", 6)]);
        let list = got.iter().find_map(|g| if let Got::List { list, .. } = g { Some(list) } else { None }).unwrap();
        assert_eq!((list.name.as_str(), list.songs.len(), list.songs[0].dur, list.songs[0].added), ("Mix 0", 1, 201.5, 1_709_209_845));
        assert!(seen.lock().unwrap().iter().all(|(_, h, _)| !h.contains("Authorization")));
    }

    #[test]
    fn a_page_that_is_not_an_answer_and_a_name_unknown() {
        let (at, _) = serve(|line, _, _| {
            if line.contains("nobody") {
                (404, vec![], "{}".into())
            } else {
                (200, vec![("Content-Type", "text/html".into())], "<html>Verifying</html>".into())
            }
        });
        let go = AtomicBool::new(false);
        assert!(matches!(bring(&at, "ana", "", &Plan::default(), &go, &mut |_| true), Err(Fail::Net(_))));
        assert_eq!(bring(&at, "nobody", "", &Plan::default(), &go, &mut |_| true), Err(Fail::Gone));
        assert!(name_ok("Ana B_1") && !name_ok("a/b") && !name_ok("") && token_ok(LIST) && !token_ok("abc"));
    }

    #[test]
    fn what_is_played_is_sent_with_the_token() {
        let (at, seen) = serve(|line, heads, _| match (line, heads.contains("Token good")) {
            ("GET /1/validate-token", true) => (200, vec![], r#"{"valid":true,"user_name":"ana"}"#.into()),
            ("POST /1/submit-listens", true) => (200, vec![], r#"{"status":"ok"}"#.into()),
            _ => (401, vec![], "{}".into()),
        });
        let go = AtomicBool::new(false);
        assert_eq!(whose(&at, "good", &go), Ok("ana".into()));
        assert_eq!(whose(&at, "bad", &go), Err(Fail::Again));
        let l = Listen { at: 1_709_209_845, title: "Sea".into(), artist: "Ana".into(), album: String::new(), dur: 201 };
        assert_eq!(send(&at, "good", &[l], &go), Ok(()));
        let v: Value = serde_json::from_str(&seen.lock().unwrap().last().unwrap().2).unwrap();
        assert_eq!((v["listen_type"].as_str(), v["payload"][0]["listened_at"].as_u64()), (Some("single"), Some(1_709_209_845)));
        assert!(v["payload"][0]["track_metadata"]["release_name"].is_null());
    }
}
