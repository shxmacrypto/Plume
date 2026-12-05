//! YouTube Music: search (its own web API, fast and rich: title, artists, album, length, cover), the best match for
//! an imported song, and the sound itself through yt-dlp (the AAC stream YouTube already serves, saved as it arrives,
//! so playback starts before the end of the download). yt-dlp and FFmpeg are shared with Plume Web, in
//! %LOCALAPPDATA%\Plume\tools, and downloaded only when first needed.

use crate::{
    audio::Growth,
    library::{Track, data_dir},
    net,
};
use serde_json::{Value, json};
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex, atomic::Ordering},
    time::{Duration, Instant},
};

const NO_WINDOW: u32 = 0x0800_0000;
const YTDLP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
const YTDLP_ZIP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_win.zip";
const FFMPEG_URL: &str = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
/// Filters "songs" and "videos" of YouTube Music's search.
const SONGS: &str = "EgWKAQIIAWoKEAkQBRAKEAMQBA%3D%3D";
const VIDEOS: &str = "EgWKAQIQAWoKEAkQBRAKEAMQBA%3D%3D";
const CLIENT_VERSION: &str = "1.20241023.01.00";

pub fn tools_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PLUME_TOOLS_DIR") {
        return PathBuf::from(d);
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join(r"Plume\tools")
}
/// Music's own yt-dlp: the folder build (yt-dlp_win.zip). The one-file exe unpacks itself into %TEMP% at every run,
/// which costs about a second per song; this one starts straight away. Plume Web keeps tools\yt-dlp.exe, untouched.
fn ytdlp_dir() -> PathBuf {
    tools_dir().join("yt-dlp_win")
}
/// The folder build when it is there, else the one-file exe shared with Plume Web.
pub fn ytdlp() -> PathBuf {
    let fast = ytdlp_dir().join("yt-dlp.exe");
    if fast.is_file() { fast } else { tools_dir().join("yt-dlp.exe") }
}
pub fn ffmpeg() -> PathBuf {
    tools_dir().join("ffmpeg.exe")
}
pub fn have_ytdlp() -> bool {
    ytdlp().is_file()
}
pub fn have_ffmpeg() -> bool {
    ffmpeg().is_file()
}

pub fn cache_dir() -> PathBuf {
    crate::cache::dir()
}

fn ytdlp_url() -> String {
    // (a test gives its own server: never GitHub from a test)
    #[cfg(any(test, feature = "test-hook"))]
    if let Ok(u) = std::env::var("PLUME_MUSIC_YTDLP_URL") {
        return u;
    }
    YTDLP_URL.to_string()
}

/// Where the folder build comes from. None in a test that gave no .zip of its own (never GitHub from a test).
fn ytdlp_zip_url() -> Option<String> {
    #[cfg(any(test, feature = "test-hook"))]
    if ["PLUME_TOOLS_DIR", "PLUME_MUSIC_TEST_PORT", "PLUME_MUSIC_YTDLP_URL"].iter().any(|v| std::env::var_os(v).is_some()) {
        return std::env::var("PLUME_MUSIC_YTDLP_URL").ok().filter(|u| u.ends_with(".zip"));
    }
    Some(YTDLP_ZIP_URL.to_string())
}

/// The SHA-256 the release lists for yt-dlp_win.zip (a small file next to it): the 24 MB come only when it changed.
fn ytdlp_zip_sum(zip_url: &str) -> Option<String> {
    let (base, _) = zip_url.rsplit_once('/')?;
    let sums = net::get_tool(&format!("{base}/SHA2-256SUMS")).ok()?;
    let sums = String::from_utf8_lossy(&sums);
    sums.lines().find_map(|l| l.split_once("  ").filter(|(_, f)| f.trim() == "yt-dlp_win.zip").map(|(h, _)| h.trim().to_lowercase()))
}

/// Puts the folder build in place, atomically: unpacked beside it, checked with a run, then swapped in by renames,
/// so `have_ytdlp()` never sees half a folder. Fails (to be tried again later) while a run holds the old folder.
fn install_folder(url: &str, sum: Option<&str>) -> Result<(), String> {
    // one at a time: the launch's migration and the Install button would share the ".part" folder
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = ytdlp_dir();
    let part = dir.with_extension("part");
    let old = dir.with_extension("old");
    let _ = std::fs::remove_dir_all(&part);
    let unpacked = net::get_tool(url).and_then(|data| {
        // what the release says the archive is, when it says so: a download cut short or altered is not unpacked
        match sum {
            Some(s) if plume_update::sha256_hex(&data) != s => Err("yt-dlp: the archive is not the one the release lists".into()),
            _ => crate::zip::extract_all(&data, &part),
        }
    });
    // a run proves the build works here (and lets the antivirus scan it now, not at the first song)
    let runs = || {
        Command::new(part.join("yt-dlp.exe"))
            .creation_flags(NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .arg("--version")
            .status()
            .is_ok_and(|s| s.success())
    };
    let checked = unpacked.and_then(|()| if runs() { Ok(()) } else { Err("yt-dlp: the folder build does not run".into()) });
    if let Some(s) = sum.filter(|_| checked.is_ok()) {
        let _ = std::fs::write(part.join("plume.sha256"), s);
    }
    let swapped = checked.and_then(|()| {
        let _ = std::fs::remove_dir_all(&old);
        if dir.exists() {
            std::fs::rename(&dir, &old).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&part, &dir).map_err(|e| {
            let _ = std::fs::rename(&old, &dir);
            e.to_string()
        })
    });
    let _ = std::fs::remove_dir_all(&part);
    // (never the last build left: "old" goes only once a folder is back in place)
    if dir.exists() {
        let _ = std::fs::remove_dir_all(&old);
    }
    swapped
}

/// Downloads yt-dlp (and FFmpeg if asked). Blocking: call it on a thread.
pub fn install(with_ffmpeg: bool) -> Result<(), String> {
    let dir = tools_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // the folder build first; the one-file exe if it cannot be had
    if !have_ytdlp()
        && let Some(url) = ytdlp_zip_url()
    {
        let sum = ytdlp_zip_sum(&url);
        if let Err(e) = install_folder(&url, sum.as_deref()) {
            crate::clip::log(format!("yt-dlp folder build not installed: {e}"));
        }
    }
    if !have_ytdlp() {
        let data = net::get_tool(&ytdlp_url())?;
        if data.len() < 1_000_000 || &data[..2] != b"MZ" {
            return Err("yt-dlp: unexpected download".into());
        }
        let tmp = dir.join("yt-dlp.exe.part");
        std::fs::write(&tmp, data).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, dir.join("yt-dlp.exe")).map_err(|e| e.to_string())?;
    }
    if with_ffmpeg && !have_ffmpeg() {
        let data = net::get_tool(FFMPEG_URL)?;
        crate::zip::extract_only(&data, &dir, &["ffmpeg.exe", "ffprobe.exe"])?;
        if !have_ffmpeg() {
            return Err("ffmpeg.exe not found in the archive".into());
        }
    }
    Ok(())
}

/// YouTube changes often: yt-dlp is renewed at most once a week (on a thread). The folder build is replaced from
/// the latest release when its checksum changed: its own "-U" would put the one-file exe in its place. Someone who
/// only has the one-file exe gets the folder build at this launch, in the background; songs keep using the exe
/// until the swap.
pub fn update_tools_weekly() {
    if !have_ytdlp() {
        return;
    }
    let week_old = |stamp: &Path| {
        std::fs::metadata(stamp).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_none_or(|e| e > Duration::from_secs(7 * 86400))
    };
    let folder_stamp = tools_dir().join("yt-dlp_win.updated");
    let exe_stamp = tools_dir().join("yt-dlp.updated");
    // a folder build that could not be put in place (no network, an antivirus, a song playing): once a day at most,
    // not 24 MB at every launch
    let tried_stamp = tools_dir().join("yt-dlp_win.tried");
    let tried_today =
        std::fs::metadata(&tried_stamp).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e < Duration::from_secs(86400));
    let has_folder = ytdlp_dir().join("yt-dlp.exe").is_file();
    if has_folder && !week_old(&folder_stamp) || !has_folder && !week_old(&exe_stamp) && ytdlp_zip_url().is_none() {
        return;
    }
    std::thread::spawn(move || {
        if let Some(url) = ytdlp_zip_url().filter(|_| !tried_today) {
            let sum = ytdlp_zip_sum(&url);
            let current = std::fs::read_to_string(ytdlp_dir().join("plume.sha256")).ok();
            let fresh = has_folder && sum.is_some() && sum == current;
            if fresh || install_folder(&url, sum.as_deref()).is_ok() {
                // (a dated content: rewriting an empty file with nothing leaves its time as it was)
                let _ = std::fs::write(&folder_stamp, unix_now().to_string());
                return;
            }
            let _ = std::fs::write(&tried_stamp, unix_now().to_string());
        }
        // no folder build (a test, or it could not be had): the one-file exe updates itself, as it always did
        let exe = tools_dir().join("yt-dlp.exe");
        if !ytdlp_dir().join("yt-dlp.exe").is_file() && exe.is_file() && week_old(&exe_stamp) {
            let ok = Command::new(exe)
                .creation_flags(NO_WINDOW)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .arg("-U")
                .status()
                .is_ok_and(|s| s.success());
            if ok {
                let _ = std::fs::write(&exe_stamp, unix_now().to_string());
            }
        }
    });
}

