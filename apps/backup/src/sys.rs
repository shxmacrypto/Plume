//! Windows around the window: the icon near the clock and its messages, the start with Windows, local time, and
//! drives (a USB drive is recognized by its volume serial number, whatever letter Windows gives it).

use std::path::{Component, Path, PathBuf, Prefix};
use windows::{
    Win32::{
        Foundation::{FILETIME, HWND, LPARAM, POINT, SYSTEMTIME, WPARAM},
        Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, GetVolumePathNameW},
        System::{
            Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOOPENFILEERRORBOX, SetThreadErrorMode},
            LibraryLoader::GetModuleHandleW,
            Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime, TIME_ZONE_INFORMATION, TzSpecificLocalTimeToSystemTime},
        },
        UI::{
            Shell::{
                NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_ERROR, NIIF_INFO, NIIF_NOSOUND, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
                Shell_NotifyIconW,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR},
};

/// The message the icon sends to the window.
pub const WM_TRAY: u32 = WM_APP + 61;
pub const MENU_OPEN: u32 = 1;
pub const MENU_RUN: u32 = 2;
pub const MENU_QUIT: u32 = 3;

/// %LOCALAPPDATA%\Plume\Backup (PLUME_BACKUP_DIR for tests).
pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PLUME_BACKUP_DIR") {
        return PathBuf::from(d);
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Plume").join("Backup")
}

/// A test run (test socket): no balloon on the real desktop.
pub fn testing() -> bool {
    cfg!(feature = "test-hook") && std::env::var_os("PLUME_BACKUP_TEST_PORT").is_some()
}

// ───────────────────────── the icon near the clock ─────────────────────────

fn copy_into(dst: &mut [u16], s: &str) {
    for (i, u) in s.encode_utf16().take(dst.len() - 1).enumerate() {
        dst[i] = u;
    }
}

fn data(hwnd: HWND, tip: &str) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        ..Default::default()
    };
    unsafe {
        if let Ok(inst) = GetModuleHandleW(None) {
            d.hIcon = LoadIconW(Some(inst.into()), PCWSTR(1 as _)).unwrap_or_default();
        }
    }
    copy_into(&mut d.szTip, tip);
    d
}

pub fn tray_add(hwnd: HWND, tip: &str) {
    unsafe {
        let d = data(hwnd, tip);
        if !Shell_NotifyIconW(NIM_ADD, &d).as_bool() {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
        }
    }
}

pub fn tray_tip(hwnd: HWND, tip: &str) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &data(hwnd, tip));
    }
}

pub fn tray_remove(hwnd: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data(hwnd, ""));
    }
}

/// A notification from the icon (a toast on Windows 10 and 11), silent.
pub fn balloon(hwnd: HWND, title: &str, text: &str, error: bool) {
    let mut d = data(hwnd, "");
    d.uFlags = NIF_INFO;
    copy_into(&mut d.szInfoTitle, title);
    copy_into(&mut d.szInfo, text);
    d.dwInfoFlags = (if error { NIIF_ERROR } else { NIIF_INFO }) | NIIF_NOSOUND;
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}

/// The icon's menu; returns the chosen command (0: none).
pub fn tray_menu(hwnd: HWND, open: &str, run: &str, quit: &str) -> u32 {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN as usize, &HSTRING::from(open));
        let _ = AppendMenuW(menu, MF_STRING, MENU_RUN as usize, &HSTRING::from(run));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT as usize, &HSTRING::from(quit));
        let _ = SetMenuDefaultItem(menu, MENU_OPEN, 0);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // the menu closes when clicking elsewhere only if the window is in front
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, p.x, p.y, Some(0), hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        cmd.0 as u32
    }
}

