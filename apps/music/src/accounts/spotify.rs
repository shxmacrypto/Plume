//! Spotify, through its official Web API and the person's own sign-in: liked songs, playlists, saved albums and
//! followed artists are read, nothing is ever written there. Spotify gives one app to five people at most and wants
//! its owner to have Premium: each person makes their own app there (its id is not a secret) and pastes its id.

use super::{
    Got, List, MAX_LIST, MAX_SONGS, Plan, Saved, Song, clean, date, isrc,
    oauth::Door,
    picture, take,
    web::{self, Fail, ask},
};
use crate::net::enc;
use serde_json::Value;
use std::{
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

/// Plume's own app at Spotify: none (Spotify gives an app to five people only, unless a registered company asks).
/// With an id here, everyone could connect without making their own.
pub const SPOTIFY_CLIENT_ID: &str = "";
pub const SCOPE: &str = "user-library-read playlist-read-private playlist-read-collaborative user-follow-read";
/// Where the person makes their app.
pub const DASHBOARD: &str = "https://developer.spotify.com/dashboard";

/// The shape of an app's id: 32 letters a-f and digits.
pub fn id_ok(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Clone, Debug)]
pub struct Hosts {
    pub accounts: String,
    pub api: String,
}

impl Hosts {
    pub fn here() -> Hosts {
        Hosts {
            accounts: web::host("PLUME_MUSIC_SPOTIFY_ACCOUNTS", "https://accounts.spotify.com"),
            api: web::host("PLUME_MUSIC_SPOTIFY_API", "https://api.spotify.com"),
        }
    }
}

/// Keeps the sign-in given in exchange of the one before (it may change at each use).
pub type Keep = Box<dyn FnMut(&str) + Send>;

/// One conversation with Spotify.
pub struct Session {
    hosts: Hosts,
    client: String,
    refresh: String,
    /// Good for an hour, never written on the disk.
    access: Option<(String, Instant)>,
    keep: Keep,
}

impl Session {
    pub fn new(hosts: Hosts, client: &str, refresh: &str, keep: Keep) -> Session {
        Session { hosts, client: client.into(), refresh: refresh.into(), access: None, keep }
    }

    /// The page to open in the browser.
    pub fn page(hosts: &Hosts, client: &str, door: &Door) -> String {
        door.page(&format!("{}/authorize", hosts.accounts), client, SCOPE)
    }

    /// The end of the sign-in: the code of the browser against the sign-in itself.
    pub fn begin(hosts: Hosts, client: &str, code: &str, redirect: &str, verifier: &str, mut keep: Keep, stop: &AtomicBool) -> Result<Session, Fail> {
        let form = format!(
            "grant_type=authorization_code&code={}&redirect_uri={}&client_id={}&code_verifier={}",
            enc(code),
            enc(redirect),
            enc(client),
            enc(verifier)
        );
        let v = token(&hosts, &form, stop)?;
        let refresh = v["refresh_token"].as_str().filter(|r| !r.is_empty()).ok_or_else(|| Fail::Net("no sign-in given".into()))?.to_string();
        // (the person may have left something out on Spotify's page)
        if let Some(given) = v["scope"].as_str()
            && !SCOPE.split(' ').all(|s| given.split(' ').any(|g| g == s))
        {
            return Err(Fail::Refused);
        }
        keep(&refresh);
        let access = access(&v)?;
        Ok(Session { hosts, client: client.into(), refresh, access: Some(access), keep })
    }

    fn renew(&mut self, stop: &AtomicBool) -> Result<(), Fail> {
        let form = format!("grant_type=refresh_token&refresh_token={}&client_id={}", enc(&self.refresh), enc(&self.client));
        let v = token(&self.hosts, &form, stop)?;
        if let Some(r) = v["refresh_token"].as_str().filter(|r| !r.is_empty() && *r != self.refresh) {
            self.refresh = r.into();
            (self.keep)(r);
        }
        self.access = Some(access(&v)?);
        Ok(())
    }