fn cmd() -> Command {
    let mut c = Command::new(ytdlp());
    c.creation_flags(NO_WINDOW).stdin(Stdio::null()).args(["--encoding", "utf-8", "--no-warnings", "--no-playlist"]);
    if have_ffmpeg() {
        c.arg("--ffmpeg-location").arg(tools_dir());
    }
    c
}

// ───────────────────────── search ─────────────────────────

fn api() -> String {
    #[cfg(any(test, feature = "test-hook"))]
    if let Ok(b) = std::env::var("PLUME_MUSIC_YTM") {
        return b;
    }
    "https://music.youtube.com".into()
}

pub fn innertube(endpoint: &str, body: Value) -> Result<Value, String> {
    innertube_as(json!({ "clientName": "WEB_REMIX", "clientVersion": CLIENT_VERSION, "hl": "en", "gl": "US" }), endpoint, body)
}

/// The same answers as a phone gets them (timed lyrics are only there).
pub fn innertube_mobile(endpoint: &str, body: Value) -> Result<Value, String> {
    innertube_as(json!({ "clientName": "ANDROID_MUSIC", "clientVersion": "7.21.50", "hl": "en", "gl": "US" }), endpoint, body)
}

fn innertube_as(client: Value, endpoint: &str, body: Value) -> Result<Value, String> {
    let mut b = body;
    b["context"] = json!({ "client": client });
    let url = format!("{}/youtubei/v1/{endpoint}?prettyPrint=false", api());
    let (status, data) = net::request(
        "POST",
        &url,
        &["Content-Type: application/json", "Origin: https://music.youtube.com", "Referer: https://music.youtube.com/"],
        Some(b.to_string().as_bytes()),
    )?;
    if status != 200 {
        return Err(format!("YouTube Music: HTTP {status}"));
    }
    serde_json::from_slice(&data).map_err(|e| e.to_string())
}

fn runs_text(v: &Value) -> String {
    v["runs"].as_array().map(|r| r.iter().filter_map(|x| x["text"].as_str()).collect::<String>()).unwrap_or_default()
}

/// "3:22" → 202.
pub fn parse_clock(s: &str) -> Option<f64> {
    let mut total = 0f64;
    let mut any = false;
    for p in s.trim().split(':') {
        total = total * 60.0 + p.trim().parse::<f64>().ok()?;
        any = true;
    }
    any.then_some(total)
}

/// A bigger version of a YouTube Music / Google picture (the search gives 120 px).
pub fn big_thumb(url: &str, px: u32) -> String {
    match url.rfind("=w") {
        Some(i) if url.contains("googleusercontent") => format!("{}=w{px}-h{px}-l90-rj", &url[..i]),
        _ => url.to_string(),
    }
}

/// Songs of YouTube Music for `q` (title, artists, album, length, cover).
pub fn search(q: &str) -> Result<Vec<Track>, String> {
    search_in(q, SONGS).map(|v| v.into_iter().map(|(t, _)| t).collect())
}

/// Music videos (some songs are on YouTube Music only as their video or "official audio").
pub fn search_videos(q: &str) -> Result<Vec<Track>, String> {
    search_in(q, VIDEOS).map(|v| v.into_iter().map(|(t, _)| t).collect())
}

/// The "E" badge of YouTube Music (explicit lyrics), on a song of a search or of a radio.
pub fn explicit_badge(r: &Value) -> bool {
    ["badges", "subtitleBadges"].iter().filter_map(|k| r[*k].as_array()).flatten().any(|b| {
        let m = &b["musicInlineBadgeRenderer"];
        m.pointer("/icon/iconType").and_then(|t| t.as_str()) == Some("MUSIC_EXPLICIT_BADGE")
            || m.pointer("/accessibilityData/accessibilityData/label").and_then(|t| t.as_str()).is_some_and(|l| l.eq_ignore_ascii_case("explicit"))
    })
}

/// What kind of video YouTube Music says it is: "MUSIC_VIDEO_TYPE_OMV" (the official clip), "…_ATV" (the song with its
/// cover), "…_UGC" (anybody's upload), "…_OFFICIAL_SOURCE_MUSIC"…
fn video_type(v: &Value) -> String {
    const CONFIG: &str = "/watchEndpoint/watchEndpointMusicSupportedConfigs/watchEndpointMusicConfig/musicVideoType";
    [
        format!("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint{CONFIG}"),
        format!("/navigationEndpoint{CONFIG}"),
    ]
    .iter()
    .find_map(|p| v.pointer(p).and_then(|t| t.as_str()))
    .unwrap_or("")
    .to_string()
}

/// Songs (or videos) and what kind of video each one is.
fn search_in(q: &str, filter: &str) -> Result<Vec<(Track, String)>, String> {
    let v = innertube("search", json!({ "query": q, "params": filter }))?;
    let mut out = Vec::new();
    let sections = v
        .pointer("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(|s| s.as_array())
        .cloned()
        .unwrap_or_default();
    for s in sections {
        let Some(items) = s.pointer("/musicShelfRenderer/contents").and_then(|c| c.as_array()) else { continue };
        for it in items {
            let r = &it["musicResponsiveListItemRenderer"];
            let Some(id) = r.pointer("/playlistItemData/videoId").and_then(|x| x.as_str()) else { continue };
            let cols = r["flexColumns"].as_array().cloned().unwrap_or_default();
            let title = cols.first().map(|c| runs_text(&c["musicResponsiveListItemFlexColumnRenderer"]["text"])).unwrap_or_default();
            let runs = cols.get(1).and_then(|c| c["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"].as_array().cloned()).unwrap_or_default();
            let (mut artists, mut album, mut dur) = (Vec::new(), String::new(), 0.0);
            for run in &runs {
                let text = run["text"].as_str().unwrap_or("");
                let kind = run
                    .pointer("/navigationEndpoint/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")
                    .and_then(|k| k.as_str())
                    .unwrap_or("");
                match kind {
                    "MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL" => artists.push(text.to_string()),
                    "MUSIC_PAGE_TYPE_ALBUM" => album = text.to_string(),
                    _ => {
                        if let Some(d) = parse_clock(text).filter(|_| text.contains(':')) {
                            dur = d;
                        }
                    }
                }
            }
            if artists.is_empty() {
                // artists without a link (featurings): the first run
                if let Some(a) = runs.first().and_then(|r| r["text"].as_str()) {
                    artists.push(a.to_string());
                }
            }
            let thumbs = r.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails").and_then(|t| t.as_array()).cloned().unwrap_or_default();
            let cover = thumbs.last().and_then(|t| t["url"].as_str()).map(|u| big_thumb(u, 544));
            let explicit = explicit_badge(r);
            out.push((
                Track {
                    key: format!("yt:{id}"),
                    title,
                    artist: artists.join(", "),
                    album,
                    dur,
                    yt: Some(id.to_string()),
                    cover,
                    explicit,
                    ..Default::default()
                },
                video_type(r),
            ));
        }
    }
    Ok(out)
}

/// Search suggestions while typing.
pub fn suggest(q: &str) -> Vec<String> {
    let Ok(v) = innertube("music/get_search_suggestions", json!({ "input": q })) else { return Vec::new() };
    let mut out = Vec::new();
    if let Some(sections) = v["contents"].as_array() {
        for s in sections {
            for it in s.pointer("/searchSuggestionsSectionRenderer/contents").and_then(|c| c.as_array()).into_iter().flatten() {
                let t = runs_text(&it["searchSuggestionRenderer"]["suggestion"]);
                if !t.is_empty() {
                    out.push(t);
                }
            }
        }
    }
    out.truncate(8);
    out
}

/// The title without its "(feat. …)", "(with …)" part: those names are artists, not words of the title.
pub fn bare_title(s: &str) -> String {
    let mut out = s.to_string();
    for open in ['(', '['] {
        let close = if open == '(' { ')' } else { ']' };
        while let Some(i) = out.find(open) {
            let inner_start = i + 1;
            let Some(len) = out[inner_start..].find(close) else { break };
            let inner = out[inner_start..inner_start + len].trim().to_lowercase();
            if inner.starts_with("feat") || inner.starts_with("ft.") || inner.starts_with("with ") || inner.starts_with("prod") {
                out.replace_range(i..inner_start + len + 1, "");
            } else {
                break;
            }
        }
    }
    for cut in [" feat. ", " ft. ", " featuring "] {
        if let Some(i) = out.to_lowercase().find(cut) {
            out.truncate(i);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !matches!(*w, "feat" | "ft" | "the" | "a" | "remastered" | "remaster" | "version" | "official" | "audio"))
        .map(String::from)
        .collect()
}

/// How well a found song matches the wanted one (0..1): words of the title and artist, and the length.
pub fn score(want: &Track, got: &Track) -> f64 {
    let frac = |want: &[String], got: &[String]| if want.is_empty() { 0.0 } else { want.iter().filter(|w| got.contains(w)).count() as f64 / want.len() as f64 };
    let tw = words(&bare_title(&want.title));
    let gt = words(&got.title);
    let gw = words(&format!("{} {}", got.title, got.album));
    // the title counts; the album only helps (a song named like someone else's album is not that album's song)
    let title = frac(&tw, &gt).max(frac(&tw, &gw) * 0.5);
    // the performer counts; a name in the title ("made famous by …", a tribute) only half
    let aw = words(&want.artist);
    let ga = words(&got.artist);
    let by_artist = if aw.is_empty() { 0.5 } else { frac(&aw, &ga).max(frac(&aw, &gt) * 0.5) };
    // the featured singers count too (a label's video lists them all in its title)
    let feat: String = want.title.chars().skip(bare_title(&want.title).chars().count()).collect();
    let fw: Vec<String> = aw.iter().cloned().chain(words(&feat)).collect();
    let with_feat = if fw.is_empty() { 0.0 } else { frac(&fw, &ga).max(frac(&fw, &gt) * 0.5) };
    let artist = by_artist.max(with_feat);
    let (length, far) = if want.dur > 0.0 && got.dur > 0.0 {
        let d = (want.dur - got.dur).abs();
        let l = if d <= 3.0 {
            1.0
        } else if d <= 10.0 {
            0.7
        } else if d <= 30.0 {
            0.3
        } else {
            0.0
        };
        (l, d > 30.0)
    } else {
        (0.5, false)
    };
    // a live, karaoke or cover version, a tribute, only when asked for
    let unwanted = [
        "live",
        "karaoke",
        "instrumental",
        "cover",
        "remix",
        "sped",
        "slowed",
        "nightcore",
        "tribute",
        "famous",
        "popularized",
        "originally",
        "performed",
        "coverband",
        "lofi",
        "acoustic",
        "piano",
        "workout",
    ];
    let wt = words(&want.title);
    let gall = words(&format!("{} {} {}", got.title, got.album, got.artist));
    let mut penalty = unwanted.iter().filter(|u| gall.iter().any(|w| w == *u) && !wt.iter().any(|w| w == *u)).count() as f64 * 0.3;
    // "… by Rihanna" in the title of a song by someone else: a copy
    let gtl = got.title.to_lowercase().replace(['\'', '"'], "");
    if aw.iter().any(|a| gtl.contains(&format!("by {a}"))) && !want.title.to_lowercase().contains(" by ") {
        penalty += 0.6;
    }
    let s = title * 0.45 + artist * 0.35 + length * 0.2 - penalty;
    // half a minute longer or shorter: most likely another song (or another version)
    (if far { s * 0.5 } else { s }).clamp(0.0, 1.0)
}

/// The best match; when a version is wanted (`explicit`: Some(true) explicit, Some(false) clean) and the other version
/// of the same song is about as good, that one.
pub fn best_of(want: &Track, results: Vec<Track>, explicit: Option<bool>) -> Option<(f64, Track)> {
    let scored: Vec<(f64, Track)> = results.into_iter().take(8).map(|t| (score(want, &t), t)).collect();
    let best = scored.iter().max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))?.clone();
    let wanted = explicit.or(want.explicit.then_some(true));
    if let Some(w) = wanted
        && best.1.explicit != w
        && let Some(twin) = scored
            .iter()
            .filter(|(s, t)| t.explicit == w && *s >= best.0 - 0.12 && same_song(&best.1, t))
            .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
    {
        return Some(twin.clone());
    }
    Some(best)
}

