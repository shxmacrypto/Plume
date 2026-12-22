//! Downloads the engine says nothing about: a link that opened a new tab (`target=_blank`, `window.open`) downloads its
//! file, but the operation WebView2 gives for it never reports progress nor its end. Their file is watched instead.
use super::*;
use std::sync::Arc;

/// What the file on disk says about a silent download.
#[derive(Debug, PartialEq)]
enum Seen {
    /// still written (bytes so far)
    Going(u64),
    Done(u64),
    /// there before, gone now: the engine gave up and removed it
    Gone,
}

/// Seconds without any file after which a download that never had one is over too (cut in its first second).
const NO_FILE: u32 = 10;

/// `len`: size of the file, none when it is not there; `free`: nobody has it open; `before`: it has been there;
/// `missing`: looks in a row without a file.
fn judge(len: Option<u64>, free: bool, before: bool, missing: u32) -> Option<Seen> {
    match len {
        // (an empty file that nobody holds may have been made just before the engine opens it)
        Some(n) if free && n > 0 => Some(Seen::Done(n)),
        Some(n) => Some(Seen::Going(n)),
        None if before || missing >= NO_FILE => Some(Seen::Gone),
        None => None,
    }
}

/// The engine keeps its file open for writing until it is complete: opening it alone succeeds only then.
fn free(path: &std::path::Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).share_mode(0).open(path).is_ok()
}

/// Size of the file as the engine writes it (under its name, or with `.crdownload` after it). `Err`: there is a file of
/// that name, but an older one, that the download will replace: it says nothing.
fn size_of(path: &std::path::Path, since: u64) -> std::result::Result<Option<u64>, ()> {
    let part = PathBuf::from(format!("{}.crdownload", path.display()));
    if let Ok(m) = std::fs::metadata(&part) {
        return Ok(Some(m.len()));
    }
    let Ok(m) = std::fs::metadata(path) else { return Ok(None) };
    let written = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
    // (2 s: the precision of FAT)
    if written + 2000 < since { Err(()) } else { Ok(Some(m.len())) }
}

impl App {
    /// Looks at the file of the download `did` every second as long as its operation has not said anything.
    pub fn dl_watch(&self, did: u32) {
        let (proxy, stop) = (self.proxy.clone(), Arc::new(AtomicBool::new(false)));
        std::thread::spawn(move || {
            let (mut told, mut before, mut over, mut missing) = (0u64, false, 0, 0);
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_secs(1));
                let (st, (tx, rx)) = (stop.clone(), std::sync::mpsc::channel());
                let ask = move |app: &mut App| {
                    let d = app.downloads.iter().find(|d| d["id"].as_u64() == Some(did as u64) && d["state"] == "run");
                    // paused: its file says nothing until it goes on (`rx` ends without an answer)
                    if d.is_some_and(|d| d["paused"] == true) {
                        return;
                    }
                    // over, removed, or its operation speaks (another number than the one written here)
                    match d.filter(|d| d["recv"].as_u64().unwrap_or(0) == told) {
                        Some(d) => _ = tx.send((PathBuf::from(str_of(&d["path"])), d["total"].as_u64().unwrap_or(0), d["t"].as_u64().unwrap_or(0))),
                        None => st.store(true, Ordering::Relaxed),
                    }
                };
                if proxy.send_event(Ev::Do(Box::new(ask))).is_err() {
                    return;
                }
                let Ok((path, total, since)) = rx.recv() else { continue };
                let Ok(len) = size_of(&path, since) else { continue };
                missing = if len.is_some() { 0 } else { missing + 1 };
                // (the file is only tried when it looks complete: the engine must never find it taken)
                let seen = judge(len, len == Some(told) && told >= total && free(&path), before, missing);
                before |= len.is_some();
                // an end is believed when it is seen twice
                over = if matches!(seen, Some(Seen::Done(_) | Seen::Gone)) { over + 1 } else { 0 };
                let m = match seen {
                    // `mute`: its operation is deaf too, it cannot be paused
                    Some(Seen::Going(n)) if n != told => json!({"id": did, "recv": n, "mute": true}),
                    Some(Seen::Done(n)) if over > 1 => json!({"id": did, "recv": n, "total": n, "state": "done"}),
                    Some(Seen::Gone) if over > 1 => json!({"id": did, "state": "fail"}),
                    _ => continue,
                };
                told = m["recv"].as_u64().unwrap_or(told);
                let _ = proxy.send_event(Ev::Dl(m));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_file_says() {
        assert_eq!(judge(None, false, false, 1), None); // not there yet
        assert_eq!(judge(None, false, false, NO_FILE), Some(Seen::Gone));
        assert_eq!(judge(Some(0), true, false, 0), Some(Seen::Going(0)));
        assert_eq!(judge(Some(10), false, true, 0), Some(Seen::Going(10)));
        assert_eq!(judge(Some(300), true, true, 0), Some(Seen::Done(300)));
        assert_eq!(judge(None, false, true, 1), Some(Seen::Gone));
    }

    #[test]
    fn a_file_being_written_is_not_free() {
        use std::io::Write;
        let p = std::env::temp_dir().join(format!("plume-dlwatch-{}.bin", std::process::id()));
        let mut f = std::fs::File::create(&p).unwrap();
        f.write_all(b"half").unwrap();
        assert!(!free(&p));
        drop(f);
        assert!(free(&p));
        // the file of an earlier download with the same name is not this one's
        assert_eq!(size_of(&p, 0), Ok(Some(4)));
        assert_eq!(size_of(&p, u64::MAX), Err(()));
        let part = PathBuf::from(format!("{}.crdownload", p.display()));
        std::fs::write(&part, b"abc").unwrap();
        assert_eq!(size_of(&p, u64::MAX), Ok(Some(3)));
        let _ = (std::fs::remove_file(&part), std::fs::remove_file(&p));
        assert!(!free(&p));
        assert_eq!(size_of(&p, 0), Ok(None));
    }
}
