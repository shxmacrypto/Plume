//! Is the file of a song there? The pages ask it for every song they show. A disk of this PC answers at once. A network
//! share that is away makes Windows wait for seconds before it says so: the window never asks it. For a file on a share
//! it takes the last answer known (none yet: "there"), and a thread asks again behind it.

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    path::{Component, Path, PathBuf, Prefix},
    sync::{LazyLock, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// A share that is away is looked for again after this long.
const AWAY: Duration = Duration::from_secs(5);
/// A file of a share is looked at again after this long.
const KEPT: Duration = Duration::from_secs(60);

#[derive(Clone, Copy)]
struct Answer {
    there: bool,
    at: Instant,
}

/// The last answers.
#[derive(Default)]
struct Known {
    /// Shares and mapped drives.
    places: HashMap<PathBuf, Answer>,
    /// Files on them.
    files: HashMap<PathBuf, Answer>,
    /// Files to look at, and whether a thread does.
    wanted: HashSet<PathBuf>,
    looking: bool,
}

impl Known {
    /// The answer known for this file, and whether a thread must be started to look at it.
    fn answer(&mut self, p: &Path, now: Instant) -> (bool, bool) {
        let old = |a: &Answer, most: Duration| now.saturating_duration_since(a.at) > most;
        let away = self.places.get(&root(p)).filter(|a| !a.there).copied();
        let file = self.files.get(p).copied();
        let again = match away {
            Some(a) => old(&a, AWAY),
            None => file.is_none_or(|a| old(&a, KEPT)),
        };
        if again {
            self.wanted.insert(p.to_path_buf());
        }
        let start = again && !self.looking;
        self.looking |= again;
        (away.is_none() && file.is_none_or(|a| a.there), start)
    }
}

static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Default::default);
type News = Box<dyn Fn() + Send>;
static NEWS: Mutex<Option<News>> = Mutex::new(None);

thread_local! {
    /// This thread is the window's: it never waits for a share.
    static WINDOW: Cell<bool> = const { Cell::new(false) };
}

fn known(m: &Mutex<Known>) -> MutexGuard<'_, Known> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Called once by the window's thread: from now on it never waits here. `news` is called (on another thread) when a file
/// or a share is not as it was last said.
pub fn window(news: impl Fn() + Send + 'static) {
    WINDOW.set(true);
    *NEWS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(news));
}

/// The drive or the share of a path.
pub fn root(p: &Path) -> PathBuf {
    p.components().take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir)).collect()
}

/// On the network: a share, or a drive letter that leads to one.
fn remote(p: &Path) -> bool {
    match p.components().next() {
        Some(Component::Prefix(x)) => match x.kind() {
            Prefix::UNC(..) | Prefix::VerbatimUNC(..) => true,
            Prefix::Disk(l) | Prefix::VerbatimDisk(l) => mapped(l.to_ascii_uppercase()),
            _ => false,
        },
        _ => false,
    }
}

/// The drive letter leads to a share (asked to Windows' own list of names: nothing is opened, so nothing waits).
fn mapped(letter: u8) -> bool {
    static SEEN: Mutex<Option<HashMap<u8, Answer>>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let seen = seen.get_or_insert_with(HashMap::new);
    if let Some(a) = seen.get(&letter).filter(|a| a.at.elapsed() < AWAY) {
        return a.there;
    }
    let mut to = [0u16; 600];
    let n = unsafe { windows::Win32::Storage::FileSystem::QueryDosDeviceW(&windows::core::HSTRING::from(format!("{}:", letter as char)), Some(&mut to)) };
    let end = to.iter().take(n as usize).position(|c| *c == 0).unwrap_or(0);
    let there = leads_away(&String::from_utf16_lossy(&to[..end]));
    seen.insert(letter, Answer { there, at: Instant::now() });
    there
}

/// What a drive letter stands for is a share: "\Device\LanmanRedirector\;Z:0…\nas\music", or a folder of a share given a
/// letter ("\??\UNC\nas\music").
fn leads_away(device: &str) -> bool {
    device.contains("\\;") || device.to_ascii_uppercase().starts_with("\\??\\UNC\\")
}

/// The file is there. On the window's thread, for a file on a share: as last known.
pub fn file(p: &Path) -> bool {
    if !remote(p) {
        return p.is_file();
    }
    if !WINDOW.get() {
        return look(&KNOWN, p, &|r| r.exists(), &|f| f.is_file()).0;
    }
    let (there, start) = known(&KNOWN).answer(p, Instant::now());
    if start {
        std::thread::spawn(|| {
            if work(&KNOWN, &|r| r.exists(), &|f| f.is_file())
                && let Some(news) = &*NEWS.lock().unwrap_or_else(|e| e.into_inner())
            {
                news();
            }
        });
    }
    there
}