pub fn show(hwnd: HWND, on: bool) {
    unsafe {
        let _ = ShowWindow(hwnd, if on { SW_SHOW } else { SW_HIDE });
        if on {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

#[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
pub fn visible(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() }
}

// ───────────────────────── start with Windows ─────────────────────────

/// The Run key (tests use another one).
fn run_key() -> String {
    #[cfg(feature = "test-hook")]
    if let Ok(k) = std::env::var("PLUME_BACKUP_RUN_KEY") {
        return k;
    }
    plume_ui::startup::RUN.to_string()
}
const RUN_VALUE: &str = "Plume Backup";

pub fn autostart() -> bool {
    plume_ui::startup::on(&run_key(), RUN_VALUE)
}

pub fn set_autostart(on: bool) -> bool {
    let command = std::env::current_exe().ok().filter(|_| on).map(|exe| format!("\"{}\" --background", exe.display()));
    (!on || command.is_some()) && plume_ui::startup::set(&run_key(), RUN_VALUE, command.as_deref())
}

// ───────────────────────── local time ─────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Local {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    /// 0 Sunday … 6 Saturday.
    pub weekday: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

pub fn local(unix: u64) -> Local {
    let ft100 = (unix + 11_644_473_600) * 10_000_000;
    let ft = FILETIME { dwLowDateTime: ft100 as u32, dwHighDateTime: (ft100 >> 32) as u32 };
    let (mut utc, mut loc) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_err() || SystemTimeToTzSpecificLocalTime(None, &utc, &mut loc).is_err() {
            loc = utc;
        }
    }
    Local { year: loc.wYear, month: loc.wMonth, day: loc.wDay, weekday: loc.wDayOfWeek, hour: loc.wHour, minute: loc.wMinute, second: loc.wSecond }
}

/// Unix time of the local midnight that starts the day of `unix`.
pub fn day_start(unix: u64) -> u64 {
    clock_at(unix, 0, 0)
}

/// When the clock shows `hour`:00 on the local day of `unix`, or `days` later (sooner). Asked of Windows: the hours shown by
/// the clock do not say it around the two days a year when it changes, which have 23 and 25 hours. An hour the clock jumps
/// over (midnight itself, in Egypt or in Chile): the moment it jumps.
pub fn clock_at(unix: u64, days: i64, hour: u8) -> u64 {
    clock_in(unix, days, hour, None).unwrap_or_else(|| {
        let l = local(unix);
        let midnight = unix.saturating_sub(l.hour as u64 * 3600 + l.minute as u64 * 60 + l.second as u64);
        midnight.saturating_add_signed(days * 86_400 + i64::from(hour) * 3600)
    })
}

/// The last time the clock showed `hour`:00, and the next one: the bounds of a day of a daily plan.
pub fn day_from(unix: u64, hour: u8) -> (u64, u64) {
    around(unix, |days| clock_at(unix, days, hour))
}

/// `at`: the moment of each day, 0 being today.
fn around(unix: u64, at: impl Fn(i64) -> u64) -> (u64, u64) {
    let today = at(0);
    if today <= unix { (today, at(1)) } else { (at(-1), today) }
}

/// [`clock_at`], None if Windows cannot tell. `zone`: this PC's (None), or another (tests).
fn clock_in(unix: u64, days: i64, hour: u8, zone: Option<&TIME_ZONE_INFORMATION>) -> Option<u64> {
    // (Windows counts tenths of a microsecond since 1601)
    const SINCE_1601: u64 = 11_644_473_600;
    const SECOND: u64 = 10_000_000;
    let time = |n: u64| FILETIME { dwLowDateTime: n as u32, dwHighDateTime: (n >> 32) as u32 };
    let count = |t: &FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
    let zone = zone.map(std::ptr::from_ref);
    let (mut utc, mut there, mut out) = (SYSTEMTIME::default(), SYSTEMTIME::default(), FILETIME::default());
    unsafe {
        FileTimeToSystemTime(&time((unix + SINCE_1601) * SECOND), &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(zone, &utc, &mut there).ok()?;
        // (in the calendar, where every day has 24 hours; then where that is in the world's time)
        (there.wHour, there.wMinute, there.wSecond, there.wMilliseconds) = (0, 0, 0, 0);
        SystemTimeToFileTime(&there, &mut out).ok()?;
        let shown = count(&out).checked_add_signed((days * 86_400 + i64::from(hour) * 3600) * SECOND as i64)?;
        FileTimeToSystemTime(&time(shown), &mut there).ok()?;
        TzSpecificLocalTimeToSystemTime(zone, &there, &mut utc).ok()?;
        SystemTimeToFileTime(&utc, &mut out).ok()?;
        let found = count(&out);
        // (for an hour that does not exist, Windows gives one that shows the hour before)
        SystemTimeToTzSpecificLocalTime(zone, &utc, &mut there).ok()?;
        SystemTimeToFileTime(&there, &mut out).ok()?;
        (found + shown.saturating_sub(count(&out))) / SECOND
    }
    .checked_sub(SINCE_1601)
}

/// The name of a run: "2026-11-11 14-30-05" (sorts by date, valid as a folder name).
pub fn stamp(unix: u64) -> String {
    let l = local(unix);
    format!("{:04}-{:02}-{:02} {:02}-{:02}-{:02}", l.year, l.month, l.day, l.hour, l.minute, l.second)
}

// ───────────────────────── drives ─────────────────────────

/// What kind of place a destination is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Removable,
    Fixed,
    Network,
    Unknown,
}

/// "E:" for E:\Backups.
fn drive_letter(p: &Path) -> Option<char> {
    match p.components().next() {
        Some(Component::Prefix(x)) => match x.kind() {
            Prefix::Disk(l) | Prefix::VerbatimDisk(l) => Some((l as char).to_ascii_uppercase()),
            _ => None,
        },
        _ => None,
    }
}

fn root_of(letter: char) -> HSTRING {
    HSTRING::from(format!("{letter}:\\"))
}

pub fn place(p: &Path) -> Place {
    if p.to_string_lossy().starts_with(r"\\") {
        return Place::Network;
    }
    let Some(l) = drive_letter(p) else { return Place::Unknown };
    match unsafe { GetDriveTypeW(&root_of(l)) } {
        2 => Place::Removable,
        3 => Place::Fixed,
        4 => Place::Network,
        _ => Place::Unknown,
    }
}

/// Serial number and label of the volume of drive `letter`.
#[allow(dead_code)]
fn volume(letter: char) -> Option<(u32, String)> {
    let mut serial = 0u32;
    let mut label = [0u16; 64];
    unsafe {
        // no "insert a disk" box for an empty card reader
        let mut old = Default::default();
        let _ = SetThreadErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX, Some(&mut old));
        let r = GetVolumeInformationW(&root_of(letter), Some(&mut label), Some(&mut serial), None, None, None);
        let _ = SetThreadErrorMode(old, None);
        r.ok()?;
    }
    let len = label.iter().position(|&c| c == 0).unwrap_or(label.len());
    Some((serial, String::from_utf16_lossy(&label[..len])))
}