    fn get(&mut self, path: &str, stop: &AtomicBool) -> Result<Value, Fail> {
        let mut renewed = false;
        loop {
            if self.access.as_ref().is_none_or(|(_, until)| Instant::now() >= *until) {
                self.renew(stop)?;
                renewed = true;
            }
            let Some((a, _)) = &self.access else { return Err(Fail::Again) };
            let a = ask("GET", &format!("{}/v1{path}", self.hosts.api), &[&format!("Authorization: Bearer {a}"), "Accept: application/json"], None, stop)?;
            let said = || String::from_utf8_lossy(&a.body[..a.body.len().min(2000)]).to_lowercase();
            return match a.status {
                200 => a.json(),
                // (ended before its time: a new one, once)
                401 if !renewed => {
                    self.access = None;
                    continue;
                }
                401 => Err(Fail::Again),
                403 if said().contains("scope") => Err(Fail::Refused),
                403 => Err(Fail::Premium),
                400 | 404 => Err(Fail::Gone),
                s => Err(Fail::Net(format!("HTTP {s}"))),
            };
        }
    }

    /// Reads what the account holds from where `plan` says; each piece goes to `give` (false: stop there).
    pub fn bring(&mut self, plan: &Plan, stop: &AtomicBool, give: &mut dyn FnMut(Got) -> bool) -> Result<(), Fail> {
        let mut give = |g: Got| if give(g) { Ok(()) } else { Err(Fail::Stopped) };
        let first = |step: u8| if plan.from.step == step { plan.from.at } else { 0 };
        if plan.from.step == 0 {
            let from = first(0);
            self.liked(from, plan, stop, &mut give)?;
            if from > 0 {
                // (songs liked since it was cut are before the place it went on from)
                self.liked(0, &Plan { whole: true, seen: plan.seen.clone(), ..Default::default() }, stop, &mut give)?;
            }
            give(Got::LikedDone)?;
            give(Got::Step(1))?;
        }
        if plan.from.step <= 1 {
            self.lists(plan, stop, &mut give)?;
            give(Got::Step(2))?;
        }
        if plan.from.step <= 2 {
            let mut at = first(2);
            loop {
                let v = self.get(&format!("/me/albums?limit=50&offset={at}"), stop)?;
                let items = items(&v);
                let albums: Vec<Saved> = items.iter().filter_map(|i| album(&i["album"])).collect();
                at += items.len();
                let (all, last) = (total(&v, at), items.is_empty() || v["next"].is_null());
                give(Got::Albums { albums, at, all })?;
                if last || at >= MAX_LIST {
                    break;
                }
            }
            give(Got::Step(3))?;
        }
        let (mut after, mut read) = (String::new(), 0);
        loop {
            let v = self.get(&format!("/me/following?type=artist&limit=50{after}"), stop)?;
            let v = &v["artists"];
            let items = items(v);
            read += items.len();
            let artists = items.iter().filter_map(|a| {
                Some(Saved { title: Some(clean(a["name"].as_str()?)).filter(|n| !n.is_empty())?, cover: cover(&a["images"]), ..Default::default() })
            });
            give(Got::Artists { artists: artists.collect(), all: total(v, read) })?;
            match v["cursors"]["after"].as_str() {
                Some(a) if !items.is_empty() && read < MAX_LIST => after = format!("&after={}", enc(a)),
                _ => break,
            }
        }
        give(Got::Step(4))
    }

    fn liked(&mut self, mut at: usize, plan: &Plan, stop: &AtomicBool, give: &mut dyn FnMut(Got) -> Result<(), Fail>) -> Result<(), Fail> {
        loop {
            let v = self.get(&format!("/me/tracks?limit=50&offset={at}"), stop)?;
            let items = items(&v);
            let songs: Vec<Song> = items.iter().filter_map(song).collect();
            at += items.len();
            // (the newest come first: a page with nothing new, and the rest is known)
            let known = plan.whole && !songs.is_empty() && songs.iter().all(|s| plan.seen.contains(&take::ident(&s.title, &s.artist)));
            let last = items.is_empty() || v["next"].is_null() || at >= MAX_SONGS;
            give(Got::Liked { songs, at, all: total(&v, at) })?;
            if last || known {
                return Ok(());
            }
        }
    }

