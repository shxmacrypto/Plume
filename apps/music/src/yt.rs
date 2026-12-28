//! YouTube Music: search (its own web API, fast and rich: title, artists, album, length, cover), the best match for
//! an imported song, and the sound itself through yt-dlp (the AAC stream YouTube already serves, saved as it arrives,
//! so playback starts before the end of the download). yt-dlp and FFmpeg are shared with Plume Web, in
//! %LOCALAPPDATA%\Plume\tools, and downloaded only when first needed.

use crate::{
    audio::Growth,
    direct::{self, Want},
    library::{Track, data_dir},
    net,
};
use plume_update::tools::{self, Fail};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Condvar, LazyLock, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    time::{Duration, Instant},
};

const NO_WINDOW: u32 = 0x0800_0000;
const YTDLP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
const YTDLP_ZIP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_win.zip";
// FFmpeg is pinned, the same in Plume Convert, Cut, Music and Web (they share the tools folder; a test in Plume
// Convert's tools.rs compares the four): FFmpeg 9.1 "essentials" by gyan.dev, at the address of that version, and the
// SHA-256 its publisher states for it. The bytes are checked in memory before anything is written or run. How to move
// to a later version: see apps/convert/src/tools.rs.
const FFMPEG_URL: &str = "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip";
const FFMPEG_SHA256: &str = "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd";
/// Written in the tools folder when ffmpeg.exe and ffprobe.exe came from the pinned archive (an older FFmpeg found
/// there without it is left in place and used).
const FFMPEG_MARK: &str = "ffmpeg.pinned";
/// The FFmpeg archive is not the pinned one (translated in i18n.rs).
const BAD_DOWNLOAD: &str = "The downloaded file is not the expected one, so nothing was installed";
/// yt-dlp is kept only when its release's SHA2-256SUMS was had and matches; otherwise this (translated in i18n.rs).
const YTDLP_UNCHECKED: &str = "yt-dlp could not be checked, so nothing was installed. Try again later.";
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
    release_sum(zip_url, "yt-dlp_win.zip")
}

/// The SHA-256 that the SHA2-256SUMS file next to `url` (same release) lists for `file`.
fn release_sum(url: &str, file: &str) -> Option<String> {
    release_sum_or(url, file).ok().flatten()
}

/// `release_sum`, with Err when the list itself could not be had (no connection: worth trying again).
fn release_sum_or(url: &str, file: &str) -> Result<Option<String>, String> {
    let Some((base, _)) = url.rsplit_once('/') else { return Ok(None) };
    let sums = net::get_tool(&format!("{base}/SHA2-256SUMS"))?;
    let sums = String::from_utf8_lossy(&sums);
    Ok(sums
        .lines()
        .find_map(|l| l.split_once("  ").filter(|(_, f)| f.trim() == file).map(|(h, _)| h.trim().to_lowercase()))
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())))
}

/// The pinned FFmpeg archive and its SHA-256. A test build (`test-hook`) can take a local server's instead, from
/// PLUME_TEST_FFMPEG_URL and PLUME_TEST_FFMPEG_SHA256 (both): never a published build.
fn ffmpeg_source() -> (String, String) {
    #[cfg(feature = "test-hook")]
    if let (Ok(url), Ok(sha256)) = (std::env::var("PLUME_TEST_FFMPEG_URL"), std::env::var("PLUME_TEST_FFMPEG_SHA256")) {
        return (url, sha256);
    }
    (FFMPEG_URL.to_string(), FFMPEG_SHA256.to_string())
}

/// The one-file yt-dlp.exe from `url`, kept only when the release's SHA2-256SUMS lists these very bytes.
#[cfg(test)]
fn install_exe(url: &str, dir: &Path) -> Result<(), String> {
    install_exe_steps(url, dir, &mut |_| {}).map_err(Fail::into_message)
}

fn install_exe_steps(url: &str, dir: &Path, progress: &mut dyn FnMut(f32)) -> Result<(), Fail> {
    let unchecked = || crate::i18n::tr(YTDLP_UNCHECKED).to_string();
    // (one program at a time: Plume Suite, Plume Web and this app share the folder)
    let _lock = tools::lock(dir, "yt-dlp", &mut || {}).map_err(tools::disk)?;
    let want = release_sum_or(url, "yt-dlp.exe").map_err(|_| Fail::Net(unchecked()))?.ok_or_else(|| Fail::Check(unchecked()))?;
    let data = net::get_tool_progress(url, progress).map_err(Fail::Net)?;
    if plume_update::sha256_hex(&data) != want {
        return Err(Fail::Check(unchecked()));
    }
    let _writing = tools::writing();
    let tmp = dir.join("yt-dlp.exe.part");
    if let Err(e) = std::fs::write(&tmp, data).and_then(|_| std::fs::rename(&tmp, dir.join("yt-dlp.exe"))) {
        let _ = std::fs::remove_file(&tmp);
        return Err(tools::disk(e));
    }
    Ok(())
}

/// The pinned FFmpeg: checked in memory, then only the missing programs are taken out (an FFmpeg already there,
/// even an older one, stays and is used).
#[cfg(test)]
fn install_ffmpeg(url: &str, sha256: &str, dir: &Path) -> Result<(), String> {
    install_ffmpeg_steps(url, sha256, dir, &mut |_| {}).map_err(Fail::into_message)
}

fn install_ffmpeg_steps(url: &str, sha256: &str, dir: &Path, progress: &mut dyn FnMut(f32)) -> Result<(), Fail> {
    // one program at a time (Plume Suite, Convert, Cut, Web share the folder): the one that waited finds it there
    let _lock = tools::lock(dir, "ffmpeg", &mut || {}).map_err(tools::disk)?;
    if dir.join("ffmpeg.exe").is_file() {
        return Ok(());
    }
    let data = net::get_tool_progress(url, progress).map_err(Fail::Net)?;
    if !plume_update::sha256_hex(&data).eq_ignore_ascii_case(sha256) {
        return Err(Fail::Check(crate::i18n::tr(BAD_DOWNLOAD).into()));
    }
    let _writing = tools::writing();
    std::fs::create_dir_all(dir).map_err(tools::disk)?;
    let missing: Vec<&str> = ["ffmpeg.exe", "ffprobe.exe"].into_iter().filter(|n| !dir.join(n).is_file()).collect();
    crate::zip::extract_only(&data, dir, &missing).map_err(|e| if e.starts_with("zip") { Fail::Other(e) } else { Fail::Disk(e) })?;
    if !dir.join("ffmpeg.exe").is_file() {
        return Err(Fail::Other("ffmpeg.exe not found in the archive".into()));
    }
    if missing.len() == 2 {
        let _ = std::fs::write(dir.join(FFMPEG_MARK), sha256);
    }
    Ok(())
}