/// Asks the disk (blocking), unless its share was found away a moment ago. Returns the answer, and whether it is news.
fn look(m: &Mutex<Known>, p: &Path, place: &dyn Fn(&Path) -> bool, file: &dyn Fn(&Path) -> bool) -> (bool, bool) {
    let r = root(p);
    let before = known(m).places.get(&r).copied();
    let mut news = false;
    let here = match before {
        Some(a) if a.at.elapsed() < AWAY => a.there,
        _ => {
            let there = place(&r);
            news = before.is_none_or(|a| a.there) != there;
            known(m).places.insert(r, Answer { there, at: Instant::now() });
            there
        }
    };
    if !here {
        return (false, news);
    }
    let there = file(p);
    let was = known(m).files.insert(p.to_path_buf(), Answer { there, at: Instant::now() });
    (there, news || was.is_none_or(|a| a.there) != there)
}

/// Looks at every file wanted. True: something is not as it was said.
fn work(m: &Mutex<Known>, place: &dyn Fn(&Path) -> bool, file: &dyn Fn(&Path) -> bool) -> bool {
    let mut news = false;
    loop {
        let wanted = {
            let mut k = known(m);
            if k.wanted.is_empty() {
                k.looking = false;
                return news;
            }
            std::mem::take(&mut k.wanted)
        };
        for p in wanted {
            news |= look(m, &p, place, file).1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    /// A share that is away: said at once, its songs one by one never asked for, and found again when it is back.
    #[test]
    fn a_share_that_is_away_is_asked_once() {
        let m = Mutex::new(Known::default());
        let songs: Vec<PathBuf> = (0..500).map(|i| PathBuf::from(format!(r"\\nas\music\Band\{i}.mp3"))).collect();
        let (up, places, files) = (AtomicBool::new(false), AtomicUsize::new(0), AtomicUsize::new(0));
        let place = |r: &Path| {
            assert_eq!(r, Path::new(r"\\nas\music\"));
            places.fetch_add(1, Ordering::SeqCst);
            up.load(Ordering::SeqCst)
        };
        let file = |p: &Path| {
            files.fetch_add(1, Ordering::SeqCst);
            !p.ends_with("7.mp3")
        };
        let now = Instant::now();
        // nothing known yet: there, and one thread only is asked for
        let first: Vec<(bool, bool)> = songs.iter().map(|p| known(&m).answer(p, now)).collect();
        assert!(first.iter().all(|a| a.0) && first.iter().filter(|a| a.1).count() == 1);
        assert_eq!((places.load(Ordering::SeqCst), files.load(Ordering::SeqCst)), (0, 0), "the window asked the disk nothing");
        assert!(work(&m, &place, &file), "it is news");
        assert_eq!((places.load(Ordering::SeqCst), files.load(Ordering::SeqCst)), (1, 0));
        // away: not there, nothing asked for the moment
        for p in &songs {
            assert_eq!(known(&m).answer(p, now), (false, false));
        }
        // looked for again a little later: back
        up.store(true, Ordering::SeqCst);
        let later = now + AWAY + Duration::from_secs(60);
        assert_eq!(known(&m).answer(&songs[0], later), (false, true));
        for a in known(&m).places.values_mut() {
            a.at = now.checked_sub(AWAY * 2).unwrap_or(now);
        }
        assert!(work(&m, &place, &file));
        let now = Instant::now();
        assert_eq!(known(&m).answer(&songs[0], now), (true, false));
        // a file that is not there on a share that is
        assert_eq!(known(&m).answer(&songs[7], now), (true, true));
        assert!(work(&m, &place, &file));
        assert_eq!(known(&m).answer(&songs[7], Instant::now()), (false, false));
        // the same answers again: no news
        known(&m).answer(&songs[7], Instant::now() + KEPT * 2);
        assert!(!work(&m, &place, &file));
    }

    #[test]
    fn what_is_on_the_network() {
        for (p, away) in [(r"\\nas\music\a.mp3", true), (r"\\?\UNC\nas\music\a.mp3", true), (r"C:\a.mp3", false), (r"\\?\C:\a.mp3", false), ("a.mp3", false)] {
            assert_eq!(remote(Path::new(p)), away, "{p}");
        }
        for (d, away) in [
            (r"\Device\LanmanRedirector\;Z:00000000000a1b2c\nas\music", true),
            (r"\Device\Mup\;WebDavRedirector\;Y:0\host@SSL\dav", true),
            (r"\??\UNC\nas\music", true),
            (r"\Device\HarddiskVolume3", false),
            (r"\??\C:\Music", false),
            ("", false),
        ] {
            assert_eq!(leads_away(d), away, "{d}");
        }
        // a file of this PC: always asked to the disk, even by the window
        let d = crate::files::tests::scratch("there");
        let p = d.join("a.mp3");
        WINDOW.set(true);
        assert!(!file(&p));
        std::fs::write(&p, b"x").unwrap();
        assert!(file(&p));
        std::fs::remove_file(&p).unwrap();
        assert!(!file(&p));
        WINDOW.set(false);
        let _ = std::fs::remove_dir_all(&d);
    }
}
