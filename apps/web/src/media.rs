//! Téléchargement de vidéos / audio (YouTube et ~1 800 autres sites) via yt-dlp + FFmpeg.
//! Les deux outils (libres) sont téléchargés une seule fois, à la demande, dans %LOCALAPPDATA%\Plume\tools.
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Mutex, atomic::Ordering},
};
use tao::event_loop::EventLoopProxy;
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        Networking::WinInet::*,
        System::{
            Com::CoTaskMemFree,
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
            },
        },
        UI::Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    },
    core::{HSTRING, PCWSTR},
};

use crate::{DL_ID, Ev};

const NO_WINDOW: u32 = 0x0800_0000; // pas de console qui s'ouvre
const YTDLP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
/// The SHA-256 of every file of the same yt-dlp release, published with it: yt-dlp.exe is kept only when it matches.
const YTDLP_SUMS_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS";
// FFmpeg is pinned, the same in Plume Convert, Cut, Music and Web (they share the tools folder; a test in Plume
// Convert's tools.rs compares the four): FFmpeg 9.1 "essentials" by gyan.dev, at the address of that version, and the
// SHA-256 its publisher states for it. The bytes are checked in memory before anything is written or run. How to move
// to a later version: see apps/convert/src/tools.rs.
const FFMPEG_URL: &str = "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip";
const FFMPEG_SHA256: &str = "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd";
/// Written in the tools folder when ffmpeg.exe and ffprobe.exe came from the pinned archive (an older FFmpeg found
/// there without it is used until `renew` replaced it).
const FFMPEG_MARK: &str = "ffmpeg.pinned";
/// The FFmpeg archive is not the pinned one (translated in i18n.rs).
const BAD_DOWNLOAD: &str = "The downloaded file is not the expected one, so nothing was installed";
/// yt-dlp's release list of checksums could not be had, or does not match (translated in i18n.rs).
const YTDLP_UNCHECKED: &str = "yt-dlp could not be checked, so nothing was installed. Try again later.";
/// Largest download accepted (FFmpeg's archive is about 120 MB).
const MAX: usize = 400 * 1024 * 1024;

/// Téléchargements en cours (pour pouvoir les annuler).
static JOBS: Mutex<Option<HashMap<u32, (Child, Group)>>> = Mutex::new(None);

/// A program and everything it starts (yt-dlp runs its work in a second process, then FFmpeg): stopped together, and
/// at the latest when Plume Web ends, however it ends.
struct Group(HANDLE);
unsafe impl Send for Group {}
impl Group {
    fn of(c: &Child) -> Self {
        use std::os::windows::io::AsRawHandle;
        unsafe {
            let job = CreateJobObjectW(None, PCWSTR::null()).unwrap_or_default();
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let _ = SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as _, std::mem::size_of_val(&info) as u32);
            let _ = AssignProcessToJobObject(job, HANDLE(c.as_raw_handle()));
            Group(job)
        }
    }
    fn stop(&self) {
        unsafe {
            let _ = TerminateJobObject(self.0, 1);
        }
    }
}
impl Drop for Group {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// The person's Downloads folder, wherever they moved it (in the sandbox: its own).
pub fn downloads_dir() -> PathBuf {
    if let Some(d) = crate::setup::sandbox_downloads() {
        return d;
    }
    let known = unsafe {
        SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok().map(|p| {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as _));
            PathBuf::from(s)
        })
    };
    known.filter(|p| p.is_dir()).or_else(|| std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join("Downloads"))).unwrap_or_else(std::env::temp_dir)
}

pub fn tools_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join(r"Plume\tools")
}
fn ytdlp() -> PathBuf {
    tools_dir().join("yt-dlp.exe")
}
fn ffmpeg() -> PathBuf {
    tools_dir().join("ffmpeg.exe")
}
pub fn have_ytdlp() -> bool {
    ytdlp().exists()
}
pub fn have_ffmpeg() -> bool {
    ffmpeg().exists()
}

/// Poignée WinINet, fermée automatiquement.
struct H(*mut core::ffi::c_void);
impl Drop for H {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = InternetCloseHandle(self.0);
            }
        }
    }
}

/// GET en mémoire par WinINet (proxy de Windows, sans cache ni cookies), redirections suivies : rien n'est écrit
/// sur le disque avant d'avoir été vérifié.
fn fetch(url: &str) -> Result<Vec<u8>, String> {
    match get(url, INTERNET_FLAG_RELOAD, MAX)? {
        Got::Body(b) => Ok(b),
        Got::Moved(_) => Err("HTTP 302".into()),
    }
}

/// What one request gives.
pub enum Got {
    Body(Vec<u8>),
    /// the address it sends to instead
    Moved(String),
}