/// The serial number of the volume holding `p` (None for a network share).
pub fn serial_of(p: &Path) -> Option<u32> {
    volume(drive_letter(p)?).map(|v| v.0)
}

/// Where the destination is now: the same path, or the same folder on the drive with this serial number under
/// another letter. None: not reachable (unplugged, share offline). Can take a while for a share: not on the UI thread.
pub fn resolve(dest: &Path, serial: Option<u32>) -> Option<PathBuf> {
    if dest.as_os_str().is_empty() {
        return None;
    }
    let here = drive_letter(dest);
    if let (Some(s), Some(l)) = (serial, here) {
        if volume(l).is_some_and(|v| v.0 == s) {
            return dest.is_dir().then(|| dest.to_path_buf());
        }
        let mask = unsafe { GetLogicalDrives() };
        for i in 2..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let letter = (b'A' + i as u8) as char;
            if letter != l && volume(letter).is_some_and(|v| v.0 == s) {
                let rest: PathBuf = dest.components().skip(1).collect();
                let moved = PathBuf::from(format!("{letter}:\\")).join(rest);
                return moved.is_dir().then_some(moved);
            }
        }
        return None;
    }
    dest.is_dir().then(|| dest.to_path_buf())
}

/// The biggest file FAT32 can hold: 4 GB less one byte.
pub const FAT_MOST: u64 = u32::MAX as u64;

/// The file system of the drive of `p`, in capitals ("NTFS", "FAT32", "EXFAT"); None when Windows does not say.
fn file_system(p: &Path) -> Option<String> {
    let (mut root, mut fs) = ([0u16; 512], [0u16; 32]);
    unsafe {
        GetVolumePathNameW(&HSTRING::from(p), &mut root).ok()?;
        GetVolumeInformationW(PCWSTR(root.as_ptr()), None, None, None, None, Some(&mut fs)).ok()?;
    }
    let len = fs.iter().position(|&c| c == 0).unwrap_or(fs.len());
    Some(String::from_utf16_lossy(&fs[..len]).to_ascii_uppercase())
}

/// Does the drive of `p` round the dates of its files (exFAT, FAT32)? False when Windows does not say.
pub fn coarse_dates(p: &Path) -> bool {
    file_system(p).is_some_and(|f| f.contains("FAT"))
}

/// The biggest file the drive of `p` can hold: its whole size, and what FAT32 allows. None when Windows does not say.
pub fn biggest_file(p: &Path) -> Option<u64> {
    let fat = file_system(p).filter(|f| matches!(f.as_str(), "FAT" | "FAT32")).map(|_| FAT_MOST);
    let whole = space(p).map(|(_, total)| total);
    fat.into_iter().chain(whole).min()
}

