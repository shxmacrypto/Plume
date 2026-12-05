//! Today, without drawing: which `today.json` files to read, how a line is judged (a stale "playing" is a "last
//! played", a past event is dropped), how the lines are ordered (happening now, then coming up, then earlier, then
//! the rest), and what is read from Windows (free space on the system disk, the processes still alive).

use crate::apps::{ALL, App, COUNT};
use plume_ui::today::{self, Kind, Line, Today};
use std::path::PathBuf;

/// The apps whose folder is read: only those that publish a line. Plume Passwords is never one of them, and its folder
/// is never read.
pub const PUBLISHERS: [App; 9] = [App::Music, App::Calendar, App::Backup, App::Mail, App::Drop, App::Viewer, App::Notepad, App::Cut, App::Convert];

/// A song paused longer than this is said "last played" (a paused player left open overnight).
const PAUSED_FOR: i64 = 6 * 3600;
/// A song still "playing" this long after it should have ended is said "last played" (the app hangs).
const LATE: i64 = 120;
/// The last song played is shown for a week.
const PLAYED_FOR: i64 = 7 * 86_400;
/// Below this free space (bytes), or this share of the disk, the system disk is "low".
pub const LOW_BYTES: u64 = 10 * 1024 * 1024 * 1024;
pub const LOW_SHARE: f64 = 0.10;

/// An app's data folder (`%LOCALAPPDATA%\Plume\<App>`).
pub fn folder(app: App) -> PathBuf {
    let plume = crate::apps::data_dir().parent().map(PathBuf::from).unwrap_or_default();
    plume.join(app.name().trim_start_matches("Plume "))
}

/// What was read on the PC, at one moment.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// Per app (its place in `ALL`): its file, and whether the process that wrote it still runs.
    pub files: Vec<(usize, Today, bool)>,
    /// Free and total bytes of the system disk, and its name ("C:").
    pub disk: Option<(u64, u64, String)>,
    pub now: i64,
    /// local = UTC + offset (seconds).
    pub offset: i64,
}

/// When it happens, for the order of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    Now,
    Soon,
    Past,
    /// Not news: the free space when it is fine, "everything is up to date".
    Info,
}

impl Phase {
    /// (for the test hook's `page`)
    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    pub fn name(self) -> &'static str {
        match self {
            Phase::Now => "now",
            Phase::Soon => "soon",
            Phase::Past => "past",
            Phase::Info => "info",
        }
    }
}

/// What a row says.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// An app's line (judged: a stale "playing" became "played").
    App(Line),
    /// Free space on the system disk (Plume Clean's line, read by the hub itself).
    Disk {
        free: u64,
        total: u64,
        drive: String,
        low: bool,
    },
    /// Plume Suite itself: a version to install (its tag, and the download's percent when it runs), or up to date.
    Update(String, Option<u32>),
    UpToDate,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The app (its place in `ALL`); None: Plume Suite itself.
    pub app: Option<usize>,
    pub what: What,
    pub phase: Phase,
    /// The moment it is ordered by.
    pub at: i64,
    /// Said in the warning colour (a failed backup, a low disk, a reminder that rang).
    pub warn: bool,
}

impl Row {
    /// What a click passes to the app (never a switch).
    pub fn arg(&self) -> Option<&str> {
        match &self.what {
            What::App(l) => l.arg.as_deref().filter(|a| safe_arg(a)),
            _ => None,
        }
    }
}

/// An argument from a file is only a value (a project's path), never a switch of the app (`--unregister`, `/x`).
pub fn safe_arg(a: &str) -> bool {
    let a = a.trim();
    !a.is_empty() && !a.starts_with('-') && !a.starts_with('/') && !a.contains('"')
}

/// The local day of an instant.
fn day(t: i64, offset: i64) -> i64 {
    (t + offset).div_euclid(86_400)
}

