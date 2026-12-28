//! What the last installation did, app after app: the installer writes it (`Plume\Suite\last-update.json`,
//! launcher/src/report.rs), and the top card of the list says it: the apps updated, those that kept their version and
//! why, and an update that was cut (the PC went off): the kept installer finishes it, without a download.
//!
//! An app that was open keeps its old program until it restarts: stale.rs says that, not this file.

use crate::{
    apps::{self, ALL, COUNT},
    pages::tr,
    ui::{Hub, Upd},
};
use plume_ui::Cx;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    InUse,
    DiskFull,
    Damaged,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Same,
    /// Its new program is in place (`open`: the one before still runs).
    Updated {
        open: bool,
    },
    Failed(Why),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// An app's key, or `suite`.
    pub key: String,
    pub was: Option<String>,
    pub now: Option<String>,
    pub state: State,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub version: String,
    /// False: the installer never reached its end.
    pub finished: bool,
    /// What it was going to write (keys).
    pub plan: Vec<String>,
    pub apps: Vec<Line>,
}

impl Outcome {
    fn parse(text: &str) -> Option<Outcome> {
        let v: Value = serde_json::from_str(text).ok()?;
        if v["format"].as_u64() != Some(1) {
            return None;
        }
        let s = |v: &Value| v.as_str().map(String::from);
        let line = |a: &Value| {
            let state = match a["state"].as_str()? {
                "same" => State::Same,
                "updated" => State::Updated { open: false },
                "open" => State::Updated { open: true },
                "failed" => State::Failed(match a["why"].as_str() {
                    Some("in_use") => Why::InUse,
                    Some("disk_full") => Why::DiskFull,
                    Some("damaged") => Why::Damaged,
                    _ => Why::Other,
                }),
                _ => return None,
            };
            Some(Line { key: s(&a["key"])?, was: s(&a["was"]), now: s(&a["now"]), state })
        };
        Some(Outcome {
            version: s(&v["version"])?,
            finished: v["finished"].as_bool()?,
            plan: v["plan"].as_array().into_iter().flatten().filter_map(s).collect(),
            apps: v["apps"].as_array()?.iter().filter_map(line).collect(),
        })
    }

    /// Plume Suite's own program was replaced: this window runs the one before.
    pub fn suite_updated(&self) -> bool {
        self.apps.iter().any(|l| l.key == "suite" && matches!(l.state, State::Updated { .. }))
    }

    /// Why Plume Suite itself was not written (nothing else was then).
    pub fn suite_failed(&self) -> Option<Why> {
        self.apps.iter().find_map(|l| match l.state {
            State::Failed(w) if l.key == "suite" => Some(w),
            _ => None,
        })
    }

    /// "Music 1.9.0 → 1.10.0, Cut 1.9.0 → 1.9.1": the apps that changed of version (not one just installed).
    pub fn updated_line(&self) -> String {
        let one = |l: &Line| {
            let (was, now) = (l.was.as_deref()?, l.now.as_deref()?);
            let changed = matches!(l.state, State::Updated { .. }) && was != now;
            Some(format!("{} {was} → {now}", short(&l.key).filter(|_| changed)?))
        };
        self.apps.iter().filter(|l| l.key != "suite").filter_map(one).collect::<Vec<_>>().join(", ")
    }

    /// "Cut (another program is using it)": the apps that kept their version.
    pub fn failed_line(&self) -> String {
        let one = |l: &Line| match l.state {
            State::Failed(w) => Some(format!("{} ({})", short(&l.key)?, why(w))),
            _ => None,
        };
        self.apps.iter().filter_map(one).collect::<Vec<_>>().join(", ")
    }

    /// The apps still to write (keys, without the suite): those that failed, or everything of an update that was cut.
    fn left(&self) -> Vec<&'static str> {
        let known = |k: &str| ALL.iter().map(|a| a.key()).find(|x| *x == k);
        if self.finished {
            self.apps.iter().filter(|l| matches!(l.state, State::Failed(_))).filter_map(|l| known(&l.key)).collect()
        } else {
            self.plan.iter().filter_map(|k| known(k)).collect()
        }
    }

    /// Forgets the failures that are over: the app was removed, or has that version now.
    fn settle(&mut self, installed: &[bool; COUNT], versions: &[Option<String>; COUNT]) {
        self.apps.retain(|l| {
            let Some(i) = ALL.iter().position(|a| a.key() == l.key).filter(|_| matches!(l.state, State::Failed(_))) else { return true };
            let there = |now: &str| versions[i].as_deref().is_some_and(|v| !plume_update::newer(now, v));
            installed[i] && !l.now.as_deref().is_some_and(there)
        });
    }

    /// The result of one more installation: its lines take the place of the ones of the same apps.
    fn add(&mut self, new: Outcome) {
        self.apps.retain(|l| !new.apps.iter().any(|n| n.key == l.key));
        self.apps.extend(new.apps);
        (self.version, self.finished, self.plan) = (new.version, new.finished, new.plan);
    }

    fn empty(&self) -> bool {
        self.finished && self.updated_line().is_empty() && self.failed_line().is_empty()
    }
}