    fn lists(&mut self, plan: &Plan, stop: &AtomicBool, give: &mut dyn FnMut(Got) -> Result<(), Fail>) -> Result<(), Fail> {
        let (mut at, mut n) = (0, 0);
        loop {
            let v = self.get(&format!("/me/playlists?limit=50&offset={at}"), stop)?;
            let page = items(&v);
            at += page.len();
            let all = total(&v, at);
            for p in page {
                n += 1;
                let Some(id) = p["id"].as_str().filter(|i| i.len() < 64 && i.bytes().all(|b| b.is_ascii_alphanumeric())) else { continue };
                let stamp = p["snapshot_id"].as_str().unwrap_or("").to_string();
                let name = clean(p["name"].as_str().unwrap_or(""));
                if !stamp.is_empty() && plan.stamps.get(id) == Some(&stamp) {
                    continue;
                }
                let mut list = List {
                    id: id.into(),
                    name,
                    desc: clean(&crate::accounts::plain_html(p["description"].as_str().unwrap_or(""))),
                    cover: cover(&p["images"]),
                    songs: Vec::new(),
                };
                match self.songs_of(id, stop) {
                    Ok(s) => list.songs = s,
                    // (made by Spotify itself, or taken away since)
                    Err(Fail::Gone | Fail::Premium) => {
                        give(Got::Closed { name: list.name })?;
                        continue;
                    }
                    Err(e) => return Err(e),
                }
                give(Got::List { list, stamp, at: n, all })?;
            }
            if page.is_empty() || v["next"].is_null() || at >= super::MAX_LISTS {
                return Ok(());
            }
        }
    }

    fn songs_of(&mut self, id: &str, stop: &AtomicBool) -> Result<Vec<Song>, Fail> {
        let (mut out, mut at) = (Vec::new(), 0);
        loop {
            let v = self.get(&format!("/playlists/{id}/items?limit=100&offset={at}&additional_types=track"), stop)?;
            let page = items(&v);
            at += page.len();
            out.extend(page.iter().filter_map(song));
            if page.is_empty() || v["next"].is_null() || at >= MAX_LIST {
                return Ok(out);
            }
        }
    }
}

fn token(hosts: &Hosts, form: &str, stop: &AtomicBool) -> Result<Value, Fail> {
    let a = ask(
        "POST",
        &format!("{}/api/token", hosts.accounts),
        &["Content-Type: application/x-www-form-urlencoded", "Accept: application/json"],
        Some(form.as_bytes()),
        stop,
    )?;
    if a.status == 200 {
        return a.json();
    }
    let v = a.json().unwrap_or_default();
    Err(match v["error"].as_str().unwrap_or("") {
        "invalid_grant" => Fail::Again,
        "invalid_client" | "unauthorized_client" => Fail::Id,
        _ => Fail::Net(format!("HTTP {}", a.status)),
    })
}

fn access(v: &Value) -> Result<(String, Instant), Fail> {
    // (it goes in a header: nothing else than what a token is made of)
    let t = v["access_token"]
        .as_str()
        .filter(|t| !t.is_empty() && t.len() < 8192 && t.bytes().all(|b| b.is_ascii_graphic()))
        .ok_or_else(|| Fail::Net("no sign-in given".into()))?;
    let secs = v["expires_in"].as_u64().unwrap_or(3600).clamp(1, 86_400);
    Ok((t.into(), Instant::now() + Duration::from_secs(secs.saturating_sub(60).max(1))))
}

fn items(v: &Value) -> &[Value] {
    v["items"].as_array().map_or(&[], |a| a)
}

fn total(v: &Value, at: usize) -> usize {
    (v["total"].as_u64().unwrap_or(0) as usize).clamp(at, at.max(1_000_000))
}

/// The picture to show: the smallest that is big enough.
fn cover(images: &Value) -> Option<String> {
    let all = images.as_array()?;
    let w = |i: &Value| i["width"].as_u64().unwrap_or(640);
    let best = all.iter().filter(|i| w(i) >= 250).min_by_key(|i| w(i)).or_else(|| all.first())?;
    picture(best["url"].as_str()?)
}