/// The YouTube Music song for a song known by its title, artist and length (an imported one). None: nothing close.
/// Songs first; then the music videos (some songs are only there, like Drake's "Hotline Bling"). `explicit`: the
/// version wanted when both exist (None: the one the service had, or YouTube Music's first).
pub fn find_match(want: &Track, explicit: Option<bool>) -> Option<Track> {
    let q = format!("{} {}", want.artist.split(',').next().unwrap_or(""), bare_title(&want.title));
    if let Some((s, t)) = search(q.trim()).ok().and_then(|r| best_of(want, r, explicit))
        && s >= 0.55
    {
        return Some(t);
    }
    let (s, mut t) = search_videos(q.trim()).ok().and_then(|r| best_of(want, r, None))?;
    if s < 0.6 {
        return None;
    }
    // a video: the names of the song, and a square cover (the service's, or Apple's)
    t.title = want.title.clone();
    t.artist = want.artist.clone();
    t.album = want.album.clone();
    t.cover = want.cover.clone().or_else(|| itunes_cover(want)).or(t.cover);
    Some(t)
}

// ───────────────────────── explicit and clean versions ─────────────────────────

/// Words that only say which version a song is.
const VERSION_WORDS: [&str; 11] = ["clean", "explicit", "edited", "edit", "censored", "uncensored", "dirty", "version", "radio", "lp", "album"];

/// The title (or album) without what only names the version: "(Clean)", "[Explicit]", "(Edited Version)", "- Clean".
pub fn plain_title(s: &str) -> String {
    let only_version = |inner: &str| {
        let w: Vec<String> = inner.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
        !w.is_empty()
            && w.iter().all(|w| VERSION_WORDS.contains(&w.as_str()))
            && w.iter().any(|w| matches!(w.as_str(), "clean" | "explicit" | "edited" | "censored" | "uncensored" | "dirty"))
    };
    let mut out = s.to_string();
    for (open, close) in [('(', ')'), ('[', ']')] {
        let mut from = 0;
        while let Some(i) = out[from..].find(open).map(|i| i + from) {
            let Some(len) = out[i + 1..].find(close) else { break };
            if only_version(&out[i + 1..i + 1 + len]) {
                out.replace_range(i..i + len + 2, "");
            } else {
                from = i + 1;
            }
        }
    }
    if let Some(i) = out.rfind(" - ")
        && only_version(&out[i + 3..])
    {
        out.truncate(i);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Two entries of the same song (whatever their version): same title and main artist, same album or same length,
/// lengths close.
pub fn same_song(a: &Track, b: &Track) -> bool {
    let title = |t: &Track| words(&bare_title(&plain_title(&t.title)));
    if title(a).is_empty() || title(a) != title(b) {
        return false;
    }
    let main = |t: &Track| words(t.artist.split([',', '&']).next().unwrap_or(""));
    let (ma, mb) = (main(a), main(b));
    let all_b = words(&b.artist);
    let all_a = words(&a.artist);
    if ma.is_empty() || mb.is_empty() || !(ma.iter().all(|w| all_b.contains(w)) || mb.iter().all(|w| all_a.contains(w))) {
        return false;
    }
    let known = a.dur > 0.0 && b.dur > 0.0;
    let gap = (a.dur - b.dur).abs();
    if known && gap > 8.0 {
        return false;
    }
    let album = |t: &Track| words(&plain_title(&t.album));
    let same_album = a.album.is_empty() || b.album.is_empty() || album(a) == album(b);
    same_album || (known && gap <= 2.0)
}

/// With a version wanted, a list keeps one entry per song: the wanted version, at the place of the first of the two.
/// Songs with one version stay as they are.
pub fn prefer(list: Vec<Track>, explicit: Option<bool>) -> Vec<Track> {
    let Some(w) = explicit else { return list };
    let mut out: Vec<Track> = Vec::with_capacity(list.len());
    let mut used = vec![false; list.len()];
    for i in 0..list.len() {
        if used[i] {
            continue;
        }
        let t = &list[i];
        let twin = (0..list.len()).find(|&j| j != i && !used[j] && list[j].explicit != t.explicit && same_song(t, &list[j]));
        match twin {
            Some(j) => {
                used[i] = true;
                used[j] = true;
                out.push(if t.explicit == w { t.clone() } else { list[j].clone() });
            }
            None => {
                used[i] = true;
                out.push(t.clone());
            }
        }
    }
    out
}

/// What a search says about the other version of a song.
#[derive(Debug, Default)]
pub struct Version {
    /// The wanted version of the same song, if YouTube Music has it.
    pub other: Option<Track>,
    /// The song itself was in the results: whether it is explicit.
    pub itself: Option<bool>,
}

/// Looks for the explicit (or clean) version of a song on YouTube Music.
pub fn find_version(t: &Track, explicit: bool) -> Result<Version, String> {
    let q = format!("{} {}", t.artist.split(',').next().unwrap_or(""), bare_title(&plain_title(&t.title)));
    let found = search(q.trim())?;
    Ok(pick_version(t, found, explicit))
}

pub fn pick_version(t: &Track, found: Vec<Track>, explicit: bool) -> Version {
    let itself = found.iter().find(|r| r.key == t.key).map(|r| r.explicit);
    let other = found
        .into_iter()
        .filter(|r| r.key != t.key && r.explicit == explicit && same_song(t, r))
        .map(|r| (score(t, &r), r))
        .filter(|(s, _)| *s >= 0.5)
        .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(_, r)| r);
    Version { other, itself }
}

// ───────────────────────── music videos ─────────────────────────

/// Words of a video title that say it is not the clip itself (YouTube Music also calls "official" the song's audio
/// with its cover, its lyric video, its instrumental…).
const CLIP_JUNK: [&str; 19] = [
    "lyric",
    "lyrics",
    "visualizer",
    "visualiser",
    "audio",
    "letra",
    "paroles",
    "karaoke",
    "fan",
    "instrumental",
    "remix",
    "live",
    "cover",
    "acoustic",
    "teaser",
    "trailer",
    "sped",
    "slowed",
    "nightcore",
];

/// Is this video the official clip of the song: official ("OMV"), same song, not a lyric video, close length (a clip
/// may be up to two minutes longer, for its scenes: its sound then has to say where the song is in it, see `clip_sync`).
pub fn clip_ok(song: &Track, v: &Track, kind: &str) -> bool {
    if kind != "MUSIC_VIDEO_TYPE_OMV" {
        return false;
    }
    // every word here ("words" leaves out "audio" and "official")
    let all = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect::<Vec<_>>();
    let st = all(&song.title);
    if all(&v.title).iter().any(|w| CLIP_JUNK.contains(&w.as_str()) && !st.contains(w)) {
        return false;
    }
    if song.dur > 0.0 && v.dur > 0.0 && (song.dur - v.dur > 20.0 || v.dur - song.dur > 120.0) {
        return false;
    }
    let plain = Track { title: plain_title(&song.title), dur: 0.0, ..song.clone() };
    score(&plain, &Track { dur: 0.0, ..v.clone() }) >= 0.6
}

/// The official music video of a song (its YouTube id), if there is one: YouTube Music's own "video" side of the song
/// first, then its search of videos. Err: the search could not be made (nothing to remember).
pub fn find_clip(t: &Track) -> Result<Option<Track>, String> {
    if let Some(id) = &t.yt
        && let Ok(v) = innertube("next", json!({ "videoId": id, "isAudioOnly": true }))
        && let Some(first) = v
            .pointer("/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs/0/tabRenderer/content/musicQueueRenderer/content/playlistPanelRenderer/contents/0")
    {
        let primary = first.pointer("/playlistPanelVideoWrapperRenderer/primaryRenderer/playlistPanelVideoRenderer").unwrap_or(&first["playlistPanelVideoRenderer"]);
        let mut sides = vec![primary];
        if let Some(c) = first.pointer("/playlistPanelVideoWrapperRenderer/counterpart/0/counterpartRenderer/playlistPanelVideoRenderer") {
            sides.push(c);
        }
        for r in sides {
            let Some(vid) = r["videoId"].as_str() else { continue };
            let v = Track {
                key: format!("yt:{vid}"),
                title: runs_text(&r["title"]),
                artist: r["longBylineText"]["runs"].as_array().and_then(|a| a.first()).and_then(|x| x["text"].as_str()).unwrap_or("").to_string(),
                dur: parse_clock(&runs_text(&r["lengthText"])).unwrap_or(0.0),
                yt: Some(vid.to_string()),
                ..Default::default()
            };
            let kind = video_type(r);
            let ok = clip_ok(t, &v, &kind);
            crate::clip::log(format!("clip: next {vid} {kind} {:?} {:.0}s ok={ok}", v.title, v.dur));
            if ok {
                return Ok(Some(v));
            }
        }
    }
    let q = format!("{} {}", t.artist.split(',').next().unwrap_or(""), bare_title(&plain_title(&t.title)));
    let found = match search_in(q.trim(), VIDEOS) {
        Ok(f) => f,
        Err(e) => {
            crate::clip::log(format!("clip: video search {q:?} failed: {e}"));
            return Err(e);
        }
    };
    if crate::clip::logging() {
        for (v, kind) in found.iter().take(6) {
            crate::clip::log(format!(
                "clip: search {} {kind} {:?} by {:?} {:.0}s (song {:.0}s) ok={}",
                v.key,
                v.title,
                v.artist,
                v.dur,
                t.dur,
                clip_ok(t, v, kind)
            ));
        }
    }
    Ok(found.into_iter().take(6).filter(|(v, kind)| clip_ok(t, v, kind)).map(|(v, _)| (score(t, &v), v)).max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, v)| v))
}