/// "Music": an app's short name ("Plume Suite" for the suite).
fn short(key: &str) -> Option<&'static str> {
    if key == "suite" {
        return Some("Plume Suite");
    }
    ALL.iter().find(|a| a.key() == key).map(|a| a.name().strip_prefix("Plume ").unwrap_or(a.name()))
}

pub fn why(w: Why) -> &'static str {
    match w {
        Why::InUse => tr("another program is using it"),
        Why::DiskFull => tr("not enough free space on the disk"),
        Why::Damaged => tr("the installer is damaged"),
        Why::Other => tr("Windows refused"),
    }
}

fn file() -> PathBuf {
    apps::data_dir().join("last-update.json")
}

fn load_from(path: &Path) -> Option<Outcome> {
    Outcome::parse(&std::fs::read_to_string(path).ok()?)
}

pub fn load() -> Option<Outcome> {
    load_from(&file())
}

/// The result kept on the disk goes: it was seen, or an installation starts.
pub fn forget() {
    let _ = std::fs::remove_file(file());
}

/// Runs an update (`run`: the installer) and reads what it did. Ok when Plume Suite itself is in place, even if an
/// app was not written (the list says which); the installer's result in words otherwise.
pub fn after(run: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    after_in(&file(), run)
}

/// [`after`], with the result written in `file`.
pub fn after_in(file: &Path, run: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let _ = std::fs::remove_file(file);
    let e = match run() {
        Ok(()) => return Ok(()),
        Err(e) => e,
    };
    match load_from(file) {
        Some(o) if o.finished => match o.suite_failed() {
            Some(w) => Err(why(w).to_string()),
            None => Ok(()),
        },
        // another installer runs, or one from before 2.0.0 (no result): what it said
        _ if e.contains("(code 7)") => Err(tr("another installer is running").to_string()),
        _ => Err(e),
    }
}

impl Hub {
    /// At the opening of the window: what the last installation left to say.
    pub fn outcome_open(&mut self) {
        // (an installer writing at this very moment has not finished yet: nothing to say)
        let Some(mut o) = load().filter(|o| o.finished || !apps::another_installer()) else { return };
        // cut before anything was replaced (the kept installer is the first file written): nothing to finish
        let kept = plume_update::file_version(&apps::setup());
        if !o.finished && kept.as_deref() != Some(o.version.as_str()) {
            return forget();
        }
        o.settle(&self.installed, &self.versions.installed);
        // a result with nothing left to do is said once
        if o.finished && o.failed_line().is_empty() {
            forget();
        }
        self.outcome = Some(o).filter(|o| !o.empty());
    }

    /// An installation started here is over: its result joins what the card says.
    pub fn outcome_add(&mut self) {
        let Some(new) = load() else { return };
        match &mut self.outcome {
            Some(o) => o.add(new),
            None => self.outcome = Some(new),
        }
        if let Some(o) = &mut self.outcome {
            o.settle(&self.installed, &self.versions.installed);
            if o.finished && o.failed_line().is_empty() {
                forget();
            }
            if o.empty() {
                self.outcome = None;
            }
        }
    }

    pub fn outcome_close(&mut self) {
        forget();
        self.outcome = None;
    }

    /// The kept installer can write what is left (it is the one of that version).
    pub fn outcome_can_finish(&self) -> bool {
        self.outcome.as_ref().is_some_and(|o| !o.finished || !o.left().is_empty())
    }