/// One request, whose redirection is not followed but told; never the Windows session's sign-in.
pub fn get_once(url: &str, max: usize) -> Result<Got, String> {
    get(url, INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_AUTO_REDIRECT | INTERNET_FLAG_NO_AUTH, max)
}

fn get(url: &str, extra: u32, max: usize) -> Result<Got, String> {
    unsafe {
        let net = H(InternetOpenW(
            &HSTRING::from("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Plume"),
            INTERNET_OPEN_TYPE_PRECONFIG.0,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if net.0.is_null() {
            return Err("network unavailable".into());
        }
        for opt in [INTERNET_OPTION_CONNECT_TIMEOUT, INTERNET_OPTION_SEND_TIMEOUT, INTERNET_OPTION_RECEIVE_TIMEOUT] {
            let ms = 30_000u32;
            let _ = InternetSetOptionW(Some(net.0 as *const _), opt, Some(&ms as *const u32 as *const _), 4);
        }
        let flags = extra | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_NO_UI | INTERNET_FLAG_NO_COOKIES;
        let req = H(InternetOpenUrlW(net.0, &HSTRING::from(url), None, flags, None));
        if req.0.is_null() {
            return Err("cannot reach the download server".into());
        }
        let (mut status, mut len) = (0u32, 4u32);
        let _ = HttpQueryInfoW(req.0, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, Some(&mut status as *mut u32 as _), &mut len, None);
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let mut to = [0u16; 2100];
            let mut len = std::mem::size_of_val(&to) as u32;
            HttpQueryInfoW(req.0, HTTP_QUERY_LOCATION, Some(to.as_mut_ptr() as _), &mut len, None).map_err(|e| e.message())?;
            let (mut full, mut n) = ([0u16; 2100], 2100u32);
            let to = PCWSTR(to.as_ptr());
            InternetCombineUrlW(&HSTRING::from(url), to, windows::core::PWSTR(full.as_mut_ptr()), &mut n, 0).map_err(|e| e.message())?;
            return Ok(Got::Moved(String::from_utf16_lossy(&full[..n as usize])));
        }
        if status != 200 {
            return Err(format!("HTTP {status}"));
        }
        let (mut total, mut len) = (0u32, 4u32);
        let _ = HttpQueryInfoW(req.0, HTTP_QUERY_CONTENT_LENGTH | HTTP_QUERY_FLAG_NUMBER, Some(&mut total as *mut u32 as _), &mut len, None);
        let (mut out, mut buf) = (Vec::new(), vec![0u8; 256 * 1024]);
        loop {
            let mut n = 0u32;
            InternetReadFile(req.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n).map_err(|e| e.message().to_string())?;
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n as usize]);
            if out.len() > max {
                return Err("download too large".into());
            }
        }
        if total > 0 && out.len() < total as usize {
            return Err("download cut short".into());
        }
        Ok(Got::Body(out))
    }
}

