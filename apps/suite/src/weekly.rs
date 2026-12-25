//! A copy of the apps' settings, once a week, on this PC only (`Plume\Suite\backups\Settings 2026-12-22.plumepack`,
//! the last [`KEPT`]). On unless switched off (Settings › Move to another PC); Plume Suite makes it when its window
//! opens or when it starts with Windows, and the same page puts one back.
//!
//! Only each app's `settings.json`, and only the lines of [`TABLE`] that have one: Plume Web keeps its settings with
//! its history, and Plume Viewer with this PC's own ID, so theirs are not in. What a settings file may hold of a
//! secret (a password, a token, an API key) is taken out of the copy ([`without_secrets`]). The file is an ordinary Plume
//! file marked `part`: putting it back replaces these settings files and nothing else.

use crate::{
    apps,
    pages::{
        autostart_core::Keys,
        moving_core::{self as core, Class, Info, Plan, TABLE},
    },
};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

/// The choice, in Plume Suite's settings.
pub const SETTING: &str = "weekly_backup";
pub const KEPT: usize = 4;
const WEEK: u64 = 7 * 86_400;
const FILE: &str = "settings.json";
/// A settings file is a few KB: anything bigger is not one.
const MAX: u64 = 4 << 20;

pub fn on() -> bool {
    crate::pages::settings().get(SETTING).and_then(Value::as_bool).unwrap_or(true)
}

pub fn folder() -> PathBuf {
    apps::data_dir().join("backups")
}

/// The copies there are, newest first: the day each was made, and its file.
pub fn list(folder: &Path) -> Vec<(String, PathBuf)> {
    let day = |p: &Path| {
        let name = p.file_name()?.to_str()?.strip_prefix("Settings ")?.strip_suffix(".plumepack")?;
        let ok = name.len() == 10 && name.char_indices().all(|(i, c)| if i == 4 || i == 7 { c == '-' } else { c.is_ascii_digit() });
        ok.then(|| name.to_string())
    };
    let mut out: Vec<(String, PathBuf)> = fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter_map(|p| Some((day(&p)?, p))).collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out
}

/// A week has gone by since the last copy (or there is none, or the clock went back past it).
fn due(folder: &Path, now: u64) -> bool {
    let made = |p: &Path| fs::metadata(p).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs());
    match list(folder).iter().filter_map(|(_, p)| made(p)).max() {
        Some(t) => now >= t + WEEK || now + 86_400 < t,
        None => true,
    }
}

/// Takes out every value whose name says that it is a secret; a yes or no ("hide_passwords") and a number stay, and a
/// "key" that is a keyboard shortcut or none ("key_save": "Alt+F8").
fn without_secrets(v: &mut Value) {
    const WORDS: [&str; 15] = [
        "password",
        "passwords",
        "passwd",
        "passphrase",
        "pw",
        "pwd",
        "secret",
        "secrets",
        "token",
        "tokens",
        "cookie",
        "cookies",
        "credentials",
        "auth",
        "pin",
    ];
    let secret = |k: &str, v: &Value| {
        // "apiKey", "api_key", "refresh-token": the words of the name
        let mut words = vec![String::new()];
        for c in k.chars() {
            if !c.is_alphanumeric() || (c.is_uppercase() && words.last().is_some_and(|w| w.chars().last().is_some_and(char::is_lowercase))) {
                words.push(String::new());
            }
            if c.is_alphanumeric()
                && let Some(w) = words.last_mut()
            {
                w.extend(c.to_lowercase());
            }
        }
        let shortcut = || v.as_str().is_some_and(|s| s.is_empty() || Keys::parse(s).is_some());
        words.iter().any(|w| WORDS.contains(&w.as_str()) || w.ends_with("token") || w.ends_with("password") || w == "apikey")
            || (words.iter().any(|w| w == "key" || w == "keys") && !shortcut())
    };
    match v {
        Value::Object(m) => {
            m.retain(|k, v| v.is_boolean() || v.is_number() || !secret(k, v));
            m.values_mut().for_each(without_secrets);
        }
        Value::Array(l) => l.iter_mut().for_each(without_secrets),
        _ => {}
    }
}

