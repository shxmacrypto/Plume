//! The tools some apps need (FFmpeg, yt-dlp): fetched right after the app is installed from this window, so the
//! person does not meet a second download when the app first opens.
//!
//! The hub knows no address and no checksum: it runs the app's own windowless `--install-tools` (the app's download
//! code, with its integrity check; lines and exit codes in plume_update::tools), first with `--check` to learn what
//! is missing. Only after a click on Install here: a quiet install (PlumeSetup.exe --install, winget, an update)
//! downloads nothing. On a metered connection nothing starts without a second click. What fails or is interrupted
//! (the window closed meanwhile) is left to the app, which fetches its tools when it needs them, as before; the card
//! says so and offers to try again. Two fetches at once (Music then Cut, or the hub and the open app) wait for each
//! other through the tools folder's lock: each tool comes once.

use crate::apps::{self, ALL, App, COUNT};
use plume_update::tools::{self as shared, Line};
use std::{
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
};

/// The apps that fetch tools with `--install-tools`. Plume Web's video download (one of its menus) asks for its
/// tools when it is first used, as before: most people never use it, and its 140 MB are not fetched with the browser.
pub fn has_tools(app: App) -> bool {
    matches!(app, App::Music | App::Convert | App::Cut)
}

/// Where an app's tools are.
#[derive(Clone, Debug, PartialEq)]
pub enum Fetch {
    /// Asking the app what is missing.
    Checking,
    /// Getting `tool`; `waiting`: another program is fetching it (its percent then comes from that one, if it is
    /// another card of this window).
    Getting { tool: String, percent: Option<u32>, waiting: bool },
    /// A metered connection: nothing was started; `tools` (about `mb` MB) wait for a click.
    Metered { tools: Vec<String>, mb: u32 },
    /// Not fetched; the app will fetch them itself when it needs them.
    Failed { tools: Vec<String>, why: Why },
}

impl Fetch {
    /// The app's command is running.
    pub fn running(&self) -> bool {
        matches!(self, Fetch::Checking | Fetch::Getting { .. })
    }
}

/// Why the tools are not there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Offline,
    Refused,
    Disk,
    /// Not finished: the window was closed during the download (seen at its next opening).
    Unfinished,
    Other,
}

pub fn why_of(code: i32) -> Why {
    match code {
        shared::EXIT_NET => Why::Offline,
        shared::EXIT_CHECK => Why::Refused,
        shared::EXIT_DISK => Why::Disk,
        shared::EXIT_STOPPED => Why::Unfinished,
        _ => Why::Other,
    }
}

/// A tool's name as people know it.
pub fn shown(tool: &str) -> &str {
    match tool {
        "ffmpeg" => "FFmpeg",
        other => other,
    }
}

pub fn names(tools: &[String]) -> String {
    tools.iter().map(|t| shown(t)).collect::<Vec<_>>().join(", ")
}