/// Free and total bytes of the drive or share that holds `p`.
pub fn space(p: &Path) -> Option<(u64, u64)> {
    let (mut free, mut total) = (0u64, 0u64);
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(p), Some(&mut free), Some(&mut total), None) }.ok()?;
    (total > 0).then_some((free, total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_and_days() {
        let now = crate::engine::now();
        let s = stamp(now);
        assert_eq!(s.len(), 19);
        assert_eq!(&s[4..5], "-");
        let start = day_start(now);
        assert!(start <= now && now - start < 86_400 + 3600);
        assert_eq!(local(start).hour, 0);
        let (last, next) = day_from(now, 12);
        assert!(last <= now && now < next && local(last).hour == 12 && local(next).hour == 12);
    }

    /// The two days when the clock changes have 23 and 25 hours: midnight, and the hour a daily plan starts from, stay
    /// where the clock shows them, on these days and on the ones around them.
    #[test]
    fn the_days_the_clock_changes() {
        let on = |month, hour| SYSTEMTIME { wMonth: month, wDayOfWeek: 0, wDay: 5, wHour: hour, ..Default::default() };
        // Paris: one hour more from the last Sunday of March at 2:00 to the last one of October at 3:00
        let paris = TIME_ZONE_INFORMATION { Bias: -60, StandardDate: on(10, 3), DaylightDate: on(3, 2), DaylightBias: -60, ..Default::default() };
        let hour = 3600;
        // 2026-03-29 at 0:00 in Paris, then 10-25: how long the day is, and how far 6:00 and 18:00 are
        for (day, long, six, evening) in [(1_774_738_800, 23 * hour, 5 * hour, 17 * hour), (1_792_879_200, 25 * hour, 7 * hour, 19 * hour)] {
            let at = |unix, days, hour| clock_in(unix, days, hour, Some(&paris)).unwrap();
            for past in [0, hour / 2, 3 * hour + hour / 2, 10 * hour, long - hour / 2, long - 1] {
                let now = day + past;
                assert_eq!([at(now, -1, 0), at(now, 0, 0), at(now, 1, 0), at(now, 2, 0)], [day - 24 * hour, day, day + long, day + long + 24 * hour]);
                assert_eq!(
                    [at(now, -1, 18), at(now, 0, 6), at(now, 0, 18), at(now, 1, 18)],
                    [day - 6 * hour, day + six, day + evening, day + long + 18 * hour]
                );
                let plan = around(now, |days| at(now, days, 18));
                assert_eq!(plan, if past < evening { (day - 6 * hour, day + evening) } else { (day + evening, day + long + 18 * hour) }, "{past}");
            }
            // the days before and after
            assert_eq!(around(day - hour, |days| at(day - hour, days, 18)), (day - 6 * hour, day + evening));
            assert_eq!(around(day + long, |days| at(day + long, days, 18)), (day + evening, day + long + 18 * hour));
        }
        // Chile, where the clock goes from midnight to 1:00: 2026-09-06 starts at 1:00
        let midnight = |month, nth| SYSTEMTIME { wMonth: month, wDayOfWeek: 0, wDay: nth, ..Default::default() };
        let chile = TIME_ZONE_INFORMATION { Bias: 240, StandardDate: midnight(4, 1), DaylightDate: midnight(9, 1), DaylightBias: -60, ..Default::default() };
        let day = 1_788_667_200;
        for past in [0, hour / 2, 9 * hour, 23 * hour - 1] {
            let at = |days, hour| clock_in(day + past, days, hour, Some(&chile)).unwrap();
            assert_eq!([at(-1, 0), at(0, 0), at(0, 1), at(0, 12), at(1, 0)], [day - 24 * hour, day, day, day + 11 * hour, day + 23 * hour], "{past}");
        }
    }

    #[test]
    fn letters_and_places() {
        assert_eq!(drive_letter(Path::new(r"e:\Backups")), Some('E'));
        assert_eq!(drive_letter(Path::new(r"\\pc\share")), None);
        assert_eq!(place(Path::new(r"\\pc\share\x")), Place::Network);
        // the system drive is there and has a serial number
        let sys = std::env::var("SystemDrive").unwrap_or("C:".into());
        let p = PathBuf::from(format!("{sys}\\"));
        assert!(serial_of(&p).is_some());
        let tmp = std::env::temp_dir();
        assert_eq!(resolve(&tmp, serial_of(&tmp)), Some(tmp.clone()));
        assert_eq!(resolve(&tmp.join("no-such-folder-plume"), None), None);
        // the temp folder's drive is NTFS: only its size counts
        assert_eq!(biggest_file(&tmp), space(&tmp).map(|s| s.1));
        assert_eq!(biggest_file(Path::new(r"\\?\Volume{00000000-0000-0000-0000-000000000000}\")), None);
    }
}