/// Makes the copy when it is time; the file made, if any. Never in a development build (nothing of a person's is
/// read), only the installed Plume Suite or a test's sandbox.
pub fn run() -> Option<PathBuf> {
    if !(apps::running_installed() || crate::stale::test_sandbox()) || !on() || !due(&folder(), core::unix_now()) {
        return None;
    }
    let (y, m, d, h, mi, _) = core::now();
    let day = format!("{y:04}-{m:02}-{d:02}");
    let info = Info { pc: core::pc_name(), date: format!("{day} {h:02}:{mi:02}"), created: core::unix_now(), part: true };
    make(&core::root(), &folder(), &day, &info).ok().flatten()
}

fn make(root: &Path, folder: &Path, day: &str, info: &Info) -> Result<Option<PathBuf>, core::Error> {
    // cleaned copies in a folder of their own, laid out like Plume's: what the file is made from
    let work = folder.join(format!(".work-{}", std::process::id()));
    let _ = fs::remove_dir_all(&work);
    let made = (|| {
        let mut plans = Vec::new();
        for (entry, e) in TABLE.iter().enumerate().filter(|(_, e)| !e.dir.is_empty() && e.class(FILE) == Class::In) {
            let from = root.join(e.dir).join(FILE);
            if !fs::metadata(&from).is_ok_and(|m| m.is_file() && m.len() <= MAX) {
                continue;
            }
            // (one that is being written, or damaged, is not worth keeping: the copy before has it)
            let Some(mut v) = fs::read_to_string(&from).ok().and_then(|t| serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')).ok()) else {
                continue;
            };
            without_secrets(&mut v);
            fs::create_dir_all(work.join(e.dir))?;
            // (compact: Plume Suite's own file is searched for `"lang":"fr"`)
            fs::write(work.join(e.dir).join(FILE), v.to_string())?;
            plans.push(Plan { entry, extras: vec![false; e.extras.len()] });
        }
        if plans.is_empty() {
            return Ok(None);
        }
        let to = folder.join(format!("Settings {day}.plumepack"));
        core::save(&work, &plans, &to, None, info, &AtomicBool::new(false), &mut |_, _| {})?;
        for (_, old) in list(folder).into_iter().skip(KEPT) {
            let _ = fs::remove_file(old);
        }
        Ok(Some(to))
    })();
    let _ = fs::remove_dir_all(&work);
    made
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::moving_core::Pack;

    fn put(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    #[test]
    fn secrets_stay_out() {
        let mut v: Value = serde_json::from_str(
            r#"{"theme":"dark","hotkey":"Alt+Space","hide_passwords":true,"hide_keys":false,"token":"s1","apiKey":"s2","api_key":"s3","pin":"s4","autolock_min":5,
                "accessToken":"s5","servers":[{"host":"example.org","user":"ann","password":"s6","auth":{"x":"s7"}}],"sessionToken":["s8"],"pinned":["C:\\a"]}"#,
        )
        .unwrap();
        without_secrets(&mut v);
        let t = v.to_string();
        assert!((1..9).all(|n| !t.contains(&format!("\"s{n}\""))), "{t}");
        for kept in ["theme", "hotkey", "hide_passwords", "hide_keys", "autolock_min", "example.org", "ann", "pinned"] {
            assert!(t.contains(kept), "{kept}");
        }
    }

    /// A "key" in a name is a secret ("api_key") or a keyboard shortcut (Plume Snap's "key_area", Plume Replay's
    /// "key_save"): the shortcut stays, and so does none (""), or putting the copy back would lose the person's choice.
    #[test]
    fn keyboard_shortcuts_stay() {
        let mut v: Value =
            serde_json::from_str(r#"{"key_save":"Pause","key_area":"Win+Alt+S","key_text":"","api_key":"s1","key":"s2","keys":["s3"],"password":"Alt+X"}"#)
                .unwrap();
        without_secrets(&mut v);
        assert_eq!(v, serde_json::json!({"key_save":"Pause","key_area":"Win+Alt+S","key_text":""}));
    }

    /// The copy holds the settings files only, without their secrets; putting it back replaces these files and
    /// leaves everything else of the apps where it is (their data, the accounts of Plume Mail).
    #[test]
    fn a_copy_and_its_return() {
        let base = std::env::temp_dir().join(format!("plume-weekly-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (root, folder) = (base.join("Plume"), base.join("backups"));
        put(&root, r"Music\settings.json", r#"{"volume":0.5}"#);
        put(&root, r"Music\library.json", r#"{"playlists":["mine"]}"#);
        put(&root, r"Mail\settings.json", r#"{"threads":true}"#);
        put(&root, r"Mail\accounts.json", r#"[{"address":"ann@example.org"}]"#);
        put(&root, r"Drop\settings.json", r#"{"port":53917,"token":"the-code-of-the-link"}"#);
        put(&root, r"Passwords\settings.json", r#"{"theme":"dark"}"#);
        put(&root, r"Passwords\vault.ppw", "PPW1 sealed");
        put(&root, r"Passwords\hello.bin", "sealed by Windows");
        put(&root, r"Notepad\settings.json", "{half");
        put(&root, "plume.json", r#"{"history":["https://example.org"]}"#);
        put(&root, r"Suite\settings.json", r#"{"lang":"fr"}"#);
        fs::create_dir_all(&folder).unwrap();
        assert!(due(&folder, core::unix_now()));
        let info = |created| Info { pc: "TEST-PC".into(), date: "2026-12-22 10:00".into(), created, part: true };
        let file = make(&root, &folder, "2026-12-22", &info(1)).unwrap().unwrap();
        assert!(!due(&folder, core::unix_now()) && due(&folder, core::unix_now() + WEEK + 1));
        let bytes = String::from_utf8_lossy(&fs::read(&file).unwrap()).into_owned();
        assert!(!bytes.contains("the-code-of-the-link") && !bytes.contains("ann@example.org"));
        let pack = Pack::open(&file, None).unwrap();
        assert!(pack.part);
        let mut keys: Vec<&str> = pack.apps.iter().map(|a| TABLE[a.entry].key).collect();
        keys.sort();
        assert_eq!(keys, ["drop", "mail", "music", "passwords", "suite"]);
        assert!(pack.apps.iter().all(|a| a.files.len() == 1 && a.files[0].path == FILE));

        // changed since, then put back
        put(&root, r"Music\settings.json", r#"{"volume":0.9}"#);
        let all: Vec<usize> = (0..pack.apps.len()).collect();
        core::restore(&pack, &all, &root, "2026-12-23 09-00-00", &AtomicBool::new(false), &mut |_, _| {}).unwrap();
        let read = |rel: &str| fs::read_to_string(root.join(rel)).unwrap();
        assert_eq!(read(r"Music\settings.json"), r#"{"volume":0.5}"#);
        assert_eq!(read(r"Music\library.json"), r#"{"playlists":["mine"]}"#);
        assert_eq!(read(r"Mail\accounts.json"), r#"[{"address":"ann@example.org"}]"#);
        assert_eq!(read(r"Passwords\hello.bin"), "sealed by Windows");
        assert_eq!(read(r"Suite\settings.json"), r#"{"lang":"fr"}"#);
        core::undo(&root).unwrap();
        assert_eq!(read(r"Music\settings.json"), r#"{"volume":0.9}"#);

        // the last four stay, and nothing else is left in the folder
        for day in ["2026-12-29", "2027-01-05", "2027-01-12", "2027-01-19"] {
            make(&root, &folder, day, &info(1)).unwrap();
        }
        let days: Vec<String> = list(&folder).into_iter().map(|x| x.0).collect();
        assert_eq!(days, ["2027-01-19", "2027-01-12", "2027-01-05", "2026-12-29"]);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), KEPT);
        let _ = fs::remove_dir_all(&base);
    }
}