/// Le SHA-256 que la liste `SHA2-256SUMS` d'une version de yt-dlp donne pour `file` (« <hash>  <fichier> »).
fn release_sum(sums: &str, file: &str) -> Option<String> {
    sums.lines()
        .find_map(|l| l.split_once("  ").filter(|(_, f)| f.trim() == file).map(|(h, _)| h.trim().to_ascii_lowercase()))
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// yt-dlp.exe, gardé seulement s'il correspond à la liste de sommes de sa version. Sans cette liste (réseau, GitHub
/// indisponible) ou s'il n'y correspond pas, rien n'est installé : on réessaiera plus tard.
fn install_ytdlp_from(exe_url: &str, sums_url: &str, dir: &Path) -> Result<(), String> {
    let unchecked = || crate::i18n::tr(YTDLP_UNCHECKED).to_string();
    let sums = fetch(sums_url).map_err(|_| unchecked())?;
    let want = release_sum(&String::from_utf8_lossy(&sums), "yt-dlp.exe").ok_or_else(unchecked)?;
    let data = fetch(exe_url)?;
    if plume_update::sha256_hex(&data) != want {
        return Err(unchecked());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join("yt-dlp.exe.part");
    if let Err(e) = std::fs::write(&tmp, data).and_then(|_| std::fs::rename(&tmp, dir.join("yt-dlp.exe"))) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(())
}

/// FFmpeg épinglé : l'archive est vérifiée en mémoire avant que rien ne soit écrit ; seuls les programmes qui
/// manquent en sont tirés (un FFmpeg plus ancien déjà là sert en attendant `renew`).
fn install_ffmpeg_from(url: &str, sha256: &str, dir: &Path) -> Result<(), String> {
    let data = fetch(url)?;
    if !plume_update::sha256_hex(&data).eq_ignore_ascii_case(sha256) {
        return Err(crate::i18n::tr(BAD_DOWNLOAD).into());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let missing: Vec<&str> = ["ffmpeg.exe", "ffprobe.exe"].into_iter().filter(|n| !dir.join(n).is_file()).collect();
    crate::ext::unzip_only(&data, dir, &missing)?;
    if !dir.join("ffmpeg.exe").is_file() {
        return Err(crate::i18n::tr("ffmpeg.exe is not in the download").into());
    }
    if missing.len() == 2 {
        let _ = std::fs::write(dir.join(FFMPEG_MARK), sha256);
    }
    Ok(())
}

/// Installe yt-dlp (et FFmpeg si demandé). Bloquant : à appeler dans un fil.
pub fn install(with_ffmpeg: bool, p: &EventLoopProxy<Ev>) -> Result<(), String> {
    let dir = tools_dir();
    // one program at a time (Plume Suite, Music, Convert, Cut share the folder): the one that waited finds the tool
    // there and does not download it again
    let lock = |tool: &str| plume_update::tools::lock(&dir, tool, &mut || {}).map_err(|e| e.to_string());
    if !have_ytdlp() {
        let _ = p.send_event(Ev::Media(json!({"state": "installing", "tool": "yt-dlp"})));
        let _held = lock("yt-dlp")?;
        if !have_ytdlp() {
            install_ytdlp_from(YTDLP_URL, YTDLP_SUMS_URL, &dir)?;
        }
    }
    if with_ffmpeg && !have_ffmpeg() {
        let _ = p.send_event(Ev::Media(json!({"state": "installing", "tool": "FFmpeg"})));
        let _held = lock("ffmpeg")?;
        if !have_ffmpeg() {
            install_ffmpeg_from(FFMPEG_URL, FFMPEG_SHA256, &dir)?;
        }
    }
    Ok(())
}

fn cmd() -> Command {
    let mut c = Command::new(ytdlp());
    c.creation_flags(NO_WINDOW).stdin(Stdio::null()).arg("--encoding").arg("utf-8").arg("--no-playlist");
    if have_ffmpeg() {
        c.arg("--ffmpeg-location").arg(tools_dir());
    }
    c
}

/// How yt-dlp may ask YouTube: as usual, by IPv4 only (whole ranges of IPv6 are refused), then with the script of its
/// player run by QuickJS, another client (about 15 s more).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Usual,
    Ipv4,
    Script,
}

/// The ways to try for `url`, in order. The next one only after a refusal (`refused`).
fn ways(url: &str, script: bool) -> Vec<Way> {
    let host = crate::import::host_of(url);
    let youtube = ["youtube.com", "youtu.be", "youtube-nocookie.com"].iter().any(|d| host.strip_suffix(d).is_some_and(|r| r.is_empty() || r.ends_with('.')));
    match (youtube, script) {
        (false, _) => vec![Way::Usual],
        (true, false) => vec![Way::Usual, Way::Ipv4],
        (true, true) => vec![Way::Usual, Way::Ipv4, Way::Script],
    }
}

/// The site refuses this PC or this way of asking, not the video.
fn refused(err: &str) -> bool {
    err.contains("HTTP Error 403") || err.contains("not a bot")
}

fn quickjs() -> PathBuf {
    tools_dir().join(plume_update::tools::QUICKJS.names[0])
}

fn way_args(way: Way) -> Vec<std::ffi::OsString> {
    match way {
        Way::Usual => vec![],
        Way::Ipv4 => vec!["--force-ipv4".into()],
        Way::Script => {
            let mut js = std::ffi::OsString::from("quickjs:");
            js.push(quickjs());
            vec!["--js-runtimes".into(), js, "--extractor-args".into(), "youtube:player_client=default,-visionos".into()]
        }
    }
}

/// `ask` with each way until one is not refused: the last answer.
fn each_way<T>(url: &str, mut ask: impl FnMut(Way) -> T, refusal: impl Fn(&T) -> bool) -> T {
    let mut l = ways(url, quickjs().is_file()).into_iter();
    let mut last = ask(l.next().unwrap_or(Way::Usual));
    for way in l {
        if !refusal(&last) {
            break;
        }
        last = ask(way);
    }
    last
}

/// Infos de la vidéo : titre, miniature, durée, liste complète des formats.
pub fn probe(url: &str) -> Result<Value, String> {
    each_way(url, |way| probe_by(url, way), |r| r.as_ref().is_err_and(|e| refused(e)))
}

fn probe_by(url: &str, way: Way) -> Result<Value, String> {
    let out =
        cmd().args(way_args(way)).args(["-J", "--no-warnings", "--", url]).stdout(Stdio::piped()).stderr(Stdio::piped()).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let line = err.lines().rev().find(|l| l.contains("ERROR")).unwrap_or("yt-dlp error");
        return Err(line.replace("ERROR: ", "").chars().take(300).collect());
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let formats: Vec<Value> = v["formats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["protocol"].as_str().is_none_or(|p| !p.contains("mhtml")))
        .map(|f| {
            let size = f["filesize"].as_f64().or(f["filesize_approx"].as_f64()).unwrap_or(0.0);
            json!({"id": f["format_id"], "ext": f["ext"], "res": f["resolution"], "h": f["height"], "fps": f["fps"],
                   "v": f["vcodec"].as_str().is_some_and(|c| c != "none"), "a": f["acodec"].as_str().is_some_and(|c| c != "none"),
                   "vc": f["vcodec"], "ac": f["acodec"], "abr": f["abr"], "size": size, "note": f["format_note"]})
        })
        .collect();
    let maxh = formats.iter().filter_map(|f| f["h"].as_u64()).max().unwrap_or(0);
    Ok(json!({"title": v["title"], "thumb": v["thumbnail"], "dur": v["duration"], "by": v["uploader"].as_str().or(v["channel"].as_str()),
              "site": v["extractor_key"], "url": v["webpage_url"].as_str().unwrap_or(url), "formats": formats, "maxh": maxh}))
}

/// Arguments yt-dlp selon le format choisi.
fn format_args(kind: &str, fmt: &str, h: u64) -> Vec<String> {
    let s = |x: &str| x.to_string();
    let audio = |codec: &str| vec![s("-f"), s("bestaudio/best"), s("-x"), s("--audio-format"), s(codec), s("--audio-quality"), s("0")];
    match kind {
        "mp3" | "wav" | "flac" | "opus" | "m4a" | "aac" | "ogg" => audio(if kind == "ogg" { "vorbis" } else { kind }),
        "mp4" => vec![
            s("-f"),
            format!("bv*[height<={h}][ext=mp4]+ba[ext=m4a]/bv*[height<={h}]+ba/b[height<={h}]/b"),
            s("--merge-output-format"),
            s("mp4"),
            s("--remux-video"),
            s("mp4"),
        ],
        "webm" => vec![s("-f"), format!("bv*[height<={h}][ext=webm]+ba[ext=webm]/bv*[height<={h}]+ba/b"), s("--merge-output-format"), s("webm")],
        "mkv" => vec![s("-f"), format!("bv*[height<={h}]+ba/b"), s("--merge-output-format"), s("mkv")],
        "mov" | "avi" => vec![s("-f"), format!("bv*[height<={h}]+ba/b"), s("--recode-video"), s(kind)],
        // format précis choisi dans la liste complète (vidéo seule → on ajoute la meilleure piste audio)
        _ => vec![s("-f"), if fmt.is_empty() { s("b") } else { format!("{fmt}+ba/{fmt}") }],
    }
}

/* ---------- Unfinished files ---------- */

/// The folders of unfinished files of this profile (setup.rs `OWN_FILES`): a download stopped with Plume Web is
/// cleaned at the next start.
pub const PARTS: &str = "media-parts.json";
static PARTS_FILE: Mutex<()> = Mutex::new(());

/// The start of the name of such a folder, followed by hexadecimal digits.
const PART_PREFIX: &str = ".plume-";

fn is_part(dir: &Path) -> bool {
    let hex = dir.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_prefix(PART_PREFIX));
    dir.is_absolute() && hex.is_some_and(|h| h.len() >= 8 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn parts_edit(file: &Path, change: impl FnOnce(&mut Vec<String>)) {
    let _held = PARTS_FILE.lock().unwrap_or_else(|e| e.into_inner());
    let mut l = parts_list(file);
    change(&mut l);
    if l.is_empty() {
        let _ = std::fs::remove_file(file);
    } else {
        crate::store::write(file, json!(l).to_string().as_bytes());
    }
}
fn parts_list(file: &Path) -> Vec<String> {
    let v = crate::store::json(file).good().unwrap_or_default();
    v.as_array().into_iter().flatten().filter_map(|d| d.as_str().map(String::from)).collect()
}

/// A folder of its own for the unfinished files of one download, in `home`: on the drive of the finished file, which
/// is then moved and not copied. Written in `file` before it is made.
fn part_open(file: &Path, home: &Path, id: u32) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(home)?;
    let dir = home.join(format!("{PART_PREFIX}{:x}{id:04x}", crate::now_ms()));
    parts_edit(file, |l| l.push(dir.to_string_lossy().into_owned()));
    std::fs::create_dir(&dir).inspect_err(|_| part_forget(file, &dir))?;
    Ok(dir)
}

fn part_forget(file: &Path, dir: &Path) {
    parts_edit(file, |l| l.retain(|d| Path::new(d) != dir));
}

/// Removes the folder of a download that ended. The programs that were stopped may hold its files a moment longer; what
/// cannot go now stays in `file` for the next start.
fn part_close(file: &Path, dir: &Path) {
    for wait in [0, 100, 300, 1000, 3000] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        match std::fs::remove_dir_all(dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {}
            _ => return part_forget(file, dir),
        }
    }
}

/// At the start of the browser, before any download: the folders left by a run that did not end by itself. A folder
/// whose drive is away waits for it.
pub fn sweep(file: &Path) {
    for d in parts_list(file) {
        let dir = Path::new(&d);
        if !is_part(dir) {
            part_forget(file, dir);
        } else if dir.parent().is_some_and(Path::is_dir) {
            part_close(file, dir);
        }
    }
}

/// Where yt-dlp writes: the finished file in `home`, everything before in `part`. (It ignores these folders when the
/// name given with -o is a whole path.)
fn place_args(home: &Path, part: &Path) -> Vec<std::ffi::OsString> {
    let at = |kind: &str, d: &Path| {
        let mut s = std::ffi::OsString::from(kind);
        s.push(d);
        s
    };
    vec!["--paths".into(), at("home:", home), "--paths".into(), at("temp:", part), "-o".into(), "%(title).120B [%(id)s].%(ext)s".into()]
}

/// Lance un téléchargement ; la progression arrive dans le panneau Téléchargements (celui des fenêtres InPrivate si
/// `private`).
pub fn start(url: String, kind: String, fmt: String, h: u64, title: String, private: bool, p: EventLoopProxy<Ev>) {
    let id = DL_ID.fetch_add(1, Ordering::Relaxed) + 1;
    let label = format!("{title} ({})", kind.to_uppercase());
    let _ = p.send_event(Ev::Dl(json!({"id": id, "name": label, "path": "", "url": url, "total": 0, "recv": 0, "state": "run", "media": true,
        "t": crate::now_ms(), "priv": private})));
    std::thread::spawn(move || {
        let send = move |v: Value| {
            let _ = p.send_event(Ev::Dl(v));
        };
        let (home, file) = (downloads_dir(), crate::tabs07::data_file(PARTS));
        let part = match part_open(&file, &home, id) {
            Ok(d) => d,
            Err(e) => return send(json!({"id": id, "state": "fail", "err": e.to_string()})),
        };
        let by = |way| {
            let mut c = cmd();
            c.args(way_args(way))
                .args(format_args(&kind, &fmt, if h == 0 { 4320 } else { h }))
                .args(["--newline", "--progress", "--quiet", "--no-warnings", "--no-mtime", "--windows-filenames", "--progress-template"])
                .arg("download:P|%(progress.downloaded_bytes)s|%(progress.total_bytes,progress.total_bytes_estimate)s")
                .args(["--print", "after_move:F|%(filepath)s"])
                .args(place_args(&home, &part))
                .arg("--")
                .arg(&url);
            run(id, c, label.clone(), send.clone())
        };
        let end = each_way(&url, by, |v| v["state"] == "fail" && v["err"].as_str().is_some_and(refused));
        send(end);
        part_close(&file, &part);
    });
}

/// Runs yt-dlp to its end (or until `cancel`), telling what it says of the download `id`; gives how it ended.
fn run(id: u32, mut c: Command, label: String, send: impl Fn(Value) + Clone + Send + 'static) -> Value {
    let mut child = match c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(ch) => ch,
        Err(e) => return json!({"id": id, "state": "fail", "err": e.to_string()}),
    };
    let out = child.stdout.take();
    let err = child.stderr.take();
    let group = Group::of(&child);
    JOBS.lock().unwrap().get_or_insert_with(HashMap::new).insert(id, (child, group));
    // la progression peut arriver sur stderr (mode --quiet) : on la lit des deux côtés
    let progress = move |r: &str| {
        let mut it = r.split('|').map(|x| x.trim().parse::<f64>().unwrap_or(0.0));
        let (got, tot) = (it.next().unwrap_or(0.0), it.next().unwrap_or(0.0));
        json!({"id": id, "recv": got as i64, "total": tot as i64})
    };
    let tell = send.clone();
    let errt = std::thread::spawn(move || {
        let mut last = None;
        for l in err.into_iter().flat_map(|e| BufReader::new(e).lines().map_while(Result::ok)) {
            if let Some(r) = l.strip_prefix("P|") {
                tell(progress(r));
            } else if l.contains("ERROR") {
                last = Some(l);
            }
        }
        last
    });
    let mut path = String::new();
    if let Some(o) = out {
        for line in BufReader::new(o).lines().map_while(Result::ok) {
            if let Some(r) = line.strip_prefix("P|") {
                send(progress(r));
            } else if let Some(f) = line.strip_prefix("F|") {
                path = f.trim().to_string();
            }
        }
    }
    let child = JOBS.lock().unwrap().as_mut().and_then(|m| m.remove(&id));
    let ok = child.map(|(mut c, _group)| c.wait().is_ok_and(|s| s.success())).unwrap_or(false);
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let name = Path::new(&path).file_name().map(|f| f.to_string_lossy().into_owned());
    let msg = if ok { Value::Null } else { json!(errt.join().ok().flatten().unwrap_or_else(|| "cancelled".into()).replace("ERROR: ", "")) };
    json!({"id": id, "state": if ok && !path.is_empty() { "done" } else { "fail" },
        "path": path, "name": name.unwrap_or(label), "recv": size, "total": size, "err": msg})
}

/// Annule un téléchargement média (renvoie false si ce n'en est pas un).
pub fn cancel(id: u32) -> bool {
    match JOBS.lock().unwrap().as_mut().and_then(|m| m.get_mut(&id)) {
        Some((c, group)) => {
            group.stop();
            let _ = c.kill();
            true
        }
        None => false,
    }
}

/// Mise à jour silencieuse de yt-dlp (YouTube change souvent) — au plus une fois par jour.
pub fn self_update() {
    if have_ytdlp() && update_due(&tools_dir().join("yt-dlp.updated")) {
        std::thread::spawn(|| {
            // (another Plume program is installing or updating it: not this time)
            let Ok(Some(_held)) = plume_update::tools::try_lock(&tools_dir(), "yt-dlp") else { return };
            let _ = Command::new(ytdlp()).creation_flags(NO_WINDOW).arg("-U").stdout(Stdio::null()).stderr(Stdio::null()).status();
        });
    }
}

/// The JavaScript runtime of yt-dlp when it is missing (2 MB), and the pinned FFmpeg in place of an older one: only for
/// somebody who already has these tools, on a thread. Once a day at most, not on a metered connection (`tools::renew`).
pub fn renew() {
    use plume_update::tools;
    let dir = tools_dir();
    let ffmpeg = tools::Pinned {
        tool: "ffmpeg",
        names: &["ffmpeg.exe", "ffprobe.exe"],
        check: &["-version"],
        mark: FFMPEG_MARK,
        url: FFMPEG_URL,
        sha256: FFMPEG_SHA256,
        older: &[],
    };
    let (js, ff) = (have_ytdlp() && !tools::QUICKJS.current(&dir), have_ffmpeg() && !ffmpeg.current(&dir));
    if !js && !ff || crate::setup::sandbox_downloads().is_some() {
        return; // (nothing to do, or a test: never GitHub from a test)
    }
    std::thread::spawn(move || {
        if js {
            let put = |b: &[u8], to: &Path| std::fs::write(to.join(tools::QUICKJS.names[0]), b).map_err(|e| e.to_string());
            let _ = tools::renew(&dir, &tools::QUICKJS, &mut fetch, &put);
        }
        if ff {
            let _ = tools::renew(&dir, &ffmpeg, &mut fetch, &|b, to| crate::ext::unzip_only(b, to, ffmpeg.names));
        }
    });
}

/// Whether a day has gone by since the date of the file `stamp`, which then becomes now. The time is written in it:
/// writing nothing in an empty file leaves its date as it was.
fn update_due(stamp: &Path) -> bool {
    let fresh = std::fs::metadata(stamp).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() < 86_400));
    if !fresh {
        let _ = std::fs::write(stamp, (crate::now_ms() / 1000).to_string());
    }
    !fresh
}

