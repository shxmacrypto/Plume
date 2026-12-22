//! What an installation did, app after app: kept for Plume Suite, which shows it (`Plume\Suite\last-update.json`).
//!
//! The file is written twice: before anything is replaced (`"finished":false`), then at the end. A power cut in between
//! leaves the first one, and Plume Suite says that the update was interrupted (`"plan"`: what it was going to write).

use crate::place::{Put, write_file};
use std::{io, path::Path};

/// Why an app was not written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Another program holds its file.
    InUse,
    DiskFull,
    /// This installer is damaged.
    Damaged,
    Other,
}

impl Why {
    pub fn of(e: &io::Error) -> Why {
        match e.kind() {
            io::ErrorKind::InvalidData => Why::Damaged,
            io::ErrorKind::ResourceBusy => Why::InUse,
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Why::DiskFull,
            // ERROR_HANDLE_DISK_FULL, ERROR_DISK_FULL
            _ if matches!(e.raw_os_error(), Some(39 | 112)) => Why::DiskFull,
            _ => Why::Other,
        }
    }
    fn word(self) -> &'static str {
        match self {
            Why::InUse => "in_use",
            Why::DiskFull => "disk_full",
            Why::Damaged => "damaged",
            Why::Other => "other",
        }
    }
}

/// One app (or Plume Suite itself: `suite`).
pub struct Line {
    pub key: &'static str,
    pub name: &'static str,
    /// Its version before (None: it was not there, or could not say), and the one this installer has.
    pub was: Option<String>,
    pub now: Option<&'static str>,
    pub done: Result<Put, io::Error>,
}

impl Line {
    fn state(&self) -> &'static str {
        match self.done {
            Ok(Put::Same) => "same",
            Ok(Put::New) => "updated",
            Ok(Put::Open) => "open",
            Err(_) => "failed",
        }
    }
}

/// A text between quotes in JSON.
fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn json(version: &str, finished: bool, time: u64, plan: &[&str], lines: &[Line]) -> String {
    let apps: Vec<String> = lines
        .iter()
        .map(|l| {
            let mut s = format!("{{\"key\":{},\"state\":{}", quoted(l.key), quoted(l.state()));
            if let Some(v) = &l.was {
                s += &format!(",\"was\":{}", quoted(v));
            }
            if let Some(v) = l.now {
                s += &format!(",\"now\":{}", quoted(v));
            }
            if let Err(e) = &l.done {
                s += &format!(",\"why\":{},\"error\":{}", quoted(Why::of(e).word()), quoted(&e.to_string()));
            }
            s + "}"
        })
        .collect();
    let plan = plan.iter().map(|k| quoted(k)).collect::<Vec<_>>().join(",");
    let plan = if plan.is_empty() { plan } else { format!(",\"plan\":[{plan}]") };
    format!("{{\"format\":1,\"version\":{},\"finished\":{finished},\"time\":{time}{plan},\"apps\":[{}]}}\n", quoted(version), apps.join(","))
}

/// Writes it in `suite` (Plume Suite's data folder): `plan` before the work, `lines` after it. It is only information: a failure stops nothing.
pub fn write(suite: &Path, version: &str, plan: &[&str], lines: &[Line]) {
    let finished = plan.is_empty();
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let _ = std::fs::create_dir_all(suite).and_then(|_| write_file(&suite.join("last-update.json"), json(version, finished, time, plan, lines).as_bytes()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_told_to_plume_suite() {
        let line = |key, was: Option<&str>, now, done| Line { key, name: "", was: was.map(String::from), now, done };
        let lines = [
            line("suite", Some("1.9.0"), Some("2.0.0"), Ok(Put::New)),
            line("music", Some("1.9.0"), Some("1.9.1"), Ok(Put::Open)),
            line("web", Some("1.9.0"), Some("1.9.0"), Ok(Put::Same)),
            line("cut", None, None, Err(io::Error::new(io::ErrorKind::ResourceBusy, "held by \"C:\\x\"\n"))),
            line("pdf", None, None, Err(io::Error::from_raw_os_error(112))),
        ];
        let j = json("2.0.0", true, 5, &[], &lines);
        assert!(
            j.starts_with(r#"{"format":1,"version":"2.0.0","finished":true,"time":5,"apps":[{"key":"suite","state":"updated","was":"1.9.0","now":"2.0.0"},"#)
        );
        assert!(j.contains(r#"{"key":"music","state":"open","was":"1.9.0","now":"1.9.1"}"#));
        assert!(j.contains(r#"{"key":"web","state":"same""#));
        assert!(j.contains(r#"{"key":"cut","state":"failed","why":"in_use","error":"held by \"C:\\x\"\u000a"}"#), "{j}");
        assert!(j.contains(r#""state":"failed","why":"disk_full""#));
        let cut = json("2.0.0", false, 5, &["suite", "music"], &[]);
        assert_eq!(cut, "{\"format\":1,\"version\":\"2.0.0\",\"finished\":false,\"time\":5,\"plan\":[\"suite\",\"music\"],\"apps\":[]}\n");
    }
}