/// Where the search of a song's clip is remembered ("<clip id> <seconds>", or "none <when>"), next to its sound in
/// the cache (it goes with it). Songs that are only files of the person's are searched each time.
fn clip_memo(t: &Track) -> Option<PathBuf> {
    cache_name(t).map(|n| cache_dir().join(format!("{n}.clip.id")))
}

/// Songs without a clip are searched again after this long (one may come out).
const CLIP_NONE_DAYS: u64 = 30;

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// What the memo says: Some(Some(clip)), Some(None) for "no clip", None when there is nothing (usable) in it.
fn read_clip_memo(s: &str) -> Option<Option<Track>> {
    let mut p = s.split_whitespace();
    match (p.next()?, p.next()?.parse::<f64>().ok()?) {
        ("none", at) => (unix_now().saturating_sub(at as u64) < CLIP_NONE_DAYS * 86400).then_some(None),
        (id, dur) => Some(Some(Track { key: format!("yt:{id}"), yt: Some(id.to_string()), dur, ..Default::default() })),
    }
}

/// The official clip of a song: remembered from an earlier search (that search is most of a second), else searched.
pub fn clip_of(t: &Track) -> Result<Option<Track>, String> {
    let memo = clip_memo(t);
    if let Some(known) = memo.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| read_clip_memo(&s)) {
        crate::clip::log(format!("clip: remembered {:?}", known.as_ref().and_then(|v| v.yt.as_deref())));
        return Ok(known);
    }
    let v = find_clip(t)?;
    if let Some(p) = memo {
        let _ = std::fs::create_dir_all(cache_dir());
        let line = match &v {
            Some(v) => format!("{} {:.1}", v.yt.as_deref().unwrap_or(""), v.dur),
            None => format!("none {}", unix_now()),
        };
        let _ = std::fs::write(p, line);
    }
    Ok(v)
}

/// Songs whose clip is being fetched: one fetch per song at a time (the next song's clip, fetched ahead, may still be
/// on its way when that song starts: the second one waits for it, then finds the file in the cache).
static CLIP_TURNS: (std::sync::Mutex<Vec<String>>, std::sync::Condvar) = (std::sync::Mutex::new(Vec::new()), std::sync::Condvar::new());

struct ClipTurn(String);

impl ClipTurn {
    fn take(key: &str) -> ClipTurn {
        let (m, c) = &CLIP_TURNS;
        let mut busy = m.lock().unwrap_or_else(|e| e.into_inner());
        while busy.iter().any(|k| k == key) {
            busy = c.wait(busy).unwrap_or_else(|e| e.into_inner());
        }
        busy.push(key.to_string());
        ClipTurn(key.to_string())
    }
}

impl Drop for ClipTurn {
    fn drop(&mut self) {
        let (m, c) = &CLIP_TURNS;
        m.lock().unwrap_or_else(|e| e.into_inner()).retain(|k| *k != self.0);
        c.notify_all();
    }
}

/// The music video of the song `t` at `height`, found and fetched (see `fetch_clip`), or from the cache.
/// Blocking: call it on a thread.
pub fn clip_for(t: &Track, height: u32) -> Result<Option<(PathBuf, f64)>, String> {
    let _turn = ClipTurn::take(&t.key);
    let Some(v) = clip_of(t)? else { return Ok(None) };
    let r = fetch_clip(t, &v, height);
    if r.is_err() {
        // (the video may be gone from YouTube: searched again next time)
        if let Some(p) = clip_memo(t) {
            let _ = std::fs::remove_file(p);
        }
    }
    r
}

/// The name of a song's files in the cache (its music video's files start with it too).
fn clip_name(t: &Track, clip_id: &str) -> String {
    cache_name(t).unwrap_or_else(|| format!("yt-v{}", crate::library::safe_name(clip_id)))
}

/// Where a song's music video is kept: next to its sound in the cache (they go together), one file per height.
pub fn clip_path(t: &Track, clip_id: &str, height: u32) -> PathBuf {
    cache_dir().join(format!("{}.clip.{height}.mp4", clip_name(t, clip_id)))
}

/// What the cache says of where the song is in its clip `id`: Some(None) when it was found not to follow the song (not
/// fetched and compared again at each play), None when nothing is known yet.
fn known_sync(t: &Track, id: &str) -> Option<Option<f64>> {
    let s = std::fs::read_to_string(cache_dir().join(format!("{}.clip.sync", clip_name(t, id)))).ok()?;
    let mut p = s.split_whitespace();
    if p.next() != Some(id) {
        return None;
    }
    match p.next()? {
        "none" => Some(None),
        o => o.parse::<f64>().ok().map(Some),
    }
}

/// How far ahead of the song its clip `v` plays (seconds), kept in the cache next to it ("<clip id> <seconds>", or
/// "<clip id> none"). None: the clip's sound is not the song's recording, and the clip is too much longer than the song
/// to be played in time without knowing where the song is in it.
fn clip_sync(t: &Track, v: &Track) -> Option<f64> {
    let id = v.yt.as_deref().unwrap_or("");
    if let Some(known) = known_sync(t, id) {
        return known;
    }
    let path = cache_dir().join(format!("{}.clip.sync", clip_name(t, id)));
    let long = t.dur > 0.0 && v.dur > 0.0 && (v.dur - t.dur).abs() > 20.0;
    let start = Instant::now();
    let found = clip_offset(t, id);
    crate::clip::log(format!("clip: where the song is in the clip ({:.0}s, song {:.0}s): {found:?} in {:.1}s", v.dur, t.dur, start.elapsed().as_secs_f64()));
    let o = match found {
        Ok(Some(o)) => o,
        // (not saved: the song may still be downloading, or the network down)
        Err(_) => return (!long).then_some(0.0),
        Ok(None) if long => {
            let _ = std::fs::write(&path, format!("{id} none"));
            return None;
        }
        Ok(None) => 0.0,
    };
    let _ = std::fs::write(&path, format!("{id} {o:.3}"));
    Some(o)
}