fn people(v: &Value) -> String {
    clean(&v.as_array().map_or(&[][..], |a| a).iter().filter_map(|a| a["name"].as_str()).collect::<Vec<_>>().join(", "))
}

fn album(v: &Value) -> Option<Saved> {
    let title = Some(clean(v["name"].as_str()?)).filter(|t| !t.is_empty())?;
    Some(Saved { title, artist: people(&v["artists"]), cover: cover(&v["images"]), ..Default::default() })
}

/// A line of the liked songs (`track`) or of a playlist (`item`, `track` before 2026). None: an episode, or nothing.
fn song(line: &Value) -> Option<Song> {
    let t = if line["item"].is_object() { &line["item"] } else { &line["track"] };
    if t["type"].as_str().is_some_and(|k| k != "track") {
        return None;
    }
    let s = Song {
        title: clean(t["name"].as_str()?),
        artist: people(&t["artists"]),
        album: clean(t["album"]["name"].as_str().unwrap_or("")),
        dur: t["duration_ms"].as_f64().filter(|d| (0.0..1e9).contains(d)).unwrap_or(0.0) / 1000.0,
        added: date(line["added_at"].as_str().unwrap_or("")),
        yt: None,
        isrc: isrc(t["external_ids"]["isrc"].as_str().unwrap_or("")),
        cover: cover(&t["album"]["images"]),
        explicit: t["explicit"].as_bool().unwrap_or(false),
    };
    s.good().then_some(s)
}

