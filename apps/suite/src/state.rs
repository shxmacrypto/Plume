//! Ce que la personne a décidé à propos des nouveautés : la version ignorée, celle remise à demain, la dernière version
//! vue, et si Plume Suite peut les montrer au démarrage de Windows. Un petit fichier JSON dans le dossier de la suite.

use crate::apps;
use serde_json::{Value, json};
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
};
use windows::Win32::System::SystemInformation::GetLocalTime;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// Coupé par la personne : ne revient jamais tout seul, ni par une mise à jour.
    pub startup_off: bool,
    /// L'entrée de démarrage a été écrite une fois : si elle n'est plus là, quelqu'un l'a retirée.
    pub startup_written: bool,
    /// Version ignorée (« Skip this version »).
    pub skipped: String,
    /// Version remise à demain, et quand (secondes, heure locale).
    pub later: Option<(String, i64)>,
    /// La dernière version dont les nouveautés ont été montrées (ou celle de la première installation).
    pub seen: String,
    /// The version whose installation without a click did not work (auto_update.rs): offered in the window instead.
    pub auto_failed: String,
}

const DAY: i64 = 86_400;

fn file() -> PathBuf {
    apps::data_dir().join("whatsnew.json")
}

/// The file's text, tried again for a moment while another program holds it.
fn read(path: &Path) -> std::io::Result<String> {
    let mut left = 10;
    loop {
        match std::fs::read(path) {
            Ok(b) => return Ok(String::from_utf8_lossy(&b).into_owned()),
            Err(e) if e.kind() == ErrorKind::NotFound || left == 0 => return Err(e),
            Err(_) => left -= 1,
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
}

/// L'heure locale, en secondes depuis 1970 (sans fuseau) : seul le jour du calendrier compte ici.
pub fn local_now() -> i64 {
    let t = unsafe { GetLocalTime() };
    let (y, m, d) = (t.wYear as i64 - (t.wMonth <= 2) as i64, t.wMonth as i64, t.wDay as i64);
    let era = y.div_euclid(400);
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let yoe = y - era * 400;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    days * DAY + t.wHour as i64 * 3600 + t.wMinute as i64 * 60 + t.wSecond as i64
}

impl State {
    fn parse(text: &str) -> State {
        // un fichier abîmé : rien ne s'ouvre au démarrage, plutôt que de rallumer ce qui a peut-être été coupé
        let Ok(v) = serde_json::from_str::<Value>(text) else { return State { startup_off: true, ..State::default() } };
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        State {
            startup_off: v["startup_off"].as_bool().unwrap_or(false),
            startup_written: v["startup_written"].as_bool().unwrap_or(false),
            skipped: s("skipped"),
            later: v["later"]["version"].as_str().map(|ver| (ver.to_string(), v["later"]["at"].as_i64().unwrap_or(0))),
            seen: s("seen"),
            auto_failed: s("auto_failed"),
        }
    }

    fn text(&self) -> String {
        json!({
            "startup_off": self.startup_off,
            "startup_written": self.startup_written,
            "skipped": self.skipped,
            "later": self.later.as_ref().map(|(v, at)| json!({ "version": v, "at": at })),
            "seen": self.seen,
            "auto_failed": self.auto_failed,
        })
        .to_string()
    }

    pub fn load() -> State {
        read(&file()).map(|t| State::parse(&t)).unwrap_or_default()
    }

    /// Relit le fichier, le change et l'écrit (d'un coup, par renommage). A file that is there but cannot be read now
    /// (another program holds it) is left as it is: writing over it would lose the choices it keeps.
    pub fn change(f: impl FnOnce(&mut State)) -> State {
        State::change_in(&file(), f)
    }

    fn change_in(path: &Path, f: impl FnOnce(&mut State)) -> State {
        let read = read(path);
        let mut s = read.as_ref().map(|t| State::parse(t)).unwrap_or_default();
        let old = s.clone();
        f(&mut s);
        let safe = !matches!(&read, Err(e) if e.kind() != ErrorKind::NotFound);
        if s != old && safe {
            let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
            let _ = plume_update::place::write_file(path, s.text().as_bytes());
        }
        s
    }

    /// Faut-il proposer cette version maintenant (ni ignorée, ni remise à demain) ?
    pub fn offers(&self, version: &str, now: i64) -> bool {
        self.skipped != version && !self.postponed(version, now)
    }

    /// « Plus tard » : jusqu'au lendemain, et au moins six heures (un « plus tard » de 23 h 50 tient jusqu'au matin).
    fn postponed(&self, version: &str, now: i64) -> bool {
        self.later.as_ref().is_some_and(|(v, at)| v == version && now >= *at && !(now.div_euclid(DAY) > at.div_euclid(DAY) && now - at >= 6 * 3600))
    }

    /// Une mise à jour a été installée depuis la dernière fois, et ses nouveautés n'ont pas encore été montrées.
    pub fn unseen(&self, version: &str) -> bool {
        !self.seen.is_empty() && plume_update::newer(version, &self.seen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembered() {
        let s = State {
            startup_off: true,
            startup_written: true,
            skipped: "1.3.0".into(),
            later: Some(("1.4.0".into(), 99)),
            seen: "1.2.0".into(),
            auto_failed: "1.5.0".into(),
        };
        assert_eq!(State::parse(&s.text()), s);
        assert_eq!(State::parse("{}"), State::default());
        assert!(State::parse("{broken").startup_off); // un fichier abîmé ne rallume rien
    }

    /// The choices (a skipped version, the start with Windows turned off) outlive a moment when the file is held.
    #[test]
    fn a_file_that_cannot_be_read_is_never_written_over() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("plume-suite-state-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("whatsnew.json");
        State::change_in(&path, |s| (s.startup_off, s.skipped) = (true, "1.3.0".into()));
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        State::change_in(&path, |s| s.seen = "2.0.0".into());
        drop(held);
        let s = State::change_in(&path, |s| s.seen = "2.0.0".into());
        assert_eq!((s.startup_off, s.skipped.as_str(), s.seen.as_str()), (true, "1.3.0", "2.0.0"));
        assert_eq!(State::parse(&read(&path).unwrap()), s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn later_is_tomorrow() {
        let day = 20_000 * DAY;
        let s = State { later: Some(("1.3.0".into(), day + 23 * 3600)), ..State::default() };
        assert!(!s.offers("1.3.0", day + 23 * 3600 + 60)); // le même soir
        assert!(!s.offers("1.3.0", day + DAY + 600)); // minuit passé de dix minutes : toujours pas
        assert!(s.offers("1.3.0", day + DAY + 8 * 3600)); // le lendemain matin
        assert!(s.offers("1.4.0", day + 23 * 3600 + 60)); // une autre version
        assert!(s.offers("1.3.0", day)); // horloge reculée
        let s = State { later: Some(("1.3.0".into(), day + 9 * 3600)), ..State::default() };
        assert!(!s.offers("1.3.0", day + 23 * 3600)); // le même jour, quatorze heures plus tard
        let s = State { skipped: "1.3.0".into(), ..State::default() };
        assert!(!s.offers("1.3.0", day) && s.offers("1.3.1", day));
    }

    #[test]
    fn unseen_after_an_update() {
        let s = State { seen: "1.2.0".into(), ..State::default() };
        assert!(s.unseen("1.3.0") && !s.unseen("1.2.0") && !s.unseen("1.1.0"));
        assert!(!State::default().unseen("1.3.0")); // première installation
    }

    #[test]
    fn clock() {
        let now = local_now();
        let utc = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        assert!((now - utc).abs() <= 15 * 3600, "{now} {utc}");
    }
}