/// The first line of an app's file that still holds, judged at `now`: its phase, its moment, and the warning colour.
pub fn judge(t: &Today, alive: bool, now: i64, offset: i64) -> Option<(Line, Phase, i64, bool)> {
    for line in &t.lines {
        let mut l = line.clone();
        let written = t.written.min(now);
        if l.kind.live() && !alive {
            match l.kind {
                // the player is gone: the song stopped when it was due to end, or at the latest when the file was written
                Kind::MusicPlaying => {
                    l.kind = Kind::MusicPlayed;
                    l.at = Some(l.until.filter(|u| *u <= now).unwrap_or(written).max(l.at.unwrap_or(0)).min(now));
                }
                Kind::MusicPaused => {
                    l.kind = Kind::MusicPlayed;
                    l.at = Some(l.at.unwrap_or(written).min(now));
                }
                _ => continue,
            }
        }
        if l.kind == Kind::MusicPlaying && l.until.is_some_and(|u| u + LATE < now) {
            l.kind = Kind::MusicPlayed;
            l.at = l.until;
        }
        if l.kind == Kind::MusicPaused && now - l.at.unwrap_or(written) > PAUSED_FOR {
            l.kind = Kind::MusicPlayed;
        }
        let at = l.at.unwrap_or(written);
        let today = day(now, offset);
        let judged = match l.kind {
            Kind::MusicPlaying | Kind::MusicPaused | Kind::BackupRunning | Kind::ViewerConnected | Kind::CutExporting | Kind::ConvertRunning => {
                (Phase::Now, at, false)
            }
            Kind::MusicPlayed if now - at <= PLAYED_FOR => (Phase::Past, at, false),
            Kind::MusicPlayed => continue,
            Kind::CalendarEvent => {
                let Some(start) = l.at else { continue };
                let end = l.until.unwrap_or(if l.all_day { start + 86_400 } else { start + 3600 });
                // over, or after tomorrow
                if end <= now || day(start, offset) > today + 1 {
                    continue;
                }
                let rang = l.due.is_some_and(|d| d <= now) && start > now;
                (if start <= now { Phase::Now } else { Phase::Soon }, start, rang)
            }
            Kind::BackupDone => (Phase::Past, at, l.ok == Some(false)),
            Kind::MailUnread | Kind::NotepadUnsaved if l.n.unwrap_or(0) > 0 => (Phase::Now, at, false),
            Kind::MailUnread | Kind::NotepadUnsaved => continue,
            // a file received, an export, a conversion: today only
            Kind::DropReceived | Kind::CutExported | Kind::ConvertDone if day(at, offset) == today && at <= now + 60 => (Phase::Past, at, l.ok == Some(false)),
            Kind::DropReceived | Kind::CutExported | Kind::ConvertDone => continue,
        };
        return Some((l, judged.0, judged.1, judged.2));
    }
    None
}

/// The rows of the page, in order: what happens now (the latest first), what comes up (the soonest first), what
/// happened (the latest first), then the rest. `installed`: per app of `ALL`; `update`: Plume Suite's own line.
pub fn rows(snap: &Snapshot, installed: &[bool; COUNT], update: Option<What>) -> Vec<Row> {
    let mut out = Vec::new();
    for (i, t, alive) in &snap.files {
        if !installed.get(*i).copied().unwrap_or(false) || !PUBLISHERS.contains(&ALL[*i]) {
            continue;
        }
        if let Some((line, phase, at, warn)) = judge(t, *alive, snap.now, snap.offset) {
            out.push(Row { app: Some(*i), what: What::App(line), phase, at, warn });
        }
    }
    let clean = App::Clean as usize;
    if installed[clean]
        && let Some((free, total, drive)) = &snap.disk
        && *total > 0
    {
        let low = *free < LOW_BYTES || (*free as f64) < *total as f64 * LOW_SHARE;
        let phase = if low { Phase::Now } else { Phase::Info };
        out.push(Row { app: Some(clean), what: What::Disk { free: *free, total: *total, drive: drive.clone(), low }, phase, at: snap.now, warn: low });
    }
    match update {
        Some(w @ What::Update(..)) => out.push(Row { app: None, what: w, phase: Phase::Now, at: snap.now, warn: false }),
        Some(What::UpToDate) => out.push(Row { app: None, what: What::UpToDate, phase: Phase::Info, at: 0, warn: false }),
        _ => {}
    }
    out.sort_by(|a, b| {
        a.phase.cmp(&b.phase).then_with(|| match a.phase {
            Phase::Soon => a.at.cmp(&b.at),
            _ => b.at.cmp(&a.at),
        })
    });
    out
}