    /// "Try again", "Finish the update": the kept installer writes the apps that are left. When it replaced Plume
    /// Suite too (an update that was cut before it), the new one opens in place of this one.
    pub fn outcome_finish(&mut self, cx: &mut Cx) {
        let Some(o) = self.outcome.clone().filter(|_| !self.installing()) else { return };
        let Some(turn) = apps::installer_turn() else { return };
        let left = o.left();
        self.finishing = true;
        cx.repaint();
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let Some(_hold) = apps::must_finish() else { return };
            let args: Vec<&str> = std::iter::once("--update").chain(left).collect();
            let r = after(|| match apps::run_setup(&args)? {
                0 | plume_update::EXIT_REGISTRATION => Ok(()),
                code => Err(format!("(code {code})")),
            });
            drop(turn);
            sender.send(move |h, cx| {
                let Some(hub) = h.as_any().downcast_mut::<Hub>() else { return };
                hub.finishing = false;
                hub.refresh();
                match r {
                    Ok(()) => {
                        if load().is_some_and(|o| o.suite_updated()) && apps::running_installed() {
                            hub.upd = Upd::Done;
                            return hub.restart(cx);
                        }
                        hub.outcome_add();
                        hub.stale_check();
                    }
                    Err(e) if e == "missing-setup" => hub.say(hub.s.missing_setup.to_string(), cx),
                    Err(e) => hub.say(crate::i18n::fill(hub.s.failed, &[("e", &e)]), cx),
                }
                cx.repaint();
            });
        });
    }

    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    pub fn outcome_json(&self) -> Value {
        self.outcome.as_ref().map_or(Value::Null, |o| {
            serde_json::json!({ "version": o.version, "finished": o.finished, "updated": o.updated_line(), "failed": o.failed_line(), "left": o.left(), "finishing": self.finishing, "heading": self.done_words().0 })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the installer writes (the same text as launcher/src/report.rs' test).
    const TEXT: &str = r#"{"format":1,"version":"2.0.0","finished":true,"time":5,"apps":[
        {"key":"suite","state":"updated","was":"1.9.0","now":"2.0.0"},
        {"key":"music","state":"open","was":"1.9.0","now":"1.10.0"},
        {"key":"web","state":"same","was":"1.9.0","now":"1.9.0"},
        {"key":"cut","state":"failed","was":"1.9.0","now":"1.9.1","why":"in_use","error":"x"},
        {"key":"pdf","state":"failed","was":"1.9.0","now":"1.9.1","why":"disk_full","error":"x"},
        {"key":"an-app-of-later","state":"updated","now":"1.0.0"}]}"#;

    fn versions(set: &[(&str, &str)]) -> [Option<String>; COUNT] {
        std::array::from_fn(|i| set.iter().find(|(k, _)| *k == ALL[i].key()).map(|(_, v)| v.to_string()))
    }

    #[test]
    fn the_installers_result_is_read_and_said() {
        let mut o = Outcome::parse(TEXT).unwrap();
        assert!(o.suite_updated() && o.suite_failed().is_none() && o.finished);
        assert_eq!(o.updated_line(), "Music 1.9.0 → 1.10.0");
        assert_eq!(o.failed_line(), "Cut (another program is using it), PDF (not enough free space on the disk)");
        assert_eq!(o.left(), ["cut", "pdf"]);
        // Cut was updated since, PDF was removed: nothing more to say about them
        let mut installed = [true; COUNT];
        installed[ALL.iter().position(|a| a.key() == "pdf").unwrap()] = false;
        o.settle(&installed, &versions(&[("cut", "1.9.1"), ("music", "1.10.0")]));
        assert!(o.failed_line().is_empty() && o.left().is_empty());
        for bad in ["", "{}", r#"{"format":2,"version":"3.0.0","finished":true,"apps":[]}"#] {
            assert_eq!(Outcome::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_cut_update_names_what_is_left() {
        let o = Outcome::parse(r#"{"format":1,"version":"2.0.0","finished":false,"time":5,"plan":["suite","music","an-app-of-later"],"apps":[]}"#).unwrap();
        assert_eq!(o.left(), ["music"]);
        assert!(!o.empty() && !o.suite_updated());
    }

    #[test]
    fn a_second_try_takes_the_place_of_the_first() {
        let mut o = Outcome::parse(TEXT).unwrap();
        let again = r#"{"format":1,"version":"2.0.0","finished":true,"time":6,"apps":[{"key":"suite","state":"same"},{"key":"cut","state":"updated","was":"1.9.0","now":"1.9.1"}]}"#;
        o.add(Outcome::parse(again).unwrap());
        assert_eq!(o.updated_line(), "Music 1.9.0 → 1.10.0, Cut 1.9.0 → 1.9.1");
        assert_eq!(o.failed_line(), "PDF (not enough free space on the disk)");
    }
}