#[cfg(test)]
mod tests {
    use super::*;

    /// yt-dlp.exe works in a second process: stopping the first one alone left it running, and the download with it.
    #[test]
    fn a_stopped_download_stops_what_it_started() {
        use std::io::Read;
        // cmd → ping, whose output is the same pipe: it closes only when both are gone
        let mut c = Command::new("cmd").args(["/c", "ping -n 40 127.0.0.1"]).creation_flags(NO_WINDOW).stdout(Stdio::piped()).spawn().unwrap();
        let g = Group::of(&c);
        let mut out = c.stdout.take().unwrap();
        out.read_exact(&mut [0u8; 8]).unwrap(); // ping has started
        let t0 = std::time::Instant::now();
        g.stop();
        out.read_to_end(&mut vec![]).unwrap();
        assert!(t0.elapsed().as_secs() < 5);
        c.wait().unwrap();
    }

    /// Runs `script` (cmd) as yt-dlp would be, in a folder of its own of `home`, and gives the last event.
    fn pretend(id: u32, home: &Path, file: &Path, script: &str, then: impl FnOnce(&Path) + Send) -> Value {
        let part = part_open(file, home, id).unwrap();
        assert!(is_part(&part) && part.is_dir());
        assert_eq!(parts_list(file), [part.to_string_lossy()]);
        let (tx, rx) = std::sync::mpsc::channel();
        let mut c = Command::new("cmd");
        c.args(["/v:off", "/c", script]).env("PART", &part).env("HOME_DIR", home).creation_flags(NO_WINDOW).stdin(Stdio::null());
        std::thread::scope(|s| {
            s.spawn(|| {
                let send = move |v| {
                    let _ = tx.send(v);
                };
                let end = run(id, c, "label".into(), send.clone());
                send(end);
                part_close(file, &part);
            });
            then(&part);
        });
        rx.into_iter().last().unwrap()
    }