// ───────────────────────── what is read from Windows ─────────────────────────

/// local = UTC + offset, now (seconds).
pub fn local_offset() -> i64 {
    use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
    let (l, u) = unsafe { (GetLocalTime(), GetSystemTime()) };
    let secs = |s: &windows::Win32::Foundation::SYSTEMTIME| {
        days_from_civil(s.wYear as i64, s.wMonth as i64, s.wDay as i64) * 86_400 + s.wHour as i64 * 3600 + s.wMinute as i64 * 60 + s.wSecond as i64
    };
    // whole minutes (the two readings may straddle a second)
    ((secs(&l) - secs(&u)) as f64 / 60.0).round() as i64 * 60
}

/// Days since 1970-01-01 of a date (proleptic Gregorian).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The process `pid` still runs, and was started before `written` (not another program given the same number later).
pub fn alive(pid: u32, written: i64) -> bool {
    use windows::Win32::{
        Foundation::{CloseHandle, FILETIME},
        System::Threading::{GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    if pid == 0 {
        return false;
    }
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut code = 0u32;
        let running = GetExitCodeProcess(h, &mut code).is_ok() && code == 259; // STILL_ACTIVE
        let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        let started = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u)
            .ok()
            .map(|_| ((((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64) / 10_000_000) as i64 - 11_644_473_600);
        let _ = CloseHandle(h);
        running && started.is_some_and(|s| s <= written + 2)
    }
}

/// Free and total bytes of the system disk, and its name. The tests give their own (`PLUME_SUITE_FAKE_DISK` =
/// "free,total", test builds only).
pub fn disk() -> Option<(u64, u64, String)> {
    let drive = std::env::var("SystemDrive").ok().filter(|d| d.len() == 2).unwrap_or_else(|| "C:".into());
    #[cfg(feature = "test-hook")]
    if let Ok(v) = std::env::var("PLUME_SUITE_FAKE_DISK") {
        let mut it = v.split(',').filter_map(|n| n.trim().parse::<u64>().ok());
        return Some((it.next()?, it.next()?, drive));
    }
    let (mut free, mut total) = (0u64, 0u64);
    let root = windows::core::HSTRING::from(format!("{drive}\\"));
    unsafe { windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(&root, Some(&mut free), Some(&mut total), None).ok()? };
    Some((free, total, drive))
}

/// Reads everything (on the watching thread: files and Windows).
pub fn gather() -> Snapshot {
    let mut files = Vec::new();
    for app in PUBLISHERS {
        if let Some(t) = today::read(&folder(app)) {
            let live = t.lines.iter().any(|l| l.kind.live()) && alive(t.pid, t.written);
            files.push((app as usize, t, live));
        }
    }
    Snapshot { files, disk: disk(), now: today::now(), offset: local_offset() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_796_475_600; // 2026-12-05 13:00 UTC
    const OFF: i64 = 3600; // 14:00 in Paris

    fn file(lines: Vec<Line>) -> Today {
        Today { pid: 1, written: NOW - 30, lines }
    }

    #[test]
    fn stale_playing_is_last_played() {
        let song = Line::new(Kind::MusicPlaying).title("Song").text("Band").at(NOW - 100).until(NOW + 140);
        // alive: playing now
        let (l, p, _, _) = judge(&file(vec![song.clone()]), true, NOW, OFF).unwrap();
        assert_eq!((l.kind, p), (Kind::MusicPlaying, Phase::Now));
        // the player is gone: last played, when the file was written
        let (l, p, at, _) = judge(&file(vec![song.clone()]), false, NOW, OFF).unwrap();
        assert_eq!((l.kind, p, at), (Kind::MusicPlayed, Phase::Past, NOW - 30));
        // gone long ago, after the song should have ended: at its end
        let old = Today { pid: 1, written: NOW - 3000, lines: vec![song.clone().at(NOW - 4000).until(NOW - 3800)] };
        let (l, _, at, _) = judge(&old, false, NOW, OFF).unwrap();
        assert_eq!((l.kind, at), (Kind::MusicPlayed, NOW - 3800));
        // alive but the song should have ended minutes ago (the app hangs): last played too
        let (l, _, at, _) = judge(&old, true, NOW, OFF).unwrap();
        assert_eq!((l.kind, at), (Kind::MusicPlayed, NOW - 3800));
        // paused for a night: last played
        let paused = Line::new(Kind::MusicPaused).title("Song").at(NOW - 8 * 3600);
        assert_eq!(judge(&file(vec![paused]), true, NOW, OFF).unwrap().0.kind, Kind::MusicPlayed);
        // more than a week: nothing
        let played = Line::new(Kind::MusicPlayed).title("Song").at(NOW - 8 * 86_400);
        assert!(judge(&file(vec![played]), true, NOW, OFF).is_none());
    }

    #[test]
    fn live_lines_need_their_app() {
        let running = Line::new(Kind::BackupRunning).title("Documents").progress(0.5);
        let last = Line::new(Kind::BackupDone).title("Documents").at(NOW - 86_400).ok(true).next(NOW + 3600);
        let t = file(vec![running, last]);
        assert_eq!(judge(&t, true, NOW, OFF).unwrap().0.kind, Kind::BackupRunning);
        // the backup app crashed during the run: its last result shows
        let (l, p, _, warn) = judge(&t, false, NOW, OFF).unwrap();
        assert_eq!((l.kind, p, warn), (Kind::BackupDone, Phase::Past, false));
        // a viewer session of a process that is gone: nothing at all
        assert!(judge(&file(vec![Line::new(Kind::ViewerConnected).title("Phone").at(NOW - 60)]), false, NOW, OFF).is_none());
        // a failed backup is a warning
        assert!(judge(&file(vec![Line::new(Kind::BackupDone).at(NOW - 60).ok(false)]), false, NOW, OFF).unwrap().3);
    }

    #[test]
    fn events_expire() {
        let ev = |start: i64, end: i64| Line::new(Kind::CalendarEvent).title("Lunch").at(start).until(end);
        // over: the next one shows
        let t = file(vec![ev(NOW - 7200, NOW - 3600), ev(NOW + 1800, NOW + 5400)]);
        let (l, p, at, _) = judge(&t, false, NOW, OFF).unwrap();
        assert_eq!((l.at, p, at), (Some(NOW + 1800), Phase::Soon, NOW + 1800));
        // happening now
        assert_eq!(judge(&file(vec![ev(NOW - 600, NOW + 600)]), false, NOW, OFF).unwrap().1, Phase::Now);
        // tomorrow evening (local) is kept, the day after tomorrow is not
        let tomorrow_eve = NOW + 30 * 3600; // 20:00 tomorrow in Paris
        assert!(judge(&file(vec![ev(tomorrow_eve, tomorrow_eve + 3600)]), false, NOW, OFF).is_some());
        assert!(judge(&file(vec![ev(NOW + 40 * 3600, NOW + 41 * 3600)]), false, NOW, OFF).is_none());
        // the reminder rang and the event is still to come: warning colour
        assert!(judge(&file(vec![ev(NOW + 600, NOW + 4200).due(NOW - 10)]), false, NOW, OFF).unwrap().3);
        assert!(!judge(&file(vec![ev(NOW + 6000, NOW + 9000).due(NOW + 5000)]), false, NOW, OFF).unwrap().3);
    }

    #[test]
    fn today_only_and_counts() {
        // received yesterday evening (local): not today's news
        let yesterday = Line::new(Kind::DropReceived).title("photo.jpg").text("Phone").at(NOW - 15 * 3600);
        assert!(judge(&file(vec![yesterday]), false, NOW, OFF).is_none());
        let morning = Line::new(Kind::DropReceived).title("photo.jpg").text("Phone").at(NOW - 5 * 3600);
        assert_eq!(judge(&file(vec![morning]), false, NOW, OFF).unwrap().1, Phase::Past);
        assert!(judge(&file(vec![Line::new(Kind::MailUnread).n(0)]), false, NOW, OFF).is_none());
        assert!(judge(&file(vec![Line::new(Kind::MailUnread).n(4)]), false, NOW, OFF).is_some());
    }

    #[test]
    fn order_now_then_soon_then_past() {
        let mut installed = [false; COUNT];
        for a in [App::Music, App::Calendar, App::Backup, App::Drop, App::Clean, App::Mail] {
            installed[a as usize] = true;
        }
        let snap = Snapshot {
            files: vec![
                (App::Backup as usize, file(vec![Line::new(Kind::BackupDone).title("Docs").at(NOW - 7200).ok(true)]), false),
                (App::Drop as usize, file(vec![Line::new(Kind::DropReceived).title("a.pdf").at(NOW - 600)]), false),
                (App::Calendar as usize, file(vec![Line::new(Kind::CalendarEvent).title("Gym").at(NOW + 7200).until(NOW + 9000)]), false),
                (App::Music as usize, file(vec![Line::new(Kind::MusicPlaying).title("Song").at(NOW - 60).until(NOW + 120)]), true),
                // installed, but not a publisher: never shown
                (App::Passwords as usize, file(vec![Line::new(Kind::MailUnread).n(3)]), true),
                // not installed: left out
                (App::Viewer as usize, file(vec![Line::new(Kind::ViewerConnected).title("Phone").at(NOW - 60)]), true),
                (App::Mail as usize, file(vec![Line::new(Kind::MailUnread).n(2).at(NOW - 3000)]), false),
            ],
            disk: Some((500 << 30, 1000 << 30, "C:".into())),
            now: NOW,
            offset: OFF,
        };
        let names = |rows: &[Row]| rows.iter().map(|r| (r.app.map(|a| ALL[a].key()).unwrap_or("suite"), r.phase)).collect::<Vec<_>>();
        let rows = rows(&snap, &installed, Some(What::UpToDate));
        assert_eq!(
            names(&rows),
            vec![
                ("music", Phase::Now),
                ("mail", Phase::Now),
                ("calendar", Phase::Soon),
                ("drop", Phase::Past),
                ("backup", Phase::Past),
                ("clean", Phase::Info),
                ("suite", Phase::Info),
            ]
        );
        // a low disk is news, in the warning colour, and so is an update
        let low = Snapshot { disk: Some((5 << 30, 1000 << 30, "C:".into())), files: vec![], ..snap.clone() };
        let rows = super::rows(&low, &installed, Some(What::Update("v9.9.9".into(), None)));
        assert_eq!(names(&rows), vec![("clean", Phase::Now), ("suite", Phase::Now)]);
        assert!(rows[0].warn && matches!(rows[0].what, What::Disk { low: true, .. }));
        // 15 % of a small disk free, but under 10 GB: low too
        let small = Snapshot { disk: Some((9 << 30, 60 << 30, "C:".into())), files: vec![], ..snap };
        assert!(super::rows(&small, &installed, None)[0].warn);
    }

    #[test]
    fn args_are_values_not_switches() {
        assert!(safe_arg(r"C:\Users\me\Documents\Plume Cut\Holidays.plumecut"));
        for bad in ["--unregister", "-x", "/run", "", "  ", "a\" --run \"b"] {
            assert!(!safe_arg(bad), "{bad}");
        }
        let row = |a: &str| Row { app: Some(0), what: What::App(Line::new(Kind::CutExported).arg(a)), phase: Phase::Past, at: 0, warn: false };
        assert_eq!(row("--unregister").arg(), None);
        assert_eq!(row("C:\\p.plumecut").arg(), Some("C:\\p.plumecut"));
    }

    #[test]
    fn civil_days() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2026, 12, 5) * 86_400, NOW - 13 * 3600);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert!(folder(App::Music).ends_with(r"Plume\Music"));
        assert!(folder(App::Calendar).ends_with(r"Plume\Calendar"));
    }
}