#[cfg(test)]
mod tests {
    use super::{super::web::tests::serve, *};
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    };

    fn arg(line: &str, k: &str) -> usize {
        line.split(['?', '&']).find_map(|p| p.strip_prefix(&format!("{k}="))).and_then(|v| v.parse().ok()).unwrap_or(0)
    }

    fn track(n: usize) -> String {
        format!(
            r#"{{"type":"track","name":"Song {n}","artists":[{{"name":"Ana"}},{{"name":"Ben"}}],"album":{{"name":"Shore","images":[{{"url":"https://i.scdn.co/image/a","width":640}},{{"url":"https://i.scdn.co/image/b","width":300}},{{"url":"https://i.scdn.co/image/c","width":64}}]}},"duration_ms":201500,"explicit":true,"external_ids":{{"isrc":"USRC17607839"}}}}"#
        )
    }

    /// A small false Spotify: `n` liked songs, two playlists (one that cannot be read), one album, two artists.
    fn spotify(n: usize, odd: impl Fn(&str, &str) -> Option<web::tests::Said> + Send + 'static) -> (Hosts, web::tests::Seen) {
        let (at, seen) = serve(move |line, heads, body| {
            if let Some(r) = odd(line, body) {
                return r;
            }
            if line == "POST /api/token" {
                return (200, vec![], format!(r#"{{"access_token":"access1","expires_in":3600,"scope":"{SCOPE}","refresh_token":"refresh2"}}"#));
            }
            if !heads.contains("Authorization: Bearer access1") {
                return (401, vec![], "{}".into());
            }
            let o = arg(line, "offset");
            let page = |all: usize, most: usize, one: &dyn Fn(usize) -> String| {
                let end = (o + most).min(all);
                let next = if end < all { "\"x\"" } else { "null" };
                format!(r#"{{"items":[{}],"total":{all},"next":{next}}}"#, (o..end).map(one).collect::<Vec<_>>().join(","))
            };
            let out = if line.starts_with("GET /v1/me/tracks?") {
                page(n, 50, &|i| format!(r#"{{"added_at":"2024-02-29T12:30:45Z","track":{}}}"#, track(i)))
            } else if line.starts_with("GET /v1/me/playlists?") {
                r#"{"items":[{"id":"mix1","name":"Mix","description":"a &amp; b","snapshot_id":"s1","images":null},{"id":"daily","name":"Daily","snapshot_id":"s2"}],"total":2,"next":null}"#.into()
            } else if line.starts_with("GET /v1/playlists/mix1/items?") {
                page(120, 100, &|i| {
                    if i == 3 { r#"{"item":{"type":"episode","name":"Talk"}}"#.into() } else { format!(r#"{{"added_at":null,"item":{}}}"#, track(i)) }
                })
            } else if line.starts_with("GET /v1/me/albums?") {
                r#"{"items":[{"album":{"name":"Peaks","artists":[{"name":"Cy"}],"images":[]}}],"total":1,"next":null}"#.into()
            } else if line.starts_with("GET /v1/me/following?") {
                if line.contains("after=") {
                    r#"{"artists":{"items":[{"name":"Eve"}],"total":2,"cursors":{"after":null}}}"#.into()
                } else {
                    r#"{"artists":{"items":[{"name":"Dee"}],"total":2,"cursors":{"after":"d1"}}}"#.into()
                }
            } else {
                return (404, vec![], "{}".into());
            };
            (200, vec![], out)
        });
        (Hosts { accounts: at.clone(), api: at }, seen)
    }

    fn all(h: &Hosts, plan: &Plan) -> (Vec<Got>, Result<(), Fail>) {
        let mut got = Vec::new();
        let r = Session::new(h.clone(), "id", "refresh1", Box::new(|_| {})).bring(plan, &AtomicBool::new(false), &mut |g| {
            got.push(g);
            true
        });
        (got, r)
    }

    #[test]
    fn everything_page_after_page() {
        let (h, seen) = spotify(130, |_, _| None);
        let (got, r) = all(&h, &Plan::default());
        assert_eq!(r, Ok(()));
        let liked: Vec<&Song> = got.iter().filter_map(|g| if let Got::Liked { songs, .. } = g { Some(songs) } else { None }).flatten().collect();
        assert_eq!(liked.len(), 130);
        assert_eq!(
            (liked[0].artist.as_str(), liked[0].dur, liked[0].isrc.as_str(), liked[0].cover.as_deref()),
            ("Ana, Ben", 201.5, "USRC17607839", Some("https://i.scdn.co/image/b"))
        );
        let list = got.iter().find_map(|g| if let Got::List { list, stamp, .. } = g { Some((list, stamp)) } else { None }).unwrap();
        assert_eq!((list.0.songs.len(), list.0.desc.as_str(), list.1.as_str()), (119, "a & b", "s1"));
        assert!(got.contains(&Got::Closed { name: "Daily".into() }));
        let artists: Vec<&str> = got.iter().filter_map(|g| if let Got::Artists { artists, .. } = g { Some(artists[0].title.as_str()) } else { None }).collect();
        assert_eq!(artists, ["Dee", "Eve"]);
        assert_eq!(got.last(), Some(&Got::Step(4)));
        // no sign-in in any address
        assert!(seen.lock().unwrap().iter().all(|(l, _, _)| !l.contains("access1") && !l.contains("refresh")));
    }

    #[test]
    fn a_second_time_only_what_is_new() {
        let (h, seen) = spotify(5000, |_, _| None);
        let seen_songs = (0..5000).map(|i| take::ident(&format!("Song {i}"), "Ana, Ben")).collect();
        let plan = Plan { whole: true, seen: seen_songs, stamps: [("mix1".to_string(), "s1".to_string())].into(), ..Default::default() };
        let (got, r) = all(&h, &plan);
        assert_eq!(r, Ok(()));
        assert!(!got.iter().any(|g| matches!(g, Got::List { .. })));
        let n = seen.lock().unwrap().iter().filter(|(l, _, _)| l.contains("/me/tracks")).count();
        assert_eq!(n, 1, "one page is enough to see that nothing is new");
    }

    #[test]
    fn cut_in_the_middle_then_goes_on() {
        let (h, seen) = spotify(400, |_, _| None);
        let mut read = 0;
        let r = Session::new(h.clone(), "id", "r", Box::new(|_| {})).bring(&Plan::default(), &AtomicBool::new(false), &mut |g| {
            if let Got::Liked { at, .. } = g {
                read = at;
            }
            read < 200
        });
        assert_eq!((r, read), (Err(Fail::Stopped), 200));
        seen.lock().unwrap().clear();
        let (got, r) = all(&h, &Plan { from: super::super::Job { step: 0, at: read }, ..Default::default() });
        assert_eq!(r, Ok(()));
        assert!(seen.lock().unwrap().iter().any(|(l, _, _)| l.contains("offset=200")));
        assert!(got.contains(&Got::LikedDone));
        // from the albums on: neither the songs nor the playlists again
        seen.lock().unwrap().clear();
        let (_, r) = all(&h, &Plan { from: super::super::Job { step: 2, at: 0 }, ..Default::default() });
        assert_eq!(r, Ok(()));
        assert!(!seen.lock().unwrap().iter().any(|(l, _, _)| l.contains("/me/tracks") || l.contains("playlists")));
    }

    #[test]
    fn a_sign_in_that_ends() {
        // the hour is over in the middle: a new one is asked for, the changed sign-in is kept
        let n = AtomicU32::new(0);
        let (h, _) =
            spotify(60, move |line, _| (line.starts_with("GET /v1/me/tracks") && n.fetch_add(1, Ordering::Relaxed) == 1).then(|| (401, vec![], "{}".into())));
        let kept = Arc::new(Mutex::new(Vec::new()));
        let k = kept.clone();
        let mut s = Session::new(h, "id", "refresh1", Box::new(move |r| k.lock().unwrap().push(r.to_string())));
        assert_eq!(s.bring(&Plan::default(), &AtomicBool::new(false), &mut |_| true), Ok(()));
        assert_eq!(*kept.lock().unwrap(), ["refresh2"]);
        // the 180 days are over, or the person took it back
        let (h, _) = spotify(1, |line, _| {
            line.starts_with("POST").then(|| (400, vec![], r#"{"error":"invalid_grant","error_description":"Refresh token revoked"}"#.into()))
        });
        assert_eq!(all(&h, &Plan::default()).1, Err(Fail::Again));
        let (h, _) = spotify(1, |line, _| line.starts_with("POST").then(|| (400, vec![], r#"{"error":"invalid_client"}"#.into())));
        assert_eq!(all(&h, &Plan::default()).1, Err(Fail::Id));
        // no Premium, or something not allowed
        let (h, _) = spotify(1, |line, _| {
            line.contains("/me/tracks")
                .then(|| (403, vec![], r#"{"error":{"status":403,"message":"Active premium subscription required for the owner of the app."}}"#.into()))
        });
        assert_eq!(all(&h, &Plan::default()).1, Err(Fail::Premium));
        let (h, _) = spotify(1, |line, _| {
            line.contains("/me/tracks").then(|| (403, vec![], r#"{"error":{"status":403,"message":"Insufficient client scope"}}"#.into()))
        });
        assert_eq!(all(&h, &Plan::default()).1, Err(Fail::Refused));
        let (h, _) = spotify(1, |line, _| line.contains("/me/tracks").then(|| (429, vec![("Retry-After", "9000".into())], "{}".into())));
        assert_eq!(all(&h, &Plan::default()).1, Err(Fail::Quota(9000)));
    }

    #[test]
    fn the_first_time() {
        let (h, seen) = spotify(1, |_, _| None);
        let stop = AtomicBool::new(false);
        let kept = Arc::new(Mutex::new(String::new()));
        let k = kept.clone();
        let s = Session::begin(h, "0123", "co/de", "http://127.0.0.1:8888/callback", "secret", Box::new(move |r| *k.lock().unwrap() = r.into()), &stop);
        assert!(s.is_ok());
        assert_eq!(*kept.lock().unwrap(), "refresh2");
        let body = seen.lock().unwrap()[0].2.clone();
        assert!(body.contains("code=co%2Fde") && body.contains("code_verifier=secret") && body.contains("client_id=0123"));
        // the person allowed less than what is asked
        let (h, _) = spotify(1, |line, _| {
            line.starts_with("POST").then(|| (200, vec![], r#"{"access_token":"a","refresh_token":"b","scope":"user-library-read"}"#.into()))
        });
        let r = Session::begin(h, "0123", "c", "r", "v", Box::new(|_| panic!("nothing is kept")), &stop);
        assert_eq!(r.err(), Some(Fail::Refused));
        assert!(id_ok("0123456789abcdef0123456789ABCDEF") && !id_ok("0123456789abcdef") && !id_ok("0123456789abcdef0123456789abcdeg"));
    }
}