/// The song's whole sound: the person's file, or the cache once its download is done (waited for).
fn song_file(t: &Track) -> Result<PathBuf, String> {
    if let Some(p) = t.path.as_ref().filter(|p| p.is_file()) {
        return Ok(p.clone());
    }
    let start = Instant::now();
    loop {
        if let Some(p) = cached(t) {
            return Ok(p);
        }
        if start.elapsed() > Duration::from_secs(90) {
            return Err("the song is not in the cache".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Compares the song's sound with its clip's (fetched for that, then deleted): see `align`.
fn clip_offset(t: &Track, clip_id: &str) -> Result<Option<f64>, String> {
    if !have_ytdlp() {
        return Err("yt-dlp missing".into());
    }
    // the clip's sound is fetched while the song's own is still on its way (the clip is looked for as soon as the
    // song is asked): compared once both are there
    let name = clip_name(t, clip_id);
    let sound = cache_dir().join(format!("{name}.clip.sound.m4a"));
    let marker = cache_dir().join(format!("{name}.clip.sound.downloading"));
    let _ = std::fs::create_dir_all(cache_dir());
    let _ = std::fs::write(&marker, b"");
    let ok = cmd()
        .args(["-f", "140/bestaudio[ext=m4a]", "--no-part", "--no-mtime", "--force-overwrites", "--fixup", "never", "-o"])
        .arg(&sound)
        .arg("--")
        .arg(format!("https://www.youtube.com/watch?v={clip_id}"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    crate::clip::log(format!("clip: its sound fetched ({ok})"));
    let r = if !ok {
        Err("its sound could not be fetched".into())
    } else {
        song_file(t).and_then(|song| crate::align::mono(&song).and_then(|a| Ok(crate::align::offset(&a, &crate::align::mono(&sound)?))))
    };
    let _ = std::fs::remove_file(&sound);
    let _ = std::fs::remove_file(&marker);
    r
}

/// The yt-dlp choice of a music video at `h` lines: picture only, H.264 in MP4 (what Windows always decodes), from
/// YouTube's DASH streams (its HLS ones arrive as MPEG-TS, which Media Foundation will not read as an MP4); the height
/// closest to `h` without going over, else the smallest above. Another MP4 codec (AV1) only when there is no H.264.
pub fn clip_format(h: u32) -> [String; 4] {
    ["-f".into(), "bv*[vcodec^=avc1][ext=mp4][protocol=https]/bv*[ext=mp4][protocol=https]".into(), "-S".into(), format!("res:{h}")]
}

/// Fetches the music video `v` of the song `t` (picture only, H.264 when there is one, at most `height` lines) into
/// the cache, as a plain MP4, with how far ahead of the song it plays. None: it cannot be played in time with the song.
/// Blocking: call it on a thread.
pub fn fetch_clip(t: &Track, v: &Track, height: u32) -> Result<Option<(PathBuf, f64)>, String> {
    let clip_id = v.yt.as_deref().unwrap_or("");
    let h = height.clamp(144, 2160);
    let file = clip_path(t, clip_id, h);
    match known_sync(t, clip_id) {
        Some(None) => return Ok(None),
        Some(Some(o)) => {
            clip_video(clip_id, h, &file)?;
            return Ok(Some((file, o)));
        }
        None => {}
    }
    // the clip's sound is compared with the song's while its picture downloads: each is a yt-dlp run of several
    // seconds (mostly its start-up), so side by side rather than one after the other
    let sync = std::thread::spawn({
        let (t, v) = (t.clone(), v.clone());
        move || clip_sync(&t, &v)
    });
    let got = clip_video(clip_id, h, &file);
    let offset = sync.join().unwrap_or(None);
    match (got, offset) {
        (Ok(()), Some(o)) => Ok(Some((file, o))),
        // a clip that cannot follow the song: its picture is of no use
        (_, None) => {
            let _ = std::fs::remove_file(&file);
            Ok(None)
        }
        (Err(e), _) => Err(e),
    }
}

/// The picture of the clip `clip_id` at `h` lines into `file` (from the cache when it is there), as a plain MP4.
fn clip_video(clip_id: &str, h: u32, file: &Path) -> Result<(), String> {
    let marker = file.with_extension("downloading");
    if file.is_file() && !marker.exists() {
        // (one fetched by an earlier version may still be in fragments)
        if crate::mp4::fragmented(file) {
            let _ = std::fs::write(&marker, b"");
            let r = plain_clip(file);
            let _ = std::fs::remove_file(&marker);
            r?;
        }
        return Ok(());
    }
    if !have_ytdlp() {
        return Err("yt-dlp missing".into());
    }
    std::fs::create_dir_all(cache_dir()).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(file);
    let _ = std::fs::write(&marker, b"");
    let format = clip_format(h);
    crate::clip::log(format!("clip: yt-dlp {} -o {} {clip_id}", format.join(" "), file.display()));
    let start = Instant::now();
    let out = cmd()
        .args(&format)
        .args(["--no-part", "--no-mtime", "--force-overwrites", "--fixup", "never", "-o"])
        .arg(file)
        .arg("--")
        .arg(format!("https://www.youtube.com/watch?v={clip_id}"))
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output();
    let ok = out.as_ref().is_ok_and(|o| o.status.success()) && file.is_file();
    if crate::clip::logging() {
        match &out {
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr);
                let tail: Vec<&str> = err.lines().rev().take(6).collect();
                crate::clip::log(format!("clip: yt-dlp exit {:?} in {:.1}s, stderr: {}", o.status.code(), start.elapsed().as_secs_f64(), tail.join(" | ")));
            }
            Err(e) => crate::clip::log(format!("clip: yt-dlp did not start: {e}")),
        }
        if ok {
            crate::clip::log(format!("clip: file {} bytes, {}", std::fs::metadata(file).map(|m| m.len()).unwrap_or(0), probe(file)));
        }
    }
    let ok = ok && plain_clip(file).is_ok();
    let _ = std::fs::remove_file(&marker);
    if !ok {
        let _ = std::fs::remove_file(file);
        return Err("video download failed".into());
    }
    crate::cache::request(crate::cache::Job::Trim);
    Ok(())
}

/// YouTube's DASH video comes in fragments, and Media Foundation cannot seek in those (it jumps to the end): the file
/// is rewritten as a plain MP4, the pictures untouched. A file it cannot rewrite is deleted (the cover instead).
fn plain_clip(file: &Path) -> Result<(), String> {
    if !crate::mp4::fragmented(file) {
        return Ok(());
    }
    let tmp = file.with_extension("plain.mp4");
    let start = Instant::now();
    let r = crate::mp4::defragment(file, &tmp).and_then(|_| std::fs::rename(&tmp, file).map_err(|e| e.to_string()));
    crate::clip::log(format!("clip: fragments rewritten as a plain MP4 in {:.2}s: {r:?}", start.elapsed().as_secs_f64()));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
        let _ = std::fs::remove_file(file);
    } else if crate::clip::logging() {
        crate::clip::log(format!("clip: plain file {}", probe(file)));
    }
    r
}

/// For the log: what a video file holds (ffprobe, next to FFmpeg, when it is there).
fn probe(file: &Path) -> String {
    let exe = tools_dir().join("ffprobe.exe");
    if !exe.is_file() {
        return "(no ffprobe)".into();
    }
    Command::new(exe)
        .creation_flags(NO_WINDOW)
        .args(["-v", "error", "-show_entries", "format=format_name:stream=codec_name,profile,width,height", "-of", "compact"])
        .arg(file)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).replace(['\r', '\n'], " "))
        .unwrap_or_default()
}

/// The album cover of a song from Apple's public search (600 px).
pub fn itunes_cover(t: &Track) -> Option<String> {
    let q = net::enc(&format!("{} {}", t.artist.split(',').next().unwrap_or(""), bare_title(&t.title)));
    let v = net::get_json(&format!("https://itunes.apple.com/search?term={q}&entity=song&limit=5")).ok()?;
    let r = v["results"].as_array()?.iter().find(|r| {
        let got = Track {
            title: r["trackName"].as_str().unwrap_or("").into(),
            artist: r["artistName"].as_str().unwrap_or("").into(),
            dur: r["trackTimeMillis"].as_f64().unwrap_or(0.0) / 1000.0,
            ..Default::default()
        };
        score(t, &got) >= 0.6
    })?;
    r["artworkUrl100"].as_str().map(|u| u.replace("100x100bb", "600x600bb"))
}

/// Songs like this one (YouTube Music's radio of a song): for autoplay and "Song radio".
pub fn radio(id: &str) -> Result<Vec<Track>, String> {
    let v = innertube("next", json!({ "videoId": id, "playlistId": format!("RDAMVM{id}"), "isAudioOnly": true }))?;
    let items = v
        .pointer("/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs/0/tabRenderer/content/musicQueueRenderer/content/playlistPanelRenderer/contents")
        .and_then(|c| c.as_array())
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for it in items {
        let r = &it["playlistPanelVideoRenderer"];
        let Some(vid) = r["videoId"].as_str() else { continue };
        let runs = r["longBylineText"]["runs"].as_array().cloned().unwrap_or_default();
        let (mut artists, mut album) = (Vec::new(), String::new());
        for run in &runs {
            let text = run["text"].as_str().unwrap_or("");
            match run
                .pointer("/navigationEndpoint/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")
                .and_then(|k| k.as_str())
            {
                Some("MUSIC_PAGE_TYPE_ARTIST") => artists.push(text.to_string()),
                Some("MUSIC_PAGE_TYPE_ALBUM") => album = text.to_string(),
                _ => {}
            }
        }
        if artists.is_empty()
            && let Some(a) = runs.first().and_then(|r| r["text"].as_str())
        {
            artists.push(a.to_string());
        }
        let cover = r["thumbnail"]["thumbnails"].as_array().and_then(|t| t.last()).and_then(|t| t["url"].as_str()).map(|u| big_thumb(u, 544));
        out.push(Track {
            key: format!("yt:{vid}"),
            title: runs_text(&r["title"]),
            artist: artists.join(", "),
            album,
            dur: parse_clock(&runs_text(&r["lengthText"])).unwrap_or(0.0),
            yt: Some(vid.to_string()),
            cover,
            explicit: explicit_badge(r),
            ..Default::default()
        });
    }
    Ok(out)
}

// ───────────────────────── captions ─────────────────────────

/// What yt-dlp knows of a video, without fetching it (its language, its captions).
pub fn video_info(id: &str) -> Result<Value, String> {
    if !have_ytdlp() {
        return Err("yt-dlp missing".into());
    }
    let out = cmd()
        .args(["-J", "--skip-download", "--", &format!("https://www.youtube.com/watch?v={id}")])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("yt-dlp failed".into());
    }
    serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())
}