    #[test]
    fn a_download_leaves_only_its_finished_file() {
        let d = fresh("parts");
        let (home, file) = (d.join("Downloads"), d.join("media-parts.json"));
        let names = || std::fs::read_dir(&home).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect::<Vec<_>>();
        // stopped while it writes (a second process holds the unfinished file)
        let e = pretend(9001, &home, &file, "ping -n 40 127.0.0.1 > %PART%\\v.f137.mp4.part", |part| {
            let begun = part.join("v.f137.mp4.part");
            for _ in 0..500 {
                if begun.exists() && JOBS.lock().unwrap().as_ref().is_some_and(|m| m.contains_key(&9001)) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            assert!(begun.exists() && cancel(9001));
        });
        assert_eq!((e["state"].as_str(), e["err"].as_str()), (Some("fail"), Some("cancelled")));
        assert!(names().is_empty() && !file.exists(), "{:?}", names());
        // to its end: the finished file alone
        let script = "echo x> %PART%\\a.part& echo done> %PART%\\a.mp4& move %PART%\\a.mp4 %HOME_DIR%\\a.mp4 >nul& echo F^|%HOME_DIR%\\a.mp4";
        let e = pretend(9002, &home, &file, script, |_| {});
        assert_eq!((e["state"].as_str(), e["name"].as_str()), (Some("done"), Some("a.mp4")), "{e}");
        assert_eq!(names(), ["a.mp4"]);
        assert!(!file.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn unfinished_files_of_the_last_run_go_at_the_next_start() {
        let d = fresh("sweep");
        let (home, mine, other) = (d.join("Downloads"), d.join("a.json"), d.join("b.json"));
        let left = part_open(&mine, &home, 1).unwrap();
        std::fs::write(left.join("v.part"), b"x").unwrap();
        let running = part_open(&other, &home, 2).unwrap(); // (of another profile)
        let (own, away) = (home.join("holidays"), d.join("unplugged").join(".plume-19b5c0ffee0001"));
        std::fs::create_dir(&own).unwrap();
        parts_edit(&mine, |l| l.extend([own.to_string_lossy().into_owned(), away.to_string_lossy().into_owned()]));
        sweep(&mine);
        assert!(!left.exists() && running.is_dir() && own.is_dir());
        assert_eq!(parts_list(&mine), [away.to_string_lossy()], "waits for its drive");
        assert_eq!(parts_list(&other), [running.to_string_lossy()]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_refusal_of_youtube_is_asked_another_way() {
        let yt = "https://www.youtube.com/watch?v=x";
        assert_eq!(ways(yt, true), [Way::Usual, Way::Ipv4, Way::Script]);
        assert_eq!(ways("https://youtu.be/x", false), [Way::Usual, Way::Ipv4], "without QuickJS");
        for other in ["https://vimeo.com/1", "https://notyoutube.com/1", "https://youtube.com.example/1"] {
            assert_eq!(ways(other, true), [Way::Usual], "{other}");
        }
        assert!(refused("ERROR: unable to download video data: HTTP Error 403: Forbidden") && refused("Sign in to confirm you're not a bot"));
        assert!(!refused("cancelled") && !refused("Video unavailable") && !refused("HTTP Error 404: Not Found"));
        // asked again only when refused
        let asked = |url: &str, says: &[&'static str]| {
            let mut n = 0;
            let last = each_way(
                url,
                |_| {
                    n += 1;
                    says[n - 1]
                },
                |e| refused(e),
            );
            (n, last)
        };
        assert_eq!(asked(yt, &["HTTP Error 403", "fine"]), (2, "fine"));
        assert_eq!(asked(yt, &["Video unavailable"]), (1, "Video unavailable"));
        assert_eq!(asked("https://vimeo.com/1", &["HTTP Error 403"]), (1, "HTTP Error 403"));
    }

    #[test]
    fn ytdlp_updates_itself_once_a_day() {
        let d = fresh("stamp");
        std::fs::create_dir_all(&d).unwrap();
        let s = d.join("yt-dlp.updated");
        assert!(update_due(&s) && !update_due(&s));
        // an empty one, as versions up to 2.3.0 wrote it, of two days ago
        std::fs::write(&s, b"").unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 86_400);
        std::fs::File::options().write(true).open(&s).unwrap().set_modified(old).unwrap();
        assert!(update_due(&s) && !update_due(&s));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A local HTTP server answering each path it is given (one request per entry, in any order); a path not
    /// listed gets a 404.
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
                let found = files.iter().find(|(p, _)| *p == path).map(|(_, b)| b.clone());
                let (status, body) = match found {
                    Some(b) => ("200 OK", b),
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
        let d = std::env::temp_dir().join(format!("plume-web-tools-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// A ZIP with stored files, written by hand.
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
        let d = fresh("ffmpeg");
        let base = serve(vec![("/f.zip", z.clone())], 1);
        install_ffmpeg_from(&format!("{base}/f.zip"), &sum, &d).unwrap();
        assert_eq!(std::fs::read(d.join("ffmpeg.exe")).unwrap(), b"MZ fake ffmpeg");
        assert_eq!(std::fs::read(d.join("ffprobe.exe")).unwrap(), b"MZ fake ffprobe");
        assert_eq!(std::fs::read_to_string(d.join(FFMPEG_MARK)).unwrap(), sum);
        std::fs::remove_dir_all(&d).unwrap();
        let base = serve(vec![("/f.zip", z)], 1);
        let r = install_ffmpeg_from(&format!("{base}/f.zip"), &plume_update::sha256_hex(b"another archive"), &d);
        assert_eq!(r, Err(BAD_DOWNLOAD.to_string()));
        assert!(!d.exists(), "nothing kept");
    }

    /// The real yt-dlp.exe download, once, by hand (about 18 MB from GitHub):
    /// `cargo test -p plume real_ytdlp_download -- --ignored --nocapture`. Into a throwaway folder under %TEMP%; the
    /// program is not run; deleted at the end.
    #[test]
    #[ignore]
    fn real_ytdlp_download() {
        let t0 = std::time::Instant::now();
        let sums = fetch(YTDLP_SUMS_URL).unwrap();
        let text = String::from_utf8_lossy(&sums);
        println!("SUMS: {} bytes, CR in it: {}, first line: {:?}", sums.len(), text.contains('\r'), text.lines().next());
        println!("yt-dlp.exe listed as: {:?}", release_sum(&text, "yt-dlp.exe"));
        let d = fresh("real-exe");
        let r = install_ytdlp_from(YTDLP_URL, YTDLP_SUMS_URL, &d);
        let len = std::fs::metadata(d.join("yt-dlp.exe")).map(|m| m.len()).unwrap_or(0);
        println!("result {r:?}, yt-dlp.exe {len} bytes, {:?}", t0.elapsed());
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(r, Ok(()));
        assert!(len > 1_000_000 && !d.exists());
    }

    #[test]
    fn ytdlp_is_kept_only_when_its_release_lists_it() {
        let exe = b"MZ fake yt-dlp".to_vec();
        let sums = format!("{}  yt-dlp.exe\n{}  yt-dlp_win.zip\n", plume_update::sha256_hex(&exe), plume_update::sha256_hex(b"zip"));
        // listed and matching: kept
        let d = fresh("ytdlp-ok");
        let base = serve(vec![("/SHA2-256SUMS", sums.clone().into_bytes()), ("/yt-dlp.exe", exe.clone())], 2);
        install_ytdlp_from(&format!("{base}/yt-dlp.exe"), &format!("{base}/SHA2-256SUMS"), &d).unwrap();
        assert_eq!(std::fs::read(d.join("yt-dlp.exe")).unwrap(), exe);
        std::fs::remove_dir_all(&d).unwrap();
        // the list cannot be had: nothing installed, "try again later"
        let d = fresh("ytdlp-nosums");
        let base = serve(vec![("/yt-dlp.exe", exe.clone())], 2);
        assert_eq!(install_ytdlp_from(&format!("{base}/yt-dlp.exe"), &format!("{base}/SHA2-256SUMS"), &d), Err(YTDLP_UNCHECKED.to_string()));
        assert!(!d.exists());
        // another file than the one listed: nothing installed
        let d = fresh("ytdlp-other");
        let base = serve(vec![("/SHA2-256SUMS", sums.into_bytes()), ("/yt-dlp.exe", b"MZ something else".to_vec())], 2);
        assert_eq!(install_ytdlp_from(&format!("{base}/yt-dlp.exe"), &format!("{base}/SHA2-256SUMS"), &d), Err(YTDLP_UNCHECKED.to_string()));
        assert!(!d.exists());
        assert_eq!(release_sum("abc  yt-dlp.exe\n", "yt-dlp.exe"), None, "not a SHA-256");
    }
}
