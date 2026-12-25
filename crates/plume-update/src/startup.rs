//! Who writes what to start with Windows: one table for the whole suite, read by Plume Suite (its Startup and
//! shortcuts page), so that a start switched on there is the same value, byte for byte, as the one the app itself
//! writes (and as the one Plume Task's "Add a Plume app" wrote in 1.9.0).
//!
//! Every start is a value of `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run` named exactly after
//! the program ("Plume Music"), whose data is `"<install folder>\<exe>"` and, for some, one argument:
//! - `--background`: Launcher, Passwords, Backup, Clipboard, Calendar, Viewer, Notepad, Snap, Replay wait near the clock
//!   (each one reads that value back as its own "Start with Windows" setting);
//! - `--startup`: Plume Suite looks for what is new, quietly (`apps/suite/src/startup.rs`);
//! - nothing: the app's window opens when the person signs in.
//!
//! Plume FEx's Win+E watcher ("Plume FEx Win+E", `--hotkey`) is not in this table: only Plume FEx changes it. Plume
//! Boost's "PlumeBoostGpu" neither (its graphics profile at sign-in, kept by Plume Boost).
//!
//! The installer (`launcher/`, its own crate) keeps the same names and programs in its table; a test there compares.

use std::path::Path;

/// One Plume program that can start with Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Starter {
    /// Its name on the command line of the installer ("music"; "suite" for Plume Suite).
    pub key: &'static str,
    /// Its name, and the name of its value in the Run key.
    pub name: &'static str,
    /// Its program, in the install folder.
    pub exe: &'static str,
    /// The argument it starts with at sign-in (None: its window opens).
    pub arg: Option<&'static str>,
}

const fn s(key: &'static str, name: &'static str, exe: &'static str, arg: Option<&'static str>) -> Starter {
    Starter { key, name, exe, arg }
}

const BG: Option<&str> = Some("--background");

/// Plume Suite, then the apps in the order of the hub (`apps/suite/src/apps.rs`, `ALL`).
pub const STARTERS: [Starter; 23] = [
    s("suite", "Plume Suite", "plume-suite.exe", Some("--startup")),
    s("web", "Plume Web", "plume.exe", None),
    s("fex", "Plume FEx", "plume-fex.exe", None),
    s("mail", "Plume Mail", "plume-mail.exe", None),
    s("viewer", "Plume Viewer", "plume-viewer.exe", BG),
    s("music", "Plume Music", "plume-music.exe", None),
    s("drop", "Plume Drop", "plume-drop.exe", None),
    s("launcher", "Plume Launcher", "plume-launcher.exe", BG),
    s("passwords", "Plume Passwords", "plume-passwords.exe", BG),
    s("media", "Plume Media", "plume-media.exe", None),
    s("task", "Plume Task", "plume-task.exe", None),
    s("clean", "Plume Clean", "plume-clean.exe", None),
    s("backup", "Plume Backup", "plume-backup.exe", BG),
    s("clipboard", "Plume Clipboard", "plume-clipboard.exe", BG),
    s("pdf", "Plume PDF", "plume-pdf.exe", None),
    s("calendar", "Plume Calendar", "plume-calendar.exe", BG),
    s("convert", "Plume Convert", "plume-convert.exe", None),
    s("notepad", "Plume Notepad", "plume-notepad.exe", BG),
    s("cut", "Plume Cut", "plume-cut.exe", None),
    s("create", "Plume Create", "plume-create.exe", None),
    s("boost", "Plume Boost", "plume-boost.exe", None),
    s("snap", "Plume Snap", "plume-snap.exe", BG),
    s("replay", "Plume Replay", "plume-replay.exe", BG),
];

impl Starter {
    /// The data of its Run value: `"C:\…\Programs\Plume\plume-music.exe"`, then its argument if it has one.
    pub fn command(&self, dir: &Path) -> String {
        let exe = dir.join(self.exe);
        match self.arg {
            Some(a) => format!("\"{}\" {a}", exe.display()),
            None => format!("\"{}\"", exe.display()),
        }
    }
}

/// The program whose start-with-Windows value has this name (Windows compares value names without case).
pub fn by_name(name: &str) -> Option<&'static Starter> {
    STARTERS.iter().find(|s| s.name.eq_ignore_ascii_case(name))
}

pub fn by_key(key: &str) -> Option<&'static Starter> {
    STARTERS.iter().find(|s| s.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_value_per_program() {
        for (i, a) in STARTERS.iter().enumerate() {
            assert!(a.name.starts_with("Plume ") && a.exe.starts_with("plume") && a.exe.ends_with(".exe"), "{a:?}");
            for b in &STARTERS[i + 1..] {
                assert!(a.key != b.key && !a.name.eq_ignore_ascii_case(b.name) && a.exe != b.exe, "{a:?} {b:?}");
            }
            assert_eq!(by_name(&a.name.to_uppercase()), Some(a));
            assert_eq!(by_key(a.key), Some(a));
        }
        // the watcher is FEx's alone, and Plume Boost's graphics profile is Boost's
        assert!(by_name("Plume FEx Win+E").is_none() && by_name("PlumeBoostGpu").is_none() && by_name("Plume").is_none());
        let bg: Vec<&str> = STARTERS.iter().filter(|s| s.arg == Some("--background")).map(|s| s.key).collect();
        assert_eq!(bg, ["viewer", "launcher", "passwords", "backup", "clipboard", "calendar", "notepad", "snap", "replay"]);
    }

    #[test]
    fn commands() {
        let dir = Path::new(r"C:\Users\Ana\AppData\Local\Programs\Plume");
        assert_eq!(by_key("backup").unwrap().command(dir), r#""C:\Users\Ana\AppData\Local\Programs\Plume\plume-backup.exe" --background"#);
        assert_eq!(by_key("music").unwrap().command(dir), r#""C:\Users\Ana\AppData\Local\Programs\Plume\plume-music.exe""#);
        assert_eq!(by_key("suite").unwrap().command(dir), r#""C:\Users\Ana\AppData\Local\Programs\Plume\plume-suite.exe" --startup"#);
    }
}