/// Puts the folder build in place, atomically: unpacked beside it, checked with a run, then swapped in by renames,
/// so `have_ytdlp()` never sees half a folder. Fails (to be tried again later) while a run holds the old folder.
fn install_folder(url: &str, sum: Option<&str>, progress: &mut dyn FnMut(f32)) -> Result<(), Fail> {
    // one at a time: the launch's migration and the Install button would share the ".part" folder; and one program
    // at a time (Plume Suite runs `--install-tools` while this app may be open)
    // (the program's lock first, as everywhere: two threads never wait for each other)
    let _lock = tools::lock(&tools_dir(), "yt-dlp", &mut || {}).map_err(tools::disk)?;
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = ytdlp_dir();
    let part = dir.with_extension("part");
    let old = dir.with_extension("old");
    let data = net::get_tool_progress(url, progress).map_err(Fail::Net)?;
    // only what the release lists: no list (it could not be had), or other bytes, and nothing is unpacked
    if !sum.is_some_and(|s| plume_update::sha256_hex(&data) == s) {
        return Err(Fail::Check(crate::i18n::tr(YTDLP_UNCHECKED).into()));
    }
    let _writing = tools::writing();
    let _ = std::fs::remove_dir_all(&part);
    let unpacked = crate::zip::extract_all(&data, &part).map_err(Fail::Disk);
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
    let checked = unpacked.and_then(|()| if runs() { Ok(()) } else { Err(Fail::Other("yt-dlp: the folder build does not run".into())) });
    if let Some(s) = sum.filter(|_| checked.is_ok()) {
        let _ = std::fs::write(part.join("plume.sha256"), s);
    }
    let swapped = checked.and_then(|()| {
        let _ = std::fs::remove_dir_all(&old);
        if dir.exists() {
            std::fs::rename(&dir, &old).map_err(tools::disk)?;
        }
        std::fs::rename(&part, &dir).map_err(|e| {
            let _ = std::fs::rename(&old, &dir);
            tools::disk(e)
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
    fetch_ytdlp(&mut |_| {}).map_err(Fail::into_message)?;
    if with_ffmpeg {
        fetch_ffmpeg(&mut |_| {}).map_err(Fail::into_message)?;
    }
    Ok(())
}

/// yt-dlp when it is missing: the folder build first, the one-file exe if it cannot be had. Blocking.
fn fetch_ytdlp(progress: &mut dyn FnMut(f32)) -> Result<(), Fail> {
    let dir = tools_dir();
    std::fs::create_dir_all(&dir).map_err(tools::disk)?;
    // (one program at a time; the one that waited finds it there)
    let _lock = tools::lock(&dir, "yt-dlp", &mut || {}).map_err(tools::disk)?;
    if !have_ytdlp()
        && let Some(url) = ytdlp_zip_url()
    {
        let sum = ytdlp_zip_sum(&url);
        if let Err(e) = install_folder(&url, sum.as_deref(), progress) {
            crate::clip::log(format!("yt-dlp folder build not installed: {}", e.message()));
        }
    }
    if !have_ytdlp() {
        install_exe_steps(&ytdlp_url(), &dir, progress)?;
    }
    Ok(())
}

/// The pinned FFmpeg when it is missing. Blocking.
fn fetch_ffmpeg(progress: &mut dyn FnMut(f32)) -> Result<(), Fail> {
    if have_ffmpeg() {
        return Ok(());
    }
    let (url, sha256) = ffmpeg_source();
    install_ffmpeg_steps(&url, &sha256, &tools_dir(), progress)
}

/// `plume-music.exe --install-tools [--check] [--hub]`, without a window: yt-dlp (every song from YouTube) and
/// FFmpeg (animated covers, MP3 downloads, songs sent to a phone), fetched when they are missing. Plume Suite runs it
/// right after installing the app; see plume_update::tools for the lines and exit codes.
pub fn command(args: &[String]) -> Option<i32> {
    let ytdlp = |p: &mut dyn FnMut(f32)| fetch_ytdlp(p);
    let ffmpeg = |p: &mut dyn FnMut(f32)| fetch_ffmpeg(p);
    tools::command(
        args,
        &tools_dir(),
        &[
            tools::Tool { name: "yt-dlp", mb: 25, present: &have_ytdlp, fetch: &ytdlp },
            tools::Tool { name: "ffmpeg", mb: 120, present: &have_ffmpeg, fetch: &ffmpeg },
        ],
    )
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
            if fresh || install_folder(&url, sum.as_deref(), &mut |_| {}).is_ok() {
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

/// yt-dlp for a video of YouTube, as the visitor songs are served to when one is known (else it draws its own, and
/// about one in three is refused: see direct.rs).
fn cmd_youtube() -> Command {
    let mut c = cmd();
    if let Some(v) = direct::good_visitor() {
        c.arg("--extractor-args").arg(format!("youtube:visitor_data={v}"));
    }
    c
}

/// yt-dlp's words for a refusal that another run (another visitor) may not meet.
fn refusal(err: &str) -> bool {
    err.contains("403") || err.contains("not a bot")
}
/// Runs of yt-dlp for one file, when YouTube refuses.
const RUNS: usize = 3;

/// Videos of YouTube can be read: yt-dlp is there, or YouTube itself can be asked.
pub fn can_ask() -> bool {
    have_ytdlp() || direct::open()
}
/// This song can be fetched.
pub fn can_fetch(t: &Track) -> bool {
    have_ytdlp() || t.yt.is_some() && direct::open()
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

/// The service this song comes from answers (whatever it says): the network is there. Blocking, a few seconds at most.
pub fn reachable(t: &Track) -> bool {
    let sc = t.yt.is_none() && t.url.is_some();
    #[cfg(any(test, feature = "test-hook"))]
    let sc = sc && std::env::var_os("PLUME_MUSIC_YTM").is_none();
    let url = if sc { "https://soundcloud.com/robots.txt".into() } else { format!("{}/generate_204", api()) };
    net::request("GET", &url, &[], None).is_ok()
}

pub fn innertube(endpoint: &str, body: Value) -> Result<Value, String> {
    innertube_as(json!({ "clientName": "WEB_REMIX", "clientVersion": CLIENT_VERSION, "hl": "en", "gl": "US" }), endpoint, body)
}

/// The same answers as a phone gets them (timed lyrics are only there).
pub fn innertube_mobile(endpoint: &str, body: Value) -> Result<Value, String> {
    innertube_as(json!({ "clientName": "ANDROID_MUSIC", "clientVersion": "7.21.50", "hl": "en", "gl": "US" }), endpoint, body)
}

/// The same, as the visitor of an earlier answer (YouTube Music gives the rest of a long list only to it).
pub fn innertube_visitor(endpoint: &str, body: Value, visitor: Option<&str>) -> Result<Value, String> {
    let mut client = json!({ "clientName": "WEB_REMIX", "clientVersion": CLIENT_VERSION, "hl": "en", "gl": "US" });
    if let Some(v) = visitor {
        client["visitorData"] = json!(v);
    }
    innertube_as(client, endpoint, body)
}

thread_local! {
    static PATIENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Until when the patient threads hold back (YouTube Music said "too many requests").
static CALM_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

/// From now on this thread (an import's, which asks for hundreds of songs) waits and asks again when YouTube Music
/// says "too many requests" or is busy, and holds back as long as the other patient threads (2, 4, 8, 16, 30 s).
/// The person's own searches stay as they were: an answer at once, even a refusal.
pub fn be_patient() {
    PATIENT.with(|p| p.set(true));
}

fn innertube_as(client: Value, endpoint: &str, body: Value) -> Result<Value, String> {
    let mut b = body;
    b["context"] = json!({ "client": client });
    let url = format!("{}/youtubei/v1/{endpoint}?prettyPrint=false", api());
    let patient = PATIENT.with(|p| p.get());
    let mut tries = 0;
    let (status, data) = loop {
        if patient {
            let until = *CALM_UNTIL.lock().unwrap();
            if let Some(w) = until.and_then(|u| u.checked_duration_since(Instant::now())) {
                std::thread::sleep(w);
            }
        }
        let (status, data) = net::request(
            "POST",
            &url,
            &["Content-Type: application/json", "Origin: https://music.youtube.com", "Referer: https://music.youtube.com/"],
            Some(b.to_string().as_bytes()),
        )?;
        if patient && matches!(status, 429 | 503) && tries < 5 {
            let wait = Duration::from_secs([2, 4, 8, 16, 30][tries]);
            tries += 1;
            let mut c = CALM_UNTIL.lock().unwrap();
            let until = Instant::now() + wait;
            if c.is_none_or(|u| u < until) {
                *c = Some(until);
            }
            continue;
        }
        break (status, data);
    };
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
            let mut pages = Vec::new();
            for run in &runs {
                let text = run["text"].as_str().unwrap_or("");
                let kind = run
                    .pointer("/navigationEndpoint/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")
                    .and_then(|k| k.as_str())
                    .unwrap_or("");
                match kind {
                    "MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL" => {
                        artists.push(text.to_string());
                        let id = run.pointer("/navigationEndpoint/browseEndpoint/browseId").and_then(|b| b.as_str()).unwrap_or("");
                        pages.push((text.to_string(), id.to_string()));
                    }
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
            // (who is who: the artists' pages, for their links)
            crate::artist::learn(&format!("yt:{id}"), pages);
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
        // (found on `out` itself: a lower-cased copy can be longer or shorter in bytes)
        if let Some((i, _)) = crate::nocase::find(&out, cut) {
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
    ask_match(want, explicit).ok().flatten()
}

/// The same, and whether YouTube Music really was asked: an error is not "nothing close".
pub fn ask_match(want: &Track, explicit: Option<bool>) -> Result<Option<Track>, String> {
    ask_match_with(want, explicit, &search, &search_videos)
}

type Search<'a> = &'a dyn Fn(&str) -> Result<Vec<Track>, String>;

fn ask_match_with(want: &Track, explicit: Option<bool>, search: Search, search_videos: Search) -> Result<Option<Track>, String> {
    let q = format!("{} {}", want.artist.split(',').next().unwrap_or(""), bare_title(&want.title));
    let songs = search(q.trim()).map(|r| best_of(want, r, explicit).filter(|(s, _)| *s >= 0.55));
    if let Ok(Some((_, t))) = songs {
        return Ok(Some(t));
    }
    let Some((_, mut t)) = best_of(want, search_videos(q.trim())?, None).filter(|(s, _)| *s >= 0.6) else { return songs.map(|_| None) };
    // a video: the names of the song, and a square cover (the service's, or Apple's)
    t.title = want.title.clone();
    t.artist = want.artist.clone();
    t.album = want.album.clone();
    t.cover = want.cover.clone().or_else(|| itunes_cover(want)).or(t.cover);
    Ok(Some(t))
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
/// with its cover, its lyric video, its instrumental…; pages that repost songs add "paroles", "lyrics", "8D"…).
const CLIP_JUNK: [&str; 55] = [
    "lyric",
    "lyrics",
    "lyrical",
    "visualizer",
    "visualiser",
    "audio",
    "letra",
    "letras",
    "paroles",
    "parole",
    "testo",
    "lyricvideo",
    "karaoke",
    "fan",
    "fanmade",
    "instrumental",
    "remix",
    "live",
    "concert",
    "performance",
    "cover",
    "acoustic",
    "teaser",
    "trailer",
    "extrait",
    "snippet",
    "preview",
    "sped",
    "speed",
    "slowed",
    "reverb",
    "nightcore",
    "reaction",
    "8d",
    "hour",
    "hours",
    "heure",
    "loop",
    "traduction",
    "traducida",
    "subtitulado",
    "legendado",
    "vostfr",
    "amv",
    "shorts",
    // (a track of an album put on YouTube with its cover: "Song // [05] Album …")
    "album",
    "tracklist",
    // (what an artist's channel posts around a song: "Rich Flex Her Loss Recap", "The making of …")
    "recap",
    "making",
    "behind",
    "interview",
    "documentary",
    "vlog",
    "bts",
    "episode",
];

/// Words of a real YouTube title that say it is the clip itself.
const CLIP_SAYS_CLIP: [&str; 4] = ["clip", "mv", "video", "videoclip"];

/// Lowercase, without accents, words of letters and digits only: "Clip Vidéo" and "CLIP VIDEO" read the same.
pub fn fold_words(s: &str) -> Vec<String> {
    let fold = |c: char| match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ý' | 'ÿ' => 'y',
        c => c,
    };
    s.to_lowercase().chars().map(fold).collect::<String>().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// A word of the title says it is something else than the clip (a word of the song's own title or artist does not).
fn clip_junk(title: &str, song: &Track) -> bool {
    let mine: Vec<String> = fold_words(&format!("{} {}", song.title, song.artist));
    fold_words(title).iter().any(|w| CLIP_JUNK.contains(&w.as_str()) && !mine.contains(w))
}

/// What YouTube Music calls an official music video, and what it calls anybody's upload.
const OMV: &str = "MUSIC_VIDEO_TYPE_OMV";
const UGC: &str = "MUSIC_VIDEO_TYPE_UGC";

/// The channel bears exactly the name of one of the song's artists ("JuicemanSF", "Angèle Officiel", "DamsoVEVO"),
/// not merely a name that holds it ("JuicemanSF Fans"): what an artist's own plain channel looks like.
fn named_like_artist(channel: &str, song: &Track) -> bool {
    const TAILS: [&str; 6] = ["vevo", "official", "officiel", "tv", "music", "musique"];
    let mut words = fold_words(channel);
    while words.len() > 1 && words.last().is_some_and(|w| TAILS.contains(&w.as_str())) {
        words.pop();
    }
    let whole = words.concat();
    // ("DamsoVEVO": the tail glued to the name)
    let bare = TAILS.iter().find_map(|t| whole.strip_suffix(t).filter(|s| s.chars().count() >= 3)).unwrap_or(&whole).to_string();
    song.artist.split([',', '&']).map(|a| fold_words(a).concat()).any(|a| a.chars().count() >= 3 && (a == whole || a == bare))
}

/// Can this video be the clip of the song, by what YouTube Music lists: official ("OMV"), or a plain upload ("UGC")
/// on a channel that bears exactly the artist's name (artists without an official channel post their clips there:
/// YouTube Music lists them like anybody's upload) or whose title says it is the official video (a label's or a
/// director's channel: `judge_clips` then wants YouTube to have verified it); the same song, not a lyric video, close
/// length (an official clip may be up to three minutes longer, for its scenes: its sound then has to say where the
/// song is in it, see `clip_sync`; a plain upload gets less room). Its real title and channel are judged afterwards
/// (`clip_verdict`).
pub fn clip_ok(song: &Track, v: &Track, kind: &str) -> bool {
    let listed = kind == OMV || (kind == UGC && (named_like_artist(&v.artist, song) || says_official_video(&v.title)));
    if !listed || clip_junk(&v.title, song) {
        return false;
    }
    let longer = if kind == OMV { 180.0 } else { 45.0 };
    if song.dur > 0.0 && v.dur > 0.0 && (song.dur - v.dur > 20.0 || v.dur - song.dur > longer) {
        return false;
    }
    let plain = Track { title: plain_title(&song.title), dur: 0.0, ..song.clone() };
    score(&plain, &Track { dur: 0.0, ..v.clone() }) >= 0.6
}

/// The clip chosen for a song. `own`: it is on the artist's own channel (only then may a clip of the song's very length
/// play from its start when its sound is another mix and cannot say where the song is in it).
#[derive(Clone, Debug, Default)]
pub struct ClipPick {
    pub v: Track,
    pub own: bool,
}

/// A video YouTube Music lists, its kind, and the artist pages its byline links to.
struct ClipCandidate {
    v: Track,
    kind: String,
    artists: Vec<String>,
}

/// The artist pages (channel ids) a byline links to.
fn artist_pages(runs: &Value) -> Vec<String> {
    const PAGE: &str = "/navigationEndpoint/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType";
    runs.as_array()
        .into_iter()
        .flatten()
        .filter(|r| r.pointer(PAGE).and_then(|p| p.as_str()) == Some("MUSIC_PAGE_TYPE_ARTIST"))
        .filter_map(|r| r.pointer("/navigationEndpoint/browseEndpoint/browseId").and_then(|b| b.as_str()).map(String::from))
        .collect()
}

/// YouTube Music's search of videos, with the artist pages of each (the search of songs does not keep them).
fn clip_search(q: &str) -> Result<Vec<ClipCandidate>, String> {
    let v = innertube("search", json!({ "query": q, "params": VIDEOS }))?;
    let mut out = Vec::new();
    let sections = v
        .pointer("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(|s| s.as_array())
        .cloned()
        .unwrap_or_default();
    for s in sections {
        for it in s.pointer("/musicShelfRenderer/contents").and_then(|c| c.as_array()).into_iter().flatten() {
            let r = &it["musicResponsiveListItemRenderer"];
            let Some(id) = r.pointer("/playlistItemData/videoId").and_then(|x| x.as_str()) else { continue };
            let col = |i: usize| r.pointer(&format!("/flexColumns/{i}/musicResponsiveListItemFlexColumnRenderer/text")).cloned().unwrap_or(Value::Null);
            let by = col(1);
            let runs = by["runs"].as_array().cloned().unwrap_or_default();
            let names: Vec<&str> =
                runs.iter().filter(|x| x.pointer("/navigationEndpoint/browseEndpoint").is_some()).filter_map(|x| x["text"].as_str()).collect();
            let dur = runs.iter().filter_map(|x| x["text"].as_str()).filter(|t| t.contains(':')).find_map(parse_clock).unwrap_or(0.0);
            let artist = if names.is_empty() { runs.first().and_then(|x| x["text"].as_str()).unwrap_or("").to_string() } else { names.join(", ") };
            out.push(ClipCandidate {
                v: Track { key: format!("yt:{id}"), title: runs_text(&col(0)), artist, dur, yt: Some(id.to_string()), ..Default::default() },
                kind: video_type(r),
                artists: artist_pages(&by["runs"]),
            });
        }
    }
    Ok(out)
}

/// What YouTube itself shows of a video (YouTube Music cleans the titles: "Song (Lyrics)" becomes "Song"): its
/// real title and its channel. None: YouTube will not say (a video that cannot be embedded): not taken.
fn clip_real(v: &Track) -> Result<Option<(String, String)>, String> {
    #[cfg(any(test, feature = "test-hook"))]
    if std::env::var_os("PLUME_MUSIC_YTM").is_some() {
        // (a fake YouTube Music in the tests: what it lists is the whole truth)
        return Ok(Some((v.title.clone(), v.artist.clone())));
    }
    let id = v.yt.as_deref().unwrap_or("");
    let url = format!("https://www.youtube.com/oembed?format=json&url=https%3A%2F%2Fwww.youtube.com%2Fwatch%3Fv%3D{}", net::enc(id));
    match net::request("GET", &url, &["Accept: application/json"], None)? {
        (200, b) => {
            let j: Value = serde_json::from_slice(&b).map_err(|e| e.to_string())?;
            // the channel: its name and its handle ("DigitalTV", "@laylowxsirkloTV": the handle says whose it is)
            let handle = j["author_url"].as_str().and_then(|u| u.rsplit_once('@')).map(|(_, h)| h).unwrap_or("");
            Ok(Some((j["title"].as_str().unwrap_or("").to_string(), format!("{} {handle}", j["author_name"].as_str().unwrap_or("")))))
        }
        (s, _) if s >= 500 => Err(format!("YouTube: HTTP {s}")),
        _ => Ok(None),
    }
}

/// Is a channel the artist's own: its name (or handle) holds the artist's ("DamsoVEVO", "JuL", "Angèle").
fn own_channel(channel: &str, song: &Track) -> bool {
    let ch = fold_words(channel).concat();
    song.artist.split([',', '&']).map(|a| fold_words(a).concat()).any(|a| a.chars().count() >= 3 && ch.contains(&a))
}

/// Two spellings of one word of a title: the same, or a long word and the same word with one or two letters more at
/// its end ("Breakin" / "Breaking", "Drankin" / "Dranking").
fn same_word(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    a == b || (short.chars().count() >= 5 && long.starts_with(short) && long.chars().count() - short.chars().count() <= 2)
}

/// The real title says "official video" (or clip): what a label or a director writes on the clip it posts.
fn says_official_video(title: &str) -> bool {
    let w = fold_words(title);
    let has = |x: &str| w.iter().any(|y| y == x);
    (has("official") || has("officiel") || has("oficial")) && CLIP_SAYS_CLIP.iter().any(|c| has(c))
}

/// One of the song's artists is named in the title, whole.
fn names_an_artist(title: &str, song: &Track) -> bool {
    let have = fold_words(title);
    song.artist.split([',', '&']).any(|a| {
        let a = fold_words(a);
        !a.is_empty() && a.iter().all(|w| have.contains(w))
    })
}

/// YouTube marks the channel of this video as verified (the tick of big channels: labels, directors, media; or the
/// note of an official artist channel). Err: YouTube could not be asked.
fn channel_verified(v: &Track) -> Result<bool, String> {
    #[cfg(any(test, feature = "test-hook"))]
    if std::env::var_os("PLUME_MUSIC_YTM").is_some() {
        // (a fake YouTube Music in the tests: it has no such mark)
        return Ok(false);
    }
    let body = json!({ "videoId": v.yt.as_deref().unwrap_or(""), "context": { "client": { "clientName": "WEB", "clientVersion": "2.20241023.01.00", "hl": "en", "gl": "US" } } });
    let (status, data) = net::request(
        "POST",
        "https://www.youtube.com/youtubei/v1/next?prettyPrint=false",
        &["Content-Type: application/json", "Origin: https://www.youtube.com"],
        Some(body.to_string().as_bytes()),
    )?;
    if status != 200 {
        return Err(format!("YouTube: HTTP {status}"));
    }
    let v: Value = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    Ok(verified_in(&v))
}

/// The owner of the video in YouTube's answer carries a "verified" badge.
fn verified_in(v: &Value) -> bool {
    match v {
        Value::Object(o) => {
            if let Some(owner) = o.get("videoOwnerRenderer") {
                return owner["badges"].as_array().is_some_and(|b| {
                    b.iter()
                        .any(|x| x.pointer("/metadataBadgeRenderer/style").and_then(|s| s.as_str()).is_some_and(|s| s.starts_with("BADGE_STYLE_TYPE_VERIFIED")))
                });
            }
            o.values().any(verified_in)
        }
        Value::Array(a) => a.iter().any(verified_in),
        _ => false,
    }
}

/// The verdict on a video once its real title and channel are known: Some((own channel, says it is the clip)).
/// Refused: a title that says lyrics, audio, live… (reposts with the words of the song), or that is not the song's,
/// a video on someone else's channel whose title does not say it is the clip, or a bare title on the artist's channel
/// without the artist's name (what artists' channels call their song with its cover).
fn clip_verdict(song: &Track, title: &str, channel: &str) -> Option<(bool, bool)> {
    if clip_junk(title, song) {
        return None;
    }
    let have = fold_words(title);
    let want = fold_words(&bare_title(&plain_title(&song.title)));
    if want.is_empty() || (want.iter().filter(|w| have.iter().any(|h| same_word(w, h))).count() as f64) < want.len() as f64 * 0.75 {
        return None;
    }
    let own = own_channel(channel, song);
    let says = have.iter().any(|w| CLIP_SAYS_CLIP.contains(&w.as_str())) || (have.contains(&"official".to_string()) && !have.contains(&"audio".to_string()));
    let named = song.artist.split([',', '&']).any(|a| {
        let a = fold_words(a);
        !a.is_empty() && a.iter().all(|w| have.contains(w))
    });
    (says || (own && named)).then_some((own, says))
}

/// The official music video of a song, if there is one: among the videos YouTube Music lists for it ("video" side of
/// the song, then its search of videos; a second search that asks for the "official video" when the first gave
/// nothing, since what YouTube Music lists first changes from one day to the next), one that can be the clip
/// (`clip_ok`), by the song's own artist, whose real title and channel on YouTube agree. When in doubt, none: a
/// wrong clip is worse than the cover.
/// Err: the search could not be made (nothing to remember).
pub fn find_clip(t: &Track) -> Result<Option<ClipPick>, String> {
    let mut artists: Vec<String> = Vec::new();
    let mut found: Vec<ClipCandidate> = Vec::new();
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
            let pages = artist_pages(&r["longBylineText"]["runs"]);
            if vid == id {
                // the song itself says who its artists are
                artists = pages.clone();
            }
            found.push(ClipCandidate {
                v: Track {
                    key: format!("yt:{vid}"),
                    title: runs_text(&r["title"]),
                    artist: r["longBylineText"]["runs"].as_array().and_then(|a| a.first()).and_then(|x| x["text"].as_str()).unwrap_or("").to_string(),
                    dur: parse_clock(&runs_text(&r["lengthText"])).unwrap_or(0.0),
                    yt: Some(vid.to_string()),
                    ..Default::default()
                },
                kind: video_type(r),
                artists: pages,
            });
        }
    }
    let q = format!("{} {}", t.artist.split(',').next().unwrap_or(""), bare_title(&plain_title(&t.title)));
    match clip_search(q.trim()) {
        Ok(f) => found.extend(f.into_iter().take(6)),
        Err(e) => {
            crate::clip::log(format!("clip: video search {q:?} failed: {e}"));
            return Err(e);
        }
    }
    let seen: Vec<String> = found.iter().map(|c| c.v.key.clone()).collect();
    if let Some(pick) = judge_clips(t, &artists, &found, false)? {
        return Ok(Some(pick));
    }
    // nothing: asked again in the words a clip's title uses (a failed second search is no reason to forget the first)
    let again = format!("{} official video", q.trim());
    let more: Vec<ClipCandidate> = match clip_search(&again) {
        Ok(f) => f.into_iter().take(8).filter(|c| !seen.contains(&c.v.key)).collect(),
        Err(e) => {
            crate::clip::log(format!("clip: video search {again:?} failed: {e}"));
            Vec::new()
        }
    };
    if more.is_empty() {
        return Ok(None);
    }
    crate::clip::log(format!("clip: asked again as {again:?}"));
    // (this search brings more of what is around a song: only a title that says it is the clip is taken)
    judge_clips(t, &artists, &more, true)
}

/// The clip among these videos, if one of them is it. `artists`: the artist pages of the song itself, when known.
/// `said`: only a video whose real title says it is the clip (not a bare "Artist - Title" on the artist's channel).
fn judge_clips(t: &Track, artists: &[String], found: &[ClipCandidate], said: bool) -> Result<Option<ClipPick>, String> {
    // by the song's own artist: the same artist page when both are known (a page that reposts songs links to itself),
    // or the very same name (YouTube Music sometimes has two pages for one artist), or an artist the song's title
    // features (its clip is often on that artist's channel)
    let main = t.artist.split([',', '&']).next().unwrap_or("").trim();
    let main_name = fold_words(main).concat();
    let featured: Vec<String> = {
        let low = t.title.to_lowercase();
        ["feat.", "ft.", "featuring"]
            .iter()
            .filter_map(|k| low.find(k).map(|i| &low[i + k.len()..]))
            .flat_map(|rest| rest.split([',', '&', ')', ']']).map(|n| fold_words(n.trim_start_matches(" and ")).concat()).collect::<Vec<_>>())
            .filter(|n| n.chars().count() >= 4)
            .collect()
    };
    let by_artist = |c: &ClipCandidate| {
        let name = fold_words(&c.v.artist).concat();
        let feat = name.chars().count() >= 4 && featured.iter().any(|f| f.contains(&name) || name.contains(f.as_str()));
        if c.kind == UGC {
            // a plain upload: on a channel that bears exactly the name of one of the song's artists, or one that says
            // it is the official video and names the artist (a label's, a director's: its channel is checked below)
            named_like_artist(&c.v.artist, t) || (says_official_video(&c.v.title) && names_an_artist(&c.v.title, t))
        } else if !artists.is_empty() && !c.artists.is_empty() {
            c.artists.iter().any(|a| artists.contains(a))
                || feat
                || (main_name.chars().count() >= 3 && fold_words(c.v.artist.split([',', '&']).next().unwrap_or("")).concat() == main_name)
        } else {
            (!main.is_empty() && name.contains(&main_name)) || feat
        }
    };
    let mut ok: Vec<(f64, &ClipCandidate)> = Vec::new();
    for c in found {
        let (listed, theirs) = (clip_ok(t, &c.v, &c.kind), by_artist(c));
        let fine = listed && theirs;
        crate::clip::log(format!(
            "clip: candidate {} {} {:?} by {:?} {:.0}s (song {:.0}s) ok={fine} (the song's: {listed}, the artist's: {theirs})",
            c.v.key, c.kind, c.v.title, c.v.artist, c.v.dur, t.dur
        ));
        if fine && !ok.iter().any(|(_, o)| o.v.key == c.v.key) {
            ok.push((score(t, &c.v), c));
        }
    }
    // what YouTube Music calls official first, then the plain uploads; the closest to the song in each
    ok.sort_by(|a, b| (b.1.kind == OMV).cmp(&(a.1.kind == OMV)).then(b.0.total_cmp(&a.0)));
    // the best told: one whose title says it is the clip, else a plain "Artist - Title" on the artist's channel
    let mut plain: Option<ClipPick> = None;
    for (_, c) in ok.into_iter().take(4) {
        let Some((title, channel)) = clip_real(&c.v)? else {
            crate::clip::log(format!("clip: {} not described by YouTube: not taken", c.v.key));
            continue;
        };
        let verdict = clip_verdict(t, &title, &channel);
        crate::clip::log(format!("clip: {} is {title:?} on {channel:?}: {verdict:?}", c.v.key));
        if c.kind == UGC {
            // a plain upload is taken on the artist's own channel (by YouTube's own word), or, on someone else's, when
            // its real title says it is the official video, names the artist, and YouTube has verified that channel
            let own = matches!(verdict, Some((true, _)));
            let trusted = !own && matches!(verdict, Some((false, true))) && says_official_video(&title) && names_an_artist(&title, t) && {
                let verified = channel_verified(&c.v)?;
                crate::clip::log(format!("clip: {} on a channel YouTube has verified: {verified}", c.v.key));
                verified
            };
            if !(own || trusted) {
                continue;
            }
        }
        match verdict {
            Some((own, true)) => return Ok(Some(ClipPick { v: c.v.clone(), own })),
            Some((own, false)) if plain.is_none() && !said => plain = Some(ClipPick { v: c.v.clone(), own }),
            _ => {}
        }
    }
    Ok(plain)
}

/// Where the search of a song's clip is remembered (see `read_clip_memo`), next to its sound in the cache (it goes
/// with it). Songs that are only files of the person's are searched each time.
fn clip_memo(t: &Track) -> Option<PathBuf> {
    cache_name(t).map(|n| cache_dir().join(format!("{n}.clip.id")))
}

/// Songs without a clip are searched again after this long (one may come out, and what YouTube Music lists for a
/// song changes from one day to the next: 30 days until 1.6.0 kept many songs without their clip).
const CLIP_NONE_DAYS: u64 = 3;

/// The mark of what the clip files say now: memos and offsets written before it (1.5.0 trusted any "official" video
/// YouTube Music listed, lyric videos and reposts included) are not trusted, the song is looked at again.
const CLIP_MARK: &str = "c2";

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// What the memo says ("c2 <clip id> <seconds> <own channel 0|1>", or "c2 none <when>"): Some(Some(clip)), Some(None)
/// for "no clip", None when there is nothing (usable) in it.
fn read_clip_memo(s: &str) -> Option<Option<ClipPick>> {
    let mut p = s.split_whitespace();
    if p.next()? != CLIP_MARK {
        return None;
    }
    match (p.next()?, p.next()?.parse::<f64>().ok()?) {
        ("none", at) => (unix_now().saturating_sub(at as u64) < CLIP_NONE_DAYS * 86400).then_some(None),
        (id, dur) => {
            let own = p.next() == Some("1");
            Some(Some(ClipPick { v: Track { key: format!("yt:{id}"), yt: Some(id.to_string()), dur, ..Default::default() }, own }))
        }
    }
}

/// Every clip file of a song (memo, offsets, pictures) written by an older version: they may hold a wrong clip.
fn forget_old_clips(t: &Track) {
    let Some(name) = cache_name(t) else { return };
    let head = format!("{name}.clip.");
    for e in std::fs::read_dir(cache_dir()).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(&head) {
            // (one still open, being played, stays: it goes with the song later)
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// The official clip of a song: remembered from an earlier search (that search takes a second or so), else searched.
pub fn clip_of(t: &Track) -> Result<Option<ClipPick>, String> {
    let memo = clip_memo(t);
    let text = memo.as_ref().and_then(|p| std::fs::read_to_string(p).ok());
    if let Some(known) = text.as_deref().and_then(read_clip_memo) {
        crate::clip::log(format!("clip: remembered {:?}", known.as_ref().and_then(|c| c.v.yt.as_deref())));
        return Ok(known);
    }
    if text.is_some_and(|s| !s.starts_with(CLIP_MARK)) {
        crate::clip::log("clip: an older choice, looked at again");
        forget_old_clips(t);
    }
    let pick = find_clip(t)?;
    if let Some(p) = memo {
        let _ = std::fs::create_dir_all(cache_dir());
        let line = match &pick {
            Some(c) => format!("{CLIP_MARK} {} {:.1} {}", c.v.yt.as_deref().unwrap_or(""), c.v.dur, c.own as u8),
            None => format!("{CLIP_MARK} none {}", unix_now()),
        };
        let _ = std::fs::write(p, line);
    }
    Ok(pick)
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

/// Where the song is in its clip all along: from each song time on (seconds), how far ahead of the song the clip plays.
pub type ClipMap = Vec<(f64, f64)>;

/// The music video of the song `t` at `height`, found and fetched (see `fetch_clip`), or from the cache.
/// Blocking: call it on a thread.
pub fn clip_for(t: &Track, height: u32) -> Result<Option<(PathBuf, ClipMap)>, String> {
    let _turn = ClipTurn::take(&t.key);
    let Some(pick) = clip_of(t)? else { return Ok(None) };
    let r = fetch_clip(t, &pick, height);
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

/// The offsets as kept in the cache: "c2 <clip id> none", or "c2 <clip id> <from>:<offset> …".
fn write_map(id: &str, map: Option<&ClipMap>) -> String {
    match map {
        None => format!("{CLIP_MARK} {id} none"),
        Some(m) => format!("{CLIP_MARK} {id} {}", m.iter().map(|(t, o)| format!("{t:.2}:{o:.4}")).collect::<Vec<_>>().join(" ")),
    }
}

/// What such a line says of the clip `id`: Some(None) when it was found not to follow the song (not fetched and
/// compared again at each play), None when nothing (trusted) is known.
fn read_map(s: &str, id: &str) -> Option<Option<ClipMap>> {
    let mut p = s.split_whitespace();
    if p.next() != Some(CLIP_MARK) || p.next() != Some(id) {
        return None;
    }
    let rest: Vec<&str> = p.collect();
    if rest == ["none"] {
        return Some(None);
    }
    let map: Option<ClipMap> = rest.iter().map(|x| x.split_once(':').and_then(|(t, o)| Some((t.parse().ok()?, o.parse().ok()?)))).collect();
    map.filter(|m| !m.is_empty()).map(Some)
}

/// The clip a ".clip.sync" line is about, and how far ahead of the song it plays, when that is the same all along
/// (within a quarter second). None for a clip found not to follow the song, one whose scenes move the song in it, or a
/// line of an older version.
pub fn placed_clip(s: &str) -> Option<(String, f64)> {
    let id = s.split_whitespace().nth(1).filter(|id| crate::community::yt_id_ok(id))?;
    let map = read_map(s, id)??;
    let first = map.first()?.1;
    map.iter().all(|(_, o)| (o - first).abs() <= 0.25).then(|| (id.to_string(), first))
}

fn known_sync(t: &Track, id: &str) -> Option<Option<ClipMap>> {
    read_map(&std::fs::read_to_string(cache_dir().join(format!("{}.clip.sync", clip_name(t, id)))).ok()?, id)
}

/// Where the song is in its clip `pick`, kept in the cache next to it. Found by comparing their sounds. When the clip's
/// sound is another mix (nothing to compare), it is only played from its start if it is on the artist's own channel and
/// has the song's very length: anything else could be off all along. None: it cannot be played in time.
fn clip_sync(t: &Track, pick: &ClipPick) -> Option<ClipMap> {
    let v = &pick.v;
    let id = v.yt.as_deref().unwrap_or("");
    if let Some(known) = known_sync(t, id) {
        return known;
    }
    let path = cache_dir().join(format!("{}.clip.sync", clip_name(t, id)));
    let same_length = t.dur > 0.0 && v.dur > 0.0 && (v.dur - t.dur).abs() <= 3.0;
    let start = Instant::now();
    let found = clip_offset(t, id);
    crate::clip::log(format!("clip: where the song is in the clip ({:.0}s, song {:.0}s): {found:?} in {:.1}s", v.dur, t.dur, start.elapsed().as_secs_f64()));
    let map = match found {
        Ok(Some(m)) => Some(m),
        // (not saved: the song may still be downloading, or the network down)
        Err(_) => return (pick.own && same_length).then(|| vec![(0.0, 0.0)]),
        Ok(None) => (pick.own && same_length).then(|| vec![(0.0, 0.0)]),
    };
    let _ = std::fs::write(&path, write_map(id, map.as_ref()));
    map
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
fn clip_offset(t: &Track, clip_id: &str) -> Result<Option<ClipMap>, String> {
    // the clip's sound is fetched while the song's own is still on its way (the clip is looked for as soon as the
    // song is asked): compared once both are there
    let name = clip_name(t, clip_id);
    let sound = cache_dir().join(format!("{name}.clip.sound.m4a"));
    let marker = cache_dir().join(format!("{name}.clip.sound.downloading"));
    let _ = std::fs::create_dir_all(cache_dir());
    let _ = std::fs::write(&marker, b"");
    let ok = to_file(clip_id, Want::Sound, &sound).is_ok();
    crate::clip::log(format!("clip: its sound fetched ({ok})"));
    let r = if !ok {
        Err("its sound could not be fetched".into())
    } else {
        song_file(t).and_then(|song| crate::align::mono(&song).and_then(|a| Ok(crate::align::offsets(&a, &crate::align::mono(&sound)?))))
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

/// The sound or the picture of a video whole into `file`: from YouTube itself, else by yt-dlp. Blocking.
pub fn to_file(id: &str, want: Want, file: &Path) -> Result<(), String> {
    if let Ok(first) = direct::find(id, want) {
        let (stop, opened) = Default::default();
        let len = first.len;
        match download_direct(first, file, &stop, &opened, &mut |cur, at| another(id, want, cur, at)) {
            Ok(()) => return Ok(()),
            Err(e) => crate::clip::log(format!("direct download of {id} ({want:?}, {len:?} bytes): {e}")),
        }
        let _ = std::fs::remove_file(file);
    }
    if !have_ytdlp() {
        return Err("yt-dlp missing".into());
    }
    let format: Vec<String> = match want {
        Want::Sound => vec!["-f".into(), "140/bestaudio[ext=m4a]".into()],
        Want::Picture(h) => clip_format(h).into(),
    };
    let mut last = String::new();
    for run in 0..RUNS {
        // (refused once as the visitor known: yt-dlp draws its own)
        let mut c = if run == 0 { cmd_youtube() } else { cmd() };
        let out = c
            .args(&format)
            .args(["--no-part", "--no-mtime", "--force-overwrites", "--fixup", "never", "-o"])
            .arg(file)
            .arg("--")
            .arg(format!("https://www.youtube.com/watch?v={id}"))
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() && file.is_file() {
            return Ok(());
        }
        let err = String::from_utf8_lossy(&out.stderr);
        last = err.lines().rev().find(|l| l.contains("ERROR")).unwrap_or("yt-dlp failed").chars().take(200).collect();
        if !refusal(&err) {
            break;
        }
    }
    let _ = std::fs::remove_file(file);
    Err(last)
}

/// Fetches the music video `pick` of the song `t` (picture only, H.264 when there is one, at most `height` lines) into
/// the cache, as a plain MP4, with where the song is in it. None: it cannot be played in time with the song.
/// Blocking: call it on a thread.
pub fn fetch_clip(t: &Track, pick: &ClipPick, height: u32) -> Result<Option<(PathBuf, ClipMap)>, String> {
    let clip_id = pick.v.yt.as_deref().unwrap_or("");
    let h = height.clamp(144, 2160);
    let file = clip_path(t, clip_id, h);
    match known_sync(t, clip_id) {
        Some(None) => return Ok(None),
        Some(Some(m)) => {
            clip_video(clip_id, h, &file)?;
            return Ok(Some((file, m)));
        }
        None => {}
    }
    // the clip's sound is compared with the song's while its picture downloads: each is a yt-dlp run of several
    // seconds (mostly its start-up), so side by side rather than one after the other
    let sync = std::thread::spawn({
        let (t, pick) = (t.clone(), pick.clone());
        move || clip_sync(&t, &pick)
    });
    let got = clip_video(clip_id, h, &file);
    let map = sync.join().unwrap_or(None);
    match (got, map) {
        (Ok(()), Some(m)) => Ok(Some((file, m))),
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
    std::fs::create_dir_all(cache_dir()).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(file);
    let _ = std::fs::write(&marker, b"");
    let start = Instant::now();
    let got = to_file(clip_id, Want::Picture(h), file);
    let ok = got.is_ok() && file.is_file();
    if crate::clip::logging() {
        crate::clip::log(format!("clip: picture of {clip_id} at {h} lines in {:.1}s: {got:?}", start.elapsed().as_secs_f64()));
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
        let mut pages = Vec::new();
        for run in &runs {
            let text = run["text"].as_str().unwrap_or("");
            match run
                .pointer("/navigationEndpoint/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")
                .and_then(|k| k.as_str())
            {
                Some("MUSIC_PAGE_TYPE_ARTIST") => {
                    artists.push(text.to_string());
                    let id = run.pointer("/navigationEndpoint/browseEndpoint/browseId").and_then(|b| b.as_str()).unwrap_or("");
                    pages.push((text.to_string(), id.to_string()));
                }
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
        crate::artist::learn(&format!("yt:{vid}"), pages);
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
    let out = cmd_youtube()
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

/// A caption language as YouTube names it ("en", "pt-BR", "fr-orig", "zh-Hans"): letters, digits, "-" and "_" only, as
/// it goes into a file name and an argument of yt-dlp.
pub fn lang_code_ok(code: &str) -> bool {
    (1..=24).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') && !code.starts_with('-')
}

/// The captions people wrote in one language (WebVTT).
pub fn caption(id: &str, code: &str) -> Option<String> {
    if !lang_code_ok(code) {
        return None;
    }
    let dir = data_dir().join("captions");
    std::fs::create_dir_all(&dir).ok()?;
    let name = format!("cc-{}", crate::library::safe_name(id));
    let _ = cmd_youtube()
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

// ───────────────────────── addresses ahead ─────────────────────────
//
// Finding a song's audio address takes 0.1 to 0.3 s when YouTube is asked directly (direct.rs), about two seconds
// through yt-dlp. Asked ahead for the rows someone is likely to play, the press of Play then only downloads: YouTube
// gives the address for about six hours, it is kept in memory, and its bytes come straight into the cache file.
// yt-dlp stays the way behind: when a direct download fails for good, it takes over.

/// yt-dlp's choice of a song's sound: YouTube's AAC as it is served.
const SONG_FORMAT: &str = "140/bestaudio[ext=m4a]/bestaudio[acodec^=mp4a]";
/// How long the direct way rests after `DIRECT_FAILURES` failures in a row (so no song pays for it again).
const DIRECT_REST: Duration = Duration::from_secs(10 * 60);
const DIRECT_FAILURES: u32 = 2;
/// Bytes per ranged request, as large as YouTube serves at full speed.
const CHUNK: u64 = 10 * 1024 * 1024;

struct Addr {
    at: direct::Sound,
    until: Instant,
}

#[derive(Default)]
struct Ahead {
    addrs: HashMap<String, Addr>,
    /// Ids whose address yt-dlp is looking for now.
    busy: HashSet<String>,
    /// Ids waiting for their turn, the most likely first.
    wanted: Vec<String>,
    worker: bool,
    /// Direct downloads that failed since the last good one.
    failures: u32,
    /// Direct downloads failed: yt-dlp alone until then.
    rest_until: Option<Instant>,
}

static AHEAD: LazyLock<Mutex<Ahead>> = LazyLock::new(Default::default);
static AHEAD_CV: Condvar = Condvar::new();

fn ahead() -> MutexGuard<'static, Ahead> {
    AHEAD.lock().unwrap_or_else(|e| e.into_inner())
}

fn resting(a: &Ahead) -> bool {
    a.rest_until.is_some_and(|t| Instant::now() < t)
}

fn fresh(a: &Ahead, id: &str) -> bool {
    a.addrs.get(id).is_some_and(|x| Instant::now() < x.until)
}

/// Asks yt-dlp, in the background and one at a time, for the audio addresses of these songs (the most likely first,
/// at most 4). A new wish replaces the songs of the last one still waiting.
pub fn resolve_ahead(tracks: &[Track]) {
    // (a test measures yt-dlp alone)
    #[cfg(feature = "test-hook")]
    if std::env::var_os("PLUME_MUSIC_NO_AHEAD").is_some() {
        return;
    }
    if !have_ytdlp() && !direct::open() {
        return;
    }
    let ids: Vec<String> = tracks.iter().filter(|t| cached(t).is_none()).filter_map(|t| t.yt.clone()).take(4).collect();
    let mut a = ahead();
    if resting(&a) {
        return;
    }
    a.wanted = ids.into_iter().filter(|id| !fresh(&a, id) && !a.busy.contains(id)).collect();
    if a.wanted.is_empty() || a.worker {
        return;
    }
    a.worker = true;
    std::thread::spawn(|| {
        loop {
            let id = {
                let mut a = ahead();
                if a.wanted.is_empty() || resting(&a) {
                    a.worker = false;
                    return;
                }
                let id = a.wanted.remove(0);
                a.busy.insert(id.clone());
                id
            };
            let found = find_addr(&id);
            let mut a = ahead();
            a.busy.remove(&id);
            let now = Instant::now();
            a.addrs.retain(|_, x| now < x.until);
            if let Some(x) = found {
                a.addrs.insert(id, x);
            }
            AHEAD_CV.notify_all();
        }
    });
}

/// The address of a song's sound, and how long it lasts (its "expire" parameter): YouTube's own answer, else yt-dlp's.
fn find_addr(id: &str) -> Option<Addr> {
    match direct::find(id, Want::Sound) {
        Ok(at) => return Some(Addr { until: lasts(&at.url, unix_now())?, at: broken(at) }),
        Err(e) => crate::clip::log(format!("direct address of {id}: {e:?}")),
    }
    if !have_ytdlp() {
        return None;
    }
    // (asked for a song that may never be played: below the normal priority, the song that plays comes first)
    const BELOW_NORMAL: u32 = 0x0000_4000;
    let out = cmd_youtube()
        .creation_flags(NO_WINDOW | BELOW_NORMAL)
        .args(["-f", SONG_FORMAT, "-g", "--", &format!("https://music.youtube.com/watch?v={id}")])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let addr = addr_from(String::from_utf8_lossy(&out.stdout).lines().next()?.trim(), unix_now())?;
    Some(Addr { at: broken(addr.at), ..addr })
}

/// (A test breaks the address as YouTube would refuse it: what follows is measured.)
fn broken(at: direct::Sound) -> direct::Sound {
    #[cfg(feature = "test-hook")]
    if std::env::var_os("PLUME_MUSIC_DIRECT_BROKEN").is_some() {
        return direct::Sound { url: at.url.replace("sig=", "sig=0"), ..at };
    }
    at
}

fn param(url: &str, k: &str) -> Option<u64> {
    url.split(['?', '&']).find_map(|p| p.strip_prefix(k)?.strip_prefix('=')).and_then(|v| v.parse().ok())
}

/// Until when an address is used: its "expire" (unix seconds), minus a margin (a song started near the end still
/// downloads before it expires). None: too late.
fn lasts(url: &str, now: u64) -> Option<Instant> {
    let left = param(url, "expire").map_or(3600, |e| e.saturating_sub(now));
    Some(Instant::now() + Duration::from_secs(left.checked_sub(15 * 60)?))
}

/// An address as yt-dlp prints it, with its size ("clen") when it says it. None for anything but one plain file (not a
/// playlist of pieces).
fn addr_from(url: &str, now: u64) -> Option<Addr> {
    if !url.starts_with("https://") || !url.contains("/videoplayback") {
        return None;
    }
    Some(Addr { until: lasts(url, now)?, at: direct::Sound { url: url.to_string(), len: param(url, "clen"), ..Default::default() } })
}

/// A fresh address of this song: the one found ahead (waited for a few seconds when it is being looked for now), else
/// YouTube is asked for it.
fn take_addr(id: &str) -> Option<direct::Sound> {
    if let Some(a) = found_ahead(id) {
        return Some(a);
    }
    if resting(&ahead()) {
        return None;
    }
    match direct::find(id, Want::Sound) {
        Ok(at) => Some(broken(at)),
        Err(e) => {
            crate::clip::log(format!("direct address of {id}: {e:?}"));
            None
        }
    }
}

fn found_ahead(id: &str) -> Option<direct::Sound> {
    let mut a = ahead();
    let end = Instant::now() + Duration::from_secs(6);
    while a.busy.contains(id) && !fresh(&a, id) {
        let left = end.checked_duration_since(Instant::now())?;
        a = AHEAD_CV.wait_timeout(a, left).unwrap_or_else(|e| e.into_inner()).0;
    }
    if resting(&a) || !fresh(&a, id) {
        return None;
    }
    // used once: a second download of it would be a new song's
    a.addrs.remove(id).map(|x| x.at)
}

/// A direct download failed for good: the addresses found with it are forgotten, and after a few of them in a row,
/// yt-dlp alone for a while.
fn direct_failed(why: &str) {
    let mut a = ahead();
    a.addrs.clear();
    a.failures += 1;
    let rests = a.failures >= DIRECT_FAILURES;
    if rests {
        a.wanted.clear();
        a.failures = 0;
        a.rest_until = Some(Instant::now() + DIRECT_REST);
    }
    crate::clip::log(format!("direct sound download failed ({why}){}", if rests { ": yt-dlp alone for a while" } else { "" }));
}

/// The address `cur` is refused (a visitor YouTube stopped serving, an address too old) after `at` bytes: another one,
/// as another visitor. Once bytes were written, only of the very same file.
fn another(id: &str, want: Want, cur: &direct::Sound, at: u64) -> Option<direct::Sound> {
    direct::refused(&cur.visitor);
    // (addresses found ahead as that visitor are refused too)
    ahead().addrs.retain(|_, x| x.at.visitor != cur.visitor);
    let new = direct::find(id, want).ok()?;
    let ok = at == 0 || cur.same_file(&new);
    crate::clip::log(format!("direct download of {id}: refused at byte {at}, {}", if ok { "goes on as another visitor" } else { "another file: given up" }));
    ok.then_some(new)
}

/// Tries of a request the network fails, before the first bytes (someone waits: yt-dlp may do better) and after (the
/// song plays from what is there: half a minute of patience against a cut).
const TRIES: (u32, u32) = (2, 7);
/// Another address asked for one download when YouTube refuses the current one.
const ADDRESSES: u32 = 3;

/// The song someone is waiting for now, by cache name: the other downloads leave it the line until its first bytes are
/// there (on a slow line, songs skipped a moment ago would otherwise hold it back).
static AWAITED: Mutex<Option<String>> = Mutex::new(None);
/// They never wait longer than this.
const MANNERS: Duration = Duration::from_secs(8);

fn awaited() -> MutexGuard<'static, Option<String>> {
    AWAITED.lock().unwrap_or_else(|e| e.into_inner())
}

/// `fetch`, for a song someone pressed Play on.
pub fn fetch_now(t: &Track) -> Result<(PathBuf, Arc<Growth>), String> {
    let name = cache_name(t);
    awaited().clone_from(&name);
    let r = fetch(t);
    let mut a = awaited();
    // (another song may have been chosen meanwhile)
    if *a == name {
        *a = None;
    }
    r
}

/// Called between two pieces of a download: waits while another song is awaited, `MANNERS` at most for each such song
/// (`waited`: which one, and how long already).
fn after_you(name: &str, stop: &AtomicBool, waited: &mut (String, Duration)) {
    let start = Instant::now();
    loop {
        match awaited().as_ref() {
            Some(a) if a != name => {
                if waited.0 != *a {
                    *waited = (a.clone(), Duration::ZERO);
                }
            }
            _ => break,
        }
        if waited.1 + start.elapsed() >= MANNERS || stop.load(Ordering::Acquire) {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    waited.1 += start.elapsed();
}

type Another<'a> = &'a mut dyn FnMut(&direct::Sound, u64) -> Option<direct::Sound>;

/// Downloads `from` into `file` in ranged requests. A request the network fails is tried again; an address YouTube
/// refuses is replaced (`another`, given the bytes already written). Err when it stopped for good. The file is
/// created with the first bytes (`opened` says so): before them, nothing holds it.
fn download_direct(from: direct::Sound, file: &Path, stop: &AtomicBool, opened: &AtomicBool, another: Another) -> Result<(), String> {
    use std::io::Write;
    let mut cur = from;
    let name = file.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut out: Option<std::fs::File> = None;
    let (mut at, mut tries, mut addresses) = (0u64, 0, 0);
    let mut waited = (String::new(), Duration::ZERO);
    // the disk refused a write (full…): final, as what was half written would be followed by the same bytes again
    let mut disk: Option<String> = None;
    loop {
        let len = cur.len;
        if len.is_some_and(|l| at >= l) {
            if at > direct::BEHIND {
                direct::served(&cur.visitor);
            }
            return Ok(());
        }
        let before = at;
        let to = len.map_or(at + CHUNK, |l| l.min(at + CHUNK)) - 1;
        let range = format!("Range: bytes={at}-{to}");
        let mut said = 0;
        let r = net::get_stream(&cur.url, &["Accept: */*", &range], &mut |status, b| {
            said = status;
            // 206: the part asked; 200: the whole file (only right from the start)
            if status != 206 && !(status == 200 && before == 0) {
                return Err(format!("HTTP {status}"));
            }
            if stop.load(Ordering::Acquire) {
                return Err("stopped".into());
            }
            if out.is_none() {
                out = Some(std::fs::File::create(file).map_err(|e| e.to_string())?);
                opened.store(true, Ordering::Release);
            }
            if let Err(e) = out.as_mut().map_or(Ok(()), |f| f.write_all(b)) {
                disk = Some(e.to_string());
                return Err(e.to_string());
            }
            at += b.len() as u64;
            after_you(&name, stop, &mut waited);
            Ok(())
        });
        let status = *r.as_ref().unwrap_or(&said);
        if stop.load(Ordering::Acquire) {
            return Err("stopped".into());
        }
        if let Some(e) = disk {
            return Err(e);
        }
        if at > before {
            tries = 0;
            // (whole, or cut on the way: the next turn of the loop asks for the rest)
            if r.is_ok() {
                continue;
            }
        }
        // the end of a file of unknown size: nothing more (or YouTube's 416)
        if len.is_none() && at > 0 && (r.is_ok() && matches!(status, 200 | 206) || status == 416) {
            return Ok(());
        }
        if matches!(status, 403 | 404 | 410) {
            addresses += 1;
            match (addresses <= ADDRESSES).then(|| another(&cur, at)).flatten() {
                Some(new) => cur = new,
                None => return Err(format!("HTTP {status}")),
            }
            continue;
        }
        tries += 1;
        if tries > if at == 0 { TRIES.0 } else { TRIES.1 } {
            return Err(r.err().unwrap_or_else(|| format!("HTTP {status}")));
        }
        // 0.4, 0.8, 1.6… 8 s, stopped at once when nobody wants it any more
        let end = Instant::now() + Duration::from_millis((200u64 << tries).min(8000));
        while Instant::now() < end && !stop.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Sound fetches running now, by cache name: a second ask for the same song (the next song fetched ahead, then
/// chosen) waits for the first one rather than starting over the same file.
static RUNNING: LazyLock<Mutex<HashMap<String, Arc<Growth>>>> = LazyLock::new(Default::default);

fn running() -> MutexGuard<'static, HashMap<String, Arc<Growth>>> {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Waits until `file` has enough bytes to start playing (or is complete), as a fetch's answer.
fn first_bytes(file: &Path, g: Arc<Growth>, limit: Duration) -> Result<(PathBuf, Arc<Growth>), String> {
    let start = Instant::now();
    loop {
        if g.done.load(Ordering::Acquire) || std::fs::metadata(file).is_ok_and(|m| m.len() >= FIRST_BYTES) {
            return Ok((file.to_path_buf(), g));
        }
        if g.failed.load(Ordering::Acquire) {
            return Err("download failed".into());
        }
        if start.elapsed() > limit {
            return Err("timed out".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// What the player needs before it starts (the MP4 header and the first moments of sound).
const FIRST_BYTES: u64 = 64 * 1024;

/// Takes a fetch out of the running ones, if it is still this one (a later fetch of the same song may be there).
fn unregister(name: &str, g: &Arc<Growth>) {
    let mut r = running();
    if r.get(name).is_some_and(|x| Arc::ptr_eq(x, g)) {
        r.remove(name);
    }
}

// Who owns a direct download's file, decided once (the asker and the download thread may both decide at once).
const WAITING: u8 = 0;
/// The asker got its first bytes: the thread finishes the song (or cleans up after a failure).
const HANDED: u8 = 1;
/// The thread failed before: the asker cleans up and calls yt-dlp.
const FAILED_EARLY: u8 = 2;
/// The asker gave up waiting: same, and the thread only stops.
const ABANDONED: u8 = 3;

/// The direct way for a YouTube song whose address is known: Some once its first bytes are there, None when
/// yt-dlp must do it (no address, or it failed before the first bytes; `g` then stays the fetch's progress).
fn fetch_direct(id: &str, name: &str, file: &Path, marker: &Path, g: &Arc<Growth>) -> Option<(PathBuf, Arc<Growth>)> {
    let asked = Instant::now();
    let from = take_addr(id)?;
    crate::clip::log(format!("direct sound of {name}: address in {:.2}s", asked.elapsed().as_secs_f64()));
    let _ = std::fs::remove_file(file);
    let _ = std::fs::write(marker, b"");
    let g = g.clone();
    let state = Arc::new(AtomicU8::new(WAITING));
    let stop = Arc::new(AtomicBool::new(false));
    let opened = Arc::new(AtomicBool::new(false));
    let ended = Arc::new(AtomicBool::new(false));
    {
        let (g, state, stop, opened, ended) = (g.clone(), state.clone(), stop.clone(), opened.clone(), ended.clone());
        let (file, marker, name, id) = (file.to_path_buf(), marker.to_path_buf(), name.to_string(), id.to_string());
        std::thread::spawn(move || {
            let r = download_direct(from, &file, &stop, &opened, &mut |cur, at| another(&id, Want::Sound, cur, at));
            ended.store(true, Ordering::Release);
            let owner = match &r {
                Ok(()) => state.compare_exchange(WAITING, HANDED, Ordering::AcqRel, Ordering::Acquire).unwrap_or_else(|s| s),
                Err(_) => state.compare_exchange(WAITING, FAILED_EARLY, Ordering::AcqRel, Ordering::Acquire).unwrap_or_else(|s| s),
            };
            // (before the asker got its first bytes, the asker cleans up)
            if owner != WAITING && owner != HANDED {
                return;
            }
            if let (WAITING, Err(e)) = (owner, &r) {
                crate::clip::log(format!("direct sound download of {name}: {e}"));
                return;
            }
            match r {
                Ok(()) => {
                    ahead().failures = 0;
                    let _ = std::fs::remove_file(&marker);
                    g.done.store(true, Ordering::Release);
                }
                Err(e) => {
                    direct_failed(&e);
                    g.failed.store(true, Ordering::Release);
                    let _ = std::fs::remove_file(&file);
                    let _ = std::fs::remove_file(&marker);
                }
            }
            unregister(&name, &g);
            crate::cache::request(crate::cache::Job::Trim);
        });
    }
    let start = Instant::now();
    let why = loop {
        let s = state.load(Ordering::Acquire);
        if s == FAILED_EARLY {
            break "refused";
        }
        let enough = g.done.load(Ordering::Acquire) || std::fs::metadata(file).is_ok_and(|m| m.len() >= FIRST_BYTES);
        if enough && (s == HANDED || state.compare_exchange(WAITING, HANDED, Ordering::AcqRel, Ordering::Acquire).is_ok()) {
            crate::clip::log(format!("direct sound of {name}: first bytes in {:.2}s", start.elapsed().as_secs_f64()));
            return Some((file.to_path_buf(), g));
        }
        // nothing comes, or far too slowly (while it does come, yt-dlp starting over would only be later)
        let patience = if std::fs::metadata(file).is_ok_and(|m| m.len() > 0) { 40 } else { 8 };
        if start.elapsed() > Duration::from_secs(patience) && state.compare_exchange(WAITING, ABANDONED, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            stop.store(true, Ordering::Release);
            break "too slow";
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    // yt-dlp will write the same file: not while the direct download still holds it
    let end = Instant::now() + Duration::from_secs(20);
    while opened.load(Ordering::Acquire) && !ended.load(Ordering::Acquire) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    direct_failed(why);
    None
}

/// Nothing to fetch a song with yet (the window offers yt-dlp).
pub const NO_YTDLP: &str = "yt-dlp missing";

/// Starts yt-dlp on a song and waits for its first bytes (or its end, or its error).
fn first_run(mut c: Command, format: &str, url: &str, file: &Path) -> Result<std::process::Child, String> {
    let mut child = c
        // no "fixup": the player reads YouTube's stream format as it is, and keeps the file open while it plays
        .args(["-f", format, "--no-part", "--no-mtime", "--no-continue", "--force-overwrites", "--fixup", "never", "-o"])
        .arg(file)
        .arg("--")
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let start = Instant::now();
    loop {
        if std::fs::metadata(file).is_ok_and(|m| m.len() >= FIRST_BYTES) {
            return Ok(child);
        }
        if let Ok(Some(st)) = child.try_wait() {
            if st.success() && file.is_file() {
                return Ok(child);
            }
            let mut err = String::new();
            if let Some(mut e) = child.stderr.take() {
                use std::io::Read;
                let _ = e.read_to_string(&mut err);
            }
            let line = err.lines().rev().find(|l| l.contains("ERROR")).unwrap_or("yt-dlp failed").replace("ERROR: ", "");
            return Err(line.chars().take(200).collect());
        }
        if start.elapsed() > Duration::from_secs(40) {
            let _ = child.kill();
            return Err("timed out".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Starts fetching a song's sound into the cache. Returns the file and its progress as soon as the first bytes are
/// there (playback can start), or an error. Blocking for those first seconds: call it on a thread.
pub fn fetch(t: &Track) -> Result<(PathBuf, Arc<Growth>), String> {
    if let Some(p) = cached(t) {
        let g = Arc::new(Growth::default());
        g.done.store(true, Ordering::Release);
        return Ok((p, g));
    }
    let name = cache_name(t).ok_or("nothing to fetch")?;
    let dir = cache_dir();
    let (url, format, ext) = match (&t.yt, &t.url) {
        (Some(id), _) => (format!("https://music.youtube.com/watch?v={id}"), SONG_FORMAT, "m4a"),
        (None, Some(u)) => (u.clone(), "http_mp3_128/hls_mp3_128/bestaudio[ext=mp3]/bestaudio[acodec^=mp4a]/bestaudio", "mp3"),
        _ => return Err("nothing to fetch".into()),
    };
    let file = dir.join(format!("{name}.{ext}"));
    let marker = dir.join(format!("{name}.downloading"));
    if !can_fetch(t) {
        return Err(NO_YTDLP.into());
    }
    // one fetch per song: looked up and registered at once (two asks at the same moment would both start one)
    let g = {
        let mut r = running();
        // (one that just failed: until it cleaned its file up)
        while r.get(&name).is_some_and(|g| g.failed.load(Ordering::Acquire)) {
            drop(r);
            std::thread::sleep(Duration::from_millis(20));
            r = running();
        }
        if let Some(g) = r.get(&name).cloned() {
            drop(r);
            return first_bytes(&file, g, Duration::from_secs(40));
        }
        let g = Arc::new(Growth::default());
        r.insert(name.clone(), g.clone());
        g
    };
    let give_up = |e: String| {
        g.failed.store(true, Ordering::Release);
        unregister(&name, &g);
        Err(e)
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return give_up(e.to_string());
    }
    if let Some(id) = &t.yt
        && let Some(r) = fetch_direct(id, &name, &file, &marker, &g)
    {
        return Ok(r);
    }
    if !have_ytdlp() {
        let _ = std::fs::remove_file(&marker);
        return give_up(NO_YTDLP.into());
    }
    // yt-dlp, again when YouTube refuses the visitor it drew
    let mut last = String::new();
    let mut child = None;
    for run in 0..RUNS {
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::write(&marker, b"");
        let c = if run == 0 && t.yt.is_some() { cmd_youtube() } else { cmd() };
        match first_run(c, format, &url, &file) {
            Ok(c) => {
                child = Some(c);
                break;
            }
            Err(e) => {
                crate::clip::log(format!("yt-dlp for {name}, run {run}: {e}"));
                last = e;
                if t.yt.is_none() || !refusal(&last) {
                    break;
                }
            }
        }
    }
    let Some(mut child) = child else {
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_file(&marker);
        return give_up(last);
    };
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
        unregister(&name, &g2);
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
    // written under a name nobody takes for music, then renamed: a cut leaves no half song in the folder
    let part = download_part(folder, &base, &ext, &t.key);
    let made = make_download(&src, &src_ext, &part, mp3).and_then(|()| {
        if let Err(e) = write_tags(&part, t, cover) {
            eprintln!("tags: {e}");
        }
        crate::files::put_new(&part, folder, &base, &ext).map_err(|e| e.to_string())
    });
    if made.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    made
}

/// The working copy of a download: of this song alone (two songs of the same name can be written at the same time).
fn download_part(folder: &Path, base: &str, ext: &str, key: &str) -> PathBuf {
    crate::files::part_of(&folder.join(format!("{base}.{:08x}.{ext}", fnv(key) as u32)))
}

/// The sound `src` as the file `part`: an MP3, a plain M4A, or a copy.
fn make_download(src: &Path, src_ext: &str, part: &Path, mp3: bool) -> Result<(), String> {
    // (the format is said: the name of a file being written does not tell it)
    let convert = |args: &[&str]| {
        Command::new(ffmpeg())
            .creation_flags(NO_WINDOW)
            .stdin(Stdio::null())
            .args(["-v", "error", "-y", "-i"])
            .arg(src)
            .args(args)
            .arg(part)
            .status()
            .map(|s| s.success())
            .map_err(|e| e.to_string())
    };
    if mp3 && src_ext != "mp3" {
        if !have_ffmpeg() {
            return Err("FFmpeg missing".into());
        }
        if !convert(&["-vn", "-c:a", "libmp3lame", "-b:a", "320k", "-f", "mp3"])? {
            return Err("FFmpeg could not convert".into());
        }
        return Ok(());
    }
    // YouTube's stream (fragmented MP4) rewritten as a plain M4A, the sound untouched: every player reads it
    if src_ext == "m4a" && have_ffmpeg() && convert(&["-vn", "-c:a", "copy", "-movflags", "+faststart", "-f", "ipod"])? {
        return Ok(());
    }
    std::fs::copy(src, part).map(|_| ()).map_err(|e| e.to_string())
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
    // (read by its content: a file still being written has no telling name)
    let mut f = lofty::probe::Probe::open(path).and_then(|p| p.guess_file_type().map_err(Into::into)).and_then(|p| p.read()).map_err(|e| e.to_string())?;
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
    Ok(list_entries(&v, soundcloud))
}

/// The songs of what yt-dlp listed (-J): its title, and its entries (or itself when it is one song).
fn list_entries(v: &Value, soundcloud: bool) -> (String, Vec<Track>) {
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
        } else if let Some(id) = e["id"].as_str().filter(|id| crate::community::yt_id_ok(id)) {
            // (only videos: a channel's page lists playlists and channels too, which are not songs)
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
    (name, tracks)
}

#[cfg(test)]
mod tests {
    /// YouTube Music that does not answer has not said that the song is not there.
    #[test]
    fn a_failed_search_is_not_an_answer() {
        let song = |title: &str, key: &str| Track {
            key: key.into(),
            title: title.into(),
            artist: "Mira Holt".into(),
            dur: 200.0,
            cover: Some("c".into()),
            ..Default::default()
        };
        let want = song("Slow Harbour", "");
        let good = |_: &str| Ok(vec![song("Slow Harbour", "yt:aaaaaaaaaaa")]);
        let none = |_: &str| Ok(vec![Track { title: "Else".into(), artist: "Other".into(), dur: 50.0, ..Default::default() }]);
        let no = |_: &str| Err("HTTP 429".to_string());
        let ask = |s: super::Search, v: super::Search| super::ask_match_with(&want, None, s, v).map(|t| t.map(|t| t.key));
        let found = Ok(Some("yt:aaaaaaaaaaa".to_string()));
        assert_eq!(ask(&good, &no), found);
        assert_eq!(ask(&none, &good), found);
        assert_eq!(ask(&no, &good), found);
        assert_eq!(ask(&none, &none), Ok(None));
        for (s, v) in [(&no as super::Search, &none as super::Search), (&none, &no), (&no, &no)] {
            assert!(ask(s, v).is_err());
        }
    }

    /// The explicit and the clean version of a song have one name, and can be written at the same time.
    #[test]
    fn two_downloads_of_one_name_have_their_own_working_files() {
        let part = |key: &str| super::download_part(std::path::Path::new(r"C:\Music"), "Mira Holt - Slow Harbour", "mp3", key);
        assert_ne!(part("yt:aaaaaaaaaaa"), part("yt:bbbbbbbbbbb"));
        assert_ne!(
            super::download_part(std::path::Path::new(r"C:\Music"), &"long ".repeat(29), "mp3", "yt:a"),
            super::download_part(std::path::Path::new(r"C:\Music"), &"long ".repeat(29), "mp3", "yt:b")
        );
        assert_eq!(part("yt:aaaaaaaaaaa"), part("yt:aaaaaaaaaaa"), "written over at the next try");
        assert!(part("yt:aaaaaaaaaaa").to_string_lossy().ends_with(crate::files::PART));
    }

    #[test]
    fn direct_addresses() {
        let now = 1_000_000;
        let a = super::addr_from("https://rr1---sn-x.googlevideo.com/videoplayback?expire=1021600&itag=140&clen=4557665&sig=AB", now).unwrap();
        assert_eq!(a.at.len, Some(4_557_665));
        let left = a.until.duration_since(std::time::Instant::now()).as_secs();
        assert!((20_690..=20_700).contains(&left), "{left}");
        // nearly expired, a playlist of pieces, not an address: not kept
        assert!(super::addr_from("https://rr1---sn-x.googlevideo.com/videoplayback?expire=1000600&clen=1", now).is_none());
        assert!(super::addr_from("https://manifest.googlevideo.com/api/manifest/hls_playlist/expire/1021600/index.m3u8", now).is_none());
        assert!(super::addr_from("ERROR: nothing", now).is_none());
        // no size given: read to the end
        assert_eq!(super::addr_from("https://x.googlevideo.com/videoplayback?expire=1021600", now).unwrap().at.len, None);
    }

    use super::*;

    /// What yt-dlp lists for a YouTube link becomes songs only when an entry is a video: a channel's "Playlists" tab, a
    /// page of channels, lists its playlists and channels, which are not songs to play.
    #[test]
    fn a_youtube_listing_keeps_only_videos() {
        let v = serde_json::json!({ "title": "Invented Channel - Playlists", "entries": [
            { "id": "PLabcdefghijklmnopqrstuvwxyz012345", "title": "Road Songs", "ie_key": "YoutubeTab", "url": "https://www.youtube.com/playlist?list=PLabcdefghijklmnopqrstuvwxyz012345" },
            { "id": "UCabcdefghijklmnopqrstuv", "title": "Invented Band", "ie_key": "YoutubeTab" },
            { "id": "abcDEF12-_x", "title": "Paper Kettle", "channel": "The Tin Boats - Topic", "duration": 201 },
            { "id": "--help", "title": "Not a video" },
            { "title": "No id" },
        ] });
        let (name, tracks) = list_entries(&v, false);
        assert_eq!(name, "Invented Channel - Playlists");
        assert_eq!(tracks.len(), 1, "{tracks:?}");
        let t = &tracks[0];
        assert_eq!((t.key.as_str(), t.title.as_str(), t.artist.as_str(), t.dur), ("yt:abcDEF12-_x", "Paper Kettle", "The Tin Boats", 201.0));
        // one video alone (not a list): itself
        let (_, one) = list_entries(&serde_json::json!({ "id": "abcDEF12-_y", "title": "Solo", "uploader": "Lou Gravel" }), false);
        assert_eq!(one.len(), 1);
        // SoundCloud: its pages, as they were
        let sc = serde_json::json!({ "title": "Set", "entries": [{ "title": "Tide", "webpage_url": "https://soundcloud.com/a/tide", "uploader": "A" }, { "title": "x" }] });
        let (_, s) = list_entries(&sc, true);
        assert_eq!(s.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(), ["sc:https://soundcloud.com/a/tide"]);
    }

    #[test]
    fn caption_languages_are_only_codes() {
        for ok in ["en", "pt-BR", "fr-orig", "zh-Hans", "es_419"] {
            assert!(lang_code_ok(ok), "{ok}");
        }
        for bad in ["", "..\\..\\x", "../x", "en.vtt", "a b", "-o", "x:y", "é", &"a".repeat(25)] {
            assert!(!lang_code_ok(bad), "{bad}");
        }
    }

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

    /// Letters whose lower case is longer or shorter in bytes before " feat. ": the cut stays on the title itself
    /// (audit #1 family: the lower-cased copy's position was used to cut the title).
    #[test]
    fn bare_title_letters_that_change_length() {
        assert_eq!(bare_title("ȺȺȺȺȺȺȺȺ feat. éé"), "ȺȺȺȺȺȺȺȺ");
        assert_eq!(bare_title("é\u{212A} feat. Zoë"), "é\u{212A}");
        assert_eq!(bare_title("İLKİNİŞ FEAT. Ezhel"), "İLKİNİŞ");
        assert_eq!(bare_title("İİİé ft. x"), "İİİé");
        for s in ["İ feat.", "ȺȺȺ featuring İİİ ft. \u{212A}", "\u{212A}\u{212A}\u{212A} ft. ", "ȺȺȺ, x"] {
            let _ = bare_title(s);
        }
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
        assert!(!clip_ok(&song, &clip, "MUSIC_VIDEO_TYPE_ATV"));
        // a plain upload ("UGC", like anybody's): only on a channel that bears exactly the artist's name
        assert!(clip_ok(&song, &clip, "MUSIC_VIDEO_TYPE_UGC"));
        let repost = t("yt:v1", "The Tin Boats - Night Drive", "Harbour Reposts", "", 201.0, false);
        assert!(!clip_ok(&song, &repost, "MUSIC_VIDEO_TYPE_UGC"));
        let fans = t("yt:v1", "The Tin Boats - Night Drive (Music Video)", "The Tin Boats Fans", "", 212.0, false);
        assert!(!clip_ok(&song, &fans, "MUSIC_VIDEO_TYPE_UGC"));
        // someone else's channel that says "official video" is looked at (and taken only if YouTube verified it)
        let label = t("yt:v1", "The Tin Boats - Night Drive (Official Music Video)", "Harbour Records", "", 212.0, false);
        assert!(clip_ok(&song, &label, "MUSIC_VIDEO_TYPE_UGC"));
        assert!(says_official_video("The Tin Boats - Night Drive (Official Music Video)") && says_official_video("Night Drive [Clip Officiel]"));
        assert!(!says_official_video("Night Drive (Official Audio)") && !says_official_video("Night Drive (Music Video)"));
        assert!(names_an_artist("The Tin Boats - Night Drive", &song) && !names_an_artist("Night Drive (Official Video)", &song));
        let words = t("yt:v1", "The Tin Boats - Night Drive (Paroles)", "The Tin Boats", "", 200.0, false);
        assert!(!clip_ok(&song, &words, "MUSIC_VIDEO_TYPE_UGC"));
        // and with less room than an official clip for a longer video
        let talk = t("yt:v1", "The Tin Boats - Night Drive", "The Tin Boats", "", 260.0, false);
        assert!(clip_ok(&song, &talk, "MUSIC_VIDEO_TYPE_OMV") && !clip_ok(&song, &talk, "MUSIC_VIDEO_TYPE_UGC"));
        let lyric = t("yt:v2", "Night Drive (Lyric Video)", "The Tin Boats", "", 200.0, false);
        assert!(!clip_ok(&song, &lyric, "MUSIC_VIDEO_TYPE_OMV"));
        // longer for its scenes: up to three minutes (its sound will say where the song is in it)
        let scenes = t("yt:v3", "Night Drive (Official Video)", "The Tin Boats", "", 290.0, false);
        assert!(clip_ok(&song, &scenes, "MUSIC_VIDEO_TYPE_OMV"));
        let long = t("yt:v3", "Night Drive (Official Video)", "The Tin Boats", "", 390.0, false);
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
        install_folder(YTDLP_ZIP_URL, Some(&sum), &mut |_| {}).expect("installed");
        println!("installed in {:.1}s", start.elapsed().as_secs_f64());
        assert!(have_ytdlp() && ytdlp().starts_with(ytdlp_dir()), "the folder build is the one used");
        assert_eq!(std::fs::read_to_string(ytdlp_dir().join("plume.sha256")).unwrap(), sum);
        assert!(!dir.join("yt-dlp_win.part").exists() && !dir.join("yt-dlp_win.old").exists());
        let start = Instant::now();
        let out = Command::new(ytdlp()).creation_flags(NO_WINDOW).arg("--version").output().unwrap();
        println!("version {} in {:.2}s", String::from_utf8_lossy(&out.stdout).trim(), start.elapsed().as_secs_f64());
        assert!(out.status.success());
        // an archive that is not the listed one is refused, and what is there stays
        assert!(install_folder(YTDLP_ZIP_URL, Some(&"0".repeat(64)), &mut |_| {}).is_err());
        assert!(have_ytdlp());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_same_word_spelled_two_ways() {
        for (a, b, same) in [
            ("breakin", "breaking", true),
            ("breaking", "breakin", true),
            ("drankin", "drankin", true),
            ("night", "nights", true),
            ("bad", "bads", false),
            ("drive", "driven", true),
            ("drive", "driveway", false),
            ("love", "lover", false),
        ] {
            assert_eq!(same_word(a, b), same, "{a} / {b}");
        }
        // a song whose own title drops a letter is still its clip
        let song = t("yt:a1", "Breakin Night (Okay) (feat. Marble Foxes)", "The Tin Boats", "", 131.0, false);
        assert_eq!(
            clip_verdict(&song, "The Tin Boats - Breaking Night (Okay) ft. Marble Foxes (Official Video Release)", "The Tin Boats thetinboats"),
            Some((true, true))
        );
        assert_eq!(clip_verdict(&song, "The Tin Boats - Morning Walk (Official Video)", "The Tin Boats thetinboats"), None);
        // what a channel posts around a song is not its clip
        assert_eq!(clip_verdict(&song, "The Tin Boats - Breakin Night Harbour Recap", "The Tin Boats thetinboats"), None);
        assert_eq!(clip_verdict(&song, "The Tin Boats - Breakin Night (Behind The Scenes)", "The Tin Boats thetinboats"), None);
    }

    #[test]
    fn a_verified_channel_in_youtubes_answer() {
        let owner = |badges: Value| json!({ "contents": { "twoColumnWatchNextResults": { "results": [{ "videoSecondaryInfoRenderer": { "owner": { "videoOwnerRenderer": { "title": { "runs": [{ "text": "Harbour Records" }] }, "badges": badges } } } }] } } });
        assert!(verified_in(&owner(json!([{ "metadataBadgeRenderer": { "style": "BADGE_STYLE_TYPE_VERIFIED" } }]))));
        assert!(verified_in(&owner(json!([{ "metadataBadgeRenderer": { "style": "BADGE_STYLE_TYPE_VERIFIED_ARTIST" } }]))));
        assert!(!verified_in(&owner(json!([]))));
        assert!(!verified_in(&owner(Value::Null)));
        assert!(!verified_in(&owner(json!([{ "metadataBadgeRenderer": { "style": "BADGE_STYLE_TYPE_MEMBERSHIP" } }]))));
        assert!(!verified_in(&json!({ "nothing": 1 })));
    }

    #[test]
    fn a_channel_named_like_the_artist() {
        let song = |artist: &str| t("yt:a1", "Night Drive", artist, "", 200.0, false);
        for (channel, artist, same) in [
            ("The Tin Boats", "The Tin Boats", true),
            ("thetinboats", "The Tin Boats", true),
            ("The Tin Boats Officiel", "The Tin Boats", true),
            ("TinBoatsVEVO", "Tin Boats", true),
            ("Marble Foxes", "The Tin Boats, Marble Foxes & Kettle", true),
            ("Tin Boats TV", "Tin Boats", true),
            ("The Tin Boats Fans", "The Tin Boats", false),
            ("Tin", "The Tin Boats", false),
            ("Harbour Reposts", "The Tin Boats", false),
            ("Boats", "The Tin Boats", false),
            ("", "The Tin Boats", false),
            ("TV", "TV", false),
        ] {
            assert_eq!(named_like_artist(channel, &song(artist)), same, "{channel} / {artist}");
        }
    }

    /// The real thing, on real songs (network): which clip each song of a library gets, and why not.
    /// `PLUME_CLIP_SURVEY=<library.json> [PLUME_CLIP_SURVEY_MAX=40] [PLUME_MUSIC_CLIP_LOG=<file>] cargo test -p
    /// plume-music clip_survey -- --ignored --nocapture`. Only reads the library; writes no memo.
    #[test]
    #[ignore]
    fn clip_survey() {
        let Ok(path) = std::env::var("PLUME_CLIP_SURVEY") else { return };
        let max: usize = std::env::var("PLUME_CLIP_SURVEY_MAX").ok().and_then(|n| n.parse().ok()).unwrap_or(40);
        let lib: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let mut tracks: Vec<Track> = lib["tracks"].as_object().unwrap().values().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect();
        tracks.retain(|t: &Track| t.yt.is_some());
        tracks.sort_by(|a, b| b.plays.cmp(&a.plays).then(a.key.cmp(&b.key)));
        // (PLUME_CLIP_SURVEY_ONLY: only the songs whose title holds one of these words, separated by |)
        if let Ok(only) = std::env::var("PLUME_CLIP_SURVEY_ONLY") {
            let only: Vec<String> = only.to_lowercase().split('|').map(String::from).collect();
            tracks.retain(|t| only.iter().any(|o| t.title.to_lowercase().contains(o.as_str())));
        }
        let (mut with, mut without, mut failed) = (0, 0, 0);
        for t in tracks.iter().take(max) {
            crate::clip::log(format!("clip: ===== {} | {} | {}", t.key, t.artist, t.title));
            match find_clip(t) {
                Ok(Some(c)) => {
                    with += 1;
                    println!("CLIP  {} | {} | {} -> {} ({:.0}s, own channel: {})", t.key, t.artist, t.title, c.v.key, c.v.dur, c.own);
                }
                Ok(None) => {
                    without += 1;
                    println!("NONE  {} | {} | {}", t.key, t.artist, t.title);
                }
                Err(e) => {
                    failed += 1;
                    println!("ERROR {} | {} | {}: {e}", t.key, t.artist, t.title);
                }
            }
            std::thread::sleep(Duration::from_millis(400));
        }
        println!("{with} with a clip, {without} without, {failed} not searched");
    }

    #[test]
    fn remembers_clip_searches() {
        let c = read_clip_memo("c2 dQw4w9WgXcQ 213.0 1").expect("known").expect("a clip");
        assert_eq!((c.v.yt.as_deref(), c.v.dur, c.own), (Some("dQw4w9WgXcQ"), 213.0, true));
        // "no clip" is trusted for a while, then searched again
        assert!(matches!(read_clip_memo(&format!("c2 none {}", unix_now() - 86400)), Some(None)));
        assert!(read_clip_memo(&format!("c2 none {}", unix_now() - (CLIP_NONE_DAYS + 1) * 86400)).is_none());
        assert!(read_clip_memo("").is_none() && read_clip_memo("abc").is_none());
        // what 1.5.0 wrote (it took lyric videos and reposts too) is not trusted
        assert!(read_clip_memo("dQw4w9WgXcQ 213.0").is_none());
        assert!(read_clip_memo(&format!("none {}", unix_now())).is_none());
    }

    #[test]
    fn keeps_where_the_song_is_in_its_clip() {
        let m = vec![(0.0, 6.098), (183.5, 7.224)];
        assert_eq!(read_map(&write_map("abc", Some(&m)), "abc"), Some(Some(m)));
        assert_eq!(read_map(&write_map("abc", None), "abc"), Some(None));
        // another clip, or what 1.5.0 wrote: not known
        assert_eq!(read_map(&write_map("abc", None), "xyz"), None);
        assert_eq!(read_map("abc 6.062", "abc"), None);
        assert_eq!(read_map("abc none", "abc"), None);
        // what the word times read of it: the clip and its one offset
        assert_eq!(placed_clip(&write_map("abcDEF12-_x", Some(&vec![(0.0, 6.098)]))), Some(("abcDEF12-_x".to_string(), 6.098)));
        assert_eq!(placed_clip(&write_map("abcDEF12-_x", Some(&vec![(0.0, 6.098), (183.5, 7.224)]))), None, "the song moves in the clip");
        assert_eq!(placed_clip(&write_map("abcDEF12-_x", None)), None);
    }

    #[test]
    fn only_the_real_clip() {
        let song = t("yt:s", "Intro", "Josman", "", 222.0, false);
        // the artist's channel, the clip: own
        assert_eq!(clip_verdict(&song, "Josman - Intro (Clip Officiel)", "Josman"), Some((true, true)));
        // a page that reposts songs with their words; the song with its cover; another song of the artist
        assert_eq!(clip_verdict(&song, "Josman - Intro (Paroles)", "Paroles Françaises"), None);
        assert_eq!(clip_verdict(&song, "Josman - Intro (Audio)", "Josman"), None);
        assert_eq!(clip_verdict(&song, "JOSMAN - Intro // [01] Album // 2020", "Josman"), None);
        assert_eq!(clip_verdict(&song, "Josman - Un Zder, Un Thé (Clip Officiel)", "Josman"), None);
        // someone else's channel: only when its title says it is the clip (a label's, a director's)
        assert_eq!(clip_verdict(&song, "JOSMAN - INTRO (CLIP VIDÉO)", "Some Label"), Some((false, true)));
        assert_eq!(clip_verdict(&song, "Josman - Intro", "Some Page"), None);
        // the artist's VEVO channel, a plain title
        let k = t("yt:k", "Not Like Us", "Kendrick Lamar", "", 275.0, false);
        assert_eq!(clip_verdict(&k, "Kendrick Lamar - Not Like Us", "KendrickLamarVEVO"), Some((true, false)));
        // a bare title on the artist's channel: the song with its cover, not taken
        assert_eq!(clip_verdict(&k, "Not Like Us", "Kendrick Lamar"), None);
        // lyric videos, live, sped up, 8D, visualizers, whatever their spelling
        for bad in [
            "Lomepal - Beau la folie (lyrics video)",
            "Not Like Us (Live)",
            "Not Like Us [Sped Up]",
            "Not Like Us 8D",
            "NOT LIKE US - Visualizer",
            "Not Like Us (Lyric Video)",
            "Not Like Us | Letra",
        ] {
            assert_eq!(clip_verdict(&k, bad, "KendrickLamarVEVO"), None, "{bad}");
        }
        // a word of the song's own title is no reason to refuse it
        let live = t("yt:l", "Live Forever", "Oasis", "", 276.0, false);
        assert_eq!(clip_verdict(&live, "Oasis - Live Forever (Official Video)", "OasisVEVO"), Some((true, true)));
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

    /// Which clip each song gets (titles and ids only): one search per line of the file PLUME_CLIP_AUDIT.
    /// `cargo test -p plume-music clip_audit -- --ignored --nocapture`
    #[test]
    #[ignore] // network, a report rather than a check
    fn clip_audit() {
        let Ok(list) = std::fs::read_to_string(std::env::var("PLUME_CLIP_AUDIT").unwrap_or_default()) else { return };
        for q in list.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let Some(t) = search(q).ok().and_then(|r| r.into_iter().next()) else {
                println!("{q}\tno song");
                continue;
            };
            let c = find_clip(&t);
            let shown = match &c {
                Ok(Some(c)) => format!("{}\t{:?}\t{:?}\t{:.0}s\town={}", c.v.yt.as_deref().unwrap_or(""), c.v.title, c.v.artist, c.v.dur, c.own),
                Ok(None) => "none".into(),
                Err(e) => format!("error {e}"),
            };
            println!("{q}\t{}\t{:?}\t{:?}\t{:.0}s\t=> {shown}", t.key, t.title, t.artist, t.dur);
        }
    }
}

/// The pinned FFmpeg and the checked yt-dlp (against a local server).
#[cfg(test)]
mod pin_tests {
    use super::*;

    fn serve(files: Vec<(&'static str, Vec<u8>)>, requests: usize) -> String {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for _ in 0..requests {
                let Ok((mut s, _)) = l.accept() else { return };
                let mut req = Vec::new();
                let mut b = [0u8; 1024];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut b) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => req.extend_from_slice(&b[..n]),
                    }
                }
                let text = String::from_utf8_lossy(&req);
                let path = text.split_whitespace().nth(1).unwrap_or("").to_string();
                let (status, body) = match files.iter().find(|(p, _)| *p == path) {
                    Some((_, b)) => ("200 OK", b.clone()),
                    None => ("404 Not Found", b"no".to_vec()),
                };
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
            }
        });
        format!("http://127.0.0.1:{port}")
    }

    fn fresh(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-music-pin-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn entries(d: &Path) -> Vec<String> {
        std::fs::read_dir(d).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default()
    }

    /// A ZIP with one stored file per name, written by hand.
    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = Vec::new();
        let mut locals = Vec::new();
        for (name, data) in files {
            let n = name.as_bytes();
            locals.push(z.len());
            z.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            z.extend_from_slice(&(data.len() as u32).to_le_bytes());
            z.extend_from_slice(&(data.len() as u32).to_le_bytes());
            z.extend_from_slice(&(n.len() as u16).to_le_bytes());
            z.extend_from_slice(&0u16.to_le_bytes());
            z.extend_from_slice(n);
            z.extend_from_slice(data);
        }
        let cd = z.len();
        for ((name, data), local) in files.iter().zip(&locals) {
            let n = name.as_bytes();
            z.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02, 20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            z.extend_from_slice(&(data.len() as u32).to_le_bytes());
            z.extend_from_slice(&(data.len() as u32).to_le_bytes());
            z.extend_from_slice(&(n.len() as u16).to_le_bytes());
            z.extend_from_slice(&[0; 12]);
            z.extend_from_slice(&(*local as u32).to_le_bytes());
            z.extend_from_slice(n);
        }
        let cd_len = z.len() - cd;
        let count = (files.len() as u16).to_le_bytes();
        z.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, count[0], count[1], count[0], count[1]]);
        z.extend_from_slice(&(cd_len as u32).to_le_bytes());
        z.extend_from_slice(&(cd as u32).to_le_bytes());
        z.extend_from_slice(&[0, 0]);
        z
    }

    #[test]
    fn ffmpeg_is_checked_against_its_pin() {
        let z = zip_of(&[("ffmpeg-9.9/bin/ffmpeg.exe", b"MZ fake ffmpeg"), ("ffmpeg-9.9/bin/ffprobe.exe", b"MZ fake ffprobe")]);
        let sum = plume_update::sha256_hex(&z);
        let d = fresh("ffmpeg-ok");
        let base = serve(vec![("/f.zip", z.clone())], 1);
        install_ffmpeg(&format!("{base}/f.zip"), &sum, &d).unwrap();
        assert_eq!(std::fs::read(d.join("ffmpeg.exe")).unwrap(), b"MZ fake ffmpeg");
        assert_eq!(std::fs::read_to_string(d.join(FFMPEG_MARK)).unwrap(), sum);
        let d = fresh("ffmpeg-bad");
        let base = serve(vec![("/f.zip", z)], 1);
        let r = install_ffmpeg(&format!("{base}/f.zip"), &plume_update::sha256_hex(b"another archive"), &d);
        assert_eq!(r, Err(BAD_DOWNLOAD.to_string()));
        assert!(entries(&d).is_empty(), "left: {:?}", entries(&d));
    }

    /// The real yt-dlp downloads, once, by hand (about 40 MB from GitHub):
    /// `cargo test -p plume-music real_ytdlp_downloads -- --ignored --nocapture`. Into throwaway folders under %TEMP%;
    /// the programs are not run (the folder build's `--version` run of `install_folder` is left out); deleted at the end.
    #[test]
    #[ignore]
    fn real_ytdlp_downloads() {
        let t0 = std::time::Instant::now();
        // the folder build: the release's SUMS, the zip, its hash, unpacked where `ytdlp_dir()` expects it
        let sum = ytdlp_zip_sum(YTDLP_ZIP_URL);
        println!("SUMS line for yt-dlp_win.zip: {sum:?}");
        let zip = net::get_tool(YTDLP_ZIP_URL).unwrap();
        let got = plume_update::sha256_hex(&zip);
        let d = fresh("real-folder");
        let folder = d.join("yt-dlp_win");
        let matched = sum.as_deref() == Some(got.as_str());
        if matched {
            crate::zip::extract_all(&zip, &folder).unwrap();
        }
        let exe_in_folder = folder.join("yt-dlp.exe").is_file();
        println!("folder build: {} bytes, SHA-256 {got}, matches: {matched}, yt-dlp_win/yt-dlp.exe there: {exe_in_folder}, {:?}", zip.len(), t0.elapsed());
        let _ = std::fs::remove_dir_all(&d);
        // the one-file exe, through the app's own function
        let t1 = std::time::Instant::now();
        let d = fresh("real-exe");
        let r = install_exe(YTDLP_URL, &d);
        let len = std::fs::metadata(d.join("yt-dlp.exe")).map(|m| m.len()).unwrap_or(0);
        println!("one-file exe: {r:?}, yt-dlp.exe {len} bytes, {:?}", t1.elapsed());
        let _ = std::fs::remove_dir_all(&d);
        assert!(matched && exe_in_folder);
        assert_eq!(r, Ok(()));
        assert!(len > 1_000_000);
    }

    #[test]
    fn ytdlp_is_kept_only_when_its_release_lists_it() {
        let exe = b"MZ fake yt-dlp".to_vec();
        let sums = format!("{}  yt-dlp.exe\n", plume_update::sha256_hex(&exe));
        let d = fresh("exe-ok");
        let base = serve(vec![("/SHA2-256SUMS", sums.clone().into_bytes()), ("/yt-dlp.exe", exe.clone())], 2);
        install_exe(&format!("{base}/yt-dlp.exe"), &d).unwrap();
        assert_eq!(std::fs::read(d.join("yt-dlp.exe")).unwrap(), exe);
        // no list: nothing (the old code kept any "MZ" file over 1 MB)
        let d = fresh("exe-nosums");
        let base = serve(vec![("/yt-dlp.exe", exe.clone())], 2);
        assert_eq!(install_exe(&format!("{base}/yt-dlp.exe"), &d), Err(YTDLP_UNCHECKED.to_string()));
        assert!(entries(&d).is_empty());
        // other bytes than the listed ones: nothing
        let d = fresh("exe-other");
        let base = serve(vec![("/SHA2-256SUMS", sums.into_bytes()), ("/yt-dlp.exe", b"MZ something else".to_vec())], 2);
        assert_eq!(install_exe(&format!("{base}/yt-dlp.exe"), &d), Err(YTDLP_UNCHECKED.to_string()));
        assert!(entries(&d).is_empty());
    }
}

#[cfg(test)]
mod direct_tests {
    use super::*;
    use std::{
        io::{Read, Write},
        sync::atomic::AtomicUsize,
    };

    /// What was asked: the path, the first byte.
    type Asked = Arc<Mutex<Vec<(String, usize)>>>;

    /// A server of `size` known bytes that answers ranges. `/bad…` refuses from the second megabyte on, `/cut…` closes
    /// the line in the middle of its first two answers, `/gone…` refuses everything.
    fn serve(size: usize) -> (String, Asked) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        let asked: Asked = Default::default();
        let (log, cuts) = (asked.clone(), Arc::new(AtomicUsize::new(0)));
        std::thread::spawn(move || {
            for s in l.incoming() {
                let (Ok(mut s), log, cuts) = (s, log.clone(), cuts.clone()) else { return };
                std::thread::spawn(move || {
                    let (mut req, mut b) = (Vec::new(), [0u8; 1024]);
                    while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                        match s.read(&mut b) {
                            Ok(0) | Err(_) => return,
                            Ok(n) => req.extend_from_slice(&b[..n]),
                        }
                    }
                    let text = String::from_utf8_lossy(&req).to_string();
                    let path = text.split_whitespace().nth(1).unwrap_or("").to_string();
                    let range = text.lines().find_map(|l| l.strip_prefix("Range: bytes=")).unwrap_or("0-");
                    let (a, z) = range.split_once('-').unwrap();
                    let (a, z) = (a.parse::<usize>().unwrap(), z.trim().parse::<usize>().unwrap_or(size - 1).min(size - 1));
                    log.lock().unwrap().push((path.clone(), a));
                    // YouTube serves the first megabyte to a refused visitor, then nothing
                    let z = if path.starts_with("/bad") { z.min(1_000_000 - 1) } else { z };
                    if path.starts_with("/gone") || a > z {
                        let _ = s.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        return;
                    }
                    let body: Vec<u8> = (a..=z).map(byte).collect();
                    let head = format!("HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = s.write_all(head.as_bytes());
                    let cut = path.starts_with("/cut") && cuts.fetch_add(1, Ordering::SeqCst) < 2;
                    let _ = s.write_all(&body[..if cut { body.len() / 3 } else { body.len() }]);
                });
            }
        });
        (at, asked)
    }

    fn byte(i: usize) -> u8 {
        (i.wrapping_mul(2_654_435_761) >> 13) as u8
    }

    fn sound(url: String, len: usize) -> direct::Sound {
        direct::Sound { url, len: Some(len as u64), made: "1".into(), visitor: String::new() }
    }

    fn whole(f: &Path, size: usize) -> bool {
        std::fs::read(f).is_ok_and(|b| b.len() == size && b.iter().enumerate().all(|(i, x)| *x == byte(i)))
    }

    fn place(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-music-direct-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.join(tag)
    }

    const SIZE: usize = 2_500_000;

    /// Refused in the middle of a song, the download goes on at the same byte with another visitor's address.
    #[test]
    fn a_refused_download_goes_on_as_another_visitor() {
        let (at, asked) = serve(SIZE);
        let f = place("other");
        let mut given = Vec::new();
        let r = download_direct(sound(format!("{at}/bad"), SIZE), &f, &AtomicBool::new(false), &AtomicBool::new(false), &mut |_, n| {
            given.push(n);
            Some(sound(format!("{at}/good"), SIZE))
        });
        assert_eq!((r, given), (Ok(()), vec![1_000_000]));
        assert!(whole(&f, SIZE));
        assert_eq!(asked.lock().unwrap().last(), Some(&("/good".to_string(), 1_000_000)));
    }

    /// No other address, or addresses that are all refused: given up after a few, not asked for ever.
    #[test]
    fn a_download_refused_everywhere_ends() {
        let (at, asked) = serve(SIZE);
        let f = place("none");
        let mut n = 0;
        let mut again = |_: &direct::Sound, _: u64| {
            n += 1;
            Some(sound(format!("{at}/gone{n}"), SIZE))
        };
        let opened = AtomicBool::new(false);
        let r = download_direct(sound(format!("{at}/gone"), SIZE), &f, &AtomicBool::new(false), &opened, &mut again);
        assert_eq!(r, Err("HTTP 403".into()));
        assert_eq!((n, asked.lock().unwrap().len()), (ADDRESSES, ADDRESSES as usize + 1));
        // (nothing was written: yt-dlp finds no file in its way)
        assert!(!opened.load(Ordering::Acquire) && !f.exists());
        let r = download_direct(sound(format!("{at}/bad"), SIZE), &f, &AtomicBool::new(false), &opened, &mut |_, _| None);
        assert_eq!(r, Err("HTTP 403".into()));
    }

    /// The line cut twice: the rest is asked for, no byte is missing or written twice.
    #[test]
    fn a_cut_line_is_taken_up_again() {
        let (at, _) = serve(SIZE);
        let f = place("cut");
        let r = download_direct(sound(format!("{at}/cut"), SIZE), &f, &AtomicBool::new(false), &AtomicBool::new(false), &mut |_, _| None);
        assert_eq!(r, Ok(()));
        assert!(whole(&f, SIZE));
    }

    /// A song someone waits for has the line to itself: the others go on once it is there.
    #[test]
    fn other_downloads_wait_for_the_song_awaited() {
        *awaited() = Some("yt-awaited".into());
        let stop = AtomicBool::new(false);
        let t = Instant::now();
        let mut waited = Default::default();
        after_you("yt-awaited", &stop, &mut waited);
        assert!(t.elapsed() < Duration::from_millis(200));
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(300));
            *awaited() = None;
        });
        after_you("yt-other", &stop, &mut waited);
        assert!(t.elapsed() >= Duration::from_millis(280) && t.elapsed() < MANNERS);
        // (its patience is for the whole wait, not for each piece)
        *awaited() = Some("yt-awaited".into());
        let (mut spent, t) = (("yt-awaited".to_string(), MANNERS), Instant::now());
        after_you("yt-other", &stop, &mut spent);
        assert!(t.elapsed() < Duration::from_millis(200));
        *awaited() = None;
    }

    /// Nobody wants it any more: nothing is asked.
    #[test]
    fn a_stopped_download_stops() {
        let (at, _) = serve(SIZE);
        let r = download_direct(sound(format!("{at}/good"), SIZE), &place("stop"), &AtomicBool::new(true), &AtomicBool::new(false), &mut |_, _| None);
        assert_eq!(r, Err("stopped".into()));
    }
}