/// What the card says (its line under the name, instead of what the app does), in the window's language (`tr`:
/// `pages::tr`; the tests read the English).
pub fn line(app: App, f: &Fetch, borrowed: Option<u32>, tr: fn(&'static str) -> &'static str) -> Option<String> {
    use crate::i18n::fill;
    let name = app.name();
    Some(match f {
        Fetch::Checking => return None,
        Fetch::Getting { tool, percent, .. } => {
            let getting = match percent.or(borrowed) {
                Some(p) => fill(tr("Getting {tool}… {p} %"), &[("tool", shown(tool)), ("p", &p.to_string())]),
                None => fill(tr("Getting {tool}…"), &[("tool", shown(tool))]),
            };
            format!("{getting} · {}", fill(tr("You can already open {app}."), &[("app", name)]))
        }
        Fetch::Metered { tools, mb } => fill(
            tr("{app} needs {tools} (about {n} MB). You are on a metered connection: download now?"),
            &[("app", name), ("tools", &names(tools)), ("n", &mb.to_string())],
        ),
        Fetch::Failed { tools, why } => {
            let first = match why {
                Why::Unfinished => fill(tr("{tools}: not downloaded yet."), &[("tools", &names(tools))]),
                _ => {
                    let reason = match why {
                        Why::Offline => tr("connection problem"),
                        Why::Refused => tr("the file was not the expected one"),
                        Why::Disk => tr("the disk is full or cannot be written"),
                        _ => tr("something went wrong"),
                    };
                    fill(tr("{tools}: download failed ({why})."), &[("tools", names(tools).as_str()), ("why", reason)])
                }
            };
            format!("{first} {}", fill(tr("{app} will fetch what it needs when you use it."), &[("app", name)]))
        }
    })
}

// ───────────────────────── what is left to do ─────────────────────────

/// The apps whose tools were asked for here and are not all there yet (interrupted, refused, metered): their card
/// says so at the next opening of the window. One key per line, in the hub's data folder.
fn pending_file() -> PathBuf {
    apps::data_dir().join("tools-pending")
}

pub fn pending() -> Vec<App> {
    let text = std::fs::read_to_string(pending_file()).unwrap_or_default();
    ALL.into_iter().filter(|a| text.lines().any(|l| l.trim() == a.key())).collect()
}

pub fn set_pending(app: App, on: bool) {
    let mut now = pending();
    now.retain(|a| *a != app);
    if on {
        now.push(app);
    }
    let file = pending_file();
    if now.is_empty() {
        let _ = std::fs::remove_file(file);
    } else {
        let _ = std::fs::create_dir_all(apps::data_dir());
        let _ = std::fs::write(file, now.iter().map(|a| format!("{}\n", a.key())).collect::<String>());
    }
}

// ───────────────────────── the app's command ─────────────────────────

const NO_WINDOW: u32 = 0x0800_0000;

fn command(app: App, args: &[&str]) -> Command {
    let mut c = Command::new(app.exe());
    c.arg("--install-tools").args(args).current_dir(apps::install_dir()).creation_flags(NO_WINDOW);
    c
}

/// The first version of these apps that knows `--install-tools`: an older one (an app not updated yet, or after going
/// back a version) would open its window instead. No version to read (a development build): it knows it.
const SINCE: &str = "1.9.1";

fn knows_the_command(version: Option<&str>) -> bool {
    version.is_none_or(|v| !plume_update::newer(SINCE, v))
}

/// What is missing, with the size of each download (`--install-tools --check`). Err: the app could not tell.
pub fn missing(app: App) -> Result<Vec<(String, u32)>, String> {
    if !knows_the_command(plume_update::file_version(&app.exe()).as_deref()) {
        return Err("this version fetches its tools itself".into());
    }
    let out = command(app, &["--check"]).stdin(Stdio::null()).stderr(Stdio::null()).output().map_err(|e| e.to_string())?;
    let found: Vec<(String, u32)> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| match shared::parse(l) {
            Some(Line::Missing { tool, mb }) => Some((tool, mb)),
            _ => None,
        })
        .collect();
    match out.status.code() {
        Some(shared::EXIT_DONE) => Ok(Vec::new()),
        Some(shared::EXIT_MISSING) if !found.is_empty() => Ok(found),
        code => Err(format!("--install-tools --check: {code:?}")),
    }
}

