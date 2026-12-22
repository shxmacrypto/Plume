//! Copies of the vault made by themselves: on the first change of a day, the vault as it was before that change is kept
//! in the folder `copies` next to it, sealed exactly as the vault is. The last ten are kept.

use std::path::{Path, PathBuf};
use windows::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
};

/// How many are kept.
pub const KEEP: usize = 10;

/// (year, month, day, hour, minute, second) of a Unix time in the PC's time zone.
pub fn local(secs: u64) -> Option<[u16; 6]> {
    let t = secs.checked_add(11_644_473_600)?.checked_mul(10_000_000)?;
    let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    let (mut utc, mut loc) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&ft, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut loc).ok()?;
    }
    Some([loc.wYear, loc.wMonth, loc.wDay, loc.wHour, loc.wMinute, loc.wSecond])
}

pub fn dir(vault: &Path) -> PathBuf {
    vault.with_file_name("copies")
}

/// "vault-20261222-011205.ppw"
fn name(t: [u16; 6]) -> String {
    let [y, m, d, h, min, s] = t;
    format!("vault-{y:04}{m:02}{d:02}-{h:02}{min:02}{s:02}.ppw")
}

/// When a copy was made, from its name. None: not one of our copies.
pub fn made(path: &Path) -> Option<[u16; 6]> {
    let n = path.file_name()?.to_str()?.strip_prefix("vault-")?.strip_suffix(".ppw")?;
    let (d, t) = n.split_once('-')?;
    if d.len() != 8 || t.len() != 6 || !n.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
        return None;
    }
    let u = |s: &str| s.parse::<u16>().ok();
    Some([u(&d[..4])?, u(&d[4..6])?, u(&d[6..])?, u(&t[..2])?, u(&t[2..4])?, u(&t[4..])?])
}

/// The copies of this vault, the newest first.
pub fn list(vault: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir(vault)).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| made(p).is_some()).collect();
    v.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    v
}

/// Before the vault is written over: keeps it as it is on the disk, unless this day (of the Unix time `now`) already
/// has a copy. Whatever goes wrong here never stops the vault itself from being saved.
pub fn before_write(vault: &Path, now: u64) {
    let Some(t) = local(now) else { return };
    if list(vault).iter().any(|p| made(p).is_some_and(|m| m[..3] == t[..3])) {
        return;
    }
    if let Ok(bytes) = std::fs::read(vault) {
        keep(vault, &bytes, now);
    }
}

/// Keeps these sealed bytes as a copy of the time `now`. False: they could not be written.
pub fn keep(vault: &Path, bytes: &[u8], now: u64) -> bool {
    let Some(t) = local(now) else { return false };
    let ok = crate::vault::write_atomic(&dir(vault).join(name(t)), bytes).is_ok();
    if ok {
        for old in list(vault).into_iter().skip(KEEP) {
            let _ = std::fs::remove_file(old);
        }
    }
    ok
}

/// The vault cannot be opened (damaged, or gone): the newest copy takes its place, and what was there is put aside, never
/// removed. False: no copy, or the files could not be moved.
pub fn put_back(vault: &Path) -> bool {
    let Some(copy) = list(vault).into_iter().next() else { return false };
    let Ok(bytes) = std::fs::read(copy) else { return false };
    if vault.exists() {
        let aside = (1..1000).map(|n| vault.with_file_name(format!("vault-damaged-{n}.ppw"))).find(|p| !p.exists());
        if !aside.is_some_and(|p| std::fs::rename(vault, p).is_ok()) {
            return false;
        }
    }
    crate::vault::write_atomic(vault, &bytes).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-passwords-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.join("vault.ppw")
    }

    #[test]
    fn one_a_day_and_the_last_ten() {
        let v = temp("copies");
        const DAY: u64 = 86_400;
        let t0 = 1_796_644_800; // 7 December 2026, noon UTC
        before_write(&v, t0);
        let none = list(&v).len();
        for d in 0..14u64 {
            for part in 0..3 {
                std::fs::write(&v, format!("day {d} part {part}")).unwrap();
                before_write(&v, t0 + d * DAY + part * 60);
            }
        }
        std::fs::write(dir(&v).join("theirs.txt"), "x").unwrap();
        let l = list(&v);
        let read: Vec<String> = l.iter().map(|p| std::fs::read_to_string(p).unwrap()).collect();
        let days: Vec<u16> = l.iter().map(|p| made(p).unwrap()[2]).collect();
        std::fs::remove_file(&v).unwrap();
        let back = put_back(&v);
        let there = std::fs::read_to_string(&v).unwrap_or_default();
        std::fs::write(&v, "damaged").unwrap();
        let again = put_back(&v);
        let aside = std::fs::read_to_string(v.with_file_name("vault-damaged-1.ppw")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(v.parent().unwrap());
        assert_eq!(none, 0, "nothing to copy yet");
        assert_eq!(l.len(), KEEP);
        // the first state of each day, the newest first
        assert_eq!((read[0].as_str(), read[9].as_str()), ("day 13 part 0", "day 4 part 0"));
        assert_eq!((days[0], days[9]), (20, 11));
        assert_eq!((back, there.as_str(), again, aside.as_str()), (true, "day 13 part 0", true, "damaged"));
    }

    #[test]
    fn only_our_names() {
        assert_eq!(made(Path::new(r"C:\x\vault-20261222-011205.ppw")), Some([2026, 12, 22, 1, 12, 5]));
        for n in ["vault.ppw", "vault-2026.ppw", "vault-20261222-011205.tmp", "vault-2026122é-01120.ppw", "vault-20261222-01120x.ppw"] {
            assert_eq!(made(Path::new(n)), None, "{n}");
        }
    }
}