/// The captions people wrote in one language (WebVTT).
pub fn caption(id: &str, code: &str) -> Option<String> {
    let dir = data_dir().join("captions");
    std::fs::create_dir_all(&dir).ok()?;
    let name = format!("cc-{}", crate::library::safe_name(id));
    let _ = cmd()
        .args(["--skip-download", "--write-subs", "--no-write-auto-subs", "--sub-langs", code, "--sub-format", "vtt", "-o"])
        .arg(dir.join(format!("{name}.%(ext)s")))
        .args(["--", &format!("https://www.youtube.com/watch?v={id}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let file = dir.join(format!("{name}.{code}.vtt"));
    let text = std::fs::read_to_string(&file).ok();
    let _ = std::fs::remove_file(file);
    text
}

// ───────────────────────── sound ─────────────────────────

/// Where a source's sound is kept: <cache>/<name>.m4a (or .mp3 for SoundCloud).
pub fn cache_name(t: &Track) -> Option<String> {
    if let Some(id) = &t.yt {
        return Some(format!("yt-{}", crate::library::safe_name(id)));
    }
    t.url.as_ref().map(|u| format!("sc-{:016x}", fnv(u)))
}

pub fn fnv(s: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// A finished copy in the cache, if any.
pub fn cached(t: &Track) -> Option<PathBuf> {
    let name = cache_name(t)?;
    ["m4a", "mp3", "aac", "ogg", "opus", "webm"]
        .iter()
        .map(|e| cache_dir().join(format!("{name}.{e}")))
        .find(|p| p.is_file() && !cache_dir().join(format!("{name}.downloading")).exists())
}

/// Starts fetching a song's sound into the cache. Returns the file and its progress as soon as the first bytes are
/// there (playback can start), or an error. Blocking for those first seconds: call it on a thread.
pub fn fetch(t: &Track) -> Result<(PathBuf, Arc<Growth>), String> {
    if let Some(p) = cached(t) {
        let g = Arc::new(Growth::default());
        g.done.store(true, Ordering::Release);
        return Ok((p, g));
    }
    if !have_ytdlp() {
        return Err("yt-dlp missing".into());
    }
    let name = cache_name(t).ok_or("nothing to fetch")?;
    let dir = cache_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (url, format, ext) = match (&t.yt, &t.url) {
        (Some(id), _) => (format!("https://music.youtube.com/watch?v={id}"), "140/bestaudio[ext=m4a]/bestaudio[acodec^=mp4a]", "m4a"),
        (None, Some(u)) => (u.clone(), "http_mp3_128/hls_mp3_128/bestaudio[ext=mp3]/bestaudio[acodec^=mp4a]/bestaudio", "mp3"),
        _ => return Err("nothing to fetch".into()),
    };
    let file = dir.join(format!("{name}.{ext}"));
    let marker = dir.join(format!("{name}.downloading"));
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::write(&marker, b"");
    let mut child = cmd()
        // no "fixup": the player reads YouTube's stream format as it is, and keeps the file open while it plays
        .args(["-f", format, "--no-part", "--no-mtime", "--no-continue", "--force-overwrites", "--fixup", "never", "-o"])
        .arg(&file)
        .arg("--")
        .arg(&url)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let g = Arc::new(Growth::default());
    // wait for the first bytes (or the end, or an error)
    let start = Instant::now();
    loop {
        if std::fs::metadata(&file).is_ok_and(|m| m.len() > 64 * 1024) {
            break;
        }
        if let Ok(Some(st)) = child.try_wait() {
            if st.success() && file.is_file() {
                break;
            }
            let mut err = String::new();
            if let Some(mut e) = child.stderr.take() {
                use std::io::Read;
                let _ = e.read_to_string(&mut err);
            }
            let _ = std::fs::remove_file(&marker);
            let line = err.lines().rev().find(|l| l.contains("ERROR")).unwrap_or("yt-dlp failed").replace("ERROR: ", "");
            return Err(line.chars().take(200).collect());
        }
        if start.elapsed() > Duration::from_secs(40) {
            let _ = child.kill();
            let _ = std::fs::remove_file(&marker);
            return Err("timed out".into());
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    // the rest arrives while the song plays
    let g2 = g.clone();
    let f2 = file.clone();
    std::thread::spawn(move || {
        let ok = child.wait().is_ok_and(|s| s.success()) && f2.is_file();
        if ok {
            let _ = std::fs::remove_file(&marker);
            g2.done.store(true, Ordering::Release);
        } else {
            g2.failed.store(true, Ordering::Release);
            let _ = std::fs::remove_file(&f2);
            let _ = std::fs::remove_file(&marker);
        }
        // the cache makes room on its own thread (the often played songs stay)
        crate::cache::request(crate::cache::Job::Trim);
    });
    Ok((file, g))
}

/// Saves a song for good in `folder` ("Artist - Title.m4a"), with its tags and cover. The sound comes from the
/// cache (fetched if needed). MP3: converted by FFmpeg. Returns the new file.
pub fn download(t: &Track, folder: &Path, mp3: bool, cover: Option<Vec<u8>>) -> Result<PathBuf, String> {
    let (src, g) = fetch(t)?;
    let start = Instant::now();
    while !g.done.load(Ordering::Acquire) {
        if g.failed.load(Ordering::Acquire) {
            return Err("download failed".into());
        }
        if start.elapsed() > Duration::from_secs(600) {
            return Err("timed out".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let base = crate::library::safe_name(&if t.artist.is_empty() {
        t.title.clone()
    } else {
        format!("{} - {}", t.artist.split(',').next().unwrap_or("").trim(), t.title)
    });
    let src_ext = src.extension().and_then(|e| e.to_str()).unwrap_or("m4a").to_string();
    let ext = if mp3 { "mp3".to_string() } else { src_ext.clone() };
    let mut dest = folder.join(format!("{base}.{ext}"));
    let mut n = 2;
    while dest.exists() {
        dest = folder.join(format!("{base} ({n}).{ext}"));
        n += 1;
    }
    if mp3 && src_ext != "mp3" {
        if !have_ffmpeg() {
            return Err("FFmpeg missing".into());
        }
        let st = Command::new(ffmpeg())
            .creation_flags(NO_WINDOW)
            .args(["-v", "error", "-y", "-i"])
            .arg(&src)
            .args(["-vn", "-c:a", "libmp3lame", "-b:a", "320k"])
            .arg(&dest)
            .status()
            .map_err(|e| e.to_string())?;
        if !st.success() {
            return Err("FFmpeg could not convert".into());
        }
    } else if src_ext == "m4a" && have_ffmpeg() {
        // YouTube's stream (fragmented MP4) rewritten as a plain M4A, the sound untouched: every player reads it
        let st = Command::new(ffmpeg())
            .creation_flags(NO_WINDOW)
            .args(["-v", "error", "-y", "-i"])
            .arg(&src)
            .args(["-vn", "-c:a", "copy", "-movflags", "+faststart"])
            .arg(&dest)
            .status()
            .map_err(|e| e.to_string())?;
        if !st.success() {
            std::fs::copy(&src, &dest).map_err(|e| e.to_string())?;
        }
    } else {
        std::fs::copy(&src, &dest).map_err(|e| e.to_string())?;
    }
    if let Err(e) = write_tags(&dest, t, cover) {
        eprintln!("tags: {e}");
    }
    Ok(dest)
}

/// Title, artist, album, cover, and where the song came from (to recognise it when the folder is scanned).
pub fn write_tags(path: &Path, t: &Track, cover: Option<Vec<u8>>) -> Result<(), String> {
    use lofty::{
        config::WriteOptions,
        file::{AudioFile, TaggedFileExt},
        picture::{MimeType, Picture, PictureType},
        prelude::Accessor,
        tag::Tag,
    };
    let mut f = lofty::read_from_path(path).map_err(|e| e.to_string())?;
    if f.primary_tag().is_none() {
        let tt = f.primary_tag_type();
        f.insert_tag(Tag::new(tt));
    }
    let tag = f.primary_tag_mut().ok_or("no tag")?;
    tag.set_title(t.title.clone());
    if !t.artist.is_empty() {
        tag.set_artist(t.artist.clone());
    }
    if !t.album.is_empty() {
        tag.set_album(t.album.clone());
    }
    if let Some(id) = &t.yt {
        tag.set_comment(format!("plume:yt:{id}"));
    }
    if let Some(data) = cover {
        tag.push_picture(Picture::new_unchecked(PictureType::CoverFront, Some(MimeType::Jpeg), None, data));
    }
    f.save_to_path(path, WriteOptions::default()).map_err(|e| e.to_string())
}

/// Songs of a playlist yt-dlp can read (SoundCloud sets, YouTube playlists): title, artist, length, page.
pub fn list(url: &str) -> Result<(String, Vec<Track>), String> {
    if !have_ytdlp() {
        return Err("yt-dlp missing".into());
    }
    let soundcloud = url.contains("soundcloud.com");
    let mut c = Command::new(ytdlp());
    c.creation_flags(NO_WINDOW).stdin(Stdio::null()).args(["--encoding", "utf-8", "--no-warnings", "-J"]);
    // SoundCloud's quick listing has no titles: its songs are read one by one (a second or two for a set)
    if !soundcloud {
        c.arg("--flat-playlist");
    }
    c.args(["--", url]);
    let out = c.stdout(Stdio::piped()).stderr(Stdio::piped()).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(err.lines().rev().find(|l| l.contains("ERROR")).unwrap_or("yt-dlp error").replace("ERROR: ", "").chars().take(200).collect());
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let name = v["title"].as_str().unwrap_or("Playlist").to_string();
    // one song (not a set): itself
    let entries = match v["entries"].as_array() {
        Some(e) => e.clone(),
        None => vec![v.clone()],
    };
    let mut tracks = Vec::new();
    for e in &entries {
        let title = e["title"].as_str().unwrap_or("").to_string();
        let page = e["webpage_url"].as_str().or(e["url"].as_str()).unwrap_or("").to_string();
        let artist = e["uploader"].as_str().or(e["channel"].as_str()).or(e["artist"].as_str()).unwrap_or("").to_string();
        let dur = e["duration"].as_f64().unwrap_or(0.0);
        let thumb = e["thumbnails"].as_array().and_then(|t| t.last()).and_then(|t| t["url"].as_str()).map(String::from);
        if soundcloud {
            if page.is_empty() {
                continue;
            }
            tracks.push(Track { key: format!("sc:{page}"), title, artist, dur, url: Some(page), cover: thumb, ..Default::default() });
        } else if let Some(id) = e["id"].as_str() {
            let artist = artist.trim_end_matches(" - Topic").to_string();
            tracks.push(Track {
                key: format!("yt:{id}"),
                title,
                artist,
                dur,
                yt: Some(id.to_string()),
                cover: Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")),
                ..Default::default()
            });
        }
    }
    Ok((name, tracks))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clocks_and_thumbs() {
        assert_eq!(parse_clock("3:22"), Some(202.0));
        assert_eq!(parse_clock("1:02:03"), Some(3723.0));
        assert_eq!(parse_clock("abc"), None);
        assert_eq!(big_thumb("https://lh3.googleusercontent.com/x=w120-h120-l90-rj", 544), "https://lh3.googleusercontent.com/x=w544-h544-l90-rj");
    }

    #[test]
    fn matching() {
        let want = Track { title: "Blinding Lights".into(), artist: "The Weeknd".into(), dur: 200.0, ..Default::default() };
        let good = Track { title: "Blinding Lights".into(), artist: "The Weeknd".into(), album: "After Hours".into(), dur: 202.0, ..Default::default() };
        let live = Track { title: "Blinding Lights (Live)".into(), artist: "The Weeknd".into(), dur: 260.0, ..Default::default() };
        let other = Track { title: "Flashing Lights".into(), artist: "Kanye West".into(), dur: 238.0, ..Default::default() };
        assert!(score(&want, &good) > 0.9);
        assert!(score(&want, &live) < score(&want, &good));
        assert!(score(&want, &other) < 0.55);
        // "(feat. …)" names are not title words
        let feat = Track { title: "Champion (feat. Travis Scott)".into(), artist: "NAV, Travis Scott".into(), dur: 174.0, ..Default::default() };
        let got = Track { title: "Champion".into(), artist: "NAV & Travis Scott".into(), dur: 174.0, ..Default::default() };
        assert!(score(&feat, &got) > 0.9, "{}", score(&feat, &got));
        // an album named like the song, by someone else, a minute shorter: not it
        let other_album = Track {
            title: "Family Di Favorite".into(),
            artist: "Gurtaj, Babbu, Nav Prince".into(),
            album: "Champion".into(),
            dur: 143.0,
            ..Default::default()
        };
        assert!(score(&Track { dur: 195.0, ..feat.clone() }, &other_album) < 0.4);
        // copies that name the artist in their title are not the song
        let want = Track { title: "Disturbia".into(), artist: "Rihanna".into(), dur: 239.0, ..Default::default() };
        let copy = Track { title: "Disturbia (Original Version By 'Rihanna')".into(), artist: "The Coverband".into(), dur: 236.0, ..Default::default() };
        let real = Track { title: "Disturbia".into(), artist: "Rihanna".into(), dur: 239.0, ..Default::default() };
        assert!(score(&want, &copy) < 0.55, "{}", score(&want, &copy));
        assert!(score(&want, &real) > 0.9);
        let want = Track { title: "Call Me Maybe".into(), artist: "Carly Rae Jepsen".into(), dur: 193.0, ..Default::default() };
        let copy = Track {
            title: "Call Me Maybe (made popular by Carly Rae Jepsen) [vocal version]".into(),
            artist: "Party Tyme".into(),
            dur: 195.0,
            ..Default::default()
        };
        assert!(score(&want, &copy) < 0.55, "{}", score(&want, &copy));
        // a label's official video naming every singer
        let want = Track {
            title: "Bande organisée (feat. SCH, Kofs, JUL, Naps, Soso Maness, Elams, Solda & Houari)".into(),
            artist: "13 Organisé".into(),
            dur: 356.0,
            ..Default::default()
        };
        let video = Track {
            title: "Bande Organisée - SCH / Kofs / Jul / Naps / Soso Maness / Elams / Solda / Houari // Clip Officiel".into(),
            artist: "DORETDEPLATINE".into(),
            dur: 374.0,
            ..Default::default()
        };
        assert!(score(&want, &video) >= 0.6, "{}", score(&want, &video));
        assert_eq!(bare_title("Bande organisée (feat. SCH, Kofs, JUL)"), "Bande organisée");
        assert_eq!(bare_title("Song [with X] (Remix)"), "Song (Remix)");
        assert_eq!(bare_title("Song feat. X"), "Song");
    }

    fn t(key: &str, title: &str, artist: &str, album: &str, dur: f64, explicit: bool) -> Track {
        Track {
            key: key.into(),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            dur,
            explicit,
            yt: Some(key[3..].into()),
            ..Default::default()
        }
    }

    #[test]
    fn explicit_badges() {
        let song = serde_json::json!({ "badges": [{ "musicInlineBadgeRenderer": { "icon": { "iconType": "MUSIC_EXPLICIT_BADGE" },
            "accessibilityData": { "accessibilityData": { "label": "Explicit" } } } }] });
        assert!(explicit_badge(&song));
        let label_only = serde_json::json!({ "subtitleBadges": [{ "musicInlineBadgeRenderer": { "accessibilityData": { "accessibilityData": { "label": "Explicit" } } } }] });
        assert!(explicit_badge(&label_only));
        // another badge (a download mark), or none: clean
        let other = serde_json::json!({ "badges": [{ "musicInlineBadgeRenderer": { "icon": { "iconType": "OFFLINE_PIN" } } }] });
        assert!(!explicit_badge(&other));
        assert!(!explicit_badge(&serde_json::json!({ "title": "Explicit Content" })));
    }

    #[test]
    fn versions_of_a_song() {
        assert_eq!(plain_title("Night Drive (Clean)"), "Night Drive");
        assert_eq!(plain_title("Night Drive [Explicit Version]"), "Night Drive");
        assert_eq!(plain_title("Night Drive (Radio Edit) - Clean"), "Night Drive (Radio Edit)");
        assert_eq!(plain_title("Night Drive (Live)"), "Night Drive (Live)");
        assert_eq!(plain_title("Clean Water"), "Clean Water");
        let e = t("yt:e1", "Night Drive", "The Tin Boats", "Harbour", 201.0, true);
        let c = t("yt:c1", "Night Drive (Clean)", "The Tin Boats", "Harbour (Clean)", 200.0, false);
        let live = t("yt:l1", "Night Drive (Live)", "The Tin Boats", "Harbour Live", 260.0, false);
        let other = t("yt:o1", "Night Drive", "Velvet Ladder", "Roads", 201.0, false);
        let single = t("yt:s1", "Night Drive", "The Tin Boats feat. Marble Foxes", "", 200.5, false);
        assert!(same_song(&e, &c) && same_song(&c, &e));
        assert!(!same_song(&e, &live) && !same_song(&e, &other));
        assert!(same_song(&e, &single));
        // a different album and 5 s apart: not sure enough
        assert!(!same_song(&e, &t("yt:x", "Night Drive", "The Tin Boats", "Greatest Hits", 206.0, false)));

        // a search list keeps the wanted version at the place of the first one; songs with one version stay
        let list = vec![c.clone(), live.clone(), e.clone(), other.clone()];
        let keys = |v: Vec<Track>| v.into_iter().map(|t| t.key).collect::<Vec<_>>();
        assert_eq!(keys(prefer(list.clone(), Some(true))), ["yt:e1", "yt:l1", "yt:o1"]);
        assert_eq!(keys(prefer(list.clone(), Some(false))), ["yt:c1", "yt:l1", "yt:o1"]);
        assert_eq!(keys(prefer(list.clone(), None)), ["yt:c1", "yt:l1", "yt:e1", "yt:o1"]);

        // the other version of a song from its search
        let v = pick_version(&c, list.clone(), true);
        assert_eq!(v.other.map(|t| t.key).as_deref(), Some("yt:e1"));
        assert_eq!(v.itself, Some(false));
        // only one version exists: nothing, the song stays
        let v = pick_version(&live, list.clone(), true);
        assert!(v.other.is_none());
        let v = pick_version(&e, vec![e.clone(), other.clone()], false);
        assert!(v.other.is_none() && v.itself == Some(true));

        // matching an imported song: the version wanted when both are close
        let want = Track { title: "Night Drive".into(), artist: "The Tin Boats".into(), dur: 200.0, ..Default::default() };
        assert_eq!(best_of(&want, list.clone(), Some(false)).unwrap().1.key, "yt:c1");
        assert_eq!(best_of(&want, list.clone(), Some(true)).unwrap().1.key, "yt:e1");
        // the service said explicit: that one when nothing is preferred
        assert_eq!(best_of(&Track { explicit: true, ..want.clone() }, vec![c.clone(), e.clone()], None).unwrap().1.key, "yt:e1");
        // only the clean one exists: it is taken all the same
        assert_eq!(best_of(&want, vec![c.clone(), other.clone()], Some(true)).unwrap().1.key, "yt:c1");
    }

    #[test]
    fn official_clips_only() {
        let song = t("yt:a1", "Night Drive", "The Tin Boats", "Harbour", 200.0, false);
        let clip = t("yt:v1", "The Tin Boats - Night Drive (Official Video)", "The Tin Boats", "", 212.0, false);
        assert!(clip_ok(&song, &clip, "MUSIC_VIDEO_TYPE_OMV"));
        assert!(!clip_ok(&song, &clip, "MUSIC_VIDEO_TYPE_UGC"));
        assert!(!clip_ok(&song, &clip, "MUSIC_VIDEO_TYPE_ATV"));
        let lyric = t("yt:v2", "Night Drive (Lyric Video)", "The Tin Boats", "", 200.0, false);
        assert!(!clip_ok(&song, &lyric, "MUSIC_VIDEO_TYPE_OMV"));
        // longer for its scenes: up to two minutes (its sound will say where the song is in it)
        let scenes = t("yt:v3", "Night Drive (Official Video)", "The Tin Boats", "", 290.0, false);
        assert!(clip_ok(&song, &scenes, "MUSIC_VIDEO_TYPE_OMV"));
        let long = t("yt:v3", "Night Drive (Official Video)", "The Tin Boats", "", 330.0, false);
        assert!(!clip_ok(&song, &long, "MUSIC_VIDEO_TYPE_OMV"));
        let short = t("yt:v3", "Night Drive (Official Video)", "The Tin Boats", "", 170.0, false);
        assert!(!clip_ok(&song, &short, "MUSIC_VIDEO_TYPE_OMV"));
        let other = t("yt:v4", "Morning Walk (Official Video)", "The Tin Boats", "", 200.0, false);
        assert!(!clip_ok(&song, &other, "MUSIC_VIDEO_TYPE_OMV"));
        // what YouTube Music also calls official: the song with its cover, its instrumental
        let audio = t("yt:v5", "Night Drive (Official Audio)", "The Tin Boats", "", 201.0, false);
        assert!(!clip_ok(&song, &audio, "MUSIC_VIDEO_TYPE_OMV"));
        let inst = t("yt:v6", "Night Drive (Official Instrumental)", "The Tin Boats", "", 201.0, false);
        assert!(!clip_ok(&song, &inst, "MUSIC_VIDEO_TYPE_OMV"));
        // unless the song is that version itself
        let live = t("yt:a2", "Night Drive (Live)", "The Tin Boats", "", 200.0, false);
        assert!(clip_ok(&live, &t("yt:v7", "Night Drive (Live) [Official Video]", "The Tin Boats", "", 205.0, false), "MUSIC_VIDEO_TYPE_OMV"));
    }

    /// The real thing, from yt-dlp's release (24 MB): `cargo test -p plume-music folder_build -- --ignored`.
    #[test]
    #[ignore]
    fn folder_build_from_the_release() {
        let dir = std::env::temp_dir().join(format!("plume-ytdlp-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // (this test is alone to use the tools folder: the others never ask where it is)
        unsafe { std::env::set_var("PLUME_TOOLS_DIR", &dir) };
        let sum = ytdlp_zip_sum(YTDLP_ZIP_URL).expect("the release lists the archive's SHA-256");
        assert!(sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit()), "{sum}");
        let start = Instant::now();
        install_folder(YTDLP_ZIP_URL, Some(&sum)).expect("installed");
        println!("installed in {:.1}s", start.elapsed().as_secs_f64());
        assert!(have_ytdlp() && ytdlp().starts_with(ytdlp_dir()), "the folder build is the one used");
        assert_eq!(std::fs::read_to_string(ytdlp_dir().join("plume.sha256")).unwrap(), sum);
        assert!(!dir.join("yt-dlp_win.part").exists() && !dir.join("yt-dlp_win.old").exists());
        let start = Instant::now();
        let out = Command::new(ytdlp()).creation_flags(NO_WINDOW).arg("--version").output().unwrap();
        println!("version {} in {:.2}s", String::from_utf8_lossy(&out.stdout).trim(), start.elapsed().as_secs_f64());
        assert!(out.status.success());
        // an archive that is not the listed one is refused, and what is there stays
        assert!(install_folder(YTDLP_ZIP_URL, Some(&"0".repeat(64))).is_err());
        assert!(have_ytdlp());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remembers_clip_searches() {
        let v = read_clip_memo("dQw4w9WgXcQ 213.0").expect("known").expect("a clip");
        assert_eq!((v.yt.as_deref(), v.dur), (Some("dQw4w9WgXcQ"), 213.0));
        // "no clip" is trusted for a while, then searched again
        assert!(matches!(read_clip_memo(&format!("none {}", unix_now() - 86400)), Some(None)));
        assert!(read_clip_memo(&format!("none {}", unix_now() - (CLIP_NONE_DAYS + 1) * 86400)).is_none());
        assert!(read_clip_memo("").is_none() && read_clip_memo("abc").is_none());
    }

    #[test]
    #[ignore] // network
    fn live_search() {
        let r = search("the weeknd blinding lights").unwrap();
        assert!(r.iter().any(|t| t.title == "Blinding Lights" && t.artist.contains("Weeknd") && t.dur > 150.0), "{r:?}");
        // only a video on YouTube Music
        let hb = find_match(&Track { title: "Hotline Bling".into(), artist: "Drake".into(), dur: 267.0, ..Default::default() }, None).expect("Hotline Bling");
        assert!(hb.yt.is_some() && hb.title == "Hotline Bling" && hb.cover.as_deref().is_some_and(|c| c.contains("mzstatic")), "{hb:?}");
        let m = find_match(&Track { title: "Blinding Lights".into(), artist: "The Weeknd".into(), dur: 200.0, ..Default::default() }, None).unwrap();
        assert_eq!(m.title, "Blinding Lights");
        let r = radio(m.yt.as_deref().unwrap()).unwrap();
        assert!(r.len() >= 10 && r.iter().all(|t| t.yt.is_some() && !t.title.is_empty() && t.dur > 0.0), "{}", r.len());
    }
}