/// Runs `--install-tools --hub`: every line as it comes, then the exit code. Its standard input stays open as long
/// as this window lives: closed (or ended in any other way), the app's command stops, between two writes.
pub fn fetch(app: App, on_line: &mut dyn FnMut(Line)) -> i32 {
    let mut child = match command(app, &["--hub"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
        Ok(c) => c,
        Err(_) => return shared::EXIT_OTHER,
    };
    // (held until the end: dropping it would stop the command)
    let _input = child.stdin.take();
    if let Some(out) = child.stdout.take() {
        for l in BufReader::new(out).lines().map_while(Result::ok) {
            if let Some(line) = shared::parse(&l) {
                on_line(line);
            }
        }
    }
    child.wait().ok().and_then(|s| s.code()).unwrap_or(shared::EXIT_OTHER)
}

/// The fetch state of each card, as the test hook reports it.
#[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
pub fn report(all: &[Option<Fetch>; COUNT]) -> serde_json::Value {
    use serde_json::json;
    serde_json::Value::Array(
        all.iter()
            .map(|f| match f {
                None => serde_json::Value::Null,
                Some(Fetch::Checking) => json!({ "kind": "checking" }),
                Some(Fetch::Getting { tool, percent, waiting }) => json!({ "kind": "getting", "tool": tool, "percent": percent, "waiting": waiting }),
                Some(Fetch::Metered { tools, mb }) => json!({ "kind": "metered", "tools": tools, "mb": mb }),
                Some(Fetch::Failed { tools, why }) => json!({ "kind": "failed", "tools": tools, "why": format!("{why:?}") }),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An app from before 1.9.1 is never started with a command it does not know.
    #[test]
    fn only_the_versions_that_know_it() {
        assert!(!knows_the_command(Some("1.9.0")) && !knows_the_command(Some("1.8.1")));
        assert!(knows_the_command(Some("1.9.1")) && knows_the_command(Some("1.10.0")) && knows_the_command(Some("2.0.0")) && knows_the_command(None));
    }

    #[test]
    fn which_apps_fetch_tools() {
        let with: Vec<&str> = ALL.into_iter().filter(|a| has_tools(*a)).map(|a| a.key()).collect();
        assert_eq!(with, ["music", "convert", "cut"]);
    }

    #[test]
    fn exit_codes_and_names() {
        assert_eq!(why_of(2), Why::Offline);
        assert_eq!(why_of(3), Why::Refused);
        assert_eq!(why_of(4), Why::Disk);
        assert_eq!(why_of(5), Why::Unfinished);
        assert_eq!(why_of(1), Why::Other);
        assert_eq!(why_of(-1), Why::Other);
        assert_eq!(names(&["yt-dlp".into(), "ffmpeg".into()]), "yt-dlp, FFmpeg");
    }

    fn en(s: &'static str) -> &'static str {
        s
    }

    #[test]
    fn what_the_card_says() {
        let get = |p: Option<u32>| Fetch::Getting { tool: "ffmpeg".into(), percent: p, waiting: p.is_none() };
        assert_eq!(line(App::Cut, &get(Some(45)), None, en).unwrap(), "Getting FFmpeg… 45 % · You can already open Plume Cut.");
        // waiting for another card's download: its percent
        assert_eq!(line(App::Cut, &get(None), Some(30), en).unwrap(), "Getting FFmpeg… 30 % · You can already open Plume Cut.");
        assert_eq!(line(App::Cut, &get(None), None, en).unwrap(), "Getting FFmpeg… · You can already open Plume Cut.");
        assert!(line(App::Cut, &Fetch::Checking, None, en).is_none());
        let m = Fetch::Metered { tools: vec!["yt-dlp".into(), "ffmpeg".into()], mb: 145 };
        assert_eq!(line(App::Music, &m, None, en).unwrap(), "Plume Music needs yt-dlp, FFmpeg (about 145 MB). You are on a metered connection: download now?");
        let f = |why| Fetch::Failed { tools: vec!["ffmpeg".into()], why };
        assert_eq!(
            line(App::Cut, &f(Why::Offline), None, en).unwrap(),
            "FFmpeg: download failed (connection problem). Plume Cut will fetch what it needs when you use it."
        );
        assert_eq!(line(App::Cut, &f(Why::Unfinished), None, en).unwrap(), "FFmpeg: not downloaded yet. Plume Cut will fetch what it needs when you use it.");
        for why in [Why::Refused, Why::Disk, Why::Other] {
            assert!(line(App::Cut, &f(why), None, en).unwrap().contains("download failed ("), "{why:?}");
        }
    }
}
